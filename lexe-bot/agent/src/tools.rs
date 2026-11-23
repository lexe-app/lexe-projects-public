//! The tools the model calls. `lexebot` adds its own to the ones here, which
//! act on the [`Computer`]: `read`, `shell`, `edit`, `write`, `search` and
//! `list`. Their descriptions, schemas and output limits are Pi's, which
//! models have been tuned against (see `THIRD-PARTY.md`).

use std::{path::PathBuf, sync::Arc};

use async_trait::async_trait;
use lexe_bot_core::{
    ids::NodeId,
    log::{Gate, Mode},
    session::DeltaField,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{
    computer::{Computer, ComputerError},
    harness::TurnSink,
};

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

    /// Its part in exposed chats, with no default, so that no tool is left
    /// out.
    fn exposure(&self) -> Exposure;

    /// A line on it for the system prompt's list of tools, if it is listed.
    fn snippet(&self) -> Option<&str> {
        None
    }

    /// Rules for using it, for the system prompt.
    fn guidelines(&self) -> &[&str] {
        &[]
    }

    /// Whether a call runs a program on the computer, which no check of
    /// the paths it is given can see into.
    fn runs_programs(&self) -> bool {
        false
    }

    /// Whether a stop may cancel a call once it runs. A call that can't be
    /// left halfway, such as a payment, can't be, and the stop waits for
    /// it.
    fn cancellable(&self) -> bool {
        true
    }

    /// Waits until a call's gate may be read and the call run. It is
    /// awaited before the gate and again before the run, so a wait that
    /// ended should end at once the next time. A stop ends the wait, and the
    /// turn, whether or not the call is cancellable.
    async fn ready(&self) {}

    /// Runs a call with `input`, returning what the model reads of it.
    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError>;
}

/// A tool's part in exposed chats: those whose path holds text a stranger
/// wrote, such as mail, which may tell the model to do what the user
/// didn't ask.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Exposure {
    /// Its results expose the chat.
    Exposes,
    /// In an exposed chat, its calls ask for approval in every mode, as it
    /// runs a program or schedules a run.
    Asks,
    /// Neither: its calls follow the mode.
    Neither,
}

/// What a running call acts through.
pub struct ToolContext<'a> {
    computer: &'a dyn Computer,
    out: &'a mut dyn TurnSink,
    item: NodeId,
    /// What the call did that can't be taken back, as `(what, detail)`, in
    /// order.
    effects: Vec<(String, Value)>,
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
            effects: Vec::new(),
        }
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

    /// The effects the call recorded, in order.
    pub(crate) fn into_effects(self) -> Vec<(String, Value)> {
        self.effects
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

/// A call's input, as `T`.
fn args<T: DeserializeOwned>(input: Value) -> Result<T, ToolError> {
    serde_json::from_value(input)
        .map_err(|e| ToolError::Failed(format!("Invalid arguments: {e}")))
}

/// A path as the model meant it: `~` is the home directory, against which
/// the computer resolves a relative path, and a leading `@` is dropped.
pub fn path(path: &str) -> PathBuf {
    let path = path.strip_prefix('@').unwrap_or(path);
    match path.strip_prefix('~') {
        Some("") => PathBuf::new(),
        Some(rest) if rest.starts_with('/') =>
            PathBuf::from(rest.trim_start_matches('/')),
        _ => PathBuf::from(path),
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
        assert_eq!(names, ["read", "shell", "edit", "write", "search", "list"]);
        for tool in &tools {
            let declaration = declaration(&**tool);
            assert_eq!(declaration["function"]["name"], tool.name());
            assert_eq!(declaration["function"]["parameters"]["type"], "object");
            assert!(tool.snippet().is_some());
            let changes = ["shell", "edit", "write"].contains(&tool.name());
            let runs = ["shell", "search"].contains(&tool.name());
            assert_eq!(tool.runs_programs(), runs, "{}", tool.name());
            let exposure = match tool.name() {
                "shell" => Exposure::Asks,
                _ => Exposure::Neither,
            };
            assert_eq!(tool.exposure(), exposure, "{}", tool.name());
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
