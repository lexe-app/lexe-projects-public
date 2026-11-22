//! A flow that connects the user's mail or calendar (SPEC section 13, "The
//! flow"), which a device starts in its session, and which lives in the
//! home's process: one that restarts mid-flow leaves the device's flow to
//! expire.

use std::{sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lexe_bot_core::{
    api::{BotErrorKind, ConnectReturn},
    ids::ConnectFlowId,
    log::{ConnectionProvider, Grant},
    session::{ConnectOutcome, ConnectUrl, ToClient},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::{RngExt, SysRng};
use lexe_hex::hex;
use lexe_sha256::sha256;

use crate::{
    backend::{BackendError, Unreachable},
    home::Home,
    hub::ClientId,
    log::AppendError,
    time,
};

/// How many flows may be open at once, as many as the backend keeps.
const MAX_FLOWS: usize = 4;
/// How often a flow asks the backend for the provider's redirect.
const POLL: Duration = if cfg!(test) {
    Duration::from_millis(20)
} else {
    Duration::from_secs(2)
};

/// Starts flow `flow` for client `client`: connecting `grants` at
/// `provider`, unless it is open already or the home halted.
pub(crate) fn begin(
    home: &Arc<Home>,
    client: ClientId,
    flow: ConnectFlowId,
    provider: ConnectionProvider,
    grants: Vec<Grant>,
) {
    if let Some(outcome) = halted(home) {
        home.hub.connect_ended(flow, outcome);
        return;
    }
    let mut flows = home.connections.flows.lock().unwrap();
    if flows.contains_key(&flow) {
        return;
    }
    if flows.len() >= MAX_FLOWS {
        let why = "Too many sign-ins are open: finish or cancel one first";
        let outcome = ConnectOutcome::Failed {
            why: why.to_owned(),
        };
        home.hub.connect_ended(flow, outcome);
        return;
    }
    let task = tokio::spawn(run(home.clone(), client, flow, provider, grants));
    flows.insert(flow, task.abort_handle());
}

/// Runs flow `flow` to its end, which every client hears of, unless the
/// home stops first, keeping the home in use meanwhile. If the home
/// halts, the flow ends there, failed.
async fn run(
    home: Arc<Home>,
    client: ClientId,
    flow: ConnectFlowId,
    provider: ConnectionProvider,
    grants: Vec<Grant>,
) {
    let outcome = {
        let _open = home.in_use.flow();
        tokio::select! {
            // In order, so that a halted home's flow goes no further.
            biased;
            () = home.stopped() => None,
            // A token redeemed and not yet kept is dropped, so the user
            // connects again once the home starts over.
            () = home.log.halts() => halted(&home),
            outcome = connect(&home, client, flow, provider, grants) => outcome,
        }
    };
    home.connections.flows.lock().unwrap().remove(&flow);
    if let Some(outcome) = outcome {
        home.hub.connect_ended(flow, outcome);
    }
}

/// Connects `grants` at `provider` for client `client`, as flow `flow`:
/// steps 2 to 4 of the SPEC's. `None` if the client left before it got the
/// URL, whose flow then expires.
async fn connect(
    home: &Home,
    client: ClientId,
    flow: ConnectFlowId,
    provider: ConnectionProvider,
    grants: Vec<Grant>,
) -> Option<ConnectOutcome> {
    let failed = |why: &str| {
        Some(ConnectOutcome::Failed {
            why: why.to_owned(),
        })
    };
    let connections = &home.connections;
    let Some(provider) = connections.provider(provider).cloned() else {
        return failed("This home can't connect that provider");
    };
    let grants = grants.into_iter().fold(Vec::new(), |mut unique, grant| {
        if !unique.contains(&grant) {
            unique.push(grant);
        }
        unique
    });
    if grants.is_empty() || grants.contains(&Grant::Unknown) {
        return failed("Choose mail, calendar, or both");
    }
    if let Some(why) = connections.closed() {
        return failed(&why);
    }

    // The state names the flow at the backend; the verifier, which only the
    // home holds, redeems its code.
    let mut rng = SysRng::new();
    let state = hex::encode(&rng.gen_bytes::<32>());
    let verifier = URL_SAFE_NO_PAD.encode(rng.gen_bytes::<32>());
    home.secrets.add(&verifier);
    let challenge = sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(challenge.as_slice());
    let expires_at = match home.backend.home_connect(home.id(), &state).await {
        Ok(registered) => registered.expires_at,
        Err(e) => {
            tracing::warn!("Failed to open a connect flow: {e}");
            return failed(match e {
                e if e.kind() == Some(BotErrorKind::AtCapacity) =>
                    "lexe.bot's server is busy: try again in a few minutes",
                BackendError::Api { .. } =>
                    "lexe.bot's server refused the sign-in",
                _ => "Couldn't reach lexe.bot's server; try again",
            });
        }
    };
    let url = provider.authorize_url(&grants, &state, &challenge);
    let open = ToClient::ConnectOpen {
        flow,
        url: ConnectUrl::new(url),
        expires_at,
    };
    if !home.hub.send_to(client, open) {
        return None;
    }

    // Wait for the provider's redirect.
    let mut unreachable = Unreachable::new("a connect flow", &home.backend);
    let code = loop {
        tokio::time::sleep(POLL).await;
        if time::now_secs() >= expires_at {
            return Some(ConnectOutcome::Expired);
        }
        match home.backend.connect_return(home.id(), &state).await {
            Ok(None) => unreachable.reached(),
            Ok(Some(ConnectReturn::Code { code })) => break code,
            Ok(Some(ConnectReturn::Error { error, .. })) =>
                return failed(&provider.refusal_why(&error)),
            Ok(Some(ConnectReturn::Unknown)) =>
                return failed(
                    "lexe.bot's server answered what this home \
                               doesn't know: update lexebot",
                ),
            Err(e) if e.kind() == Some(BotErrorKind::NotFound) =>
                return Some(ConnectOutcome::Expired),
            Err(e) => unreachable.failed(&e),
        }
    };
    home.secrets.add(&code);

    // Redeem the code, for the grants asked, all of them.
    let redeemed = match provider.redeem(&code, &verifier).await {
        Ok(redeemed) => redeemed,
        Err(e) => {
            tracing::warn!("Failed to redeem a connect flow's code: {e}");
            return failed(&e.to_string());
        }
    };
    home.secrets.add(&redeemed.refresh_token);
    home.secrets.add(redeemed.access.token.expose());
    // What the token grants, which a second grant's adds to.
    let granted = [Grant::Mail, Grant::Calendar]
        .into_iter()
        .filter(|grant| {
            let given =
                |scope: &&str| redeemed.scopes.iter().any(|s| s == scope);
            provider.scopes(*grant).iter().all(given)
        })
        .collect::<Vec<_>>();
    let unticked = grants
        .iter()
        .filter(|grant| !granted.contains(grant))
        .map(|grant| match grant {
            Grant::Mail => "your mail",
            _ => "your calendar",
        })
        .collect::<Vec<_>>();
    if !unticked.is_empty() {
        let unticked = unticked.join(" and ");
        return failed(&format!(
            "The access to {unticked} was left unticked, so nothing was \
             connected: connect again, and tick every box"
        ));
    }
    match connections
        .add(provider.provider(), granted, redeemed)
        .await
    {
        Ok(connection) => Some(ConnectOutcome::Connected { connection }),
        Err(why) => {
            tracing::warn!("Failed to keep a connection: {why}");
            failed(&why)
        }
    }
}

/// How a flow ends on a halted home; `None` on one that hasn't halted.
fn halted(home: &Home) -> Option<ConnectOutcome> {
    let why = AppendError::Halted(home.log.halted()?).to_string();
    Some(ConnectOutcome::Failed { why })
}
