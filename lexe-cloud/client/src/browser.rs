//! The browser service's protocol, between the CLI and the service that
//! runs in each desktop ([`service`](crate::service)), over the desktop's
//! browser stream.
//!
//! Each request is one connection, answered by one reply. Both are frames: a
//! 4-byte big-endian length, then that many bytes of JSON, at most
//! [`MAX_REQUEST`] in a request and [`MAX_REPLY`] in a reply.
//!
//! - A request: `{"v": 1, "session": "<name>", "step": {"kind": "ping"}}`. The
//!   session names the browser session the step runs in, which has a tab of its
//!   own: at most [`MAX_SESSION_NAME`] bytes.
//! - A reply: `{"ok": {...}}`, or `{"error": {"kind": "...", "msg": "..."}}`.
//!
//! A `ping` answers `{"ok": {"version": "<the service's version>"}}`; each
//! other [`Step`] says what it answers. A [`Step::PortForward`] keeps its
//! connection, for HTTP/2 ([`port_forward`](crate::port_forward)), once it
//! has answered. A page's lines are the driver's
//! (`lexe_cloud_browser::page`): what one can act on has a reference, as
//! `[e3]`, which a step names as `e3`.
//!
//! A program in the desktop's container can reach the service's port, a
//! page in a browser there among them. A page's request opens with an HTTP
//! method's name, which no frame's length starts with, so [`recv`] refuses
//! it before it reads a frame.

use std::{io, time::Duration};

use lexe_cloud_browser::driver::{Driver, act::Act};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub mod text;

/// The protocol's version, which every request names.
pub const PROTOCOL_VERSION: u32 = 1;
/// The longest request: an upload's, whose file of [`MAX_UPLOAD`] bytes is
/// 21.3 MiB of base64. Other steps' arguments, such as a URL or text to
/// type, are short.
pub const MAX_REQUEST: usize = 24 << 20;
/// The longest reply: what a page gives back, such as a screenshot.
pub const MAX_REPLY: usize = 16 << 20;
/// The largest file a [`Step::Upload`] carries, in bytes.
pub const MAX_UPLOAD: usize = 16 << 20;
/// The longest name of a file a [`Step::Upload`] carries, or a
/// [`Step::Download`] names, in bytes.
pub const MAX_FILE_NAME: usize = 200;
/// The most bytes of a file a [`Step::Download`] answers at once.
pub const MAX_CHUNK: usize = 8 << 20;
// An upload's file, as base64, and a MiB for the rest of its request.
const _: () = assert!(MAX_UPLOAD.div_ceil(3) * 4 + (1 << 20) <= MAX_REQUEST);
// A download's chunk, as base64, and a MiB for the rest of its reply.
const _: () = assert!(MAX_CHUNK.div_ceil(3) * 4 + (1 << 20) <= MAX_REPLY);
// No frame's length starts with a letter, as HTTP does.
const _: () = assert!(MAX_REQUEST >> 24 < b'A' as usize);
const _: () = assert!(MAX_REPLY >> 24 < b'A' as usize);
/// The longest session name, in bytes.
pub const MAX_SESSION_NAME: usize = 64;
/// The session a step runs in unless the caller names another.
pub const DEFAULT_SESSION: &str = "default";
/// The most ports a [`Step::PortForward`] names.
pub const MAX_PORTS: usize = 8;
/// The lowest port a [`Step::PortForward`] names: those below are the
/// system's.
pub const MIN_PORT: u16 = 1024;
/// The most bytes of a page's lines a [`Read`] answers, one step reading on
/// from where the last stopped: well under [`MAX_REPLY`].
pub const MAX_READ_BYTES: usize = 1 << 20;
/// The most bytes of a page's changed lines an [`Acted`] answers.
pub const MAX_CHANGED_BYTES: usize = 64 << 10;
/// How long the service gives a step, once it has read the request: a
/// start of the browser, which may take a minute, and a page's load.
pub const STEP_TIMEOUT: Duration = Duration::from_secs(120);
/// How long [`call`] waits for its reply: the step's time, and a reply's
/// [`MAX_REPLY`] bytes over a slow line.
pub const CALL_TIMEOUT: Duration = Duration::from_secs(240);
/// The longest a wait waits: under the 60 s that hostd gives a stream's
/// client that sends nothing, so that no wait outlasts its stream even were
/// the relay's pings to stop, and within [`STEP_TIMEOUT`] beside a start of
/// the browser.
pub const MAX_WAIT: Duration = Duration::from_secs(50);
/// The farthest a [`Step::Scroll`] turns the wheel each way, in pixels.
pub const MAX_SCROLL: i32 = Act::MAX_SCROLL;
/// The longest selector a [`Step::WaitForSelector`] takes, in bytes.
pub const MAX_SELECTOR: usize = Driver::MAX_SELECTOR;
/// The longest script a [`Step::Eval`] takes, in bytes.
pub const MAX_SCRIPT: usize = Driver::MAX_SCRIPT;
/// The tallest picture of a whole page a [`Step::Screenshot`] takes, in CSS
/// pixels.
pub const MAX_SHOT_HEIGHT: f64 = Driver::MAX_SHOT_HEIGHT;
/// The widest picture of a whole page a [`Step::Screenshot`] takes, in CSS
/// pixels.
pub const MAX_SHOT_WIDTH: f64 = Driver::MAX_SHOT_WIDTH;

