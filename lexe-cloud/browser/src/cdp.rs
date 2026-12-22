//! A client of Chromium's DevTools protocol: JSON over a WebSocket, on a
//! stream to the browser's DevTools port. A command has an id, which its one
//! answer carries; an event has none. Sessions are flattened: a command for
//! a target, and each event of the target's, carries the session's id.
//! <https://chromedevtools.github.io/devtools-protocol/>
//!
//! Only what the browser tools use is typed, by hand, a command as a
//! [`Command`] and an event as an [`Event`], in a module for each domain.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use lexe_tokio::task::LxTask;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{self, Message, protocol::WebSocketConfig},
};

use super::machine::Connection;

/// A connection to a browser's DevTools endpoint. Dropping it closes it.
pub struct Cdp {
    sink: tokio::sync::Mutex<SplitSink<Socket, Message>>,
    /// `None` once the connection has ended.
    open: Arc<Mutex<Option<Open>>>,
    next_id: AtomicU64,
    reader: LxTask<()>,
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

/// A session's screencast frames ([`Cdp::frames`]), which stop going to it
/// once it is dropped.
pub struct Frames {
    receiver: mpsc::Receiver<Arc<RawEvent>>,
    open: Weak<Mutex<Option<Open>>>,
    session: SessionId,
    /// The connection's end of `receiver`, as it registered it.
    sender: mpsc::WeakSender<Arc<RawEvent>>,
}

/// An answer that has no fields, or whose fields go unread.
#[derive(Debug, Deserialize)]
pub struct Empty {}

#[derive(Debug, thiserror::Error)]
pub enum CdpError {
    #[error("The browser's connection closed")]
    Closed,
    #[error("The browser didn't answer {0} in time")]
    Timeout(&'static str),
    #[error("The target of {0} crashed before it answered")]
    Crashed(&'static str),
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
    /// Where each command sent waits for its answer, by its id, with the
    /// session it was sent to.
    waiting: HashMap<u64, (Option<SessionId>, oneshot::Sender<Answer>)>,
    events: broadcast::Sender<Arc<RawEvent>>,
    /// Where each session's screencast frames go ([`Cdp::frames`]).
    frames: HashMap<SessionId, mpsc::Sender<Arc<RawEvent>>>,
    /// The sessions whose target crashed ([`Cdp::is_crashed`]).
    crashed: HashSet<SessionId>,
}

/// A command's answer: its result, or why it has none.
type Answer = Result<Box<RawValue>, Unanswered>;

/// Why a command has no result.
enum Unanswered {
    Refused(AnswerError),
    /// Its target crashed as it waited, and would answer only once it went
    /// elsewhere.
    Crashed,
}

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
    /// The most bytes of an event's parameters kept, so that the backlog
    /// stays small whatever a page does. A longer event is dropped, but for
    /// those in [`Self::KEPT_WHOLE`].
    const MAX_EVENT: usize = 64 << 10;
    /// The events kept whatever their size: a dialog blocks its page until
    /// it is answered, and a page opens one at a time.
    const KEPT_WHOLE: &[&str] = &["Page.javascriptDialogOpening"];
    /// How many screencast frames wait for a session's listener. The
    /// browser sends the next only once the last few are acknowledged, so
    /// a frame is dropped only past what it may send unacknowledged.
    const FRAMES_BACKLOG: usize = 4;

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
            frames: HashMap::new(),
            crashed: HashSet::new(),
        };
        let open = Arc::new(Mutex::new(Some(open)));
        let too_long = Arc::<AtomicBool>::default();
        let read = Self::read(stream, open.clone(), too_long.clone());
        let reader = LxTask::spawn_unlogged("cdp reader", read);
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
    /// sent it, which is [`CdpError::TooLarge`] if over `max_bytes`. A
    /// command of a target that crashes as it waits fails at once, as
    /// [`CdpError::Crashed`].
    pub async fn call_within<C: Command>(
        &self,
        session: Option<&SessionId>,
        command: &C,
        max_bytes: usize,
    ) -> Result<(C::Returns, usize), CdpError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        match &mut *self.open.lock().unwrap() {
            Some(open) => open.waiting.insert(id, (session.cloned(), tx)),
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
        let result = answer.map_err(|unanswered| match unanswered {
            Unanswered::Refused(error) => CdpError::Refused {
                method: C::METHOD,
                message: error.message,
            },
            Unanswered::Crashed => CdpError::Crashed(C::METHOD),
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

    /// `session`'s screencast frames from now on, which go nowhere else, so
    /// that a frame, larger than other events, is kept only until taken.
    /// They end with the connection, or once another call takes them.
    pub fn frames(&self, session: &SessionId) -> Frames {
        let (tx, rx) = mpsc::channel(Self::FRAMES_BACKLOG);
        let sender = tx.downgrade();
        if let Some(open) = &mut *self.open.lock().unwrap() {
            open.frames.insert(session.clone(), tx);
        }
        Frames {
            receiver: rx,
            open: Arc::downgrade(&self.open),
            session: session.clone(),
            sender,
        }
    }

    /// How many sessions' frames go to a listener ([`Self::frames`]).
    #[cfg(test)]
    pub fn frames_listened(&self) -> usize {
        let open = self.open.lock().unwrap();
        open.as_ref().map_or(0, |open| open.frames.len())
    }

    /// Whether the connection has ended.
    pub fn is_closed(&self) -> bool {
        self.open.lock().unwrap().is_none()
    }

    /// Whether `session`'s target crashed, and hasn't gone elsewhere since:
    /// what its page would answer goes unanswered until it does, but what
    /// the browser answers, as a navigation or a reload, still goes out.
    pub fn is_crashed(&self, session: &SessionId) -> bool {
        match &*self.open.lock().unwrap() {
            Some(open) => open.crashed.contains(session),
            None => false,
        }
    }

    /// Hands each answer to its command, and each event to whoever listens,
    /// until the connection ends, which ends every wait. A message too long
    /// to take ends it, as the rest of the message is never read. An event
    /// over [`Self::MAX_EVENT`] is dropped. A target's crash fails the
    /// commands waiting on its session ([`Open::note_crash`]).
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
                        Some(error) => Err(Unanswered::Refused(error)),
                        None => Ok(helpers::owned(result)),
                    };
                    if let Some((_, waiting)) = open.waiting.remove(&id) {
                        let _ = waiting.send(answer);
                    }
                }
                Incoming {
                    method: Some(method),
                    session_id: Some(session),
                    params,
                    ..
                } if method == page::ScreencastFrame::METHOD => {
                    let Some(frames) = open.frames.get(&session) else {
                        continue;
                    };
                    let event = RawEvent {
                        method,
                        session: Some(session.clone()),
                        params: helpers::owned(params),
                    };
                    let sent = frames.try_send(Arc::new(event));
                    if let Err(mpsc::error::TrySendError::Closed(_)) = sent {
                        open.frames.remove(&session);
                    }
                }
                Incoming {
                    method: Some(method),
                    session_id,
                    params,
                    ..
                } => {
                    open.note_crash(&method, session_id.as_ref(), params);
                    let long = params.is_some_and(|params| {
                        params.get().len() > Self::MAX_EVENT
                    });
                    if long && !Self::KEPT_WHOLE.contains(&method.as_str()) {
                        continue;
                    }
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

impl Open {
    /// Keeps [`Self::crashed`] as `method`, an event of `session`'s, says.
    /// A crash fails the commands waiting on the session, which its target
    /// would answer only once it went elsewhere. A detached session is
    /// forgotten, so that the set holds only sessions attached.
    fn note_crash(
        &mut self,
        method: &str,
        session: Option<&SessionId>,
        params: Option<&RawValue>,
    ) {
        match (method, session) {
            (inspector::TargetCrashed::METHOD, Some(session)) => {
                self.crashed.insert(session.clone());
                let crashed = self
                    .waiting
                    .extract_if(|_, (on, _)| on.as_ref() == Some(session));
                for (_, (_, waiting)) in crashed {
                    let _ = waiting.send(Err(Unanswered::Crashed));
                }
            }
            (inspector::TargetReloadedAfterCrash::METHOD, Some(session)) => {
                self.crashed.remove(session);
            }
            (target::DetachedFromTarget::METHOD, _) => {
                let params = params.map(RawValue::get).unwrap_or_default();
                let detached =
                    serde_json::from_str::<target::DetachedFromTarget>(params);
                if let Ok(detached) = detached {
                    self.crashed.remove(&detached.session_id);
                }
            }
            _ => (),
        }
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

impl Frames {
    /// The next frame; `None` once they end.
    pub async fn recv(&mut self) -> Option<Arc<RawEvent>> {
        self.receiver.recv().await
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        let Some(open) = self.open.upgrade() else {
            return;
        };
        let Ok(mut open) = open.lock() else {
            return;
        };
        let Some(open) = open.as_mut() else {
            return;
        };
        // Unless another call took the session's frames since.
        let ours = self.sender.upgrade();
        let registered = open.frames.get(&self.session);
        if let Some(ours) = ours
            && registered.is_some_and(|sender| sender.same_channel(&ours))
        {
            open.frames.remove(&self.session);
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
        /// The folder that [`DownloadBehavior::AllowAndName`] saves into.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub download_path: Option<String>,
        /// Whether `Browser.downloadWillBegin` and its kin are sent.
        pub events_enabled: bool,
    }

    #[derive(Copy, Clone, Debug, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub enum DownloadBehavior {
        /// Saves each file without asking where, named by its id, which no
        /// other file has.
        AllowAndName,
        /// Cancels each download as it begins, and those still coming.
        Deny,
    }

    impl Command for SetDownloadBehavior {
        const METHOD: &'static str = "Browser.setDownloadBehavior";
        type Returns = Empty;
    }

    /// `Browser.cancelDownload`: cancels a download still coming, and
    /// removes what of it was saved. A download done stays.
    #[derive(Serialize)]
    pub struct CancelDownload {
        pub guid: String,
    }

    impl Command for CancelDownload {
        const METHOD: &'static str = "Browser.cancelDownload";
        type Returns = Empty;
    }

    /// `Browser.downloadWillBegin`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct DownloadWillBegin {
        pub guid: String,
        pub suggested_filename: String,
    }

    impl Event for DownloadWillBegin {
        const METHOD: &'static str = "Browser.downloadWillBegin";
    }

    /// `Browser.downloadProgress`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct DownloadProgress {
        pub guid: String,
        /// Its size as the site declared it; 0 if the site didn't.
        pub total_bytes: f64,
        pub received_bytes: f64,
        /// `inProgress`, `completed` or `canceled`.
        pub state: String,
        /// The file it was saved as, once completed, if the browser says.
        pub file_path: Option<String>,
    }

    impl Event for DownloadProgress {
        const METHOD: &'static str = "Browser.downloadProgress";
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
        /// The tab whose page opened it, if one did.
        pub opener_id: Option<TargetId>,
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

    /// `Target.closeTarget`.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct CloseTarget {
        pub target_id: TargetId,
    }

    #[derive(Debug, Deserialize)]
    pub struct Closed {
        /// Whether it closed: `None` from a browser that no longer says,
        /// as the field is deprecated.
        pub success: Option<bool>,
    }

    impl Command for CloseTarget {
        const METHOD: &'static str = "Target.closeTarget";
        type Returns = Closed;
    }

    /// `Target.activateTarget`: brings a tab to the front.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ActivateTarget {
        pub target_id: TargetId,
    }

    impl Command for ActivateTarget {
        const METHOD: &'static str = "Target.activateTarget";
        type Returns = Empty;
    }

    /// `Target.setDiscoverTargets`, for [`TargetCreated`] and
    /// [`TargetDestroyed`].
    #[derive(Serialize)]
    pub struct SetDiscoverTargets {
        pub discover: bool,
    }

    impl Command for SetDiscoverTargets {
        const METHOD: &'static str = "Target.setDiscoverTargets";
        type Returns = Empty;
    }

    /// `Target.targetCreated`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct TargetCreated {
        pub target_info: TargetInfo,
    }

    impl Event for TargetCreated {
        const METHOD: &'static str = "Target.targetCreated";
    }

    /// `Target.targetDestroyed`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct TargetDestroyed {
        pub target_id: TargetId,
    }

