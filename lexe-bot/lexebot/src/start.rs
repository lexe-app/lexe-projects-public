//! What a home is started with, and nothing else: its [`Credentials`] and
//! the config its client wrote. There are two places to find them.
//!
//! - A lexe.cloud tenant service (a *cloud home*): hostd puts the agent secret
//!   `A` and the config in `$CREDENTIALS_DIRECTORY`, and the address of the
//!   tenant's container, where the tool server runs, in
//!   `LEXE_CLOUD_TENANT_ADDR`, unless it starts the home without one, as on a
//!   plan with no computer. Its host's image names its provider in
//!   `LEXE_BOT_PROVIDER_URL`, and its search server, if any, in
//!   `LEXE_BOT_SEARCH_URL`. `LEXE_BOT_OUTSIDE_ROUTE` opens its route to models
//!   outside a TEE. Its keys derive from `A`.
//! - The user's own machine (a *machine home*): the state directory that
//!   `lexebot login` made, which holds the config, which names its provider,
//!   and keeps the paired devices' keys, the log's replica and the local
//!   socket, and the vault, which holds its [`MachineKeys`] and its own key.
//!   Its key is random, so that nothing holding only `A`, as a cloud host does,
//!   can write as it, and `A` stays off the machine.

use std::{
    cmp, env,
    ffi::{OsStr, OsString},
    fs, io, mem,
    net::{IpAddr, SocketAddr},
    path::{self, Path, PathBuf},
    str::FromStr,
    sync::Arc,
};

use anyhow::{Context, anyhow};
use lexe_bot_core::{
    api::HomeConfig,
    ids::HomeId,
    keys::{AgentSecret, HomeKey, MachineKeys},
};
use secrecy::ExposeSecret;

use crate::{
    memory,
    proxy::Proxy,
    update::Update,
    vault::{self, Kept, Vault, VaultKind},
};

/// The tool server's port in the tenant's container, unless
/// `LEXE_BOT_TOOL_SERVER_PORT` names another, as a dev stack does, whose
/// tenant's container is the machine that runs the rest.
pub const TOOL_SERVER_PORT: u16 = 3300;

/// Where a home runs, and what that place gives it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Place {
    /// A lexe.cloud tenant service. Its computer is the tenant's container,
    /// reached through the tool server at this address; with `None`, its
    /// host started it without one, as on a plan with none.
    Cloud { computer: Option<SocketAddr> },
    /// The user's own machine, with its state directory and the kind of
    /// vault that keeps its secrets.
    Machine {
        state_dir: PathBuf,
        vault: VaultKind,
    },
}

/// What a home is started with.
pub struct Start {
    pub credentials: Credentials,
    pub config: HomeConfig,
    /// The model provider's endpoint, which sees every turn's plaintext.
    pub provider_url: String,
    /// A machine home's `tinfoil-proxy`, if its provider is Tinfoil's, which
    /// every turn then goes through in place of `provider_url`.
    pub tinfoil_proxy: Option<Proxy>,
    /// Where its searches go, if it has search.
    pub search: Option<Search>,
    /// Whether a cloud home enforces the account's privacy lock and takes its
    /// model choices, and so may send to models outside a TEE.
    pub outside_route: bool,
    pub place: Place,
    pub limits: Limits,
    /// A machine home's lock, held while it runs.
    pub lock: Option<RunLock>,
    /// The socket of the service manager that started it, if that listens
    /// to it: systemd's `$NOTIFY_SOCKET`.
    pub notify_socket: Option<OsString>,
    /// A machine home's `lexebot`, if it is a release as lexe.bot's
    /// installer lays one out, which updates itself.
    pub update: Option<Arc<Update>>,
}

/// What a home runs on: what it signs in, reads and writes with.
#[allow(clippy::large_enum_variant)] // One per home
pub enum Credentials {
    /// A cloud home's agent secret `A`, from hostd. Its keys derive from
    /// it, and it signs in with the agent key.
    Cloud(AgentSecret),
    /// A machine home's, as its vault keeps them. It signs in with its home
    /// key, which opens nothing of another home. One that keeps `A` signs
    /// in with the agent key until the backend knows its home key.
    Machine(Kept),
}

/// Where a home's searches go.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Search {
    /// A cloud home's: its host's proxy, at the URL its image names, if it
    /// names one.
    Host(Option<String>),
    /// A machine home's on Tinfoil: a proxy of its own, pinned to Tinfoil's
    /// search enclave, beside its models'.
    Proxy(Proxy),
}

