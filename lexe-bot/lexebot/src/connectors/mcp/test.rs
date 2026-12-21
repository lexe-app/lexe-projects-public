//! The client against a fake MCP server of each era.

use std::{
    convert::Infallible,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::State,
    http::{
        HeaderMap,
        header::{AUTHORIZATION, CONTENT_TYPE, WWW_AUTHENTICATE},
    },
    response::{IntoResponse, Response},
    routing::post,
};
use futures_util::{StreamExt, stream};
use serde_json::{Map, Value, json};
use tokio::{net::TcpListener, sync::mpsc};

use super::*;

/// Where the fake's 401 says its resource metadata is.
const METADATA: &str =
    "https://mcp.example.com/.well-known/oauth-protected-resource/mcp";

/// The fake server: its era, the token it wants, and what it got.
#[derive(Default)]
struct Fake {
    /// It speaks the legacy era alone.
    legacy: bool,
    token: Option<&'static str>,
    /// The legacy sessions it has open.
    sessions: Vec<String>,
    /// How many sessions it has opened.
    opened: usize,
    got: Vec<Got>,
    /// The client's replies to its requests.
    replies: Vec<Value>,
    /// The request whose stream it ended early, to answer on a resume.
    resumable: Option<Value>,
}

/// A request the fake got: its JSON-RPC method, or `GET` for a resume.
#[derive(Clone, Debug)]
struct Got {
    method: String,
    headers: HeaderMap,
    body: Value,
}

type Shared = Arc<Mutex<Fake>>;

impl Got {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|value| value.to_str().unwrap())
    }
}

/// Serves `fake`, and returns it and a client of it.
async fn serve(fake: Fake) -> (Shared, Client) {
    crate::install_crypto();
    let fake = Arc::new(Mutex::new(fake));
    let app = Router::new()
        .route("/mcp", post(answer).get(resume))
        .with_state(fake.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (fake, Client::local(&format!("http://{addr}/mcp")))
}

/// A tool of the fake's, which sends its `region` in a header too.
fn tool(name: &str) -> Value {
    json!({
        "name": name,
        "description": "Finds things",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": { "type": "string" },
                "region": { "type": "string", "x-mcp-header": "Region" },
            },
        },
        "annotations": { "readOnlyHint": true },
    })
}

fn checked(name: &str) -> Tool {
    Tool::checked(tool(name)).unwrap()
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(object) => object,
        _ => panic!("Not an object"),
    }
}

fn text(text: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": text }] })
}

fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    let error = json!({ "code": code, "message": message });
    json!({ "jsonrpc": "2.0", "id": id, "error": error })
}

fn event(message: &Value) -> String {
    format!("data: {message}\n\n")
}

fn events(body: impl Into<Body>) -> Response {
    ([(CONTENT_TYPE, "text/event-stream")], body.into()).into_response()
}

fn progress() -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/progress",
        "params": { "progressToken": 1, "progress": 1 },
    })
}

