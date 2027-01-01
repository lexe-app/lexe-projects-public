//! `lexebot`: the daemon (`lexebot run`), the tool server (`lexebot computer`),
//! and the CLI that talks to a running daemon.

use std::{
    env,
    ffi::OsString,
    net::SocketAddr,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process, ptr, thread,
    time::{Duration, Instant},
};

use anyhow::Context;
use clap::{Parser, Subcommand};
use lexe_bot_core::ids::ChatId;
use lexebot::{
    agent::{self, RealWiring},
    cli,
    folders::Access,
    logging,
    login::Login,
    proxy::Proxy,
    release,
    run::{Exit, Running},
    start::{
        self, AnotherRuns, Limits, LongSocket, MachineFiles, NoHome, Start,
    },
    vault::{Changed, Refused, VaultKind},
};
use tokio::{
    runtime::Runtime,
    signal::{self, unix::SignalKind},
};

/// How long a restart waits for the children that the runtime's end killed
/// to end, so that it reaps them.
const REAP_WAIT: Duration = Duration::from_secs(2);

/// How long `lexebot` waits at its end for the runtime's tasks to end. One
/// stuck in a call that never returns, as a read of a hung disk, would
/// otherwise hold the exit, and a restart, for good.
const EXIT_WAIT: Duration = Duration::from_secs(5);

/// Where every home this binary makes or runs keeps its secrets: the
/// platform's place, the login keychain on macOS. No argument or variable
/// changes it; only a test, calling the library itself, keeps them in files.
const VAULT_KIND: VaultKind = VaultKind::Platform;

#[derive(Parser)]
#[command(
    version = release::VERSION.as_str(),
    about = "lexe.bot's agent daemon, and its CLI"
)]
struct Args {
    /// A machine home's state directory.
    #[arg(long, global = true)]
    state_dir: Option<PathBuf>,
    /// The name of a machine home's user service: launchd's label, or the
    /// systemd unit's without `.service`. The one `lexebot install` recorded
    /// unless given.
    #[arg(long, global = true)]
    service: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Runs the daemon: as a lexe.cloud tenant service if hostd started it,
    /// otherwise as this machine's home.
    Run {
        /// How many records that no writer signed, or that don't open, a
        /// machine home reads before it halts.
        #[arg(long, default_value_t = Limits::default().max_unauthentic)]
        max_unauthentic: u64,
        /// How large a machine home's replica of the log may grow, in bytes,
        /// before the home halts.
        #[arg(long, default_value_t = Limits::default().max_replica_bytes)]
        max_replica_bytes: u64,
        /// Runs a machine home's commands outside the sandbox, so that each
        /// asks for approval whatever the mode. For tests.
        #[arg(long)]
        no_sandbox: bool,
    },
    /// Runs the tool server, which lets whoever reaches it act on this
    /// machine as its user.
    ///
    /// It has no authentication, so it listens on loopback unless told
    /// otherwise. A tenant's container, which only its host reaches, passes
    /// `--listen 0.0.0.0:3300`.
    Computer {
        #[arg(long, default_value = "127.0.0.1:3300")]
        listen: SocketAddr,
    },
    /// Makes this machine a home of your account, which you approve on a
    /// device where you are signed in, keeps what the home needs here, and
    /// installs its service.
    Login {
        /// lexe.bot's backend; that of the deployment that lexebot was
        /// installed from unless given.
        #[arg(long)]
        backend: Option<String>,
        /// lexe.bot's web client, where the link to approve opens; the
        /// backend's origin unless given.
        #[arg(long)]
        web: Option<String>,
        /// Signs in here instead, with your account's email or number, its
        /// password and, by email, a code mailed there; installs no service.
        #[arg(long, conflicts_with_all = ["web", "no_service"])]
        password: bool,
        /// Installs no service: `lexebot install` does later.
        #[arg(long)]
        no_service: bool,
        /// The model provider's OpenAI-style endpoint, which sees every
        /// turn's plaintext.
        #[arg(long, default_value = Proxy::TINFOIL_URL)]
        provider: String,
        /// What your devices call this machine; its host name unless given.
        #[arg(long)]
        name: Option<String>,
    },
    /// Retires this machine's home, with your account's password, removes
    /// its service, and removes what `login` kept.
    Logout,
    /// Installs the user service that runs `lexebot run` whenever you are
    /// logged in to this machine, and starts it.
    Install,
    /// Stops and removes the user service. The home stays logged in.
    Uninstall,
    /// Updates lexebot, as lexe.bot's installer installed it, to the latest
    /// release of the home's deployment, or with no home, of the one it was
    /// installed from, and restarts the home's service.
    Update,
    /// The home, its service, its computer and its running chats.
    Status,
    /// Shows a code to pair a device with this machine's home.
    Pair,
    /// Lists the folders of this computer you share with the agent, or
    /// shares or stops sharing one.
    Folders {
        #[command(subcommand)]
        change: Option<FoldersChange>,
    },
    /// Lists the chats.
    Chats,
    /// Chats in the terminal: with chat `chat`, or a new one.
    Chat { chat: Option<ChatId> },
    /// Sends a message, and prints the reply.
    Send {
        /// The chat; a new one if omitted.
        #[arg(long)]
        chat: Option<ChatId>,
        #[arg(required = true)]
        text: Vec<String>,
    },
    /// Follows the daemon's log.
    Logs,
}

