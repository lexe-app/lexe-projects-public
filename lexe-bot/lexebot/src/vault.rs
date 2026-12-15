//! Where a machine home's keys and home key rest, which `lexebot login` puts
//! there and `lexebot run` reads:
//!
//! - On macOS, the login keychain, one generic password per home, whose access
//!   list trusts only the `lexebot` that made it, by its designated
//!   requirement. Another program of the user that asks for it gets it only if
//!   the user allows it, in a dialog that takes their password. A release's
//!   requirement names its fixed identifier and Lexe's team alone, so each
//!   release is the same program to the keychain; any other build's names its
//!   hash, so a rebuilt `lexebot` is another program.
//! - Elsewhere, `machine-keys.json` and `home-key` in the state directory,
//!   which only the user may read. Linux's Secret Service would add nothing: it
//!   answers any program of the user.
//!
//! On macOS, a home's secrets are in the keychain whatever its state
//! directory holds, as a program of the user could write files of its own
//! there, to keep `lexebot` from the keychain and its check of
//! `config.json`. Only the tests keep them in files there.
//!
//! A machine logged in before machines signed in with their home key keeps
//! the agent secret `A` in place of its keys: in the same item, or in
//! `secret`. [`Vault::upgrade`] replaces it.
//!
//! `config.json` is a plain file, which any program of the user can change,
//! as to name another backend or provider, or copy from another home's
//! state directory on the same Mac. The keychain's item also holds the hash
//! of the bytes login wrote there and of its state directory's real path,
//! and a config that differs, or sits elsewhere, is refused. It hashes the
//! bytes, not the config as parsed, so that a later `lexebot` that
//! serializes `HomeConfig` otherwise still takes what an earlier one wrote.
//! Files would add nothing: whoever can change `config.json` can read the
//! files beside it.

use std::{
    fmt, fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, ensure};
use lexe_bot_core::{
    ids::HomeId,
    keys::{AgentSecret, HomeKey, MachineKeys},
    seal::LogKey,
};
use lexe_crypto::ed25519;
use lexe_hex::hex;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};

use crate::start::{self, MachineFiles};

/// Where a machine's homes keep their secrets, which `lexebot`'s caller
/// chooses.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum VaultKind {
    /// The platform's place: the login keychain on macOS, else files. The
    /// `lexebot` binary passes this alone, whatever its arguments.
    Platform,
    /// Files in each home's state directory, even on macOS, for tests,
    /// which must leave the login keychain alone.
    Files,
    /// The keychain's item, and its check, in a file in each home's state
    /// directory, for tests of the check.
    #[cfg(test)]
    ItemFile,
}

/// Where one home's secrets rest. See the module docs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Vault {
    /// The login keychain's item for the home, whose state directory is
    /// `dir`.
    Keychain { home: HomeId, dir: PathBuf },
    /// Files in the state directory.
    Files { dir: PathBuf },
    /// The keychain's item for the home in a file of `dir`, its state
    /// directory.
    #[cfg(test)]
    ItemFile { home: HomeId, dir: PathBuf },
}

/// What a machine home keeps in its vault.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
#[allow(clippy::large_enum_variant)] // One per home
pub enum Kept {
    Keys {
        keys: MachineKeys,
        home_key: HomeKey,
    },
    /// As a machine kept them before it signed in with its home key: the
    /// agent secret `A`, from which its keys derive, and its home key.
    Agent {
        secret: AgentSecret,
        home_key: HomeKey,
    },
}

impl Kept {
    pub fn home_key(&self) -> &HomeKey {
        match self {
            Self::Keys { home_key, .. } | Self::Agent { home_key, .. } =>
                home_key,
        }
    }

    pub fn log_key(&self) -> LogKey {
        match self {
            Self::Keys { keys, .. } => copy(&keys.log_key),
            Self::Agent { secret, .. } => secret.derive_log_key(),
        }
    }

    /// The key it reads the log with, which signs its sign-in: its home
    /// key, or the agent key while it keeps `A`.
    pub fn reader_key(&self) -> ed25519::KeyPair {
        match self {
            Self::Keys { home_key, .. } =>
                ed25519::KeyPair::from_seed(home_key.expose_secret()),
            Self::Agent { secret, .. } => secret.derive_agent_key_pair(),
        }
    }

