//! `botd` end to end: a home against the fake backend, driving the agent
//! crate's scripted harness and in-memory computer.

mod approvals;
mod chats;
mod refusals;
mod restart;
mod rollback;
mod routines;
mod sessions;
mod unreliable;

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::{Computer, Exec, ExitStatus},
    harness::{
        Control, Harness, HarnessError, Steer, Turn, TurnControl, TurnEnd,
        TurnSink,
    },
    test_utils::{ExecOutput, MemoryComputer, ScriptedHarness, Step},
};
use lexe_bot_core::{
    ids::{ChatId, HomeId, ModelId, NodeId},
    log::{HomeKind, Node, Part, Payload, RecordRef, Request, model::Model},
    session::{ComputerState, DeltaField},
};
use lexe_crypto::rng::SysRng;
use tempfile::TempDir;

use crate::{
    run::Running,
    start::Start,
    test_utils::{self, Account, Device, TestWiring, backend::FakeBackend},
};

/// How long a test waits for the home before it fails.
const PATIENCE: Duration = Duration::from_secs(10);

/// A home's world: the backend, the account and one of its devices, and
/// the home's computer.
struct World {
    backend: FakeBackend,
    account: Account,
    device: Device,
    home: HomeId,
    kind: HomeKind,
    computer: Arc<MemoryComputer>,
    /// A machine home's state directory, or a cloud home's credentials.
    dir: TempDir,
}

impl World {
    async fn new(kind: HomeKind) -> Self {
        crate::install_crypto();
        let backend = FakeBackend::start().await;
        let account = Account::new();
        let mut device = Device::new(&account);
        let home = HomeId::from_rng(&mut SysRng::new());
        device.add_home(&backend, home, kind, "Home");
        let dir = tempfile::tempdir().unwrap();
        match kind {
            HomeKind::Machine =>
                account.write_state_dir(dir.path(), &backend.url, home),
            _ => account.write_credentials(dir.path(), &backend.url, home),
        }
        let computer = Arc::new(MemoryComputer::new(ComputerState::Ready));
        computer.on_exec(|exec: &Exec| ExecOutput {
            stdout: format!("ran {}", exec.argv.join(" ")).into_bytes(),
            stderr: Vec::new(),
            status: ExitStatus::Code(0),
        });
        Self {
            backend,
            account,
            device,
            home,
            kind,
            computer,
            dir,
        }
    }

    /// What the home is started with, by its kind's contract.
    fn start_config(&self) -> Start {
        match self.kind {
            HomeKind::Machine => Start::machine(self.dir.path()).unwrap(),
            _ => Start::cloud(self.dir.path(), "127.0.0.1").unwrap(),
        }
    }

    /// Starts the home with a scripted harness playing `scripts`, keeping
    /// the harness's contract.
    async fn start(
        &self,
        scripts: Vec<Vec<Step>>,
    ) -> (Running, Arc<ScriptedHarness>) {
        let scripted = Arc::new(ScriptedHarness::new(scripts));
        let harness = Arc::new(Contract(scripted.clone()));
        (self.start_with(harness).await, scripted)
    }

    async fn start_with(&self, harness: Arc<dyn Harness>) -> Running {
        let wiring = TestWiring {
            harness,
            computer: self.computer.clone(),
        };
        Running::start(self.start_config(), &wiring).await.unwrap()
    }

    fn model(&self) -> Model {
        test_utils::model(&self.backend, &self.account)
    }

    fn request(&mut self, request: Request) -> RecordRef {
        self.device.request(&self.backend, request)
    }

