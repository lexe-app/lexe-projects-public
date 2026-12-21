//! The control plane's HTTP API models, under `/api/v1`.
//!
//! A user proves they hold `R` by signing with the key pair derived from it
//! ([`RootSecret::derive_user_key_pair`]): a signed signup creates the
//! account, and a signed auth request mints a short-lived bearer token,
//! which every other endpoint takes as `Authorization: Bearer <token>`. A
//! signed sponsor grant lets a sponsor create the user's desktop, and a
//! signed sponsor succession moves a sponsor to a new key.
//!
//! Signatures cover plain bytes, not a canonical serialization, so that any
//! language can produce them: an ed25519 signature over the payload's
//! [`domain`](SignedPayload::domain) followed by its JSON exactly as sent.
//!
//! That JSON also names the site the request is sent to, in the member
//! `site` ([`SiteName`]): the host of the address the client dials, and
//! `:port` when the address has one, as `app.lexe.cloud` or
//! `localhost:3100`. A client takes it from the address it was given, never
//! from anything a server says. A server refuses a request signed for
//! another site, so that one signed for staging never acts on prod; and,
//! once it requires one, a request that names none
//! ([`SignedRequest::verify_for`]).
//!
//! [`RootSecret::derive_user_key_pair`]: crate::keys::RootSecret::derive_user_key_pair

use std::{fmt, str::FromStr};

use lexe_crypto::ed25519;
use serde::{Deserialize, Serialize};
use serde_with::{DisplayFromStr, serde_as};

use crate::{
    attest::Nonce,
    hostd_api,
    ids::{ContainerId, DataDiskId, HostId, InstanceId, ServiceOnlyId},
    keys::UserPk,
    kms::{CertKey, KmsHostId},
    log::{LogEntry, SignedNote},
    measure::{Measurements, Sha256Digest},
    release::ImageRelease,
};

// --- Signed requests --- //

/// The body of `POST /api/v1/signup` and `POST /api/v1/auth`, a sponsor's
/// grant, and a sponsor's successor: a [`SignedPayload`] and the user's
/// signature over it.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SignedRequest {
    pub user_pk: UserPk,
    /// A [`SignedPayload`] as JSON: the exact string that was signed.
    pub payload: String,
    /// `user_pk`'s signature over the payload's domain followed by
    /// `payload`. Hex.
    #[serde_as(as = "DisplayFromStr")]
    pub sig: ed25519::Signature,
}

/// What a [`SignedRequest`] asks for, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SignedPayload {
    Signup(SignupRequest),
    Auth(AuthRequest),
    SponsorGrant(SponsorGrant),
    SponsorSuccession(SponsorSuccession),
}

/// Creates the account for `user_pk`.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct SignupRequest {
    pub user_pk: UserPk,
    /// Unix seconds.
    pub issued_at: u64,
    /// For receipts and notices, if the user wants them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// An invite's code ([`NewInvite::code`]), which signs up a key that
    /// sign-up's whitelist doesn't admit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite: Option<String>,
}

/// Mints a bearer token for `user_pk`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AuthRequest {
    pub user_pk: UserPk,
    /// Unix seconds.
    pub issued_at: u64,
    /// How long the token lives, at most [`Self::MAX_LIFETIME_SECS`].
    pub lifetime_secs: u32,
}

/// Agrees that `sponsor_pk` creates `user_pk`'s desktop and pays for it.
/// The user gives it to the sponsor, which sends it with
/// `POST /api/v1/sponsor/desktops`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SponsorGrant {
    pub user_pk: UserPk,
    /// Unix seconds.
    pub issued_at: u64,
    pub sponsor_pk: UserPk,
}

/// Agrees that `user_pk`, a key with no account, takes over the sponsor
/// `sponsor_pk`, proving that its secret is held. The sponsor sends it with
/// `POST /api/v1/sponsor/rotate`, or an admin, for a sponsor whose secret
/// leaked.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SponsorSuccession {
    pub user_pk: UserPk,
    /// Unix seconds.
    pub issued_at: u64,
    pub sponsor_pk: UserPk,
}

/// The name of the site a [`SignedRequest`] is sent to, as in its address:
/// the host, and `:port` when the address has one, as `staging.lexe.cloud`,
/// `app.lexe.cloud` or `localhost:3100`. 1 to 255 bytes of ASCII lowercase
/// letters, digits, `.`, `-`, `:`, `[` and `]`.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SiteName(String);

/// Why a string is not a [`SiteName`].
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error(
    "A site name is 1 to {} bytes of a-z, 0-9, '.', '-', ':', '[' and ']'",
    SiteName::MAX_LEN
)]
pub struct InvalidSiteName;

/// The [`SiteName`]s a server answers to, and whether it still takes a
/// [`SignedRequest`] that names none, as an older client signs it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SiteNames {
    pub names: Vec<SiteName>,
    pub takes_unnamed: bool,
}

/// Why a [`SignedRequest`] was rejected.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum InvalidRequest {
    #[error("Malformed payload: {0}")]
    Malformed(String),
    #[error("Invalid signature")]
    BadSignature,
    #[error("The payload's user_pk is not the signer's")]
    SignerMismatch,
    #[error(
        "Stale request: issued_at must be within {} seconds of the server's \
         clock",
        SignedRequest::MAX_CLOCK_SKEW_SECS
    )]
    Stale,
    #[error("Signed for another site")]
    WrongSite,
    #[error("This request names no site. Update the app that signed it.")]
    NoSite,
}

impl SignedRequest {
    /// How far `issued_at` may be from the server's clock.
    pub const MAX_CLOCK_SKEW_SECS: u64 = 5 * 60;

    /// Signs `payload` with `key_pair`, the user key pair, naming no site,
    /// as an older client does: a server may refuse it
    /// ([`Self::verify_for`]). [`Self::sign_for`] names the site.
    pub fn sign(key_pair: &ed25519::KeyPair, payload: &SignedPayload) -> Self {
        let json = serde_json::to_string(payload).expect("Payloads serialize");
        Self::sign_json(key_pair, payload, json)
    }

    /// Signs `payload` with `key_pair`, the user key pair, for `site`, the
    /// site it is sent to: the payload's JSON with the member `site` added.
    pub fn sign_for(
        key_pair: &ed25519::KeyPair,
        payload: &SignedPayload,
        site: &SiteName,
    ) -> Self {
        let json = serde_json::to_string(&SiteSigned { payload, site })
            .expect("Payloads serialize");
        Self::sign_json(key_pair, payload, json)
    }

    /// Signs `json`, `payload` as sent, over `payload`'s domain.
    fn sign_json(
        key_pair: &ed25519::KeyPair,
        payload: &SignedPayload,
        json: String,
    ) -> Self {
        let sig = key_pair.sign_raw(&payload.signed_message(&json));
        Self {
            user_pk: UserPk::from(*key_pair.public_key()),
            payload: json,
            sig,
        }
    }

    /// The payload, if `user_pk` signed it, it names `user_pk`, and it was
    /// issued within [`Self::MAX_CLOCK_SKEW_SECS`] of `now` (unix seconds).
    /// It doesn't look at the site the request names: a server checks that
    /// with [`Self::verify_for`].
    pub fn verify(&self, now: u64) -> Result<SignedPayload, InvalidRequest> {
        let payload = serde_json::from_str::<SignedPayload>(&self.payload)
            .map_err(|e| InvalidRequest::Malformed(e.to_string()))?;
        let message = payload.signed_message(&self.payload);
        ed25519::verify::signed_bytes_by_signer(
            self.user_pk.as_ed25519(),
            &message,
            &self.sig,
        )
        .map_err(|_| InvalidRequest::BadSignature)?;

        let (user_pk, issued_at) = match &payload {
            SignedPayload::Signup(req) => (req.user_pk, req.issued_at),
            SignedPayload::Auth(req) => (req.user_pk, req.issued_at),
            SignedPayload::SponsorGrant(grant) =>
                (grant.user_pk, grant.issued_at),
            SignedPayload::SponsorSuccession(succession) =>
                (succession.user_pk, succession.issued_at),
        };
        if user_pk != self.user_pk {
            return Err(InvalidRequest::SignerMismatch);
        }
        if issued_at.abs_diff(now) > Self::MAX_CLOCK_SKEW_SECS {
            return Err(InvalidRequest::Stale);
        }
        Ok(payload)
    }

    /// [`Self::verify`], then the site the request names, read from the
    /// same signed string: one of `sites.names` passes, and another fails;
    /// none passes only if `sites.takes_unnamed`.
    pub fn verify_for(
        &self,
        now: u64,
        sites: &SiteNames,
    ) -> Result<SignedPayload, InvalidRequest> {
        let payload = self.verify(now)?;
        // Fails if the member is there twice.
        let SiteOf { site } = serde_json::from_str(&self.payload)
            .map_err(|e| InvalidRequest::Malformed(e.to_string()))?;
        match site {
            Some(site) if sites.names.contains(&site) => Ok(payload),
            Some(_) => Err(InvalidRequest::WrongSite),
            None if sites.takes_unnamed => Ok(payload),
            None => Err(InvalidRequest::NoSite),
        }
    }
}

/// A payload's JSON as [`SignedRequest::sign_for`] signs it: its members,
/// then `site`.
#[derive(Serialize)]
struct SiteSigned<'a> {
    #[serde(flatten)]
    payload: &'a SignedPayload,
    site: &'a SiteName,
}

