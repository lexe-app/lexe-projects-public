//! The browser service, which each desktop's container runs on port 5903 as
//! its agent user (`tenant.nix`): it drives the container's browser, through
//! one [`Driver`] for its life, and answers one request per connection, as
//! [`browser`] says. It logs only each step's kind and how it ended, never a
//! session's name or what a step carries or answers.

use std::{mem, sync::Arc, time::Duration};

use anyhow::Context;
use lexe_cloud_browser::{
    driver::{
        self, Config, Downloads, Driver, DriverError, Loaded, Outcome, Session,
        act::{Act, Key, Typed},
    },
    machine::Machine,
    page,
};
use lexe_tokio::task::LxTask;
use serde::{Deserialize, Serialize};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};
use url::Url;

use crate::{
    browser::{
        self, Acted, Dialog, Download, ErrorKind, Evaluated, Happened, InUse,
        Line, MAX_CHANGED_BYTES, MAX_READ_BYTES, MAX_REPLY, MAX_REQUEST,
        MAX_WAIT, Named, PROTOCOL_VERSION, Page, Pong, Read, ReadStep, Reply,
        Request, STEP_TIMEOUT, Saved, Screenshot, Shown, Step, StepError, Tab,
        Tabs, View, Words,
    },
    computer::ThisComputer,
};

#[cfg(test)]
mod test;

/// How many connections the service serves at once, each holding at most
/// [`MAX_REQUEST`] bytes of its request. One past them waits, unread in the
/// listener's backlog, until one of them ends: a refusal would fail the
/// owner's own steps in a burst as surely as a flood's.
const MAX_CONNECTIONS: usize = 16;
/// How long a connection may take to send its request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a connection may take to take its reply, of up to
/// [`MAX_REPLY`] bytes.
const REPLY_TIMEOUT: Duration = Duration::from_secs(60);

/// The browser's directory: its profile, `browser`, its log, `browser.log`,
/// and which tab each session uses, `tabs.json`. Apart from the profiles of
/// the Brave a person starts from the desktop (`.config/BraveSoftware`) and
/// of lexe.bot's agent's (`.local/share/lexe-bot`).
const DIR: &str = ".local/share/lexe-cloud-browser";
/// The most tabs the browser keeps.
const MAX_TABS: usize = 6;
/// How long the browser stays open unused by any step. A person signing in
/// to a site in its window, at the desktop, takes no step, so this is long:
/// the desktop sleeps sooner unless someone is there.
const IDLE: Duration = Duration::from_secs(60 * 60);
/// The most bytes of a page's trees a read takes, as lexe.bot's agent's:
/// Wikipedia's "Bitcoin" comes to 5.6 MB.
const MAX_READ: usize = 64 << 20;
/// How often a wait reads the page again.
const WAIT_EVERY: Duration = Duration::from_millis(500);
/// The longest text a wait looks for: longer than any line, which the
/// driver cuts at 500 characters.
const MAX_WAIT_TEXT: usize = 1 << 10;
/// The most dialogs a wait's answer names, as one call's: the rest are
/// counted.
const MAX_DIALOGS: usize = 5;
/// What a step about the session's tab says when it has none.
const NO_TAB: &str = "The session has no tab: open a page, or switch to a \
                      tab, first";
/// What a step would say as it waits for a person's hand on its tab, which
/// only lexe.bot's view gives: the service has none.
const WAITING: &str = "Waiting for the browser's tab to be let go";
/// The CLI's words for its commands, which the driver's messages name.
const WORDS: driver::Words = driver::Words {
    choose: "`select`",
    close: "`tab close`",
    key: "`press`",
    open: "`open`",
    read: "`snapshot`",
    read_large: "`curl` may fetch it from its address, to read as HTML.",
    read_pdf: "`curl -LO <url>` may fetch it, for a PDF reader to read.",
    session: "session",
    switch: "`tab switch`",
    tabs: "`tab list`",
};

/// The browser a service drives, and the container it runs in.
pub struct Service {
    driver: Driver,
    computer: Arc<dyn Machine>,
}

/// A service's bounds on each connection.
#[derive(Copy, Clone)]
struct Limits {
    connections: usize,
    request: Duration,
    step: Duration,
    reply: Duration,
}

