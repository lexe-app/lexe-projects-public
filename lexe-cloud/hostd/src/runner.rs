//! What runs tenants: containers on a real host, or nothing at all off one.

use std::{
    collections::{BTreeMap, btree_map::Entry},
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
    storage::{self, DataDisk, OpenError},
    tenants::TenantError,
};

/// How long starting or stopping a container may take.
const SYSTEMCTL_TIMEOUT: Duration = Duration::from_secs(120);

pub enum Runner {
    /// The slots' containers (`host.nix`), on volumes from [`storage`].
    Systemd(SystemdRunner),
    /// For `--platform none`: tenants that exist only in hostd's memory.
    Fake(FakeRunner),
}

pub struct SystemdRunner {
    /// Where the attached data disks are (`--data-disks`).
    data_disks: PathBuf,
}

/// Each data disk is made on first use and then opens only with the key it
/// was made with, so wrong root secrets fail as on a real host.
#[derive(Default)]
pub struct FakeRunner {
    /// Each data disk's key, hashed.
    disks: Mutex<BTreeMap<DataDiskId, sha256::Hash>>,
}

impl Runner {
    /// Stops whatever a previous hostd left in `slots` and deletes the
    /// instance volumes, so hostd starts as a fresh host.
    pub async fn reset(&self, slots: &[String]) -> anyhow::Result<()> {
        match self {
            Self::Systemd(_) => {
                for slot in slots {
                    self.stop(slot).await?;
                }
                storage::remove_instance_volumes()
            }
            Self::Fake(_) => Ok(()),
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
            Self::Fake(fake) => fake.open(req),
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

    /// Stops the container in `slot` and closes its volumes, as far as they
    /// run and are open.
    pub async fn stop(&self, slot: &str) -> anyhow::Result<()> {
        match self {
            Self::Systemd(_) => {
                systemctl("stop", slot).await?;
                storage::close(slot).await
            }
            Self::Fake(_) => Ok(()),
        }
    }

    pub async fn is_running(&self, slot: &str) -> anyhow::Result<bool> {
        match self {
            Self::Systemd(_) => {
                let mut cmd = Command::new("systemctl");
                cmd.args(["is-active", "--quiet", &container_unit(slot)]);
                let output =
                    command::output(cmd, None, SYSTEMCTL_TIMEOUT).await?;
                Ok(output.status.success())
            }
            Self::Fake(_) => Ok(true),
        }
    }
}

impl SystemdRunner {
    pub fn new(data_disks: PathBuf) -> Self {
        Self { data_disks }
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

        systemctl("start", slot).await?;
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

async fn systemctl(verb: &str, slot: &str) -> anyhow::Result<()> {
    let mut cmd = Command::new("systemctl");
    cmd.args([verb, &container_unit(slot)]);
    command::run(cmd, None, SYSTEMCTL_TIMEOUT).await?;
    Ok(())
}

/// nixos-containers' unit for the container named after `slot`.
pub fn container_unit(slot: &str) -> String {
    format!("container@{slot}.service")
}
