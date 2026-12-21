//! Connectors: services' own MCP servers, which the user signs in to and
//! whose tools the agent calls.

pub(crate) mod auth;
pub(crate) mod catalog;
pub(crate) mod connect;
pub(crate) mod mcp;

use std::{sync::Arc, time::Duration};

use futures_util::future;
use lexe_bot_core::{
    ids::{ConnectorId, HomeId},
    log::{Body, Connector, ConnectorState, Outcome, RecordRef},
    session::ConnectorTarget,
    text,
    vault::{ConnectorEntry, DcrClientEntry, KeptToken, Vault, VaultEntry},
};
use lexe_crypto::rng::SysRng;
use reqwest::Url;

use self::{
    auth::{Authority, OAuthClient, Resource, Tokens},
    catalog::Listed,
};
use crate::{
    connections::Connections,
    log::{AppendError, HomeLog},
    plan::Answers,
    secrets::Secrets,
    time,
};

/// A home's connectors, whose sign-ins its connections' vault keeps.
pub(crate) struct Connectors {
    home: HomeId,
    log: Arc<HomeLog>,
    connections: Arc<Connections>,
    secrets: Arc<Secrets>,
    /// [`mcp::Client::http`], for every request to a connector's servers.
    http: reqwest::Client,
    /// Where a sign-in returns: the backend's `/v1/connect/return`.
    redirect_uri: String,
    /// lexe.bot's client document: the backend's `/v1/connect/client`.
    document: String,
    /// The services it offers.
    listed: Vec<&'static Listed>,
}

/// What a connect flow signs in to.
struct Target {
    /// The server's address.
    server: Url,
    /// The connector's name: the list's, or the person's for an address,
    /// else its record's, else the address's host.
    name: String,
    listed: Option<&'static Listed>,
    /// The connector it signs in again, if it names one.
    again: Option<ConnectorId>,
}

/// The client a sign-in uses, and where it came from.
struct Signer {
    client: OAuthClient,
    /// The registration it made, which the vault keeps once the sign-in is
    /// kept; `None` for lexe.bot's client document or a kept registration.
    registered: Option<DcrClientEntry>,
}

impl Connectors {
    /// The most connectors a home keeps, which its vault has room for.
    const MAX: usize = 16;
    /// The longest name a person gives an address.
    const MAX_NAME: usize = 60;
    /// How long a revocation waits for the service.
    const REVOKE_WAIT: Duration = Duration::from_secs(10);
    /// Why a connector whose sign-in the vault lost signs in again.
    const LOST: &str = "Cloud lost this sign-in, so sign in again";

    /// The connectors of home `home`, whose backend is at `backend_url`,
    /// which may be the services `listed`.
    pub(crate) fn new(
        home: HomeId,
        log: Arc<HomeLog>,
        connections: Arc<Connections>,
        secrets: Arc<Secrets>,
        backend_url: &str,
        listed: Vec<&'static Listed>,
    ) -> Self {
        let backend = backend_url.trim_end_matches('/');
        Self {
            home,
            log,
            connections,
            secrets,
            http: helpers::http(),
            redirect_uri: format!("{backend}/v1/connect/return"),
            document: format!("{backend}/v1/connect/client"),
            listed,
        }
    }

