//! A flow that connects a connector, as `connections::flow` connects a
//! provider: the server's challenge names its sign-in, which the person
//! signs in to through the backend, and the home keeps the sign-in.

use std::sync::Arc;

use lexe_bot_core::{
    ids::ConnectFlowId,
    session::{ConnectOutcome, ConnectorTarget},
};

use super::{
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
};

/// Starts flow `flow` for client `client`: connecting `target`.
pub(crate) fn begin(
    home: &Arc<Home>,
    client: ClientId,
    flow: ConnectFlowId,
    target: ConnectorTarget,
) {
    let connecting = {
        let home = home.clone();
        async move { connect(&home, flow, target).await }
    };
    flow::open(home, client, flow, connecting);
}

/// Connects `target` as flow `flow`. `None` if the flow's client left
/// before it got the URL, whose flow then expires.
async fn connect(
    home: &Home,
    flow: ConnectFlowId,
    target: ConnectorTarget,
) -> Option<ConnectOutcome> {
    let connectors = &home.connectors;
    if let Err(why) = home.connections.wait_to_connect().await {
        return flow::failed(&why);
    }
    let target = match connectors.target(target) {
        Ok(target) => target,
        Err(why) => return flow::failed(&why),
    };
    let name = &target.name;

    // The server's challenge names its sign-in. One that refuses without
    // a challenge may still say where to sign in at its well-known URLs.
    let server = target.server.as_str();
    let challenge = match mcp::Client::new(connectors.http.clone(), server) {
        Ok(client) => match client.list_tools(None).await {
            Err(McpError::SignIn(challenge)) => challenge,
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
    let pinned = target.listed.map(|listed| listed.issuer);
    let http = connectors.http.clone();
    let found =
        Authority::find(http, name, &target.server, &challenge, pinned).await;
    let (authority, resource) = match found {
        Ok(found) => found,
        Err(e) => return flow::failed(&e.to_string()),
    };
    let signer = match connectors.signer(&authority).await {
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
                connectors.forget_client(&authority.metadata.issuer).await;
            }
            return flow::failed(&format!("{why}, so sign in again"));
        }
        Err(e) => {
            tracing::warn!("Failed to redeem a connector's code: {e}");
            return flow::failed(&e.to_string());
        }
    };
    home.secrets.add(&tokens.access_token);
    if let Some(refresh_token) = &tokens.refresh_token {
        home.secrets.add(refresh_token);
    }
    let keeping =
        connectors.keep(&target, &authority, &resource, &signer, tokens);
    let connector = match keeping.await {
        Ok(connector) => connector,
        Err(why) => return flow::failed(&why),
    };
    // The record lists the tools, for the clients and the gates.
    if let Some(kept) = connectors.live(&connector)
        && let Err(why) = connectors.tools(&kept).await
    {
        tracing::warn!("Failed to list a connector's tools: {why}");
    }
    Some(ConnectOutcome::ConnectorConnected { connector })
}

mod helpers {
    use super::*;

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
