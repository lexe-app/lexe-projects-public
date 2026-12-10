//! The KMS log: a second log in the release log's format ([`log`]), which
//! the control plane writes and signs with a key of its own. It records each
//! host the fleet verified as a KMS host, by the hash of the report it
//! verified, and each handoff from one KMS host to the next, as the old host
//! signed it. Every record proves itself: a report is signed by the host's
//! hardware, a link by the old host. So the log's key can add junk or stop
//! writing, but can't make up a KMS host or a handoff.
//!
//! A report is a file beside the log, named by its SHA-256 ([`report_hash`]):
//! with Intel's collateral it is tens of kilobytes, and an entry can be at
//! most 65,535.
//!
//! [`log`]: crate::log

use dcap_qvl::QuoteCollateralV3;
use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;
use lexe_serde::base64_or_bytes;
use lexe_sha256::sha256;
use serde::{Deserialize, Serialize};

use crate::{
    attest::AttestationDoc,
    kms::{HandoffLink, KmsHostId},
    log::Entry,
    measure::Sha256Digest,
};

/// What the KMS log records. The log's key signs it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct KmsLogEntry {
    /// When the control plane recorded it, in seconds since the Unix epoch.
    pub recorded_at: u64,
    pub event: KmsLogEvent,
}

/// A KMS host, or a handoff from one to the next.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KmsLogEvent {
    /// A host the fleet verified as a KMS host, by the report whose file
    /// hashes to `report`. `release` is the report's, for readers: an audit
    /// takes it from the report.
    KmsHost {
        host: KmsHostId,
        release: semver::Version,
        report: Sha256Digest,
    },
    /// An old KMS host's link to the new one, exactly as it signed it.
    Handoff(HandoffLink),
}

impl Entry for KmsLogEntry {
    const KEY_NAME: &str = "lexe.cloud/kms-log";
}

/// A host's report, as the fleet verified it: what an audit needs to verify
/// it again, long after. Stored as compact JSON beside the log.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HostReport {
    /// The host's document, for a nonce of the control plane's.
    pub doc: AttestationDoc,
    /// The DER certificate the host presented, base64: the document binds
    /// its hash, and its key is the host's certificate key.
    #[serde(with = "base64_or_bytes")]
    pub tls_cert: Vec<u8>,
    /// Intel's collateral for the document's TD quote, as the fleet fetched
    /// it; `None` for fake evidence.
    pub collateral: Option<QuoteCollateralV3>,
}

/// What an audit trusts the KMS log by: its name and its key. The control
/// plane writes it beside its key, and the repo keeps a copy for audits.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct KmsLogPolicy {
    /// Signs the log's checkpoints and entries.
    pub log_key: ed25519::PublicKey,
    /// The log's origin, which names its key on checkpoints, e.g.
    /// `app.lexe.cloud/kms-log`.
    pub log_name: String,
}

impl HostReport {
    /// The most bytes a report's file may hold: the KMS log stores none
    /// larger, and an audit reads none larger. A real one is tens of
    /// kilobytes.
    pub const MAX_FILE_LEN: usize = 1 << 20;

    /// The report's file: its compact JSON.
    pub fn to_file(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("Reports serialize")
    }

    /// The SHA-256 of [`Self::tls_cert`], which the document binds.
    pub fn tls_cert_hash(&self) -> Sha256Digest {
        Sha256Digest::new(sha256::digest(&self.tls_cert).to_array())
    }
}

/// A report file's name, and its entry's `report`: the SHA-256 of its bytes.
pub fn report_hash(file: &[u8]) -> Sha256Digest {
    Sha256Digest::new(sha256::digest(file).to_array())
}

#[cfg(test)]
mod test {
    use std::collections::BTreeMap;

    use super::*;
    use crate::{
        attest::{AzureCvmEvidence, Evidence, Nonce, TpmQuote},
        kms::CertKey,
        log::LogEntry,
        session::HostSig,
    };

    fn host(n: u8) -> KmsHostId {
        KmsHostId {
            cert_key: CertKey::from_array([n; 65]),
            vm: Sha256Digest::new([n + 1; 32]),
        }
    }