/// A change to the folders you share with the agent.
#[derive(Subcommand)]
enum FoldersChange {
    /// Shares the folder `dir` with the agent, or changes how. Asks first
    /// if it is a link, or holds keys or logins.
    Add {
        dir: PathBuf,
        /// For the agent to read, but not change.
        #[arg(long)]
        read_only: bool,
        /// Shares without asking.
        #[arg(long)]
        yes: bool,
    },
    /// Stops sharing the folder shared as `dir`.
    Remove { dir: PathBuf },
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    lexebot::install_crypto();
    // Read before any thread starts, which `start::forget_env` needs.
    let start = match args.command {
        Command::Run {
            max_unauthentic,
            max_replica_bytes,
            ..
        } => {
            let start = Start::from_env(args.state_dir.clone(), VAULT_KIND);
            let mut start = match start {
                Ok(start) => start,
                // Exits cleanly, so that the service doesn't start it again
                // only to ask the user again, or fail again, or find the
                // other daemon still running.
                Err(e)
                    if e.is::<Refused>()
                        || e.is::<Changed>()
                        || e.is::<NoHome>()
                        || e.is::<AnotherRuns>()
                        || e.is::<LongSocket>() =>
                {
                    eprintln!("lexebot stops until it is started again: {e:#}");
                    return Ok(());
                }
                Err(e) => return Err(e),
            };
            start.limits = Limits {
                max_unauthentic,
                max_replica_bytes,
            };
            // SAFETY: No other thread runs yet.
            unsafe { start::forget_env() };
            Some(start)
        }
        _ => None,
    };
    // `start::forget_env` took it from the environment, and the release
    // restarted into needs it again.
    let notify_socket = start.as_ref().and_then(|s| s.notify_socket.clone());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("Failed to build the Tokio runtime")?;
    let exit = rt.block_on(run(args, start));
    // Ends every task, killing the children they hold, as the model proxy,
    // which an exec would leave running.
    end_runtime(rt);
    match exit? {
        Exit::Stopped => Ok(()),
        Exit::Restart { link } => Err(restart(&link, notify_socket)),
    }
}

/// Runs `args`'s command; `lexebot run` from `start`.
async fn run(args: Args, start: Option<Start>) -> anyhow::Result<Exit> {
    let state_dir = || match &args.state_dir {
        Some(dir) => Ok(dir.clone()),
        None => start::default_state_dir(),
    };
    let socket = || state_dir().map(|dir| dir.join(MachineFiles::SOCKET));
    let ran = match args.command {
        Command::Run { no_sandbox, .. } => {
            logging::init("info");
            let mut start = start.context("Read before the runtime")?;
            start.find_update();
            let wiring = RealWiring {
                sandbox: !no_sandbox,
                ..RealWiring::default()
            };
            return Running::run(start, &wiring, stop_signal()).await;
        }
        Command::Computer { listen } => {
            logging::init_tool_server("info");
            agent::serve_computer(listen).await
        }
        Command::Login {
            backend,
            web,
            password,
            no_service,
            provider,
            name,
        } => {
            let backend = match backend {
                Some(backend) => backend,
                None => cli::installed_backend()?.to_owned(),
            };
            let web = web.unwrap_or_else(|| backend.clone());
            let login = Login {
                backend_url: backend,
                provider_url: provider,
                name: name.unwrap_or_else(Login::host_name),
            };
            let state_dir = state_dir()?;
            let service = (!no_service).then_some(args.service);
            let logged_in = match password {
                true => cli::login(&state_dir, &login, VAULT_KIND).await,
                false =>
                    cli::attach(&state_dir, &login, &web, VAULT_KIND, service)
                        .await,
            };
            logged_in.map_err(cli::reworded)
        }
        Command::Logout => cli::logout(&state_dir()?, args.service, VAULT_KIND)
            .await
            .map_err(cli::reworded),
        Command::Install => cli::install(&state_dir()?, args.service),
        Command::Uninstall => cli::uninstall(&state_dir()?, args.service),
        Command::Update => cli::update(&state_dir()?, args.service).await,
        Command::Status =>
            cli::status(&state_dir()?, args.service, VAULT_KIND).await,
        Command::Pair => cli::pair(&socket()?).await,
        Command::Folders { change: None } => cli::folders(&socket()?).await,
        Command::Folders {
            change:
                Some(FoldersChange::Add {
                    dir,
                    read_only,
                    yes,
                }),
        } => {
            let access = match read_only {
                true => Access::Read,
                false => Access::Change,
            };
            cli::share(&socket()?, &dir, access, yes).await
        }
        Command::Folders {
            change: Some(FoldersChange::Remove { dir }),
        } => cli::unshare(&socket()?, &dir).await,
        Command::Chats => cli::chats(&socket()?).await,
        Command::Chat { chat } => cli::chat(&socket()?, chat).await,
        Command::Send { chat, text } =>
            cli::send(&socket()?, chat, text.join(" ")).await,
        Command::Logs => cli::logs(&socket()?).await,
    };
    ran.map(|()| Exit::Stopped)
}

