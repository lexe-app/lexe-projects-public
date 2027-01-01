//! The harness: the program that runs a turn of the agent's loop, calling
//! the model, running the tools it asks for, and calling it again.
//!
//! The log is the harness's only store, so a session is never resumed.
//! Instead, a turn runs from a path through the chat's tree ([`Turn`]), and
//! what it makes goes back into the log as nodes, in order ([`TurnSink`]).
//! While it runs, `lexebot` can stop it, steer it with a new user message, or
//! hand it the answer to a gated tool call ([`TurnControl`]).

use std::{
    collections::{BTreeMap, VecDeque},
    future,
    pin::{self, Pin},
};

use async_trait::async_trait;
use futures_channel::mpsc;
use futures_core::Stream;
use lexe_bot_core::{
    ids::{ChatId, Effort, ModelId, NodeId, WriterId},
    log::{BlobRef, Mode, Node, Payload, Prompt, RecordRef, Usage},
    session::DeltaField,
};
use lexe_crypto::ed25519;

use crate::computer::{Computer, ComputerError};

/// Runs turns of the agent's loop.
#[async_trait]
pub trait Harness: Send + Sync {
    /// Runs one turn: calls the model, runs the tool calls it makes on
    /// `computer`, and so on, until the model stops, `ctl` stops the turn,
    /// or a gated call waits for approval.
    ///
    /// Streams each item to `out` as it is made, and finishes each in the
    /// order it goes on the path. Between steps, takes what `ctl` holds: a
    /// stop ends the turn, and a steering message goes on the path as a
    /// user node where it is taken. A steer the turn doesn't take stays in
    /// `ctl`, for `lexebot` to run after it. If a steer is taken while a
    /// response's calls run, the calls that haven't run don't: each gets
    /// its node and an error result that says the user sent a message, the
    /// message follows them, and the model is called again.
    ///
    /// A tool call runs at most once. The harness runs a call only once its
    /// node is stored, and a gated call only once an approval node that
    /// allows it is stored. So a path that ends in a call that may have
    /// started, with no result after it, was interrupted: an ungated call
    /// as the head, or a gated one under an approval that allows it. `run`
    /// finishes such a call with an error result that says so, and never
    /// runs it. Once three of the turn's calls were interrupted since the
    /// user's last message, it ends with [`HarnessError::Restarts`] before
    /// its next model call.
    ///
    /// At a gated call, the harness takes the call's [`Approval`] from
    /// `ctl` and finishes it as the approval node, under the id `lexebot`
    /// drew, then runs the call, or finishes an error result if denied.
    /// Without one, it ends the turn with [`TurnEnd::Approval`], and `lexebot`
    /// runs the next turn from the same path once it has the answer. If the
    /// user sends a message instead, `lexebot` runs the next turn from the same
    /// path with the message as a steer in `ctl`. The call is then not run:
    /// the harness finishes it with an error result that says the user sent
    /// a message instead of approving it, and the message follows. `lexebot`
    /// refuses a later approval of it.
    ///
    /// A path that ends in the model's reply, as when `lexebot` restarts after
    /// storing the reply and before answering the turn's request, is read
    /// by the harness's own entry on the reply. If the reply made no tool
    /// calls, the turn is done, and `run` returns [`TurnEnd::Done`], or
    /// [`TurnEnd::Cut`] if the reply was cut off at its token limit, without
    /// calling the model. So is a path whose reply's calls have all run, one
    /// of which ended the turn
    /// ([`Tool::ends_turn`](crate::tools::Tool::ends_turn)), as its result's
    /// entry says. Otherwise, the turn goes on with the reply's calls that
    /// aren't stored.
    ///
    /// The model reads a user message's attachments on the computer, so
    /// `out` puts them there first ([`TurnSink::attach`]): those of the
    /// path's last node, if the path ends in a message, and a steer's once
    /// its node is stored. If one can't be put there, the turn ends with
    /// [`HarnessError::Attachment`], and the model isn't called.
    async fn run(
        &self,
        turn: Turn,
        computer: &dyn Computer,
        out: &mut dyn TurnSink,
        ctl: &mut TurnControl,
    ) -> Result<TurnEnd, HarnessError>;

