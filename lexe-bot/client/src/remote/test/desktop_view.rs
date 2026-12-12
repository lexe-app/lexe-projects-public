//! A cloud home's desktop view, against a fake host that agrees and opens
//! sessions as hostd does: the view has the host attested, agrees a session
//! bound to the screen, and opens the screen under it, sealed both ways. It
//! closes for good on a tampered stream or a host that fails a check, opens
//! a dropped stream again under a new session, holds what arrives while
//! hidden, and reports the person's input at most once a keepalive. The home
//! hears of the person's control of the desktop.

use futures_util::SinkExt;
use lexe_cloud_core::session::{
    self, Direction, Opener, Sealer, SessionId, SessionKey, SessionPk,
    SessionRequest, SessionResponse, StreamKind,
};
use ring::agreement::{
    self, ECDH_P256, EphemeralPrivateKey, UnparsedPublicKey,
};

use super::*;
use crate::desktop_view::{
    DesktopClosed, DesktopStep, DesktopView, DesktopViewEvent, RECONNECT_WAITS,
    REPORT_EVERY, STAYED_OPEN,
};

/// The VNC server's greeting, which the fake host sends first on a stream.
const GREETING: &[u8] = b"RFB 003.008\n";

/// The fake host's screen: the sessions it agreed and the streams opened.
#[derive(Default)]
pub(super) struct FakeScreen {
    /// How the host signs a session.
    sign: Signing,
    /// Refuses every open, as for a session that expired.
    late: bool,
    /// Each session agreed, in order.
    agreed: Vec<Agreed>,
    /// Each stream opened, in order, until the test drops it.
    streams: Vec<Option<HostStream>>,
    /// What the client sent on each stream, opened.
    sent: Vec<Vec<u8>>,
    /// The streams the client closed.
    ended: Vec<usize>,
    /// When each report of input came.
    reports: Vec<tokio::time::Instant>,
}

/// How the fake host signs a session.
#[derive(Copy, Clone, Default)]
enum Signing {
    /// As hostd does: for the stream the request binds.
    #[default]
    Bound,
    /// For no stream, as a host older than the binding does.
    Unbound,
    /// With a key the attestation didn't bind.
    Forged,
}

struct Agreed {
    id: SessionId,
    request: SessionRequest,
    /// Taken as the session opens: it opens once.
    key: Option<SessionKey>,
}

/// The host's half of an open stream.
struct HostStream {
    to_client: mpsc::Sender<SocketMessage>,
    sealer: Sealer,
}

impl HostStream {
    /// Sends `data`, sealed.
    fn send(&mut self, data: &[u8]) {
        let sealed = SocketMessage::Binary(self.sealer.seal(data));
        self.to_client.try_send(sealed).unwrap();
    }
}

impl Servers {
    /// hostd's `POST /session`, which the relay passes on: agrees a session
    /// with the container's owner alone, signed by the host's attested key
    /// over the transcript.
    pub(super) fn agree_session(&mut self, body: &[u8]) -> Answer {
        let request = parse::<SessionRequest>(body)?;
        let host = self.host.as_ref().unwrap();
        let owner = self.cloud_user.unwrap();
        if request.container_id != host.tenant
            || request.verify(&owner).is_err()
        {
            let msg = "Not signed by the container's owner";
            return Err(refused(403, BotErrorKind::Unauthorized, msg));
        }

        let rng = SystemRandom::new();
        let secret = EphemeralPrivateKey::generate(&ECDH_P256, &rng).unwrap();
        let host_pk = secret.compute_public_key().unwrap();
        let host_pk = SessionPk::try_from_slice(host_pk.as_ref()).unwrap();
        let client_pk =
            UnparsedPublicKey::new(&ECDH_P256, request.client_pk.as_slice());
        let transcript = session::transcript(&request, &host_pk);
        let key = agreement::agree_ephemeral(secret, &client_pk, |ikm| {
            SessionKey::derive(ikm, &transcript)
        })
        .unwrap();
        let sig = match self.screen.sign {
            Signing::Bound => host.sign(&transcript),
            Signing::Unbound => {
                let unbound = SessionRequest {
                    stream: None,
                    ..request.clone()
                };
                host.sign(&session::transcript(&unbound, &host_pk))
            }
            Signing::Forged => FakeHost::new().sign(&transcript),
        };

        let id = SessionId::from_array(SysRng::new().gen_bytes());
        let key = Some(key);
        self.screen.agreed.push(Agreed { id, request, key });
        Ok(json!(SessionResponse {
            session_id: id,
            host_pk,
            sig,
        }))
    }
}

