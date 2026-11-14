//! `lexebot run`: starting a home, and stopping it cleanly.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use futures_util::future;
use lexe_bot_core::{
    api::UsageReport,
    ids::{HomeId, WriterId},
    log::Body,
};
use lexe_hex::hex;
use secrecy::ExposeSecret;
use tokio::{sync::watch, task::JoinHandle};

use crate::{
    agent::{Site, Wiring},
    backend::{Backend, BackendError, StartFunding, Unreachable},
    home::Home,
    hub::Hub,
    in_use::InUse,
    lanes, local,
    log::{HomeLog, Replica},
    pairing::Pairing,
    relay, schedule,
    secrets::Secrets,
    start::{self, MachineFiles, Place, RunLock, Start},
    tap::Tap,
};

/// A running home and its tasks, which end when it is dropped.
pub struct Running {
    pub home: Arc<Home>,
    /// The tasks a clean stop waits for: the lanes, the schedule and the
    /// usage report.
    finishing: Vec<Task>,
    /// The tasks that serve them until then: the live log, the sessions.
    serving: Vec<Task>,
    /// A machine home's, held until it has stopped.
    _lock: Option<RunLock>,
}

/// The log retired the home, which runs no more.
#[derive(Debug, thiserror::Error)]
#[error(
    "Home {0} is retired, so it doesn't start; `lexebot logout` removes it"
)]
pub struct Retired(HomeId);

/// A task that ends when dropped.
struct Task(JoinHandle<()>);

