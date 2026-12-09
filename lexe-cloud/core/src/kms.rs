//! The key service: how a user's host secret `H` reaches a host while nobody
//! is present. hostd on the fleet's key host keeps `H` in memory once the
//! user's client has left it there (a *deposit*), and releases it only to
//! another attested host, for that user's desktop. The control plane carries
//! every message and is trusted with none.
//!
//! 1. **Deposit.** The client verifies the key host's attestation document for
//!    a fresh nonce, as for any host, and asks for a single-use deposit key
//!    ([`SealingKeyRequest`]). hostd answers with the key and the policy it
//!    releases by, signed with the attested certificate's key over the
//!    [`cache_transcript`] ([`SealingKeyResponse`]). The client checks both,
//!    and seals a [`CachedKey`], or nothing to withdraw, signed with the user
//!    key ([`SealedCachedKey`]). hostd answers with the owner's deposit as it
//!    now holds it, signed over the same transcript ([`CachedKeyResponse`]).
//! 2. **Release.** For an unattended wake, the control plane asks the key host
//!    for a nonce for the owner ([`ReleaseBeginRequest`]), fetches the target
//!    host's attestation document for it and a provision key for the deposit's
//!    desktop ([`provision`](crate::provision)), and hands both to the key host
//!    ([`ReleaseRequest`]). The key host verifies the target as a client would,
//!    by its own policy, and seals the provision request to the target's key.
//! 3. **Records.** The owner reads its deposit and the last releases of it,
//!    signed over a nonce of its own ([`RecordsRequest`], [`RecordsResponse`]).
//! 4. **Handoff.** At a release, the control plane has the old key host move
//!    all it holds to a new one. Each verifies the other for a nonce of its
//!    own: the new host signs a key for both nonces and its policy
//!    ([`TakeoverKeyRequest`], [`TakeoverKeyResponse`]); the old host checks
//!    it, seals its [`HandoffState`] to it, and signs a [`HandoffLink`] to the
//!    new host ([`HandoffRequest`], [`SealedHandoff`]), which opens it with its
//!    [`TakeoverKey`]. A client follows the links from the key host it pinned
//!    ([`follow`]).
//! 5. **Forgetting.** Once the control plane has deleted a desktop, it has the
//!    key host drop any deposit for it ([`ForgetRequest`]).
//!
//! As in [`api`](crate::api), signatures cover plain bytes: a domain,
//! fixed-length fields, and last any JSON exactly as sent.
//! [`SealingKeyResponse::seal`], [`SealingKeyResponse::check_answer`],
//! [`RecordsResponse::check`] and [`follow`] are the client's halves, and
//! [`SealingKey`], [`TakeoverKeyResponse::seal`] and [`TakeoverKey`] hostd's.

use dcap_qvl::QuoteCollateralV3;
use lexe_byte_array::ByteArray;
use lexe_crypto::{ed25519, hpke, rng::Crng};
use lexe_serde::{base64_or_bytes, hexstr_or_bytes};
use lexe_sha256::sha256;
use secrecy::{ExposeSecret, SecretVec};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_with::{DisplayFromStr, serde_as};

use crate::{
    attest::{AttestationDoc, Nonce},
    hostd_api::ContainerService,
    ids::{ContainerId, DataDiskId, InstanceId},
    keys::{HostSecret, UserPk, secret_json},
    log::{Floor, LogPolicy, ReleaseProof},
    measure::Sha256Digest,
    provision::ProvisionKeyResponse,
    session::{BadHostSig, HostSig},
};

/// The length of a user key's signature, which opens a sealed deposit.
const USER_SIG_LEN: usize = 64;

// --- Policy --- //

/// What a key host trusts the hosts it releases to by: the policy its image
/// bakes in. Tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TargetPolicy {
    /// A release proven to be in the release log. Its `floor` is not the key
    /// host's, which keeps its own.
    Log(LogPolicy),
    /// `hostd --platform none`'s fake evidence, which proves nothing.
    /// Development only: a key host on a real platform refuses it.
    Fake,
}

impl TargetPolicy {
    /// What transcripts commit to: SHA-256 of the policy's every field but
    /// the floor, each of fixed length or prefixed with its length.
    pub fn digest(&self) -> Sha256Digest {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud target policy v1";
        let mut bytes = DOMAIN_SEPARATOR.to_vec();
        match self {
            Self::Fake => bytes.push(0),
            Self::Log(policy) => {
                let LogPolicy {
                    allow_debug,
                    floor: _,
                    log_key,
                    log_name,
                    release_key,
                    witness_keys,
                    witness_threshold,
                } = policy;
                bytes.push(1);
                bytes.push(u8::from(*allow_debug));
                put_str(&mut bytes, log_name);
                bytes.extend_from_slice(log_key.as_slice());
                bytes.extend_from_slice(release_key.as_slice());
                bytes.extend_from_slice(
                    &(*witness_threshold as u64).to_be_bytes(),
                );
                bytes.extend_from_slice(
                    &(witness_keys.len() as u64).to_be_bytes(),
                );
                for witness in witness_keys {
                    put_str(&mut bytes, &witness.name);
                    bytes.extend_from_slice(witness.key.as_slice());
                }
            }
        }
        Sha256Digest::new(sha256::digest(&bytes).to_array())
    }
}

/// Appends `s`, prefixed with its length as a big-endian `u64`.
fn put_str(bytes: &mut Vec<u8>, s: &str) {
    bytes.extend_from_slice(&(s.len() as u64).to_be_bytes());
    bytes.extend_from_slice(s.as_bytes());
}

// --- Deposits --- //

/// `POST /keys/deposit/key` on the key host: a key to seal one deposit, or
/// withdrawal, by `owner` to.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SealingKeyRequest {
    pub owner: UserPk,
    /// The nonce the client verified the key host's attestation document
    /// with.
    pub nonce: Nonce,
}

/// hostd's answer to a [`SealingKeyRequest`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SealingKeyResponse {
    /// Opens one [`SealedCachedKey`] by the request's owner, within a minute.
    #[serde(rename = "deposit_pk")]
    pub sealing_pk: hpke::PublicKey,
    /// What the key host releases deposits to hosts by.
    pub policy: TargetPolicy,
    /// Over the [`cache_transcript`], by the key of the attested
    /// certificate.
    pub sig: HostSig,
}

/// A user's host secret, and the desktop it may be released for: the one
/// with these ids, with this tenant service. Never formats its data disk.
#[derive(Debug, Serialize, Deserialize)]
pub struct CachedKey {
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    pub host_secret: HostSecret,
    pub service: Option<ContainerService>,
}

/// `POST /keys/deposit` on the key host: the owner's [`CachedKey`], or nothing
/// to withdraw it, sealed to the owner's deposit key.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SealedCachedKey {
    /// Whose deposit key opens `sealed`, and whose deposit it is.
    pub owner: UserPk,
    /// HPKE's `enc || ct`, hex. The plaintext is the owner's signature (64
    /// bytes, see [`Self::signed_message`]), then the JSON of an
    /// `Option<CachedKey>`.
    #[serde(with = "hexstr_or_bytes")]
    pub sealed: Vec<u8>,
}

/// A deposit as the key host holds it: what it binds, never the secret.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CachedKeyState {
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    /// Its tenant service's name, if it has one.
    pub service: Option<String>,
    /// When the key host took it, in seconds since the Unix epoch.
    #[serde(rename = "deposited_at")]
    pub cached_at: u64,
    /// When the key host drops it, unreleased, in seconds since the Unix
    /// epoch.
    pub expires_at: u64,
}

/// The key host's answer to a [`SealedCachedKey`]: the owner's deposit as it
/// now holds it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CachedKeyResponse {
    /// The JSON of an `Option<CachedKeyState>`: the exact string signed.
    pub state: String,
    /// Over [`Self::signed_message`], by the key of the attested
    /// certificate.
    pub sig: HostSig,
}

/// hostd's single-use key for one deposit by one owner.
#[derive(Debug)]
pub struct SealingKey {
    request: SealingKeyRequest,
    policy: Sha256Digest,
    key_pair: hpke::KeyPair,
}

/// Why the client didn't seal a deposit, or refused the answer to one.
#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("The KMS host's signature does not verify")]
    BadSig,
    #[error("The KMS host releases by another policy than this client's")]
    OtherPolicy,
    #[error("The user key is not the sealing key's owner")]
    NotOwner,
    #[error("Failed to seal the cached key: {0}")]
    Hpke(#[from] hpke::Error),
    #[error("Malformed cached key state")]
    Malformed,
    #[error("The KMS host holds another cached key than this one")]
    OtherState,
}