    /// Pins the entry format, which the log's key signs and audits read.
    #[test]
    fn entry_json_snapshot() {
        let kms_host = KmsLogEntry {
            recorded_at: 1794027600,
            event: KmsLogEvent::KmsHost {
                host: host(1),
                release: semver::Version::new(0, 0, 53),
                report: Sha256Digest::new([3; 32]),
            },
        };
        let json = serde_json::json!({
            "recorded_at": 1794027600,
            "event": {
                "kms_host": {
                    "host": {
                        "cert_key": "01".repeat(65),
                        "vm": "02".repeat(32),
                    },
                    "release": "0.0.53",
                    "report": "03".repeat(32),
                },
            },
        });
        assert_eq!(serde_json::to_value(&kms_host).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<KmsLogEntry>(json).unwrap(),
            kms_host
        );

        let handoff = KmsLogEntry {
            recorded_at: 1794027601,
            event: KmsLogEvent::Handoff(HandoffLink {
                from: CertKey::from_array([4; 65]),
                to: host(5),
                at: 1794027500,
                sig: HostSig::new([7; 64]),
            }),
        };
        let json = serde_json::json!({
            "recorded_at": 1794027601,
            "event": {
                "handoff": {
                    "from": "04".repeat(65),
                    "to": {
                        "cert_key": "05".repeat(65),
                        "vm": "06".repeat(32),
                    },
                    "at": 1794027500,
                    "sig": "07".repeat(64),
                },
            },
        });
        assert_eq!(serde_json::to_value(&handoff).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<KmsLogEntry>(json).unwrap(),
            handoff
        );
    }

    /// Neither log's entries parse as the other's, so a reader of one can
    /// never take an entry of the other for its own.
    #[test]
    fn the_logs_entries_never_parse_as_each_others() {
        let kms_host = serde_json::json!({
            "recorded_at": 1794027600,
            "event": {
                "kms_host": {
                    "host": {
                        "cert_key": "01".repeat(65),
                        "vm": "02".repeat(32),
                    },
                    "release": "0.0.53",
                    "report": "03".repeat(32),
                },
            },
        });
        assert!(serde_json::from_value::<LogEntry>(kms_host).is_err());
        let revocation = serde_json::json!({
            "published_at": 1794027601,
            "event": {
                "revocation": {
                    "image_id": "01".repeat(32),
                    "reason": "CVE-2026-0001",
                },
            },
        });
        assert!(serde_json::from_value::<KmsLogEntry>(revocation).is_err());
    }

    /// Pins the report format, which audits read years later.
    #[test]
    fn report_json_snapshot() {
        let doc = AttestationDoc {
            version: AttestationDoc::VERSION,
            release: semver::Version::new(0, 0, 53),
            nonce: Nonce::new([7; 32]),
            tls_cert: Sha256Digest::new([8; 32]),
            evidence: Evidence::AzureCvm(AzureCvmEvidence {
                td_quote: vec![1],
                hcl_report: vec![2],
                ak_cert_chain: vec![vec![3]],
                tpm_quote: TpmQuote {
                    attest: vec![4],
                    signature: vec![5],
                    pcrs: BTreeMap::new(),
                },
            }),
        };
        let report = HostReport {
            doc: doc.clone(),
            tls_cert: vec![1, 2, 3],
            collateral: None,
        };
        let json = serde_json::json!({
            "doc": serde_json::to_value(&doc).unwrap(),
            "tls_cert": "AQID",
            "collateral": null,
        });
        assert_eq!(serde_json::to_value(&report).unwrap(), json);
        let file = report.to_file();
        assert_eq!(
            serde_json::from_slice::<HostReport>(&file).unwrap(),
            report
        );
        assert_eq!(
            report_hash(b"").to_string(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        );
    }

    /// Pins the policy format, which the repo keeps for audits.
    #[test]
    fn policy_json_snapshot() {
        let policy = KmsLogPolicy {
            log_key: ed25519::PublicKey::new([1; 32]),
            log_name: "staging.lexe.cloud/kms-log".to_owned(),
        };
        let json = serde_json::json!({
            "log_key": "01".repeat(32),
            "log_name": "staging.lexe.cloud/kms-log",
        });
        assert_eq!(serde_json::to_value(&policy).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<KmsLogPolicy>(json).unwrap(),
            policy
        );
    }
}
