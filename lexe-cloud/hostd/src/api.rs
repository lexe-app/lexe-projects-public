//! The HTTP API on the attested TLS endpoint, as `lexe_cloud_core::hostd_api`
//! describes it.

use std::sync::Arc;

use axum::{
    Router,
    error_handling::HandleErrorLayer,
    extract::{DefaultBodyLimit, FromRequestParts, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION, request::Parts},
    response::{IntoResponse, Response},
    routing::{MethodRouter, get, post},
};
use lexe_cloud_core::{
    admission::Admission,
    attest::{self, AttestationDoc, Nonce},
    hostd_api::{
        ContainerStatus, DataDiskLun, Empty, ErrorResponse, HostdErrorKind,
        LoadReport, ProvisionRequest, ProvisionWait, ServiceOnlyStatus,
    },
    ids::{ContainerId, DataDiskId, ServiceOnlyId},
    measure::Sha256Digest,
    role::Role,
};
use lexe_sha256::sha256;
use lexe_tokio::task::LxTask;
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use tower::{BoxError, ServiceBuilder};

use crate::{
    audio, browser,
    containers::{ContainerError, Containers},
    desktop::{self, Servers},
    extract::{LxJson, LxPath, LxQuery},
    kms::{self, Kms, KmsError},
    load::Load,
    platform::Platform,
    provision::{self, ProvisionKeyError, ProvisionKeys},
    role::{HostRole, RoleError, WrongRole},
    runner::MAX_LUNS,
    service_only::{ServiceOnlyError, ServiceOnlyHomes},
    session::{self, Sessions},
};

/// How many `/attest` requests may wait while the TPM quotes for another.
/// The rest are answered 503 at once, rather than queueing without bound.
const ATTEST_QUEUE: usize = 4;
/// How many requests to each of the `/provision` routes may wait beyond
/// those in progress: as many as a shared host has slots
/// (`lexe-cloud.tenantSlots`), so that every container's client can provision
/// at once, as when a new host takes a tier's desktops. The rest are
/// answered 503 at once.
const PROVISION_QUEUE: usize = 4;
/// How many `GET /tenants/{tenant_id}` requests, which anyone may send, may
/// wait while hostd checks a container and its service for another.
const CONTAINER_QUEUE: usize = 4;
/// How many requests to `/provision` and `/provision/sealed` may be in
/// progress at once: one for each slot of a shared host, as each may wait
/// minutes for its data disk. They take the containers' lock only to start and
/// stop what is in the slots, one at a time.
const PROVISION_CONCURRENCY: usize = 4;
/// How many requests to each of the KMS's routes may wait while
/// another is handled.
const KMS_QUEUE: usize = 4;
/// How many requests to each of the `/service-only/provision` routes may wait
/// beyond the one in progress: as many as a host has service-only slots
/// (`lexe-cloud.serviceOnlySlots`), and then some, so that every home a new
/// host takes can provision at once. A start holds the homes' lock only as
/// long as its unit takes to start.
const SERVICE_ONLY_QUEUE: usize = 16;

/// `/etc/lexe-cloud/release.json`, which the image's Nix module writes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: semver::Version,
    /// The image has operator access (`debug-access.nix`). Informational: a
    /// verifier learns it from the release its measurements match.
    pub debug: bool,
}

#[derive(Clone)]
pub struct RouterState {
    pub platform: Arc<Platform>,
    pub release: Arc<Release>,
    /// SHA-256 of this endpoint's DER certificate.
    pub tls_cert: Sha256Digest,
    pub containers: Arc<Containers>,
    /// Homes awake without their desktop.
    pub service_only: Arc<ServiceOnlyHomes>,
    /// SHA-256 of the control plane's bearer token, which listing and
    /// sleeping containers take. Without one, nothing may.
    pub control_token: Option<sha256::Hash>,
    pub sessions: Arc<Sessions>,
    pub provision_keys: Arc<ProvisionKeys>,
    /// If the image names a target policy.
    pub kms: Option<Arc<Kms>>,
    /// Whether it runs containers or holds cached keys, once it has done
    /// either: until the host reboots on Azure, where its TPM records it.
    pub role: Arc<HostRole>,
    pub vnc: Servers,
    pub audio: Servers,
    pub browser: Servers,
    pub load: Arc<Load>,
}

pub fn router(state: RouterState) -> Router {
    // A handoff's state is large: as large as the KMS may hold.
    let takeover = key_route(kms::takeover);
    let takeover = match &state.kms {
        Some(kms) =>
            takeover.layer(DefaultBodyLimit::max(kms.takeover_limit())),
        None => takeover,
    };
    // Released clients call these routes, so they keep `tenants` and `deposit`.
    Router::new()
        .route("/attest", shed_load(get(attest), 1, ATTEST_QUEUE))
        .route("/health", get(health))
        .route("/admission", post(admit))
        .route(
            "/provision",
            shed_load(post(provision), PROVISION_CONCURRENCY, PROVISION_QUEUE),
        )
        .route(
            "/provision/key",
            shed_load(post(provision::provision_key), 1, PROVISION_QUEUE),
        )
        .route(
            "/provision/sealed",
            shed_load(
                post(provision::provision_sealed),
                PROVISION_CONCURRENCY,
                PROVISION_QUEUE,
            ),
        )
        .route("/tenants", get(containers))
        .route(
            "/tenants/{tenant_id}",
            shed_load(get(container), 1, CONTAINER_QUEUE),
        )
        .route("/tenants/{tenant_id}/sleep", post(sleep))
        .route("/service-only", get(service_only_homes))
        .route(
            "/service-only/provision/key",
            shed_load(post(provision::service_only_key), 1, SERVICE_ONLY_QUEUE),
        )
        .route(
            "/service-only/provision/sealed",
            shed_load(
                post(provision::service_only_sealed),
                1,
                SERVICE_ONLY_QUEUE,
            ),
        )
        .route(
            "/service-only/{id}",
            shed_load(get(service_only_home), 1, CONTAINER_QUEUE),
        )
        .route("/service-only/{id}/sleep", post(sleep_service_only))
        .route("/load", get(load))
        .route("/data-disks/{data_disk_id}/lun", post(data_disk_lun))
        .route("/session", post(session::session))
        .route("/tenants/{tenant_id}/desktop", get(desktop::desktop))
        .route("/tenants/{tenant_id}/audio", get(audio::audio))
        .route("/tenants/{tenant_id}/browser", get(browser::browser))
        .route("/keys/kms", key_route(kms::kms))
        .route("/keys/deposit/key", key_route(kms::sealing_key))
        .route("/keys/deposit", key_route(kms::cache_key))
        .route("/keys/records", key_route(kms::records))
        .route("/keys/release/begin", key_route(kms::release_begin))
        .route("/keys/release", key_route(kms::release))
        .route("/keys/handoff/begin", key_route(kms::handoff_begin))
        .route("/keys/handoff", key_route(kms::handoff))
        .route("/keys/takeover/begin", key_route(kms::takeover_begin))
        .route("/keys/takeover/key", key_route(kms::takeover_key))
        .route("/keys/takeover", takeover)
        .route("/keys/forget", key_route(kms::forget))
        .route(
            "/keys/handoffs",
            shed_load(get(kms::handoffs), 1, KMS_QUEUE),
        )
        .with_state(state)
}

/// A KMS route: one request at a time, as each takes its lock or
/// verifies a host, with [`KMS_QUEUE`] waiting.
fn key_route<H, T>(handler: H) -> MethodRouter<RouterState>
where
    H: axum::handler::Handler<T, RouterState>,
    T: 'static,
{
    shed_load(post(handler), 1, KMS_QUEUE)
}

/// Bounds `route`, whose work is serialized anyway, with the layers
/// lexe-api's `LayerConfig` puts around a whole service: `concurrency`
/// requests at a time, `queue` waiting, and the rest answered 503 at once.
/// Requests share the bound only once the router has its state: until
/// `Router::with_state`, axum layers a handler anew for every request.
fn shed_load<S>(
    route: MethodRouter<S>,
    concurrency: usize,
    queue: usize,
) -> MethodRouter<S>
where
    S: Clone + Send + Sync + 'static,
{
    route.layer(
        ServiceBuilder::new()
            // Handles errors from the load shed, buffer and concurrency
            // layers.
            .layer(HandleErrorLayer::new(|_: BoxError| async {
                HostdApiError::AtCapacity
            }))
            // Fails at once when the buffer is full.
            .load_shed()
            // Holds the requests that wait, but one, which its worker holds.
            .buffer(queue - 1)
            .concurrency_limit(concurrency),
    )
}

#[derive(Deserialize)]
struct AttestQuery {
    nonce: Nonce,
}

