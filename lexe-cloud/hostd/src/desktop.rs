//! `GET /tenants/{tenant_id}/desktop?session=<id>`: the tenant's VNC server
//! over a WebSocket, every binary message sealed under the key of a session
//! its owner agreed ([`session`](crate::session)). hostd ends the encryption
//! rather than the tenant: it is in the measured image already, and the
//! tenant's VNC server is reachable from the host alone.

use std::net::{IpAddr, SocketAddr};

use anyhow::{Context, bail};
use axum::{
    extract::{
        Path, Query, State,
        rejection::{PathRejection, QueryRejection},
        ws::{
            CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code,
            rejection::WebSocketUpgradeRejection,
        },
    },
    response::Response,
};
use lexe_cloud_core::{
    hostd_api::TenantState,
    ids::TenantId,
    session::{Direction, SessionId, SessionKey},
};
use serde::Deserialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

use crate::{
    api::RouterState,
    session::{Opener, Sealer, SessionError},
};

/// Where Xvnc listens in every tenant (`tenant.nix`).
const VNC_PORT: u16 = 5901;
/// nixos-containers' config for each slot, which names its address.
const CONTAINERS_CONF_DIR: &str = "/etc/nixos-containers";
/// The most of the VNC stream one message carries.
const MAX_PAYLOAD: usize = 64 * 1024;
/// The largest message the client may send: a pasted clipboard is the
/// largest thing a VNC client sends.
const MAX_MESSAGE: usize = 1024 * 1024;

/// Where the tenants' VNC servers are.
#[derive(Copy, Clone, Debug)]
pub enum Vnc {
    /// In each slot's container, at the address nixos-containers gives it.
    Containers,
    /// One VNC server shows every tenant's desktop: `--platform none`'s.
    Fake(SocketAddr),
}

#[derive(Deserialize)]
pub struct DesktopQuery {
    session: SessionId,
}

