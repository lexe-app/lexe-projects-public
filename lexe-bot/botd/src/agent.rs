//! How `botd` builds the agent from `lexe-bot-agent`'s parts: the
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
use futures_util::stream;
use lexe_bot_agent::{
    agent::{AgentHarness, ModelConfig, Models},
    computer::{
        Computer, ComputerError, DirEntry, Exec, ExecEvent, ExecStream,
        local::LocalComputer, remote::RemoteComputer, server,
    },
    harness::{Harness, SinkError, Turn, TurnSink},
    provider::{Provider, Request, openai::OpenAi},
    tools::{self, Tool, ToolContext, ToolError},
};
use lexe_bot_core::{
    api,
    ids::{ModelId, NodeId},
    log::{Gate, Mode, Payload, Prompt},
    session::{ComputerState, DeltaField},
};
use lexe_byte_array::ByteArray;
use secrecy::SecretString;
use serde_json::Value;
use tokio::net::TcpListener;

use crate::{start::Place, tap::Tap};

/// How `botd` builds the agent's parts, once it knows what `home/start`
/// gave it. [`RealWiring`] for `botd run`; tests give their own.
pub trait Wiring: Send + Sync {
    /// A client of the provider at `url`, with what `home/start` gave for
    /// it.
    fn provider(
        &self,
        url: &str,
        provider: &api::Provider,
    ) -> Arc<dyn Provider>;

    /// The harness of a home at `place`, calling the model through `tap`,
    /// with `tools` besides its own.
    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
        place: &Place,
    ) -> Arc<dyn Agent>;

    /// The computer of a home at `place`. On a machine, its file calls must
    /// refuse paths inside the state directory.
    fn computer(&self, place: &Place) -> Arc<dyn Computer>;
}

/// A harness, and what `botd` asks of one besides turns.
pub trait Agent: Harness {
    /// What a new chat starts from.
    fn prompt(&self) -> Prompt;

    /// The request `turn`'s next step makes, which a prefill sends ahead of
    /// it, if the harness can tell.
    fn request(&self, turn: &Turn) -> Option<Request>;
}

/// The parts `botd run` uses.
pub struct RealWiring {
    /// Where a machine's agent works, and its relative paths resolve.
    pub home: PathBuf,
}

impl Default for RealWiring {
    /// A machine's agent works in the user's home directory.
    fn default() -> Self {
        Self {
            home: helpers::home_dir(),
        }
    }
}

impl Wiring for RealWiring {
    fn provider(
        &self,
        url: &str,
        provider: &api::Provider,
    ) -> Arc<dyn Provider> {
        let key = SecretString::new(provider.key.clone());
        Arc::new(OpenAi::new(url, Some(key)))
    }

    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
        place: &Place,
    ) -> Arc<dyn Agent> {
        let models = models(tap.models());
        let builtin = match place {
            Place::Machine { state_dir } => {
                let dir = StateDir::new(self.home.clone(), state_dir);
                helpers::on_machine(tools::builtin(), Arc::new(dir))
            }
            Place::Cloud { .. } => tools::builtin(),
        };
        let tools = builtin.into_iter().chain(tools).collect();
        Arc::new(AgentHarness::new(tap, tools, models))
    }

    fn computer(&self, place: &Place) -> Arc<dyn Computer> {
        match place {
            Place::Cloud { computer } => helpers::remote(*computer),
            Place::Machine { state_dir } =>
                Arc::new(Guarded::new(self.home.clone(), state_dir)),
        }
    }
}

impl Agent for AgentHarness {
    fn prompt(&self) -> Prompt {
        AgentHarness::prompt(self, &[])
    }

    fn request(&self, turn: &Turn) -> Option<Request> {
        AgentHarness::request(self, turn).ok()
    }
}

