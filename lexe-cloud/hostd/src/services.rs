//! Container services: programs in the measured image that hostd runs for one
//! container each, on the host and outside the container, for what the
//! container's own root user must not reach, or alone, for a home awake
//! without its desktop ([`service_only`](crate::service_only)). A service gets
//! the same on a real host as under `--platform none`:
//!
//! - `$CREDENTIALS_DIRECTORY/secret`: its [`ServiceSecret`], hex.
//! - `$CREDENTIALS_DIRECTORY/config`: its client's config, as JSON.
//! - `LEXE_CLOUD_SLOT`, `LEXE_CLOUD_TENANT_ID` and `LEXE_CLOUD_TENANT_ADDR` in
//!   its environment: its slot, its container's id or its home's, and its
//!   container's address, which a home awake without its desktop has none of.
//!   They keep `TENANT`, the old word: released services read them.
//!
//! On a real host, a service is the instance `<slot>` of the template unit
//! `lexe-cloud-service-<name>@.service` that `host.nix` makes, which confines
//! it and loads its files from where hostd writes them, a tmpfs only root
//! reads ([`SystemdServices`]). Under `--platform none`, it is its command,
//! run as a child of hostd ([`ChildServices`]).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt,
    fs::{self, OpenOptions},
    io::{ErrorKind, Write},
    net::IpAddr,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::Duration,
};

use anyhow::Context;
use lexe_cloud_core::{
    hostd_api::ContainerService,
    ids::{ContainerId, ServiceOnlyId},
    keys::ServiceSecret,
};
use lexe_hex::hex;
use secrecy::ExposeSecret;
use tempfile::TempDir;
use tokio::process::{Child, Command};

use crate::{command, runner, storage};

/// Where hostd writes each running service's files on a real host,
/// `<slot>/<name>/`. `host.nix`'s units load them from here.
const SERVICES_DIR: &str = "/run/lexe-cloud/services";
/// How long a child service has to exit once asked to. Its unit on a real
/// host allows as long (`host.nix`).
const STOP_GRACE: Duration = if cfg!(test) {
    Duration::from_millis(500)
} else {
    Duration::from_secs(5)
};
/// How long `kill` may take.
const KILL_TIMEOUT: Duration = Duration::from_secs(5);

/// A service to start in a slot, and whose it is.
pub struct ServiceStart<'a> {
    pub slot: &'a str,
    pub home: ServiceHome<'a>,
    pub service: &'a ContainerService,
    pub secret: &'a ServiceSecret,
}

