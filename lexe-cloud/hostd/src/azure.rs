//! Evidence from an Azure CVM, whose OS identity lives in the paravisor's
//! vTPM. The TD quote, HCL report and AK certificate chain are fixed for a
//! boot, so they are fetched once; each document gets a fresh TPM quote.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, ensure};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use der::{Decode, Encode};
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::hcl::HclReport;
use lexe_cloud_core::{
    admission::{MODE_PCR, WAKE_PCR},
    attest::AzureCvmEvidence,
    measure::Sha256Digest,
    role::ROLE_PCR,
};
use lexe_sha256::sha256;
use serde::{Deserialize, Serialize};
use x509_cert::Certificate;

use crate::tpm;

pub struct AzureCvm {
    /// The vendored Azure vTPM CA certificates: the AK certificate's
    /// intermediates and root.
    ca_bundle: Vec<Certificate>,
    boot: tokio::sync::OnceCell<BootEvidence>,
    imds: reqwest::Client,
    /// The VM's data disks as IMDS last listed them, and when.
    data_disks: tokio::sync::Mutex<Option<(Instant, Arc<StorageProfile>)>>,
    /// Serializes TPM quotes and the admission registers' commands, so that
    /// requests queue rather than load the vTPM, and no quote reads the
    /// register as it changes.
    tpm_lock: tokio::sync::Mutex<()>,
}

/// The evidence that is fixed for a boot.
struct BootEvidence {
    td_quote: Vec<u8>,
    hcl_report: Vec<u8>,
    ak_cert_chain: Vec<Vec<u8>>,
}

impl AzureCvm {
    /// The vTPM NV index holding the HCL report.
    const HCL_REPORT_NV_INDEX: u32 = 0x0140_0001;
    /// The vTPM NV index holding the AK certificate, zero-padded to 4096
    /// bytes.
    const AK_CERT_NV_INDEX: u32 = 0x01c1_01d0;
    /// The persistent handle of the vTPM's attestation key (AK).
    const AK_HANDLE: u32 = 0x8100_0003;
    /// The PCRs every quote covers, ascending: the OS identity's
    /// (`AzureCvmMeasurements::PCRS`) and all three admission registers.
    const QUOTED_PCRS: [u8; 6] = [4, ROLE_PCR, 9, 11, WAKE_PCR, MODE_PCR];

    /// IMDS exchanges a TD report for a TD quote from the host's quoting
    /// enclave.
    const IMDS_TD_QUOTE_URL: &str = "http://169.254.169.254/acc/tdquote";
    /// The user data the VM was created with, base64.
    const IMDS_USER_DATA_URL: &str = "http://169.254.169.254/metadata/\
        instance/compute/userData?api-version=2021-01-01&format=text";
    /// The VM's disks, its data disks with their names and LUNs among them.
    const IMDS_STORAGE_PROFILE_URL: &str = "http://169.254.169.254/metadata/\
        instance/compute/storageProfile?api-version=2021-02-01";
    const IMDS_TIMEOUT: Duration = Duration::from_secs(30);
    /// How long one listing of the VM's data disks serves every caller:
    /// however often the containers waiting for their disks look, hostd stays
    /// well under IMDS's limit of 5 requests a second.
    const DATA_DISKS_TTL: Duration = Duration::from_secs(2);

    /// `ca_bundle_pem`: the Azure vTPM root and intermediates.
    pub fn new(ca_bundle_pem: &[u8]) -> anyhow::Result<Self> {
        let ca_bundle = Certificate::load_pem_chain(ca_bundle_pem)
            .context("Malformed Azure vTPM CA bundle")?;
        ensure!(!ca_bundle.is_empty(), "Empty Azure vTPM CA bundle");
        let imds = reqwest::Client::builder()
            .no_proxy()
            .timeout(Self::IMDS_TIMEOUT)
            .build()
            .context("Failed to build the IMDS client")?;
        Ok(Self {
            ca_bundle,
            boot: tokio::sync::OnceCell::new(),
            imds,
            data_disks: tokio::sync::Mutex::new(None),
            tpm_lock: tokio::sync::Mutex::new(()),
        })
    }

