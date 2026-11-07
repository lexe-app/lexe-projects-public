//! Azure's HCL report, from vTPM NV index `0x01400001`: the paravisor's TD
//! report plus runtime claims, whose SHA-256 is the TD report's
//! REPORT_DATA. The claims carry the vTPM attestation key, `HCLAkPub`, so a
//! TD quote over this TD report vouches for that key.
//!
//! Layout, little-endian, as in Microsoft's `az-cvm-vtpm`:
//!
//! | offset | size | field                                                    |
//! |--------|------|----------------------------------------------------------|
//! | 0      | 32   | header: `HCLA`, version, size, request type, status, ... |
//! | 32     | 1184 | hardware report; on TDX the 1024-byte `TDREPORT_STRUCT`  |
//! | 1216   | 20   | request data: size, version, report type, hash type, `n` |
//! | 1236   | `n`  | runtime claims, JSON                                     |
//!
//! The NV index pads the report with zeros, so trailing bytes are ignored.

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use dcap_qvl::quote::TDReport10;
use lexe_byte_array::ByteArray;
use lexe_sha256::sha256;
use rsa::{BigUint, RsaPublicKey};
use serde::Deserialize;

use crate::VerifyError;

/// A parsed TDX HCL report, borrowing from the raw bytes.
pub struct HclReport<'a> {
    /// The paravisor's `TDREPORT_STRUCT`.
    pub td_report: &'a [u8; 1024],
    /// The runtime claims, exactly the bytes that are hashed.
    pub runtime_claims: &'a [u8],
}

/// The runtime claims JSON.
#[derive(Debug, Deserialize)]
pub struct RuntimeClaims {
    pub keys: Vec<Jwk>,
    /// The VM's configuration as the paravisor reports it.
    #[serde(rename = "vm-configuration")]
    pub vm_configuration: Option<serde_json::Value>,
    /// Hex; set by writing NV index `0x01400002`.
    #[serde(rename = "user-data")]
    pub user_data: Option<String>,
}

/// An RSA JSON web key, as the claims carry the vTPM's keys.
#[derive(Debug, Deserialize)]
pub struct Jwk {
    pub kid: String,
    pub kty: String,
    /// Base64url modulus.
    pub n: Option<String>,
    /// Base64url exponent.
    pub e: Option<String>,
}

impl<'a> HclReport<'a> {
    const MAGIC: &'static [u8; 4] = b"HCLA";
    const HW_REPORT_OFFSET: usize = 32;
    const REQUEST_DATA_OFFSET: usize = Self::HW_REPORT_OFFSET + 1184;
    const REPORT_TYPE_OFFSET: usize = Self::REQUEST_DATA_OFFSET + 8;
    const HASH_TYPE_OFFSET: usize = Self::REQUEST_DATA_OFFSET + 12;
    const CLAIMS_LEN_OFFSET: usize = Self::REQUEST_DATA_OFFSET + 16;
    const CLAIMS_OFFSET: usize = Self::REQUEST_DATA_OFFSET + 20;
    const REPORT_TYPE_TDX: u32 = 4;
    const HASH_TYPE_SHA256: u32 = 1;

    /// Offsets in `TDREPORT_STRUCT` (TDX module ABI).
    const TD_REPORT_DATA_OFFSET: usize = 128;
    const TD_MR_TD_OFFSET: usize = 528;

    pub fn parse(bytes: &'a [u8]) -> Result<Self, VerifyError> {
        use VerifyError::HclReportMalformed as Malformed;

        if bytes.len() < Self::CLAIMS_OFFSET {
            return Err(Malformed("truncated header"));
        }
        let u32_at = |offset: usize| {
            let (le, _) = bytes[offset..]
                .split_first_chunk()
                .expect("Length checked above");
            u32::from_le_bytes(*le)
        };
        if !bytes.starts_with(Self::MAGIC) {
            return Err(Malformed("no HCLA magic"));
        }
        if u32_at(Self::REPORT_TYPE_OFFSET) != Self::REPORT_TYPE_TDX {
            return Err(Malformed("not a TDX report"));
        }
        if u32_at(Self::HASH_TYPE_OFFSET) != Self::HASH_TYPE_SHA256 {
            return Err(Malformed("claims hash is not SHA-256"));
        }
        let claims_len = usize::try_from(u32_at(Self::CLAIMS_LEN_OFFSET))
            .map_err(|_| Malformed("truncated runtime claims"))?;
        let runtime_claims = bytes[Self::CLAIMS_OFFSET..]
            .get(..claims_len)
            .ok_or(Malformed("truncated runtime claims"))?;

        let (td_report, _) = bytes[Self::HW_REPORT_OFFSET..]
            .split_first_chunk()
            .expect("Length checked above");
        Ok(Self {
            td_report,
            runtime_claims,
        })
    }

    /// The TD report's REPORT_DATA.
    pub fn report_data(&self) -> &[u8] {
        &self.td_report[Self::TD_REPORT_DATA_OFFSET..][..64]
    }

    /// The TD report's MRTD: on Azure, the paravisor's measurement.
    pub fn mr_td(&self) -> &[u8] {
        &self.td_report[Self::TD_MR_TD_OFFSET..][..48]
    }

    pub fn claims(&self) -> Result<RuntimeClaims, VerifyError> {
        serde_json::from_slice(self.runtime_claims).map_err(|_| {
            VerifyError::HclReportMalformed("runtime claims are not JSON")
        })
    }

