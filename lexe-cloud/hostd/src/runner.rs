//! What runs tenants and their services: containers and units on a real
//! host, or only the services off one.

use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    path::PathBuf,
    sync::Mutex,
    time::Duration,
};

use lexe_cloud_core::{
    hostd_api::ProvisionRequest, ids::DataDiskId, provision::DataDiskState,
};
use lexe_sha256::sha256;
use secrecy::ExposeSecret;
use tokio::process::Command;

use crate::{
    command,
    desktop::{self, Vnc},
    services::{ChildServices, ServiceStart, SystemdServices},
    storage::{self, DataDisk, OpenError},
    tenants::TenantError,
};

/// How long starting or stopping a container may take.
const SYSTEMCTL_TIMEOUT: Duration = Duration::from_secs(120);

// One per process, so its size doesn't matter.
#[allow(clippy::large_enum_variant)]
pub enum Runner {
    /// The slots' containers and the services' units (`host.nix`), on
    /// volumes from [`storage`].
    Systemd(SystemdRunner),
    /// For `--platform none`: tenants that exist only in hostd's memory, and
    /// services that run as hostd's children.
    Fake(FakeRunner),
}

pub struct SystemdRunner {
    /// Where the attached data disks are (`--data-disks`).
    data_disks: PathBuf,
    services: SystemdServices,
}

/// Each data disk is made on first use and then opens only with the key it
/// was made with, so wrong root secrets fail as on a real host.
pub struct FakeRunner {
    /// Each data disk's key, hashed.
    disks: Mutex<BTreeMap<DataDiskId, sha256::Hash>>,
    /// The slots whose (imaginary) container runs.
    containers: Mutex<BTreeSet<String>>,
    services: ChildServices,
    /// What stopped, in order: `service <slot>` and `container <slot>`.
    #[cfg(test)]
    pub stopped: Mutex<Vec<String>>,
}

impl Runner {
    /// Stops whatever a previous hostd left in `slots` and deletes the
    /// instance volumes, so hostd starts as a fresh host. A slot that fails
    /// to stop is logged and passed over, and the instance volumes are then
    /// kept, as one may be open; provisioning stops a slot again before it
    /// uses it.
    pub async fn reset(&self, slots: &[String]) {
        let Self::Systemd(_) = self else { return };
        let mut stopped = true;
        for slot in slots {
            if let Err(e) = self.stop(slot).await {
                tracing::error!("Failed to clear {slot}: {e:#}");
                stopped = false;
            }
        }
        if stopped && let Err(e) = storage::remove_instance_volumes() {
            tracing::error!("{e:#}");
        }
    }

    /// Whether the host has tenant service `name`.
    pub fn has_service(&self, name: &str) -> bool {
        match self {
            Self::Systemd(systemd) => systemd.services.has(name),
            Self::Fake(fake) => fake.services.has(name),
        }
    }

    /// Starts a tenant's service in its slot, which must have none running.
    pub async fn start_service(
        &self,
        start: ServiceStart<'_>,
    ) -> anyhow::Result<()> {
        match self {
            Self::Systemd(systemd) => systemd.services.start(start).await,
            Self::Fake(fake) => fake.services.start(start),
        }
    }

    pub async fn service_running(
        &self,
        slot: &str,
        name: &str,
    ) -> anyhow::Result<bool> {
        match self {
            Self::Systemd(systemd) =>
                systemd.services.is_running(slot, name).await,
            Self::Fake(fake) => fake.services.is_running(slot, name),
        }
    }

    /// Opens the volumes of `req`'s tenant and starts its container in
    /// `slot`, which must be stopped.
    pub async fn start(
        &self,
        slot: &str,
        req: &ProvisionRequest,
    ) -> Result<(), TenantError> {
        match self {
            Self::Systemd(systemd) => systemd.start(slot, req).await,
            Self::Fake(fake) => {
                fake.open(req)?;
                fake.containers.lock().unwrap().insert(slot.to_owned());
                Ok(())
            }
        }
    }

    /// What [`Self::start`] would do with data disk `id`: open the attached
    /// disk labelled with it, or format the blank one. Refuses as `start`
    /// would, before opening anything.
    pub async fn data_disk(
        &self,
        id: &DataDiskId,
    ) -> Result<DataDiskState, TenantError> {
        match self {
            Self::Systemd(systemd) =>
                match systemd.find_data_disk(id, false).await? {
                    DataDisk::Labelled(_) => Ok(DataDiskState::Existing),
                    DataDisk::Blank(_) => Ok(DataDiskState::Blank),
                },
            Self::Fake(fake) => {
                let exists = fake.disks.lock().unwrap().contains_key(id);
                Ok(if exists {
                    DataDiskState::Existing
                } else {
                    DataDiskState::Blank
                })
            }
        }
    }

    /// Checks that `req`'s host secret opens its tenant's data disk, which is
    /// open already.
    pub async fn check_key(
        &self,
        req: &ProvisionRequest,
    ) -> Result<(), TenantError> {
        match self {
            Self::Systemd(systemd) => systemd.check_key(req).await,
            Self::Fake(fake) => fake.open(req),
        }
    }

