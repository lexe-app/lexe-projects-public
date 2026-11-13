//! The hostd API, served as JSON on a host's attested TLS endpoint:
//!
//! - `GET /attest?nonce=<64 hex chars>`: an
//!   [`AttestationDoc`](crate::attest::AttestationDoc).
//! - `GET /health`: the release the host runs.
//! - `POST /provision`: [`ProvisionRequest`] → [`TenantStatus`].
//! - `POST /provision/key`: [`ProvisionKeyRequest`] → [`ProvisionKeyResponse`],
//!   a single-use key to seal a [`ProvisionRequest`] to, for clients that reach
//!   hostd through the control plane's relay.
//! - `POST /provision/sealed`: [`SealedProvisionRequest`] → [`TenantStatus`],
//!   provisioned as by `POST /provision`.
//! - `GET /tenants`, with the control plane's bearer token:
//!   `Vec<TenantStatus>`.
//! - `POST /tenants/{tenant_id}/sleep`, with the control plane's bearer token:
//!   → [`Empty`].
//! - `GET /load`, with the control plane's bearer token: [`LoadReport`].
//! - `POST /session`: [`SessionRequest`] → [`SessionResponse`], signed by the
//!   tenant's owner.
//! - `GET /tenants/{tenant_id}/desktop?session=<id>`: the tenant's desktop, a
//!   WebSocket sealed under the session's key.
//!
//! [`ProvisionKeyRequest`]: crate::provision::ProvisionKeyRequest
//! [`ProvisionKeyResponse`]: crate::provision::ProvisionKeyResponse
//! [`SealedProvisionRequest`]: crate::provision::SealedProvisionRequest
//! [`SessionRequest`]: crate::session::SessionRequest
//! [`SessionResponse`]: crate::session::SessionResponse
//!
//! A failed request answers with a 4xx or 5xx status and an
//! [`ErrorResponse`] whose code is a [`HostdErrorKind`].

use std::fmt;

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use lexe_crypto::rng::{Crng, RngExt};
use secrecy::{ExposeSecret, Secret};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    ids::{DataDiskId, InstanceId, TenantId},
    keys::{HostSecret, RootSecret, UserPk},
};

/// The control plane's bearer token for one host, which listing and
/// sleeping its tenants and reading its load take. hostd keeps only its
/// SHA-256. Serialized as the string it is.
#[derive(Clone)]
pub struct ControlToken(Secret<String>);

/// Starts a tenant on the host. As it carries the user's host secret, it is
/// sent only over a TLS connection whose certificate a verified attestation
/// document binds, or sealed to a key that certificate's key signed
/// ([`provision`](crate::provision)).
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
    /// Who opens the tenant's desktop: the user key of the root secret the
    /// host secret derives from.
    pub owner: UserPk,
    /// Both volume keys derive from it. hostd holds it only until it opens
    /// the volumes.
    pub host_secret: HostSecret,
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

/// What the host and its tenants' containers use, as the kernel counts it.
/// CPU times only grow, so a reader takes rates between two reports.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LoadReport {
    /// The host's CPU time since boot, summed over its CPUs, in
    /// microseconds: busy, and in all.
    pub cpu_busy_usec: u64,
    pub cpu_total_usec: u64,
    pub mem_total_bytes: u64,
    /// What could be allocated without swapping, the kernel's
    /// `MemAvailable`.
    pub mem_available_bytes: u64,
    /// Each slot whose container runs.
    pub slots: Vec<SlotLoad>,
}

/// What a tenant slot's container uses, from its cgroup, and what it sent.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SlotLoad {
    pub slot: String,
    /// CPU time since the container started, in microseconds.
    pub cpu_usec: u64,
    pub mem_bytes: u64,
    /// The bytes the container has sent since it started, its desktop
    /// stream to hostd included, as they arrive at the host's end of its
    /// veth: before the bandwidth ceiling's policer, so what the ceiling
    /// drops counts too. `None` for a slot without a veth, as in dev, and
    /// from hosts on releases from before it was reported.
    pub sent_bytes: Option<u64>,
}

