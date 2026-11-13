//! The relay's home end: the clients that reach this home through the
//! backend, each in an agent session of its own, all on one WebSocket.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use futures_util::{SinkExt, StreamExt};
use lexe_bot_core::{
    api::{RelayEvent, RelayMessage},
    session::{HomeEvent, HomeSession, HomeSessionConfig},
};
use lexe_crypto::rng::SysRng;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use crate::{
    backend::{BackendError, Backoff},
    home::Home,
    hub::{ClientId, Hub, Outbound},
    time,
};

/// Holds the relay's home end for as long as the home runs, reconnecting
/// as needed. A new connection drops every session of the old.
pub async fn run(home: Arc<Home>) {
    let mut backoff = Backoff::new();
    while !home.stopping() {
        match serve(&home).await {
            Ok(()) => tracing::info!("The relay closed"),
            Err(error) => tracing::warn!("The relay failed: {error}"),
        }
        tokio::select! {
            () = backoff.wait() => (),
            () = home.stopped() => return,
        }
    }
}

/// A client's connection through the relay.
struct Conn {
    session: HomeSession,
    /// Once admitted.
    client: Option<ClientId>,
}

async fn serve(home: &Arc<Home>) -> Result<(), BackendError> {
    const PING_INTERVAL: Duration = Duration::from_secs(30);
    let (mut socket_tx, mut socket_rx) =
        home.backend.relay(home.id()).await?.split();
    tracing::info!("Relay connected");
    let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
    let mut relay = Relay {
        home,
        tx,
        conns: BTreeMap::new(),
        clients: BTreeMap::new(),
        rng: SysRng::new(),
    };
    let mut ping = tokio::time::interval(PING_INTERVAL);
    let result = loop {
        let out = tokio::select! {
            message = socket_rx.next() => match message {
                Some(Ok(Message::Binary(data))) =>
                    match RelayMessage::decode(&data) {
                        Ok(message) => relay.take(message),
                        Err(error) => {
                            tracing::warn!("{error}");
                            continue;
                        }
                    },
                Some(Ok(Message::Close(_))) | None => break Ok(()),
                Some(Ok(_)) => continue,
                Some(Err(error)) => break Err(error.into()),
            },
            Some((client, outbound)) = rx.recv() =>
                relay.send(client, outbound),
            _ = ping.tick() => {
                let message = Message::Ping(Default::default());
                if let Err(error) = socket_tx.send(message).await {
                    break Err(error.into());
                }
                continue;
            }
            () = home.stopped() => break Ok(()),
        };
        let mut sent = Ok(());
        for message in out {
            let data = message.encode();
            sent = socket_tx.send(Message::Binary(data.into())).await;
            if sent.is_err() {
                break;
            }
        }
        if let Err(error) = sent {
            break Err(error.into());
        }
    };
    for client in relay.clients.keys() {
        home.hub.disconnect(*client);
    }
    result
}

/// The sessions on one relay connection.
struct Relay<'a> {
    home: &'a Arc<Home>,
    /// Where the hub sends the admitted clients' messages.
    tx: mpsc::Sender<(ClientId, Outbound)>,
    conns: BTreeMap<u32, Conn>,
    /// Each admitted client's connection.
    clients: BTreeMap<ClientId, u32>,
    rng: SysRng,
}

