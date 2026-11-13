//! A machine home's paired devices: their keys, kept in its state directory
//! and never in the log, and the one pairing code open at a time.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use lexe_bot_core::session::PairingCode;
use lexe_crypto::{ed25519, rng::SysRng};

/// The paired devices and the open code.
pub struct Pairing {
    path: PathBuf,
    keys: Vec<ed25519::PublicKey>,
    code: Option<PairingCode>,
}

impl Pairing {
    /// The devices paired so far, kept at `path`.
    pub fn open(path: &Path) -> io::Result<Self> {
        let keys = match fs::read(path) {
            Ok(json) =>
                serde_json::from_slice(&json).map_err(io::Error::other)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        Ok(Self {
            path: path.to_owned(),
            keys,
            code: None,
        })
    }

    pub fn keys(&self) -> &[ed25519::PublicKey] {
        &self.keys
    }

    /// The open code, if any, for an answer to a device.
    pub fn code(&mut self) -> Option<&mut PairingCode> {
        self.code.as_mut()
    }

    /// Opens a fresh code at `now`, unix seconds, replacing any open one.
    /// Returns it as shown, and when it expires.
    pub fn open_code(&mut self, now: u64) -> (String, u64) {
        let code = PairingCode::from_rng(&mut SysRng::new(), now);
        let shown = code.display();
        self.code = Some(code);
        (shown, now + PairingCode::LIFETIME_SECS)
    }

    /// Keeps `device` as paired, and retires the code.
    pub fn paired(&mut self, device: ed25519::PublicKey) -> io::Result<()> {
        self.code = None;
        if self.keys.contains(&device) {
            return Ok(());
        }
        self.keys.push(device);
        let json = serde_json::to_vec_pretty(&self.keys).expect("Serializes");
        let tmp = self.path.with_extension("tmp");
        helpers::write_private(&tmp, &json)?;
        fs::rename(&tmp, &self.path)
    }
}

mod helpers {
    use super::*;

    /// Writes `data` to a file at `path` that only its owner may read.
    pub(super) fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
        use std::io::Write;
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path)?.write_all(data)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn paired_keys_last() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("paired.json");
        let mut pairing = Pairing::open(&path).unwrap();
        assert!(pairing.keys().is_empty());
        assert!(pairing.code().is_none());

        let (code, expires_at) = pairing.open_code(1_000);
        assert_eq!(code.len(), 9);
        assert_eq!(expires_at, 1_000 + PairingCode::LIFETIME_SECS);
        assert!(pairing.code().is_some());
        let device = ed25519::PublicKey::new([7; 32]);
        pairing.paired(device).unwrap();
        pairing.paired(device).unwrap();
        assert!(pairing.code().is_none());

        let pairing = Pairing::open(&path).unwrap();
        assert_eq!(pairing.keys(), [device]);
    }
}