impl Task {
    fn spawn(future: impl Future<Output = ()> + Send + 'static) -> Self {
        Self(tokio::spawn(future))
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Running {
    /// How long a stopping home's turns have to end before they are cut
    /// off, short of the 5 seconds hostd waits before it kills.
    const STOP_GRACE: Duration = Duration::from_secs(4);
    const USAGE_INTERVAL: Duration = Duration::from_secs(60);
    /// How often it checks whether a busy report is due, so that one goes
    /// out within this of the home's coming into use.
    const BUSY_CHECK: Duration = Duration::from_secs(10);
    const COMPUTER_POLL: Duration = Duration::from_secs(1);

    /// Signs in, reads the log, and starts answering it.
    pub async fn start(
        start: Start,
        wiring: &dyn Wiring,
    ) -> anyhow::Result<Self> {
        let Start {
            secret,
            config,
            home_key,
            place,
            limits,
            lock,
        } = start;
        let id = config.home;
        let backend = Arc::new(Backend::new(
            &config.backend_url,
            secret.derive_agent_key_pair(),
        ));

        let (replica, pairing) = match &place {
            Place::Machine { state_dir } => {
                start::create_state_dir(state_dir)?;
                let replica =
                    Replica::open(&state_dir.join(MachineFiles::REPLICA))
                        .context("Failed to open the replica")?;
                let pairing =
                    Pairing::open(&state_dir.join(MachineFiles::PAIRED))
                        .context("Failed to read the paired devices")?;
                (Some(replica), Some(Mutex::new(pairing)))
            }
            Place::Cloud { .. } => (None, None),
        };
        let pk = *home_key.public_key();
        let home_key_hex = hex::encode(home_key.expose_secret());
        let log = HomeLog::open(
            WriterId::from(id),
            home_key,
            secret.derive_log_key(),
            config.account_pk,
            backend.clone(),
            replica,
            limits,
        )
        .await
        .map_err(|e| helpers::failed_start(&backend, e))
        .context("Failed to read the log")?;
        // The model drops what a home signs with a key its home record
        // doesn't name.
        match log
            .read(|model| model.home(&id).map(|home| (home.pk, home.retired)))
        {
            Some((_, true)) => return Err(Retired(id).into()),
            Some((named, false)) if named == pk => (),
            Some(_) => bail!("The log names another key for home {id}"),
            None => bail!("The log has no home {id}"),
        }
        let started = backend
            .home_start(id)
            .await
            .map_err(|e| helpers::failed_start(&backend, e))
            .context("Failed to start with the backend")?;
        let seq = log.read(|model| model.seq());
        tracing::info!("Home {id} read the log to {seq}");

        // What the home holds in confidence, which nothing it sends out
        // carries.
        let paired = pairing.iter().flat_map(|pairing| {
            let keys = pairing.lock().unwrap().keys().to_vec();
            keys.into_iter().map(|key| key.to_string())
        });
        let derived = [
            *secret.expose_secret(),
            *secret.derive_agent_key_pair().secret_key(),
            *secret.derive_home_key(&id).expose_secret(),
            *secret.derive_session_psk(&id).expose_secret(),
            *secret.derive_cache_secret().expose_secret(),
        ];
        let secrets = derived
            .iter()
            .map(|secret| hex::encode(secret))
            .chain([home_key_hex, started.provider.key.clone()])
            .chain(paired);
        let secrets = Arc::new(Secrets::new(secrets.collect::<Vec<_>>()));

        let connect = wiring.connect(&config.provider_url);
        let cache = secret.derive_cache_secret();
        let funding = StartFunding {
            backend: backend.clone(),
            home: id,
        };
        let tap = Arc::new(Tap::new(
            connect,
            cache,
            &started.provider,
            secrets.clone(),
            Arc::new(funding),
        ));
        let tools = schedule::tools(log.clone(), id);
        let site = match &place {
            Place::Machine { state_dir } =>
                Site::Machine(wiring.walls(state_dir).await),
            Place::Cloud { computer } => Site::Cloud(*computer),
        };
        let harness = wiring.harness(tap.clone(), tools, &site);
        let prompt = harness.prompt();
        let computer = wiring.computer(&site);
        let (sandbox_off, sandbox) = match &site {
            Site::Machine(walls) =>
                (walls.off().map(str::to_owned), Some(walls.state())),
            Site::Cloud(_) => (None, None),
        };
        let home = Arc::new(Home {
            psk: secret.derive_session_psk(&id),
            config,
            place,
            backend,
            log,
            hub: Hub::new(computer.state(), sandbox),
            harness,
            computer,
            tap,
            prompt,
            pairing,
            secrets,
            sandbox_off,
            stopped_turns: Mutex::new(BTreeSet::new()),
            lanes: Mutex::new(BTreeMap::new()),
            in_use: InUse::default(),
            shutdown: watch::channel(false).0,
        });

        let mut serving = vec![
            Task::spawn(home.log.clone().follow()),
            Task::spawn(home.log.clone().write()),
        ];
        // What a new chat starts from, if it changed.
        if home
            .log
            .read(|model| model.prompt(&id) != Some(&home.prompt))
            && home.log.halted().is_none()
        {
            home.log
                .append(vec![Body::Prompt(home.prompt.clone())])
                .await
                .context("Failed to save the opening prompt")?;
        }

        serving.push(Task::spawn(relay::run(home.clone())));
        serving.push(Task::spawn(helpers::watch_computer(home.clone())));
        serving.push(Task::spawn(helpers::watch_log(home.clone())));
        serving.push(Task::spawn(helpers::watch_requests(home.clone())));
        serving.push(Task::spawn(helpers::report_busy(home.clone())));
        if let Place::Machine { state_dir } = &home.place {
            let path = state_dir.join(MachineFiles::SOCKET);
            let listener = local::bind(&path)
                .context("Failed to open the local socket")?;
            serving.push(Task::spawn(local::serve(
                home.clone(),
                listener,
                path,
            )));
        }
        let finishing = vec![
            Task::spawn(lanes::dispatch(home.clone())),
            Task::spawn(schedule::run(home.clone())),
            Task::spawn(helpers::report_usage(home.clone())),
        ];
        Ok(Self {
            home,
            finishing,
            serving,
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
    /// next start goes on with them, leaves the alarm and reports the
    /// usage, then ends every task.
    pub async fn stop(mut self) {
        tracing::info!("Stopping");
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

        // An aborted task is dropped later, on the runtime, so wait until
        // it is: the socket is removed by a drop.
        for task in &mut self.serving {
            task.0.abort();
            let _ = (&mut task.0).await;
        }
    }
}

mod helpers {
    use super::*;

    /// Says at warn, with the backend's URL, that `error` keeps the home
    /// from starting, which the service manager tries again.
    pub(super) fn failed_start(
        backend: &Backend,
        error: BackendError,
    ) -> BackendError {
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

    /// Reports that the home is busy whenever a report is due, from one
    /// check after it starts.
    pub(super) async fn report_busy(home: Arc<Home>) {
        let check = Running::BUSY_CHECK;
        let first = tokio::time::Instant::now() + check;
        let mut interval = tokio::time::interval_at(first, check);
        loop {
            interval.tick().await;
            home.report_busy(Instant::now()).await;
        }
    }

    /// Notes a person's act as each request a device wrote at the home
    /// arrives, and at start if one waits, as the one whose wake started it.
    pub(super) async fn watch_requests(home: Arc<Home>) {
        let mut applied = home.log.subscribe();
        let own = WriterId::from(home.id());
        let mut seen = 0;
        loop {
            let newest = home.log.read(|model| {
                model
                    .pending(&home.id())
                    .filter(|pending| pending.re.writer != own)
                    .map(|pending| pending.seq)
                    .max()
            });
            if let Some(seq) = newest.filter(|seq| *seq > seen) {
                home.in_use.person_acted(Instant::now());
                seen = seq;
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
            home.hub.set_computer(home.computer.state());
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