    impl Event for TargetDestroyed {
        const METHOD: &'static str = "Target.targetDestroyed";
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

    /// `Target.detachFromTarget`.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct DetachFromTarget {
        pub session_id: SessionId,
    }

    impl Command for DetachFromTarget {
        const METHOD: &'static str = "Target.detachFromTarget";
        type Returns = Empty;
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

    /// `Page.captureScreenshot`, which answers once the page is drawn anew.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct CaptureScreenshot {
        pub format: &'static str,
        pub optimize_for_speed: bool,
        pub quality: u8,
    }

    impl Command for CaptureScreenshot {
        const METHOD: &'static str = "Page.captureScreenshot";
        type Returns = Empty;
    }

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
        pub url: String,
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
        pub frame_id: FrameId,
        pub loader_id: LoaderId,
        pub name: String,
    }

    impl Event for LifecycleEvent {
        const METHOD: &'static str = "Page.lifecycleEvent";
    }

    /// `Page.frameStartedLoading`: a navigation to another document began.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct FrameStartedLoading {
        pub frame_id: FrameId,
    }

    impl Event for FrameStartedLoading {
        const METHOD: &'static str = "Page.frameStartedLoading";
    }

    /// `Page.frameStoppedLoading`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct FrameStoppedLoading {
        pub frame_id: FrameId,
    }

    impl Event for FrameStoppedLoading {
        const METHOD: &'static str = "Page.frameStoppedLoading";
    }

    /// `Page.javascriptDialogOpening`, which blocks the page until it is
    /// answered.
    #[derive(Debug, Deserialize)]
    pub struct JavascriptDialogOpening {
        pub message: String,
        /// `alert`, `confirm`, `prompt` or `beforeunload`.
        #[serde(rename = "type")]
        pub kind: String,
    }

    impl Event for JavascriptDialogOpening {
        const METHOD: &'static str = "Page.javascriptDialogOpening";
    }

    /// `Page.handleJavaScriptDialog`.
    #[derive(Serialize)]
    pub struct HandleJavaScriptDialog {
        pub accept: bool,
    }

    impl Command for HandleJavaScriptDialog {
        const METHOD: &'static str = "Page.handleJavaScriptDialog";
        type Returns = Empty;
    }

    /// `Page.getNavigationHistory`.
    #[derive(Serialize)]
    pub struct GetNavigationHistory {}

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct History {
        pub current_index: usize,
        pub entries: Vec<HistoryEntry>,
    }

    #[derive(Debug, Deserialize)]
    pub struct HistoryEntry {
        pub id: i64,
    }

    impl Command for GetNavigationHistory {
        const METHOD: &'static str = "Page.getNavigationHistory";
        type Returns = History;
    }

    /// `Page.navigateToHistoryEntry`.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct NavigateToHistoryEntry {
        pub entry_id: i64,
    }

    impl Command for NavigateToHistoryEntry {
        const METHOD: &'static str = "Page.navigateToHistoryEntry";
        type Returns = Empty;
    }

    /// `Page.reload`, from the browser's cache where it may.
    #[derive(Serialize)]
    pub struct Reload {}

    impl Command for Reload {
        const METHOD: &'static str = "Page.reload";
        type Returns = Empty;
    }

    /// `Page.setInterceptFileChooserDialog`: a file chooser the page opens
    /// is [`FileChooserOpened`] instead of a window.
    #[derive(Serialize)]
    pub struct SetInterceptFileChooserDialog {
        pub enabled: bool,
    }

    impl Command for SetInterceptFileChooserDialog {
        const METHOD: &'static str = "Page.setInterceptFileChooserDialog";
        type Returns = Empty;
    }

    /// `Page.startScreencast`: a frame of the page each time it paints, as
    /// a JPEG of `quality`, scaled to fit `max_width` and `max_height`, sent
    /// once the frames before it are acknowledged.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct StartScreencast {
        pub format: &'static str,
        pub quality: u8,
        pub max_width: u32,
        pub max_height: u32,
    }

    impl Command for StartScreencast {
        const METHOD: &'static str = "Page.startScreencast";
        type Returns = Empty;
    }

    #[derive(Serialize)]
    pub struct StopScreencast {}

    impl Command for StopScreencast {
        const METHOD: &'static str = "Page.stopScreencast";
        type Returns = Empty;
    }

    /// `Page.screencastFrame`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ScreencastFrame {
        /// The picture, base64.
        pub data: String,
        pub metadata: ScreencastFrameMetadata,
        /// What its acknowledgement names.
        pub session_id: i64,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ScreencastFrameMetadata {
        /// The viewport, in CSS pixels.
        pub device_width: f64,
        pub device_height: f64,
    }

    impl Event for ScreencastFrame {
        const METHOD: &'static str = "Page.screencastFrame";
    }

    /// `Page.screencastFrameAck`, which lets the next frame come.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ScreencastFrameAck {
        pub session_id: i64,
    }

    impl Command for ScreencastFrameAck {
        const METHOD: &'static str = "Page.screencastFrameAck";
        type Returns = Empty;
    }

    /// `Page.getLayoutMetrics`.
    #[derive(Serialize)]
    pub struct GetLayoutMetrics {}

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct LayoutMetrics {
        pub css_layout_viewport: LayoutViewport,
        pub css_visual_viewport: VisualViewport,
    }

    /// The viewport, in CSS pixels.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct LayoutViewport {
        pub client_width: f64,
        pub client_height: f64,
    }

    /// Where the part of the page that shows begins in the document, in CSS
    /// pixels.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct VisualViewport {
        pub page_x: f64,
        pub page_y: f64,
    }

    impl Command for GetLayoutMetrics {
        const METHOD: &'static str = "Page.getLayoutMetrics";
        type Returns = LayoutMetrics;
    }

    /// `Page.fileChooserOpened`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct FileChooserOpened {
        /// The file field it is for, unless a script asked for files.
        pub backend_node_id: Option<super::dom::BackendNodeId>,
    }

    impl Event for FileChooserOpened {
        const METHOD: &'static str = "Page.fileChooserOpened";
    }
}

