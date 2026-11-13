//! What a home is started with, and nothing else: its agent secret `A`, the
//! config its client wrote, and the key it signs its records with. There
//! are two places to find them.
//!
//! - A lexe.cloud tenant service (a *cloud home*): hostd puts the secret and
//!   the config in `$CREDENTIALS_DIRECTORY`, and the address of the tenant's
//!   container, where the tool server runs, in `LEXE_CLOUD_TENANT_ADDR`. Its
//!   key derives from `A`.
//! - The user's own machine (a *machine home*): the state directory, which
//!   holds its own key, and keeps the paired devices' keys, the log's replica
//!   and the local socket. Its key is random, so that nothing holding only `A`,
//!   as a cloud host does, can write as it.

use std::{
    env, fs,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, ensure};
use lexe_bot_core::{
    api::HomeConfig,
    keys::{AgentSecret, HomeKey},
};

/// The tool server's port in the tenant's container, unless
/// `LEXE_BOT_TOOL_SERVER_PORT` names another, as a dev stack does, whose
/// tenant's container is the machine that runs the rest.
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
    /// Signs the home's records.
    pub home_key: HomeKey,
    pub place: Place,
    pub limits: Limits,
}

/// What a machine home reads before it halts.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Limits {
    /// How many records that no writer signed, or that don't open.
    pub max_unauthentic: u64,
    /// How large its replica may grow, in bytes.
    pub max_replica_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_unauthentic: 10_000,
            // Above the backend's default quota for an account's log.
            max_replica_bytes: 2 << 30,
        }
    }
}

impl Start {
    /// As a tenant service if hostd set `$CREDENTIALS_DIRECTORY`, otherwise
    /// from the machine's state directory: `state_dir`, or the default.
    pub fn from_env(state_dir: Option<PathBuf>) -> anyhow::Result<Self> {
        if let Some(credentials) = env::var_os("CREDENTIALS_DIRECTORY") {
            let tenant_addr = env::var("LEXE_CLOUD_TENANT_ADDR")
                .context("A tenant service needs LEXE_CLOUD_TENANT_ADDR")?;
            let port = env::var("LEXE_BOT_TOOL_SERVER_PORT").ok();
            let port = helpers::tool_server_port(port.as_deref())?;
            return Self::cloud(Path::new(&credentials), &tenant_addr, port);
        }
        let state_dir = match state_dir {
            Some(dir) => dir,
            None => default_state_dir()?,
        };
        Self::machine(&state_dir)
    }

    /// A tenant service's start: `secret` and `config` in `credentials`, and
    /// its container at `tenant_addr`, with the tool server on `tool_port`.
    pub fn cloud(
        credentials: &Path,
        tenant_addr: &str,
        tool_port: u16,
    ) -> anyhow::Result<Self> {
        let secret =
            helpers::read_hex::<AgentSecret>(&credentials.join("secret"))?;
        let config = helpers::read_config(&credentials.join("config"))?;
        let home_key = secret.derive_home_key(&config.home);
        let ip = IpAddr::from_str(tenant_addr.trim())
            .context("LEXE_CLOUD_TENANT_ADDR is not an IP address")?;
        let computer = SocketAddr::new(ip, tool_port);
        let place = Place::Cloud { computer };
        Ok(Self {
            secret,
            config,
            home_key,
            place,
            limits: Limits::default(),
        })
    }

    /// A machine home's start, from its state directory: `secret` and
    /// `home-key`, which only its user may read, and `config.json`.
    pub fn machine(state_dir: &Path) -> anyhow::Result<Self> {
        let private = |name| {
            let path = state_dir.join(name);
            helpers::check_private(&path).map(|()| path)
        };
        let secret =
            helpers::read_hex::<AgentSecret>(&private(MachineFiles::SECRET)?)?;
        let home_key =
            helpers::read_hex::<HomeKey>(&private(MachineFiles::HOME_KEY)?)?;
        let config =
            helpers::read_config(&state_dir.join(MachineFiles::CONFIG))?;
        let place = Place::Machine {
            state_dir: state_dir.to_owned(),
        };
        Ok(Self {
            secret,
            config,
            home_key,
            place,
            limits: Limits::default(),
        })
    }
}

