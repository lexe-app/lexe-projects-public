//! How `lexebot` builds the agent from `lexe-bot-agent`'s parts: the
//! provider, the harness with its tools, and the computer. [`Wiring`] is the
//! one place they are chosen.

use std::{
    env,
    net::SocketAddr,
    ops::Range,
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::Context;
use async_trait::async_trait;
use futures_util::{FutureExt, future::BoxFuture, stream};
use lexe_bot_agent::{
    agent::{AgentHarness, ModelConfig, Models},
    computer::{
        Computer, ComputerError, Connection, DirEntry, Disk, Exec, ExecEvent,
        ExecStream, FileRead, FileStat, NoComputer,
        local::{Access, Bounds, LocalComputer, reach},
        remote::RemoteComputer,
        server,
    },
    harness::{Harness, SinkError, Turn, TurnSink},
    provider::{Request, openai::OpenAi},
    tools::{self, Bound, Tool, ToolContext, ToolError},
};
use lexe_bot_core::{
    api,
    ids::{ModelId, NodeId},
    log::{Gate, GateReason, Mode, Payload, Prompt},
    session::{ComputerState, DeltaField, TRASH_DAYS},
};
use lexe_byte_array::ByteArray;
use secrecy::SecretString;
use serde_json::Value;
use tokio::{net::TcpListener, sync::watch};

use crate::{
    connections::{self, OAuthProvider},
    folders::request::RequestFolder,
    outside::{self, Outside},
    sandbox::{Machine, Walls},
    skills,
    tap::{Connect, Tap},
    user_secrets::Reach,
};

/// How `lexebot` builds the agent's parts, once it knows what `home/start`
/// gave it. [`RealWiring`] for `lexebot run`; tests give their own.
#[async_trait]
pub trait Wiring: Send + Sync {
    /// Makes clients of the provider at `url`, from what `home/start` gives
    /// for it.
    fn connect(&self, url: &str) -> Connect;

    /// Makes clients of the outside route's providers, whose addresses only
    /// a test replaces.
    fn connect_outside(&self) -> outside::Connect {
        Arc::new(Outside::client)
    }

    /// The walls of a machine home whose state is in `state_dir`, and whose
    /// turns go through the `tinfoil-proxy` at `proxy`, if any.
    async fn walls(
        &self,
        state_dir: &Path,
        proxy: Option<&Path>,
    ) -> anyhow::Result<Walls>;

    /// The harness of a home at `site`, calling the model through `tap`,
    /// with `tools` ahead of its own, so that the prompt opens with them,
    /// but where one has the name of one of its own, which it replaces
    /// ([`with_builtin`]). With `bots` on, a run's chat compacts sooner
    /// ([`models`]).
    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
        site: &Site,
        bots: bool,
    ) -> Arc<dyn Agent>;

    /// The computer of a home at `site`, and its watch, if any. On a
    /// machine, its file calls must refuse the protected places, and its
    /// commands run in the sandbox if it is in force.
    fn computer(&self, site: &Site) -> (Arc<dyn Computer>, Option<Watch>);

    /// The OAuth providers a home with `config` connects, of those that
    /// `home/start` gave `clients` for.
    fn providers(
        &self,
        config: &api::HomeConfig,
        clients: &api::ConnectClients,
    ) -> Vec<Arc<dyn OAuthProvider>> {
        connections::providers(config, clients)
    }

    /// Where `secret_request`, and the fetches of a home without a
    /// computer, reach the sites.
    fn sites(&self) -> Reach {
        Reach::Public
    }

    /// Whether the home offers incognito chats, which only a test's may yet.
    // TODO(ai): Remove once clients offer incognito chats.
    #[cfg(feature = "test-utils")]
    fn incognito(&self) -> bool {
        false
    }
}

/// What keeps a home's computer's state current, for the home to run among
/// its tasks, as a remote computer's pings of its tool server.
pub type Watch = BoxFuture<'static, ()>;

/// Where a home's agent acts.
pub enum Site {
    /// This machine, within its walls.
    Machine(Walls),
    /// A tenant's container, through the tool server at this address;
    /// `None` on a home started without one.
    Cloud(Option<SocketAddr>),
}

impl Site {
    /// What a cloud home's agent is told of whose computer it works on: its
    /// own, which holds none of the user's files, so that it doesn't answer
    /// for the user's own machine.
    pub(crate) const NOT_THEIRS: &str = "This computer is your own, in the \
    cloud. It is not the user's laptop, desktop or phone, and it holds none \
    of their files unless they were put here. When the user asks about a \
    folder or a program on their own machine, such as \"my Documents \
    folder\", say that you can only see your cloud computer, and that they \
    can add their own computer under Settings, \"Add a computer\", for you \
    to work in the folders they share there.";

    /// What a cloud home's agent is told of its computer's sleep, which stops
    /// the processes it left running. Its times are the backend's and
    /// lexe.cloud's to change, so it names none.
    const SLEEP: &str = "Your computer sleeps a few minutes after your work \
    ends and the user stops writing, and wakes when they write again or a \
    routine comes due. What you leave running in the background is stopped \
    by the sleep and doesn't start again, but your files are kept. So finish \
    within your turn what must be finished, make a routine of what is for \
    later, and don't tell the user that something keeps running after you \
    answer.";

    /// What a cloud home's agent is told of deleting the user's files: to
    /// move them to the Trash, which the user can put them back from.
    fn trash() -> String {
        format!(
            "To delete the user's files, move them to the Trash with `gio \
             trash <path>`, where the user can put them back for \
             {TRASH_DAYS} days. Use `rm` only for your own temporary files."
        )
    }

