//! A client of Chromium's DevTools protocol: JSON over a WebSocket, on a
//! stream to the browser's DevTools port. A command has an id, which its one
//! answer carries; an event has none. Sessions are flattened: a command for
//! a target, and each event of the target's, carries the session's id.
//! <https://chromedevtools.github.io/devtools-protocol/>
//!
//! Only what the browser tools use is typed, by hand, a command as a
//! [`Command`] and an event as an [`Event`], in a module for each domain.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use lexe_bot_agent::computer::Connection;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use tokio::{
    sync::{broadcast, oneshot},
    task::JoinHandle,
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{self, Message, protocol::WebSocketConfig},
};

/// A connection to a browser's DevTools endpoint. Dropping it closes it.
pub struct Cdp {
    sink: tokio::sync::Mutex<SplitSink<Socket, Message>>,
    /// `None` once the connection has ended.
    open: Arc<Mutex<Option<Open>>>,
    next_id: AtomicU64,
    reader: JoinHandle<()>,
    /// Whether the connection ended at a message over the longest it takes.
    too_long: Arc<AtomicBool>,
}

/// A command, with its parameters, and what the browser answers it with.
pub trait Command: Serialize {
    const METHOD: &'static str;
    type Returns: DeserializeOwned;
}

/// An event, by its method.
pub trait Event: DeserializeOwned {
    const METHOD: &'static str;
}

/// A target's flattened session.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub String);

/// An event as the browser sent it.
#[derive(Debug)]
pub struct RawEvent {
    pub method: String,
    /// The session it is of; `None` for the browser's own.
    pub session: Option<SessionId>,
    params: Box<RawValue>,
}

/// A connection's events from when they were asked for.
pub struct Events(broadcast::Receiver<Arc<RawEvent>>);

/// An answer that has no fields, or whose fields go unread.
#[derive(Debug, Deserialize)]
pub struct Empty {}

