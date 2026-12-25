//! The hostd API, served as JSON on a host's attested TLS endpoint:
//!
//! - `GET /attest?nonce=<64 hex chars>`: an
//!   [`AttestationDoc`](crate::attest::AttestationDoc).
//! - `GET /health`: the release the host runs.
//! - `POST /admission`, with the control plane's bearer token:
//!   [`Admission`](crate::admission::Admission) → [`Empty`].
//! - `POST /provision`: [`ProvisionRequest`] → [`ContainerStatus`].
//! - `POST /provision/key`: [`ProvisionKeyRequest`] → [`ProvisionKeyResponse`],
//!   a single-use key to seal a [`ProvisionRequest`] to, for clients that reach
//!   hostd through the control plane's relay.
//! - `POST /provision/sealed`: [`SealedProvisionRequest`] →
//!   [`ContainerStatus`], provisioned as by `POST /provision`.
//! - `GET /tenants`, with the control plane's bearer token:
//!   `Vec<ContainerStatus>`.
//! - `GET /tenants/{tenant_id}`: that container's [`ContainerStatus`].
//! - `POST /tenants/{tenant_id}/sleep`, with the control plane's bearer token:
//!   → [`Empty`].
//! - `POST /service-only/provision/key`: [`ServiceOnlyKeyRequest`] →
//!   [`ServiceOnlyKeyResponse`], a single-use key to seal a
//!   [`ServiceOnlyRequest`] to: a home awake without its desktop, which is its
//!   container service alone, in a service-only slot.
//! - `POST /service-only/provision/sealed`: [`SealedServiceOnlyRequest`] →
//!   [`ServiceOnlyStatus`], once its service has started or failed to.
//! - `GET /service-only`, with the control plane's bearer token:
//!   `Vec<ServiceOnlyStatus>`.
//! - `GET /service-only/{id}`: that home's [`ServiceOnlyStatus`].
//! - `POST /service-only/{id}/sleep`, with the control plane's bearer token: →
//!   [`Empty`].
//! - `GET /load`, with the control plane's bearer token: [`LoadReport`].
//! - `POST /data-disks/{data_disk_id}/lun`, with the control plane's bearer
//!   token: [`DataDiskLun`] → [`Empty`].
//! - `POST /session`: [`SessionRequest`] → [`SessionResponse`], signed by the
//!   container's owner.
//! - `GET /tenants/{tenant_id}/desktop?session=<id>`: the container's desktop,
//!   a WebSocket sealed under the session's key.
//! - `GET /tenants/{tenant_id}/audio?session=<id>` and `GET
//!   /tenants/{tenant_id}/browser?session=<id>`: its sound and its browser
//!   service, likewise, each under a session of its own. A session bound to a
//!   stream opens only that one; the browser opens only a bound one.
//! - On a host with a KMS ([`kms`](crate::kms)): `POST /keys/deposit/key`,
//!   `POST /keys/deposit`, `POST /keys/records`, `POST /keys/release/begin` and
//!   `POST /keys/release`; with the control plane's bearer token, `POST
//!   /keys/kms` → [`Empty`], which makes the host a KMS host, a handoff's `POST
//!   /keys/handoff/begin` and `POST /keys/handoff` on the old KMS host, and
//!   `POST /keys/takeover/begin`, `POST /keys/takeover/key` and `POST
//!   /keys/takeover` on the new, and `POST /keys/forget`; and `GET
//!   /keys/handoffs`.
//!
//! [`ProvisionKeyRequest`]: crate::provision::ProvisionKeyRequest
//! [`ProvisionKeyResponse`]: crate::provision::ProvisionKeyResponse
//! [`SealedProvisionRequest`]: crate::provision::SealedProvisionRequest
//! [`ServiceOnlyKeyRequest`]: crate::provision::ServiceOnlyKeyRequest
//! [`ServiceOnlyKeyResponse`]: crate::provision::ServiceOnlyKeyResponse
//! [`SealedServiceOnlyRequest`]: crate::provision::SealedServiceOnlyRequest
//! [`SessionRequest`]: crate::session::SessionRequest
//! [`SessionResponse`]: crate::session::SessionResponse
//!
//! A failed request answers with a 4xx or 5xx status and an
//! [`ErrorResponse`] whose code is a [`HostdErrorKind`].

