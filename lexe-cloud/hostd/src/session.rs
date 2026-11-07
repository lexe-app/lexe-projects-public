//! hostd's half of a desktop session (`lexe_cloud_core::session`):
//! `POST /session` agrees a key with the tenant's owner, and [`Sealer`] and
//! [`Opener`] frame the desktop stream under it.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use lexe_byte_array::ByteArray;
use lexe_cloud_core::{
    hostd_api::ErrorResponse,
    ids::TenantId,
    keys::UserPk,
    session::{
        self, Direction, HostSig, SessionId, SessionKey, SessionPk,
        SessionRequest, SessionResponse,
    },
};
use ring::{
    aead::{self, AES_256_GCM, Aad, LessSafeKey, UnboundKey},
    agreement::{self, ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey},
    rand::{SecureRandom, SystemRandom},
    signature::EcdsaKeyPair,
};
use secrecy::ExposeSecret;

use crate::api::RouterState;

/// How long an agreed session may wait to be opened.
const SESSION_TTL: Duration = Duration::from_secs(60);

pub struct Sessions {
    /// The key of the attested TLS certificate, which signs transcripts.
    host_key: EcdsaKeyPair,
    rng: SystemRandom,
    /// Each tenant's owner: the user key of the `R` that provisioned it.
    owners: Mutex<HashMap<TenantId, UserPk>>,
    /// Sessions agreed and not opened yet.
    pending: Mutex<HashMap<SessionId, Pending>>,
}

struct Pending {
    tenant_id: TenantId,
    key: SessionKey,
    agreed_at: Instant,
}

