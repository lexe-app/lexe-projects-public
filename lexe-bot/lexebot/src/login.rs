//! `lexebot login --password` and `lexebot logout`: making this machine a
//! home of the account, and unmaking it. [`attach`] makes it one from a
//! signed-in device instead, without the password.
//!
//! Both act as a device of the account: they take its password, open its
//! seed as a client does, and sign the log's `home` record for this machine
//! with the account key, which only a device may write. Login keeps in its
//! vault the home's [`MachineKeys`](lexe_bot_core::keys::MachineKeys), which
//! `lexebot run` needs, and a home key it makes here, whose public key it
//! registers with the backend. It keeps neither `A` nor anything above it,
//! so a running home never holds the account key. Logout retires the home
//! in the log, then removes what login kept.
//!
//! A login that fails once the backend may have heard of its home removes
//! nothing, unless the backend surely refused it, as the log may name the
//! home with the only key it has: `login.json` records it, and the next
//! `lexebot login --password` finishes it.
//!
//! The account key's type doesn't zero its memory when dropped, so the key
//! lives on in the process, which its caller keeps from dumping core, until
//! it exits.

use std::{
    ffi::CStr,
    fs, io,
    net::IpAddr,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
};

use anyhow::{Context, anyhow, bail, ensure};
use lexe_bot_core::{
    api::{
        BotErrorKind, FlowResponse, HomeConfig, LoginCodeRequest,
        LoginFinishRequest, LoginStartRequest, MailedCode, PutHomeRequest,
        SealedRecord,
    },
    ids::{AccountNumber, HomeId, WriterId},
    keys::{AgentSecret, BotSeed, HomeKey, SealedSeed, StretchedPassword},
    log::{Body, Home, HomeKind, Record},
    seal::LogKey,
};
use lexe_crypto::{ed25519, rng::SysRng};
use reqwest::StatusCode;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::Map;

use crate::{
    backend::{self, Backend, BackendError, Gone},
    folders::Folders,
    log::{Gate, HomeLog, Reader},
    start::{self, Limits, MachineConfig, MachineFiles},
    time,
    vault::{self, Changed, Kept, Vault, VaultKind},
};

/// `lexebot login`: adding this machine from a signed-in device.
pub mod attach;

/// Where `lexebot login` makes a home, and how.
pub struct Login {
    pub backend_url: String,
    /// The model provider's endpoint, which sees every turn's plaintext.
    pub provider_url: String,
    /// What the account's devices call this machine.
    pub name: String,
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
            true => "This computer".to_owned(),
            // The backend's limit.
            false => name.chars().take(64).collect(),
        }
    }
}

/// Whom a login signs in as: an account by its number, or by its email,
/// whose sign-in also takes a code the backend mails there.
pub enum SignInBy<'a> {
    Number(AccountNumber),
    Email {
        email: String,
        /// Asks for the mailed code, and again after a wrong or expired one.
        ask_code: &'a mut dyn FnMut(CodeAsk) -> anyhow::Result<String>,
    },
}

/// Why a sign-in by email asks for the mailed code.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CodeAsk {
    /// The code was just mailed. `mail_kept` if the backend kept the mail
    /// for reading at [`fake_mail`] and sent none.
    First { mail_kept: bool },
    /// The last code was wrong or expired.
    Again,
}

impl SignInBy<'_> {
    /// How many codes a sign-in by email takes before it stops: a mailed
    /// code's tries.
    pub const CODE_TRIES: usize = 5;

    /// The account's number, if the user named it.
    fn number(&self) -> Option<AccountNumber> {
        match self {
            Self::Number(account) => Some(*account),
            Self::Email { .. } => None,
        }
    }
}

/// Where the backend at `backend_url` shows the last mail it kept for
/// `email`.
pub fn fake_mail(
    backend_url: &str,
    email: &str,
) -> anyhow::Result<reqwest::Url> {
    let base = backend_url.trim_end_matches('/');
    let mut url = reqwest::Url::parse(&format!("{base}/fake/mail"))
        .with_context(|| format!("{backend_url} isn't a URL"))?;
    url.query_pairs_mut().append_pair("to", email);
    Ok(url)
}

/// A state directory, locked while `lexebot login` or `logout` works in it,
/// so that two at once can't make two homes there, or retire one while the
/// other makes it. Unlocked when dropped.
pub struct Locked {
    dir: PathBuf,
    /// Where its home keeps its secrets.
    vault_kind: VaultKind,
    /// The directory, open, which holds the lock.
    _open: fs::File,
}

