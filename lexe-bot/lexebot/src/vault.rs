//! Where a machine home's agent secret and home key rest, which `lexebot login`
//! puts there and `lexebot run` reads:
//!
//! - On macOS, the login keychain, one generic password per home, whose access
//!   list trusts only the `lexebot` that made it, by its designated
//!   requirement. Another program of the user that asks for it gets it only if
//!   the user allows it, in a dialog that takes their password. A release's
//!   requirement names its fixed identifier and Lexe's team alone, so each
//!   release is the same program to the keychain; any other build's names its
//!   hash, so a rebuilt `lexebot` is another program.
//! - Elsewhere, `secret` and `home-key` in the state directory, which only the
//!   user may read. Linux's Secret Service would add nothing: it answers any
//!   program of the user.
//!
//! On macOS, a home's secrets are in the keychain whatever its state
//! directory holds, as a program of the user could write a `secret` and a
//! `home-key` of its own there, to keep `lexebot` from the keychain and its
//! check of `config.json`. Only the tests keep them in files there.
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
    fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, ensure};
use lexe_bot_core::{
    ids::HomeId,
    keys::{AgentSecret, HomeKey},
};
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
pub struct Kept {
    pub secret: AgentSecret,
    pub home_key: HomeKey,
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

/// The secret in hex at `path`.
pub fn read_hex<T: FromStr>(path: &Path) -> anyhow::Result<T> {
    let shown = path.display();
    let hex = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {shown}"))?;
    T::from_str(hex.trim())
        .map_err(|_| anyhow::anyhow!("{shown} is not a hex secret"))
}

mod files {
    use lexe_hex::hex;
    use secrecy::{ExposeSecret, SecretString};

    use super::*;

    const NAMES: [&str; 2] = [MachineFiles::SECRET, MachineFiles::HOME_KEY];

    /// Writes each secret in hex to a new file that only its owner may read,
    /// or, failing that, none.
    pub(super) fn store(dir: &Path, kept: &Kept) -> anyhow::Result<()> {
        let secrets =
            [kept.secret.expose_secret(), kept.home_key.expose_secret()];
        let mut made = Vec::new();
        for (name, secret) in NAMES.into_iter().zip(secrets) {
            let path = dir.join(name);
            let hex = SecretString::new(hex::encode(secret));
            let written = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .and_then(|mut file| {
                    made.push(path.clone());
                    file.write_all(hex.expose_secret().as_bytes())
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

    pub(super) fn load(dir: &Path) -> anyhow::Result<Kept> {
        let [secret, home_key] = NAMES.map(|name| dir.join(name));
        check_private(&secret)?;
        check_private(&home_key)?;
        Ok(Kept {
            secret: read_hex(&secret)?,
            home_key: read_hex(&home_key)?,
        })
    }

    pub(super) fn remove(dir: &Path) -> anyhow::Result<()> {
        NAMES
            .iter()
            .try_for_each(|name| start::remove_file(&dir.join(name)))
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
    use lexe_hex::hex;
    use lexe_sha256::sha256;
    use secrecy::{ExposeSecret, SecretVec};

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

    /// What home `home`'s `item` keeps. Fails with [`Changed`] unless it
    /// was kept for `config_json`, if given, in the state directory `dir`.
    pub(super) fn open(
        home: &HomeId,
        item: &SecretVec<u8>,
        dir: &Path,
        config_json: Option<&[u8]>,
    ) -> anyhow::Result<Kept> {
        let item = serde_json::from_slice::<Item<Kept>>(item.expose_secret())
            .with_context(|| {
            format!("The keychain's item for home {home} is malformed")
        })?;
        if let Some(config_json) = config_json {
            ensure!(item.vouched == vouched(config_json, dir)?, Changed(*home));
        }
        Ok(item.kept)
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
    use secrecy::{ExposeSecret, SecretVec};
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
    use secrecy::{ExposeSecret, SecretVec};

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
    use lexe_crypto::{ed25519, rng::SysRng};
    use secrecy::{ExposeSecret, Secret};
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
        let dir = tempfile::tempdir().unwrap();
        let files = Vault::Files {
            dir: dir.path().to_owned(),
        };
        let json = serde_json::to_vec(&config(home())).unwrap();
        files.store(&kept(), &json).unwrap();
        let loaded = files.load(&json).unwrap();
        assert_eq!(loaded.secret.expose_secret(), &[3; 32]);
        assert_eq!(loaded.home_key.expose_secret(), &[4; 32]);
        let secret = dir.path().join(MachineFiles::SECRET);
        let mode = fs::metadata(&secret).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(files.store(&kept(), &json).is_err());

        files.remove().unwrap();
        assert!(files.load(&json).is_err());
        assert!(!secret.exists());
        files.remove().unwrap();

        // A failed write leaves none.
        let home_key = dir.path().join(MachineFiles::HOME_KEY);
        fs::create_dir(&home_key).unwrap();
        assert!(files.store(&kept(), &json).is_err());
        assert!(!secret.exists());
        assert!(home_key.is_dir());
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
        vault.store(&kept(), &written).unwrap();
        let loaded = vault.load(&written).unwrap();
        assert_eq!(loaded.secret.expose_secret(), &[3; 32]);
        assert_eq!(loaded.home_key.expose_secret(), &[4; 32]);
        let refused = vault.load(&rewritten).err().unwrap();
        assert!(refused.is::<Changed>(), "{refused:#}");
        let loaded = vault.load_unchecked().unwrap();
        assert_eq!(loaded.secret.expose_secret(), &[3; 32]);

        vault.remove().unwrap();
        assert!(vault.load_unchecked().is_err());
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

    fn kept() -> Kept {
        Kept {
            secret: AgentSecret::new(Secret::new([3; 32])),
            home_key: HomeKey::new(Secret::new([4; 32])),
        }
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
