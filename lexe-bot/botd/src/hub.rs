//! What the home tells its clients, through every session: the computer and
//! each chat's run, and the items still being made, which a client that
//! starts watching mid-run gets in full so far. None of it lasts; the log
//! has everything that must.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use lexe_bot_core::{
    ids::{ChatId, NodeId},
    log::{Outcome, RecordRef},
    session::{ComputerState, DeltaField, Run, RunState, ToClient},
};
use tokio::sync::mpsc;

/// A connected client, on the relay or the local socket.
pub type ClientId = u64;

/// What the hub sends a client.
#[derive(Clone, Debug, PartialEq)]
pub enum Outbound {
    Session(ToClient),
    /// A request the client submitted was answered. Only the local socket
    /// submits.
    Answered {
        re: RecordRef,
        outcome: Outcome,
    },
}

/// The clients and what they are told.
pub struct Hub {
    state: Mutex<HubState>,
    next_id: AtomicU64,
}

struct HubState {
    clients: BTreeMap<ClientId, Client>,
    /// Each running chat's run.
    runs: BTreeMap<ChatId, Run>,
    /// Each chat's items still being made, in the order they began.
    items: BTreeMap<ChatId, Vec<OpenItem>>,
    computer: ComputerState,
    /// The latest answers. A client learns its request's name only once
    /// the request is in the log, by when it may be answered, so it may ask
    /// after an answer already sent.
    answered: VecDeque<(RecordRef, Outcome)>,
}

struct Client {
    id: ClientId,
    tx: mpsc::Sender<(ClientId, Outbound)>,
    watching: Option<ChatId>,
    submitted: BTreeSet<RecordRef>,
}

/// An item still being made: each field's text so far.
struct OpenItem {
    id: NodeId,
    fields: Vec<(DeltaField, String)>,
}

impl Hub {
    /// How many messages a client may fall behind before it misses some.
    pub const CLIENT_QUEUE: usize = 1024;
    /// How many answers it remembers.
    const RECENT_ANSWERS: usize = 256;

    pub fn new(computer: ComputerState) -> Self {
        let state = HubState {
            clients: BTreeMap::new(),
            runs: BTreeMap::new(),
            items: BTreeMap::new(),
            computer,
            answered: VecDeque::new(),
        };
        Self {
            state: Mutex::new(state),
            next_id: AtomicU64::new(0),
        }
    }

    /// Adds a client whose messages go to `tx`, with its id, and tells it
    /// the status.
    pub fn connect(&self, tx: mpsc::Sender<(ClientId, Outbound)>) -> ClientId {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut state = self.state.lock().unwrap();
        let status = state.status();
        let client = Client {
            id,
            tx,
            watching: None,
            submitted: BTreeSet::new(),
        };
        client.send(status);
        state.clients.insert(id, client);
        id
    }

    pub fn disconnect(&self, client: ClientId) {
        self.state.lock().unwrap().clients.remove(&client);
    }

    /// Streams `chat`'s run to `client`, starting with its state and each
    /// open item so far.
    pub fn watch(&self, client: ClientId, chat: Option<ChatId>) {
        let mut state = self.state.lock().unwrap();
        let state = &mut *state;
        let Some(watcher) = state.clients.get_mut(&client) else {
            return;
        };
        watcher.watching = chat;
        let Some(chat) = chat else { return };
        if let Some(run) = state.runs.get(&chat) {
            watcher.send(ToClient::Run(run.clone()));
        }
        for item in state.items.get(&chat).into_iter().flatten() {
            for (field, text) in &item.fields {
                watcher.send(ToClient::Delta {
                    chat,
                    item: item.id,
                    field: *field,
                    text: text.clone(),
                });
            }
        }
    }

    /// Tells `client` when request `re`, which it submitted, is answered,
    /// or at once if it was.
    pub fn submitted(&self, client: ClientId, re: RecordRef) {
        let mut state = self.state.lock().unwrap();
        let answered = state
            .answered
            .iter()
            .find(|(answered, _)| *answered == re)
            .map(|(_, outcome)| outcome.clone());
        let Some(client) = state.clients.get_mut(&client) else {
            return;
        };
        match answered {
            Some(outcome) => client.answered(re, outcome),
            None => {
                client.submitted.insert(re);
            }
        }
    }

    pub fn begin(&self, chat: ChatId, item: NodeId) {
        let mut state = self.state.lock().unwrap();
        let fields = Vec::new();
        state
            .items
            .entry(chat)
            .or_default()
            .push(OpenItem { id: item, fields });
    }

    /// More of open item `item`, for `chat`'s watchers.
    pub fn delta(
        &self,
        chat: ChatId,
        item: NodeId,
        field: DeltaField,
        text: &str,
    ) {
        let mut state = self.state.lock().unwrap();
        let open = state
            .items
            .get_mut(&chat)
            .and_then(|items| items.iter_mut().find(|open| open.id == item));
        if let Some(open) = open {
            match open.fields.iter_mut().find(|(f, _)| *f == field) {
                Some((_, so_far)) => so_far.push_str(text),
                None => open.fields.push((field, text.to_owned())),
            }
        }
        let message = ToClient::Delta {
            chat,
            item,
            field,
            text: text.to_owned(),
        };
        state.send_watchers(chat, message);
    }