/// Why hostd refused a sealed deposit.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("The sealing key is another owner's")]
    OtherOwner,
    #[error("The sealed cached key does not open with the sealing key")]
    Hpke(#[from] hpke::Error),
    /// Without serde's message, which may quote the deposit.
    #[error("Malformed cached key")]
    Malformed,
    #[error("The owner did not sign the cached key")]
    BadUserSig,
}

/// What the key host signs for a deposit key, and its deposit's HPKE `info`:
/// the domain, the attestation nonce, the owner, the deposit key and the
/// key host's [`TargetPolicy::digest`]. Every field has a fixed length.
pub fn cache_transcript(
    request: &SealingKeyRequest,
    sealing_pk: &hpke::PublicKey,
    policy: &Sha256Digest,
) -> Vec<u8> {
    const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud deposit v1";
    [
        DOMAIN_SEPARATOR,
        request.nonce.as_slice(),
        request.owner.as_slice(),
        sealing_pk.as_slice(),
        policy.as_slice(),
    ]
    .concat()
}

impl SealingKeyResponse {
    /// The client's half: checks that `host_pk`, the attested certificate's
    /// key (an uncompressed SEC1 P-256 point), signed this answer to
    /// `request`, and, for a deposit, that the key host releases by
    /// `trusted`, the policy the client trusts hosts by; a withdrawal may go
    /// to any. Then seals `cached_key`, or nothing to withdraw, signed by
    /// `user_key`, the request's owner.
    pub fn seal(
        &self,
        rng: &mut impl Crng,
        request: &SealingKeyRequest,
        host_pk: &[u8],
        trusted: &TargetPolicy,
        user_key: &ed25519::KeyPair,
        cached_key: Option<&CachedKey>,
    ) -> Result<SealedCachedKey, CacheError> {
        let transcript = self.check(request, host_pk)?;
        if cached_key.is_some() && self.policy.digest() != trusted.digest() {
            return Err(CacheError::OtherPolicy);
        }
        if UserPk::from(*user_key.public_key()) != request.owner {
            return Err(CacheError::NotOwner);
        }

        // Every buffer that holds the host secret is zeroized on drop.
        let json = secret_json(&cached_key);
        let json = json.expose_secret();
        let message =
            SecretVec::new(SealedCachedKey::signed_message(&transcript, json));
        let user_sig = user_key.sign_raw(message.expose_secret());
        let mut plaintext = Vec::with_capacity(USER_SIG_LEN + json.len());
        plaintext.extend_from_slice(user_sig.as_slice());
        plaintext.extend_from_slice(json);
        let plaintext = SecretVec::new(plaintext);

        let sealed = self.sealing_pk.seal(
            rng,
            &transcript,
            &[],
            plaintext.expose_secret(),
        )?;
        Ok(SealedCachedKey {
            owner: request.owner,
            sealed,
        })
    }

    /// The client's half of the key host's answer to the deposit it sealed
    /// to this key: checks that `host_pk` signed `answer` over the transcript,
    /// and that the key host now holds `cached`, or nothing for a
    /// withdrawal. Returns the deposit's state.
    pub fn check_answer(
        &self,
        request: &SealingKeyRequest,
        host_pk: &[u8],
        answer: &CachedKeyResponse,
        cached: Option<&CachedKey>,
    ) -> Result<Option<CachedKeyState>, CacheError> {
        let transcript = self.check(request, host_pk)?;
        let message =
            CachedKeyResponse::signed_message(&transcript, &answer.state);
        answer
            .sig
            .verify(host_pk, &message)
            .map_err(|_| CacheError::BadSig)?;
        let state =
            serde_json::from_str::<Option<CachedKeyState>>(&answer.state)
                .map_err(|_| CacheError::Malformed)?;

        let holds = match (&state, cached) {
            (None, None) => true,
            (Some(state), Some(cached_key)) =>
                state.instance_id == cached_key.instance_id
                    && state.data_disk_id == cached_key.data_disk_id
                    && state.service.as_deref()
                        == cached_key
                            .service
                            .as_ref()
                            .map(ContainerService::name),
            _ => false,
        };
        if !holds {
            return Err(CacheError::OtherState);
        }
        Ok(state)
    }

    /// Checks that `host_pk` signed this answer to `request`, and returns the
    /// transcript.
    fn check(
        &self,
        request: &SealingKeyRequest,
        host_pk: &[u8],
    ) -> Result<Vec<u8>, CacheError> {
        let policy = self.policy.digest();
        let transcript = cache_transcript(request, &self.sealing_pk, &policy);
        self.sig
            .verify(host_pk, &transcript)
            .map_err(|_| CacheError::BadSig)?;
        Ok(transcript)
    }
}

impl SealedCachedKey {
    /// What the owner signs: the domain, the deposit key's transcript, then
    /// the deposit's JSON as sealed.
    pub fn signed_message(transcript: &[u8], json: &[u8]) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud/deposit/v1";
        [DOMAIN_SEPARATOR, transcript, json].concat()
    }
}

impl CachedKeyResponse {
    /// What the key host signs: the domain, the deposit key's transcript,
    /// then the state as sent.
    pub fn signed_message(transcript: &[u8], state: &str) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud deposit state v1";
        [DOMAIN_SEPARATOR, transcript, state.as_bytes()].concat()
    }
}

impl SealingKey {
    /// A fresh key for `request`, for a key host that releases by `policy`.
    pub fn new(
        rng: &mut impl Crng,
        request: SealingKeyRequest,
        policy: &TargetPolicy,
    ) -> Self {
        Self {
            request,
            policy: policy.digest(),
            key_pair: hpke::KeyPair::from_rng(rng),
        }
    }

    pub fn owner(&self) -> &UserPk {
        &self.request.owner
    }

    /// What the certificate's key signs for this key.
    pub fn transcript(&self) -> Vec<u8> {
        let sealing_pk = self.key_pair.public_key();
        cache_transcript(&self.request, sealing_pk, &self.policy)
    }

    /// hostd's answer, with `policy`, which this key was made for, and `sig`
    /// over the [`Self::transcript`].
    pub fn response(
        &self,
        policy: TargetPolicy,
        sig: HostSig,
    ) -> SealingKeyResponse {
        debug_assert_eq!(policy.digest(), self.policy);
        SealingKeyResponse {
            sealing_pk: *self.key_pair.public_key(),
            policy,
            sig,
        }
    }

    /// hostd's half: opens `sealed`, which this key's owner must have signed.
    /// Consumes the key, which opens one deposit. Returns the deposit, or
    /// `None` for a withdrawal.
    pub fn open(
        self,
        sealed: &SealedCachedKey,
    ) -> Result<Option<CachedKey>, OpenError> {
        if sealed.owner != self.request.owner {
            return Err(OpenError::OtherOwner);
        }
        let transcript = self.transcript();
        let plaintext = SecretVec::new(self.key_pair.open(
            &transcript,
            &[],
            &sealed.sealed,
        )?);
        let (user_sig, json) = plaintext
            .expose_secret()
            .split_at_checked(USER_SIG_LEN)
            .ok_or(OpenError::Malformed)?;

        let user_sig = ed25519::Signature::try_from(user_sig)
            .map_err(|_| OpenError::Malformed)?;
        let message =
            SecretVec::new(SealedCachedKey::signed_message(&transcript, json));
        ed25519::verify::signed_bytes_by_signer(
            self.request.owner.as_ed25519(),
            message.expose_secret(),
            &user_sig,
        )
        .map_err(|_| OpenError::BadUserSig)?;
        serde_json::from_slice::<Option<CachedKey>>(json)
            .map_err(|_| OpenError::Malformed)
    }
}

// --- Records --- //

/// `POST /keys/records` on the key host: the owner's deposit and the last
/// releases of it, for a fresh nonce, signed by the owner.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecordsRequest {
    pub owner: UserPk,
    /// The nonce the client verified the key host's attestation document
    /// with.
    pub nonce: Nonce,
    /// The owner's signature over the domain `lexe.cloud/records/v1`, the
    /// nonce and the owner. Hex.
    #[serde_as(as = "DisplayFromStr")]
    pub user_sig: ed25519::Signature,
}

/// What the key host holds and did for an owner.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Records {
    #[serde(rename = "deposit")]
    pub cached_key: Option<CachedKeyState>,
    /// The last releases of the owner's deposits, oldest first.
    pub releases: Vec<ReleaseRecord>,
}

/// A release of an owner's host secret to a host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReleaseRecord {
    /// When the key host sealed it, in seconds since the Unix epoch.
    pub at: u64,
    /// The release the host proved it runs.
    pub release: semver::Version,
    /// The host's VM: the SHA-256 of its vTPM's AK certificate.
    pub host: Sha256Digest,
    /// The tenant it provisioned, new at that wake.
    #[serde(rename = "tenant_id")]
    pub container_id: ContainerId,
}

