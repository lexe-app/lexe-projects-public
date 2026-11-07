//! The vTPM attestation key's (AK) certificate chain: the proof of cloud.
//!
//! Microsoft certifies the AK of every Azure confidential VM's vTPM under
//! its "Azure Virtual TPM Root Certificate Authority 2023". A TD quote can
//! be forged by anyone holding a PCK key extracted from their own machine
//! (TEE.fail); this certificate cannot, because its key lives in the
//! paravisor of a VM on Azure's hardware.
//!
//! Path validation is the subset of RFC 5280 that a pinned root and a
//! short, fixed-shape chain need: names chain, signatures verify (RSA
//! PKCS#1 v1.5, as Microsoft signs these), every certificate is valid at
//! the given time, issuers are CAs within their path length, and no
//! certificate carries a critical extension we don't check.

use std::{sync::LazyLock, time::SystemTime};

use der::{Decode, Encode, oid::ObjectIdentifier};
use rsa::{
    Pkcs1v15Sign, RsaPublicKey, pkcs1::DecodeRsaPublicKey, pkcs8::AssociatedOid,
};
use sha2::{Digest, Sha256, Sha384, Sha512};
use x509_cert::{
    Certificate,
    ext::pkix::{BasicConstraints, KeyUsage},
};

use crate::{VerifyError, unix_secs};

/// The DER "Azure Virtual TPM Root Certificate Authority 2023", from
/// <http://www.microsoft.com/pkiops/certs/Azure%20Virtual%20TPM%20Root%20Certificate%20Authority%202023.crt>.
const AZURE_VTPM_ROOT_CA_DER: &[u8] =
    include_bytes!("../data/azure-vtpm-root-ca-2023.der");

static AZURE_VTPM_ROOT_CA: LazyLock<Certificate> = LazyLock::new(|| {
    Certificate::from_der(AZURE_VTPM_ROOT_CA_DER)
        .expect("Failed to parse the Azure vTPM root CA")
});

/// The subject suffix of a confidential VM's AK certificate. The same root
/// may also certify Trusted Launch (non-confidential) vTPMs, whose AK
/// would prove nothing about a TD.
const CVM_SUBJECT_SUFFIX: &str = ".ConfidentialVM.Azure.windows.net";

const RSA_ENCRYPTION: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
const SHA256_WITH_RSA: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
const SHA384_WITH_RSA: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.12");
const SHA512_WITH_RSA: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.13");
const BASIC_CONSTRAINTS: ObjectIdentifier =
    ObjectIdentifier::new_unwrap("2.5.29.19");
const KEY_USAGE: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.15");

/// Verifies `chain` (DER, leaf first, optionally ending in the root) up to
/// the pinned Azure vTPM root at `now`, and returns the AK.
pub fn verify_chain(
    chain: &[Vec<u8>],
    now: SystemTime,
) -> Result<RsaPublicKey, VerifyError> {
    let root = &*AZURE_VTPM_ROOT_CA;
    let mut certs = chain
        .iter()
        .map(|der| Certificate::from_der(der))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| VerifyError::AkCertMalformed)?;
    if certs.last() == Some(root) {
        certs.pop();
    }
    let leaf = certs.first().ok_or(VerifyError::AkChainMissing)?;

    let now = unix_secs(now);
    for cert in certs.iter().chain([root]) {
        let validity = cert.tbs_certificate().validity();
        let not_before = validity.not_before.to_unix_duration().as_secs();
        let not_after = validity.not_after.to_unix_duration().as_secs();
        if !(not_before..=not_after).contains(&now) {
            return Err(VerifyError::AkChainExpired);
        }
    }

    // Each certificate is issued by the next one, the last by the root, and
    // has no critical extension we don't check.
    let issuers = certs.iter().skip(1).chain([root]);
    for (cas_below, (cert, issuer)) in certs.iter().zip(issuers).enumerate() {
        if !is_issued_by(cert, issuer, cas_below)
            || has_unknown_critical_extension(cert)
        {
            return Err(VerifyError::AkChainUntrusted);
        }
    }

    let is_cvm = leaf
        .tbs_certificate()
        .subject()
        .common_name()
        .ok()
        .flatten()
        .is_some_and(|cn| cn.value().ends_with(CVM_SUBJECT_SUFFIX));
    if !is_cvm {
        return Err(VerifyError::AkNotConfidentialVm);
    }
    rsa_key(leaf).ok_or(VerifyError::AkCertMalformed)
}

/// Whether `issuer` issued and signed `cert`, with `cas_below` CA
/// certificates between `cert` and the leaf.
fn is_issued_by(
    cert: &Certificate,
    issuer: &Certificate,
    cas_below: usize,
) -> bool {
    let tbs = cert.tbs_certificate();
    let Some(issuer_key) = rsa_key(issuer) else {
        return false;
    };
    let Ok(tbs_der) = tbs.to_der() else {
        return false;
    };
    let Some(signature) = cert.signature().as_bytes() else {
        return false;
    };

    tbs.issuer() == issuer.tbs_certificate().subject()
        && is_ca(issuer, cas_below)
        && verify_pkcs1(
            &issuer_key,
            &cert.signature_algorithm().oid,
            &tbs_der,
            signature,
        )
}

/// Whether `cert` may issue certificates with `cas_below` CAs under it.
fn is_ca(cert: &Certificate, cas_below: usize) -> bool {
    let tbs = cert.tbs_certificate();
    let Ok(Some((_, constraints))) = tbs.get_extension::<BasicConstraints>()
    else {
        return false;
    };
    let key_usage = match tbs.get_extension::<KeyUsage>() {
        Ok(key_usage) => key_usage.map(|(_, ku)| ku),
        Err(_) => return false,
    };
    constraints.ca
        && constraints
            .path_len_constraint
            .is_none_or(|max| cas_below <= usize::from(max))
        && key_usage.is_none_or(|ku| ku.key_cert_sign())
}

