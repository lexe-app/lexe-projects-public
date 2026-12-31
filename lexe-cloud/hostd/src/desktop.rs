//! `GET /tenants/{tenant_id}/desktop?session=<id>`: the container's VNC server
//! over a WebSocket, every binary message sealed under the key of a session
//! its owner agreed ([`session`](crate::session)). hostd ends the encryption
//! rather than the container: it is in the measured image already, and the
//! container's VNC server is reachable from the host alone. The desktop's sound
//! ([`audio`](crate::audio)) goes the same way, one way, and its browser
//! service ([`browser`](crate::browser)) both ways, through the same
//! [`open`].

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
    hostd_api::ContainerState,
    ids::ContainerId,
    session::{Direction, Opener, Sealer, SessionId, SessionKey, StreamKind},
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
    session::SessionError,
};

/// Where Xvnc listens in every container (`tenant.nix`).
const VNC_PORT: u16 = 5901;
/// nixos-containers' config for each slot, which names its address.
const CONTAINERS_CONF_DIR: &str = "/etc/nixos-containers";
/// The most of a container's stream one message carries.
const MAX_PAYLOAD: usize = 64 * 1024;
/// The largest message the client may send: a pasted clipboard is the
/// largest thing a VNC client sends.
const MAX_MESSAGE: usize = 1024 * 1024;
/// How long connecting to a container's server may take. A container on the
/// host's own veth accepts at once, or refuses.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a desktop's client may send nothing, not even a ping, before
/// hostd takes it for gone: twice the 30 s at which the control plane's
/// relay pings (its `KEEPALIVE`).
const SILENCE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a container's VNC server may take to listen once its home is in its
/// container, which then boots the rest of the way: the minute
/// nixos-containers gives a container to start.
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// How often, and for how long each time, [`wait_for_desktop`] tries to
/// connect. It ends a container's start, so it is short.
const START_POLL: Duration = Duration::from_millis(50);

/// The desktop: Xvnc, both ways.
const DESKTOP: ContainerStream = ContainerStream {
    name: "desktop",
    kind: StreamKind::Screen,
    port: VNC_PORT,
    max_message: MAX_MESSAGE,
    flow: Flow::Both,
    unreachable: SessionError::NoDesktop,
};

/// Where the containers' servers of one stream are: their VNC servers, their
/// sound's encoders, or their browser services.
#[derive(Copy, Clone, Debug)]
pub enum Servers {
    /// In each slot's container, at the address nixos-containers gives it.
    Containers,
    /// One server for every container: `--platform none`'s.
    Fake(SocketAddr),
}

/// One of a container's streams, each over a WebSocket of its own.
pub struct ContainerStream {
    /// What it carries, for the logs.
    pub name: &'static str,
    /// Which stream it is, as sessions bind them.
    pub kind: StreamKind,
    /// Where its server listens in every container (`tenant.nix`).
    pub port: u16,
    /// The largest message the client may send.
    pub max_message: usize,
    pub flow: Flow,
    /// The error for a server that doesn't answer.
    pub unreachable: fn(anyhow::Error) -> SessionError,
}

/// Which way a container's stream goes over its WebSocket.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Flow {
    /// Both ways, as the desktop's: the client's messages go to the container.
    Both,
    /// From the container only, as its sound: any binary message from the
    /// client closes the socket, as one that fails to open does.
    ToClient,
}

/// The session that opens a container's stream.
#[derive(Deserialize)]
pub struct SessionQuery {
    pub session: SessionId,
}

