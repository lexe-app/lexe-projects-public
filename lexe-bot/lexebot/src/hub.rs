//! What the home tells its clients, through every session: the computer, its
//! disk and each chat's run, what its checkers verified of the enclaves it
//! calls, a release of `lexebot` ready to restart into, the items still being
//! made, which a client that starts watching mid-run gets so far, and what it
//! can connect and how each connect flow ended.
//! None of it lasts; the log has everything that must.
//!
//! Each client has a queue of its own. A client adds each delta to the
//! item's text it has, so a dropped delta would leave a gap. Thus any
//! message that finds the queue full closes the client. When it connects
//! again, it gets a fresh status, and when it watches again, each open
//! item's text so far, whole.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use lexe_bot_agent::agent::AgentHarness;
use lexe_bot_core::{
    enclave::{EnclaveCheck, Enclaves},
    ids::{ChatId, ConnectFlowId, NodeId},
    log::{Outcome, RecordRef},
    release::Release,
    session::{
        ComputerState, ConnectOutcome, ConnectionsState, DeltaField, DiskUse,
        Run, RunState, SandboxState, ToClient,
    },
};
use tokio::sync::{Notify, mpsc, watch};

use crate::{backend::Backend, proxy::Serves, start::Place};

/// A connected client, on the relay or the local socket.
pub type ClientId = u64;

/// What the hub sends a client.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // Few, and short-lived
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
    /// Notified as each run ends.
    run_ended: Notify,
    /// Changes as each client connects.
    connects: watch::Sender<()>,
}

/// The kind of home a hub serves, by which its status says what the home
/// takes.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum HubKind {
    /// A machine home, which serves the files of its shared folders and
    /// keeps no secrets.
    Machine,
    /// A cloud home with its computer, which alone watches its files for
    /// its clients and keeps a Trash.
    Cloud,
    /// A cloud home started without a computer, which serves no files.
    ChatOnly,
}

impl HubKind {
    pub fn of(place: &Place) -> Self {
        match place {
            Place::Machine { .. } => Self::Machine,
            Place::Cloud { computer: Some(_) } => Self::Cloud,
            Place::Cloud { computer: None } => Self::ChatOnly,
        }
    }
}

struct HubState {
    clients: BTreeMap<ClientId, Client>,
    /// Each running chat's run.
    runs: BTreeMap<ChatId, Run>,
    /// Each chat's items still being made, in the order they began.
    items: BTreeMap<ChatId, Vec<OpenItem>>,
    computer: ComputerState,
    /// The computer's disk, as last measured.
    disk: Option<DiskUse>,
    sandbox: Option<SandboxState>,
    kind: HubKind,
    /// The release gate is open and the conditional writer is running.
    selects_model: bool,
    shares_files: bool,
    /// What the home's checkers last verified.
    enclaves: Enclaves,
    /// Why the log is unavailable now, which every run's error says.
    log: Option<String>,
    /// Why the home halted, once it has.
    halted: Option<String>,
    /// The newer release of `lexebot` staged, if any.
    update: Option<Release>,
    /// The latest answers. A client learns its request's name only once
    /// the request is in the log, by when it may be answered, so it may ask
    /// after an answer already sent.
    answered: VecDeque<(RecordRef, Outcome)>,
    /// What the home can connect.
    connections: ConnectionsState,
    /// How the latest connect flows ended, which a client that comes back
    /// gets: its device may have left it for the provider's page.
    ended: VecDeque<(ConnectFlowId, ConnectOutcome)>,
    enforces_tee_only: bool,
    reaches_outside_tee: bool,
    /// The privacy edit the home acts on, as far as its clients may know.
    privacy_edit: Option<RecordRef>,
}

struct Client {
    id: ClientId,
    tx: mpsc::Sender<(ClientId, Outbound)>,
    watching: Option<ChatId>,
    submitted: BTreeSet<RecordRef>,
    reads_shares: bool,
}

