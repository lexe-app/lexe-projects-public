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

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_with::{hex::Hex, serde_as};

/// A SHA-256 digest, hex in serialized form.
#[serde_as]
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash)]
#[derive(Serialize, Deserialize)]
pub struct Sha256Digest(#[serde_as(as = "Hex")] pub [u8; 32]);

/// A SHA-384 digest, hex in serialized form. TDX measurement registers are
/// SHA-384.
#[serde_as]
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash)]
#[derive(Serialize, Deserialize)]
pub struct Sha384Digest(#[serde_as(as = "Hex")] pub [u8; 48]);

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

impl Measurements {
    pub fn platform(&self) -> Platform {
        match self {
            Self::AzureCvm(_) => Platform::AzureCvm,
            Self::Tdx(_) => Platform::Tdx,
        }
    }
}

impl fmt::Debug for Sha256Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sha256Digest({})", hex::encode(self.0))
    }
}

impl fmt::Display for Sha256Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex::encode(self.0))
    }
}

impl fmt::Debug for Sha384Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sha384Digest({})", hex::encode(self.0))
    }
}

impl fmt::Display for Sha384Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex::encode(self.0))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn measurements_serialize_tagged_by_platform() {
        let m = Measurements::AzureCvm(AzureCvmMeasurements {
            pcr4: Sha256Digest([4; 32]),
            pcr9: Sha256Digest([9; 32]),
            pcr11: Sha256Digest([11; 32]),
        });
        let json = serde_json::to_value(m).unwrap();
        assert_eq!(json["platform"], "azure-cvm");
        assert_eq!(json["pcr4"], "04".repeat(32));
        assert_eq!(serde_json::from_value::<Measurements>(json).unwrap(), m);
    }
}