/// Replaces this process with the release at `link`, with the same
/// arguments and environment, and `notify_socket` as `NOTIFY_SOCKET`. A
/// service manager sees the same process run on, and no unit changes.
/// Returns only if the exec fails, with why.
fn restart(link: &Path, notify_socket: Option<OsString>) -> anyhow::Error {
    // Tokio's handlers outlive its runtime, and would swallow a stop here.
    for signal in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: The default disposition runs no code of ours.
        unsafe { libc::signal(signal, libc::SIG_DFL) };
    }
    reap_children();
    let shown = link.display();
    tracing::info!("Restarting into {shown}");
    let mut command = process::Command::new(link);
    command.args(env::args_os().skip(1));
    if let Some(socket) = notify_socket {
        command.env("NOTIFY_SOCKET", socket);
    }
    let error = command.exec();
    anyhow::Error::new(error).context(format!("Failed to restart into {shown}"))
}

/// Ends `rt`'s tasks, waiting up to [`EXIT_WAIT`] for them to end.
fn end_runtime(rt: Runtime) {
    let start = Instant::now();
    rt.shutdown_timeout(EXIT_WAIT);
    if start.elapsed() >= EXIT_WAIT {
        tracing::warn!("The runtime's tasks didn't end in time");
    }
}

/// Reaps the children that the runtime's end killed, as the model proxy,
/// waiting up to [`REAP_WAIT`] for them to end, so that none outlives the
/// exec as a zombie of the release restarted into.
fn reap_children() {
    let deadline = Instant::now() + REAP_WAIT;
    loop {
        // SAFETY: `waitpid` takes a null status pointer.
        match unsafe { libc::waitpid(-1, ptr::null_mut(), libc::WNOHANG) } {
            reaped if reaped > 0 => (),
            // Some still run.
            0 if Instant::now() < deadline =>
                thread::sleep(Duration::from_millis(10)),
            0 => {
                tracing::warn!("A child of lexebot outlives the restart");
                return;
            }
            // None is left.
            _ => return,
        }
    }
}

/// Waits for SIGTERM, as hostd and service managers stop a daemon, or
/// Ctrl+C.
async fn stop_signal() -> anyhow::Result<()> {
    let mut sigterm = signal::unix::signal(SignalKind::terminate())
        .context("Failed to handle SIGTERM")?;
    tokio::select! {
        _ = sigterm.recv() => (),
        result = signal::ctrl_c() => result?,
    }
    Ok(())
}

#[cfg(test)]
mod test {
    use std::sync::mpsc;

    use super::*;

    /// A task stuck in a call that never returns holds the exit for
    /// [`EXIT_WAIT`] at most.
    #[test]
    fn a_stuck_task_doesnt_hold_the_exit() {
        let rt = tokio::runtime::Builder::new_multi_thread().build().unwrap();
        let (unstick, stuck) = mpsc::channel::<()>();
        let (started, has_started) = mpsc::channel();
        rt.spawn_blocking(move || {
            started.send(()).unwrap();
            let _ = stuck.recv();
        });
        has_started.recv().unwrap();

        let (ended, has_ended) = mpsc::channel();
        thread::spawn(move || {
            end_runtime(rt);
            let _ = ended.send(());
        });
        let in_time =
            has_ended.recv_timeout(EXIT_WAIT + Duration::from_secs(10));
        let _ = unstick.send(());
        assert!(in_time.is_ok(), "The exit waited for the stuck task");
    }
}