    /// A copy with, in place of `A`, the keys it derives for home `home`:
    /// the form [`Vault::upgrade`] keeps.
    pub fn upgraded(&self, home: &HomeId) -> Self {
        match self {
            Self::Agent { secret, home_key } => Self::Keys {
                keys: secret.derive_machine_keys(home),
                home_key: copy(home_key),
            },
            Self::Keys { .. } => self.again(),
        }
    }

    /// A copy.
    pub fn again(&self) -> Self {
        match self {
            Self::Keys { keys, home_key } => Self::Keys {
                keys: copy_keys(keys),
                home_key: copy(home_key),
            },
            Self::Agent { secret, home_key } => Self::Agent {
                secret: copy(secret),
                home_key: copy(home_key),
            },
        }
    }

    /// Whether `self` and `other` both hold keys, the same ones.
    pub fn same_keys(&self, other: &Self) -> bool {
        let (
            Self::Keys { keys, home_key },
            Self::Keys {
                keys: other_keys,
                home_key: other_home_key,
            },
        ) = (self, other)
        else {
            return false;
        };
        [
            (
                keys.log_key.expose_secret(),
                other_keys.log_key.expose_secret(),
            ),
            (
                keys.session_psk.expose_secret(),
                other_keys.session_psk.expose_secret(),
            ),
            (
                keys.cache_secret.expose_secret(),
                other_keys.cache_secret.expose_secret(),
            ),
            (home_key.expose_secret(), other_home_key.expose_secret()),
        ]
        .into_iter()
        .all(|(a, b)| same_secret(a, b))
    }
}

/// Whether `a` and `b` are the same, compared in time that doesn't depend on
/// where they differ.
pub fn same_secret(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let differ = a.iter().zip(b).fold(0, |differ, (a, b)| differ | (a ^ b));
    std::hint::black_box(differ) == 0
}

/// A copy of `secret`, made from its hex, as outside `lexe-bot-core` most
/// secrets can only be made.
pub fn copy<T>(secret: &T) -> T
where
    T: ExposeSecret<[u8; 32]> + FromStr<Err: fmt::Debug>,
{
    let hex = SecretString::new(hex::encode(secret.expose_secret()));
    T::from_str(hex.expose_secret()).expect("A secret's own hex parses")
}

/// A copy of `keys`.
pub fn copy_keys(keys: &MachineKeys) -> MachineKeys {
    MachineKeys {
        log_key: copy::<LogKey>(&keys.log_key),
        session_psk: copy(&keys.session_psk),
        cache_secret: copy(&keys.cache_secret),
    }
}

impl Vault {
    /// Where home `home`, whose state directory is `state_dir`, keeps its
    /// secrets, in a vault of kind `kind`.
    pub fn of(kind: VaultKind, state_dir: &Path, home: HomeId) -> Self {
        let dir = state_dir.to_owned();
        match kind {
            VaultKind::Platform => Self::platform(state_dir, home),
            VaultKind::Files => Self::Files { dir },
            #[cfg(test)]
            VaultKind::ItemFile => Self::ItemFile { home, dir },
        }
    }

    /// The platform's place, whatever files `state_dir` holds.
    fn platform(state_dir: &Path, home: HomeId) -> Self {
        match cfg!(target_os = "macos") {
            true => Self::Keychain {
                home,
                dir: state_dir.to_owned(),
            },
            false => Self::Files {
                dir: state_dir.to_owned(),
            },
        }
    }

    /// Keeps `kept` for the home whose `config.json` will hold
    /// `config_json`.
    pub fn store(&self, kept: &Kept, config_json: &[u8]) -> anyhow::Result<()> {
        match self {
            Self::Keychain { home, dir } =>
                keychain::store(home, &item::make(kept, config_json, dir)?),
            Self::Files { dir } => files::store(dir, kept),
            #[cfg(test)]
            Self::ItemFile { dir, .. } =>
                item_file::store(dir, &item::make(kept, config_json, dir)?),
        }
    }

    /// What is kept for the home whose `config.json` holds `config_json`.
    /// Fails with [`Changed`] if the keychain kept it for other bytes, or
    /// another state directory.
    pub fn load(&self, config_json: &[u8]) -> anyhow::Result<Kept> {
        self.read(Some(config_json))
    }