/// The key host's answer to a [`RecordsRequest`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecordsResponse {
    /// The JSON of the [`Records`]: the exact string signed.
    pub records: String,
    /// Over [`Self::signed_message`], by the key of the attested
    /// certificate.
    pub sig: HostSig,
}

/// Why the client refused a key host's records.
#[derive(Debug, thiserror::Error)]
pub enum RecordsError {
    #[error("The KMS host's signature does not verify")]
    BadSig,
    #[error("Malformed records")]
    Malformed,
}

impl RecordsRequest {
    /// The request for the records of `user_key`'s owner.
    pub fn sign(user_key: &ed25519::KeyPair, nonce: Nonce) -> Self {
        let owner = UserPk::from(*user_key.public_key());
        let message = Self::signed_message(&owner, &nonce);
        Self {
            owner,
            nonce,
            user_sig: user_key.sign_raw(&message),
        }
    }

    /// Whether the owner signed this request.
    pub fn verify(&self) -> Result<(), ed25519::InvalidSignature> {
        let message = Self::signed_message(&self.owner, &self.nonce);
        ed25519::verify::signed_bytes_by_signer(
            self.owner.as_ed25519(),
            &message,
            &self.user_sig,
        )
    }

    /// What the owner signs: the domain, the nonce and the owner.
    fn signed_message(owner: &UserPk, nonce: &Nonce) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud/records/v1";
        [DOMAIN_SEPARATOR, nonce.as_slice(), owner.as_slice()].concat()
    }
}

impl RecordsResponse {
    /// What the key host signs: the domain, the request's nonce and owner,
    /// then the records as sent.
    pub fn signed_message(request: &RecordsRequest, records: &str) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud records v1";
        [
            DOMAIN_SEPARATOR,
            request.nonce.as_slice(),
            request.owner.as_slice(),
            records.as_bytes(),
        ]
        .concat()
    }

    /// The client's half: checks that `host_pk`, the attested certificate's
    /// key, signed this answer to `request`, and returns the records.
    pub fn check(
        &self,
        request: &RecordsRequest,
        host_pk: &[u8],
    ) -> Result<Records, RecordsError> {
        let message = Self::signed_message(request, &self.records);
        self.sig
            .verify(host_pk, &message)
            .map_err(|_| RecordsError::BadSig)?;
        serde_json::from_str(&self.records).map_err(|_| RecordsError::Malformed)
    }
}

// --- Releases --- //

/// `POST /keys/release/begin` on the key host: a nonce to fetch the target's
/// attestation document with, for a release of `owner`'s deposit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReleaseBeginRequest {
    pub owner: UserPk,
}

/// The key host's answer to a [`ReleaseBeginRequest`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReleaseBeginResponse {
    /// For one [`ReleaseRequest`] for the owner, within a minute.
    pub nonce: Nonce,
}

/// `POST /keys/release` on the key host: release the owner's deposit to the
/// target host, which the key host verifies first. Answered with the
/// target's [`SealedProvisionRequest`](crate::provision::SealedProvisionRequest).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReleaseRequest {
    pub owner: UserPk,
    /// From the [`ReleaseBeginResponse`].
    pub nonce: Nonce,
    /// The tenant the target is to provision, new at this wake.
    #[serde(rename = "tenant_id")]
    pub container_id: ContainerId,
    pub target: TargetAttestation,
    /// The target's answer to a
    /// [`ProvisionKeyRequest`](crate::provision::ProvisionKeyRequest) for
    /// `container_id`, the deposit's instance and data disk, and `nonce`.
    pub provision_key: ProvisionKeyResponse,
}

/// What a key host verifies another host by, besides its own policy: the
/// host's document, and what the policy needs to check it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TargetAttestation {
    /// For the request's nonce, the verifying key host's.
    pub doc: AttestationDoc,
    /// The DER certificate the target presented, base64: the document
    /// binds its hash.
    #[serde(with = "base64_or_bytes")]
    pub tls_cert: Vec<u8>,
    /// Intel's collateral for the document's TD quote; `None` for fake
    /// evidence.
    pub collateral: Option<QuoteCollateralV3>,
    /// The proof that the release the document claims is in the release log;
    /// `None` for fake evidence.
    pub proof: Option<ReleaseProof>,
    /// Every revocation in the log, proven.
    #[serde(default)]
    pub revocations: Vec<ReleaseProof>,
}

// --- Handoffs --- //

/// hostd's certificate key, new at every start: the uncompressed SEC1 P-256
/// point, which signs what hostd answers the key service's clients.
/// Serialized as a 130-character hex string, as the CLI prints a key host's.
#[derive(Copy, Clone, Eq, PartialEq, Hash)]
pub struct CertKey([u8; 65]);

/// A key host as a client pins it: the certificate key of the hostd that
/// holds the deposit, and its VM.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct KmsHostId {
    pub cert_key: CertKey,
    /// The SHA-256 of its AK certificate.
    pub vm: Sha256Digest,
}

/// The new host's answer to `POST /keys/takeover/begin`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TakeoverBeginResponse {
    /// For one [`TakeoverKeyRequest`], within a minute: the old host's
    /// document answers it.
    pub nonce: Nonce,
}

/// The old host's answer to `POST /keys/handoff/begin`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HandoffBeginResponse {
    /// For one [`HandoffRequest`], within a minute: the new host's document
    /// answers it.
    pub nonce: Nonce,
}

/// `POST /keys/takeover/key` on the new host: a key for the old host to seal
/// all it holds to, once the new host has verified the old.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TakeoverKeyRequest {
    /// From the new host's [`TakeoverBeginResponse`].
    pub nonce: Nonce,
    /// From the old host's [`HandoffBeginResponse`].
    pub handoff_nonce: Nonce,
    /// The old host.
    pub source: TargetAttestation,
}

/// The new host's answer to a [`TakeoverKeyRequest`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TakeoverKeyResponse {
    /// Opens the old host's [`SealedHandoff`], within a minute.
    pub takeover_pk: hpke::PublicKey,
    /// Over the [`handoff_transcript`], by the key of the new host's attested
    /// certificate.
    pub sig: HostSig,
}

/// `POST /keys/handoff` on the old host: seal all it holds to the new host's
/// key, once it has verified the new host, and hold nothing. Answered with a
/// [`SealedHandoff`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HandoffRequest {
    /// From the old host's [`HandoffBeginResponse`].
    pub nonce: Nonce,
    /// From the new host's [`TakeoverBeginResponse`].
    pub takeover_nonce: Nonce,
    /// The new host.
    pub target: TargetAttestation,
    /// The new host's answer to the [`TakeoverKeyRequest`].
    pub key: TakeoverKeyResponse,
}

/// The old host's answer to a [`HandoffRequest`], which `POST
/// /keys/takeover` gives the new host.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SealedHandoff {
    /// HPKE's `enc || ct`, base64. The plaintext is the old host's signature
    /// (64 bytes, see [`HandoffState::signed_message`]), then the JSON of the
    /// [`HandoffState`].
    #[serde(with = "base64_or_bytes")]
    pub sealed: Vec<u8>,
    pub link: HandoffLink,
}

/// The new host's answer to a [`SealedHandoff`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TakeoverResponse {
    /// How many deposits it now holds.
    #[serde(rename = "deposits")]
    pub cached_keys: u64,
}

/// Everything a key host holds, as a handoff moves it. The next release's
/// hostd parses what this one seals, so here and in every type inside
/// (`ReleaseRecord`, `Floor` and `ContainerService` too), fields are added with
/// defaults, never renamed or removed.
#[derive(Debug, Serialize, Deserialize)]
pub struct HandoffState {
    /// The newest release and largest checkpoint the old host accepted.
    pub floor: Floor,
    /// The links that led to the old host, oldest first.
    pub links: Vec<HandoffLink>,
    pub owners: Vec<HandoffOwner>,
    pub hosts: Vec<HandoffHost>,
}

/// An owner with a deposit, or with records of one, as a handoff moves it.
/// Parsed by the next release, as [`HandoffState`] says.
#[derive(Debug, Serialize, Deserialize)]
pub struct HandoffOwner {
    pub owner: UserPk,
    /// Boxed, as a key host holds it, so that the deposit stays where it is
    /// as the lists around it grow, and leaves no copy of its secret behind.
    #[serde(rename = "deposit")]
    pub cached_key: Option<Box<HeldCachedKey>>,
    /// The latest releases of its deposits, oldest first.
    pub records: Vec<ReleaseRecord>,
    /// How many seconds ago each release of its deposit within its limit's
    /// window was sealed.
    pub released: Vec<u64>,
}

