//! A client of MCP servers over Streamable HTTP, for their tools alone: it
//! lists a server's tools and calls one, as a modern server (2026-07-28) or
//! a legacy one (2025-11-25 and earlier) expects, every answer bounded.
//! It declares no capabilities, so a server asks it for nothing: no
//! sampling, elicitation or roots.
//!
//! The caller authorizes each request with a bearer token, or none; a
//! server that wants one refuses with [`McpError::SignIn`], and one that
//! wants more scope with [`McpError::Scope`].
//! Everything a server sends, its tools and errors included, is a
//! stranger's text, and no error quotes an answer that couldn't be read.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use lexe_bot_core::session::CONNECTOR_WAIT_SECS;
use reqwest::{
    RequestBuilder, Response, StatusCode, Url,
    header::{self, HeaderMap, HeaderName},
};
use serde_json::{Map, Value, json};

use self::{
    challenge::Challenge,
    legacy::Session,
    sse::Events,
    tools::{CallOutput, Tool, ToolList},
};
use crate::user_secrets::request::PublicOnly;

pub(crate) mod challenge;
pub(crate) mod tools;

mod legacy;
mod sse;
#[cfg(test)]
mod test;

/// The modern revision this client speaks.
const MODERN: &str = "2026-07-28";
/// The legacy revisions it speaks, newest first: `initialize` asks for the
/// first, and the server may agree to any.
const LEGACY: [&str; 4] =
    ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The most of an answer read, in bytes, its one reconnect's included.
const MAX_ANSWER: usize = 1 << 20;
/// The most of a refusal's body read, in bytes.
const MAX_REFUSAL: usize = 64 << 10;
/// The longest a list or a call takes, its retries included.
const DEADLINE: Duration = Duration::from_secs(CONNECTOR_WAIT_SECS);
/// The most tools a list keeps, and pages it reads.
const MAX_TOOLS: usize = 128;
const MAX_PAGES: usize = 8;
/// The longest name a tool keeps, of `[A-Za-z0-9_.-]`.
const MAX_NAME_LEN: usize = 64;
/// The most characters of a tool's description kept.
const MAX_DESCRIPTION_CHARS: usize = 1024;
/// The most characters kept of a tool's title, and of each description and
/// title in its schema.
const MAX_TEXT_CHARS: usize = 300;
/// The largest input schema a tool keeps, as JSON once cut.
const MAX_SCHEMA_LEN: usize = 8 << 10;
/// The most retries of a request that echo only the server's
/// `requestState`.
const MAX_STATE_RETRIES: usize = 3;
/// The wait before a legacy stream's one reconnect if the server's `retry`
/// doesn't say, and the longest whatever it says.
const RECONNECT_WAIT: Duration = Duration::from_secs(1);
const MAX_RECONNECT_WAIT: Duration = Duration::from_secs(5);
/// The longest session id taken.
const MAX_SESSION_ID_LEN: usize = 1024;
/// The most of a legacy server's own requests answered during one call.
const MAX_SERVER_REQUESTS: usize = 16;
/// The most characters of a server's error message kept.
const MAX_MESSAGE_CHARS: usize = 300;

/// The modern errors that a 400 or a 404 may carry, which a legacy server
/// doesn't send: a header mismatch, a missing client capability, an
/// unsupported version, and an unknown method.
const MODERN_ERRORS: [i64; 4] = [-32020, -32021, UNSUPPORTED_VERSION, -32601];
const UNSUPPORTED_VERSION: i64 = -32022;

const PROTOCOL_VERSION: HeaderName =
    HeaderName::from_static("mcp-protocol-version");
const MCP_METHOD: HeaderName = HeaderName::from_static("mcp-method");
const MCP_NAME: HeaderName = HeaderName::from_static("mcp-name");
const SESSION_ID: HeaderName = HeaderName::from_static("mcp-session-id");
const LAST_EVENT_ID: HeaderName = HeaderName::from_static("last-event-id");

/// What an answer this client can't read says, without quoting it.
const UNREAD: &str = "The server answered with something other than MCP";

/// A client of one MCP server.
pub(crate) struct Client {
    http: reqwest::Client,
    url: Url,
    /// What the server speaks, once known.
    era: tokio::sync::Mutex<Era>,
    /// The next JSON-RPC request's id.
    next_id: AtomicU64,
    /// [`DEADLINE`], which tests shorten.
    deadline: Duration,
}

