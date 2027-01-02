//! `lexebot` end to end: a home against the fake backend, driving the agent
//! crate's scripted harness and in-memory computer.

mod about;
mod approvals;
mod attach;
mod attachments;
mod blips;
mod bots;
mod catch_up;
mod chat_only;
mod chats;
mod connections;
mod connectors;
mod copies;
mod credit;
mod deleted;
mod desktop;
mod disk;
mod early;
mod efforts;
mod entries;
mod erase;
mod file_watch;
mod files;
mod first_chat;
mod folders;
mod forged;
mod in_use;
mod incognito;
mod login;
mod machine_keys;
mod memory;
mod models;
mod outside;
mod paired;
mod panics;
mod plans;
mod privacy;
mod prompt;
mod proxy;
mod reads;
mod real_model;
mod refusals;
mod relocks;
mod replaced;
mod restart;
mod rollback;
mod routines;
mod sandbox;
mod secrets;
mod seen;
mod selections;
mod sessions;
mod share;
mod skills;
mod tabs;
mod timings;
mod titles;
mod trash;
mod unreliable;
mod update;
mod usage;
mod user_secrets;
mod versions;

use std::{
    collections::BTreeMap,
    pin::Pin,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use lexe_bot_agent::{
    computer::{Computer, Exec, ExitStatus, NoComputer},
    harness::{Harness, HarnessError, Turn, TurnControl, TurnEnd, TurnSink},
    provider::Request as ProviderRequest,
    test_utils::{
        ExecOutput, MemoryComputer, ScriptedHarness, Step,
        endpoint::ScriptedEndpoint,
    },
};
use lexe_bot_core::{
    ids::{ChatId, HomeId, ModelId, NodeId},
    log::{
        Body, HomeKind, Node, Outcome, Part, Payload, Prompt, RecordRef,
        Request, model::Model,
    },
    session::{ComputerState, DeltaField, RunState, ToClient},
};
use lexe_crypto::rng::SysRng;
use tempfile::TempDir;
use tokio::sync::mpsc;

use crate::{
    agent::Agent,
    hub::{ClientId, Hub, Outbound},
    run::{Exit, Running},
    start::{AnotherRuns, Start, TOOL_SERVER_PORT},
    test_utils::{
        self, Account, Device, EndpointWiring, TapWiring, TestWiring,
        backend::{Epochs, FakeBackend},
    },
    user_secrets::Reach,
    vault::VaultKind,
};

/// How long a test waits for the home before it fails.
const PATIENCE: Duration = Duration::from_secs(10);

/// The start of the reminder on the answering model's copy of a message.
const OPENING_REMINDER: &str = "[If you need a tool,";

/// A home's world: the backend, the account and one of its devices, and
/// the home's computer.
struct World {
    backend: FakeBackend,
    account: Account,
    device: Device,
    home: HomeId,
    kind: HomeKind,
    computer: Arc<MemoryComputer>,
    /// Whether the home starts with the world's computer, or with none as
    /// on lexe.bot's free plan.
    has_computer: bool,
    /// A machine home's state directory, or a cloud home's credentials.
    dir: TempDir,
    /// How long [`Self::until`] waits.
    patience: Duration,
}

impl World {
    async fn new(kind: HomeKind) -> Self {
        Self::of_epoch(kind, 0).await
    }

    /// A cloud home's world, whose home starts without a computer.
    async fn without_computer() -> Self {
        Self {
            has_computer: false,
            ..Self::new(HomeKind::Cloud).await
        }
    }

    /// A world whose log is of `epoch`, as a reset leaves it.
    async fn of_epoch(kind: HomeKind, epoch: u32) -> Self {
        crate::install_crypto();
        let backend = FakeBackend::start().await;
        backend.set_epochs(Epochs::all(epoch));
        let account = Account::new();
        let mut device = Device::new(&account);
        device.epoch = epoch;
        let home = HomeId::from_rng(&mut SysRng::new());
        device.add_home(&backend, home, kind, "Home");
        let dir = tempfile::tempdir().unwrap();
        match kind {
            HomeKind::Machine => {
                account.write_state_dir(dir.path(), &backend.url, home);
                device.pair(dir.path());
            }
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
            has_computer: true,
            dir,
            patience: PATIENCE,
        }
    }

    /// What the home is started with, by its kind's contract.
    async fn start_config(&self) -> Start {
        match self.kind {
            HomeKind::Machine => self.machine_start().await,
            _ => {
                let provider_url = self.account.provider_url.clone();
                let (dir, port) = (self.dir.path(), TOOL_SERVER_PORT);
                let addr = self.has_computer.then_some("127.0.0.1");
                Start::cloud(dir, addr, port, provider_url, None).unwrap()
            }
        }
    }

    /// A machine home's start, once no other process holds its run lock.
    ///
    /// A child process that another test forks shares every file this
    /// process has open until it execs, and a run lock is released only
    /// once each of its copies closes. So a home stopped a moment ago may
    /// still seem to run, for longer the busier the machine.
    async fn machine_start(&self) -> Start {
        let deadline = tokio::time::Instant::now() + self.patience;
        loop {
            match Start::machine(self.dir.path(), VaultKind::Files) {
                Err(e)
                    if e.is::<AnotherRuns>()
                        && tokio::time::Instant::now() < deadline =>
                    tokio::time::sleep(Duration::from_millis(10)).await,
                start => return start.unwrap(),
            }
        }
    }

    /// Starts the home with a scripted harness playing `scripts`.
    async fn start(
        &self,
        scripts: Vec<Vec<Step>>,
    ) -> (Running, Arc<ScriptedHarness>) {
        let scripted = Arc::new(ScriptedHarness::new(scripts));
        (self.start_with(scripted.clone()).await, scripted)
    }

    async fn start_with(&self, harness: Arc<dyn Agent>) -> Running {
        let wiring = self.wiring(harness);
        Running::start(self.start_config().await, &wiring)
            .await
            .unwrap()
    }

    /// Starts the home with the agent crate's own harness, whose model is
    /// `endpoint`.
    async fn start_agent(&self, endpoint: &ScriptedEndpoint) -> Running {
        let wiring = EndpointWiring {
            url: endpoint.url().to_owned(),
            computer: self.computer(),
        };
        Running::start(self.start_config().await, &wiring)
            .await
            .unwrap()
    }

    /// Starts the cloud home with the agent crate's own harness, whose
    /// model is `endpoint` through the home's tap, as `lexebot run`'s is.
    /// The endpoint sets title requests aside.
    async fn start_tapped(&mut self, endpoint: &ScriptedEndpoint) -> Running {
        self.start_reaching(endpoint, Reach::Public).await
    }

    /// The same, with `secret_request` reaching the sites as `sites` says.
    async fn start_reaching(
        &mut self,
        endpoint: &ScriptedEndpoint,
        sites: Reach,
    ) -> Running {
        endpoint.set_aside(test_utils::is_title);
        self.account.provider_url = endpoint.url().to_owned();
        let wiring = TapWiring {
            computer: self.computer(),
            sites,
        };
        Running::start(self.start_config().await, &wiring)
            .await
            .unwrap()
    }

    /// The computer the home is given: the world's, unless it has none.
    fn computer(&self) -> Arc<dyn Computer> {
        match self.has_computer {
            true => self.computer.clone(),
            false => Arc::new(NoComputer),
        }
    }

    /// Gives the home `harness`, and the world's computer.
    fn wiring(&self, harness: Arc<dyn Agent>) -> TestWiring {
        TestWiring {
            harness,
            computer: self.computer(),
        }
    }

    fn model(&self) -> Model {
        test_utils::model(&self.backend, &self.account)
    }

    /// The outcome the home acked request `re` with, if it did.
    fn outcome(&self, re: RecordRef) -> Option<Outcome> {
        let records = test_utils::records(&self.backend, &self.account);
        records.into_iter().find_map(|record| match record.body {
            Body::Ack {
                re: acked, outcome, ..
            } if acked == re => Some(outcome),
            _ => None,
        })
    }

    /// Appends the device's `request` of the home, about `chat`.
    fn request(&mut self, chat: Option<ChatId>, request: Request) -> RecordRef {
        let body = self.asks(chat, request);
        self.device.write(&self.backend, body)
    }

    /// Appends `requests` to the log at once, in order, though a home that is
    /// running may act on the first before it reads the next.
    fn requests(
        &mut self,
        requests: Vec<(Option<ChatId>, Request)>,
    ) -> Vec<RecordRef> {
        let (refs, sealed) = requests
            .into_iter()
            .map(|(chat, request)| self.device.seal(self.asks(chat, request)))
            .unzip::<_, _, Vec<_>, Vec<_>>();
        self.backend.append(sealed);
        refs
    }

    /// Writes `bodies` as the home, which doesn't run.
    fn write_as_home(&self, bodies: Vec<Body>) {
        let (account, backend) = (&self.account, &self.backend);
        let mut home =
            Device::as_home_after(account, self.home, self.kind, backend);
        for body in bodies {
            home.write(&self.backend, body);
        }
    }

    /// Waits until `f` finds what it looks for in the log.
    async fn until<T>(&self, what: &str, f: impl Fn(&Model) -> Option<T>) -> T {
        let deadline = tokio::time::Instant::now() + self.patience;
        loop {
            let model = self.model();
            if let Some(found) = f(&model) {
                return found;
            }
            if tokio::time::Instant::now() > deadline {
                let mut pending = BTreeMap::<_, usize>::new();
                for request in
                    model.pending(&self.home).chain(model.withheld(&self.home))
                {
                    *pending
                        .entry(request_kind(&request.request))
                        .or_default() += 1;
                }
                panic!(
                    "Timed out waiting for {what}.\nLog sequence: {}\n\
                     Pending by kind: {pending:?}\nRejected: {:?}",
                    model.seq(),
                    model.rejected(),
                );
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until the home has saved what a new chat starts from, which a
    /// cloud home does once its computer answers, so that the appends
    /// counted from then on are the test's.
    async fn prompt_saved(&self, running: &Running) {
        let (home, prompt) = (self.home, &running.home.prompt);
        self.until("the opening prompt", |model| {
            (model.prompt(&home) == Some(prompt)).then_some(())
        })
        .await;
    }

    /// Waits until nothing is left pending, as a turn's acks follow its
    /// last node, then checks that every record took and nothing was
    /// answered twice.
    async fn assert_clean(&self) {
        let home = self.home;
        self.until("nothing pending", |model| {
            model.pending(&home).next().is_none().then_some(())
        })
        .await;
        let model = self.model();
        assert_eq!(model.rejected(), []);
        assert_eq!(model.stray_answers(), []);
        assert_eq!(model.skips(), []);
    }

    /// Waits until request `re` is answered.
    async fn answered(&self, re: RecordRef) {
        let home = self.home;
        self.until(&format!("an answer to {re:?}"), |model| {
            let pending = model.pending(&home).any(|p| p.re == re);
            (!pending).then_some(())
        })
        .await;
    }

    /// Waits until `running`'s home has read every record of the log.
    async fn read_by(&self, running: &Running) {
        let log = &running.home.log;
        self.until("the home to read the log", |_| {
            let records = self.backend.log().len() as u64;
            (log.read(Model::seq) == records).then_some(())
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

    /// A request of the home, about `chat`.
    fn asks(&self, chat: Option<ChatId>, request: Request) -> Body {
        Body::Request {
            home: self.home,
            chat,
            request,
            run: None,
            trial: None,
        }
    }

    fn new_chat(&mut self, chat: ChatId, text: &str) -> RecordRef {
        self.request(
            None,
            Request::NewChat {
                chat,
                text: text.to_owned(),
                attachments: Vec::new(),
                model: None,
                effort: None,
                names_effort: false,
                tz: None,
                opening: None,
                outside_confirmed: false,
            },
        )
    }

    fn send(&mut self, chat: ChatId, text: &str) -> RecordRef {
        self.request(
            Some(chat),
            Request::Send {
                text: text.to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            },
        )
    }

    fn approve(
        &mut self,
        chat: ChatId,
        call: NodeId,
        allow: bool,
    ) -> RecordRef {
        self.request(
            Some(chat),
            Request::Approve {
                call,
                allow,
                sig: None,
            },
        )
    }
}

/// The request's kind for diagnostics.
fn request_kind(request: &Request) -> &'static str {
    match request {
        Request::NewChat { .. } => "new_chat",
        Request::Send { .. } => "send",
        Request::SetHead { .. } => "set_head",
        Request::Edit { .. } => "edit",
        Request::Regenerate { .. } => "regenerate",
        Request::Fork { .. } => "fork",
        Request::Rename { .. } => "rename",
        Request::SetModel { .. } => "set_model",
        Request::Approve { .. } => "approve",
        Request::Routine(_) => "routine",
        Request::RunRoutine { .. } => "run_routine",
        Request::SetBot { .. } => "set_bot",
        Request::SetEffort { .. } => "set_effort",
        Request::Disconnect { .. } => "disconnect",
        Request::RemoveConnector { .. } => "remove_connector",
        Request::SelectModel { .. } => "select_model",
        Request::StopShare { .. } => "stop_share",
        Request::Unknown => "unknown",
    }
}

/// A client of the home watching one chat.
struct Watcher(mpsc::Receiver<(ClientId, Outbound)>);

impl Watcher {
    fn new(running: &Running, chat: ChatId) -> Self {
        let (tx, rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let client = running.home.hub.connect(tx);
        running.home.hub.watch(client, Some(chat));
        Self(rx)
    }

    /// The last error its chat's run was told of, if any, since the last
    /// call.
    fn run_error(&mut self) -> Option<String> {
        let mut error = None;
        while let Ok((_, Outbound::Session(message))) = self.0.try_recv() {
            if let ToClient::Run(run) = message {
                error = run.error;
            }
        }
        error
    }

    /// The text streamed to it since the last call.
    fn streamed(&mut self) -> String {
        let mut streamed = String::new();
        while let Ok((_, Outbound::Session(message))) = self.0.try_recv() {
            if let ToClient::Delta { text, .. } = message {
                streamed.push_str(&text);
            }
        }
        streamed
    }

    /// How many finished nodes it was told of since the last call.
    fn items(&mut self) -> usize {
        let mut items = 0;
        while let Ok((_, Outbound::Session(message))) = self.0.try_recv() {
            items += usize::from(matches!(message, ToClient::Item { .. }));
        }
        items
    }

    /// Waits until it is told of `count` finished nodes since the last call.
    async fn until_items(&mut self, count: usize) {
        let mut items = 0;
        let wait = async {
            while items < count {
                let (_, message) = self.0.recv().await.expect("Connected");
                if let Outbound::Session(ToClient::Item { .. }) = message {
                    items += 1;
                }
            }
        };
        let told = tokio::time::timeout(PATIENCE, wait).await;
        assert!(
            told.is_ok(),
            "Timed out waiting for {count} finished nodes, told of {items}",
        );
    }

    /// Waits until it is told its chat's run is in `state`, returning the
    /// error the run says.
    async fn until_run(&mut self, state: RunState) -> Option<String> {
        let wait = async {
            loop {
                let (_, message) = self.0.recv().await.expect("Connected");
                if let Outbound::Session(ToClient::Run(run)) = message
                    && run.state == state
                {
                    return run.error;
                }
            }
        };
        tokio::time::timeout(PATIENCE, wait)
            .await
            .unwrap_or_else(|_| panic!("Timed out waiting for {state:?}"))
    }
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

/// `future`'s output, unless `run` ends first or it takes too long.
async fn before_end<T>(
    run: &mut Pin<&mut impl Future<Output = anyhow::Result<Exit>>>,
    future: impl Future<Output = T>,
) -> T {
    tokio::select! {
        ran = run.as_mut() => panic!("Ran: {:?}", ran.err()),
        done = tokio::time::timeout(PATIENCE, future) => done.unwrap(),
    }
}

/// Waits until `chat`'s prefill used something.
async fn prefilled(running: &Running, chat: ChatId) {
    let tap = &running.home.tap;
    let used = async {
        while !tap.has_prefilled(chat) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let used = tokio::time::timeout(PATIENCE, used).await;
    assert!(used.is_ok(), "The prefill used nothing");
}

/// Waits until the home stops itself, as a panic stops it.
async fn stops(running: &Running) {
    let mut panicked = running.home.panicked.subscribe();
    let stopped = panicked.wait_for(|panicked| *panicked);
    tokio::time::timeout(PATIENCE, stopped)
        .await
        .unwrap()
        .unwrap();
}

/// Poisons `lock`, as a panic while it is held does.
fn poison<T: Send>(lock: &Mutex<T>) {
    thread::scope(|scope| {
        let held = scope.spawn(|| {
            let _held = lock.lock().unwrap();
            panic!("A lock poisoned, as the test asked");
        });
        assert!(held.join().is_err());
    });
}
