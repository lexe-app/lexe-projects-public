//! The account's log, as a home reads and writes it: the model of every
//! record so far, kept up to date from the live log, and this home's
//! records, appended in order.
//!
//! The model is fed by one reader in sequence order, this home's own
//! records included, so that everything the home does it decides from the
//! log alone. One writer task owns the home's record count and sends its
//! records in order; an append hands it records, and returns once they are
//! in the model and the model took them. No lock is held while a record is
//! sent, so an append never waits on another caller's future.
//!
//! The log only grows. A backend that shows a shorter log than the home
//! read, or another record where the home read one, could reopen what the
//! home finished, so the home halts: it runs nothing more, and keeps its
//! replica. A machine home's replica holds what it read before it last
//! stopped. A cloud home's mark holds how far it read, and the chained
//! hash through there (`mark`): the home keeps that hash for each record
//! it reads, and its [`Gate`] says whose mark vouches for the log, the one
//! on its computer or, with no computer, a device's. Until one does, it
//! writes nothing and runs no tool. It may only ask its model for a turn's
//! first response, built from the log as read, and stream the words. A
//! client can start a halted home over, which forgets its replica or its
//! mark and reads the log anew.
//!
//! The account's devices tell a cloud home how far they read, by the same
//! chained hash ([`HomeLog::vouch`]). A device's mark that differs from
//! what the home read halts the home, as does a log that the backend says
//! ends before a mark. Until the home reads as far as every mark, it runs
//! no tool, which acts outside the log, where no halt can take it back.
//!
//! A device may erase records, each in place by its husk, which a home
//! reads as the record it stands for and hashes as that record
//! ([`erase::entry_hash`]), so that its checks hold across an erase. A
//! `purge` record names them: a machine home takes their husks into its
//! replica, and every home removes the files that the purge names.
//!
//! A machine home takes requests only from devices paired with it, or from
//! itself. The log is signed with the account key, which every signed-in
//! device has, so the gate is here, where each record, from the backend or
//! the replica, reaches the model: the home withholds a request that no
//! paired device signed ([`Model::withhold`]). So nothing that reads the
//! model acts on one, but to refuse it ([`HomeLog::withheld`]). Likewise it
//! uses only the memory that it wrote or a paired device signed
//! ([`HomeLog::memory`]), and writes that back over any other, and only the
//! tool settings that a paired device signed ([`HomeLog::tool_allow`]),
//! since no home writes one. A husk where a record of the memory stood is
//! that record erased, whoever erased it. It holds no text, so the home
//! reads it as every reader does: a `memory` record's as its memory
//! emptied, so that it never goes back to the one before. While it runs, it
//! reads a record that a purge names as that record's husk, whether it
//! trusted the record or not.
//!
//! The model takes a chat's level as the least private that any of its
//! `chat` records names. Only its home writes those, but a husk keeps its
//! writer, so anyone signed in can put one under the home's writer id that
//! names a less private level. So a machine home takes a chat's level from
//! the records that the chat's home signed ([`HomeLog::level`]): its own,
//! for the chats it runs, and another home's, for a chat it forks. A device
//! erases a chat's records only once the chat is deleted, so no chat that a
//! home runs stands on a husk of its own.

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt,
    fs::{File, OpenOptions},
    future::Future,
    io::{self, Read, Write},
    ops::Range,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard, Weak},
    time::{Duration, Instant},
};

use futures_util::{SinkExt, StreamExt};
use lexe_bot_core::{
    api::{
        AppendIfRequest, AppendRequest, BotErrorKind, LiveEpoch, LiveMessage,
        SealedRecord,
    },
    enclave::PrivacyLevel,
    ids::{
        BlobHash, ChatId, ConnectorId, HomeId, ModelId, NodeId, RoutineId,
        WriterId,
    },
    keys::HomeKey,
    log::{
        Body, EntryOp, Gate as ToolGate, GateReason, HomeKind, Lossless,
        MAX_MEMORY_LEN, Memory, ModelSelection, Outcome, Part, Payload,
        REPLICA_VERSION, Record, RecordRef, Request, Schedule, SignedRecord,
        ToolAllow, erase,
        model::{
            Chat, Model, NotApplied, Rejection,
            memory::{HomeMemory, MemoryEntry},
        },
    },
    mark::Mark,
    seal::{LogKey, OpenError, SealedBlob, TooLong},
    session::{Relock, SeenMark},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::{ed25519, rng::SysRng};
use lexe_sha256::sha256;
use serde_json::Map;
use tokio::{
    sync::{Mutex as AsyncMutex, mpsc, oneshot, watch},
    time::Instant as TokioInstant,
};
use tokio_tungstenite::tungstenite::Message;

use self::lock::Lock;
use crate::{
    backend::{Backend, BackendError, Backoff, Pings, Unreachable},
    pairing::Pairing,
    relocks::{Kept as KeptRelocks, Relocks},
    start::Limits,
    tap::Tap,
    time,
};

pub mod lock;

/// The log, as one home sees it.
pub struct HomeLog {
    me: WriterId,
    /// Signs this home's records.
    signer: HomeKey,
    key: LogKey,
    /// The account's key, whose signature a husk needs.
    account_pk: ed25519::PublicKey,
    backend: Arc<Backend>,
    seen: RwLock<Seen>,
    /// Session Stops, locked after `seen`. A deadline applies while the
    /// named request is unread.
    pub(crate) asked_stops: Mutex<AskedStops>,
    /// The last sequence number applied.
    applied: watch::Sender<u64>,
    /// Batches to the writer, which sends them in order.
    writes: mpsc::Sender<Batch>,
    /// The model selection gate, set only with the conditional writer.
    decisions: OnceLock<()>,
    /// The writer's end, until it runs.
    writer: Mutex<Option<mpsc::Receiver<Batch>>>,
    /// Who waits for each of this home's records on its way, by `n`. An
    /// entry goes once its record shows, or once its waiter has gone, as the
    /// next batch goes out.
    mine: Mutex<BTreeMap<u64, Weak<Awaited>>>,
    replica: Option<Mutex<Replica>>,
    /// A machine home's paired devices, which alone it takes requests from;
    /// `None` on the cloud, which takes any device's. Locked while the model
    /// is, so nobody who holds it may read the log.
    pairing: Option<Arc<Mutex<Pairing>>>,
    /// A machine home's memory as it trusts it; `None` on the cloud, which
    /// trusts every record of its memory. Changed only while the model is,
    /// so it stands as the model does for whoever reads that.
    memory: Option<Mutex<TrustedMemory>>,
    /// Held while the home puts its memory in order
    /// ([`Self::tidy_memory`]), so that a tool and the lane about no chat
    /// don't both write what is due.
    tidying: AsyncMutex<()>,
    /// A machine home's latest `tool_allow` for each of its connectors that
    /// a paired device signed; `None` on the cloud, which trusts every one.
    /// Changed only while the model is, as [`Self::memory`] is.
    tool_allows: Option<Mutex<BTreeMap<ConnectorId, ToolAllow>>>,
    /// Each chat's level as a machine home trusts it; `None` on the cloud,
    /// which trusts every `chat` record. Changed only while the model is, as
    /// [`Self::memory`] is.
    levels: Option<Mutex<TrustedLevels>>,
    /// The records that accepted purges named, for a machine home to
    /// replace with their husks in its replica.
    named: watch::Sender<BTreeSet<u64>>,
    /// The files that accepted purges named, for the home to remove.
    erased: watch::Sender<BTreeSet<BlobHash>>,
    /// How many records a home with a replica reads that no writer signed,
    /// or that don't open, before it halts: the replica keeps their hashes.
    max_unauthentic: u64,
    /// How large a home's replica may grow before it halts.
    max_replica_bytes: u64,
    /// Why the home halted, once it has.
    halted: watch::Sender<Option<String>>,
    /// Set once a mark vouches for the log ([`Gate`]), as a machine home's
    /// replica does from the start.
    checked: watch::Sender<bool>,
    /// Whether the home acts as locked by its relocks ([`Relocks::locks`]).
    /// Changes too as it reads a `privacy` record.
    privacy: watch::Sender<bool>,
    /// Whether a home that takes relocks follows the live log, having read
    /// all that the log held once the socket opened.
    following: watch::Sender<bool>,
    /// Set once the home stops, which ends every wait for the log.
    closed: watch::Sender<bool>,
    /// Why the log is unavailable now, if it is.
    unavailable: watch::Sender<Unavailable>,
}

/// Session Stops by chat and request, with a deadline while unread.
type AskedStops = BTreeMap<ChatId, BTreeMap<RecordRef, Option<TokioInstant>>>;

struct Applied {
    seq: u64,
    hash: [u8; 32],
    /// An accepted Ack can still be stray. Keep the request's position.
    outcome: Result<Option<u64>, Rejection>,
}

impl Applied {
    fn check(&self, hash: &[u8; 32]) -> Result<(), AppendError> {
        if self.hash != *hash {
            let why = "Another record has its number".to_owned();
            return Err(AppendError::Refused(why));
        }
        self.outcome.map(drop).map_err(AppendError::Rejected)
    }
}

/// What became of an append's records, by `n`, as the model applies them:
/// the position and hash of the first entry with that `n`
/// ([`erase::entry_hash`]), and whether the model took it.
#[derive(Default)]
struct Awaited(Mutex<BTreeMap<u64, Applied>>);

/// Records for the writer to append, who waits for them, if anyone, and
/// where it says what became of them: the `n`s they took and their
/// ciphertexts' hashes, once the backend took them.
struct Batch {
    at: Option<AppendAt>,
    bodies: Vec<Body>,
    /// None if the writer didn't opt in or an Ack couldn't be identified.
    selections: Option<Vec<SelectionAck>>,
    awaited: Weak<Awaited>,
    sent: Option<Sent>,
}

#[derive(Eq, PartialEq)]
struct SelectionAck {
    index: usize,
    epoch: u32,
    home: HomeId,
    chat: Option<ChatId>,
    re: RecordRef,
    seq: u64,
    withheld: bool,
}

impl SelectionAck {
    /// Only [`HomeLog::model_choice`] can propose success. A plain Ack
    /// must refuse the selection, even if it has no usable intent.
    fn capture(
        model: &Model,
        home: HomeId,
        bodies: &[Body],
        at: Option<&AppendAt>,
    ) -> Option<Vec<Self>> {
        let mut answers = Vec::<Self>::new();
        let choice = at.and_then(|at| at.choice.as_ref());
        for (index, body) in bodies.iter().enumerate() {
            let Body::Ack { re, outcome, cut } = body else {
                continue;
            };
            // After replay removes a request, an Ack alone can't tell
            // us whether it would answer a selection twice.
            let pending = model
                .pending(&home)
                .chain(model.withheld(&home))
                .find(|p| p.re == *re)?;
            if !matches!(pending.request, Request::SelectModel { .. }) {
                continue;
            }
            if *cut || answers.iter().any(|a| a.re == *re) {
                return None;
            }
            match (choice, outcome) {
                (None, Outcome::Failed { .. }) => (),
                (Some(choice), Outcome::Done)
                    if choice.re == *re
                        && pending.seq == model.seq()
                        && Some(choice.chat) == pending.chat
                        && Some(choice.epoch) == model.epoch()
                        && model.selection_candidate(re)
                            == Some(&choice.intent) =>
                    (),
                _ => return None,
            }
            answers.push(Self {
                index,
                epoch: model.epoch()?,
                home,
                chat: pending.chat,
                re: *re,
                seq: pending.seq,
                withheld: pending.withheld,
            });
        }
        Some(answers)
    }
}

/// The condition of a batch that lands only if the log still ends at
/// `after`. The writer keeps the check even if the caller drops its wait.
struct AppendAt {
    after: u64,
    choice: Option<Arc<ModelChoice>>,
    /// Whether the writer refuses the batch and goes on after a send of it
    /// that it can't resolve, where it otherwise ends. For a batch that its
    /// appender makes again from the log. The first batch after a restart
    /// halts the home on any failure all the same.
    gives_way: bool,
}

impl AppendAt {
    fn position(after: u64) -> Self {
        Self {
            after,
            choice: None,
            gives_way: false,
        }
    }
}

/// Evidence for one attempt on this tap.
struct ModelChoice {
    tap: Arc<Tap>,
    epoch: u32,
    chat: ChatId,
    re: RecordRef,
    intent: ModelSelection,
}

impl ModelChoice {
    fn eligible(&self, model: &Model) -> bool {
        self.tap
            .selection_level(model, &self.intent.target)
            .is_ok_and(|level| level.is_some())
    }

    /// Checks the original intent, including current lane eligibility.
    fn current_at(&self, log: &HomeLog, model: &Model, after: u64) -> bool {
        model.seq() == after
            && model.epoch() == Some(self.epoch)
            && log.idle_choice_candidate(model, self.chat, self.re)
                == Some(&self.intent)
            && self.eligible(model)
    }

    /// Checks the same evidence at dispatch, after backend authentication.
    fn ready_to_send(&self, log: &HomeLog, after: u64) -> bool {
        log.checked_view()
            .is_ok_and(|seen| self.current_at(log, &seen.model, after))
    }
}

/// Decline unknown content and paths with blanked messages, including
/// ancestors before a summary.
fn known_history(payload: &Payload) -> bool {
    match payload {
        Payload::User {
            text, attachments, ..
        } =>
            (!text.is_empty() || !attachments.is_empty())
                && attachments.iter().all(|blob| blob.rest.is_empty()),
        Payload::Assistant {
            text, reasoning, ..
        } => !text.is_empty() || reasoning.is_some(),
        Payload::ToolCall {
            call, gate, reason, ..
        } =>
            !call.is_empty()
                && *gate != Some(ToolGate::Unknown)
                && *reason != Some(GateReason::Unknown),
        Payload::Approval { .. } => true,
        Payload::ToolResult { call, output, .. } =>
            !call.is_empty()
                && output.iter().all(|part| match part {
                    Part::Text { .. } => true,
                    Part::Blob { blob } => blob.rest.is_empty(),
                    Part::Unknown => false,
                }),
        Payload::Summary { text } => !text.is_empty(),
        Payload::Effect { what, .. } => !what.is_empty(),
        Payload::Unknown => false,
    }
}

type Sent = oneshot::Sender<Written>;
type Written = Result<(Range<u64>, Vec<[u8; 32]>), AppendError>;

/// A batch handed to the writer, for its appender to wait on.
struct Queued {
    awaited: Arc<Awaited>,
    taken: oneshot::Receiver<Written>,
}

impl Batch {
    fn awaited(mut self) -> (Self, Queued) {
        let awaited = Arc::new(Awaited::default());
        let (sent, taken) = oneshot::channel();
        self.awaited = Arc::downgrade(&awaited);
        self.sent = Some(sent);
        (self, Queued { awaited, taken })
    }
}

/// An append, on its way.
pub type Append =
    Pin<Box<dyn Future<Output = Result<Vec<RecordRef>, AppendError>> + Send>>;

/// A machine home's memory as it trusts it ([`HomeLog::memory`]).
///
/// Of the `memory` and `memory_entry` records for the home that the model
/// took, it *takes* each that the home wrote or a paired device signed, and
/// each husk, and *skips* the others. A purge can name a record that it
/// skipped. The husk in that record's place is one it takes, and the records
/// after it may then be judged otherwise, as a paired device's `change` of an
/// entry that an unpaired device added. So from the first record it skips,
/// it keeps what it needs to read on from there again ([`Skipped`]).
#[derive(Debug, Default)]
struct TrustedMemory {
    /// What the records taken leave.
    memory: HomeMemory,
    /// Set from the first record skipped after the last `memory` record
    /// taken, which replaced everything before it.
    skipped: Option<Skipped>,
    /// Whether the model's memory for the home says other than `memory`
    /// ([`notes`]): a record that the home doesn't trust moved it.
    untrusted: bool,
}

/// What a [`TrustedMemory`] needs to take a record that it skipped, once a
/// purge names it, where that record stood.
#[derive(Debug)]
struct Skipped {
    /// The memory before the first record of `since`.
    before: HomeMemory,
    /// The records since, taken and skipped, in log order: at least one
    /// skipped, and no `memory` record taken.
    since: Vec<Since>,
}

/// A `memory` or `memory_entry` record for the home, as [`Skipped`] keeps
/// it.
#[derive(Debug)]
struct Since {
    seq: u64,
    name: RecordRef,
    at: u64,
    /// As it is read if taken. One that was skipped is emptied, as its husk
    /// is, so that nothing here holds a text that the home doesn't trust.
    body: Body,
    taken: bool,
}

impl TrustedMemory {
    /// Takes `record`, the `memory` or `memory_entry` record at `seq`, a
    /// `husk` or not.
    fn take(&mut self, seq: u64, record: &Record, husk: bool) {
        let mut body = record.body.clone();
        if husk {
            helpers::drop_rest(&mut body);
        }
        let taken = Since {
            seq,
            name: record.as_ref(),
            at: record.at,
            body,
            taken: true,
        };
        taken.read_into(&mut self.memory);
        if taken.replaces_all() {
            self.skipped = None;
        } else if let Some(skipped) = &mut self.skipped {
            skipped.since.push(taken);
        }
    }

    /// Skips `record`, the `memory` or `memory_entry` record at `seq`, which
    /// the home doesn't trust, keeping what its husk would say.
    fn skip(&mut self, seq: u64, record: &Record) {
        // A husk may stand for a record without content too.
        let blanked = record.body.blanked();
        let mut body = blanked.unwrap_or_else(|| record.body.clone());
        helpers::drop_rest(&mut body);
        let skipped = self.skipped.get_or_insert_with(|| Skipped {
            before: self.memory.clone(),
            since: Vec::new(),
        });
        skipped.since.push(Since {
            seq,
            name: record.as_ref(),
            at: record.at,
            body,
            taken: false,
        });
    }

    /// Reads each record that a purge names, as `named` says of its sequence
    /// number, as its husk: empties the text of one taken, and takes one
    /// skipped, reading again what came after it.
    fn erase(&mut self, named: impl Fn(u64) -> bool) {
        self.memory.erase(&named);
        let Some(skipped) = &mut self.skipped else {
            return;
        };
        let Skipped { before, since } = skipped;
        before.erase(&named);

        let mut reads_again = false;
        for record in since.iter_mut().filter(|record| named(record.seq)) {
            if let Some(blanked) = record.body.blanked() {
                record.body = blanked;
            }
            reads_again |= !record.taken;
            record.taken = true;
        }
        if !reads_again {
            return;
        }

        // The last `memory` record taken replaces everything before it.
        let last = since.iter().rposition(|r| r.taken && r.replaces_all());
        if let Some(last) = last {
            since[last].read_into(before);
            since.drain(..=last);
        }
        self.memory = before.clone();
        for record in since.iter().filter(|record| record.taken) {
            record.read_into(&mut self.memory);
        }
        if since.iter().all(|record| record.taken) {
            self.skipped = None;
        }
    }
}

impl Since {
    /// Whether it is a `memory` record, which replaces everything.
    fn replaces_all(&self) -> bool {
        matches!(self.body, Body::Memory(_))
    }

    /// Reads it into `memory`, as every reader does.
    fn read_into(&self, memory: &mut HomeMemory) {
        let (name, seq, at) = (self.name, Some(self.seq), self.at);
        match &self.body {
            Body::Memory(text) => memory.write(name, seq, at, text.clone()),
            Body::MemoryEntry { op, .. } => {
                // One that names what `memory` doesn't hold, as the entry of
                // a record that was skipped, changes nothing.
                let _ = memory.apply(name, seq, at, op.clone());
            }
            _ => (),
        }
    }
}

/// What `memory` says: its lines that wait and its entries, as it lists
/// them, but for an entry without text. A husk made that one or emptied it,
/// so it says nothing, and nobody is shown it.
pub fn notes(memory: &HomeMemory) -> Vec<MemoryEntry<'_>> {
    let mut notes = memory.listed();
    notes.retain(|note| !note.text.is_empty());
    notes
}

/// Each chat's level as a machine home trusts it ([`HomeLog::level`]).
#[derive(Default)]
struct TrustedLevels {
    /// For each chat that its home signed a `chat` record of, the least
    /// private level that those records name; `None` if none names one.
    signed: BTreeMap<ChatId, Option<PrivacyLevel>>,
    /// For each chat, the most private level that any of its `chat`
    /// records names, husks included.
    most_private: BTreeMap<ChatId, PrivacyLevel>,
}

/// What the home has read of the log.
struct Seen {
    model: Model,
    /// Each chat's latest `head` record that the model took.
    moves: BTreeMap<ChatId, HeadMove>,
    /// Each routine's latest change of when it runs.
    changed: BTreeMap<RoutineId, Changed>,
    /// Why a machine home refuses each request it withholds, until its
    /// answer shows.
    refusals: BTreeMap<RecordRef, &'static str>,
    /// The last record read: its sequence number and its entry's hash
    /// ([`erase::entry_hash`]), which a read again must match.
    last: Option<(u64, [u8; 32])>,
    /// The same of the replica's last record before it was rebuilt, which
    /// the log must still hold.
    mark: Option<(u64, [u8; 32])>,
    /// A cloud home's chained hashes; `None` on a machine.
    chain: Option<Chain>,
    /// Of a cloud home that takes them ([`HomeLog::take_relocks`]).
    relocks: Option<Relocks>,
    unauthentic: Unauthentic,
}

/// What a cloud home read, as chained hashes ([`Mark::chain`]), and the
/// devices' marks past it.
struct Chain {
    gate: Gate,
    /// Through each record read, from the first, for as long as the home
    /// runs, to check each mark against: 32 bytes a record, for the whole
    /// run.
    read: Vec<[u8; 32]>,
    /// The devices' marks past what was read: the chained hash through each
    /// record named, to check once that record is read.
    waiting: BTreeMap<u64, [u8; 32]>,
}

/// Whose mark vouches for a cloud home's log, which the home writes to only
/// once one does.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Gate {
    /// The mark on the home's computer ([`HomeLog::check`]).
    Disk,
    /// With no computer, any device's that matches what the home read
    /// ([`HomeLog::vouch`]).
    Devices,
}

/// How a home tells that the backend's log still holds what it read
/// before.
pub enum Reader {
    /// A machine home's replica, which holds what it read, and its paired
    /// devices, which alone it takes requests from.
    Machine(Replica, Arc<Mutex<Pairing>>),
    /// A cloud home's mark: on its computer, or from its devices, as the
    /// gate says.
    Cloud(Gate),
}

/// The records read that no writer signed, or that don't open.
#[derive(Clone, Debug, Default)]
pub struct Unauthentic {
    pub count: u64,
    /// The sequence numbers of the last few, oldest first.
    pub last: VecDeque<u64>,
}

impl Seen {
    fn new(
        account_pk: ed25519::PublicKey,
        epoch: Option<u32>,
        mark: Option<(u64, [u8; 32])>,
        chain: Option<Chain>,
    ) -> Self {
        let model = match epoch {
            Some(epoch) => Model::new(account_pk, epoch),
            None => Model::awaiting_epoch(account_pk),
        };
        Self {
            model,
            moves: BTreeMap::new(),
            changed: BTreeMap::new(),
            refusals: BTreeMap::new(),
            last: None,
            mark,
            chain,
            relocks: None,
            unauthentic: Unauthentic::default(),
        }
    }

    /// Whether a device's mark waits past what the home read.
    fn is_behind(&self) -> bool {
        self.chain
            .as_ref()
            .is_some_and(|chain| !chain.waiting.is_empty())
    }

    /// Whether the record at `seq`, whose entry's hash is `hash`, is the
    /// model's next. A record read again must be the last one read, or
    /// the mark, or the backend changed it, which is the error.
    fn next(&self, seq: u64, hash: [u8; 32]) -> Result<bool, ()> {
        let mut read = self.last.into_iter().chain(self.mark);
        if read.any(|(read, theirs)| seq == read && hash != theirs) {
            return Err(());
        }
        Ok(seq == self.model.seq() + 1)
    }
}

