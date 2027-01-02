//! A fake backend: an in-memory account with a few chats, and a scripted
//! `lexebot` on each of its homes, so that a UI can be built and shown with no
//! server. [`Client::fake`] makes a client of it.
//!
//! It drives the same state and views as the real client: its homes take
//! requests from an in-memory log as `lexebot` does, write their answers as
//! records that the same reducer reads, and stream the same session messages,
//! at about a model's pace.
//!
//! - Any account number and password sign in, unless the password is
//!   [`WRONG_PASSWORD`], which fails as a wrong one would; likewise for
//!   unlocking, changing the password, setting or removing the email, and
//!   deleting the account, which otherwise signs out. Signing up checks the
//!   password's strength, then shows a real recovery code for a new, empty
//!   account. Recovering takes any well-formed recovery code.
//! - A scenario that starts signed in has agreed to send what the user writes
//!   to the AI models. An account signed in or up here hasn't, as on a new
//!   device, until `consent_to_models`; signing out forgets it.
//! - Signing up with an email, or in with one, mails [`MAILED_CODE`] there,
//!   which the session then awaits; any other code is wrong. `resend_code`
//!   mails it again once, and is then refused, as too many codes were sent.
//!   Setting the account's email mails it likewise, and removing it takes a
//!   moment.
//! - "Cloud" sleeps until a request, a focus or `wake` wakes it, through each
//!   step of a wake. "Work laptop" is a machine home this device isn't paired
//!   with: it takes no request, and streams nothing, until paired with
//!   [`PAIRING_CODE`].
//! - The link of any computer to add names "Studio desktop", which a few
//!   seconds after its approval is a machine home paired with this device.
//! - The agent answers a message with reasoning, a markdown reply, a shell
//!   command and its output, and a call to write a file that waits for
//!   approval. A message with "quick" in it gets a short reply, "long" a long
//!   one, "fail" a turn that fails, "ponder" a thought and no reply, "mull" a
//!   long thought and a short reply, and "loop" a turn that runs a command over
//!   and over until it stops at its bound. One with "grind" in it gets a dozen
//!   thoughts and commands, two of which fail, and no reply, then stops at its
//!   bound; "toil" the same dozen, then thinks on until it is stopped. One with
//!   "footnote" in it gets a reply that cites its sources in footnotes, and one
//!   with "sources" a reply with a link and a closing list of sources. One with
//!   "research" in it gets two web searches and a reply, each response having
//!   used a known count of tokens, so that a test can tell what it cost. A turn
//!   waiting for an approval goes on once it is answered, or once a message
//!   moves past the call, which then ends not approved. `stop` stops a turn,
//!   waiting or not, and a response it stops keeps no usage, as a home's.
//! - A message that a Continue sent gets a short thought and a reply that go on
//!   from where the chat's cut turn stopped.
//! - A message with "remember" in it gets a call to `remember`, which adds the
//!   message to its home's memory as a note, unless the settings turn memory
//!   off. "Cloud"'s memory starts with two notes, one of which came up again
//!   days after it was written, and "Work laptop"'s with two. "Cloud"'s is
//!   another in [`Scenario::MemoryUndated`], [`Scenario::MemoryEmpty`] and
//!   [`Scenario::MemoryFull`]. No home here enters the lines of an older text,
//!   so they wait for good.
//! - A message with "call me" in it gets a call to `set_about_user` that sets
//!   the name to what follows, up to a comma, a stop or the line's end, and one
//!   with "time zone" one that sets the time zone to the word after it. The
//!   account starts with neither set.
//! - An account's first chat, a new chat marked with the opening, gets a reply
//!   that ends with one next step, and its next message one that asks the
//!   user's name while the account has none, unless their words ask for another
//!   reply.
//! - A message with "choose" in it gets a question of a shirt's size, an
//!   `ask_user` call that ends the turn; a message that is just one of the
//!   sizes gets a short reply. One with "fumble" in it gets the same question
//!   after calls that fail as a model's can: it reads three past orders and
//!   fails to read a fourth, then asks four times in ways `ask_user` refuses.
//! - A message with "picture" in it gets a `show_pictures` call that shows
//!   three made-up pictures of mugs, kept as blobs. With "broken" in it too,
//!   the third's blob is a PNG whose header claims 30,000 by 30,000 pixels, as
//!   a home that lies might send, which no device draws.
//! - A message with "product" in it gets a `show_products` call of four made-up
//!   mugs, three with pictures kept as blobs, then a reply that says which it
//!   would take. One with "my order" gets a `show_order` call of an order of
//!   two mugs, at the stage its words name ("ordered", "shipped", "out for
//!   delivery", "delivered", "delayed" or "cancelled"), else out for delivery.
//! - A message with "places" in it gets an answer, then a `show_places` call of
//!   six made-up tennis courts, each with every value and a picture kept as a
//!   blob. With "bare" in it too, the call shows one place by its name alone.
//! - A message with "browser" in it gets a `browser_open` of a made-up shop's
//!   sign-in page in the chat's tab of "Cloud"'s browser, then a
//!   `browser_hand_over` of the sign-in, which ends the turn. A message that is
//!   just "Done" or "I couldn't" then gets a `browser_read`, which waits while
//!   this device holds the tab's control, then a reply. A live view shows each
//!   tab, as `browser.rs` says.
//! - A message with "slides" in it gets a `write_file` call that writes a page
//!   to `./artifacts/plan.html` on its home's computer, then a reply linking
//!   the page as `~/artifacts/plan.html`. "Cloud" answers a read of either as
//!   `artifacts/plan.html`, as a cloud home does.
//! - A flow that connects a wallet is approved a few seconds after it opens,
//!   and a pasted `nostr+walletconnect` string connects. The wallet pays each
//!   charge at once.
//! - A message that names mail or calendar gets an offer to connect it, which
//!   waits for the user unless a connection that works grants it. A flow that
//!   connects mail or calendar opens, then connects a few seconds later, as if
//!   the user came back from the provider, and the offers waiting for it go on.
//!   A `disconnect` is answered at once: Google's revoked, Microsoft's not.
//! - The cloud home lists HEY, Fastmail and TickTick, which takes a pasted
//!   token. A flow that connects a connector opens and connects as a
//!   connection's does, or at once by a pasted token, and the offers waiting
//!   for it go on; one to an address at a `.invalid` host fails, as no such
//!   host resolves. A `remove_connector` is answered at once: a listed
//!   service's revoked, an address's not. HEY is a service whose tools that
//!   send are read: a message that names a to-do calls its tool that adds one,
//!   where HEY is connected, which asks in `ask` unless the user allowed it
//!   always, as it is now; its tool that sends asks every time.
//! - "Cloud"'s computer holds a few files, which its sessions list and read
//!   (`files`); "Work laptop" shows none. This device keeps copies of those it
//!   opens, in memory, until it signs out, and "Cloud" says which of them
//!   changed, as a real home does.
//! - A chat's reasoning effort follows the rules a home's does. Every model but
//!   "Qwen 3.5 Coder" takes some; [`Scenario::ModelQuiet`] starts on that one,
//!   so its chats have no effort to pick. "Work laptop" is older than efforts
//!   while it has an update ready, as in [`Scenario::UpdateReady`]. A
//!   `set_effort` is answered at once, so a chat's wait for it shows in
//!   [`Scenario::SyncSlow`], as does a changed setting's on its way to the log,
//!   and a refusal in [`Scenario::EffortRefused`]. The settings are read from
//!   the start, but in [`Scenario::SyncConnecting`].
//! - A file saved lands a little under a second later, and only if it is still
//!   the save's base. "Cloud" refuses a save in `notes/locked`, a folder that
//!   the agent may not change. "Work laptop" doesn't check, so its files can't
//!   be edited, while it has an update ready.
//! - A file attached is sealed and kept in memory at once, and downloads again
//!   from there. A message's files go into its node, as a home writes them.
//! - Asking for a reset by email answers at once. The mailed links' tokens are
//!   fixed: [`RESET_LINK`] resets the account, which keeps its number, email,
//!   plan and credit, and shows a new recovery code; [`RESET_FAILS_LINK`] fails
//!   as the network would; [`RESET_LOST_LINK`] loses the first answer, and goes
//!   through when asked again. [`RENEWAL_LINK`] stops a plan that renews, and
//!   [`NO_RENEWAL_LINK`] finds that nothing renews. Every other token is a dead
//!   link. A used link is dead too, until the client starts again.
//! - An incognito chat, which only [`Scenario::Incognito`] offers, answers the
//!   words "quick", "long", "picture", "places", "choose" and "fail" as above,
//!   and any other message as a saved chat does, but for "browse": its turn
//!   opens the shop's page in a browser of its own and reads it for a minute,
//!   which the live view shows until the turn ends. Its home refuses a message
//!   with "too large", "unsupported" or "no credit" in it, and loses its
//!   session partway through a reply to "disconnect".
//! - Feedback is shrunk and sealed to dev's key as the remote does it, a while
//!   later, and dropped. It fails as the network would in
//!   [`Scenario::SyncOffline`], and past 10 sends since the client started, as
//!   the server's limit for the day does.
//! - Signing up needs an invite only in [`Scenario::InviteRequired`], where the
//!   waiting list is open: a join mails nothing, and the mailed links' tokens
//!   are fixed. [`WAITLIST_CONFIRM_LINK`] confirms the address, as often as it
//!   is followed, and [`WAITLIST_LEAVE_LINK`] takes it off the list, once until
//!   the client starts again. Every other token is a dead link.
//! - The offer sells through Apple, the account's token being [`APPLE_TOKEN`].
//!   `apple_transactions` reads a purchase written as `fake-jws:` and the JSON
//!   of an object with its `id`, `product` and `token`, and `"sandbox": true`
//!   for Apple's sandbox, as the server reads Apple's JWS. The plan's purchase
//!   makes Apple renew it, until a month past the later of now and its months'
//!   end; a pack's adds its credit. Each applies once, then answers `already`;
//!   another token answers `other_account`, the sandbox `sandbox`, and anything
//!   else `refused`. While Apple renews the plan, or retries its charge, a card
//!   or a wallet can't renew it or pay for it.
//! - A [`Scenario`] starts it in a state that these flows don't reach.

use std::{
    collections::{BTreeMap, BTreeSet},
    str::FromStr,
    sync::{Arc, LazyLock, Mutex, MutexGuard, Weak},
    time::Duration,
};

use lexe_bot_core::{
    api::{
        AlarmOutcome, Allowance, AppleOffer, AppleOutcome, ApplePack,
        AppleRenewal, CardStatus, Comeback, CreditEntry,
        CreditKind as CreditEntryKind, CreditsQuery, CreditsResponse,
        DeletedDesktop, FreePause, FreeStatus, HomeConfig, MethodPick,
        ModelInfo, ModelsResponse, NextWake, NwcWallet, Offer, PayMethod,
        PayMethods, Payment, PaymentPurpose, PaymentState, Period, PlanDue,
        PlanFailure, PlanMethodRequest, PlanState, PlanStatus, TrialDoor,
        TrialState, TrialStatus, WalletKind, WalletStanding, WalletStatus,
    },
    attach::{DeviceAttach, MachineAttach, MachineHello},
    browser::{self as agent_browser, HandOver},
    enclave::{EnclaveCheck, Enclaves, PrivacyLevel},
    ghost::Ghost,
    ids::{
        AccountNumber, BlobHash, ChatId, ConnectFlowId, ConnectionId,
        ConnectorId, Effort, HomeId, ModelId, NodeId, RoutineId, WriterId,
    },
    keys::{AttachSecret, HomeKey, RecoveryCode},
    log::{
        About, AllowedTool, BlobRef, Body, Connection, ConnectionProvider,
        ConnectionState, Connector, ConnectorState, ConnectorTool, Deposit,
        EntryId, EntryOp, Gate, GateReason, Grant, HeldDeposit, Home, HomeKind,
        KeyHost, Memory, Mode, ModelTarget, Node, Outcome, Part, Payload,
        Privacy, PrivacyChange, Record, RecordRef, Request, Routine,
        RoutineChat, RoutineRun, SameChat, Schedule, SecretUse, SendMode,
        Settings, SignedRecord, Usage, UserSecret,
        model::{Model, PendingRequest},
    },
    order::Order,
    pictures::Pictures,
    places::Places,
    products::Products,
    question::Question,
    release::{Commit, Release},
    secret::{self, Refusal, SecretField},
    session::{
        ComputerState, ConnectOutcome, ConnectUrl, ConnectionsState,
        ConnectorTarget, DeltaField, DiskUse, ListedConnector, Run, RunState,
        SandboxState, SecretOutcome, ToClient, ToHome,
    },
    share::{Document, ShareId},
    text,
    version::Software,
};
use lexe_byte_array::ByteArray;
use lexe_cloud_core::{
    ids::{DataDiskId, InstanceId},
    measure::Sha256Digest,
};
use lexe_crypto::{ed25519, rng::SysRng};
use lexe_sha256::sha256;
use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::{
    account::{
        AccountState, Asking, CONFIRM_NON_TEE_SWITCH, CreditRead, Credits,
        Purchase, ReadyWake, RefusedWake, TEE_ONLY_ROUTE_REFUSAL,
    },
    client::{
        Account, Backend, CONTINUE, Client, Effect, File, Inner, Session, State,
    },
    config::{Environment, Pays},
    connections::{
        ConnectFlow, FlowTo,
        helpers::{OFFER_CONNECTION, offered},
    },
    connectors::{helpers as connector_helpers, helpers::OFFER_CONNECTOR},
    copies::{Copies, WATCH_EVERY},
    credit,
    desktop_view::{DesktopAnswer, DesktopFailure},
    email::check_email,
    feedback::{self, Draft},
    intent::{Intent, Secret},
    keys::{Device, Keys},
    password::check_password,
    platform::{BoxFuture, Lease, Platform},
    search,
    verification::Verification,
    view::{
        self, AccountDeletion, AttachState, AttachmentView, CodeTask,
        ComputerView, ConnectState, DeletionState, EmailChange, ErrorKind,
        ErrorView, GhostColor, GhostShape, GhostView, HomeState, LinkPurpose,
        LinkView, PairingState, PortalView, RecoveryChange, RenewalView,
        SessionStep, SessionTask, SignupPolicy, SyncState, WakeStep,
    },
};

mod browser;
pub mod demo;
mod desktop;
mod files;
mod incognito;
mod shares;

/// What the fake lexe.bot offers.
static OFFER: LazyLock<Offer> = LazyLock::new(|| Offer {
    plan_cents: 2_500,
    allowance_micro: 5_000_000,
    topup_min_cents: 1_000,
    topup_default_cents: 2_500,
    topup_max_cents: 100_000,
    plan_methods: vec![PayMethod::Card, PayMethod::Wallet],
    topup_methods: vec![PayMethod::Card, PayMethod::Wallet, PayMethod::Invoice],
    lexe_read_only: false,
    plan_free_months: 0,
    search_micro: Some(75_000),
    apple: Some(AppleOffer {
        account_token: APPLE_TOKEN.to_owned(),
        plan_product: "bot.lexe.plan.monthly".to_owned(),
        packs: [10_000, 25_000, 50_000, 100_000]
            .map(|credits| ApplePack {
                product: format!("bot.lexe.credit.{}k", credits / 1_000),
                credit_micro: credits * credit::CREDIT_MICRO,
            })
            .to_vec(),
    }),
});

/// The fake account's token for Apple's purchases.
pub const APPLE_TOKEN: &str = "5b6f3f0e-0c1f-4d5e-9a5f-3c1d2e4f6a7b";

/// The password that the fake treats as wrong.
pub const WRONG_PASSWORD: &str = "wrong password";
/// The code that the fake mails.
pub const MAILED_CODE: &str = "1234-5678";
/// The fake account's email.
const EMAIL: &str = "user@example.com";
const WORK_EMAIL: &str = "work@example.com";
/// The email that the fake's scenarios await a code for.
const NEW_EMAIL: &str = "new@example.com";
/// The code that pairs this device with the fake's machine home.
pub const PAIRING_CODE: &str = "1234 5678";
/// The tokens of the fake's mailed links, as the module's doc says.
pub const RESET_LINK: &str = "reset";
pub const RESET_FAILS_LINK: &str = "reset-fails";
pub const RESET_LOST_LINK: &str = "reset-lost";
pub const RENEWAL_LINK: &str = "renewal";
pub const NO_RENEWAL_LINK: &str = "no-renewal";
pub const WAITLIST_CONFIRM_LINK: &str = "confirm";
pub const WAITLIST_LEAVE_LINK: &str = "leave";
/// The feedback the server takes from an account in a day.
const FEEDBACK_PER_DAY: u32 = 10;

/// The pretend key host of lexe.cloud's key service that the fake offers,
/// by its certificate key.
const KEY_HOST: [u8; 65] = [4; 65];
/// One that can no longer be reached.
const EARLIER_KEY_HOST: [u8; 65] = [5; 65];

/// What a fake client starts as, by its name, such as `sync_offline`, so
/// that a UI can show screens that the fake's flows don't reach.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS), ts(rename = "FakeScenario"))]
#[serde(rename_all = "snake_case")]
pub enum Scenario {
    SignedOut,
    SignedIn,
    /// Cloud plays a recorded story in each chat.
    Demo,
    /// Signed in, to the seed's account without its chats: the cloud home
    /// asleep, nothing connected and no name, so that a new chat on the
    /// cloud home starts from the opening.
    FirstChat,
    /// As [`Scenario::FirstChat`] on the free tier, with the day's credits
    /// left and a cloud home that wakes without its computer.
    FirstChatFree,
    /// Signed out, where a sign-up needs an invite: one without fails with
    /// an `invite` error, while one with any invite goes on, and its code
    /// step says the invite comps a month. The waiting list is open.
    InviteRequired,
    /// Signed out, with a sign-up begun on this device that may have gone
    /// through: `sign_up` with any password but [`WRONG_PASSWORD`] finishes
    /// it.
    SignUpUnfinished,
    /// Signed out, awaiting the code that a sign-up mailed to
    /// `new@example.com`.
    CodeSignUp,
    /// Signed out, awaiting the code that a sign-in mailed to
    /// `user@example.com`.
    CodeSignIn,
    /// As [`Scenario::CodeSignIn`], with a wrong code entered.
    CodeWrong,
    /// As [`Scenario::CodeSignIn`], with the code expired: each is wrong
    /// until `resend_code` mails a new one.
    CodeSpent,
    /// As [`Scenario::CodeSignUp`], where the address signs in to another
    /// account by the time its code is entered, as does any new email set
    /// in Settings.
    EmailTaken,
    /// Signed in, with the server out of reach: what the user writes stays
    /// pending.
    SyncOffline,
    /// Signed in, with the server's log refused for good: what the user
    /// writes stays pending.
    SyncRefused,
    /// Signed in, with the cloud home awake, and the server not yet reached
    /// since the client started, and reached a few seconds later: until
    /// then the settings aren't read (`settings.loading`), and what the user
    /// writes stays pending. The settings' effort for new chats is `high`.
    SyncConnecting,
    /// Signed in, with the cloud home awake, where the server takes a few
    /// seconds to take each record this device writes: a setting it changed
    /// stays `pending`, and a request reaches its home, for that long.
    SyncSlow,
    /// Signed in, with the cloud home's start failed, as each wake's does:
    /// it waits for a new host, which never starts.
    CloudStartFailed,
    /// Signed in, with the cloud home's wake failed, as each then fails at
    /// once: no host has room for it.
    CloudNoHost,
    /// Signed in, where the server fails to delete a machine home.
    DeleteFails,
    /// Signed in, where deleting the account is refused, as a payment is
    /// under way.
    DeletePaymentPending,
    /// Signed in, until the account is deleted elsewhere a few seconds after
    /// it starts: the session then signs out, saying so.
    DeletedElsewhere,
    /// Signed in, until the account is reset elsewhere, by a mailed link, a
    /// few seconds after it starts: the session then signs out, saying when.
    ResetElsewhere,
    /// Signed in, with no email, so that the account signs in by number
    /// alone.
    EmailNone,
    /// Signed in with no email, awaiting the code that adding
    /// `new@example.com` mailed.
    EmailAdding,
    /// Signed in, awaiting the code that changing the email to
    /// `new@example.com` mailed.
    EmailChanging,
    /// Signed in, where mailing a code to a new email is refused, as too
    /// many were sent, and removing the email fails, as the network would.
    EmailRefused,
    /// Signed in, where the mail provider no longer sends to the account's
    /// email, so that it is `email_refused` until the email changes.
    EmailUndeliverable,
    /// Signed in, with the week's allowance used up and the credit below
    /// zero: each turn ends out of credit, and waking the cloud home is
    /// refused. Its server takes cards alone, so no wallet may be connected.
    NoCredit,
    /// Signed in, where the first read of each page of the credit history
    /// fails, as a network failure would, and reading it again succeeds.
    CreditsFail,
    /// Signed in, with the cloud home's key kept for unattended wakes.
    DepositKept,
    /// Signed in, with the cloud home's key kept, and an earlier copy on a
    /// key host that can no longer be reached.
    DepositEarlier,
    /// Signed in, where this device's last try to keep the cloud home's key
    /// failed, and each try fails, so the cloud home's routines wait for a
    /// device.
    DepositFailed,
    /// Signed in, with "Work laptop" paired, and its sandbox in force.
    SandboxInForce,
    /// Signed in, with "Work laptop" paired, and its sandbox off, so its
    /// programs ask for approval every time.
    SandboxOff,
    /// As [`Scenario::SandboxOff`], with a chat on "Work laptop" waiting at
    /// a command that asks first only because the sandbox is off, though
    /// the mode runs commands unasked.
    SandboxOffWaiting,
    /// Signed in, with "Work laptop" paired, and a newer release of
    /// `lexebot` ready, which it restarts into when asked. Until then, it is
    /// from before efforts, which it says it doesn't set.
    UpdateReady,
    /// As [`Scenario::UpdateReady`], where the restart is refused, as
    /// another update of `lexebot` runs.
    UpdateRefused,
    /// Signed in, with no plan, so that nothing can be spent, credit or not.
    PlanNone,
    /// Signed in, with the week's allowance used up, 1,234 credits owed past
    /// it, and no credit.
    PlanUsedUp,
    /// Signed in, at zero on the plan with a weekly refill ahead.
    PlanWeekSpent,
    /// Signed in, with weekly credits left on the plan and no extra credits.
    PlanNoExtra,
    /// Signed in, with the plan ended 40 days ago as its renewal was off:
    /// restarting it buys a month from now.
    PlanLapsed,
    /// Signed in, with the plan paid by card and cancelled: it doesn't renew.
    PlanCancelled,
    /// Signed in, with the plan given by Lexe, and no card saved.
    PlanComped,
    /// Signed in, with the plan paid by card and cancelled, where resuming
    /// its renewal is refused, as its card was removed elsewhere meanwhile.
    ResumeRefused,
    /// Signed in, with no plan, where each payment is paid a few seconds
    /// after its page opens.
    CheckoutPaid,
    /// Signed in, with no plan, where each payment fails a few seconds after
    /// its page opens.
    CheckoutFails,
    /// Signed in, with no plan, where each payment's page closes unpaid a
    /// few seconds after it opens.
    CheckoutExpires,
    /// Signed in, with a routine whose run, an hour ago on the cloud home,
    /// stopped at its first action for an approval nobody gave, and the
    /// cloud home asleep since.
    RoutineWaits,
    /// Signed in, with two routines on the cloud home that ran never, though
    /// each was to run once, an hour or two ago: one on, which runs once the
    /// cloud home wakes, and one off.
    RoutineMissed,
    /// Signed in, with a routine whose run, an hour ago on the cloud home,
    /// replied in a chat the user hasn't seen since, so that it is
    /// `unread`.
    RoutineReplied,
    /// Signed in, with two bots on the cloud home, each with a routine that
    /// replied there a few hours ago, a routine that repeats in no bot, and
    /// a reminder yet to run. The only scenario whose client shows bots
    /// ([`Config::bots`](crate::config::Config::bots)).
    Bots,
    /// Signed in, with the plan broken and the cloud home's computer
    /// deleted three days ago, so that it gets a new one with the plan.
    ComputerDeleted,
    /// As [`Scenario::ComputerDeleted`], with the broken plan paid through
    /// Apple.
    ComputerDeletedApple,
    /// Signed in, with the cloud home's computer deleted two days ago: the
    /// user's next wake makes it a new one.
    ComputerDeletedActive,
    /// Signed in, with the cloud home on a new computer, the one before
    /// deleted ten days ago.
    ComputerNew,
    /// Signed in, with a wallet connected by LexeConnect, which renews the
    /// plan.
    WalletConnected,
    /// Signed in, with the plan due, as its renewal by the connected wallet
    /// failed as its months ended, within its grace, and tried again in a
    /// few hours.
    WalletRetrying,
    /// Signed in, with the connected wallet's connection revoked, so that
    /// it pays nothing until connected again, though it is the plan's.
    WalletRevoked,
    /// Signed in, with the connected wallet's connection expired yesterday,
    /// so that it pays nothing until connected again, though it still
    /// renews the plan.
    WalletExpired,
    /// Signed in, where each wallet refuses its connection a few seconds
    /// after its flow opens.
    ConnectRejected,
    /// Signed in, where nobody approves a wallet's connection, so that each
    /// flow expires a few seconds after it opens.
    ConnectExpires,
    /// Signed in, with no plan, where each flow that connects a wallet, each
    /// charge of the wallet and each invoice stays open, past its time too,
    /// until [`Client::end_wallet`] ends it.
    WalletWaits,
    /// Signed in, with no plan and a Lexe wallet connected, which pays each
    /// charge a few seconds after it is asked.
    WalletChargeSlow,
    /// Signed in, with no plan and a Lexe wallet connected, which refuses
    /// each charge a few seconds after it is asked.
    WalletChargeFails,
    /// Signed in, where each invoice is paid a few seconds after it shows.
    InvoicePaid,
    /// Signed in, where each invoice expires unpaid a few seconds after it
    /// shows.
    InvoiceExpires,
    /// Signed in, with the cloud home awake and nothing connected to it, so
    /// that it offers each provider.
    ConnectionsNone,
    /// Signed in, with the cloud home awake and the user's mail at Google
    /// connected to it.
    MailConnected,
    /// As `MailConnected`, with a work account at Google as well.
    TwoMailAccounts,
    /// As `MailConnected`, in `auto` mode with mail and invites sent
    /// without asking, a chat where the agent sent a mail unasked, and one
    /// waiting at its offer to connect the user's work mail too.
    SendAuto,
    /// Signed in, with the cloud home awake and the user's mail and files
    /// at Google and files at Dropbox connected to it, and a chat where the
    /// agent found, read and saved a file from Dropbox, then uploaded it to
    /// Google Drive.
    FilesConnected,
    /// Signed in, with the cloud home awake and a chat where the user sent
    /// it a drawn photo, stored turned with an EXIF orientation as a
    /// phone's camera stores one, then three drawn pictures with a file.
    Photos,
    /// Signed in, with the cloud home awake and the user's mail and
    /// calendar at Google connected to it, broken: Google refused the grant.
    ConnectionBroken,
    /// Signed in, with the cloud home awake and a flow open on it that
    /// connects the user's mail at Google, which nobody finishes.
    ConnectionFlowOpen,
    /// Signed in, with the cloud home awake and its connections
    /// unavailable, as its vault doesn't open.
    ConnectionsUnavailable,
    /// Signed in, with the cloud home awake and a chat on it waiting at the
    /// agent's offer to connect the user's mail.
    OfferWaiting,
    /// Signed in, with the cloud home awake, the user's calendar at Google
    /// connected to it, and a chat on it waiting at the agent's offer to
    /// connect that account's mail too.
    OfferAdding,
    /// Signed in, with the cloud home awake, three listed connectors and
    /// a server added by its address. TickTick needs a new token.
    ConnectorsConnected,
    /// Signed in, with the cloud home awake and a chat on it waiting at the
    /// agent's offer to connect HEY.
    ConnectorOfferWaiting,
    /// Signed in, with personal and work accounts at HEY.
    TwoConnectorAccounts,
    /// As `ConnectorOfferWaiting`, offering a work account at HEY.
    ConnectorAnotherWaiting,
    /// Signed in, with approvals on `ask`, the cloud home awake, HEY
    /// connected to it, and a chat on it waiting at the agent's call of
    /// HEY's tool that sends an email, which asks every time.
    ConnectorCallWaiting,
    /// Signed in, with the cloud home awake, the user's calendar at Google
    /// connected to it, and a chat on it waiting at the agent's change of
    /// an event, whose approval says which event, what the change does and
    /// whom it emails.
    EventChangeWaiting,
    /// As [`Scenario::EventChangeWaiting`], but waiting at the agent's add
    /// of an event that repeats, with a place, two guests and a description
    /// too long for its line.
    EventAddWaiting,
    /// As [`Scenario::EventChangeWaiting`], but the change moves the event
    /// within its day and emails none of its guests.
    EventChangeSilentWaiting,
    /// As [`Scenario::EventChangeWaiting`], but waiting at the agent's
    /// delete of an event that repeats, with all its occurrences.
    EventDeleteWaiting,
    /// Signed in, with the cloud home awake, where each flow that connects
    /// the user's mail or calendar fails a few seconds after it opens, as
    /// the user said no at the provider.
    ConnectionFails,
    /// Signed in, with the cloud home awake, where nobody finishes a flow
    /// that connects the user's mail or calendar, so each expires a few
    /// seconds after it opens.
    ConnectionExpires,
    /// Signed in, with the cloud home awake and halted, as it refused the
    /// server's log for being shorter than what it last read, and a chat on
    /// it holding a request sent before the halt: a `start_over` has it
    /// start over, then run the request.
    HomeHalted,
    /// Signed in, with the cloud home awake and unreachable, as lexe.bot
    /// refuses its session for the sockets the account has open: it shows
    /// lexe.bot's words, and never connects.
    HomeUnreachable,
    /// Signed in, with the cloud home awake and its disk a third used: 13 GB
    /// of 40 GB.
    DiskThirdUsed,
    /// Signed in, with the cloud home awake and its disk almost full: 37 GB
    /// of 40 GB, past the warning at 90 %.
    DiskAlmostFull,
    /// Signed in, with the cloud home asleep, and copies on this device of a
    /// few files and folders that its user opened 3 hours ago, but not of the
    /// others beside them.
    FilesAsleep,
    /// Signed in, with the cloud home awake, where each file opened changes
    /// once, a few seconds later: "data.csv" is deleted, and any other gets a
    /// line more.
    FilesChange,
    /// Signed in, with the cloud home awake, which falls asleep 8 s after the
    /// first file is opened, as an idle one does. A save then wakes it, in
    /// 2.5 s, and it stays awake from there.
    FilesFallAsleep,
    /// Signed in, with the cloud home awake, where the model of each turn
    /// says nothing for 25 s, then answers as usual, so that its chat shows
    /// `model_quiet` for the last 5 s. The settings name a model that takes
    /// no effort, "Qwen 3.5 Coder".
    ModelQuiet,
    /// Signed in, with the effort for new chats set to `high` in Settings
    /// (`effort_fixed`), so that an effort picked for a new chat leaves it
    /// as it is.
    EffortFixed,
    /// Signed in, with the cloud home awake, which refuses each
    /// `set_effort` a few seconds after it is asked, as it would an effort
    /// that the chat's model doesn't take.
    EffortRefused,
    /// Signed in, with the cloud home's memory one text of five lines that a
    /// device wrote six days ago, from before notes had dates, one of them
    /// too long for a phone's line: each line is a note without dates.
    MemoryUndated,
    /// Signed in, where nobody ever wrote the cloud home's memory.
    MemoryEmpty,
    /// Signed in, with the cloud home's memory at its limit, 8,000 bytes of
    /// dated notes, so that it has no room for one more.
    MemoryFull,
    /// Signed in, with memory turned off in the settings, and the notes of
    /// the homes' memories kept.
    MemoryOff,
    /// Signed in, with the cloud home asleep and keeping three secrets, so
    /// that a change of them wakes it, and a chat whose agent typed one
    /// into a page.
    SecretsKept,
    /// Signed in, with the cloud home asleep and keeping as many secrets as
    /// it may, so that it refuses one more once it wakes.
    SecretsFull,
    /// Signed in, with the cloud home awake and a chat on it waiting at the
    /// agent's hand-over of its browser, to sign in to a shop.
    BrowserHandOver,
    /// As [`Scenario::BrowserHandOver`], with the tab's control held by
    /// another device.
    BrowserElsewhere,
    /// Signed in, with the cloud home awake and a chat on it waiting at the
    /// agent's press that places an order in its browser, whose approval
    /// says that it pays and what it settles.
    PayingPressWaiting,
    /// Signed in, with the cloud home awake and a chat on it whose turn was
    /// cut off at the model's limit on output tokens, in its first thought.
    CutThinking,
    /// As [`Scenario::CutThinking`], but cut off in the middle of its reply.
    CutAnswer,
    /// As [`Scenario::CutThinking`], but cut off in a thought after a
    /// command it ran.
    CutAfterCalls,
    /// As [`Scenario::CutThinking`], then continued: a Continue's turn
    /// thinks on and replies with the page's text.
    ContinuedThinking,
    /// As [`Scenario::CutAnswer`], then continued, with the rest of its
    /// reply.
    ContinuedAnswer,
    /// As [`Scenario::CutAfterCalls`], then continued, with what it was to
    /// write out.
    ContinuedAfterCalls,
    /// As [`Scenario::ContinuedAnswer`], but cut off again in the middle of
    /// the rest.
    ContinuedCutAgain,
    /// Signed in, where the cloud home's desktop shows a screen recorded
    /// from a real one, still once drawn.
    DesktopShown,
    /// Signed in, with the cloud home awake and a chat on it whose reply
    /// links three of its files and a folder.
    FilesLinked,
    /// Signed in, with no plan, an Alby Hub connected, picked for both the
    /// plan and extra credits, and a Visa ending in 4242 saved after it.
    MethodsNoPlan,
    /// Signed in, with the plan paid for 20 more days by an Alby Hub, whose
    /// connection ends in 3 months, which renews it; a Coinos picked for
    /// extra credits; a Visa ending in 4242 picked for nothing; and 12,345
    /// extra credits.
    Methods,
    /// As [`Scenario::Methods`], with this week's credits used
    /// up and 8,765 extra credits.
    PlanExtraInUse,
    /// As [`Scenario::Methods`], with the plan's renewal off, and the
    /// Coinos's connection ended 5 days ago.
    PlanRenewalOff,
    /// As [`Scenario::Methods`], with the plan's months ended 3 hours ago,
    /// so that it is due: the Alby Hub had too little to pay, and is tried
    /// again in 2 hours, within the grace. `retry_plan` is paid a few
    /// seconds after it is asked.
    PlanDue,
    /// As [`Scenario::PlanDue`], by the Visa, picked for the plan, which its
    /// bank declined. `retry_plan` is paid at once.
    PlanDueCard,
    /// As [`Scenario::PlanDue`], with the months ended 3 days ago, so that
    /// the plan is paused past its grace.
    PlanPaused,
    /// As [`Scenario::PlanDue`], where each `retry_plan` is refused a few
    /// seconds after it is asked.
    PlanRetryFails,
    /// As [`Scenario::Methods`], with the plan ended 10 days ago as its
    /// renewal was off, and the Alby Hub's connection revoked.
    PlanEnded,
    /// Signed in, with the plan bought through Apple, which renews it.
    PlanApple,
    /// Previously paid through Apple, now ended with a new purchase available.
    PlanAppleEnded,
    /// As [`Scenario::PlanApple`], with its renewal turned off at Apple.
    PlanAppleEnds,
    /// As [`Scenario::PlanAppleEnds`], with the Visa renewing it once
    /// Apple's months end.
    PlanAppleThenCard,
    /// As [`Scenario::PlanApple`], with Apple's charge 3 days ago failed:
    /// Apple tries again, and the plan is paused meanwhile.
    PlanAppleRetrying,
    /// Signed in on the free tier, with no plan, nothing to pay with, no
    /// credit, and 62 of the day's 100 free credits left, on which a wake
    /// starts the cloud home without its computer.
    FreeDayLeft,
    /// As [`Scenario::FreeDayLeft`], with eight credits left today.
    FreeDayLow,
    /// As [`Scenario::FreeDayLeft`], with the day's free credits used up.
    FreeDaySpent,
    /// As [`Scenario::FreeDayLeft`], with no email, so that the day's free
    /// credits are paused until the account adds one, or pays for a trial
    /// over Lightning.
    FreeDoor,
    /// As [`Scenario::FreeDayLeft`], with a trial's 2,500 credits given,
    /// 2,400 of them left, on which a wake starts the cloud home on its
    /// computer.
    FreeTrial,
    /// As [`Scenario::FreeTrial`], with the trial's credits spent, so that
    /// a wake starts the cloud home without its computer, as a chat on it
    /// says.
    FreeComputerSpent,
    /// Cloud confirms a model choice after a delay. The latest chat has
    /// a cut reply so the user can also try Continue.
    ModelChoiceSlow,
    /// Cloud refuses a model choice after a delay.
    ModelChoiceRefused,
    /// Another device restores the lock before the first unlock reaches
    /// the log.
    PrivacyRace,
    /// Both homes enforce the lock. One chat uses a non-TEE model.
    PrivacyLock,
    /// The lock and warnings start off. Re-lock waits for the next upload.
    PrivacyStacked,
    /// Cloud shares files. Work laptop has a shared copy but is offline.
    SharedLinks,
    /// Cloud can publish chat snapshots.
    ChatSnapshots,
    /// Cloud offers chat snapshots but publication fails.
    ChatSnapshotFails,
    /// A direct laptop can switch an existing TEE chat outside a TEE.
    PrivacyModelChoice,
    /// Cloud and Work laptop offer incognito chats, and may use models outside
    /// a TEE.
    Incognito,
}

impl FromStr for Scenario {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        let name = serde_json::Value::String(name.to_owned());
        serde_json::from_value(name.clone())
            .map_err(|_| format!("The fake has no scenario {name}"))
    }
}

impl Client {
    /// A client of the fake account on `platform`, starting as `scenario`
    /// says, for a client whose user `pays` there, and which shows
    /// connectors if it `shows_connectors`. See the [module docs](self).
    pub fn fake(
        platform: Arc<dyn Platform>,
        scenario: Scenario,
        pays: Pays,
        shows_connectors: bool,
    ) -> Self {
        if scenario == Scenario::Demo {
            return Self::demo_from(
                platform,
                demo::Source::Web("/tapes".into()),
                demo::stories(),
            );
        }
        let now = platform.now_ms();
        let mut world = match scenario {
            Scenario::FirstChat | Scenario::FirstChatFree =>
                World::seed_homes(now).world,
            Scenario::MemoryUndated
            | Scenario::MemoryEmpty
            | Scenario::MemoryFull => World::seed_chats(now),
            _ => World::seed(now),
        };
        world.pays = pays;
        world.shows_connectors = shows_connectors;
        let day = 24 * 60 * 60;
        let plan = world.plan.as_mut().expect("Seeded");
        let mut kept = files::Kept::default();
        match scenario {
            Scenario::CodeSignUp | Scenario::EmailTaken =>
                world.code =
                    Some(CodeFlow::new(CodeTask::SignUp, NEW_EMAIL, now)),
            Scenario::CodeSignIn | Scenario::CodeWrong =>
                world.code = Some(CodeFlow::new(CodeTask::SignIn, EMAIL, now)),
            Scenario::CodeSpent => {
                let mut flow = CodeFlow::new(CodeTask::SignIn, EMAIL, now);
                flow.spent = true;
                world.code = Some(flow);
            }
            Scenario::EmailNone => world.email = None,
            Scenario::EmailAdding => {
                world.email = None;
                world.new_email = Some(NEW_EMAIL.to_owned());
            }
            Scenario::EmailChanging =>
                world.new_email = Some(NEW_EMAIL.to_owned()),
            Scenario::EmailUndeliverable => world.email_refused = true,
            Scenario::NoCredit
            | Scenario::PlanUsedUp
            | Scenario::PlanWeekSpent => {
                let (owed_micro, balance_micro) = match scenario {
                    Scenario::NoCredit => (0, -420_000),
                    Scenario::PlanUsedUp => (1_234_000, 0),
                    _ => (0, 0),
                };
                let allowance = plan.allowance.as_mut().expect("Active");
                allowance.used_micro = allowance.micro + owed_micro;
                world.balance_micro = balance_micro;
                if scenario == Scenario::NoCredit {
                    world.cards_only();
                }
            }
            Scenario::PlanNoExtra => world.balance_micro = 0,
            Scenario::PlanNone
            | Scenario::CheckoutPaid
            | Scenario::CheckoutFails
            | Scenario::CheckoutExpires
            | Scenario::WalletWaits => {
                world.plan = None;
                world.methods = PayMethods::default();
                world.offer.plan_free_months = 1;
            }
            Scenario::WalletChargeSlow | Scenario::WalletChargeFails => {
                world.plan = None;
                world.methods = PayMethods::default();
                let month = World::MONTH_SECS;
                world.wallet_connected(WalletKind::Lexe, "Lexe", now, month);
            }
            Scenario::MethodsNoPlan => {
                world.plan = None;
                world.methods = PayMethods::default();
                world.offer.plan_free_months = 1;
                let nwc = WalletKind::Nwc;
                world.wallet_connected(nwc, "Alby Hub", now, 10 * day);
                world.save_card();
            }
            Scenario::Methods
            | Scenario::PlanExtraInUse
            | Scenario::PlanRenewalOff
            | Scenario::PlanDue
            | Scenario::PlanDueCard
            | Scenario::PlanPaused
            | Scenario::PlanRetryFails
            | Scenario::PlanEnded => world.methods_scenario(scenario, now),
            Scenario::PlanApple
            | Scenario::PlanAppleEnded
            | Scenario::PlanAppleEnds
            | Scenario::PlanAppleThenCard
            | Scenario::PlanAppleRetrying =>
                world.apple_scenario(scenario, now),
            Scenario::FirstChatFree
            | Scenario::FreeDayLeft
            | Scenario::FreeDayLow
            | Scenario::FreeDaySpent
            | Scenario::FreeDoor
            | Scenario::FreeTrial
            | Scenario::FreeComputerSpent =>
                world.free_scenario(scenario, now / 1000),
            Scenario::PlanLapsed =>
                *plan = PlanStatus {
                    paid_until: now / 1000 - 40 * day,
                    renews: false,
                    state: PlanState::Lapsed,
                    allowance: None,
                    ..plan.clone()
                },
            Scenario::PlanCancelled | Scenario::ResumeRefused =>
                plan.renews = false,
            Scenario::RoutineWaits => world.routine_waits(now),
            Scenario::SecretsKept => {
                world.secrets_kept(now, 3);
                world.secret_typed(now);
            }
            Scenario::SecretsFull =>
                world.secrets_kept(now, secret::MAX_SECRETS),
            Scenario::RoutineMissed => world.routine_missed(now),
            Scenario::Bots => world.bots(now),
            Scenario::ComputerDeleted | Scenario::ComputerDeletedApple => {
                if scenario == Scenario::ComputerDeletedApple {
                    plan.method = PayMethod::Apple;
                }
                let paid_until = now / 1000 - 48 * day;
                *plan = PlanStatus {
                    paid_until,
                    renews: false,
                    state: PlanState::Broken,
                    allowance: None,
                    ..plan.clone()
                };
                world.delete_computer(now / 1000 - 3 * day, false);
                if scenario == Scenario::ComputerDeletedApple {
                    world.wallet_connected(
                        WalletKind::Nwc,
                        "Alby Hub",
                        now,
                        day,
                    );
                }
            }
            Scenario::ComputerDeletedActive =>
                world.delete_computer(now / 1000 - 2 * day, false),
            Scenario::ComputerNew =>
                world.delete_computer(now / 1000 - 10 * day, true),
            Scenario::PlanComped => {
                plan.renews = false;
                plan.method = PayMethod::Comp;
                world.methods = PayMethods::default();
            }
            Scenario::WalletConnected => world.wallet_renews(now),
            Scenario::WalletRetrying => {
                // Its first try failed as the months ended.
                let paid_until = now / 1000 - 3 * 60 * 60;
                plan.paid_until = paid_until;
                world.wallet_renews(now);
                world.failure = Some(PlanFailure {
                    at: paid_until,
                    method: PayMethod::Wallet,
                    wallet: Some("Lexe".to_owned()),
                    cents: OFFER.plan_cents,
                    why: Some(
                        "The wallet has too little to pay $25".to_owned(),
                    ),
                    next_attempt_at: Some(now / 1000 + 5 * 60 * 60),
                });
            }
            Scenario::WalletRevoked => {
                world.wallet_renews(now);
                let wallet = &mut world.methods.wallets[0];
                wallet.standing = WalletStanding::Revoked {
                    problem: "The connection was revoked in the wallet"
                        .to_owned(),
                };
            }
            Scenario::WalletExpired => {
                world.wallet_renews(now);
                let wallet = &mut world.methods.wallets[0];
                wallet.kind = WalletKind::Nwc;
                wallet.name = "Alby Hub".to_owned();
                wallet.expires_at = Some(now / 1000 - day);
                wallet.standing = WalletStanding::Expired;
            }
            Scenario::DepositKept => world.deposit(now, KEY_HOST, 20 * day),
            Scenario::DepositEarlier => {
                world.deposit(now, EARLIER_KEY_HOST, 9 * day);
                world.deposit(now, KEY_HOST, 29 * day);
            }
            Scenario::ConnectionsNone
            | Scenario::ConnectionFails
            | Scenario::ConnectionExpires
            | Scenario::FilesChange
            | Scenario::FilesFallAsleep
            | Scenario::SyncSlow
            | Scenario::EffortRefused => {
                world.wake_cloud();
            }
            Scenario::ModelChoiceSlow | Scenario::ModelChoiceRefused => {
                let cloud = world.wake_cloud();
                world.home(cloud).selects_model = true;
                if scenario == Scenario::ModelChoiceSlow {
                    world.turn_cut(cloud, now, Scenario::CutAnswer);
                }
            }
            Scenario::PrivacyModelChoice => world.privacy_model_choice(now),
            Scenario::Incognito => world.offer_incognito(now),
            Scenario::PrivacyLock
            | Scenario::PrivacyRace
            | Scenario::PrivacyStacked => {
                let cloud = world.wake_cloud();
                world.pair_laptop().enforces_tee_only = true;
                world.home(cloud).enforces_tee_only = true;
                if scenario == Scenario::PrivacyRace {
                    world.privacy_racer = Some(world.next_id());
                } else {
                    world.home(cloud).selects_model = true;
                    let chat = world.next_id();
                    world.write(
                        cloud.into(),
                        now,
                        Body::Chat {
                            chat,
                            home: cloud,
                            title: "Weekend plans".to_owned(),
                            model: Some(ModelId::from(script::BAY)),
                            effort: None,
                            level: Some(PrivacyLevel::Zdr),
                            re: None,
                        },
                    );
                }
                if scenario == Scenario::PrivacyStacked {
                    let writer = world.next_id();
                    for change in [
                        PrivacyChange::TeeOnly(false),
                        PrivacyChange::WarnOnSwitch(false),
                    ] {
                        let after = world.home(cloud).model.privacy().revision;
                        world.write(
                            writer,
                            now,
                            Body::Privacy(Privacy::V1 { after, change }),
                        );
                    }
                }
            }
            Scenario::ModelQuiet => {
                world.wake_cloud();
                world.choose_model(script::EFFORTLESS_MODEL, now);
            }
            Scenario::SyncConnecting => {
                world.wake_cloud();
                world.connecting = true;
                world.choose_effort("high", false, now);
            }
            Scenario::EffortFixed => world.choose_effort("high", true, now),
            Scenario::MemoryUndated => world.memory_undated(now),
            Scenario::MemoryFull => world.memory_full(now),
            Scenario::MemoryOff => world.turn_memory_off(now),
            Scenario::SharedLinks => world.shared_links(now),
            Scenario::ChatSnapshots | Scenario::ChatSnapshotFails =>
                world.chat_snapshots(now),
            Scenario::FilesAsleep => kept = world.files_opened(now),
            Scenario::MailConnected | Scenario::SendAuto => {
                let cloud = world.wake_cloud();
                let google = ConnectionProvider::Google;
                let state = ConnectionState::Connected;
                let mail = vec![Grant::Mail];
                world.connect(cloud, now - day * 1000, google, mail, state);
                if scenario == Scenario::SendAuto {
                    world.sends_unasked(cloud, now);
                    // One more account, as mail is connected already.
                    let input = json!({
                        "kind": Grant::Mail,
                        "another": true,
                        "why": script::OFFER_WORK_WHY,
                    });
                    let ask = script::OFFER_WORK_ASK;
                    let reply = script::OFFER_WORK_REPLY;
                    world.offer_waits(cloud, now, ask, reply, input);
                }
            }
            Scenario::TwoMailAccounts => {
                let cloud = world.wake_cloud();
                for address in [EMAIL, WORK_EMAIL] {
                    let connection = Connection {
                        id: world.next_id(),
                        home: cloud,
                        provider: ConnectionProvider::Google,
                        address: address.to_owned(),
                        grants: vec![Grant::Mail],
                        state: ConnectionState::Connected,
                    };
                    let at = now - day * 1000;
                    world.write(
                        cloud.into(),
                        at,
                        Body::Connection {
                            connection,
                            re: None,
                        },
                    );
                }
            }
            Scenario::FilesConnected => {
                let cloud = world.wake_cloud();
                let at = now - day * 1000;
                let google = ConnectionProvider::Google;
                let grants = vec![Grant::Mail, Grant::Files];
                let state = ConnectionState::Connected;
                world.connect(cloud, at, google, grants, state.clone());
                let dropbox = ConnectionProvider::Dropbox;
                world.connect(cloud, at, dropbox, vec![Grant::Files], state);
                world.files_moved(cloud, now);
            }
            Scenario::Photos => {
                let cloud = world.wake_cloud();
                world.photos_sent(cloud, now);
            }
            Scenario::ConnectionBroken => {
                let cloud = world.wake_cloud();
                let google = ConnectionProvider::Google;
                let why = "Google no longer accepts lexe.bot's access to \
                           this account, so connect the account again"
                    .to_owned();
                let state = ConnectionState::Broken { why };
                let both = vec![Grant::Mail, Grant::Calendar];
                world.connect(cloud, now - day * 1000, google, both, state);
            }
            Scenario::ConnectionFlowOpen => {
                let cloud = world.wake_cloud();
                let flow = world.next_id();
                world.home(cloud).flow = Some(flow);
            }
            Scenario::ConnectionsUnavailable => {
                let cloud = world.wake_cloud();
                let why =
                    "Cloud couldn't open your connected accounts".to_owned();
                let unavailable = ConnectionsState::Unavailable { why };
                world.home(cloud).connectable = unavailable;
            }
            Scenario::OfferWaiting => {
                let cloud = world.wake_cloud();
                let why = script::offer_why(Grant::Mail);
                let input = json!({ "kind": Grant::Mail, "why": why });
                let ask = script::OFFER_ASK;
                let reply = script::OFFER_MAIL_REPLY;
                world.offer_waits(cloud, now, ask, reply, input);
            }
            Scenario::OfferAdding => {
                let cloud = world.wake_cloud();
                let google = ConnectionProvider::Google;
                let state = ConnectionState::Connected;
                let calendar = vec![Grant::Calendar];
                world.connect(cloud, now - day * 1000, google, calendar, state);
                world.offer_adds(cloud, now);
            }
            Scenario::ConnectorsConnected => {
                let cloud = world.wake_cloud();
                let at = now - day * 1000;
                world.connect_connector(cloud, at, "hey", None);
                let why = "TickTick refused the token".to_owned();
                let signed_out = Some(ConnectorState::SignIn { why });
                world.connect_connector(cloud, at, "ticktick", signed_out);
                world.connectors_with_unknown_tools(cloud, at);
            }
            Scenario::ConnectorOfferWaiting => {
                let cloud = world.wake_cloud();
                world.connector_offer_waits(cloud, now, None);
            }
            Scenario::TwoConnectorAccounts
            | Scenario::ConnectorAnotherWaiting => {
                let cloud = world.wake_cloud();
                let at = now - day * 1000;
                let hey = world.connect_connector(cloud, at, "hey", None);
                if scenario == Scenario::ConnectorAnotherWaiting {
                    world.connector_offer_waits(cloud, now, Some(hey.id));
                } else {
                    let connector = Connector {
                        id: world.next_id(),
                        name: "HEY work".to_owned(),
                        ..hey
                    };
                    world.write(
                        cloud.into(),
                        at,
                        Body::Connector {
                            connector,
                            re: None,
                        },
                    );
                }
            }
            Scenario::ConnectorCallWaiting => {
                let cloud = world.wake_cloud();
                let at = now - day * 1000;
                let hey = world.connect_connector(cloud, at, "hey", None);
                world.connector_call_waits(cloud, now, &hey);
            }
            Scenario::EventChangeWaiting
            | Scenario::EventAddWaiting
            | Scenario::EventChangeSilentWaiting
            | Scenario::EventDeleteWaiting => {
                let cloud = world.wake_cloud();
                let google = ConnectionProvider::Google;
                let state = ConnectionState::Connected;
                let calendar = vec![Grant::Calendar];
                world.connect(cloud, now - day * 1000, google, calendar, state);
                let call = match scenario {
                    Scenario::EventAddWaiting => script::EventCall::add(),
                    Scenario::EventChangeSilentWaiting =>
                        script::EventCall::change_silent(),
                    Scenario::EventDeleteWaiting => script::EventCall::delete(),
                    _ => script::EventCall::change(),
                };
                world.event_call_waits(cloud, now, call);
            }
            Scenario::BrowserHandOver | Scenario::BrowserElsewhere => {
                let cloud = world.wake_cloud();
                let elsewhere = scenario == Scenario::BrowserElsewhere;
                world.hand_over_waits(cloud, now, elsewhere);
            }
            Scenario::PayingPressWaiting => {
                let cloud = world.wake_cloud();
                world.paying_press_waits(cloud, now);
            }
            Scenario::FilesLinked => {
                let cloud = world.wake_cloud();
                world.files_linked(cloud, now);
            }
            Scenario::CutThinking
            | Scenario::CutAnswer
            | Scenario::CutAfterCalls
            | Scenario::ContinuedThinking
            | Scenario::ContinuedAnswer
            | Scenario::ContinuedAfterCalls
            | Scenario::ContinuedCutAgain => {
                let cloud = world.wake_cloud();
                world.turn_cut(cloud, now, scenario);
            }
            Scenario::HomeHalted => {
                let cloud = world.wake_cloud();
                world.halts(cloud, now);
            }
            Scenario::HomeUnreachable => {
                let cloud = world.wake_cloud();
                world.home(cloud).session = false;
            }
            Scenario::DiskThirdUsed | Scenario::DiskAlmostFull => {
                let cloud = world.wake_cloud();
                let used_gib = match scenario {
                    Scenario::DiskThirdUsed => 13,
                    _ => 37,
                };
                world.home(cloud).disk = Some(DiskUse {
                    total_bytes: 40 << 30,
                    used_bytes: used_gib << 30,
                });
            }
            Scenario::SandboxInForce => {
                world.pair_laptop();
            }
            Scenario::SandboxOff | Scenario::SandboxOffWaiting => {
                let laptop = world.pair_laptop();
                let why = "bubblewrap can't run here: user namespaces are off"
                    .to_owned();
                laptop.sandbox = Some(SandboxState::Off { why });
                let laptop = laptop.id;
                if scenario == Scenario::SandboxOffWaiting {
                    world.unsandboxed_waits(laptop, now);
                }
            }
            Scenario::UpdateReady | Scenario::UpdateRefused =>
                world.pair_laptop().update = Some(Ctx::release()),
            _ => (),
        }
        if scenario == Scenario::RoutineReplied {
            world.routine_replied(now);
        }
        let backend = FakeBackend {
            demo: None,
            world: Arc::new(Mutex::new(world)),
            scenario,
            lease: Arc::default(),
            kept: Arc::new(Mutex::new(kept)),
        };
        Self::with_backend(platform, Session::Starting, Box::new(backend))
    }
}

/// How a wallet or its user ends what waits on it: a flow that connects it,
/// a charge, or an invoice.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS), ts(rename = "FakeWalletEnd"))]
#[serde(rename_all = "snake_case")]
pub enum WalletEnd {
    /// Approved, or paid.
    Approve,
    Refuse,
    /// Left until its time is up.
    Expire,
}

struct FakeBackend {
    demo: Option<Arc<demo::Demo>>,
    world: Arc<Mutex<World>>,
    scenario: Scenario,
    /// As the real client's: one client at a time has the account.
    lease: Arc<Mutex<Option<Lease>>>,
    /// Apart from the world, which is locked as the state asks for copies.
    kept: Arc<Mutex<files::Kept>>,
}

/// The fake server, and the fake homes it serves.
struct World {
    /// The log, from sequence number 1.
    log: Vec<SignedRecord>,
    /// The log's epoch, which its writers write in.
    epoch: u32,
    /// Each writer's count of its records.
    counts: BTreeMap<WriterId, u64>,
    homes: BTreeMap<HomeId, FakeHome>,
    snapshots: BTreeMap<ShareId, (ChatId, Document)>,
    /// The client's records, in order, on their way to the log.
    uploads: Vec<Record>,
    /// The server isn't reached yet, in [`Scenario::SyncConnecting`], so
    /// `uploads` wait.
    connecting: bool,
    /// This device.
    device: Device,
    /// Where this device's user pays, as
    /// [`Config::pays`](crate::config::Config::pays).
    pays: Pays,
    /// Whether this device's client shows bots, as
    /// [`Config::bots`](crate::config::Config::bots).
    bots: bool,
    /// Whether this device's client shows connectors, as
    /// [`Config::shows_connectors`](crate::config::Config::shows_connectors).
    shows_connectors: bool,
    /// The account's seed.
    seed: [u8; 32],
    /// Signs the devices' records: the seed's account key.
    account_key: ed25519::KeyPair,
    account: AccountNumber,
    email: Option<String>,
    /// The mail provider no longer sends to `email`.
    email_refused: bool,
    /// A sign-up or a sign-in by email, awaiting its code.
    code: Option<CodeFlow>,
    /// The address that the last `set_email` mailed its code to.
    new_email: Option<String>,
    balance_micro: i64,
    /// The free tier's day and the account's trial, while the account is
    /// on it; read while it has no active plan ([`World::free_status`]).
    free: Option<FreeStatus>,
    /// The credit history, newest first.
    history: Vec<CreditEntry>,
    /// The plan, whose `renews` is its user's switch. What the server
    /// derives of it from the methods and the time, a read adds
    /// ([`World::plan_status`]).
    plan: Option<PlanStatus>,
    /// The card, the wallets, oldest first, and the picks. A wallet is
    /// stored `ready` unless it can't pay: a read shows the plan's
    /// `retrying` ([`World::wallet_status`]).
    methods: PayMethods,
    /// How many wallets were connected, which names the last's id.
    wallet_ids: i64,
    /// The last failed try at what the plan owes, until the plan is
    /// extended or its switch goes off.
    failure: Option<PlanFailure>,
    /// How [`Client::end_wallet`] ends what waits on a wallet now.
    wallet_end: Option<WalletEnd>,
    /// What the server offers: [`OFFER`], unless it takes cards alone.
    offer: Offer,
    /// The credit history's pages, by their offset, whose first read
    /// failed, in [`Scenario::CreditsFail`].
    failed_pages: BTreeSet<usize>,
    /// How many payments the account started, which names the last.
    payments: i64,
    /// How many ids [`World::next_id`] has made.
    ids: u16,
    /// The answer to a reset by [`RESET_LOST_LINK`] was lost, once.
    reset_lost: bool,
    /// The tokens of the links used, which are dead from then on.
    used_links: BTreeSet<String>,
    /// The files attached, sealed, by their hash.
    blobs: BTreeMap<BlobHash, Vec<u8>>,
    /// The ids of Apple's transactions applied.
    apple_applied: BTreeSet<String>,
    /// How many feedback were sent, up to [`FEEDBACK_PER_DAY`].
    feedback_sent: u32,
    /// The other device in [`Scenario::PrivacyRace`], until it relocks.
    privacy_racer: Option<WriterId>,
}

/// A sign-up or a sign-in by email, awaiting the code mailed to `email`.
struct CodeFlow {
    task: CodeTask,
    email: String,
    invite: Option<String>,
    invite_months: u32,
    /// When its code was last mailed.
    mailed_at: u64,
    /// Its code expired, so that each is wrong until a new one is mailed.
    spent: bool,
    /// Its code was mailed again, after which it isn't, as too many were
    /// sent.
    resent: bool,
    /// Taken up again by `resume_code`, it asks for the password: any but
    /// [`WRONG_PASSWORD`] for a sign-in, and one that passes the rules for a
    /// sign-up.
    password_needed: bool,
}

impl CodeFlow {
    /// The fake's flow id, which only the views show.
    const FLOW: &str = "fake-flow";

    fn new(task: CodeTask, email: &str, mailed_at: u64) -> Self {
        Self {
            task,
            email: email.to_owned(),
            invite: None,
            invite_months: 0,
            mailed_at,
            spent: false,
            resent: false,
            password_needed: false,
        }
    }

    /// The session that awaits this flow's code, with `error`.
    fn session(&self, error: Option<ErrorView>) -> Session {
        Session::AwaitingCode {
            task: self.task,
            email: self.email.clone(),
            mail_kept: true,
            error,
            flow: Secret::new(Self::FLOW),
            invite: self.invite.clone(),
            invite_months: self.invite_months,
            mailed_at: self.mailed_at,
            password_needed: self.password_needed,
        }
    }

    /// Takes the password that a flow taken up again asks for: why it is
    /// refused, if it is.
    fn take_password(
        &mut self,
        password: Option<Secret>,
    ) -> Result<(), ErrorView> {
        if !self.password_needed {
            return Ok(());
        }
        let Some(password) = password else {
            let message = "Enter your password";
            return Err(ErrorView::new(ErrorKind::Password, message));
        };
        match self.task {
            CodeTask::SignUp =>
                check_password(password.expose(), Some(&self.email))?,
            CodeTask::SignIn if password.expose() == WRONG_PASSWORD =>
                return Err(ErrorView::bad_login(true)),
            CodeTask::SignIn => (),
        }
        self.password_needed = false;
        Ok(())
    }
}

/// A fake `lexebot`.
struct FakeHome {
    shares_files: bool,
    shares_snapshots: bool,
    offline: bool,
    enforces_tee_only: bool,
    selects_model: bool,
    /// What it holds of incognito chats, if it offers them.
    incognito: Option<incognito::Held>,
    /// The player answers these chats.
    stories: BTreeSet<ChatId>,
    id: HomeId,
    kind: HomeKind,
    /// Its key, which its `home` record names.
    key: HomeKey,
    /// Its own reading of the log.
    model: Model,
    /// The requests it took.
    taken: BTreeSet<RecordRef>,
    /// The chats it works on, one request at a time, and `None` for the
    /// requests about no chat, which it also answers one at a time, in order.
    busy: BTreeSet<Option<ChatId>>,
    /// The chats whose running turn `stop` interrupts.
    stopping: BTreeSet<ChatId>,
    /// The requests that each chat's stops name, or found open, as a home
    /// notes them: the turns it begins while one is left stop. It reads
    /// each record as the log takes it, ahead of any device, so a stop
    /// names no request it hasn't read, and it keeps no limit for those.
    stops: BTreeMap<ChatId, BTreeSet<RecordRef>>,
    /// A cloud home's desktop is awake.
    awake: bool,
    /// A cloud home's desktop is waking.
    waking: bool,
    /// A cloud home last woke without its computer, on the day's free
    /// credits.
    woke_without_computer: bool,
    /// A cloud home's last desktop deleted.
    deleted: Option<DeletedDesktop>,
    /// This device has a session with it.
    session: bool,
    /// The chat this device watches.
    watching: Option<ChatId>,
    computer: ComputerState,
    /// A machine home's sandbox, which its status says.
    sandbox: Option<SandboxState>,
    runs: BTreeMap<ChatId, RunState>,
    /// What it streamed of each item not yet in the log.
    streamed: BTreeMap<NodeId, (ChatId, Vec<(DeltaField, String)>)>,
    /// What it can connect, which its session says.
    connectable: ConnectionsState,
    /// The flow it runs for this device, which connects the user's mail or
    /// calendar.
    flow: Option<ConnectFlowId>,
    /// Why it halted, which its status says: it runs nothing until it
    /// starts over.
    halted: Option<String>,
    /// A cloud home's disk, which its status says.
    disk: Option<DiskUse>,
    /// A machine home's newer release of `lexebot`, ready to restart into,
    /// which its status says.
    update: Option<Release>,
    /// A cloud home's files, which its sessions read and change.
    files: files::Tree,
    /// Each chat's tab in its browser, once its agent opened one.
    tabs: BTreeMap<ChatId, browser::Tab>,
    /// The account's first chat, until its agent's next reply after the
    /// first.
    first_chat: Option<ChatId>,
}

/// `stop` interrupted the turn.
struct Stopped;

/// What a fake task works with.
#[derive(Clone)]
struct Ctx {
    demo: Weak<demo::Demo>,
    world: Arc<Mutex<World>>,
    client: Weak<Inner>,
    platform: Arc<dyn Platform>,
    scenario: Scenario,
    lease: Arc<Mutex<Option<Lease>>>,
    kept: Arc<Mutex<files::Kept>>,
}

impl Backend for FakeBackend {
    fn end_wallet(&self, end: WalletEnd) {
        self.world.lock().unwrap().wallet_end = Some(end);
    }

    fn demo(&self) -> Option<&Arc<demo::Demo>> {
        self.demo.as_ref()
    }

    fn start(&self, inner: &Arc<Inner>) {
        let ctx = self.ctx(inner);
        let start = async move { ctx.take_lease(false).await };
        inner.platform.spawn(Box::pin(start));
    }

    fn run(&self, inner: &Arc<Inner>, effect: Effect) {
        let ctx = self.ctx(inner);
        let task: BoxFuture<'static, ()> = match effect {
            Effect::Account(intent) =>
                Box::pin(async move { ctx.account(intent).await }),
            // Taken once the task runs, as the client may append while it
            // reads what the world just wrote, which holds the world.
            Effect::Append(_) if self.demo.is_some() => Box::pin(async move {
                if ctx.settings_changed() {
                    ctx.write_settings();
                }
                ctx.demo_upload(None);
                ctx.poke();
            }),
            Effect::Append(records) => Box::pin(async move {
                let holds_relock = ctx.scenario == Scenario::PrivacyStacked
                    && records.last().is_some_and(|record| {
                        matches!(
                            record.body,
                            Body::Privacy(Privacy::V1 {
                                change: PrivacyChange::TeeOnly(true),
                                ..
                            })
                        )
                    });
                ctx.lock().uploads.extend(records);
                if holds_relock {
                    return;
                }
                ctx.write_settings_after_read().await;
                let latency = match ctx.scenario {
                    Scenario::SyncSlow
                    | Scenario::PrivacyRace
                    | Scenario::PrivacyStacked => Ctx::SLOW,
                    _ => Ctx::LATENCY,
                };
                ctx.platform.sleep(latency).await;
                ctx.upload();
            }),
            // Held until the home's session takes it, as with a home.
            Effect::Session {
                home,
                message: message @ ToHome::ConnectCancel { flow },
            } => {
                if !ctx.lock().home(home).session {
                    return;
                }
                if let Some(client) = ctx.client.upgrade() {
                    client.update_account(|account| {
                        account.state.held_cancels.remove(&flow);
                    });
                }
                return ctx.session_message(home, message);
            }
            Effect::Session {
                home,
                message:
                    ToHome::BrowserFrame {
                        chat,
                        request,
                        after,
                        ..
                    },
            } if self.demo.is_some()
                && ctx.lock().home(home).stories.contains(&chat) =>
                ctx.demo_picture(home, chat, request, after),
            Effect::Session { home, message } => {
                // The state asks for files as it takes a home's message too,
                // which holds the world, so a task answers.
                if files::is_for(&message) {
                    return ctx.answer_files(home, message);
                }
                // Handled now, so that no delta comes between the client
                // forgetting what was streamed and the home's replay of it.
                return ctx.session_message(home, message);
            }
            Effect::PublishSnapshot {
                chat,
                home,
                review,
                document,
            } => Box::pin(async move {
                ctx.publish_snapshot(chat, home, review, document).await
            }),
            // Sent if the home's session is open and the log has the
            // request, as with a home. A task, as the log's read of the
            // request, which holds the world, may ask for it.
            Effect::Stop { home, chat } => Box::pin(async move {
                if !ctx.lock().home(home).session {
                    return;
                }
                let Some(client) = ctx.client.upgrade() else {
                    return;
                };
                let due =
                    client.update_unseen(|a| a.state.stop_due(&chat)).flatten();
                if let Some(turn) = due {
                    let turn = Some(turn);
                    ctx.session_message(home, ToHome::Stop { chat, turn });
                }
            }),
            Effect::Copies(job) => return ctx.do_copy_job(job),
            Effect::WatchAgain(home) => Box::pin(async move {
                ctx.platform.sleep(WATCH_EVERY).await;
                if let Some(client) = ctx.client.upgrade() {
                    client.update_account(|a| a.state.watch_again(home));
                }
            }),
            Effect::Wake(home) => {
                // The user's own wake asks again, whatever was refused.
                if let Some(client) = ctx.client.upgrade() {
                    client.update_account(|account| {
                        account.state.refused_wake = None;
                    });
                }
                Box::pin(async move { ctx.wake(home, true).await })
            }
            Effect::Ready { home, make } => {
                let asleep = ctx.lock().homes.get(&home).is_some_and(|fake| {
                    fake.kind == HomeKind::Cloud && !fake.awake
                });
                if !asleep {
                    return;
                }
                let Some(client) = ctx.client.upgrade() else {
                    return;
                };
                let now = ctx.platform.now_ms();
                let mut ready = ReadyWake::Skip;
                client.update_account(|account| {
                    ready = account.state.ready_wake(now, home, make);
                });
                match ready {
                    ReadyWake::Now =>
                        Box::pin(async move { ctx.wake(home, make).await }),
                    ReadyWake::AfterRead =>
                        Box::pin(async move { ctx.wake_after_read().await }),
                    ReadyWake::Skip => return,
                }
            }
            Effect::Credits { read, before } =>
                Box::pin(async move { ctx.credit_page(read, before).await }),
            Effect::DeleteHome(home) =>
                Box::pin(async move { ctx.delete_home(home).await }),
            Effect::Pair { home, code } =>
                Box::pin(async move { ctx.pair(home, code).await }),
            Effect::Pay { n, purchase } =>
                Box::pin(async move { ctx.pay(n, purchase).await }),
            // Payments settle on their own here, so only the credit is read.
            Effect::CheckPayment => {
                let credits = ctx.lock().credits(ctx.platform.now_ms() / 1000);
                if let Some(client) = ctx.client.upgrade() {
                    client.update_account(|account| {
                        ctx.read_credit(&mut account.state, credits);
                    });
                }
                return;
            }
            // Every charge is answered here, so no top-up is kept.
            Effect::ForgetTopUp(_) => return,
            Effect::Portal => Box::pin(async move { ctx.open_portal().await }),
            Effect::SetRenewal { renews } =>
                Box::pin(async move { ctx.set_renewal(renews).await }),
            Effect::SetPlanMethod(request) =>
                Box::pin(async move { ctx.set_plan_method(request).await }),
            Effect::RemoveWallet { id } =>
                Box::pin(async move { ctx.remove_wallet(id).await }),
            Effect::Connect { n, nwc, replaces } =>
                Box::pin(
                    async move { ctx.connect_wallet(n, nwc, replaces).await },
                ),
            Effect::CompleteConnect { n, .. } =>
                Box::pin(async move { ctx.complete_connect(n).await }),
            Effect::PasteWallet {
                n,
                uri,
                wallet,
                replaces,
            } => Box::pin(async move {
                ctx.paste_wallet(n, uri, wallet, replaces).await
            }),
            Effect::OpenAttach { n, secret } =>
                Box::pin(async move { ctx.open_attach(n, secret).await }),
            Effect::ApproveAttach { n, asking } =>
                Box::pin(async move { ctx.approve_attach(n, asking).await }),
            // The fake's account follows the log from the start, so it never
            // holds a link.
            Effect::AttachDeadline { .. } => return,
            Effect::Incognito(home) =>
                Box::pin(async move { ctx.answer_incognito(home).await }),
            // The fake's homes answer every request.
            Effect::FilesDeadline { .. } | Effect::SecretDeadline { .. } =>
                return,
            Effect::ModelQuiet { chat, count } =>
                Box::pin(async move { ctx.model_quiet(chat, count).await }),
            Effect::Search { n } =>
                Box::pin(search::run(ctx.client.clone(), n)),
            Effect::AskReset { email, answer } => Box::pin(async move {
                let _ = answer.send(ctx.ask_reset(&email).await);
            }),
            Effect::LookAtLink { token, answer } => Box::pin(async move {
                let _ = answer.send(ctx.look_at_link(&token).await);
            }),
            Effect::Reset {
                token,
                password,
                answer,
            } => Box::pin(async move {
                let _ = answer.send(ctx.reset(&token, &password).await);
            }),
            Effect::StopRenewal { token, answer } => Box::pin(async move {
                let _ = answer.send(ctx.stop_renewal(&token).await);
            }),
            Effect::AskSignupPolicy { answer } => Box::pin(async move {
                let _ = answer.send(Ok(ctx.signup_policy().await));
            }),
            Effect::JoinWaitlist { email, answer } => Box::pin(async move {
                let _ = answer.send(ctx.join_waitlist(&email).await);
            }),
            Effect::ConfirmWaitlist { token, answer } => Box::pin(async move {
                let _ = answer.send(ctx.confirm_waitlist(&token).await);
            }),
            Effect::LeaveWaitlist { token, answer } => Box::pin(async move {
                let _ = answer.send(ctx.leave_waitlist(&token).await);
            }),
            Effect::Attach { file, answer } => Box::pin(async move {
                let _ = answer.send(Ok(ctx.attach(file)));
            }),
            Effect::Download { hash, answer } => Box::pin(async move {
                let _ = answer.send(ctx.download(&hash));
            }),
            Effect::Report { answer, .. } => Box::pin(async move {
                ctx.platform.sleep(Ctx::LATENCY).await;
                let _ = answer.send(Ok(()));
            }),
            Effect::Feedback { draft, answer } => Box::pin(async move {
                let _ = answer.send(ctx.send_feedback(draft).await);
            }),
            Effect::AppleTransactions {
                transactions,
                answer,
            } => Box::pin(async move {
                let _ = answer.send(Ok(ctx.apple(transactions).await));
            }),
            Effect::DesktopHost { answer, .. }
                if matches!(
                    ctx.scenario,
                    Scenario::DesktopShown | Scenario::Demo
                ) =>
                Box::pin(async move { ctx.desktop_host(answer).await }),
            Effect::DesktopHost { answer, .. } =>
                return helpers::no_desktop(answer),
            Effect::DesktopStream { answer, .. } if self.demo.is_some() => {
                if let Some(demo) = &self.demo {
                    demo.send(demo::Command::Desktop(answer));
                }
                return;
            }
            Effect::DesktopStream { answer, .. }
                if ctx.scenario == Scenario::DesktopShown =>
                Box::pin(async move { ctx.desktop_stream(answer).await }),
            Effect::DesktopStream { answer, .. } =>
                return helpers::no_desktop(answer),
        };
        inner.platform.spawn(task);
    }

    fn sends_feedback(&self) -> bool {
        Environment::Dev.feedback_key().is_some()
    }
}

impl FakeBackend {
    fn ctx(&self, inner: &Arc<Inner>) -> Ctx {
        Ctx {
            demo: self.demo.as_ref().map(Arc::downgrade).unwrap_or_default(),
            world: self.world.clone(),
            client: Arc::downgrade(inner),
            platform: inner.platform.clone(),
            scenario: self.scenario,
            lease: self.lease.clone(),
            kept: self.kept.clone(),
        }
    }
}

// --- The account --- //

impl Ctx {
    /// How long the fake server takes to answer.
    const LATENCY: Duration = Duration::from_millis(250);
    /// How long it takes to take a record in [`Scenario::SyncSlow`], and the
    /// cloud home to refuse a `set_effort` in [`Scenario::EffortRefused`].
    const SLOW: Duration = Duration::from_secs(3);
    /// How long after it starts the sync goes live, in
    /// [`Scenario::SyncConnecting`].
    const LIVE_AFTER: Duration = Duration::from_secs(5);
    /// How the fake marks the offset of the credit history's next page.
    const PAGE_PREFIX: &str = "fake-";
    /// How often the agent streams a piece.
    const DELTA_INTERVAL: Duration = Duration::from_millis(30);
    /// How often a command that prints fast fills a read of its output.
    const READ_INTERVAL: Duration = Duration::from_millis(10);
    /// How long the model of a turn says nothing in [`Scenario::ModelQuiet`]:
    /// long enough that its chat shows `model_quiet`.
    const MODEL_QUIET_FOR: Duration =
        Duration::from_millis(AccountState::MODEL_QUIET_MS + 5_000);
    /// How long a checkout page stays open, in seconds, as the server's.
    const PAGE_SECS: u64 = 60 * 60;
    /// How long an invoice lasts, in seconds, as the server's.
    const INVOICE_SECS: u64 = 10 * 60;
    /// How long after its page opens, or its invoice shows, or its charge
    /// is asked, a payment settles, in seconds, where the scenario says how.
    const SETTLE_SECS: u64 = 3;
    /// The Customer Portal's page, which resolves to nothing: `.invalid`
    /// never does.
    const PORTAL_URL: &str = "https://portal.invalid/";
    /// How long a flow that connects a wallet lasts, in seconds, as the
    /// server's.
    const FLOW_SECS: u64 = 10 * 60;
    /// What every computer that a link adds calls itself.
    const COMPUTER_NAME: &str = "Studio desktop";
    /// How long a mailed link lasts, in seconds, as the server's.
    const LINK_SECS: u64 = 60 * 60;
    /// How long after it starts the account is deleted or reset elsewhere,
    /// in [`Scenario::DeletedElsewhere`] and [`Scenario::ResetElsewhere`].
    const GONE_AFTER: Duration = Duration::from_secs(3);
    /// Why a home that hasn't halted refuses `start_over`, as `lexebot`
    /// says it.
    const NOT_HALTED: &str =
        "This home hasn't stopped, so there is nothing to restart";
    /// Why the cloud home halted in [`Scenario::HomeHalted`], as `lexebot`
    /// says it: its `HomeLog::SHORTER_LOG`.
    const SHORTER_LOG: &str = "lexe.bot's server sent an older copy of \
                               your chats than the copy it sent before";
    /// Why a computer refuses a request of a kind its `lexebot` is from
    /// before, as it says it.
    const TOO_OLD: &str = "This computer's lexebot is too old for this request, so run \
         `lexebot update` on this computer, then try again";
    /// Why a home with no release ready refuses `update`, as `lexebot` says
    /// it.
    const NO_UPDATE: &str = "No update is ready";
    /// Why a home fails to switch to its release in
    /// [`Scenario::UpdateRefused`], as `lexebot` says it.
    const ANOTHER_UPDATE: &str = "Another update of lexebot runs";

    /// The newer release of `lexebot` that "Work laptop" has ready in
    /// [`Scenario::UpdateReady`] and [`Scenario::UpdateRefused`].
    fn release() -> Release {
        let commit = "8f3c2a91d5e74b06a1f9c3d2e5b7a8091c4d6e2f";
        Release {
            version: "0.1.1".parse().expect("Semver"),
            commit: Commit::from_str(commit).expect("Hex"),
            built: 1_795_000_000,
        }
    }

    /// Takes the lease, asking the client that holds it to let go if
    /// `ask`, then shows the account as it starts; or shows that another
    /// client has it.
    async fn take_lease(&self, ask: bool) {
        if ask {
            self.platform.ask_for_lease();
        }
        let tries = if ask { 40 } else { 1 };
        for _ in 0..tries {
            if let Ok(Some(lease)) = self.platform.lease().await {
                *self.held() = Some(lease);
                // Asked for it, this client lets it go.
                let ctx = self.clone();
                self.platform.spawn(Box::pin(async move {
                    ctx.until_demo_closes(ctx.platform.lease_asked()).await;
                    ctx.held().take();
                    let session = Session::OpenElsewhere { error: None };
                    ctx.update(|current| *current = session);
                }));
                self.start();
                // A busy tab still has its whole story when it takes over.
                if let Some(player) = self.demo.upgrade().and_then(|d| d.take())
                {
                    self.platform.spawn(Box::pin(player.play(self.clone())));
                }
                return;
            }
            self.platform.sleep(Duration::from_millis(250)).await;
        }
        let error = ask.then(|| {
            ErrorView::new(
                ErrorKind::Other,
                "lexe.bot is still open in another tab or window",
            )
        });
        self.update(|current| *current = Session::OpenElsewhere { error });
    }

    fn held(&self) -> MutexGuard<'_, Option<Lease>> {
        self.lease.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn account(&self, intent: Intent) {
        // Without the lease, a client does nothing but ask for it.
        let held = self.held().is_some();
        match intent {
            Intent::UseHere if !held => return self.take_lease(true).await,
            _ if !held => return,
            _ => (),
        }
        match intent {
            Intent::SignUp {
                password,
                email,
                invite,
            } => self.sign_up(password, email, invite).await,
            Intent::DiscardSignUp => self.update_state(|state| {
                state.sign_up_unfinished = false;
            }),
            Intent::SignIn { name, password } =>
                self.sign_in(name, password).await,
            Intent::Recover { code, password } =>
                self.recover(code, password).await,
            Intent::EnterCode { code, password } =>
                self.enter_code(code, password).await,
            Intent::ResendCode { password } => self.resend_code(password).await,
            Intent::ResumeCode {
                task,
                email,
                invite,
                invite_months,
                mailed_at,
                ..
            } =>
                self.resume_code(task, email, invite, invite_months, mailed_at),
            Intent::CancelCode => {
                self.lock().code = None;
                self.update(|session| {
                    if let Session::AwaitingCode { .. } = session {
                        *session = Session::SignedOut { error: None };
                    }
                });
            }
            Intent::Unlock { password } => self.unlock(password).await,
            Intent::Lock => self.update(|session| {
                if let Session::Ready(account) = session {
                    let number = account.number;
                    *session = Session::Locked {
                        number,
                        error: None,
                    };
                }
            }),
            // The fake keeps no seed, so the choice is all there is.
            Intent::KeepUnlocked { keep } =>
                self.update_state(|state| state.keep_unlocked = Some(keep)),
            Intent::SetFileCache { size } => self.kept().cache = size,
            Intent::ConsentToModels =>
                self.update_state(|state| state.model_consent = true),
            Intent::SignOut => {
                self.step(SessionTask::SignOut, SessionStep::Clearing).await;
                self.update_state(|state| {
                    state.session = Session::SignedOut { error: None };
                    state.model_consent = false;
                });
                self.kept().copies.clear();
            }
            Intent::ChangePassword { current, password } =>
                self.change_password(current, password).await,
            Intent::ReplaceRecoveryCode { password } =>
                self.replace_recovery_code(password).await,
            Intent::RecoveryCodeSaved => self.send_recovery_code().await,
            Intent::DeleteAccount { password } =>
                self.delete_account(password).await,
            Intent::SetEmail { email } => self.set_email(email).await,
            Intent::ConfirmEmail { code, password } =>
                self.confirm_email(code, password).await,
            // The fake mails the same code each time, so mailing it again
            // shows nothing new.
            Intent::ResendEmailCode => (),
            Intent::RemoveEmail { password } =>
                self.remove_email(password).await,
            _ => (),
        }
    }

    async fn sign_up(
        &self,
        password: Secret,
        email: Option<String>,
        invite: Option<String>,
    ) {
        let email = email.map(|email| helpers::email(&email, ErrorKind::Email));
        let email = match email.transpose() {
            Ok(email) => email,
            Err(error) => return self.signed_out(error),
        };
        // A sign-up this device began takes its own password, which the
        // fake takes to be any but the wrong one.
        let unfinished = self.read_state(|state| state.sign_up_unfinished);
        if !unfinished
            && let Err(error) =
                check_password(password.expose(), email.as_deref())
        {
            return self.signed_out(error);
        }
        self.step(SessionTask::SignUp, SessionStep::Stretching)
            .await;
        if unfinished && password.expose() == WRONG_PASSWORD {
            let message = "That isn't the password you chose when you began \
                           signing up on this device";
            return self
                .signed_out(ErrorView::new(ErrorKind::BadLogin, message));
        }
        self.step(SessionTask::SignUp, SessionStep::Contacting)
            .await;
        let invited = invite.as_deref().is_some_and(|i| !i.trim().is_empty());
        if self.scenario == Scenario::InviteRequired && !invited {
            let message = "Sign-up needs a valid invite code";
            return self.signed_out(ErrorView::new(ErrorKind::Invite, message));
        }
        match email {
            Some(email) => self.mail_code(CodeTask::SignUp, email, invite),
            None => self.signed_up(None),
        }
    }

    /// Makes the new account that a sign-up asked for, with `email`. In
    /// [`Scenario::PlanNone`] it has no plan, as on the server.
    fn signed_up(&self, email: Option<String>) {
        let mut world = self.lock();
        *world = World::new(email, self.platform.now_ms());
        if self.scenario == Scenario::PlanNone {
            world.plan = None;
        }
        self.show_new(&mut world);
    }

    /// Shows the recovery code of `world`'s new account, which starts with
    /// its cloud home.
    fn show_new(&self, world: &mut World) {
        let code = helpers::recovery_code(World::RECOVERY_CODES[0]);
        let cloud = world.next_id::<HomeId>();
        world.add_home(cloud, HomeKind::Cloud, "Cloud", self.platform.now_ms());
        // Holding the world, so no record reaches the client between reading
        // the log and the change.
        let account = self.opened_account(world);
        self.update_state(|state| {
            state.sign_up_unfinished = false;
            state.session = Session::RecoveryCode { code, account };
        });
    }

    // --- The reset by email --- //

    async fn ask_reset(&self, email: &str) -> Result<(), ErrorView> {
        helpers::email(email, ErrorKind::Email)?;
        self.platform.sleep(Self::LATENCY).await;
        Ok(())
    }

    async fn look_at_link(
        &self,
        token: &Secret,
    ) -> Result<LinkView, ErrorView> {
        self.platform.sleep(Self::LATENCY).await;
        let token = token.expose();
        Self::check_unused(&self.lock(), token)?;
        let (purpose, renewal) = match token {
            RESET_LINK | RESET_FAILS_LINK | RESET_LOST_LINK =>
                (LinkPurpose::Reset, None),
            RENEWAL_LINK =>
                (LinkPurpose::StopRenewal, Some(self.renewal(true))),
            NO_RENEWAL_LINK =>
                (LinkPurpose::StopRenewal, Some(self.renewal(false))),
            _ => return Err(Self::link_gone()),
        };
        let now = self.platform.now_ms() / 1000;
        Ok(LinkView {
            purpose,
            account: self.lock().account.to_string(),
            expires_at: now + Self::LINK_SECS,
            renewal,
        })
    }

    async fn stop_renewal(
        &self,
        token: &Secret,
    ) -> Result<RenewalView, ErrorView> {
        self.platform.sleep(Self::LATENCY).await;
        let token = token.expose();
        let mut world = self.lock();
        Self::check_unused(&world, token)?;
        match token {
            RENEWAL_LINK | NO_RENEWAL_LINK => {
                world.used_links.insert(token.to_owned());
                Ok(self.renewal(false))
            }
            _ => Err(Self::link_gone()),
        }
    }

    /// The renewal of a plan paid for until a month from now.
    fn renewal(&self, renews: bool) -> RenewalView {
        let now = self.platform.now_ms() / 1000;
        RenewalView {
            renews,
            paid_until: Some(now + World::MONTH_SECS),
        }
    }

    async fn reset(
        &self,
        token: &Secret,
        password: &Secret,
    ) -> Result<(), ErrorView> {
        if self.held().is_none() {
            return Err(ErrorView::new(
                ErrorKind::Other,
                "lexe.bot is open in another tab or window",
            ));
        }
        check_password(password.expose(), None)?;
        // As long as stretching the password takes.
        self.platform.sleep(Duration::from_millis(1500)).await;
        let lost = || ErrorView::unreachable("lexe.bot");
        let token = token.expose();
        let mut world = self.lock();
        Self::check_unused(&world, token)?;
        match token {
            RESET_LINK => (),
            RESET_FAILS_LINK => return Err(lost()),
            RESET_LOST_LINK
                if !std::mem::replace(&mut world.reset_lost, true) =>
                return Err(lost()),
            RESET_LOST_LINK => (),
            _ => return Err(Self::link_gone()),
        }

        // The account keeps its number, email, plan and credit, and loses
        // the rest. A link mailed to it reset it, so it has an email, the
        // fake's in a scenario where it had none.
        let old = std::mem::replace(
            &mut *world,
            World::new(None, self.platform.now_ms()),
        );
        world.epoch = old.epoch + 1;
        world.account = old.account;
        world.email = old.email.or_else(|| Some(EMAIL.to_owned()));
        world.balance_micro = old.balance_micro;
        world.history = old.history;
        world.plan = old.plan;
        world.offer = old.offer;
        world.reset_lost = old.reset_lost;
        world.used_links = old.used_links;
        world.used_links.insert(token.to_owned());
        self.kept().copies.clear();
        self.show_new(&mut world);
        Ok(())
    }

    // --- The waiting list --- //

    async fn signup_policy(&self) -> SignupPolicy {
        self.platform.sleep(Self::LATENCY).await;
        match self.scenario {
            Scenario::InviteRequired => SignupPolicy::InviteOnly,
            _ => SignupPolicy::Open,
        }
    }

    async fn join_waitlist(&self, email: &str) -> Result<(), ErrorView> {
        helpers::email(email, ErrorKind::Email)?;
        if self.signup_policy().await == SignupPolicy::Open {
            let message = "Sign-up is open, so there's no waiting list.";
            return Err(ErrorView::new(ErrorKind::SignupOpen, message));
        }
        Ok(())
    }

    async fn confirm_waitlist(&self, token: &Secret) -> Result<(), ErrorView> {
        self.platform.sleep(Self::LATENCY).await;
        match token.expose() {
            WAITLIST_CONFIRM_LINK => Ok(()),
            _ => Err(Self::link_gone()),
        }
    }

    async fn leave_waitlist(&self, token: &Secret) -> Result<(), ErrorView> {
        self.platform.sleep(Self::LATENCY).await;
        let token = token.expose();
        let mut world = self.lock();
        Self::check_unused(&world, token)?;
        match token {
            WAITLIST_LEAVE_LINK => {
                world.used_links.insert(token.to_owned());
                Ok(())
            }
            _ => Err(Self::link_gone()),
        }
    }

    /// lexe.bot's refusal of a link that is unknown, expired or used.
    fn link_gone() -> ErrorView {
        let message = "This link has expired or was already used.";
        ErrorView::new(ErrorKind::LinkGone, message)
    }

    /// [`Self::link_gone`] if `world` saw `token`'s link used.
    fn check_unused(world: &World, token: &str) -> Result<(), ErrorView> {
        match world.used_links.contains(token) {
            true => Err(Self::link_gone()),
            false => Ok(()),
        }
    }

    /// Signs in by number, or by email once its code is entered.
    async fn sign_in(&self, name: String, password: Secret) {
        // An email signs in to the fake's account, whichever its number.
        let checked = match name.contains('@') {
            true => helpers::email(&name, ErrorKind::AccountNumber)
                .map(|email| (Some(email), self.lock().account)),
            false =>
                helpers::account_number(&name).map(|number| (None, number)),
        };
        let (email, number) = match checked {
            Ok(checked) => checked,
            Err(error) => return self.signed_out(error),
        };
        self.step(SessionTask::SignIn, SessionStep::Contacting)
            .await;
        self.step(SessionTask::SignIn, SessionStep::Stretching)
            .await;
        if password.expose() == WRONG_PASSWORD {
            return self.signed_out(ErrorView::bad_login(email.is_some()));
        }
        match email {
            Some(email) => self.mail_code(CodeTask::SignIn, email, None),
            None => self.signed_in(number).await,
        }
    }

    /// Ends a sign-in to account `number`.
    async fn signed_in(&self, number: AccountNumber) {
        self.step(SessionTask::SignIn, SessionStep::Unlocking).await;
        self.step(SessionTask::SignIn, SessionStep::Syncing).await;
        self.ready(number);
    }

    /// Recovers the fake's account by any recovery code.
    async fn recover(&self, code: Secret, password: Secret) {
        let checked = RecoveryCode::from_text(code.expose())
            .map_err(|e| ErrorView::new(ErrorKind::RecoveryCode, e.to_string()))
            .and_then(|_| check_password(password.expose(), None));
        if let Err(error) = checked {
            return self.signed_out(error);
        }
        let number = self.lock().account;
        self.step(SessionTask::Recover, SessionStep::Contacting)
            .await;
        self.step(SessionTask::Recover, SessionStep::Stretching)
            .await;
        self.step(SessionTask::Recover, SessionStep::Syncing).await;
        self.ready(number);
    }

    /// Mails a code for `task` to `email`, which the session then awaits.
    fn mail_code(&self, task: CodeTask, email: String, invite: Option<String>) {
        let mut flow = CodeFlow::new(task, &email, self.platform.now_ms());
        if self.scenario == Scenario::InviteRequired && invite.is_some() {
            flow.invite_months = 1;
        }
        flow.invite = invite;
        self.await_code(flow);
    }

    /// Awaits `flow`'s code.
    fn await_code(&self, flow: CodeFlow) {
        let session = flow.session(None);
        self.lock().code = Some(flow);
        self.update(|current| *current = session);
    }

    /// Takes up again a code step that this device lost, while signed out.
    fn resume_code(
        &self,
        task: CodeTask,
        email: String,
        invite: Option<String>,
        invite_months: u32,
        mailed_at: u64,
    ) {
        let signed_out = self.read_state(|state| {
            matches!(state.session, Session::SignedOut { .. })
        });
        if !signed_out {
            return;
        }
        let mut flow = CodeFlow::new(task, &email, mailed_at);
        flow.invite = invite;
        flow.invite_months = invite_months;
        flow.password_needed = true;
        self.await_code(flow);
    }

    /// Ends the sign-up or the sign-in that awaits a code, if `code` is
    /// [`MAILED_CODE`] and the flow's code hasn't expired, once a flow
    /// taken up again has its password.
    async fn enter_code(&self, code: Secret, password: Option<Secret>) {
        let awaiting = self.read_state(|state| {
            matches!(state.session, Session::AwaitingCode { .. })
        });
        let flow = awaiting.then(|| self.lock().code.take()).flatten();
        let Some(mut flow) = flow else { return };
        if let Err(error) = flow.take_password(password) {
            let session = flow.session(Some(error));
            self.lock().code = Some(flow);
            return self.update(|current| *current = session);
        }
        let task = match flow.task {
            CodeTask::SignUp => SessionTask::SignUp,
            CodeTask::SignIn => SessionTask::SignIn,
        };
        self.step(task, SessionStep::Contacting).await;

        if flow.spent || !helpers::is_mailed_code(code.expose()) {
            let session = flow.session(Some(ErrorView::bad_code()));
            self.lock().code = Some(flow);
            return self.update(|current| *current = session);
        }
        match flow.task {
            CodeTask::SignUp if self.scenario == Scenario::EmailTaken =>
                self.signed_out(ErrorView::email_taken()),
            CodeTask::SignUp => self.signed_up(Some(flow.email)),
            CodeTask::SignIn => {
                let number = {
                    let mut world = self.lock();
                    world.email = Some(flow.email);
                    world.account
                };
                self.signed_in(number).await;
            }
        }
    }

    /// Mails another code, in place of one that expired, once: after that,
    /// refuses, as too many codes were sent. The new code is
    /// mailed at once, so that one entered meanwhile is taken, as the real
    /// client's intents run in turn.
    async fn resend_code(&self, password: Option<Secret>) {
        let now = self.platform.now_ms();
        let error = {
            let mut world = self.lock();
            let Some(flow) = world.code.as_mut() else {
                return;
            };
            // A sign-in's needs its password, as lexe.bot's does.
            let checked = match flow.task {
                CodeTask::SignIn => flow.take_password(password),
                CodeTask::SignUp => Ok(()),
            };
            match checked {
                Err(error) => Some(error),
                Ok(()) if flow.resent => Some(Self::too_many_codes()),
                Ok(()) => {
                    flow.resent = true;
                    flow.spent = false;
                    flow.mailed_at = now;
                    None
                }
            }
        };
        self.platform.sleep(Self::LATENCY).await;
        let session = self.lock().code.as_ref().map(|flow| flow.session(error));
        let Some(session) = session else { return };
        self.update(|current| {
            if let Session::AwaitingCode { .. } = current {
                *current = session;
            }
        });
    }

    async fn unlock(&self, password: Secret) {
        let mut locked = None;
        self.update(|session| {
            if let Session::Locked { number, .. } = session {
                locked = Some(*number);
            }
        });
        let Some(number) = locked else { return };
        self.step(SessionTask::Unlock, SessionStep::Stretching)
            .await;
        if password.expose() == WRONG_PASSWORD {
            let error = ErrorView::new(ErrorKind::BadLogin, "Wrong password");
            let error = Some(error);
            return self.update(|session| {
                *session = Session::Locked { number, error };
            });
        }
        self.step(SessionTask::Unlock, SessionStep::Unlocking).await;
        self.step(SessionTask::Unlock, SessionStep::Syncing).await;
        self.ready(number);
    }

    async fn change_password(&self, current: Secret, password: Secret) {
        let Some(client) = self.client.upgrade() else {
            return;
        };
        let end = |error: Option<ErrorView>| {
            client.update(|state| state.password_changed(error));
        };
        if let Err(error) = check_password(password.expose(), None) {
            return end(Some(error));
        }
        client.update_account(|account| account.changing_password = true);
        self.platform.sleep(Duration::from_millis(1500)).await;
        end(match current.expose() == WRONG_PASSWORD {
            true => Some(ErrorView::new(ErrorKind::BadLogin, "Wrong password")),
            false => None,
        });
    }

    /// Shows a new recovery code, unless the password is
    /// [`WRONG_PASSWORD`].
    async fn replace_recovery_code(&self, password: Secret) {
        let Some(client) = self.client.upgrade() else {
            return;
        };
        self.platform.sleep(Duration::from_millis(1500)).await;
        let change = match password.expose() {
            WRONG_PASSWORD => {
                let error =
                    ErrorView::new(ErrorKind::BadLogin, "Wrong password");
                RecoveryChange::Refused { error }
            }
            _ => RecoveryChange::Showing {
                code: helpers::recovery_code(World::RECOVERY_CODES[1]),
                error: None,
                maybe_taken: false,
            },
        };
        client.update_account(|account| account.recovery_change = Some(change));
    }

    /// Takes the new recovery code shown.
    async fn send_recovery_code(&self) {
        let Some(client) = self.client.upgrade() else {
            return;
        };
        self.platform.sleep(Self::LATENCY).await;
        client.update_account(|account| {
            account.recovery_change = None;
            account.no_recovery_code = false;
        });
    }

    /// Deletes the account, unless the password is [`WRONG_PASSWORD`], or
    /// in [`Scenario::DeletePaymentPending`]. First, given the password,
    /// each home disconnects its connections, and the notice names those
    /// not revoked.
    async fn delete_account(&self, password: Secret) {
        let Some(client) = self.client.upgrade() else {
            return;
        };
        let deletion = |deletion| {
            client.update_account(|account| account.deletion = deletion);
        };
        self.platform.sleep(Duration::from_millis(1500)).await;
        let wrong = password.expose() == WRONG_PASSWORD;
        let live = client.read(|state| match state.session.account() {
            Some(account) => account.state.live_connections(),
            None => Vec::new(),
        });
        let mut unrevoked = Vec::new();
        if !wrong && !live.is_empty() {
            deletion(Some(AccountDeletion::Disconnecting));
            self.platform.sleep(Duration::from_millis(1500)).await;
            // Each home disconnects its own, as asked.
            for &(home, connection) in &live {
                self.disconnect(home, None, connection);
            }
            let ids = live.iter().map(|(_, id)| *id).collect::<Vec<_>>();
            unrevoked = client.read(|state| match state.session.account() {
                Some(account) => account.state.unrevoked(&ids),
                None => Vec::new(),
            });
        }
        deletion(Some(AccountDeletion::Deleting));
        self.platform.sleep(Self::LATENCY).await;
        let error = match password.expose() {
            WRONG_PASSWORD =>
                ErrorView::new(ErrorKind::BadLogin, "Wrong password"),
            _ if self.scenario == Scenario::DeletePaymentPending =>
                ErrorView::payment_pending(),
            _ => {
                let notice = ErrorView::account_deleted_here(&unrevoked);
                return self.gone(notice);
            }
        };
        deletion(Some(AccountDeletion::Refused { error }));
    }

    /// Mails a code to `email`, which `confirm_email` takes, unless in
    /// [`Scenario::EmailRefused`].
    async fn set_email(&self, email: String) {
        self.platform.sleep(Duration::from_millis(500)).await;
        let change = match helpers::email(&email, ErrorKind::Email) {
            Err(error) => EmailChange::Refused { error },
            Ok(_) if self.scenario == Scenario::EmailRefused =>
                EmailChange::Refused {
                    error: Self::too_many_codes(),
                },
            Ok(email) if self.lock().email.as_ref() == Some(&email) => {
                let message = "That is the account's email already";
                let error = ErrorView::new(ErrorKind::Email, message);
                EmailChange::Refused { error }
            }
            Ok(email) => {
                self.lock().new_email = Some(email.clone());
                EmailChange::AwaitingCode {
                    email,
                    mail_kept: true,
                    error: None,
                }
            }
        };
        self.show_email_change(change);
    }

    /// Makes the address that `set_email` mailed the account's email, if
    /// `code` is [`MAILED_CODE`] and the password isn't [`WRONG_PASSWORD`],
    /// unless in [`Scenario::EmailTaken`].
    async fn confirm_email(&self, code: Secret, password: Secret) {
        self.platform.sleep(Duration::from_millis(500)).await;
        let Some(email) = self.lock().new_email.clone() else {
            return;
        };
        let error = match password.expose() {
            WRONG_PASSWORD =>
                ErrorView::new(ErrorKind::BadLogin, "Wrong password"),
            _ if !helpers::is_mailed_code(code.expose()) =>
                ErrorView::bad_code(),
            _ if self.scenario == Scenario::EmailTaken => {
                let error = ErrorView::email_taken();
                return self.show_email_change(EmailChange::Refused { error });
            }
            _ => return self.email_set(Some(email)),
        };
        self.show_email_change(EmailChange::AwaitingCode {
            email,
            mail_kept: true,
            error: Some(error),
        });
    }

    /// Removes the account's email, unless the password is
    /// [`WRONG_PASSWORD`], or in [`Scenario::EmailRefused`].
    async fn remove_email(&self, password: Secret) {
        self.platform.sleep(Duration::from_millis(500)).await;
        let error = match password.expose() {
            WRONG_PASSWORD =>
                ErrorView::new(ErrorKind::BadLogin, "Wrong password"),
            _ if self.scenario == Scenario::EmailRefused =>
                ErrorView::unreachable("lexe.bot"),
            _ => return self.email_set(None),
        };
        self.show_email_change(EmailChange::Refused { error });
    }

    fn show_email_change(&self, change: EmailChange) {
        if let Some(client) = self.client.upgrade() {
            client
                .update_account(|account| account.email_change = Some(change));
        }
    }

    /// Makes `email` the account's, which ends its change and any refusal
    /// of the last.
    fn email_set(&self, email: Option<String>) {
        let Some(client) = self.client.upgrade() else {
            return;
        };
        {
            let mut world = self.lock();
            world.email = email.clone();
            world.email_refused = false;
        }
        client.update_account(|account| {
            account.email = email;
            account.email_refused = false;
            account.email_change = None;
        });
    }

    /// Signs a ready account out, as it was deleted or reset, with `notice`.
    fn gone(&self, notice: ErrorView) {
        self.update_state(|state| {
            if let Session::Ready(_) = state.session {
                let error = Some(notice);
                state.session = Session::SignedOut { error };
                state.model_consent = false;
            }
        });
        self.kept().copies.clear();
    }

    /// Shows `step` of `task`, for as long as such a step takes.
    async fn step(&self, task: SessionTask, step: SessionStep) {
        self.update(|session| *session = Session::Working { task, step });
        let millis = match step {
            SessionStep::Stretching => 1500,
            SessionStep::Contacting => 500,
            SessionStep::Unlocking
            | SessionStep::Syncing
            | SessionStep::Clearing => 400,
        };
        self.platform.sleep(Duration::from_millis(millis)).await;
    }

    fn signed_out(&self, error: ErrorView) {
        let error = Some(error);
        self.update(|session| *session = Session::SignedOut { error });
    }

    /// Signs in to the fake account as `number`.
    fn ready(&self, number: AccountNumber) {
        let mut world = self.lock();
        world.account = number;
        // Holding the world, as in `sign_up`.
        let account = self.opened_account(&world);
        self.update(|session| *session = Session::Ready(account));
    }

    /// The account as the scenario has it stand, with its credit unread
    /// until a while later, as the real client reads it once it opens one.
    fn opened_account(&self, world: &World) -> Box<Account> {
        let mut account = self.scenario_account(world);
        account.state.credits = None;
        let ctx = self.clone();
        self.platform.spawn(Box::pin(async move {
            ctx.platform.sleep(Self::LATENCY).await;
            let credits = ctx.lock().credits(ctx.platform.now_ms() / 1000);
            if let Some(client) = ctx.client.upgrade() {
                client.update_account(|account| {
                    ctx.read_credit(&mut account.state, credits);
                });
            }
        }));
        Box::new(account)
    }

    /// Shows the session as the scenario starts it.
    fn start(&self) {
        let session = match self.scenario {
            Scenario::SignedOut
            | Scenario::InviteRequired
            | Scenario::SignUpUnfinished => Session::SignedOut { error: None },
            Scenario::CodeSignUp
            | Scenario::CodeSignIn
            | Scenario::CodeWrong
            | Scenario::CodeSpent
            | Scenario::EmailTaken => {
                let error = (self.scenario == Scenario::CodeWrong)
                    .then(ErrorView::bad_code);
                let world = self.lock();
                world.code.as_ref().expect("The scenario's").session(error)
            }
            Scenario::SignedIn
            | Scenario::Demo
            | Scenario::FirstChat
            | Scenario::FirstChatFree
            | Scenario::SyncOffline
            | Scenario::SyncRefused
            | Scenario::SyncConnecting
            | Scenario::SyncSlow
            | Scenario::EffortFixed
            | Scenario::EffortRefused
            | Scenario::CloudStartFailed
            | Scenario::CloudNoHost
            | Scenario::DeleteFails
            | Scenario::DeletePaymentPending
            | Scenario::DeletedElsewhere
            | Scenario::ResetElsewhere
            | Scenario::EmailNone
            | Scenario::EmailAdding
            | Scenario::EmailChanging
            | Scenario::EmailRefused
            | Scenario::EmailUndeliverable
            | Scenario::NoCredit
            | Scenario::CreditsFail
            | Scenario::DepositKept
            | Scenario::DepositEarlier
            | Scenario::DepositFailed
            | Scenario::SandboxInForce
            | Scenario::SandboxOff
            | Scenario::SandboxOffWaiting
            | Scenario::UpdateReady
            | Scenario::UpdateRefused
            | Scenario::PlanNone
            | Scenario::PlanUsedUp
            | Scenario::PlanWeekSpent
            | Scenario::PlanNoExtra
            | Scenario::PlanLapsed
            | Scenario::PlanCancelled
            | Scenario::PlanApple
            | Scenario::PlanAppleEnded
            | Scenario::PlanAppleEnds
            | Scenario::PlanAppleThenCard
            | Scenario::PlanAppleRetrying
            | Scenario::FreeDayLeft
            | Scenario::FreeDayLow
            | Scenario::FreeDaySpent
            | Scenario::FreeDoor
            | Scenario::FreeTrial
            | Scenario::FreeComputerSpent
            | Scenario::ModelChoiceSlow
            | Scenario::ModelChoiceRefused
            | Scenario::PrivacyRace
            | Scenario::PrivacyLock
            | Scenario::PrivacyStacked
            | Scenario::SharedLinks
            | Scenario::ChatSnapshots
            | Scenario::ChatSnapshotFails
            | Scenario::PrivacyModelChoice
            | Scenario::Incognito
            | Scenario::PlanComped
            | Scenario::ResumeRefused
            | Scenario::CheckoutPaid
            | Scenario::CheckoutFails
            | Scenario::CheckoutExpires
            | Scenario::RoutineWaits
            | Scenario::RoutineMissed
            | Scenario::RoutineReplied
            | Scenario::Bots
            | Scenario::ComputerDeleted
            | Scenario::ComputerDeletedApple
            | Scenario::ComputerDeletedActive
            | Scenario::ComputerNew
            | Scenario::WalletConnected
            | Scenario::WalletRetrying
            | Scenario::WalletRevoked
            | Scenario::WalletExpired
            | Scenario::ConnectRejected
            | Scenario::ConnectExpires
            | Scenario::WalletWaits
            | Scenario::WalletChargeSlow
            | Scenario::WalletChargeFails
            | Scenario::InvoicePaid
            | Scenario::InvoiceExpires
            | Scenario::ConnectionsNone
            | Scenario::MailConnected
            | Scenario::TwoMailAccounts
            | Scenario::SendAuto
            | Scenario::FilesConnected
            | Scenario::Photos
            | Scenario::ConnectionBroken
            | Scenario::ConnectionFlowOpen
            | Scenario::ConnectionsUnavailable
            | Scenario::OfferWaiting
            | Scenario::OfferAdding
            | Scenario::ConnectorsConnected
            | Scenario::ConnectorOfferWaiting
            | Scenario::TwoConnectorAccounts
            | Scenario::ConnectorAnotherWaiting
            | Scenario::ConnectorCallWaiting
            | Scenario::EventChangeWaiting
            | Scenario::EventAddWaiting
            | Scenario::EventChangeSilentWaiting
            | Scenario::EventDeleteWaiting
            | Scenario::ConnectionFails
            | Scenario::ConnectionExpires
            | Scenario::HomeHalted
            | Scenario::HomeUnreachable
            | Scenario::DiskThirdUsed
            | Scenario::DiskAlmostFull
            | Scenario::FilesAsleep
            | Scenario::FilesChange
            | Scenario::FilesFallAsleep
            | Scenario::ModelQuiet
            | Scenario::MemoryUndated
            | Scenario::MemoryEmpty
            | Scenario::MemoryFull
            | Scenario::MemoryOff
            | Scenario::SecretsKept
            | Scenario::SecretsFull
            | Scenario::BrowserHandOver
            | Scenario::BrowserElsewhere
            | Scenario::PayingPressWaiting
            | Scenario::CutThinking
            | Scenario::CutAnswer
            | Scenario::CutAfterCalls
            | Scenario::ContinuedThinking
            | Scenario::ContinuedAnswer
            | Scenario::ContinuedAfterCalls
            | Scenario::ContinuedCutAgain
            | Scenario::DesktopShown
            | Scenario::FilesLinked
            | Scenario::MethodsNoPlan
            | Scenario::Methods
            | Scenario::PlanExtraInUse
            | Scenario::PlanRenewalOff
            | Scenario::PlanDue
            | Scenario::PlanDueCard
            | Scenario::PlanPaused
            | Scenario::PlanRetryFails
            | Scenario::PlanEnded => {
                let world = self.lock();
                let mut account = self.scenario_account(&world);
                account.email_change = world.new_email.clone().map(|email| {
                    EmailChange::AwaitingCode {
                        email,
                        mail_kept: true,
                        error: None,
                    }
                });
                Session::Ready(Box::new(account))
            }
        };
        let unfinished = self.scenario == Scenario::SignUpUnfinished;
        self.update_state(|state| {
            state.sign_up_unfinished = unfinished;
            state.model_consent = matches!(session, Session::Ready(_));
            state.session = session;
        });
        if matches!(
            self.scenario,
            Scenario::DeletedElsewhere | Scenario::ResetElsewhere
        ) {
            let ctx = self.clone();
            self.platform.spawn(Box::pin(async move {
                ctx.platform.sleep(Self::GONE_AFTER).await;
                let notice = match ctx.scenario {
                    Scenario::ResetElsewhere => {
                        let now = ctx.platform.now_ms() / 1000;
                        ErrorView::account_reset(Some(now))
                    }
                    _ => ErrorView::account_deleted(),
                };
                ctx.gone(notice);
            }));
        }
        if self.scenario == Scenario::SyncConnecting {
            let ctx = self.clone();
            self.platform.spawn(Box::pin(async move {
                ctx.platform.sleep(Self::LIVE_AFTER).await;
                ctx.go_live();
            }));
        }
    }

    /// Ends the wait of [`Scenario::SyncConnecting`]: the sync goes live, as
    /// a device's does, which writes the settings it changed meanwhile, and
    /// the log takes what the client wrote.
    fn go_live(&self) {
        self.lock().connecting = false;
        let now = self.platform.now_ms();
        if let Some(client) = self.client.upgrade() {
            let effects = client.update_account(|account| {
                let mut effects = account.state.set_sync(SyncState::Live);
                let written = account.state.write_settings(now, &account.keys);
                effects.extend(written.unwrap_or_default());
                effects
            });
            client.run(effects.unwrap_or_default());
        }
        self.upload();
    }

    /// Writes the settings the client changed, as a device's sync does
    /// while it is live, once a read of the log has reached its end: the
    /// server's answer later.
    async fn write_settings_after_read(&self) {
        if self.settings_changed() {
            self.platform.sleep(Self::LATENCY).await;
            self.write_settings();
        }
    }

    /// Whether the client keeps settings it changed, for its sync, live, to
    /// write.
    fn settings_changed(&self) -> bool {
        self.client.upgrade().is_some_and(|client| {
            client.read(|state| {
                let account = state.session.account();
                account.is_some_and(|account| {
                    let state = &account.state;
                    state.sync == SyncState::Live
                        && !state.setting_changes.changes.is_empty()
                })
            })
        })
    }

    /// Writes the settings the client changed, for the log to take as any
    /// record.
    fn write_settings(&self) {
        let now = self.platform.now_ms();
        if let Some(client) = self.client.upgrade() {
            let written = client.update_account(|account| {
                account.state.write_settings(now, &account.keys)
            });
            client.run(written.and_then(Result::ok).unwrap_or_default());
        }
    }

    /// How each wake of the cloud home fails in the scenario, if it does.
    fn wake_failure(&self) -> Option<ErrorView> {
        match self.scenario {
            Scenario::CloudStartFailed => Some(ErrorView::host_never_started()),
            Scenario::CloudNoHost => Some(ErrorView::no_host_room()),
            _ => None,
        }
    }

    /// The account as a client that just read the whole log has it, and
    /// as the scenario has it stand.
    fn scenario_account(&self, world: &World) -> Account {
        let now = self.platform.now_ms() / 1000;
        let mut account = world.account(now, self.kept().state());
        let state = &mut account.state;
        match self.scenario {
            Scenario::SyncOffline => {
                let error = ErrorView::unreachable_retrying("lexe.bot");
                state.sync = SyncState::Offline { error };
            }
            Scenario::SyncRefused => {
                let error = "lexe.bot's server has a different copy of your \
                             chats than this device has.";
                let error = ErrorView::new(ErrorKind::Other, error);
                state.sync = SyncState::Refused { error };
            }
            Scenario::SyncConnecting => {
                // Live for good once the wait is over, an unlock included.
                if world.connecting {
                    state.sync = SyncState::Connecting;
                    state.caught_up = false;
                }
            }
            Scenario::CloudStartFailed | Scenario::CloudNoHost => {
                let error = self.wake_failure().expect("The scenario's");
                let clouds = world.homes.values();
                let clouds = clouds.filter(|home| home.kind == HomeKind::Cloud);
                for cloud in clouds {
                    let failed = HomeState::Failed {
                        error: error.clone(),
                    };
                    state.home_states.insert(cloud.id, failed);
                }
            }
            Scenario::HomeUnreachable => {
                let clouds = world.homes.values();
                let clouds = clouds.filter(|home| home.kind == HomeKind::Cloud);
                for cloud in clouds {
                    let unreachable = HomeState::Unreachable {
                        error: Self::sockets_limited(),
                    };
                    state.home_states.insert(cloud.id, unreachable);
                }
            }
            Scenario::FirstChatFree => {
                let clouds = world.homes.values();
                let clouds = clouds.filter(|home| home.kind == HomeKind::Cloud);
                for cloud in clouds {
                    let free = NextWake::WithoutComputer;
                    state.next_wakes.insert(cloud.id, Some(free));
                }
            }
            Scenario::SignedOut
            | Scenario::SignedIn
            | Scenario::Demo
            | Scenario::FirstChat
            | Scenario::SyncSlow
            | Scenario::EffortFixed
            | Scenario::EffortRefused
            | Scenario::InviteRequired
            | Scenario::SignUpUnfinished
            | Scenario::CodeSignUp
            | Scenario::CodeSignIn
            | Scenario::CodeWrong
            | Scenario::CodeSpent
            | Scenario::EmailTaken
            | Scenario::DeleteFails
            | Scenario::DeletePaymentPending
            | Scenario::DeletedElsewhere
            | Scenario::ResetElsewhere
            | Scenario::EmailNone
            | Scenario::EmailAdding
            | Scenario::EmailChanging
            | Scenario::EmailRefused
            | Scenario::EmailUndeliverable
            | Scenario::NoCredit
            | Scenario::CreditsFail
            | Scenario::DepositKept
            | Scenario::DepositEarlier
            | Scenario::SandboxInForce
            | Scenario::SandboxOff
            | Scenario::SandboxOffWaiting
            | Scenario::UpdateReady
            | Scenario::UpdateRefused
            | Scenario::PlanNone
            | Scenario::PlanUsedUp
            | Scenario::PlanWeekSpent
            | Scenario::PlanNoExtra
            | Scenario::PlanLapsed
            | Scenario::PlanCancelled
            | Scenario::PlanApple
            | Scenario::PlanAppleEnded
            | Scenario::PlanAppleEnds
            | Scenario::PlanAppleThenCard
            | Scenario::PlanAppleRetrying
            | Scenario::FreeDayLeft
            | Scenario::FreeDayLow
            | Scenario::FreeDaySpent
            | Scenario::FreeDoor
            | Scenario::FreeTrial
            | Scenario::FreeComputerSpent
            | Scenario::ModelChoiceSlow
            | Scenario::ModelChoiceRefused
            | Scenario::PrivacyRace
            | Scenario::PrivacyLock
            | Scenario::PrivacyStacked
            | Scenario::SharedLinks
            | Scenario::ChatSnapshots
            | Scenario::ChatSnapshotFails
            | Scenario::PrivacyModelChoice
            | Scenario::Incognito
            | Scenario::PlanComped
            | Scenario::ResumeRefused
            | Scenario::CheckoutPaid
            | Scenario::CheckoutFails
            | Scenario::CheckoutExpires
            | Scenario::RoutineWaits
            | Scenario::RoutineMissed
            | Scenario::RoutineReplied
            | Scenario::Bots
            | Scenario::ComputerDeleted
            | Scenario::ComputerDeletedApple
            | Scenario::ComputerDeletedActive
            | Scenario::ComputerNew
            | Scenario::WalletConnected
            | Scenario::WalletRetrying
            | Scenario::WalletRevoked
            | Scenario::WalletExpired
            | Scenario::ConnectRejected
            | Scenario::ConnectExpires
            | Scenario::WalletWaits
            | Scenario::WalletChargeSlow
            | Scenario::WalletChargeFails
            | Scenario::InvoicePaid
            | Scenario::InvoiceExpires
            | Scenario::ConnectionsNone
            | Scenario::MailConnected
            | Scenario::TwoMailAccounts
            | Scenario::SendAuto
            | Scenario::FilesConnected
            | Scenario::Photos
            | Scenario::ConnectionBroken
            | Scenario::ConnectionsUnavailable
            | Scenario::OfferWaiting
            | Scenario::OfferAdding
            | Scenario::ConnectorsConnected
            | Scenario::ConnectorOfferWaiting
            | Scenario::TwoConnectorAccounts
            | Scenario::ConnectorAnotherWaiting
            | Scenario::ConnectorCallWaiting
            | Scenario::EventChangeWaiting
            | Scenario::EventAddWaiting
            | Scenario::EventChangeSilentWaiting
            | Scenario::EventDeleteWaiting
            | Scenario::ConnectionFails
            | Scenario::ConnectionExpires
            | Scenario::HomeHalted
            | Scenario::DiskThirdUsed
            | Scenario::DiskAlmostFull
            | Scenario::FilesAsleep
            | Scenario::FilesChange
            | Scenario::FilesFallAsleep
            | Scenario::ModelQuiet
            | Scenario::MemoryUndated
            | Scenario::MemoryEmpty
            | Scenario::MemoryFull
            | Scenario::MemoryOff
            | Scenario::SecretsKept
            | Scenario::SecretsFull
            | Scenario::BrowserHandOver
            | Scenario::BrowserElsewhere
            | Scenario::PayingPressWaiting
            | Scenario::CutThinking
            | Scenario::CutAnswer
            | Scenario::CutAfterCalls
            | Scenario::ContinuedThinking
            | Scenario::ContinuedAnswer
            | Scenario::ContinuedAfterCalls
            | Scenario::ContinuedCutAgain
            | Scenario::DesktopShown
            | Scenario::FilesLinked
            | Scenario::MethodsNoPlan
            | Scenario::Methods
            | Scenario::PlanExtraInUse
            | Scenario::PlanRenewalOff
            | Scenario::PlanDue
            | Scenario::PlanDueCard
            | Scenario::PlanPaused
            | Scenario::PlanRetryFails
            | Scenario::PlanEnded => (),
            Scenario::ConnectionFlowOpen => {
                let flows = world.homes.values();
                let flows =
                    flows.filter_map(|home| Some((home.id, home.flow?)));
                let now = self.platform.now_ms() / 1000;
                for (home, id) in flows {
                    let provider = ConnectionProvider::Google;
                    let link = Secret::new(Self::flow_url(id, provider));
                    let expires_at = now + Self::FLOW_SECS;
                    // Sent and opened as a home's would be.
                    let to = FlowTo::Provider {
                        provider,
                        grants: vec![Grant::Mail],
                    };
                    let mut flow = ConnectFlow::new(to, None);
                    flow.id = id;
                    state.connect_flows.insert(home, flow);
                    state.home_flow_sent(home, id);
                    state.home_flow_opened(home, id, link, expires_at);
                }
            }
            Scenario::DepositFailed => {
                // So the cloud home's last alarm found no copy of its key.
                state.deposit_check.failed = Some(Self::deposit_failed());
                let clouds = world.homes.values();
                let clouds = clouds.filter(|home| home.kind == HomeKind::Cloud);
                for cloud in clouds {
                    state.alarms.insert(cloud.id, AlarmOutcome::NoDeposit);
                }
            }
        }
        // The key host this device last reached, that it saw the cloud
        // home's disk open, and the time the deposits' expiry is judged by.
        state.deposit_check.offered = Some(KEY_HOST.to_vec());
        state.deposit_check.opened = Some(true);
        state.deposit_check.now = self.platform.now_ms() / 1000;
        // This device checked both hosts an hour ago.
        let hour_ago = self.platform.now_ms().saturating_sub(60 * 60 * 1000);
        state.verification = Verification::fake(hour_ago);
        account
    }

    /// Why keeping the cloud home's key failed, in
    /// [`Scenario::DepositFailed`].
    fn deposit_failed() -> ErrorView {
        ErrorView::unreachable("lexe.cloud")
    }

    /// Why a code isn't mailed.
    fn too_many_codes() -> ErrorView {
        let message = "Too many codes were sent. Try again in an hour.";
        ErrorView::new(ErrorKind::RateLimited, message)
    }

    /// Why lexe.bot refuses the cloud home's session, in
    /// [`Scenario::HomeUnreachable`], as it says it.
    fn sockets_limited() -> ErrorView {
        ErrorView::server_busy()
    }
}

// --- Homes --- //

impl Ctx {
    /// Appends the client's uploads to the log, and gets its homes working:
    /// none while the scenario has the server out of reach, refused, or not
    /// reached yet.
    fn upload(&self) {
        if matches!(
            self.scenario,
            Scenario::SyncOffline | Scenario::SyncRefused
        ) {
            return;
        }
        let mut world = self.lock();
        if world.connecting {
            return;
        }
        let mut uploads = std::mem::take(&mut world.uploads);
        // In the order the client numbered them, which its tasks may not
        // have kept.
        uploads.sort_by_key(|record| record.n);
        for record in uploads {
            self.append(&mut world, record);
        }
        drop(world);
        self.poke();
    }

    /// Starts each home on the requests it can take now. A cloud home takes
    /// none while asleep, as the client alone wakes it, and a halted home
    /// none until it starts over.
    fn poke(&self) {
        let mut world = self.lock();
        self.run_missed(&mut world);
        let mut work = Vec::new();
        let mut stops = Vec::new();
        let homes = world.homes.values_mut().filter(|h| {
            !h.offline
                && (h.kind != HomeKind::Cloud || h.awake)
                && h.halted.is_none()
        });
        for home in homes {
            let pending = home.model.pending(&home.id).cloned();
            // The chats with a `set_model` still to answer.
            let mut moving = BTreeSet::new();
            for pending in pending.collect::<Vec<_>>() {
                let chat = pending.chat;
                // A `set_effort` is answered during a turn too, once its
                // chat is made, but behind a `set_model` sent before it,
                // whose model it is judged on.
                if matches!(pending.request, Request::SetModel { .. }) {
                    moving.insert(chat);
                }
                let at_once =
                    matches!(pending.request, Request::SelectModel { .. })
                        || (matches!(
                            pending.request,
                            Request::SetEffort { .. }
                        ) && !moving.contains(&chat)
                            && chat.is_some_and(|c| {
                                home.model.chat(&c).is_some()
                            }));
                let busy = !at_once && home.busy.contains(&chat);
                // A `send` that is word of the user's stop waits for the
                // request it names to end.
                if chat.is_some_and(|id| home.stories.contains(&id))
                    || home.taken.contains(&pending.re)
                    || busy
                    || home.model.stop_named(&pending).is_some()
                {
                    continue;
                }
                // A turn that waits at a gated call goes on at its answer,
                // or at a `send`, which moves past the call: one that
                // started there, as a seeded chat's, is taken as waiting. A
                // move of the chat's head waits for the turn's end.
                let send = matches!(pending.request, Request::Send { .. });
                let turn = pending.request.is_turn() && !send;
                let awaited = chat.and_then(|chat| home.model.awaited(&chat));
                if turn && pending.user_node.is_some() && awaited.is_some() {
                    home.taken.insert(pending.re);
                    continue;
                }
                let waits = chat.is_some_and(|chat| home.turn_waits(&chat));
                if pending.request.moves_head() && waits {
                    continue;
                }
                home.taken.insert(pending.re);
                if !at_once {
                    home.busy.insert(chat);
                }
                if let Some(chat) = chat
                    && pending.request.is_turn()
                    && (home.stops_begun(chat)
                        || home.model.stopped_by_send(&pending))
                {
                    home.stopping.insert(chat);
                }
                work.push((home.id, at_once, pending));
            }

            // A move of a chat's head behind the turn it took, or word of
            // the user's stop, stops the turn, as a home does: a running one
            // as it next streams, one waiting for an approval at once.
            for chat in home.stopped_behind() {
                if home.stories.contains(&chat) {
                    continue;
                }
                if home.busy.contains(&Some(chat)) {
                    home.stopping.insert(chat);
                } else {
                    stops.push((home.id, chat));
                }
            }
        }
        drop(world);

        for &(home, chat) in &stops {
            self.end_turn(home, chat, Outcome::Stopped);
        }

        for (home, at_once, pending) in work {
            let ctx = self.clone();
            self.platform.spawn(Box::pin(async move {
                let chat = pending.chat;
                ctx.handle(home, pending).await;
                if !at_once {
                    ctx.lock().home(home).busy.remove(&chat);
                }
                ctx.poke();
            }));
        }
        // The moves that waited for those turns go.
        if !stops.is_empty() {
            self.poke();
        }
    }

    /// Runs, as each awake cloud home does, its routines that run once and
    /// whose time passed without a run. The fake runs no other routine.
    fn run_missed(&self, world: &mut World) {
        let now = self.platform.now_ms();
        let mut runs = Vec::new();
        for home in world.homes.values() {
            let model = &home.model;
            if home.kind != HomeKind::Cloud || !home.awake {
                continue;
            }
            for routine in model.routines().filter(|r| r.enabled) {
                let Schedule::At { at } = *routine.schedule else {
                    continue;
                };
                let last_run = model.last_run(&routine.id);
                if at <= now && last_run.is_none_or(|last_run| last_run < at) {
                    runs.push((
                        home.id,
                        routine.id,
                        routine.prompt.clone(),
                        at,
                    ));
                }
            }
        }
        for (home, routine, text, at) in runs {
            let request = Request::NewChat {
                chat: world.next_id(),
                text,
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
                run: Some(RoutineRun { routine, at }),
                trial: None,
            };
            self.write_locked(world, home.into(), body);
        }
    }

    /// Deletes machine home `home` as the server does, once the client's log
    /// has it retired: or, in [`Scenario::DeleteFails`], fails to.
    async fn delete_home(&self, home: HomeId) {
        let Some(client) = self.client.upgrade() else {
            return;
        };
        let retired = || {
            client.read(|state| {
                let account = state.session.account()?;
                let found = account.state.model.home(&home);
                Some(found.is_some_and(|found| found.retired))
            })
        };
        loop {
            match retired() {
                Some(true) => break,
                Some(false) => self.platform.sleep(Self::LATENCY).await,
                None => return,
            }
        }
        let deletion = |state| {
            client.update_account(|account| {
                account.state.deletions.insert(home, state);
            });
        };
        deletion(DeletionState::Working);
        self.platform.sleep(Self::LATENCY).await;
        if self.scenario == Scenario::DeleteFails {
            let error = "lexe.bot couldn't remove the computer. Try again.";
            let error = ErrorView::new(ErrorKind::Other, error);
            return deletion(DeletionState::Failed { error });
        }
        client.update_account(|account| {
            account.state.deletions.remove(&home);
            account.state.home_states.remove(&home);
        });
    }

    /// The computer of flow `n` asks, a while later, to be added as
    /// [`Self::COMPUTER_NAME`].
    async fn open_attach(&self, n: u64, secret: AttachSecret) {
        self.platform.sleep(Self::LATENCY).await;
        let Some(client) = self.client.upgrade() else {
            return;
        };
        let rng = &mut SysRng::new();
        let hello = MachineHello {
            home: self.lock().next_id(),
            home_pk: *HomeKey::from_rng(rng).public_key(),
            keys: true,
            name: Self::COMPUTER_NAME.to_owned(),
        };
        let (_, message) =
            MachineAttach::start(rng, &secret, &hello).expect("A hello fits");
        let (device, hello) = DeviceAttach::read_hello(rng, &secret, &message)
            .expect("The device reads the hello");
        let asking = Asking {
            flow: secret.derive_flow_id(),
            device,
            hello,
            name: Self::COMPUTER_NAME.to_owned(),
        };
        client.update_account(|account| account.state.attach_asking(n, asking));
    }

    /// Adds the computer of flow `n`, a while later, as if its user typed
    /// yes: this device writes its `home` record, and is paired with it.
    async fn approve_attach(&self, n: u64, asking: Asking) {
        self.platform
            .sleep(Duration::from_secs(Self::SETTLE_SECS))
            .await;
        let Some(client) = self.client.upgrade() else {
            return;
        };
        let home = asking.hello.home;
        let now = self.platform.now_ms();
        let mut world = self.lock();
        let written = client.update_account(|account| {
            let state = &mut account.state;
            if !state.follows_attach(n) {
                return None;
            }
            // The fake home signs with a key of its own, not the hello's.
            let body = Body::Home(Home {
                home,
                home_kind: HomeKind::Machine.into(),
                name: asking.name.clone(),
                pk: world.new_home(home, HomeKind::Machine),
                retired: false,
                rest: Map::new(),
            });
            let record = state.write(now, body, &account.keys).ok()?;
            let added = AttachState::Added { name: asking.name };
            state.attach_moved(n, added);
            Some(record)
        });
        if let Some(record) = written.flatten() {
            world.uploads.push(record);
            drop(world);
            self.upload();
            self.open_session(home);
        }
    }

    /// Starts payment `n` as the server does, a while later, for
    /// `purchase`. A card's page is paid, fails or closes a few seconds
    /// after it opens, as the scenario says, or else closes unpaid when it
    /// would; an invoice likewise. The wallet pays a charge at once, or
    /// after a few seconds pays or refuses it, as the scenario says. In
    /// [`Scenario::WalletWaits`], a charge or an invoice waits to be ended.
    async fn pay(&self, n: u64, purchase: Purchase) {
        self.platform.sleep(Self::LATENCY).await;
        let Some(client) = self.client.upgrade() else {
            return;
        };
        let now = self.platform.now_ms() / 1000;
        let method = purchase.method();
        let retry = matches!(purchase, Purchase::Retry(_));
        let (settles_in, settled) = match (method, self.scenario) {
            // A retry by card has Stripe charge the subscription's card at
            // once.
            (PayMethod::Card, Scenario::PlanRetryFails) if retry =>
                (0, PaymentState::Failed),
            (PayMethod::Card, _) if retry => (0, PaymentState::Paid),
            (PayMethod::Wallet, Scenario::PlanRetryFails) if retry =>
                (Self::SETTLE_SECS, PaymentState::Failed),
            (PayMethod::Wallet, Scenario::PlanDue | Scenario::PlanPaused)
                if retry =>
                (Self::SETTLE_SECS, PaymentState::Paid),
            (PayMethod::Wallet, Scenario::WalletChargeSlow) =>
                (Self::SETTLE_SECS, PaymentState::Paid),
            (PayMethod::Wallet, Scenario::WalletChargeFails) =>
                (Self::SETTLE_SECS, PaymentState::Failed),
            (PayMethod::Wallet, Scenario::WalletWaits) =>
                (Self::INVOICE_SECS, PaymentState::Paid),
            (PayMethod::Wallet, _) => (0, PaymentState::Paid),
            (PayMethod::Invoice, Scenario::InvoicePaid) =>
                (Self::SETTLE_SECS, PaymentState::Paid),
            (PayMethod::Invoice, Scenario::InvoiceExpires) =>
                (Self::SETTLE_SECS, PaymentState::Expired),
            (PayMethod::Invoice, _) =>
                (Self::INVOICE_SECS, PaymentState::Expired),
            (_, Scenario::CheckoutPaid) =>
                (Self::SETTLE_SECS, PaymentState::Paid),
            (_, Scenario::CheckoutFails) =>
                (Self::SETTLE_SECS, PaymentState::Failed),
            (_, Scenario::CheckoutExpires) =>
                (Self::SETTLE_SECS, PaymentState::Expired),
            _ => (Self::PAGE_SECS, PaymentState::Expired),
        };
        let started =
            self.lock().start_payment(&purchase, now + settles_in, now);
        let (payment, wallet) = match started {
            Ok(started) => started,
            Err(error) => {
                let credits = self.lock().credits(now);
                client.update_account(|account| {
                    let state = &mut account.state;
                    let failed = view::PaymentState::failed(error);
                    state.show_payment(n, failed);
                    self.read_credit(state, credits);
                });
                return;
            }
        };

        // The wallet's renewal of a plan that owes nothing charges nothing,
        // so it is paid at once.
        let charge = method == PayMethod::Wallet;
        let (settles_in, mut settled) = match charge && payment.cents == 0 {
            true => (0, PaymentState::Paid),
            false => (settles_in, settled),
        };
        if settles_in > 0 {
            client.update_account(|account| {
                account.state.payment_read(n, payment.clone());
            });
            if self.scenario == Scenario::WalletWaits
                && method != PayMethod::Card
            {
                let waits = |account: &mut Account| {
                    matches!(
                        account.state.payment_state(n),
                        Some(
                            view::PaymentState::Charging
                                | view::PaymentState::Invoice { .. }
                        )
                    )
                };
                settled = match self.wallet_end(waits).await {
                    Some(WalletEnd::Approve) => PaymentState::Paid,
                    Some(WalletEnd::Refuse) => PaymentState::Failed,
                    Some(WalletEnd::Expire) => PaymentState::Expired,
                    None => return,
                };
            } else {
                self.platform.sleep(Duration::from_secs(settles_in)).await;
            }
            let mut shown = false;
            client.update_account(|account| {
                shown = matches!(
                    account.state.payment_state(n),
                    Some(
                        view::PaymentState::Ready { .. }
                            | view::PaymentState::Invoice { .. }
                    )
                );
            });
            // A page or an invoice no longer shown is never paid, but a
            // charge goes on.
            if !charge && !shown {
                return;
            }
        }
        let now = self.platform.now_ms() / 1000;
        let (settled, credits) = {
            let mut world = self.lock();
            let settled =
                world.settle(payment, &purchase, wallet, settled, now);
            (settled, world.credits(now))
        };
        // Paid, the open history's first page is read again.
        let mut read = None;
        client.update_account(|account| {
            let state = &mut account.state;
            let paid = state.payment_read(n, settled);
            self.read_credit(state, credits);
            if paid && state.credit_history.is_some() {
                read = Some(state.read_credits());
            }
        });
        if let Some(read) = read {
            self.credit_page(read, None).await;
        }
    }

    /// Opens the Customer Portal's page, a while later.
    async fn open_portal(&self) {
        self.platform.sleep(Self::LATENCY).await;
        let Some(client) = self.client.upgrade() else {
            return;
        };
        client.update_account(|account| {
            let state = &mut account.state;
            if state.portal == Some(PortalView::Starting) {
                let url = Self::PORTAL_URL.to_owned();
                state.portal = Some(PortalView::Ready { url });
            }
        });
    }

    /// Turns the plan's switch off or on as the server does, a while later,
    /// a change. In [`Scenario::ResumeRefused`], the card was removed
    /// elsewhere, so turning it on is refused.
    async fn set_renewal(&self, renews: bool) {
        self.platform.sleep(Self::LATENCY).await;
        let now = self.platform.now_ms() / 1000;
        let mut world = self.lock();
        if renews && self.scenario == Scenario::ResumeRefused {
            world.remove_card(now);
        }
        let set = world.set_renewal(renews, now);
        drop(world);
        self.change_made(set);
    }

    /// Picks what pays for the plan as the server does, a while later, a
    /// change. A wallet named by none is the one a request naming none
    /// means.
    async fn set_plan_method(&self, request: PlanMethodRequest) {
        self.platform.sleep(Self::LATENCY).await;
        let now = self.platform.now_ms() / 1000;
        let mut world = self.lock();
        let wallet = match request.method {
            PayMethod::Wallet => request
                .wallet
                .or_else(|| world.default_wallet().map(|wallet| wallet.id)),
            _ => None,
        };
        let pick = MethodPick {
            method: request.method,
            wallet,
        };
        let set = world.set_plan_method(pick, now);
        drop(world);
        self.change_made(set);
    }

    /// Applies the iPhone app's `transactions` as the server does, a while
    /// later, then reads the credit, which they may change.
    async fn apple(
        &self,
        transactions: Vec<String>,
    ) -> Vec<view::AppleOutcome> {
        self.platform.sleep(Self::LATENCY).await;
        let now = self.platform.now_ms() / 1000;
        let mut world = self.lock();
        let outcomes = transactions
            .iter()
            .map(|jws| world.apple_transaction(jws, now).into())
            .collect::<Vec<_>>();
        let credits = world.credits(now);
        drop(world);
        if let Some(client) = self.client.upgrade() {
            client.update_account(|account| {
                self.read_credit(&mut account.state, credits);
            });
        }
        outcomes
    }

    /// Seals `draft` as the remote does, then drops it, a while later.
    async fn send_feedback(&self, draft: Draft) -> Result<(), ErrorView> {
        let software = Software::this_build(Software::WEB, "fake");
        let key = Environment::Dev.feedback_key();
        draft.seal(&*self.platform, software, key).await?;
        self.platform.sleep(Self::LATENCY).await;
        if self.scenario == Scenario::SyncOffline {
            return Err(feedback::not_sent());
        }
        let mut world = self.lock();
        if world.feedback_sent == FEEDBACK_PER_DAY {
            let msg = "You have sent a lot of feedback today. Try again \
                       tomorrow.";
            return Err(ErrorView::new(ErrorKind::RateLimited, msg));
        }
        world.feedback_sent += 1;
        Ok(())
    }

    /// Removes the wallet whose id is `id` as the server does, a while
    /// later, a change. One already gone is no error.
    async fn remove_wallet(&self, id: i64) {
        self.platform.sleep(Self::LATENCY).await;
        let now = self.platform.now_ms() / 1000;
        self.lock().remove_wallet(id, now);
        self.change_made(Ok(()));
    }

    /// Ends the change shown as the real client does: a refusal shows the
    /// server's words, then the credit is read again.
    fn change_made(&self, made: Result<(), ErrorView>) {
        let Some(client) = self.client.upgrade() else {
            return;
        };
        if let Err(error) = made {
            client.update(|state| state.error(error));
        }
        let credits = self.lock().credits(self.platform.now_ms() / 1000);
        client.update_account(|account| {
            self.read_credit(&mut account.state, credits);
            account.state.changing = None;
        });
    }

    /// Starts flow `n` as the server does, a while later, which connects a
    /// wallet by NWC, picked as `nwc`, or else by LexeConnect, new or in the
    /// place of the one it `replaces`. Its wallet approves it a few seconds
    /// after it opens, shown or not, or refuses it, or nobody does, as the
    /// scenario says.
    async fn connect_wallet(
        &self,
        n: u64,
        nwc: Option<NwcWallet>,
        replaces: Option<i64>,
    ) {
        self.platform.sleep(Self::LATENCY).await;
        let Some(client) = self.client.upgrade() else {
            return;
        };
        if let Err(error) = self.lock().can_connect(replaces) {
            client.update_account(|account| {
                let failed = ConnectState::Failed { error };
                account.state.connect_ended(n, failed);
            });
            return;
        }
        let flow_id = format!("fake-{n}");
        // The pages and URIs of the wallets, which resolve to nothing:
        // `.invalid` never does.
        let link = match nwc {
            None => format!("https://connect.invalid/lexe/{flow_id}"),
            Some(NwcWallet::Alby | NwcWallet::Coinos) =>
                format!("https://wallet.invalid/apps/new?flow={flow_id}"),
            Some(_) => format!(
                "nostr+walletauth://wallet.invalid?relay=wss%3A%2F%2Frelay.\
                 invalid&secret={flow_id}"
            ),
        };
        let expires_at = self.platform.now_ms() / 1000 + Self::FLOW_SECS;
        let mut opened = false;
        client.update_account(|account| {
            let state = &mut account.state;
            opened = state.connect_opened(n, flow_id, link, expires_at);
        });
        if !opened {
            return;
        }
        let wallet = match nwc {
            Some(wallet) => (WalletKind::Nwc, Self::nwc_name(Some(wallet))),
            None => (WalletKind::Lexe, "Lexe"),
        };
        if self.scenario != Scenario::WalletWaits {
            let settles = Duration::from_secs(Self::SETTLE_SECS);
            self.platform.sleep(settles).await;
            return self.settle_connect(n, wallet, replaces, false);
        }

        let waits = |account: &mut Account| account.state.follows_connect(n);
        if let Some(end) = self.wallet_end(waits).await {
            self.end_connect(n, end, wallet, replaces, false);
        }
    }

    /// Waits for [`Client::end_wallet`] to end what is shown now, for as
    /// long as it `waits`.
    async fn wallet_end(
        &self,
        waits: impl Fn(&mut Account) -> bool,
    ) -> Option<WalletEnd> {
        self.lock().wallet_end = None;
        while self.client.upgrade()?.update_unseen(&waits) == Some(true) {
            let end = self.lock().wallet_end.take();
            if end.is_some() {
                return end;
            }
            self.platform.sleep(Self::LATENCY).await;
        }
        None
    }

    /// Completes flow `n`, a while later, as its wallet's page approved it.
    async fn complete_connect(&self, n: u64) {
        self.platform.sleep(Self::LATENCY).await;
        let Some(client) = self.client.upgrade() else {
            return;
        };
        let mut replaces = None;
        client.update_account(|account| {
            if let Some(connecting) = &account.state.connecting {
                replaces = connecting.replaces;
            }
        });
        let wallet = (WalletKind::Nwc, Self::nwc_name(None));
        self.settle_connect(n, wallet, replaces, false);
    }

    /// Ends flow `n`, which connects `wallet`, new or in the place of the
    /// one it `replaces`, as the scenario says; `named`, the server's answer
    /// names the wallet.
    fn settle_connect(
        &self,
        n: u64,
        wallet: (WalletKind, &str),
        replaces: Option<i64>,
        named: bool,
    ) {
        let end = match self.scenario {
            Scenario::ConnectRejected => WalletEnd::Refuse,
            Scenario::ConnectExpires => WalletEnd::Expire,
            _ => WalletEnd::Approve,
        };
        self.end_connect(n, end, wallet, replaces, named);
    }

    /// Ends flow `n` as `end` says: `wallet`, its kind and name, connected,
    /// new or in the place of the one it `replaces`, or refused, or nobody
    /// approved it in time. Connected, the account is read, and the flow
    /// shows its wallet: the one the answer names if `named`, else as the
    /// real client finds it.
    fn end_connect(
        &self,
        n: u64,
        end: WalletEnd,
        (kind, name): (WalletKind, &str),
        replaces: Option<i64>,
        named: bool,
    ) {
        let Some(client) = self.client.upgrade() else {
            return;
        };
        let ended = match end {
            WalletEnd::Refuse => ConnectState::Rejected {
                why: Some("Your wallet declined the request.".to_owned()),
            },
            WalletEnd::Expire => ConnectState::Expired,
            WalletEnd::Approve => ConnectState::Connected,
        };
        let connected = (ended == ConnectState::Connected).then(|| {
            let now = self.platform.now_ms() / 1000;
            let mut world = self.lock();
            let id = world.connect_wallet(kind, name, replaces, now);
            (id, world.credits(now))
        });
        client.update_account(|account| {
            let state = &mut account.state;
            match connected {
                Some((Ok(id), credits)) => {
                    self.read_credit(state, credits);
                    state.wallet_connected(n, named.then_some(id));
                }
                Some((Err(error), _)) =>
                    state.connect_ended(n, ConnectState::Failed { error }),
                None => state.connect_ended(n, ended),
            }
        });
    }

    /// Connects, as flow `n`, the wallet whose connection string was pasted,
    /// new or in the place of the one it `replaces`, a while later, as the
    /// server does: one that isn't `nostr+walletconnect` fails, as one that
    /// doesn't parse would.
    async fn paste_wallet(
        &self,
        n: u64,
        uri: Secret,
        wallet: Option<NwcWallet>,
        replaces: Option<i64>,
    ) {
        self.platform.sleep(Self::LATENCY).await;
        let Some(client) = self.client.upgrade() else {
            return;
        };
        if !uri.expose().starts_with("nostr+walletconnect://") {
            let error = "Invalid connection string: not nostr+walletconnect";
            let error = ErrorView::new(ErrorKind::Other, error);
            client.update_account(|account| {
                let failed = ConnectState::Failed { error };
                account.state.connect_ended(n, failed);
            });
            return;
        }
        let name = Self::nwc_name(wallet);
        self.settle_connect(n, (WalletKind::Nwc, name), replaces, true);
    }

    /// The name the server gives an NWC wallet the user picked as `wallet`,
    /// or else its relay's.
    fn nwc_name(wallet: Option<NwcWallet>) -> &'static str {
        match wallet {
            Some(NwcWallet::Alby) => "Alby Hub",
            Some(NwcWallet::AlbyGo) => "Alby Go",
            Some(NwcWallet::Coinos) => "Coinos",
            Some(NwcWallet::Primal) => "Primal",
            Some(NwcWallet::Zeus) => "Zeus",
            Some(NwcWallet::Other) | None => "relay.invalid",
        }
    }

    /// Answers a read of the credit history as the server does, a while
    /// later: the page after `before`, which this fake writes as an offset.
    /// In [`Scenario::CreditsFail`], each page's first read fails.
    async fn credit_page(&self, read: u64, before: Option<String>) {
        self.platform.sleep(Self::LATENCY).await;
        let mut world = self.lock();
        let offset = before.as_deref().and_then(|before| {
            before
                .strip_prefix(Self::PAGE_PREFIX)?
                .parse::<usize>()
                .ok()
        });
        let len = world.history.len();
        let start = offset.unwrap_or(0).min(len);
        let end = (start + CreditsQuery::DEFAULT_LIMIT as usize).min(len);
        let fails = self.scenario == Scenario::CreditsFail
            && world.failed_pages.insert(start);
        let page = match fails {
            true => Err(ErrorView::unreachable("lexe.bot")),
            false => Ok({
                let now = self.platform.now_ms() / 1000;
                let credits = world.credits(now);
                CreditsResponse {
                    balance_micro: credits.balance_micro,
                    spendable_micro: credits.spendable_micro,
                    plan: credits.plan,
                    free: credits.free,
                    offer: credits.offer,
                    wallet: credits.wallet,
                    methods: credits.methods,
                    entries: world.history[start..end].to_vec(),
                    next: (end < len)
                        .then(|| format!("{}{end}", Self::PAGE_PREFIX)),
                }
            }),
        };
        drop(world);
        if let Some(client) = self.client.upgrade() {
            client.update_account(|account| {
                let state = &mut account.state;
                let first = before.is_none();
                self.credit_read(state.credits_read(read, first, page));
            });
        }
    }

    /// Takes the credit as a read found it, into `state`, as the real client
    /// does.
    fn read_credit(&self, state: &mut AccountState, credits: Credits) {
        self.credit_read(state.read_credit(credits));
    }

    /// Wakes the homes that a read of the credit says to.
    fn credit_read(&self, read: CreditRead) {
        for home in read.wake {
            let ctx = self.clone();
            self.platform
                .spawn(Box::pin(async move { ctx.wake(home, true).await }));
        }
    }

    /// Reads the credit again, a while later, as the server answers, then
    /// wakes each cloud home that asked for the read or while it was under
    /// way, as [`Self::wake`], if the account may spend.
    async fn wake_after_read(&self) {
        self.platform.sleep(Self::LATENCY).await;
        let Some(client) = self.client.upgrade() else {
            return;
        };
        let credits = self.lock().credits(self.platform.now_ms() / 1000);
        let mut homes = BTreeMap::new();
        client.update_account(|account| {
            self.read_credit(&mut account.state, credits);
            homes = account.state.take_read_wakes();
        });
        for (home, make) in homes {
            self.wake(home, make).await;
        }
    }

    /// Wakes a cloud home, through each step, then opens its session. One
    /// with no computer is made one first if `make`, and else left asleep.
    async fn wake(&self, home: HomeId, make: bool) {
        let computerless = {
            let mut world = self.lock();
            let fake = world.home(home);
            let computerless =
                fake.deleted.as_ref().is_some_and(|d| !d.replaced);
            if fake.kind != HomeKind::Cloud
                || fake.awake
                || fake.waking
                || (computerless && !make)
            {
                return;
            }
            fake.waking = true;
            computerless
        };
        // As lexe.bot picks for a client that asks for a home without its
        // computer, as this fake's does: the computer while its pool is
        // above zero, else the home without it while the other pool is.
        let (on_computer, other) = {
            let world = self.lock();
            (world.pool_micro(true) > 0, world.pool_micro(false) > 0)
        };
        // As the real client shows it: the wake is refused at once.
        if !(on_computer || other) {
            let step = WakeStep::Placing;
            self.set_home_state(home, HomeState::Waking { step });
            self.platform.sleep(Self::LATENCY).await;
            let (credits, pays) = {
                let mut world = self.lock();
                world.home(home).waking = false;
                let now = self.platform.now_ms() / 1000;
                (world.credits(now), world.pays)
            };
            // As this fake's client starts the cloud home without its
            // computer.
            let why = credits.why_out(true);
            let pays = credits.pays(pays);
            let free = credits.free.as_ref();
            let error =
                ErrorView::no_credit(why, credits.balance_micro, free, pays);
            if let Some(client) = self.client.upgrade() {
                client.update_account(|account| {
                    let state = &mut account.state;
                    state.refused_wake = Some(RefusedWake::Unread);
                    self.read_credit(state, credits);
                });
            }
            return self.set_home_state(home, HomeState::Failed { error });
        }
        // As the real client shows it: the make is the wake's first step.
        if computerless {
            self.set_home_state(
                home,
                HomeState::Waking {
                    step: WakeStep::Placing,
                },
            );
            self.platform.sleep(Duration::from_millis(1500)).await;
            let deleted = {
                let mut world = self.lock();
                let deleted =
                    world.home(home).deleted.as_mut().expect("Deleted");
                deleted.replaced = true;
                deleted.clone()
            };
            if let Some(client) = self.client.upgrade() {
                client.update_account(|account| {
                    account.state.deleted_desktops.insert(home, deleted);
                    account.state.disks.remove(&home);
                });
            }
        }
        // As the real client shows it: starting until `lexebot` is up and its
        // session opens; in [`Scenario::CloudStartFailed`], waiting for a new
        // host that never starts; or in [`Scenario::CloudNoHost`], refused.
        // [`Scenario::FilesFallAsleep`] is quicker, as its user waits for a
        // save.
        let steps = match self.scenario {
            Scenario::CloudStartFailed =>
                &[(WakeStep::Placing, 300), (WakeStep::Booting, 4000)][..],
            Scenario::CloudNoHost => &[(WakeStep::Placing, 300)][..],
            Scenario::FilesFallAsleep => &[
                (WakeStep::Placing, 700),
                (WakeStep::Verifying, 400),
                (WakeStep::Provisioning, 400),
                (WakeStep::Starting, 1000),
            ][..],
            _ => &[
                (WakeStep::Placing, 1200),
                (WakeStep::Verifying, 700),
                (WakeStep::Provisioning, 600),
                (WakeStep::Starting, 2000),
            ][..],
        };
        for &(step, millis) in steps {
            self.set_home_state(home, HomeState::Waking { step });
            self.platform.sleep(Duration::from_millis(millis)).await;
        }
        if let Some(error) = self.wake_failure() {
            self.lock().home(home).waking = false;
            return self.set_home_state(home, HomeState::Failed { error });
        }
        {
            let mut world = self.lock();
            let fake = world.home(home);
            fake.waking = false;
            fake.awake = true;
            fake.woke_without_computer = !on_computer;
            // As `lexebot` says it: a home without its computer has none.
            if on_computer {
                fake.computer = ComputerState::Starting;
            }
        }
        self.open_session(home);
        self.poke();
        if !on_computer {
            return;
        }

        self.platform.sleep(Duration::from_millis(2500)).await;
        let mut world = self.lock();
        world.home(home).computer = ComputerState::Ready;
        let status = world.home(home).status();
        self.send(&mut world, home, status);
    }

    async fn pair(&self, home: HomeId, code: Secret) {
        let digits = code.expose().replace(' ', "");
        let paired = self.lock().home(home).session;
        if paired {
            return;
        }
        let well_formed =
            digits.len() == 8 && digits.bytes().all(|b| b.is_ascii_digit());
        if !well_formed {
            let error =
                ErrorView::new(ErrorKind::Other, "A pairing code is 8 digits");
            let pairing = PairingState::NeedsCode { error: Some(error) };
            return self.set_home_state(home, HomeState::Unpaired { pairing });
        }
        let pairing = PairingState::Checking;
        self.set_home_state(home, HomeState::Unpaired { pairing });
        self.platform.sleep(Duration::from_millis(800)).await;
        if digits != PAIRING_CODE.replace(' ', "") {
            let error = ErrorView::wrong_pairing_code();
            let pairing = PairingState::NeedsCode { error: Some(error) };
            return self.set_home_state(home, HomeState::Unpaired { pairing });
        }
        self.open_session(home);
    }

    /// Opens this device's session with `home`: it is online, says what it
    /// can connect, answers a start over, watches the open chat, starts the
    /// flow this device started while it was out of reach, answers the
    /// change of its secrets, and takes the cancels and stops held for it.
    fn open_session(&self, home: HomeId) {
        let mut world = self.lock();
        world.home(home).session = true;
        let status = world.home(home).status();
        let connections = world.home(home).connections();
        let shares_snapshots = world.home(home).shares_snapshots;
        let mut cancels = Vec::new();
        let (open, start, secret, start_over, stops) = self
            .client
            .upgrade()
            .and_then(|client| {
                let mut opened = None;
                client.update_account(|account| {
                    let state = &mut account.state;
                    state.session_opened(home);
                    if shares_snapshots {
                        state.shares_snapshots.insert(home);
                    }
                    let open = state
                        .open
                        .filter(|chat| state.chat_home(chat) == Some(home));
                    let start = state.home_flow_start(home);
                    let secret = state.secret_to_send(home);
                    let start_over = state.starting_over.contains_key(&home);
                    state.send_held_cancels(home, None, |cancel| {
                        cancels.push(cancel);
                        true
                    });
                    let stops = state.stops_due(home);
                    opened = Some((open, start, secret, start_over, stops));
                });
                opened
            })
            .unwrap_or_default();
        self.send(&mut world, home, status);
        self.send(&mut world, home, connections);
        if start_over {
            self.start_over(&mut world, home);
        }
        if let Some(chat) = open {
            self.watch(&mut world, home, Some(chat));
        }
        match start {
            Some(ToHome::Connect {
                flow,
                provider,
                grants,
            }) => self.start_flow(&mut world, home, flow, provider, grants),
            Some(ToHome::ConnectConnector {
                flow,
                target,
                token,
            }) => {
                let pasted = token.is_some();
                self.start_connector_flow(
                    &mut world, home, flow, target, pasted,
                );
            }
            _ => (),
        }
        if let Some((_, message)) = secret {
            self.answer_secret(&mut world, home, message);
        }
        drop(world);
        for cancel in cancels {
            self.session_message(home, cancel);
        }
        for (chat, turn) in stops {
            let turn = Some(turn);
            self.session_message(home, ToHome::Stop { chat, turn });
        }
    }

    /// Takes a message from this device's session with `home`.
    fn session_message(&self, home: HomeId, message: ToHome) {
        let mut world = self.lock();
        let fake = world.home(home);
        if !fake.session {
            return;
        }
        match message {
            ToHome::Watch { chat } => self.watch(&mut world, home, chat),
            // As a home's: one naming a request that has ended stops
            // nothing. Else it is noted, and a turn running stops as it
            // next streams, one waiting for an approval at once, and one
            // not begun as it begins.
            ToHome::Stop { chat, .. } if fake.stories.contains(&chat) => (),
            ToHome::Stop { chat, turn } => {
                fake.let_go_stops();
                let model = &fake.model;
                if turn.is_some_and(|re| FakeHome::ended(model, &chat, &re)) {
                    return;
                }
                let open = model.open_turn(&chat).next().map(|p| p.re);
                if let Some(re) = turn.or(open) {
                    fake.stops.entry(chat).or_default().insert(re);
                }
                let waiting = fake.turn_waits(&chat);
                if fake.busy.contains(&Some(chat)) {
                    fake.stopping.insert(chat);
                }
                drop(world);
                if waiting {
                    self.end_turn(home, chat, Outcome::Stopped);
                }
            }
            ToHome::Connect {
                flow,
                provider,
                grants,
            } => self.start_flow(&mut world, home, flow, provider, grants),
            ToHome::ConnectConnector {
                flow,
                target,
                token,
            } => {
                let pasted = token.is_some();
                self.start_connector_flow(
                    &mut world, home, flow, target, pasted,
                );
            }
            ToHome::ConnectCancel { flow } if fake.flow == Some(flow) =>
                fake.flow = None,
            ToHome::PutSecret { .. }
            | ToHome::SetSecretUses { .. }
            | ToHome::DeleteSecret { .. } =>
                self.answer_secret(&mut world, home, message),
            ToHome::BrowserFrame { .. }
            | ToHome::BrowserControl { .. }
            | ToHome::BrowserInput { .. } =>
                self.answer_browser(&mut world, home, message),
            ToHome::StartOver => self.start_over(&mut world, home),
            ToHome::Update => {
                let ctx = self.clone();
                let update = async move { ctx.answer_update(home).await };
                self.platform.spawn(Box::pin(update));
            }
            _ => (),
        }
    }

    /// Answers this device's change of `home`'s secrets as `lexebot` does:
    /// a cloud home records it, though the fake keeps no value, unless it
    /// would keep more than it may, or change the uses of one it doesn't
    /// keep, and a machine home refuses it.
    fn answer_secret(&self, world: &mut World, home: HomeId, message: ToHome) {
        let (request, change, sets_uses) = match message {
            ToHome::PutSecret {
                request,
                name,
                uses,
                sites,
                ..
            } => (
                request,
                UserSecret {
                    home,
                    name,
                    uses,
                    sites,
                },
                false,
            ),
            ToHome::SetSecretUses {
                request,
                name,
                uses,
                sites,
            } => (
                request,
                UserSecret {
                    home,
                    name,
                    uses,
                    sites,
                },
                true,
            ),
            ToHome::DeleteSecret { request, name } => (
                request,
                UserSecret {
                    home,
                    name,
                    uses: Vec::new(),
                    sites: Vec::new(),
                },
                false,
            ),
            _ => return,
        };
        let model = &world.home(home).model;
        let kept = model
            .secret(&home, &change.name)
            .is_some_and(|kept| !kept.is_deleted());
        let full = !change.is_deleted()
            && !kept
            && model.secrets(&home).count() >= secret::MAX_SECRETS;
        let outcome = match world.home(home).kind {
            HomeKind::Cloud if sets_uses && !kept => {
                let why = format!("No secret is named {}", change.name);
                SecretOutcome::Refused(Refusal::of(SecretField::Name, why))
            }
            HomeKind::Cloud if full => {
                let max = secret::MAX_SECRETS;
                let why = format!(
                    "Cloud keeps at most {max} secrets, so delete a secret \
                     first"
                );
                SecretOutcome::Refused(Refusal::whole(why))
            }
            HomeKind::Cloud => {
                self.write_locked(world, home.into(), Body::Secret(change));
                SecretOutcome::Done
            }
            _ => {
                let why = "Only Cloud keeps secrets";
                SecretOutcome::Refused(Refusal::whole(why))
            }
        };
        self.send(world, home, ToClient::SecretChanged { request, outcome });
    }

    /// Answers this device's `start_over` of `home` as `lexebot` does: a
    /// halted home closes its session and opens it again a while later, no
    /// longer halted, then runs what waits; any other refuses.
    fn start_over(&self, world: &mut World, home: HomeId) {
        if world.home(home).halted.take().is_none() {
            let why = Self::NOT_HALTED.to_owned();
            return self.send(world, home, ToClient::StartOverRefused { why });
        }
        world.home(home).session = false;
        let now = self.platform.now_ms();
        if let Some(client) = self.client.upgrade() {
            client.update_account(|account| {
                account.state.session_ended(home, now);
                account.state.starting_over.remove(&home);
                account.state.disks.remove(&home);
            });
        }
        let ctx = self.clone();
        self.platform.spawn(Box::pin(async move {
            ctx.platform.sleep(Self::LATENCY).await;
            ctx.open_session(home);
            ctx.poke();
        }));
    }

    /// Answers this device's `update` of `home` a moment later, as `lexebot`
    /// does: a home with a release ready restarts into it, closing its
    /// session, and opens it again a while after, with none ready. Unless it
    /// switches, it refuses.
    async fn answer_update(&self, home: HomeId) {
        self.platform.sleep(Self::LATENCY).await;
        if let Err(why) = self.switch(home) {
            let mut world = self.lock();
            return self.send(
                &mut world,
                home,
                ToClient::UpdateRefused { why },
            );
        }
        self.platform.sleep(Self::LATENCY).await;
        self.open_session(home);
    }

    /// Switches `home` to its release, which stops it, or says why not: it
    /// has none, or another update runs, in [`Scenario::UpdateRefused`].
    fn switch(&self, home: HomeId) -> Result<(), String> {
        let mut world = self.lock();
        let fake = world.home(home);
        let name = fake.update.as_ref().map(Release::name);
        let name = name.ok_or(Self::NO_UPDATE)?;
        if self.scenario == Scenario::UpdateRefused {
            let why = Self::ANOTHER_UPDATE;
            return Err(format!("Failed to switch to lexebot {name}: {why}"));
        }
        fake.session = false;
        fake.update = None;
        let now = self.platform.now_ms();
        if let Some(client) = self.client.upgrade() {
            client.update_account(|account| {
                account.state.session_ended(home, now);
                account.state.set_home_state(home, HomeState::Connecting);
            });
        }
        Ok(())
    }

    /// Streams `chat` to this device, first all of each item so far.
    fn watch(&self, world: &mut World, home: HomeId, chat: Option<ChatId>) {
        if let Some(client) = self.client.upgrade()
            && let Some(chat) = chat
        {
            client.update_account(|account| account.state.forget_live(chat));
        }
        let fake = world.home(home);
        fake.watching = chat;
        let replay = fake
            .streamed
            .iter()
            .filter(|(_, (c, _))| Some(*c) == chat)
            .flat_map(|(item, (chat, fields))| {
                fields.iter().map(|(field, text)| ToClient::Delta {
                    chat: *chat,
                    item: *item,
                    field: *field,
                    text: text.clone(),
                })
            })
            .collect::<Vec<_>>();
        for delta in replay {
            self.send(world, home, delta);
        }
    }

    /// Sets how `home` shows to the client.
    fn set_home_state(&self, home: HomeId, state: HomeState) {
        // Holding the world keeps this in order with the records it hands
        // the client.
        let _world = self.lock();
        if let Some(client) = self.client.upgrade() {
            client.update_account(|account| {
                account.state.set_home_state(home, state);
            });
        }
    }
}

// --- Files attached --- //

impl Ctx {
    /// Seals `file` under the account's log key, and keeps it.
    fn attach(&self, file: File) -> AttachmentView {
        AttachmentView::of(&self.keep(file))
    }

    /// Likewise, as the blob a node refers to.
    fn keep(&self, file: File) -> BlobRef {
        self.lock().keep(file)
    }

    /// Opens the file kept as `hash`.
    fn download(&self, hash: &BlobHash) -> Result<Vec<u8>, ErrorView> {
        let world = self.lock();
        let missing =
            || ErrorView::new(ErrorKind::Other, "That file doesn't exist");
        let sealed = world.blobs.get(hash).ok_or_else(missing)?;
        let keys = Keys::from_seed_bytes(world.seed);
        Ok(keys.log.open_blob(hash, sealed).expect("Sealed here"))
    }
}

impl World {
    /// Seals `file` under the account's log key, and keeps it, as the blob
    /// a node refers to.
    fn keep(&mut self, file: File) -> BlobRef {
        let keys = Keys::from_seed_bytes(self.seed);
        let sealed = keys
            .log
            .seal_blob(&mut SysRng::new(), &file.data)
            .expect("`Client::attach` checks the size");
        self.blobs.insert(sealed.hash, sealed.data);
        BlobRef {
            hash: sealed.hash,
            name: Some(file.name),
            media_type: file.media_type,
            size: file.data.len() as u64,
            rest: Map::new(),
        }
    }
}

// --- Connections --- //

impl Ctx {
    /// Starts flow `flow` on `home`, in the place of the one it ran, and
    /// says so, as a home does.
    fn start_flow(
        &self,
        world: &mut World,
        home: HomeId,
        flow: ConnectFlowId,
        provider: ConnectionProvider,
        grants: Vec<Grant>,
    ) {
        world.home(home).flow = Some(flow);
        self.send(world, home, ToClient::ConnectBegun { flow });
        let ctx = self.clone();
        self.platform.spawn(Box::pin(async move {
            ctx.run_flow(home, flow, provider, grants).await
        }));
    }

    /// Runs flow `flow` as the home does: it opens a while later, then
    /// ends a few seconds after, as if the user came back from the
    /// provider: connected, unless the scenario has it fail or expire.
    async fn run_flow(
        &self,
        home: HomeId,
        flow: ConnectFlowId,
        provider: ConnectionProvider,
        grants: Vec<Grant>,
    ) {
        let current = |world: &mut World| world.home(home).flow == Some(flow);
        self.platform.sleep(Self::LATENCY).await;
        {
            let mut world = self.lock();
            if !current(&mut world) {
                return;
            }
            let url = Self::flow_url(flow, provider);
            let expires_at = self.platform.now_ms() / 1000 + Self::FLOW_SECS;
            let open = ToClient::ConnectOpen {
                flow,
                url: ConnectUrl::new(url),
                expires_at,
            };
            self.send(&mut world, home, open);
        }

        self.platform
            .sleep(Duration::from_secs(Self::SETTLE_SECS))
            .await;
        if !current(&mut self.lock()) {
            return;
        }
        let outcome = match self.scenario {
            Scenario::ConnectionFails => {
                let at = match provider {
                    ConnectionProvider::Microsoft => "Microsoft",
                    ConnectionProvider::Dropbox => "Dropbox",
                    _ => "Google",
                };
                let why =
                    format!("You said no at {at}, so nothing was connected");
                ConnectOutcome::Failed { why }
            }
            Scenario::ConnectionExpires => ConnectOutcome::Expired,
            _ => ConnectOutcome::Connected {
                connection: self.connected(home, provider, grants),
            },
        };
        // Taking the end, the client may start the account's first chat,
        // whose effects take the world, so the end comes with the world free.
        let session = {
            let mut world = self.lock();
            let fake = world.home(home);
            fake.flow = None;
            fake.session
        };
        if session {
            self.deliver(home, ToClient::ConnectEnded { flow, outcome });
        }
    }

    /// Starts flow `flow` to `target` on `home`, as [`Self::start_flow`]
    /// does; by a `pasted` token, it connects without opening.
    fn start_connector_flow(
        &self,
        world: &mut World,
        home: HomeId,
        flow: ConnectFlowId,
        target: ConnectorTarget,
        pasted: bool,
    ) {
        world.home(home).flow = Some(flow);
        self.send(world, home, ToClient::ConnectBegun { flow });
        let ctx = self.clone();
        self.platform.spawn(Box::pin(async move {
            ctx.run_connector_flow(home, flow, target, pasted).await
        }));
    }

    /// Runs flow `flow` to `target` as [`Self::run_flow`] does, unless by a
    /// `pasted` token, which connects once its home has read it.
    async fn run_connector_flow(
        &self,
        home: HomeId,
        flow: ConnectFlowId,
        target: ConnectorTarget,
        pasted: bool,
    ) {
        let current = |world: &mut World| world.home(home).flow == Some(flow);
        self.platform.sleep(Self::LATENCY).await;
        if !pasted {
            {
                let mut world = self.lock();
                if !current(&mut world) {
                    return;
                }
                let url = format!(
                    "https://sign-in.invalid/authorize?state=fake-{flow}"
                );
                let expires_at =
                    self.platform.now_ms() / 1000 + Self::FLOW_SECS;
                let open = ToClient::ConnectOpen {
                    flow,
                    url: ConnectUrl::new(url),
                    expires_at,
                };
                self.send(&mut world, home, open);
            }
            self.platform
                .sleep(Duration::from_secs(Self::SETTLE_SECS))
                .await;
        }
        if !current(&mut self.lock()) {
            return;
        }
        let outcome = match self.connected_connector(home, target) {
            Ok(connector) => ConnectOutcome::ConnectorConnected { connector },
            Err(why) => ConnectOutcome::Failed { why },
        };
        let mut world = self.lock();
        world.home(home).flow = None;
        self.send(&mut world, home, ToClient::ConnectEnded { flow, outcome });
    }

    /// Connects `target` once the user signed in. Each chat waiting at a
    /// matching offer goes on.
    fn connected_connector(
        &self,
        home: HomeId,
        target: ConnectorTarget,
    ) -> Result<ConnectorId, String> {
        let mut world = self.lock();
        let id = world.next_id::<ConnectorId>();
        let model = &world.home(home).model;
        let live = |c: &&Connector| c.home == home && !c.state.is_removed();
        let only_at = |server: &str| {
            let matching = model
                .connectors()
                .filter(live)
                .filter(|c| c.server == server)
                .collect::<Vec<_>>();
            if matching.len() > 1 {
                let names = matching.iter().map(|c| c.name.as_str());
                let names = names.collect::<Vec<_>>().join(", ");
                return Err(format!(
                    "Several connectors use this server. Sign in again to one \
                     of {names}, or add another account."
                ));
            }
            Ok(matching.first().copied())
        };
        let mut connector = match target {
            ConnectorTarget::Listed { key } => {
                let mut listed = World::listed().into_iter();
                let listed = listed.find(|listed| listed.key == key);
                let listed = listed.ok_or("This home doesn't offer that")?;
                let connector = World::connector(id, home, &listed);
                only_at(&connector.server)?.cloned().unwrap_or(connector)
            }
            ConnectorTarget::Address { url, name } => {
                let host = url.trim_start_matches("https://");
                let host = host.split('/').next().unwrap_or_default();
                let name = name.unwrap_or_else(|| host.to_owned());
                if host.ends_with(".invalid") {
                    return Err(format!(
                        "Couldn't connect {name}. Couldn't reach the server: \
                         no such host"
                    ));
                }
                if let Some(listed) =
                    World::listed().into_iter().find(|listed| {
                        format!("https://{}/mcp", listed.host) == url
                    })
                {
                    let connector = World::connector(id, home, &listed);
                    only_at(&url)?.cloned().unwrap_or(connector)
                } else {
                    // A home trusts no server it doesn't list to say a tool
                    // changes nothing, so each of its tools asks.
                    Connector {
                        id: only_at(&url)?.map_or(id, |c| c.id),
                        home,
                        name,
                        server: url,
                        listed: None,
                        tools: vec![World::tool(
                            "search", "Search", false, None,
                        )],
                        state: ConnectorState::Connected,
                        rest: Map::new(),
                    }
                }
            }
            ConnectorTarget::Again { connector } => {
                let found = model.connector(&connector).filter(live);
                found.cloned().ok_or("That connector doesn't exist")?
            }
            ConnectorTarget::Another { connector, name } => {
                let source = model
                    .connector(&connector)
                    .filter(live)
                    .ok_or("That connector doesn't exist")?;
                let name = connector_helpers::another_name(model, home, &name)?;
                let mut another = source.clone();
                another.id = id;
                another.name = name;
                another
            }
            ConnectorTarget::Unknown =>
                return Err("This home can't connect that".to_owned()),
        };
        if model.connector(&connector.id).is_none()
            && model.connectors().filter(live).count() >= 16
        {
            return Err(
                "Cloud keeps at most 16 connectors, so remove a connector first"
                    .to_owned(),
            );
        }
        connector.state = ConnectorState::Connected;
        let id = connector.id;
        let settling = connector.clone();
        let body = Body::Connector {
            connector,
            re: None,
        };
        self.write_locked(&mut world, home.into(), body);

        let model = &world.home(home).model;
        let offers = model
            .chats()
            .filter(|chat| chat.home == home)
            .filter_map(|chat| Some((chat.id, model.awaited(&chat.id)?)))
            .filter(|(_, call)| match &call.payload {
                Payload::ToolCall { name, input, .. } =>
                    name == OFFER_CONNECTOR
                        && script::connector_fits_offer(
                            model, call, input, &settling,
                        ),
                _ => false,
            })
            .map(|(chat, call)| (chat, call.id))
            .collect::<Vec<_>>();
        for (chat, call) in offers {
            let request = Request::Approve {
                call,
                allow: true,
                sig: None,
            };
            let body = Body::Request {
                home,
                chat: Some(chat),
                request,
                run: None,
                trial: None,
            };
            self.write_locked(&mut world, home.into(), body);
        }
        drop(world);
        self.poke();
        Ok(id)
    }

    /// The provider's sign-in page for `flow`, which resolves to nothing:
    /// `.invalid` never does.
    fn flow_url(flow: ConnectFlowId, provider: ConnectionProvider) -> String {
        let host = match provider {
            ConnectionProvider::Microsoft => "login.microsoftonline.invalid",
            ConnectionProvider::Dropbox => "www.dropbox.invalid",
            _ => "accounts.google.invalid",
        };
        format!("https://{host}/authorize?state=fake-{flow}")
    }

    /// Connects `grants` at `provider` to `home`, as the home does once the
    /// user came back: a connection to the same account keeps its id, and
    /// gains the grants. Then each of the home's chats waiting at an offer
    /// of what it now grants goes on.
    fn connected(
        &self,
        home: HomeId,
        provider: ConnectionProvider,
        grants: Vec<Grant>,
    ) -> ConnectionId {
        let mut world = self.lock();
        let model = &world.home(home).model;
        let has = |address| {
            model.connections().any(|c| {
                c.home == home
                    && c.provider == provider
                    && c.address == address
                    && !c.state.is_disconnected()
            })
        };
        let address = if self.scenario == Scenario::TwoMailAccounts
            && provider == ConnectionProvider::Google
            && has(EMAIL)
            && !has(WORK_EMAIL)
        {
            WORK_EMAIL
        } else {
            World::address(provider)
        };
        let same = model.connections().find(|c| {
            c.home == home
                && c.provider == provider
                && c.address == address
                && !c.state.is_disconnected()
        });
        let mut connection = same.cloned().unwrap_or_else(|| Connection {
            id: ConnectionId::from_rng(&mut SysRng::new()),
            home,
            provider,
            address: address.to_owned(),
            grants: Vec::new(),
            state: ConnectionState::Connected,
        });
        for grant in grants {
            if !connection.grants.contains(&grant) {
                connection.grants.push(grant);
            }
        }
        connection.state = ConnectionState::Connected;
        let id = connection.id;
        let settling = connection.clone();
        let body = Body::Connection {
            connection,
            re: None,
        };
        self.write_locked(&mut world, home.into(), body);

        let model = &world.home(home).model;
        let fits = |call: &Node, input: &str| {
            let Some(offer) = offered(input) else {
                return false;
            };
            let shown = model.node(&call.id).map(|entry| entry.seq);
            let named =
                shown.and_then(|shown| offer.named_at(model, home, shown));
            offer.fits(&settling, named.as_ref())
        };
        let offers = model
            .chats()
            .filter(|chat| chat.home == home)
            .filter_map(|chat| Some((chat.id, model.awaited(&chat.id)?)))
            .filter(|(_, call)| match &call.payload {
                Payload::ToolCall { name, input, .. } =>
                    name == OFFER_CONNECTION && fits(call, input),
                _ => false,
            })
            .map(|(chat, call)| (chat, call.id))
            .collect::<Vec<_>>();
        for (chat, call) in offers {
            let request = Request::Approve {
                call,
                allow: true,
                sig: None,
            };
            let body = Body::Request {
                home,
                chat: Some(chat),
                request,
                run: None,
                trial: None,
            };
            self.write_locked(&mut world, home.into(), body);
        }
        drop(world);
        self.poke();
        id
    }

    /// Disconnects `connection`, as `home` does, answering `re`: Google
    /// revokes its token, and Microsoft revokes no single app's.
    fn disconnect(
        &self,
        home: HomeId,
        re: Option<RecordRef>,
        connection: ConnectionId,
    ) {
        let found =
            self.with_model(home, |m| m.connection(&connection).cloned());
        let Some(mut connection) = found.filter(|c| c.home == home) else {
            return;
        };
        let revoked = connection.provider == ConnectionProvider::Google;
        connection.state = ConnectionState::Disconnected { revoked };
        self.write(home, Body::Connection { connection, re });
    }

    /// Removes `connector`, as `home` does, answering `re`: a listed
    /// service's sign-in is revoked, and an address's only forgotten.
    fn remove_connector(
        &self,
        home: HomeId,
        re: RecordRef,
        connector: ConnectorId,
    ) {
        let found = self.with_model(home, |m| m.connector(&connector).cloned());
        let Some(mut connector) = found.filter(|c| c.home == home) else {
            return;
        };
        let revoked = connector.listed.is_some();
        connector.state = ConnectorState::Removed { revoked };
        let re = Some(re);
        self.write(home, Body::Connector { connector, re });
    }
}

// --- Requests --- //

impl Ctx {
    async fn handle(&self, home: HomeId, pending: PendingRequest) {
        let re = pending.re;
        // The log takes a request of a kind about a chat only naming it.
        let named = pending.chat;
        let chat = || named.expect("Names its chat");
        self.platform.sleep(Ctx::LATENCY).await;
        match pending.request {
            Request::NewChat { .. }
            | Request::Send { .. }
            | Request::Edit { .. }
            | Request::Regenerate { .. } => self.turn(home, pending).await,
            Request::SetHead { head } => {
                self.write(
                    home,
                    Body::Head {
                        chat: chat(),
                        head,
                        re: Some(re),
                    },
                );
            }
            Request::Fork {
                chat,
                from_chat,
                head,
                ..
            } => {
                let found = self.with_model(home, |model| {
                    model.chat(&from_chat).map(|from| {
                        let title = format!("{} (copy)", from.title);
                        let (model, effort) =
                            (from.model.clone(), from.effort.clone());
                        (Some(title), model, effort, from.level)
                    })
                });
                let (title, model, effort, level) = found.unwrap_or_default();
                self.write(
                    home,
                    Body::Chat {
                        chat,
                        home,
                        title: title.unwrap_or_else(|| "New chat".to_owned()),
                        model,
                        effort,
                        level: level.max(Some(self.level(home))),
                        re: Some(re),
                    },
                );
                if head.is_some() {
                    self.write(
                        home,
                        Body::Head {
                            chat,
                            head,
                            re: None,
                        },
                    );
                }
            }
            Request::Rename { title } => {
                let chat = chat();
                let found = self.with_model(home, |m| {
                    m.chat(&chat).map(|chat| {
                        (chat.model.clone(), chat.effort.clone(), chat.level)
                    })
                });
                let (model, effort, level) = found.unwrap_or_default();
                self.write(
                    home,
                    Body::Chat {
                        chat,
                        home,
                        title,
                        model,
                        effort,
                        level,
                        re: Some(re),
                    },
                );
            }
            Request::SetModel { model } => {
                let chat = chat();
                let found = self.with_model(home, |m| {
                    m.chat(&chat).map(|chat| {
                        (chat.title.clone(), chat.effort.clone(), chat.level)
                    })
                });
                let (title, effort, level) = found.unwrap_or_default();
                self.write(
                    home,
                    Body::Chat {
                        chat,
                        home,
                        title,
                        model: Some(model),
                        effort,
                        level,
                        re: Some(re),
                    },
                );
            }
            Request::Approve { call, allow, sig } =>
                self.approve(home, re, chat(), call, allow, sig).await,
            Request::Routine(routine) => {
                let re = Some(re);
                self.write(home, Body::Routine { routine, re });
            }
            Request::RunRoutine { routine } =>
                self.run_routine(home, re, routine),
            Request::Disconnect { connection } =>
                self.disconnect(home, Some(re), connection),
            Request::SetBot { name, ghost, pin } =>
                self.set_bot(home, re, chat(), name, ghost, pin),
            Request::RemoveConnector { connector } =>
                self.remove_connector(home, re, connector),
            Request::SetEffort { effort } => {
                if self.scenario == Scenario::EffortRefused {
                    self.platform.sleep(Self::SLOW).await;
                }
                self.set_effort(home, re, chat(), effort)
            }
            Request::SelectModel { .. }
                if self.lock().home(home).selects_model =>
            {
                self.platform.sleep(Self::SLOW).await;
                self.select_model(home, re, named);
            }
            Request::StopShare { intent: Some(stop) }
                if matches!(
                    self.scenario,
                    Scenario::SharedLinks
                        | Scenario::ChatSnapshots
                        | Scenario::ChatSnapshotFails
                ) =>
            {
                self.lock().snapshots.remove(&stop.id);
                self.write(
                    home,
                    Body::ShareStopped {
                        home,
                        id: stop.id,
                        revision: stop.revision,
                    },
                );
                self.write(
                    home,
                    Body::Ack {
                        re,
                        outcome: Outcome::Done,
                        cut: false,
                    },
                );
            }
            Request::SelectModel { .. } | Request::StopShare { .. } => {
                let why = match self.lock().home(home).kind {
                    HomeKind::Cloud =>
                        "Cloud's software is too old for this request. Cloud \
                        updates by itself, so try again later",
                    _ => Self::TOO_OLD,
                };
                let outcome = Outcome::Failed {
                    message: why.to_owned(),
                };
                self.write(
                    home,
                    Body::Ack {
                        re,
                        outcome,
                        cut: false,
                    },
                );
            }
            Request::Unknown => (),
        }
    }

    /// Runs `routine` now, as `home` does when asked by request `re`, with
    /// its ack: in the routine's chat if it has one, else in a new chat. One
    /// that is off runs as a try, which counts as no run.
    fn run_routine(&self, home: HomeId, re: RecordRef, routine: RoutineId) {
        let mut world = self.lock();
        let found = world.home(home).model.routine(&routine).cloned();
        let mut bodies = Vec::new();
        let outcome = match found {
            Some(found) if found.home == home => {
                let model = &world.home(home).model;
                let chat = match helpers::posts_to(model, &found) {
                    RoutineChat::Same(SameChat::Existing(chat)) => Some(chat),
                    _ => None,
                };
                let request = match chat {
                    Some(_) => Request::Send {
                        text: found.prompt,
                        attachments: Vec::new(),
                        tz: None,
                        after_stop: None,
                        continues: false,
                    },
                    None => Request::NewChat {
                        chat: world.next_id(),
                        text: found.prompt,
                        attachments: Vec::new(),
                        model: None,
                        effort: None,
                        names_effort: false,
                        tz: None,
                        opening: None,
                        outside_confirmed: false,
                    },
                };
                let at = self.platform.now_ms();
                let (run, trial) = match found.enabled {
                    true => (Some(RoutineRun { routine, at }), None),
                    false => (None, Some(routine)),
                };
                bodies.push(Body::Request {
                    home,
                    chat,
                    request,
                    run,
                    trial,
                });
                Outcome::Done
            }
            _ => Outcome::Failed {
                message: "That routine isn't on this home".to_owned(),
            },
        };
        bodies.push(Body::Ack {
            re,
            outcome,
            cut: false,
        });
        self.write_all_locked(&mut world, home.into(), bodies);
    }

    /// Recheck after the delay so a concurrent edit can displace the
    /// choice. A confirmation needs consecutive home records.
    fn select_model(&self, home: HomeId, re: RecordRef, chat: Option<ChatId>) {
        let mut world = self.lock();
        let fake = &world.homes[&home];
        let log = &fake.model;
        let target = log.selection_candidate(&re).map(|pick| &pick.target);
        let chat = chat.and_then(|id| log.chat(&id));
        let catalog = world.catalog();
        let choice = match self.scenario {
            Scenario::PrivacyModelChoice => chat
                .zip(target)
                .filter(|(chat, _)| {
                    !fake.busy.contains(&Some(chat.id))
                        && !fake.stopping.contains(&chat.id)
                        && log.open_turn(&chat.id).next().is_none()
                })
                .ok_or(
                    "This model choice is unavailable. Choose a model again.",
                )
                .and_then(|(chat, target)| {
                    let level = fake.model_choice_level(&catalog, target)?;
                    Ok((chat, target.model(), chat.level.max(Some(level))))
                }),
            Scenario::ModelChoiceSlow
            | Scenario::PrivacyLock
            | Scenario::PrivacyStacked => chat
                .zip(target)
                .and_then(|(chat, target)| {
                    let ModelTarget::Tee(model) = target else {
                        return None;
                    };
                    catalog
                        .models
                        .iter()
                        .any(|m| m.id == *model && m.level == PrivacyLevel::Tee)
                        .then_some((chat, model, chat.level))
                })
                .ok_or("That model isn't available."),
            _ => Err("That model isn't available."),
        };
        let mut bodies = Vec::new();
        let outcome = match choice {
            Ok((chat, model, level)) => {
                bodies.push(Body::Chat {
                    chat: chat.id,
                    home,
                    title: chat.title.clone(),
                    model: Some(model.clone()),
                    effort: chat.effort.clone(),
                    level,
                    re: None,
                });
                Outcome::Done
            }
            Err(why) => Outcome::Failed {
                message: why.to_owned(),
            },
        };
        bodies.push(Body::Ack {
            re,
            outcome,
            cut: false,
        });
        self.write_all_locked(&mut world, home.into(), bodies);
    }

    /// Answers `set_effort` `re`, as a home does: the chat's record with
    /// `effort`, the rest as it was, then the ack; or a refusal, if the
    /// model its next turn would run on doesn't take `effort`, as none does
    /// in [`Scenario::EffortRefused`], or if the home is from before
    /// efforts.
    fn set_effort(
        &self,
        home: HomeId,
        re: RecordRef,
        chat: ChatId,
        effort: Option<Effort>,
    ) {
        let mut world = self.lock();
        let named = world.home(home).model.chat(&chat);
        let named = named.and_then(|chat| chat.model.clone());
        let model = world.turn_model(home, named);
        let takes = effort.as_ref().is_none_or(|e| model.efforts.contains(e))
            && self.scenario != Scenario::EffortRefused;
        let fake = world.home(home);
        let refusal = match (fake.sets_effort(), takes) {
            (false, _) => Some(Self::TOO_OLD),
            (true, false) => Some("This model doesn't take that effort."),
            (true, true) => None,
        };
        let mut bodies = Vec::new();
        if refusal.is_none()
            && let Some(found) = fake.model.chat(&chat)
        {
            bodies.push(Body::Chat {
                chat,
                home,
                title: found.title.clone(),
                model: found.model.clone(),
                effort,
                level: found.level,
                re: None,
            });
        }
        let outcome = match refusal {
            Some(why) => Outcome::Failed {
                message: why.to_owned(),
            },
            None => Outcome::Done,
        };
        bodies.push(Body::Ack {
            re,
            outcome,
            cut: false,
        });
        self.write_all_locked(&mut world, home.into(), bodies);
    }

    /// Answers `set_bot` `re`, as a home does: the chat's new title, then,
    /// as a bot ends, its routines deleted, then its `bot` record, each if
    /// it changes anything, and the ack last.
    fn set_bot(
        &self,
        home: HomeId,
        re: RecordRef,
        chat: ChatId,
        name: Option<String>,
        ghost: Option<Ghost>,
        pin: Option<bool>,
    ) {
        let mut world = self.lock();
        let model = &world.home(home).model;
        let mut bodies = Vec::new();
        if let Some(found) = model.chat(&chat) {
            let name = name
                .and_then(|name| text::label(&name, Routine::MAX_NAME_CHARS));
            if let Some(title) = name.filter(|title| *title != found.title) {
                bodies.push(Body::Chat {
                    chat,
                    home,
                    title,
                    model: found.model.clone(),
                    effort: found.effort.clone(),
                    level: found.level,
                    re: None,
                });
            }
            let was = model.bot(&chat);
            if was.is_some() && ghost.is_none() {
                let routines =
                    model.routines().filter(|r| r.chat == Some(chat));
                bodies.extend(routines.map(|routine| Body::Routine {
                    routine: Routine {
                        deleted: true,
                        ..routine.clone()
                    },
                    re: None,
                }));
            }
            let pinned = was.is_some_and(|bot| bot.pin.is_some());
            let pin = ghost.is_some() && pin.unwrap_or(pinned);
            let was = was.map(|bot| (&bot.ghost, pinned));
            if was != ghost.as_ref().map(|ghost| (ghost, pin)) {
                bodies.push(Body::Bot { chat, ghost, pin });
            }
        }
        let outcome = Outcome::Done;
        bodies.push(Body::Ack {
            re,
            outcome,
            cut: false,
        });
        self.write_all_locked(&mut world, home.into(), bodies);
    }

    /// Runs a turn for a `new_chat`, `send`, `edit` or `regenerate`.
    async fn turn(&self, home: HomeId, pending: PendingRequest) {
        let re = pending.re;
        let chat = pending.chat.expect("A turn's chat");
        if self.lock().home(home).blocks_turn(chat, &pending.request) {
            self.write(
                home,
                Body::Ack {
                    re,
                    outcome: Outcome::Failed {
                        message: TEE_ONLY_ROUTE_REFUSAL.to_owned(),
                    },
                    cut: false,
                },
            );
            return;
        }
        // A `send` moves past the call its chat waits at, if any.
        let moved = match &pending.request {
            Request::Send { .. } => self.move_past(home, chat).await,
            _ => false,
        };
        let first_chat = self.first_chat_reply(home, chat, &pending.request);
        // The routine whose run makes the chat it is to keep, and the
        // chat's name.
        let keeps = pending.routine().and_then(|id| {
            self.with_model(home, |model| {
                let routine = model.routine(&id)?;
                match helpers::posts_to(model, routine) {
                    RoutineChat::Same(SameChat::New(name))
                        if helpers::repeats(routine) =>
                        Some((routine.clone(), name)),
                    _ => None,
                }
            })
        });
        let text = match pending.request {
            Request::NewChat {
                text,
                attachments,
                model,
                effort,
                names_effort,
                tz,
                ..
            } => {
                let effort = self.new_chat_effort(home, effort, names_effort);
                // Recorded, so that a later change of the settings' model
                // leaves the chat where it is.
                let picked = self.lock().turn_model(home, model.clone());
                let level = self.level(home).max(picked.level);
                let (keeps, name) = keeps.unzip();
                self.write(
                    home,
                    Body::Chat {
                        chat,
                        home,
                        title: name
                            .flatten()
                            .unwrap_or_else(|| helpers::title(&text)),
                        model: Some(model.unwrap_or(picked.id)),
                        effort,
                        level: Some(level),
                        re: None,
                    },
                );
                if let Some(routine) = keeps {
                    let routine = Routine {
                        chat: Some(chat),
                        own_chat: None,
                        ..routine
                    };
                    self.write(home, Body::Routine { routine, re: None });
                }
                self.user_node(home, chat, re, &text, attachments, tz);
                // For a `set_effort` that waited for the chat.
                self.poke();
                text
            }
            Request::Send {
                text,
                attachments,
                tz,
                ..
            } => {
                self.user_node(home, chat, re, &text, attachments, tz);
                text
            }
            Request::Edit {
                node,
                text,
                attachments,
                tz,
            } => {
                let parent = self.with_model(home, |model| {
                    model.node(&node).and_then(|entry| entry.node.parent)
                });
                self.write(
                    home,
                    Body::Head {
                        chat,
                        head: parent,
                        re: None,
                    },
                );
                self.user_node(home, chat, re, &text, attachments, tz);
                text
            }
            Request::Regenerate { node } => {
                let text = self.with_model(home, |model| {
                    match model.node(&node).map(|entry| &entry.node.payload) {
                        Some(Payload::User { text, .. }) => text.clone(),
                        _ => String::new(),
                    }
                });
                self.write(
                    home,
                    Body::Head {
                        chat,
                        head: Some(node),
                        re: None,
                    },
                );
                text
            }
            _ => unreachable!("A turn's request"),
        };

        self.run(home, chat, RunState::Thinking);
        match self.reply(home, chat, &text, moved, first_chat).await {
            Some(outcome) => self.end_turn(home, chat, outcome),
            // The turn goes on once the call is answered.
            None => self.run(home, chat, RunState::WaitingApproval),
        }
    }

    /// The effort `home` records for a new chat that asks for `effort`,
    /// whether or not the chat's model takes it: that one if the request
    /// names its effort outright (`named`), and otherwise that one, else the
    /// settings'. A home from before efforts records none.
    fn new_chat_effort(
        &self,
        home: HomeId,
        effort: Option<Effort>,
        named: bool,
    ) -> Option<Effort> {
        let mut world = self.lock();
        let fake = world.home(home);
        let setting = || fake.model.settings()?.effort.clone();
        let recorded = || match named {
            true => effort,
            false => effort.or_else(setting),
        };
        fake.sets_effort().then(recorded).flatten()
    }

    /// Ends `chat`'s turn: answers the turn requests it took with `outcome`.
    fn end_turn(&self, home: HomeId, chat: ChatId, outcome: Outcome) {
        let mut world = self.lock();
        let fake = world.home(home);
        let open = fake.model.open_turn(&chat).map(|pending| pending.re);
        let taken = open.filter(|re| fake.taken.contains(re));
        for re in taken.collect::<Vec<_>>() {
            let outcome = outcome.clone();
            self.write_locked(
                &mut world,
                home.into(),
                Body::Ack {
                    re,
                    outcome,
                    cut: false,
                },
            );
        }
        drop(world);
        self.run(home, chat, RunState::Idle);

        let mut world = self.lock();
        world.home(home).stopping.remove(&chat);
        if outcome != Outcome::NoCredit {
            let on_computer = world.home(home).on_computer();
            world.charge(World::TURN_MICRO, on_computer);
        }
        let credits = world.credits(self.platform.now_ms() / 1000);
        drop(world);
        if let Some(client) = self.client.upgrade() {
            client.update_account(|account| {
                self.read_credit(&mut account.state, credits);
            });
        }
    }

    /// The reply of the account's first chat, `chat`, that `request` asks
    /// for, unless its words ask for another: one that ends with a next
    /// step, to the new chat marked with the opening, then one that asks
    /// the user's name, while the account has none.
    fn first_chat_reply(
        &self,
        home: HomeId,
        chat: ChatId,
        request: &Request,
    ) -> Option<&'static str> {
        let mut world = self.lock();
        let fake = world.home(home);
        match request {
            Request::NewChat {
                opening: Some(_), ..
            } => {
                fake.first_chat = Some(chat);
                Some(script::FIRST_CHAT_REPLY)
            }
            Request::Send { .. } if fake.first_chat == Some(chat) => {
                fake.first_chat = None;
                let about = fake.model.about();
                let named = about.and_then(|entry| entry.about.shown_name());
                named.is_none().then_some(script::NAME_REPLY)
            }
            _ => None,
        }
    }

    /// The thought and the reply that go on from `chat`'s cut turn, if a
    /// Continue sent the message that its turn answers.
    fn continuation(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Option<(&'static str, &'static str)> {
        self.with_model(home, |model| {
            let path = model.path(&chat);
            let (message, before) = path.split_last()?;
            let Payload::User {
                from: Some(from), ..
            } = &message.payload
            else {
                return None;
            };
            if !model.continues(from) {
                return None;
            }
            let cut =
                before.iter().rev().find_map(|node| match &node.payload {
                    Payload::Assistant {
                        text, reasoning, ..
                    } => Some((reasoning.as_deref(), text.as_str())),
                    _ => None,
                });
            let (thought, text) = cut.unwrap_or_default();
            Some(script::continuation(thought, text))
        })
    }

    /// The agent's reply to `text`, as it decides from the words in it, or
    /// a short one if it `moved` past a call, or one that goes on from a cut
    /// turn if a Continue sent it, or else `first_chat`'s, if any, unless it
    /// asks to look at the notes: how the turn ended, or `None` if it waits
    /// for an approval.
    async fn reply(
        &self,
        home: HomeId,
        chat: ChatId,
        text: &str,
        moved: bool,
        first_chat: Option<&str>,
    ) -> Option<Outcome> {
        // A test's texts: see `script::render_cost`. Answered whatever the
        // credit.
        if let Some(name) = text.strip_prefix(script::RENDER_COST) {
            return self.render_cost(home, chat, name).await;
        }
        let out = {
            let mut world = self.lock();
            let on_computer = world.home(home).on_computer();
            world.pool_micro(on_computer) <= 0
        };
        if out {
            return Some(Outcome::NoCredit);
        }
        if self.scenario == Scenario::ModelQuiet
            && self.keep_quiet(home, chat).await.is_err()
        {
            return Some(Outcome::Stopped);
        }
        let words = text.to_lowercase();
        let replied = if moved {
            self.say(home, chat, script::MOVED_ON_REPLY).await
        } else if let Some((thought, reply)) = self.continuation(home, chat) {
            let usage = script::CONTINUED_USAGE;
            self.assistant_using(home, chat, Some(thought), reply, usage)
                .await
                .map(|()| Some(Outcome::Done))
        } else if words.contains("fail") {
            self.fail(home, chat).await
        } else if words.contains("loop") {
            self.keep_going(home, chat).await
        } else if words.contains("grind") {
            self.grind(home, chat, false).await
        } else if words.contains("toil") {
            self.grind(home, chat, true).await
        } else if words.contains("fumble") {
            self.fumble(home, chat).await
        } else if words.contains("quick") {
            self.say(home, chat, script::QUICK_REPLY).await
        } else if words.contains("long") {
            self.say(home, chat, &script::long_reply()).await
        } else if words.contains("footnote") {
            self.say(home, chat, script::FOOTNOTED_REPLY).await
        } else if words.contains("sources") {
            self.say(home, chat, script::SOURCES_REPLY).await
        } else if words.contains("research") {
            self.research(home, chat).await
        } else if words.contains("formula") {
            self.say(home, chat, script::MATH_REPLY).await
        } else if words.contains("ponder") {
            self.ponder(home, chat).await
        } else if words.contains("mull") {
            self.mull(home, chat).await
        } else if let Some(input) = script::about_user(text) {
            self.set_about_user(home, chat, input).await
        } else if words.contains("remember") {
            self.remember(home, chat, text).await
        } else if words.contains("picture") {
            let broken = words.contains("broken");
            self.show_pictures(home, chat, broken).await
        } else if words.contains("product") {
            self.show_products(home, chat).await
        } else if words.contains("places") {
            let bare = words.contains("bare");
            self.show_places(home, chat, bare).await
        } else if words.contains("my order") {
            self.show_order(home, chat, &words).await
        } else if words.contains("choose") {
            self.ask(home, chat).await
        } else if words.contains("browser") {
            self.hand_over(home, chat).await
        } else if let Some(done) = script::hand_over_answer(text) {
            self.after_hand_over(home, chat, done).await
        } else if let Some(size) = script::shirt_size(text) {
            self.say(home, chat, &format!("{size} it is.")).await
        } else if words.contains("slides") {
            self.make_slides(home, chat).await
        } else if words.contains("to-do") {
            self.add_todo(home, chat).await
        } else if let Some(kind) = script::wants(&words) {
            self.offer(home, chat, kind).await
        } else if let Some(reply) = first_chat
            && !words.contains("notes")
        {
            self.say(home, chat, reply).await
        } else {
            self.look_at_notes(home, chat).await
        };
        replied.unwrap_or(Some(Outcome::Stopped))
    }

    /// Says nothing for [`Ctx::MODEL_QUIET_FOR`], unless `stop` stops the
    /// chat's turn, which it checks for as often as it streams a piece.
    async fn keep_quiet(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<(), Stopped> {
        let mut left = Ctx::MODEL_QUIET_FOR;
        while !left.is_zero() {
            if self.lock().home(home).stopping.contains(&chat) {
                return Err(Stopped);
            }
            let wait = left.min(Ctx::DELTA_INTERVAL);
            self.platform.sleep(wait).await;
            left -= wait;
        }
        Ok(())
    }

    /// Replies with `text`, and nothing else.
    async fn say(
        &self,
        home: HomeId,
        chat: ChatId,
        text: &str,
    ) -> Result<Option<Outcome>, Stopped> {
        self.assistant(home, chat, None, text).await?;
        Ok(Some(Outcome::Done))
    }

    /// Thinks, then ends the turn with no reply, as a model can.
    async fn ponder(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        self.assistant(home, chat, Some(script::REASONING), "")
            .await?;
        Ok(Some(Outcome::Done))
    }

    /// Thinks at length, for some 15 seconds, then replies.
    async fn mull(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        let (reasoning, reply) = (script::long_thought(), script::MULLED_REPLY);
        let usage = script::MULL_USAGE;
        self.assistant_using(home, chat, Some(&reasoning), reply, usage)
            .await?;
        Ok(Some(Outcome::Done))
    }

    /// Searches the web twice, then replies, each response having used what
    /// [`script::RESEARCH_USAGE`] says.
    async fn research(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        let [first, second, last] = script::RESEARCH_USAGE;
        let searches = [first, second].into_iter().zip(script::LISBON_SEARCHES);
        for (usage, (query, title, url)) in searches {
            self.assistant_using(home, chat, None, "", usage).await?;
            let input = json!({ "query": query }).to_string();
            let call = self
                .tool_call(home, chat, "web_search", &input, None)
                .await?;
            self.run(home, chat, RunState::Tool);
            let found = script::found(title, url);
            self.tool_result(home, chat, &call, &found, false).await?;
            self.run(home, chat, RunState::Thinking);
        }
        let reply = script::RESEARCH_REPLY;
        self.assistant_using(home, chat, None, reply, last).await?;
        Ok(Some(Outcome::Done))
    }

    /// Replies with the test text `name` names (`script::render_cost`),
    /// written whole, or streamed in 200 pieces first if `name` ends
    /// `:streamed`.
    async fn render_cost(
        &self,
        home: HomeId,
        chat: ChatId,
        name: &str,
    ) -> Option<Outcome> {
        // What follows the name is the message's own.
        let name = name.split_whitespace().next().unwrap_or_default();
        if let Some(outcome) = self.render_cost_scene(home, chat, name).await {
            return Some(outcome);
        }
        let (name, streamed) = match name.strip_suffix(":streamed") {
            Some(name) => (name, true),
            None => (name, false),
        };
        let text = script::render_cost(name)
            .unwrap_or_else(|| format!("No render-cost text {name}."));
        let id = NodeId::from_rng(&mut SysRng::new());
        if streamed {
            let len = text.len().div_ceil(200);
            let mut rest = text.as_str();
            while !rest.is_empty() {
                let mut end = len.min(rest.len());
                while !rest.is_char_boundary(end) {
                    end += 1;
                }
                let (piece, after) = rest.split_at(end);
                let field = DeltaField::Text;
                if self.stream_piece(home, chat, id, field, piece).is_err() {
                    return Some(Outcome::Stopped);
                }
                rest = after;
                self.platform.sleep(Ctx::DELTA_INTERVAL).await;
            }
        }
        let payload = Payload::Assistant {
            text,
            reasoning: None,
            model: ModelId::from(script::MODEL),
            usage: None,
        };
        self.node(home, chat, id, payload, None);
        Some(Outcome::Done)
    }

    /// Plays the test scene `name` names, if it names one, then says it
    /// ended as a text's last paragraph does: a command that prints much,
    /// a long result, a long chat, many chats, another device's long
    /// message, or large files.
    async fn render_cost_scene(
        &self,
        home: HomeId,
        chat: ChatId,
        name: &str,
    ) -> Option<Outcome> {
        let played = if let Some(size) = name.strip_prefix("output-") {
            self.print(home, chat, script::size(size)?).await
        } else if let Some(size) = name.strip_prefix("result-") {
            let (size, above) = match size.strip_suffix("-above") {
                Some(size) => (size, true),
                None => (size, false),
            };
            self.found(home, chat, script::size(size)?, above).await
        } else if let Some(n) = name.strip_prefix("chats-") {
            Ok(self.seed_chats(home, n.parse().ok()?))
        } else if let Some(n) = name.strip_prefix("chat-") {
            Ok(self.seed_chat(home, chat, n.parse().ok()?))
        } else if let Some(message) = name.strip_prefix("user-") {
            let (size, prose) = match message.rsplit_once('-')? {
                (size, "prose") => (size, true),
                (size, "line") => (size, false),
                _ => return None,
            };
            let text = script::message(script::size(size)?, prose);
            Ok(self.seed_message(home, chat, &text))
        } else if name == "files" {
            self.lock().home(home).files.render_cost();
            Ok("2 files of 2 MiB, a folder of 1,000 files".to_owned())
        } else {
            return None;
        };
        let Ok(units) = played else {
            return Some(Outcome::Stopped);
        };
        let payload = Payload::Assistant {
            text: format!("End of {name}: {units}."),
            reasoning: None,
            model: ModelId::from(script::MODEL),
            usage: None,
        };
        let id = NodeId::from_rng(&mut SysRng::new());
        self.node(home, chat, id, payload, None);
        Some(Outcome::Done)
    }

    /// Runs a command that prints `size` bytes of paths, streamed as the
    /// shell tool streams a fast command's output: whole lines, at most
    /// 8 KiB a read, a read every 10 ms. Its result keeps what the tool's
    /// does, the last lines that fit.
    async fn print(
        &self,
        home: HomeId,
        chat: ChatId,
        size: usize,
    ) -> Result<String, Stopped> {
        let input = script::shell("find / -name '*.js'");
        let call = self.tool_call(home, chat, "shell", &input, None).await?;
        self.run(home, chat, RunState::Tool);
        let id = NodeId::from_rng(&mut SysRng::new());
        let output = script::paths(size);
        let reads = script::reads(&output);
        for read in &reads {
            self.stream_piece(home, chat, id, DeltaField::ToolOutput, read)?;
            self.platform.sleep(Self::READ_INTERVAL).await;
        }
        let payload = Payload::ToolResult {
            call,
            output: vec![Part::Text {
                text: script::tail(&output),
            }],
            is_error: false,
        };
        self.node(home, chat, id, payload, None);
        self.run(home, chat, RunState::Thinking);
        Ok(format!("{} reads, {} bytes", reads.len(), output.len()))
    }

    /// Searches mail, finding one line of compact JSON of about `size`
    /// bytes, written whole as the mail tools write theirs; then, if
    /// `above`, replies at a length that scrolls the call out of view.
    async fn found(
        &self,
        home: HomeId,
        chat: ChatId,
        size: usize,
        above: bool,
    ) -> Result<String, Stopped> {
        let input = json!({ "text": "invoice", "limit": 50 }).to_string();
        let call = self
            .tool_call(home, chat, "search_mail", &input, None)
            .await?;
        let text = script::mails(size);
        let units = format!("{} bytes in one line", text.len());
        let payload = Payload::ToolResult {
            call,
            output: vec![Part::Text { text }],
            is_error: false,
        };
        self.node(
            home,
            chat,
            NodeId::from_rng(&mut SysRng::new()),
            payload,
            None,
        );
        if above {
            let payload = Payload::Assistant {
                text: script::filler(),
                reasoning: None,
                model: ModelId::from(script::MODEL),
                usage: None,
            };
            let id = NodeId::from_rng(&mut SysRng::new());
            self.node(home, chat, id, payload, None);
        }
        Ok(units)
    }

    /// Writes `n` more messages to `chat`, each a short question and an
    /// answer of about 1 KB, every tenth with a command and its result
    /// before the answer.
    fn seed_chat(&self, home: HomeId, chat: ChatId, n: usize) -> String {
        let records = self.seed(|world, now| {
            let other = world.next_id::<WriterId>();
            let answer = script::answer();
            let at = now.saturating_sub(n as u64 * 6 * 4_000);
            let mut seed = Seeder::of_chat(world, home, chat, at);
            for i in 1..=n {
                seed.send(other, &format!("Question {i}: what changed?"));
                if i % 10 == 0 {
                    let input = script::shell("ls -la ~/notes");
                    let call = seed.tool_call("shell", &input, None, None);
                    seed.tool_result(&call, script::LISTING, false);
                }
                seed.assistant(None, &answer);
                seed.ack(Outcome::Done);
            }
        });
        format!("{n} messages, {records} records")
    }

    /// Writes another device's message `text` to `chat`, and its answer.
    fn seed_message(&self, home: HomeId, chat: ChatId, text: &str) -> String {
        let records = self.seed(|world, now| {
            let other = world.next_id::<WriterId>();
            let mut seed = Seeder::of_chat(world, home, chat, now);
            seed.send(other, text);
            seed.assistant(None, "Your message came.");
            seed.ack(Outcome::Done);
        });
        let len = text.len();
        format!("{len} bytes from another device, {records} records")
    }

    /// Writes `n` more chats to `home`, each a question and its answer.
    fn seed_chats(&self, home: HomeId, n: usize) -> String {
        let records = self.seed(|world, now| {
            let other = world.next_id::<WriterId>();
            let start = now.saturating_sub(n as u64 * 5 * 4_000);
            for i in 1..=n {
                let at = start + (i as u64 - 1) * 5 * 4_000;
                let mut seed = Seeder::new(world, home, at);
                let text = format!("Question {i}: what changed?");
                seed.new_chat(other, &text, &format!("Chat {i}"));
                seed.assistant(None, "Nothing since yesterday.");
                seed.ack(Outcome::Done);
            }
        });
        format!("{n} chats, {records} records")
    }

    /// Writes what `seed` writes, given the time, to the log, and has the
    /// client read it all in one change: how many records it wrote.
    fn seed(&self, seed: impl FnOnce(&mut World, u64)) -> usize {
        let mut world = self.lock();
        let from = world.log.len();
        seed(&mut world, self.platform.now_ms());
        let records = world.log[from..].to_vec();
        drop(world);
        let count = records.len();
        self.read_at_once(from, records);
        count
    }

    /// Starts on a reply, then fails.
    async fn fail(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        let reasoning = Some("This needs the provider to stay up.");
        self.assistant(home, chat, reasoning, "Working on it…")
            .await?;
        let message = "The model's provider stopped answering. (The fake \
                       agent fails any message with \"fail\" in it.)";
        let outcome = Outcome::Failed {
            message: message.to_owned(),
        };
        Ok(Some(outcome))
    }

    /// Runs a command again and again, as a model that loops does, then ends
    /// the turn as stopped at its bound.
    async fn keep_going(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        self.assistant(home, chat, None, script::FIRST_REPLY)
            .await?;
        let input = script::shell("ls -la ~/notes");
        for _ in 0..3 {
            let call =
                self.tool_call(home, chat, "shell", &input, None).await?;
            self.run(home, chat, RunState::Tool);
            self.tool_result(home, chat, &call, script::LISTING, false)
                .await?;
            self.run(home, chat, RunState::Thinking);
        }
        let steps = script::MOST_STEPS;
        Ok(Some(Outcome::Steps { steps }))
    }

    /// Thinks and runs a dozen commands of its own, two of which fail, with
    /// no reply, as a model that grinds at a task does. Then it ends the turn
    /// as stopped at a bound of that many steps, or if it `holds`, thinks on
    /// until `stop` stops it.
    async fn grind(
        &self,
        home: HomeId,
        chat: ChatId,
        holds: bool,
    ) -> Result<Option<Outcome>, Stopped> {
        for (thought, command, output, failed) in script::GRIND {
            self.assistant(home, chat, Some(thought), "").await?;
            let input = script::shell(command);
            let call =
                self.tool_call(home, chat, "shell", &input, None).await?;
            self.run(home, chat, RunState::Tool);
            self.tool_result(home, chat, &call, output, failed).await?;
            self.run(home, chat, RunState::Thinking);
        }
        if holds {
            return Err(self.until_stopped(home, chat).await);
        }
        let steps = script::GRIND_STEPS;
        Ok(Some(Outcome::Steps { steps }))
    }

    /// Thinks until `stop` stops the turn.
    async fn until_stopped(&self, home: HomeId, chat: ChatId) -> Stopped {
        while !self.lock().home(home).stopping.contains(&chat) {
            self.platform.sleep(Ctx::DELTA_INTERVAL).await;
        }
        Stopped
    }

    /// Reads three of the user's orders and fails to read a fourth, then
    /// asks which size of shirt four times in ways `ask_user` refuses, as a
    /// model that gets a call wrong tries it again, before it asks right,
    /// which ends the turn.
    async fn fumble(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        self.assistant(home, chat, None, script::FUMBLE_REPLY)
            .await?;
        for (path, said) in script::ORDERS {
            let input = json!({ "path": path }).to_string();
            let call = self.tool_call(home, chat, "read", &input, None).await?;
            let missing = format!("No such file: {path}");
            let output = said.unwrap_or(&missing);
            self.tool_result(home, chat, &call, output, said.is_none())
                .await?;
        }
        for (question, options) in script::FUMBLED_QUESTIONS {
            let input =
                json!({ "question": question, "options": options }).to_string();
            // In the tool's own words, so one it would take isn't asked.
            let Err(refused) = Question::parse(&input) else {
                continue;
            };
            let call = self
                .tool_call(home, chat, Question::TOOL, &input, None)
                .await?;
            self.tool_result(home, chat, &call, &refused, true).await?;
        }
        let input = script::question();
        let call = self
            .tool_call(home, chat, Question::TOOL, &input, None)
            .await?;
        self.tool_result(home, chat, &call, script::ASKED, false)
            .await?;
        Ok(Some(Outcome::Done))
    }

    /// Offers to connect the user's `kind`, which waits for the user, unless
    /// a connection that works grants it already: the call then goes ahead,
    /// and says so. A broken connection grants nothing.
    async fn offer(
        &self,
        home: HomeId,
        chat: ChatId,
        kind: Grant,
    ) -> Result<Option<Outcome>, Stopped> {
        let granted = self.with_model(home, |model| {
            model.connections().any(|c| {
                c.home == home
                    && c.state == ConnectionState::Connected
                    && c.grants.contains(&kind)
            })
        });
        let why = script::offer_why(kind);
        let input = json!({ "kind": kind, "why": why }).to_string();
        if !granted {
            let reply = match kind {
                Grant::Calendar => script::OFFER_CALENDAR_REPLY,
                Grant::Files => script::OFFER_FILES_REPLY,
                _ => script::OFFER_MAIL_REPLY,
            };
            self.assistant(home, chat, None, reply).await?;
            let gate = Some(Gate::Approval);
            self.tool_call(home, chat, OFFER_CONNECTION, &input, gate)
                .await?;
            return Ok(None);
        }
        let call = self
            .tool_call(home, chat, OFFER_CONNECTION, &input, None)
            .await?;
        self.tool_result(home, chat, &call, script::ALREADY_CONNECTED, false)
            .await?;
        self.assistant(home, chat, None, script::CONNECTED_REPLY)
            .await?;
        Ok(Some(Outcome::Done))
    }

    /// Adds `note` to `home`'s memory with a call to `remember`, unless the
    /// settings turn memory off.
    async fn remember(
        &self,
        home: HomeId,
        chat: ChatId,
        note: &str,
    ) -> Result<Option<Outcome>, Stopped> {
        let input = json!({ "note": note }).to_string();
        let call = self.tool_call(home, chat, "remember", &input, None).await?;
        let on = self.with_model(home, |model| {
            model.settings().is_none_or(|s| s.memory)
        });
        if !on {
            let output = script::MEMORY_OFF;
            self.tool_result(home, chat, &call, output, true).await?;
            return self.say(home, chat, script::MEMORY_OFF_REPLY).await;
        }

        let kept = self.add_note(home, note);
        let output = format!("Remembered: {kept}");
        self.tool_result(home, chat, &call, &output, false).await?;
        self.say(home, chat, script::REMEMBERED_REPLY).await
    }

    /// Adds a note of `text` to `home`'s memory, as its agent; returns the
    /// note as the agent reads it.
    fn add_note(&self, home: HomeId, text: &str) -> String {
        let op = EntryOp::Add {
            text: text.to_owned(),
            of: None,
        };
        let body = Body::MemoryEntry { home, op };
        let mut world = self.lock();
        self.write_locked(&mut world, home.into(), body);
        let seq = world.log.len() as u64;
        helpers::note_object(seq, self.platform.now_ms(), text)
    }

    /// Sets what `input` gives of the user's name and time zone with a call
    /// to `set_about_user`, keeping the other.
    async fn set_about_user(
        &self,
        home: HomeId,
        chat: ChatId,
        input: Value,
    ) -> Result<Option<Outcome>, Stopped> {
        let call = self
            .tool_call(home, chat, "set_about_user", &input.to_string(), None)
            .await?;
        let field = |key: &str| {
            let value = input.get(key)?.as_str()?.trim();
            Some((!value.is_empty()).then(|| value.to_owned()))
        };
        let latest = self.with_model(home, |model| {
            model.about().map(|entry| entry.about.clone())
        });
        let latest = latest.unwrap_or_default();
        let about = About {
            name: field("name").unwrap_or_else(|| latest.name.clone()),
            tz: field("time_zone").unwrap_or_else(|| latest.tz.clone()),
            ..latest
        };
        let name = about.name.as_deref().unwrap_or("none");
        let tz = about.tz.as_deref().unwrap_or("same as their device");
        let output =
            format!("Saved. As they now are:\nName: {name}\nTime zone: {tz}");
        self.write(home, Body::About(about));
        self.tool_result(home, chat, &call, &output, false).await?;
        self.say(home, chat, script::ABOUT_SET_REPLY).await
    }

    /// Asks which size of shirt the user wants, which ends the turn.
    async fn ask(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        self.assistant(home, chat, None, script::ASK_REPLY).await?;
        let input = script::question();
        let call = self
            .tool_call(home, chat, Question::TOOL, &input, None)
            .await?;
        self.tool_result(home, chat, &call, script::ASKED, false)
            .await?;
        Ok(Some(Outcome::Done))
    }

    /// Opens a shop's sign-in page in the chat's tab, then hands the user
    /// the sign-in, which ends the turn.
    async fn hand_over(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        self.assistant(home, chat, None, script::BROWSER_REPLY)
            .await?;
        let input = script::shop();
        let call = self
            .tool_call(home, chat, "browser_open", &input, None)
            .await?;
        self.run(home, chat, RunState::Tool);
        self.lock()
            .home(home)
            .tabs
            .insert(chat, browser::Tab::new());
        self.tool_result(home, chat, &call, script::SHOP_OPENED, false)
            .await?;
        self.run(home, chat, RunState::Thinking);
        let input = script::hand_over();
        let call = self
            .tool_call(home, chat, HandOver::TOOL, &input, None)
            .await?;
        self.tool_result(home, chat, &call, script::HANDED_OVER, false)
            .await?;
        Ok(Some(Outcome::Done))
    }

    /// Reads the page once the user answered the hand-over, `done` or not,
    /// then replies. The read waits while this device holds the tab's
    /// control, as a real browser call does, saying so in its output.
    async fn after_hand_over(
        &self,
        home: HomeId,
        chat: ChatId,
        done: bool,
    ) -> Result<Option<Outcome>, Stopped> {
        let call = self
            .tool_call(home, chat, "browser_read", "{}", None)
            .await?;
        self.run(home, chat, RunState::Tool);
        let id = NodeId::from_rng(&mut SysRng::new());
        let field = DeltaField::ToolOutput;
        let mut output = String::new();
        let mut ended = Ok(());
        if self.holds_control(home, chat) {
            self.set_waiting(home, chat, true);
            let waiting = format!("{}\n", agent_browser::WAITING);
            (output, ended) =
                self.stream(home, chat, id, field, &waiting).await;
            while ended.is_ok() && self.holds_control(home, chat) {
                if self.lock().home(home).stopping.contains(&chat) {
                    ended = Err(Stopped);
                }
                self.platform.sleep(Ctx::DELTA_INTERVAL).await;
            }
            self.set_waiting(home, chat, false);
        }
        if ended.is_ok() {
            let (read, reading) =
                self.stream(home, chat, id, field, script::PAGE_READ).await;
            output.push_str(&read);
            ended = reading;
        }
        let payload = Payload::ToolResult {
            call,
            output: vec![Part::Text { text: output }],
            is_error: ended.is_err(),
        };
        self.node(home, chat, id, payload, None);
        ended?;
        self.run(home, chat, RunState::Thinking);
        let reply = match done {
            true => script::SIGNED_IN_REPLY,
            false => script::NOT_SIGNED_IN_REPLY,
        };
        self.say(home, chat, reply).await
    }

    /// Shows three pictures of mugs, then replies; if `broken`, the third's
    /// blob lies about its size.
    async fn show_pictures(
        &self,
        home: HomeId,
        chat: ChatId,
        broken: bool,
    ) -> Result<Option<Outcome>, Stopped> {
        let input = script::pictures();
        let call = self
            .tool_call(home, chat, Pictures::TOOL, &input, None)
            .await?;
        self.run(home, chat, RunState::Tool);
        let blobs = script::MUGS
            .iter()
            .zip(1..)
            .map(|(&(_, color), n)| {
                let name = format!("picture-{n}.png");
                let data = match broken && n == 3 {
                    true =>
                        script::lying(script::png(color, script::CARD_PICTURE)),
                    false => script::png(color, script::CARD_PICTURE),
                };
                self.keep(File {
                    name,
                    media_type: "image/png".to_owned(),
                    data,
                })
            })
            .collect::<Vec<_>>();
        let output = script::SHOWN;
        self.tool_result_with(home, chat, &call, output, blobs, false)
            .await?;
        self.run(home, chat, RunState::Thinking);
        self.say(home, chat, script::PICTURES_REPLY).await
    }

    /// Shows four mugs as products, three with pictures, then replies.
    async fn show_products(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        let input = script::products();
        let call = self
            .tool_call(home, chat, Products::TOOL, &input, None)
            .await?;
        self.run(home, chat, RunState::Tool);
        let pictured = script::PRODUCTS.iter().zip(1..);
        let blobs = pictured.filter_map(|(product, n)| {
            Some(self.keep(File {
                name: format!("picture-{n}.png"),
                media_type: "image/png".to_owned(),
                data: script::png(product.color?, script::CARD_PICTURE),
            }))
        });
        let blobs = blobs.collect::<Vec<_>>();
        let output = script::PRODUCTS_SHOWN;
        self.tool_result_with(home, chat, &call, output, blobs, false)
            .await?;
        self.run(home, chat, RunState::Thinking);
        self.say(home, chat, script::PRODUCTS_REPLY).await
    }

    /// Answers, then shows six tennis courts as places, each with every
    /// value and a picture; or if `bare`, one by its name alone.
    async fn show_places(
        &self,
        home: HomeId,
        chat: ChatId,
        bare: bool,
    ) -> Result<Option<Outcome>, Stopped> {
        self.assistant(home, chat, None, script::PLACES_REPLY)
            .await?;
        let input = script::places(bare);
        let call = self
            .tool_call(home, chat, Places::TOOL, &input, None)
            .await?;
        self.run(home, chat, RunState::Tool);
        let shown = match bare {
            true => 0,
            false => script::PLACES.len(),
        };
        let blobs = script::PLACES.iter().zip(1..).take(shown);
        let blobs = blobs.map(|(place, n)| {
            self.keep(File {
                name: format!("picture-{n}.png"),
                media_type: "image/png".to_owned(),
                data: script::png(place.color, script::CARD_PICTURE),
            })
        });
        let blobs = blobs.collect::<Vec<_>>();
        let output = json!({ "shown": (1..=shown).collect::<Vec<_>>() });
        self.tool_result_with(
            home,
            chat,
            &call,
            &output.to_string(),
            blobs,
            false,
        )
        .await?;
        Ok(Some(Outcome::Done))
    }

    /// Shows an order of two mugs at the stage `words` name, then replies.
    async fn show_order(
        &self,
        home: HomeId,
        chat: ChatId,
        words: &str,
    ) -> Result<Option<Outcome>, Stopped> {
        let input = script::order(words);
        let call = self
            .tool_call(home, chat, Order::TOOL, &input, None)
            .await?;
        self.tool_result(home, chat, &call, script::ORDER_SHOWN, false)
            .await?;
        self.say(home, chat, script::ORDER_REPLY).await
    }

    /// Adds a to-do at HEY, if `home` has HEY connected, by a call of its
    /// tool that asks in `ask`, unless the user allowed it always as it is
    /// now, as a home's gate has it. A home without HEY looks at the notes.
    async fn add_todo(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        let found = self.with_model(home, |model| {
            let mut connectors = model.connectors();
            let hey = connectors.find(|c| {
                c.home == home
                    && c.listed.as_deref() == Some("hey")
                    && c.state == ConnectorState::Connected
            })?;
            let tool = hey.tools.iter().find(|t| t.name == script::ADD_TODO)?;
            let allow = model.tool_allow(home, hey.id);
            let mut allowed = allow.into_iter().flat_map(|allow| &allow.tools);
            let allowed =
                allowed.any(|a| a.name == tool.name && a.hash == tool.hash);
            let mode = model.settings().map_or(Mode::default(), |s| *s.mode);
            Some((hey.clone(), tool.clone(), mode == Mode::Auto || allowed))
        });
        let Some((hey, tool, unasked)) = found else {
            return self.look_at_notes(home, chat).await;
        };

        self.assistant(home, chat, None, script::TODO_REPLY).await?;
        let arguments = json!({ "title": script::TODO_TITLE });
        let gate = (!unasked).then_some(Gate::Approval);
        let call = self
            .connector_call(home, chat, &hey, &tool, arguments, gate)
            .await?;
        if !unasked {
            return Ok(None);
        }
        self.run(home, chat, RunState::Tool);
        self.tool_result(home, chat, &call, script::TODO_ADDED, false)
            .await?;
        self.run(home, chat, RunState::Thinking);
        self.assistant(home, chat, None, script::TODO_ADDED_REPLY)
            .await?;
        Ok(Some(Outcome::Done))
    }

    /// Writes a page of slides to `home`'s computer, and links it.
    async fn make_slides(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        let input = script::slides_call();
        let call = self
            .tool_call(home, chat, "write_file", &input, None)
            .await?;
        self.run(home, chat, RunState::Tool);
        let slides = script::SLIDES.as_bytes().to_vec();
        self.lock()
            .home(home)
            .files
            .write_file(script::SLIDES_PATH, slides);
        let wrote = script::wrote_slides();
        self.tool_result(home, chat, &call, &wrote, false).await?;
        self.run(home, chat, RunState::Thinking);
        self.say(home, chat, script::SLIDES_REPLY).await
    }

    /// A reply, a shell command, and a call that waits for approval.
    async fn look_at_notes(
        &self,
        home: HomeId,
        chat: ChatId,
    ) -> Result<Option<Outcome>, Stopped> {
        let (reasoning, reply) = (script::REASONING, script::FIRST_REPLY);
        self.assistant(home, chat, Some(reasoning), reply).await?;
        let input = script::shell("ls -la ~/notes");
        let call = self.tool_call(home, chat, "shell", &input, None).await?;
        self.run(home, chat, RunState::Tool);
        self.tool_result(home, chat, &call, script::LISTING, false)
            .await?;
        self.run(home, chat, RunState::Thinking);
        self.assistant(home, chat, None, script::SECOND_REPLY)
            .await?;
        let (input, gate) = (script::summary_call(), Some(Gate::Approval));
        self.tool_call(home, chat, "write_file", &input, gate)
            .await?;
        Ok(None)
    }

    /// Answers an `approve`, then goes on with the turn: runs the call or
    /// doesn't, replies, and ends the turn.
    async fn approve(
        &self,
        home: HomeId,
        re: RecordRef,
        chat: ChatId,
        call: NodeId,
        allow: bool,
        sig: Option<ed25519::Signature>,
    ) {
        let waiting = self.with_model(home, |model| {
            let head = model.chat(&chat).and_then(|chat| chat.head);
            let node = model.node(&call).map(|entry| &entry.node.payload);
            match (head == Some(call), node) {
                (
                    true,
                    Some(Payload::ToolCall {
                        call, name, input, ..
                    }),
                ) => Some((call.clone(), name.clone(), input.clone())),
                _ => None,
            }
        });
        let Some((provider_call, name, input)) = waiting else {
            let message = "This call no longer waits for an answer".to_owned();
            let outcome = Outcome::Failed { message };
            return self.write(
                home,
                Body::Ack {
                    re,
                    outcome,
                    cut: false,
                },
            );
        };
        let approval = Payload::Approval { call, allow, sig };
        self.node(
            home,
            chat,
            NodeId::from_rng(&mut SysRng::new()),
            approval,
            Some(re),
        );

        let denied = "The user denied this call.";
        let unconnected =
            "Nothing was connected. Allow alone does not connect a service.";
        let connected;
        let (output, is_error, reply) = match (name.as_str(), allow) {
            (shares::TOOL, true) => {
                self.share_approved(home, chat, call, &input);
                (shares::SHARED, false, "I shared the copy.")
            }
            (shares::TOOL, false) => (denied, true, "I didn't share the file."),
            (OFFER_CONNECTION, true) =>
                (script::ALREADY_CONNECTED, false, script::CONNECTED_REPLY),
            (OFFER_CONNECTION, false) =>
                ("The user said not now.", true, script::NOT_NOW_REPLY),
            (OFFER_CONNECTOR, true) => {
                connected = self.with_model(home, |model| {
                    let offer = &model.node(&call)?.node;
                    let connector = model
                        .connectors()
                        .filter(|c| {
                            c.home == home
                                && c.state == ConnectorState::Connected
                                && script::connector_fits_offer(
                                    model, offer, &input, c,
                                )
                        })
                        .max_by_key(|c| model.connector_connected_at(&c.id))?;
                    Some(
                        json!({
                            "connected": connector.name,
                            "tools": connector.tools.len(),
                        })
                        .to_string(),
                    )
                });
                match connected.as_deref() {
                    Some(output) => (output, false, script::CONNECTED_REPLY),
                    None => (unconnected, true, script::NOT_NOW_REPLY),
                }
            }
            (
                script::CREATE_EVENT
                | script::UPDATE_EVENT
                | script::DELETE_EVENT,
                allow,
            ) => {
                let call = script::EventCall::of(&name, &input);
                match allow {
                    true => (call.output, false, call.done),
                    false => (denied, true, call.kept),
                }
            }
            (script::CALL_CONNECTOR_TOOL, true) => {
                let (output, reply) = script::connector_result(&input);
                (output, false, reply)
            }
            ("browser_click", true) =>
                (script::ORDER_PLACED, false, script::ORDER_PLACED_REPLY),
            ("browser_click", false) =>
                (denied, true, script::ORDER_KEPT_REPLY),
            (_, true) => (script::WROTE, false, script::SAVED_REPLY),
            (_, false) => (denied, true, script::DENIED_REPLY),
        };
        self.run(home, chat, RunState::Tool);
        let replied = async {
            self.tool_result(home, chat, &provider_call, output, is_error)
                .await?;
            self.run(home, chat, RunState::Thinking);
            self.assistant(home, chat, None, reply).await
        };
        let outcome = match replied.await {
            Ok(()) => Outcome::Done,
            Err(Stopped) => Outcome::Stopped,
        };
        self.end_turn(home, chat, outcome);
    }

    /// Ends the call `chat` waits at, if any, as not approved, as a home
    /// does for a `send` that moves past it: whether one waited.
    async fn move_past(&self, home: HomeId, chat: ChatId) -> bool {
        let waiting = self.with_model(home, |model| {
            match &model.awaited(&chat)?.payload {
                Payload::ToolCall { call, .. } => Some(call.clone()),
                _ => None,
            }
        });
        let Some(call) = waiting else {
            return false;
        };
        let output = script::NOT_APPROVED;
        let _ = self.tool_result(home, chat, &call, output, true).await;
        true
    }

    fn user_node(
        &self,
        home: HomeId,
        chat: ChatId,
        re: RecordRef,
        text: &str,
        attachments: Vec<BlobRef>,
        tz: Option<String>,
    ) {
        let payload = Payload::User {
            text: text.to_owned(),
            attachments,
            author: re.writer,
            from: Some(re),
            tz,
        };
        self.node(
            home,
            chat,
            NodeId::from_rng(&mut SysRng::new()),
            payload,
            None,
        );
    }

    /// Streams and writes an assistant message, as far as it got.
    async fn assistant(
        &self,
        home: HomeId,
        chat: ChatId,
        reasoning: Option<&str>,
        text: &str,
    ) -> Result<(), Stopped> {
        let usage = Usage {
            input_tokens: 2_000,
            output_tokens: 200,
            cached_tokens: 1_800,
        };
        self.assistant_using(home, chat, reasoning, text, usage)
            .await
    }

    /// Likewise, as a response that used `usage`, which it keeps unless it
    /// is stopped, as a home keeps none of a stopped response.
    async fn assistant_using(
        &self,
        home: HomeId,
        chat: ChatId,
        reasoning: Option<&str>,
        text: &str,
        usage: Usage,
    ) -> Result<(), Stopped> {
        let id = NodeId::from_rng(&mut SysRng::new());
        let (reasoning, mut ended) = match reasoning {
            Some(reasoning) => {
                let field = DeltaField::Reasoning;
                let (reasoning, ended) =
                    self.stream(home, chat, id, field, reasoning).await;
                (Some(reasoning), ended)
            }
            None => (None, Ok(())),
        };
        let mut streamed = String::new();
        if ended.is_ok() {
            let field = DeltaField::Text;
            (streamed, ended) = self.stream(home, chat, id, field, text).await;
        }
        let payload = Payload::Assistant {
            text: streamed,
            reasoning,
            model: ModelId::from(script::MODEL),
            usage: ended.is_ok().then_some(usage),
        };
        self.node(home, chat, id, payload, None);
        ended
    }

    /// Streams and writes a tool call; returns the provider's id for it. A
    /// call stopped while it is written isn't written.
    async fn tool_call(
        &self,
        home: HomeId,
        chat: ChatId,
        name: &str,
        input: &str,
        gate: Option<Gate>,
    ) -> Result<String, Stopped> {
        let id = NodeId::from_rng(&mut SysRng::new());
        let field = DeltaField::ToolInput;
        let (input, ended) = self.stream(home, chat, id, field, input).await;
        ended?;
        let call = format!("call_{}", &id.to_string()[..8]);
        let payload = Payload::ToolCall {
            call: call.clone(),
            name: name.to_owned(),
            input,
            gate,
            reason: None,
            preview: None,
        };
        self.node(home, chat, id, payload, None);
        Ok(call)
    }

    /// Streams and writes a call of `connector`'s tool `tool` with
    /// `arguments`, gated by `gate`, with the preview and the harness entry
    /// a home gives it: the call binds the connector and the tool as they
    /// are, and the tool may be allowed always.
    async fn connector_call(
        &self,
        home: HomeId,
        chat: ChatId,
        connector: &Connector,
        tool: &ConnectorTool,
        arguments: Value,
        gate: Option<Gate>,
    ) -> Result<String, Stopped> {
        let preview = script::connector_preview(connector, tool, &arguments);
        let input = json!({
            "connector": connector.name,
            "tool": tool.name,
            "arguments": arguments,
        });
        let id = NodeId::from_rng(&mut SysRng::new());
        let field = DeltaField::ToolInput;
        let input = input.to_string();
        let (input, ended) = self.stream(home, chat, id, field, &input).await;
        ended?;
        let call = format!("call_{}", &id.to_string()[..8]);
        let payload = Payload::ToolCall {
            call: call.clone(),
            name: script::CALL_CONNECTOR_TOOL.to_owned(),
            input,
            gate,
            reason: None,
            preview: Some(preview),
        };
        let allowed = AllowedTool {
            name: tool.name.clone(),
            hash: tool.hash,
        };
        let bound = json!({
            "connector": connector.id,
            "tool": allowed,
            "always_asks": false,
        });
        let harness = json!({ "bound": bound }).to_string();
        self.node_with(home, chat, id, payload, None, Some(harness));
        Ok(call)
    }

    /// Streams and writes a tool's result, as far as it got.
    async fn tool_result(
        &self,
        home: HomeId,
        chat: ChatId,
        call: &str,
        output: &str,
        is_error: bool,
    ) -> Result<(), Stopped> {
        self.tool_result_with(home, chat, call, output, Vec::new(), is_error)
            .await
    }

    /// Likewise, with `blobs` after its text, unless it was interrupted.
    async fn tool_result_with(
        &self,
        home: HomeId,
        chat: ChatId,
        call: &str,
        output: &str,
        blobs: Vec<BlobRef>,
        is_error: bool,
    ) -> Result<(), Stopped> {
        let id = NodeId::from_rng(&mut SysRng::new());
        let field = DeltaField::ToolOutput;
        let (mut text, ended) =
            self.stream(home, chat, id, field, output).await;
        if ended.is_err() {
            text.push_str("\n[Interrupted]");
        }
        let blobs = match ended {
            Ok(()) => blobs,
            Err(_) => Vec::new(),
        };
        let output = [Part::Text { text }]
            .into_iter()
            .chain(blobs.into_iter().map(|blob| Part::Blob { blob }))
            .collect();
        let payload = Payload::ToolResult {
            call: call.to_owned(),
            output,
            is_error: is_error || ended.is_err(),
        };
        self.node(home, chat, id, payload, None);
        ended
    }

    /// Streams `text` as `field` of `item`, a piece at a time: what it
    /// streamed, and whether `stop` stopped it.
    async fn stream(
        &self,
        home: HomeId,
        chat: ChatId,
        item: NodeId,
        field: DeltaField,
        text: &str,
    ) -> (String, Result<(), Stopped>) {
        let len = match field {
            DeltaField::ToolInput | DeltaField::ToolOutput => 12,
            // Slow enough to read along, however long.
            DeltaField::Reasoning => 6,
            _ if text.len() > 2_000 => 24,
            _ => 6,
        };
        let mut streamed = String::new();
        for piece in helpers::pieces(text, len) {
            if self.stream_piece(home, chat, item, field, piece).is_err() {
                return (streamed, Err(Stopped));
            }
            streamed.push_str(piece);
            self.platform.sleep(Ctx::DELTA_INTERVAL).await;
        }
        (streamed, Ok(()))
    }

    /// Streams `piece` of `item`, unless `stop` stopped the chat's turn.
    fn stream_piece(
        &self,
        home: HomeId,
        chat: ChatId,
        item: NodeId,
        field: DeltaField,
        piece: &str,
    ) -> Result<(), Stopped> {
        let mut world = self.lock();
        let fake = world.home(home);
        if fake.stopping.contains(&chat) {
            return Err(Stopped);
        }
        let (_, fields) = fake
            .streamed
            .entry(item)
            .or_insert_with(|| (chat, Vec::new()));
        match fields.iter_mut().find(|(f, _)| *f == field) {
            Some((_, so_far)) => so_far.push_str(piece),
            None => fields.push((field, piece.to_owned())),
        }
        let text = piece.to_owned();
        let delta = ToClient::Delta {
            chat,
            item,
            field,
            text,
        };
        self.send(&mut world, home, delta);
        Ok(())
    }

    /// Writes a node at the chat's head, and tells the client it's done.
    fn node(
        &self,
        home: HomeId,
        chat: ChatId,
        id: NodeId,
        payload: Payload,
        re: Option<RecordRef>,
    ) {
        self.node_with(home, chat, id, payload, re, None);
    }

    /// Likewise, with `harness` as its harness entry.
    fn node_with(
        &self,
        home: HomeId,
        chat: ChatId,
        id: NodeId,
        payload: Payload,
        re: Option<RecordRef>,
        harness: Option<String>,
    ) {
        let mut world = self.lock();
        let parent = world.home(home).model.chat(&chat).and_then(|c| c.head);
        let node = Node {
            id,
            chat,
            parent,
            at: self.platform.now_ms(),
            re,
            payload,
            harness,
        };
        self.write_locked(&mut world, home.into(), Body::Node(node));
        world.home(home).streamed.remove(&id);
        self.send(&mut world, home, ToClient::Item { chat, node: id });
    }

    fn run(&self, home: HomeId, chat: ChatId, state: RunState) {
        let mut world = self.lock();
        world.home(home).runs.insert(chat, state);
        let run = Run {
            chat,
            state,
            error: None,
        };
        self.send(&mut world, home, ToClient::Run(run));
    }
}

// --- Plumbing --- //

impl Ctx {
    fn lock(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn kept(&self) -> MutexGuard<'_, files::Kept> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes the client's session, if the client is still there.
    fn update(&self, change: impl FnOnce(&mut Session)) {
        self.update_state(|state| change(&mut state.session));
    }

    fn update_state(&self, change: impl FnOnce(&mut State)) {
        if let Some(client) = self.client.upgrade() {
            client.update(change);
        }
    }

    fn read_state<R: Default>(&self, read: impl FnOnce(&State) -> R) -> R {
        self.client
            .upgrade()
            .map(|client| client.read(read))
            .unwrap_or_default()
    }

    fn with_model<R>(&self, home: HomeId, read: impl FnOnce(&Model) -> R) -> R {
        read(&self.lock().home(home).model)
    }

    /// The level of the chats `home` records ([`FakeHome::level`]).
    fn level(&self, home: HomeId) -> PrivacyLevel {
        self.lock().home(home).level()
    }

    /// Writes `body` as `home`.
    fn write(&self, home: HomeId, body: Body) {
        let mut world = self.lock();
        self.write_locked(&mut world, home.into(), body);
    }

    fn write_locked(&self, world: &mut World, writer: WriterId, body: Body) {
        self.write_all_locked(world, writer, vec![body]);
    }

    /// Writes `bodies` as `writer` in one append, which the client reads in
    /// one change.
    fn write_all_locked(
        &self,
        world: &mut World,
        writer: WriterId,
        bodies: Vec<Body>,
    ) {
        let from = world.log.len();
        for body in bodies {
            let n = world.counts.get(&writer).copied().unwrap_or(0);
            world.append(Record {
                v: Record::VERSION,
                epoch: world.epoch,
                writer,
                n,
                at: self.platform.now_ms(),
                body,
                device: None,
            });
        }
        self.read_at_once(from, world.log[from..].to_vec());
    }

    /// Appends `record` to the log, for the homes and the client.
    fn append(&self, world: &mut World, record: Record) {
        let from = world.log.len();
        if let Body::Privacy(Privacy::V1 {
            after,
            change: PrivacyChange::TeeOnly(false),
        }) = &record.body
            && let Some(writer) = world.privacy_racer.take()
        {
            world.write(
                writer,
                self.platform.now_ms(),
                Body::Privacy(Privacy::V1 {
                    after: *after,
                    change: PrivacyChange::TeeOnly(true),
                }),
            );
        }
        world.append(record);
        self.read_at_once(from, world.log[from..].to_vec());
    }

    /// Has the client read `records`, the log's from index `from` on, in one
    /// change, as a device does a stretch of the log it syncs at once.
    fn read_at_once(&self, from: usize, records: Vec<SignedRecord>) {
        if let Some(client) = self.client.upgrade() {
            client.update_account(|account| {
                for (seq, signed) in (from as u64 + 1..).zip(records) {
                    let _ = account.state.apply(seq, Some(signed), None, true);
                }
                account.state.refresh_after_sync();
            });
        }
    }

    /// Sends `message` on `home`'s session, if this device has one: a delta
    /// only while it watches the chat.
    fn send(&self, world: &mut World, home: HomeId, message: ToClient) {
        let fake = world.home(home);
        let watched = match &message {
            ToClient::Delta { chat, .. } => fake.watching == Some(*chat),
            _ => true,
        };
        if fake.session && watched {
            self.deliver(home, message);
        }
    }

    /// Gives the client `message` from `home`'s session.
    fn deliver(&self, home: HomeId, message: ToClient) {
        let idle = matches!(
            &message,
            ToClient::Run(run) if run.state == RunState::Idle
        );
        let now = self.platform.now_ms();
        if let Some(client) = self.client.upgrade() {
            let effects = client.update_account(|account| {
                account.state.on_message(home, message, now)
            });
            client.run(effects.unwrap_or_default());
        }
        // What was streamed for the run goes once its time is up, unless
        // the log had it.
        if idle {
            let ctx = self.clone();
            self.platform.spawn(Box::pin(async move {
                let grace = Duration::from_millis(AccountState::LIVE_GRACE_MS);
                ctx.platform.sleep(grace).await;
                let now = ctx.platform.now_ms();
                if let Some(client) = ctx.client.upgrade() {
                    client.update_account(|account| {
                        account.state.prune_live(now)
                    });
                }
            }));
        }
    }

    /// Waits out count `count` of the quiet of `chat`'s run, as the remote
    /// backend does.
    async fn model_quiet(&self, chat: ChatId, count: u64) {
        let mut wait = Duration::from_millis(AccountState::MODEL_QUIET_MS);
        loop {
            self.platform.sleep(wait).await;
            let now = self.platform.now_ms();
            let Some(client) = self.client.upgrade() else {
                return;
            };
            let left = client.update_account(|account| {
                account.state.quiet_left(chat, count, now)
            });
            let Some(Some(left)) = left else {
                return;
            };
            wait = left;
        }
    }
}

impl World {
    /// What a turn costs, in USD micro-dollars.
    const TURN_MICRO: i64 = 31_250;
    /// The free tier's day, in USD micro-dollars: 100 credits.
    const DAILY_MICRO: i64 = 100_000;
    /// How long after the months paid for end a plan's chain breaks.
    const BREAK_SECS: u64 = 45 * 24 * 60 * 60;
    /// How long after the months paid for end a plan that is due spends.
    const GRACE_SECS: u64 = 24 * 60 * 60;
    /// How long after a failed try at what the plan owes it is tried again.
    const RETRY_SECS: u64 = 8 * 60 * 60;
    /// The most wallets an account may have.
    const MAX_WALLETS: usize = 10;
    /// When a dev server's plans end, which is never: 9999-12-31, UTC.
    const DEV_PAID_THROUGH: u64 = 253_402_214_400;
    /// The plan's name, as the server's.
    const PLAN_NAME: &str = "lexe.bot";
    /// A month of the plan, about.
    const MONTH_SECS: u64 = 30 * 24 * 60 * 60;
    /// A week of the allowance.
    const WEEK_SECS: u64 = 7 * 24 * 60 * 60;
    /// A cent in sats, at $100,000 a bitcoin.
    const SATS_PER_CENT: u64 = 10;
    /// The name this device goes by.
    const DEVICE_NAME: &str = "This device";
    /// The account's recovery code, and the one that replaces it, the same
    /// each time.
    const RECOVERY_CODES: [[u8; 16]; 2] = [[0xc0; 16], [0xc1; 16]];

    /// An account with no homes, the same each time, so that a screen of it
    /// is too, made at `now` in unix milliseconds. Its plan never ends, as a
    /// dev server's.
    fn new(email: Option<String>, now: u64) -> Self {
        let seed = [0x5e; 32];
        Self {
            log: Vec::new(),
            epoch: 0,
            counts: BTreeMap::new(),
            homes: BTreeMap::new(),
            snapshots: BTreeMap::new(),
            uploads: Vec::new(),
            connecting: false,
            device: Device::with_writer(WriterId::from_array([0xd0; 16])),
            pays: Pays::Here,
            bots: false,
            shows_connectors: false,
            seed,
            account_key: Keys::from_seed_bytes(seed).account,
            account: AccountNumber::new(2_345_678_900).expect("10 digits"),
            email,
            email_refused: false,
            code: None,
            new_email: None,
            balance_micro: 10_000_000,
            free: None,
            history: Vec::new(),
            plan: Some(PlanStatus {
                name: Self::PLAN_NAME.to_owned(),
                paid_until: Self::DEV_PAID_THROUGH,
                renews: false,
                renews_by: None,
                state: PlanState::Active,
                method: PayMethod::Dev,
                card_saved: false,
                allowance: Some(Allowance {
                    micro: OFFER.allowance_micro,
                    used_micro: 0,
                    resets_at: now / 1000 + Self::WEEK_SECS,
                }),
                comeback: None,
                breaks_at: None,
                due: None,
                apple: None,
            }),
            methods: PayMethods::default(),
            wallet_ids: 0,
            failure: None,
            wallet_end: None,
            offer: OFFER.clone(),
            failed_pages: BTreeSet::new(),
            payments: 0,
            ids: 0,
            reset_lost: false,
            used_links: BTreeSet::new(),
            blobs: BTreeMap::new(),
            apple_applied: BTreeSet::new(),
            feedback_sent: 0,
            privacy_racer: None,
        }
    }

    /// The fake account, with two homes, their memories and three chats, as
    /// of `now`.
    fn seed(now: u64) -> Self {
        let mut world = Self::seed_chats(now);
        let cloud = world.homes.values().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.expect("Seeded").id;
        let day = 24 * 60 * 60 * 1000;
        let [first, last] = [20, 12].map(|days| now - days * day);
        let mut notes = script::CLOUD_MEMORY.lines();
        let mut note = |at| {
            let text = notes.next().expect("Two lines");
            world.add_note(cloud, at, text)
        };
        note(first);
        let entry = note(last);
        // The trip came up again in the chat that plans it.
        let op = EntryOp::Bump { entry };
        let bump = Body::MemoryEntry { home: cloud, op };
        world.write(cloud.into(), now - 2 * day, bump);
        world
    }

    /// The fake account as [`World::seed`] has it but for "Cloud"'s memory,
    /// which nobody wrote.
    fn seed_chats(now: u64) -> Self {
        let Seeded {
            mut world,
            other,
            cloud,
            laptop,
        } = Self::seed_homes(now);
        let device = world.device.writer;
        let hour = 60 * 60 * 1000;

        // A trip plan, in markdown, after a search for each thing to know.
        let mut at = now - 50 * hour;
        let mut seed = Seeder::new(&mut world, cloud, at);
        seed.new_chat(
            other,
            "Plan three days in Lisbon in March. I like \
                              food and walking.",
            "Three days in Lisbon",
        );
        for (query, title, url) in script::LISBON_SEARCHES {
            let input = json!({ "query": query }).to_string();
            let search = seed.tool_call("web_search", &input, None, None);
            seed.tool_result(&search, &script::found(title, url), false);
        }
        seed.assistant(Some(script::LISBON_REASONING), script::LISBON);
        seed.ack(Outcome::Done);

        // Tidying files: tool calls.
        at = now - 26 * hour;
        let mut seed = Seeder::new(&mut world, cloud, at);
        seed.new_chat(
            other,
            "Can you tidy my Downloads folder? Sort things \
                              by type.",
            "Tidy Downloads",
        );
        seed.assistant(
            Some(script::TIDY_REASONING),
            "Let me see what's there first.",
        );
        let ls = seed.tool_call(
            "shell",
            &script::shell("ls ~/Downloads"),
            None,
            None,
        );
        seed.tool_result(&ls, script::DOWNLOADS, false);
        seed.assistant(None, script::TIDY_PLAN);
        let mv = seed.tool_call("shell", &script::tidy_call(), None, None);
        seed.tool_result(&mv, "", false);
        seed.assistant(None, script::TIDY_DONE);
        seed.ack(Outcome::Done);

        // A report from this device: an edit, a sent email, and a failure.
        at = now - 3 * hour;
        let mut seed = Seeder::new(&mut world, laptop, at);
        seed.new_chat(
            device,
            "Draft the weekly report from notes.md",
            "Weekly report",
        );
        seed.assistant(None, "Here's a first draft of");
        seed.ack(Outcome::Failed {
            message: "The model's provider didn't answer in time.".to_owned(),
        });
        let first = seed.user;
        seed.edit(
            device,
            first,
            "Draft the weekly report from notes.md, \
                                  as bullet points, and email it to the team",
        );
        seed.assistant(Some(script::REPORT_REASONING), script::REPORT);
        let email = seed.tool_call(
            "send_mail",
            &script::email_call(),
            Some(Gate::Approval),
            None,
        );
        seed.approve(device, true);
        seed.node(Payload::Effect {
            what: "Sent an email to team@example.com".to_owned(),
            detail: json!({
                "to": "team@example.com",
                "subject": "Weekly report",
            }),
        });
        seed.tool_result(&email, "Sent.", false);
        seed.assistant(None, "Sent to **team@example.com**.");
        seed.ack(Outcome::Done);
        seed.send(device, "Post it to #team on Slack too");
        seed.assistant(None, "Posting to Slack…");
        seed.ack(Outcome::Failed {
            message: "Slack isn't connected on this computer.".to_owned(),
        });

        let day = 24 * hour;
        for (days, text) in script::LAPTOP_NOTES {
            world.add_note(laptop, now - days * day, text);
        }
        world
    }

    /// The fake account as [`World::seed`] has it before its chats: its
    /// plan, its credit, another device, and two homes, as of `now`.
    fn seed_homes(now: u64) -> Seeded {
        let mut world = Self::new(Some(EMAIL.to_owned()), now);
        world.balance_micro = 12_345_678;
        world.history = Self::history(now / 1000);
        // Paid by a Visa, which renews it, with 40% of the week's allowance
        // used.
        world.save_card();
        let plan = world.plan.as_mut().expect("Every account's");
        plan.paid_until = now / 1000 + 20 * 24 * 60 * 60;
        plan.renews = true;
        plan.method = PayMethod::Card;
        let allowance = plan.allowance.as_mut().expect("Active");
        allowance.used_micro = allowance.micro * 2 / 5;
        world.account = AccountNumber::new(1_234_567_894).expect("10 digits");
        let other = world.next_id::<WriterId>();
        let cloud = world.next_id::<HomeId>();
        let laptop = world.next_id::<HomeId>();
        let hour = 60 * 60 * 1000;

        let at = now - 50 * hour;
        world.add_home(cloud, HomeKind::Cloud, "Cloud", at);
        world.add_home(laptop, HomeKind::Machine, "Work laptop", at);
        world.write(
            other,
            at,
            Body::Settings(Settings {
                model: None,
                model_fixed: false,
                effort: None,
                effort_fixed: false,
                mode: Mode::default().into(),
                send: Default::default(),
                unattended: true,
                wallet_budget: None,
                memory: true,
                rest: Map::new(),
            }),
        );
        Seeded {
            world,
            other,
            cloud,
            laptop,
        }
    }

    fn add_home(&mut self, home: HomeId, kind: HomeKind, name: &str, at: u64) {
        let pk = self.new_home(home, kind);
        if kind == HomeKind::Cloud {
            self.home(home).files.seed_trash(at / 1000);
        }
        let device = self.device.writer;
        self.write(
            device,
            at,
            Body::Home(Home {
                home,
                home_kind: kind.into(),
                name: name.to_owned(),
                pk,
                retired: false,
                rest: Map::new(),
            }),
        );
    }

    /// Starts home `home`, which no `home` record names yet; returns its
    /// key.
    fn new_home(&mut self, home: HomeId, kind: HomeKind) -> ed25519::PublicKey {
        let account_pk = self.account_key.public_key();
        let mut fake = FakeHome::new(home, kind, account_pk, self.epoch);
        // The home reads the log from the start, as `lexebot` does.
        for (i, record) in self.log.iter().enumerate() {
            let _ = fake.model.apply(i as u64 + 1, record.clone());
        }
        let pk = *fake.key.public_key();
        self.homes.insert(home, fake);
        pk
    }

    /// Signs `record` with its writer's key and appends it to the log;
    /// returns its sequence number.
    fn append(&mut self, record: Record) -> u64 {
        let count = self.counts.entry(record.writer).or_default();
        *count = (*count).max(record.n + 1);
        let signed = match record.writer == self.device.writer {
            true => SignedRecord::sign_from_device(
                &self.account_key,
                &self.device.key_pair(),
                record,
            ),
            false => SignedRecord::sign(self.key_of(record.writer), record),
        };
        self.log.push(signed.clone());
        let seq = self.log.len() as u64;
        for home in self.homes.values_mut() {
            // A rejected record changes nothing; lexebot would log it.
            let _ = home.model.apply(seq, signed.clone());
        }
        seq
    }

    /// The key `writer` signs with: a home's own, and otherwise the account
    /// key, as a device's.
    fn key_of(&self, writer: WriterId) -> &ed25519::KeyPair {
        match self.homes.get(&HomeId::from_array(writer.to_array())) {
            Some(home) => home.key.key_pair(),
            None => &self.account_key,
        }
    }

    /// Writes `body` as `writer`, at `at`; returns its name.
    /// The next id that seeding makes: the same each run, so that the homes
    /// and chats a screen shows keep their ids and order.
    fn next_id<T: ByteArray<16>>(&mut self) -> T {
        self.ids += 1;
        let mut id = [0xfa; 16];
        id[14..].copy_from_slice(&self.ids.to_be_bytes());
        T::from_array(id)
    }

    /// Deletes the cloud home's computer at unix second `at`, and makes it
    /// a new one since if `replaced`.
    fn delete_computer(&mut self, at: u64, replaced: bool) {
        let cloud = self.homes.values_mut().find(|h| h.kind == HomeKind::Cloud);
        cloud.expect("Seeded").deleted = Some(DeletedDesktop { at, replaced });
    }

    /// Two routines on the cloud home that were to run once, an hour and two
    /// before `now`: one on, whose runs go ahead without asking, and one
    /// off.
    fn routine_missed(&mut self, now: u64) {
        let cloud = self.homes.values().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.expect("Seeded").id;
        let hour = 60 * 60 * 1000;
        let saved = now - 24 * hour;
        let routines = [("Water the plants", 1, true), ("Call Mom", 2, false)];
        for (prompt, hours, on) in routines {
            let routine = Routine {
                id: self.next_id(),
                home: cloud,
                schedule: Schedule::At {
                    at: now - hours * hour,
                }
                .into(),
                prompt: prompt.to_owned(),
                name: None,
                chat: None,
                own_chat: None,
                enabled: on,
                auto: on,
                deleted: false,
                rest: Map::new(),
            };
            self.write(
                cloud.into(),
                saved,
                Body::Routine { routine, re: None },
            );
        }
    }

    /// Approvals on `ask`, and a routine on the cloud home whose run, an
    /// hour before `now`, stopped at its first action for an approval
    /// nobody gave.
    fn routine_waits(&mut self, now: u64) {
        let cloud = self.homes.values().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.expect("Seeded").id;
        let at = now - 60 * 60 * 1000;
        self.write_modes(at, Mode::Ask, SendMode::Ask);
        let routine = Routine {
            id: self.next_id(),
            home: cloud,
            schedule: Schedule::At { at }.into(),
            prompt: "What's the date today?".to_owned(),
            name: None,
            chat: None,
            own_chat: None,
            enabled: true,
            auto: false,
            deleted: false,
            rest: Map::new(),
        };
        let mut seed = Seeder::new(self, cloud, at);
        seed.routine_run(routine, at, "Today's date");
        let date = script::shell("date");
        seed.tool_call("shell", &date, Some(Gate::Approval), None);
    }

    /// Runs a routine on the cloud home an hour before `now`, in unix
    /// milliseconds, which replies in a new chat, after this device's user
    /// saw a seeded chat: the account's first read, after which a reply
    /// can be unread.
    fn routine_replied(&mut self, now: u64) {
        let cloud = self.homes.values().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.expect("Seeded").id;
        let at = now - 60 * 60 * 1000;
        let model = &self.homes.values().next().expect("Seeded").model;
        let chat = model.chats().next().expect("Seeded").id;
        let seen = self.log.len() as u64;
        self.write(self.device.writer, at, Body::Read { chat, seen });
        let routine = Routine {
            id: self.next_id(),
            home: cloud,
            schedule: Schedule::At { at }.into(),
            prompt: "Send me a short note to start the day.".to_owned(),
            name: None,
            chat: None,
            own_chat: None,
            enabled: true,
            auto: false,
            deleted: false,
            rest: Map::new(),
        };
        let mut seed = Seeder::new(self, cloud, at);
        seed.routine_run(routine, at, "Morning note");
        seed.assistant(None, script::MORNING_NOTE);
        seed.ack(Outcome::Done);
    }

    /// Two bots on the cloud home, the older pinned, each the chat of a
    /// routine whose run began there a few hours before `now`, in unix
    /// milliseconds, as the home's sweep then left them. The pinned bot's
    /// run replied, and the other's waits for the person to approve a call.
    /// Beside them, a routine that repeats in no bot, as a home without bots
    /// keeps it, and a reminder yet to run.
    fn bots(&mut self, now: u64) {
        self.bots = true;
        let cloud = self.homes.values().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.expect("Seeded").id;
        let hour = 60 * 60 * 1000;
        let routine =
            |id, name: &str, schedule: Schedule, prompt: &str| Routine {
                id,
                home: cloud,
                schedule: schedule.into(),
                prompt: prompt.to_owned(),
                name: Some(name.to_owned()),
                chat: None,
                own_chat: None,
                enabled: true,
                auto: false,
                deleted: false,
                rest: Map::new(),
            };
        let cron = |expr: &str| Schedule::Cron {
            expr: expr.to_owned(),
            tz: "Europe/Lisbon".to_owned(),
        };

        let bots = [
            (
                routine(
                    self.next_id(),
                    "Shopper",
                    cron("0 8 * * *"),
                    "Check the price of a return flight to Lisbon in March.",
                ),
                Some(
                    "Return flights to Lisbon in March start at 182 euros, \
                     14 less than yesterday.",
                ),
                GhostView {
                    color: GhostColor::Lime,
                    shape: GhostShape::Round,
                },
                3,
                true,
            ),
            (
                routine(
                    self.next_id(),
                    "Morning brief",
                    cron("30 7 * * 1-5"),
                    "Tell me what's on my calendar today.",
                ),
                None,
                GhostView {
                    color: GhostColor::Orchid,
                    shape: GhostShape::Waves,
                },
                2,
                false,
            ),
        ];
        for (routine, reply, ghost, hours, pin) in bots {
            let at = now - hours * hour;
            let name = routine.name.clone().expect("Named");
            let mut seed = Seeder::new(self, cloud, at);
            let chat = seed.chat;
            seed.routine_run(routine.clone(), at, &name);
            match reply {
                Some(reply) => {
                    seed.assistant(None, reply);
                    seed.ack(Outcome::Done);
                }
                None => {
                    let agenda = script::shell("khal list today");
                    let gate = Some(Gate::Approval);
                    seed.tool_call("shell", &agenda, gate, None);
                }
            }
            let ghost = Some(ghost.into());
            seed.write(cloud.into(), Body::Bot { chat, ghost, pin });
            let routine = Routine {
                chat: Some(chat),
                ..routine
            };
            seed.write(cloud.into(), Body::Routine { routine, re: None });
        }

        let weekly = routine(
            self.next_id(),
            "Weekly review",
            cron("0 18 * * 0"),
            "Sum up what I did this week.",
        );
        let reminder = routine(
            self.next_id(),
            "Plants",
            Schedule::At { at: now + 5 * hour },
            "Remind me to water the plants.",
        );
        for routine in [weekly, reminder] {
            let body = Body::Routine { routine, re: None };
            self.write(cloud.into(), now - hour, body);
        }
    }

    /// Turns the plan's switch `renews` off, or on, as the server does at
    /// `now`, in unix seconds. On needs an active plan whose pick can pay.
    fn set_renewal(&mut self, renews: bool, now: u64) -> Result<(), ErrorView> {
        if !renews {
            self.switch_off(now);
            return Ok(());
        }
        if self.apple_renews() {
            return Err(Self::apple_renews_refusal());
        }
        let plan = self.plan.as_ref();
        let active = plan.is_some_and(|plan| plan.state == PlanState::Active);
        let pick = self.methods.plan.as_ref();
        if !(active && pick.is_some_and(|pick| self.pick_pays(pick))) {
            return Err(Self::nothing_to_resume());
        }
        self.plan.as_mut().expect("Active").renews = true;
        Ok(())
    }

    /// Turns the plan's switch off, as the server does at `now`, in unix
    /// seconds: its failure goes, and a plan whose months ended, due, ends
    /// at once.
    fn switch_off(&mut self, now: u64) {
        self.failure = None;
        let Some(plan) = self.plan.as_mut() else {
            return;
        };
        plan.renews = false;
        if plan.state == PlanState::Active && plan.paid_until <= now {
            plan.state = PlanState::Lapsed;
            plan.allowance = None;
        }
    }

    /// The server's refusal to resume a plan that nothing can renew.
    fn nothing_to_resume() -> ErrorView {
        let message =
            "Nothing can renew this plan, so check out to pay or save a card";
        ErrorView::new(ErrorKind::NothingToResume, message)
    }

    /// Picks what pays for the plan, as the server does at `now`, in unix
    /// seconds: only while its months last, and only a method that can
    /// pay.
    fn set_plan_method(
        &mut self,
        pick: MethodPick,
        now: u64,
    ) -> Result<(), ErrorView> {
        if self.apple_renews() {
            return Err(Self::apple_renews_refusal());
        }
        let refused = |message: &str| ErrorView::new(ErrorKind::Other, message);
        let paid_for = self.plan.as_ref().is_some_and(|plan| {
            plan.state == PlanState::Active && plan.paid_until > now
        });
        if !paid_for {
            return Err(refused(
                "The plan's method changes only while its months last; a \
                 checkout pays what is due",
            ));
        }
        match (pick.method, pick.wallet.and_then(|id| self.wallet(id))) {
            (PayMethod::Card, _) if self.methods.card.is_none() =>
                return Err(refused("Save a card first")),
            (PayMethod::Card, _) => (),
            (PayMethod::Wallet, None) => return Err(Self::no_wallet()),
            (PayMethod::Wallet, Some(wallet)) if !Self::pays(wallet) => {
                let name = &wallet.name;
                return Err(refused(&format!("{name} can't pay now")));
            }
            (PayMethod::Wallet, Some(_)) => (),
            (method, _) => {
                let method = serde_json::to_value(method).unwrap_or_default();
                let method = method.as_str().unwrap_or("that").to_owned();
                return Err(refused(&format!(
                    "The plan can't be paid by {method}"
                )));
            }
        }
        self.pick_for_plan(pick);
        Ok(())
    }

    /// Makes `pick` what pays for the plan. The switch goes on where nothing
    /// paid for the plan before: none was picked, or its last month was free.
    fn pick_for_plan(&mut self, pick: MethodPick) {
        let before = self.methods.plan.replace(pick);
        if let Some(plan) = self.plan.as_mut()
            && (before.is_none() || plan.method == PayMethod::Comp)
        {
            plan.renews = true;
        }
    }

    /// Whether `pick` can pay: a card saved, or a wallet connected that can.
    fn pick_pays(&self, pick: &MethodPick) -> bool {
        match (pick.method, pick.wallet) {
            (PayMethod::Card, _) => self.methods.card.is_some(),
            (PayMethod::Wallet, Some(id)) =>
                self.wallet(id).is_some_and(Self::pays),
            _ => false,
        }
    }

    /// Whether `wallet`, as stored, can pay.
    fn pays(wallet: &WalletStatus) -> bool {
        matches!(
            wallet.standing,
            WalletStanding::Ready | WalletStanding::Retrying { .. }
        )
    }

    /// The connected wallet whose id is `id`, if any.
    fn wallet(&self, id: i64) -> Option<&WalletStatus> {
        self.methods.wallets.iter().find(|wallet| wallet.id == id)
    }

    /// The wallet that a request naming none means, as the server has it:
    /// the plan's pick if a wallet, else the top-ups', else the oldest.
    fn default_wallet(&self) -> Option<&WalletStatus> {
        let picks = [self.methods.plan, self.methods.topup].into_iter();
        match picks.flatten().find_map(|pick| pick.wallet) {
            Some(id) => self.wallet(id),
            None => self.methods.wallets.first(),
        }
    }

    /// The server's 404 for a wallet that isn't the account's.
    fn no_wallet() -> ErrorView {
        ErrorView::new(ErrorKind::Other, "No such wallet")
    }

    /// Saves a Visa ending in 4242, as a Checkout does, unless a card is
    /// saved: picked for both if it is the account's first method.
    fn save_card(&mut self) {
        if self.methods.card.is_some() {
            return;
        }
        self.methods.card = Some(CardStatus {
            brand: Some("visa".to_owned()),
            last4: Some("4242".to_owned()),
        });
        self.pick_first(MethodPick {
            method: PayMethod::Card,
            wallet: None,
        });
    }

    /// Picks `pick`, a method just added, for both the plan and top-ups,
    /// if it is the account's only one.
    fn pick_first(&mut self, pick: MethodPick) {
        let card = usize::from(self.methods.card.is_some());
        if card + self.methods.wallets.len() == 1 {
            self.methods.plan = Some(pick);
            self.methods.topup = Some(pick);
        }
    }

    /// Refuses a wallet that a flow `replaces` past the most an account
    /// may have, unless it replaces one still there.
    fn can_connect(&self, replaces: Option<i64>) -> Result<(), ErrorView> {
        let replaced = replaces.and_then(|id| self.wallet(id));
        match replaced.is_none()
            && self.methods.wallets.len() >= Self::MAX_WALLETS
        {
            true => {
                let max = Self::MAX_WALLETS;
                let message = format!(
                    "An account connects {max} wallets at most. Disconnect \
                     one first."
                );
                Err(ErrorView::new(ErrorKind::Other, message))
            }
            false => Ok(()),
        }
    }

    /// Connects a wallet of `kind`, as its connection names it, `name`, at
    /// `now`, in unix seconds, as the server stores it: in the place of the
    /// one it `replaces` if that is still there, with its id and picks,
    /// else as a new one, picked for both if it is the account's first
    /// method. Its name is numbered clear of the others'. Returns its id.
    fn connect_wallet(
        &mut self,
        kind: WalletKind,
        name: &str,
        replaces: Option<i64>,
        now: u64,
    ) -> Result<i64, ErrorView> {
        self.can_connect(replaces)?;
        let replaced = replaces.filter(|id| self.wallet(*id).is_some());
        let taken = self
            .methods
            .wallets
            .iter()
            .filter(|wallet| Some(wallet.id) != replaced)
            .map(|wallet| wallet.name.as_str())
            .collect::<Vec<_>>();
        // As the server names a wallet
        let name = text::free_name(name, &taken);
        let id = replaced.unwrap_or_else(|| {
            self.wallet_ids += 1;
            self.wallet_ids
        });
        let wallet = WalletStatus {
            id,
            kind,
            name,
            connected_at: now,
            expires_at: None,
            standing: WalletStanding::Ready,
        };
        let wallets = &mut self.methods.wallets;
        match wallets.iter_mut().find(|wallet| wallet.id == id) {
            Some(replaced) => *replaced = wallet,
            None => {
                wallets.push(wallet);
                self.pick_first(MethodPick {
                    method: PayMethod::Wallet,
                    wallet: Some(id),
                });
            }
        }
        Ok(id)
    }

    /// Removes the wallet whose id is `id`, as the server does at `now`, in
    /// unix seconds: the picks that name it go, and the switch goes off if
    /// it paid for the plan.
    fn remove_wallet(&mut self, id: i64, now: u64) {
        self.methods.wallets.retain(|wallet| wallet.id != id);
        let named = Some(MethodPick {
            method: PayMethod::Wallet,
            wallet: Some(id),
        });
        if self.methods.topup == named {
            self.methods.topup = None;
        }
        if self.methods.plan == named {
            self.methods.plan = None;
            self.switch_off(now);
        }
    }

    /// Connects `name`, a wallet of `kind`, `ago` seconds before `now`, in
    /// unix milliseconds. Returns its id.
    fn wallet_connected(
        &mut self,
        kind: WalletKind,
        name: &str,
        now: u64,
        ago: u64,
    ) -> i64 {
        let at = now / 1000 - ago;
        self.connect_wallet(kind, name, None, at)
            .expect("Under the most")
    }

    /// Connects a Lexe wallet a month before `now`, in unix milliseconds,
    /// which paid the last month and renews the plan, with no card.
    fn wallet_renews(&mut self, now: u64) {
        let plan = self.plan.as_mut().expect("Every account's");
        plan.renews = true;
        plan.method = PayMethod::Wallet;
        self.methods = PayMethods::default();
        self.wallet_connected(WalletKind::Lexe, "Lexe", now, Self::MONTH_SECS);
    }

    /// The account of `scenario`, one of [`Scenario::Methods`] and those
    /// as it, at `now`, in unix milliseconds.
    fn methods_scenario(&mut self, scenario: Scenario, now_ms: u64) {
        let (now, day, hour) = (now_ms / 1000, 24 * 60 * 60, 60 * 60);
        // The Alby Hub, connected first, paid the last month and renews the
        // plan; the Coinos is picked for extra credits.
        self.methods = PayMethods::default();
        let nwc = WalletKind::Nwc;
        self.wallet_connected(nwc, "Alby Hub", now_ms, 60 * day);
        let coinos = self.wallet_connected(nwc, "Coinos", now_ms, 30 * day);
        self.save_card();
        self.methods.topup = Some(MethodPick {
            method: PayMethod::Wallet,
            wallet: Some(coinos),
        });
        self.methods.wallets[0].expires_at = Some(now + 90 * day);
        let plan = self.plan.as_mut().expect("Seeded");
        plan.method = PayMethod::Wallet;
        let too_little = "The wallet has too little to pay $25";
        let failure = PlanFailure {
            at: now - 3 * hour,
            method: PayMethod::Wallet,
            wallet: Some("Alby Hub".to_owned()),
            cents: OFFER.plan_cents,
            why: Some(too_little.to_owned()),
            next_attempt_at: Some(now + 2 * hour),
        };
        match scenario {
            Scenario::PlanExtraInUse => {
                let allowance = plan.allowance.as_mut().expect("Active");
                allowance.used_micro = allowance.micro;
                self.balance_micro = 8_765_000;
            }
            Scenario::PlanRenewalOff => {
                plan.renews = false;
                let coinos = &mut self.methods.wallets[1];
                coinos.expires_at = Some(now - 5 * day);
                coinos.standing = WalletStanding::Expired;
            }
            Scenario::PlanDue | Scenario::PlanRetryFails => {
                plan.paid_until = now - 3 * hour;
                self.failure = Some(failure);
            }
            Scenario::PlanDueCard => {
                plan.paid_until = now - 3 * hour;
                plan.method = PayMethod::Card;
                self.methods.plan = Some(MethodPick {
                    method: PayMethod::Card,
                    wallet: None,
                });
                self.failure = Some(PlanFailure {
                    method: PayMethod::Card,
                    wallet: None,
                    why: Some("Your card was declined.".to_owned()),
                    ..failure
                });
            }
            Scenario::PlanPaused => {
                plan.paid_until = now - 3 * day;
                plan.state = PlanState::Lapsed;
                plan.allowance = None;
                self.failure = Some(PlanFailure {
                    at: now - 5 * hour,
                    next_attempt_at: Some(now + 3 * hour),
                    ..failure
                });
            }
            Scenario::PlanEnded => {
                plan.paid_until = now - 10 * day;
                plan.renews = false;
                plan.state = PlanState::Lapsed;
                plan.allowance = None;
                let alby = &mut self.methods.wallets[0];
                alby.standing = WalletStanding::Revoked {
                    problem: "The connection was revoked in the wallet"
                        .to_owned(),
                };
            }
            _ => (),
        }
    }

    /// Removes the card, as Stripe's portal does, which the server then
    /// finds at `now`, in unix seconds: the picks that name it go, and the
    /// switch goes off if it paid for the plan.
    fn remove_card(&mut self, now: u64) {
        self.methods.card = None;
        let named = Some(MethodPick {
            method: PayMethod::Card,
            wallet: None,
        });
        if self.methods.topup == named {
            self.methods.topup = None;
        }
        if self.methods.plan == named {
            self.methods.plan = None;
            self.switch_off(now);
        }
    }

    /// The cloud home keeps `count` secrets from a day before `now`: one for
    /// requests, one for programs, one for pages, and the rest, from
    /// `key-04`, for programs.
    fn secrets_kept(&mut self, now: u64, count: usize) {
        let cloud = self.homes.values().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.expect("Seeded").id;
        let named = [
            (
                "weather-key".to_owned(),
                SecretUse::Request,
                vec!["api.weather.example"],
            ),
            ("deploy-key".to_owned(), SecretUse::Program, vec![]),
            (
                "shop-password".to_owned(),
                SecretUse::Page,
                vec!["accounts.shop.example"],
            ),
        ];
        let rest = (named.len() + 1..=count)
            .map(|n| (format!("key-{n:02}"), SecretUse::Program, vec![]));
        for (name, used, sites) in named.into_iter().take(count).chain(rest) {
            let secret = UserSecret {
                home: cloud,
                name,
                uses: vec![used],
                sites: sites.into_iter().map(str::to_owned).collect(),
            };
            self.write(
                cloud.into(),
                now - 24 * 60 * 60 * 1000,
                Body::Secret(secret),
            );
        }
    }

    /// The cloud home, awake, with its session open and its computer ready.
    fn wake_cloud(&mut self) -> HomeId {
        let cloud = self.homes.values_mut().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.expect("Seeded");
        cloud.awake = true;
        cloud.session = true;
        cloud.computer = ComputerState::Ready;
        cloud.id
    }

    /// Has the settings name `model` for chats, written on this device at
    /// `at` in unix milliseconds.
    fn choose_model(&mut self, model: &str, at: u64) {
        let latest = self.homes.values().find_map(|home| home.model.settings());
        let settings = Settings {
            model: Some(ModelId::from(model)),
            ..latest.expect("Seeded").clone()
        };
        self.write(self.device.writer, at, Body::Settings(settings));
    }

    /// Has the settings name `effort` for new chats, and stay at it if
    /// `fixed`, written on this device at `at` in unix milliseconds.
    fn choose_effort(&mut self, effort: &str, fixed: bool, at: u64) {
        let latest = self.homes.values().find_map(|home| home.model.settings());
        let settings = Settings {
            effort: Some(Effort::from(effort)),
            effort_fixed: fixed,
            ..latest.expect("Seeded").clone()
        };
        self.write(self.device.writer, at, Body::Settings(settings));
    }

    /// Adds a note of `text` to `home`'s memory as its agent, at `at` in unix
    /// milliseconds; returns the note's id.
    fn add_note(&mut self, home: HomeId, at: u64, text: &str) -> EntryId {
        let op = EntryOp::Add {
            text: text.to_owned(),
            of: None,
        };
        let body = Body::MemoryEntry { home, op };
        EntryId::of_add(self.write(home.into(), at, body))
    }

    /// The cloud home's memory in [`Scenario::MemoryUndated`], as of `now` in
    /// unix milliseconds.
    fn memory_undated(&mut self, now: u64) {
        let cloud = self.homes.values().find(|h| h.kind == HomeKind::Cloud);
        let memory = Memory {
            home: cloud.expect("Seeded").id,
            text: script::UNDATED_MEMORY.to_owned(),
            rest: Map::new(),
        };
        let at = now - 6 * 24 * 60 * 60 * 1000;
        self.write(self.device.writer, at, Body::Memory(memory));
    }

    /// The cloud home's memory in [`Scenario::MemoryFull`], as of `now` in
    /// unix milliseconds: a note every other day, the last two days ago.
    fn memory_full(&mut self, now: u64) {
        let cloud = self.homes.values().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.expect("Seeded").id;
        let day = 24 * 60 * 60 * 1000;
        let count = script::FULL_MEMORY.lines().count() as u64;
        for (i, text) in (0..).zip(script::FULL_MEMORY.lines()) {
            self.add_note(cloud, now - 2 * (count - i) * day, text);
        }
    }

    /// Has the settings turn memory off, written on this device at `at` in
    /// unix milliseconds.
    fn turn_memory_off(&mut self, at: u64) {
        let latest = self.homes.values().find_map(|home| home.model.settings());
        let settings = Settings {
            memory: false,
            ..latest.expect("Seeded").clone()
        };
        self.write(self.device.writer, at, Body::Settings(settings));
    }

    /// Pairs this device with "Work laptop", whose session then opens.
    fn pair_laptop(&mut self) -> &mut FakeHome {
        let laptop = self
            .homes
            .values_mut()
            .find(|h| h.kind == HomeKind::Machine);
        let laptop = laptop.expect("Seeded");
        laptop.session = true;
        laptop
    }

    fn privacy_model_choice(&mut self, now: u64) {
        let writer = self.device.writer;
        let laptop = self.pair_laptop();
        laptop.enforces_tee_only = true;
        laptop.selects_model = true;
        let home = laptop.id;
        let after = laptop.model.privacy().revision;
        self.write(
            writer,
            now,
            Body::Privacy(Privacy::V1 {
                after,
                change: PrivacyChange::TeeOnly(false),
            }),
        );

        let mut seed = Seeder::new(self, home, now);
        seed.write(
            home.into(),
            Body::Chat {
                chat: seed.chat,
                home,
                title: "A garden plan".to_owned(),
                model: Some(ModelId::from(script::MODEL)),
                effort: None,
                level: Some(PrivacyLevel::Tee),
                re: None,
            },
        );
        seed.send(writer, "What can I plant in a shaded garden?");
        seed.assistant(None, "Try ferns, hostas and hellebores.");
        seed.ack(Outcome::Done);
    }

    /// The user's account at `provider`, as the fake's homes connect it.
    fn address(provider: ConnectionProvider) -> &'static str {
        match provider {
            ConnectionProvider::Microsoft => "user@outlook.com",
            _ => EMAIL,
        }
    }

    /// Connects `grants` at `provider` to `home`, at `at` in unix
    /// milliseconds, as `state`.
    fn connect(
        &mut self,
        home: HomeId,
        at: u64,
        provider: ConnectionProvider,
        grants: Vec<Grant>,
        state: ConnectionState,
    ) {
        let connection = Connection {
            id: self.next_id(),
            home,
            provider,
            address: Self::address(provider).to_owned(),
            grants,
            state,
        };
        let body = Body::Connection {
            connection,
            re: None,
        };
        self.write(home.into(), at, body);
    }

    /// A chat on `home`, from a few minutes before `now`, where the user
    /// said `ask` and the agent `reply`, waiting at the agent's offer to
    /// connect the user's mail, called with `input`.
    fn offer_waits(
        &mut self,
        home: HomeId,
        now: u64,
        ask: &str,
        reply: &str,
        input: Value,
    ) {
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, ask, "Acme's invoice");
        seed.assistant(None, reply);
        let input = input.to_string();
        seed.tool_call(OFFER_CONNECTION, &input, Some(Gate::Approval), None);
    }

    /// A chat on `home`, from a few minutes before `now`, waiting at the
    /// agent's offer to connect the mail of the account its calendar is
    /// connected at.
    fn offer_adds(&mut self, home: HomeId, now: u64) {
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, script::OFFER_ASK, "Acme's invoice");
        seed.assistant(None, script::OFFER_ADDS_REPLY);
        let input = json!({
            "kind": Grant::Mail,
            "account": EMAIL,
            "why": script::OFFER_ADDS_WHY,
        });
        let input = input.to_string();
        seed.tool_call(OFFER_CONNECTION, &input, Some(Gate::Approval), None);
    }

    /// The services the fake's cloud home offers connectors to.
    fn listed() -> Vec<ListedConnector> {
        let listed =
            |key: &str, name: &str, run_by: &str, what: &str| ListedConnector {
                key: key.to_owned(),
                name: name.to_owned(),
                host: format!("mcp.{key}.com"),
                run_by: run_by.to_owned(),
                what: what.to_owned(),
                token_at: None,
            };
        let token_at = "In the web app: Settings > Account & Security > API \
                        Token";
        vec![
            listed("hey", "HEY", "37signals", "mail, calendar and to-dos"),
            ListedConnector {
                host: "api.fastmail.com".to_owned(),
                ..listed(
                    "fastmail",
                    "Fastmail",
                    "Fastmail",
                    "mail, calendar and contacts",
                )
            },
            ListedConnector {
                token_at: Some(token_at.to_owned()),
                ..listed("ticktick", "TickTick", "TickTick", "tasks")
            },
        ]
    }

    /// `home`'s connector `id` to `listed`, connected, with a tool that
    /// reads and those that ask: HEY's that sends, and its that adds a
    /// to-do, which may be allowed always.
    fn connector(
        id: ConnectorId,
        home: HomeId,
        listed: &ListedConnector,
    ) -> Connector {
        let tools = match listed.key.as_str() {
            "hey" => vec![
                Self::tool("search_mail", "Search mail", true, Some(false)),
                Self::tool(
                    script::SEND_MAIL,
                    "Send an email",
                    false,
                    Some(true),
                ),
                Self::tool(script::ADD_TODO, "Add a to-do", false, Some(false)),
                Self::tool("list_contacts", "List contacts", true, Some(false)),
            ],
            "fastmail" => vec![
                Self::tool("search_mail", "Search mail", true, None),
                ConnectorTool {
                    always_asks: Some(true),
                    ..Self::tool("send_mail", "Send mail", false, None)
                },
            ],
            _ => vec![
                Self::tool("list_tasks", "List tasks", true, Some(false)),
                Self::tool("add_task", "Add a task", false, Some(false)),
            ],
        };
        Connector {
            id,
            home,
            server: format!("https://{}/mcp", listed.host),
            name: listed.name.clone(),
            listed: Some(listed.key.clone()),
            tools,
            state: ConnectorState::Connected,
            rest: Map::new(),
        }
    }

    /// Adds a listed service with unread send rules and an address-only
    /// server whose tools are all Other.
    fn connectors_with_unknown_tools(&mut self, home: HomeId, at: u64) {
        self.connect_connector(home, at, "fastmail", None);
        let connector = Connector {
            id: self.next_id(),
            home,
            server: "https://tasks.example/mcp".to_owned(),
            name: "Tasks".to_owned(),
            listed: None,
            tools: vec![
                Self::tool("list_tasks", "List tasks", false, None),
                Self::tool("add_task", "Add a task", false, None),
            ],
            state: ConnectorState::Connected,
            rest: Map::new(),
        };
        self.write(
            home.into(),
            at,
            Body::Connector {
                connector,
                re: None,
            },
        );
    }

    /// A named tool with its read-only hint and the home's send ruling.
    /// A known send always asks.
    fn tool(
        name: &str,
        title: &str,
        read_only: bool,
        sends: Option<bool>,
    ) -> ConnectorTool {
        ConnectorTool {
            name: name.to_owned(),
            title: Some(title.to_owned()),
            read_only,
            hash: sha256::digest(name.as_bytes()).to_array(),
            always_asks: Some(sends == Some(true)),
            sends,
        }
    }

    /// Connects the listed service `key` to `home` at `at`, in `state` if
    /// given, else connected.
    fn connect_connector(
        &mut self,
        home: HomeId,
        at: u64,
        key: &str,
        state: Option<ConnectorState>,
    ) -> Connector {
        let listed = Self::listed().into_iter().find(|l| l.key == key);
        let listed = listed.expect("Listed");
        let mut connector = Self::connector(self.next_id(), home, &listed);
        connector.state = state.unwrap_or(ConnectorState::Connected);
        let body = Body::Connector {
            connector: connector.clone(),
            re: None,
        };
        self.write(home.into(), at, body);
        connector
    }

    /// A chat waiting at an offer to connect HEY, or another account
    /// when `source` points to one already connected.
    fn connector_offer_waits(
        &mut self,
        home: HomeId,
        now: u64,
        source: Option<ConnectorId>,
    ) {
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        let Some(connector) = source else {
            seed.new_chat(device, script::CONNECTOR_ASK, "Hatch's reply");
            seed.assistant(None, script::CONNECTOR_OFFER_REPLY);
            let input =
                json!({ "service": "hey", "why": script::CONNECTOR_WHY });
            seed.tool_call(
                OFFER_CONNECTOR,
                &input.to_string(),
                Some(Gate::Approval),
                None,
            );
            return;
        };
        seed.new_chat(
            device,
            "Did Hatch reply to my work email?",
            "Work mail at HEY",
        );
        seed.assistant(
            None,
            "Connect your work account at HEY, and I'll look.",
        );
        let name = "HEY work".to_owned();
        let input = json!({
            "another": { "connector": "HEY", "name": name },
            "why": "To look for Hatch's reply in your work mail",
        });
        let target = ConnectorTarget::Another { connector, name };
        let payload = Payload::ToolCall {
            call: "call_offer_work".to_owned(),
            name: OFFER_CONNECTOR.to_owned(),
            input: input.to_string(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: None,
        };
        let harness = json!({ "bound": { "another": target } }).to_string();
        seed.node_with(payload, None, Some(harness));
    }

    /// Approvals on `ask`, and a chat on `home`, from a few minutes before
    /// `now`, waiting at the agent's call of `hey`'s tool that sends an
    /// email, which asks every time, as a home binds it.
    fn connector_call_waits(
        &mut self,
        home: HomeId,
        now: u64,
        hey: &Connector,
    ) {
        let at = now - 5 * 60 * 1000;
        self.write_modes(at, Mode::Ask, SendMode::Ask);
        let device = self.device.writer;
        let tool = hey.tools.iter().find(|t| t.name == script::SEND_MAIL);
        let tool = tool.expect("Seeded");
        let mut seed = Seeder::new(self, home, at);
        seed.new_chat(device, script::CONNECTOR_SEND_ASK, "Thanking Hatch");
        seed.assistant(None, script::CONNECTOR_SEND_REPLY);
        let arguments = json!({
            "to": "billing@hatch.example",
            "subject": "Thanks for the invoice",
        });
        let input = json!({
            "connector": "HEY",
            "tool": script::SEND_MAIL,
            "arguments": arguments,
        });
        let tool = AllowedTool {
            name: tool.name.clone(),
            hash: tool.hash,
        };
        let bound =
            json!({ "connector": hey.id, "tool": tool, "always_asks": true });
        let preview = "HEY · Send an email\nto: billing@hatch.example\n\
                       subject: Thanks for the invoice";
        let payload = Payload::ToolCall {
            call: "call_send_mail".to_owned(),
            name: script::CALL_CONNECTOR_TOOL.to_owned(),
            input: input.to_string(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: Some(preview.to_owned()),
        };
        let harness = json!({ "bound": bound }).to_string();
        seed.node_with(payload, None, Some(harness));
    }

    /// A chat on `home` from a few minutes before `now`, waiting at the
    /// agent's `call` on an event, whose node says what the call will do, as
    /// [`Scenario::EventChangeWaiting`] and those like it have it.
    fn event_call_waits(
        &mut self,
        home: HomeId,
        now: u64,
        call: script::EventCall,
    ) {
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, call.ask, call.title);
        seed.assistant(None, call.reply);
        seed.node(Payload::ToolCall {
            call: "call_event".to_owned(),
            name: call.tool.to_owned(),
            input: call.input,
            gate: Some(Gate::Approval),
            reason: None,
            preview: Some(call.preview.to_owned()),
        });
    }

    /// A chat on `home` from a few minutes before `now`, waiting at the
    /// agent's press that places an order at a shop, whose node says what
    /// the press settles, as [`Scenario::PayingPressWaiting`] has it.
    fn paying_press_waits(&mut self, home: HomeId, now: u64) {
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, script::ORDER_ASK, "A USB-C cable");
        let open = seed.tool_call("browser_open", &script::cable(), None, None);
        seed.tool_result(&open, script::CABLE_OPENED, false);
        seed.assistant(None, script::CABLE_REPLY);
        seed.node(Payload::ToolCall {
            call: "call_order".to_owned(),
            name: "browser_click".to_owned(),
            input: script::place_order(),
            gate: Some(Gate::SignedApproval),
            reason: Some(GateReason::Pays),
            preview: Some(script::order_preview()),
        });
    }

    /// A chat on `home` from a few minutes before `now` whose agent looked
    /// through its files and replied with links to three of them and a
    /// folder, as [`Scenario::FilesLinked`] has it.
    fn files_linked(&mut self, home: HomeId, now: u64) {
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, script::LINKS_ASK, "What we have on Acme");
        let input = script::shell(script::LINKS_COMMAND);
        let listed = seed.tool_call("shell", &input, None, None);
        seed.tool_result(&listed, script::LINKS_LISTED, false);
        seed.assistant(None, script::LINKS_REPLY);
        seed.ack(Outcome::Done);
    }

    /// A chat on `home` from a few minutes before `now` whose turn was cut
    /// off at the model's limit on output tokens, as `scenario` has it:
    /// [`Scenario::CutThinking`] or one of those like it. Those that go on
    /// from there have its continuation too.
    fn turn_cut(&mut self, home: HomeId, now: u64, scenario: Scenario) {
        let (title, ask, thought, reply) = match scenario {
            Scenario::CutAnswer
            | Scenario::ContinuedAnswer
            | Scenario::ContinuedCutAgain => (
                "Launch plan summary",
                script::CUT_ANSWER_ASK,
                script::CUT_ANSWER_THOUGHT,
                script::CUT_ANSWER_REPLY,
            ),
            Scenario::CutAfterCalls | Scenario::ContinuedAfterCalls => (
                "Launch notes",
                script::CUT_NOTES_ASK,
                script::CUT_NOTES_THOUGHT,
                "",
            ),
            _ => (
                "Launch plan page",
                script::CUT_PAGE_ASK,
                script::CUT_PAGE_THOUGHT,
                "",
            ),
        };
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, ask, title);
        if matches!(
            scenario,
            Scenario::CutAfterCalls | Scenario::ContinuedAfterCalls
        ) {
            seed.assistant_using(None, "", script::CUT_CALL_USAGE);
            let input = script::shell(script::CUT_NOTES_COMMAND);
            let read = seed.tool_call("shell", &input, None, None);
            seed.tool_result(&read, script::CUT_NOTES, false);
        }
        seed.assistant_using(Some(thought), reply, script::CUT_USAGE);

        // A home says that a turn whose first response is a thought alone
        // failed.
        let outcome = match scenario {
            Scenario::CutThinking | Scenario::ContinuedThinking =>
                Outcome::Failed {
                    message: script::CUT_UNANSWERED.to_owned(),
                },
            _ => Outcome::Done,
        };
        seed.end_turn(outcome, true);

        let (thought, rest) = script::continuation(Some(thought), reply);
        let (rest, usage, cut) = match scenario {
            Scenario::ContinuedThinking
            | Scenario::ContinuedAnswer
            | Scenario::ContinuedAfterCalls =>
                (rest, script::CONTINUED_USAGE, false),
            Scenario::ContinuedCutAgain =>
                (script::CONTINUED_CUT_REPLY, script::CUT_USAGE, true),
            _ => return,
        };
        seed.go_on(device);
        seed.assistant_using(Some(thought), rest, usage);
        seed.end_turn(Outcome::Done, cut);
    }

    /// A chat on the cloud home from an hour before `now` whose agent typed
    /// the user's `shop-password` into the shop's sign-in page.
    fn secret_typed(&mut self, now: u64) {
        let cloud = self.homes.values().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.expect("Seeded").id;
        let device = self.device.writer;
        let mut seed = Seeder::new(self, cloud, now - 60 * 60 * 1000);
        seed.new_chat(device, script::SIGN_IN_ASK, "Signing in to the shop");
        seed.assistant(None, script::SIGN_IN_REPLY);
        let input = script::sign_in();
        let open = seed.tool_call("browser_open", &input, None, None);
        seed.tool_result(&open, script::SIGN_IN_OPENED, false);
        let input = script::typed_secret();
        let typed = seed.tool_call("browser_type", &input, None, None);
        seed.tool_result(&typed, script::SECRET_TYPED, false);
        seed.ack(Outcome::Done);
    }

    /// A chat on `home` from a few minutes before `now` whose agent opened
    /// a shop's sign-in page in its tab and handed the user the sign-in;
    /// the tab's control held by another device if `elsewhere`.
    fn hand_over_waits(&mut self, home: HomeId, now: u64, elsewhere: bool) {
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, script::BROWSER_ASK, "A mug from the shop");
        seed.assistant(None, script::BROWSER_REPLY);
        let open = seed.tool_call("browser_open", &script::shop(), None, None);
        seed.tool_result(&open, script::SHOP_OPENED, false);
        let input = script::hand_over();
        let hand_over = seed.tool_call(HandOver::TOOL, &input, None, None);
        seed.tool_result(&hand_over, script::HANDED_OVER, false);
        seed.ack(Outcome::Done);
        let chat = seed.chat;
        let mut tab = browser::Tab::new();
        if elsewhere {
            tab.control = browser::Holder::Other;
        }
        self.home(home).tabs.insert(chat, tab);
    }

    /// A chat on machine home `home` from a few minutes before `now`,
    /// waiting at a command that asks first only because its sandbox is
    /// off.
    fn unsandboxed_waits(&mut self, home: HomeId, now: u64) {
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, script::UNSANDBOXED_ASK, "This week's notes");
        seed.assistant(None, script::UNSANDBOXED_REPLY);
        let input = script::shell(script::UNSANDBOXED_COMMAND);
        let gate = Some(Gate::Approval);
        let unsandboxed = Some(GateReason::Unsandboxed);
        seed.tool_call("shell", &input, gate, unsandboxed);
    }

    /// A chat on `home` from a few minutes before `now` where the agent
    /// found, read and saved a file from Dropbox, then uploaded it to Google
    /// Drive, as [`Scenario::FilesConnected`] has it.
    fn files_moved(&mut self, home: HomeId, now: u64) {
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, script::FILES_ASK, "Lisbon's plan");
        seed.assistant(None, "");
        for (name, input, output) in script::files_moved() {
            let call = seed.tool_call(name, &input, None, None);
            seed.tool_result(&call, &output, false);
        }
        seed.node(Payload::Effect {
            what: "Uploaded a file".to_owned(),
            detail: script::files_uploaded(),
        });
        seed.assistant(None, script::FILES_REPLY);
        seed.ack(Outcome::Done);
    }

    /// A chat on `home` from a few minutes before `now` where the user sent
    /// a drawn photo of a mug, then three more and a file, as
    /// [`Scenario::Photos`] has it.
    fn photos_sent(&mut self, home: HomeId, now: u64) {
        let mut keep = |name: &str, media_type: &str, data: Vec<u8>| {
            let name = name.to_owned();
            let media_type = media_type.to_owned();
            self.keep(File {
                name,
                media_type,
                data,
            })
        };
        let turned = script::TURNED_MUG.to_vec();
        let mine = keep("my-mug.jpg", "image/jpeg", turned);
        let photo = |color| script::png(color, (320, 240));
        let mut theirs = script::MUGS
            .iter()
            .zip(["blue.png", "green.png", "red.png"])
            .map(|(&(_, color), name)| keep(name, "image/png", photo(color)))
            .collect::<Vec<_>>();
        let sizes = script::SIZES.as_bytes().to_vec();
        theirs.push(keep("sizes.txt", "text/plain", sizes));

        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, script::PHOTOS_ASK, "A mug for the office");
        seed.assistant(None, script::PHOTOS_ASKED);
        seed.ack(Outcome::Done);
        seed.send_with(device, script::PHOTOS_MINE, vec![mine]);
        seed.assistant(None, script::PHOTOS_MINE_REPLY);
        seed.ack(Outcome::Done);
        seed.send_with(device, script::PHOTOS_THEIRS, theirs);
        seed.assistant(None, script::PHOTOS_THEIRS_REPLY);
        seed.ack(Outcome::Done);
    }

    /// `auto` mode with `send: auto`, and a chat on `home` from a few minutes
    /// before `now` where the agent sent a mail without asking.
    fn sends_unasked(&mut self, home: HomeId, now: u64) {
        let at = now - 5 * 60 * 1000;
        self.write_modes(at, Mode::Auto, SendMode::Auto);
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, at);
        seed.new_chat(device, script::LATE_ASK, "Running late");
        seed.assistant(None, "");
        let send =
            seed.tool_call("send_mail", &script::late_mail(), None, None);
        let sent = json!({ "account": EMAIL, "sent": "m-late" });
        seed.tool_result(&send, &sent.to_string(), false);
        seed.node(Payload::Effect {
            what: "Sent a mail".to_owned(),
            detail: json!({
                "account": EMAIL,
                "to": ["sam@example.com"],
                "cc": [],
                "bcc": [],
                "subject": "Running late",
                "id": "m-late",
            }),
        });
        seed.assistant(None, script::LATE_REPLY);
        seed.ack(Outcome::Done);
    }

    /// Writes settings at `at` with approvals on `mode` and `send`.
    fn write_modes(&mut self, at: u64, mode: Mode, send: SendMode) {
        let settings = Settings {
            model: None,
            model_fixed: false,
            effort: None,
            effort_fixed: false,
            mode: mode.into(),
            send: send.into(),
            unattended: true,
            wallet_budget: None,
            memory: true,
            rest: Map::new(),
        };
        self.write(self.device.writer, at, Body::Settings(settings));
    }

    /// Halts `home`, as [`Scenario::HomeHalted`] has it, with a chat from a
    /// few minutes before `now` holding a request sent just before.
    fn halts(&mut self, home: HomeId, now: u64) {
        let device = self.device.writer;
        let mut seed = Seeder::new(self, home, now - 5 * 60 * 1000);
        seed.new_chat(device, "Any quick tips for packing light?", "Packing");
        seed.assistant(None, script::QUICK_REPLY);
        seed.ack(Outcome::Done);
        let send = Request::Send {
            text: "And a quick one for shoes?".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        seed.request(device, Some(seed.chat), send);
        self.home(home).halted = Some(Ctx::SHORTER_LOG.to_owned());
    }

    /// Takes cards alone, as a server without Lightning does, such as
    /// staging: no wallet may be connected.
    fn cards_only(&mut self) {
        let offer = &mut self.offer;
        offer
            .plan_methods
            .retain(|method| *method == PayMethod::Card);
        offer
            .topup_methods
            .retain(|method| *method == PayMethod::Card);
    }

    /// This device's record, at `now` in unix milliseconds, of a copy of the
    /// cloud home's key on the key host `cert_key`, which lasts `lasts`
    /// seconds more.
    fn deposit(&mut self, now: u64, cert_key: [u8; 65], lasts: u64) {
        let at = now / 1000;
        let held = HeldDeposit {
            expires_at_secs: at + lasts,
            ..Self::held(at)
        };
        let body = Body::Deposit(Deposit {
            key_host: Self::key_host(cert_key),
            held: Some(held),
        });
        self.write(self.device.writer, now, body);
    }

    /// A copy of the cloud home's key that the pretend key host took at
    /// `at`, in unix seconds.
    fn held(at: u64) -> HeldDeposit {
        HeldDeposit {
            instance_id: InstanceId::from_array([1; 16]),
            data_disk_id: DataDiskId::from_array([2; 16]),
            config_digest: Sha256Digest::new([3; 32]),
            config_version: HomeConfig::VERSION,
            deposited_at_secs: at,
            expires_at_secs: at + 30 * 24 * 60 * 60,
        }
    }

    fn key_host(cert_key: [u8; 65]) -> KeyHost {
        KeyHost {
            cert_key: cert_key.to_vec(),
            vm: None,
        }
    }

    fn write(&mut self, writer: WriterId, at: u64, body: Body) -> RecordRef {
        let n = self.counts.get(&writer).copied().unwrap_or(0);
        let record = Record {
            v: Record::VERSION,
            epoch: self.epoch,
            writer,
            n,
            at,
            body,
            device: None,
        };
        let re = record.as_ref();
        self.append(record);
        re
    }

    /// `home`, or a stand-in for a home whose account a sign-up replaced
    /// while its tasks still run. The stand-in has no session, and the
    /// reducer drops what it writes, as no `home` record names it.
    fn home(&mut self, home: HomeId) -> &mut FakeHome {
        let account_pk = self.account_key.public_key();
        let epoch = self.epoch;
        self.homes.entry(home).or_insert_with(|| {
            FakeHome::new(home, HomeKind::Machine, account_pk, epoch)
        })
    }

    /// The account's credit, its plan and what pays, as a read finds them
    /// at `now`, in unix seconds.
    fn credits(&self, now: u64) -> Credits {
        let wallets = self.methods.wallets.iter();
        Credits {
            balance_micro: self.balance_micro,
            spendable_micro: self.spendable_micro(),
            plan: self.plan_status(now),
            free: self.free_status().cloned(),
            offer: self.offer.clone(),
            wallet: self.default_wallet().map(|w| self.wallet_status(w)),
            methods: PayMethods {
                wallets: wallets.map(|w| self.wallet_status(w)).collect(),
                ..self.methods.clone()
            },
        }
    }

    /// The plan, as the server reads it at `now`, in unix seconds: its
    /// renewal by its pick while the switch is on, its card if picked, when
    /// its chain breaks, what it owes from the end of its months while it
    /// renews, and what coming back costs once lapsed.
    fn plan_status(&self, now: u64) -> Option<PlanStatus> {
        let plan = self.plan.as_ref()?;
        let renews = plan.renews && plan.state != PlanState::Broken;
        let pick = self.methods.plan.filter(|_| renews);
        let card = self.methods.plan.is_some_and(|pick| {
            pick.method == PayMethod::Card && self.methods.card.is_some()
        });
        let owed = Self::owed(plan, now);
        let due = (renews && plan.paid_until <= now).then(|| PlanDue {
            periods: owed.periods,
            cents: owed.cents,
            paid_until: owed.paid_until,
            grace_until: plan.paid_until + Self::GRACE_SECS,
            failure: self.failure.clone(),
        });
        let comeback = (plan.state == PlanState::Lapsed).then_some(owed);
        let status = PlanStatus {
            renews,
            renews_by: pick.map(|pick| pick.method),
            card_saved: card,
            comeback,
            breaks_at: Some(owed.breaks_at),
            due,
            ..plan.clone()
        };
        if !self.apple_renews() {
            return Some(status);
        }
        // Apple charges for it, so it owes lexe.bot nothing.
        Some(PlanStatus {
            renews: true,
            renews_by: Some(PayMethod::Apple),
            comeback: None,
            due: None,
            ..status
        })
    }

    /// What a payment for `plan` buys at `now`, in unix seconds: a month,
    /// after those paid for while it is active, else from `now`.
    fn owed(plan: &PlanStatus, now: u64) -> Comeback {
        let from = match plan.state {
            PlanState::Active => plan.paid_until,
            _ => now,
        };
        Comeback {
            periods: 1,
            cents: OFFER.plan_cents,
            paid_until: from + Self::MONTH_SECS,
            breaks_at: plan.paid_until + Self::BREAK_SECS,
        }
    }

    /// `wallet`, as the server reads it: the plan's pick, while a failed
    /// try at what the plan owes is tried again by itself, is retrying.
    fn wallet_status(&self, wallet: &WalletStatus) -> WalletStatus {
        let picked = self.methods.plan.and_then(|pick| pick.wallet);
        let renews = self.plan.as_ref().is_some_and(|plan| plan.renews);
        let failure = self.failure.as_ref().filter(|failure| {
            failure.method == PayMethod::Wallet
                && picked == Some(wallet.id)
                && renews
                && wallet.standing == WalletStanding::Ready
        });
        let retrying = failure.and_then(|failure| {
            Some(WalletStanding::Retrying {
                problem: failure.why.clone().unwrap_or_default(),
                next_attempt_at: failure.next_attempt_at?,
            })
        });
        WalletStatus {
            standing: retrying.unwrap_or_else(|| wallet.standing.clone()),
            ..wallet.clone()
        }
    }

    /// A new pending payment of `purchase`, as the server starts it at
    /// `now`, in unix seconds, with the wallet it charges, if any. A card's
    /// page closes, or an invoice expires, at `closes_at`. Refused, as the
    /// server refuses it: a wallet that isn't the account's; a card saved
    /// alone while one is; a retry with nothing due; a card's checkout
    /// while the card's subscription renews the plan, until its months
    /// ended and a try failed; and the plan's while Apple renews it.
    fn start_payment(
        &mut self,
        purchase: &Purchase,
        closes_at: u64,
        now: u64,
    ) -> Result<(Payment, Option<i64>), ErrorView> {
        let method = purchase.method();
        let card = method == PayMethod::Card;
        let invoice = method == PayMethod::Invoice;
        let wallet = match method {
            PayMethod::Wallet => {
                let named = purchase.wallet();
                let wallet = match named {
                    Some(id) => self.wallet(id),
                    None => self.default_wallet(),
                };
                Some(wallet.ok_or_else(Self::no_wallet)?.clone())
            }
            _ => None,
        };
        if purchase.for_plan() && self.apple_renews() {
            return Err(Self::apple_renews_refusal());
        }
        let plan = self.plan_status(now);
        let due = plan.as_ref().and_then(|plan| plan.due.as_ref());
        let (purpose, periods) = match (purchase, &plan) {
            (Purchase::TopUp(_), _) => (PaymentPurpose::TopUp, 0),
            (Purchase::Card(_), _) if self.methods.card.is_some() => {
                let message = "A card is saved already; manage it at Stripe";
                return Err(ErrorView::new(ErrorKind::Other, message));
            }
            (Purchase::Card(_), _) => (PaymentPurpose::Plan, 0),
            (Purchase::Retry(_), _) => match due {
                Some(due) => (PaymentPurpose::Plan, due.periods),
                None => {
                    let message = "Nothing is due on the plan";
                    return Err(ErrorView::new(ErrorKind::Other, message));
                }
            },
            (_, Some(plan))
                if card
                    && plan.renews
                    && plan.card_saved
                    && plan.state == PlanState::Active
                    && due.is_none_or(|due| due.failure.is_none()) =>
                return Err(Self::card_subscription()),
            (_, Some(plan)) if plan.state == PlanState::Active =>
                (PaymentPurpose::Plan, due.map_or(0, |due| due.periods)),
            (_, _) => (PaymentPurpose::Plan, 1),
        };
        self.payments += 1;
        let id = self.payments;
        let cents = match purchase {
            Purchase::TopUp(top_up) => top_up.cents,
            _ => i64::from(periods) * OFFER.plan_cents,
        };
        let payment = Payment {
            id,
            purpose,
            method,
            state: PaymentState::Pending,
            periods,
            cents,
            sats: (!card && cents > 0)
                .then(|| cents.unsigned_abs() * Self::SATS_PER_CENT),
            checkout_url: card
                .then(|| format!("https://checkout.invalid/pay/{id}")),
            // Not an invoice any wallet would pay: it doesn't parse.
            invoice: invoice.then(|| format!("lnbc1fake{id}")),
            expires_at: (card || invoice).then_some(closes_at),
            period: None,
            failure: None,
            wallet: wallet.as_ref().map(|wallet| wallet.name.clone()),
        };
        Ok((payment, wallet.map(|wallet| wallet.id)))
    }

    /// The server's 409 for a card's checkout while the card's
    /// subscription renews the plan.
    fn card_subscription() -> ErrorView {
        ErrorView::new(ErrorKind::Other, "The plan has a card subscription")
    }

    /// Settles `payment` of `purchase`, which charges `wallet` if any, as
    /// `state`, at `now` in unix seconds. Failed, a try at what the plan
    /// owes by its pick is its failure. Paid, it buys its months of the
    /// plan, whose pick it then is, with the switch on; or its credit,
    /// whose method is then the top-ups' pick; or a card, saved. A card
    /// that pays is saved. It shows in the history.
    fn settle(
        &mut self,
        payment: Payment,
        purchase: &Purchase,
        wallet: Option<i64>,
        state: PaymentState,
        now: u64,
    ) -> Payment {
        let failed = state == PaymentState::Failed;
        let why = match payment.method {
            PayMethod::Wallet => Some("The wallet has too little to pay"),
            _ if matches!(purchase, Purchase::Retry(_)) =>
                Some("Your card was declined."),
            _ => None,
        };
        let mut settled = Payment {
            state,
            checkout_url: None,
            expires_at: None,
            failure: why.filter(|_| failed).map(str::to_owned),
            ..payment
        };
        let pick = MethodPick {
            method: settled.method,
            wallet,
        };
        if failed {
            let plan = self.plan_status(now);
            let due = plan.as_ref().and_then(|plan| plan.due.as_ref());
            if purchase.for_plan()
                && let Some(due) = due
                && self.methods.plan == Some(pick)
            {
                self.failure = Some(PlanFailure {
                    at: now,
                    method: settled.method,
                    wallet: settled.wallet.clone(),
                    cents: due.cents,
                    why: settled.failure.clone(),
                    next_attempt_at: Some(now + Self::RETRY_SECS),
                });
            }
            return settled;
        }
        if state != PaymentState::Paid {
            return settled;
        }
        if settled.method == PayMethod::Card {
            self.save_card();
        }
        // A wallet removed meanwhile is picked for nothing.
        let kept = match wallet {
            Some(id) => self.wallet(id).is_some(),
            None => true,
        };
        let entry = |kind, micro, period| CreditEntry {
            kind,
            at: now,
            micro,
            total_micro: micro,
            note: None,
            paid_cents: Some(settled.cents),
            period,
        };
        match purchase {
            Purchase::TopUp(_) => {
                let micro = settled.cents * credit::CENT_MICRO;
                self.balance_micro += micro;
                let entry = entry(CreditEntryKind::TopUp, micro, None);
                self.history.insert(0, entry);
                if kept {
                    self.methods.topup = Some(pick);
                }
                return settled;
            }
            Purchase::Card(card) => {
                if card.for_plan {
                    self.pick_for_plan(pick);
                }
                return settled;
            }
            Purchase::Plan(_) | Purchase::Retry(_) => (),
        }

        // The plan's months, from where the last ended while it is active,
        // else from now.
        let active = self
            .plan
            .clone()
            .filter(|plan| plan.state == PlanState::Active);
        let from = active.as_ref().map_or(now, |plan| plan.paid_until);
        // A first payment's free months follow those it pays for.
        let free = match settled.cents {
            0 => 0,
            _ => std::mem::take(&mut self.offer.plan_free_months),
        };
        let to = from + u64::from(settled.periods + free) * Self::MONTH_SECS;
        let allowance = active.as_ref().and_then(|plan| plan.allowance);
        self.plan = Some(PlanStatus {
            name: Self::PLAN_NAME.to_owned(),
            paid_until: to,
            renews: true,
            renews_by: None,
            state: PlanState::Active,
            method: match settled.periods {
                0 => active.map_or(settled.method, |plan| plan.method),
                _ => settled.method,
            },
            card_saved: false,
            allowance: allowance.or(Some(Self::new_allowance(now))),
            comeback: None,
            breaks_at: None,
            due: None,
            apple: None,
        });
        self.failure = None;
        if kept {
            self.methods.plan = Some(pick);
        }
        if settled.periods > 0 {
            let period = Period { from, to };
            settled.period = Some(period);
            let entry = entry(CreditEntryKind::Payment, 0, Some(period));
            self.history.insert(0, entry);
        }
        settled
    }

    /// A week's allowance, unused, from `now` in unix seconds.
    fn new_allowance(now: u64) -> Allowance {
        Allowance {
            micro: OFFER.allowance_micro,
            used_micro: 0,
            resets_at: now + Self::WEEK_SECS,
        }
    }

    /// Whether Apple renews the plan, or retries its charge.
    fn apple_renews(&self) -> bool {
        let apple = self.plan.as_ref().and_then(|plan| plan.apple);
        matches!(apple, Some(AppleRenewal::Renews | AppleRenewal::Retrying))
    }

    /// The server's 409 for a card or a wallet while Apple renews the plan.
    fn apple_renews_refusal() -> ErrorView {
        let message =
            "Apple renews this plan, so turn its renewal off there first";
        ErrorView::new(ErrorKind::Other, message)
    }

    /// Applies the iPhone app's purchase `jws` at `now`, in unix seconds,
    /// as the [module docs](self) say.
    fn apple_transaction(&mut self, jws: &str, now: u64) -> AppleOutcome {
        /// A purchase, as the fake writes it.
        #[derive(Deserialize)]
        struct Bought {
            id: String,
            product: String,
            token: String,
            #[serde(default)]
            sandbox: bool,
        }

        let bought = jws
            .strip_prefix("fake-jws:")
            .and_then(|json| serde_json::from_str::<Bought>(json).ok());
        let (Some(bought), Some(apple)) = (bought, self.offer.apple.clone())
        else {
            return AppleOutcome::Refused;
        };
        if bought.sandbox {
            return AppleOutcome::Sandbox;
        }
        if bought.token != apple.account_token {
            return AppleOutcome::OtherAccount;
        }
        if self.apple_applied.contains(&bought.id) {
            return AppleOutcome::Already;
        }
        let pack = apple
            .packs
            .iter()
            .find(|pack| pack.product == bought.product);
        match pack {
            _ if bought.product == apple.plan_product => self.apple_plan(now),
            Some(pack) => {
                let micro = pack.credit_micro;
                self.balance_micro += micro;
                let entry = CreditEntry {
                    kind: CreditEntryKind::TopUp,
                    at: now,
                    micro,
                    total_micro: micro,
                    note: None,
                    paid_cents: None,
                    period: None,
                };
                self.history.insert(0, entry);
            }
            None => return AppleOutcome::Refused,
        }
        self.apple_applied.insert(bought.id);
        AppleOutcome::Credited
    }

    /// Apple's purchase of the plan at `now`, in unix seconds: it is active
    /// until a month past the later of `now` and its months' end, and Apple
    /// renews it, so its own switch goes off.
    fn apple_plan(&mut self, now: u64) {
        let plan = self.plan.as_ref();
        let plan = plan.filter(|plan| plan.state != PlanState::Broken);
        let from = plan.map_or(now, |plan| plan.paid_until.max(now));
        let to = from + Self::MONTH_SECS;
        let active = plan.filter(|plan| plan.state == PlanState::Active);
        let allowance = active.and_then(|plan| plan.allowance);
        self.plan = Some(PlanStatus {
            name: Self::PLAN_NAME.to_owned(),
            paid_until: to,
            renews: false,
            renews_by: None,
            state: PlanState::Active,
            method: PayMethod::Apple,
            card_saved: false,
            allowance: allowance.or(Some(Self::new_allowance(now))),
            comeback: None,
            breaks_at: None,
            due: None,
            apple: Some(AppleRenewal::Renews),
        });
        self.failure = None;
        let entry = CreditEntry {
            kind: CreditEntryKind::Payment,
            at: now,
            micro: 0,
            total_micro: 0,
            note: None,
            paid_cents: None,
            period: Some(Period { from, to }),
        };
        self.history.insert(0, entry);
    }

    /// The plan as an Apple scenario has it, at `now`, in unix
    /// milliseconds: bought through Apple, its own switch off unless the
    /// Visa renews it after Apple.
    fn apple_scenario(&mut self, scenario: Scenario, now: u64) {
        let plan = self.plan.as_mut().expect("Seeded");
        plan.method = PayMethod::Apple;
        plan.renews = scenario == Scenario::PlanAppleThenCard;
        plan.apple = match scenario {
            Scenario::PlanAppleEnded => None,
            Scenario::PlanAppleEnds | Scenario::PlanAppleThenCard =>
                Some(AppleRenewal::Ends),
            Scenario::PlanAppleRetrying => Some(AppleRenewal::Retrying),
            _ => Some(AppleRenewal::Renews),
        };
        if matches!(
            scenario,
            Scenario::PlanAppleEnded | Scenario::PlanAppleRetrying
        ) {
            plan.paid_until = now / 1000 - 3 * 24 * 60 * 60;
            plan.state = PlanState::Lapsed;
            plan.allowance = None;
        }
        if scenario == Scenario::PlanAppleEnded {
            self.wallet_connected(
                WalletKind::Nwc,
                "Alby Hub",
                now,
                24 * 60 * 60,
            );
        }
    }

    /// Puts the account on the free tier, as `scenario` has it at `now`, in
    /// unix seconds: no plan, nothing to pay with, no credit, and the day's
    /// 100 free credits.
    fn free_scenario(&mut self, scenario: Scenario, now: u64) {
        let day = 24 * 60 * 60;
        self.plan = None;
        self.methods = PayMethods::default();
        self.balance_micro = 0;
        let mut free = FreeStatus {
            daily_micro: Self::DAILY_MICRO,
            used_micro: 38_000,
            resets_at: now - now % day + day,
            paused: None,
            trial: TrialStatus {
                state: None,
                doors: Vec::new(),
                micro: 2_500_000,
            },
        };
        match scenario {
            Scenario::FreeDayLow => free.used_micro = 92_000,
            Scenario::FreeDaySpent => free.used_micro = free.daily_micro,
            Scenario::FreeDoor => {
                self.email = None;
                free.used_micro = 0;
                free.paused = Some(FreePause::Door);
                free.trial.doors = vec![TrialDoor::Lightning];
            }
            Scenario::FreeTrial => {
                self.balance_micro = 2_400_000;
                free.trial.state = Some(TrialState::Granted);
            }
            Scenario::FreeComputerSpent =>
                free.trial.state = Some(TrialState::Granted),
            _ => (),
        }
        self.free = Some(free);
    }

    /// What the cloud computer may spend, as the server decides it: with an
    /// active plan, what is left of the week's allowance, and the balance;
    /// without one, the balance on the free tier, and else nothing.
    fn spendable_micro(&self) -> i64 {
        let plan = self.plan.as_ref();
        let active = plan.filter(|plan| plan.state == PlanState::Active);
        match active.and_then(|plan| plan.allowance) {
            Some(allowance) =>
                allowance.micro - allowance.used_micro + self.balance_micro,
            None if self.free_status().is_some() => self.balance_micro,
            None => 0,
        }
    }

    /// What usage may spend, as the server decides it: on the cloud
    /// computer if `on_computer`, else also what is left of the day's free
    /// credits.
    fn pool_micro(&self, on_computer: bool) -> i64 {
        match on_computer {
            true => self.spendable_micro(),
            false => self.spendable_micro() + self.day_left_micro(),
        }
    }

    fn catalog(&self) -> ModelsResponse {
        script::models(self.homes.values().any(|h| h.enforces_tee_only))
    }

    /// The model that `home` runs a turn on, of a chat that names `named`:
    /// on the free tier, the one model its homes run; else `named` if
    /// listed, else the settings' if listed, else the default.
    fn turn_model(
        &mut self,
        home: HomeId,
        named: Option<ModelId>,
    ) -> ModelInfo {
        let ModelsResponse {
            models, default, ..
        } = self.catalog();
        let free = self.free_status().is_some();
        let settings = self.home(home).model.settings();
        let setting = settings.and_then(|s| s.model.clone());
        let ids = match free {
            true => vec![models.iter().find(|m| m.free).map(|m| m.id.clone())],
            false => vec![named, setting, Some(default)],
        };
        let listed = |id| models.iter().find(|m| m.id == id).cloned();
        ids.into_iter()
            .flatten()
            .find_map(listed)
            .expect("The default")
    }

    /// The free tier's day, as a read finds it: while the account has no
    /// active plan.
    fn free_status(&self) -> Option<&FreeStatus> {
        let plan = self.plan.as_ref();
        let active = plan.is_some_and(|plan| plan.state == PlanState::Active);
        self.free.as_ref().filter(|_| !active)
    }

    /// What is left of the day's free credits, while they aren't paused.
    fn day_left_micro(&self) -> i64 {
        let free = self.free_status().filter(|free| free.paused.is_none());
        free.map_or(0, |free| (free.daily_micro - free.used_micro).max(0))
    }

    /// Charges `micro` as the server does, for usage on the cloud computer
    /// if `on_computer`: off it, from what is left of the day's free credits
    /// first; then the week's allowance; then the balance down to zero, with
    /// an allowance or on the free tier; and what none covers onto the
    /// allowance, if there is one.
    fn charge(&mut self, micro: i64, on_computer: bool) {
        let day_left = match on_computer {
            true => 0,
            false => self.day_left_micro(),
        };
        let plan = self.plan.as_mut();
        let allowance = plan.and_then(|plan| plan.allowance.as_mut());
        let allowance_left =
            allowance.as_ref().map_or(0, |a| a.micro - a.used_micro);
        let balance = match allowance.is_some() || self.free.is_some() {
            true => self.balance_micro,
            false => 0,
        };

        // Each pays what it can, in order.
        let mut rest = micro;
        let mut pay = |left: i64| {
            let part = rest.min(left.max(0));
            rest -= part;
            part
        };
        let from_day = pay(day_left);
        let from_allowance = pay(allowance_left);
        let from_balance = pay(balance);

        if let Some(allowance) = allowance {
            allowance.used_micro += from_allowance + rest;
        }
        if let Some(free) = &mut self.free {
            free.used_micro += from_day;
        }
        self.balance_micro -= from_balance;
    }

    /// A credit history, newest first, as of `now` in unix seconds, long
    /// enough to read in pages: each of the last 75 days' compute and models,
    /// paid for by the week's allowance, the credit or both, a monthly
    /// payment for the plan, a top-up that first paid what was owed, a
    /// welcome adjustment with its note, and an entry of a kind this version
    /// doesn't know.
    fn history(now: u64) -> Vec<CreditEntry> {
        let day = 24 * 60 * 60;
        let today = now - now % day;
        let entry = |kind, at, micro| CreditEntry {
            kind,
            at,
            micro,
            total_micro: micro,
            note: None,
            paid_cents: None,
            period: None,
        };
        // Each week's allowance runs out on its sixth day, so that day's
        // usage is paid for by both, and the seventh's by the credit alone.
        let usage = |kind, at, d: u64, total_micro: i64| CreditEntry {
            micro: match d % 7 {
                1 => total_micro / 2,
                0 => total_micro,
                _ => 0,
            },
            ..entry(kind, at, total_micro)
        };
        let mut history = Vec::new();
        for d in 0..75 {
            // A day's sum is dated by its latest charge.
            let at = (today - d * day + 20 * 60 * 60).min(now);
            let n = d as i64;
            let compute = -(250_000 + n * 37_013 % 900_000);
            history.push(usage(CreditEntryKind::Compute, at, d, compute));
            let models = -(1 + n * 53_017 % 2_000_000);
            history.push(usage(CreditEntryKind::Models, at, d, models));
            if d % 30 == 2 {
                let at = today - d * day + 12 * 60 * 60;
                history.push(CreditEntry {
                    paid_cents: Some(OFFER.plan_cents),
                    period: Some(Period {
                        from: at,
                        to: at + 30 * day,
                    }),
                    ..entry(CreditEntryKind::Payment, at, 0)
                });
            }
        }
        let at = today - 9 * day + 15 * 60 * 60;
        history.push(CreditEntry {
            // 1,234 credits of it paid what was owed.
            micro: 25_000_000 - 1_234_000,
            paid_cents: Some(OFFER.topup_default_cents),
            ..entry(CreditEntryKind::TopUp, at, 25_000_000)
        });
        let at = today - 40 * day + 60 * 60;
        history.push(entry(CreditEntryKind::Unknown, at, 100_000));
        history.push(CreditEntry {
            note: Some("Welcome credit".to_owned()),
            ..entry(CreditEntryKind::Adjustment, today - 75 * day, 5_000_000)
        });
        history.sort_by_key(|entry| std::cmp::Reverse(entry.at));
        history
    }

    /// The account as a client that just read the whole log has it, at
    /// `now`, in unix seconds, with the `copies` its device keeps.
    fn account(&self, now: u64, copies: Copies) -> Account {
        let model = Model::new(*self.account_key.public_key(), self.epoch);
        let mut state = AccountState::new(self.device.clone(), model);
        state.copies = copies;
        state.device_name = Some(Self::DEVICE_NAME.to_owned());
        state.pays = self.pays;
        state.bots = self.bots;
        state.shows_connectors = self.shows_connectors;
        // As a client that asks for a home without its computer, which only
        // the free tier's pools tell apart.
        state.without_computer = true;
        for (i, record) in self.log.iter().enumerate() {
            let _ =
                state.apply(i as u64 + 1, Some(record.clone()), None, false);
        }
        for home in self.homes.values() {
            state.home_states.insert(home.id, home.home_state());
            state.next_wakes.insert(home.id, None);
            if home.session {
                if home.shares_snapshots {
                    state.shares_snapshots.insert(home.id);
                }
                state.on_message(home.id, home.status(), 0);
                state.on_message(home.id, home.connections(), 0);
            }
        }
        state.snapshot_sources.extend(
            self.snapshots
                .iter()
                .map(|(id, (chat, _))| (id.clone(), *chat)),
        );
        let deleted = self
            .homes
            .values()
            .filter_map(|home| Some((home.id, home.deleted.clone()?)));
        state.deleted_desktops = deleted.collect();
        state.credits = Some(self.credits(now));
        state.cloud_connectable = Some(vec![
            ConnectionProvider::Google,
            ConnectionProvider::Microsoft,
            ConnectionProvider::Dropbox,
        ]);
        state.set_models(self.catalog());
        state.sync = SyncState::Live;
        state.caught_up = true;
        Account {
            number: self.account,
            email: self.email.clone(),
            email_refused: self.email_refused,
            changing_password: false,
            deletion: None,
            email_change: None,
            no_recovery_code: false,
            recovery_change: None,
            keys: Arc::new(Keys::from_seed_bytes(self.seed)),
            epoch: 0,
            state,
        }
    }
}

impl FakeHome {
    /// A home of the account whose key is `account_pk`, reading its log of
    /// epoch `epoch`.
    fn new(
        id: HomeId,
        kind: HomeKind,
        account_pk: &ed25519::PublicKey,
        epoch: u32,
    ) -> Self {
        Self {
            id,
            kind,
            key: HomeKey::from_rng(&mut SysRng::new()),
            model: Model::new(*account_pk, epoch),
            taken: BTreeSet::new(),
            busy: BTreeSet::new(),
            stopping: BTreeSet::new(),
            stops: BTreeMap::new(),
            awake: false,
            waking: false,
            woke_without_computer: false,
            deleted: None,
            session: false,
            watching: None,
            computer: match kind {
                HomeKind::Cloud => ComputerState::Absent,
                _ => ComputerState::Ready,
            },
            sandbox: match kind {
                HomeKind::Cloud => None,
                _ => Some(SandboxState::InForce),
            },
            runs: BTreeMap::new(),
            shares_files: false,
            shares_snapshots: false,
            offline: false,
            enforces_tee_only: false,
            selects_model: false,
            incognito: None,
            stories: BTreeSet::new(),
            streamed: BTreeMap::new(),
            connectable: match kind {
                HomeKind::Cloud => ConnectionsState::ready(
                    vec![
                        ConnectionProvider::Google,
                        ConnectionProvider::Microsoft,
                        ConnectionProvider::Dropbox,
                    ],
                    World::listed(),
                ),
                _ => ConnectionsState::Unavailable {
                    why: "Only Cloud connects mail and calendar for now"
                        .to_owned(),
                },
            },
            flow: None,
            halted: None,
            disk: None,
            update: None,
            files: match kind {
                HomeKind::Cloud => files::Tree::cloud(),
                _ => files::Tree::laptop(),
            },
            tabs: BTreeMap::new(),
            first_chat: None,
        }
    }

    fn blocks_turn(&self, chat: ChatId, request: &Request) -> bool {
        if !self.enforces_tee_only || !self.model.privacy().tee_only {
            return false;
        }
        let chosen = match request {
            Request::NewChat { model, .. } => model.as_ref(),
            _ => self.model.chat(&chat).and_then(|c| c.model.as_ref()),
        };
        let ModelsResponse {
            models, default, ..
        } = script::models(true);
        let id = chosen
            .or_else(|| self.model.settings()?.model.as_ref())
            .unwrap_or(&default);
        self.level() != PrivacyLevel::Tee
            || !models
                .iter()
                .any(|m| &m.id == id && m.level == PrivacyLevel::Tee)
    }

    fn model_choice_level(
        &self,
        catalog: &ModelsResponse,
        target: &ModelTarget,
    ) -> Result<PrivacyLevel, &'static str> {
        let unavailable =
            "This model choice is unavailable. Choose a model again.";
        if let ModelTarget::Tee(_) = target {
            return Err(unavailable);
        }
        let mut listed =
            catalog.models.iter().filter(|m| &m.id == target.model());
        let model = listed
            .next()
            .filter(|_| listed.next().is_none())
            .ok_or("That model isn't available on this home.")?;
        match model.level {
            PrivacyLevel::Tee =>
                return Err("That model runs in a TEE. Choose it again."),
            PrivacyLevel::Unchecked =>
                return Err(
                    "This home can't tell how that model handles your data. Choose another model.",
                ),
            PrivacyLevel::Zdr => (),
        }
        if self.kind != HomeKind::Machine || !self.enforces_tee_only {
            return Err("This home can't switch to a model outside a TEE.");
        }
        let prefs = self.model.privacy();
        if prefs.tee_only {
            return Err(TEE_ONLY_ROUTE_REFUSAL);
        }
        if prefs.warn_on_switch
            && matches!(target, ModelTarget::ZdrWarningOff(_))
        {
            return Err(CONFIRM_NON_TEE_SWITCH);
        }
        Ok(PrivacyLevel::Unchecked)
    }

    /// The level of the chats it records: the cloud home's checker checks
    /// its models' enclave, and the laptop calls its provider directly.
    fn level(&self) -> PrivacyLevel {
        match self.kind {
            HomeKind::Cloud => PrivacyLevel::Tee,
            _ => PrivacyLevel::Unchecked,
        }
    }

    /// How it shows to a client that just signed in.
    fn home_state(&self) -> HomeState {
        match (self.kind, self.session) {
            (_, true) => HomeState::Online {
                computer: ComputerView::Absent,
            },
            (HomeKind::Cloud, false) => HomeState::Asleep,
            (_, false) if self.offline => HomeState::Offline,
            (_, false) => HomeState::Unpaired {
                pairing: PairingState::NeedsCode { error: None },
            },
        }
    }

    /// Whether `chat`'s turn waits for an approval: the home took a request
    /// of it that isn't answered, and runs nothing of the chat.
    fn turn_waits(&self, chat: &ChatId) -> bool {
        !self.busy.contains(&Some(*chat))
            && self
                .model
                .open_turn(chat)
                .any(|pending| self.taken.contains(&pending.re))
    }

    /// Whether the turn it begins in `chat` stops: a stop of the chat is
    /// noted still, once those whose requests ended are let go.
    fn stops_begun(&mut self, chat: ChatId) -> bool {
        self.let_go_stops();
        self.stops.contains_key(&chat)
    }

    /// Lets go of the stops whose requests have ended.
    fn let_go_stops(&mut self) {
        let model = &self.model;
        self.stops.retain(|chat, stops| {
            stops.retain(|re| !Self::ended(model, chat, re));
            !stops.is_empty()
        });
    }

    /// Whether the request of `chat` that `re` names has ended, as a home
    /// judges it.
    fn ended(model: &Model, chat: &ChatId, re: &RecordRef) -> bool {
        let read = re.n < model.next_n(&re.writer);
        read && !model.open_turn(chat).any(|pending| pending.re == *re)
    }

    /// The chats with a move of their head, or word of the user's stop,
    /// behind the open turn it took.
    fn stopped_behind(&self) -> BTreeSet<ChatId> {
        let model = &self.model;
        model
            .pending(&self.id)
            .filter_map(|behind| {
                let chat = behind.chat?;
                let opener = model.open_turn(&chat).next()?;
                let moved =
                    behind.request.moves_head() && opener.seq < behind.seq;
                let stops = moved || model.stops_turn(behind, opener);
                (stops && self.taken.contains(&opener.re)).then_some(chat)
            })
            .collect()
    }

    /// What its session says it can connect.
    fn connections(&self) -> ToClient {
        ToClient::Connections {
            state: self.connectable.clone(),
        }
    }

    /// Its usage is the cloud computer's: a cloud home's, unless it last
    /// woke without its computer.
    fn on_computer(&self) -> bool {
        self.kind == HomeKind::Cloud && !self.woke_without_computer
    }

    /// Whether it sets chats' efforts: a home with a newer release of
    /// `lexebot` to restart into is from before them.
    fn sets_effort(&self) -> bool {
        self.update.is_none()
    }

    /// Whether it checks a save's base: a home with a newer release of
    /// `lexebot` to restart into is from before that.
    fn checks_writes(&self) -> bool {
        self.update.is_none()
    }

    /// Its status, as `lexebot` says it: a cloud home woken without its
    /// computer serves no files.
    fn status(&self) -> ToClient {
        let runs = self.runs.iter().map(|(chat, state)| Run {
            chat: *chat,
            state: *state,
            error: None,
        });
        let no_computer =
            self.kind == HomeKind::Cloud && self.woke_without_computer;
        ToClient::Status {
            computer: self.computer,
            runs: runs.collect(),
            sandbox: self.sandbox.clone(),
            lexebot: None,
            update: self.update.clone(),
            halted: self.halted.clone(),
            disk: self.disk,
            changes_files: !no_computer,
            checks_writes: !no_computer && self.checks_writes(),
            watches_files: self.on_computer(),
            has_trash: self.on_computer(),
            sets_secret_uses: self.kind == HomeKind::Cloud,
            stops_through: true,
            sets_effort: self.sets_effort(),
            selects_model: self.selects_model,
            shares_files: self.shares_files && !no_computer,
            enforces_tee_only: self.enforces_tee_only,
            incognito: self.incognito.is_some(),
            no_computer,
            privacy_edit: None,
            reaches_outside_tee: false,
            // The laptop calls its provider directly. The cloud home's report
            // is the one `Verification::fake` keeps, as a session keeps it.
            enclaves: (self.kind != HomeKind::Cloud).then_some(Enclaves {
                models: EnclaveCheck::Direct,
                search: None,
            }),
        }
    }
}

/// The fake account as [`World::seed_homes`] makes it, with the ids its
/// chats are seeded by.
struct Seeded {
    world: World,
    /// The account's other device.
    other: WriterId,
    cloud: HomeId,
    laptop: HomeId,
}

/// Writes a seeded chat, one record after another, a few seconds apart.
struct Seeder<'a> {
    world: &'a mut World,
    home: HomeId,
    at: u64,
    chat: ChatId,
    /// The turn request open, which the next `ack` answers.
    turn: Option<RecordRef>,
    /// The last user node.
    user: NodeId,
    /// The last tool call, which `approve` answers.
    call: Option<NodeId>,
}

impl<'a> Seeder<'a> {
    fn new(world: &'a mut World, home: HomeId, at: u64) -> Self {
        let chat = world.next_id::<ChatId>();
        let user = world.next_id::<NodeId>();
        Self {
            world,
            home,
            at,
            chat,
            turn: None,
            user,
            call: None,
        }
    }

    /// A seeder that goes on with `chat`, at its head.
    fn of_chat(
        world: &'a mut World,
        home: HomeId,
        chat: ChatId,
        at: u64,
    ) -> Self {
        let user = world.next_id::<NodeId>();
        Self {
            world,
            home,
            at,
            chat,
            turn: None,
            user,
            call: None,
        }
    }

    fn write(&mut self, writer: WriterId, body: Body) -> RecordRef {
        self.at += 4_000;
        self.world.write(writer, self.at, body)
    }

    /// Writes `request` of the home, about the chat or, with `None`, about
    /// none.
    fn request(
        &mut self,
        writer: WriterId,
        chat: Option<ChatId>,
        request: Request,
    ) -> RecordRef {
        let body = Body::Request {
            home: self.home,
            chat,
            request,
            run: None,
            trial: None,
        };
        self.write(writer, body)
    }

    fn new_chat(&mut self, writer: WriterId, text: &str, title: &str) {
        let request = Request::NewChat {
            chat: self.chat,
            text: text.to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        let re = self.request(writer, None, request);
        self.open_chat(re, text, title);
    }

    /// Runs `routine`'s occurrence `at` in a new chat, as its home does.
    fn routine_run(&mut self, routine: Routine, at: u64, title: &str) {
        let home = self.home.into();
        let text = routine.prompt.clone();
        let request = Request::NewChat {
            chat: self.chat,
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
            home: self.home,
            chat: None,
            request,
            run: Some(RoutineRun {
                routine: routine.id,
                at,
            }),
            trial: None,
        };
        self.write(home, Body::Routine { routine, re: None });
        let re = self.write(home, body);
        self.open_chat(re, &text, title);
    }

    /// The chat that `re` asks for, titled `title`, with its user node.
    fn open_chat(&mut self, re: RecordRef, text: &str, title: &str) {
        let level = self.world.home(self.home).level();
        self.write(
            self.home.into(),
            Body::Chat {
                chat: self.chat,
                home: self.home,
                title: title.to_owned(),
                model: None,
                effort: None,
                level: Some(level),
                re: None,
            },
        );
        self.user_node(re, text, Vec::new());
    }

    fn send(&mut self, writer: WriterId, text: &str) {
        self.send_with(writer, text, Vec::new());
    }

    /// Sends `text` with `attachments`.
    fn send_with(
        &mut self,
        writer: WriterId,
        text: &str,
        attachments: Vec<BlobRef>,
    ) {
        let request = Request::Send {
            text: text.to_owned(),
            attachments: attachments.clone(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        let re = self.request(writer, Some(self.chat), request);
        self.user_node(re, text, attachments);
    }

    /// Sends what a Continue does.
    fn go_on(&mut self, writer: WriterId) {
        let request = Request::Send {
            text: CONTINUE.to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: true,
        };
        let re = self.request(writer, Some(self.chat), request);
        self.user_node(re, CONTINUE, Vec::new());
    }

    fn edit(&mut self, writer: WriterId, node: NodeId, text: &str) {
        let request = Request::Edit {
            node,
            text: text.to_owned(),
            attachments: Vec::new(),
            tz: None,
        };
        let re = self.request(writer, Some(self.chat), request);
        let parent = self.world.homes[&self.home].model.node(&node);
        let head = parent.and_then(|entry| entry.node.parent);
        self.write(
            self.home.into(),
            Body::Head {
                chat: self.chat,
                head,
                re: None,
            },
        );
        self.user_node(re, text, Vec::new());
    }

    fn user_node(
        &mut self,
        re: RecordRef,
        text: &str,
        attachments: Vec<BlobRef>,
    ) {
        self.turn = Some(re);
        self.user = self.node(Payload::User {
            text: text.to_owned(),
            attachments,
            author: re.writer,
            from: Some(re),
            tz: None,
        });
    }

    fn assistant(&mut self, reasoning: Option<&str>, text: &str) {
        self.node(Payload::Assistant {
            text: text.to_owned(),
            reasoning: reasoning.map(str::to_owned),
            model: ModelId::from(script::MODEL),
            usage: None,
        });
    }

    /// Likewise, as a response that used `usage`.
    fn assistant_using(
        &mut self,
        reasoning: Option<&str>,
        text: &str,
        usage: Usage,
    ) {
        self.node(Payload::Assistant {
            text: text.to_owned(),
            reasoning: reasoning.map(str::to_owned),
            model: ModelId::from(script::MODEL),
            usage: Some(usage),
        });
    }

    fn tool_call(
        &mut self,
        name: &str,
        input: &str,
        gate: Option<Gate>,
        reason: Option<GateReason>,
    ) -> String {
        let call = format!("call_{}", self.world.log.len());
        let id = self.node(Payload::ToolCall {
            call: call.clone(),
            name: name.to_owned(),
            input: input.to_owned(),
            gate,
            reason,
            preview: None,
        });
        self.call = Some(id);
        call
    }

    fn tool_result(&mut self, call: &str, text: &str, is_error: bool) {
        self.node(Payload::ToolResult {
            call: call.to_owned(),
            output: vec![Part::Text {
                text: text.to_owned(),
            }],
            is_error,
        });
    }

    fn approve(&mut self, writer: WriterId, allow: bool) {
        let call = self.call.expect("A call to approve");
        let request = Request::Approve {
            call,
            allow,
            sig: None,
        };
        let re = self.request(writer, Some(self.chat), request);
        let approval = Payload::Approval {
            call,
            allow,
            sig: None,
        };
        self.node_answering(approval, Some(re));
    }

    fn ack(&mut self, outcome: Outcome) {
        self.end_turn(outcome, false);
    }

    /// Ends the turn open with `outcome`, cut off at the model's limit if
    /// `cut`.
    fn end_turn(&mut self, outcome: Outcome, cut: bool) {
        let re = self.turn.take().expect("A turn to end");
        self.write(self.home.into(), Body::Ack { re, outcome, cut });
    }

    fn node(&mut self, payload: Payload) -> NodeId {
        self.node_answering(payload, None)
    }

    fn node_answering(
        &mut self,
        payload: Payload,
        re: Option<RecordRef>,
    ) -> NodeId {
        self.node_with(payload, re, None)
    }

    /// A node answering `re`, if it does, with the harness's entry
    /// `harness`.
    fn node_with(
        &mut self,
        payload: Payload,
        re: Option<RecordRef>,
        harness: Option<String>,
    ) -> NodeId {
        let id = NodeId::from_rng(&mut SysRng::new());
        let model = &self.world.homes[&self.home].model;
        let parent = model.chat(&self.chat).and_then(|chat| chat.head);
        let node = Node {
            id,
            chat: self.chat,
            parent,
            at: self.at + 4_000,
            re,
            payload,
            harness,
        };
        self.write(self.home.into(), Body::Node(node));
        id
    }
}

/// What the fake agent says and does.
mod script {
    use lexe_bot_core::{
        api::{ModelInfo, ModelPrice, ModelsResponse},
        browser::HandOver,
        enclave::PrivacyLevel,
        ids::{Effort, ModelId},
        log::{Connector, ConnectorTool, Grant, Node, Usage, model::Model},
        text,
    };
    use serde_json::{Map, Value, json};

    use super::EMAIL;
    use crate::connectors::helpers;

    /// The model the fake agent claims to be.
    pub(super) const MODEL: &str = "deepseek-v4.1-flash";

    /// The keyword of a test's texts, as `render-cost:math-inline`.
    pub(super) const RENDER_COST: &str = "render-cost:";

    /// A test's text `name`, sized to a long reply (16,384 tokens, at about
    /// 4 bytes each), to measure what drawing it costs. It ends with a
    /// paragraph that counts its units and bytes.
    pub(super) fn render_cost(name: &str) -> Option<String> {
        const SIZE: usize = 64 * 1024;
        // Room for the last paragraph.
        let body = SIZE - 80;
        let (text, units) = match name {
            "control" => ("Done.".to_owned(), 1),
            "warm" => (
                "A formula, $x^2 + y_{1}$, and code:\n\n```rust\nlet a = 1;\n```"
                    .to_owned(),
                2,
            ),
            "math-inline" => fill(body, " ", |i| format!("$x_{{{i}}}$")),
            "math-display" => fill(body, "\n\n", |i| format!("$$x_{{{i}}}$$")),
            "math-same" => fill(body, " ", |_| "$x_{1}$".to_owned()),
            "table-tall" => (table(1_000, 20), 20_000),
            "table-wide" => (table(20, 1_000), 20_000),
            "list" => fill(body, "\n", |_| "- a".to_owned()),
            "paragraphs" => fill(body, "\n\n", |_| "a".to_owned()),
            "links" => fill(body, " ", |i| format!("[a](https://a.io/{i})")),
            "bare-urls" => fill(body, " ", |i| format!("https://a.io/{i}")),
            "footnotes" => footnotes(body),
            "code-big" => code(body - 12),
            "code-coloured" => code(49_000),
            "code-blocks" => fill(body, "\n\n", |i| {
                format!("```rust\nlet a = {i};\n```")
            }),
            "code-spans" => fill(body, " ", |_| "`a`".to_owned()),
            "long-word" => ("a".repeat(body), 1),
            "long-code" => (format!("`{}`", "a".repeat(body - 2)), 1),
            "emphasis" => fill(body, " ", |i| {
                if i % 2 == 1 { "*a*" } else { "_a_" }.to_owned()
            }),
            "headings" => fill(body, "\n", |_| "# a".to_owned()),
            "prose" => prose(body),
            // Smaller texts, of 500 formulas, of 999 list items (with the
            // last paragraph, 1,000 blocks), and a table of 2,000 cells.
            "math-500" => (vec!["$x_{1}$"; 500].join(" "), 500),
            "list-999" => (vec!["- a"; 999].join("\n"), 999),
            "table-2000" => (table(99, 20), 2_000),
            // As many tables of 2,000 cells as fit, tall and wide.
            "tables-tall" => fill(body, "\n\n", |_| table(99, 20)),
            "tables-wide" => fill(body, "\n\n", |_| table(1, 1_000)),
            // An answer of about 1 KB, and the reply to a message whose own
            // text follows its name.
            "answer-1k" => prose(1_000),
            "user" => ("Your message came.".to_owned(), 1),
            _ => return None,
        };
        let len = text.len();
        Some(format!(
            "{text}\n\nEnd of {name}: {units} units, {len} bytes."
        ))
    }

    /// The bytes that a scene's `size` names: `150k` for 150,000, `1m` for
    /// 1,000,000.
    pub(super) fn size(size: &str) -> Option<usize> {
        let (n, unit) = match size.strip_suffix('k') {
            Some(n) => (n, 1_000),
            None => (size.strip_suffix('m')?, 1_000_000),
        };
        Some(n.parse::<usize>().ok()? * unit)
    }

    /// A person's message of `size` bytes: prose, or one unbroken line.
    pub(super) fn message(size: usize, prose: bool) -> String {
        if !prose {
            return "a".repeat(size);
        }
        let sentence =
            "The notes say what changed this week and what to do next. ";
        let paragraph = format!("{}\n\n", sentence.repeat(6).trim_end());
        let mut text = paragraph.repeat(size / paragraph.len() + 1);
        text.truncate(size);
        text
    }

    /// Paths, as `find` prints them, one a line, `size` bytes of them.
    pub(super) fn paths(size: usize) -> String {
        let mut paths = String::with_capacity(size + 100);
        for i in 0.. {
            if paths.len() >= size {
                break;
            }
            let package = i % 997;
            paths.push_str(&format!(
                "/home/agent/app/node_modules/package-{package:03}/dist/\
                 module-{i:07}.js\n"
            ));
        }
        paths.truncate(size);
        paths
    }

    /// `output` in the reads the shell tool streams it in: whole lines, at
    /// most 8 KiB a read.
    pub(super) fn reads(output: &str) -> Vec<&str> {
        const READ: usize = 8 * 1024;
        let mut reads = Vec::new();
        let mut rest = output;
        while !rest.is_empty() {
            let end = match rest.len() <= READ {
                true => rest.len(),
                false => rest[..READ].rfind('\n').map_or(READ, |at| at + 1),
            };
            let (read, after) = rest.split_at(end);
            reads.push(read);
            rest = after;
        }
        reads
    }

    /// What the shell tool keeps of `output` for the model: the last 2,000
    /// lines that fit in 50 KiB, and which they are.
    pub(super) fn tail(output: &str) -> String {
        let lines = output.lines().collect::<Vec<_>>();
        let (mut kept, mut bytes) = (0, 0);
        for line in lines.iter().rev() {
            if kept == 2_000 || bytes + line.len() + 1 > 50 * 1024 {
                break;
            }
            kept += 1;
            bytes += line.len() + 1;
        }
        let total = lines.len();
        let start = total - kept + 1;
        let tail = lines[total - kept..].join("\n");
        format!("{tail}\n\n[Showing lines {start}-{total} of {total}.]")
    }

    /// A mail search's result of about `size` bytes, as compact JSON.
    pub(super) fn mails(size: usize) -> String {
        let mut mails = Vec::new();
        let mut len = 0;
        for i in 0.. {
            let mail = json!({
                "id": format!("m{i:06}"),
                "thread": format!("t{:06}", i / 3),
                "date": "2026-11-17T09:14:00Z",
                "unread": i % 4 == 0,
                "from": { "untrusted": format!("Sender {i} <s{i}@example.com>") },
                "to": { "untrusted": "user@example.com" },
                "subject": { "untrusted": format!("Invoice {i} for November") },
                "snippet": {
                    "untrusted": "Please find attached the invoice for the \
                                  work done in November, payable within \
                                  thirty days. Thank you for your business."
                },
            });
            len += mail.to_string().len() + 1;
            if len > size {
                break;
            }
            mails.push(mail);
        }
        json!({ "account": "user@example.com", "mails": mails }).to_string()
    }

    /// A reply long enough to scroll what is before it out of view.
    pub(super) fn filler() -> String {
        let paragraphs = (1..=60).map(|i| {
            format!("Paragraph {i} of a reply that fills the screen.")
        });
        paragraphs.collect::<Vec<_>>().join("\n\n")
    }

    /// An answer of about 1 KB.
    pub(super) fn answer() -> String {
        prose(1_000).0
    }

    /// Units `unit(1)`, `unit(2)`, …, joined by `sep`, as many as fit in
    /// `size` bytes, and how many.
    fn fill(
        size: usize,
        sep: &str,
        unit: impl Fn(usize) -> String,
    ) -> (String, usize) {
        let mut text = String::new();
        let mut n = 0;
        loop {
            let next = unit(n + 1);
            let sep = if n == 0 { "" } else { sep };
            if text.len() + sep.len() + next.len() > size {
                return (text, n);
            }
            text.push_str(sep);
            text.push_str(&next);
            n += 1;
        }
    }

    /// A table of `rows` by `cols` cells of two digits.
    fn table(rows: usize, cols: usize) -> String {
        let line = |cell: &dyn Fn(usize) -> String| {
            let mut line = String::from("|");
            for c in 0..cols {
                line.push_str(&cell(c));
                line.push('|');
            }
            line
        };
        let mut text = line(&|_| "h".to_owned());
        text.push('\n');
        text.push_str(&line(&|_| "-".to_owned()));
        for r in 0..rows {
            text.push('\n');
            text.push_str(&line(&|c| format!("{:02}", (r * cols + c) % 100)));
        }
        text
    }

    /// Each note's reference in one paragraph, then the notes.
    fn footnotes(size: usize) -> (String, usize) {
        let (mut refs, mut notes) = (String::new(), String::new());
        let mut n = 0;
        loop {
            let i = n + 1;
            let r = format!("a[^{i}] ");
            let note = format!("\n\n[^{i}]: b");
            if refs.len() + notes.len() + r.len() + note.len() > size {
                return (format!("{}{notes}", refs.trim_end()), n);
            }
            refs.push_str(&r);
            notes.push_str(&note);
            n += 1;
        }
    }

    /// One block of Rust, its code at most `size` bytes, and its lines.
    fn code(size: usize) -> (String, usize) {
        let (code, lines) =
            fill(size, "\n", |i| format!("let x{i} = {i} + 1; // line {i}"));
        (format!("```rust\n{code}\n```"), lines)
    }

    /// Ordinary prose, as a long honest answer has it: sections of
    /// paragraphs, with a list, a table, a code block and a few formulas;
    /// and its paragraphs.
    fn prose(size: usize) -> (String, usize) {
        const WORDS: [&str; 40] = [
            "the", "agent", "reads", "your", "notes", "and", "writes", "a",
            "short", "summary", "of", "what", "changed", "since", "last",
            "week", "while", "it", "keeps", "each", "file", "on", "its",
            "computer", "so", "that", "only", "you", "can", "see", "them",
            "which", "means", "every", "report", "stays", "private", "with",
            "careful", "detail",
        ];
        const INLINE: [&str; 4] = [
            "$E = mc^2$",
            "$\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}$",
            "$a^2 + b^2 = c^2$",
            "$\\int_0^1 x^2\\,dx = \\frac{1}{3}$",
        ];
        let mut seed: u64 = 1;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % n
        };
        let mut text = String::new();
        let mut paragraphs = 0;
        loop {
            let mut block = String::new();
            if paragraphs % 8 == 0 {
                let section = paragraphs / 8 + 1;
                block.push_str(&format!("## Section {section}\n\n"));
            }
            for s in 0..3 + next(4) {
                let words = 8 + next(13);
                for w in 0..words {
                    let word = WORDS[next(WORDS.len())];
                    if w == 0 {
                        let mut chars = word.chars();
                        let first = chars.next().unwrap().to_ascii_uppercase();
                        block.push(first);
                        block.push_str(chars.as_str());
                    } else {
                        block.push(' ');
                        block.push_str(word);
                    }
                }
                if s == 1 && paragraphs % 10 == 5 {
                    let formula = INLINE[paragraphs / 10 % INLINE.len()];
                    block.push_str(&format!(", as {formula} says"));
                }
                block.push_str(". ");
            }
            let mut block = block.trim_end().to_owned();
            match paragraphs {
                3 => block.push_str(
                    "\n\n- Read the notes\n- Write the summary\n- Keep \
                     the files\n- Check the report\n- Send it to you",
                ),
                12 => {
                    block.push_str("\n\n| File | Size | Changed | Kept |\n");
                    block.push_str("|---|---:|---|---|");
                    for r in 1..=8 {
                        block.push_str(&format!(
                            "\n| notes-{r}.md | {} KB | day {r} | yes |",
                            r * 3
                        ));
                    }
                }
                20 => block
                    .push_str("\n\n$$\\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}$$"),
                28 => block.push_str(
                    "\n\n```python\ndef summary(notes):\n    \
                     return [n.title for n in notes if n.changed]\n```",
                ),
                _ => {}
            }
            let sep = if text.is_empty() { "" } else { "\n\n" };
            if text.len() + sep.len() + block.len() > size {
                return (text, paragraphs);
            }
            text.push_str(sep);
            text.push_str(&block);
            paragraphs += 1;
        }
    }

    pub(super) const REASONING: &str = "They want me to look into their \
                                       notes. I'll list the folder first, \
                                       then offer to save a summary.";

    /// What "Cloud"'s agent keeps from the chats it seeds, a note a line.
    pub(super) const CLOUD_MEMORY: &str = "Likes food and walking.\n\
                                           Visits Lisbon for three days in \
                                           March.";

    /// The notes "Work laptop"'s agent keeps, each with how many days ago it
    /// wrote it.
    pub(super) const LAPTOP_NOTES: [(u64, &str); 2] = [
        (9, "The weekly report starts from notes.md."),
        (
            5,
            "Weekly reports go to team@example.com, as bullet points.",
        ),
    ];

    /// "Cloud"'s memory in [`Scenario::MemoryUndated`].
    ///
    /// [`Scenario::MemoryUndated`]: super::Scenario::MemoryUndated
    pub(super) const UNDATED_MEMORY: &str = "Prefers short answers, with the reasons after.\n\
         Works from home on Tuesdays and Thursdays.\n\
         Is planning to repaint the kitchen in spring: pale green walls, white \
         cabinets, and the wooden counter stays. Two quotes came in above the \
         budget, so a third painter is to look at it on a weekday morning. \
         Wants a reminder the day before to move the plants, cover the stove \
         and open the windows.\n\
         Drinks tea with milk, never coffee.\n\
         Keeps recipes in ~/Documents/recipes.";

    /// "Cloud"'s memory in [`Scenario::MemoryFull`], a note a line: 8,000
    /// bytes without the line ends.
    ///
    /// [`Scenario::MemoryFull`]: super::Scenario::MemoryFull
    pub(super) const FULL_MEMORY: &str =
        include_str!("fake/texts/full-memory.txt");

    pub(super) const REMEMBERED_REPLY: &str = "Noted in my memory for our \
                                               next chats.";

    pub(super) const ABOUT_SET_REPLY: &str = "Done. I'll go by that in every \
                                              chat.";

    /// The input of a `set_about_user` call that `text` asks for, if any:
    /// what follows "call me", up to a comma, a stop or the line's end, as
    /// the name, and the word after "time zone" as the zone, each only if it
    /// is there.
    pub(super) fn about_user(text: &str) -> Option<Value> {
        let after = |key: &str| {
            let at = text.to_lowercase().find(key)? + key.len();
            text.get(at..)
        };
        let name = after("call me ").and_then(|rest| {
            let name = rest.split(['\n', ',', '.', '!', '?']).next()?.trim();
            (!name.is_empty()).then_some(name)
        });
        let tz = after("time zone ")
            .and_then(|rest| rest.split_whitespace().next())
            .map(|tz| tz.trim_end_matches(['.', '!', '?', ',']));
        let mut input = Map::new();
        if let Some(name) = name {
            input.insert("name".to_owned(), json!(name));
        }
        if let Some(tz) = tz {
            input.insert("time_zone".to_owned(), json!(tz));
        }
        (!input.is_empty()).then(|| Value::Object(input))
    }

    /// Why `remember` refuses while the settings turn memory off.
    pub(super) const MEMORY_OFF: &str = "Memory is turned off in the \
                                         settings, so nothing is kept for \
                                         later chats.";

    pub(super) const MEMORY_OFF_REPLY: &str = "I can't keep that for later: \
                                               memory is turned off in your \
                                               settings.";

    pub(super) const FIRST_REPLY: &str =
        "Let me look at what's in `~/notes` first.";

    /// What a routine's run replies in [`Scenario::RoutineReplied`].
    ///
    /// [`Scenario::RoutineReplied`]: super::Scenario::RoutineReplied
    pub(super) const MORNING_NOTE: &str = "Good morning. Three small \
                                           things for today: a glass of \
                                           water first, five minutes \
                                           outside, and the one task that \
                                           matters most before your mail.";

    /// The most responses of the model a turn takes, at which a home stops
    /// it.
    pub(super) const MOST_STEPS: u32 = 200;

    /// The steps of a turn that grinds at a task: each a thought, a command,
    /// what the command printed, and whether it failed.
    pub(super) const GRIND: [(&str, &str, &str, bool); GRIND_STEPS as usize] = [
        (
            "Count the words in each note first.",
            "wc -w ~/notes/*.md",
            "  212 ideas.md\n   48 todo.md\n  690 trip.md\n  950 total",
            false,
        ),
        (
            "Then the open items.",
            "grep -n TODO ~/notes/todo.md",
            "3:TODO book the tram tour\n7:TODO renew the passport",
            false,
        ),
        (
            "A script may tally them already.",
            "python3 ~/notes/tally.py",
            "python3: can't open file '/home/agent/notes/tally.py': [Errno 2] \
             No such file or directory",
            true,
        ),
        (
            "No script. See what the folder holds.",
            "ls ~/notes",
            "ideas.md\ntodo.md\ntrip.md",
            false,
        ),
        (
            "Read the list whole.",
            "cat ~/notes/todo.md",
            "- Groceries\n- TODO book the tram tour\n- Call the bank",
            false,
        ),
        (
            "Check how the notes changed.",
            "cd ~/notes && git log --oneline",
            "fatal: not a git repository (or any of the parent directories): \
             .git",
            true,
        ),
        (
            "Count the ideas instead.",
            "grep -c '^- ' ~/notes/ideas.md",
            "14",
            false,
        ),
        (
            "The trip note is the longest. Look at its start.",
            "head -3 ~/notes/trip.md",
            "# Lisbon\n\nThree days, mid-March.",
            false,
        ),
        (
            "Find each mention of Lisbon.",
            "grep -in lisbon ~/notes/trip.md",
            "1:# Lisbon\n9:The Lisbon card covers the trams",
            false,
        ),
        (
            "Put the to-dos in order.",
            "sort ~/notes/todo.md",
            "- Call the bank\n- Groceries\n- TODO book the tram tour",
            false,
        ),
        (
            "Lines per note.",
            "cd ~/notes && wc -l *.md",
            "  30 ideas.md\n   9 todo.md\n  88 trip.md\n 127 total",
            false,
        ),
        (
            "And the newest ideas.",
            "tail -3 ~/notes/ideas.md",
            "- A walking map\n- A tile workshop\n- Sunset at the castle",
            false,
        ),
    ];
    /// How many steps a turn that grinds takes, its bound.
    pub(super) const GRIND_STEPS: u32 = 12;

    pub(super) const LISTING: &str = "\
total 24
drwxr-xr-x  5 agent  staff   160 Nov 12 09:14 .
-rw-r--r--  1 agent  staff  1204 Nov 12 09:14 ideas.md
-rw-r--r--  1 agent  staff   311 Nov 11 18:02 todo.md
-rw-r--r--  1 agent  staff  4096 Nov 10 07:45 trip.md
";

    pub(super) const SECOND_REPLY: &str = "\
I found **3 notes**:

| File | Size | Changed |
|---|---:|---|
| `ideas.md` | 1.2 KB | today |
| `todo.md` | 311 B | yesterday |
| `trip.md` | 4.0 KB | Monday |

Your to-do list starts with:

```markdown
- [ ] Book flights
- [x] Renew passport
```

I can save a one-page summary of all three to `~/notes/summary.md`.";

    pub(super) const WROTE: &str = "Wrote 101 bytes to ~/notes/summary.md";

    pub(super) const SAVED_REPLY: &str = "\
Saved to [summary.md](~/notes/summary.md), in [notes](~/notes/). \
Ask me any time to change it.";

    pub(super) const DENIED_REPLY: &str = "Okay, I won't write the file.";

    /// Where the agent writes its page of slides. Its reply spells the same
    /// file from the home folder.
    pub(super) const SLIDES_PATH: &str = "./artifacts/plan.html";

    pub(super) const SLIDES: &str = "\
<!doctype html>
<title>Lisbon in March</title>
<h1>Lisbon in March</h1>
<p>Flights first, then the rest of the plan.</p>
";

    pub(super) const SLIDES_REPLY: &str =
        "Here are [your slides](~/artifacts/plan.html).";

    /// What the user asks in [`super::Scenario::FilesLinked`]'s chat, the
    /// command the agent runs for it, what that lists, and the reply, which
    /// links three files and a folder.
    pub(super) const LINKS_ASK: &str = "What do we have on Acme?";

    pub(super) const LINKS_COMMAND: &str = "ls ~/companies/acme ~/notes";

    pub(super) const LINKS_LISTED: &str = "\
/home/agent/companies/acme:
brief.md
log.md
open-questions.md
proposal.pdf

/home/agent/notes:
call-notes.txt
daily
drafts
interview.txt
latest
locked
requests.txt
summary.md
windows.txt
";

    pub(super) const LINKS_REPLY: &str = "\
Here's what we have on Acme:

- [The brief](~/companies/acme/brief.md): who they are and what they raised.
- [Open questions](~/companies/acme/open-questions.md) still to settle.
- [Your notes](~/notes/call-notes.txt) from the call with Raj Patel.

The log and the proposal are in [the Acme folder](~/companies/acme/) too.";

    pub(super) fn slides_call() -> String {
        json!({ "path": SLIDES_PATH, "content": SLIDES }).to_string()
    }

    pub(super) fn wrote_slides() -> String {
        let len = SLIDES.len();
        format!("Wrote {len} bytes to {SLIDES_PATH}")
    }

    /// What a home writes as the result of a call that a message moved
    /// past.
    pub(super) const NOT_APPROVED: &str =
        "Not run: the user sent a message instead of approving it.";

    pub(super) const ASK_REPLY: &str = "I'll order the blue shirt.";

    /// A message that gets a hand-over of the agent's browser.
    pub(super) const BROWSER_ASK: &str =
        "Order the blue mug from the shop in the browser";

    pub(super) const BROWSER_REPLY: &str =
        "I'll open the shop. You'll need to sign in there yourself.";

    /// A `browser_open` call's input, of the shop's sign-in page.
    pub(super) fn shop() -> String {
        json!({ "url": "https://shop.example/sign-in" }).to_string()
    }

    pub(super) const SHOP_OPENED: &str = "Opened shop.example: Sign in · Shop";

    /// What an incognito chat's turn says before it browses, what it reads, and
    /// what it says after.
    pub(super) const BROWSE_REPLY: &str = "I'll look at the shop's page.";
    pub(super) const SHOP_READ: &str = "shop.example: Sign in · Shop";
    pub(super) const BROWSED_REPLY: &str =
        "The shop shows nothing until you sign in.";

    pub(super) const SIGN_IN_ASK: &str = "Sign in to the shop for me";

    pub(super) const SIGN_IN_REPLY: &str =
        "I'll type your shop-password into the shop's sign-in page.";

    /// A `browser_open` call's input, of the shop's own sign-in site.
    pub(super) fn sign_in() -> String {
        json!({ "url": "https://accounts.shop.example/sign-in" }).to_string()
    }

    pub(super) const SIGN_IN_OPENED: &str =
        "Opened accounts.shop.example: Sign in · Shop";

    /// A `browser_type` call's input, which types the user's secret
    /// `shop-password` by its name into the shop's sign-in page.
    pub(super) fn typed_secret() -> String {
        json!({
            "ref": "e4",
            "element": "Password",
            "secret": "shop-password",
            "site": "accounts.shop.example",
        })
        .to_string()
    }

    pub(super) const SECRET_TYPED: &str =
        "Typed into Password: the secret shop-password, which you don't see.";

    /// A `browser_hand_over` call's input, of the shop's sign-in.
    pub(super) fn hand_over() -> String {
        json!({ "task": "Sign in to shop.example" }).to_string()
    }

    /// What a home's `browser_hand_over` says once it handed over.
    pub(super) const HANDED_OVER: &str =
        "Handed over. The user's answer comes as their next message.";

    /// Whether message `text` answers a hand-over: as done, or not.
    pub(super) fn hand_over_answer(text: &str) -> Option<bool> {
        match text.trim() {
            HandOver::DONE => Some(true),
            HandOver::COULD_NOT => Some(false),
            _ => None,
        }
    }

    /// What a `browser_read` of the page says once the user answered.
    pub(super) const PAGE_READ: &str = "shop.example: Your account · Shop";

    pub(super) const SIGNED_IN_REPLY: &str =
        "Thanks, you're signed in. I'll order the blue mug now.";

    pub(super) const NOT_SIGNED_IN_REPLY: &str =
        "No matter. I'll leave the order until you can sign in.";

    /// The sizes the fake asks to choose from.
    const SHIRT_SIZES: [&str; 3] = ["Small", "Medium", "Large"];

    /// An `ask_user` call's input, of which size of shirt.
    pub(super) fn question() -> String {
        json!({ "question": "Which size?", "options": SHIRT_SIZES }).to_string()
    }

    /// What a home's `ask_user` says once it asked.
    pub(super) const ASKED: &str =
        "Asked. The user's answer comes as their next message.";

    /// A turn that fumbles says this first.
    pub(super) const FUMBLE_REPLY: &str =
        "Let me find your size in your past orders.";

    /// The orders a turn that fumbles reads, each with what it says: three,
    /// and a fourth that isn't there.
    pub(super) const ORDERS: [(&str, Option<&str>); 4] = [
        ("orders/2026.md", Some("A T-shirt, Medium.")),
        ("orders/2025.md", Some("A hoodie, Large.")),
        ("orders/2024.md", Some("Two T-shirts, Medium.")),
        ("orders/2023.md", None),
    ];

    /// The questions of a shirt's size that a turn that fumbles asks first,
    /// each with its options, which `ask_user` refuses.
    pub(super) const FUMBLED_QUESTIONS: [(&str, &[&str]); 4] = [
        ("Which size?", &["Medium"]),
        ("What size this time?", &[]),
        (
            "Which size do you take?",
            &["XS", "S", "M", "L", "XL", "XXL", "XXXL"],
        ),
        ("Medium or Large?", &["Medium", "medium"]),
    ];

    /// The mugs the fake shows pictures of: each one's caption, and its
    /// color.
    pub(super) const MUGS: [(&str, [u8; 3]); 3] = [
        ("Blue enamel mug, 350 ml", [40, 90, 170]),
        ("Green stoneware mug, 400 ml", [60, 130, 80]),
        ("Red ceramic mug, 300 ml", [180, 60, 50]),
    ];

    /// A `show_pictures` call's input, of [`MUGS`]: the first with its
    /// page's link.
    pub(super) fn pictures() -> String {
        let pictures = MUGS.iter().zip(1..).map(|(&(caption, _), n)| {
            let url = format!("https://shop.example/mugs/{n}.jpg");
            match n {
                1 => json!({
                    "url": url,
                    "caption": caption,
                    "link": "https://shop.example/mugs/blue",
                }),
                _ => json!({ "url": url, "caption": caption }),
            }
        });
        json!({ "pictures": pictures.collect::<Vec<_>>() }).to_string()
    }

    /// What a home's `show_pictures` says once it showed all three.
    pub(super) const SHOWN: &str = r#"{"shown":[1,2,3]}"#;

    pub(super) const PICTURES_REPLY: &str =
        "Here are three mugs. The blue one is the largest.";

    /// A product the fake shows, with the color of its picture if it has
    /// one.
    pub(super) struct Product {
        pub name: &'static str,
        pub price: &'static str,
        pub shop: &'static str,
        pub note: &'static str,
        pub color: Option<[u8; 3]>,
    }

    /// The products the fake shows: the last with a name long enough to
    /// wrap.
    pub(super) const PRODUCTS: [Product; 4] = [
        Product {
            name: "Blue enamel mug, 350 ml",
            price: "$18.00",
            shop: "Mug Shop",
            note: "Enamel on steel, so it won't break if dropped",
            color: Some([40, 90, 170]),
        },
        Product {
            name: "Green stoneware mug, 400 ml",
            price: "$24.50",
            shop: "Clay & Co",
            note: "Made by hand; each glaze differs",
            color: Some([60, 130, 80]),
        },
        Product {
            name: "Red ceramic mug, 300 ml",
            price: "$12.00",
            shop: "Mug Shop",
            note: "The cheapest, and dishwasher safe",
            color: None,
        },
        Product {
            name: "Speckled stoneware camping mug with a lid and a wide \
                   handle, 500 ml",
            price: "€29.90",
            shop: "Outdoor Goods Europe",
            note: "Keeps a drink warm for an hour",
            color: Some([120, 110, 100]),
        },
    ];

    /// A `show_products` call's input, of [`PRODUCTS`].
    pub(super) fn products() -> String {
        let products = PRODUCTS.iter().zip(1..).map(|(product, n)| {
            let picture = product
                .color
                .map(|_| format!("https://shop.example/mugs/{n}.jpg"));
            json!({
                "name": product.name,
                "link": format!("https://shop.example/mugs/{n}"),
                "price": product.price,
                "shop": product.shop,
                "note": product.note,
                "picture": picture,
            })
        });
        json!({ "products": products.collect::<Vec<_>>() }).to_string()
    }

    /// What a home's `show_products` says once it showed the pictures of
    /// [`PRODUCTS`].
    pub(super) const PRODUCTS_SHOWN: &str = r#"{"shown":[1,2,4]}"#;

    pub(super) const PRODUCTS_REPLY: &str = "I would take the blue one: it costs less than the stoneware, and \
         won't break if dropped.";

    /// A place the fake shows, with the color of its picture.
    pub(super) struct Place {
        pub name: &'static str,
        pub kind: &'static str,
        pub address: &'static str,
        /// Out of 5, by "Rate It".
        pub score: f64,
        pub count: u32,
        pub hours: &'static str,
        pub note: &'static str,
        pub color: [u8; 3],
    }

    /// The places the fake shows: the last with a name long enough to wrap.
    pub(super) const PLACES: [Place; 6] = [
        Place {
            name: "Harbor Park Courts",
            kind: "Tennis courts",
            address: "12 Quay Street, Bayview",
            score: 4.6,
            count: 212,
            hours: "Lights until 10 PM",
            note: "Six lit courts, free to play",
            color: [60, 130, 80],
        },
        Place {
            name: "Elm Hollow Tennis Center",
            kind: "Tennis club",
            address: "480 Elm Hollow Road, Bayview",
            score: 4.3,
            count: 88,
            hours: "Open daily 7 AM to 10 PM",
            note: "Lit courts to book online by the hour",
            color: [40, 90, 170],
        },
        Place {
            name: "Marina Green Courts",
            kind: "Public tennis courts",
            address: "2 Seawall Drive, Bayview",
            score: 4.0,
            count: 64,
            hours: "Lights until 9 PM",
            note: "Four courts by the water, first come first served",
            color: [70, 150, 160],
        },
        Place {
            name: "Lakeside Racquet Club",
            kind: "Racquet club",
            address: "77 Lakeside Avenue, Millbrook",
            score: 4.8,
            count: 301,
            hours: "Mon to Fri 6 AM to 11 PM, Sat and Sun 7 AM to 9 PM",
            note: "Indoor and outdoor courts; guests play with a member",
            color: [170, 90, 40],
        },
        Place {
            name: "Cedar School Courts",
            kind: "School tennis courts",
            address: "150 Cedar Lane, Millbrook",
            score: 3.9,
            count: 27,
            hours: "Open to all after 6 PM; lights until 10 PM",
            note: "Free in the evening and at weekends",
            color: [120, 110, 100],
        },
        Place {
            name: "Northshore Community Park and Recreation Center Tennis \
                   Courts",
            kind: "Park",
            address: "9 Northshore Boulevard, Port Alder",
            score: 4.4,
            count: 1204,
            hours: "Lights until 10:30 PM",
            note: "Two lit courts beside a playground",
            color: [150, 60, 110],
        },
    ];

    /// A `show_places` call's input, of [`PLACES`]; or if `bare`, of the
    /// first's name alone.
    pub(super) fn places(bare: bool) -> String {
        if bare {
            return json!({ "places": [{ "name": PLACES[0].name }] })
                .to_string();
        }
        let places = PLACES.iter().zip(1..).map(|(place, n)| {
            json!({
                "name": place.name,
                "kind": place.kind,
                "address": place.address,
                "rating": {
                    "score": place.score,
                    "by": "Rate It",
                    "count": place.count,
                },
                "hours": place.hours,
                "note": place.note,
                "link": format!("https://rate.example/places/{n}"),
                "picture": format!("https://rate.example/photos/{n}.jpg"),
            })
        });
        json!({ "places": places.collect::<Vec<_>>() }).to_string()
    }

    pub(super) const PLACES_REPLY: &str = "Harbor Park Courts suits you best: its six courts are free, \
         and lit until 10 PM. Elm Hollow Tennis Center has lit courts \
         too, which you book by the hour.";

    /// A `show_order` call's input: an order of two mugs, at the stage
    /// `words` name, else out for delivery.
    pub(super) fn order(words: &str) -> String {
        let stages = [
            "ordered",
            "shipped",
            "out for delivery",
            "delivered",
            "delayed",
            "cancelled",
        ];
        let stage = stages.into_iter().find(|stage| words.contains(stage));
        let stage = stage.unwrap_or("out for delivery").replace(' ', "_");
        json!({
            "shop": "Mug Shop",
            "stage": stage,
            "items": [PRODUCTS[0].name, PRODUCTS[2].name],
            "number": "MS-10482",
            "total": "$30.00",
            "placed": "Dec 3",
            "carrier": "UPS",
            "tracking": "1Z999AA10123456784",
            "arrives": "Today by 8 pm",
            "link": "https://shop.example/orders/10482",
        })
        .to_string()
    }

    /// What a home's `show_order` says.
    pub(super) const ORDER_SHOWN: &str = "The user sees the order's card.";

    pub(super) const ORDER_REPLY: &str = "That is where it stands now.";

    /// The width and height of a card's made-up picture.
    pub(super) const CARD_PICTURE: (u32, u32) = (96, 96);

    /// A made-up picture of a mug: a PNG of `width` by `height` of a disc
    /// of `color` on a light background, darker at its foot. Its deflate
    /// blocks are stored, so nothing compresses it.
    pub(super) fn png(color: [u8; 3], (width, height): (u32, u32)) -> Vec<u8> {
        let shade = |c: u8, y: u32| {
            let c = u32::from(c) * (2 * height - y) / (2 * height);
            u8::try_from(c).expect("At most `c`")
        };
        let radius = width.min(height) / 3;
        let mut rows = Vec::new();
        for y in 0..height {
            // Each row starts with its filter: none.
            rows.push(0);
            for x in 0..width {
                let (dx, dy) = (x.abs_diff(width / 2), y.abs_diff(height / 2));
                let inside = dx * dx + dy * dy <= radius * radius;
                let pixel = match inside {
                    true => color.map(|c| shade(c, y)),
                    false => [240, 236, 228].map(|c| shade(c, y)),
                };
                rows.extend(pixel);
            }
        }

        // zlib: its header, stored blocks of at most 65,535 bytes, the last
        // marked, and the Adler-32 of the rows.
        let mut zlib = vec![0x78, 0x01];
        let mut blocks = rows.chunks(0xffff).peekable();
        while let Some(block) = blocks.next() {
            let len = u16::try_from(block.len()).expect("At most 65,535");
            zlib.push(u8::from(blocks.peek().is_none()));
            zlib.extend(len.to_le_bytes());
            zlib.extend((!len).to_le_bytes());
            zlib.extend(block);
        }
        let (a, b) = rows.iter().fold((1u32, 0u32), |(a, b), &byte| {
            let a = (a + u32::from(byte)) % 65_521;
            (a, (b + a) % 65_521)
        });
        zlib.extend(((b << 16) | a).to_be_bytes());

        // The chunks: 8-bit RGB of width by height, the data, the end.
        let [width, height] = [width, height].map(u32::to_be_bytes);
        let header = [&width[..], &height, &[8, 2, 0, 0, 0]].concat();
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        for (kind, data) in
            [(b"IHDR", header), (b"IDAT", zlib), (b"IEND", Vec::new())]
        {
            let len = u32::try_from(data.len()).expect("Small");
            png.extend(len.to_be_bytes());
            let start = png.len();
            png.extend(kind);
            png.extend(data);
            let crc = crc32(&png[start..]);
            png.extend(crc.to_be_bytes());
        }
        png
    }

    /// `png` with a header that claims 30,000 by 30,000 pixels, whose CRC
    /// is made anew, so that only the sizes lie.
    pub(super) fn lying(mut png: Vec<u8>) -> Vec<u8> {
        let side = 30_000_u32.to_be_bytes();
        png[16..24].copy_from_slice(&[side, side].concat());
        // IHDR's CRC covers its type and data, bytes 12 to 29.
        let crc = crc32(&png[12..29]);
        png[29..33].copy_from_slice(&crc.to_be_bytes());
        png
    }

    /// The CRC-32 that PNG's chunks end with, bit by bit.
    fn crc32(data: &[u8]) -> u32 {
        let crc = data.iter().fold(!0u32, |crc, &byte| {
            (0..8).fold(crc ^ u32::from(byte), |crc, _| match crc & 1 {
                1 => (crc >> 1) ^ 0xedb8_8320,
                _ => crc >> 1,
            })
        });
        !crc
    }

    /// The shirt size that message `text` is, if it is just one.
    pub(super) fn shirt_size(text: &str) -> Option<&'static str> {
        SHIRT_SIZES
            .into_iter()
            .find(|size| size.eq_ignore_ascii_case(text.trim()))
    }

    pub(super) const MOVED_ON_REPLY: &str = "Okay, leaving that. (The fake \
                                             agent says this to any message \
                                             sent while a call waits.)";

    /// The first reply in an account's first chat, which ends with one next
    /// step.
    pub(super) const FIRST_CHAT_REPLY: &str = "Done. (The fake agent says \
                                               this in place of an answer.)\
                                               \n\nShall I connect your \
                                               mail? I'd tell you each \
                                               morning what needs your \
                                               reply.";

    /// The next reply in an account's first chat, which asks the user's
    /// name.
    pub(super) const NAME_REPLY: &str = "Done again. What would you like me \
                                         to call you?";

    pub(super) const OFFER_ASK: &str =
        "Find the invoice Acme mailed me last week";

    pub(super) const OFFER_MAIL_REPLY: &str =
        "I can't see your mail yet. Connect it, and I'll look.";

    pub(super) const OFFER_WORK_ASK: &str =
        "Find the invoice Acme sent to my work address";

    pub(super) const OFFER_WORK_REPLY: &str =
        "I can't see your work mail yet. Connect it, and I'll look.";

    pub(super) const OFFER_WORK_WHY: &str =
        "To find Acme's invoice in your work mail";

    pub(super) const CONNECTOR_ASK: &str = "Did Hatch reply about the invoice?";

    pub(super) const CONNECTOR_OFFER_REPLY: &str = "Your mail is at HEY, which I can't reach yet. Connect it, and I'll \
         look.";

    pub(super) const CONNECTOR_WHY: &str =
        "To look for Hatch's reply in your HEY mail";

    pub(super) fn connector_fits_offer(
        model: &Model,
        call: &Node,
        input: &str,
        connector: &Connector,
    ) -> bool {
        let Some(offer) = helpers::offered(input) else {
            return false;
        };
        if offer.another.is_some() {
            let Some((id, name)) = helpers::bound_another(call) else {
                return false;
            };
            let Some(source) = model.connector(&id) else {
                return false;
            };
            return source.id != connector.id
                && source.home == connector.home
                && source.server == connector.server
                && source.listed == connector.listed
                && name == connector.name;
        }
        match offer.again {
            Some(again) => text::same_name(again.trim(), &connector.name),
            None =>
                offer.service.is_some() && offer.service == connector.listed,
        }
    }

    pub(super) const CONNECTOR_SEND_ASK: &str =
        "Thank Hatch for the invoice, from my HEY address";

    pub(super) const CONNECTOR_SEND_REPLY: &str =
        "I'll send Hatch a short thank-you from HEY.";

    /// The tool by which the agent calls a connector's tool.
    pub(super) const CALL_CONNECTOR_TOOL: &str = "call_connector_tool";
    /// HEY's tool that sends an email, which asks every time.
    pub(super) const SEND_MAIL: &str = "send_mail";
    /// HEY's tool that adds a to-do, which may be allowed always.
    pub(super) const ADD_TODO: &str = "add_todo";
    pub(super) const TODO_REPLY: &str = "I'll add it to your to-dos at HEY.";
    pub(super) const TODO_TITLE: &str = "Pay Hatch's invoice";
    pub(super) const TODO_ADDED: &str = "Added the to-do";
    pub(super) const TODO_ADDED_REPLY: &str =
        "It's on your to-dos at HEY: Pay Hatch's invoice.";
    pub(super) const SENT_REPLY: &str = "Sent. Hatch has your thanks.";

    /// What a call of a connector's tool with `input` returns once
    /// allowed, and the agent's reply after.
    pub(super) fn connector_result(
        input: &str,
    ) -> (&'static str, &'static str) {
        let input = serde_json::from_str::<Value>(input).ok();
        let tool = input.as_ref().and_then(|input| input["tool"].as_str());
        match tool {
            Some(SEND_MAIL) => ("Sent", SENT_REPLY),
            _ => (TODO_ADDED, TODO_ADDED_REPLY),
        }
    }

    /// The preview a home gives a call of `connector`'s tool `tool` with
    /// `arguments`: the two names, then each argument on a line.
    pub(super) fn connector_preview(
        connector: &Connector,
        tool: &ConnectorTool,
        arguments: &Value,
    ) -> String {
        let title = tool.title.as_deref().unwrap_or(&tool.name);
        let lines = arguments.as_object().into_iter().flatten();
        let lines = lines.map(|(name, value)| match value.as_str() {
            Some(text) => format!("\n{name}: {text}"),
            None => format!("\n{name}: {value}"),
        });
        let name = &connector.name;
        format!("{name} · {title}{}", lines.collect::<String>())
    }

    pub(super) const OFFER_CALENDAR_REPLY: &str =
        "I can't see your calendar yet. Connect it, and I'll look.";

    pub(super) const OFFER_FILES_REPLY: &str =
        "I can't see your files yet. Connect them, and I'll look.";

    pub(super) const OFFER_ADDS_REPLY: &str =
        "Only your calendar is connected. Add your mail, and I'll look.";

    pub(super) const OFFER_ADDS_WHY: &str =
        "To find Acme's invoice in user@example.com";

    /// What the fake agent says it will do with a connection of `kind`.
    pub(super) fn offer_why(kind: Grant) -> &'static str {
        match kind {
            Grant::Calendar => "To see what's on your calendar",
            Grant::Files => "To find the file you asked about",
            _ => "To find Acme's invoice in your mail",
        }
    }

    pub(super) const ALREADY_CONNECTED: &str = "Connected.";

    pub(super) const CONNECTED_REPLY: &str = "Thanks, it's connected. (The \
                                              fake agent reads none of it.)";

    pub(super) const NOT_NOW_REPLY: &str =
        "Alright, I'll do without it. Tell me when you'd like to connect it.";

    pub(super) const UNSANDBOXED_ASK: &str =
        "Put this week's notes together in ~/notes/summary.md";

    pub(super) const UNSANDBOXED_REPLY: &str =
        "I'll join the week's notes into one file.";

    pub(super) const UNSANDBOXED_COMMAND: &str =
        "cat ~/notes/week-47/*.md > ~/notes/summary.md";

    pub(super) const FILES_ASK: &str = "Save my Lisbon plan from Dropbox to \
                                        the computer, and put a copy in \
                                        Google Drive";

    /// A drawn photo of a mug, 240 by 320 pixels upright, stored turned a
    /// quarter to the left with EXIF orientation 6, as a phone's camera
    /// stores a photo taken upright.
    pub(super) const TURNED_MUG: &[u8] = include_bytes!("fake/turned-mug.jpg");

    pub(super) const PHOTOS_ASK: &str = "Help me find a mug for the office";

    pub(super) const PHOTOS_ASKED: &str = "Glad to. Send me a photo of one you \
                                           like, and any you are weighing up.";

    pub(super) const PHOTOS_MINE: &str = "This is the one I have at home";

    pub(super) const PHOTOS_MINE_REPLY: &str = "A plain grey mug with straight \
                                                sides. I'll look for the same \
                                                shape.";

    pub(super) const PHOTOS_THEIRS: &str = "Which of these three is closest? \
                                            Their sizes are in the file.";

    pub(super) const PHOTOS_THEIRS_REPLY: &str = "The green one: it is as \
                                                  plain as yours, and at 400 \
                                                  ml it holds a little more.";

    /// The file sent with [`PHOTOS_THEIRS`].
    pub(super) const SIZES: &str = "Blue: 350 ml\nGreen: 400 ml\nRed: 300 ml\n";

    pub(super) const FILES_TEXT: &str =
        "Day 1: the tram to Belém. Day 2: Sintra.";

    pub(super) const FILES_PATH: &str = "trips/lisbon.txt";

    pub(super) const FILES_REPLY: &str = "Saved it as trips/lisbon.txt, and \
                                          put a copy at the top of your \
                                          Google Drive.";

    pub(super) const LATE_ASK: &str = "Tell Sam I'm ten minutes late";

    pub(super) const LATE_REPLY: &str =
        "Sent Sam a note that you're ten minutes late.";

    pub(super) const CREATE_EVENT: &str = "create_event";

    pub(super) const UPDATE_EVENT: &str = "update_event";

    pub(super) const DELETE_EVENT: &str = "delete_event";

    /// A chat's call on an event of the user's calendar, which asks first.
    pub(super) struct EventCall {
        /// The chat's title.
        pub(super) title: &'static str,
        /// The message that gets the call.
        pub(super) ask: &'static str,
        /// What the agent says before the call.
        pub(super) reply: &'static str,
        pub(super) tool: &'static str,
        pub(super) input: String,
        /// What a home says the call will do.
        pub(super) preview: &'static str,
        /// The call's result, once allowed.
        pub(super) output: &'static str,
        /// The agent's reply to that result.
        pub(super) done: &'static str,
        /// The agent's reply to a call denied.
        pub(super) kept: &'static str,
    }

    impl EventCall {
        /// The call of `tool` with `input`, or else [`Self::change`].
        pub(super) fn of(tool: &str, input: &str) -> Self {
            [Self::add(), Self::change_silent(), Self::delete()]
                .into_iter()
                .find(|call| call.tool == tool && call.input == input)
                .unwrap_or_else(Self::change)
        }

        /// Adds an event that repeats, with each row that a new event's
        /// preview may have.
        pub(super) fn add() -> Self {
            let description = "Agenda, the budget for the first half, and who \
                               owns each launch. Bring last quarter's numbers \
                               and one risk you want to raise.";
            let input = json!({
                "title": "Planning offsite",
                "start": "2027-01-14T09:00",
                "end": "2027-01-14T12:30",
                "tz": "Pacific/Honolulu",
                "location": "Harbor Room, 4th floor",
                "description": description,
                "attendees": ["amy@example.com", "bo@example.com"],
                "repeat": {
                    "every": "week",
                    "interval": 2,
                    "until": "2027-03-25",
                },
            });
            Self {
                title: "Planning offsite",
                ask: "Add a planning offsite every other Thursday from \
                      January 14 until March 25, 9 to 12:30, in the Harbor \
                      Room, and invite Amy and Bo",
                reply: "I'll add it and invite them both.",
                tool: CREATE_EVENT,
                input: input.to_string(),
                preview: "\
“Planning offsite” · Thu, Jan 14, 2027, 9:00 AM – 12:30 PM
Note: Emails the 2 guests: amy@example.com, bo@example.com
Repeats: every 2 weeks on Thu, until Thu, Mar 25, 2027
Place: Harbor Room, 4th floor
Description: Agenda, the budget for the first half, and who owns each launch. Bring last quarter's numbers and one risk you want to raise.",
                output: r#"{"account":"user@example.com","created":{"id":"evt-planning-offsite"}}"#,
                done: "Added the planning offsite, and invited Amy and Bo.",
                kept: "Okay, I won't add the planning offsite.",
            }
        }

        /// Moves an event to another day and invites a guest.
        pub(super) fn change() -> Self {
            let guests =
                ["amy@example.com", "bo@example.com", "dee@example.com"];
            let input = json!({
                "id": "evt-project-sync",
                "notify": true,
                "start": "2026-12-21T15:00",
                "end": "2026-12-21T15:30",
                "attendees": guests,
            });
            Self {
                title: "Project sync",
                ask: "Move the project sync to Monday, same time, and invite \
                      Dee",
                reply: "I'll move it to Monday at 3:00 PM and invite Dee.",
                tool: UPDATE_EVENT,
                input: input.to_string(),
                preview: "\
“Project sync” · Fri, Dec 18, 2026, 3:00 PM
Note: Emails the 3 guests: amy@example.com, bo@example.com, dee@example.com
Time: Fri, Dec 18, 2026, 3:00 – 3:30 PM → Mon, Dec 21, 2026, 3:00 – 3:30 PM
Invites: dee@example.com",
                output: EVENT_CHANGED,
                done: "Moved the project sync to Monday at 3:00 PM, and \
                       invited Dee.",
                kept: "Okay, the project sync stays on Friday.",
            }
        }

        /// Moves an event within its day and emails none of its guests.
        pub(super) fn change_silent() -> Self {
            let input = json!({
                "id": "evt-project-sync",
                "notify": false,
                "start": "2026-12-18T16:00",
                "end": "2026-12-18T16:30",
            });
            Self {
                title: "Project sync, quietly",
                ask: "Move the project sync an hour later today, without \
                      telling anyone",
                reply: "I'll move it to 4:00 PM and email nobody.",
                tool: UPDATE_EVENT,
                input: input.to_string(),
                preview: "\
“Project sync” · Fri, Dec 18, 2026, 3:00 PM
Time: Fri, Dec 18, 2026, 3:00 – 3:30 PM → 4:00 – 4:30 PM
Doesn't email the 3 guests",
                output: EVENT_CHANGED,
                done: "Moved the project sync to 4:00 PM, and emailed nobody.",
                kept: "Okay, the project sync stays at 3:00 PM.",
            }
        }

        /// Deletes an event that repeats, with all its occurrences.
        pub(super) fn delete() -> Self {
            let input = json!({ "id": "evt-weekly-standup", "notify": true });
            Self {
                title: "Weekly standup",
                ask: "Cancel the weekly standup for good",
                reply: "I'll delete the whole series and tell the three \
                        guests.",
                tool: DELETE_EVENT,
                input: input.to_string(),
                preview: "\
“Weekly standup” · a repeating event, first on Mon, Oct 5, 2026, 9:30 AM
Note: Emails the 3 guests: amy@example.com, bo@example.com, cy@example.com
Deletes every occurrence",
                output: r#"{"account":"user@example.com","deleted":"evt-weekly-standup"}"#,
                done: "Deleted the weekly standup, and told its three guests.",
                kept: "Okay, the weekly standup stays.",
            }
        }
    }

    const EVENT_CHANGED: &str =
        r#"{"account":"user@example.com","changed":{"id":"evt-project-sync"}}"#;

    /// A message that gets a press that pays, in the agent's browser.
    pub(super) const ORDER_ASK: &str =
        "Buy me a USB-C cable for under $15 at shop.example";

    /// A `browser_open` call's input, of the cable's page at the shop.
    pub(super) fn cable() -> String {
        json!({ "url": "https://shop.example/usb-c-cable" }).to_string()
    }

    pub(super) const CABLE_OPENED: &str =
        "Opened shop.example: Anker USB-C cable · Shop";

    pub(super) const CABLE_REPLY: &str = "The shop has an Anker USB-C cable \
                                          for $11.99, with $1.02 tax and free \
                                          delivery on Tuesday: $13.01 in all, \
                                          on your Visa ending 4242.";

    /// What the press that places [`ORDER_ASK`]'s order settles.
    const ORDER_SETTLES: &str = "Anker USB-C cable, $13.01 total ($11.99 + \
                                 $1.02 tax), free delivery Tue, Visa ending \
                                 4242";

    /// The press that places [`ORDER_ASK`]'s order.
    pub(super) fn place_order() -> String {
        json!({
            "ref": "e12",
            "element": "Place your order",
            "pays": true,
            "settles": ORDER_SETTLES,
        })
        .to_string()
    }

    /// What a home says [`place_order`] will do, as lexebot writes it.
    pub(super) fn order_preview() -> String {
        let pressed = "“Place your order”";
        text::press_preview(pressed, "shop.example", None, ORDER_SETTLES)
    }

    pub(super) const ORDER_PLACED: &str = "Clicked button “Place your order”. \
                                           Went to shop.example: Order placed \
                                           · Shop";

    pub(super) const ORDER_PLACED_REPLY: &str = "Ordered: order 112-4471, \
                                                 $13.01 charged to your Visa \
                                                 ending 4242, arriving \
                                                 Tuesday.";

    pub(super) const ORDER_KEPT_REPLY: &str =
        "Okay, I didn't place the order. The cable is still in the cart.";

    pub(super) const QUICK_REPLY: &str = "Sure! Here is a quick answer, with \
                                         a [link](https://lexe.app) and some \
                                         `code`.";

    /// Three footnotes, with labels that aren't numbers: a bare link, a link
    /// with a title, and a line of prose with a link in it.
    pub(super) const FOOTNOTED_REPLY: &str = "\
March suits a first visit: days reach about 17 °C,[^ipma] and the summer \
crowds haven't come yet.[^visits] Pack a light rain jacket, though: it rains \
about one day in three.[^ipma][^rain]

[^ipma]: https://www.ipma.pt/en/oclima/normais.clima/1991-2020/lisboa/monthly-normals.html
[^visits]: [Turismo de Lisboa: visitors by month](https://www.visitlisboa.com/en/about-lisbon/visitor-statistics)
[^rain]: Days with at least 1 mm of rain, in the same normals. How they are \
counted: https://www.ipma.pt/en/oclima/normais.clima/";

    /// A link in the text, and a closing list of bare links, one of them
    /// long.
    pub(super) const SOURCES_REPLY: &str = "\
The tourism board's [events calendar](https://www.visitlisboa.com/en/events) \
lists what's on in March, and the trams keep their usual hours.

Sources:
- https://www.visitlisboa.com/en/events?month=2027-03&category=festivals-and-markets&sort=date
- https://en.wikipedia.org/wiki/Lisbon#Climate";

    /// Math of each kind, inline and display, between `$` and between
    /// brackets: one on lines of its own, one wider than a phone, one in
    /// colour, which a UI draws without it, one with a link, which a UI
    /// shows as written, and money beside them.
    pub(super) const MATH_REPLY: &str = r"The roots of \(ax^2 + bx + c = 0\) are

\[x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}\]

so for $a = 1$, $b = -3$ and $c = 2$ they are \(x_1 = 1\) and \(x_2 = 2\). Squares expand as

\[
\begin{aligned}
(a + b)^2 &= a^2 + 2ab + b^2 \\
(a - b)^2 &= a^2 - 2ab + b^2
\end{aligned}
\]

and a plan at $20 a month for \(n\) months costs $20n in all:

$$\sum_{k=1}^{n} 20 = 20n, \quad \int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}, \quad \sum_{n=1}^{\infty} \frac{1}{n^2} = \frac{\pi^2}{6}, \quad \prod_{p} \frac{1}{1 - p^{-s}} = \zeta(s)$$

In colour, \(\textcolor{red}{x + y}\) is drawn without it, and with a link, \(\href{https://a.example}{x}\) shows as written.";

    /// What the agent searches the web for before it plans the trip, each
    /// with the page it finds: its title and address.
    pub(super) const LISBON_SEARCHES: [(&str, &str, &str); 3] = [
        (
            "Lisbon weather in March",
            "Lisbon in March: weather and what to pack",
            "https://example.com/lisbon/march",
        ),
        (
            "where to eat in Alfama",
            "Where to eat in Alfama",
            "https://example.com/lisbon/alfama",
        ),
        (
            "walks in Lisbon",
            "Five walks through Lisbon",
            "https://example.com/lisbon/walks",
        ),
    ];

    /// A web search's result of the page at `url` titled `title`, framed as
    /// `lexebot` frames what comes from outside.
    pub(super) fn found(title: &str, url: &str) -> String {
        let page = json!({
            "title": { "untrusted": title },
            "url": { "untrusted": url },
        });
        json!({ "results": [page] }).to_string()
    }

    /// What each response of a "research" request used: the two that
    /// search, then the reply. The first reads the chat afresh, and each
    /// after it reads what came before from the provider's cache.
    pub(super) const RESEARCH_USAGE: [Usage; 3] = [
        Usage {
            input_tokens: 12_000,
            output_tokens: 150,
            cached_tokens: 0,
        },
        Usage {
            input_tokens: 14_000,
            output_tokens: 120,
            cached_tokens: 12_000,
        },
        Usage {
            input_tokens: 16_000,
            output_tokens: 600,
            cached_tokens: 14_000,
        },
    ];

    /// What a "mull" response used, its long thought a few credits of
    /// output.
    pub(super) const MULL_USAGE: Usage = Usage {
        input_tokens: 4_000,
        output_tokens: 2_500,
        cached_tokens: 3_000,
    };

    /// What a response cut off at the model's limit used, all of the limit.
    pub(super) const CUT_USAGE: Usage = Usage {
        input_tokens: 4_000,
        output_tokens: 32_768,
        cached_tokens: 3_000,
    };

    /// What the response before it used, which made a call.
    pub(super) const CUT_CALL_USAGE: Usage = Usage {
        input_tokens: 3_500,
        output_tokens: 80,
        cached_tokens: 3_000,
    };

    /// What a response that finished a cut one used. At [`MODEL`]'s price it
    /// costs, in whole credits, what the fake charges for any turn
    /// ([`World::TURN_MICRO`](super::World::TURN_MICRO)), so that the balance
    /// falls by what the reply says it cost.
    pub(super) const CONTINUED_USAGE: Usage = Usage {
        input_tokens: 5_000,
        output_tokens: 13_800,
        cached_tokens: 4_000,
    };

    /// Why a home's turn failed whose first response was cut off in its
    /// thought, as the home says it.
    pub(super) const CUT_UNANSWERED: &str = "\
The model reached its reply limit while thinking, so no answer came back. \
Try again.";

    pub(super) const CUT_PAGE_ASK: &str = "\
Write the launch plan for our candle shop as one long web page, with a \
section for each week";

    pub(super) const CUT_PAGE_THOUGHT: &str = "\
They want the whole plan on one page, a section for each week. I'll draft \
the text in full first, then turn it into the page.

Week 1, supplies: order the wax, the wicks and 200 jars, and book the \
photographer for the week after.

Week 2, pictures: photograph the six candles by the window in the morning, \
and write two lines for each. For Fig: \"Green and a little sweet, like the \
tree and not the jam.\" For Cedar: \"A dry wood, for the evening.\"

Week 3, the shop's page: it opens with the picture of all six, and under it \
the date, then a line that says";

    pub(super) const CUT_ANSWER_ASK: &str = "\
Sum up the launch plan for our candle shop, so that I can share it with the \
team";

    pub(super) const CUT_ANSWER_THOUGHT: &str =
        "The team needs the date, what happens before it, and who does what.";

    pub(super) const CUT_ANSWER_REPLY: &str = "\
## The launch in short

The shop opens on **Saturday, March 14**, with six candles and free delivery \
in town for the first week.

### Before the day

- **Ana** orders the wax and the jars by the end of January.
- **Ben** takes the pictures and writes two lines for each candle.
- **Everyone** tests the checkout on their own phone.

### On the day

The page goes live at nine. Ana packs the first orders as they come, and Ben \
answers the questions. If a candle sells out, we take it off the page and";

    pub(super) const CUT_NOTES_ASK: &str = "\
Read ~/launch/notes.md and write out what is still to do, step by step";

    pub(super) const CUT_NOTES_COMMAND: &str = "cat ~/launch/notes.md";

    pub(super) const CUT_NOTES: &str = "\
Opening: March 14
Wax and wicks: ordered
Jars: 120 of 200 here
Pictures: Fig and Cedar done, four to go
Checkout: not tested";

    pub(super) const CUT_NOTES_THOUGHT: &str = "\
Three things are open: the jars, the pictures and the checkout. I'll write \
each out in steps before I answer.

The jars: 80 are missing. Ask the supplier for a date, and if it is after \
March 7, open with four candles and not six.

The pictures: four to go, at two each morning, so two mornings. Clear the \
table by the window the evening before, set out the first two candles, and";

    /// The thought and the reply that go on from a response cut off in its
    /// `text`, or in its `thought` if it has no text: whichever broke off
    /// goes on in the middle of its sentence.
    pub(super) fn continuation(
        thought: Option<&str>,
        text: &str,
    ) -> (&'static str, &'static str) {
        match (thought, text) {
            (_, CUT_ANSWER_REPLY) =>
                (CONTINUED_ANSWER_THOUGHT, CONTINUED_ANSWER_REPLY),
            (_, CONTINUED_CUT_REPLY) =>
                (CONTINUED_AGAIN_THOUGHT, CONTINUED_AGAIN_REPLY),
            (Some(CUT_PAGE_THOUGHT), _) =>
                (CONTINUED_PAGE_THOUGHT, CONTINUED_PAGE_REPLY),
            (Some(CUT_NOTES_THOUGHT), _) =>
                (CONTINUED_NOTES_THOUGHT, CONTINUED_NOTES_REPLY),
            _ => (CONTINUED_THOUGHT, CONTINUED_REPLY),
        }
    }

    const CONTINUED_PAGE_THOUGHT: &str = "\
what they are: \"Six candles, poured by hand in our kitchen.\"

Week 4, the opening: one last test order on Friday, then the page goes live. \
That is every week, so now the page.";

    const CONTINUED_PAGE_REPLY: &str = "\
# Six candles by March 14

The launch plan for our candle shop, week by week.

## Week 1: supplies

Order the wax, the wicks and 200 jars, and book the photographer for the \
week after.

## Week 2: pictures

Photograph the six candles by the window in the morning, and write two lines \
for each.

## Week 3: the shop's page

It opens with the picture of all six, and under it the date and a line that \
says what they are.

## Week 4: the opening

Place one last test order on Friday. The page goes live on Saturday at nine.";

    const CONTINUED_ANSWER_THOUGHT: &str =
        "What we do when a candle sells out, then the week after.";

    const CONTINUED_ANSWER_REPLY: &str = "\
say under the others when it is back.

### The week after

- **Ana** counts the jars and pours more of the two that sold best.
- **Ben** asks everyone who ordered how their candle burns.

That is the whole plan: the day, what comes before it, and who does what.";

    /// The rest of [`CUT_ANSWER_REPLY`], cut off in its turn.
    pub(super) const CONTINUED_CUT_REPLY: &str = "\
say under the others when it is back.

### The week after

- **Ana** counts the jars and pours more of the two that sold best.
- **Ben** asks everyone who ordered how their candle burns, and";

    const CONTINUED_AGAIN_THOUGHT: &str =
        "Only what Ben does with the answers is left.";

    const CONTINUED_AGAIN_REPLY: &str = "\
puts the kindest answers on the page.

That is the whole plan: the day, what comes before it, and who does what.";

    const CONTINUED_NOTES_THOUGHT: &str = "\
photograph them before ten. The checkout: one test order from each phone. \
Now the steps.";

    const CONTINUED_NOTES_REPLY: &str = "\
Three things are still to do.

### The jars

1. Ask the supplier when the missing 80 come.
2. If that is after March 7, open with four candles and not six.

### The pictures

1. Clear the table by the window the evening before.
2. Photograph two candles in the morning, and the last two the morning after.

### The checkout

1. Place a test order from each phone.
2. Cancel it, and check that the money came back.";

    /// What goes on from any other response.
    const CONTINUED_THOUGHT: &str = "Only the end of it is left.";

    const CONTINUED_REPLY: &str = "and that was the last of it.";

    pub(super) const RESEARCH_REPLY: &str = "Lisbon is mild in March, with \
                                             some rain, and Alfama is the \
                                             place to eat.";

    pub(super) const LISBON_REASONING: &str = "March in Lisbon: mild, some \
                                              rain. Group the days by \
                                              neighborhood to keep the walks \
                                              short.";

    pub(super) const LISBON: &str = "\
## Three days in Lisbon

March is mild, around **17 °C**, and quieter than summer, so the walking is \
easy.

### Day 1: Alfama and the castle
- Morning: walk up to *Castelo de São Jorge* before the crowds.
- Lunch: grilled sardines in Alfama.
- Evening: fado in a small *casa de fados*.

### Day 2: Belém
1. Pastéis de Belém, early, while they're warm.
2. The Jerónimos Monastery.
3. Walk along the river to the MAAT.

### Day 3: Markets and viewpoints

| Stop | Why |
|---|---|
| Time Out Market | Many kitchens under one roof |
| Miradouro da Senhora do Monte | The best view at sunset |
| LX Factory | Books and coffee |

> Buy a *Viva Viagem* card for the trams and the metro.";

    pub(super) const TIDY_REASONING: &str = "Sorting by type: list the files, \
                                            group them by extension, and ask \
                                            before moving anything.";

    pub(super) const DOWNLOADS: &str = "\
invoice-october.pdf
invoice-november.pdf
IMG_2041.png
IMG_2042.png
screenshot.png
setup.dmg
notes.txt";

    pub(super) const TIDY_PLAN: &str = "\
There are 7 files. I'd sort them like this:

- `pdfs/`: the 2 invoices
- `images/`: the 3 pictures
- `installers/`: `setup.dmg`

`notes.txt` can stay where it is.";

    pub(super) const TIDY_DONE: &str = "Done. Your Downloads folder now has \
                                       `pdfs/`, `images/` and `installers/`.";

    pub(super) const REPORT_REASONING: &str = "Bullet points from notes.md, \
                                              then email it. Sending email \
                                              needs approval.";

    pub(super) const REPORT: &str = "\
**Weekly report**

- Shipped the new sign-in flow
- Fixed 12 bugs, 3 of them crashes
- Next week: the wallet's first screens

I'll email this to the team.";

    /// What a message asks the agent to read: the user's mail, calendar or
    /// files, if it names it.
    pub(super) fn wants(text: &str) -> Option<Grant> {
        if text.contains("mail") {
            Some(Grant::Mail)
        } else if text.contains("calendar") {
            Some(Grant::Calendar)
        } else if ["files", "drive", "dropbox"]
            .iter()
            .any(|w| text.contains(w))
        {
            Some(Grant::Files)
        } else {
            None
        }
    }

    /// The calls of [`World::files_moved`](super::World::files_moved)'s
    /// chat, each with its input and output.
    pub(super) fn files_moved() -> [(&'static str, String, String); 4] {
        let dropbox = &format!("{EMAIL} (Dropbox)");
        let google = &format!("{EMAIL} (Google)");
        let at = |account: &str, drive: &str| json!({ "account": account, "drive": drive });
        let file = json!({
            "id": "id:lisbon",
            "name": "Lisbon.txt",
            "kind": "file",
            "size": FILES_TEXT.len(),
            "place": "/Trips",
        });

        let search = json!({ "account": dropbox, "query": "Lisbon" });
        let mut found = at(dropbox, "Dropbox");
        found["items"] = json!([file]);
        let read = json!({ "account": dropbox, "id": "id:lisbon" });
        let mut text = at(dropbox, "Dropbox");
        text["file"] = file.clone();
        text["text"] = json!(FILES_TEXT);
        let save = json!({
            "account": dropbox,
            "id": "id:lisbon",
            "path": FILES_PATH,
        });
        let mut saved = at(dropbox, "Dropbox");
        saved["saved"] = json!(FILES_PATH);
        saved["file"] = file;
        saved["size"] = json!(FILES_TEXT.len());
        let upload = json!({ "account": google, "path": FILES_PATH });
        let mut uploaded = at(google, "Google Drive");
        uploaded["uploaded"] =
            json!({ "id": "f-lisbon", "name": "Lisbon.txt", "kind": "file" });
        [
            ("search_cloud_files", search, found),
            ("read_cloud_file", read, text),
            ("save_cloud_file", save, saved),
            ("upload_cloud_file", upload, uploaded),
        ]
        .map(|(name, input, output)| {
            (name, input.to_string(), output.to_string())
        })
    }

    /// The effect of [`files_moved`]'s upload.
    pub(super) fn files_uploaded() -> Value {
        json!({
            "account": format!("{EMAIL} (Google)"),
            "drive": "Google Drive",
            "name": "Lisbon.txt",
            "size": FILES_TEXT.len(),
            "id": "f-lisbon",
        })
    }

    /// The model that takes no effort.
    pub(super) const EFFORTLESS_MODEL: &str = "qwen3.5-coder";

    pub(super) const BAY: &str = "bay";

    /// The models the fake offers, each at its provider's list price for
    /// input, cached input and output, in micro-dollars per million tokens,
    /// and priced at 1.5 times that: the default, which is the cheapest,
    /// sees images and is the one a home on the free tier runs, two that
    /// cost about 3.4 and 9.8 times as much, and one without a price. Each
    /// takes the efforts its namesake does, and the last none.
    pub(super) fn models(with_bay: bool) -> ModelsResponse {
        let model =
            |id: &str, name: &str, list: Option<[u64; 3]>, efforts: &[&str]| {
                let price = |[input, cached, output]: [u64; 3]| ModelPrice {
                    input_micro: input,
                    output_micro: output,
                    cached_input_micro: Some(cached),
                };
                ModelInfo {
                    id: ModelId::from(id),
                    name: name.to_owned(),
                    list_price: list.map(price),
                    price: list
                        .map(|list| price(list.map(|micro| micro * 3 / 2))),
                    sees_images: id == MODEL,
                    efforts: efforts.iter().map(|&e| Effort::from(e)).collect(),
                    free: id == MODEL,
                    level: PrivacyLevel::Tee,
                }
            };
        let mut models = vec![
            model(
                MODEL,
                "DeepSeek V4.1 Flash 1214",
                Some([600_000, 10_000, 1_450_000]),
                &["none", "low", "high", "xhigh", "max"],
            ),
            model(
                "glm-5.3",
                "GLM 5.3",
                Some([1_800_000, 450_000, 5_750_000]),
                &["low", "high", "max"],
            ),
            model(
                "kimi-k3.1-pro",
                "Kimi K3.1 Pro",
                Some([4_000_000, 400_000, 20_000_000]),
                &["low", "high", "max"],
            ),
            model(EFFORTLESS_MODEL, "Qwen 3.5 Coder", None, &[]),
        ];
        if with_bay {
            let mut bay = model(
                BAY,
                "Bay Pro",
                Some([1_000_000, 200_000, 3_000_000]),
                &[],
            );
            bay.level = PrivacyLevel::Zdr;
            models.push(bay);
        }
        ModelsResponse {
            models,
            default: ModelId::from(MODEL),
            outside: Vec::new(),
        }
    }

    /// A shell call's input.
    pub(super) fn shell(command: &str) -> String {
        json!({ "command": command }).to_string()
    }

    /// What the agent writes to `~/notes/summary.md`, which "Cloud"'s
    /// files hold too.
    pub(super) const SUMMARY: &str = "# Summary\n\n- Ideas: a reading list, \
        and a garden plan\n- To do: book flights\n- Trip: Lisbon, in March\n";

    pub(super) fn summary_call() -> String {
        json!({ "path": "~/notes/summary.md", "content": SUMMARY }).to_string()
    }

    pub(super) fn tidy_call() -> String {
        shell(
            "cd ~/Downloads && mkdir -p pdfs images installers && mv *.pdf \
             pdfs/ && mv *.png images/ && mv *.dmg installers/",
        )
    }

    pub(super) fn email_call() -> String {
        let body = REPORT.lines().filter(|line| line.starts_with("- "));
        let body = body.collect::<Vec<_>>().join("\n");
        json!({
            "to": "team@example.com",
            "subject": "Weekly report",
            "body": body,
        })
        .to_string()
    }

    /// The mail to Sam of [`LATE_ASK`].
    pub(super) fn late_mail() -> String {
        json!({
            "to": ["sam@example.com"],
            "subject": "Running late",
            "text": "Hi Sam, I'm running ten minutes late. See you soon.",
        })
        .to_string()
    }

    pub(super) const MULLED_REPLY: &str = "Take the train. It is slower on paper, but you'd sit down once and \
         get up in the middle of town.";

    /// A long thought, to test one longer than its box.
    pub(super) fn long_thought() -> String {
        [
            "They want to know whether to fly or take the train for a weekend \
             away. I should compare the whole trip, door to door, and not \
             just the time in the air.",
            "The flight is an hour and ten minutes. That is the number people \
             remember, but it leaves most of the trip out.",
            "Getting to the airport takes about 45 minutes, and they'd want to \
             be there 90 minutes early. That is over two hours before the \
             plane moves.",
            "Then there's the other end: 20 minutes to leave the plane, maybe \
             a wait for a bag, and 40 minutes into town.",
            "So the flight is closer to four and a half hours, door to door.",
            "The train takes three hours and fifty minutes. The station is 15 \
             minutes away, and being there 15 minutes early is plenty.",
            "It also arrives in the middle of town, so there is nothing to \
             add at the other end but a short walk.",
            "That makes about four hours and twenty minutes. The two are \
             nearly the same, which is worth saying, as it's surprising.",
            "What about the price? The flight looks cheaper, but a bag costs \
             extra, and so does the ride from the airport. With those, they \
             come out about even.",
            "Delays could change this. A late train usually costs half an \
             hour. A cancelled flight can cost the evening, and on a weekend \
             trip an evening is a lot.",
            "Comfort matters too. On the train they could read, work or sleep \
             for nearly four hours in one seat. By plane the same time comes \
             in pieces, with queues between them.",
            "Is there a case for flying? If they had points to spend, or \
             lived next to the airport, yes. They haven't said either.",
            "I could ask, but the answer would rarely change the advice, so \
             it's better to give it now and say what would change it.",
            "Let me check the times once more. The plane: 45 minutes to the \
             airport, 90 to wait, 70 in the air, 20 to get off, 40 into town. \
             That is 265 minutes.",
            "The train: 15 minutes to the station, 15 to wait, 230 on the \
             way. That is 260 minutes. So they really are five minutes \
             apart.",
            "On the way home it's the same the other way round, except that a \
             Sunday evening airport is busier than a Sunday evening station.",
            "Luggage: a weekend bag goes on either for free if it's small. I \
             counted a paid bag above, so the flight could be a little \
             cheaper than I said. Not by enough to matter.",
            "Booking late changes the price of both. Trains sell out less \
             often, so they'd have longer to decide.",
            "Should I show a table? Two rows and four columns would be \
             tidy, but nobody asked for the numbers, and the answer is one \
             word long.",
            "I could offer the numbers if they want them. Then again, they \
             can just ask, and an offer makes a short answer longer.",
            "One more check: did they say where they're going? Only that it's \
             a weekend away. I'm taking the trip they described earlier, and \
             the advice holds for any of about that length.",
            "They asked a short question, so a short answer fits: the train, \
             and the one reason that decides it.",
        ]
        .join("\n\n")
    }

    /// A long reply, to test long messages.
    pub(super) fn long_reply() -> String {
        (1..=30)
            .map(|i| {
                format!(
                    "## Part {i}\n\nThis is part {i} of a long reply. It has \
                     a paragraph with **bold**, *italic* and `code`, a list, \
                     and a code block.\n\n- The first point of part {i}\n- \
                     The second point, a little longer, to wrap on a phone\n\n\
                     ```rust\nfn part_{i}() -> u32 {{\n    {i}\n}}\n```\n\n"
                )
            })
            .collect()
    }
}

mod helpers {
    use super::*;

    pub(super) fn account_number(
        account: &str,
    ) -> Result<AccountNumber, ErrorView> {
        account.parse::<AccountNumber>().map_err(|e| {
            ErrorView::new(ErrorKind::AccountNumber, e.to_string())
        })
    }

    /// The recovery code of `bytes`, as shown.
    pub(super) fn recovery_code(bytes: [u8; 16]) -> Secret {
        let code = RecoveryCode::new(secrecy::Secret::new(bytes)).to_text();
        Secret::new(code.expose_secret().clone())
    }

    /// `email` as the fake's server keeps it, trimmed and lowercased, or an
    /// error of `kind` if it isn't an email.
    pub(super) fn email(
        email: &str,
        kind: ErrorKind,
    ) -> Result<String, ErrorView> {
        Ok(check_email(email, kind)?.to_lowercase())
    }

    /// Whether `code`, as typed, is [`MAILED_CODE`]: case, spaces and
    /// dashes don't matter.
    pub(super) fn is_mailed_code(code: &str) -> bool {
        let bare = |code: &str| {
            code.chars()
                .filter(|c| !c.is_whitespace() && *c != '-')
                .map(|c| c.to_ascii_uppercase())
                .collect::<String>()
        };
        bare(code) == bare(MAILED_CODE)
    }

    /// Whether `routine` runs more than once.
    pub(super) fn repeats(routine: &Routine) -> bool {
        matches!(*routine.schedule, Schedule::Cron { .. })
    }

    /// Where `routine` posts, as the home whose log is `model` has it.
    pub(super) fn posts_to(model: &Model, routine: &Routine) -> RoutineChat {
        routine.posts_to(|chat| model.chat(chat).is_some())
    }

    /// A new chat's title, from its first message: the first few words of
    /// its first line, without the marks of its quotes, lists and emphasis
    /// ([`text::title_line`]).
    pub(super) fn title(text: &str) -> String {
        let plain = text::title_line(text.trim());
        let words = plain.split_whitespace().take(5).collect::<Vec<_>>();
        match words.is_empty() {
            true => "New chat".to_owned(),
            false => words.join(" "),
        }
    }

    /// `text` in pieces of about `len` bytes, cut after a space where one is
    /// near.
    pub(super) fn pieces(text: &str, len: usize) -> Vec<&str> {
        let mut pieces = Vec::new();
        let mut rest = text;
        while !rest.is_empty() {
            let mut end = len.min(rest.len());
            while !rest.is_char_boundary(end) {
                end += 1;
            }
            // Run on to the end of a word, unless it is long.
            let word_end = rest[end..]
                .find(char::is_whitespace)
                .map(|i| end + i + 1)
                .filter(|word_end| *word_end <= end + len)
                .unwrap_or(end);
            let mut cut = word_end.min(rest.len());
            while !rest.is_char_boundary(cut) {
                cut += 1;
            }
            let (piece, after) = rest.split_at(cut);
            pieces.push(piece);
            rest = after;
        }
        pieces
    }

    /// The note of `text` that the record at `seq` made at `at`, in unix
    /// milliseconds, as a home's agent reads it: a JSON object on one line,
    /// its dates as days in UTC.
    pub(super) fn note_object(seq: u64, at: u64, text: &str) -> String {
        /// The object's keys, in this order.
        #[derive(Serialize)]
        struct Note<'a> {
            id: String,
            recorded: &'a str,
            last_came_up: &'a str,
            text: &'a str,
        }

        let (year, month, day) = view::utc_date(at / 1000);
        let day = format!("{year}-{month:02}-{day:02}");
        let note = Note {
            id: note_id(seq),
            recorded: &day,
            last_came_up: &day,
            text,
        };
        let object = serde_json::to_string(&note).expect("Serializes");
        // As a home escapes it, so that no text closes a prompt's section.
        object.replace('<', "\\u003c")
    }

    /// The `id` by which a home's agent names the note that the record at
    /// `seq` made: `seq` in Crockford's base 32, in lower case.
    fn note_id(mut seq: u64) -> String {
        const DIGITS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

        let mut id = String::new();
        loop {
            id.insert(0, char::from(DIGITS[(seq % 32) as usize]));
            seq /= 32;
            if seq == 0 {
                return id;
            }
        }
    }

    /// Answers a desktop view's ask: the fake has no desktop to show.
    pub(super) fn no_desktop<T>(answer: DesktopAnswer<T>) {
        let why = "The fake has no desktop.".to_owned();
        let _ = answer.send(Err(DesktopFailure::Failed { why }));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod test {
    use std::{
        collections::HashMap,
        task,
        time::{SystemTime, UNIX_EPOCH},
    };

    use futures_util::StreamExt;
    use lexe_bot_core::log::MAX_ATTACHMENTS;
    use tokio::{
        runtime::Handle,
        time::{Instant, timeout},
    };

    use super::*;
    use crate::{
        client::Updates,
        intent::ConnectHow,
        platform::native::NativePlatform,
        secrets::{
            SecretChangeState, SecretFieldView, SecretUseView, SecretView,
        },
        update::Update,
        view::{
            AccountView, AppleRenewal, ApprovalMode, ApprovalState, Block,
            BlockContent, BotsView, ChangeAuthor, ChangeView, ChatSummary,
            ChatView, ConnectBy, ConnectState, ConnectableView,
            CreditEntryView, CreditHistoryView, CreditKind, CreditsView,
            DeletionState, DepositView, DrawnFrom, ErrorView, ExportParts,
            HomeUpdate, HomeView, MemoryEntryView, MemoryView, MissedView,
            ModelView, NotKeptReason, NoteList, NwcWallet, OfferState,
            OrderStage, OrderView, OutputPart, PayMethod, PayWith,
            PaymentState, PaymentView, PictureView, PlaceCardView,
            PlanStanding, PortalView, PreviewNote, PreviewRow, PreviewSubject,
            PreviewView, ProductView, RoutineChatView, RoutineView, RunView,
            SandboxView, ScheduleView, SearchView, SendMode, SendView,
            SessionView, SettingsView, ToolStatus, TurnOutcome, WaitingView,
            WalletKind, WalletStanding, WhyOut, credit_reason,
        },
    };

    mod browser;
    mod cost;
    mod credits_summary;
    mod cut;
    mod demo;
    mod desktop;
    mod efforts;
    mod files;
    mod first_chat;
    mod incognito;
    mod methods;
    mod privacy;
    mod render_cost;
    mod searches;
    mod settings;
    mod snapshots;
    #[cfg(feature = "tape")]
    mod tap;

    /// What a UI holds: the views, as it applies the updates.
    #[derive(Debug, Default, PartialEq)]
    struct Mirror {
        session: Option<SessionView>,
        chats: Vec<ChatSummary>,
        chat: Option<ChatView>,
        blocks: Vec<Block>,
        homes: Vec<HomeView>,
        credits: Option<CreditsView>,
        credit_history: Option<CreditHistoryView>,
        models: Vec<ModelView>,
        settings: Option<SettingsView>,
        routines: Vec<RoutineView>,
        bots: Option<BotsView>,
        search: SearchView,
    }

    /// A [`Mirror`] fed by a subscription, and what it was told once.
    struct Ui {
        mirror: Mirror,
        updates: Updates,
        composer: Option<(String, String, Vec<AttachmentView>)>,
        unsent: Option<(Option<String>, String, Vec<AttachmentView>)>,
        errors: Vec<ErrorView>,
    }

    impl Mirror {
        fn apply(&mut self, update: Update) {
            match update {
                Update::Session { session } => self.session = Some(session),
                Update::Chats { chats } => self.chats = chats,
                Update::Chat { chat } => {
                    let id = |chat: &Option<ChatView>| {
                        chat.as_ref().map(|chat| chat.id.clone())
                    };
                    if id(&chat) != id(&self.chat) {
                        self.blocks.clear();
                    }
                    self.chat = chat;
                }
                Update::Blocks { chat, keys, blocks } => {
                    assert_eq!(Some(&chat), self.chat.as_ref().map(|c| &c.id));
                    let keys = keys.unwrap_or_else(|| {
                        self.blocks.iter().map(|b| b.key.clone()).collect()
                    });
                    let mut by_key = self
                        .blocks
                        .drain(..)
                        .map(|block| (block.key.clone(), block))
                        .collect::<HashMap<_, _>>();
                    for block in blocks {
                        by_key.insert(block.key.clone(), block);
                    }
                    self.blocks = keys
                        .iter()
                        .map(|key| {
                            by_key.remove(key).expect("Each key's block")
                        })
                        .collect();
                }
                Update::Homes { homes } => self.homes = homes,
                Update::Credits { credits } => self.credits = credits,
                Update::CreditHistory { history } =>
                    self.credit_history = history,
                Update::Models { models } => self.models = models,
                Update::Settings { settings } => self.settings = settings,
                Update::Routines { routines } => self.routines = routines,
                Update::Bots { bots } => self.bots = bots,
                Update::Search { search } => self.search = search,
                Update::Composer { .. }
                | Update::Unsent { .. }
                | Update::PasswordChanged { .. }
                | Update::Error { .. } => unreachable!("Not a view"),
            }
        }

        /// A new subscriber's views.
        fn snapshot(client: &Client) -> Self {
            let mut updates = client.subscribe();
            let mut mirror = Self::default();
            let waker = task::Waker::noop();
            let mut cx = task::Context::from_waker(waker);
            while let task::Poll::Ready(Some(update)) =
                updates.poll_next_unpin(&mut cx)
            {
                mirror.apply(update);
            }
            mirror
        }
    }

    impl Ui {
        fn new(client: &Client) -> Self {
            Self {
                mirror: Mirror::default(),
                updates: client.subscribe(),
                composer: None,
                unsent: None,
                errors: Vec::new(),
            }
        }

        /// Applies updates, a change's at a time, until `done` holds of the
        /// views.
        async fn until(&mut self, what: &str, done: impl Fn(&Mirror) -> bool) {
            while !done(&self.mirror) {
                let next =
                    timeout(Duration::from_secs(600), self.updates.next());
                let update = next.await.unwrap_or_else(|_| panic!("No {what}"));
                self.apply(update.expect("The client lives"));
                // The rest of the change's updates, sent with it.
                self.drain();
            }
        }

        /// Applies the updates sent so far.
        fn drain(&mut self) {
            let waker = task::Waker::noop();
            let mut cx = task::Context::from_waker(waker);
            while let task::Poll::Ready(Some(update)) =
                self.updates.poll_next_unpin(&mut cx)
            {
                self.apply(update);
            }
        }

        fn apply(&mut self, update: Update) {
            // Every update survives JSON, as the web client takes it.
            let json = serde_json::to_string(&update).unwrap();
            let update = serde_json::from_str::<Update>(&json).unwrap();
            match update {
                Update::Composer {
                    chat,
                    text,
                    attachments,
                } => self.composer = Some((chat, text, attachments)),
                Update::Unsent {
                    chat,
                    text,
                    attachments,
                } => self.unsent = Some((chat, text, attachments)),
                Update::Error { error } => self.errors.push(error),
                Update::PasswordChanged { .. } => (),
                update => self.mirror.apply(update),
            }
        }
    }

    fn ready(mirror: &Mirror) -> bool {
        matches!(mirror.session, Some(SessionView::Ready { .. }))
    }

    /// Pairs this device with "Work laptop", and returns its id.
    async fn pair_laptop(client: &Client, ui: &mut Ui) -> String {
        let find = |m: &Mirror| {
            let laptop = m.homes.iter().find(|h| h.name == "Work laptop");
            laptop.expect("Seeded").clone()
        };
        let home = find(&ui.mirror).id;
        client.dispatch(Intent::Pair {
            home: home.clone(),
            code: Secret::new(PAIRING_CODE),
        });
        ui.until("paired", |m| {
            matches!(find(m).state, HomeState::Online { .. })
        })
        .await;
        home
    }

    fn sync_state(mirror: &Mirror) -> Option<SyncState> {
        match &mirror.session {
            Some(SessionView::Ready { account }) =>
                Some(account.sync.state.clone()),
            _ => None,
        }
    }

    fn signed_out_with(kind: ErrorKind) -> impl Fn(&Mirror) -> bool {
        move |mirror| match &mirror.session {
            Some(SessionView::SignedOut { error: Some(e), .. }) =>
                e.kind == kind,
            _ => false,
        }
    }

    /// Whether the session signed out refusing a sign-in with `message`.
    fn refused_sign_in(message: &str) -> impl Fn(&Mirror) -> bool {
        let refusal = Some(ErrorView::new(ErrorKind::BadLogin, message));
        move |mirror| match &mirror.session {
            Some(SessionView::SignedOut { error, .. }) => *error == refusal,
            _ => false,
        }
    }

    fn has(mirror: &Mirror, found: impl Fn(&BlockContent) -> bool) -> bool {
        mirror.blocks.iter().any(|block| found(&block.content))
    }

    fn finished_with(block: &BlockContent, text: &str) -> bool {
        match block {
            BlockContent::Assistant {
                markdown,
                streaming: false,
                ..
            } => serde_json::to_string(markdown).unwrap().contains(text),
            _ => false,
        }
    }

    fn payment(mirror: &Mirror) -> Option<&PaymentView> {
        mirror.credits.as_ref()?.payment.as_ref()
    }

    fn client(scenario: Scenario) -> Client {
        let platform = Arc::new(NativePlatform::new(Handle::current()));
        Client::fake(platform, scenario, Pays::Here, true)
    }

    /// Connects a new wallet, replacing none.
    fn connect(how: ConnectHow) -> Intent {
        Intent::ConnectWallet {
            how,
            replaces: None,
        }
    }

    fn sign_in(password: &str) -> Intent {
        Intent::SignIn {
            name: "1234 567 894".to_owned(),
            password: Secret::new(password),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn signs_in_locks_and_unlocks() {
        let client = client(Scenario::SignedOut);
        let mut ui = Ui::new(&client);
        ui.until("session", |m| m.session.is_some()).await;

        client.dispatch(Intent::SignIn {
            name: "123".to_owned(),
            password: Secret::new("x"),
        });
        ui.until("bad number", signed_out_with(ErrorKind::AccountNumber))
            .await;
        client.dispatch(sign_in(WRONG_PASSWORD));
        let refused = refused_sign_in("Wrong account number or password");
        ui.until("bad login", refused).await;

        client.dispatch(sign_in("correct horse"));
        ui.until("stretching", |m| {
            matches!(
                m.session,
                Some(SessionView::Working {
                    step: SessionStep::Stretching,
                    ..
                })
            )
        })
        .await;
        ui.until("ready", ready).await;
        let titles = ui.mirror.chats.iter().map(|chat| chat.title.as_str());
        assert_eq!(
            titles.collect::<Vec<_>>(),
            ["Weekly report", "Tidy Downloads", "Three days in Lisbon",]
        );
        // The credit, read a moment after the account opens.
        assert_eq!(ui.mirror.credits, None);
        ui.until("the credit", |m| m.credits.is_some()).await;
        let credits = ui.mirror.credits.as_ref().unwrap();
        assert_eq!(credits.balance_micro, 12_345_678);
        assert_eq!(credits.balance, "12,345 credits");

        client.dispatch(Intent::Lock);
        ui.until("locked", |m| {
            matches!(m.session, Some(SessionView::Locked { error: None, .. }))
        })
        .await;
        assert!(ui.mirror.chats.is_empty());
        client.dispatch(Intent::Unlock {
            password: Secret::new(WRONG_PASSWORD),
        });
        ui.until("wrong password", |m| {
            matches!(
                m.session,
                Some(SessionView::Locked { error: Some(_), .. })
            )
        })
        .await;
        client.dispatch(Intent::Unlock {
            password: Secret::new("correct horse"),
        });
        ui.until("unlocked", |m| ready(m) && m.chats.len() == 3)
            .await;
        assert_eq!(ui.mirror, Mirror::snapshot(&client));
    }

    #[tokio::test(start_paused = true)]
    async fn signs_up_with_a_recovery_code() {
        let client = client(Scenario::SignedOut);
        let mut ui = Ui::new(&client);
        client.dispatch(Intent::SignUp {
            password: Secret::new("password1"),
            email: None,
            invite: None,
        });
        ui.until("weak password", signed_out_with(ErrorKind::Password))
            .await;

        client.dispatch(Intent::SignUp {
            password: Secret::new("a long and unusual passphrase"),
            email: None,
            invite: None,
        });
        ui.until("code", |m| {
            matches!(m.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
        let Some(SessionView::RecoveryCode { code, .. }) = &ui.mirror.session
        else {
            unreachable!("Just matched");
        };
        RecoveryCode::from_text(code.expose()).unwrap();
        client.dispatch(Intent::RecoveryCodeSaved);
        ui.until("ready", ready).await;
        assert!(ui.mirror.chats.is_empty());
        assert_eq!(ui.mirror.homes.len(), 1);
    }

    fn awaiting(
        task: CodeTask,
        email: &str,
        error: Option<ErrorView>,
    ) -> impl Fn(&Mirror) -> bool {
        let email = email.to_owned();
        move |m| match &m.session {
            Some(SessionView::AwaitingCode {
                task: t,
                email: e,
                mail_kept: true,
                error: shown,
                password_needed: false,
                ..
            }) => *t == task && *e == email && *shown == error,
            _ => false,
        }
    }

    fn account(mirror: &Mirror) -> Option<&AccountView> {
        match &mirror.session {
            Some(SessionView::Ready { account }) => Some(account),
            _ => None,
        }
    }

    /// The account's email and its change, once ready.
    fn email_is(
        email: Option<&str>,
        change: Option<EmailChange>,
    ) -> impl Fn(&Mirror) -> bool {
        move |m| {
            account(m).is_some_and(|account| {
                account.email.as_deref() == email
                    && account.email_change == change
            })
        }
    }

    fn code(code: &str) -> Intent {
        let code = Secret::new(code);
        Intent::EnterCode {
            code,
            password: None,
        }
    }

    /// A sign-up with an email awaits the code mailed there: a wrong one
    /// is refused, and the right one, as typed, makes the account.
    #[tokio::test(start_paused = true)]
    async fn signs_up_with_a_mailed_code() {
        let client = client(Scenario::SignedOut);
        let mut ui = Ui::new(&client);
        let sign_up = |email: &str| Intent::SignUp {
            password: Secret::new("a long and unusual passphrase"),
            email: Some(email.to_owned()),
            invite: None,
        };
        client.dispatch(sign_up("not an email"));
        ui.until("not an email", signed_out_with(ErrorKind::Email))
            .await;
        client.dispatch(sign_up(" New@Example.com"));
        let task = CodeTask::SignUp;
        ui.until("awaiting", awaiting(task, NEW_EMAIL, None)).await;

        client.dispatch(code("8765-4321"));
        let bad_code = Some(ErrorView::bad_code());
        ui.until("wrong code", awaiting(task, NEW_EMAIL, bad_code))
            .await;
        client.dispatch(code(" 1234 5678 "));
        ui.until("code", |m| {
            matches!(
                &m.session,
                Some(SessionView::RecoveryCode { email: Some(email), .. })
                    if email == NEW_EMAIL
            )
        })
        .await;
        client.dispatch(Intent::RecoveryCodeSaved);
        ui.until("ready", email_is(Some(NEW_EMAIL), None)).await;
    }

    /// A sign-in by email awaits the code mailed there once the password is
    /// right, until the code is entered or given up on.
    #[tokio::test(start_paused = true)]
    async fn signs_in_with_a_mailed_code() {
        let client = client(Scenario::EmailNone);
        let mut ui = Ui::new(&client);
        ui.until("no email", email_is(None, None)).await;
        client.dispatch(Intent::SignOut);
        ui.until("signed out", |m| {
            matches!(m.session, Some(SessionView::SignedOut { .. }))
        })
        .await;
        let sign_in = |name: &str, password: &str| Intent::SignIn {
            name: name.to_owned(),
            password: Secret::new(password),
        };

        client.dispatch(sign_in("user@", "correct horse"));
        ui.until("not an email", signed_out_with(ErrorKind::AccountNumber))
            .await;
        client.dispatch(sign_in(EMAIL, WRONG_PASSWORD));
        let refused = refused_sign_in("Wrong email or password");
        ui.until("bad login", refused).await;
        client.dispatch(sign_in(EMAIL, "correct horse"));
        let task = CodeTask::SignIn;
        ui.until("awaiting", awaiting(task, EMAIL, None)).await;
        client.dispatch(Intent::CancelCode);
        ui.until("given up", |m| {
            matches!(
                m.session,
                Some(SessionView::SignedOut { error: None, .. })
            )
        })
        .await;

        client.dispatch(sign_in("User@Example.com", "correct horse"));
        ui.until("awaiting again", awaiting(task, EMAIL, None))
            .await;
        client.dispatch(code(MAILED_CODE));
        ui.until("ready", email_is(Some(EMAIL), None)).await;
        assert_eq!(ui.mirror.chats.len(), 3);
    }

    /// The scenarios that start awaiting a code: a wrong code shown, a
    /// spent one that only a new code replaces, and an address taken by
    /// the time its code is entered.
    #[tokio::test(start_paused = true)]
    async fn starts_awaiting_a_code() {
        let (sign_up, sign_in) = (CodeTask::SignUp, CodeTask::SignIn);
        let bad_code = || Some(ErrorView::bad_code());
        let client = client(Scenario::CodeSignUp);
        let mut ui = Ui::new(&client);
        ui.until("sign-up", awaiting(sign_up, NEW_EMAIL, None))
            .await;
        let client = self::client(Scenario::CodeSignIn);
        let mut ui = Ui::new(&client);
        ui.until("sign-in", awaiting(sign_in, EMAIL, None)).await;
        let client = self::client(Scenario::CodeWrong);
        let mut ui = Ui::new(&client);
        ui.until("wrong", awaiting(sign_in, EMAIL, bad_code()))
            .await;

        let client = self::client(Scenario::CodeSpent);
        let mut ui = Ui::new(&client);
        ui.until("spent", awaiting(sign_in, EMAIL, None)).await;
        client.dispatch(code(MAILED_CODE));
        ui.until("refused", awaiting(sign_in, EMAIL, bad_code()))
            .await;
        client.dispatch(Intent::ResendCode { password: None });
        ui.until("sent again", awaiting(sign_in, EMAIL, None)).await;
        client.dispatch(code(MAILED_CODE));
        ui.until("ready", ready).await;

        let client = self::client(Scenario::EmailTaken);
        let mut ui = Ui::new(&client);
        ui.until("taken", awaiting(sign_up, NEW_EMAIL, None)).await;
        client.dispatch(code(MAILED_CODE));
        ui.until("refused", |m| {
            matches!(
                &m.session,
                Some(SessionView::SignedOut { error: Some(e), .. })
                    if *e == ErrorView::email_taken()
            )
        })
        .await;
    }

    /// `resend_code` mails the code again once, then is refused. Each
    /// refusal ends with an update that shows it, even one the same as the
    /// last: the error clears while the code is asked for.
    #[tokio::test(start_paused = true)]
    async fn refuses_a_code_mailed_again_twice() {
        let task = CodeTask::SignIn;
        let refused = || Some(Ctx::too_many_codes());
        let client = client(Scenario::CodeSignIn);
        let mut ui = Ui::new(&client);
        ui.until("awaiting", awaiting(task, EMAIL, None)).await;
        client.dispatch(Intent::ResendCode { password: None });
        // Mailed again, which shows nothing new.
        tokio::time::sleep(Ctx::LATENCY * 2).await;

        client.dispatch(Intent::ResendCode { password: None });
        ui.until("refused", awaiting(task, EMAIL, refused())).await;
        client.dispatch(Intent::ResendCode { password: None });
        ui.until("cleared", awaiting(task, EMAIL, None)).await;
        ui.until("refused again", awaiting(task, EMAIL, refused()))
            .await;
    }

    /// The email is set by the code mailed to it, one change at a time, and
    /// removed, each with the password. A refusal shows until it is
    /// dismissed.
    #[tokio::test(start_paused = true)]
    async fn sets_and_removes_the_email() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", email_is(Some(EMAIL), None)).await;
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
        let refused = |kind| {
            move |m: &Mirror| {
                account(m).is_some_and(|account| {
                    matches!(
                        &account.email_change,
                        Some(EmailChange::Refused { error }) if error.kind == kind
                    )
                })
            }
        };
        let awaiting = |error: Option<ErrorView>| {
            let change = EmailChange::AwaitingCode {
                email: NEW_EMAIL.to_owned(),
                mail_kept: true,
                error,
            };
            email_is(Some(EMAIL), Some(change))
        };

        client.dispatch(set("not an email"));
        ui.until("not an email", refused(ErrorKind::Email)).await;
        client.dispatch(Intent::CancelEmailChange);
        ui.until("dismissed", email_is(Some(EMAIL), None)).await;
        client.dispatch(set(EMAIL));
        ui.until("the same", refused(ErrorKind::Email)).await;

        // A second change, while one is sent, is dropped.
        client.dispatch(set(NEW_EMAIL));
        client.dispatch(set("other@example.com"));
        ui.until("sending", email_is(Some(EMAIL), Some(EmailChange::Sending)))
            .await;
        ui.until("awaiting", awaiting(None)).await;
        client.dispatch(confirm("8765-4321", "correct horse"));
        ui.until("wrong code", awaiting(Some(ErrorView::bad_code())))
            .await;
        client.dispatch(Intent::ResendEmailCode);
        ui.until("sent again", awaiting(None)).await;
        client.dispatch(confirm(MAILED_CODE, WRONG_PASSWORD));
        let wrong = ErrorView::new(ErrorKind::BadLogin, "Wrong password");
        ui.until("wrong password", awaiting(Some(wrong))).await;
        client.dispatch(confirm(MAILED_CODE, "correct horse"));
        ui.until("set", email_is(Some(NEW_EMAIL), None)).await;

        client.dispatch(remove(WRONG_PASSWORD));
        ui.until("refused", refused(ErrorKind::BadLogin)).await;
        client.dispatch(remove("correct horse"));
        let removing = Some(EmailChange::Removing);
        ui.until("removing", email_is(Some(NEW_EMAIL), removing))
            .await;
        ui.until("removed", email_is(None, None)).await;
        // With no email, there is none to remove.
        client.dispatch(remove("correct horse"));
        let now = Mirror::snapshot(&client);
        assert_eq!(account(&now).unwrap().email_change, None);
    }

    /// The scenarios of the email in Settings: none, a code awaited for a
    /// new one, each change refused, and an address taken by the time its
    /// code is entered.
    #[tokio::test(start_paused = true)]
    async fn starts_with_an_email_change() {
        let awaiting = EmailChange::AwaitingCode {
            email: NEW_EMAIL.to_owned(),
            mail_kept: true,
            error: None,
        };
        let client = client(Scenario::EmailAdding);
        let mut ui = Ui::new(&client);
        ui.until("adding", email_is(None, Some(awaiting.clone())))
            .await;
        let client = self::client(Scenario::EmailChanging);
        let mut ui = Ui::new(&client);
        ui.until("changing", email_is(Some(EMAIL), Some(awaiting)))
            .await;

        let refused = |kind| {
            move |m: &Mirror| {
                account(m).is_some_and(|account| {
                    matches!(
                        &account.email_change,
                        Some(EmailChange::Refused { error }) if error.kind == kind
                    )
                })
            }
        };
        let client = self::client(Scenario::EmailRefused);
        let mut ui = Ui::new(&client);
        ui.until("ready", email_is(Some(EMAIL), None)).await;
        client.dispatch(Intent::SetEmail {
            email: NEW_EMAIL.to_owned(),
        });
        ui.until("rate limited", refused(ErrorKind::RateLimited))
            .await;
        client.dispatch(Intent::RemoveEmail {
            password: Secret::new("correct horse"),
        });
        ui.until("unreachable", refused(ErrorKind::Network)).await;

        // Signed in to set an email, the address is taken too.
        let client = self::client(Scenario::EmailTaken);
        let mut ui = Ui::new(&client);
        ui.until("awaiting", |m| m.session.is_some()).await;
        client.dispatch(Intent::CancelCode);
        client.dispatch(sign_in("correct horse"));
        ui.until("ready", ready).await;
        client.dispatch(Intent::SetEmail {
            email: "other@example.com".to_owned(),
        });
        ui.until("awaiting", |m| {
            account(m).is_some_and(|account| {
                matches!(
                    account.email_change,
                    Some(EmailChange::AwaitingCode { .. })
                )
            })
        })
        .await;
        client.dispatch(Intent::ConfirmEmail {
            code: Secret::new(MAILED_CODE),
            password: Secret::new("correct horse"),
        });
        ui.until("taken", |m| {
            account(m).is_some_and(|account| {
                matches!(
                    &account.email_change,
                    Some(EmailChange::Refused { error })
                        if *error == ErrorView::email_taken()
                )
            })
        })
        .await;
    }

    /// The account's email is refused in its scenario, until a new one is
    /// set.
    #[tokio::test(start_paused = true)]
    async fn starts_with_an_email_undeliverable() {
        let shows = |email: &'static str, refused: bool| {
            move |m: &Mirror| {
                account(m).is_some_and(|account| {
                    account.email.as_deref() == Some(email)
                        && account.email_refused == refused
                })
            }
        };
        let client = client(Scenario::EmailUndeliverable);
        let mut ui = Ui::new(&client);
        ui.until("refused", shows(EMAIL, true)).await;

        client.dispatch(Intent::SetEmail {
            email: NEW_EMAIL.to_owned(),
        });
        ui.until("awaiting", |m| {
            account(m).is_some_and(|account| {
                matches!(
                    account.email_change,
                    Some(EmailChange::AwaitingCode { .. })
                )
            })
        })
        .await;
        client.dispatch(Intent::ConfirmEmail {
            code: Secret::new(MAILED_CODE),
            password: Secret::new("correct horse"),
        });
        ui.until("set", shows(NEW_EMAIL, false)).await;
    }

    /// The fake is the same each run: its homes and chats, and a new
    /// account's recovery code, number and home, so that a screen of it is
    /// too.
    #[tokio::test(start_paused = true)]
    async fn is_the_same_each_run() {
        let seeded = async || {
            let client = client(Scenario::SignedIn);
            let mut ui = Ui::new(&client);
            ui.until("ready", ready).await;
            let homes = ui.mirror.homes.iter().map(|h| h.id.clone());
            let chats = ui.mirror.chats.iter().map(|c| c.id.clone());
            (homes.collect::<Vec<_>>(), chats.collect::<Vec<_>>())
        };
        assert_eq!(seeded().await, seeded().await);

        let new = async || {
            let client = client(Scenario::SignedOut);
            let mut ui = Ui::new(&client);
            client.dispatch(Intent::SignUp {
                password: Secret::new("a long and unusual passphrase"),
                email: None,
                invite: None,
            });
            ui.until("code", |m| {
                matches!(m.session, Some(SessionView::RecoveryCode { .. }))
            })
            .await;
            let Some(SessionView::RecoveryCode { code, .. }) =
                ui.mirror.session.clone()
            else {
                unreachable!("Just matched");
            };
            client.dispatch(Intent::RecoveryCodeSaved);
            ui.until("ready", ready).await;
            let Some(SessionView::Ready { account }) =
                ui.mirror.session.clone()
            else {
                unreachable!("Just matched");
            };
            let home = ui.mirror.homes[0].id.clone();
            (code, account.number, home)
        };
        assert_eq!(new().await, new().await);
    }

    /// Deleting the account stretches, asks, then signs out, saying so. A
    /// wrong password, or a payment under way, leaves it ready, saying why
    /// until dismissed. Deleted elsewhere, a ready account signs out.
    #[tokio::test(start_paused = true)]
    async fn deletes_the_account() {
        let deletion = |m: &Mirror| match &m.session {
            Some(SessionView::Ready { account }) => account.deletion.clone(),
            _ => None,
        };
        let refused = |error| Some(AccountDeletion::Refused { error });
        let signed_out = |notice: ErrorView| {
            let session = SessionView::SignedOut {
                error: Some(notice),
                sign_up_unfinished: false,
                keep_unlocked: None,
            };
            move |m: &Mirror| m.session.as_ref() == Some(&session)
        };
        let delete = |password: &str| Intent::DeleteAccount {
            password: Secret::new(password),
        };

        let signed_in = client(Scenario::SignedIn);
        let mut ui = Ui::new(&signed_in);
        ui.until("ready", ready).await;
        signed_in.dispatch(delete(WRONG_PASSWORD));
        let wrong = ErrorView::new(ErrorKind::BadLogin, "Wrong password");
        let wrong = refused(wrong);
        ui.until("wrong", |m| deletion(m) == wrong).await;
        signed_in.dispatch(Intent::DismissAccountDeletion);
        ui.until("dismissed", |m| ready(m) && deletion(m).is_none())
            .await;
        signed_in.dispatch(delete("any password"));
        let at = |at| move |m: &Mirror| deletion(m).as_ref() == Some(&at);
        ui.until("stretching", at(AccountDeletion::Stretching))
            .await;
        ui.until("deleting", at(AccountDeletion::Deleting)).await;
        let deleted = signed_out(ErrorView::account_deleted_here(&[]));
        ui.until("deleted", deleted).await;

        let pending = client(Scenario::DeletePaymentPending);
        let mut ui = Ui::new(&pending);
        ui.until("ready", ready).await;
        pending.dispatch(delete("any password"));
        let refusal = refused(ErrorView::payment_pending());
        ui.until("a payment", |m| deletion(m) == refusal).await;

        let elsewhere = client(Scenario::DeletedElsewhere);
        let mut ui = Ui::new(&elsewhere);
        ui.until("ready", ready).await;
        let deleted = signed_out(ErrorView::account_deleted());
        ui.until("deleted elsewhere", deleted).await;

        let elsewhere = client(Scenario::ResetElsewhere);
        let mut ui = Ui::new(&elsewhere);
        ui.until("ready", ready).await;
        let reset = signed_out_with(ErrorKind::AccountReset);
        ui.until("reset elsewhere", reset).await;
    }

    /// The reset by email, by the fake's fixed tokens: asking for the mail,
    /// links that are good or dead, a renewal stopped, and resets that fail,
    /// lose their first answer, and go through to a new recovery code for
    /// the same account number and email, which an account had none of
    /// before has after.
    #[tokio::test(start_paused = true)]
    async fn resets_by_mailed_links() {
        let signed_in = client(Scenario::SignedIn);
        let mut ui = Ui::new(&signed_in);
        ui.until("ready", ready).await;
        let Some(SessionView::Ready { account }) = ui.mirror.session.clone()
        else {
            unreachable!("Just ready");
        };
        let kind = |e: ErrorView| e.kind;
        let ask = |email: &str| signed_in.ask_reset(email.to_owned());
        assert_eq!(ask("someone@example.com").await, Ok(()));
        assert_eq!(ask("someone").await.map_err(kind), Err(ErrorKind::Email));

        let look = |token: &str| signed_in.look_at_link(Secret::new(token));
        let link = look(RESET_LINK).await.unwrap();
        assert_eq!(link.purpose, LinkPurpose::Reset);
        assert_eq!(
            (link.account, link.renewal),
            (account.number.clone(), None)
        );
        let link = look(RENEWAL_LINK).await.unwrap();
        assert_eq!(link.purpose, LinkPurpose::StopRenewal);
        assert!(link.renewal.unwrap().renews);
        let link = look(NO_RENEWAL_LINK).await.unwrap();
        assert!(!link.renewal.unwrap().renews);
        let gone = Some(ErrorKind::LinkGone);
        assert_eq!(look("dead").await.err().map(kind), gone);
        let stop = |token: &str| signed_in.stop_renewal(Secret::new(token));
        let stopped = stop(RENEWAL_LINK).await.unwrap();
        assert!(!stopped.renews && stopped.paid_until.is_some());
        assert_eq!(stop(RESET_LINK).await.err().map(kind), gone);
        // A link used is dead.
        assert_eq!(stop(RENEWAL_LINK).await.err().map(kind), gone);
        assert_eq!(look(RENEWAL_LINK).await.err().map(kind), gone);

        let reset = |token: &str| {
            let password = Secret::new("a long and unusual passphrase");
            signed_in.reset(Secret::new(token), password)
        };
        let network = Err(ErrorKind::Network);
        assert_eq!(reset(RESET_FAILS_LINK).await.map_err(kind), network);
        assert_eq!(reset("dead").await.err().map(kind), gone);
        assert!(ready(&ui.mirror));
        assert_eq!(reset(RESET_LOST_LINK).await.map_err(kind), network);
        assert_eq!(reset(RESET_LOST_LINK).await, Ok(()));
        let new_code = |m: &Mirror| match &m.session {
            Some(SessionView::RecoveryCode {
                account: number,
                email,
                ..
            }) => *number == account.number && email.as_deref() == Some(EMAIL),
            _ => false,
        };
        ui.until("the recovery code", new_code).await;
        signed_in.dispatch(Intent::RecoveryCodeSaved);
        ui.until("ready again", ready).await;
        assert_eq!(reset(RESET_LINK).await, Ok(()));
        ui.until("reset again", new_code).await;
        for token in [RESET_LINK, RESET_LOST_LINK] {
            assert_eq!(reset(token).await.err().map(kind), gone);
            assert_eq!(look(token).await.err().map(kind), gone);
        }

        // Until the client starts again, as a page reloaded does.
        let reloaded = client(Scenario::EmailNone);
        let link = reloaded.look_at_link(Secret::new(RESET_LINK)).await;
        assert_eq!(link.unwrap().purpose, LinkPurpose::Reset);
        let mut ui = Ui::new(&reloaded);
        ui.until("ready without an email", ready).await;
        let password = Secret::new("a long and unusual passphrase");
        reloaded
            .reset(Secret::new(RESET_LINK), password)
            .await
            .unwrap();
        ui.until("the code with an email", new_code).await;
    }

    /// The waiting list, open only where signing up needs an invite: a
    /// join, and its links by the fake's fixed tokens, a confirmation as
    /// often as asked and a leave once.
    #[tokio::test(start_paused = true)]
    async fn the_waiting_list_by_fixed_tokens() {
        let kind = |e: ErrorView| e.kind;
        let open = client(Scenario::SignedOut);
        assert_eq!(open.signup_policy().await, Ok(SignupPolicy::Open));
        let joined = open.join_waitlist("someone@example.com".to_owned());
        assert_eq!(joined.await.map_err(kind), Err(ErrorKind::SignupOpen));

        let gated = client(Scenario::InviteRequired);
        let policy = gated.signup_policy().await;
        assert_eq!(policy, Ok(SignupPolicy::InviteOnly));
        let join = |email: &str| gated.join_waitlist(email.to_owned());
        assert_eq!(join("someone@example.com").await, Ok(()));
        assert_eq!(join("someone").await.map_err(kind), Err(ErrorKind::Email));
        let confirm = |token: &str| gated.confirm_waitlist(Secret::new(token));
        let leave = |token: &str| gated.leave_waitlist(Secret::new(token));
        let gone = Err(ErrorKind::LinkGone);
        for _ in 0..2 {
            assert_eq!(confirm(WAITLIST_CONFIRM_LINK).await, Ok(()));
        }
        assert_eq!(confirm("dead").await.map_err(kind), gone);
        assert_eq!(leave(WAITLIST_LEAVE_LINK).await, Ok(()));
        assert_eq!(leave(WAITLIST_LEAVE_LINK).await.map_err(kind), gone);
        assert_eq!(leave("dead").await.map_err(kind), gone);
    }

    /// The cloud home's connections and the flow this device runs on it.
    fn cloud_connect(mirror: &Mirror) -> Option<&HomeView> {
        mirror.homes.iter().find(|home| home.name == "Cloud")
    }

    fn flow_state(mirror: &Mirror) -> Option<ConnectState> {
        let flow = cloud_connect(mirror)?.connect.flow.as_ref()?;
        Some(flow.state.clone())
    }

    fn offer_state(mirror: &Mirror) -> Option<OfferState> {
        mirror.blocks.iter().find_map(|block| match &block.content {
            BlockContent::Offer { state, .. } => Some(state.clone()),
            _ => None,
        })
    }

    /// With `send` on, a chat shows the mail the agent sent unasked: its
    /// call, with no approval, and what it did.
    #[tokio::test(start_paused = true)]
    async fn shows_a_mail_sent_unasked() {
        let client = client(Scenario::SendAuto);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let sends = |m: &Mirror| {
            let settings = m.settings.as_ref();
            settings.is_some_and(|s| s.send.mode == SendMode::Auto)
        };
        ui.until("send on", sends).await;
        let chat = ui.mirror.chats.iter().find(|c| c.title == "Running late");
        let chat = chat.expect("Seeded").id.clone();
        client.dispatch(Intent::OpenChat { chat: Some(chat) });
        let sent = |b: &BlockContent| match b {
            BlockContent::ToolCall {
                name: Some(name),
                effects,
                ..
            } =>
                name == "send_mail"
                    && effects.iter().any(|e| e.what == "Sent a mail"),
            _ => false,
        };
        ui.until("the sent mail", |m| has(m, sent)).await;
        let approval =
            |b: &BlockContent| matches!(b, BlockContent::Approval { .. });
        assert!(!has(&ui.mirror, approval));
    }

    /// A chat that moved a file between the user's drives titles each call
    /// with the drive its account names, as the two share an address.
    #[tokio::test(start_paused = true)]
    async fn shows_a_file_moved_between_drives() {
        let client = client(Scenario::FilesConnected);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let plan = |c: &&ChatSummary| c.title == "Lisbon's plan";
        let chat = ui.mirror.chats.iter().find(plan);
        let chat = chat.expect("Seeded").id.clone();
        client.dispatch(Intent::OpenChat { chat: Some(chat) });
        let uploaded = |b: &BlockContent| match b {
            BlockContent::ToolCall { effects, .. } =>
                effects.iter().any(|e| e.what == "Uploaded a file"),
            _ => false,
        };
        ui.until("the upload", |m| has(m, uploaded)).await;
        let titles =
            ui.mirror
                .blocks
                .iter()
                .filter_map(|block| match &block.content {
                    BlockContent::ToolCall { title, .. } =>
                        Some(title.action.as_str()),
                    _ => None,
                });
        let titles = titles.collect::<Vec<_>>();
        let moved = [
            "Searched Dropbox",
            "Read from Dropbox",
            "Saved from Dropbox",
            "Uploaded to Google Drive",
        ];
        assert_eq!(titles, moved);
    }

    /// The photos a chat's messages carry are drawn as attachments, and the
    /// file sent with them isn't.
    #[tokio::test(start_paused = true)]
    async fn draws_the_photos_a_chat_carries() {
        let client = client(Scenario::Photos);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let mugs = |c: &&ChatSummary| c.title == "A mug for the office";
        let chat = ui.mirror.chats.iter().find(mugs);
        let chat = chat.expect("Seeded").id.clone();
        client.dispatch(Intent::OpenChat { chat: Some(chat) });
        let attached = |b: &BlockContent| match b {
            BlockContent::User { attachments, .. } => attachments.len() == 4,
            _ => false,
        };
        ui.until("the photos", |m| has(m, attached)).await;

        let attachments =
            ui.mirror
                .blocks
                .iter()
                .filter_map(|block| match &block.content {
                    BlockContent::User { attachments, .. } => Some(attachments),
                    _ => None,
                });
        let attachments = attachments.flatten().cloned().collect::<Vec<_>>();
        let names = attachments.iter().map(|a| a.name.clone().unwrap());
        let names = names.collect::<Vec<_>>();
        let sent = ["my-mug.jpg", "blue.png", "green.png", "red.png"];
        assert_eq!(names, [&sent[..], &["sizes.txt"]].concat());
        for (file, name) in attachments.into_iter().zip(names) {
            let picture = file.media_type.starts_with("image/");
            let drawn = client.attached_picture(file).await;
            assert_eq!(drawn.is_ok(), picture, "{name}");
        }
    }

    /// A chat on a machine whose sandbox is off waits at a command that
    /// asks first for it, in `auto` mode, and its approval says why.
    /// Approved, it runs.
    #[tokio::test(start_paused = true)]
    async fn says_why_a_command_asks_outside_the_sandbox() {
        let client = client(Scenario::SandboxOffWaiting);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let notes = |c: &&ChatSummary| c.title == "This week's notes";
        let chat = ui.mirror.chats.iter().find(notes);
        let chat = chat.expect("Seeded").id.clone();
        client.dispatch(Intent::OpenChat { chat: Some(chat) });
        let approval = |m: &Mirror| {
            m.blocks.iter().find_map(|block| match &block.content {
                BlockContent::Approval {
                    call, state, why, ..
                } => Some((call.clone(), state.clone(), why.clone())),
                _ => None,
            })
        };
        ui.until("the approval", |m| approval(m).is_some()).await;
        let (call, state, why) = approval(&ui.mirror).unwrap();
        assert_eq!(state, ApprovalState::Asked { signed: false });
        let unsandboxed = "This computer runs commands outside a sandbox, so \
                           the agent asks first.";
        assert_eq!(why.as_deref(), Some(unsandboxed));

        client.dispatch(Intent::Approve {
            chat: ui.mirror.chat.as_ref().expect("Open").id.clone(),
            call,
            allow: true,
        });
        let ran = |m: &Mirror| {
            has(m, |block| {
                matches!(
                    block,
                    BlockContent::ToolCall {
                        name: Some(name),
                        status: ToolStatus::Done,
                        ..
                    } if name == "shell"
                )
            })
        };
        ui.until("the command run", ran).await;
    }

    /// The seeded press that places an order asks first, as it pays, and
    /// its approval says what it settles. Approved, the order is placed.
    #[tokio::test(start_paused = true)]
    async fn a_press_that_pays_says_what_it_settles() {
        let client = client(Scenario::PayingPressWaiting);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cable = |c: &&ChatSummary| c.title == "A USB-C cable";
        let chat = ui.mirror.chats.iter().find(cable);
        let chat = chat.expect("Seeded").id.clone();
        client.dispatch(Intent::OpenChat { chat: Some(chat) });
        let approval = |m: &Mirror| {
            m.blocks.iter().find_map(|block| match &block.content {
                BlockContent::Approval {
                    call, why, preview, ..
                } => Some((call.clone(), why.clone(), preview.clone())),
                _ => None,
            })
        };
        ui.until("the approval", |m| approval(m).is_some()).await;
        let (call, why, preview) = approval(&ui.mirror).unwrap();
        let why = why.as_deref();
        assert_eq!(
            why,
            Some("This commits your money. It can't be taken back.")
        );
        let settles = PreviewView {
            subject: PreviewSubject::Other,
            name: "Press “Place your order” on shop.example".to_owned(),
            detail: None,
            rows: vec![PreviewRow::Text {
                text: "Anker USB-C cable, $13.01 total ($11.99 + $1.02 tax), \
                       free delivery Tue, Visa ending 4242"
                    .to_owned(),
            }],
            notes: Vec::new(),
        };
        assert_eq!(preview, Some(settles));

        client.dispatch(Intent::Approve {
            chat: ui.mirror.chat.as_ref().expect("Open").id.clone(),
            call,
            allow: true,
        });
        let placed =
            |m: &Mirror| has(m, |block| finished_with(block, "Ordered: order"));
        ui.until("the order placed", placed).await;
    }

    /// Opens the chat titled `title`, waiting at the agent's call on an
    /// event; returns the call and its preview.
    async fn open_event_call(
        client: &Client,
        ui: &mut Ui,
        title: &str,
    ) -> (String, PreviewView) {
        ui.until("ready", ready).await;
        let chat = ui.mirror.chats.iter().find(|c| c.title == title);
        let chat = chat.expect("Seeded").id.clone();
        client.dispatch(Intent::OpenChat { chat: Some(chat) });
        let approval = |m: &Mirror| {
            m.blocks.iter().find_map(|block| match &block.content {
                BlockContent::Approval { call, preview, .. } =>
                    Some((call.clone(), preview.clone()?)),
                _ => None,
            })
        };
        ui.until("the approval", |m| approval(m).is_some()).await;
        approval(&ui.mirror).unwrap()
    }

    /// The seeded change of an event asks first, and its approval says what
    /// the change does, laid out. Approved, it is made.
    #[tokio::test(start_paused = true)]
    async fn an_event_change_says_what_it_does() {
        let client = client(Scenario::EventChangeWaiting);
        let mut ui = Ui::new(&client);
        let (call, preview) =
            open_event_call(&client, &mut ui, "Project sync").await;
        let moves = PreviewView {
            subject: PreviewSubject::ChangedEvent,
            name: "“Project sync”".to_owned(),
            detail: Some("Fri, Dec 18, 2026, 3:00\u{a0}PM".to_owned()),
            rows: vec![
                PreviewRow::Field {
                    label: "Time".to_owned(),
                    // Its times tied, so that a range keeps to one line.
                    from: Some(
                        "Fri, Dec 18, 2026, \
                         3:00\u{a0}–\u{2060}\u{a0}3:30\u{a0}PM"
                            .to_owned(),
                    ),
                    to: "Mon, Dec 21, 2026, \
                         3:00\u{a0}–\u{2060}\u{a0}3:30\u{a0}PM"
                        .to_owned(),
                },
                PreviewRow::Field {
                    label: "Invites".to_owned(),
                    from: None,
                    to: "dee@example.com".to_owned(),
                },
            ],
            notes: vec![PreviewNote {
                text: "Emails the 3 guests: amy@example.com, \
                       bo@example.com, dee@example.com"
                    .to_owned(),
                list: Some(NoteList {
                    lead: "Emails the 3 guests:".to_owned(),
                    items: ["amy", "bo", "dee"]
                        .map(|name| format!("{name}@example.com"))
                        .to_vec(),
                }),
            }],
        };
        assert_eq!(preview, moves);

        client.dispatch(Intent::Approve {
            chat: ui.mirror.chat.as_ref().expect("Open").id.clone(),
            call,
            allow: true,
        });
        let changed = |m: &Mirror| {
            has(m, |block| finished_with(block, "Moved the project sync"))
        };
        ui.until("the change made", changed).await;
    }

    /// The other seeded calls on an event ask first too, each with a preview
    /// laid out as what it does: its rows, then whom it emails. Approved,
    /// each is made.
    #[tokio::test(start_paused = true)]
    async fn each_event_call_says_what_it_does() {
        let cases = [
            (
                Scenario::EventAddWaiting,
                "Planning offsite",
                PreviewSubject::AddedEvent,
                vec!["Repeats", "Place", "Description"],
                Some("Emails the 2 guests: amy@example.com, bo@example.com"),
                "Added the planning offsite",
            ),
            (
                Scenario::EventChangeSilentWaiting,
                "Project sync, quietly",
                PreviewSubject::ChangedEvent,
                vec!["Time", "Doesn't email the 3 guests"],
                None,
                "Moved the project sync to 4:00 PM",
            ),
            (
                Scenario::EventDeleteWaiting,
                "Weekly standup",
                PreviewSubject::DeletedEvent,
                vec!["Deletes every occurrence"],
                Some(
                    "Emails the 3 guests: amy@example.com, bo@example.com, \
                     cy@example.com",
                ),
                "Deleted the weekly standup",
            ),
        ];
        for (scenario, title, subject, rows, note, done) in cases {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            let (call, preview) =
                open_event_call(&client, &mut ui, title).await;
            assert_eq!(preview.subject, subject);
            // Each field by its label, each sentence whole.
            let shown = preview.rows.iter().map(|row| match row {
                PreviewRow::Field { label, .. } => label.as_str(),
                PreviewRow::Text { text } => text.as_str(),
            });
            assert_eq!(shown.collect::<Vec<_>>(), rows);
            let notes = preview.notes.iter().map(|note| note.text.as_str());
            assert_eq!(notes.collect::<Vec<_>>(), Vec::from_iter(note));

            client.dispatch(Intent::Approve {
                chat: ui.mirror.chat.as_ref().expect("Open").id.clone(),
                call,
                allow: true,
            });
            let made = |m: &Mirror| has(m, |block| finished_with(block, done));
            ui.until("the call made", made).await;
        }
    }

    /// Opens the chat waiting at the agent's offer, in
    /// [`Scenario::OfferWaiting`] or [`Scenario::OfferAdding`]; returns the
    /// cloud home's id.
    async fn open_offer(client: &Client, ui: &mut Ui) -> String {
        ui.until("ready", ready).await;
        let chat = ui.mirror.chats.iter().find(|c| c.title == "Acme's invoice");
        let chat = chat.expect("Seeded").id.clone();
        client.dispatch(Intent::OpenChat { chat: Some(chat) });
        let waiting = Some(OfferState::Waiting);
        ui.until("the offer", |m| offer_state(m) == waiting).await;
        cloud_connect(&ui.mirror).expect("Seeded").id.clone()
    }

    /// An offer waits for the user. A provider's button starts a flow,
    /// which opens, then connects, and the offer goes on. Settings shows
    /// the connection; disconnected, it shows it went, revoked.
    #[tokio::test(start_paused = true)]
    async fn connects_mail_from_an_offer() {
        let client = client(Scenario::OfferWaiting);
        let mut ui = Ui::new(&client);
        let cloud = open_offer(&client, &mut ui).await;
        let can = cloud_connect(&ui.mirror).and_then(|h| h.connect.can.clone());
        let Some(ConnectableView::Ready { providers }) = &can else {
            panic!("Ready: {can:?}");
        };
        let providers = providers.iter().map(|p| p.provider);
        let all = [
            view::ConnectionProvider::Google,
            view::ConnectionProvider::Microsoft,
            view::ConnectionProvider::Dropbox,
        ];
        assert!(providers.eq(all));

        client.dispatch(Intent::Connect {
            home: cloud.clone(),
            provider: view::ConnectionProvider::Google,
            grants: vec![view::Grant::Mail],
            opening: None,
            first_chat_model: None,
            first_chat_effort: None,
            first_chat_names_effort: false,
        });
        let google = "https://accounts.google.invalid/";
        let open = |m: &Mirror| match flow_state(m) {
            Some(ConnectState::Open { link, .. }) =>
                link.expose().starts_with(google),
            _ => false,
        };
        ui.until("open", open).await;
        let connected = Some(ConnectState::Connected);
        ui.until("connected", |m| flow_state(m) == connected).await;
        let address = EMAIL.to_owned();
        let on = Some(OfferState::Connected { address });
        ui.until("the offer on", |m| offer_state(m) == on).await;
        let reply =
            |m: &Mirror| has(m, |block| finished_with(block, "it's connected"));
        ui.until("the reply", reply).await;

        let home = cloud_connect(&ui.mirror).expect("Seeded");
        let [connection] = home.connections.as_slice() else {
            panic!("One connection: {:?}", home.connections);
        };
        assert_eq!(connection.provider, view::ConnectionProvider::Google);
        assert_eq!(connection.address, EMAIL);
        assert_eq!(connection.grants, [view::Grant::Mail]);
        assert_eq!(connection.state, view::ConnectionState::Connected);
        let google = "https://myaccount.google.com/connections";
        assert_eq!(connection.revoke_at.as_deref(), Some(google));
        let id = connection.id.clone();

        client.dispatch(Intent::DismissConnection {
            home: cloud.clone(),
        });
        ui.until("dismissed", |m| flow_state(m).is_none()).await;
        client.dispatch(Intent::Disconnect {
            home: cloud,
            connection: id,
        });
        let gone = view::ConnectionState::Disconnected { revoked: true };
        let went = |m: &Mirror| {
            let connections = cloud_connect(m).map(|h| &h.connections);
            connections.is_some_and(|c| c.len() == 1 && c[0].state == gone)
        };
        ui.until("disconnected", went).await;
    }

    /// An offer's card says why the agent asks, and what it adds to the
    /// account it names, connected for something else.
    #[tokio::test(start_paused = true)]
    async fn an_offer_says_why_and_what_it_adds() {
        let client = client(Scenario::OfferAdding);
        let mut ui = Ui::new(&client);
        open_offer(&client, &mut ui).await;
        let card = ui.mirror.blocks.iter().find_map(|b| match &b.content {
            BlockContent::Offer { why, adds, .. } =>
                Some((why.as_deref(), adds.as_deref())),
            _ => None,
        });
        let adds =
            "user@example.com is connected for calendar. This adds mail.";
        assert_eq!(card, Some((Some(script::OFFER_ADDS_WHY), Some(adds))));
    }

    #[tokio::test(start_paused = true)]
    async fn connects_hey_from_an_offer() {
        let client = client(Scenario::ConnectorOfferWaiting);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let chat = ui.mirror.chats.iter().find(|c| c.title == "Hatch's reply");
        let chat = chat.expect("Seeded").id.clone();
        client.dispatch(Intent::OpenChat { chat: Some(chat) });
        let shows = |m: &Mirror, expected: &OfferState| {
            has(m, |block| {
                matches!(
                    block,
                    BlockContent::ConnectorOffer { state, .. } if state == expected
                )
            })
        };
        ui.until("the offer", |m| shows(m, &OfferState::Waiting))
            .await;
        let home = cloud_connect(&ui.mirror).expect("Seeded").id.clone();
        client.dispatch(Intent::ConnectConnector {
            home,
            target: view::ConnectTarget::Listed {
                key: "hey".to_owned(),
            },
            token: None,
        });
        let address = "HEY".to_owned();
        let connected = OfferState::Connected { address };
        ui.until("the offer connected", |m| shows(m, &connected))
            .await;
    }

    /// "Not now" declines an offer, and the turn goes on without it.
    #[tokio::test(start_paused = true)]
    async fn declines_an_offer() {
        let client = client(Scenario::OfferWaiting);
        let mut ui = Ui::new(&client);
        open_offer(&client, &mut ui).await;
        let call = ui.mirror.blocks.iter().find_map(|b| match &b.content {
            BlockContent::Offer { call, .. } => Some(call.clone()),
            _ => None,
        });
        client.dispatch(Intent::Approve {
            chat: ui.mirror.chat.as_ref().expect("Open").id.clone(),
            call: call.expect("An offer"),
            allow: false,
        });
        let declined = Some(OfferState::Declined);
        ui.until("declined", |m| offer_state(m) == declined).await;
        let reply =
            |m: &Mirror| has(m, |block| finished_with(block, "do without it"));
        ui.until("the reply", reply).await;
    }

    /// Each scenario of connections starts, and connects, as it says.
    #[tokio::test(start_paused = true)]
    async fn connects_as_each_scenario_says() {
        let connect = |client: &Client, ui: &Ui| {
            let cloud = cloud_connect(&ui.mirror).expect("Seeded");
            client.dispatch(Intent::Connect {
                home: cloud.id.clone(),
                provider: view::ConnectionProvider::Microsoft,
                grants: vec![view::Grant::Calendar],
                opening: None,
                first_chat_model: None,
                first_chat_effort: None,
                first_chat_names_effort: false,
            });
        };

        let unavailable = client(Scenario::ConnectionsUnavailable);
        let mut ui = Ui::new(&unavailable);
        ui.until("ready", ready).await;
        let can = cloud_connect(&ui.mirror).and_then(|h| h.connect.can.clone());
        let why = "Cloud couldn't open your connected accounts".to_owned();
        assert_eq!(can, Some(ConnectableView::Unavailable { why }));
        connect(&unavailable, &ui);
        ui.drain();
        assert_eq!(ui.errors.len(), 1, "{:?}", ui.errors);
        assert!(flow_state(&ui.mirror).is_none());

        for (scenario, ended) in [
            (Scenario::ConnectionFails, "failed"),
            (Scenario::ConnectionExpires, "expired"),
        ] {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("ready", ready).await;
            connect(&client, &ui);
            let said_no = "You said no at Microsoft, so nothing was connected";
            let done = |m: &Mirror| match flow_state(m) {
                Some(ConnectState::Failed { error }) =>
                    ended == "failed" && error.message == said_no,
                Some(ConnectState::Expired) => ended == "expired",
                _ => false,
            };
            ui.until(ended, done).await;
        }

        let open = client(Scenario::ConnectionFlowOpen);
        let mut ui = Ui::new(&open);
        ui.until("ready", ready).await;
        assert!(matches!(
            flow_state(&ui.mirror),
            Some(ConnectState::Open { .. })
        ));
        let cloud = cloud_connect(&ui.mirror).expect("Seeded").id.clone();
        open.dispatch(Intent::DismissConnection { home: cloud });
        ui.until("dismissed", |m| flow_state(m).is_none()).await;

        // A machine home connects nothing, as a real one says.
        let paired = client(Scenario::SandboxInForce);
        let mut ui = Ui::new(&paired);
        ui.until("ready", ready).await;
        let laptop = ui.mirror.homes.iter().find(|h| h.name == "Work laptop");
        let can = laptop.and_then(|h| h.connect.can.clone());
        let why = "Only Cloud connects mail and calendar for now";
        let unavailable = ConnectableView::Unavailable { why: why.into() };
        assert_eq!(can, Some(unavailable));
    }

    /// A broken connection grants nothing: an offer of what it granted
    /// waits. Connecting the same account again repairs it, and the offer
    /// goes on.
    #[tokio::test(start_paused = true)]
    async fn a_broken_connection_grants_nothing() {
        let client = client(Scenario::ConnectionBroken);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let home = cloud_connect(&ui.mirror).expect("Seeded");
        let [connection] = home.connections.as_slice() else {
            panic!("One connection: {:?}", home.connections);
        };
        let why = "Google no longer accepts lexe.bot's access to this \
                   account, so connect the account again"
            .to_owned();
        assert_eq!(connection.state, view::ConnectionState::Broken { why });
        let google = "https://myaccount.google.com/connections";
        assert_eq!(connection.revoke_at.as_deref(), Some(google));
        let (cloud, id) = (home.id.clone(), connection.id.clone());

        client.dispatch(Intent::SelectHome {
            home: cloud.clone(),
        });
        client.dispatch(Intent::Send {
            chat: None,
            text: "Find Acme's invoice in my mail".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        let waiting = Some(OfferState::Waiting);
        ui.until("the offer", |m| offer_state(m) == waiting).await;

        client.dispatch(Intent::Connect {
            home: cloud,
            provider: view::ConnectionProvider::Google,
            grants: vec![view::Grant::Mail],
            opening: None,
            first_chat_model: None,
            first_chat_effort: None,
            first_chat_names_effort: false,
        });
        let address = EMAIL.to_owned();
        let on = Some(OfferState::Connected { address });
        ui.until("the offer on", |m| offer_state(m) == on).await;
        let home = cloud_connect(&ui.mirror).expect("Seeded");
        let [connection] = home.connections.as_slice() else {
            panic!("One connection: {:?}", home.connections);
        };
        assert_eq!(connection.id, id);
        assert_eq!(connection.state, view::ConnectionState::Connected);
    }

    /// A message sent while an offer waits moves past it, as past any
    /// call that waits: the offer shows `moved_on`, and the message is
    /// answered.
    #[tokio::test(start_paused = true)]
    async fn a_message_moves_past_an_offer() {
        let client = client(Scenario::OfferWaiting);
        let mut ui = Ui::new(&client);
        open_offer(&client, &mut ui).await;
        client.dispatch(Intent::Send {
            chat: Some(ui.mirror.chat.as_ref().expect("Open").id.clone()),
            text: "Never mind that".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        let moved = Some(OfferState::MovedOn);
        ui.until("moved on", |m| offer_state(m) == moved).await;
        let answered = |m: &Mirror| {
            has(m, |block| finished_with(block, "leaving that"))
                && !has(m, |b| matches!(b, BlockContent::PendingSend { .. }))
        };
        ui.until("the reply", answered).await;
    }

    /// An offer of the calendar asks for the calendar, not the mail.
    #[tokio::test(start_paused = true)]
    async fn a_calendar_offer_names_the_calendar() {
        let client = client(Scenario::ConnectionsNone);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = cloud_connect(&ui.mirror).expect("Seeded").id.clone();
        client.dispatch(Intent::SelectHome { home: cloud });
        client.dispatch(Intent::Send {
            chat: None,
            text: "What's on my calendar tomorrow?".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        let calendar = |m: &Mirror| {
            m.blocks.iter().any(|block| {
                matches!(
                    block.content,
                    BlockContent::Offer {
                        grant: view::Grant::Calendar,
                        state: OfferState::Waiting,
                        ..
                    }
                )
            })
        };
        ui.until("the offer", calendar).await;
        let asks = |block: &BlockContent| {
            finished_with(block, "your calendar")
                && !finished_with(block, "mail")
        };
        assert!(has(&ui.mirror, asks), "{:?}", ui.mirror.blocks);
    }

    /// Deleting the account disconnects its connections first, and the
    /// notice names each not revoked, with where to take its access away.
    #[tokio::test(start_paused = true)]
    async fn disconnects_before_deleting_the_account() {
        let deleted = |m: &Mirror| match &m.session {
            Some(SessionView::SignedOut { error: Some(e), .. }) =>
                Some(e.message.clone()),
            _ => None,
        };
        let deletion = |m: &Mirror| match &m.session {
            Some(SessionView::Ready { account }) => account.deletion.clone(),
            _ => None,
        };
        for (scenario, named) in [
            (Scenario::MailConnected, None),
            (Scenario::ConnectionsNone, Some("user@outlook.com")),
        ] {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("ready", ready).await;
            // Microsoft revokes no single app's token.
            if named.is_some() {
                let cloud = cloud_connect(&ui.mirror).expect("Seeded");
                client.dispatch(Intent::Connect {
                    home: cloud.id.clone(),
                    provider: view::ConnectionProvider::Microsoft,
                    grants: vec![view::Grant::Calendar],
                    opening: None,
                    first_chat_model: None,
                    first_chat_effort: None,
                    first_chat_names_effort: false,
                });
                let connected = Some(ConnectState::Connected);
                ui.until("connected", |m| flow_state(m) == connected).await;
            }
            client.dispatch(Intent::DeleteAccount {
                password: Secret::new("any password"),
            });
            let disconnecting = Some(AccountDeletion::Disconnecting);
            ui.until("disconnecting", |m| deletion(m) == disconnecting)
                .await;
            ui.until("deleted", |m| deleted(m).is_some()).await;
            let notice = deleted(&ui.mirror).expect("Deleted");
            match named {
                None => assert_eq!(notice, "Your account was deleted."),
                Some(address) => {
                    assert!(notice.contains(address), "{notice}");
                    assert!(notice.contains("account.live.com"), "{notice}");
                }
            }
        }
    }

    /// A machine home deletes once the user types its name, after saying
    /// what it does; the cloud home can't be deleted. Where the server
    /// fails, the home stays, saying why, and asking again tries again.
    #[tokio::test(start_paused = true)]
    async fn deletes_a_machine_home() {
        for scenario in [Scenario::SignedIn, Scenario::DeleteFails] {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("ready", ready).await;
            let find = |m: &Mirror, kind| {
                m.homes.iter().find(|h| h.kind == kind).cloned()
            };
            let cloud = find(&ui.mirror, crate::view::HomeKind::Cloud).unwrap();
            let laptop =
                find(&ui.mirror, crate::view::HomeKind::Machine).unwrap();
            assert_eq!(cloud.deletion, None);
            let deletion = laptop.deletion.clone().unwrap();
            let kept = format!("Nothing on {} is deleted.", laptop.name);
            assert!(deletion.warning.contains(&kept));
            assert_eq!(deletion.state, None);

            let delete = |home: &HomeView, name: &str| Intent::DeleteHome {
                home: home.id.clone(),
                name: name.to_owned(),
            };
            client.dispatch(delete(&cloud, "Cloud"));
            client.dispatch(delete(&laptop, "Work laptp"));
            let laptop_state = |m: &Mirror| {
                let laptop = m.homes.iter().find(|h| h.id == laptop.id);
                laptop.map(|h| h.deletion.clone().unwrap().state)
            };
            assert_eq!(laptop_state(&ui.mirror), Some(None));

            client.dispatch(delete(&laptop, "Work laptop"));
            let working = |m: &Mirror| {
                matches!(laptop_state(m), Some(Some(DeletionState::Working)))
            };
            ui.until("working", working).await;
            match scenario {
                Scenario::DeleteFails => {
                    let failed = |m: &Mirror| {
                        matches!(
                            laptop_state(m),
                            Some(Some(DeletionState::Failed { .. }))
                        )
                    };
                    ui.until("failed", failed).await;
                    client.dispatch(delete(&laptop, "Work laptop"));
                    ui.until("working again", working).await;
                    ui.until("failed again", failed).await;
                }
                _ => ui.until("gone", |m| laptop_state(m).is_none()).await,
            }
            assert_eq!(ui.errors.len(), 2, "{:?}", ui.errors);
        }
    }

    /// The deposit scenarios show where the cloud home's key is kept, and
    /// earlier copies, or that the routines of a cloud home whose key isn't
    /// kept wait for a device.
    #[tokio::test(start_paused = true)]
    async fn keeps_the_cloud_homes_key() {
        let open = async |scenario| {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("ready", ready).await;
            (client, ui)
        };
        let deposit = |m: &Mirror| m.settings.clone().unwrap().deposit;
        let kept = |m: &Mirror| matches!(deposit(m), DepositView::Kept { .. });

        let (client, mut ui) = open(Scenario::DepositFailed).await;
        assert!(matches!(
            deposit(&ui.mirror),
            DepositView::NotKept {
                reason: NotKeptReason::Failed { .. }
            }
        ));
        let cloud = ui
            .mirror
            .homes
            .iter()
            .find(|home| home.kind == crate::view::HomeKind::Cloud);
        client.dispatch(Intent::SaveRoutine {
            id: None,
            home: cloud.unwrap().id.clone(),
            schedule: ScheduleView::At { at: 0 },
            prompt: "Water the plants".to_owned(),
            name: None,
            posts: Some(RoutineChatView::Fresh),
            enabled: true,
            auto: false,
        });
        ui.until("waits for a device", |m| {
            m.routines.first().is_some_and(|r| r.waits_for_device)
        })
        .await;
        let (_client, ui) = open(Scenario::DepositEarlier).await;
        assert!(kept(&ui.mirror));
        let settings = ui.mirror.settings.clone().unwrap();
        assert_eq!(settings.earlier_deposits.len(), 1);

        let (_client, ui) = open(Scenario::DepositKept).await;
        assert!(kept(&ui.mirror));
    }

    /// A machine home shows its sandbox as its `lexebot` says: none before it
    /// says, in force, or off, saying why and which tools then ask every
    /// time.
    #[tokio::test(start_paused = true)]
    async fn shows_a_machine_homes_sandbox() {
        let sandbox = async |scenario| {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("ready", ready).await;
            let homes = ui.mirror.homes.iter();
            let mut machines =
                homes.filter(|h| h.kind == crate::view::HomeKind::Machine);
            machines.next().unwrap().sandbox.clone()
        };

        assert_eq!(sandbox(Scenario::SignedIn).await, None);
        let in_force = sandbox(Scenario::SandboxInForce).await;
        assert_eq!(in_force, Some(SandboxView::InForce));
        let Some(SandboxView::Off { why, asks }) =
            sandbox(Scenario::SandboxOff).await
        else {
            panic!("Not off");
        };
        assert!(why.contains("bubblewrap"));
        assert_eq!(asks, ["shell", "search"]);
    }

    /// In `credits_fail`, each page's first read fails, keeping the rows
    /// read so far, and reading it again succeeds.
    #[tokio::test(start_paused = true)]
    async fn fails_each_credit_page_once() {
        let client = client(Scenario::CreditsFail);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let read = |len: usize, failed: bool| {
            move |m: &Mirror| {
                m.credit_history.as_ref().is_some_and(|h| {
                    !h.loading
                        && h.entries.len() == len
                        && h.error.is_some() == failed
                })
            }
        };

        client.dispatch(Intent::OpenCredits);
        ui.until("the first page failed", read(0, true)).await;
        client.dispatch(Intent::RefreshCredits);
        ui.until("the first page", read(50, false)).await;
        client.dispatch(Intent::MoreCredits);
        ui.until("the next page failed", read(50, true)).await;
        client.dispatch(Intent::MoreCredits);
        ui.until("the next page", read(100, false)).await;
    }

    /// The credit history reads a page at a time, newest first, with the
    /// first page's balance and the plan, each entry in words, until no page
    /// is left; reading from the top starts over.
    #[tokio::test(start_paused = true)]
    async fn reads_the_credit_history() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let history = |m: &Mirror| m.credit_history.clone();
        let loaded = |len: usize| {
            move |m: &Mirror| {
                history(m).is_some_and(|h| !h.loading && h.entries.len() == len)
            }
        };

        client.dispatch(Intent::OpenCredits);
        ui.until("loading", |m| history(m).is_some_and(|h| h.loading))
            .await;
        ui.until("the first page", loaded(50)).await;
        let first = history(&ui.mirror).unwrap();
        let credits = first.credits.unwrap();
        assert_eq!(credits.balance, "12,345 credits");
        assert_eq!(credits.plan.unwrap().name, "lexe.bot");
        assert!(first.more);
        for len in [100, 150, 156] {
            client.dispatch(Intent::MoreCredits);
            ui.until("a page", loaded(len)).await;
        }
        let all = history(&ui.mirror).unwrap();
        assert!(!all.more);
        let entries = &all.entries;
        assert!(entries.windows(2).all(|pair| pair[0].at >= pair[1].at));
        let kinds = entries.iter().map(|entry| entry.kind);
        let kinds = kinds.collect::<std::collections::HashSet<_>>();
        assert_eq!(kinds.len(), 6);
        let note = entries.iter().find(|entry| entry.note.is_some()).unwrap();
        assert_eq!(note.kind, CreditKind::Adjustment);

        // A payment for the plan says what it paid and for which months; any
        // other entry, what it added or took.
        let of = |kind| entries.iter().filter(move |e| e.kind == kind);
        let payment = of(CreditKind::Payment).next().unwrap();
        assert_eq!(payment.amount, None);
        assert_eq!(payment.paid.as_deref(), Some("$25"));
        assert!(payment.period.is_some());
        let top_up = of(CreditKind::TopUp).next().unwrap();
        assert_eq!(top_up.amount.as_deref(), Some("+25,000 credits"));
        assert_eq!(top_up.paid.as_deref(), Some("$25"));
        assert_eq!(top_up.owed.as_deref(), Some("1,234 credits"));
        let others = entries.iter().filter(|e| e.kind != CreditKind::Payment);
        let words = |e: &CreditEntryView| credit::signed_words(e.micro);
        assert!(others.clone().all(|e| e.amount == Some(words(e))));
        assert!(others.clone().all(|e| e.from.is_some() == e.day));
        let froms = of(CreditKind::Compute).map(|e| e.from.clone().unwrap());
        let froms = froms.collect::<Vec<_>>();
        assert!(froms.contains(&DrawnFrom::Allowance));
        assert!(froms.contains(&DrawnFrom::Credits));
        assert!(froms.iter().any(|from| {
            matches!(from, DrawnFrom::Both { credits } if !credits.contains('−'))
        }));
        let days = entries.iter().filter(|entry| entry.day);
        let day = days.map(|entry| entry.at).next().unwrap();
        let that_day = entries.iter().filter(|entry| entry.at == day);
        assert_eq!(that_day.count(), 2);

        client.dispatch(Intent::RefreshCredits);
        ui.until("the first page again", loaded(50)).await;
    }

    /// The cloud home lists the secrets it keeps while it sleeps. A put
    /// wakes it and shows done, and the list has it; a delete leaves the
    /// others.
    #[tokio::test(start_paused = true)]
    async fn keeps_and_deletes_secrets() {
        let client = client(Scenario::SecretsKept);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = |m: &Mirror| cloud_connect(m).expect("Seeded").clone();
        let names = |m: &Mirror| {
            let kept = cloud(m).secrets.kept.into_iter();
            kept.map(|secret| secret.name).collect::<Vec<_>>()
        };
        let kept = ["deploy-key", "shop-password", "weather-key"];
        assert_eq!(names(&ui.mirror), kept);
        let home = cloud(&ui.mirror).id;

        client.dispatch(Intent::PutSecret {
            home: home.clone(),
            name: "mail-key".to_owned(),
            value: Secret::new("a value of the user's"),
            uses: vec![SecretUseView::Request],
            sites: "api.mail.example".to_owned(),
        });
        let done = |m: &Mirror| {
            let change = cloud(m).secrets.change;
            change.is_some_and(|change| change.state == SecretChangeState::Done)
        };
        ui.until("done", done).await;
        let all = ["deploy-key", "mail-key", "shop-password", "weather-key"];
        ui.until("listed", |m| names(m) == all).await;

        let name = "weather-key".to_owned();
        client.dispatch(Intent::DeleteSecret { home, name });
        let left = ["deploy-key", "mail-key", "shop-password"];
        ui.until("deleted", |m| names(m) == left).await;
    }

    /// A secret for pages lists its use, and a put of one goes with its
    /// sites.
    #[tokio::test(start_paused = true)]
    async fn a_page_secret_goes_with_its_sites() {
        let client = client(Scenario::SecretsKept);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = |m: &Mirror| cloud_connect(m).expect("Seeded").clone();
        let kept = |m: &Mirror, name: &str| {
            let mut kept = cloud(m).secrets.kept.into_iter();
            kept.find(|secret| secret.name == name)
        };
        let page = |name: &str, site: &str| SecretView {
            name: name.to_owned(),
            uses: vec![SecretUseView::Page],
            sites: vec![site.to_owned()],
        };
        let shop = page("shop-password", "accounts.shop.example");
        assert_eq!(kept(&ui.mirror, "shop-password"), Some(shop));

        client.dispatch(Intent::PutSecret {
            home: cloud(&ui.mirror).id,
            name: "bank-password".to_owned(),
            value: Secret::new("a value of the user's"),
            uses: vec![SecretUseView::Page],
            sites: "Login.Bank.example\n".to_owned(),
        });
        let bank = page("bank-password", "login.bank.example");
        ui.until("listed", |m| kept(m, "bank-password") == Some(bank.clone()))
            .await;
    }

    /// The cloud home says it takes a change of a secret's uses once it
    /// wakes, as one wakes it. The list then shows the new uses and sites,
    /// and a change of a name it doesn't keep is refused by the name's
    /// field.
    #[tokio::test(start_paused = true)]
    async fn changes_a_secrets_uses() {
        let client = client(Scenario::SecretsKept);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = |m: &Mirror| cloud_connect(m).expect("Seeded").clone();
        assert!(!cloud(&ui.mirror).secrets.sets_uses);
        let home = cloud(&ui.mirror).id;
        let set = |name: &str| Intent::SetSecretUses {
            home: home.clone(),
            name: name.to_owned(),
            uses: vec![SecretUseView::Request, SecretUseView::Page],
            sites: "api.weather.example\nWww.Weather.example\n".to_owned(),
        };

        client.dispatch(set("weather-key"));
        let weather = SecretView {
            name: "weather-key".to_owned(),
            uses: vec![SecretUseView::Request, SecretUseView::Page],
            sites: vec![
                "api.weather.example".to_owned(),
                "www.weather.example".to_owned(),
            ],
        };
        let kept = |m: &Mirror| {
            let mut kept = cloud(m).secrets.kept.into_iter();
            kept.find(|secret| secret.name == "weather-key")
        };
        ui.until("changed", |m| kept(m) == Some(weather.clone()))
            .await;
        assert!(cloud(&ui.mirror).secrets.sets_uses);

        client.dispatch(set("mail-key"));
        let refused = SecretChangeState::Failed {
            field: Some(SecretFieldView::Name),
            why: "No secret is named mail-key".to_owned(),
        };
        let shown = |m: &Mirror| cloud(m).secrets.change.map(|c| c.state);
        ui.until("refused", |m| shown(m) == Some(refused.clone()))
            .await;
    }

    /// A cloud home keeping as many secrets as it may refuses one more once
    /// it wakes, and keeps the list as it was.
    #[tokio::test(start_paused = true)]
    async fn a_full_home_refuses_one_more_secret() {
        let client = client(Scenario::SecretsFull);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = |m: &Mirror| cloud_connect(m).expect("Seeded").clone();
        let kept = cloud(&ui.mirror).secrets.kept.len();
        assert_eq!(kept, secret::MAX_SECRETS);

        client.dispatch(Intent::PutSecret {
            home: cloud(&ui.mirror).id,
            name: "mail-key".to_owned(),
            value: Secret::new("a value of the user's"),
            uses: vec![SecretUseView::Program],
            sites: String::new(),
        });
        let why = "Cloud keeps at most 50 secrets, so delete a secret first";
        let refused = SecretChangeState::Failed {
            field: None,
            why: why.to_owned(),
        };
        let shown = |m: &Mirror| cloud(m).secrets.change.map(|c| c.state);
        ui.until("refused", |m| shown(m) == Some(refused.clone()))
            .await;
        assert_eq!(cloud(&ui.mirror).secrets.kept.len(), kept);
    }

    /// The fake serves a log of any epoch: the client and the homes read
    /// what is written in it.
    #[test]
    fn serves_a_log_of_another_epoch() {
        let mut world = World::new(None, 0);
        world.epoch = 2;
        let home = HomeId::from_array([1; 16]);
        world.add_home(home, HomeKind::Cloud, "Cloud", 0);
        world.write(
            world.device.writer,
            0,
            Body::Delete {
                chat: ChatId::from_array([2; 16]),
            },
        );

        let account = world.account(0, Copies::default());
        let model = &account.state.model;
        assert_eq!(model.epoch(), Some(2));
        assert!(model.home(&home).is_some());
        assert_eq!(model.dropped().count, 0);
        let home_model = &world.homes[&home].model;
        assert_eq!(home_model.seq(), 2);
        assert_eq!(home_model.dropped().count, 0);
    }

    /// Each scenario parses from its name, as a page's query string or an
    /// app's build define gives it, and nothing else does.
    #[test]
    fn parses_scenarios_by_name() {
        let names = [
            ("signed_out", Scenario::SignedOut),
            ("signed_in", Scenario::SignedIn),
            ("demo", Scenario::Demo),
            ("invite_required", Scenario::InviteRequired),
            ("sign_up_unfinished", Scenario::SignUpUnfinished),
            ("code_sign_up", Scenario::CodeSignUp),
            ("code_sign_in", Scenario::CodeSignIn),
            ("code_wrong", Scenario::CodeWrong),
            ("code_spent", Scenario::CodeSpent),
            ("email_taken", Scenario::EmailTaken),
            ("sync_offline", Scenario::SyncOffline),
            ("sync_refused", Scenario::SyncRefused),
            ("sync_connecting", Scenario::SyncConnecting),
            ("sync_slow", Scenario::SyncSlow),
            ("cloud_start_failed", Scenario::CloudStartFailed),
            ("cloud_no_host", Scenario::CloudNoHost),
            ("delete_fails", Scenario::DeleteFails),
            ("reset_elsewhere", Scenario::ResetElsewhere),
            ("email_none", Scenario::EmailNone),
            ("email_adding", Scenario::EmailAdding),
            ("email_changing", Scenario::EmailChanging),
            ("email_refused", Scenario::EmailRefused),
            ("email_undeliverable", Scenario::EmailUndeliverable),
            ("no_credit", Scenario::NoCredit),
            ("credits_fail", Scenario::CreditsFail),
            ("deposit_kept", Scenario::DepositKept),
            ("deposit_earlier", Scenario::DepositEarlier),
            ("deposit_failed", Scenario::DepositFailed),
            ("sandbox_in_force", Scenario::SandboxInForce),
            ("sandbox_off", Scenario::SandboxOff),
            ("sandbox_off_waiting", Scenario::SandboxOffWaiting),
            ("update_ready", Scenario::UpdateReady),
            ("update_refused", Scenario::UpdateRefused),
            ("plan_none", Scenario::PlanNone),
            ("plan_used_up", Scenario::PlanUsedUp),
            ("plan_week_spent", Scenario::PlanWeekSpent),
            ("plan_no_extra", Scenario::PlanNoExtra),
            ("plan_lapsed", Scenario::PlanLapsed),
            ("plan_cancelled", Scenario::PlanCancelled),
            ("plan_comped", Scenario::PlanComped),
            ("resume_refused", Scenario::ResumeRefused),
            ("checkout_paid", Scenario::CheckoutPaid),
            ("checkout_fails", Scenario::CheckoutFails),
            ("checkout_expires", Scenario::CheckoutExpires),
            ("routine_waits", Scenario::RoutineWaits),
            ("routine_missed", Scenario::RoutineMissed),
            ("routine_replied", Scenario::RoutineReplied),
            ("bots", Scenario::Bots),
            ("computer_deleted", Scenario::ComputerDeleted),
            ("computer_deleted_apple", Scenario::ComputerDeletedApple),
            ("computer_deleted_active", Scenario::ComputerDeletedActive),
            ("computer_new", Scenario::ComputerNew),
            ("wallet_connected", Scenario::WalletConnected),
            ("wallet_retrying", Scenario::WalletRetrying),
            ("wallet_revoked", Scenario::WalletRevoked),
            ("wallet_expired", Scenario::WalletExpired),
            ("connect_rejected", Scenario::ConnectRejected),
            ("connect_expires", Scenario::ConnectExpires),
            ("wallet_waits", Scenario::WalletWaits),
            ("wallet_charge_slow", Scenario::WalletChargeSlow),
            ("wallet_charge_fails", Scenario::WalletChargeFails),
            ("invoice_paid", Scenario::InvoicePaid),
            ("invoice_expires", Scenario::InvoiceExpires),
            ("connections_none", Scenario::ConnectionsNone),
            ("mail_connected", Scenario::MailConnected),
            ("two_mail_accounts", Scenario::TwoMailAccounts),
            ("send_auto", Scenario::SendAuto),
            ("files_connected", Scenario::FilesConnected),
            ("photos", Scenario::Photos),
            ("connection_broken", Scenario::ConnectionBroken),
            ("connection_flow_open", Scenario::ConnectionFlowOpen),
            ("connections_unavailable", Scenario::ConnectionsUnavailable),
            ("offer_waiting", Scenario::OfferWaiting),
            ("offer_adding", Scenario::OfferAdding),
            ("connectors_connected", Scenario::ConnectorsConnected),
            ("connector_offer_waiting", Scenario::ConnectorOfferWaiting),
            ("two_connector_accounts", Scenario::TwoConnectorAccounts),
            (
                "connector_another_waiting",
                Scenario::ConnectorAnotherWaiting,
            ),
            ("connector_call_waiting", Scenario::ConnectorCallWaiting),
            ("event_change_waiting", Scenario::EventChangeWaiting),
            ("event_add_waiting", Scenario::EventAddWaiting),
            (
                "event_change_silent_waiting",
                Scenario::EventChangeSilentWaiting,
            ),
            ("event_delete_waiting", Scenario::EventDeleteWaiting),
            ("connection_fails", Scenario::ConnectionFails),
            ("connection_expires", Scenario::ConnectionExpires),
            ("home_halted", Scenario::HomeHalted),
            ("home_unreachable", Scenario::HomeUnreachable),
            ("disk_third_used", Scenario::DiskThirdUsed),
            ("disk_almost_full", Scenario::DiskAlmostFull),
            ("files_asleep", Scenario::FilesAsleep),
            ("files_change", Scenario::FilesChange),
            ("files_fall_asleep", Scenario::FilesFallAsleep),
            ("model_quiet", Scenario::ModelQuiet),
            ("effort_fixed", Scenario::EffortFixed),
            ("effort_refused", Scenario::EffortRefused),
            ("memory_undated", Scenario::MemoryUndated),
            ("memory_empty", Scenario::MemoryEmpty),
            ("memory_full", Scenario::MemoryFull),
            ("memory_off", Scenario::MemoryOff),
            ("secrets_kept", Scenario::SecretsKept),
            ("secrets_full", Scenario::SecretsFull),
            ("browser_hand_over", Scenario::BrowserHandOver),
            ("browser_elsewhere", Scenario::BrowserElsewhere),
            ("paying_press_waiting", Scenario::PayingPressWaiting),
            ("cut_thinking", Scenario::CutThinking),
            ("cut_answer", Scenario::CutAnswer),
            ("cut_after_calls", Scenario::CutAfterCalls),
            ("continued_thinking", Scenario::ContinuedThinking),
            ("continued_answer", Scenario::ContinuedAnswer),
            ("continued_after_calls", Scenario::ContinuedAfterCalls),
            ("continued_cut_again", Scenario::ContinuedCutAgain),
            ("desktop_shown", Scenario::DesktopShown),
            ("files_linked", Scenario::FilesLinked),
            ("methods_no_plan", Scenario::MethodsNoPlan),
            ("methods", Scenario::Methods),
            ("plan_extra_in_use", Scenario::PlanExtraInUse),
            ("plan_renewal_off", Scenario::PlanRenewalOff),
            ("plan_due", Scenario::PlanDue),
            ("plan_due_card", Scenario::PlanDueCard),
            ("plan_paused", Scenario::PlanPaused),
            ("plan_retry_fails", Scenario::PlanRetryFails),
            ("plan_ended", Scenario::PlanEnded),
            ("plan_apple", Scenario::PlanApple),
            ("plan_apple_ended", Scenario::PlanAppleEnded),
            ("plan_apple_ends", Scenario::PlanAppleEnds),
            ("plan_apple_then_card", Scenario::PlanAppleThenCard),
            ("plan_apple_retrying", Scenario::PlanAppleRetrying),
            ("free_day_left", Scenario::FreeDayLeft),
            ("free_day_low", Scenario::FreeDayLow),
            ("free_day_spent", Scenario::FreeDaySpent),
            ("free_door", Scenario::FreeDoor),
            ("free_trial", Scenario::FreeTrial),
            ("free_computer_spent", Scenario::FreeComputerSpent),
            ("model_choice_slow", Scenario::ModelChoiceSlow),
            ("model_choice_refused", Scenario::ModelChoiceRefused),
            ("privacy_race", Scenario::PrivacyRace),
            ("privacy_lock", Scenario::PrivacyLock),
            ("privacy_stacked", Scenario::PrivacyStacked),
            ("shared_links", Scenario::SharedLinks),
            ("chat_snapshots", Scenario::ChatSnapshots),
            ("chat_snapshot_fails", Scenario::ChatSnapshotFails),
            ("privacy_model_choice", Scenario::PrivacyModelChoice),
            ("incognito", Scenario::Incognito),
        ];
        for (name, scenario) in names {
            assert_eq!(name.parse::<Scenario>(), Ok(scenario));
        }
        assert!("SignedIn".parse::<Scenario>().is_err());
    }

    /// Signed out, or signed in until a sign-out, which works on it as the
    /// real client's does.
    #[tokio::test(start_paused = true)]
    async fn starts_signed_out_or_in() {
        let client = client(Scenario::SignedOut);
        let mut ui = Ui::new(&client);
        ui.until("signed out", |m| {
            matches!(
                m.session,
                Some(SessionView::SignedOut {
                    error: None,
                    sign_up_unfinished: false,
                    keep_unlocked: None,
                })
            )
        })
        .await;

        let client = self::client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        assert_eq!(sync_state(&ui.mirror), Some(SyncState::Live));

        // Signing out works on it, then is done.
        client.dispatch(Intent::SignOut);
        ui.until("signing out", |m| {
            matches!(
                m.session,
                Some(SessionView::Working {
                    task: SessionTask::SignOut,
                    step: SessionStep::Clearing,
                    ..
                })
            )
        })
        .await;
        ui.until("signed out", |m| {
            matches!(m.session, Some(SessionView::SignedOut { .. }))
        })
        .await;
    }

    /// Where an invite is required, a sign-up without one fails as the
    /// server's refusal does, and one with an invite goes on: by email, to
    /// a code step that says the invite comps a month.
    #[tokio::test(start_paused = true)]
    async fn requires_an_invite() {
        let client = client(Scenario::InviteRequired);
        let mut ui = Ui::new(&client);
        let sign_up =
            |email: Option<&str>, invite: Option<&str>| Intent::SignUp {
                password: Secret::new("a long and unusual passphrase"),
                email: email.map(str::to_owned),
                invite: invite.map(str::to_owned),
            };
        client.dispatch(sign_up(None, None));
        ui.until("no invite", signed_out_with(ErrorKind::Invite))
            .await;

        client.dispatch(sign_up(Some(EMAIL), Some("K7QM-2XPA-9RTD-4HNC")));
        ui.until("a month", |m| {
            matches!(
                m.session,
                Some(SessionView::AwaitingCode {
                    invite_months: 1,
                    ..
                })
            )
        })
        .await;
        client.dispatch(Intent::CancelCode);
        ui.until("given up", |m| {
            matches!(m.session, Some(SessionView::SignedOut { .. }))
        })
        .await;

        client.dispatch(sign_up(None, Some("K7QM-2XPA-9RTD-4HNC")));
        ui.until("code", |m| {
            matches!(m.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
    }

    /// A sign-up left unfinished shows on the signed-out view; the wrong
    /// password doesn't finish it, any other does, and discarding forgets
    /// it.
    #[tokio::test(start_paused = true)]
    async fn finishes_or_discards_an_unfinished_sign_up() {
        let unfinished = |error: Option<ErrorKind>| {
            move |m: &Mirror| match &m.session {
                Some(SessionView::SignedOut {
                    error: e,
                    sign_up_unfinished: true,
                    keep_unlocked: None,
                }) => e.as_ref().map(|e| e.kind) == error,
                _ => false,
            }
        };
        let sign_up = |password: &str| Intent::SignUp {
            password: Secret::new(password),
            email: None,
            invite: None,
        };
        let client = client(Scenario::SignUpUnfinished);
        let mut ui = Ui::new(&client);
        ui.until("unfinished", unfinished(None)).await;
        client.dispatch(sign_up(WRONG_PASSWORD));
        ui.until("wrong password", unfinished(Some(ErrorKind::BadLogin)))
            .await;
        client.dispatch(sign_up("any other"));
        ui.until("code", |m| {
            matches!(m.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
        client.dispatch(Intent::RecoveryCodeSaved);
        client.dispatch(Intent::SignOut);
        ui.until("finished", |m| {
            matches!(
                m.session,
                Some(SessionView::SignedOut {
                    sign_up_unfinished: false,
                    ..
                })
            )
        })
        .await;

        let client = self::client(Scenario::SignUpUnfinished);
        let mut ui = Ui::new(&client);
        ui.until("unfinished", unfinished(None)).await;
        client.dispatch(Intent::DiscardSignUp);
        ui.until("discarded", |m| {
            matches!(
                m.session,
                Some(SessionView::SignedOut {
                    sign_up_unfinished: false,
                    ..
                })
            )
        })
        .await;
    }

    /// Offline, or refused, the account shows so, and what the user writes
    /// stays pending.
    #[tokio::test(start_paused = true)]
    async fn keeps_writes_while_offline_or_refused() {
        for scenario in [Scenario::SyncOffline, Scenario::SyncRefused] {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("ready", ready).await;
            match (scenario, sync_state(&ui.mirror)) {
                (Scenario::SyncOffline, Some(SyncState::Offline { error })) =>
                    assert_eq!(error.kind, ErrorKind::Network),
                (Scenario::SyncRefused, Some(SyncState::Refused { .. })) => (),
                (_, state) => panic!("{scenario:?}: {state:?}"),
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
            let pending = |m: &Mirror| {
                has(m, |b| matches!(b, BlockContent::PendingSend { .. }))
            };
            ui.until("pending send", pending).await;
            tokio::time::sleep(Duration::from_secs(60)).await;
            ui.until("still pending", pending).await;
            assert!(ui.mirror.chats[0].pending);
        }
    }

    /// The cloud home shows that its start failed, and each wake waits for
    /// a new host to fail the same way.
    #[tokio::test(start_paused = true)]
    async fn fails_to_start_the_cloud_home() {
        let client = client(Scenario::CloudStartFailed);
        let mut ui = Ui::new(&client);
        let cloud = |m: &Mirror| {
            let cloud = m
                .homes
                .iter()
                .find(|h| h.kind == crate::view::HomeKind::Cloud);
            cloud.map(|cloud| (cloud.id.clone(), cloud.state.clone()))
        };
        let failed = |m: &Mirror| {
            matches!(cloud(m), Some((_, HomeState::Failed { .. })))
        };
        ui.until("failed", failed).await;

        let (home, _) = cloud(&ui.mirror).unwrap();
        client.dispatch(Intent::Wake { home });
        ui.until("booting", |m| {
            let booting = HomeState::Waking {
                step: WakeStep::Booting,
            };
            cloud(m).is_some_and(|(_, state)| state == booting)
        })
        .await;
        ui.until("failed again", failed).await;
    }

    /// The cloud home shows that no host has room for it, and each wake
    /// fails so at once.
    #[tokio::test(start_paused = true)]
    async fn finds_no_host_for_the_cloud_home() {
        let client = client(Scenario::CloudNoHost);
        let mut ui = Ui::new(&client);
        let cloud = |m: &Mirror| {
            let cloud = m
                .homes
                .iter()
                .find(|h| h.kind == crate::view::HomeKind::Cloud);
            cloud.map(|cloud| (cloud.id.clone(), cloud.state.clone()))
        };
        let no_room = HomeState::Failed {
            error: ErrorView::no_host_room(),
        };
        let failed = |m: &Mirror| {
            cloud(m).is_some_and(|(_, state)| state == no_room.clone())
        };
        ui.until("failed", failed).await;

        let (home, _) = cloud(&ui.mirror).unwrap();
        client.dispatch(Intent::Wake { home });
        ui.until("placing", |m| {
            let placing = HomeState::Waking {
                step: WakeStep::Placing,
            };
            cloud(m).is_some_and(|(_, state)| state == placing)
        })
        .await;
        ui.until("failed again", failed).await;
    }

    /// The cloud home shows unreachable, with lexe.bot's words, and stays
    /// so: a wake, which the screens don't offer for it, does nothing.
    #[tokio::test(start_paused = true)]
    async fn shows_the_cloud_home_unreachable() {
        let client = client(Scenario::HomeUnreachable);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = |m: &Mirror| {
            let cloud = m.homes.iter().find(|home| home.name == "Cloud");
            cloud.expect("Seeded").clone()
        };
        let unreachable = HomeState::Unreachable {
            error: ErrorView::server_busy(),
        };
        assert_eq!(cloud(&ui.mirror).state, unreachable);

        client.dispatch(Intent::Wake {
            home: cloud(&ui.mirror).id,
        });
        tokio::time::sleep(Ctx::LATENCY * 4).await;
        ui.drain();
        assert_eq!(cloud(&ui.mirror).state, unreachable);
    }

    /// Out of credit, the account says so, waking the cloud home is refused
    /// for it, and a turn ends for want of it, at no charge.
    #[tokio::test(start_paused = true)]
    async fn runs_out_of_credit() {
        use crate::view::HomeKind;

        let client = client(Scenario::NoCredit);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;
        let credits = ui.mirror.credits.clone().unwrap();
        assert!(credits.balance_micro < 0);
        assert_eq!(credit_reason(&credits), Some(WhyOut::BelowZero));
        let words =
            "Your balance is 420 credits below zero. Buy credits to go on.";
        assert_eq!(credits.why_out_message.as_deref(), Some(words));
        let home = |m: &Mirror, kind| {
            m.homes.iter().find(|h| h.kind == kind).cloned().unwrap()
        };

        let cloud = home(&ui.mirror, HomeKind::Cloud).id;
        let refused = |m: &Mirror| {
            matches!(
                home(m, HomeKind::Cloud).state,
                HomeState::Failed { error } if error.kind == ErrorKind::NoCredit
            )
        };
        let waking = |m: &Mirror| {
            matches!(home(m, HomeKind::Cloud).state, HomeState::Waking { .. })
        };
        client.dispatch(Intent::Wake {
            home: cloud.clone(),
        });
        ui.until("refused", refused).await;

        // Focus doesn't ask again while the credit stands; the user does.
        client.dispatch(Intent::Focus { chat: None });
        let woke = ui.until("waking", waking);
        let woke = tokio::time::timeout(Duration::from_secs(2), woke).await;
        assert!(woke.is_err(), "Focus woke it again");
        client.dispatch(Intent::Wake { home: cloud });
        ui.until("waking", waking).await;
        ui.until("refused again", refused).await;

        let laptop = pair_laptop(&client, &mut ui).await;
        client.dispatch(Intent::SelectHome { home: laptop });
        client.dispatch(Intent::Send {
            chat: None,
            text: "Hi".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        ui.until("out of credit", |m| {
            has(m, |b| {
                matches!(
                    b,
                    BlockContent::TurnEnd {
                        outcome: TurnOutcome::NoCredit { .. },
                        ..
                    }
                )
            })
        })
        .await;
        assert_eq!(ui.mirror.credits, Some(credits));
    }

    /// Each plan scenario shows its plan, and why nothing can be spent if it
    /// can't; and the default renews by card, with some of the week's
    /// subscription credits used. Apple's say where Apple's subscription
    /// stands, and while Apple renews the plan or retries its charge, Apple
    /// is what renews it.
    #[tokio::test(start_paused = true)]
    async fn shows_each_plan() {
        let cases = [
            (Scenario::SignedIn, None),
            (Scenario::PlanNone, Some(WhyOut::NoPlan)),
            (Scenario::PlanUsedUp, Some(WhyOut::UsedUp)),
            (Scenario::PlanLapsed, Some(WhyOut::Ended)),
            (Scenario::PlanCancelled, None),
            (Scenario::PlanComped, None),
            (Scenario::PlanApple, None),
            (Scenario::PlanAppleEnds, None),
            (Scenario::PlanAppleThenCard, None),
            (Scenario::PlanAppleRetrying, Some(WhyOut::Retrying)),
        ];
        for (scenario, why_out) in cases {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("the credit", |m| m.credits.is_some()).await;
            let credits = ui.mirror.credits.clone().unwrap();
            assert_eq!(credit_reason(&credits), why_out, "{scenario:?}");
            let balance_micro = credits.balance_micro;
            let refused = why_out.map(|why| {
                ErrorView::no_credit(Some(why), balance_micro, None, Pays::Here)
            });
            let message = refused.map(|error| error.message);
            assert_eq!(credits.why_out_message, message, "{scenario:?}");
            assert_eq!(credits.offer.plan_price, "$25");
            assert_eq!(credits.offer.allowance, "5,000 credits");
            let Some(plan) = credits.plan else {
                assert_eq!(scenario, Scenario::PlanNone);
                continue;
            };
            let active = match plan.standing {
                PlanStanding::Active { renews, free, .. } =>
                    Some((renews, free)),
                _ => None,
            };
            match scenario {
                Scenario::SignedIn => {
                    assert_eq!(active, Some((true, false)));
                    assert_eq!(credits.methods.plan, Some(PayWith::Card));
                    let allowance = plan.allowance.unwrap();
                    assert_eq!(allowance.percent_used, 40);
                    assert_eq!(allowance.left, "3,000");
                    assert!(!allowance.used_up);
                    let summary = credits.summary.unwrap();
                    assert_eq!(
                        (summary.left, summary.weekly_left, summary.saved),
                        (15_345, 3_000, 12_345)
                    );
                }
                Scenario::PlanUsedUp => {
                    assert_eq!(credits.balance, "0 credits");
                    let allowance = plan.allowance.unwrap();
                    assert!(allowance.used_up);
                    let over = allowance.over.as_deref();
                    assert_eq!(over, Some("1,234 credits"));
                }
                Scenario::PlanLapsed => {
                    assert_eq!(plan.allowance, None);
                    let PlanStanding::Ended { comeback, .. } = plan.standing
                    else {
                        panic!("Not ended: {:?}", plan.standing);
                    };
                    assert_eq!(
                        (comeback.months, comeback.price.as_str()),
                        (1, "$25")
                    );
                }
                Scenario::PlanCancelled =>
                    assert_eq!(active, Some((false, false))),
                Scenario::PlanComped =>
                    assert_eq!(active.map(|a| a.1), Some(true)),
                Scenario::PlanApple => {
                    assert_eq!(active, Some((true, false)));
                    assert_eq!(plan.apple, Some(AppleRenewal::Renews));
                }
                Scenario::PlanAppleEnds => {
                    assert_eq!(active, Some((false, false)));
                    assert_eq!(plan.apple, Some(AppleRenewal::Ends));
                }
                Scenario::PlanAppleThenCard => {
                    assert_eq!(active, Some((true, false)));
                    assert_eq!(plan.apple, Some(AppleRenewal::Ends));
                    assert_eq!(credits.methods.plan, Some(PayWith::Card));
                }
                Scenario::PlanAppleRetrying => {
                    assert_eq!(plan.apple, Some(AppleRenewal::Retrying));
                    assert!(
                        matches!(plan.standing, PlanStanding::Retrying { .. }),
                        "{:?}",
                        plan.standing,
                    );
                }
                _ => unreachable!("Not a case"),
            }
        }
    }

    /// Each free scenario shows what can be spent and whether Cloud goes on
    /// without its computer.
    #[tokio::test(start_paused = true)]
    async fn shows_each_free_day() {
        let cases = [
            (Scenario::FirstChatFree, 62, 0, None),
            (Scenario::FreeDayLeft, 62, 0, None),
            (Scenario::FreeDaySpent, 0, 0, Some(WhyOut::DaySpent)),
            (Scenario::FreeDoor, 0, 0, Some(WhyOut::Door)),
            (Scenario::FreeTrial, 2_462, 2_400, None),
            (Scenario::FreeComputerSpent, 62, 0, None),
        ];
        for (scenario, left, saved, why_out) in cases {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("the credit", |m| m.credits.is_some()).await;
            let credits = ui.mirror.credits.clone().unwrap();
            assert_eq!(credit_reason(&credits), why_out, "{scenario:?}");
            assert_eq!(credits.plan, None);
            let summary = credits.summary.unwrap();
            assert_eq!(
                (summary.left, summary.saved),
                (left, saved),
                "{scenario:?}"
            );
            let trial = scenario == Scenario::FreeTrial;
            let free = credits.free.expect("On the free tier");
            assert_eq!(free.balance.is_some(), trial, "{scenario:?}");
            let spent = scenario == Scenario::FreeComputerSpent;
            assert_eq!(summary.computer_spent, spent, "{scenario:?}");
        }
    }

    /// On the free tier, the fake's homes run its cheapest model alone,
    /// which a new chat shows, and a picker shows the others as a plan's.
    /// A plan account's picker shows each as its own.
    #[tokio::test]
    async fn runs_one_model_on_the_free_tier() {
        let plan = Some("With a plan".to_owned());
        for (scenario, free) in [
            (Scenario::FirstChatFree, true),
            (Scenario::FreeDayLeft, true),
            (Scenario::SignedIn, false),
        ] {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            let shown = |m: &Mirror| {
                m.credits.is_some()
                    && m.settings.is_some()
                    && !m.models.is_empty()
            };
            ui.until("the models", shown).await;
            for model in &ui.mirror.models {
                let id = &model.id;
                let expected = match free && id != script::MODEL {
                    true => plan.clone(),
                    false => None,
                };
                assert_eq!(model.with_plan, expected, "{scenario:?} {id}");
            }
            if free {
                let settings = ui.mirror.settings.as_ref().unwrap();
                let new_chat = settings.new_chat_model.as_deref();
                assert_eq!(new_chat, Some(script::MODEL));
            }
        }
    }

    /// A free account's new chat goes to the cloud home, which wakes
    /// without its computer on the day's free credits, which its turn
    /// takes, and serves no files; or on a trial's credit with its
    /// computer, whose turn takes the balance.
    #[tokio::test(start_paused = true)]
    async fn spends_the_free_tiers_pools() {
        use crate::view::HomeKind;

        let cases = [(Scenario::FreeDayLeft, 31), (Scenario::FreeTrial, 2_368)];
        for (scenario, expected) in cases {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("the credit", |m| m.credits.is_some()).await;
            let cloud = |m: &Mirror| {
                m.homes.iter().find(|h| h.kind == HomeKind::Cloud).cloned()
            };
            assert!(cloud(&ui.mirror).unwrap().selected, "{scenario:?}");
            let on_computer = scenario == Scenario::FreeTrial;
            let pool = |m: &Mirror| {
                let summary = m.credits.as_ref()?.summary.as_ref()?;
                Some(if on_computer {
                    summary.saved
                } else {
                    summary.left - summary.saved
                })
            };
            let before = pool(&ui.mirror).expect("Initial credit");
            assert_eq!(before, if on_computer { 2_400 } else { 62 });

            // A reply that ends the turn, which is charged as it ends.
            client.dispatch(Intent::Send {
                chat: None,
                text: "A quick one".to_owned(),
                model: None,
                effort: None,
                names_effort: false,
                attachments: Vec::new(),
                bot: None,
            });
            ui.until("answered", |m| {
                has(m, |b| {
                    matches!(
                        b,
                        BlockContent::Assistant {
                            streaming: false,
                            ..
                        }
                    )
                })
            })
            .await;
            // The turn's charge, as the read after it shows.
            let charged = format!("{scenario:?}'s charge");
            ui.until(&charged, |m| pool(m) == Some(expected)).await;

            // Its files, which it serves only on its computer.
            let files = cloud(&ui.mirror).unwrap().files;
            let served = (files.changes_files, files.has_trash);
            assert_eq!(served, (on_computer, on_computer), "{scenario:?}");
        }
    }

    /// A wallet may be connected where the offer takes one: in each wallet
    /// scenario and `signed_in`, but not `no_credit`, whose server takes
    /// cards alone.
    #[tokio::test(start_paused = true)]
    async fn says_whether_a_wallet_may_be_connected() {
        let cases = [
            (Scenario::SignedIn, true),
            (Scenario::WalletConnected, true),
            (Scenario::WalletRetrying, true),
            (Scenario::WalletRevoked, true),
            (Scenario::WalletExpired, true),
            (Scenario::ConnectRejected, true),
            (Scenario::ConnectExpires, true),
            (Scenario::WalletWaits, true),
            (Scenario::WalletChargeSlow, true),
            (Scenario::WalletChargeFails, true),
            (Scenario::NoCredit, false),
        ];
        for (scenario, connect_wallet) in cases {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("the credit", |m| m.credits.is_some()).await;
            let can = &ui.mirror.credits.as_ref().unwrap().can;
            assert_eq!(can.connect_wallet, connect_wallet, "{scenario:?}");
        }
    }

    /// Each wallet scenario shows the connected wallet as it stands, the
    /// plan's pick: one that can't pay leaves the switch on.
    #[tokio::test(start_paused = true)]
    async fn shows_the_connected_wallet() {
        let cases = [
            (Scenario::SignedIn, None),
            (Scenario::WalletConnected, Some(WalletStanding::Ready)),
            (
                Scenario::WalletRetrying,
                Some(WalletStanding::Retrying {
                    why: "The wallet has too little to pay $25".to_owned(),
                    at: 0,
                }),
            ),
            (
                Scenario::WalletRevoked,
                Some(WalletStanding::Revoked {
                    why: "The connection was revoked in the wallet".to_owned(),
                }),
            ),
            (Scenario::WalletExpired, Some(WalletStanding::Expired)),
        ];
        for (scenario, standing) in cases {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("the credit", |m| m.credits.is_some()).await;
            let credits = ui.mirror.credits.clone().unwrap();
            let methods = credits.methods;
            let Some(standing) = standing else {
                assert_eq!(methods.wallets, []);
                assert_eq!(methods.plan, Some(PayWith::Card));
                continue;
            };
            let [wallet] = &methods.wallets[..] else {
                panic!("Not one wallet: {:?}", methods.wallets);
            };
            let (kind, name) = match scenario {
                Scenario::WalletExpired => (WalletKind::Nwc, "Alby Hub"),
                _ => (WalletKind::Lexe, "Lexe"),
            };
            assert_eq!((wallet.kind, wallet.name.as_str()), (kind, name));
            let expires = wallet.expires_at.is_some();
            assert_eq!(expires, scenario == Scenario::WalletExpired);
            let plan = credits.plan.unwrap().standing;
            // The next try is after the months paid for ended, a few hours
            // on, which only it says.
            let shown = match wallet.standing.clone() {
                WalletStanding::Retrying { why, at } => {
                    let PlanStanding::Due { due } = &plan else {
                        panic!("{scenario:?}: {plan:?}");
                    };
                    assert!(at > due.since, "{scenario:?}");
                    WalletStanding::Retrying { why, at: 0 }
                }
                standing => standing,
            };
            assert_eq!(shown, standing, "{scenario:?}");
            // A wallet that can't pay stays the plan's pick, its switch on.
            let pick = Some(PayWith::Wallet { id: wallet.id });
            assert_eq!(methods.plan, pick, "{scenario:?}");
            let renews = match plan {
                PlanStanding::Active { renews, .. } => renews,
                PlanStanding::Due { .. } => true,
                standing => panic!("{scenario:?}: {standing:?}"),
            };
            assert!(renews, "{scenario:?}");
        }
    }

    /// A flow opens at its link, and a few seconds later its wallet
    /// connects, refuses it, or nobody approved it, as the scenario says.
    #[tokio::test(start_paused = true)]
    async fn connects_a_wallet_as_each_scenario_says() {
        let cases = [
            (Scenario::SignedIn, ConnectState::Connected),
            (
                Scenario::ConnectRejected,
                ConnectState::Rejected {
                    why: Some("Your wallet declined the request.".to_owned()),
                },
            ),
            (Scenario::ConnectExpires, ConnectState::Expired),
        ];
        let state = |m: &Mirror| {
            let connect = m.credits.as_ref()?.connect.as_ref();
            connect.map(|connect| connect.state.clone())
        };
        for (scenario, ended) in cases {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("the credit", |m| m.credits.is_some()).await;
            client.dispatch(connect(ConnectHow::Nwc {
                wallet: NwcWallet::Zeus,
            }));
            ui.until("the link", |m| {
                matches!(
                    state(m),
                    Some(ConnectState::Open { link, .. })
                        if link.expose().starts_with("nostr+walletauth://")
                )
            })
            .await;
            ui.until("its end", |m| state(m) == Some(ended.clone()))
                .await;
            let wallets = &ui.mirror.credits.as_ref().unwrap().methods.wallets;
            let connected = ended == ConnectState::Connected;
            assert_eq!(!wallets.is_empty(), connected, "{scenario:?}");
        }
    }

    /// In `wallet_waits`, a flow stays open until it is ended, as asked.
    #[tokio::test(start_paused = true)]
    async fn ends_a_waiting_flow_as_asked() {
        let state = |m: &Mirror| {
            let connect = m.credits.as_ref()?.connect.as_ref();
            connect.map(|connect| connect.state.clone())
        };
        let open =
            |m: &Mirror| matches!(state(m), Some(ConnectState::Open { .. }));
        let client = client(Scenario::WalletWaits);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;

        // An end from before the flow opened isn't its own.
        client.end_wallet(WalletEnd::Expire);
        client.dispatch(connect(ConnectHow::Lexe));
        ui.until("the link", open).await;
        tokio::time::sleep(Duration::from_secs(2 * Ctx::FLOW_SECS)).await;
        assert!(open(&ui.mirror));

        client.end_wallet(WalletEnd::Refuse);
        ui.until("the refusal", |m| {
            matches!(state(m), Some(ConnectState::Rejected { .. }))
        })
        .await;
        client.dispatch(connect(ConnectHow::Lexe));
        ui.until("the link again", open).await;
        client.end_wallet(WalletEnd::Expire);
        ui.until("its expiry", |m| state(m) == Some(ConnectState::Expired))
            .await;
        client.dispatch(connect(ConnectHow::Lexe));
        ui.until("the link once more", open).await;
        client.end_wallet(WalletEnd::Approve);
        ui.until("the wallet", |m| {
            m.credits
                .as_ref()
                .is_some_and(|c| !c.methods.wallets.is_empty())
        })
        .await;
    }

    /// A wallet's page returning completes its flow; a pasted string that
    /// isn't NWC's fails, and one that is connects; and removing the wallet
    /// that paid for the plan leaves it nothing to pay by.
    #[tokio::test(start_paused = true)]
    async fn completes_pastes_and_removes() {
        let client = client(Scenario::WalletConnected);
        let mut ui = Ui::new(&client);
        let newest =
            |m: &Mirror| m.credits.as_ref()?.methods.wallets.last().cloned();
        ui.until("the wallet", |m| newest(m).is_some()).await;
        let connect = |m: &Mirror| m.credits.as_ref()?.connect.clone();

        let id = newest(&ui.mirror).unwrap().id;
        client.dispatch(Intent::RemoveWallet { id });
        ui.until("removed", |m| newest(m).is_none()).await;
        assert_eq!(ui.mirror.credits.as_ref().unwrap().methods.plan, None);

        client.dispatch(Intent::WalletReturned {
            query: "flow=fake-9&pubkey=ab12&relay=wss://relay.invalid"
                .to_owned(),
        });
        ui.until("completed", |m| {
            connect(m).is_some_and(|c| c.state == ConnectState::Connected)
        })
        .await;
        let by = ConnectBy::Nwc { wallet: None };
        assert_eq!(connect(&ui.mirror).unwrap().by, by);
        assert_eq!(newest(&ui.mirror).unwrap().name, "relay.invalid");

        let paste = |uri: &str| {
            self::connect(ConnectHow::Pasted {
                uri: Secret::new(uri.to_owned()),
                wallet: Some(NwcWallet::Coinos),
            })
        };
        client.dispatch(paste("https://wallet.invalid/"));
        ui.until("refused", |m| {
            let state = connect(m).map(|c| c.state);
            matches!(state, Some(ConnectState::Failed { .. }))
        })
        .await;
        client.dispatch(paste("nostr+walletconnect://wallet.invalid"));
        ui.until("pasted", |m| {
            connect(m).is_some_and(|c| c.state == ConnectState::Connected)
        })
        .await;
        assert_eq!(newest(&ui.mirror).unwrap().name, "Coinos");
    }

    /// Without a plan, a turn ends out of credit, whatever the credit, and
    /// says why.
    #[tokio::test(start_paused = true)]
    async fn spends_nothing_without_a_plan() {
        let client = client(Scenario::PlanNone);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;
        assert!(ui.mirror.credits.as_ref().unwrap().balance_micro > 0);
        let laptop = pair_laptop(&client, &mut ui).await;
        client.dispatch(Intent::SelectHome { home: laptop });
        client.dispatch(Intent::Send {
            chat: None,
            text: "Hi".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        let words =
            ErrorView::no_credit(Some(WhyOut::NoPlan), 0, None, Pays::Here)
                .message;
        ui.until("out of credit", |m| {
            has(m, |b| {
                matches!(
                    b,
                    BlockContent::TurnEnd {
                        outcome: TurnOutcome::NoCredit { message },
                        ..
                    } if *message == words
                )
            })
        })
        .await;
    }

    /// In `plan_none`, a sign-up makes an account without a plan, as on the
    /// server, whose credit is read a moment after it opens.
    #[tokio::test(start_paused = true)]
    async fn signs_up_without_a_plan() {
        let client = client(Scenario::PlanNone);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        client.dispatch(Intent::SignOut);
        ui.until("signed out", |m| {
            matches!(m.session, Some(SessionView::SignedOut { .. }))
        })
        .await;

        client.dispatch(Intent::SignUp {
            password: Secret::new("a long and unusual passphrase"),
            email: None,
            invite: None,
        });
        ui.until("code", |m| {
            matches!(m.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
        client.dispatch(Intent::RecoveryCodeSaved);
        ui.until("ready", ready).await;
        assert_eq!(ui.mirror.credits, None);
        ui.until("the credit", |m| m.credits.is_some()).await;
        let credits = ui.mirror.credits.as_ref().unwrap();
        assert_eq!(credit_reason(credits), Some(WhyOut::NoPlan));
        assert_eq!(credits.plan, None);
    }

    /// A checkout opens a page that resolves to nothing, and once it is
    /// paid, the plan runs and its card pays for it and for extra credits:
    /// for two months, as the offer's month free follows the first, which
    /// the offer then has no more. Extra credits after it are bought. Each
    /// shows at the top of the open history.
    #[tokio::test(start_paused = true)]
    async fn pays_for_the_plan_then_a_top_up() {
        let client = client(Scenario::CheckoutPaid);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;
        let offer = &ui.mirror.credits.as_ref().unwrap().offer;
        assert_eq!(offer.plan_free_months, 1);
        client.dispatch(Intent::OpenCredits);
        let newest = |kind| {
            move |m: &Mirror| {
                let history = m.credit_history.as_ref();
                let first = history.and_then(|h| h.entries.first());
                first.is_some_and(|entry| entry.kind == kind)
            }
        };
        ui.until("the history", |m| {
            m.credit_history.as_ref().is_some_and(|h| !h.loading)
        })
        .await;

        client.dispatch(Intent::PayPlan { by: PayWith::Card });
        ui.until("the page", |m| {
            payment(m).is_some_and(|p| match &p.state {
                PaymentState::Ready { url, .. } =>
                    url.starts_with("https://checkout.invalid/"),
                _ => false,
            })
        })
        .await;
        let paying = payment(&ui.mirror).unwrap();
        assert_eq!(paying.price.as_deref(), Some("$25"));
        assert_eq!(paying.months, Some(1));
        ui.until("paid", |m| {
            payment(m).is_some_and(|p| {
                matches!(
                    p.state,
                    PaymentState::Paid {
                        paid_until: Some(_)
                    }
                )
            })
        })
        .await;
        let credits = ui.mirror.credits.clone().unwrap();
        assert_eq!(credit_reason(&credits), None);
        assert_eq!(credits.methods.plan, Some(PayWith::Card));
        assert_eq!(credits.methods.top_up, Some(PayWith::Card));
        ui.until("the payment", newest(CreditKind::Payment)).await;
        // Its months run from when it was paid.
        let paid_at = ui.mirror.credit_history.as_ref().unwrap().entries[0].at;
        let standing = credits.plan.as_ref().unwrap().standing.clone();
        let PlanStanding::Active { until, .. } = standing else {
            unreachable!("Active, as paid");
        };
        assert_eq!(until, paid_at + 2 * World::MONTH_SECS);
        assert_eq!(credits.offer.plan_free_months, 0);

        client.dispatch(Intent::DismissPayment);
        client.dispatch(Intent::BuyCredits {
            cents: 2_500,
            by: PayWith::Card,
        });
        let before = credits.balance_micro;
        ui.until("the top-up", |m| {
            payment(m).is_some_and(|p| {
                matches!(p.state, PaymentState::Paid { paid_until: None })
            })
        })
        .await;
        let paying = payment(&ui.mirror).unwrap();
        assert_eq!(paying.buys.as_deref(), Some("25,000 credits"));
        let credits = ui.mirror.credits.as_ref().unwrap();
        assert_eq!(credits.balance_micro - before, 25_000_000);
        ui.until("the top-up", newest(CreditKind::TopUp)).await;
    }

    /// The connected wallet pays for extra credits at once. Slow, it
    /// charges a while for the plan, then pays, and renews the plan; or it
    /// refuses, with its words.
    #[tokio::test(start_paused = true)]
    async fn pays_by_the_wallet_as_each_scenario_says() {
        let wallet = |m: &Mirror| {
            let wallets = &m.credits.as_ref()?.methods.wallets;
            wallets
                .first()
                .map(|wallet| PayWith::Wallet { id: wallet.id })
        };
        let client = client(Scenario::WalletConnected);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;
        let credits = ui.mirror.credits.clone().unwrap();
        let by = wallet(&ui.mirror).unwrap();
        assert_eq!(credits.methods.top_up, Some(by));
        client.dispatch(Intent::BuyCredits { cents: 2_500, by });
        ui.until("the top-up", |m| {
            let balance = m.credits.as_ref().unwrap().balance_micro;
            balance == credits.balance_micro + 25_000_000
        })
        .await;
        let paying = payment(&ui.mirror).unwrap();
        assert_eq!(paying.method, PayMethod::Wallet);
        assert_eq!(paying.sats, Some(25_000));
        assert_eq!(paying.state, PaymentState::Paid { paid_until: None });

        let cases = [
            (Scenario::WalletChargeSlow, None),
            (
                Scenario::WalletChargeFails,
                Some("The wallet has too little to pay"),
            ),
        ];
        for (scenario, failure) in cases {
            let client = self::client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("the credit", |m| m.credits.is_some()).await;
            let by = wallet(&ui.mirror).unwrap();
            client.dispatch(Intent::PayPlan { by });
            ui.until("charging", |m| {
                payment(m).is_some_and(|p| p.state == PaymentState::Charging)
            })
            .await;
            ui.until("settled", |m| {
                payment(m).is_some_and(|p| match &p.state {
                    PaymentState::Paid { paid_until } =>
                        failure.is_none() && paid_until.is_some(),
                    PaymentState::Failed { error, .. } =>
                        failure == Some(error.message.as_str()),
                    _ => false,
                })
            })
            .await;
            let plan = ui.mirror.credits.as_ref().unwrap().plan.as_ref();
            let renews = plan.is_some_and(|plan| {
                matches!(plan.standing, PlanStanding::Active { renews, .. } if renews)
            });
            assert_eq!(renews, failure.is_none(), "{scenario:?}");
        }
    }

    /// In `wallet_waits`, a charge and an invoice wait until they are ended,
    /// as asked: the plan and a top-up, each from start to paid.
    #[tokio::test(start_paused = true)]
    async fn ends_a_waiting_payment_as_asked() {
        let state = |m: &Mirror| payment(m).map(|p| p.state.clone());
        let charging = |m: &Mirror| state(m) == Some(PaymentState::Charging);
        let invoice =
            |m: &Mirror| matches!(state(m), Some(PaymentState::Invoice { .. }));
        let paid =
            |m: &Mirror| matches!(state(m), Some(PaymentState::Paid { .. }));
        let later = || tokio::time::sleep(Duration::from_secs(24 * 60 * 60));
        let client = client(Scenario::WalletWaits);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;
        client.dispatch(connect(ConnectHow::Lexe));
        ui.until("the link", |m| {
            let connect = m.credits.as_ref().unwrap().connect.as_ref();
            connect
                .is_some_and(|c| matches!(c.state, ConnectState::Open { .. }))
        })
        .await;
        client.end_wallet(WalletEnd::Approve);
        let wallets =
            |m: &Mirror| m.credits.as_ref().unwrap().methods.wallets.clone();
        ui.until("the wallet", |m| !wallets(m).is_empty()).await;

        // The plan, charged to the wallet: refused, then paid.
        let id = wallets(&ui.mirror)[0].id;
        let plan = Intent::PayPlan {
            by: PayWith::Wallet { id },
        };
        client.dispatch(plan.clone());
        ui.until("the charge", charging).await;
        later().await;
        assert!(charging(&ui.mirror));
        client.end_wallet(WalletEnd::Refuse);
        ui.until("the refusal", |m| {
            matches!(state(m), Some(PaymentState::Failed { .. }))
        })
        .await;
        client.dispatch(plan);
        ui.until("the charge again", charging).await;
        client.end_wallet(WalletEnd::Approve);
        ui.until("the plan", paid).await;

        // Extra credits by invoice: expired, then paid.
        let top_up = Intent::BuyCredits {
            cents: 2_500,
            by: PayWith::Invoice,
        };
        client.dispatch(top_up.clone());
        ui.until("the invoice", invoice).await;
        later().await;
        assert!(invoice(&ui.mirror));
        client.end_wallet(WalletEnd::Expire);
        ui.until("its expiry", |m| state(m) == Some(PaymentState::Expired))
            .await;
        client.dispatch(top_up);
        ui.until("the invoice again", invoice).await;
        client.end_wallet(WalletEnd::Approve);
        ui.until("the top-up", paid).await;
    }

    /// A top-up by invoice shows the invoice, which is paid or expires a few
    /// seconds later, as the scenario says.
    #[tokio::test(start_paused = true)]
    async fn tops_up_by_invoice_as_each_scenario_says() {
        let paid = PaymentState::Paid { paid_until: None };
        let cases = [
            (Scenario::InvoicePaid, paid, 25_000_000),
            (Scenario::InvoiceExpires, PaymentState::Expired, 0),
        ];
        for (scenario, settled, added) in cases {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("the credit", |m| m.credits.is_some()).await;
            let credits = ui.mirror.credits.clone().unwrap();
            assert!(credits.can.invoice);
            client.dispatch(Intent::BuyCredits {
                cents: 2_500,
                by: PayWith::Invoice,
            });
            ui.until("the invoice", |m| {
                payment(m).is_some_and(|p| {
                    matches!(p.state, PaymentState::Invoice { .. })
                })
            })
            .await;
            let paying = payment(&ui.mirror).unwrap().clone();
            assert_eq!(paying.sats, Some(25_000));
            let PaymentState::Invoice { invoice, sats, .. } = paying.state
            else {
                unreachable!("An invoice");
            };
            assert!(invoice.starts_with("lnbc1fake"));
            assert_eq!(sats, 25_000);

            ui.until("settled", |m| {
                payment(m).is_some_and(|p| p.state == settled)
            })
            .await;
            let balance = ui.mirror.credits.as_ref().unwrap().balance_micro;
            assert_eq!(balance, credits.balance_micro + added, "{scenario:?}");
        }
    }

    /// A home refused for want of credit shows so until the plan is paid.
    /// Then it is woken again, whether focus is on it or on a machine home.
    #[tokio::test(start_paused = true)]
    async fn wakes_a_refused_home_once_paid() {
        use crate::view::HomeKind;

        for focused in [true, false] {
            let client = client(Scenario::CheckoutPaid);
            let mut ui = Ui::new(&client);
            ui.until("the credit", |m| m.credits.is_some()).await;
            let home = |m: &Mirror, kind| {
                m.homes.iter().find(|h| h.kind == kind).cloned().unwrap()
            };
            let cloud = |m: &Mirror| home(m, HomeKind::Cloud).state;
            if !focused {
                let laptop = home(&ui.mirror, HomeKind::Machine).id;
                client.dispatch(Intent::SelectHome { home: laptop });
            }
            let home = home(&ui.mirror, HomeKind::Cloud).id;
            client.dispatch(Intent::Wake { home });
            ui.until("refused", |m| {
                matches!(
                    cloud(m),
                    HomeState::Failed { error }
                        if error.kind == ErrorKind::NoCredit
                )
            })
            .await;

            client.dispatch(Intent::PayPlan { by: PayWith::Card });
            ui.until("woken", |m| matches!(cloud(m), HomeState::Waking { .. }))
                .await;
        }
    }

    /// Without a plan, focus asks no wake, and the cloud home shows asleep.
    /// Once a payment starts the plan, the home is woken, though no wake was
    /// refused.
    #[tokio::test(start_paused = true)]
    async fn wakes_once_the_plan_starts() {
        use crate::view::HomeKind;

        let client = client(Scenario::CheckoutPaid);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;
        let credits = ui.mirror.credits.as_ref().unwrap();
        assert_eq!(credit_reason(credits), Some(WhyOut::NoPlan));
        assert_eq!(credits.plan, None);
        let cloud = |m: &Mirror| {
            let cloud = m.homes.iter().find(|h| h.kind == HomeKind::Cloud);
            cloud.unwrap().state.clone()
        };
        let waking = |m: &Mirror| matches!(cloud(m), HomeState::Waking { .. });

        client.dispatch(Intent::Focus { chat: None });
        let woke = ui.until("waking", waking);
        let woke = tokio::time::timeout(Duration::from_secs(10), woke);
        assert!(woke.await.is_err(), "Focus woke it");
        assert_eq!(cloud(&ui.mirror), HomeState::Asleep);

        client.dispatch(Intent::PayPlan { by: PayWith::Card });
        ui.until("woken", waking).await;
        assert_eq!(credit_reason(ui.mirror.credits.as_ref().unwrap()), None);
    }

    /// A message sent while the account can spend nothing waits on its
    /// asleep cloud home. Once a payment starts the plan, that home is woken
    /// and answers it, though focus has moved to another home.
    #[tokio::test(start_paused = true)]
    async fn answers_a_waiting_send_once_paid() {
        use crate::view::HomeKind;

        let client = client(Scenario::CheckoutPaid);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;
        let home = |m: &Mirror, kind| {
            m.homes.iter().find(|h| h.kind == kind).cloned().unwrap()
        };
        client.dispatch(Intent::Send {
            chat: None,
            text: "A quick one".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        ui.until("the new chat", |m| m.chat.is_some()).await;
        let chat = ui.mirror.chat.as_ref().unwrap().id.clone();
        tokio::time::sleep(Duration::from_secs(10)).await;
        ui.drain();
        let cloud = home(&ui.mirror, HomeKind::Cloud);
        assert_eq!(cloud.state, HomeState::Asleep);

        let laptop = home(&ui.mirror, HomeKind::Machine).id;
        client.dispatch(Intent::SelectHome { home: laptop });
        client.dispatch(Intent::OpenChat { chat: None });
        client.dispatch(Intent::PayPlan { by: PayWith::Card });
        ui.until("woken", |m| {
            matches!(home(m, HomeKind::Cloud).state, HomeState::Waking { .. })
        })
        .await;
        client.dispatch(Intent::OpenChat { chat: Some(chat) });
        ui.until("answered", |m| {
            has(m, |b| {
                matches!(
                    b,
                    BlockContent::Assistant {
                        streaming: false,
                        ..
                    }
                )
            })
        })
        .await;
    }

    /// A checkout's page fails or closes unpaid, and the plan stays none.
    #[tokio::test(start_paused = true)]
    async fn fails_or_expires_a_checkout() {
        let cases = [
            (Scenario::CheckoutFails, "failed"),
            (Scenario::CheckoutExpires, "expired"),
        ];
        for (scenario, what) in cases {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("the credit", |m| m.credits.is_some()).await;
            client.dispatch(Intent::PayPlan { by: PayWith::Card });
            ui.until("the page", |m| {
                payment(m).is_some_and(|p| {
                    matches!(p.state, PaymentState::Ready { .. })
                })
            })
            .await;
            ui.until(what, |m| {
                payment(m).is_some_and(|p| match scenario {
                    Scenario::CheckoutFails =>
                        matches!(p.state, PaymentState::Failed { .. }),
                    _ => p.state == PaymentState::Expired,
                })
            })
            .await;
            assert_eq!(ui.mirror.credits.as_ref().unwrap().plan, None);
        }
    }

    /// The Customer Portal's page resolves to nothing.
    #[tokio::test(start_paused = true)]
    async fn opens_the_portal() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;

        client.dispatch(Intent::OpenPortal);
        let url = Ctx::PORTAL_URL.to_owned();
        let ready = Some(PortalView::Ready { url });
        let portal = |m: &Mirror| m.credits.as_ref().unwrap().portal.clone();
        ui.until("the portal", |m| portal(m) == ready).await;
        assert!(Ctx::PORTAL_URL.starts_with("https://portal.invalid/"));
    }

    /// The iPhone app's purchases apply once each: the plan's, which Apple
    /// then renews, and a pack's, whose credit shows. Another account's, a
    /// sandbox's and one the fake can't read apply nothing. While Apple
    /// renews the plan, a card's renewal is refused.
    #[tokio::test(start_paused = true)]
    async fn applies_apples_purchases() {
        /// Where Apple's subscription for the plan stands, and the plan.
        fn renews(m: &Mirror) -> Option<(AppleRenewal, &PlanStanding)> {
            let plan = m.credits.as_ref()?.plan.as_ref()?;
            Some((plan.apple?, &plan.standing))
        }

        let client = client(Scenario::PlanNone);
        let mut ui = Ui::new(&client);
        ui.until("the credit", |m| m.credits.is_some()).await;
        let balance = ui.mirror.credits.as_ref().unwrap().balance_micro;

        let apple = OFFER.apple.clone().unwrap();
        let (plan, pack) = (&apple.plan_product, &apple.packs[0].product);
        let jws = |id: &str, product: &str, token: &str, sandbox: bool| {
            let bought = json!({
                "id": id,
                "product": product,
                "token": token,
                "sandbox": sandbox,
            });
            format!("fake-jws:{bought}")
        };
        let other = "0f6e5d4c-3b2a-4190-8f7e-6d5c4b3a2918";
        let sent = vec![
            jws("1", plan, APPLE_TOKEN, false),
            jws("2", pack, APPLE_TOKEN, false),
            jws("3", plan, other, false),
            jws("4", pack, APPLE_TOKEN, true),
            jws("5", "bot.lexe.mug", APPLE_TOKEN, false),
            "eyJh.eyJi.c2ln".to_owned(),
        ];
        let outcomes = client.apple_transactions(sent).await.unwrap();
        let expected = [
            view::AppleOutcome::Credited,
            view::AppleOutcome::Credited,
            view::AppleOutcome::OtherAccount,
            view::AppleOutcome::Sandbox,
            view::AppleOutcome::Refused,
            view::AppleOutcome::Refused,
        ];
        assert_eq!(outcomes, expected);
        ui.until("Apple's plan", |m| renews(m).is_some()).await;
        let credits = ui.mirror.credits.clone().unwrap();
        assert_eq!(credit_reason(&credits), None);
        assert_eq!(credits.balance_micro, balance + 10_000_000);
        let (renewal, standing) = renews(&ui.mirror).unwrap();
        assert_eq!(renewal, AppleRenewal::Renews);
        assert!(matches!(
            standing,
            PlanStanding::Active { renews: true, .. }
        ));

        let again = vec![jws("1", plan, APPLE_TOKEN, false)];
        let outcomes = client.apple_transactions(again).await;
        assert_eq!(outcomes, Ok(vec![view::AppleOutcome::Already]));

        client.dispatch(Intent::SetRenewal { renews: true });
        tokio::time::sleep(Ctx::LATENCY * 2).await;
        ui.drain();
        assert_eq!(ui.errors, [World::apple_renews_refusal()]);
    }

    /// A renewing plan's renewal stops and resumes by its card. In
    /// `resume_refused`, resuming is refused as nothing can renew the plan,
    /// which then has nothing to pay by.
    #[tokio::test(start_paused = true)]
    async fn stops_and_resumes_the_renewal() {
        let renews = |m: &Mirror| {
            let plan = m.credits.as_ref()?.plan.as_ref()?;
            match plan.standing {
                PlanStanding::Active { renews, .. } => Some(renews),
                _ => None,
            }
        };
        let pays = |m: &Mirror| m.credits.as_ref().unwrap().methods.plan;

        let renewing = client(Scenario::SignedIn);
        let mut ui = Ui::new(&renewing);
        ui.until("the credit", |m| renews(m) == Some(true)).await;
        renewing.dispatch(Intent::SetRenewal { renews: false });
        ui.until("stopped", |m| renews(m) == Some(false)).await;
        renewing.dispatch(Intent::SetRenewal { renews: true });
        ui.until("resumed", |m| renews(m) == Some(true)).await;
        assert_eq!(pays(&ui.mirror), Some(PayWith::Card));
        assert!(ui.errors.is_empty(), "{:?}", ui.errors);

        let refused = client(Scenario::ResumeRefused);
        let mut ui = Ui::new(&refused);
        ui.until("the credit", |m| renews(m) == Some(false)).await;
        refused.dispatch(Intent::SetRenewal { renews: true });
        tokio::time::sleep(Ctx::LATENCY * 2).await;
        ui.drain();
        let kinds = ui.errors.iter().map(|e| e.kind).collect::<Vec<_>>();
        assert_eq!(kinds, [ErrorKind::NothingToResume]);
        assert_eq!(renews(&ui.mirror), Some(false));
        assert_eq!(pays(&ui.mirror), None);
    }

    /// A routine's run that stopped for an approval while its home sleeps
    /// shows waiting for the user, in its chat and its routine, not working,
    /// until this device answers. Then the answer is on its way, and wakes
    /// the home, which goes on.
    #[tokio::test(start_paused = true)]
    async fn shows_a_chat_waiting_for_you() {
        use crate::view::HomeKind;

        let client = client(Scenario::RoutineWaits);
        let mut ui = Ui::new(&client);
        let summary = |m: &Mirror| {
            let mut chats = m.chats.iter();
            chats.find(|c| c.title == "Today's date").cloned()
        };
        let run = |m: &Mirror| summary(m).map(|chat| chat.run);
        ui.until("the routine's chat", |m| summary(m).is_some())
            .await;
        assert_eq!(run(&ui.mirror), Some(RunView::WaitingApproval));
        // It has waited in its chat since its call, after its run began.
        let chat = summary(&ui.mirror).unwrap().id;
        let waiting = |m: &Mirror| m.routines[0].waiting.clone();
        let WaitingView {
            chat: waits_in,
            since,
        } = waiting(&ui.mirror).unwrap();
        assert_eq!(waits_in, chat);
        assert!(since > ui.mirror.routines[0].last_run.unwrap());

        client.dispatch(Intent::OpenChat {
            chat: Some(chat.clone()),
        });
        let call = |m: &Mirror| {
            m.blocks.iter().find_map(|block| match &block.content {
                BlockContent::Approval { call, .. } => Some(call.clone()),
                _ => None,
            })
        };
        ui.until("the approval", |m| call(m).is_some()).await;
        let open = ui.mirror.chat.as_ref().map(|chat| chat.run);
        assert_eq!(open, Some(RunView::WaitingApproval));

        let cloud = |m: &Mirror| {
            let cloud = m.homes.iter().find(|h| h.kind == HomeKind::Cloud);
            cloud.unwrap().state.clone()
        };
        assert_eq!(cloud(&ui.mirror), HomeState::Asleep);

        let call = call(&ui.mirror).unwrap();
        client.dispatch(Intent::Approve {
            chat,
            call,
            allow: true,
        });
        ui.until("answering", |m| run(m) == Some(RunView::Queued))
            .await;
        assert_eq!(waiting(&ui.mirror), None);
        ui.until("woken", |m| cloud(m) != HomeState::Asleep).await;
        ui.until("done", |m| run(m) == Some(RunView::Idle)).await;
    }

    /// A routine's reply, which comes while the user sees another chat,
    /// whose `read` was the account's first, marks its own chat unread, and
    /// not theirs, until they see it too: the client then writes one
    /// `read`, which clears it.
    #[tokio::test(start_paused = true)]
    async fn marks_a_routines_reply_unread_until_seen() {
        use crate::view::HomeKind;

        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let unread = |m: &Mirror| {
            let chats = m.chats.iter().filter(|chat| chat.unread);
            chats.map(|chat| chat.id.clone()).collect::<Vec<_>>()
        };
        // Before any read, no reply is unread.
        assert_eq!(unread(&ui.mirror), Vec::<String>::new());

        // Seeing a chat writes the account's first read.
        let seen = ui.mirror.chats[0].id.clone();
        client.dispatch(Intent::OpenChat {
            chat: Some(seen.clone()),
        });
        client.dispatch(Intent::Viewing {
            chat: Some(seen.clone()),
        });
        let cloud = ui.mirror.homes.iter().find(|h| h.kind == HomeKind::Cloud);
        client.dispatch(Intent::SaveRoutine {
            id: None,
            home: cloud.unwrap().id.clone(),
            schedule: ScheduleView::At {
                at: 4_000_000_000_000,
            },
            // A quick reply, which ends the turn without a call.
            prompt: "Say hello, quick".to_owned(),
            name: None,
            posts: Some(RoutineChatView::Fresh),
            enabled: true,
            auto: false,
        });
        ui.until("saved", |m| !m.routines.is_empty()).await;
        let id = ui.mirror.routines[0].id.clone();
        client.dispatch(Intent::RunRoutine { id });
        ui.until("the run's reply", |m| !unread(m).is_empty()).await;
        let replied = unread(&ui.mirror);
        assert_ne!(replied, [seen]);
        let [replied] = &replied[..] else {
            panic!("One chat unread: {replied:?}");
        };

        // The device's records, which its `read` adds one to.
        let written = || {
            client.inner().read(|state| {
                let account = &state.session.account().unwrap().state;
                account.model.next_n(&account.device.writer)
            })
        };
        let before = written();
        client.dispatch(Intent::OpenChat {
            chat: Some(replied.clone()),
        });
        client.dispatch(Intent::Viewing {
            chat: Some(replied.clone()),
        });
        ui.drain();
        assert_eq!(unread(&ui.mirror), Vec::<String>::new());
        tokio::time::sleep(Duration::from_secs(10)).await;
        ui.drain();
        assert_eq!(unread(&ui.mirror), Vec::<String>::new());
        assert_eq!(written(), before + 1);
        assert!(ui.errors.is_empty(), "{:?}", ui.errors);
    }

    /// In `routine_replied`, the routine's chat alone is unread.
    #[tokio::test(start_paused = true)]
    async fn a_routines_reply_waits_unread() {
        let client = client(Scenario::RoutineReplied);
        let mut ui = Ui::new(&client);
        ui.until("the chats", |m| !m.chats.is_empty()).await;
        let chats = ui.mirror.chats.iter().filter(|chat| chat.unread);
        let unread = chats.map(|chat| chat.title.as_str()).collect::<Vec<_>>();
        assert_eq!(unread, ["Morning note"]);
    }

    /// In `bots`, the two bots show among the chats, the pinned one first,
    /// with their ghosts, and Morning brief's routine waits in its bot. The
    /// routines in no bot show with no chat.
    #[tokio::test(start_paused = true)]
    async fn bots_show_among_the_chats() {
        let client = client(Scenario::Bots);
        let mut ui = Ui::new(&client);
        ui.until("the routines", |m| m.routines.len() >= 4).await;
        let bots = ui.mirror.chats.iter().filter_map(|chat| {
            let bot = chat.bot.as_ref()?;
            Some((chat.title.as_str(), bot.color, bot.pin.is_some()))
        });
        let lime = Some(GhostColor::Lime);
        let orchid = Some(GhostColor::Orchid);
        assert_eq!(
            bots.collect::<Vec<_>>(),
            [("Shopper", lime, true), ("Morning brief", orchid, false)],
        );
        let mut chats = ui.mirror.chats.iter();
        let brief = chats.find(|c| c.title == "Morning brief").expect("A bot");
        assert_eq!(brief.run, RunView::WaitingApproval);
        let routines = ui.mirror.routines.iter();
        let waiting = routines
            .filter_map(|r| Some((r.name.clone()?, r.waiting.clone()?.chat)))
            .collect::<Vec<_>>();
        assert_eq!(waiting, [("Morning brief".to_owned(), brief.id.clone())]);
        let routines = ui.mirror.routines.iter();
        let loose = routines.filter(|r| r.posts == RoutineChatView::Fresh);
        let mut loose =
            loose.filter_map(|r| r.name.as_deref()).collect::<Vec<_>>();
        loose.sort();
        assert_eq!(loose, ["Plants", "Weekly review"]);
    }

    /// The client shows bots in `bots` alone, so that elsewhere its views
    /// offer no ghosts and the screens show no bots.
    #[tokio::test(start_paused = true)]
    async fn only_bots_shows_bots() {
        for (scenario, shows) in
            [(Scenario::SignedIn, false), (Scenario::Bots, true)]
        {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("the account", |m| m.settings.is_some()).await;
            assert_eq!(ui.mirror.bots.is_some(), shows, "{scenario:?}");
        }
    }

    /// The fake home makes a bot a chat again, which deletes its routine,
    /// and makes a chat a bot, renamed and pinned, with the shape asked for
    /// and the color of the ghost a picker suggests.
    #[tokio::test(start_paused = true)]
    async fn ends_and_makes_a_bot() {
        let client = client(Scenario::Bots);
        let mut ui = Ui::new(&client);
        ui.until("the routines", |m| m.routines.len() >= 4).await;
        let shopper = ui.mirror.chats.iter().find(|c| c.title == "Shopper");
        let shopper = shopper.expect("A bot").id.clone();
        let shown = |m: &Mirror| {
            let chat = m.chats.iter().find(|chat| chat.id == shopper)?;
            let bot = chat.bot.as_ref()?;
            let pinned = bot.pin.is_some();
            Some((
                chat.title.clone(),
                bot.color,
                bot.shape,
                pinned,
                bot.pending,
            ))
        };

        client.dispatch(Intent::EndBot {
            chat: shopper.clone(),
        });
        let in_shopper = RoutineChatView::Chat {
            id: shopper.clone(),
        };
        let ended = |m: &Mirror| {
            let mut routines = m.routines.iter();
            shown(m).is_none() && !routines.any(|r| r.posts == in_shopper)
        };
        ui.until("the bot ended", ended).await;

        client.dispatch(Intent::SetBot {
            chat: shopper.clone(),
            name: Some("Groceries".to_owned()),
            color: None,
            shape: Some(GhostShape::Tall),
            pin: Some(true),
        });
        let lime = Some(GhostColor::Lime);
        let tall = Some(GhostShape::Tall);
        let made = Some(("Groceries".to_owned(), lime, tall, true, false));
        ui.until("the bot made", |m| shown(m) == made).await;
    }

    /// A routine that was to run once and never did says, if it is off, that
    /// it won't run. One that is on says nothing, as its home runs it once
    /// it wakes.
    #[tokio::test(start_paused = true)]
    async fn says_what_becomes_of_a_missed_routine() {
        let client = client(Scenario::RoutineMissed);
        let mut ui = Ui::new(&client);
        ui.until("the routines", |m| m.routines.len() == 2).await;
        let missed = |prompt: &str| {
            let routines = &ui.mirror.routines;
            let routine = routines.iter().find(|r| r.prompt == prompt);
            let routine = routine.unwrap();
            let ScheduleView::At { at } = routine.schedule else {
                panic!("Runs once");
            };
            (at, routine.missed)
        };
        let (_, on) = missed("Water the plants");
        assert_eq!(on, None);
        let (at, off) = missed("Call Mom");
        assert_eq!(off, Some(MissedView::WontRun { at }));
    }

    /// Once woken, the cloud home runs the routine it missed while asleep,
    /// but not the one that is off.
    #[tokio::test(start_paused = true)]
    async fn runs_a_missed_routine_once_awake() {
        use crate::view::HomeKind;

        let client = client(Scenario::RoutineMissed);
        let mut ui = Ui::new(&client);
        ui.until("the routines", |m| m.routines.len() == 2).await;
        let cloud = |m: &Mirror| {
            let cloud = m.homes.iter().find(|h| h.kind == HomeKind::Cloud);
            cloud.unwrap().clone()
        };
        let asleep = cloud(&ui.mirror);
        assert_eq!(asleep.state, HomeState::Asleep);

        client.dispatch(Intent::Wake { home: asleep.id });
        ui.until("woken", |m| cloud(m).state != HomeState::Asleep)
            .await;
        let routine = |m: &Mirror, prompt: &str| {
            let routine = m.routines.iter().find(|r| r.prompt == prompt);
            routine.unwrap().clone()
        };
        let ran = |m: &Mirror| routine(m, "Water the plants").last_run;
        ui.until("the run", |m| ran(m).is_some()).await;
        assert_eq!(routine(&ui.mirror, "Water the plants").missed, None);
        let off = routine(&ui.mirror, "Call Mom");
        assert_eq!(off.last_run, None);
        assert!(matches!(off.missed, Some(MissedView::WontRun { .. })));
    }

    /// Each computer scenario shows the cloud home as it stands: with no
    /// computer since its deletion, in place of asleep, which comes with the
    /// plan, or when next used while the plan is active; or on a new
    /// computer, which says since when its files are gone.
    #[tokio::test(start_paused = true)]
    async fn shows_a_deleted_computer() {
        use crate::view::{HomeKind, NextComputer};

        let day = 24 * 60 * 60;
        let cases = [
            (
                Scenario::ComputerDeleted,
                3 * day,
                Some(NextComputer::WithPlan),
            ),
            (
                Scenario::ComputerDeletedActive,
                2 * day,
                Some(NextComputer::WhenUsed),
            ),
            (Scenario::ComputerNew, 10 * day, None),
        ];
        for (scenario, ago, next) in cases {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            ui.until("ready", ready).await;
            let homes = ui.mirror.homes.iter();
            let cloud = homes.clone().find(|h| h.kind == HomeKind::Cloud);
            let cloud = cloud.unwrap();
            let at = match (&cloud.state, next) {
                (HomeState::NoComputer { deleted_at, next }, Some(want)) => {
                    assert_eq!(*next, want, "{scenario:?}");
                    assert_eq!(cloud.files_gone_before, None);
                    *deleted_at
                }
                (HomeState::Asleep, None) => cloud.files_gone_before.unwrap(),
                (state, _) => panic!("{scenario:?}: {state:?}"),
            };
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            let age = now.as_secs() - at;
            assert!((ago..ago + 60).contains(&age), "{scenario:?}: {age}");
            assert!(homes.filter(|h| h.kind == HomeKind::Machine).all(|h| {
                h.files_gone_before.is_none()
                    && !matches!(h.state, HomeState::NoComputer { .. })
            }));
        }
    }

    /// A routine saved and run by hand while the cloud home sleeps runs once
    /// the home wakes. A home answers the requests about no chat one at a
    /// time, in the order they were written, so the save is answered first,
    /// and the run only after it, with its answer.
    #[tokio::test(start_paused = true)]
    async fn runs_a_routine_saved_while_asleep() {
        use crate::view::HomeKind;

        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = ui.mirror.homes.iter().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.unwrap();
        assert_eq!(cloud.state, HomeState::Asleep);
        client.dispatch(Intent::SaveRoutine {
            id: None,
            home: cloud.id.clone(),
            schedule: ScheduleView::At {
                at: 4_000_000_000_000,
            },
            prompt: "Water the plants".to_owned(),
            name: None,
            posts: Some(RoutineChatView::Fresh),
            enabled: true,
            auto: false,
        });
        ui.until("saved", |m| !m.routines.is_empty()).await;
        let id = ui.mirror.routines[0].id.clone();
        client.dispatch(Intent::RunRoutine { id });
        ui.until("asked", |m| m.routines[0].running).await;

        ui.until("save answered", |m| !m.routines[0].pending).await;
        let saved = Instant::now();
        // A home writes the run with its answer, so no view shows the
        // routine run but still running.
        while ui.mirror.routines[0].running {
            let next = timeout(Duration::from_secs(600), ui.updates.next());
            let update = next.await.expect("No answer");
            ui.apply(update.expect("The client lives"));
            let routine = &ui.mirror.routines[0];
            assert!(routine.last_run.is_none() || !routine.running, "Running");
        }
        assert!(Instant::now() > saved, "Answered beside the save");
        let routine = &ui.mirror.routines[0];
        assert!(routine.last_run.is_some(), "{:?}", ui.errors);
        assert!(ui.errors.is_empty(), "{:?}", ui.errors);
    }

    /// A routine that is off, run by hand, runs as a try: in a new chat,
    /// whose message names the routine, with no last run.
    #[tokio::test(start_paused = true)]
    async fn tries_a_routine_that_is_off() {
        use crate::view::HomeKind;

        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = ui.mirror.homes.iter().find(|h| h.kind == HomeKind::Cloud);
        client.dispatch(Intent::SaveRoutine {
            id: None,
            home: cloud.unwrap().id.clone(),
            schedule: ScheduleView::At {
                at: 4_000_000_000_000,
            },
            // A quick reply, which ends the turn without a call.
            prompt: "Say hello, quick".to_owned(),
            name: None,
            posts: Some(RoutineChatView::Fresh),
            enabled: false,
            auto: false,
        });
        ui.until("saved", |m| !m.routines.is_empty()).await;
        let id = ui.mirror.routines[0].id.clone();
        let chats = |m: &Mirror| {
            m.chats
                .iter()
                .map(|chat| chat.id.clone())
                .collect::<Vec<_>>()
        };
        let before = chats(&ui.mirror);
        client.dispatch(Intent::RunRoutine { id: id.clone() });
        let new = |m: &Mirror| {
            chats(m).into_iter().find(|chat| !before.contains(chat))
        };
        ui.until("the try's chat", |m| new(m).is_some()).await;

        let chat = new(&ui.mirror);
        client.dispatch(Intent::OpenChat { chat });
        let sent_by = |m: &Mirror| {
            m.blocks.iter().find_map(|block| match &block.content {
                BlockContent::User { routine, .. } => Some(routine.clone()),
                _ => None,
            })
        };
        ui.until("its message", |m| sent_by(m).is_some()).await;
        let named = sent_by(&ui.mirror).flatten().map(|routine| routine.id);
        assert_eq!(named, Some(id));
        ui.until("answered", |m| !m.routines[0].running).await;
        assert_eq!(ui.mirror.routines[0].last_run, None);
        assert!(ui.errors.is_empty(), "{:?}", ui.errors);
    }

    /// The run of a routine that repeats, and whose chat was deleted, makes
    /// one chat, which the routine then keeps, as does that of one that asks
    /// for its own chat, called by the name it gives. The next run posts
    /// there too.
    #[tokio::test(start_paused = true)]
    async fn a_routine_keeps_the_chat_its_run_made() {
        use crate::view::HomeKind;

        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = ui.mirror.homes.iter().find(|h| h.kind == HomeKind::Cloud);
        let save = Intent::SaveRoutine {
            id: None,
            home: cloud.unwrap().id.clone(),
            schedule: ScheduleView::Cron {
                expr: "0 9 * * *".to_owned(),
                tz: "UTC".to_owned(),
            },
            // A quick reply, which ends the turn without a call.
            prompt: "Say hello, quick".to_owned(),
            name: None,
            posts: Some(RoutineChatView::Own {
                name: Some("Hellos".to_owned()),
            }),
            enabled: true,
            auto: false,
        };
        client.dispatch(save);
        ui.until("saved", |m| m.routines.iter().any(|r| !r.pending))
            .await;
        let id = ui.mirror.routines[0].id.clone();
        let posts_in = |m: &Mirror| match &m.routines[0].posts {
            RoutineChatView::Chat { id } => Some(id.clone()),
            _ => None,
        };
        let chat = |m: &Mirror| {
            let chat = posts_in(m)?;
            m.chats.iter().find(|c| c.id == chat).cloned()
        };
        let mut made = Vec::new();
        for title in ["Hellos", "Say hello, quick"] {
            let before = ui.mirror.chats.len();
            client.dispatch(Intent::RunRoutine { id: id.clone() });
            ui.until("the routine's chat", |m| chat(m).is_some()).await;
            let first = chat(&ui.mirror).unwrap();
            assert_eq!(first.title, title);
            assert!(!made.contains(&first.id));
            let idle = |m: &Mirror| {
                chat(m).is_some_and(|c| c.run == RunView::Idle && !c.pending)
            };
            ui.until("the first run's end", idle).await;

            let ran = ui.mirror.routines[0].last_run;
            client.dispatch(Intent::RunRoutine { id: id.clone() });
            ui.until("the next run", |m| m.routines[0].last_run > ran)
                .await;
            ui.until("the next run's end", idle).await;
            assert_eq!(posts_in(&ui.mirror), Some(first.id.clone()));
            assert_eq!(ui.mirror.chats.len(), before + 1);

            client.dispatch(Intent::Delete {
                chat: first.id.clone(),
            });
            ui.until("the chat deleted", |m| {
                let gone = RoutineChatView::Own { name: None };
                m.routines[0].chat_deleted && m.routines[0].posts == gone
            })
            .await;
            made.push(first.id);
        }
        assert!(ui.errors.is_empty(), "{:?}", ui.errors);
    }

    /// A routine on the cloud home with no computer waits for a device.
    #[tokio::test(start_paused = true)]
    async fn a_routine_waits_for_a_new_computer() {
        use crate::view::HomeKind;

        let client = client(Scenario::ComputerDeletedActive);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = ui.mirror.homes.iter().find(|h| h.kind == HomeKind::Cloud);
        client.dispatch(Intent::SaveRoutine {
            id: None,
            home: cloud.unwrap().id.clone(),
            schedule: ScheduleView::At {
                at: 4_000_000_000_000,
            },
            prompt: "Water the plants".to_owned(),
            name: None,
            posts: Some(RoutineChatView::Fresh),
            enabled: true,
            auto: false,
        });
        ui.until("waits", |m| {
            m.routines.first().is_some_and(|r| r.waits_for_device)
        })
        .await;
    }

    /// With no computer and the plan active, routines' wakes leave the cloud
    /// home as it is, while the user's makes it a new one and wakes it, and
    /// a chat from before goes on, its history intact.
    #[tokio::test(start_paused = true)]
    async fn makes_a_deleted_computer_and_goes_on() {
        use crate::view::HomeKind;

        let client = client(Scenario::ComputerDeletedActive);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = |m: &Mirror| {
            let cloud = m.homes.iter().find(|h| h.kind == HomeKind::Cloud);
            cloud.unwrap().clone()
        };
        let no_computer =
            |m: &Mirror| matches!(cloud(m).state, HomeState::NoComputer { .. });
        assert!(no_computer(&ui.mirror));
        let home = cloud(&ui.mirror).id;

        client.dispatch(Intent::SaveRoutine {
            id: None,
            home: home.clone(),
            schedule: ScheduleView::At {
                at: 4_000_000_000_000,
            },
            prompt: "Water the plants".to_owned(),
            name: None,
            posts: Some(RoutineChatView::Fresh),
            enabled: true,
            auto: false,
        });
        let woke = ui.until("woken", |m| !no_computer(m));
        let woke = tokio::time::timeout(Duration::from_secs(5), woke).await;
        assert!(woke.is_err(), "A routine's wake made a computer");

        let chat = ui.mirror.chats.iter().find(|chat| chat.home == home);
        let chat = chat.expect("Seeded").id.clone();
        client.dispatch(Intent::OpenChat {
            chat: Some(chat.clone()),
        });
        ui.until("its history", |m| !m.blocks.is_empty()).await;
        // Its history, but for a failure's notice, which goes once the chat
        // goes on.
        let before = ui
            .mirror
            .blocks
            .iter()
            .filter(|b| {
                !matches!(
                    b.content,
                    BlockContent::TurnEnd {
                        outcome: TurnOutcome::Failed { .. }
                            | TurnOutcome::NoCredit { .. },
                        ..
                    }
                )
            })
            .count();
        client.dispatch(Intent::Wake { home });
        ui.until("waking", |m| {
            matches!(cloud(m).state, HomeState::Waking { .. })
        })
        .await;
        ui.until("online", |m| {
            matches!(cloud(m).state, HomeState::Online { .. })
        })
        .await;
        assert!(cloud(&ui.mirror).files_gone_before.is_some());

        let text = "quick: still there?";
        client.dispatch(Intent::Send {
            chat: Some(chat),
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        // Its reply follows its history.
        ui.until("the reply", |m| {
            let sent = m.blocks.iter().rposition(|b| {
                matches!(&b.content, BlockContent::User { text: t, .. } if t == text)
            });
            sent.is_some_and(|sent| {
                sent >= before
                    && m.blocks[sent + 1..].iter().any(|b| {
                        matches!(
                            b.content,
                            BlockContent::Assistant {
                                streaming: false,
                                ..
                            }
                        )
                    })
            })
        })
        .await;
    }

    /// A chat started with a list in a quote and emphasis is titled without
    /// their marks once the home has made it.
    #[tokio::test(start_paused = true)]
    async fn titles_a_chat_without_its_marks() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;

        client.dispatch(Intent::Focus { chat: None });
        client.dispatch(Intent::Send {
            chat: None,
            text: "> 1. Plan **three days** in Lisbon".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        ui.until("pending", |m| m.chat.as_ref().is_some_and(|c| c.pending))
            .await;
        let id = ui.mirror.chat.as_ref().unwrap().id.clone();
        let made =
            |m: &Mirror| m.chats.iter().any(|c| c.id == id && !c.pending);
        ui.until("made", made).await;
        let chat = ui.mirror.chats.iter().find(|c| c.id == id).unwrap();
        assert_eq!(chat.title, "Plan three days in Lisbon");
    }

    /// Focus wakes the cloud home, which streams a new chat's reply with a
    /// tool call and asks for approval; the approval runs the call.
    #[tokio::test(start_paused = true)]
    async fn runs_a_chat() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;

        client.dispatch(Intent::Focus { chat: None });
        client.dispatch(Intent::Send {
            chat: None,
            text: "Look at my notes".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        ui.until("pending send", |m| {
            m.chat.as_ref().is_some_and(|chat| chat.pending)
                && has(m, |b| matches!(b, BlockContent::PendingSend { .. }))
        })
        .await;
        assert!(ui.mirror.chats[0].pending);
        ui.until("waking", |m| {
            let waking = |home: &HomeView| {
                matches!(home.state, HomeState::Waking { .. })
            };
            m.homes.iter().any(waking)
        })
        .await;

        // The home's user node replaces the pending send.
        ui.until("user message", |m| {
            has(m, |b| matches!(b, BlockContent::User { mine: true, .. }))
                && !has(m, |b| matches!(b, BlockContent::PendingSend { .. }))
        })
        .await;
        ui.until("streaming", |m| {
            has(m, |b| {
                matches!(
                    b,
                    BlockContent::Assistant {
                        streaming: true,
                        ..
                    }
                )
            })
        })
        .await;
        ui.until("approval", |m| {
            has(m, |b| {
                matches!(
                    b,
                    BlockContent::Approval {
                        state: ApprovalState::Asked { .. },
                        ..
                    }
                )
            })
        })
        .await;
        let chat = ui.mirror.chat.clone().unwrap();
        assert!(!chat.pending);
        assert_eq!(chat.run, RunView::WaitingApproval);
        assert_eq!(ui.mirror.chats[0].title, "Look at my notes");
        assert_eq!(ui.mirror.chats[0].run, RunView::WaitingApproval);
        assert!(has(&ui.mirror, |b| matches!(
            b,
            BlockContent::ToolCall {
                status: ToolStatus::Done,
                ..
            }
        )));
        let call = ui.mirror.blocks.iter().find_map(|b| match &b.content {
            BlockContent::Approval { call, .. } => Some(call.clone()),
            _ => None,
        });

        client.dispatch(Intent::Approve {
            chat: chat.id.clone(),
            call: call.unwrap(),
            allow: true,
        });
        ui.until("saved", |m| {
            has(m, |b| finished_with(b, "Saved"))
                && m.chat.as_ref().is_some_and(|c| c.run == RunView::Idle)
        })
        .await;
        // The answer shows when, and that this device gave it.
        let answered = ui
            .mirror
            .blocks
            .iter()
            .find(|b| matches!(b.content, BlockContent::Approval { .. }));
        let answered = answered.unwrap();
        assert!(answered.at.is_some());
        let BlockContent::Approval {
            state: ApprovalState::Answered { allow: true, by },
            ..
        } = &answered.content
        else {
            panic!("Not answered");
        };
        assert_eq!(by.as_deref(), Some(World::DEVICE_NAME));
        assert!(ui.errors.is_empty());
        assert_eq!(ui.mirror, Mirror::snapshot(&client));
    }

    /// The seeded report shows a failed turn, a call's effect and branches,
    /// and a rewind puts a message back in the composer.
    #[tokio::test(start_paused = true)]
    async fn shows_branches_and_rewinds() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        pair_laptop(&client, &mut ui).await;
        let report = ui.mirror.chats[0].id.clone();
        client.dispatch(Intent::OpenChat {
            chat: Some(report.clone()),
        });
        ui.until("blocks", |m| !m.blocks.is_empty()).await;

        let kinds = ui.mirror.blocks.iter().map(|b| {
            let json = serde_json::to_value(&b.content).unwrap();
            json["kind"].as_str().unwrap().to_owned()
        });
        assert_eq!(
            kinds.collect::<Vec<_>>(),
            [
                "user",
                "reasoning",
                "assistant",
                "tool_call",
                "approval",
                "assistant",
                "user",
                "assistant",
                "turn_end",
            ]
        );
        let effects = ui.mirror.blocks.iter().find_map(|b| match &b.content {
            BlockContent::ToolCall { effects, .. } => Some(effects.len()),
            _ => None,
        });
        assert_eq!(effects, Some(1));
        let Some(BlockContent::User {
            node: edited,
            branches: Some(branches),
            mine: true,
            ..
        }) = ui.mirror.blocks.first().map(|b| b.content.clone())
        else {
            panic!("Not an edited message");
        };
        assert_eq!((branches.index, branches.count), (1, 2));
        assert!(matches!(
            ui.mirror.blocks.last().map(|b| &b.content),
            Some(BlockContent::TurnEnd {
                outcome: TurnOutcome::Failed { .. },
                ..
            })
        ));

        // The first branch, whose turn failed.
        client.dispatch(Intent::ShowBranch {
            chat: report.clone(),
            node: branches.previous.unwrap(),
        });
        ui.until("the first branch", |m| m.blocks.len() == 3).await;
        assert!(matches!(
            ui.mirror.blocks[2].content,
            BlockContent::TurnEnd {
                outcome: TurnOutcome::Failed { .. },
                ..
            }
        ));
        let Some(BlockContent::User { node: first, .. }) =
            ui.mirror.blocks.first().map(|b| b.content.clone())
        else {
            panic!("Not a message");
        };
        assert_ne!(first, edited);

        client.dispatch(Intent::Rewind {
            chat: report.clone(),
            node: first,
        });
        ui.until("rewound", |m| m.blocks.is_empty()).await;
        let composer = ui.composer.clone().unwrap();
        let text = "Draft the weekly report from notes.md";
        assert_eq!(composer, (report, text.to_owned(), Vec::new()));
        assert_eq!(ui.mirror, Mirror::snapshot(&client));
    }

    /// The fake, and what `card` finds of the blocks it shows for a message
    /// of `text` in a new chat, once it has replied.
    async fn card_for<T>(
        text: &str,
        card: impl Fn(&BlockContent) -> Option<T>,
    ) -> (Client, T) {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        client.dispatch(Intent::Send {
            chat: None,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        ui.until("the reply", |m| {
            let replied = |b: &BlockContent| {
                matches!(
                    b,
                    BlockContent::Assistant {
                        streaming: false,
                        ..
                    }
                )
            };
            has(m, replied)
                && m.chat.as_ref().is_some_and(|c| c.run == RunView::Idle)
        })
        .await;
        let shown = ui.mirror.blocks.iter().find_map(|b| card(&b.content));
        (client, shown.expect("A card"))
    }

    /// The fake, and the pictures it shows for a message of `text` in a new
    /// chat, once it has replied.
    async fn pictures_for(text: &str) -> (Client, Vec<PictureView>) {
        card_for(text, |content| match content {
            BlockContent::Pictures { pictures, .. } => Some(pictures.clone()),
            _ => None,
        })
        .await
    }

    /// A message about products gets a card of each, with its label, its
    /// link and the picture shown of it, if any, which downloads whole as
    /// a picture, then a reply.
    #[tokio::test(start_paused = true)]
    async fn shows_products() {
        let (client, shown) =
            card_for("Show me some products", |content| match content {
                BlockContent::Products { products, .. } =>
                    Some(products.clone()),
                _ => None,
            })
            .await;
        let names = shown.iter().map(|p| p.name.as_str());
        assert!(names.eq(script::PRODUCTS.iter().map(|p| p.name)));
        let ProductView {
            link, price, shop, ..
        } = &shown[0];
        assert_eq!(link, "https://shop.example/mugs/1");
        assert_eq!(price.as_deref(), Some("$18.00"));
        assert_eq!(shop.as_deref(), Some("Mug Shop"));
        let pictured = shown.iter().map(|p| p.picture.is_some());
        assert!(pictured.eq([true, true, false, true]));
        for file in shown.into_iter().filter_map(|p| p.picture) {
            let data = client.picture(file).await.unwrap();
            assert!(data.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
    }

    /// A message about places gets an answer, then a card of each, with its
    /// labels, its rating to one decimal, its link and its picture, which
    /// downloads whole; or with "bare", one card of a name alone.
    #[tokio::test(start_paused = true)]
    async fn shows_places() {
        let places = |content: &BlockContent| match content {
            BlockContent::Places { places, .. } => Some(places.clone()),
            _ => None,
        };
        let (client, shown) =
            card_for("Find places to play tennis", places).await;
        let names = shown.iter().map(|p| p.name.as_str());
        assert!(names.eq(script::PLACES.iter().map(|p| p.name)));
        let PlaceCardView {
            address,
            rating,
            link,
            ..
        } = &shown[2];
        assert_eq!(address.as_deref(), Some("2 Seawall Drive, Bayview"));
        let rating = rating.as_ref().expect("A rating");
        assert_eq!((rating.score.as_str(), rating.count), ("4.0", Some(64)));
        assert_eq!(link.as_deref(), Some("https://rate.example/places/3"));
        for place in shown {
            let data = client.picture(place.picture.unwrap()).await.unwrap();
            assert!(data.starts_with(b"\x89PNG\r\n\x1a\n"));
        }

        let (_, shown) = card_for("Bare places, please", places).await;
        let [bare] = shown.as_slice() else {
            panic!("One place: {shown:?}");
        };
        let name = script::PLACES[0].name.to_owned();
        assert_eq!(bare.name, name);
        assert_eq!(bare.address, None);
        assert_eq!(bare.picture, None);
    }

    /// A message about an order gets its card, at the stage the message
    /// names, else out for delivery.
    #[tokio::test(start_paused = true)]
    async fn shows_an_order() {
        let order_for = |text: &'static str| {
            card_for(text, |content| match content {
                BlockContent::Order { order, .. } => Some(order.clone()),
                _ => None,
            })
        };
        let (_, order) = order_for("Where is my order?").await;
        let OrderView {
            shop,
            stage,
            items,
            tracking,
            link,
            ..
        } = &order;
        assert_eq!(
            (shop.as_str(), *stage),
            ("Mug Shop", OrderStage::OutForDelivery)
        );
        assert_eq!(items.len(), 2);
        assert_eq!(tracking.as_deref(), Some("1Z999AA10123456784"));
        assert_eq!(link.as_deref(), Some("https://shop.example/orders/10482"));
        let (_, order) = order_for("Is my order delayed?").await;
        assert_eq!(order.stage, OrderStage::Delayed);
    }

    /// A message about pictures gets three, captioned, the first linked,
    /// each a PNG kept as a blob that downloads whole as a picture, then a
    /// reply.
    #[tokio::test(start_paused = true)]
    async fn shows_pictures() {
        let (client, shown) = pictures_for("Show me pictures of mugs").await;
        let captions = shown.iter().map(|p| p.caption.as_deref());
        let expected = script::MUGS.map(|(caption, _)| Some(caption));
        assert!(captions.eq(expected));
        let links = shown.iter().map(|p| p.link.as_deref());
        let blue = Some("https://shop.example/mugs/blue");
        assert!(links.eq([blue, None, None]));
        for picture in shown {
            let size = picture.file.size;
            let data = client.picture(picture.file).await.unwrap();
            assert!(data.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert_eq!(data.len() as u64, size);
        }
    }

    /// A picture whose blob lies about its size in its header is shown, as
    /// its type and size are a picture's, but doesn't download as one: its
    /// bytes download only as a file's.
    #[tokio::test(start_paused = true)]
    async fn a_picture_that_lies_isnt_drawn() {
        let (client, shown) = pictures_for("Show me a broken picture").await;
        let [good @ .., lying] = &shown[..] else {
            panic!("No pictures");
        };
        assert_eq!(good.len(), 2);
        for picture in good {
            client.picture(picture.file.clone()).await.unwrap();
        }
        let error = client.picture(lying.file.clone()).await.unwrap_err();
        assert_eq!(error.message, "Not a picture");
        client.download(lying.file.hash.clone()).await.unwrap();
    }

    /// A message carries the files attached for it, a new chat's first even
    /// with no text, and shows them while pending and once its home has
    /// written it. An edit keeps the message's files, a rewind gives them
    /// back with its text, and more than a message may carry are refused
    /// with the send. A file downloads as it was attached.
    #[tokio::test(start_paused = true)]
    async fn sends_files_with_a_message() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let attach = |name: &str| {
            let data = name.as_bytes().to_vec();
            client.attach(name.to_owned(), "text/plain".to_owned(), data)
        };
        let notes = attach("notes.txt").await.unwrap();
        let plan = attach("plan.txt").await.unwrap();
        let downloaded = client.download(notes.hash.clone()).await.unwrap();
        assert_eq!(downloaded, b"notes.txt");

        let send =
            |chat: Option<&str>, text: &str, files: &[&AttachmentView]| {
                client.dispatch(Intent::Send {
                    chat: chat.map(str::to_owned),
                    text: text.to_owned(),
                    model: None,
                    effort: None,
                    names_effort: false,
                    attachments: files.iter().copied().cloned().collect(),
                    bot: None,
                });
            };
        // The node of the user's message of `text` and `files`, if shown.
        let user = |m: &Mirror, text: &str, files: &[&AttachmentView]| {
            m.blocks.iter().find_map(|block| match &block.content {
                BlockContent::User {
                    node,
                    text: shown,
                    attachments,
                    ..
                } if shown == text
                    && attachments.iter().eq(files.iter().copied()) =>
                    Some(node.clone()),
                _ => None,
            })
        };

        // A new chat of a file alone, titled by it while pending.
        send(None, "", &[&notes]);
        ui.until("pending", |m| {
            has(m, |b| {
                matches!(
                    b,
                    BlockContent::PendingSend { text, attachments, .. }
                        if text.is_empty() && *attachments == [notes.clone()]
                )
            })
        })
        .await;
        let chat = ui.mirror.chat.clone().unwrap();
        assert_eq!(chat.title, "notes.txt");
        ui.until("the first", |m| user(m, "", &[&notes]).is_some())
            .await;

        send(Some(&chat.id), "And this", &[&plan]);
        ui.until("the second", |m| user(m, "And this", &[&plan]).is_some())
            .await;

        // While a turn runs, an edit stops it, then goes. The edit asks for
        // a quick reply, so that its turn ends rather than wait at a call for
        // approval.
        let idle = |m: &Mirror| {
            m.chat.as_ref().is_some_and(|c| c.run == RunView::Idle)
        };
        let first = user(&ui.mirror, "", &[&notes]).unwrap();
        let quick = "Read this quickly";
        client.dispatch(Intent::Edit {
            chat: chat.id.clone(),
            node: first,
            text: quick.to_owned(),
        });
        ui.until("edited", |m| user(m, quick, &[&notes]).is_some())
            .await;
        ui.until("the edit's end", idle).await;
        assert!(ui.errors.is_empty());

        let edited = user(&ui.mirror, quick, &[&notes]).unwrap();
        client.dispatch(Intent::Rewind {
            chat: chat.id.clone(),
            node: edited,
        });
        ui.until("rewound", |m| m.blocks.is_empty()).await;
        let rewound = (chat.id.clone(), quick.to_owned(), vec![notes]);
        assert_eq!(ui.composer.take(), Some(rewound));

        let eleven = vec![plan; MAX_ATTACHMENTS + 1];
        let refs = eleven.iter().collect::<Vec<_>>();
        send(Some(&chat.id), "Too many", &refs);
        ui.drain();
        let unsent = (Some(chat.id), "Too many".to_owned(), eleven.clone());
        assert_eq!(ui.unsent.take(), Some(unsent));
        let errors = ui.errors.drain(..).collect::<Vec<_>>();
        assert_eq!(errors, [ErrorView::too_many_files()]);
    }

    /// Each pretend chat exports, under its title, with no part and with
    /// every one. One the device doesn't hold fails, as does any while signed
    /// out.
    #[tokio::test(start_paused = true)]
    async fn exports_each_chat() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        assert!(!ui.mirror.chats.is_empty());
        let other = ChatId::from_array([0xee; 16]).to_string();
        let asked = [ExportParts::default(), ExportParts::ALL];
        for parts in asked {
            for chat in &ui.mirror.chats {
                let export = client.export_chat(&chat.id, parts).unwrap();
                assert_eq!(export.name, format!("{}.md", chat.title));
                let heading = format!("# {}\n", chat.title);
                assert!(export.text.starts_with(&heading), "{}", export.text);
            }
            let error = client.export_chat(&other, parts).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Other);
        }

        let signed_out = self::client(Scenario::SignedOut);
        let mut ui = Ui::new(&signed_out);
        ui.until("session", |m| m.session.is_some()).await;
        for parts in asked {
            let refused = signed_out.export_chat(&other, parts);
            assert_eq!(refused, Err(ErrorView::locked()));
        }
    }

    /// A send the client refuses says why, and gives its text back for the
    /// composer it came from: a chat's, or a new chat's. A message past the
    /// cap is refused, counted in UTF-16 code units.
    #[tokio::test(start_paused = true)]
    async fn a_refused_send_gives_its_text_back() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let chat = ui.mirror.chats[0].id.clone();
        let gone = ChatId::from_array([0xee; 16]).to_string();
        let long = "x".repeat(AccountState::MAX_MESSAGE_UNITS + 1);
        // Two code units each.
        let faces = "😀".repeat(AccountState::MAX_MESSAGE_UNITS / 2 + 1);
        let too_long =
            "This message is too long to send. Attach the text as a file.";
        let sends = [
            (Some(chat.clone()), long.clone(), too_long),
            (None, long, too_long),
            (Some(chat), faces, too_long),
            (Some(gone), "Hi".to_owned(), "That chat doesn't exist"),
        ];

        for (chat, text, why) in sends {
            client.dispatch(Intent::Send {
                chat: chat.clone(),
                text: text.clone(),
                model: None,
                effort: None,
                names_effort: false,
                attachments: Vec::new(),
                bot: None,
            });
            ui.drain();
            assert_eq!(ui.unsent.take(), Some((chat, text, Vec::new())));
            let errors = ui.errors.drain(..).collect::<Vec<_>>();
            assert_eq!(errors, [ErrorView::new(ErrorKind::Other, why)]);
        }
    }

    /// A message as long as the cap sends, and an edit of it past the cap is
    /// refused, as a send is.
    #[tokio::test(start_paused = true)]
    async fn a_message_at_the_cap_sends() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let text = "😀".repeat(AccountState::MAX_MESSAGE_UNITS / 2);
        client.dispatch(Intent::Send {
            chat: None,
            text: text.clone(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        let node = |m: &Mirror| {
            m.blocks.iter().find_map(|block| match &block.content {
                BlockContent::User { node, text: t, .. } if *t == text =>
                    Some(node.clone()),
                _ => None,
            })
        };
        ui.until("sent", |m| node(m).is_some()).await;
        assert_eq!(ui.errors, []);

        let chat = ui.mirror.chat.clone().unwrap().id;
        let node = node(&ui.mirror).unwrap();
        let text = format!("{text}!");
        client.dispatch(Intent::Edit { chat, node, text });
        ui.drain();
        let too_long =
            "This message is too long to send. Attach the text as a file.";
        let errors = ui.errors.drain(..).collect::<Vec<_>>();
        assert_eq!(errors, [ErrorView::new(ErrorKind::Other, too_long)]);
    }

    /// A link that isn't one ends at once; a computer's is added once
    /// approved, as a home this device is paired with.
    #[tokio::test(start_paused = true)]
    async fn adds_a_computer() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let attach = |m: &Mirror| account(m).and_then(|a| a.attach.clone());

        let link = Secret::new("https://lexe.bot/add#not-a-secret");
        client.dispatch(Intent::OpenAttach { link });
        ui.until("expired", |m| attach(m) == Some(AttachState::Expired))
            .await;

        let link = format!("https://lexe.bot/add#{}", "A".repeat(22));
        client.dispatch(Intent::OpenAttach {
            link: Secret::new(link),
        });
        let name = Ctx::COMPUTER_NAME.to_owned();
        let asking = AttachState::Asking { name: name.clone() };
        ui.until("asking", |m| attach(m) == Some(asking.clone()))
            .await;
        client.dispatch(Intent::ApproveAttach);
        let added = AttachState::Added { name: name.clone() };
        ui.until("added", |m| attach(m) == Some(added.clone()))
            .await;
        let home = ui.mirror.homes.iter().find(|h| h.name == name);
        assert!(matches!(home.unwrap().state, HomeState::Online { .. }));
        assert_eq!(ui.mirror, Mirror::snapshot(&client));
    }

    /// The machine home streams once paired, and `stop` ends a turn early.
    #[tokio::test(start_paused = true)]
    async fn pairs_and_stops() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let laptop = ui.mirror.homes.iter().find(|h| h.name == "Work laptop");
        let laptop = laptop.unwrap().id.clone();
        let laptop_state = |m: &Mirror| {
            let home = m.homes.iter().find(|home| home.id == laptop);
            home.unwrap().state.clone()
        };

        client.dispatch(Intent::Pair {
            home: laptop.clone(),
            code: Secret::new("1111 1111"),
        });
        ui.until("wrong code", |m| {
            matches!(
                laptop_state(m),
                HomeState::Unpaired {
                    pairing: PairingState::NeedsCode { error: Some(_) }
                }
            )
        })
        .await;
        client.dispatch(Intent::Pair {
            home: laptop.clone(),
            code: Secret::new(PAIRING_CODE),
        });
        ui.until("paired", |m| {
            matches!(laptop_state(m), HomeState::Online { .. })
        })
        .await;

        client.dispatch(Intent::SelectHome { home: laptop });
        client.dispatch(Intent::Send {
            chat: None,
            text: "Write something long".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        ui.until("streaming", |m| {
            has(m, |b| {
                matches!(
                    b,
                    BlockContent::Assistant {
                        streaming: true,
                        ..
                    }
                )
            })
        })
        .await;
        let chat = ui.mirror.chat.clone().unwrap().id;
        client.dispatch(Intent::Stop { chat });
        ui.until("stopped", |m| {
            has(m, |b| {
                matches!(
                    b,
                    BlockContent::TurnEnd {
                        outcome: TurnOutcome::Stopped,
                        ..
                    }
                )
            })
        })
        .await;
        assert_eq!(ui.mirror, Mirror::snapshot(&client));
    }

    /// A stop names the chat's newest message, so one sent behind a
    /// streaming reply stops too, as its turn begins, as at a home.
    #[tokio::test(start_paused = true)]
    async fn a_stop_stops_the_turns_through_the_newest_message() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let send = |chat: Option<String>, text: &str| Intent::Send {
            chat,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        };
        client.dispatch(send(None, "Write something long"));
        ui.until("streaming", |m| {
            has(m, |b| {
                matches!(
                    b,
                    BlockContent::Assistant {
                        streaming: true,
                        ..
                    }
                )
            })
        })
        .await;
        let chat = ui.mirror.chat.clone().unwrap().id;
        client.dispatch(send(Some(chat.clone()), "And another long one"));
        client.dispatch(Intent::Stop { chat });
        let stopped = |b: &Block| {
            let end = BlockContent::TurnEnd {
                outcome: TurnOutcome::Stopped,
                branches: None,
            };
            b.content == end
        };
        ui.until("both stopped", |m| {
            m.blocks.iter().filter(|b| stopped(b)).count() == 2
        })
        .await;
        // The second turn says nothing.
        let mut after = ui.mirror.blocks.iter().skip_while(|b| !stopped(b));
        let reply =
            |b: &Block| matches!(b.content, BlockContent::Assistant { .. });
        assert!(!after.any(reply));
    }

    /// The account runs without asking, so its chat that tidies files with
    /// `shell` shows no approval.
    #[tokio::test(start_paused = true)]
    async fn shows_no_approval_for_a_shell_call() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let mode = ui.mirror.settings.as_ref().map(|s| s.mode);
        assert_eq!(mode, Some(ApprovalMode::Auto));

        let chat = ui.mirror.chats.iter().find(|c| c.title == "Tidy Downloads");
        let chat = chat.expect("Seeded").id.clone();
        client.dispatch(Intent::OpenChat { chat: Some(chat) });
        let shell = |b: &BlockContent| match b {
            BlockContent::ToolCall { name, .. } =>
                name.as_deref() == Some("shell"),
            _ => false,
        };
        ui.until("its shell calls", |m| {
            m.blocks.iter().filter(|b| shell(&b.content)).count() == 2
        })
        .await;
        let approval =
            |b: &BlockContent| matches!(b, BlockContent::Approval { .. });
        assert!(!has(&ui.mirror, approval));
    }

    /// The memory of the home named `name`.
    fn memory(mirror: &Mirror, name: &str) -> MemoryView {
        let home = mirror.homes.iter().find(|h| h.name == name);
        home.expect("Seeded").memory.clone()
    }

    /// The texts of `memory`'s notes, as it lists them.
    fn note_texts(memory: &MemoryView) -> Vec<&str> {
        memory.entries.iter().map(|e| e.text.as_str()).collect()
    }

    /// How many days after it was written `note` last came up. `None` for a
    /// note without dates.
    fn days_apart(note: &MemoryEntryView) -> Option<u64> {
        let apart = note.last_came_up? - note.recorded?;
        Some(apart / (24 * 60 * 60 * 1000))
    }

    /// A client that starts as `scenario` says, once it is ready.
    async fn started(scenario: Scenario) -> (Client, Ui) {
        let client = client(scenario);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        (client, ui)
    }

    /// Each home starts with two dated notes, the latest to come up first:
    /// "Cloud"'s first came up days after it was written, and the others on
    /// the day they were.
    #[tokio::test(start_paused = true)]
    async fn starts_with_dated_notes() {
        let (_client, ui) = started(Scenario::SignedIn).await;
        let cloud = memory(&ui.mirror, "Cloud");
        assert_eq!(cloud.text, script::CLOUD_MEMORY);
        let latest_first = script::CLOUD_MEMORY.lines().rev();
        assert_eq!(note_texts(&cloud), latest_first.collect::<Vec<_>>());
        let apart = cloud.entries.iter().map(days_apart);
        assert_eq!(apart.collect::<Vec<_>>(), [Some(10), Some(0)]);

        let laptop = memory(&ui.mirror, "Work laptop");
        let latest_first = script::LAPTOP_NOTES.iter().rev();
        let texts = latest_first.map(|(_, text)| *text).collect::<Vec<_>>();
        assert_eq!(note_texts(&laptop), texts);
        let apart = laptop.entries.iter().map(days_apart);
        assert_eq!(apart.collect::<Vec<_>>(), [Some(0), Some(0)]);
    }

    /// The lines of an older text show as notes without dates, in their
    /// order, as the user's.
    #[tokio::test(start_paused = true)]
    async fn starts_with_undated_notes() {
        let (_client, ui) = started(Scenario::MemoryUndated).await;
        let cloud = memory(&ui.mirror, "Cloud");
        assert_eq!(cloud.text, script::UNDATED_MEMORY);
        let lines = script::UNDATED_MEMORY.lines().collect::<Vec<_>>();
        assert_eq!(note_texts(&cloud), lines);
        let undated = |note: &MemoryEntryView| {
            (note.recorded, note.last_came_up) == (None, None)
        };
        assert!(cloud.entries.iter().all(undated));
        let by = cloud.changed.map(|change| change.by);
        assert_eq!(by, Some(ChangeAuthor::User));
    }

    /// A memory nobody wrote has no notes, and no change.
    #[tokio::test(start_paused = true)]
    async fn starts_with_an_empty_memory() {
        let (_client, ui) = started(Scenario::MemoryEmpty).await;
        let cloud = memory(&ui.mirror, "Cloud");
        assert_eq!((cloud.text.as_str(), cloud.len), ("", 0));
        assert!(cloud.entries.is_empty());
        assert_eq!(cloud.changed, None);
    }

    /// A memory at its limit holds dated notes, and refuses the smallest one
    /// more.
    #[tokio::test(start_paused = true)]
    async fn starts_with_a_full_memory() {
        let (client, mut ui) = started(Scenario::MemoryFull).await;
        let cloud = memory(&ui.mirror, "Cloud");
        assert_eq!(cloud.len, cloud.max_len);
        let latest_first = script::FULL_MEMORY.lines().rev();
        assert_eq!(note_texts(&cloud), latest_first.collect::<Vec<_>>());
        assert!(cloud.entries.iter().all(|n| days_apart(n) == Some(0)));

        let home = ui.mirror.homes.iter().find(|h| h.name == "Cloud");
        client.dispatch(Intent::AddMemoryEntry {
            home: home.expect("Seeded").id.clone(),
            text: "x".to_owned(),
        });
        ui.drain();
        assert_eq!(ui.errors.len(), 1);
        assert_eq!(memory(&ui.mirror, "Cloud"), cloud);
    }

    /// With memory turned off, the notes stay.
    #[tokio::test(start_paused = true)]
    async fn starts_with_memory_off() {
        let (_client, ui) = started(Scenario::MemoryOff).await;
        let on = ui.mirror.settings.as_ref().map(|s| s.memory);
        assert_eq!(on, Some(false));
        let cloud = memory(&ui.mirror, "Cloud");
        assert_eq!(cloud.text, script::CLOUD_MEMORY);
        assert_eq!(cloud.entries.len(), 2);
    }

    /// A note reads to the agent as a home's does.
    #[test]
    fn writes_a_note_as_a_home_does() {
        // 2026-03-02, 23:59:59 UTC.
        let at = 1_772_495_999_000;
        let day = "2026-03-02";
        assert_eq!(
            helpers::note_object(19_567, at, "Likes <b>tea</b>"),
            format!(
                r#"{{"id":"k3f","recorded":"{day}","last_came_up":"{day}",{}}}"#,
                r#""text":"Likes \u003cb>tea\u003c/b>""#,
            ),
        );
    }

    /// "Cloud" starts with a memory its agent kept. A message with
    /// "remember" in it adds a note there as the agent's, dated then, unless
    /// memory is turned off, and a note the user adds shows at once.
    #[tokio::test(start_paused = true)]
    async fn keeps_a_memory() {
        use crate::view::HomeKind;

        let (client, mut ui) = started(Scenario::SignedIn).await;
        let cloud = |m: &Mirror| {
            let cloud = m.homes.iter().find(|h| h.kind == HomeKind::Cloud);
            cloud.unwrap().clone()
        };
        let by = |m: &Mirror| cloud(m).memory.changed.map(|change| change.by);
        assert_eq!(cloud(&ui.mirror).memory.text, script::CLOUD_MEMORY);
        assert_eq!(by(&ui.mirror), Some(ChangeAuthor::Agent));

        let send = |text: &str| Intent::Send {
            chat: None,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        };
        client.dispatch(send("Please remember I like tea"));
        ui.until("remembered", |m| {
            has(m, |b| finished_with(b, script::REMEMBERED_REPLY))
        })
        .await;
        let memory = script::CLOUD_MEMORY;
        let kept = format!("{memory}\nPlease remember I like tea");
        let now = cloud(&ui.mirror).memory;
        assert_eq!(now.text, kept);
        assert_eq!(by(&ui.mirror), Some(ChangeAuthor::Agent));
        // The latest note comes first in the list.
        assert_eq!(now.entries.len(), 3);
        let note = &now.entries[0];
        assert_eq!(note.text, "Please remember I like tea");
        assert!(note.recorded.is_some());
        assert_eq!(note.recorded, note.last_came_up);
        let answered = |b: &BlockContent| match b {
            BlockContent::ToolCall { output, .. } =>
                output.iter().any(|part| {
                    matches!(
                        part,
                        OutputPart::Text { text }
                            if text.starts_with("Remembered: {\"id\":\"")
                    )
                }),
            _ => false,
        };
        assert!(has(&ui.mirror, answered));

        let home = cloud(&ui.mirror).id;
        let text = "Likes coffee".to_owned();
        client.dispatch(Intent::AddMemoryEntry { home, text });
        let mirror = Mirror::snapshot(&client);
        let added = cloud(&mirror).memory;
        assert_eq!(added.entries[0].text, "Likes coffee");
        assert_eq!(by(&mirror), Some(ChangeAuthor::User));

        client.dispatch(Intent::SetSettings {
            model: None,
            model_fixed: false,
            mode: ApprovalMode::Ask,
            send: SendMode::Ask,
            memory: false,
        });
        client.dispatch(send("Remember this too"));
        ui.until("refused", |m| {
            has(m, |b| finished_with(b, script::MEMORY_OFF_REPLY))
        })
        .await;
        assert_eq!(cloud(&ui.mirror).memory.text, added.text);
    }

    /// The user's clearing of "Cloud"'s memory shows at once, as theirs: it
    /// has neither notes nor text.
    #[tokio::test(start_paused = true)]
    async fn clears_a_memory() {
        let (client, ui) = started(Scenario::SignedIn).await;
        let home = ui.mirror.homes.iter().find(|h| h.name == "Cloud");
        let home = home.expect("Seeded").id.clone();
        client.dispatch(Intent::ClearMemory { home });
        let cloud = memory(&Mirror::snapshot(&client), "Cloud");
        assert_eq!((cloud.text.as_str(), cloud.len), ("", 0));
        assert!(cloud.entries.is_empty());
        let by = cloud.changed.map(|change| change.by);
        assert_eq!(by, Some(ChangeAuthor::User));
    }

    /// The account starts with neither a name nor a time zone set. A
    /// message with "call me" in it sets the name as the agent's, and one
    /// with "time zone" the zone, each keeping the other; the user's change
    /// of one shows at once, and keeps the other.
    #[tokio::test(start_paused = true)]
    async fn keeps_what_the_user_set_about_themselves() {
        use crate::intent::AboutField;

        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let about = |m: &Mirror| m.settings.clone().unwrap().about;
        let by = |change: Option<ChangeView>| change.map(|change| change.by);
        let start = about(&ui.mirror);
        assert_eq!((start.name, start.tz), (None, None));

        let send = |text: &str| Intent::Send {
            chat: None,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        };
        client.dispatch(send("Please call me Robert."));
        ui.until("named", |m| about(m).name.as_deref() == Some("Robert"))
            .await;
        client.dispatch(send("Call me Robert Lee, time zone Asia/Tokyo"));
        ui.until("both", |m| about(m).name.as_deref() == Some("Robert Lee"))
            .await;
        assert_eq!(about(&ui.mirror).tz.as_deref(), Some("Asia/Tokyo"));
        client.dispatch(send("Go by the time zone America/New_York"));
        let new_york = Some("America/New_York".to_owned());
        ui.until("zoned", |m| about(m).tz == new_york).await;
        let set = about(&ui.mirror);
        assert_eq!(set.name.as_deref(), Some("Robert Lee"));
        assert_eq!(by(set.name_changed), Some(ChangeAuthor::Agent));
        assert_eq!(by(set.tz_changed), Some(ChangeAuthor::Agent));

        let name = "Rob".to_owned();
        client.dispatch(Intent::SetAbout {
            field: AboutField::Name { name },
        });
        let mine = about(&Mirror::snapshot(&client));
        assert_eq!((mine.name.as_deref(), mine.tz), (Some("Rob"), new_york));
        assert_eq!(by(mine.name_changed), Some(ChangeAuthor::User));
        assert_eq!(by(mine.tz_changed), Some(ChangeAuthor::Agent));
    }

    /// A message with "loop" in it gets a turn that stops at its bound,
    /// which ends the chat, and a message after it gets a turn of its own.
    #[tokio::test(start_paused = true)]
    async fn stops_a_looping_turn_at_its_bound() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let send = |chat: Option<String>, text: &str| Intent::Send {
            chat,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        };

        client.dispatch(send(None, "Loop over my notes"));
        let steps = script::MOST_STEPS;
        let stopped = BlockContent::TurnEnd {
            outcome: TurnOutcome::Steps { steps },
            branches: None,
        };
        ui.until("stopped at its bound", |m| {
            m.blocks.last().map(|block| &block.content) == Some(&stopped)
        })
        .await;

        let chat = ui.mirror.chat.as_ref().map(|chat| chat.id.clone());
        client.dispatch(send(chat, "Continue"));
        ui.until("gone on", |m| {
            let mut after =
                m.blocks.iter().skip_while(|b| b.content != stopped).skip(1);
            after.any(|b| {
                matches!(
                    b.content,
                    BlockContent::Assistant {
                        streaming: false,
                        ..
                    }
                )
            })
        })
        .await;
    }

    /// A message with "grind" in it gets a dozen thoughts and calls, two of
    /// them failed, and no reply, then stops at its bound; one with "toil"
    /// gets the same dozen, then runs on until it is stopped.
    #[tokio::test(start_paused = true)]
    async fn grinds_a_dozen_steps_with_no_reply() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let send = |text: &str| Intent::Send {
            chat: None,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        };
        let calls = |m: &Mirror| {
            let statuses = m.blocks.iter().filter_map(|b| match &b.content {
                BlockContent::ToolCall { status, .. } => Some(*status),
                _ => None,
            });
            let failed = statuses.clone().filter(|s| *s == ToolStatus::Failed);
            (statuses.count(), failed.count())
        };
        let ended = |outcome: TurnOutcome| {
            move |m: &Mirror| {
                m.blocks.last().is_some_and(|b| {
                    b.content
                        == BlockContent::TurnEnd {
                            outcome: outcome.clone(),
                            branches: None,
                        }
                })
            }
        };

        client.dispatch(send("Grind through my notes"));
        let steps = script::GRIND_STEPS;
        ui.until("stopped at its bound", ended(TurnOutcome::Steps { steps }))
            .await;
        assert_eq!(calls(&ui.mirror), (12, 2));
        let reply =
            |b: &BlockContent| matches!(b, BlockContent::Assistant { .. });
        assert!(!has(&ui.mirror, reply));

        let first = ui.mirror.chat.clone().unwrap().id;
        client.dispatch(send("Toil through my notes"));
        ui.until("a dozen calls", |m| {
            let other = m.chat.as_ref().is_some_and(|chat| chat.id != first);
            other && calls(m) == (12, 2)
        })
        .await;
        let chat = ui.mirror.chat.clone().unwrap();
        assert_ne!(chat.run, RunView::Idle);
        client.dispatch(Intent::Stop { chat: chat.id });
        ui.until("stopped", ended(TurnOutcome::Stopped)).await;
    }

    /// Settings show at once, and a fixed model stays fixed through a change
    /// of another setting; a routine shows as asked for until its home
    /// writes it, and is gone once deleted.
    #[tokio::test(start_paused = true)]
    async fn sets_settings_and_routines() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let settings = Mirror::snapshot(&client).settings.unwrap();
        assert!(!settings.model_fixed);
        let asking = SettingsView {
            model: Some("glm-5.3".to_owned()),
            model_fixed: true,
            new_chat_model: Some("glm-5.3".to_owned()),
            effort: Some("max".to_owned()),
            effort_fixed: false,
            new_chat_effort: Some("max".to_owned()),
            mode: ApprovalMode::Ask,
            send: SendView::new(SendMode::Ask, ApprovalMode::Ask),
            memory: false,
            loading: false,
            // Until the log has them.
            pending: true,
            about: settings.about,
            deposit: DepositView::NotKept {
                reason: NotKeptReason::Waiting,
            },
            earlier_deposits: Vec::new(),
            verification: settings.verification,
            version: settings.version,
            privacy: settings.privacy,
            overview: None,
        };
        let current_settings = || {
            let mut settings = Mirror::snapshot(&client).settings.unwrap();
            settings.overview = None;
            settings
        };
        let set = |settings: &SettingsView| Intent::SetSettings {
            model: settings.model.clone(),
            model_fixed: settings.model_fixed,
            mode: settings.mode,
            send: settings.send.mode,
            memory: settings.memory,
        };
        client.dispatch(Intent::SetNewChatEffort {
            effort: Some("max".to_owned()),
        });
        client.dispatch(set(&asking));
        assert_eq!(current_settings(), asking);
        let remembering = SettingsView {
            memory: true,
            ..asking
        };
        client.dispatch(set(&remembering));
        assert_eq!(current_settings(), remembering);

        // It wakes its home, which writes it.
        let home = ui.mirror.homes[0].id.clone();
        let schedule = ScheduleView::Cron {
            expr: "0 9 * * *".to_owned(),
            tz: "Europe/Berlin".to_owned(),
        };
        client.dispatch(Intent::SaveRoutine {
            id: None,
            home: home.clone(),
            schedule: schedule.clone(),
            prompt: "Summarize the news".to_owned(),
            name: None,
            posts: Some(RoutineChatView::Fresh),
            enabled: true,
            auto: true,
        });
        let routine = Mirror::snapshot(&client).routines.pop().unwrap();
        assert!(routine.pending);
        ui.until("written", |m| {
            m.routines.first().is_some_and(|r| !r.pending)
        })
        .await;
        assert_eq!(ui.mirror.routines[0].schedule, schedule);
        assert!(ui.mirror.routines[0].auto);

        client.dispatch(Intent::DeleteRoutine { id: routine.id });
        assert_eq!(Mirror::snapshot(&client).routines, []);
        ui.until("deleted", |m| m.routines.is_empty()).await;
        assert_eq!(ui.mirror, Mirror::snapshot(&client));
    }

    /// `stop` ends a turn that waits for an approval.
    #[tokio::test(start_paused = true)]
    async fn stops_a_turn_at_an_approval() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        client.dispatch(Intent::Focus { chat: None });
        client.dispatch(Intent::Send {
            chat: None,
            text: "Look at my notes".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        ui.until("approval", |m| {
            m.chat
                .as_ref()
                .is_some_and(|chat| chat.run == RunView::WaitingApproval)
        })
        .await;

        let chat = ui.mirror.chat.clone().unwrap().id;
        client.dispatch(Intent::Stop { chat });
        ui.until("stopped", |m| {
            has(m, |b| {
                matches!(
                    b,
                    BlockContent::TurnEnd {
                        outcome: TurnOutcome::Stopped,
                        ..
                    }
                )
            }) && m.chat.as_ref().is_some_and(|c| c.run == RunView::Idle)
        })
        .await;
        assert_eq!(ui.mirror.chats[0].run, RunView::Idle);
        assert_eq!(ui.mirror, Mirror::snapshot(&client));
    }

    /// Whether the open chat shows a turn that a stop ended.
    fn shows_stopped(mirror: &Mirror) -> bool {
        has(mirror, |b| {
            matches!(
                b,
                BlockContent::TurnEnd {
                    outcome: TurnOutcome::Stopped,
                    ..
                }
            )
        })
    }

    /// A rewind, an edit, a regeneration or a switch of versions asked for
    /// while the chat's turn runs stops the turn, which ends as a stop ends
    /// it, then goes.
    #[tokio::test(start_paused = true)]
    async fn a_head_move_stops_the_running_turn_then_goes() {
        let (quick, again) = ("Read this quickly", "Quick, once more");
        let send = |chat: Option<String>, text: &str| Intent::Send {
            chat,
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        };
        let idle = |m: &Mirror| {
            m.chat.as_ref().is_some_and(|c| c.run == RunView::Idle)
        };
        let users = |m: &Mirror| {
            let users = m.blocks.iter().filter_map(|b| match &b.content {
                BlockContent::User { text, .. } => Some(text.clone()),
                _ => None,
            });
            users.collect::<Vec<_>>()
        };
        // The versions of the first turn's reply.
        let versions = |m: &Mirror| {
            m.blocks.iter().find_map(|b| match &b.content {
                BlockContent::Assistant { branches, .. } => branches.clone(),
                _ => None,
            })
        };
        for n in 0..4 {
            let client = client(Scenario::SignedIn);
            let mut ui = Ui::new(&client);
            ui.until("ready", ready).await;

            // A chat on "Cloud" of a quick message, its reply in two
            // versions.
            client.dispatch(send(None, quick));
            ui.until("the reply", |m| idle(m) && users(m) == [quick])
                .await;
            let chat = ui.mirror.chat.clone().unwrap().id;
            let Some(BlockContent::User { node: first, .. }) =
                ui.mirror.blocks.first().map(|b| b.content.clone())
            else {
                panic!("Not a message");
            };
            client.dispatch(Intent::Regenerate {
                chat: chat.clone(),
                node: first.clone(),
            });
            let two = |m: &Mirror| versions(m).is_some_and(|v| v.count == 2);
            ui.until("the second version", |m| idle(m) && two(m)).await;
            let previous = versions(&ui.mirror).unwrap().previous.unwrap();

            client.dispatch(send(Some(chat.clone()), "Tell me something long"));
            ui.until("streaming", |m| {
                has(m, |b| {
                    matches!(
                        b,
                        BlockContent::Assistant {
                            streaming: true,
                            ..
                        }
                    )
                })
            })
            .await;

            let intent = match n {
                0 => Intent::Rewind { chat, node: first },
                1 => Intent::Edit {
                    chat,
                    node: first,
                    text: again.to_owned(),
                },
                2 => Intent::Regenerate { chat, node: first },
                _ => Intent::ShowBranch {
                    chat,
                    node: previous,
                },
            };
            let name = format!("{intent:?}");
            client.dispatch(intent);
            ui.until(&format!("{name} stopped"), shows_stopped).await;
            // Back to before the first message, the edit's reply, a third
            // reply to the first message, or the first reply.
            let done = |m: &Mirror| {
                let version = versions(m).map(|v| v.index);
                match n {
                    0 => m.blocks.is_empty(),
                    1 => users(m) == [again] && idle(m),
                    2 => users(m) == [quick] && version == Some(2),
                    _ => users(m) == [quick] && version == Some(0),
                }
            };
            ui.until(&format!("{name} done"), done).await;
            assert!(!shows_stopped(&ui.mirror), "{name}");
            assert!(ui.errors.is_empty(), "{name}");
        }
    }

    /// A switch of versions asked for while the turn of a chat on a home
    /// this device has no session with runs stops the turn all the same, as
    /// the home reads the switch from the log, then goes.
    #[tokio::test(start_paused = true)]
    async fn a_head_move_stops_a_turn_out_of_reach() {
        let client = client(Scenario::HomeUnreachable);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let idle = |m: &Mirror| {
            m.chat.as_ref().is_some_and(|c| c.run == RunView::Idle)
        };
        let shows = |m: &Mirror, message: &str| {
            matches!(
                m.blocks.first().map(|b| &b.content),
                Some(BlockContent::User { text, .. }) if text == message
            )
        };

        // A chat on "Cloud", which takes the log's requests all the same:
        // its first message is in two versions.
        let quick = "Read this quickly";
        client.dispatch(Intent::Send {
            chat: None,
            text: quick.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        ui.until("the reply", |m| idle(m) && shows(m, quick)).await;
        let chat = ui.mirror.chat.clone().unwrap().id;
        let Some(BlockContent::User { node: first, .. }) =
            ui.mirror.blocks.first().map(|b| b.content.clone())
        else {
            panic!("Not a message");
        };
        let again = "Read this quickly again";
        client.dispatch(Intent::Edit {
            chat: chat.clone(),
            node: first,
            text: again.to_owned(),
        });
        ui.until("the edit's reply", |m| idle(m) && shows(m, again))
            .await;
        let Some(BlockContent::User {
            node: edited,
            branches: Some(branches),
            ..
        }) = ui.mirror.blocks.first().map(|b| b.content.clone())
        else {
            panic!("Not an edited message");
        };

        let long = "Tell me something long";
        client.dispatch(Intent::Send {
            chat: Some(chat.clone()),
            text: long.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        let taken = |m: &Mirror| {
            has(
                m,
                |b| matches!(b, BlockContent::User { text, .. } if text == long),
            )
        };
        ui.until("the turn", taken).await;
        // Its home unheard, the turn shows queued.
        let run = ui.mirror.chat.as_ref().map(|c| c.run);
        assert_eq!(run, Some(RunView::Queued));
        client.dispatch(Intent::ShowBranch {
            chat: chat.clone(),
            node: branches.previous.unwrap(),
        });
        ui.until("the first version", |m| shows(m, quick)).await;

        // Its turn ended as stopped.
        client.dispatch(Intent::ShowBranch { chat, node: edited });
        ui.until("the turn's end", shows_stopped).await;
        assert!(taken(&ui.mirror));
        assert!(ui.errors.is_empty());
    }

    /// An edit asked for while the chat's turn waits for an approval stops
    /// the turn, then goes.
    #[tokio::test(start_paused = true)]
    async fn an_edit_stops_a_turn_at_an_approval_then_goes() {
        let client = client(Scenario::SignedIn);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        client.dispatch(Intent::Send {
            chat: None,
            text: "Look at my notes".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        ui.until("approval", |m| {
            m.chat
                .as_ref()
                .is_some_and(|chat| chat.run == RunView::WaitingApproval)
        })
        .await;

        let chat = ui.mirror.chat.clone().unwrap().id;
        let Some(BlockContent::User { node, .. }) =
            ui.mirror.blocks.first().map(|b| b.content.clone())
        else {
            panic!("Not a message");
        };
        let quick = "Read this quickly";
        client.dispatch(Intent::Edit {
            chat,
            node,
            text: quick.to_owned(),
        });
        ui.until("stopped", shows_stopped).await;
        ui.until("edited", |m| {
            let edited = |b: &BlockContent| {
                matches!(b, BlockContent::User { text, .. } if text == quick)
            };
            m.blocks.first().is_some_and(|b| edited(&b.content))
                && m.chat.as_ref().is_some_and(|c| c.run == RunView::Idle)
        })
        .await;
        assert!(ui.errors.is_empty());
        assert_eq!(ui.mirror, Mirror::snapshot(&client));
    }

    /// The cloud home's disk shows as its status says, with the warning only
    /// once it is almost full.
    #[tokio::test(start_paused = true)]
    async fn shows_the_cloud_homes_disk() {
        for (scenario, usage, warns) in [
            (Scenario::DiskThirdUsed, "13 GB of 40 GB used", false),
            (Scenario::DiskAlmostFull, "37 GB of 40 GB used", true),
        ] {
            let client = client(scenario);
            let mut ui = Ui::new(&client);
            let disk = |m: &Mirror| {
                let cloud = m.homes.iter().find(|home| home.name == "Cloud");
                cloud.and_then(|cloud| cloud.disk.clone())
            };
            ui.until("the disk", |m| disk(m).is_some()).await;
            let disk = disk(&ui.mirror).unwrap();
            assert_eq!(disk.usage, usage);
            assert_eq!(disk.warning.is_some(), warns, "{scenario:?}");
        }
    }

    /// A halted home shows halted, in its words, and the run of the request
    /// it holds as halted. Started over, it shows connecting until its
    /// session opens again, then online, and runs the request. No longer
    /// halted, it refuses another start over, which shows nothing.
    #[tokio::test(start_paused = true)]
    async fn starts_a_halted_home_over() {
        let client = client(Scenario::HomeHalted);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let cloud = |m: &Mirror| {
            let cloud = m.homes.iter().find(|home| home.name == "Cloud");
            cloud.expect("Seeded").clone()
        };
        let packing = |m: &Mirror| {
            let chat = m.chats.iter().find(|chat| chat.title == "Packing");
            chat.expect("Seeded").clone()
        };
        let home = cloud(&ui.mirror);
        match &home.state {
            HomeState::Halted { halt } =>
                assert!(halt.body.starts_with(Ctx::SHORTER_LOG)),
            state => panic!("Halted: {state:?}"),
        }
        let chat = packing(&ui.mirror);
        assert_eq!(chat.run, RunView::Halted);
        client.dispatch(Intent::OpenChat {
            chat: Some(chat.id),
        });
        let replies = |m: &Mirror| {
            let quick = |b: &BlockContent| finished_with(b, "quick answer");
            m.blocks
                .iter()
                .filter(|block| quick(&block.content))
                .count()
        };
        ui.until("the chat", |m| replies(m) == 1).await;

        client.dispatch(Intent::StartOver {
            home: home.id.clone(),
        });
        let connecting = |m: &Mirror| cloud(m).state == HomeState::Connecting;
        ui.until("connecting", connecting).await;
        let online =
            |m: &Mirror| matches!(cloud(m).state, HomeState::Online { .. });
        ui.until("online", |m| {
            assert!(online(m) || connecting(m), "{:?}", cloud(m).state);
            online(m)
        })
        .await;
        ui.until("the request run", |m| replies(m) == 2).await;
        ui.until("idle", |m| packing(m).run == RunView::Idle).await;

        client.dispatch(Intent::StartOver { home: home.id });
        tokio::time::sleep(Ctx::LATENCY * 4).await;
        ui.drain();
        assert!(online(&ui.mirror), "{:?}", cloud(&ui.mirror).state);
        assert!(ui.errors.is_empty(), "{:?}", ui.errors);
    }

    /// "Work laptop" shows its update ready. Asked, it shows restarting, then
    /// connecting as it restarts, then online on the new release, with no
    /// update. In `update_refused`, the restart is refused in the home's
    /// words, and the update stays.
    #[tokio::test(start_paused = true)]
    async fn restarts_a_home_into_its_update() {
        let laptop = |m: &Mirror| {
            let laptop = m.homes.iter().find(|home| home.name == "Work laptop");
            laptop.expect("Seeded").clone()
        };
        let update = |restarting| {
            Some(HomeUpdate {
                release: "0.1.1-8f3c2a91d5e7".to_owned(),
                restarting,
            })
        };
        let online =
            |m: &Mirror| matches!(laptop(m).state, HomeState::Online { .. });
        let update_lexebot =
            |m: &Mirror| Intent::UpdateLexebot { home: laptop(m).id };

        let updating = client(Scenario::UpdateReady);
        let mut ui = Ui::new(&updating);
        ui.until("ready", ready).await;
        assert!(online(&ui.mirror), "{:?}", laptop(&ui.mirror).state);
        assert_eq!(laptop(&ui.mirror).update, update(false));
        updating.dispatch(update_lexebot(&ui.mirror));
        ui.until("restarting", |m| laptop(m).update == update(true))
            .await;
        let connecting = |m: &Mirror| laptop(m).state == HomeState::Connecting;
        ui.until("connecting", |m| {
            connecting(m) && laptop(m).update.is_none()
        })
        .await;
        ui.until("online", |m| {
            assert!(online(m) || connecting(m), "{:?}", laptop(m).state);
            online(m)
        })
        .await;
        assert_eq!(laptop(&ui.mirror).update, None);
        assert!(ui.errors.is_empty(), "{:?}", ui.errors);

        let refused = client(Scenario::UpdateRefused);
        let mut ui = Ui::new(&refused);
        ui.until("ready", ready).await;
        refused.dispatch(update_lexebot(&ui.mirror));
        ui.until("restarting", |m| laptop(m).update == update(true))
            .await;
        ui.until("refused", |m| laptop(m).update == update(false))
            .await;
        let why = "Failed to switch to lexebot 0.1.1-8f3c2a91d5e7: Another \
                   update of lexebot runs";
        assert_eq!(ui.errors, [ErrorView::new(ErrorKind::Other, why)]);
        assert!(online(&ui.mirror), "{:?}", laptop(&ui.mirror).state);
    }

    #[test]
    fn pieces_cover_the_text() {
        let long = script::long_reply();
        for text in ["", "a", "Hello, wörld! ünïcode 🎉 text", &long] {
            for len in [1, 3, 6, 24] {
                assert_eq!(helpers::pieces(text, len).concat(), text);
            }
        }
    }
}
