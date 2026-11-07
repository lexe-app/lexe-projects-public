//! What each platform measures about a host, and the digest types involved.
//!
//! The same image boots on more than one platform, and each platform
//! records its identity differently:
//!
//! - **Azure CVM**: the TD quote measures only Microsoft's paravisor, so the OS
//!   identity lives in the vTPM. PCR 4 is the UKI's Authenticode hash (kernel,
//!   initrd, cmdline and the stub in one PE), PCR 9 the initrd and cmdline as
//!   the stub loads them, PCR 11 the UKI sections as the stub measures them. A
//!   quote over these three, signed by the vTPM's attestation key, is the
//!   host's identity.
//! - **TDX direct boot** (bare metal, GCP): the TD report carries the firmware
//!   in MRTD and the boot chain in RTMR 0-3, with the UKI in RTMR 1 and 2.
//!
//! A release manifest predicts these values from the image alone; a host
//! is trusted when its live values equal a prediction the policy accepts.

use lexe_byte_array::ByteArray;
use lexe_serde::hexstr_or_bytes;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// A SHA-256 digest. Serialized as a 64-character hex string.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct Sha256Digest(#[serde(with = "hexstr_or_bytes")] [u8; 32]);

/// A SHA-384 digest, as TDX measurement registers are. Serialized as a
/// 96-character hex string.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct Sha384Digest([u8; 48]);

/// The platforms a lexe.cloud image can boot on.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Platform {
    /// An Azure confidential VM (DCesv6 and similar): TDX under Microsoft's
    /// paravisor, OS identity in the vTPM.
    AzureCvm,
    /// A TD booted directly into our firmware: bare metal or GCP.
    Tdx,
}

/// The vTPM PCRs that identify the OS on an Azure CVM. All SHA-256 bank.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct AzureCvmMeasurements {
    pub pcr4: Sha256Digest,
    pub pcr9: Sha256Digest,
    pub pcr11: Sha256Digest,
}

/// The TD report fields that identify a directly booted TD.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct TdxMeasurements {
    pub mrtd: Sha384Digest,
    pub rtmr0: Sha384Digest,
    pub rtmr1: Sha384Digest,
    pub rtmr2: Sha384Digest,
    pub rtmr3: Sha384Digest,
}

/// A host's identity on whichever platform it runs on.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(tag = "platform", rename_all = "kebab-case")]
pub enum Measurements {
    AzureCvm(AzureCvmMeasurements),
    Tdx(TdxMeasurements),
}

impl AzureCvmMeasurements {
    /// The PCRs, ascending.
    pub const PCRS: [u8; 3] = [4, 9, 11];
}

impl Measurements {
    pub fn platform(&self) -> Platform {
        match self {
            Self::AzureCvm(_) => Platform::AzureCvm,
            Self::Tdx(_) => Platform::Tdx,
        }
    }
}

impl Sha256Digest {
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl Sha384Digest {
    pub const fn new(bytes: [u8; 48]) -> Self {
        Self(bytes)
    }
}

// serde implements its traits only for arrays of up to 32 elements, so
// `#[serde(with = "hexstr_or_bytes")]` can't take a `[u8; 48]` field.
impl Serialize for Sha384Digest {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        hexstr_or_bytes::serialize(self.as_slice(), serializer)
    }
}

impl<'de> Deserialize<'de> for Sha384Digest {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let bytes = hexstr_or_bytes::deserialize::<_, Vec<u8>>(deserializer)?;
        Self::try_from_vec(bytes).map_err(de::Error::custom)
    }
}

// --- Boilerplate: ByteArray / FromStr / Display / Debug --- //

lexe_byte_array::impl_byte_array!(Sha256Digest, 32);
lexe_byte_array::impl_byte_array!(Sha384Digest, 48);

lexe_byte_array::impl_fromstr_fromhex!(Sha256Digest, 32);
lexe_byte_array::impl_fromstr_fromhex!(Sha384Digest, 48);

lexe_byte_array::impl_debug_display_as_hex!(Sha256Digest);
lexe_byte_array::impl_debug_display_as_hex!(Sha384Digest);

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn measurements_serialize_tagged_by_platform() {
        let m = Measurements::AzureCvm(AzureCvmMeasurements {
            pcr4: Sha256Digest::new([4; 32]),
            pcr9: Sha256Digest::new([9; 32]),
            pcr11: Sha256Digest::new([11; 32]),
        });
        let json = serde_json::to_value(m).unwrap();
        assert_eq!(json["platform"], "azure-cvm");
        assert_eq!(json["pcr4"], "04".repeat(32));
        assert_eq!(serde_json::from_value::<Measurements>(json).unwrap(), m);
    }
}