    /// Stops the service in `slot`, then its container, and closes its
    /// volumes, as far as they run and are open. The service goes first,
    /// as it may be using the container.
    pub async fn stop(&self, slot: &str) -> anyhow::Result<()> {
        match self {
            Self::Systemd(systemd) => systemd.services.stop(slot).await?,
            Self::Fake(fake) => fake.services.stop(slot).await?,
        }
        #[cfg(test)]
        self.record_stop("service", slot);

        match self {
            Self::Systemd(_) => {
                systemctl("stop", &[container_unit(slot)]).await?;
                storage::close(slot).await?;
            }
            Self::Fake(fake) => {
                fake.containers.lock().unwrap().remove(slot);
            }
        }
        #[cfg(test)]
        self.record_stop("container", slot);
        Ok(())
    }

    /// Whether the container in `slot` runs.
    pub async fn is_running(&self, slot: &str) -> anyhow::Result<bool> {
        match self {
            Self::Systemd(_) => is_active(&container_unit(slot)).await,
            Self::Fake(fake) =>
                Ok(fake.containers.lock().unwrap().contains(slot)),
        }
    }

    #[cfg(test)]
    fn record_stop(&self, what: &str, slot: &str) {
        if let Self::Fake(fake) = self {
            fake.stopped.lock().unwrap().push(format!("{what} {slot}"));
        }
    }
}

impl SystemdRunner {
    pub fn new(data_disks: PathBuf, services: SystemdServices) -> Self {
        Self {
            data_disks,
            services,
        }
    }

    async fn start(
        &self,
        slot: &str,
        req: &ProvisionRequest,
    ) -> Result<(), TenantError> {
        // The data disk first: whether it opens is what shows a wrong root
        // secret, before anything else is touched.
        let id = &req.data_disk_id;
        let disk = self.find_data_disk(id, req.expect_existing).await?;
        let key = req.host_secret.derive_data_disk_key(id);
        storage::open_home(slot, &disk, id, &key).await?;

        let key = req.host_secret.derive_instance_key(&req.instance_id);
        storage::open_root(slot, &req.instance_id, &key).await?;

        systemctl("start", &[container_unit(slot)]).await?;
        // The container is up before its desktop is; the tenant runs once
        // its client can open the desktop.
        desktop::wait_for_desktop(Vnc::Containers, slot).await?;
        Ok(())
    }

    async fn check_key(
        &self,
        req: &ProvisionRequest,
    ) -> Result<(), TenantError> {
        let id = &req.data_disk_id;
        let disk = self.find_data_disk(id, req.expect_existing).await?;
        let DataDisk::Labelled(disk) = disk else {
            return Err(detached(id));
        };
        let key = req.host_secret.derive_data_disk_key(id);
        storage::test_key(&disk, &key).await?;
        Ok(())
    }

    async fn find_data_disk(
        &self,
        id: &DataDiskId,
        expect_existing: bool,
    ) -> Result<DataDisk, TenantError> {
        let disks = storage::attached_disks(&self.data_disks).await?;
        storage::select_data_disk(&disks, id, expect_existing)
            .map_err(TenantError::Conflict)
    }
}

impl FakeRunner {
    pub fn new(services: ChildServices) -> Self {
        Self {
            disks: Mutex::new(BTreeMap::new()),
            containers: Mutex::new(BTreeSet::new()),
            services,
            #[cfg(test)]
            stopped: Mutex::new(Vec::new()),
        }
    }

    fn open(&self, req: &ProvisionRequest) -> Result<(), TenantError> {
        let key = req.host_secret.derive_data_disk_key(&req.data_disk_id);
        let key_hash = sha256::digest(key.expose_secret());
        let mut disks = self.disks.lock().unwrap();
        match disks.entry(req.data_disk_id) {
            Entry::Vacant(_) if req.expect_existing => {
                let id = req.data_disk_id;
                Err(TenantError::Conflict(format!(
                    "No data disk {id}, and the request expects one"
                )))
            }
            Entry::Vacant(entry) => {
                entry.insert(key_hash);
                Ok(())
            }
            Entry::Occupied(entry) if *entry.get() == key_hash => Ok(()),
            Entry::Occupied(_) => Err(TenantError::WrongRootSecret),
        }
    }
}

impl From<OpenError> for TenantError {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::WrongKey => Self::WrongRootSecret,
            OpenError::Failed(e) => Self::Failed(e),
        }
    }
}

/// The running tenant's data disk `id` is no longer attached.
pub fn detached(id: &DataDiskId) -> TenantError {
    TenantError::Conflict(format!(
        "The running tenant's data disk {id} is no longer attached"
    ))
}

/// A fake host's runner, with no services.
#[cfg(test)]
impl Default for FakeRunner {
    fn default() -> Self {
        let localhost = std::net::Ipv6Addr::LOCALHOST.into();
        let services = ChildServices::new(BTreeMap::new(), localhost)
            .expect("A temporary directory");
        Self::new(services)
    }
}

/// `systemctl <verb> <units>...`.
pub async fn systemctl(verb: &str, units: &[String]) -> anyhow::Result<()> {
    let mut cmd = Command::new("systemctl");
    cmd.arg(verb).args(units);
    command::run(cmd, None, SYSTEMCTL_TIMEOUT).await?;
    Ok(())
}

/// Whether `unit` is active.
pub async fn is_active(unit: &str) -> anyhow::Result<bool> {
    let mut cmd = Command::new("systemctl");
    cmd.args(["is-active", "--quiet", unit]);
    let output = command::output(cmd, None, SYSTEMCTL_TIMEOUT).await?;
    Ok(output.status.success())
}

/// nixos-containers' unit for the container named after `slot`.
pub fn container_unit(slot: &str) -> String {
    format!("container@{slot}.service")
}
