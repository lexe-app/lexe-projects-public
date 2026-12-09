//! The desktop session: how a web client, which cannot pin hostd's
//! self-signed certificate, still reaches its desktop end to end through the
//! control plane's relay, which sees only ciphertext.
//!
//! 1. The client verifies the host's attestation document for a fresh nonce,
//!    which binds the certificate hostd presents, and so its P-256 key.
//! 2. It sends hostd an ephemeral P-256 key, signed with the user key
//!    ([`SessionRequest`]). hostd answers only the owner of the container, with
//!    its own ephemeral key, signed with the certificate's key over the
//!    [`transcript`] ([`SessionResponse`]). Both derive the [`SessionKey`] from
//!    the ECDH shared secret and the transcript; [`agree`] is the client's
//!    half.
//! 3. The container's VNC stream runs over a WebSocket whose every message is
//!    sealed with AES-256-GCM under the session key and a [`frame_nonce`] that
//!    counts messages in each direction ([`Sealer`], [`Opener`]).
//!
//! A request may bind the session to one of the desktop's streams
//! ([`StreamKind`]). The transcript then names it, and so do the host's
//! signature and the key; hostd opens the session for that stream alone.
//!
//! P-256 because browsers verify and agree with it natively (WebCrypto).

use std::fmt;

use lexe_byte_array::ByteArray;
use lexe_crypto::{ed25519, hkdf};
use lexe_serde::hexstr_or_bytes;
use lexe_std::array;
use ring::{
    aead::{self, AES_256_GCM, Aad, LessSafeKey, UnboundKey},
    agreement::{self, ECDH_P256, EphemeralPrivateKey},
    rand::SecureRandom,
    signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey},
};
use secrecy::{ExposeSecret, Secret};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use serde_with::{DisplayFromStr, serde_as};

use crate::{
    attest::Nonce,
    ids::ContainerId,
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

/// A client's ephemeral half of one session's key agreement.
pub struct ClientKey {
    secret: EphemeralPrivateKey,
    pk: SessionPk,
}

/// Why a client agreed no key from hostd's answer.
#[derive(Debug, thiserror::Error)]
pub enum AgreeError {
    #[error("The host's session signature does not verify")]
    BadSig,
    #[error("The host's session key is not a P-256 point")]
    BadHostPk,
    /// The host signed a request bound to a stream as an unbound one, as a
    /// host older than the binding does.
    #[error(
        "The host signed the session for no stream, as a host older than the \
         stream does"
    )]
    Unbound,
}

/// `POST /session` on hostd: the client's half of the key agreement.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SessionRequest {
    /// The container whose desktop the session opens.
    #[serde(rename = "tenant_id")]
    pub container_id: ContainerId,
    pub client_pk: SessionPk,
    /// The nonce the client verified the host's attestation document with.
    pub nonce: Nonce,
    /// The stream the session is for, if the client binds it to one. The
    /// user's signature leaves it out; the host's, over the [`transcript`],
    /// covers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<StreamKind>,
    /// The container owner's signature over the request, by the user key
    /// derived from the `R` that provisioned the container. Hex.
    #[serde_as(as = "DisplayFromStr")]
    pub user_sig: ed25519::Signature,
}

/// One of a desktop's streams, which a [`SessionRequest`] may bind its
/// session to.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamKind {
    /// Its screen: the VNC server.
    Screen,
    /// Its sound.
    Sound,
    /// Its browser service.
    Browser,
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

/// Seals the messages one end sends, in order.
pub struct Sealer {
    key: LessSafeKey,
    direction: Direction,
    counter: u64,
}

/// Opens the messages the other end sends, in order: a dropped, reordered,
/// replayed or reflected message fails to open, as a forged one does.
pub struct Opener {
    key: LessSafeKey,
    direction: Direction,
    counter: u64,
}

