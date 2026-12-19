//! A container's two encrypted volumes, open only while it runs:
//!
//! - its home: the data disk, an attached managed disk holding LUKS2 labelled
//!   with its [`DataDiskId`]. Mounted under [`HOMES_DIR`], and brought into the
//!   running container as `/home/agent` ([`bring_in_home`]). It outlives hosts
//!   and instances.
//! - its root: the instance volume, a LUKS2 file in [`INSTANCES_DIR`] mounted
//!   as the container's root directory. Disposable. It is made ahead of the
//!   start that first needs it ([`NewVolume`]).
//!
//! Both hold ext4. Their keys reach `cryptsetup` on its stdin, so only
//! ciphertext is ever written to a disk. A home whose disk grew while
//! detached has its ext4 grown as it opens, if it can be, and one with
//! blocks reserved for root has them freed ([`open_home`]).

use std::{
    fs::{self, DirBuilder, File, Permissions},
    io::{ErrorKind, Seek, SeekFrom},
    os::unix::fs::{self as unix_fs, DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, ensure};
use lexe_cloud_core::{
    ids::{ContainerId, DataDiskId, InstanceId},
    keys::DiskKey,
};
use secrecy::ExposeSecret;
use tokio::process::Command;

use crate::command;

/// Instance volumes, `<instance_id>.img`, and those made ahead of a start,
/// `<instance_id>.<container_id>.new`.
const INSTANCES_DIR: &str = "/var/lib/lexe-cloud/instances";
/// Where instance volumes are mapped while they are made,
/// `<prefix><container_id>`.
const NEW_MAPPING_PREFIX: &str = "lexe-cloud-new-";
/// nixos-containers' root directories, `<slot>`.
const CONTAINERS_DIR: &str = "/var/lib/nixos-containers";
/// Data disk mountpoints, `<slot>`.
const HOMES_DIR: &str = "/run/lexe-cloud/homes";
/// nspawn's mount tunnels, `<slot>`: what is mounted in one shows in the
/// slot's container under `/run/host/incoming`. `host.nix` lets container
/// root reach into it, and `tenant.nix` takes the home from there.
const TUNNELS_DIR: &str = "/run/systemd/nspawn/propagate";

/// An instance volume's size. The file is sparse, so it takes host disk
/// space only as the container writes.
const INSTANCE_VOLUME_SIZE: u64 = 8 << 30;
/// How an instance volume is made and mounted, cheaper than a data disk.
/// None outlives a crash: hostd deletes them all as it starts, and only it
/// opens them. So it needs no journal, which mkfs would zero (64 MiB), and
/// its inode tables need no zeroing, which only an fsck after a crash relies
/// on, and which the kernel would otherwise do as the container boots
/// (128 MiB). It has one key, and so a keyslots area for one, which fits
/// cryptsetup's 512-bit volume key, in place of the 16 MiB luksFormat
/// would zero.
const INSTANCE_LUKS_ARGS: &[&str] = &["--luks2-keyslots-size", "256k"];
const INSTANCE_MKFS_ARGS: &[&str] = &["-O", "^has_journal"];
const INSTANCE_MOUNT_ARGS: &[&str] = &["-o", "noinit_itable"];
/// A home's ext4 reserves no blocks for root, of which mkfs.ext4 reserves 5%
/// by default. The container's system is on its instance volume, so root
/// writes nothing to a home, and the agent could never use those blocks.
const HOME_MKFS_ARGS: &[&str] = &["-m", "0"];
/// The container's `agent` user (`tenant.nix`), who owns its home.
const AGENT_UID: u32 = 1000;
/// `cryptsetup`'s exit status for a key that opens no key slot.
const CRYPTSETUP_EXIT_EPERM: i32 = 2;
/// How long one storage command may take.
const TIMEOUT: Duration = Duration::from_secs(60);

/// A disk attached to the host, and what is on it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachedDisk {
    pub path: PathBuf,
    pub signature: Signature,
}