/// A host's VM, as a handoff moves its limit. Parsed by the next release, as
/// [`HandoffState`] says.
#[derive(Debug, Serialize, Deserialize)]
pub struct HandoffHost {
    /// The SHA-256 of its AK certificate.
    pub host: Sha256Digest,
    /// How many seconds ago each release to it within its limit's window was
    /// sealed.
    pub released: Vec<u64>,
}

/// A deposit as a key host holds it: what its client sent, and when the key
/// host took it and drops it, in seconds since the Unix epoch, which a
/// handoff keeps. Parsed by the next release, as [`HandoffState`] says.
#[derive(Debug, Serialize, Deserialize)]
pub struct HeldCachedKey {
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    pub host_secret: HostSecret,
    pub service: Option<ContainerService>,
    #[serde(rename = "deposited_at")]
    pub cached_at: u64,
    pub expires_at: u64,
}

/// A key host's word that it moved all it held to another, and holds
/// nothing. A client follows these from the key host it pinned ([`follow`]).
/// Parsed by the next release, as [`HandoffState`] says.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HandoffLink {
    /// The old host's certificate key, which signed this.
    pub from: CertKey,
    /// The new host.
    pub to: KmsHostId,
    /// When the old host handed off, in seconds since the Unix epoch.
    pub at: u64,
    /// Over [`Self::signed_message`], by `from`.
    pub sig: HostSig,
}

/// `GET /keys/handoffs`: the links that led to a key host.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Handoffs {
    /// Those it took over, oldest first, then its own once it has handed off.
    pub links: Vec<HandoffLink>,
}

/// The new host's single-use key for a handoff from the old host it
/// verified.
#[derive(Debug)]
pub struct TakeoverKey {
    handoff_nonce: Nonce,
    takeover_nonce: Nonce,
    policy: Sha256Digest,
    key_pair: hpke::KeyPair,
    /// The old host's certificate key, which must sign what it seals here.
    source: CertKey,
}

/// Why a key host refused the other's part of a handoff.
#[derive(Debug, thiserror::Error)]
pub enum HandoffError {
    #[error("The other host's signature does not verify")]
    BadSig,
    #[error("The link is not the verified old host's, to this host")]
    OtherLink,
    #[error("Failed to seal or open the handoff: {0}")]
    Hpke(#[from] hpke::Error),
    /// Without serde's message, which may quote the state.
    #[error("Malformed handoff state")]
    Malformed,
}

/// What the new host signs for a takeover key, and the handoff's HPKE
/// `info`: the domain, the old host's nonce, the new host's, the takeover
/// key and the new host's [`TargetPolicy::digest`]. Every field has a fixed
/// length.
pub fn handoff_transcript(
    handoff_nonce: &Nonce,
    takeover_nonce: &Nonce,
    takeover_pk: &hpke::PublicKey,
    policy: &Sha256Digest,
) -> Vec<u8> {
    const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud handoff v1";
    [
        DOMAIN_SEPARATOR,
        handoff_nonce.as_slice(),
        takeover_nonce.as_slice(),
        takeover_pk.as_slice(),
        policy.as_slice(),
    ]
    .concat()
}

impl TakeoverKeyResponse {
    /// The old host's half: checks that `target_pk`, the new host's attested
    /// certificate key, signed this key for both nonces and for `policy`, the
    /// old host's own. Returns the transcript.
    pub fn check(
        &self,
        handoff_nonce: &Nonce,
        takeover_nonce: &Nonce,
        target_pk: &CertKey,
        policy: &TargetPolicy,
    ) -> Result<Vec<u8>, HandoffError> {
        let transcript = handoff_transcript(
            handoff_nonce,
            takeover_nonce,
            &self.takeover_pk,
            &policy.digest(),
        );
        self.sig
            .verify(target_pk.as_slice(), &transcript)
            .map_err(|_| HandoffError::BadSig)?;
        Ok(transcript)
    }

    /// The old host's half: seals `state`, signed with `sign`, the old host's
    /// certificate key, over the `transcript` [`Self::check`] returned.
    pub fn seal(
        &self,
        rng: &mut impl Crng,
        transcript: &[u8],
        state: &HandoffState,
        sign: impl FnOnce(&[u8]) -> HostSig,
    ) -> Result<Vec<u8>, HandoffError> {
        // Every buffer that holds a host secret is zeroized on drop.
        let json = secret_json(state);
        let json = json.expose_secret();
        let sig = {
            let message =
                SecretVec::new(HandoffState::signed_message(transcript, json));
            sign(message.expose_secret())
        };
        let mut plaintext = Vec::with_capacity(HostSig::LEN + json.len());
        plaintext.extend_from_slice(sig.as_slice());
        plaintext.extend_from_slice(json);
        let plaintext = SecretVec::new(plaintext);

        let sealed = self.takeover_pk.seal(
            rng,
            transcript,
            &[],
            plaintext.expose_secret(),
        )?;
        Ok(sealed)
    }
}

impl HandoffState {
    /// What the old host signs: the domain, the handoff transcript, then the
    /// state's JSON as sealed.
    pub fn signed_message(transcript: &[u8], json: &[u8]) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud handoff state v1";
        [DOMAIN_SEPARATOR, transcript, json].concat()
    }
}

impl HeldCachedKey {
    /// `cached_key`, taken at `cached_at`, until `expires_at`.
    pub fn new(cached_key: CachedKey, cached_at: u64, expires_at: u64) -> Self {
        let CachedKey {
            instance_id,
            data_disk_id,
            host_secret,
            service,
        } = cached_key;
        Self {
            instance_id,
            data_disk_id,
            host_secret,
            service,
            cached_at,
            expires_at,
        }
    }

    /// What it binds, without the secret.
    pub fn state(&self) -> CachedKeyState {
        CachedKeyState {
            instance_id: self.instance_id,
            data_disk_id: self.data_disk_id,
            service: self.service.as_ref().map(|s| s.name().to_owned()),
            cached_at: self.cached_at,
            expires_at: self.expires_at,
        }
    }
}

impl HandoffLink {
    /// What the old host signs: the domain, its certificate key, the new
    /// host's and its VM, and the time, 8 bytes big-endian.
    pub fn signed_message(from: &CertKey, to: &KmsHostId, at: u64) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud handoff link v1";
        [
            DOMAIN_SEPARATOR,
            from.as_slice(),
            to.cert_key.as_slice(),
            to.vm.as_slice(),
            &at.to_be_bytes(),
        ]
        .concat()
    }

    /// Checks that `from` signed this link: that it moved all it held to
    /// [`Self::to`].
    pub fn verify(&self, from: &CertKey) -> Result<(), BadHostSig> {
        if self.from != *from {
            return Err(BadHostSig);
        }
        let message = Self::signed_message(&self.from, &self.to, self.at);
        self.sig.verify(from.as_slice(), &message)
    }
}

impl TakeoverKey {
    /// A fresh key for a handoff from the old host whose certificate key is
    /// `source`, for both hosts' nonces, by a new host that releases by
    /// `policy`.
    pub fn new(
        rng: &mut impl Crng,
        handoff_nonce: Nonce,
        takeover_nonce: Nonce,
        policy: &TargetPolicy,
        source: CertKey,
    ) -> Self {
        Self {
            handoff_nonce,
            takeover_nonce,
            policy: policy.digest(),
            key_pair: hpke::KeyPair::from_rng(rng),
            source,
        }
    }

    /// What the certificate's key signs for this key.
    pub fn transcript(&self) -> Vec<u8> {
        handoff_transcript(
            &self.handoff_nonce,
            &self.takeover_nonce,
            self.key_pair.public_key(),
            &self.policy,
        )
    }

    /// The new host's answer, with `sig` over the [`Self::transcript`].
    pub fn response(&self, sig: HostSig) -> TakeoverKeyResponse {
        TakeoverKeyResponse {
            takeover_pk: *self.key_pair.public_key(),
            sig,
        }
    }

    /// The new host's half: opens `sealed`, whose state and link the old
    /// host must have signed, to the new host, `own`, by its certificate
    /// key. The key stays, so that it opens another if this fails.
    pub fn open(
        &self,
        sealed: &SealedHandoff,
        own: &CertKey,
    ) -> Result<HandoffState, HandoffError> {
        let transcript = self.transcript();
        let plaintext = SecretVec::new(self.key_pair.open(
            &transcript,
            &[],
            &sealed.sealed,
        )?);
        let (sig, json) = plaintext
            .expose_secret()
            .split_at_checked(HostSig::LEN)
            .ok_or(HandoffError::Malformed)?;

        let sig = HostSig::try_from_slice(sig)
            .map_err(|_| HandoffError::Malformed)?;
        let message =
            SecretVec::new(HandoffState::signed_message(&transcript, json));
        sig.verify(self.source.as_slice(), message.expose_secret())
            .map_err(|_| HandoffError::BadSig)?;
        let link = &sealed.link;
        link.verify(&self.source)
            .map_err(|_| HandoffError::OtherLink)?;
        if link.to.cert_key != *own {
            return Err(HandoffError::OtherLink);
        }
        serde_json::from_slice::<HandoffState>(json)
            .map_err(|_| HandoffError::Malformed)
    }
}