    /// Squares the vault's sign-ins with the log once the connections'
    /// start has read it: revokes and drops each that the log doesn't show,
    /// or shows removed ([`Vault::prune_connectors`]), then writes each
    /// connected connector whose sign-in the vault lacks as to sign in
    /// again.
    pub(crate) async fn start(&self) {
        self.connections.until_started().await;
        let mut held = self.connections.hold_vault().await;
        let Ok(vault) = held.open() else {
            return;
        };
        let (pruned, lost) = self.log.read(|model| {
            let pruned = vault.clone().prune_connectors(model, &self.home);
            let lost = model.connectors().filter(|connector| {
                connector.home == self.home
                    && connector.state == ConnectorState::Connected
                    && !vault.connectors().any(|e| e.connector == connector.id)
            });
            (pruned, lost.cloned().collect::<Vec<_>>())
        });
        let revokes = pruned.iter().map(|entry| self.revoke(vault, entry));
        future::join_all(revokes).await;

        if !pruned.is_empty() {
            let prune = |vault: &mut Vault| {
                self.log.read(|model| {
                    vault.prune_connectors(model, &self.home);
                });
            };
            if let Err(e) = held.write(prune).await {
                tracing::warn!("Failed to save the squared connectors: {e}");
            }
        }
        let bodies = lost.into_iter().map(|connector| Body::Connector {
            connector: Connector {
                state: ConnectorState::SignIn {
                    why: Self::LOST.to_owned(),
                },
                ..connector
            },
            re: None,
        });
        if let Err(e) = self.log.append(bodies.collect()).await {
            tracing::warn!("Failed to record the sign-ins the vault lost: {e}");
        }
    }

    /// Answers request `re`, a `remove_connector` of connector `id`:
    /// revokes its sign-in if the vault has it and the service can, drops
    /// it from the vault, and writes the connector removed. Waits for the
    /// vault's first read.
    pub(crate) async fn remove(
        &self,
        re: RecordRef,
        id: ConnectorId,
    ) -> Result<Answers, AppendError> {
        let connector = self.log.read(|model| model.connector(&id).cloned());
        let refused = |why| Ok(Answers::refused([re], why));
        let connector = match connector {
            Some(connector) if connector.home != self.home =>
                return refused("This connector belongs to another home"),
            Some(connector) if connector.state.is_removed() =>
                return refused("This connector is already removed"),
            Some(connector) => connector,
            None => return refused("This connector doesn't exist"),
        };
        self.connections.until_started().await;
        let mut held = self.connections.hold_vault().await;

        let mut revoked = false;
        // A copy, so that the hold can write.
        let vault = held.open().ok().cloned();
        if let Some(vault) = &vault
            && let Some(entry) = vault.connectors().find(|e| e.connector == id)
        {
            revoked = self.revoke(vault, entry).await;
            let drop_entry = |vault: &mut Vault| {
                vault.entries.retain(|entry| match entry {
                    VaultEntry::Connector(entry) => entry.connector != id,
                    _ => true,
                });
            };
            if let Err(e) = held.write(drop_entry).await {
                // The record below has the next start drop it; a halted
                // home writes neither.
                tracing::warn!("Failed to drop a connector's sign-in: {e}");
            }
        }

        let body = Body::Connector {
            connector: Connector {
                state: ConnectorState::Removed { revoked },
                ..connector
            },
            re: Some(re),
        };
        self.log.append(vec![body]).await?;
        held.restart_if_none_left();
        Ok(Answers {
            bodies: Vec::new(),
            answered: vec![(re, Outcome::Done)],
        })
    }

    /// Revokes each connector's sign-in that the vault holds, at once,
    /// writing nothing, as [`Connections::revoke_held`] does the
    /// connections'.
    pub(crate) async fn revoke_held(&self) {
        let held = self.connections.hold_vault().await;
        if let Ok(vault) = held.open() {
            let revokes =
                vault.connectors().map(|entry| self.revoke(vault, entry));
            future::join_all(revokes).await;
        }
    }

    /// What `target` signs in to, or why a flow may not.
    fn target(&self, target: ConnectorTarget) -> Result<Target, String> {
        let target = match target {
            ConnectorTarget::Listed { key } => {
                let listed = self.listed.iter().copied().find(|l| l.key == key);
                let listed =
                    listed.ok_or("Cloud doesn't offer that service")?;
                self.listed_target(listed)
            }
            ConnectorTarget::Address { url, name } =>
                self.address_target(&url, name)?,
            ConnectorTarget::Again { connector } =>
                self.again_target(&connector)?,
            ConnectorTarget::Unknown => {
                let why = "This lexebot can't connect that kind of connector, \
                           so update lexebot";
                return Err(why.to_owned());
            }
        };
        let new =
            target.again.is_none() && self.live_at(&target.server).is_none();
        if new && self.count() >= Self::MAX {
            return Err(helpers::full());
        }
        Ok(target)
    }