use std::{fmt, time::Duration};

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use lexe_crypto::rng::{Crng, RngExt};
use secrecy::{ExposeSecret, Secret};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    admission::DesktopWake,
    ids::{ContainerId, DataDiskId, InstanceId, ServiceOnlyId},
    keys::{HostSecret, RootSecret, ServiceSecret, UserPk},
};

/// The control plane's bearer token for one host, which listing and
/// sleeping its containers and reading its load take. hostd keeps only its
/// SHA-256. Serialized as the string it is.
#[derive(Clone)]
pub struct ControlToken(Secret<String>);

/// Starts a container on the host. As it carries the user's host secret, it is
/// sent only over a TLS connection whose certificate a verified attestation
/// document binds, or sealed to a key that certificate's key signed
/// ([`provision`](crate::provision)).
#[derive(Debug, Serialize, Deserialize)]
pub struct ProvisionRequest {
    #[serde(rename = "tenant_id")]
    pub container_id: ContainerId,
    pub instance_id: InstanceId,
    /// The container's home: the attached disk whose LUKS label is this id, or
    /// else the blank disk the cloud attached for it, which hostd formats.
    /// hostd waits for one if neither is attached yet.
    pub data_disk_id: DataDiskId,
    /// The data disk was provisioned before, so a blank one in its place is
    /// refused rather than formatted into an empty home.
    pub expect_existing: bool,
    /// Who opens the container's desktop: the user key of the root secret the
    /// host secret derives from.
    pub owner: UserPk,
    /// Both volume keys derive from it, and the service's secret. hostd
    /// holds it only until it opens the volumes.
    pub host_secret: HostSecret,
    /// The container service to run for the container, if any.
    pub service: Option<ContainerService>,
    /// How long the request waits before hostd answers.
    #[serde(default)]
    pub wait: ProvisionWait,
}

/// How long a [`ProvisionRequest`] waits. Provisioning goes on to the end
/// either way, even if its client goes.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProvisionWait {
    /// Until the container's desktop accepts connections, or it fails.
    #[default]
    Desktop,
    /// Until the container has its slot and its service, if any, has started.
    /// `GET /tenants/{tenant_id}` follows the rest.
    Claimed,
}

/// A container service for hostd to run for a container, on the host and
/// outside its container: one the host has, by name, with the client's config
/// for it. Deserializing checks both.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "UncheckedContainerService")]
pub struct ContainerService {
    name: String,
    config: serde_json::Value,
}

/// A [`ContainerService`] as it arrives, before its checks.
#[derive(Deserialize)]
struct UncheckedContainerService {
    name: String,
    #[serde(default)]
    config: serde_json::Value,
}

/// Why a [`ContainerService`] is malformed.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum ContainerServiceError {
    #[error("A container service's name is 1 to 32 of a-z, 0-9 and -")]
    BadName,
    #[error("A container service's config is at most 16 KiB of JSON")]
    ConfigTooLarge,
}

/// Starts a home awake without its desktop: its container service alone, in
/// one of the host's service-only slots, with no container, instance or data
/// disk. It carries the service's secret and never the host secret, so the
/// host opens none of the user's disks with it. Sent only sealed
/// ([`provision`](crate::provision)).
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceOnlyRequest {
    id: ServiceOnlyId,
    service: ContainerService,
    service_secret: ServiceSecret,
}

/// A container service as a container's status shows it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ServiceStatus {
    pub name: String,
    /// Whether it ran when the status was read.
    pub running: bool,
}

/// A container on a host, as hostd sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ContainerStatus {
    #[serde(rename = "tenant_id")]
    pub container_id: ContainerId,
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    /// The host's slot the container occupies.
    pub slot: String,
    /// Its container service, if it has one.
    pub service: Option<ServiceStatus>,
    #[serde(flatten)]
    pub state: ContainerState,
    /// When the container entered `state`, in milliseconds since the Unix
    /// epoch.
    pub since: u64,
    /// How long each step of its start took, once the start has ended,
    /// running or failed. Empty before, and from hosts on releases from
    /// before it was reported.
    #[serde(default)]
    pub start_steps: StartSteps,
}