/// An item still being made: each field's text so far.
struct OpenItem {
    id: NodeId,
    fields: Vec<(DeltaField, Kept)>,
}

/// What is kept of a field's text so far: at most [`Hub::KEPT`] bytes of
/// its tail.
#[derive(Default)]
struct Kept {
    text: String,
    /// Whether text before the tail was dropped.
    cut: bool,
}

// A watch sends the run and each field of each open item at once. A chat
// keeps open only its running turn's items (see `set_run`): at most its
// response's calls and one other item, the response or a call's result.
// Each has at most one field of each of the five kinds the home sends, so
// the snapshot fills at most half a client's queue.
const _: () = {
    let snapshot = 1 + (AgentHarness::MAX_CALLS + 1) * 5;
    assert!(snapshot <= Hub::CLIENT_QUEUE / 2);
};

impl Hub {
    /// How many messages a client may fall behind before it is closed.
    pub const CLIENT_QUEUE: usize = 1024;
    /// How much of each field of an unfinished item is kept for clients
    /// that start watching later.
    const KEPT: usize = 1 << 20;
    /// What starts a field's text that was cut.
    const CUT_MARK: &str = "…";
    /// How many answers it remembers.
    const RECENT_ANSWERS: usize = 256;
    /// How many flows' ends it remembers.
    const RECENT_ENDS: usize = 16;

    pub fn new(
        computer: ComputerState,
        enclaves: Enclaves,
        sandbox: Option<SandboxState>,
        kind: HubKind,
        selects_model: bool,
    ) -> Self {
        let state = HubState {
            clients: BTreeMap::new(),
            runs: BTreeMap::new(),
            items: BTreeMap::new(),
            computer,
            disk: None,
            sandbox,
            kind,
            selects_model,
            shares_files: false,
            enclaves,
            log: None,
            halted: None,
            update: None,
            answered: VecDeque::new(),
            connections: ConnectionsState::Starting,
            ended: VecDeque::new(),
            enforces_tee_only: false,
            reaches_outside_tee: false,
            privacy_edit: None,
        };
        Self {
            state: Mutex::new(state),
            next_id: AtomicU64::new(0),
            run_ended: Notify::new(),
            connects: watch::Sender::new(()),
        }
    }

    pub(crate) fn with_shares(mut self, enabled: bool) -> Self {
        self.state.get_mut().unwrap().shares_files = enabled;
        self
    }

    pub fn with_tee_enforcement(mut self, enforces_tee_only: bool) -> Self {
        self.state.get_mut().unwrap().enforces_tee_only = enforces_tee_only;
        self
    }

    /// Says whether the home has a route to models outside a TEE, which it
    /// has whatever the account's lock, credit or key let through.
    pub fn with_outside_route(mut self, reaches_outside_tee: bool) -> Self {
        self.state.get_mut().unwrap().reaches_outside_tee = reaches_outside_tee;
        self
    }

    /// Whether a panic poisoned its lock.
    pub(crate) fn is_poisoned(&self) -> bool {
        self.state.is_poisoned()
    }

    /// Adds a client whose messages go to `tx`, with its id, and tells it
    /// the status, what the home can connect, and how its latest connect
    /// flows ended.
    pub fn connect(&self, tx: mpsc::Sender<(ClientId, Outbound)>) -> ClientId {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut state = self.state.lock().unwrap();
        let connections = ToClient::Connections {
            state: state.connections.clone(),
        };
        let ended = state.ended.iter().map(|(flow, outcome)| {
            let (flow, outcome) = (*flow, outcome.clone());
            ToClient::ConnectEnded { flow, outcome }
        });
        let client = Client {
            id,
            tx,
            watching: None,
            submitted: BTreeSet::new(),
            reads_shares: false,
        };
        let fine = [state.status(), connections]
            .into_iter()
            .chain(ended)
            .all(|message| client.send(message));
        if fine {
            state.clients.insert(id, client);
        }
        self.connects.send_replace(());
        id
    }

