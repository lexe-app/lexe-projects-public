//! The relay's home end: the clients that reach this home through the
//! backend, all on one WebSocket. Each client's agent session runs on a
//! task of its own, with a queue of its own from the hub.
//!
//! What sessions hold is bounded: at most [`MAX_SESSIONS`] at once, of
//! which at most [`MAX_UNAUTHENTICATED`] haven't yet passed their `Auth`,
//! which each must within [`AUTH_DEADLINE`]. An `Open` past a cap is closed
//! at once.

use std::{
    collections::BTreeMap,
    future,
    panic::AssertUnwindSafe,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures_util::{FutureExt, SinkExt, StreamExt};
use lexe_bot_core::{
    api::{RelayEvent, RelayMessage},
    session::{
        Abilities, HomeEvent, HomeSession, HomeSessionConfig, IncognitoEvent,
        MAX_MESSAGE_LEN, PIECE_LEN, ToClient, ToHome,
    },
};
use lexe_crypto::rng::SysRng;
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinSet,
};
use tokio_tungstenite::tungstenite::Message;

use crate::{
    backend::{BackendError, Backoff, Pings, Unreachable},
    connectors::Showing,
    home::Home,
    hub::{ClientId, Hub, Outbound},
    private_session::PrivateSession,
    time,
};

/// How often the relay is pinged. A socket that sends nothing for two
/// pings in a row, as [`Pings`] counts, is dropped for a new one. In tests,
/// long enough that a busy machine's pauses don't pass for silence.
const PING_INTERVAL: Duration = if cfg!(test) {
    Duration::from_millis(500)
} else {
    Duration::from_secs(30)
};

/// How many sessions a home holds at once.
const MAX_SESSIONS: usize = 64;
/// How many of them may not yet have passed their `Auth`.
const MAX_UNAUTHENTICATED: usize = 16;
/// How long a session has for its handshake and its `Auth`. In tests, long
/// enough for a busy machine to open more sessions than the cap before the
/// first one's deadline passes.
pub(crate) const AUTH_DEADLINE: Duration = if cfg!(test) {
    Duration::from_secs(5)
} else {
    Duration::from_secs(10)
};
/// Before Auth, 16 sessions may each queue 16 frames. After Auth, all
/// 64 sessions may each queue one full message of 65 frames. Each queued
/// frame holds at most 65,535 bytes of sealed data.
const AUTH_QUEUE: usize = 16;
const SESSION_QUEUE: usize = MAX_MESSAGE_LEN.div_ceil(PIECE_LEN);

/// Holds the relay's home end for as long as the home runs, reconnecting
/// as needed. A new connection drops every session of the old.
pub async fn run(home: Arc<Home>) {
    let mut backoff = Backoff::new();
    let mut unreachable = Unreachable::new("the relay", &home.backend);
    while !home.stopping() {
        match serve(&home, &mut unreachable).await {
            Ok(()) => tracing::info!("The relay closed"),
            Err(error) => unreachable.failed(&error),
        }
        tokio::select! {
            () = backoff.wait() => (),
            () = home.stopped() => return,
        }
    }
}

