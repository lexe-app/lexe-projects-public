//! The attestation document a host serves, and how a client binds it to
//! its own TLS session.
//!
//! A client that wants to talk to a host sends a fresh [`Nonce`]; the host
//! answers with an [`AttestationDoc`] whose platform evidence signs
//! [`qualifying_data`] over that nonce and the host's TLS certificate. A
//! verifier that accepts the document therefore knows three things at once:
//! the evidence is fresh, it comes from a host running an image it trusts,
//! and the TLS key it is about to use belongs to that host.
//!
//! On Azure the TD quote and HCL report are produced once per boot and
//! cannot carry a nonce; freshness comes from the vTPM quote alone, whose
//! attestation key the TD quote vouches for (`HCLAkPub` in the HCL report's
//! runtime claims) and whose certificate chains to Microsoft's vTPM root.
//! That certificate is what proves the host is in Azure at all.

use std::collections::BTreeMap;

use ring::digest;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_with::{DisplayFromStr, base64::Base64, hex::Hex, serde_as};

use crate::measure::{AzureCvmMeasurements, Sha256Digest};

/// Domain separator for [`qualifying_data`].
const QUALIFYING_DATA_LABEL: &[u8] = b"lexe.cloud attestation v1";

/// Current [`AttestationDoc::version`]. Old clients fail closed on a newer
/// one.
pub const ATTESTATION_DOC_VERSION: u32 = 1;

/// A client's freshness challenge: 32 random bytes.
#[serde_as]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Nonce(#[serde_as(as = "Hex")] pub [u8; 32]);

/// The 32 bytes the platform evidence must sign: the TPM quote's extra
/// data on Azure, the first half of the TD report's `REPORT_DATA` on a
/// directly booted TD.
pub fn qualifying_data(nonce: &Nonce, tls_cert: &Sha256Digest) -> [u8; 32] {
    let mut ctx = digest::Context::new(&digest::SHA256);
    ctx.update(QUALIFYING_DATA_LABEL);
    ctx.update(&nonce.0);
    ctx.update(&tls_cert.0);
    let mut out = [0u8; 32];
    out.copy_from_slice(ctx.finish().as_ref());
    out
}

/// What a host returns for `GET /attest?nonce=<hex>`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct AttestationDoc {
    pub version: u32,
    /// The image release the host believes it runs. The verifier checks the
    /// live measurements against this release's prediction; the claim on
    /// its own proves nothing.
    pub release: Version,
    /// The client's challenge, echoed.
    pub nonce: Nonce,
    /// SHA-256 of the DER certificate the host presents on its attested
    /// TLS endpoint.
    pub tls_cert: Sha256Digest,
    pub evidence: Evidence,
}

/// Platform-specific proof that the host is a TEE running some image.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "platform", rename_all = "kebab-case")]
pub enum Evidence {
    AzureCvm(AzureCvmEvidence),
    Tdx(TdxEvidence),
}

/// Evidence from an Azure CVM. Raw blobs are base64 in serialized form.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct AzureCvmEvidence {
    /// The TDX quote (DCAP v4) over the HCL report, from IMDS.
    #[serde_as(as = "Base64")]
    pub td_quote: Vec<u8>,
    /// The paravisor's HCL report from vTPM NV index `0x01400001`: the TD
    /// report plus runtime claims that carry the vTPM attestation key.
    #[serde_as(as = "Base64")]
    pub hcl_report: Vec<u8>,
    /// The vTPM attestation key's certificate chain, DER, leaf first,
    /// ending below Microsoft's "Azure Virtual TPM Root Certificate
    /// Authority 2023". The leaf comes from NV index `0x01C101D0`.
    #[serde_as(as = "Vec<Base64>")]
    pub ak_cert_chain: Vec<Vec<u8>>,
    /// A fresh `TPM2_Quote` over the PCRs in [`AzureCvmMeasurements`], with
    /// [`qualifying_data`] as extra data.
    pub tpm_quote: TpmQuote,
}

/// A `TPM2_Quote` result and the PCR values it covers.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct TpmQuote {
    /// The marshalled `TPMS_ATTEST` the TPM signed.
    #[serde_as(as = "Base64")]
    pub attest: Vec<u8>,
    /// The marshalled `TPMT_SIGNATURE` over `attest`.
    #[serde_as(as = "Base64")]
    pub signature: Vec<u8>,
    /// SHA-256 bank values of the selected PCRs, by index. The verifier
    /// recomputes the PCR digest in `attest` from these.
    #[serde_as(as = "BTreeMap<DisplayFromStr, _>")]
    pub pcrs: BTreeMap<u8, Sha256Digest>,
}

impl TpmQuote {
    /// The OS identity PCRs, if the quote selected all of them.
    pub fn azure_cvm_measurements(&self) -> Option<AzureCvmMeasurements> {
        Some(AzureCvmMeasurements {
            pcr4: *self.pcrs.get(&4)?,
            pcr9: *self.pcrs.get(&9)?,
            pcr11: *self.pcrs.get(&11)?,
        })
    }
}

/// Evidence from a directly booted TD: the quote's `REPORT_DATA` starts
/// with [`qualifying_data`].
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct TdxEvidence {
    #[serde_as(as = "Base64")]
    pub td_quote: Vec<u8>,
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn qualifying_data_is_domain_separated() {
        let nonce = Nonce([1; 32]);
        let cert = Sha256Digest([2; 32]);
        let qd = qualifying_data(&nonce, &cert);
        assert_ne!(qd, qualifying_data(&Nonce([3; 32]), &cert));
        assert_ne!(qd, qualifying_data(&nonce, &Sha256Digest([3; 32])));
        // Not a plain hash of the concatenation.
        let plain =
            digest::digest(&digest::SHA256, &[[1u8; 32], [2; 32]].concat());
        assert_ne!(qd.as_slice(), plain.as_ref());
    }

    #[test]
    fn doc_round_trips() {
        let doc = AttestationDoc {
            version: ATTESTATION_DOC_VERSION,
            release: Version::new(0, 1, 0),
            nonce: Nonce([7; 32]),
            tls_cert: Sha256Digest([8; 32]),
            evidence: Evidence::AzureCvm(AzureCvmEvidence {
                td_quote: vec![1, 2, 3],
                hcl_report: vec![4, 5],
                ak_cert_chain: vec![vec![6], vec![7, 8]],
                tpm_quote: TpmQuote {
                    attest: vec![9],
                    signature: vec![10],
                    pcrs: BTreeMap::from([
                        (4, Sha256Digest([4; 32])),
                        (9, Sha256Digest([9; 32])),
                        (11, Sha256Digest([11; 32])),
                    ]),
                },
            }),
        };
        let json = serde_json::to_string(&doc).unwrap();
        assert_eq!(serde_json::from_str::<AttestationDoc>(&json).unwrap(), doc);
        let Evidence::AzureCvm(ev) = &doc.evidence else {
            unreachable!()
        };
        assert_eq!(
            ev.tpm_quote.azure_cvm_measurements().unwrap().pcr11,
            Sha256Digest([11; 32])
        );
    }
}