/// Whose a service is: a container's, which it reaches, or a home's awake
/// without its desktop, which has no container. Displayed as its id.
#[derive(Copy, Clone)]
pub enum ServiceHome<'a> {
    Container(&'a ContainerId),
    ServiceOnly(&'a ServiceOnlyId),
}

/// The template units `host.nix` makes, one for each of the host's container
/// services.
pub struct SystemdServices {
    /// The host's services, by name (`--service`).
    names: BTreeSet<String>,
    /// [`SERVICES_DIR`], but in tests.
    dir: PathBuf,
}

/// `--platform none`: each service is a command that hostd runs itself.
pub struct ChildServices {
    /// Each service's command, by name (`--service <name>=<command>`), run
    /// with `sh -c`.
    commands: BTreeMap<String, String>,
    /// Where the running services' files are, `<slot>/<name>/`.
    dir: TempDir,
    /// Where a container's service reaches its container: the fake desktop's
    /// address.
    container_addr: IpAddr,
    /// The service running in each slot, by name.
    running: Mutex<HashMap<String, (String, Child)>>,
}

impl SystemdServices {
    pub fn new(names: BTreeSet<String>) -> Self {
        let dir = PathBuf::from(SERVICES_DIR);
        Self { names, dir }
    }

    pub fn has(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    /// Writes the service's files, where its unit loads them, and starts
    /// its unit for the slot.
    pub async fn start(&self, start: ServiceStart<'_>) -> anyhow::Result<()> {
        self.write_files(&start)?;
        let unit = unit(start.service.name(), start.slot);
        runner::systemctl("start", &[unit]).await
    }

    /// Stops whichever service runs in `slot`, and removes its files.
    pub async fn stop(&self, slot: &str) -> anyhow::Result<()> {
        let units = self
            .names
            .iter()
            .map(|name| unit(name, slot))
            .collect::<Vec<_>>();
        if !units.is_empty() {
            runner::systemctl("stop", &units).await?;
        }
        remove_dir(&self.dir.join(slot))
    }

    /// Writes the service's credentials, and its container's or home's id,
    /// which the rest of its environment, the unit's, lacks.
    fn write_files(&self, start: &ServiceStart<'_>) -> anyhow::Result<()> {
        let dir = self.dir.join(start.slot).join(start.service.name());
        write_credentials(&dir, start)?;
        let env = format!("LEXE_CLOUD_TENANT_ID={}\n", start.home);
        write_private(&dir.join("env"), env.as_bytes())
    }

    pub async fn is_running(
        &self,
        slot: &str,
        name: &str,
    ) -> anyhow::Result<bool> {
        runner::is_active(&unit(name, slot)).await
    }
}

impl ChildServices {
    /// The services `commands` names, which reach their containers at
    /// `container_addr`.
    pub fn new(
        commands: BTreeMap<String, String>,
        container_addr: IpAddr,
    ) -> anyhow::Result<Self> {
        let dir = tempfile::Builder::new()
            .prefix("lexe-cloud-services")
            .tempdir()
            .context("Failed to create the services' directory")?;
        Ok(Self {
            commands,
            dir,
            container_addr,
            running: Mutex::new(HashMap::new()),
        })
    }

    pub fn has(&self, name: &str) -> bool {
        self.commands.contains_key(name)
    }

    /// Writes the service's files and runs its command, in a process group
    /// of its own. A container's service reaches its container at the fake
    /// desktop's address.
    pub fn start(&self, start: ServiceStart<'_>) -> anyhow::Result<()> {
        let name = start.service.name();
        let command = self.commands.get(name).context("No such service")?;
        let dir = self.dir.path().join(start.slot).join(name);
        write_credentials(&dir, &start)?;

        let mut cmd = Command::new("sh");
        match start.home {
            ServiceHome::Container(_) => cmd
                .env("LEXE_CLOUD_TENANT_ADDR", self.container_addr.to_string()),
            ServiceHome::ServiceOnly(_) =>
                cmd.env_remove("LEXE_CLOUD_TENANT_ADDR"),
        };
        let child = cmd
            .args(["-c", command])
            .env("CREDENTIALS_DIRECTORY", &dir)
            .env("LEXE_CLOUD_SLOT", start.slot)
            .env("LEXE_CLOUD_TENANT_ID", start.home.to_string())
            .stdin(Stdio::null())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .with_context(|| format!("Failed to run service {name}"))?;
        let mut running = self.running.lock().unwrap();
        running.insert(start.slot.to_owned(), (name.to_owned(), child));
        Ok(())
    }

    /// Stops the service running in `slot`, if any: SIGTERM to its process
    /// group, then SIGKILL after [`STOP_GRACE`]. Removes its files.
    pub async fn stop(&self, slot: &str) -> anyhow::Result<()> {
        let running = self.running.lock().unwrap().remove(slot);
        // macOS refuses to signal a group whose only member is a zombie, so
        // a service that already exited, as one that crashed, isn't
        // signalled.
        if let Some((name, mut child)) = running
            && child
                .try_wait()
                .context("Failed to check service")?
                .is_none()
            && let Some(pid) = child.id()
        {
            signal_group(pid, "TERM").await?;
            let exited = tokio::time::timeout(STOP_GRACE, child.wait()).await;
            if exited.is_err() {
                tracing::warn!("Service {name} in {slot} ignored SIGTERM");
                signal_group(pid, "KILL").await?;
                child.wait().await.context("Failed to wait for service")?;
            }
        }
        remove_dir(&self.dir.path().join(slot))
    }

    pub fn is_running(&self, slot: &str, name: &str) -> anyhow::Result<bool> {
        let mut running = self.running.lock().unwrap();
        match running.get_mut(slot) {
            Some((running, child)) if running == name => {
                let exited =
                    child.try_wait().context("Failed to check service")?;
                Ok(exited.is_none())
            }
            _ => Ok(false),
        }
    }
}

impl fmt::Display for ServiceHome<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Container(id) => write!(f, "{id}"),
            Self::ServiceOnly(id) => write!(f, "{id}"),
        }
    }
}

