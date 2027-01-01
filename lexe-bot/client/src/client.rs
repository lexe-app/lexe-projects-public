//! [`Client`]: takes the user's [`Intent`]s and streams [`Update`]s to the
//! views.
//!
//! All state sits behind one lock, in `State`. An intent changes it at once,
//! such as a send that shows before the log has it, and asks the backend for
//! `Effect`s: what needs the network. The backend's tasks feed what comes
//! back (records, session messages, progress) into the state the same way.
//! After each change the views are rendered again, and the updates are what
//! differs from those last sent.

use std::{
    collections::HashMap,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, Weak},
    task::{Context, Poll},
    time::Duration,
};

use futures_channel::{
    mpsc::{self, UnboundedReceiver, UnboundedSender},
    oneshot,
};
use futures_core::Stream;
#[cfg(feature = "tape")]
use lexe_bot_core::session::ToClient;
use lexe_bot_core::{
    api::{
        self, MethodPick, NwcCompleteRequest, PlanCheckoutRequest,
        PlanMethodRequest, ReportRequest, SaveCardRequest, TopUpRequest,
    },
    ids::{
        AccountNumber, BlobHash, ChatId, Effort, HomeId, ModelId, NodeId,
        RoutineId, UploadId,
    },
    keys::AttachSecret,
    log::{
        Body, HomeKind as LogHomeKind, Mode, OwnChat, Payload, Record, Request,
        Routine, Schedule, SendMode as LogSendMode,
    },
    seal::MAX_BLOB_DATA_LEN,
    session::{MAX_FILE_CHUNK_LEN, ToHome},
    share::Document,
    text,
};
use lexe_cloud_core::admission::DesktopWake;
use lexe_crypto::rng::{RngExt, SysRng};
use serde_json::Map;

#[cfg(feature = "fake")]
use crate::fake::demo;
#[cfg(feature = "tape")]
use crate::tape::TapedBody;
use crate::{
    account::{AccountState, Asking, Changed, Paying, Purchase, SettingChange},
    connections::FirstChat,
    copies::CopyJob,
    desktop_screen::DesktopScreen,
    desktop_view::{DesktopAnswer, DesktopHost, DesktopStream, DesktopView},
    feedback::Draft,
    files::{Call, FileRangeView, FileWrittenView, TrashEntryView},
    incognito::Image,
    intent::{ConnectHow, Intent, Secret},
    keys::Keys,
    live_view::LiveView,
    new_chat::Replay,
    picture::Kind,
    platform::{MaybeSendSync, Platform, SeedKept},
    update::Update,
    view::{
        AccountDeletion, AccountView, AppleOutcome, ApprovalMode,
        AttachmentView, Block, BotsView, ChatExportView, ChatSummary, ChatView,
        CodeTask, ConnectBy, ConnectState, CreditHistoryView, CreditsChange,
        CreditsView, EmailChange, ErrorKind, ErrorView, ExportParts, HomeView,
        LinkView, ModelView, NwcWallet, PayWith, PaymentState, PictureView,
        PortalView, RecoveryChange, RenewalView, RoutineChatView, RoutineView,
        ScheduleView, SearchView, SendMode, SessionStep, SessionTask,
        SessionView, SettingsView, SignupPolicy, settings::SettingsOverview,
    },
};

/// The text of the message that [`Intent::Continue`] sends, which the model
/// reads as the user's.
pub(crate) const CONTINUE: &str = "Continue";

/// The clients' core. Cloning it is cheap, and every clone is the same
/// client.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

/// The [`Update`]s a [`Client`] streams.
pub struct Updates(UnboundedReceiver<Update>);

/// What [`Client::tap`] streams: the log's records and the homes' messages
/// of the kinds a tape holds, as the client takes them.
#[cfg(feature = "tape")]
#[derive(Clone, Debug, PartialEq)]
pub enum Tapped {
    /// A record, and the chat it is of: an ack's is its request's.
    Record {
        chat: Option<ChatId>,
        record: TapedBody,
    },
    Message(ToClient),
}

/// What a [`Client`] shares with its backend's tasks.
pub(crate) struct Inner {
    pub platform: Arc<dyn Platform>,
    state: Mutex<State>,
    backend: Box<dyn Backend>,
    /// Itself, to run the intents held while starting.
    me: Weak<Inner>,
}

/// What needs the network, which the backend does.
pub(crate) enum Effect {
    /// One of the account's intents: sign up, in or out, recover, lock,
    /// unlock, change the password.
    Account(Intent),
    /// Appends this device's records to the log, once the device has stored
    /// them. With none, it only stores what else changed of the outbox it
    /// keeps: if that is the settings changed, the sync then writes them.
    Append(Vec<Record>),
    /// Sends `message` on `home`'s session.
    Session {
        home: HomeId,
        message: ToHome,
    },
    PublishSnapshot {
        chat: ChatId,
        home: HomeId,
        review: NodeId,
        document: Document,
    },
    /// Has `home`'s session take what the incognito chats have for it. It
    /// goes only on a session open now.
    Incognito(HomeId),
    /// Sends the stop held for `chat` on `home`'s session, naming its
    /// request ([`AccountState::stop_due`]), if the session is open and the
    /// log has the request. Each session sends it once, as the home's
    /// status comes, and the device holds it until the request ends, or a
    /// home that doesn't stop through a request has it.
    Stop {
        home: HomeId,
        chat: ChatId,
    },
    Wake(HomeId),
    /// Wakes `home` for a request of the user's, a turn the user may soon
    /// start, or its routines, if it is a cloud home that isn't up: unlike
    /// the user's own wake, not while a wake refused for want of credit
    /// stands. If the home has no computer, it is made one only if `make`,
    /// as for the user's use of it.
    Ready {
        home: HomeId,
        make: bool,
    },
    Pair {
        home: HomeId,
        code: Secret,
    },
    /// Deletes machine home `home` once the log has it retired.
    DeleteHome(HomeId),
    /// Reads a page of the credit history for read `read`: the first, or the
    /// one after `before`.
    Credits {
        read: u64,
        before: Option<String>,
    },
    /// Asks for payment `n`, `purchase`, and reads it until it settles.
    Pay {
        n: u64,
        purchase: Purchase,
    },
    /// Reads the payment that is ready or charging at once, or else the
    /// account.
    CheckPayment,
    /// Forgets `top_up`, which the device kept as unanswered.
    ForgetTopUp(TopUpRequest),
    /// Asks for the Customer Portal's page.
    Portal,
    /// Stops or resumes the plan's renewal, a change.
    SetRenewal {
        renews: bool,
    },
    /// Picks what pays for the plan, a change.
    SetPlanMethod(PlanMethodRequest),
    /// Removes the wallet whose id is `id`, a change.
    RemoveWallet {
        id: i64,
    },
    /// Starts flow `n`, which connects a wallet by NWC, picked as `nwc`, or
    /// else by LexeConnect, new or in the place of the one it `replaces`,
    /// and reads it until it ends.
    Connect {
        n: u64,
        nwc: Option<api::NwcWallet>,
        replaces: Option<i64>,
    },
    /// Completes flow `n`, the server's `flow_id`, with the approval its
    /// wallet's page returned, then reads it until it ends.
    CompleteConnect {
        n: u64,
        flow_id: String,
        approval: NwcCompleteRequest,
    },
    /// Connects, as flow `n`, the wallet whose connection string `uri` the
    /// user pasted, from `wallet` if they said, new or in the place of the
    /// one it `replaces`.
    PasteWallet {
        n: u64,
        uri: Secret,
        wallet: Option<api::NwcWallet>,
        replaces: Option<i64>,
    },
    /// Reads what the computer of flow `n` asks, from its link's `secret`.
    OpenAttach {
        n: u64,
        secret: AttachSecret,
    },
    /// Replies to the computer of flow `n`, which `asking` holds, then adds
    /// it once its user types yes.
    ApproveAttach {
        n: u64,
        asking: Asking,
    },
    /// Ends flow `n` as run out if it still holds its link after a flow's
    /// life, [`LIFE_SECS`](lexe_bot_core::attach::AttachFlow::LIFE_SECS).
    AttachDeadline {
        n: u64,
    },
    /// Fails `home`'s file request `request` if it is still unanswered
    /// after `wait`: [`ANSWER_WAIT`](crate::files::ANSWER_WAIT), or a
    /// call's [`CALL_WAIT`](crate::files::CALL_WAIT).
    FilesDeadline {
        home: HomeId,
        request: u64,
        wait: Duration,
    },
    /// Fails `home`'s change of its secrets `request` if it is still
    /// unanswered after [`ANSWER_WAIT`](crate::files::ANSWER_WAIT).
    SecretDeadline {
        home: HomeId,
        request: u64,
    },
    /// Has the platform do `job` about the copies of the homes' files, after
    /// those before it.
    Copies(CopyJob),
    /// Says once [`WATCH_EVERY`](crate::copies::WATCH_EVERY) passed, for the
    /// home to be told anew which files to watch.
    WatchAgain(HomeId),
    /// Waits out count `count` of the quiet of `chat`'s run, which then
    /// shows: [`AccountState::quiet_left`] says how long.
    ModelQuiet {
        chat: ChatId,
        count: u64,
    },
    /// Searches the text of search `n` a slice at a time, while it is the
    /// account's search.
    Search {
        n: u64,
    },
    // The reset by email's, as `Client`'s functions ask: each answers.
    AskReset {
        email: String,
        answer: Answer<()>,
    },
    LookAtLink {
        token: Secret,
        answer: Answer<LinkView>,
    },
    Reset {
        token: Secret,
        password: Secret,
        answer: Answer<()>,
    },
    StopRenewal {
        token: Secret,
        answer: Answer<RenewalView>,
    },
    // The waiting list's, as `Client`'s functions ask: each answers.
    AskSignupPolicy {
        answer: Answer<SignupPolicy>,
    },
    JoinWaitlist {
        email: String,
        answer: Answer<()>,
    },
    ConfirmWaitlist {
        token: Secret,
        answer: Answer<()>,
    },
    LeaveWaitlist {
        token: Secret,
        answer: Answer<()>,
    },
    // The unlocked account's files, as `Client::attach` and
    // `Client::download` ask: each answers.
    /// Seals `file` into a blob and uploads it, once the files asked for
    /// before it are uploaded.
    Attach {
        file: File,
        answer: Answer<AttachmentView>,
    },
    /// Downloads blob `hash` and opens it.
    Download {
        hash: BlobHash,
        answer: Answer<Vec<u8>>,
    },
    // A reply's report, as `Client::report_reply` asks: it answers.
    Report {
        report: ReportRequest,
        answer: Answer<()>,
    },
    // Feedback, as `Client::send_feedback` asks: it answers.
    Feedback {
        draft: Draft,
        answer: Answer<()>,
    },
    // The iPhone app's purchases, as `Client::apple_transactions` asks: it
    // answers.
    AppleTransactions {
        transactions: Vec<String>,
        answer: Answer<Vec<AppleOutcome>>,
    },
    // A desktop view's steps to the screen, as `DesktopView` asks: each
    // answers.
    /// Attests the desktop's host for a fresh nonce, once it is placed.
    DesktopHost {
        epoch: u64,
        expected: Option<DesktopWake>,
        answer: DesktopAnswer<DesktopHost>,
    },
    /// Agrees a session with the desktop's `host`, and opens the screen
    /// under it.
    DesktopStream {
        host: DesktopHost,
        answer: DesktopAnswer<DesktopStream>,
    },
}

/// A file to attach to a message.
pub(crate) struct File {
    pub name: String,
    /// e.g. `image/png`.
    pub media_type: String,
    pub data: Vec<u8>,
}

/// Where an effect sends its answer, for a caller that awaits it.
pub(crate) type Answer<T> = oneshot::Sender<Result<T, ErrorView>>;

/// Where a client's effects go.
pub(crate) trait Backend: MaybeSendSync {
    /// Starts the client: reads what the device keeps.
    fn start(&self, _inner: &Arc<Inner>) {}

    /// Starts `effect`, spawning what waits.
    fn run(&self, inner: &Arc<Inner>, effect: Effect);

    /// Ends what waits on a wallet, which the fake alone does.
    #[cfg(feature = "fake")]
    fn end_wallet(&self, _end: crate::fake::WalletEnd) {}

    #[cfg(feature = "fake")]
    fn demo(&self) -> Option<&Arc<demo::Demo>> {
        None
    }

    /// Whether it can send feedback: its environment has a key to seal it
    /// to.
    fn sends_feedback(&self) -> bool {
        false
    }
}

/// Everything a client knows.
pub(crate) struct State {
    pub session: Session,
    /// The views as last sent.
    sent: Views,
    subscribers: Vec<UnboundedSender<Update>>,
    /// Updates to send once, after the next views: composers and errors.
    once: Vec<Update>,
    /// A sign-up this device began may have reached the server.
    pub sign_up_unfinished: bool,
    /// Whether this device keeps the account's seed across restarts, where
    /// its user chooses; None where the platform always keeps it.
    pub keep_unlocked: Option<bool>,
    /// Whether the user agreed, on this device since signing in, that what
    /// they send goes to the AI models.
    pub model_consent: bool,
    /// Whether the backend can send feedback.
    pub sends_feedback: bool,
    /// What the user did while the client started, to run once it has.
    held: Vec<Intent>,
    /// This device's IANA time zone, as its UI last told it.
    tz: Option<String>,
    /// The chat the user can see, as its UI last told it.
    viewing: Option<ChatId>,
    /// How many emits rendered a delta alone.
    #[cfg(test)]
    delta_emits: usize,
    /// How many blocks the emits that rendered the views whole made.
    #[cfg(test)]
    whole_blocks: usize,
}

/// The account on this device.
pub(crate) enum Session {
    /// Reading what the device keeps.
    Starting,
    SignedOut {
        error: Option<ErrorView>,
    },
    Working {
        task: SessionTask,
        step: SessionStep,
    },
    /// A sign-up or a sign-in by email, until the code mailed to `email`
    /// is entered.
    AwaitingCode {
        task: CodeTask,
        email: String,
        mail_kept: bool,
        error: Option<ErrorView>,
        flow: Secret,
        invite: Option<String>,
        invite_months: u32,
        mailed_at: u64,
        password_needed: bool,
    },
    /// A new account, until its recovery code is saved.
    RecoveryCode {
        code: Secret,
        account: Box<Account>,
    },
    Ready(Box<Account>),
    /// The keys and the chats are forgotten until the password unlocks
    /// them.
    Locked {
        number: AccountNumber,
        error: Option<ErrorView>,
    },
    /// Another client on this device holds the lease.
    OpenElsewhere {
        error: Option<ErrorView>,
    },
    /// What the device keeps couldn't be read, or the client failed.
    Failed {
        error: ErrorView,
        /// Reading what the device keeps failed: resetting it is the way
        /// out.
        unreadable: bool,
    },
    /// lexe.bot said this client is too old, in `message`'s words, so it
    /// does nothing more.
    UpdateRequired {
        message: String,
    },
}

/// A signed-in, unlocked account.
pub(crate) struct Account {
    pub number: AccountNumber,
    pub email: Option<String>,
    /// As [`AccountView::email_refused`].
    pub email_refused: bool,
    /// A `change_password` is under way.
    pub changing_password: bool,
    /// A `delete_account` under way, or why the last was refused.
    pub deletion: Option<AccountDeletion>,
    /// A change of the email under way, or why the last was refused.
    pub email_change: Option<EmailChange>,
    /// As [`AccountView::no_recovery_code`].
    pub no_recovery_code: bool,
    /// A replacement of the recovery code under way, or why the last was
    /// refused.
    pub recovery_change: Option<RecoveryChange>,
    /// Shared with the tasks working for this unlock.
    pub keys: Arc<Keys>,
    /// Names this unlock, so that a task working for an earlier one, or for
    /// another account, can't reach it.
    pub epoch: u64,
    pub state: AccountState,
}

/// What the UI was last sent.
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
struct Views {
    session: Option<SessionView>,
    chats: Vec<ChatSummary>,
    chat: Option<ChatView>,
    /// The open chat's blocks; none without one.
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

impl Client {
    pub(crate) fn with_backend(
        platform: Arc<dyn Platform>,
        session: Session,
        backend: Box<dyn Backend>,
    ) -> Self {
        let mut state =
            State::new(session, platform.seed_kept(), backend.sends_feedback());
        state.emit(platform.now_ms());
        let inner = Arc::new_cyclic(|me| Inner {
            platform,
            state: Mutex::new(state),
            backend,
            me: me.clone(),
        });
        inner.backend.start(&inner);
        Self { inner }
    }

    /// Ends as `end` what waits on a wallet, as it or its user would: a flow
    /// that connects it, a charge, or an invoice. On the fake alone, in
    /// [`Scenario::WalletWaits`](crate::fake::Scenario::WalletWaits).
    #[cfg(feature = "fake")]
    pub fn end_wallet(&self, end: crate::fake::WalletEnd) {
        self.inner.backend.end_wallet(end);
    }

    #[cfg(feature = "fake")]
    pub(crate) fn demo_player(&self) -> Option<&Arc<demo::Demo>> {
        self.inner.backend.demo()
    }

    #[cfg(test)]
    pub(crate) fn inner(&self) -> &Arc<Inner> {
        &self.inner
    }

    /// Does what the user asked. What comes of it shows in the updates.
    pub fn dispatch(&self, intent: Intent) {
        let now = self.inner.platform.now_ms();
        let effects = self.inner.update(|state| state.dispatch(intent, now));
        for effect in effects {
            self.inner.backend.run(&self.inner, effect);
        }
    }

    /// Streams the updates from now on, after an update of each view as it
    /// is now.
    pub fn subscribe(&self) -> Updates {
        Updates(self.inner.lock().subscribe())
    }

    /// Streams [`Tapped`]s from now on, for the demo's recorder, in place of
    /// any tap before. `None` with no account signed in.
    #[cfg(feature = "tape")]
    pub fn tap(&self) -> Option<UnboundedReceiver<Tapped>> {
        let (tx, rx) = mpsc::unbounded();
        self.inner
            .update_unseen(|account| account.state.tap = Some(tx))?;
        Some(rx)
    }

    // --- The reset by email --- //

    /// Asks lexe.bot to mail `email` a link that resets its account, and one
    /// that only stops its plan's renewal, if an account has this address.
    /// The answer is the same either way: only a malformed address, a limit
    /// or the network fails it.
    pub async fn ask_reset(&self, email: String) -> Result<(), ErrorView> {
        self.ask(|answer| Effect::AskReset { email, answer }).await
    }

    /// What the mailed link `token` does, for its page to show before it is
    /// used, which looking doesn't. A link that is unknown, expired or used
    /// fails with kind `link_gone`.
    pub async fn look_at_link(
        &self,
        token: Secret,
    ) -> Result<LinkView, ErrorView> {
        self.ask(|answer| Effect::LookAtLink { token, answer })
            .await
    }

    /// Resets the account of the mailed link `token` to a new one under
    /// `password`, as signing up makes one, then shows its recovery code as
    /// after signing up. What the device kept is cleared, as by a sign-out,
    /// once lexe.bot has answered; until then, and if the reset fails, it
    /// stays as it was. Fails without the lease, which `use_here` takes.
    pub async fn reset(
        &self,
        token: Secret,
        password: Secret,
    ) -> Result<(), ErrorView> {
        self.ask(|answer| Effect::Reset {
            token,
            password,
            answer,
        })
        .await
    }

    /// Stops the renewal of the plan of the mailed link `token`'s account:
    /// gives the renewal now.
    pub async fn stop_renewal(
        &self,
        token: Secret,
    ) -> Result<RenewalView, ErrorView> {
        self.ask(|answer| Effect::StopRenewal { token, answer })
            .await
    }

    // --- The waiting list --- //

    /// Whether signing up needs an invite, for the sign-up screen to say so
    /// before anything is typed. A screen that can't ask behaves as if it
    /// doesn't know.
    pub async fn signup_policy(&self) -> Result<SignupPolicy, ErrorView> {
        self.ask(|answer| Effect::AskSignupPolicy { answer }).await
    }

    /// Asks lexe.bot to mail `email` a link that confirms its place on the
    /// waiting list. The answer is the same whether or not the address is
    /// on it, or an account's: only a malformed address, a limit, a server
    /// where signing up is open (kind `signup_open`), or the network fails
    /// it.
    pub async fn join_waitlist(&self, email: String) -> Result<(), ErrorView> {
        self.ask(|answer| Effect::JoinWaitlist { email, answer })
            .await
    }

    /// Puts the address of the mailed link `token` on the waiting list. A
    /// link that is unknown or lapsed fails with kind `link_gone`.
    pub async fn confirm_waitlist(
        &self,
        token: Secret,
    ) -> Result<(), ErrorView> {
        self.ask(|answer| Effect::ConfirmWaitlist { token, answer })
            .await
    }

    /// Takes the address of the mailed link `token` off the waiting list. A
    /// link whose address isn't on it fails with kind `link_gone`.
    pub async fn leave_waitlist(&self, token: Secret) -> Result<(), ErrorView> {
        self.ask(|answer| Effect::LeaveWaitlist { token, answer })
            .await
    }

