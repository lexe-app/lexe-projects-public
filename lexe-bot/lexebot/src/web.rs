//! The agent's web tools: `web_search` asks Tinfoil's search server
//! ([`search`]), and `read_page` fetches a page with curl on the computer
//! and reads it as text. Both only read, so neither asks for approval. A
//! home whose models aren't Tinfoil's has no search, so its prompt doesn't
//! promise one. What the web says reaches the model only framed
//! ([`untrusted`]). A shell command can fetch pages too, so `shell` comes
//! here, held to the limits of `read_page` ([`shell`]).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use jiff::Timestamp;
use lexe_bot_agent::{
    computer::{ComputerError, Exec, ExecEvent, ExecStream, ExitStatus},
    tools::{Tool, ToolContext, ToolError, truncate},
};
use lexe_bot_core::log::{Gate, Mode};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::time::Instant;

use self::shell::GuardedShell;
use crate::{html, untrusted};

pub mod search;
mod shell;
#[cfg(test)]
mod test;

/// The web tools, `web_search` among them if given `search`, and `shell` as
/// [`shell::GuardedShell`] guards it. `browser` says whether the home has
/// the browser's tools, which `read_page` points to.
pub fn tools(
    search: Option<search::WebSearch>,
    browser: bool,
    shell: Arc<dyn Tool>,
) -> Vec<Arc<dyn Tool>> {
    let read_page = ReadPage::new(browser);
    let shell = GuardedShell::new(shell, read_page.refusals.clone());
    let search = search.map(|search| Arc::new(search) as Arc<dyn Tool>);
    let read_page = Arc::new(read_page) as Arc<dyn Tool>;
    let shell = Arc::new(shell) as Arc<dyn Tool>;
    search.into_iter().chain([read_page, shell]).collect()
}

/// How the model uses the tools, which both give, so that the prompt holds
/// it once.
const GUIDELINES: &[&str] = &[untrusted::GUIDELINE];

/// The most bytes of a page's lines that one call of `read_page` or
/// `browser_read` answers. Every response sends the model its whole context
/// again, so a few reads should take little of it.
pub(crate) const MAX_READ_BYTES: usize = 24 << 10;

/// Reads a web page, which curl fetches on the computer, as text.
#[derive(Default)]
pub(crate) struct ReadPage {
    /// Whether the home has `browser_open`, which runs the JavaScript that
    /// `read_page` doesn't.
    browser: bool,
    refusals: Arc<Refusals>,
}

/// The hosts that answered `read_page` 429 Too Many Requests in the last
/// [`Self::LEAVE_FOR`], each with when it did, by [`Self::site`]. `shell`
/// leaves them too.
#[derive(Default)]
pub(crate) struct Refusals(Mutex<HashMap<String, Refusal>>);

/// When a host answered `read_page` 429 Too Many Requests.
struct Refusal {
    at: Timestamp,
    /// When `read_page` reads it again.
    until: Instant,
}

/// The services that fetch a page for whoever names its address. Sent an
/// address, one learns it, and its fetch gets past a site that refused the
/// computer's own, so neither `read_page` nor `shell` sends it one.
struct Proxies;

#[derive(Deserialize)]
struct ReadInput {
    url: String,
    /// A line number, which models may send as a float.
    from: Option<f64>,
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
    /// What a page that shows no text says, on a home without the browser
    /// and on one with it.
    const NO_TEXT: &str = "The page shows no text without JavaScript, which \
                           read_page doesn't run.";
    const NO_TEXT_BROWSER: &str = "The page shows no text without \
                                   JavaScript, which read_page doesn't run \
                                   but browser_open does.";
    /// What a file that isn't a page says.
    const UNREAD: &str = "read_page reads only web pages and text. The shell \
                          can download this, with `curl -LO <url>`, for a \
                          program there to read.";

    /// A tool for a home that has the browser's tools if `browser`.
    pub(crate) fn new(browser: bool) -> Self {
        Self {
            browser,
            ..Self::default()
        }
    }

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
        let host = url.host_str().unwrap_or_default();
        let proxied =
            Proxies::refused(host).map(|why| format!("Not read: {why}"));
        if let Some(why) = proxied.or_else(|| self.refused(host)) {
            return Err(ToolError::Failed(why));
        }