/// A machine home's `config.json`, as read.
#[derive(Debug, Eq, PartialEq)]
pub struct MachineConfig {
    pub config: HomeConfig,
    /// The bytes it was read from, which the keychain's item vouches for.
    pub json: Vec<u8>,
}

/// The lock a `lexebot run` holds on its state directory, so that one daemon
/// runs a home: `lexebot logout` finds the daemon by the socket it binds,
/// which a second one would take over, hiding the first. Released when
/// dropped, or when the process ends.
pub struct RunLock {
    _file: fs::File,
}

/// No home in a state directory: no login made one, or a logout or the
/// account's deletion forgot it.
#[derive(Debug, thiserror::Error)]
#[error("No home at {0}: `lexebot login` makes this machine one")]
pub struct NoHome(String);

/// Another `lexebot run` holds the state directory's [`RunLock`].
#[derive(Debug, thiserror::Error)]
#[error("Another lexebot runs the home at {0}")]
pub struct AnotherRuns(String);

/// A machine home's socket path, too long to bind.
#[derive(Debug, thiserror::Error)]
#[error(
    "The socket path {path} is {len} bytes, over this system's limit of \
     {max}; choose a shorter `--state-dir`",
    max = Self::MAX
)]
pub struct LongSocket {
    path: String,
    len: usize,
}

impl LongSocket {
    /// `sockaddr_un`'s `sun_path` holds a socket's path and a NUL, so this
    /// is the longest path a socket binds at.
    pub const MAX: usize = mem::size_of::<libc::sockaddr_un>()
        - mem::offset_of!(libc::sockaddr_un, sun_path)
        - 1;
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

impl Place {
    /// Whether the agent has a computer: on a machine always, and on a cloud
    /// home when its host gave it one.
    pub fn has_computer(&self) -> bool {
        !matches!(self, Self::Cloud { computer: None })
    }

    /// What a machine's lexebot says while the backend refuses it as too
    /// old, unless it updates itself.
    pub const MACHINE_TOO_OLD: &str =
        "This lexebot is too old for lexe.bot: run `lexebot update`";
    /// What a machine's lexebot that updates itself says while the backend
    /// refuses it as too old.
    pub const MACHINE_UPDATES: &str = "This lexebot is too old for lexe.bot: \
        it updates itself once a newer release is out";

    /// What the home says while the backend refuses its lexebot as too old.
    /// A cloud home's lexebot updates by itself, so it names no command.
    pub fn too_old(&self) -> &'static str {
        match self {
            Self::Cloud { .. } =>
                "This lexebot is too old for lexe.bot until it updates by \
                 itself",
            Self::Machine { .. } => Self::MACHINE_TOO_OLD,
        }
    }
}

impl Start {
    /// As a tenant service if hostd set `$CREDENTIALS_DIRECTORY`, otherwise
    /// from the machine's state directory, `state_dir` or the default, and
    /// its vault, of kind `vault_kind`. First keeps the process's memory, which
    /// then holds the secrets for as long as it runs, out of core dumps.
    pub fn from_env(
        state_dir: Option<PathBuf>,
        vault_kind: VaultKind,
    ) -> anyhow::Result<Self> {
        memory::guard()?;
        let mut start = match env::var_os("CREDENTIALS_DIRECTORY") {
            Some(credentials) => {
                let tenant_addr = env::var("LEXE_CLOUD_TENANT_ADDR")
                    .ok()
                    .filter(|addr| !addr.trim().is_empty());
                let provider_url = env::var("LEXE_BOT_PROVIDER_URL")
                    .context("A tenant service needs LEXE_BOT_PROVIDER_URL")?;
                let search_url = env::var("LEXE_BOT_SEARCH_URL")
                    .ok()
                    .filter(|url| !url.is_empty());
                let port = env::var("LEXE_BOT_TOOL_SERVER_PORT").ok();
                let port = helpers::tool_server_port(port.as_deref())?;
                let outside_route = env::var_os("LEXE_BOT_OUTSIDE_ROUTE");
                let outside_route =
                    helpers::outside_route(outside_route.as_deref())?;
                let credentials = Path::new(&credentials);
                Self {
                    outside_route,
                    ..Self::cloud(
                        credentials,
                        tenant_addr.as_deref(),
                        port,
                        provider_url,
                        search_url,
                    )?
                }
            }
            None => {
                let state_dir = match state_dir {
                    Some(dir) => dir,
                    None => default_state_dir()?,
                };
                Self::machine(&state_dir, vault_kind)?
            }
        };
        start.notify_socket = env::var_os("NOTIFY_SOCKET");
        Ok(start)
    }

