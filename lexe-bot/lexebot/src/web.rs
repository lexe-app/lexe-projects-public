//! The agent's web tools: `web_search` asks the backend, which asks its
//! search provider and charges the search to the account's credit, and
//! `read_page` fetches a page with curl on the computer and reads it as
//! text. Both only read, so neither asks for approval, and both are declared
//! whether or not search is set up or paid for, so that the home's prompt
//! doesn't change with them. What the web says reaches the model only framed
//! ([`untrusted`]).

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::{ComputerError, Exec, ExecEvent, ExecStream, ExitStatus},
    tools::{Tool, ToolContext, ToolError, truncate},
};
use lexe_bot_core::{
    api::{BotErrorKind, SearchRequest, SearchResult},
    log::{Gate, Mode},
};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    backend::{Backend, BackendError},
    html, untrusted,
};

#[cfg(test)]
mod test;

/// The web tools of a home that reaches `backend`.
pub fn tools(backend: Arc<Backend>) -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(WebSearch(backend)), Arc::new(ReadPage)]
}

/// How the model uses the tools, which both give, so that the prompt holds
/// it once.
const GUIDELINES: &[&str] = &[untrusted::GUIDELINE];

/// Searches the web through the backend, for the account's credit.
struct WebSearch(Arc<Backend>);

/// Reads a web page, which curl fetches on the computer, as text.
pub(crate) struct ReadPage;

#[derive(Deserialize)]
struct SearchInput {
    query: String,
    /// A number, which models may send as a float.
    count: Option<f64>,
}

#[derive(Deserialize)]
struct ReadInput {
    url: String,
    /// A line number, which models may send as a float.
    from: Option<f64>,
}

impl WebSearch {
    async fn search(&self, input: Value) -> Result<String, String> {
        let input = helpers::input::<SearchInput>(input)?;
        let max = SearchRequest::MAX_COUNT;
        let count = match input.count {
            None => None,
            Some(count)
                if count.fract() == 0.0
                    && (1.0..=f64::from(max)).contains(&count) =>
                Some(count as u8),
            Some(_) =>
                return Err(format!(
                    "`count` is a whole number from 1 to {max}"
                )),
        };
        let request = SearchRequest {
            query: input.query,
            count,
        };
        let response = self
            .0
            .search(&request)
            .await
            .map_err(helpers::search_failed)?;
        let results = response.results.iter().map(helpers::result);
        Ok(json!({ "results": results.collect::<Vec<_>>() }).to_string())
    }
}

#[async_trait]
impl Tool for WebSearch {
    fn name(&self) -> &str {
        "web_search"
    }

    fn description(&self) -> &str {
        "Search the web. Each result has a page's title, address and \
         description, and may have more snippets of it and its age. Each \
         search costs the user credit, so search when the answer needs the \
         web, and read a result's page with read_page."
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
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.search(input).await.map_err(ToolError::Failed)
    }
}