/// What `blkid` finds on a disk.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Signature {
    /// No partition table or filesystem: a new managed disk.
    Blank,
    Luks {
        label: Option<String>,
    },
    /// Anything else, which hostd leaves alone.
    Other,
}

/// The attached disk to open as a container's home.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DataDisk {
    /// LUKS2 labelled with the container's data disk id.
    Labelled(PathBuf),
    /// Blank and attached for the container's data disk, so it becomes it.
    Blank(PathBuf),
}

/// Why a volume did not open.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("The key opens none of the volume's key slots")]
    WrongKey,
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

/// An instance volume made ahead of its container's start, under a name no
/// start opens until it is [placed](Self::place). Dropped unplaced, it is
/// deleted, so that a start that fails or sleeps first leaves none behind.
#[derive(Debug)]
pub struct NewVolume {
    /// `<instance_id>.<container_id>.new`.
    path: PathBuf,
    /// Where it is placed, `<instance_id>.img`.
    placed: PathBuf,
}

/// A LUKS2 volume's device-mapper mapping, `/dev/mapper/<name>` while open.
struct Mapping {
    name: String,
}

/// A volume of a slot: its mapping and where it mounts.
struct Volume {
    mapping: Mapping,
    mountpoint: PathBuf,
}

/// The whole disks in `dir`, each probed. On Azure, `dir` is
/// `/dev/disk/azure/scsi1`, which holds a `lun<n>` link per data disk.
pub async fn attached_disks(dir: &Path) -> anyhow::Result<Vec<AttachedDisk>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        // udev creates it with the first data disk.
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).context("Failed to list attached disks"),
    };

    let mut disks = Vec::new();
    for entry in entries {
        let path = entry.context("Failed to list attached disks")?.path();
        let is_partition = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().contains("-part"));
        if is_partition {
            continue;
        }
        let signature = probe(&path)
            .await
            .with_context(|| format!("Failed to probe {}", path.display()))?;
        disks.push(AttachedDisk { path, signature });
    }
    Ok(disks)
}

/// The disk labelled `id`, if one is attached. Several are a conflict.
pub fn labelled_disk(
    disks: &[AttachedDisk],
    id: &DataDiskId,
) -> Result<Option<DataDisk>, String> {
    let label = id.to_string();
    let labelled = disks
        .iter()
        .filter(|disk| match &disk.signature {
            Signature::Luks { label: Some(l) } => *l == label,
            _ => false,
        })
        .collect::<Vec<_>>();
    match labelled.as_slice() {
        [] => Ok(None),
        [disk] => Ok(Some(DataDisk::Labelled(disk.path.clone()))),
        labelled => Err(format!(
            "{} attached disks are labelled {label}",
            labelled.len()
        )),
    }
}

/// The disk at `path`, which the cloud attached for data disk `id`, if it
/// is attached yet. It must be blank, as `id` labels no attached disk.
pub fn blank_disk(
    disks: &[AttachedDisk],
    path: &Path,
    id: &DataDiskId,
) -> Result<Option<DataDisk>, String> {
    match disks.iter().find(|disk| disk.path == path) {
        None => Ok(None),
        Some(AttachedDisk {
            signature: Signature::Blank,
            ..
        }) => Ok(Some(DataDisk::Blank(path.to_owned()))),
        Some(_) => Err(format!(
            "The disk attached for data disk {id}, {}, is neither blank nor \
             labelled with its id",
            path.display()
        )),
    }
}

/// Checks that `key` opens the LUKS2 volume on `disk`, without opening it.
pub async fn test_key(disk: &Path, key: &DiskKey) -> Result<(), OpenError> {
    let mut cmd = Command::new("cryptsetup");
    cmd.args(["open", "--test-passphrase", "--type", "luks2"])
        .args(["--key-file", "-"])
        .arg(disk);
    cryptsetup_open(cmd, key).await
}

