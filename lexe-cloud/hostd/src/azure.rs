//! Evidence from an Azure CVM, whose OS identity lives in the paravisor's
//! vTPM. The TD quote, HCL report and AK certificate chain are fixed for a
//! boot, so they are fetched once; each document gets a fresh TPM quote.

use std::time::Duration;

use anyhow::{Context, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lexe_cloud_core::attest::AzureCvmEvidence;
use ring::digest;
use rustls::pki_types::{CertificateDer, pem::PemObject};
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, OnceCell};

use crate::{der, tpm};

/// The vTPM NV index holding the HCL report.
const HCL_REPORT_NV_INDEX: u32 = 0x0140_0001;
/// The vTPM NV index holding the AK certificate, zero-padded to 4096 bytes.
const AK_CERT_NV_INDEX: u32 = 0x01c1_01d0;
/// The persistent handle of the vTPM's attestation key (AK).
const AK_HANDLE: u32 = 0x8100_0003;
/// The PCRs that identify the OS, ascending. See
/// [`lexe_cloud_core::measure::AzureCvmMeasurements`].
pub const QUOTE_PCRS: [u8; 3] = [4, 9, 11];

/// IMDS exchanges a TD report for a TD quote from the host's quoting
/// enclave.
const IMDS_TD_QUOTE_URL: &str = "http://169.254.169.254/acc/tdquote";
const IMDS_TIMEOUT: Duration = Duration::from_secs(30);

pub struct AzureCvm {
    /// The vendored Azure vTPM CA certificates, DER: the AK certificate's
    /// intermediates and root.
    ca_bundle: Vec<Vec<u8>>,
    boot: OnceCell<BootEvidence>,
    imds: reqwest::Client,
    /// Serializes TPM quotes, so requests queue rather than load the vTPM.
    quote_lock: Mutex<()>,
}

/// The evidence that is fixed for a boot.
struct BootEvidence {
    td_quote: Vec<u8>,
    hcl_report: Vec<u8>,
    ak_cert_chain: Vec<Vec<u8>>,
}

impl AzureCvm {
    /// `ca_bundle_pem`: the Azure vTPM root and intermediates.
    pub fn new(ca_bundle_pem: &[u8]) -> anyhow::Result<Self> {
        let ca_bundle = CertificateDer::pem_slice_iter(ca_bundle_pem)
            .map(|cert| cert.map(|cert| cert.to_vec()))
            .collect::<Result<Vec<_>, _>>()
            .context("Malformed Azure vTPM CA bundle")?;
        ensure!(!ca_bundle.is_empty(), "Empty Azure vTPM CA bundle");
        let imds = reqwest::Client::builder()
            .no_proxy()
            .timeout(IMDS_TIMEOUT)
            .build()
            .context("Failed to build the IMDS client")?;
        Ok(Self {
            ca_bundle,
            boot: OnceCell::new(),
            imds,
            quote_lock: Mutex::new(()),
        })
    }

    /// The evidence for a document whose TPM quote signs `qualifying_data`.
    pub async fn evidence(
        &self,
        qualifying_data: &[u8; 32],
    ) -> anyhow::Result<AzureCvmEvidence> {
        let boot = self.boot_evidence().await?;
        let tpm_quote = {
            let _lock = self.quote_lock.lock().await;
            tpm::quote(AK_HANDLE, &QUOTE_PCRS, qualifying_data)
                .await
                .context("TPM quote failed")?
        };
        Ok(AzureCvmEvidence {
            td_quote: boot.td_quote.clone(),
            hcl_report: boot.hcl_report.clone(),
            ak_cert_chain: boot.ak_cert_chain.clone(),
            tpm_quote,
        })
    }

    /// Fetches the boot's evidence ahead of the first document.
    pub async fn prefetch(&self) -> anyhow::Result<()> {
        self.boot_evidence().await.map(|_| ())
    }

    /// Fetches the boot's evidence on first use, and again on the next use
    /// if that failed.
    async fn boot_evidence(&self) -> anyhow::Result<&BootEvidence> {
        self.boot
            .get_or_try_init(|| self.fetch_boot_evidence())
            .await
    }