/// The client's half: the key host that `links` lead to from the one a
/// client pinned by its certificate key, as the last link names it. The walk
/// takes the link from `pinned`, which `pinned` must have signed, then the
/// link from the key that one names, signed by that key, and so on, ending
/// at a key from which no link starts. `None` if no link starts at
/// `pinned`, or if the links fork, to two hosts from one key, or loop, back
/// to a key already reached: a key host hands off once, to a new hostd.
pub fn follow(pinned: &CertKey, links: &[HandoffLink]) -> Option<KmsHostId> {
    let mut keys = vec![*pinned];
    let mut reached = None::<KmsHostId>;
    loop {
        let key = reached.as_ref().map_or(pinned, |id| &id.cert_key);
        let mut next = links
            .iter()
            .filter(|link| link.verify(key).is_ok())
            .map(|link| &link.to);
        let Some(to) = next.next() else {
            return reached;
        };
        let forks = next.any(|other| other != to);
        if forks || keys.contains(&to.cert_key) {
            return None;
        }
        keys.push(to.cert_key);
        reached = Some(*to);
    }
}

// --- Forgetting --- //

/// `POST /keys/forget` on the key host, with the control plane's token: drop
/// any deposit for each of these desktops, which the control plane deleted.
/// Answered with [`Empty`](crate::hostd_api::Empty), whether or not it held
/// one.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ForgetRequest {
    pub instance_ids: Vec<InstanceId>,
}

// serde implements its traits only for arrays of up to 32 elements.
impl Serialize for CertKey {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        hexstr_or_bytes::serialize(self.as_slice(), serializer)
    }
}

impl<'de> Deserialize<'de> for CertKey {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let bytes = hexstr_or_bytes::deserialize::<_, Vec<u8>>(deserializer)?;
        Self::try_from_vec(bytes).map_err(de::Error::custom)
    }
}

lexe_byte_array::impl_byte_array!(CertKey, 65);
lexe_byte_array::impl_fromstr_fromhex!(CertKey, 65);
lexe_byte_array::impl_debug_display_as_hex!(CertKey);

#[cfg(test)]
mod test {
    use lexe_crypto::rng::SysRng;
    use lexe_hex::hex;
    use ring::{
        rand::SystemRandom,
        signature::{
            ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _,
        },
    };
    use secrecy::Secret;

    use super::*;
    use crate::{keys::RootSecret, log::WitnessKey};

    fn root_secret(byte: u8) -> RootSecret {
        RootSecret::new(Secret::new([byte; 32]))
    }

    fn request(owner: u8) -> SealingKeyRequest {
        SealingKeyRequest {
            owner: root_secret(owner).derive_user_pk(),
            nonce: Nonce::new([4; 32]),
        }
    }

    fn policy() -> TargetPolicy {
        TargetPolicy::Log(LogPolicy {
            allow_debug: false,
            floor: None,
            log_key: *ed25519::KeyPair::for_test(1).public_key(),
            log_name: "example.com/releases".to_owned(),
            release_key: *ed25519::KeyPair::for_test(2).public_key(),
            witness_keys: vec![WitnessKey {
                name: "witness.example/w1".to_owned(),
                key: *ed25519::KeyPair::for_test(3).public_key(),
            }],
            witness_threshold: 1,
        })
    }

    fn cached_key(owner: u8) -> CachedKey {
        CachedKey {
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            host_secret: root_secret(owner).derive_host_secret(),
            service: Some(
                ContainerService::new(
                    "lexebot".to_owned(),
                    serde_json::json!({}),
                )
                .unwrap(),
            ),
        }
    }

    /// hostd's certificate key.
    struct Host {
        key: EcdsaKeyPair,
        rng: SystemRandom,
    }

    impl Host {
        fn new() -> Self {
            let rng = SystemRandom::new();
            let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
            let key =
                EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap();
            Self { key, rng }
        }

        fn pk(&self) -> &[u8] {
            self.key.public_key().as_ref()
        }

        fn cert_key(&self) -> CertKey {
            CertKey::try_from_slice(self.pk()).unwrap()
        }

        fn sign(&self, message: &[u8]) -> HostSig {
            let sig = self.key.sign(&self.rng, message).unwrap();
            HostSig::try_from_slice(sig.as_ref()).unwrap()
        }

        /// A deposit key for `request`, and hostd's signed answer.
        fn issue(
            &self,
            request: SealingKeyRequest,
        ) -> (SealingKey, SealingKeyResponse) {
            let key = SealingKey::new(&mut SysRng::new(), request, &policy());
            let response = key.response(policy(), self.sign(&key.transcript()));
            (key, response)
        }

        /// hostd's answer to a deposit opened with `key`, holding `state`.
        fn answer(
            &self,
            key: &SealingKey,
            state: Option<&CachedKeyState>,
        ) -> CachedKeyResponse {
            let state = serde_json::to_string(&state).unwrap();
            let message =
                CachedKeyResponse::signed_message(&key.transcript(), &state);
            CachedKeyResponse {
                sig: self.sign(&message),
                state,
            }
        }
    }

    fn seal(
        host: &Host,
        response: &SealingKeyResponse,
        owner: u8,
        cached_key: Option<&CachedKey>,
    ) -> Result<SealedCachedKey, CacheError> {
        let user_key = root_secret(owner).derive_user_key_pair();
        let rng = &mut SysRng::new();
        let request = request(owner);
        response.seal(
            rng,
            &request,
            host.pk(),
            &policy(),
            &user_key,
            cached_key,
        )
    }

    fn state_of(cached_key: &CachedKey) -> CachedKeyState {
        CachedKeyState {
            instance_id: cached_key.instance_id,
            data_disk_id: cached_key.data_disk_id,
            service: cached_key.service.as_ref().map(|s| s.name().to_owned()),
            cached_at: 1,
            expires_at: 2,
        }
    }

    /// Pins the wire formats, which the relay, the web client and the
    /// control plane read.
    #[test]
    fn json_snapshots() {
        let owner = "05".repeat(32);
        let key_request = serde_json::json!({
            "owner": owner,
            "nonce": "04".repeat(32),
        });
        let parsed = serde_json::from_value::<SealingKeyRequest>(key_request);
        assert_eq!(parsed.unwrap().nonce, Nonce::new([4; 32]));

        let response = SealingKeyResponse {
            sealing_pk: hpke::PublicKey::from_array([6; 32]),
            policy: TargetPolicy::Fake,
            sig: HostSig::new([7; 64]),
        };
        let json = serde_json::json!({
            "deposit_pk": "06".repeat(32),
            "policy": { "kind": "fake" },
            "sig": "07".repeat(64),
        });
        assert_eq!(serde_json::to_value(&response).unwrap(), json);
        let parsed = serde_json::from_value::<SealingKeyResponse>(json);
        assert_eq!(parsed.unwrap(), response);

        let TargetPolicy::Log(log) = policy() else {
            unreachable!()
        };
        let json = serde_json::to_value(policy()).unwrap();
        assert_eq!(json["kind"], "log");
        assert_eq!(json["log_name"], log.log_name);
        let parsed = serde_json::from_value::<TargetPolicy>(json).unwrap();
        assert_eq!(parsed, policy());

        let cached_key = serde_json::to_value(Some(cached_key(1))).unwrap();
        assert_eq!(
            cached_key,
            serde_json::json!({
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "host_secret": hex::encode(
                    root_secret(1).derive_host_secret().expose_secret()
                ),
                "service": { "name": "lexebot", "config": {} },
            }),
        );

        let record = ReleaseRecord {
            at: 9,
            release: semver::Version::new(0, 0, 7),
            host: Sha256Digest::new([8; 32]),
            container_id: ContainerId::from_array([1; 16]),
        };
        let json = serde_json::json!({
            "at": 9,
            "release": "0.0.7",
            "host": "08".repeat(32),
            "tenant_id": "01".repeat(16),
        });
        assert_eq!(serde_json::to_value(&record).unwrap(), json);

        let state = CachedKeyState {
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            service: Some("lexebot".to_owned()),
            cached_at: 1,
            expires_at: 2,
        };
        let records = Records {
            cached_key: Some(state),
            releases: vec![record],
        };
        let json = serde_json::json!({
            "deposit": {
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "service": "lexebot",
                "deposited_at": 1,
                "expires_at": 2,
            },
            "releases": [json],
        });
        assert_eq!(serde_json::to_value(&records).unwrap(), json);
        let parsed = serde_json::from_value::<Records>(json).unwrap();
        assert_eq!(parsed, records);
    }

