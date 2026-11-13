//! The key service: how a user's host secret `H` reaches a host while nobody
//! is present. hostd on the fleet's key host keeps `H` in memory once the
//! user's client has left it there (a *deposit*), and releases it only to
//! another attested host, for that user's desktop. The control plane carries
//! every message and is trusted with none.
//!
//! 1. **Deposit.** The client verifies the key host's attestation document for
//!    a fresh nonce, as for any host, and asks for a single-use deposit key
//!    ([`DepositKeyRequest`]). hostd answers with the key and the policy it
//!    releases by, signed with the attested certificate's key over the
//!    [`deposit_transcript`] ([`DepositKeyResponse`]). The client checks both,
//!    and seals a [`Deposit`], or nothing to withdraw, signed with the user key
//!    ([`SealedDeposit`]). hostd answers with the owner's deposit as it now
//!    holds it, signed over the same transcript ([`DepositResponse`]).
//! 2. **Release.** For an unattended wake, the control plane asks the key host
//!    for a nonce for the owner ([`ReleaseBeginRequest`]), fetches the target
//!    host's attestation document for it and a provision key for the deposit's
//!    desktop ([`provision`](crate::provision)), and hands both to the key host
//!    ([`ReleaseRequest`]). The key host verifies the target as a client would,
//!    by its own policy, and seals the provision request to the target's key.
//! 3. **Records.** The owner reads its deposit and the last releases of it,
//!    signed over a nonce of its own ([`RecordsRequest`], [`RecordsResponse`]).
//!
//! As in [`api`](crate::api), signatures cover plain bytes: a domain,
//! fixed-length fields, and last any JSON exactly as sent.
//! [`DepositKeyResponse::seal`], [`DepositKeyResponse::check_answer`] and
//! [`RecordsResponse::check`] are the client's halves, and [`DepositKey`]
//! hostd's.

use dcap_qvl::QuoteCollateralV3;
use lexe_byte_array::ByteArray;
use lexe_crypto::{ed25519, hpke, rng::Crng};
use lexe_serde::{base64_or_bytes, hexstr_or_bytes};
use lexe_sha256::sha256;
use secrecy::{ExposeSecret, SecretVec};
use serde::{Deserialize, Serialize};
use serde_with::{DisplayFromStr, serde_as};

use crate::{
    attest::{AttestationDoc, Nonce},
    hostd_api::TenantService,
    ids::{DataDiskId, InstanceId, TenantId},
    keys::{HostSecret, UserPk},
    log::{LogPolicy, ReleaseProof},
    measure::Sha256Digest,
    provision::ProvisionKeyResponse,
    session::HostSig,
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
pub struct DepositKeyRequest {
    pub owner: UserPk,
    /// The nonce the client verified the key host's attestation document
    /// with.
    pub nonce: Nonce,
}

/// hostd's answer to a [`DepositKeyRequest`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DepositKeyResponse {
    /// Opens one [`SealedDeposit`] by the request's owner, within a minute.
    pub deposit_pk: hpke::PublicKey,
    /// What the key host releases deposits to hosts by.
    pub policy: TargetPolicy,
    /// Over the [`deposit_transcript`], by the key of the attested
    /// certificate.
    pub sig: HostSig,
}

/// A user's host secret, and the desktop it may be released for: the one
/// with these ids, with this tenant service. Never formats its data disk.
#[derive(Debug, Serialize, Deserialize)]
pub struct Deposit {
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    pub host_secret: HostSecret,
    pub service: Option<TenantService>,
}

/// `POST /keys/deposit` on the key host: the owner's [`Deposit`], or nothing
/// to withdraw it, sealed to the owner's deposit key.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SealedDeposit {
    /// Whose deposit key opens `sealed`, and whose deposit it is.
    pub owner: UserPk,
    /// HPKE's `enc || ct`, hex. The plaintext is the owner's signature (64
    /// bytes, see [`Self::signed_message`]), then the JSON of an
    /// `Option<Deposit>`.
    #[serde(with = "hexstr_or_bytes")]
    pub sealed: Vec<u8>,
}