/// One step for the browser to take.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// [`PROTOCOL_VERSION`].
    pub v: u32,
    /// The browser session, by name.
    pub session: String,
    pub step: Step,
}

/// What a [`Request`] asks, tagged by its `kind`. A `reference` is a thing's
/// in the page's lines, as `e3`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    /// Answers [`Pong`].
    Ping,
    /// Goes to `url` in the session's tab, opening one if it has none, and
    /// waits for the page to load. Answers [`Acted`].
    Open { url: String },
    /// Goes back in the session's tab. Answers [`Acted`].
    Back,
    /// Goes forward in the session's tab. Answers [`Acted`].
    Forward,
    /// Loads the page in the session's tab anew. Answers [`Acted`].
    Reload,
    /// Reads the page in the session's tab. Answers [`Read`].
    Read(ReadStep),
    /// Clicks a thing. Answers [`Acted`].
    Click { reference: String },
    /// Replaces what a field holds with `text`, then presses Enter if
    /// `enter`. Answers [`Acted`].
    Fill {
        reference: String,
        text: String,
        #[serde(default)]
        enter: bool,
    },
    /// Presses a key, by its name, to what has the focus. Answers
    /// [`Acted`].
    Press { key: String },
    /// Chooses the option of a list shown as `option`. Answers [`Acted`].
    Select { reference: String, option: String },
    /// Turns the mouse's wheel by `dx` and `dy` pixels, each at most
    /// [`MAX_SCROLL`] either way: over the thing `reference` names, if it
    /// names one, else over the middle of the page. Answers [`Acted`].
    Scroll {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reference: Option<String>,
        #[serde(default)]
        dx: i32,
        #[serde(default)]
        dy: i32,
    },
    /// Moves the mouse onto a thing. Answers [`Acted`].
    Hover { reference: String },
    /// Drags a thing onto another with the mouse. Answers [`Acted`].
    Drag { from: String, to: String },
    /// Checks a checkbox, radio button or switch, or unchecks one but a
    /// radio button, as `checked` says, with a click if it isn't so already.
    /// Answers [`Acted`].
    Check { reference: String, checked: bool },
    /// Lists the browser's tabs. Answers [`Tabs`].
    Tabs,
    /// Makes tab `number` the session's. Answers [`Acted`], with the tab's
    /// page.
    Switch { number: u32 },
    /// Closes tab `number`. Answers [`Tabs`].
    Close { number: u32 },
    /// Opens a new tab, the session's from now on, and goes to `url` in it
    /// if one is given. Answers [`Acted`], with the tab's page and number.
    NewTab {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        url: Option<String>,
    },
    /// The session's tab, as [`Step::Tabs`] lists it, its page unread: its
    /// title and address. Answers [`Tab`].
    Page,
    /// Reads the page in the session's tab until a line holds `text`,
    /// ignoring case, for `timeout_ms` at most, up to [`MAX_WAIT`]. Answers
    /// [`Read`], of those lines, as a find does, or fails as
    /// [`ErrorKind::TimedOut`].
    WaitForText { text: String, timeout_ms: u32 },
    /// Waits for the page in the session's tab to load, then to go quiet,
    /// for `timeout_ms` at most, up to [`MAX_WAIT`]. Answers [`Acted`], with
    /// the page, or fails as [`ErrorKind::TimedOut`].
    WaitForLoad { timeout_ms: u32 },
    /// Asks every half second whether `selector`, of [`MAX_SELECTOR`] bytes
    /// at most, matches a node of the page in the session's tab, until it
    /// does, for `timeout_ms` at most, up to [`MAX_WAIT`]. Answers [`Tab`],
    /// as [`Step::Page`] does, or fails as [`ErrorKind::TimedOut`].
    WaitForSelector { selector: String, timeout_ms: u32 },
    /// A PNG of the page in the session's tab: of what shows, or, if
    /// `full`, of the whole page, to its first [`MAX_SHOT_WIDTH`] by
    /// [`MAX_SHOT_HEIGHT`] pixels.
    /// Answers [`Screenshot`].
    Screenshot {
        #[serde(default)]
        full: bool,
    },
    /// Runs `script`, of [`MAX_SCRIPT`] bytes at most, in the main frame of
    /// the page in the session's tab. Answers [`Evaluated`], or fails with
    /// what it threw.
    Eval { script: String },
    /// Puts a file into the file field `reference` names, or into the
    /// file chooser a click on it opens: `data`, as base64, of
    /// [`MAX_UPLOAD`] bytes at most, named `name`, which the page sees.
    /// The name is one part of a path, of [`MAX_FILE_NAME`] bytes at most,
    /// not `.` or `..`. The service keeps the file, for the page to read
    /// when it sends it, until the session's next upload, the close of the
    /// tab it went into, or the service's start. Answers [`Acted`].
    Upload {
        reference: String,
        name: String,
        data: String,
    },
    /// Bytes of a file the browser downloaded: of `name` in the Downloads
    /// folder, which ends the path a done [`Download`] gives, from byte
    /// `from`, [`MAX_CHUNK`] at most. The name is one part of a path, as an
    /// upload's is. Answers [`Chunk`].
    Download {
        name: String,
        #[serde(default)]
        from: u64,
    },
    /// Listens on `ports` on the desktop's loopback, [`MAX_PORTS`] at most,
    /// each [`MIN_PORT`] or above, and forwards each connection to the same
    /// port on the caller's. Answers `{}`, then carries the connections
    /// over HTTP/2 until the connection ends. A port it can't listen on
    /// refuses the whole.
    PortForward { ports: Vec<u16> },
    /// A step this version doesn't know, from a newer client.
    #[serde(other)]
    Unknown,
}