impl Locked {
    /// Locks the state directory `dir`, which must exist, whose home keeps
    /// its secrets in a vault of kind `vault_kind`. Refuses if another holds
    /// it.
    pub fn take(dir: &Path, vault_kind: VaultKind) -> anyhow::Result<Self> {
        let shown = dir.display();
        let open = fs::File::open(dir)
            .with_context(|| format!("No home at {shown}"))?;
        open.try_lock().map_err(|e| match e {
            fs::TryLockError::WouldBlock => anyhow!(
                "Another `lexebot login` or `logout` works in {shown}; let it \
                 finish"
            ),
            fs::TryLockError::Error(e) =>
                anyhow!(e).context(format!("Failed to lock {shown}")),
        })?;
        Ok(Self {
            dir: dir.to_owned(),
            vault_kind,
            _open: open,
        })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Home `home`'s vault here.
    pub fn vault(&self, home: HomeId) -> Vault {
        Vault::of(self.vault_kind, &self.dir, home)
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
        _ => bail!(
            "{url} isn't https, which lexebot takes only on this \
             machine"
        ),
    }
}

/// A login that may have told the backend of its home, and hasn't
/// finished, as `login.json` records it. `config.json` is written last, so
/// that no `lexebot run` starts a home the log doesn't name yet.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Unfinished {
    pub config: HomeConfig,
    /// The home's name in its `home` record.
    pub name: String,
    /// Whether the vault keeps the home's secrets, after which the backend
    /// may hear of the home.
    pub kept: bool,
}

impl Unfinished {
    /// Refuses another login while this one is unfinished.
    pub fn refusal(&self) -> anyhow::Error {
        let home = self.config.home;
        anyhow!(
            "A login of home {home} is unfinished; `lexebot login --password` \
             finishes it"
        )
    }
}

/// What a state directory holds.
#[derive(Debug, Eq, PartialEq)]
pub enum Found {
    Nothing,
    Unfinished(Unfinished),
    Home(MachineConfig),
}

/// What the state directory `locked` holds, once it has cleared what a
/// login cut short by a crash left: a `config.json` that doesn't parse
/// beside the login's record, which the login then finishes, or a login
/// that hadn't kept its home's secrets, which nothing names, undone.
/// Refuses one that holds a home's secrets, but neither a home nor a login
/// of one.
pub fn find(locked: &Locked) -> anyhow::Result<Found> {
    let state_dir = locked.dir();
    let config = state_dir.join(MachineFiles::CONFIG);
    if config.exists() {
        match start::read_machine_config(state_dir) {
            Ok(home) => return Ok(Found::Home(home)),
            Err(_) if matches!(helpers::marker(state_dir), Ok(Some(_))) =>
                start::remove_file(&config)?,
            Err(e) => return Err(e),
        }
    }
    match helpers::marker(state_dir)? {
        Some(unfinished) if unfinished.kept =>
            return Ok(Found::Unfinished(unfinished)),
        Some(Unfinished { config, .. }) => {
            locked.vault(config.home).remove()?;
            start::remove_file(&state_dir.join(MachineFiles::LOGIN))?;
        }
        None => (),
    }
    let dir = state_dir.display();
    let secrets = [MachineFiles::SECRET, MachineFiles::KEYS];
    ensure!(
        !secrets.iter().any(|name| state_dir.join(name).exists()),
        "{dir} holds a home's secrets; remove them first"
    );
    Ok(Found::Nothing)
}

/// Refuses to make the machine whose state directory `locked` holds a home
/// again, as it is `config`'s.
pub fn already_home(locked: &Locked, config: &HomeConfig) -> anyhow::Error {
    let HomeConfig { home, account, .. } = config;
    let dir = locked.dir().display();
    anyhow!(
        "This machine is already home {home} of account {account}, at {dir}; \
         `lexebot logout` first"
    )
}

