//! What a home is started with, and nothing else: its agent secret `A` and
//! the config its client wrote. There are two places to find them.
//!
//! - A lexe.cloud tenant service (a *cloud home*): hostd puts the secret and
//!   the config in `$CREDENTIALS_DIRECTORY`, and the address of the tenant's
//!   container, where the tool server runs, in `LEXE_CLOUD_TENANT_ADDR`.
//! - The user's own machine (a *machine home*): the state directory, which also
//!   keeps the paired devices' keys, the log's replica and the local socket.

use std::{
    env, fs,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, ensure};
use lexe_bot_core::{api::HomeConfig, keys::AgentSecret};

/// The tool server's port in the tenant's container.
pub const TOOL_SERVER_PORT: u16 = 3300;

/// Where a home runs, and what that place gives it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Place {
    /// A lexe.cloud tenant service. Its computer is the tenant's container,
    /// reached through the tool server at this address.
    Cloud { computer: SocketAddr },
    /// The user's own machine, with its state directory.
    Machine { state_dir: PathBuf },
}

/// What a home is started with.
pub struct Start {
    pub secret: AgentSecret,
    pub config: HomeConfig,
    pub place: Place,
}

impl Start {
    /// As a tenant service if hostd set `$CREDENTIALS_DIRECTORY`, otherwise
    /// from the machine's state directory: `state_dir`, or the default.
    pub fn from_env(state_dir: Option<PathBuf>) -> anyhow::Result<Self> {
        if let Some(credentials) = env::var_os("CREDENTIALS_DIRECTORY") {
            let tenant_addr = env::var("LEXE_CLOUD_TENANT_ADDR")
                .context("A tenant service needs LEXE_CLOUD_TENANT_ADDR")?;
            return Self::cloud(Path::new(&credentials), &tenant_addr);
        }
        let state_dir = match state_dir {
            Some(dir) => dir,
            None => default_state_dir()?,
        };
        Self::machine(&state_dir)
    }

    /// A tenant service's start: `secret` and `config` in `credentials`, and
    /// its container at `tenant_addr`.
    pub fn cloud(
        credentials: &Path,
        tenant_addr: &str,
    ) -> anyhow::Result<Self> {
        let secret = helpers::read_secret(&credentials.join("secret"))?;
        let config = helpers::read_config(&credentials.join("config"))?;
        let ip = IpAddr::from_str(tenant_addr.trim())
            .context("LEXE_CLOUD_TENANT_ADDR is not an IP address")?;
        let computer = SocketAddr::new(ip, TOOL_SERVER_PORT);
        let place = Place::Cloud { computer };
        Ok(Self {
            secret,
            config,
            place,
        })
    }

    /// A machine home's start, from its state directory: `secret`, which
    /// only its user may read, and `config.json`.
    pub fn machine(state_dir: &Path) -> anyhow::Result<Self> {
        let secret_path = state_dir.join(MachineFiles::SECRET);
        helpers::check_private(&secret_path)?;
        let secret = helpers::read_secret(&secret_path)?;
        let config =
            helpers::read_config(&state_dir.join(MachineFiles::CONFIG))?;
        let place = Place::Machine {
            state_dir: state_dir.to_owned(),
        };
        Ok(Self {
            secret,
            config,
            place,
        })
    }
}

/// The files in a machine home's state directory.
pub struct MachineFiles;

impl MachineFiles {
    /// The agent secret, hex.
    pub const SECRET: &str = "secret";
    /// The [`HomeConfig`], JSON.
    pub const CONFIG: &str = "config.json";
    /// The paired devices' keys.
    pub const PAIRED: &str = "paired.json";
    /// The log's ciphertext, as a cache.
    pub const REPLICA: &str = "replica";
    /// The local socket.
    pub const SOCKET: &str = "botd.sock";
}

