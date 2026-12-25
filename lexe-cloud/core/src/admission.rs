//! Container admission for one measured Azure boot. The UKI boots without
//! shim (PCR 14) or initrd system extensions (PCR 13). Each register starts
//! at zero and is extended at most once, alongside the unchanged PCR 8.
//! A nonzero assignment cannot be cleared by sleeping or restarting hostd.

use lexe_byte_array::ByteArray;
use lexe_sha256::sha256;
use serde::{Deserialize, Serialize};

use crate::{
    attest::Evidence,
    ids::{ContainerId, DataDiskId, InstanceId},
    keys::UserPk,
    measure::Sha256Digest,
    role::{self, ROLE_PCR, Role},
};

pub const MODE_PCR: u8 = 14;
pub const WAKE_PCR: u8 = 13;

/// `POST /admission` with the host's control token. Set the mode before
/// readiness, then reserve a desktop before exposing it for provisioning.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Admission {
    Mode(Mode),
    Reserve(DesktopWake),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Desktop,
    ServiceOnly,
}

/// The committed placement and its account. Provision nonces and wrapping
/// keys can change without changing the wake.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesktopWake {
    pub owner: UserPk,
    pub container_id: ContainerId,
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
}

impl Mode {
    pub fn digest(self) -> Sha256Digest {
        let event = match self {
            Self::Desktop => "lexe.cloud/admission/v1/desktop",
            Self::ServiceOnly => "lexe.cloud/admission/v1/service-only",
        };
        Sha256Digest::new(sha256::digest(event.as_bytes()).to_array())
    }

    pub fn register_value(self) -> Sha256Digest {
        role::extended(self.digest())
    }

    /// Before assigning the mode, require a clean boot or a retry of
    /// the same assignment. A legacy or partial selection fails closed.
    pub fn can_assign(self, evidence: &Evidence) -> bool {
        let Evidence::AzureCvm(azure) = evidence else {
            return false;
        };
        let zero = Sha256Digest::new([0; 32]);
        [ROLE_PCR, MODE_PCR, WAKE_PCR]
            .iter()
            .all(|n| azure.tpm_quote.pcrs.get(n) == Some(&zero))
            || self.vacant(evidence)
    }

    /// Both registers must be present even before the first reservation.
    pub fn vacant(self, evidence: &Evidence) -> bool {
        let Evidence::AzureCvm(azure) = evidence else {
            return false;
        };
        self.matches(evidence)
            && azure.tpm_quote.pcrs.get(&WAKE_PCR)
                == Some(&Sha256Digest::new([0; 32]))
    }

    /// Check only after verifying the quote and the release. A desktop
    /// may already be reserved. Check that separately with
    /// [`DesktopWake::matches`] before trusting a particular wake.
    pub fn matches(self, evidence: &Evidence) -> bool {
        let Evidence::AzureCvm(azure) = evidence else {
            return false;
        };
        let pcrs = &azure.tpm_quote.pcrs;
        let Some(wake) = pcrs.get(&WAKE_PCR) else {
            return false;
        };
        pcrs.get(&ROLE_PCR) == Some(&Role::ContainerHost.register_value())
            && pcrs.get(&MODE_PCR) == Some(&self.register_value())
            && (self == Self::Desktop || *wake == Sha256Digest::new([0; 32]))
    }
}

impl DesktopWake {
    /// Fixed-width fields in wire order, independent of JSON encoding.
    pub fn digest(self) -> Sha256Digest {
        let inputs: [&[u8]; 5] = [
            b"lexe.cloud/admission/v1/wake",
            self.owner.as_slice(),
            self.container_id.as_slice(),
            self.instance_id.as_slice(),
            self.data_disk_id.as_slice(),
        ];
        Sha256Digest::new(sha256::digest_many(&inputs).to_array())
    }

    pub fn register_value(self) -> Sha256Digest {
        role::extended(self.digest())
    }

    /// As [`Mode::matches`], also requiring the expected owner's exact wake.
    pub fn matches(self, evidence: &Evidence) -> bool {
        let Evidence::AzureCvm(azure) = evidence else {
            return false;
        };
        Mode::Desktop.matches(evidence)
            && azure.tpm_quote.pcrs.get(&WAKE_PCR)
                == Some(&self.register_value())
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::attest::{AzureCvmEvidence, TdxEvidence, TpmQuote};

    fn evidence(role: Role, mode: Mode, wake: Sha256Digest) -> Evidence {
        Evidence::AzureCvm(AzureCvmEvidence {
            td_quote: Vec::new(),
            hcl_report: Vec::new(),
            ak_cert_chain: Vec::new(),
            tpm_quote: TpmQuote {
                attest: Vec::new(),
                signature: Vec::new(),
                pcrs: [
                    (ROLE_PCR, role.register_value()),
                    (MODE_PCR, mode.register_value()),
                    (WAKE_PCR, wake),
                ]
                .into(),
            },
        })
    }

    #[test]
    fn a_desktop_needs_the_entire_wake_and_the_right_mode() {
        let wake = example();
        let value = wake.register_value();
        let zero = Sha256Digest::new([0; 32]);
        let container = Role::ContainerHost;
        let desktop = evidence(container, Mode::Desktop, value);
        assert!(wake.matches(&desktop));
        assert!(!Mode::Desktop.vacant(&desktop));
        for other in [
            DesktopWake {
                owner: UserPk::new([0; 32]),
                ..wake
            },
            DesktopWake {
                instance_id: InstanceId::from_array([0; 16]),
                ..wake
            },
            DesktopWake {
                container_id: ContainerId::from_array([0; 16]),
                ..wake
            },
            DesktopWake {
                data_disk_id: DataDiskId::from_array([0; 16]),
                ..wake
            },
        ] {
            assert!(!other.matches(&desktop));
        }
        assert!(Mode::ServiceOnly.matches(&evidence(
            container,
            Mode::ServiceOnly,
            zero
        )));
        assert!(!Mode::ServiceOnly.matches(&evidence(
            container,
            Mode::ServiceOnly,
            value
        )));
        for other in [
            evidence(container, Mode::ServiceOnly, value),
            evidence(container, Mode::Desktop, zero),
            evidence(Role::KmsHost, Mode::Desktop, value),
            Evidence::Tdx(TdxEvidence {
                td_quote: Vec::new(),
            }),
        ] {
            assert!(!wake.matches(&other));
        }
    }

    fn example() -> DesktopWake {
        DesktopWake {
            owner: UserPk::new([4; 32]),
            container_id: ContainerId::from_array([1; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
        }
    }

    #[test]
    fn register_snapshots() {
        let wake = example();
        assert_eq!(
            Mode::Desktop.register_value().to_string(),
            "d82421cb083a745fe7bb6bea5cabc5279fcbaddb9f6cab7e9cd31df8639d998f"
        );
        assert_eq!(
            Mode::ServiceOnly.register_value().to_string(),
            "57f2b2846fd712909e9517bd2928cf050a3c7f8a41eaf19c9d2efe29db2d7f70"
        );
        assert_eq!(
            wake.register_value().to_string(),
            "0c9da8b838060a5bf74c281098fdbd5cb72421c65a167ca3a3aafd789913a527"
        );
    }
}
