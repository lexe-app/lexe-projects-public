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

use std::{ffi::CStr, fs, path::Path, sync::Arc};

use anyhow::{Context, bail, ensure};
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

/// Makes this machine, whose state directory is `state_dir`, a home of
/// account `account`, with its `password`. Refuses a machine that is already
/// a home.
pub async fn login(
    state_dir: &Path,
    login: &Login,
    account: AccountNumber,
    password: &SecretString,
) -> anyhow::Result<HomeConfig> {
    ensure_not_home(state_dir)?;
    let seed = helpers::unlock(&login.backend_url, account, password).await?;
    let account_key = seed.derive_account_key_pair();
    let secret = seed.derive_agent_secret();
    drop(seed);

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
    start::create_state_dir(state_dir)?;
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
        fs::write(&path, json)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        helpers::add(&config, account_key, &log_key, record).await
    };
    if let Err(e) = added.await {
        let _ = forget(state_dir, &config);
        return Err(e);
    }
    Ok(config)
}

/// Retires home `config.home`, whose state directory is `state_dir`, in
/// the log, with the account's `password`. What login kept stays until
/// [`forget`].
pub async fn retire(
    state_dir: &Path,
    config: &HomeConfig,
    password: &SecretString,
) -> anyhow::Result<()> {
    let id = config.home;
    let Kept { secret, home_key } = Vault::of(state_dir, id).load()?;
    let seed =
        helpers::unlock(&config.backend_url, config.account, password).await?;
    let account_key = seed.derive_account_key_pair();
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
pub fn forget(state_dir: &Path, config: &HomeConfig) -> anyhow::Result<()> {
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
pub fn ensure_not_home(state_dir: &Path) -> anyhow::Result<()> {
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