/// What a server speaks.
#[derive(Clone, Debug, Default)]
enum Era {
    /// Not yet known: the next request tries modern first.
    #[default]
    Unknown,
    Modern,
    /// Legacy, in the session made, if one is.
    Legacy(Option<Session>),
}

/// Why a list or a call failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum McpError {
    /// A 401: the server wants a token, or another.
    #[error("{}", .0.why())]
    SignIn(Challenge),
    /// A 403 `insufficient_scope`: the token lacks scope the request needs,
    /// which the challenge names.
    #[error("{}", .0.why())]
    Scope(Challenge),
    /// The server's JSON-RPC error, whose message is a stranger's text,
    /// cut.
    #[error("The server refused the request (error {code})")]
    Refused { code: i64, message: String },
    /// Any other failure, in this client's words.
    #[error("{0}")]
    Failed(String),
}

impl Client {
    /// The HTTP client of every request to a connector's servers, its
    /// sign-in's too: it reaches public addresses alone, over https,
    /// through no proxy, and follows no redirect. Its resolver checks names
    /// alone, so each URL it is given has a domain name.
    pub(crate) fn http() -> reqwest::Client {
        Self::builder()
            .https_only(true)
            .dns_resolver(Arc::new(PublicOnly))
            .build()
            .expect("A client builds")
    }

    /// The same, but for a test's servers, over plain HTTP to loopback.
    #[cfg(test)]
    pub(crate) fn local_http() -> reqwest::Client {
        Self::builder().build().expect("A client builds")
    }

    /// A client of the server at `url` through `http`, [`Self::http`]:
    /// `url` is a server's [`address`](Self::address).
    pub(crate) fn new(
        http: reqwest::Client,
        url: &str,
    ) -> Result<Self, McpError> {
        let Some(address) = Self::address(url) else {
            let why = Self::not_address(url);
            return Err(McpError::Failed(why.to_owned()));
        };
        Ok(Self::with(http, address))
    }

    /// `url`, if it is a server's address: an https URL with a domain name
    /// and no user or fragment, or in tests plain HTTP to loopback.
    pub(crate) fn address(url: &str) -> Option<Url> {
        Url::parse(url).ok().filter(|url| {
            let loopback = cfg!(test) && url.host_str() == Some("127.0.0.1");
            ((url.scheme() == "https" && url.domain().is_some()) || loopback)
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none()
        })
    }