/// The body of every error response, serialized as lexe-api's
/// `ErrorResponse` is, which depends on C bindings this crate can't take.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ErrorResponse {
    /// A [`HostdErrorKind`].
    pub code: ErrorCode,
    pub msg: String,
}

/// lexe-api's `ErrorCode`.
pub type ErrorCode = u16;

/// What failed, as an [`ErrorResponse`]'s code. lexe-api's common kinds keep
/// their codes. hostd's own start at 200, clear of the control plane's, as
/// its relay passes hostd's errors through.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum HostdErrorKind {
    /// lexe-api's `Rejection`: a malformed request.
    Rejection = 7,
    /// lexe-api's `AtCapacity`: too many requests wait; retry later.
    AtCapacity = 8,
    /// No or the wrong control token.
    Unauthorized = 200,
    /// hostd has no control token, so nothing may list or sleep tenants.
    ControlDisabled = 201,
    /// Not the host secret, so not the root secret, that provisioned the
    /// tenant or its disk.
    WrongRootSecret = 202,
    TenantNotFound = 203,
    /// The request conflicts with the host's tenants or disks.
    Conflict = 204,
    NoFreeSlot = 205,
    /// The tenant failed to start or stop.
    TenantFailed = 206,
    /// The platform produced no evidence.
    NoEvidence = 207,
    /// The host's counters could not be read.
    NoLoad = 208,
    /// Not signed by the tenant's owner, or no such tenant.
    NotOwner = 209,
    /// No such session to open.
    NoSession = 210,
    NotRunning = 211,
    /// The tenant's desktop could not be reached.
    NoDesktop = 212,
    /// No provision key for the tenant: none was issued, or it expired or
    /// was used.
    NoProvisionKey = 213,
}

/// An empty body: `{}`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Empty {}

impl ErrorResponse {
    pub fn new(kind: HostdErrorKind, msg: impl Into<String>) -> Self {
        Self {
            code: kind.code(),
            msg: msg.into(),
        }
    }
}

impl ProvisionRequest {
    /// A request for these ids from the user's root secret: its host secret,
    /// with its user key as the owner. It expects no existing data disk.
    pub fn new(
        tenant_id: TenantId,
        instance_id: InstanceId,
        data_disk_id: DataDiskId,
        root_secret: &RootSecret,
    ) -> Self {
        Self {
            tenant_id,
            instance_id,
            data_disk_id,
            expect_existing: false,
            owner: root_secret.derive_user_pk(),
            host_secret: root_secret.derive_host_secret(),
        }
    }
}

impl HostdErrorKind {
    pub const fn code(self) -> ErrorCode {
        self as ErrorCode
    }
}

impl ControlToken {
    pub fn new(token: String) -> Self {
        Self(Secret::new(token))
    }

    /// A fresh token: 32 random bytes, base64url without padding.
    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self::new(BASE64_URL_SAFE_NO_PAD.encode(rng.gen_bytes::<32>()))
    }
}

impl ExposeSecret<String> for ControlToken {
    fn expose_secret(&self) -> &String {
        self.0.expose_secret()
    }
}

impl Serialize for ControlToken {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.expose_secret())
    }
}

impl<'de> Deserialize<'de> for ControlToken {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self::new)
    }
}