/// The instance of service `name`'s template unit for `slot`.
fn unit(name: &str, slot: &str) -> String {
    format!("lexe-cloud-service-{name}@{slot}.service")
}

/// Writes the service's secret and config into `dir`, which only hostd's
/// user may enter.
fn write_credentials(
    dir: &Path,
    start: &ServiceStart<'_>,
) -> anyhow::Result<()> {
    storage::create_private_dir(dir)?;
    let secret = hex::encode(start.secret.expose_secret());
    write_private(&dir.join("secret"), secret.as_bytes())?;
    let config = serde_json::to_vec(start.service.config())
        .expect("A JSON value serializes");
    write_private(&dir.join("config"), &config)
}

/// Writes `contents` to a new file at `path` that only its owner reads.
fn write_private(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .and_then(|mut file| file.write_all(contents))
        .with_context(|| format!("Failed to write {}", path.display()))
}

fn remove_dir(dir: &Path) -> anyhow::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e)
            .with_context(|| format!("Failed to remove {}", dir.display())),
        _ => Ok(()),
    }
}

/// Sends `signal` to the process group `pgid` leads.
async fn signal_group(pgid: u32, signal: &str) -> anyhow::Result<()> {
    let mut cmd = Command::new("kill");
    cmd.args(["-s", signal, "--", &format!("-{pgid}")]);
    command::run(cmd, None, KILL_TIMEOUT).await?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod test {
    use std::{net::Ipv4Addr, path::PathBuf};

    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::keys::HostSecret;
    use secrecy::Secret;
    use serde_json::Value;

    use super::*;

    /// A command that copies what it gets into `out`, then runs until
    /// stopped, unless `ignore_term`, until killed.
    pub(crate) fn probe(out: &Path, ignore_term: bool) -> String {
        let out = out.display();
        let trap = if ignore_term { "trap '' TERM; " } else { "" };
        let env = "$CREDENTIALS_DIRECTORY $LEXE_CLOUD_SLOT \
                   $LEXE_CLOUD_TENANT_ID $LEXE_CLOUD_TENANT_ADDR";
        format!(
            "{trap}cp \"$CREDENTIALS_DIRECTORY/secret\" \
             \"$CREDENTIALS_DIRECTORY/config\" '{out}/' && \
             echo \"{env}\" > '{out}/env.new' && \
             mv '{out}/env.new' '{out}/env' && sleep 60"
        )
    }

    /// What [`probe`] wrote to `out`, once it has.
    pub(crate) async fn probed(out: &Path) -> (String, String, Vec<String>) {
        let env = out.join("env");
        for _ in 0..100 {
            if env.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let read = |name| fs::read_to_string(out.join(name)).unwrap();
        let env = read("env").split_whitespace().map(str::to_owned).collect();
        (read("secret"), read("config"), env)
    }

    fn services(command: String) -> ChildServices {
        let commands = [("probe".to_owned(), command)];
        let container_addr = Ipv4Addr::LOCALHOST.into();
        ChildServices::new(commands.into(), container_addr).unwrap()
    }

    fn start(services: &ChildServices, host_secret: &HostSecret) {
        let config = serde_json::json!({ "model": "m" });
        let service =
            ContainerService::new("probe".to_owned(), config).unwrap();
        let start = ServiceStart {
            slot: "slot1",
            home: ServiceHome::Container(&ContainerId::from_array([1; 16])),
            service: &service,
            secret: &host_secret.derive_service_secret("probe"),
        };
        services.start(start).unwrap();
    }

    /// A service gets its secret, its config and its container, and its files
    /// go once it stops on SIGTERM.
    #[tokio::test]
    async fn services_get_their_secret_config_and_container() {
        let out = tempfile::tempdir().unwrap();
        let services = services(probe(out.path(), false));
        let host_secret = HostSecret::new(Secret::new([7; 32]));
        start(&services, &host_secret);

        let (secret, config, env) = probed(out.path()).await;
        let expected = host_secret.derive_service_secret("probe");
        assert_eq!(secret, hex::encode(expected.expose_secret()));
        assert_eq!(config, r#"{"model":"m"}"#);
        let credentials = PathBuf::from(&env[0]);
        let container_id = "01".repeat(16);
        assert_eq!(env[1..], ["slot1", container_id.as_str(), "127.0.0.1"]);
        assert!(services.is_running("slot1", "probe").unwrap());
        assert!(!services.is_running("slot1", "other").unwrap());
        assert!(!services.is_running("slot2", "probe").unwrap());

        services.stop("slot1").await.unwrap();
        assert!(!services.is_running("slot1", "probe").unwrap());
        assert!(!credentials.exists());
        // Stopping again, or a slot with none, does nothing.
        services.stop("slot1").await.unwrap();
        services.stop("slot2").await.unwrap();
    }

    /// A real host's service gets its files where its unit loads them, and
    /// only root reads them; they go as it stops.
    #[test]
    fn systemd_services_write_private_files() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("services");
        let services = SystemdServices {
            names: ["probe".to_owned()].into(),
            dir: dir.clone(),
        };
        let host_secret = HostSecret::new(Secret::new([7; 32]));
        let service = ContainerService::new("probe".to_owned(), Value::Null);
        let start = ServiceStart {
            slot: "slot1",
            home: ServiceHome::Container(&ContainerId::from_array([1; 16])),
            service: &service.unwrap(),
            secret: &host_secret.derive_service_secret("probe"),
        };
        services.write_files(&start).unwrap();

        let mode = |path: &Path| {
            fs::metadata(path).unwrap().permissions().mode() & 0o777
        };
        let files = dir.join("slot1/probe");
        for dir in [&dir, &dir.join("slot1"), &files] {
            assert_eq!(mode(dir), 0o700, "{}", dir.display());
        }
        for name in ["secret", "config", "env"] {
            assert_eq!(mode(&files.join(name)), 0o600, "{name}");
        }
        let read = |name| fs::read_to_string(files.join(name)).unwrap();
        let secret = host_secret.derive_service_secret("probe");
        assert_eq!(read("secret"), hex::encode(secret.expose_secret()));
        assert_eq!(read("config"), "null");
        let container_id = "01".repeat(16);
        assert_eq!(
            read("env"),
            format!("LEXE_CLOUD_TENANT_ID={container_id}\n")
        );

        remove_dir(&dir.join("slot1")).unwrap();
        assert!(!dir.join("slot1").exists());
        remove_dir(&dir.join("slot1")).unwrap();

        // The env file of a home awake without its desktop names the home.
        let service = ContainerService::new("probe".to_owned(), Value::Null);
        let start = ServiceStart {
            slot: "service1",
            home: ServiceHome::ServiceOnly(&ServiceOnlyId::from_array([2; 16])),
            service: &service.unwrap(),
            secret: &host_secret.derive_service_secret("probe"),
        };
        services.write_files(&start).unwrap();
        let env = fs::read_to_string(dir.join("service1/probe/env")).unwrap();
        let id = "02".repeat(16);
        assert_eq!(env, format!("LEXE_CLOUD_TENANT_ID={id}\n"));
    }

    /// A service that ignores SIGTERM is killed once its grace is over.
    #[tokio::test]
    async fn services_that_ignore_sigterm_are_killed() {
        let out = tempfile::tempdir().unwrap();
        let services = services(probe(out.path(), true));
        start(&services, &HostSecret::new(Secret::new([7; 32])));
        probed(out.path()).await;

        let stopping = tokio::time::Instant::now();
        services.stop("slot1").await.unwrap();
        assert!(stopping.elapsed() >= STOP_GRACE);
        assert!(!services.is_running("slot1", "probe").unwrap());
    }

    /// A service that exited by itself, as one that crashed, stops too.
    #[tokio::test]
    async fn services_that_exited_stop() {
        let services = services("exit 1".to_owned());
        start(&services, &HostSecret::new(Secret::new([7; 32])));
        let files = services.dir.path().join("slot1");
        tokio::time::sleep(Duration::from_millis(300)).await;

        services.stop("slot1").await.unwrap();
        assert!(!files.exists());
    }
}
