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

use lexe_byte_array::ByteArray;
use lexe_serde::{base64_or_bytes, hexstr_or_bytes};
use lexe_sha256::sha256;
use serde::{Deserialize, Serialize};
use serde_with::{DisplayFromStr, serde_as};

use crate::measure::{AzureCvmMeasurements, Sha256Digest};

/// A client's freshness challenge: 32 random bytes. Serialized as a
/// 64-character hex string.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Nonce(#[serde(with = "hexstr_or_bytes")] [u8; 32]);

/// The 32 bytes the platform evidence must sign: the TPM quote's extra
/// data on Azure, the first half of the TD report's `REPORT_DATA` on a
/// directly booted TD.
pub fn qualifying_data(nonce: &Nonce, tls_cert: &Sha256Digest) -> [u8; 32] {
    const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud attestation v1";
    let inputs = [DOMAIN_SEPARATOR, nonce.as_slice(), tls_cert.as_slice()];
    sha256::digest_many(&inputs).to_array()
}

/// What a host returns for `GET /attest?nonce=<hex>`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AttestationDoc {
    pub version: u32,
    /// The image release the host believes it runs. The verifier checks the
    /// live measurements against this release's prediction; the claim on
    /// its own proves nothing.
    pub release: semver::Version,
    /// The client's challenge, echoed.
    pub nonce: Nonce,
    /// SHA-256 of the DER certificate the host presents on its attested
    /// TLS endpoint.
    pub tls_cert: Sha256Digest,
    pub evidence: Evidence,
}

impl AttestationDoc {
    /// The current [`Self::version`]. Old clients fail closed on a newer one.
    pub const VERSION: u32 = 1;
}

/// Platform-specific proof that the host is a TEE running some image.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "platform", rename_all = "snake_case")]
pub enum Evidence {
    AzureCvm(AzureCvmEvidence),
    Tdx(TdxEvidence),
}

impl Evidence {
    /// The TD quote, which Intel's collateral is fetched for.
    pub fn td_quote(&self) -> &[u8] {
        match self {
            Self::AzureCvm(evidence) => &evidence.td_quote,
            Self::Tdx(evidence) => &evidence.td_quote,
        }
    }

    /// The VM the evidence comes from: the SHA-256 of its vTPM's AK
    /// certificate, which is the VM's for its life, across reboots. `None`
    /// for a directly booted TD, which has no key of its VM's.
    pub fn vm(&self) -> Option<Sha256Digest> {
        let Self::AzureCvm(evidence) = self else {
            return None;
        };
        let ak_cert = evidence.ak_cert_chain.first()?;
        Some(Sha256Digest::new(sha256::digest(ak_cert).to_array()))
    }
}

/// Evidence from an Azure CVM. Raw blobs are base64 in serialized form.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AzureCvmEvidence {
    /// The TDX quote (DCAP v4) over the HCL report, from IMDS.
    #[serde(with = "base64_or_bytes")]
    pub td_quote: Vec<u8>,
    /// The paravisor's HCL report from vTPM NV index `0x01400001`: the TD
    /// report plus runtime claims that carry the vTPM attestation key.
    #[serde(with = "base64_or_bytes")]
    pub hcl_report: Vec<u8>,
    /// The vTPM attestation key's certificate chain, DER, leaf first,
    /// ending below Microsoft's "Azure Virtual TPM Root Certificate
    /// Authority 2023". The leaf comes from NV index `0x01C101D0`.
    #[serde(with = "base64_or_bytes_vec")]
    pub ak_cert_chain: Vec<Vec<u8>>,
    /// A fresh `TPM2_Quote` over the PCRs in [`AzureCvmMeasurements`], with
    /// [`qualifying_data`] as extra data.
    pub tpm_quote: TpmQuote,
}

