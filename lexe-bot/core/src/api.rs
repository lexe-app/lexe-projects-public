//! The backend's HTTP API models, under `/v1`.
//!
//! A device proves it holds the account key, and a home its own key or the
//! agent key, by signing: a signed signup creates the account, and a signed
//! auth request mints a short-lived bearer token, which every other route
//! takes as `Authorization: Bearer <token>`. The `auth_key` table ties each
//! key to the account with a [`Scope`].
//!
//! Signatures cover plain bytes, not a canonical serialization, so that any
//! language can produce them: an ed25519 signature over the payload's
//! [`domain`](SignedPayload::domain) followed by its JSON exactly as sent.
//!
//! The routes, with the [`Scope`] each takes, and body → response:
//!
//! - `POST /v1/signup/code`: [`SignupCodeRequest`] → [`SignupCodeResponse`].
//! - `POST /v1/signup`, signed: [`SignedRequest`] of [`SignupRequest`] →
//!   [`SignupResponse`].
//! - `POST /v1/login/start`: [`LoginStartRequest`] → [`LoginStartResponse`].
//! - `POST /v1/login/code`: [`LoginCodeRequest`] → [`FlowResponse`].
//! - `POST /v1/login/finish`: [`LoginFinishRequest`] → [`LoginFinishResponse`].
//! - `POST /v1/auth`, signed: [`SignedRequest`] of [`AuthRequest`] →
//!   [`AuthResponse`].
//! - `POST /v1/reset/start`: [`ResetStartRequest`] → [`Empty`].
//! - `POST /v1/reset/look`: [`LinkRequest`] → [`LinkResponse`].
//! - `POST /v1/reset`, signed: [`SignedRequest`] of [`ResetRequest`] →
//!   [`ResetResponse`].
//! - `POST /v1/reset/renewal`: [`LinkRequest`] → [`Renewal`].
//! - `POST /v1/recover/start`: [`RecoverStartRequest`] →
//!   [`RecoverStartResponse`].
//! - `GET /v1/signup/policy`: → [`SignupPolicy`].
//! - `POST /v1/waitlist/join`: [`WaitlistJoinRequest`] → [`Empty`].
//! - `POST /v1/waitlist/confirm`: [`LinkRequest`] → [`Empty`].
//! - `POST /v1/waitlist/leave`: [`LinkRequest`] → [`Empty`].
//! - `PUT /v1/account/password`, account: [`SetPasswordRequest`] →
//!   [`PasswordResponse`].
//! - `PUT /v1/account/recovery`, account: [`SetRecoveryRequest`] → [`Empty`].
//! - `POST /v1/account/delete`, account: [`DeleteAccountRequest`] → [`Empty`].
//! - `GET /v1/account`, account: → [`Account`].
//! - `POST /v1/account/email/code`, account: [`EmailRequest`] →
//!   [`FlowResponse`].
//! - `PUT /v1/account/email`, account: [`SetEmailRequest`] → [`Empty`].
//! - `DELETE /v1/account/email`, account: [`RemoveEmailRequest`] → [`Empty`].
//! - `POST /v1/report`, account: [`ReportRequest`] → [`Empty`].
//! - `PUT /v1/feedback?pictures=<n>&chat=true` ([`FeedbackQuery`]), account: a
//!   sealed [`Feedback`](crate::feedback::Feedback)'s bytes, at most
//!   [`MAX_SEALED_LEN`](crate::feedback::MAX_SEALED_LEN) →
//!   [`FeedbackResponse`].
//! - `POST /v1/log/append`, account, agent or home: [`AppendRequest`] →
//!   [`AppendResponse`].
//! - `POST /v1/log/append-if`, account, agent or home: [`AppendIfRequest`] →
//!   [`AppendResponse`].
//! - `GET /v1/log/read`, account, agent or home: [`ReadQuery`] →
//!   [`ReadResponse`].
//! - `GET /v1/log/live`, account, agent or home: a WebSocket of [`LiveStart`],
//!   then [`LiveMessage`]s.
//! - `POST /v1/log/purge`, account: [`PurgeRequest`] → [`PurgeResponse`].
//! - `PUT` and `GET /v1/blob/{hash}`, account, agent or home: a sealed blob's
//!   bytes, at most [`MAX_BLOB_LEN`](crate::seal::MAX_BLOB_LEN), whose SHA-256
//!   the server checks is `hash`.
//! - `PUT /v1/homes/{home}`, account: [`PutHomeRequest`] → [`HomeStatus`].
//! - `DELETE /v1/homes/{home}`, account: → [`Empty`].
//! - `GET /v1/homes`, account: → [`HomesResponse`].
//! - `POST /v1/homes/{home}/wake?without_computer=true` ([`WakeQuery`]),
//!   account: → [`WakeResponse`].
//! - `POST /v1/homes/{home}/wake/timings`, account: [`WakeTimings`] →
//!   [`Empty`].
//! - `PUT /v1/homes/{home}/desktop`, account: [`PutDesktopRequest`] →
//!   [`HomeStatus`].
//! - `POST /v1/home/start`, agent or home: [`HomeStartRequest`] →
//!   [`HomeStartResponse`].
//! - `POST /v1/home/outside`, agent alone: [`OutsideKeyRequest`] →
//!   [`OutsideKeyResponse`].
//! - `DELETE /v1/home/outside?home=<id>` ([`HomeQuery`]), agent alone: →
//!   [`Empty`].
//! - `PUT /v1/home/alarm`, agent or home: [`AlarmRequest`] → [`Empty`].
//! - `PUT /v1/home/busy`, agent or home: [`BusyRequest`] → [`Empty`].
//! - `POST /v1/home/usage`, agent or home: [`UsageReport`] → [`Empty`].
//! - `POST /v1/home/timings`, agent alone: [`StartTimings`] → [`Empty`].
//! - `POST /v1/home/slow`, agent alone: [`SlowRequest`] → [`Empty`].
//! - `POST /v1/home/connect`, agent or home: [`HomeConnectRequest`] →
//!   [`HomeConnectResponse`].
//! - `GET /v1/home/connect?home=<id>&state=<hex>` ([`HomeConnectQuery`]), agent
//!   or home: → [`ConnectReturn`], or nothing (204) before the provider's
//!   redirect.
//! - `GET /v1/connect/return`, public: a provider's redirect → a redirect to
//!   `/open`, a page.
//! - `GET /v1/connect/client`, public: → lexe.bot's OAuth client metadata
//!   document, whose URL is its client id at an MCP server.
//! - `GET /v1/home/vault?home=<id>` ([`HomeQuery`]), agent or home: →
//!   [`VaultResponse`].
//! - `PUT /v1/home/vault`, agent or home: [`PutVaultRequest`] → [`Empty`].
//! - `GET /v1/models`, account: → [`ModelsResponse`].
//! - `GET /v1/credits` ([`CreditsQuery`]), account: → [`CreditsResponse`].
//! - `POST /v1/plan/checkout`, account: [`PlanCheckoutRequest`] → [`Payment`].
//! - `POST /v1/plan/portal`, account: → [`PortalResponse`].
//! - `PUT /v1/plan/renewal`, account: [`RenewalRequest`] → [`Renewal`].
//! - `PUT /v1/plan/method`, account: [`PlanMethodRequest`] → [`PayMethods`].
//! - `POST /v1/plan/retry`, account: → [`Payment`].
//! - `POST /v1/apple/transactions`, account: [`AppleTransactionsRequest`] →
//!   [`AppleTransactionsResponse`].
//! - `POST /v1/card`, account: [`SaveCardRequest`] → [`Payment`].
//! - `POST /v1/topups`, account: [`TopUpRequest`] → [`Payment`].
//! - `POST /v1/trial`, account: [`TrialRequest`] → [`TrialResponse`].
//! - `GET /v1/payments/{id}`, account: → [`Payment`].
//! - `POST /v1/wallets/lexe/start`, account: [`LexeStartRequest`] →
//!   [`ConnectStarted`].
//! - `POST /v1/wallets/nwc/start`, account: [`NwcStartRequest`] →
//!   [`ConnectStarted`].
//! - `POST /v1/wallets/nwc`, account: [`NwcPasteRequest`] → [`WalletStatus`].
//! - `POST /v1/wallets/fake`, account, in dev: [`FakeWalletRequest`] →
//!   [`WalletStatus`].
//! - `DELETE /v1/wallets/{id}`, account: → [`Empty`].
//! - `POST /v1/wallet/lexe/callback/{flow_id}`, public: a Lexe wallet's
//!   LexeConnect answer → nothing.
//! - `POST /v1/wallet/nwc/flows/{flow_id}/complete`, account:
//!   [`NwcCompleteRequest`] → [`ConnectFlow`].
//! - `GET /v1/wallet/flows/{flow_id}`, account: → [`ConnectFlow`].
//! - `DELETE /v1/wallet`, `POST /v1/wallet/fake`, `POST /v1/wallet/lexe/start`,
//!   `POST /v1/wallet/nwc` and `POST /v1/wallet/nwc/start`, account: as the
//!   `/v1/wallets/...` routes, for clients before several wallets, on the
//!   wallet that a request naming none means ([`CreditsResponse::wallet`]).
//! - `POST /v1/stripe/webhook`, signed by Stripe: an event → nothing.
//! - `POST /v1/apple/notifications`, signed by Apple: a notification → nothing.
//! - `POST /v1/postmark/webhook`, Postmark's, by HTTP Basic auth: a notice →
//!   nothing.
//! - `GET /v1/cloud/sponsor`, public: → [`CloudSponsorResponse`].
//! - `GET /v1/admin/accounts` ([`AccountsQuery`]), account (an admin's): →
//!   [`AccountsResponse`].
//! - `GET /v1/admin/accounts/{account}` ([`AccountDetailQuery`]), account (an
//!   admin's): → [`AccountDetail`].
//! - `POST /v1/admin/accounts/{account}/adjust`, account (an admin's):
//!   [`AdjustRequest`] → nothing (204).
//! - `POST /v1/admin/accounts/{account}/plan`, account (an admin's):
//!   [`PlanRequest`] → [`PlanStatus`].
//! - `POST /v1/admin/accounts/{account}/desktop/delete`, account (an admin's):
//!   → nothing (204).
//! - `POST /v1/admin/accounts/{account}/delete`, account (an admin's): →
//!   nothing (204).
//! - `POST /v1/admin/invites`, account (an admin's): [`InviteRequest`] →
//!   [`InviteResponse`].
//! - `GET /v1/admin/invites`, account (an admin's): → [`InvitesResponse`].
//! - `POST /v1/admin/invites/{id}/revoke`, account (an admin's): → nothing
//!   (204).
//! - `GET /v1/admin/waitlist`, account (an admin's): → [`WaitlistResponse`].
//! - `POST /v1/admin/waitlist/invite`, account (an admin's):
//!   [`WaitlistInviteRequest`] → [`WaitlistInviteResponse`].
//! - `POST /v1/admin/waitlist/remove`, account (an admin's):
//!   [`WaitlistRemoveRequest`] → nothing (204).
//! - `GET /v1/admin/feeds`, account (an admin's): → [`FeedsResponse`].
//! - `GET /v1/admin/free?days=<n>` ([`FreeQuery`]), account (an admin's): →
//!   [`FreeReport`].
//! - `GET /v1/admin/status`, account (an admin's): → [`StatusResponse`].
//! - `GET /v1/admin/feedback?since=<id>` ([`FeedbackListQuery`]), account (an
//!   admin's or a feedback reader's): → [`FeedbackList`].
//! - `GET /v1/admin/feedback/{id}`, account (an admin's or a feedback
//!   reader's): → a sealed feedback's bytes.
//! - `DELETE /v1/admin/feedback/{id}`, account (an admin's or a feedback
//!   reader's): → nothing (204).
//! - `GET /v1/relay/home?home=<id>` ([`HomeQuery`]), agent or home: a WebSocket
//!   of [`TokenMessage`], then [`RelayMessage`]s.
//! - `GET /v1/relay/client?home=<id>&wait=true` ([`RelayClientQuery`]),
//!   account: a WebSocket of [`TokenMessage`], then the session's binary
//!   messages.
//! - `POST /v1/attach/1`, public: [`AttachWrite`] → [`Empty`], which opens the
//!   flow ([`attach`](crate::attach)).
//! - `GET /v1/attach/1?flow=<hex>` ([`AttachQuery`]), account: →
//!   [`AttachRead`].
//! - `POST /v1/attach/2`, account: [`AttachWrite`] → [`Empty`].
//! - `GET /v1/attach/2?flow=<hex>` ([`AttachQuery`]), public: → [`AttachRead`].
//! - `POST /v1/attach/3`, public: [`AttachWrite`] → [`Empty`].
//! - `GET /v1/attach/3?flow=<hex>` ([`AttachQuery`]), account: →
//!   [`AttachRead`], which ends the flow.
//!
//! A route that names a home takes the account key's token for any of the
//! account's homes, and a home's for that home alone. It takes the agent
//! key's for the cloud home, and for a machine home only while the backend's
//! `lexebot` floor is below the first release that signs in with a machine
//! home's own key. Any other token gets 403 `InsufficientScope`.
//!
//! Browsers can't set a WebSocket's headers, so its first message carries
//! the token. A failed request answers with a 4xx or 5xx status and an
//! [`ErrorResponse`] whose code is a [`BotErrorKind`].
//!
//! Every request names the [`Software`] that sent it in the
//! [`HEADER`](crate::version::HEADER) header, and a socket in its first
//! message's `client`. The backend refuses a program older than it takes with
//! 426 `UpdateRequired`, or on a socket, a close that carries it.

use std::{collections::BTreeMap, fmt};

use lexe_cloud_core::{
    api::{
        DesktopState as CloudDesktopState, Placement, ServiceOnlyPlacement,
        SignedRequest as CloudSignedRequest,
    },
    ids::{DataDiskId, InstanceId},
    keys::UserPk,
};
use lexe_crypto::{ed25519, rng::Crng};
use lexe_serde::base64_or_bytes;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use serde_with::{DefaultOnError, DisplayFromStr, serde_as};

use crate::{
    attach::{AttachFlow, AttachMessage},
    enclave::PrivacyLevel,
    ids::{AccountNumber, BlobHash, Effort, HomeId, ModelId},
    keys::{
        AuthSecret, BotSeed, KdfParams, RecoveryCode, RecoveryId, SealedSeed,
    },
    log::{ConnectionProvider, HomeKind, Usage},
    outside::{OutsideModel, OutsideProvider},
    version::Software,
};

// --- Signed requests --- //

/// The body of `POST /v1/signup`, `POST /v1/auth` and `POST /v1/reset`: a
/// [`SignedPayload`] and the signature over it.
#[serde_as]
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct SignedRequest {
    /// The signer: the account key (for a reset, the new one), or for
    /// `auth` the agent key or a machine home's own key.
    pub pk: ed25519::PublicKey,
    /// A [`SignedPayload`] as JSON: the exact string that was signed.
    pub payload: String,
    /// `pk`'s signature over the payload's domain followed by `payload`.
    /// Hex.
    #[serde_as(as = "DisplayFromStr")]
    pub sig: ed25519::Signature,
}

/// What a [`SignedRequest`] asks for, tagged by its `kind`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // Few, and short-lived
pub enum SignedPayload {
    Signup(SignupRequest),
    Auth(AuthRequest),
    Reset(ResetRequest),
}

/// Creates an account for the account key `pk`.
#[derive(Serialize, Deserialize)]
pub struct SignupRequest {
    pub pk: ed25519::PublicKey,
    /// Unix seconds.
    pub issued_at: u64,
    /// The agent key, which gets the `agent` scope.
    pub agent_pk: ed25519::PublicKey,
    pub kdf: KdfParams,
    /// The server stores its SHA-256.
    pub auth_secret: AuthSecret,
    pub sealed_seed: SealedSeed,
    pub recovery: RecoveryPair,
    /// For an account that signs in with an email, a code mailed to it by
    /// `POST /v1/signup/code`. The address is the code's flow's.
    pub email: Option<MailedCode>,
    /// Creates the cloud home and its desktop.
    pub cloud: Option<CloudSignup>,
    /// An invite an admin made, which a signup needs where the server says
    /// so ([`BotErrorKind::InviteRequired`]).
    pub invite: Option<String>,
}

/// `GET /v1/cloud/sponsor`: lexe.bot's sponsor account on lexe.cloud, which
/// a [`CloudSignup`]'s grant names.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CloudSponsorResponse {
    pub sponsor_pk: UserPk,
}

/// The cloud home a signup creates, and lexe.cloud's permission to create
/// its desktop.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CloudSignup {
    pub home: HomeId,
    /// lexe.cloud's `sponsor_grant`, signed by the user key derived from
    /// the account's root secret.
    pub grant: CloudSignedRequest,
}

/// The account's recovery code, as the server keeps it: the code's id, by
/// which `POST /v1/recover/start` finds the account, and the account's seed
/// sealed under the code's key, which that answers.
#[derive(Debug, Serialize, Deserialize)]
pub struct RecoveryPair {
    pub recovery_id: RecoveryId,
    /// [`Self::SEALED_SEED_LEN`] bytes.
    pub sealed_seed: SealedSeed,
}

/// Mints a bearer token for `pk`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AuthRequest {
    pub pk: ed25519::PublicKey,
    /// Unix seconds.
    pub issued_at: u64,
    /// How long the token lives, at most [`Self::MAX_LIFETIME_SECS`].
    pub lifetime_secs: u32,
}

/// Why a [`SignedRequest`] was rejected.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum InvalidRequest {
    #[error("Malformed payload: {0}")]
    Malformed(String),
    #[error("Invalid signature")]
    BadSignature,
    #[error("The payload's pk is not the signer's")]
    SignerMismatch,
    #[error(
        "Stale request: issued_at must be within {} seconds of the server's \
         clock",
        SignedRequest::MAX_CLOCK_SKEW_SECS
    )]
    Stale,
}

/// What a key in the `auth_key` table may do for its account.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// The account key: everything.
    Account,
    /// The agent key: the routes a home calls, and the log and blobs.
    Agent,
    /// A machine home's own key: the routes a home calls, for that home
    /// alone, and the log and blobs.
    Home,
}

impl RecoveryPair {
    /// The length of a 32-byte seed sealed under a recovery key.
    pub const SEALED_SEED_LEN: usize = 81;

    /// The pair of `code` for the account of `seed`.
    pub fn new<R: Crng>(
        rng: &mut R,
        code: &RecoveryCode,
        seed: &BotSeed,
    ) -> Self {
        Self {
            recovery_id: code.derive_recovery_id(),
            sealed_seed: code.derive_recovery_key().seal_seed(rng, seed),
        }
    }
}

impl SignedRequest {
    /// How far `issued_at` may be from the server's clock.
    pub const MAX_CLOCK_SKEW_SECS: u64 = 5 * 60;

    /// Signs `payload` with `key_pair`.
    pub fn sign(key_pair: &ed25519::KeyPair, payload: &SignedPayload) -> Self {
        let json = serde_json::to_string(payload).expect("Payloads serialize");
        let sig = key_pair.sign_raw(&payload.signed_message(&json));
        Self {
            pk: *key_pair.public_key(),
            payload: json,
            sig,
        }
    }

    /// The payload, if `pk` signed it, it names `pk`, and it was issued
    /// within [`Self::MAX_CLOCK_SKEW_SECS`] of `now` (unix seconds).
    pub fn verify(&self, now: u64) -> Result<SignedPayload, InvalidRequest> {
        let payload = serde_json::from_str::<SignedPayload>(&self.payload)
            .map_err(|e| InvalidRequest::Malformed(e.to_string()))?;
        let message = payload.signed_message(&self.payload);
        ed25519::verify::signed_bytes_by_signer(&self.pk, &message, &self.sig)
            .map_err(|_| InvalidRequest::BadSignature)?;

        let (pk, issued_at) = match &payload {
            SignedPayload::Signup(req) => (req.pk, req.issued_at),
            SignedPayload::Auth(req) => (req.pk, req.issued_at),
            SignedPayload::Reset(req) => (req.pk, req.issued_at),
        };
        if pk != self.pk {
            return Err(InvalidRequest::SignerMismatch);
        }
        if issued_at.abs_diff(now) > Self::MAX_CLOCK_SKEW_SECS {
            return Err(InvalidRequest::Stale);
        }
        Ok(payload)
    }
}

impl SignedPayload {
    /// Prefixes the signed bytes, so that a signature over one kind of
    /// payload never verifies as another, nor as lexe.cloud's.
    pub fn domain(&self) -> &'static [u8] {
        match self {
            Self::Signup(_) => b"lexe.bot/signup/v1",
            Self::Auth(_) => b"lexe.bot/auth/v1",
            Self::Reset(_) => b"lexe.bot/reset/v1",
        }
    }

    /// What the key signs: the domain, then the payload's JSON.
    fn signed_message(&self, json: &str) -> Vec<u8> {
        [self.domain(), json.as_bytes()].concat()
    }
}

impl AuthRequest {
    pub const MAX_LIFETIME_SECS: u32 = 10 * 60;
}

// --- Account --- //

/// `POST /v1/signup`'s response.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SignupResponse {
    pub account: AccountNumber,
}

/// `POST /v1/login/start`: the first step of signing in with a password,
/// naming the account by its number or by its email.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginStartRequest {
    Account(AccountNumber),
    Email(String),
}

/// How to stretch the account's password. A number or an email with no
/// account gets parameters derived from a server secret, so that neither
/// can be probed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LoginStartResponse {
    pub kdf: KdfParams,
}

/// `POST /v1/login/code`: proves the password of the account that signs in
/// with `email`, which mails it a code for [`LoginFinishRequest::Email`].
/// `BadLogin` otherwise, an unknown address included.
#[derive(Serialize, Deserialize)]
pub struct LoginCodeRequest {
    pub email: String,
    pub auth_secret: AuthSecret,
    /// As [`SignupCodeRequest::flow`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
}

/// `POST /v1/login/finish`: proves the password, and for a sign-in by email
/// the mailbox, with a code from `POST /v1/login/code`. `BadLogin` for a
/// wrong password, then `BadCode` for a wrong code. Rate limited per IP and
/// per account. A body with fields of both, or a code by number, is refused,
/// as no variant has them all.
#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum LoginFinishRequest {
    Account {
        account: AccountNumber,
        auth_secret: AuthSecret,
    },
    Email {
        email: String,
        auth_secret: AuthSecret,
        code: MailedCode,
    },
}

/// The account's seed, sealed under the password's unlock key.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LoginFinishResponse {
    pub sealed_seed: SealedSeed,
    /// As [`AuthResponse::sign_in_generation`], which the device signs in
    /// at. 0 when absent, as from an older server.
    #[serde(default)]
    pub sign_in_generation: u64,
}

/// `POST /v1/auth`'s response.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct AuthResponse {
    /// 32 random bytes, base64url without padding. The server keeps its
    /// SHA-256.
    pub token: String,
    /// Unix seconds.
    pub expires_at: u64,
    /// How many times the account's password has changed since its secret
    /// was made, at sign-up or its last reset, as the token was minted. A
    /// device that signed in at a lower one was signed out by a change on
    /// another device. 0 when absent, as from an older server.
    #[serde(default)]
    pub sign_in_generation: u64,
}

/// `PUT /v1/account/password`: a new password, or the old one after
/// unlocking with the recovery code. Everything sealed under the old
/// password is replaced at once. A token alone is any device left unlocked,
/// so `proof` proves the user again. The change signs out the account's
/// other devices, by ending their tokens, and raises the account's
/// [`AuthResponse::sign_in_generation`]; its homes go on.
#[derive(Debug, Serialize, Deserialize)]
pub struct SetPasswordRequest {
    pub kdf: KdfParams,
    pub auth_secret: AuthSecret,
    pub sealed_seed: SealedSeed,
    pub proof: PasswordProof,
}

/// What proves the user to `PUT /v1/account/password`, tagged by its name.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PasswordProof {
    /// The current password's auth secret, as at `login/finish`.
    AuthSecret(AuthSecret),
    /// In the recovery code's flow, the code's id, as at `recover/start`.
    RecoveryId(RecoveryId),
}

/// `PUT /v1/account/password`'s response.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PasswordResponse {
    /// The account's [`AuthResponse::sign_in_generation`] from the change
    /// on, which the device that made it signs in at. 0 when absent, as
    /// from an older server.
    #[serde(default)]
    pub sign_in_generation: u64,
}

/// `PUT /v1/account/recovery`: replaces the account's recovery code, or
/// gives an account that has none its first. The user proves the password
/// again, as for [`DeleteAccountRequest`].
#[derive(Debug, Serialize, Deserialize)]
pub struct SetRecoveryRequest {
    pub auth_secret: AuthSecret,
    #[serde(flatten)]
    pub recovery: RecoveryPair,
}

/// `POST /v1/account/delete`: deletes the account, at once and for good.
/// A token alone is any device left unlocked, so the user proves the
/// password again, with its auth secret as at `login/finish`.
#[derive(Debug, Serialize, Deserialize)]
pub struct DeleteAccountRequest {
    pub auth_secret: AuthSecret,
}

/// `GET /v1/account`: the caller's account.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub account: AccountNumber,
    /// The address it signs in with, which a mailed code confirmed.
    pub email: Option<String>,
    /// The mail provider no longer sends to `email`, after a hard bounce,
    /// a spam complaint or a suppression by hand, so its user should change
    /// it. True only with an email, until it changes or the provider sends
    /// to it again. False when absent, as from an older server.
    #[serde(default)]
    pub email_refused: bool,
    /// The account has no recovery code. One made before codes could be
    /// replaced has none until it makes one. False when absent, as from an
    /// older server.
    #[serde(default)]
    pub no_recovery_code: bool,
    /// As [`CreditsResponse::balance_micro`].
    pub balance_micro: i64,
    /// As [`CreditsResponse::spendable_micro`].
    pub spendable_micro: i64,
    pub plan: Option<PlanStatus>,
    /// As [`CreditsResponse::free`].
    #[serde(default)]
    pub free: Option<FreeStatus>,
    pub offer: Offer,
    pub homes: Vec<HomeStatus>,
    /// As [`CreditsResponse::wallet`].
    pub wallet: Option<WalletStatus>,
    /// As [`CreditsResponse::methods`].
    #[serde(default)]
    pub methods: PayMethods,
    /// The providers the backend connects the user's mail and calendar at,
    /// by name: those [`HomeStartResponse::connect`] gives clients for.
    /// Empty from an older server.
    #[serde(default)]
    pub connect: Vec<ConnectionProvider>,
}

// --- Mailed codes --- //

/// `POST /v1/signup/code`: mails a code for [`SignupRequest::email`] to
/// `email`. An address that an account signs in with is mailed a notice
/// instead, under the same answer. Where signups need an invite, a bad or
/// missing one is refused first, with `InviteRequired`, before any mail;
/// the sign-up then uses it.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct SignupCodeRequest {
    pub email: String,
    pub invite: Option<String>,
    /// An earlier answer's flow, as "Send a new code" sends it. While that
    /// flow is live for this address and purpose, it takes the new code
    /// beside its others and is the answer again, so that an earlier mail's
    /// code still works. Otherwise, as when absent, a new flow starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
}

/// `POST /v1/account/email/code`: mails a code for `PUT /v1/account/email`
/// to `email`. An address that another account signs in with is mailed a
/// notice instead, under the same answer.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct EmailRequest {
    pub email: String,
    /// As [`SignupCodeRequest::flow`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
}

/// `POST /v1/signup/code`'s answer: the mailed code's flow, and what the
/// invite gives.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SignupCodeResponse {
    #[serde(flatten)]
    pub mailed: FlowResponse,
    /// The months of the plan that the invite comps the account: 0 for
    /// none, as where signups need no invite, or from an older server.
    #[serde(default)]
    pub invite_months: u32,
}

/// A mailed code's flow, for [`MailedCode::flow`].
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct FlowResponse {
    pub flow: String,
    /// The server keeps the mail to the request's address for anyone to
    /// read at `GET /fake/mail`, and sends none, as a server that sends no
    /// mail does, and dev and staging servers do for an address reserved
    /// for testing. It depends on the address alone, whatever was mailed.
    /// False when absent, as from an older server.
    #[serde(default)]
    pub mail_kept: bool,
}

/// A code from a mail, with the flow that the request for it answered.
/// Only the client that asked knows the flow, so only it can redeem the
/// code.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct MailedCode {
    pub flow: String,
    pub code: String,
}

/// `PUT /v1/account/email`: makes the address that `code` was mailed to the
/// account's email. A link mailed there can reset the account, so the user
/// proves the password again, as for [`DeleteAccountRequest`].
#[derive(Debug, Serialize, Deserialize)]
pub struct SetEmailRequest {
    pub auth_secret: AuthSecret,
    pub code: MailedCode,
}

/// `DELETE /v1/account/email`: removes the account's email, once the user
/// proves the password again, as for [`SetEmailRequest`].
#[derive(Debug, Serialize, Deserialize)]
pub struct RemoveEmailRequest {
    pub auth_secret: AuthSecret,
}

// --- Resets --- //

/// `POST /v1/reset/start`, signed out: if `email` is an account's address,
/// mails it a link that resets the account and a link that only stops its
/// plan's renewal. The answer is the same whether or not an account has the
/// address, so the client says only that a mail goes to it if one does.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ResetStartRequest {
    pub email: String,
}

/// A mailed link's token, for `POST /v1/reset/look` and the route of its
/// [`LinkPurpose`], or for the waiting list's routes. A link is
/// `{origin}/reset#<token>`, `{origin}/renewal#<token>`,
/// `{origin}/waitlist/confirm#<token>` or `{origin}/waitlist/leave#<token>`:
/// its page reads the token from the fragment and clears it from the
/// address bar at once, and never logs it.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct LinkRequest {
    pub token: String,
}

/// Gives the account of a [`LinkPurpose::Reset`] link a new secret, which
/// these fields carry as a [`SignupRequest`]'s do. `pk` is the new account
/// key, which signs.
#[derive(Serialize, Deserialize)]
pub struct ResetRequest {
    /// The link's token.
    pub token: String,
    pub pk: ed25519::PublicKey,
    /// Unix seconds.
    pub issued_at: u64,
    pub agent_pk: ed25519::PublicKey,
    pub kdf: KdfParams,
    pub auth_secret: AuthSecret,
    pub sealed_seed: SealedSeed,
    pub recovery: RecoveryPair,
    pub cloud: Option<CloudSignup>,
}

/// `POST /v1/recover/start`: the sealed seed of the account whose recovery
/// code has `recovery_id`, for the client to open and then set a password
/// with, as at `PUT /v1/account/password`. 404 `NotFound` if no account
/// has the code, as after it was replaced, or its account was reset or
/// deleted.
#[derive(Debug, Serialize, Deserialize)]
pub struct RecoverStartRequest {
    pub recovery_id: RecoveryId,
}

/// `POST /v1/recover/start`'s response.
#[derive(Debug, Serialize, Deserialize)]
pub struct RecoverStartResponse {
    /// The account's seed, sealed under the recovery code's key.
    pub sealed_seed: SealedSeed,
}

/// `POST /v1/reset`'s response.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ResetResponse {
    pub account: AccountNumber,
    /// The account's log epoch from now on, which the new keys' replica
    /// starts at.
    pub epoch: u32,
    /// Unix seconds.
    pub reset_at: u64,
}

/// What a mailed link does. Each works once, for an hour.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkPurpose {
    /// Resets the account, at `POST /v1/reset`.
    Reset,
    /// Stops the plan's renewal, at `POST /v1/reset/renewal`.
    StopRenewal,
}

