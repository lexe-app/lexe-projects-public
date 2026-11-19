//! Where a machine home's agent secret and home key rest, which `lexebot login`
//! puts there and `lexebot run` reads:
//!
//! - On macOS, the login keychain, one generic password per home, whose access
//!   list trusts only the `lexebot` binary that made it. Another program of the
//!   user that asks for it gets it only if the user allows it, in a dialog that
//!   takes their password. Until releases are signed, a rebuilt `lexebot` is
//!   another program too.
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
//! of the config login wrote and of its state directory's real path, and a
//! config that differs, or sits elsewhere, is refused. Files would add
//! nothing: whoever can change `config.json` can read the files beside it.

use std::{
    fs,
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    str::FromStr,
};

use anyhow::{Context, ensure};
use lexe_bot_core::{
    api::HomeConfig,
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
}

/// Where one home's secrets rest. See the module docs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Vault {
    /// The login keychain's item for the home, whose state directory is
    /// `dir`.
    Keychain { home: HomeId, dir: PathBuf },
    /// Files in the state directory.
    Files { dir: PathBuf },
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
        match kind {
            VaultKind::Platform => Self::platform(state_dir, home),
            VaultKind::Files => Self::Files {
                dir: state_dir.to_owned(),
            },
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

    /// Keeps `kept` for the home `config` describes.
    pub fn store(
        &self,
        kept: &Kept,
        config: &HomeConfig,
    ) -> anyhow::Result<()> {
        match self {
            Self::Keychain { home, dir } =>
                keychain::store(home, dir, kept, config),
            Self::Files { dir } => files::store(dir, kept),
        }
    }

    /// What is kept for the home `config` describes. Fails with [`Changed`]
    /// if the keychain kept it for another config.
    pub fn load(&self, config: &HomeConfig) -> anyhow::Result<Kept> {
        match self {
            Self::Keychain { home, dir } => keychain::load(home, dir, config),
            Self::Files { dir } => files::load(dir),
        }
    }

    /// Removes what is kept, if anything is.
    pub fn remove(&self) -> anyhow::Result<()> {
        match self {
            Self::Keychain { home, .. } => keychain::remove(home),
            Self::Files { dir } => files::remove(dir),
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

/// `config.json` differs from the config the keychain's item was kept for,
/// or sits in another state directory.
#[derive(Debug, thiserror::Error)]
#[error(
    "config.json was changed outside lexebot: it isn't what login wrote for \
     home {0} in this directory, so lexebot won't use it"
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

#[cfg(target_os = "macos")]
mod keychain {
    use secrecy::{ExposeSecret, SecretVec};
    use security_framework::passwords::{self, PasswordOptions};

    use super::*;

    /// Every home's item's service; its account is the home's id.
    const SERVICE: &str = "lexe.bot";
    /// What the keychain answers for an item it doesn't have.
    const NOT_FOUND: i32 = -25300;

    fn item(home: &HomeId) -> PasswordOptions {
        PasswordOptions::new_generic_password(SERVICE, &home.to_string())
    }

    /// What an item holds: `K` is [`Kept`], or a reference to it.
    #[derive(Serialize, Deserialize)]
    struct Item<K> {
        #[serde(flatten)]
        kept: K,
        /// What it vouches for, as [`vouched`] hashes it.
        vouched: String,
    }

    pub(super) fn store(
        home: &HomeId,
        dir: &Path,
        kept: &Kept,
        config: &HomeConfig,
    ) -> anyhow::Result<()> {
        let held = Item {
            kept,
            vouched: vouched(config, dir)?,
        };
        let json = SecretVec::new(serde_json::to_vec(&held)?);
        let mut item = item(home);
        item.set_label(&label(home));
        passwords::set_generic_password_options(json.expose_secret(), item)
            .context("Failed to keep the home's secrets in the keychain")
    }

    pub(super) fn load(
        home: &HomeId,
        dir: &Path,
        config: &HomeConfig,
    ) -> anyhow::Result<Kept> {
        let json =
            passwords::generic_password(item(home)).map_err(|e| Refused {
                home: *home,
                why: e.to_string(),
            })?;
        let json = SecretVec::new(json);
        let held = serde_json::from_slice::<Item<Kept>>(json.expose_secret())
            .with_context(|| {
            format!("The keychain's item for home {home} is malformed")
        })?;
        ensure!(held.vouched == vouched(config, dir)?, Changed(*home));
        Ok(held.kept)
    }

    pub(super) fn remove(home: &HomeId) -> anyhow::Result<()> {
        match passwords::delete_generic_password_options(item(home)) {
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
/// made the item. A released `lexebot` never asks so, but a command can.
#[cfg(any(target_os = "macos", test))]
fn label(home: &HomeId) -> String {
    format!("lexe.bot home {home} (lexebot never asks for this: deny)")
}

/// What the keychain's item of a home vouches for, hashed: `config`, in the
/// state directory `dir`, by its real path.
#[cfg(any(target_os = "macos", test))]
fn vouched(config: &HomeConfig, dir: &Path) -> anyhow::Result<String> {
    use lexe_byte_array::ByteArray;
    use lexe_hex::hex;
    use lexe_sha256::sha256;

    #[derive(Serialize)]
    struct Vouched<'a> {
        config: &'a HomeConfig,
        state_dir: &'a Path,
    }
    let state_dir = &fs::canonicalize(dir)
        .with_context(|| format!("Failed to resolve {}", dir.display()))?;
    let json = serde_json::to_vec(&Vouched { config, state_dir })?;
    Ok(hex::encode(&sha256::digest(&json).to_array()))
}

/// No keychain: [`Vault::platform`] picks files here.
#[cfg(not(target_os = "macos"))]
mod keychain {
    use anyhow::bail;

    use super::*;

    pub(super) fn store(
        _: &HomeId,
        _: &Path,
        _: &Kept,
        _: &HomeConfig,
    ) -> anyhow::Result<()> {
        bail!("This platform has no keychain")
    }

    pub(super) fn load(
        _: &HomeId,
        _: &Path,
        _: &HomeConfig,
    ) -> anyhow::Result<Kept> {
        bail!("This platform has no keychain")
    }

    pub(super) fn remove(_: &HomeId) -> anyhow::Result<()> {
        bail!("This platform has no keychain")
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::ids::AccountNumber;
    use lexe_crypto::{ed25519, rng::SysRng};
    use secrecy::{ExposeSecret, Secret};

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
        let home = HomeId::from_rng(&mut SysRng::new());
        let kept = || Kept {
            secret: AgentSecret::new(Secret::new([3; 32])),
            home_key: HomeKey::new(Secret::new([4; 32])),
        };
        let files = Vault::Files {
            dir: dir.path().to_owned(),
        };
        let config = HomeConfig {
            config_version: 0,
            backend_url: "https://app.lexe.bot".to_owned(),
            provider_url: "https://inference.example/v1".to_owned(),
            home,
            account: AccountNumber::new(1_234_567_894).unwrap(),
            account_pk: ed25519::PublicKey::new([2; 32]),
            connect_url: None,
        };
        files.store(&kept(), &config).unwrap();
        let loaded = files.load(&config).unwrap();
        assert_eq!(loaded.secret.expose_secret(), &[3; 32]);
        assert_eq!(loaded.home_key.expose_secret(), &[4; 32]);
        let secret = dir.path().join(MachineFiles::SECRET);
        let mode = fs::metadata(&secret).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(files.store(&kept(), &config).is_err());

        files.remove().unwrap();
        assert!(files.load(&config).is_err());
        assert!(!secret.exists());
        files.remove().unwrap();

        // A failed write leaves none.
        let home_key = dir.path().join(MachineFiles::HOME_KEY);
        fs::create_dir(&home_key).unwrap();
        assert!(files.store(&kept(), &config).is_err());
        assert!(!secret.exists());
        assert!(home_key.is_dir());
    }

    /// On macOS, the keychain keeps a home's secrets even beside files that
    /// look like them.
    #[test]
    fn files_dont_choose_the_vault() {
        let dir = tempfile::tempdir().unwrap();
        let home = HomeId::from_rng(&mut SysRng::new());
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
        let config = HomeConfig {
            config_version: 0,
            backend_url: "https://app.lexe.bot".to_owned(),
            provider_url: "https://inference.example/v1".to_owned(),
            home: HomeId::from_rng(&mut SysRng::new()),
            account: AccountNumber::new(1_234_567_894).unwrap(),
            account_pk: ed25519::PublicKey::new([2; 32]),
            connect_url: None,
        };
        let vouched = |dir: &Path| vouched(&config, dir).unwrap();
        assert_eq!(vouched(&a), vouched(&link));
        assert_ne!(vouched(&a), vouched(&b));
    }
}
