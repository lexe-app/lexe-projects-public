//! Fetches a TD quote's collateral from Intel's Provisioning Certification
//! Service, or a PCCS that serves the same v4 API.
//!
//! Intel PCS sends no CORS headers, so browsers can't use this; the web
//! client needs the collateral stapled or proxied.

use anyhow::{Context, anyhow, ensure};
use dcap_qvl::{
    QuoteCollateralV3, configs::RustCryptoConfig, intel, quote::Quote,
};
use lexe_hex::hex;
use percent_encoding::percent_decode_str;
use serde::Deserialize;
use serde_json::value::RawValue;

pub const INTEL_PCS_URL: &str = "https://api.trustedservices.intel.com";

/// The CRL distribution point of the Intel SGX Root CA.
const INTEL_ROOT_CA_CRL_URL: &str =
    "https://certificates.trustedservices.intel.com/IntelSGXRootCA.der";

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
    let quote = Quote::parse(td_quote).context("Bad TD quote")?;
    let fmspc = intel::quote_fmspc_with::<RustCryptoConfig>(&quote)?;
    let fmspc = hex::encode(&fmspc).to_ascii_uppercase();
    let ca = intel::quote_ca_with::<RustCryptoConfig>(&quote)?.as_id_str();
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
            let response = get(client, INTEL_ROOT_CA_CRL_URL).await?;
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