/// Opens the data disk as the home of the container in `slot`, formatting it
/// first if it is blank, and mounts it, its ext4 grown to fill the disk. A
/// home whose ext4 fails to grow, or to free its blocks reserved for root,
/// opens as it was, with a warning.
pub async fn open_home(
    slot: &str,
    disk: &DataDisk,
    id: &DataDiskId,
    key: &DiskKey,
) -> Result<(), OpenError> {
    let home = Volume::home(slot);
    match disk {
        DataDisk::Labelled(disk) => {
            home.mapping.open(disk, key).await?;
            if let Err(e) = free_reserve(&home, id).await {
                tracing::warn!(
                    "Failed to free data disk {id}'s blocks reserved for \
                     root: {e:#}"
                );
            }
        }
        DataDisk::Blank(disk) => {
            home.mapping.create(disk, key, &[], HOME_MKFS_ARGS).await?;
            // Labelled only once it has a filesystem, so a disk whose
            // formatting was cut short is never taken for one with data.
            let mut cmd = Command::new("cryptsetup");
            cmd.args(["config", "--label", &id.to_string()]).arg(disk);
            command::run(cmd, None, TIMEOUT).await?;
        }
    }

    home.mount(&["-o", "nosuid,nodev"]).await?;
    if let DataDisk::Labelled(_) = disk
        && let Err(e) = grow_home(&home, id).await
    {
        tracing::warn!("Failed to grow data disk {id}'s file system: {e:#}");
    }
    // It is brought into the container idmapped, so uid 1000 on disk is the
    // container's `agent` whichever slot it runs in.
    let mountpoint = &home.mountpoint;
    unix_fs::chown(mountpoint, Some(AGENT_UID), Some(AGENT_UID))
        .context("Failed to chown the home")?;
    fs::set_permissions(mountpoint, Permissions::from_mode(0o700))
        .context("Failed to chmod the home")?;
    Ok(())
}

/// Grows the ext4 on `home`, data disk `id`'s, mounted, to fill its mapping
/// if it is smaller, as it is once the disk has grown while detached.
/// LUKS2's data segment is dynamic, ending where the disk ends, so the
/// mapping, opened since, has the disk's new size already.
async fn grow_home(home: &Volume, id: &DataDiskId) -> anyhow::Result<()> {
    let device = home.mapping.device();
    let Ext4Header {
        blocks, block_size, ..
    } = ext4_header(&device).await?;
    let mapped = File::open(&device)
        .and_then(|mut file| file.seek(SeekFrom::End(0)))
        .context("Failed to read the home's size")?;
    if mapped / block_size <= blocks {
        return Ok(());
    }

    // Online, as it is mounted.
    let mut cmd = Command::new("resize2fs");
    cmd.arg(&device);
    command::run(cmd, None, TIMEOUT).await?;
    let grown = ext4_header(&device).await?.blocks;
    let mib = |blocks: u64| (blocks * block_size) >> 20;
    let (from, to) = (mib(blocks), mib(grown));
    tracing::info!("Grew data disk {id}'s file system from {from} to {to} MiB");
    Ok(())
}

/// Frees the blocks for root that a home made before [`HOME_MKFS_ARGS`]
/// reserves, changing only its superblock. `home`, data disk `id`'s, is open
/// and not mounted.
async fn free_reserve(home: &Volume, id: &DataDiskId) -> anyhow::Result<()> {
    let device = home.mapping.device();
    let Ext4Header {
        block_size,
        reserved,
        ..
    } = ext4_header(&device).await?;
    if reserved == 0 {
        return Ok(());
    }

    let mut cmd = Command::new("tune2fs");
    cmd.args(["-m", "0"]).arg(&device);
    command::run(cmd, None, TIMEOUT).await?;
    let mib = (reserved * block_size) >> 20;
    tracing::info!("Freed {mib} MiB of data disk {id} reserved for root");
    Ok(())
}

/// What hostd reads of an ext4's superblock.
#[derive(Debug, Eq, PartialEq)]
struct Ext4Header {
    blocks: u64,
    block_size: u64,
    /// Blocks only root may use.
    reserved: u64,
}