/// Opens the screen's stream with the session that `url` names, as the
/// relay and hostd open it: once, else refused before the upgrade. The host
/// greets first, and keeps what the client sends.
pub(super) fn connect(
    servers: Arc<Mutex<Servers>>,
    native: &NativePlatform,
    url: &str,
) -> BoxFuture<'static, Result<Socket, PlatformError>> {
    let (path, query) = url.split_once('?').unwrap();
    assert!(path.ends_with("/desktop"), "{path}");
    let (session, reports) = query.split_once('&').unwrap();
    assert_eq!(reports, "reports_input=true");
    let session = session.strip_prefix("session=").unwrap();

    let mut locked = servers.lock().unwrap();
    let screen = &mut locked.screen;
    let late = screen.late;
    let agreed = screen
        .agreed
        .iter_mut()
        .find(|a| a.id.to_string() == session);
    let Some(key) = agreed.and_then(|a| a.key.take()).filter(|_| !late) else {
        let refused = PlatformError::Network("Refused".to_owned());
        return Box::pin(async { Err(refused) });
    };
    let (to_server, from_client) = mpsc::unbounded();
    let (to_client, from_server) = mpsc::channel(Socket::QUEUE);
    let mut stream = HostStream {
        to_client,
        sealer: Sealer::new(&key, Direction::HostToClient),
    };
    stream.send(GREETING);
    let n = screen.streams.len();
    screen.streams.push(Some(stream));
    screen.sent.push(Vec::new());
    drop(locked);

    let opener = Opener::new(&key, Direction::ClientToHost);
    native.spawn(Box::pin(read_client(servers, n, opener, from_client)));
    let socket = Socket {
        tx: to_server,
        rx: from_server,
    };
    Box::pin(async { Ok(socket) })
}

/// Keeps what the client sends on stream `n`, opened, and its reports of
/// input, until it closes the stream.
async fn read_client(
    servers: Arc<Mutex<Servers>>,
    n: usize,
    mut opener: Opener,
    mut from_client: mpsc::UnboundedReceiver<SocketMessage>,
) {
    while let Some(message) = from_client.next().await {
        let mut servers = servers.lock().unwrap();
        let screen = &mut servers.screen;
        match message {
            SocketMessage::Binary(sealed) => {
                let payload = opener.open(sealed).expect("Sealed");
                screen.sent[n].extend(payload);
            }
            SocketMessage::Text(text) => {
                assert_eq!(text, "input");
                screen.reports.push(tokio::time::Instant::now());
            }
            SocketMessage::Close { .. } => break,
        }
    }
    servers.lock().unwrap().screen.ended.push(n);
}

/// The cloud home, online, and a view of its desktop.
struct Opened {
    client: Client,
    platform: Arc<TestPlatform>,
    view: DesktopView,
    /// What the home's sessions received.
    received: Arc<Mutex<Vec<ToHome>>>,
}

impl Opened {
    async fn new() -> Self {
        Self::with(|_| ()).await
    }

    /// Opens the view once `set` has set the servers up.
    async fn with(set: impl FnOnce(&mut Servers)) -> Self {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        let (received, _) = lexebot_heard(&platform, &client, home);
        watch.until("online", online(home)).await;
        set(&mut platform.servers());
        let view = client.desktop_view(&home.to_string());
        Self {
            client,
            platform,
            view,
            received,
        }
    }

    async fn next(&self) -> DesktopViewEvent {
        let next = tokio::time::timeout(WAIT, self.view.next());
        next.await.expect("An event")
    }

    /// The steps the view shows until the screen opens, which must come in
    /// order, though a UI may miss one.
    async fn steps_to_open(&self) -> Vec<DesktopStep> {
        let mut steps = Vec::new();
        while steps.last() != Some(&DesktopStep::Open) {
            match self.next().await {
                DesktopViewEvent::Step { step } => steps.push(step),
                event => panic!("Not a step: {event:?}"),
            }
        }
        steps
    }

    /// Waits for the screen to open, and its greeting.
    async fn open(&self) {
        let steps = self.steps_to_open().await;
        let order = [
            DesktopStep::Waking,
            DesktopStep::Checking,
            DesktopStep::Connecting,
            DesktopStep::Reconnecting,
            DesktopStep::Open,
        ];
        let at = steps.iter().map(|s| order.iter().position(|o| o == s));
        assert!(at.is_sorted(), "{steps:?}");
        self.greeted().await;
    }

    async fn greeted(&self) {
        let greeting = DesktopViewEvent::Data {
            data: GREETING.to_vec(),
        };
        assert_eq!(self.next().await, greeting);
    }