    /// Pins the transcript and the policy's digest, which hostd and every
    /// client compute. The digests were recomputed independently with
    /// Python's `hashlib`, and the test keys with `openssl pkey`.
    #[test]
    fn transcript_snapshot() {
        let pk = hpke::PublicKey::from_array([6; 32]);
        let digest = Sha256Digest::new([9; 32]);
        let expected = [
            b"lexe.cloud deposit v1".as_slice(),
            &[4; 32],
            request(1).owner.as_slice(),
            &[6; 32],
            &[9; 32],
        ]
        .concat();
        assert_eq!(cache_transcript(&request(1), &pk, &digest), expected);
        let signed = |domain: &[u8]| [domain, b"t", b"{}"].concat();
        assert_eq!(
            SealedCachedKey::signed_message(b"t", b"{}"),
            signed(b"lexe.cloud/deposit/v1"),
        );
        assert_eq!(
            CachedKeyResponse::signed_message(b"t", "{}"),
            signed(b"lexe.cloud deposit state v1"),
        );

        assert_eq!(
            TargetPolicy::Fake.digest().to_string(),
            "1ad0bf80f63552cdc2866bb6871f05cd7c16b80063c4e67c198818691ff87d6b",
        );
        assert_eq!(
            policy().digest().to_string(),
            "1019016c755be492b169cb60f6b1c2e3c4bd1da73c6245d6add52b2430883e3e",
        );
    }

    /// Every field of a log policy but its floor changes its digest.
    #[test]
    fn policy_digest_covers_all_but_the_floor() {
        let TargetPolicy::Log(log) = policy() else {
            unreachable!()
        };
        let digest = policy().digest();
        let floor = crate::log::Floor {
            tree_size: 3,
            version: semver::Version::new(0, 0, 3),
        };
        let with_floor = LogPolicy {
            floor: Some(floor),
            ..log.clone()
        };
        assert_eq!(TargetPolicy::Log(with_floor).digest(), digest);

        let other_key = *ed25519::KeyPair::for_test(9).public_key();
        let others = [
            LogPolicy {
                allow_debug: true,
                ..log.clone()
            },
            LogPolicy {
                log_key: other_key,
                ..log.clone()
            },
            LogPolicy {
                log_name: "example.com/other".to_owned(),
                ..log.clone()
            },
            LogPolicy {
                release_key: other_key,
                ..log.clone()
            },
            LogPolicy {
                witness_keys: Vec::new(),
                ..log.clone()
            },
            LogPolicy {
                witness_threshold: 0,
                ..log.clone()
            },
        ];
        for other in others {
            assert_ne!(TargetPolicy::Log(other).digest(), digest);
        }
        assert_ne!(TargetPolicy::Fake.digest(), digest);
    }

    /// The client's half seals what hostd's half opens, and checks the
    /// answer: a deposit, then a withdrawal.
    #[test]
    fn cached_keys_and_withdrawals_open_with_their_key() {
        let host = Host::new();
        let cached_key = cached_key(1);

        let (key, response) = host.issue(request(1));
        let sealed = seal(&host, &response, 1, Some(&cached_key)).unwrap();
        let answer = host.answer(&key, Some(&state_of(&cached_key)));
        let opened = key.open(&sealed).unwrap().unwrap();
        assert_eq!(opened.instance_id, cached_key.instance_id);
        assert_eq!(opened.data_disk_id, cached_key.data_disk_id);
        assert_eq!(opened.service, cached_key.service);
        assert_eq!(
            opened.host_secret.expose_secret(),
            cached_key.host_secret.expose_secret(),
        );
        let state = response
            .check_answer(&request(1), host.pk(), &answer, Some(&cached_key))
            .unwrap();
        assert_eq!(state, Some(state_of(&cached_key)));

        let (key, response) = host.issue(request(1));
        let sealed = seal(&host, &response, 1, None).unwrap();
        let answer = host.answer(&key, None);
        assert!(key.open(&sealed).unwrap().is_none());
        let state =
            response.check_answer(&request(1), host.pk(), &answer, None);
        assert_eq!(state.unwrap(), None);
    }

    /// The client seals only to a key the attested host signed for its
    /// request, under the policy it trusts, as the key's owner.
    #[test]
    fn the_client_checks_the_sealing_key() {
        let host = Host::new();
        let cached_key = cached_key(1);
        let (_, response) = host.issue(request(1));
        seal(&host, &response, 1, Some(&cached_key)).unwrap();

        // Another host's signature, another key or policy, or another
        // owner's or nonce's key.
        let other_host = Host::new();
        let (_, forged) = other_host.issue(request(1));
        let mut other_key = response.clone();
        other_key.sealing_pk =
            *hpke::KeyPair::from_rng(&mut SysRng::new()).public_key();
        let mut fake = response.clone();
        fake.policy = TargetPolicy::Fake;
        let (_, other_owner) = host.issue(request(2));
        let other_nonce = SealingKeyRequest {
            nonce: Nonce::new([9; 32]),
            ..request(1)
        };
        let (_, other_nonce) = host.issue(other_nonce);
        for tampered in [forged, other_key, fake, other_owner, other_nonce] {
            let err = seal(&host, &tampered, 1, Some(&cached_key)).unwrap_err();
            assert!(matches!(err, CacheError::BadSig), "{err}");
        }

        // A key host that releases by another policy than the client's
        // takes no deposit from it, but may take a withdrawal.
        let user_key = root_secret(1).derive_user_key_pair();
        let rng = &mut SysRng::new();
        let fake = &TargetPolicy::Fake;
        let err = response
            .seal(
                rng,
                &request(1),
                host.pk(),
                fake,
                &user_key,
                Some(&cached_key),
            )
            .unwrap_err();
        assert!(matches!(err, CacheError::OtherPolicy), "{err}");
        response
            .seal(rng, &request(1), host.pk(), fake, &user_key, None)
            .unwrap();

        // Another user's key.
        let other_user = root_secret(2).derive_user_key_pair();
        let trusted = &policy();
        let err = response
            .seal(rng, &request(1), host.pk(), trusted, &other_user, None)
            .unwrap_err();
        assert!(matches!(err, CacheError::NotOwner), "{err}");
    }

    /// hostd opens a deposit once, only with its own key and only signed by
    /// the key's owner.
    #[test]
    fn hostd_opens_only_its_owners_cached_keys() {
        let host = Host::new();
        let cached_key = cached_key(1);

        // Another key, even for the same owner.
        let (_, response) = host.issue(request(1));
        let sealed = seal(&host, &response, 1, Some(&cached_key)).unwrap();
        let (other, _) = host.issue(request(1));
        let err = other.open(&sealed).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");

        // Named for another owner, or tampered with.
        let (key, response) = host.issue(request(1));
        let mut other_owner =
            seal(&host, &response, 1, Some(&cached_key)).unwrap();
        other_owner.owner = request(2).owner;
        let err = key.open(&other_owner).unwrap_err();
        assert!(matches!(err, OpenError::OtherOwner), "{err}");
        let (key, response) = host.issue(request(1));
        let mut tampered =
            seal(&host, &response, 1, Some(&cached_key)).unwrap();
        tampered.sealed[40] ^= 1;
        let err = key.open(&tampered).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");

        // Sealed to the key, but signed by someone else: as another user, or
        // a host that had the owner's host secret, would.
        let (key, _) = host.issue(request(1));
        let json = serde_json::to_vec(&Some(&cached_key)).unwrap();
        let message = SealedCachedKey::signed_message(&key.transcript(), &json);
        let forger = root_secret(2).derive_user_key_pair();
        let plaintext =
            [forger.sign_raw(&message).as_slice(), json.as_slice()].concat();
        let sealed = key
            .key_pair
            .public_key()
            .seal(&mut SysRng::new(), &key.transcript(), &[], &plaintext)
            .unwrap();
        let forged = SealedCachedKey {
            owner: request(1).owner,
            sealed,
        };
        let err = key.open(&forged).unwrap_err();
        assert!(matches!(err, OpenError::BadUserSig), "{err}");

        // The owner's signature for another key's transcript.
        let (key, _) = host.issue(request(1));
        let (other, _) = host.issue(request(1));
        let message =
            SealedCachedKey::signed_message(&other.transcript(), &json);
        let owner = root_secret(1).derive_user_key_pair();
        let plaintext =
            [owner.sign_raw(&message).as_slice(), json.as_slice()].concat();
        let sealed = key
            .key_pair
            .public_key()
            .seal(&mut SysRng::new(), &key.transcript(), &[], &plaintext)
            .unwrap();
        let replayed = SealedCachedKey {
            owner: request(1).owner,
            sealed,
        };
        let err = key.open(&replayed).unwrap_err();
        assert!(matches!(err, OpenError::BadUserSig), "{err}");
    }

