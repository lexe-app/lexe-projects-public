//! The HTTP API on the attested TLS endpoint, as `lexe_cloud_core::hostd_api`
//! describes it.

use std::sync::Arc;

use axum::{
    Router,
    error_handling::HandleErrorLayer,
    extract::State,
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    response::{IntoResponse, Response},
    routing::{MethodRouter, get, post},
};
use lexe_cloud_core::{
    attest::{self, AttestationDoc, Nonce},
    hostd_api::{
        Empty, ErrorResponse, HostdErrorKind, LoadReport, ProvisionRequest,
        TenantStatus,
    },
    ids::TenantId,
    measure::Sha256Digest,
};
use lexe_sha256::sha256;
use serde::{Deserialize, Serialize};
use tower::{BoxError, ServiceBuilder};

use crate::{
    desktop::{self, Vnc},
    extract::{LxJson, LxPath, LxQuery},
    load::Load,
    platform::Platform,
    session::{self, Sessions},
    tenants::{TenantError, Tenants},
};

/// How many `/attest` requests may wait while the TPM quotes for another.
/// The rest are answered 503 at once, rather than queueing without bound.
const ATTEST_QUEUE: usize = 4;
/// How many `/provision` requests may wait while the host provisions
/// another, which takes the tenants' lock: as many as a shared host has
/// slots (`lexe-cloud.tenantSlots`), so that every tenant's client can
/// provision at once, as when a new host takes a tier's desktops. The rest
/// are answered 503 at once.
const PROVISION_QUEUE: usize = 4;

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
    pub tenants: Arc<Tenants>,
    /// SHA-256 of the control plane's bearer token, which listing and
    /// sleeping tenants take. Without one, nothing may.
    pub control_token: Option<sha256::Hash>,
    pub sessions: Arc<Sessions>,
    pub vnc: Vnc,
    pub load: Arc<Load>,
}

pub fn router(state: RouterState) -> Router {
    Router::new()
        .route("/attest", shed_load(get(attest), ATTEST_QUEUE))
        .route("/health", get(health))
        .route("/provision", shed_load(post(provision), PROVISION_QUEUE))
        .route("/tenants", get(tenants))
        .route("/tenants/{tenant_id}/sleep", post(sleep))
        .route("/load", get(load))
        .route("/session", post(session::session))
        .route("/tenants/{tenant_id}/desktop", get(desktop::desktop))
        .with_state(state)
}

/// Bounds `route`, whose work is serialized anyway, with the layers
/// lexe-api's `LayerConfig` puts around a whole service: one request at a
/// time, `queue` waiting, and the rest answered 503 at once. Requests share
/// the bound only once the router has its state: until `Router::with_state`,
/// axum layers a handler anew for every request.
fn shed_load<S>(route: MethodRouter<S>, queue: usize) -> MethodRouter<S>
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
            .concurrency_limit(1),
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

async fn provision(
    State(state): State<RouterState>,
    LxJson(request): LxJson<ProvisionRequest>,
) -> Result<LxJson<TenantStatus>, HostdApiError> {
    let status = state.tenants.provision(&request).await?;
    let owner = request.root_secret.derive_user_pk();
    state.sessions.set_owner(request.tenant_id, owner);
    Ok(LxJson(status))
}

async fn tenants(
    State(state): State<RouterState>,
    headers: HeaderMap,
) -> Result<LxJson<Vec<TenantStatus>>, HostdApiError> {
    check_control_token(&state, &headers)?;
    Ok(LxJson(state.tenants.list().await))
}

async fn sleep(
    State(state): State<RouterState>,
    headers: HeaderMap,
    LxPath(tenant_id): LxPath<TenantId>,
) -> Result<LxJson<Empty>, HostdApiError> {
    check_control_token(&state, &headers)?;
    state.tenants.sleep(&tenant_id).await?;
    Ok(LxJson(Empty {}))
}