/// Which of a page's lines a [`Step::Read`] answers: of `view`, from line
/// `from` on, as many as fit in [`MAX_READ_BYTES`]; or those that hold
/// `find`; or the line of the thing `within` names, and the lines under it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReadStep {
    #[serde(default)]
    pub view: View,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
}

/// Which of a page's lines are read.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// All of them.
    #[default]
    Full,
    /// What one can act on, under its headings and parts.
    Actions,
}

/// The answer to a [`Request`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Ok(serde_json::Value),
    Error(StepError),
}

/// What a [`Step::Screenshot`] answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Screenshot {
    /// The PNG, as base64.
    pub png: String,
}

/// What a [`Step::Download`] answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Chunk {
    /// The bytes read, as base64.
    pub data: String,
    /// The whole file's size, in bytes.
    pub size: u64,
    /// Where the next chunk starts, unless this one reached the end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<u64>,
}

/// What a [`Step::Eval`] answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Evaluated {
    /// What the script gave, once a promise it gave settled, as JSON:
    /// `null` for `undefined`, and a string for what has no JSON, as `NaN`.
    pub value: serde_json::Value,
}

/// What a [`Step::Ping`] answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Pong {
    /// The service's version.
    pub version: String,
}

/// A page, as a step that reads it answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub url: String,
    pub title: String,
    /// Whether the wait for its load ended before it did.
    pub loading: bool,
}