    // --- A home's files --- //
    // Each fails at once unless `home`, as its view names it, is online and
    // takes these calls (its `files.changes_files`); and fails if its
    // session ends before the answer. A path resolves as for `list_files`.

    /// Reads up to `len` bytes, at most [`MAX_FILE_CHUNK_LEN`], from
    /// `offset` of the file at `path` on `home`, with the file's size as it
    /// is now. Of the file that shows on a cloud home, this reads what the
    /// client has read of it, as of one whose view has a `copy` while the
    /// home is out of reach.
    pub async fn read_file_range(
        &self,
        home: String,
        path: String,
        offset: u64,
        len: u64,
    ) -> Result<FileRangeView, ErrorView> {
        let len = len.min(MAX_FILE_CHUNK_LEN);
        self.call_files(|state, answer| {
            state.read_file_range(&home, path, offset, len, answer)
        })
        .await
    }

    /// Uploads `data`, at most [`MAX_FILE_CHUNK_LEN`] bytes, at `offset` of
    /// the file to be at `path` on `home`: a piece of upload `upload`, or of
    /// a new one, at offset 0, without. Pieces go in order, one at a time,
    /// each where the one before ended. The `last` puts the file at `path`;
    /// until then, nothing is there. A file at `path` fails it unless
    /// `replace`. An upload that fails, or that `cancel_upload` cancels,
    /// leaves nothing.
    pub async fn write_file(
        &self,
        home: String,
        path: String,
        upload: Option<String>,
        offset: u64,
        data: Vec<u8>,
        last: bool,
        replace: bool,
    ) -> Result<FileWrittenView, ErrorView> {
        let other = |message| ErrorView::new(ErrorKind::Other, message);
        if data.len() as u64 > MAX_FILE_CHUNK_LEN {
            return Err(other("A piece of a file is at most 1 MiB"));
        }
        let upload = match upload {
            Some(upload) => upload
                .parse::<UploadId>()
                .map_err(|_| other("That upload doesn't exist"))?,
            None => UploadId::from_rng(&mut SysRng::new()),
        };
        let message = |request| ToHome::WriteFile {
            request,
            path,
            upload,
            offset,
            data,
            last,
            replace,
            base: None,
        };
        self.call_files(|state, answer| {
            state.call_files(&home, message, Call::Write { upload, answer })
        })
        .await
    }

    /// Cancels upload `upload` to `home`, which leaves nothing. The home
    /// isn't told while its session is closed, and drops the upload as the
    /// session ends.
    pub fn cancel_upload(&self, home: String, upload: String) {
        self.inner.update_unseen(|account| {
            account.state.cancel_upload(&home, &upload);
        });
    }

    /// Makes a folder at `path` on `home`, in a folder that is there.
    /// Anything at `path` fails it.
    pub async fn make_folder(
        &self,
        home: String,
        path: String,
    ) -> Result<(), ErrorView> {
        let message = |request| ToHome::MakeFolder { request, path };
        self.call_files(|state, answer| {
            state.call_files(&home, message, Call::Change(answer))
        })
        .await
    }

    /// Renames the file or folder at `from` on `home` to `to`, which may be
    /// in another folder. Anything at `to` fails it, and is never
    /// replaced.
    pub async fn rename_file(
        &self,
        home: String,
        from: String,
        to: String,
    ) -> Result<(), ErrorView> {
        let message = |request| ToHome::RenameFile { request, from, to };
        self.call_files(|state, answer| {
            state.call_files(&home, message, Call::Change(answer))
        })
        .await
    }

    /// Removes the file at `path` on `home`, or the folder: with what is in
    /// it if `recursive`, else only if it is empty.
    pub async fn remove_file(
        &self,
        home: String,
        path: String,
        recursive: bool,
    ) -> Result<(), ErrorView> {
        let message = |request| ToHome::RemoveFile {
            request,
            path,
            recursive,
        };
        self.call_files(|state, answer| {
            state.call_files(&home, message, Call::Change(answer))
        })
        .await
    }

    /// Moves the file or folder at `path` on `home` to its Trash, from which
    /// `restore_trash` puts it back: on a home whose `files.has_trash`, what
    /// is in a folder whose `trashes`. Gives its entry there.
    pub async fn trash_file(
        &self,
        home: String,
        path: String,
    ) -> Result<TrashEntryView, ErrorView> {
        let message = |request| ToHome::TrashFile { request, path };
        self.call_files(|state, answer| {
            state.call_trash(&home, message, Call::Trash(answer))
        })
        .await
    }

    /// Puts entry `id` of `home`'s Trash back where it was: in its old
    /// folder, made again if gone, and under a new name if its own is taken
    /// there. Gives where it went, as `list_files` takes it.
    pub async fn restore_trash(
        &self,
        home: String,
        id: String,
    ) -> Result<String, ErrorView> {
        let message = |request| ToHome::RestoreTrash { request, id };
        self.call_files(|state, answer| {
            state.call_trash(&home, message, Call::Restore(answer))
        })
        .await
    }

    /// Deletes entry `id` of `home`'s Trash for good.
    pub async fn delete_trash(
        &self,
        home: String,
        id: String,
    ) -> Result<(), ErrorView> {
        let id = Some(id);
        let message = |request| ToHome::DeleteTrash { request, id };
        self.call_files(|state, answer| {
            state.call_trash(&home, message, Call::Change(answer))
        })
        .await
    }

    /// Deletes all that is in `home`'s Trash for good.
    pub async fn empty_trash(&self, home: String) -> Result<(), ErrorView> {
        let message = |request| ToHome::DeleteTrash { request, id: None };
        self.call_files(|state, answer| {
            state.call_trash(&home, message, Call::Change(answer))
        })
        .await
    }

    /// Makes `call`, which sends a home a call with where its answer goes,
    /// and awaits the answer.
    async fn call_files<T>(
        &self,
        call: impl FnOnce(&mut AccountState, Answer<T>),
    ) -> Result<T, ErrorView> {
        let (answer, answered) = oneshot::channel();
        // No view changes until the answer, so none is rendered.
        let called = self
            .inner
            .update_unseen(|account| call(&mut account.state, answer));
        called.ok_or_else(ErrorView::locked)?;
        let stopped = ErrorView::new(ErrorKind::Other, "Stopped");
        answered.await.unwrap_or(Err(stopped))
    }

    // --- Live view --- //

    /// Opens the live view of chat `chat`'s tab in its home's browser, with
    /// pictures at most `max_width` pixels wide, and wakes the home if it
    /// sleeps. Only a cloud home has a browser.
    pub fn live_view(
        &self,
        chat: &str,
        max_width: u32,
    ) -> Result<LiveView, ErrorView> {
        let (chat, home) = self.inner.read(|state| {
            let account =
                state.session.account().ok_or_else(ErrorView::locked)?;
            let (chat, home) = account.state.known_chat_home(chat)?;
            match account.state.is_cloud(&home) {
                true => Ok((chat, home)),
                false => Err(ErrorView::new(
                    ErrorKind::Other,
                    "Only Cloud's agent has a browser.",
                )),
            }
        })?;
        Ok(LiveView::open(self.inner.clone(), home, chat, max_width))
    }

    // --- Desktop view --- //

    /// Opens the view of home `home`'s desktop, and wakes the desktop if it
    /// sleeps. Only a cloud home has a desktop: else the view closes at
    /// once, saying so.
    pub fn desktop_view(&self, home: &str) -> DesktopView {
        DesktopView::open(self.inner.clone(), home)
    }

    /// Opens the screen of home `home`'s desktop, drawn here from the view
    /// that [`desktop_view`](Self::desktop_view) opens.
    pub fn desktop_screen(&self, home: &str) -> DesktopScreen {
        let view = self.desktop_view(home);
        DesktopScreen::new(view, self.inner.platform.clone())
    }

    // --- Attachments --- //

    /// Seals the file `name`, of `media_type` such as `image/png`, and
    /// uploads it, once the files attached before it are uploaded: what a
    /// `send` needs to carry it. A file over [`MAX_BLOB_DATA_LEN`] fails at
    /// once with kind `too_large`, and one past the account's storage with
    /// `storage_full`. Without a type, it is `application/octet-stream`.
    pub async fn attach(
        &self,
        name: String,
        media_type: String,
        data: Vec<u8>,
    ) -> Result<AttachmentView, ErrorView> {
        if data.len() > MAX_BLOB_DATA_LEN {
            return Err(ErrorView::too_large(&name));
        }
        self.check_unlocked()?;
        let media_type = match media_type.is_empty() {
            true => "application/octet-stream".to_owned(),
            false => media_type,
        };
        let file = File {
            name,
            media_type,
            data,
        };
        self.ask(|answer| Effect::Attach { file, answer }).await
    }

    /// Adds the image `name`, of `media_type` such as `image/png`, to the
    /// draft of incognito chat `chat`, in memory alone. It is a JPEG, PNG,
    /// GIF or WebP within a camera's bounds, as its header says.
    pub fn attach_incognito(
        &self,
        chat: &str,
        name: String,
        media_type: &str,
        data: Vec<u8>,
    ) -> Result<AttachmentView, ErrorView> {
        self.inner.update(|state| {
            let account =
                state.session.account_mut().ok_or_else(ErrorView::locked)?;
            account.state.attach_incognito(chat, name, media_type, data)
        })
    }

    /// The bytes of the file attached as blob `hash`, downloaded and opened.
    /// An incognito chat's file comes from memory alone.
    pub async fn download(&self, hash: String) -> Result<Vec<u8>, ErrorView> {
        if Image::names(&hash) {
            let data = self.inner.read(|state| {
                let account = state.session.account()?;
                account.state.incognito.file(&hash)
            });
            return data.map(|data| data.to_vec()).ok_or_else(|| {
                ErrorView::new(ErrorKind::Other, "That file doesn't exist")
            });
        }
        let hash = hash.parse::<BlobHash>().map_err(|_| {
            ErrorView::new(ErrorKind::Other, "That file doesn't exist")
        })?;
        self.check_unlocked()?;
        self.ask(|answer| Effect::Download { hash, answer }).await
    }

    /// The bytes of picture `file`, downloaded and opened, if a device may
    /// draw them: a JPEG or PNG as its type says, whose header, read
    /// without decoding, is within a device's bounds. A UI draws a picture
    /// only from bytes this gives.
    pub async fn picture(
        &self,
        file: AttachmentView,
    ) -> Result<Vec<u8>, ErrorView> {
        let not_drawn = || ErrorView::new(ErrorKind::Other, "Not a picture");
        let kind = Kind::of(&file.media_type)
            .filter(|_| file.size <= PictureView::MAX_SIZE)
            .ok_or_else(not_drawn)?;
        let data = self.download(file.hash).await?;
        kind.check(&data).map_err(|_| not_drawn())?;
        Ok(data)
    }

    /// The bytes of attachment `file`, downloaded and opened, if a device
    /// may draw them where an attachment shows: a JPEG, PNG, GIF or WebP as
    /// its type says, whose header is within a camera's bounds. A UI draws
    /// an attachment as a picture only from bytes this gives.
    pub async fn attached_picture(
        &self,
        file: AttachmentView,
    ) -> Result<Vec<u8>, ErrorView> {
        let not_drawn = || ErrorView::new(ErrorKind::Other, "Not a picture");
        let kind = Kind::attached(&file.media_type).ok_or_else(not_drawn)?;
        let data = self.download(file.hash).await?;
        kind.check_attached(&data).map_err(|_| not_drawn())?;
        Ok(data)
    }

    // --- Export --- //

    /// Chat `chat` as a Markdown file with `parts`, made from what this
    /// device holds: the chat need not be open, nor its home awake. Fails
    /// for a chat the device doesn't hold.
    pub fn export_chat(
        &self,
        chat: &str,
        parts: ExportParts,
    ) -> Result<ChatExportView, ErrorView> {
        self.inner.read(|state| match state.session.account() {
            Some(account) => account.state.export(chat, parts),
            None => Err(ErrorView::locked()),
        })
    }

    // --- Reports --- //

    /// Reports reply `node` to Lexe with `note`, what the user wrote of it,
    /// which may be empty. It sends the reply's model and its text as this
    /// device holds it, only the first [`ReportRequest::MAX_REPLY_LEN`]
    /// bytes of a longer one. lexe.bot mails the report to Lexe's support,
    /// and doesn't keep it. Past the account's reports for the day, it
    /// fails with kind `rate_limited`, whose message says so.
    pub async fn report_reply(
        &self,
        node: String,
        note: String,
    ) -> Result<(), ErrorView> {
        let report =
            self.inner.read(|state| match state.session.account() {
                Some(account) => account.state.report(&node, note),
                None => Err(ErrorView::locked()),
            })?;
        self.ask(|answer| Effect::Report { report, answer }).await
    }

    // --- Feedback --- //

    /// Sends Lexe feedback: `text`, `pictures`, each the file of a picture
    /// such as a screenshot, and chat `chat`, whole, if the user chose to
    /// include it. It needs text or a picture, within [`Feedback`]'s limits.
    /// The device encodes each picture anew from its pixels alone, named by
    /// its place, and seals it all to Lexe's feedback key, so that lexe.bot
    /// keeps what it can't read. A picture that can't be read fails by its
    /// place, as "screenshot 2"; past the account's feedback for the day it
    /// fails with kind `rate_limited`, and too large with kind `too_large`,
    /// saying what to leave out. Any other failure says to try again, as
    /// nothing was lost. Where the account's `sends_feedback` is false, it
    /// fails saying so.
    ///
    /// [`Feedback`]: lexe_bot_core::feedback::Feedback
    pub async fn send_feedback(
        &self,
        text: String,
        pictures: Vec<Vec<u8>>,
        chat: Option<String>,
    ) -> Result<(), ErrorView> {
        let chat = self.inner.read(|state| match state.session.account() {
            Some(account) => chat
                .map(|chat| account.state.feedback_chat(&chat))
                .transpose(),
            None => Err(ErrorView::locked()),
        })?;
        let draft = Draft::new(text, pictures, chat)?;
        self.ask(|answer| Effect::Feedback { draft, answer }).await
    }

    /// Sends `transactions`, the purchases that StoreKit gave the iPhone
    /// app, each the JWS that Apple signed, to lexe.bot, which applies each
    /// once; then reads the account again, whose plan and credit they may
    /// change. Answers what became of each, in order. Or it fails as a
    /// whole, though some may have been applied, and the app sends them all
    /// again later, when those come back `already`.
    pub async fn apple_transactions(
        &self,
        transactions: Vec<String>,
    ) -> Result<Vec<AppleOutcome>, ErrorView> {
        self.check_unlocked()?;
        self.ask(|answer| Effect::AppleTransactions {
            transactions,
            answer,
        })
        .await
    }

    /// Fails unless an account is unlocked here.
    fn check_unlocked(&self) -> Result<(), ErrorView> {
        let ready = self
            .inner
            .read(|state| matches!(state.session, Session::Ready(_)));
        ready.then_some(()).ok_or_else(ErrorView::locked)
    }

    /// Runs the effect that `effect` makes, and awaits its answer.
    async fn ask<T>(
        &self,
        effect: impl FnOnce(Answer<T>) -> Effect,
    ) -> Result<T, ErrorView> {
        let (answer, answered) = oneshot::channel();
        self.inner.backend.run(&self.inner, effect(answer));
        let stopped = ErrorView::new(ErrorKind::Other, "Stopped");
        answered.await.unwrap_or(Err(stopped))
    }
}

impl Stream for Updates {
    type Item = Update;

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Update>> {
        Pin::new(&mut self.0).poll_next(cx)
    }
}

impl Inner {
    /// Changes the state with `change`, then sends the updates.
    pub fn update<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let mut state = self.lock();
        let result = change(&mut state);
        let now = self.platform.now_ms();
        let mut effects = match state.session {
            Session::Starting => Vec::new(),
            _ => {
                let held = std::mem::take(&mut state.held).into_iter();
                held.flat_map(|intent| state.dispatch(intent, now))
                    .collect::<Vec<_>>()
            }
        };
        // Check the opening after any earlier sends, under the same lock.
        if let Some(account) = state.session.account_mut()
            && let Some(intent) = account.state.take_mail_chat()
        {
            effects.extend(state.dispatch(intent, now));
        }
        if let Some(account) = state.session.account_mut() {
            if let Some(record) =
                account.state.complete_model_warning(now, &account.keys)
            {
                effects.push(Effect::Append(vec![record]));
            }
            effects.append(&mut account.state.effects);
        }
        // A reply the user sees, as it comes or as they look, is read.
        effects.extend(state.read_viewed(now));
        state.emit(now);
        drop(state);
        self.run(effects);
        result
    }

    /// Starts `effects`, which a change to the state asked for.
    pub fn run(&self, effects: Vec<Effect>) {
        let Some(me) = self.me.upgrade() else {
            return;
        };
        for effect in effects {
            self.backend.run(&me, effect);
        }
    }

    /// Reads the state, changing nothing.
    pub fn read<R>(&self, read: impl FnOnce(&State) -> R) -> R {
        read(&self.lock())
    }

    /// Changes the signed-in account's state, if there is one.
    pub fn update_account<R>(
        &self,
        change: impl FnOnce(&mut Account) -> R,
    ) -> Option<R> {
        self.update(|state| state.session.account_mut().map(change))
    }