    async fn fetch_boot_evidence(&self) -> anyhow::Result<BootEvidence> {
        let hcl_report = tpm::nv_read(HCL_REPORT_NV_INDEX)
            .await
            .context("Failed to read the HCL report")?;
        let hcl_report =
            HclReport::parse(&hcl_report).context("Malformed HCL report")?;
        let td_quote = self
            .imds_td_quote(hcl_report.td_report)
            .await
            .context("Failed to get the TD quote from IMDS")?;

        let ak_cert = tpm::nv_read(AK_CERT_NV_INDEX)
            .await
            .context("Failed to read the AK certificate")?;
        let ak_cert =
            der::first_element(&ak_cert).context("Malformed AK certificate")?;
        let ak_cert_chain = ak_cert_chain(ak_cert, &self.ca_bundle)
            .context("Failed to chain the AK certificate")?;

        tracing::info!("Fetched the boot's evidence");
        Ok(BootEvidence {
            td_quote,
            hcl_report: hcl_report.bytes.to_vec(),
            ak_cert_chain,
        })
    }

    /// Exchanges a TD report for a TD quote at IMDS.
    async fn imds_td_quote(&self, td_report: &[u8]) -> anyhow::Result<Vec<u8>> {
        #[derive(Serialize)]
        struct Request {
            report: String,
        }
        #[derive(Deserialize)]
        struct Response {
            quote: String,
        }

        let request = Request {
            report: URL_SAFE_NO_PAD.encode(td_report),
        };
        let response = self
            .imds
            .post(IMDS_TD_QUOTE_URL)
            .header("Metadata", "true")
            .json(&request)
            .send()
            .await?
            .error_for_status()?
            .json::<Response>()
            .await?;
        URL_SAFE_NO_PAD
            .decode(response.quote.trim_end_matches('='))
            .context("TD quote is not base64url")
    }
}

/// The paravisor's HCL report: a 32-byte header, a hardware report area
/// sized for an SEV-SNP report whose first 1024 bytes are the TD report,
/// then a 20-byte runtime data header and the runtime claims, a JSON object
/// whose SHA-256 is the first half of the TD report's `REPORT_DATA`. The
/// claims carry the AK's public key as `HCLAkPub`.
#[derive(Debug)]
struct HclReport<'a> {
    /// The report without the NV index's padding.
    bytes: &'a [u8],
    td_report: &'a [u8],
}

impl<'a> HclReport<'a> {
    const MAGIC: &'static [u8] = b"HCLA";
    const HEADER_LEN: usize = 32;
    const HW_REPORT_LEN: usize = 1184;
    const TD_REPORT_LEN: usize = 1024;
    /// Where `REPORT_DATA` sits in a TD report.
    const REPORT_DATA_OFFSET: usize = 128;
    /// Where the runtime data header starts.
    const RUNTIME_DATA_OFFSET: usize = Self::HEADER_LEN + Self::HW_REPORT_LEN;
    const RUNTIME_DATA_HEADER_LEN: usize = 20;
    /// `report_type` and `report_data_hash_type` in the runtime data header.
    const REPORT_TYPE_TDX: u32 = 4;
    const HASH_TYPE_SHA256: u32 = 1;

    /// Parses an HCL report from the contents of its NV index, and checks
    /// that the runtime claims are the ones the TD report binds.
    fn parse(nv: &'a [u8]) -> anyhow::Result<Self> {
        ensure!(nv.starts_with(Self::MAGIC), "No HCLA magic");
        // The header's `report_size` covers the whole report.
        let report_len = read_u32_le(nv, 8)? as usize;
        let bytes = nv.get(..report_len).context("Truncated report")?;

        let runtime = Self::RUNTIME_DATA_OFFSET;
        let report_type = read_u32_le(bytes, runtime + 8)?;
        ensure!(
            report_type == Self::REPORT_TYPE_TDX,
            "Report type {report_type}, not TDX"
        );
        let hash_type = read_u32_le(bytes, runtime + 12)?;
        ensure!(
            hash_type == Self::HASH_TYPE_SHA256,
            "Report data hash type {hash_type}, not SHA-256"
        );
        let claims_len = read_u32_le(bytes, runtime + 16)? as usize;
        let claims_start = runtime + Self::RUNTIME_DATA_HEADER_LEN;
        let runtime_claims = bytes
            .get(claims_start..claims_start + claims_len)
            .context("Truncated runtime claims")?;

        // In bounds: the runtime data header, read above, comes after it.
        let td_report =
            &bytes[Self::HEADER_LEN..Self::HEADER_LEN + Self::TD_REPORT_LEN];
        let report_data = &td_report[Self::REPORT_DATA_OFFSET..][..32];
        let claims_hash = digest::digest(&digest::SHA256, runtime_claims);
        ensure!(
            report_data == claims_hash.as_ref(),
            "The TD report does not bind the runtime claims"
        );

        Ok(Self { bytes, td_report })
    }
}

