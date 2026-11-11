//! `GET /tenants/{tenant_id}/desktop?session=<id>`: the tenant's VNC server
//! over a WebSocket, every binary message sealed under the key of a session
//! its owner agreed ([`session`](crate::session)). hostd ends the encryption
//! rather than the tenant: it is in the measured image already, and the
//! tenant's VNC server is reachable from the host alone.

use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use anyhow::{Context, bail};
use axum::{
    extract::{
        State,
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
    sync::Notify,
};

use crate::{
    api::RouterState,
    extract::{LxPath, LxQuery},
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
/// How long a desktop's client may send nothing, not even a ping, before
/// hostd takes it for gone: twice the 30 s at which the control plane's
/// relay pings (its `KEEPALIVE`).
const SILENCE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a tenant's VNC server may take to listen once its container
/// runs: `tenant.nix` gives Xvnc 10 s to open its display.
const START_TIMEOUT: Duration = Duration::from_secs(15);
/// How often, and for how long each time, [`wait_for_desktop`] tries to
/// connect.
const START_POLL: Duration = Duration::from_millis(200);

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
    LxPath(tenant_id): LxPath<TenantId>,
    LxQuery(DesktopQuery { session }): LxQuery<DesktopQuery>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, SessionError> {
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

/// Waits until the VNC server of the tenant in `slot` accepts connections,
/// for at most [`START_TIMEOUT`].
pub async fn wait_for_desktop(vnc: Vnc, slot: &str) -> anyhow::Result<()> {
    let addr = vnc_addr(vnc, slot).await?;
    let accepts = async {
        loop {
            let connect = TcpStream::connect(addr);
            if let Ok(Ok(_)) = tokio::time::timeout(START_POLL, connect).await {
                return;
            }
            tokio::time::sleep(START_POLL).await;
        }
    };
    tokio::time::timeout(START_TIMEOUT, accepts)
        .await
        .with_context(|| {
            let secs = START_TIMEOUT.as_secs();
            format!("The desktop did not start within {secs} s")
        })
}

/// Connects to the VNC server of the tenant in `slot`.
async fn connect(vnc: Vnc, slot: &str) -> anyhow::Result<TcpStream> {
    let addr = vnc_addr(vnc, slot).await?;
    TcpStream::connect(addr)
        .await
        .with_context(|| format!("Failed to connect to {addr}"))
}

/// Where the VNC server of the tenant in `slot` listens.
async fn vnc_addr(vnc: Vnc, slot: &str) -> anyhow::Result<SocketAddr> {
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
    Ok(addr)
}

/// Carries the desktop until either end closes, the client goes silent for
/// [`SILENCE_TIMEOUT`], or a message fails to open, which closes the socket
/// with a policy violation. Returning drops the socket and the VNC
/// connection.
async fn serve(
    socket: WebSocket,
    vnc: TcpStream,
    key: &SessionKey,
) -> anyhow::Result<()> {
    // A timer rather than a failed write, which a half-open connection
    // may block for many minutes before failing.
    let heard = Notify::new();
    tokio::select! {
        result = pump(socket, vnc, key, &heard) => result,
        () = silence(&heard) =>
            bail!("Heard nothing for {}s", SILENCE_TIMEOUT.as_secs()),
    }
}

/// Returns once `heard` goes [`SILENCE_TIMEOUT`] without a notification.
async fn silence(heard: &Notify) {
    while tokio::time::timeout(SILENCE_TIMEOUT, heard.notified())
        .await
        .is_ok()
    {}
}

/// Carries the desktop, notifying `heard` of every message the client sends.
async fn pump(
    mut socket: WebSocket,
    mut vnc: TcpStream,
    key: &SessionKey,
    heard: &Notify,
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
                let message = message.context("Failed to receive")?;
                heard.notify_one();
                match message {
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
        hostd_api::{ErrorResponse, HostdErrorKind, ProvisionRequest},
        ids::{DataDiskId, InstanceId},
        measure::Sha256Digest,
        session::{SessionRequest, SessionResponse},
    };
    use lexe_tokio::task::LxTask;
    use tokio::{net::TcpListener, time::Instant};
    use tokio_tungstenite::{
        MaybeTlsStream, WebSocketStream,
        tungstenite::{self, protocol::frame::coding::CloseCode},
    };

    use super::*;
    use crate::{
        api::{self, Release},
        load,
        platform::Platform,
        provision::ProvisionKeys,
        runner::{FakeRunner, Runner},
        session::{
            Sessions,
            test::{client, client_key, host_key, root_secret, tenant},
        },
        tenants::Tenants,
    };

    type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

    /// A fake host, served over plain HTTP, whose desktops echo.
    struct FakeHost {
        addr: SocketAddr,
        /// The public key of its host key.
        host_key_pk: Vec<u8>,
        /// Notified as each connection to its VNC server ends.
        vnc_closed: Arc<Notify>,
    }

    /// A fake VNC server that echoes what it reads, and notifies `closed` as
    /// each connection ends.
    async fn echo_server(closed: Arc<Notify>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        LxTask::spawn("echo server", async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let closed = closed.clone();
                LxTask::spawn("echo", async move {
                    let (mut rx, mut tx) = stream.split();
                    let _ = tokio::io::copy(&mut rx, &mut tx).await;
                    closed.notify_one();
                })
                .detach();
            }
        })
        .detach();
        addr
    }

    async fn fake_host() -> FakeHost {
        let host_key = host_key();
        let host_key_pk = host_key.public_key().to_vec();
        let vnc_closed = Arc::new(Notify::new());
        let tenants = Tenants::new(
            vec!["slot1".to_owned()],
            Runner::Fake(FakeRunner::default()),
        );
        let router = api::router(RouterState {
            platform: Arc::new(Platform::Fake),
            release: Arc::new(Release {
                version: semver::Version::new(0, 1, 2),
                debug: true,
            }),
            tls_cert: Sha256Digest::new([8; 32]),
            tenants: Arc::new(tenants),
            control_token: None,
            sessions: Arc::new(Sessions::new(host_key.clone())),
            provision_keys: Arc::new(ProvisionKeys::new(host_key)),
            vnc: Vnc::Fake(echo_server(vnc_closed.clone()).await),
            load: Arc::new(load::test::fixture()),
        });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        LxTask::spawn("fake host", async move {
            axum::serve(listener, router).await
        })
        .detach();
        FakeHost {
            addr,
            host_key_pk,
            vnc_closed,
        }
    }

    async fn post<T: serde::Serialize>(
        url: String,
        body: &T,
    ) -> reqwest::Response {
        let client = reqwest::Client::new();
        client.post(url).json(body).send().await.unwrap()
    }

    /// Provisions [`tenant`] with `root_secret(1)`, agrees a session as its
    /// owner, and opens its desktop. Returns the client's socket, its
    /// sealer and opener, and the desktop's URL.
    async fn open_desktop(host: &FakeHost) -> (Client, Sealer, Opener, String) {
        let addr = host.addr;
        let provision = ProvisionRequest {
            tenant_id: tenant(),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            expect_existing: false,
            root_secret: root_secret(1),
        };
        let response = post(format!("http://{addr}/provision"), &provision);
        assert_eq!(response.await.status(), 200);
        let (request, secret) = client(&root_secret(1));
        let response = post(format!("http://{addr}/session"), &request).await;
        assert_eq!(response.status(), 200);
        let response = response.json::<SessionResponse>().await.unwrap();
        let key = client_key(&host.host_key_pk, &request, &response, secret);

        let tenant_id = tenant();
        let session_id = response.session_id;
        let url = format!(
            "ws://{addr}/tenants/{tenant_id}/desktop?session={session_id}"
        );
        let (socket, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        let sealer = Sealer::new(&key, Direction::ClientToHost);
        let opener = Opener::new(&key, Direction::HostToClient);
        (socket, sealer, opener, url)
    }

    /// Sends `payload` through the desktop and checks that it echoes.
    async fn echo(
        socket: &mut Client,
        sealer: &mut Sealer,
        opener: &mut Opener,
        payload: &[u8],
    ) {
        let message = tungstenite::Message::binary(sealer.seal(payload));
        socket.send(message).await.unwrap();
        let echoed = socket.next().await.unwrap().unwrap().into_data();
        assert_eq!(opener.open(echoed.into()).unwrap(), payload);
    }

    /// The owner agrees a session, and its desktop echoes through the
    /// sealed channel until a tampered message closes it.
    #[tokio::test]
    async fn desktop_round_trip_and_tampering() {
        let host = fake_host().await;
        let addr = host.addr;

        // Before the tenant is provisioned, nobody owns it.
        let (request, _) = client(&root_secret(1));
        let response = post(format!("http://{addr}/session"), &request).await;
        assert_eq!(response.status(), 403);

        let (mut socket, mut sealer, mut opener, url) =
            open_desktop(&host).await;
        echo(&mut socket, &mut sealer, &mut opener, b"RFB 003.008\n").await;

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
        assert_eq!(body.code, HostdErrorKind::NoSession.code());
        assert!(body.msg.contains("No such session"), "{}", body.msg);
    }

    /// Waiting for a desktop returns once its VNC server accepts
    /// connections.
    #[tokio::test]
    async fn waits_for_the_desktop_to_listen() {
        // A free port, which nothing listens on until the test binds it.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let vnc = Vnc::Fake(addr);
        let waiting = LxTask::spawn("wait", wait_for_desktop(vnc, "slot1"));
        tokio::time::sleep(START_POLL * 3).await;
        assert!(!waiting.is_finished());

        let _listener = TcpListener::bind(addr).await.unwrap();
        waiting.await.unwrap().unwrap();
    }

    /// A desktop that never listens fails to start.
    #[tokio::test(start_paused = true)]
    async fn a_desktop_that_never_listens_fails() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let started = Instant::now();
        let err = wait_for_desktop(Vnc::Fake(addr), "slot1")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("did not start"), "{err}");
        assert!(started.elapsed() >= START_TIMEOUT);
    }

    /// A client that goes silent without closing, as a relay does when its
    /// network goes, is gone once hostd has heard nothing from it, not
    /// even a ping, for `SILENCE_TIMEOUT`: hostd closes its socket and the
    /// VNC connection behind it.
    #[tokio::test]
    async fn closes_a_desktop_whose_client_is_silent() {
        let host = fake_host().await;
        let (mut socket, mut sealer, mut opener, _) = open_desktop(&host).await;
        echo(&mut socket, &mut sealer, &mut opener, b"RFB 003.008\n").await;

        // A ping keeps it open past the timeout since it opened. Paused time
        // jumps whenever the runtime idles, so it runs as usual while the
        // ping is in flight, lest it jump past hostd's timer first.
        tokio::time::pause();
        let opened = Instant::now();
        tokio::time::sleep(SILENCE_TIMEOUT / 2).await;
        tokio::time::resume();
        let pinged = Instant::now();
        let ping = tungstenite::Message::Ping(Default::default());
        socket.send(ping).await.unwrap();
        let pong = socket.next().await.unwrap().unwrap();
        assert!(pong.is_pong(), "{pong:?}");
        tokio::time::pause();
        let quiet = tokio::time::timeout(SILENCE_TIMEOUT / 2, socket.next());
        assert!(quiet.await.is_err());
        assert!(opened.elapsed() >= SILENCE_TIMEOUT);

        // Then silence closes it, with no close frame for a client taken
        // for gone, and the VNC connection with it.
        tokio::time::sleep_until(pinged + SILENCE_TIMEOUT).await;
        tokio::time::resume();
        let wait = Duration::from_secs(5);
        let closed = tokio::time::timeout(wait, socket.next()).await.unwrap();
        assert!(matches!(closed, None | Some(Err(_))), "{closed:?}");
        let vnc_closed = host.vnc_closed.notified();
        tokio::time::timeout(wait, vnc_closed).await.unwrap();
    }

    /// Someone else's signature never agrees a session, even with a
    /// provisioned tenant's id.
    #[tokio::test]
    async fn only_the_owner_opens_a_desktop() {
        let addr = fake_host().await.addr;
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
        let not_owner = ErrorResponse::new(
            HostdErrorKind::NotOwner,
            "Not signed by the tenant's owner",
        );
        assert_eq!(body, not_owner);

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