    /// The target of the server at `url`, named `name` if the person named
    /// it, which is a listed service's if it is the server of one offered.
    fn address_target(
        &self,
        url: &str,
        name: Option<String>,
    ) -> Result<Target, String> {
        let server = mcp::Client::address(url)
            .ok_or("A server's address is an https URL with a domain name")?;
        let mut offered = self.listed.iter().copied();
        let listed = offered.find(|listed| {
            Url::parse(listed.server).ok().as_ref() == Some(&server)
        });
        if let Some(listed) = listed {
            return Ok(self.listed_target(listed));
        }
        let name = name.and_then(|name| text::label(&name, Self::MAX_NAME));
        let name = name
            .or_else(|| Some(self.live_at(&server)?.name))
            .unwrap_or_else(|| helpers::host(&server));
        Ok(Target {
            server,
            name,
            listed: None,
            again: None,
        })
    }

    /// The target of connector `id`, which signs in again.
    fn again_target(&self, id: &ConnectorId) -> Result<Target, String> {
        let connector = self.log.read(|model| model.connector(id).cloned());
        let connector = match connector {
            Some(connector) if connector.home != self.home =>
                Err("This connector belongs to another home"),
            Some(connector) if connector.state.is_removed() =>
                Err("This connector is removed, so add it again"),
            Some(connector) => Ok(connector),
            None => Err("This connector doesn't exist"),
        }?;
        let server = mcp::Client::address(&connector.server)
            .ok_or("This connector's address can't be connected")?;
        Ok(Target {
            server,
            name: connector.name,
            listed: connector.listed.as_deref().and_then(Listed::find),
            again: Some(connector.id),
        })
    }

    /// The client that signs in at `authority`: lexe.bot's client document
    /// if the server takes one, else the client registered there, unless
    /// its secret expired, else one it registers.
    async fn signer(&self, authority: &Authority) -> Result<Signer, String> {
        if authority.metadata.takes_documents {
            let client = OAuthClient {
                id: self.document.clone(),
                secret: None,
                secret_expires_at: None,
            };
            return Ok(Signer {
                client,
                registered: None,
            });
        }
        let issuer = &authority.metadata.issuer;
        let kept = {
            let held = self.connections.hold_vault().await;
            let vault = held.open()?;
            vault
                .dcr_client(issuer, &self.redirect_uri)
                .map(helpers::client)
        };
        let now = time::now_secs();
        let live = |client: &OAuthClient| {
            client
                .secret_expires_at
                .is_none_or(|at| at == 0 || now < at)
        };
        if let Some(client) = kept.filter(live) {
            return Ok(Signer {
                client,
                registered: None,
            });
        }

        let client = authority
            .register(&self.redirect_uri)
            .await
            .map_err(|e| e.to_string())?;
        if let Some(secret) = &client.secret {
            self.secrets.add(secret);
        }
        let registered = DcrClientEntry {
            issuer: issuer.clone(),
            redirect_uri: self.redirect_uri.clone(),
            client_id: client.id.clone(),
            client_secret: client.secret.clone(),
            client_secret_expires_at: client.secret_expires_at,
            rest: Default::default(),
        };
        Ok(Signer {
            client,
            registered: Some(registered),
        })
    }

    /// Forgets the client registered at `issuer`, which no longer knows it.
    async fn forget_client(&self, issuer: &str) {
        let mut held = self.connections.hold_vault().await;
        let forget = |vault: &mut Vault| {
            vault.entries.retain(|entry| {
                !matches!(entry, VaultEntry::DcrClient(client)
                    if client.issuer == issuer
                        && client.redirect_uri == self.redirect_uri)
            });
        };
        if let Err(e) = held.write(forget).await {
            tracing::warn!("Failed to forget a registered client: {e}");
        }
    }

