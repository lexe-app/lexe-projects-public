//! A flow that connects the user's mail or calendar (SPEC section 13, "The
//! flow"), which a device starts in its session, and which lives in the
//! home's process: one that restarts mid-flow leaves the device's flow to
//! expire.

use std::{panic::AssertUnwindSafe, sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::FutureExt;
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
use tokio::task::AbortHandle;

use super::{ConnectionSource, tools};
use crate::{
    backend::{BackendError, Unreachable},
    home::Home,
    hub::ClientId,
    log::AppendError,
    time,
};

/// How many flows may be open at once, as many as the backend keeps.
const MAX_FLOWS: usize = 4;
/// Why a flow that panicked failed, in place of the panic's message, which
/// the panic hook logged.
const PANICKED: &str =
    "The sign-in failed on an error in lexe.bot itself. Try again";
/// How often a flow asks the backend for the provider's redirect.
const POLL: Duration = if cfg!(test) {
    Duration::from_millis(20)
} else {
    Duration::from_secs(2)
};

/// An open flow.
pub(super) struct OpenFlow {
    /// Its task, which a cancel aborts.
    pub(super) task: AbortHandle,
    /// The client it answers: the latest to send it.
    client: ClientId,
    /// The message that gave the client its URL, once out, which a client
    /// that sends the flow again gets too.
    opened: Option<ToClient>,
}

/// Starts flow `flow` for client `client`: connecting `grants` at
/// `provider`, unless the home halted. A device sends a flow again when its
/// session opens, so a flow already open becomes `client`'s, and `client`
/// gets its URL if it is out.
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
    if let Some(open) = flows.get_mut(&flow) {
        open.client = client;
        if let Some(opened) = &open.opened {
            home.hub.send_to(client, opened.clone());
        }
        return;
    }
    if flows.len() >= MAX_FLOWS {
        let why =
            "Too many sign-ins are open, so finish or cancel a sign-in first";
        let outcome = ConnectOutcome::Failed {
            why: why.to_owned(),
        };
        home.hub.connect_ended(flow, outcome);
        return;
    }
    let task = tokio::spawn(run(home.clone(), flow, provider, grants));
    let open = OpenFlow {
        task: task.abort_handle(),
        client,
        opened: None,
    };
    flows.insert(flow, open);
}

/// Runs flow `flow` to its end, which every client hears of, unless the
/// home stops first, keeping the home in use meanwhile. If the home
/// halts, the flow ends there, failed. If it panics, it fails with
/// [`PANICKED`].
async fn run(
    home: Arc<Home>,
    flow: ConnectFlowId,
    provider: ConnectionProvider,
    grants: Vec<Grant>,
) {
    let outcome = {
        let _open = home.in_use.flow();
        let connected =
            AssertUnwindSafe(connect(&home, flow, provider, grants))
                .catch_unwind()
                .map(|connected| {
                    connected.unwrap_or_else(|_| {
                        home.end_if_poisoned();
                        failed(PANICKED)
                    })
                });
        tokio::select! {
            // In order, so that a halted home's flow goes no further.
            biased;
            () = home.stopped() => None,
            // A token redeemed and not yet kept is dropped, so the user
            // connects again once the home starts over.
            () = home.log.halts() => halted(&home),
            outcome = connected => outcome,
        }
    };
    home.connections.flows.lock().unwrap().remove(&flow);
    if let Some(outcome) = outcome {
        home.hub.connect_ended(flow, outcome);
    }
}