/// Serves one connection of the relay, until it closes.
async fn serve(
    home: &Arc<Home>,
    unreachable: &mut Unreachable,
) -> Result<(), BackendError> {
    /// How many messages the sessions may queue for the socket.
    const SOCKET_QUEUE: usize = 64;
    let (mut socket_tx, mut socket_rx) =
        home.backend.relay(home.id()).await?.split();
    tracing::info!("Relay connected");
    unreachable.reached();
    let (out_tx, mut out_rx) = mpsc::channel(SOCKET_QUEUE);
    // Each session's queue of the client's messages.
    let mut sessions = BTreeMap::<u32, Ingress>::new();
    let unauthenticated = Arc::new(AtomicUsize::new(0));
    let mut tasks = JoinSet::new();
    let mut pings = Pings::every(PING_INTERVAL);
    loop {
        tokio::select! {
            message = socket_rx.next() => {
                let message = match message {
                    Some(message) => message?,
                    None => return Ok(()),
                };
                pings.heard();
                let data = match message {
                    Message::Binary(data) => data,
                    Message::Close(frame) =>
                        return home.backend.closed(frame.as_ref()),
                    _ => continue,
                };
                let RelayMessage { conn, event } =
                    match RelayMessage::decode(&data) {
                        Ok(message) => message,
                        Err(error) => {
                            tracing::warn!("{error}");
                            continue;
                        }
                    };
                match event {
                    RelayEvent::Open => {
                        let full = sessions.len() >= MAX_SESSIONS
                            || unauthenticated.load(Ordering::SeqCst)
                                >= MAX_UNAUTHENTICATED;
                        if full {
                            let event = RelayEvent::Close;
                            let data = RelayMessage { conn, event }.encode();
                            socket_tx.send(Message::Binary(data.into())).await?;
                            continue;
                        }
                        let (ingress, rx, closed) = Ingress::new();
                        let pending = Pending::new(&unauthenticated);
                        let session = Session::new(
                            home.clone(), conn, &out_tx, pending,
                            ingress.authenticated.clone(),
                        );
                        sessions.insert(conn, ingress);
                        tasks.spawn(session.run(rx, closed));
                    }
                    // A client that floods its session is hung up on.
                    RelayEvent::Data(data) => {
                        let flooded = sessions
                            .get(&conn)
                            .is_some_and(|ingress| !ingress.push(data));
                        if flooded {
                            sessions.remove(&conn);
                        }
                    }
                    RelayEvent::Close => {
                        sessions.remove(&conn);
                    }
                }
            }
            Some(message) = out_rx.recv() => {
                if message.event == RelayEvent::Close {
                    sessions.remove(&message.conn);
                } else if home.incognito.is_some() && !sessions.contains_key(&message.conn) {
                    continue;
                }
                let data = message.encode();
                socket_tx.send(Message::Binary(data.into())).await?;
            }
            due = pings.due() => {
                due?;
                socket_tx.send(Message::Ping(Default::default())).await?;
            }
            Some(_) = tasks.join_next() => (),
            () = home.stopped() => return Ok(()),
        }
    }
}

struct Ingress {
    queue: mpsc::Sender<Vec<u8>>,
    _closed: oneshot::Sender<()>,
    authenticated: Arc<AtomicBool>,
}

impl Ingress {
    fn new() -> (Self, mpsc::Receiver<Vec<u8>>, oneshot::Receiver<()>) {
        let (queue, rx) = mpsc::channel(SESSION_QUEUE);
        let authenticated = Arc::default();
        let (_closed, closed) = oneshot::channel();
        (
            Self {
                queue,
                authenticated,
                _closed,
            },
            rx,
            closed,
        )
    }

    fn push(&self, piece: Vec<u8>) -> bool {
        if !self.authenticated.load(Ordering::Acquire)
            && self.queue.capacity() <= SESSION_QUEUE - AUTH_QUEUE
        {
            return false;
        }
        self.queue.try_send(piece).is_ok()
    }
}

/// A client's session through the relay.
struct Session {
    home: Arc<Home>,
    conn: u32,
    session: HomeSession,
    /// To the relay's socket.
    out: mpsc::Sender<RelayMessage>,
    /// Once admitted: the client, and the hub's queue of its messages.
    client: Option<(ClientId, mpsc::Receiver<(ClientId, Outbound)>)>,
    /// Until the client passes its `Auth`.
    pending: Option<Pending>,
    authenticated: Arc<AtomicBool>,
    /// What the admitted client can show, as it said in `Auth`.
    abilities: Abilities,
    private: Option<PrivateSession>,
    /// Once admitted, if it shows connectors: counts it as one that shows
    /// an offer's card, while it lasts.
    showing: Option<Showing>,
    rng: SysRng,
}

/// A session that hasn't passed its `Auth`, counted while it hasn't.
struct Pending(Arc<AtomicUsize>);

impl Pending {
    fn new(count: &Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count.clone())
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// What a session takes next.
#[allow(clippy::large_enum_variant)] // Few, and short-lived
enum Input {
    /// A message from the client.
    Client(Vec<u8>),
    /// A message for the client.
    Hub(Outbound),
    Incognito(IncognitoEvent),
}

impl Session {
    fn new(
        home: Arc<Home>,
        conn: u32,
        out: &mpsc::Sender<RelayMessage>,
        pending: Pending,
        authenticated: Arc<AtomicBool>,
    ) -> Self {
        let paired = home
            .pairing
            .as_ref()
            .map(|pairing| pairing.lock().unwrap().keys().to_vec());
        let config = HomeSessionConfig {
            home: home.id(),
            account_pk: home.config.account_pk,
            paired,
        };
        let mut rng = SysRng::new();
        let session = HomeSession::new(&mut rng, &home.psk, config);
        Self {
            home,
            conn,
            session,
            out: out.clone(),
            client: None,
            pending: Some(pending),
            authenticated,
            abilities: Abilities::default(),
            private: None,
            showing: None,
            rng,
        }
    }