async fn attest(
    State(state): State<RouterState>,
    LxQuery(AttestQuery { nonce }): LxQuery<AttestQuery>,
) -> Result<LxJson<AttestationDoc>, HostdApiError> {
    let qualifying_data = attest::qualifying_data(&nonce, &state.tls_cert);
    let evidence = state
        .platform
        .evidence(&qualifying_data)
        .await
        .map_err(HostdApiError::Unavailable)?;
    Ok(LxJson(AttestationDoc {
        version: AttestationDoc::VERSION,
        release: state.release.version.clone(),
        nonce,
        tls_cert: state.tls_cert,
        evidence,
    }))
}

async fn health(State(state): State<RouterState>) -> LxJson<Release> {
    LxJson(state.release.as_ref().clone())
}

async fn admit(
    _: ControlPlane,
    State(state): State<RouterState>,
    LxJson(admission): LxJson<Admission>,
) -> Result<LxJson<Empty>, HostdApiError> {
    state.role.admit(admission).await?;
    Ok(LxJson(Empty {}))
}

async fn provision(
    State(state): State<RouterState>,
    LxJson(request): LxJson<ProvisionRequest>,
) -> Result<LxJson<ContainerStatus>, HostdApiError> {
    provision_container(&state, request).await.map(LxJson)
}

/// Starts `request`'s container, whose owner is then the request's, for `POST
/// /provision` and `POST /provision/sealed` alike, and answers as soon as
/// the request's `wait` says. It runs to the end even if the client goes, so
/// that a container is never left half started.
pub(crate) async fn provision_container(
    state: &RouterState,
    request: ProvisionRequest,
) -> Result<ContainerStatus, HostdApiError> {
    state.role.provision(&request).await?;
    let wait = request.wait;
    let containers = state.containers.clone();
    let (claimed_tx, claimed_rx) = oneshot::channel();
    let provision = LxTask::spawn("provision", async move {
        containers.provision(&request, claimed_tx).await
    });
    // Without a claim, as for a running container or a refusal, the task says.
    if wait == ProvisionWait::Claimed
        && let Ok(status) = claimed_rx.await
    {
        provision.detach();
        return Ok(status);
    }
    let provisioned = provision.await.unwrap_or_else(|e| {
        let e = anyhow::Error::new(e).context("Provisioning panicked");
        Err(ContainerError::Failed(e))
    });
    Ok(provisioned?)
}

async fn containers(
    State(state): State<RouterState>,
    headers: HeaderMap,
) -> Result<LxJson<Vec<ContainerStatus>>, HostdApiError> {
    check_control_token(&state, &headers)?;
    Ok(LxJson(state.containers.list().await))
}

/// `GET /tenants/{tenant_id}`: one container's status, for anyone who knows
/// its id, which is new at every wake.
async fn container(
    State(state): State<RouterState>,
    LxPath(container_id): LxPath<ContainerId>,
) -> Result<LxJson<ContainerStatus>, HostdApiError> {
    let status = state.containers.status(&container_id).await;
    let status = status.ok_or(ContainerError::NotFound(container_id))?;
    Ok(LxJson(status))
}

async fn sleep(
    State(state): State<RouterState>,
    headers: HeaderMap,
    LxPath(container_id): LxPath<ContainerId>,
) -> Result<LxJson<Empty>, HostdApiError> {
    check_control_token(&state, &headers)?;
    state.containers.sleep(&container_id).await?;
    Ok(LxJson(Empty {}))
}

/// `GET /service-only`, with the control plane's token: every home awake
/// without its desktop.
async fn service_only_homes(
    _: ControlPlane,
    State(state): State<RouterState>,
) -> LxJson<Vec<ServiceOnlyStatus>> {
    LxJson(state.service_only.list().await)
}

/// `GET /service-only/{id}`: one home's status, for anyone who knows its id,
/// which is new at every wake.
async fn service_only_home(
    State(state): State<RouterState>,
    LxPath(id): LxPath<ServiceOnlyId>,
) -> Result<LxJson<ServiceOnlyStatus>, HostdApiError> {
    let status = state.service_only.status(&id).await;
    Ok(LxJson(status.ok_or(ServiceOnlyError::NotFound(id))?))
}

/// `POST /service-only/{id}/sleep`, with the control plane's token.
async fn sleep_service_only(
    _: ControlPlane,
    State(state): State<RouterState>,
    LxPath(id): LxPath<ServiceOnlyId>,
) -> Result<LxJson<Empty>, HostdApiError> {
    state.service_only.sleep(&id).await?;
    Ok(LxJson(Empty {}))
}

async fn load(
    State(state): State<RouterState>,
    headers: HeaderMap,
) -> Result<LxJson<LoadReport>, HostdApiError> {
    check_control_token(&state, &headers)?;
    state.load.read().map(LxJson).map_err(HostdApiError::Load)
}

/// `POST /data-disks/{data_disk_id}/lun`, with the control plane's token:
/// where it attaches the data disk, for a start waiting for the disk.
async fn data_disk_lun(
    _: ControlPlane,
    State(state): State<RouterState>,
    LxPath(data_disk_id): LxPath<DataDiskId>,
    LxJson(DataDiskLun { lun }): LxJson<DataDiskLun>,
) -> Result<LxJson<Empty>, HostdApiError> {
    if lun >= MAX_LUNS {
        return Err(HostdApiError::BadLun(lun));
    }
    tracing::debug!("Data disk {data_disk_id} attaches at LUN {lun}");
    state.containers.tell_data_disk_lun(&data_disk_id, lun);
    Ok(LxJson(Empty {}))
}

/// A request with the control plane's bearer token, checked before its body
/// is read.
pub(crate) struct ControlPlane;

impl FromRequestParts<RouterState> for ControlPlane {
    type Rejection = HostdApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &RouterState,
    ) -> Result<Self, Self::Rejection> {
        check_control_token(state, &parts.headers).map(|()| Self)
    }
}

/// Checks that the request has the control plane's bearer token.
fn check_control_token(
    state: &RouterState,
    headers: &HeaderMap,
) -> Result<(), HostdApiError> {
    let Some(control_token) = &state.control_token else {
        return Err(HostdApiError::ControlDisabled);
    };
    let bearer = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or(HostdApiError::Unauthorized)?;
    // Compared as hashes, so the comparison's timing reveals nothing about
    // the token.
    if sha256::digest(bearer.as_bytes()) != *control_token {
        return Err(HostdApiError::Unauthorized);
    }
    Ok(())
}

pub(crate) enum HostdApiError {
    /// No or the wrong control-plane bearer token.
    Unauthorized,
    /// hostd has no control token, so nothing may list or sleep containers.
    ControlDisabled,
    Container(ContainerError),
    ServiceOnly(ServiceOnlyError),
    /// The platform could not produce evidence. Logged in full; the client
    /// sees only the outermost context.
    Unavailable(anyhow::Error),
    /// The host's counters could not be read. Logged in full.
    Load(anyhow::Error),
    /// Too many requests wait already.
    AtCapacity,
    /// A LUN past a VM's last.
    BadLun(u32),
    ProvisionKey(ProvisionKeyError),
    /// The host runs no KMS.
    NoKms,
    Kms(KmsError),
    /// The host is the other kind, or can't say which it is.
    Role(RoleError),
}

impl From<ContainerError> for HostdApiError {
    fn from(e: ContainerError) -> Self {
        Self::Container(e)
    }
}

impl From<ServiceOnlyError> for HostdApiError {
    fn from(e: ServiceOnlyError) -> Self {
        Self::ServiceOnly(e)
    }
}

impl From<RoleError> for HostdApiError {
    fn from(e: RoleError) -> Self {
        Self::Role(e)
    }
}

impl From<KmsError> for HostdApiError {
    fn from(e: KmsError) -> Self {
        Self::Kms(e)
    }
}

impl From<ProvisionKeyError> for HostdApiError {
    fn from(e: ProvisionKeyError) -> Self {
        Self::ProvisionKey(e)
    }
}

