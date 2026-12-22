//! A flow that connects the user's mail or calendar (SPEC section 13, "The
//! flow"), or a connector, which a device starts in its session, and which
//! lives in the home's process: one that restarts mid-flow leaves the
//! device's flow to expire.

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

use super::tools;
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
    /// Its task, which a cancel aborts, unless it is [`shield`]ed.
    pub(super) task: Option<AbortHandle>,
    /// The client it answers: the latest to send it.
    client: ClientId,
    /// The message that gave the client its URL, once out, which a client
    /// that sends the flow again gets too.
    opened: Option<ToClient>,
}

/// Starts flow `flow` for client `client`: connecting `grants` at
/// `provider`.
pub(crate) fn begin(
    home: &Arc<Home>,
    client: ClientId,
    flow: ConnectFlowId,
    provider: ConnectionProvider,
    grants: Vec<Grant>,
) {
    let connecting = {
        let home = home.clone();
        async move { connect(&home, flow, provider, grants).await }
    };
    open(home, client, flow, connecting);
}

/// Opens flow `flow` for client `client`, which `connect` runs, unless the
/// home halted, and tells `client` it has begun. A device sends a flow
/// again when its session opens, so a flow already open becomes `client`'s,
/// and `client` hears it has begun, then gets its URL if it is out. One
/// that ended lately runs no more, so that a pasted token connects once,
/// and `client` gets its end.
pub(crate) fn open(
    home: &Arc<Home>,
    client: ClientId,
    flow: ConnectFlowId,
    connect: impl Future<Output = Option<ConnectOutcome>> + Send + 'static,
) {
    if let Some(outcome) = halted(home) {
        home.hub.connect_ended(flow, outcome);
        return;
    }
    // Under the lock, so that `begun` goes before the flow's URL or end.
    let begun = ToClient::ConnectBegun { flow };
    let mut flows = home.connections.flows.lock().unwrap();
    if let Some(open) = flows.get_mut(&flow) {
        open.client = client;
        home.hub.send_to(client, begun);
        if let Some(opened) = &open.opened {
            home.hub.send_to(client, opened.clone());
        }
        return;
    }
    if let Some(outcome) = home.hub.ended(&flow) {
        home.hub
            .send_to(client, ToClient::ConnectEnded { flow, outcome });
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
    let task = tokio::spawn(run(home.clone(), flow, connect));
    let open = OpenFlow {
        task: Some(task.abort_handle()),
        client,
        opened: None,
    };
    flows.insert(flow, open);
    home.hub.send_to(client, begun);
}

/// Runs flow `flow`'s `connect` to its end, which every client hears of,
/// unless the home stops first or the flow is cancelled, keeping the home
/// in use meanwhile. If the home halts, the flow ends there, failed. If it
/// panics, it fails with [`PANICKED`].
async fn run(
    home: Arc<Home>,
    flow: ConnectFlowId,
    connect: impl Future<Output = Option<ConnectOutcome>>,
) {
    let outcome = {
        let _open = home.in_use.flow();
        let connected =
            AssertUnwindSafe(connect).catch_unwind().map(|connected| {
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
    // Ended by `connect` itself, or left to expire.
    let Some(outcome) = outcome else {
        home.connections.flows.lock().unwrap().remove(&flow);
        return;
    };
    end(&home, flow, outcome);
}

/// Shields open flow `flow` from a cancel's abort, so that its task may
/// keep what it connected whole, then [`end`] it or undo it. Returns
/// whether the flow is still open, which it is not once cancelled. Once
/// cancelled, a shielded task runs on uncounted by [`MAX_FLOWS`], for at
/// most the time limits on keeping, listing the tools and undoing.
pub(crate) fn shield(home: &Home, flow: ConnectFlowId) -> bool {
    let mut flows = home.connections.flows.lock().unwrap();
    let Some(open) = flows.get_mut(&flow) else {
        return false;
    };
    open.task = None;
    true
}

/// Ends open flow `flow` as `outcome` says, which every client hears of.
/// Returns whether it was open. A cancelled flow ends unheard of.
pub(crate) fn end(
    home: &Home,
    flow: ConnectFlowId,
    outcome: ConnectOutcome,
) -> bool {
    // Under the lock, so that the flow sent again finds it open or ended,
    // and a cancel takes it before its end or not at all.
    let mut flows = home.connections.flows.lock().unwrap();
    let open = flows.remove(&flow).is_some();
    if open {
        home.hub.connect_ended(flow, outcome);
    }
    open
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
    if let Err(why) = connections.wait_to_connect().await {
        return failed(&why);
    }

    let url = |state: &str, challenge: &str| {
        let sign_in = home.log.read(|model| {
            let kind = provider.provider();
            tools::offer_sign_in(model, &home.id(), kind, &grants)
        });
        provider.authorize_url(&grants, state, challenge, &sign_in)
    };
    let refusal_why = |error: &str| provider.refusal_why(error);
    let Authorized { code, verifier, .. } =
        match authorize(home, flow, url, refusal_why).await {
            Ok(authorized) => authorized,
            Err(ended) => return ended,
        };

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
    // What the token grants in full. A grant given in part isn't
    // connected, and a flow that connects none of those asked fails.
    let covered = offered
        .iter()
        .copied()
        .filter(|grant| {
            let given =
                |scope: &&str| redeemed.scopes.iter().any(|s| s == scope);
            provider.scopes(*grant).iter().all(given)
        })
        .collect::<Vec<_>>();
    if !grants.iter().any(|grant| covered.contains(grant)) {
        let asked = grants.iter().map(|grant| yours(*grant));
        let asked = asked.collect::<Vec<_>>().join(" and ");
        return failed(&provider.ungranted_why(&asked));
    }
    match connections
        .add(provider.provider(), &grants, covered, redeemed)
        .await
    {
        Ok(connection) => Some(ConnectOutcome::Connected { connection }),
        Err(why) => failed(&why),
    }
}

/// A sign-in's code, which the provider's redirect carried, and the PKCE
/// verifier that redeems it. Both are secret.
pub(crate) struct Authorized {
    pub code: String,
    pub verifier: String,
    /// The redirect's `iss` (RFC 9207), if it carried one.
    pub iss: Option<String>,
}

/// Steps 2 and 3 of the SPEC's flow, which every sign-in takes: opens flow
/// `flow` at the backend, sends its client the URL that `url` makes of the
/// flow's state and PKCE challenge, and waits for the redirect. A redirect
/// with an error fails in `refusal_why`'s words for it. `Err` holds how the
/// flow ends otherwise: `None` if its client left before it got the URL.
pub(crate) async fn authorize(
    home: &Home,
    flow: ConnectFlowId,
    url: impl FnOnce(&str, &str) -> String,
    refusal_why: impl FnOnce(&str) -> String,
) -> Result<Authorized, Option<ConnectOutcome>> {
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
            return Err(failed(match e {
                e if e.kind() == Some(BotErrorKind::AtCapacity) =>
                    "lexe.bot's server is busy, so try again in a few minutes",
                BackendError::Api { .. } =>
                    "lexe.bot's server refused the sign-in",
                _ => "Couldn't reach lexe.bot's server. Try again",
            }));
        }
    };
    let open = ToClient::ConnectOpen {
        flow,
        url: ConnectUrl::new(url(&state, &challenge)),
        expires_at,
    };
    if !send_url(home, flow, open) {
        return Err(None);
    }

    // Wait for the provider's redirect.
    let mut unreachable = Unreachable::new("a connect flow", &home.backend);
    let (code, iss) = loop {
        tokio::time::sleep(POLL).await;
        if time::now_secs() >= expires_at {
            return Err(Some(ConnectOutcome::Expired));
        }
        match home.backend.connect_return(home.id(), &state).await {
            Ok(None) => unreachable.reached(),
            Ok(Some(ConnectReturn::Code { code, iss })) => break (code, iss),
            Ok(Some(ConnectReturn::Error { error, .. })) =>
                return Err(failed(&refusal_why(&error))),
            Ok(Some(ConnectReturn::Unknown)) =>
                return Err(failed(
                    "lexe.bot's server sent an answer that this lexebot \
                     can't read, so update lexebot",
                )),
            Err(e) if e.kind() == Some(BotErrorKind::NotFound) =>
                return Err(Some(ConnectOutcome::Expired)),
            Err(e) => unreachable.failed(&e),
        }
    };
    home.secrets.add(&code);
    Ok(Authorized {
        code,
        verifier,
        iss,
    })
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

/// `grant` in the user's words.
fn yours(grant: Grant) -> &'static str {
    match grant {
        Grant::Mail => "your mail",
        Grant::Calendar => "your calendar",
        Grant::Files => "your files",
        Grant::Unknown => "what this app doesn't know",
    }
}

/// How a flow that fails for `why` ends.
pub(crate) fn failed(why: &str) -> Option<ConnectOutcome> {
    Some(ConnectOutcome::Failed {
        why: why.to_owned(),
    })
}