    /// Runs the session on the client's messages, `inbound`, then closes
    /// the client's end however the session ended, even by a panic, which
    /// the panic hook logs.
    async fn run(
        mut self,
        inbound: mpsc::Receiver<Vec<u8>>,
        closed: oneshot::Receiver<()>,
    ) {
        let private_enabled = self.home.incognito.is_some();
        let served = AssertUnwindSafe(self.serve(inbound)).catch_unwind();
        let panicked = tokio::select! {
            biased;
            _ = closed, if private_enabled => false,
            result = served => result.is_err(),
        };
        if panicked {
            self.home.end_if_poisoned();
        }
        let (conn, out) = (self.conn, self.out.clone());
        // The hub forgets the client before its end closes.
        drop(self);
        let close = RelayMessage {
            conn,
            event: RelayEvent::Close,
        };
        let _ = out.send(close).await;
    }

    /// Serves the client until either end hangs up or the hub closes the
    /// client.
    async fn serve(&mut self, mut inbound: mpsc::Receiver<Vec<u8>>) {
        let deadline = tokio::time::Instant::now() + AUTH_DEADLINE;
        loop {
            let input = tokio::select! {
                () = tokio::time::sleep_until(deadline),
                    if self.pending.is_some() =>
                {
                    tracing::info!("Session {} didn't authenticate", self.conn);
                    break;
                }
                data = inbound.recv() => match data {
                    Some(data) => Input::Client(data),
                    None => break,
                },
                event = async {
                    match self.private.as_mut() {
                        Some(private) => private.next().await,
                        None => future::pending().await,
                    }
                } => Input::Incognito(event),
                outbound = Self::next_outbound(&mut self.client) =>
                    match outbound {
                        Some(outbound) => Input::Hub(outbound),
                        // The hub closed the client, which fell behind.
                        None => break,
                    },
            };
            let fine = match input {
                Input::Client(data) => self.take(&data),
                Input::Hub(Outbound::Session(mut message)) => {
                    if let ToClient::Status { incognito, .. } = &mut message {
                        *incognito = self.private.is_some()
                            && self.home.incognito.is_some();
                    }
                    self.session.send(&message).is_ok()
                }
                Input::Incognito(event) =>
                    self.session.send(&ToClient::Incognito { event }).is_ok(),
                Input::Hub(Outbound::Answered { .. }) => true,
            };
            if !fine || !self.flush().await {
                break;
            }
        }
    }

    /// The hub's next message for the client, once admitted.
    async fn next_outbound(
        client: &mut Option<(ClientId, mpsc::Receiver<(ClientId, Outbound)>)>,
    ) -> Option<Outbound> {
        match client {
            Some((_, rx)) => rx.recv().await.map(|(_, outbound)| outbound),
            None => future::pending().await,
        }
    }

    /// Takes a message from the client, returning whether the session goes
    /// on.
    fn take(&mut self, data: &[u8]) -> bool {
        let event = match self.session.recv(data) {
            Ok(event) => event,
            Err(error) => {
                tracing::info!("Session {} ended: {error}", self.conn);
                return false;
            }
        };
        let Some(event) = event else { return true };
        if let HomeEvent::Authenticated {
            client, abilities, ..
        } = &event
        {
            self.authenticated.store(true, Ordering::Release);
            self.pending = None;
            self.abilities = *abilities;
            let conn = self.conn;
            match client {
                Some(client) => tracing::debug!("Session {conn} is {client}"),
                None =>
                    tracing::debug!("Session {conn} doesn't say its client"),
            }
        }
        match event {
            HomeEvent::Authenticated { admitted: true, .. } => self.admit(),
            HomeEvent::Authenticated {
                admitted: false, ..
            } => tracing::info!("An unpaired device connected"),
            HomeEvent::Message(ToHome::ShareReceiver) => {
                if let Some((client, _)) = &self.client {
                    self.home.hub.share_receiver(*client);
                }
            }
            HomeEvent::Message(message) =>
                if let Some((client, _)) = &self.client {
                    self.home.take(*client, message);
                },
            HomeEvent::Incognito {
                request,
                encoded_len,
            } => {
                if let Some(event) = self.private.as_mut().and_then(|private| {
                    private.take(&self.home, request, encoded_len)
                }) {
                    return self
                        .session
                        .send(&ToClient::Incognito { event })
                        .is_ok();
                }
            }
            HomeEvent::PairRequested => {
                let home = &self.home;
                let mut pairing =
                    home.pairing.as_ref().map(|p| p.lock().unwrap());
                let code = pairing.as_mut().and_then(|pairing| pairing.code());
                let now = time::now_secs();
                if let Err(error) = self.session.pair(&mut self.rng, code, now)
                {
                    tracing::info!("A device didn't pair: {error}");
                }
            }
            HomeEvent::Paired { device_pk } => {
                tracing::info!("Paired device {device_pk}");
                self.home.secrets.add(&device_pk.to_string());
                if let Some(pairing) = &self.home.pairing
                    && let Err(error) =
                        pairing.lock().unwrap().paired(device_pk)
                {
                    tracing::warn!("Failed to keep the paired key: {error}");
                }
                self.admit();
            }
            HomeEvent::PairFailed =>
                tracing::info!("A device's pairing failed"),
        }
        true
    }