/// A request's version, read before the rest, so that one of another version
/// is answered with an error that says so.
#[derive(Deserialize)]
struct Version {
    v: u32,
}

impl Service {
    /// The service of this container's browser: `command`, on the `PATH`,
    /// shown on the X display `display`.
    pub fn new(command: String, display: String) -> anyhow::Result<Self> {
        let computer = Arc::new(ThisComputer::from_env()?);
        Ok(Self::on(computer, command, display))
    }

    /// The service of the browser on `computer`: `command`, shown on
    /// `display`.
    pub fn on(
        computer: Arc<dyn Machine>,
        command: String,
        display: String,
    ) -> Self {
        let config = Config {
            command,
            display,
            dir: DIR.to_owned(),
            tabs_file: format!("{DIR}/tabs.json"),
            max_tabs: MAX_TABS,
            idle: IDLE,
            max_read: MAX_READ,
            waiting: WAITING.to_owned(),
        };
        Self {
            driver: Driver::with_words(config, WORDS),
            computer,
        }
    }

    /// Takes the step a request's `json` asks for, within `timeout`: its
    /// kind, and the reply.
    async fn step(
        &self,
        json: &[u8],
        timeout: Duration,
    ) -> (&'static str, Reply) {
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
        let session = match Session::new(request.session.as_bytes()) {
            Ok(session) => session,
            Err(e) => return (kind, Reply::Error(e.into())),
        };

        let taken = self.take(session, request.step);
        let reply = match tokio::time::timeout(timeout, taken).await {
            Ok(Ok(answer)) => Reply::Ok(answer),
            Ok(Err(e)) => Reply::Error(e),
            Err(_) => {
                let msg = format!("The step took longer than {timeout:?}");
                Reply::Error(StepError::new(ErrorKind::Failed, msg))
            }
        };
        (kind, reply)
    }

    /// Takes `step` in `session`'s tab: its answer.
    async fn take(
        &self,
        session: Session,
        step: Step,
    ) -> Result<serde_json::Value, StepError> {
        let (driver, computer) = (&self.driver, &*self.computer);
        let session = Some(session);
        let say = &mut |_: &str| ();
        let answer = match step {
            Step::Ping => json(Pong {
                version: env!("CARGO_PKG_VERSION").to_owned(),
            }),
            Step::Open { url } => {
                let url = web_url(&url)?;
                let outcome = driver.open(computer, session, &url, say).await;
                json(acted(outcome?))
            }
            Step::Back => self.act(session, Act::Back).await?,
            Step::Forward => self.act(session, Act::Forward).await?,
            Step::Reload => self.act(session, Act::Reload).await?,
            Step::Read(step) => {
                let read = driver.read(computer, session, say).await;
                let (loaded, happened) = read?;
                json(read_lines(&loaded, happened, &step, MAX_READ_BYTES)?)
            }
            Step::Click { reference } =>
                self.act(session, Act::Click { reference }).await?,
            Step::Hover { reference } =>
                self.act(session, Act::Hover { reference }).await?,
            Step::Drag { from, to } =>
                self.act(session, Act::Drag { from, to }).await?,
            Step::Check { reference, checked } => {
                let act = Act::Check { reference, checked };
                self.act(session, act).await?
            }
            Step::Fill {
                reference,
                text,
                enter,
            } => {
                let text = Typed::Text(text);
                let act = Act::Type {
                    reference,
                    text,
                    enter,
                };
                self.act(session, act).await?
            }
            Step::Press { key } => {
                let key = key_named(&key)?;
                self.act(session, Act::Press(key)).await?
            }
            Step::Select { reference, option } => {
                let act = Act::Choose { reference, option };
                self.act(session, act).await?
            }
            Step::Scroll { reference, dx, dy } => {
                let act = Act::Scroll { reference, dx, dy };
                self.act(session, act).await?
            }
            Step::Tabs => {
                let listed = driver.tabs(computer, session, say).await;
                json(tabs(listed?))
            }
            Step::Switch { number } => {
                let switched = driver.switch(computer, session, number, say);
                let (loaded, happened) = switched.await?;
                json(showing(&loaded, happened))
            }
            Step::Close { number } => {
                let listed = driver.close(computer, session, number, say).await;
                json(tabs(listed?))
            }
            Step::NewTab { url } => {
                let url = url.as_deref().map(web_url).transpose()?;
                let opened =
                    driver.open_tab(computer, session, url.as_ref(), say);
                json(acted(opened.await?))
            }
            Step::Page => json(self.page(session).await?),
            Step::WaitForText { text, timeout_ms } => {
                let timeout = wait_timeout(timeout_ms)?;
                json(self.wait_for_text(session, text, timeout).await?)
            }
            Step::WaitForLoad { timeout_ms } => {
                let timeout = wait_timeout(timeout_ms)?;
                let what = "The page didn't load";
                let settled = driver.settle(computer, session, timeout, say);
                let settled = async { Ok(settled.await?) };
                let settled = wait_within(timeout, what, settled).await?;
                let (loaded, happened) = settled;
                if loaded.loading {
                    return Err(timed_out(what, timeout));
                }
                json(showing(&loaded, happened))
            }
            Step::WaitForSelector {
                selector,
                timeout_ms,
            } => {
                let timeout = wait_timeout(timeout_ms)?;
                let waited =
                    self.wait_for_selector(session, &selector, timeout);
                json(waited.await?)
            }
            Step::Screenshot { full } => {
                let shot = driver.screenshot(computer, session, full, say);
                json(Screenshot { png: shot.await? })
            }
            Step::Eval { script } => {
                let value = driver.eval(computer, session, script, say).await?;
                json(Evaluated { value })
            }
            Step::Unknown => {
                let msg = "This service doesn't know the step";
                return Err(StepError::new(ErrorKind::UnknownStep, msg));
            }
        };
        Ok(answer)
    }