/// Makes this machine, whose state directory `locked` holds, a home of the
/// account `by` names, with its `password`. Refuses a machine that is
/// already a home, or in the middle of a login. The home's config keeps the
/// account's number, which the backend names for a sign-in by email, and
/// by which everything after signs in. Of the seed it unlocks, it keeps
/// only the keys it derives for the home.
///
/// Once the backend may have heard of the home, a failure removes nothing
/// unless the backend surely refused it: [`finish`] then finishes the login.
pub async fn login(
    locked: &Locked,
    login: &Login,
    by: SignInBy<'_>,
    password: &SecretString,
) -> anyhow::Result<HomeConfig> {
    match find(locked)? {
        Found::Nothing => (),
        Found::Home(home) => return Err(already_home(locked, &home.config)),
        Found::Unfinished(unfinished) => return Err(unfinished.refusal()),
    }
    ensure_private(&login.backend_url)?;
    ensure_private(&login.provider_url)?;
    let url = &login.backend_url;
    let unlocked = async {
        let asked = by.number();
        let seed = helpers::unlock(url, by, password).await?;
        let (account_key, account) =
            helpers::account_key(url, asked, &seed).await?;
        anyhow::Ok((account_key, account, seed.derive_agent_secret()))
    };
    let (account_key, account, secret) = match unlocked.await {
        Ok(unlocked) => unlocked,
        Err(e) => return Err(helpers::undo(locked, None, e)),
    };

    let mut rng = SysRng::new();
    let home = HomeId::from_rng(&mut rng);
    let keys = secret.derive_machine_keys(&home);
    drop(secret);
    let mut unfinished = Unfinished {
        config: HomeConfig {
            // Only a cloud home's config is deposited.
            config_version: 0,
            backend_url: login.backend_url.clone(),
            provider_url: Some(login.provider_url.clone()),
            home,
            account,
            account_pk: *account_key.public_key(),
            connect_url: None,
        },
        name: login.name.clone(),
        kept: false,
    };
    let kept = Kept::Keys {
        keys,
        home_key: HomeKey::from_rng(&mut rng),
    };

    // The key is kept before anything names the home, so that nothing names
    // a home whose key is lost.
    helpers::keep(locked, &mut unfinished, &kept)?;
    helpers::add(locked, &unfinished, account_key, &kept, false).await
}

/// Finishes `unfinished`, the login in the state directory `locked` holds,
/// with the account's `password`: done if the log has the home's record
/// already, else it tells the backend of the home again and writes it.
pub async fn finish(
    locked: &Locked,
    unfinished: &Unfinished,
    password: &SecretString,
) -> anyhow::Result<HomeConfig> {
    let config = &unfinished.config;
    ensure_private(start::machine_provider_url(config)?)?;
    let (account_key, secret) = helpers::unlocked(config, password).await?;
    let json = helpers::config_json(config);
    let kept = locked.vault(config.home).load(&json)?;
    helpers::ensure_same(&kept, &secret)?;
    helpers::add(locked, unfinished, account_key, &kept, true).await
}

/// The home a logout leaves: what logout shows of it before it asks for
/// the password.
pub struct Leaving {
    pub config: HomeConfig,
    /// What this machine keeps for it, or why it can't read it.
    pub kept: anyhow::Result<Kept>,
    /// Whether `config.json` was changed outside `lexebot`, which leaves
    /// only the password to show that the home is this machine's.
    pub changed: bool,
    /// Its `home` record, if the log names it, as read with `kept`. Not
    /// read for a changed config, whose backend the user hasn't seen yet.
    pub named: Option<Home>,
    /// Whether the backend said, as the log was read, that the account was
    /// deleted or reset, which leaves nothing to retire.
    pub gone: Option<Gone>,
    /// Whether the backend refused the home key as one it doesn't know, as
    /// once a device removed this machine from the account, which leaves
    /// nothing to retire.
    pub removed: bool,
}

/// A home cleared to retire, with what that takes.
pub struct Retiring {
    home: HomeId,
    /// Signed in with the account key.
    backend: Backend,
    /// The record that retires it, under the name it has now, and the log's
    /// epoch it is written in, unless the log doesn't name the home, or
    /// retired it already.
    retired: Option<(u32, SealedRecord)>,
}

