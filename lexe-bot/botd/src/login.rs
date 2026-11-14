//! `botd login` and `botd logout`: making this machine a home of the
//! account, and unmaking it.
//!
//! Both act as a device of the account: they take its password, open its
//! seed as a client does, and sign the log's `home` record for this machine
//! with the account key, which only a device may write. Login keeps the
//! agent secret `A`, which `botd run` needs, and a home key it makes here and
//! never sends anywhere, in its vault; it keeps nothing above `A`, so a
//! running home never holds the account key. Logout retires the home in the
//! log, then removes what login kept.
//!
//! The account key's type doesn't zero its memory when dropped, so the key
//! lives on in the process, which its caller keeps from dumping core, until
//! it exits.

use std::{
    ffi::CStr,
    fs,
    io::Write,
    net::IpAddr,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
};

use anyhow::{Context, anyhow, bail, ensure};
use lexe_bot_core::{
    api::{
        BotErrorKind, HomeConfig, LoginFinishRequest, PutHomeRequest,
        SealedRecord,
    },
    ids::{AccountNumber, HomeId, WriterId},
    keys::{BotSeed, HomeKey, StretchedPassword},
    log::{Body, Home, HomeKind, Record},
    seal::LogKey,
};
use lexe_crypto::{ed25519, rng::SysRng};
use secrecy::{ExposeSecret, SecretString};

use crate::{
    backend::{Backend, BackendError},
    log::HomeLog,
    start::{self, Limits, MachineFiles},
    time,
    vault::{Kept, Vault},
};

/// Where `botd login` makes a home, and how.
pub struct Login {
    pub backend_url: String,
    /// The model provider's endpoint, which sees every turn's plaintext.
    pub provider_url: String,
    /// What the account's devices call this machine.
    pub name: String,
    /// Whether to keep the secrets in the keychain, where the platform has
    /// one, rather than in files.
    pub keychain: bool,
}

impl Login {
    /// This machine's host name to its first dot, as a home is named unless
    /// the user names it.
    pub fn host_name() -> String {
        let mut buf = [0u8; 256];
        // SAFETY: `buf` is writable for its length.
        let status =
            unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
        let name = CStr::from_bytes_until_nul(&buf)
            .ok()
            .filter(|_| status == 0)
            .and_then(|name| name.to_str().ok())
            .and_then(|name| name.split('.').next())
            .unwrap_or_default();
        match name.is_empty() {
            true => "This machine".to_owned(),
            // The backend's limit.
            false => name.chars().take(64).collect(),
        }
    }
}

/// A state directory, locked while `botd login` or `logout` works in it,
/// so that two at once can't make two homes there, or retire one while the
/// other makes it. Unlocked when dropped.
pub struct Locked {
    dir: PathBuf,
    /// The directory, open, which holds the lock.
    _open: fs::File,
}