/// The superblock of the ext4 on `device`.
async fn ext4_header(device: &Path) -> anyhow::Result<Ext4Header> {
    let mut cmd = Command::new("dumpe2fs");
    cmd.arg("-h").arg(device);
    let header = command::run(cmd, None, TIMEOUT).await?;
    parse_ext4_header(&String::from_utf8_lossy(&header))
}

/// Parses `dumpe2fs -h`: `Name: value` lines.
fn parse_ext4_header(header: &str) -> anyhow::Result<Ext4Header> {
    let field = |name: &str| {
        let value = header.lines().find_map(|line| {
            line.strip_prefix(name)?
                .strip_prefix(':')?
                .trim()
                .parse()
                .ok()
        });
        value.with_context(|| format!("dumpe2fs gave no {name}"))
    };
    Ok(Ext4Header {
        blocks: field("Block count")?,
        block_size: field("Block size")?,
        reserved: field("Reserved block count")?,
    })
}

/// Makes instance volume `id` for container `container_id`, keyed with `key`,
/// unless the host has it already.
pub async fn make_instance_volume(
    id: &InstanceId,
    container_id: &ContainerId,
    key: &DiskKey,
) -> anyhow::Result<Option<NewVolume>> {
    let dir = Path::new(INSTANCES_DIR);
    let Some(new) = NewVolume::create(dir, id, container_id)? else {
        return Ok(None);
    };
    let mapping = Mapping {
        name: format!("{NEW_MAPPING_PREFIX}{container_id}"),
    };
    let (luks_args, mkfs_args) = (INSTANCE_LUKS_ARGS, INSTANCE_MKFS_ARGS);
    let made = mapping.create(&new.path, key, luks_args, mkfs_args).await;
    // Whether or not it was made, as it may be open.
    let closed = mapping.close().await;
    made.and(closed)
        .context("Failed to make the instance volume")?;
    Ok(Some(new))
}

/// Opens instance volume `id` as the root of the container in `slot`, and
/// mounts it: `new`, unplaced, if the host had none when the start began.
pub async fn open_root(
    slot: &str,
    id: &InstanceId,
    new: Option<&NewVolume>,
    key: &DiskKey,
) -> Result<(), OpenError> {
    let path = new.map_or_else(
        || instance_volume(Path::new(INSTANCES_DIR), id),
        |new| new.path.clone(),
    );
    let root = Volume::root(slot);
    root.mapping.open(&path, key).await?;
    root.mount(INSTANCE_MOUNT_ARGS).await?;
    Ok(())
}

/// Brings the home of the container in `slot`, open, into its running
/// container, through the container's mount tunnel: idmapped with the
/// container's user namespace, and marked with a file beside it once
/// there, which `tenant.nix` waits for.
pub async fn bring_in_home(slot: &str) -> anyhow::Result<()> {
    let mut cmd = Command::new("machinectl");
    cmd.args(["show", "--property=Leader", "--value", slot]);
    let leader = command::run(cmd, None, TIMEOUT).await?;
    let leader = String::from_utf8_lossy(&leader)
        .trim()
        .parse::<u32>()
        .context("Failed to find the container's leader")?;

    // Only the data disk: the directory under it would keep the container's
    // files in the clear.
    let source = Volume::home(slot).mountpoint;
    ensure!(is_mounted(&source).await?, "The home is not mounted");

    // Not recursive: the tunnel is there only while the container runs.
    let (home, ready) = tunnel(slot);
    DirBuilder::new()
        .mode(0o700)
        .create(&home)
        .context("Failed to create the home's mountpoint in the tunnel")?;
    let mut cmd = Command::new("mount");
    cmd.args(["--bind", "-o"])
        .arg(format!("X-mount.idmap=/proc/{leader}/ns/user"))
        .arg(&source)
        .arg(&home);
    command::run(cmd, None, TIMEOUT).await?;
    File::create(&ready).context("Failed to mark the home brought in")?;
    Ok(())
}