    /// Keeps the sign-in that `tokens`, of `signer`'s client at `authority`
    /// for `resource`, make for `target`: as the connector it signs in
    /// again, or the live one at its server, which keep their ids, or as a
    /// new one. Writes the vault, with the client if it was registered,
    /// then the record.
    async fn keep(
        &self,
        target: &Target,
        authority: &Authority,
        resource: &Resource,
        signer: &Signer,
        tokens: Tokens,
    ) -> Result<ConnectorId, String> {
        let failed = |why: String| {
            tracing::warn!("Failed to keep a connector: {why}");
            why
        };
        let mut held = self.connections.hold_vault().await;
        held.open().map_err(failed)?;
        // Another flow may have added or removed it meanwhile.
        let existing = match target.again {
            Some(id) => Some(self.live(&id).ok_or_else(|| {
                failed("This connector was removed meanwhile".to_owned())
            })?),
            None => self.live_at(&target.server),
        };
        if existing.is_none() && self.count() >= Self::MAX {
            return Err(failed(helpers::full()));
        }
        let id = existing.as_ref().map_or_else(
            || ConnectorId::from_rng(&mut SysRng::new()),
            |connector| connector.id,
        );

        // An access token is kept only when no refresh token renews it.
        let access_token = match tokens.refresh_token {
            Some(_) => None,
            None => Some(KeptToken {
                token: tokens.access_token.clone(),
                expires_at: tokens.expires_in.map(|secs| {
                    time::now_ms().saturating_add(secs.saturating_mul(1000))
                }),
            }),
        };
        let scopes = match &tokens.scope {
            Some(scope) =>
                scope.split_whitespace().map(str::to_owned).collect(),
            None => resource.scopes.clone(),
        };
        // The entry replaces the connector's, keeping what this version
        // doesn't know of its own, and a registration replaces the
        // issuer's.
        let entry = |vault: &Vault| ConnectorEntry {
            connector: id,
            issuer: authority.metadata.issuer.clone(),
            resource: resource.resource.clone(),
            client_id: signer.client.id.clone(),
            refresh_token: tokens.refresh_token.clone(),
            access_token: access_token.clone(),
            scopes: scopes.clone(),
            rest: vault
                .connectors()
                .find(|e| e.connector == id)
                .map(|e| e.rest.clone())
                .unwrap_or_default(),
        };
        let keep = |vault: &mut Vault| {
            let entry = entry(vault);
            let registered = signer.registered.as_ref();
            vault.entries.retain(|e| match e {
                VaultEntry::Connector(e) => e.connector != id,
                VaultEntry::DcrClient(client) =>
                    registered.is_none_or(|registered| {
                        client.issuer != registered.issuer
                            || client.redirect_uri != registered.redirect_uri
                    }),
                VaultEntry::OAuth(_)
                | VaultEntry::Secret(_)
                | VaultEntry::Unknown(_) => true,
            });
            vault.entries.push(VaultEntry::Connector(entry));
            if let Some(registered) = registered {
                vault
                    .entries
                    .push(VaultEntry::DcrClient(registered.clone()));
            }
        };
        held.write(keep).await.map_err(failed)?;

        let (tools, rest) = existing
            .map(|connector| (connector.tools, connector.rest))
            .unwrap_or_default();
        let connector = Connector {
            id,
            home: self.home,
            server: target.server.to_string(),
            name: target.name.clone(),
            listed: target.listed.map(|listed| listed.key.to_owned()),
            tools,
            state: ConnectorState::Connected,
            rest,
        };
        let body = Body::Connector {
            connector,
            re: None,
        };
        self.log
            .append(vec![body])
            .await
            .map_err(|e| failed(format!("Saving the connector failed: {e}")))?;
        Ok(id)
    }

