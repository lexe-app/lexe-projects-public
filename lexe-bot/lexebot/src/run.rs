//! `lexebot run`: starting a home, and stopping it cleanly.

use std::{
    collections::{BTreeMap, BTreeSet},
    convert::Infallible,
    ffi::{OsStr, OsString},
    future::Future,
    io,
    panic::AssertUnwindSafe,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use futures_util::{FutureExt, future};
use lexe_bot_agent::{
    computer::{Computer, Disk},
    tools::{Tool, shell::ShellTool},
};
use lexe_bot_core::{
    api::{
        BotErrorKind, HomeConfig, HomeStartResponse, SlowRequest, UsageReport,
    },
    enclave::PrivacyLevel,
    ids::{HomeId, WriterId},
    keys::MachineKeys,
    mark::MarkKey,
    session::{ComputerState, DiskUse},
    vault::VaultKey,
};
use lexe_crypto::ed25519;
use lexe_hex::hex;
use secrecy::ExposeSecret;
use tokio::{net::UnixDatagram, sync::watch, task::JoinHandle};

use crate::{
    about,
    agent::{Site, Wiring},
    agent_memory,
    backend::{
        self, Backend, BackendError, Backoff, Gone, StartFunding, Unreachable,
    },
    browser::{self, Browser},
    cards,
    checker::Checkers,
    connections::{self, ConnectionSource, Connections},
    connectors::{self, Connectors, catalog::Listed},
    files::{InFlight, Uploads, trash, watch::Watches},
    home::Home,
    hub::{Hub, HubKind},
    in_use::InUse,
    incognito::{self, Incognito},
    lanes,
    local::{self, LocalReply},
    log::{Gate, HomeLog, Reader, Replica},
    login::{self, Locked},
    mark::Marks,
    outside::Outside,
    pairing::Pairing,
    pictures::{self, Keeper},
    proxy::{Proxied, Proxy},
    relay,
    relocks::RelockFiles,
    schedule,
    secrets::Secrets,
    share, skills,
    start::{self, Credentials, MachineFiles, Place, RunLock, Search, Start},
    tap::{OutsideWay, Route, SendSlow, SlowReports, Tap},
    timings::{StartClock, Step},
    update::{Found, Update},
    uploads,
    user_secrets::{self, SecretSource},
    vault::{Kept, Vault},
    web::{
        self, Fetcher,
        host::HostFetcher,
        search::{Server, WebSearch},
    },
};

/// A running home and its tasks, which end when it is dropped.
pub struct Running {
    pub home: Arc<Home>,
    /// Notes a panic in any of the tasks below.
    tasks: Tasks,
    /// The tasks a clean stop waits for: the lanes, the schedule and the
    /// usage report.
    finishing: Vec<Task>,
    /// The tasks that serve them until then: the live log, the sessions.
    serving: Vec<Task>,
    /// How the backend answered a machine that keeps `A` offering its home
    /// key at the start.
    offered: Option<Offered>,
    /// A machine home's, held until it has stopped.
    _lock: Option<RunLock>,
}

/// `lexebot` switched to a newer release, as the backend refused this one as
/// too old, and restarts into it.
#[derive(Debug, thiserror::Error)]
#[error("Switched to lexebot {0}, as this one is too old")]
pub struct Switched(String);

/// A task of the home panicked, or a panic poisoned the state the whole home
/// shares, so it stopped, for its service manager to start a fresh process.
#[derive(Debug, thiserror::Error)]
#[error("A task of the home panicked, so it stopped")]
pub struct Panicked;

/// The log retired the cloud home, which runs no more.
#[derive(Debug, thiserror::Error)]
#[error(
    "Home {0} is retired, so it doesn't start; `lexebot logout` removes it"
)]
pub struct Retired(HomeId);

/// A device removed the machine from the account, so its home runs no more.
/// The device first retires the home in the log, then has the backend forget
/// it and its key, and the home says this at whichever it finds first.
#[derive(Debug, thiserror::Error)]
#[error(
    "This computer was removed from the account. Run `lexebot logout`, then \
     `lexebot login` to add it again."
)]
pub struct Removed;

/// The backend no longer takes the agent key for a machine home that keeps
/// `A`, and doesn't know its home key yet, which a device of the account
/// registers once its user opens lexe.bot.
#[derive(Debug, thiserror::Error)]
#[error(
    "Open lexe.bot on your phone or in a browser once, signed in, to finish \
     this computer's update"
)]
pub struct Unregistered;

/// How `lexebot run` ends.
#[derive(Debug, Eq, PartialEq)]
pub enum Exit {
    /// The home stopped, for good or until started again.
    Stopped,
    /// `lexebot` restarts into the release at the installer's `link`, to
    /// which it switched, as a client asked or the backend refused it.
    Restart { link: PathBuf },
}

/// Why a running home stopped.
enum Ended {
    /// As asked, as the log retired it, or as the backend no longer knows
    /// the machine's home key.
    Stopped,
    /// The backend said its account was deleted or reset.
    Gone(Gone),
    /// The backend said this lexebot is too old.
    Outdated,
    /// The account's log is of another epoch: a later release reset it.
    Reset,
    /// A client asked the halted home to start over.
    StartOver,
    /// A client had `lexebot` switch to a staged release.
    Update,
    /// One of its tasks panicked.
    Panicked,
    /// The backend refused the agent key of a machine that keeps `A` for its
    /// home, as once the oldest `lexebot` it takes signs in with home keys.
    AgentRefused,
    /// The backend took the home key of a machine that keeps `A`, as once a
    /// device registered it.
    HomeKeyTaken,
}

/// How the backend answered a machine that keeps `A` offering its home key.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Offered {
    /// It took the key, and the vault keeps the keys `A` derives in place of
    /// `A`, which the next starts sign in with.
    Upgraded,
    /// It doesn't know the key yet, as before a device registers it, or took
    /// it while the vault failed to keep the keys. Asked again every
    /// [`Running::KEY_CHECK`].
    NotYet,
    /// No answer came, as while the backend can't be reached. Asked again
    /// after each [`Backoff`] wait.
    Unanswered,
}

impl Exit {
    /// The restart into the release that `update` switched to.
    fn restart(update: Option<&Update>) -> Self {
        let update = update.expect("Only an update switches");
        let link = update.layout.link.clone();
        Self::Restart { link }
    }
}