/// The AK certificate's chain, leaf first, up to and excluding the root:
/// each next certificate is the one in `ca_bundle` whose subject is the
/// previous one's issuer, until that one is self-issued.
fn ak_cert_chain(
    leaf: &[u8],
    ca_bundle: &[Vec<u8>],
) -> anyhow::Result<Vec<Vec<u8>>> {
    fn names(cert: &[u8]) -> anyhow::Result<(&[u8], &[u8])> {
        der::issuer_and_subject(cert).context("Malformed certificate")
    }
    let mut chain = vec![leaf.to_vec()];
    loop {
        let (issuer, _) = names(chain.last().expect("never empty"))?;
        let parent = ca_bundle
            .iter()
            .find(|ca| names(ca).is_ok_and(|(_, subject)| subject == issuer))
            .context("The CA bundle lacks an issuer")?;
        let (parent_issuer, parent_subject) = names(parent)?;
        if parent_issuer == parent_subject {
            return Ok(chain);
        }
        ensure!(chain.len() < ca_bundle.len(), "Issuer loop");
        chain.push(parent.clone());
    }
}

fn read_u32_le(bytes: &[u8], offset: usize) -> anyhow::Result<u32> {
    let le = bytes.get(offset..offset + 4).context("Truncated report")?;
    Ok(u32::from_le_bytes(le.try_into().expect("4 bytes")))
}

#[cfg(test)]
mod test {
    use super::*;

    const HCL_REPORT: &[u8] =
        include_bytes!("../tests/fixtures/azure-hcl-report.bin");
    const AK_CERT: &[u8] =
        include_bytes!("../tests/fixtures/azure-ak-cert.der");
    const CA_BUNDLE_PEM: &[u8] = include_bytes!("../azure-vtpm-ca.pem");

    #[test]
    fn parses_hcl_report() {
        let report = HclReport::parse(HCL_REPORT).unwrap();
        // The NV index is 2600 bytes; the report is 2466.
        assert_eq!(HCL_REPORT.len(), 2600);
        assert_eq!(report.bytes.len(), 2466);
        // The TD report starts with its own type: 0x81 is TDX.
        assert_eq!(report.td_report.len(), 1024);
        assert_eq!(report.td_report[0], 0x81);

        // The runtime claims run to the end of the report.
        let claims_start =
            HclReport::RUNTIME_DATA_OFFSET + HclReport::RUNTIME_DATA_HEADER_LEN;
        let claims = serde_json::from_slice::<serde_json::Value>(
            &report.bytes[claims_start..],
        )
        .unwrap();
        assert_eq!(claims["keys"][0]["kid"], "HCLAkPub");
        assert_eq!(claims["vm-configuration"]["tpm-persisted"], true);
    }

    #[test]
    fn rejects_bad_hcl_reports() {
        let mut no_magic = HCL_REPORT.to_vec();
        no_magic[0] = b'X';
        HclReport::parse(&no_magic).unwrap_err();
        HclReport::parse(&HCL_REPORT[..2000]).unwrap_err();

        // Claims that the TD report does not bind.
        let mut tampered = HCL_REPORT.to_vec();
        let claims_start =
            HclReport::RUNTIME_DATA_OFFSET + HclReport::RUNTIME_DATA_HEADER_LEN;
        tampered[claims_start] ^= 1;
        HclReport::parse(&tampered).unwrap_err();
    }

    #[test]
    fn trims_ak_cert_padding() {
        let mut nv = AK_CERT.to_vec();
        nv.resize(4096, 0);
        assert_eq!(der::first_element(&nv), Some(AK_CERT));
        assert_eq!(der::first_element(AK_CERT), Some(AK_CERT));
    }

    #[test]
    fn chains_ak_cert_to_below_the_root() {
        let azure = AzureCvm::new(CA_BUNDLE_PEM).unwrap();
        // The bundle: the root, "Azure Cloud Virtual TPM CA 2025", and its
        // westus issuing CA "Azure Cloud Virtual TPM CA - 25".
        let [root, ca_2025, ca_25] = azure.ca_bundle.as_slice() else {
            panic!("bundle has {} certificates", azure.ca_bundle.len());
        };
        let chain = ak_cert_chain(AK_CERT, &azure.ca_bundle).unwrap();
        assert_eq!(chain, [AK_CERT, ca_25, ca_2025]);

        // Without the issuing CA there is no chain.
        let bundle = [root.clone(), ca_2025.clone()];
        ak_cert_chain(AK_CERT, &bundle).unwrap_err();
    }
}