/// A `TPM2_Quote` result and the PCR values it covers.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TpmQuote {
    /// The marshalled `TPMS_ATTEST` the TPM signed.
    #[serde(with = "base64_or_bytes")]
    pub attest: Vec<u8>,
    /// The marshalled `TPMT_SIGNATURE` over `attest`.
    #[serde(with = "base64_or_bytes")]
    pub signature: Vec<u8>,
    /// SHA-256 bank values of the selected PCRs, by index. The verifier
    /// recomputes the PCR digest in `attest` from these.
    // Inside the internally tagged `Evidence`, serde buffers the JSON keys as
    // strings, which a `u8` key only deserializes from via `DisplayFromStr`.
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
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TdxEvidence {
    #[serde(with = "base64_or_bytes")]
    pub td_quote: Vec<u8>,
}

impl Nonce {
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

// --- Boilerplate: ByteArray / FromStr / Display / Debug --- //

lexe_byte_array::impl_byte_array!(Nonce, 32);
lexe_byte_array::impl_fromstr_fromhex!(Nonce, 32);
lexe_byte_array::impl_debug_display_as_hex!(Nonce);

/// [`base64_or_bytes`] for a list of byte strings.
mod base64_or_bytes_vec {
    use lexe_serde::base64_or_bytes;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize)]
    struct BytesRef<'a>(#[serde(with = "base64_or_bytes")] &'a [u8]);

    #[derive(Deserialize)]
    struct Bytes(#[serde(with = "base64_or_bytes")] Vec<u8>);

    pub(super) fn serialize<S: Serializer>(
        list: &[Vec<u8>],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(list.iter().map(|bytes| BytesRef(bytes)))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<Vec<u8>>, D::Error> {
        let list = Vec::<Bytes>::deserialize(deserializer)?;
        Ok(list.into_iter().map(|Bytes(bytes)| bytes).collect())
    }
}

#[cfg(test)]
mod test {
    use lexe_hex::hex;

    use super::*;

    /// Pins the binding, which verifiers in other languages reimplement.
    /// Recomputed independently with Python's `hashlib`.
    #[test]
    fn qualifying_data_snapshot() {
        let nonce = Nonce::new([1; 32]);
        let tls_cert = Sha256Digest::new([2; 32]);
        assert_eq!(
            hex::encode(&qualifying_data(&nonce, &tls_cert)),
            "9e76f340281f2be2df4113143fbfbcf5232cb2d24aeb54ae62c84f156222317f",
        );
    }

    #[test]
    fn doc_round_trips() {
        let doc = AttestationDoc {
            version: AttestationDoc::VERSION,
            release: semver::Version::new(0, 1, 0),
            nonce: Nonce::new([7; 32]),
            tls_cert: Sha256Digest::new([8; 32]),
            evidence: Evidence::AzureCvm(AzureCvmEvidence {
                td_quote: vec![1, 2, 3],
                hcl_report: vec![4, 5],
                ak_cert_chain: vec![vec![6], vec![7, 8]],
                tpm_quote: TpmQuote {
                    attest: vec![9],
                    signature: vec![10],
                    pcrs: BTreeMap::from([
                        (4, Sha256Digest::new([4; 32])),
                        (9, Sha256Digest::new([9; 32])),
                        (11, Sha256Digest::new([11; 32])),
                    ]),
                },
            }),
        };
        let json = serde_json::to_string(&doc).unwrap();
        assert_eq!(serde_json::from_str::<AttestationDoc>(&json).unwrap(), doc);
        let vm = Sha256Digest::new(sha256::digest(&[6]).to_array());
        assert_eq!(doc.evidence.vm(), Some(vm));
        let tdx = Evidence::Tdx(TdxEvidence { td_quote: vec![1] });
        assert_eq!(tdx.vm(), None);
        let Evidence::AzureCvm(ev) = &doc.evidence else {
            unreachable!()
        };
        assert_eq!(
            ev.tpm_quote.azure_cvm_measurements().unwrap().pcr11,
            Sha256Digest::new([11; 32])
        );
    }
}