    /// Finds how a machine home's `lexebot` updates itself, if it is a
    /// release as lexe.bot's installer lays one out, and says at debug why
    /// it doesn't otherwise.
    pub fn find_update(&mut self) {
        let Place::Machine { state_dir, .. } = &self.place else {
            return;
        };
        match Update::of_user(state_dir) {
            Ok(update) => self.update = Some(Arc::new(update)),
            Err(e) => tracing::debug!("lexebot doesn't update itself: {e:#}"),
        }
    }

    /// A tenant service's start: `secret` and `config` in `credentials`, its
    /// container at `tenant_addr` if it has one, with the tool server on
    /// `tool_port`, and the provider and the search server its host's image
    /// names, at `provider_url` and `search_url`, whatever its config names.
    pub fn cloud(
        credentials: &Path,
        tenant_addr: Option<&str>,
        tool_port: u16,
        provider_url: String,
        search_url: Option<String>,
    ) -> anyhow::Result<Self> {
        let secret =
            vault::read_hex::<AgentSecret>(&credentials.join("secret"))?;
        let (config, _) = helpers::read_config(&credentials.join("config"))?;
        let computer = tenant_addr
            .map(|addr| {
                let ip = IpAddr::from_str(addr.trim())
                    .context("LEXE_CLOUD_TENANT_ADDR is not an IP address")?;
                anyhow::Ok(SocketAddr::new(ip, tool_port))
            })
            .transpose()?;
        let place = Place::Cloud { computer };
        Ok(Self {
            credentials: Credentials::Cloud(secret),
            config,
            provider_url,
            tinfoil_proxy: None,
            // A cloud home's provider is Tinfoil's, behind its host's proxy.
            search: Some(Search::Host(search_url)),
            outside_route: false,
            place,
            limits: Limits::default(),
            lock: None,
            notify_socket: None,
            update: None,
        })
    }

    /// A machine home's start, from its state directory's `config.json`
    /// and its vault, of kind `vault_kind`. Fails first with [`LongSocket`]
    /// if its socket can't bind, then with [`NoHome`] without a home, then
    /// if its config names no provider, then with [`AnotherRuns`] if a
    /// daemon runs it, before it reads the vault. A vault that keeps keys
    /// has `A` removed from beside them, if a crash left it there; failing
    /// that, it says so at error, and starts.
    pub fn machine(
        state_dir: &Path,
        vault_kind: VaultKind,
    ) -> anyhow::Result<Self> {
        ensure_socket_fits(state_dir)?;
        let MachineConfig { config, json } = read_machine_config(state_dir)?;
        let provider_url = machine_provider_url(&config)?.to_owned();
        let tinfoil_proxy = Proxy::of(&provider_url);
        let search = tinfoil_proxy
            .as_ref()
            .map(|proxy| Search::Proxy(proxy.search()));
        let lock = RunLock::try_take(state_dir)?
            .ok_or_else(|| AnotherRuns(state_dir.display().to_string()))?;
        let vault = Vault::of(vault_kind, state_dir, config.home);
        let kept = vault.load(&json)?;
        if let Kept::Keys { .. } = kept
            && let Err(e) = vault.remove_old_secret()
        {
            tracing::error!("{e:#}");
        }
        let place = Place::Machine {
            state_dir: state_dir.to_owned(),
            vault: vault_kind,
        };
        Ok(Self {
            credentials: Credentials::Machine(kept),
            config,
            provider_url,
            tinfoil_proxy,
            search,
            outside_route: false,
            place,
            limits: Limits::default(),
            lock: Some(lock),
            notify_socket: None,
            update: None,
        })
    }

    /// Another start of the same home, with copies of its secrets, but
    /// neither its lock nor the service manager's socket.
    pub fn again(&self) -> Self {
        Self {
            credentials: self.credentials.again(),
            config: self.config.clone(),
            provider_url: self.provider_url.clone(),
            tinfoil_proxy: self.tinfoil_proxy.clone(),
            search: self.search.clone(),
            outside_route: self.outside_route,
            place: self.place.clone(),
            limits: self.limits,
            lock: None,
            notify_socket: None,
            update: self.update.clone(),
        }
    }
}

impl Credentials {
    /// The key that home `home` signs its records with.
    pub fn home_key(&self, home: &HomeId) -> HomeKey {
        match self {
            Self::Cloud(secret) => secret.derive_home_key(home),
            Self::Machine(kept) => vault::copy(kept.home_key()),
        }
    }

    /// Home `home`'s log key, session psk and cache secret.
    pub fn keys(&self, home: &HomeId) -> MachineKeys {
        match self {
            Self::Cloud(secret) | Self::Machine(Kept::Agent { secret, .. }) =>
                secret.derive_machine_keys(home),
            Self::Machine(Kept::Keys { keys, .. }) => vault::copy_keys(keys),
        }
    }