#[derive(Debug, thiserror::Error)]
pub enum CdpError {
    #[error("The browser's connection closed")]
    Closed,
    #[error("The browser didn't answer {0} in time")]
    Timeout(&'static str),
    #[error("The browser refused {method}: {message}")]
    Refused {
        method: &'static str,
        message: String,
    },
    #[error("The browser's answer to {0} is too large")]
    TooLarge(&'static str),
    #[error("The browser's answer to {method} is unreadable: {error}")]
    Unreadable {
        method: &'static str,
        error: serde_json::Error,
    },
    #[error("The browser's DevTools endpoint refused the connection: {0}")]
    Handshake(String),
}

type Socket = WebSocketStream<Connection>;

/// What an open connection holds.
struct Open {
    /// Where each command sent waits for its answer, by its id.
    waiting: HashMap<u64, oneshot::Sender<Answer>>,
    events: broadcast::Sender<Arc<RawEvent>>,
}

/// A command's answer: its result, or the error it was refused with.
type Answer = Result<Box<RawValue>, AnswerError>;

#[derive(Debug, Deserialize)]
struct AnswerError {
    message: String,
}

/// A message from the browser: an answer, with an id, or an event.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Incoming<'a> {
    id: Option<u64>,
    #[serde(borrow)]
    result: Option<&'a RawValue>,
    error: Option<AnswerError>,
    method: Option<String>,
    session_id: Option<SessionId>,
    #[serde(borrow)]
    params: Option<&'a RawValue>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Outgoing<'a, C> {
    id: u64,
    method: &'static str,
    params: &'a C,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_id: Option<&'a SessionId>,
}

impl Cdp {
    /// How long a command waits for its answer.
    pub const TIMEOUT: Duration = Duration::from_secs(30);
    /// How long the endpoint may take to accept the WebSocket.
    const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
    /// How many events wait for a slow listener before it misses the
    /// oldest.
    const BACKLOG: usize = 1024;

    /// Opens the endpoint at `path` over `stream`, which reaches the
    /// browser's DevTools port, `port`. A message over `max_message` bytes
    /// ends the connection, and fails the commands waiting as
    /// [`CdpError::TooLarge`].
    pub async fn open(
        stream: Connection,
        port: u16,
        path: &str,
        max_message: usize,
    ) -> Result<Self, CdpError> {
        // No `Origin`, which Chromium refuses unless told to take it, as a
        // page's would be.
        let url = format!("ws://127.0.0.1:{port}{path}");
        let config = WebSocketConfig::default()
            .max_message_size(Some(max_message))
            .max_frame_size(Some(max_message));
        let handshake = tokio_tungstenite::client_async_with_config(
            url,
            stream,
            Some(config),
        );
        let (socket, _) =
            tokio::time::timeout(Self::HANDSHAKE_TIMEOUT, handshake)
                .await
                .map_err(|_| {
                    CdpError::Handshake("It didn't answer".to_owned())
                })?
                .map_err(|e| CdpError::Handshake(e.to_string()))?;
        let (sink, stream) = socket.split();
        let open = Open {
            waiting: HashMap::new(),
            events: broadcast::channel(Self::BACKLOG).0,
        };
        let open = Arc::new(Mutex::new(Some(open)));
        let too_long = Arc::<AtomicBool>::default();
        let reader =
            tokio::spawn(Self::read(stream, open.clone(), too_long.clone()));
        Ok(Self {
            sink: tokio::sync::Mutex::new(sink),
            open,
            next_id: AtomicU64::new(1),
            reader,
            too_long,
        })
    }

    /// Sends `command` to the browser, or to `session`'s target, and waits
    /// for its answer, for [`Self::TIMEOUT`] at most.
    pub async fn call<C: Command>(
        &self,
        session: Option<&SessionId>,
        command: &C,
    ) -> Result<C::Returns, CdpError> {
        let (answer, _) =
            self.call_within(session, command, usize::MAX).await?;
        Ok(answer)
    }

    /// As [`Self::call`], with the answer's size in bytes as the browser
    /// sent it, which is [`CdpError::TooLarge`] if over `max_bytes`.
    pub async fn call_within<C: Command>(
        &self,
        session: Option<&SessionId>,
        command: &C,
        max_bytes: usize,
    ) -> Result<(C::Returns, usize), CdpError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        match &mut *self.open.lock().unwrap() {
            Some(open) => open.waiting.insert(id, tx),
            None => return Err(CdpError::Closed),
        };
        let _waiting = Waiting {
            open: &self.open,
            id,
        };

        let outgoing = Outgoing {
            id,
            method: C::METHOD,
            params: command,
            session_id: session,
        };
        let text = serde_json::to_string(&outgoing).expect("A command is JSON");
        let answer = async {
            let mut sink = self.sink.lock().await;
            sink.send(Message::text(text))
                .await
                .map_err(|_| CdpError::Closed)?;
            drop(sink);
            rx.await
                .map_err(|_| match self.too_long.load(Ordering::Relaxed) {
                    true => CdpError::TooLarge(C::METHOD),
                    false => CdpError::Closed,
                })
        };
        let answer = tokio::time::timeout(Self::TIMEOUT, answer)
            .await
            .map_err(|_| CdpError::Timeout(C::METHOD))??;
        let result = answer.map_err(|error| CdpError::Refused {
            method: C::METHOD,
            message: error.message,
        })?;

        let bytes = result.get().len();
        if bytes > max_bytes {
            return Err(CdpError::TooLarge(C::METHOD));
        }
        let answer = serde_json::from_str(result.get()).map_err(|error| {
            CdpError::Unreadable {
                method: C::METHOD,
                error,
            }
        })?;
        Ok((answer, bytes))
    }

    /// The events from now on, of every session.
    pub fn events(&self) -> Events {
        match &*self.open.lock().unwrap() {
            Some(open) => Events(open.events.subscribe()),
            // A channel already closed.
            None => Events(broadcast::channel(1).1),
        }
    }

    /// Whether the connection has ended.
    pub fn is_closed(&self) -> bool {
        self.open.lock().unwrap().is_none()
    }

    /// Hands each answer to its command, and each event to whoever listens,
    /// until the connection ends, which ends every wait. A message too long
    /// to take ends it, as the rest of the message is never read.
    async fn read(
        mut stream: SplitStream<Socket>,
        open: Arc<Mutex<Option<Open>>>,
        too_long: Arc<AtomicBool>,
    ) {
        while let Some(message) = stream.next().await {
            let text = match message {
                Ok(Message::Text(text)) => text,
                Ok(_) => continue,
                Err(tungstenite::Error::Capacity(_)) => {
                    too_long.store(true, Ordering::Relaxed);
                    break;
                }
                Err(_) => break,
            };
            let Ok(incoming) = serde_json::from_str::<Incoming>(&text) else {
                continue;
            };
            let mut open = open.lock().unwrap();
            let Some(open) = open.as_mut() else {
                return;
            };
            match incoming {
                Incoming {
                    id: Some(id),
                    result,
                    error,
                    ..
                } => {
                    let answer = match error {
                        Some(error) => Err(error),
                        None => Ok(helpers::owned(result)),
                    };
                    if let Some(waiting) = open.waiting.remove(&id) {
                        let _ = waiting.send(answer);
                    }
                }
                Incoming {
                    method: Some(method),
                    session_id,
                    params,
                    ..
                } => {
                    let event = RawEvent {
                        method,
                        session: session_id,
                        params: helpers::owned(params),
                    };
                    let _ = open.events.send(Arc::new(event));
                }
                _ => (),
            }
        }
        *open.lock().unwrap() = None;
    }
}

impl Drop for Cdp {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

/// A command's wait for its answer, which goes once the command is done
/// with, answered or not.
struct Waiting<'a> {
    open: &'a Mutex<Option<Open>>,
    id: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if let Some(open) = &mut *self.open.lock().unwrap() {
            open.waiting.remove(&self.id);
        }
    }
}