/// A line of a page's text.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// Its number in its view, from 1.
    pub number: usize,
    pub text: String,
}

/// What a [`Step::Read`] answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Read {
    pub page: Page,
    pub lines: Vec<Line>,
    /// How many lines the view has.
    pub total: usize,
    /// The line to read on from, if the lines stopped short of the view's
    /// end for [`MAX_READ_BYTES`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<usize>,
    pub happened: Happened,
}

/// What a step that may change the page answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Acted {
    /// What was acted on, as its line shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub did: Option<String>,
    pub shown: Shown,
    pub happened: Happened,
}

/// The page after a step.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shown {
    /// Another page, as one the step went to. If the step opened a tab,
    /// which is now the session's, its number.
    Page {
        page: Page,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_tab: Option<u32>,
    },
    /// The same page: its lines that are new or changed, by number, as many
    /// as fit in [`MAX_CHANGED_BYTES`], how many more there were, and how
    /// many fewer lines it has.
    Changed {
        lines: Vec<Line>,
        more: usize,
        fewer: usize,
    },
    /// No page, as the address was a download's.
    Nothing,
}

/// What a page did on its own during a step.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Happened {
    /// The dialogs it opened, each answered as it opened: the first few,
    /// and how many more.
    pub dialogs: Vec<Dialog>,
    pub more_dialogs: usize,
    /// The downloads it set off: the first few, and how many more began,
    /// each canceled at once.
    pub downloads: Vec<Download>,
    pub refused_downloads: usize,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Dialog {
    /// `alert`, `confirm`, `prompt` or `beforeunload`.
    pub kind: String,
    pub message: String,
    /// Whether it was accepted, rather than dismissed.
    pub accepted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Download {
    /// Its file's name, as the site gave it.
    pub name: String,
    /// Its file in the desktop, once done, or else the file it will be.
    pub path: String,
    pub saved: Saved,
}

/// How far a download got.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Saved {
    /// Still coming, after the step: it goes on, and is canceled if still
    /// coming `minutes` after it began.
    Coming {
        minutes: u64,
    },
    Done {
        bytes: u64,
    },
    Canceled,
    /// Canceled as over `bytes`.
    TooLarge {
        bytes: u64,
    },
}

/// What a [`Step::Tabs`] answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Tabs {
    pub tabs: Vec<Tab>,
}

/// A tab in the list of the browser's tabs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    pub number: u32,
    pub title: String,
    pub url: String,
    /// Whether it is the calling session's tab, or another session's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_use: Option<InUse>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InUse {
    Here,
    Elsewhere,
}

/// Why a step failed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("{msg}")]
pub struct StepError {
    pub kind: ErrorKind,
    pub msg: String,
    /// For a [`ErrorKind::Refused`], the page's words it was refused over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<Words>,
}

/// The page's words a step was refused over, and what they are.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Words {
    pub named: Named,
    pub text: String,
}

/// What a refusal's [`Words`] are.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Named {
    /// What shows where a click would land.
    Over,
    /// A list's first options, one a line.
    Options,
    /// The thing acted on, as its line shows it.
    Thing,
    /// A kind this version doesn't know, from a newer service.
    #[serde(other)]
    Other,
}

/// What kind of [`StepError`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The request's frame, its JSON, or its session name is malformed.
    BadRequest,
    /// The request is for a version of the protocol the service doesn't
    /// speak.
    UnknownVersion,
    /// The service doesn't know the step.
    UnknownStep,
    /// The step failed, as its message says.
    Failed,
    /// The step was refused, as its message says, over the page's
    /// [`Words`] if it carries them.
    Refused,
    /// The container the browser runs in failed.
    #[serde(rename = "computer")]
    Machine,
    /// The answer is larger than a reply can be.
    TooLarge,
    /// A wait ended before what it waited for came.
    TimedOut,
    /// A kind this version doesn't know, from a newer service.
    #[serde(other)]
    Other,
}

