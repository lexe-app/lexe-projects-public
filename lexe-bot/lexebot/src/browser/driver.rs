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
    collections::{HashMap, HashSet},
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

use super::{
    cdp::{
        Cdp, CdpError, Events, SessionId,
        accessibility::{self, AxNode},
        browser::{self, DownloadBehavior},
        dom, page,
        target::{self, TargetId},
    },
    page::{Frame, FrameText, Refs, Text},
};

#[cfg(test)]
mod test;

/// The agent's browser and its tab.
pub struct Driver {
    config: Config,
    state: Arc<AsyncMutex<State>>,
}

/// What starts the browser, and how much of a page a read takes.
pub struct Config {
    /// Its command, on the computer's `PATH`.
    pub command: String,
    /// The X display it shows on.
    pub display: String,
    /// The most bytes of a page's trees, as the browser sends them, that a
    /// read takes, across the page's frames. No message may be longer.
    pub max_read: usize,
}

/// The page in the tab.
pub struct Loaded {
    pub url: String,
    pub title: String,
    /// Whether the wait for its load ended before it did.
    pub loading: bool,
    pub text: Text,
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
    /// [`Config::max_read`].
    max_read: usize,
}

/// The tab the tools drive.
struct Tab {
    target: TargetId,
    session: SessionId,
    /// The sessions of its frames of other processes, and their targets.
    frames: Arc<Mutex<HashMap<SessionId, TargetId>>>,
    /// Keeps `frames`.
    tracker: JoinHandle<()>,
    refs: Refs,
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
    pub(super) const DIR: &str = ".local/share/lexe-bot";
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