    /// The cloud home's `A`, from which the keys of its vault and its mark
    /// derive, which a machine home keeps neither of.
    pub fn cloud_secret(&self) -> Option<&AgentSecret> {
        match self {
            Self::Cloud(secret) => Some(secret),
            Self::Machine(_) => None,
        }
    }

    /// The secrets home `home` holds, which nothing it sends out carries.
    pub fn held(&self, home: &HomeId) -> Vec<[u8; 32]> {
        let MachineKeys {
            log_key,
            session_psk,
            cache_secret,
        } = self.keys(home);
        let mut held = vec![
            *self.home_key(home).expose_secret(),
            *log_key.expose_secret(),
            *session_psk.expose_secret(),
            *cache_secret.expose_secret(),
        ];
        if let Some(secret) = self.agent_secret() {
            held.push(*secret.expose_secret());
            held.push(*secret.derive_agent_key_pair().secret_key());
        }
        held
    }

    /// These, with the keys a machine's `A` derives for home `home` in place
    /// of `A`, as [`Vault::upgrade`] keeps them.
    pub fn upgraded(self, home: &HomeId) -> Self {
        match self {
            Self::Machine(kept) => Self::Machine(kept.upgraded(home)),
            Self::Cloud(_) => self,
        }
    }

    /// A copy.
    pub fn again(&self) -> Self {
        match self {
            Self::Cloud(secret) => Self::Cloud(vault::copy(secret)),
            Self::Machine(kept) => Self::Machine(kept.again()),
        }
    }

    /// A cloud home's `A`, or a machine's while it keeps it.
    pub fn agent_secret(&self) -> Option<&AgentSecret> {
        match self {
            Self::Cloud(secret) | Self::Machine(Kept::Agent { secret, .. }) =>
                Some(secret),
            Self::Machine(Kept::Keys { .. }) => None,
        }
    }
}

impl RunLock {
    /// Takes the lock of the state directory `state_dir`, unless another
    /// holds it.
    pub fn try_take(state_dir: &Path) -> anyhow::Result<Option<Self>> {
        use std::os::unix::fs::OpenOptionsExt;
        let path = state_dir.join(MachineFiles::RUN_LOCK);
        let shown = path.display();
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .with_context(|| format!("Failed to open {shown}"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _file: file })),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) =>
                Err(anyhow!(e).context(format!("Failed to lock {shown}"))),
        }
    }
}

/// The files in a machine home's state directory.
pub struct MachineFiles;

impl MachineFiles {
    /// The home's [`MachineKeys`], JSON.
    pub const KEYS: &str = "machine-keys.json";
    /// The agent secret, hex, which a machine kept in place of its keys
    /// before it signed in with its home key.
    pub const SECRET: &str = "secret";
    /// The home's key's seed, hex.
    pub const HOME_KEY: &str = "home-key";
    /// The [`HomeConfig`], JSON.
    pub const CONFIG: &str = "config.json";
    /// The folders the user shares with the agent, JSON.
    pub const FOLDERS: &str = "folders.json";
    /// The paired devices' keys.
    pub const PAIRED: &str = "paired.json";
    /// The log's ciphertext, as a cache.
    pub const REPLICA: &str = "replica";
    /// The local socket.
    pub const SOCKET: &str = "lexebot.sock";
    /// The daemon's output, where its launchd agent puts it.
    pub const LOG: &str = "lexebot.log";
    /// The name of the service `lexebot install` installed for the home.
    pub const SERVICE: &str = "service";
    /// A login that may have told the backend of its home, and hasn't
    /// finished.
    pub const LOGIN: &str = "login.json";
    /// What [`RunLock`] locks.
    pub const RUN_LOCK: &str = "run.lock";
}

/// Removes from the process's environment what `lexebot` was given for
/// itself alone, its credentials and its service manager's socket, so that
/// no command the agent runs inherits them.
///
/// # Safety
///
/// No other thread may read or write the environment meanwhile, as when
/// none runs yet.
pub unsafe fn forget_env() {
    // SAFETY: The caller's.
    unsafe {
        env::remove_var("CREDENTIALS_DIRECTORY");
        env::remove_var("NOTIFY_SOCKET");
    }
}