impl Leaving {
    /// The home of the state directory `locked` holds, or of the login
    /// begun there, as this machine keeps it and the log names it.
    pub async fn read(locked: &Locked) -> anyhow::Result<Self> {
        let (config, json) = match find(locked)? {
            Found::Home(MachineConfig { config, json }) => (config, json),
            Found::Unfinished(Unfinished { config, .. }) => {
                let json = helpers::config_json(&config);
                (config, json)
            }
            Found::Nothing => {
                let dir = locked.dir();
                let shown = dir.display();
                // A home forgotten as its account was deleted leaves its
                // service, which logout removes only with the home.
                ensure!(
                    !dir.join(MachineFiles::SERVICE).exists(),
                    "No home at {shown}: its account was deleted, or its \
                     files were removed; `lexebot uninstall` removes its \
                     service"
                );
                bail!("No home at {shown}");
            }
        };
        ensure_private(&config.backend_url)?;
        let vault = locked.vault(config.home);
        let (kept, changed) = match vault.load(&json) {
            Err(e) if e.is::<Changed>() => (vault.load_unchecked(), true),
            kept => (kept, false),
        };
        let named = match &kept {
            Ok(kept) if !changed =>
                helpers::named(&config, kept.log_key(), kept.reader_key())
                    .await
                    .map(|(_, home)| home),
            _ => Ok(None),
        };
        let gone = named.as_ref().err().and_then(backend::says_gone);
        let removed = matches!(kept, Ok(Kept::Keys { .. }))
            && named.as_ref().is_err_and(backend::says_unknown_key);
        Ok(Self {
            config,
            kept,
            changed,
            named: named.ok().flatten(),
            gone,
            removed,
        })
    }

    /// Unlocks the account with `password`, and checks that the log names
    /// the home as a machine home with this machine's key, so that no
    /// `config.json` changed outside `lexebot` retires another home. Refuses
    /// if this machine can't read the home's secrets, as nothing then shows
    /// that the home is this machine's: see [`Self::abandon`].
    pub async fn check(
        &self,
        password: &SecretString,
    ) -> anyhow::Result<Retiring> {
        let config = &self.config;
        let id = config.home;
        let kept = self.kept.as_ref().map_err(|e| {
            anyhow!("lexebot can't read home {id}'s secrets: {e:#}")
        })?;
        let (account_key, secret) = helpers::unlocked(config, password).await?;
        helpers::ensure_same(kept, &secret)?;
        let log_key = secret.derive_log_key();
        drop(secret);
        let reader_key = helpers::copy_key(&account_key);
        let (epoch, record) =
            helpers::named(config, vault::copy(&log_key), reader_key).await?;
        if let Some(home) = &record {
            ensure!(
                *home.home_kind == HomeKind::Machine,
                "Home {id} is a {:?} home, which this machine is not",
                *home.home_kind,
            );
            ensure!(
                home.pk == *kept.home_key().public_key(),
                "The log names home {id} with another key than this machine's",
            );
        }
        let retired = record
            .filter(|home| !home.retired)
            .map(|home| {
                let retired = Body::Home(Home {
                    retired: true,
                    ..home
                });
                helpers::seal_as_device(&account_key, &log_key, epoch, retired)
                    .map(|sealed| (epoch, sealed))
            })
            .transpose()?;
        Ok(Retiring {
            home: id,
            backend: Backend::new(&config.backend_url, account_key),
            retired,
        })
    }

    /// Removes what this machine keeps for a home whose secrets it can't
    /// read, from the state directory `locked` holds, and its vault if it
    /// can. Without its home key, nothing shows that the home is this
    /// machine's, as `config.json` may name another, so it retires nothing:
    /// the home still shows in the account.
    pub fn abandon(&self, locked: &Locked) -> anyhow::Result<()> {
        let vault = locked.vault(self.config.home).remove();
        helpers::remove_made(locked)?;
        vault
    }
}

impl Retiring {
    /// Retires the home in the log, as a device, if the log names it and it
    /// isn't retired yet; returns whether it did.
    pub async fn retire(&self) -> anyhow::Result<bool> {
        let Some((epoch, sealed)) = &self.retired else {
            return Ok(false);
        };
        helpers::append(&self.backend, *epoch, sealed.clone()).await?;
        Ok(true)
    }

    /// Has the backend forget the home, which then no longer counts against
    /// the account's quota.
    pub async fn delete(&self) -> Result<(), BackendError> {
        self.backend.delete_home(self.home).await
    }
}

/// Removes what login kept for home `config.home` at `state_dir`, and what
/// the home made there, and the directory itself if nothing else is in it.
pub fn forget(state_dir: &Locked, config: &HomeConfig) -> anyhow::Result<()> {
    state_dir.vault(config.home).remove()?;
    helpers::remove_made(state_dir)
}