    /// What is kept, whatever `config.json` holds: for a logout, which
    /// checks it against the account's password instead.
    pub fn load_unchecked(&self) -> anyhow::Result<Kept> {
        self.read(None)
    }

    /// Replaces the agent secret `A` that a machine kept before it signed in
    /// with its home key with `kept`, the keys `A` derives
    /// ([`Kept::upgraded`]): writes them, reads them back, and only then
    /// removes `A`. The keychain's item is replaced whole, still vouching
    /// for what it vouched for; in files, `machine-keys.json` is written,
    /// then `secret` removed.
    pub fn upgrade(&self, kept: &Kept) -> anyhow::Result<()> {
        match self {
            Self::Keychain { home, .. } => {
                let item = item::replaced(home, &keychain::read(home)?, kept)?;
                keychain::store(home, &item)?;
            }
            Self::Files { dir } => files::write_keys(dir, kept)?,
            #[cfg(test)]
            Self::ItemFile { home, dir } => {
                let item = item::replaced(home, &item_file::read(dir)?, kept)?;
                item_file::store(dir, &item)?;
            }
        }
        let read = self.load_unchecked()?;
        ensure!(
            read.same_keys(kept),
            "The vault doesn't read back the keys it was given"
        );
        self.remove_old_secret()
    }

    /// The file that still holds `A` beside the keys it derives, as a crash
    /// between [`Self::upgrade`]'s write and its removal leaves, if any. A
    /// keychain's item, replaced whole, never holds both.
    pub fn old_secret(&self) -> Option<PathBuf> {
        match self {
            Self::Files { dir } => files::old_secret(dir),
            _ => None,
        }
    }

    /// Removes [`Self::old_secret`], if any. Fails with [`OldSecret`].
    pub fn remove_old_secret(&self) -> anyhow::Result<()> {
        let Some(secret) = self.old_secret() else {
            return Ok(());
        };
        start::remove_file(&secret).context(OldSecret(secret))
    }

    /// Removes what is kept, if anything is.
    pub fn remove(&self) -> anyhow::Result<()> {
        match self {
            Self::Keychain { home, .. } => keychain::remove(home),
            Self::Files { dir } => files::remove(dir),
            #[cfg(test)]
            Self::ItemFile { dir, .. } => item_file::remove(dir),
        }
    }

    /// What is kept, checked against `config_json` if given.
    fn read(&self, config_json: Option<&[u8]>) -> anyhow::Result<Kept> {
        match self {
            Self::Keychain { home, dir } =>
                item::open(home, &keychain::read(home)?, dir, config_json),
            Self::Files { dir } => files::load(dir),
            #[cfg(test)]
            Self::ItemFile { home, dir } =>
                item::open(home, &item_file::read(dir)?, dir, config_json),
        }
    }
}

/// The keychain refused a home's secrets, as when the user denied `lexebot`
/// or the item is gone; asking again at once would only ask the user
/// again.
#[derive(Debug, thiserror::Error)]
#[error("The keychain didn't give lexebot home {home}'s secrets: {why}")]
pub struct Refused {
    home: HomeId,
    why: String,
}

/// `config.json` differs from the bytes the keychain's item was kept for,
/// or sits in another state directory.
#[derive(Debug, thiserror::Error)]
#[error(
    "config.json was changed outside lexebot: it isn't what login wrote for \
     home {0} in this directory, so lexebot won't use it; `lexebot logout` \
     logs the home out with the account's password"
)]
pub struct Changed(HomeId);

/// A file that holds `A` beside the keys it derives ([`Vault::old_secret`]).
#[derive(Debug, thiserror::Error)]
#[error(
    "{} still holds the account's agent secret, which this machine no longer \
     needs: remove it",
    .0.display()
)]
pub struct OldSecret(pub PathBuf);

/// The secret in hex at `path`.
pub fn read_hex<T: FromStr>(path: &Path) -> anyhow::Result<T> {
    let shown = path.display();
    let hex = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {shown}"))?;
    T::from_str(hex.trim())
        .map_err(|_| anyhow::anyhow!("{shown} is not a hex secret"))
}

mod files {
    use secrecy::SecretVec;

    use super::*;