    /// Waits for the view to close, for `cause`; its words.
    async fn closed(&self, cause: DesktopClosed) -> String {
        loop {
            if let DesktopViewEvent::Closed {
                cause: why_not,
                why,
            } = self.next().await
            {
                assert_eq!(why_not, cause, "{why}");
                return why;
            }
        }
    }

    /// The changes of control of the desktop that the home heard: each
    /// one's `take`.
    fn controls(&self) -> Vec<bool> {
        controls(&self.received)
    }

    /// What `look` finds of, or does to, the fake host's screen.
    fn screen<R>(&self, look: impl FnOnce(&mut FakeScreen) -> R) -> R {
        look(&mut self.platform.servers().screen)
    }

    /// Has the host send on the first stream back to back, as fast as the
    /// view reads, until the view lets go of it; counts what it sent.
    fn keep_sending(
        &self,
        sent: Arc<AtomicUsize>,
    ) -> tokio::task::JoinHandle<()> {
        let mut stream = self.screen(|s| s.streams[0].take().unwrap());
        tokio::spawn(async move {
            loop {
                let frame = SocketMessage::Binary(stream.sealer.seal(b"frame"));
                if stream.to_client.send(frame).await.is_err() {
                    return;
                }
                sent.fetch_add(1, Ordering::SeqCst);
            }
        })
    }
}

/// The view wakes the desktop, has its host attested, and agrees a session
/// for the container, signed with the user key and bound to the screen
/// alone; under it, the host's greeting arrives opened, and so does what
/// the view sends.
#[tokio::test]
async fn opens_the_screen_under_a_session_bound_to_it() {
    let opened = Opened::new().await;
    opened.open().await;
    opened.view.send(b"RFB 003.008\n");
    let sent = async || opened.screen(|s| s.sent[0] == GREETING);
    poll_until("the client's greeting", sent).await;

    opened.screen(|screen| {
        let [agreed] = screen.agreed.as_slice() else {
            panic!("One session");
        };
        assert_eq!(agreed.request.stream, Some(StreamKind::Screen));
        assert!(agreed.key.is_none(), "Opened once");
    });
}

/// A message from the host that fails to open, or any text from it, closes
/// the view as tampered, and no new session is asked for.
#[tokio::test]
async fn a_tampered_stream_closes_the_view_for_good() {
    let forgeries = [
        SocketMessage::Binary(vec![7; 40]),
        SocketMessage::Text("RFB 003.008\n".to_owned()),
    ];
    for forged in forgeries {
        let opened = Opened::new().await;
        opened.open().await;
        let stream = opened.screen(|s| s.streams[0].take());
        stream.unwrap().to_client.try_send(forged).unwrap();
        let why = opened.closed(DesktopClosed::Tampered).await;
        assert_eq!(
            why,
            "A message from the host failed to verify, so the desktop closed."
        );
        tokio::time::sleep(RECONNECT_WAITS[0] * 5).await;
        assert_eq!(opened.screen(|s| s.agreed.len()), 1);
    }
}

/// A host that fails its check, or whose session another key signed,
/// isn't trusted, and one that signed for no stream is too old: the view
/// closes before any stream opens.
#[tokio::test]
async fn a_host_that_fails_a_check_is_refused() {
    let cases = [
        (Signing::Bound, true, DesktopClosed::Untrusted),
        (Signing::Forged, false, DesktopClosed::Untrusted),
        (Signing::Unbound, false, DesktopClosed::Failed),
    ];
    for (sign, misattest, cause) in cases {
        let opened = Opened::with(|servers| {
            servers.screen.sign = sign;
            servers.misattest = misattest;
        })
        .await;
        let why = opened.closed(cause).await;
        let starts = match cause {
            DesktopClosed::Untrusted => "The cloud home's host failed a check",
            _ => "The host signed the session for no stream",
        };
        assert!(why.starts_with(starts), "{why}");
        assert!(opened.screen(|s| s.streams.is_empty()));
    }
}