    /// The client accepts only the attested host's answer for its own
    /// deposit, holding what it sent.
    #[test]
    fn the_client_checks_the_answer() {
        let host = Host::new();
        let cached_key = cached_key(1);
        let state = state_of(&cached_key);
        let (key, response) = host.issue(request(1));
        let check = |answer: &CachedKeyResponse, cached| {
            response.check_answer(&request(1), host.pk(), answer, cached)
        };
        check(&host.answer(&key, Some(&state)), Some(&cached_key)).unwrap();

        // Signed by another host, or for another key's transcript.
        let other_host = Host::new();
        let forged = other_host.answer(&key, Some(&state));
        let (other_key, _) = host.issue(request(1));
        let other_transcript = host.answer(&other_key, Some(&state));
        for answer in [forged, other_transcript] {
            let err = check(&answer, Some(&cached_key)).unwrap_err();
            assert!(matches!(err, CacheError::BadSig), "{err}");
        }

        // An answer that the key host dropped the withdrawal, or holds other
        // ids or another service.
        let err = check(&host.answer(&key, Some(&state)), None).unwrap_err();
        assert!(matches!(err, CacheError::OtherState), "{err}");
        let err =
            check(&host.answer(&key, None), Some(&cached_key)).unwrap_err();
        assert!(matches!(err, CacheError::OtherState), "{err}");
        let other_ids = CachedKeyState {
            data_disk_id: DataDiskId::from_array([9; 16]),
            ..state.clone()
        };
        let no_service = CachedKeyState {
            service: None,
            ..state.clone()
        };
        for other in [other_ids, no_service] {
            let answer = host.answer(&key, Some(&other));
            let err = check(&answer, Some(&cached_key)).unwrap_err();
            assert!(matches!(err, CacheError::OtherState), "{err}");
        }
    }

    /// Only the owner signs a records request, and the client accepts only
    /// the attested host's answer to it.
    #[test]
    fn records_are_the_owners_and_the_hosts() {
        let user_key = root_secret(1).derive_user_key_pair();
        let request = RecordsRequest::sign(&user_key, Nonce::new([4; 32]));
        request.verify().unwrap();
        let other_owner = RecordsRequest {
            owner: root_secret(2).derive_user_pk(),
            ..request.clone()
        };
        let other_nonce = RecordsRequest {
            nonce: Nonce::new([9; 32]),
            ..request.clone()
        };
        other_owner.verify().unwrap_err();
        other_nonce.verify().unwrap_err();

        let host = Host::new();
        let records = Records {
            cached_key: Some(state_of(&cached_key(1))),
            releases: Vec::new(),
        };
        let json = serde_json::to_string(&records).unwrap();
        let answer = |host: &Host, request: &RecordsRequest| RecordsResponse {
            sig: host.sign(&RecordsResponse::signed_message(request, &json)),
            records: json.clone(),
        };
        let checked = answer(&host, &request).check(&request, host.pk());
        assert_eq!(checked.unwrap(), records);

        // Another host's, or an answer to another nonce.
        let forged = answer(&Host::new(), &request);
        let stale = answer(&host, &other_nonce);
        for answer in [forged, stale] {
            let err = answer.check(&request, host.pk()).unwrap_err();
            assert!(matches!(err, RecordsError::BadSig), "{err}");
        }
    }

    // --- Handoffs --- //

    /// The old host's handoff nonce.
    fn handoff_nonce() -> Nonce {
        Nonce::new([4; 32])
    }

    /// The new host's takeover nonce.
    fn takeover_nonce() -> Nonce {
        Nonce::new([5; 32])
    }

    /// `from`'s link to `to`, on VM `08…`, at `at`.
    fn link(from: &Host, to: &Host, at: u64) -> HandoffLink {
        let to = KmsHostId {
            cert_key: to.cert_key(),
            vm: Sha256Digest::new([8; 32]),
        };
        let message = HandoffLink::signed_message(&from.cert_key(), &to, at);
        HandoffLink {
            from: from.cert_key(),
            to,
            at,
            sig: from.sign(&message),
        }
    }

    fn record() -> ReleaseRecord {
        ReleaseRecord {
            at: 9,
            release: semver::Version::new(0, 0, 7),
            host: Sha256Digest::new([8; 32]),
            container_id: ContainerId::from_array([1; 16]),
        }
    }

    /// Owner 1's deposit and record, and a host's release, 5 seconds ago.
    fn handoff_state() -> HandoffState {
        HandoffState {
            floor: crate::log::Floor {
                tree_size: 3,
                version: semver::Version::new(0, 0, 7),
            },
            links: Vec::new(),
            owners: vec![HandoffOwner {
                owner: request(1).owner,
                cached_key: Some(Box::new(HeldCachedKey::new(
                    cached_key(1),
                    1,
                    2,
                ))),
                records: vec![record()],
                released: vec![5],
            }],
            hosts: vec![HandoffHost {
                host: Sha256Digest::new([8; 32]),
                released: vec![5],
            }],
        }
    }

    /// The new host's key for a handoff from `old`, and its signed answer.
    fn takeover_key(
        new: &Host,
        old: &Host,
    ) -> (TakeoverKey, TakeoverKeyResponse) {
        let key = TakeoverKey::new(
            &mut SysRng::new(),
            handoff_nonce(),
            takeover_nonce(),
            &policy(),
            old.cert_key(),
        );
        let response = key.response(new.sign(&key.transcript()));
        (key, response)
    }

    /// The old host's half: `state`, sealed to the key in `response` once
    /// `new` checks as its signer, and the old host's link to `new`.
    fn hand_off(
        old: &Host,
        new: &Host,
        response: &TakeoverKeyResponse,
        state: &HandoffState,
    ) -> SealedHandoff {
        let transcript = response
            .check(
                &handoff_nonce(),
                &takeover_nonce(),
                &new.cert_key(),
                &policy(),
            )
            .unwrap();
        let rng = &mut SysRng::new();
        let sealed = response
            .seal(rng, &transcript, state, |message| old.sign(message))
            .unwrap();
        SealedHandoff {
            sealed,
            link: link(old, new, 9),
        }
    }

    /// Pins the handoff's wire formats, which the control plane carries and
    /// the clients read.
    #[test]
    fn handoff_json_snapshots() {
        let key_request = serde_json::json!({
            "nonce": "05".repeat(32),
            "handoff_nonce": "04".repeat(32),
            "source": {
                "doc": serde_json::from_str::<serde_json::Value>(
                    include_str!("../../attest/tests/fixtures/azure-3-doc.json")
                ).unwrap(),
                "tls_cert": "AAE=",
                "collateral": null,
                "proof": null,
            },
        });
        let parsed = serde_json::from_value::<TakeoverKeyRequest>(key_request);
        let parsed = parsed.unwrap();
        assert_eq!(parsed.nonce, takeover_nonce());
        assert_eq!(parsed.handoff_nonce, handoff_nonce());
        assert_eq!(parsed.source.tls_cert, [0, 1]);

        let response = TakeoverKeyResponse {
            takeover_pk: hpke::PublicKey::from_array([6; 32]),
            sig: HostSig::new([7; 64]),
        };
        let json = serde_json::json!({
            "takeover_pk": "06".repeat(32),
            "sig": "07".repeat(64),
        });
        assert_eq!(serde_json::to_value(&response).unwrap(), json);
        let begin = TakeoverBeginResponse {
            nonce: takeover_nonce(),
        };
        let json = serde_json::json!({ "nonce": "05".repeat(32) });
        assert_eq!(serde_json::to_value(begin).unwrap(), json);
        let begin = HandoffBeginResponse {
            nonce: handoff_nonce(),
        };
        let json = serde_json::json!({ "nonce": "04".repeat(32) });
        assert_eq!(serde_json::to_value(begin).unwrap(), json);
        let taken = TakeoverResponse { cached_keys: 3 };
        let json = serde_json::json!({ "deposits": 3 });
        assert_eq!(serde_json::to_value(taken).unwrap(), json);

        let link = HandoffLink {
            from: CertKey::from_array([1; 65]),
            to: KmsHostId {
                cert_key: CertKey::from_array([2; 65]),
                vm: Sha256Digest::new([3; 32]),
            },
            at: 9,
            sig: HostSig::new([7; 64]),
        };
        let link_json = serde_json::json!({
            "from": "01".repeat(65),
            "to": { "cert_key": "02".repeat(65), "vm": "03".repeat(32) },
            "at": 9,
            "sig": "07".repeat(64),
        });
        let sealed = SealedHandoff {
            sealed: vec![0, 1, 2],
            link: link.clone(),
        };
        let json = serde_json::json!({ "sealed": "AAEC", "link": link_json });
        assert_eq!(serde_json::to_value(&sealed).unwrap(), json);
        let parsed = serde_json::from_value::<SealedHandoff>(json).unwrap();
        assert_eq!(parsed, sealed);
        let handoffs = Handoffs { links: vec![link] };
        let json = serde_json::json!({ "links": [link_json] });
        assert_eq!(serde_json::to_value(&handoffs).unwrap(), json);

        let state = serde_json::to_value(handoff_state()).unwrap();
        let host_secret = root_secret(1).derive_host_secret();
        assert_eq!(
            state,
            serde_json::json!({
                "floor": { "tree_size": 3, "version": "0.0.7" },
                "links": [],
                "owners": [{
                    "owner": request(1).owner,
                    "deposit": {
                        "instance_id": "02".repeat(16),
                        "data_disk_id": "03".repeat(16),
                        "host_secret": hex::encode(host_secret.expose_secret()),
                        "service": { "name": "lexebot", "config": {} },
                        "deposited_at": 1,
                        "expires_at": 2,
                    },
                    "records": [serde_json::to_value(record()).unwrap()],
                    "released": [5],
                }],
                "hosts": [{ "host": "08".repeat(32), "released": [5] }],
            }),
        );
    }