/// `GET /tenants/{tenant_id}/desktop?session=<id>`
pub async fn desktop(
    State(state): State<RouterState>,
    LxPath(container_id): LxPath<ContainerId>,
    LxQuery(SessionQuery { session }): LxQuery<SessionQuery>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, SessionError> {
    open(&state, state.vnc, &DESKTOP, container_id, session, upgrade).await
}

/// Opens `container_id`'s `stream`, whose server is among `servers`, with
/// `session`: the session opens once and only its own stream, the container
/// must run, and its server must answer before the socket opens.
pub async fn open(
    state: &RouterState,
    servers: Servers,
    stream: &'static ContainerStream,
    container_id: ContainerId,
    session: SessionId,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, SessionError> {
    let upgrade =
        upgrade.map_err(|e| SessionError::BadRequest(e.body_text()))?;

    let key = state.sessions.open(&session, &container_id, stream.kind)?;
    let slot = running_slot(state, &container_id).await?;
    let server = servers
        .connect(&slot, stream.port)
        .await
        .map_err(stream.unreachable)?;

    let name = stream.name;
    tracing::info!("Opening the {name} of container {container_id}");
    let response =
        upgrade.max_message_size(stream.max_message).on_upgrade(
            move |socket| async move {
                match serve(socket, server, &key, stream.flow).await {
                    Ok(()) =>
                        tracing::info!("Closed the {name} of {container_id}"),
                    Err(e) => tracing::warn!(
                        "Closed the {name} of {container_id}: {e:#}"
                    ),
                }
            },
        );
    Ok(response)
}

/// The slot of `container_id`, if it runs.
async fn running_slot(
    state: &RouterState,
    container_id: &ContainerId,
) -> Result<String, SessionError> {
    state
        .containers
        .status(container_id)
        .await
        .filter(|t| t.state == ContainerState::Running)
        .map(|t| t.slot)
        .ok_or(SessionError::NotRunning(*container_id))
}

/// Waits until the VNC server of the container in `slot` accepts connections,
/// for at most [`START_TIMEOUT`].
pub async fn wait_for_desktop(vnc: Servers, slot: &str) -> anyhow::Result<()> {
    let addr = vnc.addr(slot, VNC_PORT).await?;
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

impl Servers {
    /// Connects to the server of the container in `slot`, at `port` in its
    /// container, within [`CONNECT_TIMEOUT`].
    async fn connect(self, slot: &str, port: u16) -> anyhow::Result<TcpStream> {
        let addr = self.addr(slot, port).await?;
        tokio::time::timeout(CONNECT_TIMEOUT, connect_stream(addr))
            .await
            .with_context(|| format!("Timed out connecting to {addr}"))?
    }

    /// Where the server of the container in `slot` listens, at `port` in its
    /// container.
    async fn addr(self, slot: &str, port: u16) -> anyhow::Result<SocketAddr> {
        match self {
            Self::Containers =>
                Ok(SocketAddr::new(container_ip(slot).await?, port)),
            Self::Fake(addr) => Ok(addr),
        }
    }
}

/// Connects to a container's stream at `addr` without Nagle's algorithm, so
/// that small messages, a key or a click, go at once rather than wait on a
/// delayed ACK.
async fn connect_stream(addr: SocketAddr) -> anyhow::Result<TcpStream> {
    let stream = TcpStream::connect(addr)
        .await
        .with_context(|| format!("Failed to connect to {addr}"))?;
    stream
        .set_nodelay(true)
        .context("Failed to set TCP_NODELAY")?;
    Ok(stream)
}

/// The address of the container in `slot`.
async fn container_ip(slot: &str) -> anyhow::Result<IpAddr> {
    let path = format!("{CONTAINERS_CONF_DIR}/{slot}.conf");
    let conf = tokio::fs::read_to_string(&path)
        .await
        .with_context(|| format!("Failed to read {path}"))?;
    conf.lines()
        .find_map(|line| line.strip_prefix("LOCAL_ADDRESS="))
        .with_context(|| format!("No LOCAL_ADDRESS in {path}"))?
        .parse::<IpAddr>()
        .with_context(|| format!("Malformed LOCAL_ADDRESS in {path}"))
}

/// Carries a container's `stream` until either end closes, the client goes
/// silent for [`SILENCE_TIMEOUT`], or a message fails to open, which closes
/// the socket with a policy violation. Returning drops the socket and the
/// stream.
async fn serve(
    socket: WebSocket,
    stream: TcpStream,
    key: &SessionKey,
    flow: Flow,
) -> anyhow::Result<()> {
    // A timer rather than a failed write, which a half-open connection
    // may block for many minutes before failing.
    let heard = Notify::new();
    tokio::select! {
        result = pump(socket, stream, key, flow, &heard) => result,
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

/// Carries a container's stream, notifying `heard` of every message the client
/// sends.
async fn pump(
    mut socket: WebSocket,
    mut stream: TcpStream,
    key: &SessionKey,
    flow: Flow,
    heard: &Notify,
) -> anyhow::Result<()> {
    let mut sealer = Sealer::new(key, Direction::HostToClient);
    let mut opener = match flow {
        Flow::Both => Some(Opener::new(key, Direction::ClientToHost)),
        Flow::ToClient => None,
    };
    let mut buf = vec![0u8; MAX_PAYLOAD];
    loop {
        tokio::select! {
            read = stream.read(&mut buf) => {
                let len = read.context("Failed to read from the container")?;
                if len == 0 {
                    close(socket, close_code::NORMAL, "Container closed").await;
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
                        let payload = opener
                            .as_mut()
                            .and_then(|opener| opener.open(message.into()).ok());
                        let Some(payload) = payload else {
                            close(socket, close_code::POLICY, "Bad frame").await;
                            bail!("Bad frame");
                        };
                        stream
                            .write_all(&payload)
                            .await
                            .context("Failed to write to the container")?;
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
pub(crate) mod test {
    use std::{collections::BTreeSet, sync::Arc};

    use futures_util::{SinkExt, StreamExt};
    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        hostd_api::{ErrorResponse, HostdErrorKind, ProvisionRequest},
        ids::{DataDiskId, InstanceId},
        measure::Sha256Digest,
        session::{self, SessionRequest, SessionResponse},
    };
    use lexe_tokio::task::LxTask;
    use tokio::{
        net::{TcpListener, TcpSocket},
        time::Instant,
    };
    use tokio_tungstenite::{
        MaybeTlsStream, WebSocketStream,
        tungstenite::{self, protocol::frame::coding::CloseCode},
    };

    use super::*;
    use crate::{
        api::{self, Release},
        containers::Containers,
        load,
        platform::Platform,
        provision::ProvisionKeys,
        role::HostRole,
        runner::{FakeRunner, Runner},
        service_only::ServiceOnlyHomes,
        session::{
            Sessions,
            test::{client, container, host_key, root_secret},
        },
    };

    pub(crate) type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;

    /// What every fake encoder sends as each connection opens.
    pub(crate) const SOUND: &[u8] = b"\x00\x0fan Opus packet";

    /// A fake host, served over plain HTTP, whose desktops and browsers echo
    /// and whose sound is [`SOUND`].
    pub(crate) struct FakeHost {
        pub addr: SocketAddr,
        /// The public key of its host key.
        host_key_pk: Vec<u8>,
        /// Notified as each connection to its VNC server ends.
        vnc_closed: Arc<Notify>,
        /// Notified as each connection to its encoder ends.
        pub audio_closed: Arc<Notify>,
    }

    /// Binds a port and doesn't listen on it, so connections to it are
    /// refused while the socket lives. A port only found free could go to
    /// another test's listener meanwhile.
    pub(crate) fn unanswered_port() -> (TcpSocket, SocketAddr) {
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind(([127, 0, 0, 1], 0).into()).unwrap();
        let addr = socket.local_addr().unwrap();
        (socket, addr)
    }

    /// A fake VNC server or browser service that echoes what it reads, and
    /// notifies `closed` as each connection ends.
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

    /// A fake encoder that sends [`SOUND`] as each connection opens, then
    /// nothing, and notifies `closed` as each connection ends.
    async fn sound_server(closed: Arc<Notify>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        LxTask::spawn("sound server", async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let closed = closed.clone();
                LxTask::spawn("sound", async move {
                    stream.write_all(SOUND).await.unwrap();
                    // Until hostd hangs up.
                    let _ = stream.read(&mut [0]).await;
                    closed.notify_one();
                })
                .detach();
            }
        })
        .detach();
        addr
    }

    pub(crate) async fn fake_host() -> FakeHost {
        fake_host_with(|_| ()).await
    }

    /// A fake host, its state as `change` leaves it.
    pub(crate) async fn fake_host_with(
        change: impl FnOnce(&mut RouterState),
    ) -> FakeHost {
        let host_key = host_key();
        let host_key_pk = host_key.public_key().to_vec();
        let vnc_closed = Arc::new(Notify::new());
        let audio_closed = Arc::new(Notify::new());
        let browser_closed = Arc::new(Notify::new());
        let runner = Arc::new(Runner::Fake(FakeRunner::default()));
        let containers =
            Containers::new(vec!["slot1".to_owned()], runner.clone());
        let service_only =
            ServiceOnlyHomes::new(Vec::new(), BTreeSet::new(), runner);
        let mut state = RouterState {
            platform: Arc::new(Platform::Fake),
            release: Arc::new(Release {
                version: semver::Version::new(0, 1, 2),
                debug: true,
            }),
            tls_cert: Sha256Digest::new([8; 32]),
            containers: Arc::new(containers),
            service_only: Arc::new(service_only),
            control_token: None,
            sessions: Arc::new(Sessions::new(host_key.clone())),
            provision_keys: Arc::new(ProvisionKeys::new(host_key)),
            kms: None,
            role: Arc::new(HostRole::default()),
            vnc: Servers::Fake(echo_server(vnc_closed.clone()).await),
            audio: Servers::Fake(sound_server(audio_closed.clone()).await),
            browser: Servers::Fake(echo_server(browser_closed).await),
            load: Arc::new(load::test::fixture()),
        };
        change(&mut state);
        let router = api::router(state);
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
            audio_closed,
        }
    }

    async fn post<T: serde::Serialize>(
        url: String,
        body: &T,
    ) -> reqwest::Response {
        let client = reqwest::Client::new();
        client.post(url).json(body).send().await.unwrap()
    }

    /// Provisions [`container`] with `root_secret(1)`.
    pub(crate) async fn provision(host: &FakeHost) {
        let provision = ProvisionRequest::new(
            container(),
            InstanceId::from_array([2; 16]),
            DataDiskId::from_array([3; 16]),
            &root_secret(1),
        );
        let url = format!("http://{}/provision", host.addr);
        assert_eq!(post(url, &provision).await.status(), 200);
    }

    /// Agrees a session for [`container`] as its owner, bound to no stream: its
    /// key and id.
    pub(crate) async fn agree(host: &FakeHost) -> (SessionKey, SessionId) {
        agree_for(host, None).await
    }

    /// [`agree`], the session bound to `stream`, if to any.
    pub(crate) async fn agree_for(
        host: &FakeHost,
        stream: Option<StreamKind>,
    ) -> (SessionKey, SessionId) {
        let (request, client_key) = client(&root_secret(1));
        let request = SessionRequest { stream, ..request };
        let url = format!("http://{}/session", host.addr);
        let response = post(url, &request).await;
        assert_eq!(response.status(), 200);
        let response = response.json::<SessionResponse>().await.unwrap();
        let cert_key = &host.host_key_pk;
        let key =
            session::agree(&request, &response, client_key, cert_key).unwrap();
        (key, response.session_id)
    }

    /// The URL of [`container`]'s `stream` (`desktop`, `audio` or `browser`)
    /// for `session_id`.
    pub(crate) fn stream_url(
        host: &FakeHost,
        stream: &str,
        session_id: &SessionId,
    ) -> String {
        let addr = host.addr;
        let container_id = container();
        format!(
            "ws://{addr}/tenants/{container_id}/{stream}?session={session_id}"
        )
    }

    /// The status and [`ErrorResponse`] with which hostd refuses `url`.
    pub(crate) async fn refused(url: &str) -> (u16, ErrorResponse) {
        let err = tokio_tungstenite::connect_async(url).await.unwrap_err();
        let tungstenite::Error::Http(response) = err else {
            panic!("expected an HTTP error, got {err}");
        };
        let status = response.status().as_u16();
        let body = response.into_body().unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    /// Provisions [`container`], agrees a session as its owner, and opens its
    /// desktop. Returns the client's socket, its sealer and opener, and the
    /// desktop's URL.
    async fn open_desktop(host: &FakeHost) -> (Client, Sealer, Opener, String) {
        provision(host).await;
        let (key, session_id) = agree(host).await;
        let url = stream_url(host, "desktop", &session_id);
        let (socket, _) = tokio_tungstenite::connect_async(&url).await.unwrap();
        let sealer = Sealer::new(&key, Direction::ClientToHost);
        let opener = Opener::new(&key, Direction::HostToClient);
        (socket, sealer, opener, url)
    }

    /// Sends `payload` through a stream that echoes, and checks that it does.
    pub(crate) async fn echo(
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

        // Before the container is provisioned, nobody owns it.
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
        let (status, body) = refused(&url).await;
        assert_eq!(status, 403);
        assert_eq!(body.code, HostdErrorKind::NoSession.code());
        assert!(body.msg.contains("No such session"), "{}", body.msg);
    }

    /// Waiting for a desktop returns once its VNC server accepts
    /// connections.
    #[tokio::test]
    async fn waits_for_the_desktop_to_listen() {
        let (socket, addr) = unanswered_port();
        let vnc = Servers::Fake(addr);
        let waiting = LxTask::spawn("wait", wait_for_desktop(vnc, "slot1"));
        tokio::time::sleep(START_POLL * 3).await;
        assert!(!waiting.is_finished());

        let _listener = socket.listen(1).unwrap();
        waiting.await.unwrap().unwrap();
    }

    /// A desktop that never listens fails to start.
    #[tokio::test(start_paused = true)]
    async fn a_desktop_that_never_listens_fails() {
        let (_socket, addr) = unanswered_port();
        let started = Instant::now();
        let err = wait_for_desktop(Servers::Fake(addr), "slot1")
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
    /// provisioned container's id.
    #[tokio::test]
    async fn only_the_owner_opens_a_desktop() {
        let host = fake_host().await;
        let addr = host.addr;
        provision(&host).await;

        let (request, _) = client(&root_secret(2));
        let response = post(format!("http://{addr}/session"), &request).await;
        assert_eq!(response.status(), 403);
        let body = response.json::<ErrorResponse>().await.unwrap();
        let not_owner = ErrorResponse::new(
            HostdErrorKind::NotOwner,
            "Not signed by the container's owner",
        );
        assert_eq!(body, not_owner);

        // The right request for an unknown container reads the same.
        let (mut request, _) = client(&root_secret(1));
        request.container_id = ContainerId::from_array([9; 16]);
        let request = SessionRequest::sign(
            &root_secret(1).derive_user_key_pair(),
            request.container_id,
            request.client_pk,
            request.nonce,
        );
        let response = post(format!("http://{addr}/session"), &request).await;
        assert_eq!(response.status(), 403);
    }
}