/// `POST /v1/reset/look`: what a link would do, for its page to show
/// before it is used. Looking uses nothing up. A link that is unknown,
/// expired or used is 404 `LinkGone`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LinkResponse {
    pub purpose: LinkPurpose,
    pub account: AccountNumber,
    /// When the link stops working, in unix seconds.
    pub expires_at: u64,
    /// For a [`LinkPurpose::StopRenewal`] link: the plan's renewal now.
    pub renewal: Option<Renewal>,
}

/// Whether an account's plan renews, and until when it is paid for.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Renewal {
    /// As [`PlanStatus::renews`]. False also for an account that has never
    /// had a plan: the page then says that nothing renews.
    pub renews: bool,
    /// [`PlanStatus::paid_until`], if the account has had a plan.
    pub paid_until: Option<u64>,
}

// --- Waiting list --- //

/// `GET /v1/signup/policy`, signed out: whether a sign-up needs an invite,
/// for the sign-up screen to say so before anything is typed.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SignupPolicy {
    /// Where true, a sign-up without a valid invite is refused with
    /// `InviteRequired`, and the waiting list is open.
    pub invite_required: bool,
}

/// `POST /v1/waitlist/join`, signed out: mails `email` a link that confirms
/// its place on the waiting list, and one that takes it off. Only a
/// confirmed address is on the list; a join whose link lapses, after an
/// hour, is forgotten. The answer is the same whether the address is new,
/// joined, confirmed or an account's, so that it tells no one which: an
/// account's address is mailed a notice instead, and a confirmed one
/// nothing. 409 `SignupOpen` where a sign-up needs no invite.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WaitlistJoinRequest {
    pub email: String,
}

// --- Reports --- //

/// `POST /v1/report`: a reply the user reports, which lexe.bot mails to
/// Lexe's support and doesn't store. 400 past a field's limit.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReportRequest {
    /// The model that wrote the reply: at most [`Self::MAX_MODEL_LEN`]
    /// printable ASCII characters, as a log line names it.
    pub model: ModelId,
    /// The reply's text, as the log holds it: at most
    /// [`Self::MAX_REPLY_LEN`] bytes.
    pub reply: String,
    /// What the user wrote of it, which may be empty: at most
    /// [`Self::MAX_NOTE_CHARS`] characters.
    pub note: String,
}

impl ReportRequest {
    pub const MAX_MODEL_LEN: usize = 128;
    /// 32 KiB. A device sends the first 32 KiB of a longer reply.
    pub const MAX_REPLY_LEN: usize = 32 * 1024;
    pub const MAX_NOTE_CHARS: usize = 2_000;
}

// --- Feedback --- //

/// `PUT /v1/feedback?pictures=<n>&chat=true`: what a sealed feedback holds,
/// in the clear, for the notice that support is mailed. The body is the
/// sealed bytes. 413 past their most, 429 past the account's feedback for
/// the day, and 404 where the server keeps none.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FeedbackQuery {
    pub pictures: u32,
    /// Whether it includes a chat.
    pub chat: bool,
}

/// The stored feedback's id.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FeedbackResponse {
    pub id: u64,
}

/// `GET /v1/admin/feedback?since=<id>`: the feedback the server keeps.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct FeedbackListQuery {
    /// Only the feedback after this one's id.
    pub since: Option<u64>,
}

/// The feedback the server keeps, newest first.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FeedbackList {
    pub feedback: Vec<FeedbackRow>,
}

/// A stored feedback, as an admin sees it unopened.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FeedbackRow {
    pub id: u64,
    pub account: AccountNumber,
    /// Unix seconds.
    pub received_at: u64,
    /// The sealed bytes' length.
    pub sealed_len: u64,
    /// What its sender said it holds, as in [`FeedbackQuery`].
    pub pictures: u32,
    pub chat: bool,
}

// --- Credits --- //

/// `GET /v1/credits?before=<next>&limit=<n>`: a page of the account's
/// credit history, newest first.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CreditsQuery {
    /// The last page's [`CreditsResponse::next`], which is opaque. The first
    /// page if `None`.
    pub before: Option<String>,
    /// At most [`Self::MAX_LIMIT`]; [`Self::DEFAULT_LIMIT`] if `None`.
    pub limit: Option<u32>,
}

impl CreditsQuery {
    pub const DEFAULT_LIMIT: u32 = 50;
    pub const MAX_LIMIT: u32 = 200;
}

/// `GET /v1/credits`: the account's credit, its plan and its history.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CreditsResponse {
    /// USD micro-dollars: the credit that top-ups add, and that charges
    /// draw on once the week's allowance is spent. Below zero only by Lexe's
    /// hand.
    pub balance_micro: i64,
    /// USD micro-dollars: what the account may spend now on its cloud
    /// computer. With its plan active, what is left of the week's
    /// allowance, and the balance; without, the balance on the free tier
    /// ([`Self::free`]), else nothing. Below zero by what was used as it ran
    /// out, which the next week's allowance or a top-up covers.
    pub spendable_micro: i64,
    /// Its monthly plan, if it has one.
    pub plan: Option<PlanStatus>,
    /// The free tier's day's credits, which its homes but the cloud
    /// computer may spend, while the tier is on and its plan isn't active.
    /// None from an older server.
    #[serde(default)]
    pub free: Option<FreeStatus>,
    pub offer: Offer,
    /// The wallet that a request naming none means, if it has one: the
    /// plan's pick if a wallet, else the top-ups' pick if a wallet, else
    /// its oldest. A client before several wallets knows only this one.
    pub wallet: Option<WalletStatus>,
    /// Its card, its wallets, and which pays for what. None of them from an
    /// older server.
    #[serde(default)]
    pub methods: PayMethods,
    /// Newest first.
    pub entries: Vec<CreditEntry>,
    /// The next page's `before`, or `None` if this page is the last.
    pub next: Option<String>,
}

/// An account's monthly plan. Its months form a chain from its first
/// payment, each ending on that day of the month, or a short month's last.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlanStatus {
    pub name: String,
    /// When the months paid for end, in unix seconds.
    pub paid_until: u64,
    /// Whether its renewal is on, which is the user's to switch: a payment
    /// for the next month is due then, by the method picked for the plan
    /// ([`PayMethods::plan`]), and if it fails the plan is due
    /// ([`Self::due`]) rather than ended. On from a checkout that pays for
    /// the plan; off once the user stops it, removes the method picked for
    /// the plan, or cancels its subscription at Stripe. A failed payment
    /// leaves it on. False once the chain is broken.
    pub renews: bool,
    /// What pays for the next month while it renews, the plan's pick:
    /// `card`, by the subscription lexe.bot makes as the last month paid
    /// for starts, or `wallet`, which lexe.bot charges at `paid_until`; or
    /// `apple`, which charges itself ([`Self::apple`]).
    pub renews_by: Option<PayMethod>,
    pub state: PlanState,
    /// How the last month was paid for.
    pub method: PayMethod,
    /// Whether the card is the plan's pick, and saved: the user manages it
    /// at Stripe.
    pub card_saved: bool,
    /// While active, this week's allowance.
    pub allowance: Option<Allowance>,
    /// While lapsed, what coming back costs.
    pub comeback: Option<Comeback>,
    /// When the chain breaks, or broke, in unix seconds: 45 days after
    /// `paid_until`. Then the account's desktop is deleted. `None` from an
    /// older server.
    #[serde(default)]
    pub breaks_at: Option<u64>,
    /// From `paid_until` on, while it renews: what is owed, and how the
    /// last try to pay it went. `None` from an older server.
    #[serde(default)]
    pub due: Option<PlanDue>,
    /// Where Apple's subscription for the plan stands, while it has one that
    /// Apple hasn't ended. While it renews or retries, `renews` is on,
    /// `renews_by` is `apple`, and `due` and `comeback` are `None`, as
    /// lexe.bot charges nothing. While it ends, Apple doesn't renew it, and
    /// `renews` says whether a card or a wallet will. `None` from an older
    /// server.
    #[serde(default)]
    pub apple: Option<AppleRenewal>,
}

/// Where Apple's subscription for a plan stands, as Apple last said. Apple
/// charges for it, and its user turns its renewal on and off at Apple.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppleRenewal {
    /// Apple charges for the next month at `paid_until`.
    Renews,
    /// Its renewal is off at Apple, which charges nothing more unless its
    /// user turns it back on there. Then Apple renews the plan, and a card's
    /// or a wallet's renewal goes off.
    Ends,
    /// Apple's charge at `paid_until` failed, and Apple tries again for up to
    /// 60 days. The plan lapses after its grace meanwhile, and a charge that
    /// succeeds once it lapsed buys a month from its own day.
    Retrying,
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What a plan whose renewal is on owes once its months end, until it is
/// paid or its chain breaks.
///
/// `POST /v1/plan/retry` tries at once to pay it, by the method picked for
/// the plan, and answers with the payment: by a wallet, its charge, as a
/// checkout's; by card, with a subscription whose invoices are open,
/// Stripe's charge of the card, paid or failed; else a card's Checkout
/// page. 400 unless the plan is due.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlanDue {
    /// How many months a payment buys: always 1, after `paid_until` while
    /// in the grace, else from the payment.
    pub periods: u32,
    /// What it costs, in USD cents.
    pub cents: i64,
    /// When its month ends if paid now, in unix seconds.
    pub paid_until: u64,
    /// Until when the account may spend while the plan is due, in unix
    /// seconds: a day after [`PlanStatus::paid_until`]. After it, the plan
    /// is lapsed (paused) until paid.
    pub grace_until: u64,
    /// The last try to pay, if it failed. `None` before the first try, or
    /// while it is under way.
    pub failure: Option<PlanFailure>,
}

/// A failed try to pay for a plan that is due.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlanFailure {
    /// When it failed, in unix seconds.
    pub at: u64,
    /// What was charged: `card` or `wallet`.
    pub method: PayMethod,
    /// The wallet's name, for `wallet`, as it was then.
    pub wallet: Option<String>,
    /// What it tried to charge, in USD cents.
    pub cents: i64,
    /// Why, as the wallet, Stripe or our node said, if any of them did.
    pub why: Option<String>,
    /// When it is tried again by itself, in unix seconds; `None` if it
    /// isn't. `POST /v1/plan/retry` tries at once.
    pub next_attempt_at: Option<u64>,
}

/// An active plan's weekly allowance, which charges draw on before the
/// balance, in 7-day weeks from its chain's start.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Allowance {
    /// USD micro-dollars: the whole week's.
    pub micro: i64,
    /// What was drawn on it this week, counting what was owed as the week
    /// began. Past `micro` by what is owed.
    pub used_micro: i64,
    /// When the next week starts, in unix seconds.
    pub resets_at: u64,
}

/// What brings a lapsed plan back: a payment for a month from its day,
/// with any months free after it. The desktop, its files and what is owed
/// carry over.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Comeback {
    /// How many months are paid for: always 1.
    pub periods: u32,
    /// What it costs, in USD cents.
    pub cents: i64,
    /// When the months end if paid now, in unix seconds.
    pub paid_until: u64,
    /// When the chain breaks, in unix seconds, and the desktop is deleted.
    pub breaks_at: u64,
}

/// What lexe.bot offers: its plan, and top-ups of credit.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Offer {
    /// A month of the plan, in USD cents.
    pub plan_cents: i64,
    /// The plan's weekly allowance, in USD micro-dollars.
    pub allowance_micro: i64,
    /// The least a top-up may be, in USD cents.
    pub topup_min_cents: i64,
    /// What a client suggests a top-up be, in USD cents.
    pub topup_default_cents: i64,
    /// The most a top-up may be, in USD cents.
    pub topup_max_cents: i64,
    /// How the plan may be paid for: `card`, `wallet`.
    pub plan_methods: Vec<PayMethod>,
    /// How a top-up may be paid: `card`, `wallet`, `invoice`.
    pub topup_methods: Vec<PayMethod>,
    /// Whether a Lexe wallet connects here to be read alone, as on staging,
    /// so that it pays nothing. False from a server before this field.
    #[serde(default)]
    pub lexe_read_only: bool,
    /// The months free with the account's first payment for the plan, after
    /// those it pays for. 0 once it has paid, where none are offered, or
    /// from a server before this field.
    #[serde(default)]
    pub plan_free_months: u32,
    /// What a web search is charged, in USD micro-dollars, rounded up to a
    /// whole credit, if the server knows.
    // compat: Servers before prices send none.
    #[serde(default)]
    pub search_micro: Option<u64>,
    /// What the iPhone app sells through Apple, where this server takes
    /// Apple's payments.
    // compat: Servers before Apple send none.
    #[serde(default)]
    pub apple: Option<AppleOffer>,
}

/// What the iPhone app sells through Apple's In-App Purchase, as the ids of
/// its products at Apple, whose prices StoreKit gives.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct AppleOffer {
    /// The UUID that ties a purchase to the account: the app starts each
    /// purchase with it, as StoreKit's `appAccountToken`, which Apple signs
    /// into the purchase and its renewals. Only the account's own
    /// `GET /v1/credits` says it.
    pub account_token: String,
    /// The plan, as a subscription that renews monthly.
    pub plan_product: String,
    /// Packs of credit, smallest first.
    pub packs: Vec<ApplePack>,
}

/// A pack of credit that Apple sells.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct ApplePack {
    pub product: String,
    /// The credit it adds, in USD micro-dollars.
    pub credit_micro: i64,
}

/// Where an account's plan stands.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanState {
    /// Paid for, or a renewal is due and within its grace: the account may
    /// spend.
    Active,
    /// Its months ended: the account may spend nothing but, on the free
    /// tier, its balance and the day's credits, until a payment buys a
    /// month from its day.
    Lapsed,
    /// Lapsed 45 days: the account's desktop is deleted.
    Broken,
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// Why an account without an active plan gets none of the free tier's
/// day's credits, though the tier is on.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FreePause {
    /// It has shown nothing that a farm of accounts can't: no confirmed
    /// address, invite or plan, ever.
    Door,
    /// No device of its person has signed in for 30 days.
    SignIn,
    /// A reason this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// An account's day's credits on the free tier.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FreeStatus {
    /// USD micro-dollars: the day's credits, whole.
    pub daily_micro: i64,
    /// USD micro-dollars: what charges took of them today, UTC.
    pub used_micro: i64,
    /// When they are whole again, the next 00:00 UTC, in unix seconds.
    pub resets_at: u64,
    /// Why the account gets none of them, if it doesn't.
    pub paused: Option<FreePause>,
    /// Its trial; the default from an older server, which sent none.
    #[serde(default)]
    pub trial: TrialStatus,
}

/// An account's trial of the free tier: credit given once per account, per
/// mailbox and per card, ever.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct TrialStatus {
    /// Where its trial is, once it asked for one.
    pub state: Option<TrialState>,
    /// How it may ask for one now: the listed door alone while that is
    /// open, else the $1 doors that are. No way once it asked, or while it
    /// may have none, as an account that had a plan, or one whose address's
    /// mailbox had a trial.
    pub doors: Vec<TrialDoor>,
    /// USD micro-dollars: the credit a trial gives.
    pub micro: i64,
}

/// Where a trial is.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialState {
    /// Its payment is open.
    Pending,
    /// In line, as the day's trials are all given: given on a later day,
    /// oldest first.
    Waiting,
    /// Given: its credit is in the balance.
    Granted,
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// A way to ask for a trial.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrialDoor {
    /// For a confirmed address at a provider that asks a phone number or
    /// more of an account, without a payment.
    Listed,
    /// For $1, by card, which a card buys once, ever, for a confirmed
    /// address that reaches a mailbox of its own, as a relay's doesn't.
    Card,
    /// For $1, over Lightning, with or without an address.
    Lightning,
    /// A door this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// `POST /v1/trial`: ask for the account's trial by `door`. 409 `NoTrial`,
/// saying why, at a door closed to the account ([`TrialStatus::doors`]),
/// or at a $1 door once the UTC day's trials are all given. At a $1 door,
/// 409 `PaymentPending`, naming it, while the trial's payment is pending
/// at the other.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TrialRequest {
    pub door: TrialDoor,
}

/// The answer to [`TrialRequest`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TrialResponse {
    pub trial: TrialStatus,
    /// At a $1 door, the payment that buys the trial while it is pending,
    /// as a top-up's is: its page or its invoice. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payment: Option<Payment>,
}

/// How a plan or a payment is paid.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PayMethod {
    /// Through Apple's In-App Purchase, in the iPhone app: the plan, as a
    /// subscription Apple renews, and packs of credit.
    Apple,
    /// By card, through Stripe.
    Card,
    /// Given by Lexe's hand.
    Comp,
    /// In dev, which fakes money: a plan that never ends.
    Dev,
    /// A Lightning invoice the user pays from any wallet: top-ups only.
    Invoice,
    /// From one of the account's connected wallets, over Lightning.
    Wallet,
    /// A method this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// What a payment is for.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentPurpose {
    /// Months of the plan.
    Plan,
    /// Credit.
    TopUp,
    /// A trial of the free tier, bought for $1.
    Trial,
    /// A purpose this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// A payment's state: pending, then paid, failed or expired. An expired
/// payment is still paid if its provider later says so.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentState {
    Pending,
    Paid,
    Failed,
    Expired,
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// `POST /v1/plan/checkout`: pays for the plan: each month from the end of
/// those paid for through the current one, or a month from now without a
/// plan or once its chain is broken. Once paid, `method` is the plan's pick
/// and its renewal is on. Until the months paid for end, it pays nothing
/// now: a card is saved for its subscription, or the wallet is charged at
/// `paid_until`. A checkout by wallet ends a card's subscription first.
///
/// An account has one pending payment for the plan at most. A card's page
/// that pays the same, to the same end, is answered again; one that
/// doesn't is given up for the new one, as it is when a wallet is asked. A
/// wallet's charge is answered again if the same wallet is asked.
///
/// 404 for a `wallet` that isn't the account's. 409 `CardSubscription`
/// while a card subscription renews the plan and a card is asked, until its
/// months ended and Stripe failed to charge it; from then, the checkout
/// ends the subscription first. 409 `PaymentPending`, naming the payment,
/// while a wallet's payment for the plan is pending and a card or another
/// wallet is asked, or a top-up's charge of the wallet asked. A charge of a
/// wallet answers within about 20 seconds, with the payment paid or failed
/// if the wallet answered by then, else pending: read it at
/// `GET /v1/payments/{id}`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlanCheckoutRequest {
    /// `card` or `wallet`.
    pub method: PayMethod,
    /// For `wallet`: which, by [`WalletStatus::id`]; if `None`, the wallet
    /// that a request naming none means ([`CreditsResponse::wallet`]). The
    /// other methods ignore it.
    #[serde(default)]
    pub wallet: Option<i64>,
}

/// `PUT /v1/plan/method`: picks what pays for the plan from its next month
/// on, charging nothing now. Answers with the account's [`PayMethods`].
/// 400 unless the plan is active and its months haven't ended (a checkout
/// pays what is due), or, saying why, for a method that can't pay, as a
/// card the account hasn't saved (`POST /v1/card` saves one for the plan).
/// 404 for a `wallet` that isn't the account's. 409 `PaymentPending`,
/// naming the payment, while a wallet's payment for the plan is pending.
/// Moving off the card ends its subscription. The renewal stays as it was,
/// but goes on where nothing paid for the plan before: nothing was picked,
/// or its last month was free ([`PlanStatus::method`] `comp`), even if the
/// method is picked already.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlanMethodRequest {
    /// `card` or `wallet`.
    pub method: PayMethod,
    /// For `wallet`: which, by [`WalletStatus::id`]; if `None`, the wallet
    /// that a request naming none means ([`CreditsResponse::wallet`]).
    #[serde(default)]
    pub wallet: Option<i64>,
}

/// `POST /v1/card`: a Checkout page that saves a card, charging nothing,
/// answered with its payment of 0 months. 400 if the account has a card,
/// which its user manages at Stripe (`POST /v1/plan/portal`). A pending
/// card page for the plan is given up for it; 409 `PaymentPending`,
/// naming the payment, while a wallet's is pending. The card, once saved,
/// pays for nothing until picked, unless the account had no method, so
/// that it pays for both the plan and top-ups.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct SaveCardRequest {
    /// Whether the card, once saved, is the plan's pick, as
    /// `PUT /v1/plan/method` would make it then, turning the renewal on
    /// where nothing paid for the plan before, even if the plan's months
    /// have ended by then: it charges nothing by itself. 400 at the start
    /// unless the plan is active and its months haven't ended.
    #[serde(default)]
    pub for_plan: bool,
}

/// `POST /v1/plan/portal`: where the account's user manages its card and
/// subscription, at Stripe. 400 before its first checkout.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PortalResponse {
    pub url: String,
}

/// `PUT /v1/plan/renewal`: turns the plan's renewal ([`PlanStatus::renews`])
/// off or on, leaving the methods and their picks as they are. Off: a
/// card's subscription is set to end with its period, or once the months
/// paid for ended, ends now, collecting nothing more; a wallet's charge for
/// the plan still in flight no longer turns it on. On: a card's
/// subscription is set not to end. Turning it on is 409 `NothingToResume`
/// unless the plan is active and the method picked for it can pay, so
/// that a checkout is the way then.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RenewalRequest {
    pub renews: bool,
}

/// `POST /v1/topups`: buys credit, which never expires, and is spent once
/// the week's allowance is. 400 unless the plan is active, and `cents` is
/// within [`Offer`]'s bounds. Once paid, its method is the top-ups' pick
/// ([`PayMethods::topup`]). An `invoice` of the same amount with 2
/// minutes left is returned again; 409 `InvoicesUnpaid` with 3 unpaid. 409
/// `PaymentPending`, naming the payment, while the wallet's last charge is
/// in flight. A charge of the `wallet` answers within about 20 seconds,
/// with the payment paid or failed if the wallet answered by then, else
/// pending: read it at `GET /v1/payments/{id}`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TopUpRequest {
    /// USD cents.
    pub cents: i64,
    /// `card`, `wallet` or `invoice`.
    pub method: PayMethod,
    /// For `wallet`: 8 to 64 characters of `[A-Za-z0-9_-]`, else 400. A
    /// top-up sent again with the same key and `cents` answers with the
    /// payment made for it, whatever its state, and charges nothing; with
    /// other `cents`, 400. The other methods ignore it.
    #[serde(default)]
    pub idempotency_key: Option<String>,
    /// For `wallet`: which, by [`WalletStatus::id`]; if `None`, the wallet
    /// that a request naming none means ([`CreditsResponse::wallet`]). 404
    /// for one that isn't the account's. The other methods ignore it.
    #[serde(default)]
    pub wallet: Option<i64>,
}

/// A payment, and while it is pending, where to pay it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Payment {
    pub id: i64,
    pub purpose: PaymentPurpose,
    pub method: PayMethod,
    pub state: PaymentState,
    /// The months of the plan it buys: 0 for a card saved for renewals, or
    /// a top-up.
    pub periods: u32,
    /// What it costs, in USD cents.
    pub cents: i64,
    /// A Lightning payment's cost in sats, at the BTC/USD rate when its
    /// invoice was made.
    pub sats: Option<u64>,
    /// While pending, for a card: the page that pays it.
    pub checkout_url: Option<String>,
    /// While pending, over Lightning: the BOLT 11 invoice that pays it.
    pub invoice: Option<String>,
    /// While pending: when that page closes or that invoice expires, in
    /// unix seconds.
    pub expires_at: Option<u64>,
    /// Once paid: the months it bought.
    pub period: Option<Period>,
    /// Once failed: why, as the wallet or our node said.
    pub failure: Option<String>,
    /// For `wallet`: the name of the wallet it charges, while that is
    /// connected.
    #[serde(default)]
    pub wallet: Option<String>,
}

/// Months of a plan, from one end of its chain to a later one, in unix
/// seconds.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Period {
    pub from: u64,
    pub to: u64,
}

/// A line of an account's credit history, as its user would recognize it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CreditEntry {
    pub kind: CreditKind,
    /// In unix seconds: when a payment or adjustment was made, or, for a
    /// `compute` or `models` entry, which sums a UTC day's usage, the time of
    /// its latest charge, in that day. Entries are ordered by it.
    pub at: u64,
    /// USD micro-dollars: positive for credit, negative for what charges
    /// took from the balance.
    pub micro: i64,
    /// USD micro-dollars: a charge's whole, of which the week's allowance
    /// paid what `micro` doesn't; a credit's whole, of which `micro` is
    /// what was left once it paid what was owed; `micro` for any other
    /// entry.
    pub total_micro: i64,
    /// An adjustment's reason.
    pub note: Option<String>,
    /// What a payment paid, in USD cents; `None` for Apple's, which Apple
    /// charged in its store's currency.
    pub paid_cents: Option<i64>,
    /// The months a payment for the plan bought.
    pub period: Option<Period>,
}

/// What a [`CreditEntry`] is.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreditKind {
    /// A payment for the plan.
    Payment,
    /// Credit bought.
    TopUp,
    /// Credit or a debit by Lexe's hand.
    Adjustment,
    /// A day's use of the cloud home's computer: its time awake, its disk
    /// and the data it sent.
    Compute,
    /// A day's use of models.
    Models,
    /// A day's web searches.
    WebSearch,
    /// Credit given by a trial of the free tier.
    Trial,
    /// A kind this version doesn't know.
    #[serde(other)]
    Unknown,
}

// --- Payment methods --- //

/// What an account pays with: a card, saved at Stripe, and up to 10
/// wallets; and which of them pays for the plan, and which for top-ups.
/// The first method added is picked for both; one added later pays for
/// nothing until it is picked. Nothing is charged to a method that isn't
/// picked for what it pays.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PayMethods {
    pub card: Option<CardStatus>,
    /// Oldest first.
    pub wallets: Vec<WalletStatus>,
    /// What pays for the plan: the card or a wallet.
    pub plan: Option<MethodPick>,
    /// What pays for top-ups: the card, a wallet or an invoice.
    pub topup: Option<MethodPick>,
}

/// The account's saved card, as Stripe last had it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CardStatus {
    /// Stripe's brand, as `visa` or `mastercard`, or `link` for a Link
    /// payment method; `None` until read from Stripe.
    pub brand: Option<String>,
    /// The card number's last 4 digits; `None` for Link, and until read.
    pub last4: Option<String>,
}

/// A method picked to pay for something.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct MethodPick {
    /// `card`, `wallet`, or for top-ups, `invoice`.
    pub method: PayMethod,
    /// For `wallet`: which, by [`WalletStatus::id`].
    pub wallet: Option<i64>,
}

// --- Apple --- //

/// `POST /v1/apple/transactions`: the purchases StoreKit gave the iPhone
/// app, which the server checks and applies, each once, however else it
/// reaches the server. The app finishes a transaction at Apple once it has
/// an outcome, whichever, and sends it again after a failed call.
///
/// 401 without a session, 400 for a body that isn't this, and 413
/// `TooLong` for more than [`Self::MAX`] transactions.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AppleTransactionsRequest {
    /// Each a transaction as Apple signed it, a JWS, as StoreKit gives it.
    pub transactions: Vec<String>,
}

impl AppleTransactionsRequest {
    /// The most transactions a request may carry.
    pub const MAX: usize = 25;
}

/// What became of each transaction of an [`AppleTransactionsRequest`], in
/// its order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AppleTransactionsResponse {
    pub outcomes: Vec<AppleOutcome>,
}

/// What became of a transaction the iPhone app sent.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppleOutcome {
    /// Applied to this account now.
    Credited,
    /// Applied already: the app sent it before, Apple did, or the server
    /// read it from Apple.
    Already,
    /// It belongs to another lexe.bot account, and was applied to that one.
    OtherAccount,
    /// Bought in Apple's sandbox, as a TestFlight build buys, which this
    /// server takes only for the accounts it names: nothing was charged,
    /// and nothing was added.
    Sandbox,
    /// It failed a check: it isn't Apple's, or it is for another app or a
    /// product lexe.bot doesn't sell, or Apple refunded it. Nothing was
    /// added.
    Refused,
    /// It was bought with an offer this server can't read, so nothing was
    /// added: the app leaves it unfinished, to send it again.
    Unread,
    /// An outcome this version doesn't know.
    #[serde(other)]
    Unknown,
}

// --- Wallet --- //

/// A connected wallet, which pays over Lightning for what it is picked for
/// ([`PayMethods`]).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WalletStatus {
    /// Its id, never reused, by which requests name it. 0 from an older
    /// server.
    #[serde(default)]
    pub id: i64,
    pub kind: WalletKind,
    pub name: String,
    /// In unix seconds.
    pub connected_at: u64,
    /// When its connection expires, in unix seconds, if it does.
    pub expires_at: Option<u64>,
    pub standing: WalletStanding,
}

/// Whether a wallet can pay, tagged by its `state`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum WalletStanding {
    /// It pays when asked.
    Ready,
    /// It failed the plan's renewal, as `problem` says, which is tried again
    /// at `next_attempt_at`, in unix seconds.
    Retrying {
        problem: String,
        next_attempt_at: u64,
    },
    /// Its connection was revoked, or can't be opened, as `problem` says:
    /// it pays nothing until it is connected again.
    Revoked { problem: String },
    /// Its connection expired, at `expires_at`: it pays nothing until it is
    /// connected again.
    Expired,
    /// It is connected to be read alone, and pays nothing: staging asks no
    /// more of a Lexe wallet.
    ReadOnly,
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// How a wallet is connected.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WalletKind {
    /// LexeConnect, to a Lexe wallet.
    Lexe,
    /// Nostr Wallet Connect.
    Nwc,
    /// A kind this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// `POST /v1/wallets/lexe/start` and `POST /v1/wallets/nwc/start`: a flow
/// that connects a wallet once its user approves there, within 10 minutes.
/// A wallet whose credential the account has already is that wallet,
/// connected again; any other is a new wallet. An account's wallets have
/// different names: a second "Alby Hub" is "Alby Hub 2". 400 for an
/// eleventh wallet, at the start and once approved.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConnectStarted {
    pub flow_id: String,
    /// What the user opens in their wallet, or shows it as a QR code: a
    /// LexeConnect link, a `nostr+walletauth` URI, or an NWC wallet's
    /// confirmation page.
    pub link: String,
}

/// `POST /v1/wallets/lexe/start`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LexeStartRequest {
    /// As [`NwcStartRequest::replaces`].
    #[serde(default)]
    pub replaces: Option<i64>,
}

/// `POST /v1/wallets/nwc/start`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NwcStartRequest {
    pub wallet: NwcWallet,
    /// The wallet, by [`WalletStatus::id`], to connect again: the new
    /// connection takes its place, its id and its picks. 404 if it isn't
    /// the account's. If it is gone by the time the user approves, the
    /// connection is a new wallet.
    #[serde(default)]
    pub replaces: Option<i64>,
}

/// The NWC wallet the user picked. Alby Hub and Coinos approve on their
/// confirmation page; the rest by a `nostr+walletauth` URI.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NwcWallet {
    /// Alby Hub.
    Alby,
    AlbyGo,
    Coinos,
    /// Any other wallet.
    Other,
    Primal,
    Zeus,
}

/// `POST /v1/wallet/nwc/flows/{flow_id}/complete`: the approval an NWC
/// wallet's confirmation page reported. Answers with the flow's
/// [`ConnectFlow`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NwcCompleteRequest {
    pub relay_url: String,
    /// NWC-08's `state`, if the wallet echoed it.
    pub state: Option<String>,
    pub wallet_pubkey: String,
}

/// `POST /v1/wallets/nwc`: connects the wallet whose connection string the
/// user pasted, as [`ConnectStarted`] says. Answers with its
/// [`WalletStatus`].
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct NwcPasteRequest {
    /// `nostr+walletconnect://...`. Secret.
    pub uri: String,
    /// Where the string came from, which names the wallet.
    pub wallet: Option<NwcWallet>,
    /// As [`NwcStartRequest::replaces`].
    #[serde(default)]
    pub replaces: Option<i64>,
}