    /// Item `node` is finished and in the log.
    pub fn finish(&self, chat: ChatId, node: NodeId) {
        let mut state = self.state.lock().unwrap();
        if let Some(items) = state.items.get_mut(&chat) {
            items.retain(|open| open.id != node);
        }
        state.send_watchers(chat, ToClient::Item { chat, node });
    }

    /// `chat`'s run is now in state `run`. [`RunState::Idle`] ends it,
    /// dropping what it left open.
    pub fn set_run(&self, chat: ChatId, run: RunState, error: Option<String>) {
        let mut state = self.state.lock().unwrap();
        let run = Run {
            chat,
            state: run,
            error,
        };
        if state.runs.get(&chat) == Some(&run) {
            return;
        }
        match run.state {
            RunState::Idle => {
                state.runs.remove(&chat);
                state.items.remove(&chat);
            }
            _ => {
                state.runs.insert(chat, run.clone());
            }
        }
        state.send_watchers(chat, ToClient::Run(run));
        state.send_status();
    }

    pub fn set_computer(&self, computer: ComputerState) {
        let mut state = self.state.lock().unwrap();
        if state.computer != computer {
            state.computer = computer;
            state.send_status();
        }
    }

    /// Request `re` was answered with `outcome`.
    pub fn answered(&self, re: RecordRef, outcome: &Outcome) {
        let mut state = self.state.lock().unwrap();
        for client in state.clients.values_mut() {
            if client.submitted.remove(&re) {
                client.answered(re, outcome.clone());
            }
        }
        if state.answered.len() == Self::RECENT_ANSWERS {
            state.answered.pop_front();
        }
        state.answered.push_back((re, outcome.clone()));
    }
}

impl HubState {
    fn status(&self) -> ToClient {
        ToClient::Status {
            computer: self.computer,
            runs: self.runs.values().cloned().collect(),
        }
    }

    fn send_status(&self) {
        let status = self.status();
        for client in self.clients.values() {
            client.send(status.clone());
        }
    }

    fn send_watchers(&self, chat: ChatId, message: ToClient) {
        let watchers = self
            .clients
            .values()
            .filter(|client| client.watching == Some(chat));
        for client in watchers {
            client.send(message.clone());
        }
    }
}

impl Client {
    /// Sends `message`, or drops it if the client has fallen too far
    /// behind, as the client catches up from the log.
    fn send(&self, message: ToClient) {
        self.send_outbound(Outbound::Session(message));
    }

    fn answered(&self, re: RecordRef, outcome: Outcome) {
        self.send_outbound(Outbound::Answered { re, outcome });
    }

    fn send_outbound(&self, outbound: Outbound) {
        if self.tx.try_send((self.id, outbound)).is_err() {
            tracing::debug!("A client fell behind; dropped a message");
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;

    use super::*;

    fn recv_all(
        rx: &mut mpsc::Receiver<(ClientId, Outbound)>,
    ) -> Vec<ToClient> {
        let mut messages = Vec::new();
        while let Ok((_, Outbound::Session(message))) = rx.try_recv() {
            messages.push(message);
        }
        messages
    }

    /// A client that starts watching mid-run gets the run's state and each
    /// open item's text so far, then follows along.
    #[test]
    fn a_late_watcher_catches_up() {
        let hub = Hub::new(ComputerState::Ready);
        let chat = ChatId::from_array([1; 16]);
        let item = NodeId::from_array([2; 16]);
        hub.set_run(chat, RunState::Thinking, None);
        hub.begin(chat, item);
        hub.delta(chat, item, DeltaField::Reasoning, "Hm");
        hub.delta(chat, item, DeltaField::Text, "Hel");
        hub.delta(chat, item, DeltaField::Text, "lo");

        let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let client = hub.connect(tx);
        hub.watch(client, Some(chat));
        hub.delta(chat, item, DeltaField::Text, "!");
        hub.finish(chat, item);
        hub.set_run(chat, RunState::Idle, None);

        let run = |state| Run {
            chat,
            state,
            error: None,
        };
        let delta = |field, text: &str| ToClient::Delta {
            chat,
            item,
            field,
            text: text.to_owned(),
        };
        let status = |runs| ToClient::Status {
            computer: ComputerState::Ready,
            runs,
        };
        let expected = [
            status(vec![run(RunState::Thinking)]),
            ToClient::Run(run(RunState::Thinking)),
            delta(DeltaField::Reasoning, "Hm"),
            delta(DeltaField::Text, "Hello"),
            delta(DeltaField::Text, "!"),
            ToClient::Item { chat, node: item },
            ToClient::Run(run(RunState::Idle)),
            status(vec![]),
        ];
        assert_eq!(recv_all(&mut rx), expected);
    }
}