impl RawEvent {
    /// The event as `E`, if it is one, of `session`.
    pub fn parse<E: Event>(&self, session: Option<&SessionId>) -> Option<E> {
        if self.method != E::METHOD || self.session.as_ref() != session {
            return None;
        }
        serde_json::from_str(self.params.get()).ok()
    }
}

impl Events {
    /// The next event; `None` once the connection has ended. An event
    /// missed for being slow is skipped.
    pub async fn next(&mut self) -> Option<Arc<RawEvent>> {
        loop {
            match self.0.recv().await {
                Ok(event) => return Some(event),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}

/// The `Browser` domain.
pub mod browser {
    use super::*;

    /// `Browser.close`: closes it as a person would, saving its session.
    #[derive(Serialize)]
    pub struct Close {}

    impl Command for Close {
        const METHOD: &'static str = "Browser.close";
        type Returns = Empty;
    }

    /// `Browser.setDownloadBehavior`, for every tab.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct SetDownloadBehavior {
        pub behavior: DownloadBehavior,
        /// Whether `Browser.downloadWillBegin` and its kin are sent.
        pub events_enabled: bool,
    }

    #[derive(Copy, Clone, Debug, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub enum DownloadBehavior {
        Deny,
    }

    impl Command for SetDownloadBehavior {
        const METHOD: &'static str = "Browser.setDownloadBehavior";
        type Returns = Empty;
    }

    /// `Browser.downloadWillBegin`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct DownloadWillBegin {
        pub suggested_filename: String,
    }

    impl Event for DownloadWillBegin {
        const METHOD: &'static str = "Browser.downloadWillBegin";
    }
}

/// The `Target` domain.
pub mod target {
    use super::*;

    #[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
    #[serde(transparent)]
    pub struct TargetId(pub String);

