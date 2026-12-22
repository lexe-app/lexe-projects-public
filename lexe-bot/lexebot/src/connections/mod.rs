//! A home's connections to the user's mail and calendar (SPEC section 13):
//! the flows that make them ([`flow`]), the tokens the agent's tools call
//! the providers with ([`ConnectionSource`]), the mailbox and the calendar
//! those tools see at any provider ([`mail`], [`calendar`]), and the vault
//! that keeps the tokens at the backend, sealed, as the cloud home has no
//! disk of its own.
//!
//! The log says which connections exist, and the vault holds their secrets.
//! The home writes its vault only while it holds one that opened, and
//! never once it halted, when the log refuses its records. One it
//! can't read, for a format it doesn't know or because it doesn't open, it
//! never overwrites: it connects nothing, and answers each `disconnect`
//! unrevoked, until the log shows none of its connections left, when it
//! starts a new vault at the next version, over the old.
//!
//! A connection's vault entry is written before its record, so that a
//! crash between the two leaves an entry that the log doesn't show, which
//! the next start revokes and drops.
//!
//! The vault keeps the user's secrets too (`kept`), whose records follow
//! their entries in the same way, and the connectors' sign-ins, which the
//! connectors change through `Connections::hold_vault`.

pub mod calendar;
pub mod drive;
pub mod dropbox;
pub mod flow;
pub mod google;
pub mod mail;
pub mod microsoft;
pub mod tools;

mod api;
mod kept;
mod mime;
pub(crate) mod oauth;

use std::{
    collections::BTreeMap,
    fmt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use futures_util::future;
use jiff::{Timestamp, fmt::temporal::Pieces, tz::Offset};
use lexe_bot_core::{
    api::{
        BotErrorKind, ConnectClients, HomeConfig, PutVaultRequest, SealedVault,
        VaultResponse,
    },
    ids::{ConnectFlowId, ConnectionId, HomeId},
    log::{
        Body, Connection, ConnectionProvider, ConnectionState, Grant, Outcome,
        RecordRef, SendMode, Unnamed,
    },
    seal::TooLong,
    session::{ConnectionsState, ListedConnector},
    vault::{OAuthEntry, Vault, VaultEntry, VaultError, VaultKey},
};
use lexe_crypto::rng::SysRng;
use secrecy::{ExposeSecret, Secret};
use tokio::sync::watch;

use self::{dropbox::Dropbox, google::Google, microsoft::Microsoft};
use crate::{
    backend::{Backend, BackendError, Backoff, Unreachable},
    home::Home,
    log::{AppendError, HomeLog},
    plan::Answers,
    secrets::Secrets,
};

/// What the agent's tools reach the user's mail and calendar through: the
/// home's connections, a live access token for each, and whether the
/// account lets them reach other people without asking.
#[async_trait]
pub trait ConnectionSource: Send + Sync {
    /// The home's connections that the log doesn't show disconnected.
    fn connections(&self) -> Vec<Connection>;

    /// The sequence number of the log's record that last wrote `connection`
    /// connected: when a flow last connected it.
    fn connected_at(&self, connection: &ConnectionId) -> Option<u64>;

    /// The providers the home connects, as its devices offer them.
    fn providers(&self) -> Vec<ConnectionProvider>;

    /// Waits for the home's connections to start: for the log's check, then
    /// a bounded time. Until they have, [`Self::access_token`] says they are
    /// starting.
    async fn ready(&self);

    /// A live access token for `connection`, refreshed if it has less than
    /// a minute left. One refresh runs at a time for a connection.
    async fn access_token(
        &self,
        connection: &ConnectionId,
    ) -> Result<AccessToken, TokenError>;

    /// Forgets `connection`'s access token, which the provider refused, so
    /// that the next is refreshed.
    fn invalidate(&self, connection: &ConnectionId);

    /// Disconnects `connection` as the user's device does, returning
    /// whether the provider revoked its token, or why nothing changed.
    async fn disconnect(
        &self,
        connection: &ConnectionId,
    ) -> Result<bool, String>;

    /// Where `provider`'s API for `grant` is: its real host, or a fake's
    /// under the config's `connect_url`. `None` for a provider this home
    /// doesn't connect.
    fn api_base(
        &self,
        provider: ConnectionProvider,
        grant: Grant,
    ) -> Option<String>;

    /// Why the home connects nothing now, if it doesn't: a machine home, one
    /// whose vault is unavailable, or one with no provider to connect.
    fn unavailable(&self) -> Option<String>;

    /// The account's `send` setting as the log holds it now.
    fn send_mode(&self) -> SendMode;

    /// The connection for `grant`: the one of those that grant it that
    /// `account` names ([`Connection::named`]), or else the only working one
    /// that grants it. A broken connection grants nothing until it is
    /// connected again.
    fn resolve(
        &self,
        grant: Grant,
        account: Option<&str>,
    ) -> Result<Connection, ResolveError> {
        let connections = self.connections();
        let granting = connections
            .iter()
            .filter(|connection| connection.grants.contains(&grant))
            .filter(|connection| {
                matches!(
                    connection.state,
                    ConnectionState::Connected | ConnectionState::Broken { .. }
                )
            })
            .cloned()
            .collect::<Vec<_>>();
        let working = granting
            .iter()
            .filter(|connection| connection.state == ConnectionState::Connected)
            .collect::<Vec<_>>();
        let names = || {
            let names = working.iter().map(|c| c.name(&connections));
            names.collect::<Vec<_>>()
        };

        let found = match account {
            Some(account) =>
                match Connection::named(&granting, account, None) {
                    Ok(found) => Some(found),
                    Err(Unnamed::Nothing) => None,
                    Err(Unnamed::Several { names }) =>
                        return Err(ResolveError::SharedAddress { names }),
                },
            None => match working[..] {
                [] => None,
                [only] => Some(only),
                _ => return Err(ResolveError::Ambiguous { names: names() }),
            },
        };
        let broken = |connection: &Connection| ResolveError::Broken {
            name: connection.name(&connections),
        };
        match found {
            Some(found) if found.state == ConnectionState::Connected =>
                Ok(found.clone()),
            Some(found) => Err(broken(found)),
            None if !working.is_empty() =>
                Err(ResolveError::NoSuchAccount { names: names() }),
            // None works, so a broken one, if any, is the one to connect again.
            None =>
                Err(granting.first().map_or(ResolveError::NotConnected, broken)),
        }
    }
}

/// A provider's access token, which is secret.
#[derive(Clone)]
pub struct AccessToken(Secret<String>);

/// Why [`ConnectionSource::resolve`] found no connection.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ResolveError {
    /// None grants it: the agent may offer to connect one.
    #[error("No connection grants this; offer to connect one")]
    NotConnected,
    /// None of those that grant it is the account named; these, by name,
    /// work.
    #[error("No connection of that name grants this; these do: {names:?}")]
    NoSuchAccount { names: Vec<String> },
    /// Several grant it, and no account was named.
    #[error("Several connections grant this; name one of {names:?}")]
    Ambiguous { names: Vec<String> },
    /// Several that grant it are at the address named.
    #[error(
        "Several connections at that address grant this; name one of \
         {names:?}"
    )]
    SharedAddress { names: Vec<String> },
    /// The one named, or the only one, is broken.
    #[error("The connection to {name} is broken; offer to connect it again")]
    Broken { name: String },
}