/// The `DOM` domain, for what the accessibility tree leaves out.
pub mod dom {
    use super::{
        page::{self, FrameId},
        *,
    };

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
        /// Its tag, in capitals, as `INPUT`.
        pub node_name: String,
        /// Each attribute's name, then its value.
        #[serde(default)]
        pub attributes: Vec<String>,
    }

    impl Command for DescribeNode {
        const METHOD: &'static str = "DOM.describeNode";
        type Returns = Described;
    }

    /// `DOM.describeNode` of a node and those under it, to `depth`, through
    /// shadow roots, frames' documents and templates' contents if `pierce`.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct DescribeTree {
        pub backend_node_id: BackendNodeId,
        /// -1 for all.
        pub depth: i32,
        pub pierce: bool,
    }

    #[derive(Debug, Deserialize)]
    pub struct DescribedTree {
        /// A [`TreeNode`].
        pub node: Box<RawValue>,
    }

    /// A node of a [`DescribedTree`], with those under it left unparsed: a
    /// page may nest them deeper than a parse may recurse.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct TreeNode<'a> {
        pub backend_node_id: BackendNodeId,
        /// 1 for an element, 9 for a document, 11 for a shadow root.
        pub node_type: u32,
        /// An element's tag, in capitals in an HTML document.
        pub node_name: String,
        /// Each attribute's name, then its value.
        #[serde(default)]
        pub attributes: Vec<String>,
        #[serde(default, borrow)]
        pub children: Vec<&'a RawValue>,
        #[serde(default, borrow)]
        pub shadow_roots: Vec<&'a RawValue>,
        /// A shadow root's kind: `user-agent`, `open` or `closed`.
        pub shadow_root_type: Option<String>,
    }

    impl Command for DescribeTree {
        const METHOD: &'static str = "DOM.describeNode";
        type Returns = DescribedTree;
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

    /// `DOM.scrollIntoViewIfNeeded`.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ScrollIntoViewIfNeeded {
        pub backend_node_id: BackendNodeId,
    }

    impl Command for ScrollIntoViewIfNeeded {
        const METHOD: &'static str = "DOM.scrollIntoViewIfNeeded";
        type Returns = Empty;
    }

    /// `DOM.getContentQuads`: where a node shows, in its process's main
    /// frame's viewport, in CSS pixels.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct GetContentQuads {
        pub backend_node_id: BackendNodeId,
    }

    #[derive(Debug, Deserialize)]
    pub struct Quads {
        /// Each quad's corners, as `x1, y1, x2, y2, x3, y3, x4, y4`.
        pub quads: Vec<Vec<f64>>,
    }

    impl Command for GetContentQuads {
        const METHOD: &'static str = "DOM.getContentQuads";
        type Returns = Quads;
    }

    /// `DOM.getBoxModel`.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct GetBoxModel {
        pub backend_node_id: BackendNodeId,
    }

    #[derive(Debug, Deserialize)]
    pub struct BoxModelAnswer {
        pub model: BoxModel,
    }

    #[derive(Debug, Deserialize)]
    pub struct BoxModel {
        /// Its content box's corners, as [`Quads::quads`]' are.
        pub content: Vec<f64>,
    }

    impl Command for GetBoxModel {
        const METHOD: &'static str = "DOM.getBoxModel";
        type Returns = BoxModelAnswer;
    }

    /// `DOM.getNodeForLocation`: what a click at a point would reach.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct GetNodeForLocation {
        pub x: i64,
        pub y: i64,
        pub include_user_agent_shadow_dom: bool,
        pub ignore_pointer_events_none: bool,
    }

    impl GetNodeForLocation {
        /// What a click at `(x, y)` of the viewport would reach. The hit
        /// test takes a point of the document, so `shown`, where the
        /// viewport's part of it begins, is added.
        pub fn at((x, y): (f64, f64), shown: &page::VisualViewport) -> Self {
            Self {
                x: (x + shown.page_x).round() as i64,
                y: (y + shown.page_y).round() as i64,
                include_user_agent_shadow_dom: false,
                ignore_pointer_events_none: false,
            }
        }
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Location {
        pub backend_node_id: BackendNodeId,
    }

    impl Command for GetNodeForLocation {
        const METHOD: &'static str = "DOM.getNodeForLocation";
        type Returns = Location;
    }

    /// `DOM.focus`.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Focus {
        pub backend_node_id: BackendNodeId,
    }

    impl Command for Focus {
        const METHOD: &'static str = "DOM.focus";
        type Returns = Empty;
    }

    /// `DOM.setFileInputFiles`: the files of a file field, as a file
    /// chooser sets them.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct SetFileInputFiles {
        pub files: Vec<String>,
        pub backend_node_id: BackendNodeId,
    }

    impl Command for SetFileInputFiles {
        const METHOD: &'static str = "DOM.setFileInputFiles";
        type Returns = Empty;
    }
}

