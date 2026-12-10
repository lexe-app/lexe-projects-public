//! Secret key files, as `lexe-cloud-log keygen` writes them: an Ed25519
//! secret key as 64 hex characters and a newline, readable by its owner
//! alone.

use std::{fs, io::Write, path::Path, str::FromStr};

use anyhow::Context;
use lexe_crypto::{ed25519, rng::SysRng};
use lexe_hex::hex;

/// Writes a new key to `path`, which must not exist, and returns it.
pub fn create(path: &Path) -> anyhow::Result<ed25519::KeyPair> {
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;

    let key = ed25519::KeyPair::from_rng(&mut SysRng::new());
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options
        .open(path)
        .with_context(|| format!("Failed to create {}", path.display()))?;
    writeln!(file, "{}", hex::encode(key.secret_key()))
        .and_then(|()| file.sync_all())
        .with_context(|| format!("Failed to write {}", path.display()))?;
    Ok(key)
}

/// Reads the key in `path`.
pub fn read(path: &Path) -> anyhow::Result<ed25519::KeyPair> {
    let key = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    ed25519::KeyPair::from_str(key.trim())
        .with_context(|| format!("Malformed key in {}", path.display()))
}

#[cfg(test)]
mod test {
    use super::*;

    /// A key reads back as written, to a file its owner alone may read, and
    /// is never written over.
    #[test]
    fn keys_round_trip_and_are_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("key");
        let key = create(&path).unwrap();
        assert_eq!(read(&path).unwrap().public_key(), key.public_key());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        assert!(create(&path).is_err());
        assert_eq!(read(&path).unwrap().public_key(), key.public_key());
    }
}