    /// Whether its computer runs private commands
    /// ([`Exec::private`](lexe_bot_agent::computer::Exec::private)): a cloud
    /// one, or a Linux machine whose sandbox is in force.
    pub(crate) fn runs_private_commands(&self) -> bool {
        match self {
            Self::Machine(walls) =>
                cfg!(target_os = "linux") && walls.off().is_none(),
            Self::Cloud(computer) => computer.is_some(),
        }
    }

    /// Whether the agent has a computer here.
    pub fn has_computer(&self) -> bool {
        !matches!(self, Self::Cloud(None))
    }

    /// `tools` as the agent has them here: on a machine, within its walls.
    pub(crate) fn guarded(
        &self,
        tools: impl IntoIterator<Item = Arc<dyn Tool>>,
    ) -> Vec<Arc<dyn Tool>> {
        match self {
            Self::Machine(walls) => guarded(walls, tools).collect(),
            Self::Cloud(_) => tools.into_iter().collect(),
        }
    }

    /// `harness` as the agent runs here: without a computer, it leaves out
    /// the tools that work on one, and tells the model it has none.
    pub fn harness(&self, harness: AgentHarness) -> Arc<dyn Agent> {
        Arc::new(match self.has_computer() {
            true => harness,
            false => harness.without_computer(),
        })
    }

    /// What a new chat on a home at this site starts from: `harness`'s
    /// prompt, with a `skills` section, then a `computer` section on a
    /// cloud home with its computer.
    pub fn prompt(&self, harness: &dyn Agent) -> Prompt {
        let mut prompt = harness.prompt();
        let skills = skills::section(self.has_computer());
        AgentHarness::add_section(&mut prompt, "skills", &skills);
        if let Self::Cloud(Some(_)) = self {
            let computer =
                [Self::NOT_THEIRS, Self::SLEEP, &Self::trash()].join("\n\n");
            AgentHarness::add_section(&mut prompt, "computer", &computer);
        }
        prompt
    }
}

/// A harness, and what `lexebot` asks of one besides turns.
#[async_trait]
pub trait Agent: Harness {
    /// What a new chat starts from.
    fn prompt(&self) -> Prompt;

    /// The request `turn`'s next step on `computer` makes, which a prefill
    /// sends ahead of it, if the harness can tell.
    async fn request(
        &self,
        turn: &Turn,
        computer: &dyn Computer,
    ) -> Option<Request>;
}

/// The parts `lexebot run` uses.
pub struct RealWiring {
    /// Where a machine's agent works, and its relative paths resolve.
    pub home: PathBuf,
    /// Whether the home offers incognito chats, which only a test's may yet.
    // TODO(ai): Remove once clients offer incognito chats.
    #[cfg(feature = "test-utils")]
    pub incognito: bool,
    /// Whether a machine home's commands run in the sandbox: only
    /// `--no-sandbox`, for tests, says not.
    pub sandbox: bool,
}

#[cfg(feature = "test-utils")]
impl RealWiring {
    /// Set, it has a test's `lexebot` offer incognito chats.
    pub const INCOGNITO_VAR: &str = "LEXE_BOT_TEST_INCOGNITO";
}

impl Default for RealWiring {
    /// A machine's agent works in the user's home directory.
    fn default() -> Self {
        Self {
            home: helpers::home_dir(),
            #[cfg(feature = "test-utils")]
            incognito: env::var_os(Self::INCOGNITO_VAR).is_some(),
            sandbox: true,
        }
    }
}

#[async_trait]
impl Wiring for RealWiring {
    fn connect(&self, url: &str) -> Connect {
        let url = url.to_owned();
        Arc::new(move |provider: &api::Provider| {
            let key = SecretString::new(provider.key.clone());
            Arc::new(OpenAi::new(&url, Some(key)))
        })
    }

    async fn walls(
        &self,
        state_dir: &Path,
        proxy: Option<&Path>,
    ) -> anyhow::Result<Walls> {
        let mut machine = Machine::of(&self.home, state_dir);
        machine.programs.extend(proxy.map(Path::to_owned));
        Walls::build(&machine, self.sandbox).await
    }

    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
        site: &Site,
        bots: bool,
    ) -> Arc<dyn Agent> {
        let models = models(tap.models(), tap.sees_images(), bots);
        let tools = with_builtin(tools);
        let tools = match site {
            Site::Machine(walls) => machine_tools(walls, tools),
            Site::Cloud(_) => tools.collect(),
        };
        site.harness(AgentHarness::new(tap, tools, models))
    }

    fn computer(&self, site: &Site) -> (Arc<dyn Computer>, Option<Watch>) {
        match site {
            Site::Cloud(Some(computer)) => {
                let (computer, watch) = helpers::remote(*computer);
                (computer, Some(watch))
            }
            Site::Cloud(None) => (Arc::new(NoComputer), None),
            Site::Machine(walls) => {
                let fence = walls.fence();
                let local = LocalComputer::fenced(self.home.clone(), fence);
                (Arc::new(local), None)
            }
        }
    }

    fn sites(&self) -> Reach {
        Reach::from_env()
    }

    #[cfg(feature = "test-utils")]
    fn incognito(&self) -> bool {
        self.incognito
    }
}