/// The site a payload's JSON names, if any.
#[derive(Deserialize)]
struct SiteOf {
    site: Option<SiteName>,
}

impl SiteName {
    pub const MAX_LEN: usize = 255;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for SiteName {
    type Err = InvalidSiteName;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        Self::try_from(name.to_owned())
    }
}

impl TryFrom<String> for SiteName {
    type Error = InvalidSiteName;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        let allowed = |b: u8| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || b".-:[]".contains(&b)
        };
        let len_ok = (1..=Self::MAX_LEN).contains(&name.len());
        if !len_ok || !name.bytes().all(allowed) {
            return Err(InvalidSiteName);
        }
        Ok(Self(name))
    }
}

impl From<SiteName> for String {
    fn from(name: SiteName) -> Self {
        name.0
    }
}

impl SignedPayload {
    /// Prefixes the signed bytes, so that a signature over one kind of
    /// payload never verifies as another.
    pub fn domain(&self) -> &'static [u8] {
        match self {
            Self::Signup(_) => b"lexe.cloud/signup/v1",
            Self::Auth(_) => b"lexe.cloud/auth/v1",
            Self::SponsorGrant(_) => b"lexe.cloud/sponsor_grant/v1",
            Self::SponsorSuccession(_) => b"lexe.cloud/sponsor_succession/v1",
        }
    }

    /// What the user signs: the domain, then the payload's JSON.
    fn signed_message(&self, json: &str) -> Vec<u8> {
        [self.domain(), json.as_bytes()].concat()
    }
}

impl AuthRequest {
    pub const MAX_LIFETIME_SECS: u32 = 10 * 60;
}

// --- Account --- //

/// `POST /api/v1/auth`'s response.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct AuthResponse {
    /// 32 random bytes, base64url without padding.
    pub token: String,
    /// Unix seconds.
    pub expires_at: u64,
}

/// `GET /api/v1/me`: the caller's account.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub user_pk: UserPk,
    /// For receipts, once verified.
    pub email: Option<String>,
    /// Whether a code mailed to `email` was entered, proving that it
    /// receives mail. Only then do receipts go to it. False when absent, as
    /// from an older server.
    #[serde(default)]
    pub email_verified: bool,
    /// While `email` is unverified, the code last mailed to it, for the 10
    /// minutes it works. The server keeps it in memory, so a restart
    /// forgets it. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email_code: Option<EmailCode>,
    /// Whether the account may use the admin endpoints.
    pub admin: bool,
    /// Unix seconds.
    pub created_at: u64,
    /// Who provides the account's desktop, if a sponsor does.
    pub sponsored_by: Option<Sponsor>,
}

/// A code mailed to an account's unverified email, which
/// `POST /api/v1/me/email/verify` takes.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EmailCode {
    /// The server kept the mail for `GET /fake/mail` and sent none: in dev
    /// and on staging, or to an address reserved for testing.
    pub mail_kept: bool,
    /// The mail provider refused the mail, as it no longer sends to the
    /// address: mail to it bounced, or was marked as spam.
    pub refused: bool,
}

/// `PUT /api/v1/me/email`: sets the account's email, unverified, and mails
/// it a code, or removes it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EmailRequest {
    /// `None` or blank removes it.
    pub email: Option<String>,
}

/// `POST /api/v1/me/email/verify`: verifies the account's email with the
/// code mailed to it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct VerifyEmailRequest {
    /// As mailed, case, `-` and whitespace aside.
    pub code: String,
}

/// `GET /api/v1/desktop`: the caller's desktop. `POST /api/v1/desktop/wake`
/// and `/sleep` return it too.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Desktop {
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    pub tier: Tier,
    pub state: DesktopState,
    /// Where it runs, while it wakes, is awake or goes to sleep.
    pub placement: Option<Placement>,
    /// Why its last wake failed, while it is asleep after one that did.
    /// Absent otherwise, and from an older server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_failure: Option<WakeFailure>,
    /// When the fleet puts it to sleep, in unix seconds, to move it to a
    /// newer release, whatever keeps it awake: while it wakes or is awake on
    /// an older one, if the fleet sets a deadline for that. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleeps_at: Option<u64>,
    /// How long it stays awake neither woken nor active, as its user's input
    /// keeps it, before the fleet puts it to sleep: its sponsor's idle
    /// timeout, or else the fleet's, in seconds. Absent where it never
    /// sleeps idle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_timeout_secs: Option<u64>,
    /// Unix seconds.
    pub created_at: u64,
    /// Who provides it, if a sponsor does. The sponsor pays for it, and may
    /// wake it, put it to sleep and delete it, but never open it.
    pub sponsored_by: Option<Sponsor>,
    /// Its user last turned unattended wakes on at `/app`: a hint for the
    /// user's browsers, never a reason for one to cache unasked.
    #[serde(default)]
    pub unattended: bool,
}

/// `PUT /api/v1/desktop/unattended`: whether the user wants unattended
/// wakes, as `/app` keeps it for their browsers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnattendedRequest {
    pub unattended: bool,
}

/// How a desktop is isolated from others.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// A container on a host shared with other containers.
    Shared,
    /// A host of its own.
    Dedicated,
}

/// What a host takes: desktops of a [`Tier`], or homes awake without their
/// desktops. A desktop is never of the last.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostTier {
    /// Desktops of [`Tier::Shared`].
    Shared,
    /// Desktops of [`Tier::Dedicated`], one per host.
    Dedicated,
    /// Homes awake without their desktops, each its container service
    /// alone in a service-only slot.
    ServiceOnly,
}

impl From<Tier> for HostTier {
    fn from(tier: Tier) -> Self {
        match tier {
            Tier::Shared => Self::Shared,
            Tier::Dedicated => Self::Dedicated,
        }
    }
}

/// Where a desktop is in its life. Waking it places it on a host; it sleeps
/// once idle, or when asked to.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopState {
    /// The account has a desktop, but no host can run it yet.
    ComingSoon,
    /// No host runs it; its data disk is detached.
    Asleep,
    /// Placed on a host that is booting or attaching its data disk.
    Waking,
    /// Its host is ready for the client to provision it.
    Awake,
    /// Its host is stopping it and detaching its data disk.
    Sleeping,
}

/// Why a desktop's last wake ended without a host: it says so while asleep,
/// until its next wake begins.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakeFailure {
    /// No host was free, and the cloud had no room for another.
    NoCapacity,
    /// The host started for it didn't come up, or didn't take its disk.
    HostFailed,
    /// A reason this client doesn't know, from a newer server.
    #[serde(other)]
    Other,
}

/// The host and container a desktop runs as.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Placement {
    pub host_id: HostId,
    #[serde(rename = "tenant_id")]
    pub container_id: ContainerId,
    /// hostd's attested TLS endpoint, where the client provisions the
    /// container, once the host has an address. The desktop's data disk is
    /// attached there once the desktop is awake.
    pub hostd_url: Option<String>,
    /// The host passed attestation, so the client may provision the container
    /// there, even while the desktop wakes and its data disk attaches.
    pub host_ready: bool,
}

/// The host a home awake without its desktop runs on, and its id there,
/// which its client provisions it by. It is awake once its host is ready.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ServiceOnlyPlacement {
    pub host_id: HostId,
    pub id: ServiceOnlyId,
}

/// `GET /api/v1/service-only`: the caller's home as it is awake without its
/// desktop, if it is. It is asleep here while its desktop is awake.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ServiceOnlyHome {
    pub state: DesktopState,
    /// Where it runs, while it wakes, is awake or goes to sleep.
    pub placement: Option<ServiceOnlyPlacement>,
    /// When it entered `state`, in unix seconds, while it is on a host.
    pub since: Option<u64>,
    /// As in [`Desktop::sleeps_at`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleeps_at: Option<u64>,
    /// As in [`Desktop::wake_failure`], whichever way it last woke.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_failure: Option<WakeFailure>,
}

// --- Relay --- //

/// `POST /api/v1/relay/{instance_id}/attest` and `POST /api/v1/keys/attest`:
/// the host's attestation for `nonce`. Their `GET`s take it in the query,
/// `?nonce=<hex>`, for older clients; a page on another origin posts it, as
/// a browser caches a preflight per URL, and the `GET`'s changes with every
/// nonce.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct AttestRequest {
    pub nonce: Nonce,
}

// --- Admin --- //

/// `GET /api/v1/admin/fleet`: every host and the releases they run.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FleetResponse {
    pub hosts: Vec<FleetHost>,
    /// Newest first.
    pub releases: Vec<FleetRelease>,
}

/// A host as the control plane sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FleetHost {
    pub host_id: HostId,
    pub tier: HostTier,
    pub state: HostState,
    /// The release the host booted.
    pub release: semver::Version,
    /// What the release predicts the host measures, if the control plane
    /// knows the release.
    pub measurements: Option<Measurements>,
    /// The control plane's latest check of the host's attestation
    /// document, if any yet.
    pub attestation: Option<AttestationCheck>,
    /// How many containers, or homes awake without their desktops, it can
    /// hold: 1 on the dedicated tier.
    pub capacity: u32,
    #[serde(rename = "tenants")]
    pub containers: Vec<FleetContainer>,
    /// Its homes awake without their desktops, on the service-only tier.
    #[serde(default)]
    pub service_only: Vec<FleetServiceOnly>,
    /// `None` for hosts that report none yet.
    pub load: Option<HostLoad>,
    /// Unix seconds.
    pub booted_at: u64,
    /// It runs the KMS, so it takes no desktops.
    #[serde(rename = "key_host", default)]
    pub kms_host: bool,
}

