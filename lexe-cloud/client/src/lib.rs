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
//! The hostd API itself is `lexe_cloud_core::hostd_api`, and the key service's
//! `lexe_cloud_core::key_service`.
//!
//! [`desktop::DesktopClient`] reaches an account's desktop instead, through
//! lexe.cloud's API ([`cloud::CloudClient`]) and its relay.

use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::{Context, anyhow};
use dcap_qvl::QuoteCollateralV3;
use lexe_cloud_attest::{Expect, Verified, fetch};
use lexe_cloud_core::{
    attest::{AttestationDoc, Nonce},
    hostd_api::{
        ControlToken, Empty, ErrorResponse, HostdErrorKind, LoadReport,
        ProvisionRequest, TenantStatus,
    },
    ids::TenantId,
    key_service::{
        DepositKeyRequest, DepositKeyResponse, DepositResponse, Handoffs,
        RecordsRequest, RecordsResponse, SealedDeposit,
    },
    measure::Sha256Digest,
    release::VmPolicy,
};
use lexe_crypto::rng::{RngExt, SysRng};
use secrecy::ExposeSecret;
use serde::de::DeserializeOwned;

use crate::tls::{PinnedVerifier, RecordingVerifier};

pub mod browser;
pub mod cache;
pub mod cloud;
pub mod computer;
pub mod desktop;
pub mod sealed;
pub mod service;
pub mod tls;

/// How long one request may take. Provisioning a new data disk formats it
/// and boots a container.
const TIMEOUT: Duration = Duration::from_secs(120);
/// How long connecting to a host may take. A host still booting may drop the
/// attempt rather than refuse it.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// A host whose attestation verified, over TLS pinned to the attested
/// certificate.
pub struct HostClient {
    client: reqwest::Client,
    /// hostd's base URL, without a trailing slash.
    url: String,
    verified: Verified,
    /// The nonce the host's document answered.
    nonce: Nonce,
    /// The attested certificate's key, which signs what hostd answers the
    /// key service's clients.
    host_pk: Vec<u8>,
    /// The host's VM, by its AK certificate, if its evidence names one.
    vm: Option<Sha256Digest>,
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

/// Why [`HostClient::connect`] failed.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    /// Nothing answered: the host is down or still booting.
    #[error("Failed to reach the host")]
    Unreachable(#[source] anyhow::Error),
    /// The host sheds `/attest` load: too many requests wait for its TPM.
    #[error("The host is busy")]
    Busy(#[source] anyhow::Error),
    /// The host answered, but did not pass attestation, or could not be
    /// verified.
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

impl HostClient {
    /// Verifies the host at `url` (`https://<host>:7443`) against `policy`,
    /// as a host of the role `expect` names.
    pub async fn connect(
        url: &str,
        policy: &VmPolicy,
        expect: Expect,
        collateral: Collateral,
    ) -> Result<Self, ConnectError> {
        let url = url.trim_end_matches('/').to_owned();

        // The document, over TLS that records the host's certificate.
        let nonce = Nonce::new(SysRng::new().gen_bytes());
        let recorder = Arc::new(RecordingVerifier::default());
        let response = build_client(recorder.clone())?
            .get(format!("{url}/attest"))
            .query(&[("nonce", nonce.to_string())])
            .send()
            .await
            .map_err(|e| ConnectError::Unreachable(e.into()))?;
        let doc = read::<AttestationDoc>(response)
            .await
            .map_err(fetch_failed)?;
        let cert = recorder
            .presented()
            .context("The host presented no certificate")?;
        let tls_cert = tls::cert_hash(&cert);
        let host_pk = lexe_cloud_attest::cert_key(&cert)
            .context("Malformed certificate")?;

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
            expect,
            &collateral,
            SystemTime::now(),
        )
        .context("The host failed attestation")?;

        let client = build_client(Arc::new(PinnedVerifier::new(tls_cert)))?;
        Ok(Self {
            client,
            url,
            verified,
            nonce,
            host_pk,
            vm: doc.evidence.vm(),
        })
    }

    /// What the host proved about itself.
    pub fn verified(&self) -> &Verified {
        &self.verified
    }

    /// The nonce the host's attestation document answered.
    pub fn nonce(&self) -> &Nonce {
        &self.nonce
    }

    /// The attested certificate's key, an uncompressed SEC1 P-256 point.
    pub fn host_pk(&self) -> &[u8] {
        &self.host_pk
    }

    /// The host's VM, by its AK certificate, if its evidence names one.
    pub fn vm(&self) -> Option<&Sha256Digest> {
        self.vm.as_ref()
    }

    /// Starts a tenant, or returns it if it runs already.
    pub async fn provision(
        &self,
        request: &ProvisionRequest,
    ) -> anyhow::Result<TenantStatus> {
        let url = format!("{}/provision", self.url);
        send(self.client.post(url).json(request)).await
    }

    /// A key to seal one deposit to, from the host's key service.
    pub async fn deposit_key(
        &self,
        request: &DepositKeyRequest,
    ) -> anyhow::Result<DepositKeyResponse> {
        let url = format!("{}/keys/deposit/key", self.url);
        send(self.client.post(url).json(request)).await
    }

    /// Leaves a deposit with the host's key service, or withdraws one.
    pub async fn deposit(
        &self,
        sealed: &SealedDeposit,
    ) -> anyhow::Result<DepositResponse> {
        let url = format!("{}/keys/deposit", self.url);
        send(self.client.post(url).json(sealed)).await
    }

    /// The owner's deposit and its releases, from the host's key service.
    pub async fn records(
        &self,
        request: &RecordsRequest,
    ) -> anyhow::Result<RecordsResponse> {
        let url = format!("{}/keys/records", self.url);
        send(self.client.post(url).json(request)).await
    }

    /// The handoffs that moved deposits to the host's key service, then its
    /// own, once it has handed off.
    pub async fn handoffs(&self) -> anyhow::Result<Handoffs> {
        let url = format!("{}/keys/handoffs", self.url);
        send(self.client.get(url)).await
    }

    /// Every tenant on the host, with the host's control-plane bearer token.
    pub async fn tenants(
        &self,
        control_token: &ControlToken,
    ) -> anyhow::Result<Vec<TenantStatus>> {
        let url = format!("{}/tenants", self.url);
        let token = control_token.expose_secret();
        send(self.client.get(url).bearer_auth(token)).await
    }

    /// What the host and its tenants use, with the host's control-plane
    /// bearer token.
    pub async fn load(
        &self,
        control_token: &ControlToken,
    ) -> anyhow::Result<LoadReport> {
        let url = format!("{}/load", self.url);
        let token = control_token.expose_secret();
        send(self.client.get(url).bearer_auth(token)).await
    }

    /// Makes the host a KMS host, with the host's control-plane bearer
    /// token: its TPM records the role, which its attestation then proves.
    /// An error, as a timeout, may pass if asked again; a refusal won't.
    pub async fn take_kms(
        &self,
        control_token: &ControlToken,
    ) -> anyhow::Result<TakeKms> {
        let url = format!("{}/keys/kms", self.url);
        let token = control_token.expose_secret();
        let response = self.client.post(url).bearer_auth(token).send().await?;
        let status = response.status();
        let e = match read::<Empty>(response).await {
            Ok(Empty {}) => return Ok(TakeKms::Taken),
            Err(e) => e,
        };
        let hostd_status = e.downcast_ref::<HostdError>().map(|e| e.status);
        match hostd_status {
            Some(status) if status.is_client_error() => Ok(TakeKms::Refused(e)),
            // A route the host's release lacks has no error of hostd's.
            None if status == reqwest::StatusCode::NOT_FOUND =>
                Ok(TakeKms::NoRoute),
            _ => Err(e),
        }
    }

    /// Stops a tenant and closes its volumes, with the host's control-plane
    /// bearer token.
    pub async fn sleep(
        &self,
        tenant_id: &TenantId,
        control_token: &ControlToken,
    ) -> anyhow::Result<()> {
        let url = format!("{}/tenants/{tenant_id}/sleep", self.url);
        let token = control_token.expose_secret();
        let request = self.client.post(url).bearer_auth(token);
        send::<Empty>(request).await.map(|Empty {}| ())
    }
}

/// What a host answered [`HostClient::take_kms`].
#[derive(Debug)]
pub enum TakeKms {
    /// It is a KMS host, as its TPM records.
    Taken,
    /// Its release has no `POST /keys/kms`: it predates hosts recording
    /// their role.
    NoRoute,
    /// It refused, in hostd's words, as a tenant host does.
    Refused(anyhow::Error),
}

fn build_client(
    verifier: Arc<dyn rustls::client::danger::ServerCertVerifier>,
) -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .use_preconfigured_tls(tls::client_config(verifier))
        .https_only(true)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TIMEOUT)
        .build()
        .context("Failed to build the hostd client")
}