/// A deposit as the key host holds it: what it binds, never the secret.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DepositState {
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    /// Its tenant service's name, if it has one.
    pub service: Option<String>,
    /// When the key host took it, in seconds since the Unix epoch.
    pub deposited_at: u64,
    /// When the key host drops it, unreleased, in seconds since the Unix
    /// epoch.
    pub expires_at: u64,
}

/// The key host's answer to a [`SealedDeposit`]: the owner's deposit as it
/// now holds it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DepositResponse {
    /// The JSON of an `Option<DepositState>`: the exact string signed.
    pub state: String,
    /// Over [`Self::signed_message`], by the key of the attested
    /// certificate.
    pub sig: HostSig,
}

/// hostd's single-use key for one deposit by one owner.
#[derive(Debug)]
pub struct DepositKey {
    request: DepositKeyRequest,
    policy: Sha256Digest,
    key_pair: hpke::KeyPair,
}

/// Why the client didn't seal a deposit, or refused the answer to one.
#[derive(Debug, thiserror::Error)]
pub enum DepositError {
    #[error("The key host's signature does not verify")]
    BadSig,
    #[error("The key host releases by another policy than this client's")]
    OtherPolicy,
    #[error("The user key is not the deposit key's owner")]
    NotOwner,
    #[error("Failed to seal the deposit: {0}")]
    Hpke(#[from] hpke::Error),
    #[error("Malformed deposit state")]
    Malformed,
    #[error("The key host holds another deposit than this one")]
    OtherState,
}

/// Why hostd refused a sealed deposit.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("The deposit key is another owner's")]
    OtherOwner,
    #[error("The sealed deposit does not open with the deposit key")]
    Hpke(#[from] hpke::Error),
    /// Without serde's message, which may quote the deposit.
    #[error("Malformed deposit")]
    Malformed,
    #[error("The owner did not sign the deposit")]
    BadUserSig,
}

/// What the key host signs for a deposit key, and its deposit's HPKE `info`:
/// the domain, the attestation nonce, the owner, the deposit key and the
/// key host's [`TargetPolicy::digest`]. Every field has a fixed length.
pub fn deposit_transcript(
    request: &DepositKeyRequest,
    deposit_pk: &hpke::PublicKey,
    policy: &Sha256Digest,
) -> Vec<u8> {
    const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud deposit v1";
    [
        DOMAIN_SEPARATOR,
        request.nonce.as_slice(),
        request.owner.as_slice(),
        deposit_pk.as_slice(),
        policy.as_slice(),
    ]
    .concat()
}

impl DepositKeyResponse {
    /// The client's half: checks that `host_pk`, the attested certificate's
    /// key (an uncompressed SEC1 P-256 point), signed this answer to
    /// `request`, and, for a deposit, that the key host releases by
    /// `trusted`, the policy the client trusts hosts by; a withdrawal may go
    /// to any. Then seals `deposit`, or nothing to withdraw, signed by
    /// `user_key`, the request's owner.
    pub fn seal(
        &self,
        rng: &mut impl Crng,
        request: &DepositKeyRequest,
        host_pk: &[u8],
        trusted: &TargetPolicy,
        user_key: &ed25519::KeyPair,
        deposit: Option<&Deposit>,
    ) -> Result<SealedDeposit, DepositError> {
        let transcript = self.check(request, host_pk)?;
        if deposit.is_some() && self.policy.digest() != trusted.digest() {
            return Err(DepositError::OtherPolicy);
        }
        if UserPk::from(*user_key.public_key()) != request.owner {
            return Err(DepositError::NotOwner);
        }

        // Every buffer that holds the host secret is zeroized on drop.
        let json = SecretVec::new(
            serde_json::to_vec(&deposit).expect("A deposit serializes"),
        );
        let json = json.expose_secret();
        let message =
            SecretVec::new(SealedDeposit::signed_message(&transcript, json));
        let user_sig = user_key.sign_raw(message.expose_secret());
        let mut plaintext = Vec::with_capacity(USER_SIG_LEN + json.len());
        plaintext.extend_from_slice(user_sig.as_slice());
        plaintext.extend_from_slice(json);
        let plaintext = SecretVec::new(plaintext);

        let sealed = self.deposit_pk.seal(
            rng,
            &transcript,
            &[],
            plaintext.expose_secret(),
        )?;
        Ok(SealedDeposit {
            owner: request.owner,
            sealed,
        })
    }