impl IntoResponse for HostdApiError {
    fn into_response(self) -> Response {
        let (kind, msg) = match self {
            Self::Unauthorized => (
                HostdErrorKind::Unauthorized,
                "Missing or wrong control token".to_owned(),
            ),
            Self::ControlDisabled => (
                HostdErrorKind::ControlDisabled,
                "Container control is disabled: hostd has no control token"
                    .to_owned(),
            ),
            Self::Container(err) => {
                let kind = match &err {
                    ContainerError::WrongRootSecret =>
                        HostdErrorKind::WrongRootSecret,
                    ContainerError::NotFound(_) =>
                        HostdErrorKind::ContainerNotFound,
                    ContainerError::Slept(_) => HostdErrorKind::ContainerSlept,
                    ContainerError::ShuttingDown =>
                        HostdErrorKind::ShuttingDown,
                    ContainerError::DiskLookup(_) => HostdErrorKind::AtCapacity,
                    ContainerError::Conflict(_) => HostdErrorKind::Conflict,
                    ContainerError::NoFreeSlot => HostdErrorKind::NoFreeSlot,
                    ContainerError::UnknownService(_) =>
                        HostdErrorKind::UnknownService,
                    ContainerError::Failed(_) =>
                        HostdErrorKind::ContainerFailed,
                };
                (kind, format!("{err:#}"))
            }
            Self::ServiceOnly(err) => {
                let kind = match &err {
                    ServiceOnlyError::NotFound(_) =>
                        HostdErrorKind::ContainerNotFound,
                    ServiceOnlyError::Conflict(_) => HostdErrorKind::Conflict,
                    ServiceOnlyError::NoFreeSlot => HostdErrorKind::NoFreeSlot,
                    ServiceOnlyError::UnknownService(_) =>
                        HostdErrorKind::UnknownService,
                    ServiceOnlyError::Slept(_) =>
                        HostdErrorKind::ContainerSlept,
                    ServiceOnlyError::ShuttingDown =>
                        HostdErrorKind::ShuttingDown,
                    ServiceOnlyError::Failed(_) =>
                        HostdErrorKind::ContainerFailed,
                };
                (kind, format!("{err:#}"))
            }
            Self::Unavailable(err) => {
                tracing::error!("No evidence: {err:#}");
                (HostdErrorKind::NoEvidence, err.to_string())
            }
            Self::Load(err) => {
                tracing::error!("No load: {err:#}");
                (HostdErrorKind::NoLoad, format!("{err:#}"))
            }
            Self::AtCapacity =>
                (HostdErrorKind::AtCapacity, "Busy; retry later".to_owned()),
            Self::BadLun(lun) => (
                HostdErrorKind::Rejection,
                format!("LUN {lun} is not below {MAX_LUNS}"),
            ),
            Self::ProvisionKey(err) => {
                let kind = match &err {
                    ProvisionKeyError::TooMany => HostdErrorKind::AtCapacity,
                    ProvisionKeyError::NoKey(_)
                    | ProvisionKeyError::NoServiceOnlyKey(_) =>
                        HostdErrorKind::NoProvisionKey,
                    ProvisionKeyError::Open(_) => HostdErrorKind::Rejection,
                };
                (kind, err.to_string())
            }
            Self::NoKms =>
                (HostdErrorKind::NoKms, "This host runs no KMS".to_owned()),
            Self::Kms(err) => {
                use KmsError::*;
                let kind = match &err {
                    TooMany => HostdErrorKind::AtCapacity,
                    NoSealingKey(_) => HostdErrorKind::NoSealingKey,
                    NoReleaseNonce(_) => HostdErrorKind::NoReleaseNonce,
                    Open(_) => HostdErrorKind::Rejection,
                    NotOwner => HostdErrorKind::NotOwner,
                    CacheFull(_) => HostdErrorKind::CacheFull,
                    NoCachedKey(_) => HostdErrorKind::NoCachedKey,
                    OwnerLimit(_) | HostLimit(_) =>
                        HostdErrorKind::ReleaseLimit,
                    TargetUntrusted(_) => HostdErrorKind::TargetUntrusted,
                    BlankDisk => HostdErrorKind::Conflict,
                    HandedOff => HostdErrorKind::HandedOff,
                    NotEmpty => HostdErrorKind::NotEmpty,
                    NoHandoff => HostdErrorKind::NoHandoff,
                    TakingOver => HostdErrorKind::TakingOver,
                    Handoff(_) => HostdErrorKind::Rejection,
                };
                if kind == HostdErrorKind::TargetUntrusted {
                    tracing::warn!("Refused a host: {err}");
                }
                (kind, err.to_string())
            }
            Self::Role(err) => {
                let kind = match &err {
                    RoleError::Wrong(WrongRole(Role::KmsHost)) =>
                        HostdErrorKind::KmsHost,
                    RoleError::Wrong(WrongRole(Role::ContainerHost)) =>
                        HostdErrorKind::ContainerHost,
                    RoleError::Conflict => HostdErrorKind::Conflict,
                    RoleError::Unrecorded => HostdErrorKind::RoleUnrecorded,
                };
                (kind, err.to_string())
            }
        };
        error_response(kind, msg)
    }
}

/// `kind`'s status, with an [`ErrorResponse`].
pub fn error_response(kind: HostdErrorKind, msg: String) -> Response {
    use HostdErrorKind::*;
    let status = match kind {
        Rejection | UnknownService => StatusCode::BAD_REQUEST,
        AtCapacity | NoFreeSlot | NoEvidence | ShuttingDown | CacheFull
        | TakingOver => StatusCode::SERVICE_UNAVAILABLE,
        Unauthorized => StatusCode::UNAUTHORIZED,
        WrongRootSecret | NotOwner | NoSession | TargetUntrusted =>
            StatusCode::FORBIDDEN,
        ControlDisabled | ContainerNotFound | NotRunning | NoProvisionKey
        | NoKms | NoCachedKey | NoSealingKey | NoReleaseNonce | NoHandoff =>
            StatusCode::NOT_FOUND,
        ReleaseLimit => StatusCode::TOO_MANY_REQUESTS,
        Conflict | KmsHost | ContainerHost | RoleUnrecorded | HandedOff
        | NotEmpty => StatusCode::CONFLICT,
        ContainerSlept => StatusCode::GONE,
        ContainerFailed | NoLoad => StatusCode::INTERNAL_SERVER_ERROR,
        NoDesktop => StatusCode::BAD_GATEWAY,
    };
    (status, LxJson(ErrorResponse::new(kind, msg))).into_response()
}

#[cfg(test)]
mod test {
    use std::time::Duration;

