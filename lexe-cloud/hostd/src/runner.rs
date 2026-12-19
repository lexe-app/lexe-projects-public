//! What runs containers and their services: containers and units on a real
//! host, or only the services off one.

use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, anyhow};
use lexe_cloud_core::{
    hostd_api::{ProvisionRequest, StartStep},
    ids::{DataDiskId, InstanceId},
    keys::DiskKey,
    provision::DataDiskState,
};
use lexe_sha256::sha256;
use secrecy::ExposeSecret;
use tempfile::TempDir;
use tokio::{process::Command, time::Instant};

use crate::{
    azure::AzureCvm,
    command,
    containers::{ContainerError, DATA_DISK_TIMEOUT},
    desktop::{self, Servers},
    services::{ChildServices, ServiceStart, SystemdServices},
    storage::{self, AttachedDisk, DataDisk, NewVolume, OpenError},
};

/// How many LUNs a VM's data disks may take: 0 to 63 on Azure. hostd refuses
/// the control plane's word of a disk at any other, so [`ToldLuns`] holds at
/// most this many.
pub const MAX_LUNS: u32 = 64;
/// How long the control plane's word of where a data disk attaches holds: it
/// is of use only to a start waiting for the disk, which waits as long.
const TOLD_LUN_TTL: Duration = DATA_DISK_TIMEOUT;
/// How long starting or stopping a container may take.
const SYSTEMCTL_TIMEOUT: Duration = Duration::from_secs(120);

// One per process, so its size doesn't matter.
#[allow(clippy::large_enum_variant)]
pub enum Runner {
    /// The slots' containers and the services' units (`host.nix`), on
    /// volumes from [`storage`].
    Systemd(SystemdRunner),
    /// For `--platform none`: containers that exist only in hostd's memory, and
    /// services that run as hostd's children.
    Fake(FakeRunner),
}

pub struct SystemdRunner {
    /// Where the attached data disks are (`--data-disks`), `lun<n>` for the
    /// disk at LUN `n`.
    data_disks: PathBuf,
    /// Which disk Azure attached for which data disk id.
    azure: Arc<AzureCvm>,
    /// Where the control plane said it attaches data disks, which Azure's
    /// metadata lists only later.
    told_luns: Mutex<ToldLuns>,
    services: SystemdServices,
}

/// The LUNs the control plane said it attaches data disks at, each with when
/// it said so, until the disk's home opens. A disk is at one LUN and a LUN
/// holds one disk, so a word replaces any earlier one for either.
#[derive(Default)]
struct ToldLuns(BTreeMap<u32, (DataDiskId, Instant)>);

