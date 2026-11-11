//! The desktop session: how a web client, which cannot pin hostd's
//! self-signed certificate, still reaches its desktop end to end through the
//! control plane's relay, which sees only ciphertext.
//!
//! 1. The client verifies the host's attestation document for a fresh nonce,
//!    which binds the certificate hostd presents, and so its P-256 key.
//! 2. It sends hostd an ephemeral P-256 key, signed with the user key
//!    ([`SessionRequest`]). hostd answers only the owner of the tenant, with
//!    its own ephemeral key, signed with the certificate's key over the
//!    [`transcript`] ([`SessionResponse`]). Both derive the [`SessionKey`] from
//!    the ECDH shared secret and the transcript.
//! 3. The tenant's VNC stream runs over a WebSocket whose every message is
//!    sealed with AES-256-GCM under the session key and a [`frame_nonce`] that
//!    counts messages in each direction.
//!
//! P-256 because browsers verify and agree with it natively (WebCrypto).

use std::fmt;

use lexe_byte_array::ByteArray;
use lexe_crypto::{ed25519, hkdf};
use lexe_serde::hexstr_or_bytes;
use lexe_std::array;
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use secrecy::{ExposeSecret, Secret};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_with::{DisplayFromStr, serde_as};

use crate::{
    attest::Nonce,
    ids::TenantId,
    keys::UserPk,
    log::{LogPolicy, ReleaseProof},
    release::ReleaseManifest,
};

/// A session hostd agreed and has not opened yet: 16 random bytes,
/// serialized as a 32-character hex string.
#[derive(Copy, Clone, Eq, PartialEq, Hash)]
#[derive(Serialize, Deserialize)]
pub struct SessionId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// An ephemeral P-256 public key: the uncompressed SEC1 point, as WebCrypto
/// exports it `raw`. Serialized as a 130-character hex string.
#[derive(Copy, Clone, Eq, PartialEq, Hash)]
pub struct SessionPk([u8; 65]);

/// An ECDSA P-256 SHA-256 signature by the key of hostd's certificate: `r ||
/// s`, as WebCrypto verifies it. Serialized as a 128-character hex string.
#[derive(Copy, Clone, Eq, PartialEq, Hash)]
pub struct HostSig([u8; 64]);

/// A [`HostSig`] that does not verify.
#[derive(Debug, thiserror::Error)]
#[error("The host's signature does not verify")]
pub struct BadHostSig;

/// `POST /session` on hostd: the client's half of the key agreement.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SessionRequest {
    /// The tenant whose desktop the session opens.
    pub tenant_id: TenantId,
    pub client_pk: SessionPk,
    /// The nonce the client verified the host's attestation document with.
    pub nonce: Nonce,
    /// The tenant owner's signature over the request, by the user key
    /// derived from the `R` that provisioned the tenant. Hex.
    #[serde_as(as = "DisplayFromStr")]
    pub user_sig: ed25519::Signature,
}

/// hostd's answer to a [`SessionRequest`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SessionResponse {
    /// Names the session when the client opens the desktop.
    pub session_id: SessionId,
    pub host_pk: SessionPk,
    /// Over the [`transcript`], by the key of the attested certificate.
    pub sig: HostSig,
}

/// The 32-byte AES-256-GCM key both ends of a session derive.
pub struct SessionKey(Secret<[u8; 32]>);

/// Which way a desktop message travels. Each direction counts its own
/// messages, and the direction is part of the nonce, so neither end ever
/// opens its own messages.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Direction {
    ClientToHost = 0,
    HostToClient = 1,
}

/// How a web client decides whether to trust a host, as the control plane
/// serves it beside the attestation document. Tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // Few, and short-lived
pub enum TrustPolicy {
    /// The releases a manifest pins.
    Manifest {
        manifest: ReleaseManifest,
        /// Accept debug images. Development only.
        allow_debug: bool,
    },
    /// The release the host proves is in the release log.
    Log {
        policy: LogPolicy,
        proof: ReleaseProof,
        revocations: Vec<ReleaseProof>,
    },
    /// `hostd --platform none`, whose evidence is fake and proves nothing.
    /// Development only: clients built for production refuse it.
    Fake,
}

impl SessionRequest {
    /// The request for `tenant_id`'s desktop with `client_pk`, signed by
    /// `user_key`, the user key pair.
    pub fn sign(
        user_key: &ed25519::KeyPair,
        tenant_id: TenantId,
        client_pk: SessionPk,
        nonce: Nonce,
    ) -> Self {
        let message = Self::signed_message(&tenant_id, &client_pk, &nonce);
        Self {
            tenant_id,
            client_pk,
            nonce,
            user_sig: user_key.sign_raw(&message),
        }
    }