    #[derive(Clone, Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct TargetInfo {
        pub target_id: TargetId,
        /// `page` for a tab, `iframe` for a frame of another process.
        #[serde(rename = "type")]
        pub kind: String,
        pub title: String,
        pub url: String,
    }

    /// `Target.getTargets`.
    #[derive(Serialize)]
    pub struct GetTargets {}

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Targets {
        pub target_infos: Vec<TargetInfo>,
    }

    impl Command for GetTargets {
        const METHOD: &'static str = "Target.getTargets";
        type Returns = Targets;
    }

    /// `Target.getTargetInfo`.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct GetTargetInfo {
        pub target_id: TargetId,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Info {
        pub target_info: TargetInfo,
    }

    impl Command for GetTargetInfo {
        const METHOD: &'static str = "Target.getTargetInfo";
        type Returns = Info;
    }

    /// `Target.createTarget`: a new tab.
    #[derive(Serialize)]
    pub struct CreateTarget {
        pub url: String,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Created {
        pub target_id: TargetId,
    }

    impl Command for CreateTarget {
        const METHOD: &'static str = "Target.createTarget";
        type Returns = Created;
    }

    /// `Target.attachToTarget`, in a flattened session.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct AttachToTarget {
        pub target_id: TargetId,
        pub flatten: bool,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Attached {
        pub session_id: SessionId,
    }

    impl Command for AttachToTarget {
        const METHOD: &'static str = "Target.attachToTarget";
        type Returns = Attached;
    }

    /// `Target.setAutoAttach`, sent to a session: attaches to the frames of
    /// other processes its target has and makes, each in a flattened
    /// session of its own.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct SetAutoAttach {
        pub auto_attach: bool,
        pub wait_for_debugger_on_start: bool,
        pub flatten: bool,
    }

    impl Command for SetAutoAttach {
        const METHOD: &'static str = "Target.setAutoAttach";
        type Returns = Empty;
    }

    /// `Target.attachedToTarget`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct AttachedToTarget {
        pub session_id: SessionId,
        pub target_info: TargetInfo,
    }

    impl Event for AttachedToTarget {
        const METHOD: &'static str = "Target.attachedToTarget";
    }

    /// `Target.detachedFromTarget`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct DetachedFromTarget {
        pub session_id: SessionId,
    }

    impl Event for DetachedFromTarget {
        const METHOD: &'static str = "Target.detachedFromTarget";
    }
}

/// The `Page` domain.
pub mod page {
    use super::*;

    #[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
    #[serde(transparent)]
    pub struct FrameId(pub String);

    /// A document's load, which a navigation to another document starts.
    #[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
    #[serde(transparent)]
    pub struct LoaderId(pub String);

    /// `Page.enable`.
    #[derive(Serialize)]
    pub struct Enable {}

    impl Command for Enable {
        const METHOD: &'static str = "Page.enable";
        type Returns = Empty;
    }

    /// `Page.setLifecycleEventsEnabled`.
    #[derive(Serialize)]
    pub struct SetLifecycleEventsEnabled {
        pub enabled: bool,
    }

    impl Command for SetLifecycleEventsEnabled {
        const METHOD: &'static str = "Page.setLifecycleEventsEnabled";
        type Returns = Empty;
    }

    /// `Page.navigate`, which answers once the new document is committed.
    #[derive(Serialize)]
    pub struct Navigate {
        pub url: String,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Navigated {
        /// `None` for a navigation within the document.
        pub loader_id: Option<LoaderId>,
        /// Why it failed, as `net::ERR_NAME_NOT_RESOLVED`.
        pub error_text: Option<String>,
        /// Whether it was a download, which leaves the page as it was.
        #[serde(default)]
        pub is_download: bool,
    }

    impl Command for Navigate {
        const METHOD: &'static str = "Page.navigate";
        type Returns = Navigated;
    }

    /// `Page.getFrameTree`.
    #[derive(Serialize)]
    pub struct GetFrameTree {}

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct FrameTreeAnswer {
        pub frame_tree: FrameTree,
    }

