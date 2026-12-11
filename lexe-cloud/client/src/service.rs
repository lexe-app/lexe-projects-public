//! The browser service, which each desktop's container runs on port 5903 as
//! its agent user (`tenant.nix`): it drives the container's browser, through
//! one [`Driver`] for its life, and answers one request per connection, as
//! [`browser`] says; a port-forward's connection then carries the forward
//! ([`port_forward`]). It logs only each step's kind and how it ended, never
//! a session's name or what a step carries or answers.

use std::{
    collections::VecDeque, io, mem, path::Path, sync::Arc, time::Duration,
};

use anyhow::Context;
use base64::{Engine, engine::general_purpose::STANDARD};
use lexe_cloud_browser::{
    driver::{
        self, Config, Downloads, Driver, DriverError, Loaded, Outcome, Session,
        act::{Act, Key, Typed},
    },
    machine::{Exec, Machine, MachineError},
    page,
};
use lexe_tokio::task::LxTask;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::TcpListener,
    sync::{Mutex, OwnedSemaphorePermit, Semaphore, SemaphorePermit},
};
use url::Url;

use crate::{
    browser::{
        self, Acted, Chunk, Dialog, Download, ErrorKind, Evaluated, Happened,
        InUse, Line, MAX_CHANGED_BYTES, MAX_CHUNK, MAX_READ_BYTES, MAX_REPLY,
        MAX_REQUEST, MAX_UPLOAD, MAX_WAIT, Named, PROTOCOL_VERSION, Page, Pong,
        Read, ReadStep, Reply, Request, STEP_TIMEOUT, Saved, Screenshot, Shown,
        Step, StepError, Tab, Tabs, View, Words,
    },
    machine::ThisMachine,
    port_forward::{self, Listeners},
};

#[cfg(test)]
mod test;

/// How many connections the service serves at once, each holding at most
/// [`MAX_REQUEST`] bytes of its request. One past them waits, unread in the
/// listener's backlog, until one of them ends: a refusal would fail the
/// owner's own steps in a burst as surely as a flood's.
const MAX_CONNECTIONS: usize = 16;
/// How many port-forwards the service carries at once, whoever asked: each
/// keeps its connection, so 12 of [`MAX_CONNECTIONS`] stay for steps.
const MAX_FORWARDS: usize = 4;
/// The most bytes of frames the service holds at once, across its
/// connections, as shares of a KiB: a request's, from when its length is
/// read until its step ends, and a reply's, from before it is framed until
/// it is sent. A connection waits for a share holding none, so no wait
/// holds up another; a frame longer than the whole takes the whole.
///
/// So the service holds at most: 96 MiB of frames; as much again of what
/// it parsed from requests, which a step holds no longer than its
/// request's share (an upload's file, decoded, is ¾ of its base64); and
/// 64 MiB of the browser's answer to the driver's one call at a time
/// ([`MAX_READ`]): 256 MiB. Its 16 connections held up to 272 MiB of
/// frames alone with 1 MiB requests, and would hold 640 MiB with the
/// 24 MiB that an upload's takes. A step's answer, before it is framed, is
/// outside the budget, as it was before it.
const MAX_HELD: usize = 96 << 20;
const _: () = assert!(MAX_REQUEST <= MAX_HELD && MAX_REPLY <= MAX_HELD);
/// How long a connection may take to send its request's length, then the
/// rest of a request of up to [`MAX_QUICK_REQUEST`] bytes once the service
/// has room for it.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest request read within [`REQUEST_TIMEOUT`]: an upload's is
/// longer, and gets [`UPLOAD_TIMEOUT`].
const MAX_QUICK_REQUEST: usize = 1 << 20;
/// How long a connection may take to send the rest of a request of up to
/// [`MAX_REQUEST`] bytes: the 21.3 MiB of a 16 MiB file's base64 in 2
/// minutes is 1.5 Mbit/s.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a connection may take to take its reply, of up to
/// [`MAX_REPLY`] bytes.
const REPLY_TIMEOUT: Duration = Duration::from_secs(60);

