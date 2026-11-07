//! Fixtures shared by the unit tests; provenance in `tests/fixtures/README.md`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dcap_qvl::QuoteCollateralV3;
use der::{Decode, Encode};
use lexe_cloud_core::{
    attest::{AttestationDoc, Nonce},
    measure::Sha256Digest,
};
use rsa::{RsaPrivateKey, RsaPublicKey, pkcs8::DecodePrivateKey};
use x509_cert::Certificate;

pub(crate) const AZURE_1_QUOTE: &[u8] =
    include_bytes!("../tests/fixtures/azure-1-quote.bin");
pub(crate) const AZURE_2_QUOTE: &[u8] =
    include_bytes!("../tests/fixtures/azure-2-quote.bin");
pub(crate) const AZURE_2_HCL_REPORT: &[u8] =
    include_bytes!("../tests/fixtures/azure-2-hcl-report.bin");
pub(crate) const TEE_FAIL_QUOTE: &[u8] =
    include_bytes!("../tests/fixtures/tee-fail-quote.bin");

/// A complete document from a live VM; it answers [`azure_3_challenge`].
pub(crate) const AZURE_3_DOC_JSON: &str =
    include_str!("../tests/fixtures/azure-3-doc.json");

pub(crate) fn azure_3_doc() -> AttestationDoc {
    serde_json::from_str(AZURE_3_DOC_JSON).unwrap()
}

/// The challenge `azure-3-doc.json` answers: a nonce and a stand-in TLS
/// certificate hash.
pub(crate) fn azure_3_challenge() -> (Nonce, Sha256Digest) {
    let hex32 = |s| {
        let mut out = [0u8; 32];
        hex::decode_to_slice(s, &mut out).unwrap();
        out
    };
    (
        Nonce::new(hex32(
            "537b95660b3d877b0756f5699daf2f0b633b568e2803570d78826180b1469ab1",
        )),
        Sha256Digest::new(hex32(
            "750b4f33676b7ab91f404a066e89abde7a1c39fc366e69c0eaf702d0abab6067",
        )),
    )
}

/// Shortly after the collateral was fetched, within its validity and the
/// AK certificate's.
pub(crate) fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_794_027_600)
}

/// `azure-2`'s AK certificate and the intermediates above it, leaf first.
pub(crate) fn azure_ak_chain() -> Vec<Vec<u8>> {
    let leaf = include_bytes!("../tests/fixtures/azure-2-ak-cert.der");
    let intermediates = Certificate::load_pem_chain(include_bytes!(
        "../tests/fixtures/azure-vtpm-intermediates.pem"
    ))
    .unwrap();
    let intermediates = intermediates.iter().map(|cert| cert.to_der().unwrap());
    [leaf.to_vec()].into_iter().chain(intermediates).collect()
}

/// The AK in `azure-2`'s certificate.
pub(crate) fn azure_ak_pub() -> RsaPublicKey {
    let leaf = Certificate::from_der(&azure_ak_chain()[0]).unwrap();
    let spki = leaf.tbs_certificate().subject_public_key_info();
    rsa::pkcs1::DecodeRsaPublicKey::from_pkcs1_der(
        spki.subject_public_key.as_bytes().unwrap(),
    )
    .unwrap()
}

/// Collateral for the Azure quotes (FMSPC `90c06f000000`).
pub(crate) fn azure_collateral() -> QuoteCollateralV3 {
    serde_json::from_str(include_str!(
        "../tests/fixtures/azure-collateral.json"
    ))
    .unwrap()
}

/// Collateral for the TEE.fail quote (FMSPC `c0806f000000`).
pub(crate) fn tee_fail_collateral() -> QuoteCollateralV3 {
    serde_json::from_str(include_str!(
        "../tests/fixtures/tee-fail-collateral.json"
    ))
    .unwrap()
}

/// A stand-in for a vTPM AK we can sign with.
pub(crate) fn test_key() -> RsaPrivateKey {
    RsaPrivateKey::from_pkcs8_pem(include_str!(
        "../tests/fixtures/test-ak-key.pem"
    ))
    .unwrap()
}
