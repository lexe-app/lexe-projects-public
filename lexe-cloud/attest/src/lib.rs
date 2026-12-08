//! Verifies a host's [`AttestationDoc`] against a [`ReleasePolicy`]: the
//! platform evidence is genuine and fresh, the host is in a known cloud,
//! and its live measurements match a trusted release, pinned by a manifest
//! or proven to be in the release log.
//!
//! - [`tdx`]: the TD quote, against Intel's root and the caller's collateral.
//! - [`hcl`]: Azure's HCL report, which binds the vTPM's attestation key (AK)
//!   to the TD quote.
//! - [`ak`]: the AK certificate chain to Microsoft's vTPM root, the proof of
//!   cloud.
//! - [`tpm`]: the AK-signed TPM quote, which carries the nonce and the PCRs.
//! - [`log`]: a release proof from the release log.
//! - [`inspect`]: every field of a document, unverified, for humans.
//! - `fetch` (feature `fetch`): collateral from Intel PCS.
//!
//! [`AttestationDoc`]: lexe_cloud_core::attest::AttestationDoc
//! [`VmPolicy`]: lexe_cloud_core::release::VmPolicy

use std::{
    borrow::Cow,
    collections::BTreeMap,
    time::{SystemTime, UNIX_EPOCH},
};

use dcap_qvl::{QuoteCollateralV3, TcbStatus};
use der::Decode;
use lexe_cloud_core::{
    attest::{
        AttestationDoc, AzureCvmEvidence, Evidence, Nonce, TdxEvidence,
        qualifying_data,
    },
    log::{Floor, LogPolicy, ReleaseProof},
    measure::{Measurements, Sha256Digest, Sha384Digest, TdxMeasurements},
    release::{ImageRelease, UntrustedHost, VmPolicy},
    role::{FIRST_RECORDING_RELEASE, RecordedRole, Role},
};

use crate::{hcl::HclReport, log::LogError, tdx::VerifiedQuote};

pub mod ak;
#[cfg(feature = "fetch")]
pub mod fetch;
pub mod hcl;
pub mod inspect;
pub mod log;
pub mod tdx;
pub mod tpm;

/// Which releases a verifier trusts.
#[derive(Copy, Clone, Debug)]
pub enum ReleasePolicy<'a> {
    /// The releases a manifest pins.
    Pinned(&'a VmPolicy),
    /// The release the host proves is in the log, unless a proven
    /// revocation names its image.
    Logged {
        policy: &'a LogPolicy,
        proof: &'a ReleaseProof,
        revocations: &'a [ReleaseProof],
    },
}

impl<'a> From<&'a VmPolicy> for ReleasePolicy<'a> {
    fn from(policy: &'a VmPolicy) -> Self {
        Self::Pinned(policy)
    }
}

/// What a verifier expects of a host's role, which [`verify`] takes from
/// every caller so that none can forget to choose.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Expect {
    /// Any host: one is trusted with its own tenants' secrets, whatever its
    /// role.
    AnyHost,
    /// A KMS host, which is trusted with every client's cached keys: its
    /// role register must record a KMS host, so that it has never run a
    /// tenant since it booted.
    KeyHost,
}

/// A host that passed every check.
#[derive(Clone, Debug)]
pub struct Verified {
    /// The release the host claims to run.
    pub version: semver::Version,
    /// The trusted release its measurements match; `None` if the policy
    /// trusts any measurements.
    pub release: Option<ImageRelease>,
    /// The client's new floor, if the release came from the log.
    pub floor: Option<Floor>,
    /// The host's live measurements.
    pub measurements: Measurements,
    /// What the host's role register records, if its quote covers it.
    pub role: Option<RecordedRole>,
    /// The TD quote: the Intel platform that signed it and its TCB.
    pub quote: VerifiedQuote,
}