impl ReadPage {
    /// The most of a page read, in bytes.
    const MAX_PAGE: usize = 4 << 20;
    /// The most of curl's standard error read, in bytes: its error, then
    /// the fetch's facts.
    const MAX_STDERR: usize = 32 << 10;
    /// How long a fetch may take, redirects included, in seconds.
    const MAX_SECS: u64 = 30;
    const MAX_REDIRECTS: u32 = 10;
    /// A desktop browser's, as some sites refuse a program's, or answer it
    /// with less.
    const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X \
                              10_15_7) AppleWebKit/537.36 (KHTML, like \
                              Gecko) Chrome/142.0.0.0 Safari/537.36";
    const ACCEPT: &str = "Accept: text/html,application/xhtml+xml,\
                          text/plain;q=0.9,*/*;q=0.8";
    /// What curl writes on its standard error once the fetch ends, after
    /// any error of its own: a line that starts the fetch's facts, then one
    /// line for each.
    const WRITE_OUT: &str = "%{stderr}\n@read_page\n%{http_code}\n\
                             %{num_redirects}\n%{content_type}\n\
                             %{url_effective}\n";
    /// What a page that shows no text says.
    const NO_TEXT: &str = "The page shows no text without JavaScript, which \
                           read_page doesn't run.";
    /// What a file that isn't a page says.
    const UNREAD: &str = "read_page reads only web pages and text. The shell \
                          can download this, with `curl -LO <url>`, for a \
                          program there to read.";

    async fn read(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input =
            helpers::input::<ReadInput>(input).map_err(ToolError::Failed)?;
        let url = Url::parse(&input.url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https"))
            .ok_or_else(|| {
                let why = "read_page reads only http and https addresses";
                ToolError::Failed(why.to_owned())
            })?;

        let computer = cx.computer().await?;
        let stream = match computer.exec(Self::curl(&url)).await {
            Ok(stream) => stream,
            Err(ComputerError::Unavailable) =>
                return Err(ComputerError::Unavailable.into()),
            Err(e) =>
                return Err(ToolError::Failed(format!(
                    "read_page fetches pages with curl, which couldn't run \
                     on this computer: {e}. If curl isn't installed, the \
                     user can install it."
                ))),
        };
        let fetched = Fetched::read(stream).await.map_err(ToolError::Failed)?;
        fetched.page(&url, input.from).map_err(ToolError::Failed)
    }

    /// The command that fetches `url`: curl, following at most
    /// [`Self::MAX_REDIRECTS`] redirects, each to an http or https address,
    /// and stopping at [`Self::MAX_PAGE`] bytes or [`Self::MAX_SECS`].
    /// `--disable`, first, skips the user's `.curlrc`.
    fn curl(url: &Url) -> Exec {
        let redirects = Self::MAX_REDIRECTS.to_string();
        let secs = Self::MAX_SECS.to_string();
        let page = Self::MAX_PAGE.to_string();
        let argv = [
            "curl",
            "--disable",
            "--silent",
            "--show-error",
            "--location",
            "--max-redirs",
            &redirects,
            "--proto",
            "=http,https",
            "--proto-redir",
            "=http,https",
            "--max-time",
            &secs,
            "--max-filesize",
            &page,
            "--compressed",
            "--user-agent",
            Self::USER_AGENT,
            "--header",
            Self::ACCEPT,
            "--write-out",
            Self::WRITE_OUT,
            "--url",
            url.as_str(),
        ];
        Exec {
            argv: argv.map(str::to_owned).into(),
            // Beyond curl's own limit, for a curl that hangs.
            timeout: Some(Duration::from_secs(Self::MAX_SECS + 10)),
            ..Exec::default()
        }
    }
}

#[async_trait]
impl Tool for ReadPage {
    fn name(&self) -> &str {
        "read_page"
    }

    fn description(&self) -> &str {
        "Read a web page as text, by its http or https address: its address \
         after any redirects, its title, and its text, each link followed by \
         its address. Output is truncated to 2000 lines or 50KB (whichever \
         is hit first); continue with from. A PDF, an image or another file \
         isn't read: the tool says what it is."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "format": "uri",
                    "description": "The page's http or https address.",
                },
                "from": {
                    "type": "integer",
                    "description": "The line of the page's text to start \
                                    reading from (1-indexed).",
                },
            },
            "required": ["url"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Read a web page as text")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn runs_programs(&self) -> bool {
        true
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.read(input, cx).await
    }
}

/// What curl fetched of a page.
struct Fetched {
    /// The page, up to [`ReadPage::MAX_PAGE`] bytes of it.
    body: Vec<u8>,
    /// Whether the page was longer.
    too_long: bool,
    status: ExitStatus,
    /// curl's error, if any.
    error: String,
    /// What curl wrote of the fetch, if it got that far.
    facts: Option<Facts>,
}

/// What curl wrote of a fetch ([`ReadPage::WRITE_OUT`]).
struct Facts {
    /// The status of the last answer, 0 without one.
    code: u16,
    redirects: u32,
    /// The last answer's `Content-Type`, empty without one.
    content_type: String,
    /// The address of the last answer.
    url: String,
}

/// What a page holds, as its `Content-Type` or its bytes say.
#[derive(Debug, Eq, PartialEq)]
enum Kind {
    Html,
    Text,
    /// A PDF, an image or another file.
    Other,
}