    /// The files each form of [`Kept`] is kept in, and what each holds:
    /// hex, or the keys' JSON.
    fn contents(
        kept: &Kept,
    ) -> anyhow::Result<[(&'static str, SecretVec<u8>); 2]> {
        let hex = |secret: &[u8; 32]| {
            SecretVec::new(hex::encode(secret).into_bytes())
        };
        Ok(match kept {
            Kept::Keys { keys, home_key } => [
                (
                    MachineFiles::KEYS,
                    SecretVec::new(serde_json::to_vec(keys)?),
                ),
                (MachineFiles::HOME_KEY, hex(home_key.expose_secret())),
            ],
            Kept::Agent { secret, home_key } => [
                (MachineFiles::SECRET, hex(secret.expose_secret())),
                (MachineFiles::HOME_KEY, hex(home_key.expose_secret())),
            ],
        })
    }

    /// Writes each of `kept`'s files to a new file that only its owner may
    /// read, or, failing that, none.
    pub(super) fn store(dir: &Path, kept: &Kept) -> anyhow::Result<()> {
        let mut made = Vec::new();
        for (name, data) in contents(kept)? {
            let path = dir.join(name);
            let written = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .and_then(|mut file| {
                    made.push(path.clone());
                    file.write_all(data.expose_secret())
                })
                .with_context(|| format!("Failed to write {}", path.display()));
            if let Err(e) = written {
                let removed =
                    made.iter().try_for_each(|path| start::remove_file(path));
                return Err(match removed {
                    Ok(()) => e,
                    Err(removing) => e.context(format!("Then {removing:#}")),
                });
            }
        }
        Ok(())
    }

    /// What `dir` keeps: its keys if it has them, else `A`.
    pub(super) fn load(dir: &Path) -> anyhow::Result<Kept> {
        let home_key = dir.join(MachineFiles::HOME_KEY);
        check_private(&home_key)?;
        let home_key = read_hex(&home_key)?;
        let keys = dir.join(MachineFiles::KEYS);
        if keys.exists() {
            check_private(&keys)?;
            let keys = read_keys(&keys)?;
            return Ok(Kept::Keys { keys, home_key });
        }
        let secret = dir.join(MachineFiles::SECRET);
        check_private(&secret)?;
        Ok(Kept::Agent {
            secret: read_hex(&secret)?,
            home_key,
        })
    }

    /// Writes `kept`'s keys over any, whole or not at all.
    pub(super) fn write_keys(dir: &Path, kept: &Kept) -> anyhow::Result<()> {
        let Kept::Keys { keys, .. } = kept else {
            anyhow::bail!("Only keys replace the agent secret");
        };
        let path = dir.join(MachineFiles::KEYS);
        let json = SecretVec::new(serde_json::to_vec(keys)?);
        start::write_whole(&path, json.expose_secret())
            .with_context(|| format!("Failed to write {}", path.display()))
    }

    /// `secret`, if it is beside `machine-keys.json`.
    pub(super) fn old_secret(dir: &Path) -> Option<PathBuf> {
        let secret = dir.join(MachineFiles::SECRET);
        let beside = dir.join(MachineFiles::KEYS).exists() && secret.exists();
        beside.then_some(secret)
    }

    pub(super) fn remove(dir: &Path) -> anyhow::Result<()> {
        let keys = dir.join(MachineFiles::KEYS);
        [
            dir.join(MachineFiles::SECRET),
            start::tmp_path(&keys),
            keys,
            dir.join(MachineFiles::HOME_KEY),
        ]
        .iter()
        .try_for_each(|path| start::remove_file(path))
    }

    /// The keys in `path`, in JSON. An error quotes none of it.
    fn read_keys(path: &Path) -> anyhow::Result<MachineKeys> {
        let shown = path.display();
        let json = fs::read(path)
            .map(SecretVec::new)
            .with_context(|| format!("Failed to read {shown}"))?;
        serde_json::from_slice(json.expose_secret())
            .map_err(|_| anyhow::anyhow!("{shown} doesn't hold a home's keys"))
    }

    /// Refuses a file that anyone but its owner may read or write.
    fn check_private(path: &Path) -> anyhow::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let shown = path.display();
        let meta = fs::metadata(path)
            .with_context(|| format!("Failed to read {shown}"))?;
        let mode = meta.permissions().mode();
        ensure!(
            mode & 0o077 == 0,
            "{shown} is readable by others (mode {mode:o}); chmod 600 it",
        );
        Ok(())
    }
}

