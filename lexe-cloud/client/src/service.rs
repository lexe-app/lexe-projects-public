//! The browser service, which each computer runs on port 5903 as its agent user
//! (`tenant.nix`): it answers one request per connection, as [`browser`] says,
//! and logs only each step's kind and how it ended, never a session's name or
//! what a step carries.

use std::{sync::Arc, time::Duration};

use anyhow::Context;
use lexe_tokio::task::LxTask;
use serde::Deserialize;
use tokio::{
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};

use crate::browser::{
    self, ErrorKind, MAX_REPLY, MAX_REQUEST, PROTOCOL_VERSION, Pong, Reply,
    Request, Step, StepError,
};

/// How many connections the service serves at once, each holding at most
/// [`MAX_REQUEST`] bytes of its request. One past them waits, unread in the
/// listener's backlog, until one of them ends: a refusal would fail the
/// owner's own steps in a burst as surely as a flood's.
const MAX_CONNECTIONS: usize = 16;
/// How long a connection may take to send its request, and to take its
/// reply.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// A request's version, read before the rest, so that one of another version
/// is answered with an error that says so.
#[derive(Deserialize)]
struct Version {
    v: u32,
}

/// Serves requests on `listener` until accepting fails.
pub async fn serve(listener: TcpListener) -> anyhow::Result<()> {
    serve_with(listener, MAX_CONNECTIONS, REQUEST_TIMEOUT).await
}

/// [`serve`], with `connections` served at once, each given `timeout`.
async fn serve_with(
    listener: TcpListener,
    connections: usize,
    timeout: Duration,
) -> anyhow::Result<()> {
    let slots = Arc::new(Semaphore::new(connections));
    loop {
        let slot = slots.clone().acquire_owned().await.expect("Never closed");
        let (stream, _) = listener
            .accept()
            .await
            .context("Failed to accept a connection")?;
        let answer = async move {
            answer(stream, timeout).await;
            drop(slot);
        };
        LxTask::spawn_unlogged("browser request", answer).detach();
    }
}

/// Answers the one request on `stream`, then closes it.
async fn answer(mut stream: TcpStream, timeout: Duration) {
    let read = browser::recv_frame(&mut stream, MAX_REQUEST);
    let (kind, reply) = match tokio::time::timeout(timeout, read).await {
        Ok(Ok(Some(json))) => step(&json),
        // It closed before sending a request.
        Ok(Ok(None)) => return,
        Ok(Err(e)) => ("-", bad_request(e.to_string())),
        Err(_) => ("-", bad_request("No request in time")),
    };
    let outcome = match &reply {
        Reply::Ok(_) => "ok",
        Reply::Error(e) => e.kind.name(),
    };
    eprintln!("{kind}: {outcome}");

    let sent = browser::send(&mut stream, &reply, MAX_REPLY);
    let _ = tokio::time::timeout(timeout, sent).await;
}

/// Takes the step a request's `json` asks for: its kind, and the reply.
fn step(json: &[u8]) -> (&'static str, Reply) {
    let version = match browser::parse::<Version>(json) {
        Ok(Version { v }) => v,
        Err(e) => return ("-", bad_request(e.to_string())),
    };
    if version != PROTOCOL_VERSION {
        let msg = format!(
            "This service speaks version {PROTOCOL_VERSION} of the \
             protocol, not {version}"
        );
        let error = StepError::new(ErrorKind::UnknownVersion, msg);
        return ("-", Reply::Error(error));
    }
    let request = match browser::parse::<Request>(json) {
        Ok(request) => request,
        Err(e) => return ("-", bad_request(e.to_string())),
    };
    let kind = request.step.kind();
    if let Err(e) = browser::check_session(&request.session) {
        return (kind, Reply::Error(e));
    }

    let reply = match request.step {
        Step::Ping => {
            let version = env!("CARGO_PKG_VERSION").to_owned();
            let pong = serde_json::to_value(Pong { version });
            Reply::Ok(pong.expect("A pong serializes"))
        }
        Step::Unknown => {
            let msg = "This service doesn't know the step";
            Reply::Error(StepError::new(ErrorKind::UnknownStep, msg))
        }
    };
    (kind, reply)
}

fn bad_request(msg: impl Into<String>) -> Reply {
    Reply::Error(StepError::new(ErrorKind::BadRequest, msg))
}

#[cfg(test)]
mod test {
    use std::time::Instant;

    use serde_json::json;
    use tokio::io::AsyncWriteExt;

    use super::*;
    use crate::browser::DEFAULT_SESSION;