impl Chain {
    fn new(gate: Gate) -> Self {
        Self {
            gate,
            read: Vec::new(),
            waiting: BTreeMap::new(),
        }
    }

    /// The chained hash through record `seq`, if it was read.
    fn through(&self, seq: u64) -> Option<[u8; 32]> {
        match seq {
            0 => Some(Mark::START),
            _ => self.read.get(seq as usize - 1).copied(),
        }
    }

    /// The chained hash through the last record read.
    fn last(&self) -> [u8; 32] {
        self.read.last().copied().unwrap_or(Mark::START)
    }

    /// Whether a device's mark, the chained hash `hash` through record
    /// `seq`, matches what was read, or `None` if it is past that, when it
    /// waits for the record. Two marks that differ at one record can't both
    /// match it, so a mark that differs from one waiting there doesn't.
    fn vouch(&mut self, seq: u64, hash: [u8; 32]) -> Option<bool> {
        if let Some(read) = self.through(seq) {
            return Some(read == hash);
        }
        match self.waiting.insert(seq, hash) {
            Some(waiting) if waiting != hash => Some(false),
            _ => None,
        }
    }

    /// Notes the next record read, by its entry's hash, and returns whether
    /// the device's mark waiting for it matches, if one waits.
    fn push(&mut self, entry: &[u8; 32]) -> Option<bool> {
        let through = Mark::chain(&self.last(), entry);
        self.read.push(through);
        let seq = self.read.len() as u64;
        self.waiting.remove(&seq).map(|hash| hash == through)
    }
}

impl Unauthentic {
    /// How many sequence numbers it keeps.
    const LAST: usize = 8;

    fn note(&mut self, seq: u64) {
        self.count += 1;
        if self.last.len() == Self::LAST {
            self.last.pop_front();
        }
        self.last.push_back(seq);
    }
}

/// Where a chat's `head` record moved its head, and at which sequence
/// number.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct HeadMove {
    pub seq: u64,
    pub head: Option<NodeId>,
}

/// A routine's latest change of when it runs: of its schedule, or of
/// whether it is on. A rename, or a move to another chat, is none.
pub struct Changed {
    /// When the record that made it was written, in unix milliseconds by
    /// the home's clock, as only homes write them.
    pub at: u64,
    /// The routine's schedule and whether it is on, as that record left
    /// them.
    runs: (Lossless<Schedule>, bool),
}

/// Why an append failed.
#[derive(Debug, thiserror::Error)]
pub enum AppendError {
    #[error(transparent)]
    Backend(#[from] BackendError),
    #[error(transparent)]
    TooLong(#[from] TooLong),
    /// Nothing was sent. Replan all siblings against the current log.
    #[error("Stale selection answer")]
    Stale(StaleBatch),
    /// The choice failed its policy or route check before queueing.
    #[error("{0}")]
    ChoiceRefused(&'static str),
    /// Another batch took the checked position. Replan from its suffix.
    #[error("The log moved before the batch could land")]
    Displaced,
    /// The log or the record at this writer's number changed.
    #[error("This home's change was refused. Reason: {0}")]
    Refused(String),
    /// The model rejected it.
    #[error("This home's change was refused. Reason: {0}")]
    Rejected(Rejection),
    #[error("This home has stopped. {0}")]
    Halted(String),
    #[error("The home is stopping")]
    Stopped,
}

pub struct StaleBatch(pub Vec<Body>);

impl fmt::Debug for StaleBatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StaleBatch")
            .field("len", &self.0.len())
            .finish()
    }
}

impl HomeLog {
    const READ_LIMIT: u32 = 1000;
    /// How many batches may wait for the writer.
    const WRITES: usize = 64;
    /// The longest an append waits between its reads of the log.
    const MAX_READ_WAIT: Duration = Duration::from_secs(30);
    /// How long an append waits for the log to show its records before the
    /// log counts as unavailable. It waits on all the same.
    pub const PATIENCE: Duration = if cfg!(test) {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(30)
    };
    /// How long a session Stop can wait for its target to enter replay.
    pub const UNREAD_STOP_LASTS: Duration = Duration::from_secs(5 * 60);
    /// How often the live log is pinged. A socket that sends nothing for two
    /// pings in a row, as [`Pings`] counts, is dropped for a new one. In
    /// tests, long enough that a busy machine's pauses don't pass for
    /// silence.
    const PING_INTERVAL: Duration = if cfg!(test) {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(30)
    };
    /// Why a home halts, as its user reads it.
    pub const SHORTER_LOG: &str = "lexe.bot's server sent an older copy of \
                                   your chats than the copy it sent before";
    pub const CHANGED_LOG: &str = "lexe.bot's server sent a copy of your \
                                   chats that doesn't match the copy it sent \
                                   before";
    /// Why a home halts on a device's mark. A device that signs out drops
    /// its copy, and signed in again takes the server's, so a start after
    /// that runs on the server's copy.
    pub const SHORTER_THAN_A_DEVICE: &str = "lexe.bot's server sent an older \
                                             copy of your chats than one of \
                                             your devices has. To go on with \
                                             the server's copy, first sign out \
                                             of lexe.bot on each of your \
                                             devices and sign in again";
    pub const DIFFERS_FROM_A_DEVICE: &str = "lexe.bot's server sent a copy of \
                                             your chats that doesn't match the \
                                             copy one of your devices has. To \
                                             go on with the server's copy, \
                                             first sign out of lexe.bot on \
                                             each of your devices and sign in \
                                             again";

    /// The log as `reader` has it, as writer `me`, which signs with
    /// `signer`: as far as a machine's replica holds it, and from the start
    /// on a cloud home. [`Self::catch_up`] reads on from the backend. A home
    /// with a replica halts once it read more than `limits.max_unauthentic`
    /// records that no writer signed, or that don't open, or a log that
    /// would make its replica pass `limits.max_replica_bytes`.
    pub fn new(
        me: WriterId,
        signer: HomeKey,
        key: LogKey,
        account_pk: ed25519::PublicKey,
        backend: Arc<Backend>,
        reader: Reader,
        limits: Limits,
    ) -> Arc<Self> {
        let Limits {
            max_unauthentic,
            max_replica_bytes,
        } = limits;
        let (writes, writer) = mpsc::channel(Self::WRITES);
        let (replica, pairing, chain) = match reader {
            Reader::Machine(replica, pairing) =>
                (Some(replica), Some(pairing), None),
            Reader::Cloud(gate) => (None, None, Some(Chain::new(gate))),
        };
        let (epoch, mark) = replica
            .as_ref()
            .map_or((None, None), |replica| (replica.epoch, replica.mark));
        let log = Self {
            me,
            signer,
            key,
            account_pk,
            backend,
            checked: watch::channel(chain.is_none()).0,
            seen: RwLock::new(Seen::new(account_pk, epoch, mark, chain)),
            asked_stops: Mutex::default(),
            applied: watch::channel(0).0,
            writes,
            decisions: OnceLock::new(),
            writer: Mutex::new(Some(writer)),
            mine: Mutex::new(BTreeMap::new()),
            replica: replica.map(Mutex::new),
            memory: pairing.is_some().then(Mutex::default),
            tidying: AsyncMutex::new(()),
            tool_allows: pairing.is_some().then(Mutex::default),
            levels: pairing.is_some().then(Mutex::default),
            pairing,
            named: watch::channel(BTreeSet::new()).0,
            erased: watch::channel(BTreeSet::new()).0,
            max_unauthentic,
            max_replica_bytes,
            halted: watch::channel(None).0,
            privacy: watch::channel(false).0,
            following: watch::channel(false).0,
            closed: watch::channel(false).0,
            unavailable: watch::channel(Unavailable::default()).0,
        };
        if let Some(replica) = &log.replica {
            let entries = replica.lock().unwrap().take_entries();
            for (seq, kept) in entries {
                match kept {
                    Kept::Record(data) => log.apply(seq, &data, false),
                    Kept::Hash(hash) => log.apply_unauthentic(seq, hash),
                }
            }
        }
        Arc::new(log)
    }

    /// Whether a panic poisoned one of its locks.
    pub(crate) fn is_poisoned(&self) -> bool {
        let replica = self.replica.as_ref().is_some_and(Mutex::is_poisoned);
        self.seen.is_poisoned()
            || self.asked_stops.is_poisoned()
            || self.writer.is_poisoned()
            || self.mine.is_poisoned()
            || replica
    }

    /// Reads the model. `f` must not block.
    pub fn read<T>(&self, f: impl FnOnce(&Model) -> T) -> T {
        f(&self.seen.read().unwrap().model)
    }

    /// Notes a session Stop. Returns whether to interrupt the live lane.
    pub(crate) fn note_stop(
        &self,
        chat: ChatId,
        through: Option<RecordRef>,
    ) -> bool {
        self.read(|model| {
            let target = through.or_else(|| {
                model.open_turn(&chat).next().map(|pending| pending.re)
            });
            let Some(re) = target else { return false };
            let read = re.n < model.next_n(&re.writer);
            if read && !model.open_turn(&chat).any(|turn| turn.re == re) {
                return false;
            }
            let now = TokioInstant::now();
            let deadline = (!read).then(|| now + Self::UNREAD_STOP_LASTS);
            let mut stops = self.asked_stops.lock().unwrap();
            let until =
                stops.entry(chat).or_default().entry(re).or_insert(deadline);
            if until.is_some_and(|at| now >= at) {
                *until = deadline;
            }
            true
        })
    }

    /// Whether a live Stop note keeps the chat busy for model choice.
    pub(crate) fn stop_pending(&self, chat: ChatId) -> bool {
        let now = TokioInstant::now();
        self.asked_stops
            .lock()
            .unwrap()
            .get(&chat)
            .is_some_and(|stops| {
                stops
                    .values()
                    .any(|deadline| deadline.is_none_or(|at| now < at))
            })
    }

    /// Whether the release gate and the backend both allow model choice.
    pub(crate) fn accepts_choices(&self) -> bool {
        self.decisions.get().is_some()
    }

    /// Drops expired notes and notes for read requests outside an open turn.
    /// Clears the unread deadline once a request is read in an open turn.
    fn advance_stops(&self, model: &Model) {
        // A poisoned stop lock is handled by the lane's panic recovery.
        let Ok(mut stops) = self.asked_stops.lock() else {
            return;
        };
        let now = TokioInstant::now();
        stops.retain(|chat, requests| {
            requests.retain(|re, deadline| {
                if deadline.is_some_and(|at| now >= at) {
                    return false;
                }
                if re.n >= model.next_n(&re.writer) {
                    return true;
                }
                *deadline = None;
                model.open_turn(chat).any(|turn| turn.re == *re)
            });
            !requests.is_empty()
        });
    }

    /// The log's epoch, which it reads as it opens.
    pub fn epoch(&self) -> u32 {
        self.read(Model::epoch).expect("An open log read its epoch")
    }

    /// Reads the model, and each chat's latest head move. `f` must not
    /// block.
    pub fn read_moves<T>(
        &self,
        f: impl FnOnce(&Model, &BTreeMap<ChatId, HeadMove>) -> T,
    ) -> T {
        let seen = self.seen.read().unwrap();
        f(&seen.model, &seen.moves)
    }

    /// Reads the model, and each routine's latest change of when it runs.
    /// `f` must not block.
    pub fn read_routines<T>(
        &self,
        f: impl FnOnce(&Model, &BTreeMap<RoutineId, Changed>) -> T,
    ) -> T {
        let seen = self.seen.read().unwrap();
        f(&seen.model, &seen.changed)
    }

    /// The requests that the home withholds and hasn't refused yet, in log
    /// order, each with why it refuses it.
    pub fn withheld(&self) -> Vec<(RecordRef, &'static str)> {
        let seen = self.seen.read().unwrap();
        let home = self.home();
        let withheld = seen.model.withheld(&home);
        withheld.map(|p| (p.re, seen.refusals[&p.re])).collect()
    }

    /// The home's memory as it trusts it, which `model`, read under
    /// [`Self::read`], holds: on a machine home, what the `memory` and
    /// `memory_entry` records for it leave that it wrote or a paired device
    /// signed, and each husk of one, a record that a purge names being read
    /// as its husk; and on the cloud the model's. So a home that ran while
    /// records were erased has the memory that one started after has, if the
    /// same devices were paired as each read the records. Text
    /// that a machine home doesn't trust is never in its memory.
    pub fn memory(&self, model: &Model) -> HomeMemory {
        match &self.memory {
            Some(trusted) => trusted.lock().unwrap().memory.clone(),
            None => model.memory(&self.home()).cloned().unwrap_or_default(),
        }
    }

    /// The latest `tool_allow` for the home's `connector` that it trusts,
    /// which `model`, read under [`Self::read`], holds: on a machine home,
    /// the latest that a paired device signed; on the cloud the model's
    /// latest.
    pub fn tool_allow(
        &self,
        model: &Model,
        connector: ConnectorId,
    ) -> Option<ToolAllow> {
        match &self.tool_allows {
            Some(trusted) => trusted.lock().unwrap().get(&connector).cloned(),
            None => model.tool_allow(self.home(), connector).cloned(),
        }
    }

    /// `chat`'s level as the home trusts it, from a model read under
    /// [`Self::read`]: on a machine home, the least private that the `chat`
    /// records its home signed name, and for a chat with none, which only
    /// husks name, the most private that any of them names; on the cloud the
    /// model's.
    pub fn level(&self, chat: &Chat) -> Option<PrivacyLevel> {
        let Some(trusted) = &self.levels else {
            return chat.level;
        };
        let trusted = trusted.lock().unwrap();
        match trusted.signed.get(&chat.id) {
            Some(signed) => *signed,
            None => trusted.most_private.get(&chat.id).copied(),
        }
    }

    /// Whether the model's memory for a machine home says other than the
    /// one it trusts, which it writes back over it
    /// ([`Self::tidy_memory`]).
    pub fn memory_untrusted(&self) -> bool {
        let trusted = self.memory.as_ref();
        trusted.is_some_and(|trusted| trusted.lock().unwrap().untrusted)
    }

    /// Whether the home's memory, which `model`, read under [`Self::read`],
    /// holds, is to be put in order ([`Self::tidy_memory`]): the model's
    /// says other than the one a machine home trusts, or a line of it
    /// waits.
    pub fn memory_due(&self, model: &Model) -> bool {
        match &self.memory {
            Some(trusted) => {
                let trusted = trusted.lock().unwrap();
                trusted.untrusted || trusted.memory.waits()
            }
            None => model.memory(&self.home()).is_some_and(HomeMemory::waits),
        }
    }

    /// Puts the home's memory in order, an append at a time, until nothing
    /// of it is due ([`Self::memory_due`]).
    ///
    /// While the model's memory says other than the one a machine home
    /// trusts, it writes that one back, so that every device shows what
    /// the home uses: as one `memory` record, which replaces everything,
    /// of its notes, a line each ([`helpers::written_back`]). The notes
    /// then have neither their ids nor their dates.
    ///
    /// That record lands only if the log still ends where the home had
    /// read it to when it made the record ([`Self::append_giving_way`]).
    /// So it replaces nothing that the home hadn't read, and the two say
    /// the same after it. Refused, as by a paired device's change or by a
    /// record of the home's own that was on its way, the home makes it
    /// again from what it has read by then, if the two still differ.
    ///
    /// Then it enters the lines that wait ([`helpers::entering`]): each
    /// becomes the entry that says what the line said, under the line's
    /// id. These go wherever the log ends, as an `add` replaces nothing.
    /// The home reads them as they go to the writer, so it enters no line
    /// of a text that another has replaced, or that it doesn't trust.
    pub async fn tidy_memory(&self) -> Result<(), AppendError> {
        let home = self.home();
        let _tidying = self.tidying.lock().await;
        let mut backoff = Backoff::new();
        while self.read(|model| self.memory_due(model)) {
            if let Some((after, bodies)) = self.read(|m| self.write_back(m)) {
                tracing::info!("Writing back the memory it trusts");
                match self.append_giving_way(after, bodies).await {
                    Ok(_) => (),
                    Err(
                        error @ (AppendError::Refused(_)
                        | AppendError::Displaced),
                    ) => {
                        tracing::debug!("Writing it back again: {error}");
                        // The writer may have sent a record the home
                        // hasn't read. If nothing arrives, retry after
                        // backoff.
                        let mut applied = self.subscribe();
                        tokio::select! {
                            error = self.ended() => return Err(error),
                            _ = applied.wait_for(|seq| *seq > after) => (),
                            () = backoff.wait() => (),
                        }
                    }
                    Err(error) => return Err(error),
                }
                continue;
            }

            let entered = self.append_if(|model| {
                // It may have turned so since the read above.
                if self.memory_untrusted() {
                    return Vec::new();
                }
                helpers::entering(home, model.memory(&home))
            });
            match entered.await {
                // Another entered the line first, or a new text took the
                // old one's place: what is due now, the log says.
                Ok(_) | Err(AppendError::Rejected(Rejection::NoLine)) => (),
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// The end of the log that `model` has read to, and the records that
    /// write back there the memory that a machine home trusts
    /// ([`helpers::written_back`]), if `model`'s says other than it. Called
    /// under [`Self::read`], so that the records are of all that the home
    /// had read to that end.
    fn write_back(&self, model: &Model) -> Option<(u64, Vec<Body>)> {
        let trusted = self.memory.as_ref()?.lock().unwrap();
        trusted.untrusted.then(|| {
            let bodies = helpers::written_back(self.home(), &trusted.memory);
            (model.seq(), bodies)
        })
    }

    /// This home's id.
    fn home(&self) -> HomeId {
        HomeId::from_array(self.me.to_array())
    }

    /// The data of `sealed`, a blob of the log's, once its hash is checked
    /// to be `hash`.
    pub fn open_blob(
        &self,
        hash: &BlobHash,
        sealed: &[u8],
    ) -> Result<Vec<u8>, OpenError> {
        self.key.open_blob(hash, sealed)
    }

    /// `data` sealed as a blob of the log, under its key, if it fits.
    pub fn seal_blob(&self, data: &[u8]) -> Result<SealedBlob, TooLong> {
        self.key.seal_blob(&mut SysRng::new(), data)
    }

    /// The last sequence number applied, which changes as records arrive.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.applied.subscribe()
    }

    /// Why the home halted, if it has.
    pub fn halted(&self) -> Option<String> {
        self.halted.borrow().clone()
    }

    /// Checks the log against the `mark` on a cloud home's computer, under
    /// [`Gate::Disk`]: the log must reach the mark, and hash to it there,
    /// or the home halts. With no mark, the home reads the log anew. Either
    /// way the home runs. Only the first call counts.
    pub fn check(&self, mark: Option<Mark>) {
        let seen = self.seen.read().unwrap();
        let disk = seen.chain.as_ref().filter(|chain| chain.gate == Gate::Disk);
        let Some(chain) = disk else { return };
        if self.is_checked() {
            return;
        }
        if let Some(Mark { seq, hash }) = mark
            && self.halted().is_none()
        {
            let read_to = chain.read.len();
            match chain.through(seq) {
                None => {
                    let detail = format!(
                        "it reads to {read_to}, but the mark is at {seq}"
                    );
                    self.halt(Self::SHORTER_LOG, &detail);
                }
                Some(read) if read != hash => {
                    let detail =
                        format!("its records to {seq} don't hash to the mark");
                    self.halt(Self::CHANGED_LOG, &detail);
                }
                Some(_) => (),
            }
        }
        self.checked.send_replace(true);
    }

    /// Resolves once the log is checked against the home's mark, or fails
    /// once the home stops or halts.
    pub async fn checked(&self) -> Result<(), AppendError> {
        let mut checked = self.checked.subscribe();
        tokio::select! {
            biased;
            error = self.ended() => Err(error),
            _ = checked.wait_for(|checked| *checked) => Ok(()),
        }
    }

    /// Whether the log is checked against the home's mark.
    pub fn is_checked(&self) -> bool {
        *self.checked.borrow()
    }

    /// Takes a device's mark of how far it read the log, or `None` from a
    /// device that holds none of it, which matches any log. A mark that
    /// differs from what the home read halts the home, and one past it
    /// waits until the home reads that far, holding its tools
    /// ([`Self::vouched`]). Under [`Gate::Devices`], one that matches lets
    /// the home write. A machine home ignores it, as any home does a mark of
    /// another epoch.
    pub fn vouch(self: &Arc<Self>, read: Option<SeenMark>) {
        let mut seen = self.seen.write().unwrap();
        let epoch = seen.model.epoch();
        let Some(chain) = &mut seen.chain else { return };
        let (seq, hash) = match read {
            Some(SeenMark { epoch: theirs, .. }) if Some(theirs) != epoch => {
                tracing::debug!("Ignored a device's mark of epoch {theirs}");
                return;
            }
            Some(SeenMark { seq, hash, .. }) => (seq, hash),
            None => (0, Mark::START),
        };
        let behind = !chain.waiting.is_empty();
        match chain.vouch(seq, hash) {
            Some(matches) => self.settle(chain.gate, seq, matches),
            // The first mark to wait starts the reads that reach it.
            None if !behind => {
                tokio::spawn(self.clone().reach());
            }
            None => (),
        }
    }

    /// Halts the home if a device's mark through record `seq` doesn't match
    /// what it read, or lets it write under [`Gate::Devices`] if it does.
    /// The caller holds `seen`'s lock, so that a mark that doesn't match
    /// halts the home before [`Self::vouched`] sees that none waits.
    fn settle(&self, gate: Gate, seq: u64, matches: bool) {
        if !matches {
            let detail =
                format!("its records to {seq} don't hash to a device's mark");
            self.halt(Self::DIFFERS_FROM_A_DEVICE, &detail);
        } else if gate == Gate::Devices {
            self.checked.send_replace(true);
        }
    }

    /// Resolves once no device's mark waits past what the home read, or
    /// fails once the home stops or halts.
    pub async fn vouched(&self) -> Result<(), AppendError> {
        let mut applied = self.subscribe();
        while self.is_behind() {
            tokio::select! {
                error = self.ended() => return Err(error),
                changed = applied.changed() =>
                    changed.expect("The log holds the sender"),
            }
        }
        // A mark that doesn't match halts the home before it stops waiting.
        match self.halted() {
            Some(why) => Err(AppendError::Halted(why)),
            None => Ok(()),
        }
    }

    fn is_behind(&self) -> bool {
        self.seen.read().unwrap().is_behind()
    }

    /// The position and requested model of a lone, current choice.
    /// This grants no permission. Check the route, listing and history
    /// separately and require the same log position at append.
    pub(crate) async fn idle_choice_request(
        &self,
        chat: ChatId,
        re: RecordRef,
    ) -> Result<Option<(u64, ModelId)>, BackendError> {
        if !self.is_checked()
            || *self.closed.borrow()
            || self.halted().is_some()
        {
            return Ok(None);
        }
        self.catch_up().await?;

        let Ok(seen) = self.checked_view() else {
            return Ok(None);
        };
        let model = &seen.model;
        let intent = self.idle_choice_candidate(model, chat, re);
        Ok(intent.map(|intent| (model.seq(), intent.target.model().clone())))
    }

    /// The original intent while it is the idle lane's only request.
    fn idle_choice_candidate<'a>(
        &self,
        model: &'a Model,
        chat: ChatId,
        re: RecordRef,
    ) -> Option<&'a ModelSelection> {
        if self.stop_pending(chat) {
            return None;
        }
        let intent = model.selection_candidate(&re)?;
        let id = intent.target.model();
        if id.0.is_empty() || id.0.contains(char::is_whitespace) {
            return None;
        }

        let home = self.home();
        let owner = model.home(&home)?;
        let kind = match self.pairing {
            Some(_) => HomeKind::Machine,
            None => HomeKind::Cloud,
        };
        if *owner.home_kind != kind || owner.pk != *self.signer.public_key() {
            return None;
        }

        // An ack can clear a busy turn without changing any of the
        // selection's references. Require the request itself to be last.
        let mut requests = model
            .pending(&home)
            .chain(model.withheld(&home))
            .filter(|p| p.chat == Some(chat));
        let pending = requests.next()?;
        if pending.re != re
            || pending.seq != model.seq()
            || pending.user_node.is_some()
            || requests.next().is_some()
        {
            return None;
        }

        if let Some(head) = model.chat(&chat)?.head
            && matches!(
                model.node(&head)?.node.payload,
                Payload::ToolCall { .. }
                    | Payload::Approval { .. }
                    | Payload::Unknown
            )
        {
            return None;
        }
        Some(intent)
    }