    /// The target of listed service `listed`.
    fn listed_target(&self, listed: &'static Listed) -> Target {
        let server = Url::parse(listed.server).expect("A listed URL");
        Target {
            server,
            name: listed.name.to_owned(),
            listed: Some(listed),
            again: None,
        }
    }

    /// Connector `id`, if the log shows it this home's and not removed.
    fn live(&self, id: &ConnectorId) -> Option<Connector> {
        self.log.read(|model| {
            let connector = model.connector(id)?;
            let live =
                connector.home == self.home && !connector.state.is_removed();
            live.then(|| connector.clone())
        })
    }

    /// The connector of this home at `server` that isn't removed, if any.
    fn live_at(&self, server: &Url) -> Option<Connector> {
        self.log.read(|model| {
            let mut mine = model.connectors().filter(|connector| {
                connector.home == self.home && !connector.state.is_removed()
            });
            mine.find(|connector| connector.server == server.as_str())
                .cloned()
        })
    }

    /// How many of this home's connectors aren't removed.
    fn count(&self) -> usize {
        self.log.read(|model| {
            let mine = model.connectors().filter(|connector| {
                connector.home == self.home && !connector.state.is_removed()
            });
            mine.count()
        })
    }

    /// Revokes `entry`'s sign-in, one of `vault`'s, its refresh token if it
    /// has one, else its access token, giving up after
    /// [`Self::REVOKE_WAIT`], and returns whether the service was told.
    async fn revoke(&self, vault: &Vault, entry: &ConnectorEntry) -> bool {
        let id = entry.connector;
        let refresh = entry.refresh_token.as_ref();
        let refresh = refresh.map(|token| (token, "refresh_token"));
        let access = entry.access_token.as_ref();
        let access = access.map(|kept| (&kept.token, "access_token"));
        let Some((token, hint)) = refresh.or(access) else {
            return false;
        };
        let client = match vault.dcr_client(&entry.issuer, &self.redirect_uri) {
            Some(registered) if registered.client_id == entry.client_id =>
                helpers::client(registered),
            _ => OAuthClient {
                id: entry.client_id.clone(),
                secret: None,
                secret_expires_at: None,
            },
        };
        let revoking = async {
            let issuer = &entry.issuer;
            let authority = Authority::at(self.http.clone(), issuer, issuer);
            authority.await?.revoke(&client, token, hint).await
        };
        let wait = Self::REVOKE_WAIT;
        match tokio::time::timeout(wait, revoking).await {
            Ok(Ok(revoked)) => revoked,
            Ok(Err(e)) => {
                tracing::warn!(
                    "Failed to revoke connector {id}'s sign-in: {e}"
                );
                false
            }
            Err(_) => {
                tracing::warn!(
                    "Stopped revoking connector {id}'s sign-in after {wait:?}"
                );
                false
            }
        }
    }
}

mod helpers {
    use super::*;

    /// The HTTP client of a home's connectors: [`mcp::Client::http`].
    #[cfg(not(test))]
    pub(super) fn http() -> reqwest::Client {
        mcp::Client::http()
    }

    /// In tests, the same, but to the tests' servers on loopback.
    #[cfg(test)]
    pub(super) fn http() -> reqwest::Client {
        mcp::Client::local_http()
    }

    /// The client that `registered` holds.
    pub(super) fn client(registered: &DcrClientEntry) -> OAuthClient {
        OAuthClient {
            id: registered.client_id.clone(),
            secret: registered.client_secret.clone(),
            secret_expires_at: registered.client_secret_expires_at,
        }
    }

    /// `server`'s host, which names an address the person didn't name.
    pub(super) fn host(server: &Url) -> String {
        server.host_str().unwrap_or_default().to_owned()
    }

    /// Why a home with [`Connectors::MAX`] connectors adds none.
    pub(super) fn full() -> String {
        let max = Connectors::MAX;
        format!(
            "Cloud keeps at most {max} connectors, so remove a connector first"
        )
    }
}