/// Serialized as a `state` field beside [`ContainerStatus`]'s others, plus
/// `message` when failed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ContainerState {
    /// It has its slot, and its service, if any, has started; its data disk
    /// isn't attached yet.
    WaitingForDisk,
    /// Opening its volumes and starting its container and desktop.
    Starting,
    Running,
    /// It failed to start or its container stopped. It keeps its slot until
    /// it is slept or provisioned again.
    Failed {
        message: String,
    },
}

/// The steps of a container's start, in order, each timed from the end of the
/// one before, so that together they time the start from its request.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StartSteps(pub Vec<StepTime>);

/// One step of a container's start, and how long it took.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StepTime {
    pub step: StartStep,
    pub ms: u64,
}

/// A step of a container's start. A start takes them in this order: claim,
/// root, container, disk, queue, home, desktop.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartStep {
    /// Waiting for the host's other starts and stops, claiming a slot, and
    /// starting the container's service, after which its request is answered
    /// if it asked for [`ProvisionWait::Claimed`].
    Claim,
    /// Waiting for its data disk to be attached, once its container has
    /// booted.
    Disk,
    /// Waiting for the host's other starts and stops again.
    Queue,
    /// Opening its data disk, formatting it if it is blank, and mounting it
    /// into its container.
    Home,
    /// Making its instance volume, unless the host has it, waiting for the
    /// host's other starts and stops, and opening and mounting the volume.
    Root,
    /// Starting its container, which ends once the container has booted as
    /// far as it does without its home.
    Container,
    /// Waiting for its container to boot the rest of the way, with its
    /// home, and its desktop to listen.
    Desktop,
    /// One a host on a later release reports.
    #[serde(other)]
    Unknown,
}

/// A home awake without its desktop, as hostd sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ServiceOnlyStatus {
    pub id: ServiceOnlyId,
    /// The host's service-only slot the home occupies.
    pub slot: String,
    pub service: ServiceStatus,
    #[serde(flatten)]
    pub state: ServiceOnlyState,
    /// When the home entered `state`, in milliseconds since the Unix epoch.
    pub since: u64,
}

/// Serialized as a `state` field beside [`ServiceOnlyStatus`]'s others, plus
/// `message` when failed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ServiceOnlyState {
    /// Starting its service.
    Starting,
    /// Its service has started. Whether it runs at the moment, as one that
    /// crashed is restarted, is its `service.running`.
    Running,
    /// Its service failed to start. It keeps its slot until it is slept or
    /// provisioned again.
    Failed { message: String },
}

/// What the host and its containers use, as the kernel counts it.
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

/// What a slot's container uses, from its cgroup, and what it sent.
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