    /// Summarizes `turn`'s path for compaction. The caller writes the
    /// summary node, which then stands for everything before it.
    async fn compact(&self, turn: Turn) -> Result<Payload, HarnessError>;
}

/// What a turn runs from.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    /// The chat the turn runs in, which a fork's path can't tell.
    pub chat: ChatId,
    /// The chat's nodes from a root to its head, which the turn continues
    /// from. Each node carries the harness's own entry, for exact replay.
    pub path: Vec<Node>,
    /// The routine of each user message of the path that a routine's run or
    /// try sent, which the person didn't write.
    pub runs: BTreeMap<NodeId, RunOf>,
    /// What a chat starts from while its path has no entries of the
    /// harness's.
    pub prompt: Prompt,
    pub model: ModelId,
    /// The reasoning effort its responses are asked at, one that `model`
    /// takes; `None` for the model's default.
    pub effort: Option<Effort>,
    /// Which tool calls are gated.
    pub mode: Mode,
    /// Whether nobody attends the turn, as in a routine's run, so that a
    /// tool may refuse what only the user should have it do
    /// ([`ToolContext::unattended`](crate::tools::ToolContext::unattended)).
    pub unattended: bool,
    /// Sections that each request of the turn adds to the end of the
    /// prompt the chat runs on, as `(name, content)`: what may change while
    /// a chat goes on, which the prompt it pinned can't hold.
    pub sections: Vec<(String, String)>,
}

/// The routine whose run or try sent a user message.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RunOf {
    /// A routine the home keeps, with its name if it has one.
    Routine { name: Option<String> },
    /// A routine since deleted.
    Deleted,
}

/// How a turn ended.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum TurnEnd {
    /// The model answered and stopped, or a call ended the turn, as a
    /// question to the user does.
    Done,
    /// The turn is done, but its last response stopped at its token limit
    /// and made no call, so what the turn shows is cut off. A turn whose
    /// first response is cut off before any text fails instead, with
    /// [`HarnessError::Unanswered`].
    Cut,
    /// [`TurnControl`] stopped it.
    Stopped,
    /// Tool call `call`, the turn's last node, waits for approval. The
    /// turn's request stays unanswered, and the chat running.
    Approval { call: NodeId },
}

/// Where a turn puts what it makes. `lexebot` streams deltas to the clients
/// that watch the chat, and appends each finished node to the log, at the
/// chat's head.
#[async_trait]
pub trait TurnSink: Send {
    /// Called before the turn asks the model for `ask`, which waits until
    /// this returns. An error ends the turn without asking.
    async fn asking(&mut self, _ask: Ask) -> Result<(), SinkError> {
        Ok(())
    }

    /// Starts an item, returning the id that its deltas and its node carry.
    fn begin(&mut self) -> NodeId;

    /// More of item `item`'s `field`. Lossy: a client that misses a delta
    /// catches up from the finished node.
    fn delta(&mut self, item: NodeId, field: DeltaField, text: &str);

    /// Stores item `item` as the next node on the path, and returns once
    /// it is stored, with its node's [`Node::at`]. `harness` is the
    /// harness's own entry for it, as JSON text. A steering message or an
    /// approval is finished under the id that `lexebot` gave it.
    async fn finish(
        &mut self,
        item: NodeId,
        payload: Payload,
        harness: Option<String>,
    ) -> Result<u64, SinkError>;

    /// What a model call that no node keeps used, as a summary's whether or
    /// not it was stored: `model` is the id the call asked for. Called after
    /// the summary's node, if any, is finished.
    async fn used(&mut self, _model: &ModelId, _usage: Usage) {}

    /// Puts `attachments`, a user message's, on the computer, each at its
    /// [`uploads::path`](crate::uploads::path), and returns once they are
    /// there.
    async fn attach(
        &mut self,
        _attachments: &[BlobRef],
    ) -> Result<(), AttachError> {
        Ok(())
    }
}

/// What a turn asks the model for.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Ask {
    /// A response, on the path.
    Response,
    /// A summary of the path, which compacts it.
    Summary,
}