    /// The client's half of the key host's answer to the deposit it sealed
    /// to this key: checks that `host_pk` signed `answer` over the transcript,
    /// and that the key host now holds `deposited`, or nothing for a
    /// withdrawal. Returns the deposit's state.
    pub fn check_answer(
        &self,
        request: &DepositKeyRequest,
        host_pk: &[u8],
        answer: &DepositResponse,
        deposited: Option<&Deposit>,
    ) -> Result<Option<DepositState>, DepositError> {
        let transcript = self.check(request, host_pk)?;
        let message =
            DepositResponse::signed_message(&transcript, &answer.state);
        answer
            .sig
            .verify(host_pk, &message)
            .map_err(|_| DepositError::BadSig)?;
        let state = serde_json::from_str::<Option<DepositState>>(&answer.state)
            .map_err(|_| DepositError::Malformed)?;

        let holds = match (&state, deposited) {
            (None, None) => true,
            (Some(state), Some(deposit)) =>
                state.instance_id == deposit.instance_id
                    && state.data_disk_id == deposit.data_disk_id
                    && state.service.as_deref()
                        == deposit.service.as_ref().map(TenantService::name),
            _ => false,
        };
        if !holds {
            return Err(DepositError::OtherState);
        }
        Ok(state)
    }

    /// Checks that `host_pk` signed this answer to `request`, and returns the
    /// transcript.
    fn check(
        &self,
        request: &DepositKeyRequest,
        host_pk: &[u8],
    ) -> Result<Vec<u8>, DepositError> {
        let policy = self.policy.digest();
        let transcript = deposit_transcript(request, &self.deposit_pk, &policy);
        self.sig
            .verify(host_pk, &transcript)
            .map_err(|_| DepositError::BadSig)?;
        Ok(transcript)
    }
}

impl SealedDeposit {
    /// What the owner signs: the domain, the deposit key's transcript, then
    /// the deposit's JSON as sealed.
    pub fn signed_message(transcript: &[u8], json: &[u8]) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud/deposit/v1";
        [DOMAIN_SEPARATOR, transcript, json].concat()
    }
}

impl DepositResponse {
    /// What the key host signs: the domain, the deposit key's transcript,
    /// then the state as sent.
    pub fn signed_message(transcript: &[u8], state: &str) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud deposit state v1";
        [DOMAIN_SEPARATOR, transcript, state.as_bytes()].concat()
    }
}

impl DepositKey {
    /// A fresh key for `request`, for a key host that releases by `policy`.
    pub fn new(
        rng: &mut impl Crng,
        request: DepositKeyRequest,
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
        let deposit_pk = self.key_pair.public_key();
        deposit_transcript(&self.request, deposit_pk, &self.policy)
    }

    /// hostd's answer, with `policy`, which this key was made for, and `sig`
    /// over the [`Self::transcript`].
    pub fn response(
        &self,
        policy: TargetPolicy,
        sig: HostSig,
    ) -> DepositKeyResponse {
        debug_assert_eq!(policy.digest(), self.policy);
        DepositKeyResponse {
            deposit_pk: *self.key_pair.public_key(),
            policy,
            sig,
        }
    }

