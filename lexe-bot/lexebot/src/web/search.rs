//! `web_search`: a search of the web by Tinfoil's search server, which runs
//! in an enclave of Tinfoil's and asks Exa from there
//! (<https://docs.tinfoil.sh/guides/web-search>). A search goes through a
//! `tinfoil-proxy` pinned to that enclave, which checks the enclave as the
//! models' proxy checks Tinfoil's router ([`crate::proxy`]). It carries the
//! home's own key, so its account pays for it as for its models. A cloud
//! home's host runs the proxy, at the URL its image names in
//! `LEXE_BOT_SEARCH_URL`; a machine home on Tinfoil runs one of its own,
//! beside its models'.
//!
//! The server speaks MCP's Streamable HTTP without sessions: a search is one
//! JSON-RPC `tools/call` of its `search` tool, answered in one event
//! (<https://docs.tinfoil.sh/guides/mcp-websearch>). Nothing here logs a
//! query, a result or the key.

use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

use async_trait::async_trait;
use lexe_bot_agent::tools::{Tool, ToolContext, ToolError, args, truncate};
use lexe_bot_core::log::{Gate, Mode};
use reqwest::{StatusCode, header};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::GUIDELINES;
use crate::{checker::Checker, proxy::Proxied, untrusted};

/// Searches the web through Tinfoil's search server, with the home's key.
pub struct WebSearch {
    server: Server,
    key: Key,
    /// How long a search may take, its wait for its proxy included.
    pub(super) timeout: Duration,
    client: reqwest::Client,
}

/// Where a home's searches go.
pub enum Server {
    /// The search server at this URL, a cloud home's host's proxy
    /// ([`Self::host`]), or none.
    Url(Option<String>),
    /// A machine home's own proxy, which may not be ready.
    Proxy(Proxied),
}

/// The home's provider key as of each search, which a refill may replace.
pub type Key = Arc<dyn Fn() -> String + Send + Sync>;

#[derive(Deserialize)]
struct Input {
    query: String,
    /// A number, which models may send as a float.
    count: Option<f64>,
}

/// A page a search found, as the server gives it.
#[derive(Deserialize)]
struct Found {
    title: String,
    url: String,
    /// Exa's highlights of the page, by the query.
    #[serde(default)]
    content: String,
    published_date: Option<String>,
}

impl WebSearch {
    /// About what a search costs the user, in credits.
    const CREDITS: u32 = 75;
    /// Three searches leave room for two follow-ups while keeping a
    /// single request's searches to about 225 credits.
    pub(crate) const MAX_SEARCHES: usize = 3;
    const DEFAULT_COUNT: u8 = 8;
    /// Within the server's 30.
    const MAX_COUNT: u8 = 20;
    /// The longest query, in characters, that the server asks for. The
    /// server doesn't check it.
    const MAX_QUERY_CHARS: usize = 400;
    /// Tinfoil's server answers within 3 seconds, its injection filter's
    /// included.
    const TIMEOUT: Duration = Duration::from_secs(30);
    /// How often a search tries its proxy again while nothing listens there.
    const RETRY: Duration = Duration::from_millis(250);
    /// The most of an answer read, in bytes, many times what the most
    /// results take.
    const MAX_ANSWER: usize = 1 << 20;

    /// Searches at `server` with the home's `key`.
    pub fn new(server: Server, key: Key) -> Self {
        // The server is on loopback, so never call it through a proxy
        // that `HTTP_PROXY` names. A redirect would resend the call, with
        // the query and, on the same host, the key, to wherever it points,
        // so none is followed.
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("A client of loopback builds");
        Self {
            server,
            key,
            timeout: Self::TIMEOUT,
            client,
        }
    }

