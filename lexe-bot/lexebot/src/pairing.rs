//! A machine home's paired devices: which they are, by the keys they sign
//! with, kept in its state directory and never in the log, and the one
//! pairing code open at a time.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use lexe_bot_core::session::PairingCode;
use lexe_crypto::{ed25519, rng::SysRng};

use crate::start;

/// The paired devices and the open code.
pub struct Pairing {
    path: PathBuf,
    keys: Vec<ed25519::PublicKey>,
    code: Option<PairingCode>,
}

impl Pairing {
    /// Why the home refuses a request of a device that isn't paired.
    pub const UNPAIRED: &str = "This device isn't paired with this computer. Run `lexebot pair` \
         there, type the code here, then send this again.";
    /// Why it refuses one that no device signed, or whose signature doesn't
    /// hold: an older release's, which doesn't sign, or a forger's.
    pub const UNSIGNED: &str = "This device runs a version of lexe.bot too old for this computer. \
         Update the app, or reload lexe.bot, then send this again.";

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

    /// Why the home refuses a request in a record that `device` signed, if
    /// it does: it takes only a paired device's. `None` is a record that no
    /// device's signature holds in.
    pub fn refusal(
        &self,
        device: Option<&ed25519::PublicKey>,
    ) -> Option<&'static str> {
        match device {
            Some(device) if self.keys.contains(device) => None,
            Some(_) => Some(Self::UNPAIRED),
            None => Some(Self::UNSIGNED),
        }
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
        start::write_whole(&self.path, &json)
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