/// The check a document failed.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum VerifyError {
    #[error("Unsupported attestation document version {0}")]
    UnsupportedVersion(u32),
    #[error("Nonce is not the challenge")]
    NonceMismatch,
    #[error("TLS certificate is not the one the host presented")]
    TlsCertMismatch,

    #[error("TD quote is malformed: {0}")]
    TdQuoteMalformed(String),
    #[error("TD quote does not verify against Intel's root: {0}")]
    TdQuoteInvalid(String),
    #[error("TD quote TCB status {0} is not acceptable")]
    TcbStatusRejected(TcbStatus),
    #[error("TD quote REPORT_DATA does not bind the nonce and TLS certificate")]
    ReportDataMismatch,

    #[error("HCL report is malformed: {0}")]
    HclReportMalformed(&'static str),
    #[error("HCL runtime claims do not hash to the TD quote's REPORT_DATA")]
    RuntimeClaimsMismatch,
    #[error("HCL report's TD report is not the TD quote's")]
    TdReportMismatch,

    #[error("No AK certificate chain, so no proof of cloud")]
    AkChainMissing,
    #[error("AK certificate chain has a malformed certificate")]
    AkCertMalformed,
    #[error("AK certificate chain is not valid at this time")]
    AkChainExpired,
    #[error("AK certificate chain does not lead to Microsoft's vTPM root")]
    AkChainUntrusted,
    #[error("AK certificate is not for an Azure confidential VM")]
    AkNotConfidentialVm,
    #[error("AK certificate's key is not the HCL report's HCLAkPub")]
    AkKeyMismatch,

    #[error("TPM quote is malformed: {0}")]
    TpmQuoteMalformed(&'static str),
    #[error("TPM quote signature does not verify with the AK")]
    TpmSignatureInvalid,
    #[error("TPM quote extra data does not bind the nonce and TLS certificate")]
    TpmExtraDataMismatch,
    #[error("TPM quote does not select SHA-256 PCRs 4, 9 and 11")]
    PcrSelectionInvalid,
    #[error("PCR values are not exactly the ones the TPM quote selects")]
    PcrSetMismatch,
    #[error("PCR values do not hash to the TPM quote's PCR digest")]
    PcrDigestMismatch,

    #[error("Not a KMS host: its TPM records {0}")]
    NotKeyHost(RecordedRole),
    #[error("Evidence does not cover the role register, as a KMS host's must")]
    RoleNotQuoted,

    #[error("Release proof rejected: {0}")]
    Log(#[from] LogError),
    #[error("Untrusted host: {0}")]
    Untrusted(#[from] UntrustedHost),
}

/// Verifies `doc`, which a host served for `expected_nonce` over a TLS
/// connection whose certificate hashes to `expected_tls_cert`, as a host of
/// the role `expect` names.
///
/// `collateral` is Intel's collateral for the document's TD quote, which
/// the caller supplies (see `fetch`). Every certificate and the collateral
/// must be valid at `now`.
pub fn verify<'a>(
    doc: &AttestationDoc,
    expected_nonce: &Nonce,
    expected_tls_cert: &Sha256Digest,
    policy: impl Into<ReleasePolicy<'a>>,
    expect: Expect,
    collateral: &QuoteCollateralV3,
    now: SystemTime,
) -> Result<Verified, VerifyError> {
    check_binding(doc, expected_nonce, expected_tls_cert)?;

    // A logged release is then trusted as if a manifest pinned it alone.
    let (policy, floor) = match policy.into() {
        ReleasePolicy::Pinned(policy) => (Cow::Borrowed(policy), None),
        ReleasePolicy::Logged {
            policy,
            proof,
            revocations,
        } => {
            let logged = log::verify_release(proof, policy, revocations)?;
            let pinned = VmPolicy {
                allow_debug: policy.allow_debug,
                trusted_releases: Some(BTreeMap::from([(
                    logged.version,
                    logged.image,
                )])),
            };
            (Cow::Owned(pinned), Some(logged.floor))
        }
    };

    let qualifying_data = qualifying_data(expected_nonce, expected_tls_cert);
    let (quote, measurements, role) = match &doc.evidence {
        Evidence::AzureCvm(evidence) =>
            verify_azure_cvm(evidence, &qualifying_data, collateral, now)?,
        // A TD records no role.
        Evidence::Tdx(evidence) => {
            let (quote, measurements) =
                verify_tdx(evidence, &qualifying_data, collateral, now)?;
            (quote, measurements, None)
        }
    };

    let release = policy.verify(&doc.release, &measurements)?;
    check_role(expect, role, doc, release)?;
    Ok(Verified {
        version: doc.release.clone(),
        release: release.cloned(),
        floor,
        measurements,
        role,
        quote,
    })
}

/// Checks that a host is what `expect` names, given what its role register
/// records if its evidence covers it, and the `release` its policy verified.
fn check_role(
    expect: Expect,
    role: Option<RecordedRole>,
    doc: &AttestationDoc,
    release: Option<&ImageRelease>,
) -> Result<(), VerifyError> {
    match (expect, role) {
        (Expect::AnyHost, _) => Ok(()),
        (Expect::KeyHost, Some(RecordedRole::Role(Role::KeyHost))) => Ok(()),
        (Expect::KeyHost, Some(other)) => Err(VerifyError::NotKeyHost(other)),
        // Only an Azure host on a release from before the first that records
        // its role, which the policy verified, quotes no register.
        (Expect::KeyHost, None) => {
            let azure = matches!(doc.evidence, Evidence::AzureCvm(_));
            let older = doc.release < FIRST_RECORDING_RELEASE;
            if azure && older && release.is_some() {
                Ok(())
            } else {
                Err(VerifyError::RoleNotQuoted)
            }
        }
    }
}

/// The checks of [`verify`] that need no evidence: the document is of a
/// version this verifier reads, and answers `expected_nonce` on the
/// connection that presented `expected_tls_cert`.
pub fn check_binding(
    doc: &AttestationDoc,
    expected_nonce: &Nonce,
    expected_tls_cert: &Sha256Digest,
) -> Result<(), VerifyError> {
    if doc.version != AttestationDoc::VERSION {
        return Err(VerifyError::UnsupportedVersion(doc.version));
    }
    if doc.nonce != *expected_nonce {
        return Err(VerifyError::NonceMismatch);
    }
    if doc.tls_cert != *expected_tls_cert {
        return Err(VerifyError::TlsCertMismatch);
    }
    Ok(())
}

/// The public key of `cert_der`, the DER certificate a host presented: for
/// hostd's, the uncompressed SEC1 P-256 point that signs what it answers
/// clients that reach it through a relay.
pub fn cert_key(cert_der: &[u8]) -> Result<Vec<u8>, der::Error> {
    let cert = x509_cert::Certificate::from_der(cert_der)?;
    let spki = cert.tbs_certificate().subject_public_key_info();
    Ok(spki.subject_public_key.raw_bytes().to_vec())
}

/// Azure: the AK is Microsoft-certified, the TD quote vouches for it
/// through the HCL report, and it signed a fresh quote over the OS PCRs, and
/// the role register if it covers it.
fn verify_azure_cvm(
    evidence: &AzureCvmEvidence,
    qualifying_data: &[u8; 32],
    collateral: &QuoteCollateralV3,
    now: SystemTime,
) -> Result<(VerifiedQuote, Measurements, Option<RecordedRole>), VerifyError> {
    // Proof of cloud first: without it, the rest could be forged by anyone
    // holding an extracted PCK key.
    let ak = ak::verify_chain(&evidence.ak_cert_chain, now)?;

    let quote = tdx::verify_quote(&evidence.td_quote, collateral, now)?;
    let hcl = HclReport::parse(&evidence.hcl_report)?;
    hcl.verify_binding(&quote.report)?;
    if hcl.claims()?.ak_pub()? != ak {
        return Err(VerifyError::AkKeyMismatch);
    }

    let (pcrs, role) =
        tpm::verify_quote(&evidence.tpm_quote, &ak, qualifying_data)?;
    Ok((quote, Measurements::AzureCvm(pcrs), role))
}

/// A directly booted TD: the TD quote alone signs the binding and carries
/// the measurements.
fn verify_tdx(
    evidence: &TdxEvidence,
    qualifying_data: &[u8; 32],
    collateral: &QuoteCollateralV3,
    now: SystemTime,
) -> Result<(VerifiedQuote, Measurements), VerifyError> {
    let quote = tdx::verify_quote(&evidence.td_quote, collateral, now)?;
    let report = &quote.report;
    if report.report_data[..32] != qualifying_data[..] {
        return Err(VerifyError::ReportDataMismatch);
    }

    let measurements = Measurements::Tdx(TdxMeasurements {
        mrtd: Sha384Digest::new(report.mr_td),
        rtmr0: Sha384Digest::new(report.rt_mr0),
        rtmr1: Sha384Digest::new(report.rt_mr1),
        rtmr2: Sha384Digest::new(report.rt_mr2),
        rtmr3: Sha384Digest::new(report.rt_mr3),
    });
    Ok((quote, measurements))
}

fn unix_secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod test_utils;

#[cfg(test)]
mod test {
    use std::{collections::BTreeMap, time::Duration};

    use lexe_cloud_core::{
        measure::AzureCvmMeasurements, release::ReleaseManifest,
    };
    use lexe_hex::hex;

    use super::*;
    use crate::test_utils::*;

    fn azure_evidence(doc: &mut AttestationDoc) -> &mut AzureCvmEvidence {
        let Evidence::AzureCvm(evidence) = &mut doc.evidence else {
            panic!("not Azure evidence")
        };
        evidence
    }

    fn live_pcrs(doc: &AttestationDoc) -> AzureCvmMeasurements {
        let Evidence::AzureCvm(evidence) = &doc.evidence else {
            panic!("not Azure evidence")
        };
        evidence.tpm_quote.azure_cvm_measurements().unwrap()
    }

    /// Trusts release 0.1.0 with `pcrs` on Azure.
    fn policy(debug: bool, pcrs: AzureCvmMeasurements) -> VmPolicy {
        policy_at(semver::Version::new(0, 1, 0), debug, pcrs)
    }

    /// Trusts release `version` with `pcrs` on Azure.
    fn policy_at(
        version: semver::Version,
        debug: bool,
        pcrs: AzureCvmMeasurements,
    ) -> VmPolicy {
        let release = ImageRelease {
            image_id: Sha256Digest::new([1; 32]),
            revision: "0".repeat(40),
            release_date: "2026-11-07".to_owned(),
            release_url: "https://example.invalid/v0.1.0".to_owned(),
            debug,
            azure_cvm: Some(pcrs),
            tdx: None,
        };
        VmPolicy::from_manifest(&ReleaseManifest {
            releases: BTreeMap::from([(version, release)]),
        })
    }

    /// Verifies `doc` against its own challenge.
    fn verify_doc(
        doc: &AttestationDoc,
        policy: &VmPolicy,
        collateral: &QuoteCollateralV3,
        now: SystemTime,
    ) -> Result<Verified, VerifyError> {
        verify_doc_as(doc, policy, Expect::AnyHost, collateral, now)
    }

    /// Verifies `doc` against its own challenge, as `expect` names.
    fn verify_doc_as(
        doc: &AttestationDoc,
        policy: &VmPolicy,
        expect: Expect,
        collateral: &QuoteCollateralV3,
        now: SystemTime,
    ) -> Result<Verified, VerifyError> {
        let (nonce, tls_cert) = azure_3_challenge();
        verify(doc, &nonce, &tls_cert, policy, expect, collateral, now)
    }

    #[test]
    fn real_azure_doc_verifies() {
        let doc = azure_3_doc();
        let pcrs = live_pcrs(&doc);
        let verified =
            verify_doc(&doc, &policy(false, pcrs), &azure_collateral(), now())
                .unwrap();
        assert_eq!(verified.version, semver::Version::new(0, 1, 0));
        assert_eq!(verified.release.unwrap().azure_cvm, Some(pcrs));
        assert_eq!(verified.measurements, Measurements::AzureCvm(pcrs));
        assert_eq!(verified.role, None);
        assert_eq!(verified.quote.tcb_status, TcbStatus::UpToDate);
        assert_eq!(
            hex::encode(&verified.quote.pck.ppid),
            "3057232a80f3b2e054b69dcc46f9c7b8"
        );
    }

    /// Pins the wire format: the real document re-serializes as it came.
    #[test]
    fn real_azure_doc_json_is_stable() {
        let json = serde_json::from_str::<serde_json::Value>(AZURE_3_DOC_JSON);
        let reserialized = serde_json::to_value(azure_3_doc());
        assert_eq!(reserialized.unwrap(), json.unwrap());
    }

    #[test]
    fn document_must_answer_the_challenge() {
        let trust_any = VmPolicy::dangerous_trust_any();
        let collateral = azure_collateral();
        let doc = azure_3_doc();

        let mut newer = doc.clone();
        newer.version += 1;
        assert_eq!(
            verify_doc(&newer, &trust_any, &collateral, now()).unwrap_err(),
            VerifyError::UnsupportedVersion(AttestationDoc::VERSION + 1),
        );

        let (nonce, tls_cert) = azure_3_challenge();
        let other_nonce = Nonce::new([0; 32]);
        let other_cert = Sha256Digest::new([0; 32]);
        let verify = |doc, nonce, cert| {
            let any = Expect::AnyHost;
            verify(doc, nonce, cert, &trust_any, any, &collateral, now())
        };
        assert_eq!(
            verify(&doc, &other_nonce, &tls_cert).unwrap_err(),
            VerifyError::NonceMismatch,
        );
        assert_eq!(
            verify(&doc, &nonce, &other_cert).unwrap_err(),
            VerifyError::TlsCertMismatch,
        );

        // A replay, or a relay to another TLS key: the echoed fields
        // match, but the TPM quote signed the original ones.
        let mut replayed = doc.clone();
        replayed.nonce = other_nonce;
        assert_eq!(
            verify(&replayed, &other_nonce, &tls_cert).unwrap_err(),
            VerifyError::TpmExtraDataMismatch,
        );
        let mut relayed = doc.clone();
        relayed.tls_cert = other_cert;
        assert_eq!(
            verify(&relayed, &nonce, &other_cert).unwrap_err(),
            VerifyError::TpmExtraDataMismatch,
        );
    }

    #[test]
    fn tampered_evidence_fails() {
        let trust_any = VmPolicy::dangerous_trust_any();
        let collateral = azure_collateral();
        let verify = |doc: &AttestationDoc| {
            verify_doc(doc, &trust_any, &collateral, now()).unwrap_err()
        };

        let mut doc = azure_3_doc();
        azure_evidence(&mut doc)
            .tpm_quote
            .pcrs
            .insert(9, Sha256Digest::new([0; 32]));
        assert_eq!(verify(&doc), VerifyError::PcrDigestMismatch);

        let mut doc = azure_3_doc();
        *azure_evidence(&mut doc)
            .tpm_quote
            .signature
            .last_mut()
            .unwrap() ^= 1;
        assert_eq!(verify(&doc), VerifyError::TpmSignatureInvalid);

        // Edited runtime claims no longer hash to REPORT_DATA.
        let mut doc = azure_3_doc();
        azure_evidence(&mut doc).hcl_report[1236 + 100] ^= 1;
        assert_eq!(verify(&doc), VerifyError::RuntimeClaimsMismatch);

        let mut doc = azure_3_doc();
        azure_evidence(&mut doc).td_quote.truncate(1000);
        assert!(matches!(verify(&doc), VerifyError::TdQuoteMalformed(_)));
    }

    #[test]
    fn azure_evidence_needs_a_current_ak_chain() {
        let trust_any = VmPolicy::dangerous_trust_any();
        let collateral = azure_collateral();
        let mut doc = azure_3_doc();
        azure_evidence(&mut doc).ak_cert_chain.clear();
        assert_eq!(
            verify_doc(&doc, &trust_any, &collateral, now()).unwrap_err(),
            VerifyError::AkChainMissing,
        );

        let doc = azure_3_doc();
        let next_year = now() + Duration::from_secs(366 * 24 * 3600);
        assert_eq!(
            verify_doc(&doc, &trust_any, &collateral, next_year).unwrap_err(),
            VerifyError::AkChainExpired,
        );
    }

    #[test]
    fn policy_decides_trust() {
        let collateral = azure_collateral();
        let doc = azure_3_doc();
        let pcrs = live_pcrs(&doc);
        let verify = |doc: &AttestationDoc, policy: &VmPolicy| {
            verify_doc(doc, policy, &collateral, now()).map(|_| ())
        };

        let mut unknown = doc.clone();
        unknown.release = semver::Version::new(0, 2, 0);
        assert_eq!(
            verify(&unknown, &policy(false, pcrs)),
            Err(VerifyError::Untrusted(UntrustedHost::UnknownVersion(
                semver::Version::new(0, 2, 0)
            ))),
        );

        let other = AzureCvmMeasurements {
            pcr9: Sha256Digest::new([9; 32]),
            ..pcrs
        };
        assert_eq!(
            verify(&doc, &policy(false, other)),
            Err(VerifyError::Untrusted(UntrustedHost::MeasurementMismatch)),
        );

        let mut debug = policy(true, pcrs);
        assert_eq!(
            verify(&doc, &debug),
            Err(VerifyError::Untrusted(UntrustedHost::Debug)),
        );
        debug.allow_debug = true;
        assert_eq!(verify(&doc, &debug), Ok(()));
    }

    /// The real document's quote, from before hosts recorded their role,
    /// covers no role register: it passes as a KMS host only on a release
    /// from before the first that records, which the policy verified.
    #[test]
    fn kms_hosts_before_the_register_pass_by_release() {
        let collateral = azure_collateral();
        let pcrs = live_pcrs(&azure_3_doc());
        let at = |version: semver::Version| {
            let doc = AttestationDoc {
                release: version.clone(),
                ..azure_3_doc()
            };
            (doc, policy_at(version, false, pcrs))
        };
        let verify = |doc: &AttestationDoc, policy: &VmPolicy, expect| {
            verify_doc_as(doc, policy, expect, &collateral, now())
        };

        // Today's version, 0.1.0, and the first that records, refused.
        let first = FIRST_RECORDING_RELEASE;
        for version in [semver::Version::new(0, 1, 0), first.clone()] {
            let (doc, policy) = at(version);
            let refused = verify(&doc, &policy, Expect::KeyHost).unwrap_err();
            assert_eq!(refused, VerifyError::RoleNotQuoted);
            let verified = verify(&doc, &policy, Expect::AnyHost).unwrap();
            assert_eq!(verified.role, None);
        }

        // The release before it passes, but only if the policy verified it.
        let older = semver::Version::new(0, 0, first.patch - 1);
        let (doc, policy) = at(older);
        verify(&doc, &policy, Expect::KeyHost).unwrap();
        let trust_any = VmPolicy::dangerous_trust_any();
        let refused = verify(&doc, &trust_any, Expect::KeyHost).unwrap_err();
        assert_eq!(refused, VerifyError::RoleNotQuoted);
        verify(&doc, &trust_any, Expect::AnyHost).unwrap();
    }

    /// A KMS host's register must record a KMS host, whatever its release;
    /// any host's may record anything. A TD records nothing, so never
    /// passes as a KMS host.
    #[test]
    fn kms_hosts_need_the_register() {
        let doc = azure_3_doc();
        let pcrs = live_pcrs(&doc);
        let trusted = policy(false, pcrs);
        let release =
            trusted.verify(&doc.release, &Measurements::AzureCvm(pcrs));
        let release = release.unwrap();
        let kms = RecordedRole::Role(Role::KeyHost);
        let tenant = RecordedRole::Role(Role::TenantHost);

        let all = [RecordedRole::Unset, kms, tenant, RecordedRole::Other];
        for role in all.map(Some).into_iter().chain([None]) {
            check_role(Expect::AnyHost, role, &doc, release).unwrap();
        }
        check_role(Expect::KeyHost, Some(kms), &doc, release).unwrap();
        for role in [RecordedRole::Unset, tenant, RecordedRole::Other] {
            assert_eq!(
                check_role(Expect::KeyHost, Some(role), &doc, release),
                Err(VerifyError::NotKeyHost(role)),
            );
        }

        // An older release's TD is no exemption.
        let older = semver::Version::new(0, 0, 1);
        let azure = AttestationDoc {
            release: older.clone(),
            ..azure_3_doc()
        };
        check_role(Expect::KeyHost, None, &azure, release).unwrap();
        let td = AttestationDoc {
            release: older,
            ..tdx_doc(AZURE_2_QUOTE)
        };
        assert_eq!(
            check_role(Expect::KeyHost, None, &td, release),
            Err(VerifyError::RoleNotQuoted),
        );
    }

    /// TEE.fail's quote passes every DCAP signature check, but wrapped as
    /// Azure evidence it has no Microsoft-certified AK.
    #[test]
    fn tee_fail_quote_as_azure_lacks_proof_of_cloud() {
        let trust_any = VmPolicy::dangerous_trust_any();
        let mut doc = azure_3_doc();
        let evidence = azure_evidence(&mut doc);
        evidence.td_quote = TEE_FAIL_QUOTE.to_vec();
        evidence.ak_cert_chain.clear();
        assert_eq!(
            verify_doc(&doc, &trust_any, &tee_fail_collateral(), now())
                .unwrap_err(),
            VerifyError::AkChainMissing,
        );
    }

    fn tdx_doc(td_quote: &[u8]) -> AttestationDoc {
        AttestationDoc {
            evidence: Evidence::Tdx(TdxEvidence {
                td_quote: td_quote.to_vec(),
            }),
            ..azure_3_doc()
        }
    }

    /// As direct TD evidence the TEE.fail quote has no proof of cloud to
    /// lack. Intel revoked its PCK after the paper, so the collateral
    /// rejects it; a key extracted without disclosure would not be revoked,
    /// and only the measurement policy would stand in the way.
    #[test]
    fn tee_fail_quote_as_tdx_fails_on_revocation() {
        let trust_any = VmPolicy::dangerous_trust_any();
        let doc = tdx_doc(TEE_FAIL_QUOTE);
        let err = verify_doc(&doc, &trust_any, &tee_fail_collateral(), now())
            .unwrap_err();
        let VerifyError::TdQuoteInvalid(msg) = &err else {
            panic!("unexpected error: {err}")
        };
        assert!(msg.contains("CertRevoked"), "{msg}");
    }

    /// The Azure TD quote verifies, but as direct TD evidence its
    /// REPORT_DATA is the HCL claims hash, not our binding.
    #[test]
    fn tdx_evidence_must_bind_the_session() {
        let trust_any = VmPolicy::dangerous_trust_any();
        let doc = tdx_doc(AZURE_2_QUOTE);
        assert_eq!(
            verify_doc(&doc, &trust_any, &azure_collateral(), now())
                .unwrap_err(),
            VerifyError::ReportDataMismatch,
        );
    }
}