    /// Reads the page in `session`'s tab, every [`WAIT_EVERY`], until a
    /// line holds `text`, for `timeout` at most, a read under way included:
    /// those lines, as a find answers them, and the dialogs the page opened
    /// meanwhile. A wait that times out answers none of those dialogs.
    async fn wait_for_text(
        &self,
        session: Option<Session>,
        text: String,
        timeout: Duration,
    ) -> Result<Read, StepError> {
        if text.len() > MAX_WAIT_TEXT {
            let msg = format!("A wait looks for {MAX_WAIT_TEXT} bytes at most");
            return Err(failed(msg));
        }
        let step = ReadStep {
            find: Some(text),
            ..ReadStep::default()
        };
        let say = &mut |_: &str| ();
        let mut seen = Happened::default();
        let waiting = async move {
            loop {
                let computer = &*self.computer;
                let (loaded, happened) =
                    self.driver.read(computer, session, say).await?;
                let mut found =
                    read_lines(&loaded, happened, &step, MAX_READ_BYTES)?;
                add(&mut seen, mem::take(&mut found.happened));
                if !found.lines.is_empty() {
                    found.happened = seen;
                    return Ok(found);
                }
                tokio::time::sleep(WAIT_EVERY).await;
            }
        };
        wait_within(timeout, "No line held the text", waiting).await
    }

    /// `session`'s tab, as [`Step::Tabs`] lists it.
    async fn page(&self, session: Option<Session>) -> Result<Tab, StepError> {
        let say = &mut |_: &str| ();
        let listed = self.driver.tabs(&*self.computer, session, say).await?;
        let mut tabs = tabs(listed).tabs.into_iter();
        let here = tabs.find(|tab| tab.in_use == Some(InUse::Here));
        here.ok_or_else(|| failed(NO_TAB))
    }

    /// Asks whether `selector` matches in the page in `session`'s tab,
    /// every [`WAIT_EVERY`], until it does, for `timeout` at most, a
    /// question under way included: the tab, as [`Step::Page`] answers it.
    async fn wait_for_selector(
        &self,
        session: Option<Session>,
        selector: &str,
        timeout: Duration,
    ) -> Result<Tab, StepError> {
        let say = &mut |_: &str| ();
        let waiting = async move {
            loop {
                let computer = &*self.computer;
                let selects =
                    self.driver.selects(computer, session, selector, say);
                if selects.await? {
                    return self.page(session).await;
                }
                tokio::time::sleep(WAIT_EVERY).await;
            }
        };
        wait_within(timeout, "Nothing matched the selector", waiting).await
    }

