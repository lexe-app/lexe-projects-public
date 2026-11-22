//! Fetches a TD quote's collateral from Intel's Provisioning Certification
//! Service, or a PCCS that serves the same v4 API, and reads when it
//! expires.
//!
//! Intel PCS sends no CORS headers, so browsers can't use this; the web
//! client needs the collateral stapled or proxied.

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, anyhow, ensure};
use dcap_qvl::{
    QuoteCollateralV3, configs::RustCryptoConfig, intel, quote::Quote,
};
use der::Decode;
use lexe_hex::hex;
use percent_encoding::percent_decode_str;
use serde::Deserialize;
use serde_json::value::RawValue;
use x509_cert::{certificate::Rfc5280, crl::CertificateList};

pub const INTEL_PCS_URL: &str = "https://api.trustedservices.intel.com";

/// The CRL distribution point of the Intel SGX Root CA.
pub const INTEL_ROOT_CA_CRL_URL: &str =
    "https://certificates.trustedservices.intel.com/IntelSGXRootCA.der";

/// What a TD quote's collateral depends on, so that quotes from alike
/// platforms share it: the platform's FMSPC and the CA that issued its PCK.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct CollateralKey {
    /// Uppercase hex, as the PCS takes it.
    pub fmspc: String,
    /// `platform` or `processor`.
    pub ca: &'static str,
}

impl CollateralKey {
    pub fn of_quote(td_quote: &[u8]) -> anyhow::Result<Self> {
        let quote = Quote::parse(td_quote).context("Bad TD quote")?;
        let fmspc = intel::quote_fmspc_with::<RustCryptoConfig>(&quote)?;
        let fmspc = hex::encode(&fmspc).to_ascii_uppercase();
        let ca = intel::quote_ca_with::<RustCryptoConfig>(&quote)?.as_id_str();
        Ok(Self { fmspc, ca })
    }
}

/// A PCS response with a signed JSON body, `tcbInfo` or `enclaveIdentity`.
/// Intel signs the body's exact bytes, so it stays raw.
#[derive(Deserialize)]
struct SignedJson<'a> {
    #[serde(rename = "tcbInfo", alias = "enclaveIdentity", borrow)]
    body: &'a RawValue,
    /// Hex.
    signature: String,
}

/// Fetches the collateral for `td_quote` from the PCS at `pcs_url`.
pub async fn fetch_collateral(
    client: &reqwest::Client,
    pcs_url: &str,
    td_quote: &[u8],
) -> anyhow::Result<QuoteCollateralV3> {
    let key = CollateralKey::of_quote(td_quote)?;
    fetch_collateral_for(client, pcs_url, INTEL_ROOT_CA_CRL_URL, &key).await
}

/// Fetches the collateral for quotes of `key` from the PCS at `pcs_url`,
/// with the root CA's CRL from `root_ca_crl_url`.
pub async fn fetch_collateral_for(
    client: &reqwest::Client,
    pcs_url: &str,
    root_ca_crl_url: &str,
    key: &CollateralKey,
) -> anyhow::Result<QuoteCollateralV3> {
    let CollateralKey { fmspc, ca } = key;
    let base = pcs_url.trim_end_matches('/');
    let pck_crl_url =
        format!("{base}/sgx/certification/v4/pckcrl?ca={ca}&encoding=der");
    let tcb_info_url = format!("{base}/tdx/certification/v4/tcb?fmspc={fmspc}");
    let qe_identity_url = format!("{base}/tdx/certification/v4/qe/identity");

    // All four at once: they don't depend on each other.
    let (
        (pck_crl, pck_crl_issuer_chain),
        (tcb_info, tcb_info_issuer_chain),
        (qe_identity, qe_identity_issuer_chain),
        root_ca_crl,
    ) = tokio::try_join!(
        get_signed(client, &pck_crl_url, &["SGX-PCK-CRL-Issuer-Chain"]),
        get_signed(
            client,
            &tcb_info_url,
            &["TCB-Info-Issuer-Chain", "SGX-TCB-Info-Issuer-Chain"],
        ),
        get_signed(
            client,
            &qe_identity_url,
            &["SGX-Enclave-Identity-Issuer-Chain"],
        ),
        async {
            let response = get(client, root_ca_crl_url).await?;
            let crl = response.bytes().await;
            anyhow::Ok(crl.context("Couldn't read the root CA CRL")?.to_vec())
        },
    )?;

    let tcb_info = serde_json::from_slice::<SignedJson>(&tcb_info)
        .context("Bad TCB info")?;
    let qe_identity = serde_json::from_slice::<SignedJson>(&qe_identity)
        .context("Bad QE identity")?;
    Ok(QuoteCollateralV3 {
        pck_crl_issuer_chain,
        root_ca_crl,
        pck_crl,
        tcb_info_issuer_chain,
        tcb_info: tcb_info.body.get().to_owned(),
        tcb_info_signature: hex::decode(&tcb_info.signature)
            .context("Bad TCB info signature")?,
        qe_identity_issuer_chain,
        qe_identity: qe_identity.body.get().to_owned(),
        qe_identity_signature: hex::decode(&qe_identity.signature)
            .context("Bad QE identity signature")?,
        pck_certificate_chain: None,
    })
}