/// A task that ends when dropped.
struct Task(JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Spawns the tasks that serve a home for as long as it runs, and notes a
/// panic in any, which the panic hook has logged. What a panic leaves
/// behind, such as a poisoned lock or half a write, isn't to be served on,
/// so the home then stops, and `run` ends with [`Panicked`]. So does a
/// panic caught elsewhere that poisoned the state the whole home shares
/// ([`Home::end_if_poisoned`]).
struct Tasks(Arc<watch::Sender<bool>>);

impl Tasks {
    fn new() -> Self {
        Self(Arc::new(watch::channel(false).0))
    }

    fn spawn(&self, task: impl Future<Output = ()> + Send + 'static) -> Task {
        let panicked = self.0.clone();
        Task(tokio::spawn(async move {
            if AssertUnwindSafe(task).catch_unwind().await.is_err() {
                panicked.send_replace(true);
            }
        }))
    }

    /// Resolves once a task has panicked.
    async fn panicked(&self) {
        let mut panicked = self.0.subscribe();
        let _ = panicked.wait_for(|panicked| *panicked).await;
    }
}

#[derive(Default)]
pub(crate) struct ReleaseGates {
    pub accept_choices: bool,
    pub enforce_tee_only: bool,
    pub incognito: bool,
    pub tools_by_grant: bool,
}

impl Running {
    /// How long a stopping home's turns have to end before they are cut
    /// off, short of the 5 seconds hostd waits before it kills.
    const STOP_GRACE: Duration = Duration::from_secs(4);
    /// How long a stopping home's reports, of its start and of a slow
    /// request the stop cut off, have to go, together.
    pub(crate) const REPORT_GRACE: Duration = Duration::from_secs(2);
    /// How long the stop after a panic has, in all, before `run` ends
    /// without it.
    const PANICKED_STOP: Duration = Duration::from_secs(10);
    /// How long a stopping home waits for its aborted tasks to end. One
    /// stuck in a call that doesn't yield, as a write to a hung disk, never
    /// ends.
    const ABORT_WAIT: Duration = Duration::from_secs(5);
    const USAGE_INTERVAL: Duration = Duration::from_secs(60);
    /// How often it checks whether a busy report is due, besides as the
    /// home comes into use, so that each minute's report, or one that
    /// failed, goes out within this. An hour in tests, which make their own
    /// checks.
    const BUSY_CHECK: Duration = if cfg!(test) {
        Duration::from_secs(60 * 60)
    } else {
        Duration::from_secs(10)
    };
    const COMPUTER_POLL: Duration = Duration::from_secs(1);
    /// How often, at most, a cloud home measures its computer's disk.
    pub(crate) const DISK_EVERY: Duration = if cfg!(test) {
        Duration::from_millis(200)
    } else {
        Duration::from_secs(60)
    };
    /// How long a model request waits for its answer to begin before a
    /// cloud home reports it as slow.
    pub(crate) const SLOW_MS: u32 = if cfg!(test) {
        1000
    } else {
        SlowRequest::SLOW_MS
    };
    /// How long, at most, a home whose account has no credit left first
    /// waits to try its start again.
    const CREDIT_RETRY: Duration = if cfg!(test) {
        Duration::from_millis(10)
    } else {
        Duration::from_secs(5)
    };
    /// The longest it waits, so that it starts within a minute of its user
    /// paying.
    const CREDIT_RETRY_MAX: Duration = if cfg!(test) {
        Duration::from_millis(40)
    } else {
        Duration::from_secs(60)
    };
    /// How long a home runs before its service manager, which waits ever
    /// longer to restart a home that keeps failing, may restart it as soon
    /// as at first.
    const RESET_RESTARTS: Duration = Duration::from_secs(5 * 60);
    /// How long a machine home serves before it first checks for a newer
    /// release of `lexebot`.
    pub(crate) const RELEASE_CHECK_FIRST: Duration = if cfg!(test) {
        Duration::from_millis(50)
    } else {
        Duration::from_secs(60)
    };
    /// How often it checks again.
    pub(crate) const RELEASE_CHECK_EVERY: Duration = if cfg!(test) {
        Duration::from_millis(200)
    } else {
        Duration::from_secs(24 * 60 * 60)
    };
    /// How soon it checks again after a check fails.
    const RELEASE_CHECK_RETRY: Duration = if cfg!(test) {
        Duration::from_millis(100)
    } else {
        Duration::from_secs(60 * 60)
    };
    /// How long a machine home that waits for the backend to know its home
    /// key first waits to offer it again ([`Unregistered`]).
    const KEY_RETRY: Duration = if cfg!(test) {
        Duration::from_millis(10)
    } else {
        Duration::from_secs(10)
    };
    /// The longest it waits.
    const KEY_RETRY_MAX: Duration = if cfg!(test) {
        Duration::from_millis(40)
    } else {
        Duration::from_secs(2 * 60)
    };
    /// How often a machine home that keeps `A` offers its home key while it
    /// runs on the agent key, counted from its start.
    pub(crate) const KEY_CHECK: Duration = if cfg!(test) {
        Duration::from_secs(2)
    } else {
        Duration::from_secs(60 * 60)
    };
    /// How long a home that the backend says is too old waits to ask again.
    const UPDATE_RETRY: Duration = if cfg!(test) {
        Duration::from_millis(100)
    } else {
        Duration::from_secs(60 * 60)
    };

    /// Runs the home until `stop` resolves, as on a signal, the log retires
    /// it, the backend says its machine was removed, or its account was
    /// deleted or reset, then stops cleanly. A home whose account was reset
    /// then revokes the tokens it holds. A machine home whose account was
    /// deleted or reset then forgets its secrets and what it made. A stop
    /// while it starts, as while it waits for credit, ends the start. A
    /// machine that keeps `A` offers its home key every hour, and starts again
    /// on it once the backend takes it. One whose agent key the backend
    /// refuses starts again too, and waits for the backend to know its home
    /// key if it doesn't yet. A home the backend says is too old stops, and
    /// starts again, which waits until the backend takes it; one whose log a
    /// later release reset waits for an update. A halted home that a client
    /// asks to start over stops, forgets what it read, and starts again. A
    /// home that a client has switch to a staged release stops, for `lexebot`
    /// to restart into it, as does one that switches to a newer release while
    /// it waits for an update. A home one of whose tasks panicked, or whose
    /// shared state a panic poisoned, stops as well as it can and ends with
    /// [`Panicked`].
    pub async fn run(
        mut start: Start,
        wiring: &dyn Wiring,
        stop: impl Future<Output = anyhow::Result<()>>,
    ) -> anyhow::Result<Exit> {
        let (config, place) = (start.config.clone(), start.place.clone());
        let reset = helpers::reset_restarts(start.notify_socket.take());
        // Held across the starts.
        let _lock = start.lock.take();
        let stop = stop.map(|stopped| stopped.map(|()| Exit::Stopped));
        tokio::pin!(stop, reset);
        loop {
            let running = tokio::select! {
                running = Self::start(start.again(), wiring) => running,
                stopped = &mut stop => return stopped,
            };
            // Ends cleanly, so that the service doesn't start it again.
            let running = match running {
                Err(e) if e.is::<Retired>() || e.is::<Removed>() => {
                    tracing::warn!("{e}");
                    return Ok(Exit::Stopped);
                }
                Err(e) if e.is::<Unregistered>() => {
                    tracing::error!("{e}");
                    let registered =
                        helpers::until_registered(&start, e.to_string());
                    let gone = tokio::select! {
                        gone = registered => gone?,
                        stopped = &mut stop => return stopped,
                    };
                    if let Some(gone) = gone {
                        return helpers::forget_gone(&config, &place, gone);
                    }
                    tracing::info!(
                        "The backend knows this machine's home key now; \
                         starting again"
                    );
                    continue;
                }
                Err(e) if e.is::<Switched>() => {
                    tracing::warn!("{e}; restarting into it");
                    return Ok(Exit::restart(start.update.as_deref()));
                }
                Err(e) => match backend::says_gone(&e) {
                    Some(gone) =>
                        return helpers::forget_gone(&config, &place, gone),
                    None => return Err(e),
                },
                Ok(running) => running,
            };
            if running.offered == Some(Offered::Upgraded) {
                start.credentials = start.credentials.upgraded(&config.home);
            }
            let answered = running.offered != Some(Offered::Unanswered);
            let (keeps_agent_secret, keeps_keys) = match &start.credentials {
                Credentials::Machine(Kept::Agent { .. }) => (true, false),
                Credentials::Machine(Kept::Keys { .. }) => (false, true),
                Credentials::Cloud(_) => (false, false),
            };
            let ended = tokio::select! {
                stopped = &mut stop => {
                    stopped?;
                    Ended::Stopped
                }
                () = running.home.updates() => Ended::Update,
                () = running.retired() => {
                    match place {
                        Place::Machine { .. } => tracing::warn!("{Removed}"),
                        Place::Cloud { .. } =>
                            tracing::warn!("The home was retired; stopping"),
                    }
                    Ended::Stopped
                }
                () = running.home.backend.key_unknown(), if keeps_keys => {
                    tracing::warn!("{Removed}");
                    Ended::Stopped
                }
                gone = running.home.backend.gone() => Ended::Gone(gone),
                () = running.home.backend.outdated() => Ended::Outdated,
                () = running.home.backend.reset() => Ended::Reset,
                () = running.home.starts_over() => Ended::StartOver,
                () = running.tasks.panicked() => Ended::Panicked,
                () = running.home.backend.scope_refused(),
                    if keeps_agent_secret => Ended::AgentRefused,
                () = helpers::home_key_taken(&start, answered),
                    if keeps_agent_secret => Ended::HomeKeyTaken,
                never = &mut reset => match never {},
            };
            let home = running.home.clone();
            if matches!(ended, Ended::Panicked) {
                helpers::stop_panicked(running).await;
            } else {
                running.stop().await;
            }
            match ended {
                Ended::Panicked => return Err(Panicked.into()),
                Ended::Stopped => return Ok(Exit::Stopped),
                Ended::Gone(gone) => {
                    // The backend deletes the reset account's vaults, so
                    // what this home holds is the last of its tokens.
                    if let Gone::Reset { .. } = gone {
                        let connectors = home.connectors.revoke_held();
                        tokio::join!(
                            home.connections.revoke_held(),
                            connectors
                        );
                    }
                    return helpers::forget_gone(&config, &place, gone);
                }
                Ended::Update =>
                    return Ok(Exit::restart(home.update.as_deref())),
                Ended::Outdated => tracing::info!(
                    "The backend says this lexebot is too old; starting again"
                ),
                Ended::AgentRefused => tracing::info!(
                    "The backend refused the agent key for this home; starting \
                     again"
                ),
                Ended::HomeKeyTaken => tracing::info!(
                    "The backend takes this machine's home key now; starting \
                     again on it"
                ),
                Ended::Reset => {
                    let why = BackendError::OtherEpoch.to_string();
                    tracing::error!("{why}; waiting to be updated");
                    let update = start.update.as_deref();
                    let waiting = helpers::wait_updated(&place, why, update);
                    return tokio::select! {
                        switched = waiting => {
                            let switched = switched?;
                            tracing::warn!("{switched}; restarting into it");
                            Ok(Exit::restart(update))
                        }
                        stopped = &mut stop => stopped,
                    };
                }
                Ended::StartOver => {
                    let forgot = tokio::select! {
                        forgot = helpers::forget_read(&home) => forgot,
                        stopped = &mut stop => return stopped,
                    };
                    match forgot {
                        Ok(()) => tracing::info!(
                            "Forgot what the home read; starting again"
                        ),
                        Err(e) => tracing::error!(
                            "Failed to forget what the home read, so it \
                             starts again as it was: {e:#}"
                        ),
                    }
                }
            }
        }
    }

    /// Signs in, reads the log, and starts answering it once the backend
    /// starts the home, which it waits for while the account has no credit
    /// left. It waits out each call's failures that may pass.
    pub async fn start(
        start: Start,
        wiring: &dyn Wiring,
    ) -> anyhow::Result<Self> {
        // TODO(ai): Remove once devices write selections.
        let accept_choices = start.outside_route;
        Self::start_with_choices(start, wiring, accept_choices).await
    }

    /// Starts a home with the specified release gate for model selection.
    pub(crate) async fn start_with_choices(
        start: Start,
        wiring: &dyn Wiring,
        accept_choices: bool,
    ) -> anyhow::Result<Self> {
        Self::start_with(start, wiring, accept_choices, None).await
    }

    pub(crate) async fn start_with(
        start: Start,
        wiring: &dyn Wiring,
        accept_choices: bool,
        share_store: Option<Arc<dyn share::ShareStore>>,
    ) -> anyhow::Result<Self> {
        // TODO(ai): Remove once devices show the privacy lock.
        let gates = ReleaseGates {
            accept_choices,
            enforce_tee_only: start.outside_route,
            // TODO(ai): Remove once clients offer incognito chats.
            #[cfg(not(feature = "test-utils"))]
            incognito: false,
            #[cfg(feature = "test-utils")]
            incognito: wiring.incognito(),
            // TODO(ai): Remove once a full round has run with declarations
            // by grant.
            tools_by_grant: true,
        };
        Self::start_with_gates(start, wiring, gates, share_store).await
    }

    pub(crate) async fn start_with_gates(
        start: Start,
        wiring: &dyn Wiring,
        gates: ReleaseGates,
        share_store: Option<Arc<dyn share::ShareStore>>,
    ) -> anyhow::Result<Self> {
        let began = Instant::now();
        let Start {
            credentials,
            config,
            provider_url,
            tinfoil_proxy,
            search,
            place,
            limits,
            lock,
            // For `run`, which tells the service manager how the home runs.
            notify_socket: _,
            // For `gates`.
            outside_route: _,
            update,
        } = start;
        // Only a machine's `lexebot` is its user's to update.
        let update = update.filter(|_| matches!(place, Place::Machine { .. }));
        let id = config.home;
        let clock = StartClock::new(id, began);
        // Started first, so that it checks the enclave while the home signs
        // in, and killed should the start fail.
        let proxy_program = tinfoil_proxy
            .as_ref()
            .and_then(|proxy| proxy.program.clone().ok());
        let tasks = Tasks::new();
        let (proxy, proxy_task) = tinfoil_proxy
            .map(|proxy| helpers::run_proxy(&tasks, proxy, gates.incognito))
            .unzip();
        // Its searches' proxy too, if any, which no turn waits for. Either
        // may say what an incognito chat asked.
        let (search, search_task) = match search {
            Some(Search::Host(url)) => (Some(Server::host(url)), None),
            Some(Search::Proxy(proxy)) => {
                let (proxied, task) =
                    helpers::run_proxy(&tasks, proxy, gates.incognito);
                (Some(Server::Proxy(proxied)), Some(task))
            }
            None => (None, None),
        };
        let checkers = Checkers::new(
            &place,
            &provider_url,
            proxy.as_ref(),
            search.as_ref(),
        );
        let route = match (checkers.level(), &place) {
            (PrivacyLevel::Tee, _) => Route::Checked,
            (PrivacyLevel::Unchecked, Place::Machine { .. }) =>
                Route::DirectMachine,
            _ => Route::UncheckedCloud,
        };
        let home_key = credentials.home_key(&id);
        let MachineKeys {
            log_key,
            session_psk,
            cache_secret,
        } = credentials.keys(&id);
        // A cloud home signs in with the agent key, a machine with its home
        // key. A machine that keeps `A` offers its home key first: once the
        // backend takes it, its vault keeps the keys `A` derives in its place.
        // Until then it signs in with the agent key.
        let url = &config.backend_url;
        let home_key_backend = || {
            let seed = home_key.expose_secret();
            Backend::new(url, ed25519::KeyPair::from_seed(seed))
        };
        let (backend, offered, on_agent_key) = match &credentials {
            Credentials::Cloud(secret) => (
                Backend::new(url, secret.derive_agent_key_pair()),
                None,
                false,
            ),
            Credentials::Machine(Kept::Keys { .. }) =>
                (home_key_backend(), None, false),
            Credentials::Machine(kept @ Kept::Agent { secret, .. }) => {
                let backend = home_key_backend();
                match backend.sign_in().await {
                    Ok(()) => {
                        let offered = if helpers::upgrade(&place, id, kept) {
                            Offered::Upgraded
                        } else {
                            Offered::NotYet
                        };
                        (backend, Some(offered), false)
                    }
                    Err(e) => {
                        let offered = if e.is_unknown_key() {
                            tracing::info!(
                                "The backend doesn't take this machine's home \
                                 key yet, so it signs in with the agent key"
                            );
                            Offered::NotYet
                        } else {
                            tracing::info!(
                                "Couldn't ask the backend whether it takes \
                                 this machine's home key, so it signs in with \
                                 the agent key, and asks again soon: {e}"
                            );
                            Offered::Unanswered
                        };
                        let agent_key = secret.derive_agent_key_pair();
                        (Backend::new(url, agent_key), Some(offered), true)
                    }
                }
            }
        };
        // Once a machine keeps the keys `A` derives, it holds `A` no more.
        let credentials = match offered {
            Some(Offered::Upgraded) => credentials.upgraded(&id),
            _ => credentials,
        };
        let backend = Arc::new(backend);
        // A machine home key the backend doesn't know was removed with its
        // machine from the account.
        let removable = matches!(place, Place::Machine { .. }) && !on_agent_key;

        let (reader, pairing) = match &place {
            Place::Machine { state_dir, .. } => {
                start::create_state_dir(state_dir)?;
                let path = state_dir.join(MachineFiles::REPLICA);
                let replica =
                    Replica::open(&path, &log_key, &config.account_pk)
                        .context("Failed to open the replica")?;
                let pairing =
                    Pairing::open(&state_dir.join(MachineFiles::PAIRED))
                        .context("Failed to read the paired devices")?;
                let pairing = Arc::new(Mutex::new(pairing));
                (Reader::Machine(replica, pairing.clone()), Some(pairing))
            }
            Place::Cloud { computer: Some(_) } =>
                (Reader::Cloud(Gate::Disk), None),
            // Without a computer, the home keeps no mark of its own, so its
            // devices' marks let it write.
            Place::Cloud { computer: None } =>
                (Reader::Cloud(Gate::Devices), None),
        };
        // A machine home's socket, bound before it signs in, so that it says
        // why while the home waits to start.
        let socket = match &place {
            Place::Machine { state_dir, .. } => {
                let path = state_dir.join(MachineFiles::SOCKET);
                let socket = local::Socket::bind(&path)
                    .context("Failed to open the local socket")?;
                Some(socket)
            }
            Place::Cloud { .. } => None,
        };
        let waiting = |reply| {
            let socket = &socket;
            async move {
                match socket {
                    Some(socket) => local::serve_waiting(socket, reply).await,
                    None => future::pending().await,
                }
            }
        };
        // While a call fails in a way that may pass, the socket says what
        // can't be done for now, and why.
        let failing = |cant: &'static str| {
            move |why: &str| {
                let message = format!("{cant} for now: {why}");
                waiting(LocalReply::Error { message })
            }
        };
        let too_old = match &update {
            Some(_) => Place::MACHINE_UPDATES,
            None => place.too_old(),
        };
        let outdated = |why| {
            let waiting = waiting(LocalReply::UpdateRequired { why });
            helpers::until_switched(update.as_deref(), waiting)
        };
        let sign_in = || {
            let cant = failing("the backend can't sign the home in");
            let call = || backend.sign_in();
            helpers::until_passed(&backend, "the sign-in", call, cant)
        };
        let signed_in = helpers::until_current(
            || {
                let refused = waiting(LocalReply::KeyRefused);
                helpers::sign_in(&backend, &sign_in, refused, removable)
            },
            too_old,
            outdated,
        );
        match signed_in.await? {
            Err(e) if removable && e.is_unknown_key() =>
                return Err(Removed.into()),
            signed_in => signed_in
                .map_err(|e| helpers::failed_start(&backend, e))
                .context("Failed to sign in")?,
        }
        // A turn's first request may go before the log is checked, so a
        // cloud home reads its vault beside the log's open, for the scrub to
        // know the vault's tokens by then.
        let reading = matches!(place, Place::Cloud { .. }).then(|| {
            let backend = backend.clone();
            tokio::spawn(async move { backend.vault(id).await })
        });

        let pk = *home_key.public_key();
        let log = HomeLog::new(
            WriterId::from(id),
            home_key,
            log_key,
            config.account_pk,
            backend.clone(),
            reader,
            limits,
        );
        // Only a cloud home has a route that a relock closes.
        let takes_relocks =
            gates.enforce_tee_only && matches!(place, Place::Cloud { .. });
        let account_lock = takes_relocks.then(|| log.take_relocks()).flatten();
        let caught_up = async {
            // A read that fails for now reads on from the last record read.
            let cant = failing("the log can't be read");
            let caught_up = helpers::until_passed(
                &backend,
                "the log",
                || log.catch_up(),
                cant,
            );
            match caught_up.await {
                // Only a later release can read the reset log.
                Err(error @ BackendError::OtherEpoch) =>
                    return Err(outdated(error.to_string()).await.into()),
                result => result
                    .map_err(|e| helpers::failed_start(&backend, e))
                    .context("Failed to read the log")?,
            }
            clock.reached(Step::CaughtUp);
            Ok(())
        };
        let discovery = async {
            if !gates.accept_choices {
                return Ok(false);
            }
            let cant = failing("the conditional log route can't be checked");
            helpers::until_passed(
                &backend,
                "the conditional log route",
                || backend.supports_append_if(),
                cant,
            )
            .await
            .map_err(|e| helpers::failed_start(&backend, e))
            .context("Failed to check for conditional append")
        };
        let ((), conditional) = tokio::try_join!(caught_up, discovery)?;
        // The model drops what a home signs with a key its home record
        // doesn't name.
        match log
            .read(|model| model.home(&id).map(|home| (home.pk, home.retired)))
        {
            Some((_, true)) => match place {
                Place::Machine { .. } => return Err(Removed.into()),
                Place::Cloud { .. } => return Err(Retired(id).into()),
            },
            Some((named, false)) if named == pk => (),
            Some(_) => bail!("The log names another key for home {id}"),
            None => bail!("The log has no home {id}"),
        }
        // The backend charges nothing for `home/start` and changes nothing a
        // first call didn't, so a repeat after a lost answer is safe.
        let call = || backend.home_start(id);
        let what = "the home's start";
        let start_funded = || {
            let cant = failing("the backend can't start the home");
            let first = helpers::until_passed(&backend, what, call, cant);
            // The wait for credit serves the socket, so a retry within it
            // that fails for now waits without serving the socket.
            let retry = || {
                let quiet = |_: &str| future::pending();
                helpers::until_passed(&backend, what, call, quiet)
            };
            let backoff =
                Backoff::between(Self::CREDIT_RETRY, Self::CREDIT_RETRY_MAX);
            let no_credit = waiting(LocalReply::NoCredit);
            helpers::start_funded(first, retry, backoff, no_credit)
        };
        let started =
            match helpers::until_current(start_funded, too_old, outdated)
                .await?
            {
                Err(e)
                    if on_agent_key
                        && e.kind()
                            == Some(BotErrorKind::InsufficientScope) =>
                    return Err(Unregistered.into()),
                started => started
                    .map_err(|e| helpers::failed_start(&backend, e))
                    .context("Failed to start with the backend")?,
            };
        clock.reached(Step::Started);
        let seq = log.read(|model| model.seq());
        tracing::info!("Home {id} read the log to {seq}");

        // What the home holds in confidence, which nothing it sends out
        // carries.
        let paired = pairing.iter().flat_map(|pairing| {
            let keys = pairing.lock().unwrap().keys().to_vec();
            keys.into_iter().map(|key| key.to_string())
        });
        let held = credentials.held(&id);
        let google_secret = started
            .connect
            .google
            .as_ref()
            .map(|client| client.client_secret.clone());
        let secrets = held
            .iter()
            .map(|secret| hex::encode(secret))
            .chain([started.provider.key.clone()])
            .chain(google_secret)
            .chain(paired);
        let secrets = Arc::new(Secrets::new(secrets.collect::<Vec<_>>()));

        // A machine home would keep its vault on its own disk, not built yet.
        let vault = credentials
            .cloud_secret()
            .map(|secret| VaultKey::derive(secret, &id))
            .ok_or_else(|| {
                "Only Cloud connects mail and calendar for now".to_owned()
            });
        let listed = Listed::all_offered(&config.backend_url);
        let connections = Arc::new(Connections::new(
            id,
            vault,
            log.clone(),
            backend.clone(),
            secrets.clone(),
            wiring.providers(&config, &started.connect),
            listed.iter().map(|listed| listed.shown()).collect(),
        ));
        let connectors = Arc::new(Connectors::new(
            id,
            log.clone(),
            connections.clone(),
            secrets.clone(),
            &config.backend_url,
            listed,
        ));

        let connect = match &proxy {
            Some(proxied) => proxied.connect(),
            None => wiring.connect(&provider_url),
        };
        let funding = StartFunding {
            backend: backend.clone(),
            home: id,
        };
        // A cloud home's log is read by nobody, so it reports a slow
        // request as it does its start's timings.
        let slow = matches!(place, Place::Cloud { .. }).then(|| {
            let send = helpers::send_slow(backend.clone());
            SlowReports::new(id, Self::SLOW_MS, send)
        });
        let outside = account_lock.map(|lock| {
            Arc::new(Outside::new(
                lock,
                backend.clone(),
                wiring.connect_outside(),
                id,
                secrets.clone(),
            ))
        });
        let source = connections.clone() as Arc<dyn ConnectionSource>;
        let connection_tools = connections::tools::registered(source.clone());
        let declarations = gates.tools_by_grant.then(|| {
            connections::tools::declarations::Declarations::new(
                source,
                &connection_tools,
                place.has_computer(),
            )
        });
        let tap = Tap::new(
            connect,
            cache_secret,
            &started.provider,
            route,
            secrets.clone(),
            Arc::new(funding),
            slow,
        );
        let privacy = gates.enforce_tee_only.then(|| log.clone());
        let outside_way = takes_relocks.then(|| match &outside {
            Some(outside) => OutsideWay::Open(outside.clone()),
            None => OutsideWay::NoComputer,
        });
        let tap = Arc::new(
            tap.with_privacy(privacy)
                .with_outside(outside_way, &started.provider)
                .with_connection_declarations(declarations),
        );
        let search = search.map(|server| {
            let tap = tap.clone();
            Arc::new(WebSearch::new(server, Arc::new(move || tap.key())))
        });
        // Only a cloud home's computer has a browser for the agent, and only
        // a cloud home keeps the user's secrets.
        let cloud = matches!(place, Place::Cloud { .. });
        let browser = matches!(place, Place::Cloud { computer: Some(_) })
            .then(Browser::from_env);
        let kept = connections.clone() as Arc<dyn SecretSource>;
        let browsing = browser
            .as_ref()
            .map(|browser| browser.tools(kept.clone(), wiring.sites()));
        // A cloud home's `shell` sets the secrets that a call names.
        let (user_secrets, shell) = match cloud {
            true => {
                let [request, shell] =
                    user_secrets::tools(kept, wiring.sites());
                (Some(request), shell)
            }
            false => (None, Arc::new(ShellTool) as Arc<dyn Tool>),
        };
        // A home without a computer fetches pages and pictures from the
        // host.
        let fetcher = match place.has_computer() {
            true => Fetcher::Computer,
            false => Fetcher::Host(HostFetcher::new(wiring.sites())),
        };
        let keeper = Keeper::new(log.clone(), backend.clone(), fetcher.clone());
        // Only a cloud home keeps connectors, as it keeps connections.
        let connecting = match cloud {
            true => connectors::tools::tools(connectors.clone()),
            false => Vec::new(),
        };
        let kit_places = place.has_computer().then_some(match cloud {
            true => skills::Places::CLOUD,
            false => skills::Places::MACHINE,
        });
        let tools = connection_tools
            .into_iter()
            .map(|registered| registered.tool)
            .chain(schedule::tools(
                log.clone(),
                id,
                !place.has_computer(),
                started.bots,
            ))
            .chain(agent_memory::tools(log.clone(), id, tap.clone()))
            .chain(about::tools(log.clone(), id))
            .chain(web::tools(
                search.clone(),
                browser.is_some(),
                fetcher,
                Some(shell),
            ))
            .chain([pictures::tool(keeper.clone())])
            .chain(cards::tools(keeper.clone()))
            .chain(browsing.unwrap_or_default())
            .chain(user_secrets)
            .chain(connecting)
            // TODO(ai): Remove once the server serves shares.
            .chain(share::tool(None, None))
            .chain(skills::tools(kit_places));
        let site = match &place {
            Place::Machine { state_dir, .. } => {
                let walls = wiring.walls(state_dir, proxy_program.as_deref());
                Site::Machine(walls.await?)
            }
            Place::Cloud { computer } => Site::Cloud(*computer),
        };
        let (computer, watching) = wiring.computer(&site);
        let watching = watching.map(|watch| tasks.spawn(watch));
        let (sandbox_off, sandbox, folders) = match &site {
            Site::Machine(walls) => (
                walls.off().map(str::to_owned),
                Some(walls.state()),
                walls.folders.clone(),
            ),
            Site::Cloud(_) => (None, None, None),
        };
        // A cloud home keeps its mark on its computer, if it has one.
        let marks = credentials
            .cloud_secret()
            .filter(|_| place.has_computer())
            .map(|secret| {
                Marks::new(MarkKey::derive(secret, &id), computer.clone())
            });
        let relock_files = (takes_relocks && place.has_computer())
            .then(|| RelockFiles::new(computer.clone()));
        let shown = match place.has_computer() {
            true => helpers::computer_shown(&log, &*computer),
            false => ComputerState::Absent,
        };
        let writer = if conditional {
            tasks.spawn(log.clone().write_choices())
        } else {
            tasks.spawn(log.clone().write())
        };
        let share_store = share_store.filter(|_| place.has_computer());
        let hub = Arc::new(
            Hub::new(
                shown,
                checkers.enclaves(),
                sandbox,
                HubKind::of(&place),
                log.accepts_choices(),
            )
            .with_shares(share_store.is_some())
            .with_tee_enforcement(gates.enforce_tee_only)
            .with_outside_route(outside.is_some()),
        );
        let tool = share_store.clone().and_then(|store| {
            let delivery = share::LogDelivery {
                home: id,
                hub: hub.clone(),
                log: log.clone(),
                receiver: None,
            };
            share::tool(Some(store), Some(Arc::new(delivery)))
        });
        let tools = tools.chain(tool).collect();
        let harness = wiring.harness(tap.clone(), tools, &site, started.bots);
        let prompt = site.prompt(&*harness);
        let incognito = gates.incognito.then(|| {
            Incognito::new(
                id,
                log.clone(),
                secrets.clone(),
                tap.clone(),
                incognito::Tools {
                    computer: computer.clone(),
                    connections: connections.clone(),
                    connectors: cloud.then(|| connectors.clone()),
                    keeper,
                    search,
                    site,
                    sites: wiring.sites(),
                },
            )
        });
        let home = Arc::new(Home {
            psk: session_psk,
            config,
            place,
            bots: started.bots,
            backend,
            log,
            hub,
            harness,
            incognito,
            computer,
            share_store,
            browser,
            marks,
            relock_files,
            tap,
            proxy,
            prompt,
            pairing,
            secrets,
            connections,
            connectors,
            sandbox_off,
            folders,
            lanes: Mutex::new(BTreeMap::new()),
            made_chats: Mutex::new(BTreeMap::new()),
            waiting_prefills: Mutex::new(BTreeSet::new()),
            in_use: InUse::default(),
            clock,
            files: InFlight::default(),
            uploads: Uploads::default(),
            watches: Watches::default(),
            shutdown: watch::channel(false).0,
            panicked: tasks.0.clone(),
            starting_over: watch::channel(false).0,
            update,
            updating: watch::channel(false).0,
        });

        let mut serving = vec![
            tasks.spawn(home.log.clone().follow()),
            writer,
            tasks.spawn(home.log.clone().take_husks()),
        ];
        // A home without a computer has no mark, uploads or computer to
        // tend, and its devices' marks end its check.
        if home.place.has_computer() {
            serving.push(tasks.spawn(helpers::check_mark(home.clone(), began)));
            serving.push(tasks.spawn(uploads::remove_erased(home.clone())));
            serving.push(tasks.spawn(helpers::watch_computer(home.clone())));
        } else {
            serving.push(tasks.spawn(helpers::time_vouched(home.clone())));
        }
        if takes_relocks {
            serving.push(tasks.spawn(helpers::keep_lock(home.clone())));
        }
        // Only a cloud home has a browser, whose tabs a deleted chat leaves,
        // and which a press that pays keeps open.
        if home.browser.is_some() {
            serving.push(tasks.spawn(browser::forget_deleted(home.clone())));
            serving.push(tasks.spawn(browser::keep_for_cards(home.clone())));
        }
        if home.incognito.is_some() {
            let home = home.clone();
            serving.push(tasks.spawn(async move {
                if let Some(incognito) = &home.incognito {
                    incognito.remove_left().await;
                }
            }));
        }
        serving.extend(proxy_task);
        serving.extend(search_task);
        serving.push(tasks.spawn({
            let home = home.clone();
            async move { checkers.report(&home.hub).await }
        }));
        serving.extend(watching);
        serving.push(tasks.spawn(relay::run(home.clone())));
        serving.push(tasks.spawn(helpers::watch_log(home.clone())));
        serving.push(tasks.spawn(helpers::watch_halt(home.clone())));
        serving.push(tasks.spawn(helpers::watch_requests(home.clone())));
        serving.push(tasks.spawn(helpers::report_busy(home.clone())));
        serving.push(tasks.spawn(helpers::watch_connections(home.clone())));
        // A machine home's disk is its user's own, as is its log, which
        // says how its start went, and only a cloud home's computer has a
        // Trash.
        if matches!(home.place, Place::Cloud { computer: Some(_) }) {
            serving.push(tasks.spawn(helpers::measure_disk(home.clone())));
            serving.push(tasks.spawn(trash::sweep(home.clone())));
        }
        if let Some(update) = &home.update {
            let checking =
                helpers::check_releases(home.clone(), update.clone());
            serving.push(tasks.spawn(checking));
        }
        if let Some(reading) = reading {
            serving.push(tasks.spawn({
                let home = home.clone();
                async move {
                    let read = match reading.await {
                        Ok(read) => read.map_err(|e| e.to_string()),
                        Err(e) => Err(e.to_string()),
                    };
                    home.connections.learn_tokens(read);
                    let took = began.elapsed();
                    tracing::info!(
                        "The vault's read ended {took:?} into the start"
                    );
                }
            }));
        }
        // Squaring the vault needs the log caught up, as it was at open, and
        // checked.
        serving.push(tasks.spawn({
            let home = home.clone();
            async move {
                if home.log.checked().await.is_ok() {
                    home.connections.start().await;
                    home.connectors.start().await;
                }
            }
        }));
        if let Some(socket) = socket {
            serving.push(tasks.spawn(local::serve(home.clone(), socket)));
        }
        let mut finishing = vec![
            tasks.spawn(lanes::dispatch(home.clone())),
            tasks.spawn(schedule::run(home.clone())),
            tasks.spawn(helpers::report_usage(home.clone())),
        ];
        if matches!(home.place, Place::Cloud { .. }) {
            finishing.push(tasks.spawn(helpers::report_timings(home.clone())));
        }
        if let Some(outside) = outside {
            let tending = helpers::tend_outside(home.clone(), outside);
            finishing.push(tasks.spawn(tending));
        }
        Ok(Self {
            home,
            tasks,
            finishing,
            serving,
            offered,
            _lock: lock,
        })
    }

    /// Resolves once the log retires the home, as a device does when it
    /// logs the home out: the home must then stop.
    pub async fn retired(&self) {
        let home = &self.home;
        let id = home.id();
        let mut applied = home.log.subscribe();
        while !home
            .log
            .read(|model| model.home(&id).is_some_and(|home| home.retired))
        {
            if applied.changed().await.is_err() {
                future::pending::<()>().await;
            }
        }
    }

    /// Stops cleanly: stops the turns without answering them, so that the
    /// next start goes on with them, leaves the alarm, reports the usage, a
    /// cloud home's start if it hasn't yet and a slow request it cut off,
    /// writes a cloud home's mark, then ends every task.
    pub async fn stop(mut self) {
        tracing::info!("Stopping");
        let reports_due = tokio::time::Instant::now() + Self::REPORT_GRACE;
        self.home.shutdown.send_replace(true);
        self.home.log.close();
        let finishing = self.finishing.iter_mut().map(|task| &mut task.0);
        let finishing = future::join_all(finishing);
        if tokio::time::timeout(Self::STOP_GRACE, finishing)
            .await
            .is_err()
        {
            tracing::warn!(
                "Turns didn't stop in time; they go on at the next start"
            );
        }
        let reported = self.home.tap.reported();
        let in_time = tokio::time::timeout_at(reports_due, reported).await;
        if in_time.is_err() {
            tracing::debug!("The stop cut off a slow request's report");
        }
        self.home.write_mark(Marks::AT_STOP).await;

        // An aborted task is dropped later, on the runtime, so wait until
        // it is: the socket is removed by a drop.
        let ended = async {
            for task in &mut self.serving {
                task.0.abort();
                let _ = (&mut task.0).await;
            }
        };
        if tokio::time::timeout(Self::ABORT_WAIT, ended).await.is_err() {
            tracing::warn!("The home's aborted tasks didn't end in time");
        }
    }
}