    /// Does `act` in `session`'s tab: an [`Acted`].
    async fn act(
        &self,
        session: Option<Session>,
        act: Act,
    ) -> Result<serde_json::Value, StepError> {
        let computer = &*self.computer;
        let say = &mut |_: &str| ();
        let outcome = self.driver.act(computer, session, act, say).await;
        Ok(json(acted(outcome?)))
    }
}

impl Limits {
    const SERVICE: Self = Self {
        connections: MAX_CONNECTIONS,
        request: REQUEST_TIMEOUT,
        step: STEP_TIMEOUT,
        reply: REPLY_TIMEOUT,
    };
}

/// Serves requests on `listener` until accepting fails.
pub async fn serve(
    listener: TcpListener,
    service: Service,
) -> anyhow::Result<()> {
    serve_with(listener, Arc::new(service), Limits::SERVICE).await
}

/// [`serve`], within `limits`.
async fn serve_with(
    listener: TcpListener,
    service: Arc<Service>,
    limits: Limits,
) -> anyhow::Result<()> {
    let slots = Arc::new(Semaphore::new(limits.connections));
    loop {
        let slot = slots.clone().acquire_owned().await.expect("Never closed");
        let (stream, _) = listener
            .accept()
            .await
            .context("Failed to accept a connection")?;
        let service = service.clone();
        let answer = async move {
            answer(stream, &service, limits).await;
            drop(slot);
        };
        LxTask::spawn_unlogged("browser request", answer).detach();
    }
}

/// Answers the one request on `stream`, then closes it.
async fn answer(mut stream: TcpStream, service: &Service, limits: Limits) {
    let read = browser::recv_frame(&mut stream, MAX_REQUEST);
    let (kind, reply) = match tokio::time::timeout(limits.request, read).await {
        Ok(Ok(Some(json))) => service.step(&json, limits.step).await,
        // It closed before sending a request.
        Ok(Ok(None)) => return,
        Ok(Err(e)) => ("-", bad_request(e.to_string())),
        Err(_) => ("-", bad_request("No request in time")),
    };
    let (outcome, frame) = frame(&reply, MAX_REPLY);
    eprintln!("{kind}: {outcome}");

    let sent = browser::send_frame(&mut stream, &frame);
    let _ = tokio::time::timeout(limits.reply, sent).await;
}

/// `reply` as a frame's JSON, and how it ended, as logged: refused whole as
/// [`ErrorKind::TooLarge`] if longer than `max` bytes.
fn frame(reply: &Reply, max: usize) -> (&'static str, Vec<u8>) {
    let json = serde_json::to_vec(reply).expect("A reply serializes");
    if json.len() <= max {
        let outcome = match reply {
            Reply::Ok(_) => "ok",
            Reply::Error(e) => e.kind.name(),
        };
        return (outcome, json);
    }
    let len = json.len();
    let msg = format!("The answer, of {len} bytes, is over a reply's {max}");
    let error = Reply::Error(StepError::new(ErrorKind::TooLarge, msg));
    let json = serde_json::to_vec(&error).expect("An error serializes");
    (ErrorKind::TooLarge.name(), json)
}

fn bad_request(msg: impl Into<String>) -> Reply {
    Reply::Error(StepError::new(ErrorKind::BadRequest, msg))
}

fn failed(msg: impl Into<String>) -> StepError {
    StepError::new(ErrorKind::Failed, msg)
}

/// An answer, as JSON.
fn json(answer: impl Serialize) -> serde_json::Value {
    serde_json::to_value(answer).expect("Answers serialize")
}

/// `url`, if it is a web page's address, as the driver opens only those.
fn web_url(url: &str) -> Result<Url, StepError> {
    Url::parse(url)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or_else(|| failed("A step opens only http and https addresses"))
}

/// A wait's `timeout_ms`, if it is within [`MAX_WAIT`].
fn wait_timeout(timeout_ms: u32) -> Result<Duration, StepError> {
    let timeout = Duration::from_millis(timeout_ms.into());
    if timeout > MAX_WAIT {
        let max = MAX_WAIT.as_secs();
        return Err(failed(format!("A wait waits {max} s at most")));
    }
    Ok(timeout)
}

