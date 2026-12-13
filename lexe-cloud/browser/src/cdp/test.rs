use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{io::DuplexStream, time};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        handshake::server::{ErrorResponse, Request, Response},
    },
};

use super::*;

/// The longest message the tests' connections take.
const MAX_MESSAGE: usize = 1024;

/// `Browser.getVersion`, a command the tests send.
#[derive(Serialize)]
struct GetVersion {}

#[derive(Debug, Deserialize)]
struct Version {
    product: String,
}

impl Command for GetVersion {
    const METHOD: &'static str = "Browser.getVersion";
    type Returns = Version;
}

#[tokio::test]
async fn a_command_gets_its_answer_and_an_event_its_listener() {
    let (cdp, mut browser) = connected().await;
    let mut events = cdp.events();
    let session = SessionId("s1".to_owned());

    let navigate = page::Navigate {
        url: "https://example.com/".to_owned(),
    };
    let browser_side = async {
        let command = browser.command().await;
        assert_eq!(command["method"], "Page.navigate");
        assert_eq!(command["sessionId"], "s1");
        assert_eq!(command["params"], json!({ "url": "https://example.com/" }));
        let params = json!({
            "frameId": "f", "loaderId": "l", "name": "load", "timestamp": 1.5,
        });
        let event = json!({
            "method": "Page.lifecycleEvent",
            "sessionId": "s1",
            "params": params,
        });
        browser.send(event).await;
        let result = json!({ "frameId": "f", "loaderId": "l" });
        browser
            .send(json!({ "id": command["id"], "result": result }))
            .await;
    };
    let (navigated, ()) =
        tokio::join!(cdp.call(Some(&session), &navigate), browser_side);
    let navigated = navigated.unwrap();
    assert_eq!(navigated.loader_id, Some(page::LoaderId("l".to_owned())));
    assert!(!navigated.is_download);

    let event = events.next().await.unwrap();
    assert!(event.parse::<page::LifecycleEvent>(None).is_none());
    let lifecycle = event.parse::<page::LifecycleEvent>(Some(&session));
    assert_eq!(lifecycle.unwrap().name, "load");
}