/// The `Input` domain: a person's mouse and keyboard.
pub mod input {
    use super::*;

    /// `Input.dispatchMouseEvent`, at a point of the tab's viewport, in CSS
    /// pixels.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct DispatchMouseEvent {
        #[serde(rename = "type")]
        pub kind: MouseEventKind,
        pub x: f64,
        pub y: f64,
        /// `left`, `middle` or `right`, or `none` for a move.
        pub button: &'static str,
        /// The buttons held, as a bit for each: 1 for the left, 2 the
        /// right, 4 the middle.
        pub buttons: u32,
        pub click_count: u32,
        /// The keys held, as [`DispatchKeyEvent::modifiers`].
        #[serde(skip_serializing_if = "is_zero")]
        pub modifiers: u32,
        /// How far a wheel turned, in CSS pixels.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub delta_x: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub delta_y: Option<f64>,
    }

    #[derive(Copy, Clone, Debug, Serialize)]
    pub enum MouseEventKind {
        #[serde(rename = "mouseMoved")]
        Moved,
        #[serde(rename = "mousePressed")]
        Pressed,
        #[serde(rename = "mouseReleased")]
        Released,
        #[serde(rename = "mouseWheel")]
        Wheel,
    }

    impl Command for DispatchMouseEvent {
        const METHOD: &'static str = "Input.dispatchMouseEvent";
        type Returns = Empty;
    }

    /// `Input.dispatchKeyEvent`, to what has the focus.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct DispatchKeyEvent {
        #[serde(rename = "type")]
        pub kind: KeyEventKind,
        pub key: Cow<'static, str>,
        pub code: Cow<'static, str>,
        pub windows_virtual_key_code: u32,
        /// What it types, if it types something.
        #[serde(skip_serializing_if = "Option::is_none")]
        pub text: Option<Cow<'static, str>>,
        /// The keys held, as a bit for each: 1 for Alt, 2 Control, 4 Meta,
        /// 8 Shift.
        pub modifiers: u32,
        /// Editing commands to run, as `selectAll`.
        #[serde(skip_serializing_if = "<[_]>::is_empty")]
        pub commands: &'static [&'static str],
    }

    #[derive(Copy, Clone, Debug, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub enum KeyEventKind {
        /// A key that types something.
        KeyDown,
        /// A key that types nothing.
        RawKeyDown,
        KeyUp,
    }

    impl Command for DispatchKeyEvent {
        const METHOD: &'static str = "Input.dispatchKeyEvent";
        type Returns = Empty;
    }

    /// `Input.insertText`: text as a keyboard's input method types it, into
    /// what has the focus.
    #[derive(Serialize)]
    pub struct InsertText {
        pub text: String,
    }

    impl Command for InsertText {
        const METHOD: &'static str = "Input.insertText";
        type Returns = Empty;
    }

    fn is_zero(n: &u32) -> bool {
        *n == 0
    }
}