/// A stream that drops opens again under a new session, which opens once;
/// a session the host refuses to open, as one gone late, fails the first
/// open at once, and drops the view once the waits run out.
#[tokio::test]
async fn each_stream_opens_under_a_new_session() {
    let opened = Opened::new().await;
    opened.open().await;
    opened.screen(|s| s.streams[0] = None);
    let steps = opened.steps_to_open().await;
    assert_eq!(steps.first(), Some(&DesktopStep::Reconnecting));
    opened.greeted().await;
    opened.screen(|screen| {
        let [first, second] = screen.agreed.as_slice() else {
            panic!("Two sessions");
        };
        assert_ne!(first.id, second.id);
        assert!(first.key.is_none() && second.key.is_none());
    });

    // Once a stream stayed open, its drop has every wait again, each try a
    // new session, which the host doesn't open.
    tokio::time::sleep(STAYED_OPEN).await;
    opened.screen(|s| {
        s.late = true;
        s.streams[1] = None;
    });
    let why = opened.closed(DesktopClosed::Dropped).await;
    assert_eq!(why, "The connection to the desktop closed.");
    let tries = RECONNECT_WAITS.len();
    assert_eq!(opened.screen(|s| s.agreed.len()), 2 + tries);

    let opened = Opened::with(|servers| servers.screen.late = true).await;
    let why = opened.closed(DesktopClosed::Failed).await;
    assert_eq!(why, "Can't reach lexe.cloud. Try again.");
    assert_eq!(opened.screen(|s| s.agreed.len()), 1);
}

/// Input is reported once a keepalive has passed since the stream opened,
/// or since the last report: input before then waits for it, and is
/// reported once.
#[tokio::test]
async fn reports_input_at_most_once_a_keepalive() {
    let opened = Opened::new().await;
    opened.open().await;
    let reports = || opened.screen(|s| s.reports.clone());

    // The stream's opening counts as a report.
    for _ in 0..3 {
        opened.view.input();
    }
    tokio::time::sleep(REPORT_EVERY / 3).await;
    assert!(reports().is_empty());
    poll_until("a report", async || reports().len() == 1).await;
    tokio::time::sleep(REPORT_EVERY * 2).await;
    assert_eq!(reports().len(), 1);

    // Input after a keepalive goes at once; more input waits a keepalive.
    opened.view.input();
    poll_until("a report", async || reports().len() == 2).await;
    opened.view.input();
    opened.view.input();
    poll_until("a report", async || reports().len() == 3).await;
    let reports = reports();
    assert!(reports[2] - reports[1] >= REPORT_EVERY / 2, "{reports:?}");

    // No input, no report.
    tokio::time::sleep(REPORT_EVERY * 2).await;
    assert_eq!(opened.screen(|s| s.reports.len()), 3);
}

/// The home hears of the person's take of control at once, and of a take
/// again with each report of their input while in control, so at most once
/// a keepalive. It hears of their give back at once, and nothing while they
/// only watch.
#[tokio::test]
async fn tells_the_home_of_control_with_the_reports() {
    let opened = Opened::new().await;
    opened.open().await;
    let reports = || opened.screen(|s| s.reports.len());
    let controls = || opened.controls();

    opened.view.input();
    poll_until("a report", async || reports() == 1).await;
    assert!(controls().is_empty());

    opened.view.set_control(true);
    opened.view.set_control(true);
    poll_until("a take", async || controls() == [true]).await;
    for _ in 0..3 {
        opened.view.input();
    }
    poll_until("a take again", async || controls() == [true, true]).await;
    tokio::time::sleep(REPORT_EVERY * 2).await;
    assert_eq!((reports(), controls()), (2, vec![true, true]));

    opened.view.set_control(false);
    poll_until("a give back", async || controls() == [true, true, false]).await;
    opened.view.input();
    poll_until("a report", async || reports() == 3).await;
    tokio::time::sleep(REPORT_EVERY).await;
    assert_eq!(controls(), [true, true, false]);
}

/// A view in control that the person closes, or lets go of, gives control
/// back. A view that locks can't tell the home, whose session ends with
/// the unlock, which ends the take there.
#[tokio::test]
async fn a_view_gives_control_back_as_it_ends() {
    for close in [true, false] {
        let opened = Opened::new().await;
        opened.open().await;
        opened.view.set_control(true);
        poll_until("a take", async || opened.controls() == [true]).await;
        let Opened { view, received, .. } = opened;
        match close {
            true => view.close(),
            false => drop(view),
        }
        let given = async || controls(&received) == [true, false];
        poll_until("a give back", given).await;
    }

    let opened = Opened::new().await;
    opened.open().await;
    opened.view.set_control(true);
    poll_until("a take", async || opened.controls() == [true]).await;
    opened.client.dispatch(Intent::Lock);
    opened.closed(DesktopClosed::Failed).await;
    let session_ended = async || {
        let servers = opened.platform.servers();
        servers.relays.iter().all(|(_, socket)| socket.is_closed())
    };
    poll_until("the session ended", session_ended).await;
}