    /// Changes the signed-in account's state, if there is one, where no
    /// view shows: no update is sent.
    pub fn update_unseen<R>(
        &self,
        change: impl FnOnce(&mut Account) -> R,
    ) -> Option<R> {
        let mut state = self.lock();
        let account = state.session.account_mut()?;
        let result = change(account);
        let effects = std::mem::take(&mut account.state.effects);
        drop(state);
        self.run(effects);
        Some(result)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic while locked leaves no half-made change worth refusing.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl State {
    /// On a platform that keeps the seed `seed_kept`: where the user
    /// chooses, the choice is on until the backend reads it. A backend that
    /// `sends_feedback` has the UI offer it.
    fn new(
        session: Session,
        seed_kept: SeedKept,
        sends_feedback: bool,
    ) -> Self {
        Self {
            session,
            sent: Views::default(),
            subscribers: Vec::new(),
            once: Vec::new(),
            sign_up_unfinished: false,
            keep_unlocked: match seed_kept {
                SeedKept::Always => None,
                SeedKept::Chosen => Some(true),
            },
            model_consent: false,
            sends_feedback,
            held: Vec::new(),
            tz: None,
            viewing: None,
            #[cfg(test)]
            delta_emits: 0,
            #[cfg(test)]
            whole_blocks: 0,
        }
    }

    /// A new subscriber's updates: one of each view as it is now, then those
    /// that follow.
    fn subscribe(&mut self) -> UnboundedReceiver<Update> {
        let (tx, rx) = mpsc::unbounded();
        for update in self.sent.snapshot() {
            let _ = tx.unbounded_send(update);
        }
        self.subscribers.push(tx);
        rx
    }

    /// Applies `intent`, at `now` in unix milliseconds.
    fn dispatch(&mut self, intent: Intent, now: u64) -> Vec<Effect> {
        if let Some(account) = self.session.account_mut() {
            account.state.mark_changed(Changed::All);
        }
        if let Intent::SetTimeZone { tz } = intent {
            self.tz = tz.filter(|tz| !tz.is_empty());
            return Vec::new();
        }
        if let Intent::Viewing { chat } = intent {
            self.viewing = chat.and_then(|chat| chat.parse().ok());
            return Vec::new();
        }
        match self.session {
            Session::Starting => {
                self.held.push(intent);
                return Vec::new();
            }
            Session::UpdateRequired { .. } => return Vec::new(),
            _ => (),
        }
        match intent {
            Intent::SignUp { .. }
            | Intent::DiscardSignUp
            | Intent::SignIn { .. }
            | Intent::Recover { .. }
            | Intent::EnterCode { .. }
            | Intent::CancelCode
            | Intent::Unlock { .. }
            | Intent::Lock
            | Intent::SignOut
            | Intent::ChangePassword { .. }
            | Intent::UseHere
            | Intent::ResetDevice => vec![Effect::Account(intent)],
            Intent::ResendCode { .. } => {
                // The last error clears while a code is asked for, so that
                // a refusal shows anew, even one the same as the last.
                if let Session::AwaitingCode { error, .. } = &mut self.session {
                    *error = None;
                }
                vec![Effect::Account(intent)]
            }
            Intent::ResumeCode { .. } => match self.session {
                Session::SignedOut { .. } => vec![Effect::Account(intent)],
                _ => Vec::new(),
            },
            Intent::KeepUnlocked { .. } => match self.keep_unlocked {
                Some(_) => vec![Effect::Account(intent)],
                None => Vec::new(),
            },
            Intent::SetFileCache { size } => {
                let Session::Ready(account) = &mut self.session else {
                    return Vec::new();
                };
                account.state.set_file_cache(size);
                vec![Effect::Account(intent)]
            }
            Intent::ConsentToModels => match self.session {
                Session::Ready(_) => vec![Effect::Account(intent)],
                _ => Vec::new(),
            },
            Intent::DeleteAccount { .. } => {
                let Session::Ready(account) = &mut self.session else {
                    return Vec::new();
                };
                if let Some(
                    AccountDeletion::Stretching
                    | AccountDeletion::Disconnecting
                    | AccountDeletion::Deleting,
                ) = account.deletion
                {
                    return Vec::new();
                }
                account.deletion = Some(AccountDeletion::Stretching);
                vec![Effect::Account(intent)]
            }
            Intent::SetEmail { .. }
            | Intent::ConfirmEmail { .. }
            | Intent::RemoveEmail { .. } => {
                let Session::Ready(account) = &mut self.session else {
                    return Vec::new();
                };
                // One change at a time. A code is confirmed only once mailed,
                // and an email removed only if there is one.
                let next = match (&intent, &account.email_change) {
                    (
                        _,
                        Some(
                            EmailChange::Sending
                            | EmailChange::Confirming
                            | EmailChange::Removing,
                        ),
                    ) => return Vec::new(),
                    (Intent::SetEmail { .. }, _) => EmailChange::Sending,
                    (
                        Intent::ConfirmEmail { .. },
                        Some(EmailChange::AwaitingCode { .. }),
                    ) => EmailChange::Confirming,
                    (Intent::RemoveEmail { .. }, _)
                        if account.email.is_some() =>
                        EmailChange::Removing,
                    _ => return Vec::new(),
                };
                account.email_change = Some(next);
                vec![Effect::Account(intent)]
            }
            Intent::ResendEmailCode => {
                // As for `resend_code`, the last error clears while a code
                // is asked for.
                let Some(EmailChange::AwaitingCode { error, .. }) = self
                    .session
                    .account_mut()
                    .and_then(|account| account.email_change.as_mut())
                else {
                    return Vec::new();
                };
                *error = None;
                vec![Effect::Account(intent)]
            }
            Intent::CancelEmailChange => {
                if let Some(account) = self.session.account_mut()
                    && let Some(
                        EmailChange::AwaitingCode { .. }
                        | EmailChange::Refused { .. },
                    ) = account.email_change
                {
                    account.email_change = None;
                }
                Vec::new()
            }
            Intent::DismissAccountDeletion => {
                if let Some(account) = self.session.account_mut()
                    && let Some(AccountDeletion::Refused { .. }) =
                        account.deletion
                {
                    account.deletion = None;
                }
                Vec::new()
            }
            Intent::RecoveryCodeSaved => {
                if let Session::RecoveryCode { .. } = self.session {
                    let account = self.session.take_account();
                    let account = account.expect("A new account");
                    self.session = Session::Ready(account);
                    return Vec::new();
                }
                // A replacement's new code, sent once at a time.
                let Some(account) = self.session.account_mut() else {
                    return Vec::new();
                };
                let Some(RecoveryChange::Showing { code, .. }) =
                    &account.recovery_change
                else {
                    return Vec::new();
                };
                let code = code.clone();
                account.recovery_change =
                    Some(RecoveryChange::Sending { code });
                vec![Effect::Account(intent)]
            }
            Intent::ReplaceRecoveryCode { .. } => {
                let Session::Ready(account) = &mut self.session else {
                    return Vec::new();
                };
                // One at a time.
                let (None | Some(RecoveryChange::Refused { .. })) =
                    account.recovery_change
                else {
                    return Vec::new();
                };
                account.recovery_change = Some(RecoveryChange::Stretching);
                vec![Effect::Account(intent)]
            }
            Intent::CancelRecoveryCode => {
                let Some(account) = self.session.account_mut() else {
                    return Vec::new();
                };
                match account.recovery_change {
                    // The backend drops the new code's request it holds.
                    Some(RecoveryChange::Showing { .. }) => {
                        account.recovery_change = None;
                        vec![Effect::Account(intent)]
                    }
                    Some(RecoveryChange::Refused { .. }) => {
                        account.recovery_change = None;
                        Vec::new()
                    }
                    _ => Vec::new(),
                }
            }
            intent => {
                let Session::Ready(account) = &mut self.session else {
                    return Vec::new();
                };
                let incognito = |chat: &Option<String>| {
                    chat.as_deref().is_some_and(|chat| {
                        account.state.incognito_chat(chat).is_ok()
                    })
                };
                let unsent = match &intent {
                    // A UI may keep what comes back as the chat's draft.
                    Intent::Send { chat, .. } if incognito(chat) => None,
                    Intent::Send {
                        chat,
                        text,
                        attachments,
                        ..
                    } => Some(Update::Unsent {
                        chat: chat.clone(),
                        text: text.clone(),
                        attachments: attachments.clone(),
                    }),
                    Intent::SendFromOpening {
                        text, attachments, ..
                    } => Some(Update::Unsent {
                        chat: None,
                        text: text.clone(),
                        attachments: attachments.clone(),
                    }),
                    _ => None,
                };
                let tz = self.tz.as_deref();
                match account.dispatch(intent, now, tz, &mut self.once) {
                    Ok(effects) => effects,
                    Err(error) => {
                        self.once.extend(unsent);
                        self.once.push(Update::Error { error });
                        Vec::new()
                    }
                }
            }
        }
    }

    /// Ends the account's `change_password`, with `error` if it failed.
    pub fn password_changed(&mut self, error: Option<ErrorView>) {
        if let Some(account) = self.session.account_mut() {
            account.changing_password = false;
        }
        self.once.push(Update::PasswordChanged { error });
    }

    /// Shows `error` for a moment.
    pub fn error(&mut self, error: ErrorView) {
        self.once.push(Update::Error { error });
    }

    /// Writes, at `now`, that the user saw the chat they can see, if its
    /// last turn ended after what they saw of it.
    fn read_viewed(&mut self, now: u64) -> Option<Effect> {
        let chat = self.viewing?;
        let Session::Ready(account) = &mut self.session else {
            return None;
        };
        let record = account.state.read(chat, now, &account.keys)?;
        Some(Effect::Append(vec![record]))
    }

    /// Sends what changed since the views were last sent, as they stand at
    /// `now` in unix milliseconds.
    fn emit(&mut self, now: u64) {
        let mut updates = match self.delta_updates(now) {
            Some(updates) => updates,
            None => {
                let views = self.render(now, true);
                #[cfg(test)]
                {
                    self.whole_blocks += views.blocks.len();
                }
                if let Some(account) = self.session.account_mut() {
                    account.state.shown_live(now);
                }
                self.sent.diff(views)
            }
        };
        updates.append(&mut self.once);
        if let Some(account) = self.session.account_mut() {
            updates.append(&mut account.state.once);
        }
        if updates.is_empty() {
            return;
        }
        self.subscribers.retain(|subscriber| {
            updates
                .iter()
                .all(|update| subscriber.unbounded_send(update.clone()).is_ok())
        });
    }

    /// The updates since the views were last sent if a delta alone changed
    /// the state, with its item's blocks rendered alone, or none if the views
    /// need rendering whole. Only the open chat's blocks show a live item, so
    /// a delta that changed none, as one of a chat not open, renders no
    /// block. Besides them, the chat's header shows its wait, which restarts
    /// as its turn is heard of, and the routines change with the time. A
    /// message of a chat not open renders every view but the open chat's
    /// blocks.
    fn delta_updates(&mut self, now: u64) -> Option<Vec<Update>> {
        let account = self.session.account_mut()?;
        let changed =
            std::mem::replace(&mut account.state.changed, Changed::Unmarked);
        if !matches!(
            changed,
            Changed::Live { .. } | Changed::Dropped | Changed::Elsewhere
        ) {
            return None;
        }
        // An unlocked account's views show once its recovery code is saved.
        let Session::Ready(account) = &mut self.session else {
            return None;
        };
        let state = &mut account.state;
        let open = state.open?;
        let chat = self.sent.chat.as_ref()?;
        // The blocks sent must be the open chat's.
        if chat.id != open.to_string() {
            return None;
        }
        if changed == Changed::Elsewhere {
            return Some(self.updates_but_blocks(now));
        }
        let blocks = match changed {
            Changed::Live { item, field } => state.delta_blocks(
                open,
                item,
                field,
                now,
                &mut self.sent.blocks,
            )?,
            _ => Vec::new(),
        };

        let mut updates = Vec::new();
        let chat = state.chat_view();
        if chat != self.sent.chat {
            self.sent.chat = chat.clone();
            updates.push(Update::Chat { chat });
        }
        if !blocks.is_empty() {
            updates.push(Update::Blocks {
                chat: open.to_string(),
                keys: None,
                blocks,
            });
        }
        let routines = state.routine_views(now);
        if routines != self.sent.routines {
            self.sent.routines = routines;
            let overview = self.sent.settings_overview();
            if let Some(settings) = &mut self.sent.settings
                && settings.overview != overview
            {
                settings.overview = overview;
                updates.push(Update::Settings {
                    settings: self.sent.settings.clone(),
                });
            }
            updates.push(Update::Routines {
                routines: self.sent.routines.clone(),
            });
        }
        #[cfg(test)]
        self.check_delta(now);
        Some(updates)
    }

    /// The updates since the views were last sent, rendered whole but for
    /// the open chat's blocks, which stay as sent.
    fn updates_but_blocks(&mut self, now: u64) -> Vec<Update> {
        let blocks = std::mem::take(&mut self.sent.blocks);
        let views = self.render(now, false);
        let updates = self.sent.diff(views);
        self.sent.blocks = blocks;
        #[cfg(test)]
        self.check_delta(now);
        updates
    }

    /// Counts an emit that rendered a delta alone, and checks, unless the
    /// tests measure in release or a live item's field shows behind, that
    /// the views as sent are those that rendering them whole gives.
    #[cfg(test)]
    fn check_delta(&mut self, now: u64) {
        self.delta_emits += 1;
        let account = self.session.account();
        let behind = account.is_some_and(|account| account.state.behind());
        if cfg!(debug_assertions) && !behind {
            let views = self.render(now, true);
            assert_eq!(self.sent, views, "A delta's views as rendered whole");
        }
    }

    /// The views at `now`, with the open chat's blocks if `blocks`.
    fn render(&mut self, now: u64, blocks: bool) -> Views {
        let session = match &self.session {
            Session::Starting => SessionView::Starting,
            Session::OpenElsewhere { error } => SessionView::OpenElsewhere {
                error: error.clone(),
            },
            Session::Failed { error, unreadable } => SessionView::Failed {
                error: error.clone(),
                unreadable: *unreadable,
            },
            Session::SignedOut { error } => SessionView::SignedOut {
                error: error.clone(),
                sign_up_unfinished: self.sign_up_unfinished,
                keep_unlocked: self.keep_unlocked,
            },
            Session::Working { task, step } => SessionView::Working {
                task: *task,
                step: *step,
                steps: task.steps().to_vec(),
            },
            Session::AwaitingCode {
                task,
                email,
                mail_kept,
                error,
                flow,
                invite,
                invite_months,
                mailed_at,
                password_needed,
            } => SessionView::AwaitingCode {
                task: *task,
                email: email.clone(),
                mail_kept: *mail_kept,
                error: error.clone(),
                flow: flow.clone(),
                invite: invite.clone(),
                invite_months: *invite_months,
                mailed_at: *mailed_at,
                password_needed: *password_needed,
            },
            Session::RecoveryCode { code, account } =>
                SessionView::RecoveryCode {
                    account: account.number.to_string(),
                    code: code.clone(),
                    email: account.email.clone(),
                },
            Session::Ready(account) => SessionView::Ready {
                account: AccountView {
                    number: account.number.to_string(),
                    email: account.email.clone(),
                    email_refused: account.email_refused,
                    changing_password: account.changing_password,
                    deletion: account.deletion.clone(),
                    email_change: account.email_change.clone(),
                    no_recovery_code: account.no_recovery_code,
                    recovery_change: account.recovery_change.clone(),
                    attach: account
                        .state
                        .attaching
                        .as_ref()
                        .map(|attaching| attaching.state.clone()),
                    sync: account.state.sync_view(),
                    erases: account.state.erases,
                    erases_entries: account.state.erases_entries,
                    keep_unlocked: self.keep_unlocked,
                    file_cache: account.state.copies.cache,
                    model_consent: self.model_consent,
                    sends_feedback: self.sends_feedback,
                    shares: account.state.share_views(),
                },
            },
            Session::Locked { number, error } => SessionView::Locked {
                account: number.to_string(),
                error: error.clone(),
                keep_unlocked: self.keep_unlocked,
            },
            Session::UpdateRequired { message } =>
                SessionView::UpdateRequired {
                    message: message.clone(),
                },
        };
        let Session::Ready(account) = &mut self.session else {
            return Views {
                session: Some(session),
                ..Views::default()
            };
        };
        let state = &mut account.state;
        state.note_waits(now);
        let mut chats = state.chat_summaries();
        // The search reads the saved chats alone.
        let search = state.search_view(&chats);
        state.add_incognito(&mut chats);
        let chat = state.chat_view();
        let blocks = match (state.open, &chat) {
            (Some(open), Some(_)) if blocks => state.blocks(open, now),
            _ => Vec::new(),
        };
        let mut views = Views {
            session: Some(session),
            search,
            chats,
            chat,
            blocks,
            homes: state.home_views(),
            credits: state.credits_view(),
            credit_history: state.credit_history_view(),
            models: state.model_views(),
            settings: Some(state.settings_view()),
            routines: state.routine_views(now),
            bots: state.bots_view(),
        };
        let overview = views.settings_overview();
        if let Some(settings) = &mut views.settings {
            settings.overview = overview;
        }
        views
    }
}

impl Session {
    /// Where another client opened what the device keeps in a newer layout,
    /// which this one can't read until the page reloads.
    pub fn newer_layout() -> Self {
        let message =
            "A newer lexe.bot is open in another tab, so reload this page";
        let error = ErrorView::new(ErrorKind::Other, message);
        Self::Failed {
            error,
            unreadable: false,
        }
    }

    /// The unlocked account.
    pub fn account(&self) -> Option<&Account> {
        match self {
            Self::RecoveryCode { account, .. } | Self::Ready(account) =>
                Some(account),
            Self::Starting
            | Self::OpenElsewhere { .. }
            | Self::Failed { .. }
            | Self::SignedOut { .. }
            | Self::Working { .. }
            | Self::AwaitingCode { .. }
            | Self::Locked { .. }
            | Self::UpdateRequired { .. } => None,
        }
    }

    /// The unlocked account.
    pub fn account_mut(&mut self) -> Option<&mut Account> {
        match self {
            Self::RecoveryCode { account, .. } | Self::Ready(account) =>
                Some(account),
            Self::Starting
            | Self::OpenElsewhere { .. }
            | Self::Failed { .. }
            | Self::SignedOut { .. }
            | Self::Working { .. }
            | Self::AwaitingCode { .. }
            | Self::Locked { .. }
            | Self::UpdateRequired { .. } => None,
        }
    }

    /// Takes the unlocked account, leaving the session signed out.
    pub fn take_account(&mut self) -> Option<Box<Account>> {
        let session = std::mem::replace(self, Self::SignedOut { error: None });
        match session {
            Self::RecoveryCode { account, .. } | Self::Ready(account) =>
                Some(account),
            Self::Starting
            | Self::OpenElsewhere { .. }
            | Self::Failed { .. }
            | Self::SignedOut { .. }
            | Self::Working { .. }
            | Self::AwaitingCode { .. }
            | Self::Locked { .. }
            | Self::UpdateRequired { .. } => None,
        }
    }
}

impl Account {
    /// Applies one of the chats' and homes' intents. A message carries
    /// `tz`, the device's time zone.
    fn dispatch(
        &mut self,
        intent: Intent,
        now: u64,
        tz: Option<&str>,
        once: &mut Vec<Update>,
    ) -> Result<Vec<Effect>, ErrorView> {
        let state = &mut self.state;
        if let Some(done) =
            state.dispatch_incognito(&intent, &self.keys, now, tz)
        {
            return done;
        }
        if matches!(
            intent,
            Intent::Focus { .. }
                | Intent::Send { .. }
                | Intent::Continue { .. }
                | Intent::SendFromOpening { .. }
        ) {
            state.arm_typing();
        }
        if let Intent::Send { text, .. }
        | Intent::SendFromOpening { text, .. }
        | Intent::Edit { text, .. } = &intent
        {
            AccountState::check_message(text)?;
        }
        let (bot, drawn) = match intent {
            Intent::Send { ref bot, .. } => (bot.as_ref(), None),
            Intent::SendFromOpening { ref opening, .. } =>
                (None, Some(opening)),
            _ => (None, None),
        };
        // A rewind's text and files for its composer, unless the rewind is
        // refused.
        let mut composer = None;
        // A new bot's `set_bot`, which follows the `new_chat` of its chat.
        let mut set_bot = None;
        // An `always_allow`'s `tool_allow`, which comes before its `approve`.
        let mut tool_allow = None;
        let mut suppress_warning = false;
        let (home, chat, request) = match intent {
            Intent::OpenChat { chat } => {
                let chat = chat.as_deref().map(|chat| state.listed_chat(chat));
                return Ok(state.open_chat(chat.transpose()?, now));
            }
            Intent::Search { query } =>
                return Ok(state.search(query).into_iter().collect()),
            Intent::Send {
                chat: None,
                text,
                model,
                effort,
                names_effort,
                attachments,
                ..
            }
            | Intent::SendFromOpening {
                text,
                model,
                effort,
                names_effort,
                attachments,
                ..
            } => {
                let home = state.new_chat_home().ok_or_else(|| {
                    ErrorView::new(
                        ErrorKind::Other,
                        "There is no home to chat with",
                    )
                })?;
                if drawn.is_some_and(|drawn| drawn.home != home.to_string()) {
                    return Err(ErrorView::new(
                        ErrorKind::Other,
                        "The home for new chats changed. Check where to send your message.",
                    ));
                }
                let opening =
                    drawn.and_then(|drawn| state.matching_opening(home, drawn));
                if let Some(bot) = bot {
                    let name = Some(AccountState::bot_name(&bot.name)?);
                    let ghost = Some(bot.ghost.into());
                    let pin = None;
                    set_bot = Some(Request::SetBot { name, ghost, pin });
                }
                let attachments = state.blob_refs(None, attachments)?;
                let chat = ChatId::from_rng(&mut SysRng::new());
                let request = Request::NewChat {
                    chat,
                    text,
                    attachments,
                    model: model.map(ModelId),
                    effort: effort.map(Effort),
                    names_effort,
                    tz: tz.map(str::to_owned),
                    opening,
                };
                (home, None, request)
            }
            Intent::Send {
                chat: Some(chat),
                text,
                attachments,
                ..
            } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let attachments = state.blob_refs(Some(chat), attachments)?;
                let tz = tz.map(str::to_owned);
                // Names the held stop's request, for a home that missed the
                // stop.
                let after_stop = state.held_stop(&chat);
                let request = Request::Send {
                    text,
                    attachments,
                    tz,
                    after_stop,
                    continues: false,
                };
                (home, Some(chat), request)
            }
            // A send but for its text, which is the core's, and its mark.
            Intent::Continue { chat } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                // A press may come after the chat went on, before the UI
                // shows it. What it sends wouldn't show, so it sends nothing.
                if !state.ends_cut(chat) {
                    return Ok(Vec::new());
                }
                let request = Request::Send {
                    text: CONTINUE.to_owned(),
                    attachments: Vec::new(),
                    tz: tz.map(str::to_owned),
                    after_stop: state.held_stop(&chat),
                    continues: true,
                };
                (home, Some(chat), request)
            }
            // Held until the request it names ends, as a cloud home that
            // isn't up wakes. While the outbox has that request, a stop of
            // the turn the log has goes too, unheld. One of a chat with no
            // turn request unanswered goes only if the session is open.
            Intent::Stop { chat } => {
                let chat = state.known_chat(&chat)?;
                let home = state.chat_home(&chat).expect("Known");
                let mut effects = Vec::new();
                if state.hold_stop(chat) {
                    effects.push(Effect::Stop { home, chat });
                    let logged = match state.stop_due(&chat) {
                        Some(_) => None,
                        None => state.newest_turn(chat, true),
                    };
                    if let Some(turn) = logged {
                        let message = ToHome::Stop {
                            chat,
                            turn: Some(turn),
                        };
                        effects.push(Effect::Session { home, message });
                    }
                } else {
                    let message = ToHome::Stop { chat, turn: None };
                    effects.push(Effect::Session { home, message });
                }
                effects.push(Effect::Ready { home, make: false });
                return Ok(effects);
            }
            Intent::Rewind { chat, node } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let node = state.user_node(&node)?;
                let Payload::User {
                    text, attachments, ..
                } = &node.payload
                else {
                    unreachable!("A user node");
                };
                composer = Some(Update::Composer {
                    chat: chat.to_string(),
                    text: text.clone(),
                    attachments: attachments
                        .iter()
                        .map(AttachmentView::of)
                        .collect(),
                });
                let head = node.parent;
                (home, Some(chat), Request::SetHead { head })
            }
            Intent::Edit { chat, node, text } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let node = state.user_node(&node)?;
                let Payload::User { attachments, .. } = &node.payload else {
                    unreachable!("A user node");
                };
                let request = Request::Edit {
                    node: node.id,
                    text,
                    attachments: attachments.clone(),
                    tz: tz.map(str::to_owned),
                };
                (home, Some(chat), request)
            }
            Intent::Regenerate { chat, node } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let mut node = state.node(&node)?;
                while !matches!(node.payload, Payload::User { .. }) {
                    let parent = node.parent.and_then(|p| state.model.node(&p));
                    node = &parent
                        .ok_or_else(|| {
                            let error = "That message doesn't exist";
                            ErrorView::new(ErrorKind::Other, error)
                        })?
                        .node;
                }
                let node = node.id;
                (home, Some(chat), Request::Regenerate { node })
            }
            Intent::ShowBranch { chat, node } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let node = state.node(&node)?.id;
                let head = Some(state.newest_leaf(chat, node));
                (home, Some(chat), Request::SetHead { head })
            }
            Intent::Fork { chat, node } => {
                let from_chat = state.known_chat(&chat)?;
                let head = node.map(|node| state.node(&node).map(|n| n.id));
                let head = head.transpose()?;
                let home = state.chat_home(&from_chat).expect("Known");
                let chat = ChatId::from_rng(&mut SysRng::new());
                let request = Request::Fork {
                    chat,
                    from_chat,
                    head,
                };
                (home, None, request)
            }
            Intent::Rename { chat, title } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                (home, Some(chat), Request::Rename { title })
            }
            Intent::SetModel { chat, model } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let model = ModelId(model);
                (home, Some(chat), Request::SetModel { model })
            }
            Intent::SelectModel { chat, model, seen } => {
                let chat = state.held_chat(&chat)?;
                let (id, home) = (chat.id, chat.home);
                let request =
                    state.select_model(id, home, ModelId(model), &seen)?;
                (home, Some(id), request)
            }
            Intent::ChooseModel {
                chat,
                model,
                seen,
                warning,
            } => {
                let chat = state.held_chat(&chat)?;
                let (request, suppress) =
                    state.choose_model(chat, ModelId(model), &seen, warning)?;
                suppress_warning = suppress;
                (chat.home, Some(chat.id), request)
            }
            Intent::ShareFile { home, path } => {
                let home = state.known_home(&home)?;
                return Ok(vec![state.share_file(home, path)?]);
            }
            Intent::ReviewSnapshot { chat, through } => {
                state.review_snapshot(
                    &chat,
                    &through,
                    self.number,
                    self.email.as_deref(),
                )?;
                return Ok(Vec::new());
            }
            Intent::SelectSnapshotMessage {
                review,
                message,
                included,
            } => {
                state.select_snapshot_message(&review, &message, included);
                return Ok(Vec::new());
            }
            Intent::ShareSnapshot { review } =>
                return Ok(state.share_snapshot(&review).into_iter().collect()),
            Intent::CloseSnapshot { review } => {
                state.close_snapshot(&review);
                return Ok(Vec::new());
            }
            Intent::StopShare { id, revision } => {
                let (home, request) = state.stop_share(&id, revision)?;
                (home, None, request)
            }
            Intent::SetEffort { chat, effort } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let effort = effort.map(Effort);
                (home, Some(chat), Request::SetEffort { effort })
            }
            Intent::SetBot {
                chat,
                name,
                color,
                shape,
                pin,
            } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let name = name.as_deref().map(AccountState::bot_name);
                let name = name.transpose()?;
                let ghost = Some(state.asked_ghost(chat, color, shape));
                (home, Some(chat), Request::SetBot { name, ghost, pin })
            }
            Intent::EndBot { chat } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let request = Request::SetBot {
                    name: None,
                    ghost: None,
                    pin: None,
                };
                (home, Some(chat), request)
            }
            Intent::Delete { chat } => {
                let chat = state.known_chat(&chat)?;
                if state.open == Some(chat) {
                    state.close_chat_page(chat);
                    state.close_chat_snapshot(chat);
                    state.open = None;
                }
                let record =
                    state.write(now, Body::Delete { chat }, &self.keys)?;
                return Ok(vec![Effect::Append(vec![record])]);
            }
            Intent::OrderBots { bots } => {
                let bots = bots
                    .iter()
                    .filter_map(|bot| state.known_chat(bot).ok())
                    .collect::<Vec<_>>();
                let body = Body::BotOrder { bots };
                let record = state.write(now, body, &self.keys)?;
                return Ok(vec![Effect::Append(vec![record])]);
            }
            Intent::Approve { chat, call, allow } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let node = state.node(&call)?;
                let request = Request::Approve {
                    call: node.id,
                    allow,
                    sig: self.keys.sign_approval(node, allow)?,
                };
                (home, Some(chat), request)
            }
            Intent::AlwaysAllow { chat, call } => {
                let (chat, home) = state.known_chat_home(&chat)?;
                let node = state.node(&call)?;
                tool_allow = Some(state.always_allowing(home, chat, node)?);
                let request = Request::Approve {
                    call: node.id,
                    allow: true,
                    sig: None,
                };
                (home, Some(chat), request)
            }
            Intent::Focus { chat } => {
                let composer = state.composer_home(chat.as_deref())?;
                let Some((home, chat)) = composer else {
                    return Ok(Vec::new());
                };
                let message = ToHome::Focus { chat };
                let session = Effect::Session { home, message };
                let ready = Effect::Ready { home, make: true };
                return Ok(vec![session, ready]);
            }
            // A keystroke or a click shows the user at the composer, whose
            // home may have fallen asleep under its focus. So a home known
            // to be asleep wakes again, as for focus. Any other is left as
            // it is, otherwise one whose wake failed, or whose state is
            // unknown, would be woken at each keystroke.
            Intent::Typing { chat } => {
                let composer = state.composer_home(chat.as_deref())?;
                let Some((home, chat)) = composer else {
                    return Ok(Vec::new());
                };
                let wake = state
                    .rewake(home)
                    .then_some(Effect::Ready { home, make: true });
                // A new chat has nothing to warm yet.
                let typing =
                    chat.and_then(|chat| state.take_typing(home, chat));
                let typing =
                    typing.map(|message| Effect::Session { home, message });
                return Ok(wake.into_iter().chain(typing).collect());
            }
            Intent::Tap { chat } => {
                let composer = state.composer_home(chat.as_deref())?;
                let home = composer.map(|(home, _)| home);
                let wake = home.filter(|&home| state.rewake(home));
                let wake = wake.map(|home| Effect::Ready { home, make: true });
                return Ok(wake.into_iter().collect());
            }
            Intent::SelectHome { home } => {
                state.selected = Some(state.known_home(&home)?);
                return Ok(Vec::new());
            }
            Intent::OpenCredits | Intent::RefreshCredits => {
                let read = state.read_credits();
                return Ok(vec![Effect::Credits { read, before: None }]);
            }
            Intent::MoreCredits => {
                let more = state.read_more_credits().into_iter();
                let more = more.map(|(read, before)| Effect::Credits {
                    read,
                    before: Some(before),
                });
                return Ok(more.collect());
            }
            Intent::PayPlan { by } => {
                let refusal = state.pay_plan_refusal(by);
                let (method, wallet) = by.wire();
                let plan = PlanCheckoutRequest { method, wallet };
                return Ok(state.start_purchase(Purchase::Plan(plan), refusal));
            }
            Intent::BuyCredits { cents, by } => {
                let refusal = state.buy_credits_refusal(cents, by);
                let (method, wallet) = by.wire();
                let top_up = TopUpRequest {
                    cents,
                    method,
                    idempotency_key: (method == api::PayMethod::Wallet)
                        .then(helpers::idempotency_key),
                    wallet,
                };
                let purchase = Purchase::TopUp(top_up);
                return Ok(state.start_purchase(purchase, refusal));
            }
            Intent::SetPlanMethod { by } => {
                let refusal = state.plan_method_refusal(by);
                let card_saved = state
                    .credits
                    .as_ref()
                    .is_some_and(|credits| credits.methods.card.is_some());
                // A card none is saved for is saved by a payment.
                if by == PayWith::Card && !card_saved {
                    let card = SaveCardRequest { for_plan: true };
                    let purchase = Purchase::Card(card);
                    return Ok(state.start_purchase(purchase, refusal));
                }
                if let Some(error) = refusal {
                    return Err(error);
                }
                let (method, wallet) = by.wire();
                let request = PlanMethodRequest { method, wallet };
                let change = CreditsChange::PlanMethod;
                let effect = Effect::SetPlanMethod(request);
                return Ok(state.start_change(change, effect));
            }
            Intent::RetryPlan => {
                let refusal = state.retry_plan_refusal();
                let pick = state
                    .credits
                    .as_ref()
                    .and_then(|credits| credits.methods.plan)
                    .unwrap_or(MethodPick {
                        method: api::PayMethod::Card,
                        wallet: None,
                    });
                let purchase = Purchase::Retry(pick);
                return Ok(state.start_purchase(purchase, refusal));
            }
            Intent::AddCard => {
                let refusal = state.add_card_refusal();
                let card = SaveCardRequest { for_plan: false };
                let purchase = Purchase::Card(card);
                return Ok(state.start_purchase(purchase, refusal));
            }
            Intent::OpenPortal => {
                if state.portal == Some(PortalView::Starting) {
                    return Ok(Vec::new());
                }
                state.portal = Some(PortalView::Starting);
                return Ok(vec![Effect::Portal]);
            }
            Intent::SetRenewal { renews } => {
                let change = CreditsChange::Renewal { renews };
                let effect = Effect::SetRenewal { renews };
                return Ok(state.start_change(change, effect));
            }
            Intent::CheckPayment => return Ok(state.check_payment()),
            Intent::DismissPayment => return Ok(state.dismiss_payment()),
            Intent::ConnectWallet { how, replaces } =>
                return Ok(match how {
                    ConnectHow::Lexe => state.connect(None, replaces),
                    ConnectHow::Nwc { wallet } =>
                        state.connect(Some(wallet), replaces),
                    ConnectHow::Pasted { uri, wallet } =>
                        state.paste_wallet(uri, wallet, replaces),
                }),
            Intent::WalletReturned { query } =>
                return Ok(state.wallet_returned(&query)),
            Intent::DismissConnect => {
                state.connecting = None;
                return Ok(Vec::new());
            }
            Intent::RemoveWallet { id } => {
                let change = CreditsChange::RemoveWallet { id };
                let effect = Effect::RemoveWallet { id };
                return Ok(state.start_change(change, effect));
            }
            Intent::OpenAttach { link } => return Ok(state.open_attach(&link)),
            Intent::ApproveAttach => return state.approve_attach(),
            Intent::CancelAttach => {
                state.attaching = None;
                return Ok(Vec::new());
            }
            Intent::DeleteHome { home, name } => {
                let (home, retire) = state.delete_home(&home, &name)?;
                let mut effects = Vec::new();
                if let Some(retire) = retire {
                    let record = state.write(now, retire, &self.keys)?;
                    effects.push(Effect::Append(vec![record]));
                }
                effects.push(Effect::DeleteHome(home));
                return Ok(effects);
            }
            Intent::Wake { home } => {
                let home = state.known_home(&home)?;
                let kind = state.home(&home).map(|home| *home.home_kind);
                if kind != Some(LogHomeKind::Cloud) {
                    let error = "Only Cloud can wake";
                    return Err(ErrorView::new(ErrorKind::Other, error));
                }
                state.list_on_wake(home);
                return Ok(vec![Effect::Wake(home)]);
            }
            Intent::Pair { home, code } => {
                let home = state.known_home(&home)?;
                return Ok(vec![Effect::Pair { home, code }]);
            }
            // Its session sends it now if open, else once it opens.
            Intent::StartOver { home } => {
                let home = state.known_home(&home)?;
                state.starting_over.insert(home, now);
                let message = ToHome::StartOver;
                let session = Effect::Session { home, message };
                return Ok(vec![session, Effect::Ready { home, make: false }]);
            }
            // Only an open session shows an update, so it is sent now or
            // never.
            Intent::UpdateLexebot { home } => {
                let home = state.known_home(&home)?;
                let Some(update) = state.updates.get_mut(&home) else {
                    let error = "No update is ready";
                    return Err(ErrorView::new(ErrorKind::Other, error));
                };
                if update.restarting {
                    return Ok(Vec::new());
                }
                update.restarting = true;
                let message = ToHome::Update;
                return Ok(vec![Effect::Session { home, message }]);
            }
            Intent::SetSettings {
                model,
                model_fixed,
                mode,
                send,
                memory,
            } => {
                let mode = match mode {
                    ApprovalMode::Ask => Mode::Ask,
                    ApprovalMode::Auto => Mode::Auto,
                };
                let send = match send {
                    SendMode::Ask => LogSendMode::Ask,
                    SendMode::Auto => LogSendMode::Auto,
                };
                let model = model.map(ModelId);
                let changes =
                    state.page_changes(model, model_fixed, mode, send, memory);
                return Ok(state.change_settings(changes));
            }
            Intent::SetNewChatEffort { effort } => {
                let picked = SettingChange::PickedEffort(effort.map(Effort));
                return Ok(state.change_settings(vec![picked]));
            }
            Intent::FixNewChatEffort { effort } => {
                let changes = vec![
                    SettingChange::Effort(effort.map(Effort)),
                    SettingChange::EffortFixed(true),
                ];
                return Ok(state.change_settings(changes));
            }
            Intent::UnfixNewChatEffort => {
                let unfixed = vec![SettingChange::EffortFixed(false)];
                return Ok(state.change_settings(unfixed));
            }
            // A device writes it itself, so that it holds at once, with
            // the home asleep and nothing woken. A machine home uses only a
            // paired device's. It is a memory of the empty text, which
            // replaces every note.
            Intent::ClearMemory { home } => {
                let home = state.known_home(&home)?;
                state.refuse_unpaired(&home)?;
                let memory = state.cleared_memory(home);
                let record =
                    state.write(now, Body::Memory(memory), &self.keys)?;
                return Ok(vec![Effect::Append(vec![record])]);
            }
            // One note of a memory, written as a clearing is.
            Intent::AddMemoryEntry { home, text } => {
                let home = state.known_home(&home)?;
                state.refuse_unpaired(&home)?;
                let ops = state.new_note(&home, &text)?;
                return state.write_notes(now, home, ops, &self.keys);
            }
            Intent::ChangeMemoryEntry { home, id, text } => {
                let home = state.known_home(&home)?;
                state.refuse_unpaired(&home)?;
                let ops = state.changed_note(&home, &id, &text)?;
                return state.write_notes(now, home, ops, &self.keys);
            }
            Intent::RemoveMemoryEntry { home, id } => {
                let home = state.known_home(&home)?;
                state.refuse_unpaired(&home)?;
                let ops = state.removed_note(&home, &id)?;
                return state.write_notes(now, home, ops, &self.keys);
            }
            // As a memory, written here, so that it holds at once.
            Intent::SetAbout { field } => {
                let about = state.new_about(field)?;
                let record =
                    state.write(now, Body::About(about), &self.keys)?;
                return Ok(vec![Effect::Append(vec![record])]);
            }
            Intent::SaveRoutine {
                id,
                home,
                schedule,
                prompt,
                name,
                posts,
                enabled,
                auto,
            } => {
                let home = state.known_home(&home)?;
                let old = id.map(|id| state.routine(&id)).transpose()?;
                if old.as_ref().is_some_and(|old| old.home != home) {
                    let error = "A routine can't move to another home";
                    return Err(ErrorView::new(ErrorKind::Other, error));
                }
                let schedule = match schedule {
                    ScheduleView::At { at } => Schedule::At { at },
                    ScheduleView::Cron { expr, tz } =>
                        Schedule::Cron { expr, tz },
                    ScheduleView::Unknown => {
                        let error = "Choose when the routine runs";
                        return Err(ErrorView::new(ErrorKind::Other, error));
                    }
                };
                let label = |name: Option<String>| {
                    text::label(&name?, Routine::MAX_NAME_CHARS)
                };
                let (chat, own_chat) = match (posts, &old) {
                    (None, None) => {
                        let error = "Choose where the routine posts";
                        return Err(ErrorView::new(ErrorKind::Other, error));
                    }
                    (None, Some(old)) => state.kept_chat(old),
                    (Some(RoutineChatView::Fresh), _) => (None, None),
                    (Some(RoutineChatView::Chat { id }), _) =>
                        (Some(state.known_chat(&id)?), None),
                    (Some(RoutineChatView::Own { name }), old) => {
                        let old = old.as_ref().and_then(|r| r.own_chat.clone());
                        let own = OwnChat {
                            name: label(name),
                            ..*old.unwrap_or_default()
                        };
                        (None, Some(Box::new(own)))
                    }
                };
                let name = label(name);
                let routine = match old {
                    // An edit writes back what the user didn't change as it
                    // was read: a schedule left as shown, and fields this
                    // version doesn't know.
                    Some(old) => Routine {
                        schedule: match *old.schedule == schedule {
                            true => old.schedule.clone(),
                            false => schedule.into(),
                        },
                        prompt,
                        name,
                        chat,
                        own_chat,
                        enabled,
                        auto,
                        deleted: false,
                        ..old
                    },
                    None => Routine {
                        id: RoutineId::from_rng(&mut SysRng::new()),
                        home,
                        schedule: schedule.into(),
                        prompt,
                        name,
                        chat,
                        own_chat,
                        enabled,
                        auto,
                        deleted: false,
                        rest: Map::new(),
                    },
                };
                (home, None, Request::Routine(routine))
            }
            Intent::DeleteRoutine { id } => {
                let routine = Routine {
                    deleted: true,
                    ..state.routine(&id)?
                };
                (routine.home, None, Request::Routine(routine))
            }
            Intent::RunRoutine { id } => {
                let routine = state.routine(&id)?;
                let request = Request::RunRoutine {
                    routine: routine.id,
                };
                (routine.home, None, request)
            }
            Intent::Connect {
                home,
                provider,
                grants,
                opening,
                first_chat_model,
                first_chat_effort,
                first_chat_names_effort,
            } => {
                let home = state.known_home(&home)?;
                state.refuse_halted(&home)?;
                let first = opening
                    .filter(|drawn| {
                        state.new_chat_home() == Some(home)
                            && state.matching_opening(home, drawn).is_some()
                    })
                    .map(|opening| FirstChat {
                        opening,
                        model: first_chat_model,
                        effort: first_chat_effort,
                        names_effort: first_chat_names_effort,
                    });
                return state.connect_home(home, provider, grants, first);
            }
            Intent::DismissConnection { home } => {
                let home = state.known_home(&home)?;
                return Ok(state.dismiss_home_flow(home));
            }
            Intent::ListFiles { home, path } => {
                let home = state.known_home(&home)?;
                state.list_files(home, path, now);
                return Ok(Vec::new());
            }
            Intent::ReadFile { home, path } => {
                let home = state.known_home(&home)?;
                state.read_file(home, path, now);
                return Ok(Vec::new());
            }
            Intent::SaveFile {
                home,
                path,
                text,
                base,
            } => {
                let home = state.known_home(&home)?;
                state.save_file(home, &path, text, &base)?;
                return Ok(Vec::new());
            }
            Intent::OpenPage { home, path } => {
                state.open_page(state.known_home(&home)?, path, now);
                return Ok(Vec::new());
            }
            Intent::RefreshPage { home, path } => {
                state.refresh_page(state.known_home(&home)?, &path);
                return Ok(Vec::new());
            }
            Intent::CloseFile { home } => {
                state.close_file(state.known_home(&home)?);
                return Ok(Vec::new());
            }
            Intent::ListTrash { home } => {
                state.list_trash(state.known_home(&home)?);
                return Ok(Vec::new());
            }
            Intent::PutSecret {
                home,
                name,
                value,
                uses,
                sites,
            } => {
                let home = state.known_home(&home)?;
                return state.put_secret(home, name, value, uses, &sites);
            }
            Intent::SetSecretUses {
                home,
                name,
                uses,
                sites,
            } => {
                let home = state.known_home(&home)?;
                return state.set_secret_uses(home, name, uses, &sites);
            }
            Intent::DeleteSecret { home, name } => {
                let home = state.known_home(&home)?;
                return state.delete_secret(home, name);
            }
            Intent::DismissSecretChange { home } => {
                state.dismiss_secret_change(state.known_home(&home)?);
                return Ok(Vec::new());
            }
            Intent::ShowOpening { free } => {
                let home = state.new_chat_home();
                state.replay = home.map(|home| Replay { home, free });
                return Ok(Vec::new());
            }
            Intent::Disconnect { home, connection } => {
                let (home, connection) =
                    state.known_connection(&home, &connection)?;
                (home, None, Request::Disconnect { connection })
            }
            Intent::ConnectConnector {
                home,
                target,
                token,
            } => {
                let home = state.known_home(&home)?;
                state.refuse_halted(&home)?;
                return state.connect_connector(home, target, token);
            }
            Intent::RemoveConnector { home, connector } => {
                let home = state.known_home(&home)?;
                let connector = state.known_connector(home, &connector)?.id;
                (home, None, Request::RemoveConnector { connector })
            }
            // As a memory, written here, so that it holds at once.
            Intent::AskAgain {
                home,
                connector,
                tool,
            } => {
                let home = state.known_home(&home)?;
                let allow = state.asking_again(home, &connector, &tool)?;
                let record =
                    state.write(now, Body::ToolAllow(allow), &self.keys)?;
                return Ok(vec![Effect::Append(vec![record])]);
            }
            Intent::SetPrivacy { seen, change } => {
                let record =
                    state.set_privacy(now, &seen, change, &self.keys)?;
                return Ok(vec![Effect::Append(vec![record])]);
            }
            Intent::SignUp { .. }
            | Intent::DiscardSignUp
            | Intent::UseHere
            | Intent::ResetDevice
            | Intent::SignIn { .. }
            | Intent::Recover { .. }
            | Intent::RecoveryCodeSaved
            | Intent::Unlock { .. }
            | Intent::Lock
            | Intent::KeepUnlocked { .. }
            | Intent::SetFileCache { .. }
            | Intent::ConsentToModels
            | Intent::SignOut
            | Intent::ChangePassword { .. }
            | Intent::ReplaceRecoveryCode { .. }
            | Intent::CancelRecoveryCode
            | Intent::DeleteAccount { .. }
            | Intent::DismissAccountDeletion
            | Intent::EnterCode { .. }
            | Intent::ResendCode { .. }
            | Intent::ResumeCode { .. }
            | Intent::CancelCode
            | Intent::SetEmail { .. }
            | Intent::ConfirmEmail { .. }
            | Intent::ResendEmailCode
            | Intent::CancelEmailChange
            | Intent::RemoveEmail { .. }
            | Intent::SetTimeZone { .. }
            | Intent::Viewing { .. } => unreachable!("The session's intents"),
            Intent::StartIncognito
            | Intent::EndIncognito { .. }
            | Intent::SetIncognitoDraft { .. }
            | Intent::RemoveIncognitoImage { .. }
            | Intent::SendIncognito { .. } =>
                unreachable!("The incognito chats' intents"),
        };
        // A machine home takes no request from a device that isn't paired
        // with it.
        state.refuse_unpaired(&home)?;
        // A halted home runs nothing until it starts over, so it is asked
        // nothing but to disconnect and to remove a connector, which keep
        // the user's say over what it reaches.
        if !matches!(
            request,
            Request::Disconnect { .. }
                | Request::RemoveConnector { .. }
                | Request::StopShare { .. }
        ) {
            state.refuse_halted(&home)?;
        }
        if request.is_turn()
            && let Some(chat) = chat
        {
            state.check_model_choice(&chat)?;
        }
        once.extend(composer);
        // A request of the user's takes effect only once its home has
        // answered, so it wakes the home, and is the user's use, which makes
        // a computer.
        // A disconnect or a connector's removal, which only its home can do,
        // wakes it too, as does a routine on, for its home to leave its
        // alarm, but none makes a computer.
        let ready = match &request {
            Request::NewChat { .. }
            | Request::Send { .. }
            | Request::SetHead { .. }
            | Request::Edit { .. }
            | Request::Regenerate { .. }
            | Request::Fork { .. }
            | Request::Rename { .. }
            | Request::SetModel { .. }
            | Request::SetEffort { .. }
            | Request::SetBot { .. }
            | Request::Approve { .. }
            | Request::RunRoutine { .. } =>
                Some(Effect::Ready { home, make: true }),
            Request::Disconnect { .. }
            | Request::RemoveConnector { .. }
            | Request::StopShare { .. }
            | Request::SelectModel { .. } =>
                Some(Effect::Ready { home, make: false }),
            Request::Routine(routine)
                if routine.enabled && !routine.deleted =>
                Some(Effect::Ready { home, make: false }),
            Request::Routine(_) | Request::Unknown => None,
        };
        let creates = request.creates();
        let opened = matches!(
            request,
            Request::NewChat {
                opening: Some(_),
                ..
            }
        );
        state.made_here.extend(creates);
        let body = Body::Request {
            home,
            chat,
            request,
            run: None,
            trial: None,
        };
        let mut records = Vec::new();
        if let Some(allow) = tool_allow {
            let allow = Body::ToolAllow(allow);
            records.push(state.write(now, allow, &self.keys)?);
        }
        let record = state.write(now, body, &self.keys)?;
        if suppress_warning && let Some(chat) = chat {
            state.suppress_model_warnings.insert(chat, record.as_ref());
        }
        records.push(record);
        // A new chat sent from the opening ends the Debug page's replay.
        if opened && state.replay.is_some_and(|replay| replay.home == home) {
            state.replay = None;
        }
        if let Some(request) = set_bot {
            let body = Body::Request {
                home,
                chat: creates,
                request,
                run: None,
                trial: None,
            };
            records.push(state.write(now, body, &self.keys)?);
        }
        // A new chat or fork opens the chat it creates.
        let mut effects = creates
            .map_or_else(Vec::new, |chat| state.open_chat(Some(chat), now));
        effects.push(Effect::Append(records));
        effects.extend(ready);
        Ok(effects)
    }
}