/// `GET /v1/wallet/flows/{flow_id}`: where a flow that connects a wallet
/// stands.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConnectFlow {
    pub state: ConnectState,
    /// Why the wallet was refused, once rejected.
    pub detail: Option<String>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectState {
    Pending,
    /// The wallet is connected.
    Granted,
    Rejected,
    /// The user didn't approve in time.
    Expired,
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// `POST /v1/wallets/fake`: in dev, which fakes money, connects a made-up
/// wallet, as [`ConnectStarted`] says. Answers with its [`WalletStatus`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FakeWalletRequest {
    /// Its name, whose start says how it pays: `empty...` refuses, as an
    /// empty wallet does, `revoked...` as a revoked connection does, and any
    /// other pays. The same name is the same wallet, connected again.
    pub name: String,
    /// As [`NwcStartRequest::replaces`].
    #[serde(default)]
    pub replaces: Option<i64>,
}

// --- Log --- //

/// A sealed record ([`seal`](crate::seal)), base64 in JSON.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SealedRecord(#[serde(with = "base64_or_bytes")] pub Vec<u8>);

/// `POST /v1/log/append`: appends `records` in order, all or none, if the
/// log is of `epoch`, else refuses them with 409 `WrongEpoch`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AppendRequest {
    /// The log's epoch that the records were written in.
    pub epoch: u32,
    /// At most [`Self::MAX_RECORDS`], each at most
    /// [`MAX_RECORD_LEN`](crate::seal::MAX_RECORD_LEN) bytes and all at most
    /// [`MAX_APPEND_LEN`](crate::seal::MAX_APPEND_LEN).
    pub records: Vec<SealedRecord>,
}

/// `POST /v1/log/append-if` appends as [`AppendRequest`] does, but only
/// at the given log end. A different end in the same epoch returns
/// 409 `LogMoved`. Never fall back to an ordinary append or advance
/// `after` on retry. If the answer was lost, read back the records.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AppendIfRequest {
    pub epoch: u32,
    /// The last sequence number the writer checked, 0 for an empty log.
    pub after: u64,
    /// The same limits apply as for [`AppendRequest::records`].
    pub records: Vec<SealedRecord>,
}

/// Where the appended records went: `first_seq` onwards, with no gaps.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AppendResponse {
    pub first_seq: u64,
}

/// `GET /v1/log/read?after=<seq>&limit=<n>`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReadQuery {
    /// Read the records after this one: 0 for the whole log.
    pub after: u64,
    pub limit: u32,
}

/// The records after `after`, in order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReadResponse {
    /// The log's epoch, which a reader checks before it takes any record.
    pub epoch: u32,
    pub records: Vec<LogEntry>,
    /// The log's last sequence number, so that a reader knows whether to
    /// read on.
    pub latest: u64,
    /// Whether the deployment erases deleted chats, so that a device may
    /// purge the log ([`PurgeRequest`]). Absent otherwise.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub erases: bool,
    /// Whether the deployment also erases a memory's entries, as every
    /// program it takes reads a husk of a `memory_entry` record. Absent
    /// otherwise, and never true without `erases`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub erases_entries: bool,
}

/// A record as the server keeps it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    /// From 1, with no gaps.
    pub seq: u64,
    /// When the server appended it, in unix seconds.
    pub at: u64,
    pub data: SealedRecord,
}

/// The first message on `GET /v1/log/live`. The server then sends the log's
/// epoch, `{"epoch":N}`, then every record after `after`, and each new one as
/// it is appended, one [`LogEntry`] per message.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct LiveStart {
    pub token: String,
    pub after: u64,
    /// What reads it, as a [`TokenMessage`] says.
    // compat: Absent from builds before numbered releases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<Software>,
}

/// A message on `GET /v1/log/live` after [`LiveStart`]: a JSON object. One
/// with `seq` is a [`LogEntry`]; any other is a control message, which a
/// reader skips if it doesn't know it, so that the server can add kinds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LiveMessage {
    Entry(LogEntry),
    /// Which the server sends before any entry.
    Epoch(LiveEpoch),
    /// `{"keepalive":true}`, which the server sends with each ping, for a
    /// page, which can't see pings.
    Keepalive,
    /// A control message this version doesn't know.
    Unknown,
}

impl LiveMessage {
    /// Reads a message, failing on one that isn't a JSON object, or is an
    /// entry that doesn't parse.
    pub fn read(json: &[u8]) -> Result<Self, serde_json::Error> {
        let not_entry = match serde_json::from_slice::<LogEntry>(json) {
            Ok(entry) => return Ok(Self::Entry(entry)),
            Err(e) => e,
        };
        let object = serde_json::from_slice::<Map<String, Value>>(json)?;
        if object.contains_key("seq") {
            return Err(not_entry);
        }
        if object.contains_key("epoch") {
            return serde_json::from_value(Value::Object(object))
                .map(Self::Epoch);
        }
        Ok(match object.get("keepalive") {
            Some(Value::Bool(true)) => Self::Keepalive,
            _ => Self::Unknown,
        })
    }
}

/// `{"epoch":N}`: the log's epoch, and whether the deployment erases, as
/// the live log says them first.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LiveEpoch {
    pub epoch: u32,
    /// As [`ReadResponse::erases`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub erases: bool,
    /// As [`ReadResponse::erases_entries`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub erases_entries: bool,
}

/// `POST /v1/log/purge`, from a device alone: erases records in place. In
/// one transaction the server replaces each husk's entry, keeping its time,
/// appends `purge` as an append does, and deletes `blobs`. It refuses all
/// of it with 409 `WrongEpoch` as an append does, with 409 `LogMoved`
/// unless `after` is the log's last sequence number, with 400 if a husk's
/// `seq` is 0, after `after`, repeated or already replaced, and with 404
/// `NotEnabled` unless the deployment erases ([`ReadResponse::erases`]).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PurgeRequest {
    /// The log's epoch that the records were written in.
    pub epoch: u32,
    /// The log's last sequence number, as the device read it.
    pub after: u64,
    /// The sealed `purge` record, which names the husks' sequence numbers
    /// and `blobs`, at most [`MAX_RECORD_LEN`](crate::seal::MAX_RECORD_LEN)
    /// bytes.
    pub purge: SealedRecord,
    /// At most [`Self::MAX_HUSKS`], each at most [`Self::MAX_HUSK_LEN`]
    /// bytes.
    pub husks: Vec<SealedHusk>,
    /// The blobs to delete, at most [`Self::MAX_BLOBS`].
    pub blobs: Vec<BlobHash>,
}

/// A sealed husk, the record that stands where an erased one stood, and
/// that record's sequence number.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SealedHusk {
    pub seq: u64,
    pub data: SealedRecord,
}

/// Where the `purge` record went.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PurgeResponse {
    pub seq: u64,
}

impl AppendRequest {
    pub const MAX_RECORDS: usize = 64;
}

impl PurgeRequest {
    pub const MAX_HUSKS: usize = 1_000;
    pub const MAX_HUSK_LEN: usize = 8 * 1024;
    pub const MAX_BLOBS: usize = 256;
}

// --- Attaching a machine --- //

/// `POST /v1/attach/{n}`: writes message `n` of flow `flow`, once.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AttachWrite {
    pub flow: AttachFlow,
    /// At most [`AttachMessage::MAX_LEN`] bytes.
    pub message: AttachMessage,
}

/// `GET /v1/attach/{n}?flow=<hex>`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AttachQuery {
    pub flow: AttachFlow,
}

/// Message `n` of a flow, which a read waits for up to
/// [`Self::WAIT_SECS`]: none if it hasn't come by then.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AttachRead {
    pub message: Option<AttachMessage>,
}

impl AttachRead {
    pub const WAIT_SECS: u64 = 20;
}

// --- Homes --- //

/// `PUT /v1/homes/{home}`: tells the server of a home that a device added
/// to the log, so that it can route to it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PutHomeRequest {
    pub kind: HomeKind,
    pub name: String,
    /// Whether the request only adds a machine home, failing with 409
    /// `Conflict` and changing nothing if the account has a home of this
    /// id. If not, it may also rename a home of this id and kind.
    // compat: Absent from clients before it, whose requests may rename.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub new: bool,
    /// A machine home's key, as its `home` record names it, for the
    /// server to keep. Without `new`, the request keeps the key alone,
    /// neither adding nor renaming a home, and answers 404 `NotFound` if
    /// the account has no machine home of this id.
    // compat: Absent from clients before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pk: Option<ed25519::PublicKey>,
}

/// `PUT /v1/homes/{home}/desktop`: makes the cloud home a desktop, if it
/// has none, as signup does.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PutDesktopRequest {
    /// lexe.cloud's `sponsor_grant`, as a [`CloudSignup`]'s.
    pub grant: CloudSignedRequest,
}

/// `GET /v1/homes`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HomesResponse {
    pub homes: Vec<HomeStatus>,
}

/// A home, as the server sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HomeStatus {
    pub home: HomeId,
    pub kind: HomeKind,
    pub name: String,
    /// Whether its `lexebot` holds the relay's home end.
    pub connected: bool,
    /// The cloud home's desktop, as lexe.cloud reports it; `None` for a
    /// machine home, or a cloud home that has none.
    pub desktop: Option<DesktopState>,
    /// The cloud home awake without its computer, as lexe.cloud reports
    /// it, while its last wake was so; its desktop reads asleep meanwhile.
    // compat: Absent from backends before homes woke without computers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub without_computer: Option<DesktopState>,
    /// What a wake of the cloud home would start now, for a client that
    /// can start it without its computer; `None` for a machine home, or
    /// while no home wakes without its computer.
    // compat: Absent from backends before homes woke without computers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_wake: Option<NextWake>,
    /// The cloud home's alarm, if it has one, and what came of it.
    #[serde(default)]
    pub alarm: Option<AlarmStatus>,
    /// The cloud home's last desktop deleted, if one was: when its plan
    /// broke, by an operator, or found gone at lexe.cloud.
    #[serde(default)]
    pub deleted: Option<DeletedDesktop>,
    /// Whether the server keeps the machine home's key
    /// ([`PutHomeRequest::pk`]).
    #[serde(default)]
    pub has_key: bool,
}

/// What a wake of a cloud home would start now, by what its account may
/// spend: the server's pick.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NextWake {
    /// Its computer: the desktop, and the home on it.
    Computer,
    /// The home without its computer, on the day's credits.
    WithoutComputer,
    /// Nothing: the wake answers 409 `NoCredit`.
    NoCredit,
    /// A pick this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// `POST /v1/homes/{home}/wake?without_computer=true`.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct WakeQuery {
    /// Whether the client can start the cloud home without its computer,
    /// through lexe.cloud's service-only routes, which a wake then may
    /// ([`NextWake::WithoutComputer`]).
    #[serde(default)]
    pub without_computer: bool,
}

/// `POST /v1/homes/{home}/wake`'s answer: the home's status, and where
/// lexe.cloud placed the cloud home's desktop, or the home without it, if
/// it says.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WakeResponse {
    #[serde(flatten)]
    pub status: HomeStatus,
    // compat: Absent from backends before the wake answered it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed: Option<PlacedDesktop>,
    /// Where lexe.cloud placed the home awake without its computer, which
    /// the client provisions through lexe.cloud's service-only routes.
    /// Only a wake with [`WakeQuery::without_computer`] answers it.
    // compat: Absent from backends before homes woke without computers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed_without_computer: Option<ServiceOnlyPlacement>,
}

/// A cloud home's desktop and its placement, as lexe.cloud's `Desktop`
/// says them: what a client provisions its host by.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlacedDesktop {
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    pub placement: Placement,
}

/// Where a cloud home's desktop is in its life: lexe.cloud's
/// `DesktopState`, by the same names, with room for a state a later
/// lexe.cloud adds, which lexe.cloud's own lacks.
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
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

impl From<CloudDesktopState> for DesktopState {
    fn from(state: CloudDesktopState) -> Self {
        match state {
            CloudDesktopState::ComingSoon => Self::ComingSoon,
            CloudDesktopState::Asleep => Self::Asleep,
            CloudDesktopState::Waking => Self::Waking,
            CloudDesktopState::Awake => Self::Awake,
            CloudDesktopState::Sleeping => Self::Sleeping,
        }
    }
}

/// A cloud home's desktop, deleted with its files; the home and its chats
/// stay.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DeletedDesktop {
    /// When, in unix seconds: files from before then are gone.
    pub at: u64,
    /// Whether another desktop was made since. Until one is, the home has
    /// none, a wake answers 409 `NoComputer`, and
    /// `PUT /v1/homes/{home}/desktop` makes one.
    pub replaced: bool,
}

/// A cloud home's alarm: when it wakes the home with nobody present.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AlarmStatus {
    /// In unix seconds.
    pub at: u64,
    /// What came of its wake; `None` until it is due.
    pub outcome: Option<AlarmOutcome>,
}

/// What came of an alarm's wake, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AlarmOutcome {
    /// lexe.cloud woke the home.
    Woken,
    /// The wake failed for now, as while a host boots, and is tried again
    /// at `at`, in unix seconds.
    Retrying { at: u64 },
    /// lexe.cloud's key service holds no copy of the cloud home's key: the
    /// home's routines wait for a device to leave one.
    NoDeposit,
    /// The cloud home was never opened: its routines wait for a device to
    /// open it.
    NotOpened,
    /// lexe.cloud released the cloud home's key as often as an hour allows;
    /// the wake is tried again at `at`, in unix seconds.
    ReleaseLimit { at: u64 },
    /// The account has no credit, or no active plan on the free tier, whose
    /// routines never wake the cloud home.
    NoCredit,
    /// The wake failed, saying why.
    Failed { message: String },
    /// A kind this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// `POST /v1/home/start`: a starting `lexebot` asks for what it needs.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HomeStartRequest {
    pub home: HomeId,
}

/// `PUT /v1/home/busy`: a cloud home's `lexebot` says it is in use.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BusyRequest {
    pub home: HomeId,
    /// Whether a turn runs or a connect flow is open, beside a person's
    /// recent act, which alone keeps a home in use too.
    // compat: Absent from `lexebot`s before homes woke without computers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub working: Option<bool>,
}

/// What a starting `lexebot` needs from the server.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HomeStartResponse {
    pub provider: Provider,
    /// When its routines next want it, in unix seconds.
    pub alarm: Option<u64>,
    /// What its connections sign in with.
    // compat: Backends from before connections don't send it.
    #[serde(default)]
    pub connect: ConnectClients,
    /// Whether the home keeps each routine that repeats in a bot, an
    /// operator's switch.
    // compat: Backends from before bots don't send it, and are off.
    #[serde(default)]
    pub bots: bool,
}

/// What a home is started with besides its keys, which the client
/// writes and the server never sees: on a cloud home, the config that the
/// client provisions with the agent secret, and on a machine home, the file
/// that `lexebot login` writes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HomeConfig {
    /// The [`Self::VERSION`] of the client that wrote a cloud home's
    /// config; 0 in a machine home's, which is never deposited.
    // compat: Configs from before versions lack it, and are 0, which
    // serializes, and so digests, as before it existed.
    #[serde(default, skip_serializing_if = "HomeConfig::unversioned")]
    pub config_version: u32,
    pub backend_url: String,
    /// A machine home's provider, an OpenAI-style chat completions
    /// endpoint, as `lexebot login` wrote it. Every turn's plaintext goes
    /// there, so it is never the server's to give. A cloud home's config
    /// has none: its host's image names its proxy, in
    /// `LEXE_BOT_PROVIDER_URL`.
    // compat: Cloud configs of version 1 name one, which is ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_url: Option<String>,
    pub home: HomeId,
    pub account: AccountNumber,
    /// The account key's, which signs clients' sessions and approvals. If
    /// the server gave it, a server working with a host could swap it, and
    /// then pass a machine home's check and forge approvals.
    pub account_pk: ed25519::PublicKey,
    /// Fakes of the mail and calendar providers, in place of their real
    /// endpoints, which are `lexebot`'s own: a server that named them could
    /// redeem the user's codes. Only `dev` writes one, and a config without
    /// one serializes, and so digests, as before it existed.
    // compat: Configs from before connections lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connect_url: Option<String>,
}

impl HomeConfig {
    /// How this build's clients lay a cloud home's config out, which a
    /// release raises whenever it changes that.
    pub const VERSION: u32 = 2;

    /// The value a cloud home's service is provisioned and deposited with.
    /// A deposit digests its JSON, keys in declared order.
    pub fn service_config(&self) -> Value {
        serde_json::to_value(self).expect("A HomeConfig serializes")
    }

    /// A `config_version` of 0 serializes as absent, as before versions.
    pub(crate) fn unversioned(version: &u32) -> bool {
        *version == 0
    }
}

/// What the server gives a home to call its model provider.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    /// The home's own capped key. Secret.
    pub key: String,
    /// The models a chat may choose, cheapest first.
    pub models: Vec<ModelId>,
    /// The model a chat uses unless it or the settings name another.
    pub default_model: ModelId,
    /// Those of `models` that see the images a message attaches.
    // compat: Servers before images send none, so every model reads text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sees_images: Vec<ModelId>,
    /// The level of each of `models` ([`Self::level`]).
    // compat: Servers before levels send none, and every model they listed
    // ran in an enclave.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub levels: BTreeMap<ModelId, PrivacyLevel>,
    /// The reasoning efforts of each of `models` that takes any, as
    /// [`ModelInfo::efforts`] has them.
    // compat: Servers before efforts send none, and a home then asks for
    // none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub efforts: BTreeMap<ModelId, Vec<Effort>>,
}

/// `POST /v1/home/outside`: a cloud home asks for its key for the outside
/// route ([`outside`](crate::outside)), once its account's lock is off and
/// its checks of the log passed. The other fields size the home's next request
/// there, which the key must be able to pay for. `DELETE` gives back the key's
/// share of the account's credit, and a later ask may give the same key.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OutsideKeyRequest {
    pub home: HomeId,
    pub input_tokens: u64,
    pub max_output_tokens: u64,
    pub model: ModelId,
}

/// What the server gives a cloud home to call the outside route's provider.
#[serde_as]
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct OutsideKeyResponse {
    /// The home's own capped key there. Secret.
    pub key: String,
    /// The models the server offers there, of which the home takes only those
    /// that [`OutsideModel::find`] does.
    pub models: Vec<ModelId>,
    /// `None` for a provider this version doesn't know, which leaves the
    /// home no outside route.
    #[serde_as(as = "DefaultOnError")]
    #[serde(default)]
    pub provider: Option<OutsideProvider>,
}

/// `GET /v1/models`: the models a user may choose, from the provider that
/// homes are given.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ModelsResponse {
    pub models: Vec<ModelInfo>,
    /// The model a chat uses unless it or the settings name another: one of
    /// `models`.
    pub default: ModelId,
    /// The models that the server offers outside a TEE, apart from `models`.
    /// Read them through [`Self::outside_models`].
    // compat: Servers before the outside route send none, and older clients
    // ignore it, so they never offer one of these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outside: Vec<OutsideModelInfo>,
}

/// A model a user may choose.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: ModelId,
    /// What a UI shows for it, e.g. `GLM 5.3`.
    pub name: String,
    /// What its provider lists it at, if the server knows.
    // compat: Servers before list prices send none.
    #[serde(default)]
    pub list_price: Option<ModelPrice>,
    /// What a turn on it is charged, each part rounded up to a whole
    /// credit, if the server knows.
    // compat: Servers before prices send none.
    #[serde(default)]
    pub price: Option<ModelPrice>,
    /// Whether it sees the images a message attaches, as its provider lists
    /// it. One that doesn't is given each image's file alone.
    // compat: Servers before images send none.
    #[serde(default)]
    pub sees_images: bool,
    /// The reasoning efforts it takes, as its provider lists them; empty for
    /// one that takes none.
    // compat: Servers before efforts send none.
    #[serde(default)]
    pub efforts: Vec<Effort>,
    /// Whether a home on the free tier is given it: the provider's
    /// cheapest. A free account's chats run on it alone.
    // compat: Servers before the free tier send none.
    #[serde(default)]
    pub free: bool,
    /// Who besides the user can read a chat's words on this model.
    // compat: Servers before levels send none, and every model they listed
    // ran in an enclave.
    #[serde(default = "ModelInfo::listed_before_levels")]
    pub level: PrivacyLevel,
}

/// A model outside a TEE that a user may choose for a cloud home while the
/// account's lock is off. What else a UI shows of it is from the clients' own
/// table ([`OutsideModel`]).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OutsideModelInfo {
    pub id: ModelId,
    /// What a UI shows for it, e.g. `Claude Sonnet 5.5`.
    pub name: String,
    /// What its provider lists it at.
    pub list_price: ModelPrice,
    /// What a turn on it is charged, each part rounded up to a whole credit.
    pub price: ModelPrice,
}

impl ModelsResponse {
    /// Those of `outside` that take the outside route by the client's own
    /// table, whatever the server sent.
    pub fn outside_models(
        &self,
    ) -> impl Iterator<Item = (&OutsideModelInfo, &'static OutsideModel)> {
        self.outside.iter().filter_map(|info| {
            let tee_models = self.models.iter().map(|tee| &tee.id);
            Some((info, OutsideModel::find(&info.id, tee_models)?))
        })
    }
}

impl Provider {
    /// `model`'s level in `levels`, or [`PrivacyLevel::Tee`] if `levels`
    /// has none, as from a server before levels.
    pub fn level(&self, model: &ModelId) -> PrivacyLevel {
        let level = self.levels.get(model).copied();
        level.unwrap_or_else(ModelInfo::listed_before_levels)
    }
}

impl ModelInfo {
    /// The level of a model that a server from before levels listed.
    fn listed_before_levels() -> PrivacyLevel {
        PrivacyLevel::Tee
    }
}

/// A model's price, in USD micro-dollars per million tokens.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ModelPrice {
    pub input_micro: u64,
    pub output_micro: u64,
    /// Input the provider read from its cache, if it prices that apart.
    pub cached_input_micro: Option<u64>,
}

impl ModelPrice {
    /// What a response that used `usage` costs at this price, in USD
    /// pico-dollars, a millionth of a micro-dollar each, exactly: each
    /// part's tokens at its price per million. Input read from the cache is
    /// at the cached price, or at the input price where there is none.
    pub fn cost_pico(&self, usage: &Usage) -> u128 {
        let cached = usage.cached_tokens.min(usage.input_tokens);
        let uncached = usage.input_tokens - cached;
        let cached_micro = self.cached_input_micro.unwrap_or(self.input_micro);
        let part =
            |tokens: u64, micro: u64| u128::from(tokens) * u128::from(micro);
        part(uncached, self.input_micro)
            .saturating_add(part(cached, cached_micro))
            .saturating_add(part(usage.output_tokens, self.output_micro))
    }
}

/// `PUT /v1/home/alarm`: wake this home at `at`, with nobody present.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AlarmRequest {
    pub home: HomeId,
    /// Unix seconds; `None` for no alarm.
    pub at: Option<u64>,
}

/// `POST /v1/home/usage`: what a home used since its last report, by model,
/// for the usage page. Credits are charged from the provider's own meter.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UsageReport {
    pub home: HomeId,
    pub models: BTreeMap<ModelId, Usage>,
}

/// `POST /v1/home/timings`: how long a cloud home's start took, which it
/// reports once, for the backend to log, so that a slow wake can be
/// explained. Each step is the milliseconds from the start to the step,
/// under [`Self::MAX_MS`], or `None` if the report went before it.
///
/// It carries numbers only, nothing of a chat, a request or a response,
/// and must never carry more.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StartTimings {
    pub home: HomeId,
    /// The log was open and caught up.
    pub caught_up_ms: Option<u32>,
    /// The backend answered `home/start`.
    pub started_ms: Option<u32>,
    /// The computer first answered.
    pub computer_ms: Option<u32>,
    /// The log was checked against the mark on the computer.
    pub checked_ms: Option<u32>,
    /// Whether the check found a mark.
    pub mark_found: Option<bool>,
    /// The start's first turn asked its model.
    pub asked_ms: Option<u32>,
    /// That turn's first token came.
    pub first_token_ms: Option<u32>,
}

impl StartTimings {
    /// Each step is under it: an hour.
    pub const MAX_MS: u32 = 60 * 60 * 1000;

    /// The report of `home` before any step.
    pub fn new(home: HomeId) -> Self {
        Self {
            home,
            caught_up_ms: None,
            started_ms: None,
            computer_ms: None,
            checked_ms: None,
            mark_found: None,
            asked_ms: None,
            first_token_ms: None,
        }
    }
}

/// `POST /v1/homes/{home}/wake/timings`: how long a device's wake of the
/// cloud home took, which the device reports once, for the backend to log,
/// so that a slow wake can be explained. Each step is the milliseconds from
/// the wake's start to the step, under [`StartTimings::MAX_MS`], or `None`
/// if the wake skipped it or ended before it.
///
/// It carries numbers only, nothing that names a host, and must never carry
/// more.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct WakeTimings {
    /// lexe.bot answered the wake.
    pub answered_ms: Option<u32>,
    /// lexe.cloud's token came.
    pub cloud_token_ms: Option<u32>,
    /// The desktop's host was ready.
    pub host_ready_ms: Option<u32>,
    /// The host's attestation came.
    pub attestation_ms: Option<u32>,
    /// It was verified.
    pub verified_ms: Option<u32>,
    /// The host's provision key came.
    pub provision_key_ms: Option<u32>,
    /// The host took the sealed keys.
    pub sealed_ms: Option<u32>,
    /// The home first answered the session.
    pub joined_ms: Option<u32>,
    /// The session opened.
    pub opened_ms: Option<u32>,
    /// The session's first delta came.
    pub first_delta_ms: Option<u32>,
}

/// `POST /v1/home/slow`: a model request that waited more than
/// [`Self::SLOW_MS`] for its answer to begin, whether or not it began, which
/// a cloud home reports for the backend to log, at most once a minute, so
/// that a slow answer can be explained. Each time is the milliseconds from
/// the send, under [`StartTimings::MAX_MS`].
///
/// It carries numbers and the model's id only, nothing of a chat, a
/// request or a response, and must never carry more.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SlowRequest {
    pub home: HomeId,
    pub model: ModelId,
    /// Which send of the request it was, from 1, as one that failed may be
    /// sent again.
    pub attempt: u32,
    /// The response's headers came, if they did.
    pub headers_ms: Option<u32>,
    /// Its body's first byte came, if it did.
    pub first_byte_ms: Option<u32>,
    /// The wait for its answer ended: the answer began, with its first
    /// text, reasoning or tool call, or the request ended without one, as
    /// `end` says.
    pub waited_ms: u32,
    pub end: RequestEnd,
    /// The slow requests since the last report that went unreported, as
    /// each came within a minute of a report.
    pub dropped: u32,
}

impl SlowRequest {
    /// A wait for an answer longer than this is slow: 20 seconds.
    pub const SLOW_MS: u32 = 20 * 1000;
}

/// How a model request's wait for its answer ended.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestEnd {
    /// The answer began.
    Began,
    /// It didn't begin in time.
    Timeout,
    /// The connection failed or broke.
    Transport,
    /// The endpoint refused the request.
    Refused,
    /// The response failed, or couldn't be read.
    Failed,
    /// The request was dropped first, as by the user's stop.
    Stopped,
    /// An end this version doesn't know.
    #[serde(other)]
    Unknown,
}

// --- Admin --- //

/// `GET /v1/admin/accounts?after=<account>&limit=<n>&email=<address>`: a
/// page of the accounts, by number.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct AccountsQuery {
    /// The accounts after this one; from the first if `None`.
    pub after: Option<AccountNumber>,
    /// At most [`Self::MAX_LIMIT`], which is the default.
    pub limit: Option<u32>,
    /// Only the account with this address, in any case, if any.
    pub email: Option<String>,
}

/// A page of the accounts, by number.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AccountsResponse {
    pub accounts: Vec<AccountRow>,
    /// The next page's `after`, if there may be one.
    pub next_after: Option<AccountNumber>,
}

impl AccountsQuery {
    pub const MAX_LIMIT: u32 = 1_000;
}

/// An account, as an admin sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AccountRow {
    pub account: AccountNumber,
    pub email: Option<String>,
    /// USD micro-dollars.
    pub balance_micro: i64,
    /// How many homes it has, its cloud home included.
    pub homes: u32,
    /// When its desktop was held for want of credit, in unix seconds, if
    /// it is.
    pub held_at: Option<u64>,
    /// Unix seconds.
    pub created_at: u64,
    /// When it was deleted, in unix seconds, if it was.
    pub deleted_at: Option<u64>,
    /// When its deletion finished, in unix seconds, if it has: all of it
    /// gone but its payments and ledger.
    pub purged_at: Option<u64>,
}

/// `GET /v1/admin/accounts/{account}?days=<n>`: what the server keeps of
/// one account, deleted or not, but anything sealed or secret. 404 for no
/// such account; 400 unless `days` is at most [`Self::MAX_DAYS`].
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct AccountDetailQuery {
    /// How many UTC days of usage to sum, today's included:
    /// [`Self::DEFAULT_DAYS`] if not given.
    pub days: Option<u32>,
}

impl AccountDetailQuery {
    pub const DEFAULT_DAYS: u32 = 30;
    /// Ten years.
    pub const MAX_DAYS: u32 = 3_650;
}

/// An account, and what happened to it, as an admin sees it. Times are in
/// unix seconds, money in USD micro-dollars unless named otherwise, and
/// each list is oldest first.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AccountDetail {
    pub account: AccountNumber,
    /// `None` once deleted.
    pub email: Option<String>,
    /// Whether the mail provider no longer sends to `email`, as
    /// [`Account::email_refused`] says.
    pub email_refused: Option<EmailRefused>,
    pub created_at: u64,
    pub deleted_at: Option<u64>,
    /// When its deletion finished, leaving only its payments, its ledger
    /// and, for a while, its keys.
    pub purged_at: Option<u64>,
    /// The invite its signup used, if it used one; `None` once deleted.
    pub invite: Option<SignupInvite>,
    /// Its Stripe customer, `cus_...`, from its first checkout.
    pub stripe_customer: Option<String>,
    /// As [`CreditsResponse::balance_micro`].
    pub balance_micro: i64,
    /// What of the balance was bought: from 0 to the balance, or 0 in debt.
    /// The rest of a positive balance was given.
    pub bought_micro: i64,
    /// As [`CreditsResponse::spendable_micro`].
    pub spendable_micro: i64,
    pub plan: Option<PlanDetail>,
    /// As [`CreditsResponse::wallet`].
    pub wallet: Option<WalletStatus>,
    /// As [`CreditsResponse::methods`].
    #[serde(default)]
    pub methods: PayMethods,
    pub router_hold: RouterHold,
    /// Until when the backend reads its hold back from lexerouter, after a
    /// call whose outcome it never learned.
    pub router_unsure_until: Option<u64>,
    /// What its log's sealed records take, in bytes, and its quota.
    pub log_bytes: i64,
    pub log_quota: i64,
    /// What its blobs take, in bytes, and its quota.
    pub blob_bytes: i64,
    pub blob_quota: i64,
    /// When its log last took a record.
    pub last_record_at: Option<u64>,
    pub homes: Vec<HomeRow>,
    /// Its homes' keys at lexerouter, those gone included.
    pub router_keys: Vec<RouterKeyRow>,
    /// The keys that sign for it: the account key of each device signed in,
    /// the agent key, and each machine home's own key.
    pub auth_keys: Vec<AuthKeyRow>,
    pub payments: Vec<PaymentRow>,
    /// The refunds and disputes of its payments.
    #[serde(default)]
    pub reversals: Vec<ReversalRow>,
    /// Its ledger but usage, which `days` sums.
    pub entries: Vec<LedgerRow>,
    /// Usage by UTC day, over the days asked.
    pub days: Vec<LedgerDayRow>,
    pub lapse_mails: Vec<LapseMailRow>,
}