/// `tools`, then the agent crate's own, but where one of `tools` has the
/// name of one of its own, which it replaces in its place.
pub fn with_builtin(
    tools: Vec<Arc<dyn Tool>>,
) -> impl Iterator<Item = Arc<dyn Tool>> {
    let builtin = tools::builtin();
    let replaces = |tool: &Arc<dyn Tool>| {
        builtin.iter().any(|own| own.name() == tool.name())
    };
    let (replacing, tools) = tools.into_iter().partition::<Vec<_>, _>(replaces);
    let builtin = builtin.into_iter().map(move |own| {
        let replacing = replacing.iter().find(|tool| tool.name() == own.name());
        replacing.cloned().unwrap_or(own)
    });
    tools.into_iter().chain(builtin)
}

/// `tools` as a machine home has them, held within its `walls`, and where the
/// walls keep a list of shared folders, `request_folder` last.
pub fn machine_tools(
    walls: &Walls,
    tools: impl IntoIterator<Item = Arc<dyn Tool>>,
) -> Vec<Arc<dyn Tool>> {
    let request = walls
        .folders
        .clone()
        .map(|folders| Arc::new(RequestFolder(folders)) as Arc<dyn Tool>);
    guarded(walls, tools).chain(request).collect()
}

/// `tools`, held within a machine's `walls`. `search` refuses the places
/// hidden from the agent, as it runs through `exec`, which no file call
/// sees. While the sandbox is off, each tool that runs a program, `search`
/// and `read_page` as well as `shell`, asks for approval whatever the mode,
/// as nothing then keeps its processes from what `lexebot` keeps.
fn guarded(
    walls: &Walls,
    tools: impl IntoIterator<Item = Arc<dyn Tool>>,
) -> impl Iterator<Item = Arc<dyn Tool>> {
    let hidden = Arc::new(Hidden::new(walls));
    let asks = walls.off().is_some();
    tools.into_iter().map(move |tool| {
        let tool: Arc<dyn Tool> = match tool.name() {
            "search" => Arc::new(GuardedSearch {
                search: tool,
                hidden: hidden.clone(),
            }),
            _ => tool,
        };
        match asks && tool.runs_programs() {
            true => Arc::new(AlwaysAsk(tool)),
            false => tool,
        }
    })
}

#[async_trait]
impl Agent for AgentHarness {
    fn prompt(&self) -> Prompt {
        AgentHarness::prompt(self, &[])
    }

    async fn request(
        &self,
        turn: &Turn,
        computer: &dyn Computer,
    ) -> Option<Request> {
        AgentHarness::request(self, turn, computer).await.ok()
    }
}

/// The tokens at which a routine's run compacts its chat, with bots on: a
/// bot's chat grows by each run, and a smaller context is a cheaper run.
const RUN_COMPACT_AT: u64 = 32_000;

/// How the harness uses each model the home serves: one `lexebot` knows by
/// its window, which sets how long its responses may be, and any other as
/// if its window were 32k tokens. Those of `seeing` see images. With `bots` on,
/// a turn nobody attends compacts at `RUN_COMPACT_AT` if that is sooner.
pub fn models(served: &[ModelId], seeing: &[ModelId], bots: bool) -> Models {
    /// Tinfoil's chat models with a 1M-token window. A response's limit
    /// counts its reasoning, which runs long on these, so theirs is higher.
    const LARGE: [&str; 4] = [
        "deepseek-v4-1-flash",
        "deepseek-v4-1-flash-1214",
        "glm-5-3",
        "kimi-k3-1-pro",
    ];
    /// Its chat models with windows of 128k to 256k tokens. A context at
    /// `compact_at` and a response at the higher limit would pass 128k.
    const MEDIUM: [&str; 3] = ["gemma4-31b", "gpt-oss-120b", "llama3-3-70b"];
    /// The outside models, with windows of 1M and 400k tokens. Each token
    /// costs far more there, so their contexts stay smaller.
    const OUTSIDE: [&str; 2] =
        ["anthropic/claude-sonnet-5.5", "openai/gpt-5.2"];
    let other = ModelConfig {
        max_tokens: 4_096,
        compact_at: Some(24_000),
        compact_run_at: bots.then_some(RUN_COMPACT_AT),
        sees_images: false,
    };
    let medium = ModelConfig {
        max_tokens: 16_384,
        compact_at: Some(96_000),
        ..other
    };
    let large = ModelConfig {
        max_tokens: 32_768,
        ..medium
    };
    let outside = ModelConfig {
        compact_at: Some(64_000),
        ..medium
    };
    let by_id = served
        .iter()
        .map(|model| {
            let config = match model.0.as_str() {
                id if LARGE.contains(&id) => large,
                id if MEDIUM.contains(&id) => medium,
                id if OUTSIDE.contains(&id) => outside,
                _ => other,
            };
            let sees_images = seeing.contains(model);
            (
                model.clone(),
                ModelConfig {
                    sees_images,
                    ..config
                },
            )
        })
        .collect();
    Models { by_id, other }
}

/// `lexebot computer --listen <addr>`: the tool server, serving this machine
/// as its user, from its home directory.
pub async fn serve_computer(listen: SocketAddr) -> anyhow::Result<()> {
    let home = helpers::home_dir();
    let listener = TcpListener::bind(listen)
        .await
        .with_context(|| format!("Failed to listen on {listen}"))?;
    let shown = home.display();
    tracing::info!("Serving the computer at {listen}, from {shown}");
    let computer = Arc::new(LocalComputer::new(home));
    server::serve(listener, computer)
        .await
        .context("The tool server failed")
}

// --- Tools on a machine --- //

/// The places hidden from a machine home's agent, as `search` checks the
/// paths it is given and finds against them: the protected places, and
/// what the whitelist doesn't give.
struct Hidden {
    /// Where relative paths resolve, unless the bounds give a `workdir`.
    home: PathBuf,
    places: Vec<PathBuf>,
    bounds: watch::Receiver<Bounds>,
}