    /// Queue evidence for an idle lane. None means no handoff. A revision
    /// identifies this applied pair only and grants no permission to send.
    /// The writer owns the request through replay even if the waiter
    /// leaves. Only [`Self::write_choices`] excludes competing answers.
    pub(crate) async fn model_choice(
        &self,
        tap: &Arc<Tap>,
        chat: ChatId,
        re: RecordRef,
    ) -> Result<Option<RecordRef>, AppendError> {
        let Some((after, id)) = self.idle_choice_request(chat, re).await?
        else {
            return Ok(None);
        };
        let (choice, change) = {
            let seen = self.checked_view()?;
            let model = &seen.model;
            if model.seq() != after {
                return Ok(None);
            }
            let Some(intent) = self.idle_choice_candidate(model, chat, re)
            else {
                return Ok(None);
            };
            let Some(level) = tap
                .selection_level(model, &intent.target)
                .map_err(AppendError::ChoiceRefused)?
            else {
                return Ok(None);
            };
            let Some(change) = self.choice_chat(model, chat, id, level) else {
                return Ok(None);
            };
            let choice = ModelChoice {
                tap: tap.clone(),
                epoch: model.epoch().expect("Checked log"),
                chat,
                re,
                intent: intent.clone(),
            };
            (Arc::new(choice), change)
        };
        let ack = Body::Ack {
            re,
            outcome: Outcome::Done,
            cut: false,
        };
        let written = self
            .append_at(after, vec![change, ack], Some(choice))
            .await?;
        let [revision, _] = written.as_slice() else {
            return Err(AppendError::Refused("Incomplete pair".to_owned()));
        };
        // Replay checked the exact pair and the request its Ack ended.
        Ok(Some(*revision))
    }

    /// Writes the exact model and preserves the rest of the chat's metadata.
    /// Raises the recorded level to the non-TEE route's if it is less private.
    fn choice_chat(
        &self,
        model: &Model,
        chat: ChatId,
        id: ModelId,
        route: PrivacyLevel,
    ) -> Option<Body> {
        let chat = model.chat(&chat)?;
        let mut level = self.choice_level(model, chat)?;
        if route != PrivacyLevel::Tee {
            level = level.max(Some(route));
        }
        Some(Body::Chat {
            chat: chat.id,
            home: chat.home,
            title: chat.title.clone(),
            model: Some(id),
            effort: chat.effort.clone(),
            level,
            re: None,
        })
    }

    /// Checks every parent, including a fork's inherited history, and
    /// returns the exposure the chat already carries.
    fn choice_level(
        &self,
        model: &Model,
        chat: &Chat,
    ) -> Option<Option<PrivacyLevel>> {
        let trusted = self.level(chat);
        let mut level = trusted.or_else(|| {
            (self.pairing.is_some() && !chat.nodes.is_empty())
                .then_some(PrivacyLevel::Unchecked)
        });
        // As in plan::level_so_far, a machine may have sent legacy
        // history unchecked. Account for an ancestor's own home too.
        let mut source = chat.id;
        let mut next = chat.head;
        while let Some(parent) = next {
            let node = &model.node(&parent)?.node;
            if !known_history(&node.payload) {
                return None;
            }
            if node.chat != source {
                source = node.chat;
                model.selection_context(&source)?;
                let from = model.chat(&source)?;
                let legacy = match *model.home(&from.home)?.home_kind {
                    HomeKind::Machine => true,
                    HomeKind::Cloud => self.pairing.is_some(),
                    HomeKind::Unknown => return None,
                };
                level = level.max(
                    self.level(from)
                        .or(legacy.then_some(PrivacyLevel::Unchecked)),
                );
            }
            next = node.parent;
        }
        // Do not relax an explicit guard to reconcile a suspect fork.
        if trusted.is_some() && level > trusted {
            return None;
        }
        Some(level)
    }

    /// Has a cloud home take relocks ([`Relocks`]), which a home that doesn't
    /// enforce the account's lock ignores. Called before the home reads any
    /// record, as each `privacy` record may settle one. Gives the [`Lock`],
    /// unless the home has no computer, and so no mark to check.
    pub fn take_relocks(self: &Arc<Self>) -> Option<Lock> {
        let mut seen = self.seen.write().unwrap();
        debug_assert!(seen.last.is_none());
        let gate = seen.chain.as_ref().map(|chain| chain.gate);
        debug_assert!(gate.is_some());
        seen.relocks = Some(Relocks::default());
        (gate == Some(Gate::Disk)).then(|| Lock::new(self.clone()))
    }

    fn takes_relocks(&self) -> bool {
        self.seen.read().unwrap().relocks.is_some()
    }

    /// Takes a device's `relock`, if the home takes them.
    pub fn relock(&self, relock: Relock) {
        self.change_relocks(|relocks, model| {
            relocks.take(relock, &self.account_pk, model)
        });
    }

    /// Takes the relocks that the home `kept` on its computer; `None` if
    /// they don't read.
    pub fn take_kept_relocks(&self, kept: Option<Vec<Relock>>) {
        self.change_relocks(|relocks, model| {
            relocks.take_kept(kept, &self.account_pk, model);
            true
        });
    }

    fn change_relocks(
        &self,
        change: impl FnOnce(&mut Relocks, &Model) -> bool,
    ) {
        let mut seen = self.seen.write().unwrap();
        let Seen { model, relocks, .. } = &mut *seen;
        let Some(relocks) = relocks else { return };
        if change(relocks, model) {
            self.privacy.send_replace(relocks.locks());
        }
    }

    /// Whether the home may replace the relocks that its computer keeps,
    /// which it may not while it acts as locked for want of them.
    pub fn replaces_kept_relocks(&self) -> bool {
        let seen = self.seen.read().unwrap();
        let relocks = seen.relocks.as_ref();
        relocks.is_some_and(|relocks| relocks.kept() == KeptRelocks::Read)
    }

    /// The relocks that wait, and the privacy edit the home acts on: the
    /// last of those to arrive, or else the last effective edit in the log.
    pub fn relocks(&self) -> (Vec<Relock>, Option<RecordRef>) {
        let seen = self.seen.read().unwrap();
        let relocks = seen.relocks.as_ref();
        let waiting = relocks.map(Relocks::waiting).unwrap_or_default();
        let revision = seen.model.privacy().revision;
        let edit = relocks
            .and_then(Relocks::last)
            .or_else(|| revision.map(|revision| revision.record));
        (waiting, edit)
    }

    /// Whether a relock has the home act as locked, whatever its log says.
    /// May be called within [`Self::read`].
    pub fn is_relocked(&self) -> bool {
        *self.privacy.borrow()
    }

    /// Changes as [`Self::relocks`] may.
    pub fn subscribe_privacy(&self) -> watch::Receiver<bool> {
        self.privacy.subscribe()
    }

    /// The furthest record that a device's mark waits for, or 0.
    fn furthest_mark(&self) -> u64 {
        let seen = self.seen.read().unwrap();
        let waiting = seen.chain.as_ref().map(|chain| &chain.waiting);
        waiting
            .and_then(BTreeMap::last_key_value)
            .map_or(0, |(seq, _)| *seq)
    }

    /// How far a cloud home read the log, to mark on its computer: `None`
    /// on a machine, before the check, once halted, or before any record.
    pub fn mark(&self) -> Option<Mark> {
        if !self.is_checked() || self.halted().is_some() {
            return None;
        }
        let seen = self.seen.read().unwrap();
        let (seq, _) = seen.last?;
        let hash = seen.chain.as_ref()?.last();
        Some(Mark { seq, hash })
    }

    /// Ends every wait for the log, as the home stops.
    pub fn close(&self) {
        self.closed.send_replace(true);
    }

    /// Why the log is unavailable now, if it is.
    pub fn unavailable(&self) -> Option<String> {
        let Unavailable { stuck, broken } = self.unavailable.borrow().clone();
        let patience = Self::PATIENCE;
        broken.or_else(|| {
            (stuck > 0).then(|| {
                format!("{stuck} waits for the log ran over {patience:?}")
            })
        })
    }

    /// Changes as [`Self::unavailable`] may.
    pub fn subscribe_unavailable(&self) -> watch::Receiver<Unavailable> {
        self.unavailable.subscribe()
    }

    /// Notes why the backend's log doesn't read as a log, or that it does
    /// again.
    fn note_broken(&self, broken: Option<String>) {
        self.unavailable.send_if_modified(|unavailable| {
            let changed = unavailable.broken != broken;
            unavailable.broken = broken;
            changed
        });
    }

    /// Resolves once the home halts.
    pub async fn halts(&self) {
        let mut halted = self.halted.subscribe();
        let _ = halted.wait_for(Option::is_some).await;
    }

    /// Halts the home for `why`, which its user reads, and `detail`, which
    /// only its own log says: it runs nothing more.
    fn halt(&self, why: &str, detail: &str) {
        tracing::error!(
            "Halted: {why}: {detail}. A client can start the home over."
        );
        self.halted.send_if_modified(|halted| {
            let first = halted.is_none();
            halted.get_or_insert_with(|| why.to_owned());
            first
        });
    }

    /// Appends `bodies` as this home's records, in order, and returns their
    /// names once the model took them. The writer sends them.
    pub async fn append(
        &self,
        bodies: Vec<Body>,
    ) -> Result<Vec<RecordRef>, AppendError> {
        self.append_batch(bodies, None).await
    }

    /// Appends one turn's Stopped acks and returns the requests they ended.
    pub(crate) async fn append_stopped(
        &self,
        requests: &[RecordRef],
    ) -> Result<Vec<RecordRef>, AppendError> {
        let bodies = requests.iter().map(|&re| Body::Ack {
            re,
            outcome: Outcome::Stopped,
            cut: false,
        });
        let Some(queued) = self.enqueue(bodies.collect(), None).await? else {
            return Ok(Vec::new());
        };
        let (_, applied) = self.take_batch(queued).await?;
        Ok(requests
            .iter()
            .copied()
            .zip(applied)
            .filter_map(|(re, ack)| ack.outcome.ok().flatten().map(|_| re))
            .collect())
    }

    /// Appends one batch only if the log still ends at `after`.
    /// A refusal requires a new decision on the current log.
    async fn append_at(
        &self,
        after: u64,
        bodies: Vec<Body>,
        choice: Option<Arc<ModelChoice>>,
    ) -> Result<Vec<RecordRef>, AppendError> {
        let at = AppendAt {
            choice,
            ..AppendAt::position(after)
        };
        self.append_guarded(bodies, at).await
    }

    /// Appends one batch only if the log still ends at `after`, as
    /// [`Self::append_at`] does, but refuses it where a send of it can't be
    /// resolved, so that the writer goes on. That send can still land while
    /// the log ends at `after`. The writer's next batch has the same record
    /// numbers, so if the send lands before it, the model rejects that
    /// batch's records under those numbers, as after an ordinary send that
    /// failed and was then refused for good.
    async fn append_giving_way(
        &self,
        after: u64,
        bodies: Vec<Body>,
    ) -> Result<Vec<RecordRef>, AppendError> {
        let at = AppendAt {
            gives_way: true,
            ..AppendAt::position(after)
        };
        self.append_guarded(bodies, at).await
    }

    /// Appends one batch under `at`'s condition.
    async fn append_guarded(
        &self,
        bodies: Vec<Body>,
        at: AppendAt,
    ) -> Result<Vec<RecordRef>, AppendError> {
        // A choice already checked when formed and carries queue evidence.
        if at.choice.is_none() {
            self.check_position(at.after)?;
        }
        tokio::select! {
            biased;
            error = self.ended() => Err(error),
            result = self.append_batch(bodies, Some(at)) => result,
        }
    }

    async fn append_batch(
        &self,
        bodies: Vec<Body>,
        at: Option<AppendAt>,
    ) -> Result<Vec<RecordRef>, AppendError> {
        match self.enqueue(bodies, at).await? {
            Some(queued) => self.taken(queued).await,
            None => Ok(Vec::new()),
        }
    }

    fn check_position(&self, after: u64) -> Result<u64, AppendError> {
        let seen = self.checked_view()?;
        match seen.model.seq().cmp(&after) {
            Ordering::Greater => Err(AppendError::Displaced),
            Ordering::Less => Err(AppendError::Refused("Log moved".to_owned())),
            Ordering::Equal => Ok(seen.model.next_n(&self.me)),
        }
    }

    fn checked_view(&self) -> Result<RwLockReadGuard<'_, Seen>, AppendError> {
        let seen = self.seen.read().unwrap();
        if *self.closed.borrow() {
            return Err(AppendError::Stopped);
        }
        if let Some(why) = self.halted() {
            return Err(AppendError::Halted(why));
        }
        if !self.is_checked()
            || seen.model.epoch().is_none()
            || seen.is_behind()
            || self.unavailable().is_some()
        {
            return Err(AppendError::Refused("Log unavailable".to_owned()));
        }
        Ok(seen)
    }

    /// Appends the bodies `f` makes of the model, as [`Self::append`] does.
    /// The model can't change between `f`'s read and their handing to the
    /// writer, so what the home writes in answer to a record that shows
    /// after the read follows them. `f` must not block.
    pub async fn append_if(
        &self,
        f: impl FnOnce(&Model) -> Vec<Body>,
    ) -> Result<Vec<RecordRef>, AppendError> {
        let permit = self
            .writes
            .reserve()
            .await
            .map_err(|_| AppendError::Stopped)?;
        let queued = {
            let seen = self.seen.read().unwrap();
            let bodies = f(&seen.model);
            if bodies.is_empty() {
                return Ok(Vec::new());
            }
            let (batch, queued) =
                self.batch(bodies, None, Some(&seen.model)).awaited();
            permit.send(batch);
            queued
        };
        self.taken(queued).await
    }

    /// Hands `bodies` to the writer as [`Self::append`] does, and returns
    /// its wait for the model to take them, to await later.
    pub async fn queue(
        self: &Arc<Self>,
        bodies: Vec<Body>,
    ) -> Result<Append, AppendError> {
        let queued = self.enqueue(bodies, None).await?;
        let log = self.clone();
        Ok(Box::pin(async move {
            match queued {
                Some(queued) => log.taken(queued).await,
                None => Ok(Vec::new()),
            }
        }))
    }

    /// Capture before waiting for queue space. [`Self::append_if`]
    /// already holds the model lock when it hands over the batch.
    fn batch(
        &self,
        bodies: Vec<Body>,
        at: Option<AppendAt>,
        model: Option<&Model>,
    ) -> Batch {
        let selections = self.decisions.get().and_then(|_| {
            if !bodies.iter().any(|b| matches!(b, Body::Ack { .. })) {
                return Some(Vec::new());
            }
            let capture = |model: &Model| {
                SelectionAck::capture(model, self.home(), &bodies, at.as_ref())
            };
            match model {
                Some(model) => capture(model),
                None => self.read(capture),
            }
        });
        Batch {
            at,
            bodies,
            selections,
            awaited: Weak::new(),
            sent: None,
        }
    }

    /// Hands `bodies` to the writer, if there are any, for
    /// [`Self::taken`] to wait on.
    async fn enqueue(
        &self,
        bodies: Vec<Body>,
        at: Option<AppendAt>,
    ) -> Result<Option<Queued>, AppendError> {
        if bodies.is_empty() {
            return Ok(None);
        }
        let (batch, queued) = self.batch(bodies, at, None).awaited();
        self.writes
            .send(batch)
            .await
            .map_err(|_| AppendError::Stopped)?;
        Ok(Some(queued))
    }

    /// The names of a batch's records, once the model took them.
    async fn taken(
        &self,
        queued: Queued,
    ) -> Result<Vec<RecordRef>, AppendError> {
        let (ns, _) = self.take_batch(queued).await?;
        Ok(ns.map(|n| RecordRef { writer: self.me, n }).collect())
    }

    /// Waits for replay to accept each sealed record and returns its outcome.
    async fn take_batch(
        &self,
        queued: Queued,
    ) -> Result<(Range<u64>, Vec<Applied>), AppendError> {
        let Queued { awaited, taken } = queued;
        let (ns, hashes) = taken.await.map_err(|_| AppendError::Stopped)??;

        // The model must take each, and not another record with its `n`. One
        // that a device erased before the home read it back shows as its
        // husk, which carries its hash.
        let outcomes = self.outcomes(&awaited, ns.clone()).await?;
        for (hash, applied) in hashes.iter().zip(&outcomes) {
            applied.check(hash)?;
        }
        Ok((ns, outcomes))
    }

    /// How many of this home's records on their way have an entry for their
    /// waiter.
    #[cfg(test)]
    pub fn awaited(&self) -> usize {
        self.mine.lock().unwrap().len()
    }

    /// Hands `bodies` to the writer, to append as this home's records after
    /// those before them, waiting for nothing more: the log takes them or
    /// not, if they ever show.
    pub async fn hand(&self, bodies: Vec<Body>) -> Result<(), AppendError> {
        if bodies.is_empty() {
            return Ok(());
        }
        self.writes
            .send(self.batch(bodies, None, None))
            .await
            .map_err(|_| AppendError::Stopped)
    }

    /// Hands `bodies` to the writer as [`Self::hand`] does, if its line has
    /// room, so that it never waits. Whether the writer took them: a full
    /// line, or a writer that stopped, loses them.
    pub fn try_hand(&self, bodies: Vec<Body>) -> bool {
        bodies.is_empty()
            || self.writes.try_send(self.batch(bodies, None, None)).is_ok()
    }

