//! The root secret `R` and the keys derived from it.
//!
//! `R` is the user's: their client generates it and keeps it. Nothing on a
//! host or in the control plane ever sees it. Two things derive from it:
//!
//! ```text
//! R  (RootSecret)
//! ├─ user key pair     signs as the user; its public key is the account
//! └─ H  (HostSecret)   provisioned to a host at every wake; cannot sign
//!    ├─ data disk key  for each data disk id
//!    ├─ instance key   for each instance id
//!    └─ service secret for each container service, by name
//! ```
//!
//! Every derivation is HKDF-SHA256 with the parent's salt and a label (and
//! an id or name) as info. A disk opens on any trusted host only while the
//! derivation of its key stays the same, and an account is its user key, so
//! no salt or label may ever change. Browsers reimplement the user key's.

use std::{fmt, io, str::FromStr};

use lexe_byte_array::ByteArray;
use lexe_crypto::{
    ed25519, hkdf,
    rng::{Crng, RngExt},
};
use lexe_hex::hex::{self, FromHex};
use lexe_serde::hexstr_or_bytes;
use lexe_std::array;
use secrecy::{ExposeSecret, Secret, SecretVec, zeroize::Zeroizing};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ids::{DataDiskId, InstanceId};

/// The user's root secret: 32 random bytes. Serialized as a 64-character
/// hex string.
pub struct RootSecret(Secret<[u8; 32]>);

/// What a host is provisioned with: 32 bytes derived from `R`, from which
/// the container's disk keys and service secret derive. Unlike `R`, it derives
/// no key that signs as the user. Serialized as a 64-character hex string.
pub struct HostSecret(Secret<[u8; 32]>);

/// A container service's own secret, which hostd hands it at start: 32 bytes
/// derived from the container's [`HostSecret`] and the service's name.
/// Serialized as a 64-character hex string.
pub struct ServiceSecret(Secret<[u8; 32]>);

/// A LUKS2 volume key: 64 bytes, used as the key file for a single disk.
pub struct DiskKey(Secret<[u8; 64]>);

/// A lexe.cloud account: the ed25519 public key of the user key pair
/// derived from `R`. Serialized as a 64-character hex string.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct UserPk(#[serde(with = "hexstr_or_bytes")] [u8; 32]);

impl RootSecret {
    /// We salt the HKDF for domain separation purposes.
    const HKDF_SALT: [u8; 32] = array::pad(*b"LEXE-REALM::RootSecret");

    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self(Secret::new(rng.gen_bytes()))
    }

    /// The key pair behind the user's [`UserPk`], which signs their
    /// requests to the control plane.
    pub fn derive_user_key_pair(&self) -> ed25519::KeyPair {
        let seed = Secret::new(self.derive(&[b"user key pair"]));
        ed25519::KeyPair::from_seed(seed.expose_secret())
    }

    /// Convenience function to derive the [`UserPk`].
    pub fn derive_user_pk(&self) -> UserPk {
        UserPk::from(*self.derive_user_key_pair().public_key())
    }

    /// The secret the user's hosts are provisioned with.
    pub fn derive_host_secret(&self) -> HostSecret {
        HostSecret::new(Secret::new(self.derive(&[b"host secret"])))
    }

    fn derive(&self, info: &[&[u8]]) -> [u8; 32] {
        hkdf_expand(&Self::HKDF_SALT, self.expose_secret(), info)
    }
}

impl HostSecret {
    /// We salt the HKDF for domain separation purposes.
    const HKDF_SALT: [u8; 32] = array::pad(*b"LEXE-REALM::HostSecret");

    /// The key for a user's portable data disk.
    pub fn derive_data_disk_key(&self, id: &DataDiskId) -> DiskKey {
        self.derive_disk_key(b"data disk", id.as_array())
    }

    /// The key for an instance's disposable state.
    pub fn derive_instance_key(&self, id: &InstanceId) -> DiskKey {
        self.derive_disk_key(b"instance", id.as_array())
    }

    /// The secret of the container service `name`.
    pub fn derive_service_secret(&self, name: &str) -> ServiceSecret {
        let secret = Secret::new(hkdf_expand(
            &Self::HKDF_SALT,
            self.expose_secret(),
            &[b"service", name.as_bytes()],
        ));
        ServiceSecret::new(secret)
    }

    fn derive_disk_key(&self, label: &[u8], id: &[u8; 16]) -> DiskKey {
        let prk = hkdf::Prk::extract(&Self::HKDF_SALT, self.expose_secret());
        let mut key = [0u8; 64];
        prk.expand(&[label, id], &mut key);
        DiskKey(Secret::new(key))
    }
}