    /// Whether `owner` signed this request.
    pub fn verify(
        &self,
        owner: &UserPk,
    ) -> Result<(), ed25519::InvalidSignature> {
        let message =
            Self::signed_message(&self.tenant_id, &self.client_pk, &self.nonce);
        ed25519::verify::signed_bytes_by_signer(
            owner.as_ed25519(),
            &message,
            &self.user_sig,
        )
    }

    /// What the user key signs: the domain, the nonce, the tenant id and the
    /// client's key.
    fn signed_message(
        tenant_id: &TenantId,
        client_pk: &SessionPk,
        nonce: &Nonce,
    ) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud/session/v1";
        [
            DOMAIN_SEPARATOR,
            nonce.as_slice(),
            tenant_id.as_slice(),
            client_pk.as_slice(),
        ]
        .concat()
    }
}

/// What hostd signs and both ends derive the key with: the domain, the
/// attestation nonce, the tenant id, then the client's and hostd's keys.
pub fn transcript(request: &SessionRequest, host_pk: &SessionPk) -> Vec<u8> {
    const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud session v1";
    [
        DOMAIN_SEPARATOR,
        request.nonce.as_slice(),
        request.tenant_id.as_slice(),
        request.client_pk.as_slice(),
        host_pk.as_slice(),
    ]
    .concat()
}

impl SessionKey {
    /// We salt the HKDF for domain separation purposes.
    const HKDF_SALT: [u8; 32] = array::pad(*b"LEXE-REALM::Session");

    /// HKDF-SHA256 of the ECDH shared secret (the x-coordinate, 32 bytes),
    /// with the [`transcript`] as info.
    pub fn derive(shared_secret: &[u8], transcript: &[u8]) -> Self {
        let prk = hkdf::Prk::extract(&Self::HKDF_SALT, shared_secret);
        let mut key = [0u8; 32];
        prk.expand(&[transcript], &mut key);
        Self(Secret::new(key))
    }
}

impl ExposeSecret<[u8; 32]> for SessionKey {
    fn expose_secret(&self) -> &[u8; 32] {
        self.0.expose_secret()
    }
}

impl fmt::Debug for SessionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Avoid formatting secrets.
        f.write_str("SessionKey(..)")
    }
}

/// The AES-GCM nonce of the `counter`th message (from 0) in `direction`:
/// the direction byte, then the counter as an 11-byte big-endian integer.
pub fn frame_nonce(direction: Direction, counter: u64) -> [u8; 12] {
    let mut nonce = [0u8; 12];
    nonce[0] = direction as u8;
    nonce[4..].copy_from_slice(&counter.to_be_bytes());
    nonce
}

impl SessionPk {
    pub const fn new(bytes: [u8; 65]) -> Self {
        Self(bytes)
    }
}

impl HostSig {
    pub const fn new(bytes: [u8; 64]) -> Self {
        Self(bytes)
    }

    /// Checks that `host_pk`, the key of hostd's certificate as an
    /// uncompressed SEC1 P-256 point, signed `message`.
    pub fn verify(
        &self,
        host_pk: &[u8],
        message: &[u8],
    ) -> Result<(), BadHostSig> {
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, host_pk)
            .verify(message, self.as_slice())
            .map_err(|_| BadHostSig)
    }
}

// serde implements its traits only for arrays of up to 32 elements.
impl Serialize for SessionPk {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        hexstr_or_bytes::serialize(self.as_slice(), serializer)
    }
}

impl<'de> Deserialize<'de> for SessionPk {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let bytes = hexstr_or_bytes::deserialize::<_, Vec<u8>>(deserializer)?;
        Self::try_from_vec(bytes).map_err(de::Error::custom)
    }
}

impl Serialize for HostSig {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        hexstr_or_bytes::serialize(self.as_slice(), serializer)
    }
}

impl<'de> Deserialize<'de> for HostSig {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let bytes = hexstr_or_bytes::deserialize::<_, Vec<u8>>(deserializer)?;
        Self::try_from_vec(bytes).map_err(de::Error::custom)
    }
}

// --- Boilerplate: ByteArray / FromStr / Display / Debug --- //

lexe_byte_array::impl_byte_array!(SessionId, 16);
lexe_byte_array::impl_byte_array!(SessionPk, 65);
lexe_byte_array::impl_byte_array!(HostSig, 64);

lexe_byte_array::impl_fromstr_fromhex!(SessionId, 16);
lexe_byte_array::impl_fromstr_fromhex!(SessionPk, 65);
lexe_byte_array::impl_fromstr_fromhex!(HostSig, 64);

lexe_byte_array::impl_debug_display_as_hex!(SessionId);
lexe_byte_array::impl_debug_display_as_hex!(SessionPk);
lexe_byte_array::impl_debug_display_as_hex!(HostSig);

#[cfg(test)]
mod test {
    use lexe_hex::hex;

    use super::*;
    use crate::keys::RootSecret;