/// Where a host is in its life.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostState {
    /// Its VM is being created, or hostd has yet to pass attestation.
    Booting,
    /// It takes desktops.
    Ready,
    /// It runs a release that is no longer current, so it takes no
    /// desktops, and is deleted once its containers sleep.
    Draining,
    /// Its VM is being deleted.
    Deleting,
}

/// The control plane's check of a host's attestation document, against the
/// releases it trusts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AttestationCheck {
    /// Unix seconds.
    pub checked_at: u64,
    /// Why the host failed the check; `None` if it passed.
    pub error: Option<String>,
}

/// A release, and how far it has rolled through the fleet.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FleetRelease {
    pub version: semver::Version,
    /// As in [`ImageRelease`].
    pub image_id: Sha256Digest,
    pub release_date: String,
    pub debug: bool,
    pub status: ReleaseStatus,
    /// How many hosts run it.
    pub hosts: u32,
}

/// What the fleet makes of a release in the release log.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseStatus {
    /// The newest trusted release, which new hosts boot.
    Current,
    /// Trusted, but older than the current release: its hosts drain.
    Superseded,
    /// Revoked in the log: its containers are put to sleep, to wake elsewhere.
    Revoked,
    /// Logged, but not trusted by the fleet's policy, as a debug image.
    Untrusted,
}

impl FleetRelease {
    pub fn new(
        version: semver::Version,
        release: &ImageRelease,
        status: ReleaseStatus,
        hosts: u32,
    ) -> Self {
        Self {
            version,
            image_id: release.image_id,
            release_date: release.release_date.clone(),
            debug: release.debug,
            status,
            hosts,
        }
    }
}

/// A container on a [`FleetHost`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FleetContainer {
    #[serde(rename = "tenant_id")]
    pub container_id: ContainerId,
    pub instance_id: InstanceId,
    pub user_pk: UserPk,
    pub state: ContainerState,
    /// What hostd reports of it, once its client has provisioned it.
    pub provisioned: Option<hostd_api::ContainerState>,
    /// `None` until its host reports it, while it runs.
    pub load: Option<ContainerLoad>,
    /// Everything its desktop has sent, in bytes. `None` from a fleet that
    /// doesn't count it, as dev's.
    pub sent_bytes: Option<u64>,
}

/// A home awake without its desktop on a [`FleetHost`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FleetServiceOnly {
    pub id: ServiceOnlyId,
    pub instance_id: InstanceId,
    pub user_pk: UserPk,
    pub state: ContainerState,
    /// What hostd reports of it, once its client has provisioned it.
    pub provisioned: Option<hostd_api::ServiceOnlyState>,
}

/// Whether a container is running.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContainerState {
    /// Placed, while its host boots or attaches its data disk.
    Waking,
    Awake,
    /// Being stopped, and its data disk detached.
    Sleeping,
    Asleep,
}

/// A host's resource use, as of its last report.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct HostLoad {
    pub cpu_percent: u8,
    pub mem_used_mib: u32,
    pub mem_total_mib: u32,
}

/// A container's resource use, as of its host's last report.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ContainerLoad {
    /// Of its host's CPU.
    pub cpu_percent: u8,
    pub mem_used_mib: u32,
}

/// `GET /api/v1/admin/users`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UsersResponse {
    pub counts: UserCounts,
    /// Newest first.
    pub users: Vec<UserRow>,
}

/// Signups, in all and recently.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct UserCounts {
    pub total: u64,
    pub last_day: u64,
    pub last_week: u64,
    pub with_email: u64,
}

/// An account, for the admin users table.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UserRow {
    pub user_pk: UserPk,
    pub email: Option<String>,
    /// As in [`Account::email_verified`].
    #[serde(default)]
    pub email_verified: bool,
    /// On staging, the address that signed in to the staging gate to sign
    /// the account up, if any.
    pub gate_email: Option<String>,
    pub admin: bool,
    /// Its name, if the account is a sponsor.
    pub sponsor_name: Option<String>,
    /// Who provides its desktop, if a sponsor does.
    pub sponsored_by: Option<Sponsor>,
    /// As in [`Credits::balance_cents`].
    pub balance_cents: i64,
    pub desktops: u64,
    /// Everything their desktops have sent, in bytes.
    pub sent_bytes: u64,
    /// Unix seconds.
    pub created_at: u64,
    /// When an admin froze the account, in unix seconds: its desktop sleeps
    /// and may not wake, and it takes no top-ups.
    pub frozen_at: Option<u64>,
    /// As in [`Credits::disk_expiry`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_expiry: Option<DiskExpiry>,
}

/// `POST /api/v1/admin/accounts/{pk}/adjust`: credits or debits the
/// account by hand.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AdjustRequest {
    /// Positive to credit, negative to debit; not zero, and at most
    /// [`Self::MAX_CENTS`] either way.
    pub cents: i64,
    /// Why, which the account sees in its ledger. Not empty, and at most
    /// [`Self::MAX_NOTE_LEN`] characters.
    pub note: String,
}

impl AdjustRequest {
    pub const MAX_CENTS: i64 = 1_000_000;
    pub const MAX_NOTE_LEN: usize = 200;
}

/// `POST /api/v1/admin/accounts/{pk}/sponsor`: makes the account a sponsor,
/// or renames it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SponsorRequest {
    /// What its users see, as in `Provided by <name>`. Not empty, and at
    /// most [`Self::MAX_NAME_LEN`] characters.
    pub name: String,
}

impl SponsorRequest {
    pub const MAX_NAME_LEN: usize = 64;
}

/// `POST /api/v1/admin/invites`: a new invite, which signs up one key that
/// sign-up's whitelist doesn't admit, until it lapses.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct InviteRequest {
    /// For the admin's own memory of whom it is for: at most
    /// [`Self::MAX_NOTE_LEN`] characters, and none if blank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl InviteRequest {
    pub const MAX_NOTE_LEN: usize = 200;
}

/// `POST /api/v1/admin/invites`'s response: the new invite, with its code,
/// which is shown only here.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct NewInvite {
    /// As in [`InviteRow::id`].
    pub id: String,
    /// 16 random bytes, base64url without padding, which the invite link
    /// carries in its fragment: `<origin>/app#invite=<code>`.
    pub code: String,
    /// Unix seconds.
    pub created_at: u64,
    /// Unix seconds.
    pub expires_at: u64,
    pub note: Option<String>,
}

/// `GET /api/v1/admin/invites`: every invite, newest first, without codes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InvitesResponse {
    pub invites: Vec<InviteRow>,
}

/// An invite, as an admin sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InviteRow {
    /// The SHA-256 of its code, in hex, by which it is revoked.
    pub id: String,
    /// Unix seconds.
    pub created_at: u64,
    /// The admin who made it.
    pub created_by: UserPk,
    /// When it lapses unused, in unix seconds.
    pub expires_at: u64,
    pub note: Option<String>,
    /// The account its sign-up made, once used.
    pub used_by: Option<UserPk>,
    /// Unix seconds, once used.
    pub used_at: Option<u64>,
    /// Unix seconds, if revoked.
    pub revoked_at: Option<u64>,
}

/// `GET /api/v1/admin/disks`: every disk in the fleet's resource group or
/// the database, with what it belongs to, and whatever else is in the group
/// that belongs to no host.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct DisksResponse {
    /// By name.
    pub disks: Vec<FleetDisk>,
    /// VMs and network interfaces no host accounts for.
    pub strays: Vec<StrayResource>,
}

/// A disk, and what it belongs to.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FleetDisk {
    /// Its name in the cloud.
    pub name: String,
    /// `None` if nothing in the database accounts for it.
    pub owner: Option<DiskOwner>,
    /// `None` if the cloud has no such disk, though the database says its
    /// desktop has one.
    pub cloud: Option<CloudDisk>,
}

/// What a disk belongs to.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiskOwner {
    /// A desktop's data disk.
    Desktop {
        user_pk: UserPk,
        instance_id: InstanceId,
    },
    /// A host's OS disk.
    Host { host_id: HostId },
}

/// A disk, as the cloud lists it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CloudDisk {
    pub size_gb: u32,
    /// The cloud's name for its type, as `StandardSSD_LRS`.
    pub sku: String,
    /// The VM it is attached to, by name.
    pub attached_to: Option<String>,
    /// Unix seconds.
    pub created_at: u64,
    /// The user its tag names, as tagged.
    pub tagged_user: Option<String>,
}

/// Something in the fleet's resource group that no host accounts for.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StrayResource {
    pub kind: StrayKind,
    pub name: String,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrayKind {
    Vm,
    NetworkInterface,
}

// --- Sponsors --- //

/// An account that creates desktops for its own users and pays for them, as
/// its users see it.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Sponsor {
    pub user_pk: UserPk,
    /// As in `Provided by <name>`.
    pub name: String,
}

/// `POST /api/v1/sponsor/desktops`: creates the desktop of the user who
/// signed `grant`, and their account if they have none. Repeated for a
/// desktop the caller already sponsors, it returns that desktop unchanged,
/// whatever `disk_gb` it names.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SponsoredDesktopRequest {
    /// A [`SignedPayload::SponsorGrant`] that names the caller.
    pub grant: SignedRequest,
    /// The size of its data disk in GB, from [`Self::MIN_DISK_GB`] to the
    /// fleet's own size ([`Site::fleet_disk_gb`]), which it takes if
    /// `None`. Its first wake makes the disk, as does its first wake after
    /// the disk expires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_gb: Option<u32>,
}