impl Hidden {
    fn new(walls: &Walls) -> Self {
        let places = walls
            .protected
            .iter()
            .filter(|place| place.access == Access::None)
            .map(|place| place.path.clone());
        Self {
            home: walls.home.clone(),
            places: places.collect(),
            bounds: walls.fence().bounds,
        }
    }

    /// Refuses `path` if it is inside a hidden place.
    fn check(&self, path: &Path) -> Result<(), ComputerError> {
        let (whitelist, workdir) = {
            let bounds = self.bounds.borrow();
            (bounds.whitelist.clone(), bounds.workdir.clone())
        };
        let path = workdir.as_deref().unwrap_or(&self.home).join(path);
        let resolved = Self::resolved(&path);
        if self.places.iter().any(|place| resolved.starts_with(place)) {
            return Err(ComputerError::PermissionDenied(path));
        }
        match whitelist.map(|whitelist| whitelist.reach(&resolved)) {
            Some(reach::Reach::None) => Err(ComputerError::Unshared(path)),
            _ => Ok(()),
        }
    }

    /// `path` with its links resolved as far as it exists, and its `..`s
    /// taken one component at a time, as the system would.
    fn resolved(path: &Path) -> PathBuf {
        let mut resolved = PathBuf::new();
        for component in path.components() {
            match component {
                Component::ParentDir => {
                    resolved.pop();
                }
                Component::CurDir => (),
                other => {
                    resolved.push(other);
                    if let Ok(real) = resolved.canonicalize() {
                        resolved = real;
                    }
                }
            }
        }
        resolved
    }
}

/// A tool that asks for approval whatever the mode: on a machine whose
/// sandbox is off, one that runs a program.
struct AlwaysAsk(Arc<dyn Tool>);

#[async_trait]
impl Tool for AlwaysAsk {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn description(&self) -> &str {
        self.0.description()
    }

    fn schema(&self) -> Value {
        self.0.schema()
    }

    fn gate(&self, mode: Mode, input: &Value) -> Option<Gate> {
        self.0.gate(mode, input).or(Some(Gate::Approval))
    }

    fn needs_computer(&self) -> bool {
        self.0.needs_computer()
    }

    fn gate_reason(&self, mode: Mode, input: &Value) -> Option<GateReason> {
        match self.0.gate(mode, input) {
            Some(_) => self.0.gate_reason(mode, input),
            None => Some(GateReason::Unsandboxed),
        }
    }

    fn runs_programs(&self) -> bool {
        self.0.runs_programs()
    }

    fn snippet(&self) -> Option<&str> {
        self.0.snippet()
    }

    fn guidelines(&self) -> &[&str] {
        self.0.guidelines()
    }

    fn cancellable(&self) -> bool {
        self.0.cancellable()
    }

    fn ends_turn(&self) -> bool {
        self.0.ends_turn()
    }

    fn pages_read(&self, input: &Value) -> usize {
        self.0.pages_read(input)
    }

    async fn ready(&self) {
        self.0.ready().await
    }

    async fn bind(
        &self,
        input: &Value,
        computer: &dyn Computer,
        chat: Option<NodeId>,
        time_zone: Option<&str>,
    ) -> Result<Bound, ToolError> {
        self.0.bind(input, computer, chat, time_zone).await
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.0.run(input, cx).await
    }
}

/// `search` on a machine: refuses a path inside a hidden place, and drops
/// each match in a file inside one, as when it searches above it. Ripgrep
/// and the grep it falls back to both print a match's file, then a NUL,
/// which the drop reads.
struct GuardedSearch {
    search: Arc<dyn Tool>,
    hidden: Arc<Hidden>,
}

/// The computer a guarded search runs on: the home's, but for what it
/// drops from each command's output.
struct Excluding<'a> {
    computer: &'a dyn Computer,
    hidden: Arc<Hidden>,
}

/// A sink for a tool that streams nothing.
struct Quiet;

/// A search's output, taken line by line, each line cut to [`Self::MAX`]
/// bytes: its start, with its file's name, without the rest of it.
#[derive(Default)]
struct Lines {
    /// The line so far.
    held: Vec<u8>,
    /// Whether the line so far passed [`Self::MAX`].
    cut: bool,
}

impl Lines {
    /// The most of a line that is kept: far more than a file's name.
    const MAX: usize = 64 * 1024;

    /// Takes `data`, returning the whole lines it ends.
    fn push(&mut self, data: &[u8]) -> Vec<u8> {
        let mut whole = Vec::new();
        for piece in data.split_inclusive(|byte| *byte == b'\n') {
            let (body, ends) = match piece.split_last() {
                Some((b'\n', body)) => (body, true),
                _ => (piece, false),
            };
            if !self.cut {
                let room = Self::MAX - self.held.len();
                self.cut = body.len() > room;
                self.held.extend_from_slice(&body[..body.len().min(room)]);
            }
            if ends {
                self.held.push(b'\n');
                whole.append(&mut self.held);
                self.cut = false;
            }
        }
        whole
    }

    /// The last line, which the output ended without its newline.
    fn finish(self) -> Vec<u8> {
        self.held
    }
}

#[async_trait]
impl Tool for GuardedSearch {
    fn name(&self) -> &str {
        self.search.name()
    }

    fn description(&self) -> &str {
        self.search.description()
    }

    fn schema(&self) -> Value {
        self.search.schema()
    }

    fn gate(&self, mode: Mode, input: &Value) -> Option<Gate> {
        self.search.gate(mode, input)
    }