    /// hostd's half: opens `sealed`, which this key's owner must have signed.
    /// Consumes the key, which opens one deposit. Returns the deposit, or
    /// `None` for a withdrawal.
    pub fn open(
        self,
        sealed: &SealedDeposit,
    ) -> Result<Option<Deposit>, OpenError> {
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
            SecretVec::new(SealedDeposit::signed_message(&transcript, json));
        ed25519::verify::signed_bytes_by_signer(
            self.request.owner.as_ed25519(),
            message.expose_secret(),
            &user_sig,
        )
        .map_err(|_| OpenError::BadUserSig)?;
        serde_json::from_slice::<Option<Deposit>>(json)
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
    pub deposit: Option<DepositState>,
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
    pub tenant_id: TenantId,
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
    #[error("The key host's signature does not verify")]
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
    pub tenant_id: TenantId,
    pub target: TargetAttestation,
    /// The target's answer to a
    /// [`ProvisionKeyRequest`](crate::provision::ProvisionKeyRequest) for
    /// `tenant_id`, the deposit's instance and data disk, and `nonce`.
    pub provision_key: ProvisionKeyResponse,
}

/// What the key host verifies a target by, besides its own policy: the
/// target's document, and what the policy needs to check it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TargetAttestation {
    /// For the [`ReleaseRequest`]'s nonce.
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