/// Removes from the process's environment what `botd` was given in
/// confidence, so that no command the agent runs inherits it.
///
/// # Safety
///
/// No other thread may read or write the environment meanwhile, as when
/// none runs yet.
pub unsafe fn forget_env() {
    // SAFETY: The caller's.
    unsafe { env::remove_var("CREDENTIALS_DIRECTORY") };
}

/// `~/.lexe-bot`, the state directory unless another is given.
pub fn default_state_dir() -> anyhow::Result<PathBuf> {
    let home = env::var_os("HOME").context("HOME is not set")?;
    Ok(Path::new(&home).join(".lexe-bot"))
}

mod helpers {
    use super::*;

    pub(super) fn read_secret(path: &Path) -> anyhow::Result<AgentSecret> {
        let shown = path.display();
        let hex = fs::read_to_string(path)
            .with_context(|| format!("Failed to read {shown}"))?;
        AgentSecret::from_str(hex.trim())
            .with_context(|| format!("{shown} is not a hex secret"))
    }

    pub(super) fn read_config(path: &Path) -> anyhow::Result<HomeConfig> {
        let shown = path.display();
        let json = fs::read(path)
            .with_context(|| format!("Failed to read {shown}"))?;
        serde_json::from_slice(&json)
            .with_context(|| format!("Malformed config {shown}"))
    }

    /// Refuses a file that anyone but its owner may read or write.
    pub(super) fn check_private(path: &Path) -> anyhow::Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let shown = path.display();
            let meta = fs::metadata(path)
                .with_context(|| format!("Failed to read {shown}"))?;
            let mode = meta.permissions().mode();
            ensure!(
                mode & 0o077 == 0,
                "{shown} is readable by others (mode {mode:o}); chmod 600 it",
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::ids::{AccountNumber, HomeId};
    use lexe_byte_array::ByteArray;
    use lexe_crypto::ed25519;
    use secrecy::ExposeSecret;

    use super::*;

    fn config() -> HomeConfig {
        HomeConfig {
            backend_url: "https://lexe.bot".to_owned(),
            provider_url: "https://inference.example/v1".to_owned(),
            home: HomeId::from_array([1; 16]),
            account: AccountNumber::new(1_234_567_890).unwrap(),
            account_pk: ed25519::PublicKey::new([2; 32]),
        }
    }

    fn write(dir: &Path, name: &str, data: &str, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        fs::write(&path, data).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn a_tenant_service_starts_from_its_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let config_json = serde_json::to_string(&config()).unwrap();
        write(
            dir.path(),
            "secret",
            &format!("{}\n", "ab".repeat(32)),
            0o400,
        );
        write(dir.path(), "config", &config_json, 0o400);

        let start = Start::cloud(dir.path(), "10.231.2.2").unwrap();
        assert_eq!(start.config, config());
        assert_eq!(start.secret.expose_secret(), &[0xab; 32]);
        let computer = SocketAddr::from(([10, 231, 2, 2], TOOL_SERVER_PORT));
        assert_eq!(start.place, Place::Cloud { computer });

        assert!(Start::cloud(dir.path(), "not an address").is_err());
        assert!(Start::cloud(&dir.path().join("missing"), "10.0.0.1").is_err());
    }

    #[test]
    fn a_machine_home_starts_from_its_state_directory() {
        let dir = tempfile::tempdir().unwrap();
        let config_json = serde_json::to_string(&config()).unwrap();
        write(dir.path(), MachineFiles::CONFIG, &config_json, 0o644);
        write(dir.path(), MachineFiles::SECRET, &"cd".repeat(32), 0o600);

        let start = Start::machine(dir.path()).unwrap();
        assert_eq!(start.config, config());
        assert_eq!(start.secret.expose_secret(), &[0xcd; 32]);
        let state_dir = dir.path().to_owned();
        assert_eq!(start.place, Place::Machine { state_dir });

        // A secret others can read is refused.
        write(dir.path(), MachineFiles::SECRET, &"cd".repeat(32), 0o644);
        assert!(Start::machine(dir.path()).is_err());
    }
}
