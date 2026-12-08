//! Where the evidence in an attestation document comes from.

use std::sync::Arc;

use lexe_cloud_core::{
    attest::{AzureCvmEvidence, Evidence, TpmQuote},
    measure::{AzureCvmMeasurements, Sha256Digest},
};

use crate::{azure::AzureCvm, role::Register};

/// Every blob of fake evidence, so that it reads as fake once decoded.
pub const FAKE_EVIDENCE: &[u8] =
    b"FAKE: lexe-cloud-hostd --platform none, not evidence from a TEE";

pub enum Platform {
    AzureCvm(Arc<AzureCvm>),
    /// Development off a TEE (`--platform none`): Azure-shaped evidence made
    /// of [`FAKE_EVIDENCE`], which no verifier accepts.
    Fake,
}

impl Platform {
    /// Fetches what is fixed for the boot ahead of the first document.
    pub async fn prefetch(&self) -> anyhow::Result<()> {
        match self {
            Self::AzureCvm(azure) => azure.prefetch().await,
            Self::Fake => Ok(()),
        }
    }

    /// The register the host's role is recorded in, if it has one.
    pub fn role_register(&self) -> Option<Register> {
        match self {
            Self::AzureCvm(azure) => Some(Register::Tpm(azure.clone())),
            Self::Fake => None,
        }
    }

    /// Evidence that signs `qualifying_data`.
    pub async fn evidence(
        &self,
        qualifying_data: &[u8; 32],
    ) -> anyhow::Result<Evidence> {
        match self {
            Self::AzureCvm(azure) => azure
                .evidence(qualifying_data)
                .await
                .map(Evidence::AzureCvm),
            Self::Fake => Ok(fake_evidence()),
        }
    }
}

pub(crate) fn fake_evidence() -> Evidence {
    let pcrs = AzureCvmMeasurements::PCRS
        .into_iter()
        .map(|index| (index, Sha256Digest::new([0; 32])))
        .collect();
    Evidence::AzureCvm(AzureCvmEvidence {
        td_quote: FAKE_EVIDENCE.to_vec(),
        hcl_report: FAKE_EVIDENCE.to_vec(),
        ak_cert_chain: vec![FAKE_EVIDENCE.to_vec()],
        tpm_quote: TpmQuote {
            attest: FAKE_EVIDENCE.to_vec(),
            signature: FAKE_EVIDENCE.to_vec(),
            pcrs,
        },
    })
}