/// Unmounts and closes the volumes of the container in `slot`, as far as they
/// are mounted and open, once its container has stopped.
pub async fn close(slot: &str) -> anyhow::Result<()> {
    // The home's copy in the tunnel holds the data disk open, and the mark
    // would bring in a home at the container's next boot.
    let (home, ready) = tunnel(slot);
    unmount(&home).await?;
    for removed in [fs::remove_file(&ready), fs::remove_dir(&home)] {
        match removed {
            Err(e) if e.kind() != ErrorKind::NotFound =>
                return Err(e).context("Failed to clear the mount tunnel"),
            _ => (),
        }
    }

    for volume in [Volume::home(slot), Volume::root(slot)] {
        volume.close().await?;
    }
    Ok(())
}

/// Deletes every instance volume, closing first those a hostd that stopped
/// while it made them left open. Slots' must all be closed.
pub async fn remove_instance_volumes() -> anyhow::Result<()> {
    let mappings = match fs::read_dir("/dev/mapper") {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).context("Failed to list mappings"),
    };
    for entry in mappings {
        let name = entry.context("Failed to list mappings")?.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(NEW_MAPPING_PREFIX) {
            let name = name.into_owned();
            Mapping { name }.close().await?;
        }
    }

    match fs::remove_dir_all(INSTANCES_DIR) {
        Err(e) if e.kind() != ErrorKind::NotFound =>
            Err(e).context("Failed to remove instance volumes"),
        _ => Ok(()),
    }
}

/// Where instance volume `id` is in `dir`, once placed.
fn instance_volume(dir: &Path, id: &InstanceId) -> PathBuf {
    dir.join(format!("{id}.img"))
}

/// Where [`bring_in_home`] mounts the home of the container in `slot`, in its
/// container's mount tunnel, and the file it marks it with.
fn tunnel(slot: &str) -> (PathBuf, PathBuf) {
    let tunnel = Path::new(TUNNELS_DIR).join(slot);
    (tunnel.join("home"), tunnel.join("home.ready"))
}

impl NewVolume {
    /// A new sparse file in `dir` for instance volume `id`, made by container
    /// `container_id`, unless `dir` has the volume already.
    pub fn create(
        dir: &Path,
        id: &InstanceId,
        container_id: &ContainerId,
    ) -> anyhow::Result<Option<Self>> {
        let placed = instance_volume(dir, id);
        if placed.exists() {
            return Ok(None);
        }
        create_private_dir(dir)?;
        let new = Self {
            path: dir.join(format!("{id}.{container_id}.new")),
            placed,
        };
        File::create_new(&new.path)
            .and_then(|file| file.set_len(INSTANCE_VOLUME_SIZE))
            .context("Failed to create the instance volume")?;
        Ok(Some(new))
    }

    /// Renames it to where starts open the instance volume, unless one is
    /// there already, which is kept. An open volume stays open.
    pub fn place(self) -> anyhow::Result<()> {
        if !self.placed.exists() {
            fs::rename(&self.path, &self.placed)
                .context("Failed to place the instance volume")?;
        }
        Ok(())
    }
}

impl Drop for NewVolume {
    fn drop(&mut self) {
        match fs::remove_file(&self.path) {
            // Placed.
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            Err(e) =>
                tracing::error!("Failed to delete {}: {e}", self.path.display()),
            Ok(()) => (),
        }
    }
}

impl Volume {
    fn home(slot: &str) -> Self {
        Self {
            mapping: Mapping {
                name: format!("lexe-cloud-{slot}-home"),
            },
            mountpoint: Path::new(HOMES_DIR).join(slot),
        }
    }

    fn root(slot: &str) -> Self {
        Self {
            mapping: Mapping {
                name: format!("lexe-cloud-{slot}-root"),
            },
            mountpoint: Path::new(CONTAINERS_DIR).join(slot),
        }
    }

    async fn mount(&self, args: &[&str]) -> anyhow::Result<()> {
        create_private_dir(&self.mountpoint)?;
        let mut cmd = Command::new("mount");
        cmd.args(args)
            .arg(self.mapping.device())
            .arg(&self.mountpoint);
        command::run(cmd, None, TIMEOUT).await?;
        Ok(())
    }