/// The config in machine home `state_dir`, which `lexebot login` wrote.
/// Fails with [`NoHome`] if there is none.
pub fn read_machine_config(state_dir: &Path) -> anyhow::Result<MachineConfig> {
    let path = state_dir.join(MachineFiles::CONFIG);
    if !path.exists() {
        return Err(NoHome(state_dir.display().to_string()).into());
    }
    let (config, json) = helpers::read_config(&path)?;
    Ok(MachineConfig { config, json })
}

/// A machine home's provider, which its config names, as `lexebot login`
/// wrote it.
pub fn machine_provider_url(config: &HomeConfig) -> anyhow::Result<&str> {
    let home = config.home;
    config.provider_url.as_deref().with_context(|| {
        format!(
            "Home {home}'s config names no provider_url, which a machine \
             home needs"
        )
    })
}

/// Refuses the state directory `state_dir` if its socket's path is too long
/// to bind, either as given or with links resolved, as a service gets it.
pub fn ensure_socket_fits(state_dir: &Path) -> Result<(), LongSocket> {
    let given = state_dir.join(MachineFiles::SOCKET);
    let resolved = resolved(state_dir).join(MachineFiles::SOCKET);
    let path = cmp::max_by_key(given, resolved, |path| path.as_os_str().len());
    let len = path.as_os_str().len();
    if len <= LongSocket::MAX {
        return Ok(());
    }
    let path = path.display().to_string();
    Err(LongSocket { path, len })
}

/// Creates the state directory `dir`, which only its owner may enter.
pub fn create_state_dir(dir: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(dir).with_context(|| {
        let dir = dir.display();
        format!("Failed to create {dir}")
    })?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

/// Writes `data` to the file at `path`, replacing it, whole or not at all
/// even across a crash: to [`tmp_path`] beside it, synced, then renamed
/// over it. Only its owner may read it.
pub fn write_whole(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = helpers::write_tmp(path, data)?;
    fs::rename(&tmp, path)?;
    helpers::sync_parent(path)
}

/// As [`write_whole`], but fails if a file is at `path`, as the temporary
/// file is linked in place, then removed.
pub fn create_whole(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = helpers::write_tmp(path, data)?;
    let linked = fs::hard_link(&tmp, path);
    fs::remove_file(&tmp)?;
    linked?;
    helpers::sync_parent(path)
}

/// Where [`write_whole`] writes `path`'s data first, which a crash may
/// leave.
pub fn tmp_path(path: &Path) -> PathBuf {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    PathBuf::from(tmp)
}

/// Removes the file at `path`, if there is one.
pub fn remove_file(path: &Path) -> anyhow::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e)
            .with_context(|| format!("Failed to remove {}", path.display())),
        _ => Ok(()),
    }
}