/// A message that failed to open. The channel is then unusable.
#[derive(Debug, thiserror::Error)]
#[error("Bad desktop frame")]
pub struct BadFrame;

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
    /// The request for `container_id`'s desktop with `client_pk`, signed by
    /// `user_key`, the user key pair, and bound to no stream.
    pub fn sign(
        user_key: &ed25519::KeyPair,
        container_id: ContainerId,
        client_pk: SessionPk,
        nonce: Nonce,
    ) -> Self {
        let message = Self::signed_message(&container_id, &client_pk, &nonce);
        Self {
            container_id,
            client_pk,
            nonce,
            stream: None,
            user_sig: user_key.sign_raw(&message),
        }
    }

    /// The request, bound to `stream`. Its user signature still holds.
    pub fn bind(self, stream: StreamKind) -> Self {
        Self {
            stream: Some(stream),
            ..self
        }
    }

    /// Whether `owner` signed this request.
    pub fn verify(
        &self,
        owner: &UserPk,
    ) -> Result<(), ed25519::InvalidSignature> {
        let message = Self::signed_message(
            &self.container_id,
            &self.client_pk,
            &self.nonce,
        );
        ed25519::verify::signed_bytes_by_signer(
            owner.as_ed25519(),
            &message,
            &self.user_sig,
        )
    }

    /// What the user key signs: the domain, the nonce, the container id and the
    /// client's key.
    fn signed_message(
        container_id: &ContainerId,
        client_pk: &SessionPk,
        nonce: &Nonce,
    ) -> Vec<u8> {
        const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud/session/v1";
        [
            DOMAIN_SEPARATOR,
            nonce.as_slice(),
            container_id.as_slice(),
            client_pk.as_slice(),
        ]
        .concat()
    }
}

impl StreamKind {
    /// Its byte in a bound [`transcript`].
    fn tag(self) -> u8 {
        match self {
            Self::Screen => 1,
            Self::Sound => 2,
            Self::Browser => 3,
        }
    }
}

/// What hostd signs and both ends derive the key with: the domain, the
/// attestation nonce, the container id, then the client's and hostd's keys. A
/// request bound to a stream has a domain of its own, then the stream's tag.
pub fn transcript(request: &SessionRequest, host_pk: &SessionPk) -> Vec<u8> {
    const UNBOUND: &[u8] = b"lexe.cloud session v1";
    const BOUND: &[u8] = b"lexe.cloud session v2";
    let domain = match request.stream {
        None => UNBOUND.to_vec(),
        Some(stream) => [BOUND, &[stream.tag()]].concat(),
    };
    [
        domain.as_slice(),
        request.nonce.as_slice(),
        request.container_id.as_slice(),
        request.client_pk.as_slice(),
        host_pk.as_slice(),
    ]
    .concat()
}

impl ClientKey {
    /// A fresh key, for one session.
    pub fn generate(rng: &dyn SecureRandom) -> Self {
        let secret = EphemeralPrivateKey::generate(&ECDH_P256, rng)
            .expect("ECDH key generation only fails without randomness");
        let pk = secret
            .compute_public_key()
            .expect("Computing a public key never fails for P-256");
        let pk = SessionPk::try_from_slice(pk.as_ref())
            .expect("P-256 public keys are 65 bytes");
        Self { secret, pk }
    }

    /// What the [`SessionRequest`] carries.
    pub fn pk(&self) -> &SessionPk {
        &self.pk
    }
}