    /// Pins the handoff's transcript and a link's signed message, which both
    /// hosts and every client compute.
    #[test]
    fn handoff_transcript_snapshot() {
        let pk = hpke::PublicKey::from_array([6; 32]);
        let digest = Sha256Digest::new([9; 32]);
        let expected = [
            b"lexe.cloud handoff v1".as_slice(),
            &[4; 32],
            &[5; 32],
            &[6; 32],
            &[9; 32],
        ]
        .concat();
        let transcript = handoff_transcript(
            &handoff_nonce(),
            &takeover_nonce(),
            &pk,
            &digest,
        );
        assert_eq!(transcript, expected);

        let to = KmsHostId {
            cert_key: CertKey::from_array([2; 65]),
            vm: Sha256Digest::new([3; 32]),
        };
        let message =
            HandoffLink::signed_message(&CertKey::from_array([1; 65]), &to, 9);
        let expected = [
            b"lexe.cloud handoff link v1".as_slice(),
            &[1; 65],
            &[2; 65],
            &[3; 32],
            &[0, 0, 0, 0, 0, 0, 0, 9],
        ]
        .concat();
        assert_eq!(message, expected);
    }

    /// The old host's half seals what the new host's key opens: the state,
    /// with every host secret, signed by the old host, and its link to the
    /// new host. A failed open leaves the key to open another.
    #[test]
    fn handoffs_open_with_the_takeover_key() {
        let (old, new) = (Host::new(), Host::new());
        let (key, response) = takeover_key(&new, &old);
        let mut tampered = hand_off(&old, &new, &response, &handoff_state());
        tampered.sealed[40] ^= 1;
        let err = key.open(&tampered, &new.cert_key()).unwrap_err();
        assert!(matches!(err, HandoffError::Hpke(_)), "{err}");

        let sealed = hand_off(&old, &new, &response, &handoff_state());
        let state = key.open(&sealed, &new.cert_key()).unwrap();
        assert_eq!(state.floor, handoff_state().floor);
        let [owner] = &state.owners[..] else {
            panic!("{state:?}");
        };
        assert_eq!(owner.owner, request(1).owner);
        assert_eq!(owner.records, vec![record()]);
        assert_eq!(owner.released, vec![5]);
        let held = owner.cached_key.as_ref().unwrap();
        assert_eq!(held.state(), state_of(&cached_key(1)));
        assert_eq!(held.service, cached_key(1).service);
        assert_eq!(
            held.host_secret.expose_secret(),
            cached_key(1).host_secret.expose_secret(),
        );
        assert_eq!(state.hosts[0].released, vec![5]);
    }

    /// The old host seals only to a key the attested new host signed for
    /// both nonces and the old host's own policy.
    #[test]
    fn the_old_host_checks_the_takeover_key() {
        let (old, new) = (Host::new(), Host::new());
        let (_, response) = takeover_key(&new, &old);
        let check = |response: &TakeoverKeyResponse,
                     handoff: Nonce,
                     takeover: Nonce,
                     policy: &TargetPolicy| {
            response.check(&handoff, &takeover, &new.cert_key(), policy)
        };
        let (h, t) = (handoff_nonce(), takeover_nonce());
        check(&response, h, t, &policy()).unwrap();

        // Signed by another key than the attested one, for other nonces, or
        // for another policy.
        let (_, forged) = takeover_key(&Host::new(), &old);
        let other = Nonce::new([9; 32]);
        let cases = [
            (forged, h, t, policy()),
            (response.clone(), other, t, policy()),
            (response.clone(), h, other, policy()),
            (response.clone(), t, h, policy()),
            (response, h, t, TargetPolicy::Fake),
        ];
        for (response, handoff, takeover, policy) in cases {
            let err = check(&response, handoff, takeover, &policy);
            let err = err.unwrap_err();
            assert!(matches!(err, HandoffError::BadSig), "{err}");
        }
    }

    /// The new host takes only a state and link the old host it verified
    /// signed, sealed to its own key, with the link to itself.
    #[test]
    fn the_new_host_opens_only_the_old_hosts_handoff() {
        let (old, new) = (Host::new(), Host::new());
        let (key, response) = takeover_key(&new, &old);
        let open = |sealed: &SealedHandoff| key.open(sealed, &new.cert_key());

        // The state sealed and signed by another host.
        let other = Host::new();
        let forged = hand_off(&other, &new, &response, &handoff_state());
        let err = open(&forged).unwrap_err();
        assert!(matches!(err, HandoffError::BadSig), "{err}");

        // A link from another key, to another host, or tampered with.
        let sealed = hand_off(&old, &new, &response, &handoff_state());
        let from_other = link(&other, &new, 9);
        let to_other = link(&old, &other, 9);
        let mut tampered = link(&old, &new, 9);
        tampered.at += 1;
        for link in [from_other, to_other, tampered] {
            let sealed = SealedHandoff {
                link,
                ..sealed.clone()
            };
            let err = open(&sealed).unwrap_err();
            assert!(matches!(err, HandoffError::OtherLink), "{err}");
        }

        // Sealed to another takeover key.
        let (_, other_key) = takeover_key(&new, &old);
        let sealed = hand_off(&old, &new, &other_key, &handoff_state());
        let err = open(&sealed).unwrap_err();
        assert!(matches!(err, HandoffError::Hpke(_)), "{err}");
    }

    /// `follow` walks the links from the pin, each verified by the key the
    /// walk reached, to the host the last names, and ends on any links:
    /// where none starts, or nowhere if they fork or loop.
    #[test]
    fn follow_walks_the_links_from_the_pin() {
        let [a, b, c, d] = [Host::new(), Host::new(), Host::new(), Host::new()];
        let pin = a.cert_key();
        let chain = [link(&c, &d, 3), link(&a, &b, 1), link(&b, &c, 2)];

        // A chain of three, in any order, from any key on it but the last.
        assert_eq!(follow(&pin, &chain), Some(chain[0].to));
        assert_eq!(follow(&c.cert_key(), &chain), Some(chain[0].to));
        assert_eq!(follow(&d.cert_key(), &chain), None);
        // No links, or none from the pin.
        assert_eq!(follow(&pin, &[]), None);
        assert_eq!(follow(&pin, &chain[..1]), None);
        // A repeated link is one link.
        let repeated = [link(&a, &b, 1), link(&a, &b, 1)];
        let to_b = Some(repeated[0].to);
        assert_eq!(follow(&pin, &repeated), to_b);

        // A link signed by another key than the one the walk reached, as by
        // the key it names, counts for nothing.
        let mut forged = link(&b, &c, 2);
        forged.sig = c.sign(&HandoffLink::signed_message(
            &forged.from,
            &forged.to,
            forged.at,
        ));
        let links = [link(&a, &b, 1), forged];
        assert_eq!(follow(&pin, &links), to_b);
        // So does one from a key the walk never reached.
        let links = [link(&a, &b, 1), link(&c, &d, 3)];
        assert_eq!(follow(&pin, &links), to_b);

        // A loop, or a fork, at the pin or further on.
        let loops = [link(&a, &b, 1), link(&b, &a, 2)];
        let loops_on = [link(&a, &b, 1), link(&b, &c, 2), link(&c, &b, 3)];
        let forks = [link(&a, &b, 1), link(&a, &c, 2)];
        let forks_on = [link(&a, &b, 1), link(&b, &c, 2), link(&b, &d, 3)];
        for links in [&loops[..], &loops_on, &forks, &forks_on] {
            assert_eq!(follow(&pin, links), None);
        }
    }
}