/// Where the control plane attaches a data disk to the host's VM, by which
/// hostd finds a new disk before the cloud's metadata lists it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DataDiskLun {
    /// Below 64. On Azure, the host has the disk at
    /// `/dev/disk/azure/scsi1/lun<lun>`.
    pub lun: u32,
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
    /// hostd has no control token, so nothing may list or sleep containers.
    ControlDisabled = 201,
    /// Not the host secret, so not the root secret, that provisioned the
    /// container or its disk.
    WrongRootSecret = 202,
    /// No such container, nor home awake without its desktop.
    ContainerNotFound = 203,
    /// The request conflicts with the host's containers or disks.
    Conflict = 204,
    NoFreeSlot = 205,
    /// The container failed to start or stop.
    ContainerFailed = 206,
    /// The platform produced no evidence.
    NoEvidence = 207,
    /// The host's counters could not be read.
    NoLoad = 208,
    /// Not signed by the container's owner, or no such container.
    NotOwner = 209,
    /// No such session to open.
    NoSession = 210,
    NotRunning = 211,
    /// The container's desktop could not be reached.
    NoDesktop = 212,
    /// No provision key for the container or home: none was issued, or it
    /// expired or was used.
    NoProvisionKey = 213,
    /// The host has no container service by the request's name, or none
    /// that a home awake without its desktop may run.
    UnknownService = 214,
    /// The container, or home awake without its desktop, was put to sleep.
    /// Its id, new at every wake, is no more.
    ContainerSlept = 215,
    /// hostd is shutting down, so it starts nothing.
    ShuttingDown = 216,
    /// The host runs no KMS.
    NoKms = 217,
    /// The KMS holds no cached key for the owner.
    NoCachedKey = 218,
    /// A release would pass a limit of the KMS's: for the owner, or
    /// for the host it goes to.
    ReleaseLimit = 219,
    /// The host a release is for did not pass the KMS's checks.
    TargetUntrusted = 220,
    /// No sealing key for the owner: none was issued, or it expired or was
    /// used.
    NoSealingKey = 221,
    /// No such release nonce for the owner: none was issued, or it expired
    /// or was used.
    NoReleaseNonce = 222,
    /// The KMS holds as many cached keys as it may, so it takes no new
    /// owner's.
    CacheFull = 223,
    /// The host holds cached keys for the KMS, so it takes no container until
    /// it reboots.
    KmsHost = 224,
    /// The host runs containers, so its KMS takes and gives nothing until it
    /// reboots.
    ContainerHost = 225,
    /// The KMS host handed all it held to another, so it holds nothing and
    /// takes nothing.
    HandedOff = 226,
    /// The KMS host holds a cached key, a record or a link, so it takes over
    /// from no other.
    NotEmpty = 227,
    /// No such handoff nonce or takeover key: none was issued, or it expired
    /// or was used.
    NoHandoff = 228,
    /// The KMS host is taking over from another, so it serves no client
    /// until it has, or its takeover expires: retry in a minute.
    TakingOver = 229,
    /// The host's TPM records neither role, or recording one failed, so it
    /// takes neither: no container, and nothing for the KMS.
    RoleUnrecorded = 230,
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
    /// The reservation this request needs, including its explicit owner.
    pub fn wake(&self) -> DesktopWake {
        DesktopWake {
            owner: self.owner,
            container_id: self.container_id,
            instance_id: self.instance_id,
            data_disk_id: self.data_disk_id,
        }
    }

    /// A request for these ids from the user's root secret: its host secret,
    /// with its user key as the owner. It expects no existing data disk.
    pub fn new(
        container_id: ContainerId,
        instance_id: InstanceId,
        data_disk_id: DataDiskId,
        root_secret: &RootSecret,
    ) -> Self {
        Self {
            container_id,
            instance_id,
            data_disk_id,
            expect_existing: false,
            owner: root_secret.derive_user_pk(),
            host_secret: root_secret.derive_host_secret(),
            service: None,
            wait: ProvisionWait::Desktop,
        }
    }
}

impl ServiceOnlyRequest {
    /// A request to start `service` for home `id`, with the secret that the
    /// service of a container provisioned with `host_secret` gets, so that
    /// the service is the same to itself awake with or without its desktop.
    pub fn new(
        id: ServiceOnlyId,
        service: ContainerService,
        host_secret: &HostSecret,
    ) -> Self {
        let service_secret = host_secret.derive_service_secret(service.name());
        Self {
            id,
            service,
            service_secret,
        }
    }

    pub fn id(&self) -> &ServiceOnlyId {
        &self.id
    }

    pub fn service(&self) -> &ContainerService {
        &self.service
    }

    pub fn service_secret(&self) -> &ServiceSecret {
        &self.service_secret
    }
}

impl ContainerService {
    /// The most of its config, serialized.
    pub const MAX_CONFIG_LEN: usize = 16 * 1024;
    /// The most of its name.
    pub const MAX_NAME_LEN: usize = 32;

