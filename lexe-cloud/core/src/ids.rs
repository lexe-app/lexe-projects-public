//! Identifiers. All are 16 random bytes, serialized as 32-character hex
//! strings, and are public: they name things in the control plane and in
//! HKDF labels, so none may be derived from a secret.

use lexe_byte_array::ByteArray;
use lexe_serde::hexstr_or_bytes;
use serde::{Deserialize, Serialize};

/// A physical or virtual confidential host: one measured boot of one
/// image. A rebooted host is a new host.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct HostId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// One desktop, as the user sees it. Deleting and recreating
/// it yields a new instance; its state is disposable.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct InstanceId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A container (or, on the dedicated tier, the whole host) that an
/// instance currently runs in.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct ContainerId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A home awake without its desktop: its container service alone, in a
/// host's service-only slot. New at every wake, as a [`ContainerId`] is.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct ServiceOnlyId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A user's data disk. Outlives instances; names the HKDF label its key
/// derives from, so it must never change for the life of the disk.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct DataDiskId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

impl DataDiskId {
    /// The name of the Azure managed disk the control plane makes for it,
    /// by which a host finds the disk before it has a label.
    pub fn azure_disk_name(&self) -> String {
        format!("lexe-cloud-disk-{self}")
    }
}

// --- Boilerplate: ByteArray / FromStr / Display / Debug --- //

lexe_byte_array::impl_byte_array!(HostId, 16);
lexe_byte_array::impl_byte_array!(InstanceId, 16);
lexe_byte_array::impl_byte_array!(ContainerId, 16);
lexe_byte_array::impl_byte_array!(DataDiskId, 16);
lexe_byte_array::impl_byte_array!(ServiceOnlyId, 16);

lexe_byte_array::impl_fromstr_fromhex!(HostId, 16);
lexe_byte_array::impl_fromstr_fromhex!(InstanceId, 16);
lexe_byte_array::impl_fromstr_fromhex!(ContainerId, 16);
lexe_byte_array::impl_fromstr_fromhex!(DataDiskId, 16);
lexe_byte_array::impl_fromstr_fromhex!(ServiceOnlyId, 16);

lexe_byte_array::impl_debug_display_as_hex!(HostId);
lexe_byte_array::impl_debug_display_as_hex!(InstanceId);
lexe_byte_array::impl_debug_display_as_hex!(ContainerId);
lexe_byte_array::impl_debug_display_as_hex!(DataDiskId);
lexe_byte_array::impl_debug_display_as_hex!(ServiceOnlyId);

#[cfg(test)]
mod test {
    use std::str::FromStr;

    use super::*;

    #[test]
    fn ids_round_trip_as_hex() {
        let id = DataDiskId::from_array([0xab; 16]);
        let s = id.to_string();
        assert_eq!(s, "ab".repeat(16));
        assert_eq!(DataDiskId::from_str(&s).unwrap(), id);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{s}\""));
        assert_eq!(serde_json::from_str::<DataDiskId>(&json).unwrap(), id);
    }
}