/// When the mail provider first refused an account's address, and why.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EmailRefused {
    pub at: u64,
    pub why: EmailRefusal,
}

/// Why the mail provider no longer sends to an address.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmailRefusal {
    /// A mail to it bounced for good.
    HardBounce,
    /// Its owner marked a mail as spam.
    SpamComplaint,
    /// It was suppressed by hand, or its owner unsubscribed.
    ManualSuppression,
    /// The provider gave none of the reasons above, as when it only
    /// refused a send to it.
    Inactive,
    /// A reason this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// The invite an account's signup used.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SignupInvite {
    pub owner: Option<String>,
    pub created_at: u64,
}

/// An account's plan, as its user sees it, and its chain and terms.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlanDetail {
    pub status: PlanStatus,
    /// The chain's first moment, from which its months count.
    pub chain_start: u64,
    /// A month's price on its terms, in USD cents.
    pub price_cents: i64,
    /// Its card's subscription at Stripe, `sub_...`, while it has one.
    pub stripe_subscription: Option<String>,
}

/// A home, as an admin sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HomeRow {
    pub home: HomeId,
    pub kind: HomeKind,
    pub name: String,
    pub created_at: u64,
    /// Whether its `lexebot` holds the relay's home end now.
    pub connected: bool,
    /// A cloud home's lexe.cloud user.
    pub cloud_user_pk: Option<UserPk>,
    /// When its desktop was held for want of credit, if it is.
    pub held_at: Option<u64>,
    pub deleted: Option<DeletedDesktop>,
    pub alarm: Option<AlarmStatus>,
}

/// A home's key at lexerouter.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RouterKeyRow {
    /// Also its name at lexerouter: `k<id>`.
    pub id: i64,
    pub home: HomeId,
    /// lexerouter's id, once minted.
    pub key_id: Option<i64>,
    pub created_at: u64,
    pub revoked_at: Option<u64>,
    /// When lexerouter no longer had it.
    pub gone_at: Option<u64>,
}

/// A key that signs for an account.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AuthKeyRow {
    pub pk: ed25519::PublicKey,
    pub scope: Scope,
    pub created_at: u64,
    /// When its latest token expires, a token's lifetime after the key last
    /// signed in.
    pub token_expires_at: Option<u64>,
}

/// A payment, as an admin sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PaymentRow {
    pub id: i64,
    pub purpose: PaymentPurpose,
    pub method: PayMethod,
    pub state: PaymentState,
    /// The months of the plan it buys.
    pub periods: u32,
    /// What it costs, or once paid what was charged, in USD cents; for
    /// Apple's, what it buys ([`Self::apple_price`]).
    pub cents: i64,
    /// The tax charged on top, in USD cents.
    pub tax_cents: i64,
    /// A Lightning payment's cost in sats.
    pub sats: Option<u64>,
    /// What Apple charged for an Apple payment, if Apple said.
    // compat: Servers before Apple send none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apple_price: Option<ApplePrice>,
    /// Its method's id for it: a Checkout Session's `cs_...` or an
    /// invoice's `in_...` at Stripe, our node's index of a Lightning
    /// payment, which ends in its payment hash, or Apple's transaction id.
    /// `None` for a comp.
    pub provider_ref: Option<String>,
    pub created_at: u64,
    pub paid_at: Option<u64>,
    /// When its page closes or its invoice expires.
    pub expires_at: Option<u64>,
    /// Once failed: why, as the wallet or our node said.
    pub failure: Option<String>,
    /// Once paid: what it granted as it was marked paid, or a trial's once
    /// granted. `None` if nothing, which is expected only of a payment of
    /// $0, or one refunded.
    pub granted: Option<Grant>,
    /// A trial's that bought nothing, as its card had a trial: `owed` until
    /// it is refunded whole, then Stripe's refund, `re_...`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refund: Option<String>,
}

impl PaymentRow {
    /// What it took in, tax included, in USD cents: none for Apple's, which
    /// Apple charged in its store's currency and pays out later.
    pub fn gross_cents(&self) -> i64 {
        match self.method {
            PayMethod::Apple => 0,
            _ => self.cents + self.tax_cents,
        }
    }

    /// Whether it was paid for something and granted nothing, unrefunded.
    pub fn granted_nothing(&self) -> bool {
        self.state == PaymentState::Paid
            && self.granted.is_none()
            && self.cents != 0
            && self.refund.is_none()
    }
}

/// What Apple charged its user, in the currency of its store.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ApplePrice {
    /// In thousandths of `currency`.
    pub milli: i64,
    /// As `EUR`.
    pub currency: String,
}

/// What a paid payment granted.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grant {
    /// Months of the plan, which the payment records.
    Months(Period),
    /// Credit, in USD micro-dollars: its ledger entry's.
    Credit(i64),
}

/// What sent a card payment's money back at Stripe.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReversalKind {
    /// A refund, which Lexe made.
    Refund,
    /// A dispute, which the cardholder's bank opened: a chargeback, or an
    /// inquiry that may become one.
    Dispute,
    /// A kind this version doesn't know.
    #[serde(other)]
    Unknown,
}

impl ReversalKind {
    /// Whether one of this kind with Stripe's `status` is an inquiry: a
    /// dispute whose bank only asks, which withdraws nothing unless it
    /// becomes a chargeback.
    pub fn is_inquiry(self, status: &str) -> bool {
        self == Self::Dispute && status.starts_with("warning_")
    }

    /// Whether one of this kind with `status` left the money where it was,
    /// or gave it back: a refund that failed or was canceled at Stripe, or
    /// that Apple reversed; a dispute won, or one prevented from becoming a
    /// chargeback.
    pub fn is_undone(self, status: &str) -> bool {
        match self {
            Self::Refund =>
                matches!(status, "failed" | "canceled" | "reversed"),
            Self::Dispute => matches!(status, "won" | "prevented"),
            Self::Unknown => false,
        }
    }
}

/// `GET /v1/admin/reversals?month=YYYY-MM&open=true`: the refunds and
/// disputes of card payments kept from Stripe, oldest first.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReversalsQuery {
    /// Only those Stripe made in this UTC month, `YYYY-MM`.
    pub month: Option<String>,
    /// Only the open ones, as [`ReversalRow::is_open`] says.
    #[serde(default)]
    pub open: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReversalsResponse {
    pub reversals: Vec<ReversalRow>,
}

/// A refund or dispute of a card charge at Stripe, as Stripe last had it,
/// or a refund by Apple, as an admin sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReversalRow {
    pub id: i64,
    pub kind: ReversalKind,
    /// Stripe's id for it, `re_...` or `du_...`; `None` for Apple's.
    pub stripe_id: Option<String>,
    /// Apple's refund's: the id of the transaction it refunded.
    // compat: Servers before Apple send none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apple_transaction_id: Option<String>,
    /// The charge it reverses, `ch_...` or `py_...`.
    pub charge: Option<String>,
    /// The payment its charge paid, and its account: `None` for a charge
    /// that paid none here.
    pub payment_id: Option<i64>,
    pub account: Option<AccountNumber>,
    /// What it reverses, in the smallest unit of `currency`.
    pub cents: i64,
    pub currency: String,
    /// Stripe's: as `succeeded` or `failed` for a refund, `needs_response`,
    /// `won` or `lost` for a chargeback, `warning_...` for an inquiry, and
    /// `prevented` for a dispute that never became a chargeback. Apple's
    /// refund's: `succeeded`, or `reversed` once Apple reverses it.
    pub status: String,
    pub reason: Option<String>,
    /// When Stripe made it, and when its row last changed.
    pub created_at: u64,
    pub updated_at: u64,
    /// Once Lexe debited what its payment bought: when, the note the user
    /// sees, and the ledger entry.
    pub handled_at: Option<u64>,
    pub note: Option<String>,
    pub entry_id: Option<i64>,
}

impl ReversalRow {
    /// Stripe's id for it, or for Apple's, the transaction it refunded.
    pub fn reference(&self) -> &str {
        let id = self
            .stripe_id
            .as_ref()
            .or(self.apple_transaction_id.as_ref());
        id.map_or("", String::as_str)
    }

    /// Whether it took money back, or will: a refund or chargeback that
    /// wasn't undone, but not an inquiry.
    pub fn took_back(&self) -> bool {
        let status = &self.status;
        !self.kind.is_inquiry(status) && !self.kind.is_undone(status)
    }

    /// Whether it may still need Lexe: one of a payment here that took
    /// money back and isn't debited yet, or a dispute not yet closed.
    pub fn is_open(&self) -> bool {
        let undebited = self.payment_id.is_some() && self.handled_at.is_none();
        let closed = matches!(
            self.status.as_str(),
            "warning_closed" | "won" | "lost" | "prevented"
        );
        (undebited && self.took_back())
            || (self.kind == ReversalKind::Dispute && !closed)
    }
}

/// A ledger entry, as an admin sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LedgerRow {
    pub id: i64,
    /// `payment` for the plan, `top_up` or `adjustment`.
    pub kind: CreditKind,
    /// Credit, or a debit below zero.
    pub micro: i64,
    /// What of `micro` moved the bought part of the balance.
    pub bought_micro: i64,
    pub note: Option<String>,
    /// The payment it records, written as it was marked paid.
    pub payment_id: Option<i64>,
    /// The reversal it debits, for a debit by hand of what a refunded or
    /// disputed payment bought.
    pub reversal_id: Option<i64>,
    pub created_at: u64,
}

/// A UTC day's usage of one kind.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LedgerDayRow {
    pub day_start: u64,
    /// `compute`, `models` or `web_search`.
    pub kind: CreditKind,
    /// What came out of the balance.
    pub micro: i64,
    /// The whole, of which the week's allowance paid what `micro` doesn't.
    pub total_micro: i64,
    /// Its latest charge.
    pub latest_at: u64,
}

/// A mail to an account whose plan lapsed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LapseMailRow {
    /// When the lapsed plan's months ended.
    pub ended_at: u64,
    pub mail: LapseMailKind,
    pub sent_at: u64,
}

/// An account's hold at lexerouter, which keeps its keys from spending.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouterHold {
    /// Not held, as lexerouter last confirmed or showed.
    Released,
    /// Held, as lexerouter last confirmed or showed.
    Held,
    /// A hold or a release was sent and lexerouter hasn't confirmed it, so
    /// either may be in force.
    Asked,
    /// A state this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// Which mail of a lapse.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LapseMailKind {
    /// Once the plan lapsed.
    Ended,
    /// A week before its chain breaks, when its computer is deleted.
    Deleting,
    /// A mail this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// `POST /v1/admin/accounts/{account}/adjust`: credits or debits the
/// account by hand. `POST /v1/admin/accounts/{account}/reversals/{id}/debit`
/// takes one too, to debit it for what a reversal's payment bought.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AdjustRequest {
    /// USD micro-dollars: positive to credit, negative to debit; not zero,
    /// and at most [`Self::MAX_MICRO`] either way.
    pub micro: i64,
    /// Why, which the account sees in its ledger. Not empty, and at most
    /// [`Self::MAX_NOTE_LEN`] characters.
    pub note: String,
}

impl AdjustRequest {
    /// $10,000.
    pub const MAX_MICRO: i64 = 10_000_000_000;
    pub const MAX_NOTE_LEN: usize = 200;
}

/// `POST /v1/admin/accounts/{account}/plan`: comps the account months of
/// its plan, which extend its chain as a payment's would.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PlanRequest {
    /// From 1 to [`Self::MAX_MONTHS`].
    pub months: u32,
    /// Why, which the account sees in its ledger. Not empty, and at most
    /// [`Self::MAX_NOTE_LEN`] characters.
    pub note: String,
}

impl PlanRequest {
    pub const MAX_MONTHS: u32 = 24;
    pub const MAX_NOTE_LEN: usize = 200;
}

/// `GET /v1/admin/feeds`: the usage feeds that charge the accounts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FeedsResponse {
    pub feeds: Vec<FeedStatus>,
}

/// A usage feed, and what of it was charged to no one.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FeedStatus {
    /// `cloud`, lexe.cloud's, or `router`, lexerouter's.
    pub feed: String,
    /// Its last entry charged.
    pub after: i64,
    /// How many of its entries were charged to no one, as they named no
    /// account here, or a kind of usage the backend doesn't know.
    pub unowned: u64,
    /// What those entries charged lexe.bot: USD micro-dollars.
    pub unowned_micro: i64,
    /// What its entries the plan includes, lexe.cloud's disk, charged
    /// lexe.bot: USD micro-dollars.
    pub plan_micro: i64,
}

/// `GET /v1/admin/free?days=<n>`: the free tier's last UTC days. 400
/// unless `days` is from 1 to [`Self::MAX_DAYS`].
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct FreeQuery {
    /// How many UTC days, today's included: [`Self::DEFAULT_DAYS`] if not
    /// given.
    pub days: Option<u32>,
}

impl FreeQuery {
    pub const DEFAULT_DAYS: u32 = 7;
    /// A year.
    pub const MAX_DAYS: u32 = 366;
}

/// The free tier as Lexe watches it: its last UTC days, newest first, and
/// what holds now. Money is in USD micro-dollars.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FreeReport {
    /// Whether the tier is on.
    pub on: bool,
    pub days: Vec<FreeDay>,
    /// The day's credits, whole.
    pub daily_micro: i64,
    /// The trials granted in a UTC day at most, and of them, at the
    /// Lightning door.
    pub trials_per_day: u32,
    pub lightning_trials_per_day: u32,
    /// The least a day's cost to Lexe pages, in USD cents.
    pub page_cents: u32,
    /// The trials waiting for a day's caps.
    pub waiting: i64,
    /// The log quota of an account that never had a plan, in bytes, and
    /// how many such accounts store at least 90% of it.
    pub never_paid_log_bytes: i64,
    pub near_log_quota: i64,
    /// How many accounts ever used all of a day's credits, and of them,
    /// how many paid for the plan on or after the first such day.
    pub used_all_ever: i64,
    pub then_paid: i64,
}

/// A UTC day of the free tier.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FreeDay {
    /// Its start, in unix seconds.
    pub day_start: u64,
    /// The trials granted, by door.
    pub listed: i64,
    pub card: i64,
    pub lightning: i64,
    /// What the day's credits paid, and what given credit paid, of the
    /// charges of accounts without an active plan.
    pub daily_micro: i64,
    pub given_micro: i64,
    /// What the day's usage by accounts without an active plan cost Lexe,
    /// less the share bought credit paid: the day's credits', given
    /// credit's and the unpaid part's share of each charge's cost, and all
    /// of `hosting_cost_micro`.
    pub cost_micro: i64,
    /// Of `cost_micro`, the usage the plan includes, which is charged to no
    /// one: disks, and time awake without a desktop.
    pub hosting_cost_micro: i64,
    /// What the seven days before cost Lexe, summed.
    pub week_cost_micro: i64,
    /// Whether its cost passed the page's threshold.
    pub paged: bool,
    /// How many accounts used all of its credits.
    pub used_all: i64,
}

/// `GET /v1/admin/status`: what is wrong right now, as the backend sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StatusResponse {
    pub checks: Vec<StatusCheck>,
}

/// One check the backend makes of itself.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StatusCheck {
    /// Stable, such as `task.credits` or `partner.lexerouter`.
    pub name: String,
    pub level: StatusLevel,
    /// What it found, in a sentence.
    pub summary: String,
    /// What the level was judged from, by name: times in UNIX seconds,
    /// counts, and why each failure failed.
    pub facts: Map<String, Value>,
}

/// How a check went, from best to worst.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusLevel {
    Ok,
    Warn,
    Fail,
}

/// `GET /v1/admin/books`: a UTC month.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BooksQuery {
    /// `YYYY-MM`.
    pub month: String,
}

/// `GET /v1/admin/books/check?month=YYYY-MM&unread=true`: a UTC month.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BooksCheckQuery {
    /// `YYYY-MM`.
    pub month: String,
    /// Name each partner that can't be read in [`BooksCheck::unread`],
    /// rather than failing with a 503 that names one.
    #[serde(default)]
    pub unread: bool,
}

/// `GET /v1/admin/books`: a UTC month's money, as the backend keeps it, a
/// row a fact.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Books {
    /// `YYYY-MM`.
    pub month: String,
    /// The month's first second, and the next month's.
    pub from: u64,
    pub to: u64,
    /// The payments paid in the month, in the order they were.
    pub payments: Vec<BooksPayment>,
    /// The month's ledger entries but usage, by id.
    pub credits: Vec<BooksCredit>,
    /// Each account's usage on each UTC day of the month, by day, then
    /// account.
    pub usage: Vec<BooksUsage>,
    /// What refunds and disputes of card payments here moved on our Stripe
    /// balance in the month, in the order Stripe moved it.
    #[serde(default)]
    pub reversals: Vec<BooksReversal>,
    pub summary: BooksSummary,
}

/// A payment paid in the month: by its row's `paid_at`, or its
/// `created_at` for one whose `paid_at` wasn't kept, which then reads so.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BooksPayment {
    pub account: AccountNumber,
    /// The BTC/USD rate a Lightning payment's sats were priced at, in
    /// micro-dollars.
    pub usd_per_btc_micro: Option<i64>,
    #[serde(flatten)]
    pub row: PaymentRow,
}

/// A ledger entry that isn't usage.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BooksCredit {
    pub account: AccountNumber,
    #[serde(flatten)]
    pub entry: LedgerRow,
}

/// A move of a refund or dispute of a card payment here on our Stripe
/// balance: a balance transaction of the month.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BooksReversal {
    /// Stripe's id for the balance transaction, `txn_...`.
    pub txn: String,
    /// When Stripe made it.
    pub at: u64,
    /// The reversal, as [`ReversalRow`] has it now.
    pub reversal_id: i64,
    pub kind: ReversalKind,
    pub stripe_id: String,
    pub status: String,
    /// The payment its charge paid, of this month or an earlier one, its
    /// account, and when it was paid.
    pub payment_id: i64,
    pub account: AccountNumber,
    pub paid_at: u64,
    /// What it moved the balance by, in USD cents: negative as money went
    /// back, positive as it came back, from a failed refund or a dispute
    /// won.
    pub cents: i64,
    /// Stripe's fee on it, in USD cents, as a dispute's.
    pub fee_cents: i64,
}

/// An account's usage on a UTC day.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BooksUsage {
    pub account: AccountNumber,
    pub day_start: u64,
    #[serde(flatten)]
    pub charged: Charged,
}

/// Compute, inference and web searches charged, in USD micro-dollars: the
/// whole; what of it the plan's allowance paid, and what the day's credits
/// paid; what came out of the balance, and of that what was bought, the
/// rest given. The rest of the whole went unpaid. A backend from before
/// web searches sends none, and one from before the day's credits none of
/// what they paid.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Charged {
    pub compute_micro: i64,
    pub compute_allowance_micro: i64,
    #[serde(default)]
    pub compute_daily_micro: i64,
    pub compute_balance_micro: i64,
    pub compute_bought_micro: i64,
    pub inference_micro: i64,
    pub inference_allowance_micro: i64,
    #[serde(default)]
    pub inference_daily_micro: i64,
    pub inference_balance_micro: i64,
    pub inference_bought_micro: i64,
    #[serde(default)]
    pub web_search_micro: i64,
    #[serde(default)]
    pub web_search_allowance_micro: i64,
    #[serde(default)]
    pub web_search_daily_micro: i64,
    #[serde(default)]
    pub web_search_balance_micro: i64,
    #[serde(default)]
    pub web_search_bought_micro: i64,
}

/// The month's totals, each the sum of its rows but the credit at its
/// edges.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BooksSummary {
    /// The payments by method and purpose, a cell for each pair paid.
    pub takings: Vec<Takings>,
    /// The months of the plan that payments of more than $0 paid for.
    pub plan_months_sold: u64,
    /// The months of the plan granted for $0, as comps and a first
    /// payment's free months are.
    pub plan_months_given: u64,
    /// Credit that top-ups granted, in USD micro-dollars, and what of it was
    /// bought: the rest paid off debts.
    pub top_up_micro: i64,
    pub top_up_bought_micro: i64,
    /// Adjustments' credits, and their debits below zero, in USD
    /// micro-dollars, and what the debits took off bought credit, below
    /// zero. Debits for a reversal are not among them.
    pub adjustment_credit_micro: i64,
    pub adjustment_debit_micro: i64,
    pub adjustment_bought_micro: i64,
    /// Debits by hand of what refunded or disputed payments bought, in USD
    /// micro-dollars, below zero, and what they took off bought credit,
    /// below zero.
    #[serde(default)]
    pub reversal_debit_micro: i64,
    #[serde(default)]
    pub reversal_bought_micro: i64,
    /// Credit that trials of the free tier gave, in USD micro-dollars.
    #[serde(default)]
    pub trial_micro: i64,
    /// What the month's [`Books::reversals`] moved on our Stripe balance,
    /// in USD cents, negative as money went back, and Stripe's fees on
    /// them. Takings net of them are the gross less both. Stripe also keeps
    /// its fee on a refunded charge, but as the charge's, which its own
    /// month's fees count.
    #[serde(default)]
    pub reversed_cents: i64,
    #[serde(default)]
    pub reversal_fee_cents: i64,
    pub usage: Charged,
    /// The credit at the month's start, and once it has ended, at its end.
    pub credit_at_start: CreditAt,
    pub credit_at_end: Option<CreditAt>,
    /// The payments that were paid for something and granted nothing, as
    /// [`PaymentRow::granted_nothing`] has it, and what they charged with
    /// tax, in USD cents.
    pub granted_nothing: u64,
    pub granted_nothing_cents: i64,
}

/// The credit at a moment, as the ledger sums then, in USD micro-dollars.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CreditAt {
    /// On the accounts not deleted by then: their positive balances'
    /// bought and given parts, and the sum of their negative balances,
    /// below zero.
    pub bought_micro: i64,
    pub given_micro: i64,
    pub debt_micro: i64,
    /// The bought credit on the accounts deleted by then.
    pub deleted_bought_micro: i64,
}

/// The payments of a method and purpose.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Takings {
    pub method: PayMethod,
    pub purpose: PaymentPurpose,
    pub count: u64,
    /// What they charged, tax included, and the tax, in USD cents; none for
    /// Apple's, which Apple charged and pays out by its own reports.
    pub gross_cents: i64,
    pub tax_cents: i64,
    /// What Lightning payments charged in sats; 0 for others.
    pub sats: u64,
}

/// `GET /v1/admin/books/check`: what Stripe and our node took in in a UTC
/// month, matched against the payments here paid in it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BooksCheck {
    /// `YYYY-MM`.
    pub month: String,
    /// `None` for a side the backend doesn't take payments by, or whose
    /// partner [`Self::unread`] names.
    pub stripe: Option<StripeCheck>,
    pub node: Option<Matching>,
    /// The partners that couldn't be read.
    #[serde(default)]
    pub unread: Vec<UnreadPartner>,
}

impl BooksCheck {
    /// Whether every partner was read, and nothing read is a mismatch.
    pub fn matches(&self) -> bool {
        self.unread.is_empty() && !self.mismatched()
    }

    /// Whether a side read has a payment without its partner, or of
    /// another amount, or Stripe has a refund or dispute of the month that
    /// the backend doesn't keep as Stripe has it.
    pub fn mismatched(&self) -> bool {
        let unkept = self.stripe.as_ref().is_some_and(|s| !s.unkept.is_empty());
        let stripe = self.stripe.as_ref().map(|stripe| &stripe.matching);
        unkept || !stripe.into_iter().chain(&self.node).all(Matching::matches)
    }
}

/// A partner the check couldn't read, and why.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnreadPartner {
    pub partner: BooksPartner,
    /// The error's words.
    pub error: String,
}

/// A partner whose payments the books are checked against.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BooksPartner {
    Stripe,
    /// Our Lightning node.
    Node,
    /// A partner this version doesn't know.
    #[serde(other)]
    Unknown,
}

impl BooksPartner {
    /// Its name at the start of a sentence.
    pub fn name(self) -> &'static str {
        match self {
            Self::Stripe => "Stripe",
            Self::Node => "Our node",
            Self::Unknown => "A partner",
        }
    }
}

/// Stripe's charges against the card payments here, in USD cents, and
/// what Stripe took back. A charge is lexe.bot's if it ties to a payment
/// here or is of a customer lexe.bot made; the rest are another product's.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StripeCheck {
    /// lexe.bot's charges against the payments here.
    #[serde(flatten)]
    pub matching: Matching,
    /// Stripe's fees on lexe.bot's charges of the month, and what is left
    /// of them, in USD cents; `None` unless Stripe has booked every one.
    pub fees: Option<StripeFees>,
    /// The month's refunds and disputes of lexe.bot's charges.
    pub refunds: Vec<StripeReversal>,
    pub disputes: Vec<StripeReversal>,
    /// The month's refunds and disputes, of any product's charge, that
    /// the backend doesn't keep as Stripe has them.
    #[serde(default)]
    pub unkept: Vec<UnkeptReversal>,
    /// What the month has of another product's.
    pub not_ours: NotOurs,
}

/// How many of a month's charges are another product's, and their sum,
/// and how many of its refunds and disputes are of another product's.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct NotOurs {
    pub charges: u64,
    pub charges_cents: i64,
    pub refunds: u64,
    pub disputes: u64,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StripeFees {
    pub fee_cents: i64,
    pub net_cents: i64,
}

/// A partner's payments of a month against those here: Stripe's in USD
/// cents, our node's in msat. A pair is split by the month's edge when
/// one of it is in the month and the other isn't.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Matching {
    /// The partner's payments of the month, and their total.
    pub theirs: u64,
    pub theirs_amount: i64,
    /// The payments here paid in the month, and their total.
    pub ours: u64,
    pub ours_amount: i64,
    /// The pairs of the same amount, both in the month.
    pub matched: u64,
    /// The pairs of the same amount split by the month's edge.
    pub across_edge: Vec<PaymentPair>,
    /// The pairs whose amounts differ.
    pub differ: Vec<PaymentPair>,
    pub theirs_unmatched: Vec<TheirPayment>,
    pub ours_unmatched: Vec<OurPayment>,
}

impl Matching {
    /// Whether every payment has its partner, of the same amount.
    pub fn matches(&self) -> bool {
        self.differ.is_empty()
            && self.theirs_unmatched.is_empty()
            && self.ours_unmatched.is_empty()
    }
}

/// A partner's payment and the payment here it pays.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PaymentPair {
    pub theirs: TheirPayment,
    pub ours: OurPayment,
}

/// A payment a partner took in: a Stripe charge, or a payment our node
/// received.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TheirPayment {
    /// The charge's `ch_...`, or our node's payment index.
    pub id: String,
    pub amount: i64,
    /// When it was made, or completed, in unix seconds.
    pub at: u64,
}

/// A payment here, as a partner took it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct OurPayment {
    pub payment: i64,
    pub account: AccountNumber,
    /// Its Checkout Session or invoice at Stripe, or its index at our
    /// node.
    pub reference: Option<String>,
    /// Its gross: tax included at Stripe.
    pub amount: i64,
    pub paid_at: u64,
}

/// A refund or dispute at Stripe, and the payment here its charge paid.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct StripeReversal {
    /// `re_...` or `du_...`
    pub id: String,
    pub amount_cents: i64,
    /// As Stripe has them.
    pub status: Option<String>,
    pub reason: Option<String>,
    /// The charge, `ch_...`.
    pub charge: Option<String>,
    pub created_at: u64,
    /// `None` if no payment here is its charge's.
    pub payment: Option<OurPayment>,
}

/// A refund or dispute at Stripe that the backend lacks, or keeps with
/// another amount or status, as it may until its next sweep.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnkeptReversal {
    /// `re_...` or `du_...`
    pub id: String,
    /// As Stripe has them.
    pub amount_cents: i64,
    pub status: Option<String>,
    /// As the backend keeps them, if it does.
    pub kept_cents: Option<i64>,
    pub kept_status: Option<String>,
}

/// `POST /v1/admin/invites`: a new invite, which signups may use until it
/// is used up or revoked.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct InviteRequest {
    /// Who answers for the invite, an email address in practice: 1 to
    /// [`Self::MAX_OWNER_LEN`] characters, none of them a control character.
    pub owner: Option<String>,
    /// How many signups may use it: one if not given.
    #[serde(default)]
    pub uses: InviteUses,
    /// The months of the plan it comps each account its signups make, 1 to
    /// [`PlanRequest::MAX_MONTHS`]: none if not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub months: Option<u32>,
}

/// How many signups may use an invite.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InviteUses {
    /// This many more, at least one for a new invite.
    Count(u32),
    /// Any number, as a developer's standing invite on staging.
    NoLimit,
}

impl Default for InviteUses {
    fn default() -> Self {
        Self::Count(1)
    }
}

impl InviteRequest {
    pub const MAX_OWNER_LEN: usize = 254;
}

/// The new invite's code, which is shown only here.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct InviteResponse {
    pub code: String,
}

/// `GET /v1/admin/invites`: every invite, newest first.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InvitesResponse {
    pub invites: Vec<InviteRow>,
}

/// An invite, as an admin sees it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InviteRow {
    /// The SHA-256 of its code, in hex, by which it is revoked.
    pub id: String,
    pub owner: Option<String>,
    /// Unix seconds.
    pub created_at: u64,
    /// Unix seconds, if revoked.
    pub revoked_at: Option<u64>,
    /// When a signup last used it, in unix seconds.
    pub used_at: Option<u64>,
    /// How many more signups may use it.
    pub uses_left: InviteUses,
    /// The months of the plan it comps each account its signups make.
    #[serde(default)]
    pub months: Option<u32>,
    /// The accounts its signups made, oldest first.
    pub accounts: Vec<InviteSignup>,
}

/// An account an invite's signup made, and what it spent at first.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InviteSignup {
    pub account: AccountNumber,
    /// When it signed up, in unix seconds.
    pub created_at: u64,
    /// What its usage was charged in each week from `created_at` begun so
    /// far, up to [`Self::WEEKS`], in USD micro-dollars.
    #[serde(default)]
    pub weekly_spent_micro: Vec<u64>,
}

impl InviteSignup {
    /// The weeks from a sign-up whose usage is counted.
    pub const WEEKS: usize = 4;
}

/// An account an invite's signup made.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InvitedAccount {
    pub account: AccountNumber,
    /// When it signed up, in unix seconds.
    pub created_at: u64,
}

/// `GET /v1/admin/waitlist`: the addresses on the waiting list, longest
/// waiting first. A join not yet confirmed isn't on it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WaitlistResponse {
    pub entries: Vec<WaitlistEntry>,
}

/// An address on the waiting list.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WaitlistEntry {
    /// Normalized, as an account's.
    pub email: String,
    /// When the link that confirmed it was mailed, in unix seconds.
    pub joined_at: u64,
    /// When that link was opened, in unix seconds.
    pub confirmed_at: u64,
    pub invite: Option<WaitlistInvite>,
}

/// The invite mailed to an address on the waiting list.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WaitlistInvite {
    /// Unix seconds.
    pub invited_at: u64,
    /// As [`InviteRow::id`].
    pub id: String,
    /// The account its sign-up made, if one did.
    pub account: Option<InvitedAccount>,
}