    /// The service `name`, as `lexe-cloud.tenantServices` names it, with
    /// `config`, which it reads as `$CREDENTIALS_DIRECTORY/config`.
    pub fn new(
        name: String,
        config: serde_json::Value,
    ) -> Result<Self, ContainerServiceError> {
        let good_name = (1..=Self::MAX_NAME_LEN).contains(&name.len())
            && name
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'));
        if !good_name {
            return Err(ContainerServiceError::BadName);
        }
        let config_len = serde_json::to_vec(&config)
            .expect("A JSON value serializes")
            .len();
        if config_len > Self::MAX_CONFIG_LEN {
            return Err(ContainerServiceError::ConfigTooLarge);
        }
        Ok(Self { name, config })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn config(&self) -> &serde_json::Value {
        &self.config
    }
}

impl fmt::Debug for ContainerService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The config may hold secrets.
        f.debug_struct("ContainerService")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl TryFrom<UncheckedContainerService> for ContainerService {
    type Error = ContainerServiceError;

    fn try_from(
        unchecked: UncheckedContainerService,
    ) -> Result<Self, Self::Error> {
        Self::new(unchecked.name, unchecked.config)
    }
}

impl StartSteps {
    /// How long the steps took in all.
    pub fn total(&self) -> Duration {
        Duration::from_millis(self.0.iter().map(|step| step.ms).sum())
    }
}

/// As `claim 2 ms, disk 1873 ms, ...`.
impl fmt::Display for StartSteps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, StepTime { step, ms }) in self.0.iter().enumerate() {
            let sep = if i == 0 { "" } else { ", " };
            write!(f, "{sep}{step} {ms} ms")?;
        }
        Ok(())
    }
}