/// The files in a machine home's state directory.
pub struct MachineFiles;

impl MachineFiles {
    /// The agent secret, hex.
    pub const SECRET: &str = "secret";
    /// The home's key's seed, hex.
    pub const HOME_KEY: &str = "home-key";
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

    /// The tool server's port: `LEXE_BOT_TOOL_SERVER_PORT`'s, if set, else
    /// [`TOOL_SERVER_PORT`].
    pub(super) fn tool_server_port(var: Option<&str>) -> anyhow::Result<u16> {
        var.map_or(Ok(TOOL_SERVER_PORT), |port| {
            port.trim()
                .parse()
                .context("LEXE_BOT_TOOL_SERVER_PORT is not a port")
        })
    }

    /// The secret in hex at `path`.
    pub(super) fn read_hex<T: FromStr>(path: &Path) -> anyhow::Result<T> {
        let shown = path.display();
        let hex = fs::read_to_string(path)
            .with_context(|| format!("Failed to read {shown}"))?;
        T::from_str(hex.trim())
            .map_err(|_| anyhow::anyhow!("{shown} is not a hex secret"))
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

        let start = Start::cloud(dir.path(), "10.231.2.2", 3300).unwrap();
        assert_eq!(start.config, config());
        assert_eq!(start.secret.expose_secret(), &[0xab; 32]);
        let derived = start.secret.derive_home_key(&config().home);
        assert_eq!(start.home_key.public_key(), derived.public_key());
        let computer = SocketAddr::from(([10, 231, 2, 2], TOOL_SERVER_PORT));
        assert_eq!(start.place, Place::Cloud { computer });

        assert!(Start::cloud(dir.path(), "not an address", 3300).is_err());
        let missing = dir.path().join("missing");
        assert!(Start::cloud(&missing, "10.0.0.1", 3300).is_err());

        // Elsewhere than the default port.
        let start = Start::cloud(dir.path(), "127.0.0.1", 3302).unwrap();
        let computer = SocketAddr::from(([127, 0, 0, 1], 3302));
        assert_eq!(start.place, Place::Cloud { computer });
    }

    #[test]
    fn the_tool_server_port_is_3300_unless_set() {
        use helpers::tool_server_port;
        assert_eq!(tool_server_port(None).unwrap(), TOOL_SERVER_PORT);
        assert_eq!(tool_server_port(Some("3302")).unwrap(), 3302);
        assert!(tool_server_port(Some("not a port")).is_err());
        assert!(tool_server_port(Some("70000")).is_err());
    }

    #[test]
    fn a_machine_home_starts_from_its_state_directory() {
        let dir = tempfile::tempdir().unwrap();
        let config_json = serde_json::to_string(&config()).unwrap();
        write(dir.path(), MachineFiles::CONFIG, &config_json, 0o644);
        write(dir.path(), MachineFiles::SECRET, &"cd".repeat(32), 0o600);

        // Without its key, it doesn't start.
        assert!(Start::machine(dir.path()).is_err());
        write(dir.path(), MachineFiles::HOME_KEY, &"ef".repeat(32), 0o600);
        let start = Start::machine(dir.path()).unwrap();
        assert_eq!(start.config, config());
        assert_eq!(start.secret.expose_secret(), &[0xcd; 32]);
        assert_eq!(start.home_key.expose_secret(), &[0xef; 32]);
        let state_dir = dir.path().to_owned();
        assert_eq!(start.place, Place::Machine { state_dir });

        // A secret or a key others can read is refused.
        write(dir.path(), MachineFiles::HOME_KEY, &"ef".repeat(32), 0o640);
        assert!(Start::machine(dir.path()).is_err());
        write(dir.path(), MachineFiles::HOME_KEY, &"ef".repeat(32), 0o600);
        write(dir.path(), MachineFiles::SECRET, &"cd".repeat(32), 0o644);
        assert!(Start::machine(dir.path()).is_err());
    }
}
