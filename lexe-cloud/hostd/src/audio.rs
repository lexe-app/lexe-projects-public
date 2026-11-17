//! `GET /tenants/{tenant_id}/audio?session=<id>`: the tenant's sound over a
//! WebSocket, sealed as its desktop is ([`desktop`]), under a session of its
//! own: each session's nonces count its messages from zero, so a second
//! stream under the desktop's key would reuse them. The tenant's encoder
//! sends Opus packets, each in RTP behind its 16-bit length (RFC 4571), from
//! the moment hostd connects (`tenant.nix`); hostd seals what it reads and
//! parses none of it. Nothing goes the other way.

use std::{net::SocketAddr, time::Duration};

use anyhow::Context;
use axum::{
    extract::{
        State,
        ws::{WebSocketUpgrade, rejection::WebSocketUpgradeRejection},
    },
    response::Response,
};
use lexe_cloud_core::ids::TenantId;
use tokio::net::TcpStream;

use crate::{
    api::RouterState,
    desktop::{self, Flow, SessionQuery},
    extract::{LxPath, LxQuery},
    session::SessionError,
};

/// Where the encoder listens in every tenant (`tenant.nix`).
const AUDIO_PORT: u16 = 5902;
/// The largest message the client may send: it sends hostd nothing but
/// pings and its close.
const MAX_MESSAGE: usize = 1024;
/// How long connecting to a tenant's encoder may take. A container on the
/// host's own veth accepts at once, or refuses.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Where the tenants' sound encoders are.
#[derive(Copy, Clone, Debug)]
pub enum Audio {
    /// In each slot's container, beside its VNC server.
    Containers,
    /// One encoder plays every tenant's sound: `--platform none`'s.
    Fake(SocketAddr),
}

