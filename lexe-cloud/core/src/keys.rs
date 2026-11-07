//! The root secret `R` and the keys derived from it.
//!
//! `R` is the user's: their client generates it, keeps it, and provisions
//! it to a host over attested TLS at every wake. Nothing on a host or in
//! the control plane stores it. Every disk key is HKDF-SHA256 of `R` with
//! `label || id` as info, so a disk opens on any trusted host and the salt
//! and labels must never change for the life of a disk.
//!
//! The user key pair derives the same way, under its own label, and its
//! public key is the account: [`UserPk`]. Browsers reimplement the
//! derivation, so it must never change either.

use std::{fmt, str::FromStr};

use lexe_byte_array::ByteArray;
use lexe_crypto::{
    ed25519, hkdf,
    rng::{Crng, RngExt},
};
use lexe_hex::hex::{self, FromHex};
use lexe_serde::hexstr_or_bytes;
use lexe_std::array;
use secrecy::{ExposeSecret, Secret};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ids::{DataDiskId, InstanceId};

/// The user's root secret: 32 random bytes. Serialized as a 64-character
/// hex string.
pub struct RootSecret(Secret<[u8; 32]>);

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

    pub fn new(bytes: Secret<[u8; 32]>) -> Self {
        Self(bytes)
    }

    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self(Secret::new(rng.gen_bytes()))
    }

    /// The key for a user's portable data disk.
    pub fn derive_data_disk_key(&self, id: &DataDiskId) -> DiskKey {
        self.derive_disk_key(b"data disk", id.as_array())
    }

    /// The key for an instance's disposable state.
    pub fn derive_instance_key(&self, id: &InstanceId) -> DiskKey {
        self.derive_disk_key(b"instance", id.as_array())
    }

    /// The key pair behind the user's [`UserPk`], which signs their
    /// requests to the control plane.
    pub fn derive_user_key_pair(&self) -> ed25519::KeyPair {
        let prk = hkdf::Prk::extract(&Self::HKDF_SALT, self.0.expose_secret());
        let mut seed = [0u8; 32];
        prk.expand(&[b"user key pair"], &mut seed);
        let seed = Secret::new(seed);
        ed25519::KeyPair::from_seed(seed.expose_secret())
    }

    /// Convenience function to derive the [`UserPk`].
    pub fn derive_user_pk(&self) -> UserPk {
        UserPk::from(*self.derive_user_key_pair().public_key())
    }

    fn derive_disk_key(&self, label: &[u8], id: &[u8; 16]) -> DiskKey {
        let prk = hkdf::Prk::extract(&Self::HKDF_SALT, self.0.expose_secret());
        let mut key = [0u8; 64];
        prk.expand(&[label, id], &mut key);
        DiskKey(Secret::new(key))
    }
}

impl ExposeSecret<[u8; 32]> for RootSecret {
    fn expose_secret(&self) -> &[u8; 32] {
        self.0.expose_secret()
    }
}

impl FromStr for RootSecret {
    type Err = hex::DecodeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        <[u8; 32]>::from_hex(s).map(|bytes| Self::new(Secret::new(bytes)))
    }
}

impl Serialize for RootSecret {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        hexstr_or_bytes::serialize(self.expose_secret(), serializer)
    }
}

impl<'de> Deserialize<'de> for RootSecret {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let bytes = hexstr_or_bytes::deserialize::<_, [u8; 32]>(deserializer)?;
        Ok(Self::new(Secret::new(bytes)))
    }
}

impl ExposeSecret<[u8; 64]> for DiskKey {
    fn expose_secret(&self) -> &[u8; 64] {
        self.0.expose_secret()
    }
}

impl fmt::Debug for RootSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Avoid formatting secrets.
        f.write_str("RootSecret(..)")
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

    #[test]
    fn derived_keys_are_distinct_per_label_and_id() {
        let r = root_secret(1);
        let a = DataDiskId::from_array([1; 16]);
        let b = DataDiskId::from_array([2; 16]);
        let same_bytes_as_a = InstanceId::from_array([1; 16]);
        let ka = r.derive_data_disk_key(&a);
        let ka = ka.expose_secret();
        assert_eq!(ka, r.derive_data_disk_key(&a).expose_secret());
        assert_ne!(ka, r.derive_data_disk_key(&b).expose_secret());
        let instance_key = r.derive_instance_key(&same_bytes_as_a);
        assert_ne!(ka, instance_key.expose_secret());
        let other = root_secret(2);
        assert_ne!(ka, other.derive_data_disk_key(&a).expose_secret());
    }

    #[test]
    fn root_secret_round_trips_as_hex() {
        let r = root_secret(0xab);
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(json, format!("\"{}\"", "ab".repeat(32)));
        let parsed = serde_json::from_str::<RootSecret>(&json).unwrap();
        assert_eq!(parsed.expose_secret(), r.expose_secret());
        let parsed = RootSecret::from_str(&"ab".repeat(32)).unwrap();
        assert_eq!(parsed.expose_secret(), r.expose_secret());
        RootSecret::from_str(&"ab".repeat(31)).unwrap_err();
        assert_eq!(format!("{r:?}"), "RootSecret(..)");
    }

    /// Pins the derivations: a change here would lock every existing disk.
    /// The values were recomputed independently with an HMAC-based HKDF in
    /// Python.
    #[test]
    fn derive_snapshots() {
        let r = root_secret(0);

        let data_disk_key =
            r.derive_data_disk_key(&DataDiskId::from_array([0; 16]));
        assert_eq!(
            hex::encode(data_disk_key.expose_secret()),
            "ea8c48b9645e0e45e28c635ad675ff19802ac4ff3cefe254df6aecd76be683b1\
             2d708ba32aa05ad7eeeaceb41890a02bca780887b34c828fda4af58fe23a6516",
        );

        let instance_key =
            r.derive_instance_key(&InstanceId::from_array([0; 16]));
        assert_eq!(
            hex::encode(instance_key.expose_secret()),
            "e0948ae80e612176bd99e96e31cd4a3c729fbb57b753bd72239fd7a4fec748b9\
             04c35653059c539a0b63a0aeed4c8a2ddb1070e682e0630dc6e36753a24a55fa",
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
