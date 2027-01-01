//! What a user can do: the UI sends each as an [`Intent`] to
//! [`Client::dispatch`](crate::client::Client::dispatch), and sees what came of
//! it in the [`Update`](crate::update::Update)s that follow.

use std::fmt;

use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::{
    copies::FileCache,
    secrets::SecretUseView,
    view::{
        ApprovalMode, AttachmentView, CodeTask, ConnectTarget,
        ConnectionProvider, DrawnOpening, GhostColor, GhostShape, Grant,
        ModelChoiceView, NewBotView, NwcWallet, PayWith, RoutineChatView,
        ScheduleView, SendMode,
    },
};

/// Something the user did, tagged by its `kind`. Ids are those the views
/// give: hex strings. An intent that makes no sense now, such as a send
/// while signed out, does nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Intent {
    // --- Account --- //
    /// Creates an account. A password that breaks the rules fails at once,
    /// with an error of kind `password`. With an email, it mails a code
    /// there, and the session is `awaiting_code`.
    SignUp {
        password: Secret,
        /// The email the account signs in with, if any.
        email: Option<String>,
        /// The invite that signing up needs, except on a dev server.
        invite: Option<String>,
    },
    /// Takes the account here from the other tab or window that has it
    /// open, while the session is `open_elsewhere`.
    UseHere,
    /// Forgets everything this device keeps, and signs out, while the
    /// session is `failed` as `unreadable`.
    ResetDevice,
    /// Forgets a sign-up this device began and didn't finish, so that the
    /// next `sign_up` starts another.
    DiscardSignUp,
    /// Signs in to an existing account on this device. By email, once the
    /// password is right, it mails a code there, and the session is
    /// `awaiting_code`.
    SignIn {
        /// As typed: the account's email, or its number, ten digits with
        /// spaces allowed.
        name: String,
        password: Secret,
    },
    /// Signs in with the recovery code alone, and sets a new password.
    Recover {
        /// As typed: case, spaces and dashes don't matter.
        code: Secret,
        password: Secret,
    },
    /// Sends the code mailed, while the session is `awaiting_code`.
    EnterCode {
        /// As typed: case, spaces and dashes don't matter.
        code: Secret,
        /// The password, where the session asks for it again, as its
        /// `password_needed` says; ignored otherwise.
        password: Option<Secret>,
    },
    /// Mails another code, while the session is `awaiting_code`. Those
    /// mailed before still work, until their flow ends.
    ResendCode {
        /// As for `enter_code`, for a sign-in: lexe.bot mails it another
        /// code only for its password.
        password: Option<Secret>,
    },
    /// Puts the session back at a code step that this device lost, as on a
    /// reload, while signed out: with the fields that its `awaiting_code`
    /// showed. Its password is asked again, as `password_needed` says.
    ResumeCode {
        task: CodeTask,
        flow: Secret,
        email: String,
        mail_kept: bool,
        invite: Option<String>,
        invite_months: u32,
        mailed_at: u64,
    },
    /// Gives up on the code, while the session is `awaiting_code`: it is
    /// then `signed_out`.
    CancelCode,
    /// The user wrote down the recovery code: a new account's, or the new
    /// one of a `replace_recovery_code`, which this sends.
    RecoveryCodeSaved,
    Unlock {
        password: Secret,
    },
    /// Forgets the keys until `unlock`.
    Lock,
    /// Switches whether this device keeps the account unlocked across
    /// restarts, where the session's `keep_unlocked` shows a choice.
    KeepUnlocked {
        keep: bool,
    },
    /// Sets how much this device keeps of the files opened on cloud homes,
    /// as the account's `file_cache` shows. Less than it keeps drops at once
    /// what was opened longest ago. A sign-out leaves the choice.
    SetFileCache {
        size: FileCache,
    },
    /// Agrees that what the user sends goes to the AI models, as the
    /// account's `model_consent` shows. The device keeps the agreement until
    /// it signs out.
    ConsentToModels,
    /// Forgets the account on this device.
    SignOut,
    ChangePassword {
        current: Secret,
        password: Secret,
    },
    /// Makes a new recovery code to replace the account's, once the
    /// password checks out here, as the account's `recovery_change` shows.
    ReplaceRecoveryCode {
        password: Secret,
    },
    /// Drops the new recovery code shown, unsent, or clears why the last
    /// replacement was refused.
    CancelRecoveryCode,
    /// Deletes the account for good, with its password, as the account's
    /// `deletion` shows. Once lexe.bot deletes it, the device forgets it,
    /// and the session is `signed_out`. Nothing while a deletion is under
    /// way.
    DeleteAccount {
        password: Secret,
    },
    /// Clears a `deletion` that was refused.
    DismissAccountDeletion,
    /// Mails a code to `email`, which becomes the account's email once
    /// `confirm_email` sends the code. The account's `email_change` shows
    /// how it goes.
    SetEmail {
        email: String,
    },
    /// The code that `set_email` mailed, with the account's password.
    ConfirmEmail {
        /// As typed: case, spaces and dashes don't matter.
        code: Secret,
        password: Secret,
    },
    /// Mails another code to the address that `set_email` mailed, as
    /// `resend_code` does, while the account's `email_change` is
    /// `awaiting_code`.
    ResendEmailCode,
    /// Forgets an `email_change` that awaits its code or was refused.
    CancelEmailChange,
    /// Removes the account's email, with its password, so that its number
    /// alone signs in.
    RemoveEmail {
        password: Secret,
    },

    // --- Chats --- //
    /// Shows a chat, or none.
    OpenChat {
        chat: Option<String>,
    },
    /// Tells the client which chat the user can see: the chat on screen
    /// while the tab is visible or the app in the foreground, else none.
    /// While its last turn ended after what the user saw of it, the client
    /// writes that they saw it, which clears its `unread` on every device.
    Viewing {
        chat: Option<String>,
    },
    /// Sends a message to `chat`, or to a new chat on the selected home,
    /// which opens. One sent while a turn runs steers it or follows it.
    Send {
        chat: Option<String>,
        text: String,
        /// A new chat's model, from `models`; none for the default. An
        /// existing chat keeps its own: `set_model` changes it.
        model: Option<String>,
        /// A new chat's reasoning effort, from its model's `efforts`. An
        /// existing chat keeps its own: `set_effort` changes it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        effort: Option<String>,
        /// Whether the composer named the effort it sends. Then none is
        /// the model's own default; unset, the chat's home gives a request
        /// with no effort the settings'.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        names_effort: bool,
        /// The files it carries, each as `attach` answered, or as a block
        /// or a `composer` update shows it: at most `MAX_ATTACHMENTS`. A
        /// message with files may have no text.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        attachments: Vec<AttachmentView>,
        /// The bot a new chat becomes at once; none for a chat. An existing
        /// chat ignores it: `set_bot` makes it a bot.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        bot: Option<NewBotView>,
    },
    /// Goes on from `chat`'s turn that ended cut off: sends a message for the
    /// user, whose blocks have `continues`, as they wrote none. The chat
    /// keeps its model and effort. Does nothing unless the chat ends at a
    /// turn cut off, with nothing sent after it.
    Continue {
        chat: String,
    },
    /// Sends from the opening on a new chat. A change of home refuses the
    /// message. A change of words sends it without quoting an opening.
    SendFromOpening {
        opening: DrawnOpening,
        text: String,
        model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        effort: Option<String>,
        /// As `send`'s `names_effort`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        names_effort: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        attachments: Vec<AttachmentView>,
    },
    /// Tells the client this device's IANA time zone, such as
    /// `Europe/Berlin`, which each message it sends carries: at start, and
    /// again whenever it may have changed. `None` if the device can't
    /// tell, and its messages then carry none.
    SetTimeZone {
        tz: Option<String>,
    },
    /// Interrupts the chat's turn.
    Stop {
        chat: String,
    },
    /// Rewinds to just before user message `node`, and puts its text and
    /// files back in the composer. Its home stops the chat's open turn
    /// first.
    Rewind {
        chat: String,
        node: String,
    },
    /// Sends `text` in place of user message `node`, as a new branch, with
    /// the message's files. Its home stops the chat's open turn first.
    Edit {
        chat: String,
        node: String,
        text: String,
    },
    /// Runs again from the user message `node` answers, or `node` itself,
    /// as a new branch. Its home stops the chat's open turn first.
    Regenerate {
        chat: String,
        node: String,
    },
    /// Shows the branch `node` is on: a sibling a block's `branches` names.
    /// Its home stops the chat's open turn first.
    ShowBranch {
        chat: String,
        node: String,
    },
    /// A new chat on the same home that shares `chat`'s history up to
    /// `node`, or none of it, and opens.
    Fork {
        chat: String,
        node: Option<String>,
    },
    Rename {
        chat: String,
        title: String,
    },
    SetModel {
        chat: String,
        model: String,
    },
    /// Sets the chat's reasoning effort: one of its model's `efforts`, which
    /// its home refuses if the model doesn't take it, or none for the
    /// model's default.
    SetEffort {
        chat: String,
        effort: Option<String>,
    },
    /// Makes the chat a bot, or changes its bot: `name` renames it, `color`
    /// and `shape` change its ghost, and `pin` pins or unpins it. What isn't
    /// given stays as it is, a value this version doesn't know included. A
    /// chat that becomes a bot takes the rest of its ghost from the ghost
    /// `bots` suggests.
    SetBot {
        chat: String,
        name: Option<String>,
        color: Option<GhostColor>,
        shape: Option<GhostShape>,
        pin: Option<bool>,
    },
    /// Makes the bot a chat again, which deletes its routines.
    EndBot {
        chat: String,
    },
    /// Puts the pinned bots in this order, first to last, on every device.
    /// An id of no pinned bot is ignored, and a pinned bot left out comes
    /// after those named, the earliest pinned first.
    OrderBots {
        bots: Vec<String>,
    },
    /// Hides the chat for good.
    Delete {
        chat: String,
    },
    // --- Incognito chats --- //
    // `open_chat`, `stop`, `approve`, `choose_model`, `set_effort`, `focus`,
    // `typing` and `tap` take one too. Every other intent refuses it.
    /// Starts a chat that is never saved, on the home a new chat goes to, and
    /// opens it. Refused unless that home's `incognito` is set.
    StartIncognito,
    /// Ends an incognito chat: drops all there is of it and stops its turn.
    EndIncognito {
        chat: String,
    },
    /// Sets what the composer of an incognito chat holds.
    SetIncognitoDraft {
        chat: String,
        text: String,
    },
    /// Takes an image, by its `hash`, from an incognito chat's draft, which
    /// `attach_incognito` adds to.
    RemoveIncognitoImage {
        chat: String,
        image: String,
    },
    /// Sends an incognito chat's draft, and wakes its home if it sleeps. The
    /// draft stays if the send is refused, and a message that its home
    /// refuses before answering comes back to it.
    SendIncognito {
        chat: String,
    },
    /// Answers the tool call `call` that an approval block asks about.
    Approve {
        chat: String,
        call: String,
        allow: bool,
    },
    /// Approves the call `call` of a connector's tool, as `approve` with
    /// `allow` does, and allows the tool as it is from now on, which its
    /// calls then run without asking: for an approval whose `always` says
    /// it may.
    AlwaysAllow {
        chat: String,
        call: String,
    },
    /// Searches the chats the list shows for `query`, on this device, as the
    /// user types it, by its first 256 characters and of those its first 16
    /// words; one with no words ends the search and forgets it. See
    /// [`SearchView`](crate::view::SearchView).
    Search {
        query: String,
    },

    // --- Hints --- //
    /// The composer gained focus, in `chat` or a new chat's: the home
    /// wakes and gets ready.
    Focus {
        chat: Option<String>,
    },
    /// A keystroke that changed the composer's text, in `chat` or a new
    /// chat's. A cloud home that fell asleep wakes again, as for focus. The
    /// first keystroke after each focus, send, or such a wake warms the
    /// model's cache for `chat`.
    Typing {
        chat: Option<String>,
    },
    /// A click or tap in the composer, which may have focus already, in
    /// `chat` or a new chat's: a cloud home that fell asleep wakes again, as
    /// for focus, and the next keystroke warms the model's cache.
    Tap {
        chat: Option<String>,
    },

    // --- Homes --- //
    /// Where new chats go.
    SelectHome {
        home: String,
    },
    /// Wakes the cloud home.
    Wake {
        home: String,
    },
    /// Starts `home` over, once halted: it reads the server's log anew, as
    /// it is now. It goes once the home's session is open, which a cloud
    /// home asleep wakes for.
    StartOver {
        home: String,
    },
    /// Restarts machine home `home` into the newer release of `lexebot` that
    /// its `update` names, which shows `restarting` until the home refuses,
    /// saying why, or its session closes. With no update shown, it is
    /// refused at once.
    UpdateLexebot {
        home: String,
    },
    /// Pairs this device with machine home `home`, with the code it shows.
    Pair {
        home: String,
        code: Secret,
    },
    /// Deletes machine home `home` for good, with its name as the user typed
    /// it to confirm, which must be the home's. The cloud home can't be.
    DeleteHome {
        home: String,
        name: String,
    },
    /// Opens `link`, which `lexebot login` showed on a computer, as opened
    /// or pasted: the account's `attach` shows what the computer asks. It
    /// replaces the one shown.
    OpenAttach {
        link: Secret,
    },
    /// Adds the computer that the account's `attach` asks for: this device
    /// replies, and adds it once its user types yes there.
    ApproveAttach,
    /// Forgets the account's `attach`, which stops it. A computer that this
    /// device replied to then waits for it in vain.
    CancelAttach,

    // --- Credit --- //
    /// Reads the credit history's first page, which `credit_history` then
    /// shows.
    OpenCredits,
    /// Reads the credit history's next page, if it has one.
    MoreCredits,
    /// Reads the credit history again from the top: a day's sum can grow
    /// after a page listed it.
    RefreshCredits,

    // --- Paying --- //
    /// Pays for the plan `by` the card or a wallet, as `credits.payment`
    /// shows: its first month, a restart, or what is due. Once paid, `by`
    /// pays for the plan, and its renewal is on. By card, on Stripe's page;
    /// by a wallet, charged at once. Refused while the plan is paid for:
    /// `set_plan_method` changes what pays next.
    PayPlan {
        by: PayWith,
    },
    /// Buys `cents` USD cents of extra credits `by` the card, a wallet or
    /// an invoice, within the offer's bounds, while the plan is active, as
    /// `credits.payment` shows. Once paid, `by` pays for extra credits.
    BuyCredits {
        cents: i64,
        by: PayWith,
    },
    /// Makes `by` what pays for the plan from its next month on, charging
    /// nothing, while the plan is paid for: a change, which `changing`
    /// shows. The card, while none is saved, is saved on Stripe's page
    /// first, as a payment of purpose `card`. Renewal stays as it was,
    /// but goes on where nothing paid for the plan before.
    SetPlanMethod {
        by: PayWith,
    },
    /// Tries at once to pay what the plan owes, while it is due, by what
    /// pays for it, as `credits.payment` shows: a wallet's charge, Stripe's
    /// charge of the card, or Stripe's page.
    RetryPlan,
    /// Saves a card on Stripe's page, which pays for nothing until picked,
    /// unless the account has nothing else, as `credits.payment` shows,
    /// while none is saved.
    AddCard,
    /// Asks for Stripe's page for the card and the renewal,
    /// `credits.portal`.
    OpenPortal,
    /// Turns the plan's renewal off or on: a change, which `changing`
    /// shows. Turning it on is refused as `nothing_to_resume` unless the
    /// plan is active and what pays for it can: a checkout is the way then.
    SetRenewal {
        renews: bool,
    },
    /// Reads the payment that is ready or charging at once, or the account
    /// if none is, as when the UI's window gains focus again after Stripe's
    /// page; and asks for an `unconfirmed` one again.
    CheckPayment,
    /// Forgets the payment and the portal's page shown, which stops their
    /// reads, but for an `unconfirmed` payment the credit wasn't read since.
    DismissPayment,

    // --- Wallet --- //
    /// Connects a wallet `how` the user chose, as `credits.connect` shows,
    /// in the place of the flow shown, which stops. A new one is a wallet
    /// of its own, unless it `replaces` one, by its id, which it connects
    /// again in its place. Once connected, the flow's `wallet` names it.
    ConnectWallet {
        how: ConnectHow,
        replaces: Option<i64>,
    },
    /// An NWC wallet's page returned to `/connect/nwc/return` with `query`,
    /// its URL's query string: the flow it names, from this page or another,
    /// is completed with the approval it carries.
    WalletReturned {
        query: String,
    },
    /// Forgets the flow shown, which stops its reads. A wallet approved in
    /// it later still connects.
    DismissConnect,
    /// Disconnects wallet `id`, which then pays for nothing: a change,
    /// which `changing` shows. If it paid for the plan, renewal goes off.
    /// One already gone is no error.
    RemoveWallet {
        id: i64,
    },

    // --- Settings and routines --- //
    /// Writes the account's settings. A UI asks before it turns `send` on,
    /// as `settings.send.confirm` words it. While `model_fixed` is `false`,
    /// a UI writes a model picked for a new chat as `model` too. The effort
    /// for new chats stays as it is: `set_new_chat_effort`,
    /// `fix_new_chat_effort` and `unfix_new_chat_effort` change it.
    /// It changes the settings in which it differs from those the views
    /// show, and no other. The change shows at once; a device whose copy of
    /// the log is behind writes it once the copy is up to date.
    SetSettings {
        model: Option<String>,
        model_fixed: bool,
        mode: ApprovalMode,
        send: SendMode,
        memory: bool,
    },
    /// The reasoning effort picked for a new chat, or none for its model's
    /// default: the one that new chats start with from then on, whichever
    /// model they run on, unless the settings' `effort_fixed` is set. That
    /// is judged where the pick is written, so a pick made on a device
    /// whose copy of the log is behind changes nothing if the effort was
    /// fixed meanwhile. The other settings stay as they are. It shows and
    /// is written as `set_settings` is.
    SetNewChatEffort {
        effort: Option<String>,
    },
    /// Sets the reasoning effort that new chats start with, or with none
    /// each model's default, and sets the settings' `effort_fixed`, so that
    /// an effort picked for a new chat leaves it as it is: what Settings
    /// writes. The other settings stay as they are. It shows and is written
    /// as `set_settings` is.
    FixNewChatEffort {
        effort: Option<String>,
    },
    /// Unsets the settings' `effort_fixed` and leaves their `effort` as it
    /// is, so that new chats start with the effort last picked for one
    /// again: Settings' "Last used". It shows and is written as
    /// `set_settings` is.
    UnfixNewChatEffort,
    /// Clears `home`'s memory: each of its notes is gone, for good. It holds
    /// at once, wakes nothing, and starts the home's next new chats.
    ClearMemory {
        home: String,
    },
    /// Adds a note of `text` to `home`'s memory, without the spaces around
    /// it. It holds at once and wakes nothing, as `clear_memory` does, and
    /// leaves the other notes as they are. Refused if `text` is blank, or
    /// if the notes' texts would then hold more than `memory.max_len`
    /// bytes.
    AddMemoryEntry {
        home: String,
        text: String,
    },
    /// Replaces the text of the note `id` of `home`'s memory
    /// (`memory.entries`) with `text`, as `add_memory_entry` takes one.
    /// The note last came up now. Refused if the memory has no such note,
    /// or if its notes' texts would then hold more than `memory.max_len`
    /// bytes, unless the new text is no longer than the old. The text the
    /// note has changes nothing.
    ChangeMemoryEntry {
        home: String,
        id: String,
        text: String,
    },
    /// Removes the note `id` from `home`'s memory, for good. Refused if
    /// the memory has no such note.
    RemoveMemoryEntry {
        home: String,
        id: String,
    },
    /// Sets `field` of what the user set about themselves, and keeps the
    /// other as it is, so that two devices that each change one don't undo
    /// each other. It holds at once, wakes nothing, and every home's next
    /// message follows it. A name over `about.max_name_chars` is refused.
    SetAbout {
        field: AboutField,
    },
    /// Asks `home` to create a routine, or to change routine `id`, which
    /// stays on its home. Its `name` is kept as one line of at most 60
    /// characters, and none if nothing is left. With `auto`, its runs go
    /// ahead without asking, whatever the approval mode.
    SaveRoutine {
        id: Option<String>,
        home: String,
        schedule: ScheduleView,
        prompt: String,
        name: Option<String>,
        /// Where its runs post. None keeps where a routine posts as the
        /// client has it now, which its home may have changed since a form
        /// showed it; a new routine needs one. An `own` chat's name is kept
        /// as the routine's is.
        posts: Option<RoutineChatView>,
        enabled: bool,
        auto: bool,
    },
    /// Asks its home to delete routine `id`.
    DeleteRoutine {
        id: String,
    },
    /// Asks its home to run routine `id` at once, which wakes the home as a
    /// message does. One that is off runs as a try, which counts as no run;
    /// a home from before tries refuses it.
    RunRoutine {
        id: String,
    },

    // --- Connections --- //
    /// Starts connecting the user's mail or calendar, `grants`, at
    /// `provider` on `home`, in the place of the flow there, which it stops.
    /// The home's `connect` shows the flow; a cloud home asleep wakes for it.
    Connect {
        home: String,
        provider: ConnectionProvider,
        grants: Vec<Grant>,
        /// The opening whose connect line started this flow, if any.
        /// Connecting mail starts a first chat only while it still matches.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        opening: Option<DrawnOpening>,
        /// The model picked for that chat alone, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        first_chat_model: Option<String>,
        /// That chat's reasoning effort, as `send`'s `effort` is a new
        /// chat's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        first_chat_effort: Option<String>,
        /// Whether the composer named that effort, as `send`'s
        /// `names_effort`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "uniffi", uniffi(default))]
        first_chat_names_effort: bool,
    },
    /// Forgets the flow that `home`'s `connect` shows, which stops it.
    DismissConnection {
        home: String,
    },
    /// Asks `home` to disconnect `connection`: to revoke its token at the
    /// provider, and forget it.
    Disconnect {
        home: String,
        connection: String,
    },
    /// Starts connecting `target` on `home`, in the place of the flow
    /// there, which it stops: by `token`, an API token the user pasted,
    /// else by a sign-in. The home's `connect` shows the flow; a cloud home
    /// asleep wakes for it.
    ConnectConnector {
        home: String,
        target: ConnectTarget,
        token: Option<Secret>,
    },
    /// Asks `home` to remove `connector`: to revoke its sign-in at the
    /// service, and forget it.
    RemoveConnector {
        home: String,
        connector: String,
    },
    /// Has `home`'s connector `connector` ask again before each call of its
    /// tool `tool`, which the user allowed always. This device writes it,
    /// so that it holds at once, with the home asleep and nothing woken.
    AskAgain {
        home: String,
        connector: String,
        tool: String,
    },

    // --- Files --- //
    /// Lists the folder at `path` on `home`'s computer, which its
    /// `files.folder` then shows: relative to the agent's working directory,
    /// `""` for that directory, or absolute. It goes to the home once its
    /// session is open, and wakes nothing.
    ListFiles {
        home: String,
        path: String,
    },
    /// Reads the file at `path` on `home`'s computer, as `list_files` lists
    /// a folder, which its `files.file` then shows.
    ReadFile {
        home: String,
        path: String,
    },
    /// Saves `text` as the whole of the file that `home`'s `files.file`
    /// shows, at its `path`, if the file is still at `base`, the `version`
    /// that the edit began from; its `save` shows how it goes. It is the
    /// user's act, so a cloud home asleep wakes for it, though one without a
    /// computer is made none. The core keeps the file's line ends and
    /// byte-order mark, which `text` may lack. A text over 1 MiB isn't sent.
    /// Refused while a save of the file is under way, and while the file
    /// loads. If it fails once the file is closed, an error says so.
    SaveFile {
        home: String,
        path: String,
        text: String,
        base: String,
    },
    /// Opens an HTML page beside its chat. Like `read_file`, but a watched
    /// change also replaces the page.
    OpenPage {
        home: String,
        path: String,
    },
    /// The chat's turn ended. Check only the page still open there,
    /// without waking its home or counting as personal activity on Cloud.
    RefreshPage {
        home: String,
        path: String,
    },
    /// Closes the file that `home`'s `files.file` shows.
    CloseFile {
        home: String,
    },
    /// Lists `home`'s Trash, which its `files.trash` then shows, as
    /// `list_files` lists a folder.
    ListTrash {
        home: String,
    },

    // --- Secrets --- //
    /// Asks cloud home `home` to keep secret `name` with `value`, for
    /// `uses`, with `sites`, one per line, for the `request` use: in the
    /// place of any secret of that name. Its `secrets.change` shows how it
    /// goes; a home asleep wakes for it. This device holds `value` only
    /// until it is sent.
    PutSecret {
        home: String,
        name: String,
        value: Secret,
        uses: Vec<SecretUseView>,
        sites: String,
    },
    /// Asks cloud home `home` to use secret `name` for `uses`, with
    /// `sites`, one per line, for the `request` and `page` uses, keeping its
    /// value, as `put_secret` asks to keep one. Only a home whose
    /// `secrets.sets_uses` says so takes it.
    SetSecretUses {
        home: String,
        name: String,
        uses: Vec<SecretUseView>,
        sites: String,
    },
    /// Asks cloud home `home` to delete secret `name`, as `put_secret` asks
    /// to keep one.
    DeleteSecret {
        home: String,
        name: String,
    },
    /// Forgets the change that `home`'s `secrets.change` shows, which, if it
    /// is still to be sent, is then never sent.
    DismissSecretChange {
        home: String,
    },

    // --- Debug --- //
    /// Shows the opening again on a new chat on the home where new chats
    /// go, whether the cloud home or a computer, in a free account's words
    /// if `free`, until a new chat is sent from it. That chat is marked as
    /// the account's first, as one sent from the opening is.
    ShowOpening {
        free: bool,
    },

    // --- Model choice --- //
    // TODO(ai): Remove once the web and app use ChooseModel.
    /// Chooses a TEE model for an idle chat on a home that takes choices.
    SelectModel {
        /// The chat whose control the user pressed.
        chat: String,
        /// The exact TEE model the user chose.
        model: String,
        /// The snapshot from `ChatView::model_selection_seen`.
        seen: String,
    },
    /// Chooses the exact model shown by this chat's model choice control.
    ChooseModel {
        /// The chat whose control the user pressed.
        chat: String,
        /// The exact model the user picked.
        model: String,
        /// The snapshot from the chosen model's option.
        seen: String,
        /// What the user chose on the warning shown for that snapshot.
        warning: ModelChoiceWarning,
    },
    /// Edits one account privacy preference.
    SetPrivacy {
        seen: String,
        change: PrivacyChangeView,
    },
    // --- Shared links --- //
    /// Shares the selected file after the user confirms who can read it.
    ShareFile {
        home: String,
        path: String,
    },
    /// Freezes the displayed branch through the given text message.
    ReviewSnapshot {
        chat: String,
        through: String,
    },
    /// Changes a tick in the review, keeping at least one message selected.
    SelectSnapshotMessage {
        review: String,
        message: String,
        included: bool,
    },
    /// Publishes the exact Markdown of the open review on the person's press.
    ShareSnapshot {
        review: String,
    },
    CloseSnapshot {
        review: String,
    },
    /// Asks the creator to stop the exact copy shown in Shared links.
    StopShare {
        id: Secret,
        revision: u64,
    },
}

