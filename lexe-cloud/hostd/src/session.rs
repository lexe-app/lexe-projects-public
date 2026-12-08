//! hostd's half of a desktop session (`lexe_cloud_core::session`):
//! `POST /session` agrees a key with the tenant's owner, under which core's
//! `Sealer` and `Opener` frame the desktop stream.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    extract::State,
    response::{IntoResponse, Response},
};
use lexe_byte_array::ByteArray;
use lexe_cloud_core::{
    hostd_api::HostdErrorKind,
    ids::TenantId,
    keys::UserPk,
    session::{
        self, SessionId, SessionKey, SessionPk, SessionRequest, SessionResponse,
    },
};
use ring::{
    agreement::{self, ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey},
    rand::{SecureRandom, SystemRandom},
};

use crate::{
    api::{self, RouterState},
    extract::LxJson,
    tls::HostKey,
};

/// How long an agreed session may wait to be opened.
const SESSION_TTL: Duration = Duration::from_secs(60);

pub struct Sessions {
    /// The key of the attested TLS certificate, which signs transcripts.
    host_key: Arc<HostKey>,
    rng: SystemRandom,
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
    #[error("Failed to reach the desktop's sound")]
    NoSound(#[source] anyhow::Error),
}

impl Sessions {
    pub fn new(host_key: Arc<HostKey>) -> Self {
        Self {
            host_key,
            rng: SystemRandom::new(),
            pending: Mutex::new(HashMap::new()),
        }
    }

    /// Agrees a session for `request`'s tenant with its `owner`, if it has
    /// one yet: only they may ask.
    pub fn agree(
        &self,
        request: &SessionRequest,
        owner: Option<UserPk>,
    ) -> Result<SessionResponse, SessionError> {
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
        let sig = self.host_key.sign(&transcript);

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
    LxJson(request): LxJson<SessionRequest>,
) -> Result<LxJson<SessionResponse>, SessionError> {
    let owner = state.tenants.owner(&request.tenant_id);
    let response = state.sessions.agree(&request, owner)?;
    let tenant_id = &request.tenant_id;
    tracing::info!("Agreed desktop session for tenant {tenant_id}");
    Ok(LxJson(response))
}

impl IntoResponse for SessionError {
    fn into_response(self) -> Response {
        let kind = match &self {
            Self::BadRequest(_) => HostdErrorKind::Rejection,
            Self::NotOwner => HostdErrorKind::NotOwner,
            Self::NoSession => HostdErrorKind::NoSession,
            Self::NotRunning(_) => HostdErrorKind::NotRunning,
            Self::NoDesktop(err) | Self::NoSound(err) => {
                tracing::warn!("{self}: {err:#}");
                HostdErrorKind::NoDesktop
            }
        };
        api::error_response(kind, self.to_string())
    }
}

#[cfg(test)]
pub(crate) mod test {
    use lexe_cloud_core::{attest::Nonce, keys::RootSecret};
    use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
    use secrecy::{ExposeSecret, Secret};

    use super::*;

    /// The tenant every test session is for.
    pub(crate) fn tenant() -> TenantId {
        TenantId::from_array([1; 16])
    }

    pub(crate) fn root_secret(byte: u8) -> RootSecret {
        RootSecret::new(Secret::new([byte; 32]))
    }

    /// A fresh host key, as `tls::generate` makes.
    pub(crate) fn host_key() -> Arc<HostKey> {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &rng,
        )
        .unwrap();
        let key = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            pkcs8.as_ref(),
            &rng,
        )
        .unwrap();
        Arc::new(HostKey::new(key))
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
        response
            .sig
            .verify(host_key_pk, &transcript)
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
        let sessions = Sessions::new(host_key.clone());
        let (request, secret) = client(&root_secret(1));

        // Not provisioned yet, then provisioned by someone else.
        let err = sessions.agree(&request, None).unwrap_err();
        assert!(matches!(err, SessionError::NotOwner), "{err}");
        let other = Some(root_secret(2).derive_user_pk());
        let err = sessions.agree(&request, other).unwrap_err();
        assert!(matches!(err, SessionError::NotOwner), "{err}");

        let owner = Some(root_secret(1).derive_user_pk());
        let response = sessions.agree(&request, owner).unwrap();
        let key =
            client_key(host_key.public_key(), &request, &response, secret);
        let host_side = sessions.open(&response.session_id, &tenant()).unwrap();
        assert_eq!(key.expose_secret(), host_side.expose_secret());

        // A session opens once.
        let err = sessions.open(&response.session_id, &tenant()).unwrap_err();
        assert!(matches!(err, SessionError::NoSession), "{err}");
    }

    #[test]
    fn sessions_open_for_their_tenant_until_they_expire() {
        let sessions = Sessions::new(host_key());
        let owner = Some(root_secret(1).derive_user_pk());
        let (request, _) = client(&root_secret(1));

        let response = sessions.agree(&request, owner).unwrap();
        let other = TenantId::from_array([2; 16]);
        let err = sessions.open(&response.session_id, &other).unwrap_err();
        assert!(matches!(err, SessionError::NoSession), "{err}");

        let response = sessions.agree(&request, owner).unwrap();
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
        let owner = Some(root_secret.derive_user_pk());
        let request = SessionRequest::sign(
            &root_secret.derive_user_key_pair(),
            tenant(),
            SessionPk::new([4; 65]),
            Nonce::new([3; 32]),
        );
        let err = sessions.agree(&request, owner).unwrap_err();
        assert!(matches!(err, SessionError::BadRequest(_)), "{err}");
    }
}