/// How the harness uses each model the provider serves: one `botd` knows
/// by its window, and any other as if its window were 32k tokens.
pub fn models(served: &[ModelId]) -> Models {
    /// Tinfoil's chat models, whose windows are 128k tokens or more.
    const KNOWN: [&str; 6] = [
        "deepseek-v4-1-flash",
        "gemma4-31b",
        "glm-5-3",
        "gpt-oss-120b",
        "kimi-k3-1-pro",
        "llama3-3-70b",
    ];
    let known = ModelConfig {
        max_tokens: 16_384,
        compact_at: Some(96_000),
    };
    let other = ModelConfig {
        max_tokens: 4_096,
        compact_at: Some(24_000),
    };
    let by_id = served
        .iter()
        .filter(|model| KNOWN.contains(&model.0.as_str()))
        .map(|model| (model.clone(), known))
        .collect();
    Models { by_id, other }
}

/// `botd computer --listen <addr>`: the tool server, serving this machine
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

// --- Computer --- //

/// A machine, whose file calls refuse paths inside `botd`'s state
/// directory, which the agent, as `botd`'s user, could otherwise read.
///
/// It checks a path, then the call opens it by name again, so a process
/// that swaps in a link in between wins the race; that takes a process
/// running alongside, as only a command can be, and a command can read the
/// directory anyway. Only keeping the agent's processes out of the
/// directory would stop both.
struct Guarded {
    computer: LocalComputer,
    dir: Arc<StateDir>,
}

/// The state directory, as a guard checks paths against it.
struct StateDir {
    /// Where relative paths resolve.
    home: PathBuf,
    /// The state directory, resolved.
    private: PathBuf,
}

impl Guarded {
    fn new(home: PathBuf, state_dir: &Path) -> Self {
        Self {
            computer: LocalComputer::new(home.clone()),
            dir: Arc::new(StateDir::new(home, state_dir)),
        }
    }

    fn check(&self, path: &Path) -> Result<(), ComputerError> {
        self.dir.check(path)
    }
}

impl StateDir {
    fn new(home: PathBuf, state_dir: &Path) -> Self {
        Self {
            private: Self::resolved(state_dir),
            home,
        }
    }

    /// Refuses `path` if it is inside the state directory.
    fn check(&self, path: &Path) -> Result<(), ComputerError> {
        let path = self.home.join(path);
        match Self::resolved(&path).starts_with(&self.private) {
            true => Err(ComputerError::PermissionDenied(path)),
            false => Ok(()),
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

#[async_trait]
impl Computer for Guarded {
    fn state(&self) -> ComputerState {
        self.computer.state()
    }

    async fn ready(&self) -> Result<(), ComputerError> {
        self.computer.ready().await
    }

    async fn exec(&self, cmd: Exec) -> Result<ExecStream, ComputerError> {
        self.computer.exec(cmd).await
    }

    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<Vec<u8>, ComputerError> {
        self.check(path)?;
        self.computer.read(path, range).await
    }

    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), ComputerError> {
        self.check(path)?;
        self.computer.write(path, data).await
    }

    async fn list(&self, path: &Path) -> Result<Vec<DirEntry>, ComputerError> {
        self.check(path)?;
        self.computer.list(path).await
    }
}

// --- Tools on a machine --- //

/// A tool that asks for approval whatever the mode: on a machine, one that
/// runs a command, which no guard can check, as the agent's processes
/// can reach what `botd` keeps until they run in a sandbox.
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

    fn snippet(&self) -> Option<&str> {
        self.0.snippet()
    }

    fn guidelines(&self) -> &[&str] {
        self.0.guidelines()
    }

    fn cancellable(&self) -> bool {
        self.0.cancellable()
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.0.run(input, cx).await
    }
}

/// `search` on a machine: refuses a path inside the state directory, and
/// drops each match in a file inside it, as when it searches above it.
/// Ripgrep and the grep it falls back to both print a match's file, then a
/// NUL, which the drop reads.
struct GuardedSearch {
    search: Arc<dyn Tool>,
    dir: Arc<StateDir>,
}

/// The computer a guarded search runs on: the home's, but for what it
/// drops from each command's output.
struct Excluding<'a> {
    computer: &'a dyn Computer,
    dir: Arc<StateDir>,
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