/// `GET /tenants/{tenant_id}/desktop?session=<id>`
pub async fn desktop(
    State(state): State<RouterState>,
    tenant_id: Result<Path<TenantId>, PathRejection>,
    query: Result<Query<DesktopQuery>, QueryRejection>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, SessionError> {
    let Path(tenant_id) =
        tenant_id.map_err(|e| SessionError::BadRequest(e.body_text()))?;
    let Query(DesktopQuery { session }) =
        query.map_err(|e| SessionError::BadRequest(e.body_text()))?;
    let upgrade =
        upgrade.map_err(|e| SessionError::BadRequest(e.body_text()))?;

    let key = state.sessions.open(&session, &tenant_id)?;
    let slot = state
        .tenants
        .list()
        .await
        .into_iter()
        .find(|t| t.tenant_id == tenant_id && t.state == TenantState::Running)
        .map(|t| t.slot)
        .ok_or(SessionError::NotRunning(tenant_id))?;
    let vnc = connect(state.vnc, &slot)
        .await
        .map_err(SessionError::NoDesktop)?;

    tracing::info!("Opening the desktop of tenant {tenant_id}");
    let response = upgrade.max_message_size(MAX_MESSAGE).on_upgrade(
        move |socket| async move {
            match serve(socket, vnc, &key).await {
                Ok(()) => tracing::info!("Closed the desktop of {tenant_id}"),
                Err(e) =>
                    tracing::warn!("Closed the desktop of {tenant_id}: {e:#}"),
            }
        },
    );
    Ok(response)
}

/// Connects to the VNC server of the tenant in `slot`.
async fn connect(vnc: Vnc, slot: &str) -> anyhow::Result<TcpStream> {
    let addr = match vnc {
        Vnc::Containers => {
            let path = format!("{CONTAINERS_CONF_DIR}/{slot}.conf");
            let conf = tokio::fs::read_to_string(&path)
                .await
                .with_context(|| format!("Failed to read {path}"))?;
            let ip = conf
                .lines()
                .find_map(|line| line.strip_prefix("LOCAL_ADDRESS="))
                .with_context(|| format!("No LOCAL_ADDRESS in {path}"))?
                .parse::<IpAddr>()
                .with_context(|| {
                    format!("Malformed LOCAL_ADDRESS in {path}")
                })?;
            SocketAddr::new(ip, VNC_PORT)
        }
        Vnc::Fake(addr) => addr,
    };
    TcpStream::connect(addr)
        .await
        .with_context(|| format!("Failed to connect to {addr}"))
}

/// Carries the desktop until either end closes or a message fails to open,
/// which closes the socket with a policy violation.
async fn serve(
    mut socket: WebSocket,
    mut vnc: TcpStream,
    key: &SessionKey,
) -> anyhow::Result<()> {
    let mut sealer = Sealer::new(key, Direction::HostToClient);
    let mut opener = Opener::new(key, Direction::ClientToHost);
    let mut buf = vec![0u8; MAX_PAYLOAD];
    loop {
        tokio::select! {
            read = vnc.read(&mut buf) => {
                let len = read.context("Failed to read from VNC")?;
                if len == 0 {
                    close(socket, close_code::NORMAL, "Desktop closed").await;
                    return Ok(());
                }
                let message = sealer.seal(&buf[..len]);
                socket
                    .send(Message::Binary(message.into()))
                    .await
                    .context("Failed to send")?;
            }
            message = socket.recv() => {
                let Some(message) = message else { return Ok(()) };
                match message.context("Failed to receive")? {
                    Message::Binary(message) => {
                        let Ok(payload) = opener.open(message.into()) else {
                            close(socket, close_code::POLICY, "Bad frame").await;
                            bail!("Bad frame");
                        };
                        vnc.write_all(&payload)
                            .await
                            .context("Failed to write to VNC")?;
                    }
                    Message::Text(_) => {
                        close(socket, close_code::UNSUPPORTED, "Text").await;
                        bail!("Text message");
                    }
                    Message::Close(_) => return Ok(()),
                    Message::Ping(_) | Message::Pong(_) => (),
                }
            }
        }
    }
}

async fn close(mut socket: WebSocket, code: u16, reason: &'static str) {
    let frame = CloseFrame {
        code,
        reason: reason.into(),
    };
    // The client may be gone already.
    let _ = socket.send(Message::Close(Some(frame))).await;
}

#[cfg(test)]
mod test {
    use std::sync::Arc;

    use futures_util::{SinkExt, StreamExt};
    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        hostd_api::{ErrorResponse, ProvisionRequest},
        ids::{DataDiskId, InstanceId},
        measure::Sha256Digest,
        session::{SessionRequest, SessionResponse},
    };
    use ring::signature::KeyPair;
    use semver::Version;
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::{
        self, protocol::frame::coding::CloseCode,
    };

    use super::*;
    use crate::{
        api::{self, Release},
        platform::Platform,
        runner::{FakeRunner, Runner},
        session::{
            Sessions,
            test::{client, client_key, host_key, root_secret, tenant},
        },
        tenants::Tenants,
    };

    /// A fake VNC server that echoes what it reads.
    async fn echo_server() -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                tokio::spawn(async move {
                    let (mut rx, mut tx) = stream.split();
                    let _ = tokio::io::copy(&mut rx, &mut tx).await;
                });
            }
        });
        addr
    }

    /// Serves a fake host over plain HTTP whose desktops echo, and returns
    /// its address and the public key of its host key.
    async fn fake_host() -> (SocketAddr, Vec<u8>) {
        let host_key = host_key();
        let host_key_pk = host_key.public_key().as_ref().to_vec();
        let tenants = Tenants::new(
            vec!["slot1".to_owned()],
            Runner::Fake(FakeRunner::default()),
        );
        let router = api::router(RouterState {
            platform: Arc::new(Platform::Fake),
            release: Arc::new(Release {
                version: Version::new(0, 1, 2),
                debug: true,
            }),
            tls_cert: Sha256Digest::new([8; 32]),
            tenants: Arc::new(tenants),
            control_token: None,
            sessions: Arc::new(Sessions::new(host_key)),
            vnc: Vnc::Fake(echo_server().await),
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        (addr, host_key_pk)
    }

    async fn post<T: serde::Serialize>(
        url: String,
        body: &T,
    ) -> reqwest::Response {
        let client = reqwest::Client::new();
        client.post(url).json(body).send().await.unwrap()
    }

    /// The owner agrees a session, and its desktop echoes through the
    /// sealed channel until a tampered message closes it.
    #[tokio::test]
    async fn desktop_round_trip_and_tampering() {
        let (addr, host_key_pk) = fake_host().await;
        let root_secret = root_secret(1);
        let (request, secret) = client(&root_secret);

        // Before the tenant is provisioned, nobody owns it.
        let response = post(format!("http://{addr}/session"), &request).await;
        assert_eq!(response.status(), 403);

        let provision = ProvisionRequest {
            tenant_id: tenant(),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            expect_existing: false,
            root_secret: crate::session::test::root_secret(1),
        };
        let response = post(format!("http://{addr}/provision"), &provision);
        assert_eq!(response.await.status(), 200);
        let response = post(format!("http://{addr}/session"), &request).await;
        assert_eq!(response.status(), 200);
        let response = response.json::<SessionResponse>().await.unwrap();
        let key = client_key(&host_key_pk, &request, &response, secret);

        let tenant_id = tenant();
        let session_id = response.session_id;
        let url = format!(
            "ws://{addr}/tenants/{tenant_id}/desktop?session={session_id}"
        );
        let (mut socket, _) =
            tokio_tungstenite::connect_async(&url).await.unwrap();
        let mut sealer = Sealer::new(&key, Direction::ClientToHost);
        let mut opener = Opener::new(&key, Direction::HostToClient);
        let hello = sealer.seal(b"RFB 003.008\n");
        socket
            .send(tungstenite::Message::binary(hello))
            .await
            .unwrap();
        let echoed = socket.next().await.unwrap().unwrap().into_data();
        assert_eq!(opener.open(echoed.into()).unwrap(), b"RFB 003.008\n");

        let mut tampered = sealer.seal(b"key event");
        tampered[0] ^= 1;
        socket
            .send(tungstenite::Message::binary(tampered))
            .await
            .unwrap();
        let closed = socket.next().await.unwrap().unwrap();
        let tungstenite::Message::Close(Some(frame)) = closed else {
            panic!("expected a close frame, got {closed:?}");
        };
        assert_eq!(frame.code, CloseCode::Policy);

        // The session opened once.
        let err = tokio_tungstenite::connect_async(&url).await.unwrap_err();
        let tungstenite::Error::Http(response) = err else {
            panic!("expected an HTTP error, got {err}");
        };
        assert_eq!(response.status(), 403);
        let body = response.into_body().unwrap();
        let body = serde_json::from_slice::<ErrorResponse>(&body).unwrap();
        assert!(body.error.contains("No such session"), "{}", body.error);
    }

    /// Someone else's signature never agrees a session, even with a
    /// provisioned tenant's id.
    #[tokio::test]
    async fn only_the_owner_opens_a_desktop() {
        let (addr, _) = fake_host().await;
        let provision = ProvisionRequest {
            tenant_id: tenant(),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            expect_existing: false,
            root_secret: root_secret(1),
        };
        let response = post(format!("http://{addr}/provision"), &provision);
        assert_eq!(response.await.status(), 200);

        let (request, _) = client(&root_secret(2));
        let response = post(format!("http://{addr}/session"), &request).await;
        assert_eq!(response.status(), 403);
        let body = response.json::<ErrorResponse>().await.unwrap();
        assert_eq!(body.error, "Not signed by the tenant's owner");

        // The right request for an unknown tenant reads the same.
        let (mut request, _) = client(&root_secret(1));
        request.tenant_id = TenantId::from_array([9; 16]);
        let request = SessionRequest::sign(
            &root_secret(1).derive_user_key_pair(),
            request.tenant_id,
            request.client_pk,
            request.nonce,
        );
        let response = post(format!("http://{addr}/session"), &request).await;
        assert_eq!(response.status(), 403);
    }
}