        let computer = cx.computer().await?;
        let curl = Curl {
            accept: Self::ACCEPT,
            max_bytes: Self::MAX_PAGE,
            max_secs: Self::MAX_SECS,
        };
        let stream = match computer.exec(curl.exec(&url)).await {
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
        let fetched = Fetched::read(stream, Self::MAX_PAGE)
            .await
            .map_err(ToolError::Failed)?;
        // A host that answers 429 Too Many Requests is left for a while, as
        // is the host asked for, if a redirect led from it.
        if let Err(Unanswered::Refused(429)) = fetched.answered() {
            let answered = fetched.facts.as_ref().map(|facts| &facts.url);
            let answered = answered.and_then(|url| Url::parse(url).ok());
            let answered = answered.as_ref().and_then(Url::host_str);
            let hosts = [Some(host), answered].into_iter().flatten();
            self.refusals.refuse(hosts);
        }
        let no_text = match self.browser {
            true => Self::NO_TEXT_BROWSER,
            false => Self::NO_TEXT,
        };
        fetched
            .page(&url, input.from, no_text)
            .map_err(ToolError::Failed)
    }

    /// Why `host` isn't read, if it answered 429 Too Many Requests in the
    /// last [`Refusals::LEAVE_FOR`].
    fn refused(&self, host: &str) -> Option<String> {
        let at = self.refusals.at(host)?;
        let minutes = Refusals::LEAVE_FOR.as_secs() / 60;
        Some(format!(
            "Not read: {host} answered Too Many Requests at {at}, so \
             read_page leaves it for {minutes} minutes. Use another site."
        ))
    }
}

impl Refusals {
    /// How long a host that answered 429 Too Many Requests is left, as a
    /// read of it again soon would get the same.
    const LEAVE_FOR: Duration = Duration::from_secs(10 * 60);

    /// When `host` answered 429 Too Many Requests, as the model is told it,
    /// if it did in the last [`Self::LEAVE_FOR`]. The hosts that answered
    /// before that are forgotten.
    fn at(&self, host: &str) -> Option<String> {
        let mut refusals = self.0.lock().unwrap();
        let now = Instant::now();
        refusals.retain(|_, refusal| refusal.until > now);
        let at = refusals.get(Self::site(host))?.at;
        Some(at.strftime("%H:%M:%S UTC").to_string())
    }

    /// Leaves `hosts`, which answered 429 Too Many Requests just now, for
    /// [`Self::LEAVE_FOR`].
    fn refuse<'a>(&self, hosts: impl Iterator<Item = &'a str>) {
        let mut refusals = self.0.lock().unwrap();
        let at = Timestamp::now();
        let until = Instant::now() + Self::LEAVE_FOR;
        for host in hosts {
            refusals.insert(Self::site(host).to_owned(), Refusal { at, until });
        }
    }

    /// `host` without one leading `www.`, so that a site's host with it and
    /// without it are left together.
    fn site(host: &str) -> &str {
        host.strip_prefix("www.").unwrap_or(host)
    }
}

impl Proxies {
    /// Their hosts, each with the hosts under it. Each serves only to fetch
    /// pages for others, so a command names one for nothing else.
    const HOSTS: &[&str] = &[
        // A reader, which answers a page as text
        "r.jina.ai",
        // Scraping services, which fetch a page past a site's blocks
        "api.crawlbase.com",
        "api.firecrawl.dev",
        "api.scrape.do",
        "api.scraperapi.com",
        "api.scrapfly.io",
        "api.zenrows.com",
        "app.scrapingbee.com",
        // Open CORS proxies
        "api.allorigins.win",
        "cors-anywhere.herokuapp.com",
        "corsproxy.io",
        "thingproxy.freeboard.io",
        // A site that serves a page past its paywall
        "12ft.io",
        // Google Translate's proxy, which serves a page from a host of its
        // own
        "translate.goog",
    ];