impl Fetched {
    /// Reads `stream` to its end. Past [`ReadPage::MAX_PAGE`] bytes, which a
    /// curl too old to stop at `--max-filesize` without a length may send,
    /// the page is dropped. Past [`ReadPage::MAX_STDERR`] bytes of standard
    /// error, the facts at its end are lost, so the fetch fails.
    async fn read(mut stream: ExecStream) -> Result<Self, String> {
        let (mut body, mut stderr) = (Vec::new(), Vec::new());
        let (mut too_long, mut stderr_too_long) = (false, false);
        let status = loop {
            match stream.next().await {
                Some(ExecEvent::Stdout(data)) => {
                    too_long |= body.len() + data.len() > ReadPage::MAX_PAGE;
                    if !too_long {
                        body.extend(data);
                    }
                }
                Some(ExecEvent::Stderr(data)) => {
                    stderr_too_long |=
                        stderr.len() + data.len() > ReadPage::MAX_STDERR;
                    if !stderr_too_long {
                        stderr.extend(data);
                    }
                }
                Some(ExecEvent::Exit(status)) => break status,
                None => break ExitStatus::Killed,
            }
        };
        if stderr_too_long {
            let kib = ReadPage::MAX_STDERR >> 10;
            return Err(format!(
                "curl wrote over {kib} KiB about the fetch, more than \
                 read_page reads"
            ));
        }

        let stderr = String::from_utf8_lossy(&stderr);
        let (error, facts) = match stderr.rsplit_once("\n@read_page\n") {
            Some((error, facts)) => (error, Facts::parse(facts)),
            None => (stderr.as_ref(), None),
        };
        Ok(Self {
            body,
            too_long,
            status,
            error: error.trim().to_owned(),
            facts,
        })
    }

    /// The page at `url` as the model reads it, from its line `from` on, or
    /// why it can't be read.
    fn page(self, url: &Url, from: Option<f64>) -> Result<String, String> {
        // curl's exit codes for a file over `--max-filesize`, and for its
        // timeout.
        const TOO_LONG: ExitStatus = ExitStatus::Code(63);
        const TIMED_OUT: ExitStatus = ExitStatus::Code(28);
        let max_secs = ReadPage::MAX_SECS;
        match self.status {
            ExitStatus::Code(0) | TOO_LONG => (),
            TIMED_OUT | ExitStatus::Killed =>
                return Err(format!(
                    "The page took longer than {max_secs} seconds to fetch"
                )),
            ExitStatus::Code(code) => {
                let error = match self.error.as_str() {
                    "" => format!("curl exited {code}"),
                    error => error.to_owned(),
                };
                return Err(format!("Couldn't fetch the page: {error}"));
            }
        }
        let facts = self.facts.ok_or("curl didn't say what it fetched")?;
        if facts.code >= 400 {
            let status = StatusCode::from_u16(facts.code).ok();
            let reason = status.and_then(|status| status.canonical_reason());
            let code = facts.code;
            let reason = reason.map_or(String::new(), |r| format!(" {r}"));
            return Err(format!("The site answered {code}{reason}"));
        }

        let mut read = json!({ "url": untrusted::short(&facts.url) });
        if facts.redirects > 0 {
            read["redirects"] = json!(facts.redirects);
        }
        let kind = Kind::of(&facts.content_type, &self.body);
        if kind == Kind::Other {
            let kind = match facts.content_type.as_str() {
                "" => "unknown",
                content_type => content_type,
            };
            read["type"] = untrusted::short(kind);
            read["unread"] = json!(ReadPage::UNREAD);
            return Ok(read.to_string());
        }
        if self.too_long || self.status == TOO_LONG {
            let max_mib = ReadPage::MAX_PAGE >> 20;
            return Err(format!(
                "The page is larger than {max_mib} MiB, more than read_page \
                 reads. The shell can download it, with `curl -LO <url>`."
            ));
        }

        let text = String::from_utf8_lossy(&self.body);
        let page = match kind {
            Kind::Html => {
                let base =
                    Url::parse(&facts.url).unwrap_or_else(|_| url.clone());
                html::page(&text, &base)
            }
            _ => html::Page {
                title: None,
                text: text.into_owned(),
            },
        };
        if let Some(title) = &page.title {
            read["title"] = untrusted::short(title);
        }
        if page.text.trim().is_empty() {
            read["empty"] = json!(ReadPage::NO_TEXT);
            return Ok(read.to_string());
        }
        helpers::add_lines(&mut read, &page.text, from)?;
        Ok(read.to_string())
    }
}

impl Facts {
    /// The facts' lines, in [`ReadPage::WRITE_OUT`]'s order.
    fn parse(lines: &str) -> Option<Self> {
        let mut lines = lines.lines();
        let code = lines.next()?.parse().ok()?;
        let redirects = lines.next()?.parse().ok()?;
        let content_type = lines.next()?.trim().to_owned();
        let url = lines.next()?.to_owned();
        Some(Self {
            code,
            redirects,
            content_type,
            url,
        })
    }
}