mod helpers {
    use super::*;

    /// Runs `proxy` in a task of its own, until the task is dropped.
    pub(super) fn run_proxy(
        tasks: &Tasks,
        proxy: Proxy,
        quiet_while_serving: bool,
    ) -> (Proxied, Task) {
        let (proxied, running) = proxy.run(quiet_while_serving);
        (proxied, tasks.spawn(async move { match running.await {} }))
    }

    /// Stops `running` after one of its tasks panicked. What the panic left
    /// behind may fail the stop or hang it, so a stop that panics or takes
    /// over [`Running::PANICKED_STOP`] is given up on.
    pub(super) async fn stop_panicked(running: Running) {
        let stopping = AssertUnwindSafe(running.stop()).catch_unwind();
        match tokio::time::timeout(Running::PANICKED_STOP, stopping).await {
            Ok(Ok(())) => (),
            Ok(Err(_)) => tracing::error!("The stop panicked too"),
            Err(_) => tracing::error!("The stop didn't end in time"),
        }
    }

    /// Waits for an update, saying `why` on a machine home's socket, until
    /// `update`, if any, switches to a newer release.
    pub(super) async fn wait_updated(
        place: &Place,
        why: String,
        update: Option<&Update>,
    ) -> anyhow::Result<Switched> {
        let Place::Machine { state_dir, .. } = place else {
            return future::pending().await;
        };
        let path = state_dir.join(MachineFiles::SOCKET);
        let socket = local::Socket::bind(&path)
            .context("Failed to open the local socket")?;
        let reply = LocalReply::UpdateRequired { why };
        Ok(until_switched(update, local::serve_waiting(&socket, reply)).await)
    }