/// Sends `request` and parses the response, or hostd's error.
async fn send<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> anyhow::Result<T> {
    read(request.send().await?).await
}

/// Parses `response`, or hostd's error, a [`HostdError`] if it has one.
async fn read<T: DeserializeOwned>(
    response: reqwest::Response,
) -> anyhow::Result<T> {
    let status = response.status();
    if status.is_success() {
        return response.json::<T>().await.context("Malformed response");
    }
    match response.json::<ErrorResponse>().await {
        Ok(error) => Err(HostdError { status, error }.into()),
        Err(_) => Err(anyhow!("{status}: no error message")),
    }
}

/// Why fetching the attestation document failed: busy if hostd shed the
/// request.
fn fetch_failed(e: anyhow::Error) -> ConnectError {
    let busy = e
        .downcast_ref::<HostdError>()
        .is_some_and(|e| e.error.code == HostdErrorKind::AtCapacity.code());
    let e = e.context("Failed to fetch the attestation document");
    if busy {
        ConnectError::Busy(e)
    } else {
        ConnectError::Failed(e)
    }
}

/// hostd's error response, with its status.
#[derive(Debug, thiserror::Error)]
#[error("{status}: {}", error.msg)]
struct HostdError {
    status: reqwest::StatusCode,
    error: ErrorResponse,
}

#[cfg(test)]
mod test {
    use super::*;

    /// Only hostd's `AtCapacity` makes a host busy, whatever its message.
    #[test]
    fn shed_attest_is_busy() {
        let fetch = |kind| {
            let status = reqwest::StatusCode::SERVICE_UNAVAILABLE;
            let error = ErrorResponse::new(kind, "Busy; retry later");
            fetch_failed(HostdError { status, error }.into())
        };
        let busy = fetch(HostdErrorKind::AtCapacity);
        assert!(matches!(busy, ConnectError::Busy(_)), "{busy:?}");
        let failed = fetch(HostdErrorKind::NoEvidence);
        assert!(matches!(failed, ConnectError::Failed(_)), "{failed:?}");
    }
}