/// The browser's directory: its profile, `browser`, its log, `browser.log`,
/// which tab each session uses, `tabs.json`, and the files of uploads,
/// [`UPLOADS`]. Apart from the profiles of the Brave a person starts from
/// the desktop (`.config/BraveSoftware`) and of lexe.bot's agent's
/// (`.local/share/lexe-bot`).
const DIR: &str = ".local/share/lexe-cloud-browser";
/// The files of uploads, each in a folder of its own, numbered.
const UPLOADS: &str = ".local/share/lexe-cloud-browser/uploads";
/// The browser's Downloads folder, in the home, as the driver makes it.
const DOWNLOADS: &str = "Downloads";
/// The most tabs the browser keeps.
const MAX_TABS: usize = 6;
/// The most uploads' files kept: one for each tab.
const MAX_UPLOADS: usize = MAX_TABS;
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
    hung: "If the page hangs, close its tab (`tab list`, then `tab close`), \
           then `open` the page again.",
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
    machine: Arc<dyn Machine>,
    uploads: Mutex<Uploads>,
    /// The port-forwards running, [`MAX_FORWARDS`] at most.
    forwards: Semaphore,
}

/// What a request comes to: a reply, or a port-forward listening on its
/// ports, which answers `ok` and then takes the connection over.
enum Answer<'a> {
    Reply(Reply),
    Forward(Forward<'a>),
}

/// A port-forward started, holding its place among [`MAX_FORWARDS`].
struct Forward<'a> {
    listeners: Listeners,
    _running: SemaphorePermit<'a>,
}

impl From<Reply> for Answer<'_> {
    fn from(reply: Reply) -> Self {
        Self::Reply(reply)
    }
}

/// The files of uploads kept, under [`UPLOADS`], each until its session's
/// next upload, the close of the tab it went into, or the service's start.
#[derive(Default)]
struct Uploads {
    /// The number of the last one's folder.
    last: u64,
    /// The kept, oldest first, [`MAX_UPLOADS`] at most.
    kept: VecDeque<Upload>,
}

/// A kept upload's file: its folder's number, its session, and the number
/// of the tab it went into, once it went in.
struct Upload {
    folder: u64,
    session: Option<Session>,
    tab: Option<u32>,
}