    pub fn disconnect(&self, client: ClientId) {
        self.state.lock().unwrap().clients.remove(&client);
    }

    /// Marks an admitted relay session as a reader of shared links.
    pub(crate) fn share_receiver(&self, client: ClientId) {
        if let Some(client) =
            self.state.lock().unwrap().clients.get_mut(&client)
        {
            client.reads_shares = true;
        }
    }

    pub(crate) fn has_share_receiver(&self, client: Option<ClientId>) -> bool {
        self.state.lock().unwrap().clients.values().any(|session| {
            client.is_none_or(|id| id == session.id)
                && session.reads_shares
                && !session.tx.is_closed()
        })
    }

    /// Streams `chat`'s run to `client`, starting with its state and each
    /// open item so far.
    pub fn watch(&self, client: ClientId, chat: Option<ChatId>) {
        let mut state = self.state.lock().unwrap();
        let state = &mut *state;
        let run = chat
            .and_then(|chat| state.runs.get(&chat))
            .map(|run| ToClient::Run(state.shown(run)));
        let Some(watcher) = state.clients.get_mut(&client) else {
            return;
        };
        watcher.watching = chat;
        let Some(chat) = chat else { return };
        let deltas =
            state
                .items
                .get(&chat)
                .into_iter()
                .flatten()
                .flat_map(|item| {
                    item.fields.iter().map(|(field, kept)| ToClient::Delta {
                        chat,
                        item: item.id,
                        field: *field,
                        text: match kept.cut {
                            true => [Self::CUT_MARK, &kept.text].concat(),
                            false => kept.text.clone(),
                        },
                    })
                });
        let fine = run
            .into_iter()
            .chain(deltas)
            .all(|message| watcher.send(message));
        if !fine {
            state.clients.remove(&client);
        }
    }