    /// A frame of the target's process, with those it holds.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct FrameTree {
        pub frame: Frame,
        #[serde(default)]
        pub child_frames: Vec<FrameTree>,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Frame {
        pub id: FrameId,
        pub loader_id: LoaderId,
        pub mime_type: String,
    }

    impl Command for GetFrameTree {
        const METHOD: &'static str = "Page.getFrameTree";
        type Returns = FrameTreeAnswer;
    }

    /// `Page.lifecycleEvent`: a step of a document's load, such as `load`
    /// or `networkAlmostIdle`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct LifecycleEvent {
        pub loader_id: LoaderId,
        pub name: String,
    }

    impl Event for LifecycleEvent {
        const METHOD: &'static str = "Page.lifecycleEvent";
    }
}

/// The `DOM` domain, for what the accessibility tree leaves out.
pub mod dom {
    use super::{page::FrameId, *};

    /// A node's id, which stays its own while its document lives.
    #[derive(Copy, Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
    #[derive(Serialize, Deserialize)]
    #[serde(transparent)]
    pub struct BackendNodeId(pub i64);

    /// `DOM.describeNode`.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct DescribeNode {
        pub backend_node_id: BackendNodeId,
    }

    #[derive(Debug, Deserialize)]
    pub struct Described {
        pub node: Node,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Node {
        /// Each attribute's name, then its value.
        #[serde(default)]
        pub attributes: Vec<String>,
    }

    impl Command for DescribeNode {
        const METHOD: &'static str = "DOM.describeNode";
        type Returns = Described;
    }

    /// `DOM.getFrameOwner`: the `iframe` element that holds a frame.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct GetFrameOwner {
        pub frame_id: FrameId,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Owner {
        pub backend_node_id: BackendNodeId,
    }

    impl Command for GetFrameOwner {
        const METHOD: &'static str = "DOM.getFrameOwner";
        type Returns = Owner;
    }
}

/// The `Accessibility` domain.
pub mod accessibility {
    use serde_json::Value;

    use super::{dom::BackendNodeId, page::FrameId, *};

    /// `Accessibility.getFullAXTree`: a frame's document, or the main
    /// frame's.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct GetFullAxTree {
        #[serde(skip_serializing_if = "Option::is_none")]
        pub frame_id: Option<FrameId>,
    }

    #[derive(Debug, Deserialize)]
    pub struct Tree {
        /// The root first.
        pub nodes: Vec<AxNode>,
    }

    impl Command for GetFullAxTree {
        const METHOD: &'static str = "Accessibility.getFullAXTree";
        type Returns = Tree;
    }

    #[derive(Clone, Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct AxNode {
        pub node_id: String,
        /// Whether a screen reader skips it, though its children may not be.
        pub ignored: bool,
        pub role: Option<AxValue>,
        pub name: Option<AxValue>,
        pub value: Option<AxValue>,
        #[serde(default)]
        pub properties: Vec<AxProperty>,
        #[serde(default)]
        pub child_ids: Vec<String>,
        #[serde(rename = "backendDOMNodeId")]
        pub backend_dom_node_id: Option<BackendNodeId>,
    }

    #[derive(Clone, Debug, Deserialize)]
    pub struct AxValue {
        pub value: Option<Value>,
    }

    /// A state, such as `checked` or `disabled`, or a property, such as a
    /// link's `url`.
    #[derive(Clone, Debug, Deserialize)]
    pub struct AxProperty {
        pub name: String,
        pub value: AxValue,
    }
}

mod helpers {
    use super::*;

    /// `raw`, owned; an empty object for none.
    pub(super) fn owned(raw: Option<&RawValue>) -> Box<RawValue> {
        match raw {
            Some(raw) => raw.to_owned(),
            None => RawValue::from_string("{}".to_owned()).expect("JSON"),
        }
    }
}

#[cfg(test)]
mod test;