    fn snippet(&self) -> Option<&str> {
        self.search.snippet()
    }

    fn guidelines(&self) -> &[&str] {
        self.search.guidelines()
    }

    fn cancellable(&self) -> bool {
        self.search.cancellable()
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let path = input.get("path").and_then(Value::as_str).unwrap_or("");
        self.dir.check(&helpers::tool_path(path))?;
        let computer = cx.computer().await?;
        let excluding = Excluding {
            computer,
            dir: self.dir.clone(),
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
        let state = (events, Lines::default(), self.dir.clone(), None);
        let events = stream::unfold(state, |state| async move {
            let (mut events, mut lines, dir, mut exit) = state;
            loop {
                if let Some(exit) = exit.take() {
                    return Some((exit, (events, lines, dir, None)));
                }
                let event = match events.next().await {
                    // Only whole lines go out.
                    Some(ExecEvent::Stdout(data)) => {
                        let whole = lines.push(&data);
                        if whole.is_empty() {
                            continue;
                        }
                        ExecEvent::Stdout(dir.kept(&whole))
                    }
                    Some(ExecEvent::Exit(status)) => {
                        let last = std::mem::take(&mut lines).finish();
                        exit = Some(ExecEvent::Exit(status));
                        ExecEvent::Stdout(dir.kept(&last))
                    }
                    Some(event) => event,
                    None => return None,
                };
                return Some((event, (events, lines, dir, exit)));
            }
        });
        Ok(ExecStream::new(events))
    }

    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<Vec<u8>, ComputerError> {
        self.computer.read(path, range).await
    }

    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), ComputerError> {
        self.computer.write(path, data).await
    }

    async fn list(&self, path: &Path) -> Result<Vec<DirEntry>, ComputerError> {
        self.computer.list(path).await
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
    ) -> Result<(), SinkError> {
        Ok(())
    }
}

impl StateDir {
    /// Of a search's output, `lines`, those of no file inside the state
    /// directory.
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

    /// The tools that run a command, which no guard can check.
    pub(super) const COMMANDS: [&str; 1] = ["shell"];

    /// `tools` as a machine home has them, its state directory `dir`:
    /// `search` guarded, as it runs through `exec`, which no file guard
    /// sees, and each tool that runs a command asking for approval
    /// whatever the mode.
    pub(super) fn on_machine(
        tools: Vec<Arc<dyn Tool>>,
        dir: Arc<StateDir>,
    ) -> Vec<Arc<dyn Tool>> {
        let guarded = |tool: Arc<dyn Tool>| -> Arc<dyn Tool> {
            match tool.name() {
                "search" => Arc::new(GuardedSearch {
                    search: tool,
                    dir: dir.clone(),
                }),
                name if COMMANDS.contains(&name) => Arc::new(AlwaysAsk(tool)),
                _ => tool,
            }
        };
        tools.into_iter().map(guarded).collect()
    }

    /// `path` as the agent's tools take it: `~` is the home, and a leading
    /// `@` goes.
    pub(super) fn tool_path(path: &str) -> PathBuf {
        let path = path.strip_prefix('@').unwrap_or(path);
        match path.strip_prefix('~') {
            Some("") => PathBuf::new(),
            Some(rest) if rest.starts_with('/') =>
                PathBuf::from(rest.trim_start_matches('/')),
            _ => PathBuf::from(path),
        }
    }

    /// The user's home directory, where a machine's agent works.
    pub(super) fn home_dir() -> PathBuf {
        env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from)
    }

    /// A client of the tool server at `addr`, which is ready once the server
    /// answers.
    pub(super) fn remote(addr: SocketAddr) -> Arc<dyn Computer> {
        /// How often the tool server is asked whether it is up.
        const EVERY: Duration = Duration::from_secs(2);
        let remote =
            Arc::new(RemoteComputer::new(addr, ComputerState::Starting));
        let weak = Arc::downgrade(&remote);
        tokio::spawn(async move {
            while let Some(remote) = weak.upgrade() {
                let state = match remote.ping().await {
                    Ok(()) => ComputerState::Ready,
                    Err(_) => ComputerState::Starting,
                };
                remote.set_state(state);
                drop(remote);
                tokio::time::sleep(EVERY).await;
            }
        });
        remote
    }
}