/// Removes what login kept for home `config.home` at `state_dir`, and what
/// the home made there, as when its account was deleted, but leaves the
/// directory and what the machine's service keeps there: the service
/// outlives the home. A vault that fails to forget the secrets fails it,
/// but only once the rest is removed, so that the home doesn't start again.
pub fn forget_home(
    state_dir: &Locked,
    config: &HomeConfig,
) -> anyhow::Result<()> {
    let vault = state_dir.vault(config.home).remove();
    helpers::remove_files(state_dir, &helpers::HOME_FILES)?;
    vault
}

mod helpers {
    use super::*;

    /// What login and the home make in the state directory, but the vault.
    pub(super) const HOME_FILES: [&str; 5] = [
        MachineFiles::PAIRED,
        MachineFiles::REPLICA,
        MachineFiles::SOCKET,
        MachineFiles::CONFIG,
        MachineFiles::LOGIN,
    ];
    /// What the machine's service makes there, and the folders its user
    /// shares, which outlive a home.
    const SERVICE_FILES: [&str; 4] = [
        MachineFiles::FOLDERS,
        MachineFiles::LOG,
        MachineFiles::SERVICE,
        MachineFiles::RUN_LOCK,
    ];

    /// Removes what login, the home and its service made in the state
    /// directory `locked` holds, but the vault, and the directory itself if
    /// nothing else is in it.
    pub(super) fn remove_made(locked: &Locked) -> anyhow::Result<()> {
        remove_files(locked, &HOME_FILES)?;
        remove_files(locked, &SERVICE_FILES)?;
        let state_dir = locked.dir();
        fs::remove_dir(state_dir).with_context(|| {
            let dir = state_dir.display();
            format!("Left {dir}, which holds what lexebot didn't make")
        })
    }

    /// Removes the files `names` from the state directory `locked` holds,
    /// and any that a crash left half written.
    pub(super) fn remove_files(
        locked: &Locked,
        names: &[&str],
    ) -> anyhow::Result<()> {
        for name in names {
            let path = locked.dir().join(name);
            start::remove_file(&path)?;
            start::remove_file(&start::tmp_path(&path))?;
        }
        Ok(())
    }

    /// The password's steps, as a client takes them: the account's seed,
    /// which `password` opens.
    pub(super) async fn unlock(
        url: &str,
        by: SignInBy<'_>,
        password: &SecretString,
    ) -> anyhow::Result<BotSeed> {
        let start = match &by {
            SignInBy::Number(account) => LoginStartRequest::Account(*account),
            SignInBy::Email { email, .. } =>
                LoginStartRequest::Email(email.clone()),
        };
        let kdf = Backend::login_start(url, &start)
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

        let sealed = match by {
            SignInBy::Number(account) => {
                let request = LoginFinishRequest::Account {
                    account,
                    auth_secret: stretched.derive_auth_secret(),
                };
                match Backend::login_finish(url, &request).await {
                    Ok(finish) => finish.sealed_seed,
                    Err(e) if is_kind(&e, BotErrorKind::BadLogin) =>
                        bail!("Wrong account number or password"),
                    Err(e) => return Err(e).context("Failed to log in"),
                }
            }
            SignInBy::Email { email, ask_code } =>
                by_email(url, email, &stretched, ask_code).await?,
        };
        stretched
            .derive_unlock_key()
            .open_seed(&sealed)
            .context("The account's seed doesn't open with that password")
    }

    /// The sealed seed of the account that `email` signs in to, once the
    /// backend mailed it a code and `ask_code` gave it back, asked again
    /// after each wrong or expired code, up to a code's tries.
    async fn by_email(
        url: &str,
        email: String,
        stretched: &StretchedPassword,
        ask_code: &mut dyn FnMut(CodeAsk) -> anyhow::Result<String>,
    ) -> anyhow::Result<SealedSeed> {
        let bad_login = || anyhow!("Wrong email or password");
        let request = LoginCodeRequest {
            email: email.clone(),
            auth_secret: stretched.derive_auth_secret(),
            flow: None,
        };
        let FlowResponse { flow, mail_kept } =
            match Backend::login_code(url, &request).await {
                Ok(mailed) => mailed,
                Err(e) if is_kind(&e, BotErrorKind::BadLogin) =>
                    return Err(bad_login()),
                Err(e) => return Err(e).context("Failed to mail a code"),
            };
        for asked in 0..SignInBy::CODE_TRIES {
            let ask = match asked {
                0 => CodeAsk::First { mail_kept },
                _ => CodeAsk::Again,
            };
            let request = LoginFinishRequest::Email {
                email: email.clone(),
                auth_secret: stretched.derive_auth_secret(),
                code: MailedCode {
                    flow: flow.clone(),
                    code: ask_code(ask)?,
                },
            };
            match Backend::login_finish(url, &request).await {
                Ok(finish) => return Ok(finish.sealed_seed),
                Err(e) if is_kind(&e, BotErrorKind::BadCode) => (),
                Err(e) if is_kind(&e, BotErrorKind::BadLogin) =>
                    return Err(bad_login()),
                Err(e) => return Err(e).context("Failed to log in"),
            }
        }
        bail!(
            "Wrong or expired code; `lexebot login --password` again mails a \
             new one"
        )
    }

