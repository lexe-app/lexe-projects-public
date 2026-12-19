//! The host's slots and the containers in them. A slot is a container
//! the host declares (`lexe-cloud.tenantSlots`). Provisioning claims a free
//! one for a container and starts its container service, if it asks for one,
//! then boots it on its instance volume while it waits for its data
//! disk, and brings the disk in as the container's home.
//! Nothing outlives hostd: it starts with every slot empty, and sleeps every
//! container when it stops.

use std::{
    collections::VecDeque,
    pin::pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::anyhow;
use lexe_cloud_core::{
    hostd_api::{
        ContainerService, ContainerState, ContainerStatus, ProvisionRequest,
        ServiceStatus, StartStep, StartSteps, StepTime,
    },
    ids::{ContainerId, DataDiskId, InstanceId},
    keys::UserPk,
    provision::{DataDiskState, ProvisionKeyRequest},
};
use lexe_sha256::sha256;
use secrecy::ExposeSecret;
use tokio::{
    sync::{oneshot, watch},
    time::Instant,
};

use crate::{
    runner::{self, Runner},
    services::{ServiceHome, ServiceStart},
    storage::{DataDisk, NewVolume},
};

/// How long a claimed container waits for its data disk. Azure attaches a disk
/// in seconds (8 s on staging, `lexe-cloud/doc/EXPERIMENTS.md`), but the
/// control plane waits up to 10 minutes for an Azure operation.
pub const DATA_DISK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How often a container waiting for its data disk looks for it: every
/// [`DATA_DISK_POLL_EARLY`] in the wait's first [`DATA_DISK_EARLY`], within
/// which an attach ends, and every [`DATA_DISK_POLL`] after, or after a
/// failed look-up in the cloud. A look probes each attached disk with
/// `blkid`, which takes a few milliseconds.
const DATA_DISK_EARLY: Duration = Duration::from_secs(30);
const DATA_DISK_POLL_EARLY: Duration = Duration::from_millis(100);
const DATA_DISK_POLL: Duration = Duration::from_secs(1);
/// How many slept containers hostd remembers, to refuse, and as many homes
/// awake without their desktop: far more than a host has wakes in flight.
const MAX_SLEPT: usize = 1024;

pub struct Containers {
    runner: Arc<Runner>,
    /// Every slot, with its container.
    slots: Mutex<Vec<Slot>>,
    /// Serializes what starts and stops what is in the slots.
    ops: tokio::sync::Mutex<()>,
    /// Sent whenever a container changes state, for whoever waits on one.
    changed: watch::Sender<()>,
    /// Numbers the claims, so that a provisioning task knows whether the
    /// container in its slot is still the one it claimed.
    claims: AtomicU64,
    /// A container's id is new at every wake, so a request for one of these
    /// comes from a wake that is over, and is refused.
    slept: Slept<ContainerId>,
    /// Set as hostd shuts down, under the `slots` lock, after which nothing
    /// is claimed.
    shutting_down: AtomicBool,
}

/// Why a container did not provision or sleep.
#[derive(Debug, thiserror::Error)]
pub enum ContainerError {
    #[error("Wrong root secret: the data disk does not open with it")]
    WrongRootSecret,
    #[error("No container {0} on this host")]
    NotFound(ContainerId),
    /// The request does not fit the host's containers or attached disks.
    #[error("{0}")]
    Conflict(String),
    #[error("No free slot on this host")]
    NoFreeSlot,
    #[error("This host has no container service {0}")]
    UnknownService(String),
    #[error("Container {0} was put to sleep; a new wake has a new container")]
    Slept(ContainerId),
    #[error("hostd is shutting down")]
    ShuttingDown,
    /// The cloud couldn't say yet which attached disk is the data disk.
    #[error("Failed to look up the data disk; retry")]
    DiskLookup(#[source] anyhow::Error),
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

struct Slot {
    name: String,
    container: Option<Container>,
}

/// The latest [`MAX_SLEPT`] ids slept.
pub(crate) struct Slept<I>(Mutex<VecDeque<I>>);

/// A container in its slot.
struct Container {
    status: ContainerStatus,
    /// Who opens its desktop, once it has run.
    owner: Option<UserPk>,
    /// The claim that put it in the slot.
    claim: u64,
    /// What the request that claimed it asked for.
    asked: Asked,
    /// Its data disk was blank, and formatted in this wake, so it holds
    /// nothing that a request with `expect_existing` expects.
    formatted: bool,
}

/// What a provision request asks for, beside its ids.
#[derive(Eq, PartialEq)]
struct Asked {
    /// The SHA-256 of its host secret.
    host_secret: sha256::Hash,
    service: Option<ContainerService>,
    expect_existing: bool,
}

/// What a provision request gets in [`Containers::claim_slot`].
enum Claim {
    /// The container runs already, with this service, and its data disk
    /// `formatted` in this wake or not.
    Running {
        status: ContainerStatus,
        service: Option<ContainerService>,
        formatted: bool,
    },
    /// Another request is provisioning the container, which asked for the same
    /// or not.
    InFlight { status: ContainerStatus, same: bool },
    /// This slot, now claimed for the container.
    Claimed { slot: String, claim: u64 },
}

impl Containers {
    pub fn new(slots: Vec<String>, runner: Arc<Runner>) -> Self {
        let slots = slots
            .into_iter()
            .map(|name| Slot {
                name,
                container: None,
            })
            .collect();
        Self {
            runner,
            slots: Mutex::new(slots),
            ops: tokio::sync::Mutex::new(()),
            changed: watch::Sender::new(()),
            claims: AtomicU64::new(0),
            slept: Slept::default(),
            shutting_down: AtomicBool::new(false),
        }
    }

    /// Clears the slots of whatever a previous hostd left there.
    pub async fn reset(&self) {
        let names = self
            .slots
            .lock()
            .unwrap()
            .iter()
            .map(|slot| slot.name.clone())
            .collect::<Vec<_>>();
        self.runner.reset(&names).await
    }

    /// Provisions `req`'s container: claims it a slot and starts its service,
    /// tells `claimed`, then boots its container and brings its home in
    /// ([`Self::start`]). Returns once it runs, or with why it doesn't.
    ///
    /// A container that runs already is returned as it is, once `req`'s host
    /// secret opens its disk, if `req` asks for its service, and doesn't
    /// expect an existing disk where this wake formatted one. A request for
    /// one that another provisions waits until that ends, and then goes on
    /// as if it came then; it tells `claimed` at once if it asks for the
    /// same.
    pub async fn provision(
        &self,
        req: &ProvisionRequest,
        claimed: oneshot::Sender<ContainerStatus>,
    ) -> Result<ContainerStatus, ContainerError> {
        if let Some(service) = &req.service
            && !self.runner.has_service(service.name())
        {
            return Err(ContainerError::UnknownService(
                service.name().to_owned(),
            ));
        }

        let mut timer = StartTimer::new();
        let mut claimed = Some(claimed);
        let mut changed = self.changed.subscribe();
        let (slot, claim) = loop {
            let _ops = self.ops.lock().await;
            match self.claim_slot(req)? {
                Claim::Running {
                    status,
                    service,
                    formatted,
                } => {
                    self.runner.check_key(req).await?;
                    if req.service != service {
                        return Err(ContainerError::Conflict(format!(
                            "Container {} runs with another service or config",
                            req.container_id
                        )));
                    }
                    if req.expect_existing && formatted {
                        return Err(ContainerError::Conflict(format!(
                            "Data disk {} was blank and formatted in this \
                             wake, and the request expects one with data",
                            req.data_disk_id
                        )));
                    }
                    self.set_owner(&status.slot, req.owner);
                    return Ok(status);
                }
                Claim::InFlight { status, same } => {
                    drop(_ops);
                    if same && let Some(claimed) = claimed.take() {
                        let _ = claimed.send(status);
                    }
                    let _ = changed.changed().await;
                }
                Claim::Claimed { slot, claim } => {
                    let started = self.start_service(&slot, req).await;
                    if let Err(err) = started {
                        return Err(self.fail(&slot, claim, err).await);
                    }
                    break (slot, claim);
                }
            }
        };
        timer.done(StartStep::Claim);

        if let Some(claimed) = claimed
            && let Some(status) = self.claimed_status(&slot, claim)
        {
            let _ = claimed.send(status);
        }
        self.start(&slot, claim, req, timer).await
    }

    /// Stops whatever a failed container left in `slot`, then starts `req`'s
    /// service there, if it has one. The caller holds `ops`.
    async fn start_service(
        &self,
        slot: &str,
        req: &ProvisionRequest,
    ) -> Result<(), ContainerError> {
        let container_id = &req.container_id;
        tracing::info!("Provisioning container {container_id} in {slot}");
        self.runner.stop(slot).await?;
        let Some(service) = &req.service else {
            return Ok(());
        };
        let secret = req.host_secret.derive_service_secret(service.name());
        let start = ServiceStart {
            slot,
            home: ServiceHome::Container(container_id),
            service,
            secret: &secret,
        };
        self.runner.start_service(start).await?;
        self.set_service_running(slot, true);
        Ok(())
    }

    /// Boots the container `claim` put in `slot` while it waits
    /// for its data disk, then opens the disk as the container's home and
    /// brings it in. Its status gets the steps `timer` timed once the start
    /// ends.
    async fn start(
        &self,
        slot: &str,
        claim: u64,
        req: &ProvisionRequest,
        mut timer: StartTimer,
    ) -> Result<ContainerStatus, ContainerError> {
        // The boot always runs to its end, so that it never leaves its
        // instance volume half-made, and the wait ends with it if it fails.
        let booted = {
            let mut boot = pin!(self.boot(slot, claim, req, &mut timer));
            let mut wait = pin!(self.wait_for_disk(slot, claim, req));
            let mut found = None;
            let booted = loop {
                tokio::select! {
                    booted = &mut boot => break booted,
                    disk = &mut wait, if found.is_none() => found = Some(disk),
                }
            };
            match booted {
                Ok(new) => match found {
                    Some(disk) => disk,
                    None => wait.await,
                }
                .map(|disk| (new, disk)),
                Err(err) => Err(err),
            }
        };
        timer.done(StartStep::Disk);

        let _ops = self.ops.lock().await;
        timer.done(StartStep::Queue);
        let started = match booted {
            Ok(_) if !self.holds(slot, claim) =>
                Err(ContainerError::Slept(req.container_id)),
            Ok((new, disk)) => {
                self.set_state(slot, ContainerState::Starting);
                if let DataDisk::Blank(_) = disk {
                    self.with_container(slot, |container| {
                        container.formatted = true
                    });
                }
                self.bring_home(slot, req, &disk, new, &mut timer).await
            }
            Err(err) => Err(err),
        };
        self.set_steps(slot, claim, timer.steps);
        if let Err(err) = started {
            return Err(self.fail(slot, claim, err).await);
        }
        self.set_owner(slot, req.owner);
        let status = self.set_state(slot, ContainerState::Running);
        let (container_id, steps) = (&req.container_id, &status.start_steps);
        tracing::info!("Container {container_id} runs in {slot}: {steps}");
        Ok(status)
    }

    /// Boots the container `claim` put in `slot` as far as it
    /// boots without its home, on its instance volume, made first unless the
    /// host has it, timing each step, failed or not, with `timer`. Returns
    /// the volume if made, to be placed once the home opens.
    async fn boot(
        &self,
        slot: &str,
        claim: u64,
        req: &ProvisionRequest,
        timer: &mut StartTimer,
    ) -> Result<Option<NewVolume>, ContainerError> {
        let root = async {
            let new = self.runner.make_root(req).await?;
            let ops = self.ops.lock().await;
            if !self.holds(slot, claim) {
                return Err(ContainerError::Slept(req.container_id));
            }
            let new = self.runner.open_root(slot, req, new).await?;
            Ok((ops, new))
        };
        let root = root.await;
        timer.done(StartStep::Root);
        let (_ops, new) = root?;

        let started = self.runner.start_container(slot).await;
        timer.done(StartStep::Container);
        started.map(|()| new)
    }

    /// Brings the home of the container in `slot`, its data disk `disk`, into
    /// its booted container, placing `new`, and waits for its desktop,
    /// timing each step, failed or not, with `timer`.
    async fn bring_home(
        &self,
        slot: &str,
        req: &ProvisionRequest,
        disk: &DataDisk,
        new: Option<NewVolume>,
        timer: &mut StartTimer,
    ) -> Result<(), ContainerError> {
        let home = self.runner.bring_home(slot, req, disk, new).await;
        timer.done(StartStep::Home);
        home?;

        let desktop = self.runner.wait_for_desktop(slot).await;
        timer.done(StartStep::Desktop);
        desktop
    }

    /// Waits until the data disk of `req`'s container, which `claim` put in
    /// `slot`, is attached, for at most [`DATA_DISK_TIMEOUT`], unless the
    /// container sleeps first, and returns it. A failed look-up in the cloud
    /// says nothing yet, so the wait goes on.
    async fn wait_for_disk(
        &self,
        slot: &str,
        claim: u64,
        req: &ProvisionRequest,
    ) -> Result<DataDisk, ContainerError> {
        let id = &req.data_disk_id;
        let waited = Instant::now();
        loop {
            if !self.holds(slot, claim) {
                return Err(ContainerError::Slept(req.container_id));
            }
            let poll = match self.runner.find_data_disk(id).await {
                Ok(Some(disk)) => return Ok(disk),
                Ok(None) if waited.elapsed() < DATA_DISK_EARLY =>
                    DATA_DISK_POLL_EARLY,
                Ok(None) => DATA_DISK_POLL,
                Err(ContainerError::DiskLookup(e)) => {
                    tracing::warn!("Data disk {id}: {e:#}");
                    DATA_DISK_POLL
                }
                Err(e) => return Err(e),
            };
            if waited.elapsed() >= DATA_DISK_TIMEOUT {
                let minutes = DATA_DISK_TIMEOUT.as_secs() / 60;
                let err =
                    anyhow!("Data disk {id} not attached in {minutes} min");
                return Err(err.into());
            }
            tokio::time::sleep(poll).await;
        }
    }

    /// Stops whatever `claim` started in `slot`, so that no key outlives
    /// it, and marks its container failed, to show why, unless it slept first.
    /// The caller holds `ops`. Returns `err`.
    async fn fail(
        &self,
        slot: &str,
        claim: u64,
        err: ContainerError,
    ) -> ContainerError {
        if !self.holds(slot, claim) {
            return err;
        }
        tracing::warn!("Container in {slot} failed to start: {err:#}");
        let message = match self.runner.stop(slot).await {
            Ok(()) => format!("{err:#}"),
            Err(stop_err) =>
                format!("{err:#}, then failed to stop: {stop_err:#}"),
        };
        self.set_service_running(slot, false);
        self.set_state(slot, ContainerState::Failed { message });
        err
    }

    /// What provisioning `req`'s ids would do with their data disk, or why
    /// it would refuse them, before it opens anything. A disk this wake
    /// formatted is `Blank` still, which it was when this wake found it.
    pub async fn data_disk(
        &self,
        req: &ProvisionKeyRequest,
    ) -> Result<DataDiskState, ContainerError> {
        let _ops = self.ops.lock().await;
        let (running, formatted) = {
            let slots = self.slots.lock().unwrap();
            self.check_live(&req.container_id)?;
            let ids = (&req.container_id, &req.instance_id, &req.data_disk_id);
            let slot = &slots[find_slot(&slots, ids)?];
            slot.container.as_ref().map_or((false, false), |t| {
                (t.status.state == ContainerState::Running, t.formatted)
            })
        };
        if formatted {
            return Ok(DataDiskState::Blank);
        }
        match self.runner.data_disk(&req.data_disk_id).await? {
            DataDiskState::Existing => Ok(DataDiskState::Existing),
            _ if running => Err(runner::detached(&req.data_disk_id)),
            data_disk => Ok(data_disk),
        }
    }

    /// Takes the control plane's word that it attaches data disk `id` at
    /// `lun`, by which a container waiting for the disk finds it sooner.
    pub fn tell_data_disk_lun(&self, id: &DataDiskId, lun: u32) {
        self.runner.tell_data_disk_lun(id, lun);
    }

    /// Stops a container's service and the container, and closes its volumes,
    /// which frees its slot. A container still waiting for its data disk
    /// stops waiting.
    pub async fn sleep(
        &self,
        container_id: &ContainerId,
    ) -> Result<(), ContainerError> {
        let _ops = self.ops.lock().await;
        let slot = self
            .find(container_id, |container| container.status.slot.clone())
            .ok_or(ContainerError::NotFound(*container_id))?;

        self.slept.remember(*container_id);
        if let Err(e) = self.runner.stop(&slot).await {
            let message = format!("Failed to sleep: {e:#}");
            self.set_state(&slot, ContainerState::Failed { message });
            return Err(e.into());
        }
        tracing::info!("Container {container_id} sleeps");
        self.free(&slot);
        Ok(())
    }

    /// Sleeps every container, for shutdown, after which nothing is claimed:
    /// so no provisioning still in progress takes a slot again.
    pub async fn sleep_all(&self) {
        let container_ids = {
            let slots = self.slots.lock().unwrap();
            self.shutting_down.store(true, Ordering::Relaxed);
            slots
                .iter()
                .filter_map(|slot| slot.container.as_ref())
                .map(|container| container.status.container_id)
                .collect::<Vec<_>>()
        };
        for container_id in container_ids {
            if let Err(e) = self.sleep(&container_id).await {
                tracing::error!(
                    "Container {container_id} did not sleep: {e:#}"
                );
            }
        }
    }

    /// Holds the lock that provisioning takes, as a long provision does.
    #[cfg(test)]
    pub(crate) async fn hold_ops(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.ops.lock().await
    }

    /// The fake host's runner, whose disks a test attaches.
    #[cfg(test)]
    pub(crate) fn fake_runner(&self) -> &runner::FakeRunner {
        match self.runner.as_ref() {
            Runner::Fake(fake) => fake,
            Runner::Systemd(_) => unreachable!("Tests run fake hosts"),
        }
    }

    /// Every container on the host, as [`Self::status`] gives each.
    pub async fn list(&self) -> Vec<ContainerStatus> {
        let containers = self
            .slots
            .lock()
            .unwrap()
            .iter()
            .filter_map(|slot| slot.container.as_ref())
            .map(|container| container.status.clone())
            .collect::<Vec<_>>();
        let mut checked = Vec::with_capacity(containers.len());
        for container in containers {
            checked.push(self.check(container).await);
        }
        checked
    }

    /// The container, with whether its service runs. A running container whose
    /// container has stopped is marked failed.
    pub async fn status(
        &self,
        container_id: &ContainerId,
    ) -> Option<ContainerStatus> {
        let container =
            self.find(container_id, |container| container.status.clone())?;
        Some(self.check(container).await)
    }

    /// Who opens the container's desktop, once it has run.
    pub fn owner(&self, container_id: &ContainerId) -> Option<UserPk> {
        self.find(container_id, |container| container.owner)
            .flatten()
    }

    /// Calls `f` with container `container_id`, if the host has it.
    fn find<T>(
        &self,
        container_id: &ContainerId,
        f: impl FnOnce(&Container) -> T,
    ) -> Option<T> {
        let slots = self.slots.lock().unwrap();
        slots
            .iter()
            .filter_map(|slot| slot.container.as_ref())
            .find(|container| container.status.container_id == *container_id)
            .map(f)
    }

    /// `container` with whether its service runs, and marked failed if it runs
    /// but its container has stopped.
    async fn check(&self, mut container: ContainerStatus) -> ContainerStatus {
        let slot = &container.slot;
        if container.state == ContainerState::Running {
            match self.runner.is_running(slot).await {
                Ok(true) => (),
                Ok(false) => {
                    let failed = ContainerState::Failed {
                        message: "Container stopped".to_owned(),
                    };
                    if let Some(updated) = self.fail_running(&container, failed)
                    {
                        container = updated;
                    }
                }
                Err(e) => tracing::warn!(
                    "Failed to check the container in {slot}: {e:#}"
                ),
            }
        }
        if let Some(service) = &mut container.service {
            let slot = &container.slot;
            match self.runner.service_running(slot, &service.name).await {
                Ok(running) => service.running = running,
                Err(e) => tracing::warn!(
                    "Failed to check the service in {slot}: {e:#}"
                ),
            }
        }
        container
    }

    /// Claims the slot `req`'s container gets, waiting for its data disk,
    /// unless the container runs or provisions already.
    fn claim_slot(
        &self,
        req: &ProvisionRequest,
    ) -> Result<Claim, ContainerError> {
        let asked = Asked {
            host_secret: sha256::digest(req.host_secret.expose_secret()),
            service: req.service.clone(),
            expect_existing: req.expect_existing,
        };
        let mut slots = self.slots.lock().unwrap();
        self.check_live(&req.container_id)?;
        let ids = (&req.container_id, &req.instance_id, &req.data_disk_id);
        let index = find_slot(&slots, ids)?;
        let slot = &mut slots[index];
        if let Some(container) = &slot.container {
            let status = container.status.clone();
            match &status.state {
                ContainerState::Running =>
                    return Ok(Claim::Running {
                        status,
                        service: container.asked.service.clone(),
                        formatted: container.formatted,
                    }),
                ContainerState::WaitingForDisk | ContainerState::Starting => {
                    let same = container.asked == asked;
                    return Ok(Claim::InFlight { status, same });
                }
                // It failed, so it starts again where it was, its disk as
                // this wake left it.
                ContainerState::Failed { .. } => (),
            }
        }
        let formatted = slot.container.as_ref().is_some_and(|t| t.formatted);

        let claim = self.claims.fetch_add(1, Ordering::Relaxed);
        let service = req.service.as_ref().map(|service| ServiceStatus {
            name: service.name().to_owned(),
            running: false,
        });
        let status = ContainerStatus {
            container_id: req.container_id,
            instance_id: req.instance_id,
            data_disk_id: req.data_disk_id,
            slot: slot.name.clone(),
            service,
            state: ContainerState::WaitingForDisk,
            since: now_ms(),
            start_steps: StartSteps::default(),
        };
        slot.container = Some(Container {
            status,
            owner: None,
            claim,
            asked,
            formatted,
        });
        self.changed.send_replace(());
        Ok(Claim::Claimed {
            slot: slot.name.clone(),
            claim,
        })
    }

    /// Refuses a container slept before, and every container once hostd shuts
    /// down. The caller holds the `slots` lock, under which hostd starts to
    /// shut down.
    fn check_live(
        &self,
        container_id: &ContainerId,
    ) -> Result<(), ContainerError> {
        if self.shutting_down.load(Ordering::Relaxed) {
            return Err(ContainerError::ShuttingDown);
        }
        if self.slept.contains(container_id) {
            return Err(ContainerError::Slept(*container_id));
        }
        Ok(())
    }

    /// The status of the container `claim` put in `slot`, unless it has slept.
    fn claimed_status(
        &self,
        slot: &str,
        claim: u64,
    ) -> Option<ContainerStatus> {
        self.with_container(slot, |container| {
            (container.claim == claim).then(|| container.status.clone())
        })
        .flatten()
    }

    /// Whether the container `claim` put in `slot` is still there, or has
    /// slept.
    fn holds(&self, slot: &str, claim: u64) -> bool {
        self.with_container(slot, |container| container.claim == claim)
            .unwrap_or(false)
    }

    /// Sets the state of the container in `slot` and returns its status.
    fn set_state(&self, slot: &str, state: ContainerState) -> ContainerStatus {
        let status = self
            .with_container(slot, |container| {
                container.status.state = state;
                container.status.since = now_ms();
                container.status.clone()
            })
            .expect("Only called for occupied slots");
        self.changed.send_replace(());
        status
    }

    /// Sets the start steps of the container `claim` put in `slot`, unless it
    /// has slept.
    fn set_steps(&self, slot: &str, claim: u64, steps: StartSteps) {
        self.with_container(slot, |container| {
            if container.claim == claim {
                container.status.start_steps = steps;
            }
        });
    }

    /// Records whether the service of the container in `slot` runs.
    fn set_service_running(&self, slot: &str, running: bool) {
        self.with_container(slot, |container| {
            if let Some(service) = &mut container.status.service {
                service.running = running;
            }
        });
    }

    fn set_owner(&self, slot: &str, owner: UserPk) {
        self.with_container(slot, |container| container.owner = Some(owner));
    }

    /// Sets the state of `running`, if it still runs in its slot.
    fn fail_running(
        &self,
        running: &ContainerStatus,
        state: ContainerState,
    ) -> Option<ContainerStatus> {
        let status = self
            .with_container(&running.slot, |container| {
                let still_running = container.status.container_id
                    == running.container_id
                    && container.status.state == ContainerState::Running
                    && container.status.since == running.since;
                still_running.then(|| {
                    container.status.state = state;
                    container.status.since = now_ms();
                    container.status.clone()
                })
            })
            .flatten()?;
        self.changed.send_replace(());
        Some(status)
    }

    fn free(&self, slot: &str) {
        let mut slots = self.slots.lock().unwrap();
        if let Some(slot) = slots.iter_mut().find(|s| s.name == slot) {
            slot.container = None;
        }
        self.changed.send_replace(());
    }

    /// Calls `f` with the container in `slot`, if there is one.
    fn with_container<T>(
        &self,
        slot: &str,
        f: impl FnOnce(&mut Container) -> T,
    ) -> Option<T> {
        let mut slots = self.slots.lock().unwrap();
        let slot = slots.iter_mut().find(|s| s.name == slot)?;
        slot.container.as_mut().map(f)
    }
}

/// The index of the slot a container with these ids (container, instance and
/// data disk) has or gets: its own, or else a free one. Refuses ids another
/// container here uses, and a container here with other ids.
fn find_slot(
    slots: &[Slot],
    (container_id, instance_id, data_disk_id): (
        &ContainerId,
        &InstanceId,
        &DataDiskId,
    ),
) -> Result<usize, ContainerError> {
    for (index, slot) in slots.iter().enumerate() {
        let Some(container) = &slot.container else {
            continue;
        };
        let container = &container.status;
        let same_instance = container.instance_id == *instance_id;
        let same_disk = container.data_disk_id == *data_disk_id;
        if container.container_id != *container_id {
            if same_instance || same_disk {
                return Err(ContainerError::Conflict(format!(
                    "Container {} uses this instance or data disk",
                    container.container_id
                )));
            }
            continue;
        }

        if !(same_instance && same_disk) {
            return Err(ContainerError::Conflict(format!(
                "Container {container_id} is here with another instance or \
                 data disk; sleep it first",
            )));
        }
        return Ok(index);
    }

    slots
        .iter()
        .position(|slot| slot.container.is_none())
        .ok_or(ContainerError::NoFreeSlot)
}

impl<I: PartialEq> Slept<I> {
    pub fn contains(&self, id: &I) -> bool {
        self.0.lock().unwrap().contains(id)
    }

    /// Adds `id`, in place of the earliest if it holds [`MAX_SLEPT`].
    pub fn remember(&self, id: I) {
        let mut slept = self.0.lock().unwrap();
        if slept.len() == MAX_SLEPT {
            slept.pop_front();
        }
        slept.push_back(id);
    }
}

impl<I> Default for Slept<I> {
    fn default() -> Self {
        Self(Mutex::new(VecDeque::new()))
    }
}

pub(crate) fn now_ms() -> u64 {
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH);
    since_epoch.map_or(0, |d| d.as_millis() as u64)
}

/// Times a container's start, from its request, step by step.
struct StartTimer {
    last: Instant,
    steps: StartSteps,
}

impl StartTimer {
    fn new() -> Self {
        Self {
            last: Instant::now(),
            steps: StartSteps::default(),
        }
    }

    /// Ends `step`, which began when the step before it ended.
    fn done(&mut self, step: StartStep) {
        let now = Instant::now();
        let ms = (now - self.last).as_millis() as u64;
        self.steps.0.push(StepTime { step, ms });
        self.last = now;
    }
}

#[cfg(test)]
mod test {
    use std::{net::Ipv4Addr, path::Path, sync::Arc};

    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        hostd_api::ContainerService,
        ids::{DataDiskId, InstanceId},
        keys::RootSecret,
    };
    use lexe_tokio::task::LxTask;
    use secrecy::{ExposeSecret, Secret};

    use super::*;
    use crate::{
        runner::FakeRunner,
        services::{self, ChildServices},
    };

    fn containers(slots: &[&str]) -> Containers {
        let slots = slots.iter().map(|s| s.to_string()).collect();
        Containers::new(slots, Arc::new(Runner::Fake(FakeRunner::default())))
    }

    /// A host with one slot and one service, `probe`, which writes what it
    /// gets into `out`.
    fn containers_with_probe(out: &Path) -> Containers {
        let commands =
            [("probe".to_owned(), services::test::probe(out, false))];
        let localhost = Ipv4Addr::LOCALHOST.into();
        let services = ChildServices::new(commands.into(), localhost).unwrap();
        let runner = Arc::new(Runner::Fake(FakeRunner::new(services).unwrap()));
        Containers::new(vec!["slot1".to_owned()], runner)
    }

    /// `req`, with service `name`.
    fn with_service(req: ProvisionRequest, name: &str) -> ProvisionRequest {
        let service =
            ContainerService::new(name.to_owned(), serde_json::Value::Null);
        ProvisionRequest {
            service: Some(service.unwrap()),
            ..req
        }
    }

    /// Asserts that the host's one container failed, saying `why`.
    async fn assert_failed(containers: &Containers, why: &str) {
        let [container] = containers.list().await.try_into().unwrap();
        let ContainerState::Failed { message } = container.state else {
            panic!("{container:?} did not fail");
        };
        assert!(message.contains(why), "{message}");
    }

    /// What stopped in the fake host's slots, in order.
    fn stopped(containers: &Containers) -> Vec<String> {
        let Runner::Fake(fake) = containers.runner.as_ref() else {
            unreachable!("A fake host");
        };
        std::mem::take(&mut fake.stopped.lock().unwrap())
    }

    /// Whether the container in the fake host's `slot1` runs.
    async fn running(containers: &Containers) -> bool {
        containers.runner.is_running("slot1").await.unwrap()
    }

    /// Provisions `req`, waiting for its desktop.
    async fn provision(
        containers: &Containers,
        req: &ProvisionRequest,
    ) -> Result<ContainerStatus, ContainerError> {
        containers.provision(req, oneshot::channel().0).await
    }

    /// Container `n`'s desktop's next wake: a new container, on the same
    /// instance and data disk as [`request`]'s.
    fn rewoken(n: u8, root_secret: u8) -> ProvisionRequest {
        ProvisionRequest {
            container_id: ContainerId::from_array([n | 0x80; 16]),
            ..request(n, root_secret)
        }
    }

    /// Container `n`'s request, with its own instance and data disk.
    fn request(n: u8, root_secret: u8) -> ProvisionRequest {
        ProvisionRequest::new(
            ContainerId::from_array([n; 16]),
            InstanceId::from_array([n; 16]),
            DataDiskId::from_array([n; 16]),
            &RootSecret::new(Secret::new([root_secret; 32])),
        )
    }

    #[tokio::test]
    async fn provision_is_idempotent_and_checks_the_root_secret() {
        let containers = containers(&["slot1", "slot2"]);
        let status = provision(&containers, &request(1, 1)).await.unwrap();
        assert_eq!(status.slot, "slot1");
        assert_eq!(status.state, ContainerState::Running);

        let again = provision(&containers, &request(1, 1)).await.unwrap();
        assert_eq!(again, status);
        let err = provision(&containers, &request(1, 2)).await.unwrap_err();
        assert!(matches!(err, ContainerError::WrongRootSecret), "{err}");
        assert_eq!(containers.list().await, [status]);
    }

    #[tokio::test]
    async fn containers_get_their_own_slot_and_disk() {
        let containers = containers(&["slot1", "slot2"]);
        provision(&containers, &request(1, 1)).await.unwrap();

        // Another container on the first one's data disk.
        let mut req = request(2, 2);
        req.data_disk_id = DataDiskId::from_array([1; 16]);
        let err = provision(&containers, &req).await.unwrap_err();
        assert!(matches!(err, ContainerError::Conflict(_)), "{err}");
        // The first one with another instance.
        let mut req = request(1, 1);
        req.instance_id = InstanceId::from_array([9; 16]);
        let err = provision(&containers, &req).await.unwrap_err();
        assert!(matches!(err, ContainerError::Conflict(_)), "{err}");

        let second = provision(&containers, &request(2, 2)).await.unwrap();
        assert_eq!(second.slot, "slot2");
        let err = provision(&containers, &request(3, 3)).await.unwrap_err();
        assert!(matches!(err, ContainerError::NoFreeSlot), "{err}");
    }

    #[tokio::test]
    async fn a_disk_expected_to_exist_is_never_made() {
        let containers = containers(&["slot1"]);
        let mut req = request(1, 1);
        req.expect_existing = true;
        let err = provision(&containers, &req).await.unwrap_err();
        assert!(matches!(err, ContainerError::Conflict(_)), "{err}");
        assert_failed(&containers, "is blank").await;

        // Once made, it is found at the next wake.
        req.expect_existing = false;
        provision(&containers, &req).await.unwrap();
        containers.sleep(&req.container_id).await.unwrap();
        let req = ProvisionRequest {
            expect_existing: true,
            ..rewoken(1, 1)
        };
        provision(&containers, &req).await.unwrap();
    }

    #[tokio::test]
    async fn sleep_frees_the_slot_and_wake_needs_the_same_secret() {
        let containers = containers(&["slot1"]);
        provision(&containers, &request(1, 1)).await.unwrap();
        let container_id = ContainerId::from_array([1; 16]);
        containers.sleep(&container_id).await.unwrap();
        assert_eq!(containers.list().await, []);
        let err = containers.sleep(&container_id).await.unwrap_err();
        assert!(matches!(err, ContainerError::NotFound(_)), "{err}");

        // At the next wake, a wrong root secret fails the container, which
        // starts again where it was with the right one. The instance volume
        // the host has already shows it, before the container boots.
        let err = provision(&containers, &rewoken(1, 2)).await.unwrap_err();
        assert!(matches!(err, ContainerError::WrongRootSecret), "{err}");
        assert_failed(&containers, "Wrong root secret").await;
        let steps = containers.list().await.remove(0).start_steps.0;
        let steps = steps.iter().map(|t| t.step).collect::<Vec<_>>();
        let unbooted = [
            StartStep::Claim,
            StartStep::Root,
            StartStep::Disk,
            StartStep::Queue,
        ];
        assert_eq!(steps, unbooted);
        assert!(!running(&containers).await);
        let status = provision(&containers, &rewoken(1, 1)).await.unwrap();
        assert_eq!(status.state, ContainerState::Running);

        containers.sleep_all().await;
        assert_eq!(containers.list().await, []);
    }

    /// A container's service starts with it, with the secret its host secret
    /// derives for it, and stops before its container as it sleeps.
    #[tokio::test]
    async fn services_start_with_their_container_and_stop_first() {
        let out = tempfile::tempdir().unwrap();
        let containers = containers_with_probe(out.path());
        let req = with_service(request(1, 1), "probe");
        let status = provision(&containers, &req).await.unwrap();
        let running = ServiceStatus {
            name: "probe".to_owned(),
            running: true,
        };
        assert_eq!(status.service, Some(running.clone()));

        let (secret, _, env) = services::test::probed(out.path()).await;
        let expected = req.host_secret.derive_service_secret("probe");
        assert_eq!(secret, lexe_hex::hex::encode(expected.expose_secret()));
        assert_eq!(env[1..3], ["slot1", &req.container_id.to_string()]);
        assert_eq!(containers.list().await[0].service, Some(running));

        // Provisioning stopped whatever the slot held first.
        assert_eq!(stopped(&containers), ["service slot1", "container slot1"]);
        containers.sleep(&req.container_id).await.unwrap();
        assert_eq!(stopped(&containers), ["service slot1", "container slot1"]);
    }

    /// A container that fails to start stops its service, which started first.
    #[tokio::test]
    async fn a_failed_container_stops_its_service() {
        let out = tempfile::tempdir().unwrap();
        let containers = containers_with_probe(out.path());
        provision(&containers, &request(1, 1)).await.unwrap();
        containers
            .sleep(&ContainerId::from_array([1; 16]))
            .await
            .unwrap();
        stopped(&containers);

        let req = with_service(rewoken(1, 2), "probe");
        let err = provision(&containers, &req).await.unwrap_err();
        assert!(matches!(err, ContainerError::WrongRootSecret), "{err}");
        let stops = ["service slot1", "container slot1"];
        assert_eq!(stopped(&containers), [stops, stops].concat());
    }

    /// A service the host doesn't have is refused before anything starts.
    #[tokio::test]
    async fn unknown_services_are_refused() {
        let out = tempfile::tempdir().unwrap();
        let containers = containers_with_probe(out.path());
        let req = with_service(request(1, 1), "other");
        let err = provision(&containers, &req).await.unwrap_err();
        assert!(matches!(err, ContainerError::UnknownService(_)), "{err}");
        assert_eq!(containers.list().await, []);
        assert_eq!(stopped(&containers), Vec::<String>::new());
    }

    /// Provisions `req` in the background, and waits for its claim.
    async fn provision_claimed(
        containers: &Arc<Containers>,
        req: ProvisionRequest,
    ) -> (
        ContainerStatus,
        LxTask<Result<ContainerStatus, ContainerError>>,
    ) {
        let (claimed_tx, claimed_rx) = oneshot::channel();
        let task = LxTask::spawn("provision", {
            let containers = containers.clone();
            async move { containers.provision(&req, claimed_tx).await }
        });
        (claimed_rx.await.unwrap(), task)
    }

    /// A container whose data disk isn't attached yet has its slot and its
    /// service at once, and starts once the disk arrives.
    #[tokio::test]
    async fn services_start_before_the_disk_arrives() {
        let out = tempfile::tempdir().unwrap();
        let containers = Arc::new(containers_with_probe(out.path()));
        containers.fake_runner().detach_all();
        let req = with_service(request(1, 1), "probe");
        let id = req.data_disk_id;
        let container_id = req.container_id;

        let (claimed, task) = provision_claimed(&containers, req).await;
        assert_eq!(claimed.state, ContainerState::WaitingForDisk);
        let running = ServiceStatus {
            name: "probe".to_owned(),
            running: true,
        };
        assert_eq!(claimed.service, Some(running.clone()));
        services::test::probed(out.path()).await;
        let status = containers.status(&container_id).await.unwrap();
        assert_eq!(status.state, ContainerState::WaitingForDisk);
        assert!(containers.owner(&container_id).is_none());

        containers.fake_runner().attach(id);
        let status = task.await.unwrap().unwrap();
        assert_eq!(status.state, ContainerState::Running);
        assert_eq!(status.service, Some(running));
        assert!(containers.owner(&container_id).is_some());
    }

    /// A blank disk arriving for a request that expects one with data fails
    /// the container, and stops its service.
    #[tokio::test]
    async fn a_blank_disk_fails_a_container_that_expects_data() {
        let out = tempfile::tempdir().unwrap();
        let containers = Arc::new(containers_with_probe(out.path()));
        containers.fake_runner().detach_all();
        let req = ProvisionRequest {
            expect_existing: true,
            ..with_service(request(1, 1), "probe")
        };
        let id = req.data_disk_id;
        let (_, task) = provision_claimed(&containers, req).await;
        services::test::probed(out.path()).await;
        stopped(&containers);

        assert!(running(&containers).await);
        containers.fake_runner().attach(id);
        let err = task.await.unwrap().unwrap_err();
        assert!(matches!(err, ContainerError::Conflict(_)), "{err}");
        assert_failed(&containers, "is blank").await;
        assert_eq!(stopped(&containers), ["service slot1", "container slot1"]);
        let status = containers.list().await.remove(0);
        assert_eq!(status.service.map(|s| s.running), Some(false));
        assert!(!running(&containers).await);
        // Refused before it was formatted.
        let disk = containers.runner.data_disk(&id).await.unwrap();
        assert_eq!(disk, DataDiskState::Blank);
    }

    /// A container put to sleep while it waits for its disk stops waiting, and
    /// its service stops.
    #[tokio::test]
    async fn sleep_ends_the_wait_for_the_disk() {
        let out = tempfile::tempdir().unwrap();
        let containers = Arc::new(containers_with_probe(out.path()));
        containers.fake_runner().detach_all();
        let req = with_service(request(1, 1), "probe");
        let container_id = req.container_id;
        let (_, task) = provision_claimed(&containers, req).await;
        stopped(&containers);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(running(&containers).await);

        containers.sleep(&container_id).await.unwrap();
        assert_eq!(stopped(&containers), ["service slot1", "container slot1"]);
        assert!(!running(&containers).await);
        let err = task.await.unwrap().unwrap_err();
        assert!(matches!(err, ContainerError::Slept(_)), "{err}");
        assert_eq!(containers.list().await, []);
        // Nothing of the attempt is left to stop.
        assert_eq!(stopped(&containers), Vec::<String>::new());
    }

    /// The file of `req`'s instance volume once placed, and while it is made.
    fn instance_files(req: &ProvisionRequest) -> (String, String) {
        let (id, container_id) = (&req.instance_id, &req.container_id);
        (format!("{id}.img"), format!("{id}.{container_id}.new"))
    }

    /// A container boots while it waits for its data disk, on its
    /// instance volume, made first unless the host has it already, and
    /// placed only once the home opens.
    #[tokio::test(start_paused = true)]
    async fn the_container_boots_while_the_disk_is_awaited() {
        let containers = Arc::new(containers(&["slot1"]));
        let fake = containers.fake_runner();
        fake.detach_all();
        let req = request(1, 1);
        let (placed, new) = instance_files(&req);
        let (id, container_id) = (req.data_disk_id, req.container_id);
        let (_, task) = provision_claimed(&containers, req).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(running(&containers).await);
        let status = containers.status(&container_id).await.unwrap();
        assert_eq!(status.state, ContainerState::WaitingForDisk);
        assert_eq!(fake.instance_files(), [new]);
        fake.attach(id);
        task.await.unwrap().unwrap();
        assert_eq!(fake.instance_files(), [placed.as_str()]);

        // The instance's next wake on the host boots on the same one.
        containers.sleep(&container_id).await.unwrap();
        fake.detach_all();
        let (_, task) = provision_claimed(&containers, rewoken(1, 1)).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(running(&containers).await);
        assert_eq!(fake.instance_files(), [placed.as_str()]);
        fake.attach(id);
        task.await.unwrap().unwrap();
        assert_eq!(fake.instance_files(), [placed.as_str()]);
    }

    /// An instance volume made for a start that fails, or ends as its container
    /// sleeps, is deleted, and the container booted on it stopped: a wrong
    /// root secret, which only the data disk shows, leaves none for a later
    /// wake to open.
    #[tokio::test(start_paused = true)]
    async fn a_start_that_ends_early_leaves_no_instance_volume() {
        let containers = Arc::new(containers(&["slot1"]));
        let fake = containers.fake_runner();
        let req = request(1, 1);
        provision(&containers, &req).await.unwrap();
        containers.sleep(&req.container_id).await.unwrap();

        // The data disk's next wake, on an instance new to the host, makes
        // its instance volume only with the right root secret.
        let instance_id = InstanceId::from_array([9; 16]);
        let wrong = ProvisionRequest {
            instance_id,
            ..rewoken(1, 2)
        };
        let err = provision(&containers, &wrong).await.unwrap_err();
        assert!(matches!(err, ContainerError::WrongRootSecret), "{err}");
        assert!(!running(&containers).await);
        let (placed, _) = instance_files(&req);
        assert_eq!(fake.instance_files(), [placed.as_str()]);
        let right = ProvisionRequest {
            instance_id,
            ..rewoken(1, 1)
        };
        provision(&containers, &right).await.unwrap();
        let (right_placed, _) = instance_files(&right);
        assert_eq!(fake.instance_files(), [placed, right_placed]);
        containers.sleep(&right.container_id).await.unwrap();
        let made = fake.instance_files();

        // A new container whose disk is blank, but should have data.
        let blank = ProvisionRequest {
            expect_existing: true,
            ..request(2, 2)
        };
        let err = provision(&containers, &blank).await.unwrap_err();
        assert!(matches!(err, ContainerError::Conflict(_)), "{err}");
        assert!(!running(&containers).await);
        assert_eq!(fake.instance_files(), made);
        containers.sleep(&blank.container_id).await.unwrap();

        // A new container slept while it waits for its disk.
        fake.detach_all();
        let req = request(3, 3);
        let (_, new) = instance_files(&req);
        let container_id = req.container_id;
        let (_, task) = provision_claimed(&containers, req).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(fake.instance_files().contains(&new));
        assert!(running(&containers).await);
        containers.sleep(&container_id).await.unwrap();
        let err = task.await.unwrap().unwrap_err();
        assert!(matches!(err, ContainerError::Slept(_)), "{err}");
        assert!(!running(&containers).await);
        assert_eq!(fake.instance_files(), made);
    }

    /// A container that fails to boot leaves no instance volume made for it,
    /// and one whose desktop fails after its home opened keeps it; neither
    /// is left running.
    #[tokio::test(start_paused = true)]
    async fn a_failed_boot_or_desktop_leaves_nothing_running() {
        let containers = containers(&["slot1"]);
        let fake = containers.fake_runner();
        let req = request(1, 1);
        let (placed, _) = instance_files(&req);

        *fake.fail_at.lock().unwrap() = Some(StartStep::Container);
        let err = provision(&containers, &req).await.unwrap_err();
        assert!(matches!(err, ContainerError::Failed(_)), "{err}");
        assert_failed(&containers, "Failed at container").await;
        assert!(!running(&containers).await);
        assert!(fake.instance_files().is_empty());

        *fake.fail_at.lock().unwrap() = Some(StartStep::Desktop);
        let err = provision(&containers, &req).await.unwrap_err();
        assert!(matches!(err, ContainerError::Failed(_)), "{err}");
        assert_failed(&containers, "Failed at desktop").await;
        assert!(!running(&containers).await);
        assert_eq!(fake.instance_files(), [placed]);
    }

    /// A disk that never arrives fails its container once its time is up.
    #[tokio::test(start_paused = true)]
    async fn waits_for_the_disk_only_so_long() {
        let containers = containers(&["slot1"]);
        containers.fake_runner().detach_all();
        let err = provision(&containers, &request(1, 1)).await.unwrap_err();
        assert!(matches!(err, ContainerError::Failed(_)), "{err}");
        assert_failed(&containers, "not attached in 10 min").await;
        assert!(!running(&containers).await);
        assert!(containers.fake_runner().instance_files().is_empty());

        // Its status times its start until then.
        let steps = containers.list().await.remove(0).start_steps.0;
        let [claim, root, container, disk, queue] = &steps[..] else {
            panic!("{steps:?}");
        };
        assert_eq!(claim.step, StartStep::Claim);
        assert_eq!(root.step, StartStep::Root);
        assert_eq!(container.step, StartStep::Container);
        assert_eq!(disk.step, StartStep::Disk);
        assert!(disk.ms >= DATA_DISK_TIMEOUT.as_millis() as u64, "{disk:?}");
        assert_eq!(queue.step, StartStep::Queue);
    }

    /// A disk is found a poll after it arrives: a short one while an attach
    /// would end, a longer one after.
    #[tokio::test(start_paused = true)]
    async fn finds_the_disk_a_poll_after_it_arrives() {
        for (after, poll) in [
            (Duration::from_secs(5), DATA_DISK_POLL_EARLY),
            (Duration::from_secs(60), DATA_DISK_POLL),
        ] {
            let containers = Arc::new(containers(&["slot1"]));
            containers.fake_runner().detach_all();
            let req = request(1, 1);
            let id = req.data_disk_id;
            let (_, task) = provision_claimed(&containers, req).await;

            tokio::time::sleep(after).await;
            let attached = Instant::now();
            containers.fake_runner().attach(id);
            task.await.unwrap().unwrap();
            assert!(attached.elapsed() <= poll, "{:?}", attached.elapsed());
        }
    }

    /// A container's status times the steps of its start once it runs. A fake
    /// host's runner takes no time.
    #[tokio::test(start_paused = true)]
    async fn a_start_reports_its_steps() {
        let containers = Arc::new(containers(&["slot1"]));
        containers.fake_runner().detach_all();
        let req = request(1, 1);
        let id = req.data_disk_id;
        let (claimed, task) = provision_claimed(&containers, req).await;
        assert_eq!(claimed.start_steps, StartSteps::default());

        // The disk arrives after 5.05 s and is found at the next poll, at
        // 5.1 s, while another start holds the host until 7.05 s.
        tokio::time::sleep(Duration::from_millis(5050)).await;
        let ops = containers.hold_ops().await;
        containers.fake_runner().attach(id);
        tokio::time::sleep(Duration::from_secs(2)).await;
        drop(ops);
        let status = task.await.unwrap().unwrap();
        let steps = |status: &ContainerStatus| {
            let steps = status.start_steps.0.iter();
            steps.map(|t| (t.step, t.ms)).collect::<Vec<_>>()
        };
        let timed = [
            (StartStep::Claim, 0),
            (StartStep::Root, 0),
            (StartStep::Container, 0),
            (StartStep::Disk, 5100),
            (StartStep::Queue, 1950),
            (StartStep::Home, 0),
            (StartStep::Desktop, 0),
        ];
        assert_eq!(steps(&status), timed);
        assert_eq!(containers.list().await, [status]);
    }

    /// A request for a container that another provisions waits for it to end,
    /// and is told it claimed at once if it has the same host secret.
    #[tokio::test]
    async fn requests_for_a_container_in_flight_wait_for_it() {
        let containers = Arc::new(containers(&["slot1"]));
        containers.fake_runner().detach_all();
        let id = request(1, 1).data_disk_id;
        let (first, first_task) =
            provision_claimed(&containers, request(1, 1)).await;
        let (again, again_task) =
            provision_claimed(&containers, request(1, 1)).await;
        assert_eq!(again, first);

        let (claimed_tx, mut claimed_rx) = oneshot::channel();
        let wrong = LxTask::spawn("provision", {
            let containers = containers.clone();
            async move { containers.provision(&request(1, 2), claimed_tx).await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!wrong.is_finished());
        claimed_rx.try_recv().unwrap_err();

        containers.fake_runner().attach(id);
        let running = first_task.await.unwrap().unwrap();
        assert_eq!(again_task.await.unwrap().unwrap(), running);
        let err = wrong.await.unwrap().unwrap_err();
        assert!(matches!(err, ContainerError::WrongRootSecret), "{err}");
    }

    /// A container put to sleep stays asleep. Neither a request that waited on
    /// its provisioning nor one that crossed its sleep starts it again.
    #[tokio::test]
    async fn slept_containers_never_come_back() {
        let out = tempfile::tempdir().unwrap();
        let containers = Arc::new(containers_with_probe(out.path()));
        containers.fake_runner().detach_all();
        let req = || with_service(request(1, 1), "probe");
        let (_, first) = provision_claimed(&containers, req()).await;
        let waiting = LxTask::spawn("provision", {
            let containers = containers.clone();
            async move { provision(&containers, &req()).await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!waiting.is_finished());
        stopped(&containers);

        containers.sleep(&req().container_id).await.unwrap();
        for task in [first, waiting] {
            let err = task.await.unwrap().unwrap_err();
            assert!(matches!(err, ContainerError::Slept(_)), "{err}");
        }
        let err = provision(&containers, &req()).await.unwrap_err();
        assert!(matches!(err, ContainerError::Slept(_)), "{err}");
        let key = ProvisionKeyRequest {
            container_id: req().container_id,
            instance_id: req().instance_id,
            data_disk_id: req().data_disk_id,
            nonce: lexe_cloud_core::attest::Nonce::new([0; 32]),
        };
        let err = containers.data_disk(&key).await.unwrap_err();
        assert!(matches!(err, ContainerError::Slept(_)), "{err}");

        // Only the sleep stopped anything, and nothing started since.
        assert_eq!(containers.list().await, []);
        assert_eq!(stopped(&containers), ["service slot1", "container slot1"]);
    }

    /// Once hostd shuts down, provisioning in progress takes no slot again,
    /// and nothing new is claimed, so that no service outlives hostd.
    #[tokio::test]
    async fn nothing_is_claimed_once_shutting_down() {
        let out = tempfile::tempdir().unwrap();
        let containers = Arc::new(containers_with_probe(out.path()));
        containers.fake_runner().detach_all();
        let req = || with_service(request(1, 1), "probe");
        let (_, first) = provision_claimed(&containers, req()).await;
        let waiting = LxTask::spawn("provision", {
            let containers = containers.clone();
            async move { provision(&containers, &req()).await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;

        containers.sleep_all().await;
        let err = first.await.unwrap().unwrap_err();
        assert!(matches!(err, ContainerError::Slept(_)), "{err}");
        let err = waiting.await.unwrap().unwrap_err();
        assert!(matches!(err, ContainerError::ShuttingDown), "{err}");
        let err = provision(&containers, &request(2, 2)).await.unwrap_err();
        assert!(matches!(err, ContainerError::ShuttingDown), "{err}");
        assert_eq!(containers.list().await, []);
        let running = containers.runner.service_running("slot1", "probe").await;
        assert!(!running.unwrap());
    }

    /// A service that exits shows as not running in its container's status.
    #[tokio::test]
    async fn a_crashed_service_shows_in_the_status() {
        let commands = [("crash".to_owned(), "exit 3".to_owned())];
        let localhost = Ipv4Addr::LOCALHOST.into();
        let services = ChildServices::new(commands.into(), localhost).unwrap();
        let runner = Arc::new(Runner::Fake(FakeRunner::new(services).unwrap()));
        let containers = Containers::new(vec!["slot1".to_owned()], runner);
        let req = with_service(request(1, 1), "crash");
        provision(&containers, &req).await.unwrap();

        for _ in 0..100 {
            let status = containers.status(&req.container_id).await.unwrap();
            assert_eq!(status.state, ContainerState::Running);
            if !status.service.unwrap().running {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("The service never showed as stopped");
    }

    /// A request for a container that runs must ask for its service, with the
    /// same config. Its owner is then the latest such request's.
    #[tokio::test]
    async fn a_running_container_keeps_its_service() {
        let out = tempfile::tempdir().unwrap();
        let containers = containers_with_probe(out.path());
        let with_config = |config: serde_json::Value| {
            let service = ContainerService::new("probe".to_owned(), config);
            ProvisionRequest {
                service: Some(service.unwrap()),
                ..request(1, 1)
            }
        };
        let req = with_config(serde_json::json!({ "a": 1 }));
        let status = provision(&containers, &req).await.unwrap();
        assert_eq!(containers.owner(&req.container_id), Some(req.owner));

        let other_owner = UserPk::new([9; 32]);
        let again = ProvisionRequest {
            owner: other_owner,
            ..with_config(serde_json::json!({ "a": 1 }))
        };
        assert_eq!(provision(&containers, &again).await.unwrap(), status);
        assert_eq!(containers.owner(&req.container_id), Some(other_owner));

        let others =
            [with_config(serde_json::json!({ "a": 2 })), request(1, 1)];
        for other in others {
            let err = provision(&containers, &other).await.unwrap_err();
            assert!(matches!(err, ContainerError::Conflict(_)), "{err}");
        }
        assert_eq!(containers.owner(&req.container_id), Some(other_owner));
        let listed = containers.list().await.remove(0);
        assert_eq!(listed.service.map(|s| s.name), Some("probe".to_owned()));
    }

    /// A data disk this wake formatted holds nothing a request with
    /// `expect_existing` expects, whether it waited on the provisioning
    /// that formatted it or came after. The next wake's finds it.
    #[tokio::test]
    async fn a_disk_formatted_this_wake_is_not_existing() {
        let containers = Arc::new(containers(&["slot1"]));
        containers.fake_runner().detach_all();
        let expecting = || ProvisionRequest {
            expect_existing: true,
            ..request(1, 1)
        };
        let (_, first) = provision_claimed(&containers, request(1, 1)).await;
        let waiting = LxTask::spawn("provision", {
            let containers = containers.clone();
            async move { provision(&containers, &expecting()).await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;

        containers.fake_runner().attach(request(1, 1).data_disk_id);
        first.await.unwrap().unwrap();
        let err = waiting.await.unwrap().unwrap_err();
        assert!(matches!(err, ContainerError::Conflict(_)), "{err}");
        let err = provision(&containers, &expecting()).await.unwrap_err();
        assert!(matches!(err, ContainerError::Conflict(_)), "{err}");
        provision(&containers, &request(1, 1)).await.unwrap();
        let key = ProvisionKeyRequest {
            container_id: request(1, 1).container_id,
            instance_id: request(1, 1).instance_id,
            data_disk_id: request(1, 1).data_disk_id,
            nonce: lexe_cloud_core::attest::Nonce::new([0; 32]),
        };
        let data_disk = containers.data_disk(&key).await.unwrap();
        assert_eq!(data_disk, DataDiskState::Blank);

        containers.sleep(&request(1, 1).container_id).await.unwrap();
        let next = ProvisionRequest {
            expect_existing: true,
            ..rewoken(1, 1)
        };
        provision(&containers, &next).await.unwrap();
    }
}
