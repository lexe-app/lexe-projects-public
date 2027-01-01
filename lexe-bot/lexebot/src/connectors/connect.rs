//! A flow that connects a connector, as `connections::flow` connects a
//! provider: the server's challenge names its sign-in, which the person
//! signs in to through the backend, and the home keeps the sign-in. A
//! server that takes an API token may connect by one the person pasted. A
//! flow cancelled once it kept the sign-in undoes what it kept.

use std::sync::Arc;

use lexe_bot_core::{
    ids::{ConnectFlowId, ConnectorId},
    session::{ConnectOutcome, ConnectorTarget, SecretValue},
};

use super::{
    Connectors, SignInTo, SignedIn, Target,
    auth::{AuthError, Authority, SignIn},
    mcp::{self, McpError, challenge::Challenge},
};
use crate::{
    connections::{
        flow::{self, Authorized},
        oauth,
    },
    home::Home,
    hub::ClientId,
    secrets::Secrets,
};

/// Starts flow `flow` for client `client`: connecting `target`, by `token`
/// if the person pasted one.
pub(crate) fn begin(
    home: &Arc<Home>,
    client: ClientId,
    flow: ConnectFlowId,
    target: ConnectorTarget,
    token: Option<SecretValue>,
) {
    let connecting = {
        let home = home.clone();
        async move { connect(&home, flow, target, token).await }
    };
    flow::open(home, client, flow, connecting);
}

/// Connects `target` as flow `flow`, by `token` if given, else by a
/// sign-in. `None` once the flow ended itself, or if its client left
/// before it got the URL, whose flow then expires.
async fn connect(
    home: &Home,
    flow: ConnectFlowId,
    target: ConnectorTarget,
    token: Option<SecretValue>,
) -> Option<ConnectOutcome> {
    let connectors = &home.connectors;
    if let Err(why) = home.connections.wait_to_connect().await {
        return flow::failed(&why);
    }
    let target = match connectors.target(target) {
        Ok(target) => target,
        Err(why) => return flow::failed(&why),
    };
    if let Some(token) = token {
        return paste(home, flow, &target, token.expose().trim()).await;
    }
    let name = &target.name;

    // The server's challenge names its sign-in. One that refuses without
    // a challenge may still say where to sign in at its well-known URLs.
    let server = target.server.as_str();
    let challenge = match mcp::Client::new(connectors.http.clone(), server) {
        Ok(client) => match client.list_tools(None).await {
            Err(McpError::SignIn(challenge) | McpError::Scope(challenge)) =>
                challenge,
            Err(McpError::Refused { .. }) => Challenge::default(),
            Err(McpError::Failed(why)) =>
                return flow::failed(&format!("Couldn't connect {name}. {why}")),
            Ok(_) =>
                return flow::failed(&format!(
                    "{name}'s server takes no sign-in, which lexe.bot \
                     doesn't connect yet"
                )),
        },
        Err(e) => return flow::failed(&e.to_string()),
    };
    let pinned = target.service().map(|listed| listed.issuer);
    let http = connectors.http.clone();
    let found =
        Authority::find(http, name, &target.server, &challenge, pinned).await;
    let (authority, mut resource) = match found {
        Ok(found) => found,
        Err(e) => return flow::failed(&e.to_string()),
    };
    if let SignInTo::Again(again) = &target.kind {
        connectors.step_up(again, &mut resource);
    }
    let signer = match connectors.signer(name, &authority).await {
        Ok(signer) => signer,
        Err(why) => return flow::failed(&why),
    };

    let redirect_uri = &connectors.redirect_uri;
    let url = |state: &str, challenge: &str| {
        let sign_in = SignIn {
            client: &signer.client,
            redirect_uri,
            resource: &resource,
            state,
            challenge,
        };
        authority.authorize_url(&sign_in).to_string()
    };
    let refusal_why = |error: &str| helpers::refusal_why(name, error);
    let Authorized {
        code,
        verifier,
        iss,
    } = match flow::authorize(home, flow, url, refusal_why).await {
        Ok(authorized) => authorized,
        Err(ended) => return ended,
    };
    if let Err(e) = authority.check_iss(iss.as_deref()) {
        return flow::failed(&e.to_string());
    }

    let redeemed = authority.redeem(
        &signer.client,
        &resource.resource,
        redirect_uri,
        &code,
        &verifier,
    );
    let tokens = match redeemed.await {
        Ok(tokens) => tokens,
        // A kept registration the server forgot is registered again at the
        // next sign-in.
        Err(AuthError::Unregistered(why)) => {
            let kept = signer.registered.is_none()
                && !authority.metadata.takes_documents;
            if kept {
                let issuer = &authority.metadata.issuer;
                connectors.forget_client(issuer, &signer.client.id).await;
            }
            return flow::failed(&format!("{why}, so sign in again"));
        }
        Err(e) => {
            tracing::warn!("Failed to redeem a connector's code: {e}");
            return flow::failed(&e.to_string());
        }
    };
    let refresh_token = tokens.refresh_token.as_deref();
    if !Connectors::keeps(&tokens.access_token)
        || !refresh_token.is_none_or(Connectors::keeps)
    {
        return flow::failed(&Connectors::unkept(name));
    }
    home.secrets.add(&tokens.access_token);
    if let Some(refresh_token) = refresh_token {
        home.secrets.add(refresh_token);
    }
    let signed_in = SignedIn::new(&authority, &resource, &signer, tokens);
    helpers::finish(home, flow, &target, signed_in).await
}