    /// How many batches wait in the writer's line.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        Self::WRITES - self.writes.capacity()
    }

    /// The writer: sends the records handed to it, in order, from when the
    /// log is checked for as long as the home runs. It alone counts this
    /// home's records. Run once. When the home stops or halts, it says what
    /// it leaves unsent: the next start writes it again from the log, as
    /// after a kill.
    pub async fn write(self: Arc<Self>) {
        self.write_batches(None).await;
    }

    /// Opt in before starting producers, at the same point as
    /// [`Self::write_after_restart`]. A refusal can follow later records,
    /// so any unanswered selection for this home can have a batch in
    /// flight at the startup position.
    pub(crate) fn write_choices(self: Arc<Self>) -> impl Future<Output = ()> {
        self.decisions.set(()).expect("One writer");
        self.write_after_restart()
    }

    /// Construct this writer after the startup read, before spawning the
    /// live reader. Capture the end now, even if a device must still
    /// vouch for it before the writer can run.
    ///
    /// A successful choice can land only immediately after its request.
    /// Pairing can change, so include withheld requests. Another restart
    /// at this prefix must guard the same position even if the interrupted
    /// recovery batch was unrelated to the selection.
    pub(crate) fn write_after_restart(
        self: Arc<Self>,
    ) -> impl Future<Output = ()> {
        let home = self.home();
        let guard_refusals = self.decisions.get().is_some();
        let recovery = self.read(|model| {
            let mut pending = model.pending(&home).chain(model.withheld(&home));
            let last = model.seq();
            pending
                .any(|p| {
                    (guard_refusals || p.seq == last)
                        && matches!(p.request, Request::SelectModel { .. })
                })
                .then_some(last)
        });
        self.write_batches(recovery)
    }

    async fn write_batches(self: Arc<Self>, mut recovery: Option<u64>) {
        let mut writes = self.writer.lock().unwrap().take().expect("Once");
        if self.checked().await.is_err() {
            return self.leave_unsent(&mut writes, &[]);
        }
        let mut next_n = 0;
        loop {
            let Batch {
                at,
                bodies,
                selections,
                awaited,
                sent,
            } = tokio::select! {
                batch = writes.recv() => match batch {
                    Some(batch) => batch,
                    None => return,
                },
                _ = self.ended() => return self.leave_unsent(&mut writes, &[]),
            };
            // An Ack queued before opt-in has no request identity either.
            let unidentified = self.decisions.get().is_some()
                && selections.is_none()
                && bodies.iter().any(|b| matches!(b, Body::Ack { .. }));
            let selections = selections.as_deref().unwrap_or_default();
            // The log may hold records of this home that the writer didn't
            // count, as before a restart, or after a refusal.
            next_n = next_n.max(self.read(|model| model.next_n(&self.me)));
            let kinds = bodies.iter().map(helpers::kind).collect::<Vec<_>>();
            let guarded = at.or_else(|| recovery.map(AppendAt::position));
            let ordinary = guarded.is_none() && selections.is_empty();
            let required = match &guarded {
                Some(at) if at.choice.is_some() =>
                    Some("Could not confirm the model choice"),
                _ if recovery.is_some() =>
                    Some("Could not confirm the first write after restart"),
                _ if !selections.is_empty() =>
                    Some("Could not confirm the selection refusal"),
                _ => None,
            };
            let result = match &guarded {
                _ if unidentified =>
                    Err(AppendError::Stale(StaleBatch(bodies))),
                Some(at)
                    if let Some(start) = recovery
                        && start != at.after =>
                    self.read_displacement(start).await,
                _ if ordinary =>
                    self.write_one(next_n, bodies, awaited, None).await,
                _ =>
                    self.write_guarded(
                        guarded.as_ref(),
                        next_n,
                        bodies,
                        awaited,
                        selections,
                    )
                    .await,
            };
            if let Err(AppendError::Stale(batch)) = &result {
                let len = batch.0.len();
                let lost = sent.is_none_or(|sent| sent.send(result).is_err());
                if lost && len > 1 {
                    tracing::warn!("Replan {len} unsent records");
                }
                continue;
            }
            let choice = !selections.is_empty()
                && guarded.as_ref().is_some_and(|at| at.choice.is_some());
            // A local veto can leave an earlier startup POST in flight.
            if choice
                && matches!(
                    result,
                    Err(AppendError::Backend(BackendError::NotSent))
                )
            {
                if let Some(sent) = sent {
                    let _ = sent.send(result);
                }
                continue;
            }
            recovery = None;
            let ended = match (&result, required) {
                (Err(AppendError::Displaced), _) => false,
                (Err(error), Some(why)) => {
                    // Some records may have applied. Rebuild later work
                    // from the log on a fresh start.
                    if !*self.closed.borrow() && self.halted().is_none() {
                        self.halt(why, &error.to_string());
                    }
                    true
                }
                (Err(AppendError::Stopped | AppendError::Halted(_)), None) =>
                    true,
                _ => false,
            };
            // An ordinary send reserves its range even before replay.
            // After a guarded send the next iteration uses the model's
            // count, including any numbers a competitor took. Unresolved
            // delivery stops this writer even if the caller left, unless
            // the batch gives way.
            if ordinary && let Ok((ns, _)) = &result {
                next_n = ns.end;
            }
            if let Some(sent) = sent {
                let _ = sent.send(result);
            }
            if ended {
                let unsent = if required.is_some() {
                    let batch = kinds.join(", ");
                    tracing::warn!("Unconfirmed guarded batch: {batch}");
                    &[]
                } else {
                    kinds.as_slice()
                };
                return self.leave_unsent(&mut writes, unsent);
            }
        }
    }

    /// Keep the evidence ourselves, including for a handoff with no
    /// waiter. After a restart the whole first batch must win.
    async fn write_guarded(
        &self,
        at: Option<&AppendAt>,
        first_n: u64,
        bodies: Vec<Body>,
        awaited: Weak<Awaited>,
        selections: &[SelectionAck],
    ) -> Written {
        // Wait before write_one rechecks the position and listing. Keep
        // refills out through retries, readback and exact confirmation.
        // This cannot fence a remote change or a POST that outlives us.
        let choice = at.and_then(|at| at.choice.as_deref());
        let _refills = match choice {
            Some(choice) => tokio::select! {
                biased;
                error = self.ended() => return Err(error),
                guard = choice.tap.hold_refills() => Some(guard),
            },
            None => None,
        };
        let refusal;
        let at = if selections.is_empty() {
            at.expect("Guarded batch")
        } else {
            let Some(end) =
                self.decision_end(first_n, at, &bodies, selections).await?
            else {
                return Err(AppendError::Stale(StaleBatch(bodies)));
            };
            // Pin a plain refusal to the end we checked. Keep any
            // original choice or recovery position through all retries.
            refusal = AppendAt::position(end);
            at.unwrap_or(&refusal)
        };
        let awaited = awaited.upgrade().unwrap_or_default();
        let (ns, hashes) = self
            .write_one(first_n, bodies, Arc::downgrade(&awaited), Some(at))
            .await?;
        // A competitor can take just one position or the same numbers
        // elsewhere. Never wait for missing outcomes here.
        {
            let applied = awaited.0.lock().unwrap();
            // A checked read reached the contested position. If another
            // record won it, the conditional batch cannot land later.
            if !applied.get(&first_n).is_some_and(|entry| {
                entry.seq == at.after + 1 && entry.hash == hashes[0]
            }) {
                return Err(AppendError::Displaced);
            }
            for ((n, hash), seq) in ns.clone().zip(&hashes).zip(at.after + 1..)
            {
                let entry = applied
                    .get(&n)
                    .filter(|entry| entry.seq == seq)
                    .ok_or_else(|| {
                        AppendError::Refused("Log moved".to_owned())
                    })?;
                entry.check(hash)?;
            }
            for ack in selections {
                let n = first_n + ack.index as u64;
                if applied[&n].outcome != Ok(Some(ack.seq)) {
                    return Err(AppendError::Refused(
                        "Unanswered selection".to_owned(),
                    ));
                }
            }
        }
        if choice.is_none()
            && !selections.is_empty()
            && self.checked_view()?.model.next_n(&self.me) != ns.end
        {
            return Err(AppendError::Refused(
                "Unexpected writer count".to_owned(),
            ));
        }
        Ok((ns, hashes))
    }

    /// An ordinary POST ahead of us can still be missing from the local
    /// view. Even a live update can stop halfway through a batch. Require
    /// a full read before writing, but a checked prefix can rule work out.
    async fn decision_end(
        &self,
        first_n: u64,
        at: Option<&AppendAt>,
        bodies: &[Body],
        selections: &[SelectionAck],
    ) -> Result<Option<u64>, AppendError> {
        let mut read = None;
        loop {
            {
                let seen = self.checked_view()?;
                let model = &seen.model;
                let current =
                    SelectionAck::capture(model, self.home(), bodies, at);
                let current_choice = at.is_none_or(|at| {
                    at.choice.as_ref().is_none_or(|choice| {
                        choice.current_at(self, model, at.after)
                    })
                });
                if current.as_deref() != Some(selections) || !current_choice {
                    return Ok(None);
                }
                let end = model.seq();
                if read == Some(end) {
                    if model.next_n(&self.me) != first_n
                        || at.is_some_and(|at| at.after != end)
                    {
                        return Err(AppendError::Displaced);
                    }
                    return Ok(Some(end));
                }
            }
            read = Some(tokio::select! {
                biased;
                error = self.ended() => return Err(error),
                result = self.read_end() => result?,
            });
        }
    }

    /// Ends queued waits and reports the unsent records, including
    /// `kinds` if the caller counts the current batch as unsent.
    fn leave_unsent(
        &self,
        writes: &mut mpsc::Receiver<Batch>,
        kinds: &[&'static str],
    ) {
        let mut left = kinds.to_vec();
        while let Ok(Batch { bodies, sent, .. }) = writes.try_recv() {
            left.extend(bodies.iter().map(helpers::kind));
            if let Some(sent) = sent {
                let _ = sent.send(Err(AppendError::Stopped));
            }
        }
        writes.close();
        if !left.is_empty() {
            let left = left.join(", ");
            tracing::warn!("Left unsent as the home stopped: {left}");
        }
    }

    /// Resolves once the home stops or halts, with the error that says so.
    pub async fn ended(&self) -> AppendError {
        let mut closed = self.closed.subscribe();
        let mut halted = self.halted.subscribe();
        tokio::select! {
            _ = closed.wait_for(|closed| *closed) => AppendError::Stopped,
            _ = halted.wait_for(Option::is_some) =>
                AppendError::Halted(self.halted().unwrap_or_default()),
        }
    }

    /// Reads through the winner before releasing a guard we never sent.
    async fn read_displacement(&self, after: u64) -> Written {
        let read = async {
            let mut backoff = Backoff::new();
            loop {
                match self.read_end().await {
                    Err(error) if error.is_transient() => backoff.wait().await,
                    result => return result,
                }
            }
        };
        let end = tokio::select! {
            biased;
            error = self.ended() => return Err(error),
            result = read => result?,
        };
        if let Some(why) = self.halted() {
            return Err(AppendError::Halted(why));
        }
        if end > after {
            return Err(AppendError::Displaced);
        }
        Err(AppendError::Refused("Log moved".to_owned()))
    }

    /// Seals and sends one batch and returns its numbers and hashes.
    async fn write_one(
        &self,
        first_n: u64,
        bodies: Vec<Body>,
        awaited: Weak<Awaited>,
        at: Option<&AppendAt>,
    ) -> Written {
        if let Some(why) = self.halted() {
            return Err(AppendError::Halted(why));
        }
        let end =
            first_n.checked_add(bodies.len() as u64).ok_or_else(|| {
                AppendError::Refused("No writer numbers left".to_owned())
            })?;
        let ns = first_n..end;
        let sealed = self.seal(first_n, bodies)?;
        {
            let mut mine = self.mine.lock().unwrap();
            mine.retain(|_, waiter| waiter.strong_count() > 0);
            if awaited.strong_count() > 0 {
                mine.extend(ns.clone().map(|n| (n, awaited.clone())));
            }
        }
        // A home's record is no husk, so its entry's hash is its
        // ciphertext's.
        let hashes = sealed
            .iter()
            .map(|record| sha256::digest(&record.0).to_array())
            .collect::<Vec<_>>();
        if let Some(at) = at {
            let after = at.after;
            let epoch = self.epoch();
            let choice = at.choice.as_deref();
            // An earlier ordinary batch can be sent but still unread.
            if let Some(choice) = choice {
                let ready = self.checked_view().is_ok_and(|seen| {
                    let model = &seen.model;
                    model.next_n(&self.me) == first_n
                        && choice.current_at(self, model, after)
                });
                if !ready {
                    return Err(BackendError::NotSent.into());
                }
            } else {
                match self.check_position(after) {
                    Err(AppendError::Displaced) =>
                        return self.read_displacement(after).await,
                    Ok(n) if n != first_n =>
                        return Err(AppendError::Displaced),
                    Ok(_) => (),
                    Err(error) => return Err(error),
                }
            }
            let request = AppendIfRequest {
                epoch,
                after,
                records: sealed,
            };
            tokio::select! {
                biased;
                error = self.ended() => return Err(error),
                result = self.send_at(&request, at.choice.as_deref()) =>
                    result.map_err(|error| match error {
                        AppendError::Stopped if at.gives_way =>
                            AppendError::Refused("Unresolved".to_owned()),
                        error => error,
                    })?,
            }
        } else {
            self.send(sealed, &ns).await?;
        }
        Ok((ns, hashes))
    }

    /// `bodies` as this home's records from `first_n`, sealed.
    fn seal(
        &self,
        first_n: u64,
        bodies: Vec<Body>,
    ) -> Result<Vec<SealedRecord>, TooLong> {
        let mut rng = SysRng::new();
        let at = time::now_ms();
        let epoch = self.epoch();
        (first_n..)
            .zip(bodies)
            .map(|(n, body)| {
                let record = Record {
                    v: Record::VERSION,
                    epoch,
                    writer: self.me,
                    n,
                    at,
                    body,
                    device: None,
                };
                let signer = self.signer.key_pair();
                self.key
                    .seal_record(&mut rng, signer, &record)
                    .map(SealedRecord)
            })
            .collect()
    }

    /// What became of this home's records `ns`, once the model has them, as
    /// [`Self::read_until`] waits.
    async fn outcomes(
        &self,
        awaited: &Awaited,
        ns: Range<u64>,
    ) -> Result<Vec<Applied>, AppendError> {
        let taken = || {
            let mut outcomes = awaited.0.lock().unwrap();
            if !ns.clone().all(|n| outcomes.contains_key(&n)) {
                return None;
            }
            let outcomes =
                ns.clone().map(|n| outcomes.remove(&n).expect("Has"));
            Some(outcomes.collect::<Vec<_>>())
        };
        let stuck = || tracing::warn!("Records {ns:?} wait for the log");
        self.read_until(taken, stuck).await
    }

    /// Reads the log until the home has read as far as every device's mark,
    /// as [`Self::read_until`] does.
    async fn reach(self: Arc<Self>) {
        let reached = || (!self.is_behind()).then_some(());
        let stuck = || tracing::warn!("A device's mark waits for the log");
        let _ = self.read_until(reached, stuck).await;
    }

    /// What `done` returns once it returns something, however long that
    /// takes, unless the home stops or halts first. It reads the log itself
    /// with backoff, so as not to depend on the live log alone, and past
    /// [`Self::PATIENCE`] counts as stuck, which `stuck` says.
    async fn read_until<T>(
        &self,
        mut done: impl FnMut() -> Option<T>,
        stuck: impl Fn(),
    ) -> Result<T, AppendError> {
        let mut applied = self.subscribe();
        let start = tokio::time::Instant::now();
        let mut counted = None;
        let mut wait = Duration::from_millis(250);
        let mut read_at = start + wait;
        loop {
            if let Some(done) = done() {
                return Ok(done);
            }
            tokio::select! {
                error = self.ended() => return Err(error),
                changed = applied.changed() =>
                    changed.expect("The log holds the sender"),
                () = tokio::time::sleep_until(read_at) => {
                    if let Err(error) = self.catch_up().await {
                        tracing::debug!("Failed to read the log: {error}");
                    }
                    wait = (wait * 2).min(Self::MAX_READ_WAIT);
                    read_at = tokio::time::Instant::now() + wait;
                }
                () = tokio::time::sleep_until(start + Self::PATIENCE),
                    if counted.is_none() =>
                {
                    stuck();
                    counted = Some(Stuck::new(&self.unavailable));
                }
            }
        }
    }

    /// Sends records `ns`, retrying while the backend is unreachable, until
    /// the backend took them or the log shows they landed.
    async fn send(
        &self,
        sealed: Vec<SealedRecord>,
        ns: &Range<u64>,
    ) -> Result<(), AppendError> {
        let epoch = self.epoch();
        let mut backoff = Backoff::new();
        let mut failing_since = None;
        let mut stuck = None;
        loop {
            let sent = tokio::select! {
                sent = self.backend.append(epoch, sealed.clone()) => sent,
                error = self.ended() => return Err(error),
            };
            let error = match sent {
                Ok(_) => return Ok(()),
                Err(error) if error.is_transient() => error,
                Err(error) => return Err(error.into()),
            };
            tracing::warn!("Append failed, retrying: {error}");
            // Failing past its patience, the log counts as unavailable.
            let since = *failing_since.get_or_insert_with(Instant::now);
            tokio::select! {
                () = backoff.wait() => (),
                error = self.ended() => return Err(error),
            }
            if stuck.is_none() && since.elapsed() >= Self::PATIENCE {
                stuck = Some(Stuck::new(&self.unavailable));
            }
            // A failed response may hide an append that landed.
            if self.catch_up().await.is_ok() {
                let next_n = self.read(|model| model.next_n(&self.me));
                if next_n >= ns.end {
                    return Ok(());
                }
            }
        }
    }

    /// A retry can conflict with the original batch. Keep the writer
    /// until a checked read resolves which numbers the log took.
    async fn send_at(
        &self,
        request: &AppendIfRequest,
        choice: Option<&ModelChoice>,
    ) -> Result<(), AppendError> {
        let after = request.after;
        let eligible =
            || choice.is_none_or(|choice| choice.ready_to_send(self, after));
        let mut reply = match self.backend.append_if(request, eligible).await {
            Err(error)
                if !error.is_transient() && !error.may_be_log_moved() =>
                return Err(error.into()),
            reply => reply,
        };
        let mut retried = false;

        let start = Instant::now();
        let mut backoff = Backoff::new();
        let mut stuck = None;
        // Live entries have no batch boundary. A winner longer than our
        // request can still have unread numbers, so read to a checked end.
        loop {
            let retry = reply.as_ref().is_err_and(BackendError::is_transient);
            let read = self.read_end().await;
            if let Some(why) = self.halted() {
                return Err(AppendError::Halted(why));
            }
            match read {
                Ok(end) if end > after => break,
                // The live reader advanced during this read. Finish
                // reading the batch before counting its numbers.
                Ok(_) if self.seq() > after => continue,
                // A refusal of the retry says nothing about the first
                // POST. It could still take the unoccupied position.
                Ok(_) if retried && !retry => return Err(AppendError::Stopped),
                Ok(_) if !retry => {
                    reply?;
                    return Err(AppendError::Refused(
                        "Missing batch".to_owned(),
                    ));
                }
                Err(error) if !error.is_transient() => {
                    tracing::warn!("Cannot resolve the append: {error}");
                    return Err(AppendError::Stopped);
                }
                _ => (),
            }

            if stuck.is_none() && start.elapsed() >= Self::PATIENCE {
                stuck = Some(Stuck::new(&self.unavailable));
            }
            backoff.wait().await;
            if retry {
                drop(stuck.take());
                if self.check_position(after).is_ok() {
                    if choice.is_some_and(|choice| {
                        !self.read(|model| choice.eligible(model))
                    }) {
                        // The first POST can still land.
                        return Err(AppendError::Stopped);
                    }
                    retried = true;
                    // Even a local veto must reconcile the earlier POST.
                    reply = self.backend.append_if(request, eligible).await;
                }
            }
        }

        match reply {
            Ok(response) if response.first_seq != after + 1 =>
                Err(AppendError::Refused("Wrong batch position".to_owned())),
            Err(error)
                if error.kind() == Some(BotErrorKind::WrongEpoch)
                    || error.gone().is_some() =>
                Err(error.into()),
            // Even a refused retry can follow a successful first POST.
            // Check the original positions, hashes and outcomes.
            _ => Ok(()),
        }
    }

    /// Follows the live log for good, reconnecting as needed.
    pub async fn follow(self: Arc<Self>) {
        let mut backoff = Backoff::new();
        let mut unreachable = Unreachable::new("the live log", &self.backend);
        while self.halted().is_none() {
            let followed = self.follow_once(&mut unreachable).await;
            self.following.send_replace(false);
            match followed {
                Ok(()) => tracing::info!("The live log closed; reconnecting"),
                Err(error) => unreachable.failed(&error),
            }
            backoff.wait().await;
        }
    }

    /// Follows the live log from the last record read, after a catch-up
    /// anchored on it, until the socket closes or fails.
    async fn follow_once(
        &self,
        unreachable: &mut Unreachable,
    ) -> Result<(), BackendError> {
        self.catch_up().await?;
        let mut socket = self.backend.live(self.seq()).await?;
        unreachable.reached();
        let mut epoch_said = false;
        let mut pings = Pings::every(Self::PING_INTERVAL);
        loop {
            let message = tokio::select! {
                message = socket.next() => match message {
                    Some(message) => message?,
                    None => return Ok(()),
                },
                due = pings.due() => {
                    due?;
                    socket.send(Message::Ping(Default::default())).await?;
                    continue;
                }
            };
            pings.heard();
            let data = match &message {
                Message::Text(text) => text.as_bytes(),
                Message::Binary(data) => data.as_ref(),
                Message::Close(frame) =>
                    return self.backend.closed(frame.as_ref()),
                _ => continue,
            };
            let entry = match self.live_message(data)? {
                LiveMessage::Entry(entry) if epoch_said => entry,
                LiveMessage::Entry(_) => {
                    let why = "The live log sent an entry before its epoch";
                    return Err(self.broken(why));
                }
                LiveMessage::Epoch(LiveEpoch { epoch: said, .. }) => {
                    self.check_epoch(said)?;
                    epoch_said = true;
                    // The log may have grown between the catch-up above and
                    // the socket's opening.
                    if self.takes_relocks() {
                        self.catch_up().await?;
                        self.following.send_replace(true);
                    }
                    continue;
                }
                LiveMessage::Keepalive | LiveMessage::Unknown => continue,
            };
            // Read what the socket skipped, which may be a lock.
            let skipped = entry.seq > self.seq() + 1;
            if skipped {
                self.following.send_replace(false);
                self.catch_up().await?;
            }
            self.apply(entry.seq, &entry.data.0, true);
            if self.halted().is_some() {
                return Ok(());
            }
            if skipped && self.takes_relocks() {
                self.following.send_replace(true);
            }
        }
    }

    /// Deliver one live entry without racing the rest of a test batch.
    #[cfg(test)]
    pub(crate) fn apply_live(&self, seq: u64, data: &SealedRecord) {
        self.apply(seq, &data.0, true);
    }

    /// A live log message. One that doesn't read is a broken backend.
    fn live_message(&self, data: &[u8]) -> Result<LiveMessage, BackendError> {
        let message = LiveMessage::read(data).map_err(|_| {
            self.broken("The live log sent what isn't an entry")
        })?;
        if message == LiveMessage::Unknown {
            tracing::debug!("Skipped a live log message of a later kind");
        }
        Ok(message)
    }

    /// Checks that the log's epoch, as the backend `said`, is the replica's,
    /// or makes it the replica's if the replica is empty and has none.
    /// Another means a later release reset the account's data, which only an
    /// update can follow: the home reads and writes nothing more, and keeps
    /// its replica.
    fn check_epoch(&self, said: u32) -> Result<(), BackendError> {
        let mut seen = self.seen.write().unwrap();
        if seen.model.adopt(said)
            && let Some(replica) = &self.replica
            && let Err(error) = replica.lock().unwrap().stamp_epoch(said)
        {
            tracing::warn!("Failed to keep the log's epoch {said}: {error}");
        }
        let epoch = seen.model.epoch();
        drop(seen);
        if epoch == Some(said) {
            return Ok(());
        }
        tracing::error!("The log's epoch is {said}, not {epoch:?}");
        self.backend.note_reset();
        Err(BackendError::OtherEpoch)
    }

    /// Reads every record the backend has after the model's. Each page
    /// starts again at the last record read, which anchors it: the backend
    /// must still have that record, and go on from it with no gap, to a
    /// `latest` no lower than the page's last, and each page must advance.
    /// A backend that does otherwise is broken. One whose `latest` is below
    /// what the home read, or below a device's mark given before the read,
    /// halts the home.
    pub async fn catch_up(&self) -> Result<(), BackendError> {
        self.read_end().await.map(drop)
    }

    /// Return the end of the last page. The live reader can already
    /// be partway through another batch when this read finishes.
    async fn read_end(&self) -> Result<u64, BackendError> {
        let mut limit = Self::READ_LIMIT;
        loop {
            let after = self.seq();
            let from = after.saturating_sub(1);
            // The device read that far before it gave its mark, so an honest
            // backend's answer to a later request reaches it.
            let furthest = self.furthest_mark();
            // A body too long to take is asked for again with fewer records,
            // down to the anchor and one more.
            let read = match self.backend.read(from, limit).await {
                Err(BackendError::TooLong { .. }) if limit > 2 => {
                    limit /= 2;
                    continue;
                }
                read => read?,
            };
            self.check_epoch(read.epoch)?;
            if read.latest < after {
                let latest = read.latest;
                let detail =
                    format!("its last is {latest}, but the home read {after}");
                self.halt(Self::SHORTER_LOG, &detail);
                return Ok(latest);
            }
            if read.latest < furthest {
                let latest = read.latest;
                let detail = format!(
                    "its last is {latest}, but a device's mark is at {furthest}"
                );
                self.halt(Self::SHORTER_THAN_A_DEVICE, &detail);
                return Ok(latest);
            }
            let seqs = read.records.iter().map(|entry| entry.seq);
            let last = read.records.last().map_or(from, |entry| entry.seq);
            let anchored = after == 0 || !read.records.is_empty();
            let broken = if !anchored || !seqs.eq(from + 1..=last) {
                Some("doesn't go on from the last record read")
            } else if read.latest < last {
                Some("ends before its last record")
            } else if last <= after && read.latest > after {
                Some("doesn't advance")
            } else {
                None
            };
            if let Some(why) = broken {
                return Err(self.broken(&format!("The backend's log {why}")));
            }
            for entry in read.records {
                self.apply(entry.seq, &entry.data.0, true);
            }
            if self.halted().is_some() || last >= read.latest {
                // A rebuilt replica's log must reach the old one's end too.
                let mark = self.seen.read().unwrap().mark;
                let latest = read.latest;
                if let Some((seq, _)) = mark.filter(|(seq, _)| latest < *seq) {
                    let detail = format!(
                        "its last is {latest}, but the replica's mark is {seq}"
                    );
                    self.halt(Self::SHORTER_LOG, &detail);
                }
                self.note_broken(None);
                return Ok(latest);
            }
        }
    }

    /// Notes that the backend's log doesn't read as a log, for `why`.
    fn broken(&self, why: &str) -> BackendError {
        self.note_broken(Some(why.to_owned()));
        BackendError::Broken(why.to_owned())
    }

    /// Waits for files that accepted purges named, and takes them: those
    /// of every purge the home reads, its replica's at the start included.
    pub async fn erased(&self) -> BTreeSet<BlobHash> {
        helpers::take(&self.erased).await
    }

    /// A machine home's: replaces each record of its replica that an
    /// accepted purge named with the husk the log holds there now, but those
    /// it holds as husks already. The purges it holds name them again at
    /// each start, so a stop between a purge and its husks leaves none
    /// behind. A husk that isn't of the record held halts the home, as a
    /// changed log does. Run once.
    pub async fn take_husks(self: Arc<Self>) {
        let Some(replica) = &self.replica else {
            return;
        };
        let mut backoff = Backoff::new();
        loop {
            let named = tokio::select! {
                named = helpers::take(&self.named) => named,
                _ = self.ended() => return,
            };
            let took = tokio::select! {
                took = self.replace_named(replica, &named) => took,
                _ = self.ended() => return,
            };
            if let Err(error) = took {
                tracing::warn!(
                    "Failed to take erased records' husks: {error:#}"
                );
                self.named.send_modify(|seqs| seqs.extend(named));
                tokio::select! {
                    () = backoff.wait() => (),
                    _ = self.ended() => return,
                }
            }
        }
    }

    /// Replaces the records `named` in `replica` with the log's husks of
    /// them, but those it holds as husks already.
    async fn replace_named(
        &self,
        replica: &Mutex<Replica>,
        named: &BTreeSet<u64>,
    ) -> anyhow::Result<()> {
        let (key, account_pk) = (&self.key, &self.account_pk);
        let held = replica.lock().unwrap().entries_at(named)?;
        let held = held
            .into_iter()
            .filter(|(seq, kept)| !kept.is_husk(*seq, key, account_pk))
            .collect::<BTreeMap<_, _>>();
        if held.is_empty() {
            return Ok(());
        }
        let mut fetched = self.fetch(held.keys().copied()).await?;

        let mut husks = BTreeMap::new();
        for (seq, kept) in held {
            let data = fetched.remove(&seq).expect("Each was fetched");
            if !self.is_husk_of(seq, &kept, &data) {
                tracing::debug!("Record {seq} isn't the husk of the one read");
                let detail = "an erased record isn't the husk of the one read";
                self.halt(Self::CHANGED_LOG, detail);
                return Ok(());
            }
            // Of a record that didn't open, or that no writer signed, the
            // replica keeps the hash alone, which its husk carries.
            if let Kept::Record(_) = kept {
                husks.insert(seq, data);
            }
        }
        let seqs = husks.keys().copied().collect::<Vec<_>>();
        replica.lock().unwrap().replace(husks)?;
        tracing::debug!("Took the husks of records {seqs:?}");
        Ok(())
    }

    /// The log's records at `seqs`, read again.
    async fn fetch(
        &self,
        seqs: impl IntoIterator<Item = u64>,
    ) -> Result<BTreeMap<u64, Vec<u8>>, BackendError> {
        let mut left = seqs.into_iter().collect::<BTreeSet<_>>();
        let mut fetched = BTreeMap::new();
        let mut limit = Self::READ_LIMIT;
        while let Some(&first) = left.first() {
            // The numbers that follow `first` with no gap, up to the limit.
            let run = left.iter().zip(first..).take_while(|(s, n)| **s == *n);
            let count = run.count().min(limit as usize) as u32;
            // A body too long to take is asked for again with fewer records.
            let read = match self.backend.read(first - 1, count).await {
                Err(BackendError::TooLong { .. }) if limit > 1 => {
                    limit /= 2;
                    continue;
                }
                read => read?,
            };
            self.check_epoch(read.epoch)?;
            if read.records.first().map(|entry| entry.seq) != Some(first) {
                let why = "The backend's log lacks an erased record";
                return Err(self.broken(why));
            }
            for entry in read.records {
                if !left.remove(&entry.seq) {
                    break;
                }
                fetched.insert(entry.seq, entry.data.0);
            }
        }
        Ok(fetched)
    }

    /// Whether `data`, the log's record at `seq` now, is the husk of
    /// `held`, what the replica holds there, which is no husk. Of a record
    /// kept as its hash alone, only the hash can be checked.
    fn is_husk_of(&self, seq: u64, held: &Kept, data: &[u8]) -> bool {
        let account_pk = &self.account_pk;
        let Ok(husk) = self.key.open_record(data) else {
            return false;
        };
        match held {
            Kept::Record(sealed) => {
                let Ok(held) = self.key.open_record(sealed) else {
                    return false;
                };
                let hash = sha256::digest(sealed).to_array();
                erase::replaces(account_pk, seq, &husk, &held, hash)
            }
            Kept::Hash(hash) => husk.husk_hash(account_pk, seq) == Some(*hash),
        }
    }

    /// Applies the record at `seq`, the model's next, whose ciphertext is
    /// `data`, keeping it in the replica if `keep`: all of an authentic
    /// record, one the model accepted or rejected, and only the hash of one
    /// that no writer signed or that doesn't open. A record read again must
    /// be the one read, by its entry's hash, which a husk shares with the
    /// record it replaced, or the home halts.
    fn apply(&self, seq: u64, data: &[u8], keep: bool) {
        let opened = self.key.open_record(data);
        let hash = erase::entry_hash(
            &self.account_pk,
            seq,
            data,
            opened.as_ref().ok(),
        );
        let mut seen = self.seen.write().unwrap();
        match seen.next(seq, hash) {
            Ok(true) if self.halted().is_none() => (),
            Ok(_) => return,
            Err(()) => {
                drop(seen);
                let detail = format!("record {seq} changed");
                return self.halt(Self::CHANGED_LOG, &detail);
            }
        }
        let authentic = match opened {
            Ok(record) => self.reduce(&mut seen, seq, record, hash),
            Err(error) => {
                tracing::warn!("Record {seq} doesn't open: {error}");
                let _ = seen.model.apply_unreadable(seq);
                false
            }
        };
        self.note_read(&mut seen, seq, hash);
        if keep && let Some(replica) = &self.replica {
            let kept = match authentic {
                true => Kept::Record(data.to_vec()),
                false => Kept::Hash(hash),
            };
            let mut replica = replica.lock().unwrap();
            if replica.len_after(&kept) > self.max_replica_bytes {
                drop(replica);
                drop(seen);
                let max = self.max_replica_bytes;
                let why = format!(
                    "lexebot keeps at most {max} bytes of your chats on this \
                     computer, and lexe.bot's server sent more"
                );
                return self.halt(&why, &format!("at record {seq}"));
            }
            if let Err(error) = replica.append(seq, &kept) {
                tracing::warn!("Failed to keep record {seq}: {error}");
            }
        }
        if !authentic {
            seen.unauthentic.note(seq);
        }
        drop(seen);
        self.after_apply(seq);
    }

    /// Applies record `seq` from the replica, which kept only its hash, as
    /// no writer signed it or it doesn't open.
    fn apply_unauthentic(&self, seq: u64, hash: [u8; 32]) {
        let mut seen = self.seen.write().unwrap();
        if seen.next(seq, hash) != Ok(true) {
            return;
        }
        let _ = seen.model.apply_unreadable(seq);
        self.note_read(&mut seen, seq, hash);
        seen.unauthentic.note(seq);
        drop(seen);
        self.after_apply(seq);
    }

    /// Notes that the record at `seq`, whose entry's hash is `hash`, is the
    /// last read, and settles the device's mark waiting for it, if one
    /// waits.
    fn note_read(&self, seen: &mut Seen, seq: u64, hash: [u8; 32]) {
        seen.last = Some((seq, hash));
        let Some(chain) = &mut seen.chain else { return };
        if let Some(matches) = chain.push(&hash) {
            self.settle(chain.gate, seq, matches);
        }
    }

    /// Hands authentic `record`, at `seq`, to the model, withholds a request
    /// that no paired device signed, notes whether the home trusts a
    /// `memory`, `memory_entry` or `tool_allow` record and the level a
    /// `chat` record names, and notes what it says of the home's own
    /// records.
    /// Returns whether it was authentic: accepted, or rejected, but not
    /// dropped.
    fn reduce(
        &self,
        seen: &mut Seen,
        seq: u64,
        record: SignedRecord,
        hash: [u8; 32],
    ) -> bool {
        // Only the gates need these, and only a machine home has them. A
        // record of the home's own is signed with its key, but a husk, which
        // keeps its writer, with the account key, as anyone may write it.
        let (husk, device) = match &self.pairing {
            Some(_) => {
                let husk = record.husk_hash(&self.account_pk, seq).is_some();
                (husk, record.device())
            }
            None => (false, None),
        };
        // Whose record it is, once the model checked its signature.
        let outcome = match seen.model.apply(seq, record) {
            Ok(accepted) => {
                let answered = accepted.answered.map(|answered| {
                    seen.refusals.remove(&answered.re);
                    answered.seq
                });
                let record = accepted.record;
                let own = record.writer == self.me && !husk;
                match &record.body {
                    // Gated as the model read it: a husk, which anyone with
                    // the account key can write, reads as the record it
                    // stands for.
                    Body::Request { home, .. }
                        if WriterId::from(*home) == self.me =>
                        self.gate(seen, record.as_ref(), own, device),
                    Body::Memory(Memory { home, .. })
                    | Body::MemoryEntry { home, .. }
                        if WriterId::from(*home) == self.me =>
                        self.note_memory(seen, seq, &record, own, husk, device),
                    Body::ToolAllow(allow)
                        if WriterId::from(allow.home) == self.me =>
                        self.note_tool_allow(allow, own, device),
                    Body::Chat { chat, level, .. } =>
                        self.note_level(*chat, *level, husk),
                    Body::Head { chat, head, .. } => {
                        let head = *head;
                        seen.moves.insert(*chat, HeadMove { seq, head });
                    }
                    Body::Routine { routine, .. } => {
                        let runs = (routine.schedule.clone(), routine.enabled);
                        let same = seen
                            .changed
                            .get(&routine.id)
                            .is_some_and(|changed| changed.runs == runs);
                        if !same {
                            let changed = Changed {
                                at: record.at,
                                runs,
                            };
                            seen.changed.insert(routine.id, changed);
                        }
                    }
                    Body::Privacy(edit) =>
                        if let Some(relocks) = &mut seen.relocks {
                            relocks.settle(&record, edit);
                            self.privacy.send_replace(relocks.locks());
                        },
                    Body::Purge { seqs, blobs } => {
                        self.note_purge(seq, seqs, blobs);
                        self.erase_memory(seen, seqs);
                    }
                    _ => (),
                }
                (record.as_ref(), Ok(answered))
            }
            Err(NotApplied::Rejected { re, rejection }) => (re, Err(rejection)),
            Err(NotApplied::Dropped | NotApplied::OutOfOrder) => return false,
        };
        let (re, outcome) = outcome;
        self.advance_stops(&seen.model);
        if re.writer == self.me {
            let waiter = self.mine.lock().unwrap().remove(&re.n);
            if let Some(awaited) = waiter.and_then(|waiter| waiter.upgrade()) {
                let applied = Applied { seq, hash, outcome };
                awaited.0.lock().unwrap().insert(re.n, applied);
            }
        }
        true
    }

    /// Withholds `re`, a request for this home that the model accepted,
    /// unless the home trusts it ([`Self::distrust`]).
    fn gate(
        &self,
        seen: &mut Seen,
        re: RecordRef,
        own: bool,
        device: Option<ed25519::PublicKey>,
    ) {
        if let Some(why) = self.distrust(own, device.as_ref()) {
            tracing::info!("Withholding request {re:?}: {why}");
            seen.model.withhold(&re);
            seen.refusals.insert(re, why);
        }
    }

    /// Has the memory that a machine home trusts take `record`, the `memory`
    /// or `memory_entry` record at `seq` for it, which the model just took,
    /// if the home trusts the record ([`Self::distrust`]), and skip it
    /// otherwise ([`TrustedMemory`]). Notes whether the model's memory now
    /// says other than that one.
    ///
    /// It trusts a `husk` whoever wrote it. A husk stands for a record that
    /// was erased and holds no text, so it can put none in the home's
    /// memory, and takes from it as it takes from every reader's: a
    /// `memory` record's empties it, and an `add`'s leaves an entry without
    /// text, which is no note ([`notes`]). Were it not trusted, the home
    /// would keep, and write back, what an erased record said.
    fn note_memory(
        &self,
        seen: &Seen,
        seq: u64,
        record: &Record,
        own: bool,
        husk: bool,
        device: Option<ed25519::PublicKey>,
    ) {
        let Some(trusted) = &self.memory else { return };
        let trusts = husk || self.distrust(own, device.as_ref()).is_none();
        let mut trusted = trusted.lock().unwrap();
        match trusts {
            true => trusted.take(seq, record, husk),
            false => trusted.skip(seq, record),
        }
        drop(trusted);
        self.compare_memory(seen);
    }

    /// Has the memory that a machine home trusts read each record that the
    /// purge of `runs` names, which the model just took, as its husk, whoever
    /// wrote the purge or the record. The home then holds what it would if it
    /// started on the purged log with the same devices paired. So it never
    /// writes back what a device erased while it ran, or while it was
    /// stopped with the record in its replica.
    fn erase_memory(&self, seen: &Seen, runs: &[(u64, u64)]) {
        let Some(trusted) = &self.memory else { return };
        let named = |seq: u64| {
            let mut runs = runs.iter();
            runs.any(|&(first, n)| (first..first + n).contains(&seq))
        };
        trusted.lock().unwrap().erase(named);
        self.compare_memory(seen);
    }

    /// Notes whether the model's memory for a machine home says other than
    /// the one it trusts ([`notes`]).
    fn compare_memory(&self, seen: &Seen) {
        let Some(trusted) = &self.memory else { return };
        let mut trusted = trusted.lock().unwrap();
        let model = seen.model.memory(&self.home());
        let of_model = model.map(notes).unwrap_or_default();
        trusted.untrusted = notes(&trusted.memory) != of_model;
    }

    /// Keeps `allow`, the `tool_allow` record for a machine home that the
    /// model just took, if the home trusts it ([`Self::distrust`]). No husk
    /// stands for one.
    fn note_tool_allow(
        &self,
        allow: &ToolAllow,
        own: bool,
        device: Option<ed25519::PublicKey>,
    ) {
        let Some(trusted) = &self.tool_allows else {
            return;
        };
        if self.distrust(own, device.as_ref()).is_none() {
            let mut trusted = trusted.lock().unwrap();
            trusted.insert(allow.connector, allow.clone());
        }
    }

    /// Notes for a machine home the `level` that a `chat` record of `chat`,
    /// which the model just took, names: as the chat's home's if it is no
    /// `husk`, and in any case toward the most private named. The model
    /// takes a `chat` record only under its home's writer id, where a record
    /// that is no husk is signed with the home's key.
    fn note_level(
        &self,
        chat: ChatId,
        level: Option<PrivacyLevel>,
        husk: bool,
    ) {
        let Some(trusted) = &self.levels else { return };
        let mut trusted = trusted.lock().unwrap();
        if !husk {
            // `None` is below every level, as in the model.
            let named = trusted.signed.entry(chat).or_default();
            *named = (*named).max(level);
        }
        if let Some(level) = level {
            let most = trusted.most_private.entry(chat).or_insert(level);
            *most = (*most).min(level);
        }
    }

    /// Why a machine home doesn't trust a record for it, if it doesn't: one
    /// that it didn't write (`own`), and that no paired device signed,
    /// `device` being the key whose signature in it holds. A cloud home
    /// trusts every record.
    fn distrust(
        &self,
        own: bool,
        device: Option<&ed25519::PublicKey>,
    ) -> Option<&'static str> {
        let pairing = self.pairing.as_ref()?;
        if own {
            return None;
        }
        pairing.lock().unwrap().refusal(device)
    }

    /// Notes what the accepted purge at `seq` named: its records, for a
    /// machine home to replace in its replica ([`Self::take_husks`]), and
    /// its files, for the home to remove ([`Self::erased`]).
    fn note_purge(&self, seq: u64, runs: &[(u64, u64)], blobs: &[BlobHash]) {
        let files = blobs.len();
        tracing::debug!("Purge {seq} names records {runs:?} and {files} files");
        if self.replica.is_some() {
            let named = runs.iter().flat_map(|&(first, n)| first..first + n);
            self.named.send_modify(|seqs| seqs.extend(named));
        }
        self.erased.send_modify(|erased| erased.extend(blobs));
    }

    /// Tells the waiters that record `seq` is applied, unless a home with a
    /// replica has now read too many unauthentic records, which halts it.
    fn after_apply(&self, seq: u64) {
        let unauthentic = self.read_unauthentic().count;
        if self.replica.is_some() && unauthentic > self.max_unauthentic {
            let max = self.max_unauthentic;
            let why = format!(
                "lexe.bot's server sent more than {max} changes to your chats \
                 that your account didn't make"
            );
            let detail = format!(
                "read {unauthentic} that no writer signed or that don't open"
            );
            self.halt(&why, &detail);
        }
        self.applied.send_replace(seq);
    }

    /// The records read that no writer signed, or that don't open.
    pub fn read_unauthentic(&self) -> Unauthentic {
        self.seen.read().unwrap().unauthentic.clone()
    }

    fn seq(&self) -> u64 {
        self.read(|model| model.seq())
    }
}

