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
//! The hostd API itself is `lexe_cloud_core::hostd_api`, and the KMS's
//! `lexe_cloud_core::kms`.
//!
//! [`desktop::DesktopClient`] reaches an account's desktop instead, through
//! lexe.cloud's API ([`cloud::CloudClient`]) and its relay.

use std::{
    ffi::OsString,
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, anyhow, bail};
use dcap_qvl::QuoteCollateralV3;
use lexe_cloud_attest::{
    Expect, ReleasePolicy, Verified, desktop as admission, fetch,
};
use lexe_cloud_core::{
    admission::{Admission, DesktopWake},
    attest::{AttestationDoc, Nonce},
    hostd_api::{
        ContainerStatus, ControlToken, DataDiskLun, Empty, ErrorResponse,
        HostdErrorKind, LoadReport, ProvisionRequest, ServiceOnlyStatus,
    },
    ids::{ContainerId, DataDiskId, ServiceOnlyId},
    kms::{
        CachedKeyResponse, Handoffs, RecordsRequest, RecordsResponse,
        SealedCachedKey, SealingKeyRequest, SealingKeyResponse,
    },
    kms_log::HostReport,
    measure::Sha256Digest,
    provision::{
        SealedServiceOnlyRequest, ServiceOnlyKeyRequest, ServiceOnlyKeyResponse,
    },
    release::VmPolicy,
};
use lexe_crypto::rng::{RngExt, SysRng};
use secrecy::ExposeSecret;
use serde::de::DeserializeOwned;

use crate::tls::{PinnedVerifier, RecordingVerifier};

pub mod browser;
pub mod cache;
pub mod cloud;
pub mod desktop;
pub mod login;
pub mod machine;
pub mod port_forward;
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
    tls_cert: Sha256Digest,
    /// The nonce the host's document answered.
    nonce: Nonce,
    /// The attested certificate's key, which signs what hostd answers the
    /// KMS's clients.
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

