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
use lexe_bot_agent::{
    agent::{AgentHarness, ModelConfig, Models},
    computer::{
        Computer, ComputerError, DirEntry, Exec, ExecStream,
        local::LocalComputer, remote::RemoteComputer, server,
    },
    harness::{Harness, Turn},
    provider::{Provider, Request, openai::OpenAi},
    tools::{self, Tool},
};
use lexe_bot_core::{api, ids::ModelId, log::Prompt, session::ComputerState};
use secrecy::SecretString;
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

    /// The harness, calling the model through `tap`, with `tools` besides
    /// its own.
    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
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
    ) -> Arc<dyn Agent> {
        let models = models(tap.models());
        let tools = tools::builtin().into_iter().chain(tools).collect();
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
/// directory, which the agent, as `botd`'s user, could otherwise read. Its
/// commands can still reach them.
struct Guarded {
    computer: LocalComputer,
    /// Where relative paths resolve.
    home: PathBuf,
    /// The state directory, resolved.
    private: PathBuf,
}

impl Guarded {
    fn new(home: PathBuf, state_dir: &Path) -> Self {
        Self {
            computer: LocalComputer::new(home.clone()),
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

mod helpers {
    use super::*;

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
}