/// What `waiting` gives, unless `timeout` ends it first: then
/// [`timed_out`]. A driver call it cuts short leaves the driver ready for
/// the next, as a step cut at its bound does.
async fn wait_within<T>(
    timeout: Duration,
    what: &str,
    waiting: impl Future<Output = Result<T, StepError>>,
) -> Result<T, StepError> {
    let waited = tokio::time::timeout(timeout, waiting).await;
    waited.unwrap_or_else(|_| Err(timed_out(what, timeout)))
}

/// A wait that ended at its `timeout`, saying "`what` within `timeout`".
fn timed_out(what: &str, timeout: Duration) -> StepError {
    let msg = format!("{what} within {timeout:?}");
    StepError::new(ErrorKind::TimedOut, msg)
}

/// Adds to `seen` what happened after it, `then`: its dialogs after
/// `seen`'s, the first [`MAX_DIALOGS`] in all named and the rest counted.
fn add(seen: &mut Happened, then: Happened) {
    let Happened {
        dialogs,
        more_dialogs,
        downloads,
        refused_downloads,
    } = then;
    let room = MAX_DIALOGS.saturating_sub(seen.dialogs.len());
    seen.more_dialogs += more_dialogs + dialogs.len().saturating_sub(room);
    seen.dialogs.extend(dialogs.into_iter().take(room));
    seen.downloads.extend(downloads);
    seen.refused_downloads += refused_downloads;
}

/// The key `name` names, of those the driver presses.
fn key_named(name: &str) -> Result<Key, StepError> {
    Key::named(name).ok_or_else(|| {
        let keys = Key::ALL.map(|key| key.name).join(", ");
        failed(format!("The keys pressed are {keys}"))
    })
}

/// The driver's failure, as a step's.
impl From<DriverError> for StepError {
    fn from(error: DriverError) -> Self {
        match error {
            DriverError::Computer(e) =>
                StepError::new(ErrorKind::Computer, e.to_string()),
            DriverError::Failed(why) => failed(why),
            DriverError::Refused { why, named, words } => {
                let named = match named {
                    driver::Named::Over => Named::Over,
                    driver::Named::Options => Named::Options,
                    driver::Named::Thing => Named::Thing,
                };
                StepError {
                    kind: ErrorKind::Refused,
                    msg: why,
                    words: Some(Words { named, text: words }),
                }
            }
        }
    }
}

/// The lines of `loaded` that `step` asks for, as many as fit in
/// `max_bytes`, and what the page did since the last step.
fn read_lines(
    loaded: &Loaded,
    happened: driver::Happened,
    step: &ReadStep,
    max_bytes: usize,
) -> Result<Read, StepError> {
    let view = match step.view {
        View::Full => page::View::Full,
        View::Actions => page::View::Actions,
    };
    let lines = loaded.text.view(view);
    let total = lines.len();
    let from = step.from.unwrap_or(1);
    if from == 0 || (from > total && total > 0) {
        return Err(failed(format!("The page has lines 1 to {total}")));
    }

    let numbered = match (&step.find, &step.within) {
        (Some(_), Some(_)) =>
            return Err(failed("A read takes find or within, not both")),
        (Some(find), None) => loaded.text.find(view, find),
        (None, Some(reference)) => within(lines, reference)?,
        (None, None) =>
            lines.into_iter().zip(1..).map(|(l, n)| (n, l)).collect(),
    };
    let numbered = numbered.into_iter().filter(|(number, _)| *number >= from);
    let numbered = numbered.collect::<Vec<_>>();
    let shown = fitting(&numbered, max_bytes);
    let next = numbered.get(shown).map(|(number, _)| *number);
    Ok(Read {
        page: page(loaded),
        lines: numbered.into_iter().take(shown).map(line).collect(),
        total,
        next,
        happened: happened_of(happened),
    })
}