impl fmt::Debug for ControlToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Avoid formatting secrets.
        f.write_str("ControlToken(..)")
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use lexe_crypto::rng::SysRng;

    use super::*;

    /// Pins the error shape, lexe-api's, which the control plane, the
    /// client and the web client read.
    #[test]
    fn error_response_json_snapshot() {
        let error = ErrorResponse::new(HostdErrorKind::NoSession, "No session");
        let json = serde_json::json!({ "code": 210, "msg": "No session" });
        assert_eq!(serde_json::to_value(&error).unwrap(), json);
        let parsed = serde_json::from_value::<ErrorResponse>(json).unwrap();
        assert_eq!(parsed, error);
    }

    /// A control token serializes as the plain string it is, and never
    /// formats.
    #[test]
    fn control_token_is_a_plain_string_that_never_formats() {
        let token = ControlToken::from_rng(&mut SysRng::new());
        let plain = token.expose_secret().clone();
        assert_eq!(plain.len(), 43);
        let json = serde_json::to_value(&token).unwrap();
        assert_eq!(json, serde_json::json!(plain));
        let parsed = serde_json::from_value::<ControlToken>(json).unwrap();
        assert_eq!(parsed.expose_secret(), &plain);
        assert_eq!(format!("{token:?}"), "ControlToken(..)");
    }

    /// Pins the wire format, which the control plane and the web client
    /// read.
    #[test]
    fn provision_request_json_snapshot() {
        let request = ProvisionRequest {
            tenant_id: TenantId::from_array([1; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            expect_existing: true,
            owner: UserPk::new([4; 32]),
            host_secret: HostSecret::new(Secret::new([5; 32])),
        };
        let json = serde_json::json!({
            "tenant_id": "01".repeat(16),
            "instance_id": "02".repeat(16),
            "data_disk_id": "03".repeat(16),
            "expect_existing": true,
            "owner": "04".repeat(32),
            "host_secret": "05".repeat(32),
        });
        assert_eq!(serde_json::to_value(&request).unwrap(), json);

        let parsed = serde_json::from_value::<ProvisionRequest>(json).unwrap();
        assert_eq!(parsed.data_disk_id, request.data_disk_id);
        assert!(parsed.expect_existing);
        assert_eq!(parsed.owner, request.owner);
        assert_eq!(parsed.host_secret.expose_secret(), &[5; 32]);
        assert!(!format!("{parsed:?}").contains(&"05".repeat(32)));
    }

    /// A client provisions with `R`'s host secret and user key, never `R`.
    #[test]
    fn provision_request_from_the_root_secret() {
        let root_secret = RootSecret::new(Secret::new([1; 32]));
        let request = ProvisionRequest::new(
            TenantId::from_array([1; 16]),
            InstanceId::from_array([2; 16]),
            DataDiskId::from_array([3; 16]),
            &root_secret,
        );
        assert_eq!(request.owner, root_secret.derive_user_pk());
        let host_secret = root_secret.derive_host_secret();
        assert_eq!(
            request.host_secret.expose_secret(),
            host_secret.expose_secret(),
        );
        let json = serde_json::to_string(&request).unwrap();
        let r = lexe_hex::hex::encode(root_secret.expose_secret());
        assert!(!json.contains(&r));
    }

    #[test]
    fn load_report_json_snapshot() {
        let report = LoadReport {
            cpu_busy_usec: 1,
            cpu_total_usec: 2,
            mem_total_bytes: 3,
            mem_available_bytes: 4,
            slots: vec![SlotLoad {
                slot: "slot1".to_owned(),
                cpu_usec: 5,
                mem_bytes: 6,
                sent_bytes: Some(7),
            }],
        };
        let mut json = serde_json::json!({
            "cpu_busy_usec": 1,
            "cpu_total_usec": 2,
            "mem_total_bytes": 3,
            "mem_available_bytes": 4,
            "slots": [{
                "slot": "slot1",
                "cpu_usec": 5,
                "mem_bytes": 6,
                "sent_bytes": 7,
            }],
        });
        assert_eq!(serde_json::to_value(&report).unwrap(), json);
        let parsed = serde_json::from_value::<LoadReport>(json.clone());
        assert_eq!(parsed.unwrap(), report);

        // A host on an older release sends none.
        json["slots"][0]
            .as_object_mut()
            .unwrap()
            .remove("sent_bytes");
        let parsed = serde_json::from_value::<LoadReport>(json).unwrap();
        assert_eq!(parsed.slots[0].sent_bytes, None);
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