/// Why there is no access token.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum TokenError {
    /// The log shows no such connection of this home, or shows it
    /// disconnected.
    #[error("No such connection")]
    NotConnected,
    /// The provider refused its token, until the user connects it again.
    #[error("{why}")]
    Broken { why: String },
    /// The home can't use it now, as `why` says.
    #[error("{why}")]
    Unavailable { why: String },
    /// Reaching the provider failed; a later try may succeed.
    #[error("{why}")]
    Failed { why: String },
}

/// Why a call to a provider's API failed, in words for the model, which
/// carry nothing of the request.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ApiError {
    /// There is no access token.
    #[error(transparent)]
    Token(#[from] TokenError),
    /// The provider refused, and would again until something changes.
    #[error("{0}")]
    Refused(String),
    /// The provider is busy or failing; a later try may succeed.
    #[error("{0}")]
    Later(String),
}

/// What became of a write sent to a provider. One that never left, or
/// that the provider refused, is an [`ApiError`] instead: nothing happened.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Wrote<T> {
    /// It happened, and the provider answered `T`.
    Done(T),
    /// It happened, but the provider's answer couldn't be read.
    Unread,
    /// It left, but no whole answer came back, so it may have happened.
    Unanswered,
}

/// A moment, with the offset it is told in: an RFC 3339 time, as the tools
/// take and give them.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Moment {
    pub at: Timestamp,
    pub offset: Offset,
}

/// How a flow's authorization URL has the user sign in, where the provider
/// can be told.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SignIn {
    /// The address of the account to suggest.
    pub hint: Option<String>,
    /// Whether whoever is signed in at the provider's site signs in again:
    /// one more account is wanted, or one there is connected already.
    pub afresh: bool,
}

/// A provider's OAuth, as a home's connections use it.
#[async_trait]
pub trait OAuthProvider: Send + Sync {
    fn provider(&self) -> ConnectionProvider;

    /// The scopes that `grant` needs.
    fn scopes(&self, grant: Grant) -> &'static [&'static str];

    /// Where its API for `grant` is.
    fn api_base(&self, grant: Grant) -> Option<&str>;

    /// The URL that asks the user for `grants`, in the flow of `state`,
    /// whose verifier's S256 challenge is `challenge`, signing in as
    /// `sign_in` asks where the provider can.
    fn authorize_url(
        &self,
        grants: &[Grant],
        state: &str,
        challenge: &str,
        sign_in: &SignIn,
    ) -> String;

    /// Redeems `code` with `verifier`.
    async fn redeem(
        &self,
        code: &str,
        verifier: &str,
    ) -> Result<Redeemed, OAuthError>;

    async fn refresh(
        &self,
        refresh_token: &str,
    ) -> Result<Refreshed, OAuthError>;

    /// Revokes the grant that `refresh_token` holds, if the provider can,
    /// returning whether it did.
    async fn revoke(&self, refresh_token: &str) -> Result<bool, OAuthError>;

    /// Why the user's sign-in failed, for the OAuth `error` its redirect
    /// carried, in words they can act on.
    fn refusal_why(&self, error: &str) -> String;

    /// Why a sign-in whose token gives none of the grants asked in full,
    /// `ungiven`, such as "your mail and your calendar", connected nothing,
    /// in words the user can act on.
    fn ungranted_why(&self, ungiven: &str) -> String;
}

/// A redeemed code: the account, and its tokens, which are secret.
pub struct Redeemed {
    /// The account's id at the provider, which never changes.
    pub subject: String,
    pub address: String,
    pub refresh_token: String,
    pub access: Access,
    /// The scopes the user gave, spelled as [`OAuthProvider::scopes`]
    /// spells those it names.
    pub scopes: Vec<String>,
}

/// A refresh: a new access token, and a new refresh token if the provider
/// replaced it.
pub struct Refreshed {
    pub access: Access,
    pub refresh_token: Option<String>,
}

/// An access token, and when it expires.
#[derive(Clone)]
pub struct Access {
    pub token: AccessToken,
    pub expires_at: Instant,
}

/// Why a provider's OAuth failed.
#[derive(Debug, thiserror::Error)]
pub enum OAuthError {
    /// The provider refused the grant (`invalid_grant`), for good.
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Failed(String),
}

/// A home's connections.
pub struct Connections {
    home: HomeId,
    log: Arc<HomeLog>,
    backend: Arc<Backend>,
    secrets: Arc<Secrets>,
    /// Its vault's key, unless it keeps no vault, which is then
    /// [`VaultState::Absent`] for good.
    key: Option<VaultKey>,
    /// The providers it connects: those the backend gave a client for that
    /// this version implements.
    providers: Vec<Arc<dyn OAuthProvider>>,
    /// The services its connectors may be, which its clients are told.
    listed: Vec<ListedConnector>,
    /// Held across a write and the records that go with it, so that writes
    /// go one at a time, and a connection's state read under it agrees with
    /// its entry.
    vault: tokio::sync::Mutex<VaultState>,
    /// What its clients are told.
    state: watch::Sender<ConnectionsState>,
    /// The access tokens, which stay in memory.
    tokens: Mutex<BTreeMap<ConnectionId, Access>>,
    /// Each connection's refresh, one at a time.
    refreshes: Mutex<BTreeMap<ConnectionId, Arc<tokio::sync::Mutex<()>>>>,
    /// The open flows, which a client cancels or sends again.
    flows: Mutex<BTreeMap<ConnectFlowId, flow::OpenFlow>>,
    /// Whether [`Self::learn_tokens`] has ended.
    learned: watch::Sender<bool>,
    /// Whether [`Self::start`] has ended.
    started: watch::Sender<bool>,
}

/// The vault, as the home holds it.
enum VaultState {
    /// Not read yet.
    Unread,
    /// This home keeps none, as `why` says.
    Absent { why: String },
    /// Opened as version `version`, which the next write follows.
    Open { version: u64, vault: Vault },
    /// Version `version` can't be read, as `why` says, so it is never
    /// overwritten.
    Unreadable { version: u64, why: String },
}

/// The vault, held for a change of the connectors' entries, which waits
/// for every other change of the vault, and they for it.
pub(crate) struct HeldVault<'a> {
    connections: &'a Connections,
    held: tokio::sync::MutexGuard<'a, VaultState>,
}

/// Why a write of the vault failed.
#[derive(Debug, thiserror::Error)]
enum WriteError {
    #[error("Cloud's connected accounts are unavailable")]
    Unavailable,
    #[error("Cloud has stopped. {0}")]
    Halted(String),
    #[error("Cloud has no room for more connections and secrets ({0})")]
    TooLong(#[from] TooLong),
    #[error("Couldn't save your connections and secrets. Error: {0}")]
    Backend(#[from] BackendError),
    #[error(
        "Other changes kept saving at the same time, so Cloud couldn't save \
         your connections and secrets"
    )]
    Conflicts,
}

