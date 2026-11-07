//! The client of a lexe.cloud host. [`HostClient::connect`] proves what the
//! host runs before anything is sent to it:
//!
//! 1. `GET /attest` with a fresh nonce, over TLS that accepts any certificate
//!    but records the one the host presented.
//! 2. Verify the document against the caller's policy, for that nonce and
//!    certificate.
//! 3. Talk to the host only over TLS pinned to that certificate, whose key the
//!    attested host made and keeps in memory.
//!
//! The hostd API itself is `lexe_cloud_core::hostd_api`.

use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::{Context, anyhow};
use dcap_qvl::QuoteCollateralV3;
use lexe_cloud_attest::{Verified, fetch};
use lexe_cloud_core::{
    attest::{AttestationDoc, Nonce},
    hostd_api::{
        Empty, ErrorResponse, LoadReport, ProvisionRequest, TenantStatus,
    },
    ids::TenantId,
    release::VmPolicy,
};
use lexe_crypto::rng::{RngExt, SysRng};
use serde::de::DeserializeOwned;

use crate::tls::{PinnedVerifier, RecordingVerifier};

pub mod tls;

/// How long one request may take. Provisioning a new data disk formats it
/// and boots a container.
const TIMEOUT: Duration = Duration::from_secs(120);

/// A host whose attestation verified, over TLS pinned to the attested
/// certificate.
pub struct HostClient {
    client: reqwest::Client,
    /// hostd's base URL, without a trailing slash.
    url: String,
    verified: Verified,
}

/// Where the Intel collateral for the host's TD quote comes from.
// One per connection, so its size doesn't matter.
#[allow(clippy::large_enum_variant)]
pub enum Collateral {
    /// Intel PCS, or a PCCS that serves the same API.
    Fetch { pccs_url: String },
    /// Fetched before, e.g. by `lexe-cloud-attest fetch-collateral`.
    Given(QuoteCollateralV3),
}

impl HostClient {
    /// Verifies the host at `url` (`https://<host>:7443`) against `policy`.
    pub async fn connect(
        url: &str,
        policy: &VmPolicy,
        collateral: Collateral,
    ) -> anyhow::Result<Self> {
        let url = url.trim_end_matches('/').to_owned();

        // The document, over TLS that records the host's certificate.
        let nonce = Nonce::new(SysRng::new().gen_bytes());
        let recorder = Arc::new(RecordingVerifier::default());
        let request = build_client(recorder.clone())?
            .get(format!("{url}/attest"))
            .query(&[("nonce", nonce.to_string())]);
        let doc = send::<AttestationDoc>(request)
            .await
            .context("Failed to fetch the attestation document")?;
        let tls_cert = recorder
            .presented()
            .map(|cert| tls::cert_hash(&cert))
            .context("The host presented no certificate")?;

        let collateral = match collateral {
            Collateral::Fetch { pccs_url } => {
                let client = reqwest::Client::builder()
                    .timeout(TIMEOUT)
                    .build()
                    .context("Failed to build the PCS client")?;
                fetch::fetch_collateral(
                    &client,
                    &pccs_url,
                    doc.evidence.td_quote(),
                )
                .await
                .context("Failed to fetch collateral")?
            }
            Collateral::Given(collateral) => collateral,
        };
        let verified = lexe_cloud_attest::verify(
            &doc,
            &nonce,
            &tls_cert,
            policy,
            &collateral,
            SystemTime::now(),
        )
        .context("The host failed attestation")?;

        let client = build_client(Arc::new(PinnedVerifier::new(tls_cert)))?;
        Ok(Self {
            client,
            url,
            verified,
        })
    }

    /// What the host proved about itself.
    pub fn verified(&self) -> &Verified {
        &self.verified
    }

    /// Starts a tenant, or returns it if it runs already.
    pub async fn provision(
        &self,
        request: &ProvisionRequest,
    ) -> anyhow::Result<TenantStatus> {
        let url = format!("{}/provision", self.url);
        send(self.client.post(url).json(request)).await
    }

    /// Every tenant on the host, with the host's control-plane bearer token.
    pub async fn tenants(
        &self,
        control_token: &str,
    ) -> anyhow::Result<Vec<TenantStatus>> {
        let url = format!("{}/tenants", self.url);
        send(self.client.get(url).bearer_auth(control_token)).await
    }

    /// What the host and its tenants use, with the host's control-plane
    /// bearer token.
    pub async fn load(
        &self,
        control_token: &str,
    ) -> anyhow::Result<LoadReport> {
        let url = format!("{}/load", self.url);
        send(self.client.get(url).bearer_auth(control_token)).await
    }

    /// Stops a tenant and closes its volumes, with the host's control-plane
    /// bearer token.
    pub async fn sleep(
        &self,
        tenant_id: &TenantId,
        control_token: &str,
    ) -> anyhow::Result<()> {
        let url = format!("{}/tenants/{tenant_id}/sleep", self.url);
        let request = self.client.post(url).bearer_auth(control_token);
        send::<Empty>(request).await.map(|Empty {}| ())
    }
}

fn build_client(
    verifier: Arc<dyn rustls::client::danger::ServerCertVerifier>,
) -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .use_preconfigured_tls(tls::client_config(verifier))
        .https_only(true)
        .timeout(TIMEOUT)
        .build()
        .context("Failed to build the hostd client")
}

/// Sends `request` and parses the response, or hostd's error.
async fn send<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> anyhow::Result<T> {
    let response = request.send().await?;
    let status = response.status();
    if status.is_success() {
        return response.json::<T>().await.context("Malformed response");
    }
    let error = match response.json::<ErrorResponse>().await {
        Ok(ErrorResponse { error }) => error,
        Err(_) => "no error message".to_owned(),
    };
    Err(anyhow!("{status}: {error}"))
}