    async fn close(&self) -> anyhow::Result<()> {
        unmount(&self.mountpoint).await?;
        self.mapping.close().await
    }
}

/// Unmounts what is mounted at `mountpoint`, if anything.
async fn unmount(mountpoint: &Path) -> anyhow::Result<()> {
    if is_mounted(mountpoint).await? {
        let mut cmd = Command::new("umount");
        cmd.arg(mountpoint);
        command::run(cmd, None, TIMEOUT).await?;
    }
    Ok(())
}

async fn is_mounted(path: &Path) -> anyhow::Result<bool> {
    if !path.exists() {
        return Ok(false);
    }
    let mut cmd = Command::new("mountpoint");
    cmd.arg("--quiet").arg(path);
    let output = command::output(cmd, None, TIMEOUT).await?;
    match output.status.code() {
        Some(0) => Ok(true),
        // Not a mountpoint.
        Some(32) => Ok(false),
        _ => Err(command::failed("mountpoint", &output)),
    }
}

impl Mapping {
    fn device(&self) -> PathBuf {
        Path::new("/dev/mapper").join(&self.name)
    }

    /// Opens the LUKS2 volume on `backing`, a disk or a file.
    async fn open(
        &self,
        backing: &Path,
        key: &DiskKey,
    ) -> Result<(), OpenError> {
        let mut cmd = Command::new("cryptsetup");
        cmd.args(["open", "--type", "luks2", "--key-file", "-"])
            .arg(backing)
            .arg(&self.name);
        cryptsetup_open(cmd, key).await
    }

    /// Formats `backing` as LUKS2, opens it and makes an ext4 filesystem
    /// inside, with these further arguments to `cryptsetup luksFormat` and
    /// `mkfs.ext4`.
    async fn create(
        &self,
        backing: &Path,
        key: &DiskKey,
        luks_args: &[&str],
        mkfs_args: &[&str],
    ) -> anyhow::Result<()> {
        // The key is 512 random bits, so a slow, memory-hard KDF would buy
        // nothing.
        let mut cmd = Command::new("cryptsetup");
        cmd.args(["luksFormat", "--batch-mode", "--type", "luks2"])
            .args(["--pbkdf", "pbkdf2", "--pbkdf-force-iterations", "1000"])
            .args(luks_args)
            .args(["--key-file", "-"])
            .arg(backing);
        command::run(cmd, Some(key.expose_secret()), TIMEOUT).await?;
        self.open(backing, key)
            .await
            .context("Failed to open the new volume")?;

        let mut cmd = Command::new("mkfs.ext4");
        cmd.arg("-q").args(mkfs_args).arg(self.device());
        command::run(cmd, None, TIMEOUT).await?;
        Ok(())
    }

    /// Closes it, if open.
    async fn close(&self) -> anyhow::Result<()> {
        if self.device().exists() {
            let mut cmd = Command::new("cryptsetup");
            cmd.args(["close", &self.name]);
            command::run(cmd, None, TIMEOUT).await?;
        }
        Ok(())
    }
}

/// What is on `device`, by `blkid`'s low-level probe.
async fn probe(device: &Path) -> anyhow::Result<Signature> {
    let mut cmd = Command::new("blkid");
    cmd.args(["--probe", "--output", "export"]).arg(device);
    let output = command::output(cmd, None, TIMEOUT).await?;
    match output.status.code() {
        Some(0) =>
            Ok(Signature::parse(&String::from_utf8_lossy(&output.stdout))),
        // Nothing found.
        Some(2) => Ok(Signature::Blank),
        _ => Err(command::failed("blkid", &output)),
    }
}