/// A service's bounds on each connection, and on the bytes of frames it
/// holds across them.
#[derive(Copy, Clone)]
struct Limits {
    connections: usize,
    held: usize,
    request: Duration,
    upload: Duration,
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
        let machine = Arc::new(ThisMachine::from_env()?);
        Ok(Self::on(machine, command, display))
    }

    /// The service of the browser on `machine`: `command`, shown on
    /// `display`.
    pub fn on(
        machine: Arc<dyn Machine>,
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
            machine,
            uploads: Mutex::default(),
            forwards: Semaphore::new(MAX_FORWARDS),
        }
    }

    /// Takes the step a request's `json` asks for, within `timeout`, or
    /// starts the port-forward it asks for: its kind, and what it came to.
    /// `json` goes once parsed.
    async fn step(
        &self,
        json: Vec<u8>,
        timeout: Duration,
    ) -> (&'static str, Answer<'_>) {
        let version = match browser::parse::<Version>(&json) {
            Ok(Version { v }) => v,
            Err(e) => return ("-", bad_request(e.to_string()).into()),
        };
        if version != PROTOCOL_VERSION {
            let msg = format!(
                "This service speaks version {PROTOCOL_VERSION} of the \
                 protocol, not {version}"
            );
            let error = StepError::new(ErrorKind::UnknownVersion, msg);
            return ("-", Reply::Error(error).into());
        }
        let request = match browser::parse::<Request>(&json) {
            Ok(request) => request,
            Err(e) => return ("-", bad_request(e.to_string()).into()),
        };
        drop(json);
        let kind = request.step.kind();
        if let Err(e) = browser::check_session(&request.session) {
            return (kind, Reply::Error(e).into());
        }
        let session = match Session::new(request.session.as_bytes()) {
            Ok(session) => session,
            Err(e) => return (kind, Reply::Error(e.into()).into()),
        };

        let step = match request.step {
            Step::PortForward { ports } => {
                let answer = match self.port_forward(&ports).await {
                    Ok(forward) => Answer::Forward(forward),
                    Err(e) => Reply::Error(e).into(),
                };
                return (kind, answer);
            }
            step => step,
        };
        let taken = self.take(session, step);
        let reply = match tokio::time::timeout(timeout, taken).await {
            Ok(Ok(answer)) => Reply::Ok(answer),
            Ok(Err(e)) => Reply::Error(e),
            Err(_) => {
                let msg = format!("The step took longer than {timeout:?}");
                Reply::Error(StepError::new(ErrorKind::Failed, msg))
            }
        };
        (kind, reply.into())
    }

    /// Starts a forward of `ports`, unless [`MAX_FORWARDS`] run already, or
    /// it can't listen on every port.
    async fn port_forward(
        &self,
        ports: &[u16],
    ) -> Result<Forward<'_>, StepError> {
        browser::check_ports(ports)?;
        let running = self.forwards.try_acquire().map_err(|_| {
            let msg = format!(
                "{MAX_FORWARDS} port-forwards run in the desktop already: \
                 end one first"
            );
            StepError::new(ErrorKind::Refused, msg)
        })?;
        let listeners = Listeners::bind(ports).await?;
        Ok(Forward {
            listeners,
            _running: running,
        })
    }

    /// Takes `step` in `session`'s tab: its answer.
    async fn take(
        &self,
        session: Session,
        step: Step,
    ) -> Result<serde_json::Value, StepError> {
        let (driver, machine) = (&self.driver, &*self.machine);
        let session = Some(session);
        let say = &mut |_: &str| ();
        let answer = match step {
            Step::Ping => json(Pong {
                version: env!("CARGO_PKG_VERSION").to_owned(),
            }),
            Step::Open { url } => {
                let url = web_url(&url)?;
                let outcome = driver.open(machine, session, &url, say).await;
                json(acted(outcome?))
            }
            Step::Back => self.act(session, Act::Back).await?,
            Step::Forward => self.act(session, Act::Forward).await?,
            Step::Reload => self.act(session, Act::Reload).await?,
            Step::Read(step) => {
                let read = driver.read(machine, session, say).await;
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
                let listed = driver.tabs(machine, session, say).await;
                json(tabs(listed?))
            }
            Step::Switch { number } => {
                let switched = driver.switch(machine, session, number, say);
                let (loaded, happened) = switched.await?;
                json(showing(&loaded, happened))
            }
            Step::Close { number } => {
                let listed = driver.close(machine, session, number, say).await;
                // The tab went, though its close fails if the browser went
                // with it.
                let last = matches!(
                    &listed,
                    Err(DriverError::Failed(why)) if why == Driver::LAST_TAB
                );
                if listed.is_ok() || last {
                    self.forget_uploads(|upload| upload.tab == Some(number))
                        .await;
                }
                json(tabs(listed?))
            }
            Step::NewTab { url } => {
                let url = url.as_deref().map(web_url).transpose()?;
                let opened =
                    driver.open_tab(machine, session, url.as_ref(), say);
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
                let settled = driver.settle(machine, session, timeout, say);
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
                let shot = driver.screenshot(machine, session, full, say);
                json(Screenshot { png: shot.await? })
            }
            Step::Eval { script } => {
                let value = driver.eval(machine, session, script, say).await?;
                json(Evaluated { value })
            }
            Step::Upload {
                reference,
                name,
                data,
            } => self.upload(session, reference, &name, data).await?,
            Step::Download { name, from } => self.download(&name, from).await?,
            Step::PortForward { .. } => {
                let msg = "A port-forward is a connection's own, in no session";
                return Err(malformed(msg));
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
                let machine = &*self.machine;
                let (loaded, happened) =
                    self.driver.read(machine, session, say).await?;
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
        let listed = self.driver.tabs(&*self.machine, session, say).await?;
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
                let machine = &*self.machine;
                let selects =
                    self.driver.selects(machine, session, selector, say);
                if selects.await? {
                    return self.page(session).await;
                }
                tokio::time::sleep(WAIT_EVERY).await;
            }
        };
        wait_within(timeout, "Nothing matched the selector", waiting).await
    }

    /// Puts the file `data`, as base64, named `name`, into what `reference`
    /// names in `session`'s tab: an [`Acted`]. The file is kept in a folder
    /// of its own under [`UPLOADS`], for the page to read when it sends it,
    /// in place of the session's last, and of the oldest past
    /// [`MAX_UPLOADS`].
    async fn upload(
        &self,
        session: Option<Session>,
        reference: String,
        name: &str,
        data: String,
    ) -> Result<serde_json::Value, StepError> {
        browser::check_file_name(name)?;
        let file = STANDARD.decode(data);
        let file = file.map_err(|_| malformed("The file isn't base64"))?;
        if file.len() > MAX_UPLOAD {
            let msg = format!("A file is {MAX_UPLOAD} bytes at most");
            return Err(malformed(msg));
        }

        // One upload at a time, so that the kept stay within the bound.
        // Kept before it is written, so that a step cut short leaves it to
        // go with the session's next.
        let mut uploads = self.uploads.lock().await;
        uploads.last += 1;
        let folder = uploads.last;
        uploads.kept.push_back(Upload {
            folder,
            session,
            tab: None,
        });
        let past = uploads.kept.len().saturating_sub(MAX_UPLOADS);
        let oldest = uploads.kept.drain(..past).map(|upload| upload.folder);
        let oldest = oldest.collect::<Vec<_>>();
        self.remove_uploads(oldest).await;

        let path = format!("{UPLOADS}/{folder}/{name}");
        let written = self.machine.write(Path::new(&path), &file).await;
        drop(file);
        let acted = match written {
            Ok(()) => self.act(session, Act::Upload { reference, path }).await,
            Err(e) => Err(machine_failed(e)),
        };
        let tab = match acted {
            Ok(_) => self.page(session).await.ok(),
            Err(_) => None,
        };

        // A file the page didn't take goes at once, and the session's last
        // stays; one it took replaces the last.
        let Some(tab) = tab else {
            self.remove_uploads(uploads.forget(|kept| kept.folder == folder))
                .await;
            return acted;
        };
        let last =
            |kept: &Upload| kept.session == session && kept.folder < folder;
        let last = uploads.forget(last);
        let this = uploads.kept.back_mut().expect("Kept above");
        this.tab = Some(tab.number);
        self.remove_uploads(last).await;
        acted
    }

    /// The bytes of `name` in [`DOWNLOADS`] from `from`, [`MAX_CHUNK`] at
    /// most: a [`Chunk`].
    async fn download(
        &self,
        name: &str,
        from: u64,
    ) -> Result<serde_json::Value, StepError> {
        browser::check_file_name(name)?;
        let path = format!("{DOWNLOADS}/{name}");
        let range = from..from.saturating_add(MAX_CHUNK as u64);
        let read = self.machine.read(Path::new(&path), Some(range)).await;
        let read = read.map_err(|e| match e {
            MachineError::NotFound(_) =>
                failed(format!("No file {name} in the Downloads folder")),
            e => machine_failed(e),
        })?;
        let end = from.saturating_add(read.data.len() as u64);
        Ok(json(Chunk {
            data: STANDARD.encode(&read.data),
            size: read.size,
            next: (end < read.size).then_some(end),
        }))
    }

    /// Removes the kept uploads' files that `which` picks.
    async fn forget_uploads(&self, which: impl Fn(&Upload) -> bool) {
        let mut uploads = self.uploads.lock().await;
        self.remove_uploads(uploads.forget(which)).await;
    }

    /// Removes the folders numbered `folders` under [`UPLOADS`]. One that
    /// stays, as a removal failed, goes at the service's next start.
    async fn remove_uploads(&self, folders: impl IntoIterator<Item = u64>) {
        let paths = folders.into_iter().map(|n| format!("{UPLOADS}/{n}"));
        let paths = paths.collect::<Vec<_>>();
        if !paths.is_empty() {
            self.remove(paths).await;
        }
    }

    /// Removes `paths`, with what is in them.
    async fn remove(&self, paths: Vec<String>) {
        let rm = ["rm", "-rf", "--"].map(str::to_owned);
        let exec = Exec {
            argv: rm.into_iter().chain(paths).collect(),
            ..Exec::default()
        };
        let _ = self.machine.exec(exec).await;
    }

    /// Does `act` in `session`'s tab: an [`Acted`].
    async fn act(
        &self,
        session: Option<Session>,
        act: Act,
    ) -> Result<serde_json::Value, StepError> {
        let machine = &*self.machine;
        let say = &mut |_: &str| ();
        let outcome = self.driver.act(machine, session, act, say).await;
        Ok(json(acted(outcome?)))
    }
}