    /// Admits the client, which gets the status first, and counts it while
    /// it lasts if it shows connectors.
    fn admit(&mut self) {
        self.showing = self.home.connectors.hello(self.abilities);
        let (tx, rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let client = self.home.hub.connect(tx);
        let incognito = self.abilities.reads_incognito;
        self.private = incognito.then(|| PrivateSession::new(client));
        self.client = Some((client, rx));
    }

    /// Sends what the session has for the client, returning whether the
    /// relay's socket still takes it.
    async fn flush(&mut self) -> bool {
        for data in self.session.outgoing() {
            let message = RelayMessage {
                conn: self.conn,
                event: RelayEvent::Data(data),
            };
            if self.out.send(message).await.is_err() {
                return false;
            }
        }
        true
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some((client, _)) = &self.client {
            self.home.disconnect(*client);
        }
    }
}

#[cfg(test)]
mod tests {
    use lexe_bot_core::{
        ids::{HomeId, UploadId},
        keys::AgentSecret,
        session::{ClientSession, MAX_FILE_CHUNK_LEN},
        version::Software,
    };
    use lexe_byte_array::ByteArray;
    use lexe_crypto::ed25519;
    use secrecy::Secret;

    use super::*;

    #[test]
    fn auth_does_not_get_a_larger_queue() {
        let (ingress, _rx, _closed) = Ingress::new();
        for _ in 0..AUTH_QUEUE {
            assert!(ingress.push(vec![0]));
        }
        assert!(!ingress.push(vec![0]));
    }

    #[test]
    fn one_upload_fits_in_a_session_queue() {
        let home = HomeId::from_array([1; 16]);
        let psk =
            AgentSecret::new(Secret::new([2; 32])).derive_session_psk(&home);
        let account_key = ed25519::KeyPair::from_seed(&[3; 32]);
        let config = HomeSessionConfig {
            home,
            account_pk: *account_key.public_key(),
            paired: None,
        };
        let mut rng = SysRng::new();
        let mut server = HomeSession::new(&mut rng, &psk, config);
        let mut client = ClientSession::new(
            &mut rng,
            &psk,
            &home,
            account_key,
            ed25519::KeyPair::from_seed(&[4; 32]),
            Software::this_build(Software::WEB, "web"),
            Abilities::default(),
        );
        assert_eq!(server.recv(&client.outgoing()[0]), Ok(None));
        client.recv(&server.outgoing()[0]).unwrap();
        assert!(matches!(
            server.recv(&client.outgoing()[0]),
            Ok(Some(HomeEvent::Authenticated { admitted: true, .. }))
        ));

        let message = ToHome::WriteFile {
            request: 1,
            path: "one-chunk".to_owned(),
            upload: UploadId::from_array([5; 16]),
            offset: 0,
            data: vec![b'x'; MAX_FILE_CHUNK_LEN as usize],
            last: true,
            replace: false,
            base: None,
        };
        client.send(&message).unwrap();
        let burst = client.outgoing();
        let (ingress, mut rx, _closed) = Ingress::new();
        ingress.authenticated.store(true, Ordering::Release);

        // The socket task can read the entire burst before the session runs.
        for (index, frame) in burst.into_iter().enumerate() {
            assert!(ingress.push(frame), "Frame {index} was dropped");
        }
        let mut event = None;
        while let Ok(frame) = rx.try_recv() {
            if let Some(message) = server.recv(&frame).unwrap() {
                assert!(event.replace(message).is_none());
            }
        }
        assert_eq!(event, Some(HomeEvent::Message(message)));
    }
}