/// `value`'s JSON, which holds a secret, written once into a buffer sized
/// for it, so that no smaller buffer with part of it is freed as it grows,
/// and zeroized on drop.
pub(crate) fn secret_json(value: &impl Serialize) -> SecretVec<u8> {
    /// Counts what is written to it.
    struct Counter(usize);

    impl io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, value).expect("Serializes to JSON");
    let mut json = Vec::with_capacity(counter.0);
    serde_json::to_writer(&mut json, value).expect("Serializes to JSON");
    SecretVec::new(json)
}

/// `bytes` as lowercase hex.
fn encode_hex(bytes: &[u8; 32]) -> [u8; 64] {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut hex = [0u8; 64];
    for (i, byte) in bytes.iter().enumerate() {
        hex[2 * i] = DIGITS[usize::from(byte >> 4)];
        hex[2 * i + 1] = DIGITS[usize::from(byte & 0xf)];
    }
    hex
}

/// HKDF-SHA256 of `ikm` with `salt`, expanded to 32 bytes with `info`.
fn hkdf_expand(salt: &[u8; 32], ikm: &[u8; 32], info: &[&[u8]]) -> [u8; 32] {
    let prk = hkdf::Prk::extract(salt, ikm);
    let mut okm = [0u8; 32];
    prk.expand(info, &mut okm);
    okm
}

/// A 32-byte secret's constructor, hex serde and `FromStr`, and a `Debug`
/// that never formats it.
macro_rules! impl_secret_32 {
    ($name:ident) => {
        impl $name {
            pub fn new(bytes: Secret<[u8; 32]>) -> Self {
                Self(bytes)
            }
        }

        impl ExposeSecret<[u8; 32]> for $name {
            fn expose_secret(&self) -> &[u8; 32] {
                self.0.expose_secret()
            }
        }

        impl FromStr for $name {
            type Err = hex::DecodeError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                <[u8; 32]>::from_hex(s)
                    .map(|bytes| Self::new(Secret::new(bytes)))
            }
        }

        /// As `hexstr_or_bytes` does, but through a buffer that is
        /// zeroized, and not a `String`.
        impl Serialize for $name {
            fn serialize<S: Serializer>(
                &self,
                serializer: S,
            ) -> Result<S::Ok, S::Error> {
                if !serializer.is_human_readable() {
                    return self.expose_secret().serialize(serializer);
                }
                let hex = Zeroizing::new(encode_hex(self.expose_secret()));
                let hex = std::str::from_utf8(hex.as_ref()).expect("Hex");
                serializer.serialize_str(hex)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(
                deserializer: D,
            ) -> Result<Self, D::Error> {
                let bytes =
                    hexstr_or_bytes::deserialize::<_, [u8; 32]>(deserializer)?;
                Ok(Self::new(Secret::new(bytes)))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                // Avoid formatting secrets.
                f.write_str(concat!(stringify!($name), "(..)"))
            }
        }
    };
}

impl_secret_32!(RootSecret);
impl_secret_32!(HostSecret);
impl_secret_32!(ServiceSecret);

impl ExposeSecret<[u8; 64]> for DiskKey {
    fn expose_secret(&self) -> &[u8; 64] {
        self.0.expose_secret()
    }
}

impl fmt::Debug for DiskKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Avoid formatting secrets.
        f.write_str("DiskKey(..)")
    }
}

impl UserPk {
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_ed25519(&self) -> &ed25519::PublicKey {
        ed25519::PublicKey::from_ref(&self.0)
    }
}

impl From<ed25519::PublicKey> for UserPk {
    fn from(pk: ed25519::PublicKey) -> Self {
        Self(pk.to_array())
    }
}

// --- Boilerplate: ByteArray / FromStr / Display / Debug --- //

lexe_byte_array::impl_byte_array!(UserPk, 32);
lexe_byte_array::impl_fromstr_fromhex!(UserPk, 32);
lexe_byte_array::impl_debug_display_as_hex!(UserPk);

#[cfg(test)]
mod test {
    use super::*;

    fn root_secret(byte: u8) -> RootSecret {
        RootSecret::new(Secret::new([byte; 32]))
    }

    fn host_secret(byte: u8) -> HostSecret {
        HostSecret::new(Secret::new([byte; 32]))
    }

    #[test]
    fn derived_keys_are_distinct_per_label_and_id() {
        let h = host_secret(1);
        let a = DataDiskId::from_array([1; 16]);
        let b = DataDiskId::from_array([2; 16]);
        let same_bytes_as_a = InstanceId::from_array([1; 16]);
        let ka = h.derive_data_disk_key(&a);
        let ka = ka.expose_secret();
        assert_eq!(ka, h.derive_data_disk_key(&a).expose_secret());
        assert_ne!(ka, h.derive_data_disk_key(&b).expose_secret());
        let instance_key = h.derive_instance_key(&same_bytes_as_a);
        assert_ne!(ka, instance_key.expose_secret());
        let other = host_secret(2);
        assert_ne!(ka, other.derive_data_disk_key(&a).expose_secret());

        let lexebot = h.derive_service_secret("lexebot");
        let lexebot = lexebot.expose_secret();
        assert_eq!(lexebot, h.derive_service_secret("lexebot").expose_secret());
        assert_ne!(
            lexebot,
            h.derive_service_secret("lexebot2").expose_secret()
        );
        assert_ne!(
            lexebot,
            other.derive_service_secret("lexebot").expose_secret()
        );
    }

