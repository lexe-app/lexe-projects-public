//! The tools the model calls. `lexebot` adds its own to the ones here: those
//! that act on the [`Computer`], `read`, `shell`, `edit`, `write`, `search`
//! and `list`, whose descriptions, schemas and output limits are Pi's, which
//! models have been tuned against (see `THIRD-PARTY.md`); and `ask_user`,
//! which asks the user to choose.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use async_trait::async_trait;
use jiff::{Timestamp, tz::TimeZone};
use lexe_bot_core::{
    ids::{ChatId, NodeId},
    log::{BlobRef, Gate, GateReason, Mode, RecordRef},
    session::DeltaField,
};
use serde_json::{Value, json};

use crate::{
    computer::{self, Computer, ComputerError},
    harness::TurnSink,
};

pub mod args;
pub mod ask;
pub mod edit;
pub mod list;
pub mod read;
pub mod search;
pub mod shell;
pub mod truncate;
pub mod write;

/// A tool the model can call.
#[async_trait]
pub trait Tool: Send + Sync {
    /// The name the model calls it by.
    fn name(&self) -> &str;

    /// What it does, for the model.
    fn description(&self) -> &str;

    /// The JSON schema of its input.
    fn schema(&self) -> Value;

    /// What a call with `input` waits for before it runs, in `mode`.
    fn gate(&self, mode: Mode, input: &Value) -> Option<Gate>;

    /// The [`GateReason`] a call with `input` gives in `mode`, if any.
    fn gate_reason(&self, _mode: Mode, _input: &Value) -> Option<GateReason> {
        None
    }

    /// A line on it for the system prompt's list of tools, if it is listed.
    fn snippet(&self) -> Option<&str> {
        None
    }

    /// Rules for using it, for the system prompt.
    fn guidelines(&self) -> &[&str] {
        &[]
    }

    /// Whether a new chat is told of it: its declaration, its line in the
    /// list of tools and its rules. A tool that a harness holds and doesn't
    /// declare still answers a call, which a chat that began while it was
    /// declared may make.
    fn declared(&self) -> bool {
        true
    }

    /// Whether a call runs a program on the computer, which no check of
    /// the paths it is given can see into.
    fn runs_programs(&self) -> bool {
        false
    }

    /// Whether it works on the computer, so that a harness
    /// [`without_computer`] leaves it out.
    ///
    /// [`without_computer`]: crate::agent::AgentHarness::without_computer
    fn needs_computer(&self) -> bool {
        false
    }

    /// Whether a call that runs to its end ends the turn, as a question to
    /// the user does: once the response's other calls have run, the model
    /// isn't called again until the user sends a message.
    fn ends_turn(&self) -> bool {
        false
    }

    /// Whether a stop may cancel a call once it runs. A call that can't be
    /// left halfway, such as a payment, can't be, and the stop waits for
    /// it.
    fn cancellable(&self) -> bool {
        true
    }

    /// How many web pages a call with `input` reads, as far as the input
    /// shows. The harness counts them toward asking the model to tell the
    /// user what it found.
    fn pages_read(&self, _input: &Value) -> usize {
        0
    }

    /// Waits until a call's gate may be read and the call run. It is
    /// awaited before the gate and again before the run, so a wait that
    /// ended should end at once the next time. A stop ends the wait, and the
    /// turn, whether or not the call is cancellable.
    async fn ready(&self) {}

    /// What a gated call with `input` binds its approval to, and what it
    /// will do, as [`Bound`] says, read on `computer` when the call is
    /// planned, before anyone is asked, in the chat whose root is `chat`
    /// and for a user in IANA zone `time_zone`, as [`ToolContext::chat`]
    /// and [`ToolContext::time_zone`] give them. A failure fails the call,
    /// and nobody is asked.
    async fn bind(
        &self,
        _input: &Value,
        _computer: &dyn Computer,
        _chat: Option<NodeId>,
        _time_zone: Option<&str>,
    ) -> Result<Bound, ToolError> {
        Ok(Bound::default())
    }

    /// Runs a call with `input`, returning what the model reads of it.
    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError>;
}

/// What a tool says of a gated call when it is planned, before anyone is
/// asked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bound {
    /// What the approval covers besides the call's input, such as the
    /// hashes of the files it sends. The harness keeps it on the call's
    /// node, so it outlasts a restart, and the run reads it as
    /// [`ToolContext::bound`]. `Null` binds nothing more.
    pub value: Value,
    /// What the call will do, in plain words for the user who is asked,
    /// as the tool knows it from what it read; none if its input says it
    /// all.
    pub preview: Option<String>,
}