#[cfg(test)]
mod test {
    use std::fs;

    use super::*;

    fn denied<T>(result: Result<T, ComputerError>) -> bool {
        matches!(result, Err(ComputerError::PermissionDenied(_)))
    }

    /// File calls inside the state directory are refused, however the path
    /// gets there, and others go through.
    #[tokio::test]
    async fn the_state_directory_is_refused() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path().canonicalize().unwrap();
        let state = home.join(".lexe-bot");
        fs::create_dir(&state).unwrap();
        fs::write(state.join("secret"), "hex").unwrap();
        std::os::unix::fs::symlink(&state, home.join("link")).unwrap();
        let computer = Guarded::new(home.clone(), &state);

        let refused = [
            ".lexe-bot/secret",
            "./.lexe-bot/new",
            "docs/../.lexe-bot/secret",
            "link/secret",
            ".lexe-bot",
        ];
        for path in refused {
            let path = Path::new(path);
            assert!(denied(computer.read(path, None).await), "{path:?}");
            assert!(denied(computer.write(path, b"x").await), "{path:?}");
            assert!(denied(computer.list(path).await), "{path:?}");
        }
        let absolute = state.join("secret");
        assert!(computer.read(&absolute, None).await.is_err());

        computer.write(Path::new("notes.txt"), b"hi").await.unwrap();
        let read = computer.read(Path::new("notes.txt"), None).await;
        assert_eq!(read.unwrap(), b"hi");
        assert_eq!(fs::read_to_string(state.join("secret")).unwrap(), "hex");
    }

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

    /// A search on a machine refuses a path inside the state directory,
    /// however it is put, and drops what it finds there when it searches
    /// above it, as ripgrep or grep prints it.
    #[tokio::test]
    async fn the_state_directory_is_kept_from_search() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let state = home.join("state");
        fs::create_dir(&state).unwrap();
        fs::write(state.join("secret"), "the hex\n").unwrap();
        fs::write(home.join("notes.txt"), "the hex is elsewhere\n").unwrap();
        let dir = Arc::new(StateDir::new(home.clone(), &state));
        let builtin = tools::builtin()
            .into_iter()
            .find(|tool| tool.name() == "search");
        let guarded = GuardedSearch {
            search: builtin.unwrap(),
            dir: dir.clone(),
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
        let kept = dir.kept(lines);
        assert_eq!(kept, b"./notes.txt\x001:the hex\n--\n");
    }

    /// On a machine, `shell` asks for approval even in `auto` mode, and
    /// `search` is guarded; on a cloud home, they are as they come.
    #[test]
    fn machine_tools_ask_for_commands() {
        let temp = tempfile::tempdir().unwrap();
        let dir = StateDir::new(temp.path().to_owned(), &temp.path().join("s"));
        let machine = helpers::on_machine(tools::builtin(), Arc::new(dir));
        let gate = |tools: &[Arc<dyn Tool>], name: &str, mode| {
            let tool = tools.iter().find(|tool| tool.name() == name).unwrap();
            tool.gate(mode, &serde_json::json!({ "command": "ls" }))
        };
        assert_eq!(gate(&machine, "shell", Mode::Auto), Some(Gate::Approval));
        assert_eq!(gate(&machine, "shell", Mode::Ask), Some(Gate::Approval));
        assert_eq!(gate(&tools::builtin(), "shell", Mode::Auto), None);
        assert_eq!(gate(&machine, "read", Mode::Auto), None);
        assert_eq!(machine.len(), tools::builtin().len());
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
}