enum Purpose<'a> {
    Host(&'a VmPolicy, Expect),
    Desktop(ReleasePolicy<'a>, DesktopWake),
}

impl Purpose<'_> {
    fn verify(
        self,
        doc: &AttestationDoc,
        nonce: &Nonce,
        cert: &Sha256Digest,
        collateral: &QuoteCollateralV3,
        now: SystemTime,
    ) -> anyhow::Result<Verified> {
        match self {
            Self::Host(policy, expect) => lexe_cloud_attest::verify(
                doc, nonce, cert, policy, expect, collateral, now,
            )
            .context("The host failed attestation"),
            Self::Desktop(policy, wake) => {
                let require = admission::Requirement::Wake(
                    wake,
                    admission::Policy::Required,
                );
                let (host, _) = admission::verify(
                    doc, nonce, cert, policy, require, collateral, now,
                )
                .context("The host failed desktop admission")?;
                Ok(host)
            }
        }
    }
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
        let (client, _report) =
            Self::connect_with_report(url, policy, expect, collateral).await?;
        Ok(client)
    }

    /// [`Self::connect`], which also returns the report it verified the
    /// host by.
    pub async fn connect_with_report(
        url: &str,
        policy: &VmPolicy,
        expect: Expect,
        collateral: Collateral,
    ) -> Result<(Self, HostReport), ConnectError> {
        Self::connect_for(url, Purpose::Host(policy, expect), collateral).await
    }

    /// Verify a fresh logged reservation for this very request and send
    /// it on the resulting pinned connection. No caller-supplied report
    /// or cached client can be substituted between the two steps.
    pub async fn provision_desktop(
        url: &str,
        policy: ReleasePolicy<'_>,
        collateral: Collateral,
        request: &ProvisionRequest,
    ) -> anyhow::Result<ContainerStatus> {
        let purpose = Purpose::Desktop(policy, request.wake());
        let (host, _) = Self::connect_for(url, purpose, collateral).await?;
        host.send_provision(request).await
    }

    async fn connect_for(
        url: &str,
        purpose: Purpose<'_>,
        collateral: Collateral,
    ) -> Result<(Self, HostReport), ConnectError> {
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
        let verified = purpose.verify(
            &doc,
            &nonce,
            &tls_cert,
            &collateral,
            SystemTime::now(),
        )?;

        let client = build_client(Arc::new(PinnedVerifier::new(tls_cert)))?;
        let client = Self {
            client,
            url,
            verified,
            tls_cert,
            nonce,
            host_pk,
            vm: doc.evidence.vm(),
        };
        let report = HostReport {
            doc,
            tls_cert: cert.to_vec(),
            collateral: Some(collateral),
        };
        Ok((client, report))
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

    /// Starts a container, or returns it if it runs already.
    pub async fn provision(
        &self,
        request: &ProvisionRequest,
    ) -> anyhow::Result<ContainerStatus> {
        admission::check_legacy(&self.verified)?;
        self.send_provision(request).await
    }

    async fn send_provision(
        &self,
        request: &ProvisionRequest,
    ) -> anyhow::Result<ContainerStatus> {
        let url = format!("{}/provision", self.url);
        send(self.client.post(url).json(request)).await
    }

    /// A key to seal one cached key to, from the host's KMS.
    pub async fn sealing_key(
        &self,
        request: &SealingKeyRequest,
    ) -> anyhow::Result<SealingKeyResponse> {
        let url = format!("{}/keys/deposit/key", self.url);
        send(self.client.post(url).json(request)).await
    }

    /// Leaves a cached key with the host's KMS, or withdraws one.
    pub async fn cache_key(
        &self,
        sealed: &SealedCachedKey,
    ) -> anyhow::Result<CachedKeyResponse> {
        let url = format!("{}/keys/deposit", self.url);
        send(self.client.post(url).json(sealed)).await
    }

    /// The owner's cached key and its releases, from the host's KMS.
    pub async fn records(
        &self,
        request: &RecordsRequest,
    ) -> anyhow::Result<RecordsResponse> {
        let url = format!("{}/keys/records", self.url);
        send(self.client.post(url).json(request)).await
    }

    /// The handoffs that moved cached keys to the host's KMS, then its
    /// own, once it has handed off.
    pub async fn handoffs(&self) -> anyhow::Result<Handoffs> {
        let url = format!("{}/keys/handoffs", self.url);
        send(self.client.get(url)).await
    }

    /// Every container on the host, with the host's control-plane bearer token.
    pub async fn containers(
        &self,
        control_token: &ControlToken,
    ) -> anyhow::Result<Vec<ContainerStatus>> {
        let url = format!("{}/tenants", self.url);
        let token = control_token.expose_secret();
        send(self.client.get(url).bearer_auth(token)).await
    }

    /// What the host and its containers use, with the host's control-plane
    /// bearer token.
    pub async fn load(
        &self,
        control_token: &ControlToken,
    ) -> anyhow::Result<LoadReport> {
        let url = format!("{}/load", self.url);
        let token = control_token.expose_secret();
        send(self.client.get(url).bearer_auth(token)).await
    }

    /// Sets the boot's container mode or reserves its desktop wake.
    /// Require the very connection whose report the caller accepted, even
    /// if a concurrent attestation replaced the client cached for this URL.
    pub async fn admit(
        &self,
        accepted: &AttestationDoc,
        control_token: &ControlToken,
        admission: Admission,
    ) -> anyhow::Result<()> {
        check_admission_connection(accepted, self.tls_cert, self.nonce)?;
        let url = format!("{}/admission", self.url);
        let request = self
            .client
            .post(url)
            .bearer_auth(control_token.expose_secret());
        send::<Empty>(request.json(&admission))
            .await
            .map(|Empty {}| ())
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
        match read::<Empty>(response).await {
            Ok(Empty {}) => Ok(TakeKms::Taken),
            // hostd's refusal, or a route its release lacks (404).
            Err(e) if status.is_client_error() => Ok(TakeKms::Refused(e)),
            Err(e) => Err(e),
        }
    }

    /// Stops a container and closes its volumes, with the host's control-plane
    /// bearer token.
    pub async fn sleep(
        &self,
        container_id: &ContainerId,
        control_token: &ControlToken,
    ) -> anyhow::Result<()> {
        let url = format!("{}/tenants/{container_id}/sleep", self.url);
        let token = control_token.expose_secret();
        let request = self.client.post(url).bearer_auth(token);
        send::<Empty>(request).await.map(|Empty {}| ())
    }

    /// A key to seal a home's request to, awake without its desktop
    /// ([`ServiceOnlyKeyResponse::seal`]).
    pub async fn service_only_key(
        &self,
        request: &ServiceOnlyKeyRequest,
    ) -> anyhow::Result<ServiceOnlyKeyResponse> {
        let url = format!("{}/service-only/provision/key", self.url);
        send(self.client.post(url).json(request)).await
    }

    /// Starts a home awake without its desktop, or returns it if it runs
    /// already.
    pub async fn provision_service_only(
        &self,
        sealed: &SealedServiceOnlyRequest,
    ) -> anyhow::Result<ServiceOnlyStatus> {
        let url = format!("{}/service-only/provision/sealed", self.url);
        send(self.client.post(url).json(sealed)).await
    }

    /// A home awake without its desktop.
    pub async fn service_only_home(
        &self,
        id: &ServiceOnlyId,
    ) -> anyhow::Result<ServiceOnlyStatus> {
        let url = format!("{}/service-only/{id}", self.url);
        send(self.client.get(url)).await
    }

    /// Every home on the host awake without its desktop, with the host's
    /// control-plane bearer token.
    pub async fn service_only_homes(
        &self,
        control_token: &ControlToken,
    ) -> anyhow::Result<Vec<ServiceOnlyStatus>> {
        let url = format!("{}/service-only", self.url);
        let token = control_token.expose_secret();
        send(self.client.get(url).bearer_auth(token)).await
    }

    /// Stops a home awake without its desktop, with the host's control-plane
    /// bearer token.
    pub async fn sleep_service_only(
        &self,
        id: &ServiceOnlyId,
        control_token: &ControlToken,
    ) -> anyhow::Result<()> {
        let url = format!("{}/service-only/{id}/sleep", self.url);
        let token = control_token.expose_secret();
        let request = self.client.post(url).bearer_auth(token);
        send::<Empty>(request).await.map(|Empty {}| ())
    }

    /// Tells the host the LUN its VM attaches data disk `data_disk_id` at,
    /// with the host's control-plane bearer token, by which hostd finds a new
    /// disk before the cloud's metadata lists it. `false` from a host whose
    /// release lacks the route (404).
    pub async fn data_disk_lun(
        &self,
        data_disk_id: &DataDiskId,
        lun: u32,
        control_token: &ControlToken,
    ) -> anyhow::Result<bool> {
        let url = format!("{}/data-disks/{data_disk_id}/lun", self.url);
        let token = control_token.expose_secret();
        let request = self.client.post(url).bearer_auth(token);
        let response = request.json(&DataDiskLun { lun }).send().await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(false);
        }
        read::<Empty>(response).await.map(|Empty {}| true)
    }
}