impl Locked {
    /// Locks the state directory `dir`, which must exist. Refuses if another
    /// holds it.
    pub fn take(dir: &Path) -> anyhow::Result<Self> {
        let shown = dir.display();
        let open = fs::File::open(dir)
            .with_context(|| format!("No home at {shown}"))?;
        open.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => anyhow!(
                "Another `botd login` or `logout` works in {shown}; let it \
                 finish"
            ),
            fs::TryLockError::Error(e) =>
                anyhow!(e).context(format!("Failed to lock {shown}")),
        })?;
        Ok(Self {
            dir: dir.to_owned(),
            _open: open,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

/// Refuses a backend or provider at `url` reached in the clear, unless it
/// is on this machine: the backend sees the auth secret, and the provider
/// every prompt.
pub fn ensure_private(url: &str) -> anyhow::Result<()> {
    let parsed = reqwest::Url::parse(url)
        .with_context(|| format!("{url} isn't a URL"))?;
    let host = parsed.host_str().unwrap_or_default();
    let ip = host.trim_start_matches('[').trim_end_matches(']');
    let loopback = host == "localhost"
        || IpAddr::from_str(ip).is_ok_and(|ip| ip.is_loopback());
    match parsed.scheme() {
        "https" => Ok(()),
        "http" if loopback => Ok(()),
        _ => bail!("{url} isn't https, which botd takes only on this machine"),
    }
}

/// Makes this machine, whose state directory `locked` holds, a home of
/// account `account`, with its `password`. Refuses a machine that is already
/// a home.
pub async fn login(
    locked: &Locked,
    login: &Login,
    account: AccountNumber,
    password: &SecretString,
) -> anyhow::Result<HomeConfig> {
    ensure_not_home(locked)?;
    ensure_private(&login.backend_url)?;
    ensure_private(&login.provider_url)?;
    let state_dir = locked.dir();
    let url = &login.backend_url;
    let unlocked = async {
        let seed = helpers::unlock(url, account, password).await?;
        let account_key = helpers::account_key(url, account, &seed).await?;
        anyhow::Ok((account_key, seed.derive_agent_secret()))
    };
    let (account_key, secret) = match unlocked.await {
        Ok(unlocked) => unlocked,
        Err(e) => {
            // Nothing is in it yet.
            let _ = fs::remove_dir(state_dir);
            return Err(e);
        }
    };

    let mut rng = SysRng::new();
    let home = HomeId::from_rng(&mut rng);
    let home_key = HomeKey::from_rng(&mut rng);
    let config = HomeConfig {
        backend_url: login.backend_url.clone(),
        provider_url: login.provider_url.clone(),
        home,
        account,
        account_pk: *account_key.public_key(),
    };
    let record = Home {
        home,
        home_kind: HomeKind::Machine,
        name: login.name.clone(),
        pk: *home_key.public_key(),
        retired: false,
    };
    let log_key = secret.derive_log_key();

    // The key is kept before the log names the home, so the log never names
    // a home whose key is lost.
    let vault = match login.keychain {
        true => Vault::platform(state_dir, home),
        false => Vault::Files {
            dir: state_dir.to_owned(),
        },
    };
    vault.store(&Kept { secret, home_key })?;
    let added = async {
        let path = state_dir.join(MachineFiles::CONFIG);
        let json = serde_json::to_vec_pretty(&config)?;
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut file| file.write_all(&json))
            .with_context(|| format!("Failed to write {}", path.display()))?;
        helpers::add(&config, account_key, &log_key, record).await
    };
    if let Err(e) = added.await {
        let _ = forget(locked, &config);
        return Err(e);
    }
    Ok(config)
}

/// Retires home `config.home`, whose state directory is `state_dir`, in
/// the log, with the account's `password`. What login kept stays until
/// [`forget`].
pub async fn retire(
    state_dir: &Locked,
    config: &HomeConfig,
    password: &SecretString,
) -> anyhow::Result<()> {
    let state_dir = state_dir.dir();
    ensure_private(&config.backend_url)?;
    let id = config.home;
    let Kept { secret, home_key } = Vault::of(state_dir, id).load()?;
    let url = &config.backend_url;
    let seed = helpers::unlock(url, config.account, password).await?;
    let account_key = helpers::account_key(url, config.account, &seed).await?;
    drop(seed);
    ensure!(
        account_key.public_key() == &config.account_pk,
        "That password opens another account than this home's",
    );

    // The home as the log has it, to retire it under the name it has now.
    let agent =
        Backend::new(&config.backend_url, secret.derive_agent_key_pair());
    let log = HomeLog::open(
        WriterId::from(id),
        home_key,
        secret.derive_log_key(),
        config.account_pk,
        Arc::new(agent),
        None,
        Limits::default(),
    )
    .await
    .context("Failed to read the log")?;
    let home = log.read(|model| model.home(&id).cloned());
    // Nothing to retire: the log never named it, or retired it already.
    let Some(home) = home.filter(|home| !home.retired) else {
        return Ok(());
    };
    let retired = Body::Home(Home {
        retired: true,
        ..home
    });
    let sealed = helpers::seal_as_device(
        &account_key,
        &secret.derive_log_key(),
        retired,
    )?;
    let backend = Backend::new(&config.backend_url, account_key);
    helpers::append(&backend, sealed).await
}

/// Removes what login kept for home `config.home` at `state_dir`, and what
/// the home made there, and the directory itself if nothing else is in it.
pub fn forget(state_dir: &Locked, config: &HomeConfig) -> anyhow::Result<()> {
    let state_dir = state_dir.dir();
    Vault::of(state_dir, config.home).remove()?;
    let made = [
        MachineFiles::PAIRED,
        MachineFiles::REPLICA,
        MachineFiles::SOCKET,
        MachineFiles::LOG,
        MachineFiles::SERVICE,
        MachineFiles::CONFIG,
    ];
    for name in made {
        start::remove_file(&state_dir.join(name))?;
    }
    fs::remove_dir(state_dir).with_context(|| {
        let dir = state_dir.display();
        format!("Left {dir}, which holds what botd didn't make")
    })
}

/// Refuses a state directory that is already a home's, or holds a
/// home's secrets.
pub fn ensure_not_home(state_dir: &Locked) -> anyhow::Result<()> {
    let state_dir = state_dir.dir();
    let dir = state_dir.display();
    if state_dir.join(MachineFiles::CONFIG).exists() {
        let HomeConfig { home, account, .. } =
            start::read_machine_config(state_dir)?;
        bail!(
            "This machine is already home {home} of account {account}, \
             at {dir}; `botd logout` first"
        );
    }
    let secret = state_dir.join(MachineFiles::SECRET);
    ensure!(
        !secret.exists(),
        "{dir} holds a home's secret; remove it first"
    );
    Ok(())
}

mod helpers {
    use super::*;

    /// The password's two steps, as a client takes them: the account's
    /// seed, which `password` opens.
    pub(super) async fn unlock(
        url: &str,
        account: AccountNumber,
        password: &SecretString,
    ) -> anyhow::Result<BotSeed> {
        let kdf = Backend::login_start(url, account)
            .await
            .context("Failed to reach the backend")?
            .kdf;
        // Argon2 at lexe.bot's costs: about a second, and 64 MiB.
        let password = password.clone();
        let stretched = tokio::task::spawn_blocking(move || {
            StretchedPassword::new(password.expose_secret(), &kdf)
        })
        .await?
        .context("The backend asked for a stretch that a client refuses")?;
        let request = LoginFinishRequest {
            account,
            auth_secret: stretched.derive_auth_secret(),
        };
        let sealed = match Backend::login_finish(url, &request).await {
            Ok(finish) => finish.sealed_seed,
            Err(BackendError::Api { code, .. })
                if code == Some(BotErrorKind::BadLogin.code()) =>
                bail!("Wrong account number or password"),
            Err(e) => return Err(e).context("Failed to log in"),
        };
        stretched
            .derive_unlock_key()
            .open_seed(&sealed)
            .context("The account's seed doesn't open with that password")
    }

    /// `seed`'s account key, once the backend at `url` says it is account
    /// `account`'s, as the user asked for. This catches a backend that, by
    /// a bug, handed out another account's seed; one that lies on purpose
    /// can answer this as it likes too, and gains nothing by it that the
    /// password didn't give it.
    pub(super) async fn account_key(
        url: &str,
        account: AccountNumber,
        seed: &BotSeed,
    ) -> anyhow::Result<ed25519::KeyPair> {
        let backend = Backend::new(url, seed.derive_account_key_pair());
        let signed_in = backend
            .account()
            .await
            .context("Failed to read the account")?
            .account;
        ensure!(
            signed_in == account,
            "The backend unlocked account {signed_in}, not {account}; \
             nothing was changed",
        );
        Ok(seed.derive_account_key_pair())
    }

    /// Tells the backend of the home `record` names, then writes `record`
    /// to the log, so that the log names only homes the backend routes to.
    pub(super) async fn add(
        config: &HomeConfig,
        account_key: ed25519::KeyPair,
        log_key: &LogKey,
        record: Home,
    ) -> anyhow::Result<()> {
        let home = record.home;
        let put = PutHomeRequest {
            kind: HomeKind::Machine,
            name: record.name.clone(),
        };
        let body = Body::Home(record);
        let sealed = seal_as_device(&account_key, log_key, body)?;
        let backend = Backend::new(&config.backend_url, account_key);
        backend
            .put_home(home, &put)
            .await
            .context("The backend refused the home")?;
        append(&backend, sealed).await
    }

    /// `body` as the first record of a new device, signed with the account
    /// key, as a device writes `home` records.
    pub(super) fn seal_as_device(
        account_key: &ed25519::KeyPair,
        log_key: &LogKey,
        body: Body,
    ) -> anyhow::Result<SealedRecord> {
        let mut rng = SysRng::new();
        let record = Record {
            v: Record::VERSION,
            writer: WriterId::from_rng(&mut rng),
            n: 0,
            at: time::now_ms(),
            body,
        };
        let sealed = log_key.seal_record(&mut rng, account_key, &record)?;
        Ok(SealedRecord(sealed))
    }

    pub(super) async fn append(
        backend: &Backend,
        sealed: SealedRecord,
    ) -> anyhow::Result<()> {
        backend
            .append(vec![sealed])
            .await
            .context("Failed to write to the log")?;
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// Only https leaves the machine.
    #[test]
    fn plain_http_stays_on_this_machine() {
        let private = [
            "https://staging.lexe.bot",
            "http://127.0.0.1:3300",
            "http://127.1.2.3/v1",
            "http://localhost:8080",
            "http://[::1]:3300",
        ];
        for url in private {
            ensure_private(url).unwrap();
        }
        let refused = [
            "http://staging.lexe.bot",
            "http://10.0.0.1:3300",
            "http://localhost.example.com",
            "ftp://127.0.0.1",
            "staging.lexe.bot",
        ];
        for url in refused {
            assert!(ensure_private(url).is_err(), "{url}");
        }
    }
}