/// Each data disk is made on first use and each instance volume when made,
/// and then opens only with the key it was made with, so wrong root secrets
/// fail as on a real host. Instance volumes are empty files, made and
/// placed as on a real host.
pub struct FakeRunner {
    /// Each data disk's key, hashed.
    disks: Mutex<BTreeMap<DataDiskId, sha256::Hash>>,
    /// The key each instance volume was last made with, hashed.
    roots: Mutex<BTreeMap<InstanceId, sha256::Hash>>,
    instances: TempDir,
    /// The data disks attached, or `None` if every one is.
    attached: Mutex<Option<BTreeSet<DataDiskId>>>,
    /// The slots whose (imaginary) container runs.
    containers: Mutex<BTreeSet<String>>,
    services: ChildServices,
    /// What stopped, in order: `service <slot>` and `container <slot>`.
    #[cfg(test)]
    pub stopped: Mutex<Vec<String>>,
    /// Where starts fail: at [`StartStep::Container`] or
    /// [`StartStep::Desktop`].
    #[cfg(test)]
    pub fail_at: Mutex<Option<StartStep>>,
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
        if stopped && let Err(e) = storage::remove_instance_volumes().await {
            tracing::error!("{e:#}");
        }
    }

    /// Stops whatever service a previous hostd left in `slots`, which hold
    /// services alone ([`service_only`](crate::service_only)). A slot that
    /// fails to stop is logged and passed over; a start stops it again first.
    pub async fn reset_services(&self, slots: &[String]) {
        let Self::Systemd(_) = self else { return };
        for slot in slots {
            if let Err(e) = self.stop_service(slot).await {
                tracing::error!("Failed to clear {slot}: {e:#}");
            }
        }
    }

    /// Whether the host has container service `name`.
    pub fn has_service(&self, name: &str) -> bool {
        match self {
            Self::Systemd(systemd) => systemd.services.has(name),
            Self::Fake(fake) => fake.services.has(name),
        }
    }

    /// Starts a container's service in its slot, which must have none running.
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

    /// Makes the instance volume of `req`'s container, for [`Self::open_root`],
    /// unless the host has it already.
    pub async fn make_root(
        &self,
        req: &ProvisionRequest,
    ) -> Result<Option<NewVolume>, ContainerError> {
        let (id, container_id) = (&req.instance_id, &req.container_id);
        let key = req.host_secret.derive_instance_key(id);
        let made = match self {
            Self::Systemd(_) =>
                storage::make_instance_volume(id, container_id, &key).await?,
            Self::Fake(fake) => {
                let made =
                    NewVolume::create(fake.instances.path(), id, container_id)?;
                if made.is_some() {
                    let key_hash = sha256::digest(key.expose_secret());
                    fake.roots.lock().unwrap().insert(*id, key_hash);
                }
                made
            }
        };
        Ok(made)
    }

    /// Opens the instance volume of `req`'s container as the root of its
    /// container in `slot`, which must be stopped: `new` if
    /// [`Self::make_root`] made it for this start, which it returns for
    /// [`Self::bring_home`] to place.
    pub async fn open_root(
        &self,
        slot: &str,
        req: &ProvisionRequest,
        new: Option<NewVolume>,
    ) -> Result<Option<NewVolume>, ContainerError> {
        let id = &req.instance_id;
        let key = req.host_secret.derive_instance_key(id);
        match self {
            Self::Systemd(_) =>
                storage::open_root(slot, id, new.as_ref(), &key).await?,
            Self::Fake(fake) => fake.open_root(id, &key)?,
        }
        Ok(new)
    }

    /// Starts the container in `slot` on its root, which returns once it
    /// has booted as far as it does without its home (`tenant.nix`).
    pub async fn start_container(
        &self,
        slot: &str,
    ) -> Result<(), ContainerError> {
        match self {
            Self::Systemd(_) =>
                systemctl("start", &[container_unit(slot)]).await?,
            Self::Fake(fake) => {
                fake.containers.lock().unwrap().insert(slot.to_owned());
                fake.fails_at(StartStep::Container)?;
            }
        }
        Ok(())
    }

    /// Opens the data disk of `req`'s container, `disk` as
    /// [`Self::find_data_disk`] found it, as the home of its container in
    /// `slot`, places `new`, and brings the home into the container, which
    /// then boots the rest of the way.
    pub async fn bring_home(
        &self,
        slot: &str,
        req: &ProvisionRequest,
        disk: &DataDisk,
        new: Option<NewVolume>,
    ) -> Result<(), ContainerError> {
        // Whether the data disk opens is what shows a wrong root secret, on
        // an instance volume made for this start, which is placed only after.
        match self {
            Self::Systemd(systemd) =>
                systemd.open_home(slot, req, disk).await?,
            Self::Fake(fake) => fake.open_home(req)?,
        }
        if let Some(new) = new {
            new.place()?;
        }
        if let Self::Systemd(_) = self {
            storage::bring_in_home(slot).await?;
        }
        Ok(())
    }

    /// Waits for the desktop of the container in `slot`: it runs once its
    /// client can open it.
    pub async fn wait_for_desktop(
        &self,
        slot: &str,
    ) -> Result<(), ContainerError> {
        match self {
            Self::Systemd(_) =>
                desktop::wait_for_desktop(Servers::Containers, slot).await?,
            Self::Fake(fake) => fake.fails_at(StartStep::Desktop)?,
        }
        Ok(())
    }

    /// What [`Self::bring_home`] would do with data disk `id`: open the
    /// attached disk labelled with it, or format the blank one attached for
    /// it, or neither while neither is attached. Refuses as it would,
    /// before opening anything.
    pub async fn data_disk(
        &self,
        id: &DataDiskId,
    ) -> Result<DataDiskState, ContainerError> {
        let state = match self.find_data_disk(id).await? {
            Some(DataDisk::Labelled(_)) => DataDiskState::Existing,
            Some(DataDisk::Blank(_)) => DataDiskState::Blank,
            None => DataDiskState::Absent,
        };
        Ok(state)
    }

    /// The attached disk labelled `id`, or else the one the cloud attached
    /// for it, if it is blank. `None` while neither is attached, and
    /// [`ContainerError::DiskLookup`] while the cloud can't say which is which.
    /// A fake host's disks have no paths.
    pub async fn find_data_disk(
        &self,
        id: &DataDiskId,
    ) -> Result<Option<DataDisk>, ContainerError> {
        match self {
            Self::Systemd(systemd) => systemd.find_data_disk(id).await,
            Self::Fake(fake) if !fake.is_attached(id) => Ok(None),
            Self::Fake(fake) if fake.disks.lock().unwrap().contains_key(id) =>
                Ok(Some(DataDisk::Labelled(PathBuf::new()))),
            Self::Fake(_) => Ok(Some(DataDisk::Blank(PathBuf::new()))),
        }
    }

    /// Takes the control plane's word that it attaches data disk `id` at
    /// `lun`, below [`MAX_LUNS`], by which [`Self::find_data_disk`] finds the
    /// disk while it is blank. Only a real host looks a disk up by its LUN.
    pub fn tell_data_disk_lun(&self, id: &DataDiskId, lun: u32) {
        if let Self::Systemd(systemd) = self {
            let mut told_luns = systemd.told_luns.lock().unwrap();
            told_luns.tell(*id, lun, Instant::now());
        }
    }

    /// Checks that `req`'s host secret opens its container's data disk, which
    /// is open already.
    pub async fn check_key(
        &self,
        req: &ProvisionRequest,
    ) -> Result<(), ContainerError> {
        match self {
            Self::Systemd(systemd) => systemd.check_key(req).await,
            Self::Fake(fake) => fake.open_home(req),
        }
    }

    /// Stops the service in `slot`, then its container, and closes its
    /// volumes, as far as they run and are open. The service goes first,
    /// as it may be using the container.
    pub async fn stop(&self, slot: &str) -> anyhow::Result<()> {
        self.stop_service(slot).await?;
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

    /// Stops the service in `slot`, if one runs, and removes its files.
    pub async fn stop_service(&self, slot: &str) -> anyhow::Result<()> {
        match self {
            Self::Systemd(systemd) => systemd.services.stop(slot).await?,
            Self::Fake(fake) => fake.services.stop(slot).await?,
        }
        #[cfg(test)]
        self.record_stop("service", slot);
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
    pub fn new(
        data_disks: PathBuf,
        azure: Arc<AzureCvm>,
        services: SystemdServices,
    ) -> Self {
        Self {
            data_disks,
            azure,
            told_luns: Mutex::new(ToldLuns::default()),
            services,
        }
    }

    /// Opens the data disk of `req`'s container, as `found`, as its home in
    /// `slot`. It is looked for where it was found, which needs the cloud no
    /// more.
    async fn open_home(
        &self,
        slot: &str,
        req: &ProvisionRequest,
        found: &DataDisk,
    ) -> Result<(), ContainerError> {
        let id = &req.data_disk_id;
        let disks = storage::attached_disks(&self.data_disks).await?;
        let disk = match found {
            DataDisk::Labelled(_) => storage::labelled_disk(&disks, id),
            DataDisk::Blank(path) => storage::blank_disk(&disks, path, id),
        };
        let disk = match disk.map_err(ContainerError::Conflict)? {
            Some(DataDisk::Blank(_)) if req.expect_existing =>
                return Err(blank_but_expected(id)),
            Some(disk) => disk,
            None => return Err(not_attached(id)),
        };
        let key = req.host_secret.derive_data_disk_key(id);
        storage::open_home(slot, &disk, id, &key).await?;
        // The disk has its label now, so its word has done its work.
        self.told_luns.lock().unwrap().forget(id);
        Ok(())
    }

    async fn check_key(
        &self,
        req: &ProvisionRequest,
    ) -> Result<(), ContainerError> {
        let id = &req.data_disk_id;
        let disks = storage::attached_disks(&self.data_disks).await?;
        let labelled = storage::labelled_disk(&disks, id)
            .map_err(ContainerError::Conflict)?;
        let Some(DataDisk::Labelled(disk)) = labelled else {
            return Err(detached(id));
        };
        let key = req.host_secret.derive_data_disk_key(id);
        storage::test_key(&disk, &key).await?;
        Ok(())
    }

    /// The attached disk labelled `id`, or else the one attached for `id`, at
    /// the LUN the control plane or Azure gives, if it is blank. `None` while
    /// neither is attached.
    async fn find_data_disk(
        &self,
        id: &DataDiskId,
    ) -> Result<Option<DataDisk>, ContainerError> {
        let disks = storage::attached_disks(&self.data_disks).await?;
        let told = self.told_luns.lock().unwrap().lun(id, Instant::now());
        let name = id.azure_disk_name();
        let listed = self.azure.data_disk_lun(&name);
        find_among(&disks, &self.data_disks, id, told, listed).await
    }
}

impl ToldLuns {
    /// Notes the control plane's word, at `now`, that data disk `id` attaches
    /// at `lun`.
    fn tell(&mut self, id: DataDiskId, lun: u32, now: Instant) {
        self.forget(&id);
        self.0.insert(lun, (id, now));
    }

    /// Drops data disk `id`'s word, if it has one.
    fn forget(&mut self, id: &DataDiskId) {
        self.0.retain(|_, (told, _)| told != id);
    }

    /// Data disk `id`'s LUN by the control plane's word, unless the word is
    /// [`TOLD_LUN_TTL`] old at `now`.
    fn lun(&self, id: &DataDiskId, now: Instant) -> Option<u32> {
        self.0.iter().find_map(|(lun, (told, at))| {
            let fresh = now.saturating_duration_since(*at) < TOLD_LUN_TTL;
            (told == id && fresh).then_some(*lun)
        })
    }
}

impl FakeRunner {
    pub fn new(services: ChildServices) -> anyhow::Result<Self> {
        let instances = tempfile::Builder::new()
            .prefix("lexe-cloud-instances")
            .tempdir()
            .context("Failed to create a temporary directory")?;
        Ok(Self {
            disks: Mutex::new(BTreeMap::new()),
            roots: Mutex::new(BTreeMap::new()),
            instances,
            attached: Mutex::new(None),
            containers: Mutex::new(BTreeSet::new()),
            services,
            #[cfg(test)]
            stopped: Mutex::new(Vec::new()),
            #[cfg(test)]
            fail_at: Mutex::new(None),
        })
    }

    /// The instance volumes' files, placed (`<id>.img`) or not (`.new`),
    /// sorted.
    #[cfg(test)]
    pub fn instance_files(&self) -> Vec<String> {
        let entries = std::fs::read_dir(self.instances.path()).unwrap();
        let mut files = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect::<Vec<_>>();
        files.sort();
        files
    }

    /// Detaches every data disk, so that each is attached only once
    /// [`Self::attach`]ed.
    #[cfg(test)]
    pub fn detach_all(&self) {
        *self.attached.lock().unwrap() = Some(BTreeSet::new());
    }

    #[cfg(test)]
    pub fn attach(&self, id: DataDiskId) {
        let mut attached = self.attached.lock().unwrap();
        attached.as_mut().expect("Detached first").insert(id);
    }

    fn is_attached(&self, id: &DataDiskId) -> bool {
        let attached = self.attached.lock().unwrap();
        attached
            .as_ref()
            .is_none_or(|attached| attached.contains(id))
    }

    /// Opens instance volume `id`, with `key`.
    fn open_root(
        &self,
        id: &InstanceId,
        key: &DiskKey,
    ) -> Result<(), ContainerError> {
        let key_hash = sha256::digest(key.expose_secret());
        match self.roots.lock().unwrap().get(id) {
            Some(made_with) if *made_with == key_hash => Ok(()),
            Some(_) => Err(ContainerError::WrongRootSecret),
            None => Err(anyhow!("No instance volume {id}").into()),
        }
    }

    /// Opens the data disk of `req`'s container, formatting it if it is blank.
    fn open_home(&self, req: &ProvisionRequest) -> Result<(), ContainerError> {
        let id = &req.data_disk_id;
        if !self.is_attached(id) {
            return Err(not_attached(id));
        }
        let key = req.host_secret.derive_data_disk_key(id);
        let key_hash = sha256::digest(key.expose_secret());
        let mut disks = self.disks.lock().unwrap();
        match disks.entry(*id) {
            Entry::Vacant(_) if req.expect_existing =>
                Err(blank_but_expected(id)),
            Entry::Vacant(entry) => {
                entry.insert(key_hash);
                Ok(())
            }
            Entry::Occupied(entry) if *entry.get() == key_hash => Ok(()),
            Entry::Occupied(_) => Err(ContainerError::WrongRootSecret),
        }
    }

    /// Fails a start at `step`, if a test asked for it.
    fn fails_at(&self, step: StartStep) -> Result<(), ContainerError> {
        #[cfg(test)]
        if *self.fail_at.lock().unwrap() == Some(step) {
            return Err(anyhow!("Failed at {step}").into());
        }
        let _ = step;
        Ok(())
    }
}

/// Data disk `id` among `disks`, which are in `dir`: the disk labelled `id`,
/// or else the blank one at the LUN the control plane `told`, or else the one
/// at the LUN Azure's metadata gives, which `listed` asks only then, and which
/// must be blank.
async fn find_among(
    disks: &[AttachedDisk],
    dir: &Path,
    id: &DataDiskId,
    told: Option<u32>,
    listed: impl Future<Output = anyhow::Result<Option<u32>>>,
) -> Result<Option<DataDisk>, ContainerError> {
    let labelled =
        storage::labelled_disk(disks, id).map_err(ContainerError::Conflict)?;
    if labelled.is_some() {
        return Ok(labelled);
    }

    // A new disk has no label: it is the one the control plane attached for
    // the id. Any other blank disk may be another container's. The metadata
    // lists a new disk 18 to 59 s after its attach, so the control plane's
    // word finds it sooner; a word that finds no blank disk says nothing.
    let lun_path = |lun: u32| dir.join(format!("lun{lun}"));
    if let Some(lun) = told
        && let Ok(Some(disk)) = storage::blank_disk(disks, &lun_path(lun), id)
    {
        return Ok(Some(disk));
    }
    let Some(lun) = listed.await.map_err(ContainerError::DiskLookup)? else {
        return Ok(None);
    };
    storage::blank_disk(disks, &lun_path(lun), id)
        .map_err(ContainerError::Conflict)
}

impl From<OpenError> for ContainerError {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::WrongKey => Self::WrongRootSecret,
            OpenError::Failed(e) => Self::Failed(e),
        }
    }
}