/// A node that wasn't stored.
#[derive(Debug, thiserror::Error)]
#[error("Failed to save part of this chat: {0}")]
pub struct SinkError(pub String);

/// Why a message's attachments aren't on the computer.
#[derive(Debug, thiserror::Error)]
pub enum AttachError {
    /// The sink takes nothing more of the turn.
    #[error(transparent)]
    Sink(#[from] SinkError),
    /// One couldn't be put there: why, in the user's words, naming it.
    #[error("{0}")]
    Unplaced(String),
}

/// What `lexebot` tells a running turn, through a [`TurnHandle`].
#[derive(Debug)]
pub struct TurnControl {
    rx: mpsc::UnboundedReceiver<Control>,
    /// Controls taken out of order by [`Self::approval`], in order.
    held: VecDeque<Control>,
}

/// `lexebot`'s end of a [`TurnControl`].
#[derive(Clone, Debug)]
pub struct TurnHandle(mpsc::UnboundedSender<Control>);

/// Something for a running turn.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    /// End the turn.
    Stop,
    /// A user message sent while the turn runs.
    Steer(Steer),
    /// The answer to a gated tool call.
    Approval(Approval),
}

/// A user message for a running turn. `lexebot` drew the node id, so that it
/// can tie the node to the request it answers.
#[derive(Clone, Debug, PartialEq)]
pub struct Steer {
    pub node: NodeId,
    pub text: String,
    pub attachments: Vec<BlobRef>,
    pub author: WriterId,
    /// The request that sent it, which its user node names.
    pub from: Option<RecordRef>,
    /// The sender's IANA time zone, which its user node keeps.
    pub tz: Option<String>,
}

/// The answer to gated tool call `call`, from an `approve` request. `lexebot`
/// drew the approval node's id, so that it can tie the node to the request
/// it answers.
#[derive(Clone, Debug, PartialEq)]
pub struct Approval {
    pub node: NodeId,
    pub call: NodeId,
    pub allow: bool,
    /// The request's, for a signed approval.
    pub sig: Option<ed25519::Signature>,
}

/// Why a turn failed. What it finished before stays on the path.
#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    /// The model provider failed, in the user's words.
    #[error("{0}")]
    Provider(String),
    /// The provider refused the key at its cap, and no refill lifted it.
    #[error(
        "The account is out of credit. The Credits page shows how to go on."
    )]
    NoCredit,
    /// The model responded this many times since the user's last message,
    /// the most a turn takes.
    #[error("This turn was stopped after {0} steps. Say continue to go on.")]
    Steps(usize),
    /// Three of the turn's calls since the user's last message were
    /// interrupted, each by a restart of its home: the most a turn takes.
    #[error(
        "The agent's home restarted three times during this turn, so the \
         turn was stopped."
    )]
    Restarts,
    /// The turn's first response, since the user's last message, had no text
    /// and no tool call: at most a thought, which is on the path. `cut` if it
    /// stopped at its token limit.
    #[error("{}", Self::unanswered_words(*.cut))]
    Unanswered { cut: bool },
    /// The path's summary failed, for the reason given, which is for logs.
    #[error(
        "This chat got too long and couldn't be summarized. Try again, or \
         start a new chat."
    )]
    Summary(&'static str),
    #[error("Computer: {0}")]
    Computer(#[from] ComputerError),
    #[error(transparent)]
    Sink(#[from] SinkError),
    /// A message's attachment couldn't be placed or prepared.
    #[error("{0}")]
    Attachment(String),
    /// An incognito path's images are more, or larger together, than one
    /// request shows.
    #[error("This chat has too many images.")]
    TooManyImages,
    /// The path can't be run from, such as one with another harness's
    /// entries.
    #[error("Invalid turn: {0}")]
    Invalid(String),
    /// The path has an entry of a later version of this harness, which this
    /// one can't read.
    #[error(
        "A newer lexebot has continued this chat, so this lexebot can't \
         read the chat. Update lexebot to go on."
    )]
    Newer,
}

impl HarnessError {
    /// The words for a response that answered nothing, `cut` at its limit.
    fn unanswered_words(cut: bool) -> &'static str {
        match cut {
            true =>
                "The model reached its reply limit while thinking, so no \
                 answer came back. Try again.",
            false => "The model ended its reply without an answer. Try again.",
        }
    }
}