async fn answer(
    State(fake): State<Shared>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let body = serde_json::from_slice::<Value>(&body).unwrap();
    let method = body["method"].as_str().unwrap_or_default().to_owned();
    let got = Got {
        method: method.clone(),
        headers: headers.clone(),
        body: body.clone(),
    };
    let mut state = fake.lock().unwrap();
    state.got.push(got);
    if let Some(token) = state.token {
        let bearer = format!("Bearer {token}");
        if headers
            .get(AUTHORIZATION)
            .is_none_or(|value| value != &bearer)
        {
            let challenge = format!(
                "Bearer error=\"invalid_token\", \
                 resource_metadata=\"{METADATA}\", scope=\"files:read\""
            );
            let headers = [(WWW_AUTHENTICATE, challenge)];
            return (StatusCode::UNAUTHORIZED, headers).into_response();
        }
    }
    // The client's reply to a request of the fake's.
    if method.is_empty() {
        state.replies.push(body);
        return StatusCode::ACCEPTED.into_response();
    }

    let id = body["id"].clone();
    if !state.legacy {
        drop(state);
        return modern(&method, &id, &body["params"]);
    }
    if method == "initialize" {
        state.opened += 1;
        let session = format!("s{}", state.opened);
        state.sessions.push(session.clone());
        let agreed = json!({
            "protocolVersion": "2025-11-25",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "fake", "version": "1" },
        });
        let headers = [("mcp-session-id", session)];
        return (headers, Json(result(&id, agreed))).into_response();
    }
    let session = headers.get("mcp-session-id").map(|id| id.to_str().unwrap());
    match session {
        None => {
            let msg = "Bad Request: No valid session ID provided";
            let refusal = Json(error(&Value::Null, -32000, msg));
            return (StatusCode::BAD_REQUEST, refusal).into_response();
        }
        Some(id) if !state.sessions.iter().any(|open| open == id) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Some(_) => (),
    }
    match (method.as_str(), body["params"]["name"].as_str()) {
        ("notifications/initialized", _) =>
            StatusCode::ACCEPTED.into_response(),
        ("tools/list", _) =>
            Json(result(&id, json!({ "tools": [tool("echo")] })))
                .into_response(),
        // Asks the client twice, and answers once both are replied to.
        ("tools/call", Some("ask")) => {
            drop(state);
            let (sender, receiver) = mpsc::channel(4);
            tokio::spawn(async move {
                let ping =
                    json!({ "jsonrpc": "2.0", "id": "p1", "method": "ping" });
                let sample = json!({
                    "jsonrpc": "2.0",
                    "id": "q1",
                    "method": "sampling/createMessage",
                    "params": {},
                });
                sender.send(event(&ping)).await.ok();
                sender.send(event(&sample)).await.ok();
                while fake.lock().unwrap().replies.len() < 2 {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                sender.send(event(&result(&id, text("asked")))).await.ok();
            });
            let chunks = stream::unfold(receiver, |mut receiver| async move {
                let chunk = receiver.recv().await?;
                Some((Ok::<_, Infallible>(chunk), receiver))
            });
            events(Body::from_stream(chunks))
        }
        // Asks the client more than one call allows, then answers.
        ("tools/call", Some("pester")) => {
            let pings = (0..=MAX_SERVER_REQUESTS).map(|n| {
                event(&json!({ "jsonrpc": "2.0", "id": n, "method": "ping" }))
            });
            let answer = event(&result(&id, text("pestered")));
            events(pings.chain([answer]).collect::<String>())
        }
        // Ends the stream after an event to resume from.
        ("tools/call", Some("resume")) => {
            state.resumable = Some(id);
            events("id: e1\nretry: 10\ndata: \n\n")
        }
        ("tools/call", _) => Json(result(&id, text("echoed"))).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A modern server's answer to `method`, by the tool called.
fn modern(method: &str, id: &Value, params: &Value) -> Response {
    let reply = |answer: Value| Json(answer).into_response();
    match (method, params["name"].as_str()) {
        ("tools/list", _) => match params["cursor"].as_str() {
            None => {
                let bad = json!({
                    "name": "bad name!",
                    "inputSchema": { "type": "object" },
                });
                let page = json!({
                    "tools": [tool("search"), bad],
                    "nextCursor": "2",
                    "ttlMs": 60_000,
                });
                reply(result(id, page))
            }
            Some(_) => {
                let page = json!({ "tools": [tool("echo")], "ttlMs": 30_000 });
                reply(result(id, page))
            }
        },
        // A stream with notifications, and another request's answer,
        // before its own.
        ("tools/call", Some("slow")) => {
            let other = result(&json!(999), text("not this"));
            let mine = result(id, text("slow, but here"));
            events(
                [progress(), other, mine]
                    .iter()
                    .map(event)
                    .collect::<String>(),
            )
        }
        ("tools/call", Some("invalid")) => {
            let invalid = Json(error(id, -32602, "Invalid params"));
            (StatusCode::BAD_REQUEST, invalid).into_response()
        }
        ("tools/call", Some("big")) => {
            let big = "x".repeat(MAX_ANSWER);
            reply(result(id, text(&big)))
        }
        ("tools/call", Some("never")) => {
            let first = stream::iter([Ok::<_, Infallible>(event(&progress()))]);
            events(Body::from_stream(first.chain(stream::pending())))
        }
        // Wants the call again twice, with a new state each time.
        ("tools/call", Some("again")) => {
            let state = match params["requestState"].as_str() {
                None => "one",
                Some("one") => "two",
                Some(state) => return reply(result(id, text(state))),
            };
            let retry = json!({
                "resultType": "input_required",
                "requestState": state,
            });
            reply(result(id, retry))
        }
        ("tools/call", _) => {
            let arguments = params["arguments"].to_string();
            let echoed = json!({
                "resultType": "complete",
                "content": [{ "type": "text", "text": arguments }],
            });
            reply(result(id, echoed))
        }
        _ => {
            let unknown = Json(error(id, -32601, "Method not found"));
            (StatusCode::NOT_FOUND, unknown).into_response()
        }
    }
}

/// `GET /mcp`: the answer to the stream ended early, after its event.
async fn resume(State(fake): State<Shared>, headers: HeaderMap) -> Response {
    let mut state = fake.lock().unwrap();
    let got = Got {
        method: "GET".to_owned(),
        headers: headers.clone(),
        body: Value::Null,
    };
    state.got.push(got);
    let id = state.resumable.take().unwrap();
    assert_eq!(headers["last-event-id"], "e1");
    events(event(&result(&id, text("resumed"))))
}

fn methods(fake: &Shared) -> Vec<String> {
    let got = &fake.lock().unwrap().got;
    got.iter().map(|got| got.method.clone()).collect()
}

fn last(fake: &Shared) -> Got {
    fake.lock().unwrap().got.last().unwrap().clone()
}

#[test]
fn a_server_is_https_with_a_domain_name() {
    crate::install_crypto();
    let http = Client::http();
    Client::new(http.clone(), "https://mcp.example.com/mcp?x=1").unwrap();
    let refused = [
        "http://mcp.example.com/mcp",
        "https://203.0.113.7/mcp",
        "https://[2001:db8::1]/mcp",
        "https://user:pass@mcp.example.com/mcp",
        "https://mcp.example.com/mcp#here",
        "mcp.example.com",
    ];
    for url in refused {
        assert!(Client::new(http.clone(), url).is_err(), "{url}");
    }
}

#[tokio::test]
async fn a_modern_server_lists_and_calls_tools() {
    let (fake, client) = serve(Fake::default()).await;
    let list = client.list_tools(None).await.unwrap();
    let names = list.tools.iter().map(|tool| &tool.name).collect::<Vec<_>>();
    assert_eq!(names, ["search", "echo"]);
    assert_eq!((list.dropped, list.cut), (1, false));
    assert_eq!(list.ttl, Some(Duration::from_secs(30)));
    let got = fake.lock().unwrap().got.clone();
    assert_eq!(got[0].body["params"].get("cursor"), None);
    assert_eq!(got[1].body["params"]["cursor"], "2");
    assert_eq!(got[1].header("mcp-name"), None);

    let arguments = object(json!({ "query": "café", "region": "Zürich" }));
    let output = client.call_tool(None, &list.tools[0], arguments).await;
    let expected =
        json!({ "untrusted": r#"{"query":"café","region":"Zürich"}"# });
    assert_eq!(output.unwrap().content, expected);

    let call = last(&fake);
    assert_eq!(call.header("mcp-protocol-version"), Some(MODERN));
    assert_eq!(call.header("mcp-method"), Some("tools/call"));
    assert_eq!(call.header("mcp-name"), Some("search"));
    assert_eq!(
        call.header("mcp-param-region"),
        Some("=?base64?WsO8cmljaA==?=")
    );
    assert_eq!(
        call.header("accept"),
        Some("application/json, text/event-stream")
    );
    assert_eq!(call.header("authorization"), None);
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": MODERN,
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": helpers::client_info(),
    });
    assert_eq!(call.body["params"]["_meta"], meta);

    // Once the server is known to be modern, its 400 is a refusal.
    let output = client
        .call_tool(None, &checked("invalid"), Map::new())
        .await;
    let refused = matches!(output, Err(McpError::Refused { code: -32602, .. }));
    assert!(refused);
    let expected = ["tools/list", "tools/list", "tools/call", "tools/call"];
    assert_eq!(methods(&fake), expected);
}

#[test]
fn a_refusal_is_legacy_without_a_modern_error() {
    let error = |code: i64, supported: &[&str]| {
        let data = json!({ "supported": supported });
        Some(json!({ "code": code, "message": "No", "data": data }))
    };
    let legacy = [
        (StatusCode::BAD_REQUEST, None),
        (StatusCode::BAD_REQUEST, error(-32000, &[])),
        (StatusCode::NOT_FOUND, None),
        (StatusCode::METHOD_NOT_ALLOWED, None),
        // A modern server that speaks no modern revision of this client's.
        (StatusCode::BAD_REQUEST, error(-32022, &["2025-06-18"])),
    ];
    let not_legacy = [
        (StatusCode::BAD_REQUEST, error(-32020, &[])),
        (StatusCode::BAD_REQUEST, error(-32021, &[])),
        (StatusCode::BAD_REQUEST, error(-32022, &["2027-01-01"])),
        (StatusCode::NOT_FOUND, error(-32601, &[])),
        (StatusCode::INTERNAL_SERVER_ERROR, None),
    ];
    for (status, error) in legacy {
        let legacy = helpers::is_legacy(status, error.as_ref());
        assert!(legacy, "{status} {error:?}");
    }
    for (status, error) in not_legacy {
        let legacy = helpers::is_legacy(status, error.as_ref());
        assert!(!legacy, "{status} {error:?}");
    }
}

#[tokio::test]
async fn a_legacy_server_gets_a_session_and_a_new_one_after_a_404() {
    let legacy = Fake {
        legacy: true,
        ..Fake::default()
    };
    let (fake, client) = serve(legacy).await;
    let list = client.list_tools(None).await.unwrap();
    assert_eq!(list.tools, [checked("echo")]);
    // The server ends its session.
    fake.lock().unwrap().sessions.clear();
    let output = client.call_tool(None, &list.tools[0], Map::new()).await;
    assert_eq!(output.unwrap().content, json!({ "untrusted": "echoed" }));

    // A modern request first, then a session, and another after the 404.
    let expected = [
        "tools/list",
        "initialize",
        "notifications/initialized",
        "tools/list",
        "tools/call",
        "initialize",
        "notifications/initialized",
        "tools/call",
    ];
    assert_eq!(methods(&fake), expected);
    let got = fake.lock().unwrap().got.clone();
    let initialize = &got[1].body["params"];
    assert_eq!(initialize["protocolVersion"], LEGACY[0]);
    assert_eq!(initialize["capabilities"], json!({}));
    let call = last(&fake);
    assert_eq!(call.header("mcp-session-id"), Some("s2"));
    assert_eq!(call.header("mcp-protocol-version"), Some("2025-11-25"));
    assert_eq!(call.body["params"].get("_meta"), None);
}

#[tokio::test]
async fn a_stream_answers_after_its_notifications() {
    let (_fake, client) = serve(Fake::default()).await;
    let output = client.call_tool(None, &checked("slow"), Map::new()).await;
    let expected = json!({ "untrusted": "slow, but here" });
    assert_eq!(output.unwrap().content, expected);
}

#[tokio::test]
async fn an_answer_over_its_cap_fails() {
    let (_fake, client) = serve(Fake::default()).await;
    let output = client.call_tool(None, &checked("big"), Map::new()).await;
    let msg = "The server answered with over 1 MiB";
    assert_eq!(output.unwrap_err().to_string(), msg);
}

#[tokio::test]
async fn an_answer_that_never_ends_fails_at_the_deadline() {
    let (_fake, mut client) = serve(Fake::default()).await;
    client.deadline = Duration::from_secs(1);
    let output = client.call_tool(None, &checked("never"), Map::new()).await;
    let msg = "The server didn't answer within 1 s";
    assert_eq!(output.unwrap_err().to_string(), msg);
}

#[tokio::test]
async fn a_request_state_is_echoed_on_each_retry() {
    let (fake, client) = serve(Fake::default()).await;
    let output = client.call_tool(None, &checked("again"), Map::new()).await;
    assert_eq!(output.unwrap().content, json!({ "untrusted": "two" }));
    let got = fake.lock().unwrap().got.clone();
    let states = got
        .iter()
        .map(|got| got.body["params"].get("requestState").cloned())
        .collect::<Vec<_>>();
    assert_eq!(states, [None, Some(json!("one")), Some(json!("two"))]);
    let ids = got.iter().map(|got| got.body["id"].as_u64().unwrap());
    assert_eq!(ids.collect::<Vec<_>>(), [1, 2, 3]);
}

#[tokio::test]
async fn a_legacy_server_request_is_answered_or_refused() {
    let legacy = Fake {
        legacy: true,
        ..Fake::default()
    };
    let (fake, client) = serve(legacy).await;
    let output = client.call_tool(None, &checked("ask"), Map::new()).await;
    assert_eq!(output.unwrap().content, json!({ "untrusted": "asked" }));
    let replies = fake.lock().unwrap().replies.clone();
    let pong = result(&json!("p1"), json!({}));
    let refusal = error(&json!("q1"), -32601, "Not offered");
    assert_eq!(replies, [pong, refusal]);
}

/// A legacy server that asks more than one call allows fails the call,
/// and its requests past the bound go unanswered.
#[tokio::test]
async fn a_legacy_server_that_asks_too_much_fails_the_call() {
    let legacy = Fake {
        legacy: true,
        ..Fake::default()
    };
    let (fake, client) = serve(legacy).await;
    let output = client.call_tool(None, &checked("pester"), Map::new()).await;
    let error = output.unwrap_err().to_string();
    let msg = "The server sent more requests of its own than one call allows";
    assert_eq!(error, msg);
    assert_eq!(fake.lock().unwrap().replies.len(), MAX_SERVER_REQUESTS);
}

#[tokio::test]
async fn a_legacy_stream_ended_early_is_resumed() {
    let legacy = Fake {
        legacy: true,
        ..Fake::default()
    };
    let (fake, client) = serve(legacy).await;
    let output = client.call_tool(None, &checked("resume"), Map::new()).await;
    assert_eq!(output.unwrap().content, json!({ "untrusted": "resumed" }));
    let get = last(&fake);
    assert_eq!(get.method, "GET");
    assert_eq!(get.header("mcp-session-id"), Some("s1"));
    assert_eq!(get.header("accept"), Some("text/event-stream"));
}

#[tokio::test]
async fn a_401_carries_its_challenge() {
    let wants = Fake {
        token: Some("t0ken"),
        ..Fake::default()
    };
    let (fake, client) = serve(wants).await;
    let McpError::SignIn(challenge) =
        client.list_tools(None).await.unwrap_err()
    else {
        panic!("Not a sign-in");
    };
    let expected = Challenge {
        resource_metadata: Some(METADATA.to_owned()),
        scope: Some("files:read".to_owned()),
        error: Some("invalid_token".to_owned()),
    };
    assert_eq!(challenge, expected);

    client.list_tools(Some("t0ken")).await.unwrap();
    assert_eq!(last(&fake).header("authorization"), Some("Bearer t0ken"));
}