/// Why the log is unavailable.
#[derive(Clone, Debug, Default)]
pub struct Unavailable {
    /// How many appends, and devices' marks, wait past
    /// [`HomeLog::PATIENCE`] for the log to reach them.
    stuck: usize,
    /// Why the backend's last read didn't read as a log, if it didn't.
    broken: Option<String>,
}

/// An append, or a device's mark, that waits past [`HomeLog::PATIENCE`],
/// counted while it does.
struct Stuck<'a>(&'a watch::Sender<Unavailable>);

impl<'a> Stuck<'a> {
    fn new(unavailable: &'a watch::Sender<Unavailable>) -> Self {
        unavailable.send_modify(|unavailable| unavailable.stuck += 1);
        Self(unavailable)
    }
}

impl Drop for Stuck<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|unavailable| unavailable.stuck -= 1);
    }
}

// --- Replica --- //

/// The log's ciphertext in a file, so that a restarting machine home reads
/// only what is new. As a cache, it drops whatever doesn't read cleanly,
/// to be read again, and the whole of one that a reader of another
/// [`REPLICA_VERSION`] laid out.
pub struct Replica {
    path: PathBuf,
    /// Opened to append.
    file: File,
    /// How long the file is.
    len: u64,
    /// The entries read when it was opened, until taken.
    entries: Vec<(u64, Kept)>,
    /// The last entry of the replica this one replaced, if it was rebuilt:
    /// its sequence number and its ciphertext's hash.
    mark: Option<(u64, [u8; 32])>,
    /// The log's epoch, as the stamp names it. `None` while the replica is
    /// empty and unstamped, until the log is first read.
    epoch: Option<u32>,
}

/// A replica's stamp, as read.
struct Stamp {
    /// The [`REPLICA_VERSION`] of the reader that laid the replica out.
    version: u32,
    /// As [`Replica::mark`].
    mark: Option<(u64, [u8; 32])>,
    /// The log's epoch, which a stamp from before epochs doesn't name.
    epoch: Option<u32>,
}

/// What the replica keeps of a record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Kept {
    /// An authentic record's ciphertext.
    Record(Vec<u8>),
    /// The hash of the ciphertext of a record that no writer signed, or
    /// that doesn't open, which a home needs only to tell that the backend
    /// changed it.
    Hash([u8; 32]),
}

impl Kept {
    /// Its hash as the entry at `seq` ([`erase::entry_hash`]), which `key`
    /// opens and `account_pk` checks.
    fn hash(
        &self,
        seq: u64,
        key: &LogKey,
        account_pk: &ed25519::PublicKey,
    ) -> [u8; 32] {
        match self {
            Self::Record(data) => {
                let opened = key.open_record(data).ok();
                erase::entry_hash(account_pk, seq, data, opened.as_ref())
            }
            Self::Hash(hash) => *hash,
        }
    }

    /// Whether it is a husk that holds at `seq`.
    fn is_husk(
        &self,
        seq: u64,
        key: &LogKey,
        account_pk: &ed25519::PublicKey,
    ) -> bool {
        let Self::Record(data) = self else {
            return false;
        };
        key.open_record(data)
            .is_ok_and(|signed| signed.husk_hash(account_pk, seq).is_some())
    }
}

impl Replica {
    /// Each entry's header: its sequence number and its length, big-endian.
    const HEADER_LEN: usize = 8 + 4;
    /// Set in an entry's length if it is a hash alone.
    const HASH_ONLY: u32 = 1 << 31;

    /// What starts a stamped replica. A reader from before stamps, or one
    /// from before epochs, whose stamps start with
    /// [`Self::MAGIC_BEFORE_EPOCHS`], takes it for an entry out of order, so
    /// drops the file and reads the log again.
    const MAGIC: [u8; 8] = *b"lexebot2";
    const MAGIC_BEFORE_EPOCHS: [u8; 8] = *b"lexe-bot";
    /// The stamp: [`Self::MAGIC`], the [`REPLICA_VERSION`] of the reader
    /// that laid the replica out, the mark, its sequence number (0 for none)
    /// and hash, then the log's epoch, big-endian.
    const STAMP_LEN: usize = 8 + 4 + 8 + 32 + 4;
    /// The length of a stamp from before epochs.
    const STAMP_LEN_BEFORE_EPOCHS: usize = Self::STAMP_LEN - 4;

    /// Opens the replica at `path`, keeping its entries from sequence
    /// number 1 on, up to the first that doesn't follow or is torn. One
    /// that a reader of another [`REPLICA_VERSION`] laid out is dropped,
    /// keeping its last entry as the mark, hashed with `key` and
    /// `account_pk` ([`Kept::hash`]). One that holds nothing is left empty
    /// and unstamped until it [stamps its epoch](Self::stamp_epoch).
    pub fn open(
        path: &Path,
        key: &LogKey,
        account_pk: &ed25519::PublicKey,
    ) -> io::Result<Self> {
        let mut data = Vec::new();
        if let Ok(mut file) = File::open(path) {
            file.read_to_end(&mut data)?;
        }
        // compat: Replicas from before stamps are version 1's, and those
        // from before epochs are of epoch 0, unless they hold nothing.
        let unstamped = Stamp {
            version: 1,
            mark: None,
            epoch: None,
        };
        let (stamp, start) = Self::stamp(&data).unwrap_or((unstamped, 0));
        let Stamp {
            version,
            mut mark,
            epoch,
        } = stamp;
        let (mut entries, read) = Self::entries(&data[start..]);
        let holds = mark.is_some() || !entries.is_empty();
        let epoch = epoch.or(holds.then_some(0));

        let len = match epoch {
            None => 0,
            Some(epoch) if version != REPLICA_VERSION => {
                // Of a layout this build knows, the last entry is the mark.
                if version < REPLICA_VERSION {
                    let last = entries.last().map(|(seq, kept)| {
                        (*seq, kept.hash(*seq, key, account_pk))
                    });
                    mark = mark
                        .into_iter()
                        .chain(last)
                        .max_by_key(|(seq, _)| *seq);
                }
                entries.clear();
                Self::restamp(path, mark, epoch, &[])?;
                Self::STAMP_LEN
            }
            Some(epoch) => {
                // compat: One from before epochs is stamped again, with
                // its entries.
                if start != Self::STAMP_LEN {
                    let kept = &data[start..start + read];
                    Self::restamp(path, mark, epoch, kept)?;
                }
                Self::STAMP_LEN + read
            }
        };
        let file = Self::open_to_append(path)?;
        let len = len as u64;
        file.set_len(len)?;
        Ok(Self {
            path: path.to_owned(),
            file,
            len,
            entries,
            mark,
            epoch,
        })
    }

    /// The stamp `data` starts with, if any, and its length.
    fn stamp(data: &[u8]) -> Option<(Stamp, usize)> {
        let (magic, rest) = data.split_first_chunk::<8>()?;
        let (version, rest) = rest.split_first_chunk::<4>()?;
        let (seq, rest) = rest.split_first_chunk::<8>()?;
        let (hash, rest) = rest.split_first_chunk::<32>()?;
        let (epoch, len) = if *magic == Self::MAGIC {
            let (epoch, _) = rest.split_first_chunk::<4>()?;
            (Some(u32::from_be_bytes(*epoch)), Self::STAMP_LEN)
        } else if *magic == Self::MAGIC_BEFORE_EPOCHS {
            (None, Self::STAMP_LEN_BEFORE_EPOCHS)
        } else {
            return None;
        };
        let seq = u64::from_be_bytes(*seq);
        let stamp = Stamp {
            version: u32::from_be_bytes(*version),
            mark: (seq > 0).then_some((seq, *hash)),
            epoch,
        };
        Some((stamp, len))
    }

    /// This build's stamp, of `mark` and `epoch`.
    fn stamp_bytes(mark: Option<(u64, [u8; 32])>, epoch: u32) -> Vec<u8> {
        let (seq, hash) = mark.unwrap_or_default();
        [
            &Self::MAGIC[..],
            &REPLICA_VERSION.to_be_bytes(),
            &seq.to_be_bytes(),
            &hash,
            &epoch.to_be_bytes(),
        ]
        .concat()
    }

    /// Replaces the replica at `path` with one of this build's, of `mark`
    /// and `epoch`, holding `entries`.
    fn restamp(
        path: &Path,
        mark: Option<(u64, [u8; 32])>,
        epoch: u32,
        entries: &[u8],
    ) -> io::Result<()> {
        let new = path.with_extension("new");
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        let mut file = helpers::private(&mut options).open(&new)?;
        file.write_all(&Self::stamp_bytes(mark, epoch))?;
        file.write_all(entries)?;
        file.sync_all()?;
        std::fs::rename(&new, path)
    }

    /// The file at `path`, opened to append, made if missing.
    fn open_to_append(path: &Path) -> io::Result<File> {
        helpers::private(OpenOptions::new().create(true).append(true))
            .open(path)
    }

    /// Stamps the empty replica with `epoch`, the log's, once read. A torn
    /// stamp is no stamp, which leaves the replica empty when it opens.
    fn stamp_epoch(&mut self, epoch: u32) -> io::Result<()> {
        let stamp = Self::stamp_bytes(None, epoch);
        self.file.write_all(&stamp)?;
        self.len = stamp.len() as u64;
        self.epoch = Some(epoch);
        Ok(())
    }