    /// Runs `waiting` until `update` switches to a newer release, which it
    /// tries at once and after each [`Running::UPDATE_RETRY`]; for good
    /// with no `update`.
    pub(super) async fn until_switched(
        update: Option<&Update>,
        waiting: impl Future<Output = Infallible>,
    ) -> Switched {
        let switching = async {
            let Some(update) = update else {
                return future::pending().await;
            };
            loop {
                match update.switch_to_latest().await {
                    Ok(Some(release)) => return Switched(release.name()),
                    Ok(None) => tracing::info!("No newer lexebot is out yet"),
                    Err(e) => tracing::warn!("Failed to update lexebot: {e:#}"),
                }
                tokio::time::sleep(Running::UPDATE_RETRY).await;
            }
        };
        tokio::select! {
            switched = switching => switched,
            never = waiting => match never {},
        }
    }

    /// Once the home has run for [`Running::RESET_RESTARTS`], tells the
    /// service manager at `socket`, if any, to restart it as soon as at
    /// first should it fail, then pends.
    pub(super) async fn reset_restarts(socket: Option<OsString>) -> Infallible {
        if let Some(socket) = socket {
            tokio::time::sleep(Running::RESET_RESTARTS).await;
            if let Err(e) = notify(&socket, "RESTART_RESET=1").await {
                tracing::warn!("Failed to reset the restart delay: {e}");
            }
        }
        future::pending().await
    }