/// What the person did about the warning for this choice.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum ModelChoiceWarning {
    /// The person chose the model without confirming a warning.
    None,
    /// The person confirmed the warning.
    Confirmed,
    /// The person confirmed and asked to skip warnings on later choices.
    ConfirmedAndSuppress,
}

/// One privacy preference and its new value.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PrivacyChangeView {
    TeeOnly { value: bool },
    NonTeeMemory { value: bool },
    WarnOnSwitch { value: bool },
    UnlockedModel { value: ModelChoiceView },
}

/// How `connect_wallet` connects a wallet, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectHow {
    /// A Lexe wallet, by LexeConnect: the user opens the flow's link in it,
    /// or scans it.
    Lexe,
    /// `wallet`, by Nostr Wallet Connect: the user approves on its page or
    /// in its app. Only some wallets approve so, as `NwcWallet` says.
    Nwc { wallet: NwcWallet },
    /// The NWC connection string `uri` the user pasted, which came from
    /// `wallet` if they said. It goes to the server, and stays nowhere on
    /// this device.
    Pasted {
        uri: Secret,
        wallet: Option<NwcWallet>,
    },
}

/// One of what the user set about themselves, as `set_about` sets it,
/// tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AboutField {
    /// What the agent calls the user, kept as one line; empty for nothing.
    Name { name: String },
    /// The IANA time zone the agent goes by; `None` for the device's.
    Tz { tz: Option<String> },
}

/// A secret of the user's: a password, a recovery code, a code mailed to
/// them, a pairing code, a wallet's connection string, or a link that
/// whoever opens it could use in the user's place. The core exposes it only
/// where it is used, and its `Debug` shows nothing of it.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(transparent)]
pub struct Secret(String);

#[cfg(feature = "uniffi")]
uniffi::custom_newtype!(Secret, String);

impl Secret {
    pub fn new(secret: impl Into<String>) -> Self {
        Self(secret.into())
    }

    /// The secret, for where it is used.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}