    /// Tells `client` when request `re`, which it submitted, is answered,
    /// or at once if it was.
    pub fn submitted(&self, client_id: ClientId, re: RecordRef) {
        let mut state = self.state.lock().unwrap();
        let answered = state
            .answered
            .iter()
            .find(|(answered, _)| *answered == re)
            .map(|(_, outcome)| outcome.clone());
        let Some(client) = state.clients.get_mut(&client_id) else {
            return;
        };
        let fine = match answered {
            Some(outcome) => client.answered(re, outcome),
            None => {
                client.submitted.insert(re);
                true
            }
        };
        if !fine {
            state.clients.remove(&client_id);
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
            let kept =
                match open.fields.iter_mut().position(|(f, _)| *f == field) {
                    Some(at) => &mut open.fields[at].1,
                    None => {
                        open.fields.push((field, Kept::default()));
                        &mut open.fields.last_mut().expect("Pushed").1
                    }
                };
            kept.push(text);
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

    /// `chat`'s run is now in state `run`. [`RunState::Idle`] ends it. While
    /// it is idle or waits for an approval, no turn runs to finish what it
    /// left open, so that is dropped.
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
        if matches!(run.state, RunState::Idle | RunState::WaitingApproval) {
            state.items.remove(&chat);
        }
        match run.state {
            RunState::Idle =>
                if state.runs.remove(&chat).is_some() {
                    self.run_ended.notify_one();
                },
            _ => {
                state.runs.insert(chat, run.clone());
            }
        }
        let shown = state.shown(&run);
        state.send_watchers(chat, ToClient::Run(shown));
        state.send_status();
    }

    /// The log is unavailable for `why`, or available again if `None`, as
    /// every run says until it changes.
    pub fn set_log(&self, why: Option<String>) {
        let mut state = self.state.lock().unwrap();
        if state.log == why {
            return;
        }
        state.log = why;
        let runs = state.runs.values().cloned().collect::<Vec<_>>();
        for run in runs {
            let shown = state.shown(&run);
            state.send_watchers(run.chat, ToClient::Run(shown));
        }
        state.send_status();
    }

    /// The home acts on the privacy `edit`, which every status names from
    /// now.
    pub fn set_privacy_edit(&self, edit: Option<RecordRef>) {
        let mut state = self.state.lock().unwrap();
        if state.privacy_edit != edit {
            state.privacy_edit = edit;
            state.send_status();
        }
    }

    /// The home halted, for `why`, which every status says from now.
    pub fn set_halted(&self, why: String) {
        let mut state = self.state.lock().unwrap();
        state.halted = Some(why);
        state.send_status();
    }

    /// `update`, the newer release of `lexebot` staged, if any, which every
    /// status names from now.
    pub fn set_update(&self, update: Option<Release>) {
        let mut state = self.state.lock().unwrap();
        if state.update != update {
            state.update = update;
            state.send_status();
        }
    }

    /// The newer release of `lexebot` staged, if any.
    pub fn update(&self) -> Option<Release> {
        self.state.lock().unwrap().update.clone()
    }

    pub fn set_computer(&self, computer: ComputerState) {
        let mut state = self.state.lock().unwrap();
        if state.computer != computer {
            state.computer = computer;
            state.send_status();
        }
    }

    /// The computer's disk measures `disk`. A status says so at the first
    /// measure, and as the disk crosses into almost full or out of it; any
    /// other change rides the next status.
    pub fn set_disk(&self, disk: DiskUse) {
        let mut state = self.state.lock().unwrap();
        let last = state.disk.replace(disk);
        if last.is_none_or(|last| last.almost_full() != disk.almost_full()) {
            state.send_status();
        }
    }

    /// Returns once a run ends: at once if one ended since the last return,
    /// however many did.
    pub async fn run_ended(&self) {
        self.run_ended.notified().await;
    }

    /// The checker of `serves` last verified `check`, which every status
    /// says from now.
    pub fn set_enclave(&self, serves: Serves, check: EnclaveCheck) {
        let mut state = self.state.lock().unwrap();
        let mut enclaves = state.enclaves.clone();
        match serves {
            Serves::Models => enclaves.models = check,
            Serves::Search => enclaves.search = Some(check),
        }
        if state.enclaves != enclaves {
            state.enclaves = enclaves;
            state.send_status();
        }
    }

    /// A receiver that changes as each client connects.
    pub fn connects(&self) -> watch::Receiver<()> {
        self.connects.subscribe()
    }

    /// Tells `client` alone `message`, returning whether it was there to
    /// take it.
    pub fn send_to(&self, client: ClientId, message: ToClient) -> bool {
        let mut state = self.state.lock().unwrap();
        let Some(to) = state.clients.get(&client) else {
            return false;
        };
        let sent = to.send(message);
        if !sent {
            state.clients.remove(&client);
        }
        sent
    }

    /// The home can now connect as `connections` says.
    pub fn set_connections(&self, connections: ConnectionsState) {
        let mut state = self.state.lock().unwrap();
        if state.connections != connections {
            state.connections = connections.clone();
            let message = ToClient::Connections { state: connections };
            state
                .clients
                .retain(|_, client| client.send(message.clone()));
        }
    }

    /// Connect flow `flow` ended with `outcome`, which every client hears:
    /// only the device that started it knows its id.
    pub fn connect_ended(&self, flow: ConnectFlowId, outcome: ConnectOutcome) {
        let mut state = self.state.lock().unwrap();
        if state.ended.len() == Self::RECENT_ENDS {
            state.ended.pop_front();
        }
        state.ended.push_back((flow, outcome.clone()));
        let message = ToClient::ConnectEnded { flow, outcome };
        state
            .clients
            .retain(|_, client| client.send(message.clone()));
    }

    /// How flow `flow` ended, if it is among the latest to end.
    pub fn ended(&self, flow: &ConnectFlowId) -> Option<ConnectOutcome> {
        let state = self.state.lock().unwrap();
        let mut ended = state.ended.iter();
        ended
            .find(|(id, _)| id == flow)
            .map(|(_, outcome)| outcome.clone())
    }

    /// Request `re` was answered with `outcome`.
    pub fn answered(&self, re: RecordRef, outcome: &Outcome) {
        let mut state = self.state.lock().unwrap();
        state.clients.retain(|_, client| {
            !client.submitted.remove(&re)
                || client.answered(re, outcome.clone())
        });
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
            runs: self.runs.values().map(|run| self.shown(run)).collect(),
            sandbox: self.sandbox.clone(),
            lexebot: Some(Backend::software()),
            update: self.update.clone(),
            halted: self.halted.clone(),
            disk: self.disk,
            changes_files: self.kind != HubKind::ChatOnly,
            checks_writes: self.kind != HubKind::ChatOnly,
            watches_files: self.kind == HubKind::Cloud,
            has_trash: self.kind == HubKind::Cloud,
            sets_secret_uses: self.kind != HubKind::Machine,
            stops_through: true,
            sets_effort: true,
            selects_model: self.selects_model,
            shares_files: self.shares_files,
            enforces_tee_only: self.enforces_tee_only,
            incognito: false,
            no_computer: self.kind == HubKind::ChatOnly,
            privacy_edit: self.privacy_edit,
            reaches_outside_tee: self.reaches_outside_tee,
            enclaves: Some(self.enclaves.clone()),
        }
    }