    /// Tells the service manager at `socket` `state`, as `sd_notify(3)`
    /// does.
    async fn notify(socket: &OsStr, state: &str) -> io::Result<()> {
        let datagram = UnixDatagram::unbound()?;
        datagram.send_to(state.as_bytes(), socket).await?;
        Ok(())
    }

    /// Starts the home with `first`, a call of `home/start`. While the
    /// account has no credit left, it calls `retry` after each of
    /// `backoff`'s waits, meanwhile running `waiting`, and logs one line as
    /// the wait begins and one as it ends. Any other failure ends it at
    /// once.
    pub(super) async fn start_funded<R, F>(
        first: impl Future<Output = Result<HomeStartResponse, BackendError>>,
        mut retry: R,
        mut backoff: Backoff,
        waiting: impl Future<Output = Infallible>,
    ) -> Result<HomeStartResponse, BackendError>
    where
        R: FnMut() -> F,
        F: Future<Output = Result<HomeStartResponse, BackendError>>,
    {
        let no_credit = |started: &Result<_, BackendError>| {
            started
                .as_ref()
                .is_err_and(|e| e.kind() == Some(BotErrorKind::NoCredit))
        };
        let started = first.await;
        if !no_credit(&started) {
            return started;
        }

        tracing::warn!("The account has no credit left; waiting for it");
        let tries = async {
            loop {
                backoff.wait().await;
                let started = retry().await;
                if !no_credit(&started) {
                    return started;
                }
            }
        };
        let started = tokio::select! {
            started = tries => started,
            never = waiting => match never {},
        };
        if started.is_ok() {
            tracing::info!("The account has credit again; starting");
        }
        started
    }

    /// `call`'s result, once it no longer fails in a way that may pass
    /// ([`BackendError::may_pass`]), as while `backend` restarts. Until then
    /// it calls again after each of [`Backoff`]'s waits, meanwhile running
    /// `waiting` with why the first call failed. It logs one line naming
    /// `what` and why as the wait begins, and one as it ends. Any other
    /// failure, as one that says the home is wrong, ends it at once.
    pub(super) async fn until_passed<T, C, F, W>(
        backend: &Backend,
        what: &str,
        mut call: C,
        waiting: impl FnOnce(&str) -> W,
    ) -> Result<T, BackendError>
    where
        C: FnMut() -> F,
        F: Future<Output = Result<T, BackendError>>,
        W: Future<Output = Infallible>,
    {
        let error = match call().await {
            Err(error) if error.may_pass() => error,
            result => return result,
        };

        // The status alone says why, the same for lexe.bot's answer as for
        // a proxy's.
        let why = match &error {
            BackendError::Api { status, .. } =>
                format!("The backend answered {status}"),
            error => error.to_string(),
        };
        let url = backend.url();
        tracing::warn!(
            "Reaching the backend at {url} for {what} failed: {why}; \
             trying again"
        );
        let waiting = waiting(&why);
        let tries = async {
            let mut backoff = Backoff::new();
            loop {
                backoff.wait().await;
                match call().await {
                    Err(error) if error.may_pass() => (),
                    result => return result,
                }
            }
        };
        let result = tokio::select! {
            result = tries => result,
            never = waiting => match never {},
        };
        if result.is_ok() {
            tracing::info!("Reached the backend for {what} again");
        }
        result
    }