/// The keychain's item of a home: its secrets, and what they were kept for.
mod item {
    use lexe_byte_array::ByteArray;
    use lexe_sha256::sha256;
    use secrecy::SecretVec;

    use super::*;

    /// What an item holds: `K` is [`Kept`], or a reference to it.
    #[derive(Serialize, Deserialize)]
    struct Item<K> {
        #[serde(flatten)]
        kept: K,
        /// What it vouches for, as [`vouched`] hashes it.
        vouched: String,
    }

    /// The item that keeps `kept` for `config_json` in the state directory
    /// `dir`.
    pub(super) fn make(
        kept: &Kept,
        config_json: &[u8],
        dir: &Path,
    ) -> anyhow::Result<SecretVec<u8>> {
        let item = Item {
            kept,
            vouched: vouched(config_json, dir)?,
        };
        Ok(SecretVec::new(serde_json::to_vec(&item)?))
    }

    /// Home `home`'s `item`, with `kept` in place of what it keeps, vouching
    /// for what it vouched for.
    pub(super) fn replaced(
        home: &HomeId,
        item: &SecretVec<u8>,
        kept: &Kept,
    ) -> anyhow::Result<SecretVec<u8>> {
        let Item { vouched, .. } = parse(home, item)?;
        let item = Item { kept, vouched };
        Ok(SecretVec::new(serde_json::to_vec(&item)?))
    }

    /// What home `home`'s `item` keeps. Fails with [`Changed`] unless it
    /// was kept for `config_json`, if given, in the state directory `dir`.
    pub(super) fn open(
        home: &HomeId,
        item: &SecretVec<u8>,
        dir: &Path,
        config_json: Option<&[u8]>,
    ) -> anyhow::Result<Kept> {
        let item = parse(home, item)?;
        if let Some(config_json) = config_json {
            ensure!(item.vouched == vouched(config_json, dir)?, Changed(*home));
        }
        Ok(item.kept)
    }

    /// Home `home`'s `item`, read. An error quotes none of it.
    fn parse(
        home: &HomeId,
        item: &SecretVec<u8>,
    ) -> anyhow::Result<Item<Kept>> {
        serde_json::from_slice(item.expose_secret()).map_err(|_| {
            anyhow::anyhow!("The keychain's item for home {home} is malformed")
        })
    }

    /// What an item vouches for, hashed: `config_json`, the bytes of
    /// `config.json`, in the state directory `dir`, by its real path, which
    /// a NUL ends, as no path holds one.
    pub(super) fn vouched(
        config_json: &[u8],
        dir: &Path,
    ) -> anyhow::Result<String> {
        use std::os::unix::ffi::OsStrExt;
        let state_dir = fs::canonicalize(dir)
            .with_context(|| format!("Failed to resolve {}", dir.display()))?;
        let state_dir = state_dir.as_os_str().as_bytes();
        let digest = sha256::digest_many(&[state_dir, &[0], config_json]);
        Ok(hex::encode(&digest.to_array()))
    }
}

#[cfg(target_os = "macos")]
mod keychain {
    use secrecy::SecretVec;
    use security_framework::passwords::{self, PasswordOptions};

    use super::*;

    /// Every home's item's service; its account is the home's id.
    const SERVICE: &str = "lexe.bot";
    /// What the keychain answers for an item it doesn't have.
    const NOT_FOUND: i32 = -25300;

    fn options(home: &HomeId) -> PasswordOptions {
        PasswordOptions::new_generic_password(SERVICE, &home.to_string())
    }

    pub(super) fn store(
        home: &HomeId,
        item: &SecretVec<u8>,
    ) -> anyhow::Result<()> {
        let mut options = options(home);
        options.set_label(&label(home));
        passwords::set_generic_password_options(item.expose_secret(), options)
            .context("Failed to keep the home's secrets in the keychain")
    }

    pub(super) fn read(home: &HomeId) -> anyhow::Result<SecretVec<u8>> {
        let item = passwords::generic_password(options(home)).map_err(|e| {
            Refused {
                home: *home,
                why: e.to_string(),
            }
        })?;
        Ok(SecretVec::new(item))
    }

