//! The agent's browser on a cloud home's computer, and the one tab the
//! browser tools drive, one call at a time.
//!
//! - The first call that needs it attaches to the browser that runs, as after
//!   `lexebot` restarted, or starts one: as the agent's user, on the desktop's
//!   display, with a profile of its own on the data disk, and DevTools on a
//!   port it picks, which it writes in the profile's `DevToolsActivePort` and
//!   in its log.
//! - Once no call has used it for [`Driver::IDLE`], it is asked to close, which
//!   saves its session, so the next start restores its tabs.
//! - A browser that died or was closed, and a tab that was closed, is noticed
//!   at the next call, which starts or opens it again.
//! - The driver writes no file, so a computer that sleeps leaves nothing of it
//!   half written. The browser keeps its own stores safe.

use std::{
    collections::HashMap,
    env,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use lexe_bot_agent::{
    computer::{Computer, Exec, ExitStatus},
    tools::ToolError,
};
use reqwest::Url;
use tokio::{
    sync::{Mutex as AsyncMutex, OwnedMutexGuard},
    task::JoinHandle,
    time::{self, Instant},
};

use super::cdp::{
    Cdp, CdpError, Events, SessionId,
    browser::{self, DownloadBehavior},
    page,
    target::{self, TargetId},
};

#[cfg(test)]
mod test;

/// The agent's browser and its tab.
pub struct Driver {
    config: Config,
    state: Arc<AsyncMutex<State>>,
}

/// What starts the browser.
pub struct Config {
    /// Its command, on the computer's `PATH`.
    pub command: String,
    /// The X display it shows on.
    pub display: String,
}

/// A page loaded in the tab.
pub struct Loaded {
    pub url: String,
    pub title: String,
    /// Whether the wait for its load ended before it did.
    pub loading: bool,
}

#[derive(Default)]
struct State {
    open: Option<Open>,
    /// Closes the browser once no call has used it for [`Driver::IDLE`].
    closer: Option<JoinHandle<()>>,
}

/// A browser the driver is connected to, and its tab.
struct Open {
    cdp: Cdp,
    tab: Tab,
}

/// The tab the tools drive.
struct Tab {
    target: TargetId,
    session: SessionId,
    /// The sessions of its frames of other processes, and their targets.
    frames: Arc<Mutex<HashMap<SessionId, TargetId>>>,
    /// Keeps `frames`.
    tracker: JoinHandle<()>,
}

/// The browser's DevTools endpoint.
#[derive(Debug, Eq, PartialEq)]
struct Endpoint {
    port: u16,
    path: String,
}

/// The driver's state while a call uses it. Its end arms the idle close.
struct Using {
    state: OwnedMutexGuard<State>,
    shared: Arc<AsyncMutex<State>>,
}

impl Driver {
    /// How long the browser stays open unused.
    pub const IDLE: Duration = Duration::from_secs(10 * 60);
    /// How long a page may take to load before it is read as it is.
    const LOAD: Duration = Duration::from_secs(15);
    /// How long after its load a page may take to go quiet, with no more
    /// than two connections for half a second (`networkAlmostIdle`).
    const QUIET: Duration = Duration::from_secs(2);
    /// How long the browser may take to start, as from a cold disk.
    const START_SECS: u64 = 60;
    /// The browser's directory in the agent's home directory, which holds
    /// its profile, `browser`, and its log, `browser.log`.
    const DIR: &str = ".local/share/lexe-bot";
    const PORT_FILE: &str = ".local/share/lexe-bot/browser/DevToolsActivePort";
    const LOG: &str = ".local/share/lexe-bot/browser.log";
    /// The browser's flags, beside its profile.
    const FLAGS: &[&str] = &[
        // DevTools on a port it picks.
        "--remote-debugging-port=0",
        "--no-first-run",
        "--no-default-browser-check",
        // Xfce's keyring would ask for a password before the first cookie
        // is kept. Chromium's own key keeps them instead, which any
        // program of the agent's can read, as it can the keyring.
        "--password-store=basic",
        // Its tabs, whether it closed or was killed, without asking.
        "--restore-last-session",
        "--hide-crash-restore-bubble",
    ];
    /// Starts the browser, `$3` with its arguments after it, in `$1` of the
    /// home directory, then prints its DevTools endpoint once it has one,
    /// from `DevToolsActivePort` or else its log, waiting `$2` tenths of a
    /// second at most. Exits 127 if the command isn't there, and 1, with the
    /// log's end, if the browser exits or doesn't say where its DevTools are
    /// in time. The browser runs on after it, its output in its log.
    ///
    /// The profile's lock names the browser that holds it, as
    /// `<computer>-<pid>`. The script runs only when no browser answered, so
    /// a browser of ours that still holds the lock is stuck, and is killed.
    /// The computer's sleep kills the browser and leaves its lock, and a
    /// browser refuses a lock that names another computer, as after a
    /// rename. So the lock is then removed.
    const START: &str = r#"
        dir=$(pwd)/$1 tries=$2
        shift 2
        command -v "$1" >/dev/null || exit 127
        profile=$dir/browser lock=$dir/browser/SingletonLock
        file=$profile/DevToolsActivePort log=$dir/browser.log
        mkdir -p "$profile" && rm -f "$file" || exit 1
        pid=$(readlink "$lock" 2>/dev/null) && pid=${pid##*-}
        case " $(tr '\0' ' ' <"/proc/$pid/cmdline" 2>/dev/null)" in
            *" --user-data-dir=$profile "*) kill -9 "$pid" ;;
        esac
        rm -f "$lock" "$profile/SingletonSocket" "$profile/SingletonCookie"
        "$@" --user-data-dir="$profile" </dev/null >/dev/null 2>"$log" &
        pid=$!
        i=0
        while [ "$i" -lt "$tries" ]; do
            if [ -n "$(sed -n 2p "$file" 2>/dev/null)" ]; then
                cat "$file"
                exit 0
            fi
            grep 'DevTools listening on ws://' "$log" 2>/dev/null && exit 0
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.1
            i=$((i + 1))
        done
        tail -n 20 "$log" >&2
        exit 1
    "#;

    pub fn new(config: Config) -> Self {
        Self {
            config,
            state: Arc::default(),
        }
    }

    /// Goes to `url` in the tab, and waits for the page to load, for
    /// [`Self::LOAD`] at most, then to go quiet, for [`Self::QUIET`] at
    /// most. `say` is told what it does that takes a while.
    pub async fn open(
        &self,
        computer: &dyn Computer,
        url: &Url,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Loaded, ToolError> {
        let mut using = self.using(computer, say).await?;
        using.open().go(url).await
    }

    /// The browser, attached or started, for one call.
    async fn using(
        &self,
        computer: &dyn Computer,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Using, ToolError> {
        let mut state = self.state.clone().lock_owned().await;
        if let Some(closer) = state.closer.take() {
            closer.abort();
        }
        if let Some(open) = &mut state.open
            && !open.check().await
        {
            state.open = None;
        }
        if state.open.is_none() {
            state.open = Some(self.connect(computer, say).await?);
        }
        Ok(Using {
            state,
            shared: self.state.clone(),
        })
    }

    /// Attaches to the browser that runs, or else starts one.
    async fn connect(
        &self,
        computer: &dyn Computer,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Open, ToolError> {
        if let Some(endpoint) = Endpoint::read(computer).await
            && let Ok(open) = Open::connect(computer, &endpoint).await
        {
            return Ok(open);
        }

        say("Starting the browser\n");
        let endpoint = self.start(computer).await?;
        Open::connect(computer, &endpoint).await.map_err(|e| {
            let why = format!("The browser started, but didn't answer: {e}");
            ToolError::Failed(why)
        })
    }

    /// Starts the browser, and reads where its DevTools are.
    async fn start(
        &self,
        computer: &dyn Computer,
    ) -> Result<Endpoint, ToolError> {
        let tries = (Self::START_SECS * 10).to_string();
        let script = ["sh", "-c", Self::START, "sh", Self::DIR, tries.as_str()];
        let command = [self.config.command.as_str()];
        let argv = script.iter().chain(&command).chain(Self::FLAGS);
        let exec = Exec {
            argv: argv.map(|arg| (*arg).to_owned()).collect(),
            env: vec![("DISPLAY".to_owned(), self.config.display.clone())],
            timeout: Some(Duration::from_secs(Self::START_SECS + 10)),
            ..Exec::default()
        };
        let (stdout, stderr, status) =
            computer.exec(exec).await?.output().await;
        let command = &self.config.command;
        match status {
            Some(ExitStatus::Code(0)) => {
                let stdout = String::from_utf8_lossy(&stdout);
                Endpoint::parse(&stdout).ok_or_else(|| {
                    let why = "The browser didn't say where its DevTools are";
                    ToolError::Failed(why.to_owned())
                })
            }
            Some(ExitStatus::Code(127)) => Err(ToolError::Failed(format!(
                "The browser, {command}, isn't installed on this computer"
            ))),
            _ => {
                let log = String::from_utf8_lossy(&stderr);
                let log = helpers::tail(log.trim(), 2000);
                Err(ToolError::Failed(format!(
                    "The browser didn't start. Its log ends:\n{log}"
                )))
            }
        }
    }

    /// Closes the browser once [`Self::IDLE`] has passed, unless a call
    /// takes it first.
    async fn close_when_idle(state: Arc<AsyncMutex<State>>) {
        time::sleep(Self::IDLE).await;
        let mut state = state.lock().await;
        if let Some(open) = state.open.take() {
            // As a person closes it, which saves its session.
            let _ = open.cdp.call(None, &browser::Close {}).await;
        }
    }
}

impl Config {
    /// lexe.cloud's `tenant.nix` installs Brave as `brave`, and shows the
    /// desktop on Xvnc's display `:1`.
    const COMMAND: &str = "brave";
    const DISPLAY: &str = ":1";
    /// Each names another, as for a test.
    pub const COMMAND_VAR: &str = "LEXEBOT_BROWSER";
    pub const DISPLAY_VAR: &str = "LEXEBOT_BROWSER_DISPLAY";

    /// A cloud home's, unless the environment names another.
    pub fn from_env() -> Self {
        let var = |name: &str, default: &str| {
            let var = env::var(name).ok().filter(|var| !var.is_empty());
            var.unwrap_or_else(|| default.to_owned())
        };
        Self {
            command: var(Self::COMMAND_VAR, Self::COMMAND),
            display: var(Self::DISPLAY_VAR, Self::DISPLAY),
        }
    }
}

impl Open {
    /// Connects to the browser at `endpoint`, and attaches to its tab.
    async fn connect(
        computer: &dyn Computer,
        endpoint: &Endpoint,
    ) -> Result<Self, String> {
        let port = endpoint.port;
        let stream = computer.connect(port).await.map_err(|e| e.to_string())?;
        let cdp = Cdp::open(stream, port, &endpoint.path)
            .await
            .map_err(|e| e.to_string())?;
        // This job keeps no download.
        let downloads = browser::SetDownloadBehavior {
            behavior: DownloadBehavior::Deny,
            events_enabled: true,
        };
        cdp.call(None, &downloads)
            .await
            .map_err(|e| e.to_string())?;
        let tab = Tab::attach(&cdp).await.map_err(|e| e.to_string())?;
        Ok(Self { cdp, tab })
    }

    /// Whether the browser still runs, with a tab, attached again if the
    /// person closed it.
    async fn check(&mut self) -> bool {
        if self.cdp.is_closed() {
            return false;
        }
        let info = target::GetTargetInfo {
            target_id: self.tab.target.clone(),
        };
        if self.cdp.call(None, &info).await.is_ok() {
            return true;
        }
        match Tab::attach(&self.cdp).await {
            Ok(tab) => {
                self.tab = tab;
                true
            }
            Err(_) => false,
        }
    }

    /// Goes to `url`, and waits for the page to settle.
    async fn go(&mut self, url: &Url) -> Result<Loaded, ToolError> {
        let session = Some(&self.tab.session);
        let mut events = self.cdp.events();
        let navigate = page::Navigate {
            url: url.to_string(),
        };
        let navigated = self
            .cdp
            .call(session, &navigate)
            .await
            .map_err(helpers::failed)?;
        if navigated.is_download {
            let name = Self::download(&mut events);
            let name = time::timeout(Duration::from_secs(1), name).await;
            let name = match name.ok().flatten() {
                Some(name) => format!(" ({name})"),
                None => String::new(),
            };
            return Err(ToolError::Failed(format!(
                "The address is a download{name}, not a page, and the \
                 browser doesn't keep downloads. The shell can download it, \
                 with `curl -LO <url>`."
            )));
        }
        if let Some(error) = navigated.error_text {
            let why = format!("The page didn't load: {error}");
            return Err(ToolError::Failed(why));
        }

        let loading = match &navigated.loader_id {
            Some(loader) =>
                !Self::settle(&mut events, &self.tab.session, loader).await,
            // Within the document, which has loaded.
            None => false,
        };
        let info = target::GetTargetInfo {
            target_id: self.tab.target.clone(),
        };
        let info = self.cdp.call(None, &info).await.map_err(helpers::failed)?;
        Ok(Loaded {
            url: info.target_info.url,
            title: info.target_info.title,
            loading,
        })
    }

    /// Waits for `loader`'s document to load, for [`Driver::LOAD`] at most,
    /// then to go quiet, for [`Driver::QUIET`] at most. Answers whether it
    /// loaded.
    async fn settle(
        events: &mut Events,
        session: &SessionId,
        loader: &page::LoaderId,
    ) -> bool {
        let give_up = Instant::now() + Driver::LOAD;
        let (mut loaded, mut quiet) = (None::<Instant>, false);
        loop {
            let deadline = match loaded {
                Some(at) => (at + Driver::QUIET).min(give_up),
                None => give_up,
            };
            let event = match time::timeout_at(deadline, events.next()).await {
                Ok(Some(event)) => event,
                Ok(None) | Err(_) => return loaded.is_some(),
            };
            let Some(step) = event.parse::<page::LifecycleEvent>(Some(session))
            else {
                continue;
            };
            if step.loader_id != *loader {
                continue;
            }
            match step.name.as_str() {
                "load" => loaded = Some(Instant::now()),
                "networkAlmostIdle" => quiet = true,
                _ => (),
            }
            if loaded.is_some() && quiet {
                return true;
            }
        }
    }

    /// The name of the download that begins.
    async fn download(events: &mut Events) -> Option<String> {
        while let Some(event) = events.next().await {
            if let Some(begins) =
                event.parse::<browser::DownloadWillBegin>(None)
            {
                return Some(begins.suggested_filename);
            }
        }
        None
    }
}

impl Tab {
    /// Attaches to the browser's first tab, opening one if it has none,
    /// and to its frames of other processes, as they come.
    async fn attach(cdp: &Cdp) -> Result<Self, CdpError> {
        let targets = cdp.call(None, &target::GetTargets {}).await?;
        let page = targets.target_infos.into_iter().find(|t| t.kind == "page");
        let target = match page {
            Some(page) => page.target_id,
            None => {
                let blank = target::CreateTarget {
                    url: "about:blank".to_owned(),
                };
                cdp.call(None, &blank).await?.target_id
            }
        };
        let attach = target::AttachToTarget {
            target_id: target.clone(),
            flatten: true,
        };
        let session = cdp.call(None, &attach).await?.session_id;

        let on = Some(&session);
        cdp.call(on, &page::Enable {}).await?;
        let lifecycle = page::SetLifecycleEventsEnabled { enabled: true };
        cdp.call(on, &lifecycle).await?;
        let events = cdp.events();
        let frames = Arc::<Mutex<HashMap<_, _>>>::default();
        let tracker =
            tokio::spawn(Self::track(events, session.clone(), frames.clone()));
        let auto_attach = target::SetAutoAttach {
            auto_attach: true,
            wait_for_debugger_on_start: false,
            flatten: true,
        };
        cdp.call(on, &auto_attach).await?;
        Ok(Self {
            target,
            session,
            frames,
            tracker,
        })
    }

    /// Keeps `frames` as the browser attaches to `session`'s frames of
    /// other processes, and detaches from them.
    async fn track(
        mut events: Events,
        session: SessionId,
        frames: Arc<Mutex<HashMap<SessionId, TargetId>>>,
    ) {
        while let Some(event) = events.next().await {
            let on = Some(&session);
            if let Some(attached) = event.parse::<target::AttachedToTarget>(on)
            {
                let info = attached.target_info;
                if info.kind == "iframe" {
                    let mut frames = frames.lock().unwrap();
                    frames.insert(attached.session_id, info.target_id);
                }
            } else if let Some(detached) =
                event.parse::<target::DetachedFromTarget>(on)
            {
                frames.lock().unwrap().remove(&detached.session_id);
            }
        }
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        self.tracker.abort();
    }
}

impl Endpoint {
    /// The endpoint the browser wrote, in `DevToolsActivePort` or else in
    /// its log, which may be of a browser that has since closed.
    async fn read(computer: &dyn Computer) -> Option<Self> {
        // The log's line comes early, and the log may grow large.
        let first = Some(0..64 << 10);
        for path in [Driver::PORT_FILE, Driver::LOG] {
            let read = computer.read(Path::new(path), first.clone()).await;
            let endpoint = read.ok().and_then(|read| {
                Self::parse(&String::from_utf8_lossy(&read.data))
            });
            if endpoint.is_some() {
                return endpoint;
            }
        }
        None
    }

    /// An endpoint as `DevToolsActivePort` says it, its port then its path
    /// on two lines, or as the log's line
    /// `DevTools listening on ws://127.0.0.1:<port><path>` does.
    fn parse(text: &str) -> Option<Self> {
        let path_of = |path: &str| {
            let path = path.trim();
            path.starts_with("/devtools/browser/")
                .then(|| path.to_owned())
        };
        if let Some((port, path)) = text.split_once('\n')
            && let Ok(port) = port.trim().parse()
            && let Some(path) = path_of(path)
        {
            return Some(Self { port, path });
        }
        let url = text.lines().rev().find_map(|line| {
            line.trim().strip_prefix("DevTools listening on ws://")
        })?;
        let (address, path) = url.split_at(url.find('/')?);
        let port = address.rsplit_once(':')?.1.parse().ok()?;
        Some(Self {
            port,
            path: path_of(path)?,
        })
    }
}

impl Using {
    fn open(&mut self) -> &mut Open {
        self.state.open.as_mut().expect("Open while used")
    }
}

impl Drop for Using {
    fn drop(&mut self) {
        if self.state.open.is_some() {
            let closer = Driver::close_when_idle(self.shared.clone());
            self.state.closer = Some(tokio::spawn(closer));
        }
    }
}

mod helpers {
    use super::*;

    /// A failure of the browser's, for the model.
    pub(super) fn failed(error: CdpError) -> ToolError {
        let why = match error {
            CdpError::Closed => "The browser closed".to_owned(),
            CdpError::Timeout(_) =>
                "The browser didn't answer in time".to_owned(),
            error => format!("The browser failed: {error}"),
        };
        ToolError::Failed(why)
    }

    /// The last `max` characters of `text`.
    pub(super) fn tail(text: &str, max: usize) -> &str {
        let count = text.chars().count();
        match text.char_indices().nth(count.saturating_sub(max)) {
            Some((start, _)) => &text[start..],
            None => text,
        }
    }
}