/// Runs a `cryptsetup open` that reads `key` from stdin.
async fn cryptsetup_open(cmd: Command, key: &DiskKey) -> Result<(), OpenError> {
    let output =
        command::output(cmd, Some(key.expose_secret()), TIMEOUT).await?;
    match output.status.code() {
        Some(0) => Ok(()),
        Some(CRYPTSETUP_EXIT_EPERM) => Err(OpenError::WrongKey),
        _ => Err(OpenError::Failed(command::failed("cryptsetup", &output))),
    }
}

pub fn create_private_dir(dir: &Path) -> anyhow::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .with_context(|| format!("Failed to create {}", dir.display()))
}

impl Signature {
    /// Parses `blkid --output export`: `KEY=value` lines.
    fn parse(export: &str) -> Self {
        let field = |key: &str| {
            export.lines().find_map(|line| {
                line.strip_prefix(key)
                    .and_then(|rest| rest.strip_prefix('='))
            })
        };
        match field("TYPE") {
            Some("crypto_LUKS") => Self::Luks {
                label: field("LABEL").map(str::to_owned),
            },
            _ => Self::Other,
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;

    use super::*;

    #[test]
    fn parses_blkid_export() {
        let luks = "DEVNAME=/dev/sdc\nUUID=0f1e\nLABEL=ab12\nVERSION=2\n\
                    TYPE=crypto_LUKS\n";
        assert_eq!(
            Signature::parse(luks),
            Signature::Luks {
                label: Some("ab12".to_owned())
            },
        );
        let unlabelled = "DEVNAME=/dev/sdc\nVERSION=2\nTYPE=crypto_LUKS\n";
        assert_eq!(
            Signature::parse(unlabelled),
            Signature::Luks { label: None },
        );
        let gpt = "DEVNAME=/dev/sdc\nPTUUID=1234\nPTTYPE=gpt\n";
        assert_eq!(Signature::parse(gpt), Signature::Other);
        let ext4 = "DEVNAME=/dev/sdc\nUUID=1234\nTYPE=ext4\n";
        assert_eq!(Signature::parse(ext4), Signature::Other);
    }

    #[test]
    fn parses_dumpe2fs_header() {
        let header = "Filesystem volume name:   <none>\n\
                      Inode count:              524288\n\
                      Block count:              2093056\n\
                      Reserved block count:     104652\n\
                      Free blocks:              2026123\n\
                      Block size:               4096\n\
                      Fragment size:            4096\n";
        let expected = Ext4Header {
            blocks: 2093056,
            block_size: 4096,
            reserved: 104652,
        };
        assert_eq!(parse_ext4_header(header).unwrap(), expected);
        parse_ext4_header("Block size: 4096\n").unwrap_err();
    }

    #[test]
    fn selects_the_labelled_disk_or_the_blank_one_attached_for_it() {
        let id = DataDiskId::from_array([0xab; 16]);
        let path =
            |lun: u8| PathBuf::from(format!("/dev/disk/azure/scsi1/lun{lun}"));
        let disk = |lun: u8, signature| AttachedDisk {
            path: path(lun),
            signature,
        };
        let mine = || Signature::Luks {
            label: Some(id.to_string()),
        };
        let other = || Signature::Luks {
            label: Some("cd".repeat(16)),
        };

        let disks =
            [disk(0, other()), disk(1, Signature::Blank), disk(2, mine())];
        assert_eq!(
            labelled_disk(&disks, &id),
            Ok(Some(DataDisk::Labelled(path(2)))),
        );
        let twice = [disk(0, mine()), disk(1, mine())];
        labelled_disk(&twice, &id).unwrap_err();
        assert_eq!(labelled_disk(&disks[..2], &id), Ok(None));

        // Only the blank disk attached for it, never another blank one.
        assert_eq!(
            blank_disk(&disks, &path(1), &id),
            Ok(Some(DataDisk::Blank(path(1)))),
        );
        assert_eq!(blank_disk(&disks, &path(3), &id), Ok(None));
        blank_disk(&disks, &path(0), &id).unwrap_err();
        let gpt = [disk(1, Signature::Other)];
        blank_disk(&gpt, &path(1), &id).unwrap_err();
    }
}
