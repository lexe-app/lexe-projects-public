//! The root secret `R` and the keys derived from it.
//!
//! `R` is the user's: their client generates it, keeps it, and provisions
//! it to a host over attested TLS at every wake. Nothing on a host or in
//! the control plane stores it. Every disk key is HKDF-SHA256 of `R` with
//! `label || id` as info, so a disk opens on any trusted host and the salt
//! and labels must never change for the life of a disk.

use lexe_byte_array::ByteArray;
use lexe_std::array;
use ring::hkdf;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::ids::{DataDiskId, InstanceId};

/// The user's root secret: 32 random bytes.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct RootSecret([u8; 32]);

/// A LUKS2 volume key: 64 bytes, used as the key file for a single disk.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct DiskKey([u8; 64]);

impl RootSecret {
    /// We salt the HKDF for domain separation purposes.
    const HKDF_SALT: [u8; 32] = array::pad(*b"LEXE-REALM::RootSecret");

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The key for a user's portable data disk.
    pub fn derive_data_disk_key(&self, id: &DataDiskId) -> DiskKey {
        self.derive(b"data disk", id.as_array())
    }

    /// The key for an instance's disposable state.
    pub fn derive_instance_key(&self, id: &InstanceId) -> DiskKey {
        self.derive(b"instance", id.as_array())
    }

    fn derive(&self, label: &[u8], id: &[u8; 16]) -> DiskKey {
        let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, &Self::HKDF_SALT);
        let prk = salt.extract(&self.0);
        let info = [label, id.as_slice()];
        let okm = prk
            .expand(&info, DiskKeyLen)
            .expect("64 bytes is within HKDF-SHA256's limit");
        let mut key = [0u8; 64];
        okm.fill(&mut key).expect("length matches");
        DiskKey(key)
    }
}

impl DiskKey {
    pub fn expose(&self) -> &[u8; 64] {
        &self.0
    }
}

struct DiskKeyLen;

impl hkdf::KeyType for DiskKeyLen {
    fn len(&self) -> usize {
        64
    }
}

#[cfg(test)]
mod test {
    use lexe_hex::hex;

    use super::*;

    #[test]
    fn derived_keys_are_distinct_per_label_and_id() {
        let r = RootSecret::from_bytes([1; 32]);
        let a = DataDiskId::from_array([1; 16]);
        let b = DataDiskId::from_array([2; 16]);
        let same_bytes_as_a = InstanceId::from_array([1; 16]);
        let ka = r.derive_data_disk_key(&a);
        assert_eq!(ka.expose(), r.derive_data_disk_key(&a).expose());
        assert_ne!(ka.expose(), r.derive_data_disk_key(&b).expose());
        assert_ne!(
            ka.expose(),
            r.derive_instance_key(&same_bytes_as_a).expose()
        );
        let other = RootSecret::from_bytes([2; 32]);
        assert_ne!(ka.expose(), other.derive_data_disk_key(&a).expose());
    }

    /// Pins the derivation: a change here would lock every existing disk.
    #[test]
    fn data_disk_key_vector() {
        let r = RootSecret::from_bytes([0; 32]);
        let id = DataDiskId::from_array([0; 16]);
        let key = r.derive_data_disk_key(&id);
        let hex = hex::encode(key.expose());
        // Recomputed independently with an HMAC-based HKDF in Python.
        assert_eq!(
            hex,
            "ea8c48b9645e0e45e28c635ad675ff19802ac4ff3cefe254df6aecd76be683b1\
             2d708ba32aa05ad7eeeaceb41890a02bca780887b34c828fda4af58fe23a6516"
        );
    }
}
