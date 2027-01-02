//! The log's model: what the log says, read in sequence order. A home and
//! every client keep it with the same pure reducer, [`Model::apply`], so
//! that they never disagree about a chat, its tree or what is pending.
//!
//! # Rules
//!
//! A record's signature is checked first, against its writer's key: a
//! home's own once a `home` record names it, and otherwise the account key,
//! which signs every device's. So a home's first record must follow the
//! `home` record that names it. A record that fails is *dropped* as if it
//! weren't in the log, and [`Model::dropped`] notes it. Unlike a rejected
//! record, it doesn't count for its writer, so nobody can spend another
//! writer's `n`. So is a record of another epoch than the model's: it isn't
//! of this log. A husk is checked as [`erase`](crate::log::erase) says, and
//! read as the record it stands for.
//!
//! Each kind of record has a writer and preconditions (see [`Body`]). A
//! record that breaks them is *rejected*: it changes nothing but its
//! writer's count, and [`Model::rejected`] notes it with a [`Rejection`].
//! The reducer never panics, and a rejected record poisons nothing but
//! what depends on it, as the nodes a home writes after a rejected one.
//!
//! - Only devices write `home`, `settings`, `privacy`, `delete`, `read`,
//!   `deposit`, `bot_order` and `tool_allow`. A device may write any `request`,
//!   and a home only one whose record names itself.
//! - A chat's `chat`, `node`, `head`, `usage` and `bot` records are its home's,
//!   and a routine's, a connection's, a connector's and a secret's are its
//!   home's: another writer's are rejected. A home is a writer some `home`
//!   record named.
//! - A home's `memory` and `memory_entry` records are a device's or that
//!   home's: another home's is rejected, as is one for a home unknown or
//!   retired. What they leave of a home's memory, [`HomeMemory`] says: a
//!   `memory` record replaces everything, and a `memory_entry` that names an
//!   entry the home doesn't have then, or enters a line that isn't the latest
//!   text's or was entered before, is rejected.
//! - The `about` record is any device's or home's, and the latest wins. The
//!   model notes, for each of its fields, the record that last changed its
//!   value ([`AboutEntry`]): one that repeats a value changes neither.
//! - A connection's `disconnected` state is final: a later record for it is
//!   rejected. So is a connector's `removed` state.
//! - A `tool_allow` names a known home, not retired, and a connector of that
//!   home that isn't removed. The latest for them wins ([`Model::tool_allow`]).
//! - A home's key never changes: a `home` record that names another for a known
//!   home is rejected.
//! - Retiring a home is final. It cancels the home's pending requests, and
//!   records from the retired home, requests to it and any later `home` record
//!   for it, whether or not it would bring it back, are rejected.
//! - A chat is created by its first `chat` record and never changes home. After
//!   its `delete`, records for it and new requests for it are rejected, and its
//!   pending requests are cancelled. A `delete` frees nothing.
//! - A `bot` record makes its chat, created and not deleted, a bot, or with no
//!   ghost a chat again, and the latest wins. The model keeps when the chat
//!   last became a bot ([`Bot::since`]), when the person pinned it
//!   ([`Bot::pin`]), and a deleted chat's bot ([`Model::was_bot`]).
//! - The latest `bot_order` record orders the pinned bots. Of the bots the
//!   record names, the model keeps each pinned as of the record, once
//!   ([`Model::bot_order`]). A bot unpinned, made a chat again or deleted
//!   leaves the order, so that pinned again it comes after the bots the order
//!   names.
//! - A `read` names a number below its own. Of each chat, the model keeps the
//!   largest number its `read`s name ([`Model::seen`]), so one written late
//!   changes nothing. A `read` of a chat not created, or deleted, keeps
//!   nothing, and a `delete` forgets what its chat's kept. The model keeps the
//!   number of the first `read` too, of any chat ([`Model::reads_from`]):
//!   before it, nothing said what a user saw.
//! - A node's id is new, and its parent is its chat's head: `None` in an empty
//!   chat. The node becomes the head. A `head` record moves the head to a known
//!   node, or empties the chat.
//! - A `usage` names a known node of its chat. The model keeps, of each node,
//!   the sum of the `usage` records that name it for each model, saturating
//!   ([`Model::usage`]), so that many records cost no more than one.
//! - An approval node's parent is the gated tool call it answers.
//! - A user node's `author` is the writer of the request it names in `from`, or
//!   without one, its home.
//! - A request is routed by its record's `home` and `chat` alone, whatever its
//!   kind, so one of a kind this reader doesn't know is pending as any other.
//!   The home is known and not retired, and the chat, if named, is known (by a
//!   `chat` record or a pending `new_chat` or `fork`), that home's and not
//!   deleted. Beyond that, a kind of v1 about a chat names it and any other
//!   names none ([`Request::names_chat`]), a `new_chat` or `fork` creates a new
//!   chat, which it makes requestable, and a `routine`'s home is its record's.
//! - A request's `run` is a home's, and names an enabled routine of that home
//!   and an occurrence after the routine's last run, which it becomes
//!   ([`Model::last_run`]). So each occurrence runs once. The run goes ahead
//!   without asking if the routine has `auto` set as the run is written
//!   ([`PendingRequest::auto`]), whatever the routine says later.
//! - A request's `trial` says something only in a home's request without `run`,
//!   and rejects nothing. Such a request is a try of the routine it names,
//!   whatever the log says of the routine ([`PendingRequest::trial`]), and
//!   moves no last run. The try goes ahead without asking if the routine is
//!   that home's, not deleted, and has `auto` set as the try is written.
//! - A record whose `re` names a request pending at the writer, of a kind that
//!   answers it (see [`log`](crate::log)), and about the record's chat if it
//!   has one, answers it. Any other `re` answers nothing, but the record still
//!   applies. One that names a routed request is noted in
//!   [`Model::stray_answers`], unless the request was cancelled. The server may
//!   place a request after its answer, so an `re` that names no routed request
//!   is remembered, and judged only if that request is routed later. So an
//!   answer to a request that was rejected, or never written, is never noted.
//! - A writer's `n` that repeats is a replay, and rejected, as is the largest
//!   `n`, which has no successor. One that skips is a [`Skip`]: the server
//!   withheld records.
//! - A `purge` is a device's, and names numbers below its own, ascending and
//!   apart, and at most as many numbers and files as one purge takes
//!   ([`PurgeRequest`]). It empties what the model holds of the records it
//!   names, and they are owed no more.
//!
//! # Turns
//!
//! A turn's requests are answered when the turn ends, so a chat with an
//! unanswered one is running ([`Model::running`]). Each turn request's user
//! node names it in `from`, which [`PendingRequest::user_node`] gives back,
//! so a home that restarts mid-turn continues from the head without
//! writing the user node twice.
//!
//! # Withholding
//!
//! A machine home takes requests only from devices paired with it, which no
//! other reader can tell. So that is no rule of the reducer's, which reads a
//! log alike for every reader: the home marks the rest as *withheld*
//! ([`Model::withhold`]). A withheld request is none of the home's work and
//! runs no chat, but it can still be answered, as by the ack that refuses it.
//!
//! # Erasing
//!
//! The model notes, of each record it doesn't drop, rejected or not, what
//! a device may erase of it ([`Body::blanked`]), and [`Model::owed`] gives
//! what is owed now. A record is of a chat by its fields alone: a `chat`
//! or a `node` by its `chat`, a `request` by its record's chat or the chat
//! it creates, and an `ack` by the chat of the request it names, once that
//! is routed. A `memory_entry` record is of an entry by its fields alone
//! too: the one its `add` makes if it is taken, or the one its `change`
//! names. A husk notes nothing, and a `purge` takes what it names off.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ops::Range,
};

use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;
use serde::de::DeserializeSeed;

use crate::{
    api::PurgeRequest,
    enclave::PrivacyLevel,
    ghost::Ghost,
    ids::{
        BlobHash, ChatId, ConnectionId, ConnectorId, Effort, HomeId, ModelId,
        NodeId, RoutineId, WriterId,
    },
    log::{
        About, Body, Connection, ConnectionState, Connector, ConnectorState,
        Deposit, EntryId, EntryOp, Home, ModelChoice, ModelSelection,
        ModelTarget, Node, Outcome, Payload, Privacy, PrivacyChange,
        PrivacyField, PrivacyRevision, Prompt, Record, RecordRef, Request,
        Routine, RoutineRun, Settings, SignedRecord, ToolAllow, Usage,
        UserSecret,
        erase::{HUSK_VERSION, Owed},
        model::memory::HomeMemory,
    },
    share::{ShareId, ShareRecord},
};

pub mod memory;

/// The log's model. See the [module docs](self).
#[derive(Clone, Debug)]
pub struct Model {
    /// The account key's, which signs devices' records.
    account_pk: ed25519::PublicKey,
    /// The log's epoch, whose records alone it applies. `None` until it
    /// adopts one.
    epoch: Option<u32>,
    /// The last sequence number applied, 0 before any.
    seq: u64,
    /// Counted positions whose meaning is known for model selection.
    /// A replica may have only a hash for an uncounted position.
    selection_positions: u64,
    homes: BTreeMap<HomeId, Home>,
    settings: Option<Settings>,
    privacy: PrivacyPreferences,
    /// The latest deposit record for each key host, oldest first.
    deposits: Vec<Deposit>,
    shares: BTreeMap<ShareId, ShareState>,
    /// Every chat created, deleted ones included.
    chats: BTreeMap<ChatId, Chat>,
    /// Latest accepted records. Even a deleted chat needs its title's
    /// sequence number until the purge clears it.
    chat_records: BTreeMap<ChatId, ChatRecords>,
    /// Every chat a `delete` named, created or not.
    deleted: BTreeSet<ChatId>,
    /// Each chat that is a bot, or was one when deleted.
    bots: BTreeMap<ChatId, Bot>,
    /// The pinned bots in the person's order ([`Self::bot_order`]).
    bot_order: Vec<ChatId>,
    /// Of each chat created and not deleted, the largest `seen` of its
    /// `read` records.
    reads: BTreeMap<ChatId, u64>,
    /// The sequence number of the first `read` record, of any chat.
    reads_from: Option<u64>,
    /// The homes that pending `new_chat` and `fork` requests name for chats
    /// not yet created.
    requested_chats: BTreeMap<ChatId, HomeId>,
    nodes: BTreeMap<NodeId, Entry>,
    /// The sum of the `usage` records that name each node, by model.
    usage: BTreeMap<NodeId, BTreeMap<ModelId, Usage>>,
    routines: BTreeMap<RoutineId, Routine>,
    /// The occurrence of each routine last run.
    last_runs: BTreeMap<RoutineId, u64>,
    prompts: BTreeMap<HomeId, Prompt>,
    /// Each home's memory that a record wrote.
    memories: BTreeMap<HomeId, HomeMemory>,
    about: Option<AboutEntry>,
    connections: BTreeMap<ConnectionId, Connection>,
    /// The sequence number of the record that last wrote each connection
    /// connected, as only a flow does.
    connected_at: BTreeMap<ConnectionId, u64>,
    /// The sequence numbers of the record that first wrote each connection
    /// and of the one that disconnected it, if any.
    lifetimes: BTreeMap<ConnectionId, (u64, Option<u64>)>,
    connectors: BTreeMap<ConnectorId, Connector>,
    /// The sequence number of the record that last wrote each connector
    /// connected.
    connector_connected_at: BTreeMap<ConnectorId, u64>,
    /// The latest `tool_allow` of each home's connector.
    tool_allows: BTreeMap<(HomeId, ConnectorId), ToolAllow>,
    /// Each home's secrets, by name, deleted ones included.
    secrets: BTreeMap<(HomeId, String), UserSecret>,
    /// Every request routed, by its name.
    requests: BTreeMap<RecordRef, RequestState>,
    /// The pending requests, by sequence number.
    pending: BTreeMap<u64, PendingRequest>,
    /// The first user node that names each request in `from`.
    user_nodes: BTreeMap<RecordRef, NodeId>,
    /// Answers to requests not seen yet, in log order.
    early_answers: BTreeMap<RecordRef, Vec<EarlyAnswer>>,
    /// Each writer's `n` for its next record.
    writers: BTreeMap<WriterId, u64>,
    skips: Vec<Skip>,
    missing: Vec<Range<u64>>,
    dropped: Dropped,
    rejected: Vec<(u64, Rejection)>,
    stray_answers: Vec<(u64, StrayAnswer)>,
    erasable: Erasable,
}

#[derive(Clone, Debug)]
enum ShareState {
    Live(ShareRecord),
    Stopped { home: HomeId, revision: u64 },
}

/// Account preferences only. No edit authorizes sending a chat's history.
/// The locked model and its fixed flag remain in [`Settings`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrivacyPreferences {
    /// The predecessor for the next edit. None until the first.
    pub revision: Option<PrivacyRevision>,
    pub tee_only: bool,
    /// The preference alone. Use [`Model::non_tee_memory_allowed`] for
    /// the effective setting for both reads and writes.
    pub non_tee_memory: bool,
    pub warn_on_switch: bool,
    pub unlocked_model: ModelChoice,
}

impl Default for PrivacyPreferences {
    fn default() -> Self {
        Self {
            revision: None,
            tee_only: true,
            non_tee_memory: false,
            warn_on_switch: true,
            unlocked_model: ModelChoice::Unset,
        }
    }
}

impl PrivacyPreferences {
    fn apply(&mut self, revision: PrivacyRevision, edit: Privacy) {
        let Privacy::V1 { after, change } = edit else {
            *self = Self {
                revision: Some(revision),
                ..Self::default()
            };
            return;
        };

        // Even a concurrent or repeated restriction must invalidate
        // outstanding grants. A later edit cannot rely on an ignored grant.
        let current = after == self.revision;
        match change {
            PrivacyChange::TeeOnly(on) if current || on => self.tee_only = on,
            PrivacyChange::NonTeeMemory(on) if current || !on =>
                self.non_tee_memory = on,
            PrivacyChange::WarnOnSwitch(on) if current || on =>
                self.warn_on_switch = on,
            PrivacyChange::UnlockedModel(choice) if current =>
                self.unlocked_model = choice,
            _ => return,
        }
        self.revision = Some(revision);
    }
}

/// What a device may erase, of the records the model doesn't drop, by
/// sequence number, from which [`Model::owed`] finds what it owes.
#[derive(Clone, Debug, Default)]
struct Erasable {
    /// Each chat's records that hold content.
    chats: BTreeMap<ChatId, BTreeSet<u64>>,
    /// Each home's `memory` records that hold content.
    memories: BTreeMap<HomeId, BTreeSet<u64>>,
    /// Each home's `memory_entry` records that hold content, by the entry
    /// each is of.
    entries: BTreeMap<HomeId, BTreeMap<EntryId, BTreeSet<u64>>>,
    /// The `ack` records that hold content and answer requests not routed
    /// yet, by the request. They move to its chat once it is routed.
    acks: BTreeMap<RecordRef, BTreeSet<u64>>,
    /// Each file, with the records that refer to it, whether or not they
    /// hold content this release knows. Forgotten once none do.
    blobs: BTreeMap<BlobHash, BTreeSet<u64>>,
    /// The latest `memory` record of each home that cleared it: one whose
    /// writer left its text empty, and no husk.
    cleared: BTreeMap<HomeId, u64>,
    /// The latest `memory` record of each home of which no line waited,
    /// while it was the home's latest: each was entered, or it had none,
    /// as a husk has none.
    entered: BTreeMap<HomeId, u64>,
}

/// The records a model selection must name in a live chat.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SelectionContext {
    pub selection: RecordRef,
    pub history: Option<RecordRef>,
    pub privacy: Option<PrivacyRevision>,
}

impl SelectionContext {
    fn unchanged_except_chat(&self, intent: &ModelSelection) -> bool {
        self.history == intent.history && self.privacy == intent.privacy
    }
}

#[derive(Clone, Debug)]
struct ChatRecords {
    selection: ChatRevision,
    history: Option<ChatRevision>,
    change: Option<SelectionChange>,
}

/// A chat record with no `re`. Only the home's next count can confirm it.
#[derive(Clone, Debug)]
struct SelectionChange {
    previous: ChatRevision,
    result: Option<Box<SelectionResult>>,
}

impl SelectionChange {
    fn purged(&self, named: &BTreeSet<u64>) -> bool {
        named.contains(&self.previous.seq)
            || self.result.as_ref().is_some_and(|result| {
                named.contains(&result.request_seq)
                    || named.contains(&result.ack_seq)
            })
    }
}

/// The original choice and the positions a later purge can name.
#[derive(Clone, Debug)]
struct SelectionResult {
    request: RecordRef,
    request_seq: u64,
    ack_seq: u64,
    intent: ModelSelection,
}

/// The writer is always the chat's home. A husk still supersedes the
/// previous revision, but supplies no count for a selection.
#[derive(Copy, Clone, Debug)]
struct ChatRevision {
    seq: u64,
    n: Option<u64>,
}

/// A chat, as its records leave it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Chat {
    pub id: ChatId,
    pub home: HomeId,
    pub title: String,
    pub model: Option<ModelId>,
    /// The effort its turns ask the model for; `None` for the model's
    /// default.
    pub effort: Option<Effort>,
    /// The least private level that any of its records names; `None` if
    /// none names one, as for a chat recorded before levels.
    pub level: Option<PrivacyLevel>,
    /// `None` while empty.
    pub head: Option<NodeId>,
    /// The nodes written for it, in log order.
    pub nodes: Vec<NodeId>,
}

/// A chat that its latest `bot` record made a bot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bot {
    pub chat: ChatId,
    pub ghost: Ghost,
    /// When the chat last became a bot, in unix milliseconds by its home's
    /// clock. A record that only changes the ghost keeps `since`.
    pub since: u64,
    /// When the person pinned the bot, in unix milliseconds by its home's
    /// clock, or `None` while it isn't pinned. A record that keeps the pin
    /// keeps `pin`, so that pinned bots keep their order.
    pub pin: Option<u64>,
}

/// A node, where the log put it, and the nodes under it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub node: Node,
    pub seq: u64,
    /// In log order.
    pub children: Vec<NodeId>,
}

/// What the user set about themselves, as the latest `about` record leaves
/// it, with who last changed the value of each of its fields.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AboutEntry {
    pub about: About,
    /// `None` until a record changes the name.
    pub name_changed: Option<Change>,
    /// `None` until a record changes the time zone.
    pub tz_changed: Option<Change>,
}

/// A record's change of a value.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Change {
    /// A device, or a home.
    pub writer: WriterId,
    /// When it was written, in unix milliseconds by its writer's clock.
    pub at: u64,
}

/// A request no record has answered yet.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingRequest {
    /// The request's name, which its answer's `re` gives.
    pub re: RecordRef,
    pub seq: u64,
    /// When its writer wrote it, as its record says.
    pub at: u64,
    /// The home that must answer it.
    pub home: HomeId,
    /// The chat its answer must be about: its record's, or the chat a
    /// `new_chat` or `fork` creates.
    pub chat: Option<ChatId>,
    pub request: Request,
    /// For a routine's run, the routine and the time it runs for.
    pub run: Option<RoutineRun>,
    /// For a try of a routine by hand, the routine.
    pub trial: Option<RoutineId>,
    /// For a routine's run or try, whether the routine had `auto` set as
    /// the request was written, so that its turn goes ahead without asking.
    pub auto: bool,
    /// For a turn's request, the user node that names it in `from`, once
    /// written. A `regenerate` has none.
    pub user_node: Option<NodeId>,
    /// Whether this reader won't act on it ([`Model::withhold`]).
    pub withheld: bool,
}

/// A gap in a writer's count: the records numbered `missing`, which the
/// reader never saw.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Skip {
    pub writer: WriterId,
    pub missing: Range<u64>,
    /// Where the skip showed: the writer's next record.
    pub seq: u64,
}

/// The records dropped as not of this log.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Dropped {
    pub count: u64,
    /// The sequence numbers of the last few, oldest first, and why each.
    pub last: VecDeque<(u64, DropCause)>,
}

/// Why a record was dropped.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum DropCause {
    /// Not signed by its writer's key, so it is nobody's; or a husk that
    /// doesn't hold ([`erase`](crate::log::erase)).
    Signature,
    /// Of another epoch than the model's, or read before it had one.
    Epoch,
}

/// A record that [`Model::apply`] accepted, now that its signature is
/// checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Accepted {
    pub record: Record,
    /// The request the record answered, if any.
    pub answered: Option<PendingRequest>,
}

/// Why [`Model::apply`] didn't apply a record.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, thiserror::Error)]
pub enum NotApplied {
    /// At or before the last sequence number. Changes nothing, and isn't
    /// noted.
    #[error("Out of sequence order")]
    OutOfOrder,
    /// Not signed by its writer's key, or of another epoch, so it isn't of
    /// this log. Dropped as if it weren't in the log, and noted in
    /// [`Model::dropped`].
    #[error("Not signed by its writer, or of another epoch")]
    Dropped,
    /// Signed by its writer, but breaking a rule. It counts for its writer
    /// and changes nothing else, and [`Model::rejected`] notes it.
    #[error("Rejected: {rejection}")]
    Rejected { re: RecordRef, rejection: Rejection },
}

/// Why a record was rejected.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, thiserror::Error)]
pub enum Rejection {
    #[error("Doesn't open or parse")]
    Unreadable,
    #[error("Its writer's count repeats")]
    Replayed,
    #[error("Its writer's count can't go on")]
    Overflow,
    #[error("Not a version this reader knows")]
    Version,
    #[error("Only devices write this kind")]
    NotDevice,
    #[error("Only homes write this kind")]
    NotHome,
    #[error("Not from the home of the chat, routine or memory")]
    NotItsHome,
    #[error("No such home")]
    UnknownHome,
    #[error("The home is retired")]
    HomeRetired,
    #[error("A home's key can't change")]
    KeyChanged,
    #[error("No such chat")]
    UnknownChat,
    #[error("The chat is deleted")]
    ChatDeleted,
    #[error("The chat already exists or is requested")]
    ChatExists,
    #[error("A chat or routine can't change homes")]
    HomeChanged,
    #[error("The node already exists")]
    NodeExists,
    #[error("The node's parent isn't its chat's head")]
    NotAtHead,
    #[error("No such head node")]
    UnknownNode,
    #[error("An approval of no gated tool call, or not under it")]
    BadApproval,
    #[error("A user node's author isn't its request's writer or its home")]
    WrongAuthor,
    #[error("The chat, routine or connector is another home's")]
    OtherHome,
    #[error("Names a chat its kind isn't about, or none for a kind that is")]
    WrongChat,
    #[error("No such routine")]
    UnknownRoutine,
    #[error("The routine is disabled")]
    RoutineDisabled,
    #[error("The routine ran at or after this occurrence")]
    RanAlready,
    #[error("The connection is disconnected")]
    Disconnected,
    #[error("No such connector")]
    UnknownConnector,
    #[error("The connector is removed")]
    Removed,
    #[error("A purge names a number not below its own, or too many")]
    BadPurge,
    #[error("A read names a number not below its own")]
    BadRead,
    #[error("No such entry of the home's memory")]
    NoEntry,
    #[error("Not a line of the home's latest memory text, or entered before")]
    NoLine,
    #[error("The shared copy's revision changed")]
    ShareChanged,
}

/// Why a record's `re` answered nothing.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, thiserror::Error)]
pub enum StrayAnswer {
    #[error("Answers a request already answered")]
    Second,
    #[error("Answers a request for another home")]
    OtherHome,
    #[error("Answers a request about another chat")]
    OtherChat,
    #[error("Not a kind of record that answers the request")]
    WrongKind,
}

#[derive(Copy, Clone, Debug)]
struct RequestState {
    /// Its sequence number, which keys `pending` until it is answered.
    seq: u64,
    /// The chat its answer must be about, which its acks are records of.
    chat: Option<ChatId>,
    /// The routine whose run or try by hand it is, if either.
    routine: Option<RoutineId>,
    /// Whether it is a send marked `continues`.
    continues: bool,
    original_selection: Option<OriginalSelection>,
    /// Cancelled by a `delete` or a retirement, so that a late answer is
    /// no stray.
    cancelled: bool,
}

/// The original device selection matched the log just before its request.
#[derive(Copy, Clone, Debug)]
struct OriginalSelection;

/// A record that names a request in `re`, by what kind of answer it is.
#[derive(Copy, Clone, Debug)]
enum Answer {
    Ack,
    Head,
    Chat,
    Routine,
    Connection {
        connection: ConnectionId,
        disconnected: bool,
    },
    Connector {
        connector: ConnectorId,
        removed: bool,
    },
    Approval {
        call: NodeId,
        allow: bool,
    },
    /// A node that isn't an approval, which answers nothing.
    Node,
}

/// An answer to a request not seen yet.
#[derive(Copy, Clone, Debug)]
struct EarlyAnswer {
    seq: u64,
    home: HomeId,
    chat: Option<ChatId>,
    answer: Answer,
}

impl Model {
    /// The model of an empty log of epoch `epoch`, whose devices sign with
    /// the account key `account_pk`.
    pub fn new(account_pk: ed25519::PublicKey, epoch: u32) -> Self {
        let mut model = Self::awaiting_epoch(account_pk);
        model.epoch = Some(epoch);
        model
    }

    /// The model of an empty log whose epoch is unknown, as an empty
    /// replica's before its first read. It applies no record until it
    /// [adopts](Self::adopt) an epoch.
    pub fn awaiting_epoch(account_pk: ed25519::PublicKey) -> Self {
        Self {
            account_pk,
            epoch: None,
            seq: 0,
            selection_positions: 0,
            homes: BTreeMap::new(),
            settings: None,
            privacy: PrivacyPreferences::default(),
            deposits: Vec::new(),
            shares: BTreeMap::new(),
            chats: BTreeMap::new(),
            chat_records: BTreeMap::new(),
            deleted: BTreeSet::new(),
            bots: BTreeMap::new(),
            bot_order: Vec::new(),
            reads: BTreeMap::new(),
            reads_from: None,
            requested_chats: BTreeMap::new(),
            nodes: BTreeMap::new(),
            usage: BTreeMap::new(),
            routines: BTreeMap::new(),
            last_runs: BTreeMap::new(),
            prompts: BTreeMap::new(),
            memories: BTreeMap::new(),
            about: None,
            connections: BTreeMap::new(),
            connected_at: BTreeMap::new(),
            lifetimes: BTreeMap::new(),
            connectors: BTreeMap::new(),
            connector_connected_at: BTreeMap::new(),
            tool_allows: BTreeMap::new(),
            secrets: BTreeMap::new(),
            requests: BTreeMap::new(),
            pending: BTreeMap::new(),
            user_nodes: BTreeMap::new(),
            early_answers: BTreeMap::new(),
            writers: BTreeMap::new(),
            skips: Vec::new(),
            missing: Vec::new(),
            dropped: Dropped::default(),
            rejected: Vec::new(),
            stray_answers: Vec::new(),
            erasable: Erasable::default(),
        }
    }

    // --- Reading the log --- //

    /// Applies `record`, at sequence number `seq`, if its writer signed it
    /// in this log's epoch, and hands it back checked: a husk as the record
    /// it stands for. Sequence numbers must rise; a gap is noted in
    /// [`Self::missing`].
    pub fn apply(
        &mut self,
        seq: u64,
        record: SignedRecord,
    ) -> Result<Accepted, NotApplied> {
        self.advance(seq)?;
        self.check_signature(seq, &record)?;
        // Count the envelope first so the selection sees any gap here.
        // Even an uncounted replay may have erasable content.
        let counted = self.count(seq, &record.record);
        let original_selection = self.original_selection(&record);
        let husk = matches!(record.record.body, Body::Purged { .. });
        let erasable = record.blanked().is_some();
        let record = record.into_record();
        self.note_erasable(seq, &record, erasable);
        let result = counted.and_then(|()| {
            self.apply_body(seq, record.clone(), original_selection)
        });
        match result {
            Ok(answered) => {
                self.note_chat_record(seq, &record, husk, answered.as_ref());
                self.note_memory_record(seq, &record, husk);
                Ok(Accepted { record, answered })
            }
            Err(rejection) => {
                self.rejected.push((seq, rejection));
                let re = record.as_ref();
                Err(NotApplied::Rejected { re, rejection })
            }
        }
    }