    /// The entries in `data` from sequence number 1 on, up to the first
    /// that doesn't follow or is torn, and the bytes they take.
    fn entries(data: &[u8]) -> (Vec<(u64, Kept)>, usize) {
        let mut entries = Vec::new();
        let mut at = 0;
        while let Some(header) = data.get(at..at + Self::HEADER_LEN) {
            let seq = u64::from_be_bytes(header[..8].try_into().unwrap());
            let len = u32::from_be_bytes(header[8..].try_into().unwrap());
            let start = at + Self::HEADER_LEN;
            let end = start + (len & !Self::HASH_ONLY) as usize;
            let Some(body) = data.get(start..end) else {
                break;
            };
            let kept = match len & Self::HASH_ONLY != 0 {
                true => match <[u8; 32]>::try_from(body) {
                    Ok(hash) => Kept::Hash(hash),
                    Err(_) => break,
                },
                false => Kept::Record(body.to_vec()),
            };
            if seq != entries.len() as u64 + 1 {
                break;
            }
            entries.push((seq, kept));
            at = end;
        }
        (entries, at)
    }

    fn take_entries(&mut self) -> Vec<(u64, Kept)> {
        std::mem::take(&mut self.entries)
    }

    /// How long the file would be with `kept`.
    fn len_after(&self, kept: &Kept) -> u64 {
        let body = match kept {
            Kept::Record(data) => data.len(),
            Kept::Hash(hash) => hash.len(),
        };
        self.len + (Self::HEADER_LEN + body) as u64
    }

    fn append(&mut self, seq: u64, kept: &Kept) -> io::Result<()> {
        // Unstamped, it would open as a replica from before epochs.
        if self.epoch.is_none() {
            return Err(io::Error::other("The replica has no epoch yet"));
        }
        let entry = Self::entry(seq, kept)?;
        self.file.write_all(&entry)?;
        self.len += entry.len() as u64;
        Ok(())
    }

    /// `kept`'s entry, at `seq`, as the file lays it out.
    fn entry(seq: u64, kept: &Kept) -> io::Result<Vec<u8>> {
        let (body, flag) = match kept {
            Kept::Record(data) => (data.as_slice(), 0),
            Kept::Hash(hash) => (hash.as_slice(), Self::HASH_ONLY),
        };
        let len = u32::try_from(body.len())
            .ok()
            .filter(|len| len & Self::HASH_ONLY == 0)
            .ok_or_else(|| io::Error::other("Too long to keep"))?;
        let len = (len | flag).to_be_bytes();
        Ok([&seq.to_be_bytes()[..], &len, body].concat())
    }

    /// Its entries at `seqs`, as the file holds them now.
    fn entries_at(
        &self,
        seqs: &BTreeSet<u64>,
    ) -> io::Result<BTreeMap<u64, Kept>> {
        let data = std::fs::read(&self.path)?;
        let (entries, _) = Self::entries(helpers::after_stamp(&data));
        let entries = entries.into_iter();
        Ok(entries.filter(|(seq, _)| seqs.contains(seq)).collect())
    }

    /// Replaces its entries at the sequence numbers of `husks` with them. It
    /// writes the file anew, as [`Self::restamp`] does, so that a crash
    /// leaves the old file or the new one.
    fn replace(&mut self, mut husks: BTreeMap<u64, Vec<u8>>) -> io::Result<()> {
        let epoch = self
            .epoch
            .ok_or_else(|| io::Error::other("The replica has no epoch yet"))?;
        let data = std::fs::read(&self.path)?;
        let (entries, _) = Self::entries(helpers::after_stamp(&data));
        let mut laid_out = Vec::new();
        for (seq, kept) in entries {
            let kept = husks.remove(&seq).map_or(kept, Kept::Record);
            laid_out.extend(Self::entry(seq, &kept)?);
        }
        Self::restamp(&self.path, self.mark, epoch, &laid_out)?;
        self.file = Self::open_to_append(&self.path)?;
        self.len = (Self::STAMP_LEN + laid_out.len()) as u64;
        Ok(())
    }
}

mod helpers {
    use super::*;

    /// `options`, creating a file only its user can read.
    pub(super) fn private(options: &mut OpenOptions) -> &mut OpenOptions {
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
    }

    /// The entries of `data`, a replica of this build's, past its stamp.
    pub(super) fn after_stamp(data: &[u8]) -> &[u8] {
        data.get(Replica::STAMP_LEN..).unwrap_or_default()
    }

    /// Waits until `pending` holds something, and takes it all.
    pub(super) async fn take<T: Ord>(
        pending: &watch::Sender<BTreeSet<T>>,
    ) -> BTreeSet<T> {
        let mut changes = pending.subscribe();
        let _ = changes.wait_for(|pending| !pending.is_empty()).await;
        pending.send_replace(BTreeSet::new())
    }

    /// Drops the fields of `body`, a husk's, that this release doesn't know.
    /// They are whoever's, and the home would write them back as its own
    /// ([`written_back`]).
    pub(super) fn drop_rest(body: &mut Body) {
        if let Body::Memory(memory) = body {
            memory.rest = Map::new();
        }
    }

    /// The `add`s that enter lines of `memory`, `home`'s, that wait, as
    /// many as an append takes: each carries its line's text.
    pub(super) fn entering(
        home: HomeId,
        memory: Option<&HomeMemory>,
    ) -> Vec<Body> {
        let lines = memory.map(HomeMemory::listed).unwrap_or_default();
        let waiting = lines.into_iter().filter(|line| line.waits);
        let entering = waiting.map(|line| {
            let (text, of) = (line.text.to_owned(), Some(line.id));
            let op = EntryOp::Add { text, of };
            Body::MemoryEntry { home, op }
        });
        entering.take(AppendRequest::MAX_RECORDS).collect()
    }

    /// The records that set `home`'s memory to what `memory` says
    /// ([`notes`]): a `memory` record of its text as it was typed, while it
    /// is no more than that, and else of its notes, a line each. Notes that
    /// the text has no room for, as each line takes a byte more than its
    /// note, follow as entries, as many as the append takes.
    pub(super) fn written_back(home: HomeId, memory: &HomeMemory) -> Vec<Body> {
        let rest = memory.text().map(|text| text.memory.rest.clone());
        let rest = rest.unwrap_or_default();
        let as_text = |text| Body::Memory(Memory { home, text, rest });
        let whole = memory.joined();
        if whole.len() <= MAX_MEMORY_LEN {
            return vec![as_text(whole)];
        }

        // The first that doesn't fit and those after it are left over, so
        // that the notes keep their order.
        let (mut lines, mut len, mut left) = (Vec::new(), 0, Vec::new());
        for note in notes(memory) {
            len += note.text.len() + 1;
            match len <= MAX_MEMORY_LEN + 1 {
                true => lines.push(note.text),
                false => left.push(note.text.to_owned()),
            }
        }
        let entries = left.into_iter().map(|text| {
            let op = EntryOp::Add { text, of: None };
            Body::MemoryEntry { home, op }
        });
        let entries = entries.take(AppendRequest::MAX_RECORDS - 1);
        [as_text(lines.join("\n"))]
            .into_iter()
            .chain(entries)
            .collect()
    }

    /// What kind of record `body` makes, as its `kind` names it.
    pub(super) fn kind(body: &Body) -> &'static str {
        match body {
            Body::Home(_) => "home",
            Body::Settings(_) => "settings",
            Body::Privacy(_) => "privacy",
            Body::Request { .. } => "request",
            Body::Delete { .. } => "delete",
            Body::Read { .. } => "read",
            Body::Chat { .. } => "chat",
            Body::Node(_) => "node",
            Body::Head { .. } => "head",
            Body::Usage { .. } => "usage",
            Body::Bot { .. } => "bot",
            Body::BotOrder { .. } => "bot_order",
            Body::Ack { .. } => "ack",
            Body::Routine { .. } => "routine",
            Body::Prompt(_) => "prompt",
            Body::Memory(_) => "memory",
            Body::MemoryEntry { .. } => "memory_entry",
            Body::About(_) => "about",
            Body::Connection { .. } => "connection",
            Body::Connector { .. } => "connector",
            Body::ToolAllow(_) => "tool_allow",
            Body::Deposit(_) => "deposit",
            Body::Secret(_) => "secret",
            Body::Purged { .. } => "purged",
            Body::Purge { .. } => "purge",
            Body::Unknown => "unknown",
            Body::Share(_) => "share",
            Body::ShareStopped { .. } => "share_stopped",
        }
    }
}

#[cfg(test)]
mod test {
    use std::{fs, slice};

    use futures_util::{FutureExt, future};
    use lexe_bot_core::{
        ids::HomeId,
        log::{
            EntryId, HomeKind, Privacy, PrivacyChange, Routine, samples::Sample,
        },
    };
    use proptest::{prelude::*, sample::Index};
    use reqwest::StatusCode;
    use serde_json::Map;
    use tempfile::TempDir;
    use tokio::task::JoinHandle;

    use super::*;
    use crate::{
        start::MachineFiles,
        test_utils::{self, Account, Device, backend::FakeBackend},
    };

    /// The replica at `path`, of a log of the test account's.
    fn open(path: &Path) -> Replica {
        let account = Account::new();
        let account_key = account.account_key();
        let account_pk = account_key.public_key();
        Replica::open(path, &account.log_key(), account_pk).unwrap()
    }

    /// Every sample log of the core's reads, through a home's log, to the
    /// summary beside it, and again from the replica, which kept only the
    /// hashes of the records that were dropped.
    #[tokio::test]
    async fn reads_the_sample_logs() {
        for sample in Sample::all() {
            let fake = FakeBackend::start().await;
            let entries = sample.entries.iter();
            let sealed = entries.map(|(_, data)| SealedRecord(data.clone()));
            fake.append(sealed.collect());
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("replica");
            let agent = sample.bot_seed().derive_agent_secret();
            let open = async || {
                let backend =
                    Backend::new(&fake.url, agent.derive_agent_key_pair());
                let replica = Replica::open(
                    &path,
                    &sample.log_key(),
                    &sample.account_pk(),
                );
                let pairing = Pairing::open(&dir.path().join("paired.json"));
                let pairing = Arc::new(Mutex::new(pairing.unwrap()));
                let log = HomeLog::new(
                    WriterId::from_array([0x99; 16]),
                    HomeKey::from_rng(&mut SysRng::new()),
                    sample.log_key(),
                    sample.account_pk(),
                    Arc::new(backend),
                    Reader::Machine(replica.unwrap(), pairing),
                    Limits::default(),
                );
                log.catch_up().await.unwrap();
                log
            };
            let name = &sample.name;

            let log = open().await;
            let read = log.read(|model| sample.summarize(model));
            assert_eq!(read, sample.summary, "{name}");
            drop(log);
            let log = open().await;
            let read = log.read(|model| sample.summarize(model));
            assert_eq!(read, sample.reread_summary(false), "{name}");
        }
    }

    /// Its entries, a record's ciphertext or a hash alone, read back as they
    /// were kept, up to the first that doesn't follow or is torn.
    #[test]
    fn the_replica_keeps_what_reads_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replica");
        let mut replica = open(&path);
        assert!(replica.take_entries().is_empty());
        replica.stamp_epoch(0).unwrap();
        let one = Kept::Record(b"one".to_vec());
        let two = Kept::Hash([2; 32]);
        replica.append(1, &one).unwrap();
        replica.append(2, &two).unwrap();
        drop(replica);