impl Step {
    /// Its `kind`, as the service logs it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Ping => "ping",
            Self::Open { .. } => "open",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Reload => "reload",
            Self::Read(_) => "read",
            Self::Click { .. } => "click",
            Self::Fill { .. } => "fill",
            Self::Press { .. } => "press",
            Self::Select { .. } => "select",
            Self::Scroll { .. } => "scroll",
            Self::Hover { .. } => "hover",
            Self::Drag { .. } => "drag",
            Self::Check { .. } => "check",
            Self::Tabs => "tabs",
            Self::Switch { .. } => "switch",
            Self::Close { .. } => "close",
            Self::NewTab { .. } => "new_tab",
            Self::Page => "page",
            Self::WaitForText { .. } => "wait_for_text",
            Self::WaitForLoad { .. } => "wait_for_load",
            Self::WaitForSelector { .. } => "wait_for_selector",
            Self::Screenshot { .. } => "screenshot",
            Self::Eval { .. } => "eval",
            Self::Upload { .. } => "upload",
            Self::Download { .. } => "download",
            Self::PortForward { .. } => "port_forward",
            Self::Unknown => "unknown",
        }
    }
}

impl ErrorKind {
    /// Its name on the wire, as the service logs it.
    pub fn name(self) -> &'static str {
        match self {
            Self::BadRequest => "bad_request",
            Self::UnknownVersion => "unknown_version",
            Self::UnknownStep => "unknown_step",
            Self::Failed => "failed",
            Self::Refused => "refused",
            Self::Machine => "computer",
            Self::TooLarge => "too_large",
            Self::TimedOut => "timed_out",
            Self::Other => "other",
        }
    }
}

impl StepError {
    pub fn new(kind: ErrorKind, msg: impl Into<String>) -> Self {
        Self {
            kind,
            msg: msg.into(),
            words: None,
        }
    }
}

/// Whether `session` is a session's name: not empty, and at most
/// [`MAX_SESSION_NAME`] bytes.
pub fn check_session(session: &str) -> Result<(), StepError> {
    if session.is_empty() || session.len() > MAX_SESSION_NAME {
        let msg =
            format!("A session's name is 1 to {MAX_SESSION_NAME} bytes long");
        return Err(StepError::new(ErrorKind::BadRequest, msg));
    }
    Ok(())
}

/// Whether `ports` are a [`Step::PortForward`]'s: 1 to [`MAX_PORTS`] of
/// them, each [`MIN_PORT`] or above, none twice.
pub fn check_ports(ports: &[u16]) -> Result<(), StepError> {
    let refused = |msg| Err(StepError::new(ErrorKind::Refused, msg));
    if ports.is_empty() || ports.len() > MAX_PORTS {
        return refused(format!("A port-forward names 1 to {MAX_PORTS} ports"));
    }
    if let Some(port) = ports.iter().find(|port| **port < MIN_PORT) {
        return refused(format!(
            "A port-forward takes no port below {MIN_PORT}, as {port} is"
        ));
    }
    let twice = ports
        .iter()
        .enumerate()
        .find(|(i, port)| ports[..*i].contains(port));
    if let Some((_, port)) = twice {
        return refused(format!("Port {port} is named twice"));
    }
    Ok(())
}

/// Whether `name` is a file's own name: one part of a path, not empty, `.`
/// or `..`, of [`MAX_FILE_NAME`] bytes at most.
pub fn check_file_name(name: &str) -> Result<(), StepError> {
    let plain = !matches!(name, "" | "." | "..")
        && !name.contains(['/', '\0'])
        && name.len() <= MAX_FILE_NAME;
    if !plain {
        let msg = format!(
            "A file's name is one part of a path, of {MAX_FILE_NAME} bytes at \
             most, not `.` or `..`"
        );
        return Err(StepError::new(ErrorKind::BadRequest, msg));
    }
    Ok(())
}

/// Sends `request` and reads the reply, as a client does, within
/// [`CALL_TIMEOUT`]; `None` if the service closed without one.
pub async fn call(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    request: &Request,
) -> io::Result<Option<Reply>> {
    let call = async {
        send(stream, request, MAX_REQUEST).await?;
        recv(stream, MAX_REPLY).await
    };
    match tokio::time::timeout(CALL_TIMEOUT, call).await {
        Ok(reply) => reply,
        Err(_) => {
            let secs = CALL_TIMEOUT.as_secs();
            let msg = format!("No reply within {secs} s");
            Err(io::Error::new(io::ErrorKind::TimedOut, msg))
        }
    }
}