/// `POST /v1/admin/waitlist/invite`: mails each address on the waiting list
/// an invite that one sign-up may use, whose owner is the address.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitlistInviteRequest {
    /// These addresses. One already invited is mailed nothing, unless
    /// `again`, which revokes its invite and mails another.
    Emails { emails: Vec<String>, again: bool },
    /// The `n` addresses not yet invited that have waited longest.
    Next { n: u32 },
}

/// What inviting each address did, in the order asked.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WaitlistInviteResponse {
    pub invited: Vec<WaitlistInvited>,
}

/// An address asked, and what inviting it did.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WaitlistInvited {
    pub email: String,
    pub outcome: WaitlistOutcome,
}

/// What inviting an address did.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WaitlistOutcome {
    /// A new invite is mailed to it.
    Mailed,
    /// It has an invite, and `again` wasn't asked.
    InvitedAlready,
    /// It isn't on the list: it never joined, left, or isn't confirmed.
    NotWaiting,
    /// The mail failed, so the new invite is revoked and the address is
    /// uninvited, for another ask to retry.
    MailFailed { why: String },
}

/// `POST /v1/admin/waitlist/remove`: takes `email` off the waiting list, or
/// forgets its join, at once. 404 `NotFound` if it joined neither. An invite
/// it was mailed still works.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WaitlistRemoveRequest {
    pub email: String,
}

// --- Connections --- //

/// The OAuth clients a home connects the user's mail, calendar and files
/// with, as the backend is configured; a provider without one isn't offered.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ConnectClients {
    pub google: Option<GoogleClient>,
    pub microsoft: Option<MicrosoftClient>,
    pub dropbox: Option<DropboxClient>,
}

/// Google's Web client. Every home is given its secret, so nothing rests on
/// it but PKCE.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct GoogleClient {
    pub client_id: String,
    pub client_secret: String,
}

/// Microsoft's public client, which has no secret.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MicrosoftClient {
    pub client_id: String,
}

/// Dropbox's public client, which has no secret.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DropboxClient {
    pub client_id: String,
}

/// `POST /v1/home/connect`: a flow, whose provider's redirect will name it
/// by `state`.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct HomeConnectRequest {
    pub home: HomeId,
    /// 32 random bytes, hex.
    pub state: String,
}

/// When a flow ends, in unix seconds.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HomeConnectResponse {
    pub expires_at: u64,
}

/// `?home=<id>&state=<hex>`: the flow whose return a home asks for. The
/// state is in the query, not the path, as request logs keep paths.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct HomeConnectQuery {
    pub home: HomeId,
    pub state: String,
}

/// `GET /v1/home/connect`: what the provider's redirect brought, tagged by
/// its `kind`. Each kind carries the redirect's `iss` (RFC 9207), if any,
/// which names the authorization server that sent it.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectReturn {
    /// Redeems nothing without the home's verifier.
    Code {
        code: String,
        // compat: Absent from backends before it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        iss: Option<String>,
    },
    /// The provider's OAuth `error`, and its `error_description`.
    Error {
        error: String,
        description: Option<String>,
        // compat: Absent from backends before it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        iss: Option<String>,
    },
    /// A kind this version doesn't know.
    #[serde(other)]
    Unknown,
}

/// `GET /v1/home/vault`: the home's vault as last written.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct VaultResponse {
    /// 0, with no vault, before the first write.
    pub version: u64,
    pub sealed: Option<SealedVault>,
}

/// `PUT /v1/home/vault`: the vault's next version, which `version` must
/// be, else [`BotErrorKind::Conflict`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PutVaultRequest {
    pub home: HomeId,
    pub version: u64,
    pub sealed: SealedVault,
}

/// A vault sealed under its home's vault key, base64 in JSON.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SealedVault(#[serde(with = "base64_or_bytes")] pub Vec<u8>);

// --- Relay --- //

/// `?home=<id>` on the relay's routes and the vault's.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HomeQuery {
    pub home: HomeId,
}

/// `?home=<id>&wait=true` on the relay's client end.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RelayClientQuery {
    pub home: HomeId,
    /// Whether a client of a home that isn't connected waits for it to
    /// join, as [`RELAY_WAITING`] says, rather than be refused at once.
    // compat: Absent from clients before the relay held them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wait: bool,
}

/// The text the relay's client end sends a client that asked to wait, once
/// it holds the client for a home that isn't connected. The client may
/// send its first messages meanwhile, which the relay keeps for the home.
/// The home's join serves the client as if it came after; else the wait's
/// end closes it with 409 `NotConnected`.
pub const RELAY_WAITING: &str = r#"{"waiting":true}"#;

/// The first message on a WebSocket that authenticates in band.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct TokenMessage {
    pub token: String,
    /// What opened the socket, as the [`HEADER`](crate::version::HEADER)
    /// header says of a request, which a browser can't set on a WebSocket.
    // compat: Absent from builds before numbered releases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<Software>,
}

/// A binary message on the relay's home end: which client connection, and
/// what happened on it. The relay numbers each client connection. A client's
/// end carries the data alone.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RelayMessage {
    pub conn: u32,
    pub event: RelayEvent,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RelayEvent {
    /// A client connected.
    Open,
    /// A binary message from or for the client.
    Data(Vec<u8>),
    /// The client or the home hung up.
    Close,
}

/// A relay message that isn't one.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[error("Malformed relay message")]
pub struct MalformedRelayMessage;

impl RelayMessage {
    /// The connection number (4 bytes, big-endian), a type byte (0 open,
    /// 1 data, 2 close), and for data the data.
    pub fn encode(&self) -> Vec<u8> {
        let (kind, data) = match &self.event {
            RelayEvent::Open => (0u8, &[][..]),
            RelayEvent::Data(data) => (1, data.as_slice()),
            RelayEvent::Close => (2, &[][..]),
        };
        [&self.conn.to_be_bytes()[..], &[kind], data].concat()
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, MalformedRelayMessage> {
        let (conn, rest) = bytes
            .split_first_chunk::<4>()
            .ok_or(MalformedRelayMessage)?;
        let (kind, data) = rest.split_first().ok_or(MalformedRelayMessage)?;
        let event = match (kind, data.is_empty()) {
            (0, true) => RelayEvent::Open,
            (1, _) => RelayEvent::Data(data.to_vec()),
            (2, true) => RelayEvent::Close,
            _ => return Err(MalformedRelayMessage),
        };
        Ok(Self {
            conn: u32::from_be_bytes(*conn),
            event,
        })
    }
}

// --- Errors --- //

/// The body of every error response, serialized as lexe-api's
/// `ErrorResponse` is, which depends on C bindings this crate can't take.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ErrorResponse {
    /// A [`BotErrorKind`].
    pub code: ErrorCode,
    pub msg: String,
    /// What the error names, for the kinds that name something.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<ErrorData>,
}

/// An [`ErrorResponse`]'s `data`. Each field is optional, so that what this
/// version doesn't know still parses.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ErrorData {
    /// With `PaymentPending`: the payment in flight, to read at
    /// `GET /v1/payments/{id}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payment_id: Option<i64>,
    /// With `AccountReset`: when the account was last reset, in unix
    /// seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_at: Option<u64>,
}

/// lexe-api's `ErrorCode`.
pub type ErrorCode = u16;

/// What failed, as an [`ErrorResponse`]'s code: lexe-api's common kinds,
/// then lexe.bot's own from 100.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
#[repr(u16)]
pub enum BotErrorKind {
    // --- Common --- //
    /// Unknown Reqwest client error
    UnknownReqwest = 1,
    /// Error building the HTTP request
    Building = 2,
    /// Error connecting to a remote HTTP service
    Connect = 3,
    /// Request timed out
    Timeout = 4,
    /// Error decoding/deserializing the HTTP response body
    Decode = 5,
    /// General server error
    Server = 6,
    /// Client provided a bad request that the server rejected
    Rejection = 7,
    /// Server is at capacity; retry later
    AtCapacity = 8,
    /// Client authentication failed
    ClientAuth = 9,
    /// The key's [`Scope`] doesn't cover the route.
    InsufficientScope = 10,
    /// Error
    General = 11,

    // --- lexe.bot --- //
    NotFound = 100,
    /// No token, or an expired one.
    Unauthorized = 101,
    /// The [`SignedRequest`] doesn't verify.
    BadSignedRequest = 102,
    RateLimited = 103,
    /// The account key already has an account.
    AccountExists = 104,
    /// The account or the password is wrong. The response doesn't say which.
    BadLogin = 105,
    /// A record or blob over its limit, or too many records.
    TooLong = 106,
    /// A blob's hash isn't its name.
    WrongHash = 107,
    /// The machine home's `lexebot` isn't connected.
    NotConnected = 108,
    /// The account has no credit left.
    NoCredit = 109,
    /// lexe.cloud refused or failed.
    Cloud = 110,
    /// Sign-up needs a valid invite code.
    InviteRequired = 111,
    /// The account's log, blobs or homes would exceed its quota.
    QuotaExceeded = 112,
    /// Another signup, or make, of this desktop is under way: wait and try
    /// again.
    SignupPending = 113,
    /// The plan has a card subscription, so it can't be paid for or comped
    /// another way until that ends.
    CardSubscription = 114,
    /// A charge of a wallet is in flight, which [`ErrorData::payment_id`]
    /// names: wait until it is paid or fails.
    PaymentPending = 115,
    /// The cloud home has no desktop, as its last was deleted:
    /// `PUT /v1/homes/{home}/desktop` makes another.
    NoComputer = 116,
    /// 3 invoices for top-ups are unpaid: pay one, or wait until one
    /// expires.
    InvoicesUnpaid = 117,
    /// The account was deleted, so its tokens, keys and sockets are refused
    /// for good: forget it and sign out.
    AccountDeleted = 118,
    /// The mailed code is wrong, or its flow expired or ended. A wrong code
    /// costs one of the flow's tries.
    BadCode = 119,
    /// Another account took the address since its code was mailed.
    EmailTaken = 120,
    /// A write conflicts with what the server has. Either its version isn't
    /// the next, as when it raced another, so read again, then retry; or it
    /// only adds what is there already.
    Conflict = 121,
    /// The program that asked, as its [`Software`] names it, is older than
    /// the backend takes: the user must update it. A client stops all it
    /// does until it is started again; `lexebot` runs nothing, and asks
    /// again each hour.
    UpdateRequired = 122,
    /// An append's epoch isn't the log's, as the account's data was reset
    /// since its writer read it: the writer must update to a release that
    /// knows how to go on.
    WrongEpoch = 123,
    /// The account was reset, by a link mailed to its address, since the
    /// key that asked was made: the key and its tokens are refused for
    /// good, and what the old password sealed is deleted.
    /// [`ErrorData::reset_at`] says when. A device ends its session and
    /// forgets the account's data and secrets, as for
    /// [`Self::AccountDeleted`], and says when it was reset; a home stops.
    AccountReset = 124,
    /// The mailed link is unknown, expired or used. The page says so, and
    /// that the sign-in page can mail another.
    LinkGone = 125,
    /// Nothing can renew the plan: it isn't active, or nothing is picked to
    /// pay for it, or what is picked can't pay. A checkout pays, or saves a
    /// card.
    NothingToResume = 126,
    /// A sign-up needs no invite, so there is no waiting list: sign up.
    SignupOpen = 127,
    /// No host has room for the cloud home, and lexe.cloud holds new hosts
    /// back, as it lately had no room for one: wake it again in a few
    /// minutes.
    NoHostCapacity = 128,
    /// A conditional append or purge named an `after` other than the
    /// log's last sequence number.
    LogMoved = 129,
    /// The deployment doesn't erase deleted chats yet, so it has no
    /// `POST /v1/log/purge`.
    NotEnabled = 130,
    // 131 is retired, as older clients read it as `UnknownHomeKey`.
    /// Apple renews the plan, so a card or a wallet can't renew it, or pay
    /// for its months, until its renewal is turned off at Apple.
    AppleRenews = 132,
    /// The account may have no trial of the free tier by the door it
    /// asked at; its `TrialStatus` names those it may.
    NoTrial = 133,
    /// The account has no active plan, and lexe.cloud has room left only
    /// for computers of accounts that have: wake it again in a few minutes,
    /// or start the plan.
    FreeHostsBusy = 134,
}

/// An empty body: `{}`.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Empty {}

impl ErrorResponse {
    pub fn new(kind: BotErrorKind, msg: impl Into<String>) -> Self {
        Self {
            code: kind.code(),
            msg: msg.into(),
            data: None,
        }
    }

    /// The kind, if this version knows the code.
    pub fn kind(&self) -> Option<BotErrorKind> {
        BotErrorKind::from_code(self.code)
    }
}

impl BotErrorKind {
    const ALL: [Self; 45] = [
        Self::UnknownReqwest,
        Self::Building,
        Self::Connect,
        Self::Timeout,
        Self::Decode,
        Self::Server,
        Self::Rejection,
        Self::AtCapacity,
        Self::ClientAuth,
        Self::InsufficientScope,
        Self::General,
        Self::NotFound,
        Self::Unauthorized,
        Self::BadSignedRequest,
        Self::RateLimited,
        Self::AccountExists,
        Self::BadLogin,
        Self::TooLong,
        Self::WrongHash,
        Self::NotConnected,
        Self::NoCredit,
        Self::Cloud,
        Self::InviteRequired,
        Self::QuotaExceeded,
        Self::SignupPending,
        Self::CardSubscription,
        Self::PaymentPending,
        Self::NoComputer,
        Self::InvoicesUnpaid,
        Self::AccountDeleted,
        Self::BadCode,
        Self::EmailTaken,
        Self::Conflict,
        Self::UpdateRequired,
        Self::WrongEpoch,
        Self::AccountReset,
        Self::LinkGone,
        Self::NothingToResume,
        Self::SignupOpen,
        Self::NoHostCapacity,
        Self::LogMoved,
        Self::NotEnabled,
        Self::AppleRenews,
        Self::NoTrial,
        Self::FreeHostsBusy,
    ];

    pub const fn code(self) -> ErrorCode {
        self as ErrorCode
    }

    pub fn from_code(code: ErrorCode) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

// --- Redacted Debug --- //

/// Redacts the payload, which a signup's or reset's auth secret is in.
impl fmt::Debug for SignedRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignedRequest")
            .field("pk", &self.pk)
            .field("sig", &self.sig)
            .finish_non_exhaustive()
    }
}

/// Redacts the reply and the note, which no log line carries.
impl fmt::Debug for ReportRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReportRequest")
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

/// Redacts the token.
impl fmt::Debug for LinkRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinkRequest").finish_non_exhaustive()
    }
}

/// Redacts the token and the secret.
impl fmt::Debug for ResetRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResetRequest")
            .field("pk", &self.pk)
            .field("issued_at", &self.issued_at)
            .field("agent_pk", &self.agent_pk)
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

/// Redacts the connection string, which spends from the wallet.
impl fmt::Debug for NwcPasteRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NwcPasteRequest")
            .field("wallet", &self.wallet)
            .field("replaces", &self.replaces)
            .finish_non_exhaustive()
    }
}

/// Redacts the token.
impl fmt::Debug for LiveStart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveStart")
            .field("after", &self.after)
            .field("client", &self.client)
            .finish_non_exhaustive()
    }
}

/// Redacts the flow, which redeems its code.
impl fmt::Debug for LoginCodeRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginCodeRequest")
            .field("email", &self.email)
            .field("auth_secret", &self.auth_secret)
            .finish_non_exhaustive()
    }
}

/// Redacts the invite, whose code signs an account up.
impl fmt::Debug for SignupRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignupRequest")
            .field("pk", &self.pk)
            .field("issued_at", &self.issued_at)
            .field("agent_pk", &self.agent_pk)
            .field("kdf", &self.kdf)
            .field("auth_secret", &self.auth_secret)
            .field("sealed_seed", &self.sealed_seed)
            .field("recovery", &self.recovery)
            .field("email", &self.email)
            .field("cloud", &self.cloud)
            .finish_non_exhaustive()
    }
}

/// Redacts the invite, as for [`SignupRequest`], and the flow, which
/// redeems its code.
impl fmt::Debug for SignupCodeRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignupCodeRequest")
            .field("email", &self.email)
            .finish_non_exhaustive()
    }
}

/// Redacts the flow, which redeems its code.
impl fmt::Debug for EmailRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EmailRequest")
            .field("email", &self.email)
            .finish_non_exhaustive()
    }
}

/// Redacts the flow, which redeems its code.
impl fmt::Debug for FlowResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FlowResponse").finish_non_exhaustive()
    }
}

/// Redacts the flow and the code.
impl fmt::Debug for MailedCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MailedCode").finish_non_exhaustive()
    }
}

/// Redacts the code.
impl fmt::Debug for InviteResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InviteResponse").finish_non_exhaustive()
    }
}

/// Redacts the token.
impl fmt::Debug for TokenMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenMessage")
            .field("client", &self.client)
            .finish_non_exhaustive()
    }
}

/// Redacts the secret.
impl fmt::Debug for GoogleClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GoogleClient")
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

/// Redacts the state, with which the provider's redirect delivers a code.
impl fmt::Debug for HomeConnectRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HomeConnectRequest")
            .field("home", &self.home)
            .finish_non_exhaustive()
    }
}

/// Redacts the state, as [`HomeConnectRequest`]'s `Debug` does.
impl fmt::Debug for HomeConnectQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HomeConnectQuery")
            .field("home", &self.home)
            .finish_non_exhaustive()
    }
}

/// Redacts the code.
impl fmt::Debug for ConnectReturn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Code { code: _, iss } => f
                .debug_struct("Code")
                .field("iss", iss)
                .finish_non_exhaustive(),
            Self::Error {
                error,
                description,
                iss,
            } => f
                .debug_struct("Error")
                .field("error", error)
                .field("description", description)
                .field("iss", iss)
                .finish(),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

/// Redacts the key.
impl fmt::Debug for Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Provider")
            .field("models", &self.models)
            .field("default_model", &self.default_model)
            .field("sees_images", &self.sees_images)
            .field("levels", &self.levels)
            .field("efforts", &self.efforts)
            .finish_non_exhaustive()
    }
}