    fn needs_computer(&self) -> bool {
        self.search.needs_computer()
    }

    fn gate_reason(&self, mode: Mode, input: &Value) -> Option<GateReason> {
        self.search.gate_reason(mode, input)
    }

    fn runs_programs(&self) -> bool {
        self.search.runs_programs()
    }

    fn snippet(&self) -> Option<&str> {
        self.search.snippet()
    }

    fn guidelines(&self) -> &[&str] {
        self.search.guidelines()
    }

    fn cancellable(&self) -> bool {
        self.search.cancellable()
    }

    fn ends_turn(&self) -> bool {
        self.search.ends_turn()
    }

    async fn ready(&self) {
        self.search.ready().await
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let path = input.get("path").and_then(Value::as_str).unwrap_or("");
        let computer = cx.computer().await?;
        self.hidden
            .check(&computer.expand_home(tools::model_path(path)))?;
        let excluding = Excluding {
            computer,
            hidden: self.hidden.clone(),
        };
        let mut quiet = Quiet;
        let item = NodeId::from_array([0; 16]);
        let mut cx = ToolContext::new(&excluding, &mut quiet, item);
        self.search.run(input, &mut cx).await
    }
}

#[async_trait]
impl Computer for Excluding<'_> {
    fn state(&self) -> ComputerState {
        self.computer.state()
    }

    async fn ready(&self) -> Result<(), ComputerError> {
        self.computer.ready().await
    }

    async fn exec(&self, cmd: Exec) -> Result<ExecStream, ComputerError> {
        let events = self.computer.exec(cmd).await?;
        let state = (events, Lines::default(), self.hidden.clone(), None);
        let events = stream::unfold(state, |state| async move {
            let (mut events, mut lines, hidden, mut exit) = state;
            loop {
                if let Some(exit) = exit.take() {
                    return Some((exit, (events, lines, hidden, None)));
                }
                let event = match events.next().await {
                    // Only whole lines go out.
                    Some(ExecEvent::Stdout(data)) => {
                        let whole = lines.push(&data);
                        if whole.is_empty() {
                            continue;
                        }
                        ExecEvent::Stdout(hidden.kept(&whole))
                    }
                    Some(ExecEvent::Exit(status)) => {
                        let last = std::mem::take(&mut lines).finish();
                        exit = Some(ExecEvent::Exit(status));
                        ExecEvent::Stdout(hidden.kept(&last))
                    }
                    Some(event) => event,
                    None => return None,
                };
                return Some((event, (events, lines, hidden, exit)));
            }
        });
        Ok(ExecStream::new(events))
    }

    fn expand_home(&self, path: &Path) -> PathBuf {
        self.computer.expand_home(path)
    }

    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<FileRead, ComputerError> {
        self.computer.read(path, range).await
    }

    async fn stat(&self, path: &Path) -> Result<FileStat, ComputerError> {
        self.computer.stat(path).await
    }

    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), ComputerError> {
        self.computer.write(path, data).await
    }

    async fn append(
        &self,
        path: &Path,
        data: &[u8],
        private: bool,
    ) -> Result<(), ComputerError> {
        self.computer.append(path, data, private).await
    }

    async fn list(&self, path: &Path) -> Result<Vec<DirEntry>, ComputerError> {
        self.computer.list(path).await
    }

    async fn create_dir(&self, path: &Path) -> Result<(), ComputerError> {
        self.computer.create_dir(path).await
    }

    async fn rename(
        &self,
        from: &Path,
        to: &Path,
        replace: bool,
    ) -> Result<(), ComputerError> {
        self.computer.rename(from, to, replace).await
    }

    async fn replace(
        &self,
        from: &Path,
        to: &Path,
    ) -> Result<(), ComputerError> {
        self.computer.replace(from, to).await
    }

    async fn remove(
        &self,
        path: &Path,
        recursive: bool,
    ) -> Result<(), ComputerError> {
        self.computer.remove(path, recursive).await
    }

    async fn disk(&self) -> Result<Disk, ComputerError> {
        self.computer.disk().await
    }

    async fn connect(&self, port: u16) -> Result<Connection, ComputerError> {
        self.computer.connect(port).await
    }
}

#[async_trait]
impl TurnSink for Quiet {
    fn begin(&mut self) -> NodeId {
        NodeId::from_array([0; 16])
    }

    fn delta(&mut self, _: NodeId, _: DeltaField, _: &str) {}

    async fn finish(
        &mut self,
        _: NodeId,
        _: Payload,
        _: Option<String>,
    ) -> Result<u64, SinkError> {
        Ok(0)
    }
}

impl Hidden {
    /// Of a search's output, `lines`, those of no file inside a hidden
    /// place.
    fn kept(&self, lines: &[u8]) -> Vec<u8> {
        lines
            .split_inclusive(|byte| *byte == b'\n')
            .filter(|line| {
                let Some(nul) = line.iter().position(|byte| *byte == 0) else {
                    return true;
                };
                let file = String::from_utf8_lossy(&line[..nul]);
                self.check(Path::new(file.as_ref())).is_ok()
            })
            .flatten()
            .copied()
            .collect()
    }
}

mod helpers {
    use super::*;

