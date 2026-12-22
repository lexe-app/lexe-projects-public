//! The agent's browser on a cloud home's computer, and the tabs the browser
//! tools drive, one call at a time.
//!
//! - The first call that needs it attaches to the browser that runs, as after
//!   `lexebot` restarted, or starts one: as the agent's user, on the desktop's
//!   display, with a profile of its own on the data disk, and DevTools on a
//!   port it picks, which it writes in the profile's `DevToolsActivePort` and
//!   in its log.
//! - Each session has a tab in use, which its first `browser_open` takes: a
//!   blank tab no session uses, or a new one. The browser keeps
//!   [`Config::max_tabs`] tabs at most, closing those unused longest.
//! - Once no call has used it for [`Config::idle`], it is asked to close, which
//!   saves its session, so the next start restores its tabs, of which each
//!   session takes back its own (`Open::restore`).
//! - A browser that died or was closed, and a tab that was closed, is noticed
//!   at the next call, which starts the browser again, or says the session has
//!   no tab.
//! - [`Driver::forget`] closes a session's tab for good, without starting the
//!   browser or waiting for a person, and answers once the browser has had time
//!   to save its session without the tab ([`Driver::SAVING`]). Until then, and
//!   while the browser is away, the tab is kept to close
//!   (`Sessions::forgotten`): once a browser is there again, as after one died
//!   before it saved its session, the tab is closed before any call uses it.
//! - A page's dialogs are answered as they open (`Tab::track`), its requests
//!   for a permission refused without a window, and its downloads saved in the
//!   Downloads folder, within bounds (`download`).
//! - A person may watch a session's tab and take its control, beside the calls
//!   ([`live`]), and the session's calls wait while they hold it.
//! - As each call ends, which tab each session uses is kept in a file of the
//!   computer's (`Kept`), with the tabs forgotten that are yet to close. A
//!   driver new to the browser, as after the computer slept, gives each session
//!   its tab back from it, and closes those. The agent's shell, which serves
//!   every session, can write the file, so what is read from it is checked, but
//!   the shell may still swap which session has which web tab.
//! - The driver writes no file but that one, whole, by a rename, and only
//!   renames and removes downloads. So a computer that sleeps leaves nothing of
//!   it half written. The browser keeps its own stores safe.

use std::{
    collections::{HashMap, HashSet},
    fmt, mem,
    path::Path,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use lexe_hex::hex;
use lexe_tokio::task::LxTask;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_json::Value;
use tokio::{
    sync::{Mutex as AsyncMutex, OwnedMutexGuard},
    time::{self, Instant},
};
use url::Url;

use self::{
    act::{Act, Check, Pressed},
    download::{Downloading, Taking},
    live::{Calling, Live},
};
use super::{
    cdp::{
        Cdp, CdpError, Command, Events, SessionId,
        accessibility::{self, AxNode},
        browser, dom, inspector, memory, network, page,
        target::{self, TargetId, TargetInfo},
    },
    machine::{Exec, ExecOutput, ExitStatus, Machine, MachineError},
    page::{Frame, FrameText, Names, Refs, Text, View},
};

pub mod act;
mod download;
pub mod live;
#[cfg(any(test, feature = "raw-page"))]
mod raw;
#[cfg(test)]
mod test;

/// The agent's browser and its tabs.
pub struct Driver {
    config: Arc<Config>,
    words: Words,
    state: Arc<AsyncMutex<State>>,
    live: Arc<Live>,
}

/// What starts the browser, where it keeps its files, and its bounds.
///
/// Each path is relative to the home directory, where the computer runs the
/// driver's commands. The driver reads and writes files only within `dir`
/// and at `tabs_file`, but for what its commands do beyond them: they make
/// the home's `Downloads` folder, and name and remove the downloads in it;
/// read `/proc/<pid>/cmdline` of the process that the profile's lock names,
/// to kill it if it is a browser of the profile; and resolve an upload's
/// path, wherever the computer's user may read, for the browser to read.
pub struct Config {
    /// Its command, on the computer's `PATH`.
    pub command: String,
    /// The X display it shows on.
    pub display: String,
    /// The directory of its profile, `browser`, and its log, `browser.log`.
    pub dir: String,
    /// The file that keeps which tab each session uses, written whole
    /// through `<tabs_file>.new`.
    pub tabs_file: String,
    /// The most tabs the browser keeps.
    pub max_tabs: usize,
    /// How long the browser stays open unused.
    pub idle: Duration,
    /// The most bytes of a page's trees, as the browser sends them, that a
    /// read takes, across the page's frames. No message may be longer.
    pub max_read: usize,
    /// What a call says, once, as it begins to wait for a person's hand on
    /// its session's tab, or on the screen, to let go ([`Driver::hold`],
    /// [`Driver::hold_screen`]).
    pub waiting: String,
}

/// The caller's words for its steps, which the driver's messages name, each
/// as it is: lexe.bot's agent's tools ([`Words::LEXEBOT`]), or another
/// caller's ([`Driver::with_words`]).
#[derive(Clone, Copy, Debug)]
pub struct Words {
    /// The step that chooses an option of a list.
    pub choose: &'static str,
    /// The step that closes a tab.
    pub close: &'static str,
    /// A sentence on getting past a page that hangs, which ends the failure
    /// of each call the browser didn't answer in time.
    pub hung: &'static str,
    /// The step that presses a key.
    pub key: &'static str,
    /// The step that opens a page.
    pub open: &'static str,
    /// The step that reads the page.
    pub read: &'static str,
    /// A sentence on what may read a page too large to read.
    pub read_large: &'static str,
    /// A sentence on what may read a PDF.
    pub read_pdf: &'static str,
    /// What a session is to the caller.
    pub session: &'static str,
    /// The step that makes a tab the session's.
    pub switch: &'static str,
    /// The step that lists the tabs.
    pub tabs: &'static str,
}

/// Whose tab a call is for: bytes the caller chooses, at most
/// `Session::MAX_LEN`, which the driver compares and keeps, as hex in the
/// file of tabs ([`Config::tabs_file`]), and never reads. Each session's
/// calls use a tab of their own, and calls of `None`, outside any, one too.
#[derive(Copy, Clone, Eq, Hash, PartialEq)]
pub struct Session {
    len: u8,
    /// Its bytes, then zeros.
    bytes: [u8; SESSION_LEN],
}

/// [`Session::MAX_LEN`].
const SESSION_LEN: usize = 64;

/// Why a call failed.
#[derive(thiserror::Error)]
pub enum DriverError {
    /// The computer failed.
    #[error(transparent)]
    Computer(#[from] MachineError),
    /// The call failed, as the text says, for a model to read.
    #[error("{0}")]
    Failed(String),
    /// The call was refused, as `why` says for a model to read, over the
    /// page's `words`, which `named` says what they are. The words are the
    /// page's, so its `Debug` leaves them out.
    #[error("{why}")]
    Refused {
        why: String,
        named: Named,
        words: String,
    },
}

/// What a refusal's words, the page's, are. Where its `why` names them, a
/// frame for a model is to use that name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Named {
    /// What shows where a click would land, which `why` names `over_it`.
    Over,
    /// A list's first options, one a line, which `why` names `options`.
    Options,
    /// The thing acted on, as [`Outcome::did`] names it.
    Thing,
}

/// The page in a tab.
pub struct Loaded {
    pub url: String,
    pub title: String,
    /// Whether the wait for its load ended before it did.
    pub loading: bool,
    pub text: Text,
}

/// What a call that may change the page came to.
pub struct Outcome {
    /// What was acted on, as `browser_read` shows it.
    pub did: Option<String>,
    pub shown: Shown,
    pub happened: Happened,
}

/// The page after a call.
pub enum Shown {
    /// Another page, as one the call went to. If the call opened a tab,
    /// which is now the session's, its number.
    Page {
        loaded: Loaded,
        new_tab: Option<u32>,
    },
    /// The same page: its lines that are new or changed, by number, and how
    /// many fewer lines it has.
    Changed {
        changed: Vec<(usize, String)>,
        fewer: usize,
    },
    /// No page, as the address was a download's.
    Nothing,
}

/// What a page did on its own during a call.
#[derive(Default)]
pub struct Happened {
    pub dialogs: Dialogs,
    pub downloads: Downloads,
}

/// The dialogs a page opened, each answered as it opened.
#[derive(Clone, Default)]
pub struct Dialogs {
    /// The first `Dialogs::MAX`.
    pub kept: Vec<Dialog>,
    /// How many more there were.
    pub more: usize,
}

#[derive(Clone)]
pub struct Dialog {
    /// `alert`, `confirm`, `prompt` or `beforeunload`.
    pub kind: String,
    /// What it said, cut to `Tab::MAX_MESSAGE` characters.
    pub message: String,
    /// Whether it was accepted, rather than dismissed.
    pub accepted: bool,
}

/// The downloads a page set off during a call, each canceled past the
/// bounds here.
#[derive(Default)]
pub struct Downloads {
    /// The first [`Downloads::MAX`].
    pub kept: Vec<Download>,
    /// How many more began, each canceled at once.
    pub refused: usize,
}

/// A download a call set off.
pub struct Download {
    /// Its file's name, as the site gave it.
    pub name: String,
    /// Its file, once done, or else the file it will be.
    pub path: String,
    pub saved: Saved,
}

/// How far a download got.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Saved {
    Coming,
    Done {
        bytes: u64,
    },
    Canceled,
    /// Canceled as over [`Downloads::MAX_BYTES`].
    TooLarge,
}

/// A tab in the list of the browser's tabs.
pub struct Listed {
    pub number: u32,
    pub title: String,
    pub url: String,
    /// Whether it is the calling session's tab in use, or another session's.
    pub in_use: Option<InUse>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum InUse {
    Here,
    Elsewhere,
}

/// What [`Driver::forget`] did with a session's tab.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Forgotten {
    /// The session had no tab.
    NoTab,
    /// Its tab is closed, and the browser has had time to save its session
    /// without it ([`Driver::SAVING`]).
    Closed,
    /// The browser isn't there, or went before it could have saved its
    /// session without the tab. Its next start may restore the tab, which
    /// the driver then closes before any call uses the browser.
    ClosesAtStart,
}

#[derive(Default)]
struct State {
    open: Option<Open>,
    /// Closes the browser once no call has used it for [`Config::idle`].
    closer: Option<LxTask<()>>,
    /// The sessions of a browser that isn't there, whose tabs it restores
    /// when it starts again: those of the browser the closer closed, or that
    /// died, or else those kept ([`Kept`]).
    closed: Option<Sessions>,
    /// What [`Kept`]'s file holds, as last written.
    kept: Option<Kept>,
}

/// A browser the driver is connected to, and its tabs.
struct Open {
    cdp: Arc<Cdp>,
    /// The tabs attached to, by target.
    tabs: HashMap<TargetId, Tab>,
    /// The tabs closed that the browser may still list, as it answers a
    /// close before the tab is gone, by when they were: left out of its
    /// tabs until it lists them no more, for [`Driver::CLOSING`] at most.
    closed: HashMap<TargetId, Instant>,
    sessions: Sessions,
    downloading: Downloading,
    config: Arc<Config>,
    words: Words,
    live: Arc<Live>,
}

/// Which tab each session uses, kept across connections to one browser, whose
/// tabs keep their targets while it runs.
#[derive(Default)]
struct Sessions {
    /// Each session's tab, which is no other session's ([`Sessions::give`]).
    in_use: HashMap<Option<Session>, TargetId>,
    /// Each tab's number and when a call last used it, by target.
    known: HashMap<TargetId, Known>,
    /// The number of the last tab numbered.
    last: u32,
    /// The tabs to close when a browser is next there ([`Driver::forget`]),
    /// each by its target and its page's address as last seen: those
    /// forgotten while the browser was away, and those it closed less than
    /// [`Driver::SAVING`] ago, which it may restore if it dies. Its next
    /// attach or start closes them.
    forgotten: Vec<(TargetId, String)>,
}