/// What a running call acts through.
pub struct ToolContext<'a> {
    computer: &'a dyn Computer,
    out: &'a mut dyn TurnSink,
    item: NodeId,
    chat: Option<NodeId>,
    chat_id: Option<ChatId>,
    unattended: bool,
    /// The turn's mode, which a run may read its gate again in.
    mode: Mode,
    time_zone: Option<String>,
    /// The time zone the call set, for the turn's later calls.
    set_time_zone: Option<Option<String>>,
    message: Option<RecordRef>,
    /// The calls of the same tool that succeeded since the user's last
    /// message.
    ran_before: usize,
    bound: Option<Value>,
    /// Set in the environment of the programs the call runs.
    env: Vec<(String, String)>,
    /// What the call did that can't be taken back, as `(what, detail)`, in
    /// order.
    effects: Vec<(String, Value)>,
    /// What the call gives back after its text, in order.
    blobs: Vec<BlobRef>,
}

/// What a call leaves for the harness once it ran
/// ([`ToolContext::into_parts`]).
pub(crate) struct Parts {
    pub effects: Vec<(String, Value)>,
    pub blobs: Vec<BlobRef>,
    /// [`ToolContext::set_time_zone`]'s.
    pub time_zone: Option<Option<String>>,
}

/// Why a call failed.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    /// The computer failed. If it is unavailable, the turn fails too.
    #[error(transparent)]
    Computer(#[from] ComputerError),
    /// The call failed, as the text says for the model.
    #[error("{0}")]
    Failed(String),
}

impl From<Value> for Bound {
    /// A call that binds `value`, and whose input says what it will do.
    fn from(value: Value) -> Self {
        Self {
            value,
            preview: None,
        }
    }
}

impl<'a> ToolContext<'a> {
    /// A call's context, which streams its output as deltas of `item`.
    pub fn new(
        computer: &'a dyn Computer,
        out: &'a mut dyn TurnSink,
        item: NodeId,
    ) -> Self {
        Self {
            computer,
            out,
            item,
            chat: None,
            chat_id: None,
            unattended: false,
            mode: Mode::Ask,
            time_zone: None,
            set_time_zone: None,
            message: None,
            ran_before: 0,
            bound: None,
            env: Vec::new(),
            effects: Vec::new(),
            blobs: Vec::new(),
        }
    }

    /// The context of a call run once approved, whose approval bound
    /// `bound`.
    pub fn with_bound(self, bound: Value) -> Self {
        Self {
            bound: Some(bound),
            ..self
        }
    }

    /// The context of a call in `chat`, by its root node.
    pub fn with_chat(self, chat: Option<NodeId>) -> Self {
        Self { chat, ..self }
    }

    /// The chat the call is in, by its root node, which the chat's forks
    /// share: `None` outside a chat.
    pub fn chat(&self) -> Option<NodeId> {
        self.chat
    }

    /// The context of a call in a turn of chat `chat_id`.
    pub fn with_chat_id(self, chat_id: ChatId) -> Self {
        Self {
            chat_id: Some(chat_id),
            ..self
        }
    }

    /// The chat the call's turn runs in: `None` outside a chat.
    pub fn chat_id(&self) -> Option<ChatId> {
        self.chat_id
    }

    /// The context of a call in a turn nobody attends, if `unattended`.
    pub fn with_unattended(self, unattended: bool) -> Self {
        Self { unattended, ..self }
    }

    /// Whether nobody attends the call's turn, as in a routine's run.
    pub fn unattended(&self) -> bool {
        self.unattended
    }

    /// The context of a call in a turn of mode `mode`.
    pub fn with_mode(self, mode: Mode) -> Self {
        Self { mode, ..self }
    }

    /// The mode of the call's turn: `ask` unless the context says.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The context of a call in a chat whose user writes from `time_zone`.
    pub fn with_time_zone(self, time_zone: Option<String>) -> Self {
        Self { time_zone, ..self }
    }

    /// The user's IANA time zone: that of their latest message in the
    /// call's chat that gives one, unless an earlier call of the turn set
    /// another since ([`Self::set_time_zone`]).
    pub fn time_zone(&self) -> Option<&str> {
        self.time_zone.as_deref()
    }

    /// Has the turn's later calls take `time_zone` as the user's, until
    /// the user's next message, as a tool that changes it does.
    pub fn set_time_zone(&mut self, time_zone: Option<String>) {
        self.set_time_zone = Some(time_zone);
    }

    /// The context of a call in a chat whose user's latest message request
    /// `message` made.
    pub fn with_message(self, message: Option<RecordRef>) -> Self {
        Self { message, ..self }
    }

    /// The request that made the user's latest message in the call's chat,
    /// if one did.
    pub fn message(&self) -> Option<RecordRef> {
        self.message
    }