    /// Whether the backend answered `e`, an error of kind `kind`.
    fn is_kind(e: &BackendError, kind: BotErrorKind) -> bool {
        e.kind() == Some(kind)
    }

    /// The account key and the agent secret of `config`'s account, opened
    /// with its `password`.
    pub(super) async fn unlocked(
        config: &HomeConfig,
        password: &SecretString,
    ) -> anyhow::Result<(ed25519::KeyPair, AgentSecret)> {
        let url = &config.backend_url;
        ensure_private(url)?;
        let by = SignInBy::Number(config.account);
        let seed = unlock(url, by, password).await?;
        let asked = Some(config.account);
        let (account_key, _) = account_key(url, asked, &seed).await?;
        ensure!(
            account_key.public_key() == &config.account_pk,
            "That password opens another account than home {}'s",
            config.home,
        );
        Ok((account_key, seed.derive_agent_secret()))
    }

    /// Refuses what this machine keeps if it isn't for `secret`'s account:
    /// if its log key isn't the one `secret` derives.
    pub(super) fn ensure_same(
        kept: &Kept,
        secret: &AgentSecret,
    ) -> anyhow::Result<()> {
        let (kept, theirs) = (kept.log_key(), secret.derive_log_key());
        ensure!(
            vault::same_secret(kept.expose_secret(), theirs.expose_secret()),
            "This machine keeps another account's secrets for the home",
        );
        Ok(())
    }