struct Known {
    /// Its number in the list, given as it is first seen and never given
    /// again.
    number: u32,
    /// Its page's address when last seen, by which a session finds its tab
    /// again once the browser has started anew.
    url: String,
    used: Option<Instant>,
}

/// Which tab each session uses, as kept in a file of the computer's
/// ([`Config::tabs_file`]). The agent's shell can write the file too, so
/// what is read from it is bounded and checked ([`Kept::read`]).
#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Kept {
    /// [`Sessions::last`].
    last: u32,
    /// The sessions' tabs, by number.
    tabs: Vec<KeptTab>,
    /// [`Sessions::forgotten`], which a driver new to the browser closes.
    /// Left out of the file when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    forgotten: Vec<KeptForgotten>,
}

#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
struct KeptTab {
    #[serde(rename = "chat")]
    session: Option<Session>,
    /// By which the session finds its tab in the browser that ran on.
    target: TargetId,
    number: u32,
    /// Its page's web address, by which the session finds its tab once the
    /// browser has started anew, or empty if not kept ([`Kept::url`]).
    url: String,
}

/// A tab to close ([`Sessions::forgotten`]).
#[derive(Debug, Eq, PartialEq, Serialize, Deserialize)]
struct KeptForgotten {
    /// By which a driver that attaches to the browser that ran on closes
    /// it.
    target: TargetId,
    /// Its page's web address, by which the tab a started browser restored
    /// is found, or empty if not kept ([`Kept::url`]).
    url: String,
}

/// A tab a session uses.
struct Tab {
    target: TargetId,
    session: SessionId,
    /// The sessions of its frames of other processes, and their targets.
    frames: Arc<Mutex<HashMap<SessionId, TargetId>>>,
    /// Its dialogs since a call last took them.
    dialogs: Arc<Mutex<Dialogs>>,
    /// Keeps `frames`, and answers dialogs.
    tracker: LxTask<()>,
    refs: Refs,
    /// The caller's words, for the messages of the acts in it.
    words: Words,
    /// Its page's lines as last read, in the full view, of which an act
    /// answers the changes.
    last: Vec<String>,
    /// Whether a call has waited for its page since it was attached
    /// ([`Open::arrive`]).
    settled: bool,
}

/// The browser's DevTools endpoint.
#[derive(Debug, Eq, PartialEq)]
struct Endpoint {
    port: u16,
    path: String,
}

/// The driver's state while a call uses it. Its end publishes the tabs to
/// the live view, and arms the idle close.
struct Using {
    state: OwnedMutexGuard<State>,
    shared: Arc<AsyncMutex<State>>,
    /// The call's count in the live view, for a call of a session's.
    calling: Option<Calling>,
}