    /// Notes a record at `seq` that didn't open or parse: a key holder's
    /// bug, a later version's, or the server's tampering.
    pub fn apply_unreadable(&mut self, seq: u64) -> Result<(), NotApplied> {
        self.advance(seq)?;
        self.rejected.push((seq, Rejection::Unreadable));
        Ok(())
    }

    /// Withholds the request `re` names, if it is pending: this reader won't
    /// act on it ([`Self::pending`] and [`Self::open_turn`] skip it), but it
    /// is answered as any other. For the home it asks, which alone knows
    /// whom it answers. No client calls it.
    pub fn withhold(&mut self, re: &RecordRef) {
        let pending = self
            .requests
            .get(re)
            .and_then(|state| self.pending.get_mut(&state.seq));
        if let Some(pending) = pending {
            pending.withheld = true;
        }
    }

    fn advance(&mut self, seq: u64) -> Result<(), NotApplied> {
        if seq <= self.seq {
            return Err(NotApplied::OutOfOrder);
        }
        if seq > self.seq + 1 {
            self.missing.push(self.seq + 1..seq);
        }
        self.seq = seq;
        Ok(())
    }

    /// Checks that its writer's key signed the record, or that it is a husk
    /// that holds, in this log's epoch; otherwise notes it as dropped.
    fn check_signature(
        &mut self,
        seq: u64,
        signed: &SignedRecord,
    ) -> Result<(), NotApplied> {
        let signed_ok = match &signed.record.body {
            Body::Purged { .. } =>
                signed.husk_hash(&self.account_pk, seq).is_some(),
            _ => {
                let home = HomeId::from_array(signed.record.writer.to_array());
                let pk = self
                    .homes
                    .get(&home)
                    .map_or(&self.account_pk, |home| &home.pk);
                signed.is_signed_by(pk)
            }
        };
        let cause = if !signed_ok {
            DropCause::Signature
        } else if Some(signed.record.epoch) != self.epoch {
            DropCause::Epoch
        } else {
            return Ok(());
        };
        self.dropped.note(seq, cause);
        Err(NotApplied::Dropped)
    }

    /// Check before unpacking husks and discarding a device's `trial`.
    /// A reservation suffices for routing, but a selection needs a chat.
    fn original_selection(
        &self,
        signed: &SignedRecord,
    ) -> Option<OriginalSelection> {
        let Body::Request {
            chat: Some(chat),
            request:
                Request::SelectModel {
                    intent: Some(intent),
                },
            run: None,
            trial: None,
            ..
        } = &signed.record.body
        else {
            return None;
        };
        self.check_device(signed.record.writer).ok()?;
        self.matching_selection(chat, intent)?;

        // Buffered tags accept ordinals. Compare the whole signed object
        // with the writer's shape, rejecting duplicates at every depth.
        // A record has up to seven fields and adds two levels to the intent.
        let mut json = serde_json::Deserializer::from_slice(&signed.json);
        let source = PrivacyField::<7>(5).deserialize(&mut json).ok()?;
        (source == serde_json::to_value(&signed.record).ok()?)
            .then_some(OriginalSelection)
    }

    /// Counts the record against its writer, noting a skip.
    fn count(&mut self, seq: u64, record: &Record) -> Result<(), Rejection> {
        let next_n = self.writers.entry(record.writer).or_default();
        if record.n < *next_n {
            return Err(Rejection::Replayed);
        }
        let after = record.n.checked_add(1).ok_or(Rejection::Overflow)?;
        if record.n > *next_n {
            self.skips.push(Skip {
                writer: record.writer,
                missing: *next_n..record.n,
                seq,
            });
        }
        *next_n = after;

        // For a later list, `erase::replaces` checks only the body
        // kind. Even a rejected replacement could hide another chat's
        // rewrite, so it cannot establish continuity for any selection.
        if !matches!(record.body, Body::Purged { v, .. } if v > HUSK_VERSION) {
            self.selection_positions += 1;
        }
        Ok(())
    }

    /// Notes what a device may erase of a record the model doesn't drop:
    /// its files, and the record itself if `erasable`
    /// ([`SignedRecord::blanked`]). One its count rejects, as a replay, is
    /// noted too: a husk of it is rejected the same.
    fn note_erasable(&mut self, seq: u64, record: &Record, erasable: bool) {
        let index = &mut self.erasable;
        for blob in record.body.blobs() {
            index.blobs.entry(blob).or_default().insert(seq);
        }
        if !erasable {
            return;
        }
        let chat = match &record.body {
            Body::Chat { chat, .. } => Some(*chat),
            Body::Node(node) => Some(node.chat),
            Body::Request { chat, request, .. } => chat.or(request.creates()),
            Body::Ack { re, .. } => match self.requests.get(re) {
                Some(state) => state.chat,
                None => {
                    index.acks.entry(*re).or_default().insert(seq);
                    None
                }
            },
            Body::Memory(memory) => {
                index.memories.entry(memory.home).or_default().insert(seq);
                None
            }
            Body::MemoryEntry { home, op } => {
                let entry = match op {
                    EntryOp::Add { of, .. } =>
                        of.unwrap_or(EntryId::of_add(record.as_ref())),
                    EntryOp::Change { entry, .. } => *entry,
                    // The others hold no content.
                    _ => return,
                };
                let entries = index.entries.entry(*home).or_default();
                entries.entry(entry).or_default().insert(seq);
                None
            }
            _ => None,
        };
        if let Some(chat) = chat {
            index.chats.entry(chat).or_default().insert(seq);
        }
    }

    /// Notes, of an accepted `memory` or `memory_entry` record, what
    /// [`Self::owed`] goes by for its home's `memory` records: whether the
    /// latest cleared the memory, and whether a line of it still waits.
    fn note_memory_record(&mut self, seq: u64, record: &Record, husk: bool) {
        let index = &mut self.erasable;
        let home = match &record.body {
            Body::Memory(memory) => {
                // A husk's text was emptied by whoever erased it.
                if memory.text.is_empty() && !husk {
                    index.cleared.insert(memory.home, seq);
                }
                memory.home
            }
            // Only an `add` that enters a line leaves fewer waiting.
            Body::MemoryEntry {
                home,
                op: EntryOp::Add { of: Some(_), .. },
            } => *home,
            _ => return,
        };
        self.note_entered(home);
    }

    /// Notes `home`'s latest `memory` record as one of which no line
    /// waits, if none does.
    fn note_entered(&mut self, home: HomeId) {
        let memory = self.memories.get(&home);
        let entered = memory.filter(|memory| !memory.waits());
        let text = entered.and_then(HomeMemory::text);
        if let Some(seq) = text.and_then(|text| text.seq) {
            self.erasable.entered.insert(home, seq);
        }
    }

    /// Applies the body of a counted record; returns the request it
    /// answered, if any.
    fn apply_body(
        &mut self,
        seq: u64,
        record: Record,
        original_selection: Option<OriginalSelection>,
    ) -> Result<Option<PendingRequest>, Rejection> {
        if record.v != Record::VERSION {
            return Err(Rejection::Version);
        }
        let name = record.as_ref();
        let writer = record.writer;
        let home = self.home_of(writer).and_then(|home| self.homes.get(&home));
        if home.is_some_and(|home| home.retired) {
            return Err(Rejection::HomeRetired);
        }

        let answered = match record.body {
            Body::Home(home) => {
                self.check_device(writer)?;
                self.apply_home(home)?;
                None
            }
            Body::Settings(settings) => {
                self.check_device(writer)?;
                self.settings = Some(settings);
                None
            }
            Body::Privacy(edit) => {
                self.check_device(writer)?;
                self.privacy
                    .apply(PrivacyRevision { seq, record: name }, edit);
                None
            }
            Body::Deposit(deposit) => {
                self.check_device(writer)?;
                let cert_key = &deposit.key_host.cert_key;
                self.deposits.retain(|d| d.key_host.cert_key != *cert_key);
                self.deposits.push(deposit);
                None
            }
            Body::Request {
                home,
                chat,
                request,
                run,
                trial,
            } => {
                self.apply_request(
                    seq,
                    name,
                    record.at,
                    home,
                    chat,
                    request,
                    run,
                    trial,
                    original_selection,
                )?;
                None
            }
            Body::Delete { chat } => {
                self.check_device(writer)?;
                self.deleted.insert(chat);
                self.reads.remove(&chat);
                self.bot_order.retain(|bot| *bot != chat);
                self.requested_chats.remove(&chat);
                self.cancel(|pending| pending.chat == Some(chat));
                None
            }
            Body::Read { chat, seen } => {
                self.check_device(writer)?;
                if seen >= seq {
                    return Err(Rejection::BadRead);
                }
                self.reads_from.get_or_insert(seq);
                if self.chat(&chat).is_some() {
                    let read = self.reads.entry(chat).or_default();
                    *read = (*read).max(seen);
                }
                None
            }
            Body::Chat {
                chat,
                home,
                title,
                model,
                effort,
                level,
                re,
            } => {
                if WriterId::from(home) != writer {
                    return Err(Rejection::NotItsHome);
                }
                if !self.homes.contains_key(&home) {
                    return Err(Rejection::UnknownHome);
                }
                if self.deleted.contains(&chat) {
                    return Err(Rejection::ChatDeleted);
                }
                if self.chat_home(chat).is_some_and(|h| h != home) {
                    return Err(Rejection::HomeChanged);
                }
                let answered =
                    self.answer(seq, home, re, Some(chat), Answer::Chat);
                self.apply_chat(chat, home, title, model, effort, level);
                answered
            }
            Body::Node(node) => self.apply_node(seq, writer, node)?,
            Body::Head { chat, head, re } => {
                let home = self.check_chats_home(writer, chat)?;
                if head.is_some_and(|head| !self.nodes.contains_key(&head)) {
                    return Err(Rejection::UnknownNode);
                }
                let answered =
                    self.answer(seq, home, re, Some(chat), Answer::Head);
                self.chats.get_mut(&chat).expect("Checked").head = head;
                answered
            }
            Body::Usage {
                chat,
                node,
                model,
                usage,
            } => {
                self.check_chats_home(writer, chat)?;
                let entry =
                    self.nodes.get(&node).ok_or(Rejection::UnknownNode)?;
                if entry.node.chat != chat {
                    return Err(Rejection::WrongChat);
                }
                let sum = self.usage.entry(node).or_default();
                let sum = sum.entry(model).or_default();
                *sum = sum.saturating_add(usage);
                None
            }
            Body::Bot { chat, ghost, pin } => {
                self.check_chats_home(writer, chat)?;
                let was = self.bots.remove(&chat);
                if let Some(ghost) = ghost {
                    let since = was.as_ref().map_or(record.at, |bot| bot.since);
                    let pinned = was.and_then(|bot| bot.pin);
                    let pin = pin.then(|| pinned.unwrap_or(record.at));
                    let bot = Bot {
                        chat,
                        ghost,
                        since,
                        pin,
                    };
                    self.bots.insert(chat, bot);
                }
                // An unpinned bot leaves the person's order.
                if self.bots.get(&chat).is_none_or(|bot| bot.pin.is_none()) {
                    self.bot_order.retain(|bot| *bot != chat);
                }
                None
            }
            Body::BotOrder { bots } => {
                self.check_device(writer)?;
                let mut named = BTreeSet::new();
                let order = bots
                    .into_iter()
                    .filter(|chat| {
                        let bot = self.bot(chat);
                        bot.is_some_and(|bot| bot.pin.is_some())
                            && named.insert(*chat)
                    })
                    .collect::<Vec<_>>();
                self.bot_order = order;
                None
            }
            Body::Ack { re, .. } => {
                let home = self.home_of(writer).ok_or(Rejection::NotHome)?;
                self.answer(seq, home, Some(re), None, Answer::Ack)
            }
            Body::Routine { routine, re } => {
                let home = self.home_of(writer).ok_or(Rejection::NotHome)?;
                if routine.home != home {
                    return Err(Rejection::NotItsHome);
                }
                let moved = self
                    .routines
                    .get(&routine.id)
                    .is_some_and(|old| old.home != routine.home);
                if moved {
                    return Err(Rejection::HomeChanged);
                }
                let answered =
                    self.answer(seq, home, re, None, Answer::Routine);
                self.routines.insert(routine.id, routine);
                answered
            }
            Body::Prompt(prompt) => {
                let home = self.home_of(writer).ok_or(Rejection::NotHome)?;
                self.prompts.insert(home, prompt);
                None
            }
            Body::Memory(memory) => {
                let home = memory.home;
                self.check_memory_writer(writer, &home)?;
                let of_home = self.memories.entry(home).or_default();
                of_home.write(name, Some(seq), record.at, memory);
                None
            }
            Body::MemoryEntry { home, op } => {
                self.check_memory_writer(writer, &home)?;
                let at = record.at;
                match self.memories.get_mut(&home) {
                    Some(of_home) => of_home.apply(name, Some(seq), at, op)?,
                    // A rejected record leaves the home without a memory.
                    None => {
                        let mut of_home = HomeMemory::default();
                        of_home.apply(name, Some(seq), at, op)?;
                        self.memories.insert(home, of_home);
                    }
                }
                None
            }
            Body::About(about) => {
                let before = self.about.as_ref();
                let at = record.at;
                self.about = Some(AboutEntry::then(before, about, writer, at));
                None
            }
            Body::Connection { connection, re } => {
                let home = self.home_of(writer).ok_or(Rejection::NotHome)?;
                if connection.home != home {
                    return Err(Rejection::NotItsHome);
                }
                if let Some(old) = self.connections.get(&connection.id) {
                    if old.home != home {
                        return Err(Rejection::HomeChanged);
                    }
                    if old.state.is_disconnected() {
                        return Err(Rejection::Disconnected);
                    }
                }
                let answer = Answer::Connection {
                    connection: connection.id,
                    disconnected: connection.state.is_disconnected(),
                };
                let answered = self.answer(seq, home, re, None, answer);
                if connection.state == ConnectionState::Connected {
                    self.connected_at.insert(connection.id, seq);
                }
                let (_, ended) =
                    self.lifetimes.entry(connection.id).or_insert((seq, None));
                if connection.state.is_disconnected() {
                    *ended = Some(seq);
                }
                self.connections.insert(connection.id, connection);
                answered
            }
            Body::Connector { connector, re } => {
                let home = self.home_of(writer).ok_or(Rejection::NotHome)?;
                if connector.home != home {
                    return Err(Rejection::NotItsHome);
                }
                if let Some(old) = self.connectors.get(&connector.id) {
                    if old.home != home {
                        return Err(Rejection::HomeChanged);
                    }
                    if old.state.is_removed() {
                        return Err(Rejection::Removed);
                    }
                }
                let answer = Answer::Connector {
                    connector: connector.id,
                    removed: connector.state.is_removed(),
                };
                let answered = self.answer(seq, home, re, None, answer);
                if connector.state == ConnectorState::Connected {
                    self.connector_connected_at.insert(connector.id, seq);
                }
                self.connectors.insert(connector.id, connector);
                answered
            }
            Body::ToolAllow(allow) => {
                self.check_device(writer)?;
                match self.homes.get(&allow.home) {
                    None => return Err(Rejection::UnknownHome),
                    Some(home) if home.retired =>
                        return Err(Rejection::HomeRetired),
                    Some(_) => (),
                }
                let connector = self
                    .connectors
                    .get(&allow.connector)
                    .ok_or(Rejection::UnknownConnector)?;
                if connector.home != allow.home {
                    return Err(Rejection::OtherHome);
                }
                if connector.state.is_removed() {
                    return Err(Rejection::Removed);
                }
                let key = (allow.home, allow.connector);
                self.tool_allows.insert(key, allow);
                None
            }
            Body::Secret(secret) => {
                let home = self.home_of(writer).ok_or(Rejection::NotHome)?;
                if secret.home != home {
                    return Err(Rejection::NotItsHome);
                }
                let name = (home, secret.name.clone());
                self.secrets.insert(name, secret);
                None
            }
            Body::Share(share) => {
                if home.is_none_or(|home| home.home != share.home) {
                    return Err(Rejection::NotItsHome);
                }
                if share.revision != ShareRecord::FIRST_REVISION
                    || self.shares.contains_key(&share.id)
                {
                    return Err(Rejection::ShareChanged);
                }
                self.shares
                    .insert(share.id.clone(), ShareState::Live(share));
                None
            }
            Body::ShareStopped {
                home: creator,
                id,
                revision,
            } => {
                if home.is_none_or(|home| home.home != creator) {
                    return Err(Rejection::NotItsHome);
                }
                if self.share(&id).is_none_or(|share| {
                    share.home != creator || share.revision != revision
                }) {
                    return Err(Rejection::ShareChanged);
                }
                self.shares.insert(
                    id,
                    ShareState::Stopped {
                        home: creator,
                        revision,
                    },
                );
                None
            }
            Body::Purge { seqs, blobs } => {
                self.check_device(writer)?;
                let named = Self::check_purge(seq, &seqs, &blobs)?;
                self.apply_purge(&named, &blobs);
                None
            }
            // A husk comes here as the record it stands for.
            Body::Purged { .. } | Body::Unknown => None,
        };
        Ok(answered)
    }

    /// Adds or changes a home, cancelling its requests if it retires.
    fn apply_home(&mut self, home: Home) -> Result<(), Rejection> {
        if let Some(old) = self.homes.get(&home.home) {
            if old.retired {
                return Err(Rejection::HomeRetired);
            }
            if old.pk != home.pk {
                return Err(Rejection::KeyChanged);
            }
        }
        let (id, retired) = (home.home, home.retired);
        self.homes.insert(id, home);
        if retired {
            self.cancel(|pending| pending.home == id);
        }
        Ok(())
    }

    /// Routes `request` to `home`, as pending there unless an earlier record
    /// answered it, and notes the routine it runs. See the module's rules.
    fn apply_request(
        &mut self,
        seq: u64,
        name: RecordRef,
        at: u64,
        home: HomeId,
        chat: Option<ChatId>,
        request: Request,
        run: Option<RoutineRun>,
        trial: Option<RoutineId>,
        original_selection: Option<OriginalSelection>,
    ) -> Result<(), Rejection> {
        // A home asks only of itself, and runs only its own routines.
        let writer = self.home_of(name.writer);
        if writer.is_some_and(|writer| writer != home) {
            return Err(Rejection::NotItsHome);
        }
        let trial = Self::tried(writer.is_some(), run, trial);
        let auto = match (&run, trial) {
            (Some(run), _) =>
                self.check_run(writer.ok_or(Rejection::NotHome)?, run)?.auto,
            (None, Some(routine)) => self
                .routine(&routine)
                .is_some_and(|routine| routine.home == home && routine.auto),
            (None, None) => false,
        };
        match self.homes.get(&home) {
            None => return Err(Rejection::UnknownHome),
            Some(home) if home.retired => return Err(Rejection::HomeRetired),
            Some(_) => (),
        }
        if let Some(chat) = chat {
            if self.deleted.contains(&chat) {
                return Err(Rejection::ChatDeleted);
            }
            match self.chat_home(chat) {
                None => return Err(Rejection::UnknownChat),
                Some(its) if its != home => return Err(Rejection::OtherHome),
                Some(_) => (),
            }
        }

        // What only the kinds this reader knows need.
        if request
            .names_chat()
            .is_some_and(|names| names != chat.is_some())
        {
            return Err(Rejection::WrongChat);
        }
        let creates = request.creates();
        if let Some(created) = creates {
            if self.deleted.contains(&created) {
                return Err(Rejection::ChatDeleted);
            }
            if self.chat_home(created).is_some() {
                return Err(Rejection::ChatExists);
            }
        }
        if let Request::Routine(routine) = &request
            && routine.home != home
        {
            return Err(Rejection::OtherHome);
        }

        if let Some(created) = creates {
            self.requested_chats.insert(created, home);
        }
        if let Some(run) = run {
            self.last_runs.insert(run.routine, run.at);
        }

        let pending = PendingRequest {
            re: name,
            seq,
            at,
            home,
            chat: chat.or(creates),
            request,
            run,
            trial,
            auto,
            user_node: self.user_nodes.get(&name).copied(),
            withheld: false,
        };
        let state = RequestState {
            seq,
            chat: pending.chat,
            routine: pending.routine(),
            continues: pending.continues(),
            original_selection,
            cancelled: false,
        };
        self.requests.insert(name, state);
        let acks = self.erasable.acks.remove(&name);
        if let (Some(acks), Some(chat)) = (acks, pending.chat) {
            self.erasable.chats.entry(chat).or_default().extend(acks);
        }

        // Judge the answers that came before it.
        let mut answered = false;
        let early = self.early_answers.remove(&name).unwrap_or_default();
        for early in early {
            let stray = match answered {
                true => Some(StrayAnswer::Second),
                false => Self::check_answer(
                    &pending,
                    early.home,
                    early.chat,
                    early.answer,
                ),
            };
            match stray {
                Some(stray) => self.stray_answers.push((early.seq, stray)),
                None => answered = true,
            }
        }
        if answered {
            self.forget_requested_chat(&pending);
        } else {
            self.pending.insert(seq, pending);
        }
        Ok(())
    }

    /// The routine that a request with `run` and `trial` is a try of, if it
    /// is one, written by a home if `by_home`.
    fn tried(
        by_home: bool,
        run: Option<RoutineRun>,
        trial: Option<RoutineId>,
    ) -> Option<RoutineId> {
        // A try is a home's and no run: any other `trial` says nothing.
        trial.filter(|_| by_home && run.is_none())
    }

    fn note_chat_record(
        &mut self,
        seq: u64,
        record: &Record,
        husk: bool,
        answered: Option<&PendingRequest>,
    ) {
        let revision = ChatRevision {
            seq,
            n: (!husk).then_some(record.n),
        };
        let chat = match &record.body {
            Body::Chat { chat, re, .. } => {
                self.chat_records
                    .entry(*chat)
                    .and_modify(|records| {
                        records.change = (!husk && re.is_none()).then_some(
                            SelectionChange {
                                previous: records.selection,
                                result: None,
                            },
                        );
                        records.selection = revision;
                    })
                    .or_insert(ChatRecords {
                        selection: revision,
                        history: None,
                        change: None,
                    });
                return;
            }
            Body::Ack {
                outcome: Outcome::Done,
                cut: false,
                ..
            } if !husk => {
                if let Some(request) = answered {
                    self.note_selection_result(seq, record.n, request);
                }
                return;
            }
            Body::Node(node) => node.chat,
            Body::Head { chat, .. } => *chat,
            _ => return,
        };
        let records = self.chat_records.get_mut(&chat).expect("Checked chat");
        records.history = Some(revision);
        records.change = None;
    }

    fn note_selection_result(
        &mut self,
        seq: u64,
        n: u64,
        request: &PendingRequest,
    ) {
        let Some((chat, intent)) = request.selection() else {
            return;
        };
        let Some(context) = self.selection_context(&chat) else {
            return;
        };
        if context.selection.n.checked_add(1) != Some(n)
            || !self
                .matches_selection_revision(&chat, request, intent, &context)
        {
            return;
        }
        let change = self
            .chat_records
            .get_mut(&chat)
            .and_then(|r| r.change.as_mut())
            .expect("Matched revision");
        change.result = Some(Box::new(SelectionResult {
            request: request.re,
            request_seq: request.seq,
            ack_seq: seq,
            intent: intent.clone(),
        }));
    }

    /// Whether the current chat record could be the first half of this
    /// request's confirmation.
    fn matches_selection_revision(
        &self,
        chat: &ChatId,
        request: &PendingRequest,
        intent: &ModelSelection,
        context: &SelectionContext,
    ) -> bool {
        let records = self.chat_records.get(chat).expect("Live chat");
        let Some(change) = &records.change else {
            return false;
        };

        let privacy_permits = match &intent.target {
            ModelTarget::Tee(_) => true,
            ModelTarget::ZdrConfirmed(_) => !self.privacy.tee_only,
            ModelTarget::ZdrWarningOff(_) =>
                !self.privacy.tee_only && !self.privacy.warn_on_switch,
        };

        // Routing and answer matching fix the writer. Compare counts
        // against the chat just replaced and the ack that answered.
        self.requests[&request.re].original_selection.is_some()
            && request.seq < records.selection.seq
            && change.previous.n == Some(intent.selection.n)
            && context.unchanged_except_chat(intent)
            && privacy_permits
            && self.chats[chat].model.as_ref() == Some(intent.target.model())
    }

    /// Creates `chat`, or changes its title, model and effort.
    fn apply_chat(
        &mut self,
        chat: ChatId,
        home: HomeId,
        title: String,
        model: Option<ModelId>,
        effort: Option<Effort>,
        level: Option<PrivacyLevel>,
    ) {
        if let Some(existing) = self.chats.get_mut(&chat) {
            existing.title = title;
            existing.model = model;
            existing.effort = effort;
            // `None` is below every level, so it changes nothing.
            existing.level = existing.level.max(level);
            return;
        }
        self.requested_chats.remove(&chat);
        let new = Chat {
            id: chat,
            home,
            title,
            model,
            effort,
            level,
            head: None,
            nodes: Vec::new(),
        };
        self.chats.insert(chat, new);
    }

    /// Adds `node` at its chat's head, which it becomes.
    fn apply_node(
        &mut self,
        seq: u64,
        writer: WriterId,
        node: Node,
    ) -> Result<Option<PendingRequest>, Rejection> {
        let home = self.check_chats_home(writer, node.chat)?;
        if self.nodes.contains_key(&node.id) {
            return Err(Rejection::NodeExists);
        }
        if node.parent != self.chats[&node.chat].head {
            return Err(Rejection::NotAtHead);
        }
        let answer = match &node.payload {
            Payload::Approval { call, allow, .. } => {
                let gated = self.nodes.get(call).is_some_and(|entry| {
                    matches!(
                        entry.node.payload,
                        Payload::ToolCall { gate: Some(_), .. }
                    )
                });
                if node.parent != Some(*call) || !gated {
                    return Err(Rejection::BadApproval);
                }
                Answer::Approval {
                    call: *call,
                    allow: *allow,
                }
            }
            Payload::User { author, from, .. } => {
                let request_writer = from.map(|from| from.writer);
                if *author != request_writer.unwrap_or(home.into()) {
                    return Err(Rejection::WrongAuthor);
                }
                Answer::Node
            }
            _ => Answer::Node,
        };
        let answered = self.answer(seq, home, node.re, Some(node.chat), answer);

        let id = node.id;
        if let Payload::User {
            from: Some(from), ..
        } = node.payload
        {
            self.link_user_node(from, id);
        }
        if let Some(parent) = node.parent {
            let parent = self.nodes.get_mut(&parent).expect("The head");
            parent.children.push(id);
        }
        let chat = self.chats.get_mut(&node.chat).expect("Checked");
        chat.nodes.push(id);
        chat.head = Some(id);
        let entry = Entry {
            node,
            seq,
            children: Vec::new(),
        };
        self.nodes.insert(id, entry);
        Ok(answered)
    }

    /// Ties user node `node` to request `from`, unless another user node is
    /// tied to it already.
    fn link_user_node(&mut self, from: RecordRef, node: NodeId) {
        if self.user_nodes.contains_key(&from) {
            return;
        }
        self.user_nodes.insert(from, node);
        let pending = self
            .requests
            .get(&from)
            .and_then(|state| self.pending.get_mut(&state.seq));
        if let Some(pending) = pending {
            pending.user_node = Some(node);
        }
    }

    /// Cancels the pending requests `cancels` picks.
    fn cancel(&mut self, cancels: impl Fn(&PendingRequest) -> bool) {
        self.pending.retain(|_, pending| {
            let cancelled = cancels(pending);
            if cancelled {
                let state = self.requests.get_mut(&pending.re);
                state.expect("Pending requests are routed").cancelled = true;
            }
            !cancelled
        });
    }