    pub(super) fn remove(home: &HomeId) -> anyhow::Result<()> {
        match passwords::delete_generic_password_options(options(home)) {
            Err(e) if e.code() == NOT_FOUND => Ok(()),
            result => result.with_context(|| {
                format!(
                    "Failed to remove home {home}'s secrets from the keychain"
                )
            }),
        }
    }
}

/// The keychain item's label, which macOS shows in the dialog that asks for
/// the login password on behalf of a program that isn't the `lexebot` that
/// made the item. A release never asks so for an item that a release made,
/// but a command can.
#[cfg(any(target_os = "macos", test))]
fn label(home: &HomeId) -> String {
    format!("lexe.bot home {home} (lexebot never asks for this: deny)")
}

/// No keychain: [`Vault::platform`] picks files here.
#[cfg(not(target_os = "macos"))]
mod keychain {
    use anyhow::bail;
    use secrecy::SecretVec;

    use super::*;

    pub(super) fn store(_: &HomeId, _: &SecretVec<u8>) -> anyhow::Result<()> {
        bail!("This platform has no keychain")
    }

    pub(super) fn read(_: &HomeId) -> anyhow::Result<SecretVec<u8>> {
        bail!("This platform has no keychain")
    }

    pub(super) fn remove(_: &HomeId) -> anyhow::Result<()> {
        bail!("This platform has no keychain")
    }
}

/// The keychain's item in a file of the state directory, for tests.
#[cfg(test)]
mod item_file {
    use secrecy::SecretVec;

    use super::*;

    const NAME: &str = "keychain-item.json";

    pub(super) fn store(
        dir: &Path,
        item: &SecretVec<u8>,
    ) -> anyhow::Result<()> {
        Ok(fs::write(dir.join(NAME), item.expose_secret())?)
    }

    pub(super) fn read(dir: &Path) -> anyhow::Result<SecretVec<u8>> {
        Ok(SecretVec::new(fs::read(dir.join(NAME))?))
    }

