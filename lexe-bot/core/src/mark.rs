//! A cloud home's mark: how far it read the log, which it keeps on its
//! computer, as it keeps no replica, so that its next start can tell
//! whether the server's log still holds what it read.
//!
//! Anything on the computer can write there, so a mark is HMAC-SHA256
//! under the home's [`MarkKey`], and one that doesn't verify is no mark.
//! Its 72 bytes are the sequence number (8, big-endian), the chained hash
//! through that record ([`Mark::chain`]), and the tag, over a version
//! label, the home's id and the 40 bytes before it.

use lexe_byte_array::ByteArray;
use lexe_crypto::hmac;
use lexe_sha256::sha256;
use lexe_std::array;
use secrecy::{ExposeSecret, Secret};

use crate::{ids::HomeId, keys::AgentSecret};

/// Signs and verifies one cloud home's mark.
pub struct MarkKey {
    key: hmac::Key,
    home: HomeId,
}

/// How far a cloud home read the log: the last record's sequence number,
/// and the hash of every record through it, chained.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Mark {
    pub seq: u64,
    pub hash: [u8; 32],
}

impl MarkKey {
    // Every mark depends on these two: a change to either leaves them all
    // unverifiable, which starts each cloud home as a new reader.
    /// The HKDF info under `A`, before the home's id.
    const LABEL: &[u8] = b"mark key";
    /// The tag's domain, which names the mark's version.
    const DOMAIN: [u8; 32] = array::pad(*b"lexe.bot/log-mark/v1");

    /// The key of home `home`'s mark.
    pub fn derive(secret: &AgentSecret, home: &HomeId) -> Self {
        let seed = Self::derive_bytes(secret, home);
        Self {
            key: hmac::Key::from_seed(seed.expose_secret()),
            home: *home,
        }
    }

    fn derive_bytes(secret: &AgentSecret, home: &HomeId) -> Secret<[u8; 32]> {
        Secret::new(secret.derive(&[Self::LABEL, home.as_slice()]))
    }

    /// `mark`, signed, in [`Mark::LEN`] bytes.
    pub fn sign(&self, mark: &Mark) -> Vec<u8> {
        let aad = [self.home.as_slice()];
        self.key
            .sign_and_append(&Self::DOMAIN, &aad, Some(40), &|out| {
                out.extend_from_slice(&mark.seq.to_be_bytes());
                out.extend_from_slice(&mark.hash);
            })
    }

    /// The mark in `signed`, if this key signed it. Constant-time.
    pub fn verify(&self, signed: &[u8]) -> Option<Mark> {
        if signed.len() != Mark::LEN {
            return None;
        }
        let aad = [self.home.as_slice()];
        let plaintext = self.key.verify(&Self::DOMAIN, &aad, signed).ok()?;
        let (seq, hash) = plaintext.split_first_chunk::<8>()?;
        Some(Mark {
            seq: u64::from_be_bytes(*seq),
            hash: hash.try_into().ok()?,
        })
    }
}

impl Mark {
    /// A signed mark's length.
    pub const LEN: usize = 8 + 32 + hmac::TAG_LEN;
    /// The chained hash before record 1.
    pub const START: [u8; 32] = [0; 32];

    /// The chained hash through a record, from `before`, the chained hash
    /// through the record before it, and `record`, its entry's hash
    /// ([`entry_hash`]).
    ///
    /// [`entry_hash`]: crate::log::erase::entry_hash
    pub fn chain(before: &[u8; 32], record: &[u8; 32]) -> [u8; 32] {
        sha256::digest_many(&[before, record]).to_array()
    }
}

#[cfg(test)]
mod test {
    use lexe_hex::hex;

    use super::*;

    fn agent_secret() -> AgentSecret {
        AgentSecret::new(Secret::new([0; 32]))
    }

    fn home() -> HomeId {
        HomeId::from_array([1; 16])
    }

    fn mark() -> Mark {
        let hash = Mark::chain(&Mark::START, &[2; 32]);
        Mark { seq: 1, hash }
    }

    /// Pins the key's derivation, the chain and the signed bytes.
    /// Recomputed independently with Python's `hmac` and `hashlib`, as
    /// HKDF-SHA256 under the agent secret's salt, then HMAC-SHA256 as
    /// `lexe_crypto::hmac` lays it out.
    #[test]
    fn mark_snapshot() {
        let seed = MarkKey::derive_bytes(&agent_secret(), &home());
        assert_eq!(
            hex::encode(seed.expose_secret()),
            "97d01e7fa1ba7a6b1c07975995e0fbba79469b2ba9dcc1e32cdfebf2e26ae694",
        );
        assert_eq!(
            hex::encode(&mark().hash),
            "36b7217f9799dadcda3546267e32d6774a1ce2a76de7c20c336f160e68481c38",
        );
        let key = MarkKey::derive(&agent_secret(), &home());
        let signed = hex::encode(&key.sign(&mark()));
        let (plaintext, tag) = signed.split_at(80);
        assert_eq!(
            plaintext,
            "0000000000000001\
             36b7217f9799dadcda3546267e32d6774a1ce2a76de7c20c336f160e68481c38",
        );
        assert_eq!(
            tag,
            "700980845896f65005fc9673ca7535f644dd448b8be2c389b0c2c70c90a468dc",
        );
    }

    /// A mark verifies as itself, and not under another home's key, nor
    /// with a byte changed, cut short or added.
    #[test]
    fn only_a_signed_mark_verifies() {
        let key = MarkKey::derive(&agent_secret(), &home());
        let signed = key.sign(&mark());
        assert_eq!(signed.len(), Mark::LEN);
        assert_eq!(key.verify(&signed), Some(mark()));

        let other = HomeId::from_array([2; 16]);
        let other = MarkKey::derive(&agent_secret(), &other);
        assert_eq!(other.verify(&signed), None);
        for i in 0..signed.len() {
            let mut changed = signed.clone();
            changed[i] ^= 1;
            assert_eq!(key.verify(&changed), None);
        }
        assert_eq!(key.verify(&signed[..Mark::LEN - 1]), None);
        assert_eq!(key.verify(&[signed.as_slice(), &[0]].concat()), None);
        assert_eq!(key.verify(&[]), None);
    }
}