/// Why a session was not agreed or opened.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("{0}")]
    BadRequest(String),
    /// Also for a tenant this host doesn't have, so that the answer doesn't
    /// say which tenants it has.
    #[error("Not signed by the tenant's owner")]
    NotOwner,
    #[error("No such session, or it expired or is for another tenant")]
    NoSession,
    #[error("Tenant {0} is not running")]
    NotRunning(TenantId),
    #[error("Failed to reach the desktop")]
    NoDesktop(#[source] anyhow::Error),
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

impl Sessions {
    pub fn new(host_key: EcdsaKeyPair) -> Self {
        Self {
            host_key,
            rng: SystemRandom::new(),
            owners: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
        }
    }

    /// Records who provisioned `tenant_id`; only they open its desktop.
    pub fn set_owner(&self, tenant_id: TenantId, owner: UserPk) {
        self.owners.lock().unwrap().insert(tenant_id, owner);
    }

    /// Agrees a session for `request`'s tenant with its owner.
    pub fn agree(
        &self,
        request: &SessionRequest,
    ) -> Result<SessionResponse, SessionError> {
        // Only the tenant's owner may ask.
        let owner =
            self.owners.lock().unwrap().get(&request.tenant_id).copied();
        let owner = owner.ok_or(SessionError::NotOwner)?;
        request.verify(&owner).map_err(|_| SessionError::NotOwner)?;

        // hostd's half of the ECDH, the key, and the signed transcript.
        let host_secret = EphemeralPrivateKey::generate(&ECDH_P256, &self.rng)
            .expect("ECDH key generation only fails without randomness");
        let host_pk = host_secret
            .compute_public_key()
            .expect("Computing a public key never fails for P-256");
        let host_pk = SessionPk::try_from_slice(host_pk.as_ref())
            .expect("P-256 public keys are 65 bytes");
        let transcript = session::transcript(request, &host_pk);
        let client_pk =
            UnparsedPublicKey::new(&ECDH_P256, request.client_pk.as_slice());
        let key = agreement::agree_ephemeral(host_secret, &client_pk, |ikm| {
            SessionKey::derive(ikm, &transcript)
        })
        .map_err(|_| {
            SessionError::BadRequest("client_pk is not a P-256 point".into())
        })?;
        let sig = self
            .host_key
            .sign(&self.rng, &transcript)
            .expect("ECDSA signing only fails without randomness");
        let sig = HostSig::try_from_slice(sig.as_ref())
            .expect("Fixed-length P-256 signatures are 64 bytes");

        // Kept until the desktop opens with it, or it expires.
        let mut session_id = [0u8; 16];
        self.rng
            .fill(&mut session_id)
            .expect("Randomness is available");
        let session_id = SessionId::from_array(session_id);
        let pending = Pending {
            tenant_id: request.tenant_id,
            key,
            agreed_at: Instant::now(),
        };
        let mut sessions = self.pending.lock().unwrap();
        sessions.retain(|_, pending| pending.agreed_at.elapsed() < SESSION_TTL);
        sessions.insert(session_id, pending);

        Ok(SessionResponse {
            session_id,
            host_pk,
            sig,
        })
    }

    /// Takes session `id` to open `tenant_id`'s desktop with, if it was agreed
    /// for that tenant within [`SESSION_TTL`]. A session opens once.
    pub fn open(
        &self,
        id: &SessionId,
        tenant_id: &TenantId,
    ) -> Result<SessionKey, SessionError> {
        let pending = self.pending.lock().unwrap().remove(id);
        match pending {
            Some(pending)
                if pending.tenant_id == *tenant_id
                    && pending.agreed_at.elapsed() < SESSION_TTL =>
                Ok(pending.key),
            _ => Err(SessionError::NoSession),
        }
    }
}

/// `POST /session`
pub async fn session(
    State(state): State<RouterState>,
    request: Result<Json<SessionRequest>, JsonRejection>,
) -> Result<Json<SessionResponse>, SessionError> {
    let Json(request) =
        request.map_err(|e| SessionError::BadRequest(e.body_text()))?;
    let response = state.sessions.agree(&request)?;
    let tenant_id = &request.tenant_id;
    tracing::info!("Agreed desktop session for tenant {tenant_id}");
    Ok(Json(response))
}

impl IntoResponse for SessionError {
    fn into_response(self) -> Response {
        let status = match &self {
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::NotOwner | Self::NoSession => StatusCode::FORBIDDEN,
            Self::NotRunning(_) => StatusCode::NOT_FOUND,
            Self::NoDesktop(err) => {
                tracing::warn!("{self}: {err:#}");
                StatusCode::BAD_GATEWAY
            }
        };
        let error = self.to_string();
        (status, Json(ErrorResponse { error })).into_response()
    }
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
        let nonce = session::frame_nonce(self.direction, self.counter);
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
        let nonce = session::frame_nonce(self.direction, self.counter);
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

#[cfg(test)]
pub(crate) mod test {
    use lexe_cloud_core::{attest::Nonce, keys::RootSecret};
    use ring::signature::{
        ECDSA_P256_SHA256_FIXED, ECDSA_P256_SHA256_FIXED_SIGNING, KeyPair,
        UnparsedPublicKey as SigPublicKey,
    };
    use secrecy::Secret;

    use super::*;

    /// The tenant every test session is for.
    pub(crate) fn tenant() -> TenantId {
        TenantId::from_array([1; 16])
    }

    pub(crate) fn root_secret(byte: u8) -> RootSecret {
        RootSecret::new(Secret::new([byte; 32]))
    }

    /// A fresh host key, as `tls::generate` makes.
    pub(crate) fn host_key() -> EcdsaKeyPair {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &rng,
        )
        .unwrap();
        EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            pkcs8.as_ref(),
            &rng,
        )
        .unwrap()
    }

    /// The web client's side: a request for [`tenant`] signed with
    /// `root_secret`'s user key, and the client's ephemeral secret.
    pub(crate) fn client(
        root_secret: &RootSecret,
    ) -> (SessionRequest, EphemeralPrivateKey) {
        let rng = SystemRandom::new();
        let secret = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
        let client_pk = secret.compute_public_key().unwrap();
        let request = SessionRequest::sign(
            &root_secret.derive_user_key_pair(),
            tenant(),
            SessionPk::try_from_slice(client_pk.as_ref()).unwrap(),
            Nonce::new([3; 32]),
        );
        (request, secret)
    }

    /// The web client's checks on hostd's answer, and the key it derives.
    pub(crate) fn client_key(
        host_key_pk: &[u8],
        request: &SessionRequest,
        response: &SessionResponse,
        secret: EphemeralPrivateKey,
    ) -> SessionKey {
        let transcript = session::transcript(request, &response.host_pk);
        SigPublicKey::new(&ECDSA_P256_SHA256_FIXED, host_key_pk)
            .verify(&transcript, response.sig.as_slice())
            .expect("hostd signed the transcript");
        let host_pk =
            UnparsedPublicKey::new(&ECDH_P256, response.host_pk.as_slice());
        agreement::agree_ephemeral(secret, &host_pk, |ikm| {
            SessionKey::derive(ikm, &transcript)
        })
        .unwrap()
    }

    #[test]
    fn owner_agrees_a_key_signed_by_the_host() {
        let host_key = host_key();
        let host_key_pk = host_key.public_key().as_ref().to_vec();
        let sessions = Sessions::new(host_key);
        let (request, secret) = client(&root_secret(1));

        // Not provisioned yet, then provisioned by someone else.
        let err = sessions.agree(&request).unwrap_err();
        assert!(matches!(err, SessionError::NotOwner), "{err}");
        sessions.set_owner(tenant(), root_secret(2).derive_user_pk());
        let err = sessions.agree(&request).unwrap_err();
        assert!(matches!(err, SessionError::NotOwner), "{err}");

        sessions.set_owner(tenant(), root_secret(1).derive_user_pk());
        let response = sessions.agree(&request).unwrap();
        let key = client_key(&host_key_pk, &request, &response, secret);
        let host_side = sessions.open(&response.session_id, &tenant()).unwrap();
        assert_eq!(key.expose_secret(), host_side.expose_secret());

        // A session opens once.
        let err = sessions.open(&response.session_id, &tenant()).unwrap_err();
        assert!(matches!(err, SessionError::NoSession), "{err}");
    }

    #[test]
    fn sessions_open_for_their_tenant_until_they_expire() {
        let sessions = Sessions::new(host_key());
        sessions.set_owner(tenant(), root_secret(1).derive_user_pk());
        let (request, _) = client(&root_secret(1));

        let response = sessions.agree(&request).unwrap();
        let other = TenantId::from_array([2; 16]);
        let err = sessions.open(&response.session_id, &other).unwrap_err();
        assert!(matches!(err, SessionError::NoSession), "{err}");

        let response = sessions.agree(&request).unwrap();
        let id = response.session_id;
        sessions
            .pending
            .lock()
            .unwrap()
            .get_mut(&id)
            .unwrap()
            .agreed_at -= SESSION_TTL;
        let err = sessions.open(&id, &tenant()).unwrap_err();
        assert!(matches!(err, SessionError::NoSession), "{err}");
    }

    #[test]
    fn bad_client_keys_are_refused() {
        let sessions = Sessions::new(host_key());
        let root_secret = root_secret(1);
        sessions.set_owner(tenant(), root_secret.derive_user_pk());
        let request = SessionRequest::sign(
            &root_secret.derive_user_key_pair(),
            tenant(),
            SessionPk::new([4; 65]),
            Nonce::new([3; 32]),
        );
        let err = sessions.agree(&request).unwrap_err();
        assert!(matches!(err, SessionError::BadRequest(_)), "{err}");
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
            lexe_hex::hex::encode(&second),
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
}