    /// The context of a call after `ran_before` calls of its tool succeeded
    /// since the user's last message.
    pub fn with_ran_before(self, ran_before: usize) -> Self {
        Self { ran_before, ..self }
    }

    /// How many calls of the call's tool succeeded since the user's last
    /// message: 0 for the turn's first.
    pub fn ran_before(&self) -> usize {
        self.ran_before
    }

    /// What the call's approval bound, as [`Tool::bind`] read it: `None` for
    /// a call run without approval, and `Null` if the approval bound nothing
    /// more, as one that a harness older than [`Tool::bind`] asked.
    pub fn bound(&self) -> Option<&Value> {
        self.bound.as_ref()
    }

    /// Sets `env` in the environment of the programs the call runs, on top
    /// of the computer's, as a tool that wraps another gives it.
    pub fn set_env(&mut self, env: Vec<(String, String)>) {
        self.env = env;
    }

    /// What [`Self::set_env`] set.
    pub fn env(&self) -> &[(String, String)] {
        &self.env
    }

    /// The computer, once it is ready.
    pub fn computer(
        &self,
    ) -> impl Future<Output = Result<&'a dyn Computer, ToolError>> + Send + 'a
    {
        // Doesn't hold `self`, whose sink may not be shared across threads.
        let computer = self.computer;
        async move {
            computer.ready().await?;
            Ok(computer)
        }
    }

    /// Streams more of the call's output to whoever watches the chat.
    pub fn output(&mut self, text: &str) {
        self.out.delta(self.item, DeltaField::ToolOutput, text);
    }

    /// Records something the call did that can't be taken back, such as a
    /// mail sent, which the harness stores as an `effect` node after the
    /// call's result. A tool records it once the other side has done it,
    /// not before. `what` is a short sentence in the past tense, which a
    /// UI shows as it is.
    pub fn effect(&mut self, what: String, detail: Value) {
        self.effects.push((what, detail));
    }

    /// Gives `blob` back with the call's result, after its text: a file the
    /// user sees, such as a picture. A call that fails gives none.
    pub fn give(&mut self, blob: BlobRef) {
        self.blobs.push(blob);
    }

    /// The blobs the call has given, in order.
    pub fn given(&self) -> &[BlobRef] {
        &self.blobs
    }

    /// The effects the call has recorded, in order.
    pub fn effects(&self) -> &[(String, Value)] {
        &self.effects
    }

    /// The effects the call recorded and the blobs it gave, in order, and
    /// the time zone it set, if it set one.
    pub(crate) fn into_parts(self) -> Parts {
        Parts {
            effects: self.effects,
            blobs: self.blobs,
            time_zone: self.set_time_zone,
        }
    }
}

/// The tools here, in the order the model is shown them.
pub fn builtin() -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(read::ReadTool),
        Arc::new(shell::ShellTool),
        Arc::new(edit::EditTool),
        Arc::new(write::WriteTool),
        Arc::new(search::SearchTool),
        Arc::new(list::ListTool),
        Arc::new(ask::AskTool),
    ]
}

/// `tool`'s declaration, as an endpoint takes it.
pub fn declaration(tool: &dyn Tool) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": tool.name(),
            "description": tool.description(),
            "parameters": tool.schema(),
        },
    })
}

/// The gate of a call that changes something: an approval, unless the
/// agent runs without asking.
fn changes(mode: Mode) -> Option<Gate> {
    match mode {
        Mode::Auto => None,
        Mode::Ask | Mode::Unknown => Some(Gate::Approval),
    }
}

/// A path as the model gave it, less a leading `@`, for the computer to
/// resolve.
pub fn model_path(path: &str) -> &Path {
    Path::new(path.strip_prefix('@').unwrap_or(path))
}

/// [`model_path`] on a computer whose commands start in its home directory:
/// without a leading `~`.
pub fn path(path: &str) -> PathBuf {
    let path = model_path(path);
    computer::in_home(path).unwrap_or(path).to_owned()
}

/// `at`, in unix milliseconds, as the model is told a time: its weekday,
/// date and time in IANA zone `tz`, named, with the zone's offset then, as
/// `Thursday 2026-12-03 01:03, America/Los_Angeles (UTC-08:00)`; or in UTC,
/// as `Thursday 2026-12-03 09:03 UTC`, without a zone `jiff` knows. In
/// English, whatever the home's locale.
pub fn when(at: u64, tz: Option<&str>) -> String {
    const WHEN: &str = "%A %Y-%m-%d %H:%M";
    let at = i64::try_from(at).unwrap_or(i64::MAX);
    let at = Timestamp::from_millisecond(at).unwrap_or(Timestamp::MAX);
    match tz.and_then(|name| Some((name, TimeZone::get(name).ok()?))) {
        Some((name, zone)) => {
            let at = at.to_zoned(zone);
            let (when, offset) = (at.strftime(WHEN), at.strftime("%:z"));
            format!("{when}, {name} (UTC{offset})")
        }
        None => format!("{} UTC", at.to_zoned(TimeZone::UTC).strftime(WHEN)),
    }
}