/// The running container's data disk `id` is no longer attached.
pub fn detached(id: &DataDiskId) -> ContainerError {
    ContainerError::Conflict(format!(
        "The running container's data disk {id} is no longer attached"
    ))
}

fn not_attached(id: &DataDiskId) -> ContainerError {
    ContainerError::Conflict(format!("Data disk {id} is not attached"))
}

fn blank_but_expected(id: &DataDiskId) -> ContainerError {
    ContainerError::Conflict(format!(
        "Data disk {id} is blank, and the request expects one with data"
    ))
}

/// A fake host's runner, with no services.
#[cfg(test)]
impl Default for FakeRunner {
    fn default() -> Self {
        let localhost = std::net::Ipv6Addr::LOCALHOST.into();
        let services = ChildServices::new(BTreeMap::new(), localhost)
            .expect("A temporary directory");
        Self::new(services).expect("A temporary directory")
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

#[cfg(test)]
mod test {
    use std::future;

    use lexe_byte_array::ByteArray;

    use super::*;
    use crate::storage::Signature;

    const DATA_DISKS: &str = "/dev/disk/azure/scsi1";

    fn lun_path(lun: u32) -> PathBuf {
        Path::new(DATA_DISKS).join(format!("lun{lun}"))
    }

    /// Data disk `id` among `disks`, by the control plane's word `told` and
    /// the metadata's `listed`.
    async fn find(
        disks: &[AttachedDisk],
        id: &DataDiskId,
        told: Option<u32>,
        listed: anyhow::Result<Option<u32>>,
    ) -> Result<Option<DataDisk>, ContainerError> {
        let dir = Path::new(DATA_DISKS);
        find_among(disks, dir, id, told, future::ready(listed)).await
    }

    /// The control plane's word finds a new disk while the metadata lists
    /// nothing, or fails. A word that finds none, or a disk that isn't blank,
    /// leaves the metadata to decide, as without one.
    #[tokio::test]
    async fn a_told_lun_finds_a_blank_disk_before_the_metadata() {
        let id = DataDiskId::from_array([0xab; 16]);
        let disk = |lun, signature| AttachedDisk {
            path: lun_path(lun),
            signature,
        };
        let other = Signature::Luks {
            label: Some("cd".repeat(16)),
        };
        let disks = [disk(0, other), disk(1, Signature::Blank)];
        let blank = |lun| Some(DataDisk::Blank(lun_path(lun)));
        let failed = || Err(anyhow!("No metadata"));

        let found = find(&disks, &id, Some(1), Ok(None)).await;
        assert_eq!(found.unwrap(), blank(1));
        let found = find(&disks, &id, Some(1), failed()).await;
        assert_eq!(found.unwrap(), blank(1));

        // A word for another container's disk, or for a LUN with no disk yet,
        // leaves the metadata to decide, as no word does.
        for told in [Some(0), Some(2), None] {
            let found = find(&disks, &id, told, Ok(Some(1))).await;
            assert_eq!(found.unwrap(), blank(1));
            let found = find(&disks, &id, told, Ok(None)).await;
            assert_eq!(found.unwrap(), None);
            let found = find(&disks, &id, told, failed()).await;
            assert!(matches!(found, Err(ContainerError::DiskLookup(_))));
        }
        let found = find(&disks, &id, None, Ok(Some(0))).await;
        assert!(matches!(found, Err(ContainerError::Conflict(_))));

        // The disk labelled with its id comes first.
        let mine = Signature::Luks {
            label: Some(id.to_string()),
        };
        let disks = [disk(1, Signature::Blank), disk(2, mine)];
        let found = find(&disks, &id, Some(1), Ok(Some(1))).await;
        assert_eq!(found.unwrap(), Some(DataDisk::Labelled(lun_path(2))));
    }

    /// A word is for one disk, at one LUN, until another replaces it, it
    /// expires or it is forgotten.
    #[test]
    fn told_luns_keep_the_latest_word_for_each_disk_and_lun() {
        let a = DataDiskId::from_array([1; 16]);
        let b = DataDiskId::from_array([2; 16]);
        let now = Instant::now();
        let mut told_luns = ToldLuns::default();
        told_luns.tell(a, 1, now);
        assert_eq!(told_luns.lun(&a, now), Some(1));
        assert_eq!(told_luns.lun(&b, now), None);

        // A word for the same LUN replaces the first.
        told_luns.tell(b, 1, now);
        assert_eq!(told_luns.lun(&a, now), None);
        assert_eq!(told_luns.lun(&b, now), Some(1));

        // A word for the same disk at another LUN removes the first.
        told_luns.tell(b, 2, now);
        assert_eq!(told_luns.lun(&b, now), Some(2));
        assert_eq!(told_luns.0.len(), 1);

        // It holds only while a start may wait for the disk.
        let expired = now + TOLD_LUN_TTL;
        let last = expired - Duration::from_millis(1);
        assert_eq!(told_luns.lun(&b, last), Some(2));
        assert_eq!(told_luns.lun(&b, expired), None);

        // Forgetting a disk drops its word and no other; forgetting one
        // without a word does nothing.
        told_luns.tell(a, 1, now);
        told_luns.forget(&a);
        assert_eq!(told_luns.lun(&a, now), None);
        assert_eq!(told_luns.lun(&b, now), Some(2));
        told_luns.forget(&a);
        assert_eq!(told_luns.0.len(), 1);
    }
}