    /// The evidence for a document whose TPM quote signs `qualifying_data`.
    pub async fn evidence(
        &self,
        qualifying_data: &[u8; 32],
    ) -> anyhow::Result<AzureCvmEvidence> {
        let boot = self.boot_evidence().await?;
        let tpm_quote = {
            let _locked_tpm = self.tpm_lock.lock().await;
            let pcrs = &Self::QUOTED_PCRS;
            tpm::quote(Self::AK_HANDLE, pcrs, qualifying_data)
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

    pub async fn read_register(
        &self,
        index: u8,
    ) -> anyhow::Result<Sha256Digest> {
        let _locked_tpm = self.tpm_lock.lock().await;
        tpm::pcr_read(index).await
    }

    pub async fn extend_register(
        &self,
        index: u8,
        digest: &Sha256Digest,
    ) -> anyhow::Result<()> {
        let _locked_tpm = self.tpm_lock.lock().await;
        tpm::pcr_extend(index, digest).await
    }

    /// The user data the VM was created with, in which the control plane
    /// puts its bearer token. `None` if it is empty.
    pub async fn user_data(&self) -> anyhow::Result<Option<String>> {
        let user_data = self
            .imds
            .get(Self::IMDS_USER_DATA_URL)
            .header("Metadata", "true")
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        let user_data = STANDARD
            .decode(user_data.trim())
            .context("User data is not base64")?;
        let user_data =
            String::from_utf8(user_data).context("User data is not UTF-8")?;
        let user_data = user_data.trim();
        Ok((!user_data.is_empty()).then(|| user_data.to_owned()))
    }

    /// The LUN of the data disk attached under `name`, if one is, as Azure
    /// lists the VM's data disks. Azure's names are case-insensitive.
    pub async fn data_disk_lun(
        &self,
        name: &str,
    ) -> anyhow::Result<Option<u32>> {
        // Callers within the TTL share a listing, and wait for the one being
        // fetched.
        let mut listed = self.data_disks.lock().await;
        let profile = match &*listed {
            Some((at, profile)) if at.elapsed() < Self::DATA_DISKS_TTL =>
                profile.clone(),
            _ => {
                let profile = Arc::new(self.imds_storage_profile().await?);
                *listed = Some((Instant::now(), profile.clone()));
                profile
            }
        };
        profile.lun(name)
    }

    async fn imds_storage_profile(&self) -> anyhow::Result<StorageProfile> {
        let profile = self
            .imds
            .get(Self::IMDS_STORAGE_PROFILE_URL)
            .header("Metadata", "true")
            .send()
            .await?
            .error_for_status()?
            .json::<StorageProfile>()
            .await?;
        Ok(profile)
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
        // The HCL report as the NV index holds it, zero padding included,
        // which verifiers ignore.
        let hcl_report = tpm::nv_read(Self::HCL_REPORT_NV_INDEX)
            .await
            .context("Failed to read the HCL report")?;
        let hcl =
            HclReport::parse(&hcl_report).context("Malformed HCL report")?;
        let claims_hash = sha256::digest(hcl.runtime_claims);
        ensure!(
            hcl.report_data()[..32] == *claims_hash.as_slice(),
            "The TD report does not bind the runtime claims"
        );
        let td_quote = self
            .imds_td_quote(hcl.td_report)
            .await
            .context("Failed to get the TD quote from IMDS")?;

        let ak_cert = tpm::nv_read(Self::AK_CERT_NV_INDEX)
            .await
            .context("Failed to read the AK certificate")?;
        let ak_cert_chain = ak_cert_chain(&ak_cert, &self.ca_bundle)
            .context("Failed to chain the AK certificate")?;

        tracing::info!("Fetched the boot's evidence");
        Ok(BootEvidence {
            td_quote,
            hcl_report,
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
            .post(Self::IMDS_TD_QUOTE_URL)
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

/// The instance metadata service's `storageProfile`, as far as hostd reads
/// it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StorageProfile {
    data_disks: Vec<ImdsDataDisk>,
}

/// A data disk as the instance metadata service lists it, its numbers as
/// strings.
#[derive(Deserialize)]
struct ImdsDataDisk {
    name: String,
    lun: String,
}

impl StorageProfile {
    fn lun(&self, name: &str) -> anyhow::Result<Option<u32>> {
        self.data_disks
            .iter()
            .find(|disk| disk.name.eq_ignore_ascii_case(name))
            .map(|disk| {
                let lun = &disk.lun;
                lun.parse().with_context(|| format!("Malformed LUN {lun}"))
            })
            .transpose()
    }
}

/// The DER AK certificate chain, leaf first, up to and excluding the root.
/// The NV index pads the leaf with zeros, so the leaf is the certificate at
/// the start of `ak_cert_nv`. Each next certificate is the one in
/// `ca_bundle` whose subject is the previous one's issuer, until that one is
/// self-issued.
fn ak_cert_chain(
    ak_cert_nv: &[u8],
    ca_bundle: &[Certificate],
) -> anyhow::Result<Vec<Vec<u8>>> {
    let (leaf, padding) = Certificate::from_der_partial(ak_cert_nv)
        .context("Malformed AK certificate")?;
    let leaf_der = &ak_cert_nv[..ak_cert_nv.len() - padding.len()];

    let mut chain = vec![leaf_der.to_vec()];
    let mut cert = &leaf;
    loop {
        let issuer = cert.tbs_certificate().issuer();
        let parent = ca_bundle
            .iter()
            .find(|ca| ca.tbs_certificate().subject() == issuer)
            .context("The CA bundle lacks an issuer")?;
        let parent_tbs = parent.tbs_certificate();
        if parent_tbs.issuer() == parent_tbs.subject() {
            return Ok(chain);
        }
        ensure!(chain.len() < ca_bundle.len(), "Issuer loop");
        chain.push(parent.to_der().context("Failed to encode a CA")?);
        cert = parent;
    }
}

#[cfg(test)]
mod test {
    use lexe_cloud_core::measure::AzureCvmMeasurements;

    use super::*;

    const HCL_REPORT: &[u8] =
        include_bytes!("../tests/fixtures/azure-hcl-report.bin");
    const AK_CERT: &[u8] =
        include_bytes!("../tests/fixtures/azure-ak-cert.der");
    const CA_BUNDLE_PEM: &[u8] = include_bytes!("../azure-vtpm-ca.pem");

    /// A data disk's LUN, by its name, from the shape IMDS serves.
    #[test]
    fn finds_data_disk_luns_by_name() {
        let profile = serde_json::json!({
            "dataDisks": [
                {
                    "caching": "None",
                    "createOption": "Attach",
                    "diskSizeGB": "32",
                    "lun": "0",
                    "managedDisk": { "id": "/subscriptions/x/disks/other" },
                    "name": "other",
                },
                {
                    "lun": "2",
                    "name": "Lexe-Cloud-Disk-AB",
                },
            ],
            "osDisk": { "name": "lexe-cloud-x-os" },
        });
        let profile =
            serde_json::from_value::<StorageProfile>(profile).unwrap();
        assert_eq!(profile.lun("lexe-cloud-disk-ab").unwrap(), Some(2));
        assert_eq!(profile.lun("lexe-cloud-x-os").unwrap(), None);

        let bad =
            serde_json::json!({ "dataDisks": [{ "lun": "x", "name": "a" }] });
        let bad = serde_json::from_value::<StorageProfile>(bad).unwrap();
        bad.lun("a").unwrap_err();
    }

    /// A quote covers the OS identity and admission registers, ascending, as
    /// `tpm2_quote` takes them.
    #[test]
    fn quotes_cover_the_os_and_the_role() {
        let mut pcrs = AzureCvmMeasurements::PCRS.to_vec();
        pcrs.extend([ROLE_PCR, MODE_PCR, WAKE_PCR]);
        pcrs.sort();
        assert_eq!(pcrs, AzureCvm::QUOTED_PCRS);
    }

    #[test]
    fn hcl_report_binds_its_claims() {
        let hcl = HclReport::parse(HCL_REPORT).unwrap();
        let claims_hash = sha256::digest(hcl.runtime_claims);
        assert_eq!(hcl.report_data()[..32], *claims_hash.as_slice());
        // The TD report starts with its own type: 0x81 is TDX.
        assert_eq!(hcl.td_report[0], 0x81);
    }

    #[test]
    fn chains_ak_cert_to_below_the_root() {
        let azure = AzureCvm::new(CA_BUNDLE_PEM).unwrap();
        // The bundle: the root, "Azure Cloud Virtual TPM CA 2025", and its
        // westus issuing CA "Azure Cloud Virtual TPM CA - 25".
        let [root, ca_2025, ca_25] = azure.ca_bundle.as_slice() else {
            panic!("bundle has {} certificates", azure.ca_bundle.len());
        };
        let [ca_2025_der, ca_25_der] =
            [ca_2025, ca_25].map(|cert| cert.to_der().unwrap());

        // The NV index pads the certificate with zeros.
        let mut nv = AK_CERT.to_vec();
        nv.resize(4096, 0);
        let chain = ak_cert_chain(&nv, &azure.ca_bundle).unwrap();
        assert_eq!(chain, [AK_CERT, &ca_25_der, &ca_2025_der]);

        // Without the issuing CA there is no chain.
        let bundle = [root.clone(), ca_2025.clone()];
        ak_cert_chain(AK_CERT, &bundle).unwrap_err();
    }
}