/// Connects `target` as flow `flow` by `token`, an API token the person
/// pasted, once its server takes it.
async fn paste(
    home: &Home,
    flow: ConnectFlowId,
    target: &Target,
    token: &str,
) -> Option<ConnectOutcome> {
    let connectors = &home.connectors;
    let name = &target.name;
    home.secrets.add(token);
    if target
        .service()
        .is_some_and(|listed| listed.token_at.is_none())
    {
        let why = format!("{name} takes no pasted token, so sign in");
        return flow::failed(&why);
    }
    if let Err(why) = helpers::check_token(token) {
        return flow::failed(&why);
    }

    let server = target.server.as_str();
    let listing = match mcp::Client::new(connectors.http.clone(), server) {
        Ok(client) => client.list_tools(Some(token)).await,
        Err(e) => return flow::failed(&e.to_string()),
    };
    if let Err(e) = listing {
        let why = match e {
            McpError::SignIn(_) | McpError::Scope(_) =>
                format!("{name} refused the token"),
            e => format!("Couldn't connect {name}. {e}"),
        };
        return flow::failed(&why);
    }
    let signed_in = SignedIn::pasted(&target.server, token);
    helpers::finish(home, flow, target, signed_in).await
}

impl Connectors {
    /// Why a connector whose flow was cancelled once it kept the sign-in
    /// signs in again.
    const CANCELLED: &str = "The sign-in was cancelled, so sign in again";

    /// Undoes what [`Self::keep`] kept as connector `id` for flow `flow`,
    /// then cancelled: the whole connector if the flow `made` it, else the
    /// sign-in alone, which leaves the connector to sign in again. Once
    /// another flow's keep wrote the connector's sign-in, it undoes
    /// nothing.
    async fn unkeep(&self, flow: ConnectFlowId, id: ConnectorId, made: bool) {
        // A keep marks the sign-in it wrote as its flow's before it lets go
        // of the vault, so under the vault's hold every keep has either
        // marked its sign-in or not yet written it.
        let mut held = self.connections.hold_vault().await;
        if self.kept_by.lock().unwrap().get(&id) != Some(&flow) {
            return;
        }
        // Removed meanwhile, which dropped the sign-in too.
        let Some(latest) = self.live(&id) else {
            return;
        };
        if !made {
            self.drop_sign_in(&mut held, id).await;
            self.sign_in_again(&latest, Self::CANCELLED).await;
            return;
        }
        if let Err(e) = self.remove_held(&mut held, latest, None).await {
            tracing::warn!("Failed to record a cancelled connector: {e}");
        }
    }
}

mod helpers {
    use super::*;

    /// Keeps `signed_in` for `target` and lists the tools in the record,
    /// for the clients and the gates, then ends flow `flow` connected: how
    /// a flow ends once it has a sign-in. A cancel meanwhile doesn't abort
    /// it, so that what it keeps is kept whole, then undone. `None` once
    /// it ended the flow, or found it cancelled.
    pub(super) async fn finish(
        home: &Home,
        flow: ConnectFlowId,
        target: &Target,
        signed_in: SignedIn,
    ) -> Option<ConnectOutcome> {
        let connectors = &home.connectors;
        if !flow::shield(home, flow) {
            return None;
        }
        let kept = connectors.keep(flow, target, signed_in).await;
        let (connector, made) = match kept {
            Ok(kept) => kept,
            Err(why) => return flow::failed(&why),
        };
        if let Some(kept) = connectors.live(&connector)
            && let Err(why) = connectors.tools(&kept).await
        {
            tracing::warn!("Failed to list a connector's tools: {why}");
        }
        let connected = ConnectOutcome::ConnectorConnected { connector };
        if !flow::end(home, flow, connected) {
            connectors.unkeep(flow, connector, made).await;
        }
        None
    }

    /// Why `token` can't be a pasted bearer token, if
    /// [`Connectors::keeps`] refuses it.
    pub(super) fn check_token(token: &str) -> Result<(), String> {
        let (min, max) = (Secrets::MIN_LEN, Connectors::MAX_TOKEN);
        match Connectors::keeps(token) {
            true => Ok(()),
            false => Err(format!(
                "A token is {min} to {max} letters, digits and -._~+/=|:"
            )),
        }
    }

    /// Why a sign-in at `name` came back refused with `error`.
    pub(super) fn refusal_why(name: &str, error: &str) -> String {
        match error {
            "access_denied" =>
                format!("You said no at {name}, so nothing was connected"),
            error => match oauth::sign_in_error(error, &[]) {
                Some(error) => format!("{name} refused the sign-in ({error})"),
                None => format!("{name} refused the sign-in"),
            },
        }
    }
}