    /// Each derives from `R` under its own label: the host secret is not
    /// the user key's seed.
    #[test]
    fn host_secret_is_not_the_user_key() {
        let r = root_secret(1);
        let h = r.derive_host_secret();
        let seed = *r.derive_user_key_pair().secret_key();
        assert_ne!(h.expose_secret(), &seed);
        assert_ne!(h.expose_secret(), r.expose_secret());
        let other = root_secret(2).derive_host_secret();
        assert_ne!(h.expose_secret(), other.expose_secret());
    }

    #[test]
    fn secrets_round_trip_as_hex() {
        let r = root_secret(0xab);
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(json, format!("\"{}\"", "ab".repeat(32)));
        let parsed = serde_json::from_str::<RootSecret>(&json).unwrap();
        assert_eq!(parsed.expose_secret(), r.expose_secret());
        let parsed = RootSecret::from_str(&"ab".repeat(32)).unwrap();
        assert_eq!(parsed.expose_secret(), r.expose_secret());
        RootSecret::from_str(&"ab".repeat(31)).unwrap_err();
        assert_eq!(format!("{r:?}"), "RootSecret(..)");

        let h = host_secret(0xcd);
        let json = serde_json::to_string(&h).unwrap();
        assert_eq!(json, format!("\"{}\"", "cd".repeat(32)));
        let parsed = serde_json::from_str::<HostSecret>(&json).unwrap();
        assert_eq!(parsed.expose_secret(), h.expose_secret());
        assert_eq!(format!("{h:?}"), "HostSecret(..)");
        let s = h.derive_service_secret("lexebot");
        assert_eq!(format!("{s:?}"), "ServiceSecret(..)");
    }

    /// A secret's JSON is what serde_json writes, in a buffer sized for it,
    /// which never grew and so freed no copy of part of it.
    #[test]
    fn secret_json_fills_one_buffer() {
        let value = serde_json::json!({ "host_secret": host_secret(0xcd) });
        let json = secret_json(&value);
        let json = json.expose_secret();
        assert_eq!(*json, serde_json::to_vec(&value).unwrap());
        assert_eq!(json.capacity(), json.len());
    }

    /// Pins the derivations: a change here would lock every existing disk.
    /// The values were recomputed independently with an HMAC-based HKDF in
    /// Python.
    #[test]
    fn derive_snapshots() {
        let h = root_secret(0).derive_host_secret();
        assert_eq!(
            hex::encode(h.expose_secret()),
            "f9c595c84f9d56115586874613ea068d7d79492c0b7a92637927b6428b65de6a",
        );

        let data_disk_key =
            h.derive_data_disk_key(&DataDiskId::from_array([0; 16]));
        assert_eq!(
            hex::encode(data_disk_key.expose_secret()),
            "e0888274956ee393d6f67d1d14203cb6b5b76f6816497cf659d0d60fb4928913\
             0eb9b5a8a5d12981c1db8da10f880bf512e87fa645b54b990f14f72cf4668260",
        );

        let instance_key =
            h.derive_instance_key(&InstanceId::from_array([0; 16]));
        assert_eq!(
            hex::encode(instance_key.expose_secret()),
            "776e00eb1b0bf44292340cf721486011ede2219b7fd636a9228704ec832e7dc8\
             e39b2435b41a5953094adbe68006f8b7df06ef430cad6e8ecf8a23f483077d6b",
        );

        let service_secret = h.derive_service_secret("lexebot");
        assert_eq!(
            hex::encode(service_secret.expose_secret()),
            "32175a1bf888a578ace32b98543a952eae81f56a7fda0f5456d0edf928a1d80f",
        );
    }

    /// Pins the user key: a change here would orphan every account. The
    /// value was recomputed independently with Python's `hmac` and
    /// `cryptography`, and the frontend's `keys.test.ts` pins it too.
    #[test]
    fn user_pk_snapshot() {
        let user_pk = root_secret(0).derive_user_pk();
        assert_eq!(
            user_pk.to_string(),
            "7b3e843cd481ce58fa75aeea6274c7ed7716cf836c24348a7e865488fd506d1e",
        );
        let json = serde_json::to_string(&user_pk).unwrap();
        assert_eq!(json, format!("\"{user_pk}\""));
        assert_eq!(serde_json::from_str::<UserPk>(&json).unwrap(), user_pk);
    }
}