impl Kind {
    /// How many of a page's first bytes are checked for a NUL, which a text
    /// doesn't hold.
    const SNIFF: usize = 8000;

    /// What a page whose `Content-Type` is `content_type` holds, its
    /// `body` telling where it doesn't say.
    fn of(content_type: &str, body: &[u8]) -> Self {
        let mime = content_type.split(';').next().unwrap_or_default();
        let mime = mime.trim().to_ascii_lowercase();
        match mime.as_str() {
            "text/html" | "application/xhtml+xml" => Self::Html,
            "" => Self::sniffed(body),
            "application/json" | "application/xml" => Self::Text,
            mime if mime.starts_with("text/")
                || mime.ends_with("+json")
                || mime.ends_with("+xml") =>
                Self::Text,
            _ => Self::Other,
        }
    }

    /// What `body` holds, as its first bytes say.
    fn sniffed(body: &[u8]) -> Self {
        let start = &body[..body.len().min(Self::SNIFF)];
        if start.contains(&0) {
            return Self::Other;
        }
        let start = start.trim_ascii_start();
        let starts = |tag: &[u8]| {
            let prefix = start.get(..tag.len());
            prefix.is_some_and(|prefix| prefix.eq_ignore_ascii_case(tag))
        };
        match starts(b"<!doctype html") || starts(b"<html") {
            true => Self::Html,
            false => Self::Text,
        }
    }
}

mod helpers {
    use super::*;

    /// A call's input, as `T`.
    pub(super) fn input<T: DeserializeOwned>(
        input: Value,
    ) -> Result<T, String> {
        serde_json::from_value(input)
            .map_err(|e| format!("Invalid arguments: {e}"))
    }

    /// Why a search failed, in words the model can pass on.
    pub(super) fn search_failed(error: BackendError) -> String {
        match (error.kind(), error) {
            (Some(BotErrorKind::NoCredit), _) =>
                "The account has no credit left to pay for web searches. \
                 The user can add credit in the lexe.bot app."
                    .to_owned(),
            (Some(BotErrorKind::RateLimited), _) =>
                "Too many web searches this minute: wait a minute before \
                 searching again."
                    .to_owned(),
            // Whether search is set up, the query's bounds, and the
            // provider's trouble, as the backend says them.
            (
                Some(BotErrorKind::Rejection | BotErrorKind::Connect),
                BackendError::Api { msg, .. },
            ) => msg,
            (_, error) => format!("Web search failed: {error}"),
        }
    }

    /// A search's `result`, framed.
    pub(super) fn result(result: &SearchResult) -> Value {
        let mut framed = json!({
            "title": untrusted::short(&result.title),
            "url": untrusted::short(&result.url),
        });
        if !result.description.is_empty() {
            framed["description"] = untrusted::short(&result.description);
        }
        if !result.snippets.is_empty() {
            framed["snippets"] = result
                .snippets
                .iter()
                .map(|s| untrusted::short(s))
                .collect();
        }
        if let Some(age) = &result.age {
            framed["age"] = untrusted::short(age);
        }
        framed
    }

    /// Adds to `read` the lines of `text` from line `from` on, framed, as
    /// many as fit, which they are, and where to read on from.
    pub(super) fn add_lines(
        read: &mut Value,
        text: &str,
        from: Option<f64>,
    ) -> Result<(), String> {
        let text = text.trim_end();
        let total = text.split('\n').count();
        // Models send numbers as floats; a line number is whole.
        let start = from
            .filter(|from| *from > 0.0)
            .map_or(0, |from| (from - 1.0) as usize);
        if start >= total {
            return Err(format!("The page's text has {total} lines"));
        }
        // What follows the first `start` lines.
        let rest = text.splitn(start + 1, '\n').last().unwrap_or_default();

        let kept =
            truncate::head(rest, truncate::MAX_LINES, truncate::MAX_BYTES);
        let (content, shown) = match kept.first_line_exceeds_limit {
            false => (kept.content, kept.output_lines),
            // One long line: its start, which ends between characters.
            true => {
                let mut end = truncate::MAX_BYTES;
                while !rest.is_char_boundary(end) {
                    end -= 1;
                }
                (rest[..end].to_owned(), 1)
            }
        };
        let (first, last) = (start + 1, start + shown);
        read["text"] = json!({ "untrusted": content });
        read["lines"] = json!(format!("{first}-{last} of {total}"));
        if last < total {
            let next = last + 1;
            read["more"] = json!(format!("Use from={next} to read on."));
        }
        Ok(())
    }
}