    /// Sends `request` as one frame to a fresh service, and reads its reply.
    async fn call(request: &serde_json::Value) -> Reply {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        LxTask::spawn("browser service", serve(listener)).detach();
        let mut stream = TcpStream::connect(addr).await.unwrap();
        browser::send(&mut stream, request, MAX_REQUEST)
            .await
            .unwrap();
        let reply = browser::recv::<Reply>(&mut stream, MAX_REPLY).await;
        // One request per connection.
        let next = browser::recv::<Reply>(&mut stream, MAX_REPLY).await;
        assert!(next.unwrap().is_none());
        reply.unwrap().unwrap()
    }

    fn error_kind(reply: Reply) -> ErrorKind {
        match reply {
            Reply::Error(e) => e.kind,
            Reply::Ok(ok) => panic!("expected an error, got {ok}"),
        }
    }

    #[tokio::test]
    async fn pings_answer_the_version() {
        let ping =
            json!({ "v": 1, "session": "s", "step": { "kind": "ping" } });
        let Reply::Ok(ok) = call(&ping).await else {
            panic!("expected ok");
        };
        let pong = serde_json::from_value::<Pong>(ok).unwrap();
        assert_eq!(pong.version, env!("CARGO_PKG_VERSION"));
    }

    /// Requests the service can't take are answered with an error that
    /// says why.
    #[tokio::test]
    async fn refused_requests_say_why() {
        let newer = json!({ "v": 2, "step": { "kind": "ping", "x": [] } });
        assert_eq!(error_kind(call(&newer).await), ErrorKind::UnknownVersion);
        let unknown =
            json!({ "v": 1, "session": "s", "step": { "kind": "click" } });
        assert_eq!(error_kind(call(&unknown).await), ErrorKind::UnknownStep);
        let long = "a".repeat(browser::MAX_SESSION_NAME + 1);
        let long =
            json!({ "v": 1, "session": long, "step": { "kind": "ping" } });
        assert_eq!(error_kind(call(&long).await), ErrorKind::BadRequest);
        let malformed = json!({ "v": 1, "step": "ping" });
        assert_eq!(error_kind(call(&malformed).await), ErrorKind::BadRequest);
        let no_version = json!({ "session": "s" });
        assert_eq!(error_kind(call(&no_version).await), ErrorKind::BadRequest);
    }

    /// A request that opens as HTTP does is answered with an error frame.
    #[tokio::test]
    async fn http_is_refused() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        LxTask::spawn("browser service", serve(listener)).detach();
        let mut stream = TcpStream::connect(addr).await.unwrap();
        // No more than the service reads, which a close would reset.
        stream.write_all(b"GET ").await.unwrap();
        let reply = browser::recv::<Reply>(&mut stream, MAX_REPLY).await;
        assert_eq!(error_kind(reply.unwrap().unwrap()), ErrorKind::BadRequest);
    }

    /// Connections past the bound wait, unread, for one being served to end.
    /// Those that send only a length hold the bound and no more, and a ping
    /// behind them is answered once they time out.
    #[tokio::test]
    async fn stalled_connections_wait_their_turn() {
        const CONNECTIONS: usize = 4;
        const TIMEOUT: Duration = Duration::from_millis(300);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let serve = serve_with(listener, CONNECTIONS, TIMEOUT);
        LxTask::spawn("browser service", serve).detach();

        // Twice the bound, each declaring the longest request, then a ping.
        let started = Instant::now();
        let mut stalled = Vec::new();
        for _ in 0..2 * CONNECTIONS {
            let mut stream = TcpStream::connect(addr).await.unwrap();
            let len = u32::try_from(MAX_REQUEST).unwrap();
            stream.write_all(&len.to_be_bytes()).await.unwrap();
            stalled.push(stream);
        }
        let mut pinger = TcpStream::connect(addr).await.unwrap();
        let ping = Request {
            v: PROTOCOL_VERSION,
            session: DEFAULT_SESSION.to_owned(),
            step: Step::Ping,
        };
        browser::send(&mut pinger, &ping, MAX_REQUEST)
            .await
            .unwrap();

        // The first `CONNECTIONS` time out together. Had the rest been read
        // as they came, they would too; they time out a turn later.
        for (i, stream) in stalled.iter_mut().enumerate() {
            let reply = browser::recv::<Reply>(stream, MAX_REPLY).await;
            assert_eq!(
                error_kind(reply.unwrap().unwrap()),
                ErrorKind::BadRequest
            );
            let turns = if i < CONNECTIONS { 1 } else { 2 };
            assert!(started.elapsed() >= turns * TIMEOUT, "{i}");
        }
        let reply = browser::recv::<Reply>(&mut pinger, MAX_REPLY).await;
        assert!(matches!(reply.unwrap(), Some(Reply::Ok(_))));
        assert!(started.elapsed() >= 2 * TIMEOUT);
    }
}