#[tokio::test]
async fn a_refusal_or_an_unreadable_answer_fails_the_command() {
    let (cdp, mut browser) = connected().await;

    let browser_side = async {
        let command = browser.command().await;
        assert!(command.get("sessionId").is_none());
        let error =
            json!({ "code": -32601, "message": "'Foo.bar' wasn't found" });
        browser
            .send(json!({ "id": command["id"], "error": error }))
            .await;
        let command = browser.command().await;
        let result = json!({ "product": 7 });
        browser
            .send(json!({ "id": command["id"], "result": result }))
            .await;
    };
    let calls = async {
        let refused = cdp.call(None, &GetVersion {}).await;
        (refused, cdp.call(None, &GetVersion {}).await)
    };
    let ((refused, unreadable), ()) = tokio::join!(calls, browser_side);
    let Err(CdpError::Refused { method, message }) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(method, "Browser.getVersion");
    assert_eq!(message, "'Foo.bar' wasn't found");
    assert!(matches!(unreadable, Err(CdpError::Unreadable { .. })));
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_command_times_out() {
    let (cdp, mut browser) = connected().await;

    let browser_side = async {
        let late = browser.command().await;
        let command = browser.command().await;
        // The answer to the command that timed out goes unread.
        let result = json!({ "product": "late" });
        browser
            .send(json!({ "id": late["id"], "result": result }))
            .await;
        let result = json!({ "product": "Chrome/142" });
        browser
            .send(json!({ "id": command["id"], "result": result }))
            .await;
    };
    let calls = async {
        let timed_out = cdp.call(None, &GetVersion {}).await;
        (timed_out, cdp.call(None, &GetVersion {}).await)
    };
    let ((timed_out, answered), ()) = tokio::join!(calls, browser_side);
    assert!(matches!(
        timed_out,
        Err(CdpError::Timeout("Browser.getVersion"))
    ));
    assert_eq!(answered.unwrap().product, "Chrome/142");
}

/// A target's crash fails the command waiting on its session at once,
/// though the event still goes to listeners, and no other session's: that
/// one is answered later. The session stays crashed until its target goes
/// elsewhere, or it is detached.
#[tokio::test(start_paused = true)]
async fn a_crashed_targets_commands_fail_at_once() {
    let (cdp, mut browser) = connected().await;
    let mut events = cdp.events();
    let crashing = SessionId("s1".to_owned());
    let other = SessionId("s2".to_owned());
    fn event(method: &str, session: &str) -> Value {
        json!({ "method": method, "sessionId": session, "params": {} })
    }

    let browser_side = async {
        let first = browser.command().await;
        let second = browser.command().await;
        let answered = match first["sessionId"] == "s2" {
            true => first,
            false => second,
        };
        browser.send(event("Inspector.targetCrashed", "s1")).await;
        time::sleep(Duration::from_secs(5)).await;
        let result = json!({ "product": "Chrome/142" });
        browser
            .send(json!({ "id": answered["id"], "result": result }))
            .await;
    };
    let began = time::Instant::now();
    let crashed = async {
        let crashed = cdp.call(Some(&crashing), &GetVersion {}).await;
        (crashed, began.elapsed())
    };
    let ((crashed, waited), answered, ()) = tokio::join!(
        crashed,
        cdp.call(Some(&other), &GetVersion {}),
        browser_side
    );
    assert!(matches!(
        crashed,
        Err(CdpError::Crashed("Browser.getVersion"))
    ));
    assert!(waited < Duration::from_secs(1), "{waited:?}");
    assert_eq!(answered.unwrap().product, "Chrome/142");
    let heard = events.next().await.unwrap();
    let crash = heard.parse::<inspector::TargetCrashed>(Some(&crashing));
    assert!(crash.is_some());
    assert!(cdp.is_crashed(&crashing));
    assert!(!cdp.is_crashed(&other));

    // Answered, a command shows the events before it were taken.
    let browser_side = async {
        let reloaded = "Inspector.targetReloadedAfterCrash";
        browser.send(event(reloaded, "s1")).await;
        browser.send(event("Inspector.targetCrashed", "s2")).await;
        let detached = json!({
            "method": "Target.detachedFromTarget",
            "params": { "sessionId": "s2" },
        });
        browser.send(detached).await;
        let command = browser.command().await;
        let result = json!({ "product": "Chrome/142" });
        browser
            .send(json!({ "id": command["id"], "result": result }))
            .await;
    };
    let (answered, ()) =
        tokio::join!(cdp.call(None, &GetVersion {}), browser_side);
    answered.unwrap();
    assert!(!cdp.is_crashed(&crashing));
    assert!(!cdp.is_crashed(&other));
}

#[tokio::test]
async fn a_dead_stream_ends_every_wait() {
    let (cdp, mut browser) = connected().await;
    let mut events = cdp.events();

    // The browser dies with a command unanswered.
    let browser_side = async move {
        browser.command().await;
        drop(browser);
    };
    let (answer, ()) =
        tokio::join!(cdp.call(None, &GetVersion {}), browser_side);
    assert!(matches!(answer, Err(CdpError::Closed)));

    assert!(cdp.is_closed());
    assert!(events.next().await.is_none());
    let answer = cdp.call(None, &GetVersion {}).await;
    assert!(matches!(answer, Err(CdpError::Closed)));
}

/// An answer over a command's most bytes fails it unread. A message over
/// the longest the connection takes ends the connection, and fails the
/// command it answers the same way.
#[tokio::test]
async fn a_too_large_answer_fails_its_command() {
    let (cdp, mut browser) = connected().await;

    let browser_side = async {
        let products = ["Chrome/142".to_owned(), "x".repeat(200)];
        for product in products.into_iter().chain(["x".repeat(MAX_MESSAGE)]) {
            let command = browser.command().await;
            let result = json!({ "product": product });
            browser
                .send(json!({ "id": command["id"], "result": result }))
                .await;
        }
    };
    let calls = async {
        let fits = cdp.call_within(None, &GetVersion {}, 100).await;
        let over = cdp.call_within(None, &GetVersion {}, 100).await;
        (fits, over, cdp.call(None, &GetVersion {}).await)
    };
    let ((fits, over, too_long), ()) = tokio::join!(calls, browser_side);
    let (version, bytes) = fits.unwrap();
    assert_eq!(version.product, "Chrome/142");
    assert_eq!(bytes, r#"{"product":"Chrome/142"}"#.len());
    let method = "Browser.getVersion";
    assert!(matches!(over, Err(CdpError::TooLarge(m)) if m == method));
    assert!(matches!(too_long, Err(CdpError::TooLarge(m)) if m == method));
    assert!(cdp.is_closed());
}

/// An event over [`Cdp::MAX_EVENT`] is dropped, but for a dialog's, which
/// its page waits on.
#[tokio::test]
async fn a_long_event_is_dropped_but_a_dialogs() {
    let (cdp, mut browser) = connected_taking(1 << 20).await;
    let mut events = cdp.events();

    let long = "x".repeat(Cdp::MAX_EVENT);
    let dialog = json!({ "message": long, "type": "alert" });
    let sent = [
        ("Page.lifecycleEvent", json!({ "name": long })),
        ("Page.javascriptDialogOpening", dialog),
        ("Page.lifecycleEvent", json!({ "name": "load" })),
    ];
    for (method, params) in sent {
        browser
            .send(json!({ "method": method, "params": params }))
            .await;
    }
    let first = events.next().await.unwrap();
    assert_eq!(first.method, "Page.javascriptDialogOpening");
    let second = events.next().await.unwrap();
    assert_eq!(second.method, "Page.lifecycleEvent");
    assert_eq!(second.params.get(), r#"{"name":"load"}"#);
}

/// A [`Cdp`] connected to a browser the test plays.
async fn connected() -> (Cdp, FakeBrowser) {
    connected_taking(MAX_MESSAGE).await
}

/// [`connected`], taking messages of at most `max_message` bytes.
async fn connected_taking(max_message: usize) -> (Cdp, FakeBrowser) {
    let (client, server) = tokio::io::duplex(1 << 16);
    let path = "/devtools/browser/b1";
    // The handshake's callback answers a refusal as its error.
    #[allow(clippy::result_large_err)]
    let check = |request: &Request, response: Response| {
        assert_eq!(request.uri().path(), path);
        // Chromium refuses an `Origin` it wasn't told to take.
        assert!(request.headers().get("origin").is_none());
        Ok::<_, ErrorResponse>(response)
    };
    let (cdp, socket) = tokio::join!(
        Cdp::open(Box::new(client), 9222, path, max_message),
        tokio_tungstenite::accept_hdr_async(server, check),
    );
    (cdp.unwrap(), FakeBrowser(socket.unwrap()))
}

/// The far end of a [`Cdp`].
struct FakeBrowser(WebSocketStream<DuplexStream>);

impl FakeBrowser {
    /// The next command, as JSON.
    async fn command(&mut self) -> Value {
        loop {
            if let Message::Text(text) = self.0.next().await.unwrap().unwrap() {
                return serde_json::from_str(&text).unwrap();
            }
        }
    }

    async fn send(&mut self, message: Value) {
        let message = Message::text(message.to_string());
        self.0.send(message).await.unwrap();
    }
}