impl SponsoredDesktopRequest {
    /// Azure's smallest managed disk.
    pub const MIN_DISK_GB: u32 = 4;
}

/// `PUT /api/v1/sponsor/desktops/{user_pk}/disk`: grows the desktop's data
/// disk to `disk_gb`, from its size now up to the fleet's own
/// ([`Site::fleet_disk_gb`]), and has a disk made later, as after this one
/// expires, made at that size. The fleet grows the disk while it is
/// detached: at once if asleep, else once it sleeps, and a wake while it
/// grows waits for it. Its size now changes nothing.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct SponsoredDiskRequest {
    pub disk_gb: u32,
}

/// `POST /api/v1/sponsor/rotate` and
/// `POST /api/v1/admin/accounts/{pk}/sponsor/rotate`: moves the sponsor to
/// the key that signed `successor`. Both return the new [`Sponsor`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RotateSponsorRequest {
    /// A [`SignedPayload::SponsorSuccession`] that names the sponsor.
    pub successor: SignedRequest,
}

/// `POST /api/v1/sponsor/desktops/{user_pk}/wake`'s body.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SponsoredWakeRequest {
    /// Have the KMS provision the desktop with its user's cached key,
    /// with nobody present.
    #[serde(default)]
    pub unattended: bool,
    /// Paid by default.
    #[serde(default)]
    pub class: WakeClass,
}

/// `POST /api/v1/sponsor/desktops/{user_pk}/service-only/wake`'s body, which
/// wakes the desktop's home without its desktop. A field it doesn't name,
/// as `unattended`, is refused: the KMS never provisions such a home.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceOnlyWakeRequest {
    /// Paid by default.
    #[serde(default)]
    pub class: WakeClass,
}

/// Whether a wake may make a host as the fleet nears its most hosts. Either
/// takes a free slot on a host that has one.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WakeClass {
    /// May make a host up to the fleet's most.
    #[default]
    Paid,
    /// May make a host only short of the hosts the fleet keeps for paid
    /// wakes; refused beyond with 503 `FreeHostsBusy`.
    Free,
}

/// A desktop as its sponsor sees it: `GET /api/v1/sponsor/desktops/{user_pk}`,
/// and what the sponsor's other routes for it return.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SponsoredDesktop {
    /// Its user.
    pub user_pk: UserPk,
    pub instance_id: InstanceId,
    /// As in [`Desktop::data_disk_id`]. `None` only from an older server,
    /// which sends neither this nor `placement`.
    #[serde(default)]
    pub data_disk_id: Option<DataDiskId>,
    pub state: DesktopState,
    /// Where it runs, while it wakes, is awake or goes to sleep, as in
    /// [`Desktop::placement`]. `None` from an older server too.
    #[serde(default)]
    pub placement: Option<Placement>,
    /// As in [`Desktop::wake_failure`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_failure: Option<WakeFailure>,
    /// When it entered `state`, in unix seconds, while it is on a host.
    pub since: Option<u64>,
    /// As in [`Desktop::sleeps_at`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleeps_at: Option<u64>,
    /// Its data disk's size, once its first wake has made it, and its new
    /// size once a grow ([`SponsoredDiskRequest`]) is done.
    pub disk_gb: Option<u32>,
    /// Everything it has sent, in bytes.
    pub sent_bytes: u64,
    /// When the sponsor held it asleep, its home with it, in unix seconds,
    /// if it does.
    pub held_at: Option<u64>,
    /// When the sponsor held the desktop alone asleep, in unix seconds, if
    /// it does: its home still wakes without it. `None` from an older server
    /// too.
    #[serde(default)]
    pub desktop_held_at: Option<u64>,
    pub policy: DesktopPolicy,
    /// Unix seconds.
    pub created_at: u64,
}

/// A desktop's home as it is awake without its desktop, as its sponsor sees
/// it: `GET /api/v1/sponsor/desktops/{user_pk}/service-only`, and what its
/// wake returns. It is asleep here while its desktop is awake.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SponsoredServiceOnly {
    /// Its user.
    pub user_pk: UserPk,
    pub state: DesktopState,
    /// Where it runs, while it wakes, is awake or goes to sleep.
    pub placement: Option<ServiceOnlyPlacement>,
    /// When it entered `state`, in unix seconds, while it is on a host.
    pub since: Option<u64>,
    /// As in [`Desktop::sleeps_at`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sleeps_at: Option<u64>,
    /// As in [`Desktop::wake_failure`], whichever way it last woke.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wake_failure: Option<WakeFailure>,
    /// As in [`SponsoredDesktop::held_at`]: a hold refuses both wakes.
    pub held_at: Option<u64>,
    /// As in [`SponsoredDesktop::desktop_held_at`]: refuses only the
    /// desktop's wake.
    #[serde(default)]
    pub desktop_held_at: Option<u64>,
    /// As in [`SponsoredDesktop::policy`], which it shares.
    pub policy: DesktopPolicy,
}

/// How the fleet treats a sponsored desktop: what
/// `PUT /api/v1/sponsor/desktops/{user_pk}/policy` sets.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
#[derive(Serialize, Deserialize)]
pub struct DesktopPolicy {
    /// How long it stays awake after it was last woken or active, at least
    /// 60 seconds, in place of the fleet's idle timeout; `None` for the
    /// fleet's.
    pub idle_timeout_secs: Option<u32>,
}

/// `PUT /api/v1/sponsor/desktops/{user_pk}/hold`: holds the desktop asleep,
/// putting it to sleep, or lets it wake again. While held, its wake is
/// refused, its user's included, and so is its home's without it. As
/// `PUT /api/v1/sponsor/desktops/{user_pk}/hold/desktop`, it holds the
/// desktop alone, its home still waking without it.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct HoldRequest {
    pub hold: bool,
}

/// `PUT /api/v1/sponsor/busy`: the sponsor's awake `desktops`, by their
/// users, are busy, so none sleeps idle for the next `secs`, nor for
/// [`Self::GRACE_SECS`] after: a renewal that late still finds them awake,
/// and extends their leases. It wakes none, and their other sleeps go on.
/// Answered with [`BusyResponse`].
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct BusyRequest {
    /// At most [`Self::MAX_DESKTOPS`].
    pub desktops: Vec<UserPk>,
    /// From 1 to [`Self::MAX_SECS`].
    pub secs: u32,
}

impl BusyRequest {
    /// As many as fit in the server's 16 KiB body limit.
    pub const MAX_DESKTOPS: usize = 200;
    pub const MAX_SECS: u32 = 300;
    /// How long after its lease ends a desktop still doesn't sleep idle.
    pub const GRACE_SECS: u32 = 30;
}

/// What `PUT /api/v1/sponsor/busy` leased.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct BusyResponse {
    /// The request's desktops it didn't lease, as they are asleep or going
    /// to sleep, or aren't the sponsor's; it leased the others.
    pub not_leased: Vec<UserPk>,
}

/// `GET /api/v1/sponsor/usage?after=<id>&limit=<n>`: what the sponsor's
/// desktops were charged, entry by entry, after the entry `after` (default
/// 0), oldest first, at most `limit` (default and at most
/// [`Self::MAX_LIMIT`]). Paged by `next_after`, it repeats and skips none.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UsageFeed {
    pub entries: Vec<SponsoredUsage>,
    /// The next call's `after`: the last entry's id, or this call's `after`
    /// if it has none.
    pub next_after: i64,
}

impl UsageFeed {
    pub const MAX_LIMIT: u32 = 1_000;
}

/// A usage entry in the sponsor's ledger, for one of its desktops.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SponsoredUsage {
    /// The entry's id. Ids increase in the order entries are written.
    pub id: i64,
    /// The user whose desktop it charges for.
    pub user_pk: UserPk,
    pub what: UsageKind,
    /// USD cents: negative, a charge, as in the ledger.
    pub cents: i64,
    /// Unix seconds.
    pub at: u64,
}

// --- Site --- //

/// `GET /api/v1/site`: the deployment serving the site, for anyone.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Site {
    /// `dev`, `staging` or `prod`, as in `DEPLOY_ENVIRONMENT`: `dev` fakes
    /// the fleet and the money, `staging` runs the real fleet on fake money,
    /// and `prod` is real.
    pub deploy_env: String,
    /// The size in GB a new data disk takes unless its desktop's
    /// [`SponsoredDesktopRequest`] named another, and the most such a
    /// request or a [`SponsoredDiskRequest`] may ask. `None` from an older
    /// server.
    #[serde(default)]
    pub fleet_disk_gb: Option<u32>,
    /// Whether any key may sign up, rather than only those the server
    /// invited. True from an older server, where any key may.
    #[serde(default = "default_true")]
    pub signup_open: bool,
    /// The git tree id, 40 hex digits, of this repository's root as the
    /// server was built from it: a commit with this tree builds the site it
    /// serves (`lexe-cloud/README.md`, "The site"). Absent from a server
    /// built from changes not committed, and from an older server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_tree: Option<String>,
    /// Whether the server takes an email address for an account's
    /// receipts, which it mails a code to verify. True from an older
    /// server, which always does.
    #[serde(default = "default_true")]
    pub takes_email: bool,
}

/// For `serde(default = "default_true")`.
fn default_true() -> bool {
    true
}

// --- Transparency --- //

