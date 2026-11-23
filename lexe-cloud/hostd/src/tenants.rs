//! The host's tenant slots and the tenants in them. A slot is a container
//! the host declares (`lexe-cloud.tenantSlots`). Provisioning claims a free
//! one for a tenant and starts its tenant service, if it asks for one, then
//! boots its container on its instance volume while it waits for its data
//! disk, and brings the disk in as the container's home.
//! Nothing outlives hostd: it starts with every slot empty, and sleeps every
//! tenant when it stops.

use std::{
    collections::VecDeque,
    pin::pin,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::anyhow;
use lexe_cloud_core::{
    hostd_api::{
        ProvisionRequest, ServiceStatus, StartStep, StartSteps, StepTime,
        TenantService, TenantState, TenantStatus,
    },
    ids::{DataDiskId, InstanceId, TenantId},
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
    services::ServiceStart,
    storage::{DataDisk, NewVolume},
};

/// How long a claimed tenant waits for its data disk. Azure attaches a disk
/// in seconds (8 s on staging, `lexe-cloud/doc/EXPERIMENTS.md`), but the
/// control plane waits up to 10 minutes for an Azure operation.
const DATA_DISK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How often a tenant waiting for its data disk looks for it: every
/// [`DATA_DISK_POLL_EARLY`] in the wait's first [`DATA_DISK_EARLY`], within
/// which an attach ends, and every [`DATA_DISK_POLL`] after, or after a
/// failed look-up in the cloud. A look probes each attached disk with
/// `blkid`, which takes a few milliseconds.
const DATA_DISK_EARLY: Duration = Duration::from_secs(30);
const DATA_DISK_POLL_EARLY: Duration = Duration::from_millis(100);
const DATA_DISK_POLL: Duration = Duration::from_secs(1);
/// How many slept tenants hostd remembers, to refuse: far more than a host
/// has wakes in flight.
const MAX_SLEPT: usize = 1024;

pub struct Tenants {
    runner: Runner,
    /// Every slot, with its tenant.
    slots: Mutex<Vec<Slot>>,
    /// Serializes what starts and stops what is in the slots.
    ops: tokio::sync::Mutex<()>,
    /// Sent whenever a tenant changes state, for whoever waits on one.
    changed: watch::Sender<()>,
    /// Numbers the claims, so that a provisioning task knows whether the
    /// tenant in its slot is still the one it claimed.
    claims: AtomicU64,
    /// The latest [`MAX_SLEPT`] tenants slept. A tenant's id is new at every
    /// wake, so a request for one of these comes from a wake that is over,
    /// and is refused.
    slept: Mutex<VecDeque<TenantId>>,
    /// Set as hostd shuts down, under the `slots` lock, after which nothing
    /// is claimed.
    shutting_down: AtomicBool,
}

/// Why a tenant did not provision or sleep.
#[derive(Debug, thiserror::Error)]
pub enum TenantError {
    #[error("Wrong root secret: the data disk does not open with it")]
    WrongRootSecret,
    #[error("No tenant {0} on this host")]
    NotFound(TenantId),
    /// The request does not fit the host's tenants or attached disks.
    #[error("{0}")]
    Conflict(String),
    #[error("No free tenant slot on this host")]
    NoFreeSlot,
    #[error("This host has no tenant service {0}")]
    UnknownService(String),
    #[error("Tenant {0} was put to sleep; a new wake has a new tenant")]
    Slept(TenantId),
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
    tenant: Option<Tenant>,
}

/// A tenant in its slot.
struct Tenant {
    status: TenantStatus,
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
    service: Option<TenantService>,
    expect_existing: bool,
}

/// What a provision request gets in [`Tenants::claim_slot`].
enum Claim {
    /// The tenant runs already, with this service, and its data disk
    /// `formatted` in this wake or not.
    Running {
        status: TenantStatus,
        service: Option<TenantService>,
        formatted: bool,
    },
    /// Another request is provisioning the tenant, which asked for the same
    /// or not.
    InFlight { status: TenantStatus, same: bool },
    /// This slot, now claimed for the tenant.
    Claimed { slot: String, claim: u64 },
}

impl Tenants {
    pub fn new(slots: Vec<String>, runner: Runner) -> Self {
        let slots = slots
            .into_iter()
            .map(|name| Slot { name, tenant: None })
            .collect();
        Self {
            runner,
            slots: Mutex::new(slots),
            ops: tokio::sync::Mutex::new(()),
            changed: watch::Sender::new(()),
            claims: AtomicU64::new(0),
            slept: Mutex::new(VecDeque::new()),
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

    /// Provisions `req`'s tenant: claims it a slot and starts its service,
    /// tells `claimed`, then boots its container and brings its home in
    /// ([`Self::start`]). Returns once it runs, or with why it doesn't.
    ///
    /// A tenant that runs already is returned as it is, once `req`'s host
    /// secret opens its disk, if `req` asks for its service, and doesn't
    /// expect an existing disk where this wake formatted one. A request for
    /// one that another provisions waits until that ends, and then goes on
    /// as if it came then; it tells `claimed` at once if it asks for the
    /// same.
    pub async fn provision(
        &self,
        req: &ProvisionRequest,
        claimed: oneshot::Sender<TenantStatus>,
    ) -> Result<TenantStatus, TenantError> {
        if let Some(service) = &req.service
            && !self.runner.has_service(service.name())
        {
            return Err(TenantError::UnknownService(service.name().to_owned()));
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
                        return Err(TenantError::Conflict(format!(
                            "Tenant {} runs with another service or config",
                            req.tenant_id
                        )));
                    }
                    if req.expect_existing && formatted {
                        return Err(TenantError::Conflict(format!(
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

    /// Stops whatever a failed tenant left in `slot`, then starts `req`'s
    /// service there, if it has one. The caller holds `ops`.
    async fn start_service(
        &self,
        slot: &str,
        req: &ProvisionRequest,
    ) -> Result<(), TenantError> {
        let tenant_id = &req.tenant_id;
        tracing::info!("Provisioning tenant {tenant_id} in {slot}");
        self.runner.stop(slot).await?;
        let Some(service) = &req.service else {
            return Ok(());
        };
        let secret = req.host_secret.derive_service_secret(service.name());
        let start = ServiceStart {
            slot,
            tenant_id,
            service,
            secret,
        };
        self.runner.start_service(start).await?;
        self.set_service_running(slot, true);
        Ok(())
    }

    /// Boots the container of the tenant `claim` put in `slot` while it waits
    /// for its data disk, then opens the disk as the container's home and
    /// brings it in. Its status gets the steps `timer` timed once the start
    /// ends.
    async fn start(
        &self,
        slot: &str,
        claim: u64,
        req: &ProvisionRequest,
        mut timer: StartTimer,
    ) -> Result<TenantStatus, TenantError> {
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
                Err(TenantError::Slept(req.tenant_id)),
            Ok((new, disk)) => {
                self.set_state(slot, TenantState::Starting);
                if let DataDisk::Blank(_) = disk {
                    self.with_tenant(slot, |tenant| tenant.formatted = true);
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
        let status = self.set_state(slot, TenantState::Running);
        let (tenant_id, steps) = (&req.tenant_id, &status.start_steps);
        tracing::info!("Tenant {tenant_id} runs in {slot}: {steps}");
        Ok(status)
    }

    /// Boots the container of the tenant `claim` put in `slot` as far as it
    /// boots without its home, on its instance volume, made first unless the
    /// host has it, timing each step, failed or not, with `timer`. Returns
    /// the volume if made, to be placed once the home opens.
    async fn boot(
        &self,
        slot: &str,
        claim: u64,
        req: &ProvisionRequest,
        timer: &mut StartTimer,
    ) -> Result<Option<NewVolume>, TenantError> {
        let root = async {
            let new = self.runner.make_root(req).await?;
            let ops = self.ops.lock().await;
            if !self.holds(slot, claim) {
                return Err(TenantError::Slept(req.tenant_id));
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

    /// Brings the home of the tenant in `slot`, its data disk `disk`, into
    /// its booted container, placing `new`, and waits for its desktop,
    /// timing each step, failed or not, with `timer`.
    async fn bring_home(
        &self,
        slot: &str,
        req: &ProvisionRequest,
        disk: &DataDisk,
        new: Option<NewVolume>,
        timer: &mut StartTimer,
    ) -> Result<(), TenantError> {
        let home = self.runner.bring_home(slot, req, disk, new).await;
        timer.done(StartStep::Home);
        home?;

        let desktop = self.runner.wait_for_desktop(slot).await;
        timer.done(StartStep::Desktop);
        desktop
    }

    /// Waits until the data disk of `req`'s tenant, which `claim` put in
    /// `slot`, is attached, for at most [`DATA_DISK_TIMEOUT`], unless the
    /// tenant sleeps first, and returns it. A failed look-up in the cloud
    /// says nothing yet, so the wait goes on.
    async fn wait_for_disk(
        &self,
        slot: &str,
        claim: u64,
        req: &ProvisionRequest,
    ) -> Result<DataDisk, TenantError> {
        let id = &req.data_disk_id;
        let waited = Instant::now();
        loop {
            if !self.holds(slot, claim) {
                return Err(TenantError::Slept(req.tenant_id));
            }
            let poll = match self.runner.find_data_disk(id).await {
                Ok(Some(disk)) => return Ok(disk),
                Ok(None) if waited.elapsed() < DATA_DISK_EARLY =>
                    DATA_DISK_POLL_EARLY,
                Ok(None) => DATA_DISK_POLL,
                Err(TenantError::DiskLookup(e)) => {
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
    /// it, and marks its tenant failed, to show why, unless it slept first.
    /// The caller holds `ops`. Returns `err`.
    async fn fail(
        &self,
        slot: &str,
        claim: u64,
        err: TenantError,
    ) -> TenantError {
        if !self.holds(slot, claim) {
            return err;
        }
        tracing::warn!("Tenant in {slot} failed to start: {err:#}");
        let message = match self.runner.stop(slot).await {
            Ok(()) => format!("{err:#}"),
            Err(stop_err) =>
                format!("{err:#}, then failed to stop: {stop_err:#}"),
        };
        self.set_service_running(slot, false);
        self.set_state(slot, TenantState::Failed { message });
        err
    }

    /// What provisioning `req`'s ids would do with their data disk, or why
    /// it would refuse them, before it opens anything. A disk this wake
    /// formatted is `Blank` still, which it was when this wake found it.
    pub async fn data_disk(
        &self,
        req: &ProvisionKeyRequest,
    ) -> Result<DataDiskState, TenantError> {
        let _ops = self.ops.lock().await;
        let (running, formatted) = {
            let slots = self.slots.lock().unwrap();
            self.check_live(&req.tenant_id)?;
            let ids = (&req.tenant_id, &req.instance_id, &req.data_disk_id);
            let slot = &slots[find_slot(&slots, ids)?];
            slot.tenant.as_ref().map_or((false, false), |t| {
                (t.status.state == TenantState::Running, t.formatted)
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

    /// Stops a tenant's service and container and closes its volumes, which
    /// frees its slot. A tenant still waiting for its data disk stops
    /// waiting.
    pub async fn sleep(&self, tenant_id: &TenantId) -> Result<(), TenantError> {
        let _ops = self.ops.lock().await;
        let slot = self
            .find(tenant_id, |tenant| tenant.status.slot.clone())
            .ok_or(TenantError::NotFound(*tenant_id))?;

        self.remember_slept(tenant_id);
        if let Err(e) = self.runner.stop(&slot).await {
            let message = format!("Failed to sleep: {e:#}");
            self.set_state(&slot, TenantState::Failed { message });
            return Err(e.into());
        }
        tracing::info!("Tenant {tenant_id} sleeps");
        self.free(&slot);
        Ok(())
    }

    /// Sleeps every tenant, for shutdown, after which nothing is claimed:
    /// so no provisioning still in progress takes a slot again.
    pub async fn sleep_all(&self) {
        let tenant_ids = {
            let slots = self.slots.lock().unwrap();
            self.shutting_down.store(true, Ordering::Relaxed);
            slots
                .iter()
                .filter_map(|slot| slot.tenant.as_ref())
                .map(|tenant| tenant.status.tenant_id)
                .collect::<Vec<_>>()
        };
        for tenant_id in tenant_ids {
            if let Err(e) = self.sleep(&tenant_id).await {
                tracing::error!("Tenant {tenant_id} did not sleep: {e:#}");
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
        match &self.runner {
            Runner::Fake(fake) => fake,
            Runner::Systemd(_) => unreachable!("Tests run fake hosts"),
        }
    }

    /// Every tenant on the host, as [`Self::status`] gives each.
    pub async fn list(&self) -> Vec<TenantStatus> {
        let tenants = self
            .slots
            .lock()
            .unwrap()
            .iter()
            .filter_map(|slot| slot.tenant.as_ref())
            .map(|tenant| tenant.status.clone())
            .collect::<Vec<_>>();
        let mut checked = Vec::with_capacity(tenants.len());
        for tenant in tenants {
            checked.push(self.check(tenant).await);
        }
        checked
    }

    /// The tenant, with whether its service runs. A running tenant whose
    /// container has stopped is marked failed.
    pub async fn status(&self, tenant_id: &TenantId) -> Option<TenantStatus> {
        let tenant = self.find(tenant_id, |tenant| tenant.status.clone())?;
        Some(self.check(tenant).await)
    }

    /// Who opens the tenant's desktop, once it has run.
    pub fn owner(&self, tenant_id: &TenantId) -> Option<UserPk> {
        self.find(tenant_id, |tenant| tenant.owner).flatten()
    }

    /// Calls `f` with tenant `tenant_id`, if the host has it.
    fn find<T>(
        &self,
        tenant_id: &TenantId,
        f: impl FnOnce(&Tenant) -> T,
    ) -> Option<T> {
        let slots = self.slots.lock().unwrap();
        slots
            .iter()
            .filter_map(|slot| slot.tenant.as_ref())
            .find(|tenant| tenant.status.tenant_id == *tenant_id)
            .map(f)
    }

    /// `tenant` with whether its service runs, and marked failed if it runs
    /// but its container has stopped.
    async fn check(&self, mut tenant: TenantStatus) -> TenantStatus {
        let slot = &tenant.slot;
        if tenant.state == TenantState::Running {
            match self.runner.is_running(slot).await {
                Ok(true) => (),
                Ok(false) => {
                    let failed = TenantState::Failed {
                        message: "Container stopped".to_owned(),
                    };
                    if let Some(updated) = self.fail_running(&tenant, failed) {
                        tenant = updated;
                    }
                }
                Err(e) => tracing::warn!(
                    "Failed to check the container in {slot}: {e:#}"
                ),
            }
        }
        if let Some(service) = &mut tenant.service {
            let slot = &tenant.slot;
            match self.runner.service_running(slot, &service.name).await {
                Ok(running) => service.running = running,
                Err(e) => tracing::warn!(
                    "Failed to check the service in {slot}: {e:#}"
                ),
            }
        }
        tenant
    }

    /// Claims the slot `req`'s tenant gets, waiting for its data disk,
    /// unless the tenant runs or provisions already.
    fn claim_slot(&self, req: &ProvisionRequest) -> Result<Claim, TenantError> {
        let asked = Asked {
            host_secret: sha256::digest(req.host_secret.expose_secret()),
            service: req.service.clone(),
            expect_existing: req.expect_existing,
        };
        let mut slots = self.slots.lock().unwrap();
        self.check_live(&req.tenant_id)?;
        let ids = (&req.tenant_id, &req.instance_id, &req.data_disk_id);
        let index = find_slot(&slots, ids)?;
        let slot = &mut slots[index];
        if let Some(tenant) = &slot.tenant {
            let status = tenant.status.clone();
            match &status.state {
                TenantState::Running =>
                    return Ok(Claim::Running {
                        status,
                        service: tenant.asked.service.clone(),
                        formatted: tenant.formatted,
                    }),
                TenantState::WaitingForDisk | TenantState::Starting => {
                    let same = tenant.asked == asked;
                    return Ok(Claim::InFlight { status, same });
                }
                // It failed, so it starts again where it was, its disk as
                // this wake left it.
                TenantState::Failed { .. } => (),
            }
        }
        let formatted = slot.tenant.as_ref().is_some_and(|t| t.formatted);

        let claim = self.claims.fetch_add(1, Ordering::Relaxed);
        let service = req.service.as_ref().map(|service| ServiceStatus {
            name: service.name().to_owned(),
            running: false,
        });
        let status = TenantStatus {
            tenant_id: req.tenant_id,
            instance_id: req.instance_id,
            data_disk_id: req.data_disk_id,
            slot: slot.name.clone(),
            service,
            state: TenantState::WaitingForDisk,
            since: now_ms(),
            start_steps: StartSteps::default(),
        };
        slot.tenant = Some(Tenant {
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

    /// Refuses a tenant slept before, and every tenant once hostd shuts
    /// down. The caller holds the `slots` lock, under which hostd starts to
    /// shut down.
    fn check_live(&self, tenant_id: &TenantId) -> Result<(), TenantError> {
        if self.shutting_down.load(Ordering::Relaxed) {
            return Err(TenantError::ShuttingDown);
        }
        if self.slept.lock().unwrap().contains(tenant_id) {
            return Err(TenantError::Slept(*tenant_id));
        }
        Ok(())
    }

    /// Adds `tenant_id` to the tenants [`Self::check_live`] refuses.
    fn remember_slept(&self, tenant_id: &TenantId) {
        let mut slept = self.slept.lock().unwrap();
        if slept.len() == MAX_SLEPT {
            slept.pop_front();
        }
        slept.push_back(*tenant_id);
    }

    /// The status of the tenant `claim` put in `slot`, unless it has slept.
    fn claimed_status(&self, slot: &str, claim: u64) -> Option<TenantStatus> {
        self.with_tenant(slot, |tenant| {
            (tenant.claim == claim).then(|| tenant.status.clone())
        })
        .flatten()
    }

    /// Whether the tenant `claim` put in `slot` is still there, or has slept.
    fn holds(&self, slot: &str, claim: u64) -> bool {
        self.with_tenant(slot, |tenant| tenant.claim == claim)
            .unwrap_or(false)
    }

    /// Sets the state of the tenant in `slot` and returns its status.
    fn set_state(&self, slot: &str, state: TenantState) -> TenantStatus {
        let status = self
            .with_tenant(slot, |tenant| {
                tenant.status.state = state;
                tenant.status.since = now_ms();
                tenant.status.clone()
            })
            .expect("Only called for occupied slots");
        self.changed.send_replace(());
        status
    }

    /// Sets the start steps of the tenant `claim` put in `slot`, unless it has
    /// slept.
    fn set_steps(&self, slot: &str, claim: u64, steps: StartSteps) {
        self.with_tenant(slot, |tenant| {
            if tenant.claim == claim {
                tenant.status.start_steps = steps;
            }
        });
    }

    /// Records whether the service of the tenant in `slot` runs.
    fn set_service_running(&self, slot: &str, running: bool) {
        self.with_tenant(slot, |tenant| {
            if let Some(service) = &mut tenant.status.service {
                service.running = running;
            }
        });
    }

    fn set_owner(&self, slot: &str, owner: UserPk) {
        self.with_tenant(slot, |tenant| tenant.owner = Some(owner));
    }

    /// Sets the state of `running`, if it still runs in its slot.
    fn fail_running(
        &self,
        running: &TenantStatus,
        state: TenantState,
    ) -> Option<TenantStatus> {
        let status = self
            .with_tenant(&running.slot, |tenant| {
                let still_running = tenant.status.tenant_id
                    == running.tenant_id
                    && tenant.status.state == TenantState::Running
                    && tenant.status.since == running.since;
                still_running.then(|| {
                    tenant.status.state = state;
                    tenant.status.since = now_ms();
                    tenant.status.clone()
                })
            })
            .flatten()?;
        self.changed.send_replace(());
        Some(status)
    }

    fn free(&self, slot: &str) {
        let mut slots = self.slots.lock().unwrap();
        if let Some(slot) = slots.iter_mut().find(|s| s.name == slot) {
            slot.tenant = None;
        }
        self.changed.send_replace(());
    }

    /// Calls `f` with the tenant in `slot`, if there is one.
    fn with_tenant<T>(
        &self,
        slot: &str,
        f: impl FnOnce(&mut Tenant) -> T,
    ) -> Option<T> {
        let mut slots = self.slots.lock().unwrap();
        let slot = slots.iter_mut().find(|s| s.name == slot)?;
        slot.tenant.as_mut().map(f)
    }
}

/// The index of the slot a tenant with these ids (tenant, instance and data
/// disk) has or gets: its own, or else a free one. Refuses ids another
/// tenant here uses, and a tenant here with other ids.
fn find_slot(
    slots: &[Slot],
    (tenant_id, instance_id, data_disk_id): (
        &TenantId,
        &InstanceId,
        &DataDiskId,
    ),
) -> Result<usize, TenantError> {
    for (index, slot) in slots.iter().enumerate() {
        let Some(tenant) = &slot.tenant else { continue };
        let tenant = &tenant.status;
        let same_instance = tenant.instance_id == *instance_id;
        let same_disk = tenant.data_disk_id == *data_disk_id;
        if tenant.tenant_id != *tenant_id {
            if same_instance || same_disk {
                return Err(TenantError::Conflict(format!(
                    "Tenant {} uses this instance or data disk",
                    tenant.tenant_id
                )));
            }
            continue;
        }

        if !(same_instance && same_disk) {
            return Err(TenantError::Conflict(format!(
                "Tenant {tenant_id} is here with another instance or data \
                 disk; sleep it first",
            )));
        }
        return Ok(index);
    }

    slots
        .iter()
        .position(|slot| slot.tenant.is_none())
        .ok_or(TenantError::NoFreeSlot)
}

fn now_ms() -> u64 {
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH);
    since_epoch.map_or(0, |d| d.as_millis() as u64)
}

/// Times a tenant's start, from its request, step by step.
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
        hostd_api::TenantService,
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

    fn tenants(slots: &[&str]) -> Tenants {
        let slots = slots.iter().map(|s| s.to_string()).collect();
        Tenants::new(slots, Runner::Fake(FakeRunner::default()))
    }

    /// A host with one slot and one service, `probe`, which writes what it
    /// gets into `out`.
    fn tenants_with_probe(out: &Path) -> Tenants {
        let commands =
            [("probe".to_owned(), services::test::probe(out, false))];
        let localhost = Ipv4Addr::LOCALHOST.into();
        let services = ChildServices::new(commands.into(), localhost).unwrap();
        let runner = Runner::Fake(FakeRunner::new(services).unwrap());
        Tenants::new(vec!["slot1".to_owned()], runner)
    }

    /// `req`, with service `name`.
    fn with_service(req: ProvisionRequest, name: &str) -> ProvisionRequest {
        let service =
            TenantService::new(name.to_owned(), serde_json::Value::Null);
        ProvisionRequest {
            service: Some(service.unwrap()),
            ..req
        }
    }

    /// Asserts that the host's one tenant failed, saying `why`.
    async fn assert_failed(tenants: &Tenants, why: &str) {
        let [tenant] = tenants.list().await.try_into().unwrap();
        let TenantState::Failed { message } = tenant.state else {
            panic!("{tenant:?} did not fail");
        };
        assert!(message.contains(why), "{message}");
    }

    /// What stopped in the fake host's slots, in order.
    fn stopped(tenants: &Tenants) -> Vec<String> {
        let Runner::Fake(fake) = &tenants.runner else {
            unreachable!("A fake host");
        };
        std::mem::take(&mut fake.stopped.lock().unwrap())
    }

    /// Whether the container in the fake host's `slot1` runs.
    async fn running(tenants: &Tenants) -> bool {
        tenants.runner.is_running("slot1").await.unwrap()
    }

    /// Provisions `req`, waiting for its desktop.
    async fn provision(
        tenants: &Tenants,
        req: &ProvisionRequest,
    ) -> Result<TenantStatus, TenantError> {
        tenants.provision(req, oneshot::channel().0).await
    }

    /// Tenant `n`'s desktop's next wake: a new tenant, on the same instance
    /// and data disk as [`request`]'s.
    fn rewoken(n: u8, root_secret: u8) -> ProvisionRequest {
        ProvisionRequest {
            tenant_id: TenantId::from_array([n | 0x80; 16]),
            ..request(n, root_secret)
        }
    }

    /// Tenant `n`'s request, with its own instance and data disk.
    fn request(n: u8, root_secret: u8) -> ProvisionRequest {
        ProvisionRequest::new(
            TenantId::from_array([n; 16]),
            InstanceId::from_array([n; 16]),
            DataDiskId::from_array([n; 16]),
            &RootSecret::new(Secret::new([root_secret; 32])),
        )
    }

    #[tokio::test]
    async fn provision_is_idempotent_and_checks_the_root_secret() {
        let tenants = tenants(&["slot1", "slot2"]);
        let status = provision(&tenants, &request(1, 1)).await.unwrap();
        assert_eq!(status.slot, "slot1");
        assert_eq!(status.state, TenantState::Running);

        let again = provision(&tenants, &request(1, 1)).await.unwrap();
        assert_eq!(again, status);
        let err = provision(&tenants, &request(1, 2)).await.unwrap_err();
        assert!(matches!(err, TenantError::WrongRootSecret), "{err}");
        assert_eq!(tenants.list().await, [status]);
    }

    #[tokio::test]
    async fn tenants_get_their_own_slot_and_disk() {
        let tenants = tenants(&["slot1", "slot2"]);
        provision(&tenants, &request(1, 1)).await.unwrap();

        // Another tenant on the first one's data disk.
        let mut req = request(2, 2);
        req.data_disk_id = DataDiskId::from_array([1; 16]);
        let err = provision(&tenants, &req).await.unwrap_err();
        assert!(matches!(err, TenantError::Conflict(_)), "{err}");
        // The first one with another instance.
        let mut req = request(1, 1);
        req.instance_id = InstanceId::from_array([9; 16]);
        let err = provision(&tenants, &req).await.unwrap_err();
        assert!(matches!(err, TenantError::Conflict(_)), "{err}");

        let second = provision(&tenants, &request(2, 2)).await.unwrap();
        assert_eq!(second.slot, "slot2");
        let err = provision(&tenants, &request(3, 3)).await.unwrap_err();
        assert!(matches!(err, TenantError::NoFreeSlot), "{err}");
    }

    #[tokio::test]
    async fn a_disk_expected_to_exist_is_never_made() {
        let tenants = tenants(&["slot1"]);
        let mut req = request(1, 1);
        req.expect_existing = true;
        let err = provision(&tenants, &req).await.unwrap_err();
        assert!(matches!(err, TenantError::Conflict(_)), "{err}");
        assert_failed(&tenants, "is blank").await;

        // Once made, it is found at the next wake.
        req.expect_existing = false;
        provision(&tenants, &req).await.unwrap();
        tenants.sleep(&req.tenant_id).await.unwrap();
        let req = ProvisionRequest {
            expect_existing: true,
            ..rewoken(1, 1)
        };
        provision(&tenants, &req).await.unwrap();
    }

    #[tokio::test]
    async fn sleep_frees_the_slot_and_wake_needs_the_same_secret() {
        let tenants = tenants(&["slot1"]);
        provision(&tenants, &request(1, 1)).await.unwrap();
        let tenant_id = TenantId::from_array([1; 16]);
        tenants.sleep(&tenant_id).await.unwrap();
        assert_eq!(tenants.list().await, []);
        let err = tenants.sleep(&tenant_id).await.unwrap_err();
        assert!(matches!(err, TenantError::NotFound(_)), "{err}");

        // At the next wake, a wrong root secret fails the tenant, which
        // starts again where it was with the right one. The instance volume
        // the host has already shows it, before the container boots.
        let err = provision(&tenants, &rewoken(1, 2)).await.unwrap_err();
        assert!(matches!(err, TenantError::WrongRootSecret), "{err}");
        assert_failed(&tenants, "Wrong root secret").await;
        let steps = tenants.list().await.remove(0).start_steps.0;
        let steps = steps.iter().map(|t| t.step).collect::<Vec<_>>();
        let unbooted = [
            StartStep::Claim,
            StartStep::Root,
            StartStep::Disk,
            StartStep::Queue,
        ];
        assert_eq!(steps, unbooted);
        assert!(!running(&tenants).await);
        let status = provision(&tenants, &rewoken(1, 1)).await.unwrap();
        assert_eq!(status.state, TenantState::Running);

        tenants.sleep_all().await;
        assert_eq!(tenants.list().await, []);
    }

    /// A tenant's service starts with it, with the secret its host secret
    /// derives for it, and stops before its container as it sleeps.
    #[tokio::test]
    async fn services_start_with_their_tenant_and_stop_first() {
        let out = tempfile::tempdir().unwrap();
        let tenants = tenants_with_probe(out.path());
        let req = with_service(request(1, 1), "probe");
        let status = provision(&tenants, &req).await.unwrap();
        let running = ServiceStatus {
            name: "probe".to_owned(),
            running: true,
        };
        assert_eq!(status.service, Some(running.clone()));

        let (secret, _, env) = services::test::probed(out.path()).await;
        let expected = req.host_secret.derive_service_secret("probe");
        assert_eq!(secret, lexe_hex::hex::encode(expected.expose_secret()));
        assert_eq!(env[1..3], ["slot1", &req.tenant_id.to_string()]);
        assert_eq!(tenants.list().await[0].service, Some(running));

        // Provisioning stopped whatever the slot held first.
        assert_eq!(stopped(&tenants), ["service slot1", "container slot1"]);
        tenants.sleep(&req.tenant_id).await.unwrap();
        assert_eq!(stopped(&tenants), ["service slot1", "container slot1"]);
    }

    /// A tenant that fails to start stops its service, which started first.
    #[tokio::test]
    async fn a_failed_tenant_stops_its_service() {
        let out = tempfile::tempdir().unwrap();
        let tenants = tenants_with_probe(out.path());
        provision(&tenants, &request(1, 1)).await.unwrap();
        tenants.sleep(&TenantId::from_array([1; 16])).await.unwrap();
        stopped(&tenants);

        let req = with_service(rewoken(1, 2), "probe");
        let err = provision(&tenants, &req).await.unwrap_err();
        assert!(matches!(err, TenantError::WrongRootSecret), "{err}");
        let stops = ["service slot1", "container slot1"];
        assert_eq!(stopped(&tenants), [stops, stops].concat());
    }

    /// A service the host doesn't have is refused before anything starts.
    #[tokio::test]
    async fn unknown_services_are_refused() {
        let out = tempfile::tempdir().unwrap();
        let tenants = tenants_with_probe(out.path());
        let req = with_service(request(1, 1), "other");
        let err = provision(&tenants, &req).await.unwrap_err();
        assert!(matches!(err, TenantError::UnknownService(_)), "{err}");
        assert_eq!(tenants.list().await, []);
        assert_eq!(stopped(&tenants), Vec::<String>::new());
    }

    /// Provisions `req` in the background, and waits for its claim.
    async fn provision_claimed(
        tenants: &Arc<Tenants>,
        req: ProvisionRequest,
    ) -> (TenantStatus, LxTask<Result<TenantStatus, TenantError>>) {
        let (claimed_tx, claimed_rx) = oneshot::channel();
        let task = LxTask::spawn("provision", {
            let tenants = tenants.clone();
            async move { tenants.provision(&req, claimed_tx).await }
        });
        (claimed_rx.await.unwrap(), task)
    }

    /// A tenant whose data disk isn't attached yet has its slot and its
    /// service at once, and starts once the disk arrives.
    #[tokio::test]
    async fn services_start_before_the_disk_arrives() {
        let out = tempfile::tempdir().unwrap();
        let tenants = Arc::new(tenants_with_probe(out.path()));
        tenants.fake_runner().detach_all();
        let req = with_service(request(1, 1), "probe");
        let id = req.data_disk_id;
        let tenant_id = req.tenant_id;

        let (claimed, task) = provision_claimed(&tenants, req).await;
        assert_eq!(claimed.state, TenantState::WaitingForDisk);
        let running = ServiceStatus {
            name: "probe".to_owned(),
            running: true,
        };
        assert_eq!(claimed.service, Some(running.clone()));
        services::test::probed(out.path()).await;
        let status = tenants.status(&tenant_id).await.unwrap();
        assert_eq!(status.state, TenantState::WaitingForDisk);
        assert!(tenants.owner(&tenant_id).is_none());

        tenants.fake_runner().attach(id);
        let status = task.await.unwrap().unwrap();
        assert_eq!(status.state, TenantState::Running);
        assert_eq!(status.service, Some(running));
        assert!(tenants.owner(&tenant_id).is_some());
    }

    /// A blank disk arriving for a request that expects one with data fails
    /// the tenant, and stops its service.
    #[tokio::test]
    async fn a_blank_disk_fails_a_tenant_that_expects_data() {
        let out = tempfile::tempdir().unwrap();
        let tenants = Arc::new(tenants_with_probe(out.path()));
        tenants.fake_runner().detach_all();
        let req = ProvisionRequest {
            expect_existing: true,
            ..with_service(request(1, 1), "probe")
        };
        let id = req.data_disk_id;
        let (_, task) = provision_claimed(&tenants, req).await;
        services::test::probed(out.path()).await;
        stopped(&tenants);

        assert!(running(&tenants).await);
        tenants.fake_runner().attach(id);
        let err = task.await.unwrap().unwrap_err();
        assert!(matches!(err, TenantError::Conflict(_)), "{err}");
        assert_failed(&tenants, "is blank").await;
        assert_eq!(stopped(&tenants), ["service slot1", "container slot1"]);
        let status = tenants.list().await.remove(0);
        assert_eq!(status.service.map(|s| s.running), Some(false));
        assert!(!running(&tenants).await);
        // Refused before it was formatted.
        let disk = tenants.runner.data_disk(&id).await.unwrap();
        assert_eq!(disk, DataDiskState::Blank);
    }

    /// A tenant put to sleep while it waits for its disk stops waiting, and
    /// its service stops.
    #[tokio::test]
    async fn sleep_ends_the_wait_for_the_disk() {
        let out = tempfile::tempdir().unwrap();
        let tenants = Arc::new(tenants_with_probe(out.path()));
        tenants.fake_runner().detach_all();
        let req = with_service(request(1, 1), "probe");
        let tenant_id = req.tenant_id;
        let (_, task) = provision_claimed(&tenants, req).await;
        stopped(&tenants);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(running(&tenants).await);

        tenants.sleep(&tenant_id).await.unwrap();
        assert_eq!(stopped(&tenants), ["service slot1", "container slot1"]);
        assert!(!running(&tenants).await);
        let err = task.await.unwrap().unwrap_err();
        assert!(matches!(err, TenantError::Slept(_)), "{err}");
        assert_eq!(tenants.list().await, []);
        // Nothing of the attempt is left to stop.
        assert_eq!(stopped(&tenants), Vec::<String>::new());
    }

    /// The file of `req`'s instance volume once placed, and while it is made.
    fn instance_files(req: &ProvisionRequest) -> (String, String) {
        let (id, tenant_id) = (&req.instance_id, &req.tenant_id);
        (format!("{id}.img"), format!("{id}.{tenant_id}.new"))
    }

    /// A tenant's container boots while it waits for its data disk, on its
    /// instance volume, made first unless the host has it already, and
    /// placed only once the home opens.
    #[tokio::test(start_paused = true)]
    async fn the_container_boots_while_the_disk_is_awaited() {
        let tenants = Arc::new(tenants(&["slot1"]));
        let fake = tenants.fake_runner();
        fake.detach_all();
        let req = request(1, 1);
        let (placed, new) = instance_files(&req);
        let (id, tenant_id) = (req.data_disk_id, req.tenant_id);
        let (_, task) = provision_claimed(&tenants, req).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(running(&tenants).await);
        let status = tenants.status(&tenant_id).await.unwrap();
        assert_eq!(status.state, TenantState::WaitingForDisk);
        assert_eq!(fake.instance_files(), [new]);
        fake.attach(id);
        task.await.unwrap().unwrap();
        assert_eq!(fake.instance_files(), [placed.as_str()]);

        // The instance's next wake on the host boots on the same one.
        tenants.sleep(&tenant_id).await.unwrap();
        fake.detach_all();
        let (_, task) = provision_claimed(&tenants, rewoken(1, 1)).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(running(&tenants).await);
        assert_eq!(fake.instance_files(), [placed.as_str()]);
        fake.attach(id);
        task.await.unwrap().unwrap();
        assert_eq!(fake.instance_files(), [placed.as_str()]);
    }

    /// An instance volume made for a start that fails, or ends as its tenant
    /// sleeps, is deleted, and the container booted on it stopped: a wrong
    /// root secret, which only the data disk shows, leaves none for a later
    /// wake to open.
    #[tokio::test(start_paused = true)]
    async fn a_start_that_ends_early_leaves_no_instance_volume() {
        let tenants = Arc::new(tenants(&["slot1"]));
        let fake = tenants.fake_runner();
        let req = request(1, 1);
        provision(&tenants, &req).await.unwrap();
        tenants.sleep(&req.tenant_id).await.unwrap();

        // The data disk's next wake, on an instance new to the host, makes
        // its instance volume only with the right root secret.
        let instance_id = InstanceId::from_array([9; 16]);
        let wrong = ProvisionRequest {
            instance_id,
            ..rewoken(1, 2)
        };
        let err = provision(&tenants, &wrong).await.unwrap_err();
        assert!(matches!(err, TenantError::WrongRootSecret), "{err}");
        assert!(!running(&tenants).await);
        let (placed, _) = instance_files(&req);
        assert_eq!(fake.instance_files(), [placed.as_str()]);
        let right = ProvisionRequest {
            instance_id,
            ..rewoken(1, 1)
        };
        provision(&tenants, &right).await.unwrap();
        let (right_placed, _) = instance_files(&right);
        assert_eq!(fake.instance_files(), [placed, right_placed]);
        tenants.sleep(&right.tenant_id).await.unwrap();
        let made = fake.instance_files();

        // A new tenant whose disk is blank, but should have data.
        let blank = ProvisionRequest {
            expect_existing: true,
            ..request(2, 2)
        };
        let err = provision(&tenants, &blank).await.unwrap_err();
        assert!(matches!(err, TenantError::Conflict(_)), "{err}");
        assert!(!running(&tenants).await);
        assert_eq!(fake.instance_files(), made);
        tenants.sleep(&blank.tenant_id).await.unwrap();

        // A new tenant slept while it waits for its disk.
        fake.detach_all();
        let req = request(3, 3);
        let (_, new) = instance_files(&req);
        let tenant_id = req.tenant_id;
        let (_, task) = provision_claimed(&tenants, req).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(fake.instance_files().contains(&new));
        assert!(running(&tenants).await);
        tenants.sleep(&tenant_id).await.unwrap();
        let err = task.await.unwrap().unwrap_err();
        assert!(matches!(err, TenantError::Slept(_)), "{err}");
        assert!(!running(&tenants).await);
        assert_eq!(fake.instance_files(), made);
    }

    /// A container that fails to boot leaves no instance volume made for it,
    /// and one whose desktop fails after its home opened keeps it; neither
    /// is left running.
    #[tokio::test(start_paused = true)]
    async fn a_failed_boot_or_desktop_leaves_nothing_running() {
        let tenants = tenants(&["slot1"]);
        let fake = tenants.fake_runner();
        let req = request(1, 1);
        let (placed, _) = instance_files(&req);

        *fake.fail_at.lock().unwrap() = Some(StartStep::Container);
        let err = provision(&tenants, &req).await.unwrap_err();
        assert!(matches!(err, TenantError::Failed(_)), "{err}");
        assert_failed(&tenants, "Failed at container").await;
        assert!(!running(&tenants).await);
        assert!(fake.instance_files().is_empty());

        *fake.fail_at.lock().unwrap() = Some(StartStep::Desktop);
        let err = provision(&tenants, &req).await.unwrap_err();
        assert!(matches!(err, TenantError::Failed(_)), "{err}");
        assert_failed(&tenants, "Failed at desktop").await;
        assert!(!running(&tenants).await);
        assert_eq!(fake.instance_files(), [placed]);
    }

    /// A disk that never arrives fails its tenant once its time is up.
    #[tokio::test(start_paused = true)]
    async fn waits_for_the_disk_only_so_long() {
        let tenants = tenants(&["slot1"]);
        tenants.fake_runner().detach_all();
        let err = provision(&tenants, &request(1, 1)).await.unwrap_err();
        assert!(matches!(err, TenantError::Failed(_)), "{err}");
        assert_failed(&tenants, "not attached in 10 min").await;
        assert!(!running(&tenants).await);
        assert!(tenants.fake_runner().instance_files().is_empty());

        // Its status times its start until then.
        let steps = tenants.list().await.remove(0).start_steps.0;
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
            let tenants = Arc::new(tenants(&["slot1"]));
            tenants.fake_runner().detach_all();
            let req = request(1, 1);
            let id = req.data_disk_id;
            let (_, task) = provision_claimed(&tenants, req).await;

            tokio::time::sleep(after).await;
            let attached = Instant::now();
            tenants.fake_runner().attach(id);
            task.await.unwrap().unwrap();
            assert!(attached.elapsed() <= poll, "{:?}", attached.elapsed());
        }
    }

    /// A tenant's status times the steps of its start once it runs. A fake
    /// host's runner takes no time.
    #[tokio::test(start_paused = true)]
    async fn a_start_reports_its_steps() {
        let tenants = Arc::new(tenants(&["slot1"]));
        tenants.fake_runner().detach_all();
        let req = request(1, 1);
        let id = req.data_disk_id;
        let (claimed, task) = provision_claimed(&tenants, req).await;
        assert_eq!(claimed.start_steps, StartSteps::default());

        // The disk arrives after 5.05 s and is found at the next poll, at
        // 5.1 s, while another start holds the host until 7.05 s.
        tokio::time::sleep(Duration::from_millis(5050)).await;
        let ops = tenants.hold_ops().await;
        tenants.fake_runner().attach(id);
        tokio::time::sleep(Duration::from_secs(2)).await;
        drop(ops);
        let status = task.await.unwrap().unwrap();
        let steps = |status: &TenantStatus| {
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
        assert_eq!(tenants.list().await, [status]);
    }

    /// A request for a tenant that another provisions waits for it to end,
    /// and is told it claimed at once if it has the same host secret.
    #[tokio::test]
    async fn requests_for_a_tenant_in_flight_wait_for_it() {
        let tenants = Arc::new(tenants(&["slot1"]));
        tenants.fake_runner().detach_all();
        let id = request(1, 1).data_disk_id;
        let (first, first_task) =
            provision_claimed(&tenants, request(1, 1)).await;
        let (again, again_task) =
            provision_claimed(&tenants, request(1, 1)).await;
        assert_eq!(again, first);

        let (claimed_tx, mut claimed_rx) = oneshot::channel();
        let wrong = LxTask::spawn("provision", {
            let tenants = tenants.clone();
            async move { tenants.provision(&request(1, 2), claimed_tx).await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!wrong.is_finished());
        claimed_rx.try_recv().unwrap_err();

        tenants.fake_runner().attach(id);
        let running = first_task.await.unwrap().unwrap();
        assert_eq!(again_task.await.unwrap().unwrap(), running);
        let err = wrong.await.unwrap().unwrap_err();
        assert!(matches!(err, TenantError::WrongRootSecret), "{err}");
    }

    /// A tenant put to sleep stays asleep. Neither a request that waited on
    /// its provisioning nor one that crossed its sleep starts it again.
    #[tokio::test]
    async fn slept_tenants_never_come_back() {
        let out = tempfile::tempdir().unwrap();
        let tenants = Arc::new(tenants_with_probe(out.path()));
        tenants.fake_runner().detach_all();
        let req = || with_service(request(1, 1), "probe");
        let (_, first) = provision_claimed(&tenants, req()).await;
        let waiting = LxTask::spawn("provision", {
            let tenants = tenants.clone();
            async move { provision(&tenants, &req()).await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!waiting.is_finished());
        stopped(&tenants);

        tenants.sleep(&req().tenant_id).await.unwrap();
        for task in [first, waiting] {
            let err = task.await.unwrap().unwrap_err();
            assert!(matches!(err, TenantError::Slept(_)), "{err}");
        }
        let err = provision(&tenants, &req()).await.unwrap_err();
        assert!(matches!(err, TenantError::Slept(_)), "{err}");
        let key = ProvisionKeyRequest {
            tenant_id: req().tenant_id,
            instance_id: req().instance_id,
            data_disk_id: req().data_disk_id,
            nonce: lexe_cloud_core::attest::Nonce::new([0; 32]),
        };
        let err = tenants.data_disk(&key).await.unwrap_err();
        assert!(matches!(err, TenantError::Slept(_)), "{err}");

        // Only the sleep stopped anything, and nothing started since.
        assert_eq!(tenants.list().await, []);
        assert_eq!(stopped(&tenants), ["service slot1", "container slot1"]);
    }

    /// Once hostd shuts down, provisioning in progress takes no slot again,
    /// and nothing new is claimed, so that no service outlives hostd.
    #[tokio::test]
    async fn nothing_is_claimed_once_shutting_down() {
        let out = tempfile::tempdir().unwrap();
        let tenants = Arc::new(tenants_with_probe(out.path()));
        tenants.fake_runner().detach_all();
        let req = || with_service(request(1, 1), "probe");
        let (_, first) = provision_claimed(&tenants, req()).await;
        let waiting = LxTask::spawn("provision", {
            let tenants = tenants.clone();
            async move { provision(&tenants, &req()).await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;

        tenants.sleep_all().await;
        let err = first.await.unwrap().unwrap_err();
        assert!(matches!(err, TenantError::Slept(_)), "{err}");
        let err = waiting.await.unwrap().unwrap_err();
        assert!(matches!(err, TenantError::ShuttingDown), "{err}");
        let err = provision(&tenants, &request(2, 2)).await.unwrap_err();
        assert!(matches!(err, TenantError::ShuttingDown), "{err}");
        assert_eq!(tenants.list().await, []);
        let running = tenants.runner.service_running("slot1", "probe").await;
        assert!(!running.unwrap());
    }

    /// A service that exits shows as not running in its tenant's status.
    #[tokio::test]
    async fn a_crashed_service_shows_in_the_status() {
        let commands = [("crash".to_owned(), "exit 3".to_owned())];
        let localhost = Ipv4Addr::LOCALHOST.into();
        let services = ChildServices::new(commands.into(), localhost).unwrap();
        let runner = Runner::Fake(FakeRunner::new(services).unwrap());
        let tenants = Tenants::new(vec!["slot1".to_owned()], runner);
        let req = with_service(request(1, 1), "crash");
        provision(&tenants, &req).await.unwrap();

        for _ in 0..100 {
            let status = tenants.status(&req.tenant_id).await.unwrap();
            assert_eq!(status.state, TenantState::Running);
            if !status.service.unwrap().running {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("The service never showed as stopped");
    }

    /// A request for a tenant that runs must ask for its service, with the
    /// same config. Its owner is then the latest such request's.
    #[tokio::test]
    async fn a_running_tenant_keeps_its_service() {
        let out = tempfile::tempdir().unwrap();
        let tenants = tenants_with_probe(out.path());
        let with_config = |config: serde_json::Value| {
            let service = TenantService::new("probe".to_owned(), config);
            ProvisionRequest {
                service: Some(service.unwrap()),
                ..request(1, 1)
            }
        };
        let req = with_config(serde_json::json!({ "a": 1 }));
        let status = provision(&tenants, &req).await.unwrap();
        assert_eq!(tenants.owner(&req.tenant_id), Some(req.owner));

        let other_owner = UserPk::new([9; 32]);
        let again = ProvisionRequest {
            owner: other_owner,
            ..with_config(serde_json::json!({ "a": 1 }))
        };
        assert_eq!(provision(&tenants, &again).await.unwrap(), status);
        assert_eq!(tenants.owner(&req.tenant_id), Some(other_owner));

        let others =
            [with_config(serde_json::json!({ "a": 2 })), request(1, 1)];
        for other in others {
            let err = provision(&tenants, &other).await.unwrap_err();
            assert!(matches!(err, TenantError::Conflict(_)), "{err}");
        }
        assert_eq!(tenants.owner(&req.tenant_id), Some(other_owner));
        let listed = tenants.list().await.remove(0);
        assert_eq!(listed.service.map(|s| s.name), Some("probe".to_owned()));
    }

    /// A data disk this wake formatted holds nothing a request with
    /// `expect_existing` expects, whether it waited on the provisioning
    /// that formatted it or came after. The next wake's finds it.
    #[tokio::test]
    async fn a_disk_formatted_this_wake_is_not_existing() {
        let tenants = Arc::new(tenants(&["slot1"]));
        tenants.fake_runner().detach_all();
        let expecting = || ProvisionRequest {
            expect_existing: true,
            ..request(1, 1)
        };
        let (_, first) = provision_claimed(&tenants, request(1, 1)).await;
        let waiting = LxTask::spawn("provision", {
            let tenants = tenants.clone();
            async move { provision(&tenants, &expecting()).await }
        });
        tokio::time::sleep(Duration::from_millis(100)).await;

        tenants.fake_runner().attach(request(1, 1).data_disk_id);
        first.await.unwrap().unwrap();
        let err = waiting.await.unwrap().unwrap_err();
        assert!(matches!(err, TenantError::Conflict(_)), "{err}");
        let err = provision(&tenants, &expecting()).await.unwrap_err();
        assert!(matches!(err, TenantError::Conflict(_)), "{err}");
        provision(&tenants, &request(1, 1)).await.unwrap();
        let key = ProvisionKeyRequest {
            tenant_id: request(1, 1).tenant_id,
            instance_id: request(1, 1).instance_id,
            data_disk_id: request(1, 1).data_disk_id,
            nonce: lexe_cloud_core::attest::Nonce::new([0; 32]),
        };
        let data_disk = tenants.data_disk(&key).await.unwrap();
        assert_eq!(data_disk, DataDiskState::Blank);

        tenants.sleep(&request(1, 1).tenant_id).await.unwrap();
        let next = ProvisionRequest {
            expect_existing: true,
            ..rewoken(1, 1)
        };
        provision(&tenants, &next).await.unwrap();
    }
}