    /// Answers the request `re` names, if `answer` answers it, and returns
    /// the request; otherwise notes the stray answer. See the module's rules.
    fn answer(
        &mut self,
        seq: u64,
        home: HomeId,
        re: Option<RecordRef>,
        chat: Option<ChatId>,
        answer: Answer,
    ) -> Option<PendingRequest> {
        let re = re?;
        let Some(state) = self.requests.get(&re) else {
            let early = EarlyAnswer {
                seq,
                home,
                chat,
                answer,
            };
            self.early_answers.entry(re).or_default().push(early);
            return None;
        };
        let stray = match self.pending.get(&state.seq) {
            Some(pending) => Self::check_answer(pending, home, chat, answer),
            None if state.cancelled => None,
            None => Some(StrayAnswer::Second),
        };
        if let Some(stray) = stray {
            self.stray_answers.push((seq, stray));
            return None;
        }
        let answered = self.pending.remove(&state.seq)?;
        self.forget_requested_chat(&answered);
        Some(answered)
    }

    /// Forgets the chat that an answered `new_chat` or `fork` asked for. Its
    /// home created the chat by now, or refused it.
    fn forget_requested_chat(&mut self, answered: &PendingRequest) {
        if let Some(chat) = answered.request.creates() {
            self.requested_chats.remove(&chat);
        }
    }

    /// Why `answer`, from `home` and about `chat`, doesn't answer
    /// `pending`, if it doesn't.
    fn check_answer(
        pending: &PendingRequest,
        home: HomeId,
        chat: Option<ChatId>,
        answer: Answer,
    ) -> Option<StrayAnswer> {
        if pending.home != home {
            return Some(StrayAnswer::OtherHome);
        }
        if chat.is_some_and(|chat| pending.chat != Some(chat)) {
            return Some(StrayAnswer::OtherChat);
        }
        let fits = match (answer, &pending.request) {
            (Answer::Ack, _) => true,
            (Answer::Head, Request::SetHead { .. }) => true,
            (
                Answer::Chat,
                Request::Fork { .. }
                | Request::Rename { .. }
                | Request::SetModel { .. },
            ) => true,
            (Answer::Routine, Request::Routine(_)) => true,
            (
                Answer::Connection {
                    connection,
                    disconnected,
                },
                Request::Disconnect {
                    connection: asked, ..
                },
            ) => connection == *asked && disconnected,
            (
                Answer::Connector { connector, removed },
                Request::RemoveConnector { connector: asked },
            ) => connector == *asked && removed,
            (
                Answer::Approval { call, allow },
                Request::Approve {
                    call: asked,
                    allow: asked_allow,
                    ..
                },
            ) => call == *asked && allow == *asked_allow,
            _ => false,
        };
        (!fits).then_some(StrayAnswer::WrongKind)
    }

    /// The sequence numbers that the `purge` at `seq` names in `runs`, if
    /// they are ascending, apart and below `seq`, and it names at most as
    /// many numbers and files as one purge takes.
    fn check_purge(
        seq: u64,
        runs: &[(u64, u64)],
        blobs: &[BlobHash],
    ) -> Result<BTreeSet<u64>, Rejection> {
        if blobs.len() > PurgeRequest::MAX_BLOBS {
            return Err(Rejection::BadPurge);
        }
        let (mut named, mut next) = (BTreeSet::new(), 1);
        for &(first, count) in runs {
            let end = first
                .checked_add(count)
                .filter(|end| count > 0 && first >= next && *end <= seq)
                .ok_or(Rejection::BadPurge)?;
            if named.len() as u64 + count > PurgeRequest::MAX_HUSKS as u64 {
                return Err(Rejection::BadPurge);
            }
            named.extend(first..end);
            next = end;
        }
        Ok(named)
    }

    /// Empties what the model holds of the records `named`, and forgets
    /// them and `blobs`, which are erased.
    fn apply_purge(&mut self, named: &BTreeSet<u64>, blobs: &[BlobHash]) {
        // A reader starting from a husk has no original request either.
        for seq in named {
            if let Some(pending) = self.pending.get(seq) {
                let state = self.requests.get_mut(&pending.re).expect("Routed");
                state.original_selection = None;
            }
        }
        for entry in self.nodes.values_mut() {
            if named.contains(&entry.seq) {
                entry.node.blank();
            }
        }
        for (chat, records) in &mut self.chat_records {
            if records.change.as_ref().is_some_and(|c| c.purged(named)) {
                records.change = None;
            }
            if named.contains(&records.selection.seq) {
                records.selection.n = None;
                records.change = None;
                let chat = self.chats.get_mut(chat).expect("A chat's title");
                chat.title.clear();
            }
            if let Some(history) = &mut records.history
                && named.contains(&history.seq)
            {
                history.n = None;
                records.change = None;
            }
        }

        // A reader starting from the husks reads none of these texts.
        for memory in self.memories.values_mut() {
            memory.erase(|seq| named.contains(&seq));
        }

        // Nor does that reader find a line waiting of a `memory` record
        // named, its home's latest or not, as a husk has none. A record
        // that the model rejected has a husk that it rejects too.
        let index = &mut self.erasable;
        let rejected = &self.rejected;
        for (home, seqs) in &index.memories {
            let purged = seqs.iter().rev().filter(|seq| named.contains(seq));
            let latest = purged.copied().find(|seq| {
                rejected.binary_search_by_key(seq, |(seq, _)| *seq).is_err()
            });
            if let Some(husk) = latest {
                let entered = index.entered.entry(*home).or_default();
                *entered = husk.max(*entered);
            }
        }

        let forget = |seqs: &mut BTreeSet<u64>| {
            seqs.retain(|seq| !named.contains(seq));
            !seqs.is_empty()
        };
        index.chats.retain(|_, seqs| forget(seqs));
        index.memories.retain(|_, seqs| forget(seqs));
        index.entries.retain(|_, entries| {
            entries.retain(|_, seqs| forget(seqs));
            !entries.is_empty()
        });
        index.acks.retain(|_, seqs| forget(seqs));
        index
            .blobs
            .retain(|blob, seqs| !blobs.contains(blob) && forget(seqs));
    }

    /// Checks that `run` is of an enabled routine of `home`, at an
    /// occurrence after its last run, and returns the routine.
    fn check_run(
        &self,
        home: HomeId,
        run: &RoutineRun,
    ) -> Result<&Routine, Rejection> {
        let routine = self
            .routine(&run.routine)
            .ok_or(Rejection::UnknownRoutine)?;
        if routine.home != home {
            return Err(Rejection::NotItsHome);
        }
        if !routine.enabled {
            return Err(Rejection::RoutineDisabled);
        }
        let last = self.last_run(&run.routine);
        if last.is_some_and(|last| run.at <= last) {
            return Err(Rejection::RanAlready);
        }
        Ok(routine)
    }

    fn check_device(&self, writer: WriterId) -> Result<(), Rejection> {
        match self.home_of(writer) {
            Some(_) => Err(Rejection::NotDevice),
            None => Ok(()),
        }
    }

    /// The home of `chat`, a live chat, if `writer` is it.
    fn check_chats_home(
        &self,
        writer: WriterId,
        chat: ChatId,
    ) -> Result<HomeId, Rejection> {
        if self.deleted.contains(&chat) {
            return Err(Rejection::ChatDeleted);
        }
        let home = self.chats.get(&chat).ok_or(Rejection::UnknownChat)?.home;
        if WriterId::from(home) != writer {
            return Err(Rejection::NotItsHome);
        }
        Ok(home)
    }

    /// Checks that `writer` may write `home`'s memory: a device or that
    /// home, of a home known and not retired.
    fn check_memory_writer(
        &self,
        writer: WriterId,
        home: &HomeId,
    ) -> Result<(), Rejection> {
        if self.home_of(writer).is_some_and(|its| its != *home) {
            return Err(Rejection::NotItsHome);
        }
        match self.homes.get(home) {
            None => Err(Rejection::UnknownHome),
            Some(home) if home.retired => Err(Rejection::HomeRetired),
            Some(_) => Ok(()),
        }
    }

    /// The home `writer` is, if it is one.
    fn home_of(&self, writer: WriterId) -> Option<HomeId> {
        let home = HomeId::from_array(writer.to_array());
        self.homes.contains_key(&home).then_some(home)
    }

    /// The home of a chat that exists or is requested.
    fn chat_home(&self, chat: ChatId) -> Option<HomeId> {
        self.chats
            .get(&chat)
            .map(|chat| chat.home)
            .or_else(|| self.requested_chats.get(&chat).copied())
    }

    // --- Reading the model --- //

    /// The last sequence number applied, from which to read on.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn home(&self, home: &HomeId) -> Option<&Home> {
        self.homes.get(home)
    }

    /// Every home, retired ones included.
    pub fn homes(&self) -> impl Iterator<Item = &Home> {
        self.homes.values()
    }

    pub fn settings(&self) -> Option<&Settings> {
        self.settings.as_ref()
    }

    pub fn privacy(&self) -> &PrivacyPreferences {
        &self.privacy
    }

    /// Whether the account allows a non-TEE model to read or change
    /// shared memory. Turning ordinary memory off overrides this preference.
    pub fn non_tee_memory_allowed(&self) -> bool {
        !self.privacy.tee_only
            && self.privacy.non_tee_memory
            && self.settings().is_none_or(|settings| settings.memory)
    }

    /// The latest deposit record for each key host, the latest written
    /// last. The pin is the latest that holds one.
    pub fn deposits(&self) -> &[Deposit] {
        &self.deposits
    }

    /// A chat, unless deleted.
    pub fn chat(&self, chat: &ChatId) -> Option<&Chat> {
        if self.deleted.contains(chat) {
            return None;
        }
        self.chats.get(chat)
    }

    /// Whether this ID belongs to a saved chat, including a deleted one.
    pub fn has_chat(&self, chat: &ChatId) -> bool {
        self.chats.contains_key(chat) || self.deleted.contains(chat)
    }

    /// Every chat but the deleted.
    pub fn chats(&self) -> impl Iterator<Item = &Chat> {
        self.chats
            .values()
            .filter(|chat| !self.deleted.contains(&chat.id))
    }

    /// Every chat deleted that was created.
    pub fn deleted_chats(&self) -> impl Iterator<Item = &Chat> {
        self.deleted.iter().filter_map(|chat| self.chats.get(chat))
    }

    /// The bot `chat` is, unless the chat is deleted.
    pub fn bot(&self, chat: &ChatId) -> Option<&Bot> {
        if self.deleted.contains(chat) {
            return None;
        }
        self.bots.get(chat)
    }

    /// Every bot whose chat isn't deleted.
    pub fn bots(&self) -> impl Iterator<Item = &Bot> {
        self.bots
            .values()
            .filter(|bot| !self.deleted.contains(&bot.chat))
    }

    /// Whether `chat` is a bot, or was one when deleted.
    pub fn was_bot(&self, chat: &ChatId) -> bool {
        self.bots.contains_key(chat)
    }

    /// The pinned bots in the person's order, first to last: those the
    /// latest `bot_order` record names that were pinned as of it and still
    /// are. A UI shows the other pinned bots after them, the earliest
    /// pinned first.
    pub fn bot_order(&self) -> &[ChatId] {
        &self.bot_order
    }

    /// How far the user saw `chat`, on any device: the largest `seen` of
    /// its `read` records, if it has any.
    pub fn seen(&self, chat: &ChatId) -> Option<u64> {
        self.reads.get(chat).copied()
    }

    /// The sequence number of the first `read` record, of any chat, if
    /// there is one: before it, nothing said what a user saw.
    pub fn reads_from(&self) -> Option<u64> {
        self.reads_from
    }

    pub fn node(&self, node: &NodeId) -> Option<&Entry> {
        self.nodes.get(node)
    }

    /// A live shared copy by reader ID.
    pub fn share(&self, id: &ShareId) -> Option<&ShareRecord> {
        match self.shares.get(id)? {
            ShareState::Live(share) => Some(share),
            ShareState::Stopped { .. } => None,
        }
    }

    /// The live copies the account's homes shared.
    pub fn shares(&self) -> impl Iterator<Item = &ShareRecord> {
        self.shares.values().filter_map(|state| match state {
            ShareState::Live(share) => Some(share),
            ShareState::Stopped { .. } => None,
        })
    }

    /// Whether the creator already stopped this revision.
    pub fn share_stopped(
        &self,
        id: &ShareId,
        home: HomeId,
        revision: u64,
    ) -> bool {
        matches!(self.shares.get(id), Some(ShareState::Stopped { home: creator, revision: stopped })
            if (*creator, *stopped) == (home, revision))
    }

    /// What the model calls that `usage` records name `node` for used, by
    /// model, in their ids' order.
    pub fn usage<'a>(
        &'a self,
        node: &NodeId,
    ) -> impl Iterator<Item = (&'a ModelId, &'a Usage)> + use<'a> {
        self.usage.get(node).into_iter().flatten()
    }

    /// The first user node that names `request` in `from`, once written.
    pub fn user_node(&self, request: &RecordRef) -> Option<NodeId> {
        self.user_nodes.get(request).copied()
    }

    /// The chat's nodes from a root to its head: what the harness runs a
    /// turn from, and what a client shows. Empty for an empty chat.
    pub fn path(&self, chat: &ChatId) -> Vec<&Node> {
        let mut path = Vec::new();
        let mut next = self.chat(chat).and_then(|chat| chat.head);
        while let Some(entry) = next.and_then(|id| self.nodes.get(&id)) {
            path.push(&entry.node);
            next = entry.node.parent;
        }
        path.reverse();
        path
    }

    /// Whether a turn of the chat is under way: it has an unanswered turn
    /// request.
    pub fn running(&self, chat: &ChatId) -> bool {
        self.open_turn(chat).next().is_some()
    }

    /// The gated tool call at the chat's head, which a turn of it waits at
    /// until an approval node answers it.
    pub fn awaited(&self, chat: &ChatId) -> Option<&Node> {
        let entry = self.node(&self.chat(chat)?.head?)?;
        matches!(entry.node.payload, Payload::ToolCall { gate: Some(_), .. })
            .then_some(&entry.node)
    }

    /// The chat's unanswered turn requests, in log order, but for those
    /// withheld.
    pub fn open_turn(
        &self,
        chat: &ChatId,
    ) -> impl Iterator<Item = &PendingRequest> {
        self.pending.values().filter(move |pending| {
            !pending.withheld
                && pending.request.is_turn()
                && pending.chat == Some(*chat)
        })
    }

    /// Whether a `send` of `opener`'s chat stops `opener`'s turn
    /// ([`Self::stops_turn`]).
    pub fn stopped_by_send(&self, opener: &PendingRequest) -> bool {
        let Some(chat) = opener.chat else {
            return false;
        };
        self.open_turn(&chat)
            .any(|send| self.stops_turn(send, opener))
    }

    /// Whether `send` is word of the user's stop of `opener`'s turn: it
    /// names a request at or after `opener` ([`Self::stop_named`]).
    pub fn stops_turn(
        &self,
        send: &PendingRequest,
        opener: &PendingRequest,
    ) -> bool {
        let named = self.stop_named(send);
        named.is_some_and(|named| named.seq >= opener.seq)
    }

    /// The request open in its chat that `send` names in `after_stop`, if
    /// any: the request through which the user's stop, which `send`'s
    /// device held, stops the chat's turns.
    pub fn stop_named(&self, send: &PendingRequest) -> Option<&PendingRequest> {
        let Request::Send {
            after_stop: Some(named),
            ..
        } = &send.request
        else {
            return None;
        };
        self.open_turn(&send.chat?)
            .find(|pending| pending.re == *named)
    }

    /// A routine, unless deleted.
    pub fn routine(&self, routine: &RoutineId) -> Option<&Routine> {
        self.routines
            .get(routine)
            .filter(|routine| !routine.deleted)
    }

    /// Every routine but the deleted.
    pub fn routines(&self) -> impl Iterator<Item = &Routine> {
        self.routines.values().filter(|routine| !routine.deleted)
    }

    /// The occurrence of `routine` that its home last ran, in unix
    /// milliseconds.
    pub fn last_run(&self, routine: &RoutineId) -> Option<u64> {
        self.last_runs.get(routine).copied()
    }

    /// What a new chat on `home` starts from.
    pub fn prompt(&self, home: &HomeId) -> Option<&Prompt> {
        self.prompts.get(home)
    }

    /// `home`'s memory, unless no record wrote one.
    pub fn memory(&self, home: &HomeId) -> Option<&HomeMemory> {
        self.memories.get(home)
    }

    /// Each home's memory that a record wrote.
    pub fn memories(&self) -> impl Iterator<Item = (HomeId, &HomeMemory)> {
        self.memories.iter().map(|(home, memory)| (*home, memory))
    }

    /// What the user set about themselves, unless nobody wrote it.
    pub fn about(&self) -> Option<&AboutEntry> {
        self.about.as_ref()
    }

    /// A connection as its latest record says, disconnected or not.
    pub fn connection(&self, id: &ConnectionId) -> Option<&Connection> {
        self.connections.get(id)
    }

    /// Every connection, disconnected ones included.
    pub fn connections(&self) -> impl Iterator<Item = &Connection> {
        self.connections.values()
    }

    /// The sequence number of the record that last wrote connection `id`
    /// connected: when a flow last connected it.
    pub fn connected_at(&self, id: &ConnectionId) -> Option<u64> {
        self.connected_at.get(id).copied()
    }

    /// `home`'s connections as the log's record `seq` found them: written
    /// before it and not disconnected yet, each as it is now.
    pub fn connections_at(
        &self,
        home: HomeId,
        seq: u64,
    ) -> impl Iterator<Item = &Connection> {
        self.connections().filter(move |connection| {
            let lifetime = self.lifetimes.get(&connection.id);
            connection.home == home
                && lifetime.is_some_and(|(first, ended)| {
                    *first < seq && ended.is_none_or(|ended| ended > seq)
                })
        })
    }

    /// A connector as its latest record says, removed or not.
    pub fn connector(&self, id: &ConnectorId) -> Option<&Connector> {
        self.connectors.get(id)
    }

    /// Every connector, removed ones included.
    pub fn connectors(&self) -> impl Iterator<Item = &Connector> + Clone {
        self.connectors.values()
    }

    /// The sequence number of the record that last wrote connector `id`
    /// connected.
    pub fn connector_connected_at(&self, id: &ConnectorId) -> Option<u64> {
        self.connector_connected_at.get(id).copied()
    }

    /// The latest `tool_allow` of `home`'s `connector`, if any.
    pub fn tool_allow(
        &self,
        home: HomeId,
        connector: ConnectorId,
    ) -> Option<&ToolAllow> {
        self.tool_allows.get(&(home, connector))
    }

    /// Every connector's latest `tool_allow`.
    pub fn tool_allows(&self) -> impl Iterator<Item = &ToolAllow> {
        self.tool_allows.values()
    }

    /// `home`'s secret `name` as its latest record says, deleted or not.
    pub fn secret(&self, home: &HomeId, name: &str) -> Option<&UserSecret> {
        self.secrets.get(&(*home, name.to_owned()))
    }

    /// The secrets `home` keeps, not deleted, by name.
    pub fn secrets(&self, home: &HomeId) -> impl Iterator<Item = &UserSecret> {
        let home = *home;
        let range = (home, String::new())..;
        self.secrets
            .range(range)
            .take_while(move |((of, _), _)| *of == home)
            .map(|(_, secret)| secret)
            .filter(|secret| !secret.is_deleted())
    }

    /// `home`'s pending requests, in log order, but for those withheld: its
    /// work.
    pub fn pending(
        &self,
        home: &HomeId,
    ) -> impl Iterator<Item = &PendingRequest> {
        self.unanswered(home).filter(|pending| !pending.withheld)
    }

    /// `home`'s pending requests that are withheld, in log order: what it
    /// has yet to refuse.
    pub fn withheld(
        &self,
        home: &HomeId,
    ) -> impl Iterator<Item = &PendingRequest> {
        self.unanswered(home).filter(|pending| pending.withheld)
    }

    /// Every request pending at `home`, in log order.
    fn unanswered(
        &self,
        home: &HomeId,
    ) -> impl Iterator<Item = &PendingRequest> {
        self.pending.values().filter(move |p| p.home == *home)
    }

    /// Current references for a live chat with intact revisions. Every
    /// position must count and every husk must use a known list.
    pub fn selection_context(&self, chat: &ChatId) -> Option<SelectionContext> {
        let chat = self.chat(chat)?;
        if self.home(&chat.home)?.retired
            || self.selection_positions != self.seq
            || !self.skips.is_empty()
        {
            return None;
        }
        let records = self.chat_records.get(&chat.id)?;
        let writer = chat.home.into();
        let name = |n| RecordRef { writer, n };
        Some(SelectionContext {
            selection: name(records.selection.n?),
            history: match records.history {
                Some(history) => Some(name(history.n?)),
                None => None,
            },
            privacy: self.privacy.revision,
        })
    }

    fn matching_selection<'a>(
        &self,
        chat: &ChatId,
        intent: &'a ModelSelection,
    ) -> Option<&'a ModelSelection> {
        let context = self.selection_context(chat)?;
        (context.selection == intent.selection
            && context.unchanged_except_chat(intent))
        .then_some(intent)
    }

    /// An original pending selection that matched at its request and still
    /// matches now. This grants no permission. A machine home must first
    /// [withhold](Self::withhold) requests from unpaired devices.
    /// Every home must still check the target, policy and history path.
    pub fn selection_candidate(
        &self,
        re: &RecordRef,
    ) -> Option<&ModelSelection> {
        let state = self.requests.get(re)?;
        state.original_selection?;
        let (chat, intent) = self.pending.get(&state.seq)?.selection()?;
        self.matching_selection(&chat, intent)
    }

    /// Whether this request can still be confirmed. After the matching
    /// chat record, its home has one writer count left to answer it.
    pub fn selection_waiting(&self, re: &RecordRef) -> bool {
        let Some(request) = self.requests.get(re).and_then(|s| {
            s.original_selection?;
            self.pending.get(&s.seq)
        }) else {
            return false;
        };
        let Some((chat, intent)) = request.selection() else {
            return false;
        };
        let Some(context) = self.selection_context(&chat) else {
            return false;
        };
        (context.selection == intent.selection
            && context.unchanged_except_chat(intent))
            || (context.selection.n.checked_add(1)
                == Some(self.next_n(&context.selection.writer))
                && self.matches_selection_revision(
                    &chat, request, intent, &context,
                ))
    }

    /// The request and exact choice the home confirmed at this chat
    /// revision, while the history and privacy revisions still match.
    /// Compare the request reference and full target with the intended
    /// switch. A refusal leaves an earlier success at this revision intact.
    /// Like [`Self::selection_candidate`], this grants no permission.
    pub fn selection_result(
        &self,
        chat: &ChatId,
        revision: &RecordRef,
    ) -> Option<(RecordRef, &ModelSelection)> {
        let context = self.selection_context(chat)?;
        let change = self.chat_records.get(chat)?.change.as_ref()?;
        let result = change.result.as_ref()?;
        (*revision == context.selection
            && context.unchanged_except_chat(&result.intent))
        .then_some((result.request, &result.intent))
    }

    /// The routine whose run or try by hand `request` is, if it is a routed
    /// request that is either: what [`PendingRequest::routine`] said of it
    /// while it waited.
    pub fn run_of(&self, request: &RecordRef) -> Option<RoutineId> {
        self.requests.get(request)?.routine
    }

    /// Whether `request` is a routed send marked `continues`, which a client
    /// sent for the user from a turn's end: what
    /// [`PendingRequest::continues`] said of it while it waited.
    pub fn continues(&self, request: &RecordRef) -> bool {
        self.requests
            .get(request)
            .is_some_and(|state| state.continues)
    }

    /// The chat of routine `routine`'s latest run or try by hand that the
    /// model routed: the chat it was in, or the one it was to create.
    pub fn last_run_chat(&self, routine: &RoutineId) -> Option<ChatId> {
        self.requests
            .values()
            .filter(|state| state.routine == Some(*routine))
            .max_by_key(|state| state.seq)?
            .chat
    }

    /// The `n` of `writer`'s next record.
    pub fn next_n(&self, writer: &WriterId) -> u64 {
        self.writers.get(writer).copied().unwrap_or(0)
    }

    /// Every writer seen, with the `n` of its next record.
    pub fn writers(&self) -> impl Iterator<Item = (&WriterId, u64)> {
        self.writers
            .iter()
            .map(|(writer, next_n)| (writer, *next_n))
    }

    /// Where writers' counts skipped.
    pub fn skips(&self) -> &[Skip] {
        &self.skips
    }

    /// Sequence numbers the reader was never given.
    pub fn missing(&self) -> &[Range<u64>] {
        &self.missing
    }

    /// The log's epoch, if known.
    pub fn epoch(&self) -> Option<u32> {
        self.epoch
    }

    /// Takes `epoch` as the log's, if the model has none and has read no
    /// record, and returns whether it did.
    pub fn adopt(&mut self, epoch: u32) -> bool {
        let adopts = self.epoch.is_none() && self.seq == 0;
        if adopts {
            self.epoch = Some(epoch);
        }
        adopts
    }

    /// The records dropped as not of this log.
    pub fn dropped(&self) -> &Dropped {
        &self.dropped
    }

    /// The rejected records, by sequence number, and why.
    pub fn rejected(&self) -> &[(u64, Rejection)] {
        &self.rejected
    }

    /// The records whose `re` answered nothing, by sequence number, and why,
    /// in the order the reader found out.
    pub fn stray_answers(&self) -> &[(u64, StrayAnswer)] {
        &self.stray_answers
    }

    /// What a device owes to erase now, where every program reads a husk
    /// of a `memory_entry` record. Of the records that hold content:
    ///
    /// - each record of a deleted chat, but for a node that a chat not deleted
    ///   still reaches;
    /// - each `memory` record of a home cleared since;
    /// - each `memory_entry` record of an entry that its home's memory doesn't
    ///   hold: removed, replaced by a `memory` record, or never made;
    /// - each `memory` record of a home up to the latest of which no line
    ///   waited, as entries held all it said;
    ///
    /// and each file that only those refer to.
    pub fn owed(&self) -> Owed {
        self.owed_except(&BTreeSet::new(), true)
    }

    /// What [`Self::owed`] says, but for the records at `aside` and each
    /// file that one of them refers to: what a device can still erase, once
    /// it sets aside the records it can't. Unless `erases_entries`, it
    /// leaves out the last two of the list too, which a program from before
    /// husks of `memory_entry` records can't read erased: one drops such a
    /// husk, and goes by a `memory` record's text alone.
    pub fn owed_except(
        &self,
        aside: &BTreeSet<u64>,
        erases_entries: bool,
    ) -> Owed {
        // The nodes a chat not deleted reaches: its own, its head, and their
        // ancestors, whatever chat they are of.
        let mut reached = BTreeSet::new();
        let mut next = self
            .chats()
            .flat_map(|chat| chat.nodes.iter().chain(&chat.head))
            .copied()
            .collect::<Vec<_>>();
        while let Some(id) = next.pop() {
            let Some(entry) = self.nodes.get(&id) else {
                continue;
            };
            if reached.insert(entry.seq) {
                next.extend(entry.node.parent);
            }
        }

        let index = &self.erasable;
        let deleted = index
            .chats
            .iter()
            .filter(|(chat, _)| self.deleted.contains(chat))
            .flat_map(|(_, seqs)| seqs)
            .filter(|seq| !reached.contains(seq));
        let texts = index.memories.iter().flat_map(|(home, seqs)| {
            let cleared = index.cleared.get(home).copied();
            // The text whose lines were all entered is owed itself.
            let entered = index.entered.get(home).filter(|_| erases_entries);
            let before = cleared.max(entered.map(|seq| seq + 1));
            seqs.range(..before.unwrap_or(0))
        });
        let of_entries = index.entries.iter().filter(|_| erases_entries);
        let gone = of_entries.flat_map(|(home, entries)| {
            let memory = self.memories.get(home);
            let gone = move |id: &EntryId| {
                !memory.is_some_and(|memory| memory.is_entry(id))
            };
            let gone = entries.iter().filter(move |(id, _)| gone(id));
            gone.flat_map(|(_, seqs)| seqs)
        });
        let seqs = deleted.chain(texts).chain(gone);
        let seqs = seqs.filter(|seq| !aside.contains(*seq));
        let seqs = seqs.copied().collect::<BTreeSet<_>>();
        let blobs = index
            .blobs
            .iter()
            .filter(|(_, refs)| refs.is_subset(&seqs))
            .filter_map(|(blob, refs)| Some((*blob, *refs.last()?)))
            .collect();
        Owed { seqs, blobs }
    }
}