    /// Why `url` isn't a server's [`address`](Self::address).
    pub(crate) fn not_address(url: &str) -> &'static str {
        let signed = Url::parse(url).is_ok_and(|url| {
            !url.username().is_empty() || url.password().is_some()
        });
        match signed {
            true => "Take the sign-in out of the address and use an API token",
            false => "A server's address is an https URL with a domain name",
        }
    }

    /// A client of a test's server at `url`, over plain HTTP to loopback.
    #[cfg(test)]
    fn local(url: &str) -> Self {
        Self::new(Self::local_http(), url).expect("A loopback URL")
    }

    fn builder() -> reqwest::ClientBuilder {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .user_agent("lexe.bot")
    }

    fn with(http: reqwest::Client, url: Url) -> Self {
        Self {
            http,
            url,
            era: tokio::sync::Mutex::default(),
            next_id: AtomicU64::new(1),
            deadline: DEADLINE,
        }
    }

    /// The server's tools, at most [`MAX_TOOLS`] over [`MAX_PAGES`] pages,
    /// less those that break a rule.
    pub(crate) async fn list_tools(
        &self,
        token: Option<&str>,
    ) -> Result<ToolList, McpError> {
        self.bounded(async {
            let mut list = ToolList::default();
            let mut cursor = None;
            for _ in 0..MAX_PAGES {
                let params = Map::from_iter(
                    cursor.take().map(|cursor| ("cursor".to_owned(), cursor)),
                );
                let page = self
                    .request(token, "tools/list", params, &HeaderMap::new())
                    .await?;
                cursor = list.add(page)?;
                if cursor.is_none() {
                    return Ok(list);
                }
            }
            list.cut = true;
            Ok(list)
        })
        .await
    }

    /// Calls `tool`, as the server listed it, with `arguments`.
    pub(crate) async fn call_tool(
        &self,
        token: Option<&str>,
        tool: &Tool,
        arguments: Map<String, Value>,
    ) -> Result<CallOutput, McpError> {
        let headers = tool.headers(&arguments)?;
        let params = Map::from_iter([
            ("name".to_owned(), Value::from(tool.name.as_str())),
            ("arguments".to_owned(), Value::Object(arguments)),
        ]);
        self.bounded(async {
            let result =
                self.request(token, "tools/call", params, &headers).await?;
            Ok(CallOutput::of(&result))
        })
        .await
    }

    /// `future`, unless it outlasts the deadline.
    async fn bounded<T>(
        &self,
        future: impl Future<Output = Result<T, McpError>>,
    ) -> Result<T, McpError> {
        tokio::time::timeout(self.deadline, future)
            .await
            .unwrap_or_else(|_| {
                let secs = self.deadline.as_secs();
                let msg = format!("The server didn't answer within {secs} s");
                Err(McpError::Failed(msg))
            })
    }

    /// `method`'s result. A server that wants the request again with its
    /// `requestState` alone gets it, [`MAX_STATE_RETRIES`] times at most;
    /// one that wants input gets none, as this client offers none.
    async fn request(
        &self,
        token: Option<&str>,
        method: &str,
        mut params: Map<String, Value>,
        headers: &HeaderMap,
    ) -> Result<Map<String, Value>, McpError> {
        for _ in 0..=MAX_STATE_RETRIES {
            let mut result =
                self.exchange(token, method, &params, headers).await?;
            match result.get("resultType").and_then(Value::as_str) {
                // A legacy server's result has none.
                None | Some("complete") => return Ok(result),
                Some("input_required") => (),
                Some(_) => {
                    let msg = "The server answered with a kind of result \
                               this client doesn't know";
                    return Err(McpError::Failed(msg.to_owned()));
                }
            }

            let asks = result
                .get("inputRequests")
                .and_then(Value::as_object)
                .is_some_and(|asks| !asks.is_empty());
            let state = result
                .remove("requestState")
                .filter(|state| state.is_string() && !asks);
            let Some(state) = state else {
                let msg = "The server asked for input this client doesn't give";
                return Err(McpError::Failed(msg.to_owned()));
            };
            params.insert("requestState".to_owned(), state);
        }
        let msg = "The server asked for the request again too many times";
        Err(McpError::Failed(msg.to_owned()))
    }

    /// One request and its answer, as the server's era wants: modern until
    /// the server first refuses that as a legacy server does.
    async fn exchange(
        &self,
        token: Option<&str>,
        method: &str,
        params: &Map<String, Value>,
        headers: &HeaderMap,
    ) -> Result<Map<String, Value>, McpError> {
        let known = self.era.lock().await.clone();
        let probing = match known {
            Era::Unknown => true,
            Era::Modern => false,
            Era::Legacy(_) => return self.legacy(token, method, params).await,
        };
        let result =
            self.modern(token, method, params, headers, probing).await?;
        if let Some(result) = result {
            *self.era.lock().await = Era::Modern;
            return Ok(result);
        }

        {
            let mut era = self.era.lock().await;
            if !matches!(*era, Era::Legacy(_)) {
                *era = Era::Legacy(None);
            }
        }
        self.legacy(token, method, params).await
    }

    /// `method` as a modern request: its result, or `None` if `probing` the
    /// server's era and it refused the request as a legacy server does.
    async fn modern(
        &self,
        token: Option<&str>,
        method: &str,
        params: &Map<String, Value>,
        headers: &HeaderMap,
        probing: bool,
    ) -> Result<Option<Map<String, Value>>, McpError> {
        let mut params = params.clone();
        let meta = json!({
            "io.modelcontextprotocol/protocolVersion": MODERN,
            "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": helpers::client_info(),
        });
        params.insert("_meta".to_owned(), meta);
        let id = self.next_id();
        let body = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let request = self
            .post(token, &body)
            .header(PROTOCOL_VERSION, MODERN)
            .header(MCP_METHOD, method)
            .headers(headers.clone());
        let response = helpers::checked(helpers::send(request).await?)?;

        let status = response.status();
        if !status.is_success() {
            let error = helpers::error_in(response).await;
            if probing && helpers::is_legacy(status, error.as_ref()) {
                return Ok(None);
            }
            return Err(helpers::refusal(status, error));
        }
        let answer = self.answer(response, id, None).await?;
        helpers::result_of(answer).map(Some)
    }

    /// A POST of `body`, with the token if there is one.
    fn post(&self, token: Option<&str>, body: &Value) -> RequestBuilder {
        let request = self
            .http
            .post(self.url.clone())
            .header(header::ACCEPT, "application/json, text/event-stream")
            .json(body);
        helpers::authorized(request, token)
    }

    /// The JSON-RPC response to request `id` in `response`, which is one
    /// JSON object or an event stream, read to [`MAX_ANSWER`] bytes. On a
    /// legacy `session`'s stream, the server's requests are answered,
    /// [`MAX_SERVER_REQUESTS`] at most, and a stream that ends early is
    /// resumed once.
    async fn answer(
        &self,
        response: Response,
        id: u64,
        session: Option<(Option<&str>, &Session)>,
    ) -> Result<Map<String, Value>, McpError> {
        let kind = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .and_then(|kind| kind.split(';').next())
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        match kind.as_str() {
            "application/json" => {
                let body = helpers::read(response, MAX_ANSWER).await?;
                serde_json::from_slice::<Map<String, Value>>(&body)
                    .ok()
                    .filter(|message| helpers::is_answer(message, id))
                    .ok_or_else(|| McpError::Failed(UNREAD.to_owned()))
            }
            "text/event-stream" => self.stream(response, id, session).await,
            _ => Err(McpError::Failed(UNREAD.to_owned())),
        }
    }

    /// As [`Self::answer`], from an event stream: the first event that is
    /// the response, past notifications and events that aren't JSON.
    async fn stream(
        &self,
        mut response: Response,
        id: u64,
        session: Option<(Option<&str>, &Session)>,
    ) -> Result<Map<String, Value>, McpError> {
        let mut events = Events::default();
        let mut left = MAX_ANSWER;
        let mut resumed = false;
        let mut replies = 0;
        loop {
            let chunk = response.chunk().await.map_err(helpers::broke_off)?;
            let Some(chunk) = chunk else {
                // Ended without the answer: a legacy server may have closed
                // it to be polled, after an event to resume from.
                let resumable =
                    session.zip(events.last_id()).filter(|_| !resumed);
                let Some(((token, session), last_id)) = resumable else {
                    let msg = "The server's answer ended before it was given";
                    return Err(McpError::Failed(msg.to_owned()));
                };
                let wait = events.retry().unwrap_or(RECONNECT_WAIT);
                tokio::time::sleep(wait.min(MAX_RECONNECT_WAIT)).await;
                response = self.resume(token, session, last_id).await?;
                events.resume();
                resumed = true;
                continue;
            };

            left = left
                .checked_sub(chunk.len())
                .ok_or_else(helpers::too_long)?;
            for data in events.push(&chunk) {
                let Ok(message) = serde_json::from_str(&data) else {
                    continue;
                };
                if helpers::is_answer(&message, id) {
                    return Ok(message);
                }
                let request = message.contains_key("method")
                    && message.contains_key("id");
                if let Some((token, session)) = session
                    && request
                {
                    replies += 1;
                    if replies > MAX_SERVER_REQUESTS {
                        let msg = "The server sent more requests of its own \
                                   than one call allows";
                        return Err(McpError::Failed(msg.to_owned()));
                    }
                    self.reply(token, session, &message).await?;
                }
            }
        }
    }

    fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }
}