/// The retries of one write of the vault, which end
/// [`Connections::RETRY_FOR`] after its first transient failure.
struct Retries<'a> {
    log: &'a HomeLog,
    backoff: Backoff,
    unreachable: Unreachable,
    /// When the retries end, set at the first failure.
    until: Option<tokio::time::Instant>,
}

impl AccessToken {
    pub fn new(token: String) -> Self {
        Self(Secret::new(token))
    }

    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }
}

/// Redacts the token.
impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken(..)")
    }
}

impl Moment {
    /// `text`, an RFC 3339 time with an offset.
    pub fn parse(text: &str) -> Result<Self, String> {
        let at = text.parse::<Timestamp>().map_err(|_| {
            format!(
                "{text:?} isn't an RFC 3339 time with an offset, such as \
                 2026-11-20T09:00:00+01:00"
            )
        })?;
        let pieces = Pieces::parse(text).ok();
        let offset = pieces.and_then(|pieces| pieces.to_numeric_offset());
        Ok(Self {
            at,
            offset: offset.unwrap_or(Offset::UTC),
        })
    }
}

impl fmt::Display for Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.at.display_with_offset(self.offset))
    }
}

impl<T> Wrote<T> {
    /// `f` of what the provider answered.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Wrote<U> {
        match self {
            Self::Done(done) => Wrote::Done(f(done)),
            Self::Unread => Wrote::Unread,
            Self::Unanswered => Wrote::Unanswered,
        }
    }
}

impl Access {
    /// How long before it expires a token is refreshed.
    const MARGIN: Duration = Duration::from_secs(60);

    /// `token`, which expires in `expires_in` seconds.
    pub fn new(token: String, expires_in: u64) -> Self {
        Self {
            token: AccessToken::new(token),
            expires_at: Instant::now() + Duration::from_secs(expires_in),
        }
    }

    /// Whether it has at least [`Self::MARGIN`] left.
    fn is_live(&self) -> bool {
        Instant::now() + Self::MARGIN < self.expires_at
    }
}

/// The providers a home with `config` connects: each the backend gave a
/// client for, in `clients`, that this version implements, at its real
/// endpoints, or at fakes under the config's `connect_url`.
pub fn providers(
    config: &HomeConfig,
    clients: &ConnectClients,
) -> Vec<Arc<dyn OAuthProvider>> {
    let backend = config.backend_url.trim_end_matches('/');
    let redirect_uri = format!("{backend}/v1/connect/return");
    let mut providers = Vec::<Arc<dyn OAuthProvider>>::new();
    if let Some(client) = &clients.google
        && let Some(endpoints) = helpers::endpoints(
            config,
            google::Endpoints::fake,
            google::Endpoints::real,
        )
    {
        let redirect_uri = redirect_uri.clone();
        let google = Google::new(client.clone(), redirect_uri, endpoints);
        providers.push(Arc::new(google));
    }
    if let Some(client) = &clients.microsoft
        && let Some(endpoints) = helpers::endpoints(
            config,
            microsoft::Endpoints::fake,
            microsoft::Endpoints::real,
        )
    {
        let redirect_uri = redirect_uri.clone();
        let microsoft = Microsoft::new(client.clone(), redirect_uri, endpoints);
        providers.push(Arc::new(microsoft));
    }
    if let Some(client) = &clients.dropbox
        && let Some(endpoints) = helpers::endpoints(
            config,
            dropbox::Endpoints::fake,
            dropbox::Endpoints::real,
        )
    {
        let dropbox = Dropbox::new(client.clone(), redirect_uri, endpoints);
        providers.push(Arc::new(dropbox));
    }
    providers
}

impl Connections {
    /// How many times a write of the vault reads it again after another
    /// write came first.
    const WRITE_TRIES: usize = 3;
    /// How long a write of the vault tries the backend again, from its
    /// first failure. Every tool that refreshes a token waits behind the
    /// write, so this is bounded.
    pub(crate) const RETRY_FOR: Duration = if cfg!(test) {
        Duration::from_secs(2)
    } else {
        Duration::from_secs(120)
    };
    /// How long a tool or a connect flow waits for [`Self::start`] to end,
    /// once the log is checked, before it is told that connections are
    /// starting. It covers the start's read of the vault, the only call
    /// most starts make.
    pub(crate) const START_WAIT: Duration = if cfg!(test) {
        Duration::from_secs(2)
    } else {
        Backend::TIMEOUT
    };
    /// Why a connection has no token, and a flow opens none, until
    /// [`Self::start`] ends.
    const STARTING: &str =
        "Cloud is still loading your connections, so try again soon";
    /// How long [`Self::revoke_held`] waits for the provider.
    const REVOKE_WAIT: Duration = Duration::from_secs(10);

    /// The connections of home `home`, which keeps its vault at the backend
    /// under `vault`'s key, unless `vault` says why it keeps none, and whose
    /// connectors may be the services `listed`.
    pub(crate) fn new(
        home: HomeId,
        vault: Result<VaultKey, String>,
        log: Arc<HomeLog>,
        backend: Arc<Backend>,
        secrets: Arc<Secrets>,
        providers: Vec<Arc<dyn OAuthProvider>>,
        listed: Vec<ListedConnector>,
    ) -> Self {
        let learned = watch::channel(vault.is_err()).0;
        let started = watch::channel(vault.is_err()).0;
        let (vault, key) = match vault {
            Ok(key) => (VaultState::Unread, Some(key)),
            Err(why) => (VaultState::Absent { why }, None),
        };
        let state = watch::channel(Self::shown(&vault, &providers, &listed)).0;
        Self {
            home,
            log,
            backend,
            secrets,
            key,
            providers,
            listed,
            vault: tokio::sync::Mutex::new(vault),
            state,
            tokens: Mutex::new(BTreeMap::new()),
            refreshes: Mutex::new(BTreeMap::new()),
            flows: Mutex::new(BTreeMap::new()),
            learned,
            started,
        }
    }

    /// Whether a panic poisoned one of its locks.
    pub(crate) fn is_poisoned(&self) -> bool {
        self.tokens.is_poisoned()
            || self.refreshes.is_poisoned()
            || self.flows.is_poisoned()
    }

    /// Learns the tokens and the user's secrets of the vault that `read`
    /// holds, read at the home's start, so that a turn before
    /// [`Self::start`] sends none of them out.
    /// It changes no connection. The read comes before the log is checked,
    /// but a vault that the check would reject only widens the scrub, which
    /// is harmless. If the read failed, the tokens stay unknown until the
    /// start.
    pub(crate) fn learn_tokens(&self, read: Result<VaultResponse, String>) {
        let vault =
            read.and_then(|read| self.unseal(read).map_err(|e| e.to_string()));
        match vault {
            Ok(vault) => self.learn(&vault),
            Err(e) => tracing::warn!("Failed to learn the vault's tokens: {e}"),
        }
        self.learned.send_replace(true);
    }

    /// Resolves once the home has learned the vault's tokens, or failed to,
    /// or keeps no vault.
    pub(crate) async fn tokens_learned(&self) {
        let mut learned = self.learned.subscribe();
        let _ = learned.wait_for(|learned| *learned).await;
    }