/// Redacts the key.
impl fmt::Debug for OutsideKeyResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutsideKeyResponse")
            .field("models", &self.models)
            .field("provider", &self.provider)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use lexe_sha256::sha256;
    use secrecy::{ExposeSecret, Secret};
    use serde_json::json;

    use super::*;
    use crate::keys::{BotSeed, KdfAlg};

    const NOW: u64 = 1_700_000_000;

    fn key_pair() -> ed25519::KeyPair {
        BotSeed::new(Secret::new([0; 32])).derive_account_key_pair()
    }

    fn pk() -> ed25519::PublicKey {
        *key_pair().public_key()
    }

    fn auth(pk: ed25519::PublicKey, issued_at: u64) -> SignedPayload {
        SignedPayload::Auth(AuthRequest {
            pk,
            issued_at,
            lifetime_secs: 600,
        })
    }

    fn signup() -> SignupRequest {
        SignupRequest {
            pk: pk(),
            issued_at: NOW,
            agent_pk: ed25519::PublicKey::new([2; 32]),
            kdf: KdfParams {
                alg: KdfAlg::Argon2id,
                salt: [3; 16],
                m: 65536,
                t: 3,
                p: 1,
            },
            auth_secret: AuthSecret::new(Secret::new([4; 32])),
            sealed_seed: SealedSeed(vec![5; 3]),
            recovery: recovery(),
            email: None,
            cloud: None,
            invite: None,
        }
    }

    fn recovery() -> RecoveryPair {
        RecoveryPair {
            recovery_id: RecoveryId::new(Secret::new([6; 32])),
            sealed_seed: SealedSeed(vec![7; 3]),
        }
    }

    fn account() -> AccountNumber {
        AccountNumber::new(1_234_567_894).unwrap()
    }

    fn offer() -> Offer {
        Offer {
            plan_cents: 2_500,
            allowance_micro: 5_000_000,
            topup_min_cents: 1_000,
            topup_default_cents: 2_500,
            topup_max_cents: 100_000,
            plan_methods: vec![PayMethod::Card, PayMethod::Wallet],
            topup_methods: vec![
                PayMethod::Card,
                PayMethod::Wallet,
                PayMethod::Invoice,
            ],
            lexe_read_only: false,
            plan_free_months: 1,
            search_micro: Some(75_000),
            apple: None,
        }
    }

    fn offer_json() -> serde_json::Value {
        json!({
            "plan_cents": 2_500,
            "allowance_micro": 5_000_000,
            "topup_min_cents": 1_000,
            "topup_default_cents": 2_500,
            "topup_max_cents": 100_000,
            "plan_methods": ["card", "wallet"],
            "topup_methods": ["card", "wallet", "invoice"],
            "lexe_read_only": false,
            "plan_free_months": 1,
            "search_micro": 75_000,
            "apple": null,
        })
    }

    /// A plan paid for at Apple, lapsed while Apple retries its charge.
    fn apple_plan() -> PlanStatus {
        PlanStatus {
            name: "lexe.bot".to_owned(),
            paid_until: NOW,
            renews: true,
            renews_by: Some(PayMethod::Apple),
            state: PlanState::Lapsed,
            method: PayMethod::Apple,
            card_saved: false,
            allowance: None,
            comeback: None,
            breaks_at: Some(NOW + 3_888_000),
            due: None,
            apple: Some(AppleRenewal::Retrying),
        }
    }

    fn apple_offer() -> AppleOffer {
        AppleOffer {
            account_token: "5b6f3f0e-0c1f-4d5e-9a5f-3c1d2e4f6a7b".to_owned(),
            plan_product: "bot.lexe.plan.monthly".to_owned(),
            packs: vec![ApplePack {
                product: "bot.lexe.credit.10k".to_owned(),
                credit_micro: 10_000_000,
            }],
        }
    }

    fn mailed_code() -> MailedCode {
        MailedCode {
            flow: "flow".to_owned(),
            code: "1234-5678".to_owned(),
        }
    }

    fn assert_round_trips<T>(value: &T, json: serde_json::Value)
    where
        T: Serialize + for<'de> Deserialize<'de> + PartialEq + fmt::Debug,
    {
        assert_eq!(serde_json::to_value(value).unwrap(), json);
        assert_eq!(&serde_json::from_value::<T>(json).unwrap(), value);
    }

    /// Pins the signed bytes, which clients in other languages reproduce.
    /// Recomputed independently with Python's `cryptography`.
    #[test]
    fn signed_request_snapshot() {
        let req = SignedRequest::sign(&key_pair(), &auth(pk(), NOW));
        assert_eq!(
            req.payload,
            "{\"kind\":\"auth\",\
             \"pk\":\"761f1c1391ffe51656d2e0755c0492f1\
             152813c8aa005bfedc1fa7b4bd080e83\",\
             \"issued_at\":1700000000,\"lifetime_secs\":600}",
        );
        assert_eq!(
            req.sig.to_string(),
            "7ea0cda9d6bc642c63ec99de0ffbbff9a58337d5a0d92f776a7684c111002867\
             be5841e2fdf358e7df4b811cb599fd67c1e4221c3ec083f6e0a319ce92d23203",
        );

        let json = serde_json::to_value(&req).unwrap();
        assert_eq!(json["pk"], req.pk.to_string());
        assert_eq!(json["sig"], req.sig.to_string());
        assert_eq!(serde_json::from_value::<SignedRequest>(json).unwrap(), req);
    }

    #[test]
    fn signup_payload_json_snapshot() {
        let json = json!({
            "kind": "signup",
            "pk": pk().to_string(),
            "issued_at": NOW,
            "agent_pk": "02".repeat(32),
            "kdf": { "salt": "03".repeat(16), "m": 65536, "t": 3, "p": 1 },
            "auth_secret": "04".repeat(32),
            "sealed_seed": "050505",
            "recovery": {
                "recovery_id": "06".repeat(32),
                "sealed_seed": "070707",
            },
            "email": null,
            "cloud": null,
            "invite": null,
        });
        let payload = SignedPayload::Signup(signup());
        assert_eq!(serde_json::to_value(&payload).unwrap(), json);
        let parsed = serde_json::from_value::<SignedPayload>(json).unwrap();
        let SignedPayload::Signup(parsed) = parsed else {
            panic!("Not a signup");
        };
        assert_eq!(parsed.auth_secret.expose_secret(), &[4; 32]);
        assert_eq!(parsed.kdf, signup().kdf);

        let req = SignedRequest::sign(&key_pair(), &payload);
        assert!(matches!(req.verify(NOW), Ok(SignedPayload::Signup(_))));
        for secret in ["04".repeat(32), "06".repeat(32), "070707".to_owned()] {
            assert!(!format!("{payload:?}").contains(&secret));
            assert!(!format!("{req:?}").contains(&secret));
        }
        let invited = SignupRequest {
            invite: Some("K7QM-2XPA-9RTD-4HNC".to_owned()),
            ..signup()
        };
        assert!(!format!("{invited:?}").contains("K7QM"));
    }

    #[test]
    fn reset_payload_json_snapshot() {
        let signup = signup();
        let reset = ResetRequest {
            token: "secret".to_owned(),
            pk: signup.pk,
            issued_at: signup.issued_at,
            agent_pk: signup.agent_pk,
            kdf: signup.kdf,
            auth_secret: signup.auth_secret,
            sealed_seed: signup.sealed_seed,
            recovery: signup.recovery,
            cloud: None,
        };
        let json = json!({
            "kind": "reset",
            "token": "secret",
            "pk": pk().to_string(),
            "issued_at": NOW,
            "agent_pk": "02".repeat(32),
            "kdf": { "salt": "03".repeat(16), "m": 65536, "t": 3, "p": 1 },
            "auth_secret": "04".repeat(32),
            "sealed_seed": "050505",
            "recovery": {
                "recovery_id": "06".repeat(32),
                "sealed_seed": "070707",
            },
            "cloud": null,
        });
        let payload = SignedPayload::Reset(reset);
        assert_eq!(serde_json::to_value(&payload).unwrap(), json);
        let parsed = serde_json::from_value::<SignedPayload>(json).unwrap();
        let SignedPayload::Reset(parsed) = parsed else {
            panic!("Not a reset");
        };
        assert_eq!(parsed.token, "secret");
        assert_eq!(parsed.auth_secret.expose_secret(), &[4; 32]);

        let req = SignedRequest::sign(&key_pair(), &payload);
        assert!(matches!(req.verify(NOW), Ok(SignedPayload::Reset(_))));
        for secret in ["secret".to_owned(), "04".repeat(32), "06".repeat(32)] {
            assert!(!format!("{payload:?}").contains(&secret));
            assert!(!format!("{req:?}").contains(&secret));
        }

        // A sign-up's signature over the same JSON doesn't verify.
        let mut cross_kind = req;
        cross_kind.sig = key_pair().sign_raw(
            &[b"lexe.bot/signup/v1", cross_kind.payload.as_bytes()].concat(),
        );
        let err = cross_kind.verify(NOW).unwrap_err();
        assert_eq!(err, InvalidRequest::BadSignature);
    }

    #[test]
    fn verify_accepts_fresh_signed_payloads() {
        let req = SignedRequest::sign(&key_pair(), &auth(pk(), NOW));
        let skew = SignedRequest::MAX_CLOCK_SKEW_SECS;
        for now in [NOW, NOW + skew, NOW - skew] {
            assert!(matches!(req.verify(now), Ok(SignedPayload::Auth(_))));
        }

        // Clients may serialize however they like, e.g. in another field
        // order.
        let mut req = req;
        req.payload = format!(
            "{{\"lifetime_secs\":600,\"issued_at\":{NOW},\"kind\":\"auth\",\
             \"pk\":\"{}\"}}",
            req.pk,
        );
        req.sig =
            key_pair().sign_raw(&auth(pk(), NOW).signed_message(&req.payload));
        let Ok(SignedPayload::Auth(auth)) = req.verify(NOW) else {
            panic!("Doesn't verify");
        };
        assert_eq!(auth.pk, pk());
    }

    #[test]
    fn verify_rejects() {
        let req = SignedRequest::sign(&key_pair(), &auth(pk(), NOW));
        let skew = SignedRequest::MAX_CLOCK_SKEW_SECS;
        let err = |req: &SignedRequest| req.verify(NOW).unwrap_err();
        assert_eq!(
            req.verify(NOW + skew + 1).unwrap_err(),
            InvalidRequest::Stale,
        );
        assert_eq!(
            req.verify(NOW - skew - 1).unwrap_err(),
            InvalidRequest::Stale,
        );

        // Another signer, or a tampered payload.
        let mut other = req.clone();
        other.pk = ed25519::PublicKey::new([1; 32]);
        assert_eq!(err(&other), InvalidRequest::BadSignature);
        let mut tampered = req.clone();
        tampered.payload = tampered.payload.replace("600", "601");
        assert_eq!(err(&tampered), InvalidRequest::BadSignature);

        // A signature over the same JSON in another kind's domain, or in
        // lexe.cloud's.
        let mut cross_kind = req.clone();
        cross_kind.sig = key_pair().sign_raw(
            &[b"lexe.bot/signup/v1", req.payload.as_bytes()].concat(),
        );
        assert_eq!(err(&cross_kind), InvalidRequest::BadSignature);
        let mut cloud = req.clone();
        cloud.sig = key_pair().sign_raw(
            &[b"lexe.cloud/auth/v1", req.payload.as_bytes()].concat(),
        );
        assert_eq!(err(&cloud), InvalidRequest::BadSignature);

        // Signed by the account key, but naming another.
        let someone_else = auth(ed25519::PublicKey::new([1; 32]), NOW);
        let req = SignedRequest::sign(&key_pair(), &someone_else);
        assert_eq!(err(&req), InvalidRequest::SignerMismatch);

        let mut garbage = req;
        garbage.payload = "{\"kind\":\"logout\"}".to_owned();
        assert!(matches!(err(&garbage), InvalidRequest::Malformed(_)));
    }

    #[test]
    fn account_json_snapshots() {
        assert_round_trips(
            &LoginStartRequest::Account(account()),
            json!({ "account": 1_234_567_894 }),
        );
        assert_round_trips(
            &LoginStartRequest::Email("a@b.co".to_owned()),
            json!({ "email": "a@b.co" }),
        );
        let both = json!({ "account": 1_234_567_894, "email": "a@b.co" });
        assert!(serde_json::from_value::<LoginStartRequest>(both).is_err());
        let auth_secret = || AuthSecret::new(Secret::new([1; 32]));
        let login_code = LoginCodeRequest {
            email: "a@b.co".to_owned(),
            auth_secret: auth_secret(),
            flow: None,
        };
        let json = json!({ "email": "a@b.co", "auth_secret": "01".repeat(32) });
        assert_eq!(serde_json::to_value(&login_code).unwrap(), json);
        let again = LoginCodeRequest {
            flow: Some("flow".to_owned()),
            ..login_code
        };
        let json = json!({
            "email": "a@b.co",
            "auth_secret": "01".repeat(32),
            "flow": "flow",
        });
        assert_eq!(serde_json::to_value(&again).unwrap(), json);
        assert!(!format!("{again:?}").contains("flow"));

        // By number without a code, by email with one, and nothing else.
        let finish = LoginFinishRequest::Account {
            account: account(),
            auth_secret: auth_secret(),
        };
        let by_number =
            json!({ "account": 1_234_567_894, "auth_secret": "01".repeat(32) });
        assert_eq!(serde_json::to_value(&finish).unwrap(), by_number);
        let finish = LoginFinishRequest::Email {
            email: "a@b.co".to_owned(),
            auth_secret: auth_secret(),
            code: mailed_code(),
        };
        let mut by_email = json!({
            "email": "a@b.co",
            "auth_secret": "01".repeat(32),
            "code": { "flow": "flow", "code": "1234-5678" },
        });
        assert_eq!(serde_json::to_value(&finish).unwrap(), by_email);
        let parse = serde_json::from_value::<LoginFinishRequest>;
        assert!(matches!(
            parse(by_number.clone()),
            Ok(LoginFinishRequest::Account { .. })
        ));
        assert!(matches!(
            parse(by_email.clone()),
            Ok(LoginFinishRequest::Email { .. })
        ));
        // Fields of both, a code by number, and by email no code.
        let code = by_email["code"].clone();
        let mut both = by_email.clone();
        both["account"] = json!(1_234_567_894);
        assert!(parse(both).is_err());
        let mut by_number_with_code = by_number.clone();
        by_number_with_code["code"] = code;
        assert!(parse(by_number_with_code).is_err());
        by_email.as_object_mut().unwrap().remove("code");
        assert!(parse(by_email).is_err());

        // The pair's fields sit beside the auth secret.
        let set_recovery = SetRecoveryRequest {
            auth_secret: auth_secret(),
            recovery: recovery(),
        };
        let json = json!({
            "auth_secret": "01".repeat(32),
            "recovery_id": "06".repeat(32),
            "sealed_seed": "070707",
        });
        assert_eq!(serde_json::to_value(&set_recovery).unwrap(), json);
        let parsed = serde_json::from_value::<SetRecoveryRequest>(json);
        let parsed = parsed.unwrap().recovery;
        assert_eq!(parsed.recovery_id.expose_secret(), &[6; 32]);
        assert_eq!(parsed.sealed_seed, recovery().sealed_seed);
        let debug = format!("{set_recovery:?}");
        for secret in ["01", "06", "07"] {
            assert!(!debug.contains(&secret.repeat(3)), "{debug}");
        }
        let start = RecoverStartRequest {
            recovery_id: RecoveryId::new(Secret::new([6; 32])),
        };
        let json = json!({ "recovery_id": "06".repeat(32) });
        assert_eq!(serde_json::to_value(&start).unwrap(), json);
        // An id of 31 bytes isn't one.
        let short = json!({ "recovery_id": "06".repeat(31) });
        assert!(serde_json::from_value::<RecoverStartRequest>(short).is_err());

        let delete = DeleteAccountRequest {
            auth_secret: auth_secret(),
        };
        let json = json!({ "auth_secret": "01".repeat(32) });
        assert_eq!(serde_json::to_value(&delete).unwrap(), json);
        let finish = LoginFinishResponse {
            sealed_seed: SealedSeed(vec![1]),
            sign_in_generation: 2,
        };
        assert_round_trips(
            &finish,
            json!({ "sealed_seed": "01", "sign_in_generation": 2 }),
        );

        let auth = AuthResponse {
            token: "secret".to_owned(),
            expires_at: NOW,
            sign_in_generation: 2,
        };
        assert_round_trips(
            &auth,
            json!({
                "token": "secret",
                "expires_at": NOW,
                "sign_in_generation": 2,
            }),
        );
        assert!(!format!("{auth:?}").contains("secret"));

        // An older server's answers carry no generation, which reads as 0.
        let old = json!({ "sealed_seed": "01" });
        let old = serde_json::from_value::<LoginFinishResponse>(old).unwrap();
        assert_eq!(old.sign_in_generation, 0);
        let old = json!({ "token": "secret", "expires_at": NOW });
        let old = serde_json::from_value::<AuthResponse>(old).unwrap();
        assert_eq!(old.sign_in_generation, 0);
        let old = serde_json::from_value::<PasswordResponse>(json!({}));
        assert_eq!(old.unwrap().sign_in_generation, 0);
        assert_round_trips(
            &PasswordResponse {
                sign_in_generation: 3,
            },
            json!({ "sign_in_generation": 3 }),
        );

        // The proof sits beside the new password, tagged by its name, and
        // none is no request.
        let set_password = |proof| SetPasswordRequest {
            kdf: signup().kdf,
            auth_secret: AuthSecret::new(Secret::new([4; 32])),
            sealed_seed: SealedSeed(vec![5; 3]),
            proof,
        };
        let by_password =
            set_password(PasswordProof::AuthSecret(auth_secret()));
        let mut json = json!({
            "kdf": serde_json::to_value(signup().kdf).unwrap(),
            "auth_secret": "04".repeat(32),
            "sealed_seed": "050505",
            "proof": { "auth_secret": "01".repeat(32) },
        });
        assert_eq!(serde_json::to_value(&by_password).unwrap(), json);
        let by_code = set_password(PasswordProof::RecoveryId(RecoveryId::new(
            Secret::new([6; 32]),
        )));
        let by_code_json = json!({ "recovery_id": "06".repeat(32) });
        let value = serde_json::to_value(&by_code).unwrap();
        assert_eq!(value["proof"], by_code_json);
        for request in [by_password, by_code] {
            let debug = format!("{request:?}");
            for secret in ["01", "04", "06"] {
                assert!(!debug.contains(&secret.repeat(3)), "{debug}");
            }
        }
        json.as_object_mut().unwrap().remove("proof");
        assert!(serde_json::from_value::<SetPasswordRequest>(json).is_err());

        let home = HomeStatus {
            home: HomeId::from_array([1; 16]),
            kind: HomeKind::Cloud,
            name: "Cloud".to_owned(),
            connected: true,
            desktop: Some(DesktopState::Awake),
            without_computer: None,
            next_wake: None,
            alarm: Some(AlarmStatus {
                at: NOW,
                outcome: Some(AlarmOutcome::Retrying { at: NOW + 60 }),
            }),
            deleted: Some(DeletedDesktop {
                at: NOW - 60,
                replaced: true,
            }),
            has_key: false,
        };
        let home_json = json!({
            "home": "01".repeat(16),
            "kind": "cloud",
            "name": "Cloud",
            "connected": true,
            "desktop": "awake",
            "alarm": {
                "at": NOW,
                "outcome": { "kind": "retrying", "at": NOW + 60 },
            },
            "deleted": { "at": NOW - 60, "replaced": true },
            "has_key": false,
        });
        // A server that shows no alarms, or knows of no deleted desktops,
        // sends neither, and one before `has_key` sends no `has_key`.
        let mut without = home_json.clone();
        for field in ["alarm", "deleted", "has_key"] {
            without.as_object_mut().unwrap().remove(field);
        }
        let without = serde_json::from_value::<HomeStatus>(without).unwrap();
        assert_eq!((without.alarm, without.deleted), (None, None));
        assert!(!without.has_key);
        let account_json = json!({
            "account": 1_234_567_894,
            "email": "max@example.com",
            "email_refused": true,
            "no_recovery_code": true,
            "balance_micro": 5_000_000,
            "spendable_micro": 9_000_000,
            "plan": null,
            "free": {
                "daily_micro": 1_000_000,
                "used_micro": 250_000,
                "resets_at": NOW + 3_600,
                "paused": "sign_in",
                "trial": {
                    "state": "waiting",
                    "doors": [],
                    "micro": 2_500_000,
                },
            },
            "offer": offer_json(),
            "homes": [home_json.clone()],
            "wallet": null,
            "methods": { "card": null, "wallets": [], "plan": null, "topup": null },
            "connect": ["google", "microsoft"],
        });
        assert_round_trips(
            &Account {
                account: account(),
                email: Some("max@example.com".to_owned()),
                email_refused: true,
                no_recovery_code: true,
                balance_micro: 5_000_000,
                spendable_micro: 9_000_000,
                plan: None,
                free: Some(FreeStatus {
                    daily_micro: 1_000_000,
                    used_micro: 250_000,
                    resets_at: NOW + 3_600,
                    paused: Some(FreePause::SignIn),
                    trial: TrialStatus {
                        state: Some(TrialState::Waiting),
                        doors: Vec::new(),
                        micro: 2_500_000,
                    },
                }),
                offer: offer(),
                homes: vec![home.clone()],
                wallet: None,
                methods: PayMethods::default(),
                connect: vec![
                    ConnectionProvider::Google,
                    ConnectionProvider::Microsoft,
                ],
            },
            account_json.clone(),
        );
        // An older server's account, without `email_refused`,
        // `no_recovery_code`, `free`, `methods` or `connect`.
        let mut older = account_json;
        let fields = [
            "email_refused",
            "no_recovery_code",
            "free",
            "methods",
            "connect",
        ];
        for field in fields {
            older.as_object_mut().unwrap().remove(field);
        }
        let older = serde_json::from_value::<Account>(older).unwrap();
        assert!(!older.email_refused);
        assert!(!older.no_recovery_code);
        assert_eq!(older.methods, PayMethods::default());
        assert_eq!(older.connect, []);
        assert_round_trips(
            &HomesResponse { homes: vec![home] },
            json!({ "homes": [home_json] }),
        );
        assert_round_trips(
            &PutHomeRequest {
                kind: HomeKind::Machine,
                name: "Max's MacBook".to_owned(),
                new: false,
                pk: None,
            },
            json!({ "kind": "machine", "name": "Max's MacBook" }),
        );
        assert_round_trips(
            &PutHomeRequest {
                kind: HomeKind::Machine,
                name: "Max's MacBook".to_owned(),
                new: true,
                pk: None,
            },
            json!({ "kind": "machine", "name": "Max's MacBook", "new": true }),
        );
        assert_round_trips(
            &PutHomeRequest {
                kind: HomeKind::Machine,
                name: "Max's MacBook".to_owned(),
                new: true,
                pk: Some(ed25519::PublicKey::new([2; 32])),
            },
            json!({
                "kind": "machine",
                "name": "Max's MacBook",
                "new": true,
                "pk": "02".repeat(32),
            }),
        );
    }

    /// A client built now reads a home whose desktop is in a state a later
    /// lexe.cloud adds, and each state lexe.cloud has now by its own name.
    #[test]
    fn a_later_desktop_state_reads_as_unknown() {
        let home = json!({
            "home": "01".repeat(16),
            "kind": "cloud",
            "name": "Cloud",
            "connected": false,
            "desktop": "frozen",
        });
        let home = serde_json::from_value::<HomeStatus>(home).unwrap();
        assert_eq!(home.desktop, Some(DesktopState::Unknown));

        let states = [
            CloudDesktopState::ComingSoon,
            CloudDesktopState::Asleep,
            CloudDesktopState::Waking,
            CloudDesktopState::Awake,
            CloudDesktopState::Sleeping,
        ];
        for state in states {
            let json = serde_json::to_value(state).unwrap();
            let ours = serde_json::from_value::<DesktopState>(json.clone());
            assert_eq!(ours.unwrap(), DesktopState::from(state), "{json}");
        }
    }

    /// A cloud home awake without its computer, the server's pick, and a
    /// wake's placement of it, as JSON. A later server's pick reads as
    /// unknown, and a wake's query without the flag is a client's that
    /// can't start a home so.
    #[test]
    fn homes_without_computers_json_snapshots() {
        use lexe_cloud_core::ids::{HostId, ServiceOnlyId};

        let status = HomeStatus {
            home: HomeId::from_array([1; 16]),
            kind: HomeKind::Cloud,
            name: "Cloud".to_owned(),
            connected: true,
            desktop: Some(DesktopState::Asleep),
            without_computer: Some(DesktopState::Awake),
            next_wake: Some(NextWake::WithoutComputer),
            alarm: None,
            deleted: None,
            has_key: false,
        };
        let placement = ServiceOnlyPlacement {
            host_id: HostId::from_array([2; 16]),
            id: ServiceOnlyId::from_array([3; 16]),
        };
        let woken = WakeResponse {
            status,
            placed: None,
            placed_without_computer: Some(placement),
        };
        let placement =
            json!({ "host_id": "02".repeat(16), "id": "03".repeat(16) });
        let json = json!({
            "home": "01".repeat(16),
            "kind": "cloud",
            "name": "Cloud",
            "connected": true,
            "desktop": "asleep",
            "without_computer": "awake",
            "next_wake": "without_computer",
            "alarm": null,
            "deleted": null,
            "has_key": false,
            "placed_without_computer": placement,
        });
        assert_round_trips(&woken, json);

        let picks = [
            (NextWake::Computer, "computer"),
            (NextWake::WithoutComputer, "without_computer"),
            (NextWake::NoCredit, "no_credit"),
        ];
        for (pick, name) in picks {
            assert_eq!(serde_json::to_value(pick).unwrap(), json!(name));
        }
        let later = serde_json::from_value::<NextWake>(json!("queued"));
        assert_eq!(later.unwrap(), NextWake::Unknown);

        let query = serde_json::from_value::<WakeQuery>(json!({})).unwrap();
        assert!(!query.without_computer);
    }

    /// A busy report says whether a turn runs, which an older `lexebot`'s
    /// leaves out.
    #[test]
    fn busy_requests_json_snapshots() {
        let home = HomeId::from_array([1; 16]);
        let working = BusyRequest {
            home,
            working: Some(false),
        };
        let json = json!({ "home": "01".repeat(16), "working": false });
        assert_round_trips(&working, json);
        let older = BusyRequest {
            home,
            working: None,
        };
        assert_round_trips(&older, json!({ "home": "01".repeat(16) }));
    }

    /// A client from before the outside route reads a server's models as it
    /// did, without those outside a TEE, and a client now reads none from a
    /// server before it. An outside model that the server also lists as in
    /// an enclave counts as in one, and one the table lacks isn't offered.
    #[test]
    fn outside_models_meet_older_software() {
        /// [`ModelsResponse`] as clients before the outside route read it.
        #[derive(Debug, PartialEq, Deserialize)]
        struct Before {
            models: Vec<ModelInfo>,
            default: ModelId,
        }
        let price = json!({
            "input_micro": 2_321_000,
            "output_micro": 11_605_000,
            "cached_input_micro": null,
        });
        let outside = |id: &str| {
            json!({
                "id": id,
                "name": "A model",
                "list_price": price,
                "price": price,
            })
        };
        let tee = json!([
            { "id": "glm-5.3", "name": "GLM 5.3" },
            { "id": "openai/gpt-5.2", "name": "In an enclave" },
        ]);
        let older = json!({ "models": tee, "default": "glm-5.3" });
        let mut newer = older.clone();
        newer["outside"] = json!([
            outside("anthropic/claude-sonnet-5.5"),
            outside("openai/gpt-5.2"),
            outside("unknown/model"),
        ]);

        let read = serde_json::from_value::<ModelsResponse>(newer.clone());
        let read = read.unwrap();
        let offered = read.outside_models().map(|(info, _)| &info.id);
        let sonnet = ModelId::from("anthropic/claude-sonnet-5.5");
        assert_eq!(offered.collect::<Vec<_>>(), [&sonnet]);

        let before = serde_json::from_value::<Before>(newer).unwrap();
        assert_eq!(
            before,
            serde_json::from_value::<Before>(older.clone()).unwrap()
        );

        let read = serde_json::from_value::<ModelsResponse>(older).unwrap();
        assert_eq!(read.outside, []);
        let json = serde_json::to_value(&read).unwrap();
        assert!(json.get("outside").is_none());
    }

    /// The outside route's key, which its `Debug` redacts. A provider that
    /// this version doesn't know reads as none, as does none at all.
    #[test]
    fn outside_key_json_snapshots() {
        assert_round_trips(
            &OutsideKeyRequest {
                home: HomeId::from_array([1; 16]),
                input_tokens: 96_000,
                max_output_tokens: 32_768,
                model: ModelId::from("openai/gpt-5.2"),
            },
            json!({
                "home": "01".repeat(16),
                "input_tokens": 96_000,
                "max_output_tokens": 32_768,
                "model": "openai/gpt-5.2",
            }),
        );
        let given = OutsideKeyResponse {
            key: "sk-secret".to_owned(),
            models: vec![ModelId::from("openai/gpt-5.2")],
            provider: Some(OutsideProvider::TrustedRouter),
        };
        assert!(!format!("{given:?}").contains("sk-secret"));
        let json = json!({
            "key": "sk-secret",
            "models": ["openai/gpt-5.2"],
            "provider": "trustedrouter",
        });
        assert_round_trips(&given, json.clone());

        let unknown = OutsideKeyResponse {
            provider: None,
            ..given
        };
        for provider in [
            json!("another"),
            json!("https://example.com"),
            json!({ "url": "https://example.com" }),
            json!(null),
        ] {
            let mut json = json.clone();
            json["provider"] = provider;
            let read = serde_json::from_value::<OutsideKeyResponse>(json);
            assert_eq!(read.unwrap(), unknown);
        }
        let mut absent = json;
        absent.as_object_mut().unwrap().remove("provider");
        let read = serde_json::from_value::<OutsideKeyResponse>(absent);
        assert_eq!(read.unwrap(), unknown);
    }

    /// A client from before list prices reads models that carry them, and a
    /// client now reads a server's from before as having none.
    #[test]
    fn list_prices_meet_older_software() {
        /// [`ModelInfo`] as clients before list prices read it.
        #[derive(Deserialize)]
        struct Before {
            id: ModelId,
            name: String,
        }

        let priced = ModelInfo {
            id: ModelId::from("glm-5.3"),
            name: "GLM 5.3".to_owned(),
            list_price: Some(ModelPrice {
                input_micro: 1_800_000,
                output_micro: 5_750_000,
                cached_input_micro: Some(450_000),
            }),
            price: None,
            sees_images: false,
            efforts: Vec::new(),
            free: false,
            level: PrivacyLevel::Tee,
        };
        let priced = serde_json::to_value(&priced).unwrap();
        let before = serde_json::from_value::<Before>(priced).unwrap();
        assert_eq!(before.id, ModelId::from("glm-5.3"));
        assert_eq!(before.name, "GLM 5.3");

        let older = json!({ "id": "glm-5.3", "name": "GLM 5.3" });
        let older = serde_json::from_value::<ModelInfo>(older).unwrap();
        assert_eq!(older.list_price, None);
    }

    /// A response costs its uncached input, cached input and output, each
    /// at its price, to the pico-dollar: here at the price list's, 1.5 times
    /// DeepSeek V4.1 Flash's list price. Cached input is priced as input
    /// where the cache has no price of its own, and is never more than the
    /// input.
    #[test]
    fn prices_a_response_exactly() {
        let price = ModelPrice {
            input_micro: 900_000,
            output_micro: 2_175_000,
            cached_input_micro: Some(15_000),
        };
        let usage = |input_tokens, cached_tokens, output_tokens| Usage {
            input_tokens,
            output_tokens,
            cached_tokens,
        };

        // 3,000 uncached tokens at 0.9 micro-dollars, 27,000 cached at
        // 0.015, and 401 out at 2.175.
        let response = usage(30_000, 27_000, 401);
        let pico = 2_700_000_000 + 405_000_000 + 872_175_000;
        assert_eq!(price.cost_pico(&response), pico);

        let uncached = ModelPrice {
            cached_input_micro: None,
            ..price.clone()
        };
        let pico = 27_000_000_000 + 872_175_000;
        assert_eq!(uncached.cost_pico(&response), pico);

        let overcached = usage(1_000, 5_000, 0);
        assert_eq!(price.cost_pico(&overcached), 15_000_000);

        let dearest = ModelPrice {
            input_micro: u64::MAX,
            output_micro: u64::MAX,
            cached_input_micro: None,
        };
        let most = usage(u64::MAX, 0, u64::MAX);
        assert_eq!(dearest.cost_pico(&most), u128::MAX);
    }

    /// A client from before prices reads models and an offer that carry
    /// them, and a client now reads a server's from before as having none.
    #[test]
    fn prices_meet_older_software() {
        /// [`ModelInfo`] as clients before prices read it.
        #[derive(Deserialize)]
        struct ModelBefore {
            id: ModelId,
            list_price: Option<ModelPrice>,
            sees_images: bool,
        }
        /// [`Offer`] as clients before prices read it, in part.
        #[derive(Deserialize)]
        struct OfferBefore {
            topup_methods: Vec<PayMethod>,
            lexe_read_only: bool,
        }

        let list_price = ModelPrice {
            input_micro: 1_800_000,
            output_micro: 5_750_000,
            cached_input_micro: Some(450_000),
        };
        let priced = ModelInfo {
            id: ModelId::from("glm-5.3"),
            name: "GLM 5.3".to_owned(),
            list_price: Some(list_price.clone()),
            price: Some(ModelPrice {
                input_micro: 2_700_000,
                output_micro: 8_625_000,
                cached_input_micro: Some(675_000),
            }),
            sees_images: false,
            efforts: Vec::new(),
            free: false,
            level: PrivacyLevel::Tee,
        };
        let json = serde_json::to_value(&priced).unwrap();
        let before = serde_json::from_value::<ModelBefore>(json).unwrap();
        assert_eq!(before.id, priced.id);
        assert_eq!(before.list_price, Some(list_price));
        assert!(!before.sees_images);
        let json = serde_json::to_value(offer()).unwrap();
        let before = serde_json::from_value::<OfferBefore>(json).unwrap();
        assert_eq!(before.topup_methods, offer().topup_methods);
        assert!(!before.lexe_read_only);

        let older = json!({
            "id": "glm-5.3",
            "name": "GLM 5.3",
            "list_price": null,
            "sees_images": false,
        });
        let older = serde_json::from_value::<ModelInfo>(older).unwrap();
        assert_eq!(older.price, None);
        let mut older = offer_json();
        older.as_object_mut().unwrap().remove("search_micro");
        let older = serde_json::from_value::<Offer>(older).unwrap();
        assert_eq!(older.search_micro, None);
    }

    /// Software from before images reads which models see them, and
    /// software now reads that from software before as none: a client's
    /// models, and a home's provider.
    #[test]
    fn seen_images_meet_older_software() {
        /// [`ModelInfo`] as clients before images read it.
        #[derive(Deserialize)]
        struct ModelBefore {
            id: ModelId,
            list_price: Option<ModelPrice>,
        }
        /// [`Provider`] as homes before images read it.
        #[derive(Deserialize)]
        struct ProviderBefore {
            models: Vec<ModelId>,
            default_model: ModelId,
        }

        let model = ModelInfo {
            id: ModelId::from("kimi-k3-1-pro"),
            name: "Kimi K3.1 Pro".to_owned(),
            list_price: None,
            price: None,
            sees_images: true,
            efforts: Vec::new(),
            free: false,
            level: PrivacyLevel::Tee,
        };
        let json = serde_json::to_value(&model).unwrap();
        let before = serde_json::from_value::<ModelBefore>(json).unwrap();
        assert_eq!((before.id, before.list_price), (model.id, None));
        let older = json!({ "id": "glm-5-3", "name": "GLM 5.3" });
        let older = serde_json::from_value::<ModelInfo>(older).unwrap();
        assert!(!older.sees_images);
        // Nor, from before the free tier, which a free home is given.
        assert!(!older.free);

        let kimi = ModelId::from("kimi-k3-1-pro");
        let provider = Provider {
            key: "sk-secret".to_owned(),
            models: vec![ModelId::from("glm-5-3"), kimi.clone()],
            default_model: kimi.clone(),
            sees_images: vec![kimi.clone()],
            levels: BTreeMap::new(),
            efforts: BTreeMap::new(),
        };
        let json = serde_json::to_value(&provider).unwrap();
        assert_eq!(json["sees_images"], json!(["kimi-k3-1-pro"]));
        let before = serde_json::from_value::<ProviderBefore>(json).unwrap();
        assert_eq!(before.models, provider.models);
        assert_eq!(before.default_model, kimi);
        let older = json!({
            "key": "sk-secret",
            "models": ["glm-5-3"],
            "default_model": "glm-5-3",
        });
        let older = serde_json::from_value::<Provider>(older).unwrap();
        assert!(older.sees_images.is_empty());
    }

    /// Software from before levels reads a model's level and a home's
    /// provider, and software now reads a server's from before as TEE: a
    /// client's models, and a home's provider.
    #[test]
    fn levels_meet_older_software() {
        /// [`ModelInfo`] as clients before levels read it.
        #[derive(Deserialize)]
        struct ModelBefore {
            id: ModelId,
            sees_images: bool,
        }
        /// [`Provider`] as homes before levels read it.
        #[derive(Deserialize)]
        struct ProviderBefore {
            models: Vec<ModelId>,
            sees_images: Vec<ModelId>,
        }

        let model = ModelInfo {
            id: ModelId::from("kimi-k3-1-pro"),
            name: "Kimi K3.1 Pro".to_owned(),
            list_price: None,
            price: None,
            sees_images: true,
            efforts: Vec::new(),
            free: false,
            level: PrivacyLevel::Zdr,
        };
        let json = serde_json::to_value(&model).unwrap();
        assert_eq!(json["level"], json!("zdr"));
        let before = serde_json::from_value::<ModelBefore>(json).unwrap();
        assert_eq!((before.id, before.sees_images), (model.id, true));
        let older = json!({ "id": "glm-5-3", "name": "GLM 5.3" });
        let older = serde_json::from_value::<ModelInfo>(older).unwrap();
        assert_eq!(older.level, PrivacyLevel::Tee);

        let (glm, kimi) = (ModelId::from("glm-5-3"), ModelId::from("kimi-k3"));
        let provider = Provider {
            key: "sk-secret".to_owned(),
            models: vec![glm.clone(), kimi.clone()],
            default_model: glm.clone(),
            sees_images: vec![kimi.clone()],
            levels: BTreeMap::from([(kimi.clone(), PrivacyLevel::Zdr)]),
            efforts: BTreeMap::new(),
        };
        let json = serde_json::to_value(&provider).unwrap();
        assert_eq!(json["levels"], json!({ "kimi-k3": "zdr" }));
        let before = serde_json::from_value::<ProviderBefore>(json).unwrap();
        assert_eq!(before.models, provider.models);
        assert_eq!(before.sees_images, provider.sees_images);
        assert_eq!(provider.level(&kimi), PrivacyLevel::Zdr);
        assert_eq!(provider.level(&glm), PrivacyLevel::Tee);
        let older = json!({
            "key": "sk-secret",
            "models": ["glm-5-3"],
            "default_model": "glm-5-3",
        });
        let older = serde_json::from_value::<Provider>(older).unwrap();
        assert!(older.levels.is_empty());
        assert_eq!(older.level(&glm), PrivacyLevel::Tee);
        let none = serde_json::to_value(&older).unwrap();
        assert!(none.get("levels").is_none());
    }

    /// Software from before efforts reads a model's efforts and a home's
    /// provider, and software now reads that from a server before as none: a
    /// client's models, and a home's provider.
    #[test]
    fn efforts_meet_older_software() {
        /// [`ModelInfo`] as clients before efforts read it.
        #[derive(Deserialize)]
        struct ModelBefore {
            id: ModelId,
            level: PrivacyLevel,
        }
        /// [`Provider`] as homes before efforts read it.
        #[derive(Deserialize)]
        struct ProviderBefore {
            models: Vec<ModelId>,
            levels: BTreeMap<ModelId, PrivacyLevel>,
        }

        // Each list keeps the provider's order, not the alphabet's.
        let efforts = ["low", "high", "max"].map(Effort::from).to_vec();
        let model = ModelInfo {
            id: ModelId::from("glm-5-3"),
            name: "GLM 5.3".to_owned(),
            list_price: None,
            price: None,
            sees_images: false,
            efforts: efforts.clone(),
            free: false,
            level: PrivacyLevel::Tee,
        };
        let json = serde_json::to_value(&model).unwrap();
        assert_eq!(json["efforts"], json!(["low", "high", "max"]));
        let read = serde_json::from_value::<ModelInfo>(json.clone()).unwrap();
        assert_eq!(read, model);
        let before = serde_json::from_value::<ModelBefore>(json).unwrap();
        assert_eq!((before.id, before.level), (model.id, model.level));
        let older = json!({ "id": "glm-5-3", "name": "GLM 5.3" });
        let older = serde_json::from_value::<ModelInfo>(older).unwrap();
        assert!(older.efforts.is_empty());

        let (glm, llama) =
            (ModelId::from("glm-5-3"), ModelId::from("llama3-3-70b"));
        let provider = Provider {
            key: "sk-secret".to_owned(),
            models: vec![glm.clone(), llama],
            default_model: glm.clone(),
            sees_images: Vec::new(),
            levels: BTreeMap::from([(glm.clone(), PrivacyLevel::Tee)]),
            efforts: BTreeMap::from([(glm, efforts)]),
        };
        let json = serde_json::to_value(&provider).unwrap();
        assert_eq!(
            json["efforts"],
            json!({ "glm-5-3": ["low", "high", "max"] })
        );
        let read = serde_json::from_value::<Provider>(json.clone()).unwrap();
        assert!(read == provider);
        let before = serde_json::from_value::<ProviderBefore>(json).unwrap();
        assert_eq!(before.models, provider.models);
        assert_eq!(before.levels, provider.levels);
        let older = json!({
            "key": "sk-secret",
            "models": ["glm-5-3"],
            "default_model": "glm-5-3",
        });
        let older = serde_json::from_value::<Provider>(older).unwrap();
        assert!(older.efforts.is_empty());
        let none = serde_json::to_value(&older).unwrap();
        assert!(none.get("efforts").is_none());
    }

    /// A client from before wallets read alone reads one's standing as
    /// unknown, and a client now reads a server's offer from before as
    /// charging Lexe wallets.
    #[test]
    fn read_only_wallets_meet_older_software() {
        /// [`WalletStanding`] as clients before [`WalletStanding::ReadOnly`]
        /// read it.
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(tag = "state", rename_all = "snake_case")]
        enum Before {
            Ready,
            Retrying {
                problem: String,
                next_attempt_at: u64,
            },
            Revoked {
                problem: String,
            },
            Expired,
            #[serde(other)]
            Unknown,
        }

        let read_only = json!({ "state": "read_only" });
        let before = serde_json::from_value::<Before>(read_only).unwrap();
        assert_eq!(before, Before::Unknown);

        let mut older = offer_json();
        older.as_object_mut().unwrap().remove("lexe_read_only");
        let older = serde_json::from_value::<Offer>(older).unwrap();
        assert_eq!(older, offer());
    }

    /// A client reads a server's offer from before free months as offering
    /// none.
    #[test]
    fn an_older_offer_has_no_free_months() {
        let mut older = offer_json();
        older.as_object_mut().unwrap().remove("plan_free_months");
        let older = serde_json::from_value::<Offer>(older).unwrap();
        let none = Offer {
            plan_free_months: 0,
            ..offer()
        };
        assert_eq!(older, none);
    }

    /// A plan Apple pays for, Apple's offer, and the app's transactions.
    #[test]
    fn apple_json_snapshots() {
        let plan = apple_plan();
        assert_round_trips(
            &plan,
            json!({
                "name": "lexe.bot",
                "paid_until": NOW,
                "renews": true,
                "renews_by": "apple",
                "state": "lapsed",
                "method": "apple",
                "card_saved": false,
                "allowance": null,
                "comeback": null,
                "breaks_at": NOW + 3_888_000,
                "due": null,
                "apple": "retrying",
            }),
        );
        for (renewal, json) in [
            (AppleRenewal::Renews, json!("renews")),
            (AppleRenewal::Ends, json!("ends")),
        ] {
            assert_round_trips(&renewal, json);
        }
        let renewal = serde_json::from_value::<AppleRenewal>(json!("paused"));
        assert_eq!(renewal.unwrap(), AppleRenewal::Unknown);

        let offer = Offer {
            apple: Some(apple_offer()),
            ..offer()
        };
        let mut json = offer_json();
        json["apple"] = json!({
            "account_token": "5b6f3f0e-0c1f-4d5e-9a5f-3c1d2e4f6a7b",
            "plan_product": "bot.lexe.plan.monthly",
            "packs": [
                { "product": "bot.lexe.credit.10k", "credit_micro": 10_000_000 },
            ],
        });
        assert_round_trips(&offer, json);

        let request = AppleTransactionsRequest {
            transactions: vec!["eyJh.eyJi.c2ln".to_owned()],
        };
        let json = json!({ "transactions": ["eyJh.eyJi.c2ln"] });
        assert_round_trips(&request, json);
        let response = AppleTransactionsResponse {
            outcomes: vec![
                AppleOutcome::Credited,
                AppleOutcome::Already,
                AppleOutcome::OtherAccount,
                AppleOutcome::Sandbox,
                AppleOutcome::Refused,
                AppleOutcome::Unread,
            ],
        };
        let outcomes = [
            "credited",
            "already",
            "other_account",
            "sandbox",
            "refused",
            "unread",
        ];
        assert_round_trips(&response, json!({ "outcomes": outcomes }));
        let outcome = serde_json::from_value::<AppleOutcome>(json!("held"));
        assert_eq!(outcome.unwrap(), AppleOutcome::Unknown);
    }

    /// Clients before Apple read a plan Apple pays for, and an offer that
    /// sells through Apple, with `apple` as a way to pay they don't know;
    /// and clients now read nothing of Apple's from a server before it.
    #[test]
    fn apple_meets_older_software() {
        /// [`PayMethod`] as clients before Apple read it.
        #[derive(Debug, Eq, PartialEq, Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum PayMethodBefore {
            Card,
            Comp,
            Dev,
            Invoice,
            Wallet,
            #[serde(other)]
            Unknown,
        }
        /// [`PlanStatus`] as clients before Apple read it, in part.
        #[derive(Deserialize)]
        struct PlanBefore {
            renews: bool,
            renews_by: Option<PayMethodBefore>,
            state: PlanState,
            method: PayMethodBefore,
            comeback: Option<Comeback>,
            due: Option<PlanDue>,
        }
        /// [`Offer`] as clients before Apple read it, in part.
        #[derive(Deserialize)]
        struct OfferBefore {
            plan_cents: i64,
            plan_methods: Vec<PayMethodBefore>,
        }

        let plan = apple_plan();
        let json = serde_json::to_value(&plan).unwrap();
        let before = serde_json::from_value::<PlanBefore>(json).unwrap();
        assert!(before.renews);
        assert_eq!(before.renews_by, Some(PayMethodBefore::Unknown));
        assert_eq!(before.state, PlanState::Lapsed);
        assert_eq!(before.method, PayMethodBefore::Unknown);
        assert_eq!((before.comeback, before.due), (None, None));
        let offer = Offer {
            apple: Some(apple_offer()),
            ..offer()
        };
        let json = serde_json::to_value(&offer).unwrap();
        let before = serde_json::from_value::<OfferBefore>(json).unwrap();
        assert_eq!(before.plan_cents, offer.plan_cents);
        let methods = [PayMethodBefore::Card, PayMethodBefore::Wallet];
        assert_eq!(before.plan_methods, methods);

        let mut older = serde_json::to_value(&plan).unwrap();
        older.as_object_mut().unwrap().remove("apple");
        let older = serde_json::from_value::<PlanStatus>(older).unwrap();
        assert_eq!(older.apple, None);
        let mut older = offer_json();
        older.as_object_mut().unwrap().remove("apple");
        let older = serde_json::from_value::<Offer>(older).unwrap();
        assert_eq!(older.apple, None);
    }

    #[test]
    fn mailed_code_json_snapshots() {
        let signup = SignupCodeRequest {
            email: "a@b.co".to_owned(),
            invite: Some("invite".to_owned()),
            flow: None,
        };
        assert_round_trips(
            &signup,
            json!({ "email": "a@b.co", "invite": "invite" }),
        );
        // Another code, in an earlier answer's flow.
        let again = SignupCodeRequest {
            flow: Some("flow".to_owned()),
            ..signup
        };
        assert_round_trips(
            &again,
            json!({ "email": "a@b.co", "invite": "invite", "flow": "flow" }),
        );
        let debug = format!("{again:?}");
        assert!(!debug.contains("flow") && !debug.contains("invite"));
        let email = EmailRequest {
            email: "a@b.co".to_owned(),
            flow: None,
        };
        assert_round_trips(&email, json!({ "email": "a@b.co" }));
        let again = EmailRequest {
            flow: Some("flow".to_owned()),
            ..email
        };
        assert_round_trips(
            &again,
            json!({ "email": "a@b.co", "flow": "flow" }),
        );
        assert!(!format!("{again:?}").contains("flow"));
        let flow = FlowResponse {
            flow: "flow".to_owned(),
            mail_kept: true,
        };
        assert_round_trips(&flow, json!({ "flow": "flow", "mail_kept": true }));
        assert_eq!(format!("{flow:?}"), "FlowResponse { .. }");
        let old =
            serde_json::from_value::<FlowResponse>(json!({ "flow": "f" }));
        assert!(!old.unwrap().mail_kept);
        // A sign-up's flow, which an older client reads as any flow.
        let signup = SignupCodeResponse {
            mailed: flow,
            invite_months: 1,
        };
        let signup_json =
            json!({ "flow": "flow", "mail_kept": true, "invite_months": 1 });
        assert_round_trips(&signup, signup_json.clone());
        let read = serde_json::from_value::<FlowResponse>(signup_json);
        assert_eq!(read.unwrap(), signup.mailed);
        let old = json!({ "flow": "f", "mail_kept": false });
        let old = serde_json::from_value::<SignupCodeResponse>(old);
        assert_eq!(old.unwrap().invite_months, 0);
        let code = mailed_code();
        assert_round_trips(
            &code,
            json!({ "flow": "flow", "code": "1234-5678" }),
        );
        assert_eq!(format!("{code:?}"), "MailedCode { .. }");

        let auth_secret = || AuthSecret::new(Secret::new([1; 32]));
        let set = SetEmailRequest {
            auth_secret: auth_secret(),
            code,
        };
        let json = json!({
            "auth_secret": "01".repeat(32),
            "code": { "flow": "flow", "code": "1234-5678" },
        });
        assert_eq!(serde_json::to_value(&set).unwrap(), json);
        assert!(!format!("{set:?}").contains("1234"));
        let remove = RemoveEmailRequest {
            auth_secret: auth_secret(),
        };
        let json = json!({ "auth_secret": "01".repeat(32) });
        assert_eq!(serde_json::to_value(&remove).unwrap(), json);
    }

    #[test]
    fn reset_json_snapshots() {
        assert_round_trips(
            &ResetStartRequest {
                email: "a@b.co".to_owned(),
            },
            json!({ "email": "a@b.co" }),
        );
        let link = LinkRequest {
            token: "secret".to_owned(),
        };
        assert_round_trips(&link, json!({ "token": "secret" }));
        assert_eq!(format!("{link:?}"), "LinkRequest { .. }");
        assert_round_trips(
            &ResetResponse {
                account: account(),
                epoch: 1,
                reset_at: NOW,
            },
            json!({ "account": 1_234_567_894_u64, "epoch": 1, "reset_at": NOW }),
        );
        assert_round_trips(
            &LinkResponse {
                purpose: LinkPurpose::Reset,
                account: account(),
                expires_at: NOW,
                renewal: None,
            },
            json!({
                "purpose": "reset",
                "account": 1_234_567_894_u64,
                "expires_at": NOW,
                "renewal": null,
            }),
        );
        assert_round_trips(
            &LinkResponse {
                purpose: LinkPurpose::StopRenewal,
                account: account(),
                expires_at: NOW,
                renewal: Some(Renewal {
                    renews: true,
                    paid_until: Some(NOW),
                }),
            },
            json!({
                "purpose": "stop_renewal",
                "account": 1_234_567_894_u64,
                "expires_at": NOW,
                "renewal": { "renews": true, "paid_until": NOW },
            }),
        );
    }

    /// A report's JSON, and its Debug, which shows neither the reply nor the
    /// note.
    #[test]
    fn report_json_snapshot() {
        let report = ReportRequest {
            model: ModelId::from("glm-5.3"),
            reply: "Sail at noon.".to_owned(),
            note: "Wrong tide".to_owned(),
        };
        assert_round_trips(
            &report,
            json!({
                "model": "glm-5.3",
                "reply": "Sail at noon.",
                "note": "Wrong tide",
            }),
        );
        let shown = r#"ReportRequest { model: ModelId("glm-5.3"), .. }"#;
        assert_eq!(format!("{report:?}"), shown);
    }

    #[test]
    fn log_json_snapshots() {
        assert_round_trips(
            &AppendRequest {
                epoch: 1,
                records: vec![
                    SealedRecord(vec![0, 1, 2]),
                    SealedRecord(vec![]),
                ],
            },
            json!({ "epoch": 1, "records": ["AAEC", ""] }),
        );
        assert_round_trips(
            &AppendIfRequest {
                epoch: 1,
                after: 6,
                records: vec![SealedRecord(vec![0, 1, 2])],
            },
            json!({ "epoch": 1, "after": 6, "records": ["AAEC"] }),
        );
        assert_round_trips(
            &AppendResponse { first_seq: 7 },
            json!({ "first_seq": 7 }),
        );
        assert_round_trips(
            &ReadResponse {
                epoch: 1,
                records: vec![LogEntry {
                    seq: 7,
                    at: NOW,
                    data: SealedRecord(vec![0xff]),
                }],
                latest: 9,
                erases: false,
                erases_entries: false,
            },
            json!({
                "epoch": 1,
                "records": [{ "seq": 7, "at": NOW, "data": "/w==" }],
                "latest": 9,
            }),
        );
        assert_round_trips(
            &ReadResponse {
                epoch: 1,
                records: vec![],
                latest: 9,
                erases: true,
                erases_entries: false,
            },
            json!({ "epoch": 1, "records": [], "latest": 9, "erases": true }),
        );
        assert_round_trips(
            &ReadResponse {
                epoch: 1,
                records: vec![],
                latest: 9,
                erases: true,
                erases_entries: true,
            },
            json!({
                "epoch": 1,
                "records": [],
                "latest": 9,
                "erases": true,
                "erases_entries": true,
            }),
        );
        assert_round_trips(
            &LiveEpoch {
                epoch: 1,
                erases: true,
                erases_entries: false,
            },
            json!({ "epoch": 1, "erases": true }),
        );
        assert_round_trips(
            &LiveEpoch {
                epoch: 1,
                erases: true,
                erases_entries: true,
            },
            json!({ "epoch": 1, "erases": true, "erases_entries": true }),
        );
        assert_round_trips(
            &PurgeRequest {
                epoch: 1,
                after: 9,
                purge: SealedRecord(vec![0xff]),
                husks: vec![SealedHusk {
                    seq: 7,
                    data: SealedRecord(vec![0, 1, 2]),
                }],
                blobs: vec![BlobHash::from_array([0xcd; 32])],
            },
            json!({
                "epoch": 1,
                "after": 9,
                "purge": "/w==",
                "husks": [{ "seq": 7, "data": "AAEC" }],
                "blobs": ["cd".repeat(32)],
            }),
        );
        assert_round_trips(&PurgeResponse { seq: 10 }, json!({ "seq": 10 }));
        assert_round_trips(
            &ReadQuery {
                after: 0,
                limit: 100,
            },
            json!({ "after": 0, "limit": 100 }),
        );
        let live = LiveStart {
            token: "secret".to_owned(),
            after: 3,
            client: Some("web/0.1.0 (web)".parse().unwrap()),
        };
        assert_round_trips(
            &live,
            json!({ "token": "secret", "after": 3, "client": "web/0.1.0 (web)" }),
        );
        assert!(!format!("{live:?}").contains("secret"));
    }

    /// What a later server may send on the live log: an entry with a field
    /// this version doesn't know is an entry, a keepalive or the epoch is one
    /// however it is written, and any other object is a control message to
    /// skip. What isn't an object, or is an entry or an epoch that doesn't
    /// parse, is broken.
    #[test]
    fn a_later_servers_live_messages_are_read() {
        let read = |json: Value| LiveMessage::read(json.to_string().as_bytes());
        let entry = json!({ "seq": 7, "at": NOW, "data": "/w==", "shard": 2 });
        let expected = LogEntry {
            seq: 7,
            at: NOW,
            data: SealedRecord(vec![0xff]),
        };
        assert_eq!(read(entry).unwrap(), LiveMessage::Entry(expected));

        let spaced = r#"{ "keepalive" : true }"#;
        let spaced = LiveMessage::read(spaced.as_bytes()).unwrap();
        assert_eq!(spaced, LiveMessage::Keepalive);
        let keepalive = json!({ "keepalive": true, "every": 30 });
        assert_eq!(read(keepalive).unwrap(), LiveMessage::Keepalive);
        let epoch = |epoch, erases, erases_entries| {
            LiveMessage::Epoch(LiveEpoch {
                epoch,
                erases,
                erases_entries,
            })
        };
        assert_eq!(
            read(json!({ "epoch": 1 })).unwrap(),
            epoch(1, false, false)
        );
        let since = json!({ "epoch": 0, "since": NOW });
        assert_eq!(read(since).unwrap(), epoch(0, false, false));
        let erases = json!({ "epoch": 2, "erases": true });
        assert_eq!(read(erases).unwrap(), epoch(2, true, false));
        let entries =
            json!({ "epoch": 2, "erases": true, "erases_entries": true });
        assert_eq!(read(entries).unwrap(), epoch(2, true, true));
        let controls = [
            json!({ "notice": { "kind": "purge", "before": 9 } }),
            json!({ "keepalive": false }),
            json!({}),
        ];
        for control in controls {
            assert_eq!(read(control).unwrap(), LiveMessage::Unknown);
        }

        let broken = [
            json!([]),
            json!("keepalive"),
            json!(7),
            json!({ "seq": 7 }),
            json!({ "epoch": -1 }),
            json!({ "epoch": 1, "erases": "yes" }),
        ];
        for broken in broken {
            assert!(read(broken.clone()).is_err(), "{broken}");
        }
        assert!(LiveMessage::read(b"not json").is_err());
    }

    /// A socket's first message names its client, if the client says, and
    /// what a later client says beside it parses.
    #[test]
    fn first_messages_name_their_client_if_it_says() {
        let older = json!({ "token": "t", "after": 3 });
        let live = serde_json::from_value::<LiveStart>(older).unwrap();
        assert_eq!(live.client, None);
        let newer = json!({
            "token": "t",
            "after": 3,
            "client": "web/9.0.0 (web)",
            "later": true,
        });
        let live = serde_json::from_value::<LiveStart>(newer).unwrap();
        assert_eq!(live.client.unwrap().to_string(), "web/9.0.0 (web)");

        let older = json!({ "token": "t" });
        let token = serde_json::from_value::<TokenMessage>(older).unwrap();
        assert_eq!(token.client, None);
        let newer = json!({
            "token": "t",
            "client": "lexebot/9.0.0 (linux)",
            "later": { "x": 1 },
        });
        let token = serde_json::from_value::<TokenMessage>(newer).unwrap();
        let client = token.client.unwrap();
        assert_eq!(client.to_string(), "lexebot/9.0.0 (linux)");
    }

    #[test]
    fn home_json_snapshots() {
        let home = HomeId::from_array([1; 16]);
        assert_round_trips(
            &HomeStartRequest { home },
            json!({ "home": "01".repeat(16) }),
        );
        let provider = Provider {
            key: "sk-secret".to_owned(),
            models: vec![ModelId::from("glm-5.3")],
            default_model: ModelId::from("glm-5.3"),
            sees_images: Vec::new(),
            levels: BTreeMap::new(),
            efforts: BTreeMap::new(),
        };
        assert!(!format!("{provider:?}").contains("sk-secret"));
        // A machine home's config, without `connect_url` or a version, is as
        // it was before they existed.
        let config = HomeConfig {
            config_version: 0,
            backend_url: "https://app.lexe.bot".to_owned(),
            provider_url: Some("http://127.0.0.1:8080/v1".to_owned()),
            home,
            account: account(),
            account_pk: pk(),
            connect_url: None,
        };
        let config_json = json!({
            "backend_url": "https://app.lexe.bot",
            "provider_url": "http://127.0.0.1:8080/v1",
            "home": "01".repeat(16),
            "account": 1_234_567_894,
            "account_pk": pk().to_string(),
        });
        assert_round_trips(&config, config_json.clone());
        // A cloud home's names no provider.
        let mut versioned = config_json.clone();
        versioned["config_version"] = json!(HomeConfig::VERSION);
        versioned.as_object_mut().unwrap().remove("provider_url");
        assert_round_trips(
            &HomeConfig {
                config_version: HomeConfig::VERSION,
                provider_url: None,
                ..config.clone()
            },
            versioned,
        );
        let mut dev_json = config_json;
        dev_json["connect_url"] =
            json!("http://localhost:8080/v1/fake/connect");
        assert_round_trips(
            &HomeConfig {
                connect_url: Some(
                    "http://localhost:8080/v1/fake/connect".to_owned(),
                ),
                ..config
            },
            dev_json,
        );
        let connect = ConnectClients {
            google: Some(GoogleClient {
                client_id: "123.apps.googleusercontent.com".to_owned(),
                client_secret: "GOCSPX-secret".to_owned(),
            }),
            microsoft: None,
            dropbox: Some(DropboxClient {
                client_id: "dbx-id".to_owned(),
            }),
        };
        assert!(!format!("{connect:?}").contains("GOCSPX-secret"));
        let start = HomeStartResponse {
            provider,
            alarm: Some(NOW),
            connect,
            bots: true,
        };
        let provider_json = json!({
            "key": "sk-secret",
            "models": ["glm-5.3"],
            "default_model": "glm-5.3",
        });
        assert_round_trips(
            &start,
            json!({
                "provider": provider_json,
                "alarm": NOW,
                "connect": {
                    "google": {
                        "client_id": "123.apps.googleusercontent.com",
                        "client_secret": "GOCSPX-secret",
                    },
                    "microsoft": null,
                    "dropbox": { "client_id": "dbx-id" },
                },
                "bots": true,
            }),
        );
        // From a backend before connections and bots.
        let older = json!({ "provider": provider_json, "alarm": null });
        let older = serde_json::from_value::<HomeStartResponse>(older).unwrap();
        assert_eq!(older.connect, ConnectClients::default());
        assert!(!older.bots);
        // From a backend before Dropbox, and from one with a provider this
        // version doesn't know.
        let clients = json!({ "google": null, "microsoft": null });
        let clients = serde_json::from_value::<ConnectClients>(clients);
        assert_eq!(clients.unwrap(), ConnectClients::default());
        let later = json!({ "dropbox": null, "box": { "client_id": "box" } });
        let later = serde_json::from_value::<ConnectClients>(later);
        assert_eq!(later.unwrap(), ConnectClients::default());
        let microsoft = MicrosoftClient {
            client_id: "00000000-0000-0000-0000-000000000000".to_owned(),
        };
        assert_round_trips(
            &microsoft,
            json!({ "client_id": "00000000-0000-0000-0000-000000000000" }),
        );
        assert_round_trips(
            &ModelsResponse {
                models: vec![ModelInfo {
                    id: ModelId::from("glm-5.3"),
                    name: "GLM 5.3".to_owned(),
                    list_price: Some(ModelPrice {
                        input_micro: 1_800_000,
                        output_micro: 5_750_000,
                        cached_input_micro: None,
                    }),
                    price: Some(ModelPrice {
                        input_micro: 2_700_000,
                        output_micro: 8_625_000,
                        cached_input_micro: None,
                    }),
                    sees_images: false,
                    efforts: ["low", "high"].map(Effort::from).to_vec(),
                    free: false,
                    level: PrivacyLevel::Tee,
                }],
                default: ModelId::from("glm-5.3"),
                outside: Vec::new(),
            },
            json!({
                "models": [{
                    "id": "glm-5.3",
                    "name": "GLM 5.3",
                    "list_price": {
                        "input_micro": 1_800_000,
                        "output_micro": 5_750_000,
                        "cached_input_micro": null,
                    },
                    "price": {
                        "input_micro": 2_700_000,
                        "output_micro": 8_625_000,
                        "cached_input_micro": null,
                    },
                    "sees_images": false,
                    "efforts": ["low", "high"],
                    "free": false,
                    "level": "tee",
                }],
                "default": "glm-5.3",
            }),
        );
        assert_round_trips(
            &AlarmRequest { home, at: None },
            json!({ "home": "01".repeat(16), "at": null }),
        );
        let usage = Usage {
            input_tokens: 10,
            output_tokens: 2,
            cached_tokens: 8,
        };
        assert_round_trips(
            &UsageReport {
                home,
                models: BTreeMap::from([(ModelId::from("glm-5.3"), usage)]),
            },
            json!({
                "home": "01".repeat(16),
                "models": {
                    "glm-5.3": {
                        "input_tokens": 10,
                        "output_tokens": 2,
                        "cached_tokens": 8,
                    },
                },
            }),
        );
        assert_round_trips(
            &SlowRequest {
                home,
                model: ModelId::from("glm-5.3"),
                attempt: 2,
                headers_ms: Some(212),
                first_byte_ms: Some(230),
                waited_ms: 300_000,
                end: RequestEnd::Timeout,
                dropped: 1,
            },
            json!({
                "home": "01".repeat(16),
                "model": "glm-5.3",
                "attempt": 2,
                "headers_ms": 212,
                "first_byte_ms": 230,
                "waited_ms": 300000,
                "end": "timeout",
                "dropped": 1,
            }),
        );
        let end = serde_json::from_value::<RequestEnd>(json!("overloaded"));
        assert_eq!(end.unwrap(), RequestEnd::Unknown);
        assert_round_trips(
            &HomeQuery { home },
            json!({ "home": "01".repeat(16) }),
        );
        assert_round_trips(
            &CloudSponsorResponse {
                sponsor_pk: UserPk::from_array([7; 32]),
            },
            json!({ "sponsor_pk": "07".repeat(32) }),
        );
        let token = TokenMessage {
            token: "secret".to_owned(),
            client: None,
        };
        assert_round_trips(&token, json!({ "token": "secret" }));
        assert!(!format!("{token:?}").contains("secret"));
        assert_eq!(serde_json::to_value(Scope::Agent).unwrap(), json!("agent"));
    }

    /// Pins a cloud home's config as a deposit digests it, the way the
    /// client goes: to the service's config value, then its JSON.
    /// Recomputed independently with Python's `json` and `hashlib`.
    ///
    /// A failure means that every home's deposit is made again, and that
    /// builds which disagree re-deposit in turn for ever. So never update
    /// these bytes without raising [`HomeConfig::VERSION`].
    #[test]
    fn home_config_digest_snapshot() {
        let config = HomeConfig {
            config_version: HomeConfig::VERSION,
            backend_url: "https://app.lexe.bot".to_owned(),
            provider_url: None,
            home: HomeId::from_array([1; 16]),
            account: account(),
            account_pk: pk(),
            connect_url: None,
        };
        let dev = HomeConfig {
            connect_url: Some(
                "https://app.lexe.bot/v1/fake/connect".to_owned(),
            ),
            ..config.clone()
        };
        let digested = |config: &HomeConfig| {
            let bytes = serde_json::to_vec(&config.service_config()).unwrap();
            let digest = sha256::digest(&bytes).to_string();
            (String::from_utf8(bytes).unwrap(), digest)
        };

        let (json, digest) = digested(&config);
        assert_eq!(
            json,
            "{\"config_version\":2,\
             \"backend_url\":\"https://app.lexe.bot\",\
             \"home\":\"01010101010101010101010101010101\",\
             \"account\":1234567894,\
             \"account_pk\":\"761f1c1391ffe51656d2e0755c0492f1\
             152813c8aa005bfedc1fa7b4bd080e83\"}",
        );
        assert_eq!(
            digest,
            "6e246b2bd44ab0cb99c6e8e00e345d9594dc8fc98acea50b569d4655b016c33a",
        );

        let (json, digest) = digested(&dev);
        assert_eq!(
            json,
            "{\"config_version\":2,\
             \"backend_url\":\"https://app.lexe.bot\",\
             \"home\":\"01010101010101010101010101010101\",\
             \"account\":1234567894,\
             \"account_pk\":\"761f1c1391ffe51656d2e0755c0492f1\
             152813c8aa005bfedc1fa7b4bd080e83\",\
             \"connect_url\":\"https://app.lexe.bot/v1/fake/connect\"}",
        );
        assert_eq!(
            digest,
            "e06e56303f72652e7d6a8d04dc808c010132bcc3e07353396a857694ce26dd21",
        );
    }

    /// A cloud home's config of version 1, which named its provider, still
    /// parses, as a host may start the home with a deposit of one.
    #[test]
    fn home_config_of_version_1_parses() {
        let json = "{\"config_version\":1,\
                    \"backend_url\":\"https://app.lexe.bot\",\
                    \"provider_url\":\"http://127.0.0.1:8080/v1\",\
                    \"home\":\"01010101010101010101010101010101\",\
                    \"account\":1234567894,\
                    \"account_pk\":\"761f1c1391ffe51656d2e0755c0492f1\
                    152813c8aa005bfedc1fa7b4bd080e83\"}";
        let config = serde_json::from_str::<HomeConfig>(json).unwrap();
        assert_eq!(
            config,
            HomeConfig {
                config_version: 1,
                backend_url: "https://app.lexe.bot".to_owned(),
                provider_url: Some("http://127.0.0.1:8080/v1".to_owned()),
                home: HomeId::from_array([1; 16]),
                account: account(),
                account_pk: pk(),
                connect_url: None,
            },
        );
    }

    /// Pins a machine home's config as `lexebot login` writes it, to
    /// `config.json` and to an unfinished login, whose bytes the keychain's
    /// item vouches for. Recomputed independently with Python's `json` and
    /// `hashlib`.
    ///
    /// A failure means that a login an earlier release left unfinished
    /// reads as changed.
    #[test]
    fn machine_config_bytes_snapshot() {
        let config = HomeConfig {
            config_version: 0,
            backend_url: "https://app.lexe.bot".to_owned(),
            provider_url: Some("https://inference.tinfoil.sh/v1".to_owned()),
            home: HomeId::from_array([1; 16]),
            account: account(),
            account_pk: pk(),
            connect_url: None,
        };
        let bytes = serde_json::to_vec_pretty(&config).unwrap();
        assert_eq!(
            String::from_utf8(bytes.clone()).unwrap(),
            "{\n  \"backend_url\": \"https://app.lexe.bot\",\
             \n  \"provider_url\": \"https://inference.tinfoil.sh/v1\",\
             \n  \"home\": \"01010101010101010101010101010101\",\
             \n  \"account\": 1234567894,\
             \n  \"account_pk\": \"761f1c1391ffe51656d2e0755c0492f1\
             152813c8aa005bfedc1fa7b4bd080e83\"\n}",
        );
        assert_eq!(
            sha256::digest(&bytes).to_string(),
            "7164ed6aaa24813688ba9eebb93ddbc9f4ae776881ba578fe1c70d29f1d74925",
        );
    }

    #[test]
    fn connection_json_snapshots() {
        let home = HomeId::from_array([1; 16]);
        let connect = HomeConnectRequest {
            home,
            state: "ab".repeat(32),
        };
        assert!(!format!("{connect:?}").contains(&"ab".repeat(32)));
        assert_round_trips(
            &connect,
            json!({ "home": "01".repeat(16), "state": "ab".repeat(32) }),
        );
        assert_round_trips(
            &HomeConnectResponse { expires_at: NOW },
            json!({ "expires_at": NOW }),
        );
        let poll = HomeConnectQuery {
            home,
            state: "ab".repeat(32),
        };
        assert!(!format!("{poll:?}").contains(&"ab".repeat(32)));
        assert_round_trips(
            &poll,
            json!({ "home": "01".repeat(16), "state": "ab".repeat(32) }),
        );
        // Without `iss`, as backends before it sent, and with it.
        let code = ConnectReturn::Code {
            code: "4/0Ab-code".to_owned(),
            iss: None,
        };
        assert!(!format!("{code:?}").contains("4/0Ab-code"));
        assert_round_trips(
            &code,
            json!({ "kind": "code", "code": "4/0Ab-code" }),
        );
        let iss = Some("https://app.hey.com".to_owned());
        assert_round_trips(
            &ConnectReturn::Code {
                code: "4/0Ab-code".to_owned(),
                iss: iss.clone(),
            },
            json!({
                "kind": "code",
                "code": "4/0Ab-code",
                "iss": "https://app.hey.com",
            }),
        );
        assert_round_trips(
            &ConnectReturn::Error {
                error: "access_denied".to_owned(),
                description: None,
                iss: None,
            },
            json!({
                "kind": "error",
                "error": "access_denied",
                "description": null,
            }),
        );
        assert_round_trips(
            &ConnectReturn::Error {
                error: "access_denied".to_owned(),
                description: None,
                iss,
            },
            json!({
                "kind": "error",
                "error": "access_denied",
                "description": null,
                "iss": "https://app.hey.com",
            }),
        );
        let later = json!({ "kind": "device_code", "user_code": "ABCD" });
        let later = serde_json::from_value::<ConnectReturn>(later).unwrap();
        assert_eq!(later, ConnectReturn::Unknown);

        let sealed = SealedVault(vec![1, 2, 3]);
        assert_round_trips(
            &VaultResponse {
                version: 2,
                sealed: Some(sealed.clone()),
            },
            json!({ "version": 2, "sealed": "AQID" }),
        );
        assert_round_trips(
            &VaultResponse {
                version: 0,
                sealed: None,
            },
            json!({ "version": 0, "sealed": null }),
        );
        assert_round_trips(
            &PutVaultRequest {
                home,
                version: 3,
                sealed,
            },
            json!({ "home": "01".repeat(16), "version": 3, "sealed": "AQID" }),
        );
    }

    #[test]
    fn credits_json_snapshots() {
        let wallet = WalletStatus {
            id: 3,
            kind: WalletKind::Lexe,
            name: "Lexe".to_owned(),
            connected_at: NOW - 86_400,
            expires_at: None,
            standing: WalletStanding::Retrying {
                problem: "Wallet is empty".to_owned(),
                next_attempt_at: NOW + 3_600,
            },
        };
        let wallet_json = json!({
            "id": 3,
            "kind": "lexe",
            "name": "Lexe",
            "connected_at": NOW - 86_400,
            "expires_at": null,
            "standing": {
                "state": "retrying",
                "problem": "Wallet is empty",
                "next_attempt_at": NOW + 3_600,
            },
        });
        let credits = CreditsResponse {
            balance_micro: 4_990_000,
            spendable_micro: 8_990_000,
            plan: Some(PlanStatus {
                name: "lexe.bot".to_owned(),
                paid_until: NOW,
                renews: true,
                renews_by: Some(PayMethod::Wallet),
                state: PlanState::Active,
                method: PayMethod::Wallet,
                card_saved: false,
                allowance: Some(Allowance {
                    micro: 5_000_000,
                    used_micro: 1_000_000,
                    resets_at: NOW - 3_600,
                }),
                comeback: None,
                breaks_at: Some(NOW + 3_888_000),
                due: Some(PlanDue {
                    periods: 1,
                    cents: 2_500,
                    paid_until: NOW + 2_592_000,
                    grace_until: NOW + 86_400,
                    failure: Some(PlanFailure {
                        at: NOW - 60,
                        method: PayMethod::Wallet,
                        wallet: Some("Lexe".to_owned()),
                        cents: 2_500,
                        why: Some("Wallet is empty".to_owned()),
                        next_attempt_at: Some(NOW + 3_600),
                    }),
                }),
                apple: None,
            }),
            free: None,
            offer: offer(),
            wallet: Some(wallet.clone()),
            methods: PayMethods {
                card: Some(CardStatus {
                    brand: Some("visa".to_owned()),
                    last4: Some("4242".to_owned()),
                }),
                wallets: vec![wallet],
                plan: Some(MethodPick {
                    method: PayMethod::Wallet,
                    wallet: Some(3),
                }),
                topup: Some(MethodPick {
                    method: PayMethod::Invoice,
                    wallet: None,
                }),
            },
            entries: vec![
                CreditEntry {
                    kind: CreditKind::Models,
                    at: 1_767_225_600,
                    micro: -10_700,
                    total_micro: -20_700,
                    note: None,
                    paid_cents: None,
                    period: None,
                },
                CreditEntry {
                    kind: CreditKind::Payment,
                    at: NOW - 2_592_000,
                    micro: 0,
                    total_micro: 0,
                    note: None,
                    paid_cents: Some(2_500),
                    period: Some(Period {
                        from: NOW - 2_592_000,
                        to: NOW,
                    }),
                },
            ],
            next: Some("cursor".to_owned()),
        };
        assert_round_trips(
            &credits,
            json!({
                "balance_micro": 4_990_000,
                "spendable_micro": 8_990_000,
                "plan": {
                    "name": "lexe.bot",
                    "paid_until": NOW,
                    "renews": true,
                    "renews_by": "wallet",
                    "state": "active",
                    "method": "wallet",
                    "card_saved": false,
                    "allowance": {
                        "micro": 5_000_000,
                        "used_micro": 1_000_000,
                        "resets_at": NOW - 3_600,
                    },
                    "comeback": null,
                    "breaks_at": NOW + 3_888_000,
                    "due": {
                        "periods": 1,
                        "cents": 2_500,
                        "paid_until": NOW + 2_592_000,
                        "grace_until": NOW + 86_400,
                        "failure": {
                            "at": NOW - 60,
                            "method": "wallet",
                            "wallet": "Lexe",
                            "cents": 2_500,
                            "why": "Wallet is empty",
                            "next_attempt_at": NOW + 3_600,
                        },
                    },
                    "apple": null,
                },
                "free": null,
                "offer": offer_json(),
                "wallet": wallet_json.clone(),
                "methods": {
                    "card": { "brand": "visa", "last4": "4242" },
                    "wallets": [wallet_json],
                    "plan": { "method": "wallet", "wallet": 3 },
                    "topup": { "method": "invoice", "wallet": null },
                },
                "entries": [
                    {
                        "kind": "models",
                        "at": 1_767_225_600,
                        "micro": -10_700,
                        "total_micro": -20_700,
                        "note": null,
                        "paid_cents": null,
                        "period": null,
                    },
                    {
                        "kind": "payment",
                        "at": NOW - 2_592_000,
                        "micro": 0,
                        "total_micro": 0,
                        "note": null,
                        "paid_cents": 2_500,
                        "period": { "from": NOW - 2_592_000, "to": NOW },
                    },
                ],
                "next": "cursor",
            }),
        );
        // An older server's credits, without a plan's `breaks_at` and
        // `due`, a wallet's `id`, or `methods`.
        let mut older = serde_json::to_value(&credits).unwrap();
        let plan = older["plan"].as_object_mut().unwrap();
        plan.remove("breaks_at");
        plan.remove("due");
        older["wallet"].as_object_mut().unwrap().remove("id");
        older.as_object_mut().unwrap().remove("methods");
        let older = serde_json::from_value::<CreditsResponse>(older).unwrap();
        let plan = older.plan.unwrap();
        assert_eq!((plan.breaks_at, plan.due), (None, None));
        assert_eq!(older.wallet.unwrap().id, 0);
        assert_eq!(older.methods, PayMethods::default());
        let revoked = WalletStanding::Revoked {
            problem: "Revoked".to_owned(),
        };
        let standings = [
            (WalletStanding::Ready, json!({ "state": "ready" })),
            (revoked, json!({ "state": "revoked", "problem": "Revoked" })),
            (WalletStanding::Expired, json!({ "state": "expired" })),
            (WalletStanding::ReadOnly, json!({ "state": "read_only" })),
        ];
        for (standing, json) in standings {
            assert_round_trips(&standing, json);
        }
        let later = json!({ "state": "later", "why": "?" });
        let later = serde_json::from_value::<WalletStanding>(later).unwrap();
        assert_eq!(later, WalletStanding::Unknown);
        assert_round_trips(
            &PlanCheckoutRequest {
                method: PayMethod::Wallet,
                wallet: Some(3),
            },
            json!({ "method": "wallet", "wallet": 3 }),
        );
        // An older client's, naming no wallet.
        assert_eq!(
            serde_json::from_value::<PlanCheckoutRequest>(
                json!({ "method": "card" })
            )
            .unwrap(),
            PlanCheckoutRequest {
                method: PayMethod::Card,
                wallet: None,
            }
        );
        assert_round_trips(
            &PlanMethodRequest {
                method: PayMethod::Wallet,
                wallet: Some(3),
            },
            json!({ "method": "wallet", "wallet": 3 }),
        );
        assert_round_trips(
            &SaveCardRequest { for_plan: true },
            json!({ "for_plan": true }),
        );
        assert_eq!(
            serde_json::from_value::<SaveCardRequest>(json!({})).unwrap(),
            SaveCardRequest { for_plan: false }
        );
        let url = "https://checkout.stripe.com/c/pay/cs_test_a1";
        assert_round_trips(
            &Payment {
                id: 7,
                purpose: PaymentPurpose::Plan,
                method: PayMethod::Card,
                state: PaymentState::Pending,
                periods: 2,
                cents: 5_000,
                sats: None,
                checkout_url: Some(url.to_owned()),
                invoice: None,
                expires_at: Some(NOW + 3_600),
                period: None,
                failure: None,
                wallet: None,
            },
            json!({
                "id": 7,
                "purpose": "plan",
                "method": "card",
                "state": "pending",
                "periods": 2,
                "cents": 5_000,
                "sats": null,
                "checkout_url": url,
                "invoice": null,
                "expires_at": NOW + 3_600,
                "period": null,
                "failure": null,
                "wallet": null,
            }),
        );
        assert_round_trips(
            &Payment {
                id: 8,
                purpose: PaymentPurpose::TopUp,
                method: PayMethod::Wallet,
                state: PaymentState::Failed,
                periods: 0,
                cents: 2_500,
                sats: Some(25_000),
                checkout_url: None,
                invoice: None,
                expires_at: None,
                period: None,
                failure: Some("Wallet is empty".to_owned()),
                wallet: Some("Lexe".to_owned()),
            },
            json!({
                "id": 8,
                "purpose": "top_up",
                "method": "wallet",
                "state": "failed",
                "periods": 0,
                "cents": 2_500,
                "sats": 25_000,
                "checkout_url": null,
                "invoice": null,
                "expires_at": null,
                "period": null,
                "failure": "Wallet is empty",
                "wallet": "Lexe",
            }),
        );
        // An older server's payment, naming no wallet.
        let older = json!({
            "id": 8,
            "purpose": "top_up",
            "method": "invoice",
            "state": "pending",
            "periods": 0,
            "cents": 2_500,
            "sats": 25_000,
            "checkout_url": null,
            "invoice": "lnbc1",
            "expires_at": NOW + 3_600,
            "period": null,
            "failure": null,
        });
        let older = serde_json::from_value::<Payment>(older).unwrap();
        assert_eq!(older.wallet, None);
        assert_round_trips(
            &TopUpRequest {
                cents: 2_500,
                method: PayMethod::Wallet,
                idempotency_key: Some("topup-7f3a9c1e".to_owned()),
                wallet: Some(3),
            },
            json!({
                "cents": 2_500,
                "method": "wallet",
                "idempotency_key": "topup-7f3a9c1e",
                "wallet": 3,
            }),
        );
        let unkeyed = json!({ "cents": 2_500, "method": "card" });
        assert_eq!(
            serde_json::from_value::<TopUpRequest>(unkeyed).unwrap(),
            TopUpRequest {
                cents: 2_500,
                method: PayMethod::Card,
                idempotency_key: None,
                wallet: None,
            }
        );
        assert_round_trips(
            &PortalResponse {
                url: "https://billing.stripe.com/p/session/test".to_owned(),
            },
            json!({ "url": "https://billing.stripe.com/p/session/test" }),
        );
        let kinds = (PaymentPurpose::TopUp, CreditKind::TopUp);
        let credits = (CreditKind::WebSearch, CreditKind::Trial);
        assert_eq!(
            serde_json::to_value((kinds, credits)).unwrap(),
            json!([["top_up", "top_up"], ["web_search", "trial"]])
        );
        let lapsed = Comeback {
            periods: 2,
            cents: 5_000,
            paid_until: NOW + 86_400,
            breaks_at: NOW + 3_888_000,
        };
        assert_round_trips(
            &lapsed,
            json!({
                "periods": 2,
                "cents": 5_000,
                "paid_until": NOW + 86_400,
                "breaks_at": NOW + 3_888_000,
            }),
        );
        let kind = serde_json::from_value::<CreditKind>(json!("refund"));
        assert_eq!(kind.unwrap(), CreditKind::Unknown);
        let state = serde_json::from_value::<PlanState>(json!("paused"));
        assert_eq!(state.unwrap(), PlanState::Unknown);
        let method = serde_json::from_value::<PayMethod>(json!("cash"));
        assert_eq!(method.unwrap(), PayMethod::Unknown);
        assert_round_trips(
            &TrialRequest {
                door: TrialDoor::Listed,
            },
            json!({ "door": "listed" }),
        );
        let door = serde_json::from_value::<TrialDoor>(json!("apple"));
        assert_eq!(door.unwrap(), TrialDoor::Unknown);
        let trial = TrialStatus {
            state: Some(TrialState::Pending),
            doors: Vec::new(),
            micro: 2_500_000,
        };
        let trial_json = json!({
            "state": "pending",
            "doors": [],
            "micro": 2_500_000,
        });
        let payment = Payment {
            id: 9,
            purpose: PaymentPurpose::Trial,
            method: PayMethod::Card,
            state: PaymentState::Pending,
            periods: 0,
            cents: 100,
            sats: None,
            checkout_url: Some("https://checkout.stripe.com/c/1".to_owned()),
            invoice: None,
            expires_at: Some(NOW + 3_600),
            period: None,
            failure: None,
            wallet: None,
        };
        assert_round_trips(
            &TrialResponse {
                trial: trial.clone(),
                payment: Some(payment),
            },
            json!({
                "trial": trial_json.clone(),
                "payment": {
                    "id": 9,
                    "purpose": "trial",
                    "method": "card",
                    "state": "pending",
                    "periods": 0,
                    "cents": 100,
                    "sats": null,
                    "checkout_url": "https://checkout.stripe.com/c/1",
                    "invoice": null,
                    "expires_at": NOW + 3_600,
                    "period": null,
                    "failure": null,
                    "wallet": null,
                },
            }),
        );
        // At the listed door, or from an older server: no payment.
        assert_round_trips(
            &TrialResponse {
                trial,
                payment: None,
            },
            json!({ "trial": trial_json }),
        );
        let state = serde_json::from_value::<TrialState>(json!("refunded"));
        assert_eq!(state.unwrap(), TrialState::Unknown);
        // An older server's day's credits, without a trial.
        let free = json!({
            "daily_micro": 1_000_000,
            "used_micro": 0,
            "resets_at": NOW,
            "paused": null,
        });
        let free = serde_json::from_value::<FreeStatus>(free).unwrap();
        assert_eq!(free.trial, TrialStatus::default());
    }

    #[test]
    fn wallet_json_snapshots() {
        assert_round_trips(
            &ConnectStarted {
                flow_id: "f1".to_owned(),
                link: "https://lexe.app/connect?r=1".to_owned(),
            },
            json!({ "flow_id": "f1", "link": "https://lexe.app/connect?r=1" }),
        );
        assert_round_trips(
            &NwcStartRequest {
                wallet: NwcWallet::AlbyGo,
                replaces: Some(3),
            },
            json!({ "wallet": "alby_go", "replaces": 3 }),
        );
        // An older client's, which replaces nothing it names.
        let older = json!({ "wallet": "alby_go" });
        let older = serde_json::from_value::<NwcStartRequest>(older).unwrap();
        assert_eq!(older.replaces, None);
        assert_round_trips(
            &LexeStartRequest { replaces: None },
            json!({ "replaces": null }),
        );
        let new = serde_json::from_value::<LexeStartRequest>(json!({}));
        assert_eq!(new.unwrap(), LexeStartRequest::default());
        assert_round_trips(
            &NwcCompleteRequest {
                relay_url: "wss://relay.coinos.io".to_owned(),
                state: None,
                wallet_pubkey: "ab".repeat(32),
            },
            json!({
                "relay_url": "wss://relay.coinos.io",
                "state": null,
                "wallet_pubkey": "ab".repeat(32),
            }),
        );
        let uri = "nostr+walletconnect://ab?relay=wss://r&secret=cd";
        let paste = NwcPasteRequest {
            uri: uri.to_owned(),
            wallet: Some(NwcWallet::Coinos),
            replaces: None,
        };
        let paste_json = json!({ "uri": uri, "wallet": "coinos" });
        let older = serde_json::from_value::<NwcPasteRequest>(paste_json);
        assert!(older.unwrap() == paste);
        let paste_json =
            json!({ "uri": uri, "wallet": "coinos", "replaces": null });
        assert_round_trips(&paste, paste_json);
        assert!(!format!("{paste:?}").contains("secret"));
        assert_round_trips(
            &ConnectFlow {
                state: ConnectState::Rejected,
                detail: Some("Wallet is empty".to_owned()),
            },
            json!({ "state": "rejected", "detail": "Wallet is empty" }),
        );
        assert_round_trips(
            &FakeWalletRequest {
                name: "empty-1".to_owned(),
                replaces: Some(3),
            },
            json!({ "name": "empty-1", "replaces": 3 }),
        );
        let kind = serde_json::from_value::<WalletKind>(json!("ark"));
        assert_eq!(kind.unwrap(), WalletKind::Unknown);
        let state = serde_json::from_value::<ConnectState>(json!("paused"));
        assert_eq!(state.unwrap(), ConnectState::Unknown);
    }

    #[test]
    fn admin_json_snapshots() {
        let row = AccountRow {
            account: account(),
            email: None,
            balance_micro: -50_000,
            homes: 2,
            held_at: Some(NOW),
            created_at: NOW,
            deleted_at: Some(NOW),
            purged_at: None,
        };
        assert_round_trips(
            &AccountsResponse {
                accounts: vec![row],
                next_after: Some(account()),
            },
            json!({
                "accounts": [{
                    "account": 1_234_567_894,
                    "email": null,
                    "balance_micro": -50_000,
                    "homes": 2,
                    "held_at": NOW,
                    "created_at": NOW,
                    "deleted_at": NOW,
                    "purged_at": null,
                }],
                "next_after": 1_234_567_894,
            }),
        );
        assert_round_trips(
            &InviteRequest {
                owner: Some("dev@lexe.app".to_owned()),
                uses: InviteUses::NoLimit,
                months: None,
            },
            json!({ "owner": "dev@lexe.app", "uses": "no_limit" }),
        );
        assert_round_trips(
            &InviteRequest {
                owner: None,
                uses: InviteUses::Count(3),
                months: Some(1),
            },
            json!({ "owner": null, "uses": { "count": 3 }, "months": 1 }),
        );
        assert_round_trips(
            &PlanRequest {
                months: 3,
                note: "Beta".to_owned(),
            },
            json!({ "months": 3, "note": "Beta" }),
        );
        // Ownerless, for one signup.
        let ownerless = serde_json::from_value::<InviteRequest>(json!({}));
        assert_eq!(ownerless.unwrap(), InviteRequest::default());
        assert_eq!(InviteRequest::default().uses, InviteUses::Count(1));
        let invite = InviteResponse {
            code: "secret".to_owned(),
        };
        assert_round_trips(&invite, json!({ "code": "secret" }));
        assert!(!format!("{invite:?}").contains("secret"));
        let invited = InviteSignup {
            account: account(),
            created_at: NOW,
            weekly_spent_micro: vec![12_500, 0],
        };
        assert_round_trips(
            &InvitesResponse {
                invites: vec![InviteRow {
                    id: "ab".repeat(32),
                    owner: Some("dev@lexe.app".to_owned()),
                    created_at: NOW - 60,
                    revoked_at: None,
                    used_at: Some(NOW),
                    uses_left: InviteUses::Count(0),
                    months: Some(1),
                    accounts: vec![invited],
                }],
            },
            json!({
                "invites": [{
                    "id": "ab".repeat(32),
                    "owner": "dev@lexe.app",
                    "created_at": NOW - 60,
                    "revoked_at": null,
                    "used_at": NOW,
                    "uses_left": { "count": 0 },
                    "months": 1,
                    "accounts": [{
                        "account": 1_234_567_894,
                        "created_at": NOW,
                        "weekly_spent_micro": [12_500, 0],
                    }],
                }],
            }),
        );
        assert_round_trips(
            &AdjustRequest {
                micro: -2_500,
                note: "Refund".to_owned(),
            },
            json!({ "micro": -2_500, "note": "Refund" }),
        );
        let feed = FeedStatus {
            feed: "router".to_owned(),
            after: 81,
            unowned: 2,
            unowned_micro: 1_070,
            plan_micro: 0,
        };
        assert_round_trips(
            &FeedsResponse { feeds: vec![feed] },
            json!({
                "feeds": [{
                    "feed": "router",
                    "after": 81,
                    "unowned": 2,
                    "unowned_micro": 1_070,
                    "plan_micro": 0,
                }],
            }),
        );
        let day = FreeDay {
            day_start: 1_800_057_600,
            listed: 3,
            card: 1,
            lightning: 0,
            daily_micro: 5_000_000,
            given_micro: 250_000,
            cost_micro: 2_600_000,
            hosting_cost_micro: 400_000,
            week_cost_micro: 7_000_000,
            paged: true,
            used_all: 2,
        };
        assert_round_trips(
            &FreeReport {
                on: true,
                days: vec![day],
                daily_micro: 1_000_000,
                trials_per_day: 100,
                lightning_trials_per_day: 25,
                page_cents: 2_000,
                waiting: 4,
                never_paid_log_bytes: 16_777_216,
                near_log_quota: 1,
                used_all_ever: 9,
                then_paid: 2,
            },
            json!({
                "on": true,
                "days": [{
                    "day_start": 1_800_057_600,
                    "listed": 3,
                    "card": 1,
                    "lightning": 0,
                    "daily_micro": 5_000_000,
                    "given_micro": 250_000,
                    "cost_micro": 2_600_000,
                    "hosting_cost_micro": 400_000,
                    "week_cost_micro": 7_000_000,
                    "paged": true,
                    "used_all": 2,
                }],
                "daily_micro": 1_000_000,
                "trials_per_day": 100,
                "lightning_trials_per_day": 25,
                "page_cents": 2_000,
                "waiting": 4,
                "never_paid_log_bytes": 16_777_216,
                "near_log_quota": 1,
                "used_all_ever": 9,
                "then_paid": 2,
            }),
        );
    }

    #[test]
    fn account_detail_json_snapshot() {
        let home = HomeId::from_array([1; 16]);
        let detail = AccountDetail {
            account: account(),
            email: Some("user@example.com".to_owned()),
            email_refused: Some(EmailRefused {
                at: NOW - 3_600,
                why: EmailRefusal::HardBounce,
            }),
            created_at: NOW - 86_400,
            deleted_at: None,
            purged_at: None,
            invite: Some(SignupInvite {
                owner: Some("dev@lexe.app".to_owned()),
                created_at: NOW - 172_800,
            }),
            stripe_customer: Some("cus_1".to_owned()),
            balance_micro: 25_000_000,
            bought_micro: 0,
            spendable_micro: 30_000_000,
            plan: Some(PlanDetail {
                status: PlanStatus {
                    name: "lexe.bot".to_owned(),
                    paid_until: NOW + 2_592_000,
                    renews: true,
                    renews_by: Some(PayMethod::Card),
                    state: PlanState::Active,
                    method: PayMethod::Card,
                    card_saved: true,
                    allowance: Some(Allowance {
                        micro: 5_000_000,
                        used_micro: 0,
                        resets_at: NOW + 3_600,
                    }),
                    comeback: None,
                    breaks_at: Some(NOW + 6_480_000),
                    due: None,
                    apple: None,
                },
                chain_start: NOW - 86_400,
                price_cents: 2_500,
                stripe_subscription: Some("sub_1".to_owned()),
            }),
            wallet: None,
            methods: PayMethods {
                card: Some(CardStatus {
                    brand: Some("link".to_owned()),
                    last4: None,
                }),
                wallets: Vec::new(),
                plan: Some(MethodPick {
                    method: PayMethod::Card,
                    wallet: None,
                }),
                topup: Some(MethodPick {
                    method: PayMethod::Card,
                    wallet: None,
                }),
            },
            router_hold: RouterHold::Released,
            router_unsure_until: None,
            log_bytes: 512,
            log_quota: 1_024,
            blob_bytes: 0,
            blob_quota: 2_048,
            last_record_at: Some(NOW),
            homes: vec![HomeRow {
                home,
                kind: HomeKind::Cloud,
                name: "Cloud".to_owned(),
                created_at: NOW - 86_400,
                connected: false,
                cloud_user_pk: Some(UserPk::from_array([7; 32])),
                held_at: None,
                deleted: None,
                alarm: None,
            }],
            router_keys: vec![RouterKeyRow {
                id: 3,
                home,
                key_id: Some(40),
                created_at: NOW - 3_600,
                revoked_at: Some(NOW),
                gone_at: None,
            }],
            auth_keys: vec![AuthKeyRow {
                pk: pk(),
                scope: Scope::Account,
                created_at: NOW - 86_400,
                token_expires_at: Some(NOW + 600),
            }],
            payments: vec![PaymentRow {
                id: 1,
                purpose: PaymentPurpose::Plan,
                method: PayMethod::Card,
                state: PaymentState::Paid,
                periods: 1,
                cents: 2_500,
                tax_cents: 0,
                sats: None,
                apple_price: None,
                provider_ref: Some("cs_1".to_owned()),
                created_at: NOW - 86_400,
                paid_at: Some(NOW - 86_340),
                expires_at: Some(NOW - 1_800),
                failure: None,
                granted: Some(Grant::Months(Period {
                    from: NOW - 86_340,
                    to: NOW + 2_592_000,
                })),
                refund: None,
            }],
            reversals: vec![ReversalRow {
                id: 3,
                kind: ReversalKind::Dispute,
                stripe_id: Some("du_1".to_owned()),
                apple_transaction_id: None,
                charge: Some("ch_1".to_owned()),
                payment_id: Some(1),
                account: Some(account()),
                cents: 2_500,
                currency: "usd".to_owned(),
                status: "warning_needs_response".to_owned(),
                reason: Some("fraudulent".to_owned()),
                created_at: NOW - 600,
                updated_at: NOW - 300,
                handled_at: None,
                note: None,
                entry_id: None,
            }],
            entries: vec![LedgerRow {
                id: 2,
                kind: CreditKind::Adjustment,
                micro: 25_000_000,
                bought_micro: 0,
                note: Some("Goodwill".to_owned()),
                payment_id: None,
                reversal_id: None,
                created_at: NOW - 60,
            }],
            days: vec![LedgerDayRow {
                day_start: 1_699_920_000,
                kind: CreditKind::Models,
                micro: 0,
                total_micro: -10_700,
                latest_at: NOW - 30,
            }],
            lapse_mails: vec![LapseMailRow {
                ended_at: NOW - 172_800,
                mail: LapseMailKind::Ended,
                sent_at: NOW - 172_700,
            }],
        };
        assert_round_trips(
            &detail,
            json!({
                "account": 1_234_567_894,
                "email": "user@example.com",
                "email_refused": { "at": NOW - 3_600, "why": "hard_bounce" },
                "created_at": NOW - 86_400,
                "deleted_at": null,
                "purged_at": null,
                "invite": {
                    "owner": "dev@lexe.app",
                    "created_at": NOW - 172_800,
                },
                "stripe_customer": "cus_1",
                "balance_micro": 25_000_000,
                "bought_micro": 0,
                "spendable_micro": 30_000_000,
                "plan": {
                    "status": {
                        "name": "lexe.bot",
                        "paid_until": NOW + 2_592_000,
                        "renews": true,
                        "renews_by": "card",
                        "state": "active",
                        "method": "card",
                        "card_saved": true,
                        "allowance": {
                            "micro": 5_000_000,
                            "used_micro": 0,
                            "resets_at": NOW + 3_600,
                        },
                        "comeback": null,
                        "breaks_at": NOW + 6_480_000,
                        "due": null,
                        "apple": null,
                    },
                    "chain_start": NOW - 86_400,
                    "price_cents": 2_500,
                    "stripe_subscription": "sub_1",
                },
                "wallet": null,
                "methods": {
                    "card": { "brand": "link", "last4": null },
                    "wallets": [],
                    "plan": { "method": "card", "wallet": null },
                    "topup": { "method": "card", "wallet": null },
                },
                "router_hold": "released",
                "router_unsure_until": null,
                "log_bytes": 512,
                "log_quota": 1_024,
                "blob_bytes": 0,
                "blob_quota": 2_048,
                "last_record_at": NOW,
                "homes": [{
                    "home": "01".repeat(16),
                    "kind": "cloud",
                    "name": "Cloud",
                    "created_at": NOW - 86_400,
                    "connected": false,
                    "cloud_user_pk": "07".repeat(32),
                    "held_at": null,
                    "deleted": null,
                    "alarm": null,
                }],
                "router_keys": [{
                    "id": 3,
                    "home": "01".repeat(16),
                    "key_id": 40,
                    "created_at": NOW - 3_600,
                    "revoked_at": NOW,
                    "gone_at": null,
                }],
                "auth_keys": [{
                    "pk": pk().to_string(),
                    "scope": "account",
                    "created_at": NOW - 86_400,
                    "token_expires_at": NOW + 600,
                }],
                "payments": [{
                    "id": 1,
                    "purpose": "plan",
                    "method": "card",
                    "state": "paid",
                    "periods": 1,
                    "cents": 2_500,
                    "tax_cents": 0,
                    "sats": null,
                    "provider_ref": "cs_1",
                    "created_at": NOW - 86_400,
                    "paid_at": NOW - 86_340,
                    "expires_at": NOW - 1_800,
                    "failure": null,
                    "granted": {
                        "months": {
                            "from": NOW - 86_340,
                            "to": NOW + 2_592_000,
                        },
                    },
                }],
                "reversals": [{
                    "id": 3,
                    "kind": "dispute",
                    "stripe_id": "du_1",
                    "charge": "ch_1",
                    "payment_id": 1,
                    "account": 1_234_567_894,
                    "cents": 2_500,
                    "currency": "usd",
                    "status": "warning_needs_response",
                    "reason": "fraudulent",
                    "created_at": NOW - 600,
                    "updated_at": NOW - 300,
                    "handled_at": null,
                    "note": null,
                    "entry_id": null,
                }],
                "entries": [{
                    "id": 2,
                    "kind": "adjustment",
                    "micro": 25_000_000,
                    "bought_micro": 0,
                    "note": "Goodwill",
                    "payment_id": null,
                    "reversal_id": null,
                    "created_at": NOW - 60,
                }],
                "days": [{
                    "day_start": 1_699_920_000,
                    "kind": "models",
                    "micro": 0,
                    "total_micro": -10_700,
                    "latest_at": NOW - 30,
                }],
                "lapse_mails": [{
                    "ended_at": NOW - 172_800,
                    "mail": "ended",
                    "sent_at": NOW - 172_700,
                }],
            }),
        );
        assert_round_trips(
            &Grant::Credit(25_000_000),
            json!({ "credit": 25_000_000 }),
        );
    }

    #[test]
    fn relay_messages_round_trip() {
        let cases = [
            (RelayEvent::Open, vec![0, 0, 1, 2, 0]),
            (RelayEvent::Data(vec![9, 9]), vec![0, 0, 1, 2, 1, 9, 9]),
            (RelayEvent::Data(vec![]), vec![0, 0, 1, 2, 1]),
            (RelayEvent::Close, vec![0, 0, 1, 2, 2]),
        ];
        for (event, bytes) in cases {
            let message = RelayMessage {
                conn: 0x0102,
                event,
            };
            assert_eq!(message.encode(), bytes);
            assert_eq!(RelayMessage::decode(&bytes).unwrap(), message);
        }
        let malformed: [&[u8]; 5] = [
            &[],
            &[0, 0, 1],
            &[0, 0, 1, 2],
            &[0, 0, 1, 2, 0, 9],
            &[0, 0, 1, 2, 3],
        ];
        for bytes in malformed {
            assert_eq!(RelayMessage::decode(bytes), Err(MalformedRelayMessage));
        }
    }

    /// Pins the error shape, lexe-api's, and the codes clients switch on.
    #[test]
    fn error_response_json_snapshot() {
        let error = ErrorResponse::new(BotErrorKind::BadLogin, "Bad login");
        let json = json!({ "code": 105, "msg": "Bad login" });
        assert_round_trips(&error, json);
        assert_eq!(error.kind(), Some(BotErrorKind::BadLogin));
        let pending = ErrorResponse {
            data: Some(ErrorData {
                payment_id: Some(7),
                ..ErrorData::default()
            }),
            ..ErrorResponse::new(BotErrorKind::PaymentPending, "Pending")
        };
        let json = json!({
            "code": 115,
            "msg": "Pending",
            "data": { "payment_id": 7 },
        });
        assert_round_trips(&pending, json);
        let reset = ErrorResponse {
            data: Some(ErrorData {
                reset_at: Some(1_795_000_000),
                ..ErrorData::default()
            }),
            ..ErrorResponse::new(BotErrorKind::AccountReset, "Reset")
        };
        let json = json!({
            "code": 124,
            "msg": "Reset",
            "data": { "reset_at": 1_795_000_000 },
        });
        assert_round_trips(&reset, json);
        // Data this version doesn't know still parses.
        let json = json!({ "code": 115, "msg": "Pending", "data": { "x": 1 } });
        let error = serde_json::from_value::<ErrorResponse>(json).unwrap();
        assert_eq!(error.data, Some(ErrorData::default()));
        assert_eq!(BotErrorKind::InvoicesUnpaid.code(), 117);
        assert_eq!(BotErrorKind::AccountDeleted.code(), 118);
        assert_eq!(BotErrorKind::Conflict.code(), 121);
        assert_eq!(BotErrorKind::UpdateRequired.code(), 122);
        assert_eq!(BotErrorKind::WrongEpoch.code(), 123);
        assert_eq!(BotErrorKind::AccountReset.code(), 124);
        assert_eq!(BotErrorKind::LinkGone.code(), 125);
        assert_eq!(BotErrorKind::NothingToResume.code(), 126);
        assert_eq!(BotErrorKind::SignupOpen.code(), 127);
        assert_eq!(BotErrorKind::NoHostCapacity.code(), 128);
        assert_eq!(BotErrorKind::LogMoved.code(), 129);
        assert_eq!(BotErrorKind::NotEnabled.code(), 130);
        assert_eq!(BotErrorKind::from_code(131), None);
        assert_eq!(BotErrorKind::AppleRenews.code(), 132);
        assert_eq!(BotErrorKind::NoTrial.code(), 133);
        assert_eq!(BotErrorKind::FreeHostsBusy.code(), 134);
        for kind in BotErrorKind::ALL {
            assert_eq!(BotErrorKind::from_code(kind.code()), Some(kind));
        }
        assert_eq!(BotErrorKind::Rejection.code(), 7);
        assert_eq!(BotErrorKind::General.code(), 11);
        assert_eq!(BotErrorKind::NotFound.code(), 100);
        assert_eq!(BotErrorKind::from_code(12), None);
        assert_eq!(BotErrorKind::from_code(999), None);
    }
}