    /// Searches for `input`, as the request's search `number`.
    async fn search(
        &self,
        input: Value,
        number: usize,
    ) -> Result<String, String> {
        let input = args::read::<Input>(self, &input)?;
        let query = input.query.trim();
        let max_chars = Self::MAX_QUERY_CHARS;
        if query.is_empty() || query.chars().count() > max_chars {
            return Err(format!("`query` is from 1 to {max_chars} characters"));
        }
        let max = Self::MAX_COUNT;
        let count = match input.count {
            None => Self::DEFAULT_COUNT,
            Some(count)
                if count.fract() == 0.0
                    && (1.0..=f64::from(max)).contains(&count) =>
                count as u8,
            Some(_) =>
                return Err(format!(
                    "`count` is a whole number from 1 to {max}"
                )),
        };

        let deadline = Instant::now() + self.timeout;
        let url = tokio::time::timeout_at(deadline, self.url())
            .await
            .unwrap_or_else(|_| Err(helpers::NOT_READY.to_owned()))?;
        let asked = self.ask(&url, query, count, deadline);
        let Ok(found) = tokio::time::timeout_at(deadline, asked).await else {
            let timeout = self.timeout;
            return Err(format!(
                "Tinfoil's search server didn't answer within {timeout:?}. \
                 Try again soon."
            ));
        };
        let results = found?.iter().map(helpers::framed).collect::<Vec<_>>();
        let limit = Self::MAX_SEARCHES;
        Ok(json!({
            "results": results,
            "searches": format!("Search {number} of {limit} for this request."),
        })
        .to_string())
    }

    /// The search server's URL, once its proxy is ready, or why it isn't.
    async fn url(&self) -> Result<String, String> {
        match &self.server {
            Server::Url(Some(url)) => Ok(url.clone()),
            Server::Url(None) => Err(helpers::NO_SERVER.to_owned()),
            Server::Proxy(proxied) => proxied.url().await.map_err(|why| {
                format!("Web search isn't available for now: {why}")
            }),
        }
    }

    /// Asks the server at `url` for `count` pages on `query`, trying again
    /// until `deadline` while nothing listens there.
    async fn ask(
        &self,
        url: &str,
        query: &str,
        count: u8,
        deadline: Instant,
    ) -> Result<Vec<Found>, String> {
        let arguments = json!({
            "query": query,
            "max_results": count,
            // A budget, which Exa often overshoots, so the cut is ours.
            "max_content_chars": truncate::MAX_LINE_CHARS,
        });
        let call = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "search", "arguments": arguments },
        });
        let request = || {
            self.client
                .post(url)
                .bearer_auth((self.key)())
                .header(header::ACCEPT, "application/json, text/event-stream")
                // Off: a search for a person or an address must work, and
                // the filter would mask them.
                .header("X-Tinfoil-Tool-PII-Check", "false")
                // On, at about two seconds a search: the results reach a
                // model that acts without asking.
                .header("X-Tinfoil-Tool-Injection-Check", "true")
                .json(&call)
        };

        // Nothing listens at a host's proxy for a few seconds after it
        // starts, so a search waits for it until the next try would be past
        // its deadline.
        let response = loop {
            match request().send().await {
                Ok(response) => break response,
                Err(e) if !e.is_connect() => {
                    let e = e.without_url();
                    return Err(format!("The search's connection failed: {e}"));
                }
                Err(_) if Instant::now() + Self::RETRY < deadline =>
                    tokio::time::sleep(Self::RETRY).await,
                Err(_) => return Err(helpers::NOT_LISTENING.to_owned()),
            }
        };
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let body = helpers::read(response, Self::MAX_ANSWER).await?;
        if !status.is_success() {
            return Err(helpers::refusal(status, &body));
        }
        helpers::found(&content_type, &body)
    }
}

#[async_trait]
impl Tool for WebSearch {
    fn name(&self) -> &str {
        "web_search"
    }