    /// `run`, with its error, or else why the log is unavailable.
    fn shown(&self, run: &Run) -> Run {
        Run {
            error: run.error.clone().or_else(|| self.log.clone()),
            ..run.clone()
        }
    }

    fn send_status(&mut self) {
        let status = self.status();
        self.clients.retain(|_, client| client.send(status.clone()));
    }

    fn send_watchers(&mut self, chat: ChatId, message: ToClient) {
        self.clients.retain(|_, client| {
            client.watching != Some(chat) || client.send(message.clone())
        });
    }
}

impl Kept {
    /// Adds `text`, keeping only the tail if it grows too long.
    fn push(&mut self, text: &str) {
        self.text.push_str(text);
        if self.text.len() <= Hub::KEPT {
            return;
        }
        let mut start = self.text.len() - Hub::KEPT;
        while !self.text.is_char_boundary(start) {
            start += 1;
        }
        self.text.drain(..start);
        self.cut = true;
    }
}

impl Client {
    /// Queues `message`, returning whether the client keeps up.
    fn send(&self, message: ToClient) -> bool {
        self.send_outbound(Outbound::Session(message))
    }

    fn answered(&self, re: RecordRef, outcome: Outcome) -> bool {
        self.send_outbound(Outbound::Answered { re, outcome })
    }

    fn send_outbound(&self, outbound: Outbound) -> bool {
        let sent = self.tx.try_send((self.id, outbound)).is_ok();
        if !sent {
            let id = self.id;
            tracing::debug!("Client {id} fell behind");
        }
        sent
    }
}