    /// Why a fetch isn't made, if `text` names a host of [`Self::HOSTS`]
    /// or one under it, with or without a scheme before it.
    fn refused(text: &str) -> Option<String> {
        let in_host = |c: char| c.is_ascii_alphanumeric() || ".-".contains(c);
        let proxy = text
            .split(|c| !in_host(c))
            .map(|word| word.trim_end_matches('.'))
            .find_map(|word| {
                Self::HOSTS.iter().find(|proxy| Self::under(word, proxy))
            })?;
        Some(format!(
            "{proxy} fetches pages for whoever asks, so it would learn the \
             page's address and get past a site that refuses this computer. \
             Read pages at their own address, and where a site refuses you, \
             use another site."
        ))
    }

    /// Whether `host` is `proxy` or a host under it, in any case.
    fn under(host: &str, proxy: &str) -> bool {
        let Some(start) = host.len().checked_sub(proxy.len()) else {
            return false;
        };
        let (above, end) = host.split_at(start);
        end.eq_ignore_ascii_case(proxy)
            && (above.is_empty() || above.ends_with('.'))
    }
}

/// How curl fetches an address on the computer, for `read_page` and for a
/// picture alike.
pub(crate) struct Curl {
    /// The `Accept` header, whole.
    pub accept: &'static str,
    /// The most bytes of the answer read.
    pub max_bytes: usize,
    /// How long the fetch may take, redirects included, in seconds.
    pub max_secs: u64,
}

impl Curl {
    /// The command that fetches `url`: curl, following at most
    /// [`ReadPage::MAX_REDIRECTS`] redirects, each to an http or https
    /// address, and stopping at `max_bytes` or `max_secs`. `--disable`,
    /// first, skips the user's `.curlrc`.
    pub(crate) fn exec(&self, url: &Url) -> Exec {
        let redirects = ReadPage::MAX_REDIRECTS.to_string();
        let secs = self.max_secs.to_string();
        let max_bytes = self.max_bytes.to_string();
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
            &max_bytes,
            "--compressed",
            "--user-agent",
            ReadPage::USER_AGENT,
            "--header",
            self.accept,
            "--write-out",
            ReadPage::WRITE_OUT,
            "--url",
            url.as_str(),
        ];
        Exec {
            argv: argv.map(str::to_owned).into(),
            // Beyond curl's own limit, for a curl that hangs.
            timeout: Some(Duration::from_secs(self.max_secs + 10)),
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
         after any redirects, its title, the address of the picture it \
         declares its own if it declares one, and its text, each link \
         followed by its address. Output is truncated to 2000 lines or 24KB \
         (whichever is hit first); continue with from. A PDF, an image or \
         another file isn't read: the tool says what it is."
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

    fn needs_computer(&self) -> bool {
        true
    }

    fn runs_programs(&self) -> bool {
        true
    }

    fn pages_read(&self, _: &Value) -> usize {
        1
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.read(input, cx).await
    }
}

/// What curl fetched.
pub(crate) struct Fetched {
    /// The answer, up to the most read of it.
    pub body: Vec<u8>,
    /// Whether the answer was longer.
    pub too_long: bool,
    status: ExitStatus,
    /// curl's error, if any.
    error: String,
    /// What curl wrote of the fetch, if it got that far.
    facts: Option<Facts>,
}

/// Why a fetch has no answer to read.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Unanswered {
    /// Over its time.
    TimedOut,
    /// curl failed, as its error says, or with its exit code.
    Failed(String),
    /// curl didn't say what it fetched.
    NoFacts,
    /// The site answered with this status, of 400 or more.
    Refused(u16),
}

/// What curl wrote of a fetch ([`ReadPage::WRITE_OUT`]).
pub(crate) struct Facts {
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
    /// curl's exit code for a file over `--max-filesize`.
    const TOO_LONG: ExitStatus = ExitStatus::Code(63);

