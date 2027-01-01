//! A fake of Tinfoil's search server
//! (<https://docs.tinfoil.sh/guides/mcp-websearch>), in process, as a search
//! reaches it through its proxy: MCP's Streamable HTTP, without sessions, at
//! `POST /mcp`. It answers a `tools/call` of its `search` tool as the server
//! does: with one event of a `text/event-stream`, whose data is the JSON-RPC
//! result, its `structuredContent` also serialized as the text of its
//! `content`. Its checks are the server's: a bearer key, both media types in
//! `Accept`, a query, and at most 30 results; a bad argument is an `isError`
//! result, an unknown tool or method a JSON-RPC error. Each result is made
//! up, and the first's content is longer than the budget asked, as Exa's
//! often is. The next search is answered as a test says ([`Next`]).

use std::{
    collections::VecDeque,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, task::JoinHandle};

/// The fake, serving until dropped.
pub struct FakeSearch {
    /// `http://127.0.0.1:<port>/mcp`: a home's search URL.
    pub url: String,
    state: Arc<Mutex<Inner>>,
    server: JoinHandle<()>,
}

/// A search the fake was asked for, as it came.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Asked {
    pub query: String,
    pub max_results: Option<u64>,
    pub max_content_chars: Option<u64>,
    /// The bearer key.
    pub key: String,
    /// The `X-Tinfoil-Tool-PII-Check` header.
    pub pii_check: Option<String>,
    /// The `X-Tinfoil-Tool-Injection-Check` header.
    pub injection_check: Option<String>,
}

/// How the fake answers a search, other than with its results.
#[derive(Clone, Debug)]
pub enum Next {
    /// With the server's own failure, an `isError` result of these words,
    /// such as [`FakeSearch::FAILED`].
    Failed(String),
    /// With `status`, and an error body of OpenAI's shape, as Tinfoil's
    /// hosts answer outside a tool's result.
    Status(u16),
    /// With a redirect, 307, to this URL.
    Redirect(String),
    /// With 429 `insufficient_quota`, as Tinfoil refuses a model request
    /// whose key is at its cap. What it answers such a search is unknown.
    AtCap,
    /// With a result that holds no `structuredContent`.
    Unreadable,
    /// With its results, after this long.
    Slow(Duration),
}

#[derive(Default)]
struct Inner {
    searches: Vec<Asked>,
    next: VecDeque<Next>,
}

impl FakeSearch {
    /// The most results a search may ask for, as the server's
    /// `MaxSearchResults`.
    pub const MAX_RESULTS: u64 = 30;
    /// How many results a search gets that asks for none, or for 0.
    pub const DEFAULT_RESULTS: u64 = 8;
    /// The words of the server's `isError` result when its provider fails.
    pub const FAILED: &str =
        "search provider unavailable; retry after a short delay";

    pub async fn start() -> Self {
        let addr = SocketAddr::from(([127, 0, 0, 1], 0));
        Self::serve(TcpListener::bind(addr).await.expect("Binds"))
    }

    /// The fake on `listener`.
    pub fn serve(listener: TcpListener) -> Self {
        let state = Arc::new(Mutex::new(Inner::default()));
        let router = Router::new()
            .route("/mcp", post(mcp))
            .with_state(state.clone());
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.expect("Serves");
        });
        Self { url, state, server }
    }

    /// The searches it was asked for, oldest first.
    pub fn searches(&self) -> Vec<Asked> {
        self.state.lock().unwrap().searches.clone()
    }

    /// Answers the next search as `next` says, after any answers set before.
    pub fn answer_next(&self, next: Next) {
        self.state.lock().unwrap().next.push_back(next);
    }

    /// The results it makes up for `query`: `count` pages of `example.com`,
    /// the first dated, and its content over 1,000 characters.
    pub fn results(query: &str, count: u64) -> Vec<Value> {
        let page = |n: u64| {
            let mut result = json!({
                "title": format!("Result {n} for {query}"),
                "url": format!("https://example.com/{n}"),
                "content": format!("What page {n} says of {query}."),
                "favicon": "https://example.com/favicon.ico",
            });
            if n == 1 {
                let long = format!("Page 1 on {query}. ").repeat(60);
                result["content"] = json!(long.trim_end());
                result["published_date"] = json!("2026-11-20T00:00:00.000Z");
            }
            result
        };
        (1..=count).map(page).collect()
    }
}

impl Drop for FakeSearch {
    fn drop(&mut self) {
        self.server.abort();
    }
}