    /// The page in the tab, as it is now.
    pub async fn read(
        &self,
        computer: &dyn Computer,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Loaded, ToolError> {
        let mut using = self.using(computer, say).await?;
        using.open().read(false).await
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
        let max_read = self.config.max_read;
        if let Some(endpoint) = Endpoint::read(computer).await
            && let Ok(open) = Open::connect(computer, &endpoint, max_read).await
        {
            return Ok(open);
        }

        say("Starting the browser\n");
        let endpoint = self.start(computer).await?;
        let open = Open::connect(computer, &endpoint, max_read).await;
        open.map_err(|e| {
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
    /// Wikipedia's "Bitcoin" comes to 5.6 MB, and its list of Falcon 9
    /// launches to 26 MB.
    const MAX_READ: usize = 64 << 20;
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
            max_read: Self::MAX_READ,
        }
    }
}

impl Open {
    /// The most frames of a page read, the main frame's among them.
    const MAX_FRAMES: usize = 20;
    /// The most fields of a frame checked for a password's.
    const MAX_FIELDS: usize = 50;
    /// What a page too large to read says.
    const TOO_LARGE: &str = "The page is too large for the browser tools to \
                             read. read_page may read it.";

    /// Connects to the browser at `endpoint`, and attaches to its tab, to
    /// read at most `max_read` bytes of a page ([`Config::max_read`]).
    async fn connect(
        computer: &dyn Computer,
        endpoint: &Endpoint,
        max_read: usize,
    ) -> Result<Self, String> {
        let port = endpoint.port;
        let stream = computer.connect(port).await.map_err(|e| e.to_string())?;
        let cdp = Cdp::open(stream, port, &endpoint.path, max_read)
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
        Ok(Self { cdp, tab, max_read })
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
        self.read(loading).await
    }

    /// The page in the tab: its main frame, its frames of the same process,
    /// at any depth, and its frames of other processes, with theirs. Each
    /// frame's tree is made lines before the next is fetched, and the trees
    /// come to [`Config::max_read`] bytes at most: a frame past it, or left
    /// unread as the connection ended, shows as a line that says so, and a
    /// main frame past it fails the read.
    async fn read(&mut self, loading: bool) -> Result<Loaded, ToolError> {
        let failed = helpers::failed;
        let tab = &mut self.tab;
        let on = Some(&tab.session);
        let info = target::GetTargetInfo {
            target_id: tab.target.clone(),
        };
        let info = self.cdp.call(None, &info).await.map_err(failed)?;
        let (url, title) = (info.target_info.url, info.target_info.title);
        let tree = self.cdp.call(on, &page::GetFrameTree {}).await;
        let tree = tree.map_err(failed)?.frame_tree;
        if tree.frame.mime_type == "application/pdf" {
            return Err(ToolError::Failed(
                "The page is a PDF, which browser_read doesn't read. The \
                 shell can download it, with `curl -LO <url>`, for \
                 pdftotext to read."
                    .to_owned(),
            ));
        }
        tab.refs.keep_for(&tree.frame.loader_id);

        let mut left = self.max_read;
        let main = Self::frame(&self.cdp, &tab.session, None, None, left).await;
        let (main, bytes) = main.map_err(|error| match error {
            CdpError::TooLarge(_) =>
                ToolError::Failed(Self::TOO_LARGE.to_owned()),
            error => failed(error),
        })?;
        left -= bytes;
        let mut frames = vec![FrameText::new(&main, &url, &mut tab.refs)];
        // So that one frame's tree is held at a time.
        drop(main);

        // The other frames: each one's session, its id there unless it is
        // the session's main frame, and its id in the tab's session.
        let mut others = Vec::new();
        // In the page's order, a frame before those it holds.
        let mut children = tree.child_frames.iter().rev().collect::<Vec<_>>();
        while let Some(child) = children.pop() {
            children.extend(child.child_frames.iter().rev());
            let id = child.frame.id.clone();
            others.push((tab.session.clone(), Some(id.clone()), id));
        }
        let processes = tab.frames.lock().unwrap().clone();
        // Their targets' main frames, whose ids are the targets'.
        let processes = processes
            .into_iter()
            .map(|(session, target)| (session, None, page::FrameId(target.0)));
        others.extend(processes);
        // Their `iframe`s first, so that a frame left unread, as after one
        // too large ended the connection, still shows under its own.
        let mut owned = Vec::new();
        for (session, id, in_tab) in
            others.into_iter().take(Self::MAX_FRAMES - 1)
        {
            // Frames that go as they are read are left out.
            let owner = dom::GetFrameOwner { frame_id: in_tab };
            let Ok(owner) = self.cdp.call(on, &owner).await else {
                continue;
            };
            let owner = (tab.session.clone(), owner.backend_node_id);
            owned.push((session, id, owner));
        }
        for (session, id, owner) in owned {
            let frame =
                Self::frame(&self.cdp, &session, id, Some(owner.clone()), left);
            match frame.await {
                Ok((frame, bytes)) => {
                    left -= bytes;
                    frames.push(FrameText::new(&frame, &url, &mut tab.refs));
                }
                Err(CdpError::TooLarge(_)) =>
                    frames.push(FrameText::too_large(owner)),
                Err(CdpError::Refused { .. }) => (),
                Err(_) => frames.push(FrameText::unread(owner)),
            }
        }

        Ok(Loaded {
            url,
            title,
            loading,
            text: Text::new(frames),
        })
    }

    /// The document of frame `id` of `session`'s target, or of its main
    /// frame, held by `owner`, and its tree's size in bytes as the browser
    /// sent it, which is at most `max_bytes`.
    async fn frame(
        cdp: &Cdp,
        session: &SessionId,
        id: Option<page::FrameId>,
        owner: Option<(SessionId, dom::BackendNodeId)>,
        max_bytes: usize,
    ) -> Result<(Frame, usize), CdpError> {
        let tree = accessibility::GetFullAxTree { frame_id: id };
        let (tree, bytes) =
            cdp.call_within(Some(session), &tree, max_bytes).await?;
        let passwords = Self::passwords(cdp, session, &tree.nodes).await;
        let frame = Frame {
            session: session.clone(),
            nodes: tree.nodes,
            owner,
            passwords,
        };
        Ok((frame, bytes))
    }

    /// The password fields of `nodes`, which the accessibility tree doesn't
    /// mark, as their elements' `type` says.
    async fn passwords(
        cdp: &Cdp,
        session: &SessionId,
        nodes: &[AxNode],
    ) -> HashSet<dom::BackendNodeId> {
        let fields = nodes.iter().filter(|node| {
            let role = node.role.as_ref().and_then(|role| role.value.as_ref());
            role.is_some_and(|role| role == "textbox")
        });
        let ids = fields.filter_map(|node| node.backend_dom_node_id);
        let mut passwords = HashSet::new();
        for id in ids.take(Self::MAX_FIELDS) {
            let describe = dom::DescribeNode {
                backend_node_id: id,
            };
            let Ok(described) = cdp.call(Some(session), &describe).await else {
                continue;
            };
            let attributes = described.node.attributes;
            let password = attributes.chunks(2).any(|pair| {
                pair[0].eq_ignore_ascii_case("type")
                    && pair
                        .get(1)
                        .is_some_and(|t| t.eq_ignore_ascii_case("password"))
            });
            if password {
                passwords.insert(id);
            }
        }
        passwords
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
            refs: Refs::default(),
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