/// The `Network` domain, for when a page's requests are done.
pub mod network {
    use super::*;

    /// `Network.enable`, keeping no request's or response's body.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Enable {
        pub max_total_buffer_size: u64,
        pub max_resource_buffer_size: u64,
        pub max_post_data_size: u64,
    }

    impl Command for Enable {
        const METHOD: &'static str = "Network.enable";
        type Returns = Empty;
    }

    /// `Network.requestWillBeSent`, also sent for each redirect.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct RequestWillBeSent {
        pub request_id: String,
    }

    impl Event for RequestWillBeSent {
        const METHOD: &'static str = "Network.requestWillBeSent";
    }

    /// `Network.loadingFinished`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct LoadingFinished {
        pub request_id: String,
    }

    impl Event for LoadingFinished {
        const METHOD: &'static str = "Network.loadingFinished";
    }

    /// `Network.loadingFailed`.
    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct LoadingFailed {
        pub request_id: String,
    }

    impl Event for LoadingFailed {
        const METHOD: &'static str = "Network.loadingFailed";
    }
}

/// The `Inspector` domain.
pub mod inspector {
    use super::*;

    /// `Inspector.enable`, which has a target that crashed before it say so
    /// at once ([`TargetCrashed`]).
    #[derive(Serialize)]
    pub struct Enable {}