/// `POST /mcp`: one JSON-RPC request, answered as the server answers it.
async fn mcp(
    State(state): State<Arc<Mutex<Inner>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let header = |name: &str| {
        let value = headers.get(name)?.to_str().ok()?;
        Some(value.to_owned())
    };
    let key = header(header::AUTHORIZATION.as_str())
        .and_then(|auth| auth.strip_prefix("Bearer ").map(str::to_owned))
        .filter(|key| !key.is_empty());
    let Some(key) = key else {
        return helpers::error(StatusCode::UNAUTHORIZED);
    };
    let accept = header(header::ACCEPT.as_str()).unwrap_or_default();
    let accepted = ["application/json", "text/event-stream"]
        .iter()
        .all(|kind| accept.contains(kind));
    if !accepted {
        let msg = "Accept must contain both 'application/json' and \
                   'text/event-stream'";
        return (StatusCode::BAD_REQUEST, msg).into_response();
    }
    let Ok(request) = serde_json::from_slice::<Value>(&body) else {
        return helpers::rpc_error(&Value::Null, -32700, "parse error");
    };
    let id = &request["id"];
    let params = &request["params"];
    if request["method"] != "tools/call" {
        return helpers::rpc_error(id, -32601, "method not found");
    }
    if params["name"] != "search" {
        return helpers::rpc_error(id, -32602, "unknown tool");
    }

    let args = &params["arguments"];
    let asked = Asked {
        query: args["query"].as_str().unwrap_or_default().to_owned(),
        max_results: args["max_results"].as_u64(),
        max_content_chars: args["max_content_chars"].as_u64(),
        key,
        pii_check: header("x-tinfoil-tool-pii-check"),
        injection_check: header("x-tinfoil-tool-injection-check"),
    };
    let next = {
        let mut state = state.lock().unwrap();
        state.searches.push(asked.clone());
        state.next.pop_front()
    };
    if asked.query.is_empty() {
        let why = "the 'query' parameter is required: provide a non-empty \
                   search query string describing what you want to find";
        return helpers::failed(id, why);
    }
    let count = match asked.max_results {
        None | Some(0) => FakeSearch::DEFAULT_RESULTS,
        Some(n) if n <= FakeSearch::MAX_RESULTS => n,
        Some(_) => {
            let max = FakeSearch::MAX_RESULTS;
            return helpers::failed(
                id,
                &format!("'max_results' must not exceed {max}"),
            );
        }
    };

    match next {
        None => (),
        Some(Next::Failed(why)) => return helpers::failed(id, &why),
        Some(Next::Status(status)) => {
            let status = StatusCode::from_u16(status).expect("A status");
            return helpers::error(status);
        }
        Some(Next::Redirect(url)) => {
            let location = [(header::LOCATION, url)];
            return (StatusCode::TEMPORARY_REDIRECT, location).into_response();
        }
        Some(Next::AtCap) => {
            let error = json!({
                "message": "You exceeded your current quota.",
                "type": "insufficient_quota",
                "code": "insufficient_quota",
            });
            let body = json!({ "error": error });
            return (StatusCode::TOO_MANY_REQUESTS, body.to_string())
                .into_response();
        }
        Some(Next::Unreadable) =>
            return helpers::answer(id, json!({ "content": [] })),
        Some(Next::Slow(wait)) => tokio::time::sleep(wait).await,
    }

    // The PII filter is on unless turned off, and masks nothing here.
    let pii = !matches!(asked.pii_check.as_deref(), Some("false" | "0"));
    let mut found = json!({
        "results": FakeSearch::results(&asked.query, count),
        "pii_checked": pii,
        "pii_masked": false,
        "pii_redactions": [],
        "pii_filter_requests": u8::from(pii),
    });
    if pii {
        found["redacted_query"] = json!(asked.query);
    }
    let text = json!({ "type": "text", "text": found.to_string() });
    let result = json!({ "content": [text], "structuredContent": found });
    helpers::answer(id, result)
}

mod helpers {
    use super::*;

    /// The result of request `id`, as the one event of a stream.
    pub(super) fn answer(id: &Value, result: Value) -> Response {
        event(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    /// The server's `isError` result of request `id`, saying `why`.
    pub(super) fn failed(id: &Value, why: &str) -> Response {
        let text = json!({ "type": "text", "text": why });
        let result = json!({
            "isError": true,
            "content": [text],
            "structuredContent": { "pii_filter_requests": 0 },
        });
        answer(id, result)
    }

    /// A JSON-RPC error of request `id`, as its one event.
    pub(super) fn rpc_error(id: &Value, code: i64, message: &str) -> Response {
        let error = json!({ "code": code, "message": message });
        event(json!({ "jsonrpc": "2.0", "id": id, "error": error }))
    }

    /// `status`, with an error body of OpenAI's shape, as Tinfoil's hosts
    /// answer outside a tool's result.
    pub(super) fn error(status: StatusCode) -> Response {
        let message = status.canonical_reason().unwrap_or("Error");
        let kind = "invalid_request_error";
        let body = json!({ "error": { "message": message, "type": kind } });
        let headers = [(header::CONTENT_TYPE, "application/json")];
        (status, headers, body.to_string()).into_response()
    }

    /// `message` as the one event of a stream.
    fn event(message: Value) -> Response {
        let event = format!("event: message\ndata: {message}\n\n");
        let headers = [
            (header::CONTENT_TYPE, "text/event-stream"),
            (header::CACHE_CONTROL, "no-cache, no-transform"),
        ];
        (headers, event).into_response()
    }
}