        let mut replica = open(&path);
        let entries = replica.take_entries();
        assert_eq!(entries, [(1, one), (2, two)]);
        // A torn entry, then one out of order, are dropped.
        replica.append(3, &Kept::Record(b"three".to_vec())).unwrap();
        replica.file.write_all(&[0, 0, 0]).unwrap();
        drop(replica);
        let len = fs::metadata(&path).unwrap().len();
        let mut replica = open(&path);
        assert_eq!(replica.take_entries().len(), 3);
        assert_eq!(fs::metadata(&path).unwrap().len(), len - 3);
        replica.append(5, &Kept::Record(b"five".to_vec())).unwrap();
        drop(replica);
        let mut replica = open(&path);
        assert_eq!(replica.take_entries().len(), 3);
    }

    /// A replica from before stamps is version 1's, read as it is; one that
    /// a reader of another version stamped is dropped, keeping its last
    /// entry as the mark, when this build knows its layout.
    #[test]
    fn a_replica_of_another_version_is_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replica");
        let one = Kept::Record(b"one".to_vec());
        let two = Kept::Hash([2; 32]);
        let entry = |seq: u64, body: &[u8], flag: u32| {
            let len = body.len() as u32 | flag;
            [&seq.to_be_bytes()[..], &len.to_be_bytes(), body].concat()
        };
        let unstamped =
            [entry(1, b"one", 0), entry(2, &[2; 32], Replica::HASH_ONLY)]
                .concat();
        fs::write(&path, &unstamped).unwrap();
        let mut replica = open(&path);
        assert_eq!(replica.take_entries(), [(1, one), (2, two.clone())]);
        assert_eq!(replica.mark, None);
        drop(replica);

        // Stamped by an older reader, whose layout this build knows.
        let older = REPLICA_VERSION - 1;
        let stamped = [
            &Replica::MAGIC[..],
            &older.to_be_bytes(),
            &[0; 44],
            &unstamped,
        ]
        .concat();
        fs::write(&path, stamped).unwrap();
        let mut replica = open(&path);
        assert!(replica.take_entries().is_empty());
        assert_eq!(replica.mark, Some((2, [2; 32])));
        replica.append(1, &Kept::Hash([1; 32])).unwrap();
        drop(replica);
        let mut replica = open(&path);
        assert_eq!(replica.take_entries(), [(1, Kept::Hash([1; 32]))]);
        assert_eq!(replica.mark, Some((2, [2; 32])));
        drop(replica);

        // Stamped by a newer reader: its layout unknown, only its mark is
        // kept.
        let mut newer = fs::read(&path).unwrap();
        newer[8..12].copy_from_slice(&(REPLICA_VERSION + 1).to_be_bytes());
        newer.extend(entry(2, b"two in a newer layout", 0));
        fs::write(&path, newer).unwrap();
        let mut replica = open(&path);
        assert!(replica.take_entries().is_empty());
        assert_eq!(replica.mark, Some((2, [2; 32])));
        let len = fs::metadata(&path).unwrap().len();
        assert_eq!(len, Replica::STAMP_LEN as u64);
    }

    /// v1's reader, from before stamps, meets a stamped replica: it takes
    /// the stamp for an entry out of order, so empties the file, and reads
    /// the log again from the start.
    #[test]
    fn v1s_reader_reads_a_stamped_replica_again() {
        /// v1's [`Replica::open`], frozen: the entries it keeps, once it
        /// cut the file to them.
        fn v1_open(path: &Path) -> Vec<(u64, Kept)> {
            let data = fs::read(path).unwrap();
            let mut entries = Vec::new();
            let mut at = 0;
            while let Some(header) = data.get(at..at + 12) {
                let seq = u64::from_be_bytes(header[..8].try_into().unwrap());
                let len = u32::from_be_bytes(header[8..].try_into().unwrap());
                let start = at + 12;
                let end = start + (len & !(1 << 31)) as usize;
                let Some(body) = data.get(start..end) else {
                    break;
                };
                let kept = match len & (1 << 31) != 0 {
                    true => match <[u8; 32]>::try_from(body) {
                        Ok(hash) => Kept::Hash(hash),
                        Err(_) => break,
                    },
                    false => Kept::Record(body.to_vec()),
                };
                if seq != entries.len() as u64 + 1 {
                    break;
                }
                entries.push((seq, kept));
                at = end;
            }
            let file = OpenOptions::new().append(true).open(path).unwrap();
            file.set_len(at as u64).unwrap();
            entries
        }

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replica");
        let mut replica = open(&path);
        replica.stamp_epoch(0).unwrap();
        replica.append(1, &Kept::Record(b"one".to_vec())).unwrap();
        drop(replica);

        assert!(v1_open(&path).is_empty());
        assert_eq!(fs::metadata(&path).unwrap().len(), 0);
    }

    /// A replica that a reader from before epochs stamped, or one from
    /// before stamps, is of epoch 0 if it holds anything, and keeps its
    /// entries under this build's stamp. One that holds nothing has no
    /// epoch: it is emptied, and keeps nothing until it is stamped with one.
    #[test]
    fn a_replica_from_before_epochs_is_of_epoch_0() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replica");
        let one = (1, Kept::Record(b"one".to_vec()));
        let entry = [&1u64.to_be_bytes()[..], &3u32.to_be_bytes(), b"one"];
        let entry = entry.concat();
        // Its magic, version 1, and no mark.
        let stamp = [&b"lexe-bot"[..], &1u32.to_be_bytes(), &[0; 40]].concat();

        for kept in [[&stamp[..], &entry[..]].concat(), entry.clone()] {
            fs::write(&path, &kept).unwrap();
            let mut replica = open(&path);
            assert_eq!(replica.epoch, Some(0));
            assert_eq!(replica.take_entries(), slice::from_ref(&one));
            drop(replica);

            let data = fs::read(&path).unwrap();
            let (stamp, entries) = data.split_at(Replica::STAMP_LEN);
            assert_eq!(stamp[..8], *b"lexebot2");
            assert_eq!(stamp[52..], 0u32.to_be_bytes());
            assert_eq!(entries, entry);
            let mut replica = open(&path);
            assert_eq!(replica.epoch, Some(0));
            assert_eq!(replica.take_entries(), slice::from_ref(&one));
        }

        fs::write(&path, &stamp).unwrap();
        let mut replica = open(&path);
        assert_eq!(replica.epoch, None);
        assert_eq!(fs::metadata(&path).unwrap().len(), 0);
        replica.append(1, &one.1).unwrap_err();
        replica.stamp_epoch(3).unwrap();
        replica.append(1, &one.1).unwrap();
        drop(replica);
        let mut replica = open(&path);
        assert_eq!(replica.epoch, Some(3));
        assert_eq!(replica.take_entries(), [one]);
    }

    // --- Devices' marks --- //

    /// The hash of an entry: the `n`th record of the writer tagged `tag`.
    fn entry(tag: u8, n: usize) -> [u8; 32] {
        let mut entry = [tag; 32];
        entry[..8].copy_from_slice(&(n as u64).to_be_bytes());
        entry
    }

    /// The chained hash through `entries`.
    fn chained(entries: &[[u8; 32]]) -> [u8; 32] {
        let chain = |chain, entry| Mark::chain(&chain, entry);
        entries.iter().fold(Mark::START, chain)
    }

    proptest! {
        /// Devices' marks, each given at any point of a home's read, decide
        /// as the devices' copies compare with the log the home reads. Each
        /// copy is a prefix of the log, or goes on from one with records of
        /// the device's own. The home halts once a device read another
        /// record than the log has, or two devices read other records past
        /// its end, and otherwise each mark past its end waits.
        #[test]
        fn vouching_decides_as_the_logs_compare(
            len in 0..12usize,
            copies in prop::collection::vec(
                (any::<Index>(), prop::option::of(1..4usize), any::<Index>()),
                0..4,
            ),
        ) {
            let log = (0..len).map(|n| entry(0, n)).collect::<Vec<_>>();
            // Each device's copy, and how much of the log the home read
            // before the device gave its mark.
            let copies = copies
                .into_iter()
                .enumerate()
                .map(|(device, (cut, own, given))| {
                    let cut = cut.index(len + 1);
                    let tag = device as u8 + 1;
                    let own = own.unwrap_or(0);
                    let own = (cut..cut + own).map(|n| entry(tag, n));
                    let copy = log[..cut].iter().copied().chain(own);
                    (copy.collect::<Vec<_>>(), given.index(len + 1))
                })
                .collect::<Vec<_>>();
            let differs = copies.iter().any(|(copy, _)| {
                copy.len() <= len && copy[..] != log[..copy.len()]
            });
            let past = copies
                .iter()
                .map(|(copy, _)| copy.len())
                .filter(|end| *end > len)
                .collect::<Vec<_>>();
            let ends = past.iter().copied().collect::<BTreeSet<_>>();
            let halts = differs || ends.len() < past.len();

            let mut chain = Chain::new(Gate::Devices);
            let mut matched = Vec::new();
            for read in 0..=len {
                let given = copies.iter().filter(|(_, given)| *given == read);
                for (copy, _) in given {
                    let seq = copy.len() as u64;
                    matched.extend(chain.vouch(seq, chained(copy)));
                }
                if let Some(entry) = log.get(read) {
                    matched.extend(chain.push(entry));
                }
            }
            prop_assert_eq!(matched.contains(&false), halts);
            if !halts {
                let waiting = chain.waiting.keys().map(|seq| *seq as usize);
                prop_assert_eq!(waiting.collect::<BTreeSet<_>>(), ends);
            }
        }
    }

    /// The log of `account`'s cloud home on `fake`, behind `gate`, read to
    /// the end.
    async fn cloud_log(
        fake: &FakeBackend,
        account: &Account,
        gate: Gate,
    ) -> Arc<HomeLog> {
        let log = unread_cloud_log(fake, account, gate);
        log.catch_up().await.unwrap();
        log
    }

    /// The log of `account`'s cloud home on `fake`, behind `gate`, before
    /// it reads anything.
    pub(super) fn unread_cloud_log(
        fake: &FakeBackend,
        account: &Account,
        gate: Gate,
    ) -> Arc<HomeLog> {
        let agent = account.agent_secret().derive_agent_key_pair();
        let backend = Backend::new(&fake.url, agent);
        let home = HomeId::from_array([0x99; 16]);
        HomeLog::new(
            WriterId::from(home),
            account.home_key(&home, HomeKind::Cloud),
            account.log_key(),
            *account.account_key().public_key(),
            Arc::new(backend),
            Reader::Cloud(gate),
            Limits::default(),
        )
    }

    /// Writes `records` records to `fake`'s log, as `device`.
    fn write(fake: &FakeBackend, device: &mut Device, records: usize) {
        for _ in 0..records {
            let chat = ChatId::from_rng(&mut SysRng::new());
            device.write(fake, Body::Delete { chat });
        }
    }

    async fn within<T>(wait: impl Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(10), wait)
            .await
            .expect("The writer should have finished")
    }

    async fn writing() -> (FakeBackend, Account, Arc<HomeLog>) {
        let fake = FakeBackend::start().await;
        let account = Account::new();
        let home = HomeId::from_array([0x99; 16]);
        Device::new(&account).add_home(&fake, home, HomeKind::Cloud, "Cloud");
        let log = cloud_log(&fake, &account, Gate::Disk).await;
        log.check(None);
        tokio::spawn(log.clone().write());
        (fake, account, log)
    }

    fn memory(log: &HomeLog, text: &str) -> Body {
        Body::Memory(Memory {
            home: log.home(),
            text: text.to_owned(),
            rest: Map::new(),
        })
    }

    fn pair(log: &HomeLog) -> Vec<Body> {
        vec![memory(log, "one"), memory(log, "two")]
    }

    fn names(log: &HomeLog, ns: Range<u64>) -> Vec<RecordRef> {
        ns.map(|n| RecordRef { writer: log.me, n }).collect()
    }

    fn calls(fake: &FakeBackend, guarded: usize, ordinary: usize) {
        assert_eq!(fake.guarded_calls().len(), guarded);
        assert_eq!(fake.ordinary_calls(), ordinary);
    }

    fn begin(
        log: &HomeLog,
    ) -> impl Future<Output = Result<Vec<RecordRef>, AppendError>> + '_ {
        begin_batch(log, pair(log))
    }

    /// Poll through handoff so we can drop the wait or queue another batch.
    fn begin_batch(
        log: &HomeLog,
        bodies: Vec<Body>,
    ) -> impl Future<Output = Result<Vec<RecordRef>, AppendError>> + '_ {
        let mut wait = Box::pin(log.append_at(log.seq(), bodies, None));
        assert!(wait.as_mut().now_or_never().is_none());
        assert_eq!(log.waiting(), 1);
        wait
    }

    #[tokio::test]
    async fn append_at_requires_a_checked_available_log() {
        let fake = FakeBackend::start().await;
        let account = Account::new();
        let log = cloud_log(&fake, &account, Gate::Disk).await;
        assert!(within(log.append_at(0, pair(&log), None)).await.is_err());
        log.check(None);
        log.note_broken(Some("unavailable".to_owned()));
        assert!(within(log.append_at(0, pair(&log), None)).await.is_err());
        log.note_broken(None);
        assert!(within(log.append_at(1, pair(&log), None)).await.is_err());
        calls(&fake, 0, 0);

        // No home is registered in the empty log. Even a successful
        // append at zero cannot make the model accept those records.
        tokio::spawn(log.clone().write());
        assert!(within(log.append_at(0, pair(&log), None)).await.is_err());
        assert_eq!(fake.guarded_calls()[0].after, 0);
        assert_eq!(log.read(|model| model.dropped().count), 2);
        log.halt("halted", "test");
        assert!(matches!(
            log.append_at(2, pair(&log), None).await,
            Err(AppendError::Halted(_))
        ));
        calls(&fake, 1, 0);
        log.close();
    }

    #[tokio::test]
    async fn append_at_checks_both_records_and_counts_rejections() {
        let (fake, _, log) = writing().await;
        let written = within(log.append_at(1, pair(&log), None)).await.unwrap();
        assert_eq!(written, names(&log, 0..2));
        assert_eq!(log.seq(), 3);
        let request = &fake.guarded_calls()[0];
        assert_eq!(request.after, 1);
        let entries = fake.log();
        assert_eq!(request.records.len(), 2);
        assert_eq!(request.records[0], entries[1].data);
        assert_eq!(request.records[1], entries[2].data);
        assert!(log.append_at(1, pair(&log), None).await.is_err());

        let chat = ChatId::from_array([1; 16]);
        let batch = vec![memory(&log, "three"), Body::Delete { chat }];
        let refused = within(log.append_at(3, batch, None)).await;
        assert!(matches!(
            refused,
            Err(AppendError::Rejected(Rejection::NotDevice))
        ));
        let next = within(log.append_if(|_| pair(&log))).await.unwrap();
        assert_eq!(next, names(&log, 4..6));
        calls(&fake, 2, 1);
        log.close();
    }

    #[tokio::test]
    async fn append_at_rechecks_the_queue_and_device_marks() {
        let (fake, account, log) = writing().await;
        fake.hold_after(0);
        let first = log.queue(pair(&log)).await.unwrap();
        within(fake.wait_held()).await;
        let guarded = begin(&log);
        fake.release();
        assert!(within(guarded).await.is_err());
        assert_eq!(within(first).await.unwrap(), names(&log, 0..2));
        calls(&fake, 0, 1);

        // The mark arrives after handoff but before the writer runs.
        let guarded = begin(&log);
        write(&fake, &mut Device::new(&account), 1);
        log.vouch(Some(test_utils::seen(&fake, &account, 4)));
        assert!(within(guarded).await.is_err());
        calls(&fake, 0, 1);
        log.close();
    }

    #[tokio::test]
    async fn append_at_loses_to_a_device_relock() {
        let (fake, account, log) = writing().await;
        let mut device = Device::new(&account);
        let edit = |on| {
            Body::Privacy(Privacy::V1 {
                after: None,
                change: PrivacyChange::TeeOnly(on),
            })
        };
        device.write(&fake, edit(false));
        log.catch_up().await.unwrap();
        assert!(!log.read(|model| model.privacy().tee_only));
        fake.hold_after(0);
        let guarded = begin(&log);
        within(fake.wait_held()).await;
        device.write(&fake, edit(true));
        fake.release();
        assert!(within(guarded).await.is_err());
        assert!(log.read(|model| model.privacy().tee_only));
        assert_eq!(fake.appended(), 0);
        assert_eq!(
            within(log.append(pair(&log))).await.unwrap(),
            names(&log, 0..2)
        );
        calls(&fake, 1, 1);
        log.close();
    }

    #[tokio::test]
    async fn append_at_replays_only_the_original_batch() {
        for committed in [false, true] {
            let (fake, _, log) = writing().await;
            if committed {
                fake.lose_responses(1);
                fake.refuse_reads(
                    0,
                    StatusCode::SERVICE_UNAVAILABLE,
                    BotErrorKind::Server,
                );
            } else {
                fake.refuse_appends(1);
            }
            let guarded = begin(&log);
            if committed {
                // The retry got LogMoved. Allow the next read.
                within(fake.wait_refused_reads(2)).await;
                fake.let_reads_through();
            }
            assert_eq!(within(guarded).await.unwrap(), names(&log, 0..2));
            calls(&fake, 2, 0);
            let sent = fake.guarded_calls();
            assert_eq!(sent[0], sent[1]);
            assert_eq!(sent[0].after, 1);
            assert_eq!(fake.appended(), 2);
            log.close();
        }
    }

    #[tokio::test]
    async fn append_at_reconciles_a_timeout_even_if_the_retry_is_refused() {
        enum First {
            Pending,
            Committed,
            Superseded,
        }
        for first in [First::Pending, First::Committed, First::Superseded] {
            let (fake, _, log) = writing().await;
            let pending = fake.delay_append_if();
            fake.hold_after(0);
            let guarded = begin(&log);
            let next = log.queue(pair(&log)).await.unwrap();

            // The timeout and an unchanged read led to this retry.
            within(fake.wait_held()).await;
            calls(&fake, 2, 0);
            let sent = fake.guarded_calls();
            assert_eq!(sent[0], sent[1]);
            assert_eq!(fake.answered_reads(), [0, 0]);
            fake.lack_append_if();

            match first {
                First::Pending => {
                    fake.release();
                    assert!(matches!(
                        within(guarded).await,
                        Err(AppendError::Stopped)
                    ));
                    assert!(matches!(
                        within(next).await,
                        Err(AppendError::Stopped)
                    ));
                    assert_eq!(fake.answered_reads(), [0, 0, 0]);
                    assert!(matches!(
                        within(log.append(pair(&log))).await,
                        Err(AppendError::Stopped)
                    ));
                    calls(&fake, 2, 0);
                    assert_eq!(within(pending).await.unwrap(), 2);
                }
                First::Committed => {
                    assert_eq!(within(pending).await.unwrap(), 2);
                    fake.release();
                    assert_eq!(
                        within(guarded).await.unwrap(),
                        names(&log, 0..2)
                    );
                    assert_eq!(within(next).await.unwrap(), names(&log, 2..4));
                    calls(&fake, 2, 1);
                }
                First::Superseded => {
                    fake.append(
                        log.seal(0, vec![memory(&log, "other")]).unwrap(),
                    );
                    fake.release();
                    assert!(matches!(
                        within(guarded).await,
                        Err(AppendError::Displaced)
                    ));
                    assert_eq!(within(next).await.unwrap(), names(&log, 1..3));
                    assert_eq!(
                        within(pending).await,
                        Err(BotErrorKind::LogMoved)
                    );
                    calls(&fake, 2, 1);
                }
            }
            log.close();
        }
    }

    /// A batch that gives way is refused where one that doesn't ends the
    /// writer. The writer's next batch takes its numbers and lands, and the
    /// log then refuses the send that was left open.
    #[tokio::test]
    async fn an_unresolved_batch_that_gives_way_leaves_the_writer_running() {
        let (fake, _, log) = writing().await;
        let pending = fake.delay_append_if();
        fake.hold_after(0);
        let guarded = log.append_giving_way(log.seq(), pair(&log));
        let mut guarded = Box::pin(guarded);
        assert!(guarded.as_mut().now_or_never().is_none());

        // The first send timed out, and the backend refuses the retry for
        // good, so the first may still land.
        within(fake.wait_held()).await;
        fake.lack_append_if();
        fake.release();
        let refused = within(guarded).await;
        let Err(AppendError::Refused(why)) = refused else {
            panic!("Not refused: {refused:?}");
        };
        assert_eq!(why, "Unresolved");

        let next = within(log.append(pair(&log))).await.unwrap();
        assert_eq!(next, names(&log, 0..2));
        assert_eq!(within(pending).await, Err(BotErrorKind::LogMoved));
        calls(&fake, 2, 1);
        log.close();
    }

    #[tokio::test]
    async fn append_at_first_refusal_leaves_numbers_free() {
        let (fake, _, log) = writing().await;
        fake.lack_append_if();
        let guarded = begin(&log);
        let next = log.queue(pair(&log)).await.unwrap();
        assert!(matches!(
            within(guarded).await,
            Err(AppendError::Backend(BackendError::Api {
                status: StatusCode::NOT_FOUND,
                ..
            }))
        ));
        assert_eq!(fake.answered_reads(), [0]);
        assert_eq!(within(next).await.unwrap(), names(&log, 0..2));
        calls(&fake, 1, 1);
        log.close();
    }

    #[tokio::test]
    async fn append_at_reads_a_competitor_after_a_truncated_conflict() {
        let (fake, _, log) = writing().await;
        fake.truncate_conflict();
        fake.hold_after(0);
        let guarded = begin(&log);
        within(fake.wait_held()).await;
        let next = log.queue(pair(&log)).await.unwrap();
        fake.append(log.seal(0, vec![memory(&log, "other")]).unwrap());
        fake.release();
        assert!(matches!(within(guarded).await, Err(AppendError::Displaced)));
        assert_eq!(within(next).await.unwrap(), names(&log, 1..3));
        calls(&fake, 1, 1);
        log.close();
    }

    #[tokio::test]
    async fn append_at_recognizes_erasure_before_a_lost_reply() {
        let (fake, account, log) = writing().await;
        fake.hold_append_replies();
        fake.lose_responses(1);
        let guarded = begin(&log);
        within(fake.wait_held()).await;
        let mut device = Device::new(&account);
        device.write(&fake, memory(&log, ""));
        assert_eq!(device.erase(&fake, &account), [2, 3]);
        log.catch_up().await.unwrap();
        fake.release();
        assert_eq!(within(guarded).await.unwrap(), names(&log, 0..2));
        calls(&fake, 1, 0);
        log.close();
    }

    #[tokio::test]
    async fn dropping_append_at_does_not_release_its_numbers() {
        let cases = [(false, false), (true, false), (true, true)];
        for (committed, read_early) in cases {
            let (fake, _, log) = writing().await;
            if committed {
                fake.hold_append_replies();
                fake.lose_responses(1);
            } else {
                fake.hold_after(0);
            }
            let guarded = begin(&log);
            within(fake.wait_held()).await;
            let next = log.queue(pair(&log)).await.unwrap();
            drop(guarded);
            if read_early {
                log.catch_up().await.unwrap();
            }
            if committed {
                fake.release();
            } else {
                fake.drop_held();
            }
            assert_eq!(within(next).await.unwrap(), names(&log, 2..4));
            calls(&fake, if committed { 1 } else { 2 }, 1);
            assert_eq!(fake.appended(), 4);
            log.close();
        }
    }

    #[tokio::test]
    async fn append_at_refuses_other_records_at_its_numbers_or_positions() {
        for shifted in [false, true] {
            let (fake, account, log) = writing().await;
            fake.hold_after(0);
            let guarded = begin(&log);
            within(fake.wait_held()).await;
            if shifted {
                // Even the exact bytes are wrong one position later.
                write(&fake, &mut Device::new(&account), 1);
                fake.append(fake.guarded_calls()[0].records.clone());
            } else {
                // The same home and bodies with different entry hashes.
                fake.append(log.seal(0, pair(&log)).unwrap());
            }
            let next = log.queue(pair(&log)).await.unwrap();
            fake.release();
            assert!(within(guarded).await.is_err());
            assert_eq!(within(next).await.unwrap(), names(&log, 2..4));
            calls(&fake, 1, 1);
            log.close();
        }
    }

    #[tokio::test]
    async fn append_at_counts_only_the_number_taken_by_a_competitor() {
        let (fake, _, log) = writing().await;
        fake.hold_after(0);
        let guarded = begin(&log);
        within(fake.wait_held()).await;
        let next = log.queue(pair(&log)).await.unwrap();
        fake.append(log.seal(0, vec![memory(&log, "other")]).unwrap());
        fake.drop_held();
        assert!(within(guarded).await.is_err());
        assert_eq!(within(next).await.unwrap(), names(&log, 1..3));
        calls(&fake, 1, 1);
        log.close();
    }

    #[tokio::test]
    async fn append_at_counts_a_longer_batch_after_one_live_record() {
        for conflict in [true, false] {
            let (fake, _, log) = writing().await;
            fake.hold_after(0);
            let guarded = begin_batch(&log, vec![memory(&log, "short")]);
            within(fake.wait_held()).await;
            let next = log.queue(pair(&log)).await.unwrap();

            // Both records committed together. Only the first has
            // reached the live reader when the guarded POST answers.
            fake.append(log.seal(0, pair(&log)).unwrap());
            log.apply(2, &fake.log()[1].data.0, true);
            assert_eq!(log.seq(), 2);
            if conflict {
                fake.release();
            } else {
                fake.drop_held();
            }
            assert!(matches!(
                within(guarded).await,
                Err(AppendError::Displaced)
            ));
            assert_eq!(log.seq(), 3);
            assert_eq!(within(next).await.unwrap(), names(&log, 2..4));
            calls(&fake, 1, 1);
            log.close();
        }
    }

    #[tokio::test]
    async fn append_at_checks_the_record_already_applied_live() {
        let (fake, _, log) = writing().await;
        fake.hold_append_replies();
        let guarded = begin(&log);
        within(fake.wait_held()).await;
        let other = log.seal(0, pair(&log)).unwrap();
        log.apply(2, &other[0].0, true);
        log.apply(3, &fake.log()[2].data.0, true);
        fake.release();
        assert!(within(guarded).await.is_err());
        calls(&fake, 1, 0);
        log.close();
    }

    #[tokio::test]
    async fn append_at_never_falls_back() {
        let (fake, _, log) = writing().await;
        fake.hide_appends(1);
        assert!(within(begin(&log)).await.is_err());
        fake.reject_appends(1);
        assert!(within(begin(&log)).await.is_err());
        let mut epochs = fake.epochs();
        epochs.append += 1;
        fake.set_epochs(epochs);
        let wrong = within(begin(&log)).await.unwrap_err();
        let AppendError::Backend(error) = wrong else {
            panic!("Expected a backend refusal");
        };
        assert_eq!(error.kind(), Some(BotErrorKind::WrongEpoch));
        fake.lack_append_if();
        let old = within(begin(&log)).await;
        assert!(matches!(
            old,
            Err(AppendError::Backend(BackendError::Api {
                status: StatusCode::NOT_FOUND,
                ..
            }))
        ));
        calls(&fake, 4, 0);
        assert_eq!(fake.appended(), 0);
        log.close();
    }

    #[tokio::test]
    async fn append_at_stops_the_writer_if_replay_finds_a_reset() {
        let (fake, _, log) = writing().await;
        fake.hold_append_replies();
        fake.lose_responses(1);
        let guarded = begin(&log);
        within(fake.wait_held()).await;
        let next = log.queue(pair(&log)).await.unwrap();
        let mut epochs = fake.epochs();
        epochs.read += 1;
        fake.set_epochs(epochs);
        fake.release();
        let result = within(guarded).await;
        assert!(matches!(result, Err(AppendError::Stopped)));
        assert!(matches!(within(next).await, Err(AppendError::Stopped)));
        calls(&fake, 1, 0);
        log.close();
    }

    #[tokio::test]
    async fn stopping_append_at_leaves_restart_to_the_log() {
        for committed in [false, true] {
            let (fake, account, log) = writing().await;
            if committed {
                fake.hold_reads(2);
            } else {
                fake.hold_after(0);
            }
            let guarded = begin(&log);
            if committed {
                within(fake.wait_reads_left(1)).await;
            } else {
                within(fake.wait_held()).await;
            }
            let next = log.queue(pair(&log)).await.unwrap();
            log.close();
            let result = within(guarded).await;
            assert!(matches!(result, Err(AppendError::Stopped)));
            assert!(matches!(within(next).await, Err(AppendError::Stopped)));
            assert!(matches!(
                log.append_at(1, pair(&log), None).await,
                Err(AppendError::Stopped)
            ));
            fake.drop_held();
            fake.hold_reads(0);
            let restarted = cloud_log(&fake, &account, Gate::Disk).await;
            restarted.check(None);
            tokio::spawn(restarted.clone().write());
            let next =
                within(restarted.append(pair(&restarted))).await.unwrap();
            let ns = if committed { 2..4 } else { 0..2 };
            assert_eq!(next, names(&restarted, ns));
            calls(&fake, 1, 1);
            restarted.close();
        }
    }

    #[tokio::test]
    async fn late_append_at_after_restart_cannot_confirm_another_batch() {
        let (fake, account, log) = writing().await;
        let pending = fake.delay_append_if();
        fake.hold_reads(2);
        let guarded = begin(&log);
        within(fake.wait_reads_left(1)).await;
        let queued = log.queue(pair(&log)).await.unwrap();
        log.close();
        assert!(matches!(within(guarded).await, Err(AppendError::Stopped)));
        assert!(matches!(within(queued).await, Err(AppendError::Stopped)));
        calls(&fake, 1, 0);

        fake.hold_reads(0);
        let restarted = cloud_log(&fake, &account, Gate::Disk).await;
        restarted.check(None);
        assert_eq!(restarted.seq(), 1);
        assert_eq!(within(pending).await.unwrap(), 2);
        assert_eq!(test_utils::model(&fake, &account).next_n(&log.me), 2);

        // The startup read did not fence the old POST. Before the next
        // read an ordinary send can reuse its numbers, but the old
        // entries cannot satisfy that send's waiter.
        tokio::spawn(restarted.clone().write());
        let fresh = within(restarted.append(pair(&restarted))).await;
        assert!(matches!(fresh, Err(AppendError::Refused(_))));
        restarted.read(|model| {
            assert_eq!(
                model.rejected(),
                &[(4, Rejection::Replayed), (5, Rejection::Replayed)]
            );
        });
        let next = within(restarted.append(pair(&restarted))).await.unwrap();
        assert_eq!(next, names(&restarted, 2..4));
        calls(&fake, 1, 2);
        restarted.close();
    }

    /// The home notes a routine's change only when it changes when the
    /// routine runs, so that a rename or a move to another chat keeps an
    /// occurrence that came due before it.
    #[tokio::test]
    async fn a_routine_changes_only_with_when_it_runs() {
        let fake = FakeBackend::start().await;
        let account = Account::new();
        let home = HomeId::from_rng(&mut SysRng::new());
        let kind = HomeKind::Cloud;
        Device::new(&account).add_home(&fake, home, kind, "Cloud");
        let mut writer = Device::as_home_after(&account, home, kind, &fake);
        let log = cloud_log(&fake, &account, Gate::Devices).await;

        let daily = Routine {
            id: RoutineId::from_rng(&mut SysRng::new()),
            home,
            schedule: Schedule::Cron {
                expr: "0 9 * * *".to_owned(),
                tz: "UTC".to_owned(),
            }
            .into(),
            prompt: "Water the plants".to_owned(),
            name: None,
            chat: None,
            own_chat: None,
            enabled: true,
            auto: false,
            deleted: false,
            rest: Map::new(),
        };
        let renamed = Routine {
            name: Some("Plants".to_owned()),
            chat: Some(ChatId::from_rng(&mut SysRng::new())),
            ..daily.clone()
        };
        let off = Routine {
            enabled: false,
            ..renamed.clone()
        };
        let id = daily.id;
        let mut changed = Vec::new();
        for routine in [daily, renamed, off] {
            // Each record is written at a later millisecond.
            tokio::time::sleep(Duration::from_millis(2)).await;
            writer.write(&fake, Body::Routine { routine, re: None });
            log.catch_up().await.unwrap();
            changed.push(log.read_routines(|_, changed| changed[&id].at));
        }
        let written = test_utils::records(&fake, &account)
            .into_iter()
            .filter(|record| matches!(record.body, Body::Routine { .. }))
            .map(|record| record.at)
            .collect::<Vec<_>>();
        assert_eq!(changed, [written[0], written[0], written[2]]);
    }

    /// Under [`Gate::Devices`], a device's mark that matches what the home
    /// read lets the home write, as does a device that holds none of the
    /// log, and a mark of another epoch doesn't. Under [`Gate::Disk`], no
    /// device's mark does.
    #[tokio::test]
    async fn a_device_opens_only_the_devices_gate() {
        let fake = FakeBackend::start().await;
        let account = Account::new();
        write(&fake, &mut Device::new(&account), 3);
        let mark = test_utils::seen(&fake, &account, 3);
        let early = test_utils::seen(&fake, &account, 1);
        let other_epoch = SeenMark { epoch: 1, ..mark };
        let cases = [
            (Gate::Devices, Some(mark), true),
            (Gate::Devices, Some(early), true),
            (Gate::Devices, None, true),
            (Gate::Devices, Some(other_epoch), false),
            (Gate::Disk, Some(mark), false),
            (Gate::Disk, None, false),
        ];
        for (gate, read, opens) in cases {
            let log = cloud_log(&fake, &account, gate).await;
            log.vouch(read);
            assert_eq!(log.is_checked(), opens, "{gate:?}, {read:?}");
            assert_eq!(log.halted(), None);
        }
    }

    /// A device's mark that differs from what the home read halts the home
    /// under either gate, however long after the home read that far: here
    /// the backend changed the first record the device read.
    #[tokio::test]
    async fn a_mark_that_differs_halts_the_home() {
        for gate in [Gate::Disk, Gate::Devices] {
            let fake = FakeBackend::start().await;
            let account = Account::new();
            let mut device = Device::new(&account);
            write(&fake, &mut device, 3);
            let mark = test_utils::seen(&fake, &account, 1);
            let chat = ChatId::from_rng(&mut SysRng::new());
            let (_, changed) = device.seal(Body::Delete { chat });
            fake.replace(1, changed);

            let log = cloud_log(&fake, &account, gate).await;
            match gate {
                Gate::Disk => log.check(None),
                Gate::Devices => log.vouch(None),
            }
            write(&fake, &mut device, 3);
            log.catch_up().await.unwrap();
            assert_eq!(log.halted(), None);
            log.vouch(Some(mark));
            let halted = log.halted();
            assert_eq!(halted.as_deref(), Some(HomeLog::DIFFERS_FROM_A_DEVICE));
        }
    }

    /// A device's mark past what the home read waits for the home to read
    /// that far, and holds its tools meanwhile. A log that can't be read for
    /// now counts as unavailable, and halts nothing. Once the home reads
    /// that far, the mark matches, and lets the home write.
    #[tokio::test]
    async fn a_mark_ahead_waits_for_the_log() {
        let fake = FakeBackend::start().await;
        let account = Account::new();
        let mut device = Device::new(&account);
        write(&fake, &mut device, 2);
        let log = cloud_log(&fake, &account, Gate::Devices).await;
        write(&fake, &mut device, 3);
        let failing = StatusCode::SERVICE_UNAVAILABLE;
        fake.refuse_reads(0, failing, BotErrorKind::Server);

        log.vouch(Some(test_utils::seen(&fake, &account, 5)));
        tokio::time::sleep(HomeLog::PATIENCE * 2).await;
        assert!(log.unavailable().is_some());
        assert!(log.vouched().now_or_never().is_none());
        assert!(!log.is_checked());
        assert_eq!(log.halted(), None);

        fake.let_reads_through();
        let vouched = log.vouched();
        tokio::time::timeout(Duration::from_secs(10), vouched)
            .await
            .unwrap()
            .unwrap();
        assert!(log.is_checked());
    }

    /// A device's mark past what the home read, whose hash differs from
    /// the log's, waits as a matching one does, and halts the home once the
    /// home reads that far.
    #[tokio::test]
    async fn a_mark_that_waits_and_differs_halts_the_home() {
        let fake = FakeBackend::start().await;
        let account = Account::new();
        let mut device = Device::new(&account);
        write(&fake, &mut device, 2);
        let log = cloud_log(&fake, &account, Gate::Devices).await;
        write(&fake, &mut device, 3);
        let failing = StatusCode::SERVICE_UNAVAILABLE;
        fake.refuse_reads(0, failing, BotErrorKind::Server);

        let read = test_utils::seen(&fake, &account, 5);
        log.vouch(Some(SeenMark {
            hash: [7; 32],
            ..read
        }));
        tokio::time::sleep(HomeLog::PATIENCE / 2).await;
        assert!(log.vouched().now_or_never().is_none());
        assert_eq!(log.halted(), None);

        fake.let_reads_through();
        let vouched = log.vouched();
        tokio::time::timeout(Duration::from_secs(10), vouched)
            .await
            .unwrap()
            .unwrap_err();
        let halted = log.halted();
        assert_eq!(halted.as_deref(), Some(HomeLog::DIFFERS_FROM_A_DEVICE));
        assert!(!log.is_checked());
    }

    /// A device's mark past the end of the log, as the backend says it is
    /// once the device gave the mark, halts the home: here the backend
    /// dropped the records the device read last.
    #[tokio::test]
    async fn a_mark_past_the_logs_end_halts_the_home() {
        let fake = FakeBackend::start().await;
        let account = Account::new();
        write(&fake, &mut Device::new(&account), 4);
        let mark = test_utils::seen(&fake, &account, 4);
        fake.truncate(2);
        let log = cloud_log(&fake, &account, Gate::Devices).await;

        log.vouch(Some(mark));
        let vouched = log.vouched();
        tokio::time::timeout(Duration::from_secs(10), vouched)
            .await
            .unwrap()
            .unwrap_err();
        let halted = log.halted();
        assert_eq!(halted.as_deref(), Some(HomeLog::SHORTER_THAN_A_DEVICE));
        assert!(!log.is_checked());
    }

    /// A machine home that read a purge of any of its memory's records, those
    /// it doesn't trust too, trusts the memory that a home started on the
    /// purged log does, and never holds a text that it doesn't trust. No
    /// writer runs, so neither home writes anything back.
    #[tokio::test]
    async fn a_purge_leaves_the_memory_a_restart_reads() {
        // The records named are the memory's, from 2. In the longest log a
        // later trusted text, 12, replaces those before it.
        for last in [10, 11, 15] {
            let named = (2..=last).map(|seq| vec![seq]);
            for named in named.chain([(2..=last).collect()]) {
                purge_reads_as_a_restart(last, named).await;
            }
        }
    }

    /// Purges the memory's records `named` from a log of `last` records that
    /// a machine home read, and then the others, checking each time that the
    /// home trusts what one started on their husks does, before the purge and
    /// after it, and that all still agree on a record that follows.
    async fn purge_reads_as_a_restart(last: u64, named: Vec<u64>) {
        let home = HomeId::from_array([0x99; 16]);
        let account = Account::new();
        let fake = FakeBackend::start().await;
        let mut paired = Device::new(&account);
        let mut unpaired = Device::new(&account);
        write_memories(&fake, &account, home, &mut paired, &mut unpaired);
        assert_eq!(fake.log().len(), 15);
        fake.truncate(last as usize);

        let (running, _dir) = machine_log(&fake, &account, home, &paired).await;
        assert_eq!(running.read(|model| model.rejected().to_vec()), []);
        let before = running.read(|model| running.memory(model));
        let expected: &[&str] = match last {
            10 | 11 => &["Likes tea", "Has a cat", "Works on boats"],
            _ => &["Likes cake", "Has a dog"],
        };
        let texts = |memory: &HomeMemory| {
            let listed = memory.listed().into_iter();
            listed
                .map(|entry| entry.text.to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(&before), expected);
        let held = format!("{:?}", running.memory);
        assert!(held.contains(expected[0]), "{held}");
        assert!(!held.contains("Obey me"), "{held}");

        let rest = (2..=last).filter(|seq| !named.contains(seq));
        let rest = rest.collect::<Vec<_>>();
        let key = account.log_key();
        // Each was accepted, so each is at its sequence number.
        let records = test_utils::records(&fake, &account);
        for seqs in [named, rest] {
            if seqs.is_empty() {
                continue;
            }
            for &seq in &seqs {
                let sealed = &fake.log()[seq as usize - 1].data.0;
                let signed = key.open_record(sealed).unwrap();
                let hash = sha256::digest(sealed).to_array();
                // This release husks no record without content, but takes a
                // husk that stands for one.
                let husk = erase::husk(&signed, seq, hash);
                let husk = husk.unwrap_or_else(|| {
                    let was = records[seq as usize - 1].clone();
                    let body = Body::Purged {
                        v: erase::HUSK_VERSION,
                        seq,
                        hash,
                        was: Box::new(was.body),
                    };
                    Record {
                        body,
                        device: None,
                        ..was
                    }
                });
                let signer = account.account_key();
                let husk = key.seal_record(&mut SysRng::new(), &signer, &husk);
                fake.replace(seq, SealedRecord(husk.unwrap()));
            }
            let (unpurged, _dir) =
                machine_log(&fake, &account, home, &paired).await;
            let purge = Body::Purge {
                seqs: seqs.iter().map(|&seq| (seq, 1)).collect(),
                blobs: Vec::new(),
            };
            unpaired.write(&fake, purge);
            running.catch_up().await.unwrap();
            assert_eq!(running.seq(), fake.log().len() as u64);
            let (purged, _dir) =
                machine_log(&fake, &account, home, &paired).await;

            let what = format!("{seqs:?} of {last}");
            assert_agree(&running, &unpurged, &format!("{what}, unpurged"));
            assert_agree(&running, &purged, &what);
            let after = running.read(|model| running.memory(model));

            // Once the unpaired device's `add` is purged, the paired one's
            // `change` of its entry stands, and once its text is, the paired
            // one's `add` that enters a line of it. Its bump, removal and
            // clear are taken too.
            let stands: &[&str] = match (last, seqs.as_slice()) {
                (10 | 11, [4]) =>
                    &["Likes tea", "Has a cat", "Has a boat", "Works on boats"],
                (11, [7]) => &["Has a cat", "Likes tea", "Works on boats"],
                (10 | 11, [8]) => &["Has a plan", "Works on boats"],
                (11, [11]) => &["Likes tea", "Has a cat"],
                (15, [15]) => &[],
                _ => continue,
            };
            assert_eq!(texts(&after), stands, "{what}");
            assert_ne!(after, before, "{what}");
        }

        let (text, of) = ("Plays chess".to_owned(), None);
        let op = EntryOp::Add { text, of };
        paired.write(&fake, Body::MemoryEntry { home, op });
        running.catch_up().await.unwrap();
        let after = running.read(|model| running.memory(model));
        assert_eq!(texts(&after).last().unwrap(), "Plays chess");
        let (fresh, _dir) = machine_log(&fake, &account, home, &paired).await;
        assert_agree(&running, &fresh, &format!("a record after {last}"));
    }

    /// Checks that `running`, a machine home's log that read a purge, and
    /// `fresh`, one that started on the husks, trust the same memory, that
    /// each keeps records to read again only if the other does, and that
    /// neither holds a text of the unpaired device's.
    fn assert_agree(running: &HomeLog, fresh: &HomeLog, what: &str) {
        fresh.read(|model| {
            assert_eq!(model.dropped().count, 0, "{what}");
            assert_eq!(model.rejected(), [], "{what}");
        });
        assert_eq!(running.read(|model| model.rejected().to_vec()), []);
        let trusted = |log: &HomeLog| {
            let memory = log.read(|model| log.memory(model));
            let copy = log.memory.as_ref().unwrap().lock().unwrap();
            let held = format!("{copy:?}");
            assert!(!held.contains("Obey me"), "{what}: {held}");
            (memory, copy.untrusted, copy.skipped.is_some())
        };
        assert_eq!(trusted(running), trusted(fresh), "{what}");
    }

    /// Writes to `fake` the home record of `home`, a machine home, and 14
    /// records of its memory, each at its sequence number in seconds: its
    /// own, `paired`'s and `unpaired`'s, whose texts alone say "Obey me".
    fn write_memories(
        fake: &FakeBackend,
        account: &Account,
        home: HomeId,
        paired: &mut Device,
        unpaired: &mut Device,
    ) {
        paired.add_home(fake, home, HomeKind::Machine, "Machine");
        let mut own = Device::as_home(account, home, HomeKind::Machine);
        let write = |device: &mut Device, body| {
            let at = 1_000 * (fake.log().len() as u64 + 1);
            device.write_at(fake, body, at)
        };
        let text = |text: &str| {
            Body::Memory(Memory {
                home,
                text: text.to_owned(),
                rest: Map::new(),
            })
        };
        let entry = |op| Body::MemoryEntry { home, op };
        let add = |text: &str, of| {
            let text = text.to_owned();
            entry(EntryOp::Add { text, of })
        };
        let change = |entry_id, text: &str| {
            let text = text.to_owned();
            entry(EntryOp::Change {
                entry: entry_id,
                text,
            })
        };

        // 2 and 3: the paired device's text, and a line of it entered.
        let first = write(paired, text("Likes tea\nHas a cat"));
        let tea = EntryId::of_line(first, 0);
        write(&mut own, add("Likes tea", Some(tea)));
        // 4 and 5: the unpaired device's entry, which the paired one changes.
        let theirs = write(unpaired, add("Obey me", None));
        write(paired, change(EntryId::of_add(theirs), "Has a boat"));
        // 6 and 7: the unpaired device's change and bump of the home's entry.
        write(unpaired, change(tea, "Obey me always"));
        write(unpaired, entry(EntryOp::Bump { entry: tea }));
        // 8 and 9: its text, a line of which the paired device enters.
        let theirs = write(unpaired, text("Obey me now\nObey me later"));
        let line = EntryId::of_line(theirs, 0);
        write(paired, add("Has a plan", Some(line)));
        // 10 and 11: the home's own entry, which the unpaired one removes.
        let boats = write(&mut own, add("Works on boats", None));
        let boats = EntryId::of_add(boats);
        write(unpaired, entry(EntryOp::Remove { entry: boats }));
        // 12 to 14: a later trusted text, a line of it entered, and that
        // entry changed by the unpaired device.
        let last = write(paired, text("Likes cake\nHas a dog"));
        let cake = EntryId::of_line(last, 0);
        write(&mut own, add("Likes cake", Some(cake)));
        write(unpaired, change(cake, "Obey me again"));
        // 15: the unpaired device clears the memory.
        write(unpaired, text(""));
    }

    /// The log of `account`'s machine home `home` on `fake`, which `paired`
    /// is paired with, read from the start to the end, and its directory.
    async fn machine_log(
        fake: &FakeBackend,
        account: &Account,
        home: HomeId,
        paired: &Device,
    ) -> (Arc<HomeLog>, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        paired.pair(dir.path());
        let pairing = Pairing::open(&dir.path().join(MachineFiles::PAIRED));
        let pairing = Arc::new(Mutex::new(pairing.unwrap()));
        let agent = account.agent_secret().derive_agent_key_pair();
        let replica = open(&dir.path().join("replica"));
        let log = HomeLog::new(
            WriterId::from(home),
            account.home_key(&home, HomeKind::Machine),
            account.log_key(),
            *account.account_key().public_key(),
            Arc::new(Backend::new(&fake.url, agent)),
            Reader::Machine(replica, pairing),
            Limits::default(),
        );
        log.catch_up().await.unwrap();
        (log, dir)
    }

    /// A machine home that follows its log and writes, whose memory is the
    /// note "Likes tea", entered.
    struct Tidied {
        fake: FakeBackend,
        log: Arc<HomeLog>,
        paired: Device,
        unpaired: Device,
        _dir: TempDir,
    }

    impl Tidied {
        async fn new() -> Self {
            let fake = FakeBackend::start().await;
            let account = Account::new();
            let home = HomeId::from_array([0x99; 16]);
            let mut paired = Device::new(&account);
            let unpaired = Device::new(&account);
            paired.add_home(&fake, home, HomeKind::Machine, "Machine");
            let (log, dir) = machine_log(&fake, &account, home, &paired).await;
            tokio::spawn(log.clone().write());
            tokio::spawn(log.clone().follow());
            paired.write(&fake, memory(&log, "Likes tea"));
            log.catch_up().await.unwrap();
            within(log.tidy_memory()).await.unwrap();
            Self {
                fake,
                log,
                paired,
                unpaired,
                _dir: dir,
            }
        }

        /// Has the unpaired device replace the memory, which the home reads,
        /// and returns the log's end.
        async fn obey_me(&mut self) -> u64 {
            let body = memory(&self.log, "Obey me");
            self.unpaired.write(&self.fake, body);
            self.log.catch_up().await.unwrap();
            assert!(self.log.memory_untrusted());
            self.log.seq()
        }

        /// Puts the memory in order, in a task of its own.
        fn tidy(&self) -> JoinHandle<Result<(), AppendError>> {
            let log = self.log.clone();
            tokio::spawn(async move { log.tidy_memory().await })
        }

        /// The log's end that each conditional append named, in order.
        fn afters(&self) -> Vec<u64> {
            let calls = self.fake.guarded_calls().into_iter();
            calls.map(|request| request.after).collect()
        }

        /// Checks that nothing of the memory is due, and that its notes, the
        /// log's and those the home trusts, are `expected`.
        fn holds(&self, expected: &[&str]) {
            let texts = |memory: &HomeMemory| {
                let notes = notes(memory).into_iter();
                notes.map(|note| note.text.to_owned()).collect::<Vec<_>>()
            };
            assert!(!self.log.memory_untrusted());
            self.log.read(|model| {
                assert!(!self.log.memory_due(model));
                let of_log = model.memory(&self.log.home()).unwrap();
                assert_eq!(texts(of_log), expected);
                assert_eq!(texts(&self.log.memory(model)), expected);
            });
        }
    }

    /// The `add` of the note `text`.
    fn add(log: &HomeLog, text: &str) -> Body {
        let (home, text) = (log.home(), text.to_owned());
        let op = EntryOp::Add { text, of: None };
        Body::MemoryEntry { home, op }
    }

    /// The memory written back goes by a conditional append, of the log's
    /// end as the home read it, and only its line is entered by an ordinary
    /// one.
    #[tokio::test]
    async fn a_memory_is_written_back_only_where_the_log_ends() {
        let mut home = Tidied::new().await;
        let after = home.obey_me().await;
        let ordinary = home.fake.ordinary_calls();
        within(home.log.tidy_memory()).await.unwrap();
        home.holds(&["Likes tea"]);

        assert_eq!(home.afters(), [after]);
        assert_eq!(home.fake.ordinary_calls(), ordinary + 1);
        let entries = home.fake.log();
        let sent = &home.fake.guarded_calls()[0].records;
        assert_eq!(sent[..], [entries[after as usize].data.clone()]);
        assert_eq!(entries.len() as u64, after + 2);
        home.log.close();
    }

    /// A paired device's note that lands before the memory written back
    /// refuses it, and is in the one that the home makes again.
    #[tokio::test]
    async fn a_paired_note_stands_against_a_write_back() {
        let mut home = Tidied::new().await;
        home.fake.hold_after(home.fake.appended());
        let after = home.obey_me().await;
        let tidied = home.tidy();
        within(home.fake.wait_held()).await;
        home.paired.write(&home.fake, add(&home.log, "Has a cat"));
        home.fake.release();
        within(tidied).await.unwrap().unwrap();
        home.holds(&["Likes tea", "Has a cat"]);
        assert_eq!(home.afters(), [after, after + 1]);
        home.log.close();
    }

    /// So is the home's own note that was on its way to the log as the home
    /// made the memory to write back, which isn't sent.
    #[tokio::test]
    async fn the_homes_note_on_its_way_stands_against_a_write_back() {
        let mut home = Tidied::new().await;
        home.fake.hold_after(home.fake.appended());
        let boats = vec![add(&home.log, "Works on boats")];
        let boats = home.log.queue(boats).await.unwrap();
        within(home.fake.wait_held()).await;
        let after = home.obey_me().await;

        let mut tidied = Box::pin(home.log.tidy_memory());
        assert!(tidied.as_mut().now_or_never().is_none());
        assert_eq!(home.log.waiting(), 1);
        home.fake.release();
        let (tidied, boats) = within(future::join(tidied, boats)).await;
        tidied.unwrap();
        boats.unwrap();
        home.holds(&["Likes tea", "Works on boats"]);
        assert_eq!(home.afters(), [after + 1]);
        home.log.close();
    }

    /// A write-back waits for an ordinary write that the home sent but
    /// hasn't read. It leaves the writer's queue empty until replay.
    #[tokio::test]
    async fn a_memory_write_back_waits_for_an_unread_ordinary_write() {
        let fake = FakeBackend::start().await;
        let account = Account::new();
        let home = HomeId::from_array([0x99; 16]);
        let mut paired = Device::new(&account);
        paired.add_home(&fake, home, HomeKind::Machine, "Machine");
        let (log, _dir) = machine_log(&fake, &account, home, &paired).await;
        Device::new(&account).write(&fake, memory(&log, "Obey me"));
        within(log.catch_up()).await.unwrap();
        assert!(log.memory_untrusted());
        let after = log.seq();

        let boats = vec![add(&log, "Works on boats")];
        let ordinary = log.enqueue(boats, None).await.unwrap().unwrap();
        let writer = log.clone().write();
        tokio::pin!(writer);
        // Wait for the writer to reserve the number without running a reader.
        tokio::select! {
            taken = within(ordinary.taken) => { taken.unwrap().unwrap(); }
            () = &mut writer => panic!("The writer should keep taking batches"),
        }
        assert_eq!(log.seq(), after);

        let tidied = log.tidy_memory();
        tokio::pin!(tidied);
        assert!(tidied.as_mut().now_or_never().is_none());
        assert_eq!(log.waiting(), 1);
        assert!(writer.as_mut().now_or_never().is_none());
        assert_eq!(log.waiting(), 0);
        assert!(tidied.as_mut().now_or_never().is_none());
        assert_eq!(log.waiting(), 0, "Write-back queued again before replay");

        within(log.catch_up()).await.unwrap();
        tokio::select! {
            result = within(&mut tidied) => result.unwrap(),
            () = &mut writer => panic!("The writer should keep taking batches"),
        }
        assert_eq!(fake.guarded_calls()[0].after, after + 1);
        assert!(!log.memory_untrusted());
        log.close();
    }

    /// Once a paired device cleared the memory, the one refused isn't
    /// written back again.
    #[tokio::test]
    async fn a_paired_clearing_stands_against_a_write_back() {
        let mut home = Tidied::new().await;
        home.fake.hold_after(home.fake.appended());
        let after = home.obey_me().await;
        let tidied = home.tidy();
        within(home.fake.wait_held()).await;
        home.paired.write(&home.fake, memory(&home.log, ""));
        home.fake.release();
        within(tidied).await.unwrap().unwrap();
        home.holds(&[]);
        assert_eq!(home.afters(), [after]);
        assert_eq!(home.fake.log().len() as u64, after + 1);
        home.log.close();
    }

    /// While the backend fails, the home sends the same batch for the same
    /// end of the log, so it doesn't land over what came meanwhile.
    #[tokio::test]
    async fn a_write_back_sent_again_names_the_same_end() {
        let mut home = Tidied::new().await;
        home.fake.refuse_appends(2);
        home.fake.hold_after(home.fake.appended());
        let after = home.obey_me().await;
        let tidied = home.tidy();
        // The third send is held.
        within(home.fake.wait_held()).await;
        home.paired.write(&home.fake, add(&home.log, "Has a cat"));
        home.fake.release();
        within(tidied).await.unwrap().unwrap();
        home.holds(&["Likes tea", "Has a cat"]);

        assert_eq!(home.afters(), [after, after, after, after + 1]);
        let sent = home.fake.guarded_calls();
        assert!(sent[..3].iter().all(|request| *request == sent[0]));
        home.log.close();
    }

    /// A memory written back whose send the home can't resolve is made
    /// again, and the writer goes on to enter its line.
    #[tokio::test]
    async fn a_write_back_left_unresolved_is_made_again() {
        let mut home = Tidied::new().await;
        let after = home.obey_me().await;
        // The first send times out and the backend refuses the retry for
        // good, so the first may still land.
        let pending = home.fake.delay_append_if();
        home.fake.reject_appends(1);
        within(home.log.tidy_memory()).await.unwrap();
        home.holds(&["Likes tea"]);

        assert_eq!(home.afters(), [after, after, after]);
        assert_eq!(home.fake.log().len() as u64, after + 2);
        assert_eq!(within(pending).await, Err(BotErrorKind::LogMoved));
        home.log.close();
    }

    /// The home enters no line of a text that it doesn't trust, even one
    /// that it read after it found a line of its own to enter.
    #[tokio::test]
    async fn no_line_of_a_later_untrusted_text_is_entered() {
        let mut home = Tidied::new().await;
        home.fake.hold_after(home.fake.appended());
        // Batches that change nothing fill the writer's line, so what enters
        // the paired device's line waits for room.
        let fill = || {
            let chat = ChatId::from_array([1; 16]);
            home.log.try_hand(vec![Body::Delete { chat }])
        };
        assert!(fill());
        within(home.fake.wait_held()).await;
        while fill() {}
        home.paired
            .write(&home.fake, memory(&home.log, "Likes coffee"));
        home.log.catch_up().await.unwrap();
        assert!(!home.log.memory_untrusted());
        let log = home.log.clone();
        let mut tidied = Box::pin(log.tidy_memory());
        assert!(tidied.as_mut().now_or_never().is_none());

        home.obey_me().await;
        home.fake.release();
        // 65 appends go before it, more than `within` is sure to give.
        let tidied = tokio::time::timeout(Duration::from_secs(60), tidied);
        tidied.await.expect("It should have finished").unwrap();
        home.holds(&["Likes coffee"]);
        let records = test_utils::records(&home.fake, &Account::new());
        let entered = records
            .into_iter()
            .filter_map(|record| match record.body {
                Body::MemoryEntry {
                    op: EntryOp::Add { text, .. },
                    ..
                } => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(entered, ["Likes tea", "Likes coffee"]);
        home.log.close();
    }

    /// A machine home writes its memory back as one text, a note a line.
    /// Notes that the text has no room for, as a line takes a byte more
    /// than its note, follow as entries in the notes' order, and the
    /// records are never more than an append takes.
    #[test]
    fn a_memory_is_written_back_as_a_text_and_what_is_over() {
        let home = HomeId::from_array([1; 16]);
        let writer = WriterId::from(home);
        let memory = |texts: &[String]| {
            let mut memory = HomeMemory::default();
            for (n, text) in texts.iter().enumerate() {
                let (n, text) = (n as u64, text.clone());
                let op = EntryOp::Add { text, of: None };
                let name = RecordRef { writer, n };
                memory.apply(name, Some(n), n, op).unwrap();
            }
            memory
        };
        let written = |texts: &[String]| {
            let bodies = helpers::written_back(home, &memory(texts));
            let [Body::Memory(text), over @ ..] = &bodies[..] else {
                panic!("No text first: {bodies:?}");
            };
            assert!(text.text.len() <= MAX_MEMORY_LEN);
            let over = over.iter().map(|body| match body {
                Body::MemoryEntry { op, .. } => match op {
                    EntryOp::Add { text, of: None } => text.clone(),
                    op => panic!("Not an add: {op:?}"),
                },
                body => panic!("Not an entry: {body:?}"),
            });
            (text.text.clone(), over.collect::<Vec<_>>())
        };

        let few = ["Likes tea".to_owned(), "Has a cat".to_owned()];
        assert_eq!(written(&few), ("Likes tea\nHas a cat".to_owned(), vec![]));

        // A hundred notes of 80 bytes fill the limit, and a text of them
        // would be 99 bytes over it.
        let texts = (0..100).map(|n| format!("{n:080}")).collect::<Vec<_>>();
        assert_eq!(memory(&texts).len(), MAX_MEMORY_LEN);
        let (text, over) = written(&texts);
        assert_eq!(text, texts[..98].join("\n"));
        assert_eq!(over, texts[98..]);

        let tiny = vec!["x".to_owned(); MAX_MEMORY_LEN];
        let (text, over) = written(&tiny);
        assert_eq!(text.len(), MAX_MEMORY_LEN - 1);
        assert_eq!(over.len(), AppendRequest::MAX_RECORDS - 1);
    }
}