/// `GET /api/v1/transparency`: the release log (`BUILD.md` section 6), as the
/// control plane read and verified it: the checkpoint signed by the log key,
/// every cosignature by the policy's witnesses, every entry signed by the
/// release key and in the checkpoint's tree.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TransparencyLog {
    /// The checkpoint note as served, signatures included.
    pub checkpoint: SignedNote,
    /// The log's name, which also names its key.
    pub origin: String,
    pub tree_size: u64,
    pub root_hash: Sha256Digest,
    pub log_key: ed25519::PublicKey,
    pub release_key: ed25519::PublicKey,
    /// How many distinct witnesses must cosign a checkpoint before clients
    /// trust its releases.
    pub witness_threshold: usize,
    pub witnesses: Vec<LogWitness>,
    /// Every entry, oldest first, so an entry's index is its position.
    pub entries: Vec<LogEntry>,
    /// When the control plane read the log, in unix seconds.
    pub read_at: u64,
}

/// A witness that clients trust, and its cosignature on the checkpoint.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LogWitness {
    pub name: String,
    pub key: ed25519::PublicKey,
    /// When it cosigned the checkpoint, in unix seconds; `None` if it has
    /// not.
    pub cosigned_at: Option<u64>,
}

/// `GET /api/v1/transparency/kms-log`: the KMS log ([`kms_log`]), as the
/// control plane read it and checked it against its key: the KMS hosts it
/// records, and the handoffs between them.
///
/// [`kms_log`]: crate::kms_log
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct KmsLogSummary {
    /// The checkpoint note as served.
    pub checkpoint: SignedNote,
    /// The log's name, which also names its key.
    pub origin: String,
    pub tree_size: u64,
    pub root_hash: Sha256Digest,
    pub log_key: ed25519::PublicKey,
    /// Every KMS host it records, oldest first.
    pub hosts: Vec<KmsHostRow>,
    /// When the control plane read the log, in unix seconds.
    pub read_at: u64,
}

/// A KMS host the KMS log records.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct KmsHostRow {
    /// Its entry's index in the log.
    pub index: u64,
    pub host: KmsHostId,
    pub release: semver::Version,
    /// When the control plane recorded it, in unix seconds.
    pub recorded_at: u64,
    /// The SHA-256 of its report, the file `reports/<hex>` beside the log.
    pub report: Sha256Digest,
    /// The handoff to it, if the log records one.
    pub took_over: Option<KmsTakeover>,
}

/// A handoff the KMS log records, to the host whose row holds it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct KmsTakeover {
    /// Its entry's index in the log.
    pub index: u64,
    /// The old host's certificate key.
    pub from: CertKey,
    /// When the old host handed off, in unix seconds.
    pub at: u64,
}

// --- Credits --- //

/// `GET /api/v1/credits`: the caller's prepaid credit, in USD cents.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Credits {
    /// The sum of the ledger's entries. Usage stops at zero, so it is
    /// negative only after an adjustment, or for a sponsor, which pays for
    /// its desktops whatever its balance.
    pub balance_cents: i64,
    /// The latest entries, newest first, with each UTC day's usage of a
    /// kind summed into one, at its latest charge.
    pub entries: Vec<LedgerEntry>,
    pub prices: Prices,
    /// The providers this deployment can take a top-up through.
    pub providers: Vec<TopupProvider>,
    /// Whether the desktop sleeps until a top-up lets it wake.
    pub sleeping_for_balance: bool,
    /// Whether the account has paid a top-up since it was created.
    pub topped_up: bool,
    /// When the desktop's data disk is deleted for want of credit, or when
    /// it was, if either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_expiry: Option<DiskExpiry>,
    /// Refills from a connected Lexe wallet, where this deployment has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refills: Option<Refills>,
}

/// When a desktop's data disk is deleted for want of credit, as the balance
/// stays at zero, or when it was.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiskExpiry {
    /// The balance reached zero at `ran_out_at`, in unix seconds: the disk,
    /// and everything on it, is deleted at `deletes_at` unless credit is
    /// added first.
    Due { ran_out_at: u64, deletes_at: u64 },
    /// The disk was deleted at `deleted_at`, `days` after the balance reached
    /// zero at `ran_out_at`. Until the desktop's next disk is made.
    Deleted {
        ran_out_at: u64,
        deleted_at: u64,
        days: u32,
    },
}

/// A line of the credit ledger, which is append-only, or in [`Credits`] a
/// day's sum of a kind of usage.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LedgerEntry {
    /// The entry's id; a sum's latest entry's.
    pub id: i64,
    /// Positive for credit, negative for charges.
    pub cents: i64,
    pub kind: LedgerKind,
    /// Who was paid, for a top-up.
    pub provider: Option<TopupProvider>,
    /// What it was for, e.g. "Desktop awake".
    pub note: Option<String>,
    /// Unix seconds; a sum's latest entry's.
    pub created_at: u64,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedgerKind {
    /// A paid [`Topup`].
    Topup,
    /// What a desktop used: awake time, its own or its home's without it,
    /// disk or data sent.
    Usage,
    /// Made by Lexe by hand, either way.
    Adjustment,
}

/// What a [`LedgerKind::Usage`] entry charges for.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsageKind {
    /// Time awake.
    Awake,
    /// The data disk, awake or asleep.
    Disk,
    /// Data sent.
    Data,
    /// Time its home was awake without it.
    ServiceOnlyAwake,
}

/// What lexe.cloud charges, in USD cents.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Prices {
    /// Per hour a desktop is awake.
    pub awake_hour_cents: u32,
    /// Per GB of data disk per 30-day month, awake or asleep.
    pub disk_gb_month_cents: u32,
    /// Per GB, 10^9 bytes, a desktop sends, its screen included.
    pub data_gb_cents: u32,
    /// Per hour a desktop's home is awake without it, which only a sponsor
    /// wakes.
    pub service_only_awake_hour_cents: u32,
}

/// Who a top-up pays.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopupProvider {
    /// Fake money, in dev: paid at the press of a button.
    Fake,
    /// A card, on Stripe's hosted Checkout page.
    Stripe,
    /// A Lightning invoice from Lexe's node, paid from the Lexe app or any
    /// wallet.
    Lexe,
    /// The same invoice, paid by the user's wallet over Nostr Wallet
    /// Connect.
    Nwc,
}

/// `POST /api/v1/credits/topup`: starts a top-up of `cents`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TopupRequest {
    pub provider: TopupProvider,
    /// From [`Self::MIN_CENTS`] to [`Self::MAX_CENTS`].
    pub cents: u32,
}

impl TopupRequest {
    /// $1, as Stripe takes no less than 50 cents.
    pub const MIN_CENTS: u32 = 100;
    pub const MAX_CENTS: u32 = 100_000;
}

/// A top-up and how to pay it: the response of `POST /api/v1/credits/topup`
/// and `GET /api/v1/credits/topup/{id}`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Topup {
    pub id: i64,
    pub provider: TopupProvider,
    pub cents: u32,
    pub state: TopupState,
    pub checkout: Checkout,
    /// Unix seconds.
    pub created_at: u64,
    /// When it can no longer be paid. Unix seconds.
    pub expires_at: u64,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopupState {
    Pending,
    /// Credited to the ledger.
    Paid,
    /// Unpaid at its expiry. A payment that lands anyway is still credited.
    Expired,
}

/// How the client pays a top-up, by provider, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Checkout {
    /// `POST /api/v1/credits/topup/{id}/fake-pay` pays it.
    Fake,
    /// Open `url`, Stripe's Checkout page, which returns to the app.
    Stripe { url: String },
    /// A BOLT11 invoice for `sats`: pay it from any wallet, or have an NWC
    /// wallet pay it with `POST /api/v1/credits/topup/{id}/nwc`.
    Lightning { invoice: String, sats: u64 },
}

/// `POST /api/v1/credits/topup/{id}/nwc`: has a wallet pay the top-up's
/// invoice. The connection is used for this payment and not kept.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct NwcPayRequest {
    /// A `nostr+walletconnect:` URI allowed to `pay_invoice`. Secret.
    pub uri: String,
}

// --- Refills --- //

/// The account's refills from a Lexe wallet it connected by LexeConnect: in
/// [`Credits`], where this deployment has them.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Refills {
    /// The connected wallet, if any.
    pub wallet: Option<ConnectedWallet>,
    /// Whether the money is fake: connecting asks a Lexe wallet only who it
    /// is, and refills pay nothing from it.
    pub fake: bool,
}

/// A connected Lexe wallet, which pays a refill while credit is below half
/// its target.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConnectedWallet {
    /// When it was connected, or last connected again. Unix seconds.
    pub connected_at: u64,
    /// What a refill brings credit back to, from
    /// [`WalletChange::MIN_TARGET_CENTS`] to
    /// [`WalletChange::MAX_TARGET_CENTS`].
    pub target_cents: u32,
    pub refills_on: bool,
    /// Why a refusal switched refills off, while they are off for it.
    pub failure: Option<String>,
    /// The latest refill, if any.
    pub last_refill: Option<Refill>,
}

/// A refill: a Lightning top-up the connected wallet pays.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Refill {
    pub cents: u32,
    pub state: TopupState,
    /// Unix seconds.
    pub created_at: u64,
}

/// How a Lexe wallet delivers its answer to a LexeConnect flow.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectDelivery {
    /// It posts it to the server: for a QR code scanned from another
    /// device.
    Post,
    /// It opens `/connect/return` with it, which relays it: on a phone or
    /// tablet, this brings its user back to the site.
    Redirect,
}

