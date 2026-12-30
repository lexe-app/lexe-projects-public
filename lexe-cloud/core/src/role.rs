//! A host's role: a KMS host, which holds cached keys, or a container host,
//! which runs containers. A host is never both, so that an escape from a
//! container never reaches a cached key.
//!
//! An Azure host records its role in a vTPM register, [`ROLE_PCR`], which
//! its attestation's quote covers: hostd extends it once, with its role's
//! [`Role::digest`], before it acts as that role, and nothing rolls it back
//! until the VM reboots, which also ends whatever ran on the host. So a
//! verifier reads from the quote what the host has been since it booted,
//! not only what booted ([`RecordedRole`]). A directly booted TD records
//! nothing: RTMR 3 would be its register, which is not built.

use std::fmt;

use lexe_byte_array::ByteArray;
use lexe_sha256::sha256;
use serde::{Deserialize, Serialize};

use crate::measure::Sha256Digest;

/// The vTPM PCR, SHA-256 bank, that an Azure host records its role in.
/// Nothing else in the image extends it: there is no GRUB or shim, systemd
/// measures into PCRs 9, 11, 12, 13 and 15, and IMA into 10. Never PCR 16
/// or 23, which the OS can reset.
pub const ROLE_PCR: u8 = 8;

/// What a KMS host's role register is extended with, hashed.
const KMS_EVENT: &str = "lexe.cloud/host-role/v1/kms";
/// What a container host's role register is extended with, hashed.
/// Measured, so it keeps `tenant`, the old word for a container host.
const CONTAINER_HOST_EVENT: &str = "lexe.cloud/host-role/v1/tenant";

/// What a host is for.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Role {
    /// A KMS host: it holds cached keys, or was asked to, so it takes no
    /// container.
    #[serde(rename = "kms")]
    KmsHost,
    /// It has issued a provision key or provisioned a container, so its KMS
    /// takes and gives nothing.
    #[serde(rename = "tenant")]
    ContainerHost,
}

/// What a host's role register reads.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordedRole {
    /// Zeros: no role yet.
    Unset,
    /// A role's value: zeros extended once with its digest.
    Role(Role),
    /// Anything else, which says neither role: no verifier trusts it as a
    /// KMS host, and hostd takes neither role.
    Other,
}

impl Role {
    /// The digest a host of this role extends its role register with: the
    /// SHA-256 of its event.
    pub fn digest(self) -> Sha256Digest {
        let event = match self {
            Self::KmsHost => KMS_EVENT,
            Self::ContainerHost => CONTAINER_HOST_EVENT,
        };
        Sha256Digest::new(sha256::digest(event.as_bytes()).to_array())
    }

    /// What the role register reads once extended from zeros with
    /// [`Self::digest`]: the SHA-256 of 32 zero bytes, then the digest.
    pub fn register_value(self) -> Sha256Digest {
        extended(self.digest())
    }
}

/// A SHA-256 PCR extended once from zero.
pub(crate) fn extended(digest: Sha256Digest) -> Sha256Digest {
    let inputs = [[0u8; 32].as_slice(), digest.as_slice()];
    Sha256Digest::new(sha256::digest_many(&inputs).to_array())
}

impl RecordedRole {
    /// What a role register that reads `value` records.
    pub fn read(value: &Sha256Digest) -> Self {
        if *value == Sha256Digest::new([0; 32]) {
            return Self::Unset;
        }
        [Role::KmsHost, Role::ContainerHost]
            .into_iter()
            .find(|role| role.register_value() == *value)
            .map_or(Self::Other, Self::Role)
    }
}

impl fmt::Display for RecordedRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unset => "no role",
            Self::Role(Role::KmsHost) => "a KMS host",
            Self::Role(Role::ContainerHost) => "a host that runs desktops",
            Self::Other => "neither role",
        })
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// Pins what goes into the TPM, which a verifier recomputes: a changed
    /// event fails here. Recomputed independently with Python's `hashlib`.
    #[test]
    fn role_digests_snapshot() {
        let hex = |digest: Sha256Digest| digest.to_string();
        let kms = Role::KmsHost;
        let container = Role::ContainerHost;
        assert_eq!(
            hex(kms.digest()),
            "e2e44d58565f86b0ae39ee456a08e5f268db566db7a8a84ba3bdbf3021f64bf6",
        );
        assert_eq!(
            hex(container.digest()),
            "4dab6b95bcb50e3ab5f99aa00069265d33dedf204b337b1fe4c7807843af4029",
        );
        assert_eq!(
            hex(kms.register_value()),
            "fc0600dffa843ede14286d711104eaad45acef9aa76bb0983f98db3a06c0993f",
        );
        assert_eq!(
            hex(container.register_value()),
            "58af3249b6c0d07e2a7782105d1f1b3f90a230230d252f47025db3dceef5e359",
        );
    }

    #[test]
    fn reads_what_the_register_records() {
        let read = |value| RecordedRole::read(&value);
        assert_eq!(read(Sha256Digest::new([0; 32])), RecordedRole::Unset);
        for role in [Role::KmsHost, Role::ContainerHost] {
            let value = role.register_value();
            assert_eq!(read(value), RecordedRole::Role(role));
            // The digest itself, and zeros extended with it twice.
            let digest = role.digest();
            let twice = [value.as_slice(), digest.as_slice()];
            let twice = sha256::digest_many(&twice).to_array();
            assert_eq!(read(role.digest()), RecordedRole::Other);
            assert_eq!(read(Sha256Digest::new(twice)), RecordedRole::Other);
        }
        assert_eq!(read(Sha256Digest::new([1; 32])), RecordedRole::Other);
    }

    #[test]
    fn serializes_in_the_new_words() {
        let json = |role| serde_json::to_value(role).unwrap();
        assert_eq!(json(RecordedRole::Unset), "unset");
        assert_eq!(json(RecordedRole::Other), "other");
        let kms = RecordedRole::Role(Role::KmsHost);
        assert_eq!(json(kms), serde_json::json!({ "role": "kms" }));
        let container = RecordedRole::Role(Role::ContainerHost);
        assert_eq!(json(container), serde_json::json!({ "role": "tenant" }));
    }
}