    impl Command for Enable {
        const METHOD: &'static str = "Inspector.enable";
        type Returns = Empty;
    }

    /// `Inspector.targetCrashed`: the session's target crashed, as when its
    /// renderer is killed. It answers no command its page would until it
    /// goes elsewhere.
    #[derive(Debug, Deserialize)]
    pub struct TargetCrashed {}

    impl Event for TargetCrashed {
        const METHOD: &'static str = "Inspector.targetCrashed";
    }

    /// `Inspector.targetReloadedAfterCrash`: the session's target, crashed,
    /// went elsewhere, with a renderer of its own again.
    #[derive(Debug, Deserialize)]
    pub struct TargetReloadedAfterCrash {}

    impl Event for TargetReloadedAfterCrash {
        const METHOD: &'static str = "Inspector.targetReloadedAfterCrash";
    }
}

/// The `Memory` domain, for how large a page is before its tree is read.
pub mod memory {
    use super::*;

    /// `Memory.getDOMCounters`: the DOM nodes a target's renderer process
    /// holds, of every document in it. It needs no `enable` and runs no
    /// script in a page.
    #[derive(Serialize)]
    pub struct GetDomCounters {}

    #[derive(Debug, Deserialize)]
    pub struct DomCounters {
        pub nodes: u64,
    }