/// Sends `message` as one frame, of at most `max` bytes.
pub async fn send(
    stream: &mut (impl AsyncWrite + Unpin),
    message: &impl Serialize,
    max: usize,
) -> io::Result<()> {
    let json = serde_json::to_vec(message)?;
    if json.len() > max {
        let len = json.len();
        let msg = format!("A frame of {len} bytes is too long");
        return Err(io::Error::new(io::ErrorKind::InvalidInput, msg));
    }
    send_frame(stream, &json).await
}

/// Sends `json` as one frame, which the caller has checked is short enough.
pub async fn send_frame(
    stream: &mut (impl AsyncWrite + Unpin),
    json: &[u8],
) -> io::Result<()> {
    let len = u32::try_from(json.len()).expect("Frames are short");
    stream.write_all(&len.to_be_bytes()).await?;
    stream.write_all(json).await?;
    stream.flush().await
}

/// Reads one frame, of at most `max` bytes, as `T`; `None` if the stream
/// ends before one starts.
pub async fn recv<T: DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
    max: usize,
) -> io::Result<Option<T>> {
    let Some(json) = recv_frame(stream, max).await? else {
        return Ok(None);
    };
    parse(&json).map(Some)
}

/// Reads one frame's JSON, of at most `max` bytes; `None` if the stream ends
/// before one starts. A stream that opens as an HTTP request is refused.
pub async fn recv_frame(
    stream: &mut (impl AsyncRead + Unpin),
    max: usize,
) -> io::Result<Option<Vec<u8>>> {
    match recv_len(stream, max).await? {
        Some(len) => recv_json(stream, len).await.map(Some),
        None => Ok(None),
    }
}

