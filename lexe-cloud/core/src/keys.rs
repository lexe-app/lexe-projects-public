//! The root secret `R` and the keys derived from it.
//!
//! `R` is the user's: their client generates it, keeps it, and provisions
//! it to a host over attested TLS at every wake. Nothing on a host or in
//! the control plane stores it. Every disk key is `HKDF-SHA256(R, label ||
//! id)`, so a disk opens on any trusted host and the labels must never
//! change for the life of a disk.

use ring::hkdf;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::ids::{DataDiskId, InstanceId};

const DATA_DISK_LABEL: &[u8] = b"lexe.cloud data disk";
const INSTANCE_LABEL: &[u8] = b"lexe.cloud instance";

/// The user's root secret: 32 random bytes.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct RootSecret([u8; 32]);

/// A LUKS2 volume key: 64 bytes, used as the key file for a single disk.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct DiskKey([u8; 64]);

impl RootSecret {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The key for a user's portable data disk.
    pub fn derive_data_disk_key(&self, id: &DataDiskId) -> DiskKey {
        self.derive(DATA_DISK_LABEL, id.as_bytes())
    }

    /// The key for an instance's disposable state.
    pub fn derive_instance_key(&self, id: &InstanceId) -> DiskKey {
        self.derive(INSTANCE_LABEL, id.as_bytes())
    }

    fn derive(&self, label: &[u8], id: &[u8; 16]) -> DiskKey {
        let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, &[]);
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
    use super::*;

    #[test]
    fn derived_keys_are_distinct_per_label_and_id() {
        let r = RootSecret::from_bytes([1; 32]);
        let a = DataDiskId::from_bytes([1; 16]);
        let b = DataDiskId::from_bytes([2; 16]);
        let same_bytes_as_a = InstanceId::from_bytes([1; 16]);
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
        let id = DataDiskId::from_bytes([0; 16]);
        let key = r.derive_data_disk_key(&id);
        let hex = hex::encode(key.expose());
        // Recomputed independently with an HMAC-based HKDF in Python.
        assert_eq!(
            hex,
            "54b5618a121a867b2e3e42ddccade6f8ca0fbf9fd2f6c8af23ae9f4a21942846\
             30767e635f1c4c99f08e0b2a52bac64fbfd854440ad58bd22e2185451457521f"
        );
    }
}