    /// Resolves once [`Self::start`] has ended, or at once if the home
    /// keeps no vault.
    pub(crate) async fn until_started(&self) {
        let mut started = self.started.subscribe();
        let _ = started.wait_for(|started| *started).await;
    }

    /// Whether a tool or a flow waits for the start.
    #[cfg(test)]
    pub(crate) fn waited_on(&self) -> bool {
        self.started.receiver_count() > 0
    }

    /// How many flows are open.
    #[cfg(test)]
    pub(crate) fn open_flows(&self) -> usize {
        self.flows.lock().unwrap().len()
    }

    /// What clients are told, as it changes.
    pub(crate) fn subscribe(&self) -> watch::Receiver<ConnectionsState> {
        self.state.subscribe()
    }

    /// Reads the vault and squares it with the log: revokes and drops each
    /// entry the log doesn't show, or shows disconnected, then writes
    /// `disconnected` for each live connection of a known provider whose
    /// entry the vault lacks. Squares the user's secrets as well
    /// ([`Vault::square_secrets`]), writing each that the vault lacks
    /// deleted. A model behind the log would drop live connections and
    /// secrets, so this runs once, after the start's catch-up. Tries the
    /// backend until it answers.
    pub(crate) async fn start(&self) {
        let mut held = self.vault.lock().await;
        if !matches!(*held, VaultState::Unread) {
            return;
        }
        let read = self.read().await;
        *held = match read {
            Ok(read) => self.open(read),
            Err(e) => VaultState::Absent {
                why: format!(
                    "Cloud couldn't load your connected accounts from \
                     lexe.bot's server. Error: {e}"
                ),
            },
        };

        // Google revokes per account, so an entry whose account another
        // entry still holds isn't revoked.
        let (changed, unheld) = match &mut *held {
            VaultState::Open { vault, .. } => {
                let (pruned, squared) = self.log.read(|model| {
                    let pruned = vault.prune(model, &self.home);
                    (pruned, vault.square_secrets(model, &self.home))
                });
                let unheld = pruned.iter().filter(|entry| {
                    let (provider, subject) = (entry.provider, &entry.subject);
                    let mut held = helpers::entries(vault);
                    !held.any(|e| helpers::is_account(e, provider, subject))
                });
                let unheld = unheld.cloned().collect::<Vec<_>>();
                (!pruned.is_empty() || squared, unheld)
            }
            _ => (false, Vec::new()),
        };
        for entry in &unheld {
            self.revoke(entry).await;
        }
        if changed {
            let square = |vault: &mut Vault| {
                self.log.read(|model| {
                    let _ = vault.prune(model, &self.home);
                    vault.square_secrets(model, &self.home);
                });
            };
            if let Err(e) = self.write(&mut held, square).await {
                tracing::warn!("Failed to save the squared vault: {e}");
            }
        }
        if let VaultState::Open { vault, .. } = &*held {
            let (lost, lost_secrets) = self.log.read(|model| {
                let mine = model.connections().filter(|connection| {
                    connection.home == self.home
                        && !connection.state.is_disconnected()
                        && connection.provider != ConnectionProvider::Unknown
                });
                let lost = mine.filter(|connection| {
                    !helpers::entries(vault)
                        .any(|e| e.connection == connection.id)
                });
                let lost_secrets = model.secrets(&self.home).filter(|kept| {
                    !vault.secrets().any(|entry| entry.name == kept.name)
                });
                (
                    lost.cloned().collect::<Vec<_>>(),
                    lost_secrets.cloned().collect::<Vec<_>>(),
                )
            });
            let disconnected = lost.into_iter().map(|connection| {
                helpers::disconnected(connection, false, None)
            });
            let deleted = lost_secrets
                .into_iter()
                .map(|kept| kept::deleted(self.home, kept.name));
            let bodies = disconnected.chain(deleted).collect::<Vec<_>>();
            if let Err(e) = self.log.append(bodies).await {
                tracing::warn!("Failed to record what the vault lost: {e}");
            }
        }
        self.restart_if_none_left(&mut held);
        // A tool that waited for the start reads what the clients are told,
        // so this comes first.
        self.show(&held);
        self.started.send_replace(true);
    }

    /// Answers request `re`, a `disconnect` of connection `id`, by
    /// [`Self::end`].
    pub(crate) async fn disconnect(
        &self,
        re: RecordRef,
        id: ConnectionId,
    ) -> Result<Answers, AppendError> {
        Ok(match self.end(id, Some(re)).await? {
            Ok(_) => Answers {
                bodies: Vec::new(),
                answered: vec![(re, Outcome::Done)],
            },
            Err(why) => Answers::refused([re], why),
        })
    }

    /// Disconnects connection `id`, answering request `re` if one asked:
    /// revokes its token if the vault has it and the provider can, drops it
    /// from the vault, and writes it `disconnected`. Waits for the vault's
    /// first read. Returns whether the provider revoked the token, or why
    /// nothing changed.
    async fn end(
        &self,
        id: ConnectionId,
        re: Option<RecordRef>,
    ) -> Result<Result<bool, &'static str>, AppendError> {
        let connection = self.log.read(|model| model.connection(&id).cloned());
        let connection = match connection {
            Some(connection) if connection.home != self.home =>
                return Ok(Err("This connection belongs to another home")),
            Some(connection) if connection.state.is_disconnected() =>
                return Ok(Err("This account is already disconnected")),
            Some(connection) => connection,
            None => return Ok(Err("This connection doesn't exist")),
        };
        self.until_started().await;
        let mut held = self.vault.lock().await;

        let entry = match &*held {
            VaultState::Open { vault, .. } => helpers::entries(vault)
                .find(|e| e.connection == id)
                .cloned(),
            _ => None,
        };
        let mut revoked = false;
        if let Some(entry) = &entry {
            revoked = self.revoke(entry).await;
            let drop_entry = |vault: &mut Vault| {
                vault.entries.retain(|entry| {
                    !matches!(entry, VaultEntry::OAuth(e) if e.connection == id)
                });
            };
            if let Err(e) = self.write(&mut held, drop_entry).await {
                // The record below has the next start drop it; a halted
                // home writes neither.
                tracing::warn!("Failed to drop a connection's token: {e}");
            }
        }
        self.tokens.lock().unwrap().remove(&id);