impl AccountState {
    /// Starts payment `purchase`, unless one is under way, or shows it
    /// failed as `refusal` says, if the server would refuse it. A charge of
    /// a wallet for a top-up has the idempotency key that each of its asks
    /// carries, so that the server charges it once.
    fn start_purchase(
        &mut self,
        purchase: Purchase,
        refusal: Option<ErrorView>,
    ) -> Vec<Effect> {
        if self.paying.as_ref().is_some_and(Paying::under_way) {
            return Vec::new();
        }
        self.payments += 1;
        let n = self.payments;
        let (state, effects) = match refusal {
            Some(error) => (PaymentState::failed(error), Vec::new()),
            None => {
                let purchase = purchase.clone();
                (PaymentState::Starting, vec![Effect::Pay { n, purchase }])
            }
        };
        self.paying = Some(Paying {
            n,
            purchase,
            payment: None,
            state,
            read_since: false,
            asked: false,
        });
        effects
    }

    /// Shows `change`, and asks for it by `effect`, unless another is
    /// shown.
    fn start_change(
        &mut self,
        change: CreditsChange,
        effect: Effect,
    ) -> Vec<Effect> {
        if self.changing.is_some() {
            return Vec::new();
        }
        self.changing = Some(change);
        vec![effect]
    }

    /// Asks for an unconfirmed payment again, as it was asked, or else reads
    /// the payment shown or the account.
    fn check_payment(&mut self) -> Vec<Effect> {
        let unconfirmed = self.paying.as_mut().filter(|paying| {
            matches!(paying.state, PaymentState::Unconfirmed { .. })
        });
        let Some(paying) = unconfirmed else {
            return vec![Effect::CheckPayment];
        };
        paying.state = PaymentState::Starting;
        let purchase = paying.purchase.clone();
        vec![Effect::Pay {
            n: paying.n,
            purchase,
        }]
    }