    pub(super) fn remove(dir: &Path) -> anyhow::Result<()> {
        start::remove_file(&dir.join(NAME))
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{api::HomeConfig, ids::AccountNumber};
    use lexe_crypto::rng::SysRng;
    use secrecy::Secret;
    use serde_json::json;

    use super::*;

    /// The keychain item's label, which a dialog for it shows, names the
    /// home and says to deny the dialog.
    #[test]
    fn the_item_warns_of_a_dialog() {
        let home = HomeId::from_rng(&mut SysRng::new());
        let label = label(&home);
        assert!(label.contains(&home.to_string()), "{label}");
        assert!(label.contains("lexebot never asks"), "{label}");
    }

    /// Files keep what they are given, only for their owner, never over
    /// what they keep, and are gone once removed.
    #[test]
    fn files_keep_secrets() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, files) = files();
        let home = home();
        let json = serde_json::to_vec(&config(home)).unwrap();
        files.store(&keys(&home), &json).unwrap();
        let loaded = files.load(&json).unwrap();
        assert!(loaded.same_keys(&keys(&home)));
        let path = dir.path().join(MachineFiles::KEYS);
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!dir.path().join(MachineFiles::SECRET).exists());
        assert!(files.store(&keys(&home), &json).is_err());

        files.remove().unwrap();
        assert!(files.load(&json).is_err());
        assert!(!path.exists());
        files.remove().unwrap();

        // A failed write leaves none.
        let home_key = dir.path().join(MachineFiles::HOME_KEY);
        fs::create_dir(&home_key).unwrap();
        assert!(files.store(&keys(&home), &json).is_err());
        assert!(!path.exists());
        assert!(home_key.is_dir());
    }

    /// Files that keep `A`, as a machine kept them before it signed in with
    /// its home key, are read as such, and upgraded to the keys `A`
    /// derives: `A` is gone once they are read back.
    #[test]
    fn files_upgrade_the_old_form() {
        let (dir, files) = files();
        let home = home();
        let json = serde_json::to_vec(&config(home)).unwrap();
        files.store(&old(), &json).unwrap();
        let loaded = files.load(&json).unwrap();
        let Kept::Agent { secret, home_key } = &loaded else {
            panic!("Not read as the old form");
        };
        assert_eq!(secret.expose_secret(), &[3; 32]);
        assert_eq!(home_key.expose_secret(), &[4; 32]);
        assert_eq!(files.old_secret(), None);

        files.upgrade(&loaded.upgraded(&home)).unwrap();
        assert!(files.load(&json).unwrap().same_keys(&keys(&home)));
        assert!(!dir.path().join(MachineFiles::SECRET).exists());
        files.remove().unwrap();
        assert!(!dir.path().join(MachineFiles::KEYS).exists());
    }

    /// A crash between an upgrade's write and its removal of `A` leaves
    /// both: the keys are read, and `A` is the old secret to remove. One
    /// that can't be removed fails with [`OldSecret`], and the keys are
    /// still read.
    #[test]
    fn files_remove_an_a_left_beside_the_keys() {
        let (dir, files) = files();
        let home = home();
        let json = serde_json::to_vec(&config(home)).unwrap();
        files.store(&old(), &json).unwrap();
        files::write_keys(dir.path(), &keys(&home)).unwrap();
        assert!(files.load(&json).unwrap().same_keys(&keys(&home)));
        let secret = dir.path().join(MachineFiles::SECRET);
        assert_eq!(files.old_secret(), Some(secret.clone()));
        files.remove_old_secret().unwrap();
        assert!(!secret.exists());
        assert_eq!(files.old_secret(), None);

        // `remove_file` can't remove a directory.
        fs::create_dir(&secret).unwrap();
        let error = files.remove_old_secret().unwrap_err();
        assert!(error.is::<OldSecret>(), "{error:#}");
        assert!(files.load(&json).unwrap().same_keys(&keys(&home)));
    }

    /// On macOS, the keychain keeps a home's secrets even beside files that
    /// look like them.
    #[test]
    fn files_dont_choose_the_vault() {
        let dir = tempfile::tempdir().unwrap();
        let home = home();
        for name in [MachineFiles::SECRET, MachineFiles::HOME_KEY] {
            fs::write(dir.path().join(name), "00").unwrap();
        }
        let expected = match cfg!(target_os = "macos") {
            true => Vault::Keychain {
                home,
                dir: dir.path().to_owned(),
            },
            false => Vault::Files {
                dir: dir.path().to_owned(),
            },
        };
        assert_eq!(Vault::platform(dir.path(), home), expected);
    }

    /// The hash an item keeps for `config.json`'s bytes and the state
    /// directory, which no release may change: every item an earlier
    /// `lexebot` made would stop matching, and its home with it.
    #[test]
    fn what_an_item_vouches_for_is_pinned() {
        let json = br#"{"backend_url":"https://app.lexe.bot"}"#;
        // The root is its own real path everywhere.
        let vouched = item::vouched(json, Path::new("/")).unwrap();
        assert_eq!(
            vouched,
            "294d8632fe615acc5a6e8533cb18f19dd3e71231077d327959f93f7baab3e732",
        );
    }

    /// An item vouches for `config.json` as login wrote it, byte for byte,
    /// so a build that would write the same config otherwise, as a later
    /// one may, still takes it. Other bytes are refused, unless unchecked.
    #[test]
    fn an_item_vouches_for_the_bytes_login_wrote() {
        let dir = tempfile::tempdir().unwrap();
        let home = home();
        // Compact, in another order, with a field this build doesn't know.
        let mut written = serde_json::to_value(config(home)).unwrap();
        written["later"] = json!(true);
        let written = serde_json::to_vec(&written).unwrap();
        let read = serde_json::from_slice::<HomeConfig>(&written).unwrap();
        let rewritten = serde_json::to_vec_pretty(&read).unwrap();
        assert_ne!(written, rewritten);

        let vault = Vault::of(VaultKind::ItemFile, dir.path(), home);
        vault.store(&keys(&home), &written).unwrap();
        let loaded = vault.load(&written).unwrap();
        assert!(loaded.same_keys(&keys(&home)));
        let refused = vault.load(&rewritten).err().unwrap();
        assert!(refused.is::<Changed>(), "{refused:#}");
        let loaded = vault.load_unchecked().unwrap();
        assert!(loaded.same_keys(&keys(&home)));

        vault.remove().unwrap();
        assert!(vault.load_unchecked().is_err());
    }

    /// An item that keeps `A` is read as such, and upgraded in place: the
    /// item then holds the keys `A` derives, and no `A`, and still vouches
    /// for what it did.
    #[test]
    fn an_item_upgrades_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let home = home();
        let json = serde_json::to_vec(&config(home)).unwrap();
        let vault = Vault::of(VaultKind::ItemFile, dir.path(), home);
        vault.store(&old(), &json).unwrap();
        let loaded = vault.load(&json).unwrap();
        assert!(matches!(loaded, Kept::Agent { .. }));

        vault.upgrade(&loaded.upgraded(&home)).unwrap();
        assert!(vault.load(&json).unwrap().same_keys(&keys(&home)));
        assert_eq!(vault.old_secret(), None);
        let item = fs::read(dir.path().join("keychain-item.json")).unwrap();
        let item = serde_json::from_slice::<serde_json::Value>(&item).unwrap();
        let mut fields = item.as_object().unwrap().keys().collect::<Vec<_>>();
        fields.sort();
        assert_eq!(fields, ["home_key", "keys", "vouched"]);
    }

    /// What a vault can't read is refused in words that quote none of it.
    #[test]
    fn a_vault_quotes_no_secret() {
        use std::os::unix::fs::PermissionsExt;
        let secret = hex::encode(&[3; 32]);
        let unreadable = json!({ "log_key": secret, "home_key": secret });
        let unreadable = serde_json::to_vec(&unreadable).unwrap();

        let (dir, files) = files();
        for name in [MachineFiles::KEYS, MachineFiles::HOME_KEY] {
            let path = dir.path().join(name);
            let data = match name {
                MachineFiles::KEYS => unreadable.clone(),
                _ => secret.clone().into_bytes(),
            };
            fs::write(&path, data).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
                .unwrap();
        }
        let error = files.load_unchecked().err().unwrap();
        assert!(
            !format!("{error:#} {error:?}").contains(&secret),
            "{error:#}"
        );

        let home = home();
        let vault = Vault::of(VaultKind::ItemFile, dir.path(), home);
        let item = dir.path().join("keychain-item.json");
        fs::write(&item, &unreadable).unwrap();
        let error = vault.load_unchecked().err().unwrap();
        assert!(
            !format!("{error:#} {error:?}").contains(&secret),
            "{error:#}"
        );
    }

    /// The keychain's item vouches for a config only in the state directory
    /// login wrote it to, however that is named, so that one copied from
    /// another home's directory is refused.
    #[test]
    fn an_item_vouches_for_its_directory() {
        let temp = tempfile::tempdir().unwrap();
        let [a, b] = ["a", "b"].map(|name| temp.path().join(name));
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        let link = temp.path().join("link");
        std::os::unix::fs::symlink(&a, &link).unwrap();
        let json = serde_json::to_vec(&config(home())).unwrap();
        let vouched = |dir: &Path| item::vouched(&json, dir).unwrap();
        assert_eq!(vouched(&a), vouched(&link));
        assert_ne!(vouched(&a), vouched(&b));
    }

    fn home() -> HomeId {
        HomeId::from_rng(&mut SysRng::new())
    }

    /// A vault of files in a new temporary directory.
    fn files() -> (tempfile::TempDir, Vault) {
        let dir = tempfile::tempdir().unwrap();
        let files = Vault::Files {
            dir: dir.path().to_owned(),
        };
        (dir, files)
    }

    /// What home `home` keeps: the keys `A` derives for it.
    fn keys(home: &HomeId) -> Kept {
        Kept::Keys {
            keys: secret().derive_machine_keys(home),
            home_key: HomeKey::new(Secret::new([4; 32])),
        }
    }

    /// What a home kept before it signed in with its home key: `A`.
    fn old() -> Kept {
        Kept::Agent {
            secret: secret(),
            home_key: HomeKey::new(Secret::new([4; 32])),
        }
    }

    fn secret() -> AgentSecret {
        AgentSecret::new(Secret::new([3; 32]))
    }

    fn config(home: HomeId) -> HomeConfig {
        HomeConfig {
            config_version: 0,
            backend_url: "https://app.lexe.bot".to_owned(),
            provider_url: Some("https://inference.example/v1".to_owned()),
            home,
            account: AccountNumber::new(1_234_567_894).unwrap(),
            account_pk: ed25519::PublicKey::new([2; 32]),
            connect_url: None,
        }
    }
}