impl Uploads {
    /// Forgets the kept that `which` picks: their folders' numbers.
    fn forget(&mut self, which: impl Fn(&Upload) -> bool) -> Vec<u64> {
        let kept = mem::take(&mut self.kept).into_iter();
        let (gone, kept) = kept.partition::<Vec<_>, _>(which);
        self.kept = kept.into();
        gone.into_iter().map(|upload| upload.folder).collect()
    }
}

impl Limits {
    const SERVICE: Self = Self {
        connections: MAX_CONNECTIONS,
        held: MAX_HELD,
        request: REQUEST_TIMEOUT,
        upload: UPLOAD_TIMEOUT,
        step: STEP_TIMEOUT,
        reply: REPLY_TIMEOUT,
    };
}

/// Serves requests on `listener` until accepting fails, once the files of
/// the uploads of the service's last run are gone.
pub async fn serve(
    listener: TcpListener,
    service: Service,
) -> anyhow::Result<()> {
    service.remove(vec![UPLOADS.to_owned()]).await;
    serve_with(listener, Arc::new(service), Limits::SERVICE).await
}

/// [`serve`], within `limits`.
async fn serve_with(
    listener: TcpListener,
    service: Arc<Service>,
    limits: Limits,
) -> anyhow::Result<()> {
    let slots = Arc::new(Semaphore::new(limits.connections));
    let held = Arc::new(Semaphore::new(limits.held >> 10));
    loop {
        let slot = slots.clone().acquire_owned().await.expect("Never closed");
        let (stream, _) = listener
            .accept()
            .await
            .context("Failed to accept a connection")?;
        let (service, held) = (service.clone(), held.clone());
        let answer = async move {
            if let Some((kind, outcome)) =
                answer(stream, &service, &held, limits).await
            {
                eprintln!("{kind}: {outcome}");
            }
            drop(slot);
        };
        LxTask::spawn_unlogged("browser request", answer).detach();
    }
}