    /// The user's home directory, where a machine's agent works.
    pub(super) fn home_dir() -> PathBuf {
        env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from)
    }

    /// A client of the tool server at `addr`, which is ready once the server
    /// answers, and the watch that pings the server until the client is
    /// dropped.
    pub(super) fn remote(addr: SocketAddr) -> (Arc<dyn Computer>, Watch) {
        /// How often the tool server is asked whether it is up.
        const EVERY: Duration = Duration::from_secs(2);
        /// How often it is asked while the computer starts, which each turn
        /// waits for.
        const STARTING_EVERY: Duration = Duration::from_millis(250);
        /// How long a ping may take while the computer starts.
        const STARTING_TIMEOUT: Duration = Duration::from_secs(1);
        let remote =
            Arc::new(RemoteComputer::new(addr, ComputerState::Starting));
        let weak = Arc::downgrade(&remote);
        let watch = async move {
            while let Some(remote) = weak.upgrade() {
                // A ping sent before the computer's network is up can hang,
                // its connect unanswered, so one sent while the computer
                // starts is cut short.
                let up = match remote.state() {
                    ComputerState::Ready => remote.ping().await.is_ok(),
                    _ => {
                        let ping = remote.ping();
                        let pinged =
                            tokio::time::timeout(STARTING_TIMEOUT, ping);
                        matches!(pinged.await, Ok(Ok(())))
                    }
                };
                let (state, next) = match up {
                    true => (ComputerState::Ready, EVERY),
                    false => (ComputerState::Starting, STARTING_EVERY),
                };
                remote.set_state(state);
                drop(remote);
                tokio::time::sleep(next).await;
            }
        };
        (remote, watch.boxed())
    }
}

#[cfg(test)]
pub(crate) mod test {
    use std::{collections::BTreeMap, fs};

    use lexe_bot_agent::{
        computer::local::{
            Fence,
            reach::{Place, PlaceKind, Whitelist},
        },
        harness::{TurnControl, TurnEnd},
        test_utils::{
            MemoryComputer, RecordingSink,
            endpoint::{Reply, ScriptedEndpoint},
        },
    };
    use lexe_bot_core::{
        ids::{ChatId, WriterId},
        log::Node,
        outside::OutsideModel,
    };
    use serde_json::json;

    use super::*;
    use crate::{sandbox::Sandbox, web::ReadPage};

    /// Runs `search` on `computer`, as a harness would.
    async fn search(
        search: &GuardedSearch,
        computer: &dyn Computer,
        input: Value,
    ) -> Result<String, ToolError> {
        let mut quiet = Quiet;
        let item = NodeId::from_array([1; 16]);
        let mut cx = ToolContext::new(computer, &mut quiet, item);
        search.run(input, &mut cx).await
    }

    /// A search on a machine refuses a path inside a hidden place, however
    /// it is put, and drops what it finds there when it searches above it,
    /// as ripgrep or grep prints it.
    #[tokio::test]
    async fn hidden_places_are_kept_from_search() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let state = home.join("state");
        fs::create_dir(&state).unwrap();
        fs::write(state.join("secret"), "the hex\n").unwrap();
        fs::write(home.join("notes.txt"), "the hex is elsewhere\n").unwrap();
        let hidden = Arc::new(Hidden {
            home: home.clone(),
            places: vec![state],
            bounds: Bounds::default().fixed(),
        });
        let builtin = tools::builtin()
            .into_iter()
            .find(|tool| tool.name() == "search");
        let guarded = GuardedSearch {
            search: builtin.unwrap(),
            hidden: hidden.clone(),
        };
        let computer = LocalComputer::new(home.clone());

        let paths = ["state", "./state", "~/state", "@state", "a/../state/"];
        for path in paths {
            let input = serde_json::json!({ "pattern": "hex", "path": path });
            let found = search(&guarded, &computer, input).await;
            assert!(found.is_err(), "{path}: {found:?}");
        }
        let input = serde_json::json!({ "pattern": "hex" });
        let found = search(&guarded, &computer, input).await.unwrap();
        assert!(found.contains("notes.txt"), "{found}");
        assert!(!found.contains("secret"), "{found}");

