//! The TD quote: DCAP verification with `dcap-qvl` against the pinned Intel
//! SGX Root CA and the caller's collateral. Covers the PCK chain (with
//! CRLs), the QE report and its binding of the attestation key, the quote
//! signature, QE identity, TCB status, and the TD's attributes (no debug
//! TDs).

use std::{sync::LazyLock, time::SystemTime};

use dcap_qvl::{
    PckIdentity, QuoteCollateralV3, QuotePolicy, TcbStatus,
    configs::RustCryptoConfig,
    quote::{Quote, TDReport10},
    verify::QuoteVerifier,
};
use der::Encode;

use crate::{VerifyError, pinned_root, unix_secs};

/// SHA-256 of the DER "Intel SGX Root CA", from
/// <https://certificates.trustedservices.intel.com/Intel_SGX_Provisioning_Certification_RootCA.cer>.
const INTEL_SGX_ROOT_CA_SHA256: &str =
    "44a0196b2b99f889b8e149e95b807a350e7424964399e885a7cbb8ccfab674d3";

/// DER, as `dcap-qvl` takes it.
pub(crate) static INTEL_SGX_ROOT_CA: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let pem = include_str!("../data/intel-sgx-root-ca.pem");
    let root = pinned_root(pem, INTEL_SGX_ROOT_CA_SHA256);
    root.to_der().expect("root encodes")
});

/// The TCB statuses we accept, as the Lexe node verifier does. Anything
/// else needs a platform update first; `Revoked` never passes.
const ACCEPTED_TCB_STATUSES: [TcbStatus; 2] =
    [TcbStatus::UpToDate, TcbStatus::SWHardeningNeeded];

/// A TD quote that verified against Intel's root and the collateral.
#[derive(Clone, Debug)]
pub struct VerifiedQuote {
    /// The TD report body the quote signs.
    pub report: TDReport10,
    pub tcb_status: TcbStatus,
    /// Intel advisories that apply at this TCB level.
    pub advisory_ids: Vec<String>,
    /// The platform whose PCK signed the quote: PPID, FMSPC, and so on.
    pub pck: PckIdentity,
}

/// Verifies a raw DCAP TD quote at `now`.
pub fn verify_quote(
    raw: &[u8],
    collateral: &QuoteCollateralV3,
    now: SystemTime,
) -> Result<VerifiedQuote, VerifyError> {
    let quote = Quote::parse(raw)
        .map_err(|e| VerifyError::TdQuoteMalformed(e.to_string()))?;
    if quote.report.as_td10().is_none() {
        return Err(VerifyError::TdQuoteMalformed("not a TD quote".into()));
    }

    // Verify the quote's own PCK chain, never one the collateral supplies.
    let collateral = QuoteCollateralV3 {
        pck_certificate_chain: None,
        ..collateral.clone()
    };
    // `claims_only` adds no checks of its own; ours follow.
    let now = unix_secs(now);
    let root = INTEL_SGX_ROOT_CA.clone();
    let claims = QuoteVerifier::<RustCryptoConfig>::new_with_config(root)
        .verify_with_policy(
            raw,
            collateral,
            now,
            &QuotePolicy::claims_only(now),
        )
        .map_err(|e| VerifyError::TdQuoteInvalid(format!("{e:#}")))?;

    let tcb_status = claims.tcb.status;
    if !ACCEPTED_TCB_STATUSES.contains(&tcb_status) {
        return Err(VerifyError::TcbStatusRejected(tcb_status));
    }
    let report = *claims.report.as_td10().expect("checked above");
    Ok(VerifiedQuote {
        report,
        tcb_status,
        advisory_ids: claims.tcb.advisory_ids,
        pck: claims.platform.pck,
    })
}

#[cfg(test)]
mod test {
    use std::time::Duration;

    use super::*;
    use crate::test_utils::*;

    #[test]
    fn azure_quotes_verify() {
        let collateral = azure_collateral();
        for raw in [AZURE_1_QUOTE, AZURE_2_QUOTE] {
            let quote = verify_quote(raw, &collateral, now()).unwrap();
            assert_eq!(quote.tcb_status, TcbStatus::UpToDate);
            assert_eq!(
                hex::encode(&quote.pck.ppid),
                "4e27cd0263fc4db08e6c0ded99b5e2b4"
            );
            assert_eq!(hex::encode(quote.pck.fmspc), "90c06f000000");
        }
    }

    #[test]
    fn malformed_quotes_fail() {
        let collateral = azure_collateral();
        for raw in [&AZURE_2_QUOTE[..47], &AZURE_2_QUOTE[..1000], &[]] {
            assert!(matches!(
                verify_quote(raw, &collateral, now()).unwrap_err(),
                VerifyError::TdQuoteMalformed(_)
            ));
        }
    }

    #[test]
    fn tampered_quote_fails() {
        // Flip a bit of MRTD, inside the signed body.
        let mut raw = AZURE_2_QUOTE.to_vec();
        raw[48 + 136] ^= 1;
        assert!(matches!(
            verify_quote(&raw, &azure_collateral(), now()).unwrap_err(),
            VerifyError::TdQuoteInvalid(_)
        ));
    }

    #[test]
    fn collateral_must_match_and_be_current() {
        let next_year = now() + Duration::from_secs(366 * 24 * 3600);
        assert!(matches!(
            verify_quote(AZURE_2_QUOTE, &azure_collateral(), next_year)
                .unwrap_err(),
            VerifyError::TdQuoteInvalid(_)
        ));
        // TCB info for another FMSPC.
        assert!(matches!(
            verify_quote(AZURE_2_QUOTE, &tee_fail_collateral(), now())
                .unwrap_err(),
            VerifyError::TdQuoteInvalid(_)
        ));
    }
}