/// The line of the thing that `reference`, as `e3`, names among `lines`,
/// and the lines indented under it, by number. Its line is the first that
/// ends with its reference, as a thing's own line does, or else the first
/// that holds it, as a run of text holds a link.
fn within(
    lines: Vec<String>,
    reference: &str,
) -> Result<Vec<(usize, String)>, StepError> {
    let tag = format!("[{reference}]");
    let at = lines
        .iter()
        .position(|line| line.ends_with(&tag))
        .or_else(|| lines.iter().position(|line| line.contains(&tag)))
        .ok_or_else(|| {
            failed(format!(
                "The page has no {reference}: its references change as it \
                 does, so read it again"
            ))
        })?;
    let depth = |line: &str| line.len() - line.trim_start_matches(' ').len();
    let top = depth(&lines[at]);
    let mut numbered = lines.into_iter().zip(1..).skip(at);
    let first = numbered.next().map(|(line, number)| (number, line));
    let under = numbered.take_while(|(line, _)| depth(line) > top);
    let under = under.map(|(line, number)| (number, line));
    Ok(first.into_iter().chain(under).collect())
}

/// How many of the first of `lines` fit in `max_bytes`: at least one, as no
/// line of a page is long.
fn fitting(lines: &[(usize, String)], max_bytes: usize) -> usize {
    let mut bytes = 0;
    let over = lines.iter().position(|(_, text)| {
        bytes += text.len() + 1;
        bytes > max_bytes
    });
    over.map_or(lines.len(), |over| over.max(1))
}

fn line((number, text): (usize, String)) -> Line {
    Line { number, text }
}

fn page(loaded: &Loaded) -> Page {
    Page {
        url: loaded.url.clone(),
        title: loaded.title.clone(),
        loading: loaded.loading,
    }
}

/// The answer of a step that shows `loaded`, as of an act that went there.
fn showing(loaded: &Loaded, happened: driver::Happened) -> Acted {
    Acted {
        did: None,
        shown: Shown::Page {
            page: page(loaded),
            new_tab: None,
        },
        happened: happened_of(happened),
    }
}

/// An act's `outcome`, as an [`Acted`]: of its changed lines, as many as fit
/// in [`MAX_CHANGED_BYTES`].
fn acted(outcome: Outcome) -> Acted {
    let shown = match outcome.shown {
        driver::Shown::Page { loaded, new_tab } => Shown::Page {
            page: page(&loaded),
            new_tab,
        },
        driver::Shown::Changed { changed, fewer } => {
            let shown = fitting(&changed, MAX_CHANGED_BYTES);
            let more = changed.len() - shown;
            let lines = changed.into_iter().take(shown).map(line).collect();
            Shown::Changed { lines, more, fewer }
        }
        driver::Shown::Nothing => Shown::Nothing,
    };
    Acted {
        did: outcome.did,
        shown,
        happened: happened_of(outcome.happened),
    }
}

fn happened_of(happened: driver::Happened) -> Happened {
    let driver::Happened { dialogs, downloads } = happened;
    let dialog = |dialog: driver::Dialog| Dialog {
        kind: dialog.kind,
        message: dialog.message,
        accepted: dialog.accepted,
    };
    let download = |download: driver::Download| {
        let saved = match download.saved {
            driver::Saved::Coming => Saved::Coming {
                minutes: Downloads::LONGEST.as_secs() / 60,
            },
            driver::Saved::Done { bytes } => Saved::Done { bytes },
            driver::Saved::Canceled => Saved::Canceled,
            driver::Saved::TooLarge => Saved::TooLarge {
                bytes: Downloads::MAX_BYTES,
            },
        };
        Download {
            name: download.name,
            path: download.path,
            saved,
        }
    };
    Happened {
        dialogs: dialogs.kept.into_iter().map(dialog).collect(),
        more_dialogs: dialogs.more,
        downloads: downloads.kept.into_iter().map(download).collect(),
        refused_downloads: downloads.refused,
    }
}

fn tabs(listed: Vec<driver::Listed>) -> Tabs {
    let tab = |tab: driver::Listed| Tab {
        number: tab.number,
        title: tab.title,
        url: tab.url,
        in_use: tab.in_use.map(|in_use| match in_use {
            driver::InUse::Here => InUse::Here,
            driver::InUse::Elsewhere => InUse::Elsewhere,
        }),
    };
    Tabs {
        tabs: listed.into_iter().map(tab).collect(),
    }
}