    /// `call`'s result, once the backend takes this lexebot. While it says
    /// this lexebot is too old, which it logs once at error in the words
    /// `too_old`, it calls again after each [`Running::UPDATE_RETRY`],
    /// meanwhile running `waiting` with those words, unless that ends as
    /// `lexebot` switches to a newer release. It logs one line as the wait
    /// ends.
    pub(super) async fn until_current<T, C, F, W>(
        mut call: C,
        too_old: &str,
        waiting: impl FnOnce(String) -> W,
    ) -> Result<Result<T, BackendError>, Switched>
    where
        C: FnMut() -> F,
        F: Future<Output = Result<T, BackendError>>,
        W: Future<Output = Switched>,
    {
        let refused = |result: &Result<T, BackendError>| {
            result.as_ref().is_err_and(BackendError::is_too_old)
        };
        let result = call().await;
        if !refused(&result) {
            return Ok(result);
        }

        tracing::error!("{too_old}; asking again every hour");
        let tries = async {
            loop {
                tokio::time::sleep(Running::UPDATE_RETRY).await;
                let result = call().await;
                if !refused(&result) {
                    return result;
                }
            }
        };
        let result = tokio::select! {
            result = tries => result,
            switched = waiting(too_old.to_owned()) => return Err(switched),
        };
        if result.is_ok() {
            tracing::info!("The backend takes this lexebot again; starting");
        }
        Ok(result)
    }

    /// Signs in to `backend` with `sign_in`, waiting while it refuses the
    /// key, as it does a deleted account's once its keys are dropped. That
    /// can't be told from a fault, and a home that exited on it would be
    /// started again within 30 s, so it waits here, offering the key ever
    /// less often, meanwhile running `waiting`. It logs one line as the wait
    /// begins and one as it ends. A key the backend doesn't know ends it at
    /// once if `removable`, as a machine's home key, which a removal
    /// deletes.
    pub(super) async fn sign_in<S, F>(
        backend: &Backend,
        mut sign_in: S,
        waiting: impl Future<Output = Infallible>,
        removable: bool,
    ) -> Result<(), BackendError>
    where
        S: FnMut() -> F,
        F: Future<Output = Result<(), BackendError>>,
    {
        let removed = |e: &BackendError| removable && e.is_unknown_key();
        let error = match sign_in().await {
            Err(error @ BackendError::KeyRefused { .. })
                if !removed(&error) =>
                error,
            signed => return signed,
        };

        tracing::warn!("{error}; offering it again from time to time");
        let tries = async {
            loop {
                backend.refusal_over().await;
                match sign_in().await {
                    Err(error @ BackendError::KeyRefused { .. })
                        if !removed(&error) =>
                        (),
                    signed => return signed,
                }
            }
        };
        let signed = tokio::select! {
            signed = tries => signed,
            never = waiting => match never {},
        };
        if signed.is_ok() {
            tracing::info!("The backend took the key again; starting");
        }
        signed
    }

    /// Keeps, in place of the agent secret that `kept` holds, the keys it
    /// derives for home `home`, in the vault of the machine home at `place`.
    /// Says how that went, and returns whether it did.
    pub(super) fn upgrade(place: &Place, home: HomeId, kept: &Kept) -> bool {
        let Place::Machine { state_dir, vault } = place else {
            return false;
        };
        let vault = Vault::of(*vault, state_dir, home);
        match vault.upgrade(&kept.upgraded(&home)) {
            Ok(()) => {
                tracing::info!(
                    "This machine keeps its keys in place of the agent secret \
                     now"
                );
                true
            }
            Err(e) => {
                tracing::error!(
                    "Failed to keep this machine's keys in place of the agent \
                     secret, which it tries again at its next start: {e:#}"
                );
                false
            }
        }
    }

    /// Waits until the backend takes the home key of `start`'s machine home,
    /// which it offers at once, then after each [`Backoff`] wait, meanwhile
    /// saying `why` on its socket. A home key no device registered names no
    /// account, so the backend answers 404 for it even once the account is
    /// gone. Thus each round also signs in with the agent key, and the wait
    /// ends with how the account is gone if the backend says so.
    pub(super) async fn until_registered(
        start: &Start,
        why: String,
    ) -> anyhow::Result<Option<Gone>> {
        let Place::Machine { state_dir, .. } = &start.place else {
            return future::pending().await;
        };
        let path = state_dir.join(MachineFiles::SOCKET);
        let socket = local::Socket::bind(&path)
            .context("Failed to open the local socket")?;
        let tries = async {
            let mut backoff =
                Backoff::between(Running::KEY_RETRY, Running::KEY_RETRY_MAX);
            loop {
                if home_key_backend(start).sign_in().await.is_ok() {
                    return None;
                }
                if let Some(gone) = agent_key_gone(start).await {
                    return Some(gone);
                }
                backoff.wait().await;
            }
        };
        let reply = LocalReply::Error { message: why };
        tokio::select! {
            gone = tries => Ok(gone),
            never = local::serve_waiting(&socket, reply) => match never {},
        }
    }

    /// How the account of `start`'s home is gone, if the backend says so to
    /// the agent key.
    async fn agent_key_gone(start: &Start) -> Option<Gone> {
        let secret = start.credentials.agent_secret()?;
        let key = secret.derive_agent_key_pair();
        let backend = Backend::new(&start.config.backend_url, key);
        backend.sign_in().await.err()?.gone()
    }

    /// Resolves once the backend takes the home key of `start`'s machine
    /// home. It offers the key again every [`Running::KEY_CHECK`] while the
    /// backend answers that it doesn't know it, and after each [`Backoff`]
    /// wait while no answer comes. `answered` is whether the start's offer
    /// got an answer.
    pub(super) async fn home_key_taken(start: &Start, mut answered: bool) {
        let mut backoff =
            Backoff::between(Running::KEY_RETRY, Running::KEY_RETRY_MAX);
        loop {
            if answered {
                tokio::time::sleep(Running::KEY_CHECK).await;
            } else {
                backoff.wait().await;
            }
            answered = match home_key_backend(start).sign_in().await {
                Ok(()) => return,
                Err(e) if e.is_unknown_key() => {
                    tracing::debug!(
                        "The backend doesn't take this machine's home key yet"
                    );
                    true
                }
                Err(e) => {
                    tracing::debug!(
                        "Couldn't ask the backend whether it takes this \
                         machine's home key: {e}"
                    );
                    false
                }
            };
        }
    }

    /// A backend that `start`'s machine home signs in to with its home key,
    /// new each time, as one that refused the key offers it again only
    /// later.
    fn home_key_backend(start: &Start) -> Backend {
        let home_key = start.credentials.home_key(&start.config.home);
        let key = ed25519::KeyPair::from_seed(home_key.expose_secret());
        Backend::new(&start.config.backend_url, key)
    }

    /// Says that the account of the home `config` describes is `gone`, and
    /// has a machine home at `place` forget its secrets and what it made,
    /// but not its service, whose files stay.
    pub(super) fn forget_gone(
        config: &HomeConfig,
        place: &Place,
        gone: Gone,
    ) -> anyhow::Result<Exit> {
        let HomeConfig { account, home, .. } = config;
        let Place::Machine { state_dir, vault } = place else {
            tracing::warn!("Account {account} {gone}; home {home} stops");
            return Ok(Exit::Stopped);
        };
        match gone {
            Gone::Deleted => tracing::warn!(
                "Account {account} was deleted, so home {home} forgets its \
                 secrets, paired devices and replica; `lexebot login` makes \
                 this machine a home again"
            ),
            Gone::Reset { .. } => tracing::warn!(
                "Stopped: this account {gone}. Run `lexebot login` to join it \
                 again."
            ),
        }
        let locked = Locked::take(state_dir, *vault)?;
        login::forget_home(&locked, config)?;
        Ok(Exit::Stopped)
    }

    /// Forgets what a halted home read, so that it starts over: a machine
    /// home's replica, or a cloud home's mark.
    pub(super) async fn forget_read(home: &Home) -> anyhow::Result<()> {
        if let Place::Machine { state_dir, .. } = &home.place {
            start::remove_file(&state_dir.join(MachineFiles::REPLICA))?;
        }
        if let Some(marks) = &home.marks {
            marks.clear().await.context("Failed to clear the mark")?;
        }
        Ok(())
    }

    /// Says at warn, with the backend's URL, that `error` keeps the home
    /// from starting, which the service manager tries again. The line and
    /// the error returned keep at most the first line of lexe.bot's
    /// message, cut at 200 characters.
    pub(super) fn failed_start(
        backend: &Backend,
        error: BackendError,
    ) -> BackendError {
        let error = match error {
            BackendError::Api {
                status,
                said: Some((code, msg)),
            } => {
                let line = msg.lines().next().unwrap_or_default();
                let msg = line.chars().take(200).collect();
                BackendError::Api {
                    status,
                    said: Some((code, msg)),
                }
            }
            error => error,
        };
        Unreachable::new("the home's start", backend).failed(&error);
        error
    }

    /// Reports the tokens used, now and then and when the home stops.
    pub(super) async fn report_usage(home: Arc<Home>) {
        let mut interval = tokio::time::interval(Running::USAGE_INTERVAL);
        loop {
            let stopping = tokio::select! {
                _ = interval.tick() => false,
                () = home.stopped() => true,
            };
            let models = home.tap.take_usage();
            if !models.is_empty() {
                let report = UsageReport {
                    home: home.id(),
                    models: models.clone(),
                };
                if let Err(error) = home.backend.report_usage(&report).await {
                    tracing::warn!("Failed to report usage: {error}");
                    home.tap.restore_usage(models);
                }
            }
            if stopping {
                return;
            }
        }
    }

    /// Gives the outside route's key back whenever the home can't or doesn't
    /// use it, and as the home stops, which has [`Running::REPORT_GRACE`].
    pub(super) async fn tend_outside(home: Arc<Home>, outside: Arc<Outside>) {
        tokio::select! {
            never = outside.tend_key() => match never {},
            () = home.stopped() => (),
        }
        let stopped = outside.stop();
        let in_time = tokio::time::timeout(Running::REPORT_GRACE, stopped);
        if in_time.await.is_err() {
            tracing::warn!("The stop left the outside route's key held");
        }
    }

    /// Reports how long a cloud home's start took, once: when the report is
    /// due, or with what was timed so far if the home stops first. Once it
    /// stops, the report has [`Running::REPORT_GRACE`] to go. One that
    /// fails is dropped, as on a backend without the route.
    pub(super) async fn report_timings(home: Arc<Home>) {
        let timings = tokio::select! {
            timings = home.clock.due() => timings,
            () = home.stopped() => home.clock.timings(),
        };
        let cut_off = async {
            home.stopped().await;
            tokio::time::sleep(Running::REPORT_GRACE).await;
        };
        tokio::select! {
            result = home.backend.report_timings(&timings) => {
                if let Err(error) = result {
                    tracing::debug!(
                        "Failed to report the start's timings: {error}"
                    );
                }
            }
            () = cut_off =>
                tracing::debug!("The stop cut off the start's timings"),
        }
    }