/// Answers the one request on `stream`, its frames holding their shares of
/// `held` ([`MAX_HELD`]), then closes it; a port-forward's once it has
/// carried the forward, outside a step's bounds. What it logs: the request's
/// kind and how it ended, unless the stream closed before a request.
async fn answer(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    service: &Service,
    held: &Arc<Semaphore>,
    limits: Limits,
) -> Option<(&'static str, &'static str)> {
    let (kind, answer) = match request(&mut stream, held, limits).await {
        // Its share goes once the step ends.
        Ok(Some((json, _share))) => service.step(json, limits.step).await,
        // It closed before sending a request.
        Ok(None) => return None,
        Err(e) => ("-", bad_request(e.to_string()).into()),
    };
    let (reply, forward) = match answer {
        Answer::Reply(reply) => (reply, None),
        Answer::Forward(forward) => (Reply::Ok(json!({})), Some(forward)),
    };
    let (reply, len) = fitted(reply, MAX_REPLY);
    let outcome = match &reply {
        Reply::Ok(_) => "ok",
        Reply::Error(e) => e.kind.name(),
    };

    let share = share(held, len, limits).await;
    let frame = serde_json::to_vec(&reply).expect("A reply serializes");
    drop(reply);
    let sent = browser::send_frame(&mut stream, &frame);
    let sent = tokio::time::timeout(limits.reply, sent).await;
    drop(share);

    let Some(Forward { listeners, .. }) = forward else {
        return Some((kind, outcome));
    };
    if !matches!(sent, Ok(Ok(()))) {
        return Some((kind, ErrorKind::Failed.name()));
    }
    let carried = port_forward::carry(listeners, stream).await;
    let outcome = match carried {
        Ok(()) => "ok",
        Err(_) => ErrorKind::Failed.name(),
    };
    Some((kind, outcome))
}