        let body = helpers::disconnected(connection, revoked, re);
        self.log.append(vec![body]).await?;
        self.restart_if_none_left(&mut held);
        self.show(&held);
        Ok(Ok(revoked))
    }

    /// Waits for the start if it hasn't ended, as a tool does, for a flow
    /// begun before it, as by the press that woke the home; then says why
    /// no flow may connect now, if none may.
    pub(crate) async fn wait_to_connect(&self) -> Result<(), String> {
        if !*self.started.borrow() {
            self.ready().await;
        }
        self.closed().map_or(Ok(()), Err)
    }

    /// The vault, held, once no other change of it is under way. It may not
    /// be read yet, so a change that needs it read waits for
    /// [`Self::until_started`] first.
    pub(crate) async fn hold_vault(&self) -> HeldVault<'_> {
        HeldVault {
            connections: self,
            held: self.vault.lock().await,
        }
    }

    /// Cancels flow `flow`, if it is open, by aborting its task. A shielded
    /// task is not aborted, and undoes what it kept instead.
    pub(crate) fn cancel(&self, flow: &ConnectFlowId) {
        let open = self.flows.lock().unwrap().remove(flow);
        if let Some(task) = open.and_then(|open| open.task) {
            task.abort();
        }
    }

    /// The provider `provider`, if this home connects it.
    fn provider(
        &self,
        provider: ConnectionProvider,
    ) -> Option<&Arc<dyn OAuthProvider>> {
        self.providers.iter().find(|p| p.provider() == provider)
    }

    /// Why no flow may connect now, as the clients are told, if none may.
    fn closed(&self) -> Option<String> {
        match &*self.state.borrow() {
            ConnectionsState::Ready { .. } => None,
            ConnectionsState::Starting => Some(Self::STARTING.to_owned()),
            ConnectionsState::Unavailable { why } => Some(why.clone()),
            ConnectionsState::Unknown => Some("Connections are unknown".into()),
        }
    }

    /// Connection `id`, if the log shows it this home's and connected, or
    /// else why it has no token.
    fn connected(&self, id: &ConnectionId) -> Result<Connection, TokenError> {
        let connection = self.log.read(|model| model.connection(id).cloned());
        let connection = connection
            .filter(|connection| connection.home == self.home)
            .ok_or(TokenError::NotConnected)?;
        match &connection.state {
            ConnectionState::Connected => Ok(connection),
            ConnectionState::Broken { why } =>
                Err(TokenError::Broken { why: why.clone() }),
            ConnectionState::Disconnected { .. } =>
                Err(TokenError::NotConnected),
            ConnectionState::Unknown => Err(TokenError::Unavailable {
                why: "A newer lexebot set this connection's state".to_owned(),
            }),
        }
    }

    /// Keeps the connection that `redeemed`, at `provider`, makes: as the
    /// connection this home already has to the account, unless
    /// disconnected, which keeps its id, or as a new one. It grants those of
    /// `covered`, the grants the token gives in full, that are `asked` or
    /// that the connection had, as the token also covers what the account
    /// gave lexe.bot elsewhere. Writes the vault, then the record. Another
    /// account at the address of one the home has at the same provider is
    /// refused: a model names a connection by its address and provider at
    /// most.
    async fn add(
        &self,
        provider: ConnectionProvider,
        asked: &[Grant],
        covered: Vec<Grant>,
        redeemed: Redeemed,
    ) -> Result<ConnectionId, String> {
        let failed = |why: String| {
            tracing::warn!("Failed to keep a connection: {why}");
            why
        };
        let mut held = self.vault.lock().await;
        let VaultState::Open { vault, .. } = &*held else {
            let why = "Cloud's connected accounts are unavailable";
            return Err(failed(why.to_owned()));
        };
        let subject = &redeemed.subject;
        let same = |e: &&OAuthEntry| helpers::is_account(e, provider, subject);
        let existing = helpers::entries(vault).filter(same).find_map(|entry| {
            self.log.read(|model| {
                let connection = model.connection(&entry.connection)?;
                let live = connection.home == self.home
                    && !connection.state.is_disconnected();
                live.then(|| (connection.id, connection.grants.clone()))
            })
        });
        let (existing, had) = existing.unzip();
        let had = had.unwrap_or_default();
        let grants = covered
            .into_iter()
            .filter(|grant| asked.contains(grant) || had.contains(grant))
            .collect::<Vec<_>>();

        let address = redeemed.address.trim();
        let other = self.connections().into_iter().any(|connection| {
            Some(connection.id) != existing
                && connection.provider == provider
                && connection.address.trim().eq_ignore_ascii_case(address)
        });
        if other {
            let at = provider.name();
            return Err(format!(
                "{address} is already connected through {at}. Disconnect \
                 {address} first to connect this account"
            ));
        }

        let id = existing
            .unwrap_or_else(|| ConnectionId::from_rng(&mut SysRng::new()));

        // The entry replaces any of the account's, keeping what this
        // version doesn't know of its own.
        let entry = |vault: &Vault| OAuthEntry {
            connection: id,
            provider,
            subject: subject.clone(),
            refresh_token: redeemed.refresh_token.clone(),
            scopes: redeemed.scopes.clone(),
            rest: helpers::entries(vault)
                .find(|e| e.connection == id)
                .map(|e| e.rest.clone())
                .unwrap_or_default(),
        };
        let keep = |vault: &mut Vault| {
            let entry = entry(vault);
            vault.entries.retain(|e| match e {
                VaultEntry::OAuth(e) =>
                    e.connection != id
                        && !helpers::is_account(e, provider, subject),
                VaultEntry::Secret(_)
                | VaultEntry::Connector(_)
                | VaultEntry::DcrClient(_)
                | VaultEntry::Unknown(_) => true,
            });
            vault.entries.push(VaultEntry::OAuth(entry));
        };
        self.write(&mut held, keep)
            .await
            .map_err(|e| failed(e.to_string()))?;
        self.tokens.lock().unwrap().insert(id, redeemed.access);

        let connection = Connection {
            id,
            home: self.home,
            provider,
            address: redeemed.address,
            grants,
            state: ConnectionState::Connected,
        };
        let body = Body::Connection {
            connection,
            re: None,
        };
        self.log.append(vec![body]).await.map_err(|e| {
            failed(format!("Saving the connection failed: {e}"))
        })?;
        Ok(id)
    }

    /// Reads the vault, trying again while the backend fails for a while.
    /// Fails if the backend keeps none.
    async fn read(&self) -> Result<VaultResponse, BackendError> {
        let mut backoff = Backoff::new();
        let mut unreachable = Unreachable::new("the vault", &self.backend);
        loop {
            match self.backend.vault(self.home).await {
                Err(e) if e.is_transient() => {
                    unreachable.failed(&e);
                    backoff.wait().await;
                }
                read => return read,
            }
        }
    }

    /// The vault `read` holds, learning its tokens as secrets.
    fn open(&self, read: VaultResponse) -> VaultState {
        let version = read.version;
        match self.unseal(read) {
            Ok(vault) => {
                self.learn(&vault);
                VaultState::Open { version, vault }
            }
            Err(e) => {
                tracing::warn!("This home's vault doesn't open: {e}");
                let why = match e {
                    VaultError::Format(_) =>
                        "A newer lexebot saved your connected accounts, so \
                         update lexebot to use the accounts",
                    VaultError::Open(_) | VaultError::Malformed =>
                        "Cloud couldn't open your connected accounts",
                };
                VaultState::Unreadable {
                    version,
                    why: why.to_owned(),
                }
            }
        }
    }

    /// The vault that `read` holds.
    fn unseal(&self, read: VaultResponse) -> Result<Vault, VaultError> {
        let VaultResponse { version, sealed } = read;
        match sealed {
            None if version == 0 => Ok(Vault::default()),
            None => Err(VaultError::Malformed),
            Some(SealedVault(sealed)) => match &self.key {
                Some(key) => key.open(version, &sealed),
                // Never read: the vault is absent for good.
                None => Err(VaultError::Malformed),
            },
        }
    }

    /// Learns `vault`'s tokens, its connectors' tokens and client secrets,
    /// and the user's secrets in it as secrets, which nothing the home sends
    /// out carries.
    fn learn(&self, vault: &Vault) {
        for entry in helpers::entries(vault) {
            self.secrets.add(&entry.refresh_token);
        }
        for entry in vault.connectors() {
            let access = entry.access_token.as_ref().map(|kept| &kept.token);
            for token in entry.refresh_token.iter().chain(access) {
                self.secrets.add(token);
            }
        }
        for client in vault.dcr_clients() {
            if let Some(secret) = &client.client_secret {
                self.secrets.add(secret);
            }
        }
        for entry in vault.secrets() {
            self.secrets.add_user(&entry.value);
        }
    }

    /// Writes `change` of the vault as its next version, unless the home
    /// halted. If another write came first, reads the vault again and
    /// applies `change` to it, at most [`Self::WRITE_TRIES`] times, so
    /// `change` must be idempotent. Tries the backend again while it fails
    /// transiently ([`Retries`]).
    async fn write(
        &self,
        held: &mut VaultState,
        change: impl Fn(&mut Vault),
    ) -> Result<(), WriteError> {
        let mut retries = Retries::new(self);
        for _ in 0..Self::WRITE_TRIES {
            if let Some(why) = self.log.halted() {
                return Err(WriteError::Halted(why));
            }
            let VaultState::Open { version, vault } = &*held else {
                return Err(WriteError::Unavailable);
            };
            let mut next = vault.clone();
            change(&mut next);
            let version = version + 1;
            // Never written: the vault is absent for good.
            let key = self.key.as_ref().ok_or(WriteError::Unavailable)?;
            let sealed = key.seal(&mut SysRng::new(), version, &next)?;
            let put = PutVaultRequest {
                home: self.home,
                version,
                sealed: SealedVault(sealed),
            };
            match retries.call(|| self.backend.put_vault(&put)).await {
                Ok(()) => {
                    *held = VaultState::Open {
                        version,
                        vault: next,
                    };
                    return Ok(());
                }
                Err(e) if e.kind() == Some(BotErrorKind::Conflict) => {
                    let read =
                        retries.call(|| self.backend.vault(self.home)).await?;
                    *held = self.open(read);
                    self.show(held);
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(WriteError::Conflicts)
    }

    /// Revokes each grant of the vault this home holds, at once, writing
    /// nothing, and giving up after [`Self::REVOKE_WAIT`]: as its account
    /// was reset, whose vaults the backend deletes.
    pub(crate) async fn revoke_held(&self) {
        let revoking = async {
            let held = self.vault.lock().await;
            if let VaultState::Open { vault, .. } = &*held {
                let revokes = helpers::entries(vault).map(|e| self.revoke(e));
                future::join_all(revokes).await;
            }
        };
        let wait = Self::REVOKE_WAIT;
        if tokio::time::timeout(wait, revoking).await.is_err() {
            tracing::warn!(
                "Stopped revoking the vault's tokens after {wait:?}"
            );
        }
    }

    /// Revokes `entry`'s grant, if its provider is one this home connects,
    /// returning whether it did.
    async fn revoke(&self, entry: &OAuthEntry) -> bool {
        let Some(provider) = self.provider(entry.provider) else {
            return false;
        };
        match provider.revoke(&entry.refresh_token).await {
            Ok(revoked) => revoked,
            Err(e) => {
                let id = entry.connection;
                tracing::warn!("Failed to revoke connection {id}'s token: {e}");
                false
            }
        }
    }

    /// Starts a new vault over an unreadable one once the log shows none of
    /// the home's connections, connectors or secrets left.
    fn restart_if_none_left(&self, held: &mut VaultState) {
        let VaultState::Unreadable { version, .. } = *held else {
            return;
        };
        let left = self.log.read(|model| {
            let connected = model.connections().any(|connection| {
                connection.home == self.home
                    && !connection.state.is_disconnected()
            });
            let added = model.connectors().any(|connector| {
                connector.home == self.home && !connector.state.is_removed()
            });
            connected || added || model.secrets(&self.home).next().is_some()
        });
        if !left {
            tracing::info!("Nothing is left in the vault; starting a new one");
            *held = VaultState::Open {
                version,
                vault: Vault::default(),
            };
        }
    }

    /// Tells the clients what `held` lets the home do.
    fn show(&self, held: &VaultState) {
        let state = Self::shown(held, &self.providers, &self.listed);
        self.state.send_if_modified(|shown| {
            let changed = *shown != state;
            *shown = state;
            changed
        });
    }

    fn shown(
        held: &VaultState,
        providers: &[Arc<dyn OAuthProvider>],
        listed: &[ListedConnector],
    ) -> ConnectionsState {
        match held {
            VaultState::Open { .. } => {
                let providers = providers.iter().map(|p| p.provider());
                ConnectionsState::ready(providers.collect(), listed.to_vec())
            }
            VaultState::Unread => ConnectionsState::Starting,
            VaultState::Absent { why } | VaultState::Unreadable { why, .. } =>
                ConnectionsState::Unavailable { why: why.clone() },
        }
    }

    /// Writes connection `id` broken, as `why` says, if the log still shows
    /// it connected, and returns why it has no token.
    async fn break_connection(
        &self,
        id: &ConnectionId,
        why: String,
    ) -> TokenError {
        self.tokens.lock().unwrap().remove(id);
        // A disconnect holds the vault from its revocation through its
        // record, so a refusal that its revocation caused finds the
        // connection disconnected under the lock.
        let _held = self.vault.lock().await;
        let connection = match self.connected(id) {
            Ok(connection) => connection,
            Err(e) => return e,
        };
        let body = Body::Connection {
            connection: Connection {
                state: ConnectionState::Broken { why: why.clone() },
                ..connection
            },
            re: None,
        };
        if let Err(e) = self.log.append(vec![body]).await {
            tracing::warn!("Failed to write connection {id} broken: {e}");
        }
        TokenError::Broken { why }
    }

    /// Refreshes connection `id`'s access token, at `provider`.
    async fn refresh(
        &self,
        id: &ConnectionId,
        provider: &Arc<dyn OAuthProvider>,
    ) -> Result<Access, TokenError> {
        let refresh_token = {
            // The start holds the vault until it ends, however long the
            // backend takes, so a refresh doesn't wait for it, unless the
            // start shows the connections ready, its last step.
            if !*self.started.borrow() && self.closed().is_some() {
                let why = Self::STARTING.to_owned();
                return Err(TokenError::Unavailable { why });
            }
            let held = self.vault.lock().await;
            // A disconnect may have dropped the entry and written its record
            // while this waited for the lock, so read the state again.
            self.connected(id)?;
            let entry = match &*held {
                VaultState::Open { vault, .. } =>
                    helpers::entries(vault).find(|e| e.connection == *id),
                VaultState::Unread =>
                    return Err(TokenError::Unavailable {
                        why: Self::STARTING.to_owned(),
                    }),
                VaultState::Absent { why }
                | VaultState::Unreadable { why, .. } =>
                    return Err(TokenError::Unavailable { why: why.clone() }),
            };
            let entry = entry.ok_or_else(|| TokenError::Unavailable {
                why: "This home lost the connection's token".to_owned(),
            })?;
            entry.refresh_token.clone()
        };
        let refreshed = match provider.refresh(&refresh_token).await {
            Ok(refreshed) => refreshed,
            Err(OAuthError::Refused(why)) =>
                return Err(self.break_connection(id, why).await),
            Err(OAuthError::Failed(why)) =>
                return Err(TokenError::Failed { why }),
        };
        self.secrets.add(refreshed.access.token.expose());
        if let Some(rotated) = refreshed.refresh_token
            && rotated != refresh_token
        {
            self.secrets.add(&rotated);
            let mut held = self.vault.lock().await;
            let rotate = |vault: &mut Vault| {
                for entry in &mut vault.entries {
                    if let VaultEntry::OAuth(entry) = entry
                        && entry.connection == *id
                    {
                        entry.refresh_token = rotated.clone();
                    }
                }
            };
            if let Err(e) = self.write(&mut held, &rotate).await {
                tracing::warn!("Failed to save a replaced refresh token: {e}");
                // The old token may be dead, so the next refresh sends the
                // new one, which the next write saves.
                if let VaultState::Open { vault, .. } = &mut *held {
                    rotate(vault);
                }
            }
        }
        Ok(refreshed.access)
    }
}

#[async_trait]
impl ConnectionSource for Connections {
    fn connections(&self) -> Vec<Connection> {
        self.log.read(|model| {
            let mine = model.connections().filter(|connection| {
                connection.home == self.home
                    && !connection.state.is_disconnected()
            });
            mine.cloned().collect()
        })
    }

    fn connected_at(&self, id: &ConnectionId) -> Option<u64> {
        self.log.read(|model| model.connected_at(id))
    }

    fn providers(&self) -> Vec<ConnectionProvider> {
        self.providers.iter().map(|p| p.provider()).collect()
    }

    async fn ready(&self) {
        // The start begins once the log is checked, which fails only once
        // the home stops or halts.
        if self.log.checked().await.is_ok() {
            let started = self.until_started();
            let _ = tokio::time::timeout(Self::START_WAIT, started).await;
        }
    }

    async fn access_token(
        &self,
        id: &ConnectionId,
    ) -> Result<AccessToken, TokenError> {
        let connection = self.connected(id)?;
        let provider = self.provider(connection.provider).ok_or_else(|| {
            TokenError::Unavailable {
                why: "This home can't reach the connection's provider"
                    .to_owned(),
            }
        })?;
        let cached = |tokens: &BTreeMap<ConnectionId, Access>| {
            let access = tokens.get(id).filter(|access| access.is_live())?;
            Some(access.token.clone())
        };
        if let Some(token) = cached(&self.tokens.lock().unwrap()) {
            return Ok(token);
        }

        let refresh = self
            .refreshes
            .lock()
            .unwrap()
            .entry(*id)
            .or_default()
            .clone();
        let _refreshing = refresh.lock().await;
        if let Some(token) = cached(&self.tokens.lock().unwrap()) {
            return Ok(token);
        }
        let access = self.refresh(id, provider).await?;
        let token = access.token.clone();
        self.tokens.lock().unwrap().insert(*id, access);
        Ok(token)
    }

    fn invalidate(&self, id: &ConnectionId) {
        self.tokens.lock().unwrap().remove(id);
    }

    async fn disconnect(&self, id: &ConnectionId) -> Result<bool, String> {
        match self.end(*id, None).await {
            Ok(ended) => ended.map_err(str::to_owned),
            Err(e) => Err(format!("Saving the disconnect failed: {e}")),
        }
    }

    fn api_base(
        &self,
        provider: ConnectionProvider,
        grant: Grant,
    ) -> Option<String> {
        let base = self.provider(provider)?.api_base(grant)?;
        Some(base.to_owned())
    }

    fn unavailable(&self) -> Option<String> {
        self.closed().or_else(|| {
            let why = "This lexe.bot can't connect mail or calendar yet";
            self.providers.is_empty().then(|| why.to_owned())
        })
    }

    fn send_mode(&self) -> SendMode {
        self.log.read(Home::send_mode)
    }
}

impl HeldVault<'_> {
    /// The vault, if it opened, or else why the home keeps nothing in it.
    pub(crate) fn open(&self) -> Result<&Vault, String> {
        match &*self.held {
            VaultState::Open { vault, .. } => Ok(vault),
            VaultState::Unread => Err(Connections::STARTING.to_owned()),
            VaultState::Absent { why } | VaultState::Unreadable { why, .. } =>
                Err(why.clone()),
        }
    }

    /// Writes `change` of the vault, as [`Connections::write`] does.
    pub(crate) async fn write(
        &mut self,
        change: impl Fn(&mut Vault),
    ) -> Result<(), String> {
        let connections = self.connections;
        let written = connections.write(&mut self.held, change).await;
        written.map_err(|e| e.to_string())
    }

    /// Starts a new vault over an unreadable one if the log shows nothing
    /// left in it ([`Connections::restart_if_none_left`]), and tells the
    /// clients.
    pub(crate) fn restart_if_none_left(&mut self) {
        self.connections.restart_if_none_left(&mut self.held);
        self.connections.show(&self.held);
    }
}

impl<'a> Retries<'a> {
    fn new(connections: &'a Connections) -> Self {
        Self {
            log: &connections.log,
            backoff: Backoff::new(),
            unreachable: Unreachable::new("the vault", &connections.backend),
            until: None,
        }
    }

    /// Calls `call` again while it fails transiently, until the tries end
    /// or the home stops, and returns its last answer.
    async fn call<T, F>(
        &mut self,
        mut call: impl FnMut() -> F,
    ) -> Result<T, BackendError>
    where
        F: Future<Output = Result<T, BackendError>>,
    {
        loop {
            let error = match call().await {
                Err(e) if e.is_transient() => e,
                answer => return answer,
            };
            self.unreachable.failed(&error);
            let until = *self.until.get_or_insert_with(|| {
                tokio::time::Instant::now() + Connections::RETRY_FOR
            });
            tokio::select! {
                () = self.backoff.wait() => (),
                () = tokio::time::sleep_until(until) => return Err(error),
                _ = self.log.ended() => return Err(error),
            }
        }
    }
}

mod helpers {
    use super::*;

    /// A provider's endpoints for `config`: `fake` under its `connect_url`
    /// if it has one, else `real`.
    pub(super) fn endpoints<E>(
        config: &HomeConfig,
        fake: fn(&str) -> Result<E, String>,
        real: fn() -> E,
    ) -> Option<E> {
        let Some(url) = &config.connect_url else {
            return Some(real());
        };
        fake(url)
            .inspect_err(|e| tracing::warn!("The config's connect_url: {e}"))
            .ok()
    }

    /// The OAuth entries of `vault`.
    pub(super) fn entries(vault: &Vault) -> impl Iterator<Item = &OAuthEntry> {
        vault.entries.iter().filter_map(|entry| match entry {
            VaultEntry::OAuth(entry) => Some(entry),
            VaultEntry::Secret(_)
            | VaultEntry::Connector(_)
            | VaultEntry::DcrClient(_)
            | VaultEntry::Unknown(_) => None,
        })
    }

    /// Whether `entry` is of the account `subject` at `provider`.
    pub(super) fn is_account(
        entry: &OAuthEntry,
        provider: ConnectionProvider,
        subject: &str,
    ) -> bool {
        entry.provider == provider && entry.subject == subject
    }

    /// `connection`, disconnected, answering `re` if any.
    pub(super) fn disconnected(
        connection: Connection,
        revoked: bool,
        re: Option<RecordRef>,
    ) -> Body {
        let connection = Connection {
            state: ConnectionState::Disconnected { revoked },
            ..connection
        };
        Body::Connection { connection, re }
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;

    use super::*;
    use crate::test_utils::connections::FakeConnections;

    fn connection(address: &str, grants: &[Grant]) -> Connection {
        Connection {
            id: ConnectionId::from_rng(&mut SysRng::new()),
            home: HomeId::from_array([1; 16]),
            provider: ConnectionProvider::Google,
            address: address.to_owned(),
            grants: grants.to_vec(),
            state: ConnectionState::Connected,
        }
    }

    /// A grant resolves to the connection at the account named, in any
    /// case, or else to the only one with the grant.
    #[test]
    fn resolve_finds_the_connection_for_a_grant() {
        let connections = FakeConnections::new("http://127.0.0.1:1");
        assert_eq!(
            connections.resolve(Grant::Mail, None),
            Err(ResolveError::NotConnected),
        );
        let ada = connection("ada@example.com", &[Grant::Mail]);
        connections.add(ada.clone(), Ok("ada".to_owned()));
        let bob =
            connection("bob@example.com", &[Grant::Mail, Grant::Calendar]);
        connections.add(bob.clone(), Ok("bob".to_owned()));

        assert_eq!(connections.resolve(Grant::Calendar, None), Ok(bob.clone()));
        assert_eq!(
            connections.resolve(Grant::Mail, Some(" Ada@Example.com ")),
            Ok(ada),
        );
        let names = vec!["ada@example.com".to_owned(), bob.address.clone()];
        assert_eq!(
            connections.resolve(Grant::Mail, None),
            Err(ResolveError::Ambiguous {
                names: names.clone(),
            }),
        );
        assert_eq!(
            connections.resolve(Grant::Mail, Some("eve@example.com")),
            Err(ResolveError::NoSuchAccount { names }),
        );
    }

    /// An address at which several connections grant the grant names none
    /// of them, but each one's name, in any case, names it.
    #[test]
    fn a_shared_address_names_no_connection() {
        let connections = FakeConnections::new("http://127.0.0.1:1");
        let both = [Grant::Mail, Grant::Calendar];
        let google = connection("ada@example.com", &both);
        connections.add(google.clone(), Ok("google".to_owned()));
        let microsoft = Connection {
            provider: ConnectionProvider::Microsoft,
            ..connection("Ada@Example.com", &[Grant::Mail])
        };
        connections.add(microsoft.clone(), Ok("microsoft".to_owned()));

        assert_eq!(
            connections.resolve(Grant::Mail, Some("ada@example.com ")),
            Err(ResolveError::SharedAddress {
                names: vec![
                    "ada@example.com (Google)".to_owned(),
                    "Ada@Example.com (Microsoft)".to_owned(),
                ],
            }),
        );
        assert_eq!(
            connections.resolve(Grant::Calendar, Some("ada@example.com")),
            Ok(google.clone()),
        );
        assert_eq!(
            connections.resolve(Grant::Mail, Some("ADA@example.com (google)")),
            Ok(google),
        );
        let full = "ada@example.com (Microsoft)";
        assert_eq!(connections.resolve(Grant::Mail, Some(full)), Ok(microsoft));
    }

    /// Google's mail and Dropbox's files at one address: a bare address
    /// goes to the one that grants the kind, until Google grants files too,
    /// when it names both for files. Each one's name names it.
    #[test]
    fn dropbox_files_share_an_address_with_google() {
        let ada = Some("ada@example.com");
        let dropbox = Connection {
            provider: ConnectionProvider::Dropbox,
            ..connection("ada@example.com", &[Grant::Files])
        };
        let mail = connection("ada@example.com", &[Grant::Mail]);
        let connections = FakeConnections::new("http://127.0.0.1:1");
        connections.add(mail.clone(), Ok("google".to_owned()));
        connections.add(dropbox.clone(), Ok("dropbox".to_owned()));
        assert_eq!(connections.resolve(Grant::Files, ada), Ok(dropbox.clone()));
        assert_eq!(connections.resolve(Grant::Mail, ada), Ok(mail));

        let drive = connection("ada@example.com", &[Grant::Mail, Grant::Files]);
        let connections = FakeConnections::new("http://127.0.0.1:1");
        connections.add(drive.clone(), Ok("google".to_owned()));
        connections.add(dropbox.clone(), Ok("dropbox".to_owned()));
        assert_eq!(
            connections.resolve(Grant::Files, ada),
            Err(ResolveError::SharedAddress {
                names: vec![
                    "ada@example.com (Google)".to_owned(),
                    "ada@example.com (Dropbox)".to_owned(),
                ],
            }),
        );
        assert_eq!(connections.resolve(Grant::Mail, ada), Ok(drive.clone()));
        let named = |name| connections.resolve(Grant::Files, Some(name));
        assert_eq!(named("ada@example.com (dropbox)"), Ok(dropbox));
        assert_eq!(named("ada@example.com (Google)"), Ok(drive));
    }

    /// A broken connection grants nothing: the working one resolves, and
    /// one named, or the only one, says it is broken.
    #[test]
    fn a_broken_connection_grants_nothing() {
        let connections = FakeConnections::new("http://127.0.0.1:1");
        let broken = Connection {
            state: ConnectionState::Broken {
                why: "Refused".to_owned(),
            },
            ..connection("ada@example.com", &[Grant::Mail])
        };
        connections.add(broken, Ok("ada".to_owned()));
        let ada_broken = ResolveError::Broken {
            name: "ada@example.com".to_owned(),
        };
        assert_eq!(
            connections.resolve(Grant::Mail, None),
            Err(ada_broken.clone()),
        );
        assert_eq!(
            connections.resolve(Grant::Mail, Some("eve@example.com")),
            Err(ada_broken.clone()),
        );

        let bob = connection("bob@example.com", &[Grant::Mail]);
        connections.add(bob.clone(), Ok("bob".to_owned()));
        assert_eq!(connections.resolve(Grant::Mail, None), Ok(bob));
        assert_eq!(
            connections.resolve(Grant::Mail, Some("ada@example.com")),
            Err(ada_broken),
        );
        assert_eq!(
            connections.resolve(Grant::Mail, Some("eve@example.com")),
            Err(ResolveError::NoSuchAccount {
                names: vec!["bob@example.com".to_owned()],
            }),
        );
    }
}