    fn description(&self) -> &str {
        static DESCRIPTION: LazyLock<String> = LazyLock::new(|| {
            let credits = WebSearch::CREDITS;
            let limit = WebSearch::MAX_SEARCHES;
            format!(
                "Search the web. Each result has a page's title, address and \
                 description, and may have its date. Each search costs the \
                 user about {credits} credits, often more than the rest of a \
                 request. You have up to {limit} searches per request. Go \
                 straight to a site the user named or the task clearly calls \
                 for, such as a cinema, shop or booking site. Use read_page \
                 or the browser and the site's own search. Search the web \
                 only for what no known site answers. Read the results \
                 before you search for the same thing again. If a search \
                 says this request has reached its limit, work from what \
                 you have read. In one plain sentence of your own, tell \
                 the user you kept this request to {limit} web searches \
                 and they can ask you to search more."
            )
        });
        &DESCRIPTION
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "What to search for, as typed into a \
                                    search engine.",
                },
                "count": {
                    "type": "integer",
                    "description": "How many results, from 1 to 20. 8 if \
                                    omitted.",
                },
            },
            "required": ["query"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Search the web")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let limit = Self::MAX_SEARCHES;
        if cx.ran_before() >= limit {
            return Err(ToolError::Failed(format!(
                "This request has reached its limit of {limit} web \
                 searches. A new message from the user allows more."
            )));
        }
        let number = cx.ran_before() + 1;
        self.search(input, number).await.map_err(ToolError::Failed)
    }
}

impl Server {
    /// A cloud home's: its host's proxy, at `url`, which its image names, if
    /// any. A search's query and key go to that URL unsealed, so it counts
    /// only if it is http to a loopback address, where the proxy listens.
    /// Any other is taken for none, and its fault logged.
    pub fn host(url: Option<String>) -> Self {
        let url = url.filter(|url| {
            Checker::origin(url)
                .inspect_err(|fault| {
                    tracing::warn!(
                        "LEXE_BOT_SEARCH_URL {fault}, so the home has no web \
                         search"
                    )
                })
                .is_ok()
        });
        Self::Url(url)
    }
}

mod helpers {
    use super::*;

    /// What a search says on a home whose image names no search server, or
    /// one that isn't its proxy's.
    pub(super) const NO_SERVER: &str =
        "Web search isn't available on this computer yet.";
    /// What a search says while its proxy is checking the enclave.
    pub(super) const NOT_READY: &str = "Web search isn't available for now: \
        its proxy is still checking Tinfoil's search enclave. Try again in a \
        minute.";
    /// What a search says when nothing listened at the proxy's address for
    /// all of its wait.
    pub(super) const NOT_LISTENING: &str = "Web search is unavailable for \
        now: its proxy isn't running, and waiting won't help during this \
        task. Don't search again. Find what you need another way, such as at \
        a site you know, or tell the user that web search is down.";
    /// What a search says of an answer it can't read.
    const UNREAD: &str = "Tinfoil's search server answered with something \
        other than a search's results.";
    /// The most of the server's own words a failure quotes, in characters.
    const MAX_WHY_CHARS: usize = 200;
    /// What a search says when the key is at its cap.
    const AT_CAP: &str = "Tinfoil refused the search: the home's key is at \
        its spending limit. While the account has credit, the limit rises \
        within a few minutes; without, the user can add credit in the \
        lexe.bot app.";

    /// The JSON-RPC answer, in the fields read.
    #[derive(Deserialize)]
    struct Answer {
        result: Option<CallResult>,
        error: Option<RpcError>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct CallResult {
        #[serde(default)]
        is_error: bool,
        #[serde(default)]
        content: Vec<Content>,
        /// The results, unless it failed.
        structured_content: Option<Value>,
    }

    #[derive(Deserialize)]
    struct Content {
        #[serde(default)]
        text: String,
    }

    #[derive(Deserialize)]
    struct RpcError {
        code: i64,
        #[serde(default)]
        message: String,
    }

    #[derive(Deserialize)]
    struct Pages {
        results: Vec<Found>,
    }