#[cfg(test)]
mod test {
    use futures_executor::block_on;
    use lexe_bot_core::session::ComputerState;
    use lexe_byte_array::ByteArray;

    use super::*;
    use crate::test_utils::{MemoryComputer, RecordingSink, SinkEvent};

    /// Runs `tool` with `input` on `computer`, returning its result and
    /// what it streamed.
    pub(super) fn run(
        tool: &dyn Tool,
        computer: &dyn Computer,
        input: Value,
    ) -> (Result<String, ToolError>, String) {
        let mut sink = RecordingSink::default();
        let item = NodeId::from_array([9; 16]);
        let result = {
            let mut cx = ToolContext::new(computer, &mut sink, item);
            block_on(tool.run(input, &mut cx))
        };
        let streamed = sink
            .events
            .iter()
            .map(|event| match event {
                SinkEvent::Delta(id, DeltaField::ToolOutput, text)
                    if *id == item =>
                    text.as_str(),
                other => panic!("Unexpected: {other:?}"),
            })
            .collect();
        (result, streamed)
    }

    /// The text a call failed with.
    pub(super) fn failure(result: Result<String, ToolError>) -> String {
        match result {
            Err(ToolError::Failed(text)) => text,
            other => panic!("Didn't fail: {other:?}"),
        }
    }

    #[test]
    fn paths_are_read_as_meant() {
        assert_eq!(model_path("@src/main.rs"), Path::new("src/main.rs"));
        assert_eq!(model_path("~/notes.txt"), Path::new("~/notes.txt"));
        assert_eq!(path("a/b.txt"), PathBuf::from("a/b.txt"));
        assert_eq!(path("/etc/hosts"), PathBuf::from("/etc/hosts"));
        assert_eq!(path("~"), PathBuf::new());
        assert_eq!(path("~/notes.txt"), PathBuf::from("notes.txt"));
        assert_eq!(path("@src/main.rs"), PathBuf::from("src/main.rs"));
        assert_eq!(path("~other"), PathBuf::from("~other"));
    }

    #[test]
    fn the_builtin_tools_are_declared_and_gated() {
        let tools = builtin();
        let names = tools.iter().map(|tool| tool.name()).collect::<Vec<_>>();
        let all = [
            "read", "shell", "edit", "write", "search", "list", "ask_user",
        ];
        assert_eq!(names, all);
        for tool in &tools {
            let declaration = declaration(&**tool);
            assert_eq!(declaration["function"]["name"], tool.name());
            assert_eq!(declaration["function"]["parameters"]["type"], "object");
            assert!(tool.snippet().is_some());
            let changes = ["shell", "edit", "write"].contains(&tool.name());
            let runs = ["shell", "search"].contains(&tool.name());
            assert_eq!(tool.runs_programs(), runs, "{}", tool.name());
            let ends = tool.name() == "ask_user";
            assert_eq!(tool.ends_turn(), ends, "{}", tool.name());
            let input = json!({});
            assert_eq!(tool.gate(Mode::Auto, &input), None);
            for mode in [Mode::Ask, Mode::Unknown] {
                let gate = changes.then_some(Gate::Approval);
                assert_eq!(tool.gate(mode, &input), gate, "{}", tool.name());
            }
        }
    }

    /// A tool waits for the computer, and fails if it is unavailable.
    #[test]
    fn a_tool_waits_for_the_computer() {
        let computer = MemoryComputer::new(ComputerState::Starting);
        let input = json!({ "path": "/a.txt", "content": "hi" });
        let tool = write::WriteTool;
        let wait = async {
            let mut sink = RecordingSink::default();
            let item = NodeId::from_array([9; 16]);
            let mut cx = ToolContext::new(&computer, &mut sink, item);
            tool.run(input, &mut cx).await
        };
        let start = async { computer.set_state(ComputerState::Ready) };
        let (result, ()) = block_on(futures_util::future::join(wait, start));
        result.unwrap();
        assert_eq!(computer.file("/a.txt").unwrap(), b"hi");

        let computer = MemoryComputer::new(ComputerState::Failed);
        let (result, _) = run(
            &tool,
            &computer,
            json!({
                "path": "/a.txt",
                "content": "hi",
            }),
        );
        assert!(matches!(
            result,
            Err(ToolError::Computer(ComputerError::Unavailable))
        ));
    }
}