/// The request on `stream`, read once its frame has its share of `held`,
/// with the share; `None` if the stream closed before one started.
async fn request(
    stream: &mut (impl AsyncRead + Unpin),
    held: &Arc<Semaphore>,
    limits: Limits,
) -> io::Result<Option<(Vec<u8>, OwnedSemaphorePermit)>> {
    let late = || io::Error::new(io::ErrorKind::TimedOut, "No request in time");
    let len = browser::recv_len(stream, MAX_REQUEST);
    let len = tokio::time::timeout(limits.request, len).await;
    let Some(len) = len.map_err(|_| late())?? else {
        return Ok(None);
    };
    let share = share(held, len, limits).await;
    let timeout = match len <= MAX_QUICK_REQUEST {
        true => limits.request,
        false => limits.upload,
    };
    let json = browser::recv_json(stream, len);
    let json = tokio::time::timeout(timeout, json)
        .await
        .map_err(|_| late())?;
    Ok(Some((json?, share)))
}

/// A share of `held` for a frame of `len` bytes, once free: its KiB, or the
/// whole if it is longer.
async fn share(
    held: &Arc<Semaphore>,
    len: usize,
    limits: Limits,
) -> OwnedSemaphorePermit {
    let kib = len.div_ceil(1 << 10).min(limits.held >> 10);
    let kib = u32::try_from(kib).expect("Frames are short");
    held.clone()
        .acquire_many_owned(kib)
        .await
        .expect("Never closed")
}

/// `reply`, and its JSON's length: refused whole as [`ErrorKind::TooLarge`]
/// if that is longer than `max` bytes.
fn fitted(reply: Reply, max: usize) -> (Reply, usize) {
    let len = json_len(&reply);
    if len <= max {
        return (reply, len);
    }
    let msg = format!("The answer, of {len} bytes, is over a reply's {max}");
    let error = Reply::Error(StepError::new(ErrorKind::TooLarge, msg));
    let len = json_len(&error);
    (error, len)
}

/// The length of `reply`'s JSON, which it doesn't write.
fn json_len(reply: &Reply) -> usize {
    struct Counted(usize);
    impl io::Write for Counted {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut counted = Counted(0);
    serde_json::to_writer(&mut counted, reply).expect("A reply serializes");
    counted.0
}

fn bad_request(msg: impl Into<String>) -> Reply {
    Reply::Error(malformed(msg))
}

/// A request the service can't take, as a step's error.
fn malformed(msg: impl Into<String>) -> StepError {
    StepError::new(ErrorKind::BadRequest, msg)
}

/// The container's failure, as a step's.
fn machine_failed(error: MachineError) -> StepError {
    StepError::new(ErrorKind::Machine, error.to_string())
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
            DriverError::Computer(e) => machine_failed(e),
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