/// A hidden view holds what arrives, and hands it on in order once shown.
#[tokio::test]
async fn a_hidden_view_holds_the_stream() {
    let opened = Opened::new().await;
    opened.open().await;
    opened.view.set_hidden(true);
    opened.screen(|screen| {
        let stream = screen.streams[0].as_mut().unwrap();
        stream.send(b"one ");
        stream.send(b"two");
    });
    let next = tokio::time::timeout(REPORT_EVERY, opened.view.next());
    assert!(next.await.is_err(), "Nothing shows while hidden");

    opened.view.set_hidden(false);
    let mut data = Vec::new();
    while data != b"one two" {
        match opened.next().await {
            DesktopViewEvent::Data { data: more } => data.extend(more),
            event => panic!("{event:?}"),
        }
    }
}

/// A view ends with the unlock it opened under, though its screen sends
/// back to back: once the account locks, signs out, or lets the lease go to
/// another client, the next event says closed, and the view lets the stream
/// go both ways, its keys with it.
#[tokio::test]
async fn a_busy_view_ends_with_the_unlock() {
    type End = fn(&Opened);
    type Ended = fn(&Watch) -> bool;
    let ends: [(&str, End, Ended); 3] = [
        (
            "locked",
            |o| o.client.dispatch(Intent::Lock),
            |w| matches!(w.session, Some(SessionView::Locked { .. })),
        ),
        (
            "signed out",
            |o| o.client.dispatch(Intent::SignOut),
            |w| matches!(w.session, Some(SessionView::SignedOut { .. })),
        ),
        (
            // Another client of the device asks for the lease.
            "open elsewhere",
            |o| o.platform.ask_for_lease(),
            |w| matches!(w.session, Some(SessionView::OpenElsewhere { .. })),
        ),
    ];
    for (name, end, ended) in ends {
        let opened = Opened::new().await;
        opened.open().await;
        let mut watch = Watch::new(&opened.client);
        let sent = Arc::new(AtomicUsize::new(0));
        let busy = opened.keep_sending(sent.clone());
        let flowing = async || sent.load(Ordering::SeqCst) > 100;
        poll_until("frames back to back", flowing).await;

        end(&opened);
        watch.until(name, ended).await;
        let closed = DesktopViewEvent::Closed {
            cause: DesktopClosed::Failed,
            why: ErrorView::locked().message,
        };
        assert_eq!(opened.next().await, closed, "{name}");
        let let_go = async || opened.screen(|s| s.ended == [0]);
        poll_until("the stream let go", let_go).await;
        tokio::time::timeout(WAIT, busy).await.unwrap().unwrap();
    }
}

/// A view closes, saying why, as the person closes it, letting its stream
/// go; as the desktop sleeps; as the account locks; and at once for a home
/// that isn't a cloud home, or isn't known.
#[tokio::test]
async fn a_view_closes_for_each_cause() {
    let opened = Opened::new().await;
    opened.open().await;
    opened.view.close();
    assert_eq!(opened.closed(DesktopClosed::Person).await, "Closed.");
    let ended = async || opened.screen(|s| s.ended == [0]);
    poll_until("the stream let go", ended).await;

    let opened = Opened::new().await;
    opened.open().await;
    opened.platform.servers().asleep = true;
    opened.screen(|s| s.streams[0] = None);
    let why = opened.closed(DesktopClosed::Slept).await;
    assert_eq!(why, "The desktop went to sleep.");

    let opened = Opened::new().await;
    opened.open().await;
    opened.client.dispatch(Intent::Lock);
    let why = opened.closed(DesktopClosed::Failed).await;
    assert_eq!(why, ErrorView::locked().message);

    let (client, platform, mut watch) = signed_up().await;
    let writer = Writer::of(&client);
    let laptop = machine_home(&platform, &writer, "Laptop", false);
    watch.until("the laptop", shows(laptop)).await;
    let view = client.desktop_view(&laptop.to_string());
    let event = DesktopViewEvent::Closed {
        cause: DesktopClosed::NotCloud,
        why: "Only a cloud home has a desktop.".to_owned(),
    };
    assert_eq!(view.next().await, event);

    let unknown = HomeId::from_rng(&mut SysRng::new());
    let view = client.desktop_view(&unknown.to_string());
    let event = DesktopViewEvent::Closed {
        cause: DesktopClosed::Failed,
        why: "No such home".to_owned(),
    };
    assert_eq!(view.next().await, event);
}

/// The changes of control of the desktop that `received` holds: each one's
/// `take`.
fn controls(received: &Mutex<Vec<ToHome>>) -> Vec<bool> {
    let received = received.lock().unwrap();
    let controls = received.iter().filter_map(|message| match message {
        ToHome::DesktopControl { take } => Some(*take),
        _ => None,
    });
    controls.collect()
}