    /// Checks that `quote` is a TD quote over this report: its REPORT_DATA
    /// is the claims' SHA-256, zero-padded, and its body is our TD report.
    pub fn verify_binding(
        &self,
        quote: &TDReport10,
    ) -> Result<(), VerifyError> {
        let mut report_data = [0u8; 64];
        let claims_hash = sha256::digest(self.runtime_claims);
        report_data[..32].copy_from_slice(claims_hash.as_slice());
        if quote.report_data != report_data {
            return Err(VerifyError::RuntimeClaimsMismatch);
        }

        let fields = Self::td_report_fields(quote);
        let matches = fields.iter().all(|(field, offset)| {
            self.td_report[*offset..][..field.len()] == **field
        });
        if !matches {
            return Err(VerifyError::TdReportMismatch);
        }
        Ok(())
    }

    /// Each field of a TD quote body and its offset in `TDREPORT_STRUCT`
    /// (TDX module ABI): `REPORTMACSTRUCT` at 0, `TEE_TCB_INFO` at 256 and
    /// `TDINFO` at 512.
    fn td_report_fields(body: &TDReport10) -> [(&[u8], usize); 15] {
        [
            (&body.report_data, Self::TD_REPORT_DATA_OFFSET),
            (&body.tee_tcb_svn, 264),
            (&body.mr_seam, 280),
            (&body.mr_signer_seam, 328),
            (&body.seam_attributes, 376),
            (&body.td_attributes, 512),
            (&body.xfam, 520),
            (&body.mr_td, Self::TD_MR_TD_OFFSET),
            (&body.mr_config_id, 576),
            (&body.mr_owner, 624),
            (&body.mr_owner_config, 672),
            (&body.rt_mr0, 720),
            (&body.rt_mr1, 768),
            (&body.rt_mr2, 816),
            (&body.rt_mr3, 864),
        ]
    }
}

impl RuntimeClaims {
    const AK_PUB_KID: &'static str = "HCLAkPub";

    /// The vTPM attestation key, `HCLAkPub`.
    pub fn ak_pub(&self) -> Result<RsaPublicKey, VerifyError> {
        use VerifyError::HclReportMalformed as Malformed;

        let jwk = self
            .keys
            .iter()
            .find(|key| key.kid == Self::AK_PUB_KID)
            .ok_or(Malformed("no HCLAkPub in the runtime claims"))?;
        let decode = |b64: &Option<String>| {
            let bytes = BASE64_URL_SAFE_NO_PAD.decode(b64.as_ref()?).ok()?;
            Some(BigUint::from_bytes_be(&bytes))
        };
        let (Some(n), Some(e)) = (decode(&jwk.n), decode(&jwk.e)) else {
            return Err(Malformed("HCLAkPub is not an RSA key"));
        };
        RsaPublicKey::new(n, e)
            .map_err(|_| Malformed("HCLAkPub is not an RSA key"))
    }
}

#[cfg(test)]
mod test {
    use dcap_qvl::quote::Quote;

    use super::*;
    use crate::test_utils::*;

    fn td_report(raw_quote: &[u8]) -> TDReport10 {
        *Quote::parse(raw_quote).unwrap().report.as_td10().unwrap()
    }

    #[test]
    fn parses_the_sample() {
        let hcl = HclReport::parse(AZURE_2_HCL_REPORT).unwrap();
        assert_eq!(hcl.runtime_claims.len(), 1230);
        let claims = hcl.claims().unwrap();
        assert_eq!(claims.keys.len(), 2);
        assert_eq!(
            claims.vm_configuration.as_ref().unwrap()["vmUniqueId"],
            "6f417093-155c-4449-9680-bc614c460069"
        );
        assert_eq!(claims.ak_pub().unwrap(), azure_ak_pub());
    }

    #[test]
    fn malformed_reports_fail() {
        let mut bad_magic = AZURE_2_HCL_REPORT.to_vec();
        bad_magic[0] = b'X';
        let mut long_claims = AZURE_2_HCL_REPORT.to_vec();
        long_claims[HclReport::CLAIMS_LEN_OFFSET..][..4]
            .copy_from_slice(&u32::MAX.to_le_bytes());
        let mut not_json = AZURE_2_HCL_REPORT.to_vec();
        not_json[HclReport::CLAIMS_OFFSET] = b'!';

        for bytes in [
            &AZURE_2_HCL_REPORT[..1000],
            &AZURE_2_HCL_REPORT[..HclReport::CLAIMS_OFFSET + 10],
            &bad_magic,
            &long_claims,
        ] {
            assert!(matches!(
                HclReport::parse(bytes).err().unwrap(),
                VerifyError::HclReportMalformed(_)
            ));
        }
        let hcl = HclReport::parse(&not_json).unwrap();
        assert!(matches!(
            hcl.claims().unwrap_err(),
            VerifyError::HclReportMalformed(_)
        ));
    }

    /// Both boots' quotes carry the same TD report: the HCL report is made
    /// once per boot and the host didn't change.
    #[test]
    fn binds_the_sample_quotes() {
        let hcl = HclReport::parse(AZURE_2_HCL_REPORT).unwrap();
        hcl.verify_binding(&td_report(AZURE_2_QUOTE)).unwrap();
        hcl.verify_binding(&td_report(AZURE_1_QUOTE)).unwrap();
        assert_eq!(
            hcl.verify_binding(&td_report(TEE_FAIL_QUOTE)),
            Err(VerifyError::RuntimeClaimsMismatch)
        );
    }

    #[test]
    fn td_report_must_match_the_quote() {
        let mut quote = td_report(AZURE_2_QUOTE);
        let hcl = HclReport::parse(AZURE_2_HCL_REPORT).unwrap();
        quote.rt_mr3[47] ^= 1;
        assert_eq!(
            hcl.verify_binding(&quote),
            Err(VerifyError::TdReportMismatch)
        );
    }
}
