//! hostd's half of a desktop session (`lexe_cloud_core::session`):
//! `POST /session` agrees a key with the container's owner, under which core's
//! `Sealer` and `Opener` frame the desktop stream. A session opens the stream
//! it is bound to, or, bound to none, the screen or the sound.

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
    ids::ContainerId,
    keys::UserPk,
    session::{
        self, SessionId, SessionKey, SessionPk, SessionRequest,
        SessionResponse, StreamKind,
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
    container_id: ContainerId,
    /// The stream it is bound to, if any.
    stream: Option<StreamKind>,
    key: SessionKey,
    agreed_at: Instant,
}

/// Why a session was not agreed or opened.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("{0}")]
    BadRequest(String),
    /// Also for a container this host doesn't have, so that the answer doesn't
    /// say which containers it has.
    #[error("Not signed by the container's owner")]
    NotOwner,
    #[error(
        "No such session, or it expired or is for another container or stream"
    )]
    NoSession,
    #[error("Container {0} is not running")]
    NotRunning(ContainerId),
    #[error("Failed to reach the desktop")]
    NoDesktop(#[source] anyhow::Error),
    #[error("Failed to reach the desktop's sound")]
    NoSound(#[source] anyhow::Error),
    #[error("Failed to reach the desktop's browser")]
    NoBrowser(#[source] anyhow::Error),
}

impl Sessions {
    pub fn new(host_key: Arc<HostKey>) -> Self {
        Self {
            host_key,
            rng: SystemRandom::new(),
            pending: Mutex::new(HashMap::new()),
        }
    }

    /// Agrees a session for `request`'s container with its `owner`, if it has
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
            container_id: request.container_id,
            stream: request.stream,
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

    /// Takes session `id` to open `container_id`'s `stream` with, if it was
    /// agreed for that container within [`SESSION_TTL`], and [`opens`] that
    /// stream. A session opens once: one refused is gone all the same.
    pub fn open(
        &self,
        id: &SessionId,
        container_id: &ContainerId,
        stream: StreamKind,
    ) -> Result<SessionKey, SessionError> {
        let pending = self.pending.lock().unwrap().remove(id);
        match pending {
            Some(pending)
                if pending.container_id == *container_id
                    && pending.agreed_at.elapsed() < SESSION_TTL
                    && opens(pending.stream, stream) =>
                Ok(pending.key),
            _ => Err(SessionError::NoSession),
        }
    }
}

/// Whether a session bound to `bound`, if to any, opens `stream`. One bound
/// to none is the web client's, which binds none yet: it opens the screen or
/// the sound, but never the browser, whose every client binds.
fn opens(bound: Option<StreamKind>, stream: StreamKind) -> bool {
    match bound {
        Some(bound) => bound == stream,
        None => stream != StreamKind::Browser,
    }
}

/// `POST /session`
pub async fn session(
    State(state): State<RouterState>,
    LxJson(request): LxJson<SessionRequest>,
) -> Result<LxJson<SessionResponse>, SessionError> {
    let owner = state.containers.owner(&request.container_id);
    let response = state.sessions.agree(&request, owner)?;
    let container_id = &request.container_id;
    tracing::info!("Agreed desktop session for container {container_id}");
    Ok(LxJson(response))
}

impl IntoResponse for SessionError {
    fn into_response(self) -> Response {
        let kind = match &self {
            Self::BadRequest(_) => HostdErrorKind::Rejection,
            Self::NotOwner => HostdErrorKind::NotOwner,
            Self::NoSession => HostdErrorKind::NoSession,
            Self::NotRunning(_) => HostdErrorKind::NotRunning,
            Self::NoDesktop(err)
            | Self::NoSound(err)
            | Self::NoBrowser(err) => {
                tracing::warn!("{self}: {err:#}");
                HostdErrorKind::NoDesktop
            }
        };
        api::error_response(kind, self.to_string())
    }
}

#[cfg(test)]
pub(crate) mod test {
    use lexe_cloud_core::{
        attest::Nonce,
        keys::RootSecret,
        session::{AgreeError, ClientKey},
    };
    use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
    use secrecy::{ExposeSecret, Secret};

    use super::*;

    /// The stream the tests that don't bind open.
    const SCREEN: StreamKind = StreamKind::Screen;

    /// The container every test session is for.
    pub(crate) fn container() -> ContainerId {
        ContainerId::from_array([1; 16])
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

    /// The client's side (core's): a request for [`container`] signed with
    /// `root_secret`'s user key, and the client's ephemeral key, which
    /// [`session::agree`] takes with hostd's answer.
    pub(crate) fn client(
        root_secret: &RootSecret,
    ) -> (SessionRequest, ClientKey) {
        let client_key = ClientKey::generate(&SystemRandom::new());
        let request = SessionRequest::sign(
            &root_secret.derive_user_key_pair(),
            container(),
            *client_key.pk(),
            Nonce::new([3; 32]),
        );
        (request, client_key)
    }

    #[test]
    fn owner_agrees_a_key_signed_by_the_host() {
        let host_key = host_key();
        let sessions = Sessions::new(host_key.clone());
        let (request, client_key) = client(&root_secret(1));

        // Not provisioned yet, then provisioned by someone else.
        let err = sessions.agree(&request, None).unwrap_err();
        assert!(matches!(err, SessionError::NotOwner), "{err}");
        let other = Some(root_secret(2).derive_user_pk());
        let err = sessions.agree(&request, other).unwrap_err();
        assert!(matches!(err, SessionError::NotOwner), "{err}");

        let owner = Some(root_secret(1).derive_user_pk());
        let response = sessions.agree(&request, owner).unwrap();
        let cert_key = host_key.public_key();
        let key =
            session::agree(&request, &response, client_key, cert_key).unwrap();
        let id = &response.session_id;
        let host_side = sessions.open(id, &container(), SCREEN).unwrap();
        assert_eq!(key.expose_secret(), host_side.expose_secret());

        // A session opens once.
        let err = sessions.open(id, &container(), SCREEN).unwrap_err();
        assert!(matches!(err, SessionError::NoSession), "{err}");
    }

    /// A client agrees no key with an answer another key signed, as from
    /// a host other than the one it verified, or with a request other than
    /// its own.
    #[test]
    fn clients_agree_only_with_the_verified_host() {
        let other_host = host_key();
        let host_key = host_key();
        let sessions = Sessions::new(host_key.clone());
        let owner = Some(root_secret(1).derive_user_pk());

        let (request, client_key) = client(&root_secret(1));
        let response = sessions.agree(&request, owner).unwrap();
        let other_key = other_host.public_key();
        let err = session::agree(&request, &response, client_key, other_key)
            .unwrap_err();
        assert!(matches!(err, AgreeError::BadSig), "{err}");

        let (request, client_key) = client(&root_secret(1));
        let response = sessions.agree(&request, owner).unwrap();
        let (other_request, _) = client(&root_secret(1));
        let cert_key = host_key.public_key();
        let err =
            session::agree(&other_request, &response, client_key, cert_key)
                .unwrap_err();
        assert!(matches!(err, AgreeError::BadSig), "{err}");
    }

    #[test]
    fn sessions_open_for_their_container_until_they_expire() {
        let sessions = Sessions::new(host_key());
        let owner = Some(root_secret(1).derive_user_pk());
        let (request, _) = client(&root_secret(1));

        let response = sessions.agree(&request, owner).unwrap();
        let other = ContainerId::from_array([2; 16]);
        let err = sessions
            .open(&response.session_id, &other, SCREEN)
            .unwrap_err();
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
        let err = sessions.open(&id, &container(), SCREEN).unwrap_err();
        assert!(matches!(err, SessionError::NoSession), "{err}");
    }

    /// A session bound to a stream opens for that stream alone, under the
    /// key its client agreed. One bound to none, as the web client's, opens
    /// for the screen or the sound, never for the browser. Refused, a session
    /// is gone all the same.
    #[test]
    fn sessions_open_for_their_stream() {
        use StreamKind::{Browser, Screen, Sound};
        let host_key = host_key();
        let sessions = Sessions::new(host_key.clone());
        let owner = Some(root_secret(1).derive_user_pk());

        // Whether each binding opens the screen, the sound and the browser.
        let cases = [
            (None, [true, true, false]),
            (Some(Screen), [true, false, false]),
            (Some(Sound), [false, true, false]),
            (Some(Browser), [false, false, true]),
        ];
        for (bound, opens) in cases {
            let streams = [Screen, Sound, Browser].into_iter().zip(opens);
            for (stream, opens) in streams {
                let case = format!("{bound:?} for {stream:?}");
                let (request, client_key) = client(&root_secret(1));
                let request = SessionRequest {
                    stream: bound,
                    ..request
                };
                let response = sessions.agree(&request, owner).unwrap();
                let id = &response.session_id;
                match sessions.open(id, &container(), stream) {
                    Ok(host_side) => {
                        assert!(opens, "{case}");
                        let cert_key = host_key.public_key();
                        let key = session::agree(
                            &request, &response, client_key, cert_key,
                        )
                        .unwrap();
                        let key = key.expose_secret();
                        assert_eq!(key, host_side.expose_secret(), "{case}");
                    }
                    Err(e) => {
                        assert!(!opens, "{case}");
                        assert!(matches!(e, SessionError::NoSession), "{case}");
                    }
                }
                // Not even its own stream opens it now.
                let own = bound.unwrap_or(Screen);
                let err = sessions.open(id, &container(), own).unwrap_err();
                assert!(matches!(err, SessionError::NoSession), "{case}");
            }
        }
    }

    #[test]
    fn bad_client_keys_are_refused() {
        let sessions = Sessions::new(host_key());
        let root_secret = root_secret(1);
        let owner = Some(root_secret.derive_user_pk());
        let request = SessionRequest::sign(
            &root_secret.derive_user_key_pair(),
            container(),
            SessionPk::new([4; 65]),
            Nonce::new([3; 32]),
        );
        let err = sessions.agree(&request, owner).unwrap_err();
        assert!(matches!(err, SessionError::BadRequest(_)), "{err}");
    }
}