fn check_admission_connection(
    accepted: &AttestationDoc,
    tls_cert: Sha256Digest,
    nonce: Nonce,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        tls_cert == accepted.tls_cert && nonce == accepted.nonce,
        "Admission connection changed since verification"
    );
    Ok(())
}

/// What a host answered [`HostClient::take_kms`].
#[derive(Debug)]
pub enum TakeKms {
    /// It is a KMS host, as its TPM records.
    Taken,
    /// It refused, as a container host does, with a client error.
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

/// This computer's user's home directory, `$HOME`, which `var` reads.
pub fn home_dir(
    var: impl Fn(&'static str) -> Option<OsString>,
) -> anyhow::Result<PathBuf> {
    let home = var("HOME").filter(|home| !home.is_empty());
    home.map(PathBuf::from).context("HOME is not set")
}

/// The Unix time, in seconds.
pub(crate) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Writes `contents` to `path`, readable by its user alone, in directories
/// it makes readable by them alone: whole, to a new file beside it, then
/// renamed over it.
pub fn write_private(path: &Path, contents: &[u8]) -> anyhow::Result<()> {
    let display = path.display();
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        bail!("{display} is not a file's path");
    };
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(dir)
        .with_context(|| format!("Failed to create {}", dir.display()))?;

    let name = name.to_string_lossy();
    let pid = std::process::id();
    let temp = dir.join(format!(".{name}.{pid}.tmp"));
    let written =
        create_private(&temp, contents).and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written.with_context(|| format!("Failed to write {display}"))
}

/// Writes `contents` to a new file at `path`, readable by its user alone.
fn create_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        attest::{Evidence, TdxEvidence},
        ids::InstanceId,
        keys::RootSecret,
        release::ImageRelease,
    };

    use super::*;

    #[test]
    fn direct_desktop_needs_a_logged_wake_on_this_connection() {
        let doc = serde_json::from_str::<AttestationDoc>(include_str!(
            "../../attest/tests/fixtures/azure-3-doc.json"
        ))
        .unwrap();
        let image = serde_json::from_str::<ImageRelease>(include_str!(
            "../../attest/tests/fixtures/azure-3-manifest.json"
        ))
        .unwrap();
        let collateral = serde_json::from_str(include_str!(
            "../../attest/tests/fixtures/azure-collateral.json"
        ))
        .unwrap();
        let now = UNIX_EPOCH + Duration::from_secs(1_794_027_600);
        let policy = VmPolicy {
            allow_debug: false,
            trusted_releases: Some([(doc.release.clone(), image)].into()),
        };
        let request = ProvisionRequest::new(
            ContainerId::from_array([2; 16]),
            InstanceId::from_array([3; 16]),
            DataDiskId::from_array([4; 16]),
            &RootSecret::from_rng(&mut SysRng::new()),
        );
        let host = Purpose::Host(&policy, Expect::AnyHost)
            .verify(&doc, &doc.nonce, &doc.tls_cert, &collateral, now)
            .unwrap();
        admission::check_legacy(&host).unwrap();
        let verify = |nonce, cert| {
            Purpose::Desktop((&policy).into(), request.wake())
                .verify(&doc, &nonce, &cert, &collateral, now)
                .unwrap_err()
                .downcast::<admission::Error>()
                .unwrap()
        };
        assert!(matches!(
            verify(doc.nonce, doc.tls_cert),
            admission::Error::NotEnforcing
        ));
        assert!(matches!(
            verify(Nonce::new([7; 32]), doc.tls_cert),
            admission::Error::Verification(
                lexe_cloud_attest::VerifyError::NonceMismatch
            )
        ));
        assert!(matches!(
            verify(doc.nonce, Sha256Digest::new([7; 32])),
            admission::Error::Verification(
                lexe_cloud_attest::VerifyError::TlsCertMismatch
            )
        ));
    }

    #[test]
    fn admission_requires_the_same_certificate_and_challenge() {
        let cert = Sha256Digest::new([1; 32]);
        let nonce = Nonce::new([2; 32]);
        let doc = AttestationDoc {
            version: AttestationDoc::VERSION,
            release: "0.1.0".parse().unwrap(),
            nonce,
            tls_cert: cert,
            evidence: Evidence::Tdx(TdxEvidence {
                td_quote: Vec::new(),
            }),
        };
        let check = |cert, nonce| check_admission_connection(&doc, cert, nonce);
        assert!(check(cert, Nonce::new([3; 32])).is_err());
        assert!(check(Sha256Digest::new([3; 32]), nonce).is_err());
        check(cert, nonce).unwrap();
    }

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