    /// Forgets the payment and the portal's page shown. An unconfirmed
    /// payment stays until a read of the credit since it was asked shows
    /// what it bought; forgotten, a top-up's key goes too.
    fn dismiss_payment(&mut self) -> Vec<Effect> {
        self.portal = None;
        if let Some(paying) = &mut self.paying
            && let PaymentState::Unconfirmed { cant_check } = &mut paying.state
            && !paying.read_since
        {
            *cant_check = true;
            return Vec::new();
        }
        let paying = self.paying.take();
        match paying.as_ref().and_then(Paying::kept) {
            Some(top_up) => vec![Effect::ForgetTopUp(top_up.clone())],
            None => Vec::new(),
        }
    }

    /// Starts a flow that connects a wallet by NWC, picked as `nwc`, or
    /// else by LexeConnect, new or in the place of the one it `replaces`.
    fn connect(
        &mut self,
        nwc: Option<NwcWallet>,
        replaces: Option<i64>,
    ) -> Vec<Effect> {
        let by = match nwc {
            Some(wallet) => ConnectBy::Nwc {
                wallet: Some(wallet),
            },
            None => ConnectBy::Lexe,
        };
        let starting = ConnectState::Starting;
        let n = self.start_connect(by, replaces, None, starting);
        let nwc = nwc.map(helpers::nwc_wallet);
        vec![Effect::Connect { n, nwc, replaces }]
    }

    /// Connects the wallet whose connection string the user pasted, `uri`,
    /// from `wallet` if they said, new or in the place of the one it
    /// `replaces`.
    fn paste_wallet(
        &mut self,
        uri: Secret,
        wallet: Option<NwcWallet>,
        replaces: Option<i64>,
    ) -> Vec<Effect> {
        let by = ConnectBy::Pasted;
        let starting = ConnectState::Starting;
        let n = self.start_connect(by, replaces, None, starting);
        let wallet = wallet.map(helpers::nwc_wallet);
        vec![Effect::PasteWallet {
            n,
            uri,
            wallet,
            replaces,
        }]
    }

    /// Completes the flow that an NWC wallet's page returned to, with
    /// `query`, the page's query string: the flow shown, or else another,
    /// a new wallet's, which replaces it.
    fn wallet_returned(&mut self, query: &str) -> Vec<Effect> {
        let (flow_id, approval) = helpers::nwc_approval(query);
        let (by, replaces) = match &self.connecting {
            Some(c) if flow_id.is_some() && c.flow_id == flow_id =>
                (c.by.clone(), c.replaces),
            _ => (ConnectBy::Nwc { wallet: None }, None),
        };
        match (flow_id, approval) {
            (Some(flow_id), Some(approval)) => {
                let completing = ConnectState::Completing;
                let flow = Some(flow_id.clone());
                let n = self.start_connect(by, replaces, flow, completing);
                vec![Effect::CompleteConnect {
                    n,
                    flow_id,
                    approval,
                }]
            }
            (flow_id, _) => {
                let error = "The wallet didn't approve the connection. Try \
                             again.";
                let error = ErrorView::new(ErrorKind::Other, error);
                let failed = ConnectState::Failed { error };
                self.start_connect(by, replaces, flow_id, failed);
                Vec::new()
            }
        }
    }

    /// Opens `chat`, or none, and watches it, at `now`.
    pub(crate) fn open_chat(
        &mut self,
        chat: Option<ChatId>,
        now: u64,
    ) -> Vec<Effect> {
        if self.open == chat {
            return Vec::new();
        }
        if let Some(previous) = self.open {
            self.close_chat_page(previous);
            self.close_chat_snapshot(previous);
        }
        self.open = chat;
        let Some((chat, home)) =
            chat.and_then(|chat| Some((chat, self.chat_home(&chat)?)))
        else {
            return Vec::new();
        };
        // The home's first delta per item will carry all of it.
        self.forget_live(chat);
        let message = ToHome::Watch { chat: Some(chat) };
        let watch = Effect::Session { home, message };
        let counted = self.watched(chat, now);
        [watch].into_iter().chain(counted).collect()
    }
}

impl Views {
    fn settings_overview(&self) -> Option<SettingsOverview> {
        let Some(SessionView::Ready { account }) = &self.session else {
            return None;
        };
        Some(SettingsOverview::new(
            account,
            self.settings.as_ref()?,
            &self.homes,
            self.credits.as_ref(),
            &self.models,
            &self.routines,
            self.bots.is_some(),
        ))
    }

    /// The updates from these views to `next`, which they become.
    fn diff(&mut self, next: Self) -> Vec<Update> {
        let mut updates = Vec::new();
        if self.session != next.session
            && let Some(session) = next.session.clone()
        {
            updates.push(Update::Session { session });
        }
        if self.chats != next.chats {
            updates.push(Update::Chats {
                chats: next.chats.clone(),
            });
        }
        let id = |chat: &Option<ChatView>| chat.as_ref().map(|c| c.id.clone());
        let switched = id(&self.chat) != id(&next.chat);
        if self.chat != next.chat {
            updates.push(Update::Chat {
                chat: next.chat.clone(),
            });
        }
        if let Some(chat) = &next.chat {
            let previous = (!switched).then_some(self.blocks.as_slice());
            let blocks = Self::blocks_update(&chat.id, previous, &next.blocks);
            updates.extend(blocks);
        }
        if self.homes != next.homes {
            updates.push(Update::Homes {
                homes: next.homes.clone(),
            });
        }
        if self.credits != next.credits {
            updates.push(Update::Credits {
                credits: next.credits.clone(),
            });
        }
        if self.credit_history != next.credit_history {
            updates.push(Update::CreditHistory {
                history: next.credit_history.clone(),
            });
        }
        if self.models != next.models {
            updates.push(Update::Models {
                models: next.models.clone(),
            });
        }
        if self.settings != next.settings {
            updates.push(Update::Settings {
                settings: next.settings.clone(),
            });
        }
        if self.routines != next.routines {
            updates.push(Update::Routines {
                routines: next.routines.clone(),
            });
        }
        if self.bots != next.bots {
            updates.push(Update::Bots {
                bots: next.bots.clone(),
            });
        }
        if self.search != next.search {
            updates.push(Update::Search {
                search: next.search.clone(),
            });
        }
        *self = next;
        updates
    }

    /// An update of each view.
    fn snapshot(&self) -> Vec<Update> {
        let mut updates = Vec::new();
        if let Some(session) = self.session.clone() {
            updates.push(Update::Session { session });
        }
        updates.push(Update::Chats {
            chats: self.chats.clone(),
        });
        updates.push(Update::Chat {
            chat: self.chat.clone(),
        });
        if let Some(chat) = &self.chat {
            updates.extend(Self::blocks_update(&chat.id, None, &self.blocks));
        }
        updates.push(Update::Homes {
            homes: self.homes.clone(),
        });
        updates.push(Update::Credits {
            credits: self.credits.clone(),
        });
        updates.push(Update::CreditHistory {
            history: self.credit_history.clone(),
        });
        updates.push(Update::Models {
            models: self.models.clone(),
        });
        updates.push(Update::Settings {
            settings: self.settings.clone(),
        });
        updates.push(Update::Routines {
            routines: self.routines.clone(),
        });
        updates.push(Update::Bots {
            bots: self.bots.clone(),
        });
        updates.push(Update::Search {
            search: self.search.clone(),
        });
        updates
    }

    /// The update from `previous`, the blocks last sent of the same chat, to
    /// `blocks`, if any changed.
    fn blocks_update(
        chat: &str,
        previous: Option<&[Block]>,
        blocks: &[Block],
    ) -> Option<Update> {
        let keys = |blocks: &[Block]| {
            blocks
                .iter()
                .map(|block| block.key.clone())
                .collect::<Vec<_>>()
        };
        let Some(previous) = previous else {
            return Some(Update::Blocks {
                chat: chat.to_owned(),
                keys: Some(keys(blocks)),
                blocks: blocks.to_vec(),
            });
        };
        let by_key = previous
            .iter()
            .map(|block| (block.key.as_str(), block))
            .collect::<HashMap<_, _>>();
        let changed = blocks
            .iter()
            .filter(|block| by_key.get(block.key.as_str()) != Some(block))
            .cloned()
            .collect::<Vec<_>>();
        let same_keys = previous.len() == blocks.len()
            && previous.iter().zip(blocks).all(|(a, b)| a.key == b.key);
        if changed.is_empty() && same_keys {
            return None;
        }
        Some(Update::Blocks {
            chat: chat.to_owned(),
            keys: (!same_keys).then(|| keys(blocks)),
            blocks: changed,
        })
    }
}

mod helpers {
    use super::*;

    /// A new idempotency key: 16 random bytes, in hex.
    pub(super) fn idempotency_key() -> String {
        lexe_hex::hex::encode(&SysRng::new().gen_bytes::<16>())
    }

    /// `wallet`, as the server names it.
    pub(super) fn nwc_wallet(wallet: NwcWallet) -> api::NwcWallet {
        match wallet {
            NwcWallet::Alby => api::NwcWallet::Alby,
            NwcWallet::AlbyGo => api::NwcWallet::AlbyGo,
            NwcWallet::Coinos => api::NwcWallet::Coinos,
            NwcWallet::Other => api::NwcWallet::Other,
            NwcWallet::Primal => api::NwcWallet::Primal,
            NwcWallet::Zeus => api::NwcWallet::Zeus,
        }
    }

    /// The flow that an NWC wallet's page returned to, from `query`, its
    /// URL's query string, and the approval with it, if there is one.
    /// NWC-08 names its parts `wallet_pubkey` and `relay_url`, and Alby
    /// `pubkey` and `relay`.
    pub(super) fn nwc_approval(
        query: &str,
    ) -> (Option<String>, Option<NwcCompleteRequest>) {
        let params = query
            .trim_start_matches('?')
            .split('&')
            .filter_map(|param| param.split_once('='))
            .map(|(name, value)| (decoded(name), decoded(value)))
            .collect::<HashMap<_, _>>();
        let param = |names: &[&str]| {
            let found = names.iter().find_map(|name| params.get(*name));
            found.filter(|value| !value.is_empty()).cloned()
        };
        let approval = param(&["wallet_pubkey", "pubkey"])
            .zip(param(&["relay_url", "relay"]))
            .map(|(wallet_pubkey, relay_url)| NwcCompleteRequest {
                relay_url,
                state: param(&["state"]),
                wallet_pubkey,
            });
        (param(&["flow"]), approval)
    }

    /// A URL query's `part`, percent-decoded, with `+` for a space.
    fn decoded(part: &str) -> String {
        let bytes = part.as_bytes();
        let mut decoded = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            // `%` and two hex digits is one byte; anything else is itself.
            let hex = bytes.get(i + 1..i + 3).filter(|_| bytes[i] == b'%');
            match hex.filter(|hex| hex.iter().all(u8::is_ascii_hexdigit)) {
                Some(hex) => {
                    let hex = std::str::from_utf8(hex).expect("ASCII");
                    decoded.push(u8::from_str_radix(hex, 16).expect("Hex"));
                    i += 3;
                }
                None => {
                    decoded.push(match bytes[i] {
                        b'+' => b' ',
                        byte => byte,
                    });
                    i += 1;
                }
            }
        }
        String::from_utf8_lossy(&decoded).into_owned()
    }
}

#[cfg(test)]
mod test {
    use std::slice;

    use lexe_bot_core::{
        api::ModelPrice,
        ids::{ConnectionId, NodeId},
        log::{Gate, Outcome, Part, RecordRef, Usage, model::Model},
        session::{ConnectOutcome, DeltaField, Run, RunState, ToClient},
    };
    use lexe_byte_array::ByteArray;
    use lexe_crypto::rng::{FastRng, RngExt};

    use super::*;
    use crate::{
        account::LiveItem,
        blocks::test::{
            Log, asks, chat, device, home, id, keys, other_device, started,
        },
        connectors,
        keys::Device,
        markdown::{self, MarkdownStream, MdBlock},
        view::{
            BlockContent, ConnectionProvider, GhostColor, GhostShape,
            GhostView, Grant, HomeState, NewBotView, PairingState, RunView,
            ToolStatus,
        },
    };

    /// What a delta may carry.
    const TEXTS: [&str; 11] = [
        "",
        "word ",
        "two words ",
        "line\n",
        "\n\n",
        "- item\n",
        "```\ncode\n",
        "**bold**",
        "**open",
        "語",
        "😀\n",
    ];

    /// An item the home streams: the fields of its deltas follow its kind.
    #[derive(Clone, Copy)]
    enum Streamed {
        Reply(NodeId),
        Call {
            node: NodeId,
            /// Whether its name was streamed.
            named: bool,
        },
        /// The output of call `call`, for its result `node`.
        Output {
            node: NodeId,
            call: NodeId,
        },
    }

    impl Streamed {
        fn node(self) -> NodeId {
            match self {
                Self::Reply(node)
                | Self::Call { node, .. }
                | Self::Output { node, .. } => node,
            }
        }
    }

    /// The account signed in on this device, its state `state`.
    fn account(state: AccountState) -> Account {
        Account {
            number: AccountNumber::new(1_234_567_894).expect("10 digits"),
            email: None,
            email_refused: false,
            changing_password: false,
            deletion: None,
            email_change: None,
            no_recovery_code: false,
            recovery_change: None,
            keys: Arc::new(keys()),
            epoch: 0,
            state,
        }
    }

    /// A new chat sent from the opening carries the opening as drawn, for
    /// its home to quote to the agent. The next, sent while the first is
    /// unanswered, starts from the plain page, and carries none.
    #[test]
    fn a_first_chat_carries_its_opening() {
        let mut account = account(Log::new().state);
        let view = account.state.new_chat_view(home());
        let drawn = view.opening_text();
        assert!(drawn.is_some());
        let mut send = |text: &str| {
            let intent = Intent::SendFromOpening {
                opening: view.drawn(home().to_string()),
                text: text.to_owned(),
                model: Some("B".to_owned()),
                effort: None,
                names_effort: false,
                attachments: Vec::new(),
            };
            let effects = account.dispatch(intent, 0, None, &mut Vec::new());
            let records =
                effects
                    .unwrap()
                    .into_iter()
                    .find_map(|effect| match effect {
                        Effect::Append(records) => Some(records),
                        _ => None,
                    });
            match &records.expect("A record")[0].body {
                Body::Request {
                    request: Request::NewChat { opening, model, .. },
                    ..
                } => {
                    assert_eq!(model.as_ref().unwrap().0, "B");
                    opening.clone()
                }
                body => panic!("A new chat: {body:?}"),
            }
        };
        assert_eq!(send("Help me plan a trip"), drawn);
        assert_eq!(send("And another"), None);
    }