impl PendingRequest {
    /// The routine whose run or try by hand it is, if either: its turn goes
    /// as that routine's runs do.
    pub fn routine(&self) -> Option<RoutineId> {
        self.run.map(|run| run.routine).or(self.trial)
    }

    /// Whether it is a send marked `continues`, which a client sent for the
    /// user from a turn's end.
    pub fn continues(&self) -> bool {
        matches!(
            self.request,
            Request::Send {
                continues: true,
                ..
            }
        )
    }

    fn selection(&self) -> Option<(ChatId, &ModelSelection)> {
        match &self.request {
            Request::SelectModel { intent } if !self.withheld =>
                Some((self.chat?, intent.as_ref()?)),
            _ => None,
        }
    }
}

impl AboutEntry {
    /// The entry once `about`, written by `writer` at `at`, follows
    /// `before`: of each field, the change is its, if it changes the value,
    /// and otherwise as it was. So a device that copies an outbox's record
    /// over the model's reads it as the model will.
    pub fn then(
        before: Option<&Self>,
        about: About,
        writer: WriterId,
        at: u64,
    ) -> Self {
        let before = before.cloned().unwrap_or_default();
        let change = Some(Change { writer, at });
        let changed = |same: bool, was| if same { was } else { change };
        Self {
            name_changed: changed(
                about.name == before.about.name,
                before.name_changed,
            ),
            tz_changed: changed(about.tz == before.about.tz, before.tz_changed),
            about,
        }
    }
}

impl Dropped {
    /// How many sequence numbers [`Self::last`] keeps.
    const LAST: usize = 8;

    fn note(&mut self, seq: u64, cause: DropCause) {
        self.count += 1;
        if self.last.len() == Self::LAST {
            self.last.pop_front();
        }
        self.last.push_back((seq, cause));
    }
}

#[cfg(test)]
mod test {
    use std::time::Instant;

    use lexe_cloud_core::{
        ids::{DataDiskId, InstanceId},
        measure::Sha256Digest,
    };
    use lexe_crypto::{ed25519, rng::FastRng};
    use proptest::prelude::*;
    use secrecy::Secret;
    use serde_json::{Map, json};

    use super::*;
    use crate::{
        ghost::{GhostColor, GhostShape},
        keys::AgentSecret,
        log::{
            AllowedTool, BlobRef, ConnectionProvider, ConnectionState,
            ConnectorState, DeviceSig, EntryId, EntryOp, Gate, GateReason,
            Grant, HeldDeposit, HomeKind, KeyHost, MAX_MEMORY_LEN, Memory,
            Mode, Part, Schedule, Usage, erase::husk,
        },
    };

    fn device() -> WriterId {
        WriterId::from_array([0xd0; 16])
    }

    fn home() -> HomeId {
        HomeId::from_array([0xa1; 16])
    }

    fn other_home() -> HomeId {
        HomeId::from_array([0xa2; 16])
    }

    fn third_home() -> HomeId {
        HomeId::from_array([0xa3; 16])
    }

    /// A home that no `home` record names.
    fn nobodys_home() -> HomeId {
        HomeId::from_array([0xa9; 16])
    }