/// `GET /tenants/{tenant_id}/audio?session=<id>`
pub async fn audio(
    State(state): State<RouterState>,
    LxPath(tenant_id): LxPath<TenantId>,
    LxQuery(SessionQuery { session }): LxQuery<SessionQuery>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, SessionError> {
    let upgrade =
        upgrade.map_err(|e| SessionError::BadRequest(e.body_text()))?;

    let key = state.sessions.open(&session, &tenant_id)?;
    let slot = desktop::running_slot(&state, &tenant_id).await?;
    let encoder = connect(state.audio, &slot)
        .await
        .map_err(SessionError::NoSound)?;

    tracing::info!("Opening the sound of tenant {tenant_id}");
    let response = upgrade.max_message_size(MAX_MESSAGE).on_upgrade(
        move |socket| async move {
            match desktop::serve(socket, encoder, &key, Flow::ToClient).await {
                Ok(()) => tracing::info!("Closed the sound of {tenant_id}"),
                Err(e) =>
                    tracing::warn!("Closed the sound of {tenant_id}: {e:#}"),
            }
        },
    );
    Ok(response)
}

/// Connects to the encoder of the tenant in `slot`, which starts sending at
/// once.
async fn connect(audio: Audio, slot: &str) -> anyhow::Result<TcpStream> {
    let addr = match audio {
        Audio::Containers =>
            SocketAddr::new(desktop::container_ip(slot).await?, AUDIO_PORT),
        Audio::Fake(addr) => addr,
    };
    tokio::time::timeout(CONNECT_TIMEOUT, desktop::connect_stream(addr))
        .await
        .with_context(|| format!("Timed out connecting to {addr}"))?
}

#[cfg(test)]
mod test {
    use std::sync::Arc;

    use futures_util::{SinkExt, StreamExt};
    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        hostd_api::HostdErrorKind,
        session::{Direction, SessionId},
    };
    use tokio::{net::TcpListener, sync::Notify};
    use tokio_tungstenite::tungstenite::{
        self, protocol::frame::coding::CloseCode,
    };

    use super::*;
    use crate::{
        desktop::test::{
            Client, FakeHost, SOUND, agree, fake_host, fake_host_with,
            provision, refused, stream_url,
        },
        session::{Opener, Sealer, test::tenant},
    };

    /// Opens the sound with `session_id`.
    async fn open_sound(host: &FakeHost, session_id: &SessionId) -> Client {
        let url = stream_url(host, "audio", session_id);
        let (socket, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        socket
    }

    /// The sound opens beside the desktop under a session of its own, and
    /// carries what the encoder sends, sealed under that session's key.
    #[tokio::test]
    async fn sound_is_sealed_under_its_own_session() {
        let host = fake_host().await;
        provision(&host).await;
        let (desktop_key, desktop_session) = agree(&host).await;
        let (key, session) = agree(&host).await;
        let url = stream_url(&host, "desktop", &desktop_session);
        let (_desktop, _) =
            tokio_tungstenite::connect_async(&url).await.unwrap();

        // The desktop's session, open already, doesn't open the sound.
        let url = stream_url(&host, "audio", &desktop_session);
        let (status, body) = refused(&url).await;
        assert_eq!(status, 403);
        assert_eq!(body.code, HostdErrorKind::NoSession.code());

        // Its own does, and its first message opens under its key alone.
        let mut socket = open_sound(&host, &session).await;
        let message = socket.next().await.unwrap().unwrap().into_data();
        let mut desktops = Opener::new(&desktop_key, Direction::HostToClient);
        desktops.open(message.to_vec()).unwrap_err();
        let mut opener = Opener::new(&key, Direction::HostToClient);
        assert_eq!(opener.open(message.into()).unwrap(), SOUND);

        // A session opens one stream.
        let (status, _) =
            refused(&stream_url(&host, "desktop", &session)).await;
        assert_eq!(status, 403);
    }

    /// The sound goes one way. Pings keep it open, but any binary message
    /// from the client, even one sealed under its key, closes it as a bad
    /// frame closes the desktop, and the encoder's connection with it.
    #[tokio::test]
    async fn a_message_from_the_client_closes_the_sound() {
        let host = fake_host().await;
        provision(&host).await;
        let (key, session) = agree(&host).await;
        let mut socket = open_sound(&host, &session).await;
        socket.next().await.unwrap().unwrap();

        let ping = tungstenite::Message::Ping(Default::default());
        socket.send(ping).await.unwrap();
        let pong = socket.next().await.unwrap().unwrap();
        assert!(pong.is_pong(), "{pong:?}");

        let sealed = Sealer::new(&key, Direction::ClientToHost).seal(b"input");
        let message = tungstenite::Message::binary(sealed);
        socket.send(message).await.unwrap();
        let closed = socket.next().await.unwrap().unwrap();
        let tungstenite::Message::Close(Some(frame)) = closed else {
            panic!("expected a close frame, got {closed:?}");
        };
        assert_eq!(frame.code, CloseCode::Policy);
        let wait = Duration::from_secs(5);
        let audio_closed = host.audio_closed.notified();
        tokio::time::timeout(wait, audio_closed).await.unwrap();
    }

    /// No session but one agreed for the tenant opens its sound.
    #[tokio::test]
    async fn unknown_and_other_tenants_sessions_are_refused() {
        let host = fake_host().await;
        provision(&host).await;

        let unknown = SessionId::from_array([7; 16]);
        let (status, body) =
            refused(&stream_url(&host, "audio", &unknown)).await;
        assert_eq!(status, 403);
        assert_eq!(body.code, HostdErrorKind::NoSession.code());

        let (_, session) = agree(&host).await;
        let addr = host.addr;
        let other = TenantId::from_array([9; 16]);
        assert_ne!(other, tenant());
        let url =
            format!("ws://{addr}/tenants/{other}/audio?session={session}");
        let (status, body) = refused(&url).await;
        assert_eq!(status, 403);
        assert_eq!(body.code, HostdErrorKind::NoSession.code());
    }

    /// A tenant whose encoder doesn't answer is refused before its socket
    /// opens, as one whose desktop doesn't.
    #[tokio::test]
    async fn an_encoder_that_does_not_answer_is_refused() {
        // A free port, which nothing listens on.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let audio = Audio::Fake(addr);
        let host = fake_host_with(audio, Arc::new(Notify::new())).await;
        provision(&host).await;
        let (_, session) = agree(&host).await;

        let (status, body) =
            refused(&stream_url(&host, "audio", &session)).await;
        assert_eq!(status, 502);
        assert_eq!(body.code, HostdErrorKind::NoDesktop.code());
        assert_eq!(body.msg, "Failed to reach the desktop's sound");
    }
}