impl Driver {
    /// The longest a call waits for the browser's answer to each command it
    /// sends.
    pub const COMMAND_TIMEOUT: Duration = Cdp::TIMEOUT;
    /// How long a page may take to load before it is read as it is.
    const LOAD: Duration = Duration::from_secs(15);
    /// How long after its load a page may take to go quiet, with no more
    /// than two connections for half a second (`networkAlmostIdle`).
    const QUIET: Duration = Duration::from_secs(2);
    /// How long the browser may take to start, as from a cold disk.
    const START_SECS: u64 = 60;
    /// The longest a [`Self::settle`] waits, whatever its caller asks.
    pub const MAX_SETTLE: Duration = Duration::from_secs(10 * 60);
    /// How long a tab closed is left out of the browser's tabs while the
    /// browser still lists it. One listed longer is open again, as a page
    /// might keep it, and is listed, under a new number, and counted.
    pub const CLOSING: Duration = Duration::from_secs(5);
    /// How long after a tab's close the browser may take to save its
    /// session without it: one killed sooner may restore the tab as it
    /// starts again. Brave killed 2 s after a close restored the tab, and
    /// killed 3 s after it didn't; the rest is for a slow disk.
    pub const SAVING: Duration = Duration::from_secs(5);
    /// How long a browser just started may take to list the tabs it
    /// restored at their addresses: it answers DevTools before it lists
    /// them, and a restored tab shows a blank page before its own. Brave
    /// started in a desktop just woken listed them 0.7 s after; the rest
    /// is for a busy host.
    pub const RESTORING: Duration = Duration::from_secs(5);
    /// How long a tab whose page has no process may take to get one once
    /// it is in front: the browser restores a tab that isn't in front
    /// without loading it, and until it has, the tab answers as one that
    /// crashed. Brave took from under 0.1 s to about 2 s on an idle host.
    /// The time errs long: a tab that still answers so when it ends is
    /// closed, and one that crashed for good waits it only once.
    pub const RELOADING: Duration = Duration::from_secs(30);
    /// What closing the browser's last tab answers: the browser exits with
    /// it.
    pub const LAST_TAB: &str = "The tab closed. It was the browser's last, \
                                so the browser closed too: opening a page \
                                starts it again.";
    /// The browser's flags, beside its profile.
    const FLAGS: &[&str] = &[
        // DevTools on a port it picks.
        "--remote-debugging-port=0",
        "--no-first-run",
        "--no-default-browser-check",
        // Cookies and passwords under Chromium's own key, as tenant.nix
        // keeps them: a key in the desktop's keyring, which has no
        // password, would add nothing to the disk's encryption, and they
        // would be lost if the keyring ever failed to start. Any program
        // of the agent's can read them either way.
        "--password-store=basic",
        // Its tabs, whether it closed or was killed, without asking.
        "--restore-last-session",
        "--hide-crash-restore-bubble",
        // A page's request for a permission, such as for the computer's
        // place or camera, refused without a window.
        "--deny-permission-prompts",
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

    /// What a session without a tab is told, in lexe.bot's agent's words
    /// ([`Words::LEXEBOT`]).
    #[cfg(test)]
    const NO_TAB: &str = "This chat has no tab in the browser: open a page \
                          with browser_open, or pick a tab with \
                          browser_tabs. The browser keeps a few tabs, \
                          closing those unused longest.";

    /// A driver whose messages use lexe.bot's agent's words
    /// ([`Words::LEXEBOT`]).
    pub fn new(config: Config) -> Self {
        Self::with_words(config, Words::LEXEBOT)
    }

    /// A driver whose messages use `words`.
    pub fn with_words(config: Config, words: Words) -> Self {
        Self {
            config: Arc::new(config),
            words,
            state: Arc::default(),
            live: Arc::default(),
        }
    }

    /// Whether `session` has a tab, which it brings to the front, starting the
    /// browser as a call does. Unlike the calls, it doesn't wait for a
    /// person who holds the tab's control or the screen.
    pub async fn has_tab(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<bool, DriverError> {
        let mut using = self.using(computer, say).await?;
        let target = using.open().session_tab(session).await;
        using.keep(computer).await;
        Ok(target?.is_some())
    }

    /// Whether a panic poisoned the state the live view shares.
    pub fn is_poisoned(&self) -> bool {
        self.live.is_poisoned()
    }

    /// Goes to `url` in `session`'s tab, opening one if it has none, and waits
    /// for the page to load, for `Self::LOAD` at most, then to go quiet,
    /// for `Self::QUIET` at most. `say` is told what it does that takes a
    /// while.
    pub async fn open(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        url: &Url,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Outcome, DriverError> {
        let mut using = self.using_for(computer, session, say).await?;
        let outcome = async {
            let open = using.open();
            let target = match open.session_tab(session).await? {
                Some(target) => target,
                None => open.new_tab(session).await?,
            };
            open.go(computer, &target, url).await
        }
        .await;
        using.keep(computer).await;
        self.worded(outcome)
    }

    /// The page in `session`'s tab, as it is now, and what it did since the
    /// last call.
    pub async fn read(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<(Loaded, Happened), DriverError> {
        let mut using = self.using_for(computer, session, say).await?;
        let read = async {
            let open = using.open();
            let target = open.session_tab(session).await?;
            let target = target.ok_or_else(|| open.words.no_tab())?;
            let loading = open.arrive(&target).await?;
            open.look(&target, loading).await
        }
        .await;
        using.keep(computer).await;
        self.worded(read)
    }

    /// Opens a new tab, `session`'s from now on, and goes to `url` in it if
    /// one is given, as [`Self::open`] does. The session's tab before stays
    /// open, as no session's.
    pub async fn open_tab(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        url: Option<&Url>,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Outcome, DriverError> {
        let mut using = self.using_for(computer, session, say).await?;
        let outcome = async {
            let open = using.open();
            let target = open.new_tab(session).await?;
            let mut outcome = match url {
                Some(url) => open.go(computer, &target, url).await?,
                None => {
                    let (loaded, happened) = open.look(&target, false).await?;
                    let shown = Shown::Page {
                        loaded,
                        new_tab: None,
                    };
                    Outcome {
                        did: None,
                        shown,
                        happened,
                    }
                }
            };
            if let Shown::Page { new_tab, .. } = &mut outcome.shown {
                let known = open.sessions.known.get(&target);
                *new_tab = known.map(|known| known.number);
            }
            Ok(outcome)
        }
        .await;
        using.keep(computer).await;
        self.worded(outcome)
    }

    /// Waits for the page in `session`'s tab to load, for `until` at most,
    /// or [`Self::MAX_SETTLE`] if longer, then to go quiet, as
    /// [`Self::open`] does; then reads it, as [`Self::read`] does. Its
    /// `loading` says whether the wait ended first.
    pub async fn settle(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        until: Duration,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<(Loaded, Happened), DriverError> {
        let mut using = self.using_for(computer, session, say).await?;
        let read = async {
            let open = using.open();
            let target = open.session_tab(session).await?;
            let target = target.ok_or_else(|| open.words.no_tab())?;
            // A blank tab, or one of the browser's own pages, has none to
            // come.
            let known = open.sessions.known.get(&target);
            if !known.is_some_and(|known| helpers::is_web(&known.url)) {
                return open.look(&target, false).await;
            }
            let give_up = Instant::now() + until.min(Self::MAX_SETTLE);
            let session = open.tab(&target)?.session.clone();
            Open::unless_crashed(&open.cdp, &session)?;
            // Enabled anew, the tab's lifecycle events come again from its
            // page's start.
            let mut events = open.cdp.events();
            let lifecycle = page::SetLifecycleEventsEnabled { enabled: true };
            let enabled = open.cdp.call(Some(&session), &lifecycle).await;
            enabled.map_err(helpers::failed)?;
            let loaded = open.settle_tab(&mut events, &target, give_up).await?;
            open.look(&target, !loaded).await
        }
        .await;
        using.keep(computer).await;
        self.worded(read)
    }

    /// Does `act` in `session`'s tab, then waits for what it set off
    /// ([`act`]).
    pub async fn act(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        act: Act,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Outcome, DriverError> {
        self.act_with(computer, session, act, None, say).await
    }

    /// Does `act` as [`Self::act`] does, but presses only what `check` lets
    /// it, as [`Self::pressed`] names it once the thing is found: a click,
    /// a key, the Enter after a text, or the click of an upload into what
    /// isn't a file field. `check` is given `None` where nothing could be
    /// named, and the act may still press something there
    /// ([`Self::pressed`]). The page may still change what it presses
    /// between the check and the press. Other acts are unchecked.
    pub async fn act_checked(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        act: Act,
        check: &Check<'_>,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Outcome, DriverError> {
        self.act_with(computer, session, act, Some(check), say)
            .await
    }

    async fn act_with(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        mut act: Act,
        check: Option<&Check<'_>>,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Outcome, DriverError> {
        if let Act::Upload { path, .. } = &mut act {
            *path = Self::file(computer, path).await?;
        }
        let mut using = self.using_for(computer, session, say).await?;
        let outcome = async {
            let open = using.open();
            let target = open.session_tab(session).await?;
            let target = target.ok_or_else(|| open.words.no_tab())?;
            open.arrive(&target).await?;
            open.act(computer, session, &target, act, check).await
        }
        .await;
        using.keep(computer).await;
        self.worded(outcome)
    }

    /// What `act` would press in `session`'s tab, as the page names it,
    /// without doing it: for a click, the thing clicked; for Enter or Space,
    /// the element that holds the page's focus; for Enter in a field, or a
    /// text typed with it, the default button of the field's form.
    ///
    /// # `None` is unknown
    ///
    /// `None` says only that nothing could be named. The act may still
    /// press something, and a page's script may act on any press, named or
    /// not, so a caller that keeps a press from paying must not take `None`
    /// as safe. It is `None` for:
    ///
    /// - An act of another kind, or a key other than Enter or Space.
    /// - Enter or Space where no element is found to hold the focus, as when
    ///   the document itself holds it, or a frame left unread does.
    /// - Enter where no default button is found: in a field of no form, or
    ///   whose form has no submit button, or after a text typed into what isn't
    ///   an `input`, such as a text area. The browser still submits a form of
    ///   one text field on Enter (implicit submission), and a page's script may
    ///   act on Enter or Space in a field of no form.
    pub async fn pressed(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        act: &Act,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Option<Pressed>, DriverError> {
        let mut using = self.using_for(computer, session, say).await?;
        let pressed = async {
            let open = using.open();
            let target = open.session_tab(session).await?;
            let target = target.ok_or_else(|| open.words.no_tab())?;
            open.arrive(&target).await?;
            open.pressed(&target, act).await
        }
        .await;
        using.keep(computer).await;
        self.worded(pressed)
    }

    /// The browser's tabs, by number.
    pub async fn tabs(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Vec<Listed>, DriverError> {
        let mut using = self.using_for(computer, session, say).await?;
        let listed = async {
            let open = using.open();
            open.session_tab(session).await?;
            open.listed(session).await
        }
        .await;
        using.keep(computer).await;
        self.worded(listed)
    }

    /// Makes tab `number` `session`'s tab in use, and no other session's, and
    /// reads its page.
    pub async fn switch(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        number: u32,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<(Loaded, Happened), DriverError> {
        let (mut using, target) =
            self.using_numbered(computer, session, number, say).await?;
        let read = async {
            let open = using.open();
            open.sessions.give(session, target.clone());
            open.use_tab(&target).await?;
            let loading = open.arrive(&target).await?;
            open.look(&target, loading).await
        }
        .await;
        using.keep(computer).await;
        self.worded(read)
    }

    /// Closes tab `number`, and answers the tabs left.
    pub async fn close(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        number: u32,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Vec<Listed>, DriverError> {
        let (mut using, target) =
            self.using_numbered(computer, session, number, say).await?;
        let open = using.open();
        // The browser exits with its last tab, so none is left to list.
        let last = open.sessions.known.len() == 1;
        let listed = match open.close_tab(&target).await && last {
            true => Err(DriverError::Failed(Self::LAST_TAB.to_owned())),
            false => open.listed(session).await,
        };
        using.keep(computer).await;
        self.worded(listed)
    }

    /// Closes `session`'s tab for good, if it has one, and keeps the sessions'
    /// tabs without it (`Kept`). Unlike the calls, it never starts the
    /// browser, and doesn't wait for a person who holds the tab or the
    /// screen: a hand on the tab ends as the tab closes.
    ///
    /// The tab is kept to close (`Sessions::forgotten`) until the browser has
    /// had time to save its session without it ([`Self::SAVING`]), which
    /// `forget` waits out, without the driver's lock, before it answers. A
    /// browser that goes meanwhile, or is away, has the tab closed once it is
    /// there again ([`Forgotten::ClosesAtStart`]). A `forget` dropped during
    /// its wait leaves the tab to close until the browser is next closed,
    /// attached to or started, so it should be let finish.
    ///
    /// It leaves a tab the session used before this one; what the browser
    /// itself keeps of the page, as its history, cache and cookies; and a
    /// tab a started browser restores at another address than the one it
    /// had, as after a redirect, since those tabs are known by their
    /// addresses alone. A tab closed as the browser comes back is closed
    /// once: a browser killed within [`Self::SAVING`] of that may restore it
    /// again, as no session's.
    ///
    /// A tab the browser won't close fails the call, and is then no
    /// session's: a second `forget` answers [`Forgotten::NoTab`].
    pub async fn forget(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
    ) -> Result<Forgotten, DriverError> {
        let mut state = self.state.clone().lock_owned().await;
        self.attach(&mut state, computer).await?;
        if state.open.is_none() {
            return self.forget_closed(&mut state, computer, session).await;
        }

        // Kept to close before it closes, as the browser may go before it
        // saved its session without the tab.
        let mut using = self.use_open(state);
        let open = using.open();
        // Without the tabs that went.
        open.tab_list().await?;
        let Some(target) = open.sessions.forget(session) else {
            // The file may still name a tab of the session's that went.
            using.try_keep(computer).await?;
            return Ok(Forgotten::NoTab);
        };
        if let Err(e) = using.try_keep(computer).await {
            using.open().sessions.unforget(session, target);
            return Err(e);
        }
        let open = using.open();
        let closed = open.close_for_good(&target).await;
        let cdp = open.cdp.clone();

        drop(using);
        if closed.is_ok() {
            time::sleep(Self::SAVING).await;
        }
        self.end_forget(computer, &cdp, &target, closed).await
    }

    /// The end of a `forget` of `target`'s tab in the browser of `cdp`, whose
    /// close was `closed`, with the driver's lock again: unless that browser
    /// went, the tab is no longer to close. Keeps the sessions as they are
    /// now, and answers whether the tab is still to close, as the file of
    /// tabs then says: its browser went before it could have saved its
    /// session without it.
    async fn end_forget(
        &self,
        computer: &dyn Machine,
        cdp: &Arc<Cdp>,
        target: &TargetId,
        closed: Result<(), DriverError>,
    ) -> Result<Forgotten, DriverError> {
        let mut state = self.state.lock().await;
        let state = &mut *state;
        if let Some(open) = &mut state.open
            && Arc::ptr_eq(&open.cdp, cdp)
            && open.check().await
        {
            let forgotten = &mut open.sessions.forgotten;
            forgotten.retain(|(forgotten, _)| forgotten != target);
        }

        // Without sessions, which went with a browser that didn't answer as
        // it came back, the file stays as last written.
        let open = state.open.as_ref().map(|open| &open.sessions);
        let config = &self.config;
        let kept = match open.or(state.closed.as_ref()) {
            Some(sessions) =>
                Kept::keep(&mut state.kept, sessions, computer, config).await,
            None => Ok(()),
        };
        closed?;
        kept?;
        // As the file says, by which a browser's next attach or start closes
        // the tab.
        let mut forgotten = state.kept.iter().flat_map(|kept| &kept.forgotten);
        match forgotten.any(|tab| tab.target == *target) {
            true => Ok(Forgotten::ClosesAtStart),
            false => Ok(Forgotten::Closed),
        }
    }

    /// `result`, its failure for a call the browser didn't answer in time
    /// ended with the caller's way past a page that hangs ([`Words::hung`]),
    /// and for a tab that crashed with what may read its page
    /// ([`Words::read_large`]).
    fn worded<T>(
        &self,
        result: Result<T, DriverError>,
    ) -> Result<T, DriverError> {
        result.map_err(|error| match error {
            DriverError::Failed(why) if why == helpers::TIMED_OUT => {
                let hung = self.words.hung;
                DriverError::Failed(format!("{why}. {hung}"))
            }
            DriverError::Failed(why) if why == helpers::CRASHED => {
                let read_large = self.words.read_large;
                DriverError::Failed(format!("{why} {read_large}"))
            }
            error => error,
        })
    }

    /// The whole path on the computer of the file at `path`, which may
    /// start at the home directory, as `~/`.
    async fn file(
        computer: &dyn Machine,
        path: &str,
    ) -> Result<String, DriverError> {
        let script = r#"p=${1#"~/"}; [ -f "$p" ] && realpath -e -- "$p""#;
        helpers::path(computer, script, &[path])
            .await
            .ok_or_else(|| {
                let why = "There is no file at that path on your computer.";
                DriverError::Failed(why.to_owned())
            })
    }

    /// The browser, attached or started, for one call of `session`'s, once no
    /// person holds control of its tab or the screen.
    async fn using_for(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Using, DriverError> {
        let calling = Calling::new(&self.live, session);
        let mut said = false;
        let mut using =
            self.using_free(computer, session, &mut said, say).await?;
        using.calling = Some(calling);
        Ok(using)
    }

    /// The browser for one call of `session`'s that switches to or closes tab
    /// `number`, once no person holds control of the screen, or of the tab as
    /// any session's, and the tab, which no other session has from then on.
    async fn using_numbered(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        number: u32,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<(Using, TargetId), DriverError> {
        let calling = Calling::new(&self.live, session);
        let mut said = false;
        loop {
            let mut using =
                self.using_free(computer, session, &mut said, say).await?;
            let open = using.open();
            open.session_tab(session).await?;
            let target = open.numbered(number)?;
            if self.live.take_tab(session, &target) {
                using.calling = Some(calling);
                return Ok((using, target));
            }
            drop(using);
            let waiting = &self.config.waiting;
            self.live
                .until_tab_free(&target, waiting, &mut said, say)
                .await;
        }
    }

    /// The browser, attached or started, once no person holds control of
    /// `session`'s tab or the screen; `said` is whether the call said it
    /// waits.
    async fn using_free(
        &self,
        computer: &dyn Machine,
        session: Option<Session>,
        said: &mut bool,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Using, DriverError> {
        loop {
            let waiting = &self.config.waiting;
            self.live.until_free(session, waiting, said, say).await;
            let mut using = self.using(computer, say).await?;
            // A person may have taken control while the call waited.
            let Some(stale) = self.live.begin(session) else {
                continue;
            };
            // A person's input on the screen may have changed any tab's page.
            if stale {
                let tabs = using.open().tabs.values_mut();
                tabs.for_each(|tab| tab.refs.stale());
            }
            return Ok(using);
        }
    }

    /// The browser, attached or started, for one call.
    async fn using(
        &self,
        computer: &dyn Machine,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Using, DriverError> {
        let state = self.state.clone().lock_owned().await;
        self.using_locked(state, computer, say).await
    }

    /// The browser, attached or started, with the driver's lock, `state`.
    async fn using_locked(
        &self,
        mut state: OwnedMutexGuard<State>,
        computer: &dyn Machine,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Using, DriverError> {
        self.attach(&mut state, computer).await?;
        if state.open.is_none() {
            let open = self.connect(computer, say).await?;
            self.opened(&mut state, computer, open, false).await?;
        }
        Ok(self.use_open(state))
    }

    /// The browser in `state`, the driver's lock, if it still answers, or
    /// else the one that runs, attached. Without a browser there, the
    /// sessions are left in `state.closed`, for its next start to restore.
    async fn attach(
        &self,
        state: &mut State,
        computer: &dyn Machine,
    ) -> Result<(), DriverError> {
        if let Some(closer) = state.closer.take() {
            closer.abort();
        }
        // Which tab each session uses outlives the connection, and the browser
        // too: its next start restores its tabs, under new targets.
        if let Some(open) = &mut state.open
            && !open.check().await
        {
            state.closed = state.open.take().map(|open| open.sessions);
        }
        if state.open.is_some() {
            return Ok(());
        }
        // A driver new to the browser, as after the computer slept, takes the
        // sessions it kept.
        if state.closed.is_none() {
            state.closed =
                Kept::read(computer, &self.config).await.map(Kept::sessions);
        }
        let Some(endpoint) = Endpoint::read(computer, &self.config).await
        else {
            return Ok(());
        };
        let Ok(open) = self.connect_to(computer, &endpoint).await else {
            return Ok(());
        };
        self.opened(state, computer, open, true).await
    }

    /// Makes `open`, a browser just attached to or started, `state`'s, once
    /// the sessions of `state.closed` have their tabs back: by their targets,
    /// from the browser that ran on, if `attached` ([`Open::adopt`]), or else
    /// by their addresses ([`Open::restore`]). Then keeps the sessions as they
    /// are at once: a caller may not keep, as the live view's start doesn't.
    async fn opened(
        &self,
        state: &mut State,
        computer: &dyn Machine,
        mut open: Open,
        attached: bool,
    ) -> Result<(), DriverError> {
        if let Some(sessions) = state.closed.take() {
            match attached {
                true => open.adopt(sessions).await?,
                false => open.restore(sessions).await?,
            }
            let (kept, config) = (&mut state.kept, &self.config);
            if let Err(e) =
                Kept::keep(kept, &open.sessions, computer, config).await
            {
                tracing::debug!("Couldn't keep the chats' tabs: {e}");
            }
        }
        state.open = Some(open);
        Ok(())
    }

    /// Starts the browser, and connects to it.
    async fn connect(
        &self,
        computer: &dyn Machine,
        say: &mut (dyn FnMut(&str) + Send),
    ) -> Result<Open, DriverError> {
        say("Starting the browser\n");
        let endpoint = self.start(computer).await?;
        let open = self.connect_to(computer, &endpoint).await;
        open.map_err(|e| {
            let why = format!("The browser started, but didn't answer: {e}");
            DriverError::Failed(why)
        })
    }

    /// Connects to the browser at `endpoint`.
    async fn connect_to(
        &self,
        computer: &dyn Machine,
        endpoint: &Endpoint,
    ) -> Result<Open, String> {
        let (config, live) = (self.config.clone(), self.live.clone());
        Open::connect(computer, endpoint, config, self.words, live).await
    }

    /// One call's use of the browser open in `state`, the driver's lock, once
    /// the tabs a person's click opened are their sessions'.
    fn use_open(&self, mut state: OwnedMutexGuard<State>) -> Using {
        if let Some(open) = &mut state.open {
            for (session, target) in self.live.take_opened(&open.cdp) {
                open.sessions.give(session, target);
            }
        }
        Using {
            state,
            shared: self.state.clone(),
            calling: None,
        }
    }

    /// Forgets `session`'s tab among `state.closed`, the sessions of the
    /// browser that isn't there, for its next attach or start to close
    /// ([`Sessions::forgotten`]), and keeps them so.
    async fn forget_closed(
        &self,
        state: &mut State,
        computer: &dyn Machine,
        session: Option<Session>,
    ) -> Result<Forgotten, DriverError> {
        let Some(sessions) = &mut state.closed else {
            return Ok(Forgotten::NoTab);
        };
        let forgotten = match sessions.forget(session) {
            Some(_) => Forgotten::ClosesAtStart,
            None => Forgotten::NoTab,
        };
        Kept::keep(&mut state.kept, sessions, computer, &self.config).await?;
        Ok(forgotten)
    }

    /// Starts the browser, and reads where its DevTools are.
    async fn start(
        &self,
        computer: &dyn Machine,
    ) -> Result<Endpoint, DriverError> {
        let tries = (Self::START_SECS * 10).to_string();
        let dir = self.config.dir.as_str();
        let script = ["sh", "-c", Self::START, "sh", dir, tries.as_str()];
        let command = [self.config.command.as_str()];
        let argv = script.iter().chain(&command).chain(Self::FLAGS);
        let exec = Exec {
            argv: argv.map(|arg| (*arg).to_owned()).collect(),
            env: vec![("DISPLAY".to_owned(), self.config.display.clone())],
            timeout: Some(Duration::from_secs(Self::START_SECS + 10)),
            ..Exec::default()
        };
        let ExecOutput {
            stdout,
            stderr,
            status,
        } = computer.exec(exec).await?;
        let command = &self.config.command;
        match status {
            Some(ExitStatus::Code(0)) => {
                let stdout = String::from_utf8_lossy(&stdout);
                Endpoint::parse(&stdout).ok_or_else(|| {
                    let why = "The browser didn't say where its DevTools are";
                    DriverError::Failed(why.to_owned())
                })
            }
            Some(ExitStatus::Code(127)) => Err(DriverError::Failed(format!(
                "The browser, {command}, isn't installed on this computer"
            ))),
            _ => {
                let log = String::from_utf8_lossy(&stderr);
                let log = helpers::tail(log.trim(), 2000);
                Err(DriverError::Failed(format!(
                    "The browser didn't start. Its log ends:\n{log}"
                )))
            }
        }
    }

    /// Closes the browser once `idle` has passed since the last call, the
    /// live view's last use and the end of a hold of the screen, unless a
    /// call takes it first.
    async fn close_when_idle(
        state: Arc<AsyncMutex<State>>,
        live: Arc<Live>,
        idle: Duration,
    ) {
        // An idle past what an `Instant` reaches never comes.
        let Some(mut at) = Instant::now().checked_add(idle) else {
            return;
        };
        loop {
            time::sleep_until(at).await;
            match live.used().map(|used| used.checked_add(idle)) {
                Some(None) => return,
                Some(Some(until)) if until > at => at = until,
                _ => break,
            }
        }
        let mut state = state.lock().await;
        if let Some(open) = state.open.take() {
            // As a person closes it, which saves its session, without the tabs
            // it closed: they are no longer to close.
            let closed = open.cdp.call(None, &browser::Close {}).await;
            let mut sessions = open.sessions;
            if closed.is_ok() {
                sessions.forgotten.clear();
            }
            state.closed = Some(sessions);
        }
    }
}

impl Config {
    /// The browser's `DevToolsActivePort`, in its profile.
    fn port_file(&self) -> String {
        format!("{}/browser/DevToolsActivePort", self.dir)
    }

    /// The browser's log.
    fn log(&self) -> String {
        format!("{}/browser.log", self.dir)
    }
}

impl Words {
    /// lexe.bot's agent's tools, whose words [`Driver::new`] uses.
    pub const LEXEBOT: Self = Self {
        choose: "browser_choose",
        close: "browser_tabs",
        hung: "If the page hangs, closing its tab with browser_tabs and \
               opening it again with browser_open may get past it.",
        key: "browser_key",
        open: "browser_open",
        read: "browser_read",
        read_large: "read_page may read it.",
        read_pdf: "The shell can download it, with `curl -LO <url>`, for \
                   pdftotext to read.",
        session: "chat",
        switch: "browser_tabs",
        tabs: "browser_tabs",
    };

    /// What a session without a tab is told.
    fn no_tab(&self) -> DriverError {
        let Self {
            open,
            session,
            switch,
            ..
        } = self;
        DriverError::Failed(format!(
            "This {session} has no tab in the browser: open a page with \
             {open}, or pick a tab with {switch}. The browser keeps a few \
             tabs, closing those unused longest."
        ))
    }

    /// What a tab number that numbers no tab is told.
    fn no_such_tab(&self, number: u32) -> DriverError {
        let tabs = self.tabs;
        let why = format!("There is no tab {number}: {tabs} lists the tabs.");
        DriverError::Failed(why)
    }

    /// What a read of a PDF is told.
    fn pdf(&self) -> DriverError {
        let Self { read, read_pdf, .. } = self;
        DriverError::Failed(format!(
            "The page is a PDF, which {read} doesn't read. {read_pdf}"
        ))
    }

    /// What a read of a page too large to read is told.
    fn too_large(&self) -> DriverError {
        let read_large = self.read_large;
        DriverError::Failed(format!(
            "The page is too large for the browser tools to read. \
             {read_large}"
        ))
    }

    /// What a click is told that would miss its thing at every point.
    pub(super) fn unreached(&self) -> DriverError {
        let key = self.key;
        DriverError::Failed(format!(
            "Could not find a point of it to click, so it wasn't clicked. \
             {key} may reach it with Tab, then Enter."
        ))
    }

    /// Why a list can't be typed into.
    pub(super) fn a_list(&self) -> String {
        let choose = self.choose;
        format!("It is a list: choose from it with {choose}.")
    }

    /// What a secret is told that would go into a field past
    /// [`Refs::MAX_SECRETS`].
    pub(super) fn too_many_secrets(&self) -> DriverError {
        let close = self.close;
        DriverError::Failed(format!(
            "This tab hides as many fields that secrets went into as it \
             can, so the secret wasn't typed: close the tab with {close}, \
             then open the page anew."
        ))
    }
}

impl fmt::Debug for DriverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Computer(error) =>
                f.debug_tuple("Computer").field(error).finish(),
            Self::Failed(why) => f.debug_tuple("Failed").field(why).finish(),
            Self::Refused { why, named, .. } => f
                .debug_struct("Refused")
                .field("why", why)
                .field("named", named)
                .finish_non_exhaustive(),
        }
    }
}

impl Session {
    /// The most bytes of a session.
    pub(crate) const MAX_LEN: usize = SESSION_LEN;

    /// The session of `bytes`, unless they are more than `Self::MAX_LEN`.
    pub fn new(bytes: &[u8]) -> Result<Self, DriverError> {
        let mut session = Self {
            len: 0,
            bytes: [0; SESSION_LEN],
        };
        let len = bytes.len();
        let Some(into) = session.bytes.get_mut(..len) else {
            let max = Self::MAX_LEN;
            return Err(DriverError::Failed(format!(
                "A session is at most {max} bytes, not {len}"
            )));
        };
        into.copy_from_slice(bytes);
        // At most `MAX_LEN`, so whole as a `u8`.
        session.len = len as u8;
        Ok(session)
    }

    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Session({})", hex::display(self.as_bytes()))
    }
}

/// As lowercase hex.
impl Serialize for Session {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&hex::encode(self.as_bytes()))
    }
}

impl<'de> Deserialize<'de> for Session {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = hex::decode(&text).map_err(de::Error::custom)?;
        Self::new(&bytes).map_err(de::Error::custom)
    }
}

impl Open {
    /// The most frames of a page read, the main frame's among them.
    const MAX_FRAMES: usize = 20;
    /// The most fields of a frame checked for a password's.
    const MAX_FIELDS: usize = 50;
    /// The most DOM nodes a session's renderer may hold, of all its
    /// documents, for its page to be asked for its tree. The browser
    /// builds a tree whole before any bound of ours can refuse it, in
    /// memory and time that grow with the nodes: for the HTML standard's
    /// 763,488, over 2.6 GB and 20 s in Chromium 155, enough to crash its
    /// tab. The bound is the round number nearest half that count; the
    /// heaviest of six ordinary heavy pages measured held 35,100. A page
    /// that hides its nodes from the count is asked as before, and if its
    /// tree then crashes the tab, the read fails at once
    /// ([`helpers::CRASHED`]).
    const MAX_NODES: u64 = 400_000;
    /// How often [`Self::close_for_good`] asks whether the browser still
    /// lists a tab it closed.
    const CLOSE_POLL: Duration = Duration::from_millis(100);
    /// How often [`Self::restored`] lists the tabs while the browser
    /// restores them.
    const RESTORE_POLL: Duration = Duration::from_millis(100);
    /// How often [`Self::attach_tab`] tries again to attach to a tab whose
    /// page has no process.
    const RELOAD_POLL: Duration = Duration::from_millis(250);

    /// Connects to the browser at `endpoint`, as `config` says.
    async fn connect(
        computer: &dyn Machine,
        endpoint: &Endpoint,
        config: Arc<Config>,
        words: Words,
        live: Arc<Live>,
    ) -> Result<Self, String> {
        let port = endpoint.port;
        let stream = computer.connect(port).await.map_err(|e| e.to_string())?;
        let cdp = Cdp::open(stream, port, &endpoint.path, config.max_read)
            .await
            .map_err(|e| e.to_string())?;
        let cdp = Arc::new(cdp);
        let script = "mkdir -p Downloads && cd Downloads && pwd";
        let folder = helpers::path(computer, script, &[]).await;
        let folder = folder.ok_or("No Downloads folder")?;
        let downloading = Downloading::watch(&cdp, folder)
            .await
            .map_err(|e| e.to_string())?;
        // For the tabs a page opens.
        let discover = target::SetDiscoverTargets { discover: true };
        cdp.call(None, &discover).await.map_err(|e| e.to_string())?;
        Ok(Self {
            cdp,
            tabs: HashMap::new(),
            closed: HashMap::new(),
            sessions: Sessions::default(),
            downloading,
            config,
            words,
            live,
        })
    }

    /// Whether the browser still answers.
    async fn check(&mut self) -> bool {
        !self.cdp.is_closed()
            && self.cdp.call(None, &target::GetTargets {}).await.is_ok()
    }

    /// `session`'s tab, attached, unless it has none. Closes the tabs past
    /// [`Config::max_tabs`] first, but for it.
    async fn session_tab(
        &mut self,
        session: Option<Session>,
    ) -> Result<Option<TargetId>, DriverError> {
        self.tab_list().await?;
        let target = self.sessions.in_use.get(&session).cloned();
        self.bound(target.as_ref()).await?;
        let Some(target) = target else {
            return Ok(None);
        };
        self.use_tab(&target).await?;
        if self.live.take_touched(session) {
            self.tab(&target)?.refs.stale();
        }
        Ok(Some(target))
    }

    /// A tab for `session`, which has none: a blank tab no session uses, or
    /// else a new one.
    async fn new_tab(
        &mut self,
        session: Option<Session>,
    ) -> Result<TargetId, DriverError> {
        let tabs = self.tab_list().await?;
        let used = self.sessions.in_use.values().collect::<HashSet<_>>();
        let blank = tabs.into_iter().find(|(_, info)| {
            !used.contains(&info.target_id) && helpers::is_blank(&info.url)
        });
        let target = match blank {
            Some((_, info)) => info.target_id,
            None => self.blank_tab().await?,
        };
        self.sessions.in_use.insert(session, target.clone());
        self.bound(Some(&target)).await?;
        self.use_tab(&target).await?;
        Ok(target)
    }

    /// Gives each session of `before`, the sessions of this browser as it ran
    /// on, its tab back, and closes each tab it forgot that the browser lists
    /// ([`Sessions::forgotten`]). The kept file can name any target
    /// ([`Kept`]), so only a tab of the browser's at a web address, as
    /// `browser_open` opens, or a blank one is given back.
    async fn adopt(&mut self, mut before: Sessions) -> Result<(), DriverError> {
        let forgotten = mem::take(&mut before.forgotten);
        self.sessions = before;
        let tabs = self.tab_list().await?;
        let fit = tabs.iter().filter(|(_, info)| {
            helpers::is_web(&info.url) || helpers::is_blank(&info.url)
        });
        let fit = fit.map(|(_, info)| &info.target_id);
        let fit = fit.collect::<HashSet<_>>();
        self.sessions
            .in_use
            .retain(|_, target| fit.contains(target));

        let listed = tabs.iter().map(|(_, info)| &info.target_id);
        let listed = listed.collect::<HashSet<_>>();
        for (target, _) in forgotten {
            // Tried once: a tab the browser won't close is no session's.
            if listed.contains(&target) {
                let _ = self.close_for_good(&target).await;
            }
        }
        Ok(())
    }

    /// Gives each session of `before`, the sessions of a browser that has since
    /// closed, the tab restored from its own, with its number: the first
    /// not yet given whose page is at the same address. Then closes, for each
    /// tab it forgot ([`Sessions::forgotten`]), the first restored tab left
    /// at that address. A browser just started answers before it lists the
    /// tabs it restored, so it first waits until each of those addresses has
    /// a tab of its own, for [`Driver::RESTORING`] at most
    /// ([`Self::restored`]).
    async fn restore(&mut self, before: Sessions) -> Result<(), DriverError> {
        // The tabs not restored are numbered after `before`'s, which the
        // restored tabs keep.
        self.sessions.last = self.sessions.last.max(before.last);
        // The sessions' tabs' addresses, then those of the tabs to close.
        let in_use = before.in_use.values();
        let kept = in_use.filter_map(|target| before.known.get(target));
        let kept = kept.map(|known| known.url.as_str());
        let forgotten = before.forgotten.iter().map(|(_, url)| url.as_str());
        let urls = kept.chain(forgotten).collect::<Vec<_>>();
        let tabs = self.restored(&urls).await?;
        let mut left =
            tabs.into_iter().map(|(_, info)| info).collect::<Vec<_>>();
        // The first tab left whose page is at `url`, unless it is empty.
        let mut take = |url: &str| {
            let at = left
                .iter()
                .position(|info| !url.is_empty() && info.url == url)?;
            Some(left.remove(at).target_id)
        };
        for (session, target) in before.in_use {
            let Some(was) = before.known.get(&target) else {
                continue;
            };
            let Some(restored) = take(&was.url) else {
                continue;
            };
            if let Some(known) = self.sessions.known.get_mut(&restored) {
                known.number = was.number;
            }
            self.sessions.in_use.insert(session, restored);
        }

        let forgotten = before.forgotten.iter();
        for target in forgotten.filter_map(|(_, url)| take(url)) {
            // Tried once: a tab the browser won't close is no session's.
            let _ = self.close_for_good(&target).await;
        }
        Ok(())
    }

    /// The browser's tabs, as [`Self::tab_list`] answers them, once each of
    /// `urls` but the empty ones has a tab of its own at it
    /// ([`helpers::all_listed`]), or [`Driver::RESTORING`] after the first
    /// list. With none to find, the first list.
    async fn restored(
        &mut self,
        urls: &[&str],
    ) -> Result<Vec<(u32, TargetInfo)>, DriverError> {
        let until = Instant::now() + Driver::RESTORING;
        loop {
            let tabs = self.tab_list().await?;
            let listed = tabs.iter().map(|(_, info)| info.url.as_str());
            let now = Instant::now();
            if helpers::all_listed(urls, listed) || now >= until {
                return Ok(tabs);
            }
            time::sleep_until(until.min(now + Self::RESTORE_POLL)).await;
        }
    }

    /// The browser's tabs, by number, each numbered as it is first seen.
    /// Forgets the tabs that went.
    async fn tab_list(
        &mut self,
    ) -> Result<Vec<(u32, TargetInfo)>, DriverError> {
        let targets = self.cdp.call(None, &target::GetTargets {}).await;
        let targets = targets.map_err(helpers::failed)?.target_infos;
        // A tab closed is left out while the browser lists it, for a while.
        self.closed.retain(|closed, at| {
            at.elapsed() < Driver::CLOSING
                && targets.iter().any(|info| &info.target_id == closed)
        });
        let tabs = targets.into_iter().filter(|info| {
            info.kind == "page" && !self.closed.contains_key(&info.target_id)
        });
        let tabs = tabs.collect::<Vec<_>>();

        let live = tabs.iter().map(|info| &info.target_id);
        let live = live.collect::<HashSet<_>>();
        self.tabs.retain(|target, _| live.contains(target));
        let sessions = &mut self.sessions;
        sessions.in_use.retain(|_, target| live.contains(target));
        sessions.known.retain(|target, _| live.contains(target));

        let mut tabs = tabs
            .into_iter()
            .map(|info| {
                let target = info.target_id.clone();
                let known = sessions.known.entry(target).or_insert_with(|| {
                    sessions.last += 1;
                    Known {
                        number: sessions.last,
                        url: String::new(),
                        used: None,
                    }
                });
                known.url.clone_from(&info.url);
                (known.number, info)
            })
            .collect::<Vec<_>>();
        tabs.sort_by_key(|(number, _)| *number);
        Ok(tabs)
    }

    /// The tabs, by number, and which are in use, as `session` sees them.
    async fn listed(
        &mut self,
        session: Option<Session>,
    ) -> Result<Vec<Listed>, DriverError> {
        let here = self.sessions.in_use.get(&session).cloned();
        let elsewhere = self.sessions.in_use.values().cloned();
        let elsewhere = elsewhere.collect::<HashSet<_>>();
        let tabs = self.tab_list().await?;
        let listed = tabs.into_iter().map(|(number, info)| {
            let in_use = match &info.target_id {
                target if Some(target) == here.as_ref() => Some(InUse::Here),
                target if elsewhere.contains(target) => Some(InUse::Elsewhere),
                _ => None,
            };
            Listed {
                number,
                title: info.title,
                url: info.url,
                in_use,
            }
        });
        Ok(listed.collect())
    }

    /// The tab numbered `number`.
    fn numbered(&self, number: u32) -> Result<TargetId, DriverError> {
        let mut known = self.sessions.known.iter();
        let found = known.find(|(_, known)| known.number == number);
        found
            .map(|(target, _)| target.clone())
            .ok_or_else(|| self.words.no_such_tab(number))
    }

    /// Brings `target`'s tab to the front, as a call now uses it, and
    /// attaches to it, unless it is. The front first: the browser loads a tab
    /// it restored behind another only once it is in front, or a while after
    /// it starts, and until then the tab can't be attached
    /// ([`Self::attach_tab`]). A tab that still answers as crashed is closed,
    /// as nothing can be done with it, so that its session's next call opens
    /// a tab anew.
    async fn use_tab(&mut self, target: &TargetId) -> Result<(), DriverError> {
        // So that the desktop shows the page a call acts on.
        let front = target::ActivateTarget {
            target_id: target.clone(),
        };
        let _ = self.cdp.call(None, &front).await;
        if !self.tabs.contains_key(target) {
            let attached = self.attach_tab(target).await;
            if let Err(CdpError::Crashed(_)) = attached {
                let _ = self.close_for_good(target).await;
            }
            let tab = attached.map_err(helpers::failed)?;
            self.tabs.insert(target.clone(), tab);
        }
        if let Some(known) = self.sessions.known.get_mut(target) {
            known.used = Some(Instant::now());
        }
        self.publish();
        Ok(())
    }

    /// `target`'s tab, attached. A tab whose page has no process answers its
    /// attach as one that crashed: one that did, one the browser restored
    /// behind another and hasn't loaded yet, or one it unloaded to save
    /// memory. In front, the browser loads such a tab, unless it crashed, so
    /// the attach is tried again, for [`Driver::RELOADING`] at most, before
    /// the tab is called crashed, and [`Self::use_tab`] closes it.
    async fn attach_tab(&self, target: &TargetId) -> Result<Tab, CdpError> {
        let until = Instant::now() + Driver::RELOADING;
        loop {
            match Tab::attach(&self.cdp, target, self.words).await {
                Err(CdpError::Crashed(_)) if Instant::now() < until =>
                    time::sleep(Self::RELOAD_POLL).await,
                attached => return attached,
            }
        }
    }

    /// Publishes the tab each session uses to the live view.
    fn publish(&self) {
        self.live.publish(&self.cdp, &self.sessions.in_use);
    }

    /// Closes the tabs unused longest, those no call has used first, and of
    /// those, the ones no session uses first, until there are
    /// [`Config::max_tabs`] at most, but for `keep` and those a person holds
    /// control of.
    async fn bound(
        &mut self,
        keep: Option<&TargetId>,
    ) -> Result<(), DriverError> {
        let tabs = self.tab_list().await?;
        let over = tabs.len().saturating_sub(self.config.max_tabs);
        if over == 0 {
            return Ok(());
        }
        let in_use = self.sessions.in_use.values().collect::<HashSet<_>>();
        let mut unused = tabs
            .into_iter()
            .filter(|(_, info)| {
                let target = &info.target_id;
                Some(target) != keep && !self.live.is_held(target)
            })
            .map(|(number, info)| {
                let target = info.target_id;
                let used = self.sessions.known.get(&target);
                let used = used.and_then(|known| known.used);
                (used, in_use.contains(&target), number, target)
            })
            .collect::<Vec<_>>();
        unused.sort_by_key(|&(used, in_use, number, _)| (used, in_use, number));
        for (.., target) in unused.into_iter().take(over) {
            self.close_tab(&target).await;
        }
        Ok(())
    }

    /// Closes `target`'s tab, and forgets it, though the browser may list it
    /// a while longer ([`Open::closed`]). Answers whether the browser closed
    /// it.
    async fn close_tab(&mut self, target: &TargetId) -> bool {
        let close = target::CloseTarget {
            target_id: target.clone(),
        };
        let closed = self.cdp.call(None, &close).await;
        let closed = closed.is_ok_and(|closed| closed.success != Some(false));
        if closed {
            self.closed.insert(target.clone(), Instant::now());
        }
        self.tabs.remove(target);
        self.sessions.in_use.retain(|_, used| used != target);
        self.sessions.known.remove(target);
        closed
    }

    /// Closes `target`'s tab, as [`Self::close_tab`] does, and waits for the
    /// browser to list it no more, for [`Driver::CLOSING`] at most. The
    /// browser's last tab is first given a blank tab beside it, as the
    /// browser would exit with it.
    async fn close_for_good(
        &mut self,
        target: &TargetId,
    ) -> Result<(), DriverError> {
        let tabs = self.tab_list().await?;
        if let [(_, only)] = tabs.as_slice()
            && only.target_id == *target
        {
            self.blank_tab().await?;
        }
        let until = Instant::now() + Driver::CLOSING;
        if self.close_tab(target).await {
            loop {
                let targets = self.cdp.call(None, &target::GetTargets {}).await;
                let targets = targets.map_err(helpers::failed)?.target_infos;
                if !targets.iter().any(|info| info.target_id == *target) {
                    return Ok(());
                }
                let now = Instant::now();
                if now >= until {
                    break;
                }
                time::sleep_until(until.min(now + Self::CLOSE_POLL)).await;
            }
        }
        let why = "The browser didn't close the tab.";
        Err(DriverError::Failed(why.to_owned()))
    }

    /// A new blank tab.
    async fn blank_tab(&self) -> Result<TargetId, DriverError> {
        let blank = target::CreateTarget {
            url: "about:blank".to_owned(),
        };
        let created = self.cdp.call(None, &blank).await;
        Ok(created.map_err(helpers::failed)?.target_id)
    }

    /// `target`'s tab, attached.
    fn tab(&mut self, target: &TargetId) -> Result<&mut Tab, DriverError> {
        self.tabs.get_mut(target).ok_or_else(|| self.words.no_tab())
    }

    /// Fails at once, as [`helpers::CRASHED`], if `session`'s target
    /// crashed: it answers no call to its page until it goes elsewhere, so
    /// each such call would wait out [`Cdp::TIMEOUT`]. Asked before each
    /// call that would.
    fn unless_crashed(
        cdp: &Cdp,
        session: &SessionId,
    ) -> Result<(), DriverError> {
        match cdp.is_crashed(session) {
            true => Err(DriverError::Failed(helpers::CRASHED.to_owned())),
            false => Ok(()),
        }
    }

    /// Goes to `url` in `target`'s tab, and waits for the page to settle.
    /// A download's address leaves the page as it was, and its file in the
    /// Downloads folder.
    async fn go(
        &mut self,
        computer: &dyn Machine,
        target: &TargetId,
        url: &Url,
    ) -> Result<Outcome, DriverError> {
        let tab = self.tab(target)?;
        tab.settled = true;
        let session = tab.session.clone();
        let mut events = self.cdp.events();
        let mut taking = self.downloading.take(&self.cdp).await?;
        let navigate = page::Navigate {
            url: url.to_string(),
        };
        let navigated = self
            .cdp
            .call(Some(&session), &navigate)
            .await
            .map_err(helpers::failed)?;
        let give_up = Instant::now() + Driver::LOAD;
        if navigated.is_download {
            taking.wait(give_up).await;
            let happened = Happened {
                dialogs: self.tab(target)?.take_dialogs(),
                downloads: taking.finish(computer).await,
            };
            return Ok(Outcome {
                did: None,
                shown: Shown::Nothing,
                happened,
            });
        }
        if let Some(error) = navigated.error_text {
            let why = format!("The page didn't load: {error}");
            return Err(DriverError::Failed(why));
        }

        let loading = match &navigated.loader_id {
            Some(loader) =>
                !Self::settle(&mut events, &session, loader, give_up).await,
            // Within the document, which has loaded.
            None => false,
        };
        let (loaded, mut happened) = self.look(target, loading).await?;
        happened.downloads = taking.finish(computer).await;
        Ok(Outcome {
            did: None,
            shown: Shown::Page {
                loaded,
                new_tab: None,
            },
            happened,
        })
    }

    /// Waits for the page in `target`'s tab to settle, as [`Self::go`]
    /// does, if no call has since the tab was attached. The browser restores
    /// its tabs as it starts, so a call just after may come before their
    /// pages. Answers whether it is still loading.
    async fn arrive(&mut self, target: &TargetId) -> Result<bool, DriverError> {
        let tab = self.tab(target)?;
        if tab.settled {
            return Ok(false);
        }
        let session = tab.session.clone();
        // A blank tab, or one of the browser's own pages, has none to come.
        let known = self.sessions.known.get(target);
        let url = known.map(|known| known.url.clone()).unwrap_or_default();
        if !helpers::is_web(&url) {
            return Ok(false);
        }

        Self::unless_crashed(&self.cdp, &session)?;
        let failed = helpers::failed;
        let on = Some(&session);
        let give_up = Instant::now() + Driver::LOAD;
        let mut events = self.cdp.events();
        let lifecycle = page::SetLifecycleEventsEnabled { enabled: true };
        self.cdp.call(on, &lifecycle).await.map_err(failed)?;
        // A blank frame under a web address means that its page hasn't
        // begun, and may never begin, so the tab goes there again.
        let tree = self.cdp.call(on, &page::GetFrameTree {}).await;
        if helpers::is_blank(&tree.map_err(failed)?.frame_tree.frame.url) {
            let navigate = page::Navigate { url };
            let navigated = self.cdp.call(on, &navigate);
            let _ = time::timeout_at(give_up, navigated).await;
        }
        let loaded = self.settle_tab(&mut events, target, give_up).await?;
        Ok(!loaded)
    }

    /// The page in `target`'s tab ([`Self::read`]), and the dialogs it
    /// opened since a call last took them.
    async fn look(
        &mut self,
        target: &TargetId,
        loading: bool,
    ) -> Result<(Loaded, Happened), DriverError> {
        let loaded = self.read(target, loading).await?;
        let happened = Happened {
            dialogs: self.tab(target)?.take_dialogs(),
            downloads: Downloads::default(),
        };
        Ok((loaded, happened))
    }

    /// The page in `target`'s tab: its main frame, its frames of the same
    /// process, at any depth, and its frames of other processes, with
    /// theirs. Each frame's tree is made lines before the next is fetched,
    /// and the trees come to [`Config::max_read`] bytes at most: a frame
    /// past it or whose process holds too many nodes ([`Self::MAX_NODES`]),
    /// or left unread as the connection ended or its process crashed,
    /// shows as a line that says so, and a main frame too large either way
    /// fails the read, as does the tab's crash.
    async fn read(
        &mut self,
        target: &TargetId,
        loading: bool,
    ) -> Result<Loaded, DriverError> {
        let failed = helpers::failed;
        let cdp = &self.cdp;
        let tab = self
            .tabs
            .get_mut(target)
            .ok_or_else(|| self.words.no_tab())?;
        Self::unless_crashed(cdp, &tab.session)?;
        let on = Some(&tab.session);
        let info = target::GetTargetInfo {
            target_id: tab.target.clone(),
        };
        let info = cdp.call(None, &info).await.map_err(failed)?;
        let (url, title) = (info.target_info.url, info.target_info.title);
        if let Some(known) = self.sessions.known.get_mut(target) {
            known.url.clone_from(&url);
        }
        let tree = cdp.call(on, &page::GetFrameTree {}).await;
        let tree = tree.map_err(failed)?.frame_tree;
        if tree.frame.mime_type == "application/pdf" {
            return Err(self.words.pdf());
        }
        tab.refs.keep_for(&tree.frame.loader_id);

        let mut left = self.config.max_read;
        let main = Self::frame(cdp, &tab.session, None, None, left).await;
        let (main, bytes) = main.map_err(|error| match error {
            CdpError::TooLarge(_) => self.words.too_large(),
            error => failed(error),
        })?;
        left -= bytes;
        let mut frames = vec![FrameText::new(&main, &url, &mut tab.refs)];
        // So that one frame's tree is held at a time.
        drop(main);

        let others = Self::frames_of(tab, &tree);
        // Their `iframe`s first, so that a frame left unread, as after one
        // too large ended the connection, still shows under its own.
        let mut owned = Vec::new();
        for (session, id, in_tab) in
            others.into_iter().take(Self::MAX_FRAMES - 1)
        {
            Self::unless_crashed(cdp, &tab.session)?;
            // Frames that go as they are read are left out.
            let owner = dom::GetFrameOwner { frame_id: in_tab };
            let Ok(owner) = cdp.call(on, &owner).await else {
                continue;
            };
            let owner = (tab.session.clone(), owner.backend_node_id);
            owned.push((session, id, owner));
        }
        for (session, id, owner) in owned {
            if Self::unless_crashed(cdp, &session).is_err() {
                frames.push(FrameText::unread(owner));
                continue;
            }
            let frame =
                Self::frame(cdp, &session, id, Some(owner.clone()), left);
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
        // No partial page of a tab that crashed as it was read.
        Self::unless_crashed(cdp, &tab.session)?;

        let text = Text::new(frames);
        tab.last = text.view(View::Full);
        Ok(Loaded {
            url,
            title,
            loading,
            text,
        })
    }

    /// The frames of `tab`, whose frame tree is `tree`, but its main frame:
    /// each one's session, its id there unless it is the session's main
    /// frame, and its id in the tab's session.
    fn frames_of(
        tab: &Tab,
        tree: &page::FrameTree,
    ) -> Vec<(SessionId, Option<page::FrameId>, page::FrameId)> {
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
        others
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
        let (tree, bytes) = Self::tree(cdp, session, id, max_bytes).await?;
        let passwords = Self::passwords(cdp, session, &tree.nodes).await;
        let frame = Frame {
            session: session.clone(),
            nodes: tree.nodes,
            owner,
            passwords,
        };
        Ok((frame, bytes))
    }

    /// The accessibility tree of frame `id` of `session`'s target, or of
    /// its main frame, and its size in bytes as the browser sent it, which
    /// is at most `max_bytes`.
    async fn tree(
        cdp: &Cdp,
        session: &SessionId,
        id: Option<page::FrameId>,
        max_bytes: usize,
    ) -> Result<(accessibility::Tree, usize), CdpError> {
        // Before a session's first tree in a read, its main frame's: one of
        // too many nodes is too large to read.
        if id.is_none() && Self::too_many_nodes(cdp, session).await? {
            let tree = accessibility::GetFullAxTree::METHOD;
            return Err(CdpError::TooLarge(tree));
        }
        let tree = accessibility::GetFullAxTree { frame_id: id };
        cdp.call_within(Some(session), &tree, max_bytes).await
    }

    /// Whether `session`'s renderer holds over [`Self::MAX_NODES`] DOM
    /// nodes. A count refused or unreadable is taken as under.
    async fn too_many_nodes(
        cdp: &Cdp,
        session: &SessionId,
    ) -> Result<bool, CdpError> {
        let counters = cdp.call(Some(session), &memory::GetDomCounters {});
        match counters.await {
            Ok(counters) => Ok(counters.nodes > Self::MAX_NODES),
            Err(CdpError::Refused { .. } | CdpError::Unreadable { .. }) =>
                Ok(false),
            Err(error) => Err(error),
        }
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
            // A crash fails the read ([`Self::read`]).
            if Self::unless_crashed(cdp, session).is_err() {
                break;
            }
            let describe = dom::DescribeNode {
                backend_node_id: id,
            };
            let Ok(described) = cdp.call(Some(session), &describe).await else {
                continue;
            };
            if helpers::is_password(&described.node.attributes) {
                passwords.insert(id);
            }
        }
        passwords
    }

    /// Waits for `loader`'s document to load, until `give_up` at most, then
    /// to go quiet, for [`Driver::QUIET`] at most, or until its tab
    /// crashes. Answers whether it loaded.
    async fn settle(
        events: &mut Events,
        session: &SessionId,
        loader: &page::LoaderId,
        give_up: Instant,
    ) -> bool {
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
            let on = Some(session);
            if event.parse::<inspector::TargetCrashed>(on).is_some() {
                return false;
            }
            let Some(step) = event.parse::<page::LifecycleEvent>(on) else {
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

    /// Waits for the page of `target`'s tab to load, until `give_up`, then
    /// to go quiet, for [`Driver::QUIET`] at most, or until the tab crashes.
    /// `events` began before the tab's lifecycle events were last enabled,
    /// which replays those of its page so far. A tab a page opens, or one
    /// the browser restores, shows a blank page before its own, so a blank
    /// page's load isn't the end. Answers whether it loaded.
    async fn settle_tab(
        &mut self,
        events: &mut Events,
        target: &TargetId,
        give_up: Instant,
    ) -> Result<bool, DriverError> {
        let tab = self.tab(target)?;
        tab.settled = true;
        let session = tab.session.clone();
        let tree = self.cdp.call(Some(&session), &page::GetFrameTree {});
        let frame = tree.await.map_err(helpers::failed)?.frame_tree.frame;
        let mut loader = frame.loader_id;
        let mut blank = helpers::is_blank(&frame.url);
        let (mut loaded, mut quiet) = (None::<Instant>, false);
        loop {
            let deadline = match loaded {
                Some(at) => (at + Driver::QUIET).min(give_up),
                None => give_up,
            };
            let event = match time::timeout_at(deadline, events.next()).await {
                Ok(Some(event)) => event,
                Ok(None) | Err(_) => return Ok(loaded.is_some()),
            };
            let on = Some(&session);
            if event.parse::<inspector::TargetCrashed>(on).is_some() {
                return Ok(false);
            }
            let Some(step) = event.parse::<page::LifecycleEvent>(on) else {
                continue;
            };
            if step.name == "init" && step.frame_id == frame.id {
                (loader, blank) = (step.loader_id, false);
                (loaded, quiet) = (None, false);
                continue;
            }
            if step.loader_id != loader || blank {
                continue;
            }
            match step.name.as_str() {
                "load" => loaded = Some(Instant::now()),
                "networkAlmostIdle" => quiet = true,
                _ => (),
            }
            if loaded.is_some() && quiet {
                return Ok(true);
            }
        }
    }
}

impl Sessions {
    /// Makes `target` `session`'s tab, and no other session's.
    fn give(&mut self, session: Option<Session>, target: TargetId) {
        self.in_use.retain(|_, used| *used != target);
        self.in_use.insert(session, target);
    }

    /// Forgets `session`'s tab, for the browser's next attach or start to
    /// close ([`Self::forgotten`]), and answers it, unless the session had
    /// none. What is known of the tab stays until it closes, so that the
    /// browser's list doesn't number it anew.
    fn forget(&mut self, session: Option<Session>) -> Option<TargetId> {
        let target = self.in_use.remove(&session)?;
        let known = self.known.get(&target);
        let url = known.map(|known| known.url.clone()).unwrap_or_default();
        self.forgotten.push((target.clone(), url));
        Some(target)
    }

    /// Gives `session` back its tab `target`, as before [`Self::forget`].
    fn unforget(&mut self, session: Option<Session>, target: TargetId) {
        self.forgotten.retain(|(forgotten, _)| *forgotten != target);
        self.in_use.insert(session, target);
    }
}

impl Kept {
    /// The largest file read, in bytes.
    const MAX_FILE: u64 = 64 << 10;
    /// The longest address kept, in bytes.
    const MAX_URL: usize = 2 << 10;
    /// The largest `last` read, which leaves room for the numbers to come.
    const MAX_LAST: u32 = 1 << 30;

    /// What keeps `sessions`: their tabs, the first `max_tabs` by number, and
    /// the first `max_tabs` they forgot.
    fn of(sessions: &Sessions, max_tabs: usize) -> Self {
        let tabs = sessions.in_use.iter().filter_map(|(session, target)| {
            let known = sessions.known.get(target)?;
            Some(KeptTab {
                session: *session,
                target: target.clone(),
                number: known.number,
                url: Self::url(&known.url),
            })
        });
        let mut tabs = tabs.collect::<Vec<_>>();
        tabs.sort_by_key(|tab| tab.number);
        tabs.truncate(max_tabs);
        let forgotten = sessions.forgotten.iter().take(max_tabs);
        let forgotten = forgotten.map(|(target, url)| KeptForgotten {
            target: target.clone(),
            url: Self::url(url),
        });
        Self {
            last: sessions.last,
            tabs,
            forgotten: forgotten.collect(),
        }
    }

    /// The file, unless it is missing, larger than [`Self::MAX_FILE`], or
    /// not as [`Self::write`] writes it with `config` ([`Self::is_sound`]).
    /// An address in it that isn't kept ([`Self::url`]) is read as empty,
    /// which matches no tab.
    async fn read(computer: &dyn Machine, config: &Config) -> Option<Self> {
        let range = Some(0..Self::MAX_FILE + 1);
        let file = Path::new(&config.tabs_file);
        let read = computer.read(file, range).await.ok()?;
        if read.size > Self::MAX_FILE {
            return None;
        }
        let mut kept = serde_json::from_slice::<Self>(&read.data).ok()?;
        if !kept.is_sound(config.max_tabs) {
            return None;
        }
        let tabs = kept.tabs.iter_mut().map(|tab| &mut tab.url);
        let forgotten = kept.forgotten.iter_mut().map(|tab| &mut tab.url);
        for url in tabs.chain(forgotten) {
            *url = Self::url(url);
        }
        Some(kept)
    }

    /// Whether it could have been written: `max_tabs` tabs at most, of
    /// distinct sessions, targets and numbers, each number from 1 to `last`,
    /// which is [`Self::MAX_LAST`] at most; and `max_tabs` tabs forgotten at
    /// most, of distinct targets, none a tab's.
    fn is_sound(&self, max_tabs: usize) -> bool {
        let tabs = &self.tabs;
        let sessions =
            tabs.iter().map(|tab| tab.session).collect::<HashSet<_>>();
        let targets = tabs.iter().map(|tab| &tab.target);
        let targets = targets.collect::<HashSet<_>>();
        let numbers = tabs.iter().map(|tab| tab.number);
        let numbers = numbers.collect::<HashSet<_>>();
        let forgotten = self.forgotten.iter().map(|tab| &tab.target);
        let forgotten = forgotten.collect::<HashSet<_>>();
        tabs.len() <= max_tabs
            && self.forgotten.len() <= max_tabs
            && self.last <= Self::MAX_LAST
            && [sessions.len(), targets.len(), numbers.len()] == [tabs.len(); 3]
            && forgotten.len() == self.forgotten.len()
            && forgotten.is_disjoint(&targets)
            && numbers
                .iter()
                .all(|number| (1..=self.last).contains(number))
    }

    /// Writes it whole: to `<tabs_file>.new`, then renamed over
    /// [`Config::tabs_file`].
    async fn write(
        &self,
        computer: &dyn Machine,
        config: &Config,
    ) -> Result<(), MachineError> {
        let data = serde_json::to_vec(self);
        let data = data.map_err(|e| MachineError::Other(e.to_string()))?;
        let new = format!("{}.new", config.tabs_file);
        let (new, file) = (Path::new(&new), Path::new(&config.tabs_file));
        computer.write(new, &data).await?;
        computer.rename(new, file).await
    }

    /// Writes what keeps `sessions`, unless `kept`, the file as last written,
    /// holds it already.
    async fn keep(
        kept: &mut Option<Self>,
        sessions: &Sessions,
        computer: &dyn Machine,
        config: &Config,
    ) -> Result<(), MachineError> {
        let new = Self::of(sessions, config.max_tabs);
        if kept.as_ref() == Some(&new) {
            return Ok(());
        }
        new.write(computer, config).await?;
        *kept = Some(new);
        Ok(())
    }

    /// The sessions it keeps, as those of a browser that has since closed.
    fn sessions(self) -> Sessions {
        let forgotten = self.forgotten.into_iter();
        let mut sessions = Sessions {
            last: self.last,
            forgotten: forgotten.map(|tab| (tab.target, tab.url)).collect(),
            ..Sessions::default()
        };
        for tab in self.tabs {
            let known = Known {
                number: tab.number,
                url: tab.url,
                used: None,
            };
            sessions.in_use.insert(tab.session, tab.target.clone());
            sessions.known.insert(tab.target, known);
        }
        sessions
    }

    /// `url`, if it is kept: a web address of [`Self::MAX_URL`] bytes at
    /// most. Otherwise empty.
    fn url(url: &str) -> String {
        match url.len() <= Self::MAX_URL && helpers::is_web(url) {
            true => url.to_owned(),
            false => String::new(),
        }
    }
}

impl Tab {
    /// The most characters of a dialog's message kept.
    const MAX_MESSAGE: usize = 300;

    /// Attaches to `target`'s tab, and to its frames of other processes, as
    /// they come, and answers its dialogs as they open. An attach that fails
    /// past `Target.attachToTarget` detaches, so that nothing of its session
    /// is left, in the browser or in `cdp`.
    async fn attach(
        cdp: &Arc<Cdp>,
        target: &TargetId,
        words: Words,
    ) -> Result<Self, CdpError> {
        let attach = target::AttachToTarget {
            target_id: target.clone(),
            flatten: true,
        };
        let session = cdp.call(None, &attach).await?.session_id;
        let tab = Self::attached(cdp, target, session.clone(), words).await;
        if tab.is_err() {
            let detach = target::DetachFromTarget {
                session_id: session,
            };
            let _ = cdp.call(None, &detach).await;
        }
        tab
    }

    /// [`Self::attach`] once `session` is attached to `target`.
    async fn attached(
        cdp: &Arc<Cdp>,
        target: &TargetId,
        session: SessionId,
        words: Words,
    ) -> Result<Self, CdpError> {
        // First, so that a tab whose page has no process says so at once:
        // one that crashed, or one the browser has yet to load.
        cdp.call(Some(&session), &inspector::Enable {}).await?;
        let frames = Arc::<Mutex<HashMap<_, _>>>::default();
        let dialogs = Arc::<Mutex<Dialogs>>::default();
        let track = Self::track(
            cdp.events(),
            Arc::downgrade(cdp),
            session.clone(),
            frames.clone(),
            dialogs.clone(),
        );
        let tracker = LxTask::spawn_unlogged("tab tracker", track);
        let tab = Self {
            target: target.clone(),
            session,
            frames,
            dialogs,
            tracker,
            refs: Refs::default(),
            words,
            last: Vec::new(),
            settled: false,
        };

        let on = Some(&tab.session);
        cdp.call(on, &page::Enable {}).await?;
        let lifecycle = page::SetLifecycleEventsEnabled { enabled: true };
        cdp.call(on, &lifecycle).await?;
        let network = network::Enable {
            max_total_buffer_size: 0,
            max_resource_buffer_size: 0,
            max_post_data_size: 0,
        };
        cdp.call(on, &network).await?;
        let auto_attach = target::SetAutoAttach {
            auto_attach: true,
            wait_for_debugger_on_start: false,
            flatten: true,
        };
        cdp.call(on, &auto_attach).await?;
        Ok(tab)
    }

    /// The dialogs since the last call took them.
    fn take_dialogs(&mut self) -> Dialogs {
        mem::take(&mut *self.dialogs.lock().unwrap())
    }

    /// Keeps `frames` as the browser attaches to `session`'s frames of
    /// other processes, and detaches from them. Answers each dialog the
    /// tab's page opens, which blocks the page until answered, and keeps it
    /// in `dialogs`: an alert is closed, and a confirm and a question
    /// before leaving the page accepted, as the call that led to them
    /// meant; a prompt is dismissed, as its answer would be made up.
    async fn track(
        mut events: Events,
        cdp: Weak<Cdp>,
        session: SessionId,
        frames: Arc<Mutex<HashMap<SessionId, TargetId>>>,
        dialogs: Arc<Mutex<Dialogs>>,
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
            } else if let Some(dialog) =
                event.parse::<page::JavascriptDialogOpening>(on)
            {
                let accept = dialog.kind != "prompt";
                dialogs.lock().unwrap().keep(Dialog {
                    message: helpers::cut(&dialog.message, Self::MAX_MESSAGE),
                    kind: dialog.kind,
                    accepted: accept,
                });
                let Some(cdp) = cdp.upgrade() else {
                    return;
                };
                let answer = page::HandleJavaScriptDialog { accept };
                let _ = cdp.call(on, &answer).await;
            }
        }
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        self.tracker.abort();
    }
}

impl Downloads {
    /// The most downloads a call lets come.
    pub const MAX: usize = 5;
    /// The most bytes of a download.
    pub const MAX_BYTES: u64 = 1 << 30;
    /// How long a download may come, from when it began.
    pub const LONGEST: Duration = Duration::from_secs(10 * 60);
}

impl Dialogs {
    /// The most dialogs of a call kept.
    pub(crate) const MAX: usize = 5;

    fn keep(&mut self, dialog: Dialog) {
        match self.kept.len() < Self::MAX {
            true => self.kept.push(dialog),
            false => self.more += 1,
        }
    }

    /// Adds `later`, the dialogs that came after these.
    fn extend(&mut self, later: Self) {
        later.kept.into_iter().for_each(|dialog| self.keep(dialog));
        self.more += later.more;
    }
}

impl Endpoint {
    /// The endpoint the browser wrote, in `DevToolsActivePort` or else in
    /// its log, which may be of a browser that has since closed.
    async fn read(computer: &dyn Machine, config: &Config) -> Option<Self> {
        // The log's line comes early, and the log may grow large.
        let first = Some(0..64 << 10);
        for path in [config.port_file(), config.log()] {
            let read = computer.read(Path::new(&path), first.clone()).await;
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

    /// Keeps which tab each session uses ([`Kept`]), as the call ends, if it
    /// changed. A write that fails leaves the file as it was.
    async fn keep(&mut self, computer: &dyn Machine) {
        // Of the failures, only the write's is the computer's.
        if let Err(DriverError::Computer(e)) = self.try_keep(computer).await {
            tracing::debug!("Couldn't keep the chats' tabs: {e}");
        }
    }

    /// [`Self::keep`], which fails if the browser doesn't list its tabs, or
    /// the write fails.
    async fn try_keep(
        &mut self,
        computer: &dyn Machine,
    ) -> Result<(), DriverError> {
        let state = &mut *self.state;
        let Some(open) = &mut state.open else {
            return Ok(());
        };
        // The tabs' addresses now, without the tabs that went.
        open.tab_list().await?;
        let config = &open.config;
        Kept::keep(&mut state.kept, &open.sessions, computer, config).await?;
        Ok(())
    }
}

impl Drop for Using {
    fn drop(&mut self) {
        if let Some(open) = &self.state.open {
            open.publish();
            let (shared, live) = (self.shared.clone(), open.live.clone());
            let closer =
                Driver::close_when_idle(shared, live, open.config.idle);
            let closer = LxTask::spawn_unlogged("idle closer", closer);
            self.state.closer = Some(closer);
        }
    }
}

mod helpers {
    use super::*;

    /// Whether an element of `attributes`, as name and value in turn, is a
    /// password field.
    pub(super) fn is_password(attributes: &[String]) -> bool {
        attributes.chunks(2).any(|pair| {
            pair[0].eq_ignore_ascii_case("type")
                && pair
                    .get(1)
                    .is_some_and(|t| t.eq_ignore_ascii_case("password"))
        })
    }

    /// The whole path that `script`, run in the home directory with `args`,
    /// prints, if it does.
    pub(super) async fn path(
        computer: &dyn Machine,
        script: &str,
        args: &[&str],
    ) -> Option<String> {
        let argv = ["sh", "-c", script, "sh"].into_iter();
        let argv = argv.chain(args.iter().copied());
        let exec = Exec {
            argv: argv.map(str::to_owned).collect(),
            timeout: Some(Duration::from_secs(10)),
            ..Exec::default()
        };
        let ExecOutput { stdout, status, .. } =
            computer.exec(exec).await.ok()?;
        let stdout = String::from_utf8_lossy(&stdout);
        let path = stdout.trim_end_matches('\n');
        let printed =
            matches!(status, Some(ExitStatus::Code(0))) && !path.is_empty();
        printed.then(|| path.to_owned())
    }

    /// The failure of a call the browser didn't answer in time, which
    /// [`Driver::worded`] ends with the caller's [`Words::hung`].
    pub(super) const TIMED_OUT: &str = "The browser didn't answer in time";
    /// What a call says whose tab crashed, which [`Driver::worded`] ends
    /// with [`Words::read_large`].
    pub(super) const CRASHED: &str = "The page crashed its tab, most likely \
                                      by running out of the computer's \
                                      memory, as a very large page does. \
                                      Opening it again would likely crash it \
                                      again.";

    /// A failure of the browser's, for the model.
    pub(super) fn failed(error: CdpError) -> DriverError {
        let why = match error {
            CdpError::Closed => "The browser closed".to_owned(),
            CdpError::Timeout(_) => TIMED_OUT.to_owned(),
            CdpError::Crashed(_) => CRASHED.to_owned(),
            error => format!("The browser failed: {error}"),
        };
        DriverError::Failed(why)
    }

    /// A refusal: `why`, over the page's `words`, which `named` says what
    /// they are.
    pub(super) fn refusal(
        why: &str,
        named: Named,
        words: String,
    ) -> DriverError {
        let why = why.to_owned();
        DriverError::Refused { why, named, words }
    }

    /// Whether `url` is a web address, as `browser_open` opens.
    pub(super) fn is_web(url: &str) -> bool {
        Url::parse(url)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
    }

    /// Whether `url` is of a blank page, as a new tab's.
    pub(super) fn is_blank(url: &str) -> bool {
        let blank = ["", "about:blank", "chrome://newtab/", "brave://newtab/"];
        blank.contains(&url)
    }

    /// Whether each of `urls` but the empty ones has a tab of its own among
    /// `listed`, the tabs' addresses, as `Open::restore` gives one tab to one
    /// address: an address twice needs two tabs at it.
    pub(super) fn all_listed<'a>(
        urls: &[&str],
        listed: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        let mut wanted = HashMap::<&str, usize>::new();
        for url in urls.iter().copied().filter(|url| !url.is_empty()) {
            *wanted.entry(url).or_default() += 1;
        }
        for url in listed {
            if let Some(count) = wanted.get_mut(url) {
                *count = count.saturating_sub(1);
            }
        }
        wanted.values().all(|count| *count == 0)
    }

    /// The points of a thing at which a click is tried, given its `quads`
    /// in a viewport of `viewport`'s size: the middle of each of its first 4
    /// quads with an area, then 4 more of the first, each halfway from its
    /// middle to a corner. The corners are first brought into the viewport,
    /// so that each point shows.
    pub(super) fn points(
        quads: &[Vec<f64>],
        viewport: &page::LayoutViewport,
    ) -> Vec<(f64, f64)> {
        let bounds = [viewport.client_width, viewport.client_height];
        let shown = quads.iter().take(4).map(|quad| {
            let corners = quad.iter().zip(bounds.iter().cycle());
            let corners = corners.map(|(&at, &bound)| at.max(0.0).min(bound));
            corners.collect::<Vec<_>>()
        });
        let shown = shown.filter_map(|quad| Some((middle(&quad)?, quad)));
        let shown = shown.collect::<Vec<_>>();

        let Some(((x, y), first)) = shown.first() else {
            return Vec::new();
        };
        let toward = first
            .chunks_exact(2)
            .map(|corner| ((x + corner[0]) / 2.0, (y + corner[1]) / 2.0));
        let middles = shown.iter().map(|(point, _)| *point);
        middles.chain(toward).collect()
    }

    /// The middle of `quad`, its four corners' x and y in turn, unless it
    /// has no area to click.
    fn middle(quad: &[f64]) -> Option<(f64, f64)> {
        let &[x1, y1, x2, y2, x3, y3, x4, y4] = quad else {
            return None;
        };
        // Twice its area, by the shoelace formula.
        let area = (x1 * y2 - x2 * y1)
            + (x2 * y3 - x3 * y2)
            + (x3 * y4 - x4 * y3)
            + (x4 * y1 - x1 * y4);
        let middle = ((x1 + x2 + x3 + x4) / 4.0, (y1 + y2 + y3 + y4) / 4.0);
        let finite = middle.0.is_finite() && middle.1.is_finite();
        (finite && area.abs() >= 2.0).then_some(middle)
    }

    /// The first `max` characters of `text`, and `…` if there were more.
    pub(super) fn cut(text: &str, max: usize) -> String {
        match text.char_indices().nth(max) {
            Some((end, _)) => {
                let head = &text[..end];
                format!("{head}…")
            }
            None => text.to_owned(),
        }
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