/// When `collateral` expires, as verifiers refuse it from then on: the
/// earliest next update of its TCB info, its QE identity and its two CRLs.
pub fn expiry(collateral: &QuoteCollateralV3) -> anyhow::Result<SystemTime> {
    let tcb_info = json_next_update(&collateral.tcb_info);
    let qe_identity = json_next_update(&collateral.qe_identity);
    let pck_crl = crl_next_update(&collateral.pck_crl);
    let root_ca_crl = crl_next_update(&collateral.root_ca_crl);
    Ok(tcb_info
        .context("Bad TCB info")?
        .min(qe_identity.context("Bad QE identity")?)
        .min(pck_crl.context("Bad PCK CRL")?)
        .min(root_ca_crl.context("Bad root CA CRL")?))
}

/// The `nextUpdate` of TCB info or a QE identity.
fn json_next_update(json: &str) -> anyhow::Result<SystemTime> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Dated<'a> {
        next_update: &'a str,
    }
    let Dated { next_update } = serde_json::from_str(json)?;
    Ok(chrono::DateTime::parse_from_rfc3339(next_update)?.into())
}

/// The `nextUpdate` of a DER CRL.
fn crl_next_update(der: &[u8]) -> anyhow::Result<SystemTime> {
    let crl = CertificateList::<Rfc5280>::from_der(der)?;
    let next_update = crl.tbs_cert_list.next_update.context("No nextUpdate")?;
    Ok(UNIX_EPOCH + next_update.to_unix_duration())
}

/// GETs `url`; returns the body and the PEM issuer chain from the first of
/// `chain_headers` present.
async fn get_signed(
    client: &reqwest::Client,
    url: &str,
    chain_headers: &[&str],
) -> anyhow::Result<(Vec<u8>, String)> {
    let response = get(client, url).await?;
    let encoded = chain_headers
        .iter()
        .find_map(|name| response.headers().get(*name))
        .ok_or_else(|| anyhow!("GET {url}: no {}", chain_headers[0]))?
        .to_str()
        .context("Issuer chain header is not ASCII")?;
    let chain = percent_decode_str(encoded)
        .decode_utf8()
        .context("Issuer chain is not UTF-8")?
        .into_owned();
    let body = response
        .bytes()
        .await
        .with_context(|| format!("GET {url}"))?;
    Ok((body.to_vec(), chain))
}

async fn get(
    client: &reqwest::Client,
    url: &str,
) -> anyhow::Result<reqwest::Response> {
    let response = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("GET {url}"))?;
    let status = response.status();
    ensure!(status.is_success(), "GET {url}: {status}");
    Ok(response)
}

#[cfg(test)]
mod test {
    use std::time::Duration;

    use serde_json::Value;

    use super::*;
    use crate::test_utils::*;

    /// TCB info or a QE identity, `json`, due at `next_update`.
    fn due(json: &str, next_update: Value) -> String {
        let mut json = serde_json::from_str::<Value>(json).unwrap();
        json["nextUpdate"] = next_update;
        json.to_string()
    }

    #[test]
    fn alike_quotes_share_a_key() {
        let key = CollateralKey {
            fmspc: "90C06F000000".to_owned(),
            ca: "platform",
        };
        for raw in [AZURE_1_QUOTE, AZURE_2_QUOTE] {
            assert_eq!(CollateralKey::of_quote(raw).unwrap(), key);
        }
    }

    /// The earliest next update of the four, whichever it is.
    #[test]
    fn collateral_expires_at_its_earliest_next_update() {
        // The PCK CRL's, 2026-12-07T03:47:26Z; the others' are later.
        let collateral = azure_collateral();
        let pck_crl = UNIX_EPOCH + Duration::from_secs(1_796_615_246);
        assert_eq!(expiry(&collateral).unwrap(), pck_crl);

        let sooner = UNIX_EPOCH + Duration::from_secs(1_796_083_200);
        let sooner_json = Value::from("2026-12-01T00:00:00Z");
        let tcb_info = QuoteCollateralV3 {
            tcb_info: due(&collateral.tcb_info, sooner_json.clone()),
            ..collateral.clone()
        };
        let qe_identity = QuoteCollateralV3 {
            qe_identity: due(&collateral.qe_identity, sooner_json),
            ..collateral
        };
        for collateral in [tcb_info, qe_identity] {
            assert_eq!(expiry(&collateral).unwrap(), sooner);
        }
    }

    #[test]
    fn unreadable_dates_have_no_expiry() {
        let collateral = azure_collateral();
        let undated = QuoteCollateralV3 {
            qe_identity: due(&collateral.qe_identity, Value::Null),
            ..collateral.clone()
        };
        let misdated = QuoteCollateralV3 {
            tcb_info: due(&collateral.tcb_info, "soon".into()),
            ..collateral.clone()
        };
        let bad_crl = QuoteCollateralV3 {
            root_ca_crl: b"not a CRL".to_vec(),
            ..collateral
        };
        for collateral in [undated, misdated, bad_crl] {
            expiry(&collateral).unwrap_err();
        }
    }
}