/// `POST /api/v1/credits/wallet/lexe/start`: starts connecting a Lexe
/// wallet, which refills credit to `target_cents` within a budget of
/// `budget_usd` a month, which the wallet asks its user to approve.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConnectRequest {
    pub delivery: ConnectDelivery,
    /// From [`Self::MIN_BUDGET_USD`] to [`Self::MAX_BUDGET_USD`], and at
    /// least the target.
    pub budget_usd: u32,
    /// As [`WalletChange::target_cents`].
    pub target_cents: u32,
}

impl ConnectRequest {
    pub const DEFAULT_BUDGET_USD: u32 = 50;
    pub const MIN_BUDGET_USD: u32 = 5;
    pub const MAX_BUDGET_USD: u32 = 10_000;
}

/// The answer to [`ConnectRequest`]: a flow for the wallet to approve
/// within 10 minutes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConnectStarted {
    pub flow_id: String,
    /// `https://lexe.app/connect?...`, shown as a QR code and a link.
    pub connection_string: String,
    /// The monthly budget asked of the wallet, which asks none with fake
    /// money.
    pub monthly_budget_usd: Option<u64>,
}

/// `GET /api/v1/credits/wallet/lexe/flows/{flow_id}`: where a flow stands.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConnectFlow {
    pub state: ConnectFlowState,
    /// Why it was rejected.
    pub detail: Option<String>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectFlowState {
    Pending,
    Granted,
    Rejected,
    /// No answer came within its 10 minutes.
    Expired,
}

/// `POST /api/v1/credits/wallet/lexe/redirect/{flow_id}`: the URL the
/// wallet opened, with its answer, relayed by `/connect/return`.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConnectRedirect {
    pub url: String,
}

/// `PATCH /api/v1/credits/wallet`: changes what is given.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct WalletChange {
    /// What a refill brings credit back to, from [`Self::MIN_TARGET_CENTS`]
    /// to [`Self::MAX_TARGET_CENTS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_cents: Option<u32>,
    /// On clears a refusal's reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refills_on: Option<bool>,
}

impl WalletChange {
    pub const DEFAULT_TARGET_CENTS: u32 = 1_000;
    pub const MIN_TARGET_CENTS: u32 = 500;
    pub const MAX_TARGET_CENTS: u32 = 50_000;
}

/// `POST /api/v1/credits/wallet/fake`: in dev, connects the fake wallet
/// `name`, which its name may make refuse.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FakeWalletRequest {
    pub name: String,
    /// As [`WalletChange::target_cents`].
    pub target_cents: u32,
}

/// Redacts the invite, whose code signs an account up.
impl fmt::Debug for SignupRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignupRequest")
            .field("user_pk", &self.user_pk)
            .field("issued_at", &self.issued_at)
            .field("email", &self.email)
            .finish_non_exhaustive()
    }
}

/// Redacts the token.
impl fmt::Debug for AuthResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthResponse")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// Redacts the code, which signs an account up.
impl fmt::Debug for NewInvite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewInvite")
            .field("id", &self.id)
            .field("created_at", &self.created_at)
            .field("expires_at", &self.expires_at)
            .field("note", &self.note)
            .finish_non_exhaustive()
    }
}

/// Redacts the URI, which holds the connection's secret.
impl fmt::Debug for NwcPayRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NwcPayRequest").finish_non_exhaustive()
    }
}