/// `path` made absolute, with its longest existing ancestor's links
/// resolved, as [`Path::canonicalize`] makes it once it exists.
pub(crate) fn resolved(path: &Path) -> PathBuf {
    let Ok(path) = path::absolute(path) else {
        return path.to_owned();
    };
    let real = path.ancestors().find_map(|ancestor| {
        let rest = path.strip_prefix(ancestor).ok()?;
        let real = ancestor.canonicalize().ok()?;
        // Unlike `join`, adds no separator for an empty `rest`.
        Some(real.components().chain(rest.components()).collect())
    });
    real.unwrap_or(path)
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

    /// Whether `LEXE_BOT_OUTSIDE_ROUTE` opens the outside route.
    pub(super) fn outside_route(var: Option<&OsStr>) -> anyhow::Result<bool> {
        match var {
            None => Ok(false),
            Some(var) if var == "open" => Ok(true),
            Some(_) => Err(anyhow!(
                "LEXE_BOT_OUTSIDE_ROUTE is neither `open` nor unset"
            )),
        }
    }

    /// Writes `data` to a new [`tmp_path`] of `path`, which only its owner
    /// may read, and syncs it.
    pub(super) fn write_tmp(path: &Path, data: &[u8]) -> io::Result<PathBuf> {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let tmp = tmp_path(path);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()?;
        Ok(tmp)
    }

    /// Syncs the directory that holds `path`, so that a file just put there
    /// stays.
    pub(super) fn sync_parent(path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::File::open(parent)?.sync_all()
    }

    /// The config at `path`, and the bytes it was read from.
    pub(super) fn read_config(
        path: &Path,
    ) -> anyhow::Result<(HomeConfig, Vec<u8>)> {
        let shown = path.display();
        let json = fs::read(path)
            .with_context(|| format!("Failed to read {shown}"))?;
        let config = serde_json::from_slice(&json)
            .with_context(|| format!("Malformed config {shown}"))?;
        Ok((config, json))
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::ids::{AccountNumber, HomeId};
    use lexe_byte_array::ByteArray;
    use lexe_crypto::ed25519;
    use secrecy::Secret;

    use super::*;

    /// What a lexe.cloud host's image names as the provider.
    const PROXY: &str = "http://127.0.0.1:7445/v1";
    const SEARCH: &str = "http://127.0.0.1:7446/mcp";

    fn config() -> HomeConfig {
        HomeConfig {
            config_version: 0,
            backend_url: "https://app.lexe.bot".to_owned(),
            provider_url: Some("https://inference.example/v1".to_owned()),
            home: HomeId::from_array([1; 16]),
            account: AccountNumber::new(1_234_567_894).unwrap(),
            account_pk: ed25519::PublicKey::new([2; 32]),
            connect_url: None,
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

        let cloud = |dir: &Path, addr: Option<&str>, port: u16| {
            let search = Some(SEARCH.to_owned());
            Start::cloud(dir, addr, port, PROXY.to_owned(), search)
        };

        // Its provider is the image's, though its config names another.
        let start = cloud(dir.path(), Some("10.231.2.2"), 3300).unwrap();
        assert_eq!(start.config, config());
        assert_eq!(start.provider_url, PROXY);
        assert_eq!(start.tinfoil_proxy, None);
        let search = Search::Host(Some(SEARCH.to_owned()));
        assert_eq!(start.search, Some(search));
        assert!(!start.outside_route);
        let Credentials::Cloud(secret) = &start.credentials else {
            panic!("Not a cloud home's credentials");
        };
        assert_eq!(secret.expose_secret(), &[0xab; 32]);
        let home = config().home;
        let derived = secret.derive_home_key(&home);
        let home_key = start.credentials.home_key(&home);
        assert_eq!(home_key.public_key(), derived.public_key());
        let computer = SocketAddr::from(([10, 231, 2, 2], TOOL_SERVER_PORT));
        let computer = Some(computer);
        assert_eq!(start.place, Place::Cloud { computer });
        assert!(start.place.has_computer());

        assert!(cloud(dir.path(), Some("not an address"), 3300).is_err());
        let missing = dir.path().join("missing");
        assert!(cloud(&missing, Some("10.0.0.1"), 3300).is_err());

        // Elsewhere than the default port.
        let start = cloud(dir.path(), Some("127.0.0.1"), 3302).unwrap();
        let computer = Some(SocketAddr::from(([127, 0, 0, 1], 3302)));
        assert_eq!(start.place, Place::Cloud { computer });

        // Without a computer.
        let start = cloud(dir.path(), None, 3300).unwrap();
        assert_eq!(start.place, Place::Cloud { computer: None });
        assert!(!start.place.has_computer());

        // A config that names none.
        let unnamed = HomeConfig {
            provider_url: None,
            ..config()
        };
        let unnamed_json = serde_json::to_string(&unnamed).unwrap();
        fs::remove_file(dir.path().join("config")).unwrap();
        write(dir.path(), "config", &unnamed_json, 0o400);
        let start = cloud(dir.path(), Some("10.231.2.2"), 3300).unwrap();
        assert_eq!(start.config, unnamed);
        assert_eq!(start.provider_url, PROXY);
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
    fn the_outside_route_is_closed_unless_open() {
        let open = |var: &str| helpers::outside_route(Some(OsStr::new(var)));
        assert!(!helpers::outside_route(None).unwrap());
        assert!(open("open").unwrap());
        for var in ["", " open", "Open", "true", "1", "closed"] {
            assert!(open(var).is_err(), "{var:?}");
        }
    }

    #[test]
    fn a_machine_home_starts_from_its_state_directory() {
        let dir = tempfile::tempdir().unwrap();
        let config_json = serde_json::to_string(&config()).unwrap();
        write(dir.path(), MachineFiles::CONFIG, &config_json, 0o644);
        let a = AgentSecret::new(Secret::new([0xcd; 32]));
        let keys = a.derive_machine_keys(&config().home);
        let keys_json = serde_json::to_string(&keys).unwrap();
        write(dir.path(), MachineFiles::KEYS, &keys_json, 0o600);

        // Without its key, it doesn't start.
        assert!(Start::machine(dir.path(), VaultKind::Files).is_err());
        write(dir.path(), MachineFiles::HOME_KEY, &"ef".repeat(32), 0o600);
        let start = Start::machine(dir.path(), VaultKind::Files).unwrap();
        assert_eq!(start.config, config());
        assert_eq!(start.provider_url, "https://inference.example/v1");
        assert_eq!(start.tinfoil_proxy, None);
        let Credentials::Machine(kept @ Kept::Keys { .. }) = &start.credentials
        else {
            panic!("Not a machine's keys");
        };
        let held = Kept::Keys {
            keys,
            home_key: HomeKey::new(Secret::new([0xef; 32])),
        };
        assert!(kept.same_keys(&held));
        assert!(start.credentials.agent_secret().is_none());
        let state_dir = dir.path().to_owned();
        let vault = VaultKind::Files;
        assert_eq!(start.place, Place::Machine { state_dir, vault });
        drop(start);

        // A secret or a key others can read is refused.
        write(dir.path(), MachineFiles::HOME_KEY, &"ef".repeat(32), 0o640);
        assert!(Start::machine(dir.path(), VaultKind::Files).is_err());
        write(dir.path(), MachineFiles::HOME_KEY, &"ef".repeat(32), 0o600);
        write(dir.path(), MachineFiles::KEYS, &keys_json, 0o644);
        assert!(Start::machine(dir.path(), VaultKind::Files).is_err());
    }

    /// A machine that keeps `A`, as before machines signed in with their
    /// home key, starts with it, and the agent key. One that keeps its keys
    /// removes an `A` left beside them, and starts without it if it can't.
    #[test]
    fn a_machine_home_starts_from_either_form() {
        let dir = tempfile::tempdir().unwrap();
        let config_json = serde_json::to_string(&config()).unwrap();
        write(dir.path(), MachineFiles::CONFIG, &config_json, 0o644);
        write(dir.path(), MachineFiles::SECRET, &"cd".repeat(32), 0o600);
        write(dir.path(), MachineFiles::HOME_KEY, &"ef".repeat(32), 0o600);
        let start = Start::machine(dir.path(), VaultKind::Files).unwrap();
        let Credentials::Machine(Kept::Agent { secret, .. }) =
            &start.credentials
        else {
            panic!("Not the old form");
        };
        assert_eq!(secret.expose_secret(), &[0xcd; 32]);
        assert!(start.credentials.agent_secret().is_some());
        drop(start);

        // `A` beside the keys, as a crash mid-upgrade leaves it.
        let a = AgentSecret::new(Secret::new([0xcd; 32]));
        let keys = a.derive_machine_keys(&config().home);
        let keys_json = serde_json::to_string(&keys).unwrap();
        write(dir.path(), MachineFiles::KEYS, &keys_json, 0o600);
        let start = Start::machine(dir.path(), VaultKind::Files).unwrap();
        assert!(start.credentials.agent_secret().is_none());
        assert!(!dir.path().join(MachineFiles::SECRET).exists());
        drop(start);

        // One that can't be removed, as `remove_file` can't a directory.
        let secret = dir.path().join(MachineFiles::SECRET);
        fs::create_dir(&secret).unwrap();
        let start = Start::machine(dir.path(), VaultKind::Files).unwrap();
        assert!(start.credentials.agent_secret().is_none());
        assert!(secret.exists());
    }

    /// A machine home whose provider is Tinfoil's sends its turns through
    /// `tinfoil-proxy`.
    #[test]
    fn a_machine_home_on_tinfoil_runs_the_proxy() {
        let dir = tempfile::tempdir().unwrap();
        let config = HomeConfig {
            provider_url: Some(Proxy::TINFOIL_URL.to_owned()),
            ..config()
        };
        let config_json = serde_json::to_string(&config).unwrap();
        write(dir.path(), MachineFiles::CONFIG, &config_json, 0o644);
        write(dir.path(), MachineFiles::SECRET, &"cd".repeat(32), 0o600);
        write(dir.path(), MachineFiles::HOME_KEY, &"ef".repeat(32), 0o600);

        let start = Start::machine(dir.path(), VaultKind::Files).unwrap();
        let proxy = start.tinfoil_proxy.clone().expect("A proxy");
        assert_eq!(start.search, Some(Search::Proxy(proxy.search())));
        assert_eq!(proxy.path, "/v1");
        assert_eq!(start.again().tinfoil_proxy, Some(proxy));
    }

    /// A socket binds at a path of up to [`LongSocket::MAX`] bytes, which a
    /// state directory's must fit as given and through any links.
    #[test]
    fn a_socket_path_fits_up_to_the_limit() {
        use std::os::unix::{fs::symlink, net::UnixListener};
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        // A state directory whose socket's path is `len` bytes: the base, a
        // separator, its name, a separator and the socket's name.
        let state_dir = |len: usize| {
            let base_len = base.as_os_str().len();
            let name_len = len - base_len - MachineFiles::SOCKET.len() - 2;
            let dir = base.join("d".repeat(name_len));
            fs::create_dir(&dir).unwrap();
            dir
        };

        let longest = state_dir(LongSocket::MAX);
        ensure_socket_fits(&longest).unwrap();
        UnixListener::bind(longest.join(MachineFiles::SOCKET)).unwrap();

        let over = state_dir(LongSocket::MAX + 1);
        let error = ensure_socket_fits(&over).unwrap_err();
        assert_eq!(error.len, LongSocket::MAX + 1);
        UnixListener::bind(over.join(MachineFiles::SOCKET)).unwrap_err();

        // A directory yet to be made, through a short link, as a service
        // would bind it once `install` resolves the link.
        let link = base.join("l");
        symlink(&over, &link).unwrap();
        let resolved = resolved(&link);
        assert_eq!(resolved.as_os_str(), over.as_os_str());
        let error = ensure_socket_fits(&link.join("state")).unwrap_err();
        let over = over.display().to_string();
        assert!(error.path.starts_with(&over), "{error}");
    }

    /// `lexebot run` refuses a home whose socket's path is too long to bind,
    /// before it takes the home's lock.
    #[test]
    fn run_refuses_a_socket_path_too_long() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("d".repeat(LongSocket::MAX));
        fs::create_dir(&dir).unwrap();
        let config_json = serde_json::to_string(&config()).unwrap();
        write(&dir, MachineFiles::CONFIG, &config_json, 0o644);
        write(&dir, MachineFiles::SECRET, &"cd".repeat(32), 0o600);
        write(&dir, MachineFiles::HOME_KEY, &"ef".repeat(32), 0o600);

        let error = Start::machine(&dir, VaultKind::Files).err().unwrap();
        assert!(error.is::<LongSocket>(), "{error:#}");
        assert!(!dir.join(MachineFiles::RUN_LOCK).exists());
    }

    /// `lexebot run` refuses a machine home whose config names no provider,
    /// before it takes the home's lock.
    #[test]
    fn run_refuses_a_machine_config_without_a_provider() {
        let dir = tempfile::tempdir().unwrap();
        let config = HomeConfig {
            provider_url: None,
            ..config()
        };
        let config_json = serde_json::to_string(&config).unwrap();
        write(dir.path(), MachineFiles::CONFIG, &config_json, 0o644);
        write(dir.path(), MachineFiles::SECRET, &"cd".repeat(32), 0o600);
        write(dir.path(), MachineFiles::HOME_KEY, &"ef".repeat(32), 0o600);

        let error = Start::machine(dir.path(), VaultKind::Files).err().unwrap();
        let home = config.home;
        let said = format!(
            "Home {home}'s config names no provider_url, which a machine \
             home needs"
        );
        assert_eq!(error.to_string(), said);
        assert!(!dir.path().join(MachineFiles::RUN_LOCK).exists());
    }

    /// `lexebot run` finds no home in a state directory without
    /// `config.json`, or none at all, before it takes the home's lock.
    #[test]
    fn run_finds_no_home() {
        let temp = tempfile::tempdir().unwrap();
        for dir in [temp.path().to_owned(), temp.path().join("none")] {
            let error = Start::machine(&dir, VaultKind::Files).err().unwrap();
            assert!(error.is::<NoHome>(), "{error:#}");
            assert!(!dir.join(MachineFiles::RUN_LOCK).exists());
        }
    }

    /// `lexebot run`'s start keeps the process out of core dumps before it
    /// reads a secret, and on Linux out of reach of the user's other
    /// processes. Only this test turns that on, which can't be undone.
    #[test]
    fn run_starts_without_core_dumps() {
        let dir = tempfile::tempdir().unwrap();
        let config_json = serde_json::to_string(&config()).unwrap();
        write(dir.path(), MachineFiles::CONFIG, &config_json, 0o644);
        write(dir.path(), MachineFiles::SECRET, &"cd".repeat(32), 0o600);
        write(dir.path(), MachineFiles::HOME_KEY, &"ef".repeat(32), 0o600);

        Start::from_env(Some(dir.path().to_owned()), VaultKind::Files).unwrap();
        let mut limit = libc::rlimit {
            rlim_cur: 1,
            rlim_max: 1,
        };
        // SAFETY: Only reads a limit of this process into `limit`.
        assert_eq!(
            unsafe { libc::getrlimit(libc::RLIMIT_CORE, &mut limit) },
            0
        );
        assert_eq!((limit.rlim_cur, limit.rlim_max), (0, 0));
        #[cfg(target_os = "linux")]
        // SAFETY: Only reads a flag of this process.
        assert_eq!(unsafe { libc::prctl(libc::PR_GET_DUMPABLE) }, 0);
    }
}