mod helpers {
    use super::*;

    /// `request`, with `token` as its bearer, if there is one.
    pub(super) fn authorized(
        request: RequestBuilder,
        token: Option<&str>,
    ) -> RequestBuilder {
        match token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }

    /// Sends `request`, saying why in this client's words if it fails.
    pub(super) async fn send(
        request: RequestBuilder,
    ) -> Result<Response, McpError> {
        request.send().await.map_err(|e| {
            if PublicOnly::refused(&e) {
                let msg = "The server isn't on the public internet";
                return McpError::Failed(msg.to_owned());
            }
            let e = e.without_url();
            McpError::Failed(format!("Couldn't reach the server: {e}"))
        })
    }

    /// `response`, unless it is a 401, or a 403 for want of scope.
    pub(super) fn checked(response: Response) -> Result<Response, McpError> {
        let unauthorized = response.status() == StatusCode::UNAUTHORIZED;
        if !unauthorized && response.status() != StatusCode::FORBIDDEN {
            return Ok(response);
        }
        let headers = response.headers().get_all(header::WWW_AUTHENTICATE);
        let challenge = Challenge::of(headers);
        match (unauthorized, challenge.wants_scope()) {
            (true, _) => Err(McpError::SignIn(challenge)),
            (false, true) => Err(McpError::Scope(challenge)),
            (false, false) => Ok(response),
        }
    }

