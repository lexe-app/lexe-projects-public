//! A tenant's two encrypted volumes, open only while it runs:
//!
//! - its home: the data disk, an attached managed disk holding LUKS2 labelled
//!   with its [`DataDiskId`]. Mounted under [`HOMES_DIR`], which `host.nix`
//!   binds into the container as `/home/agent`. It outlives hosts and
//!   instances.
//! - its root: the instance volume, a LUKS2 file in [`INSTANCES_DIR`] mounted
//!   as the container's root directory. Disposable.
//!
//! Both hold ext4. Their keys reach `cryptsetup` on its stdin, so only
//! ciphertext is ever written to a disk.

use std::{
    fs::{self, DirBuilder, File, Permissions},
    io::ErrorKind,
    os::unix::fs::{self as unix_fs, DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::Context;
use lexe_cloud_core::{
    ids::{DataDiskId, InstanceId},
    keys::DiskKey,
};
use secrecy::ExposeSecret;
use tokio::process::Command;

use crate::command;

/// Instance volumes, `<instance_id>.img`.
const INSTANCES_DIR: &str = "/var/lib/lexe-cloud/instances";
/// nixos-containers' root directories, `<slot>`.
const CONTAINERS_DIR: &str = "/var/lib/nixos-containers";
/// Data disk mountpoints, `<slot>`. `host.nix` binds them into containers.
const HOMES_DIR: &str = "/run/lexe-cloud/homes";

/// An instance volume's size. The file is sparse, so it takes host disk
/// space only as the tenant writes.
const INSTANCE_VOLUME_SIZE: u64 = 8 << 30;
/// The tenant's `agent` user (`tenant.nix`), who owns its home.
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

/// The attached disk to open as a tenant's home.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DataDisk {
    /// LUKS2 labelled with the tenant's data disk id.
    Labelled(PathBuf),
    /// Blank and attached for the tenant's data disk, so it becomes it.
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

/// A volume of a tenant slot: its device-mapper name and where it mounts.
struct Volume {
    name: String,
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

/// Opens the data disk as the home of the tenant in `slot`, formatting it
/// first if it is blank, and mounts it.
pub async fn open_home(
    slot: &str,
    disk: &DataDisk,
    id: &DataDiskId,
    key: &DiskKey,
) -> Result<(), OpenError> {
    let home = Volume::home(slot);
    match disk {
        DataDisk::Labelled(disk) => home.open(disk, key).await?,
        DataDisk::Blank(disk) => {
            home.create(disk, key).await?;
            // Labelled only once it has a filesystem, so a disk whose
            // formatting was cut short is never taken for one with data.
            let mut cmd = Command::new("cryptsetup");
            cmd.args(["config", "--label", &id.to_string()]).arg(disk);
            command::run(cmd, None, TIMEOUT).await?;
        }
    }

    home.mount(&["-o", "nosuid,nodev"]).await?;
    // The bind into the container is idmapped, so host uid 1000 is the
    // tenant's `agent` whichever slot it runs in.
    let mountpoint = &home.mountpoint;
    unix_fs::chown(mountpoint, Some(AGENT_UID), Some(AGENT_UID))
        .context("Failed to chown the home")?;
    fs::set_permissions(mountpoint, Permissions::from_mode(0o700))
        .context("Failed to chmod the home")?;
    Ok(())
}

/// Opens the instance volume `id` as the root of the tenant in `slot`,
/// creating it first if it does not exist, and mounts it.
pub async fn open_root(
    slot: &str,
    id: &InstanceId,
    key: &DiskKey,
) -> anyhow::Result<()> {
    let root = Volume::root(slot);
    let path = Path::new(INSTANCES_DIR).join(format!("{id}.img"));
    if path.exists() {
        root.open(&path, key)
            .await
            .context("Failed to open the instance volume")?;
    } else {
        // Renamed into place once it has a filesystem, so a volume whose
        // creation was cut short is never opened.
        let new = path.with_extension("new");
        create_private_dir(Path::new(INSTANCES_DIR))?;
        File::create(&new)
            .and_then(|file| file.set_len(INSTANCE_VOLUME_SIZE))
            .context("Failed to create the instance volume")?;
        root.create(&new, key).await?;
        fs::rename(&new, &path)
            .context("Failed to rename the instance volume")?;
    }
    root.mount(&[]).await
}

/// Unmounts and closes the volumes of the tenant in `slot`, as far as they
/// are mounted and open.
pub async fn close(slot: &str) -> anyhow::Result<()> {
    for volume in [Volume::home(slot), Volume::root(slot)] {
        volume.close().await?;
    }
    Ok(())
}

/// Deletes every instance volume. They must all be closed.
pub fn remove_instance_volumes() -> anyhow::Result<()> {
    match fs::remove_dir_all(INSTANCES_DIR) {
        Err(e) if e.kind() != ErrorKind::NotFound =>
            Err(e).context("Failed to remove instance volumes"),
        _ => Ok(()),
    }
}

impl Volume {
    fn home(slot: &str) -> Self {
        Self {
            name: format!("lexe-cloud-{slot}-home"),
            mountpoint: Path::new(HOMES_DIR).join(slot),
        }
    }

    fn root(slot: &str) -> Self {
        Self {
            name: format!("lexe-cloud-{slot}-root"),
            mountpoint: Path::new(CONTAINERS_DIR).join(slot),
        }
    }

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
    /// inside.
    async fn create(
        &self,
        backing: &Path,
        key: &DiskKey,
    ) -> anyhow::Result<()> {
        // The key is 512 random bits, so a slow, memory-hard KDF would buy
        // nothing.
        let mut cmd = Command::new("cryptsetup");
        cmd.args(["luksFormat", "--batch-mode", "--type", "luks2"])
            .args(["--pbkdf", "pbkdf2", "--pbkdf-force-iterations", "1000"])
            .args(["--key-file", "-"])
            .arg(backing);
        command::run(cmd, Some(key.expose_secret()), TIMEOUT).await?;
        self.open(backing, key)
            .await
            .context("Failed to open the new volume")?;

        let mut cmd = Command::new("mkfs.ext4");
        cmd.arg("-q").arg(self.device());
        command::run(cmd, None, TIMEOUT).await?;
        Ok(())
    }

    async fn mount(&self, args: &[&str]) -> anyhow::Result<()> {
        create_private_dir(&self.mountpoint)?;
        let mut cmd = Command::new("mount");
        cmd.args(args).arg(self.device()).arg(&self.mountpoint);
        command::run(cmd, None, TIMEOUT).await?;
        Ok(())
    }

    async fn close(&self) -> anyhow::Result<()> {
        if self.is_mounted().await? {
            let mut cmd = Command::new("umount");
            cmd.arg(&self.mountpoint);
            command::run(cmd, None, TIMEOUT).await?;
        }
        if self.device().exists() {
            let mut cmd = Command::new("cryptsetup");
            cmd.args(["close", &self.name]);
            command::run(cmd, None, TIMEOUT).await?;
        }
        Ok(())
    }

    async fn is_mounted(&self) -> anyhow::Result<bool> {
        if !self.mountpoint.exists() {
            return Ok(false);
        }
        let mut cmd = Command::new("mountpoint");
        cmd.arg("--quiet").arg(&self.mountpoint);
        let output = command::output(cmd, None, TIMEOUT).await?;
        match output.status.code() {
            Some(0) => Ok(true),
            // Not a mountpoint.
            Some(32) => Ok(false),
            _ => Err(command::failed("mountpoint", &output)),
        }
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
