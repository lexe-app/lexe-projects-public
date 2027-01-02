//! A signed-in account's state: the log's [`Model`], and what the client adds
//! to it, which is this device's records not yet in the log, the turns that
//! ended early, the homes' states, and what their sessions stream. It
//! does no I/O: the client feeds it records and session messages, and renders
//! the views from it.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    mem,
    time::Duration,
};

#[cfg(feature = "tape")]
use futures_channel::mpsc::UnboundedSender;
use lexe_bot_core::{
    api::{
        self, Account as BotAccount, AlarmOutcome, Allowance, CardStatus,
        CreditEntry, CreditKind as CreditEntryKind, CreditsResponse,
        DeletedDesktop, FreeStatus, MethodPick, ModelPrice, ModelsResponse,
        NextWake, Offer, PayMethods, Payment, Period, PlanCheckoutRequest,
        PlanDue, PlanStatus, ReportRequest, SaveCardRequest, TopUpRequest,
        WalletStatus,
    },
    attach::{AttachFlow, DeviceAttach, MachineHello},
    enclave::{EnclaveCheck, PrivacyLevel},
    ghost::{self, Ghost},
    ids::{
        BlobHash, ChatId, ConnectFlowId, ConnectionId, ConnectorId, Effort,
        HomeId, ModelId, NodeId, RoutineId, WriterId,
    },
    keys::AttachSecret,
    log::{
        About, BlobRef, Body, ConnectionProvider as LogProvider, Deposit,
        EntryId, EntryOp, Home, HomeKind as LogHomeKind, Lossless,
        MAX_ATTACHMENTS, MAX_MEMORY_LEN, Memory, Mode, Node, Outcome, OwnChat,
        Payload, Record, RecordRef, Request, Routine, RoutineChat, SameChat,
        Schedule, SendMode as LogSendMode, Settings, SignedRecord,
        erase::Owed,
        model::{
            AboutEntry, Accepted, Change, Chat, Model, NotApplied,
            PendingRequest, Rejection, Skip,
            memory::{HomeMemory, MemoryEntry},
        },
    },
    mark,
    session::{
        ComputerState, ConnectionsState, DeltaField, DiskUse, Run, RunState,
        SandboxState, SeenMark, ToClient, ToHome,
    },
    share::ShareId,
    text,
    version::{self, Software},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::SysRng;
use lexe_sha256::sha256;
use serde::{Deserialize, Serialize};
use serde_json::Map;

use crate::{
    client::Effect,
    config::Pays,
    connections::{ConnectFlow, FirstChat},
    copies::Copies,
    credit,
    files::Files,
    incognito::Incognito,
    intent::{AboutField, Secret},
    keys::{Device, Keys},
    live_output::LiveOutput,
    live_view::{LiveCalls, LiveView},
    markdown::{MarkdownStream, MdBlock},
    new_chat::Replay,
    search::Search,
    secrets::SecretChanges,
    snapshot::SnapshotReview,
    update::Update,
    verification::{EnclaveCheckView, EnclaveChecks, Verification},
    view::{
        AboutView, AllowanceView, AppleOfferView, ApplePackView, AppleRenewal,
        ApprovalMode, AskedEffortView, AttachState, AttachmentView, BotView,
        BotsView, CanView, CardView, ChangeAuthor, ChangeView, ChatSummary,
        ChatView, ComebackView, ComputerView, ConnectBy, ConnectState,
        ConnectView, CreditEntryView, CreditHistoryView, CreditKind,
        CreditsChange, CreditsView, DeletionState, DeletionView, DepositView,
        DiskView, DrawnFrom, DueView, EarlierDepositView, ErrorKind, ErrorView,
        FreeView, GhostColor, GhostShape, GhostView, HaltView, HomeKind,
        HomeState, HomeUpdate, HomeView, MemoryEntryView, MemoryView,
        MethodsView, MissedView, ModelView, NextComputer, NotKeptReason,
        OfferView, PayMethod, PayWith, PaymentPurpose, PaymentState,
        PaymentView, PeriodView, PlanFailureView, PlanStanding, PlanView,
        PortalView, PrivacyEditView, PrivacyLevelView, RoutineRef, RoutineView,
        RunView, SandboxView, ScheduleView, SearchView, SendMode, SendView,
        SettingsView, SyncState, SyncView, ToolTitle, TurnOutcome, WaitingView,
        WalletKind, WalletStanding, WalletView, WhyOut,
    },
};
#[cfg(feature = "tape")]
use crate::{
    client::Tapped,
    tape::{self, Role, TapedBody},
};

mod credits_summary;
mod incognito;
mod privacy;
mod selection;
mod shares;

pub(crate) const CONFIRM_NON_TEE_SWITCH: &str =
    "Confirm this switch before choosing a model outside a TEE.";
pub(crate) const TEE_ONLY_ROUTE_REFUSAL: &str = concat!(
    "This account sends chats to TEE models only. ",
    "This chat's model or route is outside a TEE.",
);

/// A wake refused for want of credit, which stands until a read finds the
/// account may spend more than the first read after it found.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RefusedWake {
    /// No read since the refusal.
    Unread,
    /// What that read found a wake may spend ([`Credits::wake_micro`]), in
    /// USD micro-dollars.
    At(i64),
}

/// What focus, a request of the user's, or a routine does about waking a
/// cloud home.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ReadyWake {
    /// Wakes it.
    Now,
    /// Reads the credit again, then wakes it if the account may spend.
    AfterRead,
    /// Nothing, as the credit was read again for one a moment ago.
    Skip,
}

/// What a read of the credit does to the homes and to the kept credit.
#[derive(Debug, Default)]
pub struct CreditRead {
    /// The homes a wake refused for want of credit failed, which show
    /// asleep again.
    pub asleep: Vec<HomeId>,
    /// The credit, if it differs from the one shown before, for the device
    /// to keep.
    pub keep: Option<Credits>,
    /// The homes to wake now: the one focus wakes, the cloud homes a
    /// request of the user's waits on, and the cloud home a plan just paid
    /// wakes.
    pub wake: BTreeSet<HomeId>,
}

/// This device's checks of the cloud home's deposit with lexe.cloud's key
/// service.
#[derive(Default)]
pub struct DepositCheck {
    /// The time the deposits' expiry is judged by, in unix seconds, which
    /// the device moves on as it checks.
    pub now: u64,
    /// The check under way, if any.
    pub working: Option<Working>,
    /// The key host lexe.cloud offered at this device's last check, by its
    /// certificate key.
    pub offered: Option<Vec<u8>>,
    /// Why this device's last check failed.
    pub failed: Option<ErrorView>,
    /// Whether this device saw the cloud home's disk open, which it must
    /// before it deposits. `None` until a check looks, or this device sees
    /// the disk open.
    pub opened: Option<bool>,
    /// This device wakes the cloud home, or follows its start after a wake
    /// of its own, and checks the deposit once the disk opens.
    pub waking: bool,
}

impl DepositCheck {
    /// Asks for a check at `now`, in unix seconds. Returns `true` if none
    /// runs, so the caller must start one. Otherwise the check under way
    /// may have read too early, so another runs after it.
    pub fn ask(&mut self, now: u64) -> bool {
        self.now = now;
        let idle = self.working.is_none();
        self.working = Some(match idle {
            true => Working::Once,
            false => Working::Again,
        });
        idle
    }
}

/// A deposit check under way.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Working {
    /// No other check was asked for since it started.
    Once,
    /// Another was asked for since it started, and follows it.
    Again,
}

/// Where the composer's `typing`, which warms the model's cache, stands. The
/// first keystroke after each focus, send, or wake from the composer sends it
/// to the chat's home.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum TypingHint {
    /// Sent, or not armed since.
    Spent,
    /// The next keystroke's goes to its home.
    Armed,
    /// A keystroke's, for `chat`, held until cloud home `home`'s session
    /// opens.
    Held { home: HomeId, chat: ChatId },
}

/// See the [module docs](self).
pub(crate) struct AccountState {
    /// This device, which signs each record it writes.
    pub device: Device,
    /// This device's name, for the user, if the client knows it.
    pub device_name: Option<String>,
    /// Where this client's user pays, as
    /// [`Config::pays`](crate::config::Config::pays).
    pub pays: Pays,
    /// Whether the UI shows bots, as
    /// [`Config::bots`](crate::config::Config::bots).
    pub bots: bool,
    /// Whether this client shows connectors, as
    /// [`Config::shows_connectors`](crate::config::Config::shows_connectors):
    /// elsewhere an offer of one shows as any other gated call.
    pub shows_connectors: bool,
    /// Whether this client may start a cloud home without its computer, as
    /// [`Config::without_computer`](crate::config::Config::without_computer),
    /// which a wake on the free tier's day's credits needs.
    pub without_computer: bool,
    pub model: Model,
    /// This device's records the log doesn't have yet, in order of `n`.
    pub outbox: Vec<Outgoing>,
    /// The settings this device changed that no record of its holds yet
    /// ([`Self::write_settings`]).
    pub setting_changes: SettingChanges,
    /// The `n`s and sealed bytes' hashes of this device's records that the
    /// log took lately, oldest first, by which a copy of one is known.
    pub recent: VecDeque<(u64, [u8; 32])>,
    /// This device's purges let go that may land all the same, oldest
    /// first ([`Self::let_go_purge`]).
    pub let_go: Vec<LetGo>,
    /// The `n`s of this device's requests that the log took: a user node is
    /// this device's only if it names one of them.
    my_requests: BTreeSet<u64>,
    /// The approval nodes that answered this device's `approve` requests,
    /// as the model says, whatever the node itself names.
    pub my_approvals: BTreeSet<NodeId>,
    typing: TypingHint,
    /// The log's records that nobody signed, dropped or unreadable.
    pub unsigned: u64,
    /// Of those, the dropped ones that the replica had, which the model
    /// doesn't count as dropped.
    forged_before: u64,
    /// What the replica takes, in bytes.
    pub replica_bytes: u64,
    /// The chained hash through the replica's last entry, from the first,
    /// of the entries the model judged: how far this device read the log,
    /// as it tells a cloud home. Rebuilt at each unlock.
    chain: mark::Mark,
    /// How the model judged the entries the replica doesn't hold, as an
    /// append that failed leaves them out, with their hashes: read again,
    /// each must be the same.
    pub unstored: BTreeMap<u64, (Verdict, [u8; 32])>,
    /// The entries that the replica holds as husks, and that no purge it
    /// read has named yet.
    pub husks: BTreeSet<u64>,
    /// The entries that a purge named while the replica held them whole:
    /// their husks are yet to be fetched.
    pub unfetched: BTreeSet<u64>,
    /// The owed records that this release can't husk, set aside until the
    /// account is next unlocked so that the rest can be erased
    /// ([`Self::owed`]).
    pub aside: BTreeSet<u64>,
    /// The turns that ended early, by chat.
    pub turn_ends: BTreeMap<ChatId, Vec<TurnEnd>>,
    /// The chats that are never saved. They go with this state.
    pub incognito: Incognito,
    /// When each chat last changed, by its records' times.
    updated: BTreeMap<ChatId, u64>,
    /// Where each chat's records are in the log, which says whether it has
    /// a reply the user hasn't seen.
    seqs: BTreeMap<ChatId, ChatSeqs>,
    /// The items the homes stream that the log doesn't have yet, in the
    /// order they started.
    pub live: Vec<LiveItem>,
    /// What changed since the client last sent the views. A delta marks its
    /// item, which the client then renders alone, so anything else changed
    /// in the same update must mark all.
    pub changed: Changed,
    /// Each chat's run, as its home's session reports it.
    runs: BTreeMap<ChatId, RunState>,
    /// The chats that their home's open session reported running, each
    /// with the turn requests unanswered at the last such report, which the
    /// run takes. They stay taken after the run ends, until the session does.
    taken: BTreeMap<ChatId, BTreeSet<RecordRef>>,
    /// When this device last heard of each running chat's turn, by its
    /// clock, as [`Self::hear`] says: first its own send or the first sign
    /// of a run, then the end of its home's wake, and each run, item and
    /// streamed piece of the chat from its home. Kept while, and only while,
    /// the chat runs.
    heard_at: BTreeMap<ChatId, u64>,
    /// When this device first showed each home waking, by its clock: kept
    /// while, and only while, it shows waking.
    waking_since: BTreeMap<HomeId, u64>,
    /// Each thinking run's quiet, by chat, counted from its `heard_at`:
    /// kept while, and only while, its run is `Thinking`.
    quiet: BTreeMap<ChatId, Quiet>,
    /// The number of the last count of a run's quiet.
    quiet_counts: u64,
    /// Each home's state: whether its session is open, as the backend
    /// reports it, with the computer an online home's session reports.
    pub home_states: BTreeMap<HomeId, HomeState>,
    /// The homes that are online by [`Self::home_states`] but whose open
    /// session, if any, said nothing yet, each with how it showed before, as
    /// it shows until then.
    pub unheard: BTreeMap<HomeId, Option<HomeState>>,
    /// Why each home whose session is open halted, as its status says. The
    /// device knows nothing of a halt while the session is closed.
    halts: BTreeMap<HomeId, String>,
    /// The newer release of `lexebot` that each home whose session is open
    /// has ready, as its status says, and whether this device asked it to
    /// restart into it.
    pub updates: BTreeMap<HomeId, HomeUpdate>,
    /// Each cloud home's disk, as its status last said, through sleep and
    /// offline, until it starts over or gets a new computer.
    pub disks: BTreeMap<HomeId, DiskUse>,
    /// The homes asked to `start_over`, each by when it was asked, in unix
    /// milliseconds. An ask ends as its home refuses it, as its session
    /// closes after sending it, once the start's grace passes without
    /// either, or as the home shows no session coming: see
    /// [`Self::set_home_state`].
    pub starting_over: BTreeMap<HomeId, u64>,
    pub open: Option<ChatId>,
    /// Where a new chat goes, if the user chose.
    pub selected: Option<HomeId>,
    /// The search of the chats, while one is asked for.
    search: Option<Search>,
    /// How many searches began, which names the last.
    searches: u64,
    /// The account's credit and plan, once this session read them.
    pub credits: Option<Credits>,
    /// The credit as this device kept it from an earlier session, until
    /// this session's first read. It shows, but decides no wake and no
    /// payment.
    pub kept_credits: Option<Credits>,
    /// Where the mint for the free tier's pause for want of a sign-in
    /// stands, which a mint ends: see [`Self::sign_in_read`].
    sign_in_mint: SignInMint,
    /// The payment this device started, until dismissed.
    pub paying: Option<Paying>,
    /// How many payments this device started, which names the last.
    pub payments: u64,
    /// The Customer Portal's page, until dismissed.
    pub portal: Option<PortalView>,
    /// The change of the plan or of what pays that this device asked for,
    /// until the account is read after the server's answer.
    pub changing: Option<CreditsChange>,
    /// The flow this device follows that connects a wallet, until
    /// dismissed.
    pub connecting: Option<Connecting>,
    /// How many flows this device started, which names the last.
    connects: u64,
    /// The computer this device adds to the account, until cancelled.
    pub attaching: Option<Attaching>,
    /// How many computers this device began to add, which names the last.
    attaches: u64,
    /// What each home can connect, as its session last said.
    pub connectable: BTreeMap<HomeId, ConnectionsState>,
    /// What the backend connects, as the account's last read said, which a
    /// cloud home whose session isn't open can connect.
    pub cloud_connectable: Option<Vec<LogProvider>>,
    /// The flow this device runs on each home that connects the user's mail
    /// or calendar, until dismissed.
    pub connect_flows: BTreeMap<HomeId, ConnectFlow>,
    /// The connection each home disconnected last.
    pub last_disconnected: BTreeMap<HomeId, ConnectionId>,
    /// The connector each home removed last.
    pub last_removed: BTreeMap<HomeId, ConnectorId>,
    /// What this device browses on each home's computer.
    pub files: Files,
    /// The copies this device keeps of what it browsed.
    pub copies: Copies,
    /// What [`Self::files`] and [`Self::copies`] ask of the backend, which
    /// the client runs after each change.
    pub effects: Vec<Effect>,
    /// A first chat to consider after the opening's connect line connected
    /// mail.
    pub connected_mail: Option<FirstChat>,
    /// What this device's live views ask of their homes' browsers.
    pub live_calls: LiveCalls,
    /// The change this device asked of each cloud home's secrets.
    pub secret_changes: SecretChanges,
    /// The credit history read so far, while a UI has it open.
    pub credit_history: Option<CreditHistory>,
    /// A turn ended since the last sync batch, outside replay.
    pub turn_ended: bool,
    /// The homes that wrote the records the log brought since the sync last
    /// took them.
    pub homes_heard: BTreeSet<HomeId>,
    /// This device's checks of the cloud home's deposit.
    pub deposit_check: DepositCheck,
    /// This device's checks of the hosts.
    pub verification: Verification,
    /// What came of each home's alarm, as the server last said.
    pub alarms: BTreeMap<HomeId, AlarmOutcome>,
    /// Each cloud home's last desktop deleted, as the server last said.
    pub deleted_desktops: BTreeMap<HomeId, DeletedDesktop>,
    /// What a wake of each cloud home would start now, as the server last
    /// said. An absent home hasn't been listed. A listed home with no
    /// field is on a server where all cloud wakes start a computer.
    pub next_wakes: BTreeMap<HomeId, Option<NextWake>>,
    /// Each machine home's sandbox, as its `lexebot` last said.
    pub sandboxes: BTreeMap<HomeId, SandboxState>,
    /// What each machine home's checker last verified of its models'
    /// enclave, as its `lexebot` last said. The session keeps the cloud
    /// home's, in [`Self::verification`].
    pub model_checks: BTreeMap<HomeId, EnclaveCheck>,
    /// What each home's `lexebot` is, as it last said. No view shows it.
    pub lexebots: BTreeMap<HomeId, Software>,
    /// The homes whose last status said they call their models through a
    /// checker, as homes on lexe.bot's models do, which it charges for. A
    /// cloud home is charged whatever it says.
    pub charged_homes: BTreeSet<HomeId>,
    /// The homes whose last status came without `sets_effort`, kept while
    /// their session is closed.
    pub lacks_effort: BTreeSet<HomeId>,
    /// The homes whose last status advertised `select_model`.
    pub selects_model: BTreeSet<HomeId>,
    enforces_tee_only: BTreeSet<HomeId>,
    shares_files: BTreeSet<HomeId>,
    file_shares: BTreeMap<HomeId, shares::FileShare>,
    pub(crate) shares_snapshots: BTreeSet<HomeId>,
    // The fake keeps this association until the sealed record carries it.
    pub(crate) snapshot_sources: BTreeMap<ShareId, ChatId>,
    snapshot_review: Option<SnapshotReview>,
    /// The latest accepted local model choice for each chat.
    model_selections: BTreeMap<ChatId, selection::LoggedSelection>,
    /// Choices that should turn off the warning once confirmed.
    pub(crate) suppress_model_warnings: BTreeMap<ChatId, RecordRef>,
    /// The cloud homes whose last status said they started without their
    /// computer. Their models spend the other pool, as machine homes' do.
    pub homes_without_computer: BTreeSet<HomeId>,
    /// The last wake refused for want of credit, which focus doesn't repeat
    /// until the account may spend more.
    pub refused_wake: Option<RefusedWake>,
    /// When focus, a request of the user's, or a routine last had the credit
    /// read again, in unix milliseconds.
    credit_rechecked: Option<u64>,
    /// The cloud homes that the credit's read again under way wakes, if it
    /// finds the account may spend, each with whether to make it a computer.
    read_wakes: BTreeMap<HomeId, bool>,
    /// The newest turn request of the user's that each cloud home was
    /// woken for while asleep ([`Self::wake_for_turn`]).
    turn_wakes: BTreeMap<HomeId, RecordRef>,
    /// The user's stop of each chat, by the chat's newest turn request
    /// unanswered at the press, which it stops the turns through. Held
    /// until that request ends, it goes as each of the home's sessions
    /// opens, once the log has the request. A home that ignores the
    /// target can get an initial send. The outbox keeps the targets.
    pub(crate) held_stops: BTreeMap<ChatId, HeldStop>,
    /// The cancel of each flow that a session sent, by the flow, to its
    /// home, until a session of the home takes it or the home says the flow
    /// ended. In memory only, as the flows are.
    pub held_cancels: BTreeMap<ConnectFlowId, HomeId>,
    /// The machine homes being deleted, until the log and the server agree
    /// each is gone.
    pub deletions: BTreeMap<HomeId, DeletionState>,
    /// The machine homes this session deleted from the server. A listing
    /// read before a deletion may still name its home, so none is deleted
    /// again until a listing doesn't.
    pub deleted: BTreeSet<HomeId>,
    /// The models a user may choose.
    pub models: Vec<ModelView>,
    /// What lexe.bot charges for each of `models` it prices.
    pub prices: BTreeMap<ModelId, ModelPrice>,
    /// The model of `models` that a home on the free tier runs, as the
    /// server marks it, if it does.
    pub free_model: Option<ModelId>,
    /// Where the copy of the log is, as the backend reports it.
    pub sync: SyncState,
    /// Whether lexe.bot erases deletes, as the log's last read or live
    /// socket said.
    pub erases: bool,
    /// Whether lexe.bot also erases a memory's entries, as the same read or
    /// socket said.
    pub erases_entries: bool,
    /// No sync of this device has yet reached the log's end, as when the
    /// replica was empty at unlock or a first sync cut short kept it. So the
    /// model may not yet have a home's retirement or a chat's deletion.
    pub first_sync: bool,
    /// This session's sync has reached the log's end, as going live does.
    /// Until then the copy may lack a chat that another device made.
    pub caught_up: bool,
    /// The chats this device asked for since unlock, by a new chat or a
    /// fork: all that a first sync lists.
    pub made_here: BTreeSet<ChatId>,
    /// The opening that the Debug page shows again, until a new chat is
    /// sent from it.
    pub replay: Option<Replay>,
    /// The last entry of the replica before it was rebuilt, until the
    /// rebuilt one holds it: what it holds up to there was checked when it
    /// was fresh.
    pub mark: Option<Mark>,
    /// The markdown of the finished nodes the open chat last showed, each
    /// parsed once while it shows.
    pub markdown: HashMap<(NodeId, MarkdownField), Vec<MdBlock>>,
    /// The log's tool calls' titles, by whether each is done, read once
    /// while there are few enough to keep.
    pub titles: HashMap<(NodeId, bool), ToolTitle>,
    /// When this device first showed each call working, by its clock, by
    /// chat and the call's node: kept while the call is written and runs,
    /// and only while its chat runs.
    pub working_since: BTreeMap<ChatId, HashMap<String, u64>>,
    /// Updates to send once, after the next views: errors, and the text
    /// of a send the log refused.
    pub once: Vec<Update>,
    /// Where [`Client::tap`](crate::client::Client::tap) streams.
    #[cfg(feature = "tape")]
    pub tap: Option<UnboundedSender<Tapped>>,
    last_privacy_edit: Option<PrivacyEditView>,
}

/// An entry of the log, as a reader checks that the server still holds it:
/// its sequence number and time, and its hash
/// ([`erase::entry_hash`](lexe_bot_core::log::erase::entry_hash)).
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Mark {
    pub seq: u64,
    pub at: u64,
    pub hash: [u8; 32],
    /// The chained hash through it ([`mark::Mark::chain`]), if the replica
    /// that ended there read whole.
    // compat: A stamp kept before this field has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain: Option<[u8; 32]>,
}

/// Where a chat's records are in the log, by sequence number.
#[derive(Copy, Clone, Debug, Default)]
struct ChatSeqs {
    /// Its newest record.
    newest: u64,
    /// The ack that ended its last turn, if one did, but for a turn the
    /// user stopped, which brings no reply to read.
    turn_ended: Option<u64>,
}

/// A turn that ended early.
#[derive(Clone, Debug)]
pub(crate) struct TurnEnd {
    /// The turn's request.
    pub re: RecordRef,
    /// The chat's head when it ended, after which it shows.
    pub head: Option<NodeId>,
    pub outcome: TurnOutcome,
}

/// An item a home streams, until the log has it.
#[derive(Clone, Debug)]
pub(crate) struct LiveItem {
    /// The node it will be.
    pub id: NodeId,
    pub chat: ChatId,
    pub text: MarkdownStream,
    pub reasoning: MarkdownStream,
    /// A call's name, once its home sent it. An older home sends none.
    pub tool_name: String,
    pub tool_input: String,
    pub tool_output: LiveOutput,
    /// Whether its home said the log has it.
    pub finished: bool,
    /// Whether an ack lets us drop this unfinished item once the run is idle.
    pub answered: bool,
    /// When its run went idle without the log having it, in unix
    /// milliseconds: it goes [`AccountState::LIVE_GRACE_MS`] later.
    pub idle_since: Option<u64>,
    /// The last record this device had read when the item began. A home
    /// may stream a turn's reply before it writes the turn's messages, which
    /// the log had by then.
    pub after: u64,
    /// Each of [`LiveItem::STREAMED`] as the views last showed it.
    shown: [Shown; 3],
}

impl LiveItem {
    /// The fields that stream text, in the order of `shown`.
    const STREAMED: [DeltaField; 3] = [
        DeltaField::Reasoning,
        DeltaField::Text,
        DeltaField::ToolInput,
    ];
    /// Bounds the length in bytes of a field that renders every piece.
    pub const EVERY_PIECE_LEN: usize = 16 * 1024;
    /// Bounds a burst's renders to cost about this many times its length.
    pub const GROWTH: usize = 64;
    /// [`Self::render_wait_ms`] at [`Self::EVERY_PIECE_LEN`].
    pub const RENDER_WAIT_MS: u64 = 32;
    /// Bounds how long any field shows behind while it streams, in ms.
    pub const MAX_RENDER_WAIT_MS: u64 = 250;

    /// Whether it is a call being written: it has a name or some input.
    pub fn is_call(&self) -> bool {
        !self.tool_name.is_empty() || !self.tool_input.is_empty()
    }

    /// Whether a piece just taken of `field` renders at `now`. Rendering a
    /// piece parses its field's open block and copies the field whole, so
    /// every piece renders only up to [`Self::EVERY_PIECE_LEN`]. Past it, one
    /// renders once the field grew by 1/[`Self::GROWTH`] of its length since
    /// it last rendered, or [`Self::render_wait_ms`] after that render. A
    /// piece of a field that doesn't stream text always renders.
    pub fn renders(&self, field: DeltaField, now: u64) -> bool {
        let Some(i) = Self::shown_index(field) else {
            return true;
        };
        let (len, shown) = (self.len(field), self.shown[i]);
        len <= Self::EVERY_PIECE_LEN
            || len.saturating_sub(shown.len) >= len / Self::GROWTH
            || now >= shown.at + Self::render_wait_ms(len)
    }

    /// How long a field of `len` bytes past [`Self::EVERY_PIECE_LEN`] waits
    /// after a render to render again: in proportion to its length, so that
    /// about as many bytes render each second at any length, up to
    /// [`Self::MAX_RENDER_WAIT_MS`].
    pub fn render_wait_ms(len: usize) -> u64 {
        let every = Self::EVERY_PIECE_LEN as u64;
        let wait = Self::RENDER_WAIT_MS * len as u64 / every;
        wait.min(Self::MAX_RENDER_WAIT_MS)
    }

    /// Parses `field` for a render of it at `now`, and notes it shown then.
    pub fn render(&mut self, field: DeltaField, now: u64) {
        match field {
            DeltaField::Reasoning => self.reasoning.settle(),
            DeltaField::Text => self.text.settle(),
            _ => (),
        }
        if let Some(i) = Self::shown_index(field) {
            let len = self.len(field);
            self.shown[i] = Shown { len, at: now };
        }
    }

    /// Parses what each field shows, for a render of the whole chat.
    pub fn settle(&mut self) {
        self.reasoning.settle();
        self.text.settle();
    }

    /// Notes each field shown at `now`, by a render of the whole chat.
    pub fn shown_whole(&mut self, now: u64) {
        for field in Self::STREAMED {
            self.render(field, now);
        }
    }

    /// Whether a field has pieces that the views don't show.
    #[cfg(test)]
    pub fn behind(&self) -> bool {
        Self::STREAMED
            .into_iter()
            .zip(self.shown)
            .any(|(field, shown)| self.len(field) != shown.len)
    }

    /// Where `field` is in `shown`, if it streams text.
    fn shown_index(field: DeltaField) -> Option<usize> {
        Self::STREAMED.iter().position(|f| *f == field)
    }

    /// How long `field` is so far, in bytes.
    fn len(&self, field: DeltaField) -> usize {
        match field {
            DeltaField::Reasoning => self.reasoning.text().len(),
            DeltaField::Text => self.text.text().len(),
            DeltaField::ToolInput => self.tool_input.len(),
            _ => 0,
        }
    }
}

/// A field of a live item as the views last showed it.
#[derive(Copy, Clone, Debug, Default)]
struct Shown {
    /// Its length then, in bytes.
    len: usize,
    /// When, in unix milliseconds.
    at: u64,
}

/// What changed in an [`AccountState`] since the client last sent the views.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Changed {
    /// Nothing marked.
    Unmarked,
    /// A delta extended `field` of live item `item`, and nothing else
    /// changed.
    Live { item: NodeId, field: DeltaField },
    /// A delta that changed no live item came, and nothing else changed.
    Dropped,
    /// A message about a chat not open came, which may change any view but
    /// the open chat's blocks, and nothing else changed.
    Elsewhere,
    /// Anything may have changed.
    All,
}

/// A thinking run's quiet: how long its home has said nothing of its chat,
/// since [`AccountState::heard_at`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Quiet {
    /// Count `count`'s task waits it out.
    Counting { count: u64 },
    /// It lasted [`AccountState::MODEL_QUIET_MS`], which the chat shows
    /// until the run is heard of again.
    Shown,
}

/// What the replica keeps of a record, by the model's verdict.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Verdict {
    /// Accepted, or rejected but counted for its writer: its writer signed
    /// it, so it is kept whole.
    Signed,
    /// Rejected without counting, as a replay, which the server can make of
    /// a record without end: only its hash is kept.
    Uncounted,
    /// Not signed by its writer: only its hash is kept.
    Dropped,
    /// Didn't open: only its hash is kept.
    Unreadable,
}

/// A record of this device's that the log doesn't have yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Outgoing {
    pub record: Record,
    /// Sealed once, so that every append of it sends the same bytes.
    #[serde(with = "lexe_serde::base64_or_bytes")]
    pub sealed: Vec<u8>,
    /// Stored on the device, so that it may be sent.
    #[serde(skip)]
    pub kept: bool,
}

impl Outgoing {
    /// Whether it is a purge that names anything, which goes by itself.
    pub fn purges(&self) -> bool {
        matches!(
            &self.record.body,
            Body::Purge { seqs, blobs } if !seqs.is_empty() || !blobs.is_empty()
        )
    }
}

/// A setting that this device changed: one field of the `settings` record,
/// as an intent sets it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SettingChange {
    Model(Option<ModelId>),
    ModelFixed(bool),
    Effort(Option<Effort>),
    EffortFixed(bool),
    /// The effort picked for a new chat, which is the settings' only while
    /// `effort_fixed` is unset where the pick is applied.
    PickedEffort(Option<Effort>),
    Mode(Mode),
    Send(LogSendMode),
    Memory(bool),
}

impl SettingChange {
    /// Sets its field of `settings`. A mode stays as it is there if it
    /// shows as the one set does ([`helpers::rewritten`]).
    fn apply(&self, settings: &mut Settings) {
        match self {
            Self::Model(model) => settings.model = model.clone(),
            Self::ModelFixed(fixed) => settings.model_fixed = *fixed,
            Self::Effort(effort) => settings.effort = effort.clone(),
            Self::EffortFixed(fixed) => settings.effort_fixed = *fixed,
            Self::PickedEffort(_) if settings.effort_fixed => (),
            Self::PickedEffort(effort) => settings.effort = effort.clone(),
            Self::Mode(mode) => {
                let show = helpers::approval_mode;
                settings.mode = helpers::rewritten(&settings.mode, *mode, show);
            }
            Self::Send(send) => {
                let show = helpers::send_mode;
                settings.send = helpers::rewritten(&settings.send, *send, show);
            }
            Self::Memory(memory) => settings.memory = *memory,
        }
    }
}

/// The settings this device changed, which its sync writes as one
/// `settings` record straight after a read of the log
/// ([`AccountState::write_settings`]): in the order made, but that a change
/// which follows one of the same field takes its place.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct SettingChanges {
    pub changes: Vec<SettingChange>,
    /// Stored on the device, as the outbox is.
    pub kept: bool,
}

/// A Stop held until its named request ends.
#[derive(Copy, Clone)]
pub(crate) struct HeldStop {
    /// The exact turn request to stop.
    pub turn: RecordRef,
    /// Whether this Stop can go to a home that ignores the turn name.
    /// Cleared after any send and when restored from the outbox.
    pub may_send_unscoped: bool,
}

/// A purge of this device's that it let go, but that a send of it may yet
/// land: its `n`, its sealed bytes' hash, and the replica's last entry when
/// it was let go. Each send of it went `after` that entry or an earlier
/// one, and a purge lands, if at all, as the entry after the one it went
/// `after`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct LetGo {
    pub n: u64,
    pub hash: [u8; 32],
    pub after: u64,
}

/// Whether the user waits for its home to answer `request`: one that starts
/// or joins a turn, or answers an approval.
fn awaits_answer(request: &Request) -> bool {
    request.is_turn() || matches!(request, Request::Approve { .. })
}

/// The text and files of a send in `body`, for the composer it came from: a
/// Continue came from none.
fn unsent(body: Body) -> Option<Update> {
    let Body::Request { chat, request, .. } = body else {
        return None;
    };
    let (chat, text, attachments) = match request {
        Request::Send {
            continues: true, ..
        } => return None,
        Request::Send {
            text, attachments, ..
        } => (chat.map(|c| c.to_string()), text, attachments),
        Request::NewChat {
            text, attachments, ..
        } => (None, text, attachments),
        _ => return None,
    };
    let attachments = attachments.iter().map(AttachmentView::of).collect();
    Some(Update::Unsent {
        chat,
        text,
        attachments,
    })
}

/// What a record of this device's does, for an error about it: a message
/// by its start, or else its kind.
pub(crate) fn describe(body: &Body) -> String {
    let what = match body {
        Body::Request { request, .. } => match request {
            Request::Send {
                continues: true, ..
            } => "the continuation",
            Request::NewChat {
                text, attachments, ..
            }
            | Request::Send {
                text, attachments, ..
            }
            | Request::Edit {
                text, attachments, ..
            } => {
                let title = helpers::pending_title(
                    text,
                    helpers::first_name(attachments),
                );
                return format!("“{title}”");
            }
            Request::SetHead { .. } => "going back",
            Request::Regenerate { .. } => "the new answer",
            Request::Fork { .. } => "the new chat",
            Request::Rename { .. } => "the new title",
            Request::SetModel { .. } => "the chat's model",
            Request::SetEffort { .. } => "the chat's effort",
            Request::Approve { .. } => "the approval",
            Request::Routine(_) => "the routine",
            Request::RunRoutine { .. } => "the routine's run",
            Request::Disconnect { .. } => "the disconnection",
            Request::RemoveConnector { .. } => "the connector's removal",
            Request::SetBot { .. } => "the bot",
            Request::SelectModel { .. }
            | Request::StopShare { .. }
            | Request::Unknown => "the request",
        },
        Body::Delete { .. } => "the deletion",
        Body::Settings(_) => "the settings",
        Body::Privacy(_) => "the privacy change",
        Body::About(_) => "your name and time zone",
        Body::Home(_) => "the home",
        _ => "the change",
    };
    what.to_owned()
}

/// A request not yet answered.
pub(crate) struct Unanswered<'a> {
    pub re: RecordRef,
    pub home: HomeId,
    /// The chat it is about, or that it creates.
    pub chat: Option<ChatId>,
    pub request: &'a Request,
    /// When its writer wrote it, as its record says, whether the log has
    /// it yet or only this device's outbox.
    pub at: u64,
    /// Its sequence number, once the log has it.
    pub seq: Option<u64>,
    /// For a turn's request, the user node that names it, once written.
    pub user_node: Option<NodeId>,
}

/// A `set_bot` not yet answered, and what it asks for.
struct AskedBot<'a> {
    /// When its writer wrote it.
    at: u64,
    name: Option<&'a str>,
    ghost: Option<&'a Ghost>,
    pin: Option<bool>,
}

/// Which of a node's texts is markdown.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) enum MarkdownField {
    /// A person's message, whose emphasis and quotes alone are.
    Message,
    Text,
    Reasoning,
}

impl AccountState {
    /// How many of this device's records [`Self::recent`] keeps.
    const RECENT: usize = 64;
    /// How many purges [`Self::let_go`] keeps. One at most may land in
    /// practice: a purge is planned only once the outbox is empty, by when
    /// the one let go before it can't.
    const MAX_LET_GO: usize = 8;
    /// The most titles [`Self::titles`] keeps: a full cache starts over, as
    /// a title is cheap to read again.
    pub(crate) const MAX_TITLES: usize = 4_096;
    /// How long what was streamed stays, once its run ended, for its node
    /// to arrive from the log, as a home finished it, or for the log to
    /// answer its chat. What the log never brings, a forged or withheld
    /// node, goes then.
    pub const LIVE_GRACE_MS: u64 = 10_000;
    /// How long a thinking run's home may say nothing of its chat, in
    /// milliseconds, before the chat shows `model_quiet`.
    pub const MODEL_QUIET_MS: u64 = 20_000;
    /// How long after this device last heard of a turn it may hear of it
    /// again: a stream sends many pieces a second, and each changes the
    /// chat's view.
    pub const HEARD_STEP_MS: u64 = 1_000;
    /// The longest text a person may send, new or as an edit, in UTF-16
    /// code units: what the UIs' strings count as their length, so that
    /// the composers, each with a copy of it, tell a paste past it without
    /// counting. A longer text goes as a file.
    pub const MAX_MESSAGE_UNITS: usize = 100_000;
    /// The least time between two reads of the credit that focus, an
    /// answer or a routine asks for, in milliseconds. The homes' poll reads
    /// it every 30 s besides.
    const CREDIT_RECHECK_MS: u64 = 10_000;

    /// The state of an account on device `device`, whose log `model` reads.
    pub fn new(device: Device, model: Model) -> Self {
        Self {
            device,
            device_name: None,
            pays: Pays::Here,
            bots: false,
            shows_connectors: false,
            without_computer: false,
            model,
            outbox: Vec::new(),
            setting_changes: SettingChanges::default(),
            recent: VecDeque::new(),
            let_go: Vec::new(),
            my_requests: BTreeSet::new(),
            my_approvals: BTreeSet::new(),
            typing: TypingHint::Spent,
            unsigned: 0,
            forged_before: 0,
            replica_bytes: 0,
            chain: mark::Mark {
                seq: 0,
                hash: mark::Mark::START,
            },
            unstored: BTreeMap::new(),
            husks: BTreeSet::new(),
            unfetched: BTreeSet::new(),
            aside: BTreeSet::new(),
            turn_ends: BTreeMap::new(),
            incognito: Incognito::default(),
            updated: BTreeMap::new(),
            seqs: BTreeMap::new(),
            live: Vec::new(),
            changed: Changed::All,
            runs: BTreeMap::new(),
            taken: BTreeMap::new(),
            heard_at: BTreeMap::new(),
            waking_since: BTreeMap::new(),
            quiet: BTreeMap::new(),
            quiet_counts: 0,
            home_states: BTreeMap::new(),
            unheard: BTreeMap::new(),
            halts: BTreeMap::new(),
            updates: BTreeMap::new(),
            disks: BTreeMap::new(),
            starting_over: BTreeMap::new(),
            open: None,
            selected: None,
            search: None,
            searches: 0,
            credits: None,
            kept_credits: None,
            sign_in_mint: SignInMint::Idle,
            paying: None,
            payments: 0,
            portal: None,
            changing: None,
            connecting: None,
            connects: 0,
            attaching: None,
            attaches: 0,
            connectable: BTreeMap::new(),
            cloud_connectable: None,
            connect_flows: BTreeMap::new(),
            last_disconnected: BTreeMap::new(),
            last_removed: BTreeMap::new(),
            files: Files::default(),
            copies: Copies::default(),
            effects: Vec::new(),
            connected_mail: None,
            live_calls: LiveCalls::default(),
            secret_changes: SecretChanges::default(),
            credit_history: None,
            turn_ended: false,
            homes_heard: BTreeSet::new(),
            deposit_check: DepositCheck::default(),
            verification: Verification::default(),
            alarms: BTreeMap::new(),
            deleted_desktops: BTreeMap::new(),
            next_wakes: BTreeMap::new(),
            refused_wake: None,
            credit_rechecked: None,
            read_wakes: BTreeMap::new(),
            turn_wakes: BTreeMap::new(),
            held_stops: BTreeMap::new(),
            held_cancels: BTreeMap::new(),
            sandboxes: BTreeMap::new(),
            model_checks: BTreeMap::new(),
            lexebots: BTreeMap::new(),
            charged_homes: BTreeSet::new(),
            lacks_effort: BTreeSet::new(),
            selects_model: BTreeSet::new(),
            enforces_tee_only: BTreeSet::new(),
            shares_files: BTreeSet::new(),
            file_shares: BTreeMap::new(),
            shares_snapshots: BTreeSet::new(),
            snapshot_sources: BTreeMap::new(),
            snapshot_review: None,
            model_selections: BTreeMap::new(),
            suppress_model_warnings: BTreeMap::new(),
            homes_without_computer: BTreeSet::new(),
            deletions: BTreeMap::new(),
            deleted: BTreeSet::new(),
            models: Vec::new(),
            prices: BTreeMap::new(),
            free_model: None,
            sync: SyncState::Connecting,
            erases: false,
            erases_entries: false,
            first_sync: false,
            caught_up: false,
            made_here: BTreeSet::new(),
            replay: None,
            mark: None,
            markdown: HashMap::new(),
            titles: HashMap::new(),
            working_since: BTreeMap::new(),
            once: Vec::new(),
            #[cfg(feature = "tape")]
            tap: None,
            last_privacy_edit: None,
        }
    }

    // --- Inputs --- //

    /// Applies the log's record at `seq`, if the model accepts it: `signed`
    /// as it opened, or `None` if it didn't, and `hash`, if known, the
    /// entry's hash
    /// ([`erase::entry_hash`](lexe_bot_core::log::erase::entry_hash)), by
    /// which this device knows its own, erased or not.
    /// `fresh` for a record the server just sent, not one the replica had,
    /// which was checked when it was fresh. An error if the record shows
    /// that this device's records aren't as it wrote them, so that the log
    /// is to be refused.
    pub fn apply(
        &mut self,
        seq: u64,
        signed: Option<SignedRecord>,
        hash: Option<[u8; 32]>,
        fresh: bool,
    ) -> Result<Verdict, ErrorView> {
        let Some(signed) = signed else {
            self.apply_unsigned(seq, false);
            return Ok(Verdict::Unreadable);
        };
        // A rejected record changes nothing but its writer's count, unless
        // it repeats or overflows the count, and the model keeps why. A
        // dropped one is nobody's, so it changes nothing.
        let (re, rejection) = match self.model.apply(seq, signed) {
            Ok(accepted) => {
                let re = accepted.record.as_ref();
                self.accepted(seq, accepted);
                (re, None)
            }
            Err(NotApplied::Rejected { re, rejection }) =>
                (re, Some(rejection)),
            Err(NotApplied::Dropped) => {
                self.unsigned += 1;
                return Ok(Verdict::Dropped);
            }
            Err(NotApplied::OutOfOrder) => return Ok(Verdict::Signed),
        };
        if re.writer == self.device.writer {
            self.logged(re, hash, rejection, fresh)?;
        }
        self.let_go_stops();
        match rejection {
            Some(Rejection::Replayed | Rejection::Overflow) =>
                Ok(Verdict::Uncounted),
            _ => Ok(Verdict::Signed),
        }
    }

    /// Applies a record its writer signed that the model rejected without
    /// counting it, which the replica keeps only the hash of. Noted as
    /// unreadable, it counts nothing, as it didn't when it was fresh.
    pub fn apply_uncounted(&mut self, seq: u64) {
        let _ = self.model.apply_unreadable(seq);
    }

    /// Applies a record that nobody signed, which the replica keeps only the
    /// hash of: `dropped` for a signature not its writer's, which the model
    /// can't check again, so it reads it as unreadable.
    pub fn apply_unsigned(&mut self, seq: u64, dropped: bool) {
        let _ = self.model.apply_unreadable(seq);
        self.unsigned += 1;
        self.forged_before += u64::from(dropped);
    }

    /// Sets the models a user may choose, as the server lists them, with
    /// their prices.
    pub(crate) fn set_models(&mut self, response: ModelsResponse) {
        let prices = response.models.iter().filter_map(|model| {
            let price = model.price.clone()?;
            Some((model.id.clone(), price))
        });
        self.prices = prices.collect();
        let free = response.models.iter().find(|model| model.free);
        self.free_model = free.map(|model| model.id.clone());
        self.models = ModelView::list(response);
    }

    /// Sets where the copy of the log is. Going live opens a computer's
    /// link held until then. The first time, it also ends the first sync and
    /// lists every chat, so a search under way runs again. The tasks this
    /// returns do both.
    pub fn set_sync(&mut self, sync: SyncState) -> Vec<Effect> {
        let live = sync == SyncState::Live;
        let first_ended = self.first_sync && live;
        self.sync = sync;
        self.caught_up |= live;
        let mut effects = Vec::new();
        if live {
            self.refresh_after_sync();
            effects.extend(self.open_held_link());
        }
        if first_ended {
            self.first_sync = false;
            let query = self.search.as_ref().map(|s| s.query().to_owned());
            effects.extend(query.and_then(|query| self.search(query)));
        }
        effects
    }

    /// What follows from a record the model accepted, at `seq`.
    fn accepted(&mut self, seq: u64, accepted: Accepted) {
        let Accepted { record, answered } = accepted;
        self.note_model_selection(seq, &record, answered.as_ref());
        self.note_privacy_edit(seq, &record);
        let home = HomeId::from_array(record.writer.to_array());
        if self.model.home(&home).is_some() {
            self.homes_heard.insert(home);
        }
        let device = self.device.writer;
        let mine = |answered: &PendingRequest| answered.re.writer == device;
        match &record.body {
            Body::Request { .. } if record.writer == device => {
                self.my_requests.insert(record.n);
            }
            Body::Node(node)
                if matches!(node.payload, Payload::Approval { .. })
                    && answered.as_ref().is_some_and(mine) =>
            {
                self.my_approvals.insert(node.id);
            }
            Body::Connection { connection, .. }
                if connection.state.is_disconnected() =>
            {
                self.last_disconnected
                    .insert(connection.home, connection.id);
            }
            Body::Connector { connector, .. }
                if connector.state.is_removed() =>
            {
                self.last_removed.insert(connector.home, connector.id);
            }
            Body::Delete { chat } => self.forget_chat(*chat),
            Body::Purge { seqs, .. } => {
                let named =
                    seqs.iter().flat_map(|&(first, n)| first..first + n);
                for seq in named {
                    if !self.husks.remove(&seq) {
                        self.unfetched.insert(seq);
                    }
                }
            }
            _ => (),
        }
        if let Some(chat) = helpers::record_chat(&record.body) {
            let updated = self.updated.entry(chat).or_default();
            *updated = (*updated).max(record.at);
        }
        // An ack is of its request's chat, and ends a turn if it answers one.
        let acked = match &record.body {
            Body::Ack { .. } => answered.as_ref(),
            _ => None,
        };
        let stopped = matches!(
            record.body,
            Body::Ack {
                outcome: Outcome::Stopped,
                ..
            }
        );
        let chat = helpers::record_chat(&record.body)
            .or_else(|| acked.and_then(|answered| answered.chat));
        #[cfg(feature = "tape")]
        if !acked.is_some_and(|asked| {
            matches!(asked.request, Request::StopShare { .. })
        }) {
            self.tap_record(&record, chat);
        }
        if let Some(chat) = chat {
            let seqs = self.seqs.entry(chat).or_default();
            seqs.newest = seq;
            if acked.is_some_and(|answered| answered.request.is_turn())
                && !stopped
            {
                seqs.turn_ended = Some(seq);
            }
        }
        if let (Body::Ack { outcome, cut, .. }, Some(answered)) =
            (&record.body, answered)
        {
            self.turn_ended |= self.sync == SyncState::Live
                && (answered.request.is_turn()
                    || matches!(outcome, Outcome::NoCredit));
            if let Some(chat) = answered.chat
                && answered.request.is_turn()
            {
                // A stopped turn can have written the page too.
                self.page_turn_ended(answered.home, chat);
                self.answer_live(chat, &answered, outcome);
            }
            self.note_ack(answered, outcome, *cut);
        }
        if let Body::Node(node) = &record.body {
            self.live.retain(|live| live.id != node.id);
        }
    }

    /// Sends the tap `record`, of `chat`, if a tape holds it.
    #[cfg(feature = "tape")]
    fn tap_record(&self, record: &Record, chat: Option<ChatId>) {
        let Some(tap) = &self.tap else { return };
        if !tape::Record::takes_body(&record.body) {
            return;
        }
        let home = HomeId::from_array(record.writer.to_array());
        let role = match self.model.home(&home).is_some() {
            true => Role::Home,
            false => Role::Device,
        };
        let record = TapedBody {
            role,
            id: record.as_ref(),
            body: record.body.clone(),
        };
        let _ = tap.unbounded_send(Tapped::Record { chat, record });
    }

    /// Sends the tap `message`, if a tape holds it.
    #[cfg(feature = "tape")]
    fn tap_message(&self, message: &ToClient) {
        let Some(tap) = &self.tap else { return };
        if tape::Record::takes_message(message) {
            let _ = tap.unbounded_send(Tapped::Message(message.clone()));
        }
    }

    /// Takes this device's record `re` out of the outbox, as the log has it:
    /// it must be the outbox's next, by its `n` and the `hash` of its sealed
    /// bytes. A rejected one shows an error that names it, unless it only
    /// entered a line of a memory. A copy of one the log took lately, as a
    /// retried append makes, changes nothing, and nor does one the replica
    /// had from before the outbox's first, which was checked when it was
    /// fresh. A purge let go that lands all the same is
    /// taken as landed, in place of the one that names nothing under its
    /// `n`. Anything else means the server reordered or withheld this
    /// device's records, or another writer shares its id.
    fn logged(
        &mut self,
        re: RecordRef,
        hash: Option<[u8; 32]>,
        rejection: Option<Rejection>,
        fresh: bool,
    ) -> Result<(), ErrorView> {
        let same = |mine: &Outgoing| {
            let sealed = sha256::digest(&mine.sealed).to_array();
            mine.record.n == re.n && hash.is_none_or(|hash| hash == sealed)
        };
        if self.outbox.first().is_some_and(same) {
            let mine = self.outbox.remove(0);
            if let Some(hash) = hash {
                self.note_recent(re.n, hash);
            }
            // A stop held for the request may go, now that the log has it.
            if let Body::Request {
                home,
                chat,
                request,
                ..
            } = &mine.record.body
                && let Some(chat) = chat.or(request.creates())
                && self.held_stop(&chat) == Some(re)
            {
                self.effects.push(Effect::Stop { home: *home, chat });
            }
            // An `add` that enters a line, for a note's change or removal,
            // says nothing of its own. The home may have entered the line
            // first, and then the record that the `add` was for holds;
            // where it doesn't, its own rejection tells the user.
            let entering = matches!(
                &mine.record.body,
                Body::MemoryEntry {
                    op: EntryOp::Add { of: Some(_), .. },
                    ..
                }
            );
            if let Some(rejection) = rejection
                && !entering
            {
                let what = describe(&mine.record.body);
                let message =
                    format!("lexe.bot's server refused {what}. {rejection}");
                let error = ErrorView::new(ErrorKind::Other, message);
                self.once.extend(unsent(mine.record.body));
                self.once.push(Update::Error { error });
            }
            return Ok(());
        }
        // The purge that names nothing in its place goes no more, and is a
        // copy should it land too.
        if let Some(hash) = hash
            && let Some(i) = self
                .let_go
                .iter()
                .position(|go| go.n == re.n && go.hash == hash)
        {
            self.let_go.remove(i);
            let first = self.outbox.first();
            if first.is_some_and(|first| first.record.n == re.n) {
                let replaced = self.outbox.remove(0);
                let sealed = sha256::digest(&replaced.sealed).to_array();
                self.note_recent(re.n, sealed);
            }
            self.note_recent(re.n, hash);
            return Ok(());
        }
        let copy = hash.is_some_and(|hash| self.recent.contains(&(re.n, hash)));
        let earlier = !fresh
            && self
                .outbox
                .first()
                .is_none_or(|first| re.n < first.record.n);
        if copy || earlier {
            return Ok(());
        }
        let message = "This device's changes reached lexe.bot's server out \
                       of order, or another device uses this device's ID";
        Err(ErrorView::new(ErrorKind::Other, message))
    }

    /// Notes that the log took this device's record `n`, of sealed bytes
    /// whose hash is `hash`.
    fn note_recent(&mut self, n: u64, hash: [u8; 32]) {
        if self.recent.len() == Self::RECENT {
            self.recent.pop_front();
        }
        self.recent.push_back((n, hash));
    }

    /// Forgets the purges let go that can't land any more, as the replica
    /// holds every entry up to `replica`.
    pub fn settle_let_go(&mut self, replica: u64) {
        self.let_go.retain(|go| go.after >= replica);
    }

    /// Chains `hash`, the hash of the log's entry at `seq`
    /// ([`erase::entry_hash`](lexe_bot_core::log::erase::entry_hash)), onto
    /// how far this device read the log, if it is the next entry: one read
    /// again, as one a client before this one appended to the replica,
    /// counts once.
    pub fn chain_on(&mut self, seq: u64, hash: &[u8; 32]) {
        if seq == self.chain.seq + 1 {
            let hash = mark::Mark::chain(&self.chain.hash, hash);
            self.chain = mark::Mark { seq, hash };
        }
    }

    /// How far this device read the log, as it tells a cloud home
    /// ([`ToHome::Seen`]): through the replica's last entry, or, while a
    /// rebuilt replica is short of the old one's, through the old one's;
    /// `None` before it read any of it.
    pub fn seen(&self) -> Option<SeenMark> {
        let epoch = self.model.epoch()?;
        let mark::Mark { seq, hash } = self.old_chain().unwrap_or(self.chain);
        (seq > 0).then_some(SeenMark { epoch, seq, hash })
    }

    /// Whether `hash`, the hash of the log's entry at `seq`, takes a
    /// rebuilt replica to the old one's last entry with another chain than
    /// the old one had there: the server changed an entry before it.
    pub fn rebuilt_differs(&self, seq: u64, hash: &[u8; 32]) -> bool {
        self.old_chain().is_some_and(|old| {
            seq == old.seq
                && seq == self.chain.seq + 1
                && mark::Mark::chain(&self.chain.hash, hash) != old.hash
        })
    }

    /// The replica's chain through its last entry before it was rebuilt,
    /// until the rebuilt one reaches it, if that one read whole.
    fn old_chain(&self) -> Option<mark::Mark> {
        let mark = self.mark?;
        Some(mark::Mark {
            seq: mark.seq,
            hash: mark.chain?,
        })
    }

    /// Notes a turn that ended early, `cut` off or with no answer, or a
    /// request of this device's that was refused, from the ack that answered
    /// it.
    fn note_ack(
        &mut self,
        answered: PendingRequest,
        outcome: &Outcome,
        cut: bool,
    ) {
        let PendingRequest {
            re, chat, request, ..
        } = answered;
        let head = chat.and_then(|c| self.model.chat(&c)).map(|c| c.head);
        let outcome = match outcome {
            // Whatever its outcome: a failure's "Try again" would start over
            // without the thinking that the next message gives back.
            _ if cut && request.is_turn() => TurnOutcome::Cut,
            Outcome::Stopped => TurnOutcome::Stopped,
            Outcome::Failed { message } => TurnOutcome::Failed {
                message: message.clone(),
            },
            Outcome::NoCredit => {
                // The log names no credit pool. During replay the current
                // plan and home status can't tell us which pool ran out.
                let home = Some(answered.home);
                let message = if self.caught_up && self.turn_spent_day(home) {
                    Self::FREE_INTERRUPTION
                } else {
                    "Credits ran out before this reply was done."
                };
                TurnOutcome::NoCredit {
                    message: message.to_owned(),
                }
            }
            Outcome::Steps { steps } => TurnOutcome::Steps { steps: *steps },
            // The ack sees only the turn's last node; the renderer judges the
            // rest of the turn.
            Outcome::Done
                if request.is_turn()
                    && head
                        .flatten()
                        .is_some_and(|h| self.answers_nothing(h)) =>
                TurnOutcome::NoAnswer,
            Outcome::Done | Outcome::Unknown => return,
        };
        match (request.is_turn(), chat, head) {
            (true, Some(chat), Some(head)) => self
                .turn_ends
                .entry(chat)
                .or_default()
                .push(TurnEnd { re, head, outcome }),
            _ if re.writer == self.device.writer => {
                let error = match outcome {
                    TurnOutcome::Failed { message } =>
                        helpers::request_failed(&request, &message),
                    TurnOutcome::NoCredit { .. } => self.no_credit(),
                    TurnOutcome::Stopped | TurnOutcome::Steps { .. } =>
                        helpers::request_failed(&request, "Try again."),
                    // Only a turn's, noted above.
                    TurnOutcome::NoAnswer | TurnOutcome::Cut => return,
                };
                self.once.push(Update::Error { error });
            }
            _ => (),
        }
    }

    /// Whether node `id`, as a done turn's last, answers nothing: it is the
    /// turn's message, or a reply with no text, whatever thought it has.
    fn answers_nothing(&self, id: NodeId) -> bool {
        let Some(entry) = self.model.node(&id) else {
            return false;
        };
        Self::says_nothing(&entry.node)
    }

    /// Whether `node` is a message, or a reply with no text.
    fn says_nothing(node: &Node) -> bool {
        match &node.payload {
            Payload::User { .. } => true,
            Payload::Assistant { text, .. } => text.is_empty(),
            _ => false,
        }
    }

    /// Takes a message from `home`'s session, at `now` in unix milliseconds,
    /// returning the tasks of the counts of quiet it begins, and of what its
    /// incognito chats have for it. A session speaks only for the chats whose
    /// home, by the log, is its own, and what it streams stays streaming until
    /// the log has it.
    pub fn on_message(
        &mut self,
        home: HomeId,
        message: ToClient,
        now: u64,
    ) -> Vec<Effect> {
        #[cfg(feature = "tape")]
        self.tap_message(&message);
        let heard = match &message {
            ToClient::Run(Run { chat, .. })
            | ToClient::Delta { chat, .. }
            | ToClient::Item { chat, .. } => Some(*chat),
            _ => None,
        };
        let status = matches!(message, ToClient::Status { .. });
        let runs = status.then(|| self.runs.clone());
        let unheard = self.unheard.remove(&home).is_some();
        let changed = self.take_message(home, message, now);

        let ours =
            |state: &Self, chat: &ChatId| state.chat_home(chat) == Some(home);
        // The turns that the message tells of: its chat's, or each that a
        // status changes the run of.
        let told = match runs {
            Some(runs) => runs
                .keys()
                .chain(self.runs.keys())
                .copied()
                .filter(|chat| runs.get(chat) != self.runs.get(chat))
                .filter(|chat| ours(self, chat))
                .collect::<BTreeSet<_>>(),
            None => heard.filter(|chat| ours(self, chat)).into_iter().collect(),
        };
        for chat in told {
            self.hear(chat, now);
        }
        let mut counts = if let Some(chat) =
            heard.filter(|chat| ours(self, chat))
        {
            // A run, an item or a delta is a sign of life of its chat's run.
            self.count_quiet(chat, now, true).into_iter().collect()
        } else if status {
            // A status may begin or end any run of its home.
            let chats = self
                .quiet
                .keys()
                .chain(self.runs.keys())
                .filter(|chat| ours(self, chat))
                .copied()
                .collect::<BTreeSet<_>>();
            chats
                .into_iter()
                .filter_map(|chat| self.count_quiet(chat, now, false))
                .collect()
        } else {
            Vec::new()
        };
        // A message changes the views it marks alone unless its home was
        // unheard, which then shows heard, or it began a count of quiet,
        // which may end the quiet the open chat shows.
        let elsewhere = changed == Changed::Elsewhere;
        let alone = !unheard && (counts.is_empty() || elsewhere);
        self.mark_changed(if alone { changed } else { Changed::All });
        counts.extend(self.incognito_sends(home, now));
        counts
    }

    /// Marks `changed` since the views were last sent. Two changes mark all.
    pub fn mark_changed(&mut self, changed: Changed) {
        self.changed = match self.changed {
            Changed::Unmarked => changed,
            _ => Changed::All,
        };
    }

    /// Takes a message from `home`'s session, at `now`, as
    /// [`Self::on_message`] says, returning what it changed.
    fn take_message(
        &mut self,
        home: HomeId,
        message: ToClient,
        now: u64,
    ) -> Changed {
        let ours =
            |state: &Self, chat: &ChatId| state.chat_home(chat) == Some(home);
        match message {
            ToClient::Status {
                computer,
                runs,
                sandbox,
                lexebot,
                update,
                halted,
                disk,
                changes_files,
                checks_writes,
                watches_files,
                has_trash,
                sets_secret_uses,
                stops_through: _,
                sets_effort,
                selects_model,
                shares_files,
                no_computer,
                enclaves,
                enforces_tee_only,
                incognito,
                privacy_edit: _,
                reaches_outside_tee: _,
            } => {
                self.incognito.status(home, incognito);
                // The session keeps a cloud home's report, which Settings
                // shows too.
                let models = enclaves.as_ref().map(|e| e.models.clone());
                match models.filter(|_| !self.is_cloud(&home)) {
                    Some(models) => self.model_checks.insert(home, models),
                    None => self.model_checks.remove(&home),
                };
                self.files_status(home, changes_files, has_trash);
                if enforces_tee_only {
                    self.enforces_tee_only.insert(home);
                } else {
                    self.enforces_tee_only.remove(&home);
                }
                if shares_files {
                    self.shares_files.insert(home);
                } else {
                    self.shares_files.remove(&home);
                }
                let checks_writes = changes_files && checks_writes;
                self.saves_status(home, checks_writes, no_computer);
                self.watch_status(home, watches_files);
                self.secrets_status(home, sets_secret_uses);
                match sets_effort {
                    true => self.lacks_effort.remove(&home),
                    false => self.lacks_effort.insert(home),
                };
                if selects_model {
                    self.selects_model.insert(home);
                } else {
                    self.selects_model.remove(&home);
                }
                match sandbox {
                    Some(sandbox) => self.sandboxes.insert(home, sandbox),
                    None => self.sandboxes.remove(&home),
                };
                match lexebot {
                    Some(lexebot) => self.lexebots.insert(home, lexebot),
                    None => self.lexebots.remove(&home),
                };
                // Whether lexe.bot charges it for its models. The session
                // keeps a cloud home's enclaves whole, for Settings.
                let charged =
                    enclaves.is_some_and(|e| e.models != EnclaveCheck::Direct);
                match charged {
                    true => self.charged_homes.insert(home),
                    false => self.charged_homes.remove(&home),
                };
                match no_computer {
                    true => self.homes_without_computer.insert(home),
                    false => self.homes_without_computer.remove(&home),
                };
                // A status that the home sends as it stops to restart leaves
                // it restarting.
                let restarting =
                    self.updates.remove(&home).is_some_and(|u| u.restarting);
                if let Some(release) = update {
                    let release = release.name();
                    let update = HomeUpdate {
                        release,
                        restarting,
                    };
                    self.updates.insert(home, update);
                }
                let halts = halted.is_some();
                match halted {
                    Some(why) => self.halts.insert(home, why),
                    None => self.halts.remove(&home),
                };
                if let Some(disk) = disk {
                    self.disks.insert(home, disk);
                }
                if let Some(HomeState::Online { computer: shown }) =
                    self.home_states.get_mut(&home)
                {
                    *shown = helpers::computer_view(computer);
                }
                for chat in self.home_chats(home) {
                    self.runs.remove(&chat);
                    // A halted home writes nothing more, so the log will
                    // never have what it streamed, nor the answers to what
                    // it took.
                    if halts {
                        self.forget_live(chat);
                        self.taken.remove(&chat);
                    }
                }
                for run in runs {
                    if ours(self, &run.chat) {
                        self.report_run(run.chat, run.state);
                    }
                }
            }
            ToClient::Delta {
                chat,
                item,
                field,
                text,
            } => {
                // Drop deltas for a chat not open, which a home streams until
                // this device watches another of its chats, late ones for an
                // item the log has, and a halted home's.
                if !ours(self, &chat)
                    || self.open != Some(chat)
                    || self.model.node(&item).is_some()
                    || self.halts.contains_key(&home)
                {
                    return Changed::Dropped;
                }
                return self.stream(chat, item, field, &text);
            }
            // Only its node in the log ends an item the home finished, but
            // its text is whole, so it is drawn as written from now on.
            ToClient::Item { chat, node } => {
                if !ours(self, &chat) {
                    return Changed::Elsewhere;
                }
                if let Some(live) = self.live.iter_mut().find(|l| l.id == node)
                {
                    live.finished = true;
                    live.text.finish();
                    live.reasoning.finish();
                }
                if self.open != Some(chat) {
                    return Changed::Elsewhere;
                }
            }
            ToClient::Run(run) => {
                if !ours(self, &run.chat) {
                    return Changed::Elsewhere;
                }
                // What the log doesn't have when the run ends may be on its
                // way, for a while.
                if run.state == RunState::Idle {
                    let live = self.live.iter_mut();
                    for live in live.filter(|live| live.chat == run.chat) {
                        live.idle_since.get_or_insert(now);
                    }
                    self.drop_unfinished(run.chat);
                }
                self.report_run(run.chat, run.state);
                if self.open != Some(run.chat) {
                    return Changed::Elsewhere;
                }
            }
            ToClient::Connections { state } => {
                self.connectors_said(home, &state);
                self.connectable.insert(home, state);
            }
            ToClient::ConnectOpen {
                flow,
                url,
                expires_at,
            } => {
                let link = Secret::new(url.display());
                self.home_flow_opened(home, flow, link, expires_at);
            }
            ToClient::ConnectBegun { flow } => self.home_flow_begun(home, flow),
            ToClient::ConnectEnded { flow, outcome } =>
                self.home_flow_ended(home, flow, outcome),
            ToClient::Files { request, outcome } =>
                self.files_listed(home, request, outcome, now),
            ToClient::File { request, outcome } =>
                self.file_read(home, request, outcome, now),
            ToClient::ShareFinished { request, outcome } =>
                self.file_share_finished(home, request, outcome),
            ToClient::FileRange { request, outcome } =>
                self.file_range_read(home, request, outcome, now),
            ToClient::FileWritten { request, outcome } =>
                self.file_written(home, request, outcome, now),
            ToClient::FileChanged { request, outcome } =>
                self.file_changed(home, request, outcome),
            ToClient::FileTrashed { request, outcome } =>
                self.file_trashed(home, request, outcome),
            ToClient::TrashListed { request, outcome } =>
                self.trash_listed(home, request, outcome),
            ToClient::TrashRestored { request, outcome } =>
                self.trash_restored(home, request, outcome),
            ToClient::FileDiffers { path, change } =>
                self.file_differs(home, &path, change, now),
            // Its next status says what it is.
            ToClient::StartOverRefused { .. } => {
                self.starting_over.remove(&home);
            }
            // Its next status says whether the release is still ready.
            ToClient::UpdateRefused { why } => {
                if let Some(update) = self.updates.get_mut(&home) {
                    update.restarting = false;
                }
                let error = ErrorView::new(ErrorKind::Other, why);
                self.once.push(Update::Error { error });
            }
            ToClient::SecretChanged { request, outcome } =>
                self.secret_changed(home, request, outcome),
            ToClient::PairRequired
            | ToClient::PairReply { .. }
            | ToClient::Paired
            | ToClient::PairFailed
            | ToClient::Unknown => (),
            ToClient::Incognito { event } =>
                return self.take_incognito_event(home, event, now),
            // A live view's answer changes no view.
            ToClient::BrowserFrame { request, outcome } => {
                self.live_calls.frame(home, request, outcome);
                return Changed::Dropped;
            }
            ToClient::BrowserControl { request, outcome } => {
                self.live_calls.control(home, request, outcome);
                return Changed::Dropped;
            }
        }
        Changed::All
    }

    /// Lets the next keystroke's `typing` go to its home, after a focus or a
    /// send.
    pub fn arm_typing(&mut self) {
        self.typing = TypingHint::Armed;
    }

    /// The `typing` that a keystroke in `chat`, on `home`, sends now, which
    /// only the first since `typing` was armed has. A cloud home that isn't
    /// online has no session to take it until a wake opens one, so it is
    /// held for [`Self::take_held_typing`].
    pub fn take_typing(
        &mut self,
        home: HomeId,
        chat: ChatId,
    ) -> Option<ToHome> {
        if self.typing != TypingHint::Armed {
            return None;
        }
        let cloud = self
            .home(&home)
            .is_some_and(|found| *found.home_kind == LogHomeKind::Cloud);
        let online = matches!(
            self.home_states.get(&home),
            Some(HomeState::Online { .. })
        );
        if cloud && !online {
            self.typing = TypingHint::Held { home, chat };
            return None;
        }
        self.typing = TypingHint::Spent;
        Some(ToHome::Typing { chat })
    }

    /// The `typing` held for `home`, whose session just opened.
    pub fn take_held_typing(&mut self, home: HomeId) -> Option<ToHome> {
        match self.typing {
            TypingHint::Held { home: held, chat } if held == home => {
                self.typing = TypingHint::Spent;
                Some(ToHome::Typing { chat })
            }
            _ => None,
        }
    }

    /// Marks live items answered when this ack can end the turn.
    /// A machine can refuse a withheld request before or after it
    /// answers a later message it took.
    fn answer_live(
        &mut self,
        chat: ChatId,
        answered: &PendingRequest,
        outcome: &Outcome,
    ) {
        if self.live.is_empty() {
            return;
        }
        if let Request::NewChat { attachments, .. }
        | Request::Send { attachments, .. }
        | Request::Edit { attachments, .. } = &answered.request
            && attachments.len() > MAX_ATTACHMENTS
        {
            // A message over the limit can't open a turn.
            return;
        }
        // A failed preparation can leave no user node. Defer cleanup
        // only if another message the home took still awaits its ack.
        if answered.user_node.is_none()
            && matches!(outcome, Outcome::Failed { .. })
            && self.model.open_turn(&chat).any(|p| p.user_node.is_some())
        {
            return;
        }
        // The first delta can reach this device before the opener does.
        for live in self.live.iter_mut().filter(|live| live.chat == chat) {
            live.answered = true;
        }
        self.drop_unfinished(chat);
    }

    /// Drops what `chat`'s home streamed and never finished, once its run
    /// went idle and the log answered the turn. A home writes a turn's
    /// nodes, a stopped one's too, before the answers that end it, so by
    /// then the log will never have them. What the home finished waits for
    /// its node.
    fn drop_unfinished(&mut self, chat: ChatId) {
        self.live.retain(|live| {
            live.chat != chat
                || live.finished
                || !live.answered
                || live.idle_since.is_none()
        });
    }

    /// Adds `text` to `field` of `chat`'s live item `item`, which its first
    /// piece begins.
    fn stream(
        &mut self,
        chat: ChatId,
        item: NodeId,
        field: DeltaField,
        text: &str,
    ) -> Changed {
        let found = self.live.iter().position(|l| l.id == item);
        let live = match found {
            Some(i) => &mut self.live[i],
            None => {
                self.live.push(LiveItem {
                    id: item,
                    chat,
                    text: MarkdownStream::new(),
                    reasoning: MarkdownStream::new(),
                    tool_name: String::new(),
                    tool_input: String::new(),
                    tool_output: LiveOutput::default(),
                    finished: false,
                    answered: false,
                    idle_since: None,
                    after: self.model.seq(),
                    shown: Default::default(),
                });
                self.live.last_mut().expect("Just pushed")
            }
        };
        match field {
            DeltaField::Text => live.text.append(text),
            DeltaField::Reasoning => live.reasoning.append(text),
            DeltaField::ToolName => live.tool_name.push_str(text),
            DeltaField::ToolInput => live.tool_input.push_str(text),
            DeltaField::ToolOutput => live.tool_output.push(text),
            DeltaField::Unknown => (),
        }
        // An item's first delta adds keys to its chat's blocks, and a call's
        // name may add the call's block, so neither renders alone.
        if found.is_none() || field == DeltaField::ToolName {
            return Changed::All;
        }
        Changed::Live { item, field }
    }

    /// Drops what was streamed for runs that ended
    /// [`Self::LIVE_GRACE_MS`] before `now`, which the log never had.
    pub fn prune_live(&mut self, now: u64) {
        let gone = |since: u64| since + Self::LIVE_GRACE_MS <= now;
        self.live.retain(|live| !live.idle_since.is_some_and(gone));
    }

    /// Forgets what `chat`'s home streamed so far, before watching it
    /// again: the home's first delta per item then carries all of it.
    pub fn forget_live(&mut self, chat: ChatId) {
        self.live.retain(|live| live.chat != chat);
    }

    /// Drops what the client holds of `chat` beyond the model, as it is
    /// deleted: the calls' titles (all of them, as a render makes them
    /// again), what its home streamed, the turns that ended early, with
    /// their errors' words, and the search's hits in it.
    fn forget_chat(&mut self, chat: ChatId) {
        self.titles.clear();
        self.close_chat_page(chat);
        self.close_chat_snapshot(chat);
        self.forget_live(chat);
        self.turn_ends.remove(&chat);
        self.model_selections.remove(&chat);
        self.suppress_model_warnings.remove(&chat);
        self.seqs.remove(&chat);
        if let Some(search) = &mut self.search {
            search.forget(chat);
        }
    }

    /// Forgets what `home`'s session said, once it ends, at `now`. A halted
    /// home shows connecting in the same update, never online.
    pub fn session_ended(&mut self, home: HomeId, now: u64) {
        self.files_session_ended(home, now);
        self.file_shares_session_ended(home);
        self.shares_snapshots.remove(&home);
        self.secrets_session_ended(home);
        self.live_calls.session_ended(home);
        // Online until its next state, though nothing is known of it now.
        if let Some(shown @ HomeState::Online { .. }) =
            self.home_states.get(&home)
        {
            self.unheard.entry(home).or_insert(Some(shown.clone()));
        }
        self.connectable.remove(&home);
        self.updates.remove(&home);
        self.model_checks.remove(&home);
        if self.halts.remove(&home).is_some() {
            self.set_home_state(home, HomeState::Connecting);
        }
        for chat in self.home_chats(home) {
            self.runs.remove(&chat);
            self.taken.remove(&chat);
            self.quiet.remove(&chat);
            self.forget_live(chat);
        }
        self.incognito_session_ended(home, now);
    }

    /// Notes `state`, which `chat`'s home just reported of its run. A run
    /// that isn't idle takes each turn request of the chat not yet
    /// answered: its opener, and those it joins.
    fn report_run(&mut self, chat: ChatId, state: RunState) {
        self.runs.insert(chat, state);
        if self.reported_run(&chat).is_none() {
            return;
        }
        let turns = self
            .unanswered()
            .filter(|asked| asked.request.is_turn() && asked.chat == Some(chat))
            .map(|asked| asked.re)
            .collect();
        self.taken.insert(chat, turns);
    }

    /// Notes that this device began to watch `chat`, at `now`, returning the
    /// task of the count of quiet it begins. The home streams a chat only to
    /// the devices that watch it, so a thinking run is heard of from the
    /// watch.
    pub fn watched(&mut self, chat: ChatId, now: u64) -> Option<Effect> {
        if self.runs.get(&chat) == Some(&RunState::Thinking) {
            self.hear(chat, now);
        }
        self.count_quiet(chat, now, true)
    }

    /// Keeps `chat`'s quiet in step with its run, which its home just
    /// reported. The quiet is counted while the run thinks, from when this
    /// device last heard of the turn, by a new count if the run just began
    /// to think, or was `heard` of since the quiet showed. A new count's
    /// task is returned.
    fn count_quiet(
        &mut self,
        chat: ChatId,
        now: u64,
        heard: bool,
    ) -> Option<Effect> {
        if self.runs.get(&chat) != Some(&RunState::Thinking) {
            self.quiet.remove(&chat);
            return None;
        }
        match (self.quiet.get(&chat), heard) {
            (Some(Quiet::Counting { .. }), _) | (Some(Quiet::Shown), false) =>
                None,
            (Some(Quiet::Shown), true) | (None, _) => {
                self.heard_at.entry(chat).or_insert(now);
                self.quiet_counts += 1;
                let count = self.quiet_counts;
                self.quiet.insert(chat, Quiet::Counting { count });
                Some(Effect::ModelQuiet { chat, count })
            }
        }
    }

    /// Notes that this device heard of `chat`'s turn at `now`, unless it
    /// did less than [`Self::HEARD_STEP_MS`] before. Only a running chat is
    /// heard of.
    fn hear(&mut self, chat: ChatId, now: u64) {
        if let Some(heard_at) = self.heard_at.get_mut(&chat)
            && now >= *heard_at + Self::HEARD_STEP_MS
        {
            *heard_at = now;
        }
    }

    /// How long count `count` of `chat`'s quiet has left at `now`, for its
    /// task to wait out, or `None` once the count is over. A count that
    /// reaches [`Self::MODEL_QUIET_MS`] ends, and the quiet shows.
    pub fn quiet_left(
        &mut self,
        chat: ChatId,
        count: u64,
        now: u64,
    ) -> Option<Duration> {
        let heard_at = *self.heard_at.get(&chat)?;
        let quiet = self.quiet.get_mut(&chat)?;
        match *quiet {
            Quiet::Counting { count: counting } if counting == count => {
                let left =
                    (heard_at + Self::MODEL_QUIET_MS).saturating_sub(now);
                if left > 0 {
                    return Some(Duration::from_millis(left));
                }
                *quiet = Quiet::Shown;
                None
            }
            // The run stopped thinking since, and a later count began.
            _ => None,
        }
    }

    /// Notes that `home`'s session opened, which the client acts on at
    /// once, and asks it for the files that wait for it. A home greets a
    /// session with its `status`, which says what runs, so it shows as before
    /// until its first message: what waits on it then goes from its wake
    /// straight to its run.
    pub fn session_opened(&mut self, home: HomeId) {
        let shown = self.home_states.get(&home).cloned();
        let computer = ComputerView::Absent;
        self.set_home_state(home, HomeState::Online { computer });
        self.unheard.insert(home, shown);
        self.send_files(home);
        if self.is_machine(home) {
            self.refresh_again(home);
        }
    }

    /// Stores how `home` shows. A start over asked of it rides the session,
    /// wake or connection under way, so a home that shows none coming, as
    /// asleep, offline or failed, starts over no more. The saves that wait
    /// for such a home wake it, or fail.
    pub fn set_home_state(&mut self, home: HomeId, state: HomeState) {
        self.unheard.remove(&home);
        self.home_states.insert(home, state);
        if !self.is_coming(&home) {
            self.starting_over.remove(&home);
        }
        self.saves_wait(home);
    }

    /// Whether `home`'s session is open, or is to open with nothing more
    /// asked of the home.
    pub fn is_coming(&self, home: &HomeId) -> bool {
        matches!(
            self.home_states.get(home),
            Some(
                HomeState::Waking { .. }
                    | HomeState::Connecting
                    | HomeState::Unreachable { .. }
                    | HomeState::Online { .. }
            )
        )
    }

    /// A record of this device's, signed by it and sealed with `keys`, for
    /// the outbox and the log, unless it is too long to seal, or the device
    /// can't yet name its epoch or number it.
    pub fn write(
        &mut self,
        at: u64,
        body: Body,
        keys: &Keys,
    ) -> Result<Record, ErrorView> {
        let Some(epoch) = self.model.epoch() else {
            let message =
                "Not sent, because this device hasn't loaded your chats yet";
            return Err(ErrorView::new(ErrorKind::Other, message));
        };
        let writer = self.device.writer;
        // While the replica is rebuilt, the model may not have this
        // device's records yet, but the outbox, or else the hashes of those
        // the log took lately, hold its count.
        let next_n = match (self.outbox.last(), self.recent.back()) {
            (Some(last), _) => last.record.n + 1,
            (None, Some((n, _))) => self.model.next_n(&writer).max(n + 1),
            (None, None) if self.mark.is_some() => {
                let message =
                    "Not sent, because this device is loading your chats again";
                return Err(ErrorView::new(ErrorKind::Other, message));
            }
            (None, None) => self.model.next_n(&writer),
        };
        let record = Record {
            v: Record::VERSION,
            epoch,
            writer,
            n: next_n,
            at,
            body,
            device: None,
        };
        let sealed = helpers::seal(&self.device, &record, keys)?;
        self.outbox.push(Outgoing {
            record: record.clone(),
            sealed,
            kept: false,
        });
        Ok(record)
    }

    /// The number of the ack that ended `chat`'s last turn, if its user
    /// hasn't seen as far, with how far they saw the chat: the largest
    /// `seen` of its `read`s, this device's on their way included.
    fn unseen_end(&self, chat: &ChatId) -> Option<(u64, Option<u64>)> {
        let ended = self.seqs.get(chat)?.turn_ended?;
        let bodies = self.outbox.iter().map(|mine| &mine.record.body);
        let written = bodies.filter_map(|body| match body {
            Body::Read { chat: read, seen } if read == chat => Some(*seen),
            _ => None,
        });
        let seen = written.chain(self.model.seen(chat)).max();
        seen.is_none_or(|seen| seen < ended)
            .then_some((ended, seen))
    }

    /// Whether `chat` has a reply the user hasn't seen: its last turn ended
    /// after the record that its furthest `read` names, this device's on
    /// their way included, or, in a chat with none, after the account's
    /// first `read`, before which nothing said what a user saw.
    pub fn unread(&self, chat: &ChatId) -> bool {
        match self.unseen_end(chat) {
            Some((_, Some(_))) => true,
            Some((ended, None)) =>
                self.model.reads_from().is_some_and(|from| from < ended),
            None => false,
        }
    }

    /// This device's `read` of `chat`, at `at`, as its user sees it, if the
    /// chat's last turn ended after what they saw of it, whether or not it
    /// shows `unread`, so that a first `read` is written: it names the
    /// newest of the chat's records.
    pub fn read(
        &mut self,
        chat: ChatId,
        at: u64,
        keys: &Keys,
    ) -> Option<Record> {
        self.unseen_end(&chat)?;
        let seen = self.seqs.get(&chat)?.newest;
        let record = self.write(at, Body::Read { chat, seen }, keys).ok()?;
        self.mark_changed(Changed::All);
        Some(record)
    }

    /// The outbox's purge: its first record, if a purge that names
    /// anything, which goes by itself.
    pub fn outbox_purge(&self) -> Option<&Outgoing> {
        self.outbox.first().filter(|mine| mine.purges())
    }

    /// What this device owes to erase, a memory's entries only while
    /// lexe.bot erases them ([`Self::erases_entries`]), but the records it
    /// set aside ([`Self::aside`]) and the files they refer to.
    pub fn owed(&self) -> Owed {
        self.model.owed_except(&self.aside, self.erases_entries)
    }

    /// Puts a purge of `body` in place of the outbox's purge, with its `n`,
    /// sealed with `keys`: it is kept again before it goes.
    pub fn rewrite_purge(
        &mut self,
        at: u64,
        body: Body,
        keys: &Keys,
    ) -> Result<Record, ErrorView> {
        let first = self.outbox.first_mut();
        let Some(mine) = first.filter(|mine| mine.purges()) else {
            let message = "Not sent, because no deletion waits to be replaced";
            return Err(ErrorView::new(ErrorKind::Other, message));
        };
        let old = &mine.record;
        let record = Record {
            v: old.v,
            epoch: old.epoch,
            writer: old.writer,
            n: old.n,
            at,
            body,
            device: None,
        };
        let sealed = helpers::seal(&self.device, &record, keys)?;
        *mine = Outgoing {
            record: record.clone(),
            sealed,
            kept: false,
        };
        Ok(record)
    }

    /// Lets go of the outbox's purge, which may land all the same as the
    /// entry after `after`, the replica's last: a purge that names nothing
    /// takes its place under its `n`, which no other record may take, and
    /// it is remembered until the replica holds that entry. Whether there
    /// was one.
    pub fn let_go_purge(&mut self, at: u64, after: u64, keys: &Keys) -> bool {
        let Some(purge) = self.outbox_purge() else {
            return false;
        };
        let let_go = LetGo {
            n: purge.record.n,
            hash: sha256::digest(&purge.sealed).to_array(),
            after,
        };
        let body = Body::Purge {
            seqs: Vec::new(),
            blobs: Vec::new(),
        };
        if self.rewrite_purge(at, body, keys).is_err() {
            return false;
        }
        if self.let_go.len() == Self::MAX_LET_GO {
            self.let_go.remove(0);
        }
        self.let_go.push(let_go);
        true
    }

    // --- Reading --- //

    /// Refuses `text`, a message a person sends, past
    /// [`Self::MAX_MESSAGE_UNITS`].
    pub fn check_message(text: &str) -> Result<(), ErrorView> {
        // No character takes fewer bytes of UTF-8 than code units of UTF-16.
        let units = || text.encode_utf16().count();
        if text.len() > Self::MAX_MESSAGE_UNITS
            && units() > Self::MAX_MESSAGE_UNITS
        {
            let message =
                "This message is too long to send. Attach the text as a file.";
            return Err(ErrorView::new(ErrorKind::Other, message));
        }
        Ok(())
    }

    /// Whether user node `node` is this device's: it names, in `from`, a
    /// request of this device's that the log took. Its `author` is the
    /// home's word alone.
    pub fn is_mine(&self, node: &Node) -> bool {
        let Payload::User {
            from: Some(from), ..
        } = &node.payload
        else {
            return false;
        };
        from.writer == self.device.writer && self.my_requests.contains(&from.n)
    }

    /// The routine whose run or try sent `node`, if it is a message one did.
    pub fn run_of(&self, node: &Node) -> Option<RoutineRef> {
        let Payload::User {
            from: Some(from), ..
        } = &node.payload
        else {
            return None;
        };
        let routine = self.model.run_of(from)?;
        let name = self.model.routine(&routine).and_then(|r| r.name.clone());
        Some(RoutineRef {
            id: routine.to_string(),
            name,
        })
    }

    /// Whether a Continue sent `node`, a message, for the user.
    pub fn continues(&self, node: &Node) -> bool {
        let Payload::User {
            from: Some(from), ..
        } = &node.payload
        else {
            return false;
        };
        self.model.continues(from)
    }

    /// The home of a chat that shows: a saved one, or an incognito one.
    pub(crate) fn shown_home(&self, chat: &ChatId) -> Option<HomeId> {
        let incognito = self.incognito.chat(chat).map(|chat| chat.home);
        incognito.or_else(|| self.chat_home(chat))
    }

    /// The path of a chat that shows: a saved one, or an incognito one.
    pub(crate) fn shown_path(&self, chat: &ChatId) -> Vec<&Node> {
        match self.incognito.chat(chat) {
            Some(chat) => chat.nodes.iter().collect(),
            None => self.model.path(chat),
        }
    }

    /// The home of a saved chat, which exists or which a request asks for.
    pub fn chat_home(&self, chat: &ChatId) -> Option<HomeId> {
        if let Some(chat) = self.model.chat(chat) {
            return Some(chat.home);
        }
        self.unanswered().find_map(|asked| {
            (asked.request.creates() == Some(*chat)).then_some(asked.home)
        })
    }

    /// The requests not yet answered, the outbox's included, in log order.
    pub fn unanswered(&self) -> impl Iterator<Item = Unanswered<'_>> {
        let mut logged = self
            .model
            .homes()
            .flat_map(|home| self.model.pending(&home.home))
            .collect::<Vec<_>>();
        logged.sort_by_key(|pending| pending.seq);
        let logged = logged.into_iter().map(|pending| Unanswered {
            re: pending.re,
            home: pending.home,
            chat: pending.chat,
            request: &pending.request,
            at: pending.at,
            seq: Some(pending.seq),
            user_node: pending.user_node,
        });
        let outbox = self.outbox.iter().map(|mine| &mine.record);
        let outbox = outbox.filter_map(|record| match &record.body {
            Body::Request {
                home,
                chat,
                request,
                ..
            } => Some(Unanswered {
                re: record.as_ref(),
                home: *home,
                chat: chat.or(request.creates()),
                request,
                at: record.at,
                seq: None,
                user_node: None,
            }),
            _ => None,
        });
        logged.chain(outbox)
    }

    /// Whether this device deleted `chat`, though the log may not have it.
    fn deleting(&self, chat: &ChatId) -> bool {
        let deletes = |record: &Record| match &record.body {
            Body::Delete { chat: deleted } => deleted == chat,
            _ => false,
        };
        self.outbox.iter().any(|mine| deletes(&mine.record))
    }

    /// The home a new chat goes to: the selected one, or the cloud home, or
    /// any. While the credit shown pays for no wake of the cloud home but
    /// pays for another home, as the free tier's day's credits do on a
    /// client that can't start the cloud home without its computer, another
    /// comes before the cloud home.
    pub fn new_chat_home(&self) -> Option<HomeId> {
        let mut homes = self.homes();
        homes.retain(|home| !home.retired);
        let past_cloud = self.shown_credits().is_some_and(|credits| {
            !credits.wakes(self.without_computer) && credits.other_micro() > 0
        });
        // The first cloud home, or past it the first other.
        let first = |home: &&&Home| {
            (*home.home_kind == LogHomeKind::Cloud) != past_cloud
        };
        self.selected
            .filter(|id| homes.iter().any(|home| home.home == *id))
            .or_else(|| {
                let home = homes.iter().find(first).or(homes.first());
                home.map(|home| home.home)
            })
    }

    /// Whether `home`'s open session says it halted.
    pub fn halted(&self, home: &HomeId) -> bool {
        self.halts.contains_key(home)
    }

    /// Whether `home`'s session is open and the home has said something on
    /// it, so that it takes what is asked of it as soon as the log has it.
    fn heard(&self, home: &HomeId) -> bool {
        let online = matches!(
            self.home_states.get(home),
            Some(HomeState::Online { .. })
        );
        online && !self.unheard.contains_key(home)
    }

    /// Refuses an act of the user's on `home` while its open session says
    /// it halted, in the halt's words.
    pub fn refuse_halted(&self, home: &HomeId) -> Result<(), ErrorView> {
        match self.halts.get(home) {
            Some(why) => Err(ErrorView::halted(&self.halt_view(home, why))),
            None => Ok(()),
        }
    }

    /// Refuses a request to `home`, or a change of its memory, while this
    /// device isn't paired with it, as the home would.
    pub fn refuse_unpaired(&self, home: &HomeId) -> Result<(), ErrorView> {
        if self.needs_pairing(home) {
            let name = self.model.home(home).map(|home| home.name.as_str());
            return Err(ErrorView::unpaired(name.unwrap_or("this computer")));
        }
        Ok(())
    }

    fn needs_pairing(&self, home: &HomeId) -> bool {
        matches!(self.home_states.get(home), Some(HomeState::Unpaired { .. }))
    }

    /// What the agent is doing in `chat`: as its home reports it, or else
    /// as the log has its turn, which may wait for the user at a gated call
    /// while its home sleeps. A held Stop stays visible until replay
    /// shows that its target ended.
    pub(crate) fn run(&self, chat: &ChatId) -> RunView {
        if let Some(chat) = self.incognito.chat(chat) {
            return self.incognito_run_view(chat);
        }
        let reported = self.reported_run(chat);
        // What a reported run took is answered by the time the run ends,
        // though the log may not have the answers yet.
        let taken = self.taken.get(chat);
        let turn = self.unanswered().any(|asked| {
            asked.request.is_turn()
                && asked.chat == Some(*chat)
                && !taken.is_some_and(|taken| taken.contains(&asked.re))
        });
        let home = self.chat_home(chat);
        let halted = home.is_some_and(|h| self.halted(&h));
        let stopping = self.held_stop(chat).is_some();
        if halted && (reported.is_some() || turn || stopping) {
            return RunView::Halted;
        }
        if stopping {
            return RunView::Stopping;
        }
        match (reported, turn) {
            (Some(run), _) => run,
            (None, true) if self.waiting_call(chat).is_some() =>
                RunView::WaitingApproval,
            (None, true) if home.is_some_and(|h| self.heard(&h)) =>
                RunView::Thinking,
            (None, true) => RunView::Queued,
            (None, false) => RunView::Idle,
        }
    }

    /// Whether `chat`'s turn is open, as far as this device can tell: from
    /// its request, this device's or another's, until it ends, whether it
    /// runs, waits for its home or waits for an approval. Its home holds a
    /// move of the chat's head for as long.
    pub(crate) fn turn_open(&self, chat: &ChatId) -> bool {
        self.run(chat) != RunView::Idle
    }

    /// Notes the waits the views show at `now`, by this device's clock:
    /// each running chat's turn, heard of from `now` unless it was before,
    /// and each home that shows waking, from `now` unless it did before. A
    /// wake's end is heard of by the running chats of its home. The times of
    /// each chat that runs no more go, its calls' with its turn's, and of
    /// each home that wakes no more.
    pub fn note_waits(&mut self, now: u64) {
        let turns = self
            .unanswered()
            .filter(|asked| asked.request.is_turn())
            .filter_map(|asked| asked.chat);
        let running = self
            .runs
            .keys()
            .copied()
            .chain(turns)
            .chain(self.incognito.chats().map(|chat| chat.id))
            .filter(|chat| {
                !matches!(self.run(chat), RunView::Idle | RunView::Halted)
            })
            .collect::<BTreeSet<_>>();
        let waking = self
            .home_states
            .iter()
            .filter(|(_, state)| matches!(state, HomeState::Waking { .. }))
            .map(|(home, _)| *home)
            .collect::<BTreeSet<_>>();
        let woken = self
            .waking_since
            .keys()
            .filter(|home| !waking.contains(home))
            .copied()
            .collect::<BTreeSet<_>>();
        self.waking_since.retain(|home, _| waking.contains(home));
        for home in waking {
            self.waking_since.entry(home).or_insert(now);
        }

        self.heard_at.retain(|chat, _| running.contains(chat));
        self.working_since.retain(|chat, _| running.contains(chat));
        for chat in running {
            let woke =
                self.shown_home(&chat).is_some_and(|h| woken.contains(&h));
            let heard_at = self.heard_at.entry(chat).or_insert(now);
            if woke {
                *heard_at = now;
            }
        }
    }

    /// Whether `chat`'s run goes on, as its home's open session reports
    /// it: it thinks, runs a tool, or wakes the computer for one.
    pub fn run_going(&self, chat: &ChatId) -> bool {
        if let Some(chat) = self.incognito.chat(chat) {
            return chat.runs();
        }
        matches!(
            self.runs.get(chat),
            Some(RunState::Thinking | RunState::Tool | RunState::Waking)
        )
    }

    /// `chat`'s run as its home's open session reports it, unless idle.
    fn reported_run(&self, chat: &ChatId) -> Option<RunView> {
        match self.runs.get(chat)? {
            RunState::Thinking => Some(RunView::Thinking),
            RunState::Tool => Some(RunView::Tool),
            RunState::WaitingApproval => Some(RunView::WaitingApproval),
            RunState::Waking => Some(RunView::Waking),
            RunState::Idle | RunState::Unknown => None,
        }
    }

    /// Whether `chat` is asked for and waits for its home: the log doesn't
    /// have it, its home's open session reported no run of it, and the home
    /// isn't heard from. A cloud home takes a new chat's turn, and may
    /// stream and even end it, before it can write the chat, so its run may
    /// show the chat taken well before the log does.
    fn pending(&self, chat: &ChatId) -> bool {
        let heard = self.chat_home(chat).is_some_and(|h| self.heard(&h));
        self.model.chat(chat).is_none()
            && !self.taken.contains_key(chat)
            && !heard
    }

    /// `home`'s chats: those in the log, and those asked for on it.
    fn home_chats(&self, home: HomeId) -> Vec<ChatId> {
        let logged = self.model.chats().filter(|chat| chat.home == home);
        let asked = self.unanswered().filter(|asked| asked.home == home);
        logged
            .map(|chat| chat.id)
            .chain(asked.filter_map(|asked| asked.request.creates()))
            .collect()
    }

    /// `routine`'s run or try, while it waits for the user at a gated call.
    fn waiting(&self, routine: &Routine) -> Option<WaitingView> {
        let mut pending = self.model.pending(&routine.home);
        let chat = pending.find_map(|asked| {
            asked.routine().filter(|id| *id == routine.id)?;
            asked.chat
        })?;
        // Its row links to the chat, so never to one the list hides.
        if !self.listed(&chat) {
            return None;
        }
        let call = self.waiting_call(&chat)?;
        Some(WaitingView {
            chat: chat.to_string(),
            since: call.at,
        })
    }

    /// What becomes of `routine` if it runs once, and its time passed before
    /// `now` without a run. Its home runs it late unless it is off.
    fn missed(&self, routine: &Routine, now: u64) -> Option<MissedView> {
        let Schedule::At { at } = *routine.schedule else {
            return None;
        };
        let missed = at <= now && !routine.enabled && !self.done(routine);
        missed.then_some(MissedView::WontRun { at })
    }

    /// Whether `routine` runs once and has run, at its time or later. The
    /// home runs an occurrence only after the routine's last run, so it
    /// won't run again.
    fn done(&self, routine: &Routine) -> bool {
        let Schedule::At { at } = *routine.schedule else {
            return false;
        };
        let last_run = self.model.last_run(&routine.id);
        last_run.is_some_and(|last_run| last_run >= at)
    }

    /// The gated tool call at `chat`'s head, which its open turn waits at
    /// until the user answers, unless this device's answer is on its way.
    pub(crate) fn waiting_call(&self, chat: &ChatId) -> Option<&Node> {
        let call = self.model.awaited(chat)?;
        self.answering(chat, call.id).is_none().then_some(call)
    }

    /// How a pending `approve` of `chat`'s tool call `call` answers it, if
    /// one does.
    pub fn answering(&self, chat: &ChatId, call: NodeId) -> Option<bool> {
        if let Some(chat) = self.incognito.chat(chat) {
            return chat.answering(call);
        }
        self.unanswered().find_map(|asked| match asked.request {
            Request::Approve { call: n, allow, .. }
                if asked.chat == Some(*chat) && *n == call =>
                Some(*allow),
            _ => None,
        })
    }

    /// `chat`, if it exists or is asked for.
    pub fn known_chat(&self, chat: &str) -> Result<ChatId, ErrorView> {
        self.known_chat_home(chat).map(|(id, _)| id)
    }

    /// `chat`, if the list of chats shows it, as it must to open.
    pub fn listed_chat(&self, chat: &str) -> Result<ChatId, ErrorView> {
        let id = helpers::parse_id::<ChatId>(chat)?;
        if self.incognito.chat(&id).is_some() {
            return Ok(id);
        }
        if !self.listed(&id) {
            let error = "This chat shows once your chats have loaded";
            return Err(ErrorView::new(ErrorKind::Other, error));
        }
        self.known_chat(chat)
    }

    /// Whether the list of chats may show `chat`: a first sync lists only
    /// the chats made here, as the log may delete any other further on.
    fn listed(&self, chat: &ChatId) -> bool {
        !self.first_sync || self.made_here.contains(chat)
    }

    /// `chat`, if the log has it.
    pub fn held_chat(&self, chat: &str) -> Result<&Chat, ErrorView> {
        let id = helpers::parse_id::<ChatId>(chat)?;
        self.model.chat(&id).ok_or_else(|| self.no_chat(&id))
    }

    /// `chat`, if it exists or is asked for, and its home.
    pub fn known_chat_home(
        &self,
        chat: &str,
    ) -> Result<(ChatId, HomeId), ErrorView> {
        let id = helpers::parse_id::<ChatId>(chat)?;
        match self.chat_home(&id) {
            Some(home) => Ok((id, home)),
            None => Err(self.no_chat(&id)),
        }
    }

    /// `chat`, saved or incognito, and its home, whose browser has its tab.
    pub(crate) fn browser_chat(
        &self,
        chat: &str,
    ) -> Result<(ChatId, HomeId), ErrorView> {
        let other = |why| Err(ErrorView::new(ErrorKind::Other, why));
        let (id, home) = match self.incognito_chat(chat) {
            Ok(chat) if !chat.browses() =>
                return other("The agent's private browser isn't open."),
            Ok(chat) => (chat.id, chat.home),
            Err(_) => self.known_chat_home(chat)?,
        };
        match self.is_cloud(&home) {
            true => Ok((id, home)),
            false => other("Only Cloud's agent has a browser."),
        }
    }

    /// Why what takes a saved chat refuses `chat`.
    fn no_chat(&self, chat: &ChatId) -> ErrorView {
        let message = match self.incognito.chat(chat) {
            Some(_) => "That isn't available in an incognito chat.",
            None => "That chat doesn't exist",
        };
        ErrorView::new(ErrorKind::Other, message)
    }

    /// Whether `home` is a cloud home.
    pub fn is_cloud(&self, home: &HomeId) -> bool {
        self.home(home)
            .is_some_and(|found| *found.home_kind == LogHomeKind::Cloud)
    }

    /// Routine `id`, as last asked for or written, unless it is deleted.
    pub fn routine(&self, id: &str) -> Result<Routine, ErrorView> {
        let id = helpers::parse_id::<RoutineId>(id)?;
        let asked = self.unanswered().filter_map(|asked| match asked.request {
            Request::Routine(routine) if routine.id == id => Some(routine),
            _ => None,
        });
        let routine = asked.last().or_else(|| self.model.routine(&id));
        let routine = routine.filter(|routine| !routine.deleted).cloned();
        routine.ok_or_else(|| {
            ErrorView::new(ErrorKind::Other, "That routine doesn't exist")
        })
    }

    /// Where `routine` posts, as far as this device knows. A chat is deleted
    /// if neither the log nor a request for it has it, or once this device
    /// deletes it. A first sync can't tell yet, so there none is.
    fn posts_to(&self, routine: &Routine) -> RoutineChat {
        routine.posts_to(|chat| {
            let exists = self.chat_home(chat).is_some() && !self.deleting(chat);
            self.first_sync || exists
        })
    }

    /// The `chat` and `own_chat` with which a save leaves where `routine`
    /// posts as it is. A home refuses a deleted chat, so a routine whose
    /// chat was deleted asks for its own instead, which comes to the same.
    pub fn kept_chat(
        &self,
        routine: &Routine,
    ) -> (Option<ChatId>, Option<Box<OwnChat>>) {
        let own_chat = routine.own_chat.clone();
        match self.posts_to(routine) {
            RoutineChat::Same(SameChat::New(_)) =>
                (None, Some(own_chat.unwrap_or_default())),
            _ => (routine.chat, own_chat),
        }
    }

    /// Starts deleting machine home `home`, whose name the user typed as
    /// `name`: its id, and the `home` record that retires it, unless the log
    /// has it retired already, as when an earlier deletion failed.
    pub fn delete_home(
        &mut self,
        home: &str,
        name: &str,
    ) -> Result<(HomeId, Option<Body>), ErrorView> {
        let id = helpers::parse_id::<HomeId>(home)?;
        let refuse = |error: &str| ErrorView::new(ErrorKind::Other, error);
        let found = self.model.home(&id);
        let found = found
            .filter(|found| !found.retired || self.deletions.contains_key(&id));
        let found = found.ok_or_else(|| refuse("That home doesn't exist"))?;
        if *found.home_kind != LogHomeKind::Machine {
            return Err(refuse(
                "Cloud comes with your account, so Cloud can't be removed",
            ));
        }
        if name.trim() != found.name {
            return Err(refuse("That isn't the home's name"));
        }
        let retire = (!found.retired).then(|| {
            Body::Home(Home {
                retired: true,
                ..found.clone()
            })
        });
        self.deletions.insert(id, DeletionState::Asked);
        Ok((id, retire))
    }

    /// `home`, unless it is retired.
    pub fn known_home(&self, home: &str) -> Result<HomeId, ErrorView> {
        let id = helpers::parse_id::<HomeId>(home)?;
        self.active_home(&id).map(|_| id).ok_or_else(|| {
            ErrorView::new(ErrorKind::Other, "That home doesn't exist")
        })
    }

    /// `home`'s connection `connection`, unless disconnected.
    pub fn known_connection(
        &self,
        home: &str,
        connection: &str,
    ) -> Result<(HomeId, ConnectionId), ErrorView> {
        let home = self.known_home(home)?;
        let id = helpers::parse_id::<ConnectionId>(connection)?;
        match self.model.connection(&id) {
            Some(c) if c.home == home && !c.state.is_disconnected() =>
                Ok((home, id)),
            _ => Err(ErrorView::new(
                ErrorKind::Other,
                "That connection doesn't exist",
            )),
        }
    }

    pub fn node(&self, node: &str) -> Result<&Node, ErrorView> {
        let id = helpers::parse_id::<NodeId>(node)?;
        let entry = self.model.node(&id);
        entry.map(|entry| &entry.node).ok_or_else(|| {
            let message = match self.incognito.has_node(&id) {
                true => "That isn't available in an incognito chat.",
                false => "That message doesn't exist",
            };
            ErrorView::new(ErrorKind::Other, message)
        })
    }

    pub fn user_node(&self, node: &str) -> Result<&Node, ErrorView> {
        let node = self.node(node)?;
        match node.payload {
            Payload::User { .. } => Ok(node),
            _ => Err(ErrorView::new(
                ErrorKind::Other,
                "That isn't one of your messages",
            )),
        }
    }

    /// The report of reply `node` with `note`: its text as this device
    /// holds it, cut to [`ReportRequest::MAX_REPLY_LEN`] bytes.
    pub fn report(
        &self,
        node: &str,
        note: String,
    ) -> Result<ReportRequest, ErrorView> {
        let Payload::Assistant { text, model, .. } = &self.node(node)?.payload
        else {
            return Err(ErrorView::new(ErrorKind::Other, "That isn't a reply"));
        };
        let len = text.floor_char_boundary(ReportRequest::MAX_REPLY_LEN);
        Ok(ReportRequest {
            model: model.clone(),
            reply: text[..len].to_owned(),
            note,
        })
    }

    /// What a message to `chat`, or to a new chat, carries of
    /// `attachments`: each as a message of the chat's carried it, if one
    /// did, so that it keeps what a later version wrote in it.
    pub fn blob_refs(
        &self,
        chat: Option<ChatId>,
        attachments: Vec<AttachmentView>,
    ) -> Result<Vec<BlobRef>, ErrorView> {
        if attachments.len() > MAX_ATTACHMENTS {
            return Err(ErrorView::too_many_files());
        }
        let carried = chat.and_then(|chat| self.model.chat(&chat));
        let carried = carried.into_iter().flat_map(|chat| &chat.nodes);
        let carried = carried
            .filter_map(|node| match &self.model.node(node)?.node.payload {
                Payload::User { attachments, .. } => Some(attachments),
                _ => None,
            })
            .flatten()
            .collect::<Vec<_>>();
        attachments
            .into_iter()
            .map(|view| {
                let shown = |blob: &&BlobRef| AttachmentView::of(blob) == view;
                if let Some(blob) = carried.iter().copied().find(shown) {
                    return Ok(blob.clone());
                }
                Ok(BlobRef {
                    hash: helpers::parse_id::<BlobHash>(&view.hash)?,
                    name: view.name,
                    media_type: view.media_type,
                    size: view.size,
                    rest: Map::new(),
                })
            })
            .collect()
    }

    /// The newest node under `node` in `chat`, following the newest child.
    pub fn newest_leaf(&self, chat: ChatId, node: NodeId) -> NodeId {
        let mut leaf = node;
        while let Some(child) = self.model.node(&leaf).and_then(|entry| {
            entry.children.iter().rev().find(|child| {
                self.model.node(child).is_some_and(|child| {
                    child.node.chat == chat
                        || child.node.chat == entry.node.chat
                })
            })
        }) {
            leaf = *child;
        }
        leaf
    }

    /// Searches the listed chats for `query`, by title at once, or ends the
    /// search for a query with no words: the text search's task, if it has
    /// one to run.
    pub fn search(&mut self, query: String) -> Option<Effect> {
        self.searches += 1;
        let chats = self.chat_summaries();
        self.search = Search::new(self.searches, query, &chats);
        let search = self.search.as_ref()?;
        search.searching().then_some(Effect::Search { n: search.n })
    }

    /// Searches the text on for search `n`, if it is still the search,
    /// until `out_of_time`: whether it goes on.
    pub fn search_on(
        &mut self,
        n: u64,
        out_of_time: impl FnMut() -> bool,
    ) -> bool {
        match &mut self.search {
            Some(search) if search.n == n =>
                search.slice(&self.model, out_of_time),
            _ => false,
        }
    }

    // --- Views --- //

    /// Every saved chat [`listed`](Self::listed): those created, and those
    /// requested. Pinned bots come first, in the person's order
    /// ([`Self::bot_order`]), and those it doesn't name after, the earliest
    /// pinned first. The rest follow, newest first.
    pub fn chat_summaries(&self) -> Vec<ChatSummary> {
        let shown = |chat: &ChatId| self.listed(chat) && !self.deleting(chat);
        let mut chats = self
            .model
            .chats()
            .filter(|chat| shown(&chat.id))
            .map(|chat| {
                let title = chat.title.clone();
                let (title, bot) = self.titled_bot(chat.id, title);
                ChatSummary {
                    id: chat.id.to_string(),
                    home: chat.home.to_string(),
                    title,
                    updated_at: self
                        .updated
                        .get(&chat.id)
                        .copied()
                        .unwrap_or(0),
                    run: self.run(&chat.id),
                    pending: false,
                    held: true,
                    unread: self.unread(&chat.id),
                    bot,
                    level: self.chat_level(chat).map(PrivacyLevelView::of),
                    incognito: false,
                }
            })
            .collect::<Vec<_>>();
        let requested = self.unanswered().filter_map(|asked| {
            let (chat, title) = match asked.request {
                Request::NewChat {
                    chat,
                    text,
                    attachments,
                    ..
                } => (
                    chat,
                    helpers::pending_title(
                        text,
                        helpers::first_name(attachments),
                    ),
                ),
                Request::Fork { chat, .. } => (chat, "New chat".to_owned()),
                _ => return None,
            };
            if self.model.chat(chat).is_some() || !shown(chat) {
                return None;
            }
            let (title, bot) = self.titled_bot(*chat, title);
            let level = self.asked_level(&asked.home, asked.request);
            Some(ChatSummary {
                id: chat.to_string(),
                home: asked.home.to_string(),
                title,
                updated_at: asked.at,
                // A fork isn't a turn, but it waits for a halted home too.
                run: match self.halted(&asked.home) {
                    true => RunView::Halted,
                    false => self.run(chat),
                },
                pending: self.pending(chat),
                held: false,
                unread: false,
                bot,
                level: level.map(PrivacyLevelView::of),
                incognito: false,
            })
        });
        chats.extend(requested);
        let places = self
            .bot_order()
            .iter()
            .enumerate()
            .map(|(place, bot)| (bot.to_string(), place))
            .collect::<HashMap<_, _>>();
        let rank = |chat: &ChatSummary| {
            let Some(pin) = chat.bot.as_ref().and_then(|bot| bot.pin) else {
                return (1, 0, 0);
            };
            let place = places.get(&chat.id).copied().unwrap_or(usize::MAX);
            (0, place, pin)
        };
        chats.sort_by(|a, b| {
            rank(a)
                .cmp(&rank(b))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        chats
    }

    /// The open chat's header.
    pub fn chat_view(&self) -> Option<ChatView> {
        let id = self.open?;
        if let Some(chat) = self.incognito.chat(&id) {
            return Some(self.incognito_view(chat));
        }
        let run = self.run(&id);
        // A halted home's run shows halted, never quiet.
        let model_quiet = run == RunView::Thinking
            && self.quiet.get(&id) == Some(&Quiet::Shown);
        // A turn waits on its home's wake from the wake's start, through
        // its steps.
        let woke = self.chat_home(&id).and_then(|h| self.waking_since.get(&h));
        let waiting_since =
            self.heard_at.get(&id).map(|heard| *woke.unwrap_or(heard));
        if let Some(chat) = self.model.chat(&id) {
            let (title, bot) = self.titled_bot(id, chat.title.clone());
            return Some(ChatView {
                id: id.to_string(),
                home: chat.home.to_string(),
                title,
                model: self.turn_model(chat.model.as_ref()),
                recorded_model: chat.model.as_ref().map(|id| id.0.clone()),
                effort: self.chat_effort(
                    &chat.home,
                    chat.model.as_ref(),
                    chat.effort.as_ref(),
                ),
                asked_effort: self.asked_effort(id),
                model_selection_seen: self
                    .model_selection_seen(&id, &chat.home),
                model_choices: self.model_choices(chat),
                model_selection: self.model_selection(&id),
                run,
                waiting_since,
                model_quiet,
                cost: self.running_cost(&id).and_then(|cost| cost.view()),
                pending: false,
                held: true,
                browser: self.is_cloud(&chat.home) && self.called_browser(chat),
                bot,
                level: self.chat_level(chat).map(PrivacyLevelView::of),
                snapshot: self
                    .snapshot_review
                    .as_ref()
                    .filter(|review| review.chat == id)
                    .map(SnapshotReview::view),
                incognito: None,
            });
        }
        let settings = self.settings();
        let setting = settings.as_deref().and_then(|s| s.effort.as_ref());
        let (title, model, effort, level) =
            self.unanswered().find_map(|asked| {
                let level = || self.asked_level(&asked.home, asked.request);
                match asked.request {
                    Request::NewChat {
                        chat,
                        text,
                        attachments,
                        model,
                        effort,
                        names_effort,
                        ..
                    } if *chat == id => {
                        let title = helpers::pending_title(
                            text,
                            helpers::first_name(attachments),
                        );
                        // As its home will record it.
                        let effort = match *names_effort {
                            true => effort.as_ref(),
                            false => effort.as_ref().or(setting),
                        };
                        Some((title, model.as_ref(), effort, level()))
                    }
                    Request::Fork { chat, .. } if *chat == id =>
                        Some(("New chat".to_owned(), None, None, level())),
                    _ => None,
                }
            })?;
        let (title, bot) = self.titled_bot(id, title);
        let home = self.chat_home(&id)?;
        Some(ChatView {
            id: id.to_string(),
            home: home.to_string(),
            title,
            model: self.turn_model(model),
            recorded_model: model.map(|id| id.0.clone()),
            effort: self.chat_effort(&home, model, effort),
            asked_effort: self.asked_effort(id),
            model_selection_seen: None,
            model_choices: Vec::new(),
            model_selection: None,
            run,
            waiting_since,
            model_quiet,
            cost: None,
            pending: self.pending(&id),
            held: false,
            browser: false,
            bot,
            level: level.map(PrivacyLevelView::of),
            snapshot: None,
            incognito: None,
        })
    }

    /// This device's `set_effort` about `chat` that its home hasn't
    /// answered yet: the last one's effort.
    fn asked_effort(&self, chat: ChatId) -> Option<AskedEffortView> {
        let device = self.device.writer;
        let mine = self.unanswered().filter(|asked| {
            asked.chat == Some(chat) && asked.re.writer == device
        });
        let efforts = mine.filter_map(|asked| match asked.request {
            Request::SetEffort { effort } => Some(effort),
            _ => None,
        });
        efforts.last().map(|effort| AskedEffortView {
            effort: effort.as_ref().map(|effort| effort.0.clone()),
        })
    }

    /// The model the turns of a chat that names `model` run on, as its home
    /// picks it: on the free tier, the one model its homes run
    /// ([`Self::free_tier_model`]); else `model` while the server lists it,
    /// else the settings' while listed, else the default. `None` while the
    /// client lists none.
    fn turn_model(&self, model: Option<&ModelId>) -> Option<String> {
        if let Some(free) = self.free_tier_model() {
            return Some(free.0.clone());
        }
        let settings = self.settings();
        let setting = settings.as_deref().and_then(|s| s.model.as_ref());
        let listed = |id: &&ModelId| self.models.iter().any(|m| m.id == id.0);
        let default = || self.models.iter().find(|m| m.default).map(|m| &m.id);
        [model, setting]
            .into_iter()
            .flatten()
            .find(listed)
            .map(|id| &id.0)
            .or_else(default)
            .cloned()
    }

    /// The effort a chat on `home` that names `model` and `effort` shows, as
    /// [`Self::turn_effort`] says; none on a home from before efforts, which
    /// asks its models for none.
    fn chat_effort(
        &self,
        home: &HomeId,
        model: Option<&ModelId>,
        effort: Option<&Effort>,
    ) -> Option<String> {
        let sets = !self.lacks_effort.contains(home);
        sets.then(|| self.turn_effort(model, effort)).flatten()
    }

    /// The effort the turns of a chat that names `model` and `effort` run
    /// with, as its home picks it: `effort` if the model they run on
    /// ([`Self::turn_model`]) takes it, else `None`, that model's default.
    fn turn_effort(
        &self,
        model: Option<&ModelId>,
        effort: Option<&Effort>,
    ) -> Option<String> {
        let effort = &effort?.0;
        let model = self.turn_model(model)?;
        let model = self.models.iter().find(|m| m.id == model)?;
        model.efforts.contains(effort).then(|| effort.clone())
    }

    /// The one model the account's homes run, while it is on the free tier
    /// and the server marks one: whatever a chat or the settings pick,
    /// which stays for when a plan starts.
    fn free_tier_model(&self) -> Option<&ModelId> {
        self.shown_credits()?.free.as_ref()?;
        self.free_model.as_ref()
    }

    /// The models a user may choose, as a picker shows them: on the free
    /// tier, each but the one its homes run as a plan's
    /// ([`ModelView::with_plan`]).
    pub fn model_views(&self) -> Vec<ModelView> {
        let free = self.free_tier_model();
        let view = |model: &ModelView| ModelView {
            with_plan: free
                .filter(|free| free.0 != model.id)
                .map(|_| "With a plan".to_owned()),
            ..model.clone()
        };
        self.models.iter().map(view).collect()
    }

    /// The level that `chat` shows: the level its records name, else, for a
    /// chat made without a turn, its next turn's. A chat from before levels
    /// that has nodes shows none until its next turn records one.
    fn chat_level(&self, chat: &Chat) -> Option<PrivacyLevel> {
        let next = || self.turn_level(&chat.home, chat.model.as_ref());
        chat.level
            .or_else(|| chat.nodes.is_empty().then(next).flatten())
    }

    /// The level that `chat`'s home counts for it before its next turn: the
    /// level its records name, else, for a chat from before levels that has
    /// nodes on a person's own computer, unchecked.
    fn level_so_far(&self, chat: &Chat) -> Option<PrivacyLevel> {
        let sent = !chat.nodes.is_empty() && !self.is_cloud(&chat.home);
        chat.level.or(sent.then_some(PrivacyLevel::Unchecked))
    }

    /// The level of the chat that `request`, a `new_chat` or a `fork` to
    /// `home`, asks for, as its home will record it: its first turn's, and
    /// for a fork, the least private of that and its source's so far.
    fn asked_level(
        &self,
        home: &HomeId,
        request: &Request,
    ) -> Option<PrivacyLevel> {
        match request {
            Request::NewChat { model, .. } =>
                self.turn_level(home, model.as_ref()),
            Request::Fork { from_chat, .. } => {
                let from = self.model.chat(from_chat);
                let model = from.and_then(|from| from.model.as_ref());
                let level = from.and_then(|from| self.level_so_far(from));
                level.max(self.turn_level(home, model))
            }
            _ => None,
        }
    }

    /// The level of a turn on `home` of a chat that names `model`: the least
    /// private of the home's and its model's ([`Self::turn_model`]).
    fn turn_level(
        &self,
        home: &HomeId,
        model: Option<&ModelId>,
    ) -> Option<PrivacyLevel> {
        let model = self.turn_model(model)?;
        let model = self.models.iter().find(|m| m.id == model)?;
        Some(self.home_level(home)?.max(model.level.into()))
    }

    /// The level of `home`'s way to its models, by its checker's last
    /// report: unchecked if it calls them directly, or if this version
    /// can't read the report.
    fn home_level(&self, home: &HomeId) -> Option<PrivacyLevel> {
        let level = match self.models_check(home)? {
            EnclaveCheck::Direct | EnclaveCheck::Unknown =>
                PrivacyLevel::Unchecked,
            EnclaveCheck::Checking
            | EnclaveCheck::Failed
            | EnclaveCheck::Verified(_) => PrivacyLevel::Tee,
        };
        Some(level)
    }

    /// What `home`'s checker last verified of its models' enclave
    /// ([`HomeView::enclave`]).
    fn models_check(&self, home: &HomeId) -> Option<&EnclaveCheck> {
        match self.is_cloud(home) {
            true => self
                .verification
                .enclaves
                .as_ref()
                .map(EnclaveChecks::models),
            false => self.model_checks.get(home),
        }
    }

    /// Whether `chat` has a browser call, on any of its branches, which
    /// share its tab.
    fn called_browser(&self, chat: &Chat) -> bool {
        let browser = |id| match self.model.node(id).map(|e| &e.node.payload) {
            Some(Payload::ToolCall { name, .. }) => LiveView::shows_tool(name),
            _ => false,
        };
        chat.nodes.iter().any(browser)
    }

    /// The search, of `chats`, the list as it shows.
    pub fn search_view(&self, chats: &[ChatSummary]) -> SearchView {
        match &self.search {
            Some(search) => search.view(chats),
            None => SearchView::Off,
        }
    }

    /// How the copy of the log stands.
    pub fn sync_view(&self) -> SyncView {
        // A writer's count can skip by nearly all of a u64.
        let skipped = |skip: &Skip| skip.missing.end - skip.missing.start;
        let skips = self.model.skips().iter();
        SyncView {
            state: self.sync.clone(),
            first_sync: self.first_sync,
            withheld: skips
                .fold(0, |sum, skip| sum.saturating_add(skipped(skip))),
            forged: self
                .model
                .dropped()
                .count
                .saturating_add(self.forged_before),
        }
    }

    /// The latest settings: this device's record that the log doesn't have
    /// yet, else the log's.
    fn latest_settings(&self) -> Option<&Settings> {
        let mut mine = self.outbox.iter().rev().map(|mine| &mine.record.body);
        let written = mine.find_map(|body| match body {
            Body::Settings(settings) => Some(settings),
            _ => None,
        });
        written.or(self.model.settings())
    }

    /// The settings as they show: the latest, with this device's changes
    /// that no record holds yet.
    pub fn settings(&self) -> Option<Cow<'_, Settings>> {
        let latest = self.latest_settings();
        let changes = &self.setting_changes.changes;
        match changes.is_empty() {
            true => latest.map(Cow::Borrowed),
            false => Some(Cow::Owned(helpers::changed(latest, changes))),
        }
    }

    /// Whether the log lacks a change of this device's to the settings: one
    /// kept until its sync has read the log's end, or a record that the log
    /// doesn't have yet.
    fn settings_pending(&self) -> bool {
        let written =
            |mine: &Outgoing| matches!(mine.record.body, Body::Settings(_));
        !self.setting_changes.changes.is_empty()
            || self.outbox.iter().any(written)
    }

    /// Whether a sync of this device has reached the log's end since it
    /// unlocked. Until then its copy may be older than the account's: it
    /// may lack a chat that another device made, or a setting it changed.
    pub fn read_to_end(&self) -> bool {
        self.caught_up && !self.first_sync
    }

    /// The pinned bots in the person's order, with this device's change that
    /// the log doesn't have yet.
    fn bot_order(&self) -> &[ChatId] {
        let mut mine = self.outbox.iter().rev().map(|mine| &mine.record.body);
        let written = mine.find_map(|body| match body {
            Body::BotOrder { bots } => Some(bots.as_slice()),
            _ => None,
        });
        written.unwrap_or(self.model.bot_order())
    }

    /// The latest settings with `changes`, as another device that has read
    /// as much of the log writes them.
    #[cfg(test)]
    pub fn settings_with(&self, changes: &[SettingChange]) -> Settings {
        helpers::changed(self.latest_settings(), changes)
    }

    /// What a page changes that sets the settings' `model`, `model_fixed`,
    /// `mode`, `send` and `memory`: those in which it differs from the
    /// settings as they show, since a page sends back what its user left as
    /// it was.
    pub fn page_changes(
        &self,
        model: Option<ModelId>,
        model_fixed: bool,
        mode: Mode,
        send: LogSendMode,
        memory: bool,
    ) -> Vec<SettingChange> {
        let shown = self.settings();
        let shown = shown.map_or_else(helpers::first_settings, Cow::into_owned);
        let changes = |change: &SettingChange| {
            let mut changed = shown.clone();
            change.apply(&mut changed);
            changed != shown
        };
        let set = [
            SettingChange::Model(model),
            SettingChange::ModelFixed(model_fixed),
            SettingChange::Mode(mode),
            SettingChange::Send(send),
            SettingChange::Memory(memory),
        ];
        set.into_iter().filter(changes).collect()
    }

    /// Changes the settings: keeps `changes` in the order made, each in
    /// place of the last one if that is of the same field. It writes no
    /// record, whatever the sync's state: the sync does, straight after a
    /// read of the log ([`Self::write_settings`]). The effect tells the
    /// outbox's keeper, which stores the changes and then tells the sync.
    pub fn change_settings(
        &mut self,
        changes: Vec<SettingChange>,
    ) -> Vec<Effect> {
        let kept = &mut self.setting_changes;
        for change in changes {
            let field = mem::discriminant(&change);
            kept.changes.pop_if(|last| mem::discriminant(last) == field);
            kept.changes.push(change);
            kept.kept = false;
        }
        match kept.changes.is_empty() {
            true => Vec::new(),
            false => vec![Effect::Append(Vec::new())],
        }
    }

    /// Writes this device's changes to the settings as one `settings`
    /// record: the latest settings with the changes, and `unattended`
    /// `true`. So the rest, and what this version doesn't know, is written
    /// back as it was read. The record is whole and the latest wins, so one
    /// made from an older copy of the log would put back what another
    /// device changed since. So the sync alone calls this, after a read of
    /// the log that reached its end. That its state is live doesn't say so,
    /// as its socket may have died unseen. Until then the changes are kept,
    /// and show. While no record can be made
    /// ([`Self::settings_to_write`]), this does nothing, and they stay so.
    /// If they leave the latest settings as they are, nothing is written.
    /// The effect tells the outbox's keeper, which stores the record and
    /// drops the changes it stored.
    pub fn write_settings(
        &mut self,
        at: u64,
        keys: &Keys,
    ) -> Result<Vec<Effect>, ErrorView> {
        if !self.settings_to_write() {
            return Ok(Vec::new());
        }
        let latest = self.latest_settings();
        let changes = &self.setting_changes.changes;
        let mut settings = helpers::changed(latest, changes);
        let unchanged = match latest {
            Some(latest) => *latest == settings,
            None => settings == helpers::first_settings(),
        };
        let mut records = Vec::new();
        if !unchanged {
            settings.unattended = true;
            let body = Body::Settings(settings);
            records.push(self.write(at, body, keys)?);
        }
        // Only once written, so that a write that fails keeps them.
        self.setting_changes = SettingChanges::default();
        Ok(vec![Effect::Append(records)])
    }

    /// Whether this device keeps changes to the settings and can make them
    /// into a record now: its sync is live, and no rebuild's mark is left.
    /// A mark outlasts the read that ends it by a moment, in which a record
    /// may get no number.
    pub fn settings_to_write(&self) -> bool {
        !self.setting_changes.changes.is_empty()
            && self.sync == SyncState::Live
            && self.mark.is_none()
    }

    /// `home`'s memory, with this device's changes that the log doesn't
    /// have yet, read as the model will read them; `None` until someone
    /// writes one.
    pub fn memory(&self, home: &HomeId) -> Option<Cow<'_, HomeMemory>> {
        let mut memory = self.model.memory(home).map(Cow::Borrowed);
        for mine in &self.outbox {
            let record = &mine.record;
            match &record.body {
                Body::Memory(text) if text.home == *home => {
                    let (name, text) = (record.as_ref(), text.clone());
                    let memory = memory.get_or_insert_default().to_mut();
                    memory.write(name, None, record.at, text);
                }
                Body::MemoryEntry { home: its, op } if its == home => {
                    let (name, op) = (record.as_ref(), op.clone());
                    let memory = memory.get_or_insert_default().to_mut();
                    // What the model will reject changes nothing here
                    // either.
                    let _ = memory.apply(name, None, record.at, op);
                }
                _ => (),
            }
        }
        memory
    }

    /// The `memory_entry` records that add a note of `text` to `home`'s
    /// memory, unless it is blank or the memory has no room for it.
    pub fn new_note(
        &self,
        home: &HomeId,
        text: &str,
    ) -> Result<Vec<EntryOp>, ErrorView> {
        let text = helpers::note_text(text)?;
        let memory = self.memory(home);
        let len = memory.map_or(0, |memory| memory.len());
        helpers::room_for_note(len, 0, text.len())?;
        Ok(vec![EntryOp::Add { text, of: None }])
    }

    /// The `memory_entry` records that replace the text of the note `id`
    /// of `home`'s memory with `text`: none if the note says so already.
    /// A line that waits is entered first, as only an entry can change.
    /// Refused if `text` is blank, if the memory has no such note, or if
    /// it has no room for the longer text.
    pub fn changed_note(
        &self,
        home: &HomeId,
        id: &str,
        text: &str,
    ) -> Result<Vec<EntryOp>, ErrorView> {
        let text = helpers::note_text(text)?;
        let memory = self.memory(home);
        let note = helpers::note(memory.as_deref(), id)?;
        if note.text == text {
            return Ok(Vec::new());
        }
        let len = memory.as_ref().map_or(0, |memory| memory.len());
        helpers::room_for_note(len, note.text.len(), text.len())?;
        let change = EntryOp::Change {
            entry: note.id,
            text,
        };
        Ok(helpers::entering(&note)
            .into_iter()
            .chain([change])
            .collect())
    }

    /// The `memory_entry` records that remove the note `id` from `home`'s
    /// memory, unless it has no such note. A line that waits is entered
    /// first, as only an entry can be removed, and so that it doesn't wait
    /// again.
    ///
    /// The home's `memory` record still holds the words of a note that is
    /// or was a line of it, and is owed ([`Model::owed`]) only once none of
    /// its lines waits. So the removal of such a note enters every other
    /// line of the text that waits too, by line number, before the `remove`.
    pub fn removed_note(
        &self,
        home: &HomeId,
        id: &str,
    ) -> Result<Vec<EntryOp>, ErrorView> {
        let memory = self.memory(home);
        let note = helpers::note(memory.as_deref(), id)?;
        let own = helpers::entering(&note);

        // An entry never outlives the text that it was a line of, so a
        // note with a line is of the latest text. The text never held
        // the words of any other note.
        let text_notes = match (note.id.line, &memory) {
            (Some(_), Some(memory)) => memory.listed(),
            _ => Vec::new(),
        };
        let others = text_notes.iter().filter(|other| other.id != note.id);
        let others = others.filter_map(helpers::entering);

        let remove = EntryOp::Remove { entry: note.id };
        Ok(own.into_iter().chain(others).chain([remove]).collect())
    }

    /// Writes each of `ops` as a `memory_entry` record of `home`, for one
    /// append, so that the log takes them together and in order. More
    /// records than an append takes go as several, in the same order.
    pub fn write_notes(
        &mut self,
        at: u64,
        home: HomeId,
        ops: Vec<EntryOp>,
        keys: &Keys,
    ) -> Result<Vec<Effect>, ErrorView> {
        if ops.is_empty() {
            return Ok(Vec::new());
        }
        let records = ops
            .into_iter()
            .map(|op| self.write(at, Body::MemoryEntry { home, op }, keys))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(vec![Effect::Append(records)])
    }

    /// The `memory` record that clears `home`'s: of the empty text, keeping
    /// what this version doesn't know of the latest.
    pub fn cleared_memory(&self, home: HomeId) -> Memory {
        let memory = self.memory(&home);
        let latest = memory.as_ref().and_then(|memory| memory.text());
        let rest = latest.map(|text| text.memory.rest.clone());
        Memory {
            home,
            text: String::new(),
            rest: rest.unwrap_or_default(),
        }
    }

    /// What the user set about themselves, with this device's changes that
    /// the log doesn't have yet, read as the model will read them; `None`
    /// until someone writes it.
    pub fn about(&self) -> Option<AboutEntry> {
        let mine = self.outbox.iter().filter_map(|mine| {
            let record = &mine.record;
            match &record.body {
                Body::About(about) => Some((about, record.writer, record.at)),
                _ => None,
            }
        });
        mine.fold(
            self.model.about().cloned(),
            |before, (about, writer, at)| {
                let about = about.clone();
                Some(AboutEntry::then(before.as_ref(), about, writer, at))
            },
        )
    }

    /// The `about` record that sets `field`, keeping the other, and what
    /// this version doesn't know, as the latest has them, unless the name
    /// is longer than one may be or the zone can't be one.
    pub fn new_about(&self, field: AboutField) -> Result<About, ErrorView> {
        let latest = self.about().map(|entry| entry.about).unwrap_or_default();
        let about = match field {
            AboutField::Name { name } => {
                let name = text::label(&name, usize::MAX);
                let len =
                    name.as_deref().map_or(0, |name| name.chars().count());
                let max = About::MAX_NAME_CHARS;
                if len > max {
                    let message = format!(
                        "A name has at most {max} characters, and this name \
                         has {len}"
                    );
                    return Err(ErrorView::new(ErrorKind::Other, message));
                }
                About { name, ..latest }
            }
            AboutField::Tz { tz } => {
                let about = About { tz, ..latest };
                if about.tz.is_some() && about.zone().is_none() {
                    let message = "That isn't a time zone";
                    return Err(ErrorView::new(ErrorKind::Other, message));
                }
                about
            }
        };
        Ok(about)
    }

    /// The deposits, with this device's records that the log doesn't have
    /// yet: as in the model, the latest per key host, in the order written.
    pub fn deposits(&self) -> Vec<&Deposit> {
        let mut deposits = self.model.deposits().iter().collect::<Vec<_>>();
        for mine in &self.outbox {
            if let Body::Deposit(deposit) = &mine.record.body {
                let cert_key = &deposit.key_host.cert_key;
                deposits.retain(|d| d.key_host.cert_key != *cert_key);
                deposits.push(deposit);
            }
        }
        deposits
    }

    /// The homes this device may act on, with this device's records that
    /// the log doesn't have yet, as the cloud home its sign-up made: as in
    /// the model, the latest per home. The views show a home only once the
    /// log has it.
    pub fn homes(&self) -> Vec<&Home> {
        let mut homes = self.model.homes().collect::<Vec<_>>();
        for mine in &self.outbox {
            if let Body::Home(home) = &mine.record.body {
                homes.retain(|h| h.home != home.home);
                homes.push(home);
            }
        }
        homes
    }

    /// One of [`Self::homes`].
    pub fn home(&self, id: &HomeId) -> Option<&Home> {
        self.outbox
            .iter()
            .rev()
            .find_map(|mine| match &mine.record.body {
                Body::Home(home) if home.home == *id => Some(home),
                _ => None,
            })
            .or_else(|| self.model.home(id))
    }

    fn active_home(&self, id: &HomeId) -> Option<&Home> {
        self.home(id).filter(|home| !home.retired)
    }

    /// When a cloud home with no computer gets a new one: by the plan, not
    /// by what is left to spend.
    fn next_computer(&self) -> NextComputer {
        match self.shown_credits().is_some_and(Credits::plan_active) {
            true => NextComputer::WhenUsed,
            false => NextComputer::WithPlan,
        }
    }

    /// Whether cloud home `home` has no computer, as its last was deleted
    /// and none was made since.
    pub fn has_no_computer(&self, home: &HomeId) -> bool {
        let deleted = self.deleted_desktops.get(home);
        deleted.is_some_and(|deleted| !deleted.replaced)
    }

    /// Whether cloud home `home` shows that no wake can help until the user
    /// acts: it is asleep while the credit shown pays for no wake, a wake
    /// was refused for want of credit, or it has no computer.
    pub fn cannot_wake(&self, home: &HomeId) -> bool {
        match self.home_state(home, HomeKind::Cloud) {
            HomeState::Asleep => self
                .shown_credits()
                .is_some_and(|credits| !credits.wakes(self.without_computer)),
            HomeState::Failed { error } => error.kind == ErrorKind::NoCredit,
            HomeState::NoComputer { .. } => true,
            _ => false,
        }
    }

    /// Whether cloud home `home` runs without its computer. While the home
    /// is online, its last status says. Otherwise, lexe.bot starts the home
    /// without its computer at the next wake when this client may ask for
    /// that and the credit shown leaves only the other pool to spend.
    pub fn runs_without_computer(&self, home: &HomeId) -> bool {
        match self.home_state(home, HomeKind::Cloud) {
            HomeState::Online { .. } =>
                self.homes_without_computer.contains(home),
            HomeState::NoComputer { .. } => false,
            _ =>
                self.without_computer
                    && self
                        .shown_credits()
                        .is_some_and(Credits::wakes_without_computer),
        }
    }

    /// Whether cloud home `home` is online without its computer while the
    /// credit shown pays for its computer, as after the plan starts.
    /// lexe.bot puts such a home to sleep once no turn runs on it, and its
    /// next wake starts the computer.
    pub fn awaits_computer(&self, home: &HomeId) -> bool {
        let online = matches!(
            self.home_state(home, HomeKind::Cloud),
            HomeState::Online { .. }
        );
        online
            && self.homes_without_computer.contains(home)
            && self.shown_credits().is_some_and(|c| c.wakes(false))
    }

    /// What focus, a request of the user's, or a routine does about waking
    /// cloud home `home`, at `now`, in unix milliseconds, making it a
    /// computer if `make`. It wakes the home at once unless the credit
    /// shown says the account may spend nothing, or a wake refused for want
    /// of credit stands. Otherwise the server would refuse the wake, so it
    /// has the credit read again instead, at most once every
    /// [`Self::CREDIT_RECHECK_MS`], for the read to wake the home.
    pub fn ready_wake(
        &mut self,
        now: u64,
        home: HomeId,
        make: bool,
    ) -> ReadyWake {
        if self.wakes_on_ready() {
            return ReadyWake::Now;
        }
        let recent = self
            .credit_rechecked
            .is_some_and(|at| now.saturating_sub(at) < Self::CREDIT_RECHECK_MS);
        let reading = !self.read_wakes.is_empty();
        if recent && !reading {
            return ReadyWake::Skip;
        }

        // The read under way, or the one this starts, wakes `home` too.
        *self.read_wakes.entry(home).or_default() |= make;
        if recent {
            return ReadyWake::Skip;
        }
        self.credit_rechecked = Some(now);
        ReadyWake::AfterRead
    }

    /// Ends the credit's read again that [`Self::ready_wake`] started: the
    /// cloud homes it wakes, each with whether to make it a computer, if the
    /// account may spend.
    pub fn take_read_wakes(&mut self) -> BTreeMap<HomeId, bool> {
        let homes = std::mem::take(&mut self.read_wakes);
        if self.wakes_on_ready() {
            homes
        } else {
            BTreeMap::new()
        }
    }

    /// Whether focus, a request of the user's, or a routine may wake a cloud
    /// home: unless the credit shown, kept or read, says the account may
    /// spend nothing on a wake ([`Credits::wakes`]), and not while a wake
    /// refused for want of credit stands. Before any credit is shown, it
    /// may. A wake the server refuses for want of credit shows as the
    /// credit does.
    pub fn wakes_on_ready(&self) -> bool {
        let wakes = |credits: &Credits| credits.wakes(self.without_computer);
        let spends = self.shown_credits().is_none_or(wakes);
        spends && self.refused_wake.is_none()
    }

    /// What a read of the account that found `credits` does with them, as
    /// they show the free tier's pause for want of a sign-in, which a mint
    /// ends: before a mint for the pause got a token, it takes nothing of
    /// them, and mints one unless a mint is under way. The mint is to end
    /// with [`Self::sign_in_mint_ended`].
    pub fn sign_in_read(&mut self, credits: &Credits) -> SignInRead {
        if self.sign_in_takes(credits) {
            return SignInRead::Takes;
        }
        match self.sign_in_mint {
            SignInMint::Idle => {
                self.sign_in_mint = SignInMint::Minting;
                SignInRead::Mints
            }
            SignInMint::Minting | SignInMint::Minted => SignInRead::Waits,
        }
    }

    /// The mint that [`Self::sign_in_read`] asked for got a token, if
    /// `minted`, else failed, so that the next read that finds the pause
    /// mints again. A read meanwhile that found the pause ended stands.
    pub fn sign_in_mint_ended(&mut self, minted: bool) {
        if self.sign_in_mint == SignInMint::Minting {
            self.sign_in_mint = match minted {
                true => SignInMint::Minted,
                false => SignInMint::Idle,
            };
        }
    }

    /// Whether a read that found `credits` takes them: unless they show the
    /// free tier's pause for want of a sign-in before a mint for it got a
    /// token. One that finds no pause has the next pause minted for.
    fn sign_in_takes(&mut self, credits: &Credits) -> bool {
        if !credits.waits_for_sign_in() {
            self.sign_in_mint = SignInMint::Idle;
            return true;
        }
        self.sign_in_mint == SignInMint::Minted
    }

    /// Takes the credit as a read found it, to keep if it changed the one
    /// shown. A wake refused for want of credit stands until a read finds
    /// that a wake may spend more than the first read after the refusal
    /// found ([`Credits::wake_micro`]). Then each home the refusal failed
    /// shows asleep again.
    ///
    /// Once a wake may spend and no refusal stands, the home focus
    /// wakes is woken, as are the cloud homes a request of the user's waits
    /// on, as a send while the account could spend nothing does: each if a
    /// refusal that failed it just ended, or all if the read before, or the
    /// kept one, found the account could spend nothing, as before its plan
    /// was paid. If this session's read before found so, not the kept one,
    /// and this one finds credit beyond the free tier's day's, as when the
    /// plan is paid while the app is open, so is [`Self::paid_home`],
    /// whatever focus is on. The day's credits coming back, as at the day's
    /// reset, wake only the homes that focus and the user's requests wake.
    pub fn read_credit(&mut self, credits: Credits) -> CreditRead {
        let without_computer = self.without_computer;
        let spendable = credits.wake_micro(without_computer);
        let spends = credits.wakes(without_computer);
        let out = |credits: &Credits| !credits.wakes(without_computer);
        let paid = self.credits.as_ref().is_some_and(out)
            && credits.spendable_micro > 0;
        let shown = self.shown_credits();
        let was_out = shown.is_some_and(out);
        let keep = (shown != Some(&credits)).then(|| credits.clone());
        self.kept_credits = None;
        self.credits = Some(credits);
        if let Some(paying) = &mut self.paying {
            paying.credit_read();
        }
        let mut asleep = Vec::new();
        match self.refused_wake {
            Some(RefusedWake::Unread) =>
                self.refused_wake = Some(RefusedWake::At(spendable)),
            Some(RefusedWake::At(at)) if spendable > at => {
                self.refused_wake = None;
                asleep = self
                    .home_states
                    .iter_mut()
                    .filter(|(_, state)| {
                        matches!(
                            state,
                            HomeState::Failed { error }
                                if error.kind == ErrorKind::NoCredit
                        )
                    })
                    .map(|(home, state)| {
                        *state = HomeState::Asleep;
                        *home
                    })
                    .collect();
            }
            _ => (),
        }
        let ended = |home: &HomeId| was_out || asleep.contains(home);
        let wake = match spends && self.refused_wake.is_none() {
            true => self
                .focused_home()
                .into_iter()
                .chain(self.awaited_homes())
                .filter(ended)
                .chain(paid.then(|| self.paid_home()).flatten())
                .collect(),
            false => BTreeSet::new(),
        };
        CreditRead { asleep, keep, wake }
    }

    /// The cloud home that paying for the plan wakes: the focused home if it
    /// is one, else the first that isn't retired.
    fn paid_home(&self) -> Option<HomeId> {
        let clouds = self
            .homes()
            .into_iter()
            .filter(|h| !h.retired && *h.home_kind == LogHomeKind::Cloud)
            .map(|h| h.home)
            .collect::<Vec<_>>();
        let focused = self.focused_home().filter(|home| clouds.contains(home));
        focused.or(clouds.first().copied())
    }

    /// The cloud homes whose answer a request of the user's waits on. A
    /// routine's run or try is its home's own request, so it waits on none.
    pub fn awaited_homes(&self) -> Vec<HomeId> {
        let logged = self
            .model
            .homes()
            .flat_map(|home| self.model.pending(&home.home))
            .filter(|pending| {
                pending.routine().is_none() && awaits_answer(&pending.request)
            })
            .map(|pending| pending.home);
        let outbox = self.outbox.iter().filter_map(|mine| {
            let Body::Request { home, request, .. } = &mine.record.body else {
                return None;
            };
            awaits_answer(request).then_some(*home)
        });
        let cloud = |home: &HomeId| {
            let found = self.home(home);
            found.is_some_and(|found| *found.home_kind == LogHomeKind::Cloud)
        };
        logged.chain(outbox).filter(cloud).collect()
    }

    /// The home of the composer in `chat`, or in a new chat's, with the chat
    /// if any; `None` if a new chat has nowhere to go.
    pub fn composer_home(
        &self,
        chat: Option<&str>,
    ) -> Result<Option<(HomeId, Option<ChatId>)>, ErrorView> {
        let Some(chat) = chat else {
            return Ok(self.new_chat_home().map(|home| (home, None)));
        };
        let (chat, home) = self.known_chat_home(chat)?;
        Ok(Some((home, Some(chat))))
    }

    /// Whether a keystroke or a click in `home`'s composer wakes it again,
    /// which only a cloud home known to be asleep does. One whose state is
    /// unknown shows asleep too, but isn't known to be. The model's cache
    /// went cold while the home slept, so such a wake arms `typing` again,
    /// unless one is held for the home already.
    pub fn rewake(&mut self, home: HomeId) -> bool {
        if self.home_states.get(&home) != Some(&HomeState::Asleep) {
            return false;
        }
        let held = matches!(
            self.typing,
            TypingHint::Held { home: held, .. } if held == home
        );
        if !held {
            self.typing = TypingHint::Armed;
        }
        true
    }

    /// Whether cloud home `home`, asleep, is to be woken for a turn of the
    /// user's that waits on it: a request for one that the home hasn't
    /// answered, in the log or the outbox, as when its computer went to
    /// sleep mid-turn. Once for the newest such request, so that a home
    /// asleep again under it stays asleep until the user acts. A routine's
    /// turn is its home's own, which the home's alarm goes on with.
    pub fn wake_for_turn(&mut self, home: HomeId) -> bool {
        let logged = self
            .model
            .pending(&home)
            .filter(|pending| {
                pending.routine().is_none() && pending.request.is_turn()
            })
            .max_by_key(|pending| pending.seq)
            .map(|pending| pending.re);
        // The outbox's are newer than the log's.
        let outbox = self.outbox.iter().rev().find_map(|mine| {
            let record = &mine.record;
            let Body::Request {
                home: to, request, ..
            } = &record.body
            else {
                return None;
            };
            (*to == home && request.is_turn()).then(|| record.as_ref())
        });
        let Some(newest) = outbox.or(logged) else {
            return false;
        };
        self.turn_wakes.insert(home, newest) != Some(newest)
    }

    /// Holds the user's stop of `chat`, naming the chat's newest turn
    /// request unanswered, if it has one, until that request ends. Returns
    /// whether it held one.
    pub fn hold_stop(&mut self, chat: ChatId) -> bool {
        let newest = self.newest_turn(chat, false);
        if let Some(turn) = newest
            && self.held_stop(&chat) != Some(turn)
        {
            self.held_stops.insert(
                chat,
                HeldStop {
                    turn,
                    may_send_unscoped: true,
                },
            );
        }
        newest.is_some()
    }

    /// `chat`'s newest turn request unanswered: of those the log has, if
    /// `logged`, else of the outbox's too.
    pub fn newest_turn(&self, chat: ChatId, logged: bool) -> Option<RecordRef> {
        self.unanswered()
            .filter(|asked| asked.request.is_turn() && asked.chat == Some(chat))
            .filter(|asked| !logged || asked.seq.is_some())
            .last()
            .map(|asked| asked.re)
    }

    /// Whether `chat` ends at a turn cut off, with no turn asked for since,
    /// here or on another device.
    pub fn ends_cut(&self, chat: ChatId) -> bool {
        let head = self.model.chat(&chat).map(|chat| chat.head);
        let end = head.and_then(|head| self.turn_end(chat, head));
        end.is_some_and(|end| end.outcome == TurnOutcome::Cut)
            && self.newest_turn(chat, false).is_none()
    }

    /// Sends a due Stop. A retry requires a home that honors the name.
    pub(crate) fn send_held_stop(
        &mut self,
        chat: ChatId,
        turn: RecordRef,
        through: bool,
        send: impl FnOnce() -> bool,
    ) -> bool {
        if self.stop_due(&chat) != Some(turn) {
            return false;
        }
        let held = self.held_stops.get_mut(&chat).expect("Due Stop");
        if (!through && !held.may_send_unscoped) || !send() {
            return false;
        }
        held.may_send_unscoped = false;
        true
    }

    /// The stops to send as `home`'s session opens: each held for one of
    /// its chats whose request the log has, with that request.
    pub fn stops_due(&self, home: HomeId) -> Vec<(ChatId, RecordRef)> {
        let chats = self.held_stops.keys();
        let ours = chats.filter(|chat| self.chat_home(chat) == Some(home));
        ours.filter_map(|&chat| Some((chat, self.stop_due(&chat)?)))
            .collect()
    }

    /// The request that the stop held for `chat` names, if it may go to its
    /// home's session: the log has the request.
    pub fn stop_due(&self, chat: &ChatId) -> Option<RecordRef> {
        let held = self.held_stop(chat)?;
        let logged =
            self.outbox.iter().all(|mine| mine.record.as_ref() != held);
        logged.then_some(held)
    }

    /// The request that the user's stop of `chat` names, while the stop is
    /// held.
    pub fn held_stop(&self, chat: &ChatId) -> Option<RecordRef> {
        let held = self.held_stops.get(chat)?.turn;
        (!Self::stop_ended(&self.model, chat, &held)).then_some(held)
    }

    /// Lets go of the stops whose requests have ended.
    fn let_go_stops(&mut self) {
        let model = &self.model;
        self.held_stops
            .retain(|chat, held| !Self::stop_ended(model, chat, &held.turn));
    }

    /// Whether the request that a stop of `chat` names has ended: the model
    /// read it, and has it open no longer, as answered, refused, or
    /// cancelled with its chat or home.
    fn stop_ended(model: &Model, chat: &ChatId, re: &RecordRef) -> bool {
        let read = re.n < model.next_n(&re.writer);
        read && !model.open_turn(chat).any(|pending| pending.re == *re)
    }

    /// The home that focus wakes: the open chat's, or where a new chat goes.
    pub fn focused_home(&self) -> Option<HomeId> {
        let open = self.open.as_ref().and_then(|chat| self.chat_home(chat));
        open.or_else(|| self.new_chat_home())
    }

    /// What a refusal for want of credit tells the user, as the account
    /// stands now. Each refusal has the credit read again, which says why.
    /// Only a wake may start Cloud without its computer, so while other
    /// credit is left, the words say that the computer's credits are spent,
    /// on any client.
    pub fn no_credit(&self) -> ErrorView {
        let credits = self.shown_credits();
        let why = credits.and_then(|credits| credits.why_out(false));
        let balance_micro = credits.map_or(0, |credits| credits.balance_micro);
        let free = credits.and_then(|credits| credits.free.as_ref());
        let pays = credits.map_or(self.pays, |credits| credits.pays(self.pays));
        ErrorView::no_credit(why, balance_micro, free, pays)
    }

    const FREE_INTERRUPTION: &str =
        "Your free credits ran out before this reply was done.";

    /// The credit read can lag the charge. If it still shows credit,
    /// infer a daily limit only when this home could spend nothing but
    /// the day's credits.
    fn turn_spent_day(&self, home: Option<HomeId>) -> bool {
        let Some(credits) = self.shown_credits() else {
            return false;
        };
        let spends_day = home.is_some_and(|home| {
            !self.is_cloud(&home) || self.homes_without_computer.contains(&home)
        });
        match credits.why_out(false) {
            Some(WhyOut::DaySpent) => true,
            None | Some(WhyOut::ComputerSpent) =>
                spends_day && credits.wakes_without_computer(),
            Some(_) => false,
        }
    }

    /// A turn's current refusal. Once the account can spend beyond the
    /// day's credits, only the interruption recorded at the ack remains.
    pub fn turn_no_credit(&self, home: Option<HomeId>) -> Option<String> {
        let credits = self.shown_credits()?;
        if credits.wakes(false) {
            return None;
        }
        if !self.turn_spent_day(home) {
            return Some(self.no_credit().message);
        }
        let pays = credits.pays(self.pays);
        let ask = match WhyOut::DaySpent.asks(pays) {
            true => ", or start the plan to go on",
            false => "",
        };
        let interrupted = Self::FREE_INTERRUPTION;
        Some(format!("{interrupted} More arrive each day{ask}."))
    }

    /// The account's credit and plan, once read or as kept, with the
    /// payment, the portal's page, the flow that connects a wallet and the
    /// change shown.
    pub fn credits_view(&self) -> Option<CreditsView> {
        let credits = self.shown_credits()?;
        Some(CreditsView {
            payment: self.paying.as_ref().map(|paying| paying.view(credits)),
            portal: self.portal.clone(),
            connect: self.connecting.as_ref().map(Connecting::view),
            changing: self.changing,
            ..credits.view(self.pays, self.without_computer)
        })
    }

    /// The credit to show: this session's last read, or else the kept one.
    pub fn shown_credits(&self) -> Option<&Credits> {
        self.credits.as_ref().or(self.kept_credits.as_ref())
    }

    /// Shows a flow that connects a wallet `by`, new or in the place of the
    /// one it `replaces`, as `state`, in the place of the flow shown, which
    /// stops it; returns the `n` that names it.
    pub fn start_connect(
        &mut self,
        by: ConnectBy,
        replaces: Option<i64>,
        flow_id: Option<String>,
        state: ConnectState,
    ) -> u64 {
        self.connects += 1;
        let n = self.connects;
        self.connecting = Some(Connecting {
            n,
            by,
            replaces,
            flow_id,
            state,
            wallet: None,
        });
        n
    }

    /// Flow `n`, the server's `flow_id`, opened at `link`, while it is
    /// shown. Returns whether it is.
    pub fn connect_opened(
        &mut self,
        n: u64,
        flow_id: String,
        link: String,
        expires_at: u64,
    ) -> bool {
        let Some(connecting) = self.connecting_mut(n) else {
            return false;
        };
        connecting.flow_id = Some(flow_id);
        let link = Secret::new(link);
        connecting.state = ConnectState::Open { link, expires_at };
        true
    }

    /// Ends flow `n` as `state`, while it is shown.
    pub fn connect_ended(&mut self, n: u64, state: ConnectState) {
        if let Some(connecting) = self.connecting_mut(n) {
            connecting.state = state;
        }
    }

    /// Ends flow `n` connected, while it is shown, with the wallet that
    /// the server `named`, else the one it connected in the account as
    /// read since: the one it `replaces` if that is still there, else the
    /// newest.
    pub fn wallet_connected(&mut self, n: u64, named: Option<i64>) {
        let Some(replaces) = self.connecting_mut(n).map(|c| c.replaces) else {
            return;
        };
        let credits = self.credits.as_ref();
        let wallets = credits.map_or(&[][..], |c| &c.methods.wallets);
        let replaced =
            replaces.filter(|id| wallets.iter().any(|wallet| wallet.id == *id));
        let newest = wallets
            .iter()
            .max_by_key(|wallet| (wallet.connected_at, wallet.id))
            .map(|wallet| wallet.id);
        let wallet = named.or(replaced).or(newest);
        if let Some(connecting) = self.connecting_mut(n) {
            connecting.state = ConnectState::Connected;
            connecting.wallet = wallet;
        }
    }

    /// Whether flow `n` is shown, and waits for the server's word.
    pub fn follows_connect(&self, n: u64) -> bool {
        let connecting = self.connecting.as_ref().filter(|c| c.n == n);
        connecting.is_some_and(|connecting| {
            matches!(
                connecting.state,
                ConnectState::Open { .. } | ConnectState::Completing
            )
        })
    }

    /// Shows the computer of `link`, as `lexebot login` showed it, in the
    /// place of the one shown, which stops it. Unless the link isn't valid,
    /// reads what the computer asks once the account follows the log, or
    /// ends the flow if that takes longer than the flow can last.
    pub fn open_attach(&mut self, link: &Secret) -> Vec<Effect> {
        self.attaches += 1;
        let n = self.attaches;
        let Some(secret) = AttachSecret::from_link(link.expose()) else {
            self.attaching = Some(Attaching {
                n,
                state: AttachState::Expired,
                held: None,
            });
            return Vec::new();
        };
        self.attaching = Some(Attaching {
            n,
            state: AttachState::Opening,
            held: Some(Held::Link(secret)),
        });
        match self.sync {
            SyncState::Live => self.open_held_link().into_iter().collect(),
            _ => vec![Effect::AttachDeadline { n }],
        }
    }

    /// Reads what the computer asks, if the flow shown holds its link.
    fn open_held_link(&mut self) -> Option<Effect> {
        let attaching = self.attaching.as_mut()?;
        let is_link = |held: &mut Held| matches!(held, Held::Link(_));
        let Some(Held::Link(secret)) = attaching.held.take_if(is_link) else {
            return None;
        };
        let n = attaching.n;
        Some(Effect::OpenAttach { n, secret })
    }

    /// Ends flow `n` as run out if it still holds its link.
    pub fn attach_held_out(&mut self, n: u64) {
        if let Some(attaching) = self.attaching_mut(n)
            && matches!(attaching.held, Some(Held::Link(_)))
        {
            attaching.state = AttachState::Expired;
            attaching.held = None;
        }
    }

    /// Flow `n`'s computer asks to be added, as `asking` says, while it is
    /// shown.
    pub fn attach_asking(&mut self, n: u64, asking: Asking) {
        if let Some(attaching) = self.attaching_mut(n) {
            attaching.state = AttachState::Asking {
                name: asking.name.clone(),
            };
            attaching.held = Some(Held::Asking(asking));
        }
    }

    /// The user's tap to add the computer that asks, as an effect that
    /// replies to it.
    pub fn approve_attach(&mut self) -> Result<Vec<Effect>, ErrorView> {
        let no_one = || {
            ErrorView::new(
                ErrorKind::Other,
                "No computer is asking to be added",
            )
        };
        let attaching = self.attaching.as_mut().ok_or_else(no_one)?;
        let is_asking = |held: &mut Held| matches!(held, Held::Asking(_));
        let Some(Held::Asking(asking)) = attaching.held.take_if(is_asking)
        else {
            return Err(no_one());
        };
        attaching.state = AttachState::Waiting {
            name: asking.name.clone(),
        };
        let n = attaching.n;
        Ok(vec![Effect::ApproveAttach { n, asking }])
    }

    /// Shows flow `n` as `state`, while it is shown.
    pub fn attach_moved(&mut self, n: u64, state: AttachState) {
        if let Some(attaching) = self.attaching_mut(n) {
            attaching.state = state;
        }
    }

    /// Whether flow `n` is shown.
    pub fn follows_attach(&self, n: u64) -> bool {
        self.attaching.as_ref().is_some_and(|a| a.n == n)
    }

    fn attaching_mut(&mut self, n: u64) -> Option<&mut Attaching> {
        self.attaching.as_mut().filter(|attaching| attaching.n == n)
    }

    fn connecting_mut(&mut self, n: u64) -> Option<&mut Connecting> {
        self.connecting
            .as_mut()
            .filter(|connecting| connecting.n == n)
    }

    /// Why `pay_plan` `by` is refused here, as the server would refuse it,
    /// if it is: the plan is paid for, or `by` can't pay for it.
    pub fn pay_plan_refusal(&self, by: PayWith) -> Option<ErrorView> {
        self.credits_refusal(|credits| match credits.paid_for() {
            true => Some("The plan is paid for already.".to_owned()),
            false => credits.pay_with_refusal(by, false),
        })
    }

    /// Why `buy_credits` of `cents` `by` is refused here, as the server
    /// would refuse it, if it is: the plan isn't active, or `cents` is out
    /// of the offer's bounds, or `by` can't pay for extra credits.
    pub fn buy_credits_refusal(
        &self,
        cents: i64,
        by: PayWith,
    ) -> Option<ErrorView> {
        self.credits_refusal(|credits| {
            let refusal = credits.top_up_refusal(cents);
            refusal.or_else(|| credits.pay_with_refusal(by, true))
        })
    }

    /// Why `set_plan_method` `by` is refused here, as the server would
    /// refuse it, if it is: the plan isn't paid for, or `by` can't pay for
    /// it.
    pub fn plan_method_refusal(&self, by: PayWith) -> Option<ErrorView> {
        self.credits_refusal(|credits| match credits.paid_for() {
            true => credits.pay_with_refusal(by, false),
            false => Some(
                "The plan's payment method can change only while the plan \
                 is paid for."
                    .to_owned(),
            ),
        })
    }

    /// Why `retry_plan` is refused here, as the server would refuse it, if
    /// it is: nothing is due.
    pub fn retry_plan_refusal(&self) -> Option<ErrorView> {
        self.credits_refusal(|credits| {
            let due = credits.due();
            due.is_none()
                .then(|| "Nothing is due on the plan.".to_owned())
        })
    }

    /// Why `add_card` is refused here, as the server would refuse it, if it
    /// is: a card is saved, which its user changes at Stripe.
    pub fn add_card_refusal(&self) -> Option<ErrorView> {
        self.credits_refusal(|credits| {
            let saved = "A card is saved already. Change it on Stripe's page.";
            credits.methods.card.is_some().then(|| saved.to_owned())
        })
    }

    /// A refusal of what `refusal` refuses, in words for the user, of the
    /// credit this session read; all is refused until it is read.
    fn credits_refusal(
        &self,
        refusal: impl FnOnce(&Credits) -> Option<String>,
    ) -> Option<ErrorView> {
        let message = match &self.credits {
            Some(credits) => refusal(credits)?,
            None => "Your account hasn't loaded yet. Try again in a moment."
                .to_owned(),
        };
        Some(ErrorView::new(ErrorKind::Other, message))
    }

    /// Payment `n`'s state, while it is shown.
    pub fn payment_state(&self, n: u64) -> Option<&PaymentState> {
        let paying = self.paying.as_ref().filter(|paying| paying.n == n);
        paying.map(|paying| &paying.state)
    }

    /// Payment `n` is asked of the server again, while it is shown: a read
    /// of the credit before shows nothing of it. Returns whether it was
    /// asked before.
    pub fn payment_asked(&mut self, n: u64) -> bool {
        let Some(paying) = self.paying.as_mut().filter(|p| p.n == n) else {
            return false;
        };
        paying.read_since = false;
        std::mem::replace(&mut paying.asked, true)
    }

    /// Whether payment `n`, a retry of what the plan owes about to be
    /// asked again, needs no ask, as the credit read since finds nothing
    /// due. If the plan is active, it shows paid, through the plan's new
    /// end; else as failed, as nothing is due to pay.
    pub fn retry_settled(&mut self, n: u64) -> bool {
        let Some(plan) = self.credits.as_ref().and_then(|c| c.plan.as_ref())
        else {
            return false;
        };
        if plan.due.is_some() {
            return false;
        }
        let state = match plan.state {
            api::PlanState::Active => PaymentState::Paid {
                paid_until: Some(plan.paid_until),
            },
            _ => {
                let error = "Nothing is due on the plan.";
                PaymentState::failed(ErrorView::new(ErrorKind::Other, error))
            }
        };
        self.show_payment(n, state);
        true
    }

    /// Shows `top_up`, a charge of the wallet that this device kept as
    /// unanswered, as `unconfirmed`.
    pub fn kept_top_up(&mut self, top_up: TopUpRequest) {
        self.payments += 1;
        self.paying = Some(Paying {
            n: self.payments,
            purchase: Purchase::TopUp(top_up),
            payment: None,
            state: PaymentState::Unconfirmed { cant_check: false },
            read_since: false,
            asked: true,
        });
    }

    /// Takes the server's word on payment `n`, from its start or a read,
    /// while it is shown. Returns whether that settled it paid.
    pub fn payment_read(&mut self, n: u64, payment: Payment) -> bool {
        let Some(paying) = self.paying.as_mut().filter(|paying| paying.n == n)
        else {
            return false;
        };
        let state = helpers::payment_state(&payment);
        let paid = matches!(state, PaymentState::Paid { .. })
            && !matches!(paying.state, PaymentState::Paid { .. });
        paying.state = state;
        paying.payment = Some(payment);
        paid
    }

    /// Shows payment `n` as `state`, while it is shown.
    pub fn show_payment(&mut self, n: u64, state: PaymentState) {
        if let Some(paying) =
            self.paying.as_mut().filter(|paying| paying.n == n)
        {
            paying.state = state;
        }
    }

    pub fn settings_view(&self) -> SettingsView {
        let (deposit, earlier_deposits) = self.deposit_views();
        let settings = self.settings();
        let settings = settings.as_deref();
        let model = settings.and_then(|s| s.model.as_ref());
        let effort = settings.and_then(|s| s.effort.as_ref());
        let mode = settings.map_or(Mode::default(), |s| *s.mode);
        let mode = helpers::approval_mode(mode);
        let send = settings.map_or(LogSendMode::default(), |s| *s.send);
        let build = version::VERSION;
        SettingsView {
            model: model.map(|model| model.0.clone()),
            model_fixed: settings.is_some_and(|s| s.model_fixed),
            new_chat_model: self.turn_model(None),
            effort: effort.map(|effort| effort.0.clone()),
            effort_fixed: settings.is_some_and(|s| s.effort_fixed),
            new_chat_effort: self.turn_effort(None, effort),
            mode,
            send: SendView::new(helpers::send_mode(send), mode),
            memory: settings.is_none_or(|s| s.memory),
            loading: !self.read_to_end(),
            pending: self.settings_pending(),
            about: self.about_view(),
            deposit,
            earlier_deposits,
            verification: self.verification_view(),
            version: format!("lexe.bot {build}"),
            privacy: self.privacy_view(),
            overview: None,
        }
    }

    /// The copies of the cloud home's key that live as of
    /// [`DepositCheck::now`]: the pin's on the key host offered now, if it
    /// holds one, and the earlier copies, on key hosts out of reach. A
    /// check's record counts before the log takes it, as the check ended
    /// with the copy left or taken back.
    fn deposit_views(&self) -> (DepositView, Vec<EarlierDepositView>) {
        let check = &self.deposit_check;
        let live = self.deposits().into_iter().filter_map(|deposit| {
            let held = deposit.held.as_ref()?;
            let expires_at = held.expires_at_secs;
            (expires_at > check.now).then_some((deposit, expires_at))
        });
        let mut live = live.collect::<Vec<_>>();

        // The latest copy is the pin's, unless the key host offered now is
        // another, which makes it an earlier copy too.
        let offered = |cert_key: &Vec<u8>| {
            check
                .offered
                .as_ref()
                .is_none_or(|offered| offered == cert_key)
        };
        let pin =
            live.pop_if(|(deposit, _)| offered(&deposit.key_host.cert_key));
        let earlier = live
            .into_iter()
            .map(|(_, expires_at)| EarlierDepositView { expires_at });
        let earlier = earlier.collect::<Vec<_>>();

        let cloud = self
            .homes()
            .into_iter()
            .any(|h| !h.retired && *h.home_kind == LogHomeKind::Cloud);
        let working = check.working.is_some();
        let not_kept = |reason| DepositView::NotKept { reason };
        let deposit = match (pin, check.opened) {
            // A check leaves the copy again only past half its life, so the
            // copy shows kept while that check runs.
            (Some((_, expires_at)), _) => DepositView::Kept { expires_at },
            _ if !cloud => DepositView::NoCloudHome,
            // With no copy, a check leaves one only if this device saw the
            // disk open, so until it knows, the line says nothing.
            (None, None) if working => DepositView::Checking,
            (None, Some(true)) if working => DepositView::Working,
            // A disk never opened opens in a wake of this device's.
            (None, Some(false)) if check.waking => DepositView::Working,
            (None, Some(false)) => not_kept(NotKeptReason::NeverOpened),
            (None, _) => match &check.failed {
                Some(error) => not_kept(NotKeptReason::Failed {
                    error: error.clone(),
                }),
                None => not_kept(NotKeptReason::Waiting),
            },
        };
        (deposit, earlier)
    }

    /// The credit history, if a UI opened it.
    pub fn credit_history_view(&self) -> Option<CreditHistoryView> {
        let history = self.credit_history.as_ref()?;
        Some(CreditHistoryView {
            credits: self.credits_view(),
            entries: history.entries.clone(),
            more: history.next.is_some(),
            loading: history.loading,
            error: history.error.clone(),
        })
    }

    /// Starts a read of the credit history from the top: its name.
    pub fn read_credits(&mut self) -> u64 {
        let history = self.credit_history.get_or_insert_with(Default::default);
        history.start_read()
    }

    /// Starts a read of the credit history's next page: its name, and the
    /// page's `before`. `None` without a next page, or while one is read.
    pub fn read_more_credits(&mut self) -> Option<(u64, String)> {
        let history = self.credit_history.as_mut()?;
        let before = history.next.clone().filter(|_| !history.loading)?;
        Some((history.start_read(), before))
    }

    /// Takes what read `read` of the credit history got, unless another read
    /// overtook it. Only the first page's balance counts: a later page's is
    /// older than the first's, or the account's since, which is taken as
    /// [`Self::read_credit`] takes it, unless it shows the free tier's pause
    /// for want of a sign-in before a mint for it got a token
    /// ([`Self::sign_in_read`]), which only a read of the account asks for.
    pub fn credits_read(
        &mut self,
        read: u64,
        first: bool,
        page: Result<CreditsResponse, ErrorView>,
    ) -> CreditRead {
        let Some(history) = self.credit_history.as_mut() else {
            return CreditRead::default();
        };
        if history.read != read {
            return CreditRead::default();
        }
        history.loading = false;
        let page = match page {
            Ok(page) => page,
            Err(error) => {
                history.error = Some(error);
                return CreditRead::default();
            }
        };
        let credits = first.then(|| Credits::from(&page));
        if first {
            history.entries.clear();
        }
        let entries = page.entries.iter().map(helpers::credit_entry);
        history.entries.extend(entries);
        history.next = page.next;
        credits
            .filter(|credits| self.sign_in_takes(credits))
            .map(|credits| self.read_credit(credits))
            .unwrap_or_default()
    }

    /// `name`, cleaned for a bot's, or refused if nothing is left of it.
    pub fn bot_name(name: &str) -> Result<String, ErrorView> {
        text::label(name, Routine::MAX_NAME_CHARS).ok_or_else(|| {
            ErrorView::new(ErrorKind::Other, "A bot's name can't be empty")
        })
    }

    /// `chat`'s title and bot as a view shows them, given its logged
    /// `title`. While `set_bot` requests about it wait, they show as they
    /// ask, with the bot pending; otherwise they show as the log has them.
    fn titled_bot(
        &self,
        chat: ChatId,
        title: String,
    ) -> (String, Option<BotView>) {
        let bot = self.model.bot(&chat);
        let mut name = None;
        let mut pin = bot.and_then(|bot| bot.pin);
        let mut last = None;
        for asked in self.asked_bots(chat) {
            name = asked.name.or(name);
            // As the home does, a bot keeps its pin unless asked otherwise.
            let pinned =
                asked.ghost.is_some() && asked.pin.unwrap_or(pin.is_some());
            pin = pinned.then(|| pin.unwrap_or(asked.at));
            last = Some((asked.at, asked.ghost));
        }
        let Some((at, ghost)) = last else {
            let bot = bot.map(|bot| BotView::of(&bot.ghost, bot.since, pin));
            return (title, bot);
        };
        let named = name.and_then(|name| Self::bot_name(name).ok());
        let since = bot.map_or(at, |bot| bot.since);
        let bot = ghost.map(|ghost| BotView {
            pending: true,
            ..BotView::of(ghost, since, pin)
        });
        (named.unwrap_or(title), bot)
    }

    /// The ghost a `set_bot` for `chat` asks for: `color` and `shape` where
    /// given, and otherwise the bot's, as last asked for or logged, or for a
    /// chat that is no bot, the suggested ghost's.
    pub fn asked_ghost(
        &self,
        chat: ChatId,
        color: Option<GhostColor>,
        shape: Option<GhostShape>,
    ) -> Ghost {
        let shown = match self.asked_bots(chat).last() {
            Some(asked) => asked.ghost,
            None => self.model.bot(&chat).map(|bot| &bot.ghost),
        };
        let mut asked =
            shown.cloned().unwrap_or_else(|| self.suggested_ghost());
        if let Some(color) = color {
            asked.color = ghost::GhostColor::from(color).into();
        }
        if let Some(shape) = shape {
            asked.shape = ghost::GhostShape::from(shape).into();
        }
        asked
    }

    /// The ghost a picker suggests for a new bot, beside the log's bots
    /// except those that asks make chats again.
    fn suggested_ghost(&self) -> Ghost {
        let ending = self.ending_bots();
        let bots = self.model.bots().filter(|bot| !ending.contains(&bot.chat));
        Ghost::suggest(bots.map(|bot| &bot.ghost))
    }

    /// The `set_bot` requests about `chat` not yet answered, in order.
    fn asked_bots(&self, chat: ChatId) -> impl Iterator<Item = AskedBot<'_>> {
        self.unanswered()
            .filter(move |asked| asked.chat == Some(chat))
            .filter_map(|asked| match asked.request {
                Request::SetBot { name, ghost, pin } => Some(AskedBot {
                    at: asked.at,
                    name: name.as_deref(),
                    ghost: ghost.as_ref(),
                    pin: *pin,
                }),
                _ => None,
            })
    }

    /// The bots that asks make chats again: each a bot, in the log or by an
    /// earlier ask, when asked to be a chat again.
    fn ending_bots(&self) -> BTreeSet<ChatId> {
        let mut bots = BTreeMap::new();
        let mut ending = BTreeSet::new();
        for asked in self.unanswered() {
            let (Some(chat), Request::SetBot { ghost, .. }) =
                (asked.chat, asked.request)
            else {
                continue;
            };
            let is_bot = bots
                .entry(chat)
                .or_insert_with(|| self.model.bot(&chat).is_some());
            if *is_bot && ghost.is_none() {
                ending.insert(chat);
            }
            *is_bot = ghost.is_some();
        }
        ending
    }

    /// What a UI offers for bots' ghosts, if it shows bots.
    pub fn bots_view(&self) -> Option<BotsView> {
        if !self.bots {
            return None;
        }
        let free = self.suggested_ghost();
        let colors = ghost::GhostColor::OFFERED.iter().copied();
        let shapes = ghost::GhostShape::OFFERED.iter().copied();
        Some(BotsView {
            offered_colors: colors.filter_map(GhostColor::of).collect(),
            offered_shapes: shapes.filter_map(GhostShape::of).collect(),
            free_ghost: GhostView::of(&free).expect("Suggests offered ghosts"),
            max_name_chars: Routine::MAX_NAME_CHARS as u32,
        })
    }

    /// Every routine not deleted, as last asked for or written, at `now` in
    /// unix milliseconds. A bot that is deleted, or that an ask makes a
    /// chat again, takes its routines with it, as its home deletes them.
    pub fn routine_views(&self, now: u64) -> Vec<RoutineView> {
        let written = self.model.routines().map(|routine| (routine, false));
        let asked = self.unanswered().filter_map(|asked| match asked.request {
            Request::Routine(routine) => Some((routine, true)),
            _ => None,
        });
        let routines = written
            .chain(asked)
            .map(|(routine, pending)| (routine.id, (routine, pending)))
            .collect::<BTreeMap<_, _>>();
        let ending = self.ending_bots();
        let gone = |chat: ChatId| {
            let deleted =
                self.model.bot(&chat).is_none() || self.deleting(&chat);
            let bot_deleted = self.model.was_bot(&chat) && deleted;
            bot_deleted || ending.contains(&chat)
        };
        let routines = routines
            .into_values()
            .filter(|(r, _)| !r.deleted && !r.chat.is_some_and(gone));
        let running = self
            .unanswered()
            .filter_map(|asked| match asked.request {
                Request::RunRoutine { routine } => Some(*routine),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let view = |(routine, pending): (&Routine, bool)| {
            let done = self.done(routine);
            let posts = self.posts_to(routine);
            let next_makes =
                matches!(posts, RoutineChat::Same(SameChat::New(_)));
            RoutineView {
                id: routine.id.to_string(),
                home: routine.home.to_string(),
                schedule: match &*routine.schedule {
                    Schedule::At { at } => ScheduleView::At { at: *at },
                    Schedule::Cron { expr, tz } => ScheduleView::Cron {
                        expr: expr.clone(),
                        tz: tz.clone(),
                    },
                    Schedule::Unknown => ScheduleView::Unknown,
                },
                prompt: routine.prompt.clone(),
                name: routine.name.clone(),
                posts: posts.into(),
                chat_deleted: next_makes && routine.chat.is_some(),
                enabled: routine.enabled,
                done,
                auto: routine.auto,
                pending,
                running: running.contains(&routine.id),
                last_run: self.model.last_run(&routine.id),
                waiting: self.waiting(routine),
                missed: self.missed(routine, now),
                // A home with no computer leaves no alarm, and only a device
                // makes it one.
                waits_for_device: routine.enabled
                    && !done
                    && (self.has_no_computer(&routine.home)
                        || self.alarms.get(&routine.home).is_some_and(
                            |outcome| {
                                matches!(
                                    outcome,
                                    AlarmOutcome::NoDeposit
                                        | AlarmOutcome::NotOpened
                                )
                            },
                        )),
            }
        };
        routines.map(view).collect()
    }

    /// Every home but the retired, unless its deletion isn't done; none
    /// during the first sync.
    pub fn home_views(&self) -> Vec<HomeView> {
        if self.first_sync {
            return Vec::new();
        }
        let selected = self.new_chat_home();
        self.model
            .homes()
            .filter(|home| {
                !home.retired || self.deletions.contains_key(&home.home)
            })
            .filter_map(|home| {
                let kind = match *home.home_kind {
                    LogHomeKind::Cloud => HomeKind::Cloud,
                    LogHomeKind::Machine => HomeKind::Machine,
                    LogHomeKind::Unknown => return None,
                };
                let state = self.home_state(&home.home, kind);
                let files_gone_before = self
                    .deleted_desktops
                    .get(&home.home)
                    .filter(|deleted| deleted.replaced)
                    .map(|deleted| deleted.at);
                let disk = self.disks.get(&home.home).filter(|_| {
                    kind == HomeKind::Cloud
                        && !matches!(state, HomeState::NoComputer { .. })
                });
                let deletion =
                    (kind == HomeKind::Machine).then(|| DeletionView {
                        warning: helpers::deletion_warning(&home.name),
                        state: self.deletions.get(&home.home).cloned(),
                    });
                let sandbox = self.sandboxes.get(&home.home);
                Some(HomeView {
                    id: home.home.to_string(),
                    kind,
                    name: home.name.clone(),
                    selected: selected == Some(home.home),
                    state,
                    disk: disk.copied().map(DiskView::new),
                    deletion,
                    sandbox: sandbox.map(helpers::sandbox_view),
                    update: self.updates.get(&home.home).cloned(),
                    files_gone_before,
                    connections: self.connection_views(home.home),
                    connectors: self.connector_views(home.home),
                    connect: self.home_connect_view(home.home),
                    new_chat: self.new_chat_view(home.home),
                    files: self.home_files_view(home.home),
                    memory: self.memory_view(&home.home),
                    secrets: self.home_secrets_view(home.home),
                    level: self
                        .home_level(&home.home)
                        .map(PrivacyLevelView::of),
                    enclave: self
                        .models_check(&home.home)
                        .map(EnclaveCheckView::of),
                    lacks_effort: self.lacks_effort.contains(&home.home),
                    enforces_tee_only: self
                        .enforces_tee_only
                        .contains(&home.home),
                    shares_files: self.can_share_files(&home.home),
                    shares_snapshots: self.can_share_snapshots(&home.home),
                    file_share: self.file_share_view(&home.home),
                    incognito: self.can_start_incognito(&home.home),
                })
            })
            .collect()
    }

    /// The view of `home` halted for `why`, by the home's name and kind.
    fn halt_view(&self, home: &HomeId, why: &str) -> HaltView {
        let found = self.home(home);
        let name = found.map_or("This home", |found| found.name.as_str());
        let kind = match found.map(|found| *found.home_kind) {
            Some(LogHomeKind::Machine) => HomeKind::Machine,
            _ => HomeKind::Cloud,
        };
        HaltView::new(why, name, kind)
    }

    /// How `home`, of `kind`, shows: as it last showed while unheard, else
    /// as its state stands, halted, starting over, or with no computer.
    fn home_state(&self, home: &HomeId, kind: HomeKind) -> HomeState {
        let state = match self.unheard.get(home) {
            Some(shown) => shown.as_ref(),
            None => self.home_states.get(home),
        };
        let state = match (state, self.halts.get(home)) {
            (Some(HomeState::Online { .. }), _)
                if self.starting_over.contains_key(home) =>
                HomeState::Connecting,
            (Some(HomeState::Online { .. }), Some(why)) => HomeState::Halted {
                halt: self.halt_view(home, why),
            },
            (Some(HomeState::Failed { error }), _)
                if error.kind == ErrorKind::NoCredit =>
                HomeState::Failed {
                    error: self.no_credit(),
                },
            (Some(state), _) => state.clone(),
            (None, _) if kind == HomeKind::Cloud => HomeState::Asleep,
            (None, _) => HomeState::Offline,
        };
        match (state, self.deleted_desktops.get(home)) {
            (HomeState::Asleep, Some(deleted)) if !deleted.replaced =>
                HomeState::NoComputer {
                    deleted_at: deleted.at,
                    next: self.next_computer(),
                },
            (state, _) => state,
        }
    }

    /// What the user set about themselves, as this device has it. A home's
    /// agent writes what every device shows, so it shows the name as a
    /// label, and a zone only if it may be one.
    fn about_view(&self) -> AboutView {
        let entry = self.about().unwrap_or_default();
        let changed = |change: Option<Change>| {
            let Change { writer, at } = change?;
            let home = HomeId::from_array(writer.to_array());
            let by = match self.model.home(&home) {
                Some(_) => ChangeAuthor::Agent,
                None => ChangeAuthor::User,
            };
            Some(ChangeView { by, at })
        };
        AboutView {
            name: entry.about.shown_name(),
            max_name_chars: About::MAX_NAME_CHARS as u32,
            tz: entry.about.zone().map(str::to_owned),
            name_changed: changed(entry.name_changed),
            tz_changed: changed(entry.tz_changed),
        }
    }

    /// `home`'s memory, as this device has it.
    fn memory_view(&self, home: &HomeId) -> MemoryView {
        let memory = self.memory(home);
        let changed = memory.as_ref().and_then(|memory| memory.changed());
        let changed = changed.map(|change| ChangeView {
            by: match change.writer == WriterId::from(*home) {
                true => ChangeAuthor::Agent,
                false => ChangeAuthor::User,
            },
            at: change.at,
        });
        let (text, entries, len) = match &memory {
            Some(memory) => (
                memory.joined(),
                helpers::note_views(memory),
                memory.len() as u32,
            ),
            None => Default::default(),
        };
        MemoryView {
            can_edit: self.active_home(home).is_some()
                && !self.needs_pairing(home),
            text,
            entries,
            len,
            max_len: MAX_MEMORY_LEN as u32,
            changed,
        }
    }
}

/// The credit history read so far.
#[derive(Default)]
pub(crate) struct CreditHistory {
    pub entries: Vec<CreditEntryView>,
    /// The next page's `before`, as the server gave it, which is opaque.
    pub next: Option<String>,
    pub loading: bool,
    pub error: Option<ErrorView>,
    /// Names the last read, so that one it overtook changes nothing.
    pub read: u64,
}

impl CreditHistory {
    fn start_read(&mut self) -> u64 {
        self.read += 1;
        self.loading = true;
        self.error = None;
        self.read
    }
}

/// A payment this device started.
pub(crate) struct Paying {
    /// Names it, so that a task working for another changes nothing.
    pub n: u64,
    /// What it asked of the server, as it is asked again.
    pub purchase: Purchase,
    /// The server's word on it, once it answered, or on the payment under
    /// way that it waits on.
    pub payment: Option<Payment>,
    pub state: PaymentState,
    /// A read of the credit succeeded since it was last asked.
    pub read_since: bool,
    /// It was asked of the server, so that asking again may find it paid.
    pub asked: bool,
}

/// What a payment buys, as it is asked of the server.
#[derive(Clone, Debug)]
pub(crate) enum Purchase {
    /// The plan, by `pay_plan`.
    Plan(PlanCheckoutRequest),
    /// A charge of the wallet carries its idempotency key.
    TopUp(TopUpRequest),
    /// A card saved alone.
    Card(SaveCardRequest),
    /// What the plan owes, tried again by `pick`, the plan's then.
    Retry(MethodPick),
}

impl Purchase {
    pub fn method(&self) -> api::PayMethod {
        match self {
            Self::Plan(plan) => plan.method,
            Self::TopUp(top_up) => top_up.method,
            Self::Card(_) => api::PayMethod::Card,
            Self::Retry(pick) => pick.method,
        }
    }

    /// Whether it pays for the plan, so that once it fails, the plan's
    /// failure may have changed.
    pub fn for_plan(&self) -> bool {
        matches!(self, Self::Plan(_) | Self::Retry(_))
    }

    /// The wallet it charges, by its id, if it names one.
    pub fn wallet(&self) -> Option<i64> {
        match self {
            Self::Plan(plan) => plan.wallet,
            Self::TopUp(top_up) => top_up.wallet,
            Self::Card(_) => None,
            Self::Retry(pick) => pick.wallet,
        }
    }
}

impl Paying {
    /// Under way, so that another payment waits: starting, its page open,
    /// charging, unconfirmed or its invoice shown.
    pub fn under_way(&self) -> bool {
        matches!(
            self.state,
            PaymentState::Starting
                | PaymentState::Ready { .. }
                | PaymentState::Charging
                | PaymentState::Unconfirmed { .. }
                | PaymentState::Invoice { .. }
        )
    }

    /// Read while shown, as its page is open, its charge under way or its
    /// invoice shown.
    pub fn followed(&self) -> bool {
        matches!(
            self.state,
            PaymentState::Ready { .. }
                | PaymentState::Charging
                | PaymentState::Invoice { .. }
        )
    }

    /// The charge of the wallet for a top-up that the device keeps for it,
    /// as it was never answered.
    pub fn kept(&self) -> Option<&TopUpRequest> {
        match (&self.purchase, &self.state) {
            (Purchase::TopUp(top_up), PaymentState::Unconfirmed { .. })
                if top_up.idempotency_key.is_some() =>
                Some(top_up),
            _ => None,
        }
    }

    /// A read of the credit succeeded, which shows what it bought, if it
    /// was paid: an unconfirmed payment may now be dismissed.
    fn credit_read(&mut self) {
        self.read_since = true;
        if let PaymentState::Unconfirmed { cant_check } = &mut self.state {
            *cant_check = false;
        }
    }

    /// As shown beside `credits`, whose wallets name the one it charges.
    fn view(&self, credits: &Credits) -> PaymentView {
        let payment = self.payment.as_ref();
        let asked = match &self.purchase {
            Purchase::Plan(plan) => (PaymentPurpose::Plan, plan.method, None),
            Purchase::TopUp(top_up) =>
                (PaymentPurpose::TopUp, top_up.method, Some(top_up.cents)),
            Purchase::Card(_) =>
                (PaymentPurpose::Card, api::PayMethod::Card, None),
            Purchase::Retry(pick) => {
                let cents = credits.due().map(|due| due.cents);
                (PaymentPurpose::Plan, pick.method, cents)
            }
        };
        // The server's word, once it gave it, which may be of the payment
        // under way that this one waits on. A card saved alone is a payment
        // for the plan of no months.
        let (purpose, method, cents) = match payment {
            Some(payment) => {
                let purpose = match payment.purpose {
                    api::PaymentPurpose::Plan
                        if asked.0 == PaymentPurpose::Card
                            && payment.periods == 0 =>
                        PaymentPurpose::Card,
                    api::PaymentPurpose::Plan => PaymentPurpose::Plan,
                    api::PaymentPurpose::TopUp => PaymentPurpose::TopUp,
                    api::PaymentPurpose::Trial
                    | api::PaymentPurpose::Unknown => asked.0,
                };
                (purpose, payment.method, Some(payment.cents))
            }
            None => asked,
        };
        let (months, buys) = match purpose {
            PaymentPurpose::Plan => {
                let months = payment.map(|payment| payment.periods);
                (months.filter(|months| *months > 0), None)
            }
            PaymentPurpose::TopUp => (None, cents.map(credit::top_up_words)),
            PaymentPurpose::Card => (None, None),
        };
        // The server names the wallet it charges; until it answers, the
        // one asked, or else the one a request naming none means.
        let wallet = match payment {
            Some(payment) => payment.wallet.clone(),
            None if method == api::PayMethod::Wallet =>
                credits.wallet_name(self.purchase.wallet()),
            None => None,
        };
        PaymentView {
            purpose,
            method: helpers::pay_method(method),
            price: cents.filter(|cents| *cents > 0).map(credit::dollars),
            months,
            buys,
            sats: payment.and_then(|payment| payment.sats),
            state: self.state.clone(),
            wallet,
        }
    }
}

/// A flow this device follows that connects a wallet.
pub(crate) struct Connecting {
    /// Names it, so that a task working for another changes nothing.
    pub n: u64,
    pub by: ConnectBy,
    /// The wallet it connects again, by its id; none for a new one.
    pub replaces: Option<i64>,
    /// The server's id for it, once it gave one.
    pub flow_id: Option<String>,
    pub state: ConnectState,
    /// Once connected, which wallet it is, by its id.
    pub wallet: Option<i64>,
}

impl Connecting {
    fn view(&self) -> ConnectView {
        ConnectView {
            by: self.by.clone(),
            state: self.state.clone(),
            replaces: self.replaces,
            wallet: self.wallet,
        }
    }
}

/// A computer this device adds to the account, from the link that
/// `lexebot login` showed on it.
pub(crate) struct Attaching {
    /// Names it, so that a task working for another changes nothing.
    pub n: u64,
    pub state: AttachState,
    /// What the flow's next step needs, while it waits on this device.
    pub held: Option<Held>,
}

/// What a flow holds while it waits on this device.
pub(crate) enum Held {
    /// The link's secret, until the account follows the log. Only then does
    /// the device know every home of the account, which the computer must
    /// not name.
    Link(AttachSecret),
    /// What the computer asks, until the user taps to add it.
    Asking(Asking),
}

/// What a computer asks: to be added as the home that `hello` names, with
/// the handshake that replies to it.
pub(crate) struct Asking {
    pub flow: AttachFlow,
    pub device: DeviceAttach,
    pub hello: MachineHello,
    /// `hello`'s name, as a device shows it and registers the home by.
    pub name: String,
}

/// Where the mint for the free tier's pause for want of a sign-in stands.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum SignInMint {
    /// None is under way, nor got a token since a read last found no pause.
    Idle,
    Minting,
    /// One got a token, and no read since found no pause.
    Minted,
}

/// What a read of the account does with the credit it found
/// ([`AccountState::sign_in_read`]).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum SignInRead {
    Takes,
    /// Takes nothing of it, and mints a token, which ends the free tier's
    /// pause for want of a sign-in, then reads again.
    Mints,
    /// Takes nothing of it, while a mint for the pause is under way.
    Waits,
}

/// The account's credit and plan, as the server last said them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Credits {
    pub balance_micro: i64,
    /// What the account may spend on its cloud computer: while its plan is
    /// active, what is left of the week's allowance, and the balance; else
    /// the balance on the free tier, or nothing.
    pub spendable_micro: i64,
    pub plan: Option<PlanStatus>,
    /// The free tier's day's credits, while the server says them, on a day
    /// of some.
    pub free: Option<FreeStatus>,
    pub offer: Offer,
    /// The wallet that a request naming none means.
    pub wallet: Option<WalletStatus>,
    /// Its card and wallets, and which of them pays for what.
    pub methods: PayMethods,
}

impl From<&BotAccount> for Credits {
    fn from(account: &BotAccount) -> Self {
        Self {
            balance_micro: account.balance_micro,
            spendable_micro: account.spendable_micro,
            plan: account.plan.clone(),
            free: helpers::free_day(account.free.as_ref()),
            offer: account.offer.clone(),
            wallet: account.wallet.clone(),
            methods: account.methods.clone(),
        }
    }
}

impl From<&CreditsResponse> for Credits {
    fn from(page: &CreditsResponse) -> Self {
        Self {
            balance_micro: page.balance_micro,
            spendable_micro: page.spendable_micro,
            plan: page.plan.clone(),
            free: helpers::free_day(page.free.as_ref()),
            offer: page.offer.clone(),
            wallet: page.wallet.clone(),
            methods: page.methods.clone(),
        }
    }
}

impl Credits {
    /// What the account may spend off its cloud computer, as the server's
    /// other pool, in USD micro-dollars: what it may spend on the computer,
    /// and on the free tier what is left of the day's credits.
    fn other_micro(&self) -> i64 {
        let day_left = self.day_left_micro().unwrap_or(0);
        self.spendable_micro.saturating_add(day_left)
    }

    /// What a wake of a cloud home may spend, by the server's pick: the
    /// computer's pool, or for a client that can start the home
    /// `without_computer`, the other pool, which is at least as much.
    pub(crate) fn wake_micro(&self, without_computer: bool) -> i64 {
        match without_computer {
            true => self.other_micro(),
            false => self.spendable_micro,
        }
    }

    /// Whether a wake of a cloud home may start it
    /// ([`Self::wake_micro`]).
    fn wakes(&self, without_computer: bool) -> bool {
        self.wake_micro(without_computer) > 0
    }

    /// Whether the other pool can pay for a wake of a cloud home and the
    /// computer's pool can't. A client that may start the home without its
    /// computer then starts the home without it.
    fn wakes_without_computer(&self) -> bool {
        !self.wakes(false) && self.wakes(true)
    }

    /// Whether the free tier's day's credits wait for a device of the
    /// account's person to sign in.
    pub fn waits_for_sign_in(&self) -> bool {
        let free = self.free.as_ref();
        free.is_some_and(|free| free.paused == Some(api::FreePause::SignIn))
    }

    /// What is left of the free tier's day's credits, while the account
    /// gets them.
    fn day_left_micro(&self) -> Option<i64> {
        let free = self.free.as_ref().filter(|free| free.paused.is_none())?;
        Some(free.daily_micro.saturating_sub(free.used_micro).max(0))
    }

    /// Why the account can spend nothing, if it can't: on the free tier,
    /// why the day's credits don't pay either, or for a client that can't
    /// start Cloud `without_computer`, that Cloud can't run on them.
    pub fn why_out(&self, without_computer: bool) -> Option<WhyOut> {
        if self.other_micro() > 0 {
            let spent = !without_computer && self.computer_spent();
            return spent.then_some(WhyOut::ComputerSpent);
        }
        if let Some(free) = &self.free {
            let daily =
                credit::day_spendable(free.daily_micro, self.balance_micro);
            let why = match free.paused {
                // No day's credits could be spent, paused or not, as they
                // pay no debt.
                _ if daily <= 0 => WhyOut::BelowZero,
                None => WhyOut::DaySpent,
                Some(pause) => helpers::why_paused(pause),
            };
            return Some(why);
        }
        let why = match self.plan.as_ref().map(|plan| plan.state) {
            None => WhyOut::NoPlan,
            Some(api::PlanState::Active) if self.balance_micro < 0 =>
                WhyOut::BelowZero,
            Some(api::PlanState::Active) => WhyOut::UsedUp,
            Some(api::PlanState::Lapsed) if self.due().is_some() =>
                WhyOut::Lapsed,
            Some(api::PlanState::Lapsed) if self.apple_retries() =>
                WhyOut::Retrying,
            Some(api::PlanState::Lapsed) => WhyOut::Ended,
            Some(api::PlanState::Broken) => WhyOut::Broken,
            Some(api::PlanState::Unknown) => WhyOut::Unknown,
        };
        Some(why)
    }

    /// Whether, on the free tier, the balance the cloud computer ran on is
    /// spent while the day's credits are not: a trial's, or what was left
    /// as a plan lapsed.
    fn computer_spent(&self) -> bool {
        let Some(free) = &self.free else {
            return false;
        };
        let given = free.trial.state == Some(api::TrialState::Granted);
        let ran = given || self.plan.is_some();
        ran && self.spendable_micro <= 0 && self.other_micro() > 0
    }

    fn plan_active(&self) -> bool {
        let plan = self.plan.as_ref();
        plan.is_some_and(|plan| plan.state == api::PlanState::Active)
    }

    /// What the plan owes, while it is due.
    fn due(&self) -> Option<&PlanDue> {
        self.plan.as_ref().and_then(|plan| plan.due.as_ref())
    }

    /// Whether Apple tries again to charge for the plan.
    fn apple_retries(&self) -> bool {
        let apple = self.plan.as_ref().and_then(|plan| plan.apple);
        apple == Some(api::AppleRenewal::Retrying)
    }

    /// Whether the plan is paid for: active, with nothing due.
    fn paid_for(&self) -> bool {
        self.plan_active() && self.due().is_none()
    }

    /// Why a top-up of `cents` is refused, as the server would refuse it,
    /// if it is, whatever pays: the plan isn't active, or `cents` is out of
    /// the offer's bounds.
    fn top_up_refusal(&self, cents: i64) -> Option<String> {
        if !self.plan_active() {
            return Some("Buying credits needs an active plan.".to_owned());
        }
        let offer = &self.offer;
        let (min, max) = (offer.topup_min_cents, offer.topup_max_cents);
        if (min..=max).contains(&cents) {
            return None;
        }
        let (min, max) = (credit::dollars(min), credit::dollars(max));
        Some(format!("You can buy from {min} to {max} at once."))
    }

    /// Why `by` can't pay now, for extra credits if `extra`, else for the
    /// plan, if it can't: the offer doesn't take it for that, or it is a
    /// wallet that isn't connected, or can't pay.
    fn pay_with_refusal(&self, by: PayWith, extra: bool) -> Option<String> {
        let (methods, way) = match extra {
            true => (
                &self.offer.topup_methods,
                "Credits can't be bought with this payment method now.",
            ),
            false if by == PayWith::Invoice =>
                return Some("The plan can't be paid by invoice.".to_owned()),
            false => (
                &self.offer.plan_methods,
                "The plan can't be paid with this payment method now.",
            ),
        };
        let (method, wallet) = by.wire();
        let wallet = match wallet.map(|id| self.wallet_by_id(id)) {
            Some(None) =>
                return Some("That wallet is no longer connected.".to_owned()),
            Some(wallet) => wallet,
            None => None,
        };
        if !methods.contains(&method) {
            return Some(way.to_owned());
        }
        let cant_pay = wallet.filter(|wallet| !helpers::wallet_pays(wallet));
        cant_pay.map(|wallet| format!("{} can't pay now.", wallet.name))
    }

    /// The connected wallet whose id is `id`, if there is one.
    fn wallet_by_id(&self, id: i64) -> Option<&WalletStatus> {
        self.methods.wallets.iter().find(|wallet| wallet.id == id)
    }

    /// The name of the wallet whose id is `id`, or of the one a request
    /// naming none means, while it is connected.
    fn wallet_name(&self, id: Option<i64>) -> Option<String> {
        let wallet = match id {
            Some(id) => self.wallet_by_id(id),
            None => self.wallet.as_ref(),
        };
        wallet.map(|wallet| wallet.name.clone())
    }

    /// The credit's view, to a client that may start Cloud
    /// `without_computer`, whose refusal words ask for a payment only where
    /// the user `pays` for it ([`Self::pays`]).
    fn view(&self, pays: Pays, without_computer: bool) -> CreditsView {
        let why_out = self.why_out(without_computer);
        let plan = self
            .plan
            .as_ref()
            .map(|plan| helpers::plan_view(plan, self.balance_micro));
        let plan_standing = plan.as_ref().map(|plan| &plan.standing);
        let summary = self.summary(pays, why_out, plan_standing);
        let pays = self.pays(pays);
        let free = self.free.as_ref();
        let why_out_message =
            why_out.map(|why| why.message(self.balance_micro, free, pays));
        CreditsView {
            summary: Some(summary),
            balance_micro: self.balance_micro,
            balance: credit::words(self.balance_micro),
            worth: credit::worth(self.runs_computer()),
            why_out_message,
            free: self.free_view(),
            plan,
            methods: self.methods_view(),
            can: CanView {
                connect_wallet: self.connect_wallet(),
                add_card: self.add_card(),
                invoice: self
                    .offer
                    .topup_methods
                    .contains(&api::PayMethod::Invoice),
            },
            offer: helpers::offer_view(&self.offer),
            payment: None,
            portal: None,
            connect: None,
            changing: None,
        }
    }

    /// Whether the Credits page says that credits run the cloud computer:
    /// off the free tier, or on it while the balance, which alone runs it
    /// there, holds a credit.
    fn runs_computer(&self) -> bool {
        self.free.is_none() || self.balance_micro >= credit::CREDIT_MICRO
    }

    /// Where the user pays, given the offer ([`Pays::given`]); on the free
    /// tier, nowhere while the offer takes no way to pay for the plan here,
    /// so that its words offer no plan that can't be started.
    pub(crate) fn pays(&self, pays: Pays) -> Pays {
        let pays = pays.given(&self.offer);
        let sells_none = self.offer.plan_methods.is_empty();
        match self.free.is_some() && pays == Pays::Here && sells_none {
            true => Pays::Elsewhere,
            false => pays,
        }
    }

    /// The free tier's balance and routine notices, while the server offers it.
    fn free_view(&self) -> Option<FreeView> {
        self.free.as_ref()?;
        let balance = self
            .runs_computer()
            .then(|| "Your cloud computer runs on them.".to_owned());
        Some(FreeView {
            balance,
            routines: "With a plan, routines on Cloud run at their set times. \
                       Without one, a routine on Cloud runs when Cloud is \
                       next awake."
                .to_owned(),
            routine_wait: "Runs when Cloud is next awake. With a plan it runs \
                           at its set time."
                .to_owned(),
        })
    }

    /// The card and wallets, and the picks: see [`MethodsView`].
    fn methods_view(&self) -> MethodsView {
        let methods = &self.methods;
        MethodsView {
            card: methods.card.as_ref().map(|card| CardView {
                name: helpers::card_name(card),
            }),
            wallets: methods.wallets.iter().map(helpers::wallet_view).collect(),
            plan: methods.plan.as_ref().and_then(helpers::pay_with),
            top_up: methods.topup.as_ref().and_then(helpers::pay_with),
        }
    }

    /// Whether the offer takes a card, for the plan or a top-up, and none
    /// is saved.
    fn add_card(&self) -> bool {
        let offer = &self.offer;
        let mut methods = offer.plan_methods.iter().chain(&offer.topup_methods);
        let takes = methods.any(|method| *method == api::PayMethod::Card);
        takes && self.methods.card.is_none()
    }

    /// Whether the offer takes a wallet, for the plan or a top-up.
    fn connect_wallet(&self) -> bool {
        let offer = &self.offer;
        let mut methods = offer.plan_methods.iter().chain(&offer.topup_methods);
        methods.any(|method| *method == api::PayMethod::Wallet)
    }
}

mod helpers {
    use std::str::FromStr;

    use super::*;

    /// The free tier's day `free` as a read takes it: a day of no credits is
    /// no free tier, with nothing to count or wait for.
    pub(super) fn free_day(free: Option<&FreeStatus>) -> Option<FreeStatus> {
        free.filter(|free| free.daily_micro > 0).cloned()
    }

    /// Why an account whose free tier's day is paused for `pause`, and whose
    /// balance is spent, can spend nothing.
    pub(super) fn why_paused(pause: api::FreePause) -> WhyOut {
        match pause {
            api::FreePause::Door => WhyOut::Door,
            api::FreePause::SignIn => WhyOut::SignIn,
            api::FreePause::Unknown => WhyOut::Unknown,
        }
    }

    /// What the user sees of this device's `request` that failed for `why`.
    pub(super) fn request_failed(request: &Request, why: &str) -> ErrorView {
        let what = match request {
            Request::NewChat { .. }
            | Request::Send { .. }
            | Request::Edit { .. } => "Couldn't send the message",
            Request::Regenerate { .. } =>
                "Couldn't write a new version of the reply",
            Request::SetHead { .. } => "Couldn't go back in the chat",
            Request::Fork { .. } => "Couldn't start the new chat",
            Request::Rename { .. } => "Couldn't rename the chat",
            Request::SetModel { .. } => "Couldn't change the chat's model",
            Request::SetEffort { .. } => "Couldn't change the chat's effort",
            Request::Approve { .. } => "Couldn't send your answer",
            Request::Routine(routine) if routine.deleted =>
                "Couldn't delete the routine",
            Request::Routine(_) => "Couldn't save the routine",
            Request::RunRoutine { .. } => "Couldn't run the routine",
            Request::Disconnect { .. } => "Couldn't disconnect the account",
            Request::RemoveConnector { .. } => "Couldn't remove the connector",
            Request::SetBot { .. } => "Couldn't change the bot",
            Request::SelectModel { .. }
            | Request::StopShare { .. }
            | Request::Unknown => "Couldn't finish that",
        };
        // A home's words may lack the full stop.
        let stop = if why.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        ErrorView::new(ErrorKind::Other, format!("{what}. {why}{stop}"))
    }

    /// `record`, which `device` writes, signed with its key and the account
    /// key, and sealed, for the outbox and the log.
    pub(super) fn seal(
        device: &Device,
        record: &Record,
        keys: &Keys,
    ) -> Result<Vec<u8>, ErrorView> {
        let signed = SignedRecord::sign_from_device(
            &keys.account,
            &device.key_pair(),
            record.clone(),
        );
        keys.log
            .seal_signed(&mut SysRng::new(), &signed)
            .map_err(|_| {
                let message = "This message is too long to send.";
                ErrorView::new(ErrorKind::Other, message)
            })
    }

    /// The tools that run programs, which `lexebot` has ask for approval every
    /// time while its sandbox is off (`Tool::runs_programs` in
    /// `lexe-bot-agent`).
    const ASK_WITHOUT_SANDBOX: [&str; 2] = ["shell", "search"];

    pub(super) fn sandbox_view(sandbox: &SandboxState) -> SandboxView {
        match sandbox {
            SandboxState::InForce => SandboxView::InForce,
            SandboxState::Off { why } => SandboxView::Off {
                why: why.clone(),
                asks: ASK_WITHOUT_SANDBOX.map(str::to_owned).to_vec(),
            },
            SandboxState::Unknown => SandboxView::Unknown,
        }
    }

    /// `plan`, as its user sees it, beside a balance of `balance_micro`.
    pub(super) fn plan_view(plan: &PlanStatus, balance_micro: i64) -> PlanView {
        PlanView {
            name: plan.name.clone(),
            allowance: plan
                .allowance
                .as_ref()
                .map(|allowance| allowance_view(allowance, balance_micro)),
            standing: plan_standing(plan),
            apple: plan.apple.map(AppleRenewal::from),
        }
    }

    /// Where `plan` stands: see [`PlanStanding`]. It is due while the
    /// server says what it owes, paused once lapsed; lapsed without, it
    /// ended, which a `comeback` restarts, or Apple retries its charge. Its
    /// last month free is one paid by `comp`.
    fn plan_standing(plan: &PlanStatus) -> PlanStanding {
        let free = plan.method == api::PayMethod::Comp;
        let on = plan.paid_until;
        match (plan.state, &plan.due, plan.comeback) {
            (api::PlanState::Broken, ..) => PlanStanding::Broken { on },
            (api::PlanState::Unknown, ..) => PlanStanding::Unknown,
            (state, Some(due), _) => {
                // A server that says what is due says `breaks_at` too.
                let Some(breaks_at) = plan.breaks_at else {
                    return PlanStanding::Unknown;
                };
                let failure =
                    due.failure.as_ref().map(|failure| PlanFailureView {
                        at: failure.at,
                        wallet: failure.wallet.clone(),
                        price: credit::dollars(failure.cents),
                        why: failure.why.clone(),
                        next_attempt_at: failure.next_attempt_at,
                    });
                PlanStanding::Due {
                    due: DueView {
                        since: plan.paid_until,
                        grace_until: due.grace_until,
                        paused: state == api::PlanState::Lapsed,
                        months: due.periods,
                        price: credit::dollars(due.cents),
                        paid_until: due.paid_until,
                        breaks_at,
                        failure,
                    },
                }
            }
            (api::PlanState::Active, None, _) => PlanStanding::Active {
                until: plan.paid_until,
                renews: plan.renews,
                free,
                breaks_at: plan.breaks_at,
            },
            (api::PlanState::Lapsed, None, Some(comeback)) =>
                PlanStanding::Ended {
                    on,
                    free,
                    comeback: comeback_view(&comeback),
                },
            (api::PlanState::Lapsed, None, None) =>
                match (plan.apple, plan.breaks_at) {
                    (Some(api::AppleRenewal::Retrying), Some(breaks_at)) =>
                        PlanStanding::Retrying {
                            since: on,
                            breaks_at,
                        },
                    _ => PlanStanding::Unknown,
                },
        }
    }

    fn comeback_view(comeback: &api::Comeback) -> ComebackView {
        ComebackView {
            months: comeback.periods,
            price: credit::dollars(comeback.cents),
            paid_until: comeback.paid_until,
            breaks_at: comeback.breaks_at,
        }
    }

    /// `wallet`, as its user sees it.
    pub(super) fn wallet_view(wallet: &WalletStatus) -> WalletView {
        let standing = match &wallet.standing {
            api::WalletStanding::Ready => WalletStanding::Ready,
            api::WalletStanding::Retrying {
                problem,
                next_attempt_at,
            } => WalletStanding::Retrying {
                why: problem.clone(),
                at: *next_attempt_at,
            },
            api::WalletStanding::Revoked { problem } =>
                WalletStanding::Revoked {
                    why: problem.clone(),
                },
            api::WalletStanding::Expired => WalletStanding::Expired,
            api::WalletStanding::ReadOnly => WalletStanding::ReadOnly,
            api::WalletStanding::Unknown => WalletStanding::Unknown,
        };
        WalletView {
            id: wallet.id,
            kind: match wallet.kind {
                api::WalletKind::Lexe => WalletKind::Lexe,
                api::WalletKind::Nwc => WalletKind::Nwc,
                api::WalletKind::Unknown => WalletKind::Other,
            },
            name: wallet.name.clone(),
            connected_at: wallet.connected_at,
            expires_at: wallet.expires_at,
            standing,
            pays: wallet_pays(wallet),
        }
    }

    /// Whether `wallet` can be charged: it is ready, or retrying.
    pub(super) fn wallet_pays(wallet: &WalletStatus) -> bool {
        matches!(
            wallet.standing,
            api::WalletStanding::Ready | api::WalletStanding::Retrying { .. }
        )
    }

    /// `pick`, as the views say it, if this version knows its method.
    pub(super) fn pay_with(pick: &MethodPick) -> Option<PayWith> {
        match (pick.method, pick.wallet) {
            (api::PayMethod::Card, _) => Some(PayWith::Card),
            (api::PayMethod::Wallet, Some(id)) => Some(PayWith::Wallet { id }),
            (api::PayMethod::Invoice, _) => Some(PayWith::Invoice),
            _ => None,
        }
    }

    /// `card`'s name, as its user knows it: `Visa ending in 4242`, `Link`,
    /// or `Card ending in 4242` where Stripe gives no brand known here, and
    /// `Card` until Stripe says which.
    pub(super) fn card_name(card: &CardStatus) -> String {
        let brand = match card.brand.as_deref() {
            Some("link") => return "Link".to_owned(),
            Some("amex") => "American Express",
            Some("diners") => "Diners Club",
            Some("discover") => "Discover",
            Some("jcb") => "JCB",
            Some("mastercard") => "Mastercard",
            Some("unionpay") => "UnionPay",
            Some("visa") => "Visa",
            _ => "Card",
        };
        match &card.last4 {
            Some(last4) => format!("{brand} ending in {last4}"),
            None => brand.to_owned(),
        }
    }

    /// `method`, as the views say it.
    pub(super) fn pay_method(method: api::PayMethod) -> PayMethod {
        match method {
            api::PayMethod::Apple => PayMethod::Apple,
            api::PayMethod::Card => PayMethod::Card,
            api::PayMethod::Comp => PayMethod::Comp,
            api::PayMethod::Dev => PayMethod::Dev,
            api::PayMethod::Invoice => PayMethod::Invoice,
            api::PayMethod::Wallet => PayMethod::Wallet,
            api::PayMethod::Unknown => PayMethod::Other,
        }
    }

    /// `allowance`, beside a balance of `balance_micro`, as what is left of
    /// it, the share used, and what is owed past it. One of none is used up,
    /// and owes nothing.
    pub(super) fn allowance_view(
        allowance: &Allowance,
        balance_micro: i64,
    ) -> AllowanceView {
        let Allowance {
            micro,
            used_micro,
            resets_at,
        } = *allowance;
        let used_up = micro <= 0 || used_micro >= micro;
        let left = allowance_left_micro(allowance, balance_micro);
        // `percent_used` floors, so a debt under 1% of the allowance starts
        // the next week at 0% used, and needs no word. Nor does one under a
        // credit.
        let over = (micro > 0 && used_micro > micro)
            .then(|| used_micro - micro)
            .filter(|&owed| {
                i128::from(owed) * 100 >= i128::from(micro)
                    && owed >= credit::CREDIT_MICRO
            })
            .map(|_| credit::below_zero_words(left));
        let percent_used = match used_up {
            true => 100,
            false => {
                let used = i128::from(used_micro.max(0));
                let percent = used * 100 / i128::from(micro);
                u8::try_from(percent).expect("Under 100 until used up")
            }
        };
        // In whole credits, without the unit, which the UIs add.
        let whole = |micro: i64| {
            credit::helpers::grouped(
                micro.max(0).div_euclid(credit::CREDIT_MICRO).unsigned_abs(),
            )
        };
        AllowanceView {
            size: whole(micro),
            left: whole(left),
            percent_used,
            used_up,
            over,
            resets_at,
        }
    }

    /// The signed weekly amount in micro-dollars for the plan details and
    /// credit breakdown. Include the balance's fractional credit so flooring
    /// the two amounts separately gives the same result as flooring their sum.
    pub(super) fn allowance_left_micro(
        allowance: &Allowance,
        balance_micro: i64,
    ) -> i64 {
        let fraction = balance_micro.rem_euclid(credit::CREDIT_MICRO);
        let left = allowance.micro.saturating_sub(allowance.used_micro);
        left.saturating_add(fraction)
    }

    /// `offer`, each amount in words beside its cents.
    pub(super) fn offer_view(offer: &Offer) -> OfferView {
        let weekly = offer.allowance_micro.div_euclid(credit::CREDIT_MICRO);
        let weekly = credit::helpers::grouped(weekly.unsigned_abs());
        OfferView {
            plan_price: credit::dollars(offer.plan_cents),
            allowance: credit::words(offer.allowance_micro),
            weekly: format!("{weekly} weekly credits"),
            top_up_min_cents: offer.topup_min_cents,
            top_up_min: credit::dollars(offer.topup_min_cents),
            top_up_default_cents: offer.topup_default_cents,
            top_up_default: credit::dollars(offer.topup_default_cents),
            top_up_max_cents: offer.topup_max_cents,
            top_up_max: credit::dollars(offer.topup_max_cents),
            lexe_read_only: offer.lexe_read_only,
            plan_free_months: offer.plan_free_months,
            search_price: offer.search_micro.map(credit::price_words),
            apple: offer.apple.as_ref().map(|apple| AppleOfferView {
                account_token: apple.account_token.clone(),
                plan_product: apple.plan_product.clone(),
                packs: apple
                    .packs
                    .iter()
                    .map(|pack| ApplePackView {
                        product: pack.product.clone(),
                        credit: credit::words(pack.credit_micro),
                    })
                    .collect(),
            }),
        }
    }

    /// A payment, as the server says it is.
    pub(super) fn payment_state(payment: &Payment) -> PaymentState {
        let error = |message: &str| {
            PaymentState::failed(ErrorView::new(ErrorKind::Other, message))
        };
        match payment.state {
            api::PaymentState::Pending
                if payment.method == api::PayMethod::Wallet =>
                PaymentState::Charging,
            api::PaymentState::Pending
                if payment.method == api::PayMethod::Invoice =>
                match (&payment.invoice, payment.sats, payment.expires_at) {
                    (Some(invoice), Some(sats), Some(expires_at)) =>
                        PaymentState::Invoice {
                            invoice: invoice.clone(),
                            sats,
                            expires_at,
                        },
                    _ => error(
                        "lexe.bot's server didn't send an invoice to pay.",
                    ),
                },
            api::PaymentState::Pending =>
                match (&payment.checkout_url, payment.expires_at) {
                    (Some(url), Some(expires_at)) => PaymentState::Ready {
                        url: url.clone(),
                        expires_at,
                    },
                    _ => {
                        let why = "lexe.bot's server didn't send a page to pay \
                                   on.";
                        error(why)
                    }
                },
            api::PaymentState::Paid => PaymentState::Paid {
                paid_until: payment.period.map(|period| period.to),
            },
            // As the wallet or the server's node said.
            api::PaymentState::Failed => match &payment.failure {
                Some(failure) => error(failure),
                None => PaymentState::Failed {
                    error: ErrorView::new(
                        ErrorKind::Other,
                        "The payment failed.",
                    ),
                    why: None,
                },
            },
            api::PaymentState::Expired => PaymentState::Expired,
            api::PaymentState::Unknown => error(
                "This version of lexe.bot can't read the payment's state.",
            ),
        }
    }

    /// What deleting machine home `name` does, which the user reads before
    /// confirming.
    pub(super) fn deletion_warning(name: &str) -> String {
        format!(
            "{name} leaves your account for good, and the agent on {name} \
             stops and can't start again. You can still read {name}'s chats, \
             but you can't send new messages in those chats. Nothing on \
             {name} is deleted."
        )
    }

    /// A line of the credit history, as a row shows it.
    pub(super) fn credit_entry(entry: &CreditEntry) -> CreditEntryView {
        let kind = match entry.kind {
            CreditEntryKind::Payment => CreditKind::Payment,
            CreditEntryKind::TopUp => CreditKind::TopUp,
            CreditEntryKind::Adjustment => CreditKind::Adjustment,
            CreditEntryKind::Compute => CreditKind::Compute,
            CreditEntryKind::Models => CreditKind::Models,
            CreditEntryKind::WebSearch => CreditKind::WebSearch,
            CreditEntryKind::Trial | CreditEntryKind::Unknown =>
                CreditKind::Other,
        };
        let day = matches!(
            kind,
            CreditKind::Compute | CreditKind::Models | CreditKind::WebSearch
        );
        let total = entry.total_micro;
        // A credit's entry is what was left once it paid what was owed. A
        // part under a credit goes unsaid.
        let owed = (0 <= entry.micro && entry.micro < total)
            .then(|| total - entry.micro)
            .filter(|&owed| owed >= credit::CREDIT_MICRO)
            .map(credit::words);
        CreditEntryView {
            kind,
            at: entry.at,
            day,
            micro: total,
            amount: (kind != CreditKind::Payment)
                .then(|| credit::signed_words(total)),
            paid: entry.paid_cents.map(credit::dollars),
            period: entry
                .period
                .map(|Period { from, to }| PeriodView { from, to }),
            from: day.then(|| drawn_from(entry)),
            owed,
            note: entry.note.clone(),
        }
    }

    /// What paid for a day's usage: `micro` of its `total_micro` from the
    /// credit, and the rest from the week's allowance.
    fn drawn_from(entry: &CreditEntry) -> DrawnFrom {
        match entry.micro {
            0 => DrawnFrom::Allowance,
            micro if micro == entry.total_micro => DrawnFrom::Credits,
            micro => DrawnFrom::Both {
                credits: credit::words(micro.saturating_abs()),
            },
        }
    }

    /// How long a pending chat's title is, from its first message: as long
    /// as its home cuts it, so that it stays once the log has the chat.
    const PENDING_TITLE_LEN: usize = 60;

    /// The chat a record is about, if any.
    pub(super) fn record_chat(body: &Body) -> Option<ChatId> {
        match body {
            Body::Request { chat, request, .. } => chat.or(request.creates()),
            Body::Chat { chat, .. } | Body::Head { chat, .. } => Some(*chat),
            Body::Node(node) => Some(node.chat),
            _ => None,
        }
    }

    /// The name of the first of `attachments`.
    pub(super) fn first_name(attachments: &[BlobRef]) -> Option<&str> {
        attachments.first().and_then(|blob| blob.name.as_deref())
    }

    /// A pending chat's title: its first message's first line without the
    /// marks of its quotes, lists and emphasis ([`text::title_line`]),
    /// shortened, or, for a message of files alone, `file`, its first file's
    /// name.
    pub(super) fn pending_title(text: &str, file: Option<&str>) -> String {
        let line = text::title_line(text);
        let line = match line.is_empty() {
            true => file.unwrap_or_default().trim(),
            false => &line,
        };
        match line.char_indices().nth(PENDING_TITLE_LEN) {
            Some((end, _)) => format!("{}…", &line[..end]),
            None => line.to_owned(),
        }
    }

    /// How the settings show `mode`: one this version doesn't know as `ask`.
    pub(super) fn approval_mode(mode: Mode) -> ApprovalMode {
        match mode {
            Mode::Auto => ApprovalMode::Auto,
            Mode::Ask | Mode::Unknown => ApprovalMode::Ask,
        }
    }

    /// What a setting set to `value` writes: `read` as it was, if it shows
    /// as `value` does. So a value this version doesn't know, which shows
    /// as `ask`, stays as it was read while the user leaves it so.
    pub(super) fn rewritten<T: Copy, S: PartialEq>(
        read: &Lossless<T>,
        value: T,
        show: fn(T) -> S,
    ) -> Lossless<T> {
        match show(**read) == show(value) {
            true => read.clone(),
            false => value.into(),
        }
    }

    /// How the settings show `send`: one this version doesn't know as
    /// `ask`.
    pub(super) fn send_mode(send: LogSendMode) -> SendMode {
        match send {
            LogSendMode::Auto => SendMode::Auto,
            LogSendMode::Ask | LogSendMode::Unknown => SendMode::Ask,
        }
    }

    /// The settings of an account that has none yet.
    pub(super) fn first_settings() -> Settings {
        Settings {
            model: None,
            model_fixed: false,
            effort: None,
            effort_fixed: false,
            mode: Mode::default().into(),
            send: LogSendMode::default().into(),
            unattended: true,
            wallet_budget: None,
            memory: true,
            rest: Map::new(),
        }
    }

    /// `latest`, or an account's first settings, with `changes` in their
    /// order.
    pub(super) fn changed(
        latest: Option<&Settings>,
        changes: &[SettingChange],
    ) -> Settings {
        let mut settings = latest.cloned().unwrap_or_else(first_settings);
        for change in changes {
            change.apply(&mut settings);
        }
        settings
    }

    pub(super) fn computer_view(computer: ComputerState) -> ComputerView {
        match computer {
            ComputerState::Starting => ComputerView::Starting,
            ComputerState::Ready => ComputerView::Ready,
            ComputerState::Failed => ComputerView::Failed,
            ComputerState::Absent | ComputerState::Unknown =>
                ComputerView::Absent,
        }
    }

    pub(super) fn parse_id<T: FromStr>(id: &str) -> Result<T, ErrorView> {
        let message = format!("{id} isn't a valid ID");
        id.parse()
            .map_err(|_| ErrorView::new(ErrorKind::Other, message))
    }

    /// What `memory` says: its lines that wait and its entries, as it lists
    /// them, but for an entry without text. A husk made that one or emptied
    /// it, so it says nothing, as to its home's agent.
    pub(super) fn notes(memory: &HomeMemory) -> Vec<MemoryEntry<'_>> {
        let mut notes = memory.listed();
        notes.retain(|note| !note.text.is_empty());
        notes
    }

    /// `memory`'s notes as a list shows them: those that came up, the
    /// latest first, then those that never did, as their lines stood.
    pub(super) fn note_views(memory: &HomeMemory) -> Vec<MemoryEntryView> {
        // The memory lists those that never came up first, then the others,
        // the latest last.
        let notes = notes(memory);
        let came_up = notes.iter().filter(|note| note.last_came_up.is_some());
        let never = notes.iter().filter(|note| note.last_came_up.is_none());
        let shown = came_up.rev().chain(never);
        shown
            .map(|note| MemoryEntryView {
                id: note_id(&note.id),
                text: note.text.to_owned(),
                recorded: note.recorded,
                last_came_up: note.last_came_up,
            })
            .collect()
    }

    /// How a view names the note `id`: by its writer and number, and its
    /// line if it was one, with a stop between.
    pub(super) fn note_id(id: &EntryId) -> String {
        let EntryId { writer, n, line } = id;
        match line {
            Some(line) => format!("{writer}.{n}.{line}"),
            None => format!("{writer}.{n}"),
        }
    }

    /// The note that a view named `id` ([`note_id`]), if `memory` has it.
    pub(super) fn note<'a>(
        memory: Option<&'a HomeMemory>,
        id: &str,
    ) -> Result<MemoryEntry<'a>, ErrorView> {
        let mut parts = id.split('.');
        let writer = parts.next().and_then(|writer| writer.parse().ok());
        let n = parts.next().and_then(|n| n.parse().ok());
        let line = parts.next().map(|line| line.parse().ok());
        let named = match (writer, n, line, parts.next()) {
            (Some(writer), Some(n), None, None) => Some(EntryId {
                writer,
                n,
                line: None,
            }),
            (Some(writer), Some(n), Some(Some(line)), None) => {
                let line = Some(line);
                Some(EntryId { writer, n, line })
            }
            _ => None,
        };
        let notes = memory.map(notes).unwrap_or_default();
        let found = notes.into_iter().find(|note| Some(note.id) == named);
        found.ok_or_else(|| {
            let message = "That memory is gone";
            ErrorView::new(ErrorKind::Other, message)
        })
    }

    /// The `add` that enters `note`, if it is a line that waits: with the
    /// line's own text, so that the memory says what it said.
    pub(super) fn entering(note: &MemoryEntry<'_>) -> Option<EntryOp> {
        note.waits.then(|| EntryOp::Add {
            text: note.text.to_owned(),
            of: Some(note.id),
        })
    }

    /// The text of a note that the user wrote, without the spaces around
    /// it, unless nothing is left.
    pub(super) fn note_text(text: &str) -> Result<String, ErrorView> {
        let text = text.trim();
        if text.is_empty() {
            let message = "A memory can't be empty";
            return Err(ErrorView::new(ErrorKind::Other, message));
        }
        Ok(text.to_owned())
    }

    /// Refuses a write that puts `new` bytes of text in place of `old` in
    /// a memory whose notes hold `len`, if they would then hold more than
    /// [`MAX_MEMORY_LEN`]. One that adds none is never refused, so that the
    /// notes of a memory that is over can be shortened: the rule of the
    /// agent's own tools.
    pub(super) fn room_for_note(
        len: usize,
        old: usize,
        new: usize,
    ) -> Result<(), ErrorView> {
        let len = len - old + new;
        if len <= MAX_MEMORY_LEN || new <= old {
            return Ok(());
        }
        let len = credit::helpers::grouped(len as u64);
        let max = credit::helpers::grouped(MAX_MEMORY_LEN as u64);
        let message = format!(
            "Memory holds at most {max} bytes, and with this it would hold \
             {len}"
        );
        Err(ErrorView::new(ErrorKind::Other, message))
    }
}

#[cfg(test)]
mod test {
    mod pages;

    use lexe_bot_core::session::FileOutcome;
    use lexe_crypto::ed25519;

    use super::*;
    use crate::{
        blocks::test::{
            Log, asks, chat, device, home, interrupt_reply, keys, other_device,
            started, started_on,
        },
        files::FileSaveState,
        verification::router_report,
        view::{
            BlockContent, ConnectableProvider, ConnectableView,
            ConnectionProvider, CreditsAction, CreditsRefill, CreditsStanding,
            Grant, PairingState, RoutineChatView, WakeStep, credit_reason,
        },
    };

    /// Focus wakes a cloud home before the credit is read. While a read or
    /// the kept credit says the account may spend nothing, it has the
    /// credit read again instead, at most once every 10 s, and one asked
    /// meanwhile has the read wake the home, making it a computer if any
    /// asks so.
    #[test]
    fn focus_wakes_once_the_credit_allows() {
        let account = Keys::from_seed_bytes([1; 32]).account;
        let device = Device::with_writer(WriterId::from_array([2; 16]));
        let mut state =
            AccountState::new(device, Model::new(*account.public_key(), 0));

        let home = HomeId::from_array([3; 16]);
        assert_eq!(state.ready_wake(0, home, false), ReadyWake::Now);
        state.kept_credits = Some(credits(0));
        assert_eq!(state.ready_wake(0, home, false), ReadyWake::AfterRead);
        assert_eq!(state.ready_wake(9_999, home, true), ReadyWake::Skip);
        state.read_credit(credits(0));
        assert_eq!(state.take_read_wakes(), BTreeMap::new());
        assert_eq!(state.ready_wake(9_999, home, true), ReadyWake::Skip);
        assert_eq!(state.ready_wake(10_000, home, false), ReadyWake::AfterRead);
        assert_eq!(state.ready_wake(10_001, home, true), ReadyWake::Skip);
        state.read_credit(credits(1));
        assert_eq!(state.take_read_wakes(), BTreeMap::from([(home, true)]));
        assert_eq!(state.ready_wake(10_002, home, false), ReadyWake::Now);
    }

    /// A read that finds the account may spend, where this session's read
    /// before found it couldn't, wakes the cloud home though focus is on the
    /// machine home. Another read while it may spend wakes nothing.
    #[test]
    fn paying_for_the_plan_wakes_the_cloud_home() {
        let (mut state, cloud, machine) = with_homes();
        assert!(state.read_credit(credits(0)).wake.is_empty());
        let woken = state.read_credit(credits(5_000_000)).wake;
        assert_eq!(woken, BTreeSet::from([cloud, machine]));
        assert!(state.read_credit(credits(30_000_000)).wake.is_empty());
    }

    /// On a client that wakes the cloud home without its computer, the free
    /// tier's day's credits coming back, at the day's reset or once their
    /// pause ends, wake the cloud home only where a request of the user's
    /// waits on it. The plan, paid once the day's credits were spent, wakes
    /// it.
    #[test]
    fn the_days_credits_coming_back_wake_no_cloud_home() {
        const CREDIT: i64 = credit::CREDIT_MICRO;
        let reset = || free(0, None, 0);
        let spent = free(100 * CREDIT, None, 0);
        let outs = [
            spent.clone(),
            free(0, Some(api::FreePause::Door), 0),
            free(0, Some(api::FreePause::SignIn), 0),
        ];
        for out in outs {
            let (mut state, _, machine) = with_homes();
            state.without_computer = true;
            state.read_credit(out);
            let woken = state.read_credit(reset()).wake;
            assert_eq!(woken, BTreeSet::from([machine]));
        }

        // A message waits on the cloud home.
        let (mut state, cloud, machine) = with_homes();
        state.without_computer = true;
        let request = Request::Send {
            text: "Hi".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        let send = Body::Request {
            home: cloud,
            chat: Some(chat()),
            request,
            run: None,
            trial: None,
        };
        let keys = Keys::from_seed_bytes([1; 32]);
        state.write(0, send, &keys).unwrap();
        state.read_credit(spent.clone());
        let woken = state.read_credit(reset()).wake;
        assert_eq!(woken, BTreeSet::from([cloud, machine]));

        let (mut state, cloud, machine) = with_homes();
        state.without_computer = true;
        state.read_credit(spent);
        let active = Some(api::PlanState::Active);
        let woken = state.read_credit(planned(active, 0, 0)).wake;
        assert_eq!(woken, BTreeSet::from([cloud, machine]));
    }

    /// The first read of a session wakes no cloud home that focus doesn't,
    /// even after a kept credit that couldn't spend.
    #[test]
    fn the_first_read_doesnt_wake_the_cloud_home() {
        let (mut state, ..) = with_homes();
        assert!(state.read_credit(credits(5_000_000)).wake.is_empty());

        let (mut state, _, machine) = with_homes();
        state.kept_credits = Some(credits(0));
        let woken = state.read_credit(credits(5_000_000)).wake;
        assert_eq!(woken, BTreeSet::from([machine]));
    }

    /// A wake refused for want of credit stands though a read finds the
    /// account may now spend, as long as it may spend no more than the
    /// first read after the refusal found.
    #[test]
    fn a_refused_wake_stands_when_the_plan_is_paid() {
        let (mut state, ..) = with_homes();
        assert!(state.read_credit(credits(0)).wake.is_empty());
        state.refused_wake = Some(RefusedWake::Unread);
        assert!(state.read_credit(credits(1_000)).wake.is_empty());
        assert!(state.read_credit(credits(1_000)).wake.is_empty());
        assert_eq!(state.refused_wake, Some(RefusedWake::At(1_000)));
    }

    /// A cloud home whose session isn't open, as while it sleeps, can
    /// connect what the account's read says the backend does, and isn't
    /// asked for another; one whose session is open, or a machine home, can
    /// connect nothing until it says. What a home says wins, until its
    /// session ends.
    #[test]
    fn a_cloud_home_can_connect_what_the_backend_does() {
        let (mut state, cloud, machine) = with_homes();
        let can =
            |state: &AccountState, home| state.home_connect_view(home).can;
        let both = [ConnectionProvider::Google, ConnectionProvider::Microsoft];
        let google = [ConnectionProvider::Google];
        assert_eq!(can(&state, cloud), None);

        state.cloud_connectable = Some(vec![LogProvider::Google]);
        assert_eq!(can(&state, cloud), Some(ready(&google)));
        assert_eq!(can(&state, machine), None);
        let asked = state.connect_home(
            cloud,
            ConnectionProvider::Microsoft,
            vec![Grant::Mail],
            None,
        );
        let refused = asked.err().map(|error| error.message);
        let refused = refused.as_deref();
        assert_eq!(refused, Some("This home can't connect that provider"));

        state.cloud_connectable =
            Some(vec![LogProvider::Google, LogProvider::Microsoft]);
        assert_eq!(can(&state, cloud), Some(ready(&both)));
        let online = HomeState::Online {
            computer: ComputerView::Ready,
        };
        state.set_home_state(cloud, online);
        assert_eq!(can(&state, cloud), None);
        let why = "Cloud couldn't open your connected accounts";
        let unopened = ConnectionsState::Unavailable {
            why: why.to_owned(),
        };
        let said = [
            (cloud, unopened),
            (
                machine,
                ConnectionsState::ready(vec![LogProvider::Google], Vec::new()),
            ),
        ];
        for (home, state_said) in said {
            let message = ToClient::Connections { state: state_said };
            state.on_message(home, message, 0);
        }
        let unavailable = ConnectableView::Unavailable {
            why: why.to_owned(),
        };
        assert_eq!(can(&state, cloud), Some(unavailable));
        assert_eq!(can(&state, machine), Some(ready(&google)));

        state.session_ended(cloud, 0);
        state.session_ended(machine, 0);
        state.set_home_state(cloud, HomeState::Asleep);
        assert_eq!(can(&state, cloud), Some(ready(&both)));
        assert_eq!(can(&state, machine), None);
    }

    /// A home's form offers what the home says each provider grants there,
    /// less any grant this version doesn't know. An older home says none,
    /// so it is shown mail and calendar at Google and Microsoft alone, an
    /// offer of files there offers no provider, and a flow for files is
    /// refused before it is sent.
    #[test]
    fn a_home_offers_what_it_says_each_provider_grants() {
        let (mut state, _, machine) = with_homes();
        let said = |state: &mut AccountState, said: serde_json::Value| {
            let said = serde_json::from_value(said).unwrap();
            let message = ToClient::Connections { state: said };
            state.on_message(machine, message, 0);
            state.home_connect_view(machine).can
        };

        let older = serde_json::json!({
            "state": "ready",
            "providers": ["google", "microsoft", "dropbox"],
        });
        let grants = vec![Grant::Mail, Grant::Calendar];
        let at = |provider| ConnectableProvider {
            provider,
            grants: grants.clone(),
        };
        let providers = vec![
            at(ConnectionProvider::Google),
            at(ConnectionProvider::Microsoft),
        ];
        let shown = said(&mut state, older);
        assert_eq!(shown, Some(ConnectableView::Ready { providers }));
        let files = state.connect_home(
            machine,
            ConnectionProvider::Google,
            vec![Grant::Mail, Grant::Files],
            None,
        );
        let refused = files.err().map(|error| error.message);
        let refused = refused.as_deref();
        assert_eq!(refused, Some("This home can't connect that at Google"));

        let newer = serde_json::json!({
            "state": "ready",
            "providers": ["google"],
            "connectable": [{
                "provider": "google",
                "grants": ["mail", "calendar", "files", "photos"],
            }],
        });
        let google = [ConnectionProvider::Google];
        assert_eq!(said(&mut state, newer), Some(ready(&google)));
        let files = state.connect_home(
            machine,
            ConnectionProvider::Google,
            vec![Grant::Files],
            None,
        );
        assert!(files.is_ok());
    }

    /// A cloud home whose connections are starting can connect what the
    /// account says, as while it slept, and a flow started there goes to
    /// it at once, to wait for the start; a machine home that says so can
    /// connect nothing, as one whose state is unknown.
    #[test]
    fn a_starting_cloud_home_offers_the_accounts() {
        let (mut state, cloud, machine) = with_homes();
        state.cloud_connectable =
            Some(vec![LogProvider::Google, LogProvider::Microsoft]);
        for home in [cloud, machine] {
            let online = HomeState::Online {
                computer: ComputerView::Ready,
            };
            state.set_home_state(home, online);
            let starting = ToClient::Connections {
                state: ConnectionsState::Starting,
            };
            state.on_message(home, starting, 0);
        }
        let can =
            |state: &AccountState, home| state.home_connect_view(home).can;
        let both = [ConnectionProvider::Google, ConnectionProvider::Microsoft];
        assert_eq!(can(&state, cloud), Some(ready(&both)));
        assert_eq!(can(&state, machine), None);

        let microsoft = ConnectionProvider::Microsoft;
        let mail = vec![Grant::Mail];
        let effects = state.connect_home(cloud, microsoft, mail, None);
        let sent = effects.unwrap().into_iter().any(|effect| {
            matches!(
                effect,
                Effect::Session { home, message: ToHome::Connect { .. } }
                    if home == cloud
            )
        });
        assert!(sent);
        let flow = state.home_connect_view(cloud).flow.unwrap();
        assert_eq!(flow.state, ConnectState::Starting);
    }

    /// An active plan is out once the week's allowance left doesn't cover
    /// the credit's debt. Then below zero is why whenever the credit is,
    /// whether or not the allowance is spent, and it reads as far below as
    /// the balance does. Without a plan, or with it lapsed, that is why.
    #[test]
    fn says_why_the_account_is_out() {
        const CREDIT: i64 = credit::CREDIT_MICRO;
        // The credit, by its plan's state, the allowance left and the
        // balance, in credits.
        let account = |state, left: i64, balance: i64| {
            planned(state, (5_000 - left) * CREDIT, balance * CREDIT)
        };

        let active = Some(api::PlanState::Active);
        let lapsed = Some(api::PlanState::Lapsed);
        let cases = [
            // (plan, allowance left, balance, why out)
            (active, 3_000, -15_000, Some(WhyOut::BelowZero)),
            (active, 0, 0, Some(WhyOut::UsedUp)),
            (active, -1_234, 0, Some(WhyOut::UsedUp)),
            (active, 0, -420, Some(WhyOut::BelowZero)),
            (active, 3_000, -1_000, None),
            (None, 0, -420, Some(WhyOut::NoPlan)),
            (lapsed, 0, -420, Some(WhyOut::Ended)),
        ];
        for (state, left, balance, why_out) in cases {
            let view = account(state, left, balance).view(Pays::Here, true);
            assert_eq!(
                credit_reason(&view),
                why_out,
                "{state:?} {left} {balance}"
            );
        }

        // Lapsed while due, it is paused until paid.
        let mut paused = account(lapsed, 0, -420);
        let plan = paused.plan.as_mut().unwrap();
        plan.due = Some(due(plan.paid_until, None));
        let view = paused.view(Pays::Here, true);
        assert_eq!(credit_reason(&view), Some(WhyOut::Lapsed));
        let message =
            "Your plan has lapsed. Pay for a month from today to go on.";
        assert_eq!(view.why_out_message.as_deref(), Some(message));
        let view = account(lapsed, 0, -420).view(Pays::Here, true);
        let message = "Your plan has lapsed. Restart the plan to go on.";
        assert_eq!(view.why_out_message.as_deref(), Some(message));
        let view = account(active, 0, 0).view(Pays::Here, true);
        let message = "This week's credits are used up. Buy credits to \
                       go on now, or wait for the weekly credits to reset.";
        assert_eq!(view.why_out_message.as_deref(), Some(message));

        // 15,000 below zero, and after the least top-up, 10,000.
        for (balance, below) in [(-15_000, "15,000"), (-5_000, "5,000")] {
            let view = account(active, 3_000, balance).view(Pays::Here, true);
            let said = format!("Your balance is {below} credits below zero.");
            let message = format!("{said} Buy credits to go on.");
            assert_eq!(view.why_out_message, Some(message));
            assert_eq!(view.balance, format!("−{below} credits"));
        }
    }

    /// A chat and a new chat show the model their turns run on, as the home
    /// picks it. While no model is listed, neither shows one.
    #[test]
    fn a_chat_shows_the_model_its_turns_run_on() {
        let mut log = started();
        let shown = |log: &Log| {
            let chat = log.state.chat_view().unwrap().model;
            (chat, log.state.settings_view().new_chat_model)
        };
        let set = |log: &mut Log, model: &str| {
            let model = SettingChange::Model(Some(ModelId::from(model)));
            let settings = log.state.settings_with(&[model]);
            log.write(other_device(), Body::Settings(settings));
        };
        let name = |log: &mut Log, model: &str| {
            let chat = Body::Chat {
                chat: chat(),
                home: home(),
                title: "Hi".to_owned(),
                model: Some(ModelId::from(model)),
                effort: None,
                level: None,
                re: None,
            };
            log.write(home().into(), chat);
        };
        let both = |chat: &str, new_chat: &str| {
            (Some(chat.to_owned()), Some(new_chat.to_owned()))
        };
        assert_eq!(shown(&log), (None, None));

        let model = |id: &str| ModelView {
            id: id.to_owned(),
            name: id.to_owned(),
            default: id == "glm-5.3",
            relative_cost: None,
            price: None,
            sees_images: false,
            with_plan: None,
            efforts: Vec::new(),
            level: PrivacyLevelView::Tee,
        };
        log.state.models = vec![model("glm-5.3"), model("kimi-k3")];
        assert_eq!(shown(&log), both("glm-5.3", "glm-5.3"));

        name(&mut log, "gone");
        assert_eq!(shown(&log), both("glm-5.3", "glm-5.3"));
        set(&mut log, "kimi-k3");
        assert_eq!(shown(&log), both("kimi-k3", "kimi-k3"));
        set(&mut log, "gone");
        assert_eq!(shown(&log), both("glm-5.3", "glm-5.3"));
        name(&mut log, "kimi-k3");
        assert_eq!(shown(&log), both("kimi-k3", "glm-5.3"));
    }

    /// A model `id` that takes `efforts`.
    fn model_taking(id: &str, efforts: &[&str]) -> ModelView {
        ModelView {
            id: id.to_owned(),
            name: id.to_owned(),
            default: id == "glm-5.3",
            relative_cost: None,
            price: None,
            sees_images: false,
            with_plan: None,
            efforts: efforts.iter().map(|&e| e.to_owned()).collect(),
            level: PrivacyLevelView::Tee,
        }
    }

    /// The settings as `log` has them, with `effort`, from another device.
    fn set_effort(log: &mut Log, effort: Option<&str>) {
        let effort = SettingChange::Effort(effort.map(Effort::from));
        let settings = log.state.settings_with(&[effort]);
        log.write(other_device(), Body::Settings(settings));
    }

    /// A chat shows the effort its records name while the model it shows
    /// takes it, and none on one that doesn't, or while no model is listed.
    /// Moved back to a model that takes it, it shows it again. The settings'
    /// effort is for new chats alone.
    #[test]
    fn a_chat_shows_the_effort_its_turns_run_with() {
        let mut log = started();
        let shown = |log: &Log| log.state.chat_view().unwrap().effort;
        let name = |log: &mut Log, model: &str, effort: Option<&str>| {
            let chat = Body::Chat {
                chat: chat(),
                home: home(),
                title: "Hi".to_owned(),
                model: Some(ModelId::from(model)),
                effort: effort.map(Effort::from),
                level: None,
                re: None,
            };
            log.write(home().into(), chat);
        };
        let max = Some("max".to_owned());

        name(&mut log, "glm-5.3", Some("max"));
        assert_eq!(shown(&log), None);
        log.state.models = vec![
            model_taking("glm-5.3", &["low", "max"]),
            model_taking("gpt", &["low", "medium"]),
            model_taking("llama", &[]),
        ];
        assert_eq!(shown(&log), max);

        for lacks in ["gpt", "llama"] {
            name(&mut log, lacks, Some("max"));
            assert_eq!(shown(&log), None, "{lacks}");
        }
        name(&mut log, "glm-5.3", Some("max"));
        assert_eq!(shown(&log), max);
        // A model no longer listed: it runs on the default, which takes it.
        name(&mut log, "gone", Some("max"));
        assert_eq!(shown(&log), max);

        name(&mut log, "glm-5.3", None);
        set_effort(&mut log, Some("max"));
        assert_eq!(shown(&log), None);
    }

    /// A chat its home hasn't made yet shows the effort its request names,
    /// else the settings', where its model takes it. One whose request
    /// names its effort outright shows that, and none for none.
    #[test]
    fn a_chat_being_made_shows_its_requests_effort_or_the_settings() {
        let cases = [
            // (model, request's, outright, settings', shown)
            ("glm-5.3", Some("low"), false, Some("max"), Some("low")),
            ("glm-5.3", None, false, Some("max"), Some("max")),
            ("glm-5.3", None, false, None, None),
            ("gpt", None, false, Some("max"), None),
            ("gpt", Some("max"), false, Some("low"), None),
            ("glm-5.3", Some("low"), true, Some("max"), Some("low")),
            ("glm-5.3", None, true, Some("max"), None),
        ];
        for (model, asked, names_effort, setting, shown) in cases {
            let mut log = Log::new();
            log.state.models = vec![
                model_taking("glm-5.3", &["low", "max"]),
                model_taking("gpt", &["low", "medium"]),
            ];
            set_effort(&mut log, setting);
            let new_chat = Request::NewChat {
                chat: chat(),
                text: "Hey".to_owned(),
                attachments: Vec::new(),
                model: Some(ModelId::from(model)),
                effort: asked.map(Effort::from),
                names_effort,
                tz: None,
                opening: None,
                outside_confirmed: false,
            };
            log.write(other_device(), asks(None, new_chat));
            let view = log.state.chat_view().unwrap();
            assert!(!view.held);
            let case = format!("{model} {asked:?} {names_effort} {setting:?}");
            assert_eq!(view.effort.as_deref(), shown, "{case}");
        }
    }

    /// A chat on a home from before efforts shows none, made or not, though
    /// its records or its request name one, or the settings do.
    #[test]
    fn a_chat_on_a_home_that_lacks_efforts_shows_none() {
        let mut log = Log::new();
        log.state.models = vec![model_taking("glm-5.3", &["low", "max"])];
        set_effort(&mut log, Some("max"));
        let shown = |log: &Log| {
            let view = log.state.chat_view().unwrap();
            (view.held, view.effort)
        };
        let effort = || Some(Effort::from("low"));
        let new_chat = Request::NewChat {
            chat: chat(),
            text: "Hey".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: effort(),
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        log.write(other_device(), asks(None, new_chat));
        assert_eq!(shown(&log), (false, Some("low".to_owned())));
        log.state.lacks_effort.insert(home());
        assert_eq!(shown(&log), (false, None));

        let made = Body::Chat {
            chat: chat(),
            home: home(),
            title: "Hey".to_owned(),
            model: None,
            effort: effort(),
            level: None,
            re: None,
        };
        log.write(home().into(), made);
        assert_eq!(shown(&log), (true, None));
        log.state.lacks_effort.remove(&home());
        assert_eq!(shown(&log), (true, Some("low".to_owned())));
    }

    /// A pending chat's title is its first line without the marks of its
    /// quotes, lists and emphasis.
    #[test]
    fn a_pending_chat_is_titled_without_its_marks() {
        let mut log = Log::new();
        let text = "> - Can you plan **three days** in Lisbon?\nWe like food.";
        let new_chat = Request::NewChat {
            chat: chat(),
            text: text.to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        log.write(other_device(), asks(None, new_chat));
        let title = log.state.chat_view().unwrap().title;
        assert_eq!(title, "Can you plan three days in Lisbon?");
    }

    /// The settings show their effort, and the one a new chat runs with: the
    /// same where its model takes it, else none. Cleared, both are none. An
    /// older device that changes another setting writes the effort back.
    #[test]
    fn the_settings_keep_an_effort_an_older_device_doesnt_know() {
        /// The settings as an older device reads and writes them.
        #[derive(serde::Serialize, serde::Deserialize)]
        struct Older {
            #[serde(default)]
            memory: bool,
            #[serde(flatten)]
            rest: Map<String, serde_json::Value>,
        }

        let mut log = started();
        let shown = |log: &Log| {
            let view = log.state.settings_view();
            (view.effort, view.new_chat_effort)
        };
        log.state.models = vec![model_taking("glm-5.3", &["low", "max"])];
        assert_eq!(shown(&log), (None, None));

        let max = || Some("max".to_owned());
        set_effort(&mut log, Some("max"));
        assert_eq!(shown(&log), (max(), max()));

        let latest = serde_json::to_value(log.state.settings()).unwrap();
        let mut older = serde_json::from_value::<Older>(latest).unwrap();
        assert_eq!(older.rest["effort"], "max");
        older.memory = false;
        let written = serde_json::to_value(older).unwrap();
        let written = serde_json::from_value::<Settings>(written).unwrap();
        log.write(other_device(), Body::Settings(written));
        assert!(!log.state.settings_view().memory);
        assert_eq!(shown(&log), (max(), max()));

        log.state.models = vec![model_taking("glm-5.3", &["low"])];
        assert_eq!(shown(&log), (max(), None));
        set_effort(&mut log, None);
        assert_eq!(shown(&log), (None, None));
    }

    /// The `settings` records of this device that the log doesn't have yet.
    fn settings_written(log: &Log) -> Vec<Settings> {
        let bodies = log.state.outbox.iter().map(|mine| &mine.record.body);
        let settings = bodies.filter_map(|body| match body {
            Body::Settings(settings) => Some(settings.clone()),
            _ => None,
        });
        settings.collect()
    }

    /// Settings changed while this device's copy of the log is behind show
    /// at once, and are written once the copy is up to date: as one record,
    /// which is the latest settings then, another device's, with the changes
    /// in the order made.
    #[test]
    fn settings_changed_behind_the_log_are_written_at_its_end() {
        let mut log = started();
        let keys = keys();
        let effort = |effort: &str| Some(Effort::from(effort));
        let kimi = || Some(ModelId::from("kimi-k3"));
        let shown = |log: &Log| {
            let view = log.state.settings_view();
            (view.model, view.effort, view.mode)
        };
        let change = |log: &mut Log, change: SettingChange| {
            let _ = log.state.change_settings(vec![change]);
        };

        // One that follows a change of the same field takes its place.
        change(&mut log, SettingChange::Effort(effort("low")));
        change(&mut log, SettingChange::Effort(effort("high")));
        change(&mut log, SettingChange::Model(kimi()));
        change(&mut log, SettingChange::Effort(effort("max")));
        let kept = [
            SettingChange::Effort(effort("high")),
            SettingChange::Model(kimi()),
            SettingChange::Effort(effort("max")),
        ];
        assert_eq!(log.state.setting_changes.changes, kept);
        assert!(log.state.outbox.is_empty());
        let (kimi_shown, max) =
            (Some("kimi-k3".to_owned()), Some("max".to_owned()));
        let both = (kimi_shown.clone(), max.clone(), ApprovalMode::Auto);
        assert_eq!(shown(&log), both);

        // Another device sets the mode meanwhile.
        let theirs = log.state.settings_with(&[SettingChange::Mode(Mode::Ask)]);
        log.write(other_device(), Body::Settings(theirs.clone()));
        assert_eq!(
            shown(&log),
            (kimi_shown.clone(), max.clone(), ApprovalMode::Ask)
        );
        let _ = log.state.set_sync(SyncState::Live);
        log.state.write_settings(0, &keys).unwrap();
        let written = Settings {
            model: kimi(),
            effort: effort("max"),
            ..theirs
        };
        assert_eq!(settings_written(&log), [written]);
        assert!(log.state.setting_changes.changes.is_empty());
        assert_eq!(shown(&log), (kimi_shown, max, ApprovalMode::Ask));
    }

    /// Settings changed that leave the latest as they are write nothing: a
    /// change made behind the log and taken back, and one made to what the
    /// settings hold. Any other is written, but not by the change itself,
    /// even on a copy of the log that shows up to date: only once the sync
    /// writes the changes it keeps.
    #[test]
    fn a_setting_left_as_it_is_writes_nothing() {
        let mut log = started();
        let keys = keys();
        let change = |log: &mut Log, effort: Option<&str>| {
            let effort = SettingChange::Effort(effort.map(Effort::from));
            let _ = log.state.change_settings(vec![effort]);
        };

        change(&mut log, Some("high"));
        change(&mut log, None);
        assert_eq!(log.state.setting_changes.changes.len(), 1);
        let _ = log.state.set_sync(SyncState::Live);
        log.state.write_settings(0, &keys).unwrap();
        assert!(log.state.setting_changes.changes.is_empty());
        assert!(log.state.outbox.is_empty());

        set_effort(&mut log, Some("max"));
        change(&mut log, Some("max"));
        log.state.write_settings(0, &keys).unwrap();
        assert!(log.state.setting_changes.changes.is_empty());
        assert!(log.state.outbox.is_empty());

        change(&mut log, Some("high"));
        assert_eq!(log.state.setting_changes.changes.len(), 1);
        assert!(log.state.outbox.is_empty());
        log.state.write_settings(0, &keys).unwrap();
        assert!(log.state.setting_changes.changes.is_empty());
        let written = settings_written(&log);
        let efforts = written.iter().map(|s| s.effort.as_ref().map(|e| &*e.0));
        assert_eq!(efforts.collect::<Vec<_>>(), [Some("high")]);
    }

    /// A page that sets the settings changes those in which it differs from
    /// the settings as they show, this device's changes that no record holds
    /// yet included. A mode this version doesn't know shows as `ask`, and
    /// isn't changed by a page that sends `ask`.
    #[test]
    fn a_page_changes_the_settings_it_shows_otherwise() {
        let mut log = started();
        let kimi = || Some(ModelId::from("kimi-k3"));
        let (auto, send) = (Mode::Auto, LogSendMode::default());
        let state = &log.state;
        assert!(state.page_changes(None, false, auto, send, true).is_empty());
        let changes = state.page_changes(kimi(), false, auto, send, false);
        let both = [SettingChange::Model(kimi()), SettingChange::Memory(false)];
        assert_eq!(changes, both);

        let later = serde_json::json!({
            "model": null,
            "mode": "yolo",
            "unattended": true,
            "wallet_budget": null,
        });
        let later = serde_json::from_value::<Settings>(later).unwrap();
        log.write(other_device(), Body::Settings(later));
        let state = &mut log.state;
        let ask = Mode::Ask;
        assert!(state.page_changes(None, false, ask, send, true).is_empty());
        let changes = state.page_changes(None, false, auto, send, true);
        assert_eq!(changes, [SettingChange::Mode(auto)]);

        let model = vec![SettingChange::Model(kimi())];
        let _ = state.change_settings(model);
        assert!(
            state
                .page_changes(kimi(), false, ask, send, true)
                .is_empty()
        );
        let changes = state.page_changes(None, false, ask, send, true);
        assert_eq!(changes, [SettingChange::Model(None)]);
    }

    /// An effort picked for a new chat is the settings' only while their
    /// `effort_fixed` is unset. Settings fix an effort, which a pick then
    /// leaves as it is, and "Last used" unfixes it and leaves the effort.
    /// Each shows at once, and is written, once the sync writes what it
    /// keeps, if it changes anything.
    #[test]
    fn an_effort_picked_is_the_settings_only_while_unfixed() {
        let mut log = started();
        let keys = keys();
        let _ = log.state.set_sync(SyncState::Live);
        let effort = |effort: &str| Some(Effort::from(effort));
        let pick = |e: &str| vec![SettingChange::PickedEffort(effort(e))];
        let fix = |e: &str| {
            vec![
                SettingChange::Effort(effort(e)),
                SettingChange::EffortFixed(true),
            ]
        };
        let unfix = || vec![SettingChange::EffortFixed(false)];
        // What the settings show, and the records written so far.
        let change = |log: &mut Log, changes: Vec<SettingChange>| {
            let _ = log.state.change_settings(changes);
            log.state.write_settings(0, &keys).unwrap();
            let view = log.state.settings_view();
            let written = settings_written(log);
            let latest = written.last().expect("Written");
            assert_eq!(
                view.effort,
                latest.effort.as_ref().map(|e| e.0.clone())
            );
            assert_eq!(view.effort_fixed, latest.effort_fixed);
            (view.effort, view.effort_fixed, written.len())
        };
        let (low, high) = (Some("low".to_owned()), Some("high".to_owned()));

        assert_eq!(change(&mut log, pick("low")), (low, false, 1));
        assert_eq!(change(&mut log, fix("high")), (high.clone(), true, 2));
        assert_eq!(change(&mut log, pick("low")), (high.clone(), true, 2));
        assert_eq!(change(&mut log, unfix()), (high, false, 3));
        let max = Some("max".to_owned());
        assert_eq!(change(&mut log, pick("max")), (max, false, 4));
    }

    /// An effort picked for a new chat on a device behind the log shows at
    /// once, by the settings the device holds. If another device has fixed
    /// the effort meanwhile, the pick is dropped once this one has caught
    /// up: the settings stay as the other device wrote them, and nothing is
    /// written.
    #[test]
    fn an_effort_picked_behind_the_log_yields_to_one_fixed_since() {
        let mut log = started();
        let keys = keys();
        let shown = |log: &Log| {
            let view = log.state.settings_view();
            (view.effort, view.effort_fixed, view.pending)
        };
        let effort = |effort: &str| Some(Effort::from(effort));
        let (low, max) = (Some("low".to_owned()), Some("max".to_owned()));

        let picked = vec![SettingChange::PickedEffort(effort("max"))];
        let _ = log.state.change_settings(picked);
        assert_eq!(shown(&log), (max, false, true));

        let fixed = [
            SettingChange::Effort(effort("low")),
            SettingChange::EffortFixed(true),
        ];
        let theirs = log.state.settings_with(&fixed);
        log.write(other_device(), Body::Settings(theirs));
        assert_eq!(shown(&log), (low.clone(), true, true));
        let _ = log.state.set_sync(SyncState::Live);
        log.state.write_settings(0, &keys).unwrap();
        assert!(settings_written(&log).is_empty());
        assert_eq!(shown(&log), (low, true, false));
    }

    /// The settings are `pending` while this device keeps a change of
    /// theirs, and then while the log lacks the record it wrote of them.
    #[test]
    fn the_settings_are_pending_until_the_log_has_a_change() {
        let mut log = started();
        let keys = keys();
        let pending = |log: &Log| log.state.settings_view().pending;
        assert!(!pending(&log));

        let high = vec![SettingChange::Effort(Some(Effort::from("high")))];
        let _ = log.state.change_settings(high);
        assert!(log.state.outbox.is_empty());
        assert!(pending(&log));

        let _ = log.state.set_sync(SyncState::Live);
        log.state.write_settings(0, &keys).unwrap();
        assert!(log.state.setting_changes.changes.is_empty());
        assert!(pending(&log));

        let written = log.state.outbox[0].record.clone();
        log.append(written);
        assert!(log.state.outbox.is_empty());
        assert!(!pending(&log));
    }

    /// The settings are `loading` until a sync of this device has reached
    /// the log's end since it unlocked, and not again once it has, offline
    /// or not.
    #[test]
    fn the_settings_load_until_the_log_is_read_to_its_end() {
        let mut log = started();
        let loading = |log: &Log| log.state.settings_view().loading;
        assert!(!loading(&log));
        log.state.caught_up = false;
        assert!(loading(&log));
        log.state.caught_up = true;
        log.state.first_sync = true;
        assert!(loading(&log));

        let _ = log.state.set_sync(SyncState::Live);
        assert!(!loading(&log));
        let error = ErrorView::unreachable_retrying("lexe.bot");
        let _ = log.state.set_sync(SyncState::Offline { error });
        assert!(!loading(&log));
    }

    /// A chat shows the effort that this device's `set_effort` asked its
    /// home for, the last of them, until the home has answered each, taken
    /// or refused. Another device's shows nothing, nor does one for
    /// another chat. A chat that its home hasn't made yet shows it too.
    #[test]
    fn a_chat_shows_the_effort_this_device_asked_for() {
        let mut log = started();
        let asked = |log: &Log| log.state.chat_view().unwrap().asked_effort;
        let ask_of = |chat: ChatId, effort: Option<&str>| {
            let effort = effort.map(Effort::from);
            asks(Some(chat), Request::SetEffort { effort })
        };
        let ask = |effort: Option<&str>| ask_of(chat(), effort);
        let new_chat = |chat: ChatId| Request::NewChat {
            chat,
            text: "Hi".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        let view = |effort: Option<&str>| {
            let effort = effort.map(str::to_owned);
            Some(AskedEffortView { effort })
        };
        let ack = |re: RecordRef, outcome: Outcome| Body::Ack {
            re,
            outcome,
            cut: false,
        };
        assert_eq!(asked(&log), None);
        log.write(other_device(), ask(Some("low")));
        assert_eq!(asked(&log), None);
        let other = ChatId::from_array([0xc2; 16]);
        log.write(device(), asks(None, new_chat(other)));
        log.write(device(), ask_of(other, Some("low")));
        assert_eq!(asked(&log), None);

        let high = log.write(device(), ask(Some("high")));
        assert_eq!(asked(&log), view(Some("high")));
        // One that the log doesn't have yet, for the model's default.
        let default = log.state.write(0, ask(None), &keys()).unwrap();
        assert_eq!(asked(&log), view(None));
        log.write(home().into(), ack(high, Outcome::Done));
        assert_eq!(asked(&log), view(None));

        let default = log.append(default);
        assert_eq!(asked(&log), view(None));
        let message = "This model doesn't take that effort.".to_owned();
        log.write(home().into(), ack(default, Outcome::Failed { message }));
        assert_eq!(asked(&log), None);

        let mut log = Log::new();
        log.write(device(), asks(None, new_chat(chat())));
        assert_eq!(asked(&log), None);
        log.write(device(), ask(Some("high")));
        assert_eq!(asked(&log), view(Some("high")));
    }

    #[test]
    fn privacy_enforcement_follows_each_homes_last_status() {
        let (mut state, cloud, machine) = with_homes();
        let status = |enforces| {
            let mut message = serde_json::json!({
                "kind": "status", "computer": "ready", "runs": []
            });
            if enforces {
                message["enforces_tee_only"] = true.into();
            }
            serde_json::from_value(message).unwrap()
        };
        let enforcing = |state: &AccountState| {
            state
                .home_views()
                .into_iter()
                .filter(|h| h.enforces_tee_only)
                .map(|h| h.id)
                .collect::<Vec<_>>()
        };

        assert!(enforcing(&state).is_empty());
        state.on_message(cloud, status(true), 0);
        state.on_message(machine, status(false), 0);
        state.session_ended(cloud, 0);
        assert_eq!(enforcing(&state), [cloud.to_string()]);
        state.on_message(machine, status(true), 0);
        state.on_message(cloud, status(false), 0);
        assert_eq!(enforcing(&state), [machine.to_string()]);
    }

    /// A home lacks efforts once a status of its comes without
    /// `sets_effort`, and until one comes with it, through the end of its
    /// session. Before any status, it doesn't.
    #[test]
    fn a_home_lacks_effort_only_once_its_status_says_so() {
        let mut log = started();
        let lacks = |log: &Log| log.state.home_views()[0].lacks_effort;
        let status = |sets_effort| ToClient::Status {
            computer: ComputerState::Ready,
            runs: Vec::new(),
            sandbox: None,
            lexebot: None,
            update: None,
            halted: None,
            disk: None,
            changes_files: false,
            checks_writes: false,
            watches_files: false,
            has_trash: false,
            sets_secret_uses: false,
            stops_through: true,
            sets_effort,
            selects_model: false,
            shares_files: false,
            enforces_tee_only: false,
            incognito: false,
            no_computer: false,
            privacy_edit: None,
            reaches_outside_tee: false,
            enclaves: None,
        };

        assert!(!lacks(&log));
        log.state.on_message(home(), status(true), 0);
        assert!(!lacks(&log));
        log.state.on_message(home(), status(false), 0);
        assert!(lacks(&log));
        log.state.session_ended(home(), 0);
        assert!(lacks(&log));
        log.state.on_message(home(), status(true), 0);
        assert!(!lacks(&log));
        log.state.session_ended(home(), 0);
        assert!(!lacks(&log));
    }

    /// On the free tier, a chat, a chat being made and a new chat show the
    /// one model its homes run, whatever they or the settings pick, and a
    /// picker shows the others as a plan's. The settings keep their pick,
    /// which a plan runs again.
    #[test]
    fn the_free_tier_runs_its_one_model() {
        let mut log = started();
        // Chats being made: a new chat that picks a model, and a fork.
        let made = ChatId::from_array([0xc2; 16]);
        let forked = ChatId::from_array([0xc3; 16]);
        let making = |log: &mut Log| {
            let [made, forked] = [made, forked].map(|id| {
                log.state.open = Some(id);
                log.state.chat_view().unwrap().model
            });
            log.state.open = Some(chat());
            (made, forked)
        };
        let shown = |log: &Log| {
            let chat = log.state.chat_view().unwrap().model;
            let settings = log.state.settings_view();
            let models = log.state.model_views().into_iter();
            let with_plan = models.map(|m| m.with_plan);
            let with_plan = with_plan.collect::<Vec<_>>();
            (chat, settings.new_chat_model, settings.model, with_plan)
        };
        let model = |id: &str, free: bool| api::ModelInfo {
            id: ModelId::from(id),
            name: id.to_owned(),
            list_price: None,
            price: None,
            sees_images: false,
            efforts: Vec::new(),
            free,
            level: PrivacyLevel::Tee,
        };
        log.state.set_models(ModelsResponse {
            models: vec![model("glm-5.3", true), model("kimi-k3", false)],
            default: ModelId::from("glm-5.3"),
            outside: Vec::new(),
        });
        let kimi = || Some(ModelId::from("kimi-k3"));
        let settings = log.state.settings_with(&[SettingChange::Model(kimi())]);
        log.write(other_device(), Body::Settings(settings));
        let opened = Body::Chat {
            chat: chat(),
            home: home(),
            title: "Hi".to_owned(),
            model: kimi(),
            effort: None,
            level: None,
            re: None,
        };
        log.write(home().into(), opened);
        let new_chat = Request::NewChat {
            chat: made,
            text: "Hey".to_owned(),
            attachments: Vec::new(),
            model: kimi(),
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        log.write(other_device(), asks(None, new_chat));
        let fork = Request::Fork {
            chat: forked,
            from_chat: chat(),
            head: None,
        };
        log.write(other_device(), asks(None, fork));
        let picked = Some("kimi-k3".to_owned());
        let picks = |id: &str| (Some(id.to_owned()), Some(id.to_owned()));

        // Before any credit shows, and off the free tier, the picks run.
        let (chat, new_chat, setting, with_plan) = shown(&log);
        assert_eq!((chat, new_chat), picks("kimi-k3"));
        assert_eq!((setting, with_plan), (picked.clone(), vec![None, None]));
        log.state.read_credit(credits(5_000_000));
        assert_eq!(shown(&log).3, [None, None]);

        assert_eq!(making(&mut log), picks("kimi-k3"));

        log.state.read_credit(free(0, None, 0));
        let (chat, new_chat, setting, with_plan) = shown(&log);
        assert_eq!((chat, new_chat), picks("glm-5.3"));
        let plan = Some("With a plan".to_owned());
        assert_eq!((setting, with_plan), (picked.clone(), vec![None, plan]));
        assert_eq!(making(&mut log), picks("glm-5.3"));

        // From Free to a plan, the picks run again.
        log.state.read_credit(credits(5_000_000));
        let (chat, new_chat, setting, with_plan) = shown(&log);
        assert_eq!((chat, new_chat), picks("kimi-k3"));
        assert_eq!((setting, with_plan), (picked, vec![None, None]));
        assert_eq!(making(&mut log), picks("kimi-k3"));
        log.state.read_credit(free(0, None, 0));

        // A server from before marks none, and the picks run.
        log.state.set_models(ModelsResponse {
            models: vec![model("glm-5.3", false), model("kimi-k3", false)],
            default: ModelId::from("glm-5.3"),
            outside: Vec::new(),
        });
        let (chat, new_chat, _, with_plan) = shown(&log);
        assert_eq!((chat, new_chat), picks("kimi-k3"));
        assert_eq!(with_plan, [None, None]);
    }

    /// A chat shows the level its records name, else, as one made without a
    /// turn, its next turn's: the least private of its model's and its
    /// home's, by the cloud home's kept report, which its status leaves, or
    /// by a machine home's status in its session. Neither shows until its
    /// home has reported.
    #[test]
    fn a_chat_shows_its_level() {
        use PrivacyLevelView::{Tee, Unchecked, Zdr};
        use lexe_bot_core::enclave::Enclaves;

        let shown = |log: &Log| {
            let header = log.state.chat_view().expect("Open").level;
            assert_eq!(log.state.chat_summaries()[0].level, header);
            let homes = log.state.home_views();
            (header, homes[0].level)
        };
        let models = |level| {
            vec![ModelView {
                id: "glm-5.3".to_owned(),
                name: "GLM 5.3".to_owned(),
                default: true,
                relative_cost: None,
                price: None,
                sees_images: false,
                with_plan: None,
                efforts: Vec::new(),
                level,
            }]
        };
        let made = |mut log: Log, level: Option<PrivacyLevel>| {
            let chat = Body::Chat {
                chat: chat(),
                home: home(),
                title: "Hi".to_owned(),
                model: None,
                effort: None,
                level,
                re: None,
            };
            log.write(home().into(), chat);
            log
        };
        let status = |models: Option<EnclaveCheck>| ToClient::Status {
            computer: ComputerState::Ready,
            runs: Vec::new(),
            sandbox: None,
            lexebot: None,
            update: None,
            halted: None,
            disk: None,
            changes_files: false,
            checks_writes: false,
            watches_files: false,
            has_trash: false,
            sets_secret_uses: false,
            stops_through: true,
            sets_effort: false,
            selects_model: false,
            shares_files: false,
            enforces_tee_only: false,
            incognito: false,
            no_computer: false,
            privacy_edit: None,
            reaches_outside_tee: false,
            enclaves: models.map(|models| Enclaves {
                models,
                search: None,
            }),
        };

        let mut log = made(Log::new(), None);
        log.state.models = models(Tee);
        log.state
            .on_message(home(), status(Some(EnclaveCheck::Direct)), 0);
        assert_eq!(shown(&log), (None, None));
        let verified = EnclaveCheck::Verified(Box::new(router_report(0)));
        let report = Enclaves {
            models: verified,
            search: None,
        };
        log.state.verification.enclaves = Some(EnclaveChecks::new(0, report));
        assert_eq!(shown(&log), (Some(Tee), Some(Tee)));
        log.state.models = models(Zdr);
        assert_eq!(shown(&log), (Some(Zdr), Some(Tee)));
        let log = made(log, Some(PrivacyLevel::Unchecked));
        assert_eq!(shown(&log), (Some(Unchecked), Some(Tee)));

        let machine = Log::with_home(LogHomeKind::Machine);
        let mut log = made(machine, None);
        log.state.models = models(Tee);
        assert_eq!(shown(&log), (None, None));
        log.state
            .on_message(home(), status(Some(EnclaveCheck::Direct)), 0);
        assert_eq!(shown(&log), (Some(Unchecked), Some(Unchecked)));
        log.state
            .on_message(home(), status(Some(EnclaveCheck::Checking)), 0);
        assert_eq!(shown(&log), (Some(Tee), Some(Tee)));
        // Its check goes with its session.
        log.state.session_ended(home(), 0);
        assert_eq!(shown(&log), (None, None));
        log.state
            .on_message(home(), status(Some(EnclaveCheck::Checking)), 0);
        // An older `lexebot` reports none.
        log.state.on_message(home(), status(None), 0);
        assert_eq!(shown(&log), (None, None));
    }

    /// A chat from before levels that has nodes shows no level until a turn
    /// records one: moved to a ZDR model for a turn, it shows ZDR once moved
    /// back, as its records name.
    #[test]
    fn a_chat_from_before_levels_shows_where_it_went() {
        use PrivacyLevelView::{Tee, Zdr};
        use lexe_bot_core::enclave::Enclaves;

        let model = |id: &str, level| ModelView {
            id: id.to_owned(),
            name: id.to_owned(),
            default: id == "glm-5.3",
            relative_cost: None,
            price: None,
            sees_images: false,
            with_plan: None,
            efforts: Vec::new(),
            level,
        };
        let mut log = started();
        log.state.models = vec![model("glm-5.3", Tee), model("kimi-k3", Zdr)];
        let report = Enclaves {
            models: EnclaveCheck::Verified(Box::new(router_report(0))),
            search: None,
        };
        log.state.verification.enclaves = Some(EnclaveChecks::new(0, report));
        let shown = |log: &Log| log.state.chat_view().expect("Open").level;
        let record = |log: &mut Log, model: &str, level| {
            let chat = Body::Chat {
                chat: chat(),
                home: home(),
                title: "Hi".to_owned(),
                model: Some(ModelId::from(model)),
                effort: None,
                level,
                re: None,
            };
            log.write(home().into(), chat);
        };

        assert_eq!(shown(&log), None);
        record(&mut log, "kimi-k3", None);
        assert_eq!(shown(&log), None);
        // Its turn records ZDR, which the move back copies.
        record(&mut log, "kimi-k3", Some(PrivacyLevel::Zdr));
        record(&mut log, "glm-5.3", Some(PrivacyLevel::Zdr));
        assert_eq!(shown(&log), Some(Zdr));
    }

    /// A chat that its home makes a bot shows so in its summary and its
    /// header, with its ghost and since when, until it is a chat again.
    #[test]
    fn a_bot_shows_in_its_summary() {
        let mut log = started();
        let shown = |log: &Log| {
            let header = log.state.chat_view().expect("Open").bot;
            assert_eq!(log.state.chat_summaries()[0].bot, header);
            header
        };
        assert_eq!(shown(&log), None);

        let tall = GhostView {
            color: GhostColor::Plum,
            shape: GhostShape::Tall,
        };
        write_bot(&mut log, Some(tall.into()));
        let since = log.state.model.bot(&chat()).expect("A bot").since;
        let view = BotView {
            color: Some(tall.color),
            shape: Some(tall.shape),
            since,
            pin: None,
            pending: false,
        };
        assert_eq!(shown(&log), Some(view));

        write_bot(&mut log, None);
        assert_eq!(shown(&log), None);
    }

    /// No `bot` record moves its chat in the list: a ghost that changes
    /// leaves an older bot below a newer chat.
    #[test]
    fn a_ghost_change_keeps_the_order() {
        let mut log = started();
        let newer = ChatId::from_array([0xc2; 16]);
        let titled = Body::Chat {
            chat: newer,
            home: home(),
            title: "Later".to_owned(),
            model: None,
            effort: None,
            level: None,
            re: None,
        };
        log.write(home().into(), titled);
        let order = |log: &Log| {
            let chats = log.state.chat_summaries().into_iter();
            chats.map(|chat| chat.id).collect::<Vec<_>>()
        };
        let before = order(&log);
        assert_eq!(before, [newer.to_string(), chat().to_string()]);

        for color in [GhostColor::Lime, GhostColor::Pink] {
            let shape = GhostShape::Round;
            write_bot(&mut log, Some(GhostView { color, shape }.into()));
            assert_eq!(order(&log), before);
        }
    }

    /// Pinned bots show first, the earliest pinned first, then the rest
    /// by last activity.
    #[test]
    fn pinned_bots_show_first() {
        let mut log = started();
        let older = ChatId::from_array([0xc2; 16]);
        let newer = ChatId::from_array([0xc3; 16]);
        for (chat, title) in [(older, "Plants"), (newer, "Trips")] {
            let titled = Body::Chat {
                chat,
                home: home(),
                title: title.to_owned(),
                model: None,
                effort: None,
                level: None,
                re: None,
            };
            log.write(home().into(), titled);
        }
        let lime = GhostView {
            color: GhostColor::Lime,
            shape: GhostShape::Round,
        };
        let pin = |log: &mut Log, chat, pin| {
            let ghost = Some(lime.into());
            log.write(home().into(), Body::Bot { chat, ghost, pin });
            let chats = log.state.chat_summaries().into_iter();
            chats.map(|chat| chat.id).collect::<Vec<_>>()
        };
        let ids = |chats: [ChatId; 3]| chats.map(|chat| chat.to_string());
        assert_eq!(pin(&mut log, older, true), ids([older, newer, chat()]));
        assert_eq!(pin(&mut log, chat(), true), ids([older, chat(), newer]));
        assert_eq!(pin(&mut log, older, false), ids([chat(), newer, older]));
    }

    /// Pinned bots show in the order of the latest `bot_order` record,
    /// whichever device wrote it, and this device's unsent one shows at once,
    /// which an older record from another device arriving first doesn't
    /// undo. A bot pinned after the order, or unpinned and pinned again,
    /// comes after the bots it names.
    #[test]
    fn pinned_bots_show_in_the_persons_order() {
        let mut log = started();
        let [a, b, c] =
            [0xc2, 0xc3, 0xc4].map(|byte| ChatId::from_array([byte; 16]));
        for chat in [a, b, c] {
            let titled = Body::Chat {
                chat,
                home: home(),
                title: "Plants".to_owned(),
                model: None,
                effort: None,
                level: None,
                re: None,
            };
            log.write(home().into(), titled);
        }
        let lime = GhostView {
            color: GhostColor::Lime,
            shape: GhostShape::Round,
        };
        let pin = |log: &mut Log, chat, pin| {
            let ghost = Some(lime.into());
            log.write(home().into(), Body::Bot { chat, ghost, pin });
        };
        let order = |bots: &[ChatId]| Body::BotOrder {
            bots: bots.to_vec(),
        };
        let shown = |log: &Log| {
            let chats = log.state.chat_summaries().into_iter();
            chats.map(|chat| chat.id).collect::<Vec<_>>()
        };
        let ids = |chats: [ChatId; 4]| chats.map(|chat| chat.to_string());

        pin(&mut log, a, true);
        pin(&mut log, b, true);
        assert_eq!(shown(&log), ids([a, b, c, chat()]));
        log.write(other_device(), order(&[b, a]));
        assert_eq!(shown(&log), ids([b, a, c, chat()]));

        pin(&mut log, chat(), true);
        assert_eq!(shown(&log), ids([b, a, chat(), c]));
        pin(&mut log, b, false);
        pin(&mut log, b, true);
        assert_eq!(shown(&log), ids([a, chat(), b, c]));

        let mine = order(&[chat(), b, a]);
        log.state.write(0, mine, &keys()).unwrap();
        assert_eq!(shown(&log), ids([chat(), b, a, c]));
        log.write(other_device(), order(&[a, b, chat()]));
        assert_eq!(shown(&log), ids([chat(), b, a, c]));
    }

    /// A ghost of a color or a shape this version doesn't know shows the
    /// rest, for a UI to draw the fallback.
    #[test]
    fn an_unknown_ghost_is_none() {
        let mut log = started();
        let ghost = serde_json::json!({ "color": "gold", "shape": "waves" });
        write_bot(&mut log, Some(serde_json::from_value(ghost).unwrap()));
        let bot = log.state.chat_view().expect("Open").bot.expect("A bot");
        assert_eq!((bot.color, bot.shape), (None, Some(GhostShape::Waves)));
    }

    /// A picker offers core's colors and shapes in core's order, and
    /// suggests the first ghost whose color and shape no bot has.
    #[test]
    fn free_ghost_follows_offered_order() {
        let mut log = started();
        log.state.bots = true;
        let view = log.state.bots_view().expect("Shows bots");
        let colors = ghost::GhostColor::OFFERED.len();
        let shapes = ghost::GhostShape::OFFERED.len();
        assert_eq!(view.offered_colors.len(), colors);
        assert_eq!(view.offered_shapes.len(), shapes);
        let pair = |color, shape| GhostView { color, shape };
        let first = pair(view.offered_colors[0], view.offered_shapes[0]);
        assert_eq!(first, pair(GhostColor::Lime, GhostShape::Round));
        assert_eq!(view.free_ghost, first);

        write_bot(&mut log, Some(first.into()));
        let free = log.state.bots_view().expect("Shows bots").free_ghost;
        assert_eq!(free, pair(GhostColor::Aqua, GhostShape::Tall));
    }

    /// A `set_bot` of any device's shows at once, with the name, the ghost
    /// and the pin it asks for and the bot pending, until the home answers.
    /// One that ends the bot shows the chat as a chat at once.
    #[test]
    fn pending_set_bot_shows_at_once() {
        let mut log = started();
        let shown = |log: &Log| {
            let header = log.state.chat_view().expect("Open");
            (header.title, header.bot)
        };
        let plum = GhostView {
            color: GhostColor::Plum,
            shape: GhostShape::Tall,
        };
        let asked = Request::SetBot {
            name: Some("Shopper".to_owned()),
            ghost: Some(plum.into()),
            pin: Some(true),
        };
        let re = log.write(other_device(), asks(Some(chat()), asked));
        let (title, bot) = shown(&log);
        let bot = bot.expect("A bot");
        assert_eq!(title, "Shopper");
        assert_eq!(bot.color, Some(GhostColor::Plum));
        assert!(bot.pin.is_some() && bot.pending);

        // The home renames the chat, makes it a bot, and answers.
        let titled = Body::Chat {
            chat: chat(),
            home: home(),
            title: "Shopper".to_owned(),
            model: None,
            effort: None,
            level: None,
            re: None,
        };
        log.write(home().into(), titled);
        let bot = Body::Bot {
            chat: chat(),
            ghost: Some(plum.into()),
            pin: true,
        };
        log.write(home().into(), bot);
        let outcome = Outcome::Done;
        log.write(
            home().into(),
            Body::Ack {
                re,
                outcome,
                cut: false,
            },
        );
        let (title, bot) = shown(&log);
        let bot = bot.expect("A bot");
        assert_eq!(title, "Shopper");
        assert!(bot.pin.is_some() && !bot.pending);

        let end = Request::SetBot {
            name: None,
            ghost: None,
            pin: None,
        };
        log.write(other_device(), asks(Some(chat()), end));
        assert_eq!(shown(&log), ("Shopper".to_owned(), None));
        assert_eq!(log.state.chat_summaries()[0].bot, None);
    }

    /// A routine of the open chat: a one-off at `at`, or with `None` one
    /// that repeats daily.
    fn in_open_chat(id: u8, at: Option<u64>) -> Body {
        let schedule = match at {
            Some(at) => Schedule::At { at },
            None => Schedule::Cron {
                expr: "0 9 * * *".to_owned(),
                tz: "UTC".to_owned(),
            },
        };
        let routine = Routine {
            id: RoutineId::from_array([id; 16]),
            home: home(),
            schedule: schedule.into(),
            prompt: "Check the prices".to_owned(),
            name: None,
            chat: Some(chat()),
            own_chat: None,
            enabled: true,
            auto: false,
            deleted: false,
            rest: Map::new(),
        };
        Body::Routine { routine, re: None }
    }

    /// The open chat, made a bot by its home, with a routine that repeats
    /// and a one-off.
    fn bot_with_routines() -> Log {
        let mut log = started();
        let plum = GhostView {
            color: GhostColor::Plum,
            shape: GhostShape::Tall,
        };
        write_bot(&mut log, Some(plum.into()));
        for routine in [in_open_chat(1, None), in_open_chat(2, Some(5))] {
            log.write(home().into(), routine);
        }
        log
    }

    /// How many routines show.
    fn routines_shown(log: &Log) -> usize {
        log.state.routine_views(0).len()
    }

    /// An ask that makes a bot a chat again takes the bot's routines from
    /// the views at once, as its home deletes them.
    #[test]
    fn an_ending_bots_routines_go_at_once() {
        let mut log = bot_with_routines();
        assert_eq!(routines_shown(&log), 2);

        let end = Request::SetBot {
            name: None,
            ghost: None,
            pin: None,
        };
        log.write(other_device(), asks(Some(chat()), end));
        assert_eq!(routines_shown(&log), 0);
    }

    /// An ask that makes a bot a chat again frees the bot's ghost at once,
    /// for a picker to suggest and a `set_bot` with no ghost to ask for.
    #[test]
    fn an_ending_bots_ghost_is_free_at_once() {
        let mut log = started();
        log.state.bots = true;
        let lime = GhostView {
            color: GhostColor::Lime,
            shape: GhostShape::Round,
        };
        write_bot(&mut log, Some(lime.into()));
        let free = |log: &Log| log.state.bots_view().expect("Shows").free_ghost;
        assert_ne!(free(&log), lime);

        let end = Request::SetBot {
            name: None,
            ghost: None,
            pin: None,
        };
        log.write(other_device(), asks(Some(chat()), end));
        assert_eq!(free(&log), lime);
        let asked = log.state.asked_ghost(chat(), None, None);
        assert_eq!(asked, Ghost::from(lime));
    }

    /// A bot's routines show again once its home refuses to make it a chat
    /// again.
    #[test]
    fn a_refused_end_brings_the_routines_back() {
        let mut log = bot_with_routines();
        let end = Request::SetBot {
            name: None,
            ghost: None,
            pin: None,
        };
        let re = log.write(other_device(), asks(Some(chat()), end));
        assert_eq!(routines_shown(&log), 0);

        let message = "No".to_owned();
        let outcome = Outcome::Failed { message };
        log.write(
            home().into(),
            Body::Ack {
                re,
                outcome,
                cut: false,
            },
        );
        assert_eq!(routines_shown(&log), 2);
    }

    /// A deleted bot's routines go from the views, one-offs too, whether
    /// another device deleted it or this one's delete is on its way. A
    /// one-off of a deleted chat that was never a bot stays, as its home
    /// runs it in a new chat.
    #[test]
    fn a_deleted_bots_routines_go() {
        let mut log = bot_with_routines();
        log.write(other_device(), Body::Delete { chat: chat() });
        assert_eq!(routines_shown(&log), 0);

        let mut log = bot_with_routines();
        let delete = Body::Delete { chat: chat() };
        log.state.write(0, delete, &keys()).unwrap();
        assert_eq!(routines_shown(&log), 0);

        let mut log = started();
        log.write(home().into(), in_open_chat(2, Some(5)));
        log.write(other_device(), Body::Delete { chat: chat() });
        assert_eq!(routines_shown(&log), 1);
    }

    /// A routine shows where it posts, and whether its chat was deleted, by
    /// another device or by this one, whose delete is on its way. A first
    /// sync, which may not have read the chat yet, never says it was
    /// deleted.
    #[test]
    fn a_routine_shows_where_it_posts() {
        let in_chat = || match in_open_chat(1, None) {
            Body::Routine { routine, .. } => routine,
            _ => unreachable!("A routine"),
        };
        let own = |name: Option<&str>| {
            Some(Box::new(OwnChat {
                name: name.map(str::to_owned),
                rest: Map::new(),
            }))
        };
        let posts = |log: &mut Log, routine: Routine| {
            log.write(home().into(), Body::Routine { routine, re: None });
            shows(log)
        };
        fn shows(log: &Log) -> (RoutineChatView, bool) {
            let view = log.state.routine_views(0).pop().expect("A routine");
            (view.posts, view.chat_deleted)
        }
        let id = chat().to_string();
        let existing = (RoutineChatView::Chat { id }, false);
        let makes = |name: Option<&str>, deleted| {
            let name = name.map(str::to_owned);
            (RoutineChatView::Own { name }, deleted)
        };

        let mut log = started();
        assert_eq!(posts(&mut log, in_chat()), existing);
        let fresh = Routine {
            chat: None,
            ..in_chat()
        };
        let shown = posts(&mut log, fresh.clone());
        assert_eq!(shown, (RoutineChatView::Fresh, false));
        let asks = Routine {
            own_chat: own(Some("Plants")),
            ..fresh
        };
        assert_eq!(posts(&mut log, asks), makes(Some("Plants"), false));

        // This device deletes the chat, then the log has the deletion.
        posts(&mut log, in_chat());
        let delete = Body::Delete { chat: chat() };
        log.state.write(0, delete.clone(), &keys()).unwrap();
        assert_eq!(shows(&log), makes(None, true));
        let mut log = started();
        posts(&mut log, in_chat());
        log.write(other_device(), delete);
        assert_eq!(shows(&log), makes(None, true));
        let named = Routine {
            own_chat: own(Some("Plants")),
            ..in_chat()
        };
        assert_eq!(posts(&mut log, named), makes(Some("Plants"), true));

        log.state.first_sync = true;
        assert_eq!(shows(&log), existing);
    }

    /// The home makes the open chat a bot drawn as `ghost`, or with `None`
    /// a chat again.
    fn write_bot(log: &mut Log, ghost: Option<Ghost>) {
        let chat = chat();
        let pin = false;
        log.write(home().into(), Body::Bot { chat, ghost, pin });
    }

    /// The credit's view and a refusal for want of credit say why the
    /// account is out, and ask for a payment where the user pays here, or
    /// through Apple while the offer sells through Apple. A plan due is paid
    /// by the method picked for it, so a client that sells through Apple
    /// asks nothing of it. A plan whose charge Apple retries says so alike
    /// everywhere.
    #[test]
    fn asks_for_a_payment_where_the_user_pays() {
        const CREDIT: i64 = credit::CREDIT_MICRO;
        let account = Keys::from_seed_bytes([1; 32]).account;
        let device = Device::with_writer(WriterId::from_array([2; 16]));
        let mut state =
            AccountState::new(device, Model::new(*account.public_key(), 0));

        let active = Some(api::PlanState::Active);
        let lapsed = Some(api::PlanState::Lapsed);
        let broken = Some(api::PlanState::Broken);
        let unknown = Some(api::PlanState::Unknown);
        let cases = [
            // (plan, allowance used, balance, the words where the user pays
            // here, and where elsewhere)
            (
                None,
                0,
                0,
                "lexe.bot needs a plan to run. Start the plan to go on.",
                "lexe.bot needs a plan to run.",
            ),
            (
                broken,
                0,
                0,
                "lexe.bot needs a plan to run. Start the plan to go on.",
                "lexe.bot needs a plan to run.",
            ),
            (
                lapsed,
                0,
                0,
                "Your plan has lapsed. Restart the plan to go on.",
                "Your plan has lapsed.",
            ),
            (
                active,
                5_000,
                0,
                "This week's credits are used up. Buy credits to go on \
                 now, or wait for the weekly credits to reset.",
                "This week's credits are used up until they reset.",
            ),
            (
                active,
                5_000,
                -420,
                "Your balance is 420 credits below zero. Buy credits to \
                 go on.",
                "Your balance is 420 credits below zero.",
            ),
            (
                unknown,
                0,
                0,
                "Your account is out of credit.",
                "Your account is out of credit.",
            ),
        ];
        let says = |state: &mut AccountState, pays, said: &str| {
            state.pays = pays;
            let view = state.credits_view().unwrap();
            let why = view.why_out_message.as_deref();
            assert_eq!(why, Some(said), "{pays:?}");
            assert_eq!(state.no_credit().message, said, "{pays:?}");
        };
        for (plan, used, balance, asking, stating) in cases {
            let mut credits = planned(plan, used * CREDIT, balance * CREDIT);
            for (apple, through_apple) in
                [(None, stating), (Some(apple_offer()), asking)]
            {
                credits.offer.apple = apple;
                state.credits = Some(credits.clone());
                says(&mut state, Pays::Here, asking);
                says(&mut state, Pays::ThroughApple, through_apple);
                says(&mut state, Pays::Elsewhere, stating);
            }
        }

        let mut owing = planned(lapsed, 0, 0);
        owing.plan.as_mut().unwrap().due = Some(due(1_794_614_400, None));
        owing.offer.apple = Some(apple_offer());
        state.credits = Some(owing);
        let stating = "Your plan has lapsed.";
        says(
            &mut state,
            Pays::Here,
            "Your plan has lapsed. Pay for a month from today to go on.",
        );
        says(&mut state, Pays::ThroughApple, stating);
        says(&mut state, Pays::Elsewhere, stating);

        let mut retrying = planned(lapsed, 0, 0);
        let plan = retrying.plan.as_mut().unwrap();
        plan.apple = Some(api::AppleRenewal::Retrying);
        state.credits = Some(retrying);
        let paused = "Your plan is paused, as the App Store couldn't renew \
                      it. Check the payment method in your Apple account.";
        for pays in [Pays::Here, Pays::ThroughApple, Pays::Elsewhere] {
            says(&mut state, pays, paused);
        }
    }

    /// An offer that sells through Apple names its products, each pack's
    /// credit in words; a plan says where Apple's subscription stands.
    #[test]
    fn shows_what_apple_sells_and_renews() {
        let offer = api::Offer {
            apple: Some(apple_offer()),
            ..planned(None, 0, 0).offer
        };
        let apple = AppleOfferView {
            account_token: "5b6f3f0e-0c1f-4d5e-9a5f-3c1d2e4f6a7b".to_owned(),
            plan_product: "bot.lexe.plan.monthly".to_owned(),
            packs: vec![ApplePackView {
                product: "bot.lexe.credit.10k".to_owned(),
                credit: "10,000 credits".to_owned(),
            }],
        };
        assert_eq!(helpers::offer_view(&offer).apple, Some(apple));

        let cases = [
            (None, None),
            (Some(api::AppleRenewal::Renews), Some(AppleRenewal::Renews)),
            (Some(api::AppleRenewal::Ends), Some(AppleRenewal::Ends)),
            (
                Some(api::AppleRenewal::Retrying),
                Some(AppleRenewal::Retrying),
            ),
            (
                Some(api::AppleRenewal::Unknown),
                Some(AppleRenewal::Unknown),
            ),
        ];
        let active = planned(Some(api::PlanState::Active), 0, 0);
        for (renewal, shown) in cases {
            let plan = PlanStatus {
                apple: renewal,
                ..active.plan.clone().unwrap()
            };
            assert_eq!(helpers::plan_view(&plan, 0).apple, shown);
        }
    }

    /// Each way to pay shows as its own, and one this version doesn't know
    /// as another.
    #[test]
    fn names_each_way_to_pay() {
        let cases = [
            (api::PayMethod::Apple, PayMethod::Apple),
            (api::PayMethod::Card, PayMethod::Card),
            (api::PayMethod::Comp, PayMethod::Comp),
            (api::PayMethod::Dev, PayMethod::Dev),
            (api::PayMethod::Invoice, PayMethod::Invoice),
            (api::PayMethod::Wallet, PayMethod::Wallet),
            (api::PayMethod::Unknown, PayMethod::Other),
        ];
        for (method, expected) in cases {
            assert_eq!(helpers::pay_method(method), expected, "{method:?}");
        }
    }

    /// Each kind of entry shows as its own, a day's use of each kind as a
    /// day's, and a trial's credit, which has no view of its own yet, and a
    /// kind this version doesn't know as another.
    #[test]
    fn each_kind_shows_as_its_own() {
        let cases = [
            (CreditEntryKind::Payment, CreditKind::Payment, false),
            (CreditEntryKind::TopUp, CreditKind::TopUp, false),
            (CreditEntryKind::Adjustment, CreditKind::Adjustment, false),
            (CreditEntryKind::Compute, CreditKind::Compute, true),
            (CreditEntryKind::Models, CreditKind::Models, true),
            (CreditEntryKind::WebSearch, CreditKind::WebSearch, true),
            (CreditEntryKind::Trial, CreditKind::Other, false),
            (CreditEntryKind::Unknown, CreditKind::Other, false),
        ];
        for (kind, shown, day) in cases {
            let entry = CreditEntry {
                kind,
                at: 1_794_614_400,
                micro: -5_000,
                total_micro: -5_000,
                note: None,
                paid_cents: None,
                period: None,
            };
            let view = helpers::credit_entry(&entry);
            assert_eq!((view.kind, view.day), (shown, day), "{kind:?}");
        }
    }

    /// A day's charge says what paid for it, the credit's part as an
    /// amount, without a sign.
    #[test]
    fn says_what_paid_for_a_day() {
        let both = |credits: &str| {
            let credits = credits.to_owned();
            Some(DrawnFrom::Both { credits })
        };
        let cases = [
            (0, Some(DrawnFrom::Allowance)),
            (-250_000, Some(DrawnFrom::Credits)),
            (-144_000, both("144 credits")),
            (-144_999, both("144 credits")),
            (-1_000, both("1 credit")),
            (-500, both("under 1 credit")),
        ];
        for (micro, from) in cases {
            let entry = CreditEntry {
                kind: CreditEntryKind::Compute,
                at: 1_794_614_400,
                micro,
                total_micro: -250_000,
                note: None,
                paid_cents: None,
                period: None,
            };
            assert_eq!(helpers::credit_entry(&entry).from, from, "{micro}");
        }
    }

    /// The allowance says what the account owes past it from 1% of the
    /// allowance and a whole credit, and nothing for less.
    #[test]
    fn says_what_is_owed_past_the_allowance() {
        let cases = [
            // (micro, used_micro, percent_used, used_up, over)
            (5_000_000, 2_000_000, 40, false, None),
            (5_000_000, 5_000_000, 100, true, None),
            (5_000_000, 5_049_999, 100, true, None),
            (5_000_000, 5_050_000, 100, true, Some("50 credits")),
            (5_000_000, 6_234_000, 100, true, Some("1,234 credits")),
            // 1% of the allowance is under a credit.
            (50_000, 50_500, 100, true, None),
            (50_000, 50_999, 100, true, None),
            (50_000, 51_000, 100, true, Some("1 credit")),
        ];
        for (micro, used_micro, percent_used, used_up, over) in cases {
            let allowance = Allowance {
                micro,
                used_micro,
                resets_at: 1_794_614_400,
            };
            let view = helpers::allowance_view(&allowance, 0);
            let said = (view.percent_used, view.used_up, view.over.as_deref());
            let expected = (percent_used, used_up, over);
            assert_eq!(said, expected, "{micro} {used_micro}");
        }
    }

    /// Checks (credits left, weekly credits left, saved credits, debt),
    /// then the plan's weekly amount and debt in words.
    #[test]
    fn gives_the_balance_and_its_parts() {
        let active = Some(api::PlanState::Active);
        let lapsed = Some(api::PlanState::Lapsed);
        let cases = [
            // Inputs in micro-dollars, summary in whole credits.
            (active, 0, 0, (5_000, 5_000, 0, 0), Some(("5,000", None))),
            (
                active,
                1_485_000,
                0,
                (3_515, 3_515, 0, 0),
                Some(("3,515", None)),
            ),
            (active, 5_000_000, 1, (0, 0, 0, 0), Some(("0", None))),
            (
                active,
                1_484_600,
                12_345_678,
                (15_861, 3_516, 12_345, 0),
                Some(("3,516", None)),
            ),
            (
                active,
                5_000_000,
                2_000_500,
                (2_000, 0, 2_000, 0),
                Some(("0", None)),
            ),
            (active, 5_000_000, 0, (0, 0, 0, 0), Some(("0", None))),
            (
                active,
                7_000_300,
                10_000_000,
                (7_999, 0, 10_000, 2_001),
                Some(("0", Some("2,001 credits"))),
            ),
            (
                active,
                2_000_000,
                -1_000_000,
                (2_000, 3_000, 0, 1_000),
                Some(("3,000", None)),
            ),
            (
                active,
                2_000_000,
                -15_000_000,
                (0, 3_000, 0, 15_000),
                Some(("3,000", None)),
            ),
            (None, 0, 0, (0, 0, 0, 0), None),
            (lapsed, 0, 0, (0, 0, 0, 0), None),
        ];
        for (state, used, balance, amounts, allowance) in cases {
            let view = planned(state, used, balance).view(Pays::Here, true);
            let case = format!("{state:?} {used} {balance}");
            let summary = view.summary.unwrap();
            let shown = (
                summary.left,
                summary.weekly_left,
                summary.saved,
                summary.owed,
            );
            assert_eq!(shown, amounts, "{case}");
            assert_eq!(summary.plan_weekly_credits, 5_000, "{case}");
            let shown = view.plan.and_then(|plan| plan.allowance);
            if let Some(shown) = &shown {
                assert_eq!(shown.size, "5,000", "{case}");
            }
            let shown = shown.as_ref();
            let left = shown.map(|a| (a.left.as_str(), a.over.as_deref()));
            assert_eq!(left, allowance, "{case}");
        }
    }

    /// The signed breakdown adds up before the headline clamps it at zero.
    /// The plan details show the same weekly amount as the breakdown.
    #[test]
    fn adds_up_to_what_may_be_spent() {
        let active = Some(api::PlanState::Active);
        let used = [0, 1, 999, 1_484_600, 4_999_999, 5_000_000, 7_000_300];
        let balances = [0, 1, 678, 999, 1_000, 12_345_678, -1, -1_000_001];
        for (used, balance) in
            used.iter().flat_map(|&u| balances.map(|b| (u, b)))
        {
            let credits = planned(active, used, balance);
            let available =
                credits.spendable_micro.div_euclid(credit::CREDIT_MICRO);
            let view = credits.view(Pays::Here, true);
            let summary = view.summary.unwrap();
            let parts = i128::from(summary.weekly_left)
                + i128::from(summary.saved)
                - i128::from(summary.owed);
            assert_eq!(parts, i128::from(available), "{used} {balance}");
            assert_eq!(
                summary.left,
                available.max(0) as u64,
                "{used} {balance}"
            );
            let allowance = view.plan.unwrap().allowance.unwrap();
            assert_eq!(
                allowance.left,
                credit::helpers::grouped(summary.weekly_left),
                "{used} {balance}",
            );
        }
    }

    /// On the free tier, the day's credits pay for any start but the cloud
    /// computer's, which runs on the balance alone, so a wake of the cloud
    /// home spends them only on a client that can start it without its
    /// computer. They pay no debt. Why the account is out says what is
    /// spent or paused: a balance below zero by all of the day's credits
    /// leaves none of any day's to spend, paused or not.
    #[test]
    fn the_free_tier_pays_by_pool() {
        use api::FreePause::{Door, SignIn, Unknown};
        const CREDIT: i64 = credit::CREDIT_MICRO;
        let cases = [
            // (day used, paused, balance, other, wake, wake without the
            // computer, why out), in credits.
            (38, None, 0, 62, 0, 62, None),
            (100, None, 0, 0, 0, 0, Some(WhyOut::DaySpent)),
            (130, None, 0, 0, 0, 0, Some(WhyOut::DaySpent)),
            (100, None, 2_400, 2_400, 2_400, 2_400, None),
            (38, None, 2_400, 2_462, 2_400, 2_462, None),
            (38, None, -20, 42, -20, 42, None),
            (90, None, -20, -10, -20, -10, Some(WhyOut::DaySpent)),
            (100, None, -20, -20, -20, -20, Some(WhyOut::DaySpent)),
            (38, None, -100, -38, -100, -38, Some(WhyOut::BelowZero)),
            (100, None, -100, -100, -100, -100, Some(WhyOut::BelowZero)),
            (0, Some(Door), 0, 0, 0, 0, Some(WhyOut::Door)),
            (0, Some(Door), -20, -20, -20, -20, Some(WhyOut::Door)),
            (
                0,
                Some(Door),
                -100,
                -100,
                -100,
                -100,
                Some(WhyOut::BelowZero),
            ),
            (0, Some(SignIn), 0, 0, 0, 0, Some(WhyOut::SignIn)),
            (0, Some(SignIn), 50, 50, 50, 50, None),
            (0, Some(Unknown), 0, 0, 0, 0, Some(WhyOut::Unknown)),
        ];
        for (used, paused, balance, other, wake, without, why) in cases {
            let credits = free(used * CREDIT, paused, balance * CREDIT);
            let case = format!("{used} {paused:?} {balance}");
            assert_eq!(credits.other_micro(), other * CREDIT, "{case}");
            assert_eq!(credits.wake_micro(false), wake * CREDIT, "{case}");
            assert_eq!(credits.wake_micro(true), without * CREDIT, "{case}");
            for without_computer in [false, true] {
                let why_out = credits.why_out(without_computer);
                assert_eq!(why_out, why, "{case} {without_computer}");
            }
        }
    }

    #[test]
    fn warns_only_in_the_last_tenth_of_a_spendable_day() {
        let cases = [
            (89_999, 0, false),
            (90_000, 0, true),
            (99_999, 0, true),
            (100_000, 0, false),
            (100_000, 1_000, false),
            (71_999, -20_000, false),
            (72_000, -20_000, true),
            (80_000, -20_000, false),
        ];
        for (used, balance, warns) in cases {
            let view = free(used, None, balance).view(Pays::Here, true);
            let summary = view.summary.unwrap();
            assert_eq!(
                summary.standing == CreditsStanding::Low,
                warns,
                "{used} {balance}"
            );
            if warns {
                assert_eq!(
                    summary.refill,
                    Some(CreditsRefill::Daily {
                        credits: if balance < 0 { 80 } else { 100 },
                        at: 1_794_614_400,
                    })
                );
            }
        }
        let paused = free(95_000, Some(api::FreePause::Door), 0);
        let summary = paused.view(Pays::Here, true).summary.unwrap();
        assert_eq!(
            summary.standing,
            CreditsStanding::Out { why: WhyOut::Door }
        );
        assert_eq!(summary.refill, None);
    }

    /// Checks daily balances, refills and actions through pauses and trials.
    #[test]
    fn summarizes_the_free_tiers_day() {
        use CreditsAction::{AddEmail, SeePlan};
        use CreditsStanding::{Low, Normal, Out};
        use api::FreePause::{Door, SignIn, Unknown};

        const CREDIT: i64 = credit::CREDIT_MICRO;
        let refill = |credits| {
            Some(CreditsRefill::Daily {
                credits,
                at: 1_794_614_400,
            })
        };
        // The spendable day includes the effect of debt and rounds up.
        let cases = [
            (38 * CREDIT, 0, Normal, 62, 100),
            (99 * CREDIT, 0, Low, 1, 100),
            (99 * CREDIT + 600, 0, Low, 1, 100),
            (38 * CREDIT, -20 * CREDIT, Normal, 42, 80),
            (
                90 * CREDIT,
                -20 * CREDIT,
                Out {
                    why: WhyOut::DaySpent,
                },
                0,
                80,
            ),
            (
                100 * CREDIT,
                -20 * CREDIT,
                Out {
                    why: WhyOut::DaySpent,
                },
                0,
                80,
            ),
        ];
        for (used, balance, standing, left, daily) in cases {
            let view = free(used, None, balance).view(Pays::Here, true);
            let summary = view.summary.unwrap();
            assert_eq!(summary.standing, standing, "{used} {balance}");
            assert_eq!(summary.left, left, "{used} {balance}");
            assert_eq!(summary.daily_credits, Some(daily), "{used} {balance}");
            assert_eq!(summary.refill, refill(daily), "{used} {balance}");
            assert_eq!(
                summary.owed,
                (-balance / CREDIT) as u64,
                "{used} {balance}"
            );
            assert_eq!(summary.saved, 0);
            assert_eq!(summary.action, SeePlan);
            assert_eq!(summary.trial_waiting, None);
            assert_eq!(view.free.unwrap().balance, None);
        }

        // A spent day still refills and offers a plan where it is sold.
        let mut sells_none = free(100 * CREDIT, None, 0);
        sells_none.offer.plan_methods.clear();
        let cases = [
            (free(100 * CREDIT, None, 0), Pays::Here, SeePlan),
            (
                free(100 * CREDIT, None, 0),
                Pays::Elsewhere,
                CreditsAction::None,
            ),
            (sells_none, Pays::Here, CreditsAction::None),
        ];
        for (credits, pays, action) in cases {
            let view = credits.view(pays, true);
            let message = "You have used your free credits for now.";
            assert_eq!(view.why_out_message.as_deref(), Some(message));
            let summary = view.summary.unwrap();
            assert_eq!(
                summary.standing,
                Out {
                    why: WhyOut::DaySpent
                }
            );
            assert_eq!(summary.left, 0);
            assert_eq!(summary.refill, refill(100));
            assert_eq!(summary.action, action, "{pays:?}");
        }

        // Debt that uses up the whole day leaves no refill.
        let below =
            "Your balance is 100 credits below zero. Start the plan to go on.";
        let alone = "Your balance is 100 credits below zero.";
        let cases = [
            (0, Pays::Here, below, SeePlan),
            (100 * CREDIT, Pays::Here, below, SeePlan),
            (0, Pays::Elsewhere, alone, CreditsAction::None),
        ];
        for (used, pays, words, action) in cases {
            let view = free(used, None, -100 * CREDIT).view(pays, true);
            assert_eq!(view.why_out_message.as_deref(), Some(words), "{used}");
            let summary = view.summary.unwrap();
            assert_eq!(
                summary.standing,
                Out {
                    why: WhyOut::BelowZero
                }
            );
            assert_eq!((summary.left, summary.owed), (0, 100));
            assert_eq!(summary.refill, None);
            assert_eq!(summary.action, action, "{pays:?}");
        }

        // Under one saved credit leaves no balance line for Cloud.
        let models = "1,000 credits are worth $1. Credits pay for your agent's \
                      models and web searches";
        let computer = ", and for the time Cloud's computer is awake and the \
                        data that it sends.";
        let view = free(100 * CREDIT, None, 600).view(Pays::Here, true);
        assert_eq!(view.worth, format!("{models}."));
        assert_eq!(view.free.unwrap().balance, None);
        assert_eq!(view.summary.unwrap().saved, 0);

        // A trial balance remains usable after the daily credits are spent.
        let view =
            free(100 * CREDIT, None, 2_400 * CREDIT).view(Pays::Here, true);
        assert_eq!(view.worth, format!("{models}{computer}"));
        let balance = "Your cloud computer runs on them.";
        assert_eq!(view.free.unwrap().balance.as_deref(), Some(balance));
        let summary = view.summary.unwrap();
        assert_eq!(summary.standing, Normal);
        assert_eq!((summary.left, summary.saved), (2_400, 2_400));
        assert_eq!(summary.refill, refill(100));

        // A waiting trial shows the amount still to come.
        let mut waiting = free(38 * CREDIT, None, 0);
        waiting.free.as_mut().unwrap().trial = api::TrialStatus {
            state: Some(api::TrialState::Waiting),
            doors: Vec::new(),
            micro: 2_500 * CREDIT,
        };
        let summary = waiting.view(Pays::Here, true).summary.unwrap();
        assert_eq!(summary.trial_waiting, Some(2_500));

        // A pause gives its reason and a way to continue where available.
        let door = "Add an email address in Settings to get 100 free credits \
                    each day, or start the plan to go on.";
        let sign_in = "Your free credits were paused while you were away.";
        let cases = [
            (Door, WhyOut::Door, door, AddEmail),
            (SignIn, WhyOut::SignIn, sign_in, CreditsAction::None),
        ];
        for (pause, why, words, action) in cases {
            let view = free(0, Some(pause), 0).view(Pays::Here, true);
            assert_eq!(view.why_out_message.as_deref(), Some(words));
            let summary = view.summary.unwrap();
            assert_eq!(summary.standing, Out { why });
            assert_eq!(summary.action, action, "{pause:?}");
            assert_eq!(summary.left, 0);
            assert_eq!(summary.refill, None);
        }
        let door = "Add an email address in Settings to get 100 free credits \
                    each day.";
        let mut sells_none = free(0, Some(Door), 0);
        sells_none.offer.plan_methods.clear();
        let cases = [
            free(0, Some(Door), 0).view(Pays::Elsewhere, true),
            sells_none.view(Pays::Here, true),
        ];
        for view in cases {
            assert_eq!(view.why_out_message.as_deref(), Some(door));
            let summary = view.summary.unwrap();
            assert_eq!(summary.standing, Out { why: WhyOut::Door });
            assert_eq!(summary.action, AddEmail);
        }

        // A paused account's debt still reduces the credits it can get.
        let door = "Add an email address in Settings to get 80 free credits \
                    each day, or start the plan to go on.";
        let cases = [
            (-20, WhyOut::Door, door, AddEmail, 80),
            (-100, WhyOut::BelowZero, below, SeePlan, 0),
        ];
        for (balance, why, words, action, daily) in cases {
            let view =
                free(0, Some(Door), balance * CREDIT).view(Pays::Here, true);
            assert_eq!(
                view.why_out_message.as_deref(),
                Some(words),
                "{balance}"
            );
            let summary = view.summary.unwrap();
            assert_eq!(summary.standing, Out { why }, "{balance}");
            assert_eq!(summary.action, action, "{balance}");
            assert_eq!(summary.daily_credits, Some(daily), "{balance}");
            assert_eq!(summary.refill, None);
        }
        // An unknown pause still leaves the day without a refill.
        let view = free(0, Some(Unknown), 0).view(Pays::Here, true);
        let summary = view.summary.unwrap();
        assert_eq!(
            summary.standing,
            Out {
                why: WhyOut::Unknown
            }
        );
        assert_eq!(summary.refill, None);
        assert_eq!(summary.action, CreditsAction::None);
    }

    /// On the free tier, the balance that the cloud computer ran on, a
    /// trial's or a lapsed plan's, spent while the day's credits are not: a
    /// client that starts Cloud without its computer says that Cloud goes
    /// on so, beside the box; another, that Cloud can't run. Each offers
    /// the plan where the client takes payment, under the day's line. A
    /// refusal for want of credit, or a turn's end for it, says the credits
    /// are spent on either.
    #[test]
    fn says_the_spent_computer() {
        const CREDIT: i64 = credit::CREDIT_MICRO;
        let given = |used_micro: i64, balance_micro: i64| {
            let mut credits = free(used_micro, None, balance_micro);
            let trial = &mut credits.free.as_mut().unwrap().trial;
            trial.state = Some(api::TrialState::Granted);
            credits
        };
        let lapsed = Credits {
            plan: planned(Some(api::PlanState::Lapsed), 0, 0).plan,
            ..free(38 * CREDIT, None, 0)
        };
        let used = "You have used the credits your cloud computer runs on.";
        let cases = [
            (given(38 * CREDIT, 0), 62),
            (given(38 * CREDIT, -20 * CREDIT), 42),
            (lapsed, 62),
        ];
        for (credits, left) in cases {
            for (pays, offers) in [(Pays::Here, true), (Pays::Elsewhere, false)]
            {
                let case = format!("{left} {pays:?}");
                let action = if offers {
                    CreditsAction::SeePlan
                } else {
                    CreditsAction::None
                };
                // Cloud goes on without its computer, and the box stays.
                let summary = credits.view(pays, true).summary.unwrap();
                assert_eq!(summary.standing, CreditsStanding::Normal, "{case}");
                assert!(summary.computer_spent, "{case}");
                assert_eq!(
                    (summary.left, summary.action),
                    (left, action),
                    "{case}"
                );

                // Cloud can't run.
                let view = credits.view(pays, false);
                let summary = view.summary.unwrap();
                assert_eq!(
                    summary.standing,
                    CreditsStanding::Out {
                        why: WhyOut::ComputerSpent
                    },
                    "{case}"
                );
                assert!(summary.computer_spent, "{case}");
                assert_eq!(summary.action, action, "{case}");
                let words = match offers {
                    true => format!("{used} Start the plan to go on."),
                    false => used.to_owned(),
                };
                let message = view.why_out_message.as_deref();
                assert_eq!(message, Some(words.as_str()), "{case}");
                // A refusal for want of credit, or the end of a turn on
                // Cloud with its computer, has these words on either client.
                let (mut state, cloud, _) = with_homes();
                state.credits = Some(credits.clone());
                state.pays = pays;
                for without_computer in [true, false] {
                    state.without_computer = without_computer;
                    assert_eq!(state.no_credit().message, words, "{case}");
                    let ended = state.turn_no_credit(Some(cloud)).unwrap();
                    assert_eq!(ended, words, "{case}");
                }
            }
        }

        // Not while a credit is left for it, nor once the day's credits are
        // spent, nor where it never ran on a balance.
        let cases = [
            given(38 * CREDIT, CREDIT),
            given(100 * CREDIT, 0),
            free(38 * CREDIT, None, 0),
        ];
        for credits in cases {
            for without_computer in [false, true] {
                let view = credits.view(Pays::Here, without_computer);
                assert_ne!(
                    credit_reason(&view),
                    Some(WhyOut::ComputerSpent),
                    "{credits:?}"
                );
                assert!(!view.summary.unwrap().computer_spent, "{credits:?}");
            }
        }
    }

    /// On the free tier, a turn on a home that spends the day's credits
    /// ends saying they ran out, before the credit read says so, and after,
    /// as more arrive. On Cloud with its computer, a turn ends with those
    /// words once the read says the day's credits are spent, and otherwise
    /// with a refusal's.
    #[test]
    fn says_a_turns_free_credits_ran_out() {
        const CREDIT: i64 = credit::CREDIT_MICRO;
        let ran_out = "Your free credits ran out before this reply was done. \
                       More arrive each day";
        let (mut state, cloud, machine) = with_homes();
        let mut given = free(38 * CREDIT, None, 0);
        given.free.as_mut().unwrap().trial.state =
            Some(api::TrialState::Granted);
        let mut sells_none = free(100 * CREDIT, None, 0);
        sells_none.offer.plan_methods.clear();
        let spent = free(100 * CREDIT, None, 0);
        let asks = ", or start the plan to go on.";
        let cases = [
            // The read trails the charge, or more arrived.
            (free(38 * CREDIT, None, 0), Pays::Here, asks),
            (free(38 * CREDIT, None, 0), Pays::Elsewhere, "."),
            (given, Pays::Here, asks),
            // The read says they are spent.
            (spent.clone(), Pays::Here, asks),
            (spent, Pays::Elsewhere, "."),
            (sells_none, Pays::Here, "."),
        ];
        for (credits, pays, after) in cases {
            state.credits = Some(credits.clone());
            state.pays = pays;
            let words = format!("{ran_out}{after}");
            let case = format!("{credits:?} {pays:?}");
            state.homes_without_computer.clear();
            let on_machine = state.turn_no_credit(Some(machine)).unwrap();
            assert_eq!(on_machine, words, "{case}");
            let on_computer = state.turn_no_credit(Some(cloud)).unwrap();
            let refused = state.no_credit().message;
            match credits.why_out(false) {
                Some(WhyOut::DaySpent) =>
                    assert_eq!(on_computer, words, "{case}"),
                _ => assert_eq!(on_computer, refused, "{case}"),
            }
            state.homes_without_computer.insert(cloud);
            let on_cloud = state.turn_no_credit(Some(cloud)).unwrap();
            assert_eq!(on_cloud, words, "{case}");
        }

        // Not while they are paused, nor below zero by all of them, nor on
        // a plan.
        let lapsed = planned(Some(api::PlanState::Lapsed), 0, 0);
        let cases = [
            free(38 * CREDIT, Some(api::FreePause::SignIn), 0),
            free(38 * CREDIT, None, -100 * CREDIT),
            lapsed,
        ];
        for credits in cases {
            state.credits = Some(credits);
            let refused = state.no_credit().message;
            for home in [cloud, machine] {
                assert_eq!(state.turn_no_credit(Some(home)).unwrap(), refused);
            }
        }
    }

    const GENERIC_INTERRUPTION: &str =
        "Credits ran out before this reply was done.";

    fn interruption(state: &mut AccountState) -> String {
        let last = state.blocks(chat(), 0).pop().unwrap().content;
        match last {
            BlockContent::TurnEnd {
                outcome: TurnOutcome::NoCredit { message },
                ..
            } => message,
            _ => panic!("Expected a credit interruption, got {last:?}"),
        }
    }

    #[test]
    fn a_credit_interruption_after_an_upgrade() {
        let mut log = started();
        log.state.without_computer = true;
        log.state.homes_without_computer.insert(home());
        // The credit read still shows some of today's credits.
        log.state.read_credit(free(38_000, None, 0));
        interrupt_reply(&mut log);
        let daily = "Your free credits ran out before this reply was done.";
        let ask = "More arrive each day, or start the plan to go on.";
        assert_eq!(interruption(&mut log.state), format!("{daily} {ask}"));

        let mut spent = free(100_000, None, 0);
        spent.offer.plan_methods.clear();
        log.state.read_credit(spent);
        assert_eq!(
            interruption(&mut log.state),
            format!("{daily} More arrive each day.")
        );

        // The same home wakes with its computer before the chat reopens.
        log.state.open = None;
        let funded = planned(Some(api::PlanState::Active), 0, 0);
        log.state.read_credit(funded.clone());
        log.state.homes_without_computer.remove(&home());
        log.state.open = Some(chat());
        assert_eq!(interruption(&mut log.state), daily);

        // A replay has the ack alone, without the original home status.
        let mut replay = log.reload();
        replay.read_credit(funded);
        assert_eq!(interruption(&mut replay), GENERIC_INTERRUPTION);
    }

    #[test]
    fn a_credit_interruption_during_catch_up() {
        // Today's limit says nothing about the turn we're replaying.
        let daily = "Your free credits ran out before this reply was done.";
        let cases = [(false, GENERIC_INTERRUPTION), (true, daily)];
        for (caught_up, expected) in cases {
            let mut log = started();
            log.state.caught_up = caught_up;
            log.state.read_credit(free(100_000, None, 0));
            interrupt_reply(&mut log);

            log.state.set_sync(SyncState::Live);
            let funded = planned(Some(api::PlanState::Active), 0, 0);
            log.state.read_credit(funded);
            assert_eq!(interruption(&mut log.state), expected, "{caught_up}");
        }
    }

    #[test]
    fn a_credit_interruption_before_the_balance_charge_arrives() {
        // After a plan lapses, a machine can spend the remaining balance
        // even after it has used the day's credits.
        let funded = Credits {
            plan: planned(Some(api::PlanState::Lapsed), 0, 0).plan,
            ..free(100_000, None, 10_000)
        };
        let paid = planned(Some(api::PlanState::Active), 4_999_000, 0);
        for before in [paid, funded] {
            let mut log = started_on(Log::with_home(LogHomeKind::Machine));
            log.state.read_credit(before);
            interrupt_reply(&mut log);
            assert_eq!(interruption(&mut log.state), GENERIC_INTERRUPTION);

            // A later funded read also shows fresh daily credits.
            log.state.read_credit(free(0, None, 10_000));
            assert_eq!(interruption(&mut log.state), GENERIC_INTERRUPTION);
        }
    }

    #[test]
    fn a_credit_interruption_tracks_charges_and_payment_options() {
        let mut log = started();
        let active = Some(api::PlanState::Active);
        log.state.read_credit(planned(active, 5_000_000, 0));
        interrupt_reply(&mut log);
        let state = &mut log.state;
        assert_eq!(interruption(state), state.no_credit().message);

        state.read_credit(planned(active, 5_000_000, -42_000));
        let ask = "Buy credits to go on.";
        assert_eq!(
            interruption(state),
            format!("Your balance is 42 credits below zero. {ask}")
        );
        state.pays = Pays::ThroughApple;
        let mut debt = planned(active, 5_000_000, -57_000);
        state.read_credit(debt.clone());
        let below = "Your balance is 57 credits below zero.";
        assert_eq!(interruption(state), below);
        debt.offer.apple = Some(apple_offer());
        state.read_credit(debt);
        assert_eq!(interruption(state), format!("{below} {ask}"));

        state.read_credit(planned(active, 0, 0));
        assert_eq!(interruption(state), GENERIC_INTERRUPTION);

        // A positive balance alone doesn't let an account spend.
        state.read_credit(planned(None, 0, 10_000));
        assert_eq!(interruption(state), "lexe.bot needs a plan to run.");
        state.read_credit(free(0, Some(api::FreePause::SignIn), 0));
        assert_eq!(
            interruption(state),
            "Your free credits were paused while you were away."
        );
    }

    /// With the free tier's day's credits left and no balance, the cloud
    /// home wakes only on a client that can start it without its computer,
    /// and runs without it, until the home is online and its status says.
    /// Elsewhere it can't wake, and a new chat goes to the machine home.
    /// Once the day's credits are spent, a refused wake stands until they
    /// come back. An account on a plan, out of credit, still has new chats
    /// go to the cloud home.
    #[test]
    fn the_days_credits_wake_a_home_without_its_computer() {
        const CREDIT: i64 = credit::CREDIT_MICRO;
        let (mut state, cloud, machine) = with_homes();
        state.selected = None;
        state.read_credit(free(38 * CREDIT, None, 0));
        assert!(state.cannot_wake(&cloud));
        assert!(!state.runs_without_computer(&cloud));
        assert!(!state.wakes_on_ready());
        assert_eq!(state.new_chat_home(), Some(machine));

        state.without_computer = true;
        assert!(!state.cannot_wake(&cloud));
        assert!(state.runs_without_computer(&cloud));
        assert!(state.wakes_on_ready());
        assert_eq!(state.new_chat_home(), Some(cloud));

        // Online, the home runs as its status says. Asleep with a balance,
        // the home wakes on its computer.
        let computer = ComputerView::Absent;
        state.set_home_state(cloud, HomeState::Online { computer });
        assert!(!state.runs_without_computer(&cloud));
        state.homes_without_computer.insert(cloud);
        assert!(state.runs_without_computer(&cloud));
        assert!(!state.awaits_computer(&cloud));

        // Online without its computer, once a balance pays for the
        // computer, the home waits for its next wake to start it. Not once
        // nothing pays at all, when no wake comes.
        state.read_credit(free(38 * CREDIT, None, 2_400 * CREDIT));
        assert!(state.awaits_computer(&cloud));
        state.read_credit(free(100 * CREDIT, None, 0));
        assert!(!state.awaits_computer(&cloud));
        state.read_credit(free(38 * CREDIT, None, 0));

        state.set_home_state(cloud, HomeState::Asleep);
        state.read_credit(free(38 * CREDIT, None, 2_400 * CREDIT));
        assert!(!state.runs_without_computer(&cloud));
        state.read_credit(free(38 * CREDIT, None, 0));

        state.refused_wake = Some(RefusedWake::Unread);
        state.read_credit(free(100 * CREDIT, None, 0));
        assert!(state.cannot_wake(&cloud));
        assert_eq!(state.new_chat_home(), Some(cloud));
        assert_eq!(state.refused_wake, Some(RefusedWake::At(0)));
        state.read_credit(free(0, None, 0));
        assert_eq!(state.refused_wake, None);

        let (mut state, cloud, _) = with_homes();
        state.selected = None;
        let active = Some(api::PlanState::Active);
        state.read_credit(planned(active, 5_000 * CREDIT, 0));
        assert!(state.cannot_wake(&cloud));
        assert_eq!(state.new_chat_home(), Some(cloud));
    }

    /// A credit says what part of it paid what was owed, from a whole
    /// credit, its amount the whole; a day's charge says nothing of it.
    #[test]
    fn says_what_a_credit_paid_of_what_was_owed() {
        use CreditEntryKind::{Adjustment, Compute, TopUp};
        let cases = [
            // (kind, micro, total_micro, owed)
            (TopUp, 10_000_000, 10_000_000, None),
            (TopUp, 8_766_000, 10_000_000, Some("1,234 credits")),
            (TopUp, 0, 10_000_000, Some("10,000 credits")),
            (TopUp, 9_999_001, 10_000_000, None),
            (TopUp, 9_999_000, 10_000_000, Some("1 credit")),
            (Adjustment, 4_000_000, 5_000_000, Some("1,000 credits")),
            (Compute, 0, -250_000, None),
            (Compute, -144_000, -250_000, None),
        ];
        for (kind, micro, total_micro, owed) in cases {
            let entry = CreditEntry {
                kind,
                at: 1_794_614_400,
                micro,
                total_micro,
                note: None,
                paid_cents: None,
                period: None,
            };
            let view = helpers::credit_entry(&entry);
            assert_eq!(view.owed.as_deref(), owed, "{kind:?} {micro}");
            let amount = credit::signed_words(total_micro);
            assert_eq!(view.amount, Some(amount), "{kind:?} {micro}");
        }
    }

    /// A card is named by its brand as people write it and its last four
    /// digits, Link by its name, and one whose brand is unknown a card.
    #[test]
    fn names_the_card() {
        let cases = [
            (Some("visa"), Some("4242"), "Visa ending in 4242"),
            (
                Some("mastercard"),
                Some("4444"),
                "Mastercard ending in 4444",
            ),
            (
                Some("amex"),
                Some("0005"),
                "American Express ending in 0005",
            ),
            (Some("discover"), Some("1117"), "Discover ending in 1117"),
            (Some("diners"), Some("0004"), "Diners Club ending in 0004"),
            (Some("jcb"), Some("0000"), "JCB ending in 0000"),
            (Some("unionpay"), Some("0005"), "UnionPay ending in 0005"),
            (Some("eftpos_au"), Some("0001"), "Card ending in 0001"),
            (Some("visa"), None, "Visa"),
            (Some("link"), None, "Link"),
            (Some("link"), Some("4242"), "Link"),
            (Some("unknown"), Some("4242"), "Card ending in 4242"),
            (None, None, "Card"),
        ];
        for (brand, last4, name) in cases {
            let card = CardStatus {
                brand: brand.map(str::to_owned),
                last4: last4.map(str::to_owned),
            };
            assert_eq!(helpers::card_name(&card), name, "{brand:?}");
        }
    }

    /// A plan's standing: active, or free, until its months end; due, and
    /// paused once it lapsed, with what it owes and its last try; ended,
    /// with what restarting it costs; broken; retrying, while Apple tries
    /// its charge again, with when the computer goes; or, lapsed without
    /// any of these, unknown.
    #[test]
    fn says_the_plans_standing() {
        const PAID_UNTIL: u64 = 1_794_614_400;
        let plan = |state, method, due, comeback| PlanStatus {
            name: "lexe.bot".to_owned(),
            paid_until: PAID_UNTIL,
            renews: true,
            renews_by: Some(api::PayMethod::Wallet),
            state,
            method,
            card_saved: false,
            allowance: None,
            comeback,
            breaks_at: Some(PAID_UNTIL + 45 * 86_400),
            due,
            apple: None,
        };
        let (active, lapsed) = (api::PlanState::Active, api::PlanState::Lapsed);
        let (card, comp) = (api::PayMethod::Card, api::PayMethod::Comp);
        let failure = api::PlanFailure {
            at: PAID_UNTIL + 60,
            method: api::PayMethod::Wallet,
            wallet: Some("Alby Hub".to_owned()),
            cents: 2_500,
            why: Some("The wallet has too little".to_owned()),
            next_attempt_at: Some(PAID_UNTIL + 8 * 3_600),
        };
        let comeback = api::Comeback {
            periods: 2,
            cents: 5_000,
            paid_until: PAID_UNTIL + 2 * 2_592_000,
            breaks_at: PAID_UNTIL + 45 * 86_400,
        };
        let due_view = |paused, failure| DueView {
            since: PAID_UNTIL,
            grace_until: PAID_UNTIL + 86_400,
            paused,
            months: 1,
            price: "$25".to_owned(),
            paid_until: PAID_UNTIL + 2_592_000,
            breaks_at: PAID_UNTIL + 45 * 86_400,
            failure,
        };
        let failure_view = PlanFailureView {
            at: PAID_UNTIL + 60,
            wallet: Some("Alby Hub".to_owned()),
            price: "$25".to_owned(),
            why: Some("The wallet has too little".to_owned()),
            next_attempt_at: Some(PAID_UNTIL + 8 * 3_600),
        };
        let active_view = |free| PlanStanding::Active {
            until: PAID_UNTIL,
            renews: true,
            free,
            breaks_at: Some(PAID_UNTIL + 45 * 86_400),
        };

        let retrying = |breaks_at| PlanStatus {
            breaks_at,
            apple: Some(api::AppleRenewal::Retrying),
            ..plan(lapsed, api::PayMethod::Apple, None, None)
        };

        let owes = |failure| Some(due(PAID_UNTIL, failure));
        let cases = [
            (plan(active, card, None, None), active_view(false)),
            (plan(active, comp, None, None), active_view(true)),
            (
                plan(active, card, owes(Some(failure.clone())), None),
                PlanStanding::Due {
                    due: due_view(false, Some(failure_view)),
                },
            ),
            (
                plan(lapsed, card, owes(None), None),
                PlanStanding::Due {
                    due: due_view(true, None),
                },
            ),
            (
                plan(lapsed, comp, None, Some(comeback)),
                PlanStanding::Ended {
                    on: PAID_UNTIL,
                    free: true,
                    comeback: ComebackView {
                        months: 2,
                        price: "$50".to_owned(),
                        paid_until: PAID_UNTIL + 2 * 2_592_000,
                        breaks_at: PAID_UNTIL + 45 * 86_400,
                    },
                },
            ),
            (
                plan(api::PlanState::Broken, card, None, None),
                PlanStanding::Broken { on: PAID_UNTIL },
            ),
            (
                retrying(Some(PAID_UNTIL + 45 * 86_400)),
                PlanStanding::Retrying {
                    since: PAID_UNTIL,
                    breaks_at: PAID_UNTIL + 45 * 86_400,
                },
            ),
            (retrying(None), PlanStanding::Unknown),
            (plan(lapsed, card, None, None), PlanStanding::Unknown),
            (
                plan(api::PlanState::Unknown, card, owes(None), None),
                PlanStanding::Unknown,
            ),
        ];
        for (plan, standing) in cases {
            let view = helpers::plan_view(&plan, 0);
            assert_eq!(view.standing, standing, "{plan:?}");
        }
    }

    /// The card and each wallet show, each wallet paying if it is ready or
    /// retrying, and the picks that this version knows; the account can add
    /// a card while the offer takes one and none is saved, and pay by
    /// invoice for credits if the offer takes it.
    #[test]
    fn shows_what_pays() {
        let wallet = |id, standing| WalletStatus {
            id,
            kind: api::WalletKind::Nwc,
            name: format!("Wallet {id}"),
            connected_at: 1_794_614_400,
            expires_at: None,
            standing,
        };
        let retrying = api::WalletStanding::Retrying {
            problem: "No answer".to_owned(),
            next_attempt_at: 1_794_700_000,
        };
        let revoked = api::WalletStanding::Revoked {
            problem: "Revoked".to_owned(),
        };
        let standings = [
            (api::WalletStanding::Ready, true),
            (retrying, true),
            (revoked, false),
            (api::WalletStanding::Expired, false),
            (api::WalletStanding::ReadOnly, false),
            (api::WalletStanding::Unknown, false),
        ];
        let wallets = (1..).zip(&standings);
        let wallets =
            wallets.map(|(id, (standing, _))| wallet(id, standing.clone()));
        let pick = |method, wallet| Some(MethodPick { method, wallet });
        let card = CardStatus {
            brand: Some("visa".to_owned()),
            last4: Some("4242".to_owned()),
        };
        let mut credits = Credits {
            methods: PayMethods {
                card: Some(card.clone()),
                wallets: wallets.collect(),
                plan: pick(api::PayMethod::Wallet, Some(2)),
                topup: pick(api::PayMethod::Invoice, None),
            },
            ..credits(0)
        };
        let view = credits.view(Pays::Here, true).methods;
        let name = view.card.map(|card| card.name);
        assert_eq!(name.as_deref(), Some("Visa ending in 4242"));
        let pays = view.wallets.iter().map(|wallet| (wallet.id, wallet.pays));
        let expected = (1..).zip(standings.iter().map(|(_, pays)| *pays));
        assert_eq!(pays.collect::<Vec<_>>(), expected.collect::<Vec<_>>());
        assert_eq!(view.plan, Some(PayWith::Wallet { id: 2 }));
        assert_eq!(view.top_up, Some(PayWith::Invoice));

        // Picks this version doesn't know show as none.
        credits.methods.plan = pick(api::PayMethod::Wallet, None);
        credits.methods.topup = pick(api::PayMethod::Unknown, None);
        let view = credits.view(Pays::Here, true).methods;
        assert_eq!((view.plan, view.top_up), (None, None));

        // (plan's methods, top-up's methods, card saved, add card, invoice)
        use api::PayMethod::{Card, Invoice, Wallet};
        let cases = [
            (vec![Card], vec![Card], false, true, false),
            (vec![Card], vec![Card], true, false, false),
            (vec![Wallet], vec![Card, Invoice], false, true, true),
            (vec![Wallet], vec![Wallet, Invoice], false, false, true),
            (vec![], vec![], false, false, false),
        ];
        for (plan_methods, topup_methods, saved, add_card, invoice) in cases {
            credits.offer.plan_methods = plan_methods;
            credits.offer.topup_methods = topup_methods;
            credits.methods.card = saved.then(|| card.clone());
            let can = credits.view(Pays::Here, true).can;
            assert_eq!((can.add_card, can.invoice), (add_card, invoice));
        }
    }

    /// The offer's weekly credits, in words.
    #[test]
    fn says_the_weekly_credits() {
        let view = credits(0).view(Pays::Here, true);
        assert_eq!(view.offer.weekly, "5,000 weekly credits");
    }

    /// Each intent that pays, or changes what pays, is refused before the
    /// credit is read, and as the server would refuse it: the plan paid
    /// for already, or not, as it needs; nothing due; a card saved
    /// already; a method the offer doesn't take for it; a wallet gone or
    /// that can't pay; and extra credits without an active plan, or out of
    /// the offer's bounds.
    #[test]
    fn refuses_what_the_server_would() {
        let account = Keys::from_seed_bytes([1; 32]).account;
        let device = Device::with_writer(WriterId::from_array([2; 16]));
        let mut state =
            AccountState::new(device, Model::new(*account.public_key(), 0));
        let words = |error: Option<ErrorView>| error.map(|e| e.message);
        let unread =
            Some("Your account hasn't loaded yet. Try again in a moment.");
        let card = PayWith::Card;
        assert_eq!(words(state.pay_plan_refusal(card)).as_deref(), unread);
        assert_eq!(words(state.retry_plan_refusal()).as_deref(), unread);
        assert_eq!(words(state.add_card_refusal()).as_deref(), unread);

        // Active, a revoked wallet and the card, which pays for both.
        let mut credits = planned(Some(api::PlanState::Active), 0, 0);
        credits.offer.plan_methods =
            vec![api::PayMethod::Card, api::PayMethod::Wallet];
        credits.offer.topup_methods = vec![api::PayMethod::Card];
        credits.methods.wallets = vec![WalletStatus {
            id: 3,
            kind: api::WalletKind::Lexe,
            name: "Lexe".to_owned(),
            connected_at: 1_794_614_400,
            expires_at: None,
            standing: api::WalletStanding::Revoked {
                problem: "Revoked".to_owned(),
            },
        }];
        credits.methods.card = Some(CardStatus {
            brand: None,
            last4: None,
        });
        state.credits = Some(credits.clone());
        let (lexe, gone) =
            (PayWith::Wallet { id: 3 }, PayWith::Wallet { id: 4 });
        let cases = [
            (
                state.pay_plan_refusal(card),
                Some("The plan is paid for already."),
            ),
            (
                state.retry_plan_refusal(),
                Some("Nothing is due on the plan."),
            ),
            (
                state.add_card_refusal(),
                Some("A card is saved already. Change it on Stripe's page."),
            ),
            (state.plan_method_refusal(card), None),
            (state.plan_method_refusal(lexe), Some("Lexe can't pay now.")),
            (
                state.plan_method_refusal(gone),
                Some("That wallet is no longer connected."),
            ),
            (
                state.plan_method_refusal(PayWith::Invoice),
                Some("The plan can't be paid by invoice."),
            ),
            (state.buy_credits_refusal(2_500, card), None),
            (
                state.buy_credits_refusal(2_500, lexe),
                Some("Credits can't be bought with this payment method now."),
            ),
            (
                state.buy_credits_refusal(900, card),
                Some("You can buy from $10 to $1,000 at once."),
            ),
        ];
        for (n, (refusal, said)) in cases.into_iter().enumerate() {
            assert_eq!(words(refusal).as_deref(), said, "{n}");
        }

        // Due, with the wallet picked, which the offer no longer takes.
        let plan = credits.plan.as_mut().unwrap();
        plan.due = Some(due(plan.paid_until, None));
        credits.offer.plan_methods = vec![api::PayMethod::Card];
        state.credits = Some(credits.clone());
        let cases = [
            (state.pay_plan_refusal(card), None),
            (
                state.pay_plan_refusal(lexe),
                Some("The plan can't be paid with this payment method now."),
            ),
            (state.retry_plan_refusal(), None),
            (
                state.plan_method_refusal(card),
                Some(
                    "The plan's payment method can change only while the \
                     plan is paid for.",
                ),
            ),
        ];
        for (n, (refusal, said)) in cases.into_iter().enumerate() {
            assert_eq!(words(refusal).as_deref(), said, "{n}");
        }

        // No plan.
        state.credits = Some(Credits {
            methods: credits.methods,
            ..self::credits(0)
        });
        let refusal = state.buy_credits_refusal(2_500, card);
        let said = Some("Buying credits needs an active plan.");
        assert_eq!(words(refusal).as_deref(), said);
    }

    /// The account's credit, its plan in `state`, with `used_micro` drawn on
    /// its week's allowance of 5,000 credits, and `balance_micro`, as the
    /// server says them.
    fn planned(
        state: Option<api::PlanState>,
        used_micro: i64,
        balance_micro: i64,
    ) -> Credits {
        const ALLOWANCE_MICRO: i64 = 5_000_000;
        let active = state == Some(api::PlanState::Active);
        let allowance = api::Allowance {
            micro: ALLOWANCE_MICRO,
            used_micro,
            resets_at: 1_794_614_400,
        };
        let plan = state.map(|state| PlanStatus {
            name: "lexe.bot".to_owned(),
            paid_until: 1_794_614_400,
            renews: true,
            renews_by: None,
            state,
            method: api::PayMethod::Card,
            card_saved: true,
            allowance: active.then_some(allowance),
            comeback: None,
            breaks_at: None,
            due: None,
            apple: None,
        });
        let spendable_micro = match active {
            true => ALLOWANCE_MICRO - used_micro + balance_micro,
            false => 0,
        };
        Credits {
            balance_micro,
            spendable_micro,
            plan,
            ..credits(0)
        }
    }

    /// What the iPhone app sells through Apple.
    fn apple_offer() -> api::AppleOffer {
        api::AppleOffer {
            account_token: "5b6f3f0e-0c1f-4d5e-9a5f-3c1d2e4f6a7b".to_owned(),
            plan_product: "bot.lexe.plan.monthly".to_owned(),
            packs: vec![api::ApplePack {
                product: "bot.lexe.credit.10k".to_owned(),
                credit_micro: 10_000_000,
            }],
        }
    }

    /// What a plan whose months ended at `paid_until` owes: a month, and
    /// how its last try failed, if it did.
    fn due(paid_until: u64, failure: Option<api::PlanFailure>) -> PlanDue {
        PlanDue {
            periods: 1,
            cents: 2_500,
            paid_until: paid_until + 2_592_000,
            grace_until: paid_until + 86_400,
            failure,
        }
    }

    /// The credit of an account on the free tier, without a plan: its day
    /// of 100 credits, with `used_micro` of them used, paused for `paused`
    /// if it is, and a balance of `balance_micro`, which its cloud computer
    /// may spend. The day ends at midnight UTC.
    fn free(
        used_micro: i64,
        paused: Option<api::FreePause>,
        balance_micro: i64,
    ) -> Credits {
        Credits {
            balance_micro,
            spendable_micro: balance_micro,
            free: Some(FreeStatus {
                daily_micro: 100 * credit::CREDIT_MICRO,
                used_micro,
                resets_at: 1_794_614_400,
                paused,
                trial: api::TrialStatus::default(),
            }),
            ..credits(0)
        }
    }

    /// The account's credit, with no plan, as able to spend `spendable_micro`.
    fn credits(spendable_micro: i64) -> Credits {
        Credits {
            balance_micro: spendable_micro,
            spendable_micro,
            plan: None,
            free: None,
            offer: Offer {
                plan_cents: 2_500,
                allowance_micro: 5_000_000,
                topup_min_cents: 1_000,
                topup_default_cents: 2_500,
                topup_max_cents: 100_000,
                plan_methods: vec![api::PayMethod::Card],
                topup_methods: vec![api::PayMethod::Card],
                lexe_read_only: false,
                plan_free_months: 0,
                search_micro: None,
                apple: None,
            },
            wallet: None,
            methods: PayMethods::default(),
        }
    }

    /// What a home that connects `providers` offers, with each one's
    /// grants.
    fn ready(providers: &[ConnectionProvider]) -> ConnectableView {
        let grants = |provider| match provider {
            ConnectionProvider::Google | ConnectionProvider::Microsoft =>
                vec![Grant::Mail, Grant::Calendar, Grant::Files],
            ConnectionProvider::Dropbox => vec![Grant::Files],
            ConnectionProvider::Unknown => Vec::new(),
        };
        let providers = providers.iter().map(|&provider| ConnectableProvider {
            provider,
            grants: grants(provider),
        });
        let providers = providers.collect();
        ConnectableView::Ready { providers }
    }

    /// An account with a cloud home and a machine home, the selected one,
    /// which focus wakes: the state, the cloud home, and the machine home.
    fn with_homes() -> (AccountState, HomeId, HomeId) {
        let account = Keys::from_seed_bytes([1; 32]).account;
        let device = Device::with_writer(WriterId::from_array([2; 16]));
        let mut state =
            AccountState::new(device, Model::new(*account.public_key(), 0));

        // Each home as another device of the account logged it.
        let home = |byte| HomeId::from_array([byte; 16]);
        let homes = [(3, LogHomeKind::Cloud), (4, LogHomeKind::Machine)];
        for (n, (byte, kind)) in (0..).zip(homes) {
            let pk = *ed25519::KeyPair::from_seed(&[byte; 32]).public_key();
            let record = Record {
                v: Record::VERSION,
                epoch: 0,
                writer: WriterId::from_array([5; 16]),
                n,
                at: 0,
                body: Body::Home(Home {
                    home: home(byte),
                    home_kind: kind.into(),
                    name: "Home".to_owned(),
                    pk,
                    retired: false,
                    rest: Map::new(),
                }),
                device: None,
            };
            let signed = SignedRecord::sign(&account, record);
            state.apply(n + 1, Some(signed), None, false).unwrap();
        }
        let [cloud, machine] = homes.map(|(byte, _)| home(byte));
        state.selected = Some(machine);
        (state, cloud, machine)
    }

    /// A cloud home whose session just ended, and which last said that it
    /// checks a save's base, with the file "a.md" shown, which reads "one".
    fn with_open_file() -> (AccountState, HomeId) {
        let (mut state, cloud, _) = with_homes();
        state.session_opened(cloud);
        state.saves_status(cloud, true, false);
        state.read_file(cloud, "a.md".to_owned(), 0);
        let request = state.effects.iter().find_map(|e| match e {
            Effect::Session {
                message: ToHome::ReadFile { request, .. },
                ..
            } => Some(*request),
            _ => None,
        });
        let read = FileOutcome::Read {
            path: "a.md".to_owned(),
            size: 3,
            data: b"one".to_vec(),
        };
        state.file_read(cloud, request.unwrap(), read, 0);
        state.session_ended(cloud, 0);
        state.set_home_state(cloud, HomeState::Connecting);
        state.effects.clear();
        (state, cloud)
    }

    /// Saves "two" in [`with_open_file`]'s file.
    fn save_two(state: &mut AccountState, cloud: HomeId) {
        let file = state.home_files_view(cloud).file.unwrap();
        let base = file.version.unwrap();
        state
            .save_file(cloud, "a.md", "two".to_owned(), &base)
            .unwrap();
    }

    /// How the save of [`with_open_file`]'s file goes.
    fn save_shown(state: &AccountState, cloud: HomeId) -> FileSaveState {
        state.home_files_view(cloud).file.unwrap().save.unwrap()
    }

    /// A save asked as the cloud home's session broke wakes the home once
    /// it shows asleep, making it no computer, and fails if the home falls
    /// asleep again, or if its wake fails, in that failure's words.
    #[test]
    fn a_save_wakes_its_home_once() {
        // Whether each wake asked for would make a computer.
        let wakes = |state: &mut AccountState| {
            let effects = std::mem::take(&mut state.effects);
            let wakes = effects.into_iter().filter_map(|e| match e {
                Effect::Ready { make, .. } => Some(make),
                _ => None,
            });
            wakes.collect::<Vec<_>>()
        };
        let error = ErrorView::new(ErrorKind::Other, "No room");
        let slept = "This computer went to sleep before the file was saved. \
                     Try again.";
        for (ends, why) in [
            (HomeState::Asleep, slept),
            (HomeState::Failed { error }, "No room"),
        ] {
            let (mut state, cloud) = with_open_file();
            save_two(&mut state, cloud);
            state.effects.clear();
            state.set_home_state(cloud, HomeState::Asleep);
            assert_eq!(wakes(&mut state), [false]);
            let step = WakeStep::Placing;
            state.set_home_state(cloud, HomeState::Waking { step });
            let waking = FileSaveState::Saving { waking: true };
            assert_eq!(save_shown(&state, cloud), waking);

            state.set_home_state(cloud, ends);
            assert!(wakes(&mut state).is_empty());
            let why = why.to_owned();
            let failed = FileSaveState::Failed { why };
            assert_eq!(save_shown(&state, cloud), failed);
        }
    }

    /// A save fails at once on a home that can't come until its user acts:
    /// out of credit, or unpaired. It wakes nothing, reads no credit, and
    /// sends nothing.
    #[test]
    fn a_save_to_a_home_that_cant_come_asks_nothing() {
        let pairing = PairingState::NeedsCode { error: None };
        for (shown, refused) in [
            (HomeState::Asleep, Some(RefusedWake::Unread)),
            (HomeState::Unpaired { pairing }, None),
        ] {
            let (mut state, cloud) = with_open_file();
            state.refused_wake = refused;
            state.set_home_state(cloud, shown);
            let error = match refused {
                Some(_) => state.no_credit(),
                None => ErrorView::unpaired("Home"),
            };
            save_two(&mut state, cloud);
            assert!(state.effects.is_empty());
            let why = error.message;
            let failed = FileSaveState::Failed { why };
            assert_eq!(save_shown(&state, cloud), failed);
        }
    }

    /// A device that read none of the log has nothing to give, whatever
    /// epoch it knows.
    #[test]
    fn an_empty_replica_has_nothing_to_give() {
        let account = Keys::from_seed_bytes([1; 32]).account;
        let model = Model::awaiting_epoch(*account.public_key());
        let device = Device::with_writer(WriterId::from_array([2; 16]));
        let mut state = AccountState::new(device, model);
        assert_eq!(state.seen(), None);
        assert!(state.model.adopt(3));
        assert_eq!(state.seen(), None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    mod chain {
        use proptest::{collection::vec, prelude::*, sample::Index};

        use super::*;

        proptest! {
            /// A device that takes the log a page at a time, the pages cut
            /// anywhere and each reading again any of what came before it,
            /// states the chain of the log read whole.
            #[test]
            fn the_chain_is_the_same_in_any_pages(
                entries in vec(any::<[u8; 32]>(), 0..40),
                pages in vec((any::<Index>(), any::<Index>()), 0..10),
            ) {
                let account = Keys::from_seed_bytes([1; 32]).account;
                let model = Model::new(*account.public_key(), 3);
                let device = Device::with_writer(WriterId::from_array([2; 16]));
                let mut state = AccountState::new(device, model);

                let len = entries.len();
                let mut taken = 0;
                for (again, more) in pages {
                    let from = taken - again.index(taken + 1);
                    let to = taken + more.index(len - taken + 1);
                    for seq in from + 1..=to {
                        state.chain_on(seq as u64, &entries[seq - 1]);
                    }
                    taken = to;
                }
                for seq in taken + 1..=len {
                    state.chain_on(seq as u64, &entries[seq - 1]);
                }

                let chain = |chain, entry| mark::Mark::chain(&chain, entry);
                let hash = entries.iter().fold(mark::Mark::START, chain);
                let whole = (len > 0).then_some(SeenMark {
                    epoch: 3,
                    seq: len as u64,
                    hash,
                });
                prop_assert_eq!(state.seen(), whole);
            }
        }
    }
}