    fn request(owner: u8) -> DepositKeyRequest {
        DepositKeyRequest {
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

    fn deposit(owner: u8) -> Deposit {
        Deposit {
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            host_secret: root_secret(owner).derive_host_secret(),
            service: Some(
                TenantService::new("botd".to_owned(), serde_json::json!({}))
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

        fn sign(&self, message: &[u8]) -> HostSig {
            let sig = self.key.sign(&self.rng, message).unwrap();
            HostSig::try_from_slice(sig.as_ref()).unwrap()
        }

        /// A deposit key for `request`, and hostd's signed answer.
        fn issue(
            &self,
            request: DepositKeyRequest,
        ) -> (DepositKey, DepositKeyResponse) {
            let key = DepositKey::new(&mut SysRng::new(), request, &policy());
            let response = key.response(policy(), self.sign(&key.transcript()));
            (key, response)
        }

        /// hostd's answer to a deposit opened with `key`, holding `state`.
        fn answer(
            &self,
            key: &DepositKey,
            state: Option<&DepositState>,
        ) -> DepositResponse {
            let state = serde_json::to_string(&state).unwrap();
            let message =
                DepositResponse::signed_message(&key.transcript(), &state);
            DepositResponse {
                sig: self.sign(&message),
                state,
            }
        }
    }

    fn seal(
        host: &Host,
        response: &DepositKeyResponse,
        owner: u8,
        deposit: Option<&Deposit>,
    ) -> Result<SealedDeposit, DepositError> {
        let user_key = root_secret(owner).derive_user_key_pair();
        let rng = &mut SysRng::new();
        let request = request(owner);
        response.seal(rng, &request, host.pk(), &policy(), &user_key, deposit)
    }

    fn state_of(deposit: &Deposit) -> DepositState {
        DepositState {
            instance_id: deposit.instance_id,
            data_disk_id: deposit.data_disk_id,
            service: deposit.service.as_ref().map(|s| s.name().to_owned()),
            deposited_at: 1,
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
        let parsed = serde_json::from_value::<DepositKeyRequest>(key_request);
        assert_eq!(parsed.unwrap().nonce, Nonce::new([4; 32]));

        let response = DepositKeyResponse {
            deposit_pk: hpke::PublicKey::from_array([6; 32]),
            policy: TargetPolicy::Fake,
            sig: HostSig::new([7; 64]),
        };
        let json = serde_json::json!({
            "deposit_pk": "06".repeat(32),
            "policy": { "kind": "fake" },
            "sig": "07".repeat(64),
        });
        assert_eq!(serde_json::to_value(&response).unwrap(), json);
        let parsed = serde_json::from_value::<DepositKeyResponse>(json);
        assert_eq!(parsed.unwrap(), response);

        let TargetPolicy::Log(log) = policy() else {
            unreachable!()
        };
        let json = serde_json::to_value(policy()).unwrap();
        assert_eq!(json["kind"], "log");
        assert_eq!(json["log_name"], log.log_name);
        let parsed = serde_json::from_value::<TargetPolicy>(json).unwrap();
        assert_eq!(parsed, policy());

        let deposit = serde_json::to_value(Some(deposit(1))).unwrap();
        assert_eq!(
            deposit,
            serde_json::json!({
                "instance_id": "02".repeat(16),
                "data_disk_id": "03".repeat(16),
                "host_secret": hex::encode(
                    root_secret(1).derive_host_secret().expose_secret()
                ),
                "service": { "name": "botd", "config": {} },
            }),
        );

        let record = ReleaseRecord {
            at: 9,
            release: semver::Version::new(0, 0, 7),
            host: Sha256Digest::new([8; 32]),
            tenant_id: TenantId::from_array([1; 16]),
        };
        let json = serde_json::json!({
            "at": 9,
            "release": "0.0.7",
            "host": "08".repeat(32),
            "tenant_id": "01".repeat(16),
        });
        assert_eq!(serde_json::to_value(&record).unwrap(), json);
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
        assert_eq!(deposit_transcript(&request(1), &pk, &digest), expected);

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
    fn deposits_and_withdrawals_open_with_their_key() {
        let host = Host::new();
        let deposit = deposit(1);

        let (key, response) = host.issue(request(1));
        let sealed = seal(&host, &response, 1, Some(&deposit)).unwrap();
        let answer = host.answer(&key, Some(&state_of(&deposit)));
        let opened = key.open(&sealed).unwrap().unwrap();
        assert_eq!(opened.instance_id, deposit.instance_id);
        assert_eq!(opened.data_disk_id, deposit.data_disk_id);
        assert_eq!(opened.service, deposit.service);
        assert_eq!(
            opened.host_secret.expose_secret(),
            deposit.host_secret.expose_secret(),
        );
        let state = response
            .check_answer(&request(1), host.pk(), &answer, Some(&deposit))
            .unwrap();
        assert_eq!(state, Some(state_of(&deposit)));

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
    fn the_client_checks_the_deposit_key() {
        let host = Host::new();
        let deposit = deposit(1);
        let (_, response) = host.issue(request(1));
        seal(&host, &response, 1, Some(&deposit)).unwrap();

        // Another host's signature, another key or policy, or another
        // owner's or nonce's key.
        let other_host = Host::new();
        let (_, forged) = other_host.issue(request(1));
        let mut other_key = response.clone();
        other_key.deposit_pk =
            *hpke::KeyPair::from_rng(&mut SysRng::new()).public_key();
        let mut fake = response.clone();
        fake.policy = TargetPolicy::Fake;
        let (_, other_owner) = host.issue(request(2));
        let other_nonce = DepositKeyRequest {
            nonce: Nonce::new([9; 32]),
            ..request(1)
        };
        let (_, other_nonce) = host.issue(other_nonce);
        for tampered in [forged, other_key, fake, other_owner, other_nonce] {
            let err = seal(&host, &tampered, 1, Some(&deposit)).unwrap_err();
            assert!(matches!(err, DepositError::BadSig), "{err}");
        }

        // A key host that releases by another policy than the client's
        // takes no deposit from it, but may take a withdrawal.
        let user_key = root_secret(1).derive_user_key_pair();
        let rng = &mut SysRng::new();
        let fake = &TargetPolicy::Fake;
        let err = response
            .seal(rng, &request(1), host.pk(), fake, &user_key, Some(&deposit))
            .unwrap_err();
        assert!(matches!(err, DepositError::OtherPolicy), "{err}");
        response
            .seal(rng, &request(1), host.pk(), fake, &user_key, None)
            .unwrap();

        // Another user's key.
        let other_user = root_secret(2).derive_user_key_pair();
        let trusted = &policy();
        let err = response
            .seal(rng, &request(1), host.pk(), trusted, &other_user, None)
            .unwrap_err();
        assert!(matches!(err, DepositError::NotOwner), "{err}");
    }

    /// hostd opens a deposit once, only with its own key and only signed by
    /// the key's owner.
    #[test]
    fn hostd_opens_only_its_owners_deposits() {
        let host = Host::new();
        let deposit = deposit(1);

        // Another key, even for the same owner.
        let (_, response) = host.issue(request(1));
        let sealed = seal(&host, &response, 1, Some(&deposit)).unwrap();
        let (other, _) = host.issue(request(1));
        let err = other.open(&sealed).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");

        // Named for another owner, or tampered with.
        let (key, response) = host.issue(request(1));
        let mut other_owner =
            seal(&host, &response, 1, Some(&deposit)).unwrap();
        other_owner.owner = request(2).owner;
        let err = key.open(&other_owner).unwrap_err();
        assert!(matches!(err, OpenError::OtherOwner), "{err}");
        let (key, response) = host.issue(request(1));
        let mut tampered = seal(&host, &response, 1, Some(&deposit)).unwrap();
        tampered.sealed[40] ^= 1;
        let err = key.open(&tampered).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");

        // Sealed to the key, but signed by someone else: as another user, or
        // a host that had the owner's host secret, would.
        let (key, _) = host.issue(request(1));
        let json = serde_json::to_vec(&Some(&deposit)).unwrap();
        let message = SealedDeposit::signed_message(&key.transcript(), &json);
        let forger = root_secret(2).derive_user_key_pair();
        let plaintext =
            [forger.sign_raw(&message).as_slice(), json.as_slice()].concat();
        let sealed = key
            .key_pair
            .public_key()
            .seal(&mut SysRng::new(), &key.transcript(), &[], &plaintext)
            .unwrap();
        let forged = SealedDeposit {
            owner: request(1).owner,
            sealed,
        };
        let err = key.open(&forged).unwrap_err();
        assert!(matches!(err, OpenError::BadUserSig), "{err}");

        // The owner's signature for another key's transcript.
        let (key, _) = host.issue(request(1));
        let (other, _) = host.issue(request(1));
        let message = SealedDeposit::signed_message(&other.transcript(), &json);
        let owner = root_secret(1).derive_user_key_pair();
        let plaintext =
            [owner.sign_raw(&message).as_slice(), json.as_slice()].concat();
        let sealed = key
            .key_pair
            .public_key()
            .seal(&mut SysRng::new(), &key.transcript(), &[], &plaintext)
            .unwrap();
        let replayed = SealedDeposit {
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
        let deposit = deposit(1);
        let state = state_of(&deposit);
        let (key, response) = host.issue(request(1));
        let check = |answer: &DepositResponse, deposited| {
            response.check_answer(&request(1), host.pk(), answer, deposited)
        };
        check(&host.answer(&key, Some(&state)), Some(&deposit)).unwrap();

        // Signed by another host, or for another key's transcript.
        let other_host = Host::new();
        let forged = other_host.answer(&key, Some(&state));
        let (other_key, _) = host.issue(request(1));
        let other_transcript = host.answer(&other_key, Some(&state));
        for answer in [forged, other_transcript] {
            let err = check(&answer, Some(&deposit)).unwrap_err();
            assert!(matches!(err, DepositError::BadSig), "{err}");
        }

        // An answer that the key host dropped the withdrawal, or holds other
        // ids or another service.
        let err = check(&host.answer(&key, Some(&state)), None).unwrap_err();
        assert!(matches!(err, DepositError::OtherState), "{err}");
        let err = check(&host.answer(&key, None), Some(&deposit)).unwrap_err();
        assert!(matches!(err, DepositError::OtherState), "{err}");
        let other_ids = DepositState {
            data_disk_id: DataDiskId::from_array([9; 16]),
            ..state.clone()
        };
        let no_service = DepositState {
            service: None,
            ..state.clone()
        };
        for other in [other_ids, no_service] {
            let answer = host.answer(&key, Some(&other));
            let err = check(&answer, Some(&deposit)).unwrap_err();
            assert!(matches!(err, DepositError::OtherState), "{err}");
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
            deposit: Some(state_of(&deposit(1))),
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
}