    use axum::{
        body::Body,
        http::{Method, Request},
    };
    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        admission::{DesktopWake, Mode},
        attest::Evidence,
        hostd_api::{ContainerService, ServiceOnlyRequest},
        ids::{DataDiskId, InstanceId},
        provision::{
            DataDiskState, ProvisionKeyRequest, ProvisionKeyResponse,
            ServiceOnlyKeyRequest, ServiceOnlyKeyResponse,
        },
        session::{SessionPk, SessionRequest},
    };
    use lexe_crypto::rng::SysRng;
    use tokio::time::Instant;
    use tower::ServiceExt;

    use super::*;
    use crate::{
        load,
        platform::FAKE_EVIDENCE,
        role::test::registers,
        runner::{FakeRunner, Runner},
        services::ChildServices,
        tls::HostKey,
    };

    const CONTROL_TOKEN: &str = "control-token";

    /// A fake host with one slot, and one for a home awake without its
    /// desktop, which may run service `lexe-bot`. Listing and sleeping
    /// containers and homes take [`CONTROL_TOKEN`] if `control_enabled`.
    fn fake_router(control_enabled: bool) -> Router {
        router(fake_state(control_enabled, session::test::host_key()))
    }

    fn fake_state(
        control_enabled: bool,
        host_key: Arc<HostKey>,
    ) -> RouterState {
        fake_slots(control_enabled, host_key, 1)
    }

    fn fake_slots(
        control_enabled: bool,
        host_key: Arc<HostKey>,
        slots: u8,
    ) -> RouterState {
        let commands = [("lexe-bot".to_owned(), "exec sleep 60".to_owned())];
        let localhost = std::net::Ipv4Addr::LOCALHOST.into();
        let services = ChildServices::new(commands.into(), localhost).unwrap();
        let runner = Arc::new(Runner::Fake(FakeRunner::new(services).unwrap()));
        let containers =
            Containers::new(vec!["slot1".to_owned()], runner.clone());
        let service_only = ServiceOnlyHomes::new(
            (1..=slots).map(|n| format!("service{n}")).collect(),
            ["lexe-bot".to_owned()].into(),
            runner,
        );
        RouterState {
            platform: Arc::new(Platform::Fake),
            release: Arc::new(Release {
                version: semver::Version::new(0, 1, 2),
                debug: true,
            }),
            tls_cert: Sha256Digest::new([8; 32]),
            containers: Arc::new(containers),
            service_only: Arc::new(service_only),
            control_token: control_enabled
                .then(|| sha256::digest(CONTROL_TOKEN.as_bytes())),
            sessions: Arc::new(Sessions::new(host_key.clone())),
            provision_keys: Arc::new(ProvisionKeys::new(host_key)),
            kms: None,
            role: Arc::new(HostRole::default()),
            vnc: Servers::Fake(([127, 0, 0, 1], 5901).into()),
            audio: Servers::Fake(([127, 0, 0, 1], 5902).into()),
            browser: Servers::Fake(([127, 0, 0, 1], 5903).into()),
            load: Arc::new(load::test::fixture()),
        }
    }

    async fn send(
        router: &Router,
        request: Request<Body>,
    ) -> (StatusCode, serde_json::Value) {
        into_parts(router.clone().oneshot(request).await.unwrap()).await
    }

    async fn into_parts(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    async fn get(uri: &str) -> (StatusCode, serde_json::Value) {
        let request = Request::get(uri).body(Body::empty()).unwrap();
        send(&fake_router(false), request).await
    }

    /// Provisions container `01…` with `host_secret`, owned by `04…`.
    fn provision_request(host_secret: &str) -> Request<Body> {
        post_json(
            "/provision",
            serde_json::json!({
                "tenant_id": "01".repeat(16),
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "expect_existing": false,
                "owner": "04".repeat(32),
                "host_secret": host_secret,
            }),
        )
    }

    fn post_json(uri: &str, json: serde_json::Value) -> Request<Body> {
        Request::post(uri)
            .header("content-type", "application/json")
            .body(Body::from(json.to_string()))
            .unwrap()
    }

    /// A control request, with `token` as its bearer token.
    fn control_request(
        method: Method,
        uri: &str,
        token: Option<&str>,
    ) -> Request<Body> {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            request =
                request.header("authorization", format!("Bearer {token}"));
        }
        request.body(Body::empty()).unwrap()
    }

    fn sleep_request(container_id: &str, token: Option<&str>) -> Request<Body> {
        let uri = format!("/tenants/{container_id}/sleep");
        control_request(Method::POST, &uri, token)
    }

    fn containers_request(token: Option<&str>) -> Request<Body> {
        control_request(Method::GET, "/tenants", token)
    }

    fn load_request(token: Option<&str>) -> Request<Body> {
        control_request(Method::GET, "/load", token)
    }

    /// Tells the host that data disk `03…` attaches at `lun`.
    fn data_disk_lun_request(lun: u32, token: Option<&str>) -> Request<Body> {
        let uri = format!("/data-disks/{}/lun", "03".repeat(16));
        let mut request = post_json(&uri, serde_json::json!({ "lun": lun }));
        if let Some(token) = token {
            let bearer = format!("Bearer {token}").parse().unwrap();
            request.headers_mut().insert("authorization", bearer);
        }
        request
    }

    #[tokio::test]
    async fn attest_with_fake_platform() {
        let nonce = "07".repeat(32);
        let (status, json) = get(&format!("/attest?nonce={nonce}")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["nonce"], nonce);
        assert_eq!(json["tls_cert"], "08".repeat(32));
        assert_eq!(json["evidence"]["platform"], "azure_cvm");

        let doc = serde_json::from_value::<AttestationDoc>(json).unwrap();
        assert_eq!(doc.version, AttestationDoc::VERSION);
        assert_eq!(doc.release, semver::Version::new(0, 1, 2));
        assert_eq!(doc.nonce, Nonce::new([7; 32]));
        let Evidence::AzureCvm(evidence) = doc.evidence else {
            panic!("not Azure-shaped");
        };
        assert_eq!(evidence.td_quote, FAKE_EVIDENCE);
        assert_eq!(evidence.tpm_quote.attest, FAKE_EVIDENCE);
        assert!(evidence.tpm_quote.azure_cvm_measurements().is_some());
    }

    /// With the TPM held, `/attest` requests past the bound are answered 503
    /// at once, and the ones waiting succeed once it is released.
    #[tokio::test(start_paused = true)]
    async fn attest_sheds_load() {
        // A route that holds the TPM as `/attest` does.
        let tpm = Arc::new(tokio::sync::Mutex::new(()));
        let held = tpm.clone().lock_owned().await;
        let quote = move || {
            let tpm = tpm.clone();
            async move {
                let _tpm = tpm.lock().await;
                LxJson(Empty {})
            }
        };
        // With its state, as `router` is, so that requests share the bound.
        let route = shed_load(axum::routing::get(quote), 1, ATTEST_QUEUE);
        let router = Router::new().route("/attest", route).with_state(());
        let attest = || Request::get("/attest").body(Body::empty()).unwrap();
        assert_sheds_load(router, attest, 1 + ATTEST_QUEUE, held).await;
    }

    /// With a provision holding the containers' lock, `/provision` requests
    /// past the bound are answered 503 at once, and the ones waiting
    /// succeed once it is released.
    #[tokio::test(start_paused = true)]
    async fn provision_sheds_load() {
        let state = fake_state(false, session::test::host_key());
        let containers = state.containers.clone();
        let held = containers.hold_ops().await;
        let provision = || provision_request(&"04".repeat(32));
        let router = router(state);
        let waiting = PROVISION_CONCURRENCY + PROVISION_QUEUE;
        assert_sheds_load(router, provision, waiting, held).await;
    }

    /// With the route's work `held`, `waiting` requests wait, in progress or
    /// queued, the next is answered 503 `AtCapacity` at once, and the
    /// waiting ones succeed once `held` is dropped.
    async fn assert_sheds_load<H>(
        router: Router,
        request: impl Fn() -> Request<Body>,
        waiting: usize,
        held: H,
    ) {
        let send = || router.clone().oneshot(request());

        // Each settles before the next: paused time advances once every task
        // waits.
        let mut requests = Vec::new();
        for _ in 0..waiting {
            requests.push(LxTask::spawn("request", send()));
            tokio::time::sleep(Duration::from_secs(1)).await;
        }

        let shed_at = Instant::now();
        let shed = tokio::time::timeout(Duration::from_secs(1), send());
        let (status, json) = into_parts(shed.await.unwrap().unwrap()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(json["code"], HostdErrorKind::AtCapacity.code(), "{json}");
        assert_eq!(shed_at.elapsed(), Duration::ZERO);

        drop(held);
        for request in requests {
            let (status, json) =
                into_parts(request.await.unwrap().unwrap()).await;
            assert_eq!(status, StatusCode::OK, "{json}");
        }
    }

    /// The KMS's routes answer 404 on a host without one, and its
    /// refusals render as their kinds.
    #[tokio::test]
    async fn kms_routes() {
        use lexe_cloud_core::kms::TargetPolicy;

        let owner = "05".repeat(32);
        let begin = || {
            post_json(
                "/keys/release/begin",
                serde_json::json!({ "owner": owner }),
            )
        };
        let (status, json) = send(&fake_router(false), begin()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["code"], HostdErrorKind::NoKms.code());

        let host_key = session::test::host_key();
        let kms = Kms::new(
            host_key.clone(),
            TargetPolicy::Fake,
            semver::Version::new(0, 1, 2),
            4096,
            Duration::from_secs(3600),
        );
        let router = router(RouterState {
            kms: Some(Arc::new(kms)),
            ..fake_state(false, host_key)
        });
        let (status, json) = send(&router, begin()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["code"], HostdErrorKind::NoCachedKey.code(), "{json}");

        let records = serde_json::json!({
            "owner": owner,
            "nonce": "04".repeat(32),
            "user_sig": "06".repeat(64),
        });
        let (status, json) =
            send(&router, post_json("/keys/records", records)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["code"], HostdErrorKind::NotOwner.code(), "{json}");

        let key =
            serde_json::json!({ "owner": owner, "nonce": "04".repeat(32) });
        let (status, json) =
            send(&router, post_json("/keys/deposit/key", key)).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["policy"], serde_json::json!({ "kind": "fake" }));
    }

    /// A host's first sealing key, or first container, decides which it is
    /// until hostd restarts: a KMS host takes no container, and a container
    /// host's KMS takes and gives nothing, though it answers for records.
    #[tokio::test]
    async fn kms_hosts_and_container_hosts_stay_apart() {
        let with_kms = || {
            let host_key = session::test::host_key();
            let kms = Kms::new(
                host_key.clone(),
                lexe_cloud_core::kms::TargetPolicy::Fake,
                semver::Version::new(0, 1, 2),
                4096,
                Duration::from_secs(3600),
            );
            router(RouterState {
                kms: Some(Arc::new(kms)),
                ..fake_state(false, host_key)
            })
        };
        let owner = "05".repeat(32);
        let sealing_key = || {
            let key = serde_json::json!({
                "owner": owner,
                "nonce": "04".repeat(32),
            });
            post_json("/keys/deposit/key", key)
        };
        let provision_key = || {
            let request = serde_json::json!({
                "tenant_id": "01".repeat(16),
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "nonce": "04".repeat(32),
            });
            post_json("/provision/key", request)
        };
        let refused = |(status, json): (StatusCode, serde_json::Value),
                       kind: HostdErrorKind| {
            assert_eq!(status, StatusCode::CONFLICT, "{json}");
            assert_eq!(json["code"], kind.code(), "{json}");
        };

        // A KMS host.
        let kms_host = with_kms();
        let (status, json) = send(&kms_host, sealing_key()).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        let provision = provision_request(&"04".repeat(32));
        refused(send(&kms_host, provision).await, HostdErrorKind::KmsHost);
        refused(
            send(&kms_host, provision_key()).await,
            HostdErrorKind::KmsHost,
        );
        let service_only_key = serde_json::json!({
            "id": "01".repeat(16),
            "nonce": "04".repeat(32),
        });
        let service_only_key =
            post_json("/service-only/provision/key", service_only_key);
        refused(
            send(&kms_host, service_only_key).await,
            HostdErrorKind::KmsHost,
        );
        let (status, _) = send(&kms_host, sealing_key()).await;
        assert_eq!(status, StatusCode::OK);

        // A container host, whose first request was for a provision key.
        let container_host = with_kms();
        let (status, json) = send(&container_host, provision_key()).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        let container = HostdErrorKind::ContainerHost;
        refused(send(&container_host, sealing_key()).await, container);
        let begin = serde_json::json!({ "owner": owner });
        let begin = post_json("/keys/release/begin", begin);
        refused(send(&container_host, begin).await, container);
        let sealed = serde_json::json!({ "owner": owner, "sealed": "00" });
        let sealed = post_json("/keys/deposit", sealed);
        refused(send(&container_host, sealed).await, container);
        let records = serde_json::json!({
            "owner": owner,
            "nonce": "04".repeat(32),
            "user_sig": "06".repeat(64),
        });
        let (status, json) =
            send(&container_host, post_json("/keys/records", records)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["code"], HostdErrorKind::NotOwner.code(), "{json}");

        // One that provisioned a container first.
        let container_host = with_kms();
        let provision = provision_request(&"04".repeat(32));
        let (status, json) = send(&container_host, provision).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        refused(send(&container_host, sealing_key()).await, container);
    }

    /// A fake host with a KMS, which takes [`CONTROL_TOKEN`] if
    /// `control_enabled`, and holds at most `max_cached_keys`.
    fn kms_host_router(
        control_enabled: bool,
        max_cached_keys: usize,
    ) -> Router {
        let host_key = session::test::host_key();
        let kms = Kms::new(
            host_key.clone(),
            lexe_cloud_core::kms::TargetPolicy::Fake,
            semver::Version::new(0, 1, 2),
            max_cached_keys,
            Duration::from_secs(3600),
        );
        router(RouterState {
            kms: Some(Arc::new(kms)),
            ..fake_state(control_enabled, host_key)
        })
    }

    /// Each of a handoff's five routes, with a well-formed body if it takes
    /// one, and `token` as its bearer token.
    fn handoff_requests(token: Option<&str>) -> [Request<Body>; 5] {
        use lexe_cloud_core::kms::{
            CertKey, HandoffLink, HandoffRequest, KmsHostId, SealedHandoff,
            TakeoverKeyRequest, TakeoverKeyResponse, TargetAttestation,
        };

        let nonce = Nonce::new([4; 32]);
        let attestation = TargetAttestation {
            doc: AttestationDoc {
                version: AttestationDoc::VERSION,
                release: semver::Version::new(0, 1, 2),
                nonce,
                tls_cert: Sha256Digest::new([8; 32]),
                evidence: crate::platform::fake_evidence(),
            },
            tls_cert: Vec::new(),
            collateral: None,
            proof: None,
            revocations: Vec::new(),
        };
        let key_request = TakeoverKeyRequest {
            nonce,
            handoff_nonce: nonce,
            source: attestation.clone(),
        };
        let request = HandoffRequest {
            nonce,
            takeover_nonce: nonce,
            target: attestation,
            key: TakeoverKeyResponse {
                takeover_pk: lexe_crypto::hpke::PublicKey::from_array([6; 32]),
                sig: lexe_cloud_core::session::HostSig::new([7; 64]),
            },
        };
        let sealed = SealedHandoff {
            sealed: vec![0; 64],
            link: HandoffLink {
                from: CertKey::from_array([1; 65]),
                to: KmsHostId {
                    cert_key: CertKey::from_array([2; 65]),
                    vm: Sha256Digest::new([3; 32]),
                },
                at: 9,
                sig: lexe_cloud_core::session::HostSig::new([7; 64]),
            },
        };
        let post = |uri: &str, body: Option<serde_json::Value>| {
            let mut request = Request::post(uri);
            if let Some(token) = token {
                request =
                    request.header("authorization", format!("Bearer {token}"));
            }
            let body = match body {
                Some(json) => {
                    request =
                        request.header("content-type", "application/json");
                    Body::from(json.to_string())
                }
                None => Body::empty(),
            };
            request.body(body).unwrap()
        };
        [
            post("/keys/takeover/begin", None),
            post("/keys/handoff/begin", None),
            post("/keys/takeover/key", Some(to_json(&key_request))),
            post("/keys/handoff", Some(to_json(&request))),
            post("/keys/takeover", Some(to_json(&sealed))),
        ]
    }

    /// A handoff's routes take the control plane's token, and a host without
    /// one takes none of them. Refused, they leave the host's role as it was.
    #[tokio::test]
    async fn handoffs_take_the_control_token() {
        let router = kms_host_router(true, 4096);
        for token in [None, Some("wrong")] {
            for request in handoff_requests(token) {
                let (status, json) = send(&router, request).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{json}");
            }
        }
        let disabled = kms_host_router(false, 4096);
        for request in handoff_requests(Some(CONTROL_TOKEN)) {
            let (status, json) = send(&disabled, request).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{json}");
            let code = HostdErrorKind::ControlDisabled.code();
            assert_eq!(json["code"], code, "{json}");
        }

        // It may still take a container.
        let key = serde_json::json!({
            "tenant_id": "01".repeat(16),
            "instance_id": "02".repeat(16),
            "data_disk_id": "03".repeat(16),
            "nonce": "04".repeat(32),
        });
        let (status, json) =
            send(&router, post_json("/provision/key", key)).await;
        assert_eq!(status, StatusCode::OK, "{json}");
    }

    /// `POST /keys/forget` takes the control plane's token, and answers `{}`
    /// whether or not the KMS host held a cached key for the desktop.
    #[tokio::test]
    async fn forgets_take_the_control_token() {
        let forget = |token: Option<&str>| {
            let ids = serde_json::json!({ "instance_ids": ["02".repeat(16)] });
            let mut request = post_json("/keys/forget", ids);
            if let Some(token) = token {
                let bearer = format!("Bearer {token}").parse().unwrap();
                request.headers_mut().insert("authorization", bearer);
            }
            request
        };

        let router = kms_host_router(true, 4096);
        for token in [None, Some("wrong")] {
            let (status, json) = send(&router, forget(token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{json}");
        }
        let disabled = kms_host_router(false, 4096);
        let (status, json) = send(&disabled, forget(Some(CONTROL_TOKEN))).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{json}");
        let code = HostdErrorKind::ControlDisabled.code();
        assert_eq!(json["code"], code, "{json}");

        let (status, json) = send(&router, forget(Some(CONTROL_TOKEN))).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json, serde_json::json!({}));
    }

    /// A container host refuses a handoff's routes, but lists its links. The
    /// first step of a handoff, on either side, makes a KMS host, which then
    /// refuses a provision key.
    #[tokio::test]
    async fn handoffs_are_for_kms_hosts() {
        let provision_key = || {
            let key = serde_json::json!({
                "tenant_id": "01".repeat(16),
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "nonce": "04".repeat(32),
            });
            post_json("/provision/key", key)
        };

        let container_host = kms_host_router(true, 4096);
        let (status, json) = send(&container_host, provision_key()).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        for request in handoff_requests(Some(CONTROL_TOKEN)) {
            let (status, json) = send(&container_host, request).await;
            assert_eq!(status, StatusCode::CONFLICT, "{json}");
            let code = HostdErrorKind::ContainerHost.code();
            assert_eq!(json["code"], code, "{json}");
        }
        let handoffs = Request::get("/keys/handoffs").body(Body::empty());
        let (status, json) = send(&container_host, handoffs.unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json, serde_json::json!({ "links": [] }));

        let [takeover_begin, handoff_begin, ..] =
            handoff_requests(Some(CONTROL_TOKEN));
        for begin in [takeover_begin, handoff_begin] {
            let kms_host = kms_host_router(true, 4096);
            let (status, json) = send(&kms_host, begin).await;
            assert_eq!(status, StatusCode::OK, "{json}");
            let (status, json) = send(&kms_host, provision_key()).await;
            assert_eq!(status, StatusCode::CONFLICT, "{json}");
            assert_eq!(json["code"], HostdErrorKind::KmsHost.code(), "{json}");
        }
    }

    /// `POST /keys/kms` takes the control plane's token, makes a KMS host,
    /// which then refuses a provision key, and again does nothing more. A
    /// container host refuses it.
    #[tokio::test]
    async fn kms_makes_a_kms_host() {
        let kms = |token| control_request(Method::POST, "/keys/kms", token);
        let provision_key = || {
            let key = serde_json::json!({
                "tenant_id": "01".repeat(16),
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "nonce": "04".repeat(32),
            });
            post_json("/provision/key", key)
        };

        let kms_host = kms_host_router(true, 4096);
        for token in [None, Some("wrong")] {
            let (status, json) = send(&kms_host, kms(token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{json}");
        }
        let disabled = kms_host_router(false, 4096);
        let (status, json) = send(&disabled, kms(Some(CONTROL_TOKEN))).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{json}");
        let code = HostdErrorKind::ControlDisabled.code();
        assert_eq!(json["code"], code, "{json}");

        for _ in 0..2 {
            let (status, json) =
                send(&kms_host, kms(Some(CONTROL_TOKEN))).await;
            assert_eq!(status, StatusCode::OK, "{json}");
            assert_eq!(json, serde_json::json!({}));
        }
        let (status, json) = send(&kms_host, provision_key()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{json}");
        assert_eq!(json["code"], HostdErrorKind::KmsHost.code(), "{json}");

        let container_host = kms_host_router(true, 4096);
        let (status, json) = send(&container_host, provision_key()).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        let (status, json) =
            send(&container_host, kms(Some(CONTROL_TOKEN))).await;
        assert_eq!(status, StatusCode::CONFLICT, "{json}");
        assert_eq!(
            json["code"],
            HostdErrorKind::ContainerHost.code(),
            "{json}"
        );

        let (status, json) =
            send(&fake_router(true), kms(Some(CONTROL_TOKEN))).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{json}");
        let code = HostdErrorKind::NoKms.code();
        assert_eq!(json["code"], code, "{json}");
    }

    /// A handoff's state is bounded by what the KMS may hold.
    #[tokio::test]
    async fn takeovers_are_bounded() {
        let router = kms_host_router(true, 0);
        let sealed = serde_json::json!({ "sealed": "A".repeat(1 << 20) });
        let mut request = post_json("/keys/takeover", sealed);
        let bearer = format!("Bearer {CONTROL_TOKEN}");
        request
            .headers_mut()
            .insert("authorization", bearer.parse().unwrap());
        let (status, json) = send(&router, request).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
        assert!(json["msg"].as_str().unwrap().contains("length limit"));
    }

    #[tokio::test]
    async fn malformed_nonce_is_bad_request() {
        let short = "07".repeat(31);
        let not_hex = "zz".repeat(32);
        for uri in [
            "/attest".to_owned(),
            format!("/attest?nonce={short}"),
            format!("/attest?nonce={not_hex}"),
        ] {
            let (status, json) = get(&uri).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
            assert_eq!(json["code"], HostdErrorKind::Rejection.code(), "{uri}");
            assert!(json["msg"].is_string(), "{uri}");
        }
    }

    fn admission(request: Admission) -> Request<Body> {
        Request::post("/admission")
            .header("content-type", "application/json")
            .header(AUTHORIZATION, format!("Bearer {CONTROL_TOKEN}"))
            .body(Body::from(to_json(&request).to_string()))
            .unwrap()
    }

    async fn denied(router: &Router, request: Request<Body>) {
        let (status, json) = send(router, request).await;
        assert_eq!(status, StatusCode::CONFLICT, "{json}");
        assert_eq!(json["code"], HostdErrorKind::Conflict.code());
    }

    async fn refuses_desktops(router: &Router) {
        denied(router, provision_request(&"04".repeat(32))).await;
        denied(
            router,
            post_json("/provision/key", to_json(&key_request(1))),
        )
        .await;
        denied(
            router,
            post_json(
                "/provision/sealed",
                serde_json::json!({
                    "tenant_id": "01".repeat(16), "sealed": "00"
                }),
            ),
        )
        .await;
    }

    async fn refuses_services(router: &Router) {
        denied(
            router,
            post_json(
                "/service-only/provision/key",
                to_json(&service_only_key_request(1)),
            ),
        )
        .await;
        denied(
            router,
            post_json(
                "/service-only/provision/sealed",
                serde_json::json!({
                    "id": "01".repeat(16), "sealed": "00"
                }),
            ),
        )
        .await;
    }

    #[tokio::test]
    async fn desktop_needs_control_mode_and_wake_even_after_restart() {
        let registers = registers();
        let request = key_request(1);
        let wake = DesktopWake {
            owner: session::test::root_secret(1).derive_user_pk(),
            container_id: request.container_id,
            instance_id: request.instance_id,
            data_disk_id: request.data_disk_id,
        };
        let mode = Admission::Mode(Mode::Desktop);
        let reserve = Admission::Reserve(wake);
        assert_eq!(
            send(&fake_router(false), admission(mode)).await.0,
            StatusCode::NOT_FOUND
        );
        for _ in 0..2 {
            let key = session::test::host_key();
            let router = router(RouterState {
                role: Arc::new(registers.start().await),
                ..fake_state(true, key.clone())
            });
            for action in [mode, reserve] {
                let mut wrong = admission(action);
                wrong
                    .headers_mut()
                    .insert(AUTHORIZATION, "Bearer wrong".parse().unwrap());
                assert_eq!(
                    send(&router, wrong).await.0,
                    StatusCode::UNAUTHORIZED
                );
                refuses_desktops(&router).await;
                refuses_services(&router).await;
                assert_eq!(
                    send(&router, admission(action)).await.0,
                    StatusCode::OK
                );
            }
            refuses_services(&router).await;
            let mut other = key_request(1);
            other.instance_id = InstanceId::from_array([9; 16]);
            let mut disk = key_request(1);
            disk.data_disk_id = DataDiskId::from_array([9; 16]);
            for wrong in [key_request(9), other, disk] {
                denied(&router, post_json("/provision/key", to_json(&wrong)))
                    .await;
            }
            // The owner is inside the sealed request. Reject a mismatch
            // there and on the direct path, then allow a fresh key.
            denied(&router, provision_request(&"04".repeat(32))).await;
            let (_, (status, _)) = provision_sealed(&router, &key, 1, 2).await;
            assert_eq!(status, StatusCode::CONFLICT);
            let (first, (status, json)) =
                provision_sealed(&router, &key, 1, 1).await;
            assert_eq!(status, StatusCode::OK, "{json}");
            let (second, (status, json)) =
                provision_sealed(&router, &key, 1, 1).await;
            assert_eq!(status, StatusCode::OK, "{json}");
            assert_ne!(first.provision_pk, second.provision_pk);
            let sleep = sleep_request(
                &wake.container_id.to_string(),
                Some(CONTROL_TOKEN),
            );
            assert_eq!(send(&router, sleep).await.0, StatusCode::OK);
            refuses_services(&router).await;
            let other = DesktopWake {
                owner: session::test::root_secret(2).derive_user_pk(),
                ..wake
            };
            denied(&router, admission(Admission::Reserve(other))).await;
            denied(
                &router,
                post_json("/provision/key", to_json(&key_request(2))),
            )
            .await;
        }
    }

    #[tokio::test]
    async fn service_mode_keeps_thirteen_reusable_slots() {
        let key = session::test::host_key();
        let state = RouterState {
            role: Arc::new(registers().start().await),
            ..fake_slots(true, key.clone(), 13)
        };
        let homes = state.service_only.clone();
        let router = router(state);
        let mode = Admission::Mode(Mode::ServiceOnly);
        assert_eq!(send(&router, admission(mode)).await.0, StatusCode::OK);
        refuses_desktops(&router).await;
        for n in 1..=13 {
            let (status, json) =
                service_only_sealed(&router, &key, n, "lexe-bot").await;
            assert_eq!(status, StatusCode::OK, "{json}");
        }
        assert_eq!(homes.list().await.len(), 13);
        let (status, _) =
            service_only_sealed(&router, &key, 14, "lexe-bot").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        homes.sleep(&service_only_key_request(1).id).await.unwrap();
        let (status, json) =
            service_only_sealed(&router, &key, 14, "lexe-bot").await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(homes.list().await.len(), 13);
        homes.sleep_all().await;
        refuses_desktops(&router).await;
    }

    #[tokio::test]
    async fn provision_list_and_sleep() {
        let router = fake_router(true);
        let container_id = "01".repeat(16);

        let (status, json) =
            send(&router, provision_request(&"04".repeat(32))).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["slot"], "slot1");
        assert_eq!(json["state"], "running");
        let containers = containers_request(Some(CONTROL_TOKEN));
        let (status, list) = send(&router, containers).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(list, serde_json::json!([json]));

        let (status, json) =
            send(&router, provision_request(&"05".repeat(32))).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["code"], HostdErrorKind::WrongRootSecret.code());
        assert!(json["msg"].as_str().unwrap().contains("Wrong root secret"));
        let (status, _) = send(&router, provision_request("not hex")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        for token in [None, Some("wrong")] {
            let (status, _) =
                send(&router, sleep_request(&container_id, token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            let (status, _) = send(&router, containers_request(token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        let sleep = sleep_request(&container_id, Some(CONTROL_TOKEN));
        let (status, json) = send(&router, sleep).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json, serde_json::json!({}));
        let sleep = sleep_request(&container_id, Some(CONTROL_TOKEN));
        let (status, _) = send(&router, sleep).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    fn service_only_key_request(home: u8) -> ServiceOnlyKeyRequest {
        ServiceOnlyKeyRequest {
            id: ServiceOnlyId::from_array([home; 16]),
            nonce: Nonce::new([7; 32]),
        }
    }

    /// The device's sealed provisioning of `home`, awake without its desktop,
    /// with service `service`, checked against `host_key`: the key's answer,
    /// and the provision's.
    async fn service_only_sealed(
        router: &Router,
        host_key: &HostKey,
        home: u8,
        service: &str,
    ) -> (StatusCode, serde_json::Value) {
        let request = service_only_key_request(home);
        let key = post_json("/service-only/provision/key", to_json(&request));
        let (status, json) = send(router, key).await;
        if status != StatusCode::OK {
            return (status, json);
        }
        let response =
            serde_json::from_value::<ServiceOnlyKeyResponse>(json).unwrap();

        let service =
            ContainerService::new(service.to_owned(), serde_json::Value::Null)
                .unwrap();
        let host_secret = session::test::root_secret(1).derive_host_secret();
        let provision =
            ServiceOnlyRequest::new(request.id, service, &host_secret);
        let sealed = response
            .seal(
                &mut SysRng::new(),
                &request,
                host_key.public_key(),
                provision,
            )
            .unwrap();
        let sealed =
            post_json("/service-only/provision/sealed", to_json(&sealed));
        send(router, sealed).await
    }

    /// A home awake without its desktop is provisioned sealed, listed and
    /// slept with the control token, and read by its id; once slept, it is
    /// gone, and no key is issued for it again.
    #[tokio::test]
    async fn service_only_provision_list_and_sleep() {
        let host_key = session::test::host_key();
        let router = router(fake_state(true, host_key.clone()));
        let id = "01".repeat(16);

        let (status, json) =
            service_only_sealed(&router, &host_key, 1, "lexe-bot").await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["id"], id);
        assert_eq!(json["slot"], "service1");
        assert_eq!(json["state"], "running");
        assert_eq!(json["service"]["name"], "lexe-bot");
        let home = || {
            let uri = format!("/service-only/{id}");
            Request::get(uri).body(Body::empty()).unwrap()
        };
        let (status, got) = send(&router, home()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(got, json);
        let list = |token: Option<&str>| {
            control_request(Method::GET, "/service-only", token)
        };
        let (status, listed) = send(&router, list(Some(CONTROL_TOKEN))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(listed, serde_json::json!([json]));
        // Containers are listed apart.
        let (_, containers) =
            send(&router, containers_request(Some(CONTROL_TOKEN))).await;
        assert_eq!(containers, serde_json::json!([]));

        let sleep_uri = format!("/service-only/{id}/sleep");
        let sleep = |token| control_request(Method::POST, &sleep_uri, token);
        for token in [None, Some("wrong")] {
            let (status, _) = send(&router, sleep(token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            let (status, _) = send(&router, list(token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        let (status, json) = send(&router, sleep(Some(CONTROL_TOKEN))).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json, serde_json::json!({}));
        let (status, json) = send(&router, sleep(Some(CONTROL_TOKEN))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["code"], HostdErrorKind::ContainerNotFound.code());
        let (status, _) = send(&router, home()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, json) =
            service_only_sealed(&router, &host_key, 1, "lexe-bot").await;
        assert_eq!(status, StatusCode::GONE, "{json}");
        assert_eq!(json["code"], HostdErrorKind::ContainerSlept.code());
    }

    /// A key for a home is refused when no slot is free, and a service the
    /// host doesn't run for homes is refused as it starts.
    #[tokio::test]
    async fn service_only_requests_are_refused_as_provisioning_is() {
        let host_key = session::test::host_key();
        let router = router(fake_state(false, host_key.clone()));

        let (status, json) =
            service_only_sealed(&router, &host_key, 1, "lexebot").await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
        assert_eq!(json["code"], HostdErrorKind::UnknownService.code());

        let (status, json) =
            service_only_sealed(&router, &host_key, 1, "lexe-bot").await;
        assert_eq!(status, StatusCode::OK, "{json}");
        let (status, json) =
            service_only_sealed(&router, &host_key, 2, "lexe-bot").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{json}");
        assert_eq!(json["code"], HostdErrorKind::NoFreeSlot.code());
        // The home's own key, again, as a device that lost the answer asks.
        let (status, again) =
            service_only_sealed(&router, &host_key, 1, "lexe-bot").await;
        assert_eq!(status, StatusCode::OK, "{again}");
        assert_eq!(again["slot"], "service1");
    }

    /// A sealed request takes its home's key: not a container's, even for an
    /// id of the same bytes.
    #[tokio::test]
    async fn service_only_requests_need_their_key() {
        let host_key = session::test::host_key();
        let router = router(fake_state(false, host_key.clone()));
        let key = post_json("/provision/key", to_json(&key_request(1)));
        assert_eq!(send(&router, key).await.0, StatusCode::OK);
        let sealed = serde_json::json!({
            "id": "01".repeat(16),
            "sealed": "00".repeat(64),
        });
        let sealed = post_json("/service-only/provision/sealed", sealed);
        let (status, json) = send(&router, sealed).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["code"], HostdErrorKind::NoProvisionKey.code());
    }

    /// A key request for `container` on instance `02…` and data disk `03…`.
    fn key_request(container: u8) -> ProvisionKeyRequest {
        ProvisionKeyRequest {
            container_id: ContainerId::from_array([container; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            nonce: Nonce::new([7; 32]),
        }
    }

    fn to_json<T: Serialize>(value: &T) -> serde_json::Value {
        serde_json::to_value(value).unwrap()
    }

    /// The web client's sealed provisioning of `container` with `root_secret`,
    /// checked against `host_key`: the key's answer, and the provision's.
    async fn provision_sealed(
        router: &Router,
        host_key: &HostKey,
        container: u8,
        root_secret: u8,
    ) -> (ProvisionKeyResponse, (StatusCode, serde_json::Value)) {
        let request = key_request(container);
        let key = post_json("/provision/key", to_json(&request));
        let (status, json) = send(router, key).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        let response =
            serde_json::from_value::<ProvisionKeyResponse>(json).unwrap();

        let provision = ProvisionRequest::new(
            request.container_id,
            request.instance_id,
            request.data_disk_id,
            &session::test::root_secret(root_secret),
        );
        let sealed = response
            .seal(
                &mut SysRng::new(),
                &request,
                host_key.public_key(),
                provision,
            )
            .unwrap();
        let sealed = post_json("/provision/sealed", to_json(&sealed));
        (response, send(router, sealed).await)
    }

    /// Asks for a session for `container`, signed with `root_secret`'s user
    /// key.
    async fn session(
        router: &Router,
        container: u8,
        root_secret: u8,
    ) -> (StatusCode, serde_json::Value) {
        let request = SessionRequest::sign(
            &session::test::root_secret(root_secret).derive_user_key_pair(),
            ContainerId::from_array([container; 16]),
            SessionPk::new([4; 65]),
            Nonce::new([7; 32]),
        );
        send(router, post_json("/session", to_json(&request))).await
    }

    /// A sealed provision makes its root secret's user key the owner, as
    /// `POST /provision` does: the owner's session gets as far as checking
    /// its key, which is fake here, and a stranger's is refused.
    #[tokio::test]
    async fn sealed_provision_sets_the_owner() {
        let host_key = session::test::host_key();
        let router = router(fake_state(false, host_key.clone()));

        let (key, (status, json)) =
            provision_sealed(&router, &host_key, 1, 1).await;
        assert_eq!(key.data_disk, DataDiskState::Blank);
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["tenant_id"], "01".repeat(16));
        assert_eq!(json["state"], "running");

        let (status, json) = session(&router, 1, 1).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
        assert!(json["msg"].as_str().unwrap().contains("client_pk"));
        let (status, json) = session(&router, 1, 2).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["code"], HostdErrorKind::NotOwner.code());

        // Again, as a client that lost the answer does: idempotent. The disk
        // is the blank one this wake formatted, so the client doesn't expect
        // it to hold data.
        let (key, (status, again)) =
            provision_sealed(&router, &host_key, 1, 1).await;
        assert_eq!(key.data_disk, DataDiskState::Blank);
        assert_eq!(status, StatusCode::OK, "{again}");
        assert_eq!(again["slot"], "slot1");
    }

    /// A service the host doesn't have is a 400 of its own; a malformed one
    /// is any malformed request's.
    #[tokio::test]
    async fn provision_refuses_unknown_services() {
        let router = fake_router(false);
        let with_service = |service: serde_json::Value| {
            let mut json = serde_json::json!({
                "tenant_id": "01".repeat(16),
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "expect_existing": false,
                "owner": "04".repeat(32),
                "host_secret": "05".repeat(32),
            });
            json["service"] = service;
            post_json("/provision", json)
        };

        let unknown = with_service(serde_json::json!({ "name": "lexebot" }));
        let (status, json) = send(&router, unknown).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["code"], HostdErrorKind::UnknownService.code());
        let malformed = with_service(serde_json::json!({ "name": "Bot D" }));
        let (status, json) = send(&router, malformed).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["code"], HostdErrorKind::Rejection.code());
    }

    /// The owner is whoever the request names, not a key of the host
    /// secret's: hostd never sees the root secret.
    #[tokio::test]
    async fn provision_takes_the_owner_from_the_request() {
        let router = fake_router(false);
        let ids = key_request(1);
        let provision = ProvisionRequest {
            owner: session::test::root_secret(2).derive_user_pk(),
            ..ProvisionRequest::new(
                ids.container_id,
                ids.instance_id,
                ids.data_disk_id,
                &session::test::root_secret(1),
            )
        };
        let (status, json) =
            send(&router, post_json("/provision", to_json(&provision))).await;
        assert_eq!(status, StatusCode::OK, "{json}");

        // The named owner gets as far as checking its key, which is fake
        // here; the host secret's own user key is refused.
        let (status, json) = session(&router, 1, 2).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
        let (status, json) = session(&router, 1, 1).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["code"], HostdErrorKind::NotOwner.code());
    }

    /// After a sleep, the data disk exists, and a wake's new container opens it
    /// only with the root secret that made it. A wrong one is
    /// `WrongRootSecret`, and leaves the container without an owner.
    #[tokio::test]
    async fn sealed_provision_needs_the_disks_root_secret() {
        let host_key = session::test::host_key();
        let router = router(fake_state(true, host_key.clone()));
        let (_, (status, _)) = provision_sealed(&router, &host_key, 1, 1).await;
        assert_eq!(status, StatusCode::OK);
        let sleep = sleep_request(&"01".repeat(16), Some(CONTROL_TOKEN));
        assert_eq!(send(&router, sleep).await.0, StatusCode::OK);

        let (key, (status, json)) =
            provision_sealed(&router, &host_key, 10, 2).await;
        assert_eq!(key.data_disk, DataDiskState::Existing);
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["code"], HostdErrorKind::WrongRootSecret.code());
        let (status, json) = session(&router, 10, 2).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["code"], HostdErrorKind::NotOwner.code());

        let (_, (status, json)) =
            provision_sealed(&router, &host_key, 10, 1).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        let (status, _) = session(&router, 10, 1).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    /// Before its data disk is attached, a desktop's key says it is absent,
    /// signed as byte 2 of the transcript, which the client checks. A
    /// sealed request that waits only for its claim is answered at once, and
    /// the container's status, for anyone with its id, follows it from there.
    #[tokio::test]
    async fn provisions_ahead_of_the_disk() {
        let host_key = session::test::host_key();
        let state = fake_state(false, host_key.clone());
        state.containers.fake_runner().detach_all();
        let router = router(state.clone());
        let container_uri = format!("/tenants/{}", "01".repeat(16));
        let get_container = || Request::get(&container_uri).body(Body::empty());
        let (status, json) = send(&router, get_container().unwrap()).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["code"], HostdErrorKind::ContainerNotFound.code());

        let request = key_request(1);
        let key = post_json("/provision/key", to_json(&request));
        let (status, json) = send(&router, key).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["data_disk"], "absent");
        let key = serde_json::from_value::<ProvisionKeyResponse>(json);
        let key = key.unwrap();
        let provision = ProvisionRequest {
            wait: ProvisionWait::Claimed,
            ..ProvisionRequest::new(
                request.container_id,
                request.instance_id,
                request.data_disk_id,
                &session::test::root_secret(1),
            )
        };
        let rng = &mut SysRng::new();
        let sealed = key
            .seal(rng, &request, host_key.public_key(), provision)
            .unwrap();
        let sealed = post_json("/provision/sealed", to_json(&sealed));
        let (status, json) = send(&router, sealed).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["state"], "waiting_for_disk");
        let (status, json) = send(&router, get_container().unwrap()).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["state"], "waiting_for_disk");

        state.containers.fake_runner().attach(request.data_disk_id);
        for _ in 0..100 {
            let (_, json) = send(&router, get_container().unwrap()).await;
            if json["state"] == "running" {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("Never ran");
    }

    /// A key is refused as provisioning would be: its slot is taken, or
    /// another container uses its data disk.
    #[tokio::test]
    async fn provision_keys_are_refused_as_provisioning_is() {
        let router = fake_router(false);
        let (status, json) =
            send(&router, provision_request(&"04".repeat(32))).await;
        assert_eq!(status, StatusCode::OK, "{json}");

        let other_disk = ProvisionKeyRequest {
            data_disk_id: DataDiskId::from_array([9; 16]),
            instance_id: InstanceId::from_array([9; 16]),
            ..key_request(10)
        };
        let (status, json) =
            send(&router, post_json("/provision/key", to_json(&other_disk)))
                .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(json["code"], HostdErrorKind::NoFreeSlot.code());

        let same_disk = key_request(10);
        let (status, json) =
            send(&router, post_json("/provision/key", to_json(&same_disk)))
                .await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(json["code"], HostdErrorKind::Conflict.code());

        // The running container's own data disk, which this wake found blank.
        let own = key_request(1);
        let (status, json) =
            send(&router, post_json("/provision/key", to_json(&own))).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["data_disk"], "blank");
    }

    /// A sealed request takes its container's key, which it must open with.
    #[tokio::test]
    async fn sealed_requests_need_their_key() {
        let host_key = session::test::host_key();
        let router = router(fake_state(false, host_key.clone()));
        let no_key = serde_json::json!({
            "tenant_id": "01".repeat(16),
            "sealed": "00".repeat(64),
        });
        let (status, json) =
            send(&router, post_json("/provision/sealed", no_key.clone())).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["code"], HostdErrorKind::NoProvisionKey.code());

        let key = post_json("/provision/key", to_json(&key_request(1)));
        assert_eq!(send(&router, key).await.0, StatusCode::OK);
        let (status, json) =
            send(&router, post_json("/provision/sealed", no_key)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["code"], HostdErrorKind::Rejection.code());
        assert!(json["msg"].as_str().unwrap().contains("does not open"));
    }

    #[tokio::test]
    async fn load_takes_the_control_token() {
        let router = fake_router(true);
        let (status, json) =
            send(&router, load_request(Some(CONTROL_TOKEN))).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        let report = serde_json::from_value::<LoadReport>(json).unwrap();
        assert_eq!(report, load::test::fixture_report());

        for token in [None, Some("wrong")] {
            let (status, _) = send(&router, load_request(token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
    }

    /// A data disk's LUN takes the control plane's token, and is refused
    /// past a VM's last.
    #[tokio::test]
    async fn data_disk_luns_take_the_control_token() {
        let router = fake_router(true);
        let told = data_disk_lun_request(63, Some(CONTROL_TOKEN));
        let (status, json) = send(&router, told).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json, serde_json::json!({}));

        for token in [None, Some("wrong")] {
            let (status, _) =
                send(&router, data_disk_lun_request(0, token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        let past = data_disk_lun_request(64, Some(CONTROL_TOKEN));
        let (status, json) = send(&router, past).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
        assert_eq!(json["code"], HostdErrorKind::Rejection.code());
    }

    #[tokio::test]
    async fn control_needs_a_control_token() {
        let router = fake_router(false);
        let sleep = sleep_request(&"01".repeat(16), Some(CONTROL_TOKEN));
        let containers = containers_request(Some(CONTROL_TOKEN));
        let load = load_request(Some(CONTROL_TOKEN));
        let lun = data_disk_lun_request(0, Some(CONTROL_TOKEN));
        for request in [sleep, containers, load, lun] {
            let (status, json) = send(&router, request).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(json["code"], HostdErrorKind::ControlDisabled.code());
            assert!(json["msg"].as_str().unwrap().contains("disabled"));
        }
    }

    #[tokio::test]
    async fn health_returns_release() {
        let (status, json) = get("/health").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            json,
            serde_json::json!({"version": "0.1.2", "debug": true})
        );
    }
}
