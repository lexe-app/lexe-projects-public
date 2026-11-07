//! Identifiers. All are 16 random bytes, shown as hex, and are public: they
//! name things in the control plane and in HKDF labels, so none may be
//! derived from a secret.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use serde_with::{hex::Hex, serde_as};

macro_rules! id_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[serde_as]
        #[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
        #[derive(Serialize, Deserialize)]
        pub struct $name(#[serde_as(as = "Hex")] [u8; 16]);

        impl $name {
            pub const fn from_bytes(bytes: [u8; 16]) -> Self {
                Self(bytes)
            }

            pub const fn as_bytes(&self) -> &[u8; 16] {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&hex::encode(self.0))
            }
        }

        impl FromStr for $name {
            type Err = hex::FromHexError;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                let mut bytes = [0u8; 16];
                hex::decode_to_slice(s, &mut bytes)?;
                Ok(Self(bytes))
            }
        }
    };
}

id_type! {
    /// A physical or virtual confidential host: one measured boot of one
    /// image. A rebooted host is a new host.
    HostId
}

id_type! {
    /// One tenant's computer as the user sees it. Deleting and recreating
    /// it yields a new instance; its state is disposable.
    InstanceId
}

id_type! {
    /// A tenant: the container (or, on the dedicated tier, the whole host)
    /// an instance currently runs in.
    TenantId
}

id_type! {
    /// A user's data disk. Outlives instances; names the HKDF label its key
    /// derives from, so it must never change for the life of the disk.
    DataDiskId
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn ids_round_trip_as_hex() {
        let id = DataDiskId::from_bytes([0xab; 16]);
        let s = id.to_string();
        assert_eq!(s, "ab".repeat(16));
        assert_eq!(DataDiskId::from_str(&s).unwrap(), id);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{s}\""));
        assert_eq!(serde_json::from_str::<DataDiskId>(&json).unwrap(), id);
    }
}