        let lines =
            b"state/secret\x002:the hex\n./notes.txt\x001:the hex\n--\n";
        let kept = hidden.kept(lines);
        assert_eq!(kept, b"./notes.txt\x001:the hex\n--\n");
    }

    /// A search on a machine with a whitelist starts in the bounds'
    /// `workdir`, takes `~` as the home folder, refuses a path that no share
    /// holds, and drops what it finds there.
    #[tokio::test]
    async fn unshared_places_are_kept_from_search() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let (shared, closed) = (home.join("shared"), home.join("closed"));
        for dir in [&shared, &closed] {
            fs::create_dir(dir).unwrap();
            fs::write(dir.join("notes.txt"), "the hex\n").unwrap();
        }
        let whitelist = Whitelist {
            roots: vec![home.clone()],
            places: vec![Place {
                path: shared.clone(),
                kind: PlaceKind::Shared(reach::Reach::Read),
            }],
        };
        let bounds = Bounds {
            whitelist: Some(Arc::new(whitelist)),
            workdir: Some(shared.clone()),
            ..Bounds::default()
        };
        let hidden = Arc::new(Hidden {
            home: home.clone(),
            places: Vec::new(),
            bounds: bounds.clone().fixed(),
        });
        let builtin = tools::builtin()
            .into_iter()
            .find(|tool| tool.name() == "search");
        let guarded = GuardedSearch {
            search: builtin.unwrap(),
            hidden: hidden.clone(),
        };
        let fence = Fence {
            bounds: bounds.fixed(),
            ..Fence::default()
        };
        let computer = LocalComputer::fenced(home.clone(), fence);

        let closed = closed.display().to_string();
        for path in [closed.as_str(), "../closed", "..", "~", "~/closed"] {
            let input = serde_json::json!({ "pattern": "hex", "path": path });
            let found = search(&guarded, &computer, input).await;
            let refused = found.unwrap_err().to_string();
            assert!(refused.contains("call request_folder"), "{refused}");
        }
        for path in [None, Some("~/shared")] {
            let input = serde_json::json!({ "pattern": "hex", "path": path });
            let found = search(&guarded, &computer, input).await.unwrap();
            assert!(found.contains("notes.txt"), "{found}");
        }

        let lines = b"../closed/notes.txt\x001:the hex\nnotes.txt\x001:hex\n";
        let kept = hidden.kept(lines);
        assert_eq!(kept, b"notes.txt\x001:hex\n");
    }

    /// On a machine whose sandbox is off, `shell` asks for approval even in
    /// `auto` mode; in the sandbox, and on a cloud home, it doesn't.
    #[test]
    fn machine_programs_ask_outside_the_sandbox() {
        let temp = tempfile::tempdir().unwrap();
        let machine = |sandbox| {
            let walls = Walls {
                home: temp.path().to_owned(),
                protected: Vec::new(),
                sandbox,
                env: Vec::new(),
                folders: None,
            };
            machine_tools(&walls, tools::builtin())
        };
        let off = machine(Sandbox::Off("Off for the test".to_owned()));
        let in_force = machine(Sandbox::InForce(Vec::new()));
        let gate = |tools: &[Arc<dyn Tool>], name: &str, mode| {
            let tool = tools.iter().find(|tool| tool.name() == name).unwrap();
            tool.gate(mode, &serde_json::json!({ "command": "ls" }))
        };
        assert_eq!(gate(&off, "shell", Mode::Auto), Some(Gate::Approval));
        assert_eq!(gate(&off, "shell", Mode::Ask), Some(Gate::Approval));
        assert_eq!(gate(&in_force, "shell", Mode::Auto), None);
        assert_eq!(gate(&in_force, "shell", Mode::Ask), Some(Gate::Approval));
        assert_eq!(gate(&tools::builtin(), "shell", Mode::Auto), None);
        assert_eq!(gate(&off, "search", Mode::Auto), Some(Gate::Approval));
        assert_eq!(gate(&in_force, "search", Mode::Auto), None);
        assert_eq!(gate(&off, "read", Mode::Auto), None);
        assert_eq!(off.len(), tools::builtin().len());
    }

    /// Each machine tool that runs a program, found by running it, asks for
    /// approval in `auto` mode while the sandbox is off, and keeps its count
    /// of pages read.
    #[tokio::test]
    async fn every_tool_that_runs_a_program_asks_outside_the_sandbox() {
        let temp = tempfile::tempdir().unwrap();
        let walls = Walls {
            home: temp.path().to_owned(),
            protected: Vec::new(),
            sandbox: Sandbox::Off("Off for the test".to_owned()),
            folders: None,
            env: Vec::new(),
        };
        let read_page = Arc::new(ReadPage::default()) as Arc<dyn Tool>;
        let tools = tools::builtin().into_iter().chain([read_page]);
        let tools = tools.collect::<Vec<_>>();
        let pages = |tools: &[Arc<dyn Tool>]| {
            let pages = tools.iter().map(|tool| {
                let input = sample(&tool.schema());
                tool.pages_read(&input)
            });
            pages.collect::<Vec<_>>()
        };
        let unguarded = pages(&tools);
        let tools = machine_tools(&walls, tools);
        assert_eq!(pages(&tools), unguarded);
        let mut running = Vec::new();
        for tool in tools {
            let input = sample(&tool.schema());
            let computer = MemoryComputer::new(ComputerState::Ready);
            let mut sink = RecordingSink::default();
            let item = NodeId::from_array([1; 16]);
            let mut cx = ToolContext::new(&computer, &mut sink, item);
            let _ = tool.run(input.clone(), &mut cx).await;
            if !computer.execs().is_empty() {
                let name = tool.name();
                let gate = tool.gate(Mode::Auto, &input);
                assert_eq!(gate, Some(Gate::Approval), "{name}");
                running.push(name.to_owned());
            }
        }
        assert_eq!(running, ["shell", "search", "read_page"]);
    }

    /// Outside the sandbox, a `shell` call's node says why it asks where
    /// only the machine has it ask: in `auto` mode, and not in `ask`.
    #[tokio::test]
    async fn a_call_outside_the_sandbox_says_why_it_asks() {
        let temp = tempfile::tempdir().unwrap();
        let walls = Walls {
            home: temp.path().to_owned(),
            protected: Vec::new(),
            sandbox: Sandbox::Off("Off for the test".to_owned()),
            folders: None,
            env: Vec::new(),
        };
        let input = json!({ "command": "ls" }).to_string();
        let cases = [
            (Mode::Auto, Some(GateReason::Unsandboxed)),
            (Mode::Ask, None),
        ];
        for (mode, reason) in cases {
            let tools = machine_tools(&walls, tools::builtin());
            let replies = [Reply::calls("", &[("c1", "shell", &input)])];
            let endpoint = ScriptedEndpoint::start(replies).await;
            let provider = Arc::new(OpenAi::new(endpoint.url(), None));
            let harness =
                AgentHarness::new(provider, tools, models(&[], &[], false));

            let user = Payload::User {
                text: "List my files".to_owned(),
                attachments: Vec::new(),
                author: WriterId::from_array([1; 16]),
                from: None,
                tz: None,
            };
            let asked = Node {
                id: NodeId::from_array([0xa0; 16]),
                chat: ChatId::from_array([2; 16]),
                parent: None,
                at: 0,
                re: None,
                payload: user,
                harness: None,
            };
            let turn = Turn {
                chat: ChatId::from_array([2; 16]),
                path: vec![asked],
                runs: BTreeMap::new(),
                prompt: harness.prompt(&[]),
                model: ModelId::from("glm-5-3"),
                effort: None,
                mode,
                unattended: false,
                sections: Vec::new(),
            };
            let computer = MemoryComputer::new(ComputerState::Ready);
            let mut sink = RecordingSink::default();
            let (mut ctl, _handle) = TurnControl::new();
            let end = harness.run(turn, &computer, &mut sink, &mut ctl).await;
            let (gated, call) = *sink.finished().last().unwrap();
            assert_eq!(end.unwrap(), TurnEnd::Approval { call: gated });
            let expected = Payload::ToolCall {
                call: "c1".to_owned(),
                name: "shell".to_owned(),
                input: input.clone(),
                gate: Some(Gate::Approval),
                reason,
                preview: None,
            };
            assert_eq!(*call, expected, "{mode:?}");
        }
    }

    /// An input that `schema` takes, with each required field filled.
    pub(crate) fn sample(schema: &Value) -> Value {
        match schema["type"].as_str() {
            Some("object") => {
                let required = schema["required"].as_array();
                let fields = required.into_iter().flatten().map(|name| {
                    let name = name.as_str().unwrap();
                    (name.to_owned(), sample(&schema["properties"][name]))
                });
                Value::Object(fields.collect())
            }
            Some("array") => json!([sample(&schema["items"])]),
            Some("integer" | "number") => json!(1),
            Some("boolean") => json!(false),
            _ if schema["enum"].is_array() => schema["enum"][0].clone(),
            _ if schema["format"] == "uri" => json!("https://example.com"),
            _ => json!("x"),
        }
    }

    /// A search's line is cut to its start, however long, and the lines
    /// after it come whole.
    #[test]
    fn long_lines_are_cut() {
        let mut lines = Lines::default();
        let long = vec![b'x'; 3 * Lines::MAX];
        let mut whole = lines.push(b"a.txt\x001:");
        whole.extend(lines.push(&long));
        assert!(lines.held.len() <= Lines::MAX);
        whole.extend(lines.push(b"x\nb.txt\x002:short\nc.t"));
        whole.extend(lines.finish());
        let first = whole.split(|byte| *byte == b'\n').next().unwrap();
        assert_eq!(first.len(), Lines::MAX);
        assert!(first.starts_with(b"a.txt\x001:"));
        let rest = &whole[first.len()..];
        assert_eq!(rest, b"\nb.txt\x002:short\nc.t");
    }

    /// Each model `lexebot` knows, every outside one among them, has the limit
    /// of its window's size. All of a route compact at the same size. Any
    /// other's are smaller.
    #[test]
    fn a_models_window_sets_its_limits() {
        let limits = [
            ("deepseek-v4-1-flash", 32_768, 96_000),
            ("deepseek-v4-1-flash-1214", 32_768, 96_000),
            ("glm-5-3", 32_768, 96_000),
            ("kimi-k3-1-pro", 32_768, 96_000),
            ("gemma4-31b", 16_384, 96_000),
            ("gpt-oss-120b", 16_384, 96_000),
            ("llama3-3-70b", 16_384, 96_000),
            ("anthropic/claude-sonnet-5.5", 16_384, 64_000),
            ("openai/gpt-5.2", 16_384, 64_000),
            ("tiny", 4_096, 24_000),
        ];
        for outside in &OutsideModel::ALL {
            let known = limits.iter().any(|(id, ..)| *id == outside.id);
            assert!(known, "{}", outside.id);
        }
        let served = limits.map(|(id, ..)| ModelId::from(id));
        let models = models(&served, &[], false);
        for (id, max_tokens, compact_at) in limits {
            let config = models.get(&ModelId::from(id));
            assert_eq!(config.max_tokens, max_tokens, "{id}");
            assert_eq!(config.compact_at, Some(compact_at), "{id}");
        }
    }

    /// With bots on, a run on a model of a large window compacts at
    /// [`RUN_COMPACT_AT`], and one on any other at its own, smaller,
    /// threshold. With bots off, a run compacts as the person's turns do.
    #[test]
    fn runs_compact_sooner_with_bots() {
        let known = ModelId::from("glm-5-3");
        let listed = [known.clone()];
        let other = ModelId::from("tiny");
        let compact_at = |bots, model| {
            let config = models(&listed, &[], bots).get(model);
            (config.compact_at, config.compact_run_at)
        };
        let run_at = Some(RUN_COMPACT_AT);
        assert_eq!(compact_at(true, &known), (Some(96_000), run_at));
        assert_eq!(compact_at(true, &other), (Some(24_000), run_at));
        assert_eq!(compact_at(false, &known), (Some(96_000), None));
    }

    /// A ping that hangs while the computer starts, as one sent before the
    /// computer's network is up can, is cut short, and the next finds the
    /// computer ready. Uncut, the hung ping would wait 15 s for its reply.
    #[tokio::test]
    async fn a_hung_ping_doesnt_hold_a_starting_computer() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (computer, watch) = helpers::remote(listener.local_addr().unwrap());
        tokio::spawn(watch);
        let (_hung, _) = listener.accept().await.unwrap();
        let served = Arc::new(MemoryComputer::new(ComputerState::Ready));
        tokio::spawn(server::serve(listener, served));

        let ready = computer.ready();
        tokio::time::timeout(Duration::from_secs(10), ready)
            .await
            .unwrap()
            .unwrap();
    }
}