    fn account_key() -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&[0xac; 32])
    }

    /// The key an honest `writer` signs with: a home's own, for the tests'
    /// homes, and otherwise the account key, as a device's.
    fn key_of(writer: WriterId) -> ed25519::KeyPair {
        let id = HomeId::from_array(writer.to_array());
        let homes = [home(), other_home(), third_home(), nobodys_home()];
        match homes.contains(&id) {
            true => home_key(id),
            false => account_key(),
        }
    }

    fn chat(byte: u8) -> ChatId {
        ChatId::from_array([byte; 16])
    }

    fn id(byte: u8) -> NodeId {
        NodeId::from_array([byte; 16])
    }

    /// The key `home` signs with.
    fn home_key(home: HomeId) -> ed25519::KeyPair {
        let seed = std::array::from_fn(|i| home.as_array()[i % 16]);
        ed25519::KeyPair::from_seed(&seed)
    }

    /// `home` as a device adds it, with its key.
    fn home_record(home: HomeId) -> Home {
        Home {
            home,
            home_kind: HomeKind::Cloud.into(),
            name: "Cloud".to_owned(),
            pk: *home_key(home).public_key(),
            retired: false,
            rest: Map::new(),
        }
    }

    fn home_body(home: HomeId, retired: bool) -> Body {
        Body::Home(Home {
            retired,
            ..home_record(home)
        })
    }

    /// A request to `home` about `chat`, which runs no routine.
    fn request_to(
        home: HomeId,
        chat: Option<ChatId>,
        request: Request,
    ) -> Body {
        Body::Request {
            home,
            chat,
            request,
            run: None,
            trial: None,
        }
    }

    /// A request to [`home`] about `chat`.
    fn about(chat: ChatId, request: Request) -> Body {
        request_to(home(), Some(chat), request)
    }

    fn chat_body(chat: ChatId, title: &str, re: Option<RecordRef>) -> Body {
        chat_body_on(home(), chat, title, re)
    }

    fn chat_body_on(
        home: HomeId,
        chat: ChatId,
        title: &str,
        re: Option<RecordRef>,
    ) -> Body {
        Body::Chat {
            chat,
            home,
            title: title.to_owned(),
            model: None,
            effort: None,
            level: None,
            re,
        }
    }

    fn node(
        id: NodeId,
        chat: ChatId,
        parent: Option<NodeId>,
        payload: Payload,
    ) -> Node {
        Node {
            id,
            chat,
            parent,
            at: 0,
            re: None,
            payload,
            harness: None,
        }
    }

    /// User node `n`, by the writer of `from`, or else by [`home`].
    fn user(
        n: u8,
        chat: ChatId,
        parent: Option<u8>,
        from: Option<RecordRef>,
    ) -> Body {
        let author = from.map_or(home().into(), |from| from.writer);
        user_by(n, chat, parent, author, from)
    }

    fn user_by(
        n: u8,
        chat: ChatId,
        parent: Option<u8>,
        author: WriterId,
        from: Option<RecordRef>,
    ) -> Body {
        let payload = Payload::User {
            text: format!("user {n}"),
            attachments: vec![],
            author,
            from,
            tz: None,
        };
        Body::Node(node(id(n), chat, parent.map(id), payload))
    }

    fn assistant_payload() -> Payload {
        Payload::Assistant {
            text: "Hello".to_owned(),
            reasoning: None,
            model: ModelId::from("glm-5.3"),
            usage: None,
        }
    }

    fn assistant(n: u8, chat: ChatId, parent: u8) -> Body {
        let payload = assistant_payload();
        Body::Node(node(id(n), chat, Some(id(parent)), payload))
    }

    fn tool_call_payload(gate: Option<Gate>) -> Payload {
        Payload::ToolCall {
            call: "call_1".to_owned(),
            name: "pay".to_owned(),
            input: "{}".to_owned(),
            gate,
            reason: None,
            preview: None,
        }
    }

    fn tool_call(n: u8, chat: ChatId, parent: u8, gate: Option<Gate>) -> Body {
        let payload = tool_call_payload(gate);
        Body::Node(node(id(n), chat, Some(id(parent)), payload))
    }

    fn approval(
        n: u8,
        chat: ChatId,
        call: u8,
        allow: bool,
        re: Option<RecordRef>,
    ) -> Body {
        let payload = Payload::Approval {
            call: id(call),
            allow,
            sig: None,
        };
        let node = Node {
            re,
            ..node(id(n), chat, Some(id(call)), payload)
        };
        Body::Node(node)
    }

    fn head(chat: ChatId, node: Option<u8>, re: Option<RecordRef>) -> Body {
        Body::Head {
            chat,
            head: node.map(id),
            re,
        }
    }

    fn ack(re: RecordRef) -> Body {
        Body::Ack {
            re,
            outcome: Outcome::Done,
            cut: false,
        }
    }

    fn send(chat: ChatId) -> Body {
        send_on(home(), chat)
    }

    fn send_on(home: HomeId, chat: ChatId) -> Body {
        let send = Request::Send {
            text: "hi".to_owned(),
            attachments: vec![],
            tz: None,
            after_stop: None,
            continues: false,
        };
        request_to(home, Some(chat), send)
    }

    /// Request `body`, as a home writes it to run `run`.
    fn with_run(body: Body, run: RoutineRun) -> Body {
        let Body::Request {
            home,
            chat,
            request,
            trial,
            ..
        } = body
        else {
            panic!("Not a request: {body:?}");
        };
        Body::Request {
            home,
            chat,
            request,
            run: Some(run),
            trial,
        }
    }

    /// Request `body`, marked as a try of `routine`, as a home writes it to
    /// try the routine by hand.
    fn with_trial(body: Body, routine: RoutineId) -> Body {
        let Body::Request {
            home,
            chat,
            request,
            run,
            ..
        } = body
        else {
            panic!("Not a request: {body:?}");
        };
        Body::Request {
            home,
            chat,
            request,
            run,
            trial: Some(routine),
        }
    }

    fn new_chat(chat: ChatId) -> Body {
        new_chat_on(home(), chat)
    }

    fn new_chat_on(home: HomeId, chat: ChatId) -> Body {
        let new_chat = Request::NewChat {
            chat,
            text: "user 1".to_owned(),
            attachments: vec![],
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        request_to(home, None, new_chat)
    }

    /// A record of `writer`'s, as `v1`.
    fn record(writer: WriterId, n: u64, body: Body) -> Record {
        Record {
            v: Record::VERSION,
            epoch: 0,
            writer,
            n,
            at: 0,
            body,
            device: None,
        }
    }

    /// A log as it is written: signs each record with its writer's key,
    /// stamps each writer's count and each record's sequence number, and
    /// applies each to a model.
    struct Log {
        model: Model,
        /// Every record, at its sequence number minus one; `None` for one
        /// that didn't open.
        records: Vec<Option<SignedRecord>>,
        counts: BTreeMap<WriterId, u64>,
    }

    impl Log {
        /// A log in which a device has added [`home`].
        fn new() -> Self {
            let mut log = Self {
                model: Model::new(*account_key().public_key(), 0),
                records: Vec::new(),
                counts: BTreeMap::new(),
            };
            log.ok(device(), home_body(home(), false));
            log
        }

        fn write(
            &mut self,
            writer: impl Into<WriterId>,
            body: Body,
        ) -> (u64, RecordRef, Result<Accepted, NotApplied>) {
            self.write_at(writer, 0, body)
        }

        /// Writes `body` as `writer`, at unix milliseconds `at`.
        fn write_at(
            &mut self,
            writer: impl Into<WriterId>,
            at: u64,
            body: Body,
        ) -> (u64, RecordRef, Result<Accepted, NotApplied>) {
            let writer = writer.into();
            let n = self.counts.entry(writer).or_default();
            let record = Record {
                at,
                ..record(writer, *n, body)
            };
            *n += 1;
            let name = record.as_ref();
            let (seq, result) = self.append(&key_of(writer), record);
            (seq, name, result)
        }

        /// Appends `record`, signed by `key`, and applies it.
        fn append(
            &mut self,
            key: &ed25519::KeyPair,
            record: Record,
        ) -> (u64, Result<Accepted, NotApplied>) {
            let signed = SignedRecord::sign(key, record);
            self.records.push(Some(signed.clone()));
            let seq = self.records.len() as u64;
            (seq, self.model.apply(seq, signed))
        }

        /// Writes `body` as `writer` with its next `n`, signed by `key`,
        /// which isn't its key.
        fn forge(
            &mut self,
            key: &ed25519::KeyPair,
            writer: impl Into<WriterId>,
            body: Body,
        ) -> (u64, Result<Accepted, NotApplied>) {
            let writer = writer.into();
            let n = self.counts.get(&writer).copied().unwrap_or(0);
            self.append(key, record(writer, n, body))
        }

        /// Forges a record, and checks that the model dropped it, changing
        /// nothing it shows, its writer's count included.
        fn forges(
            &mut self,
            key: &ed25519::KeyPair,
            writer: impl Into<WriterId>,
            body: Body,
        ) {
            let before = view(&self.model);
            let rejected = self.model.rejected().len();
            let dropped = self.model.dropped().count;
            let (seq, result) = self.forge(key, writer, body);
            assert_eq!(result, Err(NotApplied::Dropped), "seq {seq}");
            assert_eq!(view(&self.model), before, "seq {seq}");
            assert_eq!(self.model.rejected().len(), rejected);
            assert_eq!(self.model.dropped().count, dropped + 1);
            let last = self.model.dropped().last.back();
            assert_eq!(last, Some(&(seq, DropCause::Signature)));
        }

        /// Writes a record the model accepts, and checks that it hands the
        /// record back.
        fn ok(&mut self, writer: impl Into<WriterId>, body: Body) -> RecordRef {
            let (seq, name, result) = self.write(writer, body);
            let accepted = result.unwrap_or_else(|e| panic!("seq {seq}: {e}"));
            assert_eq!(accepted.record.as_ref(), name);
            name
        }

        /// Writes a record the model rejects, and checks that it changed
        /// nothing it shows but the writer's count.
        fn rejects(
            &mut self,
            writer: impl Into<WriterId>,
            body: Body,
        ) -> Rejection {
            let writer = writer.into();
            let before = self.view_without(writer);
            let (seq, name, result) = self.write(writer, body);
            let rejection = rejection(result, name);
            assert_eq!(self.model.rejected().last(), Some(&(seq, rejection)));
            assert_eq!(self.view_without(writer), before, "{rejection}");
            rejection
        }

        /// A device's request `body`, which the model routes.
        fn request(&mut self, body: Body) -> RecordRef {
            self.ok(device(), body)
        }

        /// The model's view, but for `writer`'s count.
        fn view_without(&self, writer: WriterId) -> String {
            let mut model = self.model.clone();
            model.writers.remove(&writer);
            view(&model)
        }
    }

    /// The rejection `result` tells of, checking that it names record `re`.
    fn rejection(
        result: Result<Accepted, NotApplied>,
        re: RecordRef,
    ) -> Rejection {
        match result {
            Err(NotApplied::Rejected {
                re: named,
                rejection,
            }) => {
                assert_eq!(named, re);
                rejection
            }
            other => panic!("Not rejected: {other:?}"),
        }
    }

    /// Everything a model shows: the account, its chats and their trees,
    /// the work pending, the chats' reads, the first read, the homes'
    /// memories and writers' counts.
    fn view(model: &Model) -> String {
        let chats = model
            .chats()
            .map(|chat| {
                let path = path(model, chat.id);
                let running = model.running(&chat.id);
                format!("{chat:?} {path:?} running: {running}")
            })
            .collect::<Vec<_>>();
        let nodes = model
            .nodes
            .values()
            .map(|entry| (entry.node.id, entry.seq, &entry.children))
            .collect::<Vec<_>>();
        let bots = (&model.bots, &model.bot_order);
        let pending = model.pending.values().collect::<Vec<_>>();
        let writers = model.writers().collect::<Vec<_>>();
        format!(
            "{:?}\n{:?}\n{:?}\n{chats:#?}\n{bots:?}\n{nodes:?}\n{pending:#?}\n\
             {:?}\n{:?}\n{:?}\n{:?}\n{:?}\n{:?}\n{:?}\n{writers:?}",
            model.homes().collect::<Vec<_>>(),
            (model.settings(), model.privacy()),
            model.about(),
            model.routines().collect::<Vec<_>>(),
            model.last_runs,
            model.prompts,
            model.connections,
            model.reads,
            model.reads_from,
            model.memories,
        )
    }

    fn path(model: &Model, chat: ChatId) -> Vec<NodeId> {
        model.path(&chat).iter().map(|node| node.id).collect()
    }

    fn pending(model: &Model, home: HomeId) -> Vec<RecordRef> {
        model.pending(&home).map(|pending| pending.re).collect()
    }

    /// A chat through every request a user can make of it.
    #[test]
    fn a_chats_life() {
        let mut log = Log::new();
        let c = chat(1);

        // A new chat runs until the home ends its turn with an ack.
        let first = log.request(new_chat(c));
        assert_eq!(pending(&log.model, home()), [first]);
        log.ok(home(), chat_body(c, "New chat", None));
        assert!(log.model.running(&c));
        log.ok(home(), user(1, c, None, Some(first)));
        let open = log.model.open_turn(&c).collect::<Vec<_>>();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].user_node, Some(id(1)));
        log.ok(home(), assistant(2, c, 1));
        assert!(log.model.running(&c));
        log.ok(home(), ack(first));
        assert!(!log.model.running(&c));
        assert_eq!(path(&log.model, c), [id(1), id(2)]);

        // Two sends while busy wait in order; each user node names its own.
        let (s1, s2) = (log.request(send(c)), log.request(send(c)));
        log.ok(home(), user(3, c, Some(2), Some(s1)));
        log.ok(home(), assistant(4, c, 3));
        log.ok(home(), ack(s1));
        assert_eq!(pending(&log.model, home()), [s2]);
        assert!(log.model.running(&c));
        log.ok(home(), user(5, c, Some(4), Some(s2)));
        log.ok(home(), assistant(6, c, 5));
        log.ok(home(), ack(s2));
        assert_eq!(path(&log.model, c), [1, 2, 3, 4, 5, 6].map(id));

        // Rewind to the second message: the head goes to its parent.
        let rewind =
            log.request(about(c, Request::SetHead { head: Some(id(4)) }));
        log.ok(home(), head(c, Some(4), Some(rewind)));
        assert_eq!(path(&log.model, c), [1, 2, 3, 4].map(id));

        // Edit the first message: a step back, then a sibling, and a turn.
        let edit = log.request(about(
            c,
            Request::Edit {
                node: id(3),
                text: "user 7".to_owned(),
                attachments: vec![],
                tz: None,
            },
        ));
        log.ok(home(), head(c, Some(2), None));
        log.ok(home(), user(7, c, Some(2), Some(edit)));
        log.ok(home(), assistant(8, c, 7));
        log.ok(home(), ack(edit));
        assert_eq!(path(&log.model, c), [1, 2, 7, 8].map(id));
        assert_eq!(log.model.node(&id(2)).unwrap().children, [id(3), id(7)]);

        // Regenerate from it: a step back to it, and another reply.
        let regenerate =
            log.request(about(c, Request::Regenerate { node: id(7) }));
        log.ok(home(), head(c, Some(7), None));
        log.ok(home(), assistant(9, c, 7));
        log.ok(home(), ack(regenerate));
        assert_eq!(path(&log.model, c), [1, 2, 7, 9].map(id));
        assert_eq!(log.model.node(&id(7)).unwrap().children, [id(8), id(9)]);

        // Rename, and set the model, each answered by the chat record.
        let rename = log.request(about(
            c,
            Request::Rename {
                title: "Cats".to_owned(),
            },
        ));
        log.ok(home(), chat_body(c, "Cats", Some(rename)));
        let set_model = log.request(about(
            c,
            Request::SetModel {
                model: ModelId::from("kimi-k3"),
            },
        ));
        log.ok(
            home(),
            Body::Chat {
                chat: c,
                home: home(),
                title: "Cats".to_owned(),
                model: Some(ModelId::from("kimi-k3")),
                effort: None,
                level: None,
                re: Some(set_model),
            },
        );
        let info = log.model.chat(&c).unwrap();
        assert_eq!(info.title, "Cats");
        assert_eq!(info.model, Some(ModelId::from("kimi-k3")));

        // Fork from the first reply: shared history, its own nodes.
        let f = chat(2);
        let fork = log.request(request_to(
            home(),
            None,
            Request::Fork {
                chat: f,
                from_chat: c,
                head: Some(id(2)),
            },
        ));
        log.ok(home(), chat_body(f, "Cats (fork)", Some(fork)));
        log.ok(home(), head(f, Some(2), None));
        let send_f = log.request(send(f));
        log.ok(home(), user(10, f, Some(2), Some(send_f)));
        log.ok(home(), assistant(11, f, 10));
        log.ok(home(), ack(send_f));
        assert_eq!(path(&log.model, f), [1, 2, 10, 11].map(id));
        assert_eq!(path(&log.model, c), [1, 2, 7, 9].map(id));

        // A refused request is answered by an ack.
        let refused = log.request(about(
            c,
            Request::SetModel {
                model: ModelId::from("no-such-model"),
            },
        ));
        log.ok(
            home(),
            Body::Ack {
                re: refused,
                outcome: Outcome::Failed {
                    message: "No such model".to_owned(),
                },
                cut: false,
            },
        );
        assert_eq!(pending(&log.model, home()), []);
        assert_eq!(log.model.rejected(), []);
        assert_eq!(log.model.stray_answers(), []);
        assert_eq!(log.model.skips(), []);
    }

    /// A home's `chat` record that answers nothing, as the title it writes
    /// after a chat's first turn, changes the chat's title and model, and
    /// leaves the chat's requests waiting.
    #[test]
    fn a_chat_record_that_answers_nothing_retitles() {
        let mut log = Log::new();
        let c = chat(1);
        let new = log.request(new_chat(c));
        log.ok(home(), chat_body(c, "user 1", None));
        log.ok(home(), user(1, c, None, Some(new)));
        log.ok(home(), assistant(2, c, 1));
        log.ok(home(), ack(new));
        let rename = Request::Rename {
            title: "Cats".to_owned(),
        };
        let rename = log.request(about(c, rename));

        let kimi = Some(ModelId::from("kimi-k3"));
        let title = Body::Chat {
            chat: c,
            home: home(),
            title: "Greetings".to_owned(),
            model: kimi.clone(),
            effort: None,
            level: None,
            re: None,
        };
        log.ok(home(), title);
        let info = log.model.chat(&c).unwrap();
        assert_eq!((info.title.as_str(), &info.model), ("Greetings", &kimi));
        assert_eq!(pending(&log.model, home()), [rename]);

        log.ok(home(), chat_body(c, "Cats", Some(rename)));
        assert_eq!(log.model.chat(&c).unwrap().title, "Cats");
        assert_eq!(pending(&log.model, home()), []);
        assert_eq!(log.model.stray_answers(), []);
    }

    /// A chat's level is the least private any of its records names: a
    /// more private one, or none, changes nothing, and one this version
    /// doesn't know reads as unchecked.
    #[test]
    fn a_chat_takes_the_least_private_level() {
        let mut log = Log::new();
        let c = chat(1);
        let leveled = |title: &str, level| Body::Chat {
            chat: c,
            home: home(),
            title: title.to_owned(),
            model: None,
            effort: None,
            level,
            re: None,
        };
        let level = |log: &Log| log.model.chat(&c).unwrap().level;

        log.ok(home(), leveled("Cats", None));
        assert_eq!(level(&log), None);
        log.ok(home(), leveled("Cats", Some(PrivacyLevel::Tee)));
        assert_eq!(level(&log), Some(PrivacyLevel::Tee));
        log.ok(home(), leveled("Cats again", None));
        assert_eq!(level(&log), Some(PrivacyLevel::Tee));
        log.ok(home(), leveled("Cats", Some(PrivacyLevel::Zdr)));
        assert_eq!(level(&log), Some(PrivacyLevel::Zdr));
        log.ok(home(), leveled("Cats", Some(PrivacyLevel::Tee)));
        assert_eq!(level(&log), Some(PrivacyLevel::Zdr));
        assert_eq!(log.model.chat(&c).unwrap().title, "Cats");

        let mut later = serde_json::to_value(leveled("Cats", None)).unwrap();
        later["level"] = "unknown_level".into();
        let later = serde_json::from_value::<Body>(later).unwrap();
        log.ok(home(), later);
        assert_eq!(level(&log), Some(PrivacyLevel::Unchecked));
        assert_eq!(log.model.rejected(), []);
    }

    /// Each of a chat's records replaces its effort, and one without an
    /// effort puts it back to none.
    #[test]
    fn a_chat_takes_its_latest_effort() {
        let mut log = Log::new();
        let c = chat(1);
        for effort in [None, Some("high"), Some("low"), None, Some("max")] {
            let effort = effort.map(Effort::from);
            let body = Body::Chat {
                chat: c,
                home: home(),
                title: "Cats".to_owned(),
                model: None,
                effort: effort.clone(),
                level: None,
                re: None,
            };
            log.ok(home(), body);
            assert_eq!(log.model.chat(&c).unwrap().effort, effort);
        }
        assert_eq!(log.model.rejected(), []);
    }

    /// A turn that stops at a gated call waits, still running, until an
    /// approval node answers the `approve` request; a home restarting at
    /// any point of it finds the same open turn, and whether its user node
    /// is written.
    #[test]
    fn a_turn_is_open_at_every_position() {
        let mut log = Log::new();
        let c = chat(1);
        let start = log.records.len();
        let new = log.request(new_chat(c));
        log.ok(home(), chat_body(c, "New chat", None));
        log.ok(home(), user(1, c, None, Some(new)));
        log.ok(home(), tool_call(2, c, 1, Some(Gate::Approval)));
        let approve = log.request(about(
            c,
            Request::Approve {
                call: id(2),
                allow: true,
                sig: None,
            },
        ));
        log.ok(home(), approval(3, c, 2, true, Some(approve)));
        let result = Payload::ToolResult {
            call: "call_1".to_owned(),
            output: vec![Part::Text {
                text: "paid".to_owned(),
            }],
            is_error: false,
        };
        log.ok(home(), Body::Node(node(id(4), c, Some(id(3)), result)));
        log.ok(home(), assistant(5, c, 4));
        log.ok(home(), ack(new));
        assert_eq!(log.model.stray_answers(), []);

        for end in start + 1..=log.records.len() {
            let mut model = Model::new(*account_key().public_key(), 0);
            for (seq, record) in (1..).zip(log.records[..end].to_vec()) {
                model.apply(seq, record.unwrap()).unwrap();
            }
            let written = |n: usize| end >= start + n;
            let open = model.open_turn(&c).collect::<Vec<_>>();
            if written(9) {
                assert!(open.is_empty(), "{end}");
                continue;
            }
            assert_eq!(open.len(), 1, "{end}");
            assert_eq!(open[0].re, new);
            let user_node = written(3).then_some(id(1));
            assert_eq!(open[0].user_node, user_node, "{end}");
            let approving = written(5) && !written(6);
            let waiting = model.pending(&home()).any(|p| p.re == approve);
            assert_eq!(waiting, approving, "{end}");
        }
    }

    #[test]
    fn only_the_creators_records_change_a_shared_copy() {
        use secrecy::Secret;

        use crate::share::ShareKey;

        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        let id = "ab".repeat(16).parse::<ShareId>().unwrap();
        let share = ShareRecord {
            home: home(),
            id: id.clone(),
            key: ShareKey::new(Secret::new([9; 32])),
            file_name: "notes.txt".to_owned(),
            published_at: 5,
            revision: 1,
            source: None,
        };
        let publish = Body::Share(share.clone());
        assert_eq!(
            log.rejects(device(), publish.clone()),
            Rejection::NotItsHome
        );
        assert_eq!(
            log.rejects(other_home(), publish.clone()),
            Rejection::NotItsHome
        );
        log.ok(home(), publish.clone());
        assert_eq!(log.model.shares().collect::<Vec<_>>(), [&share]);
        let stop = |revision| Body::ShareStopped {
            home: home(),
            id: id.clone(),
            revision,
        };
        assert_eq!(log.rejects(other_home(), stop(1)), Rejection::NotItsHome);
        assert_eq!(log.rejects(home(), stop(2)), Rejection::ShareChanged);
        log.ok(home(), stop(1));
        assert!(log.model.share_stopped(&id, home(), 1));
        assert_eq!(log.rejects(home(), publish), Rejection::ShareChanged);

        let mut replay = Model::new(*account_key().public_key(), 0);
        for (seq, signed) in (1..).zip(log.records.into_iter().flatten()) {
            let _ = replay.apply(seq, signed);
        }
        assert!(replay.shares().next().is_none());
        assert!(replay.share_stopped(&id, home(), 1));
    }

    #[test]
    fn delete_hides_the_chat_and_cancels_its_work() {
        let mut log = Log::new();
        let c = chat(1);
        let new = log.request(new_chat(c));
        log.ok(home(), chat_body(c, "Cats", None));
        log.ok(home(), user(1, c, None, Some(new)));
        let queued = log.request(send(c));
        assert!(log.model.running(&c));

        log.ok(device(), Body::Delete { chat: c });
        assert!(log.model.chat(&c).is_none());
        assert_eq!(log.model.chats().count(), 0);
        assert!(!log.model.running(&c));
        assert_eq!(pending(&log.model, home()), []);
        assert_eq!(log.model.path(&c), Vec::<&Node>::new());
        // Nothing is freed.
        assert!(log.model.node(&id(1)).is_some());

        // The home's records for it, written before it saw the delete, are
        // rejected, and its late answers are no strays.
        let late = log.rejects(home(), assistant(2, c, 1));
        assert_eq!(late, Rejection::ChatDeleted);
        log.ok(home(), ack(new));
        log.ok(home(), ack(queued));
        assert_eq!(log.model.stray_answers(), []);
        assert_eq!(log.rejects(device(), send(c)), Rejection::ChatDeleted);
        let again = new_chat(c);
        assert_eq!(log.rejects(device(), again), Rejection::ChatDeleted);
    }

    /// A device's `read` of a chat: the model keeps the largest number the
    /// chat's reads name, whatever order they come in, until the chat's
    /// `delete`, and nothing of a chat not created, and the number of the
    /// first read accepted, of any chat. One from a home, or naming a number
    /// not below its own, is rejected. A read holds no content, so a deleted
    /// chat's are never owed. A reader from before reads, which takes one as
    /// a kind it doesn't know, counts it and skips it.
    #[test]
    fn a_chat_keeps_the_largest_read() {
        let mut log = Log::new();
        let c = chat(1);
        let new = log.request(new_chat(c));
        log.ok(home(), chat_body(c, "Cats", None));
        log.ok(home(), user(1, c, None, Some(new)));
        log.ok(home(), assistant(2, c, 1));
        log.ok(home(), ack(new));
        assert_eq!(log.model.seen(&c), None);
        assert_eq!(log.model.reads_from(), None);

        // Each read's sequence number.
        let read = |seen| Body::Read { chat: c, seen };
        let mut reads = Vec::new();
        let mut reads_ok = |log: &mut Log, seen| {
            log.ok(device(), read(seen));
            reads.push(log.records.len() as u64);
        };
        let last = log.records.len() as u64;
        // A rejected read starts nothing. The first accepted, though of a
        // chat not created, keeps nothing of it, and is where reads start.
        let from_home = log.rejects(home(), read(last));
        assert_eq!(from_home, Rejection::NotDevice);
        assert_eq!(log.model.reads_from(), None);
        let unknown = chat(9);
        log.ok(
            device(),
            Body::Read {
                chat: unknown,
                seen: last,
            },
        );
        let from = log.records.len() as u64;
        assert_eq!(log.model.seen(&unknown), None);
        assert_eq!(log.model.reads_from(), Some(from));

        reads_ok(&mut log, last);
        assert_eq!(log.model.seen(&c), Some(last));
        // A lower one after it, as an offline device's, changes nothing.
        reads_ok(&mut log, last - 1);
        assert_eq!(log.model.seen(&c), Some(last));

        let own = log.records.len() as u64 + 1;
        for seen in [own, own + 1, u64::MAX] {
            assert_eq!(log.rejects(device(), read(seen)), Rejection::BadRead);
        }
        assert_eq!(log.model.seen(&c), Some(last));

        // As a reader from before reads parses one: counted, and otherwise
        // skipped.
        let before = log.view_without(device());
        let next_n = log.model.next_n(&device());
        log.ok(device(), Body::Unknown);
        assert_eq!(log.model.next_n(&device()), next_n + 1);
        assert_eq!(log.view_without(device()), before);

        // The delete forgets it, and a read after keeps nothing.
        log.ok(device(), Body::Delete { chat: c });
        assert_eq!(log.model.seen(&c), None);
        reads_ok(&mut log, last);
        assert_eq!(log.model.seen(&c), None);
        assert_eq!(log.model.reads_from(), Some(from));

        // The chat's records are owed, and its reads aren't.
        let owed = log.model.owed().seqs;
        assert!(!owed.is_empty());
        for seq in reads {
            assert!(!owed.contains(&seq), "{seq}");
        }
    }

    #[test]
    fn retiring_a_home_is_final() {
        let mut log = Log::new();
        let c = chat(1);
        let new = log.request(new_chat(c));
        log.ok(home(), chat_body(c, "Cats", None));
        let rename = log.request(about(
            c,
            Request::Rename {
                title: "Dogs".to_owned(),
            },
        ));

        log.ok(device(), home_body(home(), true));
        assert_eq!(pending(&log.model, home()), []);
        assert!(!log.model.running(&c));
        assert!(log.model.home(&home()).unwrap().retired);
        // The chat stays, read-only.
        assert!(log.model.chat(&c).is_some());

        let cases = [
            (home().into(), user(1, c, None, Some(new))),
            (home().into(), chat_body(c, "Dogs", Some(rename))),
            (home().into(), ack(new)),
            (device(), send(c)),
            (device(), home_body(home(), false)),
        ];
        for (writer, body) in cases {
            let rejection = log.rejects(writer, body.clone());
            assert_eq!(rejection, Rejection::HomeRetired, "{body:?}");
        }
    }

    /// A home's key never changes, though the latest `home` record wins for
    /// its name and retiring.
    #[test]
    fn a_homes_key_never_changes() {
        let mut log = Log::new();
        let pk = *home_key(home()).public_key();
        for retired in [false, true] {
            let rekeyed = Home {
                pk: *home_key(other_home()).public_key(),
                retired,
                ..home_record(home())
            };
            let rejection = log.rejects(device(), Body::Home(rekeyed));
            assert_eq!(rejection, Rejection::KeyChanged);
        }

        let renamed = Home {
            name: "Desktop".to_owned(),
            ..home_record(home())
        };
        log.ok(device(), Body::Home(renamed.clone()));
        assert_eq!(log.model.home(&home()), Some(&renamed));
        let retired = Home {
            retired: true,
            ..renamed
        };
        log.ok(device(), Body::Home(retired.clone()));
        assert_eq!(log.model.home(&home()), Some(&retired));
        assert_eq!(retired.pk, pk);
    }

    /// `home`'s memory of `text`.
    fn memory_body(home: HomeId, text: &str) -> Body {
        Body::Memory(Memory {
            home,
            text: text.to_owned(),
            rest: Map::new(),
        })
    }

    /// A home's memory is a device's or that home's, and the latest wins. A
    /// text longer than the cap is cut to it, at a character's edge.
    #[test]
    fn a_memorys_writers() {
        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        let text = |model: &Model, home| {
            let text = model.memory(&home)?.text()?;
            Some(text.memory.text.clone())
        };
        assert_eq!(text(&log.model, home()), None);

        let name = log.ok(device(), memory_body(home(), "Likes tea"));
        let written = log.model.memory(&home()).unwrap().text().unwrap();
        assert_eq!(written.name, name);
        log.ok(home(), memory_body(home(), "Likes tea\nWorks on a novel"));
        let written = log.model.memory(&home()).unwrap().text().unwrap();
        assert_eq!(written.name.writer, WriterId::from(home()));
        assert_eq!(written.memory.text, "Likes tea\nWorks on a novel");

        // Another home's, and one for a home unknown or retired, are
        // rejected.
        let theirs = memory_body(home(), "Likes coffee");
        let rejection = log.rejects(other_home(), theirs);
        assert_eq!(rejection, Rejection::NotItsHome);
        let unknown = memory_body(third_home(), "Likes coffee");
        let rejection = log.rejects(device(), unknown);
        assert_eq!(rejection, Rejection::UnknownHome);
        log.ok(device(), home_body(other_home(), true));
        let retired = memory_body(other_home(), "Likes coffee");
        let rejection = log.rejects(device(), retired);
        assert_eq!(rejection, Rejection::HomeRetired);
        assert_eq!(text(&log.model, other_home()), None);

        // Cut at a character's edge: the last `é` would straddle the cap.
        let long = "a".repeat(MAX_MEMORY_LEN - 1) + "é and more";
        log.ok(device(), memory_body(home(), &long));
        let cut = "a".repeat(MAX_MEMORY_LEN - 1);
        assert_eq!(text(&log.model, home()), Some(cut));

        log.ok(device(), memory_body(home(), ""));
        assert_eq!(text(&log.model, home()), Some(String::new()));
        assert_eq!(log.model.memories().count(), 1);
    }

    /// The `about` record of `name` and `tz`.
    fn about_body(name: Option<&str>, tz: Option<&str>) -> Body {
        Body::About(About {
            name: name.map(str::to_owned),
            tz: tz.map(str::to_owned),
            rest: Map::new(),
        })
    }

    /// The `about` record is any device's or home's, and the latest wins,
    /// but a retired home's. Each field's change is the record's that last
    /// changed its value: one that repeats a value changes neither.
    #[test]
    fn about_s_writers_and_changes() {
        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        assert_eq!(log.model.about(), None);
        let changed = |writer| Some(Change { writer, at: 0 });

        // A record of neither changes neither.
        log.ok(device(), about_body(None, None));
        let entry = log.model.about().unwrap();
        assert_eq!((entry.name_changed, entry.tz_changed), (None, None));

        log.ok(device(), about_body(Some("Robert"), None));
        let entry = log.model.about().unwrap();
        assert_eq!(entry.about.name.as_deref(), Some("Robert"));
        assert_eq!(entry.name_changed, changed(device()));
        assert_eq!(entry.tz_changed, None);

        // A home copies the name and changes the zone; another clears the
        // name and keeps the zone.
        let tz = Some("America/New_York");
        log.ok(home(), about_body(Some("Robert"), tz));
        let entry = log.model.about().unwrap();
        assert_eq!(entry.name_changed, changed(device()));
        assert_eq!(entry.tz_changed, changed(home().into()));
        log.ok(other_home(), about_body(None, tz));
        let entry = log.model.about().unwrap();
        assert_eq!(
            entry.about,
            About {
                name: None,
                tz: tz.map(str::to_owned),
                rest: Map::new(),
            }
        );
        assert_eq!(entry.name_changed, changed(other_home().into()));
        assert_eq!(entry.tz_changed, changed(home().into()));

        log.ok(device(), home_body(other_home(), true));
        let retired = about_body(Some("Ana"), None);
        let rejection = log.rejects(other_home(), retired);
        assert_eq!(rejection, Rejection::HomeRetired);
        assert_eq!(log.model.about().unwrap().about.name, None);
    }

    /// A change's time is its record's.
    #[test]
    fn about_changes_are_timed() {
        let about = |name: &str| About {
            name: Some(name.to_owned()),
            ..About::default()
        };
        let first = AboutEntry::then(None, about("Robert"), device(), 10);
        let same =
            AboutEntry::then(Some(&first), about("Robert"), device(), 20);
        let at = |entry: &AboutEntry| entry.name_changed.map(|c| c.at);
        assert_eq!((at(&first), at(&same)), (Some(10), Some(10)));
        let next = AboutEntry::then(Some(&same), about("Rob"), device(), 30);
        assert_eq!(at(&next), Some(30));
    }

    /// Connection `id` of `home`, in `state`, answering `re`.
    fn connection_body(
        home: HomeId,
        id: u8,
        state: ConnectionState,
        re: Option<RecordRef>,
    ) -> Body {
        let connection = Connection {
            id: ConnectionId::from_array([id; 16]),
            home,
            provider: ConnectionProvider::Google,
            address: "alice@gmail.com".to_owned(),
            grants: vec![Grant::Mail],
            state,
        };
        Body::Connection { connection, re }
    }

    /// A connection's records are its home's alone, and the latest wins. A
    /// `disconnect` is answered by the record that says it is disconnected,
    /// after which nothing changes it.
    #[test]
    fn a_connections_life() {
        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        let id = ConnectionId::from_array([1; 16]);
        let connected = || ConnectionState::Connected;
        let mine = |state, re| connection_body(home(), 1, state, re);

        let rejection = log.rejects(device(), mine(connected(), None));
        assert_eq!(rejection, Rejection::NotHome);
        let rejection = log.rejects(other_home(), mine(connected(), None));
        assert_eq!(rejection, Rejection::NotItsHome);

        log.ok(home(), mine(connected(), None));
        let made = log.model.seq();
        assert_eq!(log.model.connected_at(&id), Some(made));
        let broken = ConnectionState::Broken {
            why: "Google refused its token".to_owned(),
        };
        log.ok(home(), mine(broken.clone(), None));
        assert_eq!(log.model.connection(&id).unwrap().state, broken);
        assert_eq!(log.model.connected_at(&id), Some(made));
        log.ok(home(), mine(connected(), None));
        let again = log.model.seq();
        assert!(again > made);
        assert_eq!(log.model.connected_at(&id), Some(again));
        log.ok(home(), mine(broken.clone(), None));
        let theirs = connection_body(other_home(), 1, connected(), None);
        let rejection = log.rejects(other_home(), theirs);
        assert_eq!(rejection, Rejection::HomeChanged);

        // Only a record that disconnects the connection answers its
        // `disconnect`.
        let disconnect = log.request(request_to(
            home(),
            None,
            Request::Disconnect { connection: id },
        ));
        assert_eq!(pending(&log.model, home()), [disconnect]);
        let gone = ConnectionState::Disconnected { revoked: true };
        let strays = [
            mine(connected(), Some(disconnect)),
            connection_body(home(), 2, gone.clone(), Some(disconnect)),
        ];
        for stray in strays {
            log.ok(home(), stray);
            assert_eq!(pending(&log.model, home()), [disconnect]);
            let (_, why) = log.model.stray_answers().last().unwrap();
            assert_eq!(*why, StrayAnswer::WrongKind);
        }
        log.ok(home(), mine(gone.clone(), Some(disconnect)));
        assert_eq!(pending(&log.model, home()), []);
        assert_eq!(log.model.connection(&id).unwrap().state, gone);

        // It stood from its first record until the one that disconnected
        // it; the connection written disconnected never stood.
        let ended = log.model.seq();
        let stood = |seq| {
            let at = log.model.connections_at(home(), seq);
            at.map(|connection| connection.id).collect::<Vec<_>>()
        };
        assert_eq!(stood(made), []);
        assert_eq!(stood(made + 1), [id]);
        assert_eq!(stood(ended - 1), [id]);
        assert_eq!(stood(ended), []);
        let other = log.model.connections_at(other_home(), ended - 1);
        assert_eq!(other.count(), 0);

        // Disconnected is final.
        for state in [connected(), gone] {
            let rejection = log.rejects(home(), mine(state, None));
            assert_eq!(rejection, Rejection::Disconnected);
        }
        assert_eq!(log.model.connections().count(), 2);
    }

    /// Connector `id` of `home`, in `state`, answering `re`.
    fn connector_body(
        home: HomeId,
        id: u8,
        state: ConnectorState,
        re: Option<RecordRef>,
    ) -> Body {
        let connector = Connector {
            id: ConnectorId::from_array([id; 16]),
            home,
            server: "https://mcp.hey.com/mcp".to_owned(),
            name: "HEY".to_owned(),
            listed: Some("hey".to_owned()),
            tools: vec![],
            state,
            rest: Map::new(),
        };
        Body::Connector { connector, re }
    }

    /// A connector's records are its home's alone, and the latest wins. A
    /// `remove_connector` is answered by the record that says it is removed,
    /// after which nothing changes it.
    #[test]
    fn a_connectors_life() {
        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        let id = ConnectorId::from_array([1; 16]);
        let connected = || ConnectorState::Connected;
        let mine = |state, re| connector_body(home(), 1, state, re);

        let rejection = log.rejects(device(), mine(connected(), None));
        assert_eq!(rejection, Rejection::NotHome);
        let rejection = log.rejects(other_home(), mine(connected(), None));
        assert_eq!(rejection, Rejection::NotItsHome);

        log.ok(home(), mine(connected(), None));
        let made = log.model.seq();
        assert_eq!(log.model.connector_connected_at(&id), Some(made));
        let sign_in = ConnectorState::SignIn {
            why: "HEY refused its sign-in".to_owned(),
        };
        log.ok(home(), mine(sign_in.clone(), None));
        assert_eq!(log.model.connector(&id).unwrap().state, sign_in);
        assert_eq!(log.model.connector_connected_at(&id), Some(made));
        let theirs = connector_body(other_home(), 1, connected(), None);
        let rejection = log.rejects(other_home(), theirs);
        assert_eq!(rejection, Rejection::HomeChanged);

        // Only a record that removes the connector answers its
        // `remove_connector`.
        let remove = log.request(request_to(
            home(),
            None,
            Request::RemoveConnector { connector: id },
        ));
        assert_eq!(pending(&log.model, home()), [remove]);
        let gone = ConnectorState::Removed { revoked: true };
        let strays = [
            mine(connected(), Some(remove)),
            connector_body(home(), 2, gone.clone(), Some(remove)),
        ];
        for stray in strays {
            log.ok(home(), stray);
            assert_eq!(pending(&log.model, home()), [remove]);
            let (_, why) = log.model.stray_answers().last().unwrap();
            assert_eq!(*why, StrayAnswer::WrongKind);
        }
        log.ok(home(), mine(gone.clone(), Some(remove)));
        assert_eq!(pending(&log.model, home()), []);
        assert_eq!(log.model.connector(&id).unwrap().state, gone);

        // Removed is final.
        for state in [connected(), gone] {
            let rejection = log.rejects(home(), mine(state, None));
            assert_eq!(rejection, Rejection::Removed);
        }
        assert_eq!(log.model.connectors().count(), 2);
    }

    /// A `tool_allow` is a device's, for a connector of a known home that
    /// isn't removed, and the latest for the connector wins.
    #[test]
    fn a_devices_tool_allows() {
        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        let id = ConnectorId::from_array([1; 16]);
        let allow = |home, tools: &[&str]| {
            let tools = tools.iter().map(|name| AllowedTool {
                name: (*name).to_owned(),
                hash: [7; 32],
            });
            Body::ToolAllow(ToolAllow {
                home,
                connector: id,
                tools: tools.collect(),
                rest: Map::new(),
            })
        };
        let allowed = |log: &Log| {
            let allow = log.model.tool_allow(home(), id).unwrap();
            let names = allow.tools.iter().map(|tool| tool.name.clone());
            names.collect::<Vec<_>>()
        };

        let rejection = log.rejects(device(), allow(home(), &["a"]));
        assert_eq!(rejection, Rejection::UnknownConnector);
        let connected = ConnectorState::Connected;
        log.ok(home(), connector_body(home(), 1, connected, None));
        let rejection = log.rejects(home(), allow(home(), &["a"]));
        assert_eq!(rejection, Rejection::NotDevice);
        let rejection = log.rejects(device(), allow(other_home(), &["a"]));
        assert_eq!(rejection, Rejection::OtherHome);
        let nowhere = HomeId::from_array([9; 16]);
        let rejection = log.rejects(device(), allow(nowhere, &["a"]));
        assert_eq!(rejection, Rejection::UnknownHome);

        log.ok(device(), allow(home(), &["a", "b"]));
        log.ok(device(), allow(home(), &["b"]));
        assert_eq!(allowed(&log), ["b"]);
        assert_eq!(log.model.tool_allows().count(), 1);

        let removed = ConnectorState::Removed { revoked: false };
        log.ok(home(), connector_body(home(), 1, removed, None));
        let rejection = log.rejects(device(), allow(home(), &["a"]));
        assert_eq!(rejection, Rejection::Removed);
        assert_eq!(allowed(&log), ["b"]);

        log.ok(device(), home_body(other_home(), true));
        let rejection = log.rejects(device(), allow(other_home(), &["a"]));
        assert_eq!(rejection, Rejection::HomeRetired);
    }

    /// Routine 1 of `home`, which runs once at 0.
    fn routine_of(home: HomeId) -> Routine {
        Routine {
            id: RoutineId::from_array([1; 16]),
            home,
            schedule: Schedule::At { at: 0 }.into(),
            prompt: String::new(),
            name: None,
            chat: None,
            own_chat: None,
            enabled: true,
            auto: false,
            deleted: false,
            rest: Map::new(),
        }
    }

    fn prompt_body() -> Body {
        Body::Prompt(Prompt {
            system: String::new(),
            tools: vec![],
        })
    }

    /// A withheld request is none of its home's work and runs no chat, but
    /// the home's refusal answers it as any other, and leaves what a reader
    /// who withheld nothing reads.
    #[test]
    fn a_withheld_request_is_only_refused() {
        let withheld = |model: &Model| {
            let home = home();
            let withheld = model.withheld(&home);
            withheld.map(|withheld| withheld.re).collect::<Vec<_>>()
        };
        let refuses = |log: &mut Log, re| {
            let outcome = Outcome::Failed {
                message: "Not paired".to_owned(),
            };
            let (_, _, result) = log.write(
                home(),
                Body::Ack {
                    re,
                    outcome,
                    cut: false,
                },
            );
            let answered = result.unwrap().answered.expect("It answers");
            assert_eq!(answered.re, re);
        };
        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        let (a, b) = (chat(1), chat(2));

        // A new chat, withheld: the refusal leaves no such chat.
        let new = log.request(new_chat(a));
        assert_eq!(pending(&log.model, home()), [new]);
        log.model.withhold(&new);
        assert_eq!(pending(&log.model, home()), []);
        assert_eq!(withheld(&log.model), [new]);
        assert!(!log.model.running(&a));
        refuses(&mut log, new);
        assert_eq!(withheld(&log.model), []);
        assert_eq!(log.rejects(device(), send(a)), Rejection::UnknownChat);

        // A message, withheld, beside a turn under way, which alone counts.
        let new = log.request(new_chat(b));
        log.ok(home(), chat_body(b, "Trip", None));
        let sent = log.request(send(b));
        log.model.withhold(&sent);
        let open = log.model.open_turn(&b).map(|p| p.re);
        assert_eq!(open.collect::<Vec<_>>(), [new]);
        assert_eq!(pending(&log.model, home()), [new]);
        log.ok(home(), ack(new));
        assert!(!log.model.running(&b));
        assert_eq!(withheld(&log.model), [sent]);
        assert_eq!(log.model.withheld(&other_home()).count(), 0);
        refuses(&mut log, sent);
        assert_eq!(withheld(&log.model), []);

        // One answered already stays answered, and a deleted chat's is
        // cancelled with it.
        log.model.withhold(&sent);
        assert_eq!(withheld(&log.model), []);
        let late = log.request(send(b));
        log.model.withhold(&late);
        log.ok(device(), Body::Delete { chat: b });
        assert_eq!(withheld(&log.model), []);
        assert!(log.model.stray_answers().is_empty());
        assert_eq!(view(&read(&log.records)), view(&log.model));
    }

    /// A record that its writer's key didn't sign is dropped as if it
    /// weren't in the log: it counts for nobody, so its writer's next record
    /// takes the same `n`, and only the last few are noted.
    #[test]
    fn a_record_signed_by_the_wrong_key_is_dropped() {
        let mut log = Log::new();
        let c = chat(1);
        let stranger = ed25519::KeyPair::from_seed(&[0xee; 32]);
        let first = log.records.len() as u64 + 1;
        log.forges(&stranger, device(), new_chat(c));
        log.forges(&stranger, home(), chat_body(c, "Cats", None));
        log.forges(&account_key(), home(), chat_body(c, "Cats", None));

        let new = log.request(new_chat(c));
        assert_eq!(new.n, 1);
        log.ok(home(), chat_body(c, "Cats", None));
        assert_eq!(log.model.next_n(&home().into()), 1);
        assert_eq!(log.model.skips(), []);
        assert_eq!(log.model.rejected(), []);
        let last = [first, first + 1, first + 2]
            .map(|seq| (seq, DropCause::Signature))
            .into();
        assert_eq!(log.model.dropped(), &Dropped { count: 3, last });

        // Unknown kinds too.
        for _ in 0..10 {
            log.forges(&stranger, device(), Body::Unknown);
        }
        let end = log.records.len() as u64;
        let last = log.model.dropped().last.iter().map(|(seq, _)| *seq);
        assert!(last.eq(end - 7..=end));
        assert_eq!(log.model.dropped().count, 13);
    }

    /// A record of another epoch than the model's, though its writer signed
    /// it, isn't of this log: it is dropped, and counts for no writer. The
    /// signature covers the epoch, so a record whose epoch is changed is
    /// signed by nobody.
    #[test]
    fn a_record_of_another_epoch_is_dropped() {
        let mut log = Log::new();
        let c = chat(1);
        let before = view(&log.model);
        let n = log.model.next_n(&device());
        let later = Record {
            epoch: 1,
            ..record(device(), n, new_chat(c))
        };
        let (seq, result) = log.append(&account_key(), later.clone());
        assert_eq!(result, Err(NotApplied::Dropped));
        assert_eq!(view(&log.model), before);
        let last = log.model.dropped().last.back();
        assert_eq!(last, Some(&(seq, DropCause::Epoch)));
        assert_eq!(log.model.next_n(&device()), n);

        // The same JSON, the epoch changed to the model's.
        let signed = SignedRecord::sign(&account_key(), later);
        let json = String::from_utf8(signed.json.clone()).unwrap();
        let json = json.replace("\"epoch\":1", "\"epoch\":0");
        let changed = SignedRecord::parse(signed.sig, json.into()).unwrap();
        assert_eq!(changed.record.epoch, 0);
        log.records.push(Some(changed.clone()));
        assert_eq!(log.model.apply(seq + 1, changed), Err(NotApplied::Dropped));
        let last = log.model.dropped().last.back();
        assert_eq!(last, Some(&(seq + 1, DropCause::Signature)));

        // One of the model's epoch applies, with the `n` the others didn't
        // take.
        let new = log.request(new_chat(c));
        assert_eq!(new.n, n);
    }

    /// A model awaiting its epoch adopts the first it is given, and then
    /// applies that epoch's records alone. One that has read a record, even
    /// a dropped one, or that has an epoch, adopts none.
    #[test]
    fn a_model_adopts_an_epoch_only_before_any_record() {
        let pk = *account_key().public_key();
        let signed = |epoch| {
            let record = Record {
                epoch,
                ..record(device(), 0, home_body(home(), false))
            };
            SignedRecord::sign(&account_key(), record)
        };

        let mut model = Model::awaiting_epoch(pk);
        assert_eq!(model.epoch(), None);
        assert!(model.adopt(3));
        assert!(!model.adopt(4));
        assert_eq!(model.epoch(), Some(3));
        assert_eq!(model.apply(1, signed(0)), Err(NotApplied::Dropped));
        let last = model.dropped().last.back();
        assert_eq!(last, Some(&(1, DropCause::Epoch)));
        assert!(model.apply(2, signed(3)).is_ok());

        let mut model = Model::awaiting_epoch(pk);
        assert_eq!(model.apply(1, signed(0)), Err(NotApplied::Dropped));
        assert!(!model.adopt(0));
        assert_eq!(model.epoch(), None);
        assert!(!Model::new(pk, 0).adopt(1));
    }

    /// Whoever holds the agent secret, as a host does, has the cloud home's
    /// key and no other: it can write as the cloud home, and not as a device
    /// or a machine home.
    #[test]
    fn a_host_writes_only_as_the_cloud_home() {
        let mut log = Log::new();
        let laptop = other_home();
        let machine = Home {
            home_kind: HomeKind::Machine.into(),
            ..home_record(laptop)
        };
        log.ok(device(), Body::Home(machine));
        let m = chat(1);
        let new = log.request(new_chat_on(laptop, m));
        log.ok(laptop, chat_body_on(laptop, m, "Taxes", None));
        log.ok(laptop, user(1, m, None, Some(new)));
        log.ok(laptop, tool_call(2, m, 1, Some(Gate::Approval)));

        let host = home_key(home());
        let approve = Request::Approve {
            call: id(2),
            allow: true,
            sig: None,
        };
        let as_device = [
            send_on(laptop, m),
            new_chat_on(laptop, chat(2)),
            request_to(laptop, Some(m), approve),
            request_to(laptop, None, Request::Routine(routine_of(laptop))),
            Body::Settings(Settings {
                model: None,
                model_fixed: false,
                effort: None,
                effort_fixed: false,
                mode: Mode::Auto.into(),
                send: Default::default(),
                unattended: true,
                wallet_budget: None,
                memory: true,
                rest: Map::new(),
            }),
            home_body(third_home(), false),
            home_body(laptop, true),
            Body::Delete { chat: m },
        ];
        for body in as_device {
            log.forges(&host, device(), body);
        }
        let as_laptop = [
            send_on(laptop, m),
            chat_body_on(laptop, m, "Pwned", None),
            approval(3, m, 2, true, None),
            ack(new),
            Body::Routine {
                routine: routine_of(laptop),
                re: None,
            },
            prompt_body(),
            Body::Unknown,
        ];
        for body in as_laptop {
            log.forges(&host, laptop, body);
        }

        // What it writes as the cloud home is the cloud home's.
        log.ok(home(), prompt_body());
        assert_eq!(pending(&log.model, laptop), [new]);
        assert_eq!(log.model.dropped().count, 15);
    }

    /// A home's records count only once a `home` record names it: before,
    /// they are checked against the account key, and dropped.
    #[test]
    fn a_home_writes_only_once_named() {
        let mut log = Log::new();
        let laptop = other_home();
        log.forges(&home_key(laptop), laptop, prompt_body());
        log.ok(device(), home_body(laptop, false));
        log.ok(laptop, prompt_body());
        assert_eq!(log.model.next_n(&laptop.into()), 1);
    }

    /// A home asks only of itself: its requests' records name it. So the
    /// cloud home, and whoever holds its key, can ask nothing of a machine
    /// home.
    #[test]
    fn a_home_requests_only_of_itself() {
        let mut log = Log::new();
        let laptop = other_home();
        log.ok(device(), home_body(laptop, false));
        let (c, m) = (chat(1), chat(2));
        log.request(new_chat(c));
        log.ok(home(), chat_body(c, "Cats", None));
        let to_laptop = log.request(new_chat_on(laptop, m));
        log.ok(laptop, chat_body_on(laptop, m, "Taxes", None));

        let fork = |chat, home, from_chat| {
            let fork = Request::Fork {
                chat,
                from_chat,
                head: None,
            };
            request_to(home, None, fork)
        };
        let routine =
            |home| request_to(home, None, Request::Routine(routine_of(home)));
        let mine = [
            send(c),
            about(
                c,
                Request::Rename {
                    title: "Dogs".to_owned(),
                },
            ),
            new_chat(chat(3)),
            fork(chat(4), home(), c),
            fork(chat(5), home(), m),
            routine(home()),
        ];
        for body in mine {
            log.ok(home(), body);
        }
        let others = [
            send_on(laptop, m),
            request_to(laptop, Some(m), Request::SetHead { head: None }),
            new_chat_on(laptop, chat(6)),
            fork(chat(7), laptop, c),
            routine(laptop),
        ];
        for body in others {
            let rejection = log.rejects(home(), body);
            assert_eq!(rejection, Rejection::NotItsHome);
        }
        let rejection = log.rejects(laptop, send(c));
        assert_eq!(rejection, Rejection::NotItsHome);
        assert_eq!(pending(&log.model, laptop), [to_laptop]);
    }

    /// A home runs each occurrence of a routine once: a run must be a
    /// home's, of an enabled routine of its own, after the routine's last.
    #[test]
    fn a_routines_occurrence_runs_once() {
        let mut log = Log::new();
        let laptop = other_home();
        log.ok(device(), home_body(laptop, false));
        let routine = routine_of(home());
        let id = routine.id;
        let routine_body = |routine| Body::Routine { routine, re: None };
        log.ok(home(), routine_body(routine.clone()));
        let run_on = |home, c, routine, at| {
            with_run(new_chat_on(home, chat(c)), RoutineRun { routine, at })
        };
        let run = |c, at| run_on(home(), c, id, at);

        log.ok(home(), run(1, 100));
        assert_eq!(log.model.last_run(&id), Some(100));
        use Rejection::*;
        let cases = [
            // Again, or an earlier occurrence.
            (home().into(), run(2, 100), RanAlready),
            (home().into(), run(2, 99), RanAlready),
            // Rejected for another reason: the run isn't taken.
            (home().into(), run(1, 200), ChatExists),
            // Not a home's, or not its own routine, or no routine.
            (device(), run(2, 200), NotHome),
            (laptop.into(), run_on(laptop, 2, id, 200), NotItsHome),
            (
                home().into(),
                run_on(home(), 2, RoutineId::from_array([9; 16]), 200),
                UnknownRoutine,
            ),
        ];
        for (writer, body, expected) in cases {
            let rejection = log.rejects(writer, body.clone());
            assert_eq!(rejection, expected, "{body:?}");
        }
        log.ok(home(), run(2, 101));
        assert_eq!(log.model.last_run(&id), Some(101));

        // A disabled or deleted routine doesn't run.
        let disabled = Routine {
            enabled: false,
            ..routine.clone()
        };
        log.ok(home(), routine_body(disabled));
        assert_eq!(log.rejects(home(), run(3, 300)), RoutineDisabled);
        let deleted = Routine {
            deleted: true,
            ..routine
        };
        log.ok(home(), routine_body(deleted));
        assert_eq!(log.rejects(home(), run(3, 300)), UnknownRoutine);
        assert_eq!(log.model.last_run(&id), Some(101));
    }

    /// A run goes ahead without asking if its routine had `auto` set as the
    /// run was written, whatever the routine says later.
    #[test]
    fn a_run_is_auto_as_its_routine_was() {
        let mut log = Log::new();
        let routine = Routine {
            auto: true,
            ..routine_of(home())
        };
        let id = routine.id;
        let routine_body = |routine| Body::Routine { routine, re: None };
        let run = |c, at| {
            let run = RoutineRun { routine: id, at };
            with_run(new_chat_on(home(), chat(c)), run)
        };

        log.ok(home(), routine_body(routine.clone()));
        log.ok(home(), run(1, 100));
        let asked = Routine {
            auto: false,
            ..routine
        };
        log.ok(home(), routine_body(asked));
        log.ok(home(), run(2, 200));
        log.request(new_chat_on(home(), chat(3)));
        let home = home();
        let auto = log.model.pending(&home).map(|pending| pending.auto);
        assert_eq!(auto.collect::<Vec<_>>(), [true, false, false]);
    }

    /// A home tries its routine by hand though the routine is off: the try
    /// is pending as one of the routine, and goes ahead without asking if
    /// the routine had `auto` set as the try was written, whatever the
    /// routine says later.
    #[test]
    fn a_try_of_an_off_routine_is_auto_as_the_routine_was() {
        let mut log = Log::new();
        let routine = Routine {
            enabled: false,
            auto: true,
            ..routine_of(home())
        };
        let id = routine.id;
        let routine_body = |auto| Body::Routine {
            routine: Routine {
                auto,
                ..routine.clone()
            },
            re: None,
        };
        let try_in = |c| with_trial(new_chat(chat(c)), id);

        log.ok(home(), routine_body(true));
        log.ok(home(), try_in(1));
        log.ok(home(), routine_body(false));
        log.ok(home(), try_in(2));
        log.ok(home(), routine_body(true));
        let home = home();
        let pending = log
            .model
            .pending(&home)
            .map(|pending| (pending.run, pending.trial, pending.auto))
            .collect::<Vec<_>>();
        assert_eq!(pending, [(None, Some(id), true), (None, Some(id), false)]);
        for pending in log.model.pending(&home) {
            assert_eq!(pending.routine(), Some(id));
        }
    }

    /// A try counts as no run: the routine's last run stays as it was, and
    /// a later run takes any occurrence after the last.
    #[test]
    fn a_try_moves_no_last_run() {
        let mut log = Log::new();
        let routine = routine_of(home());
        let id = routine.id;
        let routine_body = |enabled| Body::Routine {
            routine: Routine {
                enabled,
                ..routine.clone()
            },
            re: None,
        };
        let run = |c, at| {
            let run = RoutineRun { routine: id, at };
            with_run(new_chat(chat(c)), run)
        };
        let try_in = |c| with_trial(new_chat(chat(c)), id);

        log.ok(home(), routine_body(false));
        log.ok(home(), try_in(1));
        assert_eq!(log.model.last_run(&id), None);
        log.ok(home(), routine_body(true));
        log.ok(home(), run(2, 100));
        log.ok(home(), try_in(3));
        assert_eq!(log.model.last_run(&id), Some(100));
        log.ok(home(), routine_body(false));
        log.ok(home(), try_in(4));
        assert_eq!(log.model.last_run(&id), Some(100));
        log.ok(home(), routine_body(true));
        log.ok(home(), run(5, 101));
        assert_eq!(log.model.last_run(&id), Some(101));
    }

    /// A `trial` says nothing in a device's request, which is pending as any
    /// other, nor beside a `run`, whose rules decide.
    #[test]
    fn a_trial_counts_only_in_a_homes_request_without_a_run() {
        let mut log = Log::new();
        let routine = Routine {
            auto: true,
            ..routine_of(home())
        };
        let id = routine.id;
        let routine_body = |enabled| Body::Routine {
            routine: Routine {
                enabled,
                ..routine.clone()
            },
            re: None,
        };
        let run_at = |c, at| {
            let run = RoutineRun { routine: id, at };
            with_trial(with_run(new_chat(chat(c)), run), id)
        };

        log.ok(home(), routine_body(true));
        let asked = log.request(with_trial(new_chat(chat(1)), id));
        let ran = log.ok(home(), run_at(2, 100));
        assert_eq!(log.model.last_run(&id), Some(100));
        log.ok(home(), routine_body(false));
        let rejection = log.rejects(home(), run_at(3, 200));
        assert_eq!(rejection, Rejection::RoutineDisabled);

        let home = home();
        let pending = log
            .model
            .pending(&home)
            .map(|pending| {
                (pending.re, pending.run, pending.trial, pending.auto)
            })
            .collect::<Vec<_>>();
        let run = Some(RoutineRun {
            routine: id,
            at: 100,
        });
        assert_eq!(
            pending,
            [(asked, None, None, false), (ran, run, None, true)]
        );
    }

    /// A routed request's routine, by the rule a pending one's is: a run's,
    /// or a home's try's, and none for a device's `trial` or an ordinary
    /// request. The model keeps it once the request is answered, and knows
    /// none for a request it rejected. The routine's latest run or try is
    /// in the chat it created.
    #[test]
    fn a_request_is_of_the_routine_it_runs_or_its_home_tries() {
        let mut log = Log::new();
        let routine = routine_of(home());
        let id = routine.id;
        log.ok(home(), Body::Routine { routine, re: None });
        let run = |at| RoutineRun { routine: id, at };

        let ran = log.ok(home(), with_run(new_chat(chat(1)), run(100)));
        let tried = log.ok(home(), with_trial(new_chat(chat(2)), id));
        let asked = log.request(with_trial(new_chat(chat(3)), id));
        let plain = log.request(new_chat(chat(4)));
        log.ok(home(), ack(ran));
        let again = with_run(new_chat(chat(5)), run(100));
        let (_, again, result) = log.write(home(), again);
        assert!(result.is_err());

        let runs =
            [ran, tried, asked, plain, again].map(|re| log.model.run_of(&re));
        assert_eq!(runs, [Some(id), Some(id), None, None, None]);
        assert_eq!(log.model.last_run_chat(&id), Some(chat(2)));
    }

    /// The model says of a send whether a client marked it as going on from
    /// a turn's end, while it waits and once it is answered, to a reader of
    /// the whole log too; and says no of a request it doesn't hold.
    #[test]
    fn a_sends_mark_outlives_its_ack() {
        let mut log = Log::new();
        let c = chat(1);
        log.ok(home(), chat_body(c, "Chat", None));
        let on = Request::Send {
            text: "Continue".to_owned(),
            attachments: vec![],
            tz: None,
            after_stop: None,
            continues: true,
        };
        let marked = log.request(request_to(home(), Some(c), on));
        let plain = log.request(send(c));
        let unknown = RecordRef {
            writer: device(),
            n: log.model.next_n(&device()),
        };
        let marks = |model: &Model| {
            [marked, plain, unknown].map(|re| model.continues(&re))
        };
        assert_eq!(pending(&log.model, home()), [marked, plain]);
        assert_eq!(marks(&log.model), [true, false, false]);

        log.ok(home(), ack(marked));
        log.ok(home(), ack(plain));
        assert!(pending(&log.model, home()).is_empty());
        assert_eq!(marks(&log.model), [true, false, false]);
        assert_eq!(marks(&read(&log.records)), [true, false, false]);
    }

    /// A home's try of a routine the log doesn't show as its own, as one
    /// unknown, deleted, or another home's, is still pending as a try, and
    /// asks.
    #[test]
    fn a_try_of_a_routine_not_the_homes_asks() {
        let mut log = Log::new();
        let laptop = other_home();
        log.ok(device(), home_body(laptop, false));
        let auto = |home, byte| Routine {
            id: RoutineId::from_array([byte; 16]),
            auto: true,
            ..routine_of(home)
        };
        let routine_body = |routine| Body::Routine { routine, re: None };
        let (deleted, laptops) = (auto(home(), 2), auto(laptop, 3));
        log.ok(home(), routine_body(deleted.clone()));
        log.ok(
            home(),
            routine_body(Routine {
                deleted: true,
                ..deleted.clone()
            }),
        );
        log.ok(laptop, routine_body(laptops.clone()));

        let ids = [RoutineId::from_array([9; 16]), deleted.id, laptops.id];
        for (c, id) in (1..).zip(ids) {
            log.ok(home(), with_trial(new_chat(chat(c)), id));
        }
        let home = home();
        let pending = log
            .model
            .pending(&home)
            .map(|pending| (pending.trial, pending.auto))
            .collect::<Vec<_>>();
        assert_eq!(pending, ids.map(|id| (Some(id), false)));
    }

    /// A `new_chat` that its home refuses requests its chat no longer: a
    /// later request for the chat is for an unknown chat.
    #[test]
    fn a_refused_new_chat_requests_no_chat() {
        check_refused(new_chat);
    }

    /// A `fork` that its home refuses requests its chat no longer.
    #[test]
    fn a_refused_fork_requests_no_chat() {
        check_refused(|c| {
            request_to(
                home(),
                None,
                Request::Fork {
                    chat: c,
                    from_chat: chat(1),
                    head: None,
                },
            )
        });
    }

    /// Checks that the request `asks` makes for a new chat requests the chat
    /// no longer once refused, whether the refusal follows the request or,
    /// as the server may place it, comes before it.
    fn check_refused(asks: impl Fn(ChatId) -> Body) {
        let mut log = Log::new();
        let first = log.request(new_chat(chat(1)));
        log.ok(home(), chat_body(chat(1), "Cats", None));
        log.ok(home(), ack(first));
        let refuse = |re| Body::Ack {
            re,
            outcome: Outcome::Failed {
                message: "No".to_owned(),
            },
            cut: false,
        };

        let c = chat(2);
        let asked = log.request(asks(c));
        let queued = log.request(send(c));
        log.ok(home(), refuse(asked));
        let rejection = log.rejects(device(), send(c));
        assert_eq!(rejection, Rejection::UnknownChat);
        assert_eq!(pending(&log.model, home()), [queued]);
        log.ok(home(), refuse(queued));

        // Refused before the server placed the request.
        let c = chat(3);
        let asked = RecordRef {
            writer: device(),
            n: log.counts[&device()],
        };
        log.ok(home(), refuse(asked));
        log.request(asks(c));
        let rejection = log.rejects(device(), send(c));
        assert_eq!(rejection, Rejection::UnknownChat);
        assert_eq!(pending(&log.model, home()), []);
        assert_eq!(log.model.stray_answers(), []);
    }

    /// A user node's author is the writer of the request it names, or
    /// without one, its home.
    #[test]
    fn a_user_nodes_author_is_its_requests() {
        let mut log = Log::new();
        let c = chat(1);
        let new = log.request(new_chat(c));
        log.ok(home(), chat_body(c, "Cats", None));

        let home = WriterId::from(home());
        let cases = [
            (home, Some(new)),
            (stranger(), Some(new)),
            (device(), None),
            (stranger(), None),
        ];
        for (author, from) in cases {
            let rejection =
                log.rejects(home, user_by(1, c, None, author, from));
            assert_eq!(rejection, Rejection::WrongAuthor, "{author:?}");
        }
        log.ok(home, user_by(1, c, None, device(), Some(new)));
        log.ok(home, user_by(2, c, Some(1), home, None));
        assert_eq!(path(&log.model, c), [id(1), id(2)]);
    }

    /// A writer's count that skips means the server withheld records.
    #[test]
    fn a_withheld_record_shows_as_a_skip() {
        let mut log = Log::new();
        let c = chat(1);
        log.ok(home(), chat_body(c, "Cats", None));
        log.ok(home(), user(1, c, None, None));

        // The server withholds the home's next record.
        let withheld = record(home().into(), 2, assistant(2, c, 1));
        *log.counts.get_mut(&home().into()).unwrap() += 1;
        log.ok(home(), assistant(3, c, 1));
        assert_eq!(
            log.model.skips(),
            [Skip {
                writer: home().into(),
                missing: 2..3,
                seq: 4,
            }]
        );
        assert_eq!(log.model.next_n(&home().into()), 4);

        // A record the reader has seen is rejected, though its writer signed
        // it: one with a count seen before, and the very same record again.
        let mut replay = withheld;
        replay.n = 1;
        let re = replay.as_ref();
        let (_, replayed) = log.append(&home_key(home()), replay);
        assert_eq!(rejection(replayed, re), Rejection::Replayed);
        let again = log.records[2].clone().unwrap();
        assert_eq!(again.record.as_ref(), re);
        let seq = log.records.len() as u64 + 1;
        let replayed = log.model.apply(seq, again);
        assert_eq!(rejection(replayed, re), Rejection::Replayed);
        assert_eq!(log.model.next_n(&home().into()), 4);
        assert_eq!(log.model.dropped().count, 0);
    }

    #[test]
    fn sequence_numbers_and_counts_rise() {
        let mut log = Log::new();
        let first = log.records[0].clone().unwrap();
        let before = view(&log.model);
        let out_of_order = log.model.apply(1, first);
        assert_eq!(out_of_order, Err(NotApplied::OutOfOrder));
        let out_of_order = log.model.apply_unreadable(0);
        assert_eq!(out_of_order, Err(NotApplied::OutOfOrder));
        assert_eq!(log.model.rejected(), []);
        assert_eq!(view(&log.model), before);

        // A gap is noted, and reading goes on.
        log.model.apply_unreadable(4).unwrap();
        assert_eq!(log.model.missing(), vec![2..4]);
        assert_eq!(log.model.rejected(), [(4, Rejection::Unreadable)]);
        assert_eq!(log.model.seq(), 4);

        // The largest count has no successor, so it is refused, and the
        // writer's count doesn't wrap.
        let writer = WriterId::from_array([0xee; 16]);
        let at = |n| {
            SignedRecord::sign(&account_key(), record(writer, n, Body::Unknown))
        };
        let re = |n| RecordRef { writer, n };
        log.model.apply(5, at(u64::MAX - 1)).unwrap();
        assert_eq!(log.model.next_n(&writer), u64::MAX);
        let overflow = log.model.apply(6, at(u64::MAX));
        assert_eq!(rejection(overflow, re(u64::MAX)), Rejection::Overflow);
        assert_eq!(log.model.next_n(&writer), u64::MAX);
        let replayed = log.model.apply(7, at(0));
        assert_eq!(rejection(replayed, re(0)), Rejection::Replayed);
    }

    /// Every rule, broken once: each record is rejected, changes nothing it
    /// shows, and the log goes on.
    #[test]
    fn rule_breaking_records_are_rejected() {
        let mut log = Log::new();
        let (c, d) = (chat(1), chat(2));
        log.ok(device(), home_body(other_home(), false));
        let retired = third_home();
        log.ok(device(), home_body(retired, true));
        let new = log.request(new_chat(c));
        log.ok(home(), chat_body(c, "Cats", None));
        log.ok(home(), user(1, c, None, Some(new)));
        log.ok(home(), tool_call(2, c, 1, None));
        let to_other = log.request(new_chat_on(other_home(), d));

        use Rejection::*;
        let routine = |home| Body::Routine {
            routine: Routine {
                id: RoutineId::from_array([1; 16]),
                home,
                schedule: Schedule::At { at: 0 }.into(),
                prompt: String::new(),
                name: None,
                chat: None,
                own_chat: None,
                enabled: true,
                auto: false,
                deleted: false,
                rest: Map::new(),
            },
            re: None,
        };
        let prompt = Body::Prompt(Prompt {
            system: String::new(),
            tools: vec![],
        });
        let settings = Body::Settings(Settings {
            model: None,
            model_fixed: false,
            effort: None,
            effort_fixed: false,
            mode: Mode::Ask.into(),
            send: Default::default(),
            unattended: false,
            wallet_budget: None,
            memory: true,
            rest: Map::new(),
        });
        let cases = vec![
            // Kinds only devices write, from a home.
            (home().into(), home_body(nobodys_home(), false), NotDevice),
            (home().into(), settings, NotDevice),
            (home().into(), Body::Delete { chat: c }, NotDevice),
            (home().into(), Body::BotOrder { bots: vec![c] }, NotDevice),
            // Kinds only homes write, from a device.
            (device(), prompt, NotHome),
            (device(), ack(to_other), NotHome),
            (device(), routine(home()), NotHome),
            // A chat's records, from another writer.
            (device(), user(3, c, Some(2), None), NotItsHome),
            (other_home().into(), user(3, c, Some(2), None), NotItsHome),
            (other_home().into(), head(c, Some(1), None), NotItsHome),
            (device(), chat_body(c, "Dogs", None), NotItsHome),
            (other_home().into(), routine(home()), NotItsHome),
            // A chat moving home, or one for a home nobody added.
            (
                other_home().into(),
                chat_body_on(other_home(), c, "", None),
                HomeChanged,
            ),
            (
                other_home().into(),
                chat_body_on(nobodys_home(), chat(3), "", None),
                NotItsHome,
            ),
            // Unknown chats and nodes, and nodes not at the head.
            (home().into(), user(3, chat(9), None, None), UnknownChat),
            (home().into(), head(chat(9), None, None), UnknownChat),
            (home().into(), head(c, Some(9), None), UnknownNode),
            (home().into(), user(3, c, Some(1), None), NotAtHead),
            (home().into(), user(3, c, None, None), NotAtHead),
            (home().into(), user(3, c, Some(9), None), NotAtHead),
            (home().into(), user(1, c, Some(2), None), NodeExists),
            // A bot record from another writer, or of a chat not created.
            (device(), bot_body(c, None), NotItsHome),
            (other_home().into(), bot_body(c, None), NotItsHome),
            (home().into(), bot_body(chat(9), None), UnknownChat),
            (other_home().into(), bot_body(d, None), UnknownChat),
            // Approvals of a call that isn't gated, or not under it.
            (home().into(), approval(3, c, 2, true, None), BadApproval),
            (home().into(), approval_of(1, 2), BadApproval),
            // Requests that can't be routed.
            (device(), send(chat(9)), UnknownChat),
            (device(), send_on(other_home(), c), OtherHome),
            (device(), new_chat(c), ChatExists),
            (
                device(),
                request_to(
                    home(),
                    None,
                    Request::Fork {
                        chat: d,
                        from_chat: c,
                        head: None,
                    },
                ),
                ChatExists,
            ),
            (
                device(),
                request_to(
                    home(),
                    Some(c),
                    Request::Fork {
                        chat: chat(5),
                        from_chat: c,
                        head: None,
                    },
                ),
                WrongChat,
            ),
            (
                device(),
                request_to(
                    home(),
                    None,
                    Request::Send {
                        text: "hi".to_owned(),
                        attachments: vec![],
                        tz: None,
                        after_stop: None,
                        continues: false,
                    },
                ),
                WrongChat,
            ),
            (
                device(),
                request_to(
                    home(),
                    Some(c),
                    Request::Disconnect {
                        connection: ConnectionId::from_array([1; 16]),
                    },
                ),
                WrongChat,
            ),
            (
                device(),
                request_to(
                    other_home(),
                    None,
                    Request::Routine(routine_of(home())),
                ),
                OtherHome,
            ),
            (device(), new_chat_on(nobodys_home(), chat(5)), UnknownHome),
            (device(), new_chat_on(retired, chat(5)), HomeRetired),
        ];
        for (writer, body, expected) in cases {
            let rejection = log.rejects(writer, body.clone());
            assert_eq!(rejection, expected, "{body:?}");
        }

        // A later version's record is counted, and otherwise skipped.
        let n = log.counts[&home().into()];
        let later = Record {
            v: 2,
            epoch: 0,
            ..record(home().into(), n, head(c, None, None))
        };
        let re = later.as_ref();
        *log.counts.get_mut(&home().into()).unwrap() += 1;
        let (_, result) = log.append(&home_key(home()), later);
        assert_eq!(rejection(result, re), Version);
        assert_eq!(log.model.next_n(&home().into()), n + 1);
        log.ok(home(), Body::Unknown);

        // A routine can't move homes.
        log.ok(home(), routine(home()));
        let moved = log.rejects(other_home(), routine(other_home()));
        assert_eq!(moved, HomeChanged);

        // The log goes on as if none of it had been written.
        assert_eq!(pending(&log.model, other_home()), [to_other]);
        log.ok(home(), assistant(3, c, 2));
        assert_eq!(path(&log.model, c), [1, 2, 3].map(id));
        assert_eq!(log.model.skips(), []);
        assert_eq!(log.model.stray_answers(), []);
    }

    /// A request of a kind a later release added, as a newer device writes
    /// it: this reader routes it by its record alone. So it is pending at
    /// its home until the home's `ack` answers it, a `delete` of its chat or
    /// the home's retirement cancels it, and it is rejected for what any
    /// request is.
    #[test]
    fn a_later_kind_is_routed_by_its_record() {
        let mut log = Log::new();
        let laptop = other_home();
        log.ok(device(), home_body(laptop, false));
        let retired = third_home();
        log.ok(device(), home_body(retired, true));
        let (c, m, gone) = (chat(1), chat(2), chat(3));
        for (home, chat) in [(home(), c), (laptop, m), (home(), gone)] {
            let new = log.request(new_chat_on(home, chat));
            log.ok(home, chat_body_on(home, chat, "", None));
            log.ok(home, ack(new));
        }
        log.ok(device(), Body::Delete { chat: gone });
        let later = |home, chat| request_to(home, chat, Request::Unknown);

        // Pending at its home, about its chat or none, until an ack.
        let answered = log.request(later(home(), Some(c)));
        let on_laptop = log.request(later(laptop, None));
        assert_eq!(pending(&log.model, home()), [answered]);
        assert_eq!(pending(&log.model, laptop), [on_laptop]);
        let refusal = Body::Ack {
            re: answered,
            outcome: Outcome::Failed {
                message: "Update lexebot".to_owned(),
            },
            cut: false,
        };
        log.ok(home(), refusal);
        assert_eq!(pending(&log.model, home()), []);

        // Rejected as any request would be.
        use Rejection::*;
        let cases = [
            (device(), later(nobodys_home(), None), UnknownHome),
            (device(), later(retired, None), HomeRetired),
            (device(), later(home(), Some(m)), OtherHome),
            (device(), later(home(), Some(chat(9))), UnknownChat),
            (device(), later(home(), Some(gone)), ChatDeleted),
            (laptop.into(), later(home(), None), NotItsHome),
        ];
        for (writer, body, expected) in cases {
            let rejection = log.rejects(writer, body.clone());
            assert_eq!(rejection, expected, "{body:?}");
        }

        // Cancelled by a `delete` of its chat, or its home retiring.
        let cancelled = log.request(later(home(), Some(c)));
        log.ok(device(), Body::Delete { chat: c });
        assert_eq!(pending(&log.model, home()), []);
        log.ok(device(), home_body(laptop, true));
        assert_eq!(pending(&log.model, laptop), []);
        log.ok(home(), ack(cancelled));
        assert_eq!(log.model.stray_answers(), []);
    }

    /// An approval node of `call` under `parent`, in chat 1.
    fn approval_of(call: u8, parent: u8) -> Body {
        let payload = Payload::Approval {
            call: id(call),
            allow: true,
            sig: None,
        };
        Body::Node(node(id(3), chat(1), Some(id(parent)), payload))
    }

    /// A record whose `re` answers nothing still applies.
    #[test]
    fn stray_answers_apply_but_answer_nothing() {
        let mut log = Log::new();
        let c = chat(1);
        log.ok(device(), home_body(other_home(), false));
        let new = log.request(new_chat(c));
        log.ok(home(), chat_body(c, "Cats", None));
        log.ok(home(), user(1, c, None, Some(new)));
        log.ok(home(), ack(new));
        let to_other = log.request(new_chat_on(other_home(), chat(2)));
        let send_c = log.request(send(c));
        let first = log.records.len() as u64 + 1;

        // A second answer, an answer to another home's request, one about
        // another chat, and records of kinds that don't answer a send.
        log.ok(home(), ack(new));
        log.ok(home(), ack(to_other));
        log.ok(home(), chat_body(chat(3), "Dogs", Some(send_c)));
        log.ok(home(), head(c, Some(1), Some(send_c)));
        log.ok(
            home(),
            Body::Node(Node {
                re: Some(send_c),
                ..node(id(2), c, Some(id(1)), assistant_payload())
            }),
        );

        assert_eq!(
            log.model.stray_answers(),
            [
                (first, StrayAnswer::Second),
                (first + 1, StrayAnswer::OtherHome),
                (first + 2, StrayAnswer::OtherChat),
                (first + 3, StrayAnswer::WrongKind),
                (first + 4, StrayAnswer::WrongKind),
            ]
        );
        assert_eq!(path(&log.model, c), [id(1), id(2)]);
        assert_eq!(log.model.chat(&chat(3)).unwrap().title, "Dogs");
        assert_eq!(pending(&log.model, home()), [send_c]);
        assert_eq!(pending(&log.model, other_home()), [to_other]);
        assert_eq!(log.model.rejected(), []);

        // An approval answers only the approval it was asked for.
        log.ok(home(), tool_call(3, c, 2, Some(Gate::Approval)));
        let approve = |allow| {
            about(
                c,
                Request::Approve {
                    call: id(3),
                    allow,
                    sig: None,
                },
            )
        };
        let deny = log.request(approve(false));
        log.ok(home(), approval(4, c, 3, true, Some(deny)));
        let stray = log.model.stray_answers().last();
        assert_eq!(
            stray.map(|(_, stray)| *stray),
            Some(StrayAnswer::WrongKind)
        );
        assert!(pending(&log.model, home()).contains(&deny));
    }

    /// The server may place a request after the record that answers it. A
    /// fresh reader remembers the answer, so the request isn't pending.
    #[test]
    fn an_answer_before_its_request_counts() {
        let mut log = Log::new();
        let c = chat(1);
        log.ok(device(), home_body(other_home(), false));
        log.ok(home(), chat_body(c, "Cats", None));

        // The device's next two records, as the server places them: each
        // after its answers.
        let rename = RecordRef {
            writer: device(),
            n: log.counts[&device()],
        };
        let send_c = RecordRef {
            n: rename.n + 1,
            ..rename
        };
        log.ok(home(), chat_body(c, "Dogs", Some(rename)));
        log.ok(other_home(), ack(send_c));
        log.ok(home(), ack(send_c));
        log.request(about(
            c,
            Request::Rename {
                title: "Dogs".to_owned(),
            },
        ));
        log.request(send(c));

        assert_eq!(pending(&log.model, home()), []);
        let strays = log
            .model
            .stray_answers()
            .iter()
            .map(|(_, stray)| *stray)
            .collect::<Vec<_>>();
        assert_eq!(strays, [StrayAnswer::OtherHome]);

        // An early answer that doesn't fit leaves the request pending.
        let set_head = RecordRef {
            writer: device(),
            n: log.counts[&device()],
        };
        log.ok(home(), chat_body(c, "Dogs", Some(set_head)));
        log.request(about(c, Request::SetHead { head: None }));
        assert_eq!(pending(&log.model, home()), [set_head]);
        let stray = log.model.stray_answers().last();
        assert_eq!(
            stray.map(|(_, stray)| *stray),
            Some(StrayAnswer::WrongKind)
        );
    }

    /// Routines, prompts and settings: the latest wins.
    #[test]
    fn the_latest_wins() {
        let mut log = Log::new();
        let routine = |prompt: &str, deleted| Routine {
            id: RoutineId::from_array([1; 16]),
            home: home(),
            schedule: Schedule::At { at: 0 }.into(),
            prompt: prompt.to_owned(),
            name: None,
            chat: None,
            own_chat: None,
            enabled: true,
            auto: false,
            deleted,
            rest: Map::new(),
        };
        let routine_a = Request::Routine(routine("a", false));
        let request = log.request(request_to(home(), None, routine_a));
        assert_eq!(pending(&log.model, home()), [request]);
        log.ok(
            home(),
            Body::Routine {
                routine: routine("a", false),
                re: Some(request),
            },
        );
        assert_eq!(pending(&log.model, home()), []);
        log.ok(
            home(),
            Body::Routine {
                routine: routine("b", false),
                re: None,
            },
        );
        let id = RoutineId::from_array([1; 16]);
        assert_eq!(log.model.routine(&id).unwrap().prompt, "b");
        log.ok(
            home(),
            Body::Routine {
                routine: routine("b", true),
                re: None,
            },
        );
        assert!(log.model.routine(&id).is_none());
        assert_eq!(log.model.routines().count(), 0);

        let prompt = |system: &str| {
            Body::Prompt(Prompt {
                system: system.to_owned(),
                tools: vec![],
            })
        };
        log.ok(home(), prompt("one"));
        log.ok(home(), prompt("two"));
        assert_eq!(log.model.prompt(&home()).unwrap().system, "two");
    }

    /// Deposits: the latest for a key host wins, the latest written last,
    /// and only a device writes one.
    #[test]
    fn keeps_the_latest_deposit_of_each_key_host() {
        let mut log = Log::new();
        let deposit = |key: u8, expires_at: Option<u64>| {
            Body::Deposit(Deposit {
                key_host: KeyHost {
                    cert_key: vec![key; 65],
                    vm: None,
                },
                held: expires_at.map(|expires_at| HeldDeposit {
                    instance_id: InstanceId::from_array([1; 16]),
                    data_disk_id: DataDiskId::from_array([2; 16]),
                    config_digest: Sha256Digest::new([3; 32]),
                    config_version: 1,
                    deposited_at_secs: 0,
                    expires_at_secs: expires_at,
                }),
            })
        };
        let held = |model: &Model| {
            let deposits = model.deposits().iter();
            let held =
                deposits.map(|d| (d.key_host.cert_key[0], d.held.clone()));
            held.map(|(key, held)| (key, held.map(|h| h.expires_at_secs)))
                .collect::<Vec<_>>()
        };

        log.ok(device(), deposit(1, Some(10)));
        log.ok(device(), deposit(2, Some(20)));
        log.ok(device(), deposit(1, None));
        assert_eq!(held(&log.model), [(2, Some(20)), (1, None)]);
        let rejection = log.rejects(home(), deposit(3, Some(30)));
        assert_eq!(rejection, Rejection::NotDevice);
        assert_eq!(held(&log.model), [(2, Some(20)), (1, None)]);
    }

    /// What a cold start costs: opening and applying 100,000 records, as a
    /// reader of a long log from its start does. Prints the times; run it
    /// optimized: `cargo test -p lexe-bot-core --release --lib --
    /// --ignored --nocapture cold_start`.
    #[test]
    #[ignore]
    fn cold_start_cost() {
        const RECORDS: usize = 100_000;
        let mut log = Log::new();
        let c = chat(1);
        log.ok(home(), chat_body(c, "Cats", None));

        // Turns of four records each: a request, its user node, a reply of
        // about a paragraph, and the ack.
        let text = "The quick brown fox jumps over the lazy dog. ".repeat(10);
        let mut head = None;
        let mut next_id = 0;
        while log.records.len() < RECORDS {
            let request = log.request(about(
                c,
                Request::Send {
                    text: text.clone(),
                    attachments: vec![],
                    tz: None,
                    after_stop: None,
                    continues: false,
                },
            ));
            for payload in [
                Payload::User {
                    text: text.clone(),
                    attachments: vec![],
                    author: device(),
                    from: Some(request),
                    tz: None,
                },
                Payload::Assistant {
                    text: text.clone(),
                    reasoning: None,
                    model: ModelId::from("glm-5.3"),
                    usage: None,
                },
            ] {
                next_id += 1;
                let id = honest_id(next_id);
                log.ok(home(), Body::Node(node(id, c, head, payload)));
                head = Some(id);
            }
            log.ok(home(), ack(request));
        }
        let log_key = AgentSecret::new(Secret::new([1; 32])).derive_log_key();
        let mut rng = FastRng::from_u64(1);
        let sealed = log.records[..RECORDS]
            .iter()
            .map(|signed| {
                let record = &signed.as_ref().unwrap().record;
                let key = key_of(record.writer);
                log_key.seal_record(&mut rng, &key, record).unwrap()
            })
            .collect::<Vec<_>>();
        let bytes = sealed.iter().map(Vec::len).sum::<usize>();

        let start = Instant::now();
        let opened = sealed
            .iter()
            .map(|sealed| log_key.open_record(sealed).unwrap())
            .collect::<Vec<_>>();
        let opening = start.elapsed();

        let account_pk = *account_key().public_key();
        let home_pk = *home_key(home()).public_key();
        let start = Instant::now();
        let signed = opened.iter().filter(|signed| {
            let pk = match signed.record.writer == home().into() {
                true => &home_pk,
                false => &account_pk,
            };
            signed.is_signed_by(pk)
        });
        assert_eq!(signed.count(), RECORDS);
        let checking = start.elapsed();

        let start = Instant::now();
        let mut model = Model::new(account_pk, 0);
        for (seq, record) in (1..).zip(opened) {
            model.apply(seq, record).unwrap();
        }
        let applying = start.elapsed();
        println!(
            "{RECORDS} records, {bytes} bytes sealed: opening {opening:?}, \
             applying {applying:?}, of which checking signatures about \
             {checking:?}",
        );
    }

    /// What a call of `model` used for `chat`'s node `node`: `input` tokens
    /// read and one written.
    fn usage_body(chat: ChatId, node: u8, model: &str, input: u64) -> Body {
        Body::Usage {
            chat,
            node: id(node),
            model: ModelId::from(model),
            usage: Usage {
                input_tokens: input,
                output_tokens: 1,
                cached_tokens: 0,
            },
        }
    }

    /// The `usage` records that name a node sum by model, saturating. Only
    /// the chat's home writes one, of a known node of the chat.
    #[test]
    fn usage_sums_by_node_and_model() {
        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        let (c, d) = (chat(1), chat(2));
        for (chat, n) in [(c, 1), (d, 2)] {
            let new = log.request(new_chat(chat));
            log.ok(home(), chat_body(chat, "Cats", None));
            log.ok(home(), user(n, chat, None, Some(new)));
        }
        let used = |log: &Log, node| {
            let used = log.model.usage(&id(node));
            used.map(|(model, usage)| (model.clone(), *usage))
                .collect::<Vec<_>>()
        };
        let usage = |input_tokens, output_tokens| Usage {
            input_tokens,
            output_tokens,
            cached_tokens: 0,
        };

        log.ok(home(), usage_body(c, 1, "kimi-k3", 5));
        log.ok(home(), usage_body(c, 1, "glm-5.3", 10));
        log.ok(home(), usage_body(c, 1, "glm-5.3", u64::MAX));
        let sums = [
            (ModelId::from("glm-5.3"), usage(u64::MAX, 2)),
            (ModelId::from("kimi-k3"), usage(5, 1)),
        ];
        assert_eq!(used(&log, 1), sums);

        // Another home's, a device's, one of another chat's node and one of
        // a node unknown are rejected.
        let cases = [
            (other_home().into(), usage_body(c, 1, "glm-5.3", 1)),
            (device(), usage_body(c, 1, "glm-5.3", 1)),
            (home().into(), usage_body(c, 2, "glm-5.3", 1)),
            (home().into(), usage_body(c, 9, "glm-5.3", 1)),
        ];
        let rejections = cases
            .into_iter()
            .map(|(writer, body)| log.rejects(writer, body))
            .collect::<Vec<_>>();
        let expected = [
            Rejection::NotItsHome,
            Rejection::NotItsHome,
            Rejection::WrongChat,
            Rejection::UnknownNode,
        ];
        assert_eq!(rejections, expected);
        assert_eq!(used(&log, 1), sums);
        assert!(used(&log, 2).is_empty());
    }

    fn bot_body(chat: ChatId, ghost: Option<Ghost>) -> Body {
        Body::Bot {
            chat,
            ghost,
            pin: false,
        }
    }

    /// A chat's latest `bot` record wins. A bot is one since the record that
    /// made it one, whatever ghost a later one gives it, until one makes it
    /// a chat again.
    #[test]
    fn the_latest_bot_record_wins_and_since_stays() {
        let mut log = Log::new();
        let c = chat(1);
        log.request(new_chat(c));
        log.ok(home(), chat_body(c, "Plants", None));
        let mut bot_at = |at, ghost| {
            let (seq, _, result) = log.write_at(home(), at, bot_body(c, ghost));
            result.unwrap_or_else(|e| panic!("seq {seq}: {e}"));
            log.model.bot(&c).map(|bot| (bot.ghost.clone(), bot.since))
        };
        let sky = Ghost::new(GhostColor::Sky, GhostShape::Tall);
        let pink = Ghost::new(GhostColor::Pink, GhostShape::Waves);
        assert_eq!(bot_at(100, Some(sky.clone())), Some((sky, 100)));
        let changed = bot_at(200, Some(pink.clone()));
        assert_eq!(changed, Some((pink.clone(), 100)));
        assert_eq!(bot_at(300, None), None);
        assert_eq!(bot_at(400, Some(pink.clone())), Some((pink, 400)));
        let bots = log.model.bots().map(|bot| bot.chat).collect::<Vec<_>>();
        assert_eq!(bots, [c]);
    }

    /// A bot is pinned since the record that pinned it, whatever ghost a
    /// later one that keeps the pin gives it, until one unpins it or makes
    /// it a chat again.
    #[test]
    fn a_pin_keeps_its_time() {
        let mut log = Log::new();
        let c = chat(1);
        log.request(new_chat(c));
        log.ok(home(), chat_body(c, "Plants", None));
        let sky = Ghost::new(GhostColor::Sky, GhostShape::Tall);
        let pink = Ghost::new(GhostColor::Pink, GhostShape::Waves);
        let mut pin_at = |at, ghost: Option<&Ghost>, pin| {
            let ghost = ghost.cloned();
            let body = Body::Bot {
                chat: c,
                ghost,
                pin,
            };
            let (seq, _, result) = log.write_at(home(), at, body);
            result.unwrap_or_else(|e| panic!("seq {seq}: {e}"));
            log.model.bot(&c).and_then(|bot| bot.pin)
        };
        assert_eq!(pin_at(100, Some(&sky), false), None);
        assert_eq!(pin_at(200, Some(&sky), true), Some(200));
        assert_eq!(pin_at(300, Some(&pink), true), Some(200));
        assert_eq!(pin_at(400, Some(&pink), false), None);
        assert_eq!(pin_at(500, Some(&pink), true), Some(500));
        assert_eq!(pin_at(600, None, true), None);
        assert_eq!(pin_at(700, Some(&sky), true), Some(700));
    }

    /// A `set_bot` is routed by its record's chat, as a kind added after v1
    /// is, which may be one that a pending `new_chat` asks for, or none.
    #[test]
    fn set_bot_may_name_a_requested_chat() {
        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        let (c, d, gone) = (chat(1), chat(2), chat(3));
        let set_bot = || Request::SetBot {
            name: Some("Shopper".to_owned()),
            ghost: Some(Ghost::new(GhostColor::Sky, GhostShape::Tall)),
            pin: None,
        };
        let opened = log.request(new_chat(c));
        let asked = log.request(request_to(home(), Some(c), set_bot()));
        let about_none = log.request(request_to(home(), None, set_bot()));
        let chats = log
            .model
            .pending(&home())
            .map(|pending| pending.chat)
            .collect::<Vec<_>>();
        assert_eq!(chats, [Some(c), Some(c), None]);
        assert_eq!(pending(&log.model, home()), [opened, asked, about_none]);

        log.request(new_chat_on(other_home(), d));
        log.request(new_chat(gone));
        log.ok(device(), Body::Delete { chat: gone });
        let cases = [
            (d, Rejection::OtherHome),
            (gone, Rejection::ChatDeleted),
            (chat(9), Rejection::UnknownChat),
        ];
        for (chat, why) in cases {
            let body = request_to(home(), Some(chat), set_bot());
            assert_eq!(log.rejects(device(), body), why);
        }
    }

    /// Only an `ack` answers a `set_bot`: the `chat` and `bot` records its
    /// home writes before it answer nothing.
    #[test]
    fn set_bot_is_answered_by_an_ack_only() {
        let mut log = Log::new();
        let c = chat(1);
        let ghost = Some(Ghost::new(GhostColor::Sky, GhostShape::Tall));
        let opened = log.request(new_chat(c));
        let set_bot = Request::SetBot {
            name: Some("Shopper".to_owned()),
            ghost: ghost.clone(),
            pin: None,
        };
        let asked = log.request(request_to(home(), Some(c), set_bot));

        log.ok(home(), chat_body(c, "Shopper", Some(asked)));
        log.ok(home(), bot_body(c, ghost));
        assert_eq!(pending(&log.model, home()), [opened, asked]);
        let strays = log.model.stray_answers();
        assert_eq!(
            strays.last().map(|(_, s)| *s),
            Some(StrayAnswer::WrongKind)
        );
        log.ok(home(), ack(asked));
        assert_eq!(pending(&log.model, home()), [opened]);
    }

    /// A `set_effort` is routed by its record's chat, as a kind added after
    /// v1 is, which may be one that a pending `new_chat` asks for, or none.
    #[test]
    fn set_effort_may_name_a_requested_chat() {
        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        let (c, d, gone) = (chat(1), chat(2), chat(3));
        let set_effort = || Request::SetEffort {
            effort: Some(Effort::from("high")),
        };
        let opened = log.request(new_chat(c));
        let asked = log.request(request_to(home(), Some(c), set_effort()));
        let about_none = log.request(request_to(home(), None, set_effort()));
        let chats = log
            .model
            .pending(&home())
            .map(|pending| pending.chat)
            .collect::<Vec<_>>();
        assert_eq!(chats, [Some(c), Some(c), None]);
        assert_eq!(pending(&log.model, home()), [opened, asked, about_none]);

        log.request(new_chat_on(other_home(), d));
        log.request(new_chat(gone));
        log.ok(device(), Body::Delete { chat: gone });
        let cases = [
            (d, Rejection::OtherHome),
            (gone, Rejection::ChatDeleted),
            (chat(9), Rejection::UnknownChat),
        ];
        for (chat, why) in cases {
            let body = request_to(home(), Some(chat), set_effort());
            assert_eq!(log.rejects(device(), body), why);
        }
    }

    /// Only an `ack` answers a `set_effort`: the `chat` record its home
    /// writes before it answers nothing.
    #[test]
    fn set_effort_is_answered_by_an_ack_only() {
        let mut log = Log::new();
        let c = chat(1);
        let opened = log.request(new_chat(c));
        let set_effort = Request::SetEffort {
            effort: Some(Effort::from("high")),
        };
        let asked = log.request(request_to(home(), Some(c), set_effort));

        log.ok(home(), chat_body(c, "Cats", Some(asked)));
        assert_eq!(pending(&log.model, home()), [opened, asked]);
        let strays = log.model.stray_answers();
        assert_eq!(
            strays.last().map(|(_, s)| *s),
            Some(StrayAnswer::WrongKind)
        );
        log.ok(home(), ack(asked));
        assert_eq!(pending(&log.model, home()), [opened]);
    }

    /// A deleted chat's bot is no bot, and no `bot` record changes it, but
    /// the model remembers it was one. A chat made a chat again before its
    /// delete was none.
    #[test]
    fn a_deleted_bot_is_remembered() {
        let mut log = Log::new();
        let (c, d) = (chat(1), chat(2));
        let ghost = Some(Ghost::new(GhostColor::Lime, GhostShape::Round));
        for id in [c, d] {
            log.request(new_chat(id));
            log.ok(home(), chat_body(id, "Plants", None));
            log.ok(home(), bot_body(id, ghost.clone()));
        }
        log.ok(home(), bot_body(d, None));
        for id in [c, d] {
            log.ok(device(), Body::Delete { chat: id });
        }

        assert_eq!(log.model.bot(&c), None);
        assert_eq!(log.model.bots().count(), 0);
        assert!(log.model.was_bot(&c));
        assert!(!log.model.was_bot(&d));
        let rejection = log.rejects(home(), bot_body(c, ghost));
        assert_eq!(rejection, Rejection::ChatDeleted);
    }

    /// A log whose home made each of `chats` a bot and pinned it, in order.
    fn pinned_bots(chats: &[ChatId]) -> Log {
        let mut log = Log::new();
        for &chat in chats {
            log.request(new_chat(chat));
            log.ok(home(), chat_body(chat, "Plants", None));
            log.ok(home(), pin_body(chat, true));
        }
        log
    }

    /// A `bot` record that makes `chat` a bot, pinned or not.
    fn pin_body(chat: ChatId, pin: bool) -> Body {
        let ghost = Some(Ghost::new(GhostColor::Lime, GhostShape::Round));
        Body::Bot { chat, ghost, pin }
    }

    fn order_body(bots: &[ChatId]) -> Body {
        Body::BotOrder {
            bots: bots.to_vec(),
        }
    }

    /// The latest `bot_order` record orders the pinned bots, whichever
    /// device wrote it, and a home's is rejected.
    #[test]
    fn the_latest_order_wins() {
        let (a, b, c) = (chat(1), chat(2), chat(3));
        let mut log = pinned_bots(&[a, b, c]);
        assert!(log.model.bot_order().is_empty());

        log.ok(device(), order_body(&[c, a, b]));
        assert_eq!(log.model.bot_order(), [c, a, b]);
        let other_device = WriterId::from_array([0xd1; 16]);
        log.ok(other_device, order_body(&[b, c]));
        assert_eq!(log.model.bot_order(), [b, c]);
        let rejection = log.rejects(home(), order_body(&[a]));
        assert_eq!(rejection, Rejection::NotDevice);
    }

    /// Of a `bot_order` record, the model keeps the bots pinned as of it,
    /// each once: not a bot that isn't pinned, a chat that is no bot, a
    /// deleted bot or a chat not created.
    #[test]
    fn an_order_keeps_only_pinned_bots() {
        let (a, unpinned, plain, gone) = (chat(1), chat(2), chat(3), chat(4));
        let mut log = pinned_bots(&[a, unpinned, gone]);
        log.ok(home(), pin_body(unpinned, false));
        log.request(new_chat(plain));
        log.ok(home(), chat_body(plain, "Notes", None));
        log.ok(device(), Body::Delete { chat: gone });

        log.ok(
            device(),
            order_body(&[chat(9), unpinned, a, plain, gone, a]),
        );
        assert_eq!(log.model.bot_order(), [a]);
    }

    /// An order that names a bot whose pin its home writes later, as one
    /// that a `set_bot` still on its way to the home pins, keeps the bot
    /// out, as it does a bot pinned later: both come after the bots the
    /// order names.
    #[test]
    fn a_pin_after_the_order_is_not_in_it() {
        let (a, b, c) = (chat(1), chat(2), chat(3));
        let mut log = pinned_bots(&[a]);
        for chat in [b, c] {
            log.request(new_chat(chat));
            log.ok(home(), chat_body(chat, "Trips", None));
            log.ok(home(), pin_body(chat, false));
        }
        let pin = Request::SetBot {
            name: None,
            ghost: Some(Ghost::new(GhostColor::Lime, GhostShape::Round)),
            pin: Some(true),
        };
        let asked = log.request(request_to(home(), Some(b), pin));

        log.ok(device(), order_body(&[b, a]));
        log.ok(home(), pin_body(b, true));
        log.ok(home(), ack(asked));
        log.ok(home(), pin_body(c, true));
        assert_eq!(log.model.bot_order(), [a]);
    }

    /// A bot unpinned, made a chat again or deleted leaves the order, so
    /// that pinned again it comes after the bots the order names. A record
    /// that keeps the pin keeps the bot's place.
    #[test]
    fn an_unpinned_bot_leaves_the_order() {
        let (a, b, c, d) = (chat(1), chat(2), chat(3), chat(4));
        let mut log = pinned_bots(&[a, b, c, d]);
        log.ok(device(), order_body(&[d, c, b, a]));
        let pink = Some(Ghost::new(GhostColor::Pink, GhostShape::Waves));
        let repainted = Body::Bot {
            chat: d,
            ghost: pink,
            pin: true,
        };
        log.ok(home(), repainted);
        assert_eq!(log.model.bot_order(), [d, c, b, a]);

        log.ok(home(), pin_body(a, false));
        log.ok(home(), pin_body(a, true));
        log.ok(home(), bot_body(b, None));
        log.ok(home(), pin_body(b, true));
        log.ok(device(), Body::Delete { chat: c });
        assert_eq!(log.model.bot_order(), [d]);
    }

    // --- Property tests --- //

    /// The chats an honest device and home work on, apart from those of
    /// [`arb_body`].
    const HONEST_CHATS: [u8; 4] = [10, 11, 12, 13];

    /// An honest node's id, apart from those of [`arb_body`].
    fn honest_id(n: u16) -> NodeId {
        let [hi, lo] = n.to_be_bytes();
        NodeId::from_array([
            0xbb, hi, lo, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ])
    }

    /// A writer that never writes a request, so that the `re`s of
    /// [`arb_body`] never name an honest request.
    fn stranger() -> WriterId {
        WriterId::from_array([0xee; 16])
    }

    /// A body from a small universe of ids, so that random ones collide,
    /// and apart from the honest chats, nodes, requests and home. A husk
    /// names a sequence number no log of a test reaches, unless the test
    /// aims it.
    fn arb_body() -> impl Strategy<Value = Body> {
        let chats = (0u8..3).prop_map(chat);
        let nodes = (0u8..6).prop_map(id);
        let homes = prop_oneof![Just(home()), Just(other_home())];
        let res = (0u64..8).prop_map(|n| RecordRef {
            writer: stranger(),
            n,
        });
        let requests = (
            chats.clone(),
            homes.clone(),
            nodes.clone(),
            0u8..9,
            any::<bool>(),
        )
            .prop_map(|(chat, home, node, kind, about)| {
                let request = match kind {
                    0 => Request::NewChat {
                        chat,
                        text: String::new(),
                        attachments: vec![],
                        model: None,
                        effort: None,
                        names_effort: false,
                        tz: None,
                        opening: None,
                        outside_confirmed: false,
                    },
                    1 => Request::Send {
                        text: String::new(),
                        attachments: vec![],
                        tz: None,
                        after_stop: None,
                        continues: false,
                    },
                    2 => Request::SetHead { head: Some(node) },
                    3 => Request::Fork {
                        chat,
                        from_chat: chat,
                        head: None,
                    },
                    4 => Request::Disconnect {
                        connection: ConnectionId::from_array([1; 16]),
                    },
                    5 => Request::SetBot {
                        name: None,
                        ghost: None,
                        pin: None,
                    },
                    6 => Request::RemoveConnector {
                        connector: ConnectorId::from_array([1; 16]),
                    },
                    7 => Request::SetEffort { effort: None },
                    _ => Request::Unknown,
                };
                request_to(home, about.then_some(chat), request)
            });
        let payloads =
            (0u8..3, nodes.clone()).prop_map(|(kind, call)| match kind {
                0 => assistant_payload(),
                1 => tool_call_payload(Some(Gate::Approval)),
                _ => Payload::Approval {
                    call,
                    allow: true,
                    sig: None,
                },
            });
        let node_bodies = (
            nodes.clone(),
            chats.clone(),
            prop::option::of(nodes.clone()),
            prop::option::of(res.clone()),
            payloads,
        )
            .prop_map(|(id, chat, parent, re, payload)| {
                Body::Node(Node {
                    re,
                    ..node(id, chat, parent, payload)
                })
            });
        let chat_bodies =
            (chats.clone(), homes.clone(), prop::option::of(res.clone()))
                .prop_map(|(chat, home, re)| chat_body_on(home, chat, "", re));
        let ghosts = prop_oneof![
            Just(None),
            Just(Some(Ghost::new(GhostColor::Lime, GhostShape::Round))),
        ];
        let bot_bodies = (chats.clone(), ghosts, any::<bool>())
            .prop_map(|(chat, ghost, pin)| Body::Bot { chat, ghost, pin });
        let bot_orders = prop::collection::vec(chats.clone(), 0..4)
            .prop_map(|bots| Body::BotOrder { bots });
        let memories =
            (homes.clone(), any::<bool>()).prop_map(|(home, cleared)| {
                memory_body(home, if cleared { "" } else { "<m>" })
            });
        // The ids of entries and lines that any writer's first records
        // make.
        let entry_writers = prop_oneof![
            Just(device()),
            Just(home().into()),
            Just(other_home().into()),
            Just(stranger()),
        ];
        let entries = (entry_writers, 0u64..12, prop::option::of(0u32..3))
            .prop_map(|(writer, n, line)| EntryId { writer, n, line });
        let text = || "<m>".to_owned();
        let entry_ops = prop_oneof![
            prop::option::of(entries.clone())
                .prop_map(move |of| EntryOp::Add { text: text(), of }),
            entries.clone().prop_map(move |entry| EntryOp::Change {
                entry,
                text: text()
            }),
            entries.clone().prop_map(|entry| EntryOp::Bump { entry }),
            entries.prop_map(|entry| EntryOp::Remove { entry }),
            Just(EntryOp::Unknown),
        ];
        let memory_entries = (homes.clone(), entry_ops)
            .prop_map(|(home, op)| Body::MemoryEntry { home, op });
        let connection_states = prop_oneof![
            Just(ConnectionState::Connected),
            Just(ConnectionState::Disconnected { revoked: false }),
        ];
        let connections = (
            homes.clone(),
            1u8..3,
            connection_states,
            prop::option::of(res.clone()),
        )
            .prop_map(|(home, id, state, re)| {
                connection_body(home, id, state, re)
            });
        let connector_states = prop_oneof![
            Just(ConnectorState::Connected),
            Just(ConnectorState::Removed { revoked: false }),
        ];
        let connectors = (
            homes.clone(),
            1u8..3,
            connector_states,
            prop::option::of(res.clone()),
        )
            .prop_map(|(home, id, state, re)| {
                connector_body(home, id, state, re)
            });
        let tool_allows = (homes.clone(), 1u8..3).prop_map(|(home, id)| {
            Body::ToolAllow(ToolAllow {
                home,
                connector: ConnectorId::from_array([id; 16]),
                tools: vec![AllowedTool {
                    name: "list_todos".to_owned(),
                    hash: [7; 32],
                }],
                rest: Map::new(),
            })
        });
        // Of each list this release knows, and of a later one.
        let husks = (
            1..=HUSK_VERSION + 1,
            1_000u64..1_010,
            prop_oneof![
                node_bodies.clone(),
                chat_bodies.clone(),
                requests.clone(),
                res.clone().prop_map(ack),
                memories.clone(),
                memory_entries.clone(),
                Just(home_body(other_home(), false)),
            ],
        )
            .prop_map(|(v, seq, was)| Body::Purged {
                v,
                seq,
                hash: [0x5a; 32],
                was: Box::new(was),
            });
        let purges = (
            prop::collection::vec((1u64..40, 1u64..4), 0..3),
            any::<bool>(),
        )
            .prop_map(|(seqs, file)| Body::Purge {
                seqs,
                blobs: file
                    .then(|| BlobHash::from_array([0xb0; 32]))
                    .into_iter()
                    .collect(),
            });
        let usages = (chats.clone(), 0u8..6, any::<u64>()).prop_map(
            |(chat, node, input)| usage_body(chat, node, "glm", input),
        );
        let other_homes = prop_oneof![Just(other_home()), Just(third_home()),];
        prop_oneof![
            (other_homes, any::<bool>(), any::<bool>()).prop_map(
                |(id, retired, rekeyed)| {
                    let mut home = Home {
                        retired,
                        ..home_record(id)
                    };
                    if rekeyed {
                        home.pk = *home_key(nobodys_home()).public_key();
                    }
                    Body::Home(home)
                }
            ),
            requests,
            chats.clone().prop_map(|chat| Body::Delete { chat }),
            (chats.clone(), 0u64..40)
                .prop_map(|(chat, seen)| Body::Read { chat, seen }),
            chat_bodies,
            bot_bodies,
            bot_orders,
            node_bodies,
            (
                chats,
                prop::option::of(nodes),
                prop::option::of(res.clone())
            )
                .prop_map(|(chat, head, re)| Body::Head {
                    chat,
                    head,
                    re
                }),
            res.prop_map(ack),
            connections,
            connectors,
            tool_allows,
            memories,
            memory_entries,
            husks,
            purges,
            usages,
            Just(Body::Unknown),
        ]
    }

    /// What a test's log does next.
    #[derive(Clone, Debug)]
    enum Action {
        /// A user's request about honest chat `a`, or another step about
        /// it, by `kind`.
        Device { kind: u8, a: u8, b: u8 },
        /// The home's next step on its pending work, choosing by `choice`
        /// where it may.
        Home { choice: u8 },
        /// A record from anyone, or one withheld or unreadable.
        Garbage {
            writer: WriterId,
            body: Box<Body>,
            odds: u8,
        },
        /// A record of the log again, by `pick`, as the server may replay
        /// one.
        Replay { pick: u16 },
    }

    fn arb_action() -> impl Strategy<Value = Action> {
        let writers = prop_oneof![
            Just(device()),
            Just(home().into()),
            Just(other_home().into()),
            Just(stranger()),
        ];
        prop_oneof![
            4 => (0u8..16, 0u8..4, 0u8..4)
                .prop_map(|(kind, a, b)| Action::Device { kind, a, b }),
            6 => any::<u8>().prop_map(|choice| Action::Home { choice }),
            3 => (writers, arb_body(), 0u8..10).prop_map(
                |(writer, body, odds)| Action::Garbage {
                    writer,
                    body: Box::new(body),
                    odds,
                }
            ),
            1 => any::<u16>().prop_map(|pick| Action::Replay { pick }),
        ]
    }

    /// An honest device and home over a [`Log`], which check the model
    /// against what they wrote: the requests unanswered, each turn
    /// request's user node, and which chats run. Each content field they
    /// write holds a marker of its own ([`Honest::mark`]).
    #[derive(Default)]
    struct Honest {
        /// The requests the device wrote, and the home's runs and tries of
        /// its routine, that the home hasn't answered, with their user nodes
        /// once written.
        open: BTreeMap<RecordRef, Option<NodeId>>,
        /// Every request the device wrote, and every run and try.
        written: BTreeSet<RecordRef>,
        /// The regenerations whose step back the home has written.
        stepped_back: BTreeSet<RecordRef>,
        /// The requests each chat's `delete` cancelled.
        cancelled: BTreeMap<ChatId, Vec<RecordRef>>,
        next_id: u16,
        marks: u32,
        /// The occurrence of the home's routine it last ran.
        last_run: u64,
    }

    impl Honest {
        fn fresh_id(&mut self) -> NodeId {
            self.next_id += 1;
            honest_id(self.next_id)
        }

        /// Content that no other record holds, so that a test can find
        /// where it went.
        fn mark(&mut self) -> String {
            self.marks += 1;
            format!("<m{}>", self.marks)
        }

        /// A file from a small universe, so that chats share files.
        fn file(&mut self, k: u8) -> BlobRef {
            BlobRef {
                hash: BlobHash::from_array([0xb0 + k % 3; 32]),
                name: Some(self.mark()),
                media_type: "image/png".to_owned(),
                size: 1,
                rest: Map::new(),
            }
        }

        /// A message's text, files and time zone.
        fn message(&mut self, k: u8) -> (String, Vec<BlobRef>, Option<String>) {
            (self.mark(), vec![self.file(k)], Some(self.mark()))
        }

        fn assistant(&mut self) -> Payload {
            Payload::Assistant {
                text: self.mark(),
                reasoning: Some(self.mark()),
                model: ModelId::from("glm-5.3"),
                usage: Some(Usage {
                    input_tokens: 1,
                    output_tokens: 2,
                    cached_tokens: 0,
                }),
            }
        }

        fn tool_call(&mut self, gate: Option<Gate>) -> Payload {
            Payload::ToolCall {
                call: self.mark(),
                name: self.mark(),
                input: self.mark(),
                gate,
                reason: gate.map(|_| GateReason::Share),
                preview: gate.map(|_| self.mark()),
            }
        }

        /// Writes the user's request, or what the device or the home does
        /// about chat `a` beside the turns, if the model shows it can.
        fn device(&mut self, log: &mut Log, kind: u8, a: u8, b: u8) {
            let c = chat(HONEST_CHATS[usize::from(a)]);
            let other = chat(HONEST_CHATS[usize::from(b)]);
            let model = &log.model;
            let deleted = model.deleted.contains(&c);
            let exists = model.chat(&c).is_some();
            let creatable = !deleted && model.chat_home(c).is_none();
            let path = model
                .path(&c)
                .iter()
                .map(|n| (*n).clone())
                .collect::<Vec<_>>();
            let last_user = path
                .iter()
                .rev()
                .find(|n| matches!(n.payload, Payload::User { .. }))
                .map(|n| n.id);
            let request = match kind {
                0 if creatable => {
                    let (text, attachments, tz) = self.message(b);
                    let new_chat = Request::NewChat {
                        chat: c,
                        text,
                        attachments,
                        model: None,
                        effort: None,
                        names_effort: false,
                        tz,
                        opening: None,
                        outside_confirmed: false,
                    };
                    request_to(home(), None, new_chat)
                }
                1 if exists => {
                    let (text, attachments, tz) = self.message(b);
                    let send = Request::Send {
                        text,
                        attachments,
                        tz,
                        after_stop: None,
                        continues: false,
                    };
                    about(c, send)
                }
                2 if exists => about(
                    c,
                    Request::SetHead {
                        head: path.first().map(|n| n.id),
                    },
                ),
                3 if exists && last_user.is_some() => {
                    let (text, attachments, tz) = self.message(b);
                    let edit = Request::Edit {
                        node: last_user.expect("Checked"),
                        text,
                        attachments,
                        tz,
                    };
                    about(c, edit)
                }
                4 if exists && last_user.is_some() => about(
                    c,
                    Request::Regenerate {
                        node: last_user.expect("Checked"),
                    },
                ),
                5 if exists
                    && !model.deleted.contains(&other)
                    && model.chat_home(other).is_none() =>
                    request_to(
                        home(),
                        None,
                        Request::Fork {
                            chat: other,
                            from_chat: c,
                            head: path.last().map(|n| n.id),
                        },
                    ),
                6 if exists => about(c, Request::Rename { title: self.mark() }),
                7 if exists => match path.last() {
                    Some(call) => about(
                        c,
                        Request::Approve {
                            call: call.id,
                            allow: b.is_multiple_of(2),
                            sig: Some(ed25519::Signature::new([7; 64])),
                        },
                    ),
                    None => return,
                },
                8 if exists => {
                    log.ok(device(), Body::Delete { chat: c });
                    let cancelled = self
                        .open
                        .keys()
                        .filter(|re| log.model.requests[*re].cancelled)
                        .copied()
                        .collect::<Vec<_>>();
                    for re in &cancelled {
                        self.open.remove(re);
                    }
                    self.cancelled.entry(c).or_default().extend(cancelled);
                    return;
                }
                // The account's memory on the home, and its clearing.
                9 => {
                    log.ok(device(), memory_body(home(), &self.mark()));
                    return;
                }
                10 => {
                    log.ok(device(), memory_body(home(), ""));
                    return;
                }
                // An entry of it, and a change or the removal of what it
                // lists, by `b`: a line that waits is entered.
                13 => {
                    let text = self.mark();
                    let op = EntryOp::Add { text, of: None };
                    log.ok(device(), Body::MemoryEntry { home: home(), op });
                    return;
                }
                14 | 15 => {
                    let picked = {
                        let memory = log.model.memory(&home());
                        let listed =
                            memory.map(HomeMemory::listed).unwrap_or_default();
                        let at = usize::from(b) % listed.len().max(1);
                        listed.get(at).map(|entry| (entry.id, entry.waits))
                    };
                    let Some((id, waits)) = picked else {
                        return;
                    };
                    let op = match (waits, kind) {
                        (true, _) => EntryOp::Add {
                            text: self.mark(),
                            of: Some(id),
                        },
                        (false, 14) => EntryOp::Change {
                            entry: id,
                            text: self.mark(),
                        },
                        (false, _) => EntryOp::Remove { entry: id },
                    };
                    log.ok(device(), Body::MemoryEntry { home: home(), op });
                    return;
                }
                // The home runs its routine, or tries it by hand, in the
                // chat or a new one.
                11 if creatable || exists => {
                    let (text, attachments, tz) = self.message(b);
                    let request = match exists {
                        true => about(
                            c,
                            Request::Send {
                                text,
                                attachments,
                                tz,
                                after_stop: None,
                                continues: false,
                            },
                        ),
                        false => {
                            let new_chat = Request::NewChat {
                                chat: c,
                                text,
                                attachments,
                                model: None,
                                effort: None,
                                names_effort: false,
                                tz,
                                opening: None,
                                outside_confirmed: false,
                            };
                            request_to(home(), None, new_chat)
                        }
                    };
                    let routine = routine_of(home()).id;
                    let request = match b.is_multiple_of(2) {
                        true => {
                            self.last_run += 1;
                            let at = self.last_run;
                            with_run(request, RoutineRun { routine, at })
                        }
                        false => with_trial(request, routine),
                    };
                    let re = log.ok(home(), request);
                    self.written.insert(re);
                    self.open.insert(re, None);
                    return;
                }
                // The home writes for a deleted chat, as it would if it
                // hadn't read the delete yet.
                12 if deleted => {
                    self.late(log, c, b);
                    return;
                }
                _ => return,
            };
            let re = log.request(request);
            self.written.insert(re);
            self.open.insert(re, None);
        }

        /// Writes, as the home, a node, a title or an answer for deleted
        /// chat `c`, by `b`.
        fn late(&mut self, log: &mut Log, c: ChatId, b: u8) {
            let cancelled =
                self.cancelled.get(&c).and_then(|res| res.first()).copied();
            match (b % 3, cancelled) {
                (0, _) => {
                    let payload = self.assistant();
                    let node = Node {
                        harness: Some(self.mark()),
                        ..node(self.fresh_id(), c, None, payload)
                    };
                    let rejection = log.rejects(home(), Body::Node(node));
                    assert_eq!(rejection, Rejection::ChatDeleted);
                }
                (1, _) | (_, None) => {
                    let title = self.mark();
                    let rejection =
                        log.rejects(home(), chat_body(c, &title, None));
                    assert_eq!(rejection, Rejection::ChatDeleted);
                }
                (_, Some(re)) => {
                    let outcome = Outcome::Failed {
                        message: self.mark(),
                    };
                    log.ok(
                        home(),
                        Body::Ack {
                            re,
                            outcome,
                            cut: false,
                        },
                    );
                }
            }
        }

        /// The home's next step: the first of its honest requests it can
        /// make progress on, as the model shows it.
        fn home(&mut self, log: &mut Log, choice: u8) {
            let pending = log
                .model
                .pending(&home())
                .filter(|p| self.open.contains_key(&p.re))
                .cloned()
                .collect::<Vec<_>>();
            let mut turns_seen = BTreeSet::new();
            for pending in pending {
                let chat = pending.chat.expect("Chat requests");
                if pending.request.is_turn() && !turns_seen.insert(chat) {
                    // A later turn of a chat waits for the earlier.
                    continue;
                }
                if self.step(log, &pending, choice) {
                    return;
                }
            }
        }

        /// Takes one step on `pending`, returning whether it wrote.
        fn step(
            &mut self,
            log: &mut Log,
            pending: &PendingRequest,
            choice: u8,
        ) -> bool {
            let re = pending.re;
            let c = pending.chat.expect("Chat requests");
            let head = log.model.chat(&c).and_then(|chat| chat.head);
            let head_node = head.and_then(|h| log.model.node(&h)).cloned();
            match &pending.request {
                Request::NewChat { .. } if log.model.chat(&c).is_none() => {
                    let title = self.mark();
                    log.ok(home(), chat_body(c, &title, None));
                }
                Request::NewChat { .. } | Request::Send { .. }
                    if pending.user_node.is_none() =>
                    self.write_user(log, c, head, re, choice),
                Request::Edit { node, .. } if pending.user_node.is_none() => {
                    let parent =
                        log.model.node(node).and_then(|e| e.node.parent);
                    if head == parent {
                        self.write_user(log, c, head, re, choice);
                    } else {
                        log.ok(
                            home(),
                            Body::Head {
                                chat: c,
                                head: parent,
                                re: None,
                            },
                        );
                    }
                }
                Request::Regenerate { node, .. }
                    if !self.stepped_back.contains(&re) =>
                {
                    log.ok(
                        home(),
                        Body::Head {
                            chat: c,
                            head: Some(*node),
                            re: None,
                        },
                    );
                    self.stepped_back.insert(re);
                }
                request if request.is_turn() => {
                    let Some(head_node) = head_node else {
                        let payload = self.assistant();
                        self.write_node(log, c, head, payload);
                        return true;
                    };
                    let next = match head_node.node.payload {
                        Payload::ToolCall { gate: Some(_), .. } =>
                            return false,
                        Payload::User { .. } => match choice % 4 {
                            0 => self.assistant(),
                            1 => self.tool_call(None),
                            2 => self.tool_call(Some(Gate::Approval)),
                            _ => Payload::Summary { text: self.mark() },
                        },
                        Payload::ToolCall { .. } | Payload::Approval { .. } =>
                            Payload::ToolResult {
                                call: self.mark(),
                                output: vec![
                                    Part::Text { text: self.mark() },
                                    Part::Blob {
                                        blob: self.file(choice),
                                    },
                                ],
                                is_error: false,
                            },
                        Payload::ToolResult { .. } => match choice % 2 {
                            0 => self.assistant(),
                            _ => Payload::Effect {
                                what: self.mark(),
                                detail: json!({ "m": self.mark() }),
                            },
                        },
                        _ => {
                            let outcome = match choice % 3 {
                                0 => Outcome::Done,
                                1 => Outcome::Stopped,
                                _ => Outcome::Failed {
                                    message: self.mark(),
                                },
                            };
                            log.ok(
                                home(),
                                Body::Ack {
                                    re,
                                    outcome,
                                    cut: false,
                                },
                            );
                            self.open.remove(&re);
                            return true;
                        }
                    };
                    self.write_node(log, c, head, next);
                }
                Request::SetHead { head: to, .. } => {
                    log.ok(
                        home(),
                        Body::Head {
                            chat: c,
                            head: *to,
                            re: Some(re),
                        },
                    );
                    self.open.remove(&re);
                }
                Request::Fork { head: start, .. } => {
                    let title = self.mark();
                    log.ok(home(), chat_body(c, &title, Some(re)));
                    log.ok(
                        home(),
                        Body::Head {
                            chat: c,
                            head: *start,
                            re: None,
                        },
                    );
                    self.open.remove(&re);
                }
                Request::Rename { title, .. } => {
                    log.ok(home(), chat_body(c, title, Some(re)));
                    self.open.remove(&re);
                }
                Request::Approve { call, allow, .. } => {
                    let gated = head == Some(*call)
                        && matches!(
                            head_node.map(|e| e.node.payload),
                            Some(Payload::ToolCall { gate: Some(_), .. })
                        );
                    if gated {
                        let payload = Payload::Approval {
                            call: *call,
                            allow: *allow,
                            sig: Some(ed25519::Signature::new([7; 64])),
                        };
                        let node = Node {
                            re: Some(re),
                            harness: Some(self.mark()),
                            ..node(self.fresh_id(), c, head, payload)
                        };
                        log.ok(home(), Body::Node(node));
                    } else {
                        let outcome = Outcome::Failed {
                            message: self.mark(),
                        };
                        log.ok(
                            home(),
                            Body::Ack {
                                re,
                                outcome,
                                cut: false,
                            },
                        );
                    }
                    self.open.remove(&re);
                }
                _ => return false,
            }
            true
        }

        fn write_user(
            &mut self,
            log: &mut Log,
            c: ChatId,
            head: Option<NodeId>,
            from: RecordRef,
            k: u8,
        ) {
            let (text, attachments, tz) = self.message(k);
            let payload = Payload::User {
                text,
                attachments,
                author: from.writer,
                from: Some(from),
                tz,
            };
            let id = self.write_node(log, c, head, payload);
            self.open.insert(from, Some(id));
        }

        fn write_node(
            &mut self,
            log: &mut Log,
            c: ChatId,
            head: Option<NodeId>,
            payload: Payload,
        ) -> NodeId {
            let id = self.fresh_id();
            let node = Node {
                harness: Some(self.mark()),
                ..node(id, c, head, payload)
            };
            log.ok(home(), Body::Node(node));
            id
        }

        /// Checks the model against what the device and home wrote.
        fn check(&self, model: &Model) {
            let honest = model
                .pending
                .values()
                .filter(|p| self.written.contains(&p.re))
                .map(|p| (p.re, p.user_node))
                .collect::<BTreeMap<_, _>>();
            assert_eq!(honest, self.open);
            for c in HONEST_CHATS.map(chat) {
                let running = self.open.keys().any(|re| {
                    let p = &model.pending[&model.requests[re].seq];
                    p.request.is_turn() && p.chat == Some(c)
                });
                assert_eq!(model.running(&c), running);
            }
        }
    }

    /// Plays `actions` on a log in which a device has added another home,
    /// and the home a routine, checking the model against the honest
    /// writers after each.
    fn play(actions: Vec<Action>) -> Log {
        let mut log = Log::new();
        log.ok(device(), home_body(other_home(), false));
        let routine = routine_of(home());
        log.ok(home(), Body::Routine { routine, re: None });
        let mut honest = Honest::default();
        for action in actions {
            match action {
                Action::Device { kind, a, b } =>
                    honest.device(&mut log, kind, a, b),
                Action::Home { choice } => honest.home(&mut log, choice),
                Action::Garbage {
                    writer,
                    mut body,
                    odds,
                } => {
                    // Some husks name where they stand.
                    if let Body::Purged { seq, .. } = &mut *body
                        && odds >= 6
                    {
                        *seq = log.records.len() as u64 + 1;
                    }
                    match odds {
                        // Withheld by the server.
                        0 => *log.counts.entry(writer).or_default() += 1,
                        // Didn't open.
                        1 => {
                            log.records.push(None);
                            let seq = log.records.len() as u64;
                            log.model.apply_unreadable(seq).unwrap();
                        }
                        // Signed by the wrong key: the cloud home's, as a
                        // host can, or the account key's for the cloud home.
                        2 => {
                            let key = match writer == home().into() {
                                true => account_key(),
                                false => home_key(home()),
                            };
                            let (_, result) = log.forge(&key, writer, *body);
                            assert_eq!(result, Err(NotApplied::Dropped));
                        }
                        _ => {
                            let _ = log.write(writer, *body);
                        }
                    }
                }
                Action::Replay { pick } => {
                    let records = log.records.iter().flatten();
                    let picked = records.cycle().nth(usize::from(pick));
                    let replay = picked.expect("The home's record").clone();
                    log.records.push(Some(replay.clone()));
                    let seq = log.records.len() as u64;
                    let result = log.model.apply(seq, replay);
                    assert!(
                        matches!(
                            result,
                            Err(NotApplied::Rejected {
                                rejection: Rejection::Replayed,
                                ..
                            } | NotApplied::Dropped)
                        ),
                        "{result:?}"
                    );
                }
            }
            honest.check(&log.model);
            for chat in log.model.chats() {
                log.model.path(&chat.id);
            }
        }
        log
    }

    /// The model of a log of `records`, read whole.
    fn read(records: &[Option<SignedRecord>]) -> Model {
        let mut model = Model::new(*account_key().public_key(), 0);
        for (seq, record) in (1..).zip(records) {
            match record {
                Some(record) => drop(model.apply(seq, record.clone())),
                None => model.apply_unreadable(seq).unwrap(),
            }
        }
        model
    }

    proptest! {
        /// Whatever the log holds, the model never panics, accepts every
        /// honest record, and agrees with the honest writers on what is
        /// open; and a reader of the whole log agrees with one that read
        /// along, writers' counts included.
        #[test]
        fn any_log_reads(
            actions in prop::collection::vec(arb_action(), 0..80),
        ) {
            let log = play(actions);
            prop_assert_eq!(view(&read(&log.records)), view(&log.model));
        }

        /// A log says the same with its devices' own signatures as without,
        /// whether they hold or not, and the same husks replace its records.
        #[test]
        fn a_devices_signature_changes_nothing(
            actions in prop::collection::vec(arb_action(), 0..80),
            holds in prop::collection::vec(any::<bool>(), 1..10),
        ) {
            let log = play(actions);
            let account_pk = *account_key().public_key();
            let key = ed25519::KeyPair::from_seed(&[0xde; 32]);
            let mut holds = holds.into_iter().cycle();
            let records = log.records.iter().map(|signed| {
                let signed = signed.as_ref()?;
                let is_husk = matches!(signed.record.body, Body::Purged { .. });
                if is_husk || !signed.is_signed_by(&account_pk) {
                    return Some(signed.clone());
                }
                let mut record = signed.record.clone();
                let from_device = if holds.next().expect("It cycles") {
                    SignedRecord::sign_from_device(&account_key(), &key, record)
                } else {
                    record.device = Some(DeviceSig::sign(&key, b"Another"));
                    SignedRecord::sign(&account_key(), record)
                };
                assert_eq!(
                    husk(&from_device, 7, [0xab; 32]),
                    husk(signed, 7, [0xab; 32]),
                );
                Some(from_device)
            });
            let with = read(&records.collect::<Vec<_>>());
            let without = read(&log.records);
            prop_assert_eq!(format!("{with:?}"), format!("{without:?}"));
        }
    }

    mod erase;
    mod memory;
    mod privacy;
}