    /// Waits until `f` finds what it looks for in the log.
    async fn until<T>(&self, what: &str, f: impl Fn(&Model) -> Option<T>) -> T {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            let model = self.model();
            if let Some(found) = f(&model) {
                return found;
            }
            if tokio::time::Instant::now() > deadline {
                let chats = model
                    .chats()
                    .map(|chat| (chat.title.clone(), path(&model, &chat.id)))
                    .collect::<Vec<_>>();
                let pending = model.pending(&self.home).collect::<Vec<_>>();
                panic!(
                    "Timed out waiting for {what}.\nChats: {chats:#?}\n\
                     Pending: {pending:#?}\nRejected: {:?}",
                    model.rejected(),
                );
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until request `re` is answered.
    async fn answered(&self, re: RecordRef) {
        let home = self.home;
        self.until("an answer", |model| {
            let pending = model.pending(&home).any(|p| p.re == re);
            (!pending).then_some(())
        })
        .await;
    }

    /// Waits until `chat`'s path is `expected`.
    async fn path_is(&self, chat: ChatId, expected: &[&str]) {
        self.until(&format!("the path {expected:?}"), |model| {
            (path(model, &chat) == expected).then_some(())
        })
        .await;
    }

    fn new_chat(&mut self, chat: ChatId, text: &str) -> RecordRef {
        let home = self.home;
        self.request(Request::NewChat {
            chat,
            home,
            text: text.to_owned(),
            attachments: Vec::new(),
            model: None,
        })
    }

    fn send(&mut self, chat: ChatId, text: &str) -> RecordRef {
        self.request(Request::Send {
            chat,
            text: text.to_owned(),
            attachments: Vec::new(),
        })
    }

    fn approve(
        &mut self,
        chat: ChatId,
        call: NodeId,
        allow: bool,
    ) -> RecordRef {
        self.request(Request::Approve {
            chat,
            call,
            allow,
            sig: None,
        })
    }
}

/// Every record took, nothing answered twice, and nothing left pending.
fn assert_clean(model: &Model, home: &HomeId) {
    assert_eq!(model.rejected(), []);
    assert_eq!(model.stray_answers(), []);
    assert_eq!(model.skips(), []);
    assert_eq!(model.pending(home).count(), 0);
}

/// `chat`'s path, each node described.
fn path(model: &Model, chat: &ChatId) -> Vec<String> {
    model.path(chat).into_iter().map(describe).collect()
}

fn describe(node: &Node) -> String {
    match &node.payload {
        Payload::User { text, .. } => format!("user: {text}"),
        Payload::Assistant { text, .. } => format!("assistant: {text}"),
        Payload::ToolCall { call, gate, .. } => match gate {
            Some(_) => format!("call {call} (gated)"),
            None => format!("call {call}"),
        },
        Payload::Approval { allow: true, .. } => "allowed".to_owned(),
        Payload::Approval { allow: false, .. } => "denied".to_owned(),
        Payload::ToolResult {
            call,
            output,
            is_error,
        } => {
            let text = output
                .iter()
                .map(|part| match part {
                    Part::Text { text } => text.as_str(),
                    _ => "?",
                })
                .collect::<String>();
            let kind = if *is_error { "error" } else { "result" };
            format!("{kind} {call}: {text}")
        }
        Payload::Summary { text } => format!("summary: {text}"),
        Payload::Effect { what, .. } => format!("effect: {what}"),
        Payload::Unknown => "unknown".to_owned(),
    }
}

/// The head of `chat`.
fn head(model: &Model, chat: &ChatId) -> Option<NodeId> {
    model.chat(chat).and_then(|chat| chat.head)
}

/// A user node of `chat`'s path with `text`.
fn user_node(model: &Model, chat: &ChatId, text: &str) -> Option<NodeId> {
    model
        .path(chat)
        .into_iter()
        .find_map(|node| match &node.payload {
            Payload::User { text: t, .. } if t == text => Some(node.id),
            _ => None,
        })
}

/// The scripted harness, keeping two rules of the harness's contract:
///
/// - A path that ends in the model's reply is a finished turn, which ends at
///   once.
/// - At a gated call whose approval `ctl` doesn't hold, a message finishes the
///   call as not approved, and then is finished itself, before the script
///   plays.
// TODO(ai): Drop once the agent crate's scripted harness keeps the rules.
pub(crate) struct Contract(pub Arc<ScriptedHarness>);

#[async_trait]
impl Harness for Contract {
    async fn run(
        &self,
        mut turn: Turn,
        computer: &dyn Computer,
        out: &mut dyn TurnSink,
        ctl: &mut TurnControl,
    ) -> Result<TurnEnd, HarnessError> {
        let replied = turn.path.last().is_some_and(|node| {
            matches!(node.payload, Payload::Assistant { .. })
        });
        if replied {
            return Ok(TurnEnd::Done);
        }

        let (mut inner, handle) = TurnControl::new();
        let gated = turn.path.last().filter(|node| {
            matches!(node.payload, Payload::ToolCall { gate: Some(_), .. })
        });
        if let Some(call) = gated.cloned() {
            match ctl.approval(&call.id) {
                Some(approval) => drop(handle.approve(approval)),
                None => match ctl.try_recv() {
                    Some(Control::Steer(steer)) => {
                        let nodes = Self::move_on(call, steer, out).await?;
                        turn.path.extend(nodes);
                    }
                    Some(Control::Stop) => return Ok(TurnEnd::Stopped),
                    _ => return Ok(TurnEnd::Approval { call: call.id }),
                },
            }
        }

        // The scripted harness gets every other control, now and later.
        let forward = |control| match control {
            Control::Stop => handle.stop(),
            Control::Steer(steer) => handle.steer(steer),
            Control::Approval(approval) => handle.approve(approval),
        };
        while let Some(control) = ctl.try_recv() {
            forward(control);
        }
        let run = self.0.run(turn, computer, out, &mut inner);
        tokio::pin!(run);
        loop {
            tokio::select! {
                end = &mut run => return end,
                Some(control) = ctl.recv() => drop(forward(control)),
            }
        }
    }

    async fn compact(&self, turn: Turn) -> Result<Payload, HarnessError> {
        self.0.compact(turn).await
    }
}

impl Contract {
    /// Finishes gated call `call` as not approved, then `steer`'s message,
    /// returning both nodes.
    async fn move_on(
        call: Node,
        steer: Steer,
        out: &mut dyn TurnSink,
    ) -> Result<[Node; 2], HarnessError> {
        let Payload::ToolCall { call: call_id, .. } = &call.payload else {
            unreachable!("A gated call");
        };
        let item = out.begin();
        let result = Payload::ToolResult {
            call: call_id.clone(),
            output: vec![Part::Text {
                text: "Not approved".to_owned(),
            }],
            is_error: true,
        };
        out.finish(item, result.clone(), None).await?;
        let user = Payload::User {
            text: steer.text,
            attachments: steer.attachments,
            author: steer.author,
            from: None,
        };
        out.finish(steer.node, user.clone(), None).await?;
        let node = |id, parent, payload| Node {
            id,
            chat: call.chat,
            parent: Some(parent),
            at: 0,
            re: None,
            payload,
            harness: None,
        };
        Ok([node(item, call.id, result), node(steer.node, item, user)])
    }
}

// --- Scripts --- //

/// An assistant reply, streamed word by word.
fn say(text: &str) -> Step {
    let deltas = text
        .split_inclusive(' ')
        .map(|word| (DeltaField::Text, word.to_owned()))
        .collect();
    Step::Item {
        deltas,
        payload: Payload::Assistant {
            text: text.to_owned(),
            reasoning: None,
            model: ModelId::from("glm-5.3"),
            usage: None,
        },
    }
}

fn exec(call: &str, command: &str) -> Step {
    Step::Exec {
        call: call.to_owned(),
        argv: command.split(' ').map(str::to_owned).collect(),
    }
}

fn gated(call: &str, command: &str) -> Step {
    Step::GatedExec {
        call: call.to_owned(),
        argv: command.split(' ').map(str::to_owned).collect(),
    }
}

fn chat_id() -> ChatId {
    ChatId::from_rng(&mut SysRng::new())
}