impl Relay<'_> {
    /// Takes a message from the relay, returning what to send back.
    fn take(&mut self, message: RelayMessage) -> Vec<RelayMessage> {
        let conn = message.conn;
        match message.event {
            RelayEvent::Open => {
                let config = self.session_config();
                let session =
                    HomeSession::new(&mut self.rng, &self.home.psk, config);
                let fresh = Conn {
                    session,
                    client: None,
                };
                if let Some(old) = self.conns.insert(conn, fresh) {
                    self.drop_client(old.client);
                }
                Vec::new()
            }
            RelayEvent::Data(data) => self.recv(conn, &data),
            RelayEvent::Close => {
                if let Some(old) = self.conns.remove(&conn) {
                    self.drop_client(old.client);
                }
                Vec::new()
            }
        }
    }

    /// Takes a session message on `conn`.
    fn recv(&mut self, conn: u32, data: &[u8]) -> Vec<RelayMessage> {
        let Some(session) = self.conns.get_mut(&conn) else {
            return Vec::new();
        };
        let event = match session.session.recv(data) {
            Ok(event) => event,
            Err(error) => {
                tracing::info!("Session {conn} ended: {error}");
                let old = self.conns.remove(&conn);
                self.drop_client(old.and_then(|old| old.client));
                let event = RelayEvent::Close;
                return vec![RelayMessage { conn, event }];
            }
        };
        if let Some(event) = event {
            self.take_event(conn, event);
        }
        self.outgoing(conn)
    }

    fn take_event(&mut self, conn: u32, event: HomeEvent) {
        let home = self.home;
        let Some(session) = self.conns.get_mut(&conn) else {
            return;
        };
        match event {
            HomeEvent::Authenticated { admitted: true, .. } => self.admit(conn),
            HomeEvent::Authenticated {
                admitted: false, ..
            } => tracing::info!("An unpaired device connected"),
            HomeEvent::Message(message) =>
                if let Some(client) = session.client {
                    home.take(client, message);
                },
            HomeEvent::PairRequested => {
                let mut pairing =
                    home.pairing.as_ref().map(|p| p.lock().unwrap());
                let code = pairing.as_mut().and_then(|pairing| pairing.code());
                let now = time::now_secs();
                if let Err(error) =
                    session.session.pair(&mut self.rng, code, now)
                {
                    tracing::info!("A device didn't pair: {error}");
                }
            }
            HomeEvent::Paired { device_pk } => {
                tracing::info!("Paired device {device_pk}");
                if let Some(pairing) = &home.pairing
                    && let Err(error) =
                        pairing.lock().unwrap().paired(device_pk)
                {
                    tracing::warn!("Failed to keep the paired key: {error}");
                }
                self.admit(conn);
            }
            HomeEvent::PairFailed =>
                tracing::info!("A device's pairing failed"),
        }
    }

    /// Admits `conn`'s client, which gets the status first.
    fn admit(&mut self, conn: u32) {
        let Some(session) = self.conns.get_mut(&conn) else {
            return;
        };
        let client = self.home.hub.connect(self.tx.clone());
        session.client = Some(client);
        self.clients.insert(client, conn);
    }

    /// Sends the hub's message to `client`.
    fn send(
        &mut self,
        client: ClientId,
        outbound: Outbound,
    ) -> Vec<RelayMessage> {
        let Outbound::Session(message) = outbound else {
            return Vec::new();
        };
        let Some(conn) = self.clients.get(&client).copied() else {
            return Vec::new();
        };
        let Some(session) = self.conns.get_mut(&conn) else {
            return Vec::new();
        };
        if let Err(error) = session.session.send(&message) {
            tracing::debug!("Failed to send to {conn}: {error}");
        }
        self.outgoing(conn)
    }

    /// What `conn`'s session has to send.
    fn outgoing(&mut self, conn: u32) -> Vec<RelayMessage> {
        let Some(session) = self.conns.get_mut(&conn) else {
            return Vec::new();
        };
        session
            .session
            .outgoing()
            .into_iter()
            .map(|data| RelayMessage {
                conn,
                event: RelayEvent::Data(data),
            })
            .collect()
    }

    fn drop_client(&mut self, client: Option<ClientId>) {
        if let Some(client) = client {
            self.clients.remove(&client);
            self.home.hub.disconnect(client);
        }
    }

    fn session_config(&self) -> HomeSessionConfig {
        let paired = self
            .home
            .pairing
            .as_ref()
            .map(|pairing| pairing.lock().unwrap().keys().to_vec());
        HomeSessionConfig {
            home: self.home.id(),
            account_pk: self.home.config.account_pk,
            paired,
        }
    }
}