/// Redacts the URL, which holds the wallet's answer.
impl fmt::Debug for ConnectRedirect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectRedirect").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use secrecy::Secret;

    use super::*;
    use crate::keys::RootSecret;

    const NOW: u64 = 1_700_000_000;

    fn key_pair() -> ed25519::KeyPair {
        RootSecret::new(Secret::new([0; 32])).derive_user_key_pair()
    }

    fn user_pk() -> UserPk {
        UserPk::from(*key_pair().public_key())
    }

    fn auth(user_pk: UserPk, issued_at: u64) -> SignedPayload {
        SignedPayload::Auth(AuthRequest {
            user_pk,
            issued_at,
            lifetime_secs: 600,
        })
    }

    fn site(name: &str) -> SiteName {
        SiteName::from_str(name).unwrap()
    }

    /// A server that answers to `app.lexe.cloud` and `localhost:3100`.
    fn sites(takes_unnamed: bool) -> SiteNames {
        SiteNames {
            names: vec![site("app.lexe.cloud"), site("localhost:3100")],
            takes_unnamed,
        }
    }

    /// The user's payload of each kind.
    fn each_kind() -> [SignedPayload; 4] {
        let sponsor_pk = UserPk::new([1; 32]);
        [
            SignedPayload::Signup(SignupRequest {
                user_pk: user_pk(),
                issued_at: NOW,
                email: Some("user@example.com".to_owned()),
                invite: None,
            }),
            auth(user_pk(), NOW),
            SignedPayload::SponsorGrant(SponsorGrant {
                user_pk: user_pk(),
                issued_at: NOW,
                sponsor_pk,
            }),
            SignedPayload::SponsorSuccession(SponsorSuccession {
                user_pk: user_pk(),
                issued_at: NOW,
                sponsor_pk,
            }),
        ]
    }

    /// Pins the signed bytes, which clients in other languages reproduce.
    /// Recomputed independently with Python's `cryptography`.
    #[test]
    fn signed_request_snapshot() {
        let req = SignedRequest::sign(&key_pair(), &auth(user_pk(), NOW));
        assert_eq!(
            req.payload,
            "{\"kind\":\"auth\",\
             \"user_pk\":\"7b3e843cd481ce58fa75aeea6274c7ed7716cf836c24348a7e865488fd506d1e\",\
             \"issued_at\":1700000000,\"lifetime_secs\":600}",
        );
        assert_eq!(
            req.sig.to_string(),
            "d5a381c042c2da538ca2140b7632348a191470635ff6eb87edebdb370cd5db8b\
             e30361a615491b75394401df620293e5393c6e0988ca67320ce64da51e61bd06",
        );

        let json = serde_json::to_value(&req).unwrap();
        assert_eq!(json["user_pk"], req.user_pk.to_string());
        assert_eq!(json["sig"], req.sig.to_string());
        assert_eq!(serde_json::from_value::<SignedRequest>(json).unwrap(), req);
    }

    /// Pins a placement's names, which the web app, the CLI and lexe.bot's
    /// app read.
    #[test]
    fn placement_json_snapshot() {
        let placement = Placement {
            host_id: HostId::from_array([1; 16]),
            container_id: ContainerId::from_array([2; 16]),
            hostd_url: Some("https://hostd".to_owned()),
            host_ready: true,
        };
        let json = serde_json::json!({
            "host_id": "01".repeat(16),
            "tenant_id": "02".repeat(16),
            "hostd_url": "https://hostd",
            "host_ready": true,
        });
        assert_eq!(serde_json::to_value(&placement).unwrap(), json);
        let parsed = serde_json::from_value::<Placement>(json).unwrap();
        assert_eq!(parsed, placement);
    }

    /// Pins the names of a host on the admin page, and of its containers and
    /// homes awake without their desktops.
    #[test]
    fn fleet_host_json_snapshot() {
        let container = FleetContainer {
            container_id: ContainerId::from_array([2; 16]),
            instance_id: InstanceId::from_array([3; 16]),
            user_pk: UserPk::new([4; 32]),
            state: ContainerState::Awake,
            provisioned: None,
            load: Some(ContainerLoad {
                cpu_percent: 5,
                mem_used_mib: 6,
            }),
            sent_bytes: Some(7),
        };
        let home = FleetServiceOnly {
            id: ServiceOnlyId::from_array([9; 16]),
            instance_id: InstanceId::from_array([3; 16]),
            user_pk: UserPk::new([4; 32]),
            state: ContainerState::Awake,
            provisioned: Some(hostd_api::ServiceOnlyState::Running),
        };
        let host = FleetHost {
            host_id: HostId::from_array([1; 16]),
            tier: HostTier::Shared,
            state: HostState::Ready,
            release: semver::Version::new(0, 0, 53),
            measurements: None,
            attestation: None,
            capacity: 4,
            containers: vec![container],
            service_only: vec![home],
            load: None,
            booted_at: 8,
            kms_host: true,
        };
        let json = serde_json::json!({
            "host_id": "01".repeat(16),
            "tier": "shared",
            "state": "ready",
            "release": "0.0.53",
            "measurements": null,
            "attestation": null,
            "capacity": 4,
            "tenants": [{
                "tenant_id": "02".repeat(16),
                "instance_id": "03".repeat(16),
                "user_pk": "04".repeat(32),
                "state": "awake",
                "provisioned": null,
                "load": { "cpu_percent": 5, "mem_used_mib": 6 },
                "sent_bytes": 7,
            }],
            "service_only": [{
                "id": "09".repeat(16),
                "instance_id": "03".repeat(16),
                "user_pk": "04".repeat(32),
                "state": "awake",
                "provisioned": { "state": "running" },
            }],
            "load": null,
            "booted_at": 8,
            "key_host": true,
        });
        assert_eq!(serde_json::to_value(&host).unwrap(), json);
        let parsed = serde_json::from_value::<FleetHost>(json).unwrap();
        assert_eq!(parsed, host);
    }

    /// A host's tier keeps a desktop's tier's name, and has one of its own.
    #[test]
    fn host_tiers_keep_the_tiers_names() {
        let tiers = [
            (Tier::Shared, HostTier::Shared, "shared"),
            (Tier::Dedicated, HostTier::Dedicated, "dedicated"),
        ];
        for (tier, host_tier, name) in tiers {
            assert_eq!(serde_json::to_value(tier).unwrap(), name);
            assert_eq!(serde_json::to_value(host_tier).unwrap(), name);
        }
        let service_only = serde_json::to_value(HostTier::ServiceOnly);
        assert_eq!(service_only.unwrap(), "service_only");
        serde_json::from_value::<Tier>("service_only".into()).unwrap_err();
    }

    /// A wake without its desktop takes only its class: `unattended`, or any
    /// other field, is refused.
    #[test]
    fn service_only_wakes_refuse_other_fields() {
        let parse =
            |json| serde_json::from_value::<ServiceOnlyWakeRequest>(json);
        assert_eq!(
            parse(serde_json::json!({})).unwrap().class,
            WakeClass::Paid
        );
        let free = parse(serde_json::json!({ "class": "free" })).unwrap();
        assert_eq!(free.class, WakeClass::Free);
        parse(serde_json::json!({ "unattended": true })).unwrap_err();
        parse(serde_json::json!({ "unattended": false })).unwrap_err();
    }

    /// Pins the names of a home awake without its desktop, as its sponsor
    /// and its user see it.
    #[test]
    fn sponsored_service_only_json_snapshot() {
        let placement = ServiceOnlyPlacement {
            host_id: HostId::from_array([1; 16]),
            id: ServiceOnlyId::from_array([2; 16]),
        };
        let sponsored = SponsoredServiceOnly {
            user_pk: UserPk::new([3; 32]),
            state: DesktopState::Awake,
            placement: Some(placement),
            since: Some(4),
            sleeps_at: None,
            wake_failure: None,
            held_at: None,
            desktop_held_at: Some(5),
            policy: DesktopPolicy {
                idle_timeout_secs: Some(600),
            },
        };
        let json = serde_json::json!({
            "user_pk": "03".repeat(32),
            "state": "awake",
            "placement": { "host_id": "01".repeat(16), "id": "02".repeat(16) },
            "since": 4,
            "held_at": null,
            "desktop_held_at": 5,
            "policy": { "idle_timeout_secs": 600 },
        });
        assert_eq!(serde_json::to_value(&sponsored).unwrap(), json);
        let parsed = serde_json::from_value::<SponsoredServiceOnly>(json);
        assert_eq!(parsed.unwrap(), sponsored);

        let home = ServiceOnlyHome {
            state: DesktopState::Asleep,
            placement: None,
            since: None,
            sleeps_at: None,
            wake_failure: Some(WakeFailure::NoCapacity),
        };
        let json = serde_json::json!({
            "state": "asleep",
            "placement": null,
            "since": null,
            "wake_failure": "no_capacity",
        });
        assert_eq!(serde_json::to_value(&home).unwrap(), json);
        let parsed = serde_json::from_value::<ServiceOnlyHome>(json);
        assert_eq!(parsed.unwrap(), home);
    }

    /// Pins the names of a KMS host on the transparency page.
    #[test]
    fn kms_host_row_json_snapshot() {
        let row = KmsHostRow {
            index: 2,
            host: KmsHostId {
                cert_key: CertKey::from_array([1; 65]),
                vm: Sha256Digest::new([2; 32]),
            },
            release: semver::Version::new(0, 0, 55),
            recorded_at: 3,
            report: Sha256Digest::new([4; 32]),
            took_over: Some(KmsTakeover {
                index: 5,
                from: CertKey::from_array([6; 65]),
                at: 7,
            }),
        };
        let json = serde_json::json!({
            "index": 2,
            "host": { "cert_key": "01".repeat(65), "vm": "02".repeat(32) },
            "release": "0.0.55",
            "recorded_at": 3,
            "report": "04".repeat(32),
            "took_over": { "index": 5, "from": "06".repeat(65), "at": 7 },
        });
        assert_eq!(serde_json::to_value(&row).unwrap(), json);
        let parsed = serde_json::from_value::<KmsHostRow>(json).unwrap();
        assert_eq!(parsed, row);
    }

    #[test]
    fn verify_accepts_fresh_signed_payloads() {
        let payload = auth(user_pk(), NOW);
        let req = SignedRequest::sign(&key_pair(), &payload);
        assert_eq!(req.verify(NOW).unwrap(), payload);
        let skew = SignedRequest::MAX_CLOCK_SKEW_SECS;
        assert_eq!(req.verify(NOW + skew).unwrap(), payload);
        assert_eq!(req.verify(NOW - skew).unwrap(), payload);

        // Clients may serialize however they like, e.g. in another field
        // order.
        let mut req = SignedRequest::sign(&key_pair(), &payload);
        req.payload = format!(
            "{{\"lifetime_secs\":600,\"issued_at\":{NOW},\"kind\":\"auth\",\
             \"user_pk\":\"{}\"}}",
            req.user_pk,
        );
        req.sig = key_pair().sign_raw(&payload.signed_message(&req.payload));
        assert_eq!(req.verify(NOW).unwrap(), payload);
    }

    /// Pins a sponsor grant's signed bytes: the user's, under its own
    /// domain, naming the sponsor. Recomputed independently with
    /// `@noble/ed25519`.
    #[test]
    fn sponsor_grants_verify() {
        let grant = SignedPayload::SponsorGrant(SponsorGrant {
            user_pk: user_pk(),
            issued_at: NOW,
            sponsor_pk: UserPk::new([1; 32]),
        });
        let req = SignedRequest::sign(&key_pair(), &grant);
        assert_eq!(
            req.payload,
            format!(
                "{{\"kind\":\"sponsor_grant\",\"user_pk\":\"{}\",\
                 \"issued_at\":{NOW},\"sponsor_pk\":\"{}\"}}",
                user_pk(),
                "01".repeat(32),
            ),
        );
        let message = grant.signed_message(&req.payload);
        assert!(message.starts_with(b"lexe.cloud/sponsor_grant/v1{"));
        assert_eq!(
            req.sig.to_string(),
            "d659666b128bb4b84d980f22b70b9b359e5c3ab5a69f3551b967585059e4fda4\
             3e2ddc4e065615374cf5cac5f1ea2ef929102908cf7a7469cbec767133646e03",
        );
        assert_eq!(req.verify(NOW).unwrap(), grant);
    }

    /// Pins a sponsor succession's signed bytes: the new key's, under its
    /// own domain, naming the sponsor it takes over. Verified independently
    /// with Python's `cryptography`.
    #[test]
    fn sponsor_successions_verify() {
        let succession = SignedPayload::SponsorSuccession(SponsorSuccession {
            user_pk: user_pk(),
            issued_at: NOW,
            sponsor_pk: UserPk::new([1; 32]),
        });
        let req = SignedRequest::sign(&key_pair(), &succession);
        assert_eq!(
            req.payload,
            format!(
                "{{\"kind\":\"sponsor_succession\",\"user_pk\":\"{}\",\
                 \"issued_at\":{NOW},\"sponsor_pk\":\"{}\"}}",
                user_pk(),
                "01".repeat(32),
            ),
        );
        let message = succession.signed_message(&req.payload);
        assert!(message.starts_with(b"lexe.cloud/sponsor_succession/v1{"));
        assert_eq!(
            req.sig.to_string(),
            "30779a2c633af78561408134739e7cf25fd3a74db0e11b3477a9e32bd0cc67fd\
             4b5f41ccc931a995165247dda99071a12eb4756ea383bc4ade7c8bc2f943030f",
        );
        assert_eq!(req.verify(NOW).unwrap(), succession);
    }

    /// A sponsored desktop from a server that predates its data disk's id,
    /// its placement and the hold of the desktop alone parses, without them.
    #[test]
    fn sponsored_desktops_of_older_servers_parse() {
        let json = serde_json::json!({
            "user_pk": user_pk(),
            "instance_id": "01".repeat(16),
            "state": "awake",
            "since": NOW,
            "disk_gb": 32,
            "sent_bytes": 0,
            "held_at": null,
            "policy": { "idle_timeout_secs": null },
            "created_at": NOW,
        });
        let desktop = serde_json::from_value::<SponsoredDesktop>(json).unwrap();
        assert_eq!(desktop.state, DesktopState::Awake);
        assert_eq!((desktop.data_disk_id, desktop.placement), (None, None));
        assert_eq!(desktop.wake_failure, None);
        assert_eq!(desktop.desktop_held_at, None);
    }

    /// A wake failure goes by its snake_case name, and one a newer server
    /// adds reads as `Other`.
    #[test]
    fn wake_failures_read_forward() {
        let name = serde_json::to_value(WakeFailure::NoCapacity).unwrap();
        assert_eq!(name, "no_capacity");
        let parse = |name: &str| {
            serde_json::from_value::<WakeFailure>(name.into()).unwrap()
        };
        assert_eq!(parse("host_failed"), WakeFailure::HostFailed);
        assert_eq!(parse("no_power"), WakeFailure::Other);
    }

    #[test]
    fn verify_rejects() {
        let req = SignedRequest::sign(&key_pair(), &auth(user_pk(), NOW));
        let skew = SignedRequest::MAX_CLOCK_SKEW_SECS;
        assert_eq!(req.verify(NOW + skew + 1), Err(InvalidRequest::Stale));
        assert_eq!(req.verify(NOW - skew - 1), Err(InvalidRequest::Stale));

        // Another signer, or a tampered payload.
        let mut other = req.clone();
        other.user_pk = UserPk::new([1; 32]);
        assert_eq!(other.verify(NOW), Err(InvalidRequest::BadSignature));
        let mut tampered = req.clone();
        tampered.payload = tampered.payload.replace("600", "601");
        assert_eq!(tampered.verify(NOW), Err(InvalidRequest::BadSignature));

        // A signature over the same JSON in another kind's domain.
        let signup = SignedPayload::Signup(SignupRequest {
            user_pk: req.user_pk,
            issued_at: NOW,
            email: None,
            invite: None,
        });
        let mut cross_kind = req.clone();
        cross_kind.sig =
            key_pair().sign_raw(&signup.signed_message(&req.payload));
        assert_eq!(cross_kind.verify(NOW), Err(InvalidRequest::BadSignature));

        // Signed by the user, but naming someone else.
        let someone_else = auth(UserPk::new([1; 32]), NOW);
        let req = SignedRequest::sign(&key_pair(), &someone_else);
        assert_eq!(req.verify(NOW), Err(InvalidRequest::SignerMismatch));

        let mut garbage = req;
        garbage.payload = "{\"kind\":\"logout\"}".to_owned();
        assert!(matches!(
            garbage.verify(NOW),
            Err(InvalidRequest::Malformed(_))
        ));
    }

    /// Pins the signed bytes of a request that names its site, which the
    /// frontend's `keys.test.ts` checks too: the payload's members, then
    /// `site`, over the kind's domain.
    #[test]
    fn a_request_signed_for_this_site_verifies() {
        let payload = auth(user_pk(), NOW);
        let req = SignedRequest::sign_for(
            &key_pair(),
            &payload,
            &site("app.lexe.cloud"),
        );
        assert_eq!(
            req.payload,
            "{\"kind\":\"auth\",\
             \"user_pk\":\"7b3e843cd481ce58fa75aeea6274c7ed7716cf836c24348a7e865488fd506d1e\",\
             \"issued_at\":1700000000,\"lifetime_secs\":600,\
             \"site\":\"app.lexe.cloud\"}",
        );
        assert_eq!(
            req.sig.to_string(),
            "46bc43de6433543e921367c2162b3883f21b849da090deb42a13c4a4903bec22\
             66e5e9123cf9bfdacc7712ea0298173bf47f5248751668fc5baa4793d7d83e07",
        );
        for takes_unnamed in [false, true] {
            let sites = sites(takes_unnamed);
            assert_eq!(req.verify_for(NOW, &sites).unwrap(), payload);
        }

        for payload in each_kind() {
            let local = site("localhost:3100");
            let req = SignedRequest::sign_for(&key_pair(), &payload, &local);
            assert_eq!(req.verify_for(NOW, &sites(false)).unwrap(), payload);
        }
    }

    #[test]
    fn a_request_signed_for_another_site_is_refused() {
        assert_eq!(
            InvalidRequest::WrongSite.to_string(),
            "Signed for another site",
        );
        for payload in each_kind() {
            for other in ["staging.lexe.cloud", "localhost:3101"] {
                let req = SignedRequest::sign_for(
                    &key_pair(),
                    &payload,
                    &site(other),
                );
                for takes_unnamed in [false, true] {
                    let sites = sites(takes_unnamed);
                    let refused = req.verify_for(NOW, &sites);
                    assert_eq!(refused, Err(InvalidRequest::WrongSite));
                }
            }
        }
    }

    #[test]
    fn a_request_that_names_no_site_is_taken_until_the_server_requires_one() {
        assert_eq!(
            InvalidRequest::NoSite.to_string(),
            "This request names no site. Update the app that signed it.",
        );
        for payload in each_kind() {
            let req = SignedRequest::sign(&key_pair(), &payload);
            assert_eq!(req.verify_for(NOW, &sites(true)).unwrap(), payload);
            let refused = req.verify_for(NOW, &sites(false));
            assert_eq!(refused, Err(InvalidRequest::NoSite));
        }

        // The site is checked after the rest, as `verify` checks it.
        let req = SignedRequest::sign(&key_pair(), &auth(user_pk(), NOW));
        let skew = SignedRequest::MAX_CLOCK_SKEW_SECS;
        let stale = req.verify_for(NOW + skew + 1, &sites(false));
        assert_eq!(stale, Err(InvalidRequest::Stale));
    }

    /// The member changed or removed after signing fails as a bad signature.
    #[test]
    fn the_site_is_under_the_signature() {
        let req = SignedRequest::sign_for(
            &key_pair(),
            &auth(user_pk(), NOW),
            &site("staging.lexe.cloud"),
        );
        let member = ",\"site\":\"staging.lexe.cloud\"";
        assert!(req.payload.contains(member), "{}", req.payload);
        for tampered in [",\"site\":\"app.lexe.cloud\"", ""] {
            let mut req = req.clone();
            req.payload = req.payload.replace(member, tampered);
            for takes_unnamed in [false, true] {
                let sites = sites(takes_unnamed);
                let refused = req.verify_for(NOW, &sites);
                assert_eq!(refused, Err(InvalidRequest::BadSignature));
            }
        }
    }

    #[test]
    fn a_request_that_names_its_site_twice_is_malformed() {
        let payload = auth(user_pk(), NOW);
        let json = serde_json::to_string(&payload).unwrap();
        let open = json.strip_suffix('}').unwrap();
        for second in ["app.lexe.cloud", "staging.lexe.cloud"] {
            let mut req = SignedRequest::sign(&key_pair(), &payload);
            req.payload = format!(
                "{open},\"site\":\"app.lexe.cloud\",\"site\":\"{second}\"}}"
            );
            req.sig =
                key_pair().sign_raw(&payload.signed_message(&req.payload));
            let refused = req.verify_for(NOW, &sites(true));
            assert!(
                matches!(refused, Err(InvalidRequest::Malformed(_))),
                "{refused:?}",
            );
        }
    }

    /// `verify`, as a server that predates the member runs it, takes a
    /// request that names a site, and reads the payload that was signed.
    #[test]
    fn an_older_server_takes_a_request_that_names_a_site() {
        for payload in each_kind() {
            let local = site("localhost:3100");
            let req = SignedRequest::sign_for(&key_pair(), &payload, &local);
            assert_eq!(req.verify(NOW).unwrap(), payload);
        }
    }

    #[test]
    fn a_site_name_is_1_to_255_bytes_of_a_host_and_its_port() {
        let longest = "a".repeat(SiteName::MAX_LEN);
        for name in [
            "app.lexe.cloud",
            "staging.lexe.cloud",
            "localhost:3100",
            "127.0.0.1:5173",
            "[::1]:3100",
            "xn--lxe-bma.example",
            "a",
            &longest,
        ] {
            assert_eq!(SiteName::from_str(name).unwrap().as_str(), name);
            let json = serde_json::to_value(site(name)).unwrap();
            assert_eq!(json, name);
            let parsed = serde_json::from_value::<SiteName>(json).unwrap();
            assert_eq!(parsed, site(name));
        }

        let too_long = "a".repeat(SiteName::MAX_LEN + 1);
        for name in [
            "",
            &too_long,
            "App.lexe.cloud",
            "app.lexe.cloud/",
            "https://app.lexe.cloud",
            "app lexe cloud",
            "app_lexe.cloud",
            "lexé.cloud",
            "app.lexe.cloud\n",
        ] {
            assert_eq!(
                SiteName::from_str(name),
                Err(InvalidSiteName),
                "{name}"
            );
            let json = serde_json::Value::from(name);
            assert!(
                serde_json::from_value::<SiteName>(json).is_err(),
                "{name}"
            );
        }

        // As a request's member: a server refuses it as malformed.
        let payload = auth(user_pk(), NOW);
        let json = serde_json::to_string(&payload).unwrap();
        let open = json.strip_suffix('}').unwrap();
        let mut req = SignedRequest::sign(&key_pair(), &payload);
        req.payload = format!("{open},\"site\":\"App.lexe.cloud\"}}");
        req.sig = key_pair().sign_raw(&payload.signed_message(&req.payload));
        let refused = req.verify_for(NOW, &sites(true));
        assert!(
            matches!(refused, Err(InvalidRequest::Malformed(_))),
            "{refused:?}",
        );
    }

    /// A site names its source tree if it has one, and an older server's,
    /// which names neither it nor the fleet's disk size, still reads.
    #[test]
    fn site_names_its_source_tree() {
        let tree = "c869c34be1e2be4f2967c0af496b00bf56b2a59a";
        let site = Site {
            deploy_env: "staging".to_owned(),
            fleet_disk_gb: Some(32),
            signup_open: false,
            source_tree: Some(tree.to_owned()),
            takes_email: false,
        };
        let json = serde_json::to_value(&site).unwrap();
        assert_eq!(json["source_tree"], tree);
        assert_eq!(serde_json::from_value::<Site>(json).unwrap(), site);

        let unnamed = Site {
            source_tree: None,
            ..site
        };
        let json = serde_json::to_value(&unnamed).unwrap();
        assert!(json.get("source_tree").is_none(), "{json}");

        let older = r#"{"deploy_env":"prod"}"#;
        let older = serde_json::from_str::<Site>(older).unwrap();
        let expected = Site {
            deploy_env: "prod".to_owned(),
            fleet_disk_gb: None,
            signup_open: true,
            source_tree: None,
            takes_email: true,
        };
        assert_eq!(older, expected);
    }
}