    /// A copy of `key`.
    pub(super) fn copy_key(key: &ed25519::KeyPair) -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(key.secret_key())
    }

    /// `seed`'s account key, and the number of its account, as the backend
    /// at `url` names it: `asked`, if the user named it. That catches a
    /// backend that, by a bug, handed out another account's seed; one that
    /// lies on purpose can answer this as it likes too, and gains nothing by
    /// it that the password didn't give it.
    pub(super) async fn account_key(
        url: &str,
        asked: Option<AccountNumber>,
        seed: &BotSeed,
    ) -> anyhow::Result<(ed25519::KeyPair, AccountNumber)> {
        let backend = Backend::new(url, seed.derive_account_key_pair());
        let signed_in = backend
            .account()
            .await
            .context("Failed to read the account")?
            .account;
        if let Some(asked) = asked {
            ensure!(
                signed_in == asked,
                "The backend unlocked account {signed_in}, not {asked}; \
                 nothing was changed",
            );
        }
        Ok((seed.derive_account_key_pair(), signed_in))
    }

    /// Tells the backend of `unfinished`'s home and its key, then writes its
    /// `home` record in the log's epoch, so that the log names only homes
    /// the backend routes to; then `config.json`, which ends the login. A
    /// login `resumed` reads the log first, and is done if it has the
    /// record. A failure the backend surely refused undoes the login, as
    /// nothing names the home then; any other leaves it for [`finish`].
    pub(super) async fn add(
        locked: &Locked,
        unfinished: &Unfinished,
        account_key: ed25519::KeyPair,
        kept: &Kept,
        resumed: bool,
    ) -> anyhow::Result<HomeConfig> {
        let Unfinished { config, name, .. } = unfinished;
        let home = config.home;
        let record = Home {
            home,
            home_kind: HomeKind::Machine.into(),
            name: name.clone(),
            pk: *kept.home_key().public_key(),
            retired: false,
            rest: Map::new(),
        };
        let log_key = kept.log_key();
        let reader_key = copy_key(&account_key);
        let read = match resumed {
            true => named(config, vault::copy(&log_key), reader_key).await,
            false => log_epoch(config, reader_key)
                .await
                .map(|epoch| (epoch, None)),
        };
        let (epoch, named) = read.map_err(unfinished_error)?;
        let body = Body::Home(record.clone());
        let sealed = seal_as_device(&account_key, &log_key, epoch, body)?;
        let backend = Backend::new(&config.backend_url, account_key);
        // A 409 to the new home says that the account has a home of its id,
        // as a resumed login's first try may have added, or that its key is
        // another's. The key alone, without `new`, then answers 200 only if
        // the home is there with this key, and 409 or 404 refuses the login.
        let put = PutHomeRequest {
            kind: HomeKind::Machine,
            name: name.clone(),
            new: true,
            pk: Some(record.pk),
        };
        let key_alone = PutHomeRequest {
            new: false,
            ..put.clone()
        };

        let added = async {
            match named {
                Some(named) if named.pk == record.pk => Ok(()),
                Some(_) => Err(Failed::Other(anyhow!(
                    "The log names home {home} with another key"
                ))),
                None => {
                    match backend.put_home(home, &put).await {
                        Err(e) if is_kind(&e, BotErrorKind::Conflict) =>
                            backend.put_home(home, &key_alone).await?,
                        added => added?,
                    };
                    backend.append(epoch, vec![sealed]).await?;
                    Ok(())
                }
            }
        };
        match added.await {
            Ok(()) => (),
            Err(Failed::Refused(e)) => {
                let e = anyhow!(e).context("The backend refused the home");
                let deleted = backend.delete_home(home).await;
                let e = match deleted {
                    Ok(()) => e,
                    Err(deleted) => e.context(format!(
                        "The backend may still list home {home}: {deleted}"
                    )),
                };
                let vault = locked.vault(home);
                return Err(undo(locked, Some(&vault), e));
            }
            Err(Failed::Other(e)) => return Err(unfinished_error(e)),
        }

        write_config(locked.dir(), config)?;
        Ok(config.clone())
    }

    /// Keeps `kept` in the vault of `unfinished`'s home, which `login.json`
    /// records before and after, so that a crash leaves no key that nothing
    /// records. Undoes what it did if it fails.
    pub(super) fn keep(
        locked: &Locked,
        unfinished: &mut Unfinished,
        kept: &Kept,
    ) -> anyhow::Result<()> {
        let state_dir = locked.dir();
        if let Err(e) = record(state_dir, unfinished) {
            return Err(undo(locked, None, e));
        }
        let vault = locked.vault(unfinished.config.home);
        let json = config_json(&unfinished.config);
        if let Err(e) = vault.store(kept, &json) {
            return Err(undo(locked, None, e));
        }
        unfinished.kept = true;
        record(state_dir, unfinished).map_err(|e| undo(locked, Some(&vault), e))
    }

    /// Writes `config.json` for `config` in `state_dir`, which finishes the
    /// login, then removes the login's record.
    pub(super) fn write_config(
        state_dir: &Path,
        config: &HomeConfig,
    ) -> anyhow::Result<()> {
        // A machine new to lexebot shares no folder yet.
        Folders::create_empty(state_dir)
            .context("Failed to write the shared folders")
            .map_err(unfinished_error)?;
        let json = config_json(config);
        let path = state_dir.join(MachineFiles::CONFIG);
        start::create_whole(&path, &json)
            .with_context(|| format!("Failed to write {}", path.display()))
            .map_err(unfinished_error)?;
        start::remove_file(&state_dir.join(MachineFiles::LOGIN))
    }

    /// The bytes login writes to `config.json` for `config`, which the
    /// vault vouches for.
    pub(super) fn config_json(config: &HomeConfig) -> Vec<u8> {
        serde_json::to_vec_pretty(config).expect("Serializes")
    }

    /// Why adding a home failed: the backend surely refused it, or anything
    /// else, after which the backend may have it.
    pub(super) enum Failed {
        Refused(BackendError),
        Other(anyhow::Error),
    }

    impl From<BackendError> for Failed {
        fn from(e: BackendError) -> Self {
            match &e {
                // It answered, and didn't act; a timeout may have.
                BackendError::Api { status, .. }
                    if status.is_client_error()
                        && *status != StatusCode::REQUEST_TIMEOUT =>
                    Self::Refused(e),
                _ => Self::Other(anyhow!(e)),
            }
        }
    }

    pub(super) fn unfinished_error(e: anyhow::Error) -> anyhow::Error {
        e.context(
            "The login is unfinished, and the backend may have its home; \
             `lexebot login --password` finishes it",
        )
    }

    /// The log's epoch, and the `home` record of `config`'s home in it, if
    /// any, read as [`reader`] reads.
    pub(super) async fn named(
        config: &HomeConfig,
        log_key: LogKey,
        key: ed25519::KeyPair,
    ) -> anyhow::Result<(u32, Option<Home>)> {
        let log = reader(config, log_key, key);
        log.catch_up().await.context("Failed to read the log")?;
        let id = config.home;
        Ok((log.epoch(), log.read(|model| model.home(&id).cloned())))
    }

    /// The log of `config`'s account, opened with `log_key` and read, from
    /// the start once caught up, signed in with `key`.
    pub(super) fn reader(
        config: &HomeConfig,
        log_key: LogKey,
        key: ed25519::KeyPair,
    ) -> Arc<HomeLog> {
        let backend = Backend::new(&config.backend_url, key);
        // It only reads, so it signs nothing.
        let unused = HomeKey::from_rng(&mut SysRng::new());
        HomeLog::new(
            WriterId::from(config.home),
            unused,
            log_key,
            config.account_pk,
            Arc::new(backend),
            Reader::Cloud(Gate::Disk),
            Limits::default(),
        )
    }

    /// The epoch of `config`'s account's log, signed in with `key`.
    pub(super) async fn log_epoch(
        config: &HomeConfig,
        key: ed25519::KeyPair,
    ) -> anyhow::Result<u32> {
        let backend = Backend::new(&config.backend_url, key);
        let read =
            backend.read(0, 1).await.context("Failed to read the log")?;
        Ok(read.epoch)
    }

    /// Removes what a login that failed before the backend heard of its
    /// home wrote to the state directory `locked` holds: what `vault` keeps,
    /// if anything, the login's record, and the directory itself, which is
    /// then empty. Returns `e`, with what it failed to remove.
    pub(super) fn undo(
        locked: &Locked,
        vault: Option<&Vault>,
        e: anyhow::Error,
    ) -> anyhow::Error {
        let state_dir = locked.dir();
        let marker = state_dir.join(MachineFiles::LOGIN);
        let removed = vault
            .map_or(Ok(()), Vault::remove)
            .and_then(|()| start::remove_file(&marker))
            .and_then(|()| start::remove_file(&start::tmp_path(&marker)))
            .and_then(|()| {
                fs::remove_dir(state_dir).with_context(|| {
                    format!("Failed to remove {}", state_dir.display())
                })
            });
        match removed {
            Ok(()) => e,
            Err(removing) => e.context(format!("Then {removing:#}")),
        }
    }

    pub(super) async fn append(
        backend: &Backend,
        epoch: u32,
        sealed: SealedRecord,
    ) -> anyhow::Result<()> {
        backend
            .append(epoch, vec![sealed])
            .await
            .context("Failed to write to the log")?;
        Ok(())
    }

    /// Records `unfinished` in the state directory `state_dir`.
    pub(super) fn record(
        state_dir: &Path,
        unfinished: &Unfinished,
    ) -> anyhow::Result<()> {
        let json = serde_json::to_vec_pretty(unfinished)?;
        let marker = state_dir.join(MachineFiles::LOGIN);
        start::write_whole(&marker, &json)
            .with_context(|| format!("Failed to write {}", marker.display()))
    }

    /// The login the state directory `state_dir` records, if any.
    pub(super) fn marker(
        state_dir: &Path,
    ) -> anyhow::Result<Option<Unfinished>> {
        let marker = state_dir.join(MachineFiles::LOGIN);
        let shown = marker.display();
        let json = match fs::read(&marker) {
            Ok(json) => json,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) =>
                return Err(
                    anyhow!(e).context(format!("Failed to read {shown}"))
                ),
        };
        let unfinished = serde_json::from_slice(&json)
            .with_context(|| format!("Malformed login {shown}"))?;
        Ok(Some(unfinished))
    }

    /// `body` as the first record of a new device, in the log's epoch
    /// `epoch`, signed with the account key, as a device writes `home`
    /// records.
    pub(super) fn seal_as_device(
        account_key: &ed25519::KeyPair,
        log_key: &LogKey,
        epoch: u32,
        body: Body,
    ) -> anyhow::Result<SealedRecord> {
        let mut rng = SysRng::new();
        let record = Record {
            v: Record::VERSION,
            epoch,
            writer: WriterId::from_rng(&mut rng),
            n: 0,
            at: time::now_ms(),
            body,
            device: None,
        };
        let sealed = log_key.seal_record(&mut rng, account_key, &record)?;
        Ok(SealedRecord(sealed))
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