    impl Command for GetDomCounters {
        const METHOD: &'static str = "Memory.getDOMCounters";
        type Returns = DomCounters;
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

    /// `Accessibility.getPartialAXTree`: a node's, then, if
    /// `fetch_relatives`, its ancestors', siblings' and children's.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct GetPartialAxTree {
        pub backend_node_id: BackendNodeId,
        pub fetch_relatives: bool,
    }

    impl Command for GetPartialAxTree {
        const METHOD: &'static str = "Accessibility.getPartialAXTree";
        type Returns = Tree;
    }

    /// `Accessibility.queryAXTree`: the nodes of a role under a node.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct QueryAxTree {
        pub backend_node_id: BackendNodeId,
        pub role: String,
    }

    impl Command for QueryAxTree {
        const METHOD: &'static str = "Accessibility.queryAXTree";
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
        pub parent_id: Option<String>,
        #[serde(rename = "backendDOMNodeId")]
        pub backend_dom_node_id: Option<BackendNodeId>,
        /// For a document's root, its frame.
        pub frame_id: Option<FrameId>,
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

/// The commands that only the steps of the feature `raw-page` send, of
/// each domain, which read the page as it is.
#[cfg(any(test, feature = "raw-page"))]
pub mod raw {
    use serde_json::Value;

    use super::*;

    /// `Page.captureScreenshot` of a PNG, of the viewport or of `clip`.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct CaptureScreenshot {
        pub format: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub clip: Option<Clip>,
        pub capture_beyond_viewport: bool,
    }

    /// A part of the page, in CSS pixels.
    #[derive(Serialize)]
    pub struct Clip {
        pub x: f64,
        pub y: f64,
        pub width: f64,
        pub height: f64,
        pub scale: f64,
    }

    /// The picture, as the browser's base64.
    #[derive(Deserialize)]
    pub struct Screenshot {
        pub data: String,
    }

    impl Command for CaptureScreenshot {
        const METHOD: &'static str = "Page.captureScreenshot";
        type Returns = Screenshot;
    }

    /// `Page.getLayoutMetrics`, for the size of the whole page.
    #[derive(Serialize)]
    pub struct GetContentSize {}

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ContentMetrics {
        pub css_content_size: ContentSize,
    }

    /// The page's size, in CSS pixels.
    #[derive(Debug, Deserialize)]
    pub struct ContentSize {
        pub width: f64,
        pub height: f64,
    }

    impl Command for GetContentSize {
        const METHOD: &'static str = "Page.getLayoutMetrics";
        type Returns = ContentMetrics;
    }

    /// A node's id in the `DOM` domain's view of the document, which a
    /// `DOM.getDocument` gives anew. 0 is none.
    #[derive(Copy, Clone, Debug, Serialize, Deserialize)]
    #[serde(transparent)]
    pub struct NodeId(pub i64);

    /// `DOM.getDocument`, the main frame's, without its children.
    #[derive(Serialize)]
    pub struct GetDocument {
        pub depth: i32,
    }

    #[derive(Debug, Deserialize)]
    pub struct Document {
        pub root: Root,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Root {
        pub node_id: NodeId,
    }

    impl Command for GetDocument {
        const METHOD: &'static str = "DOM.getDocument";
        type Returns = Document;
    }

    /// `DOM.querySelector`: the first node under `node_id` that `selector`
    /// matches.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct QuerySelector {
        pub node_id: NodeId,
        pub selector: String,
    }

    #[derive(Debug, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Selected {
        pub node_id: NodeId,
    }

    impl Command for QuerySelector {
        const METHOD: &'static str = "DOM.querySelector";
        type Returns = Selected;
    }

    /// `Runtime.evaluate` of `expression` in the main frame, its result
    /// given as JSON, once a promise it gives settles.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Evaluate {
        pub expression: String,
        pub return_by_value: bool,
        pub await_promise: bool,
        pub user_gesture: bool,
        /// How long it may run before the browser ends it, in ms; not
        /// counting the wait for a promise.
        pub timeout: f64,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Evaluated {
        pub result: RemoteObject,
        pub exception_details: Option<ExceptionDetails>,
    }

    /// A value of the page's.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct RemoteObject {
        /// As JSON, unless it is `undefined` or has no JSON.
        pub value: Option<Value>,
        /// What has no JSON, as `NaN`, `-0` or `1n`.
        pub unserializable_value: Option<String>,
        pub description: Option<String>,
    }

    /// What the expression threw.
    #[derive(Deserialize)]
    pub struct ExceptionDetails {
        pub text: String,
        pub exception: Option<RemoteObject>,
    }

    impl Command for Evaluate {
        const METHOD: &'static str = "Runtime.evaluate";
        type Returns = Evaluated;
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