    /// `response`'s body, unless it is over `max` bytes.
    pub(super) async fn read(
        mut response: Response,
        max: usize,
    ) -> Result<Vec<u8>, McpError> {
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(broke_off)? {
            if body.len() + chunk.len() > max {
                return Err(too_long());
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    pub(super) fn broke_off(e: reqwest::Error) -> McpError {
        let e = e.without_url();
        McpError::Failed(format!("The server's answer broke off: {e}"))
    }

    pub(super) fn too_long() -> McpError {
        let mib = MAX_ANSWER >> 20;
        McpError::Failed(format!("The server answered with over {mib} MiB"))
    }

    /// Whether `message` is the response to request `id`.
    pub(super) fn is_answer(message: &Map<String, Value>, id: u64) -> bool {
        message.get("id") == Some(&Value::from(id))
            && !message.contains_key("method")
            && (message.contains_key("result") || message.contains_key("error"))
    }

    /// The JSON-RPC error in a refusal's body, if it holds one.
    pub(super) async fn error_in(response: Response) -> Option<Value> {
        let body = read(response, MAX_REFUSAL).await.ok()?;
        let mut answer =
            serde_json::from_slice::<Map<String, Value>>(&body).ok()?;
        answer.remove("error").filter(Value::is_object)
    }

    /// Whether a refusal of a modern request, with `status` and `error`, is
    /// a legacy server's: a 400, 404 or 405 without a modern error.
    pub(super) fn is_legacy(status: StatusCode, error: Option<&Value>) -> bool {
        let legacy_like = [
            StatusCode::BAD_REQUEST,
            StatusCode::NOT_FOUND,
            StatusCode::METHOD_NOT_ALLOWED,
        ];
        if !legacy_like.contains(&status) {
            return false;
        }
        let Some(error) = error else {
            return true;
        };
        let code = error["code"].as_i64().unwrap_or_default();
        if code != UNSUPPORTED_VERSION {
            return !MODERN_ERRORS.contains(&code);
        }
        // A modern server whose revisions this client speaks are legacy.
        let supported = error["data"]["supported"].as_array();
        supported
            .into_iter()
            .flatten()
            .any(|version| LEGACY.iter().any(|legacy| version == legacy))
    }

    /// Why a server refused with `response`, which isn't a success.
    pub(super) async fn refusal_in(response: Response) -> McpError {
        let status = response.status();
        refusal(status, error_in(response).await)
    }

    /// A refusal with `status`, as its JSON-RPC `error` says if it has one.
    pub(super) fn refusal(
        status: StatusCode,
        error: Option<Value>,
    ) -> McpError {
        match error {
            Some(error) => refused(&error),
            None => McpError::Failed(format!("The server answered {status}")),
        }
    }

    /// The result in `answer`, or its error.
    pub(super) fn result_of(
        mut answer: Map<String, Value>,
    ) -> Result<Map<String, Value>, McpError> {
        if let Some(error) = answer.get("error") {
            return Err(refused(error));
        }
        match answer.remove("result") {
            Some(Value::Object(result)) => Ok(result),
            _ => Err(McpError::Failed(UNREAD.to_owned())),
        }
    }

    /// `error`, a JSON-RPC error, as [`McpError::Refused`].
    fn refused(error: &Value) -> McpError {
        let code = error["code"].as_i64().unwrap_or_default();
        let message = error["message"].as_str().unwrap_or_default();
        let message = message.chars().take(MAX_MESSAGE_CHARS).collect();
        McpError::Refused { code, message }
    }

    /// Who this client is, as each request's metadata, or `initialize`, says.
    pub(super) fn client_info() -> Value {
        json!({ "name": "lexe.bot", "version": env!("CARGO_PKG_VERSION") })
    }

    /// An HTTP token's character (RFC 9110 section 5.6.2).
    pub(super) fn is_tchar(c: char) -> bool {
        c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)
    }
}
