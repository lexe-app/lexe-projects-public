//! The hostd API, served as JSON on a host's attested TLS endpoint:
//!
//! - `GET /attest?nonce=<64 hex chars>`: an
//!   [`AttestationDoc`](crate::attest::AttestationDoc).
//! - `GET /health`: the release the host runs.
//! - `POST /provision`: [`ProvisionRequest`] → [`TenantStatus`].
//! - `GET /tenants`, with the control plane's bearer token:
//!   `Vec<TenantStatus>`.
//! - `POST /tenants/{tenant_id}/sleep`, with the control plane's bearer token:
//!   → [`Empty`].
//! - `POST /session`: [`SessionRequest`] → [`SessionResponse`], signed by the
//!   tenant's owner.
//! - `GET /tenants/{tenant_id}/desktop?session=<id>`: the tenant's desktop, a
//!   WebSocket sealed under the session's key.
//!
//! [`SessionRequest`]: crate::session::SessionRequest
//! [`SessionResponse`]: crate::session::SessionResponse
//!
//! A failed request answers with a 4xx or 5xx status and an
//! [`ErrorResponse`].

use serde::{Deserialize, Serialize};

use crate::{
    ids::{DataDiskId, InstanceId, TenantId},
    keys::RootSecret,
};

/// Starts a tenant on the host. Sent only over a TLS connection whose
/// certificate a verified attestation document binds, as it carries the
/// user's root secret.
#[derive(Debug, Serialize, Deserialize)]
pub struct ProvisionRequest {
    pub tenant_id: TenantId,
    pub instance_id: InstanceId,
    /// The tenant's home. hostd finds the attached disk whose LUKS label is
    /// this id, or else formats the one blank disk attached.
    pub data_disk_id: DataDiskId,
    /// The data disk was provisioned before, so a blank one in its place is
    /// refused rather than formatted into an empty home.
    pub expect_existing: bool,
    /// Both volume keys derive from it. hostd holds it only while it opens
    /// the volumes.
    pub root_secret: RootSecret,
}

/// A tenant on a host, as hostd sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TenantStatus {
    pub tenant_id: TenantId,
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    /// The host's tenant slot (container) the tenant occupies.
    pub slot: String,
    #[serde(flatten)]
    pub state: TenantState,
    /// When the tenant entered `state`, in milliseconds since the Unix
    /// epoch.
    pub since: u64,
}

/// Serialized as a `state` field beside [`TenantStatus`]'s others, plus
/// `message` when failed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TenantState {
    /// Opening its volumes and starting its container.
    Provisioning,
    Running,
    /// It failed to start or its container stopped. It keeps its slot until
    /// it is slept or provisioned again.
    Failed {
        message: String,
    },
}

/// The body of every error response.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: String,
}

/// An empty body: `{}`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Empty {}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use secrecy::{ExposeSecret, Secret};

    use super::*;

    /// Pins the wire format, which the control plane and the web client
    /// read.
    #[test]
    fn provision_request_json_snapshot() {
        let request = ProvisionRequest {
            tenant_id: TenantId::from_array([1; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            expect_existing: true,
            root_secret: RootSecret::new(Secret::new([4; 32])),
        };
        let json = serde_json::json!({
            "tenant_id": "01".repeat(16),
            "instance_id": "02".repeat(16),
            "data_disk_id": "03".repeat(16),
            "expect_existing": true,
            "root_secret": "04".repeat(32),
        });
        assert_eq!(serde_json::to_value(&request).unwrap(), json);

        let parsed = serde_json::from_value::<ProvisionRequest>(json).unwrap();
        assert_eq!(parsed.data_disk_id, request.data_disk_id);
        assert!(parsed.expect_existing);
        assert_eq!(parsed.root_secret.expose_secret(), &[4; 32]);
        assert!(!format!("{parsed:?}").contains(&"04".repeat(32)));
    }

    #[test]
    fn tenant_status_json_snapshot() {
        let status = |state| TenantStatus {
            tenant_id: TenantId::from_array([1; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            slot: "slot1".to_owned(),
            state,
            since: 1_762_473_600_000,
        };
        let json = |extra: serde_json::Value| {
            let mut json = serde_json::json!({
                "tenant_id": "01".repeat(16),
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "slot": "slot1",
                "since": 1_762_473_600_000_u64,
            });
            json.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            json
        };

        let cases = [
            (
                TenantState::Running,
                json(serde_json::json!({"state": "running"})),
            ),
            (
                TenantState::Failed {
                    message: "Container stopped".to_owned(),
                },
                json(serde_json::json!({
                    "state": "failed",
                    "message": "Container stopped",
                })),
            ),
        ];
        for (state, json) in cases {
            let status = status(state);
            assert_eq!(serde_json::to_value(&status).unwrap(), json);
            let parsed = serde_json::from_value::<TenantStatus>(json);
            assert_eq!(parsed.unwrap(), status);
        }
    }
}