fn has_unknown_critical_extension(cert: &Certificate) -> bool {
    let extensions = cert.tbs_certificate().extensions().into_iter().flatten();
    extensions
        .filter(|ext| ext.critical)
        .any(|ext| ![BASIC_CONSTRAINTS, KEY_USAGE].contains(&ext.extn_id))
}

fn rsa_key(cert: &Certificate) -> Option<RsaPublicKey> {
    let spki = cert.tbs_certificate().subject_public_key_info();
    if spki.algorithm.oid != RSA_ENCRYPTION {
        return None;
    }
    RsaPublicKey::from_pkcs1_der(spki.subject_public_key.as_bytes()?).ok()
}

fn verify_pkcs1(
    key: &RsaPublicKey,
    algorithm: &ObjectIdentifier,
    msg: &[u8],
    signature: &[u8],
) -> bool {
    fn verify<D: Digest + AssociatedOid>(
        key: &RsaPublicKey,
        msg: &[u8],
        signature: &[u8],
    ) -> bool {
        let digest = D::digest(msg);
        key.verify(Pkcs1v15Sign::new::<D>(), &digest, signature)
            .is_ok()
    }
    match *algorithm {
        SHA256_WITH_RSA => verify::<Sha256>(key, msg, signature),
        SHA384_WITH_RSA => verify::<Sha384>(key, msg, signature),
        SHA512_WITH_RSA => verify::<Sha512>(key, msg, signature),
        _ => false,
    }
}

#[cfg(test)]
mod test {
    use std::time::Duration;

    use lexe_sha256::sha256;

    use super::*;
    use crate::test_utils::*;

    #[test]
    fn root_ca_is_microsofts() {
        assert_eq!(
            sha256::digest(AZURE_VTPM_ROOT_CA_DER).to_string(),
            "e6c596b17f8ffefba5c300f714cfb1260c6028704ecf7becc4ab5018efb00e95",
        );
        LazyLock::force(&AZURE_VTPM_ROOT_CA);
    }

    #[test]
    fn sample_chain_verifies() {
        let ak = verify_chain(&azure_ak_chain(), now()).unwrap();
        assert_eq!(ak, azure_ak_pub());

        // The root may close the chain.
        let mut with_root = azure_ak_chain();
        with_root.push(AZURE_VTPM_ROOT_CA.to_der().unwrap());
        assert_eq!(verify_chain(&with_root, now()).unwrap(), ak);
    }

    #[test]
    fn chain_must_be_present_and_well_formed() {
        assert_eq!(verify_chain(&[], now()), Err(VerifyError::AkChainMissing));
        let root_only = [AZURE_VTPM_ROOT_CA.to_der().unwrap()];
        assert_eq!(
            verify_chain(&root_only, now()),
            Err(VerifyError::AkChainMissing)
        );

        let mut chain = azure_ak_chain();
        chain[0].truncate(100);
        assert_eq!(
            verify_chain(&chain, now()),
            Err(VerifyError::AkCertMalformed)
        );
        // NV padding, as read from the TPM, is not trimmed for us.
        let mut chain = azure_ak_chain();
        chain[0].extend([0; 16]);
        assert_eq!(
            verify_chain(&chain, now()),
            Err(VerifyError::AkCertMalformed)
        );
    }

    #[test]
    fn chain_must_be_current() {
        let chain = azure_ak_chain();
        let next_year = now() + Duration::from_secs(366 * 24 * 3600);
        let before_issue = now() - Duration::from_secs(2 * 24 * 3600);
        for time in [next_year, before_issue] {
            assert_eq!(
                verify_chain(&chain, time),
                Err(VerifyError::AkChainExpired)
            );
        }
    }

    #[test]
    fn chain_must_lead_to_the_root() {
        let chain = azure_ak_chain();
        let untrusted = Err(VerifyError::AkChainUntrusted);

        // The leaf alone, a missing link, the wrong order.
        assert_eq!(verify_chain(&chain[..1], now()), untrusted);
        assert_eq!(
            verify_chain(&[chain[0].clone(), chain[2].clone()], now()),
            untrusted
        );
        let swapped = [chain[0].clone(), chain[2].clone(), chain[1].clone()];
        assert_eq!(verify_chain(&swapped, now()), untrusted);

        // A forged signature on the leaf.
        let mut forged = chain.clone();
        let len = forged[0].len();
        forged[0][len - 1] ^= 1;
        assert_eq!(verify_chain(&forged, now()), untrusted);
    }

    /// An AK can sign arbitrary data through `TPM2_Hash` tickets, so a VM
    /// owner could issue "certificates" under it; only CAs may issue.
    #[test]
    fn only_cas_issue() {
        let chain = azure_ak_chain();
        let [leaf, ca, ca_2025] =
            [0, 1, 2].map(|i| Certificate::from_der(&chain[i]).unwrap());
        assert!(!is_ca(&leaf, 0));
        // "CA - 25" has path length 0, "CA 2025" path length 1.
        assert!(is_ca(&ca, 0));
        assert!(!is_ca(&ca, 1));
        assert!(is_ca(&ca_2025, 1));
        assert!(!is_ca(&ca_2025, 2));
    }

    #[test]
    fn leaf_must_be_a_cvm_ak() {
        let chain = azure_ak_chain();
        // An intermediate as the leaf: chains to the root, but isn't an AK.
        assert_eq!(
            verify_chain(&chain[1..], now()),
            Err(VerifyError::AkNotConfidentialVm)
        );
    }
}