/// The client's half: the session key, once hostd's answer to `request`
/// checks out. `cert_key`, the key of the certificate a verified attestation
/// bound, as an uncompressed SEC1 point, must have signed the transcript;
/// no key exists otherwise. A request bound to a stream agrees only with an
/// answer bound to the same.
pub fn agree(
    request: &SessionRequest,
    response: &SessionResponse,
    client_key: ClientKey,
    cert_key: &[u8],
) -> Result<SessionKey, AgreeError> {
    let transcript = transcript(request, &response.host_pk);
    if response.sig.verify(cert_key, &transcript).is_err() {
        // A host older than the binding signs a bound request as unbound.
        let unbound = SessionRequest {
            stream: None,
            ..request.clone()
        };
        let unbound = self::transcript(&unbound, &response.host_pk);
        let older = request.stream.is_some()
            && response.sig.verify(cert_key, &unbound).is_ok();
        return Err(if older {
            AgreeError::Unbound
        } else {
            AgreeError::BadSig
        });
    }
    let host_pk = agreement::UnparsedPublicKey::new(
        &ECDH_P256,
        response.host_pk.as_slice(),
    );
    agreement::agree_ephemeral(client_key.secret, &host_pk, |ikm| {
        SessionKey::derive(ikm, &transcript)
    })
    .map_err(|_| AgreeError::BadHostPk)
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

impl Sealer {
    /// Seals the messages sent in `direction`.
    pub fn new(key: &SessionKey, direction: Direction) -> Self {
        Self {
            key: aead_key(key),
            direction,
            counter: 0,
        }
    }

    /// The next message: `payload`, encrypted, then the 16-byte tag.
    pub fn seal(&mut self, payload: &[u8]) -> Vec<u8> {
        let nonce = frame_nonce(self.direction, self.counter);
        let nonce = aead::Nonce::assume_unique_for_key(nonce);
        self.counter = self.counter.checked_add(1).expect("2^64 messages");

        let tag_len = AES_256_GCM.tag_len();
        let mut message = Vec::with_capacity(payload.len() + tag_len);
        message.extend_from_slice(payload);
        self.key
            .seal_in_place_append_tag(nonce, Aad::empty(), &mut message)
            .expect("Only fails for messages longer than 64 GiB");
        message
    }
}

impl Opener {
    /// Opens the messages sent in `direction`.
    pub fn new(key: &SessionKey, direction: Direction) -> Self {
        Self {
            key: aead_key(key),
            direction,
            counter: 0,
        }
    }

    /// The payload of the next message.
    pub fn open(&mut self, mut message: Vec<u8>) -> Result<Vec<u8>, BadFrame> {
        let nonce = frame_nonce(self.direction, self.counter);
        let nonce = aead::Nonce::assume_unique_for_key(nonce);
        let payload_len = self
            .key
            .open_in_place(nonce, Aad::empty(), &mut message)
            .map_err(|_| BadFrame)?
            .len();
        self.counter = self.counter.checked_add(1).expect("2^64 messages");
        message.truncate(payload_len);
        Ok(message)
    }
}

fn aead_key(key: &SessionKey) -> LessSafeKey {
    let key = UnboundKey::new(&AES_256_GCM, key.expose_secret())
        .expect("AES-256 keys are 32 bytes");
    LessSafeKey::new(key)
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
    use ring::{
        rand::SystemRandom,
        signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair},
    };

    use super::*;
    use crate::keys::RootSecret;

    fn request(root_secret: u8) -> SessionRequest {
        let r = RootSecret::new(Secret::new([root_secret; 32]));
        SessionRequest::sign(
            &r.derive_user_key_pair(),
            ContainerId::from_array([1; 16]),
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

        // Bound, it names its stream.
        let bound = request.bind(StreamKind::Browser);
        let json = serde_json::json!({
            "tenant_id": "01".repeat(16),
            "client_pk": "02".repeat(65),
            "nonce": "03".repeat(32),
            "stream": "browser",
            "user_sig": bound.user_sig.to_string(),
        });
        assert_eq!(serde_json::to_value(&bound).unwrap(), json);
        let parsed = serde_json::from_value::<SessionRequest>(json).unwrap();
        assert_eq!(parsed, bound);
        for (stream, name) in [
            (StreamKind::Screen, "screen"),
            (StreamKind::Sound, "sound"),
            (StreamKind::Browser, "browser"),
        ] {
            assert_eq!(serde_json::to_value(stream).unwrap(), name);
        }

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
        // The stream is the host's to sign, not the user's.
        request
            .clone()
            .bind(StreamKind::Sound)
            .verify(&owner(0))
            .unwrap();

        let mut other_container = request.clone();
        other_container.container_id = ContainerId::from_array([9; 16]);
        other_container.verify(&owner(0)).unwrap_err();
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

    /// Pins the transcript and the key of a session bound to each stream,
    /// recomputed independently with Python's `hmac`: unlike each other,
    /// and unlike an unbound session's.
    #[test]
    fn bound_key_derivation_snapshots() {
        for (stream, tag, expected_key) in [
            (
                StreamKind::Screen,
                1,
                "a83c7b65be2c5834b3621b328944420359856d64caf58d215ed99331686e05cd",
            ),
            (
                StreamKind::Sound,
                2,
                "4683c65d0e9bc7045c3d4f5d31a57cd7a32da676c2874934e35f325cbed06151",
            ),
            (
                StreamKind::Browser,
                3,
                "9f8a064dbb6813b778c80888a7612d13e7219ace3add38f4a7a062925bd820c2",
            ),
        ] {
            let request = request(0).bind(stream);
            let transcript = transcript(&request, &SessionPk::new([5; 65]));
            let expected = [
                b"lexe.cloud session v2".as_slice(),
                &[tag],
                &[3; 32],
                &[1; 16],
                &[2; 65],
                &[5; 65],
            ]
            .concat();
            assert_eq!(transcript, expected, "{stream:?}");

            let key = SessionKey::derive(&[7; 32], &transcript);
            let key = hex::encode(key.expose_secret());
            assert_eq!(key, expected_key, "{stream:?}");
        }
    }

    /// A request bound to a stream agrees only with an answer signed for
    /// it: one signed for no stream is from a host older than the binding,
    /// and one signed for another stream doesn't verify.
    #[test]
    fn bound_requests_agree_only_for_their_stream() {
        let rng = SystemRandom::new();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
        let cert = EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap();
        let cert_key = cert.public_key().as_ref();
        let user_key =
            RootSecret::new(Secret::new([0; 32])).derive_user_key_pair();

        // A request for the browser, which reached the host for `signed`.
        let agree_signed_for = |signed: Option<StreamKind>| {
            let client_key = ClientKey::generate(&rng);
            let request = SessionRequest::sign(
                &user_key,
                ContainerId::from_array([1; 16]),
                *client_key.pk(),
                Nonce::new([3; 32]),
            )
            .bind(StreamKind::Browser);
            let as_signed = SessionRequest {
                stream: signed,
                ..request.clone()
            };
            let host_pk = *ClientKey::generate(&rng).pk();
            let sig = cert.sign(&rng, &transcript(&as_signed, &host_pk));
            let response = SessionResponse {
                session_id: SessionId::from_array([4; 16]),
                host_pk,
                sig: HostSig::new(sig.unwrap().as_ref().try_into().unwrap()),
            };
            agree(&request, &response, client_key, cert_key)
        };

        agree_signed_for(Some(StreamKind::Browser)).unwrap();
        let unbound = agree_signed_for(None).unwrap_err();
        assert!(matches!(unbound, AgreeError::Unbound), "{unbound}");
        for other in [StreamKind::Screen, StreamKind::Sound] {
            let err = agree_signed_for(Some(other)).unwrap_err();
            assert!(matches!(err, AgreeError::BadSig), "{other:?}: {err}");
        }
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

    /// Pins the framing, which the web client reimplements with WebCrypto.
    /// The frontend's `session.test.ts` pins the same message.
    #[test]
    fn frame_snapshot() {
        let key = SessionKey::derive(&[7; 32], b"transcript");
        let mut sealer = Sealer::new(&key, Direction::HostToClient);
        sealer.seal(b"first");
        let second = sealer.seal(b"second");
        assert_eq!(
            hex::encode(&second),
            "6ee8f7e2994181a3c9db43ddbe856689e6e075bb3780",
        );
    }

    #[test]
    fn frames_open_once_in_order_and_one_way() {
        let key = SessionKey::derive(&[7; 32], b"transcript");
        let mut sealer = Sealer::new(&key, Direction::ClientToHost);
        let first = sealer.seal(b"first");
        let second = sealer.seal(b"second");

        // Reordered or reflected.
        let mut opener = Opener::new(&key, Direction::ClientToHost);
        opener.open(second.clone()).unwrap_err();
        let mut reflected = Opener::new(&key, Direction::HostToClient);
        reflected.open(first.clone()).unwrap_err();

        // Replayed or tampered.
        let mut opener = Opener::new(&key, Direction::ClientToHost);
        assert_eq!(opener.open(first.clone()).unwrap(), b"first");
        opener.open(first).unwrap_err();
        let mut tampered = second;
        tampered[0] ^= 1;
        opener.open(tampered).unwrap_err();

        // Under another key.
        let other = SessionKey::derive(&[8; 32], b"transcript");
        let mut sealer = Sealer::new(&other, Direction::ClientToHost);
        let mut opener = Opener::new(&key, Direction::ClientToHost);
        opener.open(sealer.seal(b"first")).unwrap_err();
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