    /// Sends each slow request's report to `backend`. A backend without the
    /// route, an older one, is logged once.
    pub(super) fn send_slow(backend: Arc<Backend>) -> SendSlow {
        let lacked = Arc::new(AtomicBool::new(false));
        Arc::new(move |slow| {
            let backend = backend.clone();
            let lacked = lacked.clone();
            Box::pin(async move {
                let Err(error) = backend.report_slow(&slow).await else {
                    return;
                };
                if error.kind() != Some(BotErrorKind::NotFound) {
                    tracing::debug!("Failed to report a slow request: {error}");
                } else if !lacked.swap(true, Ordering::Relaxed) {
                    tracing::debug!("The backend takes no slow requests");
                }
            })
        })
    }

    /// Reports that the home is busy whenever a report is due: as it comes
    /// into use, and at each check from one after it starts.
    pub(super) async fn report_busy(home: Arc<Home>) {
        let check = Running::BUSY_CHECK;
        let first = tokio::time::Instant::now() + check;
        let mut interval = tokio::time::interval_at(first, check);
        loop {
            tokio::select! {
                _ = interval.tick() => (),
                // A home back in use before a check found it out of use
                // waits for the minute to report again, and the lease its
                // last report made lasts past that.
                () = home.in_use.begins() => (),
            }
            home.report_busy(Instant::now()).await;
        }
    }

    /// Notes each request a device wrote at the home as it arrives, and at
    /// start if one waits, as the one whose wake started it: a person's act,
    /// and work until a lane takes it or it is answered.
    pub(super) async fn watch_requests(home: Arc<Home>) {
        let mut applied = home.log.subscribe();
        let id = home.id();
        let own = WriterId::from(id);
        let mut seen = 0;
        loop {
            let (newest, waits) = home.log.read(|model| {
                let requests = || {
                    model
                        .pending(&id)
                        .filter(|pending| pending.re.writer != own)
                        .map(|pending| pending.seq)
                };
                (requests().max(), requests().any(|seq| seq == seen))
            });
            match newest.filter(|seq| *seq > seen) {
                Some(seq) => {
                    home.in_use.requested(seq, Instant::now());
                    seen = seq;
                }
                None if !waits => home.in_use.answered(seen),
                None => (),
            }
            if applied.changed().await.is_err() {
                return;
            }
        }
    }

    /// Tells the clients when the computer's state changes.
    pub(super) async fn watch_computer(home: Arc<Home>) {
        let mut interval = tokio::time::interval(Running::COMPUTER_POLL);
        loop {
            interval.tick().await;
            home.hub
                .set_computer(computer_shown(&home.log, &*home.computer));
        }
    }

    /// The computer's state as the clients see it: starting until the log
    /// is checked against the home's mark, which every tool waits for.
    pub(super) fn computer_shown(
        log: &HomeLog,
        computer: &dyn Computer,
    ) -> ComputerState {
        match log.is_checked() {
            true => computer.state(),
            false => ComputerState::Starting,
        }
    }

    /// Checks a cloud home's log against the mark on its computer, once the
    /// computer answers, saying how far into the start `began` the computer
    /// answered and the check ended.
    pub(super) async fn check_mark(home: Arc<Home>, began: Instant) {
        let Some(marks) = &home.marks else { return };
        if home.computer.ready().await.is_ok() {
            home.clock.reached(Step::ComputerAnswered);
            let answered = began.elapsed();
            tracing::info!(
                "The computer answered, {answered:?} into the start"
            );
        }
        let mark = marks.read().await;
        home.log.check(mark);
        let mark_found = mark.is_some();
        home.clock.reached(Step::Checked { mark_found });
        let seq = mark.map_or(0, |mark| mark.seq);
        let waited = began.elapsed();
        tracing::info!(
            "Checked the log against the mark at {seq}, {waited:?} into \
             the start"
        );
        home.hub
            .set_computer(computer_shown(&home.log, &*home.computer));
    }

    /// Keeps what a later start needs to know of the account's lock on the
    /// home's computer, then tells the clients the privacy edit the home acts
    /// on, so that a relock that a status names outlasts the home. That is
    /// the relocks that wait, and a mark past each privacy edit that takes
    /// effect. A home without a computer only tells the clients.
    pub(super) async fn keep_lock(home: Arc<Home>) {
        let mut changed = home.log.subscribe_privacy();
        let Some(files) = &home.relock_files else {
            home.log.take_kept_relocks(Some(Vec::new()));
            loop {
                changed.borrow_and_update();
                home.hub.set_privacy_edit(home.log.relocks().1);
                if changed.changed().await.is_err() {
                    return;
                }
            }
        };
        let mut kept = files.read().await;
        home.log.take_kept_relocks(kept.clone());

        let mut marked = None;
        let mut backoff = Backoff::new();
        loop {
            changed.borrow_and_update();
            let replaces = home.log.replaces_kept_relocks();
            let (waiting, edit) = home.log.relocks();
            let revision = home.log.read(|model| model.privacy().revision);
            let mut failed = false;

            // Add the new ones to those kept.
            if let Some(kept) = &mut kept
                && !kept.ends_with(&waiting)
            {
                let mut all = kept.clone();
                all.retain(|relock| !waiting.contains(relock));
                all.extend_from_slice(&waiting);
                match files.write(&all).await {
                    Ok(()) => *kept = all,
                    Err(error) => {
                        tracing::warn!("Failed to keep the relocks: {error}");
                        failed = true;
                    }
                }
            }
            if !failed {
                home.hub.set_privacy_edit(edit);
            }

            // Only a mark past the record that settled a relock may take its
            // place: with neither, a later start would accept a log cut off
            // before that record.
            let settled = replaces && kept.as_ref() != Some(&waiting);
            if settled || marked != revision {
                if home.write_mark(Marks::AT_TOOL).await {
                    marked = revision;
                    if settled {
                        match files.write(&waiting).await {
                            Ok(()) => kept = Some(waiting),
                            Err(error) => {
                                tracing::warn!(
                                    "Failed to drop settled relocks: {error}"
                                );
                                failed = true;
                            }
                        }
                    }
                } else {
                    failed = true;
                }
            }

            tokio::select! {
                changed = changed.changed() => if changed.is_err() {
                    return;
                },
                () = backoff.wait(), if failed => (),
                Ok(()) = home.log.checked(), if !home.log.is_checked() => (),
            }
        }
    }

    /// Times the check of a start without a computer, which ends once a
    /// device's mark lets the home write. The home keeps no mark to find.
    pub(super) async fn time_vouched(home: Arc<Home>) {
        if home.log.checked().await.is_ok() {
            home.clock.reached(Step::Checked { mark_found: false });
        }
    }

    /// Measures a cloud computer's disk once the computer first answers,
    /// then as runs end, at most once per [`Running::DISK_EVERY`]. Each
    /// measure is a call of its own, which no tool call waits behind.
    pub(super) async fn measure_disk(home: Arc<Home>) {
        while home.computer.ready().await.is_err() {
            tokio::time::sleep(Running::DISK_EVERY).await;
        }
        loop {
            match home.computer.disk().await {
                Ok(Disk {
                    total_bytes,
                    free_bytes,
                }) => home.hub.set_disk(DiskUse {
                    total_bytes,
                    used_bytes: total_bytes.saturating_sub(free_bytes),
                }),
                // As from a tool server older than the call
                Err(error) =>
                    tracing::debug!("Couldn't measure the disk: {error}"),
            }
            tokio::time::sleep(Running::DISK_EVERY).await;
            home.hub.run_ended().await;
        }
    }

    /// Checks for a newer release of `lexebot` once the home has served a
    /// while, then daily, staging it and telling the clients.
    pub(super) async fn check_releases(home: Arc<Home>, update: Arc<Update>) {
        tokio::time::sleep(Running::RELEASE_CHECK_FIRST).await;
        loop {
            let staged = match update.stage().await {
                Ok(Found::Staged(release)) => Some(release),
                Ok(Found::Latest | Found::Older(_)) => None,
                Err(e) => {
                    tracing::warn!(
                        "Failed to check for a newer lexebot: {e:#}"
                    );
                    tokio::time::sleep(Running::RELEASE_CHECK_RETRY).await;
                    continue;
                }
            };
            if let Some(release) = &staged
                && home.hub.update().as_ref() != Some(release)
            {
                let name = release.name();
                tracing::info!("Staged lexebot {name} to restart into");
            }
            home.hub.set_update(staged);
            tokio::time::sleep(Running::RELEASE_CHECK_EVERY).await;
        }
    }

    /// Tells the clients what their connections let them do, as it
    /// changes.
    pub(super) async fn watch_connections(home: Arc<Home>) {
        let mut state = home.connections.subscribe();
        loop {
            let shown = state.borrow_and_update().clone();
            home.hub.set_connections(shown);
            if state.changed().await.is_err() {
                return;
            }
        }
    }

    /// Tells the clients once the home halts.
    pub(super) async fn watch_halt(home: Arc<Home>) {
        home.log.halts().await;
        if let Some(why) = home.log.halted() {
            home.hub.set_halted(why);
        }
    }