    fn request(root_secret: u8) -> SessionRequest {
        let r = RootSecret::new(Secret::new([root_secret; 32]));
        SessionRequest::sign(
            &r.derive_user_key_pair(),
            TenantId::from_array([1; 16]),
            SessionPk::new([2; 65]),
            Nonce::new([3; 32]),
        )
    }

    fn owner(root_secret: u8) -> UserPk {
        RootSecret::new(Secret::new([root_secret; 32])).derive_user_pk()
    }

    /// Pins the wire format, which the web client writes and reads.
    #[test]
    fn session_json_snapshots() {
        let request = request(0);
        let json = serde_json::json!({
            "tenant_id": "01".repeat(16),
            "client_pk": "02".repeat(65),
            "nonce": "03".repeat(32),
            "user_sig": request.user_sig.to_string(),
        });
        assert_eq!(serde_json::to_value(&request).unwrap(), json);
        let parsed = serde_json::from_value::<SessionRequest>(json).unwrap();
        assert_eq!(parsed, request);

        let response = SessionResponse {
            session_id: SessionId::from_array([4; 16]),
            host_pk: SessionPk::new([5; 65]),
            sig: HostSig::new([6; 64]),
        };
        let json = serde_json::json!({
            "session_id": "04".repeat(16),
            "host_pk": "05".repeat(65),
            "sig": "06".repeat(64),
        });
        assert_eq!(serde_json::to_value(&response).unwrap(), json);
        let parsed = serde_json::from_value::<SessionResponse>(json).unwrap();
        assert_eq!(parsed, response);

        let short = serde_json::json!("05".repeat(64));
        serde_json::from_value::<SessionPk>(short).unwrap_err();
    }

    /// Pins the user's signature, which the web client makes. The frontend's
    /// `session.test.ts` pins it too.
    #[test]
    fn request_signature_snapshot() {
        assert_eq!(
            request(0).user_sig.to_string(),
            "7c6925a2305a4de694ced187eafb692ef12ae0778be6b5812804567bcbfbb77a\
             b85f53b0c68637dc51bb8286d7d590806f296d4b6409c6a9ff83d7070e7c6e02",
        );
    }

    #[test]
    fn only_the_owner_signs_requests() {
        let request = request(0);
        request.verify(&owner(0)).unwrap();
        request.verify(&owner(1)).unwrap_err();

        let mut other_tenant = request.clone();
        other_tenant.tenant_id = TenantId::from_array([9; 16]);
        other_tenant.verify(&owner(0)).unwrap_err();
        let mut other_key = request.clone();
        other_key.client_pk = SessionPk::new([9; 65]);
        other_key.verify(&owner(0)).unwrap_err();
        let mut other_nonce = request;
        other_nonce.nonce = Nonce::new([9; 32]);
        other_nonce.verify(&owner(0)).unwrap_err();
    }

    /// Pins the transcript and the key derivation, which the web client
    /// reimplements with WebCrypto. Recomputed independently with Python's
    /// `hmac`, and pinned in the frontend's `session.test.ts` too.
    #[test]
    fn key_derivation_snapshot() {
        let transcript = transcript(&request(0), &SessionPk::new([5; 65]));
        let expected = [
            b"lexe.cloud session v1".as_slice(),
            &[3; 32],
            &[1; 16],
            &[2; 65],
            &[5; 65],
        ]
        .concat();
        assert_eq!(transcript, expected);

        let key = SessionKey::derive(&[7; 32], &transcript);
        assert_eq!(
            hex::encode(key.expose_secret()),
            "e985673744584fc2d106163328e8aa7f6d403172ea83df461919c09aa1084b66",
        );
    }

    #[test]
    fn frame_nonces_are_direction_then_counter() {
        assert_eq!(
            frame_nonce(Direction::ClientToHost, 0),
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        );
        assert_eq!(
            frame_nonce(Direction::HostToClient, 0x0102),
            [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2],
        );
        assert_eq!(
            frame_nonce(Direction::ClientToHost, u64::MAX),
            [0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        );
    }

    #[test]
    fn trust_policy_json() {
        let fake = serde_json::json!({ "kind": "fake" });
        assert_eq!(serde_json::to_value(TrustPolicy::Fake).unwrap(), fake);
        assert_eq!(
            serde_json::from_value::<TrustPolicy>(fake).unwrap(),
            TrustPolicy::Fake
        );

        let manifest = serde_json::json!({
            "kind": "manifest",
            "manifest": { "releases": {} },
            "allow_debug": true,
        });
        let policy = TrustPolicy::Manifest {
            manifest: ReleaseManifest::default(),
            allow_debug: true,
        };
        assert_eq!(serde_json::to_value(&policy).unwrap(), manifest);
        assert_eq!(
            serde_json::from_value::<TrustPolicy>(manifest).unwrap(),
            policy
        );
    }
}
