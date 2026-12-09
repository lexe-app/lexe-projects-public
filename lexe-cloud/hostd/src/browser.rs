//! `GET /tenants/{tenant_id}/browser?session=<id>`: the container's browser
//! service (`lexe-cloud browser serve`) over a WebSocket, sealed as its
//! desktop is ([`desktop`]), under a session of its own. hostd carries the
//! bytes both ways and parses none of them: the service reads its own
//! requests.

use axum::{
    extract::{
        State,
        ws::{WebSocketUpgrade, rejection::WebSocketUpgradeRejection},
    },
    response::Response,
};
use lexe_cloud_core::{ids::ContainerId, session::StreamKind};

use crate::{
    api::RouterState,
    desktop::{self, ContainerStream, Flow, SessionQuery},
    extract::{LxPath, LxQuery},
    session::SessionError,
};

/// Where the browser service listens in every container (`tenant.nix`).
const BROWSER_PORT: u16 = 5903;
/// The largest message the client may send, as the desktop's: the CLI
/// seals at most 64 KiB of a request in each.
const MAX_MESSAGE: usize = 1024 * 1024;
/// The browser service, both ways.
const BROWSER: ContainerStream = ContainerStream {
    name: "browser",
    kind: StreamKind::Browser,
    port: BROWSER_PORT,
    max_message: MAX_MESSAGE,
    flow: Flow::Both,
    unreachable: SessionError::NoBrowser,
};

/// `GET /tenants/{tenant_id}/browser?session=<id>`
pub async fn browser(
    State(state): State<RouterState>,
    LxPath(container_id): LxPath<ContainerId>,
    LxQuery(SessionQuery { session }): LxQuery<SessionQuery>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, SessionError> {
    let servers = state.browser;
    desktop::open(&state, servers, &BROWSER, container_id, session, upgrade)
        .await
}

#[cfg(test)]
mod test {
    use lexe_cloud_core::{
        hostd_api::HostdErrorKind,
        session::{Direction, Opener, Sealer},
    };
    use tokio::net::TcpListener;

    use super::*;
    use crate::desktop::{
        Servers,
        test::{
            agree, agree_for, echo, fake_host, fake_host_with, provision,
            refused, stream_url,
        },
    };

    const BOUND: Option<StreamKind> = Some(StreamKind::Browser);

    /// The browser carries the client's bytes to the service and back,
    /// sealed under its session's key, which opens it once.
    #[tokio::test]
    async fn browser_is_sealed_both_ways() {
        let host = fake_host().await;
        provision(&host).await;
        let (key, session) = agree_for(&host, BOUND).await;
        let url = stream_url(&host, "browser", &session);
        let (mut socket, _) =
            tokio_tungstenite::connect_async(&url).await.unwrap();
        let mut sealer = Sealer::new(&key, Direction::ClientToHost);
        let mut opener = Opener::new(&key, Direction::HostToClient);
        let request = b"\x00\x00\x00\x02{}";
        echo(&mut socket, &mut sealer, &mut opener, request).await;

        let (status, body) = refused(&url).await;
        assert_eq!(status, 403);
        assert_eq!(body.code, HostdErrorKind::NoSession.code());
    }

    /// A container whose browser service doesn't answer is refused before its
    /// socket opens, as one whose sound doesn't.
    #[tokio::test]
    async fn a_service_that_does_not_answer_is_refused() {
        // A free port, which nothing listens on.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let browser = Servers::Fake(addr);
        let host = fake_host_with(|state| state.browser = browser).await;
        provision(&host).await;
        let (_, session) = agree_for(&host, BOUND).await;

        let (status, body) =
            refused(&stream_url(&host, "browser", &session)).await;
        assert_eq!(status, 502);
        assert_eq!(body.code, HostdErrorKind::NoDesktop.code());
        assert_eq!(body.msg, "Failed to reach the desktop's browser");
    }

    /// Each stream opens only a session for it: the browser's opens neither
    /// the screen nor the sound, and one for no stream, as the web client's,
    /// doesn't open the browser. So a relay that opens a session on another
    /// stream's route gets a refusal, never a protocol the client didn't
    /// ask for, and the session is gone.
    #[tokio::test]
    async fn sessions_open_only_their_stream() {
        let host = fake_host().await;
        provision(&host).await;
        for (bound, route, own) in [
            (BOUND, "desktop", "browser"),
            (BOUND, "audio", "browser"),
            (None, "browser", "desktop"),
        ] {
            let (_, session) = agree_for(&host, bound).await;
            let (status, body) =
                refused(&stream_url(&host, route, &session)).await;
            assert_eq!(status, 403, "{bound:?} on {route}");
            assert_eq!(body.code, HostdErrorKind::NoSession.code());
            let (status, _) = refused(&stream_url(&host, own, &session)).await;
            assert_eq!(status, 403, "{bound:?} on {own}");
        }

        // The unbound session the web client agrees still opens the screen.
        let (key, session) = agree(&host).await;
        let url = stream_url(&host, "desktop", &session);
        let (mut socket, _) =
            tokio_tungstenite::connect_async(&url).await.unwrap();
        let mut sealer = Sealer::new(&key, Direction::ClientToHost);
        let mut opener = Opener::new(&key, Direction::HostToClient);
        echo(&mut socket, &mut sealer, &mut opener, b"a frame").await;
    }
}