    /// Tells the clients whenever the log becomes unavailable, or available
    /// again.
    pub(super) async fn watch_log(home: Arc<Home>) {
        let mut unavailable = home.log.subscribe_unavailable();
        loop {
            home.hub.set_log(home.log.unavailable());
            if unavailable.changed().await.is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod test {
    use std::{collections::VecDeque, net::SocketAddr, path::PathBuf};

    use lexe_bot_core::{
        api::{ConnectClients, Provider},
        ids::ModelId,
    };
    use lexe_crypto::ed25519;
    use reqwest::StatusCode;
    use tokio::time;

    use super::*;
    use crate::{test_utils::Lines, vault::VaultKind};

    fn api_error(status: StatusCode, kind: BotErrorKind) -> BackendError {
        BackendError::Api {
            status,
            said: Some((kind.code(), format!("{kind:?}"))),
        }
    }

    const URL: &str = "https://app.lexe.bot";

    fn backend() -> Backend {
        Backend::new(URL, ed25519::KeyPair::from_seed(&[1; 32]))
    }

    /// From 5 seconds up to a minute, as a real home waits.
    fn backoff() -> Backoff {
        Backoff::between(Duration::from_secs(5), Duration::from_secs(60))
    }

    fn started() -> HomeStartResponse {
        let model = ModelId::from("glm-5.3");
        HomeStartResponse {
            provider: Provider {
                key: "key".to_owned(),
                models: vec![model.clone()],
                default_model: model,
                sees_images: Vec::new(),
                levels: BTreeMap::new(),
                efforts: BTreeMap::new(),
            },
            alarm: None,
            connect: ConnectClients::default(),
            bots: false,
        }
    }

    /// The service manager hears `RESTART_RESET=1` once the home has run for
    /// [`Running::RESET_RESTARTS`], and not before. The clock is tokio's,
    /// paused.
    #[tokio::test(start_paused = true)]
    async fn a_home_running_well_resets_its_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("notify");
        let manager = UnixDatagram::bind(&socket).unwrap();
        let socket = Some(socket.into_os_string());
        let _reset = Task(tokio::spawn(async {
            match helpers::reset_restarts(socket).await {}
        }));

        let mut said = [0; 32];
        time::sleep(Running::RESET_RESTARTS - Duration::from_secs(1)).await;
        assert!(manager.try_recv(&mut said).is_err());
        let wait = Duration::from_secs(2);
        let len = time::timeout(wait, manager.recv(&mut said))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(&said[..len], b"RESTART_RESET=1");
    }

    /// While the account has no credit left, the start is tried again after
    /// 5 seconds, then twice as long each time up to a minute, each wait cut
    /// short at random by up to half. It is said once as the wait begins and
    /// once as it ends. The clock is tokio's, paused.
    #[tokio::test(start_paused = true)]
    async fn a_start_waits_for_credit() {
        let (lines, _logging) = Lines::capture();
        let begun = time::Instant::now();
        let tries = Mutex::new(Vec::new());
        let start = || {
            let mut tries = tries.lock().unwrap();
            tries.push(begun.elapsed());
            let refused = tries.len() <= 6;
            async move {
                if refused {
                    let kind = BotErrorKind::NoCredit;
                    return Err(api_error(StatusCode::CONFLICT, kind));
                }
                Ok(started())
            }
        };
        helpers::start_funded(start(), start, backoff(), future::pending())
            .await
            .unwrap();

        let tries = tries.into_inner().unwrap();
        let steps = [5, 10, 20, 40, 60, 60].map(Duration::from_secs);
        assert_eq!(tries.len(), steps.len() + 1, "{tries:?}");
        for (pair, step) in tries.windows(2).zip(steps) {
            let waited = pair[1] - pair[0];
            assert!(step / 2 <= waited && waited <= step, "{tries:?}");
        }
        let lines = lines.lines();
        assert_eq!(lines.len(), 2, "{lines:#?}");
        assert!(lines[0].ends_with("waiting for it"), "{}", lines[0]);
        assert!(lines[1].ends_with("starting"), "{}", lines[1]);
    }

    /// While the backend says this lexebot is too old, the home says so in
    /// its place's words, once in its log and to what it runs as it waits:
    /// a machine's name `lexebot update`, and a cloud home's, whose lexebot
    /// updates by itself, name no command. The clock is tokio's, paused.
    #[tokio::test(start_paused = true)]
    async fn a_too_old_home_says_what_to_do() {
        let machine = Place::Machine {
            state_dir: PathBuf::from("/nowhere"),
            vault: VaultKind::Files,
        };
        let cloud = Place::Cloud {
            computer: Some(SocketAddr::from(([127, 0, 0, 1], 3300))),
        };
        let places = [
            (
                machine,
                "This lexebot is too old for lexe.bot: run `lexebot update`",
            ),
            (
                cloud,
                "This lexebot is too old for lexe.bot until it updates by \
                 itself",
            ),
        ];
        for (place, words) in places {
            let (lines, _logging) = Lines::capture();

            // Refused twice, then taken.
            let mut refusals = 2;
            let call = || {
                let refused = refusals > 0;
                refusals -= usize::from(refused);
                async move {
                    if refused {
                        let kind = BotErrorKind::UpdateRequired;
                        return Err(api_error(
                            StatusCode::UPGRADE_REQUIRED,
                            kind,
                        ));
                    }
                    Ok(())
                }
            };
            let mut said = None;
            let waiting = |why| {
                said = Some(why);
                future::pending()
            };
            helpers::until_current(call, place.too_old(), waiting)
                .await
                .unwrap()
                .unwrap();

            assert_eq!(said.as_deref(), Some(words), "{place:?}");
            let lines = lines.lines();
            assert_eq!(lines.len(), 2, "{lines:#?}");
            let refused = format!("{words}; asking again every hour");
            assert!(lines[0].ends_with(&refused), "{}", lines[0]);
            assert!(lines[1].ends_with("starting"), "{}", lines[1]);
        }
    }

    /// Any failure but a lack of credit ends the wait for credit at once.
    #[tokio::test(start_paused = true)]
    async fn only_a_lack_of_credit_waits() {
        let failures = [
            api_error(StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server),
            api_error(StatusCode::NOT_FOUND, BotErrorKind::NotFound),
            api_error(StatusCode::UNAUTHORIZED, BotErrorKind::Unauthorized),
            BackendError::Silent,
        ];
        for failure in failures {
            let shown = failure.to_string();
            let mut failure = Some(failure);
            let begun = time::Instant::now();
            let mut start = || {
                let failure = failure.take().expect("Tried once");
                async move { Err(failure) }
            };
            let first = start();
            let error = helpers::start_funded(
                first,
                start,
                backoff(),
                future::pending(),
            )
            .await
            .unwrap_err();
            assert_eq!(error.to_string(), shown);
            assert_eq!(begun.elapsed(), Duration::ZERO);
        }
    }

    /// A start that fails on lexe.bot's own error says its status and at
    /// most its message's first line, cut at 200 characters: in its log
    /// line and in the error it ends with.
    #[test]
    fn a_failed_start_says_one_line() {
        let (lines, _logging) = Lines::capture();
        let msg = format!("{}\nAnd more", "a".repeat(300));
        let error = BackendError::Api {
            status: StatusCode::BAD_REQUEST,
            said: Some((BotErrorKind::Rejection.code(), msg)),
        };
        let error = helpers::failed_start(&backend(), error);

        let said = format!(
            "The backend answered 400 Bad Request: {}",
            "a".repeat(200)
        );
        assert_eq!(error.to_string(), said);
        let lines = lines.lines();
        assert_eq!(lines.len(), 1, "{lines:#?}");
        assert!(lines[0].ends_with(&said), "{}", lines[0]);
    }

    /// While a call fails in a way that may pass, it is made again after a
    /// quarter of a second, then twice as long each time, each wait cut
    /// short at random by up to half, and the home says the first failure
    /// as it waits. The wait is logged once as it begins and once as it
    /// ends. The clock is tokio's, paused.
    #[tokio::test(start_paused = true)]
    async fn a_failure_that_may_pass_is_waited_out() {
        let (lines, _logging) = Lines::capture();
        let unsent = reqwest::Client::new().get("nowhere").build();
        let mut failures = VecDeque::from([
            BackendError::Api {
                status: StatusCode::BAD_GATEWAY,
                said: None,
            },
            BackendError::Http(unsent.unwrap_err()),
            api_error(StatusCode::TOO_MANY_REQUESTS, BotErrorKind::RateLimited),
            api_error(StatusCode::REQUEST_TIMEOUT, BotErrorKind::Timeout),
        ]);
        let first = "The backend answered 502 Bad Gateway";

        let begun = time::Instant::now();
        let mut tries = Vec::new();
        let call = || {
            tries.push(begun.elapsed());
            let failure = failures.pop_front();
            async move { failure.map_or(Ok(()), Err) }
        };
        let mut said = None;
        let waiting = |why: &str| {
            said = Some(why.to_owned());
            future::pending()
        };
        helpers::until_passed(&backend(), "the call", call, waiting)
            .await
            .unwrap();

        assert_eq!(said.as_deref(), Some(first));
        let steps = [250, 500, 1000, 2000].map(Duration::from_millis);
        assert_eq!(tries.len(), steps.len() + 1, "{tries:?}");
        for (pair, step) in tries.windows(2).zip(steps) {
            let waited = pair[1] - pair[0];
            assert!(step / 2 <= waited && waited <= step, "{tries:?}");
        }
        let lines = lines.lines();
        assert_eq!(lines.len(), 2, "{lines:#?}");
        let began = format!(
            "Reaching the backend at {URL} for the call failed: {first}; \
             trying again"
        );
        assert!(lines[0].ends_with(&began), "{}", lines[0]);
        let ended = "Reached the backend for the call again";
        assert!(lines[1].ends_with(ended), "{}", lines[1]);
    }

    /// A failure that says the call is wrong, or won't be taken as it
    /// stands, ends it at once, with nothing said.
    #[tokio::test(start_paused = true)]
    async fn a_failure_for_good_ends_at_once() {
        let (lines, _logging) = Lines::capture();
        let failures = [
            api_error(StatusCode::BAD_REQUEST, BotErrorKind::Rejection),
            api_error(StatusCode::NOT_FOUND, BotErrorKind::NotFound),
            api_error(StatusCode::CONFLICT, BotErrorKind::NoCredit),
            api_error(StatusCode::GONE, BotErrorKind::AccountDeleted),
            api_error(
                StatusCode::UPGRADE_REQUIRED,
                BotErrorKind::UpdateRequired,
            ),
            BackendError::KeyRefused {
                unknown: true,
                why: "Refused".to_owned(),
            },
            BackendError::Silent,
        ];
        for failure in failures {
            let shown = failure.to_string();
            let mut failure = Some(failure);
            let begun = time::Instant::now();
            let call = || {
                let failure = failure.take().expect("Called once");
                async move { Err::<(), _>(failure) }
            };
            let waiting = |_: &str| -> future::Pending<Infallible> {
                panic!("Waited on {shown}")
            };
            let error =
                helpers::until_passed(&backend(), "the call", call, waiting)
                    .await
                    .unwrap_err();
            assert_eq!(error.to_string(), shown);
            assert_eq!(begun.elapsed(), Duration::ZERO);
        }
        assert_eq!(lines.lines(), Vec::<String>::new());
    }
}