async fn load(
    State(state): State<RouterState>,
    headers: HeaderMap,
) -> Result<LxJson<LoadReport>, HostdApiError> {
    check_control_token(&state, &headers)?;
    state.load.read().map(LxJson).map_err(HostdApiError::Load)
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

enum HostdApiError {
    /// No or the wrong control-plane bearer token.
    Unauthorized,
    /// hostd has no control token, so nothing may list or sleep tenants.
    ControlDisabled,
    Tenant(TenantError),
    /// The platform could not produce evidence. Logged in full; the client
    /// sees only the outermost context.
    Unavailable(anyhow::Error),
    /// The host's counters could not be read. Logged in full.
    Load(anyhow::Error),
    /// Too many requests wait already.
    AtCapacity,
}

impl From<TenantError> for HostdApiError {
    fn from(e: TenantError) -> Self {
        Self::Tenant(e)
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
                "Tenant control is disabled: hostd has no control token"
                    .to_owned(),
            ),
            Self::Tenant(err) => {
                let kind = match &err {
                    TenantError::WrongRootSecret =>
                        HostdErrorKind::WrongRootSecret,
                    TenantError::NotFound(_) => HostdErrorKind::TenantNotFound,
                    TenantError::Conflict(_) => HostdErrorKind::Conflict,
                    TenantError::NoFreeSlot => HostdErrorKind::NoFreeSlot,
                    TenantError::Failed(_) => HostdErrorKind::TenantFailed,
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
        };
        error_response(kind, msg)
    }
}

/// `kind`'s status, with an [`ErrorResponse`].
pub fn error_response(kind: HostdErrorKind, msg: String) -> Response {
    use HostdErrorKind::*;
    let status = match kind {
        Rejection => StatusCode::BAD_REQUEST,
        AtCapacity | NoFreeSlot | NoEvidence => StatusCode::SERVICE_UNAVAILABLE,
        Unauthorized => StatusCode::UNAUTHORIZED,
        WrongRootSecret | NotOwner | NoSession => StatusCode::FORBIDDEN,
        ControlDisabled | TenantNotFound | NotRunning => StatusCode::NOT_FOUND,
        Conflict => StatusCode::CONFLICT,
        TenantFailed | NoLoad => StatusCode::INTERNAL_SERVER_ERROR,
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
    use lexe_cloud_core::attest::Evidence;
    use lexe_tokio::task::LxTask;
    use tokio::time::Instant;
    use tower::ServiceExt;

    use super::*;
    use crate::{
        load,
        platform::FAKE_EVIDENCE,
        runner::{FakeRunner, Runner},
    };

    const CONTROL_TOKEN: &str = "control-token";

    /// A fake host with one slot. Listing and sleeping tenants take
    /// [`CONTROL_TOKEN`] if `control_enabled`.
    fn fake_router(control_enabled: bool) -> Router {
        router(fake_state(control_enabled))
    }

    fn fake_state(control_enabled: bool) -> RouterState {
        let tenants = Tenants::new(
            vec!["slot1".to_owned()],
            Runner::Fake(FakeRunner::default()),
        );
        RouterState {
            platform: Arc::new(Platform::Fake),
            release: Arc::new(Release {
                version: semver::Version::new(0, 1, 2),
                debug: true,
            }),
            tls_cert: Sha256Digest::new([8; 32]),
            tenants: Arc::new(tenants),
            control_token: control_enabled
                .then(|| sha256::digest(CONTROL_TOKEN.as_bytes())),
            sessions: Arc::new(Sessions::new(session::test::host_key())),
            vnc: Vnc::Fake(([127, 0, 0, 1], 5901).into()),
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

    /// Provisions tenant `01…` with `root_secret`.
    fn provision_request(root_secret: &str) -> Request<Body> {
        post_json(
            "/provision",
            serde_json::json!({
                "tenant_id": "01".repeat(16),
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "expect_existing": false,
                "root_secret": root_secret,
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

    fn sleep_request(tenant_id: &str, token: Option<&str>) -> Request<Body> {
        let uri = format!("/tenants/{tenant_id}/sleep");
        control_request(Method::POST, &uri, token)
    }

    fn tenants_request(token: Option<&str>) -> Request<Body> {
        control_request(Method::GET, "/tenants", token)
    }

    fn load_request(token: Option<&str>) -> Request<Body> {
        control_request(Method::GET, "/load", token)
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
        let route = shed_load(axum::routing::get(quote), ATTEST_QUEUE);
        let router = Router::new().route("/attest", route).with_state(());
        let attest = || Request::get("/attest").body(Body::empty()).unwrap();
        assert_sheds_load(router, attest, ATTEST_QUEUE, held).await;
    }

    /// With a provision holding the tenants' lock, `/provision` requests past
    /// the bound are answered 503 at once, and the ones waiting succeed once
    /// it is released.
    #[tokio::test(start_paused = true)]
    async fn provision_sheds_load() {
        let state = fake_state(false);
        let tenants = state.tenants.clone();
        let held = tenants.hold_ops().await;
        let provision = || provision_request(&"04".repeat(32));
        let router = router(state);
        assert_sheds_load(router, provision, PROVISION_QUEUE, held).await;
    }

    /// With the route's work `held`, one request waits on it and `queue` in
    /// the queue, the next is answered 503 `AtCapacity` at once, and the
    /// waiting ones succeed once `held` is dropped.
    async fn assert_sheds_load<H>(
        router: Router,
        request: impl Fn() -> Request<Body>,
        queue: usize,
        held: H,
    ) {
        let send = || router.clone().oneshot(request());

        // Each settles before the next: paused time advances once every task
        // waits.
        let mut waiting = Vec::new();
        for _ in 0..1 + queue {
            waiting.push(LxTask::spawn("request", send()));
            tokio::time::sleep(Duration::from_secs(1)).await;
        }

        let shed_at = Instant::now();
        let shed = tokio::time::timeout(Duration::from_secs(1), send());
        let (status, json) = into_parts(shed.await.unwrap().unwrap()).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(json["code"], HostdErrorKind::AtCapacity.code(), "{json}");
        assert_eq!(shed_at.elapsed(), Duration::ZERO);

        drop(held);
        for request in waiting {
            let (status, json) =
                into_parts(request.await.unwrap().unwrap()).await;
            assert_eq!(status, StatusCode::OK, "{json}");
        }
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

    #[tokio::test]
    async fn provision_list_and_sleep() {
        let router = fake_router(true);
        let tenant_id = "01".repeat(16);

        let (status, json) =
            send(&router, provision_request(&"04".repeat(32))).await;
        assert_eq!(status, StatusCode::OK, "{json}");
        assert_eq!(json["slot"], "slot1");
        assert_eq!(json["state"], "running");
        let tenants = tenants_request(Some(CONTROL_TOKEN));
        let (status, list) = send(&router, tenants).await;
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
                send(&router, sleep_request(&tenant_id, token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            let (status, _) = send(&router, tenants_request(token)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        let sleep = sleep_request(&tenant_id, Some(CONTROL_TOKEN));
        let (status, json) = send(&router, sleep).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json, serde_json::json!({}));
        let sleep = sleep_request(&tenant_id, Some(CONTROL_TOKEN));
        let (status, _) = send(&router, sleep).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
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

    #[tokio::test]
    async fn control_needs_a_control_token() {
        let router = fake_router(false);
        let sleep = sleep_request(&"01".repeat(16), Some(CONTROL_TOKEN));
        let tenants = tenants_request(Some(CONTROL_TOKEN));
        let load = load_request(Some(CONTROL_TOKEN));
        for request in [sleep, tenants, load] {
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