#[cfg(test)]
impl Hub {
    /// Its lock, for tests to poison.
    pub(crate) fn state(&self) -> &Mutex<impl Send> {
        &self.state
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use tokio::sync::mpsc::error::TryRecvError;

    use super::*;

    /// The checks of a home that calls its provider directly, and has no
    /// search.
    const DIRECT: Enclaves = Enclaves {
        models: EnclaveCheck::Direct,
        search: None,
    };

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
        let sandbox = Some(SandboxState::InForce);
        let hub = Hub::new(
            ComputerState::Ready,
            DIRECT,
            sandbox,
            HubKind::Machine,
            false,
        );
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
            sandbox: Some(SandboxState::InForce),
            lexebot: Some(Backend::software()),
            update: None,
            halted: None,
            disk: None,
            changes_files: true,
            checks_writes: true,
            watches_files: false,
            has_trash: false,
            sets_secret_uses: false,
            stops_through: true,
            sets_effort: true,
            selects_model: false,
            shares_files: false,
            enforces_tee_only: false,
            incognito: false,
            no_computer: false,
            privacy_edit: None,
            reaches_outside_tee: false,
            enclaves: Some(DIRECT),
        };
        let connections = ToClient::Connections {
            state: ConnectionsState::Starting,
        };
        let expected = [
            status(vec![run(RunState::Thinking)]),
            connections,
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

    /// A late watcher of a call being written gets its name, then its input
    /// so far.
    #[test]
    fn a_late_watcher_learns_a_calls_name() {
        let hub = Hub::new(
            ComputerState::Ready,
            DIRECT,
            None,
            HubKind::Machine,
            false,
        );
        let chat = ChatId::from_array([1; 16]);
        let item = NodeId::from_array([2; 16]);
        hub.set_run(chat, RunState::Thinking, None);
        hub.begin(chat, item);
        hub.delta(chat, item, DeltaField::ToolName, "write_file");
        hub.delta(chat, item, DeltaField::ToolInput, "{\"pa");
        hub.delta(chat, item, DeltaField::ToolInput, "th\"");

        let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let client = hub.connect(tx);
        recv_all(&mut rx);
        hub.watch(client, Some(chat));
        let deltas = recv_all(&mut rx)
            .into_iter()
            .filter_map(|message| match message {
                ToClient::Delta { field, text, .. } => Some((field, text)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let expected = [
            (DeltaField::ToolName, "write_file".to_owned()),
            (DeltaField::ToolInput, "{\"path\"".to_owned()),
        ];
        assert_eq!(deltas, expected);
    }

    /// A status goes out at the disk's first measure, and as the disk
    /// crosses into almost full or out of it; a smaller change rides the
    /// next status.
    #[test]
    fn a_disk_measure_says_only_what_matters() {
        const GIB: u64 = 1 << 30;
        let hub = Hub::new(
            ComputerState::Ready,
            DIRECT,
            None,
            HubKind::Machine,
            false,
        );
        let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        hub.connect(tx);
        recv_all(&mut rx);
        let mut disks = || {
            let statuses = recv_all(&mut rx).into_iter();
            let disks = statuses.filter_map(|message| match message {
                ToClient::Status { disk, .. } => Some(disk),
                _ => None,
            });
            disks.collect::<Vec<_>>()
        };
        let used = |used_bytes| DiskUse {
            total_bytes: 40 * GIB,
            used_bytes,
        };

        hub.set_disk(used(13 * GIB));
        assert_eq!(disks(), [Some(used(13 * GIB))]);
        hub.set_disk(used(14 * GIB));
        assert_eq!(disks(), []);
        hub.set_disk(used(37 * GIB));
        assert_eq!(disks(), [Some(used(37 * GIB))]);
        hub.set_disk(used(38 * GIB));
        assert_eq!(disks(), []);
        hub.set_disk(used(20 * GIB));
        assert_eq!(disks(), [Some(used(20 * GIB))]);
        hub.set_disk(used(21 * GIB));
        hub.set_computer(ComputerState::Starting);
        assert_eq!(disks(), [Some(used(21 * GIB))]);
    }

    /// A receiver of [`Hub::connects`] sees a connect that came before it
    /// looked.
    #[test]
    fn a_connect_is_kept_until_seen() {
        let hub = Hub::new(
            ComputerState::Ready,
            DIRECT,
            None,
            HubKind::Machine,
            false,
        );
        let connects = hub.connects();
        assert!(!connects.has_changed().unwrap());
        let (tx, _rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        hub.connect(tx);
        assert!(connects.has_changed().unwrap());
    }

    /// A late watcher gets the tail of a long item, marked as cut.
    #[test]
    fn a_long_item_is_cut() {
        let hub = Hub::new(
            ComputerState::Ready,
            DIRECT,
            None,
            HubKind::Machine,
            false,
        );
        let chat = ChatId::from_array([1; 16]);
        let item = NodeId::from_array([2; 16]);
        hub.set_run(chat, RunState::Thinking, None);
        hub.begin(chat, item);
        hub.delta(chat, item, DeltaField::Text, &"a".repeat(Hub::KEPT));
        hub.delta(chat, item, DeltaField::Text, "é!");

        let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let client = hub.connect(tx);
        hub.watch(client, Some(chat));
        let text = recv_all(&mut rx)
            .into_iter()
            .find_map(|message| match message {
                ToClient::Delta { text, .. } => Some(text),
                _ => None,
            })
            .unwrap();
        let kept = text.strip_prefix(Hub::CUT_MARK).unwrap();
        assert!(kept.len() <= Hub::KEPT);
        assert!(kept.ends_with("aé!"));
    }

    /// A run that waits for an approval drops what its turn left open, which
    /// no turn will finish, so a late watcher isn't sent it.
    #[test]
    fn a_run_waiting_for_approval_drops_what_was_left_open() {
        let hub = Hub::new(
            ComputerState::Ready,
            DIRECT,
            None,
            HubKind::Machine,
            false,
        );
        let chat = ChatId::from_array([1; 16]);
        let item = NodeId::from_array([2; 16]);
        hub.set_run(chat, RunState::Thinking, None);
        hub.begin(chat, item);
        hub.delta(chat, item, DeltaField::ToolName, "shell");
        hub.set_run(chat, RunState::WaitingApproval, None);

        let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let client = hub.connect(tx);
        recv_all(&mut rx);
        hub.watch(client, Some(chat));
        let run = Run {
            chat,
            state: RunState::WaitingApproval,
            error: None,
        };
        assert_eq!(recv_all(&mut rx), [ToClient::Run(run)]);
    }

    /// A client that reads nothing while an item streams 2,000 pieces, then
    /// reads, is closed rather than left with a gap, and once back has the
    /// item's text whole.
    #[test]
    fn a_client_that_falls_behind_gets_the_text_whole() {
        let hub = Hub::new(
            ComputerState::Ready,
            DIRECT,
            None,
            HubKind::Machine,
            false,
        );
        let chat = ChatId::from_array([1; 16]);
        let item = NodeId::from_array([2; 16]);
        hub.set_run(chat, RunState::Thinking, None);
        hub.begin(chat, item);

        // Connects and watches, as lexe.bot's client does as its session
        // opens, starting the item's text afresh.
        let watch = || {
            let (tx, rx) = mpsc::channel(Hub::CLIENT_QUEUE);
            hub.watch(hub.connect(tx), Some(chat));
            (rx, String::new())
        };
        // Reads what is queued, adding each delta to the text, as the
        // client does, and watching again once closed.
        let read = |rx: &mut mpsc::Receiver<_>, text: &mut String| loop {
            let message = match rx.try_recv() {
                Ok((_, Outbound::Session(message))) => message,
                Ok(_) => continue,
                Err(TryRecvError::Disconnected) => {
                    (*rx, *text) = watch();
                    continue;
                }
                Err(TryRecvError::Empty) => return,
            };
            if let ToClient::Delta { text: piece, .. } = message {
                text.push_str(&piece);
            }
        };

        let piece = |n: usize| format!("{n} ");
        let (mut rx, mut text) = watch();
        for n in 0..2000 {
            hub.delta(chat, item, DeltaField::Text, &piece(n));
        }
        read(&mut rx, &mut text);
        hub.delta(chat, item, DeltaField::Text, &piece(2000));
        read(&mut rx, &mut text);
        assert_eq!(text, (0..=2000).map(piece).collect::<String>());
    }
}