/// Reads a frame's length, at most `max`; `None` if the stream ends before
/// a frame starts. A stream that opens as an HTTP request is refused.
pub async fn recv_len(
    stream: &mut (impl AsyncRead + Unpin),
    max: usize,
) -> io::Result<Option<usize>> {
    let mut len = [0; 4];
    match stream.read_exact(&mut len).await {
        Ok(_) => (),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    // A method, or its first four characters, with the space after it:
    // `GET `, `POST`, `OPTI`.
    if len[0].is_ascii_alphabetic()
        && len.iter().all(|b| b.is_ascii_alphabetic() || *b == b' ')
    {
        let msg = "The connection opened with text, as HTTP does, not with a \
                   browser frame";
        return Err(io::Error::new(io::ErrorKind::InvalidData, msg));
    }
    let len = usize::try_from(u32::from_be_bytes(len)).expect("usize ≥ u32");
    if len > max {
        let msg = format!("A frame of {len} bytes is too long");
        return Err(io::Error::new(io::ErrorKind::InvalidData, msg));
    }
    Ok(Some(len))
}

/// Reads the `len` bytes of JSON of a frame whose length [`recv_len`] read.
pub async fn recv_json(
    stream: &mut (impl AsyncRead + Unpin),
    len: usize,
) -> io::Result<Vec<u8>> {
    let mut json = Vec::new();
    read_json(stream, len, &mut json).await?;
    Ok(json)
}

/// [`recv_json`], into `json`, which grows only as the bytes arrive,
/// whatever length the frame declared.
async fn read_json(
    stream: &mut (impl AsyncRead + Unpin),
    len: usize,
    json: &mut Vec<u8>,
) -> io::Result<()> {
    let read = stream.take(len as u64).read_to_end(json).await?;
    if read < len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

/// Parses a frame's `json` as `T`. The error says where it failed, never
/// what it read.
pub fn parse<T: DeserializeOwned>(json: &[u8]) -> io::Result<T> {
    serde_json::from_slice(json).map_err(|e| {
        let (line, column) = (e.line(), e.column());
        let msg = format!("Malformed frame at line {line}, column {column}");
        io::Error::new(io::ErrorKind::InvalidData, msg)
    })
}

#[cfg(test)]
mod test {
    use std::time::Duration;

    use lexe_tokio::task::LxTask;
    use serde_json::json;

    use super::*;

    #[test]
    fn messages_are_tagged_json() {
        let request = Request {
            v: PROTOCOL_VERSION,
            session: DEFAULT_SESSION.to_owned(),
            step: Step::Ping,
        };
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(
            json,
            json!({ "v": 1, "session": "default", "step": { "kind": "ping" } })
        );
        assert_eq!(serde_json::from_value::<Request>(json).unwrap(), request);
        let newer = json!({ "v": 1, "session": "s", "step": { "kind": "x" } });
        let newer = serde_json::from_value::<Request>(newer).unwrap();
        assert_eq!(newer.step, Step::Unknown);
        // Its fields go unread with it.
        let step = json!({ "kind": "x", "ports": [5173], "y": { "z": 1 } });
        let newer = json!({ "v": 1, "session": "s", "step": step });
        let newer = serde_json::from_value::<Request>(newer).unwrap();
        assert_eq!(newer.step, Step::Unknown);

        let pong = Pong {
            version: "1.2.3".to_owned(),
        };
        let reply = Reply::Ok(serde_json::to_value(pong).unwrap());
        assert_eq!(
            serde_json::to_value(&reply).unwrap(),
            json!({ "ok": { "version": "1.2.3" } })
        );
        let reply = Reply::Error(StepError::new(ErrorKind::UnknownStep, "no"));
        assert_eq!(
            serde_json::to_value(&reply).unwrap(),
            json!({ "error": { "kind": "unknown_step", "msg": "no" } })
        );
        let newer = json!({ "error": { "kind": "x", "msg": "m" } });
        let Reply::Error(error) = serde_json::from_value(newer).unwrap() else {
            panic!("expected an error");
        };
        assert_eq!(error.kind, ErrorKind::Other);
        // The machine's kind keeps its first name.
        let kind = serde_json::to_value(ErrorKind::Machine).unwrap();
        assert_eq!(kind, "computer");

        for kind in [
            ErrorKind::BadRequest,
            ErrorKind::UnknownVersion,
            ErrorKind::UnknownStep,
            ErrorKind::Failed,
            ErrorKind::Refused,
            ErrorKind::Machine,
            ErrorKind::TooLarge,
            ErrorKind::TimedOut,
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.name());
        }
    }

    /// A step's arguments sit beside its kind, and those left out take
    /// their defaults.
    #[test]
    fn steps_are_flat_and_default() {
        let read = Step::Read(ReadStep {
            find: Some("cart".to_owned()),
            ..ReadStep::default()
        });
        let json = serde_json::to_value(&read).unwrap();
        assert_eq!(
            json,
            json!({ "kind": "read", "view": "full", "find": "cart" })
        );
        let bare = json!({ "kind": "read" });
        let bare = serde_json::from_value::<Step>(bare).unwrap();
        assert_eq!(bare, Step::Read(ReadStep::default()));
        let fill = json!({ "kind": "fill", "reference": "e3", "text": "Hi" });
        let fill = serde_json::from_value::<Step>(fill).unwrap();
        let expected = Step::Fill {
            reference: "e3".to_owned(),
            text: "Hi".to_owned(),
            enter: false,
        };
        assert_eq!(fill, expected);
    }

    /// A port-forward's kind is a name no step had before it, so that a
    /// service that predates it answers `unknown_step`. A step with no
    /// fields reads past those it is sent: had the kind been `forward`,
    /// such a service would have gone forward a page and answered `ok`.
    #[test]
    fn an_old_service_doesnt_know_port_forward() {
        let step = Step::PortForward {
            ports: vec![5173, 8080],
        };
        let json = serde_json::to_value(&step).unwrap();
        let expected = json!({ "kind": "port_forward", "ports": [5173, 8080] });
        assert_eq!(json, expected);
        assert_eq!(serde_json::from_value::<Step>(json.clone()).unwrap(), step);

        // The steps of a service from before it, as far as they bear on it.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum OldStep {
            Forward,
            #[serde(other)]
            Unknown,
        }
        let old = serde_json::from_value::<OldStep>(json).unwrap();
        assert_eq!(old, OldStep::Unknown);
        let forward = json!({ "kind": "forward", "ports": [5173] });
        let old = serde_json::from_value::<OldStep>(forward).unwrap();
        assert_eq!(old, OldStep::Forward);
    }

    #[test]
    fn session_names_are_bounded() {
        check_session("a").unwrap();
        check_session(&"a".repeat(MAX_SESSION_NAME)).unwrap();
        check_session("").unwrap_err();
        check_session(&"a".repeat(MAX_SESSION_NAME + 1)).unwrap_err();
    }

    #[tokio::test]
    async fn frames_round_trip() {
        let (mut client, mut server) = tokio::io::duplex(64);
        let request = Request {
            v: PROTOCOL_VERSION,
            session: "s".to_owned(),
            step: Step::Ping,
        };
        let sent = request.clone();
        let writer = LxTask::spawn("writer", async move {
            send(&mut client, &sent, MAX_REQUEST).await
        });
        let received = recv::<Request>(&mut server, MAX_REQUEST).await;
        assert_eq!(received.unwrap(), Some(request));
        writer.await.unwrap().unwrap();
        // The client has gone.
        let received = recv::<Request>(&mut server, MAX_REQUEST).await;
        assert_eq!(received.unwrap(), None);

        // A frame too long is refused unread, either way.
        let (mut client, mut server) = tokio::io::duplex(64);
        let len = u32::try_from(MAX_REQUEST + 1).unwrap();
        client.write_all(&len.to_be_bytes()).await.unwrap();
        let error = recv_frame(&mut server, MAX_REQUEST).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let long = "a".repeat(MAX_REQUEST);
        let error = send(&mut client, &long, MAX_REQUEST).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);

        // A frame that doesn't parse is refused without quoting it.
        let (mut client, mut server) = tokio::io::duplex(64);
        let json = br#"{"v":1,"session":"marker-5b1c"}"#;
        let len = u32::try_from(json.len()).unwrap();
        client.write_all(&len.to_be_bytes()).await.unwrap();
        client.write_all(json).await.unwrap();
        let error =
            recv::<Request>(&mut server, MAX_REQUEST).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!error.to_string().contains("marker-5b1c"), "{error}");
    }

    /// A frame's buffer holds the bytes that arrived, not the length the
    /// frame declares: the longest reply's, here.
    #[tokio::test]
    async fn declared_lengths_allocate_nothing() {
        let (mut client, mut server) = tokio::io::duplex(4096);
        let len = u32::try_from(MAX_REPLY).unwrap();
        client.write_all(&len.to_be_bytes()).await.unwrap();
        client.write_all(&[b' '; 1000]).await.unwrap();

        // The rest never comes.
        let len = recv_len(&mut server, MAX_REPLY).await.unwrap().unwrap();
        let mut json = Vec::new();
        let read = read_json(&mut server, len, &mut json);
        let waited = Duration::from_millis(100);
        tokio::time::timeout(waited, read).await.unwrap_err();
        assert_eq!(json.len(), 1000);
        assert!(json.capacity() < 4096, "{}", json.capacity());
    }

    /// A page in a browser in the container can reach the service's port,
    /// and every request it can make opens with a method. However the
    /// request goes on, a frame in its body included, it is refused as HTTP
    /// at its first four bytes.
    #[tokio::test]
    async fn http_is_refused_by_its_opening() {
        for method in ["GET", "HEAD", "POST", "OPTIONS", "PUT", "patch"] {
            let request = Request {
                v: PROTOCOL_VERSION,
                session: DEFAULT_SESSION.to_owned(),
                step: Step::Ping,
            };
            let frame = serde_json::to_vec(&request).unwrap();
            let mut http = format!(
                "{method} / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
                frame.len() + 4,
            )
            .into_bytes();
            http.extend(u32::try_from(frame.len()).unwrap().to_be_bytes());
            http.extend(frame);
            let mut stream = &http[..];
            let error = recv_frame(&mut stream, MAX_REQUEST).await.unwrap_err();
            assert!(error.to_string().contains("HTTP"), "{method}: {error}");
            // Nothing past the opening was read.
            assert_eq!(stream.len(), http.len() - 4, "{method}");
        }
    }
}