    /// `response`'s body, unless it is over `max` bytes.
    pub(super) async fn read(
        mut response: reqwest::Response,
        max: usize,
    ) -> Result<Vec<u8>, String> {
        let mut body = Vec::new();
        let broke = |e: reqwest::Error| {
            let e = e.without_url();
            format!("The search's answer broke off: {e}")
        };
        while let Some(chunk) = response.chunk().await.map_err(broke)? {
            if body.len() + chunk.len() > max {
                let kib = max >> 10;
                return Err(format!(
                    "Tinfoil's search server answered with over {kib} KiB, \
                     more than a search's results take"
                ));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    /// Why the server or its proxy refused a search with `status` and
    /// `body`, in words the model can pass on. Tinfoil refuses a model
    /// request whose key is at its cap with 429 `insufficient_quota`, as
    /// OpenAI does, and lexerouter's fake with 402.
    pub(super) fn refusal(status: StatusCode, body: &[u8]) -> String {
        let json = serde_json::from_slice::<Value>(body).unwrap_or_default();
        let quota = ["code", "type"]
            .iter()
            .any(|field| json["error"][field] == "insufficient_quota");
        match status.as_u16() {
            300..=399 => format!(
                "Tinfoil's search server redirected the search ({status}), \
                 and a search follows no redirect."
            ),
            401 | 403 =>
                "Tinfoil refused the home's key, so nothing was searched."
                    .to_owned(),
            402 => AT_CAP.to_owned(),
            429 if quota => AT_CAP.to_owned(),
            429 => "Too many web searches for now: wait a minute before \
                    searching again."
                .to_owned(),
            500.. => format!(
                "Tinfoil's search server failed ({status}). Try again soon."
            ),
            _ => format!(
                "Tinfoil's search server answered {status}, not a search's \
                 results."
            ),
        }
    }

    /// The pages in an answer's `body`, of `content_type`. The JSON-RPC
    /// answer is the body, or, in a stream, its first event's data. An error
    /// of the server's injection check may quote a page, so a failed search
    /// quotes the server's words cut short and framed as a stranger's.
    pub(super) fn found(
        content_type: &str,
        body: &[u8],
    ) -> Result<Vec<Found>, String> {
        let body = std::str::from_utf8(body).map_err(|_| UNREAD)?;
        let answer = match content_type.starts_with("text/event-stream") {
            true => event_data(body).ok_or(UNREAD)?,
            false => body.to_owned(),
        };
        let answer = serde_json::from_str::<Answer>(&answer);
        let result = match answer.map_err(|_| UNREAD)? {
            Answer {
                error: Some(RpcError { code, message }),
                ..
            } => {
                let said = untrusted::chars(&message, MAX_WHY_CHARS);
                return Err(format!(
                    "Tinfoil's search server refused the search ({code}). It \
                     said: {said}"
                ));
            }
            Answer {
                result: Some(result),
                ..
            } => result,
            Answer { result: None, .. } => return Err(UNREAD.to_owned()),
        };
        if result.is_error {
            let why = result.content.first().map_or("", |c| c.text.as_str());
            let said = untrusted::chars(why, MAX_WHY_CHARS);
            return Err(format!(
                "Web search failed. Tinfoil's search server said: {said}"
            ));
        }
        let pages = result.structured_content.map(serde_json::from_value);
        let Some(Ok(Pages { results })) = pages else {
            return Err(UNREAD.to_owned());
        };
        Ok(results)
    }

    /// The data of the first event in `stream` that has any, as Server-Sent
    /// Events frame it: its `data` lines, joined by newlines.
    pub(super) fn event_data(stream: &str) -> Option<String> {
        let mut data = Vec::new();
        for line in stream.lines() {
            if line.is_empty() && !data.is_empty() {
                break;
            }
            if let Some(value) = line.strip_prefix("data:") {
                data.push(value.strip_prefix(' ').unwrap_or(value));
            }
        }
        (!data.is_empty()).then(|| data.join("\n"))
    }

    /// A page found, framed, each string cut to a line's length.
    pub(super) fn framed(found: &Found) -> Value {
        let mut framed = json!({
            "title": untrusted::short(&found.title),
            "url": untrusted::short(&found.url),
        });
        if !found.content.is_empty() {
            framed["description"] = untrusted::short(&found.content);
        }
        let date = found.published_date.as_deref();
        if let Some(date) = date.filter(|date| !date.is_empty()) {
            framed["age"] = untrusted::short(date);
        }
        framed
    }
}