    /// Reads `stream` to its end. Past `max` bytes, which a curl too old to
    /// stop at `--max-filesize` without a length may send, the answer is
    /// dropped. Past [`ReadPage::MAX_STDERR`] bytes of standard error, the
    /// facts at its end are lost, so the fetch fails.
    pub(crate) async fn read(
        mut stream: ExecStream,
        max: usize,
    ) -> Result<Self, String> {
        let (mut body, mut stderr) = (Vec::new(), Vec::new());
        let (mut too_long, mut stderr_too_long) = (false, false);
        let status = loop {
            match stream.next().await {
                Some(ExecEvent::Stdout(data)) => {
                    too_long |= body.len() + data.len() > max;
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
                None => return Err(ExecStream::NO_EXIT.to_owned()),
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

    /// What curl wrote of the fetch, if it ended with an answer under 400,
    /// whole or cut at the most read; else why not.
    pub(crate) fn answered(&self) -> Result<&Facts, Unanswered> {
        // curl's exit code for its timeout.
        const TIMED_OUT: ExitStatus = ExitStatus::Code(28);
        match self.status {
            ExitStatus::Code(0) | Self::TOO_LONG => (),
            TIMED_OUT | ExitStatus::Killed => return Err(Unanswered::TimedOut),
            ExitStatus::Code(code) => {
                let error = match self.error.as_str() {
                    "" => format!("curl exited {code}"),
                    error => error.to_owned(),
                };
                return Err(Unanswered::Failed(error));
            }
        }
        let facts = self.facts.as_ref().ok_or(Unanswered::NoFacts)?;
        match facts.code {
            400.. => Err(Unanswered::Refused(facts.code)),
            _ => Ok(facts),
        }
    }

    /// Whether the answer was longer than the most read.
    pub(crate) fn cut(&self) -> bool {
        self.too_long || self.status == Self::TOO_LONG
    }

    /// The page at `url` as the model reads it, from its line `from` on, or
    /// why it can't be read: `no_text` if it shows none.
    fn page(
        self,
        url: &Url,
        from: Option<f64>,
        no_text: &str,
    ) -> Result<String, String> {
        let max_secs = ReadPage::MAX_SECS;
        let facts =
            self.answered().map_err(|why| match why {
                Unanswered::TimedOut => format!(
                    "The page took longer than {max_secs} seconds to fetch"
                ),
                Unanswered::Failed(error) =>
                    format!("Couldn't fetch the page: {error}"),
                Unanswered::NoFacts =>
                    "curl didn't say what it fetched".to_owned(),
                Unanswered::Refused(code) => Unanswered::refused(code),
            })?;

        let mut read = json!({ "url": untrusted::short(&facts.url) });
        let base = Url::parse(&facts.url).unwrap_or_else(|_| url.clone());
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
        if self.cut() {
            let max_mib = ReadPage::MAX_PAGE >> 20;
            return Err(format!(
                "The page is larger than {max_mib} MiB, more than read_page \
                 reads. The shell can download it, with `curl -LO <url>`."
            ));
        }

        let text = String::from_utf8_lossy(&self.body);
        let page = match kind {
            Kind::Html => html::page(&text, &base),
            _ => html::Page {
                title: None,
                picture: None,
                text: text.into_owned(),
            },
        };
        if let Some(title) = &page.title {
            read["title"] = untrusted::short(title);
        }
        if let Some(picture) = &page.picture {
            read["picture"] = json!({ "untrusted": picture });
        }
        if page.text.trim().is_empty() {
            read["empty"] = json!(no_text);
            return Ok(read.to_string());
        }
        helpers::add_lines(&mut read, &page.text, from)?;
        Ok(read.to_string())
    }
}

impl Unanswered {
    /// What a site's answer of status `code` says.
    pub(crate) fn refused(code: u16) -> String {
        let status = StatusCode::from_u16(code).ok();
        let reason = status.and_then(|status| status.canonical_reason());
        let reason = reason.map_or(String::new(), |r| format!(" {r}"));
        format!("The site answered {code}{reason}")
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

        let kept = truncate::head(rest, truncate::MAX_LINES, MAX_READ_BYTES);
        let (content, shown) = match kept.first_line_exceeds_limit {
            false => (kept.content, kept.output_lines),
            // One long line: its start, which ends between characters.
            true => {
                let mut end = MAX_READ_BYTES;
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