    /// The request that `intent` writes on an account with a chat, and
    /// whether it wakes the home as the user's use, which makes a computer.
    fn asked(intent: Intent) -> (Request, bool) {
        asked_on(started().state, intent)
    }

    /// As [`asked`], on the account as `state` has it.
    fn asked_on(state: AccountState, intent: Intent) -> (Request, bool) {
        let mut account = account(state);
        let effects = account.dispatch(intent, 0, None, &mut Vec::new());
        let effects = effects.unwrap();
        let wakes = effects
            .iter()
            .any(|effect| matches!(effect, Effect::Ready { make: true, .. }));
        let request = effects.into_iter().find_map(|effect| match effect {
            Effect::Append(records) => {
                let record = records.into_iter().next().expect("A record");
                match record.body {
                    Body::Request { request, .. } => Some(request),
                    body => panic!("A request: {body:?}"),
                }
            }
            _ => None,
        });
        (request.expect("An append"), wakes)
    }

    /// A message to no chat names its effort in its `new_chat`, from the
    /// opening too, and one to a chat ignores it.
    #[test]
    fn a_new_chat_names_its_effort() {
        let send = |chat: Option<ChatId>| Intent::Send {
            chat: chat.map(|chat| chat.to_string()),
            text: "Hi".to_owned(),
            model: None,
            effort: Some("high".to_owned()),
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        };
        let view = Log::new().state.new_chat_view(home());
        let opening = Intent::SendFromOpening {
            opening: view.drawn(home().to_string()),
            text: "Hi".to_owned(),
            model: None,
            effort: Some("high".to_owned()),
            names_effort: false,
            attachments: Vec::new(),
        };
        for intent in [send(None), opening] {
            let (request, _) = asked(intent);
            let Request::NewChat { effort, .. } = request else {
                panic!("A new chat: {request:?}");
            };
            assert_eq!(effort, Some(Effort::from("high")));
        }
        let (request, _) = asked(send(Some(chat())));
        assert!(matches!(request, Request::Send { .. }), "{request:?}");
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json.get("effort"), None);
    }

    /// A new chat names its effort outright, so that none is its model's
    /// default, if its intent says the composer named it, from the opening
    /// too, and whatever this device has read of the settings since: what
    /// the user saw holds. An intent that says nothing of it names none.
    #[test]
    fn a_new_chat_names_its_effort_outright_as_its_intent_says() {
        let named = |intent: Intent, caught_up: bool| {
            let mut state = started().state;
            state.caught_up = caught_up;
            let (request, _) = asked_on(state, intent);
            let Request::NewChat { names_effort, .. } = request else {
                panic!("A new chat: {request:?}");
            };
            names_effort
        };
        let send = |names_effort: bool| Intent::Send {
            chat: None,
            text: "Hi".to_owned(),
            model: None,
            effort: None,
            names_effort,
            attachments: Vec::new(),
            bot: None,
        };
        let view = Log::new().state.new_chat_view(home());
        let opening = |names_effort: bool| Intent::SendFromOpening {
            opening: view.drawn(home().to_string()),
            text: "Hi".to_owned(),
            model: None,
            effort: None,
            names_effort,
            attachments: Vec::new(),
        };
        for caught_up in [false, true] {
            for names in [false, true] {
                assert_eq!(named(send(names), caught_up), names);
                assert_eq!(named(opening(names), caught_up), names);
            }
        }

        let silent = serde_json::json!({
            "kind": "send",
            "chat": null,
            "text": "Hi",
            "model": null,
        });
        let silent = serde_json::from_value::<Intent>(silent).unwrap();
        assert!(!named(silent, true));
    }

    /// The first chat that the opening's connect line starts names its
    /// effort outright if the `connect` says its composer named it.
    #[test]
    fn a_connect_says_whether_its_first_chat_names_its_effort() {
        for names in [false, true] {
            let mut account = account(Log::new().state);
            let view = account.state.new_chat_view(home());
            let connect = Intent::Connect {
                home: home().to_string(),
                provider: ConnectionProvider::Google,
                grants: vec![Grant::Mail],
                opening: Some(view.drawn(home().to_string())),
                first_chat_model: None,
                first_chat_effort: None,
                first_chat_names_effort: names,
            };
            account.dispatch(connect, 0, None, &mut Vec::new()).unwrap();
            let flow = account.state.connect_flows[&home()].id;
            let connection = ConnectionId::from_array([1; 16]);
            let outcome = ConnectOutcome::Connected { connection };
            account.state.home_flow_ended(home(), flow, outcome);

            let first = account.state.take_mail_chat();
            let Some(Intent::SendFromOpening { names_effort, .. }) = first
            else {
                panic!("The first chat: {first:?}");
            };
            assert_eq!(names_effort, names);
        }
    }

    /// Writes the message of turn `re` as node `n` and its reply as the next,
    /// then ends the turn with `outcome`, cut off if `cut`.
    fn answer(
        log: &mut Log,
        re: RecordRef,
        n: u8,
        outcome: Outcome,
        cut: bool,
    ) {
        let user = Payload::User {
            text: "Go".to_owned(),
            attachments: Vec::new(),
            author: re.writer,
            from: Some(re),
            tz: None,
        };
        log.node_at(id(n), 0, user, None);
        let reply = Payload::Assistant {
            text: "Half a".to_owned(),
            reasoning: None,
            model: ModelId::from("glm-5.3"),
            usage: None,
        };
        log.node_at(id(n + 1), 0, reply, None);
        log.write(home().into(), Body::Ack { re, outcome, cut });
    }

    /// A send to the chat, marked if `continues`.
    fn sends(text: &str, continues: bool) -> Body {
        let request = Request::Send {
            text: text.to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues,
        };
        asks(Some(chat()), request)
    }

    /// A chat whose last turn ended with `outcome`, cut off if `cut`.
    fn ended(outcome: Outcome, cut: bool) -> Log {
        let mut log = started();
        let re = log.write(device(), sends("Go", false));
        answer(&mut log, re, 3, outcome, cut);
        log
    }

    /// What a Continue in the chat writes to this device's outbox, with no
    /// error.
    fn continued(log: &mut Log) -> Vec<Body> {
        let model = Model::new(*keys().account.public_key(), 0);
        let empty = AccountState::new(Device::with_writer(device()), model);
        let mut account = account(std::mem::replace(&mut log.state, empty));
        let intent = serde_json::from_value::<Intent>(serde_json::json!({
            "kind": "continue",
            "chat": chat().to_string(),
        }));
        let mut once = Vec::new();
        let effects = account.dispatch(intent.unwrap(), 0, None, &mut once);
        assert!(once.is_empty(), "{once:?}");
        log.state = account.state;
        let records =
            effects
                .unwrap()
                .into_iter()
                .flat_map(|effect| match effect {
                    Effect::Append(records) => records,
                    _ => Vec::new(),
                });
        records.map(|record| record.body).collect()
    }

    /// A Continue at a cut turn writes one request, a message to its chat
    /// that says the user didn't write it. Another writes nothing while that
    /// one is unanswered, in the outbox or the log, nor once its turn ended
    /// done. Once that ended cut off too, another writes one again.
    #[test]
    fn continue_sends_a_marked_message() {
        let marked = sends("Continue", true);
        for cut_again in [false, true] {
            let mut log = ended(Outcome::Done, true);
            assert_eq!(continued(&mut log), slice::from_ref(&marked));
            assert_eq!(continued(&mut log), []);

            // The log takes it from the outbox.
            let re = log.write(device(), marked.clone());
            assert!(log.state.outbox.is_empty());
            assert_eq!(continued(&mut log), []);

            answer(&mut log, re, 5, Outcome::Done, cut_again);
            let again = cut_again.then(|| marked.clone());
            assert_eq!(continued(&mut log), Vec::from_iter(again));
        }
    }

    /// A Continue writes nothing where the last turn wasn't cut off, or
    /// where another device's message follows the one that was.
    #[test]
    fn continue_needs_a_cut_turn() {
        let failed = Outcome::Failed {
            message: "No answer".to_owned(),
        };
        for outcome in [Outcome::Done, Outcome::Stopped, failed] {
            let mut log = ended(outcome.clone(), false);
            assert_eq!(continued(&mut log), [], "{outcome:?}");
        }

        let mut log = ended(Outcome::Done, true);
        log.write(other_device(), sends("And then?", false));
        assert_eq!(continued(&mut log), []);
    }

    /// An effort, or none for the model's default, is asked of the chat's
    /// home, which wakes for it as the user's use. It shows only once the
    /// home's record has it.
    #[test]
    fn set_effort_asks_the_chats_home() {
        for effort in [Some("high"), None] {
            let (request, wakes) = asked(Intent::SetEffort {
                chat: chat().to_string(),
                effort: effort.map(str::to_owned),
            });
            let effort = effort.map(Effort::from);
            assert_eq!(request, Request::SetEffort { effort });
            assert!(wakes);
        }

        let mut state = started().state;
        state.set_models(
            serde_json::from_value(serde_json::json!({
                "models": [{ "id": "glm", "name": "GLM", "efforts": ["high"] }],
                "default": "glm",
            }))
            .unwrap(),
        );
        let mut account = account(state);
        let intent = Intent::SetEffort {
            chat: chat().to_string(),
            effort: Some("high".to_owned()),
        };
        account.dispatch(intent, 0, None, &mut Vec::new()).unwrap();
        assert_eq!(account.state.chat_view().unwrap().effort, None);
    }

    /// A change of the other settings leaves the effort for new chats as the
    /// latest record has it, since a UI's `set_settings` doesn't name it.
    #[test]
    fn set_settings_keeps_the_effort_for_new_chats() {
        let mut account = account(started().state);
        let mut dispatch = |intent: serde_json::Value| {
            let intent = serde_json::from_value::<Intent>(intent).unwrap();
            account.dispatch(intent, 0, None, &mut Vec::new()).unwrap();
            let settings = account.state.settings_view();
            (settings.effort, settings.memory)
        };
        let max = || Some("max".to_owned());
        let set = dispatch(serde_json::json!({
            "kind": "set_new_chat_effort",
            "effort": "max",
        }));
        assert_eq!(set, (max(), true));
        let changed = dispatch(serde_json::json!({
            "kind": "set_settings",
            "model": null,
            "model_fixed": false,
            "mode": "ask",
            "send": "ask",
            "memory": false,
        }));
        assert_eq!(changed, (max(), false));
    }

    /// Settings fix the effort for new chats, which an effort picked for a
    /// new chat then leaves as it is, until "Last used" unfixes it, which
    /// leaves the effort too.
    #[test]
    fn a_fixed_effort_stays_under_a_pick_for_a_new_chat() {
        let mut account = account(started().state);
        let mut dispatch = |intent: serde_json::Value| {
            let intent = serde_json::from_value::<Intent>(intent).unwrap();
            account.dispatch(intent, 0, None, &mut Vec::new()).unwrap();
            let settings = account.state.settings_view();
            (settings.effort, settings.effort_fixed)
        };
        let pick = |effort: Option<&str>| {
            serde_json::json!({
                "kind": "set_new_chat_effort",
                "effort": effort,
            })
        };
        let high = || Some("high".to_owned());

        let max = Some("max".to_owned());
        assert_eq!(dispatch(pick(Some("max"))), (max, false));
        let fix = serde_json::json!({
            "kind": "fix_new_chat_effort",
            "effort": "high",
        });
        assert_eq!(dispatch(fix), (high(), true));
        assert_eq!(dispatch(pick(Some("max"))), (high(), true));
        let unfix = serde_json::json!({ "kind": "unfix_new_chat_effort" });
        assert_eq!(dispatch(unfix), (high(), false));
        assert_eq!(dispatch(pick(None)), (None, false));
    }

    #[test]
    fn a_changed_home_returns_the_message_to_the_composer() {
        let log = Log::new();
        let view = log.state.new_chat_view(home());
        let session = Session::Ready(Box::new(account(log.state)));
        let mut state = State::new(session, SeedKept::Always, true);
        let intent = Intent::SendFromOpening {
            opening: view.drawn(HomeId::from_array([9; 16]).to_string()),
            text: "Keep this".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
        };
        assert!(state.dispatch(intent, 0).is_empty());
        let [
            Update::Unsent {
                chat: None, text, ..
            },
            Update::Error { .. },
        ] = &state.once[..]
        else {
            panic!("Expected the unsent draft and an error");
        };
        assert_eq!(text, "Keep this");
    }

    /// A client's state over a [`Log`], whose every change goes through an
    /// update that emits, and what its subscribers hold.
    struct Harness {
        log: Log,
        state: State,
        now: u64,
        /// What each subscriber holds, as it applies its updates.
        uis: Vec<(Views, UnboundedReceiver<Update>)>,
        /// What the home streams or is about to.
        streamed: Vec<Streamed>,
        /// The gated calls in the log with no approval.
        gated: Vec<NodeId>,
        /// Another device's turn requests not yet answered.
        turns: Vec<RecordRef>,
        /// Those of [`Self::turns`] that no user node took yet.
        pending: Vec<RecordRef>,
        /// The run's last count of quiet.
        quiet: Option<u64>,
        /// How many nodes [`Self::node`] made.
        nodes: u64,
        /// How many deltas of each field rendered their item alone.
        alone: HashMap<DeltaField, usize>,
        /// How far each emit moves the clock, in milliseconds.
        step: u64,
    }

    impl Harness {
        /// The chat open, its first message with a second branch, whose
        /// turn runs, another chat, and a subscriber.
        fn new() -> Self {
            let mut log = started();
            log.write(
                home().into(),
                Body::Head {
                    chat: chat(),
                    head: None,
                    re: None,
                },
            );
            let request = Request::Send {
                text: "Again".to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            };
            let re = log.write(other_device(), asks(Some(chat()), request));
            let user = Payload::User {
                text: "Again".to_owned(),
                attachments: Vec::new(),
                author: re.writer,
                from: Some(re),
                tz: None,
            };
            log.node_at(id(10), 0, user, None);
            let request = Request::NewChat {
                chat: other(),
                text: "Other".to_owned(),
                attachments: Vec::new(),
                model: None,
                effort: None,
                names_effort: false,
                tz: None,
                opening: None,
            };
            log.write(other_device(), asks(None, request));
            let body = Body::Chat {
                chat: other(),
                home: home(),
                title: "Other".to_owned(),
                model: None,
                effort: None,
                level: None,
                re: None,
            };
            log.write(home().into(), body);

            let model = Model::new(*keys().account.public_key(), 0);
            let state = std::mem::replace(
                &mut log.state,
                AccountState::new(Device::with_writer(device()), model),
            );
            let session = Session::Ready(Box::new(account(state)));
            let mut state = State::new(session, SeedKept::Always, true);
            state.emit(0);
            let mut harness = Self {
                log,
                state,
                now: 0,
                uis: Vec::new(),
                streamed: Vec::new(),
                gated: Vec::new(),
                turns: vec![re],
                pending: Vec::new(),
                quiet: None,
                nodes: 0,
                alone: HashMap::new(),
                step: 250,
            };
            harness.subscribe();
            harness.message(run(RunState::Thinking));
            harness
        }

        /// One change, at random.
        fn step(&mut self, rng: &mut FastRng) {
            match rng.gen_range_usize(0..100) {
                0..55 => self.delta(rng),
                55..61 if self.streamed.len() < 3 => {
                    let node = self.node();
                    self.streamed.push(match rng.gen_boolean() {
                        true => Streamed::Reply(node),
                        false => Streamed::Call { node, named: false },
                    });
                }
                61..69 => self.finish(rng),
                69..72 => self.approve(rng),
                72..75 => {
                    let item = id(0xe0);
                    let field = DeltaField::Text;
                    self.message(delta(other(), item, field, "Elsewhere"));
                }
                // Another chat opens, then this one again, a delta coming at
                // once each time.
                75..78 =>
                    for to in [other(), chat()] {
                        let chat = Some(to.to_string());
                        self.dispatch(Intent::OpenChat { chat });
                        self.delta(rng);
                    },
                78..80 => self.dispatch(Intent::Rename {
                    chat: chat().to_string(),
                    title: format!("Title {}", self.now),
                }),
                80..82 => self.branch(rng),
                82..85 => self.another_message(rng),
                85..87 => self.subscribe(),
                87..89 => {
                    let state = match rng.gen_boolean() {
                        true => RunState::Thinking,
                        false => RunState::Idle,
                    };
                    self.message(run(state));
                }
                // The run's quiet lasts long enough to show.
                89..91 =>
                    if let Some(count) = self.quiet {
                        let at = self.now + AccountState::MODEL_QUIET_MS;
                        self.update(|log, _| {
                            log.state.quiet_left(chat(), count, at)
                        });
                    },
                91..93 =>
                    self.update(|log, _| log.state.session_opened(home())),
                93..95 => {
                    self.now += AccountState::LIVE_GRACE_MS;
                    self.update(|log, now| log.state.prune_live(now));
                }
                95..98 if !self.turns.is_empty() => {
                    let re = self.turns.remove(0);
                    self.pending.retain(|pending| *pending != re);
                    let outcome = Outcome::Done;
                    let body = Body::Ack {
                        re,
                        outcome,
                        cut: false,
                    };
                    self.update(|log, _| log.write(home().into(), body));
                }
                _ => self.delta(rng),
            }
        }

        /// A delta to a streamed item: a call's name first, then its input.
        fn delta(&mut self, rng: &mut FastRng) {
            if self.streamed.is_empty() {
                return;
            }
            let i = rng.gen_range_usize(0..self.streamed.len());
            let item = self.streamed[i];
            let field = match item {
                Streamed::Reply(_) if rng.gen_boolean() =>
                    DeltaField::Reasoning,
                Streamed::Reply(_) => DeltaField::Text,
                Streamed::Call { node, named: false } => {
                    self.streamed[i] = Streamed::Call { node, named: true };
                    DeltaField::ToolName
                }
                Streamed::Call { named: true, .. } => DeltaField::ToolInput,
                Streamed::Output { .. } => DeltaField::ToolOutput,
            };
            let text = TEXTS[rng.gen_range_usize(0..TEXTS.len())];
            // A delta while another chat is open renders no item.
            let account = self.state.session.account();
            let open = account.is_some_and(|a| a.state.open == Some(chat()));
            let rendered = self.state.delta_emits;
            self.message(delta(chat(), item.node(), field, text));
            if open && self.state.delta_emits > rendered {
                *self.alone.entry(field).or_default() += 1;
            }
        }

        /// The home's word that it finished a streamed item, or the item's
        /// node in the log.
        fn finish(&mut self, rng: &mut FastRng) {
            if self.streamed.is_empty() {
                return;
            }
            let i = rng.gen_range_usize(0..self.streamed.len());
            let node = self.streamed[i].node();
            if rng.gen_boolean() {
                let chat = chat();
                return self.message(ToClient::Item { chat, node });
            }
            let payload = match self.streamed.remove(i) {
                Streamed::Reply(_) => Payload::Assistant {
                    text: "Done".to_owned(),
                    reasoning: None,
                    model: ModelId::from("glm-5.3"),
                    usage: None,
                },
                Streamed::Call { .. } => {
                    let gated = rng.gen_boolean();
                    if gated {
                        self.gated.push(node);
                    } else {
                        self.run_call(node);
                    }
                    Payload::ToolCall {
                        call: format!("call_{node}"),
                        name: "shell".to_owned(),
                        input: "{}".to_owned(),
                        gate: gated.then_some(Gate::Approval),
                        reason: None,
                        preview: None,
                    }
                }
                Streamed::Output { call, .. } => Payload::ToolResult {
                    call: format!("call_{call}"),
                    output: vec![Part::Text {
                        text: "Out".to_owned(),
                    }],
                    is_error: false,
                },
            };
            self.update(|log, _| log.node_at(node, 0, payload, None));
        }

        /// The output of call `call`, about to stream.
        fn run_call(&mut self, call: NodeId) {
            let node = self.node();
            self.streamed.push(Streamed::Output { node, call });
        }

        /// This device answers the first gated call, or its approval comes.
        fn approve(&mut self, rng: &mut FastRng) {
            let Some(&call) = self.gated.first() else {
                return;
            };
            let allow = rng.gen_boolean();
            if rng.gen_boolean() {
                return self.dispatch(Intent::Approve {
                    chat: chat().to_string(),
                    call: call.to_string(),
                    allow,
                });
            }
            self.gated.remove(0);
            let node = self.node();
            let approval = Payload::Approval {
                call,
                allow,
                sig: None,
            };
            self.update(|log, _| log.node_at(node, 0, approval, None));
            if allow {
                self.run_call(call);
            }
        }

        /// This device asks for the other branch, or the home moves the
        /// chat's head to one.
        fn branch(&mut self, rng: &mut FastRng) {
            let node = if rng.gen_boolean() { id(1) } else { id(10) };
            if rng.gen_boolean() {
                let chat = chat().to_string();
                let node = node.to_string();
                return self.dispatch(Intent::ShowBranch { chat, node });
            }
            let body = Body::Head {
                chat: chat(),
                head: Some(node),
                re: None,
            };
            self.update(|log, _| log.write(home().into(), body));
        }

        /// Another device sends a message, or its message's user node comes.
        fn another_message(&mut self, rng: &mut FastRng) {
            if self.pending.is_empty() || rng.gen_boolean() {
                let request = Request::Send {
                    text: "More".to_owned(),
                    attachments: Vec::new(),
                    tz: None,
                    after_stop: None,
                    continues: false,
                };
                let body = asks(Some(chat()), request);
                let re = self.update(|log, _| log.write(other_device(), body));
                self.turns.push(re);
                return self.pending.push(re);
            }
            let re = self.pending.remove(0);
            let node = self.node();
            let user = Payload::User {
                text: "More".to_owned(),
                attachments: Vec::new(),
                author: re.writer,
                from: Some(re),
                tz: None,
            };
            self.update(|log, _| log.node_at(node, 0, user, None));
        }

        /// Changes the account's state as `change` changes the log's at the
        /// time it is given, in one update.
        fn update<R>(&mut self, change: impl FnOnce(&mut Log, u64) -> R) -> R {
            self.swap();
            let result = change(&mut self.log, self.now);
            self.swap();
            self.emit();
            result
        }

        /// Takes `message` from the chat's home.
        fn message(&mut self, message: ToClient) {
            let effects = self
                .update(|log, now| log.state.on_message(home(), message, now));
            for effect in effects {
                if let Effect::ModelQuiet { count, .. } = effect {
                    self.quiet = Some(count);
                }
            }
        }

        fn dispatch(&mut self, intent: Intent) {
            self.state.dispatch(intent, self.now);
            self.emit();
        }

        fn subscribe(&mut self) {
            let mut held = Views::default();
            let mut updates = self.state.subscribe();
            while let Ok(update) = updates.try_recv() {
                held.apply(update);
            }
            self.uis.push((held, updates));
        }

        /// Emits, then checks that each subscriber holds what rendering the
        /// views whole gives, unless a live item's field shows behind.
        fn emit(&mut self) {
            self.state.emit(self.now);
            let views =
                (!self.behind()).then(|| self.state.render(self.now, true));
            for (held, updates) in &mut self.uis {
                while let Ok(update) = updates.try_recv() {
                    held.apply(update);
                }
                if let Some(views) = &views {
                    assert_eq!(*held, *views, "A subscriber's views");
                }
            }
            self.now += self.step;
        }

        /// Swaps the account's state for the log's.
        fn swap(&mut self) {
            let account = self.state.session.account_mut().expect("Ready");
            std::mem::swap(&mut account.state, &mut self.log.state);
        }

        fn node(&mut self) -> NodeId {
            self.nodes += 1;
            let mut bytes = [0x5e; 16];
            bytes[8..].copy_from_slice(&self.nodes.to_be_bytes());
            NodeId::from_array(bytes)
        }
    }

    impl Views {
        /// Applies `update`, as a UI does.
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
                Update::Blocks { keys, blocks, .. } => {
                    let keys = keys.unwrap_or_else(|| {
                        self.blocks.iter().map(|b| b.key.clone()).collect()
                    });
                    let mut by_key = self
                        .blocks
                        .drain(..)
                        .chain(blocks)
                        .map(|block| (block.key.clone(), block))
                        .collect::<HashMap<_, _>>();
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
                | Update::Error { .. } => (),
            }
        }
    }

    fn other() -> ChatId {
        ChatId::from_array([0xc2; 16])
    }

    fn delta(
        chat: ChatId,
        item: NodeId,
        field: DeltaField,
        text: &str,
    ) -> ToClient {
        let text = text.to_owned();
        ToClient::Delta {
            chat,
            item,
            field,
            text,
        }
    }

    fn run(state: RunState) -> ToClient {
        ToClient::Run(Run {
            chat: chat(),
            state,
            error: None,
        })
    }

    /// Once its home says the log has it, an item's text and reasoning draw
    /// as written, as its node will, before the node comes.
    #[test]
    fn a_finished_item_draws_as_written() {
        for text in ["Source: `uploads/readme", "Ends in a lone *"] {
            let mut harness = Harness::new();
            let item = harness.node();
            let node = item.to_string();
            let drawn = |harness: &Harness| {
                let (held, _) = &harness.uis[0];
                held.blocks
                    .iter()
                    .filter_map(|block| match &block.content {
                        BlockContent::Reasoning {
                            node: of, markdown, ..
                        }
                        | BlockContent::Assistant {
                            node: of, markdown, ..
                        } if *of == node => Some(markdown.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            for field in [DeltaField::Reasoning, DeltaField::Text] {
                harness.message(delta(chat(), item, field, text));
            }
            let written = vec![markdown::parse(text); 2];
            assert_ne!(drawn(&harness), written, "{text:?} streaming");

            let finished = ToClient::Item {
                chat: chat(),
                node: item,
            };
            harness.message(finished);
            assert_eq!(drawn(&harness), written, "{text:?}");
        }
    }

    /// A `usage` record that lands once a request is over, as a title's
    /// does, raises the figure the views were sent on its message.
    #[test]
    fn a_usage_record_raises_the_figure_sent() {
        let mut harness = Harness::new();
        let model = ModelId::from("glm-5.3");
        let price = ModelPrice {
            input_micro: 900_000,
            output_micro: 2_175_000,
            cached_input_micro: Some(15_000),
        };
        harness.update(|log, _| log.state.prices.insert(model.clone(), price));
        // 1,252.5 micro-dollars at that price.
        let usage = Usage {
            input_tokens: 10_000,
            output_tokens: 100,
            cached_tokens: 9_000,
        };
        let figure = |harness: &Harness| {
            let message = id(10).to_string();
            let (held, _) = &harness.uis[0];
            held.blocks
                .iter()
                .find_map(|block| match &block.content {
                    BlockContent::User { node, cost, .. }
                        if *node == message =>
                        Some(cost.as_ref().map(|cost| cost.credits.clone())),
                    _ => None,
                })
                .flatten()
        };

        // The running turn of message 10 replies and ends.
        let reply = Payload::Assistant {
            text: "Done".to_owned(),
            reasoning: None,
            model: model.clone(),
            usage: Some(usage),
        };
        harness.update(|log, _| log.node_at(id(11), 0, reply, None));
        let re = harness.turns.remove(0);
        let ack = Body::Ack {
            re,
            outcome: Outcome::Done,
            cut: false,
        };
        harness.update(|log, _| log.write(home().into(), ack));
        assert_eq!(figure(&harness).as_deref(), Some("2 credits"));

        let body = Body::Usage {
            chat: chat(),
            node: id(10),
            model,
            usage,
        };
        harness.update(|log, _| log.write(home().into(), body));
        assert_eq!(figure(&harness).as_deref(), Some("3 credits"));
    }

    /// Through a seeded mix of changes, each subscriber holds what rendering
    /// the views whole gives after every update, and so do the views sent
    /// after each delta rendered alone. Most deltas render alone, but never
    /// a call's name. The mix has deltas of each field to two or three
    /// items, a call's name before its input, records, this device's
    /// intents, deltas for a chat not open or just after the open one
    /// changed, subscribers that join, and turns' ends.
    #[test]
    fn a_delta_renders_only_its_item() {
        const STEPS: usize = 400;
        let mut alone = HashMap::<DeltaField, usize>::new();
        for seed in 0..16 {
            let mut rng = FastRng::from_u64(seed);
            let mut harness = Harness::new();
            for _ in 0..STEPS {
                harness.step(&mut rng);
            }
            let rendered = harness.state.delta_emits;
            assert!(rendered > STEPS / 4, "Seed {seed}: {rendered} alone");
            for (field, n) in harness.alone {
                *alone.entry(field).or_default() += n;
            }
        }
        let fields = [
            DeltaField::Reasoning,
            DeltaField::Text,
            DeltaField::ToolInput,
            DeltaField::ToolOutput,
        ];
        let each = fields.iter().all(|field| alone.contains_key(field));
        assert!(each, "Rendered alone: {alone:?}");
        assert!(!alone.contains_key(&DeltaField::ToolName));
    }

    /// What a UI is sent: the blocks, the key lists and the chat's headers,
    /// and the bytes of text and of calls' inputs in the blocks.
    #[derive(Debug, Default)]
    struct Received {
        blocks: usize,
        keys: usize,
        chats: usize,
        text_bytes: usize,
        input_bytes: usize,
    }

    impl Received {
        fn take(&mut self, updates: &mut UnboundedReceiver<Update>) {
            while let Ok(update) = updates.try_recv() {
                match update {
                    Update::Blocks { keys, blocks, .. } => {
                        self.blocks += blocks.len();
                        self.keys += usize::from(keys.is_some());
                        for block in blocks {
                            match &block.content {
                                BlockContent::Assistant {
                                    markdown, ..
                                }
                                | BlockContent::Reasoning {
                                    markdown, ..
                                } =>
                                    self.text_bytes +=
                                        markdown::text_bytes(markdown),
                                BlockContent::ToolCall { input, .. } =>
                                    self.input_bytes += input.len(),
                                _ => (),
                            }
                        }
                    }
                    Update::Chat { .. } => self.chats += 1,
                    _ => (),
                }
            }
        }

        /// The bytes of text and input the blocks carried.
        fn bytes(&self) -> usize {
            self.text_bytes + self.input_bytes
        }
    }

    /// A field of a live item streamed whole: what a UI was sent, the bytes
    /// parsed, and how long the field was and when at each piece that
    /// rendered.
    #[derive(Debug, Default)]
    struct Streaming {
        received: Received,
        parsed: usize,
        pieces: usize,
        renders: Vec<(usize, u64)>,
    }

    impl Harness {
        /// Streams `text` as `field` of live item `item` in pieces of `len`
        /// bytes, each [`Self::step`] after the last, a call's name first.
        fn stream(
            &mut self,
            item: NodeId,
            field: DeltaField,
            text: &str,
            len: usize,
        ) -> Streaming {
            let mut updates = self.state.subscribe();
            Received::default().take(&mut updates);
            if field == DeltaField::ToolInput {
                let name = DeltaField::ToolName;
                self.message(delta(chat(), item, name, "write_file"));
            }
            let mut streaming = Streaming::default();
            let mut streamed = 0;
            for piece in pieces(text, len) {
                let at = self.now;
                self.message(delta(chat(), item, field, piece));
                streamed += piece.len();
                streaming.pieces += 1;
                if !self.behind() {
                    streaming.renders.push((streamed, at));
                }
                streaming.received.take(&mut updates);
            }
            let state = &self.state.session.account().expect("Ready").state;
            let live = state.live.iter().find(|live| live.id == item);
            streaming.parsed = live.map_or(0, |live| {
                live.text.parsed_len() + live.reasoning.parsed_len()
            });
            streaming
        }

        /// Whether a live item's field shows behind.
        fn behind(&self) -> bool {
            let account = self.state.session.account();
            account.is_some_and(|account| account.state.behind())
        }

        /// The markdown that the subscriber holds of `item`'s reply.
        fn reply(&self, item: NodeId) -> Vec<MdBlock> {
            let key = item.to_string();
            let blocks = &self.uis[0].0.blocks;
            let block = blocks.iter().find(|block| block.key == key);
            match block.map(|block| &block.content) {
                Some(BlockContent::Assistant { markdown, .. }) =>
                    markdown.clone(),
                _ => panic!("No reply of {key}"),
            }
        }

        /// Writes 399 finished replies, which with the chat's own make a chat
        /// of 400 blocks or so, and returns how many it shows.
        fn lengthen(&mut self) -> usize {
            let replies = (0..399).map(|_| self.node()).collect::<Vec<_>>();
            self.update(|log, _| {
                for node in replies {
                    let reply = Payload::Assistant {
                        text: "An earlier reply.".to_owned(),
                        reasoning: None,
                        model: ModelId::from("glm-5.3"),
                        usage: None,
                    };
                    log.node_at(node, 0, reply, None);
                }
            });
            self.uis[0].0.blocks.len()
        }
    }

    /// `text` in pieces of `len` bytes; it is ASCII.
    fn pieces(text: &str, len: usize) -> impl Iterator<Item = &str> {
        let pieces = text.as_bytes().chunks(len);
        pieces.map(|piece| std::str::from_utf8(piece).expect("ASCII"))
    }

    /// A call's input of at least `len` bytes.
    fn long_input(len: usize) -> String {
        let content = "x".repeat(len);
        format!(r#"{{"path":"a.md","content":"{content}"}}"#)
    }

    /// The markdown a stream shows of `text`, which the stream's own tests
    /// show is the same in pieces of any length.
    fn streamed(text: &str) -> Vec<MdBlock> {
        let mut stream = MarkdownStream::new();
        stream.push(text);
        stream.blocks()
    }

    /// A reply streams in 40-byte pieces, ten a second for 60 s, in a chat of
    /// 400 blocks. Only its first piece, which adds the reply's key, renders
    /// the views whole: each other makes and sends the reply's block alone,
    /// and the chat's header once a second, as its wait restarts. Run with
    /// `--nocapture` for the counts.
    #[test]
    fn a_stream_in_a_long_chat_makes_only_its_block() {
        let mut harness = Harness::new();
        let blocks = harness.lengthen();
        let mut updates = harness.state.subscribe();
        Received::default().take(&mut updates);
        let mut received = Received::default();
        let (whole_blocks, item) = (harness.state.whole_blocks, harness.node());
        harness.step = 100;
        let piece = "word ".repeat(8);
        for _ in 0..600 {
            harness.message(delta(chat(), item, DeltaField::Text, &piece));
            received.take(&mut updates);
        }
        let made = harness.state.whole_blocks - whole_blocks;
        eprintln!(
            "{blocks} blocks, 60 s: made {made} whole, sent {received:?}"
        );
        assert!(made <= blocks + 1, "{made} made whole");
        assert_eq!((received.blocks, received.chats), (600, 60));
    }

    /// Another chat's turn runs for 60 s, a call every 10 s, while the chat
    /// open has 400 blocks. Its runs, its pieces and its items' ends make
    /// none of the open chat's blocks, and the list's row of its chat shows
    /// its run as it goes. Run with `--nocapture` for the counts.
    #[test]
    fn a_turn_in_a_chat_not_open_makes_no_block() {
        let mut harness = Harness::new();
        let blocks = harness.lengthen();
        let whole_blocks = harness.state.whole_blocks;
        harness.step = 100;
        let run = |harness: &mut Harness, state| {
            let run = Run {
                chat: other(),
                state,
                error: None,
            };
            harness.message(ToClient::Run(run));
            let (other, chats) = (other().to_string(), &harness.uis[0].0.chats);
            chats.iter().find(|row| row.id == other).map(|row| row.run)
        };
        let piece = "word ".repeat(8);
        for _ in 0..6 {
            let (reply, call) = (harness.node(), harness.node());
            assert_eq!(
                run(&mut harness, RunState::Thinking),
                Some(RunView::Thinking)
            );
            for _ in 0..49 {
                harness.message(delta(
                    other(),
                    reply,
                    DeltaField::Text,
                    &piece,
                ));
            }
            harness.message(ToClient::Item {
                chat: other(),
                node: reply,
            });
            assert_eq!(run(&mut harness, RunState::Tool), Some(RunView::Tool));
            for _ in 0..48 {
                let output = DeltaField::ToolOutput;
                harness.message(delta(other(), call, output, "a line\n"));
            }
            harness.message(ToClient::Item {
                chat: other(),
                node: call,
            });
        }
        assert_eq!(run(&mut harness, RunState::Idle), Some(RunView::Idle));

        let made = harness.state.whole_blocks - whole_blocks;
        eprintln!("{blocks} blocks, 60 s in a chat not open: made {made}");
        assert_eq!(made, 0, "{made} made whole");
    }

    /// A reply of one paragraph, one of short paragraphs, and a call's input,
    /// each of 50 KiB and of 200 KiB, stream in 40-byte pieces at once. Past
    /// [`LiveItem::EVERY_PIECE_LEN`] a piece renders only once its field
    /// grew by 1/[`LiveItem::GROWTH`], so what a stream parses and sends
    /// grows about as its length does, not as its square. A render of a
    /// paragraph whose last mark is open parses it twice, the second time
    /// closed, so twice as much may be parsed as is sent. Run with
    /// `--nocapture` for the numbers.
    #[test]
    fn a_burst_costs_about_its_length() {
        let cases: [(&str, DeltaField, fn(usize) -> String); 3] = [
            ("one paragraph", DeltaField::Text, |len| {
                markdown::prose(len, None)
            }),
            ("paragraphs", DeltaField::Text, |len| {
                markdown::prose(len, Some(4))
            }),
            ("call", DeltaField::ToolInput, long_input),
        ];
        for (kind, field, text_of) in cases {
            let costs = [50, 200].map(|kib| {
                let text = text_of(kib * 1024);
                let mut harness = Harness::new();
                harness.step = 0;
                let item = harness.node();
                let streaming = harness.stream(item, field, &text, 40);
                let (len, parsed) = (text.len(), streaming.parsed);
                let carried = streaming.received.bytes();
                let renders = streaming.renders.len();
                eprintln!(
                    "{kind}, {kib} KiB ({len} B): parsed {parsed} B, carried \
                     {carried} B, {renders} of {} pieces rendered",
                    streaming.pieces,
                );
                (len, parsed, carried)
            });
            let [(_, parsed, carried), (len, parsed_4x, carried_4x)] = costs;
            assert!(parsed_4x <= 5 * parsed, "{kind}: parsed {parsed_4x}");
            assert!(carried_4x <= 5 * carried, "{kind}: carried {carried_4x}");
            assert!(parsed_4x <= 200 * len, "{kind}: parsed {parsed_4x}");
            assert!(carried_4x <= 100 * len, "{kind}: carried {carried_4x}");
        }
    }

    /// A reply and a call's input of 50 KiB stream in 40-byte pieces 10 ms
    /// apart. Each piece renders up to [`LiveItem::EVERY_PIECE_LEN`]. Past
    /// it, one renders once its field grew by 1/[`LiveItem::GROWTH`] since
    /// the last render, or [`LiveItem::render_wait_ms`] of its length after
    /// it. So once that growth takes longer to stream than the wait, the
    /// first piece after the wait renders.
    #[test]
    fn a_stream_in_real_time_waits_as_its_length_calls_for() {
        let every = LiveItem::EVERY_PIECE_LEN;
        let cases = [
            (DeltaField::Text, markdown::prose(50 * 1024, None)),
            (DeltaField::ToolInput, long_input(50 * 1024)),
        ];
        for (field, text) in cases {
            let mut harness = Harness::new();
            harness.step = 10;
            let item = harness.node();
            let streaming = harness.stream(item, field, &text, 40);
            let renders = &streaming.renders;
            let below = renders.iter().filter(|(len, _)| *len <= every);
            assert_eq!(below.count(), every / 40, "{field:?}");

            let past = renders.iter().filter(|(len, _)| *len > every).count();
            let pieces = streaming.pieces - every / 40;
            eprintln!("{field:?}: {past} of {pieces} pieces past it rendered");
            for pair in renders.windows(2).filter(|pair| pair[1].0 > every) {
                let [(len, at), (next_len, next_at)] = [pair[0], pair[1]];
                let wait = LiveItem::render_wait_ms(next_len);
                let grew = next_len - len >= next_len / LiveItem::GROWTH;
                assert!(next_at >= at + wait || grew, "{field:?} {next_len}");
                assert!(next_at < at + wait + 10, "{field:?} {next_len}");
                // What streams in the wait, at 40 bytes each 10 ms.
                if next_len / LiveItem::GROWTH >= 40 * wait as usize / 10 {
                    assert!(next_at >= at + wait, "{field:?} {next_len}");
                }
            }
        }
    }

    /// The wait grows with the field's length, so that about as many bytes
    /// render each second at any length, up to a bound.
    #[test]
    fn the_render_wait_grows_with_the_length() {
        let waits = [16, 20, 50, 125, 200]
            .map(|kib| LiveItem::render_wait_ms(kib * 1024));
        assert_eq!(waits, [32, 40, 100, 250, 250]);
    }

    /// A reply streams to 17 KiB in 8-byte pieces 16 ms apart, about as a
    /// model's reply comes. Just past [`LiveItem::EVERY_PIECE_LEN`] the wait
    /// is a little over 32 ms, so at least every third piece renders, and
    /// the text goes on flowing.
    #[test]
    fn a_stream_just_past_every_piece_renders_often() {
        let reply = markdown::prose(17 * 1024, Some(4));
        let mut harness = Harness::new();
        harness.step = 16;
        let item = harness.node();
        let streaming = harness.stream(item, DeltaField::Text, &reply, 8);
        let every = LiveItem::EVERY_PIECE_LEN;
        let past = streaming.renders.iter().filter(|(len, _)| *len > every);
        let pieces = (reply.len() - every) / 8;
        assert!(3 * past.count() >= pieces, "{pieces} pieces");
        for pair in streaming.renders.windows(2) {
            let [(_, at), (len, next_at)] = [pair[0], pair[1]];
            assert!(next_at - at <= 3 * 16, "{len}");
        }
    }

    /// One reply of 40 KiB streams in pieces of several lengths, at once and
    /// 10 ms apart. Each piece that renders shows what rendering every piece
    /// shows at its length, and once its item is finished, the reply shows
    /// as it parses whole.
    #[test]
    fn a_stream_that_skips_renders_shows_the_same() {
        let reply = markdown::prose(40 * 1024, None);
        for len in [40, 333, 4096] {
            for step in [0, 10] {
                let mut harness = Harness::new();
                harness.step = step;
                let item = harness.node();
                let mut streamed = 0;
                for piece in pieces(&reply, len) {
                    let field = DeltaField::Text;
                    harness.message(delta(chat(), item, field, piece));
                    streamed += piece.len();
                    if !harness.behind() {
                        let shown = self::streamed(&reply[..streamed]);
                        assert_eq!(harness.reply(item), shown, "{streamed}");
                    }
                }
                harness.message(ToClient::Item {
                    chat: chat(),
                    node: item,
                });
                let parsed = markdown::parse(&reply);
                assert_eq!(harness.reply(item), parsed, "{len} {step}");
            }
        }
    }

    /// A reply's last piece, past [`LiveItem::EVERY_PIECE_LEN`], doesn't
    /// render, and nothing follows it. The client has no wait that fires so
    /// soon, so the UI shows the reply as it last rendered until the views
    /// next render whole: here, as its item finishes.
    #[test]
    fn a_stalled_stream_catches_up_as_its_item_finishes() {
        let reply = markdown::prose(20 * 1024, None);
        let mut harness = Harness::new();
        harness.step = 0;
        let item = harness.node();
        let (mut streamed, mut rendered) = (0, 0);
        for piece in pieces(&reply, 40) {
            harness.message(delta(chat(), item, DeltaField::Text, piece));
            streamed += piece.len();
            if harness.behind() {
                break;
            }
            rendered = streamed;
        }
        assert!(rendered < streamed, "{rendered}");
        let reply = &reply[..streamed];
        assert_eq!(harness.reply(item), self::streamed(&reply[..rendered]));

        harness.message(ToClient::Item {
            chat: chat(),
            node: item,
        });
        assert!(!harness.behind());
        assert_eq!(harness.reply(item), markdown::parse(reply));
    }

    /// A sentence, then a call whose input of 50 KiB streams in 40-byte
    /// pieces 10 ms apart, in a chat of 400 blocks. A home sends the call as
    /// an item of its own, but an item may have both. Either way the call's
    /// name renders the chat whole, as it adds the call's block, and each
    /// piece that renders renders that block alone: as the input grows, few
    /// do. Run with `--nocapture` for the counts.
    #[test]
    fn a_call_after_a_sentence_renders_as_its_input_grows() {
        for one_item in [false, true] {
            let mut harness = Harness::new();
            let blocks = harness.lengthen();
            harness.step = 10;
            let sentence = harness.node();
            let call = if one_item { sentence } else { harness.node() };
            let text = "I'll write the file.\n";
            harness.message(delta(chat(), sentence, DeltaField::Text, text));
            let whole_blocks = harness.state.whole_blocks;
            let input = long_input(50 * 1024);
            let field = DeltaField::ToolInput;
            let streaming = harness.stream(call, field, &input, 40);
            let made = harness.state.whole_blocks - whole_blocks;
            let (pieces, renders) = (streaming.pieces, streaming.renders.len());
            let received = &streaming.received;
            eprintln!(
                "one item {one_item}: {blocks} blocks, {renders} of {pieces} \
                 pieces rendered, made {made} whole, sent {received:?}"
            );
            assert!(made <= blocks + 2, "one item {one_item}: {made}");
            assert!(2 * renders < pieces, "{renders} of {pieces}");
        }
    }

    /// An item streams both text and a call, in either order, then its node
    /// comes: a reply or a call. While it streams, its text keeps its key
    /// and its call's block takes another, and once both show, each piece
    /// renders its block alone. Its node then takes its key. The subscriber,
    /// which applies its updates by key as a UI does, holds what rendering
    /// whole gives throughout.
    #[test]
    fn an_item_with_text_and_a_call_shows_both() {
        let text = [(DeltaField::Text, "I'll list them.")];
        let call = [
            (DeltaField::ToolName, "shell"),
            (DeltaField::ToolInput, r#"{"command":"ls"}"#),
        ];
        let reply = Payload::Assistant {
            text: "I'll list them.".to_owned(),
            reasoning: None,
            model: ModelId::from("glm-5.3"),
            usage: None,
        };
        let shell = Payload::ToolCall {
            call: "call_1".to_owned(),
            name: "shell".to_owned(),
            input: r#"{"command":"ls"}"#.to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        for call_first in [false, true] {
            for node in [&reply, &shell] {
                let mut harness = Harness::new();
                let item = harness.node();
                let (key, call_key) =
                    (item.to_string(), format!("{item}-call"));
                let shown = |harness: &Harness, key: &str| {
                    let blocks = &harness.uis[0].0.blocks;
                    let block = blocks.iter().find(|block| block.key == key);
                    block.map(|block| match block.content {
                        BlockContent::Assistant { .. } => "text",
                        BlockContent::ToolCall { .. } => "call",
                        _ => "other",
                    })
                };
                let deltas = match call_first {
                    true => [&call[..], &text[..]].concat(),
                    false => [&text[..], &call[..]].concat(),
                };
                for (field, piece) in deltas {
                    harness.message(delta(chat(), item, field, piece));
                }
                assert_eq!(shown(&harness, &key), Some("text"));
                assert_eq!(shown(&harness, &call_key), Some("call"));

                let alone = harness.state.delta_emits;
                for field in [DeltaField::Text, DeltaField::ToolInput] {
                    harness.message(delta(chat(), item, field, " "));
                }
                assert_eq!(harness.state.delta_emits, alone + 2);

                let written = match node {
                    Payload::Assistant { .. } => "text",
                    _ => "call",
                };
                let node = node.clone();
                harness.update(|log, _| log.node_at(item, 0, node, None));
                assert_eq!(shown(&harness, &key), Some(written));
                assert_eq!(shown(&harness, &call_key), None);
            }
        }
    }

    /// A call's card counts from when it first shows, as its input streams,
    /// and on through its run, as its node comes.
    #[test]
    fn a_calls_clock_starts_as_it_shows() {
        let mut harness = Harness::new();
        harness.step = 1_000;
        let item = harness.node();
        let clock = |harness: &Harness| {
            let blocks = &harness.uis[0].0.blocks;
            blocks.iter().find_map(|block| match block.content {
                BlockContent::ToolCall {
                    status,
                    working_since,
                    ..
                } => Some((status, working_since)),
                _ => None,
            })
        };
        let since = Some(harness.now);
        harness.message(delta(chat(), item, DeltaField::ToolName, "shell"));
        let input = r#"{"command":"sleep 9"}"#;
        for piece in pieces(input, 8) {
            harness.message(delta(chat(), item, DeltaField::ToolInput, piece));
            assert_eq!(clock(&harness), Some((ToolStatus::Writing, since)));
        }

        let call = Payload::ToolCall {
            call: "call_1".to_owned(),
            name: "shell".to_owned(),
            input: input.to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        harness.update(|log, _| log.node_at(item, 0, call, None));
        assert_eq!(clock(&harness), Some((ToolStatus::Running, since)));
    }

    /// A rewind, an edit, a regeneration or a switch of versions asked for
    /// while the chat's turn is open sends only its request, as its home
    /// stops the turn first. None is refused, and a rewind fills the
    /// composer.
    #[test]
    fn a_head_move_while_the_turn_is_open_sends_only_its_request() {
        // The effects, in short: a request about the chat, or else what is
        // sent.
        let sent = |effects: Vec<Effect>| {
            let sent = effects.into_iter().filter_map(|effect| match effect {
                Effect::Append(records) => match &records[..] {
                    [record]
                        if matches!(
                            record.body,
                            Body::Request { chat: Some(c), .. } if c == chat()
                        ) =>
                        Some("request"),
                    _ => Some("other"),
                },
                Effect::Session { .. } => Some("other"),
                _ => None,
            });
            sent.collect::<Vec<_>>()
        };
        let (chat, node) = (chat().to_string(), id(1).to_string());
        let moves = [
            Intent::Rewind {
                chat: chat.clone(),
                node: node.clone(),
            },
            Intent::Edit {
                chat: chat.clone(),
                node: node.clone(),
                text: "Hello".to_owned(),
            },
            Intent::Regenerate {
                chat: chat.clone(),
                node: node.clone(),
            },
            Intent::ShowBranch { chat, node },
        ];
        for intent in moves {
            let name = format!("{intent:?}");
            let rewind = matches!(intent, Intent::Rewind { .. });
            // Its chat's turn is open, another device's.
            let mut harness = Harness::new();
            harness.state.once.clear();
            let effects = harness.state.dispatch(intent, harness.now);
            assert_eq!(sent(effects), ["request"], "{name}");
            let once = &harness.state.once;
            let refused =
                once.iter().any(|u| matches!(u, Update::Error { .. }));
            let composed =
                once.iter().any(|u| matches!(u, Update::Composer { .. }));
            assert_eq!((refused, composed), (false, rewind), "{name}");
        }
    }

    /// A new chat's first message, a message and an edit carry the zone the
    /// UI last told the client, and none once told none.
    #[test]
    fn a_message_carries_the_zone_it_was_told() {
        let zones = |tz: Option<&str>| {
            let mut harness = Harness::new();
            harness.dispatch(Intent::SetTimeZone {
                tz: Some("Asia/Tokyo".to_owned()),
            });
            harness.dispatch(Intent::SetTimeZone {
                tz: tz.map(str::to_owned),
            });
            let intents = [
                Intent::Edit {
                    chat: chat().to_string(),
                    node: id(1).to_string(),
                    text: "Hello".to_owned(),
                },
                Intent::Send {
                    chat: None,
                    text: "New".to_owned(),
                    model: None,
                    effort: None,
                    names_effort: false,
                    attachments: Vec::new(),
                    bot: None,
                },
                Intent::Send {
                    chat: Some(chat().to_string()),
                    text: "More".to_owned(),
                    model: None,
                    effort: None,
                    names_effort: false,
                    attachments: Vec::new(),
                    bot: None,
                },
            ];
            intents
                .into_iter()
                .flat_map(|intent| harness.state.dispatch(intent, harness.now))
                .flat_map(|effect| match effect {
                    Effect::Append(records) => records,
                    _ => Vec::new(),
                })
                .filter_map(|record| match record.body {
                    Body::Request {
                        request:
                            Request::Edit { tz, .. }
                            | Request::NewChat { tz, .. }
                            | Request::Send { tz, .. },
                        ..
                    } => Some(tz),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let berlin = Some("Europe/Berlin".to_owned());
        assert_eq!(
            zones(Some("Europe/Berlin")),
            [berlin.clone(), berlin.clone(), berlin]
        );
        assert_eq!(zones(None), [None, None, None]);
    }

    /// `always_allow` writes the `tool_allow` that allows the call's tool,
    /// then the `approve` that allows the call, in one append, and is then
    /// refused, since the call no longer waits.
    #[test]
    fn always_allow_allows_the_tool_then_the_call() {
        let mut harness = Harness::new();
        let hey = connectors::test::hey_connector();
        let send = &hey.tools[1];
        let tool = lexe_bot_core::log::AllowedTool {
            name: send.name.clone(),
            hash: send.hash,
        };
        let bound = serde_json::json!({
            "connector": hey.id,
            "tool": tool,
            "always_asks": false,
        });
        let input = serde_json::json!({ "connector": "HEY", "tool": "send" });
        let call = id(0x40);
        harness.update(|log, _| {
            log.keep_connector(hey.clone());
            let gate = Some(Gate::Approval);
            let name = "call_connector_tool";
            log.connector_call(call, name, input, gate, Some(bound));
        });

        let intent = || Intent::AlwaysAllow {
            chat: chat().to_string(),
            call: call.to_string(),
        };
        let effects = harness.state.dispatch(intent(), harness.now);
        let appends = effects.into_iter().filter_map(|effect| match effect {
            Effect::Append(records) => Some(records),
            _ => None,
        });
        let appends = appends.collect::<Vec<_>>();
        let [records] = &appends[..] else {
            panic!("One append");
        };
        let bodies = records.iter().map(|record| &record.body);
        let [Body::ToolAllow(allow), Body::Request { request, .. }] =
            bodies.collect::<Vec<_>>()[..]
        else {
            panic!("The allow, then the approve");
        };
        assert_eq!((allow.connector, &allow.tools[..]), (hey.id, &[tool][..]));
        let approve = Request::Approve {
            call,
            allow: true,
            sig: None,
        };
        assert_eq!(*request, approve);

        harness.state.once.clear();
        let effects = harness.state.dispatch(intent(), harness.now);
        assert!(!effects.iter().any(|e| matches!(e, Effect::Append(_))));
        let once = &harness.state.once;
        assert!(once.iter().any(|u| matches!(u, Update::Error { .. })));
    }

    /// `ask_again` writes the connector's `tool_allow` without the tool.
    #[test]
    fn ask_again_writes_the_allow_without_the_tool() {
        let mut harness = Harness::new();
        let hey = connectors::test::hey_connector();
        let allowed = |tool: &lexe_bot_core::log::ConnectorTool| {
            lexe_bot_core::log::AllowedTool {
                name: tool.name.clone(),
                hash: tool.hash,
            }
        };
        let allow = lexe_bot_core::log::ToolAllow {
            home: home(),
            connector: hey.id,
            tools: hey.tools.iter().map(allowed).collect(),
            rest: serde_json::Map::new(),
        };
        harness.update(|log, _| {
            log.keep_connector(hey.clone());
            log.write(device(), Body::ToolAllow(allow));
        });

        let intent = Intent::AskAgain {
            home: home().to_string(),
            connector: hey.id.to_string(),
            tool: "send".to_owned(),
        };
        let effects = harness.state.dispatch(intent, harness.now);
        let appends = effects.into_iter().filter_map(|effect| match effect {
            Effect::Append(records) => Some(records),
            _ => None,
        });
        let appends = appends.collect::<Vec<_>>();
        let [records] = &appends[..] else {
            panic!("One append");
        };
        let [Body::ToolAllow(allow)] = &records
            .iter()
            .map(|record| record.body.clone())
            .collect::<Vec<_>>()[..]
        else {
            panic!("A tool_allow");
        };
        let kept = [allowed(&hey.tools[0])];
        assert_eq!((allow.connector, &allow.tools[..]), (hey.id, &kept[..]));
    }

    #[test]
    fn changed_words_never_replace_the_opening_drawn() {
        let view = Log::new().state.new_chat_view(home());
        for changed_name in [true, false] {
            let mut opening = view.drawn(home().to_string());
            if changed_name {
                opening.greeting.push_str(" Sam");
            } else {
                opening.paragraphs[0] = "A different plan".to_owned();
            }
            let intent = Intent::SendFromOpening {
                opening,
                text: "Still send".to_owned(),
                model: None,
                effort: None,
                names_effort: false,
                attachments: Vec::new(),
            };
            let mut account = account(Log::new().state);
            let effects =
                account.dispatch(intent, 0, None, &mut Vec::new()).unwrap();
            let records = effects
                .into_iter()
                .find_map(|effect| match effect {
                    Effect::Append(records) => Some(records),
                    _ => None,
                })
                .expect("A record");
            let Body::Request {
                request: Request::NewChat { opening, text, .. },
                ..
            } = &records[0].body
            else {
                panic!("Expected a new chat");
            };
            assert_eq!(text, "Still send");
            assert!(opening.is_none());
        }
    }

    /// A new chat's `new_chat` carries the opening its page drew: none
    /// before the sync has caught up, nor as a bot, whose chat starts from
    /// the bot's page. The Debug page's replay, on a computer too, ends
    /// only once a new chat sent from it is written.
    #[test]
    fn a_new_chat_carries_the_opening_drawn() {
        /// The `new_chat`'s opening that a send to a new chat on `log`
        /// writes or why it was refused, and whether
        /// the replay still shows after.
        fn send(
            log: Log,
            intent: Intent,
        ) -> (Result<Option<String>, ErrorView>, bool) {
            let mut account = account(log.state);
            let sent = account.dispatch(intent, 0, None, &mut Vec::new());
            let opening = sent.map(|effects| {
                let records = effects.into_iter().find_map(|e| match e {
                    Effect::Append(records) => Some(records),
                    _ => None,
                });
                records.expect("An append").into_iter().find_map(|record| {
                    match record.body {
                        Body::Request {
                            request: Request::NewChat { opening, .. },
                            ..
                        } => Some(opening),
                        _ => None,
                    }
                })
            });
            let opening = opening.map(|opening| opening.expect("A new chat"));
            (opening, account.state.replay.is_some())
        }
        let replayed = |mut log: Log| {
            log.state.replay = Some(Replay {
                home: home(),
                free: false,
            });
            log
        };
        let plain = |bot| Intent::Send {
            chat: None,
            text: "Hi".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot,
        };
        let drawn = || Intent::SendFromOpening {
            opening: replayed(started())
                .state
                .new_chat_view(home())
                .drawn(home().to_string()),
            text: "Hi".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
        };
        let bot = || {
            Some(NewBotView {
                name: "Shopper".to_owned(),
                ghost: GhostView {
                    color: GhostColor::Lime,
                    shape: GhostShape::Round,
                },
            })
        };

        // The user pressed Send on the plain page before /homes arrived.
        let mut late = Log::new();
        let wake = late.state.next_wakes.remove(&home()).unwrap();
        assert_eq!(late.state.new_chat_view(home()).opening_text(), None);
        late.state.next_wakes.insert(home(), wake);
        assert!(late.state.new_chat_view(home()).opening_text().is_some());
        assert_eq!(send(late, plain(None)), (Ok(None), false));

        let mut pending = Log::new();
        pending.state.next_wakes.clear();
        assert_eq!(send(pending, plain(None)), (Ok(None), false));
        let mut stale = Log::new();
        stale.state.caught_up = false;
        assert_eq!(send(stale, plain(None)), (Ok(None), false));
        assert_eq!(send(Log::new(), plain(bot())), (Ok(None), false));

        assert_eq!(send(replayed(started()), plain(bot())), (Ok(None), true));
        assert_eq!(send(replayed(started()), plain(None)), (Ok(None), true));
        let mut hidden = replayed(started());
        hidden.state.first_sync = true;
        assert_eq!(send(hidden, drawn()), (Ok(None), true));
        let mut changed = replayed(started());
        changed.state.replay.as_mut().unwrap().free = true;
        assert_eq!(send(changed, drawn()), (Ok(None), true));
        let (sent, shows) = send(replayed(started()), drawn());
        assert!(sent.unwrap().is_some() && !shows);
        let mut unpaired = replayed(Log::with_home(LogHomeKind::Machine));
        let pairing = PairingState::NeedsCode { error: None };
        let state = HomeState::Unpaired { pairing };
        unpaired.state.home_states.insert(home(), state);
        let (sent, shows) = send(unpaired, drawn());
        assert!(sent.is_err() && shows);
        let (sent, _) =
            send(replayed(Log::with_home(LogHomeKind::Machine)), drawn());
        assert!(sent.unwrap().is_some());
    }

    /// A message to a new chat as a bot writes the `new_chat`, then a
    /// `set_bot` that names the chat it creates, in one append, and the
    /// chat shows at once as the bot asked for.
    #[test]
    fn new_bot_sends_new_chat_then_set_bot() {
        let mut harness = Harness::new();
        let ghost = GhostView {
            color: GhostColor::Lime,
            shape: GhostShape::Round,
        };
        let bot = NewBotView {
            name: " Shopper ".to_owned(),
            ghost,
        };
        let intent = Intent::Send {
            chat: None,
            text: "Find me a deal".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: Some(bot),
        };
        let effects = harness.state.dispatch(intent, harness.now);
        let appends = effects.into_iter().filter_map(|effect| match effect {
            Effect::Append(records) => Some(records),
            _ => None,
        });
        let appends = appends.collect::<Vec<_>>();
        let [records] = &appends[..] else {
            panic!("One append");
        };
        let requests = records.iter().map(|record| match &record.body {
            Body::Request { chat, request, .. } => (*chat, request),
            _ => panic!("A request"),
        });
        let requests = requests.collect::<Vec<_>>();
        let [(None, new_chat), (Some(created), set_bot)] = requests[..] else {
            panic!("A new chat, then its bot");
        };
        assert_eq!(new_chat.creates(), Some(created));
        let asked = Request::SetBot {
            name: Some("Shopper".to_owned()),
            ghost: Some(ghost.into()),
            pin: None,
        };
        assert_eq!(*set_bot, asked);

        let views = harness.state.render(harness.now, false);
        let id = created.to_string();
        let shown = views.chats.iter().find(|summary| summary.id == id);
        let shown = shown.expect("Shows at once");
        assert_eq!(shown.title, "Shopper");
        let bot = shown.bot.as_ref().expect("A bot");
        assert_eq!((bot.color, bot.pending), (Some(GhostColor::Lime), true));
    }
}
