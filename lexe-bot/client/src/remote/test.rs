//! The real client against an in-process fake of lexe.bot's backend and of
//! lexe.cloud with one host: a [`Platform`] whose `fetch` the fakes answer,
//! as the servers would, from the core crates' models.

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet, HashSet},
    slice,
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use dcap_qvl::QuoteCollateralV3;
use der::Decode;
use futures_channel::{mpsc, oneshot};
use futures_util::{FutureExt, StreamExt};
use lexe_bot_core::{
    api::{
        Account as BotAccount, AlarmOutcome, AlarmStatus, Allowance,
        AppendRequest, AppendResponse, AppleOutcome as WireAppleOutcome,
        AppleTransactionsRequest, AppleTransactionsResponse, AttachRead,
        AttachWrite, AuthResponse, BotErrorKind, ConnectFlow, ConnectStarted,
        ConnectState as FlowState, CreditEntry, CreditKind as CreditEntryKind,
        CreditsResponse, DeleteAccountRequest, DeletedDesktop, EmailRequest,
        ErrorData, ErrorResponse, FlowResponse, FreePause, FreeStatus,
        HomeConfig, HomeStatus, LexeStartRequest,
        LinkPurpose as WireLinkPurpose, LinkRequest, LinkResponse, LiveStart,
        LogEntry, LoginCodeRequest, LoginFinishRequest, LoginFinishResponse,
        LoginStartRequest, LoginStartResponse, MailedCode, MethodPick,
        NextWake, NwcCompleteRequest, NwcPasteRequest, NwcStartRequest,
        NwcWallet as WireNwcWallet, Offer, PasswordProof, PasswordResponse,
        PayMethod as WirePayMethod, PayMethods, Payment, PaymentPurpose,
        PaymentState as WireState, Period, PlacedDesktop, PlanCheckoutRequest,
        PlanMethodRequest, PlanState, PlanStatus, PortalResponse, PurgeRequest,
        PurgeResponse, PutDesktopRequest, PutHomeRequest, RELAY_WAITING,
        ReadResponse, RecoverStartRequest, RecoverStartResponse, RecoveryPair,
        RemoveEmailRequest, Renewal, RenewalRequest, ReportRequest,
        ResetResponse, ResetStartRequest, SaveCardRequest, SealedRecord,
        SetEmailRequest, SetPasswordRequest, SetRecoveryRequest, SignedPayload,
        SignedRequest, SignupCodeRequest, SignupResponse, TokenMessage,
        TopUpRequest, WaitlistJoinRequest, WakeResponse, WakeTimings,
        WalletKind as WireWalletKind, WalletStanding as WireStanding,
        WalletStatus,
    },
    attach::{AttachMessage, MachineAttach},
    deploy,
    ids::{
        AccountNumber, BlobHash, ChatId, ConnectFlowId, ConnectionId, CopyId,
        HomeId, ModelId, NodeId, RoutineId, WriterId,
    },
    keys::{
        AgentSecret, AuthSecret, BotSeed, HomeKey, InvalidRecoveryCode,
        KdfParams, MachineKeys, RecoveryCode, SealedSeed, SessionPsk,
    },
    log::{
        About, Body, Connection, ConnectionProvider as WireProvider,
        ConnectionState as WireConnectionState, Deposit, EntryId, EntryOp,
        Gate, Grant as WireGrant, HeldDeposit, Home, HomeKind, MAX_MEMORY_LEN,
        Memory, ModelSelection, ModelTarget, Node, Outcome, Payload, Prompt,
        REPLICA_VERSION, Record, RecordRef, Request, Routine, RoutineRun,
        Schedule, Settings,
        model::{DropCause, Model, PendingRequest, Rejection},
        samples::Sample,
    },
    seal::LogKey,
    session::{
        ComputerState, ConnectOutcome, ConnectUrl, ConnectionsState,
        DeltaField, HomeEvent, HomeSession, HomeSessionConfig, PairingCode,
        ToClient, ToHome,
    },
    version::{self, Software},
};
use lexe_byte_array::ByteArray;
use lexe_cloud_core::{
    api::{
        AttestRequest, AuthResponse as CloudAuthResponse, Desktop,
        DesktopState, Placement, ServiceOnlyHome, ServiceOnlyPlacement,
        SignedPayload as CloudPayload, SignedRequest as CloudSignedRequest,
        SiteName, SiteNames, Tier, WakeFailure,
    },
    hostd_api::{
        ContainerState, ContainerStatus, HostdErrorKind, ProvisionRequest,
        ServiceOnlyRequest, ServiceOnlyState, ServiceOnlyStatus, ServiceStatus,
        StartSteps,
    },
    ids::{ContainerId, DataDiskId, HostId, InstanceId, ServiceOnlyId},
    keys::UserPk,
    kms::{
        CachedKeyResponse, CachedKeyState, CertKey, HandoffLink, Handoffs,
        KmsHostId, Records, RecordsRequest, RecordsResponse, SealedCachedKey,
        SealingKey, SealingKeyRequest, TargetPolicy,
    },
    log::{
        Checkpoint, Floor, InclusionProof, KeyId, LogEntry as CloudLogEntry,
        LogEvent, LogPolicy, NoteSignature, ReleaseProof, SignatureType,
        SignedEntry, SignedNote, leaf_hash, node_hash,
    },
    measure::Sha256Digest,
    provision::{
        DataDiskState, ProvisionKey, ProvisionKeyRequest,
        SealedProvisionRequest, SealedServiceOnlyRequest, ServiceOnlyKey,
        ServiceOnlyKeyRequest,
    },
    release::ImageRelease,
    session::{HostSig, TrustPolicy},
};
use lexe_crypto::{
    ed25519,
    rng::{RngExt, SysRng},
};
use lexe_sha256::sha256;
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _},
};
use secrecy::ExposeSecret;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use tokio::{runtime::Handle, time::timeout_at};

use super::{
    Ctx, KeptError, Outdated, StoredAccount, UnknownKey, credits::KeptCredit,
    payments::KeptTopUp,
};
use crate::{
    client::{Client, Effect, Updates},
    config::{Config, Environment, Pays},
    credit,
    intent::{AboutField, ConnectHow, Intent, Secret},
    markdown::{Inline, MdBlock},
    platform::{
        BoxFuture, DEVICE_SECRET, HttpRequest, HttpResponse, Kept, KeptData,
        Lease, Method, Platform, PlatformError, SealedCopy, SeedKept, Socket,
        SocketMessage, native::NativePlatform,
    },
    update::Update,
    verification::HostCheckView,
    view::{
        AccountDeletion, AppleOutcome, ApprovalMode, Block, BlockContent,
        ChangeAuthor, ChangeView, ChatSummary, CodeTask, ComputerView,
        ConnectBy, ConnectState, ConnectView, ConnectableView,
        ConnectionProvider, ConnectionState, CreditKind, CreditsAction,
        CreditsStanding, DeletionState, DepositView, EmailChange, ErrorKind,
        ErrorView, Grant, HomeConnectView, HomeState, LinkPurpose,
        MemoryEntryView, MemoryView, MissedView, NextComputer, NotKeptReason,
        NwcWallet, PairingState, PayMethod, PayWith, PaymentState,
        PlanStanding, PortalView, RecoveryChange, RenewalView, RoutineChatView,
        RunView, ScheduleView, SendMode, SessionStep, SessionTask, SessionView,
        SignupPolicy, SyncState, TurnOutcome, WaitingView, WakeStep,
        WalletKind, WalletStanding, WalletView, WhyOut, credit_reason,
    },
};

mod admission;
mod apple;
mod attach;
mod blobs;
mod browser;
mod connectors;
mod consent;
mod copies;
mod desktop_screen;
mod desktop_view;
mod disk;
mod enclaves;
mod erase;
mod feedback;
mod files;
mod first_sync;
mod free;
mod halted;
mod home_keys;
mod incognito;
mod live_view;
mod methods;
mod opened;
mod paired;
mod passwords;
mod privacy;
mod quiet;
mod reads;
mod refused;
mod reports;
mod run_versions;
mod secrets;
mod seen;
mod selection;
mod sign_up;
mod taken;
mod tokens;
mod turn_wakes;
mod unauthorized;
mod update;
mod user_secrets;
mod without_computer;

// --- The fake servers --- //

/// lexe.bot's backend and lexe.cloud, in memory.
#[derive(Default)]
struct Servers {
    /// Every request's URL, and its body, in order.
    urls: Vec<String>,
    bodies: Vec<Vec<u8>>,
    /// How many requests and sockets the clients made.
    requests: u32,
    /// The invite a signup needs, if any, and the months of the plan it
    /// comps.
    invite: Option<String>,
    invite_months: u32,
    /// The flows of mailed codes, by id, and every mail sent, in order: to
    /// whom, and its code, or `None` for a notice that the address is
    /// taken.
    mail_flows: BTreeMap<String, MailFlow>,
    mailbox: Vec<(String, Option<String>)>,
    /// Refuses to mail any code, as lexe.bot's limits do.
    mail_limited: bool,
    /// How many signups to answer that another is under way.
    pending_signups: u32,
    accounts: BTreeMap<AccountNumber, FakeAccount>,
    /// The accounts deleted, whose tokens, `/auth` and sockets are refused.
    deleted_accounts: BTreeSet<AccountNumber>,
    /// The account keys of before a reset, with when it was, refused at
    /// `/auth`.
    reset_keys: Vec<(ed25519::PublicKey, u64)>,
    /// Refuses the requests under this path as for a deleted account.
    gone_on: Option<&'static str>,
    /// Refuses the requests under this path with this status and error.
    refuse_on: Option<(&'static str, u16, ErrorResponse)>,
    /// What each request, socket and relay session said the client is: by
    /// URL, with each socket's by its route, and each session's `Auth` as
    /// `auth`.
    clients: Vec<(String, Option<Software>)>,
    /// Holds changes of the password, and deletions of the account, until
    /// cleared.
    hold_password: bool,
    /// Loses the answer to the next change of the password, which goes
    /// through.
    lose_password_answer: bool,
    /// Loses the next change of the password before it lands, keeping its
    /// parameters in `unlanded_kdf` for the next `login/start` to answer, as
    /// if it landed between the device's confirming mint and that read.
    unlanded_password: bool,
    unlanded_kdf: Option<KdfParams>,
    /// Answers as lexe.bot did before it counted password changes: no
    /// answer says a sign-in generation.
    old_server: bool,
    hold_delete: bool,
    /// Loses the answer to the next deletion of the account, which goes
    /// through.
    lose_delete_answer: bool,
    /// Loses the answer to the next change of the recovery code, which goes
    /// through.
    lose_recovery_answer: bool,
    /// Bearer tokens: lexe.bot's, by account, and lexe.cloud's, by user.
    tokens: BTreeMap<String, Bearer>,
    /// The tokens that `DELETE /v1/auth` ended, in order.
    ended_tokens: Vec<String>,
    /// The paths of the requests refused with 401 `Unauthorized`, as those
    /// with a token lexe.bot doesn't have are, in order.
    unauthorized: Vec<String>,
    homes: BTreeMap<HomeId, PutHomeRequest>,
    /// The machine homes' keys, as lexe.bot keeps them.
    home_keys: BTreeMap<HomeId, ed25519::PublicKey>,
    /// Each `PUT /v1/homes/{home}` that named a key, and when.
    key_puts: Vec<(HomeId, PutHomeRequest, tokio::time::Instant)>,
    /// Refuses the next `PUT /v1/homes/{home}`s that name a key, one each,
    /// first to last, before anything else.
    refuse_key_puts: Vec<(u16, ErrorResponse)>,
    /// Whose each home is, where an account told the server of it.
    owners: BTreeMap<HomeId, AccountNumber>,
    /// The attach mailbox's first messages, by their flow's id in hex, as
    /// each computer posted it.
    hellos: BTreeMap<String, AttachMessage>,
    /// The computers' ends of those flows, which answer a reply with yes.
    machines: BTreeMap<String, MachineAttach>,
    /// The computers' answers, message 3, by their flow's id in hex.
    answers: BTreeMap<String, AttachMessage>,
    /// The keys each computer was sent, by its flow's id in hex.
    sent_keys: BTreeMap<String, MachineKeys>,
    host: Option<FakeHost>,
    /// lexe.cloud's key host, which the control plane offers.
    key_host: FakeKeyHost,
    /// The links of the key hosts' handoffs, oldest first, as lexe.cloud
    /// gives them.
    handoffs: Vec<HandoffLink>,
    /// The homes' alarm, as the server shows it.
    alarm: Option<AlarmStatus>,
    /// How many deposits and withdrawals the key host took, and how many
    /// times it was verified.
    deposits: u32,
    key_host_attests: u32,
    /// Holds each deposit check as it ends, before it keeps when, and how
    /// many reached that.
    hold_check_ends: bool,
    check_ends: u32,
    /// The desktop's polls left before its host is ready.
    placing: u32,
    /// How many reads of the desktop a wake's host takes to be ready, 1
    /// unless set. A host that takes 1 is up, so ready by the wake's answer,
    /// and one that takes more boots, as the answer says.
    place_after: Option<u32>,
    /// The wake answers no placement, as a backend before it did.
    old_wake: bool,
    /// Wakes the cloud home without its computer for each wake that asks
    /// for that start, as lexe.bot's free tier may pick.
    picks_without_computer: bool,
    /// The cloud homes' state without their computers, as the account's
    /// listing gives it.
    lists_without_computer: Option<DesktopState>,
    /// The cloud home as lexe.cloud has it awake without its computer, on
    /// [`Servers::host`].
    service_only: Option<FakeServiceOnly>,
    /// The services that host was given for it, in order.
    provisioned_without_computer: Vec<ServiceOnlyRequest>,
    /// Fails the next service started without its computer, with this
    /// message.
    fail_service: Option<String>,
    /// The wakes' reports, by home.
    wake_timings: Vec<(HomeId, WakeTimings)>,
    /// The reports of replies, in order.
    reports: Vec<ReportRequest>,
    /// The feedback sent, in order: its query and its sealed bytes.
    feedback: Vec<(String, Vec<u8>)>,
    /// The iPhone app's purchases, by call, in order.
    apple_calls: Vec<Vec<String>>,
    /// Answers a call with the iPhone app's purchases with an outcome too
    /// few.
    apple_short: bool,
    /// lexe.cloud refuses an attestation's POST with 405, as before it took
    /// one, so the nonce goes only in a GET's query.
    old_attest: bool,
    /// When the desktop was read, in unix milliseconds by the test's clock.
    desktop_reads: Vec<u64>,
    /// When the cloud home's wakes were asked for, likewise.
    wake_times: Vec<u64>,
    /// No host runs the desktop: it reads asleep until a wake places it.
    asleep: bool,
    /// How many more reads find the desktop going to sleep on its host, as
    /// lexe.cloud's sleep does, before it is asleep. A wake meanwhile
    /// places nothing.
    sleeping_reads: u32,
    /// Why the desktop's last wake failed, which it says while asleep, until
    /// a wake places it, as lexe.cloud does.
    wake_failure: Option<WakeFailure>,
    /// Holds wakes of the cloud home until cleared, as a server slow to
    /// answer would.
    hold_wakes: bool,
    /// Holds makes of the cloud home's computer until cleared.
    hold_makes: bool,
    /// Holds registrations of homes, `PUT /v1/homes/{home}`, until cleared.
    hold_home_puts: bool,
    /// Holds the relay's reads of the cloud home's tenant until cleared.
    hold_tenant_reads: bool,
    /// Holds lexe.cloud's tokens until cleared.
    hold_cloud_auth: bool,
    /// Holds lexe.bot's tokens until cleared.
    hold_bot_auth: bool,
    /// Holds lexe.bot's ends of tokens, `DELETE /v1/auth`, until cleared.
    hold_token_ends: bool,
    /// Holds the relay's attestations of the desktop's host until cleared.
    hold_attestations: bool,
    /// Attests the desktop's host for another nonce, which fails its check.
    misattest: bool,
    /// The desktop's screen, as its host serves it.
    screen: desktop_view::FakeScreen,
    /// Signs the host's provision key with a key other than its attested
    /// one.
    other_key_signs: bool,
    change_key_request: Option<fn(&mut ProvisionKeyRequest)>,
    /// Holds the relay's refusals of a home whose `lexebot` isn't connected
    /// until cleared, though it may connect meanwhile.
    hold_refusals: bool,
    /// Refuses a client of a home whose `lexebot` isn't connected at once,
    /// though it asks to wait, as a relay that holds no client does.
    old_relay: bool,
    /// How many times the relay held a client for its home.
    waits: u32,
    /// Closes each socket, live or relayed, with this refusal once it has
    /// the token, as lexe.bot's limits do, and notes its route and when.
    refuse_sockets: Option<(BotErrorKind, &'static str)>,
    refused_sockets: Vec<(&'static str, tokio::time::Instant)>,
    provisioned: Vec<ProvisionRequest>,
    /// The homes whose `lexebot` is connected, as each knows the account.
    lexebots: BTreeMap<HomeId, FakeLexebot>,
    logs: BTreeMap<AccountNumber, Vec<LogEntry>>,
    epochs: Epochs,
    /// Whether the deployment erases deleted chats, as reads and the live
    /// socket say, and as it takes purges.
    erases: bool,
    /// Whether it also erases a memory's entries, as they say.
    erases_entries: bool,
    /// The entries that purges replaced, by account, which none may replace
    /// again.
    purged: BTreeMap<AccountNumber, BTreeSet<u64>>,
    /// Holds purges until cleared, as a server slow to answer would.
    hold_purges: bool,
    /// Sends the live sockets nothing appended, as a lagging connection.
    mute_live: bool,
    /// Keeps the next purge unanswered, as one still on its way, which lands
    /// once [`Self::land_delayed`].
    delay_purge: bool,
    delayed: Vec<HttpRequest>,
    /// The server ends of the live sockets, and of the relay's, by
    /// account.
    live: Vec<(AccountNumber, mpsc::Sender<SocketMessage>)>,
    relays: Vec<(AccountNumber, mpsc::Sender<SocketMessage>)>,
    /// Refuses appends, as a server out of service would.
    refuse_appends: bool,
    /// Holds appends until cleared, as a server slow to answer would.
    hold_appends: bool,
    /// The URLs of the requests held as they came, in order.
    held: Vec<String>,
    /// The machine homes deleted, in order.
    deleted_homes: Vec<HomeId>,
    /// Lists still each machine home it deletes, as when a deletion
    /// didn't take.
    keeps_deleted_homes: bool,
    /// The account's credit, in USD micro-dollars, and its history.
    balance_micro: i64,
    credit_history: Vec<CreditEntry>,
    /// What the account may spend on its cloud computer, in USD
    /// micro-dollars, if not its balance. A wake is refused at or below
    /// zero, unless it may start the home without its computer on `free`.
    spendable_micro: Option<i64>,
    plan: Option<PlanStatus>,
    /// The free tier's day, as reads of the account say it.
    free: Option<FreeStatus>,
    /// The free tier's pause for want of a sign-in stays after a mint,
    /// which would end it.
    sign_in_pause_stays: bool,
    /// The wallet a request naming none means, for a client before several
    /// wallets.
    wallet: Option<WalletStatus>,
    /// The card, the wallets and the picks; the wallets are numbered from
    /// `wallet_ids` on.
    methods: PayMethods,
    wallet_ids: i64,
    /// The flows that connect a wallet, by id, and how many started, which
    /// numbers them from 1.
    flows: BTreeMap<String, FakeFlow>,
    started_flows: u32,
    /// How many reads of a flow to refuse, as a server out of service
    /// would.
    refuse_flow_reads: u32,
    /// The connection strings pasted, and why to refuse the next, if set.
    pasted: Vec<NwcPasteRequest>,
    refuse_paste: Option<String>,
    /// Refuses to remove a wallet, as a server out of service would, and
    /// counts the asks.
    refuse_removal: bool,
    removals: u32,
    /// The account's payments, the first numbered 1.
    payments: Vec<Payment>,
    /// Each request of the routes that pay, or that change the plan or
    /// the methods: its path and its body, in order.
    paid: Vec<(String, Value)>,
    /// How long a checkout's page stays open, in seconds, if not an hour,
    /// and an invoice, if not 10 minutes.
    page_secs: Option<u64>,
    invoice_secs: Option<u64>,
    /// How many reads of a payment were answered, and how many more to
    /// refuse for the limit.
    payment_reads: u32,
    limit_payment_reads: u32,
    /// How the wallet answers a charge within the server's wait: paid,
    /// unless set.
    charge_answer: Option<WireState>,
    /// How many times the wallet was charged, and the payment made for each
    /// top-up's idempotency key, which is the account's alone.
    charges: u32,
    top_up_keys: BTreeMap<(AccountNumber, String), i64>,
    /// How many answers to a payment's start to lose, though each goes
    /// through.
    lose_payment_answers: u32,
    /// A card subscription renews the plan, which refuses a checkout,
    /// whether or not the plan's status says a card is saved.
    card_subscription: bool,
    /// Holds reads of the log until cleared.
    hold_log_reads: bool,
    /// How many more reads of the log to answer, if set, before holding
    /// the rest until cleared.
    log_reads_left: Option<usize>,
    /// The most records a read of the log gives, if set, as a server whose
    /// byte limit ends a page early does.
    read_page: Option<usize>,
    /// Holds reads of the account, which carry the homes, until cleared,
    /// and counts those answered.
    hold_homes: bool,
    homes_reads: u32,
    /// The homes poll reuses its task. A separate credit read starts
    /// a new task, so only repeat readers count as polls.
    account_readers: HashSet<tokio::task::Id>,
    /// When each repeat reader asked for the account.
    poll_times_ms: Vec<u64>,
    /// Holds the answers to reads of the account, made as each came, until
    /// cleared, as a network that delivers one late does.
    hold_homes_answers: bool,
    /// How many reads of the account to refuse, as a server out of service
    /// would.
    refuse_account_reads: u32,
    /// Appends each request's records in reverse, as a server that reorders
    /// them would.
    reverse_appends: bool,
    /// How many times a client reached each home through the relay.
    relayed: BTreeMap<HomeId, u32>,
    /// How many times the cloud home was woken, and refused for want of
    /// credit.
    wakes: u32,
    refused_wakes: u32,
    /// The cloud home's last desktop deleted.
    deleted: Option<DeletedDesktop>,
    /// The lexe.cloud user that sign-up's grant named.
    cloud_user: Option<UserPk>,
    /// The site lexe.cloud answers to, if not [`config`]'s.
    cloud_site: Option<SiteName>,
    /// How many times the cloud home was made a computer, and a wake was
    /// refused as it had none.
    makes: u32,
    computerless_wakes: u32,
    /// How many makes of a computer to answer that another is under way,
    /// and how many more to fail, as lexe.cloud failing would.
    pending_makes: u32,
    fail_makes: u32,
    /// What the next wakes of the cloud home fail with, the first first, as
    /// lexe.bot answers when lexe.cloud fails or refuses them.
    fail_wakes: Vec<(u16, ErrorResponse)>,
    /// Loses the answer to the next sign-up, which goes through.
    lose_signup_answer: bool,
    /// The links mailed, oldest first.
    links: Vec<FakeLink>,
    /// The waiting list's joins, oldest first, and whether each is
    /// confirmed. Each address's links' tokens are `confirm:<address>` and
    /// `leave:<address>`.
    waitlist: Vec<(String, bool)>,
    /// Loses the answer to the next reset, which goes through.
    lose_reset_answer: bool,
    /// What the relay proves of the host's release, and Intel's collateral
    /// with it: `fake`, and none, unless set.
    trust: Option<Value>,
    collateral: Option<Value>,
    /// What the host finds of the desktop's disk: blank, unless set.
    disk: Option<DataDiskState>,
    /// Refuses to provision a host, with this status and error: a host's
    /// own, which lexe.cloud's relay passes on, or lexe.cloud's.
    refuse_provision: Option<(u16, ErrorResponse)>,
    /// Refuses what is sealed to a host's provision key, likewise.
    refuse_sealed: Option<(u16, ErrorResponse)>,
    /// The provisioned tenant, as its host has it: waiting for its disk
    /// until [`Servers::attach_blank_disk`].
    tenant: Option<ContainerState>,
    /// Answers the desktop as a later lexe.cloud might: in a state and tier
    /// this version doesn't know, with a field it doesn't know, its host
    /// ready.
    later_desktop: bool,
    /// Answers the tenant as a later hostd might: without the fields the
    /// client doesn't use, with one it doesn't know, and while it waits for
    /// its disk, in a state it doesn't know.
    later_hostd: bool,
    /// Panics on a sign-up, as a runtime without IO makes a request do.
    panic_on_signup: bool,
    /// lexe.bot is down, and how its requests fail: its sockets fail to
    /// open either way.
    bot_down: Option<Down>,
    /// The URLs of the requests lexe.bot failed while down, in order.
    unanswered: Vec<String>,
    /// Each account's blobs, sealed, by their hash.
    blobs: BTreeMap<(AccountNumber, BlobHash), Vec<u8>>,
    /// The bytes of blobs an account may keep: no limit unless set.
    blob_quota: Option<usize>,
}

/// How a request to lexe.bot fails while it is down.
#[derive(Copy, Clone, Debug)]
enum Down {
    /// Nothing answers.
    Unanswered,
    /// The proxy in front of it answers with its own page.
    Proxied,
}

/// The log's epoch as each way to it says: 0 for all at first.
#[derive(Default)]
struct Epochs {
    read: u32,
    live: u32,
    /// The epoch an append must name, else it is refused with `WrongEpoch`.
    append: u32,
}

/// A flow that connects a wallet: by NWC, in `nwc`, or else by LexeConnect.
struct FakeFlow {
    nwc: Option<WireNwcWallet>,
    /// Connecting again the wallet it `replaces`, if any.
    replaces: Option<i64>,
    flow: ConnectFlow,
    /// How many times it was read, and the approvals its page returned.
    reads: u32,
    completed: Vec<NwcCompleteRequest>,
}

/// A `lexebot`'s end of its sessions.
struct FakeLexebot {
    psk: SessionPsk,
    config: HomeSessionConfig,
    /// The code it shows to pair a device.
    code: Option<PairingCode>,
    /// What its sessions received.
    received: Arc<Mutex<Vec<ToHome>>>,
    /// What its sessions are to send, each once.
    sends: Arc<Mutex<Vec<ToClient>>>,
    /// What it sends a device that its session admits, before anything
    /// else.
    greeting: Vec<ToClient>,
    /// What its sessions answer a message with at once, if anything.
    answer: Option<Arc<dyn Fn(&ToHome) -> Option<ToClient> + Send + Sync>>,
}

impl FakeLexebot {
    /// A greeting as `lexebot`'s: its status, with its computer ready and
    /// nothing running.
    fn greeting() -> Vec<ToClient> {
        vec![ToClient::Status {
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
            enclaves: None,
        }]
    }
}

struct FakeAccount {
    pk: ed25519::PublicKey,
    kdf: KdfParams,
    auth_hash: [u8; 32],
    sealed_seed: SealedSeed,
    recovery: Option<RecoveryPair>,
    email: Option<String>,
    /// The mail provider refuses `email`, until it changes.
    email_refused: bool,
    /// How many times its password changed since it was made or reset.
    sign_in_generation: u64,
}

/// A mailed link, as lexe.bot keeps it: it works once.
struct FakeLink {
    token: String,
    purpose: WireLinkPurpose,
    account: AccountNumber,
    used: bool,
}

/// A mailed code's flow, as lexe.bot keeps it.
struct MailFlow {
    purpose: MailPurpose,
    email: String,
    /// The codes mailed in it, the newest last, any of which redeems it;
    /// none where notices went in their place.
    codes: Vec<String>,
    /// The wrong codes it takes before it ends; none once used or expired.
    tries: u32,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum MailPurpose {
    SignUp,
    SignIn(AccountNumber),
    SetEmail(AccountNumber),
}

#[derive(Clone)]
enum Bearer {
    Bot(AccountNumber),
    /// lexe.bot's, of an account's key from before its reset at this time.
    Reset(u64),
    Cloud,
}

/// hostd: its attested certificate, and the provision key it issued.
struct FakeHost {
    cert_der: Vec<u8>,
    signer: EcdsaKeyPair,
    key: Option<ProvisionKey>,
    instance: InstanceId,
    data_disk: DataDiskId,
    tenant: ContainerId,
}

/// The cloud home awake without its computer: its slot's id, the reads of
/// it left before it is awake, the provision key its host issued, and its
/// service's state there once it was provisioned.
struct FakeServiceOnly {
    id: ServiceOnlyId,
    reads_left: u32,
    key: Option<ServiceOnlyKey>,
    service: Option<ServiceOnlyState>,
}

impl FakeServiceOnly {
    fn new() -> Self {
        Self {
            id: ServiceOnlyId::from_array([9; 16]),
            reads_left: 0,
            key: None,
            service: None,
        }
    }

    /// Where it runs, as lexe.cloud says.
    fn placement(&self) -> ServiceOnlyPlacement {
        ServiceOnlyPlacement {
            host_id: HostId::from_array([8; 16]),
            id: self.id,
        }
    }
}

/// lexe.bot's sponsor key on lexe.cloud.
fn sponsor_pk() -> UserPk {
    UserPk::new([0x5a; 32])
}

type Answer = Result<Value, (u16, ErrorResponse)>;

impl Servers {
    /// What lexe.cloud takes a signed request for: its site alone.
    fn cloud_sites(&self) -> SiteNames {
        let site = self
            .cloud_site
            .clone()
            .unwrap_or_else(|| deploy::site_name(&config().cloud_url).unwrap());
        SiteNames {
            names: vec![site],
            takes_unnamed: false,
        }
    }

    /// Answers `request`, made at `now` (unix seconds).
    fn handle(&mut self, request: &HttpRequest, now: u64) -> HttpResponse {
        let token = request.headers.iter().find_map(|(name, value)| {
            let token = value.strip_prefix("Bearer ")?;
            (name == "authorization").then(|| token.to_owned())
        });
        let bearer = token.as_ref().and_then(|t| self.tokens.get(t).cloned());
        let body = request.body.clone().unwrap_or_default();
        let path = request.url.split_once("://").unwrap().1;
        let path = &path[path.find('/').unwrap()..];
        let gone = match &bearer {
            Some(Bearer::Bot(number))
                if self.deleted_accounts.contains(number) =>
                Some(account_gone()),
            Some(Bearer::Reset(at)) => Some(account_reset(*at)),
            _ if self.gone_on.is_some_and(|route| path.starts_with(route)) =>
                Some(account_gone()),
            _ => None,
        };
        if gone.is_none()
            && let Some(hash) = path.strip_prefix("/v1/blob/")
        {
            return self.blob(request.method, bearer, hash, body);
        }
        let pays = ["/v1/plan/", "/v1/topups", "/v1/card", "/v1/wallets/"];
        if pays.iter().any(|route| path.starts_with(route)) {
            let sent = serde_json::from_slice(&body).unwrap_or(Value::Null);
            self.paid.push((path.to_owned(), sent));
        }
        let answer = match (request.method, path.split('?').next().unwrap()) {
            // Before `gone`, as lexe.bot ends a token without asking whose
            // it is.
            (Method::Delete, "/v1/auth") => self.end_token(token),
            _ if let Some(gone) = gone => Err(gone),
            (Method::Get, "/v1/cloud/sponsor") =>
                Ok(json!({ "sponsor_pk": sponsor_pk() })),
            (Method::Post, "/v1/signup/code") => self.signup_code(&body),
            (Method::Post, "/v1/signup") => self.signup(&body, now),
            (Method::Post, "/v1/login/start") => self.login_start(&body),
            (Method::Post, "/v1/login/code") => self.login_code(&body),
            (Method::Post, "/v1/login/finish") => self.login_finish(&body),
            (Method::Post, "/v1/reset/start") => self.reset_start(&body),
            (Method::Post, "/v1/reset/look") => self.look_at_link(&body, now),
            (Method::Post, "/v1/reset/renewal") => self.stop_renewal(&body),
            (Method::Post, "/v1/reset") => self.reset(&body, now),
            (Method::Get, "/v1/signup/policy") =>
                Ok(json!({ "invite_required": self.invite.is_some() })),
            (Method::Post, "/v1/waitlist/join") => self.join_waitlist(&body),
            (Method::Post, "/v1/waitlist/confirm") =>
                self.confirm_waitlist(&body),
            (Method::Post, "/v1/waitlist/leave") => self.leave_waitlist(&body),
            (Method::Post, "/v1/account/email/code") =>
                self.email_code(bearer, &body),
            (Method::Put, "/v1/account/email") => self.set_email(bearer, &body),
            (Method::Delete, "/v1/account/email") =>
                self.remove_email(bearer, &body),
            (Method::Post, "/v1/auth") => self.auth(&body, now),
            (Method::Post, "/v1/recover/start") => self.recover_start(&body),
            (Method::Get, "/v1/account") => self.account(bearer),
            (Method::Get, "/v1/credits") => self.credits_page(
                bearer,
                path.split_once('?').map_or("", |(_, query)| query),
            ),
            (Method::Post, "/v1/plan/checkout") =>
                self.start_payment(bearer, PaymentPurpose::Plan, &body, now),
            (Method::Post, "/v1/topups") =>
                self.start_payment(bearer, PaymentPurpose::TopUp, &body, now),
            (Method::Get, path) if path.starts_with("/v1/payments/") =>
                self.payment(bearer, path),
            (Method::Post, "/v1/plan/portal") => self.portal(bearer),
            (Method::Put, "/v1/plan/renewal") =>
                self.set_renewal(bearer, &body),
            (Method::Put, "/v1/plan/method") =>
                self.set_plan_method(bearer, &body),
            (Method::Post, "/v1/plan/retry") => self.retry_plan(bearer, now),
            (Method::Post, "/v1/card") => self.save_card(bearer, &body, now),
            (Method::Post, "/v1/wallets/lexe/start") =>
                parse::<LexeStartRequest>(&body).and_then(|start| {
                    self.start_flow(bearer, None, start.replaces)
                }),
            (Method::Post, "/v1/wallets/nwc/start") =>
                parse::<NwcStartRequest>(&body).and_then(|start| {
                    self.start_flow(bearer, Some(start.wallet), start.replaces)
                }),
            (Method::Post, "/v1/wallets/nwc") =>
                self.paste_wallet(bearer, &body),
            (Method::Delete, path) if path.starts_with("/v1/wallets/") =>
                self.remove_wallet(bearer, path),
            (Method::Post, path)
                if path.starts_with("/v1/wallet/nwc/flows/") =>
                self.complete_flow(bearer, path, &body),
            (Method::Get, path) if path.starts_with("/v1/wallet/flows/") =>
                self.read_flow(bearer, path),
            (Method::Put, "/v1/account/password") =>
                self.set_password(token.as_deref(), bearer, &body),
            (Method::Put, "/v1/account/recovery") =>
                self.set_recovery(bearer, &body),
            (Method::Post, "/v1/account/delete") =>
                self.account_delete(bearer, &body),
            (Method::Put, path) if path.ends_with("/desktop") =>
                self.put_desktop(bearer, path, &body, now),
            (Method::Put, path) if path.starts_with("/v1/homes/") =>
                self.put_home(bearer, path, &body),
            (Method::Delete, path) if path.starts_with("/v1/homes/") =>
                self.delete_home(bearer, path),
            (Method::Get, "/v1/attach/1") => self.read_hello(bearer, path),
            (Method::Post, "/v1/attach/2") => self.reply_attach(bearer, &body),
            (Method::Get, "/v1/attach/3") => self.read_answer(bearer, path),
            (Method::Post, "/v1/log/append") => self.append(bearer, &body, now),
            (Method::Post, "/v1/log/purge") => self.purge(bearer, &body, now),
            (Method::Get, "/v1/log/read") =>
                self.read_log(bearer, path.split_once('?').unwrap().1),
            (Method::Get, "/v1/models") => bot_account(bearer).map(|_| {
                json!({
                    "models": [
                        { "id": "glm-5.3", "name": "GLM 5.3" },
                        { "id": "kimi-k3", "name": "Kimi K3" },
                    ],
                    "default": "kimi-k3",
                })
            }),
            (Method::Post, path) if path.ends_with("/wake") => {
                let asks = request.url.ends_with("?without_computer=true");
                self.wake(bearer, path, asks)
            }
            (Method::Post, path) if path.ends_with("/wake/timings") =>
                bot_account(bearer).and_then(|_| {
                    let home = path.split('/').nth(3).unwrap();
                    let timings = parse::<WakeTimings>(&body)?;
                    self.wake_timings.push((home.parse().unwrap(), timings));
                    Ok(json!({}))
                }),
            (Method::Post, "/v1/report") =>
                bot_account(bearer).and_then(|_| {
                    self.reports.push(parse::<ReportRequest>(&body)?);
                    Ok(json!({}))
                }),
            (Method::Put, "/v1/feedback") => bot_account(bearer).map(|_| {
                let query = path.split_once('?').map_or("", |(_, q)| q);
                self.feedback.push((query.to_owned(), body.clone()));
                json!({ "id": self.feedback.len() })
            }),
            (Method::Post, "/v1/apple/transactions") =>
                bot_account(bearer).and_then(|_| self.apple_transactions(&body)),
            (Method::Post, "/api/v1/auth") => self.cloud_auth(&body, now),
            (Method::Get, "/api/v1/desktop") => self.desktop(bearer),
            (Method::Get, "/api/v1/service-only") =>
                self.read_service_only(bearer),
            (Method::Post, "/api/v1/service-only/provision/key") =>
                self.service_only_key(&body),
            (Method::Post, "/api/v1/service-only/provision") =>
                self.provision_service_only(&body),
            (Method::Get, "/api/v1/service-only/status") =>
                self.service_only_status(),
            (Method::Post, path)
                if path.ends_with("/attest") && self.old_attest =>
                Err(refused(405, BotErrorKind::Server, "Method Not Allowed")),
            (Method::Get | Method::Post, "/api/v1/keys/attest") => {
                self.key_host_attests += 1;
                attest_nonce(request, &body).map(|nonce| {
                    let key_host = &self.key_host;
                    self.attestation(&key_host.host, &key_host.ak, &nonce)
                })
            }
            (Method::Post, "/api/v1/keys/deposit/key") =>
                self.deposit_key(&body),
            (Method::Post, "/api/v1/keys/deposit") => self.deposit(&body, now),
            (Method::Post, "/api/v1/keys/records") => self.records(&body),
            (Method::Get, "/api/v1/keys/handoffs") => Ok(json!(Handoffs {
                links: self.handoffs.clone(),
            })),
            (Method::Post, path)
                if path.starts_with("/api/v1/relay/")
                    && path.ends_with("/session") =>
                self.agree_session(&body),
            (Method::Get | Method::Post, path) if path.ends_with("/attest") =>
                attest_nonce(request, &body).and_then(|n| self.attest(&n)),
            (Method::Post, path) if path.ends_with("/provision/key") =>
                self.provision_key(&body),
            (Method::Post, path) if path.ends_with("/provision") =>
                self.provision(&body),
            (Method::Get, path) if path.ends_with("/tenant") =>
                self.tenant_status(),
            _ => Err(refused(404, BotErrorKind::NotFound, path)),
        };
        let (status, body) = match answer {
            Ok(value) => (200, serde_json::to_vec(&value).unwrap()),
            Err((status, error)) => {
                if error.kind() == Some(BotErrorKind::Unauthorized) {
                    self.unauthorized.push(path.to_owned());
                }
                (status, serde_json::to_vec(&error).unwrap())
            }
        };
        HttpResponse { status, body }
    }

    /// `PUT` and `GET /v1/blob/{hash}`, whose bodies are bytes: keeps a blob
    /// unless it would pass [`Self::blob_quota`], and gives one back.
    fn blob(
        &mut self,
        method: Method,
        bearer: Option<Bearer>,
        hash: &str,
        body: Vec<u8>,
    ) -> HttpResponse {
        let answer = bot_account(bearer).and_then(|account| {
            let hash = hash.parse::<BlobHash>().map_err(|_| {
                refused(400, BotErrorKind::Rejection, "Not a hash")
            })?;
            let key = (account, hash);
            match method {
                Method::Put => {
                    if sha256::digest(&body).as_array() != hash.as_array() {
                        let kind = BotErrorKind::WrongHash;
                        return Err(refused(400, kind, "Not its hash"));
                    }
                    let kept = self
                        .blobs
                        .iter()
                        .filter(|((of, other), _)| {
                            *of == account && *other != hash
                        })
                        .map(|(_, blob)| blob.len())
                        .sum::<usize>();
                    if self.blob_quota.is_some_and(|q| kept + body.len() > q) {
                        let kind = BotErrorKind::QuotaExceeded;
                        let msg = "The account's blobs would exceed its quota";
                        return Err(refused(413, kind, msg));
                    }
                    self.blobs.insert(key, body);
                    Ok(b"{}".to_vec())
                }
                Method::Get => self.blobs.get(&key).cloned().ok_or_else(|| {
                    refused(404, BotErrorKind::NotFound, "No such blob")
                }),
                Method::Post | Method::Delete =>
                    Err(refused(404, BotErrorKind::NotFound, "No such route")),
            }
        });
        match answer {
            Ok(body) => HttpResponse { status: 200, body },
            Err((status, error)) => HttpResponse {
                status,
                body: serde_json::to_vec(&error).unwrap(),
            },
        }
    }

    /// Deletes `account` at once, as lexe.bot does: its open sockets close,
    /// and its requests, `/auth` and sockets are refused from now on.
    fn delete_account(&mut self, account: AccountNumber) {
        self.deleted_accounts.insert(account);
        for (number, socket) in self.live.iter_mut().chain(&mut self.relays) {
            if *number == account {
                let _ = socket.try_send(deleted_close());
            }
        }
    }

    /// Resets `number`'s account at `at` to the account key `pk`, as a used
    /// link does at lexe.bot: the old key and its tokens are refused from
    /// now on, its open sockets close, and its log starts again, of the next
    /// epoch.
    fn reset_account(
        &mut self,
        number: AccountNumber,
        pk: ed25519::PublicKey,
        at: u64,
    ) {
        let account = self.accounts.get_mut(&number).unwrap();
        let old = std::mem::replace(&mut account.pk, pk);
        account.recovery = None;
        account.sign_in_generation = 0;
        self.reset_keys.push((old, at));
        for bearer in self.tokens.values_mut() {
            if matches!(bearer, Bearer::Bot(of) if *of == number) {
                *bearer = Bearer::Reset(at);
            }
        }
        for (of, socket) in self.live.iter_mut().chain(&mut self.relays) {
            if *of == number {
                let _ = socket.try_send(reset_close(at));
            }
        }
        self.logs.remove(&number);
        let epoch = self.epochs.read + 1;
        self.epochs = Epochs {
            read: epoch,
            live: epoch,
            append: epoch,
        };
    }

    /// The refusal [`Self::refuse_on`] sets, if `url` is under its route.
    fn refusal(&self, url: &str) -> Option<HttpResponse> {
        let (route, status, error) = self.refuse_on.as_ref()?;
        let path = url.split_once("://").unwrap().1;
        let path = &path[path.find('/').unwrap()..];
        path.starts_with(route).then(|| HttpResponse {
            status: *status,
            body: serde_json::to_vec(error).unwrap(),
        })
    }

    /// Closes the socket of `route` that `to_client` reaches with the
    /// refusal of `refuse_sockets`, if set, and notes it.
    fn refuse_socket(
        &mut self,
        route: &'static str,
        to_client: &mut mpsc::Sender<SocketMessage>,
    ) -> bool {
        let Some((kind, msg)) = self.refuse_sockets else {
            return false;
        };
        let at = tokio::time::Instant::now();
        self.refused_sockets.push((route, at));
        let _ = to_client.try_send(close_refused(kind, msg));
        true
    }

    /// Takes lexe.bot down, so that its requests fail as `down` says, its
    /// sockets close and fail to open again.
    fn kill_bot(&mut self, down: Down) {
        self.bot_down = Some(down);
        self.live.clear();
    }

    /// lexe.bot's answer to `url` while it is down, if it is and `url` is
    /// its.
    fn down(
        url: &str,
        down: Option<Down>,
    ) -> Option<Result<HttpResponse, PlatformError>> {
        let down = down.filter(|_| url.starts_with("http://bot.test/"))?;
        Some(match down {
            Down::Unanswered =>
                Err(PlatformError::Network("Connection refused".to_owned())),
            Down::Proxied => Ok(HttpResponse {
                status: 502,
                body: b"<html>502 Bad Gateway</html>".to_vec(),
            }),
        })
    }

    /// `number`'s account, unless it was deleted.
    fn live_account(&self, number: AccountNumber) -> Option<&FakeAccount> {
        let deleted = self.deleted_accounts.contains(&number);
        self.accounts.get(&number).filter(|_| !deleted)
    }

    /// What the account may spend on its cloud computer, in USD
    /// micro-dollars.
    fn spendable(&self) -> i64 {
        self.spendable_micro.unwrap_or(self.balance_micro)
    }

    /// What the account may spend off its cloud computer, in USD
    /// micro-dollars: on the computer, and what is left of the free tier's
    /// day.
    fn other_spendable(&self) -> i64 {
        let free = self.free.as_ref().filter(|free| free.paused.is_none());
        let day_left =
            free.map_or(0, |free| (free.daily_micro - free.used_micro).max(0));
        self.spendable() + day_left
    }

    fn signup(&mut self, body: &[u8], now: u64) -> Answer {
        let signed = parse::<SignedRequest>(body)?;
        let Ok(SignedPayload::Signup(signup)) = signed.verify(now) else {
            return Err(refused(400, BotErrorKind::BadSignedRequest, "signup"));
        };
        // Before the code, whose flow a sign-up that went through spent.
        if self
            .accounts
            .values()
            .any(|account| account.pk == signup.pk)
        {
            let kind = BotErrorKind::AccountExists;
            return Err(refused(409, kind, "The key has an account"));
        }
        self.check_invite(signup.invite.as_ref())?;
        if self.pending_signups > 0 {
            self.pending_signups -= 1;
            let kind = BotErrorKind::SignupPending;
            return Err(refused(409, kind, "Another signup is under way"));
        }
        let email = signup
            .email
            .map(|code| self.redeem(MailPurpose::SignUp, &code))
            .transpose()?;
        if let Some(email) = &email {
            self.untaken(email)?;
        }
        let cloud = signup.cloud.expect("A cloud home");
        let grant = cloud.grant.verify_for(now, &self.cloud_sites());
        let grant = grant.expect("A grant signed for lexe.cloud's site");
        let CloudPayload::SponsorGrant(grant) = grant else {
            panic!("Not a grant");
        };
        assert_eq!(grant.sponsor_pk, sponsor_pk());
        assert_eq!(cloud.grant.user_pk, grant.user_pk);
        self.cloud_user = Some(grant.user_pk);
        let number = AccountNumber::from_rng(&mut SysRng::new());
        self.accounts.insert(
            number,
            FakeAccount {
                pk: signup.pk,
                kdf: signup.kdf,
                auth_hash: signup.auth_secret.sha256(),
                sealed_seed: signup.sealed_seed,
                recovery: Some(signup.recovery),
                email,
                email_refused: false,
                sign_in_generation: 0,
            },
        );
        Ok(json!(SignupResponse { account: number }))
    }

    /// Mails a reset link and a renewal link for the account that signs in
    /// with the address, if any, and answers the same either way.
    fn reset_start(&mut self, body: &[u8]) -> Answer {
        let email = normalized(&parse::<ResetStartRequest>(body)?.email)?;
        if let Some((account, _)) = self.email_account(&email) {
            let purposes =
                [WireLinkPurpose::Reset, WireLinkPurpose::StopRenewal];
            for purpose in purposes {
                self.links.push(FakeLink {
                    token: format!("link-{}", self.links.len()),
                    purpose,
                    account,
                    used: false,
                });
            }
        }
        Ok(json!({}))
    }

    fn look_at_link(&mut self, body: &[u8], now: u64) -> Answer {
        let token = parse::<LinkRequest>(body)?.token;
        let link = self.live_link(&token, None)?;
        let (purpose, account) = (link.purpose, link.account);
        let renewal =
            (purpose == WireLinkPurpose::StopRenewal).then(|| self.renewal());
        Ok(json!(LinkResponse {
            purpose,
            account,
            expires_at: now + 60 * 60,
            renewal,
        }))
    }

    fn stop_renewal(&mut self, body: &[u8]) -> Answer {
        let token = parse::<LinkRequest>(body)?.token;
        let purpose = Some(WireLinkPurpose::StopRenewal);
        self.live_link(&token, purpose)?.used = true;
        if let Some(plan) = &mut self.plan {
            plan.renews = false;
            plan.renews_by = None;
        }
        Ok(json!(self.renewal()))
    }

    /// Gives the reset link's account the new secret, as lexe.bot does:
    /// first the refusals of a sign-up's key, then of the link.
    fn reset(&mut self, body: &[u8], now: u64) -> Answer {
        let signed = parse::<SignedRequest>(body)?;
        let Ok(SignedPayload::Reset(reset)) = signed.verify(now) else {
            return Err(refused(400, BotErrorKind::BadSignedRequest, "reset"));
        };
        if self.accounts.values().any(|account| account.pk == reset.pk) {
            let kind = BotErrorKind::AccountExists;
            return Err(refused(409, kind, "The key has an account"));
        }
        let purpose = Some(WireLinkPurpose::Reset);
        let link = self.live_link(&reset.token, purpose)?;
        link.used = true;
        let number = link.account;

        let account = self.accounts.get_mut(&number).unwrap();
        account.kdf = reset.kdf;
        account.auth_hash = reset.auth_secret.sha256();
        account.sealed_seed = reset.sealed_seed;
        self.reset_account(number, reset.pk, now);
        self.accounts.get_mut(&number).unwrap().recovery = Some(reset.recovery);
        let cloud = reset.cloud.expect("A cloud home");
        let grant = cloud.grant.verify_for(now, &self.cloud_sites());
        let CloudPayload::SponsorGrant(grant) =
            grant.expect("A grant signed for lexe.cloud's site")
        else {
            panic!("Not a grant");
        };
        self.cloud_user = Some(grant.user_pk);
        self.homes
            .retain(|home, _| self.owners.get(home) != Some(&number));
        self.owners.retain(|_, owner| *owner != number);
        Ok(json!(ResetResponse {
            account: number,
            epoch: self.epochs.read,
            reset_at: now,
        }))
    }

    /// Joins the address, as lexe.bot does where a sign-up needs an invite:
    /// once, whatever the address. `SignupOpen` elsewhere.
    fn join_waitlist(&mut self, body: &[u8]) -> Answer {
        if self.invite.is_none() {
            let kind = BotErrorKind::SignupOpen;
            return Err(refused(409, kind, "Sign-up is open"));
        }
        let email = normalized(&parse::<WaitlistJoinRequest>(body)?.email)?;
        if !self.waitlist.iter().any(|(joined, _)| *joined == email) {
            self.waitlist.push((email, false));
        }
        Ok(json!({}))
    }

    fn confirm_waitlist(&mut self, body: &[u8]) -> Answer {
        let token = parse::<LinkRequest>(body)?.token;
        let email = token.strip_prefix("confirm:");
        let joined = self
            .waitlist
            .iter_mut()
            .find(|(joined, _)| Some(joined.as_str()) == email)
            .ok_or_else(link_gone)?;
        joined.1 = true;
        Ok(json!({}))
    }

    fn leave_waitlist(&mut self, body: &[u8]) -> Answer {
        let token = parse::<LinkRequest>(body)?.token;
        let email = token.strip_prefix("leave:");
        let joins = self.waitlist.len();
        self.waitlist
            .retain(|(joined, _)| Some(joined.as_str()) != email);
        match self.waitlist.len() < joins {
            true => Ok(json!({})),
            false => Err(link_gone()),
        }
    }

    /// The link of `token`, for `purpose` if set, unless it was used; else
    /// `LinkGone`.
    fn live_link(
        &mut self,
        token: &str,
        purpose: Option<WireLinkPurpose>,
    ) -> Result<&mut FakeLink, (u16, ErrorResponse)> {
        let live = self.links.iter_mut().find(|link| {
            link.token == token
                && !link.used
                && purpose.is_none_or(|purpose| link.purpose == purpose)
        });
        live.ok_or_else(link_gone)
    }

    /// The plan's renewal, as a link's page shows it.
    fn renewal(&self) -> Renewal {
        Renewal {
            renews: self.plan.as_ref().is_some_and(|plan| plan.renews),
            paid_until: self.plan.as_ref().map(|plan| plan.paid_until),
        }
    }

    fn login_start(&mut self, body: &[u8]) -> Answer {
        if let Some(kdf) = self.unlanded_kdf.take() {
            return Ok(json!(LoginStartResponse { kdf }));
        }
        let account = match parse::<LoginStartRequest>(body)? {
            LoginStartRequest::Account(number) => self.live_account(number),
            LoginStartRequest::Email(email) => {
                let email = normalized(&email)?;
                self.email_account(&email).map(|(_, account)| account)
            }
        };
        let kdf = account
            .map(|a| a.kdf.clone())
            .unwrap_or_else(|| KdfParams::from_rng(&mut SysRng::new()));
        Ok(json!(LoginStartResponse { kdf }))
    }

    fn login_finish(&mut self, body: &[u8]) -> Answer {
        let account = match parse::<LoginFinishRequest>(body)? {
            LoginFinishRequest::Account {
                account,
                auth_secret,
            } => self
                .live_account(account)
                .filter(|a| a.auth_hash == auth_secret.sha256()),
            LoginFinishRequest::Email {
                email,
                auth_secret,
                code,
            } => {
                let (number, _) = self.login(&email, &auth_secret)?;
                self.redeem(MailPurpose::SignIn(number), &code)?;
                self.accounts.get(&number)
            }
        };
        let account = account
            .ok_or_else(|| refused(401, BotErrorKind::BadLogin, "Bad login"))?;
        Ok(self.generation_said(json!(LoginFinishResponse {
            sealed_seed: account.sealed_seed.clone(),
            sign_in_generation: account.sign_in_generation,
        })))
    }

    /// `answer`, without its sign-in generation where [`Self::old_server`].
    fn generation_said(&self, mut answer: Value) -> Value {
        if self.old_server {
            answer.as_object_mut().unwrap().remove("sign_in_generation");
        }
        answer
    }

    /// Mails a sign-up code, once the invite passes.
    fn signup_code(&mut self, body: &[u8]) -> Answer {
        let request = parse::<SignupCodeRequest>(body)?;
        self.check_invite(request.invite.as_ref())?;
        let email = normalized(&request.email)?;
        let taken = self.email_account(&email).is_some();
        let mut mailed =
            self.mail(MailPurpose::SignUp, email, taken, request.flow)?;
        mailed["invite_months"] = json!(self.invite_months);
        Ok(mailed)
    }

    /// Mails a sign-in code, once the password is the account's.
    fn login_code(&mut self, body: &[u8]) -> Answer {
        let request = parse::<LoginCodeRequest>(body)?;
        let (number, email) =
            self.login(&request.email, &request.auth_secret)?;
        self.mail(MailPurpose::SignIn(number), email, false, request.flow)
    }

    fn email_code(&mut self, bearer: Option<Bearer>, body: &[u8]) -> Answer {
        let number = bot_account(bearer)?;
        let request = parse::<EmailRequest>(body)?;
        let email = normalized(&request.email)?;
        if self.accounts[&number].email.as_ref() == Some(&email) {
            let kind = BotErrorKind::Rejection;
            return Err(refused(400, kind, "That's your email already"));
        }
        let taken = self.email_account(&email).is_some();
        self.mail(MailPurpose::SetEmail(number), email, taken, request.flow)
    }

    fn set_email(&mut self, bearer: Option<Bearer>, body: &[u8]) -> Answer {
        let number = bot_account(bearer)?;
        let request = parse::<SetEmailRequest>(body)?;
        self.prove_password(number, &request.auth_secret)?;
        let purpose = MailPurpose::SetEmail(number);
        let email = self.redeem(purpose, &request.code)?;
        self.untaken(&email)?;
        let account = self.accounts.get_mut(&number).unwrap();
        account.email = Some(email);
        account.email_refused = false;
        Ok(json!({}))
    }

    fn remove_email(&mut self, bearer: Option<Bearer>, body: &[u8]) -> Answer {
        let number = bot_account(bearer)?;
        let request = parse::<RemoveEmailRequest>(body)?;
        self.prove_password(number, &request.auth_secret)?;
        let account = self.accounts.get_mut(&number).unwrap();
        account.email = None;
        account.email_refused = false;
        Ok(json!({}))
    }

    /// The live account that signs in with `email`, and its number.
    fn email_account(
        &self,
        email: &str,
    ) -> Option<(AccountNumber, &FakeAccount)> {
        let email = email.trim().to_lowercase();
        let (number, _) = self
            .accounts
            .iter()
            .find(|(_, account)| account.email.as_ref() == Some(&email))?;
        Some((*number, self.live_account(*number)?))
    }

    /// `InviteRequired` unless `invite` is the one asked for, if any.
    fn check_invite(
        &self,
        invite: Option<&String>,
    ) -> Result<(), (u16, ErrorResponse)> {
        match self.invite.is_some() && invite != self.invite.as_ref() {
            true => {
                let kind = BotErrorKind::InviteRequired;
                Err(refused(403, kind, "An invite is required"))
            }
            false => Ok(()),
        }
    }

    /// The account that signs in with `email` under `auth_secret`, and its
    /// address. `BadLogin` otherwise, an unknown address included.
    fn login(
        &self,
        email: &str,
        auth_secret: &AuthSecret,
    ) -> Result<(AccountNumber, String), (u16, ErrorResponse)> {
        let (number, account) = self
            .email_account(email)
            .filter(|(_, a)| a.auth_hash == auth_secret.sha256())
            .ok_or_else(|| refused(401, BotErrorKind::BadLogin, "Bad login"))?;
        Ok((number, account.email.clone().unwrap()))
    }

    /// `BadLogin` unless `auth_secret` proves the password of `number`'s
    /// account.
    fn prove_password(
        &self,
        number: AccountNumber,
        auth_secret: &AuthSecret,
    ) -> Result<(), (u16, ErrorResponse)> {
        match self.accounts[&number].auth_hash == auth_secret.sha256() {
            true => Ok(()),
            false => Err(refused(401, BotErrorKind::BadLogin, "Bad login")),
        }
    }

    /// Mails a code for `purpose` to `email`, or where it is `taken` a
    /// notice in its place: in `flow`, if it is live and for the same
    /// purpose and address, else in a new one. Its flow either way.
    /// `RateLimited` while `mail_limited`.
    fn mail(
        &mut self,
        purpose: MailPurpose,
        email: String,
        taken: bool,
        flow: Option<String>,
    ) -> Answer {
        if self.mail_limited {
            let kind = BotErrorKind::RateLimited;
            return Err(refused(429, kind, "Too many codes were sent"));
        }
        let code = (!taken).then(|| {
            let [a, b] = SysRng::new().gen_bytes::<2>().map(u32::from);
            format!("{:04}-{:04}", a * 39 % 10_000, b * 41 % 10_000)
        });
        // As on staging, the mail to example.com's addresses is kept.
        let mail_kept = email.to_lowercase().ends_with("@example.com");
        self.mailbox.push((email.clone(), code.clone()));
        let live = flow.filter(|flow| {
            self.mail_flows.get(flow).is_some_and(|flow| {
                flow.purpose == purpose && flow.email == email && flow.tries > 0
            })
        });
        let flow = live.unwrap_or_else(|| {
            let flow = lexe_hex::hex::encode(&SysRng::new().gen_bytes::<16>());
            let mail_flow = MailFlow {
                purpose,
                email,
                codes: Vec::new(),
                tries: 5,
            };
            self.mail_flows.insert(flow.clone(), mail_flow);
            flow
        });
        // As lexe.bot's, a flow holds its newest three codes.
        let codes = &mut self.mail_flows.get_mut(&flow).unwrap().codes;
        codes.extend(code);
        if codes.len() > 3 {
            codes.remove(0);
        }
        Ok(json!(FlowResponse { flow, mail_kept }))
    }

    /// The address of the flow that `mailed` redeems for `purpose`, ignoring
    /// case, `-` and whitespace. `BadCode` otherwise, and a wrong code costs
    /// one of the flow's tries.
    fn redeem(
        &mut self,
        purpose: MailPurpose,
        mailed: &MailedCode,
    ) -> Result<String, (u16, ErrorResponse)> {
        let bad = || refused(403, BotErrorKind::BadCode, "Wrong code");
        let flow = self.mail_flows.get_mut(&mailed.flow);
        let flow = flow
            .filter(|flow| flow.purpose == purpose && flow.tries > 0)
            .ok_or_else(bad)?;
        let bare = |code: &str| {
            let code = code.chars().filter(|c| *c != '-' && !c.is_whitespace());
            code.collect::<String>().to_lowercase()
        };
        if !flow
            .codes
            .iter()
            .any(|code| bare(code) == bare(&mailed.code))
        {
            flow.tries -= 1;
            return Err(bad());
        }
        flow.tries = 0;
        Ok(flow.email.clone())
    }

    /// `EmailTaken` if another account signs in with `email` now.
    fn untaken(&self, email: &str) -> Result<(), (u16, ErrorResponse)> {
        match self
            .accounts
            .values()
            .any(|a| a.email.as_deref() == Some(email))
        {
            true => Err(refused(409, BotErrorKind::EmailTaken, "Taken")),
            false => Ok(()),
        }
    }

    /// The last code mailed to `email`.
    fn code_for(&self, email: &str) -> String {
        let mail = self.mailbox.iter().rev().find(|(to, _)| to == email);
        mail.and_then(|(_, code)| code.clone()).expect("A code")
    }

    /// Ends every flow, as 10 minutes do.
    fn expire_codes(&mut self) {
        for flow in self.mail_flows.values_mut() {
            flow.tries = 0;
        }
    }

    /// Gives `email` to another account, as one that signs up with it
    /// does.
    fn take_email(&mut self, email: &str) {
        let key = ed25519::KeyPair::from_seed(&SysRng::new().gen_bytes());
        let account = FakeAccount {
            pk: *key.public_key(),
            kdf: KdfParams::from_rng(&mut SysRng::new()),
            auth_hash: [0; 32],
            sealed_seed: SealedSeed(Vec::new()),
            recovery: None,
            email: Some(email.to_owned()),
            email_refused: false,
            sign_in_generation: 0,
        };
        let number = AccountNumber::from_rng(&mut SysRng::new());
        self.accounts.insert(number, account);
    }

    /// The seed sealed under the recovery code whose id the request
    /// names, if a live account has it.
    fn recover_start(&self, body: &[u8]) -> Answer {
        let hash = parse::<RecoverStartRequest>(body)?.recovery_id.sha256();
        let sealed_seed = self
            .accounts
            .iter()
            .filter(|(number, _)| !self.deleted_accounts.contains(number))
            .filter_map(|(_, account)| account.recovery.as_ref())
            .find(|pair| pair.recovery_id.sha256() == hash)
            .map(|pair| pair.sealed_seed.clone())
            .ok_or_else(|| {
                let message = "No account has this recovery code";
                refused(404, BotErrorKind::NotFound, message)
            })?;
        Ok(json!(RecoverStartResponse { sealed_seed }))
    }

    fn auth(&mut self, body: &[u8], now: u64) -> Answer {
        let signed = parse::<SignedRequest>(body)?;
        let Ok(SignedPayload::Auth(auth)) = signed.verify(now) else {
            return Err(refused(400, BotErrorKind::BadSignedRequest, "auth"));
        };
        if let Some((_, at)) =
            self.reset_keys.iter().find(|(pk, _)| *pk == auth.pk)
        {
            return Err(account_reset(*at));
        }
        let number = self
            .accounts
            .iter()
            .find(|(_, account)| account.pk == auth.pk)
            .map(|(number, _)| *number)
            .ok_or_else(|| {
                refused(404, BotErrorKind::NotFound, "No account")
            })?;
        if self.deleted_accounts.contains(&number) {
            return Err(account_gone());
        }
        // A mint notes the person's sign-in, which ends the free tier's
        // pause for want of one, as lexe.bot's does.
        let paused =
            |free: &&mut FreeStatus| free.paused == Some(FreePause::SignIn);
        let ends = !self.sign_in_pause_stays;
        if let Some(free) = self.free.as_mut().filter(paused).filter(|_| ends) {
            free.paused = None;
        }
        let token = lexe_hex::hex::encode(&SysRng::new().gen_bytes::<16>());
        self.tokens.insert(token.clone(), Bearer::Bot(number));
        let sign_in_generation = self.accounts[&number].sign_in_generation;
        Ok(self.generation_said(json!(AuthResponse {
            token,
            expires_at: now + 600,
            sign_in_generation,
        })))
    }

    fn end_token(&mut self, token: Option<String>) -> Answer {
        let Some(token) = token else {
            return Err(refused(401, BotErrorKind::Unauthorized, "No token"));
        };
        self.tokens.remove(&token);
        self.ended_tokens.push(token);
        Ok(json!({}))
    }

    fn account(&mut self, bearer: Option<Bearer>) -> Answer {
        let account = bot_account(bearer)?;
        if self.refuse_account_reads > 0 {
            self.refuse_account_reads -= 1;
            return Err(refused(503, BotErrorKind::AtCapacity, "Down"));
        }
        self.homes_reads += 1;
        let owner = |home| self.owners.get(home).is_none_or(|a| *a == account);
        let homes = self.homes.iter().filter(|(home, _)| owner(home));
        let homes = homes.map(|(home, put)| HomeStatus {
            home: *home,
            kind: put.kind,
            name: put.name.clone(),
            connected: self.lexebots.contains_key(home),
            desktop: None,
            without_computer: self
                .lists_without_computer
                .filter(|_| put.kind == HomeKind::Cloud)
                .map(Into::into),
            next_wake: None,
            alarm: self.alarm.clone(),
            deleted: self
                .deleted
                .clone()
                .filter(|_| put.kind == HomeKind::Cloud),
            has_key: self.home_keys.contains_key(home),
        });
        let found = &self.accounts[&account];
        Ok(json!(BotAccount {
            account,
            email: found.email.clone(),
            email_refused: found.email_refused,
            no_recovery_code: found.recovery.is_none(),
            balance_micro: self.balance_micro,
            spendable_micro: self.spendable(),
            plan: self.plan.clone(),
            free: self.free.clone(),
            offer: OFFER.clone(),
            homes: homes.collect(),
            wallet: self.wallet.clone(),
            methods: self.methods.clone(),
            connect: vec![WireProvider::Google, WireProvider::Microsoft],
        }))
    }

    /// Answers the iPhone app's purchases each by its text up to a `:`, an
    /// outcome's name, adding 1,000 credits for each `credited`.
    fn apple_transactions(&mut self, body: &[u8]) -> Answer {
        let request = parse::<AppleTransactionsRequest>(body)?;
        let mut outcomes = request
            .transactions
            .iter()
            .map(|jws| {
                let name = jws.split(':').next().unwrap_or_default();
                serde_json::from_value::<WireAppleOutcome>(json!(name)).unwrap()
            })
            .collect::<Vec<_>>();
        for outcome in &outcomes {
            if *outcome == WireAppleOutcome::Credited {
                self.balance_micro += 1_000_000;
            }
        }
        if self.apple_short {
            outcomes.pop();
        }
        self.apple_calls.push(request.transactions);
        Ok(json!(AppleTransactionsResponse { outcomes }))
    }

    /// Changes the password of the account of `token`, once the request
    /// proves the current one or the recovery code, as lexe.bot does: the
    /// change is counted, every other token of the account ends, and the
    /// devices' sockets close.
    fn set_password(
        &mut self,
        token: Option<&str>,
        bearer: Option<Bearer>,
        body: &[u8],
    ) -> Answer {
        let number = bot_account(bearer)?;
        let request = parse::<SetPasswordRequest>(body)?;
        if self.old_server {
            // It took the new password alone, and ended nothing.
            let account = self.accounts.get_mut(&number).unwrap();
            account.kdf = request.kdf;
            account.auth_hash = request.auth_secret.sha256();
            account.sealed_seed = request.sealed_seed;
            return Ok(json!({}));
        }
        match &request.proof {
            PasswordProof::AuthSecret(auth_secret) =>
                self.prove_password(number, auth_secret)?,
            PasswordProof::RecoveryId(recovery_id) => {
                let hash = recovery_id.sha256();
                let recovery = self.accounts[&number].recovery.as_ref();
                if recovery.is_none_or(|pair| pair.recovery_id.sha256() != hash)
                {
                    return Err(refused(401, BotErrorKind::BadLogin, "Bad"));
                }
            }
        }
        let account = self.accounts.get_mut(&number).unwrap();
        account.kdf = request.kdf;
        account.auth_hash = request.auth_secret.sha256();
        account.sealed_seed = request.sealed_seed;
        account.sign_in_generation += 1;
        let sign_in_generation = account.sign_in_generation;
        self.tokens.retain(|kept, bearer| {
            Some(kept.as_str()) == token
                || !matches!(bearer, Bearer::Bot(of) if *of == number)
        });
        for (of, socket) in self.live.iter_mut().chain(&mut self.relays) {
            if *of == number {
                let _ = socket.try_send(ended_close());
            }
        }
        Ok(
            self.generation_said(json!(PasswordResponse {
                sign_in_generation
            })),
        )
    }

    /// Deletes the account, unless the password is another's, or while a
    /// charge of the wallet is in flight, which the refusal names.
    fn account_delete(
        &mut self,
        bearer: Option<Bearer>,
        body: &[u8],
    ) -> Answer {
        let number = bot_account(bearer)?;
        let request = parse::<DeleteAccountRequest>(body)?;
        self.prove_password(number, &request.auth_secret)?;
        if let Some(charge) = self.charging() {
            return Err(payment_pending(charge));
        }
        self.delete_account(number);
        Ok(json!({}))
    }

    /// Replaces the account's recovery code, unless the password is
    /// another's, or another account has the code.
    fn set_recovery(&mut self, bearer: Option<Bearer>, body: &[u8]) -> Answer {
        let number = bot_account(bearer)?;
        let request = parse::<SetRecoveryRequest>(body)?;
        self.prove_password(number, &request.auth_secret)?;
        let hash = request.recovery.recovery_id.sha256();
        let taken = self
            .accounts
            .iter()
            .filter(|(other, _)| **other != number)
            .filter_map(|(_, account)| account.recovery.as_ref())
            .any(|pair| pair.recovery_id.sha256() == hash);
        if taken {
            let message = "Another account has this recovery code";
            return Err(refused(400, BotErrorKind::Rejection, message));
        }
        let account = self.accounts.get_mut(&number).unwrap();
        account.recovery = Some(request.recovery);
        Ok(json!({}))
    }

    fn put_home(
        &mut self,
        bearer: Option<Bearer>,
        path: &str,
        body: &[u8],
    ) -> Answer {
        let account = bot_account(bearer)?;
        let home = path.trim_start_matches("/v1/homes/").parse().unwrap();
        let request = parse::<PutHomeRequest>(body)?;
        if request.pk.is_some() {
            let now = tokio::time::Instant::now();
            self.key_puts.push((home, request.clone(), now));
            if !self.refuse_key_puts.is_empty() {
                return Err(self.refuse_key_puts.remove(0));
            }
        }
        if let (Some(pk), false) = (request.pk, request.new) {
            return self.put_key(account, home, pk);
        }
        if request.new && self.homes.contains_key(&home) {
            let error = "The account has a home of this id";
            return Err(refused(409, BotErrorKind::Conflict, error));
        }
        if let Some(pk) = request.pk {
            self.keep_key(home, request.kind, pk)?;
        }
        self.owners.insert(home, account);
        let status = HomeStatus {
            home,
            kind: request.kind,
            name: request.name.clone(),
            connected: false,
            desktop: None,
            without_computer: None,
            next_wake: None,
            alarm: None,
            deleted: None,
            has_key: self.home_keys.contains_key(&home),
        };
        self.homes.insert(home, request);
        Ok(json!(status))
    }

    /// Keeps `pk` alone as the key of machine home `home`, as lexe.bot does
    /// for a request with a key that isn't `new`: the name stays, and for a
    /// machine home the account lacks, it answers 404 and adds nothing.
    fn put_key(
        &mut self,
        account: AccountNumber,
        home: HomeId,
        pk: ed25519::PublicKey,
    ) -> Answer {
        let owned = self.owners.get(&home).is_none_or(|a| *a == account);
        let found = self
            .homes
            .get(&home)
            .filter(|put| owned && put.kind == HomeKind::Machine);
        let Some(put) = found.cloned() else {
            let error = "The account has no such home";
            return Err(refused(404, BotErrorKind::NotFound, error));
        };
        self.keep_key(home, put.kind, pk)?;
        Ok(json!(HomeStatus {
            home,
            kind: put.kind,
            name: put.name,
            connected: self.lexebots.contains_key(&home),
            desktop: None,
            without_computer: None,
            next_wake: None,
            alarm: None,
            deleted: None,
            has_key: true,
        }))
    }

    /// Keeps `pk` as the key of machine home `home`, as lexe.bot does: the
    /// same key again changes nothing, and a home's key never changes, nor
    /// is one key two homes'.
    fn keep_key(
        &mut self,
        home: HomeId,
        kind: HomeKind,
        pk: ed25519::PublicKey,
    ) -> Result<(), (u16, ErrorResponse)> {
        if kind != HomeKind::Machine {
            let error = "Only a machine home has a key of its own";
            return Err(refused(400, BotErrorKind::Rejection, error));
        }
        let another = |(other, key): (&HomeId, &ed25519::PublicKey)| {
            (*other == home) != (*key == pk)
        };
        if self.home_keys.iter().any(another) {
            let error = "The home has another key, or the key another home";
            return Err(refused(409, BotErrorKind::Conflict, error));
        }
        self.home_keys.insert(home, pk);
        Ok(())
    }

    /// Forgets a machine home, as the backend does: the cloud home stays.
    fn delete_home(&mut self, bearer: Option<Bearer>, path: &str) -> Answer {
        bot_account(bearer)?;
        let home = path.trim_start_matches("/v1/homes/").parse().unwrap();
        if self
            .homes
            .get(&home)
            .is_some_and(|h| h.kind == HomeKind::Cloud)
        {
            let error = "Only a machine home can be deleted";
            return Err(refused(400, BotErrorKind::Rejection, error));
        }
        if !self.keeps_deleted_homes {
            self.homes.remove(&home);
            self.home_keys.remove(&home);
        }
        self.deleted_homes.push(home);
        Ok(json!({}))
    }

    /// The first message of the flow that `path`'s query names. 404 for a
    /// flow it doesn't know, as for one ended.
    fn read_hello(&self, bearer: Option<Bearer>, path: &str) -> Answer {
        bot_account(bearer)?;
        let flow = path.split_once("?flow=").map_or("", |(_, flow)| flow);
        let Some(message) = self.hellos.get(flow).cloned() else {
            return Err(refused(404, BotErrorKind::NotFound, "No such flow"));
        };
        let message = Some(message);
        Ok(json!(AttachRead { message }))
    }

    /// Takes the device's reply to a flow's computer, which answers yes.
    /// 404 for a flow without a computer, or one replied to already; 400
    /// for a reply without the home's keys.
    fn reply_attach(&mut self, bearer: Option<Bearer>, body: &[u8]) -> Answer {
        bot_account(bearer)?;
        let AttachWrite { flow, message } = parse(body)?;
        let flow = lexe_hex::hex::encode(flow.as_bytes());
        let Some(machine) = self.machines.remove(&flow) else {
            return Err(refused(404, BotErrorKind::NotFound, "No such flow"));
        };
        let (reply, answering) = machine.read_reply(&message).unwrap();
        let Some(keys) = reply.keys else {
            let msg = "Not the reply this computer takes";
            return Err(refused(400, BotErrorKind::Rejection, msg));
        };
        self.sent_keys.insert(flow.clone(), keys);
        self.answers.insert(flow, answering.answer(true));
        Ok(json!({}))
    }

    /// The computer's answer to the flow that `path`'s query names.
    fn read_answer(&self, bearer: Option<Bearer>, path: &str) -> Answer {
        bot_account(bearer)?;
        let flow = path.split_once("?flow=").map_or("", |(_, flow)| flow);
        let Some(message) = self.answers.get(flow).cloned() else {
            return Err(refused(404, BotErrorKind::NotFound, "No such flow"));
        };
        let message = Some(message);
        Ok(json!(AttachRead { message }))
    }

    fn append(
        &mut self,
        bearer: Option<Bearer>,
        body: &[u8],
        now: u64,
    ) -> Answer {
        let account = bot_account(bearer)?;
        if self.refuse_appends {
            return Err(refused(503, BotErrorKind::AtCapacity, "Down"));
        }
        let AppendRequest { epoch, mut records } = parse(body)?;
        if epoch != self.epochs.append {
            let error = "The log is of another epoch";
            return Err(refused(409, BotErrorKind::WrongEpoch, error));
        }
        if self.reverse_appends {
            records.reverse();
        }
        let first_seq = self.push(account, records, now);
        Ok(json!(AppendResponse { first_seq }))
    }

    /// Purges records of the log in place, as the server does: their husks
    /// take their places, the purge is appended, and the blobs go.
    fn purge(
        &mut self,
        bearer: Option<Bearer>,
        body: &[u8],
        now: u64,
    ) -> Answer {
        let account = bot_account(bearer)?;
        if !self.erases {
            return Err(refused(404, BotErrorKind::NotEnabled, "Not erasing"));
        }
        let PurgeRequest {
            epoch,
            after,
            purge,
            husks,
            blobs,
        } = parse(body)?;
        let long = husks.len() > PurgeRequest::MAX_HUSKS
            || blobs.len() > PurgeRequest::MAX_BLOBS
            || husks
                .iter()
                .any(|husk| husk.data.0.len() > PurgeRequest::MAX_HUSK_LEN);
        if long {
            return Err(refused(413, BotErrorKind::TooLong, "Too long"));
        }
        let mut seqs = BTreeSet::new();
        let mut named = |seq| (1..=after).contains(&seq) && seqs.insert(seq);
        if !husks.iter().all(|husk| named(husk.seq)) {
            return Err(refused(400, BotErrorKind::Rejection, "Bad husks"));
        }
        if epoch != self.epochs.append {
            let error = "The log is of another epoch";
            return Err(refused(409, BotErrorKind::WrongEpoch, error));
        }
        let log = self.logs.entry(account).or_default();
        if after != log.len() as u64 {
            return Err(refused(409, BotErrorKind::LogMoved, "The log moved"));
        }
        let purged = self.purged.entry(account).or_default();
        if !purged.is_disjoint(&seqs) {
            let error = "Replaced already";
            return Err(refused(400, BotErrorKind::Rejection, error));
        }
        for husk in husks {
            log[husk.seq as usize - 1].data = husk.data;
        }
        purged.append(&mut seqs);
        for blob in blobs {
            self.blobs.remove(&(account, blob));
        }
        let seq = self.push(account, vec![purge], now);
        Ok(json!(PurgeResponse { seq }))
    }

    /// Lands, late, the purges that [`Self::delay_purge`] kept.
    fn land_delayed(&mut self, now: u64) {
        for request in std::mem::take(&mut self.delayed) {
            self.handle(&request, now);
        }
    }

    /// Appends `records` to `account`'s log, and sends them to its live
    /// sockets.
    fn push(
        &mut self,
        account: AccountNumber,
        records: Vec<SealedRecord>,
        now: u64,
    ) -> u64 {
        let log = self.logs.entry(account).or_default();
        let first_seq = log.len() as u64 + 1;
        for data in records {
            let seq = log.len() as u64 + 1;
            let entry = LogEntry { seq, at: now, data };
            let json = serde_json::to_string(&entry).unwrap();
            self.live.retain_mut(|(to, live)| {
                *to != account
                    || self.mute_live
                    || live.try_send(SocketMessage::Text(json.clone())).is_ok()
            });
            log.push(entry);
        }
        first_seq
    }

    /// A page of the credit history, after `before`, which this server
    /// writes with characters a URL escapes. A later page's balance is off
    /// by one, as one older than the first's would be.
    fn credits_page(&mut self, bearer: Option<Bearer>, query: &str) -> Answer {
        bot_account(bearer)?;
        let param = |name: &str| {
            let mut params = query.split('&');
            params.find_map(|p| p.strip_prefix(name)?.strip_prefix('='))
        };
        let limit = param("limit").unwrap().parse::<usize>().unwrap();
        let start = param("before").map_or(0, |before| {
            let before = percent_decoded(before);
            let start = before.strip_prefix("after ").unwrap();
            start.strip_suffix(" /?&=").unwrap().parse().unwrap()
        });
        let len = self.credit_history.len();
        let end = (start + limit).min(len);
        let balance_micro = self.balance_micro + i64::from(start > 0);
        Ok(json!(CreditsResponse {
            balance_micro,
            spendable_micro: self.spendable(),
            plan: self.plan.clone(),
            free: self.free.clone(),
            offer: OFFER.clone(),
            wallet: self.wallet.clone(),
            methods: self.methods.clone(),
            entries: self.credit_history[start..end].to_vec(),
            next: (end < len).then(|| format!("after {end} /?&=")),
        }))
    }

    /// Starts a payment, as the server does: a top-up of the request's
    /// cents, or the plan's month. A card's has its checkout page, an
    /// invoice its invoice, and the wallet is charged, answering as
    /// [`Servers::charge_answer`] says. A top-up asked again by its key
    /// answers with the payment made for it.
    fn start_payment(
        &mut self,
        bearer: Option<Bearer>,
        purpose: PaymentPurpose,
        body: &[u8],
        now: u64,
    ) -> Answer {
        let account = bot_account(bearer)?;
        let (method, cents, key, wallet) = match purpose {
            PaymentPurpose::TopUp => {
                let top_up = parse::<TopUpRequest>(body)?;
                let key = top_up.idempotency_key;
                (top_up.method, top_up.cents, key, top_up.wallet)
            }
            _ => {
                let plan = parse::<PlanCheckoutRequest>(body)?;
                let card = plan.method == WirePayMethod::Card;
                if card && self.card_subscription {
                    let error = "A card subscription renews the plan";
                    let kind = BotErrorKind::CardSubscription;
                    return Err(refused(409, kind, error));
                }
                (plan.method, OFFER.plan_cents, None, plan.wallet)
            }
        };
        // The wallet it charges: the one named, else the one a request
        // naming none means.
        let wallet = match (method, wallet) {
            (WirePayMethod::Wallet, Some(id)) => {
                let wallets = self.methods.wallets.iter();
                let mut named = wallets.filter(|wallet| wallet.id == id);
                let gone = || refused(404, BotErrorKind::NotFound, "No wallet");
                Some(named.next().ok_or_else(gone)?.clone())
            }
            (WirePayMethod::Wallet, None) => self.wallet.clone(),
            _ => None,
        };
        let key = key.map(|key| (account, key));
        if let Some(id) = key.as_ref().and_then(|key| self.top_up_keys.get(key))
        {
            return Ok(json!(self.payments[*id as usize - 1]));
        }
        if let Some(answer) = self.in_flight(purpose, method) {
            return answer;
        }
        if method == WirePayMethod::Invoice
            && let Some(answer) = self.unpaid_invoices(cents, now)
        {
            return answer;
        }

        let id = self.payments.len() as i64 + 1;
        let card = method == WirePayMethod::Card;
        let invoice = method == WirePayMethod::Invoice;
        let state = match method {
            WirePayMethod::Wallet =>
                self.charge_answer.unwrap_or(WireState::Paid),
            _ => WireState::Pending,
        };
        let failed = state == WireState::Failed;
        self.payments.push(Payment {
            id,
            purpose,
            method,
            state,
            periods: u32::from(purpose == PaymentPurpose::Plan),
            cents,
            sats: (!card).then(|| cents.unsigned_abs() * 10),
            checkout_url: card
                .then(|| format!("https://checkout.invalid/pay/{id}")),
            invoice: invoice.then(|| format!("lnbc1test{id}")),
            expires_at: match method {
                WirePayMethod::Card =>
                    Some(now + self.page_secs.unwrap_or(60 * 60)),
                WirePayMethod::Invoice =>
                    Some(now + self.invoice_secs.unwrap_or(10 * 60)),
                _ => None,
            },
            period: None,
            failure: failed.then(|| "The wallet has too little".to_owned()),
            wallet: wallet.map(|wallet| wallet.name),
        });
        self.charges += u32::from(method == WirePayMethod::Wallet);
        if let Some(key) = key {
            self.top_up_keys.insert(key, id);
        }
        if state == WireState::Paid {
            self.charge_paid(id, now);
        }
        Ok(json!(self.payments[id as usize - 1]))
    }

    /// The answer to a payment by `method` for `purpose` while the
    /// wallet's charge is in flight, as the server gives it: one for the
    /// plan answers a checkout by wallet, and refuses one by card; and any
    /// refuses another by wallet. Each refusal names it.
    fn in_flight(
        &self,
        purpose: PaymentPurpose,
        method: WirePayMethod,
    ) -> Option<Answer> {
        let pending = self.charging()?;
        let plans = purpose == PaymentPurpose::Plan
            && pending.purpose == PaymentPurpose::Plan;
        let by_wallet = method == WirePayMethod::Wallet;
        if by_wallet && plans {
            return Some(Ok(json!(pending)));
        }
        if !by_wallet && !plans {
            return None;
        }
        Some(Err(payment_pending(pending)))
    }

    /// The wallet's charge in flight, if any.
    fn charging(&self) -> Option<&Payment> {
        self.payments.iter().find(|payment| {
            payment.method == WirePayMethod::Wallet
                && payment.state == WireState::Pending
        })
    }

    /// The answer to a top-up of `cents` by invoice at `now` while invoices
    /// are unpaid, as the server gives it: one for as much with 2 minutes
    /// left, given again, or a refusal with 3.
    fn unpaid_invoices(&self, cents: i64, now: u64) -> Option<Answer> {
        let unpaid = self.payments.iter().filter(|payment| {
            payment.method == WirePayMethod::Invoice
                && payment.state == WireState::Pending
                && payment.expires_at.is_some_and(|at| at > now)
        });
        let unpaid = unpaid.collect::<Vec<_>>();
        let same = unpaid.iter().find(|payment| {
            payment.cents == cents
                && payment.expires_at.is_some_and(|at| at >= now + 2 * 60)
        });
        if let Some(same) = same {
            return Some(Ok(json!(same)));
        }
        let kind = BotErrorKind::InvoicesUnpaid;
        let error = "Three invoices are unpaid: pay one, or wait for it to \
                     expire";
        (unpaid.len() >= 3).then(|| Err(refused(409, kind, error)))
    }

    /// Gives what charge `id`, paid at `now`, bought: the plan's month, which
    /// the wallet then renews, or its credit.
    fn charge_paid(&mut self, id: i64, now: u64) {
        let payment = &mut self.payments[id as usize - 1];
        if payment.purpose == PaymentPurpose::TopUp {
            self.balance_micro += payment.cents * credit::CENT_MICRO;
            return;
        }
        let period = Period {
            from: now,
            to: now + 30 * 24 * 60 * 60,
        };
        payment.period = Some(period);
        self.plan = Some(PlanStatus {
            paid_until: period.to,
            renews: true,
            renews_by: Some(WirePayMethod::Wallet),
            method: WirePayMethod::Wallet,
            card_saved: false,
            ..active_plan(false)
        });
    }

    fn payment(&mut self, bearer: Option<Bearer>, path: &str) -> Answer {
        bot_account(bearer)?;
        if self.limit_payment_reads > 0 {
            self.limit_payment_reads -= 1;
            return Err(refused(429, BotErrorKind::RateLimited, "Slow down"));
        }
        self.payment_reads += 1;
        let id = path.trim_start_matches("/v1/payments/");
        let id = id.parse::<usize>().unwrap();
        Ok(json!(self.payments[id - 1]))
    }

    /// The Customer Portal's page, for an account with a plan.
    fn portal(&mut self, bearer: Option<Bearer>) -> Answer {
        bot_account(bearer)?;
        if self.plan.is_none() {
            return Err(refused(400, BotErrorKind::Rejection, "No customer"));
        }
        let url = "https://portal.invalid/session".to_owned();
        Ok(json!(PortalResponse { url }))
    }

    /// Stops or resumes the plan's renewal. Resuming renews by the card
    /// saved, else is refused, 409 `NothingToResume`.
    fn set_renewal(&mut self, bearer: Option<Bearer>, body: &[u8]) -> Answer {
        bot_account(bearer)?;
        let renews = parse::<RenewalRequest>(body)?.renews;
        let card = self.plan.as_ref().is_some_and(|plan| plan.card_saved);
        if renews && !card {
            let kind = BotErrorKind::NothingToResume;
            return Err(refused(409, kind, "Nothing can renew this plan"));
        }
        if let Some(plan) = &mut self.plan {
            plan.renews = renews;
            plan.renews_by = renews.then_some(WirePayMethod::Card);
        }
        Ok(json!(self.renewal()))
    }

    /// Starts a flow that connects a wallet, by NWC as `nwc`, or else by
    /// LexeConnect, which waits until [`Servers::grant`] or its page's
    /// approval, connecting again the one it `replaces`, if set. Its link
    /// resolves to nothing: `.invalid` never does.
    fn start_flow(
        &mut self,
        bearer: Option<Bearer>,
        nwc: Option<WireNwcWallet>,
        replaces: Option<i64>,
    ) -> Answer {
        bot_account(bearer)?;
        self.started_flows += 1;
        let flow_id = format!("flow-{}", self.started_flows);
        let link = match nwc {
            None => format!("https://connect.invalid/lexe/{flow_id}"),
            Some(WireNwcWallet::Alby | WireNwcWallet::Coinos) =>
                format!("https://wallet.invalid/apps/new?flow={flow_id}"),
            Some(_) => format!("nostr+walletauth://wallet.invalid?{flow_id}"),
        };
        let flow = FakeFlow {
            nwc,
            replaces,
            flow: ConnectFlow {
                state: FlowState::Pending,
                detail: None,
            },
            reads: 0,
            completed: Vec::new(),
        };
        self.flows.insert(flow_id.clone(), flow);
        Ok(json!(ConnectStarted { flow_id, link }))
    }

    fn read_flow(&mut self, bearer: Option<Bearer>, path: &str) -> Answer {
        bot_account(bearer)?;
        if self.refuse_flow_reads > 0 {
            self.refuse_flow_reads -= 1;
            return Err(refused(503, BotErrorKind::AtCapacity, "Down"));
        }
        let id = path.trim_start_matches("/v1/wallet/flows/");
        let found = self.flows.get_mut(id);
        let flow =
            found.ok_or_else(|| refused(404, BotErrorKind::NotFound, id))?;
        flow.reads += 1;
        Ok(json!(flow.flow))
    }

    /// Takes the approval a flow's page returned, which grants it, and
    /// answers with the flow, as sent again too.
    fn complete_flow(
        &mut self,
        bearer: Option<Bearer>,
        path: &str,
        body: &[u8],
    ) -> Answer {
        bot_account(bearer)?;
        let approval = parse::<NwcCompleteRequest>(body)?;
        let id = path.trim_start_matches("/v1/wallet/nwc/flows/");
        let id = id.trim_end_matches("/complete").to_owned();
        let flow = self.flows.get_mut(&id);
        let flow =
            flow.ok_or_else(|| refused(404, BotErrorKind::NotFound, &id))?;
        flow.completed.push(approval);
        if flow.flow.state == FlowState::Pending {
            self.grant(&id);
        }
        Ok(json!(self.flows[&id].flow))
    }

    /// Grants flow `id`: its wallet is connected.
    fn grant(&mut self, id: &str) {
        let flow = self.flows.get_mut(id).unwrap();
        flow.flow.state = FlowState::Granted;
        let (nwc, replaces) = (flow.nwc, flow.replaces);
        let wallet = match nwc {
            Some(_) => connected_wallet(WireWalletKind::Nwc, "Alby Hub"),
            None => connected_wallet(WireWalletKind::Lexe, "Lexe"),
        };
        self.connect_wallet(wallet, replaces);
    }

    /// Connects the wallet a pasted connection string names, unless told to
    /// refuse it, with words that don't echo it.
    fn paste_wallet(&mut self, bearer: Option<Bearer>, body: &[u8]) -> Answer {
        bot_account(bearer)?;
        let pasted = parse::<NwcPasteRequest>(body)?;
        let replaces = pasted.replaces;
        self.pasted.push(pasted);
        if let Some(why) = self.refuse_paste.take() {
            return Err(refused(400, BotErrorKind::Rejection, &why));
        }
        let wallet = connected_wallet(WireWalletKind::Nwc, "Alby Hub");
        Ok(json!(self.connect_wallet(wallet, replaces)))
    }

    /// Connects `wallet` among the account's as the server does: in the
    /// place of the one it `replaces`, if that is still there, else as a new
    /// one, with an id never used, connected after the others.
    fn connect_wallet(
        &mut self,
        wallet: WalletStatus,
        replaces: Option<i64>,
    ) -> WalletStatus {
        let wallets = &mut self.methods.wallets;
        let ids = wallets.iter().map(|wallet| wallet.id);
        self.wallet_ids = ids.fold(self.wallet_ids, i64::max);
        let id = match replaces.filter(|id| wallets.iter().any(|w| w.id == *id))
        {
            Some(id) => id,
            None => {
                self.wallet_ids += 1;
                self.wallet_ids
            }
        };
        let wallet = WalletStatus {
            id,
            connected_at: 1_800_000_000,
            ..wallet
        };
        match wallets.iter_mut().find(|wallet| wallet.id == id) {
            Some(replaced) => *replaced = wallet.clone(),
            None => wallets.push(wallet.clone()),
        }
        wallet
    }

    /// Removes the wallet `path` names, and the picks that name it.
    fn remove_wallet(&mut self, bearer: Option<Bearer>, path: &str) -> Answer {
        bot_account(bearer)?;
        self.removals += 1;
        if self.refuse_removal {
            return Err(refused(503, BotErrorKind::AtCapacity, "Down"));
        }
        let id = path
            .trim_start_matches("/v1/wallets/")
            .parse::<i64>()
            .unwrap();
        let methods = &mut self.methods;
        let before = methods.wallets.len();
        methods.wallets.retain(|wallet| wallet.id != id);
        if methods.wallets.len() == before {
            return Err(refused(404, BotErrorKind::NotFound, "No wallet"));
        }
        for pick in [&mut methods.plan, &mut methods.topup] {
            if pick.is_some_and(|pick| pick.wallet == Some(id)) {
                *pick = None;
            }
        }
        Ok(json!({}))
    }

    /// Picks what pays for the plan, as the request says.
    fn set_plan_method(
        &mut self,
        bearer: Option<Bearer>,
        body: &[u8],
    ) -> Answer {
        bot_account(bearer)?;
        let request = parse::<PlanMethodRequest>(body)?;
        self.methods.plan = Some(MethodPick {
            method: request.method,
            wallet: request.wallet,
        });
        Ok(json!(self.methods))
    }

    /// Tries at once to pay what the plan owes, by the method picked for
    /// it, as a checkout of it does.
    fn retry_plan(&mut self, bearer: Option<Bearer>, now: u64) -> Answer {
        let pick = self.methods.plan.unwrap();
        let checkout = PlanCheckoutRequest {
            method: pick.method,
            wallet: pick.wallet,
        };
        let body = serde_json::to_vec(&checkout).unwrap();
        self.start_payment(bearer, PaymentPurpose::Plan, &body, now)
    }

    /// Starts a card's page that saves a card alone: a payment for the
    /// plan of no months.
    fn save_card(
        &mut self,
        bearer: Option<Bearer>,
        body: &[u8],
        now: u64,
    ) -> Answer {
        bot_account(bearer)?;
        parse::<SaveCardRequest>(body)?;
        let id = self.payments.len() as i64 + 1;
        self.payments.push(Payment {
            id,
            purpose: PaymentPurpose::Plan,
            method: WirePayMethod::Card,
            state: WireState::Pending,
            periods: 0,
            cents: 0,
            sats: None,
            checkout_url: Some(format!("https://checkout.invalid/pay/{id}")),
            invoice: None,
            expires_at: Some(now + self.page_secs.unwrap_or(60 * 60)),
            period: None,
            failure: None,
            wallet: None,
        });
        Ok(json!(self.payments[id as usize - 1]))
    }

    fn read_log(&mut self, bearer: Option<Bearer>, query: &str) -> Answer {
        let account = bot_account(bearer)?;
        let param = |name: &str| {
            let mut params = query.split('&');
            let value =
                params.find_map(|p| p.strip_prefix(name)?.strip_prefix('='));
            value.unwrap().parse::<usize>().unwrap()
        };
        let log = self
            .logs
            .get(&account)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if let Some(left) = &mut self.log_reads_left {
            *left -= 1;
        }
        let limit = param("limit").min(self.read_page.unwrap_or(usize::MAX));
        let records = log.iter().skip(param("after")).take(limit);
        Ok(json!(ReadResponse {
            epoch: self.epochs.read,
            records: records.cloned().collect(),
            latest: log.len() as u64,
            erases: self.erases,
            erases_entries: self.erases_entries,
        }))
    }

    /// Wakes the cloud home: without its computer if the wake `asks` for
    /// that start and the server picks it.
    fn wake(
        &mut self,
        bearer: Option<Bearer>,
        path: &str,
        asks: bool,
    ) -> Answer {
        bot_account(bearer)?;
        if !self.fail_wakes.is_empty() {
            return Err(self.fail_wakes.remove(0));
        }
        if self.has_no_computer() {
            self.computerless_wakes += 1;
            return Err(refused(409, BotErrorKind::NoComputer, "No computer"));
        }
        // As lexe.bot picks: the computer while its pool is above zero, else
        // for a wake that asks, the home without it while the other pool is.
        let computer = self.spendable() > 0;
        let other = asks && self.other_spendable() > 0;
        if !(computer || other) {
            self.refused_wakes += 1;
            return Err(refused(409, BotErrorKind::NoCredit, "No credit"));
        }
        let home = path
            .trim_start_matches("/v1/homes/")
            .trim_end_matches("/wake")
            .parse::<HomeId>()
            .unwrap();
        if asks && (self.picks_without_computer || !computer) {
            return Ok(self.wake_without_computer(home));
        }
        let put = &self.homes[&home];
        let host = self.host.get_or_insert_with(FakeHost::new);
        // A host this wake's first read finds ready is ready by its answer.
        let (state, host_ready) = match self.sleeping_reads {
            0 => {
                self.asleep = false;
                self.wake_failure = None;
                self.placing = self.place_after.unwrap_or(1);
                (DesktopState::Waking, self.placing <= 1)
            }
            _ => (DesktopState::Sleeping, true),
        };
        self.wakes += 1;
        let status = HomeStatus {
            home,
            kind: put.kind,
            name: put.name.clone(),
            connected: false,
            desktop: Some(state.into()),
            without_computer: None,
            next_wake: None,
            alarm: None,
            deleted: None,
            has_key: false,
        };
        let placed = PlacedDesktop {
            instance_id: host.instance,
            data_disk_id: host.data_disk,
            placement: host.placement(host_ready),
        };
        let placed = (!self.old_wake).then_some(placed);
        Ok(json!(WakeResponse {
            status,
            placed,
            placed_without_computer: None,
        }))
    }

    /// Wakes the cloud home without its computer, on the desktop's host,
    /// which is up: awake by the wake's answer, unless
    /// [`Servers::place_after`] says it takes more reads.
    fn wake_without_computer(&mut self, home: HomeId) -> Value {
        self.host.get_or_insert_with(FakeHost::new);
        let slot = self.service_only.get_or_insert_with(FakeServiceOnly::new);
        slot.reads_left = self.place_after.unwrap_or(1);
        let state = match slot.reads_left {
            0 | 1 => DesktopState::Awake,
            _ => DesktopState::Waking,
        };
        let placement = slot.placement();
        self.wakes += 1;
        let put = &self.homes[&home];
        let status = HomeStatus {
            home,
            kind: put.kind,
            name: put.name.clone(),
            connected: false,
            desktop: Some(DesktopState::Asleep.into()),
            without_computer: Some(state.into()),
            next_wake: Some(NextWake::WithoutComputer),
            alarm: None,
            deleted: None,
            has_key: false,
        };
        json!(WakeResponse {
            status,
            placed: None,
            placed_without_computer: Some(placement),
        })
    }

    /// lexe.cloud's `GET /service-only`: the cloud home awake without its
    /// computer from the read that leaves no more reads to it, or asleep so.
    fn read_service_only(&mut self, bearer: Option<Bearer>) -> Answer {
        let Some(Bearer::Cloud) = bearer else {
            return Err(refused(401, BotErrorKind::Unauthorized, "token"));
        };
        let Some(slot) = &mut self.service_only else {
            return Ok(json!(ServiceOnlyHome {
                state: DesktopState::Asleep,
                placement: None,
                since: None,
                sleeps_at: None,
                wake_failure: None,
            }));
        };
        slot.reads_left = slot.reads_left.saturating_sub(1);
        let state = match slot.reads_left {
            0 => DesktopState::Awake,
            _ => DesktopState::Waking,
        };
        Ok(json!(ServiceOnlyHome {
            state,
            placement: Some(slot.placement()),
            since: Some(0),
            sleeps_at: None,
            wake_failure: None,
        }))
    }

    /// The host's `/service-only/provision/key`, as lexe.cloud passes it
    /// on: a key for the home's slot, signed over its transcript.
    fn service_only_key(&mut self, body: &[u8]) -> Answer {
        let request = parse::<ServiceOnlyKeyRequest>(body)?;
        let slot = self.service_only.as_mut().unwrap();
        assert_eq!(request.id, slot.id);
        let key = ServiceOnlyKey::new(&mut SysRng::new(), request);
        let sig = self.host.as_ref().unwrap().sign(&key.transcript());
        let response = key.response(sig);
        slot.key = Some(key);
        Ok(json!(response))
    }

    /// The host's `/service-only/provision`, as lexe.cloud passes it on:
    /// opens what was sealed to its key, and starts the service, which
    /// fails if [`Servers::fail_service`] says so.
    fn provision_service_only(&mut self, body: &[u8]) -> Answer {
        if let Some(refusal) = self.refuse_sealed.clone() {
            return Err(refusal);
        }
        let sealed = parse::<SealedServiceOnlyRequest>(body)?;
        let slot = self.service_only.as_mut().unwrap();
        let key = slot.key.take().ok_or_else(no_key)?;
        let request = key.open(&sealed).map_err(|_| other_key())?;
        slot.service = Some(match self.fail_service.take() {
            Some(message) => ServiceOnlyState::Failed { message },
            None => ServiceOnlyState::Running,
        });
        self.provisioned_without_computer.push(request);
        self.service_only_status()
    }

    /// The host's `/service-only/status`, as lexe.cloud passes it on: 404
    /// until the home's slot was provisioned.
    fn service_only_status(&self) -> Answer {
        let slot = self.service_only.as_ref();
        let found =
            slot.and_then(|slot| Some((slot.id, slot.service.clone()?)));
        let Some((id, state)) = found else {
            return Err(refused(404, BotErrorKind::NotFound, "No such home"));
        };
        Ok(json!(ServiceOnlyStatus {
            id,
            slot: "service1".to_owned(),
            service: ServiceStatus {
                name: "lexe-bot".to_owned(),
                running: state == ServiceOnlyState::Running,
            },
            state,
            since: 0,
        }))
    }

    /// Makes the cloud home a computer, unless it has one: lexe.cloud signs
    /// its user up again, with a new instance and disk, and the old user's
    /// tokens are no good.
    fn put_desktop(
        &mut self,
        bearer: Option<Bearer>,
        path: &str,
        body: &[u8],
        now: u64,
    ) -> Answer {
        bot_account(bearer)?;
        let home = path
            .trim_start_matches("/v1/homes/")
            .trim_end_matches("/desktop")
            .parse::<HomeId>()
            .unwrap();
        let request = parse::<PutDesktopRequest>(body)?;
        let grant = request.grant.verify_for(now, &self.cloud_sites());
        let grant = grant.expect("A grant signed for lexe.cloud's site");
        let CloudPayload::SponsorGrant(grant) = grant else {
            panic!("Not a grant");
        };
        assert_eq!(grant.sponsor_pk, sponsor_pk());
        assert_eq!(Some(grant.user_pk), self.cloud_user);

        if self.has_no_computer() {
            if self.spendable() <= 0 {
                return Err(refused(409, BotErrorKind::NoCredit, "No credit"));
            }
            if self.pending_makes > 0 {
                self.pending_makes -= 1;
                let kind = BotErrorKind::SignupPending;
                return Err(refused(409, kind, "Another make is under way"));
            }
            if self.fail_makes > 0 {
                self.fail_makes -= 1;
                return Err(refused(
                    502,
                    BotErrorKind::Cloud,
                    "lexe.cloud failed",
                ));
            }
            self.host = Some(FakeHost {
                instance: InstanceId::from_array([5; 16]),
                data_disk: new_data_disk(),
                ..FakeHost::new()
            });
            self.tokens
                .retain(|_, bearer| !matches!(bearer, Bearer::Cloud));
            self.deleted.as_mut().unwrap().replaced = true;
            self.makes += 1;
        }
        let put = &self.homes[&home];
        Ok(json!(HomeStatus {
            home,
            kind: put.kind,
            name: put.name.clone(),
            connected: false,
            desktop: None,
            without_computer: None,
            next_wake: None,
            alarm: None,
            deleted: self.deleted.clone(),
            has_key: false,
        }))
    }

    fn cloud_auth(&mut self, body: &[u8], now: u64) -> Answer {
        let signed = parse::<CloudSignedRequest>(body)?;
        let sites = self.cloud_sites();
        let Ok(CloudPayload::Auth(_)) = signed.verify_for(now, &sites) else {
            return Err(refused(400, BotErrorKind::BadSignedRequest, "auth"));
        };
        let token = lexe_hex::hex::encode(&SysRng::new().gen_bytes::<16>());
        self.tokens.insert(token.clone(), Bearer::Cloud);
        Ok(json!(CloudAuthResponse {
            token,
            expires_at: now + 600
        }))
    }

    fn desktop(&mut self, bearer: Option<Bearer>) -> Answer {
        let Some(Bearer::Cloud) = bearer else {
            return Err(refused(401, BotErrorKind::Unauthorized, "token"));
        };
        if self.has_no_computer() {
            return Err(refused(404, BotErrorKind::NotFound, "No desktop"));
        }
        let host = self.host.get_or_insert_with(FakeHost::new);
        let placement = |host_ready| host.placement(host_ready);
        // lexe.cloud names the host of a desktop going to sleep, as ready.
        let (state, placement) = if self.sleeping_reads > 0 {
            self.sleeping_reads -= 1;
            self.asleep = self.sleeping_reads == 0;
            (DesktopState::Sleeping, Some(placement(true)))
        } else if self.asleep {
            (DesktopState::Asleep, None)
        } else {
            self.placing = self.placing.saturating_sub(1);
            match self.placing {
                0 => (DesktopState::Awake, Some(placement(true))),
                _ => (DesktopState::Waking, Some(placement(false))),
            }
        };
        let wake_failure =
            self.wake_failure.filter(|_| state == DesktopState::Asleep);
        let mut desktop = json!(Desktop {
            instance_id: host.instance,
            data_disk_id: host.data_disk,
            tier: Tier::Shared,
            state,
            placement,
            wake_failure,
            sleeps_at: None,
            idle_timeout_secs: None,
            created_at: 0,
            sponsored_by: None,
            unattended: false,
        });
        if self.later_desktop {
            desktop["state"] = json!("frozen");
            desktop["tier"] = json!("gpu");
            desktop["region"] = json!("eu-west");
            desktop["placement"]["host_ready"] = json!(true);
        }
        Ok(desktop)
    }

    /// A session with `home`'s `lexebot` for `to_client`, `account`'s, if
    /// it is connected, which the relay then carries.
    #[allow(clippy::type_complexity)]
    fn reach(
        &mut self,
        account: AccountNumber,
        home: HomeId,
        to_client: &mpsc::Sender<SocketMessage>,
    ) -> Option<(
        HomeSession,
        Arc<Mutex<Vec<ToHome>>>,
        Arc<Mutex<Vec<ToClient>>>,
        Vec<ToClient>,
        Option<Arc<dyn Fn(&ToHome) -> Option<ToClient> + Send + Sync>>,
    )> {
        let lexebot = self.lexebots.get(&home)?;
        let session = HomeSession::new(
            &mut SysRng::new(),
            &lexebot.psk,
            lexebot.config.clone(),
        );
        let received = lexebot.received.clone();
        let sends = lexebot.sends.clone();
        let answer = lexebot.answer.clone();
        let greeting = lexebot.greeting.clone();
        self.relays.push((account, to_client.clone()));
        Some((session, received, sends, greeting, answer))
    }

    /// The desktop's host's document for `nonce`.
    fn attest(&mut self, nonce: &str) -> Answer {
        let host = self.host.as_ref().unwrap();
        let other = "0".repeat(nonce.len());
        let nonce = if self.misattest { &other } else { nonce };
        Ok(self.attestation(host, "RkFLRQ==", nonce))
    }

    /// A fake host's document for `nonce`, which only the dev policy takes,
    /// with `ak`, base64, as its AK certificate, which names its VM.
    fn attestation(&self, host: &FakeHost, ak: &str, nonce: &str) -> Value {
        let tls_cert =
            lexe_hex::hex::encode(&sha256::digest(&host.cert_der).to_array());
        let fake = "RkFLRQ==";
        json!({
            "doc": {
                "version": 1,
                "release": "0.0.0",
                "nonce": nonce,
                "tls_cert": tls_cert,
                "evidence": {
                    "platform": "azure_cvm",
                    "td_quote": fake,
                    "hcl_report": fake,
                    "ak_cert_chain": [ak],
                    "tpm_quote": {
                        "attest": fake,
                        "signature": fake,
                        "pcrs": { "4": "00".repeat(32) },
                    },
                },
            },
            "tls_cert": base64(&host.cert_der),
            "collateral": self.collateral.clone(),
            "policy": self.trust.clone().unwrap_or(json!({ "kind": "fake" })),
            "newer_release": null,
        })
    }

    /// The key host's `/keys/deposit/key`: a key for one deposit, signed
    /// over its transcript.
    fn deposit_key(&mut self, body: &[u8]) -> Answer {
        let request = parse::<SealingKeyRequest>(body)?;
        let key_host = &mut self.key_host;
        let key =
            SealingKey::new(&mut SysRng::new(), request, &key_host.policy);
        let sig = key_host.sign(&key.transcript());
        let response = key.response(key_host.policy.clone(), sig);
        key_host.key = Some(key);
        Ok(json!(response))
    }

    /// The key host's `/keys/deposit`: opens the deposit, or withdrawal,
    /// holds it, and answers what it holds, signed.
    fn deposit(&mut self, body: &[u8], now: u64) -> Answer {
        let sealed = parse::<SealedCachedKey>(body)?;
        let key_host = &mut self.key_host;
        let key = key_host.key.take().unwrap();
        let transcript = key.transcript();
        let deposit = key.open(&sealed).expect("Sealed to the key");
        key_host.held = deposit.map(|deposit| {
            let config = deposit.service.as_ref().map(|s| s.config().clone());
            let state = CachedKeyState {
                instance_id: deposit.instance_id,
                data_disk_id: deposit.data_disk_id,
                service: deposit.service.map(|s| s.name().to_owned()),
                cached_at: now,
                expires_at: now + 30 * 24 * 60 * 60,
            };
            (state, config)
        });
        let state = key_host.held.as_ref().map(|(state, _)| state);
        let state = serde_json::to_string(&state).unwrap();
        let message = CachedKeyResponse::signed_message(&transcript, &state);
        let sig = key_host.sign(&message);
        self.deposits += 1;
        Ok(json!(CachedKeyResponse { state, sig }))
    }

    /// The key host's `/keys/records`: what it holds, signed.
    fn records(&mut self, body: &[u8]) -> Answer {
        let request = parse::<RecordsRequest>(body)?;
        let key_host = &self.key_host;
        let records = Records {
            cached_key: key_host.held.as_ref().map(|(state, _)| state.clone()),
            releases: Vec::new(),
        };
        let records = serde_json::to_string(&records).unwrap();
        let message = RecordsResponse::signed_message(&request, &records);
        let sig = key_host.sign(&message);
        Ok(json!(RecordsResponse { records, sig }))
    }

    fn provision_key(&mut self, body: &[u8]) -> Answer {
        if let Some(refusal) = self.refuse_provision.clone() {
            return Err(refusal);
        }
        let mut request = parse::<ProvisionKeyRequest>(body)?;
        if let Some(change) = self.change_key_request {
            change(&mut request);
        }
        let host = self.host.as_mut().unwrap();
        let disk = self.disk.unwrap_or(DataDiskState::Blank);
        let key = ProvisionKey::new(&mut SysRng::new(), request, disk);
        let sig = match self.other_key_signs {
            true => FakeHost::new().sign(&key.transcript()),
            false => host.sign(&key.transcript()),
        };
        let response = key.response(sig);
        host.key = Some(key);
        Ok(json!(response))
    }

    /// The host's `/provision/sealed`, as lexe.cloud passes it on: opens
    /// what was sealed to the last key it issued the container, which that
    /// uses up, opened or not.
    fn provision(&mut self, body: &[u8]) -> Answer {
        if let Some(refusal) = self.refuse_sealed.clone() {
            return Err(refusal);
        }
        let sealed = parse::<SealedProvisionRequest>(body)?;
        let key = self.host.as_mut().unwrap().key.take();
        let key = key.ok_or_else(no_key)?;
        let request = key.open(&sealed).map_err(|_| other_key())?;
        self.provisioned.push(request);
        self.tenant = Some(ContainerState::WaitingForDisk);
        Ok(json!({}))
    }

    /// Rolls the key host as lexe.cloud does: the old one hands what it
    /// holds off to a new one, on another VM, and signs a link to it.
    fn hand_off(&mut self) {
        let old = &self.key_host;
        let new = FakeKeyHost {
            held: old.held.clone(),
            ..old.restarted(false)
        };
        let from = old.host.cert_key();
        let to = KmsHostId {
            cert_key: new.host.cert_key(),
            vm: new.vm(),
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let at = now.as_secs();
        let sig = old.host.sign(&HandoffLink::signed_message(&from, &to, at));
        self.handoffs.push(HandoffLink { from, to, at, sig });
        self.key_host = new;
    }

    /// Deletes the cloud home's desktop at unix second `at`, as the plan's
    /// end or an operator does: lexe.cloud deletes its user, deposit
    /// included.
    fn delete_desktop(&mut self, at: u64) {
        self.deleted = Some(DeletedDesktop {
            at,
            replaced: false,
        });
        self.host = None;
        self.tenant = None;
        self.key_host.held = None;
    }

    fn has_no_computer(&self) -> bool {
        self.deleted
            .as_ref()
            .is_some_and(|deleted| !deleted.replaced)
    }

    /// Attaches a blank disk to the tenant, as a host does a while after its
    /// claim, and goes on as hostd does: a request that expects a disk with
    /// data fails the tenant.
    fn attach_blank_disk(&mut self) {
        let expects = self.provisioned.last().unwrap().expect_existing;
        self.tenant = Some(match expects {
            true => ContainerState::Failed {
                message: "Data disk is blank, and the request expects one \
                          with data"
                    .to_owned(),
            },
            false => ContainerState::Running,
        });
    }

    fn tenant_status(&mut self) -> Answer {
        let (Some(host), Some(state)) = (&self.host, &self.tenant) else {
            return Err(refused(409, BotErrorKind::NotFound, "Not awake"));
        };
        let mut status = json!(ContainerStatus {
            container_id: host.tenant,
            instance_id: host.instance,
            data_disk_id: host.data_disk,
            slot: "slot-0".to_owned(),
            service: None,
            state: state.clone(),
            since: 0,
            start_steps: StartSteps::default(),
        });
        if self.later_hostd {
            let fields = status.as_object_mut().unwrap();
            for unused in ["instance_id", "data_disk_id", "slot", "since"] {
                fields.remove(unused);
            }
            fields.insert("gpu".to_owned(), json!(false));
            if *state == ContainerState::WaitingForDisk {
                fields.insert("state".to_owned(), json!("migrating"));
            }
        }
        Ok(status)
    }
}

/// lexe.cloud's key host: a host whose key service holds the deposit.
struct FakeKeyHost {
    host: FakeHost,
    /// Its AK certificate, base64, which names its VM.
    ak: String,
    /// What it releases deposits to hosts by.
    policy: TargetPolicy,
    /// Signs its answers with another key than its certificate's.
    forges: bool,
    key: Option<SealingKey>,
    /// What it holds for the owner, and the deposit's service config.
    held: Option<(CachedKeyState, Option<Value>)>,
}

impl Default for FakeKeyHost {
    fn default() -> Self {
        Self {
            host: FakeHost::new(),
            ak: "S0VZMQ==".to_owned(),
            policy: TargetPolicy::Fake,
            forges: false,
            key: None,
            held: None,
        }
    }
}

impl FakeKeyHost {
    /// Its VM, as its evidence names it: by the SHA-256 of its AK
    /// certificate.
    fn vm(&self) -> Sha256Digest {
        #[derive(serde::Deserialize)]
        struct Base64(#[serde(with = "lexe_serde::base64_or_bytes")] Vec<u8>);
        let ak = serde_json::from_value::<Base64>(json!(self.ak)).unwrap();
        Sha256Digest::new(sha256::digest(&ak.0).to_array())
    }

    /// A key host that a later hostd started, on the same VM or not, which
    /// holds nothing.
    fn restarted(&self, same_vm: bool) -> Self {
        Self {
            ak: match same_vm {
                true => self.ak.clone(),
                false => "S0VZMg==".to_owned(),
            },
            ..Self::default()
        }
    }

    /// `message`, signed as an answer: by the certificate's key, unless it
    /// forges.
    fn sign(&self, message: &[u8]) -> HostSig {
        match self.forges {
            true => FakeHost::new().sign(message),
            false => self.host.sign(message),
        }
    }
}

impl FakeHost {
    fn placement(&self, host_ready: bool) -> Placement {
        Placement {
            host_id: HostId::from_array([1; 16]),
            container_id: self.tenant,
            hostd_url: Some("https://hostd".to_owned()),
            host_ready,
        }
    }

    /// Its certificate's key, an uncompressed P-256 point.
    fn cert_key(&self) -> CertKey {
        CertKey::try_from_slice(self.signer.public_key().as_ref()).unwrap()
    }

    /// `message`, signed by the certificate's key.
    fn sign(&self, message: &[u8]) -> HostSig {
        let sig = self.signer.sign(&SystemRandom::new(), message).unwrap();
        HostSig::new(sig.as_ref().try_into().unwrap())
    }

    fn new() -> Self {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let cert = CertificateParams::default().self_signed(&key).unwrap();
        let signer = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &key.serialize_der(),
            &SystemRandom::new(),
        )
        .unwrap();
        Self {
            cert_der: cert.der().to_vec(),
            signer,
            key: None,
            instance: InstanceId::from_array([2; 16]),
            data_disk: DataDiskId::from_array([3; 16]),
            tenant: ContainerId::from_array([4; 16]),
        }
    }
}

/// `value`, its percent escapes decoded.
fn percent_decoded(value: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = value.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        match byte {
            b'%' => {
                let hex = std::str::from_utf8(&after[..2]).unwrap();
                bytes.push(u8::from_str_radix(hex, 16).unwrap());
                rest = &after[2..];
            }
            byte => {
                bytes.push(byte);
                rest = after;
            }
        }
    }
    String::from_utf8(bytes).unwrap()
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, (u16, ErrorResponse)> {
    serde_json::from_slice(body)
        .map_err(|e| refused(400, BotErrorKind::Rejection, &e.to_string()))
}

/// The hex nonce an attestation is asked for: in a POST's body, or in a
/// GET's query, as an older client sends it.
fn attest_nonce(
    request: &HttpRequest,
    body: &[u8],
) -> Result<String, (u16, ErrorResponse)> {
    if let Some((_, nonce)) = request.url.split_once("?nonce=") {
        return Ok(nonce.to_owned());
    }
    let request = parse::<AttestRequest>(body)?;
    Ok(lexe_hex::hex::encode(request.nonce.as_slice()))
}

/// `email` as lexe.bot keeps it, trimmed and lowercased, if it is one. As
/// lexe.bot's, the check is stricter than the device's: ASCII, with no dot
/// beside another.
fn normalized(email: &str) -> Result<String, (u16, ErrorResponse)> {
    let email = email.trim().to_lowercase();
    let valid = email.is_ascii()
        && email.split_once('@').is_some_and(|(local, domain)| {
            local.split('.').all(|run| !run.is_empty())
                && domain.contains('.')
                && domain.split('.').all(|label| !label.is_empty())
        });
    match valid {
        true => Ok(email),
        false => {
            let message = "That doesn't look like an email address";
            Err(refused(400, BotErrorKind::Rejection, message))
        }
    }
}

fn refused(status: u16, kind: BotErrorKind, msg: &str) -> (u16, ErrorResponse) {
    (status, ErrorResponse::new(kind, msg))
}

/// A host's own refusal, which lexe.cloud's relay passes on.
fn hostd_refused(
    status: u16,
    kind: HostdErrorKind,
    msg: &str,
) -> (u16, ErrorResponse) {
    let refusal = ErrorResponse {
        code: kind.code(),
        msg: msg.to_owned(),
        data: None,
    };
    (status, refusal)
}

/// A host's refusal of a sealed request whose key was used up, as by another
/// device's request.
fn no_key() -> (u16, ErrorResponse) {
    hostd_refused(404, HostdErrorKind::NoProvisionKey, "No provision key")
}

/// A host's refusal of a request sealed to a key that another has replaced.
fn other_key() -> (u16, ErrorResponse) {
    let msg = "The sealed request does not open with the provision key";
    hostd_refused(400, HostdErrorKind::Rejection, msg)
}

/// The refusal of a mailed link that is unknown, expired or used.
fn link_gone() -> (u16, ErrorResponse) {
    let msg = "This link has expired or was already used.";
    refused(404, BotErrorKind::LinkGone, msg)
}

/// The refusal while `payment` is in flight, which names it.
fn payment_pending(payment: &Payment) -> (u16, ErrorResponse) {
    let kind = BotErrorKind::PaymentPending;
    let (status, mut error) = refused(409, kind, "A payment is under way");
    error.data = Some(ErrorData {
        payment_id: Some(payment.id),
        ..ErrorData::default()
    });
    (status, error)
}

/// As lexe.bot words the kind: its doc, without a period.
const DELETED: &str = "This account was deleted";

/// lexe.bot's answer to any request of a deleted account's.
fn account_gone() -> (u16, ErrorResponse) {
    refused(410, BotErrorKind::AccountDeleted, DELETED)
}

/// A socket's close as lexe.bot refuses: 1008, with its error as the
/// reason.
fn close_refused(kind: BotErrorKind, msg: &str) -> SocketMessage {
    let error = ErrorResponse::new(kind, msg);
    let reason = serde_json::to_string(&error).unwrap();
    SocketMessage::Close { code: 1008, reason }
}

/// The close of a deleted account's socket.
fn deleted_close() -> SocketMessage {
    close_refused(BotErrorKind::AccountDeleted, DELETED)
}

/// The close of a device's socket that a password change ends, or whose
/// token lexe.bot doesn't have.
fn ended_close() -> SocketMessage {
    close_refused(BotErrorKind::Unauthorized, "Unauthorized")
}

/// lexe.bot's answer to a key, or its token, from before its account's reset
/// at `at`.
fn account_reset(at: u64) -> (u16, ErrorResponse) {
    let kind = BotErrorKind::AccountReset;
    let (status, mut error) = refused(410, kind, "This account was reset");
    error.data = Some(ErrorData {
        reset_at: Some(at),
        ..ErrorData::default()
    });
    (status, error)
}

/// The close of a socket of an account reset at `at`.
fn reset_close(at: u64) -> SocketMessage {
    let (_, error) = account_reset(at);
    let reason = serde_json::to_string(&error).unwrap();
    SocketMessage::Close { code: 1008, reason }
}

/// lexe.bot's words to an app older than it takes.
const TOO_OLD: &str =
    "This version of lexe.bot is too old, so update lexe.bot to go on";

/// The close of a socket of an app older than lexe.bot takes.
fn too_old_close() -> SocketMessage {
    close_refused(BotErrorKind::UpdateRequired, TOO_OLD)
}

/// A refusal with a code this version doesn't know, as a later release of
/// lexe.bot's may send.
fn unknown_refusal() -> ErrorResponse {
    ErrorResponse {
        code: 199,
        msg: "Its words".to_owned(),
        data: None,
    }
}

fn bot_account(
    bearer: Option<Bearer>,
) -> Result<AccountNumber, (u16, ErrorResponse)> {
    match bearer {
        Some(Bearer::Bot(number)) => Ok(number),
        _ => Err(refused(401, BotErrorKind::Unauthorized, "No token")),
    }
}

fn base64(bytes: &[u8]) -> String {
    #[derive(Serialize)]
    struct B64<'a>(#[serde(with = "lexe_serde::base64_or_bytes")] &'a [u8]);
    serde_json::to_value(B64(bytes))
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

/// A fake `lexebot`'s session with one client, until either hangs up.
async fn lexebot(
    servers: Arc<Mutex<Servers>>,
    home: HomeId,
    wait: bool,
    mut from_client: mpsc::UnboundedReceiver<SocketMessage>,
    mut to_client: mpsc::Sender<SocketMessage>,
) {
    // The relay takes the token, and refuses a deleted account.
    let Some(SocketMessage::Text(first)) = from_client.next().await else {
        return;
    };
    let first = serde_json::from_str::<TokenMessage>(&first).unwrap();
    let account = {
        let mut servers = servers.lock().unwrap();
        servers.clients.push(("/v1/relay".to_owned(), first.client));
        let account = match servers.tokens.get(&first.token).cloned() {
            Some(Bearer::Bot(account)) => account,
            Some(Bearer::Reset(at)) => {
                let _ = to_client.try_send(reset_close(at));
                return;
            }
            _ => {
                let _ = to_client.try_send(ended_close());
                return;
            }
        };
        if servers.deleted_accounts.contains(&account) {
            let _ = to_client.try_send(deleted_close());
            return;
        }
        if servers.refuse_socket("/v1/relay", &mut to_client) {
            return;
        }
        *servers.relayed.entry(home).or_default() += 1;
        account
    };

    // It refuses a home that isn't connected, after holding a client that
    // asks to wait for it a while, leaving what the client sends meanwhile
    // for the home. A client it holds as lexe.bot goes down, it hangs up.
    let wait = wait && !servers.lock().unwrap().old_relay;
    let mut until = None;
    let connected = loop {
        if servers.lock().unwrap().bot_down.is_some() {
            return;
        }
        let connected =
            servers.lock().unwrap().reach(account, home, &to_client);
        if connected.is_some() {
            break connected;
        }
        let now = tokio::time::Instant::now();
        match until {
            None if wait => {
                until = Some(now + RELAY_WAIT);
                servers.lock().unwrap().waits += 1;
                let waiting = SocketMessage::Text(RELAY_WAITING.to_owned());
                let _ = to_client.try_send(waiting);
            }
            Some(until) if now < until => (),
            _ => break None,
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    let Some((mut session, received, sends, greeting, answer)) = connected
    else {
        while servers.lock().unwrap().hold_refusals {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let refused = close_refused(BotErrorKind::NotConnected, "No");
        let _ = to_client.try_send(refused);
        return;
    };
    // Text a later relay may send, which the client ignores.
    let later = r#"{"notice":{"kind":"later"}}"#.to_owned();
    let _ = to_client.try_send(SocketMessage::Text(later));
    loop {
        // A home that leaves, as one that sleeps, hangs up, as does the
        // relay when lexe.bot goes down.
        let next = from_client.next();
        let next = tokio::time::timeout(Duration::from_millis(10), next).await;
        {
            let mut servers = servers.lock().unwrap();
            if !servers.lexebots.contains_key(&home)
                || servers.bot_down.is_some()
            {
                servers
                    .relays
                    .retain(|(_, tx)| !tx.same_receiver(&to_client));
                return;
            }
        }
        // What it is to send, once its session admits the device.
        {
            let mut sends = sends.lock().unwrap();
            while let Some(message) = sends.first() {
                if session.send(message).is_err() {
                    break;
                }
                sends.remove(0);
            }
        }
        let message = match next {
            Err(_) => {
                for message in session.outgoing() {
                    let _ = to_client.try_send(SocketMessage::Binary(message));
                }
                continue;
            }
            Ok(Some(SocketMessage::Binary(message))) => message,
            Ok(_) => return,
        };
        let event = session.recv(&message).expect("A good session");
        if let Some(HomeEvent::Authenticated { client, .. }) = &event {
            let client = ("auth".to_owned(), client.clone());
            servers.lock().unwrap().clients.push(client);
        }
        let message = match event {
            Some(HomeEvent::Message(message)) => Some(message),
            Some(HomeEvent::Incognito { request, .. }) =>
                Some(ToHome::Incognito { request }),
            Some(HomeEvent::Authenticated { admitted: true, .. })
            | Some(HomeEvent::Paired { .. }) => {
                for message in &greeting {
                    session.send(message).unwrap();
                }
                None
            }
            Some(HomeEvent::PairRequested) => {
                let mut servers = servers.lock().unwrap();
                let lexebot = servers.lexebots.get_mut(&home).unwrap();
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
                let _ = session.pair(
                    &mut SysRng::new(),
                    lexebot.code.as_mut(),
                    now,
                );
                None
            }
            Some(HomeEvent::Authenticated { .. } | HomeEvent::PairFailed)
            | None => None,
        };
        if let Some(message) = message {
            if let Some(answer) = answer.as_ref().and_then(|a| a(&message)) {
                session.send(&answer).unwrap();
            }
            received.lock().unwrap().push(message);
        }
        for message in session.outgoing() {
            if to_client.try_send(SocketMessage::Binary(message)).is_err() {
                return;
            }
        }
    }
}

/// The server's end of a live socket: the log after where the client
/// starts, then each entry as it is appended.
async fn live_log(
    servers: Arc<Mutex<Servers>>,
    mut from_client: mpsc::UnboundedReceiver<SocketMessage>,
    mut to_client: mpsc::Sender<SocketMessage>,
) {
    let Some(SocketMessage::Text(first)) = from_client.next().await else {
        return;
    };
    let start = serde_json::from_str::<LiveStart>(&first).unwrap();
    let mut servers = servers.lock().unwrap();
    servers
        .clients
        .push(("/v1/log/live".to_owned(), start.client));
    let account = match servers.tokens.get(&start.token).cloned() {
        Some(Bearer::Bot(account)) => account,
        Some(Bearer::Reset(at)) => {
            let _ = to_client.try_send(reset_close(at));
            return;
        }
        _ => {
            let _ = to_client.try_send(ended_close());
            return;
        }
    };
    if servers.deleted_accounts.contains(&account) {
        let _ = to_client.try_send(deleted_close());
        return;
    }
    if servers.refuse_socket("/v1/log/live", &mut to_client) {
        return;
    }
    let mut epoch = json!({ "epoch": servers.epochs.live });
    if servers.erases {
        epoch["erases"] = json!(true);
    }
    if servers.erases_entries {
        epoch["erases_entries"] = json!(true);
    }
    let epoch = epoch.to_string();
    let _ = to_client.try_send(SocketMessage::Text(epoch));
    let log = servers
        .logs
        .get(&account)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for entry in log.iter().skip(start.after as usize) {
        let json = serde_json::to_string(entry).unwrap();
        let _ = to_client.try_send(SocketMessage::Text(json));
    }
    servers.live.push((account, to_client));
}

/// The account's secrets, as its homes and other devices hold them, for
/// writing to its log.
struct Writer {
    account: AccountNumber,
    account_key: ed25519::KeyPair,
    agent: AgentSecret,
    log_key: LogKey,
}

impl Writer {
    /// Another device of the account.
    fn device() -> WriterId {
        WriterId::from_array([9; 16])
    }

    /// The signed-in account of `client`.
    fn of(client: &Client) -> Self {
        client.inner().read(|state| {
            let account = state.session.account().expect("Unlocked");
            let agent = account.keys.agent.expose_secret();
            Self {
                account: account.number,
                account_key: account.keys.seed.derive_account_key_pair(),
                agent: AgentSecret::new(secrecy::Secret::new(*agent)),
                log_key: account.keys.agent.derive_log_key(),
            }
        })
    }

    /// The log, as its model reads it.
    fn read(&self, servers: &Servers) -> Model {
        let pk = *self.account_key.public_key();
        let mut model = Model::new(pk, servers.epochs.read);
        for entry in servers.logs.get(&self.account).into_iter().flatten() {
            match self.log_key.open_record(&entry.data.0) {
                Ok(signed) => drop(model.apply(entry.seq, signed)),
                Err(_) => drop(model.apply_unreadable(entry.seq)),
            }
        }
        model
    }

    /// Appends `body`, as `writer`: another device, or a home; returns its
    /// name.
    fn write(
        &self,
        servers: &mut Servers,
        writer: WriterId,
        body: Body,
    ) -> RecordRef {
        let epoch = servers.epochs.read;
        self.write_in(servers, epoch, writer, body)
    }

    /// [`Self::write`], in epoch `epoch`.
    fn write_in(
        &self,
        servers: &mut Servers,
        epoch: u32,
        writer: WriterId,
        body: Body,
    ) -> RecordRef {
        let n = self.read(servers).next_n(&writer);
        let (sealed, name) = self.seal(epoch, writer, n, body);
        servers.push(self.account, vec![sealed], Self::now());
        name
    }

    /// Appends `bodies` at once, as `writer`, reading the log once: for a
    /// log too long to read again per record.
    fn write_all(
        &self,
        servers: &mut Servers,
        writer: WriterId,
        bodies: impl IntoIterator<Item = Body>,
    ) {
        let epoch = servers.epochs.read;
        let first = self.read(servers).next_n(&writer);
        let sealed = bodies
            .into_iter()
            .zip(first..)
            .map(|(body, n)| self.seal(epoch, writer, n, body).0)
            .collect();
        servers.push(self.account, sealed, Self::now());
    }

    /// `body` as `writer`'s record `n` of epoch `epoch`, sealed, and its
    /// name.
    fn seal(
        &self,
        epoch: u32,
        writer: WriterId,
        n: u64,
        body: Body,
    ) -> (SealedRecord, RecordRef) {
        let record = Record {
            v: Record::VERSION,
            epoch,
            writer,
            n,
            at: 0,
            body,
            device: None,
        };
        let home = HomeId::from_array(writer.to_array());
        let home_key = self.agent.derive_home_key(&home);
        let key = match writer == Self::device() {
            true => &self.account_key,
            false => home_key.key_pair(),
        };
        let sealed = self.log_key.seal_record(&mut SysRng::new(), key, &record);
        (SealedRecord(sealed.unwrap()), record.as_ref())
    }

    /// Now, in unix seconds, as the server dates an append.
    fn now() -> u64 {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        now.as_secs()
    }

    /// Runs a routine of `home`'s, due at unix milliseconds
    /// 1_700_000_000_000, in a new chat as the home does, until the run stops
    /// a minute later at a gated call; returns the chat and the call.
    fn routine_waits(
        &self,
        servers: &mut Servers,
        home: HomeId,
    ) -> (ChatId, NodeId) {
        self.routine_waits_as(servers, home, false)
    }

    /// As [`Self::routine_waits`], but if `tried`, the routine is off and
    /// the home tries it by hand, at the time it was due.
    fn routine_waits_as(
        &self,
        servers: &mut Servers,
        home: HomeId,
        tried: bool,
    ) -> (ChatId, NodeId) {
        let at = 1_700_000_000_000;
        let routine = Routine {
            id: RoutineId::from_array([1; 16]),
            home,
            schedule: Schedule::At { at }.into(),
            prompt: "What's the date today?".to_owned(),
            name: None,
            chat: None,
            own_chat: None,
            enabled: !tried,
            auto: false,
            deleted: false,
            rest: Map::new(),
        };
        let chat = ChatId::from_rng(&mut SysRng::new());
        let text = routine.prompt.clone();
        let run = RoutineRun {
            routine: routine.id,
            at,
        };
        let (run, trial) = match tried {
            false => (Some(run), None),
            true => (None, Some(routine.id)),
        };
        self.write(servers, home.into(), Body::Routine { routine, re: None });
        let request = Request::NewChat {
            chat,
            text: text.clone(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        let body = Body::Request {
            home,
            chat: None,
            request,
            run,
            trial,
        };
        let re = self.write(servers, home.into(), body);
        let title = "Today's date".to_owned();
        let body = Body::Chat {
            chat,
            home,
            title,
            model: None,
            effort: None,
            level: None,
            re: None,
        };
        self.write(servers, home.into(), body);
        let user = Payload::User {
            text,
            attachments: Vec::new(),
            author: re.writer,
            from: Some(re),
            tz: None,
        };
        let call = Payload::ToolCall {
            call: "call_1".to_owned(),
            name: "shell".to_owned(),
            input: r#"{"command":"date"}"#.to_owned(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: None,
        };
        let mut id = None;
        for payload in [user, call] {
            let parent = self.read(servers).chat(&chat).unwrap().head;
            let node = Node {
                id: NodeId::from_rng(&mut SysRng::new()),
                chat,
                parent,
                at: at + 60_000,
                re: None,
                payload,
                harness: None,
            };
            id = Some(node.id);
            self.write(servers, home.into(), Body::Node(node));
        }
        (chat, id.expect("Written"))
    }

    /// Makes the log one of `epoch`, as a reset leaves it, holding the
    /// devices' records written again in it.
    fn reset_to(&self, servers: &mut Servers, epoch: u32) {
        let pk = *self.account_key.public_key();
        let mut model = Model::new(pk, servers.epochs.read);
        servers.epochs = Epochs {
            read: epoch,
            live: epoch,
            append: epoch,
        };
        let entries = servers.logs.remove(&self.account).unwrap_or_default();
        for entry in entries {
            let signed = self.log_key.open_record(&entry.data.0).unwrap();
            let accepted = model.apply(entry.seq, signed).unwrap();
            let record = Record {
                epoch,
                device: None,
                ..accepted.record
            };
            let mut rng = SysRng::new();
            let sealed =
                self.log_key
                    .seal_record(&mut rng, &self.account_key, &record);
            let sealed = SealedRecord(sealed.unwrap());
            servers.push(self.account, vec![sealed], entry.at);
        }
    }

    /// Appends a record as this account's other device, signed by a key that
    /// isn't the account's, and says its seq.
    fn forge(&self, servers: &mut Servers) -> u64 {
        let n = self.read(servers).next_n(&Self::device());
        let record = Record {
            v: Record::VERSION,
            epoch: servers.epochs.read,
            writer: Self::device(),
            n,
            at: 0,
            body: Body::Delete {
                chat: lexe_bot_core::ids::ChatId::from_rng(&mut SysRng::new()),
            },
            device: None,
        };
        let forger = ed25519::KeyPair::from_seed(&[0xf0; 32]);
        let sealed =
            self.log_key
                .seal_record(&mut SysRng::new(), &forger, &record);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let sealed = SealedRecord(sealed.unwrap());
        servers.push(self.account, vec![sealed], now.as_secs())
    }

    /// Answers `home`'s pending requests as the home would: a new chat, a
    /// send or an edit gets the user's message and a reply, and a
    /// regeneration a new reply, unless the turn ends for want of credit
    /// while the account has none; and a `set_head` moves the chat's head.
    fn answer(&self, servers: &mut Servers, home: HomeId) {
        let model = self.read(servers);
        let pending = model.pending(&home).cloned().collect::<Vec<_>>();
        for PendingRequest {
            re, chat, request, ..
        } in pending
        {
            let chat = chat.expect("About a chat");
            // The node the turn goes on from, the message it answers, and
            // whether it writes that message.
            let (mut parent, text, writes_user) = match request {
                Request::NewChat { text, .. } => {
                    let title = text.clone();
                    let body = Body::Chat {
                        chat,
                        home,
                        title,
                        model: None,
                        effort: None,
                        level: None,
                        re: None,
                    };
                    self.write(servers, home.into(), body);
                    (None, text, true)
                }
                Request::Send { text, .. } => {
                    let head = self.read(servers).chat(&chat).unwrap().head;
                    (head, text, true)
                }
                Request::Edit { node, text, .. } =>
                    (model.node(&node).unwrap().node.parent, text, true),
                Request::Regenerate { node } => {
                    let payload = &model.node(&node).unwrap().node.payload;
                    let Payload::User { text, .. } = payload else {
                        panic!("Not a user's message");
                    };
                    (Some(node), text.clone(), false)
                }
                Request::SetHead { head } => {
                    let body = Body::Head {
                        chat,
                        head,
                        re: Some(re),
                    };
                    self.write(servers, home.into(), body);
                    continue;
                }
                _ => panic!("Not asked for"),
            };
            // A new branch starts with a step back to where it goes on from.
            if self.read(servers).chat(&chat).unwrap().head != parent {
                let body = Body::Head {
                    chat,
                    head: parent,
                    re: None,
                };
                self.write(servers, home.into(), body);
            }
            let user = Payload::User {
                text: text.clone(),
                attachments: Vec::new(),
                author: re.writer,
                from: Some(re),
                tz: None,
            };
            let reply = Payload::Assistant {
                text: format!("Re: {text}"),
                reasoning: None,
                model: ModelId::from("glm-5.3"),
                usage: None,
            };
            let spends = servers.spendable() > 0;
            let outcome = match spends {
                true => Outcome::Done,
                false => Outcome::NoCredit,
            };
            let user = writes_user.then_some(user);
            let reply = spends.then_some(reply);
            for payload in user.into_iter().chain(reply) {
                let node = Node {
                    id: NodeId::from_rng(&mut SysRng::new()),
                    chat,
                    parent,
                    at: 0,
                    re: None,
                    payload,
                    harness: None,
                };
                parent = Some(node.id);
                self.write(servers, home.into(), Body::Node(node));
            }
            self.write(
                servers,
                home.into(),
                Body::Ack {
                    re,
                    outcome,
                    cut: false,
                },
            );
        }
    }
}

// --- The platform --- //

/// The native platform, with `fetch` answered by [`Servers`].
struct TestPlatform {
    native: NativePlatform,
    servers: Arc<Mutex<Servers>>,
    /// Fails to store the outbox's records, as a full disk would.
    full: AtomicBool,
    /// The lease, as the tabs of one browser share it.
    leases: Arc<Mutex<Leases>>,
    clearing: Clearing,
    tabs: OtherTabs,
    /// Every value stored, secret or not, in order.
    written: Mutex<Vec<Vec<u8>>>,
    /// Entries appended to the replica as its last entry is next read, as a
    /// task of a dropped client might append them.
    late_appends: Mutex<Vec<Kept>>,
    held_load: Mutex<Option<HeldLoad>>,
    own_hold: Arc<Mutex<OwnHold>>,
    /// Natively always; in a browser, by the user's choice.
    seed_kept: SeedKept,
}

/// A hold of one device's requests, where [`Servers`]' holds take every
/// device's.
#[derive(Default)]
struct OwnHold {
    /// How the URLs of the requests it holds end, while it holds any.
    url_end: Option<&'static str>,
    /// Whether it has held one since it was last set.
    held: bool,
}

impl OwnHold {
    /// Whether it holds the request of `url` for now.
    fn holds(&mut self, url: &str) -> bool {
        let holds = self.url_end.is_some_and(|end| url.ends_with(end));
        self.held |= holds;
        holds
    }
}

/// The next load of `key`, which [`TestPlatform`] reads only once `release`
/// is sent or dropped, as a slow store reads one late. It tells `asked` once
/// the load is asked.
struct HeldLoad {
    key: &'static str,
    asked: oneshot::Sender<()>,
    release: oneshot::Receiver<()>,
}

/// What other tabs do to [`TestPlatform`]'s storage, as on the web.
#[derive(Default)]
struct OtherTabs {
    /// One has it open in an older layout: reads fail as blocked.
    blocking: AtomicBool,
    /// Told when one opens it in a newer layout.
    newer_layout: Mutex<Vec<oneshot::Sender<()>>>,
}

impl OtherTabs {
    /// One opens storage in a newer layout.
    fn open_newer(&self) {
        for waiter in self.newer_layout.lock().unwrap().drain(..) {
            let _ = waiter.send(());
        }
    }
}

/// How [`TestPlatform`]'s clears go, as on a slow or failing disk: each
/// waits while a test holds `gate`, and fails while `fails` is set.
#[derive(Default)]
struct Clearing {
    gate: Arc<tokio::sync::Mutex<()>>,
    fails: AtomicBool,
    /// How many clears failed.
    failed: AtomicUsize,
    /// How many deletes of a secret are still to fail.
    forgets_failing: AtomicUsize,
    /// How many stores of a secret are still to fail.
    keeps_failing: AtomicUsize,
    /// The key whose stores fail while it is set.
    stores_failing: Mutex<Option<&'static str>>,
    /// Delays completion of the next store that adds an outbox record.
    hold_outbox: Mutex<Option<oneshot::Receiver<()>>>,
    /// How many appends to the replica are still to fail.
    appends_failing: AtomicUsize,
    /// How many reads of a page of the replica are still to fail.
    log_loads_failing: AtomicUsize,
}

impl Clearing {
    /// A failure, as of the disk, for the next of the calls `failing`
    /// counts, which it counts down; `None` once it counts none.
    fn fail<T: Send + 'static>(
        failing: &AtomicUsize,
    ) -> Option<BoxFuture<'static, Result<T, PlatformError>>> {
        let counted = |n: usize| n.checked_sub(1);
        failing
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, counted)
            .ok()?;
        let failed = PlatformError::Storage("The disk failed".to_owned());
        Some(Box::pin(async { Err(failed) }))
    }
}

#[derive(Default)]
struct Leases {
    held: bool,
    /// The holder's, which an ask fires.
    asked: Vec<oneshot::Sender<()>>,
}

/// Lets the lease go once dropped.
struct TestLease(Arc<Mutex<Leases>>);

impl Drop for TestLease {
    fn drop(&mut self) {
        self.0.lock().unwrap().held = false;
    }
}

impl Platform for TestPlatform {
    /// The wall clock in ms, as tokio's clock tells it: real time until a
    /// test pauses that clock, and then only what the paused clock moves on
    /// by. The code under test counts its waits on this clock and a test
    /// measures them on tokio's, so the two must not come apart while the
    /// test's own work takes real time.
    fn now_ms(&self) -> u64 {
        /// The wall clock in ms at one instant, the same for every platform.
        static ANCHOR: LazyLock<(u64, Instant)> = LazyLock::new(|| {
            let since_epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("The clock is after 1970");
            (since_epoch.as_millis() as u64, Instant::now())
        });
        let (anchor_ms, anchor) = *ANCHOR;
        let now = tokio::time::Instant::now().into_std();
        match now.checked_duration_since(anchor) {
            Some(since) => anchor_ms + since.as_millis() as u64,
            // A clock paused before the anchor was read is behind it.
            None => anchor_ms - (anchor - now).as_millis() as u64,
        }
    }

    fn spawn(&self, task: BoxFuture<'static, ()>) {
        self.native.spawn(task)
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        self.native.sleep(duration)
    }

    fn yield_now(&self) -> BoxFuture<'static, ()> {
        self.native.yield_now()
    }

    fn run_blocking(
        &self,
        work: Box<dyn FnOnce() + Send + 'static>,
    ) -> BoxFuture<'static, ()> {
        self.native.run_blocking(work)
    }

    fn fetch(
        &self,
        request: HttpRequest,
    ) -> BoxFuture<'static, Result<HttpResponse, PlatformError>> {
        let now_ms = self.now_ms();
        let now = now_ms / 1000;
        let servers = self.servers.clone();
        let shared = servers.clone();
        let own_hold = self.own_hold.clone();
        let homes_read = request.url.ends_with("/v1/account");
        let answer = async move {
            while own_hold.lock().unwrap().holds(&request.url) {
                tokio::time::sleep(RECHECK).await;
            }
            let signup = request.url.ends_with("/v1/signup");
            if signup && servers.lock().unwrap().panic_on_signup {
                panic!("there is no reactor running");
            }
            let url = &request.url;
            let held = |servers: &Servers| {
                (url.ends_with("/log/append") && servers.hold_appends)
                    || (url.ends_with("/log/purge") && servers.hold_purges)
                    || (url.contains("/log/read")
                        && (servers.hold_log_reads
                            || servers.log_reads_left == Some(0)))
                    || (url.ends_with("/v1/account") && servers.hold_homes)
                    || (url.ends_with("/v1/account/password")
                        && servers.hold_password)
                    || (url.ends_with("/v1/account/delete")
                        && servers.hold_delete)
                    || (url.ends_with("/wake") && servers.hold_wakes)
                    || (url.contains("/homes/")
                        && url.ends_with("/desktop")
                        && servers.hold_makes)
                    || (request.method == Method::Put
                        && url.contains("/v1/homes/")
                        && !url.ends_with("/desktop")
                        && servers.hold_home_puts)
                    || (url.ends_with("/tenant") && servers.hold_tenant_reads)
                    || (url.ends_with("/api/v1/auth")
                        && servers.hold_cloud_auth)
                    || (url == BOT_AUTH_URL
                        && request.method == Method::Post
                        && servers.hold_bot_auth)
                    || (url == BOT_AUTH_URL
                        && request.method == Method::Delete
                        && servers.hold_token_ends)
                    || (url.contains("/relay/")
                        && url.contains("/attest")
                        && servers.hold_attestations)
            };
            {
                let mut servers = servers.lock().unwrap();
                if held(&servers) {
                    servers.held.push(request.url.clone());
                }
            }
            while held(&servers.lock().unwrap()) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let mut servers = servers.lock().unwrap();
            if let Some(down) = Servers::down(url, servers.bot_down) {
                servers.unanswered.push(request.url.clone());
                return down;
            }
            servers.requests += 1;
            servers.urls.push(request.url.clone());
            if url.ends_with("/api/v1/desktop") {
                servers.desktop_reads.push(now_ms);
            }
            if url.ends_with("/wake") {
                servers.wake_times.push(now_ms);
            }
            servers.bodies.extend(request.body.clone());
            let client = request
                .headers
                .iter()
                .find(|(name, _)| name == version::HEADER)
                .map(|(_, value)| value.parse::<Software>().unwrap());
            servers.clients.push((request.url.clone(), client));
            if url.ends_with("/log/purge") && servers.delay_purge {
                servers.delay_purge = false;
                servers.delayed.push(request.clone());
                return Err(PlatformError::Network("Lost".to_owned()));
            }
            if url.ends_with("/v1/account/password")
                && servers.unlanded_password
            {
                servers.unlanded_password = false;
                let body = request.body.as_deref().unwrap_or_default();
                let change = parse::<SetPasswordRequest>(body).unwrap();
                servers.unlanded_kdf = Some(change.kdf);
                return Err(PlatformError::Network("Lost".to_owned()));
            }
            if homes_read
                && let Some(reader) = tokio::task::try_id()
                && !servers.account_readers.insert(reader)
            {
                servers.poll_times_ms.push(now_ms);
            }
            let response = servers
                .refusal(url)
                .unwrap_or_else(|| servers.handle(&request, now));
            if request.url.ends_with("/v1/signup") && servers.lose_signup_answer
            {
                servers.lose_signup_answer = false;
                return Err(PlatformError::Network("Lost".to_owned()));
            }
            if url.ends_with("/v1/reset") && servers.lose_reset_answer {
                servers.lose_reset_answer = false;
                return Err(PlatformError::Network("Lost".to_owned()));
            }
            if url.ends_with("/v1/account/delete") && servers.lose_delete_answer
            {
                servers.lose_delete_answer = false;
                return Err(PlatformError::Network("Lost".to_owned()));
            }
            if url.ends_with("/v1/account/password")
                && servers.lose_password_answer
            {
                servers.lose_password_answer = false;
                return Err(PlatformError::Network("Lost".to_owned()));
            }
            if url.ends_with("/v1/account/recovery")
                && servers.lose_recovery_answer
            {
                servers.lose_recovery_answer = false;
                return Err(PlatformError::Network("Lost".to_owned()));
            }
            let pays = url.ends_with("/v1/topups")
                || url.ends_with("/v1/plan/checkout")
                || url.ends_with("/v1/plan/retry");
            if pays && servers.lose_payment_answers > 0 {
                servers.lose_payment_answers -= 1;
                return Err(PlatformError::Network("Lost".to_owned()));
            }
            Ok(response)
        };
        // A held read's answer, made as the read came, lands once released.
        Box::pin(async move {
            let answer = answer.await;
            while homes_read && shared.lock().unwrap().hold_homes_answers {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            answer
        })
    }

    /// The live log, the relay's client end to a fake `lexebot`, or a
    /// desktop's screen.
    fn connect(
        &self,
        url: String,
        _max_message_len: usize,
        _read_idle: Duration,
    ) -> BoxFuture<'static, Result<Socket, PlatformError>> {
        let servers = self.servers.clone();
        if url.contains("/desktop?session=") {
            return desktop_view::connect(servers, &self.native, &url);
        }
        if servers.lock().unwrap().bot_down.is_some() {
            let refused = PlatformError::Network("Connection refused".into());
            return Box::pin(async { Err(refused) });
        }
        servers.lock().unwrap().requests += 1;
        let (to_server, from_client) = mpsc::unbounded();
        let (to_client, from_server) = mpsc::channel(Socket::QUEUE);
        let server: BoxFuture<'static, ()> = match url.split_once("home=") {
            Some((_, query)) => {
                let (home, wait) = match query.split_once("&wait=") {
                    Some((home, wait)) => (home, wait == "true"),
                    None => (query, false),
                };
                let home = home.parse::<HomeId>().unwrap();
                Box::pin(lexebot(servers, home, wait, from_client, to_client))
            }
            None => Box::pin(live_log(servers, from_client, to_client)),
        };
        self.native.spawn(server);
        Box::pin(async move {
            Ok(Socket {
                tx: to_server,
                rx: from_server,
            })
        })
    }

    fn load_log(
        &self,
        after: u64,
        limit: u32,
        max_bytes: usize,
    ) -> BoxFuture<'static, Result<Vec<Kept>, PlatformError>> {
        if let Some(failed) = Clearing::fail(&self.clearing.log_loads_failing) {
            return failed;
        }
        self.native.load_log(after, limit, max_bytes)
    }

    fn last_log(
        &self,
    ) -> BoxFuture<'static, Result<Option<Kept>, PlatformError>> {
        let late = std::mem::take(&mut *self.late_appends.lock().unwrap());
        let native = self.native.clone();
        Box::pin(async move {
            native.append_log(late).await?;
            native.last_log().await
        })
    }

    fn append_log(
        &self,
        entries: Vec<Kept>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        if let Some(failed) = Clearing::fail(&self.clearing.appends_failing) {
            return failed;
        }
        self.native.append_log(entries)
    }

    fn replace_log(
        &self,
        entries: Vec<Kept>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.native.replace_log(entries)
    }

    fn clear_log(&self) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.native.clear_log()
    }

    fn load(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        if self.tabs.blocking.load(Ordering::SeqCst) {
            return Box::pin(async { Err(PlatformError::Blocked) });
        }
        let held = self.held_load.lock().unwrap().take_if(|l| l.key == key);
        let Some(HeldLoad { asked, release, .. }) = held else {
            return self.native.load(key);
        };
        let _ = asked.send(());
        // The native store reads as soon as a load is asked, so a held one
        // is asked only once released.
        let native = self.native.clone();
        Box::pin(async move {
            let _ = release.await;
            native.load(key).await
        })
    }

    fn store(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.store_all(vec![(key, value)])
    }

    fn store_all(
        &self,
        writes: Vec<(String, Option<Vec<u8>>)>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let adds_record = writes
            .iter()
            .any(|(key, value)| key.starts_with("outbox/") && value.is_some());
        if adds_record && self.full.load(Ordering::SeqCst) {
            let full = PlatformError::Storage("The disk is full".to_owned());
            return Box::pin(async { Err(full) });
        }
        let failing = *self.clearing.stores_failing.lock().unwrap();
        if writes.iter().any(|(key, _)| Some(key.as_str()) == failing) {
            let failed = PlatformError::Storage("The disk failed".to_owned());
            return Box::pin(async { Err(failed) });
        }
        let values = writes.iter().filter_map(|(_, value)| value.clone());
        self.written.lock().unwrap().extend(values);
        if writes.iter().all(|(key, _)| key != Ctx::LAST_CHECK) {
            let stored = self.native.store_all(writes);
            let hold = &self.clearing.hold_outbox;
            if adds_record && let Some(release) = hold.lock().unwrap().take() {
                return Box::pin(async move {
                    stored.await?;
                    let _ = release.await;
                    Ok(())
                });
            }
            return stored;
        }
        let (native, servers) = (self.native.clone(), self.servers.clone());
        Box::pin(async move {
            servers.lock().unwrap().check_ends += 1;
            while servers.lock().unwrap().hold_check_ends {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            native.store_all(writes).await
        })
    }

    fn seed_kept(&self) -> SeedKept {
        self.seed_kept
    }

    fn load_secret(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        if self.tabs.blocking.load(Ordering::SeqCst) {
            return Box::pin(async { Err(PlatformError::Blocked) });
        }
        self.native.load_secret(key)
    }

    fn store_secret(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let failing = match value {
            Some(_) => &self.clearing.keeps_failing,
            None => &self.clearing.forgets_failing,
        };
        if let Some(failed) = Clearing::fail(failing) {
            return failed;
        }
        self.written.lock().unwrap().extend(value.clone());
        self.native.store_secret(key, value)
    }

    fn clear(&self) -> BoxFuture<'static, Result<(), PlatformError>> {
        if self.clearing.fails.load(Ordering::SeqCst) {
            self.clearing.failed.fetch_add(1, Ordering::SeqCst);
            let failed = PlatformError::Storage("The disk failed".to_owned());
            return Box::pin(async { Err(failed) });
        }
        let gate = self.clearing.gate.clone();
        let native = self.native.clone();
        Box::pin(async move {
            let _held = gate.lock().await;
            native.clear().await
        })
    }

    fn copy_heads(
        &self,
    ) -> BoxFuture<'static, Result<Vec<(CopyId, Vec<u8>)>, PlatformError>> {
        self.native.copy_heads()
    }

    fn copy_body(
        &self,
        id: CopyId,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        self.native.copy_body(id)
    }

    fn store_copies(
        &self,
        copies: Vec<SealedCopy>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.native.store_copies(copies)
    }

    fn remove_copies(
        &self,
        ids: Vec<CopyId>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.native.remove_copies(ids)
    }

    fn lease(
        &self,
    ) -> BoxFuture<'static, Result<Option<Lease>, PlatformError>> {
        let mut leases = self.leases.lock().unwrap();
        let lease = (!leases.held).then(|| {
            leases.held = true;
            Lease::new(TestLease(self.leases.clone()))
        });
        Box::pin(async { Ok(lease) })
    }

    fn ask_for_lease(&self) {
        for asked in self.leases.lock().unwrap().asked.drain(..) {
            let _ = asked.send(());
        }
    }

    fn lease_asked(&self) -> BoxFuture<'static, ()> {
        let (asked, heard) = oneshot::channel();
        self.leases.lock().unwrap().asked.push(asked);
        Box::pin(async {
            let _ = heard.await;
        })
    }

    fn newer_layout(&self) -> BoxFuture<'static, ()> {
        let (waiter, heard) = oneshot::channel();
        self.tabs.newer_layout.lock().unwrap().push(waiter);
        Box::pin(async {
            if heard.await.is_err() {
                futures_util::future::pending::<()>().await;
            }
        })
    }
}

// --- The tests --- //

/// The updates a client sends, and the latest views.
struct Watch {
    updates: Updates,
    session: Option<SessionView>,
    chats: Vec<ChatSummary>,
    chat: Option<crate::view::ChatView>,
    /// The open chat's.
    blocks: Vec<Block>,
    homes: Vec<crate::view::HomeView>,
    models: Vec<crate::view::ModelView>,
    credits: Option<crate::view::CreditsView>,
    credit_history: Option<crate::view::CreditHistoryView>,
    settings: Option<crate::view::SettingsView>,
    /// Each deposit the settings showed, as it changed.
    deposits: Vec<DepositView>,
    routines: Vec<crate::view::RoutineView>,
    password_changed: Option<Option<crate::view::ErrorView>>,
    errors: Vec<crate::view::ErrorView>,
}

impl Watch {
    fn new(client: &Client) -> Self {
        Self {
            updates: client.subscribe(),
            session: None,
            chats: Vec::new(),
            chat: None,
            blocks: Vec::new(),
            homes: Vec::new(),
            models: Vec::new(),
            credits: None,
            credit_history: None,
            settings: None,
            deposits: Vec::new(),
            routines: Vec::new(),
            password_changed: None,
            errors: Vec::new(),
        }
    }

    /// Applies updates until `done` holds, for at most [`WAIT`]. `done` may
    /// read the servers, whose changes no update need follow, so it is
    /// checked every [`RECHECK`] as well as after each update.
    async fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let deadline = tokio::time::Instant::now() + WAIT;
        while !done(self) {
            let now = tokio::time::Instant::now();
            assert!(now < deadline, "No {what}");
            let recheck = deadline.min(now + RECHECK);
            let Ok(update) = timeout_at(recheck, self.updates.next()).await
            else {
                continue;
            };
            self.apply(update.expect("The client lives"));
        }
    }

    /// Applies the updates already sent, waiting for none, so that a check
    /// that nothing changed reads what the client shows now.
    fn apply_sent(&mut self) {
        while let Some(Some(update)) = self.updates.next().now_or_never() {
            self.apply(update);
        }
    }

    /// Applies `update`, as a UI does.
    fn apply(&mut self, update: Update) {
        match update {
            Update::Session { session } => self.session = Some(session),
            Update::Chats { chats } => self.chats = chats,
            Update::Chat { chat } => self.chat = chat,
            Update::Credits { credits } => self.credits = credits,
            Update::CreditHistory { history } => self.credit_history = history,
            Update::Blocks { keys, blocks, .. } => {
                let keys = keys.unwrap_or_else(|| {
                    self.blocks.iter().map(|b| b.key.clone()).collect()
                });
                let mut by_key = self
                    .blocks
                    .drain(..)
                    .chain(blocks)
                    .map(|block| (block.key.clone(), block))
                    .collect::<BTreeMap<_, _>>();
                self.blocks =
                    keys.iter().filter_map(|k| by_key.remove(k)).collect();
            }
            Update::Homes { homes } => self.homes = homes,
            Update::Error { error } => self.errors.push(error),
            Update::PasswordChanged { error } =>
                self.password_changed = Some(error),
            Update::Models { models } => self.models = models,
            Update::Settings { settings } => {
                let deposit = settings.as_ref().map(|s| &s.deposit);
                if deposit.is_some_and(|d| self.deposits.last() != Some(d)) {
                    self.deposits.extend(deposit.cloned());
                }
                self.settings = settings;
            }
            Update::Routines { routines } => self.routines = routines,
            _ => (),
        }
    }

    fn started(&self) -> bool {
        !matches!(self.session, None | Some(SessionView::Starting))
    }

    fn ready(&self) -> bool {
        matches!(self.session, Some(SessionView::Ready { .. }))
    }

    fn sync(&self) -> Option<&SyncState> {
        match &self.session {
            Some(SessionView::Ready { account }) => Some(&account.sync.state),
            _ => None,
        }
    }

    /// The open chat's messages: whose, and what they say.
    fn messages(&self) -> Vec<(bool, String)> {
        let messages =
            self.blocks.iter().filter_map(|block| match &block.content {
                BlockContent::User { mine, text, .. } =>
                    Some((*mine, text.clone())),
                _ => None,
            });
        messages.collect()
    }

    /// The node of the open chat's last reply.
    fn last_reply(&self) -> Option<&str> {
        self.blocks
            .iter()
            .rev()
            .find_map(|block| match &block.content {
                BlockContent::Assistant { node, .. } => Some(node.as_str()),
                _ => None,
            })
    }

    fn signed_out_with(&self, kind: ErrorKind) -> bool {
        matches!(
            &self.session,
            Some(SessionView::SignedOut { error: Some(e), .. }) if e.kind == kind
        )
    }
}

fn config() -> Config {
    Config::dev(
        "http://bot.test".to_owned(),
        "http://cloud.test".to_owned(),
        "Test".to_owned(),
        Software::this_build(Software::APP, "test"),
    )
}

/// A client on a fresh device, and the servers it talks to.
fn client() -> (Client, Arc<TestPlatform>) {
    client_with(config())
}

/// A config that may start a cloud home without its computer, and so tells
/// cloud homes how far it read.
fn without_computer() -> Config {
    Config {
        without_computer: true,
        ..config()
    }
}

/// [`client`], of `config`.
fn client_with(config: Config) -> (Client, Arc<TestPlatform>) {
    let platform = device();
    (Client::new(config, platform.clone()).unwrap(), platform)
}

/// A fresh device's platform, with servers of its own.
fn device() -> Arc<TestPlatform> {
    device_keeping(SeedKept::Always)
}

/// A fresh browser's platform, which keeps the seed while its user chooses
/// to, with servers of its own.
fn browser() -> Arc<TestPlatform> {
    device_keeping(SeedKept::Chosen)
}

/// A fresh platform that keeps the seed `seed_kept`, with servers of its
/// own.
fn device_keeping(seed_kept: SeedKept) -> Arc<TestPlatform> {
    let servers = Servers {
        balance_micro: 5_000_000,
        ..Servers::default()
    };
    Arc::new(TestPlatform {
        native: NativePlatform::new(Handle::current()),
        servers: Arc::new(Mutex::new(servers)),
        full: AtomicBool::new(false),
        leases: Arc::default(),
        clearing: Clearing::default(),
        tabs: OtherTabs::default(),
        written: Mutex::default(),
        late_appends: Mutex::default(),
        held_load: Mutex::default(),
        own_hold: Arc::default(),
        seed_kept,
    })
}

const PASSWORD: &str = "a long and unusual passphrase";

/// What the fake lexe.bot offers.
static OFFER: LazyLock<Offer> = LazyLock::new(|| Offer {
    plan_cents: 2_500,
    allowance_micro: 5_000_000,
    topup_min_cents: 1_000,
    topup_default_cents: 2_500,
    topup_max_cents: 100_000,
    plan_methods: vec![WirePayMethod::Card, WirePayMethod::Wallet],
    topup_methods: vec![
        WirePayMethod::Card,
        WirePayMethod::Wallet,
        WirePayMethod::Invoice,
    ],
    lexe_read_only: false,
    plan_free_months: 0,
    search_micro: None,
    apple: None,
});

/// Signs up, and says the recovery code is saved; returns it.
async fn sign_up(client: &Client, watch: &mut Watch) -> Secret {
    watch.until("start", Watch::started).await;
    client.dispatch(Intent::SignUp {
        password: Secret::new(PASSWORD),
        email: None,
        invite: None,
    });
    watch
        .until("the code", |w| {
            matches!(w.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
    let Some(SessionView::RecoveryCode { code, .. }) = watch.session.clone()
    else {
        unreachable!("Just matched");
    };
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;
    code
}

/// The cloud home that [`sign_up`] made, once the server has its
/// registration, which may come after the account is ready.
async fn cloud_home(platform: &TestPlatform) -> HomeId {
    let registered = |s: &Servers| !s.homes.is_empty();
    servers_hold(platform, "the cloud home's registration", registered).await;
    *platform.servers().homes.keys().next().unwrap()
}

impl TestPlatform {
    fn servers(&self) -> MutexGuard<'_, Servers> {
        self.servers.lock().unwrap()
    }

    /// Holds this device's requests whose URLs end with `url_end`, in place
    /// of any it holds, until [`Self::release`].
    fn hold(&self, url_end: &'static str) {
        *self.own_hold.lock().unwrap() = OwnHold {
            url_end: Some(url_end),
            held: false,
        };
    }

    /// Waits until this device's hold holds a request.
    async fn until_held(&self) {
        let held = async || self.own_hold.lock().unwrap().held;
        poll_until("the held request", held).await;
    }

    /// Lets the requests this device holds go on.
    fn release(&self) {
        *self.own_hold.lock().unwrap() = OwnHold::default();
    }

    /// Holds the next load of `key`: told by the receiver once it is asked,
    /// it waits until the sender is used or dropped.
    fn hold_load(
        &self,
        key: &'static str,
    ) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (asked, asked_rx) = oneshot::channel();
        let (release, release_rx) = oneshot::channel();
        *self.held_load.lock().unwrap() = Some(HeldLoad {
            key,
            asked,
            release: release_rx,
        });
        (asked_rx, release)
    }
}

/// Whether the client shows `home`.
fn shows(home: HomeId) -> impl Fn(&Watch) -> bool {
    move |w| w.homes.iter().any(|h| h.id == home.to_string())
}

/// Signed out, with the device `cleared` or not.
fn signed_out(cleared: bool) -> impl Fn(&Watch) -> bool {
    move |w| match &w.session {
        Some(SessionView::SignedOut { error, .. }) =>
            error.is_none() == cleared,
        _ => false,
    }
}

/// Whether the client said that the disk failed, as [`TestPlatform`] fails.
fn disk_failed(w: &Watch) -> bool {
    w.errors
        .iter()
        .any(|e| e.message.contains("The disk failed"))
}

/// Signed out, saying that the disk failed, as [`TestPlatform`] fails.
fn signed_out_failing(w: &Watch) -> bool {
    match &w.session {
        Some(SessionView::SignedOut { error: Some(e), .. }) =>
            e.message.contains("The disk failed"),
        _ => false,
    }
}

/// Changes the password on `client`'s device from `current` to `new`, and
/// waits until it did.
async fn change_password(
    client: &Client,
    watch: &mut Watch,
    current: &str,
    new: &str,
) {
    client.dispatch(Intent::ChangePassword {
        current: Secret::new(current),
        password: Secret::new(new),
    });
    watch
        .until("password changed", |w| w.password_changed == Some(None))
        .await;
}

/// Signed out, as the account was deleted or reset, with `notice`.
fn forgotten(notice: ErrorView) -> impl Fn(&Watch) -> bool {
    move |w| match &w.session {
        Some(SessionView::SignedOut {
            error: Some(error), ..
        }) => *error == notice,
        _ => false,
    }
}

/// lexe.bot's answer to a recovery code that no account has.
fn no_recovery_account() -> ErrorView {
    let message = "No account has this recovery code";
    ErrorView::new(ErrorKind::RecoveryCode, message)
}

/// The account's replacement of its recovery code, while it is ready.
fn recovery_change(w: &Watch) -> Option<RecoveryChange> {
    match &w.session {
        Some(SessionView::Ready { account }) => account.recovery_change.clone(),
        _ => None,
    }
}

/// The new recovery code shown, and why its last send failed, if it did.
fn new_code(w: &Watch) -> Option<(Secret, Option<ErrorView>)> {
    match recovery_change(w)? {
        RecoveryChange::Showing { code, error, .. } => Some((code, error)),
        _ => None,
    }
}

/// The account's deletion, while it is ready.
fn deletion(w: &Watch) -> Option<&AccountDeletion> {
    match &w.session {
        Some(SessionView::Ready { account }) => account.deletion.as_ref(),
        _ => None,
    }
}

/// A client on another device of the same account, signed in.
async fn sign_in_elsewhere(
    platform: &TestPlatform,
    number: AccountNumber,
) -> (Client, Watch) {
    let (client, watch, _) =
        sign_in_elsewhere_with(platform, number, config()).await;
    (client, watch)
}

/// [`sign_in_elsewhere`], with `config`, and the other device's platform.
async fn sign_in_elsewhere_with(
    platform: &TestPlatform,
    number: AccountNumber,
    config: Config,
) -> (Client, Watch, Arc<TestPlatform>) {
    let platform = another_device(platform);
    let client = Client::new(config, platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    client.dispatch(Intent::SignIn {
        name: number.to_string(),
        password: Secret::new(PASSWORD),
    });
    watch.until("ready", Watch::ready).await;
    (client, watch, platform)
}

/// Another device's platform, of the same servers.
fn another_device(platform: &TestPlatform) -> Arc<TestPlatform> {
    Arc::new(TestPlatform {
        native: NativePlatform::new(Handle::current()),
        servers: platform.servers.clone(),
        full: AtomicBool::new(false),
        leases: Arc::default(),
        clearing: Clearing::default(),
        tabs: OtherTabs::default(),
        written: Mutex::default(),
        late_appends: Mutex::default(),
        held_load: Mutex::default(),
        own_hold: Arc::default(),
        seed_kept: SeedKept::Always,
    })
}

/// How long a test waits for what it expects before it fails. A wait ends
/// once what it waits for holds, so a generous one costs nothing, and this
/// one leaves room for a machine many times slower than a developer's.
const WAIT: Duration = Duration::from_secs(60);
/// How often a wait checks again whether what it waits for holds.
const RECHECK: Duration = Duration::from_millis(10);

/// How long the fake relay holds a client that asks to wait for its home.
const RELAY_WAIT: Duration = Duration::from_millis(500);

/// Waits until `done` holds, checking every [`RECHECK`], for at most
/// [`WAIT`].
async fn poll_until(what: &str, mut done: impl AsyncFnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while !done().await {
        assert!(tokio::time::Instant::now() < deadline, "No {what}");
        tokio::time::sleep(RECHECK).await;
    }
}

/// Waits until the account's log holds `len` records.
async fn log_holds(platform: &TestPlatform, number: AccountNumber, len: usize) {
    let what = format!("log of {len} records");
    poll_until(&what, async || {
        platform.servers().logs.get(&number).map_or(0, Vec::len) >= len
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn signs_up_locks_and_signs_in() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    assert_eq!(
        watch.session,
        Some(SessionView::SignedOut {
            error: None,
            sign_up_unfinished: false,
            keep_unlocked: None,
        })
    );

    client.dispatch(Intent::SignUp {
        password: Secret::new("password1"),
        email: None,
        invite: None,
    });
    watch
        .until("weak password", |w| w.signed_out_with(ErrorKind::Password))
        .await;
    let code = sign_up(&client, &mut watch).await;
    let code = RecoveryCode::from_text(code.expose()).unwrap();
    let number = *platform.servers().accounts.keys().next().unwrap();
    let stored = platform.servers().accounts[&number]
        .recovery
        .as_ref()
        .map(|pair| pair.recovery_id.sha256());
    assert_eq!(stored, Some(code.derive_recovery_id().sha256()));
    // The cloud home is the server's.
    let (_, cloud) = platform.servers().homes.pop_first().unwrap();
    assert_eq!(cloud.kind, HomeKind::Cloud);

    // A restart keeps the account unlocked, where secrets are kept.
    drop(watch);
    drop(client);
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready again", Watch::ready).await;
    watch.until("the models", |w| w.models.len() == 2).await;
    let defaults = watch.models.iter().map(|m| (m.id.as_str(), m.default));
    assert_eq!(
        defaults.collect::<Vec<_>>(),
        [("glm-5.3", false), ("kimi-k3", true)]
    );

    // Locked, it forgets the seed; unlocking takes the password.
    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { error: None, .. }))
        })
        .await;
    client.dispatch(Intent::Unlock {
        password: Secret::new("not the password"),
    });
    watch
        .until("wrong password", |w| {
            matches!(&w.session, Some(SessionView::Locked {
                error: Some(e),
                ..
            }) if e.kind == ErrorKind::BadLogin)
        })
        .await;
    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    watch.until("unlocked", Watch::ready).await;

    // A new password, then signing out and in with it.
    let new_password = "another unusual passphrase, longer";
    client.dispatch(Intent::ChangePassword {
        current: Secret::new(PASSWORD),
        password: Secret::new(new_password),
    });
    watch
        .until("password changed", |w| w.password_changed == Some(None))
        .await;
    client.dispatch(Intent::SignOut);
    watch
        .until("signed out", |w| {
            matches!(
                w.session,
                Some(SessionView::SignedOut {
                    error: None,
                    sign_up_unfinished: false,
                    keep_unlocked: None,
                })
            )
        })
        .await;
    assert_eq!(platform.native.load("account".into()).await.unwrap(), None);

    client.dispatch(Intent::SignIn {
        name: number.to_string(),
        password: Secret::new(PASSWORD),
    });
    let by_number = "Wrong account number or password";
    watch.until("bad login", refused_sign_in(by_number)).await;
    client.dispatch(Intent::SignIn {
        name: number.to_string(),
        password: Secret::new(new_password),
    });
    watch
        .until("stretching", |w| {
            matches!(
                w.session,
                Some(SessionView::Working {
                    step: SessionStep::Stretching,
                    ..
                })
            )
        })
        .await;
    watch.until("signed in", Watch::ready).await;
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
}

/// A lock whose seed can't be deleted, which a restart would open, leaves
/// the account open, saying why; asked again, it locks.
#[tokio::test(start_paused = true)]
async fn a_lock_that_cant_forget_the_seed_stays_open() {
    let (client, platform, mut watch) = signed_up().await;
    let seed_kept = async || {
        let seed = platform.native.load_secret("seed".to_owned()).await;
        seed.unwrap().is_some()
    };
    platform.clearing.forgets_failing.store(1, Ordering::SeqCst);
    client.dispatch(Intent::Lock);
    watch.until("the failure", disk_failed).await;
    assert!(Watch::ready(&watch), "{:?}", watch.session);
    assert!(seed_kept().await);

    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { error: None, .. }))
        })
        .await;
    assert!(!seed_kept().await);
}

/// A lock has lexe.bot end the token it held, and no other: an unlock
/// asked right after it mints another, whose socket opens.
#[tokio::test(start_paused = true)]
async fn a_lock_ends_the_token_it_held() {
    let (client, platform, mut watch) = signed_up().await;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    let (minted, sockets) = {
        let servers = platform.servers();
        (servers.tokens.clone(), servers.live.len())
    };

    client.dispatch(Intent::Lock);
    unlock(&client);
    let ended = |s: &Servers| !s.ended_tokens.is_empty();
    servers_hold(&platform, "the token ended", ended).await;
    let opened = |s: &Servers| s.live.len() > sockets;
    servers_hold(&platform, "a socket again", opened).await;

    let servers = platform.servers();
    let [ended] = servers.ended_tokens.as_slice() else {
        panic!("{:?}", servers.ended_tokens.len());
    };
    assert!(matches!(minted.get(ended), Some(Bearer::Bot(_))));
    assert!(servers.tokens.iter().any(|(token, bearer)| {
        matches!(bearer, Bearer::Bot(_)) && !minted.contains_key(token)
    }));
}

/// A lock while lexe.bot can't be reached locks all the same, its seed
/// gone, and an unlock once it can be mints a new token.
#[tokio::test(start_paused = true)]
async fn a_lock_while_lexe_bot_is_down_locks() {
    let (client, platform, mut watch) = signed_up().await;
    let minted = platform.servers().tokens.clone();
    platform.servers().kill_bot(Down::Unanswered);

    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { error: None, .. }))
        })
        .await;
    let seed = platform.native.load_secret("seed".to_owned()).await;
    assert!(seed.unwrap().is_none());

    platform.servers().bot_down = None;
    unlock(&client);
    watch.until("unlocked", Watch::ready).await;
    let new_token = |s: &Servers| {
        s.tokens.iter().any(|(token, bearer)| {
            matches!(bearer, Bearer::Bot(_)) && !minted.contains_key(token)
        })
    };
    servers_hold(&platform, "a new token", new_token).await;
    assert!(platform.servers().ended_tokens.is_empty());
}

/// Signing out shows signed out only once the device holds nothing of the
/// account, and works on it meanwhile, taking no send. A clear that fails
/// leaves the account open, as a restart opens it, saying why.
#[tokio::test(start_paused = true)]
async fn signs_out_once_the_device_is_clear() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let kept = || platform.native.load("account".to_owned());
    let signed_out = |error: bool| {
        move |w: &Watch| match &w.session {
            Some(SessionView::SignedOut { error: e, .. }) =>
                e.is_some() == error,
            _ => false,
        }
    };

    // While the clear takes its time, the device still holds the account,
    // the session is working on signing out, and a send goes nowhere.
    let number = *platform.servers().accounts.keys().next().unwrap();
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let held = platform.clearing.gate.clone().lock_owned().await;
    client.dispatch(Intent::SignOut);
    watch
        .until("signing out", |w| {
            matches!(
                w.session,
                Some(SessionView::Working {
                    task: SessionTask::SignOut,
                    step: SessionStep::Clearing,
                    ..
                })
            )
        })
        .await;
    client.dispatch(Intent::Send {
        chat: None,
        text: "Too late".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let early = watch.until("signed out early", signed_out(false));
    let early = tokio::time::timeout(Duration::from_millis(300), early);
    assert!(early.await.is_err());
    assert!(kept().await.unwrap().is_some());
    drop(held);
    watch.until("signed out", signed_out(false)).await;
    assert_eq!(kept().await.unwrap(), None);
    assert!(watch.chats.is_empty());
    assert_eq!(platform.servers().logs[&number].len(), 1);

    // A clear that fails leaves it all, and the account open.
    sign_up(&client, &mut watch).await;
    platform.clearing.fails.store(true, Ordering::SeqCst);
    client.dispatch(Intent::SignOut);
    watch.until("the failure", disk_failed).await;
    assert!(Watch::ready(&watch), "{:?}", watch.session);
    assert!(kept().await.unwrap().is_some());
    drop(watch);
    drop(client);

    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready again", Watch::ready).await;
}

/// A sign-out whose clear fails leaves the account as it was, unlocked or
/// locked, saying why, and the password still opens it; asked again, it
/// clears and signs out.
#[tokio::test(start_paused = true)]
async fn a_sign_out_that_cant_clear_stays_as_it_was() {
    let (client, platform, mut watch) = signed_up().await;
    let kept = async || {
        let kept = platform.native.load("account".to_owned()).await;
        kept.unwrap().is_some()
    };
    platform.clearing.fails.store(true, Ordering::SeqCst);

    // Unlocked, it opens again, and mints a token in place of the one that
    // signing out ended.
    let minted = platform.servers().tokens.clone();
    client.dispatch(Intent::SignOut);
    watch.until("the failure", disk_failed).await;
    assert!(Watch::ready(&watch), "{:?}", watch.session);
    assert!(kept().await);
    let new_token = |s: &Servers| {
        s.tokens.iter().any(|(token, bearer)| {
            matches!(bearer, Bearer::Bot(_)) && !minted.contains_key(token)
        })
    };
    servers_hold(&platform, "a new token", new_token).await;
    let ended = platform.servers().ended_tokens.clone();
    assert_eq!(ended.len(), 1);
    assert!(minted.contains_key(&ended[0]));

    // Locked, it stays locked, and unlocks.
    client.dispatch(Intent::Lock);
    let locked = |failed: bool| {
        move |w: &Watch| match &w.session {
            Some(SessionView::Locked { error, .. }) =>
                error.is_some() == failed,
            _ => false,
        }
    };
    watch.until("locked", locked(false)).await;
    client.dispatch(Intent::SignOut);
    watch.until("still locked", locked(true)).await;
    assert!(kept().await);
    unlock(&client);
    watch.until("unlocked", Watch::ready).await;

    // Asked again, it signs out.
    platform.clearing.fails.store(false, Ordering::SeqCst);
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    assert!(!kept().await);
}

/// A sign-out whose clear went through signs out, saying why, though the
/// device's new identity then fails to be kept: the device keeps nothing of
/// the account.
#[tokio::test(start_paused = true)]
async fn signs_out_once_cleared_though_renewing_fails() {
    let (client, platform, mut watch) = signed_up().await;
    platform.clearing.keeps_failing.store(1, Ordering::SeqCst);
    client.dispatch(Intent::SignOut);
    watch
        .until("signed out, saying why", signed_out_failing)
        .await;
    let kept = platform.native.load("account".to_owned()).await;
    assert_eq!(kept.unwrap(), None);
}

/// Signing out has lexe.bot end the device's token, once, while the device
/// still keeps the account.
#[tokio::test(start_paused = true)]
async fn signing_out_ends_the_token_before_the_clear() {
    let (client, platform, mut watch) = signed_up().await;
    let minted = platform.servers().tokens.clone();
    let held = platform.clearing.gate.clone().lock_owned().await;
    client.dispatch(Intent::SignOut);
    let ended = |s: &Servers| !s.ended_tokens.is_empty();
    servers_hold(&platform, "the token ended", ended).await;
    let kept = platform.native.load("account".to_owned()).await;
    assert!(kept.unwrap().is_some());

    drop(held);
    watch.until("signed out", signed_out(true)).await;
    let servers = platform.servers();
    assert_eq!(servers.ended_tokens.len(), 1);
    let ended = &servers.ended_tokens[0];
    assert!(matches!(minted.get(ended), Some(Bearer::Bot(_))));
    assert!(!servers.tokens.contains_key(ended));
}

/// Signing out signs out, saying nothing of it, whether lexe.bot refuses to
/// end the token, as an older one or a token it doesn't know does, can't be
/// reached, or takes too long to answer.
#[tokio::test(start_paused = true)]
async fn signs_out_whatever_ending_the_token_answers() {
    let refuse = |servers: &mut Servers, status, kind| {
        let error = ErrorResponse::new(kind, "Refused");
        servers.refuse_on = Some(("/v1/auth", status, error));
    };
    let cases: [(&str, &dyn Fn(&mut Servers)); 4] = [
        ("older", &|s| refuse(s, 404, BotErrorKind::NotFound)),
        ("unknown", &|s| refuse(s, 401, BotErrorKind::Unauthorized)),
        ("down", &|s| s.kill_bot(Down::Unanswered)),
        ("slow", &|s| s.hold_token_ends = true),
    ];
    for (case, set_up) in cases {
        let (client, platform, mut watch) = signed_up().await;
        set_up(&mut platform.servers());
        client.dispatch(Intent::SignOut);
        watch.until(case, signed_out(true)).await;
        assert!(watch.errors.is_empty(), "{case}: {:?}", watch.errors);
    }
}

/// Deleting the account stretches the password, then asks lexe.bot, while
/// the device keeps all of it; once lexe.bot deletes it, the device forgets
/// it and says so. One deletion runs at a time, and only a refused one is
/// dismissed.
#[tokio::test(start_paused = true)]
async fn deletes_the_account_with_its_password() {
    let (client, platform, mut watch) = signed_up().await;
    let kept = || platform.native.load("account".to_owned());
    let delete = || Intent::DeleteAccount {
        password: Secret::new(PASSWORD),
    };
    let deleting = || {
        client.inner().read(|state| match &state.session {
            crate::client::Session::Ready(account) =>
                account.deletion == Some(AccountDeletion::Deleting),
            _ => false,
        })
    };

    platform.servers().hold_delete = true;
    client.dispatch(delete());
    let at = |at: AccountDeletion| move |w: &Watch| deletion(w) == Some(&at);
    watch
        .until("stretching", at(AccountDeletion::Stretching))
        .await;
    watch.until("deleting", at(AccountDeletion::Deleting)).await;
    client.dispatch(delete());
    client.dispatch(Intent::DismissAccountDeletion);
    assert!(deleting());
    assert!(kept().await.unwrap().is_some());

    platform.servers().hold_delete = false;
    watch
        .until("deleted", forgotten(ErrorView::account_deleted_here(&[])))
        .await;
    assert_eq!(kept().await.unwrap(), None);
    assert_eq!(platform.servers().deleted_accounts.len(), 1);
}

/// A deletion refused for a wrong password or a payment under way leaves
/// the account as it was, saying why until dismissed; once the payment
/// ends, the next goes through.
#[tokio::test(start_paused = true)]
async fn keeps_an_account_whose_deletion_was_refused() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_wallet(plan).await;
    let kept = || platform.native.load("account".to_owned());
    let refused = |error: ErrorView| {
        let refused = AccountDeletion::Refused { error };
        move |w: &Watch| deletion(w) == Some(&refused)
    };

    client.dispatch(Intent::DeleteAccount {
        password: Secret::new("not the password"),
    });
    watch
        .until(
            "wrong",
            refused(ErrorView::new(ErrorKind::BadLogin, "Wrong password")),
        )
        .await;
    client.dispatch(Intent::DismissAccountDeletion);
    watch
        .until("dismissed", |w| w.ready() && deletion(w).is_none())
        .await;

    platform.servers().charge_answer = Some(WireState::Pending);
    top_up_by_wallet(&client);
    let charging = |w: &Watch| payment(w) == Some(&PaymentState::Charging);
    watch.until("charging", charging).await;
    client.dispatch(Intent::DeleteAccount {
        password: Secret::new(PASSWORD),
    });
    let pending = refused(ErrorView::payment_pending());
    watch.until("a payment", pending).await;
    assert!(kept().await.unwrap().is_some());

    platform.servers().payments[0].state = WireState::Paid;
    client.dispatch(Intent::DeleteAccount {
        password: Secret::new(PASSWORD),
    });
    watch
        .until("deleted", forgotten(ErrorView::account_deleted_here(&[])))
        .await;
}

/// lexe.bot's answer that the account was deleted counts as done: after a
/// deletion's lost answer, lexe.bot's next answer forgets the account, and
/// a deletion asked of an account already deleted is done.
#[tokio::test(start_paused = true)]
async fn takes_an_account_already_deleted_as_deleted() {
    let (client, platform, mut watch) = signed_up().await;
    let kept = || platform.native.load("account".to_owned());
    platform.servers().lose_delete_answer = true;
    client.dispatch(Intent::DeleteAccount {
        password: Secret::new(PASSWORD),
    });
    watch
        .until("forgotten", forgotten(ErrorView::account_deleted()))
        .await;
    assert_eq!(kept().await.unwrap(), None);

    // Deleted while this device heard nothing of it.
    let (client, platform, mut watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    platform.servers().deleted_accounts.insert(number);
    client.dispatch(Intent::DeleteAccount {
        password: Secret::new(PASSWORD),
    });
    watch
        .until("deleted", forgotten(ErrorView::account_deleted_here(&[])))
        .await;
}

/// An account deleted elsewhere is forgotten on each device signed in to
/// it, which says so and then asks the server nothing more. Signing in to it
/// again is refused as for a wrong password, as lexe.bot answers, and its
/// recovery code finds no account.
#[tokio::test(start_paused = true)]
async fn forgets_an_account_deleted_elsewhere() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let code = sign_up(&client, &mut watch).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let (other, mut other_watch, other_platform) =
        sign_in_elsewhere_with(&platform, number, config()).await;

    platform.servers().delete_account(number);
    watch
        .until("forgotten", forgotten(ErrorView::account_deleted()))
        .await;
    other_watch
        .until(
            "forgotten elsewhere",
            forgotten(ErrorView::account_deleted()),
        )
        .await;
    for platform in [&platform, &other_platform] {
        let kept = platform.native.load("account".to_owned()).await;
        assert_eq!(kept.unwrap(), None);
    }
    let requests = platform.servers().requests;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(platform.servers().requests, requests);

    other.dispatch(Intent::SignIn {
        name: number.to_string(),
        password: Secret::new(PASSWORD),
    });
    other_watch
        .until("refused", |w| w.signed_out_with(ErrorKind::BadLogin))
        .await;
    client.dispatch(Intent::Recover {
        code,
        password: Secret::new("a brand new passphrase, quite long"),
    });
    watch
        .until("recovering", |w| {
            matches!(
                w.session,
                Some(SessionView::Working {
                    task: SessionTask::Recover,
                    ..
                })
            )
        })
        .await;
    watch
        .until("no account", forgotten(no_recovery_account()))
        .await;
}

/// An account reset elsewhere is forgotten on a device signed in to it,
/// which says when, and asks the server nothing more, whichever way lexe.bot
/// tells it: a refused key, or the close of the live log or of a relay
/// session. The old recovery code then finds no account.
#[tokio::test(start_paused = true)]
async fn forgets_an_account_reset_elsewhere() {
    const AT: u64 = 1_795_000_000;
    let reset = || forgotten(ErrorView::account_reset(Some(AT)));

    // Its key, refused as the device unlocks.
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let code = sign_up(&client, &mut watch).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { .. }))
        })
        .await;
    let key = ed25519::KeyPair::from_seed(&SysRng::new().gen_bytes());
    platform
        .servers()
        .reset_account(number, *key.public_key(), AT);
    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    watch.until("forgotten", reset()).await;
    let kept = platform.native.load("account".to_owned()).await;
    assert_eq!(kept.unwrap(), None);
    let requests = platform.servers().requests;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(platform.servers().requests, requests);

    client.dispatch(Intent::Recover {
        code,
        password: Secret::new("a brand new passphrase, quite long"),
    });
    watch
        .until("refused", forgotten(no_recovery_account()))
        .await;

    // The live log's close.
    let (_client, platform, mut watch) = signed_up().await;
    servers_hold(&platform, "the live log", |s| !s.live.is_empty()).await;
    for (_, socket) in &mut platform.servers().live {
        let _ = socket.try_send(reset_close(AT));
    }
    watch.until("closed live", reset()).await;

    // A relay session's.
    let (client, platform, mut watch) = signed_up().await;
    relay_to_lexebot(&client, &platform).await;
    for (_, socket) in &mut platform.servers().relays {
        let _ = socket.try_send(reset_close(AT));
    }
    watch.until("closed relay", reset()).await;
}

/// The waiting list's calls: the policy says whether signing up needs an
/// invite, and where it does, a join is answered and its links confirm and
/// take off the address, a dead one failing `link_gone`. Where it doesn't,
/// a join fails `signup_open`.
#[tokio::test(start_paused = true)]
async fn joins_the_waiting_list() {
    let (client, platform) = client();
    let kind = |e: ErrorView| e.kind;
    let join = |email: &str| client.join_waitlist(email.to_owned());
    assert_eq!(client.signup_policy().await, Ok(SignupPolicy::Open));
    let open = Err(ErrorKind::SignupOpen);
    assert_eq!(join(EMAIL).await.map_err(kind), open);

    platform.servers().invite = Some("Let me in".to_owned());
    assert_eq!(client.signup_policy().await, Ok(SignupPolicy::InviteOnly));
    assert_eq!(join("nobody").await.map_err(kind), Err(ErrorKind::Email));
    join(EMAIL).await.unwrap();
    let confirm = |token: String| client.confirm_waitlist(Secret::new(token));
    let leave = |token: String| client.leave_waitlist(Secret::new(token));
    let gone = Err(ErrorKind::LinkGone);
    assert_eq!(confirm("confirm:x".to_owned()).await.map_err(kind), gone);
    confirm(format!("confirm:{EMAIL}")).await.unwrap();
    assert_eq!(platform.servers().waitlist, [(EMAIL.to_owned(), true)]);
    leave(format!("leave:{EMAIL}")).await.unwrap();
    assert!(platform.servers().waitlist.is_empty());
    assert_eq!(leave(format!("leave:{EMAIL}")).await.map_err(kind), gone);
}

/// lexe.bot mails links for an address only if an account has it, and a
/// link says what it does until it is used, once. A reset gives the
/// account new keys under the new password, shown with a new recovery
/// code, and its log starts again, of the next epoch, with the cloud
/// home's record alone; the device keeps the account's email once it reads
/// it. A renewal link stops the plan's renewal.
#[tokio::test(start_paused = true)]
async fn resets_an_account_by_a_mailed_link() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let (code, number) =
        signed_up_with_email(&client, &platform, &mut watch).await;
    platform.servers().plan = Some(active_plan(true));
    let kind = |e: ErrorView| e.kind;
    let gone = Some(ErrorKind::LinkGone);
    let look = |token: &str| client.look_at_link(Secret::new(token));

    // Asked for an address no account has, or one that isn't one.
    let ask = |email: &str| client.ask_reset(email.to_owned());
    assert_eq!(ask("nobody@example.com").await, Ok(()));
    assert_eq!(ask("nobody").await.map_err(kind), Err(ErrorKind::Email));
    assert!(platform.servers().links.is_empty());
    ask(EMAIL).await.unwrap();
    let [reset, renewal] = {
        let servers = platform.servers();
        let token = |i: usize| servers.links[i].token.clone();
        [token(0), token(1)]
    };

    // Looked at twice, the reset link is still good.
    for _ in 0..2 {
        let link = look(&reset).await.unwrap();
        assert_eq!(link.purpose, LinkPurpose::Reset);
        assert_eq!((link.account, link.renewal), (number.to_string(), None));
    }
    assert_eq!(look("unknown").await.err().map(kind), gone);

    // The renewal link.
    let link = look(&renewal).await.unwrap();
    assert_eq!(link.purpose, LinkPurpose::StopRenewal);
    let renews = RenewalView {
        renews: true,
        paid_until: Some(1_802_592_000),
    };
    assert_eq!(link.renewal, Some(renews));
    let stop = || client.stop_renewal(Secret::new(&renewal));
    let stopped = RenewalView {
        renews: false,
        ..renews
    };
    assert_eq!(stop().await, Ok(stopped));
    assert!(!platform.servers().plan.as_ref().unwrap().renews);
    assert_eq!(stop().await.err().map(kind), gone);
    assert_eq!(look(&renewal).await.err().map(kind), gone);

    // The reset.
    let password = || Secret::new("a brand new passphrase, quite long");
    client.reset(Secret::new(&reset), password()).await.unwrap();
    watch
        .until("the new code", |w| match &w.session {
            Some(SessionView::RecoveryCode {
                account, code: new, ..
            }) => *account == number.to_string() && *new != code,
            _ => false,
        })
        .await;
    watch
        .until("the email read", |w| match &w.session {
            Some(SessionView::RecoveryCode { email, .. }) =>
                email.as_deref() == Some(EMAIL),
            _ => false,
        })
        .await;
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;
    assert_eq!(platform.servers().epochs.read, 1);
    log_holds(&platform, number, 1).await;
    let kept = async || kept_email(&platform).await.as_deref() == Some(EMAIL);
    poll_until("the email kept", kept).await;
    poll_until("the home's record seen", async || {
        let made = platform.native.load(Ctx::MADE_HOME.to_owned()).await;
        made.unwrap().is_none()
    })
    .await;
    assert_eq!(platform.servers().logs[&number].len(), 1);
    let used = client.reset(Secret::new(&reset), password()).await;
    assert_eq!(used.err().map(kind), gone);

    // The new password signs in.
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    client.dispatch(Intent::SignIn {
        name: number.to_string(),
        password: password(),
    });
    watch.until("signed in", Watch::ready).await;
}

/// A reset whose answer was lost after it went through is finished by the
/// same password, sent again, which finds it done. The device, locked on
/// another account, keeps that account until lexe.bot answers, and then
/// keeps the reset account in its place; the log gets the cloud home's
/// record once, after the replica reads the log's epoch. The account's
/// other device is told of the reset.
#[tokio::test(start_paused = true)]
async fn finishes_a_reset_whose_answer_was_lost() {
    let (owner, platform) = client();
    let mut owner_watch = Watch::new(&owner);
    let (_, number) =
        signed_up_with_email(&owner, &platform, &mut owner_watch).await;
    let device = another_device(&platform);
    let client = Client::new(config(), device.clone()).unwrap();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { .. }))
        })
        .await;
    let kept = || device.native.load("account".to_owned());
    let held = kept().await.unwrap();

    client.ask_reset(EMAIL.to_owned()).await.unwrap();
    let token = Secret::new(&platform.servers().links[0].token);
    let password = || Secret::new("a brand new passphrase, quite long");
    platform.servers().lose_reset_answer = true;
    let lost = client.reset(token.clone(), password()).await;
    assert_eq!(lost.map_err(|e| e.kind), Err(ErrorKind::Network));
    assert_eq!(kept().await.unwrap(), held);
    owner_watch
        .until("told", |w| w.signed_out_with(ErrorKind::AccountReset))
        .await;

    client.reset(token, password()).await.unwrap();
    watch
        .until("the code", |w| match &w.session {
            Some(SessionView::RecoveryCode { account, .. }) =>
                *account == number.to_string(),
            _ => false,
        })
        .await;
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;
    log_holds(&platform, number, 1).await;
    poll_until("the home's record seen", async || {
        let made = device.native.load(Ctx::MADE_HOME.to_owned()).await;
        made.unwrap().is_none()
    })
    .await;
    assert_eq!(platform.servers().logs[&number].len(), 1);
}

/// Where two clients of one device's storage can hold the lease at once, a
/// reset in one ends the other's session alone: the other reads, just
/// before it would clear, that the device keeps an account other than the
/// one it opened, so it shows the reset account and clears nothing.
#[tokio::test(start_paused = true)]
async fn keeps_an_account_reset_by_another_client() {
    let (first, platform) = client();
    let mut first_watch = Watch::new(&first);
    let (_, number) =
        signed_up_with_email(&first, &platform, &mut first_watch).await;
    first_watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    let tab = Arc::new(TestPlatform {
        native: platform.native.clone(),
        servers: platform.servers.clone(),
        full: AtomicBool::new(false),
        leases: Arc::default(),
        clearing: Clearing::default(),
        tabs: OtherTabs::default(),
        written: Mutex::default(),
        late_appends: Mutex::default(),
        held_load: Mutex::default(),
        own_hold: Arc::default(),
        seed_kept: SeedKept::Always,
    });
    let second = Client::new(config(), tab).unwrap();
    let mut second_watch = Watch::new(&second);
    second_watch.until("ready", Watch::ready).await;

    // The first client's read before its clear waits for the reset.
    let (asked, release) = platform.hold_load(Ctx::ACCOUNT);
    second.ask_reset(EMAIL.to_owned()).await.unwrap();
    let token = Secret::new(&platform.servers().links[0].token);
    let password = Secret::new("a brand new passphrase, quite long");
    second.reset(token, password).await.unwrap();
    tokio::time::timeout(WAIT, asked).await.unwrap().unwrap();
    drop(release);

    // It ends its session, and opens the account anew.
    let reconnecting = Cell::new(false);
    first_watch
        .until("open again", |w| {
            assert!(!w.signed_out_with(ErrorKind::AccountReset), "Cleared");
            let sync = w.sync();
            if sync == Some(&SyncState::Connecting) {
                reconnecting.set(true);
            }
            reconnecting.get() && sync == Some(&SyncState::Live)
        })
        .await;
    let kept = platform.native.load(Ctx::ACCOUNT.to_owned()).await.unwrap();
    let kept = serde_json::from_slice::<StoredAccount>(&kept.unwrap());
    let reset = platform.servers().accounts[&number].sealed_seed.clone();
    assert!(kept.unwrap().sealed_seed == reset);
}

/// A device that locks keeps a deleted account until it unlocks: lexe.bot's
/// refusals of the session that ended forget nothing, and its first of the
/// next does.
#[tokio::test(start_paused = true)]
async fn learns_of_a_deletion_once_unlocked() {
    let (client, platform, mut watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let kept = || platform.native.load("account".to_owned());
    let locked_with = |kind: Option<ErrorKind>| {
        move |w: &Watch| match &w.session {
            Some(SessionView::Locked { error, .. }) =>
                error.as_ref().map(|e| e.kind) == kind,
            _ => false,
        }
    };

    // A new password, sent as the account is deleted and the device locks,
    // is refused for the session that ended.
    platform.servers().hold_password = true;
    client.dispatch(Intent::ChangePassword {
        current: Secret::new(PASSWORD),
        password: Secret::new("another long and unusual passphrase"),
    });
    platform.servers().delete_account(number);
    client.dispatch(Intent::Lock);
    platform.servers().hold_password = false;
    watch.until("locked", locked_with(None)).await;

    // The intents' task ran all it had once it refuses a wrong password.
    client.dispatch(Intent::Unlock {
        password: Secret::new("not the password"),
    });
    watch
        .until("still locked", locked_with(Some(ErrorKind::BadLogin)))
        .await;
    assert!(kept().await.unwrap().is_some());

    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    watch
        .until("forgotten", forgotten(ErrorView::account_deleted()))
        .await;
    assert_eq!(kept().await.unwrap(), None);
}

/// Each of a session's requests, whatever task makes it, goes through the
/// lexe.bot API that acts on a deletion, so a refusal of any one as deleted
/// forgets the account. So does the close of the live log or of a relay
/// session as deleted.
#[tokio::test(start_paused = true)]
async fn acts_on_a_deletion_whichever_request_learns_it() {
    type Trigger = fn(HomeId) -> Vec<Intent>;
    let relock: Trigger = |_| {
        let password = Secret::new(PASSWORD);
        vec![Intent::Lock, Intent::Unlock { password }]
    };
    let top_up: Trigger = |_| {
        let by = PayWith::Invoice;
        vec![Intent::BuyCredits { cents: 2_500, by }]
    };
    let cases: [(&str, Trigger); 12] = [
        ("/v1/auth", relock),
        ("/v1/log/read", relock),
        ("/v1/account", relock),
        ("/v1/models", relock),
        ("/v1/log/append", |_| {
            let text = "Hello".to_owned();
            vec![Intent::Send {
                chat: None,
                text,
                model: None,
                effort: None,
                names_effort: false,
                attachments: Vec::new(),
                bot: None,
            }]
        }),
        ("/v1/credits", |_| vec![Intent::OpenCredits]),
        ("/v1/account/password", |_| {
            vec![Intent::ChangePassword {
                current: Secret::new(PASSWORD),
                password: Secret::new("another long and unusual passphrase"),
            }]
        }),
        ("/v1/homes/", |home| {
            vec![Intent::Wake {
                home: home.to_string(),
            }]
        }),
        ("/v1/topups", top_up),
        ("/v1/payments/", top_up),
        ("/v1/plan/portal", |_| vec![Intent::OpenPortal]),
        ("/v1/wallets/", |_| vec![connect_by(ConnectHow::Lexe)]),
    ];
    let refused = cases.map(async |(route, trigger)| {
        let (client, platform, mut watch) = signed_up_to_top_up().await;
        let home = cloud_home(&platform).await;
        watch.until("the cloud home", shows(home)).await;
        platform.servers().gone_on = Some(route);
        for intent in trigger(home) {
            client.dispatch(intent);
        }
        watch
            .until(route, forgotten(ErrorView::account_deleted()))
            .await;
    });
    futures_util::future::join_all(refused).await;

    // The live log's socket.
    let (_client, platform, mut watch) = signed_up().await;
    servers_hold(&platform, "the live log", |s| !s.live.is_empty()).await;
    for (_, socket) in &mut platform.servers().live {
        let _ = socket.try_send(deleted_close());
    }
    watch
        .until("closed live", forgotten(ErrorView::account_deleted()))
        .await;

    // A relay session's.
    let (client, platform, mut watch) = signed_up().await;
    relay_to_lexebot(&client, &platform).await;
    for (_, socket) in &mut platform.servers().relays {
        let _ = socket.try_send(deleted_close());
    }
    watch
        .until("closed relay", forgotten(ErrorView::account_deleted()))
        .await;
}

/// Each request to lexe.bot, each of its sockets' first message, and each
/// session's `Auth` say what the client is. No request to lexe.cloud does.
#[tokio::test(start_paused = true)]
async fn names_itself_to_lexe_bot_alone() {
    let (client, platform, _watch) = signed_up().await;
    servers_hold(&platform, "the live log", |s| !s.live.is_empty()).await;
    // A wake asks lexe.cloud for the cloud home's desktop.
    let home = *platform.servers().homes.keys().next().unwrap();
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    relay_to_lexebot(&client, &platform).await;
    let authed = |s: &Servers| s.clients.iter().any(|(at, _)| at == "auth");
    servers_hold(&platform, "the session's auth", authed).await;

    // Sockets and sessions are lexe.bot's, and named by route.
    let this = Some(config().software);
    let servers = platform.servers();
    let mut to_cloud = 0;
    for (at, client) in &servers.clients {
        let cloud =
            at.starts_with("http") && !at.starts_with("http://bot.test");
        to_cloud += u32::from(cloud);
        let expected = if cloud { None } else { this.clone() };
        assert_eq!(*client, expected, "{at}");
    }
    assert!(to_cloud > 0);
    for at in ["/v1/log/live", "/v1/relay", "auth"] {
        assert!(servers.clients.iter().any(|(said, _)| said == at), "{at}");
    }
}

/// Told by lexe.bot that it is too old, by a route's refusal or a socket's
/// close, the client stops: it shows lexe.bot's words in place of the
/// account, and asks nothing more, whatever the user does. Started again,
/// it opens the account the device kept.
#[tokio::test(start_paused = true)]
async fn stops_once_told_to_update() {
    // A route's refusal.
    let (client, platform, mut watch) = signed_up().await;
    let too_old = ErrorResponse::new(BotErrorKind::UpdateRequired, TOO_OLD);
    platform.servers().refuse_on = Some(("/v1/credits", 426, too_old));
    client.dispatch(Intent::OpenCredits);
    stays_stopped(&client, &platform, &mut watch, TOO_OLD).await;

    // The live log's close.
    let (client, platform, mut watch) = signed_up().await;
    servers_hold(&platform, "the live log", |s| !s.live.is_empty()).await;
    for (_, socket) in &mut platform.servers().live {
        let _ = socket.try_send(too_old_close());
    }
    stays_stopped(&client, &platform, &mut watch, TOO_OLD).await;

    // A relay session's.
    let (client, platform, mut watch) = signed_up().await;
    relay_to_lexebot(&client, &platform).await;
    for (_, socket) in &mut platform.servers().relays {
        let _ = socket.try_send(too_old_close());
    }
    stays_stopped(&client, &platform, &mut watch, TOO_OLD).await;

    drop(watch);
    drop(client);
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready again", Watch::ready).await;
}

/// Told by lexe.bot that the account's log is of another epoch than its
/// replica's, by the live socket's first frame, a read or a refused append,
/// the client stops as one too old does, and says the account was reset.
/// Its replica stays as it was, byte for byte, and it takes nothing more of
/// the log.
#[tokio::test(start_paused = true)]
async fn stops_on_a_log_of_another_epoch() {
    #[derive(Debug)]
    enum Met {
        Live,
        Read,
        Append,
    }
    for met in [Met::Live, Met::Read, Met::Append] {
        let (client, platform, mut watch) = signed_up().await;
        let writer = Writer::of(&client);
        servers_hold(&platform, "the live log", |s| !s.live.is_empty()).await;
        // The home shows before the replica keeps the log's echo of it.
        poll_until("the cloud home in the replica", async || {
            let last = platform.native.last_log().await.unwrap();
            last.is_some_and(|last| last.seq == 1)
        })
        .await;
        let replica = async || {
            let native = &platform.native;
            let log = native.load_log(0, u32::MAX, usize::MAX).await.unwrap();
            let stamp = native.load("replica".into()).await.unwrap();
            (log, stamp)
        };
        let before = replica().await;
        let logged = |s: &Servers| s.logs[&writer.account].len();
        let logged_before = logged(&platform.servers());

        {
            let mut servers = platform.servers();
            match met {
                Met::Live => servers.epochs.live = 1,
                Met::Read => servers.epochs.read = 1,
                Met::Append => servers.epochs.append = 1,
            }
            // Closed, so the sync reads the log as it connects again.
            if !matches!(met, Met::Append) {
                servers.live.clear();
            }
        }
        if let Met::Append = met {
            client.dispatch(Intent::Send {
                chat: None,
                text: "Unsent".to_owned(),
                model: None,
                effort: None,
                names_effort: false,
                attachments: Vec::new(),
                bot: None,
            });
        }
        watch.until("told", |w| told(w, Outdated::RESET)).await;

        // Another device's record, which the client doesn't take.
        let chat = ChatId::from_rng(&mut SysRng::new());
        let body = Body::Delete { chat };
        writer.write(&mut platform.servers(), Writer::device(), body);
        stays_stopped(&client, &platform, &mut watch, Outdated::RESET).await;
        assert_eq!(replica().await, before, "{met:?}");
        assert_eq!(logged(&platform.servers()), logged_before + 1, "{met:?}");
    }
}

/// A replica that a build before epochs kept, with no stamp or with the
/// stamp it wrote on a rebuild, is of epoch 0 and keeps its records.
#[tokio::test(start_paused = true)]
async fn a_replica_kept_before_epochs_is_of_epoch_0() {
    for stamp in [None, Some(r#"{"version":1,"mark":null}"#)] {
        let (client, platform, watch) = signed_up().await;
        poll_until("the replica", async || {
            platform.native.last_log().await.unwrap().is_some()
        })
        .await;
        drop(watch);
        drop(client);

        // Read with lexe.bot down, it has only the replica to go by.
        let kept = stamp.map(|stamp| stamp.as_bytes().to_vec());
        platform.native.store("replica".into(), kept).await.unwrap();
        platform.servers().kill_bot(Down::Unanswered);
        let client = Client::new(config(), platform.clone()).unwrap();
        let mut watch = Watch::new(&client);
        watch.until("ready", Watch::ready).await;
        let read = client.inner().read(|state| {
            let model = &state.session.account()?.state.model;
            Some((model.epoch(), model.seq()))
        });
        assert_eq!(read, Some((Some(0), 1)), "{stamp:?}");
    }
}

/// An empty replica, as a sign-in's, takes the epoch of the log it first
/// reads: it keeps it, appends in it, and holds it after a restart.
#[tokio::test(start_paused = true)]
async fn an_empty_replica_takes_the_epoch_it_reads() {
    let (client, mut watch, platform, writer) = signed_in_at(3).await;
    let home = *platform.servers().homes.keys().next().unwrap();
    watch.until("the cloud home", shows(home)).await;
    let stamp = async || {
        let stamp = platform.native.load("replica".into()).await.unwrap();
        serde_json::from_slice::<Value>(&stamp.unwrap()).unwrap()
    };
    assert_eq!(stamp().await["epoch"], 3);
    assert_eq!(log_epoch(&client), Some(3));

    let send = |client: &Client, text: &str| {
        client.dispatch(Intent::Send {
            chat: None,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        })
    };
    send(&client, "Before");
    log_holds(&platform, writer.account, 2).await;
    drop(watch);
    drop(client);

    // Restarted with lexe.bot down, it has only the stamp to go by.
    platform.servers().kill_bot(Down::Unanswered);
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready again", Watch::ready).await;
    assert_eq!(log_epoch(&client), Some(3));
    platform.servers().bot_down = None;
    let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
    watch.until("live", live).await;
    send(&client, "After");
    log_holds(&platform, writer.account, 3).await;

    assert_eq!(stamp().await["epoch"], 3);
    let model = writer.read(&platform.servers());
    let requests = model.pending(&home).map(|pending| &pending.request);
    let texts = requests.filter_map(|request| match request {
        Request::NewChat { text, .. } => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(texts.collect::<Vec<_>>(), ["Before", "After"]);
    assert_eq!(model.dropped().count, 0);
}

/// A record of another epoch than the replica's, though its writer signed
/// it, is dropped as not of the log: in a replica of the epoch it was
/// signed up in, and in one that took its epoch from its first read.
#[tokio::test(start_paused = true)]
async fn drops_a_record_of_another_epoch() {
    for adopted in [false, true] {
        let (client, platform) = match adopted {
            false => {
                let (client, platform, _) = signed_up().await;
                (client, platform)
            }
            true => {
                let (client, _, platform, _) = signed_in_at(3).await;
                (client, platform)
            }
        };
        let writer = Writer::of(&client);
        let epoch = platform.servers().epochs.read;
        let chat = ChatId::from_rng(&mut SysRng::new());
        let body = Body::Delete { chat };
        let seq = {
            let mut servers = platform.servers();
            writer.write_in(&mut servers, epoch + 1, Writer::device(), body);
            servers.logs[&writer.account].len() as u64
        };

        poll_until("the record dropped", async || {
            client.inner().read(|state| {
                let model = &state.session.account()?.state.model;
                let last = model.dropped().last.back().copied();
                Some(last == Some((seq, DropCause::Epoch)))
            }) == Some(true)
        })
        .await;
        assert_eq!(log_epoch(&client), Some(epoch), "adopted: {adopted}");
    }
}

/// A device signed in to an account whose log is of `epoch`, as after a
/// reset, its replica empty until it reads the log: the client, its watch
/// and platform, and the log's writer.
async fn signed_in_at(
    epoch: u32,
) -> (Client, Watch, Arc<TestPlatform>, Writer) {
    let (client, platform, watch) = signed_up().await;
    let writer = Writer::of(&client);
    drop(watch);
    drop(client);
    writer.reset_to(&mut platform.servers(), epoch);
    let (client, watch, platform) =
        sign_in_elsewhere_with(&platform, writer.account, config()).await;
    (client, watch, platform, writer)
}

/// The epoch of `client`'s model of the log.
fn log_epoch(client: &Client) -> Option<u32> {
    client
        .inner()
        .read(|state| state.session.account()?.state.model.epoch())
}

/// Waits until the client shows that it must be updated, saying `message`,
/// then checks that it asks nothing more for an hour of the test's clock,
/// though the user acts.
async fn stays_stopped(
    client: &Client,
    platform: &TestPlatform,
    watch: &mut Watch,
    message: &str,
) {
    watch.until("told to update", |w| told(w, message)).await;

    let asked = platform.servers().requests;
    client.dispatch(Intent::OpenCredits);
    client.dispatch(Intent::Lock);
    tokio::time::sleep(Duration::from_secs(60 * 60)).await;
    assert_eq!(platform.servers().requests, asked);
}

/// Whether the client shows that it must be updated, saying `message`.
fn told(watch: &Watch, message: &str) -> bool {
    matches!(
        &watch.session,
        Some(SessionView::UpdateRequired { message: said }) if said == message
    )
}

/// A refusal with a code this version doesn't know shows lexe.bot's words,
/// and is retried as any refusal of its status is: a charge of the wallet
/// is asked again only after a 5xx, and the log is read again after either.
#[tokio::test(start_paused = true)]
async fn takes_an_unknown_code_by_its_status() {
    let words = ErrorView::new(ErrorKind::Other, "Its words");
    let unconfirmed = PaymentState::Unconfirmed { cant_check: false };
    let failed = PaymentState::failed(words.clone());
    for (status, asks, shown) in [(409, 1, failed), (503, 3, unconfirmed)] {
        let plan = Some(active_plan(true));
        let (client, platform, mut watch) = signed_up_with_wallet(plan).await;
        let refusal = ("/v1/topups", status, unknown_refusal());
        platform.servers().refuse_on = Some(refusal);
        top_up_by_wallet(&client);
        watch.until("refused", |w| payment(w) == Some(&shown)).await;
        let servers = platform.servers();
        let topups = servers.urls.iter().filter(|u| u.ends_with("/v1/topups"));
        assert_eq!(topups.count(), asks, "{status}");
        assert_eq!(servers.charges, 0);
    }

    for status in [409, 503] {
        let (_client, platform, mut watch) = signed_up().await;
        servers_hold(&platform, "the live log", |s| !s.live.is_empty()).await;
        {
            let mut servers = platform.servers();
            let refusal = ("/v1/log/read", status, unknown_refusal());
            servers.refuse_on = Some(refusal);
            // Closed, so the sync reads the log as it connects again.
            servers.live.clear();
        }
        let offline = |w: &Watch| match w.sync() {
            Some(SyncState::Offline { error }) => *error == words,
            _ => false,
        };
        watch.until("offline", offline).await;

        platform.servers().refuse_on = None;
        let live = |w: &Watch| matches!(w.sync(), Some(SyncState::Live));
        watch.until("live again", live).await;
    }
}

/// While lexe.bot can't be reached, whether nothing answers or the proxy
/// in front of it does, the sync says it tries again, and a sign-in says to
/// try again, in words that name lexe.bot and nothing of the network.
#[tokio::test(start_paused = true)]
async fn says_lexe_bot_cant_be_reached_in_plain_words() {
    let unreachable = |words| ErrorView::new(ErrorKind::Network, words);
    let retrying = unreachable("Can't reach lexe.bot. Trying again.");
    let refused = Some(unreachable("Can't reach lexe.bot. Try again."));
    for down in [Down::Unanswered, Down::Proxied] {
        let (_client, platform, mut watch) = signed_up().await;
        platform.servers().kill_bot(down);
        let offline = |w: &Watch| match w.sync() {
            Some(SyncState::Offline { error }) => *error == retrying,
            _ => false,
        };
        watch.until("offline", offline).await;

        let (client, platform) = client();
        let mut watch = Watch::new(&client);
        watch.until("start", Watch::started).await;
        platform.servers().kill_bot(down);
        client.dispatch(sign_in_as(EMAIL, PASSWORD));
        let signed_out = |w: &Watch| match &w.session {
            Some(SessionView::SignedOut { error, .. }) => *error == refused,
            _ => false,
        };
        watch.until("the sign-in refused", signed_out).await;
    }
}

/// While lexe.bot can't be reached, the sync stays offline, with its words,
/// through each try it makes, and goes live once a try succeeds.
#[tokio::test(start_paused = true)]
async fn stays_offline_while_the_sync_tries_again() {
    let (_client, platform, mut watch) = signed_up().await;
    platform.servers().kill_bot(Down::Unanswered);
    let offline =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Offline { .. }));
    watch.until("offline", offline).await;
    let tries = || {
        let servers = platform.servers();
        let reads = servers.unanswered.iter();
        reads.filter(|url| url.contains("/log/read")).count()
    };
    let before = tries();
    // Tries 1, 2, 4 and 8 s apart, give or take half, in 20 s.
    let left = Cell::new(false);
    let watching = watch.until("nothing", |w| {
        left.set(left.get() || !offline(w));
        false
    });
    let _ = tokio::time::timeout(Duration::from_secs(20), watching).await;
    assert!(tries() >= before + 3, "{} tries", tries() - before);
    assert!(!left.get());

    platform.servers().bot_down = None;
    let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
    watch.until("live", live).await;
}

/// While lexe.bot can't be reached, no home is failed or unreachable for
/// it: an open session's home shows connecting as the session tries again,
/// and a wake that lexe.bot's absence ends leaves the home asleep, as it
/// was, through each try of the session that the wake opened.
#[tokio::test(start_paused = true)]
async fn fails_no_home_for_lexe_bots_absence() {
    let failed = |home: HomeId| {
        move |w: &Watch| {
            let found = w.homes.iter().find(|h| h.id == home.to_string());
            found.is_some_and(|h| {
                matches!(
                    h.state,
                    HomeState::Failed { .. } | HomeState::Unreachable { .. }
                )
            })
        }
    };
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    lexebot_up(&platform, &client, home);
    watch.until("online", state_is(home, ONLINE)).await;
    platform.servers().kill_bot(Down::Unanswered);
    let connecting = state_is(home, HomeState::Connecting);
    watch.until("connecting", &connecting).await;
    // The session tries again twice in 3 s, and fails each time.
    let seen = Cell::new(false);
    let watching = watch.until("nothing", |w| {
        seen.set(seen.get() || failed(home)(w));
        false
    });
    let _ = tokio::time::timeout(Duration::from_secs(3), watching).await;
    assert!(!seen.get());
    assert!(connecting(&watch));

    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().hold_wakes = true;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let placing = HomeState::Waking {
        step: WakeStep::Placing,
    };
    watch.until("waking", state_is(home, placing)).await;
    {
        let mut servers = platform.servers();
        servers.kill_bot(Down::Unanswered);
        servers.hold_wakes = false;
    }
    watch
        .until("asleep", |w| {
            seen.set(seen.get() || failed(home)(w));
            state_is(home, HomeState::Asleep)(w)
        })
        .await;
    // The wake's session tries again in 3 s, and fails each time.
    let asleep = Cell::new(true);
    let watching = watch.until("nothing", |w| {
        seen.set(seen.get() || failed(home)(w));
        asleep.set(asleep.get() && state_is(home, HomeState::Asleep)(w));
        false
    });
    let _ = tokio::time::timeout(Duration::from_secs(3), watching).await;
    assert!(!seen.get());
    assert!(asleep.get(), "{:#?}", watch.homes);
}

/// Once lexe.bot is back, a wake its absence ended is made again if a send
/// waits on the home, and the home comes up to answer it. One that nobody
/// waits on is not, and the home stays asleep.
#[tokio::test(start_paused = true)]
async fn wakes_again_for_a_send_once_lexe_bot_is_back() {
    for sent in [true, false] {
        let (client, platform, mut watch) = signed_up_with_credit().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        platform.servers().hold_wakes = true;
        client.dispatch(match sent {
            true => Intent::Send {
                chat: None,
                text: "Hi".to_owned(),
                model: None,
                effort: None,
                names_effort: false,
                attachments: Vec::new(),
                bot: None,
            },
            false => Intent::Wake {
                home: home.to_string(),
            },
        });
        let waking = |w: &Watch| {
            let found = w.homes.iter().find(|h| h.id == home.to_string());
            found.is_some_and(|h| matches!(h.state, HomeState::Waking { .. }))
        };
        watch.until("waking", waking).await;
        {
            let mut servers = platform.servers();
            servers.kill_bot(Down::Unanswered);
            servers.hold_wakes = false;
        }
        watch
            .until("asleep", state_is(home, HomeState::Asleep))
            .await;

        platform.servers().bot_down = None;
        let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
        watch.until("live", live).await;
        if !sent {
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert!(platform.servers().provisioned.is_empty());
            assert!(state_is(home, HomeState::Asleep)(&watch));
            continue;
        }
        provisioned(&platform, 1).await;
        lexebot_up(&platform, &client, home);
        watch.until("online", state_is(home, ONLINE)).await;
    }
}

/// A home's first session, with no failure behind it, shows connecting
/// until it opens.
#[tokio::test(start_paused = true)]
async fn shows_a_first_session_connecting() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    lexebot_up(&platform, &client, home);
    let online = |state: &HomeState| matches!(state, HomeState::Online { .. });
    let shown = shown_until(&mut watch, home, online).await;
    let [.., before, _] = shown.as_slice() else {
        panic!("Online at once: {shown:?}");
    };
    assert_eq!(*before, HomeState::Connecting, "{shown:?}");
}

/// A session that lexe.bot's absence left waiting to try again tries at once
/// when a read lists its home connected, not after its wait.
#[tokio::test(start_paused = true)]
async fn a_session_tries_again_once_lexe_bot_is_back() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    lexebot_up(&platform, &client, home);
    watch.until("online", state_is(home, ONLINE)).await;
    platform.servers().kill_bot(Down::Unanswered);
    watch
        .until("connecting", state_is(home, HomeState::Connecting))
        .await;
    // Long enough that the session waits 30 s or more to try again.
    tokio::time::sleep(Duration::from_secs(120)).await;

    platform.servers().bot_down = None;
    let online = watch.until("online", state_is(home, ONLINE));
    tokio::time::timeout(Duration::from_secs(1), online)
        .await
        .expect("Online at once");
}

/// A home whose session closes as lexe.bot restarts, and whose `lexebot`
/// joins the relay again only after its session's first try since was
/// refused, shows connecting until it is online, never asleep, with no read
/// of the homes to say it is up: whether the relay held that try or refused
/// it at once, and however long lexe.bot was away.
#[tokio::test(start_paused = true)]
async fn a_home_that_rejoins_after_lexe_bot_restarts_shows_online() {
    let cases = [
        (false, Duration::ZERO),
        (true, Duration::ZERO),
        (false, Duration::from_secs(10)),
    ];
    for (old_relay, away) in cases {
        let (client, platform, mut watch) = signed_up().await;
        let (home, tries) =
            lose_the_relay(&client, &platform, &mut watch).await;
        platform.servers().old_relay = old_relay;
        tokio::time::sleep(away).await;
        platform.servers().bot_down = None;

        let tried = |s: &Servers| s.relayed[&home] > tries;
        servers_hold(&platform, "a try", tried).await;
        tokio::time::sleep(RELAY_WAIT + Duration::from_millis(100)).await;
        lexebot_up(&platform, &client, home);
        let online = |s: &HomeState| matches!(s, HomeState::Online { .. });
        let done = |s: &HomeState| online(s) || asleep(s);
        let shown = shown_until(&mut watch, home, done).await;
        let case = (old_relay, away);
        assert!(!shown.iter().any(asleep), "{case:?}: {shown:?}");
    }
}

/// A home whose session closes as lexe.bot restarts, and whose `lexebot`
/// never joins the relay again, is tried for a while, then shows asleep, as
/// a cloud home not up does, with no failure's words.
#[tokio::test(start_paused = true)]
async fn a_home_that_does_not_rejoin_shows_asleep_unfailed() {
    let (client, platform, mut watch) = signed_up().await;
    let (home, tries) = lose_the_relay(&client, &platform, &mut watch).await;
    platform.servers().bot_down = None;

    let shown = shown_until(&mut watch, home, asleep).await;
    let quiet = |s: &HomeState| {
        !failed(s) && !matches!(s, HomeState::Unreachable { .. })
    };
    assert!(shown.iter().all(quiet), "{shown:?}");
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
    assert!(platform.servers().relayed[&home] >= tries + 2);
}

/// A cloud home whose computer goes to sleep, or starts to, which closes its
/// session, shows asleep at once, by a read of its desktop, and its session
/// tries it no more.
#[tokio::test(start_paused = true)]
async fn a_home_whose_computer_sleeps_shows_asleep_at_once() {
    for sleeping_reads in [0, 1] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        lexebot_up(&platform, &client, home);
        watch.until("online", state_is(home, ONLINE)).await;
        let tries = platform.servers().relayed[&home];
        {
            let mut servers = platform.servers();
            servers.asleep = sleeping_reads == 0;
            servers.sleeping_reads = sleeping_reads;
            servers.lexebots.remove(&home);
        }

        let shown = shown_until(&mut watch, home, asleep).await;
        assert!(!shown.iter().any(failed), "{sleeping_reads}: {shown:?}");
        tokio::time::sleep(Duration::from_secs(10)).await;
        assert_eq!(platform.servers().relayed[&home], tries);
    }
}

/// A home whose session closes as lexe.bot goes out of reach, and whose
/// computer goes to sleep before lexe.bot is back, is woken by this client
/// for a send that waits on it, with no act of the user's.
#[tokio::test(start_paused = true)]
async fn a_home_that_slept_while_lexe_bot_was_away_wakes_for_a_send() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let (home, _) = lose_the_relay(&client, &platform, &mut watch).await;
    // After the read of the desktop as the session closed.
    tokio::time::sleep(Duration::from_secs(1)).await;
    {
        let mut servers = platform.servers();
        servers.hold_homes = false;
        servers.asleep = true;
    }
    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    tokio::time::sleep(Duration::from_secs(10)).await;

    platform.servers().bot_down = None;
    provisioned(&platform, 1).await;
    lexebot_up(&platform, &client, home);
    watch.until("online", state_is(home, ONLINE)).await;
}

/// A home whose session closes as lexe.bot restarts, and which focus wakes
/// while it is up and joins the relay again, shows the wake's steps until it
/// is online, never asleep or failed, and is given no computer and no
/// provision: whether the wake ran while lexe.bot was away or once it was
/// back.
#[tokio::test(start_paused = true)]
async fn a_home_woken_as_it_rejoins_shows_online() {
    for away in [true, false] {
        let (client, platform, mut watch) = signed_up_with_credit().await;
        platform.servers().tenant = Some(ContainerState::Running);
        let (home, _) = lose_the_relay(&client, &platform, &mut watch).await;
        let focus = || client.dispatch(Intent::Focus { chat: None });
        let waking = |s: &HomeState| matches!(s, HomeState::Waking { .. });
        let mut shown = Vec::new();
        if away {
            focus();
            shown.extend(shown_until(&mut watch, home, waking).await);
            shown.extend(shown_until(&mut watch, home, |s| !waking(s)).await);
        }
        platform.servers().bot_down = None;
        if !away {
            focus();
            servers_hold(&platform, "a wake", |s| s.wakes == 1).await;
        }

        lexebot_up(&platform, &client, home);
        let online = |s: &HomeState| matches!(s, HomeState::Online { .. });
        let done = |s: &HomeState| online(s) || asleep(s) || failed(s);
        shown.extend(shown_until(&mut watch, home, done).await);
        assert!(shown.last().is_some_and(online), "{away}: {shown:?}");
        assert!(!shown.iter().any(asleep), "{away}: {shown:?}");
        assert!(watch.errors.is_empty(), "{away}: {:?}", watch.errors);
        let made = {
            let servers = platform.servers();
            (servers.makes, servers.provisioned.len())
        };
        assert_eq!(made, (0, 0), "{away}");
    }
}

/// Brings the cloud home online, then takes lexe.bot down, and the home's
/// `lexebot` off the relay with it, until the home shows connecting, with
/// the reads of the homes held. Returns the home, and how many times a
/// client reached it through the relay by then.
async fn lose_the_relay(
    client: &Client,
    platform: &TestPlatform,
    watch: &mut Watch,
) -> (HomeId, u32) {
    let home = *platform.servers().homes.keys().next().unwrap();
    lexebot_up(platform, client, home);
    watch.until("online", state_is(home, ONLINE)).await;
    let tries = {
        let mut servers = platform.servers();
        servers.hold_homes = true;
        servers.kill_bot(Down::Unanswered);
        servers.lexebots.remove(&home);
        servers.relayed[&home]
    };
    let connecting = state_is(home, HomeState::Connecting);
    watch.until("connecting", connecting).await;
    (home, tries)
}

/// While lexe.bot is out of reach, focus has the sync try again at once,
/// though no sooner than 5 s after the last try it made sooner, and the
/// sync's own tries keep their pace.
#[tokio::test(start_paused = true)]
async fn focus_has_the_sync_try_again_sooner() {
    let (client, platform, mut watch) = signed_up().await;
    platform.servers().kill_bot(Down::Unanswered);
    let offline =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Offline { .. }));
    watch.until("offline", offline).await;
    let tries = || {
        let servers = platform.servers();
        let reads = servers.unanswered.iter();
        reads.filter(|url| url.contains("/log/read")).count()
    };
    // Past a try of the sync's own, once it waits 30 s or more between.
    tokio::time::sleep(Duration::from_secs(120)).await;
    let before = tries();
    while tries() == before {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let before = tries();

    let focus = || client.dispatch(Intent::Focus { chat: None });
    focus();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(tries(), before + 1);
    focus();
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(tries(), before + 1);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(tries(), before + 2);
    tokio::time::sleep(Duration::from_secs(25)).await;
    assert_eq!(tries(), before + 2);
}

/// After sleep the old socket can stay open without delivering the
/// entries the server accepts over HTTP.
#[tokio::test(start_paused = true)]
async fn a_send_after_sleep_replaces_a_silent_log_socket() {
    for silent in [true, false] {
        let (client, platform, mut watch) = signed_up().await;
        let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
        watch.until("live", live).await;
        let writer = Writer::of(&client);
        log_holds(&platform, writer.account, 1).await;
        seen::seen_is(&client, seen::read_to(&platform, &writer, 1)).await;

        // The fake socket stays open across sleep. A healthy socket has
        // a keepalive waiting when the user sends.
        let mut old = platform.servers().live[0].1.clone();
        if silent {
            platform.servers().live.clear();
        } else {
            let ping = r#"{"keepalive":true}"#;
            old.try_send(SocketMessage::Text(ping.into())).unwrap();
        }
        tokio::time::advance(Ctx::READ_IDLE).await;
        client.dispatch(Intent::Send {
            chat: None,
            text: "Hi".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });

        log_holds(&platform, writer.account, 2).await;
        seen::seen_is(&client, seen::read_to(&platform, &writer, 2)).await;
        assert_eq!(old.is_closed(), silent);
        assert_eq!(platform.servers().logs[&writer.account].len(), 2);
        client.inner().read(|state| {
            let account = state.session.account().unwrap();
            assert_eq!(account.state.sync, SyncState::Live);
            assert!(account.state.outbox.is_empty());
        });
    }
}

/// A device whose account lexe.bot doesn't have, as after its data was
/// wiped, stays signed in with what it keeps, and its sync says so in place
/// of lexe.bot's "Not found". A restart asks lexe.bot again at once, and
/// once it has the account again, the sync goes live.
#[tokio::test(start_paused = true)]
async fn keeps_an_account_lexe_bot_lacks() {
    let (client, platform, watch) = signed_up().await;
    poll_until("the cloud home in the replica", async || {
        platform.native.last_log().await.unwrap().is_some()
    })
    .await;
    let replica = async || {
        let entries = platform.native.load_log(0, 1000, usize::MAX);
        entries.await.unwrap()
    };
    let held = replica().await;
    assert!(!held.is_empty());
    drop(watch);
    drop(client);
    let number = *platform.servers().accounts.keys().next().unwrap();
    let account = platform.servers().accounts.remove(&number).unwrap();

    let restart = || {
        let client = Client::new(config(), platform.clone()).unwrap();
        let watch = Watch::new(&client);
        (client, watch)
    };
    let (client, mut watch) = restart();
    watch.until("the account unknown", account_unknown).await;
    let refused_at = tokio::time::Instant::now();
    assert!(watch.ready());
    assert_eq!(replica().await, held);
    let kept = platform.native.load("account".to_owned()).await;
    assert!(kept.unwrap().is_some());

    // A restart asks again before the shortest wait, 15 s, could end.
    let asked = token_asks(&platform);
    drop(watch);
    drop(client);
    let (_client, mut watch) = restart();
    watch
        .until("the account unknown again", account_unknown)
        .await;
    assert!(token_asks(&platform) > asked);
    assert!(refused_at.elapsed() < Duration::from_secs(15));

    platform.servers().accounts.insert(number, account);
    let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
    watch.until("live", live).await;
}

/// Told that no account has its key, the client asks lexe.bot again only
/// after 15 to 30 s, then after 30 to 60 s, however often the homes' poll
/// asks it for a token meanwhile, as here every 100 ms. Signing out
/// meanwhile needs nothing of lexe.bot.
#[tokio::test(start_paused = true)]
async fn asks_again_for_an_unknown_key_ever_more_rarely() {
    let (client, platform, watch) = signed_up().await;
    drop(watch);
    drop(client);
    let number = *platform.servers().accounts.keys().next().unwrap();
    platform.servers().accounts.remove(&number);

    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let offline =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Offline { .. }));
    watch.until("offline", offline).await;
    // The requests that the first refusal answered are all in by then.
    tokio::time::sleep(Duration::from_secs(1)).await;

    // The seconds since the first refusal at which the client asked again.
    let mut asked = Vec::new();
    let mut last = token_asks(&platform);
    for second in 2..=95 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let asks = token_asks(&platform);
        if asks > last {
            asked.push(second);
        }
        last = asks;
    }
    let [first, second, ..] = asked[..] else {
        panic!("Asked again at {asked:?}");
    };
    assert!((14..=31).contains(&first), "{asked:?}");
    assert!((29..=61).contains(&(second - first)), "{asked:?}");

    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    let kept = platform.native.load("account".to_owned()).await;
    assert_eq!(kept.unwrap(), None);
}

/// Each wait after a refusal of the account key is twice the last, from
/// 30 s up to 15 minutes, and ends a random time from half of it to all of
/// it after the refusal.
#[test]
fn an_unknown_keys_wait_doubles_up_to_15_minutes() {
    let mut last = None;
    for wait in [30, 60, 120, 240, 480, 900, 900] {
        let key = UnknownKey::at(1_000, last.as_ref());
        assert_eq!(key.wait, Duration::from_secs(wait));
        let until = 1_000 + wait * 500..=1_000 + wait * 1000;
        assert!(until.contains(&key.until_ms), "{wait}: {}", key.until_ms);
        last = Some(key);
    }
}

/// A 404 at a route other than `/auth` shows lexe.bot's words, as any
/// refusal does, and the sync goes live again once the route answers.
#[tokio::test(start_paused = true)]
async fn shows_a_404_elsewhere_in_lexe_bots_words() {
    let (_client, platform, mut watch) = signed_up().await;
    servers_hold(&platform, "the live log", |s| !s.live.is_empty()).await;
    {
        let mut servers = platform.servers();
        let (status, refusal) = refused(404, BotErrorKind::NotFound, "Gone");
        servers.refuse_on = Some(("/v1/log/read", status, refusal));
        // Closed, so the sync reads the log as it connects again.
        servers.live.clear();
    }
    let words = SyncState::Offline {
        error: ErrorView::new(ErrorKind::Other, "Gone"),
    };
    watch.until("offline", |w| w.sync() == Some(&words)).await;

    platform.servers().refuse_on = None;
    let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
    watch.until("live again", live).await;
}

/// Whether the sync says that lexe.bot doesn't have the account.
fn account_unknown(watch: &Watch) -> bool {
    let unknown = SyncState::Offline {
        error: ErrorView::account_unknown(),
    };
    watch.sync() == Some(&unknown)
}

/// lexe.bot's route for a token for an account key.
const BOT_AUTH_URL: &str = "http://bot.test/v1/auth";

/// How many tokens for an account key lexe.bot was asked for.
fn token_asks(platform: &TestPlatform) -> usize {
    let servers = platform.servers();
    servers
        .urls
        .iter()
        .filter(|url| *url == BOT_AUTH_URL)
        .count()
}

/// Connects the cloud home's `lexebot`, and waits until the client reaches
/// it through the relay.
async fn relay_to_lexebot(client: &Client, platform: &TestPlatform) {
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(client);
    platform.servers().lexebots.insert(
        home,
        FakeLexebot {
            psk: writer.agent.derive_session_psk(&home),
            config: HomeSessionConfig {
                home,
                account_pk: *writer.account_key.public_key(),
                paired: None,
            },
            code: None,
            received: Arc::default(),
            sends: Arc::default(),
            greeting: FakeLexebot::greeting(),
            answer: None,
        },
    );
    servers_hold(platform, "a relay", |s| !s.relays.is_empty()).await;
}

/// A machine home deletes from the log, then from the server, and leaves
/// the views; one the log retired, but the server still lists, is deleted
/// at the next read of the homes.
#[tokio::test(start_paused = true)]
async fn deletes_a_machine_home() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let writer = Writer::of(&client);
    let machine =
        |name: &str, retired| machine_home(&platform, &writer, name, retired);
    let laptop = machine("Laptop", false);
    watch.until("the laptop", shows(laptop)).await;

    client.dispatch(Intent::DeleteHome {
        home: laptop.to_string(),
        name: "Laptop".to_owned(),
    });
    watch.until("gone", |w| !shows(laptop)(w)).await;
    let model = writer.read(&platform.servers());
    assert!(model.home(&laptop).unwrap().retired);
    assert_eq!(platform.servers().deleted_homes, [laptop]);

    let old = machine("Old", true);
    poll_until("old home deleted", async || {
        platform.servers().deleted_homes.contains(&old)
    })
    .await;
    assert_eq!(platform.servers().deleted_homes, [laptop, old]);
    assert!(!shows(old)(&watch));
}

/// A deletion waits for the log to take the home's retirement, looking less
/// often as it waits, and fails, saying why, once it has waited too long.
/// Asking again then deletes the home.
#[tokio::test(start_paused = true)]
async fn a_deletion_stops_waiting_for_the_log() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let writer = Writer::of(&client);
    let laptop = machine_home(&platform, &writer, "Laptop", false);
    watch.until("the laptop", shows(laptop)).await;
    let failed = |w: &Watch| {
        let home = w.homes.iter().find(|h| h.id == laptop.to_string());
        let state = home.and_then(|h| h.deletion.as_ref()?.state.clone());
        matches!(state, Some(DeletionState::Failed { .. }))
    };
    let delete = || Intent::DeleteHome {
        home: laptop.to_string(),
        name: "Laptop".to_owned(),
    };

    platform.servers().refuse_appends = true;
    client.dispatch(delete());
    watch.until("failed", failed).await;
    assert_eq!(platform.servers().deleted_homes, []);

    platform.servers().refuse_appends = false;
    poll_until("retired laptop", async || {
        writer
            .read(&platform.servers())
            .home(&laptop)
            .unwrap()
            .retired
    })
    .await;
    client.dispatch(delete());
    watch.until("gone", |w| !shows(laptop)(w)).await;
    assert_eq!(platform.servers().deleted_homes, [laptop]);
}

/// A listing read before a deletion, which lands after it, deletes the
/// home no second time; one that no longer names the home ends the wait.
#[tokio::test(start_paused = true)]
async fn a_late_listing_deletes_a_home_once() {
    let (client, platform, _watch, laptop) = laptop_shown().await;
    // A read of the credit alone lists the homes too, but the client acts
    // on none of them, so the listing held is one of the homes' poll.
    servers_hold(&platform, "a poll", |s| !s.poll_times_ms.is_empty()).await;
    let polls = {
        let mut servers = platform.servers();
        servers.hold_homes_answers = true;
        servers.poll_times_ms.len()
    };
    servers_hold(&platform, "a held poll", |s| s.poll_times_ms.len() > polls)
        .await;
    client.dispatch(delete_laptop(laptop));
    servers_hold(&platform, "the deletion", |s| !s.deleted_homes.is_empty())
        .await;

    let deleted = || {
        client.inner().read(|state| {
            let account = state.session.account().expect("Unlocked");
            account.state.deleted.clone()
        })
    };
    let noted = async || deleted() == BTreeSet::from([laptop]);
    poll_until("the deletion noted", noted).await;
    platform.servers().hold_homes_answers = false;
    poll_until("the wait ended", async || deleted().is_empty()).await;
    assert_eq!(platform.servers().deleted_homes, [laptop]);
}

/// A restart forgets what the session deleted, so a retired home that the
/// server lists still, as when its deletion didn't take, is deleted once,
/// though the homes are acted on as the log goes live, before any read,
/// and the store answers that late.
#[tokio::test(start_paused = true)]
async fn a_restart_deletes_a_listed_home_once() {
    let (client, platform, watch, laptop) = laptop_shown().await;
    platform.servers().keeps_deleted_homes = true;
    client.dispatch(delete_laptop(laptop));
    let noted = async || {
        client.inner().read(|state| {
            let account = state.session.account().expect("Unlocked");
            account.state.deleted.contains(&laptop)
        })
    };
    poll_until("the deletion noted", noted).await;
    homes_polled(&platform).await;
    assert_eq!(platform.servers().deleted_homes, [laptop]);
    drop(watch);
    drop(client);

    // Acting on the homes as the log goes live starts with a repair, whose
    // load is held until a read of the homes has deleted the home again.
    platform.servers().hold_homes = true;
    let (asked, release) = platform.hold_load(Ctx::MADE_HOME);
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let asked = tokio::time::timeout(WAIT, asked).await;
    asked.expect("No repair").unwrap();
    platform.servers().hold_homes = false;
    watch.until("ready", Watch::ready).await;
    servers_hold(&platform, "the deletion again", |s| {
        s.deleted_homes == [laptop, laptop]
    })
    .await;
    drop(release);
    // The log's next record is taken only once the homes were acted on.
    let desk = machine_home(&platform, &Writer::of(&client), "Desk", false);
    watch.until("the desk", shows(desk)).await;
    homes_polled(&platform).await;
    assert_eq!(platform.servers().deleted_homes, [laptop, laptop]);
}

/// A device signed up, with machine home "Laptop" shown.
async fn laptop_shown() -> (Client, Arc<TestPlatform>, Watch, HomeId) {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let writer = Writer::of(&client);
    let laptop = machine_home(&platform, &writer, "Laptop", false);
    watch.until("the laptop", shows(laptop)).await;
    (client, platform, watch, laptop)
}

fn delete_laptop(laptop: HomeId) -> Intent {
    Intent::DeleteHome {
        home: laptop.to_string(),
        name: "Laptop".to_owned(),
    }
}

/// A device signed in afresh never lists a home that the log retires a page
/// after naming it.
#[tokio::test(start_paused = true)]
async fn lists_no_removed_home_while_catching_up() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let writer = Writer::of(&client);
    let laptop = machine_home(&platform, &writer, "Laptop", false);
    watch.until("the laptop", shows(laptop)).await;
    client.dispatch(Intent::DeleteHome {
        home: laptop.to_string(),
        name: "Laptop".to_owned(),
    });
    watch.until("gone", |w| !shows(laptop)(w)).await;

    // Each record a page, so that each renders.
    {
        let mut servers = platform.servers();
        servers.read_page = Some(1);
        servers.hold_log_reads = true;
    }
    let (_other, mut watch) =
        sign_in_elsewhere(&platform, writer.account).await;
    platform.servers().hold_log_reads = false;
    let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
    watch.until("live", |w| live(w) || shows(laptop)(w)).await;
    assert!(!shows(laptop)(&watch), "Listed the removed home");
    watch.until("the cloud home", |w| !w.homes.is_empty()).await;
    assert!(!shows(laptop)(&watch));
}

/// A machine home named `name` that a device of the account wrote into the
/// log, `retired` or not, and that the server lists.
fn machine_home(
    platform: &TestPlatform,
    writer: &Writer,
    name: &str,
    retired: bool,
) -> HomeId {
    let home = HomeId::from_rng(&mut SysRng::new());
    let body = Body::Home(Home {
        home,
        home_kind: HomeKind::Machine.into(),
        name: name.to_owned(),
        pk: *HomeKey::from_rng(&mut SysRng::new()).public_key(),
        retired,
        rest: Map::new(),
    });
    let mut servers = platform.servers();
    writer.write(&mut servers, Writer::device(), body);
    let put = PutHomeRequest {
        kind: HomeKind::Machine,
        name: name.to_owned(),
        new: false,
        pk: None,
    };
    servers.homes.insert(home, put);
    home
}

// --- Copies of what a later device wrote --- //

/// A setting the user changes leaves the rest of the latest settings, which
/// a later device wrote, as it was read: fields this version doesn't know,
/// and a mode and a `send` it shows as `ask`, until the user picks another.
/// A `send` turned back to `ask` is written as an older device writes it,
/// and `unattended` is written `true`, whatever the record said.
#[tokio::test(start_paused = true)]
async fn a_setting_changed_keeps_what_a_later_device_wrote() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let writer = Writer::of(&client);
    let mut later = json!({
        "model": "glm-5.3",
        "mode": "yolo",
        "send": "drafts_only",
        "unattended": false,
        "wallet_budget": { "per_day_sat": 10, "per_week_sat": 50 },
        "theme": "dark",
    });
    let settings = serde_json::from_value::<Settings>(later.clone()).unwrap();
    let body = Body::Settings(settings);
    writer.write(&mut platform.servers(), Writer::device(), body);
    let model_is = |model: &'static str| {
        move |w: &Watch| {
            let settings = w.settings.as_ref();
            settings.is_some_and(|s| s.model.as_deref() == Some(model))
        }
    };
    watch.until("the later settings", model_is("glm-5.3")).await;
    let shown = watch.settings.as_ref().unwrap();
    assert_eq!(shown.mode, ApprovalMode::Ask);
    assert_eq!(shown.send.mode, SendMode::Ask);
    let written = |servers: &Servers| {
        let settings = writer.read(servers).settings().cloned();
        serde_json::to_value(settings).unwrap()
    };

    let set = |model: &str, mode, send| Intent::SetSettings {
        model: Some(model.to_owned()),
        model_fixed: false,
        mode,
        send,
        memory: true,
    };
    let ask = SendMode::Ask;
    client.dispatch(set("kimi-k2.5", ApprovalMode::Ask, ask));
    let kimi = |s: &Servers| written(s)["model"] == "kimi-k2.5";
    servers_hold(&platform, "the new model", kimi).await;
    later["model"] = json!("kimi-k2.5");
    later["unattended"] = json!(true);
    assert_eq!(written(&platform.servers()), later);

    client.dispatch(set("kimi-k2.5", ApprovalMode::Auto, ask));
    let auto = |s: &Servers| written(s)["mode"] == "auto";
    servers_hold(&platform, "auto", auto).await;
    later["mode"] = json!("auto");
    assert_eq!(written(&platform.servers()), later);

    client.dispatch(set("kimi-k2.5", ApprovalMode::Auto, SendMode::Auto));
    let sends = |s: &Servers| written(s)["send"] == "auto";
    servers_hold(&platform, "send auto", sends).await;
    later["send"] = json!("auto");
    assert_eq!(written(&platform.servers()), later);

    client.dispatch(set("kimi-k2.5", ApprovalMode::Auto, ask));
    let asks = |s: &Servers| written(s).get("send").is_none();
    servers_hold(&platform, "send ask", asks).await;
    later.as_object_mut().unwrap().remove("send");
    assert_eq!(written(&platform.servers()), later);
}

/// A routine the user edits keeps what a later device wrote of it and the
/// user didn't change, as it was read: a field this version doesn't know,
/// and a schedule with one.
#[tokio::test(start_paused = true)]
async fn an_edited_routine_keeps_what_a_later_device_wrote() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    // The routine is the cloud home's, which writes it once the log has it.
    let number = *platform.servers().accounts.keys().next().unwrap();
    log_holds(&platform, number, 1).await;
    let id = RoutineId::from_array([1; 16]);
    let mut later = json!({
        "id": id,
        "home": home,
        "schedule": {
            "kind": "cron",
            "expr": "0 9 * * *",
            "tz": "UTC",
            "jitter": 5,
        },
        "prompt": "Water the plants",
        "chat": null,
        "enabled": true,
        "auto": false,
        "deleted": false,
        "color": "teal",
    });
    let routine = serde_json::from_value::<Routine>(later.clone()).unwrap();
    let body = Body::Routine { routine, re: None };
    Writer::of(&client).write(&mut platform.servers(), home.into(), body);
    watch.until("the routine", |w| !w.routines.is_empty()).await;

    client.dispatch(Intent::SaveRoutine {
        id: Some(id.to_string()),
        home: home.to_string(),
        schedule: ScheduleView::Cron {
            expr: "0 9 * * *".to_owned(),
            tz: "UTC".to_owned(),
        },
        prompt: "Water the ferns".to_owned(),
        name: None,
        posts: Some(RoutineChatView::Fresh),
        enabled: true,
        auto: false,
    });
    let writer = Writer::of(&client);
    let asked = |servers: &Servers| {
        let model = writer.read(servers);
        let asked =
            model
                .pending(&home)
                .find_map(|pending| match &pending.request {
                    Request::Routine(routine) => Some(routine.clone()),
                    _ => None,
                });
        asked.map(|routine| serde_json::to_value(routine).unwrap())
    };
    servers_hold(&platform, "the edit", |s| asked(s).is_some()).await;
    later["prompt"] = json!("Water the ferns");
    assert_eq!(asked(&platform.servers()), Some(later));
}

/// A save writes where the routine posts as the form chose it, with what a
/// later device wrote of its own chat. One that doesn't choose keeps what the
/// client has by then: a chat its home recorded after the form showed the
/// routine, and for a deleted chat, which a home refuses, a chat of its own.
/// A new routine has to choose.
#[tokio::test(start_paused = true)]
async fn a_save_keeps_or_sets_where_a_routine_posts() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    log_holds(&platform, number, 1).await;
    let chat = a_chat(&client, &platform, &mut watch, home).await;

    let id = RoutineId::from_array([1; 16]);
    // The home writes the routine with `chat` and `own_chat`.
    let writes = |chat: Value, own_chat: Value| {
        let routine = json!({
            "id": id,
            "home": home,
            "schedule": {"kind": "cron", "expr": "0 9 * * *", "tz": "UTC"},
            "prompt": "Water the plants",
            "chat": chat,
            "own_chat": own_chat,
            "enabled": true,
            "auto": false,
            "deleted": false,
        });
        let routine = serde_json::from_value::<Routine>(routine).unwrap();
        let body = Body::Routine { routine, re: None };
        Writer::of(&client).write(&mut platform.servers(), home.into(), body);
    };
    let save = |id: Option<RoutineId>, posts: Option<RoutineChatView>| {
        client.dispatch(Intent::SaveRoutine {
            id: id.map(|id| id.to_string()),
            home: home.to_string(),
            schedule: ScheduleView::Cron {
                expr: "0 9 * * *".to_owned(),
                tz: "UTC".to_owned(),
            },
            prompt: "Water the ferns".to_owned(),
            name: None,
            posts,
            enabled: true,
            auto: false,
        })
    };
    // The `chat` and `own_chat` of each save asked for, in order.
    let writer = Writer::of(&client);
    let asked = |servers: &Servers| {
        let model = writer.read(servers);
        let asked = model.pending(&home).filter_map(|p| match &p.request {
            Request::Routine(routine) => {
                let own_chat = serde_json::to_value(&routine.own_chat);
                Some((routine.chat, own_chat.unwrap()))
            }
            _ => None,
        });
        asked.collect::<Vec<_>>()
    };
    let own = |name: Option<&str>| RoutineChatView::Own {
        name: name.map(str::to_owned),
    };
    let in_chat = RoutineChatView::Chat {
        id: chat.to_string(),
    };

    let plants = json!({"name": "Plants", "color": "teal"});
    writes(Value::Null, plants.clone());
    watch
        .until("the routine", |w| {
            w.routines.iter().any(|r| r.posts == own(Some("Plants")))
        })
        .await;
    let cases = [
        (None, None, plants),
        (
            Some(own(Some(" Herbs\n"))),
            None,
            json!({"name": "Herbs", "color": "teal"}),
        ),
        (Some(own(None)), None, json!({"color": "teal"})),
        (Some(in_chat.clone()), Some(chat), Value::Null),
        (None, Some(chat), Value::Null),
        (Some(RoutineChatView::Fresh), None, Value::Null),
        (None, None, Value::Null),
        (Some(own(None)), None, json!({})),
    ];
    for (at, (posts, chat, own_chat)) in cases.into_iter().enumerate() {
        let what = format!("save {at}, {posts:?}");
        save(Some(id), posts);
        servers_hold(&platform, &what, |s| asked(s).len() > at).await;
        let last = asked(&platform.servers()).pop().unwrap();
        assert_eq!(last, (chat, own_chat), "{what}");
    }
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);

    save(None, None);
    watch.until("the error", |w| !w.errors.is_empty()).await;
    assert_eq!(watch.errors[0].message, "Choose where the routine posts");
}

/// A save that leaves where the routine posts keeps the chat its home
/// recorded once the form showed it, and once that is deleted, asks for one
/// of its own, as a home refuses a deleted chat.
#[tokio::test(start_paused = true)]
async fn a_save_keeps_the_chat_a_run_made_meanwhile() {
    for deleted in [false, true] {
        let (client, platform) = client();
        let mut watch = Watch::new(&client);
        sign_up(&client, &mut watch).await;
        let home = cloud_home(&platform).await;
        let number = *platform.servers().accounts.keys().next().unwrap();
        log_holds(&platform, number, 1).await;
        let writer = Writer::of(&client);
        let asks = Routine {
            id: RoutineId::from_array([1; 16]),
            home,
            schedule: Schedule::Cron {
                expr: "0 9 * * *".to_owned(),
                tz: "UTC".to_owned(),
            }
            .into(),
            prompt: "Water the plants".to_owned(),
            name: None,
            chat: None,
            own_chat: Some(Box::default()),
            enabled: true,
            auto: false,
            deleted: false,
            rest: Map::new(),
        };
        let writes = |routine: Routine| {
            let body = Body::Routine { routine, re: None };
            writer.write(&mut platform.servers(), home.into(), body);
        };
        writes(asks.clone());
        watch.until("the routine", |w| !w.routines.is_empty()).await;
        // What a form opened now shows.
        let view = watch.routines[0].clone();
        assert_eq!(view.posts, RoutineChatView::Own { name: None });

        let chat = a_chat(&client, &platform, &mut watch, home).await;
        writes(Routine {
            chat: Some(chat),
            own_chat: None,
            ..asks
        });
        let posts = RoutineChatView::Chat {
            id: chat.to_string(),
        };
        watch
            .until("the chat", |w| w.routines[0].posts == posts)
            .await;
        if deleted {
            client.dispatch(Intent::Delete {
                chat: chat.to_string(),
            });
            watch
                .until("the deletion", |w| w.routines[0].chat_deleted)
                .await;
        }

        client.dispatch(Intent::SaveRoutine {
            id: Some(view.id),
            home: view.home,
            schedule: view.schedule,
            prompt: "Water the ferns".to_owned(),
            name: None,
            posts: None,
            enabled: true,
            auto: false,
        });
        let asked = |servers: &Servers| {
            let model = writer.read(servers);
            let mut pending = model.pending(&home);
            pending.find_map(|pending| match &pending.request {
                Request::Routine(routine) =>
                    Some((routine.chat, routine.own_chat.clone())),
                _ => None,
            })
        };
        servers_hold(&platform, "the edit", |s| asked(s).is_some()).await;
        let kept = match deleted {
            false => (Some(chat), None),
            true => (None, Some(Box::default())),
        };
        assert_eq!(asked(&platform.servers()), Some(kept));
    }
}

/// A routine's name is shown as its home wrote it, and one the user gives
/// is saved as a label: one line, without the characters that mislead.
#[tokio::test(start_paused = true)]
async fn a_routines_name_is_shown_and_saved_as_a_label() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    log_holds(&platform, number, 1).await;
    let daily = Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "UTC".to_owned(),
    };
    let routine = Routine {
        id: RoutineId::from_array([1; 16]),
        home,
        schedule: daily.into(),
        prompt: "Water the plants".to_owned(),
        name: Some("Plants".to_owned()),
        chat: None,
        own_chat: None,
        enabled: true,
        auto: false,
        deleted: false,
        rest: Map::new(),
    };
    let body = Body::Routine {
        routine: routine.clone(),
        re: None,
    };
    Writer::of(&client).write(&mut platform.servers(), home.into(), body);
    watch.until("the routine", |w| !w.routines.is_empty()).await;
    assert_eq!(watch.routines[0].name.as_deref(), Some("Plants"));

    let view = watch.routines[0].clone();
    client.dispatch(Intent::SaveRoutine {
        id: Some(view.id),
        home: view.home,
        schedule: view.schedule,
        prompt: view.prompt,
        name: Some(" Water\n the\u{202E} plants\u{200B} ".to_owned()),
        posts: Some(RoutineChatView::Fresh),
        enabled: true,
        auto: false,
    });
    let writer = Writer::of(&client);
    let asked = |servers: &Servers| {
        let model = writer.read(servers);
        let mut pending = model.pending(&home);
        pending.find_map(|pending| match &pending.request {
            Request::Routine(routine) => Some(routine.clone()),
            _ => None,
        })
    };
    servers_hold(&platform, "the edit", |s| asked(s).is_some()).await;
    let named = Routine {
        name: Some("Water the plants".to_owned()),
        ..routine
    };
    assert_eq!(asked(&platform.servers()), Some(named));
}

/// A machine home that a later device wrote with a field this version
/// doesn't know is retired with it.
#[tokio::test(start_paused = true)]
async fn a_deleted_home_keeps_what_a_later_device_wrote() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let writer = Writer::of(&client);
    let laptop = HomeId::from_rng(&mut SysRng::new());
    let mut later = json!({
        "home": laptop,
        "home_kind": "machine",
        "name": "Laptop",
        "pk": HomeKey::from_rng(&mut SysRng::new()).public_key(),
        "retired": false,
        "color": "teal",
    });
    let home = serde_json::from_value::<Home>(later.clone()).unwrap();
    {
        let mut servers = platform.servers();
        writer.write(&mut servers, Writer::device(), Body::Home(home));
        let put = PutHomeRequest {
            kind: HomeKind::Machine,
            name: "Laptop".to_owned(),
            new: false,
            pk: None,
        };
        servers.homes.insert(laptop, put);
    }
    watch.until("the laptop", shows(laptop)).await;

    client.dispatch(Intent::DeleteHome {
        home: laptop.to_string(),
        name: "Laptop".to_owned(),
    });
    watch.until("gone", |w| !shows(laptop)(w)).await;
    let model = writer.read(&platform.servers());
    let retired = serde_json::to_value(model.home(&laptop).unwrap());
    later["retired"] = json!(true);
    assert_eq!(retired.unwrap(), later);
}

// --- Memory --- //

/// A memory nobody wrote shows no change, and the home's text shows as the
/// agent's. The user's clearing shows at once, as the user's, and wakes
/// nothing: it is a `memory` record of the empty text, which keeps what this
/// version doesn't know of the latest, and leaves neither note nor line.
#[tokio::test(start_paused = true)]
async fn clears_a_homes_memory_without_waking_it() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let shown = memory_now(&mut watch, home);
    assert_eq!((shown.entries.len(), shown.changed), (0, None));

    // The home's text, with a field this version doesn't know, and then a
    // note of the user's.
    let rest = Map::from_iter([("later".to_owned(), json!(1))]);
    let body = Body::Memory(Memory {
        home,
        text: "Likes tea\nWorks on boats".to_owned(),
        rest: rest.clone(),
    });
    writer.write(&mut platform.servers(), home.into(), body);
    let by = |w: &Watch| memory_of(w, home).changed.as_ref().map(|c| c.by);
    watch
        .until("the agent's", |w| by(w) == Some(ChangeAuthor::Agent))
        .await;
    client.dispatch(add_note(home, "Has a cat"));
    let add = add_op("Has a cat", None);
    entry_ops_are(&platform, &writer, slice::from_ref(&add)).await;
    log_read(&client, &platform, &writer).await;
    let before = memory_now(&mut watch, home);
    let texts = ["Has a cat", "Likes tea", "Works on boats"];
    assert_eq!(note_texts(&before), texts);

    // The home's latest `memory` record, and how many lines and entries its
    // memory lists.
    let logged = |s: &Servers| {
        let model = writer.read(s);
        let memory = model.memory(&home)?;
        Some((memory.text()?.memory.clone(), memory.listed().len()))
    };
    let cleared_in_log = |s: &Servers| {
        logged(s).is_some_and(|(memory, _)| memory.text.is_empty())
    };

    // It shows before the log has it.
    platform.servers().hold_appends = true;
    let at = platform.now_ms();
    client.dispatch(clear_memory(home));
    let cleared = memory_now(&mut watch, home);
    assert_eq!((cleared.text.as_str(), cleared.len), ("", 0));
    assert_eq!(cleared.entries, []);
    let by = ChangeAuthor::User;
    assert_eq!(cleared.changed, Some(ChangeView { by, at }));
    servers_hold(&platform, "an append held", appending).await;
    assert!(!cleared_in_log(&platform.servers()));

    // The log has it as the empty text.
    platform.servers().hold_appends = false;
    servers_hold(&platform, "the cleared memory", cleared_in_log).await;
    let text = String::new();
    let memory = Memory { home, text, rest };
    assert_eq!(logged(&platform.servers()), Some((memory, 0)));
    log_read(&client, &platform, &writer).await;
    assert_eq!(memory_now(&mut watch, home), cleared);
    assert_eq!(watch.errors, []);
    assert_eq!(platform.servers().wakes, 0);
}

/// While a home's memory shows as one text, it is the text a device wrote, as
/// it was typed, until a record enters a line of it or makes an entry. Then
/// it is the lines that wait and the entries, each on a line, those that
/// came up last at the end, changed by whoever wrote the last. The user's
/// clearing then leaves it empty.
// TODO(ai): Remove once the web and the app show a home's memory as cards.
#[tokio::test(start_paused = true)]
async fn shows_a_homes_entries_as_one_text() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let memory = |w: &Watch| {
        let view = w.homes.iter().find(|h| h.id == home.to_string());
        view.map(|h| h.memory.clone()).unwrap()
    };
    let by = |w: &Watch| memory(w).changed.map(|change| change.by);
    // The name of the home's latest `memory` record, and how many lines
    // and entries its memory lists.
    let logged = |s: &Servers| {
        let model = writer.read(s);
        let memory = model.memory(&home)?;
        Some((memory.text()?.name, memory.listed().len()))
    };

    let typed = "Likes tea\n\n  Works on boats";
    write_text(&platform, &writer, &mut watch, home, typed).await;
    assert_eq!(by(&watch), Some(ChangeAuthor::User));
    let (text, lines) = logged(&platform.servers()).unwrap();
    assert_eq!(lines, 2);

    // The home enters the second line, and adds a note of its own.
    let entry = |op| Body::MemoryEntry { home, op };
    let enter = EntryOp::Add {
        text: "Works on boats".to_owned(),
        of: Some(EntryId::of_line(text, 1)),
    };
    let add = EntryOp::Add {
        text: "Has a cat".to_owned(),
        of: None,
    };
    let bodies = [entry(enter), entry(add)];
    writer.write_all(&mut platform.servers(), home.into(), bodies);
    let joined = "Likes tea\nWorks on boats\nHas a cat";
    watch
        .until("the home's entries", |w| memory(w).text == joined)
        .await;
    assert_eq!(by(&watch), Some(ChangeAuthor::Agent));

    client.dispatch(clear_memory(home));
    watch
        .until("the user's clearing", |w| memory(w).text.is_empty())
        .await;
    assert_eq!(by(&watch), Some(ChangeAuthor::User));
    let cleared = |s: &Servers| logged(s).is_some_and(|(_, len)| len == 0);
    servers_hold(&platform, "the clearing", cleared).await;
    assert_eq!(platform.servers().wakes, 0);
}

/// Writes `text` as `home`'s memory, as another device from before notes
/// does, and waits until `watch` shows it.
async fn write_text(
    platform: &TestPlatform,
    writer: &Writer,
    watch: &mut Watch,
    home: HomeId,
    text: &str,
) {
    let body = Body::Memory(Memory {
        home,
        text: text.to_owned(),
        rest: Map::new(),
    });
    writer.write(&mut platform.servers(), Writer::device(), body);
    watch
        .until("the text", |w| memory_of(w, home).text == text)
        .await;
}

/// Clears `home`'s memory.
fn clear_memory(home: HomeId) -> Intent {
    Intent::ClearMemory {
        home: home.to_string(),
    }
}

/// Adds a note of `text` to `home`'s memory.
fn add_note(home: HomeId, text: &str) -> Intent {
    Intent::AddMemoryEntry {
        home: home.to_string(),
        text: text.to_owned(),
    }
}

/// Replaces the text of the note that `home`'s view names `id`.
fn change_note(home: HomeId, id: &str, text: &str) -> Intent {
    Intent::ChangeMemoryEntry {
        home: home.to_string(),
        id: id.to_owned(),
        text: text.to_owned(),
    }
}

/// Removes the note that `home`'s view names `id`.
fn remove_note(home: HomeId, id: &str) -> Intent {
    Intent::RemoveMemoryEntry {
        home: home.to_string(),
        id: id.to_owned(),
    }
}

/// The `add` of `text`, which enters the line `of`, if it names one.
fn add_op(text: &str, of: Option<EntryId>) -> EntryOp {
    let text = text.to_owned();
    EntryOp::Add { text, of }
}

/// The `change` of `entry` to `text`.
fn change_op(entry: EntryId, text: &str) -> EntryOp {
    let text = text.to_owned();
    EntryOp::Change { entry, text }
}

/// `home`'s memory, as the client shows it now.
fn memory_now(watch: &mut Watch, home: HomeId) -> MemoryView {
    watch.apply_sent();
    memory_of(watch, home).clone()
}

/// `home`'s memory, as `watch` last saw it.
fn memory_of(watch: &Watch, home: HomeId) -> &MemoryView {
    let home = home.to_string();
    let view = watch.homes.iter().find(|h| h.id == home);
    &view.expect("The home shows").memory
}

/// The texts of `memory`'s notes, in the order they show.
fn note_texts(memory: &MemoryView) -> Vec<&str> {
    memory.entries.iter().map(|note| &*note.text).collect()
}

/// The words of each error the client showed.
fn error_words(watch: &Watch) -> Vec<&str> {
    watch.errors.iter().map(|e| e.message.as_str()).collect()
}

/// Each `memory_entry` in `writer`'s log that a reader takes, in log order.
fn entry_ops(writer: &Writer, servers: &Servers) -> Vec<EntryOp> {
    let pk = *writer.account_key.public_key();
    let mut model = Model::new(pk, servers.epochs.read);
    let log = servers.logs.get(&writer.account).into_iter().flatten();
    let ops = log.filter_map(|entry| {
        let signed = writer.log_key.open_record(&entry.data.0).ok()?;
        let record = model.apply(entry.seq, signed).ok()?.record;
        match record.body {
            Body::MemoryEntry { op, .. } => Some(op),
            _ => None,
        }
    });
    ops.collect()
}

/// Waits until the log holds as many `memory_entry` records as `ops`, which
/// must be those.
async fn entry_ops_are(
    platform: &TestPlatform,
    writer: &Writer,
    ops: &[EntryOp],
) {
    let held = |s: &Servers| entry_ops(writer, s).len() >= ops.len();
    servers_hold(platform, "the entries' records", held).await;
    let logged = entry_ops(writer, &platform.servers());
    assert_eq!(logged, ops);
}

/// How many records the last append held.
fn last_append(servers: &Servers) -> usize {
    let mut bodies = servers.bodies.iter().rev();
    let last = bodies.find_map(|body| parse::<AppendRequest>(body).ok());
    last.expect("An append").records.len()
}

/// The id of the entry of `text` in `home`'s memory, as the log has it.
fn entry_id(
    writer: &Writer,
    servers: &Servers,
    home: HomeId,
    text: &str,
) -> EntryId {
    let model = writer.read(servers);
    let listed = model.memory(&home).expect("A memory").listed();
    let entry = listed.iter().find(|entry| entry.text == text);
    let entry = entry.expect("The entry");
    entry.id
}

/// The id of line `line` of the text that `home`'s memory is, once the log
/// holds it.
async fn line_id(
    platform: &TestPlatform,
    writer: &Writer,
    home: HomeId,
    line: u32,
) -> EntryId {
    let logged = |s: &Servers| {
        let model = writer.read(s);
        let name = model.memory(&home)?.text()?.name;
        Some(name)
    };
    servers_hold(platform, "the text", |s| logged(s).is_some()).await;
    let name = logged(&platform.servers()).unwrap();
    EntryId::of_line(name, line)
}

/// The id of line `n` of the text that `line` is a line of.
fn line_of(line: EntryId, n: u32) -> EntryId {
    EntryId {
        line: Some(n),
        ..line
    }
}

/// The sequence number of the last record in `writer`'s log.
fn last_seq(platform: &TestPlatform, writer: &Writer) -> u64 {
    platform.servers().logs[&writer.account].len() as u64
}

/// The sequence numbers of the records in `writer`'s log that are owed to
/// erasing, ascending.
fn owed(platform: &TestPlatform, writer: &Writer) -> Vec<u64> {
    let model = writer.read(&platform.servers());
    model.owed().seqs().iter().copied().collect()
}

/// Whether an append is held.
fn appending(servers: &Servers) -> bool {
    servers.held.iter().any(|url| url.ends_with("/log/append"))
}

/// Waits until `client` has read all that the log holds now.
async fn log_read(client: &Client, platform: &TestPlatform, writer: &Writer) {
    let len = platform.servers().logs[&writer.account].len() as u64;
    poll_until("the log read", async || {
        client.inner().read(|state| {
            let account = state.session.account().expect("Unlocked");
            account.state.model.seq() >= len
        })
    })
    .await;
}

/// A note the user adds shows at once, before the log has it, without the
/// spaces around its text and with both dates now. It is one `add`, which
/// wakes nothing. The next one shows before it, as the latest, and after it
/// in the memory as one text.
#[tokio::test(start_paused = true)]
async fn adds_notes_without_waking_the_home() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    assert_eq!(memory_now(&mut watch, home).entries, []);

    platform.servers().hold_appends = true;
    let at = platform.now_ms();
    client.dispatch(add_note(home, "  Likes tea\n"));
    let shown = memory_now(&mut watch, home);
    let [tea] = &shown.entries[..] else {
        panic!("Not one note: {shown:?}");
    };
    assert_eq!(tea.text, "Likes tea");
    assert_eq!((tea.recorded, tea.last_came_up), (Some(at), Some(at)));
    assert_eq!((shown.text.as_str(), shown.len), ("Likes tea", 9));
    let by = ChangeAuthor::User;
    assert_eq!(shown.changed, Some(ChangeView { by, at }));
    assert_eq!(entry_ops(&writer, &platform.servers()), []);

    platform.servers().hold_appends = false;
    let add_tea = add_op("Likes tea", None);
    entry_ops_are(&platform, &writer, slice::from_ref(&add_tea)).await;

    // The first stays the note it was, now that the log has it.
    tokio::time::sleep(Duration::from_secs(1)).await;
    client.dispatch(add_note(home, "Works on boats"));
    let ops = [add_tea, add_op("Works on boats", None)];
    entry_ops_are(&platform, &writer, &ops).await;
    log_read(&client, &platform, &writer).await;
    let both = memory_now(&mut watch, home);
    assert_eq!(note_texts(&both), ["Works on boats", "Likes tea"]);
    assert_eq!(both.entries[1], *tea);
    assert_eq!(both.text, "Likes tea\nWorks on boats");
    assert_eq!(both.len, 23);
    assert_eq!(watch.errors, []);
    assert_eq!(platform.servers().wakes, 0);
}

/// A memory lists the notes that came up first, the latest before the
/// others, and then the lines that wait, in their order. A change brings a
/// note to the top, and leaves when it was recorded.
#[tokio::test(start_paused = true)]
async fn lists_the_notes_that_came_up_first() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let step = Duration::from_secs(1);

    let text = "Likes tea\nWorks on boats";
    write_text(&platform, &writer, &mut watch, home, text).await;
    for text in ["Has a cat", "Has a dog"] {
        tokio::time::sleep(step).await;
        client.dispatch(add_note(home, text));
    }
    let shown = memory_now(&mut watch, home);
    let order = ["Has a dog", "Has a cat", "Likes tea", "Works on boats"];
    assert_eq!(note_texts(&shown), order);

    tokio::time::sleep(step).await;
    let at = platform.now_ms();
    let cat = &shown.entries[1];
    client.dispatch(change_note(home, &cat.id, "Has two cats"));
    let changed = memory_now(&mut watch, home);
    let order = ["Has two cats", "Has a dog", "Likes tea", "Works on boats"];
    assert_eq!(note_texts(&changed), order);
    let cats = MemoryEntryView {
        text: "Has two cats".to_owned(),
        last_came_up: Some(at),
        ..cat.clone()
    };
    assert_eq!(changed.entries[0], cats);
    assert_eq!(watch.errors, []);
}

/// A change of a line that waits enters it with its own text and then
/// changes it, in one append. The note keeps its id, and has no date but
/// when it last came up. The other line waits on, and once its home enters
/// it, the memory shows as it did, last changed by the user.
#[tokio::test(start_paused = true)]
async fn changes_a_line_that_waits() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let text = "Likes tea\nWorks on boats";
    write_text(&platform, &writer, &mut watch, home, text).await;
    let lines = memory_now(&mut watch, home);
    let [tea, boats] = &lines.entries[..] else {
        panic!("Not two notes: {lines:?}");
    };
    for line in [tea, boats] {
        assert_eq!((line.recorded, line.last_came_up), (None, None));
    }
    let tea_line = line_id(&platform, &writer, home, 0).await;
    let boats_line = line_id(&platform, &writer, home, 1).await;

    tokio::time::sleep(Duration::from_secs(1)).await;
    let at = platform.now_ms();
    client.dispatch(change_note(home, &boats.id, "Works on ships"));
    let changed = memory_now(&mut watch, home);
    let ships = MemoryEntryView {
        id: boats.id.clone(),
        text: "Works on ships".to_owned(),
        recorded: None,
        last_came_up: Some(at),
    };
    assert_eq!(changed.entries, [ships, tea.clone()]);
    let by = ChangeAuthor::User;
    assert_eq!(changed.changed, Some(ChangeView { by, at }));
    let ops = [
        add_op("Works on boats", Some(boats_line)),
        change_op(boats_line, "Works on ships"),
    ];
    entry_ops_are(&platform, &writer, &ops).await;
    assert_eq!(last_append(&platform.servers()), 2);

    let op = add_op("Likes tea", Some(tea_line));
    let enter = Body::MemoryEntry { home, op };
    writer.write(&mut platform.servers(), home.into(), enter);
    log_read(&client, &platform, &writer).await;
    assert_eq!(memory_now(&mut watch, home), changed);
    assert_eq!(watch.errors, []);
    assert_eq!(platform.servers().wakes, 0);
}

/// Removing a line that waits enters it with its own text, then the text's
/// other lines, and then removes it, in one append. So the note is gone,
/// the others show as they did, and the text, which held the note's words,
/// is owed with the note's `add`, though the home is asleep.
#[tokio::test(start_paused = true)]
async fn removes_a_line_that_waits() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let text = "Likes tea\nWorks on boats\nHas a cat";
    write_text(&platform, &writer, &mut watch, home, text).await;
    let lines = memory_now(&mut watch, home);
    let [tea, boats, cat] = &lines.entries[..] else {
        panic!("Not three notes: {lines:?}");
    };
    let line = line_id(&platform, &writer, home, 1).await;
    let text = last_seq(&platform, &writer);

    tokio::time::sleep(Duration::from_secs(1)).await;
    platform.servers().hold_appends = true;
    let at = platform.now_ms();
    client.dispatch(remove_note(home, &boats.id));
    let removed = memory_now(&mut watch, home);
    assert_eq!(removed.entries, [tea.clone(), cat.clone()]);
    let by = ChangeAuthor::User;
    assert_eq!(removed.changed, Some(ChangeView { by, at }));
    servers_hold(&platform, "an append held", appending).await;
    assert_eq!(entry_ops(&writer, &platform.servers()), []);
    assert_eq!(memory_now(&mut watch, home), removed);

    platform.servers().hold_appends = false;
    let of = |n| Some(line_of(line, n));
    let ops = [
        add_op("Works on boats", Some(line)),
        add_op("Likes tea", of(0)),
        add_op("Has a cat", of(2)),
        EntryOp::Remove { entry: line },
    ];
    entry_ops_are(&platform, &writer, &ops).await;
    assert_eq!(last_append(&platform.servers()), 4);
    assert_eq!(owed(&platform, &writer), [text, text + 1]);

    log_read(&client, &platform, &writer).await;
    assert_eq!(memory_now(&mut watch, home), removed);
    assert_eq!(watch.errors, []);
    assert_eq!(platform.servers().wakes, 0);
}

/// Removing an entry that was a line enters the text's lines that still
/// wait too, as the text holds that note's first words. The next removal
/// finds none waiting, though the log may not have those `add`s yet.
#[tokio::test(start_paused = true)]
async fn removes_an_entry_that_was_a_line() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let text = "Likes tea\nWorks on boats\nHas a cat";
    write_text(&platform, &writer, &mut watch, home, text).await;
    let lines = memory_now(&mut watch, home).entries;
    let boats = line_id(&platform, &writer, home, 1).await;
    let text = last_seq(&platform, &writer);
    client.dispatch(change_note(home, &lines[1].id, "Works on ships"));
    let mut ops = vec![
        add_op("Works on boats", Some(boats)),
        change_op(boats, "Works on ships"),
    ];
    entry_ops_are(&platform, &writer, &ops).await;
    assert!(owed(&platform, &writer).is_empty());
    log_read(&client, &platform, &writer).await;

    client.dispatch(remove_note(home, &lines[1].id));
    client.dispatch(remove_note(home, &lines[0].id));
    let [tea, cat] = [0, 2].map(|n| line_of(boats, n));
    ops.extend([
        add_op("Likes tea", Some(tea)),
        add_op("Has a cat", Some(cat)),
        EntryOp::Remove { entry: boats },
        EntryOp::Remove { entry: tea },
    ]);
    entry_ops_are(&platform, &writer, &ops).await;
    let seqs = [text, text + 1, text + 2, text + 3];
    assert_eq!(owed(&platform, &writer), seqs);
    assert_eq!(writer.read(&platform.servers()).rejected(), []);
    log_read(&client, &platform, &writer).await;
    let shown = memory_now(&mut watch, home);
    assert_eq!(shown.entries, slice::from_ref(&lines[2]));
    assert_eq!(watch.errors, []);
}

/// Removing a note that was never a line writes its `remove` alone. The
/// text never held its words, so the lines wait on and the text isn't owed.
#[tokio::test(start_paused = true)]
async fn removes_a_note_that_was_never_a_line() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let text = "Likes tea\nWorks on boats";
    write_text(&platform, &writer, &mut watch, home, text).await;
    client.dispatch(add_note(home, "Has a cat"));
    let add = add_op("Has a cat", None);
    entry_ops_are(&platform, &writer, slice::from_ref(&add)).await;
    let added = last_seq(&platform, &writer);
    let entry = entry_id(&writer, &platform.servers(), home, "Has a cat");

    let id = memory_now(&mut watch, home).entries[0].id.clone();
    client.dispatch(remove_note(home, &id));
    let ops = [add, EntryOp::Remove { entry }];
    entry_ops_are(&platform, &writer, &ops).await;
    assert_eq!(owed(&platform, &writer), [added]);
    let model = writer.read(&platform.servers());
    assert_eq!(model.rejected(), []);
    let listed = model.memory(&home).unwrap().listed();
    let listed = listed.iter().map(|note| (note.text, note.waits));
    let waiting = [("Likes tea", true), ("Works on boats", true)];
    assert_eq!(listed.collect::<Vec<_>>(), waiting);

    log_read(&client, &platform, &writer).await;
    let shown = memory_now(&mut watch, home);
    assert_eq!(note_texts(&shown), ["Likes tea", "Works on boats"]);
    assert_eq!(watch.errors, []);
}

/// A removal enters every line that waits, though they are more than one
/// append takes: the removed line's `add` first, then the others by line
/// number, then the `remove`, over as many appends as they need. The text
/// is owed at once.
#[tokio::test(start_paused = true)]
async fn a_removal_enters_more_lines_than_an_append_takes() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let texts = (0..70).map(|n| format!("Note {n}")).collect::<Vec<_>>();
    let text = texts.join("\n");
    write_text(&platform, &writer, &mut watch, home, &text).await;
    let mut notes = memory_now(&mut watch, home).entries;
    let line = line_id(&platform, &writer, home, 65).await;
    let text = last_seq(&platform, &writer);

    client.dispatch(remove_note(home, &notes[65].id));
    let enter = |n: u32| {
        let of = line_of(line, n);
        add_op(&texts[n as usize], Some(of))
    };
    let mut ops = vec![enter(65)];
    ops.extend((0..70).filter(|n| *n != 65).map(enter));
    ops.push(EntryOp::Remove { entry: line });
    entry_ops_are(&platform, &writer, &ops).await;
    // The first append took all that it could, and the second the rest.
    assert_eq!(ops.len(), AppendRequest::MAX_RECORDS + 7);
    assert_eq!(last_append(&platform.servers()), 7);
    assert_eq!(owed(&platform, &writer), [text, text + 1]);

    log_read(&client, &platform, &writer).await;
    notes.remove(65);
    assert_eq!(memory_now(&mut watch, home).entries, notes);
    let model = writer.read(&platform.servers());
    assert_eq!(model.rejected(), []);
    let listed = model.memory(&home).unwrap().listed();
    assert!(listed.iter().all(|note| !note.waits));
    assert_eq!(watch.errors, []);
}

/// A removal holds, and shows no error, though the home entered another of
/// the text's lines before this device's records came: the log rejects the
/// device's `add` of that line alone, and the text is owed. The server
/// holds the device's append until the home's `add` is in the log.
#[tokio::test(start_paused = true)]
async fn removes_a_line_after_its_home_entered_another() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let text = "Likes tea\nWorks on boats\nHas a cat";
    write_text(&platform, &writer, &mut watch, home, text).await;
    let boats = line_id(&platform, &writer, home, 1).await;
    let text = last_seq(&platform, &writer);
    log_read(&client, &platform, &writer).await;
    let id = memory_now(&mut watch, home).entries[1].id.clone();

    platform.servers().hold_appends = true;
    client.dispatch(remove_note(home, &id));
    let removed = memory_now(&mut watch, home);
    assert_eq!(note_texts(&removed), ["Likes tea", "Has a cat"]);
    let [tea, cat] = [0, 2].map(|n| line_of(boats, n));
    let enter_tea = add_op("Likes tea", Some(tea));
    servers_hold(&platform, "an append held", appending).await;
    {
        let mut servers = platform.servers();
        let op = enter_tea.clone();
        let body = Body::MemoryEntry { home, op };
        writer.write(&mut servers, home.into(), body);
        servers.hold_appends = false;
    }
    let ops = [
        enter_tea,
        add_op("Works on boats", Some(boats)),
        add_op("Has a cat", Some(cat)),
        EntryOp::Remove { entry: boats },
    ];
    entry_ops_are(&platform, &writer, &ops).await;
    let model = writer.read(&platform.servers());
    assert_eq!(model.rejected(), [(text + 3, Rejection::NoLine)]);
    assert_eq!(owed(&platform, &writer), [text, text + 2]);

    log_read(&client, &platform, &writer).await;
    assert_eq!(memory_now(&mut watch, home), removed);
    assert_eq!(watch.errors, []);
}

/// A note that was removed can be neither changed nor removed again, and nor
/// can one that never was. Each is refused, and writes nothing.
#[tokio::test(start_paused = true)]
async fn refuses_a_note_no_longer_in_the_memory() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    client.dispatch(add_note(home, "Likes tea"));
    let add_tea = add_op("Likes tea", None);
    entry_ops_are(&platform, &writer, slice::from_ref(&add_tea)).await;
    let entry = entry_id(&writer, &platform.servers(), home, "Likes tea");
    let id = memory_now(&mut watch, home).entries[0].id.clone();

    client.dispatch(remove_note(home, &id));
    let removed = memory_now(&mut watch, home);
    assert_eq!(removed.entries, []);
    let by = removed.changed.as_ref().map(|change| change.by);
    assert_eq!(by, Some(ChangeAuthor::User));
    assert_eq!(watch.errors, []);

    client.dispatch(change_note(home, &id, "Likes coffee"));
    client.dispatch(remove_note(home, &id));
    client.dispatch(remove_note(home, "No note's id"));
    assert_eq!(memory_now(&mut watch, home), removed);
    let words = "That memory is gone";
    assert_eq!(error_words(&watch), [words; 3]);

    // Had one of them written a record, it would come before this one's.
    client.dispatch(add_note(home, "Has a cat"));
    let remove = EntryOp::Remove { entry };
    let ops = [add_tea, remove, add_op("Has a cat", None)];
    entry_ops_are(&platform, &writer, &ops).await;
}

/// A note that its home removed stays gone, though this device changed it
/// before it heard of that: the log has the `remove` first, so the `change`
/// after it changes nothing. The server holds the device's append until the
/// `remove` is in the log.
#[tokio::test(start_paused = true)]
async fn a_change_after_a_remove_brings_no_note_back() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    client.dispatch(add_note(home, "Likes tea"));
    let add = add_op("Likes tea", None);
    entry_ops_are(&platform, &writer, slice::from_ref(&add)).await;
    log_read(&client, &platform, &writer).await;
    let entry = entry_id(&writer, &platform.servers(), home, "Likes tea");
    let id = memory_now(&mut watch, home).entries[0].id.clone();

    platform.servers().hold_appends = true;
    client.dispatch(change_note(home, &id, "Likes coffee"));
    let changed = memory_now(&mut watch, home);
    assert_eq!(note_texts(&changed), ["Likes coffee"]);
    let len = {
        let mut servers = platform.servers();
        let op = EntryOp::Remove { entry };
        let remove = Body::MemoryEntry { home, op };
        writer.write(&mut servers, home.into(), remove);
        servers.hold_appends = false;
        servers.logs[&writer.account].len()
    };
    watch
        .until("the note gone", |w| memory_of(w, home).entries.is_empty())
        .await;

    log_holds(&platform, writer.account, len + 1).await;
    log_read(&client, &platform, &writer).await;
    let shown = memory_now(&mut watch, home);
    assert_eq!(shown.entries, []);
    let by = shown.changed.map(|change| change.by);
    assert_eq!(by, Some(ChangeAuthor::Agent));
    let ops = [add, EntryOp::Remove { entry }];
    entry_ops_are(&platform, &writer, &ops).await;
}

/// A change of a line that waits holds, and shows no error, though the home
/// entered the line before this device's records came: the log rejects the
/// device's `add` and takes its `change`. The server holds the device's
/// append until the home's `add` is in the log.
#[tokio::test(start_paused = true)]
async fn changes_a_line_that_its_home_entered_first() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let text = "Likes tea\nWorks on boats";
    write_text(&platform, &writer, &mut watch, home, text).await;
    let line = line_id(&platform, &writer, home, 1).await;
    log_read(&client, &platform, &writer).await;
    let id = memory_now(&mut watch, home).entries[1].id.clone();

    platform.servers().hold_appends = true;
    let at = platform.now_ms();
    client.dispatch(change_note(home, &id, "Works on ships"));
    let enter = add_op("Works on boats", Some(line));
    let len = {
        let mut servers = platform.servers();
        let op = enter.clone();
        let body = Body::MemoryEntry { home, op };
        writer.write(&mut servers, home.into(), body);
        servers.hold_appends = false;
        servers.logs[&writer.account].len()
    };
    log_holds(&platform, writer.account, len + 2).await;
    log_read(&client, &platform, &writer).await;

    let model = writer.read(&platform.servers());
    let add = len as u64 + 1;
    assert_eq!(model.rejected(), [(add, Rejection::NoLine)]);
    let ops = [enter, change_op(line, "Works on ships")];
    entry_ops_are(&platform, &writer, &ops).await;
    let shown = memory_now(&mut watch, home);
    assert_eq!(watch.errors, []);
    let ships = MemoryEntryView {
        id,
        text: "Works on ships".to_owned(),
        recorded: None,
        last_came_up: Some(at),
    };
    assert_eq!(note_texts(&shown), ["Works on ships", "Likes tea"]);
    assert_eq!(shown.entries[0], ships);
    let by = ChangeAuthor::User;
    assert_eq!(shown.changed, Some(ChangeView { by, at }));
}

/// A change of a line whose text was replaced before this device's records
/// came is lost, and shows one error, the `change`'s: none for the `add`
/// before it, which the log rejects too. The new text's lines wait. The
/// server holds the device's append until the new text is in the log.
#[tokio::test(start_paused = true)]
async fn a_change_of_a_replaced_line_shows_one_error() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let text = "Likes tea\nWorks on boats";
    write_text(&platform, &writer, &mut watch, home, text).await;
    line_id(&platform, &writer, home, 1).await;
    log_read(&client, &platform, &writer).await;
    let id = memory_now(&mut watch, home).entries[1].id.clone();

    platform.servers().hold_appends = true;
    client.dispatch(change_note(home, &id, "Works on ships"));
    let changed = memory_now(&mut watch, home);
    assert_eq!(note_texts(&changed), ["Works on ships", "Likes tea"]);
    let len = {
        let mut servers = platform.servers();
        let body = Body::Memory(Memory {
            home,
            text: "Has a cat\nHas a dog".to_owned(),
            rest: Map::new(),
        });
        writer.write(&mut servers, home.into(), body);
        servers.hold_appends = false;
        servers.logs[&writer.account].len()
    };
    log_holds(&platform, writer.account, len + 2).await;
    log_read(&client, &platform, &writer).await;

    let model = writer.read(&platform.servers());
    let add = len as u64 + 1;
    let rejected = [(add, Rejection::NoLine), (add + 1, Rejection::NoEntry)];
    assert_eq!(model.rejected(), rejected);
    let shown = memory_now(&mut watch, home);
    let words = "lexe.bot's server refused the change. No such entry of the \
                 home's memory";
    assert_eq!(error_words(&watch), [words]);
    assert_eq!(note_texts(&shown), ["Has a cat", "Has a dog"]);
    for line in &shown.entries {
        assert_eq!((line.recorded, line.last_came_up), (None, None));
    }
    let by = shown.changed.map(|change| change.by);
    assert_eq!(by, Some(ChangeAuthor::Agent));
}

/// The notes' texts may hold 8,000 bytes together, and what would pass that
/// is refused and writes nothing. Where two writers left more, a note may
/// still change to a text no longer than its own.
#[tokio::test(start_paused = true)]
async fn refuses_a_note_over_the_limit() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let over = |len: &str| {
        format!(
            "Memory holds at most 8,000 bytes, and with this it would hold \
             {len}"
        )
    };

    // Bytes count, not characters: the short note's are 5 and 10.
    let long = "a".repeat(MAX_MEMORY_LEN - 10);
    let short = "é".repeat(5);
    client.dispatch(add_note(home, &long));
    client.dispatch(add_note(home, &format!("{short}b")));
    assert_eq!(memory_now(&mut watch, home).len, 7_990);
    assert_eq!(error_words(&watch), [over("8,001")]);
    client.dispatch(add_note(home, &short));
    let full = memory_now(&mut watch, home);
    assert_eq!((full.len, full.max_len), (8_000, 8_000));
    let mut ops = vec![add_op(&long, None), add_op(&short, None)];
    entry_ops_are(&platform, &writer, &ops).await;
    let entry = entry_id(&writer, &platform.servers(), home, &short);
    let note = full.entries.iter().find(|note| note.text == short);
    let id = note.expect("The short note").id.clone();

    // The home adds a note as if it hadn't read the last.
    let more = add_op(&"c".repeat(100), None);
    let op = more.clone();
    let body = Body::MemoryEntry { home, op };
    writer.write(&mut platform.servers(), home.into(), body);
    watch
        .until("the home's note", |w| memory_of(w, home).len == 8_100)
        .await;
    client.dispatch(change_note(home, &id, &"d".repeat(11)));
    assert_eq!(memory_now(&mut watch, home).len, 8_100);
    let refusals = [over("8,001"), over("8,101")];
    assert_eq!(error_words(&watch), refusals);

    // As long as the old text, and shorter.
    for (new, len) in [(10, 8_100), (5, 8_095)] {
        let text = "d".repeat(new);
        client.dispatch(change_note(home, &id, &text));
        let shown = memory_now(&mut watch, home);
        assert!(note_texts(&shown).contains(&text.as_str()));
        assert_eq!(shown.len, len);
    }
    assert_eq!(error_words(&watch), refusals);
    let same = change_op(entry, &"d".repeat(10));
    let shorter = change_op(entry, &"d".repeat(5));
    ops.extend([more, same, shorter]);
    entry_ops_are(&platform, &writer, &ops).await;
}

/// A note's text can't be blank: such an `add` or `change` is refused. A
/// change to the text that a note has, or that a line that waits has, is no
/// error. None of them writes anything.
#[tokio::test(start_paused = true)]
async fn writes_no_blank_or_unchanged_note() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let text = "Likes tea";
    write_text(&platform, &writer, &mut watch, home, text).await;
    client.dispatch(add_note(home, "Works on boats"));
    let before = memory_now(&mut watch, home);
    assert_eq!(note_texts(&before), ["Works on boats", "Likes tea"]);

    for note in &before.entries {
        let text = format!(" {}\n", note.text);
        client.dispatch(change_note(home, &note.id, &text));
    }
    assert_eq!(memory_now(&mut watch, home), before);
    assert_eq!(watch.errors, []);

    client.dispatch(add_note(home, " \n"));
    client.dispatch(change_note(home, &before.entries[0].id, ""));
    assert_eq!(memory_now(&mut watch, home), before);
    assert_eq!(error_words(&watch), ["A memory can't be empty"; 2]);

    // Had one of them written a record, it would come before this one's.
    client.dispatch(add_note(home, "Has a cat"));
    let ops = ["Works on boats", "Has a cat"].map(|text| add_op(text, None));
    entry_ops_are(&platform, &writer, &ops).await;
}

/// A change of a note of a home that the account doesn't have is refused as
/// its clearing is.
#[tokio::test(start_paused = true)]
async fn refuses_a_note_of_an_unknown_home() {
    let (client, platform, mut watch) = signed_up().await;
    let writer = Writer::of(&client);
    let home = HomeId::from_rng(&mut SysRng::new());
    let logged = || platform.servers().logs[&writer.account].len();
    let before = logged();
    client.dispatch(clear_memory(home));
    client.dispatch(add_note(home, "Likes tea"));
    client.dispatch(change_note(home, "An id", "Likes tea"));
    client.dispatch(remove_note(home, "An id"));
    watch.apply_sent();
    let refused = ErrorView::new(ErrorKind::Other, "That home doesn't exist");
    assert_eq!(watch.errors, vec![refused; 4]);

    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(logged(), before);
}

/// An entry without text, as erasing its record leaves it, is no note.
#[tokio::test(start_paused = true)]
async fn shows_no_note_for_an_entry_without_text() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let ops = ["", "Likes tea"].map(|text| add_op(text, None));
    let bodies = ops.clone().map(|op| Body::MemoryEntry { home, op });
    writer.write_all(&mut platform.servers(), home.into(), bodies);
    watch
        .until("the note", |w| !memory_of(w, home).entries.is_empty())
        .await;
    log_read(&client, &platform, &writer).await;
    let shown = memory_now(&mut watch, home);
    assert_eq!(note_texts(&shown), ["Likes tea"]);
    assert_eq!(shown.len, 9);
    entry_ops_are(&platform, &writer, &ops).await;
}

/// Memory turned off shows at once and is written as `false`; turned on
/// again, it is written as an older device writes it, without the field.
/// Neither wakes a home.
#[tokio::test(start_paused = true)]
async fn turns_memory_off_and_on() {
    let (client, platform, mut watch) = signed_up().await;
    let writer = Writer::of(&client);
    let written = |s: &Servers| {
        let settings = writer.read(s).settings().cloned();
        serde_json::to_value(settings).unwrap()
    };
    let shown = |w: &Watch| w.settings.as_ref().map(|s| s.memory);
    let set = |memory| Intent::SetSettings {
        model: None,
        model_fixed: false,
        mode: ApprovalMode::Ask,
        send: SendMode::Ask,
        memory,
    };
    watch.until("the settings", |w| shown(w).is_some()).await;
    assert_eq!(shown(&watch), Some(true));

    client.dispatch(set(false));
    watch.until("off", |w| shown(w) == Some(false)).await;
    let off = |s: &Servers| written(s)["memory"] == false;
    servers_hold(&platform, "off", off).await;

    client.dispatch(set(true));
    watch.until("on", |w| shown(w) == Some(true)).await;
    let on = |s: &Servers| {
        let written = written(s);
        written.is_object() && written.get("memory").is_none()
    };
    servers_hold(&platform, "on", on).await;
    assert_eq!(platform.servers().wakes, 0);
}

/// The model fixed for new chats shows at once and is written as `true`,
/// and stays so through a later change of another setting.
#[tokio::test(start_paused = true)]
async fn fixes_the_model_for_new_chats() {
    let (client, platform, mut watch) = signed_up().await;
    let writer = Writer::of(&client);
    let written = |s: &Servers| {
        let settings = writer.read(s).settings().cloned();
        serde_json::to_value(settings).unwrap()
    };
    let shown = |w: &Watch| w.settings.as_ref().map(|s| s.model_fixed);
    let set = |mode| Intent::SetSettings {
        model: None,
        model_fixed: true,
        mode,
        send: SendMode::Ask,
        memory: true,
    };
    watch.until("the settings", |w| shown(w).is_some()).await;
    assert_eq!(shown(&watch), Some(false));

    client.dispatch(set(ApprovalMode::Ask));
    watch.until("fixed", |w| shown(w) == Some(true)).await;
    let fixed = |s: &Servers| written(s)["model_fixed"] == true;
    servers_hold(&platform, "fixed", fixed).await;

    client.dispatch(set(ApprovalMode::Auto));
    let auto = |w: &Watch| {
        let settings = w.settings.as_ref();
        settings.is_some_and(|s| s.mode == ApprovalMode::Auto)
    };
    watch.until("auto", auto).await;
    assert_eq!(shown(&watch), Some(true));
    let kept = |s: &Servers| {
        let written = written(s);
        written["mode"] == "auto" && written["model_fixed"] == true
    };
    servers_hold(&platform, "auto, still fixed", kept).await;
}

/// The effort for new chats shows at once and is written, the settings
/// beside it as they were, is kept through a change of another, and is
/// cleared. None wakes a home.
#[tokio::test(start_paused = true)]
async fn sets_and_clears_the_effort_for_new_chats() {
    let (client, platform, mut watch) = signed_up().await;
    let writer = Writer::of(&client);
    let written = |s: &Servers| {
        let settings = writer.read(s).settings().cloned();
        serde_json::to_value(settings).unwrap()
    };
    let shown = |w: &Watch| {
        let settings = w.settings.as_ref();
        settings.map(|s| (s.effort.clone(), s.memory))
    };
    let high = || Some("high".to_owned());
    let set_effort = |effort| Intent::SetNewChatEffort { effort };
    let set_memory = |memory| Intent::SetSettings {
        model: Some("glm-5.3".to_owned()),
        model_fixed: true,
        mode: ApprovalMode::Auto,
        send: SendMode::Ask,
        memory,
    };
    watch.until("the settings", |w| shown(w).is_some()).await;
    assert_eq!(shown(&watch), Some((None, true)));

    client.dispatch(set_effort(high()));
    let first = Some((high(), true));
    watch
        .until("the first setting", |w| shown(w) == first)
        .await;
    for (intent, effort, memory) in [
        (set_memory(false), high(), false),
        (set_effort(None), None, false),
        (set_effort(high()), high(), false),
        (set_memory(true), high(), true),
    ] {
        client.dispatch(intent);
        let now = Some((effort.clone(), memory));
        watch.until("the change", |w| shown(w) == now).await;
        let holds = |s: &Servers| {
            let written = written(s);
            // Left out while on, as an older device writes it.
            let on = written.get("memory").is_none();
            written["effort"].as_str() == effort.as_deref()
                && on == memory
                && written["model"] == "glm-5.3"
                && written["model_fixed"] == true
                && written["mode"] == "auto"
        };
        servers_hold(&platform, "the change", holds).await;
    }
    assert_eq!(platform.servers().wakes, 0);
}

// --- About you --- //

/// What the user set about themselves holds at once, while the log holds
/// the record back and every home sleeps: each field set keeps the other,
/// and shows who changed it. A home's record shows as the agent's, and a
/// name too long is refused.
#[tokio::test(start_paused = true)]
async fn sets_about_the_user_while_the_log_holds_it() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let about = |w: &Watch| w.settings.as_ref().map(|s| s.about.clone());
    let by = |change: Option<ChangeView>| change.map(|change| change.by);
    watch.until("the settings", |w| about(w).is_some()).await;
    let shown = about(&watch).unwrap();
    assert_eq!((shown.name, shown.tz), (None, None));
    assert_eq!(shown.max_name_chars, 60);

    platform.servers().hold_appends = true;
    let set = |field| Intent::SetAbout { field };
    client.dispatch(set(AboutField::Name {
        name: " Robert\n".to_owned(),
    }));
    let tz = Some("America/New_York".to_owned());
    client.dispatch(set(AboutField::Tz { tz: tz.clone() }));
    watch
        .until("both", |w| about(w).is_some_and(|a| a.tz == tz))
        .await;
    let shown = about(&watch).unwrap();
    assert_eq!(shown.name.as_deref(), Some("Robert"));
    assert_eq!(by(shown.name_changed), Some(ChangeAuthor::User));
    assert_eq!(by(shown.tz_changed), Some(ChangeAuthor::User));
    assert_eq!(writer.read(&platform.servers()).about(), None);

    platform.servers().hold_appends = false;
    let logged = |s: &Servers| writer.read(s).about().map(|e| e.about.clone());
    let both = About {
        name: Some("Robert".to_owned()),
        tz: tz.clone(),
        rest: Map::new(),
    };
    servers_hold(&platform, "both", |s| logged(s).as_ref() == Some(&both))
        .await;

    // A home's agent clears the name, and the zone stays the user's.
    let cleared = About {
        name: None,
        ..both.clone()
    };
    writer.write(&mut platform.servers(), home.into(), Body::About(cleared));
    watch
        .until("the agent's", |w| {
            about(w).is_some_and(|a| a.name.is_none())
        })
        .await;
    let shown = about(&watch).unwrap();
    assert_eq!(by(shown.name_changed), Some(ChangeAuthor::Agent));
    assert_eq!(by(shown.tz_changed), Some(ChangeAuthor::User));

    let long = "a".repeat(61);
    client.dispatch(set(AboutField::Name { name: long }));
    watch.until("the refusal", |w| !w.errors.is_empty()).await;
    let messages = watch.errors.iter().map(|e| e.message.as_str());
    let messages = messages.collect::<Vec<_>>();
    assert_eq!(
        messages,
        ["A name has at most 60 characters, and this name has 61"]
    );
    assert_eq!(platform.servers().wakes, 0);
}

// --- Unattended wakes --- //

/// The cloud home's data disk, as the fake host has it.
fn data_disk() -> DataDiskId {
    DataDiskId::from_array([3; 16])
}

/// The data disk of the cloud home's computer made after its first was
/// deleted.
fn new_data_disk() -> DataDiskId {
    DataDiskId::from_array([6; 16])
}

/// Marks that the device saw the cloud home's disk open, as it does once
/// the tenant runs.
async fn saw_the_disk_open(platform: &TestPlatform) {
    let disk = format!("cloud-disk:{}", data_disk());
    platform.store(disk, Some(vec![1])).await.unwrap();
}

fn deposit(w: &Watch) -> Option<DepositView> {
    w.settings.as_ref().map(|settings| settings.deposit.clone())
}

fn kept(w: &Watch) -> bool {
    matches!(deposit(w), Some(DepositView::Kept { .. }))
}

/// Waits until the servers hold `done`.
async fn servers_hold(
    platform: &TestPlatform,
    what: &str,
    done: impl Fn(&Servers) -> bool,
) {
    poll_until(what, async || done(&platform.servers())).await;
}

/// Waits until the homes' poll, in a test where it alone reads the account
/// twice from one task, has acted on a listing made after this call: it
/// reads again only once it has acted on what it read before.
async fn homes_polled(platform: &TestPlatform) {
    let polls = platform.servers().poll_times_ms.len();
    servers_hold(platform, "later polls", |s| {
        s.poll_times_ms.len() > polls + 1
    })
    .await;
}

/// How many tasks have read the account, once the two that read it unasked
/// after a sign-up have: the homes' poll, and the log's going live. A later
/// one is then a read that something asked for.
async fn account_readers(platform: &TestPlatform) -> usize {
    servers_hold(platform, "first reads", |s| s.account_readers.len() >= 2)
        .await;
    platform.servers().account_readers.len()
}

/// The payment's state, as the UI shows it.
fn payment(watch: &Watch) -> Option<&PaymentState> {
    let payment = watch.credits.as_ref()?.payment.as_ref()?;
    Some(&payment.state)
}

fn ready_to_pay(watch: &Watch) -> bool {
    matches!(payment(watch), Some(PaymentState::Ready { .. }))
}

/// An active plan, with the week's allowance: its card saved for its
/// renewals if `card_saved`, else given by Lexe.
fn active_plan(card_saved: bool) -> PlanStatus {
    PlanStatus {
        name: "lexe.bot".to_owned(),
        paid_until: 1_802_592_000,
        renews: card_saved,
        renews_by: card_saved.then_some(WirePayMethod::Card),
        state: PlanState::Active,
        method: match card_saved {
            true => WirePayMethod::Card,
            false => WirePayMethod::Comp,
        },
        card_saved,
        allowance: Some(Allowance {
            micro: OFFER.allowance_micro,
            used_micro: 0,
            resets_at: 1_800_604_800,
        }),
        comeback: None,
        breaks_at: None,
        due: None,
        apple: None,
    }
}

/// A wallet that pays, connected as `kind` and named `name`.
fn connected_wallet(kind: WireWalletKind, name: &str) -> WalletStatus {
    WalletStatus {
        id: 1,
        kind,
        name: name.to_owned(),
        connected_at: 1_799_000_000,
        expires_at: None,
        standing: WireStanding::Ready,
    }
}

/// `client` started again on `device`, as after a restart, which unlocks as
/// the device keeps the account's secrets.
async fn restarted(
    client: Client,
    watch: Watch,
    device: &Arc<TestPlatform>,
) -> (Client, Watch) {
    drop((client, watch));
    let client = Client::new(config(), device.clone()).unwrap();
    let watch = Watch::new(&client);
    (client, watch)
}

/// A device signed up, on a dev stack, with the cloud home shown. Its
/// daily deposit check is a day away, as if just made, so only a session's
/// opening and the disk seen open check the deposit.
async fn signed_up() -> (Client, Arc<TestPlatform>, Watch) {
    let (client, platform) = client();
    let day_away = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 24 * 60 * 60;
    let last = json!({ "at": day_away, "failed": null }).to_string();
    let key = Ctx::LAST_CHECK.to_owned();
    platform.store(key, Some(last.into_bytes())).await.unwrap();
    sign_up_shown(client, platform).await
}

/// A device signed up as by [`signed_up`], but whose daily deposit check
/// runs at once, and every second after.
async fn signed_up_to_check() -> (Client, Arc<TestPlatform>, Watch) {
    let (client, platform) = client();
    sign_up_shown(client, platform).await
}

/// `client`, signed up, with the cloud home shown.
async fn sign_up_shown(
    client: Client,
    platform: Arc<TestPlatform>,
) -> (Client, Arc<TestPlatform>, Watch) {
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    (client, platform, watch)
}

/// Only a device that saw the cloud home's disk open leaves the cloud
/// home's key with the key host, and pins it in the log with its config's
/// digest. It checks again daily, never on the homes' poll, and deposits
/// again once the copy is past half its life.
#[tokio::test(start_paused = true)]
async fn keeps_the_cloud_homes_key() {
    let (client, platform, mut watch) = signed_up_to_check().await;
    let never_opened = Some(DepositView::NotKept {
        reason: NotKeptReason::NeverOpened,
    });
    watch
        .until("never opened", |w| deposit(w) == never_opened)
        .await;
    assert_eq!(platform.servers().deposits, 0);

    saw_the_disk_open(&platform).await;
    watch.until("kept", kept).await;
    let (state, config) = platform.servers().key_host.held.clone().unwrap();
    assert_eq!(state.service.as_deref(), Some("lexe-bot"));
    assert_eq!(state.data_disk_id, data_disk());
    // The copy shows kept before the log takes its pin.
    let writer = Writer::of(&client);
    let pinned = || !writer.read(&platform.servers()).deposits().is_empty();
    poll_until("the pin in the log", async || pinned()).await;
    let model = writer.read(&platform.servers());
    let pin = model.deposits().last().unwrap();
    let cert_key = platform.servers().key_host.host.cert_der.clone();
    let cert = x509_cert::Certificate::from_der(&cert_key).unwrap();
    let spki = cert.tbs_certificate().subject_public_key_info();
    assert_eq!(pin.key_host.cert_key, spki.subject_public_key.raw_bytes());
    let config = serde_json::to_vec(&config.unwrap()).unwrap();
    let digest = Sha256Digest::new(sha256::digest(&config).to_array());
    assert_eq!(pin.held.as_ref().unwrap().config_digest, digest);

    // The homes' poll doesn't check it; the daily check finds it fresh.
    let attests = platform.servers().key_host_attests;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(platform.servers().key_host_attests, attests);
    servers_hold(&platform, "daily check", |s| s.key_host_attests > attests)
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(platform.servers().deposits, 1);

    // Past half its life, the next check leaves it again.
    {
        let mut servers = platform.servers();
        let (state, _) = servers.key_host.held.as_mut().unwrap();
        state.cached_at -= 16 * 24 * 60 * 60;
        state.expires_at -= 16 * 24 * 60 * 60;
    }
    servers_hold(&platform, "a new deposit", |s| s.deposits == 2).await;
}

/// At the first wake, the device leaves the cloud home's key once its
/// follower sees the disk open, without waiting for another connect or the
/// daily check, which this device had just made.
#[tokio::test(start_paused = true)]
async fn deposits_once_the_first_wakes_disk_opens() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();

    // The first wake: its disk attaches, and the tenant runs.
    platform.servers().disk = Some(DataDiskState::Absent);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    platform.servers().attach_blank_disk();
    watch.until("kept", kept).await;
    assert_eq!(platform.servers().deposits, 1);
}

/// From a wake of this device's until the cloud home's disk opens, the
/// deposit shows as being left, even once the home is online and the check
/// its session's opening started found the disk never opened. A follower
/// that ends without seeing the disk open leaves it waiting for a wake.
#[tokio::test(start_paused = true)]
async fn shows_the_deposit_left_until_the_first_wakes_disk_opens() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let never_opened = Some(DepositView::NotKept {
        reason: NotKeptReason::NeverOpened,
    });
    // Whether no check runs, whether the disk opened, and the line.
    let check = || {
        client.inner().read(|state| {
            let account = &state.session.account().unwrap().state;
            let check = &account.deposit_check;
            let deposit = account.settings_view().deposit;
            (check.working.is_none(), check.opened, deposit)
        })
    };
    // The first wake: the home comes online before its disk attaches.
    let ends = platform.servers().check_ends;
    platform.servers().disk = Some(DataDiskState::Absent);
    lexebot_up(&platform, &client, home);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    watch.until("online", online(home)).await;
    poll_until("the opening's check", async || {
        platform.servers().check_ends > ends && check().0
    })
    .await;
    assert_eq!(check(), (true, Some(false), DepositView::Working));

    // The disk never opens, so the follower gives up.
    watch
        .until("never opened again", |w| deposit(w) == never_opened)
        .await;
    assert_eq!(platform.servers().deposits, 0);
}

/// The deposit's line says nothing while a check runs, until it finds
/// whether this device saw the cloud home's disk open, here that it didn't.
#[tokio::test(start_paused = true)]
async fn says_nothing_of_the_deposit_while_a_check_runs() {
    let (_client, _platform, mut watch) = signed_up_to_check().await;
    let never_opened = DepositView::NotKept {
        reason: NotKeptReason::NeverOpened,
    };
    watch
        .until("never opened", |w| {
            deposit(w).as_ref() == Some(&never_opened)
        })
        .await;
    // A check that ran before the log took the cloud home's record ends
    // knowing nothing, so the finding follows the last check.
    let shown = &watch.deposits;
    let last = [DepositView::Checking, never_opened];
    assert!(shown.ends_with(&last), "{shown:?}");
}

/// From the start of a wake of this device's, the deposit's line reads as
/// the copy being left, as the wake lets this device see the disk open.
#[tokio::test(start_paused = true)]
async fn shows_the_deposit_left_from_this_devices_wake() {
    let (client, platform, mut watch) = signed_up_to_check().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let never_opened = Some(DepositView::NotKept {
        reason: NotKeptReason::NeverOpened,
    });
    watch
        .until("never opened", |w| deposit(w) == never_opened)
        .await;

    // lexe.bot holds the wake's answer while it places the home.
    platform.servers().hold_wakes = true;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let placing = HomeState::Waking {
        step: WakeStep::Placing,
    };
    watch.until("placing", state_is(home, placing)).await;
    assert_eq!(deposit(&watch), Some(DepositView::Working));
}

/// A wake of this device's that fails leaves the deposit's line asking for
/// a wake again.
#[tokio::test(start_paused = true)]
async fn asks_for_a_wake_again_once_this_devices_wake_fails() {
    let (client, platform, mut watch) = signed_up_to_check().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let never_opened = DepositView::NotKept {
        reason: NotKeptReason::NeverOpened,
    };
    watch
        .until("never opened", |w| {
            deposit(w).as_ref() == Some(&never_opened)
        })
        .await;

    let from = watch.deposits.len();
    let words = "lexe.cloud: No host is free right now. Wake it again in a \
                 few minutes.";
    platform.servers().fail_wakes =
        vec![refused(503, BotErrorKind::NoHostCapacity, words)];
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let no_room = HomeState::Failed {
        error: ErrorView::no_host_room(),
    };
    watch
        .until("the wake's failure", state_is(home, no_room))
        .await;
    watch
        .until("never opened again", |w| {
            w.deposits.len() > from + 1
                && deposit(w) == Some(never_opened.clone())
        })
        .await;
    assert_eq!(watch.deposits[from..], [DepositView::Working, never_opened]);
}

/// The deposit's line goes straight from the copy being left to kept as
/// the check that left it ends, before the log takes its record.
#[tokio::test(start_paused = true)]
async fn shows_the_deposit_kept_before_the_log_has_it() {
    let (client, platform, mut watch) = signed_up_to_check().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let never_opened = Some(DepositView::NotKept {
        reason: NotKeptReason::NeverOpened,
    });
    watch
        .until("never opened", |w| deposit(w) == never_opened)
        .await;
    platform.servers().disk = Some(DataDiskState::Absent);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    watch
        .until("left", |w| deposit(w) == Some(DepositView::Working))
        .await;

    // The log holds the check's record back as the disk opens.
    let from = watch.deposits.len();
    platform.servers().hold_appends = true;
    platform.servers().attach_blank_disk();
    watch.until("kept", kept).await;
    assert!(
        matches!(watch.deposits[from..], [DepositView::Kept { .. }]),
        "{:?}",
        watch.deposits
    );
    let model = Writer::of(&client).read(&platform.servers());
    assert!(model.deposits().is_empty());
}

/// A check asked for while another runs follows it. So the first wake's
/// disk, which opens as a check that read it never opened ends, gets the
/// deposit without waiting for the daily check.
#[tokio::test(start_paused = true)]
async fn checks_again_when_asked_during_a_check() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();

    // The first wake: the home comes online before its disk attaches, and
    // the check its session's opening starts finds the disk never opened,
    // held as it ends.
    let ends = {
        let mut servers = platform.servers();
        servers.hold_check_ends = true;
        servers.disk = Some(DataDiskState::Absent);
        servers.check_ends
    };
    lexebot_up(&platform, &client, home);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    servers_hold(&platform, "a check's end", |s| s.check_ends > ends).await;

    // The disk opens meanwhile, and the follower asks for a check right
    // after it marks the disk.
    platform.servers().attach_blank_disk();
    until_disk_known(&platform).await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    platform.servers().hold_check_ends = false;
    watch.until("kept", kept).await;
    assert_eq!(platform.servers().deposits, 1);
}

/// A check before the log takes the last check's record counts that record,
/// and leaves the deposit no second time.
#[tokio::test(start_paused = true)]
async fn deposits_once_while_the_log_lacks_the_record() {
    let (client, platform, mut watch) = signed_up_to_check().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().disk = Some(DataDiskState::Absent);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    platform.servers().hold_appends = true;
    platform.servers().attach_blank_disk();
    servers_hold(&platform, "a deposit", |s| s.deposits == 1).await;

    // Two more checks start, so the first of them has ended.
    let attests = platform.servers().key_host_attests;
    servers_hold(&platform, "two more checks", |s| {
        s.key_host_attests >= attests + 2
    })
    .await;
    assert_eq!(platform.servers().deposits, 1);
    platform.servers().hold_appends = false;
    watch.until("kept", kept).await;
}

/// A routine's run, or a try of it, that stopped for an approval while its
/// home sleeps shows waiting for the user, in its chat and its routine, not
/// working, until this device answers; then the answer is on its way.
#[tokio::test(start_paused = true)]
async fn shows_a_chat_waiting_for_you() {
    for tried in [false, true] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        let writer = Writer::of(&client);
        let (chat, call) =
            writer.routine_waits_as(&mut platform.servers(), home, tried);
        let run = |w: &Watch| {
            let summary = w.chats.iter().find(|c| c.id == chat.to_string());
            summary.map(|c| c.run)
        };
        let waiting =
            |w: &Watch| w.routines.first().and_then(|r| r.waiting.clone());
        watch
            .until("waiting", |w| run(w) == Some(RunView::WaitingApproval))
            .await;
        let in_its_chat = Some(WaitingView {
            chat: chat.to_string(),
            since: 1_700_000_060_000,
        });
        watch
            .until("in its chat, since its call", |w| waiting(w) == in_its_chat)
            .await;

        client.dispatch(Intent::Approve {
            chat: chat.to_string(),
            call: call.to_string(),
            allow: true,
        });
        watch
            .until("answering", |w| run(w) == Some(RunView::Queued))
            .await;
        watch.until("answered", |w| waiting(w).is_none()).await;
    }
}

/// A routine that was to run once and never did says, if it is off, that
/// it won't run. One that is on, which its home runs late, one that ran,
/// and one whose time is ahead say nothing, and one that ran is done.
#[tokio::test(start_paused = true)]
async fn says_what_becomes_of_a_missed_routine() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    // One that ran, though its run waits for an approval.
    writer.routine_waits(&mut platform.servers(), home);
    let once = |id, at, enabled| Routine {
        id: RoutineId::from_array([id; 16]),
        home,
        schedule: Schedule::At { at }.into(),
        prompt: format!("Routine {id}"),
        name: None,
        chat: None,
        own_chat: None,
        enabled,
        auto: false,
        deleted: false,
        rest: Map::new(),
    };
    let (past, ahead) = (1_000_000_000_000, 4_000_000_000_000);
    let routines = [
        once(2, past, true),
        once(3, past, false),
        once(4, ahead, true),
    ];
    for routine in routines {
        let body = Body::Routine { routine, re: None };
        writer.write(&mut platform.servers(), home.into(), body);
    }
    // In the order of their ids.
    let missed =
        |w: &Watch| w.routines.iter().map(|r| r.missed).collect::<Vec<_>>();
    let wont_run = Some(MissedView::WontRun { at: past });
    let shown = vec![None, None, wont_run, None];
    watch.until("missed", |w| missed(w) == shown).await;
    let done = watch.routines.iter().map(|r| r.done).collect::<Vec<_>>();
    assert_eq!(done, [true, false, false, false]);
}

/// Saving a routine that is on wakes its cloud home, which writes it and
/// leaves its alarm.
#[tokio::test(start_paused = true)]
async fn saving_a_routine_wakes_its_home() {
    let (client, platform, _watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    assert_eq!(platform.servers().wakes, 0);

    client.dispatch(Intent::SaveRoutine {
        id: None,
        home: home.to_string(),
        schedule: ScheduleView::At {
            at: 4_000_000_000_000,
        },
        prompt: "Water the plants".to_owned(),
        name: None,
        posts: Some(RoutineChatView::Fresh),
        enabled: true,
        auto: false,
    });
    servers_hold(&platform, "a wake", |s| s.wakes == 1).await;
}

/// A run by hand asks the routine's home for it and wakes the home, as a
/// message does, whether the routine is on or off; its row reads `running`
/// until the home answers. One that fails or stops says so.
#[tokio::test(start_paused = true)]
async fn running_a_routine_by_hand_wakes_its_home() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let routine = |byte, enabled| Routine {
        id: RoutineId::from_array([byte; 16]),
        home,
        schedule: Schedule::At {
            at: 4_000_000_000_000,
        }
        .into(),
        prompt: "Water the plants".to_owned(),
        name: None,
        chat: None,
        own_chat: None,
        enabled,
        auto: false,
        deleted: false,
        rest: Map::new(),
    };
    let (on, off) = (routine(1, true), routine(2, false));
    for routine in [&on, &off] {
        let routine = routine.clone();
        let body = Body::Routine { routine, re: None };
        writer.write(&mut platform.servers(), home.into(), body);
    }
    watch.until("the routines", |w| w.routines.len() == 2).await;

    // In the order of their ids.
    let running =
        |w: &Watch| w.routines.iter().map(|r| r.running).collect::<Vec<_>>();
    // Off or on, the routine's ask is written and wakes its home: the first
    // from asleep.
    for (routine, flags) in [(&off, [false, true]), (&on, [true, false])] {
        client.dispatch(Intent::RunRoutine {
            id: routine.id.to_string(),
        });
        servers_hold(&platform, "a wake", |s| s.wakes > 0).await;
        watch.until("running", |w| running(w) == flags).await;
        let asked = |s: &Servers| writer.read(s).pending(&home).count() == 1;
        servers_hold(&platform, "the ask", asked).await;
        let pending = writer
            .read(&platform.servers())
            .pending(&home)
            .cloned()
            .collect::<Vec<_>>();
        let [asked] = &pending[..] else {
            panic!("{pending:?}");
        };
        let run = Request::RunRoutine {
            routine: routine.id,
        };
        assert_eq!((asked.chat, &asked.request), (None, &run));

        let ack = Body::Ack {
            re: asked.re,
            outcome: Outcome::Done,
            cut: false,
        };
        writer.write(&mut platform.servers(), home.into(), ack);
        watch.until("run", |w| running(w) == [false, false]).await;
    }
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);

    let too_old = "This lexebot is too old for lexe.bot until it updates";
    let failed = Outcome::Failed {
        message: too_old.to_owned(),
    };
    for (outcome, error) in [
        (failed, format!("Couldn't run the routine. {too_old}.")),
        (
            Outcome::Stopped,
            "Couldn't run the routine. Try again.".to_owned(),
        ),
    ] {
        let errors = watch.errors.len();
        client.dispatch(Intent::RunRoutine {
            id: on.id.to_string(),
        });
        let asked = |s: &Servers| writer.read(s).pending(&home).count() == 1;
        servers_hold(&platform, "the run", asked).await;
        let re = writer
            .read(&platform.servers())
            .pending(&home)
            .next()
            .unwrap()
            .re;
        let ack = Body::Ack {
            re,
            outcome,
            cut: false,
        };
        writer.write(&mut platform.servers(), home.into(), ack);
        watch.until("the error", |w| w.errors.len() > errors).await;
        assert_eq!(watch.errors[errors].message, error);
    }
}

/// The answer a turn waits for wakes the asleep cloud home, which takes it
/// from the log once up.
#[tokio::test(start_paused = true)]
async fn an_answer_wakes_its_home() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let (chat, call) = writer.routine_waits(&mut platform.servers(), home);
    let waiting = |w: &Watch| {
        let run = w.chats.first().map(|c| c.run);
        run == Some(RunView::WaitingApproval)
    };
    watch.until("waiting", waiting).await;
    assert_eq!(platform.servers().wakes, 0);

    client.dispatch(Intent::Approve {
        chat: chat.to_string(),
        call: call.to_string(),
        allow: true,
    });
    servers_hold(&platform, "a wake", |s| s.wakes == 1).await;
}

/// A chat on `home`, open on this device, that another device started and
/// the home answered: the chat, its message's node and the reply's.
async fn an_answered_chat(
    client: &Client,
    platform: &TestPlatform,
    watch: &mut Watch,
    home: HomeId,
) -> (ChatId, NodeId, NodeId) {
    let writer = Writer::of(client);
    let chat = ChatId::from_rng(&mut SysRng::new());
    let request = Request::NewChat {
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
    let body = Body::Request {
        home,
        chat: None,
        request,
        run: None,
        trial: None,
    };
    let path = {
        let mut servers = platform.servers();
        writer.write(&mut servers, Writer::device(), body);
        writer.answer(&mut servers, home);
        let model = writer.read(&servers);
        model
            .path(&chat)
            .iter()
            .map(|node| node.id)
            .collect::<Vec<_>>()
    };
    let [user, reply] = path[..] else {
        unreachable!("A message and its reply");
    };
    let id = chat.to_string();
    watch
        .until("the chat", |w| w.chats.iter().any(|c| c.id == id))
        .await;
    client.dispatch(Intent::OpenChat {
        chat: Some(id.clone()),
    });
    // The answer is in once the client reads that the turn ended, which
    // may be after it shows the reply.
    let shown = reply.to_string();
    let answered = |w: &Watch| {
        let summary = w.chats.iter().find(|c| c.id == id);
        let idle = summary.is_some_and(|c| c.run == RunView::Idle);
        idle && w.last_reply() == Some(shown.as_str())
    };
    watch.until("the answer", answered).await;
    (chat, user, reply)
}

/// A new chat, a send, an edit and a regeneration each wake the asleep
/// cloud home, with no focus first, and are answered.
#[tokio::test(start_paused = true)]
async fn a_turn_wakes_its_home() {
    for turn in 0..4 {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        let (chat, user, reply) =
            an_answered_chat(&client, &platform, &mut watch, home).await;
        let chat = chat.to_string();
        client.dispatch(match turn {
            0 => Intent::Send {
                chat: None,
                text: "New".to_owned(),
                model: None,
                effort: None,
                names_effort: false,
                attachments: Vec::new(),
                bot: None,
            },
            1 => Intent::Send {
                chat: Some(chat),
                text: "More".to_owned(),
                model: None,
                effort: None,
                names_effort: false,
                attachments: Vec::new(),
                bot: None,
            },
            2 => Intent::Edit {
                chat,
                node: user.to_string(),
                text: "Hello".to_owned(),
            },
            _ => Intent::Regenerate {
                chat,
                node: reply.to_string(),
            },
        });
        servers_hold(&platform, "a wake", |s| s.wakes == 1).await;
        provisioned(&platform, 1).await;

        // The request is logged apart from the wake, so it may not be in
        // the log yet, and an answer answers only what is.
        let writer = Writer::of(&client);
        let asked = |s: &Servers| writer.read(s).pending(&home).count() == 1;
        servers_hold(&platform, "the logged request", asked).await;
        writer.answer(&mut platform.servers(), home);
        let reply = reply.to_string();
        let answered = |w: &Watch| w.last_reply().is_some_and(|r| r != reply);
        watch
            .until(&format!("the answer to {turn}"), answered)
            .await;
        assert_eq!(platform.servers().wakes, 1, "{turn}");
    }
}

/// A send while the account may spend nothing wakes nothing, as the server
/// would refuse. Once a read finds that it may, the home is woken once,
/// though a send then asks too.
#[tokio::test(start_paused = true)]
async fn a_send_wakes_its_home_once_the_account_may_spend() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().spendable_micro = Some(0);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let out = |out: bool| {
        move |w: &Watch| {
            w.credits
                .as_ref()
                .is_some_and(|c| credit_reason(c).is_some() == out)
        }
    };
    watch.until("no credit", out(true)).await;
    let send = |text: &str| Intent::Send {
        chat: None,
        text: text.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    };

    client.dispatch(send("Hi"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    {
        let servers = platform.servers();
        assert_eq!((servers.refused_wakes, servers.wakes), (0, 0));
    }

    platform.servers().spendable_micro = Some(5_000_000);
    watch.until("credit", out(false)).await;
    client.dispatch(send("Again"));
    provisioned(&platform, 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let servers = platform.servers();
    assert_eq!(servers.wakes, 1);
    assert_eq!(servers.provisioned.len(), 1);
}

/// A send whose read of the credit finds that the account may spend again
/// wakes the cloud home once: the read wakes it for the send, which asks to
/// wake it too.
#[tokio::test(start_paused = true)]
async fn a_send_that_finds_credit_wakes_once() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().spendable_micro = Some(0);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let out = |w: &Watch| {
        w.credits
            .as_ref()
            .is_some_and(|c| credit_reason(c).is_some())
    };
    watch.until("no credit", out).await;

    platform.servers().spendable_micro = Some(5_000_000);
    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    provisioned(&platform, 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let servers = platform.servers();
    assert_eq!(servers.wakes, 1);
    assert_eq!(servers.provisioned.len(), 1);
}

/// A send while the cloud home wakes joins that wake, and the home never
/// shows asleep on its way up.
#[tokio::test(start_paused = true)]
async fn a_send_joins_the_wake_under_way() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().hold_wakes = true;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let state = |w: &Watch| {
        let shown = w.homes.iter().find(|h| h.id == home.to_string());
        shown.map(|h| h.state.clone())
    };
    let waking = |w: &Watch| matches!(state(w), Some(HomeState::Waking { .. }));
    watch.until("waking", waking).await;

    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    platform.servers().hold_wakes = false;
    provisioned(&platform, 1).await;
    lexebot_up(&platform, &client, home);
    let asleep = std::cell::Cell::new(false);
    watch
        .until("online", |w| {
            asleep.set(asleep.get() || state(w) == Some(HomeState::Asleep));
            online(home)(w)
        })
        .await;
    assert!(!asleep.get());
    let servers = platform.servers();
    assert_eq!(servers.wakes, 1);
    assert_eq!(servers.provisioned.len(), 1);
}

/// A rename, a model, an effort, a rewind, a branch shown or a fork each
/// wake the asleep cloud home, as none takes effect before the home has
/// answered.
#[tokio::test(start_paused = true)]
async fn a_chat_change_wakes_its_home() {
    for change in 0..6 {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        let (chat, user, reply) =
            an_answered_chat(&client, &platform, &mut watch, home).await;
        let chat = chat.to_string();
        client.dispatch(match change {
            0 => Intent::Rename {
                chat,
                title: "Cats".to_owned(),
            },
            1 => Intent::SetModel {
                chat,
                model: "kimi-k3".to_owned(),
            },
            2 => Intent::Rewind {
                chat,
                node: user.to_string(),
            },
            3 => Intent::ShowBranch {
                chat,
                node: user.to_string(),
            },
            4 => Intent::SetEffort {
                chat,
                effort: Some("high".to_owned()),
            },
            _ => Intent::Fork {
                chat,
                node: Some(reply.to_string()),
            },
        });
        let what = format!("the wake for {change}");
        servers_hold(&platform, &what, |s| s.wakes == 1).await;
        provisioned(&platform, 1).await;
    }
}

/// A routine waits for a device while its home's alarm finds lexe.cloud
/// keeping no copy of the cloud home's key.
#[tokio::test(start_paused = true)]
async fn a_routine_waits_for_a_device() {
    let (client, platform, mut watch) = signed_up_to_check().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let routine = Routine {
        id: RoutineId::from_array([1; 16]),
        home,
        schedule: Schedule::At { at: 0 }.into(),
        prompt: "Water the plants".to_owned(),
        name: None,
        chat: None,
        own_chat: None,
        enabled: true,
        auto: false,
        deleted: false,
        rest: Map::new(),
    };
    let body = Body::Routine { routine, re: None };
    Writer::of(&client).write(&mut platform.servers(), home.into(), body);
    let waits =
        |w: &Watch| w.routines.first().map(|routine| routine.waits_for_device);
    watch
        .until("the routine", |w| waits(w) == Some(false))
        .await;

    platform.servers().alarm = Some(AlarmStatus {
        at: 0,
        outcome: Some(AlarmOutcome::NoDeposit),
    });
    watch.until("waits", |w| waits(w) == Some(true)).await;
}

/// A key host on a new VM, as after lexe.cloud rolls its hosts, leaves the
/// copy on the old one an earlier copy, and takes a new one. A later hostd
/// on the same VM dropped the copy as it started.
#[tokio::test(start_paused = true)]
async fn moves_to_a_new_key_host() {
    let (client, platform, mut watch) = signed_up_to_check().await;
    saw_the_disk_open(&platform).await;
    watch.until("kept", kept).await;

    let earlier = |n: usize| {
        move |w: &Watch| {
            let settings = w.settings.as_ref();
            kept(w) && settings.is_some_and(|s| s.earlier_deposits.len() == n)
        }
    };
    {
        let mut servers = platform.servers();
        servers.key_host = servers.key_host.restarted(false);
    }
    servers_hold(&platform, "the new copy", |s| s.deposits == 2).await;
    watch.until("an earlier copy", earlier(1)).await;

    {
        let mut servers = platform.servers();
        servers.key_host = servers.key_host.restarted(true);
    }
    servers_hold(&platform, "the next copy", |s| s.deposits == 3).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    watch.until("still one earlier copy", earlier(1)).await;
    let model = Writer::of(&client).read(&platform.servers());
    let dropped = model.deposits().iter().filter(|d| d.held.is_none());
    assert_eq!(dropped.count(), 1);
}

/// Deleting the account takes the deposit back from the key host that holds
/// it now, which lexe.cloud handed it off to: lexe.cloud keeps a deleted
/// user's deposit until it expires.
#[tokio::test(start_paused = true)]
async fn deleting_the_account_withdraws_a_deposit_that_moved() {
    let (client, platform, mut watch) = deposited_then_handed_off().await;
    client.dispatch(Intent::DeleteAccount {
        password: Secret::new(PASSWORD),
    });
    let deleted = forgotten(ErrorView::account_deleted_here(&[]));
    watch.until("deleted", deleted).await;
    let servers = platform.servers();
    assert!(servers.key_host.held.is_none());
    assert_eq!(servers.deposits, 2);
    assert_eq!(servers.deleted_accounts.len(), 1);
}

/// A deposit that lexe.cloud handed off to a new key host is followed there,
/// and kept as it is; past half its life, it is replaced on that key host,
/// and no earlier copy is left.
#[tokio::test(start_paused = true)]
async fn replaces_a_deposit_on_the_key_host_it_moved_to() {
    let (client, platform, mut watch) = deposited_then_handed_off().await;
    let here = platform.servers().key_host.host.cert_key();
    let writer = Writer::of(&client);
    servers_hold(&platform, "the pin moved", |s| {
        let model = writer.read(s);
        let mut deposits = model.deposits().iter();
        deposits.any(|d| d.key_host.cert_key == here.as_slice())
    })
    .await;
    // Checks run one at a time, and each attests the key host, so by the
    // second attestation from now, the check after the move has ended.
    let attests = platform.servers().key_host_attests;
    servers_hold(&platform, "a later check", |s| {
        s.key_host_attests >= attests + 2
    })
    .await;
    assert_eq!(platform.servers().deposits, 1);

    let half_life = 15 * 24 * 60 * 60;
    let deposited_at = {
        let mut servers = platform.servers();
        let (state, _) = servers.key_host.held.as_mut().unwrap();
        state.cached_at -= half_life + 1;
        state.expires_at -= half_life + 1;
        state.cached_at
    };
    servers_hold(&platform, "replaced", |s| s.deposits == 2).await;
    let (state, _) = platform.servers().key_host.held.clone().unwrap();
    assert!(state.cached_at > deposited_at);
    let replaced = |w: &Watch| {
        let settings = w.settings.as_ref();
        let kept = DepositView::Kept {
            expires_at: state.expires_at,
        };
        deposit(w) == Some(kept)
            && settings.is_some_and(|s| s.earlier_deposits.is_empty())
    };
    watch.until("replaced", replaced).await;
}

/// A device signed up with the deposit kept, whose key host then hands it
/// off to a new one, as lexe.cloud does when it rolls its key hosts.
async fn deposited_then_handed_off() -> (Client, Arc<TestPlatform>, Watch) {
    let (client, platform, mut watch) = signed_up_to_check().await;
    saw_the_disk_open(&platform).await;
    watch.until("kept", kept).await;
    platform.servers().hand_off();
    (client, platform, watch)
}

/// A key host gets nothing when its certificate's key didn't sign its
/// answers, or when it releases by another policy than the device verified
/// it by; the device shows why.
#[tokio::test(start_paused = true)]
async fn refuses_a_key_host_that_fails_a_check() {
    let (_client, platform, mut watch) = signed_up_to_check().await;
    platform.servers().key_host.forges = true;
    saw_the_disk_open(&platform).await;
    let failed = |w: &Watch| match deposit(w) {
        Some(DepositView::NotKept {
            reason: NotKeptReason::Failed { error },
        }) => Some(error.message),
        _ => None,
    };

    watch.until("failed", |w| failed(w).is_some()).await;
    let error = failed(&watch).unwrap();
    assert!(error.contains("failed a check of its records"), "{error}");

    {
        let mut servers = platform.servers();
        servers.key_host.forges = false;
        servers.key_host.policy = TargetPolicy::Log(TestLog::new().policy);
    }
    let other_policy = |w: &Watch| {
        failed(w).is_some_and(|error| error.contains("another policy"))
    };
    watch.until("another policy", other_policy).await;
    assert_eq!(platform.servers().deposits, 0);
}

/// With a release log pinned, a key host that only fake evidence vouches
/// for gets nothing, as provisioning refuses such a host.
#[tokio::test(start_paused = true)]
async fn deposits_only_with_a_key_host_its_log_proves() {
    let config = Config {
        environment: Environment::Staging,
        release_log: Some(TestLog::new().policy),
        ..config()
    };
    let (client, platform) = client_with(config);
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    saw_the_disk_open(&platform).await;
    let failed = |w: &Watch| {
        let reason = Some(DepositView::NotKept {
            reason: NotKeptReason::Failed {
                error: ErrorView::new(
                    ErrorKind::Other,
                    "The relay proved no release from the log",
                ),
            },
        });
        deposit(w) == reason
    };
    watch.until("refused", failed).await;
    assert_eq!(platform.servers().deposits, 0);

    // Settings show the failed check of the key host, and the log trusted.
    let verification = watch.settings.clone().unwrap().verification;
    let key_host = verification.key_host;
    assert_eq!(key_host.passed, None);
    let error = key_host.failed.unwrap().error;
    assert_eq!(error, "The relay proved no release from the log");
    let log = verification.log.unwrap();
    assert_eq!(log.name, TestLog::new().policy.log_name);
    assert_eq!(log.key, TestLog::new().policy.log_key.to_string());
}

/// A wake's check of the cloud home's host and a deposit's check of the key
/// host show in Settings, each as its own, and are kept: a restart reads
/// them back, unless mangled, and a sign-out deletes them.
#[tokio::test(start_paused = true)]
async fn keeps_its_checks_of_the_hosts() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let verification =
        |w: &Watch| w.settings.as_ref().map(|s| s.verification.clone());
    let none = HostCheckView {
        passed: None,
        failed: None,
    };
    let unchecked = verification(&watch).unwrap();
    assert_eq!(
        (unchecked.cloud_home, unchecked.key_host),
        (none.clone(), none)
    );

    // The first wake checks the cloud home's host, and the deposit that
    // its disk's opening leaves checks the key host. A dev stack's hosts
    // prove only that they answered on the connection checked.
    platform.servers().disk = Some(DataDiskState::Absent);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    platform.servers().attach_blank_disk();
    let both = |w: &Watch| {
        verification(w).is_some_and(|v| {
            v.cloud_home.passed.is_some() && v.key_host.passed.is_some()
        })
    };
    watch.until("both checked", both).await;
    let checked = verification(&watch).unwrap();
    let cloud_home = checked.cloud_home.passed.clone().unwrap();
    assert_eq!(cloud_home.proof, None);
    assert_eq!(checked.log, None);
    assert!(!checked.computer);
    let cloud_url = config().cloud_url;
    assert_eq!(checked.verify_url, format!("{cloud_url}/verify"));

    // A restart reads the cloud home's check back, which no wake made anew.
    let restart = async |client: Client, watch: Watch| {
        drop(watch);
        drop(client);
        let client = Client::new(config(), platform.clone()).unwrap();
        let mut watch = Watch::new(&client);
        watch.until("ready again", Watch::ready).await;
        watch.until("the settings", |w| w.settings.is_some()).await;
        (client, watch)
    };
    let (client, watch) = restart(client, watch).await;
    let read = verification(&watch).unwrap().cloud_home;
    assert_eq!(read.passed, Some(cloud_home));

    // A mangled one reads as none.
    let key = "host-checks:cloud-home".to_owned();
    let mangled = b"{\"passed\":".to_vec();
    platform.store(key, Some(mangled)).await.unwrap();
    let (client, mut watch) = restart(client, watch).await;
    let read = verification(&watch).unwrap().cloud_home;
    assert_eq!(read.passed, None);

    // A sign-out deletes what the device kept of them.
    client.dispatch(Intent::SignOut);
    watch
        .until("signed out", |w| {
            matches!(w.session, Some(SessionView::SignedOut { .. }))
        })
        .await;
    for key in ["host-checks:cloud-home", "host-checks:key-host"] {
        let kept = platform.native.load(key.to_owned()).await.unwrap();
        assert_eq!(kept, None, "{key}");
    }
}

/// A device leaves a deposit whose config a later build laid out while the
/// key host holds it, though its config digests otherwise.
#[tokio::test(start_paused = true)]
async fn leaves_a_later_builds_deposit() {
    let (client, platform, _watch, pin) = deposited().await;
    let later = HeldDeposit {
        config_digest: Sha256Digest::new([7; 32]),
        config_version: HomeConfig::VERSION + 1,
        ..pin.held.clone().unwrap()
    };
    pin_elsewhere(&client, &platform, &pin, later.clone()).await;
    checked_again(&platform).await;
    assert_eq!(platform.servers().deposits, 1);
    let model = Writer::of(&client).read(&platform.servers());
    assert_eq!(model.deposits().last().unwrap().held, Some(later));
}

/// A device replaces a deposit an older build left of the same config,
/// which, laid out before versions, digests otherwise.
#[tokio::test(start_paused = true)]
async fn replaces_a_deposit_from_before_versions() {
    replaces_an_older_deposit(0).await;
}

/// A device replaces a deposit of version 1, so that a release starts
/// `lexebot` with a config that names no provider.
#[tokio::test(start_paused = true)]
async fn replaces_a_deposit_of_version_1() {
    replaces_an_older_deposit(1).await;
}

/// A device replaces a deposit an older build left of the same config at
/// `version`, which named its provider.
async fn replaces_an_older_deposit(version: u32) {
    let (client, platform, _watch, pin) = deposited().await;
    let (_, config) = platform.servers().key_host.held.clone().unwrap();
    let config = serde_json::from_value::<HomeConfig>(config.unwrap());
    let config = HomeConfig {
        config_version: version,
        provider_url: Some("http://127.0.0.1:7445/v1".to_owned()),
        ..config.unwrap()
    };
    let config = serde_json::to_vec(&config).unwrap();
    let held = pin.held.clone().unwrap();
    let older = HeldDeposit {
        config_digest: Sha256Digest::new(sha256::digest(&config).to_array()),
        config_version: version,
        ..held.clone()
    };
    pin_elsewhere(&client, &platform, &pin, older).await;
    let writer = Writer::of(&client);
    servers_hold(&platform, "the deposit again", |s| {
        let model = writer.read(s);
        let pin = model.deposits().last().unwrap().held.as_ref().unwrap();
        pin.config_digest == held.config_digest
            && pin.config_version == HomeConfig::VERSION
    })
    .await;
    assert_eq!(platform.servers().deposits, 2);
}

/// A device leaves a deposit of its own version and config be, though
/// another device left it.
#[tokio::test(start_paused = true)]
async fn leaves_a_deposit_of_its_version_and_config() {
    let (client, platform, _watch, pin) = deposited().await;
    let held = pin.held.clone().unwrap();
    pin_elsewhere(&client, &platform, &pin, held.clone()).await;
    checked_again(&platform).await;
    assert_eq!(platform.servers().deposits, 1);
    let model = Writer::of(&client).read(&platform.servers());
    let last = model.deposits().last().unwrap();
    assert_eq!(last.held, Some(held));
}

/// A device signed up, and its pin of the cloud home's deposit once the
/// log holds it.
async fn deposited() -> (Client, Arc<TestPlatform>, Watch, Deposit) {
    let (client, platform, mut watch) = signed_up_to_check().await;
    saw_the_disk_open(&platform).await;
    watch.until("kept", kept).await;
    let writer = Writer::of(&client);
    let pin = |s: &Servers| writer.read(s).deposits().last().cloned();
    servers_hold(&platform, "the pin", |s| pin(s).is_some()).await;
    let pin = pin(&platform.servers()).unwrap();
    (client, platform, watch, pin)
}

/// Pins `held` on `pin`'s key host as another device, and waits until
/// `client` reads it.
async fn pin_elsewhere(
    client: &Client,
    platform: &TestPlatform,
    pin: &Deposit,
    held: HeldDeposit,
) {
    let body = Body::Deposit(Deposit {
        key_host: pin.key_host.clone(),
        held: Some(held.clone()),
    });
    let writer = Writer::of(client);
    writer.write(&mut platform.servers(), Writer::device(), body);
    for _ in 0..1000 {
        let read = client.inner().read(|state| {
            let account = state.session.account().expect("Unlocked");
            let deposits = account.state.model.deposits();
            deposits
                .last()
                .is_some_and(|d| d.held.as_ref() == Some(&held))
        });
        if read {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("The client never read the pin");
}

/// Waits until a check that began after this call has ended. Checks run
/// one at a time and each attests the key host, so by the third attestation
/// from now, the second check has ended.
async fn checked_again(platform: &TestPlatform) {
    let attests = platform.servers().key_host_attests;
    servers_hold(platform, "a later check", |s| {
        s.key_host_attests >= attests + 3
    })
    .await;
}

/// The account's credit shows as the server says it, in micro-dollars, and
/// follows it. A failed read keeps the last balance.
#[tokio::test(start_paused = true)]
async fn shows_the_accounts_credit() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().balance_micro = 12_345_678;
    sign_up(&client, &mut watch).await;
    let balance = |micro| {
        move |w: &Watch| {
            w.credits.as_ref().map(|c| c.balance_micro) == Some(micro)
        }
    };
    watch.until("the credit", balance(12_345_678)).await;
    platform.servers().balance_micro = -1;
    watch.until("no credit", balance(-1)).await;

    // Reads that fail show no error, and keep the balance until the next.
    platform.servers().refuse_account_reads = 2;
    poll_until("end of the refused reads", async || {
        platform.servers().refuse_account_reads == 0
    })
    .await;
    platform.servers().balance_micro = 5_000_000;
    watch
        .until("the credit again", |w| {
            assert!(balance(-1)(w) || balance(5_000_000)(w));
            balance(5_000_000)(w)
        })
        .await;
    assert_eq!(watch.errors, []);
}

/// A connected wallet shows as the server says it, and follows it: one
/// that pays, one whose renewal of the plan failed and is tried again, and
/// one revoked; and the plan says what pays for it.
#[tokio::test(start_paused = true)]
async fn shows_the_connected_wallet() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    {
        let mut servers = platform.servers();
        servers.plan = Some(PlanStatus {
            renews_by: Some(WirePayMethod::Wallet),
            method: WirePayMethod::Wallet,
            card_saved: false,
            ..active_plan(true)
        });
        servers.methods.wallets = vec![WalletStatus {
            id: 1,
            kind: WireWalletKind::Nwc,
            name: "Alby Hub".to_owned(),
            connected_at: 1_799_000_000,
            expires_at: Some(1_830_536_000),
            standing: WireStanding::Ready,
        }];
        servers.methods.plan = Some(MethodPick {
            method: WirePayMethod::Wallet,
            wallet: Some(1),
        });
    }
    sign_up(&client, &mut watch).await;
    let wallet =
        |w: &Watch| w.credits.as_ref()?.methods.wallets.first().cloned();
    let standing = |standing: WalletStanding| {
        move |w: &Watch| wallet(w).map(|w| w.standing) == Some(standing.clone())
    };
    watch.until("the wallet", |w| wallet(w).is_some()).await;
    let shown = WalletView {
        id: 1,
        kind: WalletKind::Nwc,
        name: "Alby Hub".to_owned(),
        connected_at: 1_799_000_000,
        expires_at: Some(1_830_536_000),
        standing: WalletStanding::Ready,
        pays: true,
    };
    assert_eq!(wallet(&watch), Some(shown));
    let pays = |w: &Watch| w.credits.as_ref()?.methods.plan;
    assert_eq!(pays(&watch), Some(PayWith::Wallet { id: 1 }));
    let renews = |w: &Watch| match w.credits.as_ref()?.plan.as_ref()?.standing {
        PlanStanding::Active { renews, .. } => Some(renews),
        _ => None,
    };
    assert_eq!(renews(&watch), Some(true));

    let why = "The wallet has too little to pay $25";
    platform.servers().methods.wallets[0].standing = WireStanding::Retrying {
        problem: why.to_owned(),
        next_attempt_at: 1_802_620_800,
    };
    let retrying = WalletStanding::Retrying {
        why: why.to_owned(),
        at: 1_802_620_800,
    };
    watch.until("the renewal retried", standing(retrying)).await;

    // Revoked, it renews nothing.
    let why = "The connection was revoked in the wallet";
    {
        let mut servers = platform.servers();
        servers.methods.wallets[0].standing = WireStanding::Revoked {
            problem: why.to_owned(),
        };
        let plan = servers.plan.as_mut().unwrap();
        plan.renews = false;
        plan.renews_by = None;
    }
    let revoked = WalletStanding::Revoked {
        why: why.to_owned(),
    };
    watch.until("revoked", standing(revoked)).await;
    watch
        .until("no renewal", |w| renews(w) == Some(false))
        .await;

    // Past its expiry, read alone, or in a state this version doesn't know,
    // it shows what the server said, and no more.
    for (wire, shown) in [
        (WireStanding::Expired, WalletStanding::Expired),
        (WireStanding::ReadOnly, WalletStanding::ReadOnly),
        (WireStanding::Unknown, WalletStanding::Unknown),
    ] {
        platform.servers().methods.wallets[0].standing = wire;
        watch.until("its standing", standing(shown)).await;
    }

    platform.servers().methods.wallets.clear();
    watch.until("disconnected", |w| wallet(w).is_none()).await;
}

/// The flow that connects a wallet, as the client shows it.
fn connect(w: &Watch) -> Option<&ConnectView> {
    w.credits.as_ref()?.connect.as_ref()
}

/// Whether the flow shown is `state`.
fn connect_is(state: ConnectState) -> impl Fn(&Watch) -> bool {
    move |w| connect(w).map(|c| &c.state) == Some(&state)
}

/// Whether the flow shown is open.
fn connect_open(w: &Watch) -> bool {
    matches!(
        connect(w).map(|c| &c.state),
        Some(ConnectState::Open { .. })
    )
}

/// Connects a new wallet `how` the user chose.
fn connect_by(how: ConnectHow) -> Intent {
    Intent::ConnectWallet {
        how,
        replaces: None,
    }
}

/// The name of the wallet connected last, if any.
fn newest_wallet(w: &Watch) -> Option<&str> {
    let wallets = &w.credits.as_ref()?.methods.wallets;
    wallets.last().map(|wallet| wallet.name.as_str())
}

/// A device signed up, with its credit read.
async fn signed_up_with_credit() -> (Client, Arc<TestPlatform>, Watch) {
    let (client, platform, mut watch) = signed_up().await;
    watch.until("the credit", |w| w.credits.is_some()).await;
    (client, platform, watch)
}

/// A LexeConnect flow opens at its link, then connects once the server
/// says so, and the wallet shows; ended, it is read no more.
#[tokio::test(start_paused = true)]
async fn connects_by_lexe_connect() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    client.dispatch(connect_by(ConnectHow::Lexe));
    watch.until("the link", connect_open).await;
    let connect = connect(&watch).unwrap().clone();
    assert_eq!(connect.by, ConnectBy::Lexe);
    let ConnectState::Open { link, expires_at } = connect.state else {
        unreachable!("Open");
    };
    assert_eq!(link.expose(), "https://connect.invalid/lexe/flow-1");
    assert!(expires_at > platform.now_ms() / 1000);

    servers_hold(&platform, "a read", |s| s.flows["flow-1"].reads > 0).await;
    platform.servers().grant("flow-1");
    watch
        .until("connected", connect_is(ConnectState::Connected))
        .await;
    assert_eq!(newest_wallet(&watch), Some("Lexe"));
    let reads = platform.servers().flows["flow-1"].reads;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(platform.servers().flows["flow-1"].reads, reads);
}

/// An NWC wallet's page returns its approval, in the query as NWC-08 or
/// Alby names its parts, which completes the flow: the one shown, or one
/// this page didn't start, as when the wallet's page returns to a new one.
/// A query without an approval fails at once.
#[tokio::test(start_paused = true)]
async fn completes_a_flow_a_wallets_page_returned() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    client.dispatch(connect_by(ConnectHow::Nwc {
        wallet: NwcWallet::Alby,
    }));
    watch.until("the page", connect_open).await;
    let alby = ConnectBy::Nwc {
        wallet: Some(NwcWallet::Alby),
    };
    assert_eq!(connect(&watch).unwrap().by, alby);
    client.dispatch(Intent::WalletReturned {
        query: "?flow=flow-1&pubkey=ab12&relay=wss%3A%2F%2Frelay.invalid%2Fv1\
                &state=x+y"
            .to_owned(),
    });
    watch
        .until("completing", connect_is(ConnectState::Completing))
        .await;
    assert_eq!(connect(&watch).unwrap().by, alby);
    watch
        .until("connected", connect_is(ConnectState::Connected))
        .await;
    let completed = platform.servers().flows["flow-1"].completed.clone();
    let approval = NwcCompleteRequest {
        relay_url: "wss://relay.invalid/v1".to_owned(),
        state: Some("x y".to_owned()),
        wallet_pubkey: "ab12".to_owned(),
    };
    assert_eq!(completed, [approval]);

    // Another page's flow, which this one doesn't show.
    client.dispatch(connect_by(ConnectHow::Nwc {
        wallet: NwcWallet::Coinos,
    }));
    watch.until("another page", connect_open).await;
    client.dispatch(Intent::DismissConnect);
    watch.until("dismissed", |w| connect(w).is_none()).await;
    client.dispatch(Intent::WalletReturned {
        query: "flow=flow-2&wallet_pubkey=cd34&relay_url=wss://relay.invalid"
            .to_owned(),
    });
    watch
        .until("completing", connect_is(ConnectState::Completing))
        .await;
    let unknown = ConnectBy::Nwc { wallet: None };
    assert_eq!(connect(&watch).unwrap().by, unknown);
    watch
        .until("connected", connect_is(ConnectState::Connected))
        .await;
    let completed = platform.servers().flows["flow-2"].completed.clone();
    assert_eq!(completed[0].wallet_pubkey, "cd34");
    assert_eq!(completed[0].state, None);

    client.dispatch(Intent::WalletReturned {
        query: "flow=flow-2&pubkey=&relay=wss://relay.invalid".to_owned(),
    });
    watch
        .until("no approval", |w| {
            matches!(
                connect(w).map(|c| &c.state),
                Some(ConnectState::Failed { .. })
            )
        })
        .await;
    assert_eq!(platform.servers().flows["flow-2"].completed.len(), 1);
}

/// A flow ends as the server says: refused, with why, or expired; one the
/// server forgot fails, and one it still has as pending past its end, by
/// this device's clock, expires. A failed read changes nothing.
#[tokio::test(start_paused = true)]
async fn ends_a_flow_as_the_server_says() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let ends = [
        (
            FlowState::Rejected,
            Some("No budget"),
            ConnectState::Rejected {
                why: Some("No budget".to_owned()),
            },
        ),
        (FlowState::Expired, None, ConnectState::Expired),
    ];
    for (n, (state, detail, shown)) in ends.into_iter().enumerate() {
        client.dispatch(connect_by(ConnectHow::Lexe));
        let id = format!("flow-{}", n + 1);
        servers_hold(&platform, "the flow", |s| s.flows.contains_key(&id))
            .await;
        watch.until("open", connect_open).await;
        let flow = ConnectFlow {
            state,
            detail: detail.map(str::to_owned),
        };
        platform.servers().flows.get_mut(&id).unwrap().flow = flow;
        watch.until("ended", connect_is(shown)).await;
    }

    client.dispatch(connect_by(ConnectHow::Lexe));
    watch.until("open", connect_open).await;
    platform.servers().flows.remove("flow-3");
    watch
        .until("forgotten", |w| match connect(w).map(|c| &c.state) {
            Some(ConnectState::Failed { error }) =>
                error.message.contains("no longer has"),
            _ => false,
        })
        .await;

    platform.servers().refuse_flow_reads = 2;
    client.dispatch(connect_by(ConnectHow::Lexe));
    watch.until("open", connect_open).await;
    servers_hold(&platform, "refused reads", |s| s.refuse_flow_reads == 0)
        .await;
    assert!(connect_open(&watch));
    watch
        .until("expired by the clock", connect_is(ConnectState::Expired))
        .await;
    let flow = &platform.servers().flows["flow-4"];
    assert_eq!(flow.flow.state, FlowState::Pending);
}

/// A device follows one flow at a time: a new one stops the reads of the
/// one before, as dismissing it does.
#[tokio::test(start_paused = true)]
async fn follows_one_flow_at_a_time() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let reads = |id: &str| platform.servers().flows[id].reads;
    client.dispatch(connect_by(ConnectHow::Lexe));
    watch.until("the first", connect_open).await;
    servers_hold(&platform, "a read", |s| s.flows["flow-1"].reads > 0).await;
    client.dispatch(connect_by(ConnectHow::Nwc {
        wallet: NwcWallet::Zeus,
    }));
    watch
        .until("the second", |w| {
            let link = match connect(w).map(|c| &c.state) {
                Some(ConnectState::Open { link, .. }) => link.expose(),
                _ => "",
            };
            link.starts_with("nostr+walletauth://")
        })
        .await;
    let first = reads("flow-1");
    servers_hold(&platform, "its reads", |s| s.flows["flow-2"].reads > 1).await;
    assert_eq!(reads("flow-1"), first);

    client.dispatch(Intent::DismissConnect);
    watch.until("dismissed", |w| connect(w).is_none()).await;
    let second = reads("flow-2");
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(reads("flow-2"), second);
}

/// A pasted connection string goes to the server, and stays nowhere on the
/// device: not in a view, an error, what it stores, or an intent's `Debug`.
/// A refusal shows the server's words.
#[tokio::test(start_paused = true)]
async fn pastes_a_connection_string_and_keeps_it_nowhere() {
    const SECRET: &str = "71a8c14c1407c113601079c4302dab36";
    let uri = format!(
        "nostr+walletconnect://b889ff5b1513b641e2a139f661a66136?relay=\
         wss%3A%2F%2Frelay.invalid&secret={SECRET}"
    );
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let mut updates = client.subscribe();
    let paste = connect_by(ConnectHow::Pasted {
        uri: Secret::new(uri.clone()),
        wallet: Some(NwcWallet::Alby),
    });
    assert!(!format!("{paste:?}").contains(SECRET));

    let why = "Invalid connection string: no relay answers";
    platform.servers().refuse_paste = Some(why.to_owned());
    client.dispatch(paste.clone());
    watch
        .until("refused", |w| match connect(w).map(|c| &c.state) {
            Some(ConnectState::Failed { error }) => error.message == why,
            _ => false,
        })
        .await;
    assert_eq!(connect(&watch).unwrap().by, ConnectBy::Pasted);
    client.dispatch(paste);
    watch
        .until("connected", connect_is(ConnectState::Connected))
        .await;
    assert_eq!(newest_wallet(&watch), Some("Alby Hub"));
    let pasted = platform.servers().pasted.clone();
    assert!(pasted.iter().all(|p| p.uri == uri));
    assert_eq!(pasted[0].wallet, Some(WireNwcWallet::Alby));

    // Every view and error sent, and every value stored.
    let mut sent = Vec::new();
    while let Some(Some(update)) = updates.next().now_or_never() {
        sent.push(serde_json::to_string(&update).unwrap());
    }
    assert!(sent.len() > 2);
    assert!(sent.iter().all(|update| !update.contains(SECRET)));
    let written = platform.written.lock().unwrap();
    assert!(written.iter().all(|value| !holds(value, SECRET)));
}

/// Passwords and recovery codes stay where they are used, the stretch and
/// the code's parse: no intent's or update's `Debug` shows them, nor does a
/// request or a stored value. Only the view of a new code shows it, for the
/// user to write down.
#[tokio::test(start_paused = true)]
async fn keeps_passwords_and_the_code_nowhere() {
    const CHANGED: &str = "a second long and unusual passphrase";
    const RECOVERED: &str = "a third long and unusual passphrase";
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let mut updates = client.subscribe();
    let code = sign_up(&client, &mut watch).await;
    let code = code.expose().to_owned();
    let number = platform
        .servers()
        .accounts
        .keys()
        .next()
        .unwrap()
        .to_string();
    let secrets = [PASSWORD, CHANGED, RECOVERED, &code];
    let hidden = |debug: String| {
        assert!(secrets.iter().all(|s| !debug.contains(s)), "{debug}");
    };
    let dispatch = |intent: Intent| {
        hidden(format!("{intent:?}"));
        client.dispatch(intent);
    };
    let locked =
        |w: &Watch| matches!(w.session, Some(SessionView::Locked { .. }));

    // The sign-up's, as `sign_up` sent it.
    hidden(format!(
        "{:?}",
        Intent::SignUp {
            password: Secret::new(PASSWORD),
            email: None,
            invite: None,
        }
    ));
    dispatch(Intent::ChangePassword {
        current: Secret::new(PASSWORD),
        password: Secret::new(CHANGED),
    });
    watch
        .until("password changed", |w| w.password_changed == Some(None))
        .await;
    dispatch(Intent::Lock);
    watch.until("locked", locked).await;
    dispatch(Intent::Unlock {
        password: Secret::new(CHANGED),
    });
    watch.until("unlocked", Watch::ready).await;
    dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    dispatch(Intent::SignIn {
        name: number.clone(),
        password: Secret::new(CHANGED),
    });
    watch.until("signed in", Watch::ready).await;
    dispatch(Intent::SignOut);
    watch.until("signed out again", signed_out(true)).await;
    dispatch(Intent::Recover {
        code: Secret::new(code.as_str()),
        password: Secret::new(RECOVERED),
    });
    watch.until("recovered", Watch::ready).await;
    dispatch(Intent::ReplaceRecoveryCode {
        password: Secret::new(RECOVERED),
    });
    watch.until("the new code", |w| new_code(w).is_some()).await;
    let replaced = new_code(&watch).unwrap().0.expose().to_owned();
    dispatch(Intent::RecoveryCodeSaved);
    watch
        .until("replaced", |w| recovery_change(w).is_none())
        .await;
    dispatch(Intent::DeleteAccount {
        password: Secret::new(RECOVERED),
    });
    watch
        .until("deleted", forgotten(ErrorView::account_deleted_here(&[])))
        .await;

    // Every update sent, every request, and every value stored.
    let mut sent = Vec::new();
    while let Some(Some(update)) = updates.next().now_or_never() {
        sent.push(format!("{update:?}"));
    }
    assert!(sent.iter().any(|u| u.contains("RecoveryCode")));
    assert!(sent.iter().any(|u| u.contains("Showing")));
    sent.iter()
        .for_each(|u| assert!(!u.contains(&replaced), "{u}"));
    sent.into_iter().for_each(hidden);
    let bodies = platform.servers().bodies.clone();
    assert!(!bodies.is_empty());
    let written = platform.written.lock().unwrap();
    for value in bodies.iter().chain(written.iter()) {
        assert!(secrets.iter().all(|s| !holds(value, s)));
        assert!(!holds(value, &replaced));
    }
}

/// Whether `bytes` hold `secret`.
fn holds(bytes: &[u8], secret: &str) -> bool {
    let secret = secret.as_bytes();
    bytes.windows(secret.len()).any(|window| window == secret)
}

/// Removing deletes the wallet, which then shows gone; a wallet gone
/// already is no error, and a failure shows once.
#[tokio::test(start_paused = true)]
async fn removes_the_wallet() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    {
        let mut servers = platform.servers();
        servers.refuse_removal = true;
        connect_lexe(&mut servers);
    }
    watch
        .until("the wallet", |w| newest_wallet(w).is_some())
        .await;
    client.dispatch(Intent::RemoveWallet { id: 1 });
    watch.until("the failure", |w| !w.errors.is_empty()).await;
    assert!(newest_wallet(&watch).is_some());

    platform.servers().refuse_removal = false;
    client.dispatch(Intent::RemoveWallet { id: 1 });
    watch.until("removed", |w| newest_wallet(w).is_none()).await;
    assert!(platform.servers().methods.wallets.is_empty());
    client.dispatch(Intent::RemoveWallet { id: 1 });
    servers_hold(&platform, "the third ask", |s| s.removals == 3).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    while let Some(Some(update)) = watch.updates.next().now_or_never() {
        assert!(!matches!(update, Update::Error { .. }), "{update:?}");
    }
}

/// Out of credit, waking the cloud home is refused for it, and a turn
/// ends for want of it; the balance follows each.
#[tokio::test(start_paused = true)]
async fn runs_out_of_credit() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().balance_micro = -1;
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let writer = Writer::of(&client);
    let balance = |micro| {
        move |w: &Watch| {
            let credits = w.credits.as_ref();
            credits.is_some_and(|c| {
                c.balance_micro == micro && credit_reason(c).is_some()
            })
        }
    };
    watch.until("no credit", balance(-1)).await;
    watch.until("the cloud home", shows(home)).await;

    platform.servers().balance_micro = -2;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let refused = |w: &Watch| {
        w.homes.first().is_some_and(|h| {
            matches!(
                &h.state,
                HomeState::Failed { error } if error.kind == ErrorKind::NoCredit
            )
        })
    };
    watch.until("refused", refused).await;
    watch.until("the balance read", balance(-2)).await;

    platform.servers().balance_micro = -3;
    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    log_holds(&platform, number, 2).await;
    writer.answer(&mut platform.servers(), home);
    watch
        .until("out of credit", |w| {
            w.blocks.iter().any(|b| {
                matches!(
                    &b.content,
                    BlockContent::TurnEnd {
                        outcome: TurnOutcome::NoCredit { .. },
                        ..
                    }
                )
            })
        })
        .await;
    watch.until("the balance read again", balance(-3)).await;
}

/// While the account may spend nothing, focus asks no wake, which the server
/// would refuse, but the user's own wake asks all the same, and its refusal
/// shows. Once a read finds the account may spend more, the home shows
/// asleep again, and once it may spend at all, the home that focus wakes is
/// woken, focus or not.
#[tokio::test(start_paused = true)]
async fn focus_doesnt_wake_a_home_out_of_credit() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().balance_micro = -1;
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let wakes = |refused, woken| {
        move |s: &Servers| s.refused_wakes == refused && s.wakes == woken
    };
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());
    let focus_doesnt_wake = async || {
        let before = platform.servers().refused_wakes;
        for _ in 0..3 {
            client.dispatch(Intent::Focus { chat: None });
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let servers = platform.servers();
        assert_eq!((servers.refused_wakes, servers.wakes), (before, 0));
    };

    focus_doesnt_wake().await;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    servers_hold(&platform, "the user's wake", wakes(1, 0)).await;
    let refused = Some(HomeState::Failed {
        error: ErrorView::no_credit(Some(WhyOut::NoPlan), 0, None, Pays::Here),
    });
    watch
        .until("refused, saying why", |w| state(w) == refused)
        .await;
    focus_doesnt_wake().await;

    platform.servers().balance_micro = 0;
    let asleep = Some(HomeState::Asleep);
    watch.until("asleep again", |w| state(w) == asleep).await;
    focus_doesnt_wake().await;

    platform.servers().balance_micro = 5_000_000;
    servers_hold(&platform, "woken", wakes(1, 1)).await;
}

/// Focus wakes the cloud home while the credit's first read is under way.
#[tokio::test(start_paused = true)]
async fn a_slow_credit_read_doesnt_hold_the_wake() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().hold_homes = true;
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::Focus { chat: None });
    servers_hold(&platform, "woken", |s| s.wakes == 1).await;
    assert_eq!(platform.servers().homes_reads, 0);
}

/// A wake that the server refuses for want of credit, before the credit's
/// first read, shows as the credit does, never as a failure, and says why
/// once the read is answered.
#[tokio::test(start_paused = true)]
async fn a_wake_refused_before_the_credit_read_shows_the_credit() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    {
        let mut servers = platform.servers();
        servers.balance_micro = -1;
        servers.hold_homes = true;
    }
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    client.dispatch(Intent::Focus { chat: None });
    let shown = shown_until(&mut watch, home, failed).await;
    let refused = |why| HomeState::Failed {
        error: ErrorView::no_credit(why, -1, None, Pays::Here),
    };
    assert_eq!(shown.last(), Some(&refused(None)));
    assert_eq!(platform.servers().refused_wakes, 1);

    platform.servers().hold_homes = false;
    let why = refused(Some(WhyOut::NoPlan));
    shown_until(&mut watch, home, |s| *s == why).await;
}

/// A wake asks lexe.cloud for its token beside lexe.bot's wake, which a
/// slow token doesn't hold.
#[tokio::test(start_paused = true)]
async fn a_slow_cloud_token_doesnt_hold_the_wake() {
    let (client, platform, _watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let tokens = |s: &Servers| {
        s.urls
            .iter()
            .filter(|u| u.ends_with("/api/v1/auth"))
            .count()
    };
    let before = tokens(&platform.servers());
    platform.servers().hold_cloud_auth = true;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    servers_hold(&platform, "woken", |s| s.wakes == 1).await;

    platform.servers().hold_cloud_auth = false;
    provisioned(&platform, 1).await;
    assert_eq!(tokens(&platform.servers()), before + 1);
}

/// The credit the device keeps, if any.
async fn kept_credit(platform: &TestPlatform) -> Option<KeptCredit> {
    let kept = platform.load(Ctx::CREDIT.to_owned()).await.unwrap();
    kept.map(|json| serde_json::from_slice(&json).unwrap())
}

/// Waits until the device keeps a credit for which `done` holds.
async fn kept_until(
    platform: &TestPlatform,
    what: &str,
    done: impl Fn(&KeptCredit) -> bool,
) {
    let kept = async || kept_credit(platform).await.is_some_and(|k| done(&k));
    poll_until(what, kept).await;
}

/// Holds the reads of the account, which carry its credit, and locks.
async fn lock_unread(
    client: &Client,
    watch: &mut Watch,
    platform: &TestPlatform,
) {
    platform.servers().hold_homes = true;
    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            let locked = matches!(w.session, Some(SessionView::Locked { .. }));
            locked && w.credits.is_none()
        })
        .await;
}

fn unlock(client: &Client) {
    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
}

fn shows_balance(micro: i64) -> impl Fn(&Watch) -> bool {
    move |w| w.credits.as_ref().map(|c| c.balance_micro) == Some(micro)
}

fn out_of_credit(out: bool) -> impl Fn(&Watch) -> bool {
    move |w| {
        w.credits
            .as_ref()
            .is_some_and(|c| credit_reason(c).is_some() == out)
    }
}

/// An unlock shows the credit the device kept before a read of it is
/// answered. A read that differs replaces it, and is kept in its place.
#[tokio::test(start_paused = true)]
async fn shows_the_kept_credit_until_a_read() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().balance_micro = 12_345_678;
    sign_up(&client, &mut watch).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let kept = |micro| {
        move |k: &KeptCredit| (k.account, k.balance_micro) == (number, micro)
    };
    kept_until(&platform, "kept", kept(12_345_678)).await;

    lock_unread(&client, &mut watch, &platform).await;
    let reads = platform.servers().homes_reads;
    unlock(&client);
    watch
        .until("the kept credit", |w| {
            w.ready() && shows_balance(12_345_678)(w)
        })
        .await;
    assert_eq!(platform.servers().homes_reads, reads);

    {
        let mut servers = platform.servers();
        servers.balance_micro = -1;
        servers.hold_homes = false;
    }
    watch.until("the credit read", shows_balance(-1)).await;
    kept_until(&platform, "the read kept", kept(-1)).await;
}

/// The history's first page, finding the credit changed before a read of
/// the account does, keeps it. The read of the account, which then finds
/// the same, changes nothing, and the next unlock shows the change.
#[tokio::test(start_paused = true)]
async fn keeps_the_credit_the_history_found_first() {
    let (client, platform, mut watch) = signed_up().await;
    kept_until(&platform, "kept", |_| true).await;
    {
        let mut servers = platform.servers();
        servers.hold_homes = true;
        servers.balance_micro = 4_321_000;
    }
    client.dispatch(Intent::OpenCredits);
    watch
        .until("the history's credit", shows_balance(4_321_000))
        .await;

    let changed = |k: &KeptCredit| k.balance_micro == 4_321_000;
    kept_until(&platform, "the change kept", changed).await;

    platform.servers().hold_homes = false;
    homes_polled(&platform).await;

    lock_unread(&client, &mut watch, &platform).await;
    unlock(&client);
    let kept = |w: &Watch| w.ready() && w.credits.is_some();
    watch.until("the kept credit", kept).await;
    assert!(shows_balance(4_321_000)(&watch));
}

/// A kept credit of another account, as a failed clear may leave, or one
/// that doesn't parse, shows nothing before the first read.
#[tokio::test(start_paused = true)]
async fn ignores_a_kept_credit_of_another_account() {
    let (client, platform, mut watch) = signed_up().await;
    kept_until(&platform, "kept", |_| true).await;
    let json = platform
        .load(Ctx::CREDIT.to_owned())
        .await
        .unwrap()
        .unwrap();
    let mut other = serde_json::from_slice::<Value>(&json).unwrap();
    other["account"] = json!(AccountNumber::from_rng(&mut SysRng::new()));
    other["balance_micro"] = json!(1);
    let other = serde_json::to_vec(&other).unwrap();
    platform.servers().balance_micro = 7_000_000;

    for kept in [other, b"{\"account\":".to_vec()] {
        lock_unread(&client, &mut watch, &platform).await;
        let credit = Ctx::CREDIT.to_owned();
        platform.native.store(credit, Some(kept)).await.unwrap();
        unlock(&client);
        watch.until("unlocked", Watch::ready).await;
        tokio::time::sleep(Duration::from_millis(200)).await;

        platform.servers().hold_homes = false;
        let read = shows_balance(7_000_000);
        watch
            .until("the credit read", |w| {
                assert!(w.credits.is_none() || read(w));
                read(w)
            })
            .await;
    }
}

/// Signing out and deleting the account each forget the kept credit, with
/// everything else the device keeps.
#[tokio::test(start_paused = true)]
async fn forgets_the_kept_credit_with_the_account() {
    let (client, platform, mut watch) = signed_up().await;
    kept_until(&platform, "kept", |_| true).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    assert!(kept_credit(&platform).await.is_none());

    sign_up(&client, &mut watch).await;
    kept_until(&platform, "kept again", |_| true).await;
    client.dispatch(Intent::DeleteAccount {
        password: Secret::new(PASSWORD),
    });
    watch
        .until("deleted", forgotten(ErrorView::account_deleted_here(&[])))
        .await;
    assert!(kept_credit(&platform).await.is_none());
}

/// A kept credit that may spend holds no wake: focus and a send wake the
/// home before this session's read, once, and the read wakes nothing more.
#[tokio::test(start_paused = true)]
async fn a_kept_credit_that_may_spend_wakes_before_the_read() {
    let (client, platform, mut watch) = signed_up().await;
    kept_until(&platform, "kept", |k| k.spendable_micro > 0).await;
    lock_unread(&client, &mut watch, &platform).await;
    unlock(&client);
    watch.until("the kept credit", out_of_credit(false)).await;

    client.dispatch(Intent::Focus { chat: None });
    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    servers_hold(&platform, "woken", |s| s.wakes == 1).await;
    platform.servers().hold_homes = false;
    homes_polled(&platform).await;
    assert_eq!(platform.servers().wakes, 1);
}

/// This session's first read, finding the account may spend where the kept
/// credit found it couldn't, wakes the home that focus wakes, once, as a
/// read after a payment does, whether or not focus asked first.
#[tokio::test(start_paused = true)]
async fn a_read_that_may_spend_after_a_kept_one_that_couldnt_wakes() {
    for focus in [false, true] {
        let (client, platform) = client();
        let mut watch = Watch::new(&client);
        platform.servers().spendable_micro = Some(0);
        sign_up(&client, &mut watch).await;
        let home = cloud_home(&platform).await;
        watch.until("the cloud home", shows(home)).await;
        kept_until(&platform, "kept", |k| k.spendable_micro == 0).await;
        lock_unread(&client, &mut watch, &platform).await;
        unlock(&client);
        watch.until("the kept credit", out_of_credit(true)).await;
        if focus {
            client.dispatch(Intent::Focus { chat: None });
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(platform.servers().wakes, 0);

        {
            let mut servers = platform.servers();
            servers.spendable_micro = Some(5_000_000);
            servers.hold_homes = false;
        }
        servers_hold(&platform, "woken", |s| s.wakes == 1).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let servers = platform.servers();
        assert_eq!((servers.refused_wakes, servers.wakes), (0, 1));
    }
}

/// A cloud home refused for want of credit, but not the one focus wakes,
/// shows asleep again once a read finds the account may spend more. Then it
/// is woken, as the read before found the account couldn't spend.
#[tokio::test(start_paused = true)]
async fn shows_a_refused_home_asleep_once_paid() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().balance_micro = -1;
    sign_up(&client, &mut watch).await;
    let cloud = cloud_home(&platform).await;
    watch.until("the cloud home", shows(cloud)).await;
    let laptop = machine_home(&platform, &Writer::of(&client), "Laptop", false);
    watch.until("the laptop", shows(laptop)).await;
    client.dispatch(Intent::SelectHome {
        home: laptop.to_string(),
    });
    let state = |w: &Watch| {
        let home = w.homes.iter().find(|h| h.id == cloud.to_string());
        home.map(|h| h.state.clone())
    };

    client.dispatch(Intent::Wake {
        home: cloud.to_string(),
    });
    let refused = Some(HomeState::Failed {
        error: ErrorView::no_credit(Some(WhyOut::NoPlan), 0, None, Pays::Here),
    });
    watch.until("refused", |w| state(w) == refused).await;

    // Back from paying, the account is read at once.
    platform.servers().balance_micro = 5_000_000;
    client.dispatch(Intent::CheckPayment);
    let asleep = Some(HomeState::Asleep);
    watch.until("asleep", |w| state(w) == asleep).await;
    servers_hold(&platform, "woken", |s| s.wakes == 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let servers = platform.servers();
    assert_eq!((servers.refused_wakes, servers.wakes), (1, 1));
}

/// A checkout's page opens, and once it is paid, a check reads it at once,
/// then the account and the open history are read again.
#[tokio::test(start_paused = true)]
async fn pays_for_the_plan() {
    let (client, platform, mut watch) = signed_up().await;
    client.dispatch(Intent::OpenCredits);
    watch
        .until("the history", |w| {
            w.credit_history.as_ref().is_some_and(|h| !h.loading)
        })
        .await;

    client.dispatch(Intent::PayPlan { by: PayWith::Card });
    watch.until("the page", ready_to_pay).await;
    let Some(PaymentState::Ready { url, .. }) = payment(&watch) else {
        unreachable!("Ready");
    };
    assert_eq!(url, "https://checkout.invalid/pay/1");

    // Stripe takes the payment, which buys a month.
    let period = Period {
        from: 1_800_000_000,
        to: 1_802_592_000,
    };
    {
        let mut servers = platform.servers();
        let paid = &mut servers.payments[0];
        paid.state = WireState::Paid;
        paid.period = Some(period);
        servers.plan = Some(active_plan(true));
        servers.credit_history.insert(
            0,
            CreditEntry {
                kind: CreditEntryKind::Payment,
                at: period.from,
                micro: 0,
                total_micro: 0,
                note: None,
                paid_cents: Some(OFFER.plan_cents),
                period: Some(period),
            },
        );
    }
    let checked = tokio::time::Instant::now();
    client.dispatch(Intent::CheckPayment);
    let paid = PaymentState::Paid {
        paid_until: Some(period.to),
    };
    watch.until("paid", |w| payment(w) == Some(&paid)).await;
    assert!(checked.elapsed() < Ctx::PAYMENT_POLL);
    watch
        .until("the plan", |w| {
            w.credits.as_ref().is_some_and(|c| {
                c.plan.as_ref().is_some_and(|plan| {
                    matches!(plan.standing, PlanStanding::Active { .. })
                })
            })
        })
        .await;
    watch
        .until("the payment in the history", |w| {
            let history = w.credit_history.as_ref();
            history
                .and_then(|h| h.entries.first())
                .is_some_and(|entry| entry.kind == CreditKind::Payment)
        })
        .await;
    assert_eq!(platform.servers().payment_reads, 1);
}

/// A payment is read on a timer, and shows how Stripe settled it: failed,
/// or its page closed unpaid.
#[tokio::test(start_paused = true)]
async fn shows_a_failed_or_expired_payment() {
    let (client, platform, mut watch) = signed_up().await;
    let failed =
        |w: &Watch| matches!(payment(w), Some(PaymentState::Failed { .. }));
    let expired = |w: &Watch| payment(w) == Some(&PaymentState::Expired);
    let cases: [(_, &dyn Fn(&Watch) -> bool); 2] =
        [(WireState::Failed, &failed), (WireState::Expired, &expired)];
    for (n, (settled, shown)) in cases.into_iter().enumerate() {
        client.dispatch(Intent::PayPlan { by: PayWith::Card });
        watch.until("the page", ready_to_pay).await;
        platform.servers().payments[n].state = settled;
        watch.until("settled", shown).await;
    }
}

/// A payment still pending past its page's close shows expired, unread.
#[tokio::test(start_paused = true)]
async fn expires_a_payment_past_its_page() {
    let (client, platform, mut watch) = signed_up().await;
    platform.servers().page_secs = Some(0);
    client.dispatch(Intent::PayPlan { by: PayWith::Card });
    watch.until("the page", ready_to_pay).await;

    tokio::time::sleep(Ctx::PAYMENT_GRACE + Duration::from_millis(100)).await;
    client.dispatch(Intent::CheckPayment);
    let expired = |w: &Watch| payment(w) == Some(&PaymentState::Expired);
    watch.until("expired", expired).await;
    assert_eq!(platform.servers().payment_reads, 0);
}

/// A read refused for the server's limit leaves the payment ready, and the
/// next waits out the limit, whatever the checks.
#[tokio::test(start_paused = true)]
async fn waits_out_the_payment_limit() {
    let (client, platform, mut watch) = signed_up().await;
    client.dispatch(Intent::PayPlan { by: PayWith::Card });
    watch.until("the page", ready_to_pay).await;
    platform.servers().limit_payment_reads = 1;
    client.dispatch(Intent::CheckPayment);
    servers_hold(&platform, "a refused read", |s| s.limit_payment_reads == 0)
        .await;

    // Checks for longer than a poll, but not the limit, read nothing.
    platform.servers().payments[0].state = WireState::Paid;
    for _ in 0..8 {
        client.dispatch(Intent::CheckPayment);
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    assert_eq!(platform.servers().payment_reads, 0);
    assert!(ready_to_pay(&watch));

    let paid = |w: &Watch| {
        matches!(payment(w), Some(PaymentState::Paid { paid_until: None }))
    };
    watch.until("paid", paid).await;
    assert_eq!(platform.servers().payment_reads, 1);
}

/// Checks sent together read the payment once.
#[tokio::test(start_paused = true)]
async fn reads_a_payment_once_for_many_checks() {
    let (client, platform, mut watch) = signed_up().await;
    client.dispatch(Intent::PayPlan { by: PayWith::Card });
    watch.until("the page", ready_to_pay).await;

    for _ in 0..10 {
        client.dispatch(Intent::CheckPayment);
    }
    servers_hold(&platform, "a read", |s| s.payment_reads == 1).await;
    tokio::time::sleep(Ctx::PAYMENT_POLL / 2).await;
    assert_eq!(platform.servers().payment_reads, 1);
}

/// A dismissed payment is no longer read, and a check then reads the
/// account instead, as when back from the portal.
#[tokio::test(start_paused = true)]
async fn stops_reading_a_dismissed_payment() {
    let (client, platform, mut watch) = signed_up().await;
    client.dispatch(Intent::PayPlan { by: PayWith::Card });
    watch.until("the page", ready_to_pay).await;
    client.dispatch(Intent::DismissPayment);
    watch.until("dismissed", |w| payment(w).is_none()).await;

    let readers = account_readers(&platform).await;
    client.dispatch(Intent::CheckPayment);
    let read = |s: &Servers| s.account_readers.len() > readers;
    servers_hold(&platform, "the check's read", read).await;
    tokio::time::sleep(Ctx::PAYMENT_POLL + Duration::from_millis(300)).await;
    assert_eq!(platform.servers().payment_reads, 0);
}

/// A top-up without an active plan, or out of the offer's range, fails at
/// once, with nothing sent.
#[tokio::test(start_paused = true)]
async fn refuses_a_top_up_it_cant_send() {
    let (client, platform, mut watch) = signed_up().await;
    let failed = |message: &'static str| {
        move |w: &Watch| {
            matches!(
                payment(w),
                Some(PaymentState::Failed { error, .. }) if error.message == message
            )
        }
    };
    client.dispatch(Intent::BuyCredits {
        cents: 2_500,
        by: PayWith::Card,
    });
    watch
        .until("no plan", failed("Buying credits needs an active plan."))
        .await;

    // Back from paying for the plan elsewhere, a check reads the account.
    platform.servers().plan = Some(active_plan(true));
    client.dispatch(Intent::CheckPayment);
    watch
        .until("the plan", |w| {
            w.credits.as_ref().is_some_and(|c| c.plan.is_some())
        })
        .await;
    for cents in [999, 100_001] {
        client.dispatch(Intent::DismissPayment);
        client.dispatch(Intent::BuyCredits {
            cents,
            by: PayWith::Card,
        });
        watch
            .until(
                "out of range",
                failed("You can buy from $10 to $1,000 at once."),
            )
            .await;
    }
    assert!(platform.servers().payments.is_empty());
}

/// A device signed up, with `plan` and a wallet that pays connected, and
/// its credit read.
async fn signed_up_with_wallet(
    plan: Option<PlanStatus>,
) -> (Client, Arc<TestPlatform>, Watch) {
    let (client, platform) = client();
    {
        let mut servers = platform.servers();
        servers.plan = plan;
        connect_lexe(&mut servers);
    }
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    watch
        .until("the wallet", |w| newest_wallet(w).is_some())
        .await;
    (client, platform, watch)
}

/// Connects a Lexe wallet that pays, wallet 1, which is also the one a
/// request naming none means.
fn connect_lexe(servers: &mut Servers) {
    let wallet = connected_wallet(WireWalletKind::Lexe, "Lexe");
    servers.methods.wallets = vec![wallet.clone()];
    servers.wallet = Some(wallet);
}

/// Asks for $25 of extra credits by wallet 1.
fn top_up_by_wallet(client: &Client) {
    client.dispatch(Intent::BuyCredits {
        cents: 2_500,
        by: PayWith::Wallet { id: 1 },
    });
}

fn paid(w: &Watch) -> bool {
    matches!(payment(w), Some(PaymentState::Paid { .. }))
}

/// The top-up the device keeps as unanswered, if any.
async fn kept_top_up(platform: &TestPlatform) -> Option<TopUpRequest> {
    let kept = platform.load(Ctx::TOP_UP.to_owned()).await.unwrap();
    let kept = kept.map(|json| serde_json::from_slice::<KeptTopUp>(&json));
    kept.map(|kept| kept.unwrap().top_up)
}

/// The wallet pays for the plan, which then renews, and for a top-up,
/// each charge answered paid; the credit is read again each time, and the
/// top-up's key is kept only until its answer.
#[tokio::test(start_paused = true)]
async fn pays_by_the_connected_wallet() {
    let (client, platform, mut watch) = signed_up_with_wallet(None).await;
    client.dispatch(Intent::PayPlan {
        by: PayWith::Wallet { id: 1 },
    });
    watch.until("the plan paid", paid).await;
    let shown = watch.credits.as_ref().unwrap().payment.clone().unwrap();
    assert_eq!(shown.method, PayMethod::Wallet);
    assert_eq!(shown.sats, Some(25_000));
    let paid_until = platform.servers().payments[0].period.map(|p| p.to);
    assert_eq!(shown.state, PaymentState::Paid { paid_until });
    // The plan renews now.
    watch
        .until("the plan", |w| {
            let plan = w.credits.as_ref().unwrap().plan.as_ref();
            plan.is_some_and(|plan| {
                matches!(
                    plan.standing,
                    PlanStanding::Active { renews: true, .. }
                )
            })
        })
        .await;

    client.dispatch(Intent::DismissPayment);
    let before = watch.credits.as_ref().unwrap().balance_micro;
    top_up_by_wallet(&client);
    watch
        .until("the top-up paid, and its credit", |w| {
            let balance = w.credits.as_ref().unwrap().balance_micro;
            paid(w) && balance == before + 25_000_000
        })
        .await;
    {
        let servers = platform.servers();
        assert_eq!(servers.charges, 2);
        let keys = servers.top_up_keys.keys().map(|(_, key)| key);
        let [key] = keys.collect::<Vec<_>>()[..] else {
            panic!("Not one key");
        };
        assert_eq!(key.len(), 32);
        let written = platform.written.lock().unwrap();
        let key = key.as_bytes();
        assert!(
            written
                .iter()
                .any(|value| value.windows(32).any(|w| w == key))
        );
    }
    assert_eq!(kept_top_up(&platform).await, None);
}

/// A charge whose answer is lost is asked again as it was, which charges
/// once; another top-up has a key of its own.
#[tokio::test(start_paused = true)]
async fn asks_a_lost_charge_again() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_wallet(plan).await;
    platform.servers().lose_payment_answers = 2;
    top_up_by_wallet(&client);
    watch.until("paid", paid).await;
    {
        let servers = platform.servers();
        assert_eq!(servers.lose_payment_answers, 0);
        assert_eq!((servers.charges, servers.payments.len()), (1, 1));
    }

    client.dispatch(Intent::DismissPayment);
    top_up_by_wallet(&client);
    servers_hold(&platform, "a second charge", |s| s.charges == 2).await;
    assert_eq!(platform.servers().top_up_keys.len(), 2);
}

/// A charge none of whose asks is answered shows unconfirmed, at the price
/// asked, and its key is kept across a restart. Asked again, it charges
/// nothing more, and the key goes once it is answered.
#[tokio::test(start_paused = true)]
async fn keeps_an_unconfirmed_charge_across_a_restart() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_wallet(plan).await;
    platform.servers().lose_payment_answers = 3;
    top_up_by_wallet(&client);
    let unconfirmed = PaymentState::Unconfirmed { cant_check: false };
    watch
        .until("unconfirmed", |w| payment(w) == Some(&unconfirmed))
        .await;
    let shown = watch.credits.as_ref().unwrap().payment.clone().unwrap();
    assert_eq!(shown.price.as_deref(), Some("$25"));
    let kept = kept_top_up(&platform).await.unwrap();
    {
        let servers = platform.servers();
        assert_eq!((servers.charges, servers.payments.len()), (1, 1));
        let key = kept.idempotency_key.as_ref().unwrap();
        assert!(servers.top_up_keys.keys().any(|(_, kept)| kept == key));
    }

    drop(watch);
    drop(client);
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch
        .until("unconfirmed again", |w| payment(w) == Some(&unconfirmed))
        .await;
    client.dispatch(Intent::CheckPayment);
    watch.until("paid", paid).await;
    assert_eq!(platform.servers().charges, 1);
    assert_eq!(kept_top_up(&platform).await, None);
}

/// Dismissed before a read of the credit since it was last asked, an
/// unconfirmed charge stays, saying the credit can't be checked; after
/// one, it goes, and its key too.
#[tokio::test(start_paused = true)]
async fn dismisses_an_unconfirmed_charge_once_the_credit_is_read() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_wallet(plan).await;
    {
        let mut servers = platform.servers();
        servers.lose_payment_answers = 3;
        servers.refuse_account_reads = u32::MAX;
    }
    top_up_by_wallet(&client);
    let unconfirmed = |cant_check| PaymentState::Unconfirmed { cant_check };
    watch
        .until("unconfirmed", |w| payment(w) == Some(&unconfirmed(false)))
        .await;
    client.dispatch(Intent::DismissPayment);
    watch
        .until("can't check", |w| payment(w) == Some(&unconfirmed(true)))
        .await;

    platform.servers().refuse_account_reads = 0;
    watch
        .until("read", |w| payment(w) == Some(&unconfirmed(false)))
        .await;
    client.dispatch(Intent::DismissPayment);
    watch.until("dismissed", |w| payment(w).is_none()).await;
    let dropped = async || kept_top_up(&platform).await.is_none();
    poll_until("dropped key", dropped).await;
}

/// A top-up kept for one account, which a clear that failed as the account
/// was deleted leaves, is dropped once another account unlocks on the
/// device: it shows no payment, so nothing is asked again under the other
/// account.
#[tokio::test(start_paused = true)]
async fn drops_a_top_up_kept_for_another_account() {
    let (client, platform) = client();
    {
        let mut servers = platform.servers();
        servers.plan = Some(active_plan(true));
        connect_lexe(&mut servers);
    }
    let mut watch = Watch::new(&client);

    // The other account, signed out of as it should be.
    sign_up(&client, &mut watch).await;
    let other = *platform.servers().accounts.keys().next().unwrap();
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;

    // This account's top-up, unanswered and kept, then its deletion, whose
    // clear fails.
    sign_up(&client, &mut watch).await;
    let this = platform
        .servers()
        .accounts
        .keys()
        .copied()
        .find(|a| *a != other)
        .unwrap();
    watch
        .until("the wallet", |w| newest_wallet(w).is_some())
        .await;
    platform.servers().lose_payment_answers = 3;
    top_up_by_wallet(&client);
    let unconfirmed = PaymentState::Unconfirmed { cant_check: false };
    watch
        .until("unconfirmed", |w| payment(w) == Some(&unconfirmed))
        .await;
    assert!(kept_top_up(&platform).await.is_some());
    platform.clearing.fails.store(true, Ordering::SeqCst);
    platform.servers().delete_account(this);
    let deleted = forgotten(ErrorView::account_deleted());
    watch.until("forgotten, uncleared", deleted).await;
    platform.clearing.fails.store(false, Ordering::SeqCst);

    client.dispatch(Intent::SignIn {
        name: other.to_string(),
        password: Secret::new(PASSWORD),
    });
    watch.until("the other account", Watch::ready).await;
    watch.until("its credit", |w| w.credits.is_some()).await;
    assert_eq!(payment(&watch), None);
    assert_eq!(platform.load(Ctx::TOP_UP.to_owned()).await.unwrap(), None);

    // A check, as "Try again" would send, charges nothing.
    client.dispatch(Intent::CheckPayment);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let servers = platform.servers();
    assert_eq!((servers.charges, servers.payments.len()), (1, 1));
}

/// A charge the wallet hasn't paid within the server's wait shows
/// charging until it is. Dismissed meanwhile, a new top-up waits on it, as
/// the server's refusal names it.
#[tokio::test(start_paused = true)]
async fn follows_the_charge_a_refusal_names() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_wallet(plan).await;
    platform.servers().charge_answer = Some(WireState::Pending);
    top_up_by_wallet(&client);
    let charging = |w: &Watch| payment(w) == Some(&PaymentState::Charging);
    watch.until("charging", charging).await;
    client.dispatch(Intent::DismissPayment);
    watch.until("dismissed", |w| payment(w).is_none()).await;

    client.dispatch(Intent::BuyCredits {
        cents: 5_000,
        by: PayWith::Wallet { id: 1 },
    });
    watch
        .until("the charge named", |w| {
            let payment = w.credits.as_ref().unwrap().payment.as_ref();
            payment.is_some_and(|payment| {
                payment.state == PaymentState::Charging
                    && payment.price.as_deref() == Some("$25")
            })
        })
        .await;
    platform.servers().payments[0].state = WireState::Paid;
    client.dispatch(Intent::CheckPayment);
    watch.until("paid", paid).await;
    let servers = platform.servers();
    assert_eq!((servers.charges, servers.payments.len()), (1, 1));
}

/// A charge the wallet refused shows failed, with the wallet's words.
#[tokio::test(start_paused = true)]
async fn shows_a_refused_charge() {
    let plan = Some(active_plan(true));
    let (client, platform, mut watch) = signed_up_with_wallet(plan).await;
    platform.servers().charge_answer = Some(WireState::Failed);
    top_up_by_wallet(&client);
    watch
        .until("failed", |w| {
            matches!(
                payment(w),
                Some(PaymentState::Failed { error, .. })
                    if error.message == "The wallet has too little"
            )
        })
        .await;
}

/// A device signed up, with an active plan, that may top up by invoice.
async fn signed_up_to_top_up() -> (Client, Arc<TestPlatform>, Watch) {
    let (client, platform) = client();
    platform.servers().plan = Some(active_plan(true));
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    watch
        .until("the offer", |w| {
            w.credits.as_ref().is_some_and(|c| c.can.invoice)
        })
        .await;
    (client, platform, watch)
}

/// Asks for `cents` of extra credits by invoice.
fn top_up_by_invoice(client: &Client, cents: i64) {
    client.dispatch(Intent::BuyCredits {
        cents,
        by: PayWith::Invoice,
    });
}

/// The invoice shown, and when it expires, in unix seconds.
fn invoice(w: &Watch) -> Option<(&str, u64)> {
    match payment(w)? {
        PaymentState::Invoice {
            invoice,
            expires_at,
            ..
        } => Some((invoice, *expires_at)),
        _ => None,
    }
}

/// A top-up by invoice shows the invoice, which is read until it is paid.
/// Asked again for as much, with 2 minutes left, it is the same one.
#[tokio::test(start_paused = true)]
async fn tops_up_by_invoice() {
    let (client, platform, mut watch) = signed_up_to_top_up().await;
    top_up_by_invoice(&client, 2_500);
    watch.until("the invoice", |w| invoice(w).is_some()).await;
    assert_eq!(invoice(&watch).unwrap().0, "lnbc1test1");
    let shown = watch.credits.as_ref().unwrap().payment.clone().unwrap();
    assert_eq!(shown.method, PayMethod::Invoice);
    assert!(matches!(
        shown.state,
        PaymentState::Invoice { sats: 25_000, .. }
    ));

    client.dispatch(Intent::DismissPayment);
    watch.until("dismissed", |w| payment(w).is_none()).await;
    top_up_by_invoice(&client, 2_500);
    watch
        .until("the same invoice", |w| invoice(w).is_some())
        .await;
    assert_eq!(invoice(&watch).unwrap().0, "lnbc1test1");
    assert_eq!(platform.servers().payments.len(), 1);

    let before = watch.credits.as_ref().unwrap().balance_micro;
    {
        let mut servers = platform.servers();
        servers.payments[0].state = WireState::Paid;
        servers.balance_micro += 25_000_000;
    }
    client.dispatch(Intent::CheckPayment);
    watch.until("paid", paid).await;
    watch
        .until("the credit", |w| {
            let balance = w.credits.as_ref().unwrap().balance_micro;
            balance == before + 25_000_000
        })
        .await;
}

/// An invoice shows expired once it expires, by this device's clock, but is
/// read on through the grace: one the server then says was paid in time
/// shows paid.
#[tokio::test(start_paused = true)]
async fn reads_an_expired_invoice_through_the_grace() {
    for late_paid in [false, true] {
        let (client, platform, mut watch) = signed_up_to_top_up().await;
        platform.servers().invoice_secs = Some(1);
        top_up_by_invoice(&client, 2_500);
        watch.until("the invoice", |w| invoice(w).is_some()).await;
        let (_, expires_at) = invoice(&watch).unwrap();

        // Past its expiry, which a check reads at once.
        let past = expires_at * 1000 + 100;
        let wait = past.saturating_sub(platform.now_ms());
        tokio::time::sleep(Duration::from_millis(wait)).await;
        if late_paid {
            platform.servers().payments[0].state = WireState::Paid;
        }
        client.dispatch(Intent::CheckPayment);
        match late_paid {
            true => watch.until("paid", paid).await,
            false => {
                let expired =
                    |w: &Watch| payment(w) == Some(&PaymentState::Expired);
                watch.until("expired", expired).await;
                servers_hold(&platform, "a read", |s| s.payment_reads == 1)
                    .await;
                assert_eq!(payment(&watch), Some(&PaymentState::Expired));
            }
        }
    }
}

/// With 3 invoices unpaid, a top-up by invoice fails, in the server's
/// words.
#[tokio::test(start_paused = true)]
async fn refuses_a_fourth_unpaid_invoice() {
    let (client, platform, mut watch) = signed_up_to_top_up().await;
    for cents in [1_000, 2_000, 3_000] {
        top_up_by_invoice(&client, cents);
        watch.until("the invoice", |w| invoice(w).is_some()).await;
        client.dispatch(Intent::DismissPayment);
        watch.until("dismissed", |w| payment(w).is_none()).await;
    }
    top_up_by_invoice(&client, 4_000);
    watch
        .until("refused", |w| {
            matches!(
                payment(w),
                Some(PaymentState::Failed { error, .. })
                    if error.message.starts_with("Three invoices are unpaid")
            )
        })
        .await;
    assert_eq!(platform.servers().payments.len(), 3);
}

/// The Customer Portal's page opens for an account with a plan, and fails
/// for one without.
#[tokio::test(start_paused = true)]
async fn opens_the_portal() {
    let (client, platform, mut watch) = signed_up().await;
    let portal = |w: &Watch| w.credits.as_ref()?.portal.clone();
    client.dispatch(Intent::OpenPortal);
    watch
        .until("failed", |w| {
            matches!(portal(w), Some(PortalView::Failed { .. }))
        })
        .await;

    platform.servers().plan = Some(active_plan(true));
    client.dispatch(Intent::OpenPortal);
    let url = "https://portal.invalid/session".to_owned();
    let ready = Some(PortalView::Ready { url });
    watch.until("the page", |w| portal(w) == ready).await;
}

/// The plan's renewal stops and resumes by its card, and resuming a plan
/// that nothing can renew is refused as `nothing_to_resume`.
#[tokio::test(start_paused = true)]
async fn stops_and_resumes_the_renewal() {
    let (client, platform, mut watch) = signed_up().await;
    let renews = |w: &Watch| match w.credits.as_ref()?.plan.as_ref()?.standing {
        PlanStanding::Active { renews, .. } => Some(renews),
        _ => None,
    };

    platform.servers().plan = Some(active_plan(true));
    client.dispatch(Intent::SetRenewal { renews: false });
    watch.until("stopped", |w| renews(w) == Some(false)).await;
    assert!(!platform.servers().plan.as_ref().unwrap().renews);
    client.dispatch(Intent::SetRenewal { renews: true });
    watch.until("resumed", |w| renews(w) == Some(true)).await;
    assert_eq!(watch.errors, []);

    // A plan with no card, and no wallet to renew it.
    platform.servers().plan = Some(active_plan(false));
    client.dispatch(Intent::SetRenewal { renews: true });
    watch.until("the refusal", |w| !w.errors.is_empty()).await;
    let kinds = watch.errors.iter().map(|e| e.kind).collect::<Vec<_>>();
    assert_eq!(kinds, [ErrorKind::NothingToResume]);
    watch.until("still off", |w| renews(w) == Some(false)).await;
}

/// While the plan has lapsed, focus asks no wake. Once it is paid, the cloud
/// home is woken, once, though no wake was refused, and whether focus is on
/// it or on a machine home.
#[tokio::test(start_paused = true)]
async fn wakes_once_the_plan_is_paid() {
    for on_laptop in [false, true] {
        let (client, platform) = client();
        let mut watch = Watch::new(&client);
        let plan = PlanStatus {
            name: "lexe.bot".to_owned(),
            paid_until: 1_700_000_000,
            renews: false,
            renews_by: None,
            state: PlanState::Lapsed,
            method: WirePayMethod::Card,
            card_saved: false,
            allowance: None,
            comeback: None,
            breaks_at: None,
            due: None,
            apple: None,
        };
        {
            let mut servers = platform.servers();
            servers.plan = Some(plan.clone());
            servers.spendable_micro = Some(0);
        }
        sign_up(&client, &mut watch).await;
        let home = cloud_home(&platform).await;
        watch.until("the cloud home", shows(home)).await;
        if on_laptop {
            let writer = Writer::of(&client);
            let laptop = machine_home(&platform, &writer, "Laptop", false);
            watch.until("the laptop", shows(laptop)).await;
            client.dispatch(Intent::SelectHome {
                home: laptop.to_string(),
            });
        }
        // Lapsed with renewal off, it ended.
        let ended = |w: &Watch| {
            let credits = w.credits.as_ref();
            credits.is_some_and(|c| credit_reason(c) == Some(WhyOut::Ended))
        };
        watch.until("ended", ended).await;

        for _ in 0..3 {
            client.dispatch(Intent::Focus { chat: None });
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        {
            let servers = platform.servers();
            assert_eq!((servers.refused_wakes, servers.wakes), (0, 0));
        }

        {
            let mut servers = platform.servers();
            servers.plan = Some(PlanStatus {
                state: PlanState::Active,
                ..plan
            });
            servers.spendable_micro = Some(5_000_000);
        }
        watch
            .until("paid", |w| {
                w.credits
                    .as_ref()
                    .is_some_and(|c| credit_reason(c).is_none())
            })
            .await;
        servers_hold(&platform, "a wake", |s| s.wakes == 1).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(platform.servers().wakes, 1, "{on_laptop}");
    }
}

/// The credit history reads a page at a time, sending back the opaque
/// `next` as the server gave it, and keeps the first page's balance.
#[tokio::test(start_paused = true)]
async fn reads_the_credit_history() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    {
        let mut servers = platform.servers();
        servers.balance_micro = 7_000_000;
        servers.credit_history = (0..60)
            .map(|day| CreditEntry {
                kind: CreditEntryKind::Models,
                at: 1_700_000_000 - day * 86_400,
                micro: -12_345,
                total_micro: -12_345,
                note: None,
                paid_cents: None,
                period: None,
            })
            .collect();
    }
    let loaded = |len: usize| {
        move |w: &Watch| {
            let history = w.credit_history.as_ref();
            history.is_some_and(|h| !h.loading && h.entries.len() == len)
        }
    };

    client.dispatch(Intent::OpenCredits);
    watch.until("the first page", loaded(50)).await;
    let first = watch.credit_history.clone().unwrap();
    assert!(first.more);
    assert_eq!(first.entries[0].amount.as_deref(), Some("−13 credits"));
    client.dispatch(Intent::MoreCredits);
    watch.until("the next page", loaded(60)).await;
    let all = watch.credit_history.clone().unwrap();
    assert!(!all.more);
    assert_eq!(all.credits.unwrap().balance_micro, 7_000_000);
}

/// A signup needs the invite the server asks for, and waits out another
/// signup for the same cloud home.
#[tokio::test(start_paused = true)]
async fn signs_up_with_an_invite() {
    let (client, platform) = client();
    platform.servers().invite = Some("Let me in".to_owned());
    platform.servers().pending_signups = 2;
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    let sign_up = |invite: Option<&str>| Intent::SignUp {
        password: Secret::new(PASSWORD),
        email: None,
        invite: invite.map(str::to_owned),
    };

    client.dispatch(sign_up(None));
    watch
        .until("no invite", |w| w.signed_out_with(ErrorKind::Invite))
        .await;
    client.dispatch(sign_up(Some("Let me in")));
    watch
        .until("the code", |w| {
            matches!(w.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
    assert_eq!(platform.servers().pending_signups, 0);
}

/// A sign-up the server refused for a bad invite is forgotten, while one it
/// may yet make, as when another for the same home is under way, is kept,
/// and finished by the next with the same password.
#[tokio::test(start_paused = true)]
async fn keeps_a_sign_up_the_server_may_yet_make() {
    let (client, platform) = client();
    platform.servers().invite = Some("Let me in".to_owned());
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    let sign_up = |invite: &str| Intent::SignUp {
        password: Secret::new(PASSWORD),
        email: None,
        invite: Some(invite.to_owned()),
    };
    let unfinished = |kind, unfinished| {
        move |w: &Watch| match &w.session {
            Some(SessionView::SignedOut {
                error: Some(error),
                sign_up_unfinished,
                keep_unlocked: None,
            }) => error.kind == kind && *sign_up_unfinished == unfinished,
            _ => false,
        }
    };

    client.dispatch(sign_up("Not the invite"));
    watch
        .until("refused", unfinished(ErrorKind::Invite, false))
        .await;

    platform.servers().pending_signups = u32::MAX;
    client.dispatch(sign_up("Let me in"));
    watch
        .until("still pending", unfinished(ErrorKind::Other, true))
        .await;
    platform.servers().pending_signups = 0;
    client.dispatch(sign_up("Let me in"));
    watch
        .until("the code", |w| {
            matches!(w.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
    assert_eq!(platform.servers().accounts.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn recovers() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let code = sign_up(&client, &mut watch).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    client.dispatch(Intent::SignOut);
    watch
        .until("signed out", |w| {
            matches!(w.session, Some(SessionView::SignedOut { .. }))
        })
        .await;

    // Another code matches no account.
    let other = RecoveryCode::from_rng(&mut SysRng::new()).to_text();
    client.dispatch(Intent::Recover {
        code: Secret::new(other.expose_secret().clone()),
        password: Secret::new("a brand new passphrase, quite long"),
    });
    watch
        .until("no account", forgotten(no_recovery_account()))
        .await;

    // A seed's text, as codes were before they could be replaced, is sent
    // nowhere.
    let requests = platform.servers().requests;
    let old = BotSeed::from_rng(&mut SysRng::new()).to_text();
    client.dispatch(Intent::Recover {
        code: Secret::new(old.expose_secret().clone()),
        password: Secret::new("a brand new passphrase, quite long"),
    });
    let message = InvalidRecoveryCode::Old.to_string();
    let old = ErrorView::new(ErrorKind::RecoveryCode, message);
    watch.until("old", forgotten(old)).await;
    assert_eq!(platform.servers().requests, requests);

    // The code alone finds its account, as lexe.bot numbers it.
    client.dispatch(Intent::Recover {
        code: Secret::new(code.expose().to_lowercase().replace('-', " ")),
        password: Secret::new("a brand new passphrase, quite long"),
    });
    watch.until("recovered", Watch::ready).await;
    let Some(SessionView::Ready { account }) = &watch.session else {
        unreachable!("Ready");
    };
    assert_eq!(account.number, number.to_string());
    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { .. }))
        })
        .await;
    client.dispatch(Intent::Unlock {
        password: Secret::new("a brand new passphrase, quite long"),
    });
    watch.until("unlocked", Watch::ready).await;
}

/// A new recovery code is made once the password checks out here, and
/// sent only once saved. Until lexe.bot takes it the old code works, and
/// one whose send failed stays shown, to send again; one cancelled is never
/// sent. Once taken, the old code finds nothing, and the new one the
/// account.
#[tokio::test(start_paused = true)]
async fn replaces_the_recovery_code() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let old = sign_up(&client, &mut watch).await;
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let kept = || {
        let servers = platform.servers();
        let pair = servers.accounts[&number].recovery.as_ref().unwrap();
        pair.recovery_id.sha256()
    };
    let old_kept = kept();
    let replace = |password: &str| Intent::ReplaceRecoveryCode {
        password: Secret::new(password),
    };

    // A wrong password makes no code.
    client.dispatch(replace("not the password"));
    let error = ErrorView::new(ErrorKind::BadLogin, "Wrong password");
    let refused = Some(RecoveryChange::Refused { error });
    watch
        .until("refused", |w| recovery_change(w) == refused)
        .await;

    // One cancelled is never sent.
    client.dispatch(replace(PASSWORD));
    watch.until("shown", |w| new_code(w).is_some()).await;
    let requests = platform.servers().requests;
    client.dispatch(Intent::CancelRecoveryCode);
    watch
        .until("cancelled", |w| recovery_change(w).is_none())
        .await;
    assert_eq!(platform.servers().requests, requests);

    // One whose send failed stays shown.
    client.dispatch(replace(PASSWORD));
    watch.until("shown again", |w| new_code(w).is_some()).await;
    let (code, _) = new_code(&watch).unwrap();
    let refusal = ErrorResponse::new(BotErrorKind::Rejection, "Refused");
    platform.servers().refuse_on = Some(("/v1/account/recovery", 400, refusal));
    client.dispatch(Intent::RecoveryCodeSaved);
    let message =
        "Refused. The old code works until lexe.bot saves the new code.";
    let unsent = Some(RecoveryChange::Showing {
        code: code.clone(),
        error: Some(ErrorView::new(ErrorKind::Other, message)),
        maybe_taken: false,
    });
    watch
        .until("unsent", |w| recovery_change(w) == unsent)
        .await;
    assert_eq!(kept(), old_kept);

    // Sent again.
    platform.servers().refuse_on = None;
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("sent", |w| recovery_change(w).is_none()).await;
    let new = RecoveryCode::from_text(code.expose()).unwrap();
    assert_eq!(kept(), new.derive_recovery_id().sha256());

    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    let password = || Secret::new("a brand new passphrase, quite long");
    client.dispatch(Intent::Recover {
        code: old,
        password: password(),
    });
    watch
        .until("no account", forgotten(no_recovery_account()))
        .await;
    client.dispatch(Intent::Recover {
        code,
        password: password(),
    });
    watch.until("recovered", Watch::ready).await;
}

/// A send of the new recovery code that went unanswered, or met a server
/// error, may have gone through. So the code stays shown, in words that say
/// lexe.bot may have taken it, as every later failure's are. Sent again,
/// it is the same request, which lexe.bot takes again; Cancel drops it.
#[tokio::test(start_paused = true)]
async fn a_send_without_an_answer_may_have_replaced_the_code() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let kept = || {
        let servers = platform.servers();
        let pair = servers.accounts[&number].recovery.as_ref().unwrap();
        (pair.recovery_id.sha256(), pair.sealed_seed.clone())
    };
    let replace = || Intent::ReplaceRecoveryCode {
        password: Secret::new(PASSWORD),
    };
    let maybe_taken = |w: &Watch| {
        matches!(
            recovery_change(w),
            Some(RecoveryChange::Showing {
                maybe_taken: true,
                ..
            })
        )
    };

    // Its answer lost, the new code replaced the old, and stays shown.
    client.dispatch(replace());
    watch.until("shown", |w| new_code(w).is_some()).await;
    let (code, _) = new_code(&watch).unwrap();
    platform.servers().lose_recovery_answer = true;
    client.dispatch(Intent::RecoveryCodeSaved);
    let showing = |kind, why: &str| {
        let maybe = "lexe.bot may have saved the new code already, so keep \
                     the new code.";
        Some(RecoveryChange::Showing {
            code: code.clone(),
            error: Some(ErrorView::new(kind, format!("{why} {maybe}"))),
            maybe_taken: true,
        })
    };
    let unanswered =
        showing(ErrorKind::Network, "Can't reach lexe.bot. Try again.");
    watch
        .until("unanswered", |w| recovery_change(w) == unanswered)
        .await;
    let (taken, sealed) = kept();
    let new = RecoveryCode::from_text(code.expose()).unwrap();
    assert_eq!(taken, new.derive_recovery_id().sha256());

    // A refusal after that says so too.
    let refusal = ErrorResponse::new(BotErrorKind::Rejection, "Refused");
    platform.servers().refuse_on = Some(("/v1/account/recovery", 400, refusal));
    client.dispatch(Intent::RecoveryCodeSaved);
    let refused = showing(ErrorKind::Other, "Refused.");
    watch
        .until("refused", |w| recovery_change(w) == refused)
        .await;

    // Sent again: the same pair, which lexe.bot takes as the account's own.
    platform.servers().refuse_on = None;
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("sent", |w| recovery_change(w).is_none()).await;
    assert!(kept() == (taken, sealed));

    // A server error may have let the send through, and Cancel drops the
    // code.
    client.dispatch(replace());
    watch.until("shown again", |w| new_code(w).is_some()).await;
    let failure = ErrorResponse::new(BotErrorKind::Server, "Failed");
    platform.servers().refuse_on = Some(("/v1/account/recovery", 500, failure));
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("failed", maybe_taken).await;
    platform.servers().refuse_on = None;
    client.dispatch(Intent::CancelRecoveryCode);
    watch
        .until("cancelled", |w| recovery_change(w).is_none())
        .await;
}

/// An account with no recovery code, as one made before codes could be
/// replaced, says so, and a replacement makes its first.
#[tokio::test(start_paused = true)]
async fn makes_a_first_recovery_code() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    platform
        .servers()
        .accounts
        .get_mut(&number)
        .unwrap()
        .recovery = None;
    drop(watch);
    drop(client);
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let none = |w: &Watch| match &w.session {
        Some(SessionView::Ready { account }) => account.no_recovery_code,
        _ => false,
    };
    watch.until("no code", none).await;

    client.dispatch(Intent::ReplaceRecoveryCode {
        password: Secret::new(PASSWORD),
    });
    watch.until("shown", |w| new_code(w).is_some()).await;
    client.dispatch(Intent::RecoveryCodeSaved);
    watch
        .until("made", |w| !none(w) && recovery_change(w).is_none())
        .await;
    assert!(platform.servers().accounts[&number].recovery.is_some());
}

// --- Signing up and in by email --- //

const EMAIL: &str = "someone@example.com";

/// Awaiting a code for `task` mailed to `email`, an example.com address
/// whose mail is kept, with an error of `kind`.
fn awaiting(
    task: CodeTask,
    email: &str,
    kind: Option<ErrorKind>,
) -> impl Fn(&Watch) -> bool {
    code_step(task, email, kind, false)
}

/// As [`awaiting`], at a step that `resume_code` took up again, which asks
/// for the password.
fn resumed(
    task: CodeTask,
    email: &str,
    kind: Option<ErrorKind>,
) -> impl Fn(&Watch) -> bool {
    code_step(task, email, kind, true)
}

fn code_step(
    task: CodeTask,
    email: &str,
    kind: Option<ErrorKind>,
    password_needed: bool,
) -> impl Fn(&Watch) -> bool {
    move |w| match &w.session {
        Some(SessionView::AwaitingCode {
            task: t,
            email: e,
            mail_kept: true,
            error,
            password_needed: p,
            ..
        }) =>
            *t == task
                && e == email
                && error.as_ref().map(|e| e.kind) == kind
                && *p == password_needed,
        _ => false,
    }
}

/// What a UI keeps of the code step shown, to take it up again with.
fn resume_code(w: &Watch) -> Intent {
    let Some(SessionView::AwaitingCode {
        task,
        email,
        mail_kept,
        flow,
        invite,
        invite_months,
        mailed_at,
        ..
    }) = w.session.clone()
    else {
        panic!("No code step");
    };
    Intent::ResumeCode {
        task,
        flow,
        email,
        mail_kept,
        invite,
        invite_months,
        mailed_at,
    }
}

/// `client` started again on `platform`, as by a reload: what it held in
/// memory, the code step's attempt with it, is gone.
async fn reloaded(
    client: Client,
    watch: Watch,
    platform: &Arc<TestPlatform>,
) -> (Client, Watch) {
    drop(watch);
    drop(client);
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    (client, watch)
}

/// The code `code` with `password`, as a step taken up again takes them.
fn enter_with(code: &str, password: &str) -> Intent {
    Intent::EnterCode {
        code: Secret::new(code),
        password: Some(Secret::new(password)),
    }
}

fn enter_code(code: &str) -> Intent {
    let code = Secret::new(code);
    Intent::EnterCode {
        code,
        password: None,
    }
}

fn sign_up_with(email: &str) -> Intent {
    Intent::SignUp {
        password: Secret::new(PASSWORD),
        email: Some(email.to_owned()),
        invite: None,
    }
}

fn sign_in_as(name: &str, password: &str) -> Intent {
    Intent::SignIn {
        name: name.to_owned(),
        password: Secret::new(password),
    }
}

/// Whether the session signed out refusing a sign-in with `message`.
fn refused_sign_in(message: &str) -> impl Fn(&Watch) -> bool {
    let refusal = Some(ErrorView::new(ErrorKind::BadLogin, message));
    move |w| match &w.session {
        Some(SessionView::SignedOut { error, .. }) => *error == refusal,
        _ => false,
    }
}

/// Waits until the servers mailed `count` mails, and no more.
async fn until_mailed(platform: &TestPlatform, count: usize) {
    let mailed = || platform.servers().mailbox.len();
    poll_until(&format!("{count} mails"), async || mailed() >= count).await;
    assert_eq!(mailed(), count);
}

/// Signs up with [`EMAIL`], and saves the recovery code: it, and the
/// account's number.
async fn signed_up_with_email(
    client: &Client,
    platform: &TestPlatform,
    watch: &mut Watch,
) -> (Secret, AccountNumber) {
    watch.until("start", Watch::started).await;
    client.dispatch(sign_up_with(EMAIL));
    let task = CodeTask::SignUp;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
    watch
        .until("the code", |w| {
            matches!(w.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
    let Some(SessionView::RecoveryCode { code, .. }) = watch.session.clone()
    else {
        unreachable!("Just matched");
    };
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    (code, number)
}

/// The account's email, while it is ready.
fn email_of(w: &Watch) -> Option<Option<&str>> {
    match &w.session {
        Some(SessionView::Ready { account }) => Some(account.email.as_deref()),
        _ => None,
    }
}

/// The email the device keeps for its account.
async fn kept_email(platform: &TestPlatform) -> Option<String> {
    let kept = platform.native.load("account".to_owned()).await.unwrap();
    let kept = serde_json::from_slice::<Value>(&kept.unwrap()).unwrap();
    kept["email"].as_str().map(str::to_owned)
}

/// An email that isn't one fails on the device, before any request: at
/// sign-up, as a sign-in's name, and as the account's.
#[tokio::test(start_paused = true)]
async fn checks_an_email_before_sending_it() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    let requests = platform.servers().requests;
    client.dispatch(sign_up_with("someone@example"));
    watch
        .until("no sign-up", |w| w.signed_out_with(ErrorKind::Email))
        .await;
    client.dispatch(sign_in_as("someone@", PASSWORD));
    watch
        .until("no sign-in", |w| {
            w.signed_out_with(ErrorKind::AccountNumber)
        })
        .await;
    assert_eq!(platform.servers().requests, requests);

    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::SetEmail {
        email: "some one@example.com".to_owned(),
    });
    watch
        .until("no email", |w| match &w.session {
            Some(SessionView::Ready { account }) => matches!(
                &account.email_change,
                Some(EmailChange::Refused { error })
                    if error.kind == ErrorKind::Email
            ),
            _ => false,
        })
        .await;
    let urls = platform.servers().urls.clone();
    assert!(urls.iter().all(|url| !url.contains("/v1/account/email")));
}

/// A number whose check digit shows a typo fails on the device, before any
/// request, with words that say so.
#[tokio::test(start_paused = true)]
async fn checks_a_number_before_sending_it() {
    let typo = Some(ErrorView::new(
        ErrorKind::AccountNumber,
        "That isn't a lexe.bot account number: check it for a typo",
    ));
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    let requests = platform.servers().requests;
    // 1234 567 894 with its last two digits swapped.
    client.dispatch(sign_in_as("1234 567 849", PASSWORD));
    watch
        .until("no sign-in", |w| match &w.session {
            Some(SessionView::SignedOut { error, .. }) => *error == typo,
            _ => false,
        })
        .await;
    assert_eq!(platform.servers().requests, requests);
}

/// An address that the device takes but lexe.bot refuses shows under the
/// field it was typed in: at sign-up, as a sign-in's name, and as the
/// account's.
#[tokio::test(start_paused = true)]
async fn shows_a_refused_email_under_its_field() {
    const MALFORMED: &str = "jöe@example.com";
    let refused = |kind| {
        let message = "That doesn't look like an email address";
        Some(ErrorView::new(kind, message))
    };
    let signed_out = |kind| {
        move |w: &Watch| match &w.session {
            Some(SessionView::SignedOut { error, .. }) =>
                *error == refused(kind),
            _ => false,
        }
    };
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    client.dispatch(sign_up_with(MALFORMED));
    watch
        .until("no sign-up", signed_out(ErrorKind::Email))
        .await;
    client.dispatch(sign_in_as("a..b@example.com", PASSWORD));
    watch
        .until("no sign-in", signed_out(ErrorKind::AccountNumber))
        .await;
    let urls = platform.servers().urls.clone();
    assert!(urls.iter().any(|url| url.ends_with("/v1/signup/code")));
    assert!(urls.iter().any(|url| url.ends_with("/v1/login/start")));

    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::SetEmail {
        email: MALFORMED.to_owned(),
    });
    watch
        .until("no email", |w| match &w.session {
            Some(SessionView::Ready { account }) => matches!(
                &account.email_change,
                Some(EmailChange::Refused { error })
                    if Some(error) == refused(ErrorKind::Email).as_ref()
            ),
            _ => false,
        })
        .await;
}

/// A sign-up with an email awaits the code mailed there, keeping nothing
/// until it is entered. A wrong code, or one whose flow ended, awaits
/// another, and `resend_code` mails a new one; the right one, as typed,
/// makes the account with the address.
#[tokio::test(start_paused = true)]
async fn signs_up_with_a_mailed_code() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    client.dispatch(sign_up_with(&format!("  {EMAIL} ")));
    let task = CodeTask::SignUp;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    let kept = || platform.native.load("sign-up".to_owned());
    assert_eq!(kept().await.unwrap(), None);
    assert!(platform.servers().accounts.is_empty());

    let bad_code = Some(ErrorKind::BadCode);
    client.dispatch(enter_code("not the code"));
    watch
        .until("a wrong code", awaiting(task, EMAIL, bad_code))
        .await;
    assert!(platform.servers().accounts.is_empty());
    assert_eq!(kept().await.unwrap(), None);
    let Some(SessionView::AwaitingCode { error, .. }) = &watch.session else {
        unreachable!("Just matched");
    };
    assert_eq!(*error, Some(ErrorView::bad_code()));

    // A flow that ended takes no code, until another is mailed.
    platform.servers().expire_codes();
    let code = platform.servers().code_for(EMAIL);
    client.dispatch(enter_code(&code));
    watch
        .until("sent", |w| {
            matches!(w.session, Some(SessionView::Working { .. }))
        })
        .await;
    watch
        .until("refused", awaiting(task, EMAIL, bad_code))
        .await;
    client.dispatch(Intent::ResendCode { password: None });
    until_mailed(&platform, 2).await;
    let code = platform.servers().code_for(EMAIL);
    client.dispatch(enter_code(&format!(" {} ", code.to_uppercase())));
    watch
        .until("the recovery code", |w| {
            matches!(
                &w.session,
                Some(SessionView::RecoveryCode { email: Some(email), .. })
                    if email == EMAIL
            )
        })
        .await;
    let email = platform
        .servers()
        .accounts
        .values()
        .next()
        .map(|a| a.email.clone());
    assert_eq!(email.flatten().as_deref(), Some(EMAIL));
    client.dispatch(Intent::RecoveryCodeSaved);
    watch
        .until("ready", |w| email_of(w) == Some(Some(EMAIL)))
        .await;
    assert_eq!(kept_email(&platform).await.as_deref(), Some(EMAIL));
    assert_eq!(kept().await.unwrap(), None);
}

/// lexe.bot checks a sign-up's invite before it mails a code: on the first
/// ask, whose refusal keeps nothing, and on each code mailed again, whose
/// refusal ends the sign-up.
#[tokio::test(start_paused = true)]
async fn refuses_a_sign_up_for_its_invite_before_mailing() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    let no_invite = |w: &Watch| match &w.session {
        Some(SessionView::SignedOut {
            error: Some(error),
            sign_up_unfinished: false,
            keep_unlocked: None,
        }) => error.kind == ErrorKind::Invite,
        _ => false,
    };
    let kept = || platform.native.load("sign-up".to_owned());
    platform.servers().invite = Some("Let me in".to_owned());
    client.dispatch(sign_up_with(EMAIL));
    watch.until("no invite", no_invite).await;
    assert!(platform.servers().mailbox.is_empty());
    assert_eq!(kept().await.unwrap(), None);

    client.dispatch(Intent::SignUp {
        password: Secret::new(PASSWORD),
        email: Some(EMAIL.to_owned()),
        invite: Some("Let me in".to_owned()),
    });
    let task = CodeTask::SignUp;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    client.dispatch(Intent::ResendCode { password: None });
    until_mailed(&platform, 2).await;
    platform.servers().invite = Some("Another".to_owned());
    client.dispatch(Intent::ResendCode { password: None });
    watch.until("no invite on resending", no_invite).await;
    assert_eq!(platform.servers().mailbox.len(), 2);
    assert_eq!(kept().await.unwrap(), None);
}

/// Each refused `resend_code` ends with an update that shows it, even one
/// the same as the last: the error clears while the code is asked for.
#[tokio::test(start_paused = true)]
async fn shows_each_refused_resend() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    client.dispatch(sign_up_with(EMAIL));
    let task = CodeTask::SignUp;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    platform.servers().mail_limited = true;
    let limited = Some(ErrorKind::RateLimited);
    client.dispatch(Intent::ResendCode { password: None });
    watch.until("refused", awaiting(task, EMAIL, limited)).await;
    client.dispatch(Intent::ResendCode { password: None });
    watch.until("cleared", awaiting(task, EMAIL, None)).await;
    watch
        .until("refused again", awaiting(task, EMAIL, limited))
        .await;
}

/// A sign-up whose address another account takes before the code is
/// entered is refused for good, saying so. One whose invite stopped
/// passing since the code was mailed is refused once it is entered, and
/// goes again from the form, with a new code.
#[tokio::test(start_paused = true)]
async fn refuses_a_sign_up_by_email() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    client.dispatch(sign_up_with(EMAIL));
    let task = CodeTask::SignUp;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    platform.servers().take_email(EMAIL);
    client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
    watch
        .until("taken", |w| match &w.session {
            Some(SessionView::SignedOut {
                error: Some(error),
                sign_up_unfinished: false,
                keep_unlocked: None,
            }) => *error == ErrorView::email_taken(),
            _ => false,
        })
        .await;

    // The invite is checked again once the code is entered, whose refusal
    // doesn't spend it.
    const OTHER: &str = "other@example.com";
    client.dispatch(sign_up_with(OTHER));
    watch.until("awaiting", awaiting(task, OTHER, None)).await;
    platform.servers().invite = Some("Let me in".to_owned());
    let code = platform.servers().code_for(OTHER);
    client.dispatch(enter_code(&code));
    watch
        .until("no invite", |w| match &w.session {
            Some(SessionView::SignedOut {
                error: Some(error),
                sign_up_unfinished: false,
                keep_unlocked: None,
            }) => error.kind == ErrorKind::Invite,
            _ => false,
        })
        .await;
    let tries = |servers: &Servers| {
        let flows = servers.mail_flows.values();
        flows
            .filter(|flow| flow.email == OTHER)
            .map(|f| f.tries)
            .sum::<u32>()
    };
    assert_eq!(tries(&platform.servers()), 5);

    client.dispatch(Intent::SignUp {
        password: Secret::new(PASSWORD),
        email: Some(OTHER.to_owned()),
        invite: Some("Let me in".to_owned()),
    });
    watch
        .until("awaiting again", awaiting(task, OTHER, None))
        .await;
    assert_ne!(platform.servers().code_for(OTHER), code);
    client.dispatch(enter_code(&platform.servers().code_for(OTHER)));
    watch
        .until("the recovery code", |w| {
            matches!(w.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
}

/// A sign-up with an email whose answer was lost after it went through is
/// finished with its password and no new code: lexe.bot answers for the
/// account key before it looks at a code, whose flow is spent.
#[tokio::test(start_paused = true)]
async fn finishes_a_sign_up_by_email_whose_answer_was_lost() {
    let (client, platform) = client();
    platform.servers().lose_signup_answer = true;
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    client.dispatch(sign_up_with(EMAIL));
    let task = CodeTask::SignUp;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
    watch
        .until("the lost answer", |w| match &w.session {
            Some(SessionView::SignedOut {
                error: Some(error),
                sign_up_unfinished: true,
                keep_unlocked: None,
            }) => error.kind == ErrorKind::Network,
            _ => false,
        })
        .await;
    let number = *platform.servers().accounts.keys().next().unwrap();

    // The form, sent again, finishes it.
    let mailed = platform.servers().mailbox.len();
    client.dispatch(sign_up_with(EMAIL));
    watch
        .until("the recovery code", |w| {
            matches!(
                &w.session,
                Some(SessionView::RecoveryCode { account, email, .. })
                    if *account == number.to_string()
                        && email.as_deref() == Some(EMAIL)
            )
        })
        .await;
    assert_eq!(platform.servers().mailbox.len(), mailed);
    assert_eq!(platform.servers().accounts.len(), 1);
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;
    let kept = platform.native.load("sign-up".to_owned()).await.unwrap();
    assert_eq!(kept, None);
}

/// A sign-in by email awaits the code that lexe.bot mails once it takes
/// the password. A wrong code awaits another, the right one signs in to
/// the account, whose number lexe.bot tells, and a password lexe.bot no
/// longer takes is refused. By number, a sign-in takes no code.
#[tokio::test(start_paused = true)]
async fn signs_in_by_email_with_a_mailed_code() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let (_, number) =
        signed_up_with_email(&client, &platform, &mut watch).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;

    let typed = "  Someone@Example.com ";
    client.dispatch(sign_in_as(typed, "not the password at all"));
    let by_email = "Wrong email or password";
    watch
        .until("a wrong password", refused_sign_in(by_email))
        .await;
    let mailed = platform.servers().mailbox.len();
    let as_typed = "Someone@Example.com";
    client.dispatch(sign_in_as(typed, PASSWORD));
    let task = CodeTask::SignIn;
    watch
        .until("awaiting", awaiting(task, as_typed, None))
        .await;
    assert_eq!(platform.servers().mailbox.len(), mailed + 1);
    let bad_code = Some(ErrorKind::BadCode);
    client.dispatch(enter_code("not the code"));
    watch
        .until("a wrong code", awaiting(task, as_typed, bad_code))
        .await;
    client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
    watch
        .until("signed in", |w| email_of(w) == Some(Some(EMAIL)))
        .await;
    let Some(SessionView::Ready { account }) = &watch.session else {
        unreachable!("Just matched");
    };
    assert_eq!(account.number, number.to_string());
    assert_eq!(kept_email(&platform).await.as_deref(), Some(EMAIL));

    // A password changed elsewhere since the code was mailed: a code
    // mailed again is refused, and so is the one mailed.
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    client.dispatch(sign_in_as(EMAIL, PASSWORD));
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    platform
        .servers()
        .accounts
        .get_mut(&number)
        .unwrap()
        .auth_hash = [0; 32];
    client.dispatch(Intent::ResendCode { password: None });
    watch
        .until("not mailed again", |w| match &w.session {
            Some(SessionView::AwaitingCode {
                error: Some(error), ..
            }) =>
                error.kind == ErrorKind::BadLogin && error.message == by_email,
            _ => false,
        })
        .await;
    client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
    watch.until("refused", refused_sign_in(by_email)).await;
}

/// A sign-in by number takes no code, whether or not the account has an
/// email.
#[tokio::test(start_paused = true)]
async fn signs_in_by_number_with_no_code() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let (_, number) =
        signed_up_with_email(&client, &platform, &mut watch).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    let mailed = platform.servers().mailbox.len();
    client.dispatch(sign_in_as(&number.to_string(), PASSWORD));
    watch
        .until("signed in", |w| email_of(w) == Some(Some(EMAIL)))
        .await;
    assert_eq!(platform.servers().mailbox.len(), mailed);
}

/// A sign-in's code whose flow ended takes no code, until `resend_code`
/// mails a new one, which lexe.bot sends only for the password.
#[tokio::test(start_paused = true)]
async fn mails_a_sign_in_code_again() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    signed_up_with_email(&client, &platform, &mut watch).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    client.dispatch(sign_in_as(EMAIL, PASSWORD));
    let task = CodeTask::SignIn;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    platform.servers().expire_codes();
    client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
    let bad_code = Some(ErrorKind::BadCode);
    watch
        .until("refused", awaiting(task, EMAIL, bad_code))
        .await;
    let mailed = platform.servers().mailbox.len();
    client.dispatch(Intent::ResendCode { password: None });
    until_mailed(&platform, mailed + 1).await;
    client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
    watch.until("signed in", Watch::ready).await;
}

/// What the password stretched into, held while a code is awaited, is
/// dropped when the code is given up on, at a sign-out, by another task
/// and at the task's end: a code entered after any of them sends nothing.
/// It is never kept, nor in a view.
#[tokio::test(start_paused = true)]
async fn drops_the_stretched_password() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let mut updates = client.subscribe();
    signed_up_with_email(&client, &platform, &mut watch).await;
    let task = CodeTask::SignIn;
    // How many stretched passwords the client holds.
    let held = || super::accounts::STRETCHED.with(Cell::get);
    let awaited = async |watch: &mut Watch| {
        client.dispatch(sign_in_as(EMAIL, PASSWORD));
        watch.until("awaiting", awaiting(task, EMAIL, None)).await;
        assert_eq!(held(), 1);
    };
    // A code entered once the attempt is over sends nothing.
    let signing_in = || {
        let urls = platform.servers().urls.clone();
        let signing_in = |url: &&String| {
            url.contains("/v1/login/") || url.contains("/v1/signup")
        };
        urls.iter().filter(signing_in).count()
    };
    let ignored = async |watch: &mut Watch| {
        assert_eq!(held(), 0);
        let asked = signing_in();
        client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
        client.dispatch(Intent::ResendCode { password: None });
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(signing_in(), asked);
        assert!(!matches!(
            watch.session,
            Some(SessionView::AwaitingCode { .. })
        ));
    };
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;

    awaited(&mut watch).await;
    client.dispatch(Intent::CancelCode);
    watch.until("given up", signed_out(true)).await;
    ignored(&mut watch).await;

    awaited(&mut watch).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    ignored(&mut watch).await;

    awaited(&mut watch).await;
    client.dispatch(Intent::Lock);
    watch.until("given up", signed_out(true)).await;
    ignored(&mut watch).await;

    awaited(&mut watch).await;
    let number = platform
        .servers()
        .accounts
        .keys()
        .next()
        .unwrap()
        .to_string();
    client.dispatch(sign_in_as(&number, PASSWORD));
    watch.until("signed in by number", Watch::ready).await;
    ignored(&mut watch).await;

    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    awaited(&mut watch).await;
    client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
    watch.until("signed in", Watch::ready).await;
    ignored(&mut watch).await;

    // The auth secret the password stretches to, as the requests sent it.
    let bodies = platform.servers().bodies.clone();
    let secrets = bodies
        .iter()
        .filter_map(|body| serde_json::from_slice::<Value>(body).ok())
        .filter_map(|body| Some(body.get("auth_secret")?.as_str()?.to_owned()))
        .collect::<BTreeSet<_>>();
    assert_eq!(secrets.len(), 1);
    let mut sent = Vec::new();
    while let Some(Some(update)) = updates.next().now_or_never() {
        sent.push(format!("{update:?}"));
        sent.push(serde_json::to_string(&update).unwrap());
    }
    let written = platform.written.lock().unwrap();
    for secret in &secrets {
        assert!(sent.iter().all(|update| !update.contains(secret.as_str())));
        assert!(written.iter().all(|value| !holds(value, secret)));
    }
}

/// The account's email is set by the code mailed to the new address, and
/// removed, here and in what the device keeps, as lexe.bot has it, each with
/// the account's password. A wrong code or password awaits another, an
/// address taken meanwhile is refused, and so is the account's own. A
/// removal with a wrong password is refused.
#[tokio::test(start_paused = true)]
async fn sets_and_removes_the_email() {
    let (client, platform, mut watch) = signed_up().await;
    let change = |w: &Watch| match &w.session {
        Some(SessionView::Ready { account }) => account.email_change.clone(),
        _ => None,
    };
    let set = |email: &str| Intent::SetEmail {
        email: email.to_owned(),
    };
    let confirm = |code: &str, password: &str| Intent::ConfirmEmail {
        code: Secret::new(code),
        password: Secret::new(password),
    };
    let remove = |password: &str| Intent::RemoveEmail {
        password: Secret::new(password),
    };
    let wrong = ErrorView::new(ErrorKind::BadLogin, "Wrong password");
    let awaiting = |email: &str, mail_kept, error: Option<ErrorView>| {
        let awaiting = EmailChange::AwaitingCode {
            email: email.to_owned(),
            mail_kept,
            error,
        };
        move |w: &Watch| change(w).as_ref() == Some(&awaiting)
    };

    let typed = "Someone@Example.com";
    client.dispatch(set(&format!(" {typed} ")));
    watch.until("awaiting", awaiting(typed, true, None)).await;
    client.dispatch(confirm("not the code", PASSWORD));
    let bad_code = Some(ErrorView::bad_code());
    watch
        .until("a wrong code", awaiting(typed, true, bad_code))
        .await;
    // A wrong password leaves the code to use again.
    let code = platform.servers().code_for(EMAIL);
    client.dispatch(confirm(&code, "not the password"));
    let wrong_password = Some(wrong.clone());
    watch
        .until("a wrong password", awaiting(typed, true, wrong_password))
        .await;
    client.dispatch(confirm(&code, PASSWORD));
    watch
        .until("set", |w| {
            email_of(w) == Some(Some(EMAIL)) && change(w).is_none()
        })
        .await;
    // The view shows the email before the device has kept it.
    let kept = async |email| kept_email(&platform).await.as_deref() == email;
    poll_until("kept", async || kept(Some(EMAIL)).await).await;

    // The account's own address, and one taken once its code was mailed,
    // whose mail was sent.
    client.dispatch(set(EMAIL));
    watch
        .until("its own", |w| {
            matches!(change(w), Some(EmailChange::Refused { .. }))
        })
        .await;
    client.dispatch(Intent::CancelEmailChange);
    watch.until("dismissed", |w| change(w).is_none()).await;
    const OTHER: &str = "other@lexe.app";
    client.dispatch(set(OTHER));
    watch.until("awaiting", awaiting(OTHER, false, None)).await;
    platform.servers().take_email(OTHER);
    client.dispatch(confirm(&platform.servers().code_for(OTHER), PASSWORD));
    let taken = Some(EmailChange::Refused {
        error: ErrorView::email_taken(),
    });
    watch.until("taken", |w| change(w) == taken).await;
    assert_eq!(email_of(&watch), Some(Some(EMAIL)));
    client.dispatch(Intent::CancelEmailChange);
    watch.until("dismissed", |w| change(w).is_none()).await;

    client.dispatch(remove("not the password"));
    let refused = Some(EmailChange::Refused { error: wrong });
    watch
        .until("a wrong password", |w| change(w) == refused)
        .await;
    assert_eq!(email_of(&watch), Some(Some(EMAIL)));
    client.dispatch(remove(PASSWORD));
    watch
        .until("removing", |w| change(w) == Some(EmailChange::Removing))
        .await;
    watch.until("removed", |w| email_of(w) == Some(None)).await;
    assert_eq!(change(&watch), None);
    poll_until("forgotten", async || kept(None).await).await;
    let number = *platform.servers().owners.values().next().unwrap();
    assert_eq!(platform.servers().accounts[&number].email, None);
}

/// A new email's code whose flow ended is refused until `resend_email_code`
/// mails another. A refused resend shows on the code step, and the last
/// error clears while a code is asked for.
#[tokio::test(start_paused = true)]
async fn mails_an_email_code_again() {
    let (client, platform, mut watch) = signed_up().await;
    let awaiting = |kind: Option<ErrorKind>| {
        move |w: &Watch| match &w.session {
            Some(SessionView::Ready { account }) => matches!(
                &account.email_change,
                Some(EmailChange::AwaitingCode { email, error, .. })
                    if email == EMAIL && error.as_ref().map(|e| e.kind) == kind
            ),
            _ => false,
        }
    };
    let confirm = |code: &str| Intent::ConfirmEmail {
        code: Secret::new(code),
        password: Secret::new(PASSWORD),
    };

    client.dispatch(Intent::SetEmail {
        email: EMAIL.to_owned(),
    });
    watch.until("awaiting", awaiting(None)).await;
    platform.servers().expire_codes();
    client.dispatch(confirm(&platform.servers().code_for(EMAIL)));
    let bad_code = Some(ErrorKind::BadCode);
    watch.until("expired", awaiting(bad_code)).await;

    platform.servers().mail_limited = true;
    client.dispatch(Intent::ResendEmailCode);
    watch.until("cleared", awaiting(None)).await;
    let limited = Some(ErrorKind::RateLimited);
    watch.until("refused", awaiting(limited)).await;

    platform.servers().mail_limited = false;
    let mailed = platform.servers().mailbox.len();
    client.dispatch(Intent::ResendEmailCode);
    until_mailed(&platform, mailed + 1).await;
    client.dispatch(confirm(&platform.servers().code_for(EMAIL)));
    watch
        .until("set", |w| email_of(w) == Some(Some(EMAIL)))
        .await;
}

/// Each resend names the flow it holds, which mails another code in it, so
/// that the code mailed before still works: a sign-up's, a sign-in's and a
/// new email's.
#[tokio::test(start_paused = true)]
async fn resends_in_the_same_flow() {
    const OTHER: &str = "other@example.com";
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    // Mails `to` again by `intent`, in the same flow: the code before.
    let resend = async |intent: Intent, to: &str| {
        let first = platform.servers().code_for(to);
        let (flows, mailed) = {
            let servers = platform.servers();
            (servers.mail_flows.len(), servers.mailbox.len())
        };
        client.dispatch(intent);
        until_mailed(&platform, mailed + 1).await;
        assert_eq!(platform.servers().mail_flows.len(), flows);
        first
    };

    client.dispatch(sign_up_with(EMAIL));
    let task = CodeTask::SignUp;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    let first = resend(Intent::ResendCode { password: None }, EMAIL).await;
    client.dispatch(enter_code(&first));
    watch
        .until("the recovery code", |w| {
            matches!(w.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;

    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    client.dispatch(sign_in_as(EMAIL, PASSWORD));
    let task = CodeTask::SignIn;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    let first = resend(Intent::ResendCode { password: None }, EMAIL).await;
    client.dispatch(enter_code(&first));
    watch.until("signed in", Watch::ready).await;

    client.dispatch(Intent::SetEmail {
        email: OTHER.to_owned(),
    });
    watch
        .until("awaiting", |w| match &w.session {
            Some(SessionView::Ready { account }) => matches!(
                account.email_change,
                Some(EmailChange::AwaitingCode { .. })
            ),
            _ => false,
        })
        .await;
    let first = resend(Intent::ResendEmailCode, OTHER).await;
    client.dispatch(Intent::ConfirmEmail {
        code: Secret::new(first),
        password: Secret::new(PASSWORD),
    });
    watch
        .until("set", |w| email_of(w) == Some(Some(OTHER)))
        .await;
}

/// A sign-up's code step comes back after a reload from what its view
/// showed, with its invite and the months it comps, asking for the
/// password again, and nothing goes without it. With the password, a wrong code
/// awaits another, as a live step does, and the code mailed before the reload
/// makes the account, after a resend too.
#[tokio::test(start_paused = true)]
async fn resumes_a_sign_up_code_step() {
    const INVITE: &str = "Let me in";
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    platform.servers().invite = Some(INVITE.to_owned());
    platform.servers().invite_months = 2;
    client.dispatch(Intent::SignUp {
        password: Secret::new(PASSWORD),
        email: Some(EMAIL.to_owned()),
        invite: Some(INVITE.to_owned()),
    });
    let task = CodeTask::SignUp;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    let first = platform.servers().code_for(EMAIL);
    let kept = resume_code(&watch);
    assert!(matches!(
        kept,
        Intent::ResumeCode {
            invite_months: 2,
            ..
        }
    ));
    let (client, mut watch) = reloaded(client, watch, &platform).await;

    client.dispatch(kept.clone());
    watch.until("taken up", resumed(task, EMAIL, None)).await;
    assert_eq!(resume_code(&watch), kept);
    let requests = platform.servers().requests;
    client.dispatch(enter_code(&first));
    let password = Some(ErrorKind::Password);
    watch
        .until("no password", resumed(task, EMAIL, password))
        .await;
    assert_eq!(platform.servers().requests, requests);

    // A password that breaks the rules is asked for again.
    client.dispatch(enter_with(&first, "short"));
    watch
        .until("stretching", |w| {
            matches!(w.session, Some(SessionView::Working { .. }))
        })
        .await;
    watch.until("refused", resumed(task, EMAIL, password)).await;
    assert!(platform.servers().accounts.is_empty());

    let bad_code = Some(ErrorKind::BadCode);
    client.dispatch(enter_with("not the code", PASSWORD));
    watch
        .until("a wrong code", awaiting(task, EMAIL, bad_code))
        .await;
    client.dispatch(Intent::ResendCode { password: None });
    until_mailed(&platform, 2).await;
    client.dispatch(enter_code(&first));
    watch
        .until("the recovery code", |w| {
            matches!(
                &w.session,
                Some(SessionView::RecoveryCode { email: Some(email), .. })
                    if email == EMAIL
            )
        })
        .await;
}

/// A sign-in's code step taken up again asks for the password for a new
/// code too, as lexe.bot mails one only for it: a wrong one is asked for
/// again, and the right one mails another code, which moves the step's
/// `mailed_at` on, in the same flow. The step comes back only while signed
/// out.
#[tokio::test(start_paused = true)]
async fn resumes_a_sign_in_code_step() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    signed_up_with_email(&client, &platform, &mut watch).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    client.dispatch(sign_in_as(EMAIL, PASSWORD));
    let task = CodeTask::SignIn;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    let first = platform.servers().code_for(EMAIL);
    let mut kept = resume_code(&watch);
    // As if mailed a minute before.
    let Intent::ResumeCode { mailed_at, .. } = &mut kept else {
        unreachable!("Just made");
    };
    *mailed_at -= 60_000;
    let kept_at = *mailed_at;
    // Given up, which drops the attempt, as a reload does.
    client.dispatch(Intent::CancelCode);
    watch.until("given up", signed_out(true)).await;
    client.dispatch(kept.clone());
    watch.until("taken up", resumed(task, EMAIL, None)).await;

    let mailed = platform.servers().mailbox.len();
    client.dispatch(Intent::ResendCode { password: None });
    let password = Some(ErrorKind::Password);
    watch
        .until("no password", resumed(task, EMAIL, password))
        .await;
    client.dispatch(Intent::ResendCode {
        password: Some(Secret::new("not the password at all")),
    });
    let bad_login = Some(ErrorKind::BadLogin);
    watch
        .until("a wrong password", resumed(task, EMAIL, bad_login))
        .await;
    assert_eq!(super::accounts::STRETCHED.with(Cell::get), 0);
    assert_eq!(platform.servers().mailbox.len(), mailed);
    client.dispatch(Intent::ResendCode {
        password: Some(Secret::new(PASSWORD)),
    });
    watch
        .until("mailed again", awaiting(task, EMAIL, None))
        .await;
    assert_eq!(platform.servers().mailbox.len(), mailed + 1);
    let Some(SessionView::AwaitingCode { mailed_at, .. }) = &watch.session
    else {
        unreachable!("Just matched");
    };
    assert!(*mailed_at > kept_at);
    client.dispatch(enter_code(&first));
    watch.until("signed in", Watch::ready).await;

    // Signed in, it takes nothing up.
    client.dispatch(kept);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut now = Watch::new(&client);
    now.until("the session", Watch::started).await;
    assert!(now.ready());
}

/// A sign-in's code step taken up again, entered with a wrong password, is
/// asked for the password again; with the right one, a code whose flow
/// ended is refused as on a live step, until a new code is mailed.
#[tokio::test(start_paused = true)]
async fn resumes_a_sign_in_whose_flow_ended() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    signed_up_with_email(&client, &platform, &mut watch).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    client.dispatch(sign_in_as(EMAIL, PASSWORD));
    let task = CodeTask::SignIn;
    watch.until("awaiting", awaiting(task, EMAIL, None)).await;
    let kept = resume_code(&watch);
    client.dispatch(Intent::CancelCode);
    watch.until("given up", signed_out(true)).await;
    client.dispatch(kept);
    watch.until("taken up", resumed(task, EMAIL, None)).await;

    let code = platform.servers().code_for(EMAIL);
    client.dispatch(enter_with(&code, "not the password at all"));
    let bad_login = Some(ErrorKind::BadLogin);
    watch
        .until("a wrong password", resumed(task, EMAIL, bad_login))
        .await;
    assert_eq!(super::accounts::STRETCHED.with(Cell::get), 0);

    platform.servers().expire_codes();
    client.dispatch(enter_with(&code, PASSWORD));
    let bad_code = Some(ErrorKind::BadCode);
    watch.until("ended", awaiting(task, EMAIL, bad_code)).await;
    let mailed = platform.servers().mailbox.len();
    client.dispatch(Intent::ResendCode { password: None });
    until_mailed(&platform, mailed + 1).await;
    client.dispatch(enter_code(&platform.servers().code_for(EMAIL)));
    watch.until("signed in", Watch::ready).await;
}

/// An email that another device sets is kept here too once this device
/// reads the account, so that its next unlock shows it.
#[tokio::test(start_paused = true)]
async fn keeps_an_email_set_elsewhere() {
    let (_client, platform, mut watch) = signed_up().await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let (other, mut other_watch) = sign_in_elsewhere(&platform, number).await;
    other.dispatch(Intent::SetEmail {
        email: EMAIL.to_owned(),
    });
    other_watch
        .until("the code mailed", |w| match &w.session {
            Some(SessionView::Ready { account }) => matches!(
                account.email_change,
                Some(EmailChange::AwaitingCode { .. })
            ),
            _ => false,
        })
        .await;
    other.dispatch(Intent::ConfirmEmail {
        code: Secret::new(platform.servers().code_for(EMAIL)),
        password: Secret::new(PASSWORD),
    });
    other_watch
        .until("set", |w| email_of(w) == Some(Some(EMAIL)))
        .await;

    watch
        .until("shown here", |w| email_of(w) == Some(Some(EMAIL)))
        .await;
    let kept = async || kept_email(&platform).await.as_deref() == Some(EMAIL);
    poll_until("kept here", kept).await;
}

/// An email that the mail provider refuses is `email_refused` once the
/// account is read. Setting a new email clears that at once, with no read,
/// and so does removing it.
#[tokio::test(start_paused = true)]
async fn shows_an_email_the_mail_provider_refuses() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let (_, number) =
        signed_up_with_email(&client, &platform, &mut watch).await;
    let refuse = || {
        let mut servers = platform.servers();
        servers.accounts.get_mut(&number).unwrap().email_refused = true;
    };
    let refused = |w: &Watch| match &w.session {
        Some(SessionView::Ready { account }) => Some(account.email_refused),
        _ => None,
    };
    let awaiting = |w: &Watch| match &w.session {
        Some(SessionView::Ready { account }) => matches!(
            account.email_change,
            Some(EmailChange::AwaitingCode { .. })
        ),
        _ => false,
    };

    refuse();
    watch.until("refused", |w| refused(w) == Some(true)).await;
    // With reads refused from here, only the change itself can clear it.
    platform.servers().refuse_account_reads = u32::MAX;
    const OTHER: &str = "other@example.com";
    client.dispatch(Intent::SetEmail {
        email: OTHER.to_owned(),
    });
    watch.until("awaiting", awaiting).await;
    client.dispatch(Intent::ConfirmEmail {
        code: Secret::new(platform.servers().code_for(OTHER)),
        password: Secret::new(PASSWORD),
    });
    watch
        .until("set", |w| email_of(w) == Some(Some(OTHER)))
        .await;
    assert_eq!(refused(&watch), Some(false));

    platform.servers().refuse_account_reads = 0;
    refuse();
    watch.until("refused", |w| refused(w) == Some(true)).await;
    platform.servers().refuse_account_reads = u32::MAX;
    client.dispatch(Intent::RemoveEmail {
        password: Secret::new(PASSWORD),
    });
    watch.until("removed", |w| email_of(w) == Some(None)).await;
    assert_eq!(refused(&watch), Some(false));
}

/// Waking the cloud home provisions its host with the `lexe-bot` service.
#[tokio::test(start_paused = true)]
async fn wakes_and_provisions_the_cloud_home() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();

    watch.until("the cloud home", shows(home)).await;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());
    watch
        .until("verifying", |w| {
            state(w)
                == Some(HomeState::Waking {
                    step: WakeStep::Verifying,
                })
        })
        .await;
    watch
        .until("starting", |w| {
            state(w)
                == Some(HomeState::Waking {
                    step: WakeStep::Starting,
                })
        })
        .await;

    // Its `lexebot` never comes up, and the relay says so: the client tries
    // again while the home has time to start, then shows that it failed,
    // and waits for a wake.
    let failed = |w: &Watch| match state(w) {
        Some(HomeState::Failed { error }) =>
            error.message == "The home started but did not connect",
        _ => false,
    };
    watch.until("failed", failed).await;
    let relayed = platform.servers().relayed[&home];
    assert!(relayed > 1, "{relayed}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(platform.servers().relayed[&home], relayed);
    client.dispatch(Intent::Focus { chat: None });
    poll_until("second wake", async || platform.servers().wakes == 2).await;
    assert_eq!(platform.servers().wakes, 2);

    let servers = platform.servers();
    let [provisioned] = servers.provisioned.as_slice() else {
        panic!("Not provisioned once");
    };
    let keys = client.inner().read(|state| {
        let crate::client::Session::Ready(account) = &state.session else {
            panic!("Not ready");
        };
        (
            account.keys.root.derive_user_pk(),
            *account.keys.account.public_key(),
        )
    });
    let host = servers.host.as_ref().unwrap();
    assert_eq!(provisioned.owner, keys.0);
    assert_eq!(provisioned.container_id, host.tenant);
    assert_eq!(provisioned.instance_id, host.instance);
    assert_eq!(provisioned.data_disk_id, host.data_disk);
    assert!(!provisioned.expect_existing);
    let service = serde_json::to_value(&provisioned.service).unwrap();
    assert_eq!(service["name"], "lexe-bot");
    assert_eq!(
        service["config"],
        json!({
            "config_version": HomeConfig::VERSION,
            "backend_url": "http://bot.test",
            "home": home,
            "account": number,
            "account_pk": keys.1,
            "connect_url": "http://bot.test/v1/fake/connect",
        })
    );
}

/// A wake that the host refuses for want of a free slot says so, and stays
/// so while the server lists the home asleep, until a wake; one refused
/// with another 503 that isn't tried again says only what is true of all
/// of them.
#[tokio::test(start_paused = true)]
async fn shows_why_a_wake_failed() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());

    let failed = |start: &'static str| {
        move |w: &Watch| match state(w) {
            Some(HomeState::Failed { error }) =>
                error.message.starts_with(start),
            _ => false,
        }
    };
    let wake = || Intent::Wake {
        home: home.to_string(),
    };

    let no_slot = ErrorResponse {
        code: HostdErrorKind::NoFreeSlot.code(),
        msg: "No free slot".to_owned(),
        data: None,
    };
    platform.servers().refuse_provision = Some((503, no_slot));
    client.dispatch(wake());
    let no_room = failed("No server has room");
    watch.until("no room", no_room).await;
    // Past a few of the homes' polls.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let asleep = watch.until("asleep", |w| state(w) == Some(HomeState::Asleep));
    let asleep = tokio::time::timeout(Duration::from_millis(100), asleep);
    assert!(asleep.await.is_err());
    assert!(no_room(&watch));

    let unreachable = ErrorResponse::new(BotErrorKind::Connect, "unreachable");
    platform.servers().refuse_provision = Some((503, unreachable));
    client.dispatch(wake());
    watch
        .until(
            "can't start",
            failed("lexe.cloud is full or can't be reached"),
        )
        .await;
}

/// lexe.cloud numbers its errors from 100 as lexe.bot does, with other
/// meanings, so a wake it refuses shows its own words: its `AccountFrozen`
/// (105) is no bad login, nor its `NoKeyHost` (113) lexe.bot's sign-up
/// under way. A code that a later lexe.cloud adds shows its words too.
#[tokio::test(start_paused = true)]
async fn reads_lexe_clouds_codes_as_its_own() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let failed = |error: ErrorView| {
        move |w: &Watch| match w.homes.first().map(|h| &h.state) {
            Some(HomeState::Failed { error: shown }) => *shown == error,
            _ => false,
        }
    };

    for (status, code, msg) in [
        (403, 105, "This account is frozen"),
        (409, 199, "A refusal this version doesn't know"),
    ] {
        let refusal = ErrorResponse {
            code,
            msg: msg.to_owned(),
            data: None,
        };
        platform.servers().refuse_provision = Some((status, refusal));
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        let words = ErrorView::new(ErrorKind::Other, msg);
        watch.until(msg, failed(words)).await;
    }

    let no_key_host = ErrorResponse {
        code: 113,
        msg: "No key host is ready".to_owned(),
        data: None,
    };
    platform.servers().refuse_provision = Some((503, no_key_host));
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let cant_start = |w: &Watch| match w.homes.first().map(|h| &h.state) {
        Some(HomeState::Failed { error }) => error
            .message
            .starts_with("lexe.cloud is full or can't be reached"),
        _ => false,
    };
    watch.until("can't start", cant_start).await;
}

/// A panic in a task of the client's fails the session, saying why, rather
/// than leave it waiting for ever.
#[tokio::test(start_paused = true)]
async fn fails_the_session_on_a_panic() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    platform.servers().panic_on_signup = true;
    client.dispatch(Intent::SignUp {
        password: Secret::new(PASSWORD),
        email: None,
        invite: None,
    });
    watch
        .until("failed", |w| match &w.session {
            Some(SessionView::Failed { error, .. }) =>
                error.message.contains("there is no reactor running"),
            _ => false,
        })
        .await;
}

/// The first answer about the homes after a sign-in on a new device, which
/// comes before the log does, opens the session of a cloud home it lists as
/// connected once the log has it, with no second read; likewise after an
/// unlock, whose replica already names the home.
#[tokio::test(start_paused = true)]
async fn acts_on_the_first_answer_about_the_homes() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("the cloud home", shows(home)).await;
    let writer = Writer::of(&client);
    platform.servers().lexebots.insert(
        home,
        FakeLexebot {
            psk: writer.agent.derive_session_psk(&home),
            config: HomeSessionConfig {
                home,
                account_pk: *writer.account_key.public_key(),
                paired: None,
            },
            code: None,
            received: Arc::new(Mutex::new(Vec::new())),
            sends: Arc::default(),
            greeting: FakeLexebot::greeting(),
            answer: None,
        },
    );
    drop(watch);
    drop(client);

    // The homes are answered once while the log waits; then the log, but
    // no other read of the homes.
    let first_answer = async |platform: &TestPlatform| {
        poll_until("homes read", async || platform.servers().homes_reads > 0)
            .await;
        let mut servers = platform.servers();
        assert_eq!(servers.homes_reads, 1);
        servers.hold_homes = true;
        servers.hold_log_reads = false;
    };
    let online = |w: &Watch| {
        let found = w.homes.iter().find(|h| h.id == home.to_string());
        matches!(found.map(|h| &h.state), Some(HomeState::Online { .. }))
    };
    let other = Arc::new(TestPlatform {
        native: NativePlatform::new(Handle::current()),
        servers: platform.servers.clone(),
        full: AtomicBool::new(false),
        leases: Arc::default(),
        clearing: Clearing::default(),
        tabs: OtherTabs::default(),
        written: Mutex::default(),
        late_appends: Mutex::default(),
        held_load: Mutex::default(),
        own_hold: Arc::default(),
        seed_kept: SeedKept::Always,
    });
    {
        let mut servers = other.servers();
        servers.hold_log_reads = true;
        servers.homes_reads = 0;
    }
    let client = Client::new(config(), other.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    client.dispatch(Intent::SignIn {
        name: number.to_string(),
        password: Secret::new(PASSWORD),
    });
    first_answer(&other).await;
    let first = tokio::time::timeout(
        Duration::from_secs(5),
        watch.until("online", online),
    );
    assert!(first.await.is_ok(), "Not online on the first answer");

    // An unlock reads the replica, which names the home already.
    other.servers().hold_homes = false;
    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { .. })) && !online(w)
        })
        .await;
    {
        let mut servers = other.servers();
        servers.hold_log_reads = true;
        servers.homes_reads = 0;
    }
    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    first_answer(&other).await;
    let first = tokio::time::timeout(
        Duration::from_secs(5),
        watch.until("online again", online),
    );
    assert!(first.await.is_ok(), "Not online on the first answer");
    other.servers().hold_homes = false;
}

/// A cloud home this client woke shows that it starts, never that it
/// sleeps, while the relay says its `lexebot` isn't up yet, and its session
/// opens soon after `lexebot` connects.
#[tokio::test(start_paused = true)]
async fn waits_for_a_woken_home_to_start() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());
    let asleep = std::cell::Cell::new(false);
    let saw = |w: &Watch, done: bool| {
        asleep.set(asleep.get() || state(w) == Some(HomeState::Asleep));
        done
    };

    // Asleep until the wake, then never again.
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let waking = |w: &Watch| matches!(state(w), Some(HomeState::Waking { .. }));
    watch.until("waking", waking).await;
    let starting = Some(HomeState::Waking {
        step: WakeStep::Starting,
    });
    watch
        .until("starting", |w| saw(w, state(w) == starting))
        .await;

    // The relay refuses while `lexebot` starts, then it connects.
    tokio::time::sleep(Duration::from_millis(700)).await;
    let writer = Writer::of(&client);
    platform.servers().lexebots.insert(
        home,
        FakeLexebot {
            psk: writer.agent.derive_session_psk(&home),
            config: HomeSessionConfig {
                home,
                account_pk: *writer.account_key.public_key(),
                paired: None,
            },
            code: None,
            received: Arc::new(Mutex::new(Vec::new())),
            sends: Arc::default(),
            greeting: FakeLexebot::greeting(),
            answer: None,
        },
    );
    let connected = tokio::time::Instant::now();
    let online = |w: &Watch| matches!(state(w), Some(HomeState::Online { .. }));
    watch.until("online", |w| saw(w, online(w))).await;
    assert!(connected.elapsed() < Duration::from_secs(1));
    assert!(!asleep.get());
    assert!(platform.servers().relayed[&home] > 1);
}

/// Sessions with homes that are up, and pairing with a machine home.
#[tokio::test(start_paused = true)]
async fn opens_sessions_and_pairs() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let cloud = cloud_home(&platform).await;
    let machine = HomeId::from_rng(&mut SysRng::new());
    let home = Home {
        home: machine,
        home_kind: HomeKind::Machine.into(),
        name: "Laptop".to_owned(),
        pk: *HomeKey::from_rng(&mut SysRng::new()).public_key(),
        retired: false,
        rest: Map::new(),
    };
    let writer = Writer::of(&client);
    writer.write(&mut platform.servers(), Writer::device(), Body::Home(home));
    watch.until("the cloud home", shows(cloud)).await;
    watch.until("the machine", shows(machine)).await;

    // Both homes' `lexebot`s are connected; the machine pairs.
    let (agent, account_pk) = client.inner().read(|state| {
        let crate::client::Session::Ready(account) = &state.session else {
            panic!("Not ready");
        };
        let agent = lexe_bot_core::keys::AgentSecret::new(
            secrecy::Secret::new(*account.keys.agent.expose_secret()),
        );
        (agent, *account.keys.account.public_key())
    });
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let code = PairingCode::from_rng(&mut SysRng::new(), now);
    let shown = code.display();
    let received = Arc::new(Mutex::new(Vec::new()));
    {
        let mut servers = platform.servers();
        servers.homes.insert(
            machine,
            PutHomeRequest {
                kind: HomeKind::Machine,
                name: "Laptop".to_owned(),
                new: false,
                pk: None,
            },
        );
        for (home, paired, code) in
            [(cloud, None, None), (machine, Some(Vec::new()), Some(code))]
        {
            servers.lexebots.insert(
                home,
                FakeLexebot {
                    psk: agent.derive_session_psk(&home),
                    config: HomeSessionConfig {
                        home,
                        account_pk,
                        paired,
                    },
                    code,
                    received: received.clone(),
                    sends: Arc::default(),
                    greeting: FakeLexebot::greeting(),
                    answer: None,
                },
            );
        }
    }
    let state_of = |home: HomeId| {
        move |w: &Watch| {
            let found = w.homes.iter().find(|h| h.id == home.to_string());
            found.map(|h| h.state.clone())
        }
    };
    let online = Some(HomeState::Online {
        computer: ComputerView::Ready,
    });
    let needs_code = |error: bool| {
        move |w: &Watch| match state_of(machine)(w) {
            Some(HomeState::Unpaired {
                pairing: PairingState::NeedsCode { error: e },
            }) => e.is_some() == error,
            _ => false,
        }
    };
    watch
        .until("the cloud online", |w| state_of(cloud)(w) == online)
        .await;
    watch.until("the machine unpaired", needs_code(false)).await;

    client.dispatch(Intent::Pair {
        home: machine.to_string(),
        code: Secret::new("1234"),
    });
    watch.until("a malformed code", needs_code(true)).await;
    let wrong = if shown == "0000 0000" {
        "1111 1111"
    } else {
        "0000 0000"
    };
    client.dispatch(Intent::Pair {
        home: machine.to_string(),
        code: Secret::new(wrong),
    });
    let checking = Some(HomeState::Unpaired {
        pairing: PairingState::Checking,
    });
    watch
        .until("checking", |w| state_of(machine)(w) == checking)
        .await;
    watch.until("a wrong code", needs_code(true)).await;
    let Some(HomeState::Unpaired {
        pairing: PairingState::NeedsCode { error: Some(error) },
    }) = state_of(machine)(&watch)
    else {
        unreachable!("Needs a code");
    };
    let again = "That code is wrong or has expired. Run lexebot pair again \
                 for a new code.";
    assert_eq!(error.message, again);
    let pair = Intent::Pair {
        home: machine.to_string(),
        code: Secret::new(shown.as_str()),
    };
    assert!(!format!("{pair:?}").contains(&shown));
    client.dispatch(pair);
    watch
        .until("paired", |w| state_of(machine)(w) == online)
        .await;

    // A focus reaches the selected home's session.
    client.dispatch(Intent::Focus { chat: None });
    poll_until("focus", async || !received.lock().unwrap().is_empty()).await;
    assert_eq!(*received.lock().unwrap(), [ToHome::Focus { chat: None }]);
}

/// A chat's whole life across two devices, against a home that answers in
/// the log: each device's message shows at once, then as the home wrote
/// it, on both.
#[tokio::test(start_paused = true)]
async fn syncs_a_chat_across_devices() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    let writer = Writer::of(&client);
    watch.until("the cloud home", shows(home)).await;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;

    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    watch
        .until("the send", |w| {
            let pending = w.blocks.iter().map(|b| &b.content);
            pending.eq([&BlockContent::PendingSend {
                text: "Hi".to_owned(),
                shown: vec![MdBlock::Paragraph {
                    inlines: vec![Inline::Text {
                        text: "Hi".to_owned(),
                    }],
                }],
                attachments: Vec::new(),
                continues: false,
            }])
        })
        .await;
    log_holds(&platform, number, 2).await;
    writer.answer(&mut platform.servers(), home);
    watch
        .until("the reply", |w| {
            let titled = w.chats.first().is_some_and(|c| c.title == "Hi");
            titled && w.blocks.len() == 2
        })
        .await;
    assert_eq!(watch.messages(), [(true, "Hi".to_owned())]);

    // Another device reads the whole log, and its message reaches the first.
    let (other, mut other_watch) = sign_in_elsewhere(&platform, number).await;
    other_watch.until("the chat", |w| w.chats.len() == 1).await;
    let chat = other_watch.chats[0].id.clone();
    other.dispatch(Intent::OpenChat {
        chat: Some(chat.clone()),
    });
    other_watch
        .until("the blocks", |w| w.blocks.len() == 2)
        .await;
    assert_eq!(other_watch.messages(), [(false, "Hi".to_owned())]);
    other.dispatch(Intent::Send {
        chat: Some(chat),
        text: "From elsewhere".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    log_holds(&platform, number, 7).await;
    writer.answer(&mut platform.servers(), home);
    let both = [
        (true, "Hi".to_owned()),
        (false, "From elsewhere".to_owned()),
    ];
    watch.until("the other's", |w| w.messages() == both).await;
    let model = writer.read(&platform.servers());
    assert_eq!(model.rejected(), []);
    assert_eq!(model.dropped().count, 0);
}

/// A server whose log goes back on what this device read is refused for
/// good, and the replica keeps all it had.
#[tokio::test(start_paused = true)]
async fn refuses_a_log_that_shrinks() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let number = *platform.servers().accounts.keys().next().unwrap();

    {
        let mut servers = platform.servers();
        servers.logs.get_mut(&number).unwrap().pop();
        servers.live.clear();
    }
    let refused =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Refused { .. }));
    watch.until("refused", refused).await;
    let last = platform.native.last_log().await.unwrap();
    assert_eq!(last.map(|entry| entry.seq), Some(1));
    assert_eq!(watch.homes.len(), 1);
}

/// A server that reorders this device's records is refused, and stays so
/// across a restart, even once it sends nothing amiss: the replica keeps
/// none of what made it refuse, and nothing more is sent.
#[tokio::test(start_paused = true)]
async fn stays_refused_across_a_restart() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("the cloud home", shows(home)).await;
    log_holds(&platform, number, 1).await;

    // Both written while the server takes no appends, then sent as one.
    platform.servers().refuse_appends = true;
    for text in ["One", "Two"] {
        client.dispatch(Intent::Send {
            chat: None,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
    }
    let offline =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Offline { .. }));
    watch.until("offline", offline).await;
    {
        let mut servers = platform.servers();
        servers.refuse_appends = false;
        servers.reverse_appends = true;
    }
    let refused =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Refused { .. }));
    watch.until("refused", refused).await;
    let last = platform.native.last_log().await.unwrap();
    assert_eq!(last.map(|entry| entry.seq), Some(1));
    drop(watch);
    drop(client);

    {
        let mut servers = platform.servers();
        servers.logs.get_mut(&number).unwrap().truncate(1);
        servers.live.clear();
        servers.reverse_appends = false;
    }
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("refused again", refused).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(platform.servers().logs[&number].len(), 1);
}

/// A client reads the log on from what its model read of the replica, so
/// that it skips none of the entries that a dropped client's task appended
/// to the replica in between.
#[tokio::test(start_paused = true)]
async fn reads_on_from_what_the_model_read() {
    let (client, platform, watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let number = *platform.servers().accounts.keys().next().unwrap();
    let writer = Writer::of(&client);
    let logged = platform.servers().logs[&number].len() as u64;
    poll_until("the replica", async || {
        let last = platform.native.last_log().await.unwrap();
        last.is_some_and(|last| last.seq == logged)
    })
    .await;
    drop(watch);
    drop(client);

    // A chat, answered, that the server took after the replica was read.
    let chat = ChatId::from_rng(&mut SysRng::new());
    let request = Request::NewChat {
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
    let body = Body::Request {
        home,
        chat: None,
        request,
        run: None,
        trial: None,
    };
    let late = {
        let mut servers = platform.servers();
        servers.live.clear();
        writer.write(&mut servers, Writer::device(), body);
        writer.answer(&mut servers, home);
        let late = servers.logs[&number][logged as usize..].iter();
        late.map(|entry| Kept {
            seq: entry.seq,
            at: entry.at,
            data: KeptData::Signed(entry.data.0.clone()),
        })
        .collect::<Vec<_>>()
    };
    *platform.late_appends.lock().unwrap() = late;

    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let id = chat.to_string();
    watch
        .until("the chat", |w| w.chats.iter().any(|c| c.id == id))
        .await;
}

/// A refusal that a later build kept, of a kind this one doesn't know,
/// loads as `other`: the log stays refused, and nothing stops.
#[tokio::test(start_paused = true)]
async fn reads_a_refusal_a_later_build_kept() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    drop(client);

    let refused = json!({ "kind": "a_later_kind", "message": "Refused" });
    let refused = serde_json::to_vec(&refused).unwrap();
    let native = &platform.native;
    native.store("refused".into(), Some(refused)).await.unwrap();
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let error = ErrorView::new(ErrorKind::Other, "Refused");
    let refused = SyncState::Refused { error };
    watch.until("refused", |w| w.sync() == Some(&refused)).await;
}

/// A kept error is written as an error view is, and reads back the same,
/// but for a kind this build doesn't know, which reads as `other`.
#[test]
fn keeps_an_error_apart_from_its_view() {
    let error = ErrorView::new(ErrorKind::NoCredit, "Out of credit");
    let kept = serde_json::to_value(KeptError::of(&error)).unwrap();
    assert_eq!(kept, serde_json::to_value(&error).unwrap());
    let kept = serde_json::from_value::<KeptError>(kept).unwrap();
    assert_eq!(kept.view(), error);

    let later = json!({ "kind": "a_later_kind", "message": "Later" });
    let later = serde_json::from_value::<KeptError>(later).unwrap();
    assert_eq!(later.view(), ErrorView::new(ErrorKind::Other, "Later"));
}

/// A wait to connect again lasts a random time from half its backoff to
/// all of it.
#[test]
fn reconnects_wait_at_random() {
    let backoff = Duration::from_secs(8);
    let waits = (0..200)
        .map(|_| Ctx::jittered(backoff))
        .collect::<BTreeSet<_>>();
    assert!(waits.iter().all(|w| backoff / 2 <= *w && *w <= backoff));
    assert!(waits.len() > 1, "{waits:?}");
}

/// Every sample log of the core's reads, through this client's sync, to
/// the summary beside it, and again from the replica, which kept only the
/// hashes of the records that were dropped or not counted.
#[tokio::test(start_paused = true)]
async fn reads_the_sample_logs() {
    for sample in Sample::all() {
        let (client, platform) = client();
        let mut watch = Watch::new(&client);
        watch.until("start", Watch::started).await;
        let number = AccountNumber::from_rng(&mut SysRng::new());
        let code = RecoveryCode::from_rng(&mut SysRng::new());
        {
            let mut servers = platform.servers();
            let rng = &mut SysRng::new();
            let account = FakeAccount {
                pk: sample.account_pk(),
                kdf: KdfParams::from_rng(rng),
                auth_hash: [0; 32],
                sealed_seed: SealedSeed(Vec::new()),
                recovery: Some(RecoveryPair::new(
                    rng,
                    &code,
                    &sample.bot_seed(),
                )),
                email: None,
                email_refused: false,
                sign_in_generation: 0,
            };
            servers.accounts.insert(number, account);
            let entries = sample.entries.iter();
            let sealed = entries.map(|(_, data)| SealedRecord(data.clone()));
            servers.push(number, sealed.collect(), 0);
            // What this device would write stays in its outbox.
            servers.refuse_appends = true;
        }
        let code = code.to_text();
        client.dispatch(Intent::Recover {
            code: Secret::new(code.expose_secret().clone()),
            password: Secret::new(PASSWORD),
        });
        watch.until("ready", Watch::ready).await;
        let name = &sample.name;
        let read = sample_summary(&client, &sample).await;
        assert_eq!(read, sample.summary, "{name}");

        drop(watch);
        drop(client);
        let client = Client::new(config(), platform.clone()).unwrap();
        let mut watch = Watch::new(&client);
        watch.until("ready again", Watch::ready).await;
        let read = sample_summary(&client, &sample).await;
        assert_eq!(read, sample.reread_summary(true), "{name}");
    }
}

/// The summary of `client`'s model of `sample`, once it has read it all.
async fn sample_summary(client: &Client, sample: &Sample) -> Value {
    let last = sample.entries.len() as u64;
    let mut summary = None;
    poll_until("the whole log", async || {
        summary = client.inner().read(|state| {
            let model = &state.session.account()?.state.model;
            (model.seq() == last).then(|| sample.summarize(model))
        });
        summary.is_some()
    })
    .await;
    summary.unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_selection_survives_restart_without_becoming_set_model() {
    let (client, platform, mut watch) = signed_up().await;
    let home = cloud_home(&platform).await;
    let chat = a_chat(&client, &platform, &mut watch, home).await;
    let writer = Writer::of(&client);
    let request = Request::SelectModel {
        intent: Some(ModelSelection {
            target: ModelTarget::Tee(ModelId::from("b")),
            selection: RecordRef {
                writer: home.into(),
                n: 0,
            },
            history: None,
            privacy: None,
        }),
    };
    platform.servers().refuse_appends = true;
    let (record, sealed) = client
        .inner()
        .update_account(|a| {
            let body = Body::Request {
                home,
                chat: Some(chat),
                request: request.clone(),
                run: None,
                trial: None,
            };
            let record = a.state.write(0, body, &a.keys).unwrap();
            let pending = a
                .state
                .unanswered()
                .find(|p| p.re == record.as_ref())
                .unwrap();
            assert_eq!(pending.seq, None);
            assert_eq!(pending.request, &request);
            (record, a.state.outbox.last().unwrap().sealed.clone())
        })
        .unwrap();
    let re = record.as_ref();
    client.inner().run(vec![Effect::Append(vec![record])]);
    watch
        .until("offline", |w| {
            matches!(w.sync(), Some(SyncState::Offline { .. }))
        })
        .await;
    drop(client);

    platform.servers().refuse_appends = false;
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready", Watch::ready).await;
    poll_until("confirmed selection", async || {
        client.inner().read(|state| {
            state.session.account().is_some_and(|a| {
                a.state.unanswered().any(|p| {
                    p.re == re
                        && p.seq.is_some()
                        && p.chat == Some(chat)
                        && p.request == &request
                })
            })
        })
    })
    .await;
    let servers = platform.servers();
    let log = &servers.logs[&writer.account];
    assert_eq!(log.iter().filter(|entry| entry.data.0 == sealed).count(), 1);
}

/// What this device wrote while the server took no appends survives a
/// restart, and is appended once it does.
#[tokio::test(start_paused = true)]
async fn keeps_the_outbox_across_a_restart() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("the cloud home", shows(home)).await;

    platform.servers().refuse_appends = true;
    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let offline =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Offline { .. }));
    watch.until("offline", offline).await;
    drop(client);

    platform.servers().refuse_appends = false;
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready", Watch::ready).await;
    watch.until("the chat", |w| w.chats.len() == 1).await;
    log_holds(&platform, number, 2).await;
    let writer = Writer::of(&client);
    let model = writer.read(&platform.servers());
    let [pending] = model.pending(&home).collect::<Vec<_>>()[..] else {
        panic!("Not one request");
    };
    assert!(
        matches!(&pending.request, Request::NewChat { text, .. } if text == "Hi")
    );
}

/// An old build that meets a replica a newer build stamped drops it and
/// reads the log again from the start. What the device hadn't sent is kept
/// and appended once, and its records the log had are taken as checked.
#[tokio::test(start_paused = true)]
async fn rebuilds_a_replica_a_newer_build_stamped() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("the cloud home", shows(home)).await;
    let send = |text: &str| {
        client.dispatch(Intent::Send {
            chat: None,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        })
    };
    send("Sent");
    log_holds(&platform, number, 2).await;
    platform.servers().refuse_appends = true;
    send("Unsent");
    let offline =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Offline { .. }));
    watch.until("offline", offline).await;
    drop(client);

    rebuilds(&platform).await;
    let reads_before = platform.servers().urls.len();
    platform.servers().refuse_appends = false;
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready", Watch::ready).await;
    log_holds(&platform, number, 3).await;
    let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
    watch.until("live", live).await;

    let urls = platform.servers().urls[reads_before..].to_vec();
    let read = "/log/read?after=0&limit=1000";
    assert!(urls.iter().any(|url| url.ends_with(read)), "{urls:?}");
    let model = Writer::of(&client).read(&platform.servers());
    let requests = model.pending(&home).map(|pending| &pending.request);
    let texts = requests.filter_map(|request| match request {
        Request::NewChat { text, .. } => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(texts.collect::<Vec<_>>(), ["Sent", "Unsent"]);
    assert_eq!(model.rejected(), []);
    // The server holds the record before this device takes it from the log.
    poll_until("replica rebuilt", async || {
        let last = platform.native.last_log().await.unwrap();
        last.is_some_and(|last| last.seq == 3)
    })
    .await;
    let stamp = platform.native.load("replica".into()).await.unwrap();
    let stamp = serde_json::from_slice::<Value>(&stamp.unwrap()).unwrap();
    assert_eq!(stamp["version"], REPLICA_VERSION);
    assert_eq!(stamp["mark"]["seq"], 2);
}

/// A rebuilt replica holds the server to the old one's last entry: a log
/// that went back on it meanwhile is refused, as it would have been.
#[tokio::test(start_paused = true)]
async fn holds_a_rebuild_to_the_old_replicas_end() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("the cloud home", shows(home)).await;
    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    // The replica takes the send once the live log echoes it, after the
    // server has it.
    poll_until("the replica", async || {
        let last = platform.native.last_log().await.unwrap();
        last.is_some_and(|last| last.seq == 2)
    })
    .await;
    drop(client);

    rebuilds(&platform).await;
    {
        let mut servers = platform.servers();
        servers.logs.get_mut(&number).unwrap().pop();
        servers.live.clear();
    }
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let refused = |w: &Watch| match w.sync() {
        Some(SyncState::Refused { error }) =>
            error.message.contains("an older copy of your chats"),
        _ => false,
    };
    watch.until("refused", refused).await;
}

/// A rebuilt replica holds the server to the entries before the old one's
/// last too: a log that changed one of them meanwhile is refused, in the
/// words a log that changed the last one gets.
#[tokio::test(start_paused = true)]
async fn a_rebuild_refuses_a_changed_prefix() {
    let mut refusals = Vec::new();
    // The old replica's last entry, then one before it.
    for changed in [2, 1] {
        let (client, platform, watch) = signed_up().await;
        let writer = Writer::of(&client);
        for _ in 0..2 {
            let chat = ChatId::from_rng(&mut SysRng::new());
            let body = Body::Delete { chat };
            writer.write(&mut platform.servers(), Writer::device(), body);
        }
        poll_until("the replica", async || {
            let last = platform.native.last_log().await.unwrap();
            last.is_some_and(|last| last.seq == 3)
        })
        .await;
        drop((client, watch));

        rebuilds(&platform).await;
        {
            let mut servers = platform.servers();
            let log = servers.logs.get_mut(&writer.account).unwrap();
            log[changed].data.0[40] ^= 1;
            servers.live.clear();
        }
        let client = Client::new(config(), platform.clone()).unwrap();
        let mut watch = Watch::new(&client);
        let refused =
            |w: &Watch| matches!(w.sync(), Some(SyncState::Refused { .. }));
        watch.until("refused", refused).await;
        let Some(SyncState::Refused { error }) = watch.sync() else {
            unreachable!()
        };
        refusals.push(error.message.clone());
    }
    let different = "a different copy of your chats";
    assert!(refusals[0].contains(different), "{refusals:?}");
    assert_eq!(refusals[0], refusals[1]);
}

/// Has the next client on `device` rebuild its replica, as a build of
/// another [`REPLICA_VERSION`] would.
async fn rebuilds(device: &TestPlatform) {
    let stamp = json!({ "version": REPLICA_VERSION + 1, "mark": null });
    let stamp = serde_json::to_vec(&stamp).unwrap();
    device
        .native
        .store("replica".into(), Some(stamp))
        .await
        .unwrap();
}

/// A client dropped while it unlocks keeps nothing after: the replica it
/// was to rebuild, which the next client reads, stays as it was.
#[tokio::test(start_paused = true)]
async fn a_dropped_unlock_keeps_nothing() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    poll_until("the replica", async || {
        platform.native.last_log().await.unwrap().is_some()
    })
    .await;
    drop(watch);
    drop(client);

    // A stamp of another version has the unlock rebuild the replica, once
    // the held load of the stamp is answered.
    let stamp = json!({ "version": REPLICA_VERSION + 1, "mark": null });
    let stamp = serde_json::to_vec(&stamp).unwrap();
    let native = &platform.native;
    native
        .store("replica".into(), Some(stamp.clone()))
        .await
        .unwrap();
    let last = native.last_log().await.unwrap();
    let (asked, release) = platform.hold_load("replica");
    let client = Client::new(config(), platform.clone()).unwrap();
    let asked = tokio::time::timeout(WAIT, asked).await;
    asked.expect("No unlock").unwrap();
    drop(client);
    release.send(()).unwrap();

    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(native.load("replica".into()).await.unwrap(), Some(stamp));
    assert_eq!(native.last_log().await.unwrap(), last);
}

/// An account kept that doesn't read, as a later build may write it, fails
/// the client, which offers a reset; `reset_device` then forgets all that
/// the device kept and signs out. Before that, a reset leaves the account.
#[tokio::test(start_paused = true)]
async fn resets_a_device_it_cant_read() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    // The lock runs after the reset, and finds no account if that ran.
    client.dispatch(Intent::ResetDevice);
    client.dispatch(Intent::Lock);
    watch.until("locked", locked).await;
    drop(client);

    // The lock deleted the seed, so one is put back for the reset to forget.
    let account = b"{\"a later\":\"layout\"}".to_vec();
    let seed = vec![7; 32];
    let native = &platform.native;
    native.store("account".into(), Some(account)).await.unwrap();
    native
        .store_secret("seed".into(), Some(seed))
        .await
        .unwrap();
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("unreadable", unreadable).await;

    client.dispatch(Intent::ResetDevice);
    watch.until("signed out", signed_out(true)).await;
    assert_eq!(platform.native.last_log().await.unwrap(), None);
    for key in ["account", "replica", "outbox"] {
        assert_eq!(platform.native.load(key.into()).await.unwrap(), None);
    }
    let seed = platform.native.load_secret("seed".into()).await.unwrap();
    assert_eq!(seed, None);
}

/// A store that a newer build laid out fails the client as unreadable, and
/// never crashes it; a reset lays it out anew, and signs out.
#[tokio::test(start_paused = true)]
async fn resets_a_store_a_newer_build_laid_out() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lexe-bot.sqlite");
    let newer = rusqlite::Connection::open(path).unwrap();
    newer.pragma_update(None, "user_version", 99).unwrap();
    let native = NativePlatform::open(Handle::current(), dir.path(), None);
    let platform = Arc::new(TestPlatform {
        native: native.unwrap(),
        servers: Arc::default(),
        full: AtomicBool::new(false),
        leases: Arc::default(),
        clearing: Clearing::default(),
        tabs: OtherTabs::default(),
        written: Mutex::default(),
        late_appends: Mutex::default(),
        held_load: Mutex::default(),
        own_hold: Arc::default(),
        seed_kept: SeedKept::Always,
    });
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("unreadable", unreadable).await;

    client.dispatch(Intent::ResetDevice);
    watch.until("signed out", signed_out(true)).await;
    let device = platform.native.load_secret("device".into()).await.unwrap();
    assert!(device.is_some());
}

/// A reset sent while the device's load waits on an old tab does nothing:
/// the load then opens the account it kept, which stays.
#[tokio::test(start_paused = true)]
async fn ignores_a_reset_while_it_loads() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    drop(client);

    platform.tabs.blocking.store(true, Ordering::SeqCst);
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let blocked = |w: &Watch| {
        matches!(
            w.session,
            Some(SessionView::Failed {
                unreadable: false,
                ..
            })
        )
    };
    watch.until("blocked", blocked).await;
    client.dispatch(Intent::ResetDevice);
    tokio::time::sleep(Duration::from_millis(50)).await;
    platform.tabs.blocking.store(false, Ordering::SeqCst);
    watch.until("the cloud home", shows(home)).await;

    // The lock runs after the reset, and finds no account if that ran.
    client.dispatch(Intent::Lock);
    watch.until("locked", locked).await;
    let account = platform.native.load("account".into()).await.unwrap();
    assert!(account.is_some());
}

/// A signed-out device takes no reset, and keeps its identity.
#[tokio::test(start_paused = true)]
async fn ignores_a_reset_when_signed_out() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("signed out", signed_out(true)).await;
    let device = || platform.native.load_secret("device".into());
    let before = device().await.unwrap();
    assert!(before.is_some());

    // A reset would give the device a new identity.
    client.dispatch(Intent::ResetDevice);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(device().await.unwrap(), before);
}

fn locked(w: &Watch) -> bool {
    matches!(w.session, Some(SessionView::Locked { .. }))
}

/// Failed, as what the device keeps can't be read, with a reset offered.
fn unreadable(w: &Watch) -> bool {
    matches!(
        w.session,
        Some(SessionView::Failed {
            unreadable: true,
            ..
        })
    )
}

/// A newer build that opens storage while an old one holds it open fails,
/// saying so, and opens by itself once the old one lets go.
#[tokio::test(start_paused = true)]
async fn waits_for_an_old_tab_to_let_go_of_storage() {
    let (client, platform) = client();
    platform.tabs.blocking.store(true, Ordering::SeqCst);
    let mut watch = Watch::new(&client);
    let message = "lexe.bot is open in another tab that must be reloaded first";
    watch
        .until("blocked", |w| match &w.session {
            Some(SessionView::Failed { error, unreadable }) =>
                error.message == message && !unreadable,
            _ => false,
        })
        .await;

    platform.tabs.blocking.store(false, Ordering::SeqCst);
    watch.until("signed out", signed_out(true)).await;
}

/// An old build stops once a newer one opens storage in another tab, and
/// asks for a reload; until then, it does nothing.
#[tokio::test(start_paused = true)]
async fn stops_once_a_newer_tab_opens_storage() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;

    platform.tabs.open_newer();
    let message =
        "A newer lexe.bot is open in another tab, so reload this page";
    watch
        .until("newer layout", |w| match &w.session {
            Some(SessionView::Failed { error, unreadable }) =>
                error.message == message && !unreadable,
            _ => false,
        })
        .await;
    client.dispatch(Intent::Lock);
    tokio::time::sleep(Duration::from_millis(100)).await;
    watch.apply_sent();
    assert!(matches!(watch.session, Some(SessionView::Failed { .. })));
}

/// A phone restored from a backup has the database and the seed, but not
/// the device's own secret, which stays on the old phone: it opens unlocked,
/// as another device, with nothing the old one hadn't sent.
#[tokio::test(start_paused = true)]
async fn a_restored_phone_is_another_device() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("the cloud home", shows(home)).await;
    let old = client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        account.state.device.writer
    });
    platform.servers().refuse_appends = true;
    client.dispatch(Intent::Send {
        chat: None,
        text: "Unsent".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let offline =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Offline { .. }));
    watch.until("offline", offline).await;
    drop(client);

    let device = DEVICE_SECRET.to_owned();
    platform.native.store_secret(device, None).await.unwrap();
    platform.servers().refuse_appends = false;
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready", Watch::ready).await;
    let new = client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        assert!(account.state.outbox.is_empty());
        account.state.device.writer
    });
    assert_ne!(new, old);
    let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
    watch.until("live", live).await;
    assert_eq!(platform.servers().logs[&number].len(), 1);
}

/// A kept account whose device's secrets are gone, as when a database is
/// restored without its keychain, opens on a new device: the records the
/// lost one hadn't sent are dropped, before anything reads them, and the
/// new device's are numbered as on a fresh install.
#[tokio::test(start_paused = true)]
async fn drops_what_a_lost_device_hadnt_sent() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let lost = client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        account.state.device.writer
    });

    // Two records the server never took, kept.
    platform.servers().refuse_appends = true;
    for text in ["Hi", "Again"] {
        client.dispatch(Intent::Send {
            chat: None,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
    }
    // The records the outbox's index names, if it is kept.
    let kept = async || {
        let index = platform.native.load("outbox".to_owned()).await.unwrap();
        let index = serde_json::from_slice::<Value>(&index?).unwrap();
        Some(serde_json::from_value::<Vec<u64>>(index["ns"].clone()).unwrap())
    };
    poll_until("two kept records", async || {
        kept().await.is_some_and(|ns| ns.len() == 2)
    })
    .await;
    let ns = kept().await.unwrap();
    assert_eq!(ns.len(), 2);
    drop(client);

    // The keychain lost: the device, and the seed with it.
    for secret in ["device", "seed"] {
        let secret = secret.to_owned();
        platform.native.store_secret(secret, None).await.unwrap();
    }
    platform.servers().refuse_appends = false;
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let locked =
        |w: &Watch| matches!(w.session, Some(SessionView::Locked { .. }));
    watch.until("locked", locked).await;
    assert_eq!(kept().await, None);
    for n in &ns {
        let record = platform.native.load(format!("outbox/{n}")).await;
        assert_eq!(record.unwrap(), None);
    }
    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    watch.until("unlocked", Watch::ready).await;
    let device = client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        assert!(account.state.outbox.is_empty());
        account.state.device.writer
    });
    assert_ne!(device, lost);

    watch.until("the cloud home", shows(home)).await;
    client.dispatch(Intent::Send {
        chat: None,
        text: "Fresh".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let sent = |model: &Model| model.next_n(&device) == 1;
    poll_until("fresh record", async || {
        sent(&Writer::of(&client).read(&platform.servers()))
    })
    .await;
    let model = Writer::of(&client).read(&platform.servers());
    assert!(sent(&model), "Not numbered from the start");
    let requests = model.pending(&home).map(|pending| &pending.request);
    let texts = requests.filter_map(|request| match request {
        Request::NewChat { text, .. } => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(texts.collect::<Vec<_>>(), ["Fresh"]);
}

/// A new device acts on the cloud home its sign-up made before the log has
/// it back, which shows the home only then: a message sent at once starts a
/// chat there, its request after the home's record in the log.
#[tokio::test(start_paused = true)]
async fn chats_before_its_home_syncs() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().hold_appends = true;
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let asked = || {
        client.inner().read(|state| {
            let account = state.session.account().expect("Unlocked");
            let mut outbox = account.state.outbox.iter();
            outbox.any(|mine| {
                matches!(
                    &mine.record.body,
                    Body::Request {
                        request: Request::NewChat { .. },
                        ..
                    }
                )
            })
        })
    };
    poll_until("the new chat", async || asked()).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    assert!(
        platform
            .servers()
            .logs
            .get(&number)
            .is_none_or(Vec::is_empty)
    );

    platform.servers().hold_appends = false;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    assert_eq!(watch.errors, []);
    let writer = Writer::of(&client);
    let texts = |s: &Servers| {
        let model = writer.read(s);
        let requests = model.pending(&home).map(|pending| &pending.request);
        let texts = requests.filter_map(|request| match request {
            Request::NewChat { text, .. } => Some(text.clone()),
            _ => None,
        });
        texts.collect::<Vec<_>>()
    };
    servers_hold(&platform, "the logged chat", |s| texts(s) == ["Hi"]).await;
    assert_eq!(writer.read(&platform.servers()).rejected(), []);
}

/// A chat this device asked for and then deleted, before its home answered,
/// goes from the list at once, though the log doesn't have the deletion
/// yet.
#[tokio::test(start_paused = true)]
async fn lists_no_chat_deleted_before_its_answer() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let asked = |s: &Servers| writer.read(s).pending(&home).count() == 1;
    servers_hold(&platform, "the logged request", asked).await;
    watch.until("the new chat", |w| w.chats.len() == 1).await;

    platform.servers().hold_appends = true;
    let chat = watch.chats[0].id.clone();
    client.dispatch(Intent::Delete { chat });
    watch.until("the chat gone", |w| w.chats.is_empty()).await;
    assert_eq!(watch.errors, []);
}

/// Focus wakes a new device's cloud home before the log has it back.
#[tokio::test(start_paused = true)]
async fn focus_wakes_a_home_before_it_syncs() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().hold_appends = true;
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::Focus { chat: None });
    servers_hold(&platform, "a wake", |s| s.wakes == 1).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    assert!(
        platform
            .servers()
            .logs
            .get(&number)
            .is_none_or(Vec::is_empty)
    );
}

/// Signing out ends the account's tasks before anything else happens: a
/// sync task of one account, waiting on an append, never seals or sends
/// what the next account writes.
#[tokio::test(start_paused = true)]
async fn an_accounts_tasks_end_with_it() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let first = *platform.servers().accounts.keys().next().unwrap();
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    log_holds(&platform, first, 1).await;

    platform.servers().hold_appends = true;
    client.dispatch(Intent::Send {
        chat: None,
        text: "For the first".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    client.dispatch(Intent::SignOut);
    watch
        .until("signed out", |w| {
            w.session
                == Some(SessionView::SignedOut {
                    error: None,
                    sign_up_unfinished: false,
                    keep_unlocked: None,
                })
        })
        .await;

    sign_up(&client, &mut watch).await;
    platform.servers().hold_appends = false;
    let second = platform
        .servers()
        .accounts
        .keys()
        .copied()
        .find(|a| *a != first);
    let second = second.unwrap();
    let second_home = platform
        .servers()
        .owners
        .iter()
        .find_map(|(home, owner)| (*owner == second).then_some(*home));
    let second_home = second_home.unwrap();
    watch.until("the second home", shows(second_home)).await;
    client.dispatch(Intent::Send {
        chat: None,
        text: "For the second".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    // A refused send fails here with its reason.
    watch
        .until("the second record", |w| {
            assert_eq!(w.errors, []);
            platform.servers().logs[&second].len() >= 2
        })
        .await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    // Every record of the second account's opens with its keys, and the
    // first's log has only its own home.
    let model = Writer::of(&client).read(&platform.servers());
    assert_eq!(model.seq(), 2);
    assert_eq!(model.rejected(), []);
    assert_eq!(platform.servers().logs[&first].len(), 1);
}

/// A lock while an unlock is under way wins, and the seed isn't kept.
#[tokio::test(start_paused = true)]
async fn a_lock_overtakes_an_unlock() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::Lock);
    watch.until("locked", locked).await;
    let seed = || platform.native.load_secret("seed".to_owned());
    assert_eq!(seed().await.unwrap(), None);

    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    watch
        .until("unlocking", |w| {
            matches!(w.session, Some(SessionView::Working { .. }))
        })
        .await;
    client.dispatch(Intent::Lock);
    // The lock ends an account that opened, so each session is checked.
    watch
        .until("locked", |w| {
            assert!(!w.ready(), "The unlock opened the account");
            locked(w)
        })
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut ready = false;
    while let Some(Some(update)) = watch.updates.next().now_or_never() {
        let session = match update {
            Update::Session { session } => session,
            _ => continue,
        };
        ready |= matches!(session, SessionView::Ready { .. });
    }
    assert!(!ready);
    assert_eq!(seed().await.unwrap(), None);
}

/// What the user does while the client starts runs once it has: a lock
/// while it opens the account with its kept seed locks it.
#[tokio::test(start_paused = true)]
async fn holds_intents_while_starting() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    drop(client);

    let client = Client::new(config(), platform.clone()).unwrap();
    client.dispatch(Intent::Lock);
    let mut watch = Watch::new(&client);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { .. }))
        })
        .await;
    let seed = platform
        .native
        .load_secret("seed".to_owned())
        .await
        .unwrap();
    assert_eq!(seed, None);
}

/// A cloud home whose `home` record was lost, as when the device that
/// signed up couldn't keep it, gets one from that device once it catches
/// up, and from no other; a cloud home that only the server lists gets
/// none.
#[tokio::test(start_paused = true)]
async fn repairs_only_the_home_it_made() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.full.store(true, Ordering::SeqCst);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    drop(watch);
    drop(client);
    platform.full.store(false, Ordering::SeqCst);

    let listed = HomeId::from_rng(&mut SysRng::new());
    let put = platform.servers().homes[&home].clone();
    platform.servers().homes.insert(listed, put);
    platform.servers().owners.insert(listed, number);

    // Another device, caught up, writes nothing.
    let (other, mut other_watch) = sign_in_elsewhere(&platform, number).await;
    let live = |w: &Watch| matches!(w.sync(), Some(SyncState::Live));
    other_watch.until("live", live).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        platform
            .servers()
            .logs
            .get(&number)
            .is_none_or(Vec::is_empty)
    );
    drop(other_watch);
    drop(other);

    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready", Watch::ready).await;
    watch.until("the cloud home", shows(home)).await;
    let model = Writer::of(&client).read(&platform.servers());
    assert!(model.home(&home).is_some());
    assert!(model.home(&listed).is_none());

    // Once the log has it, the device forgets the home it made.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let made = platform.native.load("made-home".to_owned()).await.unwrap();
    assert_eq!(made, None);
}

/// A write that the device can't store is sent nowhere, with an error that
/// names it, until it is stored, which is tried again meanwhile.
#[tokio::test(start_paused = true)]
async fn sends_a_write_once_stored() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("the cloud home", shows(home)).await;
    log_holds(&platform, number, 1).await;

    platform.full.store(true, Ordering::SeqCst);
    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    watch.until("the error", |w| !w.errors.is_empty()).await;
    assert!(
        watch.errors[0].message.contains("“Hi”"),
        "{:?}",
        watch.errors
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(platform.servers().logs[&number].len(), 1);
    assert_eq!(watch.chats.len(), 1);

    platform.full.store(false, Ordering::SeqCst);
    log_holds(&platform, number, 2).await;
    let model = Writer::of(&client).read(&platform.servers());
    assert_eq!(model.rejected(), []);
}

/// A client asked for the account first stores what it wrote, so that the
/// client that takes it sends it.
#[tokio::test(start_paused = true)]
async fn stores_what_it_wrote_before_it_lets_go() {
    let (first, platform) = client();
    let mut watch = Watch::new(&first);
    sign_up(&first, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("the cloud home", shows(home)).await;
    log_holds(&platform, number, 1).await;

    platform.full.store(true, Ordering::SeqCst);
    first.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    watch.until("not stored", |w| !w.errors.is_empty()).await;

    // Another tab, of the same storage.
    let tab = Arc::new(TestPlatform {
        native: platform.native.clone(),
        servers: platform.servers.clone(),
        full: AtomicBool::new(false),
        leases: platform.leases.clone(),
        clearing: Clearing::default(),
        tabs: OtherTabs::default(),
        written: Mutex::default(),
        late_appends: Mutex::default(),
        held_load: Mutex::default(),
        own_hold: Arc::default(),
        seed_kept: SeedKept::Always,
    });
    let second = Client::new(config(), tab).unwrap();
    let mut second_watch = Watch::new(&second);
    second_watch
        .until("open elsewhere", |w| {
            matches!(w.session, Some(SessionView::OpenElsewhere { .. }))
        })
        .await;
    second.dispatch(Intent::UseHere);
    tokio::time::sleep(Duration::from_millis(100)).await;
    platform.full.store(false, Ordering::SeqCst);
    second_watch.until("ready", Watch::ready).await;
    log_holds(&platform, number, 2).await;
}

/// A log that would take the replica past the config's limit is refused,
/// before the replica takes any of it.
#[tokio::test(start_paused = true)]
async fn refuses_a_log_past_the_limit() {
    let config = Config {
        max_replica_bytes: 4096,
        ..config()
    };
    let (client, platform) = client_with(config);
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;

    client.dispatch(Intent::Send {
        chat: None,
        text: "Long ".repeat(1000),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let refused = |w: &Watch| match w.sync() {
        Some(SyncState::Refused { error }) => error.message.contains("4096"),
        _ => false,
    };
    watch.until("refused", refused).await;
    let last = platform.native.last_log().await.unwrap();
    assert_eq!(last.map(|entry| entry.seq), Some(1));
}

/// Of a record the server sends again, which the model rejects as a replay,
/// the replica keeps only the hash, however often it comes, and reads it so
/// across a restart.
#[tokio::test(start_paused = true)]
async fn keeps_only_the_hash_of_a_replay() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    watch.until("the cloud home", shows(home)).await;
    log_holds(&platform, number, 1).await;

    {
        let mut servers = platform.servers();
        let replayed = servers.logs[&number][0].data.clone();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        servers.push(number, vec![replayed.clone(), replayed], now.as_secs());
    }
    poll_until("replays kept", async || {
        let last = platform.native.last_log().await.unwrap();
        last.is_some_and(|last| last.seq == 3)
    })
    .await;
    let kept = platform.native.load_log(1, 10, usize::MAX).await.unwrap();
    assert_eq!(kept.len(), 2);
    assert!(
        kept.iter()
            .all(|entry| matches!(entry.data, KeptData::Uncounted { .. }))
    );
    drop(watch);
    drop(client);

    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let live = |w: &Watch| matches!(w.sync(), Some(SyncState::Live));
    watch.until("live", live).await;
    assert_eq!(watch.homes.len(), 1);
}

/// Of a record its writer didn't sign, the replica keeps only the hash, and
/// it counts as forged across a restart; past a bound of them, the log is
/// refused.
#[tokio::test(start_paused = true)]
async fn keeps_only_the_hash_of_what_nobody_signed() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    log_holds(&platform, number, 1).await;
    let writer = Writer::of(&client);
    let seq = writer.forge(&mut platform.servers());
    let forged = |count| {
        move |w: &Watch| match &w.session {
            Some(SessionView::Ready { account }) =>
                account.sync.forged == count,
            _ => false,
        }
    };
    watch.until("one forged", forged(1)).await;
    // The view counts a record as the client takes it, before the replica
    // keeps it.
    poll_until("forged kept", async || {
        let last = platform.native.last_log().await.unwrap();
        last.is_some_and(|last| last.seq == seq)
    })
    .await;
    let last = platform.native.last_log().await.unwrap().unwrap();
    assert!(matches!(
        last.data,
        KeptData::Unsigned { dropped: true, .. }
    ));

    drop(client);
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("one forged again", forged(1)).await;

    // Unreadable ones count too.
    for _ in 0..3 {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let junk = vec![SealedRecord(vec![7; 100])];
        platform.servers().push(number, junk, now.as_secs());
    }
    let refused =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Refused { .. }));
    watch.until("refused", refused).await;
}

/// A server whose log changed what this device read is refused for good.
#[tokio::test(start_paused = true)]
async fn refuses_a_log_that_differs() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    log_holds(&platform, number, 1).await;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;

    {
        let mut servers = platform.servers();
        let entry = &mut servers.logs.get_mut(&number).unwrap()[0];
        entry.data.0[40] ^= 1;
        servers.live.clear();
    }
    let refused =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Refused { .. }));
    watch.until("refused", refused).await;
}

/// A home that the server lists but that the log doesn't name is neither
/// shown nor reached.
#[tokio::test(start_paused = true)]
async fn reaches_only_the_homes_the_log_names() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let cloud = cloud_home(&platform).await;
    watch.until("the cloud home", shows(cloud)).await;

    let stranger = HomeId::from_rng(&mut SysRng::new());
    let (agent, account_pk) = client.inner().read(|state| {
        let account = state.session.account().unwrap();
        let agent = AgentSecret::new(secrecy::Secret::new(
            *account.keys.agent.expose_secret(),
        ));
        (agent, *account.keys.account.public_key())
    });
    {
        let mut servers = platform.servers();
        let put = PutHomeRequest {
            kind: HomeKind::Machine,
            name: "Stranger".to_owned(),
            new: false,
            pk: None,
        };
        servers.homes.insert(stranger, put);
        servers.lexebots.insert(
            stranger,
            FakeLexebot {
                psk: agent.derive_session_psk(&stranger),
                config: HomeSessionConfig {
                    home: stranger,
                    account_pk,
                    paired: None,
                },
                code: None,
                received: Arc::default(),
                sends: Arc::default(),
                greeting: FakeLexebot::greeting(),
                answer: None,
            },
        );
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(platform.servers().relayed.get(&stranger), None);
    assert!(!shows(stranger)(&watch));
}

/// A sign-up whose answer was lost after it went through, its invite spent,
/// is finished with its password, the device asking for the account it
/// made; another password is refused; and it can be discarded.
#[tokio::test(start_paused = true)]
async fn finishes_a_sign_up_whose_answer_was_lost() {
    let (client, platform) = client();
    platform.servers().invite = Some("Let me in".to_owned());
    platform.servers().lose_signup_answer = true;
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    let sign_up = |password: &str| Intent::SignUp {
        password: Secret::new(password),
        email: None,
        invite: Some("Let me in".to_owned()),
    };
    let unfinished = |kind| {
        move |w: &Watch| match &w.session {
            Some(SessionView::SignedOut {
                error: Some(error),
                sign_up_unfinished: true,
                keep_unlocked: None,
            }) => error.kind == kind,
            _ => false,
        }
    };

    client.dispatch(sign_up(PASSWORD));
    watch
        .until("the lost answer", unfinished(ErrorKind::Network))
        .await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    client.dispatch(sign_up("another long and unusual passphrase"));
    watch
        .until("the wrong password", unfinished(ErrorKind::BadLogin))
        .await;

    client.dispatch(sign_up(PASSWORD));
    watch
        .until("the code", |w| {
            matches!(&w.session, Some(SessionView::RecoveryCode { account, .. })
                if *account == number.to_string())
        })
        .await;
    assert_eq!(platform.servers().accounts.len(), 1);
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;
    let kept = platform.native.load("sign-up".to_owned()).await.unwrap();
    assert_eq!(kept, None);

    // Discarded, an unfinished sign-up is forgotten.
    let (other, platform) = self::client();
    platform.servers().lose_signup_answer = true;
    let mut watch = Watch::new(&other);
    watch.until("start", Watch::started).await;
    other.dispatch(sign_up(PASSWORD));
    watch
        .until("the lost answer", unfinished(ErrorKind::Network))
        .await;
    other.dispatch(Intent::DiscardSignUp);
    watch
        .until("forgotten", |w| {
            matches!(
                &w.session,
                Some(SessionView::SignedOut {
                    sign_up_unfinished: false,
                    ..
                })
            )
        })
        .await;
}

/// One client at a time has the account on a device: a second shows that
/// it is open elsewhere, does nothing else, and takes it with `use_here`,
/// which locks the first.
#[tokio::test(start_paused = true)]
async fn one_client_at_a_time() {
    let (first, platform) = client();
    let mut watch = Watch::new(&first);
    sign_up(&first, &mut watch).await;

    let tab = Arc::new(TestPlatform {
        native: NativePlatform::new(Handle::current()),
        servers: platform.servers.clone(),
        full: AtomicBool::new(false),
        leases: platform.leases.clone(),
        clearing: Clearing::default(),
        tabs: OtherTabs::default(),
        written: Mutex::default(),
        late_appends: Mutex::default(),
        held_load: Mutex::default(),
        own_hold: Arc::default(),
        seed_kept: SeedKept::Always,
    });
    let second = Client::new(config(), tab).unwrap();
    let mut second_watch = Watch::new(&second);
    let elsewhere = |w: &Watch| {
        matches!(w.session, Some(SessionView::OpenElsewhere { .. }))
    };
    second_watch.until("open elsewhere", elsewhere).await;
    second.dispatch(Intent::SignOut);
    tokio::time::sleep(Duration::from_millis(100)).await;
    second_watch.apply_sent();
    assert!(elsewhere(&second_watch));

    second.dispatch(Intent::UseHere);
    watch.until("the first let go", elsewhere).await;
    second_watch
        .until("started here", |w| {
            matches!(w.session, Some(SessionView::SignedOut { .. }))
        })
        .await;
}

/// A device whose record can't be read shows that it failed, and does
/// nothing after.
#[tokio::test(start_paused = true)]
async fn fails_to_start_on_what_it_cant_read() {
    let (client, platform) = client();
    Watch::new(&client).until("start", Watch::started).await;
    drop(client);

    let garbage = Some(b"not a device".to_vec());
    platform
        .native
        .store_secret("device".to_owned(), garbage)
        .await
        .unwrap();
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let failed =
        |w: &Watch| matches!(w.session, Some(SessionView::Failed { .. }));
    watch.until("failed", failed).await;

    client.dispatch(Intent::SignUp {
        password: Secret::new(PASSWORD),
        email: None,
        invite: None,
    });
    tokio::time::sleep(Duration::from_secs(1)).await;
    watch.apply_sent();
    assert!(failed(&watch));
    assert!(platform.servers().accounts.is_empty());
}

/// A release log of the test's own, whose keys it holds.
struct TestLog {
    log: ed25519::KeyPair,
    release: ed25519::KeyPair,
    policy: LogPolicy,
}

impl TestLog {
    fn new() -> Self {
        let log = ed25519::KeyPair::from_seed(&[0x10; 32]);
        let release = ed25519::KeyPair::from_seed(&[0x11; 32]);
        let policy = LogPolicy {
            allow_debug: false,
            floor: None,
            log_key: *log.public_key(),
            log_name: "test.lexe.cloud/releases".to_owned(),
            release_key: *release.public_key(),
            witness_keys: Vec::new(),
            witness_threshold: 0,
        };
        Self {
            log,
            release,
            policy,
        }
    }

    /// A proof of release `version`, the first of a log of `size` entries.
    fn proof(&self, version: &str, size: u64) -> ReleaseProof {
        let image = ImageRelease {
            image_id: Sha256Digest::new([1; 32]),
            revision: "0".repeat(40),
            release_date: "2026-11-13".to_owned(),
            release_url: "https://example.com".to_owned(),
            debug: false,
            azure_cvm: None,
            tdx: None,
        };
        self.entry(
            LogEvent::Release {
                version: version.parse().unwrap(),
                image,
            },
            size,
        )
    }

    fn entry(&self, event: LogEvent, size: u64) -> ReleaseProof {
        let entry = CloudLogEntry {
            published_at: 0,
            event,
        };
        let text = format!("{}\n", serde_json::to_string(&entry).unwrap());
        let entry =
            SignedEntry(sign(&text, SignedEntry::KEY_NAME, &self.release));
        let leaves = (0..size)
            .map(|i| match i {
                0 => leaf_hash(entry.0.as_str().as_bytes()),
                i => leaf_hash(&i.to_be_bytes()),
            })
            .collect::<Vec<_>>();
        let checkpoint = Checkpoint {
            origin: self.policy.log_name.clone(),
            tree_size: size,
            root_hash: merkle::root(&leaves),
        };
        let checkpoint =
            sign(&checkpoint.to_text(), &self.policy.log_name, &self.log);
        ReleaseProof {
            entry,
            proof: InclusionProof {
                leaf_index: 0,
                hashes: merkle::path(0, &leaves),
            },
            checkpoint,
        }
    }

    /// What the relay serves for `proof`.
    fn trust(&self, proof: ReleaseProof) -> Value {
        let trust = TrustPolicy::Log {
            policy: self.policy.clone(),
            proof,
            revocations: Vec::new(),
        };
        serde_json::to_value(trust).unwrap()
    }
}

/// `text` as a note signed by `key`, named `name`.
fn sign(text: &str, name: &str, key: &ed25519::KeyPair) -> SignedNote {
    let signature = NoteSignature {
        name,
        key_id: KeyId::new(name, SignatureType::Ed25519, key.public_key()),
        signature: key.sign_raw(text.as_bytes()).as_slice().to_vec(),
    };
    SignedNote::new(text, &[signature]).unwrap()
}

/// RFC 9162's Merkle tree, over its leaves' hashes.
mod merkle {
    use super::*;

    /// The largest power of 2 below `n`, n > 1.
    fn split(n: usize) -> usize {
        1 << (usize::BITS - 1 - (n - 1).leading_zeros())
    }

    pub(super) fn root(leaves: &[Sha256Digest]) -> Sha256Digest {
        match leaves {
            [leaf] => *leaf,
            _ => {
                let (left, right) = leaves.split_at(split(leaves.len()));
                node_hash(&root(left), &root(right))
            }
        }
    }

    /// The audit path of leaf `m`.
    pub(super) fn path(m: usize, leaves: &[Sha256Digest]) -> Vec<Sha256Digest> {
        if leaves.len() == 1 {
            return Vec::new();
        }
        let k = split(leaves.len());
        let (left, right) = leaves.split_at(k);
        match m < k {
            true => [path(m, left), vec![root(right)]].concat(),
            false => [path(m - k, right), vec![root(left)]].concat(),
        }
    }
}

/// With a release log pinned, a host is trusted only on a proof from that
/// log, at or above the floor that the config pins and the device saw, and
/// with real evidence: never a fake one, as only a dev stack's.
#[tokio::test(start_paused = true)]
async fn verifies_the_host_against_the_pinned_log() {
    let log = TestLog::new();
    let mut pinned = log.policy.clone();
    pinned.floor = Some(Floor {
        tree_size: 1,
        version: "0.2.0".parse().unwrap(),
    });
    let config = Config {
        environment: Environment::Staging,
        release_log: Some(pinned.clone()),
        ..config()
    };
    let (client, platform) = client_with(config);
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;

    // Each case's refusal says something else, so a new one shows.
    let mut last = None;
    let mut wake = async |trust: Value| {
        platform.servers().trust = Some(trust);
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        let failed = |w: &Watch| {
            let state = w.homes.iter().find(|h| h.id == home.to_string());
            match state.map(|h| &h.state) {
                Some(HomeState::Failed { error }) =>
                    Some(error.message.clone()),
                _ => None,
            }
        };
        let new =
            |w: &Watch| failed(w).is_some_and(|m| Some(&m) != last.as_ref());
        watch.until("a refusal", new).await;
        last = failed(&watch);
        last.clone().unwrap()
    };

    // Fake evidence's policy proves nothing.
    let refused = wake(json!({ "kind": "fake" })).await;
    assert!(refused.contains("proved no release"), "{refused}");

    // A release below the pinned floor, even with a lower floor stored.
    let collateral = QuoteCollateralV3 {
        pck_crl_issuer_chain: String::new(),
        root_ca_crl: Vec::new(),
        pck_crl: Vec::new(),
        tcb_info_issuer_chain: String::new(),
        tcb_info: String::new(),
        tcb_info_signature: Vec::new(),
        qe_identity_issuer_chain: String::new(),
        qe_identity: String::new(),
        qe_identity_signature: Vec::new(),
        pck_certificate_chain: None,
    };
    platform.servers().collateral =
        Some(serde_json::to_value(collateral).unwrap());
    let floor_key =
        format!("release-floor:{}:{}", pinned.log_name, pinned.log_key);
    let stored = Floor {
        tree_size: 5,
        version: "0.1.0".parse().unwrap(),
    };
    let stored = serde_json::to_vec(&stored).unwrap();
    platform
        .native
        .store(floor_key, Some(stored))
        .await
        .unwrap();
    let refused = wake(log.trust(log.proof("0.1.0", 8))).await;
    assert!(refused.contains("older than release 0.2.0"), "{refused}");

    // A checkpoint smaller than the stored floor's.
    let refused = wake(log.trust(log.proof("0.3.0", 4))).await;
    assert!(refused.contains("smaller than tree size 5"), "{refused}");

    // A proof signed by another log key.
    let other = TestLog {
        log: ed25519::KeyPair::from_seed(&[0x20; 32]),
        ..TestLog::new()
    };
    let refused = wake(log.trust(other.proof("0.3.0", 6))).await;
    assert!(
        refused.contains("no signature from the log key"),
        "{refused}"
    );

    // Past the log, the evidence is checked, and fake evidence fails.
    let refused = wake(log.trust(log.proof("0.3.0", 6))).await;
    assert!(!refused.contains("older") && !refused.contains("smaller"));
    assert!(refused.contains("failed a check"), "{refused}");
    assert!(platform.servers().provisioned.is_empty());
}

/// Waits until the fake host was provisioned `n` times.
async fn provisioned(platform: &TestPlatform, n: usize) {
    let what = format!("{n} provisions");
    let done = async || platform.servers().provisioned.len() >= n;
    poll_until(&what, done).await;
}

/// Whether this device marked the fake host's data disk as seen open.
async fn knows_disk(platform: &TestPlatform) -> bool {
    let disk = DataDiskId::from_array([3; 16]);
    let key = format!("cloud-disk:{disk}");
    platform.native.load(key).await.unwrap().is_some()
}

/// Waits until this device marked the fake host's data disk as seen open.
async fn until_disk_known(platform: &TestPlatform) {
    poll_until("disk seen open", async || knows_disk(platform).await).await;
}

/// A new account's first wake, provisioned before its disk is there, lets
/// the blank disk that then attaches be formatted, and the device knows the
/// disk only once its tenant runs.
#[tokio::test(start_paused = true)]
async fn formats_a_new_homes_disk_once_it_attaches() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;

    platform.servers().disk = Some(DataDiskState::Absent);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    assert!(!platform.servers().provisioned[0].expect_existing);

    // Waiting for its disk, past a few of the follower's reads.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!knows_disk(&platform).await);

    platform.servers().attach_blank_disk();
    until_disk_known(&platform).await;
    assert_eq!(platform.servers().tenant, Some(ContainerState::Running));
}

/// A tenant that fails after its claim shows why, with its host's words,
/// over its session's end and past the time it had to start, until a new
/// wake.
#[tokio::test(start_paused = true)]
async fn shows_a_tenant_that_failed() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());
    let wake = || Intent::Wake {
        home: home.to_string(),
    };

    client.dispatch(wake());
    provisioned(&platform, 1).await;
    platform.servers().tenant = Some(ContainerState::Failed {
        message: "Its container stopped".to_owned(),
    });
    let failed = |w: &Watch| match state(w) {
        Some(HomeState::Failed { error }) =>
            error.message.ends_with("Its container stopped"),
        _ => false,
    };
    watch.until("failed", failed).await;
    // Past the time it had to start, and a few of the homes' polls.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let other = watch.until("other", |w| !failed(w));
    let other = tokio::time::timeout(Duration::from_millis(100), other);
    assert!(other.await.is_err());

    client.dispatch(wake());
    watch
        .until("waking", |w| {
            matches!(state(w), Some(HomeState::Waking { .. }))
        })
        .await;
}

/// A desktop that a later lexe.cloud reports in a state this version
/// doesn't know, to a wake whose answer says nothing of its host, is read
/// all the same, and taken as not ready, though its host is: the wake goes
/// on once it is in a state this version knows.
#[tokio::test(start_paused = true)]
async fn waits_out_a_later_lexe_clouds_desktop_state() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;

    {
        let mut servers = platform.servers();
        servers.later_desktop = true;
        servers.old_wake = true;
    }
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    // Past a poll of the desktop.
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert!(platform.servers().provisioned.is_empty());
    let waking = |w: &Watch| {
        let state = w.homes.first().map(|h| &h.state);
        matches!(state, Some(HomeState::Waking { .. }))
    };
    watch.until("waking", waking).await;

    platform.servers().later_desktop = false;
    provisioned(&platform, 1).await;
}

/// A later hostd's tenant status, without the fields the client doesn't
/// use and in a state it doesn't know, is followed until the tenant runs.
#[tokio::test(start_paused = true)]
async fn follows_a_later_hostds_tenant() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;

    platform.servers().later_hostd = true;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    // Past a few of the follower's reads.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!knows_disk(&platform).await);

    platform.servers().attach_blank_disk();
    until_disk_known(&platform).await;
}

/// A home that has written, whose disk this device never saw open, is
/// provisioned onto a blank disk all the same: what a home writes says
/// nothing of its disk.
#[tokio::test(start_paused = true)]
async fn formats_a_disk_no_device_saw_open() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let writer = Writer::of(&client);
    let body = Body::Chat {
        chat: lexe_bot_core::ids::ChatId::from_rng(&mut SysRng::new()),
        home,
        title: "Written".to_owned(),
        model: None,
        effort: None,
        level: None,
        re: None,
    };
    writer.write(&mut platform.servers(), home.into(), body);
    watch.until("the chat", |w| w.chats.len() == 1).await;

    platform.servers().disk = Some(DataDiskState::Blank);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    assert!(!platform.servers().provisioned[0].expect_existing);
}

/// Where this device saw the home's disk open, a blank disk in its place is
/// refused as the home's missing, by the next wake that provisions it.
#[tokio::test(start_paused = true)]
async fn refuses_a_blank_disk_it_knew() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());

    platform.servers().disk = Some(DataDiskState::Absent);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    platform.servers().attach_blank_disk();
    until_disk_known(&platform).await;

    // Slept, its host has no tenant, and finds a blank disk at the next.
    {
        let mut servers = platform.servers();
        servers.tenant = None;
        servers.disk = Some(DataDiskState::Blank);
    }
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let missing = |w: &Watch| match state(w) {
        Some(HomeState::Failed { error }) => error.message.contains("missing"),
        _ => false,
    };
    watch.until("refused", missing).await;
    assert_eq!(platform.servers().provisioned.len(), 1);
}

/// A wake of a home whose tenant its host runs already, as when the wake
/// before ran it but its `lexebot` never connected, leaves it to start:
/// it provisions nothing, though the host finds the disk blank, as the
/// tenant's start formatted it. The home connects, or says it didn't.
#[tokio::test(start_paused = true)]
async fn leaves_a_running_tenant_to_start() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wake = || Intent::Wake {
        home: home.to_string(),
    };
    platform.servers().disk = Some(DataDiskState::Absent);
    client.dispatch(wake());
    provisioned(&platform, 1).await;
    platform.servers().attach_blank_disk();
    until_disk_known(&platform).await;
    let unconnected = |w: &Watch| {
        let found = w.homes.iter().find(|h| h.id == home.to_string());
        found.is_some_and(|found| match &found.state {
            HomeState::Failed { error } =>
                error.message == "The home started but did not connect",
            _ => false,
        })
    };
    watch.until("unconnected", unconnected).await;

    platform.servers().disk = Some(DataDiskState::Blank);
    client.dispatch(wake());
    let starting = HomeState::Waking {
        step: WakeStep::Starting,
    };
    watch.until("starting", state_is(home, starting)).await;
    watch.until("unconnected again", unconnected).await;

    client.dispatch(wake());
    lexebot_up(&platform, &client, home);
    watch.until("online", state_is(home, ONLINE)).await;
    assert_eq!(platform.servers().provisioned.len(), 1);
}

/// Another device's wake, while the tenant the first provisioned waits for
/// its disk, leaves it to start: the tenant is provisioned once, and both
/// devices know its disk once it runs.
#[tokio::test(start_paused = true)]
async fn a_second_devices_wake_leaves_the_start_alone() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let number = *platform.servers().accounts.keys().next().unwrap();
    let (other, mut other_watch, other_platform) =
        sign_in_elsewhere_with(&platform, number, config()).await;
    // A wake of a home the device hasn't read in the log yet is refused.
    other_watch.until("the cloud home", shows(home)).await;
    let wake = || Intent::Wake {
        home: home.to_string(),
    };
    platform.servers().disk = Some(DataDiskState::Absent);
    client.dispatch(wake());
    provisioned(&platform, 1).await;

    other.dispatch(wake());
    let starting = HomeState::Waking {
        step: WakeStep::Starting,
    };
    other_watch
        .until("starting", state_is(home, starting))
        .await;
    platform.servers().attach_blank_disk();
    until_disk_known(&platform).await;
    until_disk_known(&other_platform).await;
    lexebot_up(&platform, &client, home);
    watch.until("online", state_is(home, ONLINE)).await;
    other_watch.until("online", state_is(home, ONLINE)).await;
    assert_eq!(platform.servers().provisioned.len(), 1);
}

// --- A home with no computer --- //

/// When the cloud home's computer was deleted.
const DELETED_AT: u64 = 1_700_000_000;

/// Deletes the cloud home's computer once the homes reads under way are
/// held, so that what the device last read stands until they are let go.
async fn delete_unread(platform: &TestPlatform) {
    platform.servers().hold_homes = true;
    // Past a read that went by before the hold.
    tokio::time::sleep(Duration::from_millis(50)).await;
    platform.servers().delete_desktop(DELETED_AT);
}

/// A wake of a cloud home whose computer was deleted makes it a new one
/// first. lexe.cloud has a new user, instance and disk for it: the device
/// asks it with a new token, formats the disk it never saw open, and
/// leaves the key again for it.
#[tokio::test(start_paused = true)]
async fn makes_a_deleted_computer_before_its_wake() {
    let (client, platform, mut watch) = signed_up_to_check().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wake = || Intent::Wake {
        home: home.to_string(),
    };

    // The first computer: its disk opens, and the key is left for it.
    platform.servers().disk = Some(DataDiskState::Absent);
    client.dispatch(wake());
    provisioned(&platform, 1).await;
    platform.servers().attach_blank_disk();
    watch.until("kept", kept).await;

    // Deleted, and read so.
    platform.servers().delete_desktop(DELETED_AT);
    poll_until("the deletion read", async || {
        client.inner().read(|state| {
            let account = state.session.account().expect("Unlocked");
            account.state.has_no_computer(&home)
        })
    })
    .await;

    client.dispatch(wake());
    provisioned(&platform, 2).await;
    {
        let servers = platform.servers();
        assert_eq!(servers.makes, 1);
        assert_eq!(servers.computerless_wakes, 0);
        assert_eq!(servers.wakes, 2);
        let provisioned = &servers.provisioned[1];
        assert_eq!(provisioned.data_disk_id, new_data_disk());
        assert!(!provisioned.expect_existing);
    }
    platform.servers().attach_blank_disk();
    servers_hold(&platform, "a deposit", |s| s.deposits == 2).await;
    let (held, _) = platform.servers().key_host.held.clone().unwrap();
    assert_eq!(held.data_disk_id, new_data_disk());
}

/// A wake that finds the cloud home has no computer, which the status this
/// device last read hid, reads the status again, makes the computer and
/// wakes it once more.
#[tokio::test(start_paused = true)]
async fn makes_a_computer_a_stale_status_hid() {
    let (client, platform, _watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    delete_unread(&platform).await;

    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    servers_hold(&platform, "no computer", |s| s.computerless_wakes == 1).await;
    platform.servers().hold_homes = false;
    provisioned(&platform, 1).await;
    let servers = platform.servers();
    assert_eq!(servers.makes, 1);
    assert_eq!(servers.wakes, 1);
}

/// Only the user's use makes a cloud home with no computer one: an answer
/// does, while saving a routine doesn't. A wake that finds the home has
/// none then fails nothing, and the home shows as the server says.
#[tokio::test(start_paused = true)]
async fn only_the_users_use_makes_a_computer() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let (chat, call) = writer.routine_waits(&mut platform.servers(), home);
    watch.until("the routine", |w| w.routines.len() == 1).await;
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());

    delete_unread(&platform).await;
    client.dispatch(Intent::SaveRoutine {
        id: None,
        home: home.to_string(),
        schedule: ScheduleView::At {
            at: 4_000_000_000_000,
        },
        prompt: "Water the plants".to_owned(),
        name: None,
        posts: Some(RoutineChatView::Fresh),
        enabled: true,
        auto: false,
    });
    let waking = |w: &Watch| matches!(state(w), Some(HomeState::Waking { .. }));
    watch.until("waking", waking).await;
    servers_hold(&platform, "no computer", |s| s.computerless_wakes == 1).await;
    platform.servers().hold_homes = false;
    let no_computer =
        |w: &Watch| matches!(state(w), Some(HomeState::NoComputer { .. }));
    watch.until("no computer", no_computer).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    {
        let servers = platform.servers();
        assert_eq!(servers.computerless_wakes, 1);
        assert_eq!(servers.makes, 0);
    }

    client.dispatch(Intent::Approve {
        chat: chat.to_string(),
        call: call.to_string(),
        allow: true,
    });
    servers_hold(&platform, "a made wake", |s| s.makes == 1 && s.wakes == 1)
        .await;
}

/// A send while the credit is read again for a routine's wake, which makes
/// no computer, has the read make the cloud home one once it finds the
/// account may spend.
#[tokio::test(start_paused = true)]
async fn a_send_during_a_read_makes_a_computer() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    platform.servers().hold_homes = true;
    sign_up(&client, &mut watch).await;
    let home = cloud_home(&platform).await;
    watch.until("the cloud home", shows(home)).await;
    platform.servers().delete_desktop(DELETED_AT);

    client.dispatch(Intent::SaveRoutine {
        id: None,
        home: home.to_string(),
        schedule: ScheduleView::At {
            at: 4_000_000_000_000,
        },
        prompt: "Water the plants".to_owned(),
        name: None,
        posts: Some(RoutineChatView::Fresh),
        enabled: true,
        auto: false,
    });
    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    {
        let servers = platform.servers();
        assert_eq!((servers.wakes, servers.makes), (0, 0));
    }

    platform.servers().hold_homes = false;
    servers_hold(&platform, "a made wake", |s| s.makes == 1 && s.wakes == 1)
        .await;
}

/// A cloud home with no computer says so in place of asleep, with when it
/// was deleted, and when it gets a new one: with the plan, or, while the
/// plan is active, even out of credit, when next used. On the new
/// computer, it says since when its files are gone.
#[tokio::test(start_paused = true)]
async fn says_a_home_has_no_computer() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let cloud = |w: &Watch| w.homes.first().cloned().unwrap();
    let no_computer = |next| {
        move |w: &Watch| {
            cloud(w).state
                == HomeState::NoComputer {
                    deleted_at: DELETED_AT,
                    next,
                }
        }
    };
    assert_eq!(cloud(&watch).files_gone_before, None);

    platform.servers().delete_desktop(DELETED_AT);
    watch
        .until("with the plan", no_computer(NextComputer::WithPlan))
        .await;
    {
        let mut servers = platform.servers();
        servers.plan = Some(active_plan(false));
        servers.spendable_micro = Some(0);
    }
    watch
        .until("when used", no_computer(NextComputer::WhenUsed))
        .await;
    assert_eq!(cloud(&watch).files_gone_before, None);

    platform.servers().spendable_micro = None;
    platform.servers().balance_micro = 1_000_000;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    watch
        .until("a new computer", |w| {
            cloud(w).files_gone_before == Some(DELETED_AT)
        })
        .await;
    assert!(!matches!(cloud(&watch).state, HomeState::NoComputer { .. }));
}

/// A routine on a cloud home with no computer waits for a device, until one
/// makes the home a new one.
#[tokio::test(start_paused = true)]
async fn a_routine_waits_for_a_new_computer() {
    let (client, platform, mut watch) = signed_up_to_check().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let routine = Routine {
        id: RoutineId::from_array([1; 16]),
        home,
        schedule: Schedule::At {
            at: 4_000_000_000_000,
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
    let body = Body::Routine { routine, re: None };
    Writer::of(&client).write(&mut platform.servers(), home.into(), body);
    let waits =
        |w: &Watch| w.routines.first().is_some_and(|r| r.waits_for_device);
    watch.until("the routine", |w| w.routines.len() == 1).await;
    platform.servers().delete_desktop(DELETED_AT);
    let no_computer = |w: &Watch| {
        let state = w.homes.first().map(|h| &h.state);
        matches!(state, Some(HomeState::NoComputer { .. }))
    };
    watch.until("no computer", no_computer).await;
    watch.until("waits", waits).await;

    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    watch.until("runs unattended again", |w| !waits(w)).await;
    assert_eq!(platform.servers().makes, 1);
}

/// A make waits out another device's, asking again a few times. Past
/// those, the wake fails, saying so, and the next asks again.
#[tokio::test(start_paused = true)]
async fn waits_out_another_devices_make() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wake = || Intent::Wake {
        home: home.to_string(),
    };
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());
    {
        let mut servers = platform.servers();
        servers.delete_desktop(DELETED_AT);
        servers.pending_makes = u32::MAX;
    }

    client.dispatch(wake());
    let elsewhere = |w: &Watch| match state(w) {
        Some(HomeState::Failed { error }) =>
            error.message.starts_with("Another device is setting up"),
        _ => false,
    };
    watch.until("made elsewhere", elsewhere).await;
    assert_eq!(platform.servers().makes, 0);

    platform.servers().pending_makes = 2;
    client.dispatch(wake());
    provisioned(&platform, 1).await;
    let servers = platform.servers();
    assert_eq!(servers.pending_makes, 0);
    assert_eq!(servers.makes, 1);
}

/// A make refused for want of credit is a wake refused for it, which a
/// read that finds credit again ends, making the computer then.
#[tokio::test(start_paused = true)]
async fn a_make_refused_for_credit_is_a_refused_wake() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());
    {
        let mut servers = platform.servers();
        servers.delete_desktop(DELETED_AT);
        servers.balance_micro = -1;
    }

    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let no_credit = |w: &Watch| match state(w) {
        Some(HomeState::Failed { error }) => error.kind == ErrorKind::NoCredit,
        _ => false,
    };
    watch.until("no credit", no_credit).await;
    let balance = |w: &Watch| w.credits.as_ref().map(|c| c.balance_micro);
    watch
        .until("the credit read", |w| balance(w) == Some(-1))
        .await;
    assert_eq!(platform.servers().makes, 0);

    platform.servers().balance_micro = 1_000_000;
    provisioned(&platform, 1).await;
    assert_eq!(platform.servers().makes, 1);
}

/// A make that lexe.cloud failed fails the wake, which the next tries
/// again.
#[tokio::test(start_paused = true)]
async fn a_failed_make_fails_its_wake() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wake = || Intent::Wake {
        home: home.to_string(),
    };
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());
    {
        let mut servers = platform.servers();
        servers.delete_desktop(DELETED_AT);
        servers.fail_makes = 1;
    }

    client.dispatch(wake());
    let failed = |w: &Watch| matches!(state(w), Some(HomeState::Failed { .. }));
    watch.until("failed", failed).await;
    assert_eq!(platform.servers().makes, 0);

    client.dispatch(wake());
    provisioned(&platform, 1).await;
    assert_eq!(platform.servers().makes, 1);
}

/// A wake whose answer says nothing of its host, as an older backend's,
/// reads the desktop every 500 ms in its first 10 s, and every 2 s after;
/// one that lexe.bot answers only after 10 s, or whose answer says its host
/// boots, reads it every 2 s from the start.
#[tokio::test(start_paused = true)]
async fn reads_the_desktop_often_only_early_in_a_wake() {
    for (answered_after, old_wake, early_polls) in
        [(300, true, 20), (11_000, true, 0), (300, false, 0)]
    {
        let (client, platform, _watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        {
            let mut servers = platform.servers();
            servers.place_after = Some(24);
            servers.old_wake = old_wake;
            servers.hold_wakes = true;
        }
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        tokio::time::sleep(Duration::from_millis(answered_after)).await;
        platform.servers().hold_wakes = false;
        servers_hold(&platform, "provisioned", |s| !s.provisioned.is_empty())
            .await;

        // The wake's reads, as the home's start, once provisioned, may read
        // the desktop too.
        let reads = platform.servers().desktop_reads[..24].to_vec();
        // The gaps between reads, to the nearest 100 ms: the paused clock's
        // timers and readings are a millisecond or two off.
        let gaps = reads.windows(2).map(|pair| pair[1] - pair[0]);
        let gaps = gaps.map(|gap| (gap + 50) / 100 * 100);
        let mut polls = vec![500; early_polls];
        polls.resize(23, 2000);
        let case = format!("{answered_after}, {old_wake}");
        assert_eq!(gaps.collect::<Vec<_>>(), polls, "{case}");
    }
}

/// On a relay that holds no session, as an older one, a session that waits
/// to try a starting cloud home again tries at once when the home is up:
/// when the server lists it connected, or when the log brings a record that
/// it wrote.
#[tokio::test(start_paused = true)]
async fn opens_a_starting_homes_session_once_it_is_up() {
    for by_record in [false, true] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        platform.servers().old_relay = true;
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        // Its `lexebot` isn't up, so the session waits longer after each
        // try once the wake's tries are done: 200 ms after the schedule's
        // fifth, and 250 ms after its sixth.
        let tries = |n| {
            move |s: &Servers| s.relayed.get(&home).copied().unwrap_or(0) >= n
        };
        servers_hold(&platform, "five tries", tries(6)).await;
        // Reads of the homes wait, so that only what follows tells the
        // client that the home is up.
        platform.servers().hold_homes = true;
        servers_hold(&platform, "a sixth try", tries(7)).await;

        lexebot_up(&platform, &client, home);
        let up = tokio::time::Instant::now();
        if by_record {
            let prompt = Prompt {
                system: "Be brief".to_owned(),
                tools: Vec::new(),
            };
            let body = Body::Prompt(prompt);
            let writer = Writer::of(&client);
            writer.write(&mut platform.servers(), home.into(), body);
        } else {
            platform.servers().hold_homes = false;
        }
        watch.until("online", online(home)).await;
        let waited = up.elapsed();
        assert!(
            waited < Duration::from_millis(100),
            "{by_record}: {waited:?}"
        );
        assert_eq!(platform.servers().relayed[&home], 8, "{by_record}");
    }
}

/// On a relay that holds no session, a starting cloud home heard from
/// during a try of its session, before the relay says that its `lexebot`
/// isn't connected, has the session try again at once.
#[tokio::test(start_paused = true)]
async fn tries_a_starting_home_heard_from_mid_try_again_at_once() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().old_relay = true;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    // Its `lexebot` isn't up, so the session would wait 250 ms after the
    // schedule's sixth try, which the relay holds.
    let tries =
        |n| move |s: &Servers| s.relayed.get(&home).copied().unwrap_or(0) >= n;
    servers_hold(&platform, "five tries", tries(6)).await;
    {
        let mut servers = platform.servers();
        // Reads of the homes wait, so that only the record tells the
        // client that the home is up.
        servers.hold_homes = true;
        servers.hold_refusals = true;
    }
    servers_hold(&platform, "a sixth try", tries(7)).await;

    // The home comes up and writes, and the client keeps the record, while
    // the relay's refusal waits.
    lexebot_up(&platform, &client, home);
    let prompt = Prompt {
        system: "Be brief".to_owned(),
        tools: Vec::new(),
    };
    let writer = Writer::of(&client);
    writer.write(&mut platform.servers(), home.into(), Body::Prompt(prompt));
    let seq = platform.servers().logs[&writer.account].last().unwrap().seq;
    poll_until("the record kept", async || {
        let last = platform.native.last_log().await.unwrap();
        last.is_some_and(|kept| kept.seq >= seq)
    })
    .await;

    platform.servers().hold_refusals = false;
    let refused = tokio::time::Instant::now();
    watch.until("online", online(home)).await;
    let waited = refused.elapsed();
    assert!(waited < Duration::from_millis(100), "{waited:?}");
    assert_eq!(platform.servers().relayed[&home], 8);
}

/// On a relay that holds no session, the session a wake opens is refused
/// at once and tries again at the wake's last step. That try, refused as
/// the home's `lexebot` hasn't joined yet, is soon followed by another,
/// which reaches a `lexebot` that joined just after.
#[tokio::test(start_paused = true)]
async fn tries_a_woken_home_again_soon_after_its_first_refusal() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().old_relay = true;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let tries =
        |n| move |s: &Servers| s.relayed.get(&home).copied().unwrap_or(0) >= n;
    servers_hold(&platform, "the wake's first try", tries(1)).await;
    platform.servers().hold_refusals = true;

    // Its `lexebot` joins while the relay holds the next refusal, and reads
    // of the homes wait, so that only a try finds it up.
    servers_hold(&platform, "the try after the wake", tries(2)).await;
    platform.servers().hold_homes = true;
    lexebot_up(&platform, &client, home);

    platform.servers().hold_refusals = false;
    let refused = tokio::time::Instant::now();
    watch.until("online", online(home)).await;
    let waited = refused.elapsed();
    // Before the third retry, due 50 ms after the refusal.
    assert!(waited < Duration::from_millis(50), "{waited:?}");
    assert_eq!(platform.servers().relayed[&home], 3);
}

/// A wake opens its home's session at once, which the relay holds until
/// `lexebot` joins, and asks again at once each time the hold runs out:
/// the session opens as `lexebot` joins, with none of the schedule's tries.
#[tokio::test(start_paused = true)]
async fn a_wake_opens_its_session_as_lexebot_joins() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let starting = HomeState::Waking {
        step: WakeStep::Starting,
    };
    watch.until("starting", state_is(home, starting)).await;
    tokio::time::sleep(RELAY_WAIT + Duration::from_millis(200)).await;

    lexebot_up(&platform, &client, home);
    let up = tokio::time::Instant::now();
    watch.until("online", online(home)).await;
    let waited = up.elapsed();
    assert!(waited < Duration::from_millis(50), "{waited:?}");
    let servers = platform.servers();
    assert!(servers.waits >= 2, "{}", servers.waits);
    assert_eq!(servers.relayed[&home], servers.waits);
}

/// On a relay that holds no session, the session a wake opens is refused at
/// once, and tries again only at the wake's last step: the schedule, and
/// its reads of the desktop, come after the wake.
#[tokio::test(start_paused = true)]
async fn an_old_relay_has_a_wake_try_again_once_it_is_done() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    {
        let mut servers = platform.servers();
        servers.old_relay = true;
        servers.place_after = Some(6);
    }
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let tries =
        |n| move |s: &Servers| s.relayed.get(&home).copied().unwrap_or(0) >= n;
    servers_hold(&platform, "the wake's first try", tries(1)).await;
    let reads = platform.servers().desktop_reads.len();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    {
        let servers = platform.servers();
        assert_eq!(servers.relayed[&home], 1);
        assert_eq!(servers.waits, 0);
        assert!(servers.desktop_reads.len() <= reads + 3);
    }

    let starting = HomeState::Waking {
        step: WakeStep::Starting,
    };
    watch.until("starting", state_is(home, starting)).await;
    servers_hold(&platform, "the schedule's tries", tries(4)).await;
    lexebot_up(&platform, &client, home);
    watch.until("online", online(home)).await;
}

/// lexe.cloud is asked for the host's and the key host's attestations by
/// POST, and again by GET only where it refuses the POST with 405.
#[tokio::test(start_paused = true)]
async fn asks_for_an_attestation_by_post() {
    for old_attest in [false, true] {
        let (client, platform, mut watch) = signed_up_to_check().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        platform.servers().old_attest = old_attest;
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        provisioned(&platform, 1).await;
        saw_the_disk_open(&platform).await;
        watch.until("kept", kept).await;

        let servers = platform.servers();
        for host in ["/relay/", "/keys/"] {
            let asked = servers
                .urls
                .iter()
                .filter(|u| u.contains(host) && route_ends(u, "/attest"));
            let (gets, posts) =
                asked.partition::<Vec<_>, _>(|u| u.contains("?nonce="));
            assert!(!posts.is_empty(), "{host}");
            let refused = if old_attest { posts.len() } else { 0 };
            assert_eq!(gets.len(), refused, "{host}");
        }
    }
}

/// A wake reports its steps once, as its session's first delta comes, each
/// timed from the wake's start, in the order they came.
#[tokio::test(start_paused = true)]
async fn a_wake_reports_its_steps_once() {
    let (client, platform, _watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let mut greeting = FakeLexebot::greeting();
    greeting.push(ToClient::Delta {
        chat: ChatId::from_array([1; 16]),
        item: NodeId::from_array([2; 16]),
        field: DeltaField::Text,
        text: "Hi".to_owned(),
    });
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    lexebot_greets(&platform, &client, home, greeting);
    let reported = |s: &Servers| !s.wake_timings.is_empty();
    servers_hold(&platform, "the report", reported).await;

    // The wake's answer and the token come together, then the host, whose
    // reads go together, then the session.
    let (reported, t) = platform.servers().wake_timings[0].clone();
    assert_eq!(reported, home);
    let ms = |step: Option<u32>| step.unwrap_or_else(|| panic!("{t:?}"));
    let ready = ms(t.host_ready_ms);
    let answered = ms(t.answered_ms).max(ms(t.cloud_token_ms));
    assert!(answered <= ready, "{t:?}");
    let host = [ready, ms(t.attestation_ms), ms(t.verified_ms)];
    assert!(host.is_sorted(), "{t:?}");
    let sealed = ms(t.sealed_ms);
    assert!(ms(t.provision_key_ms).max(host[2]) <= sealed, "{t:?}");
    let session = [ms(t.joined_ms), ms(t.opened_ms), ms(t.first_delta_ms)];
    assert!([&[sealed], &session[..]].concat().is_sorted(), "{t:?}");

    tokio::time::sleep(Ctx::FIRST_DELTA_WAIT * 2).await;
    assert_eq!(platform.servers().wake_timings.len(), 1);
}

/// A wake reports the steps it reached: one that fails as it fails, and one
/// whose session opens with no delta a while after the open.
#[tokio::test(start_paused = true)]
async fn a_wake_reports_the_steps_it_reached() {
    for misattest in [true, false] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        platform.servers().misattest = misattest;
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        if !misattest {
            provisioned(&platform, 1).await;
            lexebot_up(&platform, &client, home);
            watch.until("online", online(home)).await;
            assert!(platform.servers().wake_timings.is_empty());
        }
        let reported = |s: &Servers| !s.wake_timings.is_empty();
        servers_hold(&platform, "the report", reported).await;

        let t = platform.servers().wake_timings[0].1.clone();
        assert!(t.attestation_ms.is_some(), "{t:?}");
        assert_eq!(t.verified_ms.is_some(), !misattest, "{t:?}");
        assert_eq!(t.opened_ms.is_some(), !misattest, "{t:?}");
        assert_eq!(t.first_delta_ms, None);
        tokio::time::sleep(Ctx::FIRST_DELTA_WAIT * 2).await;
        assert_eq!(platform.servers().wake_timings.len(), 1);
    }
}

/// A wake whose answer has its host ready provisions it with no read of the
/// desktop. An older backend's answer, without the host, has it read.
#[tokio::test(start_paused = true)]
async fn a_wake_answered_with_its_host_ready_reads_no_desktop() {
    for old_wake in [false, true] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        {
            let mut servers = platform.servers();
            servers.old_wake = old_wake;
            servers.place_after = Some(1);
        }
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        provisioned(&platform, 1).await;
        // The deposit check that the session's opening starts reads it too.
        let reads = platform.servers().desktop_reads.len();
        assert_eq!(reads > 0, old_wake, "{reads} reads");
        lexebot_up(&platform, &client, home);
        watch.until("online", online(home)).await;
    }
}

/// A starting home's session is tried again twice in the first 50 ms after
/// its first refusal, then at 50 ms, and twice as far apart each time, up
/// to 250 ms.
#[test]
fn tries_a_starting_home_twice_early_then_further_apart() {
    let at = (0..8).map(|retry| Ctx::start_retry_at(retry).as_micros());
    let early = [12_500, 25_000];
    let later = [50_000, 150_000, 350_000, 600_000, 850_000, 1_100_000];
    assert_eq!(at.collect::<Vec<_>>(), [&early[..], &later[..]].concat());
}

/// A wake of a cloud home whose session is open changes nothing: lexe.bot
/// isn't asked to wake it, and nothing is provisioned.
#[tokio::test(start_paused = true)]
async fn a_wake_of_an_online_home_changes_nothing() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    lexebot_up(&platform, &client, home);
    watch.until("online", state_is(home, ONLINE)).await;

    let wakes = platform.servers().wakes;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    let servers = platform.servers();
    assert_eq!(servers.wakes, wakes);
    assert!(servers.provisioned.is_empty());
}

/// A wake under way when the home's session opens, as a home up already,
/// ends there. Once the home then sleeps, it shows asleep: not online, nor
/// failed to start.
#[tokio::test(start_paused = true)]
async fn a_home_that_sleeps_after_its_wake_found_it_up_shows_asleep() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wakes = platform.servers().wakes;
    {
        let mut servers = platform.servers();
        servers.place_after = Some(u32::MAX);
        servers.old_wake = true;
    }
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    servers_hold(&platform, "the wake", |s| s.wakes > wakes).await;
    lexebot_up(&platform, &client, home);
    watch.until("online", state_is(home, ONLINE)).await;

    // The deposit check that the session's opening starts reads the desktop
    // too, so the host is placed only once that check is done. The next
    // read is then the wake's, which finds the session open.
    poll_until("the opening's check", async || {
        client.inner().read(|state| {
            let account = &state.session.account().unwrap().state;
            account.deposit_check.working.is_none()
        })
    })
    .await;
    platform.servers().placing = 1;
    servers_hold(&platform, "placed", |s| s.placing == 0).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    platform.servers().lexebots.remove(&home);
    watch
        .until("asleep", state_is(home, HomeState::Asleep))
        .await;
    assert!(platform.servers().provisioned.is_empty());
}

/// A wake whose computer goes to sleep before its host is ready, and before
/// the wake knows the host boots, ends at the next read of the desktop,
/// whether it reads asleep or going to sleep: the home shows asleep, never
/// failed, and nothing more is asked. The next wake then runs as its own.
#[tokio::test(start_paused = true)]
async fn a_sleep_during_a_wake_ends_it() {
    for sleeping_reads in [0, 1] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        let wakes = platform.servers().wakes;
        {
            let mut servers = platform.servers();
            servers.place_after = Some(u32::MAX);
            servers.old_wake = true;
        }
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        watch.until("waking", waking(home)).await;

        let reads = sleep_in_the_wake(&platform, sleeping_reads).await;
        let shown = shown_until(&mut watch, home, asleep).await;
        assert!(!shown.iter().any(failed), "{sleeping_reads}: {shown:?}");
        assert_eq!(platform.servers().desktop_reads.len(), reads + 1);
        tokio::time::sleep(Duration::from_secs(10)).await;
        {
            let servers = platform.servers();
            assert_eq!(servers.desktop_reads.len(), reads + 1);
            assert_eq!(servers.wakes, wakes + 1);
        }

        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        provisioned(&platform, 1).await;
        assert_eq!(platform.servers().wakes, wakes + 2);
    }
}

/// A wake that joined one its computer's sleep ended runs after it, as its
/// own wake: lexe.bot is asked once more, and the home comes online. So
/// does a routine's, which makes no computer.
#[tokio::test(start_paused = true)]
async fn a_wake_that_joined_one_a_sleep_ended_runs() {
    for routine in [false, true] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        let wakes = platform.servers().wakes;
        {
            let mut servers = platform.servers();
            servers.place_after = Some(u32::MAX);
            servers.old_wake = true;
        }
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        watch.until("waking", waking(home)).await;
        client.dispatch(match routine {
            false => Intent::Wake {
                home: home.to_string(),
            },
            true => Intent::SaveRoutine {
                id: None,
                home: home.to_string(),
                schedule: ScheduleView::At {
                    at: 4_000_000_000_000,
                },
                prompt: "Water the plants".to_owned(),
                name: None,
                posts: Some(RoutineChatView::Fresh),
                enabled: true,
                auto: false,
            },
        });

        sleep_in_the_wake(&platform, 0).await;
        provisioned(&platform, 1).await;
        lexebot_up(&platform, &client, home);
        watch.until("online", online(home)).await;
        assert_eq!(platform.servers().wakes, wakes + 2, "{routine}");
    }
}

/// A hold of an account out of credit during a wake sleeps its computer,
/// though its host boots: the home shows asleep, not failed, and the
/// account out of credit. A wake then fails for want of credit, as one of a
/// home asleep all along does.
#[tokio::test(start_paused = true)]
async fn a_hold_during_a_wake_shows_the_home_asleep() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().place_after = Some(u32::MAX);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    watch.until("waking", waking(home)).await;

    platform.servers().spendable_micro = Some(0);
    sleep_in_the_wake(&platform, 0).await;
    let shown = shown_until(&mut watch, home, asleep).await;
    assert!(!shown.iter().any(failed), "{shown:?}");
    watch.until("out of credit", out_of_credit(true)).await;

    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let refused = |state: &HomeState| {
        matches!(
            state,
            HomeState::Failed { error } if error.kind == ErrorKind::NoCredit
        )
    };
    shown_until(&mut watch, home, refused).await;
}

/// A wake whose desktop stays waking without a ready host fails once it
/// has waited 5 minutes, and shows waking until then, for a host to boot
/// by the end.
#[tokio::test(start_paused = true)]
async fn a_wake_whose_host_never_readies_times_out() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().place_after = Some(u32::MAX);
    let limit = Duration::from_secs(5 * 60);
    let asked = tokio::time::Instant::now();
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    watch.until("waking", waking(home)).await;

    // A wake that failed sooner has its failure queued by now, so the wait
    // for it ends at once, short of the limit.
    tokio::time::sleep(limit - Duration::from_secs(10)).await;
    let timed_out = HomeState::Failed {
        error: ErrorView::new(
            ErrorKind::Other,
            "Cloud's server took too long to start",
        ),
    };
    let shown = shown_until(&mut watch, home, |s| *s == timed_out).await;
    let waited = asked.elapsed();
    assert!(waited >= limit, "Failed after {waited:?}");
    let is_waking = |s: &HomeState| matches!(s, HomeState::Waking { .. });
    assert!(shown[..shown.len() - 1].iter().all(is_waking), "{shown:?}");
    let booting = HomeState::Waking {
        step: WakeStep::Booting,
    };
    assert_eq!(shown[shown.len() - 2..], [booting, timed_out]);
}

/// A wake whose host boots shows so until the host is ready, then the
/// steps that follow: from the wake's answer, if it says the host isn't
/// ready; else, as an older backend's answer says nothing of the host, from
/// the first read 10 s or more after the wake was asked for that finds it
/// not ready.
#[tokio::test(start_paused = true)]
async fn a_wake_whose_host_boots_says_so_until_it_is_ready() {
    for old_wake in [false, true] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        {
            let mut servers = platform.servers();
            servers.place_after = Some(30);
            servers.old_wake = old_wake;
        }
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });

        let booting = HomeState::Waking {
            step: WakeStep::Booting,
        };
        let reads_by_then = std::cell::OnceCell::new();
        let shown = shown_until(&mut watch, home, |state| {
            if *state == booting {
                reads_by_then
                    .get_or_init(|| platform.servers().desktop_reads.clone());
            }
            *state == STARTING
        })
        .await;
        let steps = [
            WakeStep::Placing,
            WakeStep::Booting,
            WakeStep::Verifying,
            WakeStep::Provisioning,
            WakeStep::Starting,
        ];
        assert_eq!(wake_steps(&shown), steps, "{old_wake}: {shown:?}");

        // Shown at the answer, before a second read, or else at the first
        // read 10 s past the ask.
        let reads = reads_by_then.into_inner().unwrap();
        if !old_wake {
            assert!(reads.len() <= 1, "{reads:?}");
            continue;
        }
        let past = platform.servers().wake_times[0] + 10_000;
        let &[.., before, read] = reads.as_slice() else {
            panic!("{reads:?}");
        };
        assert!(before < past && past <= read, "{past}: {reads:?}");
    }
}

/// A wake whose host is ready within 10 s of the wake's ask never shows
/// that it waits for a host to boot: ready by the wake's answer, which came
/// 3 s or 11 s after the ask, or, as an older backend's answer says nothing
/// of the host, at a read 7 s after the ask.
#[tokio::test(start_paused = true)]
async fn a_wake_whose_host_is_ready_early_never_boots() {
    for (place_after, answer_after, old_wake) in
        [(1, 3, false), (1, 11, false), (15, 0, true)]
    {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        {
            let mut servers = platform.servers();
            servers.place_after = Some(place_after);
            servers.old_wake = old_wake;
            servers.hold_wakes = true;
        }
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        tokio::time::sleep(Duration::from_secs(answer_after)).await;
        platform.servers().hold_wakes = false;

        let shown = shown_until(&mut watch, home, |s| *s == STARTING).await;
        let steps = wake_steps(&shown);
        assert_eq!(steps, UNBOOTED, "{place_after}: {shown:?}");
    }
}

/// A wake tried again at its first step counts its 10 s from the try that
/// was taken: one whose host is ready 9.5 s after that try never shows
/// that it waits for a host to boot, though its first try took 1.9 s to
/// fail, so the host was ready over 10 s after it. The answer, as an older
/// backend's, says nothing of the host.
#[tokio::test(start_paused = true)]
async fn a_wake_tried_again_counts_from_the_try_taken() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    {
        let mut servers = platform.servers();
        servers.fail_wakes = vec![cloud_failed()];
        servers.place_after = Some(20);
        servers.old_wake = true;
        servers.hold_wakes = true;
    }
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    tokio::time::sleep(Duration::from_millis(1_900)).await;
    platform.servers().hold_wakes = false;

    let shown = shown_until(&mut watch, home, |s| *s == STARTING).await;
    assert_eq!(wake_steps(&shown), UNBOOTED, "{shown:?}");
    let tries = platform.servers().wake_times.clone();
    assert_eq!(tries.len(), 2, "{tries:?}");
    assert!(platform.now_ms() > tries[0] + 10_000, "{tries:?}");
}

/// A wake that makes the cloud home a computer counts its 10 s from the
/// wake's ask, after the make: one whose host is ready 7 s after the ask
/// never shows that it waits for a host to boot, though the make took 12 s.
/// The answer, as an older backend's, says nothing of the host.
#[tokio::test(start_paused = true)]
async fn a_wake_that_makes_a_computer_counts_from_its_ask() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().delete_desktop(DELETED_AT);
    poll_until("the deletion read", async || {
        client.inner().read(|state| {
            let account = state.session.account().expect("Unlocked");
            account.state.has_no_computer(&home)
        })
    })
    .await;
    {
        let mut servers = platform.servers();
        servers.place_after = Some(15);
        servers.old_wake = true;
        servers.hold_makes = true;
    }
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    tokio::time::sleep(Duration::from_secs(12)).await;
    platform.servers().hold_makes = false;

    let shown = shown_until(&mut watch, home, |s| *s == STARTING).await;
    assert_eq!(wake_steps(&shown), UNBOOTED, "{shown:?}");
    assert_eq!(platform.servers().makes, 1);
}

/// A wake whose computer goes to sleep while its new host boots fails, in
/// words, as lexe.cloud gave up on the host, whether its answer said the
/// host boots or reads past 10 s found the host not ready. A message sent
/// meanwhile waits on, as after any failed wake, until the user's next
/// wake.
#[tokio::test(start_paused = true)]
async fn a_sleep_while_the_host_boots_fails_the_wake() {
    for old_wake in [false, true] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        {
            let mut servers = platform.servers();
            servers.place_after = Some(u32::MAX);
            servers.old_wake = old_wake;
        }
        client.dispatch(Intent::Send {
            chat: None,
            text: "Hi".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        let booting = HomeState::Waking {
            step: WakeStep::Booting,
        };
        watch.until("booting", state_is(home, booting)).await;

        sleep_in_the_wake(&platform, 0).await;
        let unbooted = HomeState::Failed {
            error: ErrorView::host_never_started(),
        };
        watch
            .until("failed", state_is(home, unbooted.clone()))
            .await;
        let wakes = platform.servers().wakes;
        tokio::time::sleep(Duration::from_secs(60)).await;
        let waits = |w: &Watch| {
            let pending = w.chats.first().is_some_and(|c| c.pending);
            pending && state_is(home, unbooted.clone())(w)
        };
        watch.until("waiting", waits).await;
        assert_eq!(platform.servers().wakes, wakes, "{old_wake}");

        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        provisioned(&platform, 1).await;
    }
}

/// A wake whose computer lexe.cloud puts back to sleep, giving up on the
/// wake, fails in the words for its reason, whether or not the wake knew its
/// host boots, and whatever the credit, which the reason makes unneeded: no
/// host has room, or else the new host failed to start. A message sent
/// meanwhile waits on, as after any failed wake.
#[tokio::test(start_paused = true)]
async fn a_wake_lexe_cloud_gave_up_fails_for_its_reason() {
    let cases = [
        (WakeFailure::NoCapacity, ErrorView::no_host_room()),
        (WakeFailure::HostFailed, ErrorView::host_never_started()),
        (WakeFailure::Other, ErrorView::host_never_started()),
    ];
    for (failure, error) in cases {
        for old_wake in [false, true] {
            let (client, platform, mut watch) = signed_up().await;
            let home = *platform.servers().homes.keys().next().unwrap();
            {
                let mut servers = platform.servers();
                servers.place_after = Some(u32::MAX);
                servers.old_wake = old_wake;
            }
            client.dispatch(Intent::Send {
                chat: None,
                text: "Hi".to_owned(),
                model: None,
                effort: None,
                names_effort: false,
                attachments: Vec::new(),
                bot: None,
            });
            watch.until("waking", waking(home)).await;

            sleep_in_the_wake(&platform, 0).await;
            {
                let mut servers = platform.servers();
                servers.wake_failure = Some(failure);
                servers.spendable_micro = Some(0);
            }
            let failed = HomeState::Failed {
                error: error.clone(),
            };
            let waits = |w: &Watch| {
                let pending = w.chats.first().is_some_and(|c| c.pending);
                pending && state_is(home, failed.clone())(w)
            };
            watch
                .until(&format!("{failure:?}, {old_wake}"), waits)
                .await;
        }
    }
}

/// A reason left by an earlier wake fails no new one. A wake that finds the
/// computer going to sleep places nothing, so a read may then find it asleep
/// with the last wake's reason: the wake asks once more, which places it,
/// and the home starts.
#[tokio::test(start_paused = true)]
async fn an_earlier_wakes_reason_fails_no_new_wake() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wakes = platform.servers().wakes;
    {
        let mut servers = platform.servers();
        servers.sleeping_reads = 1;
        servers.wake_failure = Some(WakeFailure::NoCapacity);
    }
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    lexebot_up(&platform, &client, home);
    let shown = shown_until(&mut watch, home, |state| *state == ONLINE).await;
    assert!(!shown.iter().any(failed), "{shown:?}");
    assert_eq!(platform.servers().wakes, wakes + 2);
}

/// A wake that lexe.bot refuses as no host has room fails at once, in
/// words, and isn't tried again, as only waiting minutes helps. A message
/// sent meanwhile waits on, as after any failed wake.
#[tokio::test(start_paused = true)]
async fn a_wake_with_no_host_free_fails_at_once() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wakes = platform.servers().wakes;
    let words = "lexe.cloud: No host is free right now. Wake it again in a \
                 few minutes.";
    platform.servers().fail_wakes =
        vec![refused(503, BotErrorKind::NoHostCapacity, words)];

    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let no_room = HomeState::Failed {
        error: ErrorView::no_host_room(),
    };
    let waits = |w: &Watch| {
        let pending = w.chats.first().is_some_and(|c| c.pending);
        pending && state_is(home, no_room.clone())(w)
    };
    watch.until("failed", waits).await;
    // Long enough for every try a wake that may pass gets.
    tokio::time::sleep(Ctx::WAKE_RETRIES.iter().sum()).await;
    let servers = platform.servers();
    assert!(servers.fail_wakes.is_empty());
    assert_eq!(servers.wakes, wakes);
    drop(servers);
}

/// A wake fetches the host's attestation and its provision key while it
/// reads whether the tenant is provisioned already, and provisions it once
/// the read finds it isn't.
#[tokio::test(start_paused = true)]
async fn a_wake_reads_the_host_three_ways_at_once() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().hold_tenant_reads = true;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let read = |s: &Servers| {
        let answered = |end: &str| s.urls.iter().any(|u| route_ends(u, end));
        answered("/attest") && answered("/provision/key")
    };
    servers_hold(&platform, "the host's reads", read).await;
    assert!(platform.servers().provisioned.is_empty());

    platform.servers().hold_tenant_reads = false;
    let starting = HomeState::Waking {
        step: WakeStep::Starting,
    };
    shown_until(&mut watch, home, |s| *s == starting).await;
    assert_eq!(platform.servers().provisioned.len(), 1);
}

/// A wake whose host's attestation is slow sends the host nothing until
/// the attestation is verified, though the tenant was read and the key
/// fetched.
#[tokio::test(start_paused = true)]
async fn a_wake_sends_the_host_nothing_until_it_is_attested() {
    let (client, platform, _watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().hold_attestations = true;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let read = |s: &Servers| {
        let answered = |end: &str| s.urls.iter().any(|u| route_ends(u, end));
        answered("/tenant") && answered("/provision/key")
    };
    servers_hold(&platform, "the tenant and the key", read).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!sent_the_host_secret(&platform.servers()));

    platform.servers().hold_attestations = false;
    provisioned(&platform, 1).await;
}

/// A host that fails its attestation, or whose provision key its attested
/// key didn't sign, fails the wake, and is sent nothing.
#[tokio::test(start_paused = true)]
async fn a_host_that_fails_a_check_is_sent_nothing() {
    for misattest in [true, false] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        {
            let mut servers = platform.servers();
            servers.misattest = misattest;
            servers.other_key_signs = !misattest;
        }
        client.dispatch(Intent::Wake {
            home: home.to_string(),
        });
        let shown = shown_until(&mut watch, home, failed).await;
        let Some(HomeState::Failed { error }) = shown.last() else {
            unreachable!("Failed");
        };
        let refusal = match misattest {
            true => "failed a check",
            false => "Not sealing to the host",
        };
        assert!(error.message.contains(refusal), "{}", error.message);
        assert!(!sent_the_host_secret(&platform.servers()));
    }
}

/// The relay cannot suppress verification by reporting a running tenant.
#[tokio::test(start_paused = true)]
async fn a_running_tenant_still_needs_a_verified_desktop() {
    let (client, platform, mut watch) = signed_up().await;
    let home = cloud_home(&platform).await;
    {
        let mut servers = platform.servers();
        servers.tenant = Some(ContainerState::Running);
        servers.hold_attestations = true;
    }
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    servers_hold(&platform, "status and outstanding check", |s| {
        s.held.iter().any(|u| route_ends(u, "/attest"))
            && s.urls.iter().any(|u| route_ends(u, "/tenant"))
    })
    .await;
    {
        let mut servers = platform.servers();
        servers.misattest = true;
        servers.hold_attestations = false;
    }
    let shown = shown_until(&mut watch, home, failed).await;
    let Some(HomeState::Failed { error }) = shown.last() else {
        panic!("Expected a failed check");
    };
    assert!(error.message.contains("failed a check"), "{error:?}");
    assert!(!sent_the_host_secret(&platform.servers()));
    assert!(!knows_disk(&platform).await);
}

/// Whether `url` is of a request to a route that ends `end`.
fn route_ends(url: &str, end: &str) -> bool {
    url.split('?').next().unwrap().ends_with(end)
}

/// Whether the relay was sent a sealed provisioning for the host.
fn sent_the_host_secret(servers: &Servers) -> bool {
    servers.urls.iter().any(|u| route_ends(u, "/provision"))
}

/// A wake that finds the desktop going to sleep wakes nothing, so it asks
/// again once the desktop is asleep, and the home comes online, never
/// showing asleep or failed.
#[tokio::test(start_paused = true)]
async fn a_wake_that_finds_its_computer_going_to_sleep_asks_again() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wakes = platform.servers().wakes;
    platform.servers().sleeping_reads = 3;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    watch.until("waking", waking(home)).await;

    provisioned(&platform, 1).await;
    lexebot_up(&platform, &client, home);
    let up = |state: &HomeState| matches!(state, HomeState::Online { .. });
    let shown = shown_until(&mut watch, home, up).await;
    assert!(!shown.iter().any(|s| failed(s) || asleep(s)), "{shown:?}");
    let servers = platform.servers();
    assert_eq!(servers.wakes, wakes + 2);
    assert_eq!(servers.provisioned.len(), 1);
}

/// A cloud home whose host was ready by its wake's answer, and whose
/// computer goes to sleep while it starts, before its session opens, shows
/// asleep, not failed to start.
#[tokio::test(start_paused = true)]
async fn a_home_that_sleeps_while_it_starts_shows_asleep() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    provisioned(&platform, 1).await;
    let starting = HomeState::Waking {
        step: WakeStep::Starting,
    };
    watch.until("starting", state_is(home, starting)).await;

    platform.servers().asleep = true;
    let shown = shown_until(&mut watch, home, asleep).await;
    assert!(!shown.iter().any(failed), "{shown:?}");
}

/// Puts the cloud home's computer to sleep during the wake under way, whose
/// host is never ready, once that wake read the desktop: asleep at once, or
/// after `sleeping_reads` reads that find it going to sleep. A wake after
/// places it at once. Returns how many reads the desktop had by then.
async fn sleep_in_the_wake(
    platform: &TestPlatform,
    sleeping_reads: u32,
) -> usize {
    // Each of the wake's reads counts `placing` down from `u32::MAX`.
    let read = |s: &Servers| (1..u32::MAX).contains(&s.placing);
    servers_hold(platform, "a read", read).await;
    let mut servers = platform.servers();
    servers.place_after = None;
    servers.asleep = sleeping_reads == 0;
    servers.sleeping_reads = sleeping_reads;
    servers.desktop_reads.len()
}

/// Has each wake's host ready at its second read of the desktop, with an
/// answer that says nothing of the host, as an older backend's.
fn readied_by_reads(platform: &TestPlatform) {
    let mut servers = platform.servers();
    servers.place_after = Some(2);
    servers.old_wake = true;
}

/// Whether `home` shows a step of a wake.
fn waking(home: HomeId) -> impl Fn(&Watch) -> bool {
    move |w| {
        let shown = w.homes.iter().find(|h| h.id == home.to_string());
        matches!(shown.map(|h| &h.state), Some(HomeState::Waking { .. }))
    }
}

fn asleep(state: &HomeState) -> bool {
    *state == HomeState::Asleep
}

fn failed(state: &HomeState) -> bool {
    matches!(state, HomeState::Failed { .. })
}

/// The steps of a wake whose host was up.
const UNBOOTED: [WakeStep; 4] = [
    WakeStep::Placing,
    WakeStep::Verifying,
    WakeStep::Provisioning,
    WakeStep::Starting,
];

/// The steps of a wake among `shown`, a home's states.
fn wake_steps(shown: &[HomeState]) -> Vec<WakeStep> {
    let step = |state: &HomeState| match state {
        HomeState::Waking { step } => Some(*step),
        _ => None,
    };
    shown.iter().filter_map(step).collect()
}

/// Applies updates until `home` shows a state `done` holds for, and returns
/// what it showed on the way, that state last.
async fn shown_until(
    watch: &mut Watch,
    home: HomeId,
    done: impl Fn(&HomeState) -> bool,
) -> Vec<HomeState> {
    let shown = std::cell::RefCell::new(Vec::<HomeState>::new());
    watch
        .until("the home's state", |w| {
            let home = w.homes.iter().find(|h| h.id == home.to_string());
            let Some(state) = home.map(|h| &h.state) else {
                return false;
            };
            let mut shown = shown.borrow_mut();
            if shown.last() != Some(state) {
                shown.push(state.clone());
            }
            done(state)
        })
        .await;
    shown.into_inner()
}

/// A wake asked for while another runs joins it, and runs after it when
/// that one fails.
#[tokio::test(start_paused = true)]
async fn a_wake_asked_during_one_that_fails_runs_after_it() {
    let (client, platform, _watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wake = || Intent::Wake {
        home: home.to_string(),
    };
    let wakes = platform.servers().wakes;
    let no_slot = ErrorResponse {
        code: HostdErrorKind::NoFreeSlot.code(),
        msg: "No free slot".to_owned(),
        data: None,
    };
    platform.servers().refuse_provision = Some((503, no_slot));
    // The first wake's reads keep it running for the next to join.
    readied_by_reads(&platform);

    client.dispatch(wake());
    servers_hold(&platform, "the first wake", |s| s.wakes == wakes + 1).await;
    client.dispatch(wake());
    servers_hold(&platform, "the next wake", |s| s.wakes == wakes + 2).await;
    platform.servers().refuse_provision = None;
    provisioned(&platform, 1).await;
}

/// lexe.bot's answer to a wake that lexe.cloud failed, which may pass.
fn cloud_failed() -> (u16, ErrorResponse) {
    let msg = "lexe.cloud: General server error";
    refused(503, BotErrorKind::Connect, msg)
}

/// A wake that lexe.cloud fails twice is tried again until it is taken: the
/// home that a send waits on comes up, and never shows the wake failed.
#[tokio::test(start_paused = true)]
async fn a_wake_that_fails_for_a_while_is_tried_again() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wakes = platform.servers().wakes;
    platform.servers().fail_wakes = vec![cloud_failed(); 2];

    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    provisioned(&platform, 1).await;
    lexebot_up(&platform, &client, home);
    let shown = shown_until(&mut watch, home, |state| *state == ONLINE).await;
    assert!(!shown.iter().any(failed), "{shown:?}");
    let servers = platform.servers();
    assert!(servers.fail_wakes.is_empty());
    assert_eq!(servers.wakes, wakes + 1);
}

/// A wake that lexe.cloud keeps failing shows that it failed, with why,
/// only once its tries are spent: one, and one after each of its waits.
#[tokio::test(start_paused = true)]
async fn a_wake_that_keeps_failing_shows_it_after_its_tries() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let fails = 100;
    platform.servers().fail_wakes = vec![cloud_failed(); fails];

    let began = platform.now_ms();
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let shown = shown_until(&mut watch, home, failed).await;
    let waited = Duration::from_millis(platform.now_ms() - began);
    // Each wait is at least half its schedule's.
    let waits = Ctx::WAKE_RETRIES;
    let least = waits.iter().sum::<Duration>() / 2;
    assert!(waited >= least, "{waited:?}: {shown:?}");
    let tries = fails - platform.servers().fail_wakes.len();
    assert_eq!(tries, waits.len() + 1);
    let Some(HomeState::Failed { error }) = shown.last() else {
        unreachable!("Shown until failed");
    };
    assert!(error.message.contains("can't be reached"), "{error:?}");
}

/// A wake whose tries are slow to fail starts none later than
/// [`Ctx::WAKE_RETRY_FOR`] after its first, but tries once more then after
/// a failure just before it.
#[tokio::test(start_paused = true)]
async fn a_wake_slow_to_fail_tries_last_by_its_bound() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    platform.servers().fail_wakes = vec![cloud_failed(); 100];

    // Four tries fail at once, and the fifth just before the bound, which
    // one of the longest waits follows.
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let tried = async || platform.servers().wake_times.len() >= 4;
    poll_until("four tries", tried).await;
    let began = {
        let mut servers = platform.servers();
        assert_eq!(servers.wake_times.len(), 4);
        servers.hold_wakes = true;
        servers.wake_times[0]
    };
    let bound = began + Ctx::WAKE_RETRY_FOR.as_millis() as u64;
    let hold = (bound - 50).saturating_sub(platform.now_ms());
    tokio::time::sleep(Duration::from_millis(hold)).await;
    platform.servers().hold_wakes = false;

    shown_until(&mut watch, home, failed).await;
    let times = platform.servers().wake_times.clone();
    assert_eq!(times.len(), 6, "{times:?}");
    assert!(times[5] < bound + 50, "Bound {bound}: {times:?}");
}

/// A wake that a host refuses as busy, `AtCapacity`, is tried again until
/// it is taken: the home that a send waits on comes up, and never shows
/// the wake failed.
#[tokio::test(start_paused = true)]
async fn a_wake_a_busy_host_refuses_is_tried_again() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let busy = ErrorResponse {
        code: HostdErrorKind::AtCapacity.code(),
        msg: "Busy; retry later".to_owned(),
        data: None,
    };
    platform.servers().refuse_provision = Some((503, busy));

    client.dispatch(Intent::Send {
        chat: None,
        text: "Hi".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let refused = async || {
        let servers = platform.servers();
        servers
            .urls
            .iter()
            .any(|url| url.ends_with("/provision/key"))
    };
    poll_until("a refused provision", refused).await;
    platform.servers().refuse_provision = None;
    provisioned(&platform, 1).await;
    lexebot_up(&platform, &client, home);
    let shown = shown_until(&mut watch, home, |state| *state == ONLINE).await;
    assert!(!shown.iter().any(failed), "{shown:?}");
}

/// A wake that lexe.cloud refuses for the account shows that at once, and
/// isn't tried again.
#[tokio::test(start_paused = true)]
async fn a_refused_wake_shows_it_at_once() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wakes = platform.servers().wakes;
    let frozen = "lexe.cloud: This account is frozen";
    platform.servers().fail_wakes =
        vec![refused(502, BotErrorKind::Cloud, frozen)];

    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let shown = shown_until(&mut watch, home, failed).await;
    let Some(HomeState::Failed { error }) = shown.last() else {
        unreachable!("Shown until failed");
    };
    assert_eq!(error.message, frozen);
    // Long enough for every try a wake that may pass gets.
    tokio::time::sleep(Ctx::WAKE_RETRIES.iter().sum()).await;
    let servers = platform.servers();
    assert!(servers.fail_wakes.is_empty());
    assert_eq!(servers.wakes, wakes);
}

/// Focus on a cloud home that this client's wake left starting wakes it no
/// more, and its session opens once `lexebot` is up.
#[tokio::test(start_paused = true)]
async fn focus_leaves_a_woken_home_to_start() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let wakes = platform.servers().wakes;
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let starting = HomeState::Waking {
        step: WakeStep::Starting,
    };
    watch.until("starting", state_is(home, starting)).await;

    client.dispatch(Intent::Focus { chat: None });
    tokio::time::sleep(Duration::from_millis(300)).await;
    lexebot_up(&platform, &client, home);
    watch.until("online", online(home)).await;
    let servers = platform.servers();
    assert_eq!(servers.wakes, wakes + 1);
    assert_eq!(servers.provisioned.len(), 1);
}

/// The cloud home's session is ready, as its `lexebot` is up.
const STARTING: HomeState = HomeState::Waking {
    step: WakeStep::Starting,
};

const ONLINE: HomeState = HomeState::Online {
    computer: ComputerView::Ready,
};

/// Whether `home` shows `state`.
fn state_is(home: HomeId, state: HomeState) -> impl Fn(&Watch) -> bool {
    move |w| {
        let found = w.homes.iter().find(|h| h.id == home.to_string());
        found.is_some_and(|found| found.state == state)
    }
}

/// Brings `home`'s `lexebot` up, unpaired, as a cloud home's is.
fn lexebot_up(platform: &TestPlatform, client: &Client, home: HomeId) {
    lexebot_greets(platform, client, home, FakeLexebot::greeting());
}

/// Brings `home`'s `lexebot` up, unpaired, greeting each session with
/// `greeting`.
fn lexebot_greets(
    platform: &TestPlatform,
    client: &Client,
    home: HomeId,
    greeting: Vec<ToClient>,
) {
    let writer = Writer::of(client);
    platform.servers().lexebots.insert(
        home,
        FakeLexebot {
            psk: writer.agent.derive_session_psk(&home),
            config: HomeSessionConfig {
                home,
                account_pk: *writer.account_key.public_key(),
                paired: None,
            },
            code: None,
            received: Arc::default(),
            sends: Arc::default(),
            greeting,
            answer: None,
        },
    );
}

/// A home online hears `typing` once after each focus or send, however many
/// keystrokes the UI reports, and nothing of a click in the composer. Neither
/// wakes it.
#[tokio::test(start_paused = true)]
async fn sends_typing_once_per_focus_or_send() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let chat = a_chat(&client, &platform, &mut watch, home).await;
    let (received, _) = lexebot_heard(&platform, &client, home);
    watch.until("online", online(home)).await;
    let wakes = platform.servers().wakes;

    let id = Some(chat.to_string());
    let typing = || client.dispatch(Intent::Typing { chat: id.clone() });
    client.dispatch(Intent::Focus { chat: id.clone() });
    typing();
    client.dispatch(Intent::Tap { chat: id.clone() });
    typing();
    client.dispatch(Intent::Send {
        chat: id.clone(),
        text: "Sent".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    typing();
    typing();
    let expected = [
        ToHome::Focus { chat: Some(chat) },
        ToHome::Typing { chat },
        ToHome::Typing { chat },
    ];
    poll_until("messages", async || {
        received.lock().unwrap().len() >= expected.len()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(*received.lock().unwrap(), expected);
    assert_eq!(platform.servers().wakes, wakes);
}

/// A keystroke in the composer of a home that fell asleep under its focus
/// wakes it again, once however many keystrokes follow during the wake. The
/// home's cache went cold in its sleep, so it hears `typing` once more as its
/// session opens, though the user typed before.
#[tokio::test(start_paused = true)]
async fn a_keystroke_wakes_a_home_asleep_under_focus() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let chat = a_chat(&client, &platform, &mut watch, home).await;
    let id = Some(chat.to_string());
    asleep_under_focus(&client, &platform, &mut watch, home, Some(chat)).await;

    // Keystrokes as the wake starts, and while the server holds it.
    let wakes = platform.servers().wakes;
    platform.servers().hold_wakes = true;
    let typing = || client.dispatch(Intent::Typing { chat: id.clone() });
    for _ in 0..5 {
        typing();
    }
    watch.until("waking", waking(home)).await;
    for _ in 0..5 {
        typing();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    platform.servers().hold_wakes = false;

    servers_hold(&platform, "the wake", |s| s.wakes > wakes).await;
    let (received, _) = lexebot_heard(&platform, &client, home);
    watch.until("online", online(home)).await;
    poll_until("typing", async || !received.lock().unwrap().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(*received.lock().unwrap(), [ToHome::Typing { chat }]);
    assert_eq!(platform.servers().wakes, wakes + 1);
}

/// A click in the focused composer of a home that fell asleep under that
/// focus wakes it again. The home's cache went cold in its sleep, so a
/// keystroke during the wake sends `typing` once more as its session opens,
/// though the user typed before.
#[tokio::test(start_paused = true)]
async fn a_click_wakes_a_home_asleep_under_focus() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let chat = a_chat(&client, &platform, &mut watch, home).await;
    let id = Some(chat.to_string());
    asleep_under_focus(&client, &platform, &mut watch, home, Some(chat)).await;

    let wakes = platform.servers().wakes;
    client.dispatch(Intent::Tap { chat: id.clone() });
    watch.until("waking", waking(home)).await;
    client.dispatch(Intent::Typing { chat: id });

    servers_hold(&platform, "the wake", |s| s.wakes > wakes).await;
    let (received, _) = lexebot_heard(&platform, &client, home);
    watch.until("online", online(home)).await;
    poll_until("typing", async || !received.lock().unwrap().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(*received.lock().unwrap(), [ToHome::Typing { chat }]);
    assert_eq!(platform.servers().wakes, wakes + 1);
}

/// A keystroke or a click in a new chat's composer wakes the home new chats
/// go to, once it fell asleep under that composer's focus.
#[tokio::test(start_paused = true)]
async fn a_new_chats_composer_wakes_the_home_new_chats_go_to() {
    for intent in [Intent::Typing { chat: None }, Intent::Tap { chat: None }] {
        let (client, platform, mut watch) = signed_up_with_credit().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        asleep_under_focus(&client, &platform, &mut watch, home, None).await;

        let wakes = platform.servers().wakes;
        client.dispatch(intent);
        servers_hold(&platform, "the wake", |s| s.wakes == wakes + 1).await;
    }
}

/// A chat that `home` wrote, once it shows.
async fn a_chat(
    client: &Client,
    platform: &TestPlatform,
    watch: &mut Watch,
    home: HomeId,
) -> ChatId {
    let writer = Writer::of(client);
    let chat = ChatId::from_rng(&mut SysRng::new());
    let body = Body::Chat {
        chat,
        home,
        title: "Typed in".to_owned(),
        model: None,
        effort: None,
        level: None,
        re: None,
    };
    writer.write(&mut platform.servers(), home.into(), body);
    let id = chat.to_string();
    watch
        .until("the chat", |w| w.chats.iter().any(|c| c.id == id))
        .await;
    chat
}

/// Focuses the composer in `chat`, or a new chat's, which wakes cloud home
/// `home`, then puts its computer to sleep under that focus. In a chat, the
/// user types before, which spends the focus's `typing`.
async fn asleep_under_focus(
    client: &Client,
    platform: &TestPlatform,
    watch: &mut Watch,
    home: HomeId,
    chat: Option<ChatId>,
) {
    let wakes = platform.servers().wakes;
    readied_by_reads(platform);
    let id = chat.map(|chat| chat.to_string());
    client.dispatch(Intent::Focus { chat: id.clone() });
    servers_hold(platform, "the focus's wake", |s| s.wakes > wakes).await;
    let (received, _) = lexebot_heard(platform, client, home);
    watch.until("online", online(home)).await;
    if let Some(chat) = chat {
        client.dispatch(Intent::Typing { chat: id });
        let typed = [ToHome::Typing { chat }];
        poll_until("typing", async || *received.lock().unwrap() == typed).await;
    }

    // The wake's host is placed, and the wake finds the session open.
    servers_hold(platform, "placed", |s| s.placing == 0).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    {
        let mut servers = platform.servers();
        servers.lexebots.remove(&home);
        servers.asleep = true;
    }
    watch
        .until("asleep", state_is(home, HomeState::Asleep))
        .await;
}

/// Brings `home`'s `lexebot` up; returns what its sessions receive, and
/// what they are to send.
#[allow(clippy::type_complexity)]
fn lexebot_heard(
    platform: &TestPlatform,
    client: &Client,
    home: HomeId,
) -> (Arc<Mutex<Vec<ToHome>>>, Arc<Mutex<Vec<ToClient>>>) {
    lexebot_up(platform, client, home);
    let servers = platform.servers();
    let lexebot = &servers.lexebots[&home];
    (lexebot.received.clone(), lexebot.sends.clone())
}

/// Whether `home` shows online.
fn online(home: HomeId) -> impl Fn(&Watch) -> bool {
    move |w| {
        let shown = w.homes.iter().find(|h| h.id == home.to_string());
        matches!(shown.map(|h| &h.state), Some(HomeState::Online { .. }))
    }
}

/// What `home` can connect, and the flow this device runs on it.
fn home_connect(w: &Watch, home: HomeId) -> Option<&HomeConnectView> {
    let shown = w.homes.iter().find(|h| h.id == home.to_string());
    shown.map(|home| &home.connect)
}

/// Waits until `received` holds `len` messages that connect; returns them.
async fn connect_messages(
    received: &Mutex<Vec<ToHome>>,
    len: usize,
) -> Vec<ToHome> {
    let connecting = || {
        let received = received.lock().unwrap();
        let connecting = received.iter().filter(|message| {
            matches!(
                message,
                ToHome::Connect { .. } | ToHome::ConnectCancel { .. }
            )
        });
        connecting.cloned().collect::<Vec<_>>()
    };
    poll_until("connect messages", async || connecting().len() >= len).await;
    connecting()
}

/// A flow is this device's own: a home's messages about another change
/// nothing. One asked for while its home is out of reach, which can connect
/// what the account says until it says, starts once the home's session
/// opens; it opens with a link that no `Debug` shows, and ends as the home
/// says. Dismissed while it runs, once sent, it is cancelled.
#[tokio::test(start_paused = true)]
async fn connects_a_home_by_its_own_flow() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let connect = || Intent::Connect {
        home: cloud.to_string(),
        provider: ConnectionProvider::Google,
        grants: vec![Grant::Mail],
        opening: None,
        first_chat_model: None,
        first_chat_effort: None,
        first_chat_names_effort: false,
    };
    let flow = |w: &Watch| {
        let flow = home_connect(w, cloud)?.flow.as_ref()?;
        Some(flow.state.clone())
    };
    let can = |w: &Watch| {
        let can = home_connect(w, cloud)?.can.as_ref()?;
        let ConnectableView::Ready { providers } = can else {
            return None;
        };
        Some(providers.iter().map(|p| p.provider).collect::<Vec<_>>())
    };
    let connectable =
        |providers: &[ConnectionProvider]| Some(providers.to_vec());

    let both = [ConnectionProvider::Google, ConnectionProvider::Microsoft];
    watch
        .until("the account's", |w| can(w) == connectable(&both))
        .await;
    client.dispatch(connect());
    let starting = Some(ConnectState::Starting);
    watch.until("starting", |w| flow(w) == starting).await;
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    let started = connect_messages(&received, 1).await;
    let [
        ToHome::Connect {
            flow: id,
            provider: WireProvider::Google,
            grants,
        },
    ] = started.as_slice()
    else {
        panic!("One flow: {started:?}");
    };
    assert_eq!(*grants, [WireGrant::Mail]);

    let url = "https://accounts.google.invalid/authorize?state=1";
    let other = ConnectFlowId::from_array([7; 16]);
    let ready = ConnectionsState::ready(vec![WireProvider::Google], Vec::new());
    let failed = ConnectOutcome::Failed {
        why: "Not this device's".to_owned(),
    };
    let connected = ConnectOutcome::Connected {
        connection: ConnectionId::from_array([1; 16]),
    };
    sends.lock().unwrap().extend([
        ToClient::Connections { state: ready },
        ToClient::ConnectOpen {
            flow: other,
            url: ConnectUrl::new("https://other.invalid/".to_owned()),
            expires_at: 1,
        },
        ToClient::ConnectEnded {
            flow: other,
            outcome: failed.clone(),
        },
        ToClient::ConnectOpen {
            flow: *id,
            url: ConnectUrl::new(url.to_owned()),
            expires_at: 2,
        },
    ]);
    let open = |w: &Watch| matches!(flow(w), Some(ConnectState::Open { .. }));
    watch.until("open", open).await;
    let Some(ConnectState::Open { link, expires_at }) = flow(&watch) else {
        unreachable!("Open");
    };
    assert_eq!((link.expose(), expires_at), (url, 2));
    assert_eq!(can(&watch), connectable(&[ConnectionProvider::Google]));
    let shown = format!("{:?}", watch.homes);
    assert!(!shown.contains(url), "{shown}");

    sends.lock().unwrap().extend([
        ToClient::ConnectEnded {
            flow: other,
            outcome: connected.clone(),
        },
        ToClient::ConnectEnded {
            flow: *id,
            outcome: connected,
        },
    ]);
    let done = Some(ConnectState::Connected);
    watch.until("connected", |w| flow(w) == done).await;

    // Dismissed once ended, a flow needs no cancel; while it runs, it does.
    let dismiss = || Intent::DismissConnection {
        home: cloud.to_string(),
    };
    client.dispatch(dismiss());
    watch.until("dismissed", |w| flow(w).is_none()).await;
    client.dispatch(connect());
    connect_messages(&received, 2).await;
    client.dispatch(dismiss());
    let messages = connect_messages(&received, 3).await;
    let [
        _,
        ToHome::Connect { flow: second, .. },
        ToHome::ConnectCancel { flow },
    ] = messages.as_slice()
    else {
        panic!("A flow, then its cancel: {messages:?}");
    };
    assert_eq!(second, flow);
    assert_ne!(second, id);
}

/// `disconnect` names a live connection of the home, and asks the home to
/// disconnect it in the log.
#[tokio::test(start_paused = true)]
async fn asks_a_home_to_disconnect() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let connection = Connection {
        id: ConnectionId::from_array([1; 16]),
        home: cloud,
        provider: WireProvider::Microsoft,
        address: "user@outlook.com".to_owned(),
        grants: vec![WireGrant::Calendar, WireGrant::Unknown],
        state: WireConnectionState::Connected,
    };
    let body = Body::Connection {
        connection: connection.clone(),
        re: None,
    };
    writer.write(&mut platform.servers(), cloud.into(), body);
    let shown = |w: &Watch| {
        let home = w.homes.iter().find(|h| h.id == cloud.to_string());
        home.map(|home| home.connections.clone())
            .unwrap_or_default()
    };
    watch
        .until("the connection", |w| !shown(w).is_empty())
        .await;
    let [view] = shown(&watch).try_into().unwrap();
    assert_eq!(view.grants, [Grant::Calendar]);
    let personal = "https://account.live.com/consent/Manage";
    assert_eq!(view.revoke_at.as_deref(), Some(personal));

    client.dispatch(Intent::Disconnect {
        home: cloud.to_string(),
        connection: ConnectionId::from_array([2; 16]).to_string(),
    });
    client.dispatch(Intent::Disconnect {
        home: cloud.to_string(),
        connection: view.id.clone(),
    });
    let asked = |s: &Servers| writer.read(s).pending(&cloud).count() == 1;
    servers_hold(&platform, "the disconnect", asked).await;
    let model = writer.read(&platform.servers());
    let pending = model.pending(&cloud).next().unwrap();
    let disconnect = Request::Disconnect {
        connection: connection.id,
    };
    assert_eq!(pending.request, disconnect);
    watch.until("the error", |w| w.errors.len() == 1).await;
    assert_eq!(watch.errors[0].message, "That connection doesn't exist");

    // Disconnected but not revoked, it shows, as the last disconnected.
    let gone = WireConnectionState::Disconnected { revoked: false };
    let body = Body::Connection {
        connection: Connection {
            state: gone,
            ..connection
        },
        re: Some(pending.re),
    };
    writer.write(&mut platform.servers(), cloud.into(), body);
    let disconnected = |w: &Watch| {
        shown(w).first().is_some_and(|view| {
            view.state == ConnectionState::Disconnected { revoked: false }
        })
    };
    watch.until("disconnected", disconnected).await;
}

/// Deleting the account disconnects each live connection first, once the
/// password is proven: a wrong one disconnects nothing. The notice names
/// those not revoked, by its home's word or for want of an answer, with
/// where to take their access away.
#[tokio::test(start_paused = true)]
async fn disconnects_before_deleting_the_account() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    lexebot_up(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    let writer = Writer::of(&client);
    let connection = |n: u8, provider, address: &str| Connection {
        id: ConnectionId::from_array([n; 16]),
        home: cloud,
        provider,
        address: address.to_owned(),
        grants: vec![WireGrant::Mail],
        state: WireConnectionState::Connected,
    };
    let connections = [
        connection(1, WireProvider::Google, "a@example.com"),
        connection(2, WireProvider::Microsoft, "b@outlook.com"),
        connection(3, WireProvider::Google, "c@example.com"),
    ];
    for connection in connections.clone() {
        let body = Body::Connection {
            connection,
            re: None,
        };
        writer.write(&mut platform.servers(), cloud.into(), body);
    }
    let shown = |w: &Watch| {
        let home = w.homes.iter().find(|h| h.id == cloud.to_string());
        home.map_or(0, |home| home.connections.len())
    };
    watch.until("the connections", |w| shown(w) == 3).await;

    client.dispatch(Intent::DeleteAccount {
        password: Secret::new("not the password"),
    });
    let wrong = ErrorView::new(ErrorKind::BadLogin, "Wrong password");
    let refused = AccountDeletion::Refused { error: wrong };
    watch
        .until("wrong", |w| deletion(w) == Some(&refused))
        .await;
    assert_eq!(writer.read(&platform.servers()).pending(&cloud).count(), 0);
    client.dispatch(Intent::DismissAccountDeletion);

    client.dispatch(Intent::DeleteAccount {
        password: Secret::new(PASSWORD),
    });
    let disconnecting = AccountDeletion::Disconnecting;
    watch
        .until("disconnecting", |w| deletion(w) == Some(&disconnecting))
        .await;
    let asked = |s: &Servers| writer.read(s).pending(&cloud).count() == 3;
    servers_hold(&platform, "the disconnects", asked).await;
    // The home revokes Google's first, can't revoke Microsoft's, and never
    // answers for the third.
    let model = writer.read(&platform.servers());
    let pending = model.pending(&cloud).cloned().collect::<Vec<_>>();
    for (answer, revoked) in pending.iter().zip([true, false]) {
        let Request::Disconnect { connection: id, .. } = answer.request else {
            panic!("A disconnect: {:?}", answer.request);
        };
        let found = connections.iter().find(|c| c.id == id).unwrap();
        let body = Body::Connection {
            connection: Connection {
                state: WireConnectionState::Disconnected { revoked },
                ..found.clone()
            },
            re: Some(answer.re),
        };
        writer.write(&mut platform.servers(), cloud.into(), body);
    }

    let at = |url: &str| Some(url.to_owned());
    let unrevoked = [
        (
            "b@outlook.com".to_owned(),
            at("https://account.live.com/consent/Manage"),
        ),
        (
            "c@example.com".to_owned(),
            at("https://myaccount.google.com/connections"),
        ),
    ];
    let notice = ErrorView::account_deleted_here(&unrevoked);
    assert!(notice.message.contains("from b@outlook.com at https://"));
    watch.until("deleted", forgotten(notice)).await;
}

/// A clear that failed as an account was deleted leaves its replica and
/// outbox on the device. The next account to sign in sees none of its
/// chats or homes, and sends none of its records.
#[tokio::test(start_paused = true)]
async fn shows_and_sends_nothing_a_failed_clear_left() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);

    // The other account, signed out of as it should be.
    sign_up(&client, &mut watch).await;
    let other = *platform.servers().accounts.keys().next().unwrap();
    log_holds(&platform, other, 1).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;

    // This account: a chat synced, then one the server doesn't take, then
    // its deletion, whose clear fails.
    sign_up(&client, &mut watch).await;
    let (this, home) = platform
        .servers()
        .owners
        .iter()
        .find(|(_, owner)| **owner != other)
        .map(|(home, owner)| (*owner, *home))
        .unwrap();
    watch.until("this account's home", shows(home)).await;
    let send = |text: &str| Intent::Send {
        chat: None,
        text: text.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    };
    client.dispatch(send("Synced"));
    watch.until("a chat", |w| w.chats.len() == 1).await;
    log_holds(&platform, this, 2).await;
    platform.servers().refuse_appends = true;
    client.dispatch(send("Unsent"));
    let offline =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Offline { .. }));
    watch.until("offline", offline).await;
    platform.clearing.fails.store(true, Ordering::SeqCst);
    platform.servers().delete_account(this);
    let deleted = forgotten(ErrorView::account_deleted());
    watch.until("forgotten, uncleared", deleted).await;
    platform.clearing.fails.store(false, Ordering::SeqCst);
    platform.servers().refuse_appends = false;

    client.dispatch(Intent::SignIn {
        name: other.to_string(),
        password: Secret::new(PASSWORD),
    });
    watch.until("the other account", Watch::ready).await;
    let synced =
        |w: &Watch| !matches!(w.sync(), None | Some(SyncState::Connecting));
    watch.until("its sync", synced).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(watch.chats.is_empty());
    assert!(watch.homes.iter().all(|h| h.id != home.to_string()));
    let servers = platform.servers();
    assert_eq!(servers.logs[&other].len(), 1);
    assert_eq!(servers.logs[&this].len(), 2);
}

/// After a clear that failed as an account was deleted, a sign-in clears
/// the device again first. While that clear fails too, the sign-in fails,
/// keeping nothing.
/// Once it works, the account syncs and its chat shows, rather than being
/// refused over the replica left.
#[tokio::test(start_paused = true)]
async fn clears_again_before_a_sign_in() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let (other, this) = fail_a_clear(&client, &platform, &mut watch).await;
    let sign_in = || Intent::SignIn {
        name: other.to_string(),
        password: Secret::new(PASSWORD),
    };

    // The sign-in clears first, and fails as the clear does.
    client.dispatch(sign_in());
    watch.until("the failed sign-in", signed_out_failing).await;
    assert_eq!(platform.clearing.failed.load(Ordering::SeqCst), 2);
    let kept = platform.load(Ctx::ACCOUNT.to_owned()).await.unwrap();
    let kept = serde_json::from_slice::<StoredAccount>(&kept.unwrap());
    assert_eq!(kept.unwrap().number, this);

    // Once clears work, the account syncs over a clear device.
    platform.clearing.fails.store(false, Ordering::SeqCst);
    client.dispatch(sign_in());
    watch.until("the other account", Watch::ready).await;
    watch.until("its chat", |w| w.chats.len() == 1).await;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
}

/// After a clear that failed as an account was deleted, a sign-up clears
/// the device again first, so the new account syncs.
#[tokio::test(start_paused = true)]
async fn clears_again_before_a_sign_up() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    fail_a_clear(&client, &platform, &mut watch).await;
    platform.clearing.fails.store(false, Ordering::SeqCst);

    sign_up(&client, &mut watch).await;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
}

/// Signs up the other account, which writes a chat, and out of it. Then
/// signs up this one, which is deleted once its replica holds a record,
/// with a clear that fails; clears go on failing. Gives the other's
/// number, then this one's.
async fn fail_a_clear(
    client: &Client,
    platform: &TestPlatform,
    watch: &mut Watch,
) -> (AccountNumber, AccountNumber) {
    sign_up(client, watch).await;
    let other = *platform.servers().accounts.keys().next().unwrap();
    let home = cloud_home(platform).await;
    watch.until("the other's home", shows(home)).await;
    client.dispatch(Intent::Send {
        chat: None,
        text: "The other's".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    watch.until("its chat", |w| w.chats.len() == 1).await;
    log_holds(platform, other, 2).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;

    sign_up(client, watch).await;
    let this = platform
        .servers()
        .accounts
        .keys()
        .copied()
        .find(|a| *a != other)
        .unwrap();
    poll_until("kept log", async || {
        platform.native.last_log().await.unwrap().is_some()
    })
    .await;
    assert!(platform.native.last_log().await.unwrap().is_some());
    platform.clearing.fails.store(true, Ordering::SeqCst);
    platform.servers().delete_account(this);
    let deleted = forgotten(ErrorView::account_deleted());
    watch.until("forgotten, uncleared", deleted).await;
    (other, this)
}