impl fmt::Display for StartStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Claim => "claim",
            Self::Disk => "disk",
            Self::Queue => "queue",
            Self::Home => "home",
            Self::Root => "root",
            Self::Container => "container",
            Self::Desktop => "desktop",
            Self::Unknown => "unknown",
        })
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
            container_id: ContainerId::from_array([1; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            expect_existing: true,
            owner: UserPk::new([4; 32]),
            host_secret: HostSecret::new(Secret::new([5; 32])),
            service: Some(
                ContainerService::new(
                    "lexebot".to_owned(),
                    serde_json::json!({ "model": "x" }),
                )
                .unwrap(),
            ),
            wait: ProvisionWait::Claimed,
        };
        let json = serde_json::json!({
            "tenant_id": "01".repeat(16),
            "instance_id": "02".repeat(16),
            "data_disk_id": "03".repeat(16),
            "expect_existing": true,
            "owner": "04".repeat(32),
            "host_secret": "05".repeat(32),
            "service": { "name": "lexebot", "config": { "model": "x" } },
            "wait": "claimed",
        });
        assert_eq!(serde_json::to_value(&request).unwrap(), json);

        let parsed = serde_json::from_value::<ProvisionRequest>(json).unwrap();
        assert_eq!(parsed.data_disk_id, request.data_disk_id);
        assert!(parsed.expect_existing);
        assert_eq!(parsed.owner, request.owner);
        assert_eq!(parsed.host_secret.expose_secret(), &[5; 32]);
        assert_eq!(parsed.service, request.service);
        assert_eq!(parsed.wait, ProvisionWait::Claimed);
        assert!(!format!("{parsed:?}").contains(&"05".repeat(32)));

        // It waits for the desktop unless it says otherwise.
        let mut json = serde_json::to_value(&parsed).unwrap();
        json.as_object_mut().unwrap().remove("wait");
        let parsed = serde_json::from_value::<ProvisionRequest>(json).unwrap();
        assert_eq!(parsed.wait, ProvisionWait::Desktop);
    }

    /// A service's name is 1 to 32 of `[a-z0-9-]`, and its config at most
    /// 16 KiB of JSON, whether made or deserialized. A config may be left
    /// out, as `null`.
    #[test]
    fn container_services_are_checked() {
        use serde_json::{Value, json};

        let parse = serde_json::from_value::<ContainerService>;
        let service = parse(json!({ "name": "bot-d2" })).unwrap();
        assert_eq!(service.name(), "bot-d2");
        assert_eq!(service.config(), &Value::Null);
        parse(json!({ "name": "a".repeat(32) })).unwrap();

        let too_long = "a".repeat(33);
        for name in ["", "Lexebot", "bot_d", "bot d", "lexebot/..", &too_long] {
            let err = ContainerService::new(name.to_owned(), Value::Null);
            assert_eq!(err, Err(ContainerServiceError::BadName), "{name}");
            parse(json!({ "name": name })).unwrap_err();
        }

        // `"..."` adds two bytes to the string.
        let max = ContainerService::MAX_CONFIG_LEN;
        let config = |len: usize| Value::String("x".repeat(len - 2));
        ContainerService::new("lexebot".to_owned(), config(max)).unwrap();
        let err = ContainerService::new("lexebot".to_owned(), config(max + 1));
        assert_eq!(err, Err(ContainerServiceError::ConfigTooLarge));
        parse(json!({ "name": "lexebot", "config": config(max + 1) }))
            .unwrap_err();

        let secret = json!({ "key": "sk-secret" });
        let service =
            ContainerService::new("lexebot".to_owned(), secret).unwrap();
        assert!(!format!("{service:?}").contains("sk-secret"));
    }

    /// Pins the wire format, which the device seals. Fields it doesn't
    /// know, such as a host secret, are refused.
    #[test]
    fn service_only_request_json_snapshot() {
        let host_secret = HostSecret::new(Secret::new([5; 32]));
        let service = ContainerService::new(
            "lexe-bot".to_owned(),
            serde_json::json!({ "model": "x" }),
        )
        .unwrap();
        let request = ServiceOnlyRequest::new(
            ServiceOnlyId::from_array([1; 16]),
            service.clone(),
            &host_secret,
        );
        let secret = host_secret.derive_service_secret("lexe-bot");
        let secret = lexe_hex::hex::encode(secret.expose_secret());
        let json = serde_json::json!({
            "id": "01".repeat(16),
            "service": { "name": "lexe-bot", "config": { "model": "x" } },
            "service_secret": secret,
        });
        assert_eq!(serde_json::to_value(&request).unwrap(), json);

        let parsed =
            serde_json::from_value::<ServiceOnlyRequest>(json.clone()).unwrap();
        assert_eq!(parsed.id(), request.id());
        assert_eq!(parsed.service(), &service);
        assert_eq!(
            parsed.service_secret().expose_secret(),
            request.service_secret().expose_secret(),
        );
        assert!(!format!("{parsed:?}").contains(&secret));

        let mut extra = json;
        extra["host_secret"] = serde_json::json!("05".repeat(32));
        serde_json::from_value::<ServiceOnlyRequest>(extra).unwrap_err();
    }

    /// A home awake without its desktop gets the service secret that the
    /// same service of a container provisioned with the same host secret
    /// gets, and the host secret itself in neither.
    #[test]
    fn service_only_requests_carry_the_service_secret() {
        let root_secret = RootSecret::new(Secret::new([1; 32]));
        let host_secret = root_secret.derive_host_secret();
        let service = ContainerService::new(
            "lexe-bot".to_owned(),
            serde_json::Value::Null,
        )
        .unwrap();
        let request = ServiceOnlyRequest::new(
            ServiceOnlyId::from_array([1; 16]),
            service,
            &host_secret,
        );
        let expected = host_secret.derive_service_secret("lexe-bot");
        assert_eq!(
            request.service_secret().expose_secret(),
            expected.expose_secret(),
        );
        let json = serde_json::to_string(&request).unwrap();
        let h = lexe_hex::hex::encode(host_secret.expose_secret());
        let r = lexe_hex::hex::encode(root_secret.expose_secret());
        assert!(!json.contains(&h) && !json.contains(&r));
    }

    #[test]
    fn service_only_status_json_snapshot() {
        let status = |state| ServiceOnlyStatus {
            id: ServiceOnlyId::from_array([1; 16]),
            slot: "service1".to_owned(),
            service: ServiceStatus {
                name: "lexe-bot".to_owned(),
                running: true,
            },
            state,
            since: 1_762_473_600_000,
        };
        let json = |extra: serde_json::Value| {
            let mut json = serde_json::json!({
                "id": "01".repeat(16),
                "slot": "service1",
                "service": { "name": "lexe-bot", "running": true },
                "since": 1_762_473_600_000_u64,
            });
            json.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            json
        };
        let cases = [
            (
                ServiceOnlyState::Starting,
                json(serde_json::json!({ "state": "starting" })),
            ),
            (
                ServiceOnlyState::Running,
                json(serde_json::json!({ "state": "running" })),
            ),
            (
                ServiceOnlyState::Failed {
                    message: "No such unit".to_owned(),
                },
                json(serde_json::json!({
                    "state": "failed",
                    "message": "No such unit",
                })),
            ),
        ];
        for (state, json) in cases {
            let status = status(state);
            assert_eq!(serde_json::to_value(&status).unwrap(), json);
            let parsed = serde_json::from_value::<ServiceOnlyStatus>(json);
            assert_eq!(parsed.unwrap(), status);
        }
    }

    /// A client provisions with `R`'s host secret and user key, never `R`.
    #[test]
    fn provision_request_from_the_root_secret() {
        let root_secret = RootSecret::new(Secret::new([1; 32]));
        let request = ProvisionRequest::new(
            ContainerId::from_array([1; 16]),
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
    fn data_disk_lun_json_snapshot() {
        let lun = DataDiskLun { lun: 3 };
        let json = serde_json::json!({ "lun": 3 });
        assert_eq!(serde_json::to_value(&lun).unwrap(), json);
        assert_eq!(serde_json::from_value::<DataDiskLun>(json).unwrap(), lun);
    }

    #[test]
    fn container_status_json_snapshot() {
        let start_steps = StartSteps(vec![
            StepTime {
                step: StartStep::Claim,
                ms: 2,
            },
            StepTime {
                step: StartStep::Disk,
                ms: 1873,
            },
        ]);
        assert_eq!(start_steps.to_string(), "claim 2 ms, disk 1873 ms");
        assert_eq!(start_steps.total(), Duration::from_millis(1875));
        let status = |state| ContainerStatus {
            container_id: ContainerId::from_array([1; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            slot: "slot1".to_owned(),
            service: Some(ServiceStatus {
                name: "lexebot".to_owned(),
                running: true,
            }),
            state,
            since: 1_762_473_600_000,
            start_steps: start_steps.clone(),
        };
        let json = |extra: serde_json::Value| {
            let mut json = serde_json::json!({
                "tenant_id": "01".repeat(16),
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "slot": "slot1",
                "service": { "name": "lexebot", "running": true },
                "since": 1_762_473_600_000_u64,
                "start_steps": [
                    { "step": "claim", "ms": 2 },
                    { "step": "disk", "ms": 1873 },
                ],
            });
            json.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            json
        };

        let cases = [
            (
                ContainerState::WaitingForDisk,
                json(serde_json::json!({"state": "waiting_for_disk"})),
            ),
            (
                ContainerState::Starting,
                json(serde_json::json!({"state": "starting"})),
            ),
            (
                ContainerState::Running,
                json(serde_json::json!({"state": "running"})),
            ),
            (
                ContainerState::Failed {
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
            let parsed =
                serde_json::from_value::<ContainerStatus>(json.clone());
            assert_eq!(parsed.unwrap(), status);

            // A host on an older release reports no steps.
            let mut older = json.clone();
            older.as_object_mut().unwrap().remove("start_steps");
            let parsed =
                serde_json::from_value::<ContainerStatus>(older).unwrap();
            assert_eq!(parsed.start_steps, StartSteps::default());

            // And a reader on one passes over them, even as its state, which
            // takes the fields its status doesn't name, is a flattened enum.
            #[derive(Deserialize)]
            struct OlderStatus {
                #[serde(flatten)]
                state: ContainerState,
                since: u64,
            }
            let parsed = serde_json::from_value::<OlderStatus>(json).unwrap();
            assert_eq!(parsed.state, status.state);
            assert_eq!(parsed.since, status.since);
        }
    }

    /// A step that a host on a later release reports reads as unknown.
    #[test]
    fn unknown_start_steps_parse() {
        let json = serde_json::json!([{ "step": "later", "ms": 1 }]);
        let steps = serde_json::from_value::<StartSteps>(json).unwrap();
        let unknown = StepTime {
            step: StartStep::Unknown,
            ms: 1,
        };
        assert_eq!(steps.0, [unknown]);
    }
}