impl From<AttachError> for HarnessError {
    fn from(error: AttachError) -> Self {
        match error {
            AttachError::Sink(error) => Self::Sink(error),
            AttachError::Unplaced(why) => Self::Attachment(why),
        }
    }
}

impl TurnControl {
    /// A control and the handle that feeds it.
    pub fn new() -> (Self, TurnHandle) {
        let (tx, rx) = mpsc::unbounded();
        let held = VecDeque::new();
        (Self { rx, held }, TurnHandle(tx))
    }

    /// The next control, if one waits.
    pub fn try_recv(&mut self) -> Option<Control> {
        self.held.pop_front().or_else(|| self.rx.try_recv().ok())
    }

    /// Waits for the next control; `None` once every handle is dropped.
    /// Cancel-safe, so a harness can race it against the model's stream.
    pub async fn recv(&mut self) -> Option<Control> {
        if let Some(control) = self.held.pop_front() {
            return Some(control);
        }
        future::poll_fn(|cx| Pin::new(&mut self.rx).poll_next(cx)).await
    }

    /// Whether a steer waits.
    pub(crate) fn has_steer(&mut self) -> bool {
        while let Ok(control) = self.rx.try_recv() {
            self.held.push_back(control);
        }
        let steer = |control: &Control| matches!(control, Control::Steer(_));
        self.held.iter().any(steer)
    }

    /// Takes the approval of gated call `call`, if one waits, leaving the
    /// other controls in order.
    pub fn approval(&mut self, call: &NodeId) -> Option<Approval> {
        while let Ok(control) = self.rx.try_recv() {
            self.held.push_back(control);
        }
        let at = self.held.iter().position(|control| {
            matches!(control, Control::Approval(approval) if approval.call == *call)
        })?;
        match self.held.remove(at) {
            Some(Control::Approval(approval)) => Some(approval),
            _ => None,
        }
    }

    /// `future`'s output, unless a stop comes first, which this takes.
    /// Other controls stay, in order.
    pub(crate) async fn until_stopped<T>(
        &mut self,
        future: impl Future<Output = T>,
    ) -> Option<T> {
        if self.take_stop() {
            return None;
        }
        let mut future = pin::pin!(future);
        loop {
            tokio::select! {
                biased;
                output = &mut future => return Some(output),
                open = self.arrival() => {
                    if self.take_stop() {
                        return None;
                    }
                    if !open {
                        return Some(future.await);
                    }
                }
            }
        }
    }

    /// Waits for a control to arrive, and holds it for [`Self::try_recv`].
    /// `false` once every handle is dropped, as none can arrive then.
    /// Cancel-safe.
    async fn arrival(&mut self) -> bool {
        let control =
            future::poll_fn(|cx| Pin::new(&mut self.rx).poll_next(cx)).await;
        let arrived = control.is_some();
        self.held.extend(control);
        arrived
    }

    /// Takes a stop, if one waits, leaving the other controls in order.
    fn take_stop(&mut self) -> bool {
        while let Ok(control) = self.rx.try_recv() {
            self.held.push_back(control);
        }
        let at = self
            .held
            .iter()
            .position(|control| *control == Control::Stop);
        at.and_then(|at| self.held.remove(at)).is_some()
    }
}

impl TurnHandle {
    /// Asks the turn to stop. Returns `false` if its [`TurnControl`] is
    /// gone.
    pub fn stop(&self) -> bool {
        self.0.unbounded_send(Control::Stop).is_ok()
    }

    /// Hands the turn a steering message. Returns `false` if its
    /// [`TurnControl`] is gone, as the message is then for the next turn.
    pub fn steer(&self, steer: Steer) -> bool {
        self.0.unbounded_send(Control::Steer(steer)).is_ok()
    }

    /// Hands the turn the answer to a gated call. Returns `false` if its
    /// [`TurnControl`] is gone.
    pub fn approve(&self, approval: Approval) -> bool {
        self.0.unbounded_send(Control::Approval(approval)).is_ok()
    }
}