/// Connects `grants` at `provider` as flow `flow`: steps 2 to 4 of the
/// SPEC's. `None` if the flow's client left before it got the URL, whose
/// flow then expires.
async fn connect(
    home: &Home,
    flow: ConnectFlowId,
    provider: ConnectionProvider,
    grants: Vec<Grant>,
) -> Option<ConnectOutcome> {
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
    let offered = provider.provider().grants();
    if grants.is_empty() || grants.iter().any(|g| !offered.contains(g)) {
        let offered = offered.iter().map(|grant| yours(*grant));
        let offered = offered.collect::<Vec<_>>().join(", ");
        return failed(&format!("Choose what to connect: {offered}"));
    }
    // A flow begun before the connections started, as by the press that
    // woke the home, waits for the start as a tool does.
    if !*connections.started.borrow() {
        connections.ready().await;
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
                    "lexe.bot's server is busy, so try again in a few minutes",
                BackendError::Api { .. } =>
                    "lexe.bot's server refused the sign-in",
                _ => "Couldn't reach lexe.bot's server. Try again",
            });
        }
    };
    let sign_in = home.log.read(|model| {
        tools::offer_sign_in(model, &home.id(), provider.provider(), &grants)
    });
    let url = provider.authorize_url(&grants, &state, &challenge, &sign_in);
    let open = ToClient::ConnectOpen {
        flow,
        url: ConnectUrl::new(url),
        expires_at,
    };
    if !send_url(home, flow, open) {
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
                    "lexe.bot's server sent an answer that this lexebot \
                     can't read, so update lexebot",
                ),
            Err(e) if e.kind() == Some(BotErrorKind::NotFound) =>
                return Some(ConnectOutcome::Expired),
            Err(e) => unreachable.failed(&e),
        }
    };
    home.secrets.add(&code);

    // Redeem the code, for the grants asked.
    let redeemed = match provider.redeem(&code, &verifier).await {
        Ok(redeemed) => redeemed,
        Err(e) => {
            tracing::warn!("Failed to redeem a connect flow's code: {e}");
            return failed(&e.to_string());
        }
    };
    home.secrets.add(&redeemed.refresh_token);
    home.secrets.add(redeemed.access.token.expose());
    // What the token grants in full, which a second grant's adds to. A
    // grant given in part isn't connected, and a flow that connects none
    // of those asked fails.
    let granted = offered
        .iter()
        .copied()
        .filter(|grant| {
            let given =
                |scope: &&str| redeemed.scopes.iter().any(|s| s == scope);
            provider.scopes(*grant).iter().all(given)
        })
        .collect::<Vec<_>>();
    if !grants.iter().any(|grant| granted.contains(grant)) {
        let asked = grants.iter().map(|grant| yours(*grant));
        let asked = asked.collect::<Vec<_>>().join(" and ");
        return failed(&provider.ungranted_why(&asked));
    }
    match connections
        .add(provider.provider(), granted, redeemed)
        .await
    {
        Ok(connection) => Some(ConnectOutcome::Connected { connection }),
        Err(why) => failed(&why),
    }
}

/// Sends open flow `flow`'s client `message`, which has the flow's URL, and
/// keeps it for a client that sends the flow again. Returns whether the
/// client was there to take it.
fn send_url(home: &Home, flow: ConnectFlowId, message: ToClient) -> bool {
    let mut flows = home.connections.flows.lock().unwrap();
    let Some(open) = flows.get_mut(&flow) else {
        return false;
    };
    let sent = home.hub.send_to(open.client, message.clone());
    open.opened = Some(message);
    sent
}

/// How a flow ends on a halted home; `None` on one that hasn't halted.
fn halted(home: &Home) -> Option<ConnectOutcome> {
    let why = AppendError::Halted(home.log.halted()?).to_string();
    Some(ConnectOutcome::Failed { why })
}

/// How a flow that fails for `why` ends.
/// `grant` in the user's words.
fn yours(grant: Grant) -> &'static str {
    match grant {
        Grant::Mail => "your mail",
        Grant::Calendar => "your calendar",
        Grant::Files => "your files",
        Grant::Unknown => "what this app doesn't know",
    }
}

fn failed(why: &str) -> Option<ConnectOutcome> {
    Some(ConnectOutcome::Failed {
        why: why.to_owned(),
    })
}
