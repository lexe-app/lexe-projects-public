//! The HTTP API on the attested TLS endpoint.
//!
//! - `GET /attest?nonce=<64 hex chars>`: an [`AttestationDoc`] whose evidence
//!   signs the nonce and this endpoint's TLS certificate.
//! - `GET /health`: the [`Release`] the host runs.
//!
//! Errors render as `{"error": "<message>"}`.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Query, State, rejection::QueryRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use lexe_cloud_core::{
    attest::{self, AttestationDoc, Nonce},
    measure::Sha256Digest,
};
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::platform::Platform;

/// `/etc/lexe-cloud/release.json`, which the image's Nix module writes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: Version,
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
}

pub fn router(state: RouterState) -> Router {
    Router::new()
        .route("/attest", get(attest))
        .route("/health", get(health))
        .with_state(state)
}

#[derive(Deserialize)]
struct AttestQuery {
    nonce: Nonce,
}

async fn attest(
    State(state): State<RouterState>,
    query: Result<Query<AttestQuery>, QueryRejection>,
) -> Result<Json<AttestationDoc>, HostdApiError> {
    let Query(AttestQuery { nonce }) =
        query.map_err(|e| HostdApiError::BadRequest(e.body_text()))?;
    let qualifying_data = attest::qualifying_data(&nonce, &state.tls_cert);
    let evidence = state
        .platform
        .evidence(&qualifying_data)
        .await
        .map_err(HostdApiError::Unavailable)?;
    Ok(Json(AttestationDoc {
        version: AttestationDoc::VERSION,
        release: state.release.version.clone(),
        nonce,
        tls_cert: state.tls_cert,
        evidence,
    }))
}

async fn health(State(state): State<RouterState>) -> Json<Release> {
    Json(state.release.as_ref().clone())
}

enum HostdApiError {
    BadRequest(String),
    /// The platform could not produce evidence. Logged in full; the client
    /// sees only the outermost context.
    Unavailable(anyhow::Error),
}

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

impl IntoResponse for HostdApiError {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Self::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg),
            Self::Unavailable(err) => {
                tracing::error!("No evidence: {err:#}");
                (StatusCode::SERVICE_UNAVAILABLE, err.to_string())
            }
        };
        (status, Json(ErrorBody { error })).into_response()
    }
}

#[cfg(test)]
mod test {
    use axum::{body::Body, http::Request};
    use lexe_cloud_core::attest::Evidence;
    use tower::ServiceExt;

    use super::*;
    use crate::platform::FAKE_EVIDENCE;

    fn fake_router() -> Router {
        router(RouterState {
            platform: Arc::new(Platform::Fake),
            release: Arc::new(Release {
                version: Version::new(0, 1, 2),
                debug: true,
            }),
            tls_cert: Sha256Digest::new([8; 32]),
        })
    }

    async fn get(uri: &str) -> (StatusCode, serde_json::Value) {
        let request = Request::get(uri).body(Body::empty()).unwrap();
        let response = fake_router().oneshot(request).await.unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn attest_with_fake_platform() {
        let nonce = "07".repeat(32);
        let (status, json) = get(&format!("/attest?nonce={nonce}")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["nonce"], nonce);
        assert_eq!(json["tls-cert"], "08".repeat(32));
        assert_eq!(json["evidence"]["platform"], "azure-cvm");

        let doc = serde_json::from_value::<AttestationDoc>(json).unwrap();
        assert_eq!(doc.version, AttestationDoc::VERSION);
        assert_eq!(doc.release, Version::new(0, 1, 2));
        assert_eq!(doc.nonce, Nonce::new([7; 32]));
        let Evidence::AzureCvm(evidence) = doc.evidence else {
            panic!("not Azure-shaped");
        };
        assert_eq!(evidence.td_quote, FAKE_EVIDENCE);
        assert_eq!(evidence.tpm_quote.attest, FAKE_EVIDENCE);
        assert!(evidence.tpm_quote.azure_cvm_measurements().is_some());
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
            assert!(json["error"].is_string(), "{uri}");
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
