//! Where a machine home's agent secret and home key rest, which `botd login`
//! puts there and `botd run` reads:
//!
//! - On macOS, the login keychain, one generic password per home, whose access
//!   list trusts only the `botd` binary that made it. Another program of the
//!   user that asks for it gets it only if the user allows it, in a dialog that
//!   takes their password. Until releases are signed, a rebuilt `botd` is
//!   another program too.
//! - Elsewhere, `secret` and `home-key` in the state directory, which only the
//!   user may read. Linux's Secret Service would add nothing: it answers any
//!   program of the user.
//!
//! A state directory that has those files keeps its secrets there on macOS
//! too, as the fake backend and the tests write them.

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

/// Where one home's secrets rest. See the module docs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Vault {
    /// The login keychain's item for the home.
    Keychain { home: HomeId },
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
    /// Where `botd login` keeps the secrets of home `home`, whose state
    /// directory is `state_dir`, on this platform.
    pub fn platform(state_dir: &Path, home: HomeId) -> Self {
        match cfg!(target_os = "macos") {
            true => Self::Keychain { home },
            false => Self::Files {
                dir: state_dir.to_owned(),
            },
        }
    }

    /// Where home `home`, whose state directory is `state_dir`, keeps its
    /// secrets: in files if they are there, else in the platform's place.
    pub fn of(state_dir: &Path, home: HomeId) -> Self {
        match state_dir.join(MachineFiles::SECRET).exists() {
            true => Self::Files {
                dir: state_dir.to_owned(),
            },
            false => Self::platform(state_dir, home),
        }
    }

    pub fn store(&self, kept: &Kept) -> anyhow::Result<()> {
        match self {
            Self::Keychain { home } => keychain::store(home, kept),
            Self::Files { dir } => files::store(dir, kept),
        }
    }

    pub fn load(&self) -> anyhow::Result<Kept> {
        match self {
            Self::Keychain { home } => keychain::load(home),
            Self::Files { dir } => files::load(dir),
        }
    }

    /// Removes what is kept, if anything is.
    pub fn remove(&self) -> anyhow::Result<()> {
        match self {
            Self::Keychain { home } => keychain::remove(home),
            Self::Files { dir } => files::remove(dir),
        }
    }
}

/// The keychain refused a home's secrets, as when the user denied `botd`
/// or the item is gone; asking again at once would only ask the user
/// again.
#[derive(Debug, thiserror::Error)]
#[error("The keychain didn't give botd home {home}'s secrets: {why}")]
pub struct Refused {
    home: HomeId,
    why: String,
}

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

    pub(super) fn store(home: &HomeId, kept: &Kept) -> anyhow::Result<()> {
        let json = SecretVec::new(serde_json::to_vec(kept)?);
        let mut item = item(home);
        item.set_label(&format!("lexe.bot home {home}"));
        passwords::set_generic_password_options(json.expose_secret(), item)
            .context("Failed to keep the home's secrets in the keychain")
    }

    pub(super) fn load(home: &HomeId) -> anyhow::Result<Kept> {
        let json =
            passwords::generic_password(item(home)).map_err(|e| Refused {
                home: *home,
                why: e.to_string(),
            })?;
        let json = SecretVec::new(json);
        serde_json::from_slice(json.expose_secret()).with_context(|| {
            format!("The keychain's item for home {home} is malformed")
        })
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

/// No keychain: [`Vault::platform`] picks files here.
#[cfg(not(target_os = "macos"))]
mod keychain {
    use anyhow::bail;

    use super::*;

    pub(super) fn store(_: &HomeId, _: &Kept) -> anyhow::Result<()> {
        bail!("This platform has no keychain")
    }

    pub(super) fn load(_: &HomeId) -> anyhow::Result<Kept> {
        bail!("This platform has no keychain")
    }

    pub(super) fn remove(_: &HomeId) -> anyhow::Result<()> {
        bail!("This platform has no keychain")
    }
}

#[cfg(test)]
mod test {
    use lexe_crypto::rng::SysRng;
    use secrecy::{ExposeSecret, Secret};

    use super::*;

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
        let platform = Vault::platform(dir.path(), home);
        assert_eq!(Vault::of(dir.path(), home), platform);

        files.store(&kept()).unwrap();
        assert_eq!(Vault::of(dir.path(), home), files);
        let loaded = files.load().unwrap();
        assert_eq!(loaded.secret.expose_secret(), &[3; 32]);
        assert_eq!(loaded.home_key.expose_secret(), &[4; 32]);
        let secret = dir.path().join(MachineFiles::SECRET);
        let mode = fs::metadata(&secret).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(files.store(&kept()).is_err());

        files.remove().unwrap();
        assert!(files.load().is_err());
        assert!(!secret.exists());
        files.remove().unwrap();

        // A failed write leaves none.
        let home_key = dir.path().join(MachineFiles::HOME_KEY);
        fs::create_dir(&home_key).unwrap();
        assert!(files.store(&kept()).is_err());
        assert!(!secret.exists());
        assert!(home_key.is_dir());
    }
}
