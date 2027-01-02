//! The view models: what a UI renders, as [`Update`](crate::update::Update)s
//! hand them over. Plain data, so that both bindings take them as they are:
//! ids are lowercase hex strings, times are unix milliseconds, and an enum
//! with data is tagged by its `kind` in JSON.

use std::fmt;

use lexe_bot_core::{
    api::{self, LinkResponse, ModelPrice, ModelsResponse, Renewal},
    enclave::PrivacyLevel,
    ghost::{self, Ghost},
    log::{self, BlobRef, RoutineChat, SameChat},
    order::{Order, Stage},
    pictures::Picture,
    places::{Place, Rating},
    products::Product,
    seal::MAX_BLOB_DATA_LEN,
    session::DiskUse,
    text,
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::{
    config::Pays,
    copies::FileCache,
    credit,
    files::HomeFilesView,
    intent::{PrivacyChangeView, Secret},
    markdown::MdBlock,
    picture::Kind,
    secrets::HomeSecretsView,
    verification::{EnclaveCheckView, VerificationView},
};

pub mod settings;

use self::settings::SettingsOverview;

// --- Session --- //

/// The account on this device, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // One per client, and one an update
pub enum SessionView {
    /// Reading what this device keeps, at start.
    Starting,
    /// No account on this device, so the UI offers sign-up, sign-in and
    /// recovery.
    SignedOut {
        /// Why the last attempt failed, or, with kind `account_deleted` or
        /// `account_reset`, that the account was deleted or reset.
        error: Option<ErrorView>,
        /// A sign-up this device began may have reached the server, its
        /// answer lost: `sign_up` with its password finishes it, whatever
        /// else it says, and `discard_sign_up` forgets it.
        sign_up_unfinished: bool,
        /// Whether this device keeps the account unlocked across restarts,
        /// where its user chooses, as in a browser: `keep_unlocked` switches
        /// it, and a sign-up, sign-in or unlock follows it. None where the
        /// device always does, as the apps.
        keep_unlocked: Option<bool>,
    },
    /// Signing up, signing in, recovering or unlocking.
    Working {
        task: SessionTask,
        step: SessionStep,
        /// The task's steps, in order, of which `step` is one.
        steps: Vec<SessionStep>,
    },
    /// A sign-up or a sign-in by email, waiting for the code mailed to
    /// `email`: `enter_code` sends it, `resend_code` mails another, and
    /// `cancel_code` gives up.
    AwaitingCode {
        task: CodeTask,
        email: String,
        /// The server kept the mail at `/fake/mail` for anyone to read
        /// instead of sending it. The fake, which sends no mail, says so of
        /// each code.
        mail_kept: bool,
        /// Why the last code was refused, as with kind `bad_code`.
        error: Option<ErrorView>,
        /// The flow that the code redeems. With the fields beside it, all
        /// that `resume_code` takes to come back to this step, and none of
        /// them the password.
        flow: Secret,
        /// The sign-up's invite, if it has one.
        invite: Option<String>,
        /// The months of the plan that the invite comps the new account: 0
        /// for none.
        invite_months: u32,
        /// When the last code was mailed. Each works for 10 minutes.
        mailed_at: u64,
        /// The password is asked again, with the code, as after
        /// `resume_code`: `enter_code` and a sign-in's `resend_code` take it.
        password_needed: bool,
    },
    /// A new account's recovery code, shown once. The UI asks the user to
    /// write it down, then sends `recovery_code_saved`.
    RecoveryCode {
        /// The account number, as `1234 567 894`.
        account: String,
        /// The code, in groups of four letters and digits.
        code: Secret,
        /// The email the account signs in with, if it has one.
        email: Option<String>,
    },
    /// Signed in and unlocked.
    Ready { account: AccountView },
    /// Another tab or window on this device has the account open, and one
    /// at a time may. `use_here` asks it to let go, and takes the account
    /// here; natively, where processes can't ask each other, it tries again.
    OpenElsewhere { error: Option<ErrorView> },
    /// What this device keeps couldn't be read, or the client failed on a
    /// bug, so it does nothing. Restarting it, or reloading the page, tries
    /// again.
    Failed {
        error: ErrorView,
        /// What this device keeps can't be read, as a newer build may have
        /// written it: `reset_device` forgets it all, and signs out.
        unreadable: bool,
    },
    /// Signed in, but locked until `unlock` with the password.
    Locked {
        /// The account number, as `1234 567 894`.
        account: String,
        /// Why the last unlock failed.
        error: Option<ErrorView>,
        /// As `signed_out`'s.
        keep_unlocked: Option<bool>,
    },
    /// lexe.bot's servers no longer take this version of the client, so it
    /// does nothing more, and the UI asks the user to update it, in
    /// `message`, the servers' words. Restarting it, or reloading the page,
    /// tries again. What the device keeps stays.
    UpdateRequired { message: String },
}

/// What a mailed code is for, while the session is `awaiting_code`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum CodeTask {
    SignUp,
    SignIn,
}

/// What a session that is `working` works on.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum SessionTask {
    SignUp,
    SignIn,
    Recover,
    Unlock,
    SignOut,
}

impl SessionTask {
    /// The task's steps, in order.
    pub fn steps(self) -> &'static [SessionStep] {
        use SessionStep::*;
        match self {
            Self::SignUp => &[Stretching, Contacting],
            Self::SignIn => &[Contacting, Stretching, Unlocking, Syncing],
            Self::Recover => &[Contacting, Stretching, Syncing],
            Self::Unlock => &[Stretching, Unlocking, Syncing],
            Self::SignOut => &[Clearing],
        }
    }
}

/// How far a `SessionTask` is.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum SessionStep {
    /// Talking to lexe.bot's server.
    Contacting,
    /// Stretching the password, which takes a few seconds on purpose.
    Stretching,
    /// Opening the account's keys.
    Unlocking,
    /// Reading the account's chats.
    Syncing,
    /// Deleting what this device holds of the account.
    Clearing,
}

/// The unlocked account.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct AccountView {
    /// The account number, as `1234 567 894`.
    pub number: String,
    pub email: Option<String>,
    /// The mail provider no longer sends to `email`, after a hard bounce,
    /// a spam complaint or a suppression by hand, so its user should change
    /// it. False without an email.
    pub email_refused: bool,
    /// A `change_password` is under way. A `password_changed` update says
    /// how it ended.
    pub changing_password: bool,
    /// A `delete_account` under way, or why the last was refused.
    pub deletion: Option<AccountDeletion>,
    /// A change of the email under way, or why the last was refused.
    pub email_change: Option<EmailChange>,
    /// The account has no recovery code, as an account made before codes
    /// could be replaced. `replace_recovery_code` makes its first one.
    pub no_recovery_code: bool,
    /// A replacement of the recovery code under way, or why the last was
    /// refused.
    pub recovery_change: Option<RecoveryChange>,
    /// The computer this device adds to the account, from the link that
    /// `lexebot login` showed on it, until cancelled.
    pub attach: Option<AttachState>,
    /// How this device's copy of the account's log stands.
    pub sync: SyncView,
    /// Whether deletes erase, as lexe.bot said when this device last read
    /// the log: false until the sync first reads it. Erasing, a deleted
    /// chat's records and a cleared memory's earlier texts are emptied in
    /// place, in lexe.bot's log and on every device and home, but for
    /// messages that a chat not deleted builds on; the files only they
    /// refer to are deleted. The records of the memory's notes go only with
    /// `erases_entries`. Otherwise a delete only hides. lexe.bot erases
    /// only while it refuses every app, web client and lexebot too old to
    /// read an emptied record.
    pub erases: bool,
    /// Whether clearing a memory or forgetting a note also erases the
    /// note's records, as lexe.bot said at the same read. Never true unless
    /// `erases` is.
    pub erases_entries: bool,
    /// As the `signed_out` session's. Switched off, the device forgets the
    /// seed at once, and the session goes on; on, it keeps it at once.
    pub keep_unlocked: Option<bool>,
    /// How much this device keeps of the files opened on cloud homes, which
    /// open while their home sleeps: `set_file_cache` sets it.
    pub file_cache: FileCache,
    /// Whether the user agreed, on this device since signing in, that what
    /// they send goes to the AI models, as `consent_to_models` does. Until
    /// they have, the iOS app shows nothing else of the account. No other
    /// client reads it.
    pub model_consent: bool,
    /// Whether this client can send feedback: its servers' environment has
    /// a key to seal it to.
    /// Where it can't, a UI offers no "Share feedback".
    pub sends_feedback: bool,
    /// Shared copies from the sealed log, newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub shares: Vec<ShareView>,
}

/// A shared copy the account's device can copy or stop.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ShareView {
    pub id: Secret,
    pub home: String,
    /// Expose only for the person's copy action.
    pub link: Secret,
    pub file_name: String,
    /// Unix milliseconds.
    pub published_at: u64,
    pub revision: u64,
    pub source: Option<ShareSourceView>,
    /// The originating chat of a snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub snapshot_chat: Option<String>,
    /// This device asked the creator to revoke and is waiting for replay.
    pub stopping: bool,
    /// What stopping waits for if the creator is out of reach.
    pub stop_notice: Option<String>,
}

/// The approved tool card from which the person can copy its link.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ShareSourceView {
    pub chat: String,
    pub call: String,
}

/// The frozen selection and exact Markdown being reviewed for publication.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SnapshotReviewView {
    pub id: String,
    pub messages: Vec<SnapshotMessageView>,
    pub text: String,
    pub status: SnapshotStatus,
}

/// One eligible message in the snapshot's selection.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SnapshotMessageView {
    pub id: String,
    pub speaker: String,
    pub excerpt: String,
    pub included: bool,
}

/// Publication of the snapshot currently in review.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SnapshotStatus {
    Reviewing,
    Sharing,
    /// The copy is in `AccountView::shares`.
    Shared {
        id: Secret,
    },
    Failed {
        why: String,
    },
}

/// The last Files share this device asked the home to make.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileShareView {
    Sharing {
        path: String,
    },
    /// The copy can now be read from `AccountView::shares`.
    Shared {
        path: String,
        id: Secret,
    },
    Failed {
        path: String,
        why: String,
    },
}

/// Where a `delete_account` is, tagged by its `kind`. Once it is done, the
/// session is `signed_out`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AccountDeletion {
    /// Stretching the password, which takes a few seconds on purpose.
    Stretching,
    /// Once lexe.bot takes the password, having each home disconnect its
    /// connections to the user's mail, calendar and files, for up to a minute.
    /// Once the account is deleted, the notice names each that wasn't
    /// revoked, with where to take its access away.
    Disconnecting,
    /// Asking lexe.bot to delete the account.
    Deleting,
    /// Refused, or unanswered, so the account is as it was. Asking again
    /// is safe: an account already deleted counts as done.
    Refused { error: ErrorView },
}

/// Where a change of the account's email is, tagged by its `kind`. Once
/// it is done, the account's `email` shows the new one, or none.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EmailChange {
    /// Asking lexe.bot to mail a code to the new email.
    Sending,
    /// Waiting for the code mailed to `email`, which `confirm_email` sends.
    AwaitingCode {
        email: String,
        /// The server kept the mail at `/fake/mail` for anyone to read
        /// instead of sending it. The fake, which sends no mail, says so of
        /// each code.
        mail_kept: bool,
        /// Why the last code or password was refused, as with kind
        /// `bad_code` or `bad_login`.
        error: Option<ErrorView>,
    },
    /// Asking lexe.bot to take the code.
    Confirming,
    /// Asking lexe.bot to remove the email.
    Removing,
    /// Refused, or unanswered, so the email is as it was.
    Refused { error: ErrorView },
}

/// Where a replacement of the account's recovery code is, tagged by its
/// `kind`. The old code works until lexe.bot takes the new one, which only
/// `recovery_code_saved` sends.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecoveryChange {
    /// Stretching the password, to check it here.
    Stretching,
    /// The new code, to write down, which `recovery_code_saved` sends and
    /// `cancel_recovery_code` drops. `error` says why the last send failed.
    /// `maybe_taken` says that a send of it went unanswered, so lexe.bot may
    /// have taken it, and the old code may no longer work.
    Showing {
        code: Secret,
        error: Option<ErrorView>,
        maybe_taken: bool,
    },
    /// Sending the new code.
    Sending { code: Secret },
    /// No code was made, for the reason `error` gives, such as a wrong
    /// password.
    Refused { error: ErrorView },
}

/// Where adding a computer stands, tagged by its `kind`: from `opening` to
/// `asking`, `waiting`, `adding` and `added`, or to an end that adds
/// nothing.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttachState {
    /// Reading what the computer asks, once the account follows the log.
    Opening,
    /// The computer asks to be added as `name`, which `approve_attach`
    /// does.
    Asking { name: String },
    /// This device replied, and the computer's user checks the account's
    /// number there and types yes.
    Waiting { name: String },
    /// The computer's user typed yes, and this device adds it.
    Adding { name: String },
    /// The computer is a home of the account, paired with this device.
    Added { name: String },
    /// The computer's user didn't type yes, so nothing was added.
    Declined,
    /// The link isn't valid, or it ran out.
    Expired,
    /// The computer wasn't added, as `error` says: lexe.bot's limit on
    /// computers above all.
    Failed { error: ErrorView },
}

/// How this device's copy of the account's log stands.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SyncView {
    pub state: SyncState,
    /// No sync of this device has yet reached the account's log's end, so
    /// the list of chats holds only those it asked for since unlock, until
    /// the sync is live.
    pub first_sync: bool,
    /// Records that the server withheld, which their writers' counts
    /// skipping show: what the chats may be missing.
    pub withheld: u64,
    /// Records in the log that their writers didn't sign, which nothing
    /// shows.
    pub forged: u64,
}

/// Where this device's copy of the log is, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SyncState {
    /// Reaching the server.
    Connecting,
    /// Up to date, and taking each record as the server appends it.
    Live,
    /// The server can't be reached: the chats are as of the last sync, and
    /// the client tries again.
    Offline { error: ErrorView },
    /// The server's log is shorter than this device's copy, or differs from
    /// it. The client keeps its copy, and reads and sends nothing more.
    Refused { error: ErrorView },
}

/// A model a user may choose, for a chat or as the default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ModelView {
    /// What `send` and `set_model` take, e.g. `glm-5.3`.
    pub id: String,
    /// What a UI shows, e.g. `GLM 5.3`.
    pub name: String,
    /// A chat runs on it unless it or the settings name another that the
    /// server lists.
    pub default: bool,
    /// Its cost against the cheapest model, which is 1, for a turn of three
    /// parts input to one part output at list prices. `None` if it has no
    /// price, or fewer than two models have one, or the cheapest is free.
    pub relative_cost: Option<f64>,
    /// What a turn on it is charged. `None` if the server gives no price.
    pub price: Option<ModelPriceView>,
    /// It sees the images a message attaches. One that doesn't is given each
    /// image's file alone, which a composer says.
    pub sees_images: bool,
    /// On the free tier, whose homes run one model alone, what a picker
    /// shows of each other model, which can't be picked: `With a plan`.
    /// `None` for a model the account's homes run.
    pub with_plan: Option<String>,
    /// The reasoning efforts it takes, in the provider's order, e.g. `low`,
    /// `high`, `max`; empty for a model that takes none, where a UI shows no
    /// effort to pick.
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub efforts: Vec<String>,
    /// Who besides the user can read a chat's words on this model. A home
    /// whose own level is `unchecked` ([`HomeView::level`]) sends the words
    /// to every model unchecked.
    pub level: PrivacyLevelView,
}

/// Who besides the user can read a chat's words, as [`PrivacyLevel`] says.
/// A UI shows a closed lock for `tee` and an open lock for the others.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum PrivacyLevelView {
    /// Only enclaves the home checked.
    Tee,
    /// A host outside any enclave, which promises to keep nothing.
    Zdr,
    /// Wherever the home was told to send them, with nothing checked.
    Unchecked,
}

impl PrivacyLevelView {
    pub(crate) fn of(level: PrivacyLevel) -> Self {
        match level {
            PrivacyLevel::Tee => Self::Tee,
            PrivacyLevel::Zdr => Self::Zdr,
            PrivacyLevel::Unchecked => Self::Unchecked,
        }
    }
}

impl From<PrivacyLevelView> for PrivacyLevel {
    fn from(level: PrivacyLevelView) -> Self {
        match level {
            PrivacyLevelView::Tee => Self::Tee,
            PrivacyLevelView::Zdr => Self::Zdr,
            PrivacyLevelView::Unchecked => Self::Unchecked,
        }
    }
}

impl ModelView {
    /// The models `response` lists, each with its cost against the
    /// cheapest's: the one place a client works that out.
    pub(crate) fn list(response: ModelsResponse) -> Vec<Self> {
        let ModelsResponse {
            models, default, ..
        } = response;
        let turns = models
            .iter()
            .map(|model| model.list_price.as_ref().map(Self::turn))
            .collect::<Vec<_>>();

        // A cost is against the cheapest of at least two, unless it's free.
        let priced = turns.iter().flatten().copied();
        let cheapest = priced
            .clone()
            .min()
            .filter(|&cheapest| cheapest > 0 && priced.count() > 1);

        let views = models.into_iter().zip(turns).map(|(model, turn)| Self {
            default: model.id == default,
            id: model.id.0,
            name: model.name,
            relative_cost: turn
                .zip(cheapest)
                .map(|(turn, cheapest)| turn as f64 / cheapest as f64),
            price: model.price.as_ref().map(ModelPriceView::of),
            sees_images: model.sees_images,
            with_plan: None,
            efforts: model.efforts.into_iter().map(|e| e.0).collect(),
            level: PrivacyLevelView::of(model.level),
        });
        views.collect()
    }

    /// What a turn of three parts input to one part output costs at
    /// `price`, a million tokens being one part.
    fn turn(price: &ModelPrice) -> u128 {
        3 * u128::from(price.input_micro) + u128::from(price.output_micro)
    }
}

/// A model's prices as a UI's table of them shows them: what lexe.bot
/// charges, in credits, for each kind of text.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ModelPriceView {
    /// Text the model sees for the first time: input.
    pub reads: PriceView,
    /// Text the model read recently, from its provider's cache: cached
    /// input, or where the provider lists no price for that, input, the one
    /// price it lists for what the model reads.
    pub recent: PriceView,
    /// Its reply, and its thinking before it: output.
    pub writes: PriceView,
}

impl ModelPriceView {
    fn of(price: &ModelPrice) -> Self {
        let recent = price.cached_input_micro.unwrap_or(price.input_micro);
        Self {
            reads: PriceView::of(price.input_micro),
            recent: PriceView::of(recent),
            writes: PriceView::of(price.output_micro),
        }
    }
}

/// A price in credits, in a table's two units.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PriceView {
    /// Per 1,000 words, an approximation, rounded to the nearest: `3.0`,
    /// `12.1`, and under 0.1 to two decimals, `0.02`.
    pub per_words: String,
    /// Per million tokens, in whole credits, rounded up: `2,175`.
    pub per_tokens: String,
}

impl PriceView {
    /// `micro` USD micro-dollars per million tokens.
    fn of(micro: u64) -> Self {
        Self {
            per_words: credit::per_words(micro),
            per_tokens: credit::per_tokens(micro),
        }
    }
}

/// The account's settings, which its homes follow.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SettingsView {
    /// The model the settings name for chats; `None` for the default.
    pub model: Option<String>,
    /// Whether `model` stays as it is when the user picks another model for
    /// a new chat. While `false`, as an account starts, a UI writes that
    /// pick as `model`, so that new chats start on the model last picked
    /// for one.
    pub model_fixed: bool,
    /// The model a new chat runs on unless one is picked for it: on the
    /// free tier, the one its homes run; else `model` while the server
    /// lists it, else the default. `None` while the client lists none.
    pub new_chat_model: Option<String>,
    /// The reasoning effort the settings name for new chats, which `model`
    /// may not take; `None` for each model's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub effort: Option<String>,
    /// Whether `effort` stays as it is when the user picks another effort
    /// for a new chat, as `model_fixed` says of `model`. While `false`, as
    /// an account starts, `set_new_chat_effort` writes that pick as
    /// `effort`, so that new chats start with the effort last picked for
    /// one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub effort_fixed: bool,
    /// The effort a new chat runs with unless it picks a model or an effort:
    /// `effort` if `new_chat_model` takes it, else `None`, its default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub new_chat_effort: Option<String>,
    pub mode: ApprovalMode,
    pub send: SendView,
    /// Whether a new chat starts with its home's memory, and the agent may
    /// change it. Off, each home's memory stays as it is, and the user may
    /// still edit or clear it.
    pub memory: bool,
    /// No sync of this device has reached the account's log's end since it
    /// unlocked, so these settings may be older than the account's, or
    /// none. A UI shows no effort for a new chat until then, and lets
    /// nobody pick one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub loading: bool,
    /// This device changed a setting, and the log doesn't have the change
    /// yet, as this device reads it: the change is kept until the device's
    /// copy of the log is up to date, or its record is on its way. The
    /// settings show it already. A UI lets nobody pick a new chat's effort
    /// meanwhile.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub pending: bool,
    /// What the user set about themselves, which every home's agent goes
    /// by.
    pub about: AboutView,
    /// The copy of the cloud home's key that lets lexe.cloud wake it with
    /// nobody present, on the key host lexe.cloud's key service offers now.
    pub deposit: DepositView,
    /// Copies on key hosts that can no longer be reached, which nobody can
    /// withdraw: each lives until it expires.
    pub earlier_deposits: Vec<EarlierDepositView>,
    /// What this device checked of the hosts that the cloud home's key
    /// goes to.
    pub verification: VerificationView,
    /// This build's version, which Settings show at their foot, as
    /// `lexe.bot 0.1.2`.
    pub version: String,
    /// Account privacy preferences and this device's edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub privacy: Option<PrivacyView>,
    /// Ordered Settings cards and attention items, with the ready account's
    /// other views. Absent in older snapshots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub overview: Option<SettingsOverview>,
}

/// Account privacy as read in the log, with this device's pending edits.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PrivacyView {
    pub tee_only: bool,
    pub non_tee_memory: bool,
    pub warn_on_switch: bool,
    pub unlocked_model: ModelChoiceView,
    pub locked_model: Option<String>,
    pub locked_model_fixed: bool,
    /// Whether a non-TEE model may read or change memory.
    pub non_tee_memory_allowed: bool,
    /// The values to show in Settings, including this device's queued edits.
    pub asked: PrivacyValuesView,
    /// Restrictions apply as soon as they are queued. Grants wait for the log.
    pub in_force: PrivacyRestrictionsView,
    /// Pass this revision unchanged to `set_privacy`.
    pub seen: String,
    pub last_edit: Option<PrivacyEditView>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PrivacyValuesView {
    pub tee_only: bool,
    pub non_tee_memory: bool,
    pub warn_on_switch: bool,
    pub unlocked_model: ModelChoiceView,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PrivacyRestrictionsView {
    pub tee_only: bool,
    pub warn_on_switch: bool,
    /// Access waits for the log and stops as soon as either privacy setting
    /// bars it.
    pub non_tee_memory_allowed: bool,
}

/// An account's remembered model choice while its TEE lock is off.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModelChoiceView {
    Unset,
    LastUsed { model: String },
    Fixed { model: String },
}

/// This device's most recent privacy edit and what became of it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PrivacyEditView {
    pub change: PrivacyChangeView,
    pub outcome: PrivacyEditOutcome,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PrivacyEditOutcome {
    /// The device has queued the edit and has yet to read it in the log.
    Pending,
    /// The log applied the edit.
    Done,
    /// The log counted the edit but a newer revision displaced its grant.
    Changed,
}

/// What the user set about themselves, which every home's agent goes by,
/// in every chat: the account's, which `set_about` changes, and the agent
/// too, with its `set_about_user` tool.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct AboutView {
    /// What the agent calls the user, on one line; `None` for nothing.
    pub name: Option<String>,
    /// The most characters `name` may hold: `set_about` refuses a longer
    /// one.
    pub max_name_chars: u32,
    /// The IANA time zone the agent goes by; `None` for that of the device
    /// the user writes from.
    pub tz: Option<String>,
    /// Who last changed the name, and when; `None` until someone does.
    pub name_changed: Option<ChangeView>,
    /// Who last changed the time zone, and when; `None` until someone does.
    pub tz_changed: Option<ChangeView>,
}

/// The cloud home's key with lexe.cloud's key service, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DepositView {
    /// The account has no cloud home, so there is no key to leave. A UI
    /// says nothing.
    NoCloudHome,
    /// The key host offered now holds a copy until `expires_at`, in unix
    /// seconds.
    Kept { expires_at: u64 },
    /// With no copy, a check runs that doesn't know yet whether this device
    /// saw the cloud home's disk open, so whether it may leave one. A UI
    /// says nothing yet.
    Checking,
    /// This device is depositing it, or wakes the cloud home whose disk it
    /// never saw open, to deposit it once the disk opens.
    Working,
    /// The key host offered now holds no copy.
    NotKept { reason: NotKeptReason },
}

/// Why the key host offered now holds no copy, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NotKeptReason {
    /// This device never saw the cloud home's disk open, which it must
    /// before it deposits.
    NeverOpened,
    /// This device's last try failed.
    Failed { error: ErrorView },
    /// No device has deposited it yet: this one does at its next check.
    Waiting,
}

/// A copy on a key host that can no longer be reached.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct EarlierDepositView {
    /// When it expires, in unix seconds.
    pub expires_at: u64,
}

/// Which tool calls wait for the user's approval.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum ApprovalMode {
    /// Calls that change something wait.
    Ask,
    /// Calls run without asking.
    Auto,
}

/// Whether the agent sends mail and invites people to events without
/// asking, with the words a UI shows for it beside the approval mode.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SendView {
    pub mode: SendMode,
    pub label: String,
    /// What it does, set to `mode`.
    pub detail: String,
    /// What the agent may do with the user's mail once it is connected, set
    /// to `mode`, which a UI shows where it offers to connect mail. Where a
    /// send may go unasked, it says so, and where the user has the agent
    /// ask.
    pub mail: String,
    /// What a UI asks before it turns it on, as for an act that can't be
    /// undone. Turning it off asks nothing.
    pub confirm: ConfirmView,
}

/// Whether the agent's calls that reach other people, a mail it sends or
/// an event that involves them, wait for the user's signed approval.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum SendMode {
    /// They wait, in every mode.
    Ask,
    /// They go ahead without asking where the rest does: in `auto` mode,
    /// and in a run or a try of a routine with `auto`.
    Auto,
}

/// What a UI asks before an act that can't be undone.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ConfirmView {
    pub title: String,
    pub body: String,
    /// The label of the act.
    pub action: String,
}

impl SendView {
    /// The setting at `mode`, in the words that are true beside the
    /// approval mode `approval`.
    pub(crate) fn new(mode: SendMode, approval: ApprovalMode) -> Self {
        let detail = match (mode, approval) {
            (SendMode::Ask, _) =>
                "The agent asks before it sends a mail or invites people to \
                 an event, even when it asks before nothing else.",
            // A chat asks before every change, so only a routine sends
            // unasked.
            (SendMode::Auto, ApprovalMode::Ask) =>
                "The agent still asks in a chat, as it asks before every \
                 change. A routine that goes ahead without asking sends mail \
                 and invites people without showing you first.",
            (SendMode::Auto, ApprovalMode::Auto) =>
                "The agent sends mail from your address and invites people \
                 to events without showing you first.",
        };
        let can = "The agent can read your mail and write drafts";
        // The section of Settings that each UI has the setting in.
        let there = "change this under \"Agent\" in Settings";
        let mail = match (mode, approval) {
            (SendMode::Ask, _) =>
                format!("{can}, and always asks before it sends any mail."),
            (SendMode::Auto, ApprovalMode::Ask) => format!(
                "{can}. It asks before it sends mail in a chat, but not in \
                 a routine that goes ahead without asking. To have it always \
                 ask, {there}."
            ),
            (SendMode::Auto, ApprovalMode::Auto) => format!(
                "{can}, and sends mail without asking you first. To have it \
                 ask, {there}."
            ),
        };
        Self {
            mode,
            label: "Before the agent sends mail or invites people".to_owned(),
            detail: detail.to_owned(),
            mail,
            confirm: ConfirmView {
                title: "Send without asking?".to_owned(),
                body: "The agent will send mail from your address and invite \
                       people to events without showing you first. A mail \
                       you receive can be written to trick the agent into \
                       sending something you wouldn't, such as your own mail \
                       to a stranger. A sent mail can't be taken back."
                    .to_owned(),
                action: "Send without asking".to_owned(),
            },
        }
    }
}

/// A prompt that a home runs on a schedule.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct RoutineView {
    pub id: String,
    /// The home that runs it.
    pub home: String,
    pub schedule: ScheduleView,
    pub prompt: String,
    /// What the person calls it, if it has a name.
    pub name: Option<String>,
    /// Where its runs post.
    pub posts: RoutineChatView,
    /// The chat it posted to was deleted, so its next run makes another,
    /// as `posts` says.
    pub chat_deleted: bool,
    pub enabled: bool,
    /// It runs once, and has run, so it won't again: it waits for no
    /// device, and its row shows when it ran, not a switch.
    pub done: bool,
    /// Its runs go ahead without asking, whatever the approval mode.
    pub auto: bool,
    /// Changed by this or another device, and not yet by its home.
    pub pending: bool,
    /// Asked to run now, by this or another device, and not yet run by its
    /// home.
    pub running: bool,
    /// When it last ran, in unix milliseconds.
    pub last_run: Option<u64>,
    /// Its run or a try of it, while it waits for the user to answer an
    /// approval.
    pub waiting: Option<WaitingView>,
    /// For a routine that runs once, what becomes of it if its time passed
    /// and it never ran.
    pub missed: Option<MissedView>,
    /// Its home's alarm found lexe.cloud keeping no copy of the cloud home's
    /// key, or the cloud home never opened, or it has no computer, so the
    /// routine waits for a device to connect.
    pub waits_for_device: bool,
}

/// Where a routine's runs post, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoutineChatView {
    /// Each in a new chat.
    Fresh,
    /// All in chat `id`, which a first sync may not have listed yet.
    Chat { id: String },
    /// All in one chat of its own, which its next run makes, titled `name`
    /// if given.
    Own { name: Option<String> },
}

impl From<RoutineChat> for RoutineChatView {
    fn from(posts: RoutineChat) -> Self {
        match posts {
            RoutineChat::Fresh => Self::Fresh,
            RoutineChat::Same(SameChat::Existing(chat)) => Self::Chat {
                id: chat.to_string(),
            },
            RoutineChat::Same(SameChat::New(name)) => Self::Own { name },
        }
    }
}

/// A routine's run, or a try of it, that waits for the user to answer an
/// approval.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct WaitingView {
    /// The chat it waits in.
    pub chat: String,
    /// Since when, in unix milliseconds: the time of the call it waits at.
    pub since: u64,
}

/// What becomes of a routine that runs once, whose time `at`, in unix
/// milliseconds, passed and that never ran, tagged by its `kind`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MissedView {
    /// It is off, so it won't run.
    WontRun { at: u64 },
}

/// When a routine runs, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScheduleView {
    /// Once, at unix milliseconds `at`.
    At { at: u64 },
    /// Whenever the cron expression `expr` matches in time zone `tz`, an
    /// IANA name such as `Europe/Berlin`.
    Cron { expr: String, tz: String },
    /// A schedule this version doesn't know, which it can't save.
    Unknown,
}

/// Something that failed, for the user.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ErrorView {
    pub kind: ErrorKind,
    /// What to tell the user.
    pub message: String,
}

impl ErrorView {
    pub(crate) fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// An act refused, as its home halted, in the words of `halt`.
    pub(crate) fn halted(halt: &HaltView) -> Self {
        let HaltView { title, body, .. } = halt;
        Self::new(ErrorKind::Other, format!("{title}. {body}"))
    }

    /// A request refused, as this device isn't paired with its home, `name`.
    pub(crate) fn unpaired(name: &str) -> Self {
        let message = format!("Pair this device with {name} first.");
        Self::new(ErrorKind::Other, message)
    }

    /// A computer asked to be added by a `lexebot` too old to take its
    /// home's keys.
    pub(crate) fn lexebot_outdated() -> Self {
        let message = "Update lexebot on that computer, then try again.";
        Self::new(ErrorKind::Other, message)
    }

    /// Why the session ended: lexe.bot said its account was deleted.
    pub(crate) fn account_deleted() -> Self {
        Self::new(ErrorKind::AccountDeleted, "This account was deleted.")
    }

    /// Why the session ended: this device deleted its account. Names each
    /// connection `unrevoked`, by its address, with where the user takes
    /// lexe.bot's access to it away, if known.
    pub(crate) fn account_deleted_here(
        unrevoked: &[(String, Option<String>)],
    ) -> Self {
        let mut message = "Your account was deleted.".to_owned();
        if !unrevoked.is_empty() {
            let places = unrevoked
                .iter()
                .map(|(address, at)| {
                    let at = at.as_deref().unwrap_or("its provider");
                    format!("from {address} at {at}")
                })
                .collect::<Vec<_>>()
                .join(", and ");
            message.push_str(&format!(
                " Take lexe.bot's access away yourself, {places}."
            ));
        }
        Self::new(ErrorKind::AccountDeleted, message)
    }

    /// Why the session ended: lexe.bot said its account was reset, at
    /// `reset_at` if it said when.
    pub(crate) fn account_reset(reset_at: Option<u64>) -> Self {
        let reset = Self::reset_on(reset_at);
        let message =
            format!("{reset}. Sign in with the account's new password.");
        Self::new(ErrorKind::AccountReset, message)
    }

    /// Why the session ended: the password was changed since this device
    /// signed in.
    pub(crate) fn password_changed() -> Self {
        let message = "Your password was changed. Sign in with the new \
                       password.";
        Self::new(ErrorKind::PasswordChanged, message)
    }

    /// lexe.bot has no account with this device's account key, as when its
    /// data was wiped, or restored from before the account was made. The
    /// device stays signed in, with all it keeps, until the user signs out.
    pub(crate) fn account_unknown() -> Self {
        let message = "lexe.bot doesn't have this account any more. Sign out \
                       to use another account.";
        Self::new(ErrorKind::Other, message)
    }

    /// A new recovery code whose send failed, as `error` says why. Unless
    /// `maybe_taken`, lexe.bot refused it, so the old code still works.
    pub(crate) fn recovery_code_unsent(
        error: ErrorView,
        maybe_taken: bool,
    ) -> Self {
        let why = error.message.trim_end_matches('.');
        let then = match maybe_taken {
            false => "The old code works until lexe.bot saves the new code",
            true =>
                "lexe.bot may have saved the new code already, so keep the \
                 new code",
        };
        Self::new(error.kind, format!("{why}. {then}."))
    }

    /// "This account was reset on" and the date, if `reset_at` says when.
    fn reset_on(reset_at: Option<u64>) -> String {
        match reset_at {
            Some(at) => {
                let date = Self::date(at);
                format!("This account was reset on {date}")
            }
            None => "This account was reset".to_owned(),
        }
    }

    /// The day `secs`, in unix seconds, falls on in UTC, as lexe.bot's mails
    /// write it: "December 30, 2026".
    fn date(secs: u64) -> String {
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let (year, month, day) = utc_date(secs);
        let month = MONTHS[month as usize - 1];
        format!("{month} {day}, {year}")
    }

    /// A sign-in refused, by email if `by_email`, else by account number:
    /// no account has the name, or the password isn't its, which lexe.bot
    /// doesn't tell apart.
    pub(crate) fn bad_login(by_email: bool) -> Self {
        let message = match by_email {
            true => "Wrong email or password",
            false => "Wrong account number or password",
        };
        Self::new(ErrorKind::BadLogin, message)
    }

    /// `server` can't be reached, so what failed is the user's to try again.
    pub(crate) fn unreachable(server: impl fmt::Display) -> Self {
        let message = format!("Can't reach {server}. Try again.");
        Self::new(ErrorKind::Network, message)
    }

    /// `server` can't be reached, and the client tries again itself.
    pub(crate) fn unreachable_retrying(server: impl fmt::Display) -> Self {
        let message = format!("Can't reach {server}. Trying again.");
        Self::new(ErrorKind::Network, message)
    }

    /// A mailed code refused: wrong, expired or used.
    pub(crate) fn bad_code() -> Self {
        Self::new(ErrorKind::BadCode, "That code is wrong or has expired.")
    }

    /// A pairing code refused: wrong, or past its 5 minutes.
    pub(crate) fn wrong_pairing_code() -> Self {
        let message = "That code is wrong or has expired. Run lexebot pair \
                       again for a new code.";
        Self::new(ErrorKind::Other, message)
    }

    /// An email refused, as another account signs in with it.
    pub(crate) fn email_taken() -> Self {
        let message = "Another account already uses that email";
        Self::new(ErrorKind::Email, message)
    }

    /// A deletion of the account refused while a payment is under way.
    pub(crate) fn payment_pending() -> Self {
        let message = "A payment is under way. Try again in a few minutes.";
        Self::new(ErrorKind::Other, message)
    }

    /// A wake failed, as lexe.cloud gave up on the new host it booted for
    /// the cloud home.
    pub(crate) fn host_never_started() -> Self {
        let message = "Cloud's new server failed to start. Try again.";
        Self::new(ErrorKind::Other, message)
    }

    /// A wake failed, as the cloud home's host took none of its provisions.
    pub(crate) fn cloud_not_started() -> Self {
        Self::new(ErrorKind::Other, "Cloud didn't start. Try again.")
    }

    /// A wake failed, as no host has room for the cloud home, which waiting
    /// helps.
    pub(crate) fn no_host_room() -> Self {
        let message =
            "No server has room for Cloud now. Try again in a few minutes.";
        Self::new(ErrorKind::Other, message)
    }

    /// The cloud home's host failed to start `lexebot`, with `message`.
    pub(crate) fn start_failed(message: &str) -> Self {
        let message = format!(
            "Cloud failed to start, with this error from Cloud's server: \
             {message}"
        );
        Self::new(ErrorKind::Other, message)
    }

    /// The account, whose credit is `balance_micro` and whose free tier's
    /// day is `free`, can spend nothing, for `why` if known, so its homes
    /// neither start nor answer. As [`WhyOut::message`] says it, by where
    /// the user `pays`.
    pub(crate) fn no_credit(
        why: Option<WhyOut>,
        balance_micro: i64,
        free: Option<&api::FreeStatus>,
        pays: Pays,
    ) -> Self {
        let why = why.unwrap_or(WhyOut::Unknown);
        let message = why.message(balance_micro, free, pays);
        Self::new(ErrorKind::NoCredit, message)
    }

    /// The file `name` is larger than a message may carry. The limit is in
    /// decimal megabytes, as the UIs give a file's size.
    pub(crate) fn too_large(name: &str) -> Self {
        let mb = MAX_BLOB_DATA_LEN / 1_000_000;
        Self::new(ErrorKind::TooLarge, format!("{name} is over {mb} MB."))
    }

    /// A message with more files than one may carry.
    pub(crate) fn too_many_files() -> Self {
        Self::new(ErrorKind::TooLarge, log::too_many_files())
    }

    /// An upload refused, as the account's files fill its storage. Starting
    /// the plan makes room if `plan_helps`.
    pub(crate) fn storage_full(plan_helps: bool) -> Self {
        let message = if plan_helps {
            "This account has no room for more files. Start the plan for \
             more room, or remove this file."
        } else {
            "This account has no room for more files. Remove this file to \
             send the message."
        };
        Self::new(ErrorKind::StorageFull, message)
    }

    /// A home's session refused for the server's limit, which the person
    /// can do nothing about.
    pub(crate) fn server_busy() -> Self {
        let message = "lexe.bot's server is busy right now";
        Self::new(ErrorKind::RateLimited, message)
    }

    /// A call refused, as no account is unlocked here.
    pub(crate) fn locked() -> Self {
        Self::new(ErrorKind::Other, "The account is locked or signed out.")
    }
}

/// The day `secs`, in unix seconds, falls on in UTC: its year, month from 1,
/// and day.
pub(crate) fn utc_date(secs: u64) -> (u64, u64, u64) {
    // Howard Hinnant's `civil_from_days`, whose years start in March, so
    // that a leap day ends one, in eras of 400 years from year 0.
    let days = secs / 86_400 + 719_468;
    let (era, doe) = (days / 146_097, days % 146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = (mp + 2) % 12 + 1;
    let year = era * 400 + yoe + u64::from(month < 3);
    (year, month, day)
}

/// `text` on one line: each run of white space, and of the chars in
/// `spaces`, one space, with no space at either end. Control characters
/// drop out, and so do the bidi controls that can make it read backwards.
pub(crate) fn one_line(text: &str, spaces: &[char]) -> String {
    let spaced = text
        .chars()
        .filter_map(|c| match c {
            c if c.is_whitespace() || spaces.contains(&c) => Some(' '),
            c if c.is_control() || text::reorders(c) => None,
            c => Some(c),
        })
        .collect::<String>();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What an `ErrorView` is about, so a UI can put it by the right field.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// A new password breaks the rules: too short, too long, or too weak.
    Password,
    /// What a sign-in names is neither a 10-digit account number nor an
    /// email, or is a number whose check digit shows a typo.
    AccountNumber,
    /// Not a recovery code, or one that no account has.
    RecoveryCode,
    /// The account's number or email, or the password, is wrong.
    BadLogin,
    /// A mailed code that is wrong, expired or used.
    BadCode,
    /// Not an email, or one that another account signs in with.
    Email,
    /// A server's address that is empty, has no host, or has a user name or
    /// password in it.
    ServerAddress,
    /// Too many attempts; try again later.
    RateLimited,
    /// Signing up needs an invite, and this one is wrong or used.
    Invite,
    /// The account can spend nothing, so paying helps and trying again
    /// doesn't.
    NoCredit,
    /// The account was deleted, here or on another device. As why a session
    /// signed out, it is a notice, not a failure.
    AccountDeleted,
    /// The account was reset, by a link mailed to its address, since this
    /// device signed in. As why a session signed out, it is a notice, not a
    /// failure.
    AccountReset,
    /// The account's password was changed since this device signed in, or
    /// last changed it. As why a session signed out, it is a notice, not a
    /// failure.
    PasswordChanged,
    /// A mailed link that is unknown, expired or used: the sign-in page can
    /// mail another.
    LinkGone,
    /// Renewal can't resume, as nothing can pay for the plan: a checkout
    /// pays, or saves a card.
    NothingToResume,
    /// Signing up needs no invite, so there is no waiting list: the sign-up
    /// form is the way in.
    SignupOpen,
    /// A file larger than a message may carry, or more files than it may.
    TooLarge,
    /// The account's files fill its storage, so it keeps no more.
    StorageFull,
    /// The server or the network failed.
    Network,
    /// Anything else.
    Other,
}

// --- The waiting list --- //

/// Whether signing up needs an invite.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum SignupPolicy {
    /// Anyone may sign up.
    Open,
    /// Signing up needs an invite code; without one, an address may join
    /// the waiting list.
    InviteOnly,
}

// --- Mailed links --- //

/// What a link mailed to reset an account does, for its page to show before
/// it is used.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct LinkView {
    pub purpose: LinkPurpose,
    /// The account's number, as `1234 567 894`.
    pub account: String,
    /// When the link stops working, in unix seconds.
    pub expires_at: u64,
    /// For a `stop_renewal` link: the plan's renewal now.
    pub renewal: Option<RenewalView>,
}

/// What a mailed link does.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum LinkPurpose {
    /// Resets the account, by `reset`.
    Reset,
    /// Stops the plan's renewal, by `stop_renewal`.
    StopRenewal,
}

/// Whether an account's plan renews, and until when it is paid for.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct RenewalView {
    /// False also for an account that never had a plan: nothing renews.
    pub renews: bool,
    /// When the months paid for end, in unix seconds, if the account has
    /// had a plan.
    pub paid_until: Option<u64>,
}

impl SignupPolicy {
    pub(crate) fn of(policy: api::SignupPolicy) -> Self {
        match policy.invite_required {
            true => Self::InviteOnly,
            false => Self::Open,
        }
    }
}

impl LinkView {
    pub(crate) fn of(link: LinkResponse) -> Self {
        Self {
            purpose: match link.purpose {
                api::LinkPurpose::Reset => LinkPurpose::Reset,
                api::LinkPurpose::StopRenewal => LinkPurpose::StopRenewal,
            },
            account: link.account.to_string(),
            expires_at: link.expires_at,
            renewal: link.renewal.map(RenewalView::of),
        }
    }
}

impl RenewalView {
    pub(crate) fn of(renewal: Renewal) -> Self {
        Self {
            renews: renewal.renews,
            paid_until: renewal.paid_until,
        }
    }
}

// --- Chats --- //

/// A chat in the list of chats, newest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ChatSummary {
    pub id: String,
    /// The home it runs on.
    pub home: String,
    pub title: String,
    /// The last thing that happened in it.
    pub updated_at: u64,
    /// What the agent is doing in it, as for the open chat.
    pub run: RunView,
    /// Asked for, not yet made, and waiting for its home as a `queued` turn
    /// does.
    pub pending: bool,
    /// The log has it, so it can be exported. A chat asked for is held once
    /// its home has written it, which may be after its first answer.
    pub held: bool,
    /// The agent ended a turn in it, a routine's run included, since the
    /// user last saw it on any device, as `viewing` tells, or, in a chat
    /// they never saw, since the account's first read: a turn that ended
    /// before then never counts, nor does one the user stopped.
    pub unread: bool,
    /// The chat is a bot; `None` for a chat.
    pub bot: Option<BotView>,
    /// Who can read the chat: the least private level that its records name.
    /// A chat asked for, or recorded before levels, has its next turn's
    /// level, the least private of its home's and its model's. `None` while
    /// that level isn't known.
    pub level: Option<PrivacyLevelView>,
    /// The chat is in this client's memory alone, and ends with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub incognito: bool,
}

/// The open chat. Its blocks come in `blocks` updates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ChatView {
    pub id: String,
    pub home: String,
    pub title: String,
    /// The model shown in the picker, which can fall back to a listed model.
    pub model: Option<String>,
    /// The chat's own choice, even if unavailable. Absent for a chat that
    /// still follows the account default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub recorded_model: Option<String>,
    /// The reasoning effort its turns run with: its own if `model` takes it,
    /// else `None`, the model's default. `None` too on a home that
    /// `lacks_effort`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub effort: Option<String>,
    /// This device's `set_effort` that the chat's home hasn't answered yet,
    /// the last if several; `None` once the home answers, with the chat's
    /// new `effort` or a refusal. A UI lets nobody pick the chat's effort
    /// meanwhile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub asked_effort: Option<AskedEffortView>,
    // TODO(ai): Remove once the web and app use model_choices.
    /// The revisions shown by this chat's TEE model choice control. Pass this
    /// value unchanged to `select_model`. Absent if its home does not
    /// advertise choices or the revisions cannot be established.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub model_selection_seen: Option<String>,
    /// Exact models and availability on a home that advertises choices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub model_choices: Vec<ModelChoiceOption>,
    /// This device's last choice for the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub model_selection: Option<ModelSelectionView>,
    pub run: RunView,
    /// When the wait that the chat's run shows began, in milliseconds by
    /// this device's clock; none while no turn runs. While its home wakes,
    /// that is when this device first showed the wake, through its steps.
    /// Otherwise it is when this device last heard of the turn, at most once
    /// a second: its own send or the first sign of a run, the wake's end, or
    /// a run, an item or a streamed piece of the chat from its home. A device
    /// that reloads, or opens a thinking chat, counts from then.
    pub waiting_since: Option<u64>,
    /// The run is `thinking`, and its home has said nothing of this chat for
    /// 20 s since `waiting_since`.
    pub model_quiet: bool,
    /// What the request that the run works on has cost so far.
    pub cost: Option<CostView>,
    /// Asked for, not yet made, and waiting for its home as a `queued` turn
    /// does.
    pub pending: bool,
    /// The log has it, so it can be exported. A chat asked for is held once
    /// its home has written it, which may be after its first answer.
    pub held: bool,
    /// The chat runs on a cloud home and its agent has called the browser,
    /// so the live view has its tab to show. An incognito chat has one only
    /// while the run that called it goes.
    pub browser: bool,
    /// The chat is a bot; `None` for a chat.
    pub bot: Option<BotView>,
    /// Who can read it, as [`ChatSummary::level`] says.
    pub level: Option<PrivacyLevelView>,
    /// This device's open snapshot review, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub snapshot: Option<SnapshotReviewView>,
    /// Set for an incognito chat, which is in this client's memory alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub incognito: Option<IncognitoView>,
}

/// What an open incognito chat shows besides what every chat does.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct IncognitoView {
    /// What the composer holds.
    pub text: String,
    /// The composer's images, whose bytes `attached_picture` gives.
    pub images: Vec<AttachmentView>,
    /// The warning to confirm before the chat sends, if its next turn would
    /// leave a TEE in a way not confirmed in it yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub confirm: Option<ConfirmModelView>,
}

/// A model outside a TEE that the user confirms with `choose_model`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ConfirmModelView {
    pub model: String,
    /// Who could read the next message.
    pub level: PrivacyLevelView,
    /// Pass this snapshot unchanged to `choose_model`.
    pub seen: String,
}

/// A `set_effort` not yet answered, and what it asks for.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct AskedEffortView {
    /// The effort asked for; `None` for the model's default.
    pub effort: Option<String>,
}

/// The model this device chose for a chat and what the log says of it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ModelSelectionView {
    /// The exact model asked for.
    pub model: String,
    /// The target the device wrote for that model.
    pub target: ModelSelectionTarget,
    /// What became of the choice.
    pub outcome: ModelSelectionOutcome,
}

/// The exposure and availability of a listed model on this chat's home.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ModelChoiceOption {
    /// The exact model ID.
    pub model: String,
    /// Who could read the next message on this route, if known.
    pub level: Option<PrivacyLevelView>,
    /// Whether the device needs confirmation before writing this choice.
    pub warns: bool,
    /// Pass this snapshot unchanged to `choose_model` when available.
    pub seen: Option<String>,
    /// Why the model cannot be chosen, in words for the user.
    pub unavailable: Option<String>,
}

/// The target kind of a choice written by this device.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum ModelSelectionTarget {
    /// The model runs in a TEE.
    Tee,
    /// The person confirmed a switch outside a TEE.
    ZdrConfirmed,
    /// The person chose a model outside a TEE with the warning off.
    ZdrWarningOff,
}

/// What the device can establish about its choice from the log and outbox.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModelSelectionOutcome {
    /// The choice is in the outbox or can still be answered.
    Pending,
    /// The current chat revision confirms this exact choice.
    Done,
    /// The home refused this choice.
    Refused {
        /// The home's words for the user.
        message: String,
    },
    /// The choice lost its context or the confirmed revision was replaced.
    Changed,
}

/// What a request cost, as the client works it out from its chat's log: its
/// model's responses and its web searches, at their prices. A request has
/// one once it has cost a credit, unless the client can't tell it, as for a
/// response with no usage. The charge is the provider's count, which comes a
/// minute or more later, so a UI says "about" before it. It leaves out the
/// computer's awake time and data sent, which are charged whether or not a
/// request runs.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct CostView {
    /// The whole, rounded up: `167 credits`.
    pub credits: String,
    /// The web searches it counts, each charged at the offer's price.
    pub searches: u32,
    /// The searches' part, in credits, without the unit: `150`.
    pub search_credits: String,
    /// The model's part, in credits rounded up, without the unit: `17`.
    pub model_credits: String,
}

/// The search of the chats, tagged by its `kind`. It runs on this device,
/// over the chats the list shows: by title, and by the text of the user's
/// messages and the agent's answers on the branch each shows. Hits are the
/// title hits, then the text hits, each newest first, at most
/// [`SearchView::MAX_HITS`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SearchView {
    /// No search: the list shows every chat.
    #[default]
    Off,
    /// Searching for `query`, as it was asked up to its 256th character:
    /// `hits` are those found so far.
    Searching { query: String, hits: Vec<SearchHit> },
    /// Searched for `query`: `more` if it stopped at the most hits with
    /// more to find.
    Hits {
        query: String,
        hits: Vec<SearchHit>,
        more: bool,
    },
}

impl SearchView {
    /// The most hits a search finds.
    pub const MAX_HITS: usize = 50;
    /// The most characters of a query searched: the rest are ignored.
    pub const MAX_QUERY_CHARS: usize = 256;
    /// The most words searched of a query's first
    /// [`MAX_QUERY_CHARS`](Self::MAX_QUERY_CHARS): the rest are ignored.
    pub const MAX_WORDS: usize = 16;
}

/// A chat that a search found: every word of the query is in its title,
/// or in its title and one of its messages, which `excerpt` shows.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct SearchHit {
    pub chat: String,
    pub title: String,
    /// The key of the block that shows the message, unless the title holds
    /// every word: its node's id. The chat may no longer show it, as after
    /// an edit.
    pub message: Option<String>,
    /// The message's text around its first match, unless the title holds
    /// every word: plain text, never markdown, a line or two cut by
    /// characters, with `…` where it was cut and each run of white space a
    /// space.
    pub excerpt: Option<Vec<ExcerptSpan>>,
}

/// A piece of a [`SearchHit`]'s excerpt.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ExcerptSpan {
    pub text: String,
    /// A word of the query.
    pub mark: bool,
}

/// What the agent is doing in a chat.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum RunView {
    Idle,
    /// A turn waits for its home, which can't take it yet: asleep, waking,
    /// not connected, or its session not open or not yet heard from.
    Queued,
    /// A turn waits for its home as one queued does, and the user stopped
    /// it: the home is told as each session opens, once the log has the
    /// request the stop names, until that request ends or a home that
    /// doesn't stop through a request is told.
    Stopping,
    /// The model is answering, or is about to: a turn asked of a home whose
    /// open session was heard from thinks until the home reports it.
    Thinking,
    /// A tool runs.
    Tool,
    /// A tool call waits for the user's approval.
    WaitingApproval,
    /// The computer is starting for a tool call.
    Waking,
    /// A request waits for its home, which halted. The home's `halt` says
    /// why.
    Halted,
}

/// A block of the open chat. Updates name blocks by `key`, so a UI redraws
/// only the blocks an update names. A block keeps its key while it shows,
/// but for a call that streams in one item with text: its block is keyed
/// apart once the text begins, and takes the item's key once the item's
/// node, the call, comes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct Block {
    pub key: String,
    /// When it was written; none while it streams.
    pub at: Option<u64>,
    pub content: BlockContent,
}

/// What a `Block` shows, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BlockContent {
    /// A message from the user.
    User {
        /// Rewind, edit, regenerate and fork name it.
        node: String,
        /// As typed, which Copy gives.
        text: String,
        /// `text` as it shows: its quotes as `quote` blocks, and each run of
        /// lines between them as a `paragraph`, blank lines and all.
        /// Emphasis and quotes lose their marks; the rest is as typed, in
        /// `text` inlines. Each block is whole lines. The line breaks inside
        /// a paragraph are in its text, and the one between two blocks is
        /// in neither, so a paragraph with no inlines is one blank line, and
        /// one whose text is a line break is two.
        shown: Vec<MdBlock>,
        attachments: Vec<AttachmentView>,
        /// Sent from this device.
        mine: bool,
        /// Sent by a routine's run or a try of it, not by the person: that
        /// routine.
        routine: Option<RoutineRef>,
        branches: Option<Branches>,
        /// What the request that this message starts cost, once it is over.
        /// While it runs, the chat's `cost` has it.
        cost: Option<CostView>,
        /// Sent for the user by a Continue, not written by them: a UI draws
        /// nothing for it.
        continues: bool,
    },
    /// A message sent and not yet in the chat. Its home's answer replaces
    /// it with a `user` block.
    PendingSend {
        text: String,
        /// `text` as it shows, as a `user` block's.
        shown: Vec<MdBlock>,
        attachments: Vec<AttachmentView>,
        /// Sent for the user by a Continue, not written by them: a UI draws
        /// nothing for it.
        continues: bool,
    },
    /// The agent's reply.
    Assistant {
        node: String,
        markdown: Vec<MdBlock>,
        /// Still being written.
        streaming: bool,
        /// The model that wrote it; empty while it streams.
        model: String,
        branches: Option<Branches>,
    },
    /// The agent's reasoning before its reply.
    Reasoning {
        node: String,
        markdown: Vec<MdBlock>,
        streaming: bool,
        /// Its turn's versions, when the turn is over and shows no reply,
        /// call or end's notice.
        branches: Option<Branches>,
    },
    /// A tool call, with its result once there is one.
    ToolCall {
        node: String,
        /// The tool; none while the call is still being written.
        name: Option<String>,
        /// What it does, in words for the user.
        title: ToolTitle,
        /// What this call shares with the next if they did the same thing,
        /// so that a UI shows three or more of them in a row as one line,
        /// with any thoughts between them: none for a call that shows its
        /// own line always. A call that finished, with text alone, no
        /// versions and no answer to an approval, has its title's action,
        /// and a command the whole command too, as two commands may have
        /// nothing in common. One that failed has a newline first, so that
        /// calls that failed share theirs only with each other.
        repeats: Option<String>,
        /// The call's arguments, as JSON text.
        input: String,
        status: ToolStatus,
        /// The exit status of a `shell` command that ran and exited
        /// non-zero, so `Failed`, which a UI shows in place of "Failed".
        exit_code: Option<i32>,
        /// When this device first showed the call, as it was written or
        /// ran, in milliseconds by its clock; none in any other status, or
        /// while its chat runs no turn, as when the turn ended without its
        /// result. A device that reloads counts from the reload.
        working_since: Option<u64>,
        /// What it gave back so far.
        output: Vec<OutputPart>,
        /// What it did that can't be taken back, in order.
        effects: Vec<EffectView>,
        /// Whether a UI offers to watch the call's tab in the live view: a
        /// browser call's, once written, in a cloud home's chat, and in an
        /// incognito one only while its run goes.
        watch: bool,
        branches: Option<Branches>,
    },
    /// The agent asks to run a tool call, which waits for the answer.
    Approval {
        /// The tool call's node, which `approve` names.
        call: String,
        name: String,
        /// What the call does, as its own block's title says; for a call of
        /// a connector's tool, the connector and the tool.
        title: ToolTitle,
        /// The call's arguments, as JSON text.
        input: String,
        /// What the call will do, in plain words for the user, as its tool
        /// said when the call was planned, capped as [`text::preview`] caps
        /// it. `None` if the tool said nothing more than the input.
        preview: Option<PreviewView>,
        /// Whether it calls a connector's tool, which `title` names as the
        /// first line of `preview` does: a UI shows the preview's other
        /// lines, each plain text, then `input` under Details. The web has
        /// Details closed at first; the app has it open unless `always` and
        /// `shows_input`.
        calls_connector: bool,
        /// Whether `preview` shows all of a connector's call's `input`, each
        /// argument on its line, uncut. False for any other call.
        shows_input: bool,
        state: ApprovalState,
        /// Why it asks, in words for the user, when neither the mode nor
        /// the tool has it ask.
        why: Option<String>,
        /// Whether `always_allow` may answer it: a call of a connector's
        /// tool, which then runs without asking while the tool stays as it
        /// is.
        always: bool,
        /// Whether it calls a connector's tool that asks whatever the user
        /// allows, as its service says of one that sends or always asks, or
        /// as a lexebot too old to say is taken to. The home's `preview` of
        /// a call it says so of gives each argument its own line.
        always_asks: bool,
    },
    /// The agent offers to connect the user's mail, calendar or files, by an
    /// `offer_connection` call, which a connection answers: a card with a
    /// button for each provider of `home`'s `connect` that grants it, and
    /// "Not now". A button sends `connect`; the home's `connect` shows its
    /// flow.
    Offer {
        /// The call's node, which "Not now"'s `approve`, with `allow` false,
        /// names.
        call: String,
        home: String,
        /// What it offers to connect: the call's `kind`.
        grant: Grant,
        /// The provider whose button alone it shows, if the call names one
        /// or an account there; else it shows every provider's.
        provider: Option<ConnectionProvider>,
        /// What the agent will do with the connection, in its words: the
        /// call's `why`, as the tool took it. `None` for an older call.
        why: Option<String>,
        /// That the account the call names is connected for other grants,
        /// to which this adds its own, from the home's record:
        /// "ada@example.com is connected for calendar. This adds
        /// mail."
        adds: Option<String>,
        state: OfferState,
    },
    /// The agent offers to connect a service, or to sign in again to a
    /// connector, by an `offer_connector` call, which a flow that connects
    /// it answers: a card of `name`, what it reaches, and the agent's
    /// `why`, with a button that sends `connect_connector` for `target`,
    /// and "Not now".
    ConnectorOffer {
        /// The call's node, which "Not now"'s `approve`, with `allow` false,
        /// names.
        call: String,
        home: String,
        /// The service's name, or the connector's.
        name: String,
        /// Its server's host, who runs it and what the agent reaches
        /// through it, as the home lists the service or keeps the
        /// connector; each `None` where neither says.
        host: Option<String>,
        run_by: Option<String>,
        what: Option<String>,
        /// What the agent will do with the connector, in its words.
        why: Option<String>,
        target: ConnectTarget,
        /// As a connection's offer: `connected` names the connector.
        state: OfferState,
    },
    /// The agent asks the user to share a folder of the computer, by a
    /// gated `request_folder` call: a card of the folder and the access it
    /// asks for, the agent's `why`, and `command`, with a copy button. "I've
    /// shared it" sends `approve` with `allow`, and "Not now" without. An
    /// approval shares nothing: only `command` does, run on the computer,
    /// and then the home approves the call itself.
    FolderRequest {
        /// The call's node, which `approve` names.
        call: String,
        /// The folder, as the call gives it.
        path: String,
        /// Whether it asks to change the folder, not only to read it.
        change: bool,
        /// What the agent says it needs the folder for, in its words: on one
        /// line, cut at 200 characters.
        why: Option<String>,
        /// The name of the computer, where the user runs `command`.
        computer: String,
        /// `lexebot folders add` with the folder, quoted for a shell, and
        /// `--read-only` unless the call asks to change it.
        command: String,
        /// The keys-or-logins line, for a folder that holds them.
        warning: Option<String>,
        state: FolderRequestState,
    },
    /// The agent asks the user to choose, by an `ask_user` call that ran: a
    /// card of the question, as plain text, and a button for each option,
    /// which sends the option's text as a message. The core cleans both, and
    /// shows at most 6 options. A call whose input the tool wouldn't take
    /// shows as a plain `ToolCall` instead, as does one being written or
    /// run, or one that failed.
    Question {
        /// The call's node.
        call: String,
        question: String,
        options: Vec<String>,
        state: QuestionState,
    },
    /// The agent hands the user a task in its browser, as a sign-in, by a
    /// `browser_hand_over` call that ran: a card of the task, as plain text,
    /// a button that opens the call's tab in the live view and takes its
    /// control, and a button for each answer, which sends the answer's text
    /// as a message. The core cleans the task. A call whose input the tool
    /// wouldn't take shows as a plain `ToolCall` instead, as does one being
    /// written or run, or one that failed.
    HandOver {
        /// The call's node.
        call: String,
        task: String,
        /// The answers, in order: that the user did the task, and that they
        /// couldn't.
        answers: Vec<String>,
        /// Answered as a question is: `picked` indexes `answers`.
        state: QuestionState,
    },
    /// The agent shows the user pictures, by a `show_pictures` call that
    /// showed some: a card of each, in order. A call whose result doesn't
    /// pair a blob with each picture it says it showed shows as a plain
    /// `ToolCall` instead, as does one with a picture a device doesn't draw,
    /// one being written or run, and one that failed.
    Pictures {
        /// The call's node.
        call: String,
        pictures: Vec<PictureView>,
    },
    /// The agent shows the user products, by a `show_products` call that
    /// ran: a card of each, in order, with its picture if the call showed
    /// one. The core cleans each, and shows at most 6. A call whose input
    /// the tool wouldn't take, whose result doesn't pair a blob with each
    /// picture it says it showed, or with a picture a device doesn't draw,
    /// shows as a plain `ToolCall` instead, as does one being written or
    /// run, and one that failed.
    Products {
        /// The call's node.
        call: String,
        products: Vec<ProductView>,
    },
    /// The agent shows the user places, by a `show_places` call that ran: a
    /// card of each, in order, with its picture if the call showed one,
    /// paired and drawn as a product's is. A UI adds a map link of its own
    /// to a place with an address. A call that can't show as cards shows
    /// as a plain `ToolCall`, as a product's does.
    Places {
        /// The call's node.
        call: String,
        places: Vec<PlaceCardView>,
    },
    /// The agent shows the user an order, by a `show_order` call that ran:
    /// a card of where it stood when the call was made. The core cleans it,
    /// with at most 6 items. A call whose input the tool wouldn't take shows
    /// as a plain `ToolCall` instead, as does one being written or run, and
    /// one that failed.
    Order {
        /// The call's node.
        call: String,
        order: OrderView,
    },
    /// Compaction: stands for everything before it.
    Summary {
        node: String,
        markdown: Vec<MdBlock>,
    },
    /// Something the agent did that can't be taken back, such as a payment.
    /// Rewinding or forking past it doesn't undo it. An effect of a tool
    /// call shows on the call's block instead.
    Effect {
        node: String,
        what: String,
        /// JSON text.
        detail: String,
    },
    /// A turn that ended early, cut off or with no answer.
    TurnEnd {
        outcome: TurnOutcome,
        /// Its turn's versions, when the turn shows no reply or call.
        branches: Option<Branches>,
    },
}

/// A file attached to a message or given back by a tool.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct AttachmentView {
    /// The sealed blob's hash. An incognito chat's file has a name of its
    /// own here, which `download` and `attached_picture` take as well.
    pub hash: String,
    pub name: Option<String>,
    /// e.g. `image/png`.
    pub media_type: String,
    pub size: u64,
}

impl AttachmentView {
    pub(crate) fn of(blob: &BlobRef) -> Self {
        Self {
            hash: blob.hash.to_string(),
            name: blob.name.clone(),
            media_type: blob.media_type.clone(),
            size: blob.size,
        }
    }
}

/// Something a tool call did that can't be taken back, such as a sent
/// mail. Rewinding or forking past it doesn't undo it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct EffectView {
    pub what: String,
    /// JSON text.
    pub detail: String,
}

impl EffectView {
    pub(crate) fn of(what: &str, detail: &serde_json::Value) -> Self {
        Self {
            what: what.to_owned(),
            detail: serde_json::to_string_pretty(detail)
                .expect("A JSON value serializes"),
        }
    }
}

/// A picture a `show_pictures` call showed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PictureView {
    /// A JPEG or PNG of at most [`PictureView::MAX_SIZE`] bytes, which a
    /// device downloads once and draws, keeping its shape.
    pub file: AttachmentView,
    /// What it shows, as a label: its alternative text too.
    pub caption: Option<String>,
    /// Its page's address, which a tap opens as a reply's link does.
    pub link: Option<String>,
}

impl PictureView {
    /// The most bytes of a picture a device draws.
    pub const MAX_SIZE: u64 = 1 << 20;

    /// `picture`, shown as `blob`, if a device draws it.
    pub(crate) fn of(picture: &Picture, blob: &BlobRef) -> Option<Self> {
        Some(Self {
            file: Self::file(blob)?,
            caption: picture.caption.clone(),
            link: picture.link.clone(),
        })
    }

    /// `blob` as a picture's file, if a device draws it.
    pub(crate) fn file(blob: &BlobRef) -> Option<AttachmentView> {
        let drawn =
            Kind::of(&blob.media_type).is_some() && blob.size <= Self::MAX_SIZE;
        drawn.then(|| AttachmentView::of(blob))
    }
}

/// A product a `show_products` call showed. Each text is a label.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ProductView {
    pub name: String,
    /// Its own page's address, which a tap on its card opens as a reply's
    /// link does.
    pub link: String,
    /// As its page shows it, with its currency.
    pub price: Option<String>,
    pub shop: Option<String>,
    /// The one fact that sets it apart.
    pub note: Option<String>,
    /// Its picture, as a [`PictureView`]'s file, if the call showed one.
    pub picture: Option<AttachmentView>,
}

impl ProductView {
    /// `product`, shown with `blob` as its picture, if a device draws it.
    pub(crate) fn of(
        product: &Product,
        blob: Option<&BlobRef>,
    ) -> Option<Self> {
        let picture = match blob {
            Some(blob) => Some(PictureView::file(blob)?),
            None => None,
        };
        Some(Self {
            name: product.name.clone(),
            link: product.link.clone(),
            price: product.price.clone(),
            shop: product.shop.clone(),
            note: product.note.clone(),
            picture,
        })
    }
}

/// A place a `show_places` call showed. Each text is a label, as a page
/// words it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PlaceCardView {
    pub name: String,
    /// What kind of place it is, as "Tennis courts".
    pub kind: Option<String>,
    /// With the name, what a UI's map link looks up.
    pub address: Option<String>,
    pub rating: Option<RatingView>,
    /// As its page says them. A UI shows them as they are, and reckons
    /// nothing from them, such as whether it is open now.
    pub hours: Option<String>,
    /// Why it fits what the user asked.
    pub note: Option<String>,
    /// The page its values came from, which a UI's link opens as a reply's
    /// link does.
    pub link: Option<String>,
    /// Its picture, as a [`PictureView`]'s file, if the call showed one.
    pub picture: Option<AttachmentView>,
}

impl PlaceCardView {
    /// `place`, shown with `blob` as its picture, if a device draws it.
    pub(crate) fn of(place: &Place, blob: Option<&BlobRef>) -> Option<Self> {
        let picture = match blob {
            Some(blob) => Some(PictureView::file(blob)?),
            None => None,
        };
        Some(Self {
            name: place.name.clone(),
            kind: place.kind.clone(),
            address: place.address.clone(),
            rating: place.rating.as_ref().map(RatingView::from),
            hours: place.hours.clone(),
            note: place.note.clone(),
            link: place.link.clone(),
            picture,
        })
    }
}

/// A place's rating on a page, which a UI shows with whose it is.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct RatingView {
    /// Out of 5, to one decimal, as "4.5".
    pub score: String,
    /// Whose rating it is, as "Rate It".
    pub by: String,
    /// How many ratings it is of.
    pub count: Option<u32>,
}

impl From<&Rating> for RatingView {
    fn from(rating: &Rating) -> Self {
        let (whole, tenth) = (rating.tenths / 10, rating.tenths % 10);
        Self {
            score: format!("{whole}.{tenth}"),
            by: rating.by.clone(),
            count: rating.count,
        }
    }
}

/// An order a `show_order` call showed, as it stood then. Each text is a
/// label, as the shop words it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct OrderView {
    pub shop: String,
    pub stage: OrderStage,
    /// What was ordered, at most 6.
    pub items: Vec<String>,
    /// Its number at the shop.
    pub number: Option<String>,
    /// As the shop shows it, with its currency.
    pub total: Option<String>,
    /// When it was placed.
    pub placed: Option<String>,
    pub carrier: Option<String>,
    /// The carrier's tracking number, which a UI shows as text that can be
    /// selected and copied.
    pub tracking: Option<String>,
    /// When it arrives, or arrived.
    pub arrives: Option<String>,
    /// The order's page or its tracking page, which the card's link opens
    /// as a reply's link does.
    pub link: Option<String>,
}

impl From<Order> for OrderView {
    fn from(order: Order) -> Self {
        Self {
            shop: order.shop,
            stage: OrderStage::from(order.stage),
            items: order.items,
            number: order.number,
            total: order.total,
            placed: order.placed,
            carrier: order.carrier,
            tracking: order.tracking,
            arrives: order.arrives,
            link: order.link,
        }
    }
}

/// Where an order stands. A UI shows the first four as steps of a row,
/// those up to the stage reached marked, and says the last two in words.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum OrderStage {
    Ordered,
    Shipped,
    OutForDelivery,
    Delivered,
    Delayed,
    Cancelled,
}

impl From<Stage> for OrderStage {
    fn from(stage: Stage) -> Self {
        match stage {
            Stage::Ordered => Self::Ordered,
            Stage::Shipped => Self::Shipped,
            Stage::OutForDelivery => Self::OutForDelivery,
            Stage::Delivered => Self::Delivered,
            Stage::Delayed => Self::Delayed,
            Stage::Cancelled => Self::Cancelled,
        }
    }
}

/// A routine, as a message that its run or a try of it sent names it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct RoutineRef {
    pub id: String,
    /// What the person calls it, if it has a name.
    pub name: Option<String>,
}

/// Which version shows, of a message (its edits) or of a turn (the replies
/// to its message, as Regenerate and "Try again" make). A message's block
/// shows its own versions; a turn's show on one block of the turn: its last
/// reply, else its last call, else its end's notice, else, once the turn is
/// over, its last thought. `show_branch` with `previous` or `next` shows
/// another, and its home stops the chat's open turn first.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct Branches {
    /// From 0.
    pub index: u32,
    pub count: u32,
    pub previous: Option<String>,
    pub next: Option<String>,
}

/// Where a tool call is.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    /// The model is still writing the call.
    Writing,
    /// Waits for the user's approval.
    Waiting,
    /// The user denied it.
    Denied,
    Running,
    Done,
    Failed,
}

/// What a tool call does, in words for the user, which a UI shows in place
/// of the tool's name and arguments: "Writing" and `packing.md`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ToolTitle {
    /// What it does, or did once done: "Writing", or "Wrote".
    pub action: String,
    /// What it acts on, from its arguments, as a path, a command or a
    /// query: plain text on one line, at most
    /// [`ToolTitle::MAX_DETAIL_CHARS`] characters.
    pub detail: Option<String>,
}

/// A piece of a tool's output, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OutputPart {
    Text { text: String },
    File { file: AttachmentView },
}

/// Where an approval is, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalState {
    /// Waits for `approve`.
    Asked {
        /// The answer must be signed, as for a payment, so this device must
        /// be unlocked.
        signed: bool,
    },
    /// This device answered, and the home hasn't taken it yet.
    Answering { allow: bool },
    /// The block's `at` is when it was answered.
    Answered {
        allow: bool,
        /// The device that answered, by its name, if this client knows it.
        by: Option<String>,
    },
}

/// What a call will do, as its tool said when the call was planned,
/// laid out by the forms of its lines.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PreviewView {
    /// What it is of, which a UI lays it out by.
    pub subject: PreviewSubject,
    /// What the call acts on, from the first line: an event's title.
    pub name: String,
    /// The rest of the first line, after its last ` · `: when the
    /// event is.
    pub detail: Option<String>,
    /// What the call does, a line each, in the tool's order.
    pub rows: Vec<PreviewRow>,
    /// What the user should know before answering, a note each.
    pub notes: Vec<PreviewNote>,
}

/// What a [`PreviewView`] is of. A UI shows an event as its calendar entry,
/// `name` its title and `detail` when it is, and the call's input under
/// Details, closed at first.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum PreviewSubject {
    /// An event the call adds: `rows` are the event's own, shown in its
    /// entry.
    AddedEvent,
    /// An event the call changes: `rows` are what the call does to it, shown
    /// apart from its entry, as its changes.
    ChangedEvent,
    /// An event the call deletes: `rows` are what else there is to say of
    /// that, shown apart from its entry.
    DeletedEvent,
    /// Anything else, a connector's call and a press that pays among them:
    /// shown as a plain record.
    Other,
}

/// What the user should know before answering, as whom the call emails.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PreviewNote {
    /// The note, whole, as its tool wrote it.
    pub text: String,
    /// What it lists, if it ends in a list.
    pub list: Option<NoteList>,
}

/// The list that a note ends in.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct NoteList {
    /// What leads the entries, with its colon: "Emails the 8 guests:".
    pub lead: String,
    /// The entries, the last of which may say how many more there are:
    /// "and 5 more".
    pub items: Vec<String>,
}

/// A line of what a call does, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewRow {
    /// `Label: value`: what the call sets, and from what, if it says.
    Field {
        label: String,
        from: Option<String>,
        to: String,
    },
    /// Any other line.
    Text { text: String },
}

/// Where a request for a folder is, tagged by its `kind`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FolderRequestState {
    /// It waits for the user, and the turn for it.
    Asked,
    /// An answer is on its way: this device's, which the home hasn't taken
    /// yet, or one whose call hasn't run yet.
    Answering { allow: bool },
    /// The list shares the folder as asked, so the turn went on.
    Shared,
    /// The user said they shared it, but the list doesn't share it.
    NotShared,
    /// The user said "Not now", or sent a message instead.
    NotNow,
}

/// Where an offer of a connection is, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OfferState {
    /// It waits for the user, and the turn for it: its home's `connect`
    /// shows what it can connect, and the flow this device runs.
    Waiting,
    /// The connection `address` names grants it, so the turn went on: its
    /// address, with its provider when another of the home's connections
    /// shares it.
    Connected { address: String },
    /// The user said "Not now".
    Declined,
    /// The user sent a message instead, which the turn took.
    MovedOn,
}

/// Where a question is, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QuestionState {
    /// No message follows it on the branch shown.
    Waiting,
    /// A message follows it, in the chat or on its way. `picked` is the
    /// index of the option its text equals, if any.
    Answered { picked: Option<u32> },
}

/// How a turn ended early, cut off or with no answer, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TurnOutcome {
    /// `stop` interrupted it.
    Stopped,
    /// It failed, or its home refused the request.
    Failed { message: String },
    /// It ended for want of credit.
    NoCredit { message: String },
    /// It stopped before its next model call, as the model had responded
    /// `steps` times since the user's last message, the most a turn takes.
    /// The next message goes on from it.
    Steps { steps: u32 },
    /// It ended done, but showed no reply or call: at most a thought. A UI
    /// says "No answer came back." with the way to run it again that a
    /// failure has.
    NoAnswer,
    /// Its last response stopped at the model's limit on output tokens, in
    /// a thought or in the middle of its answer, so what the turn shows is
    /// cut off. The next message goes on from it, with that thinking given
    /// back to the model. A UI says so, and offers the `continue` intent.
    Cut,
}

/// A chat as a Markdown file, which `export_chat` makes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ChatExportView {
    /// The file's name: the chat's title made safe on every system, then
    /// `.md`.
    pub name: String,
    pub text: String,
}

/// What a chat's export holds besides its messages, each part or not.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ExportParts {
    /// Each step's time and id, each answer's model and token counts, and
    /// how each turn ended.
    pub details: bool,
    /// What the chat's home gives the model: its instructions and its
    /// tools.
    pub instructions: bool,
    /// The agent's reasoning.
    pub thinking: bool,
    /// Each tool call with its approval, input and result, each effect, and
    /// any summary of earlier messages, which can tell what a tool read.
    pub tools: bool,
}

impl ExportParts {
    /// Every part.
    pub const ALL: Self = Self {
        details: true,
        instructions: true,
        thinking: true,
        tools: true,
    };
}

// --- Bots --- //

/// A chat that is a bot, which the person keeps and comes back to by name,
/// drawn as its ghost. A bot's name is its chat's title.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct BotView {
    /// `None` for a color this version doesn't know, which a UI draws grey.
    pub color: Option<GhostColor>,
    /// `None` for a shape this version doesn't know, which a UI draws as
    /// lexe.bot's own outline.
    pub shape: Option<GhostShape>,
    /// When the chat became a bot, in unix milliseconds.
    pub since: u64,
    /// When the person pinned the bot, in unix milliseconds; `None` while
    /// it isn't pinned. Pinned bots show first.
    pub pin: Option<u64>,
    /// Changed by this or another device, and not yet by its home: the
    /// view shows the change asked for.
    pub pending: bool,
}

impl BotView {
    /// A bot drawn as `ghost` since `since`, and pinned since `pin`, as
    /// the log has it.
    pub(crate) fn of(ghost: &Ghost, since: u64, pin: Option<u64>) -> Self {
        Self {
            color: GhostColor::of(*ghost.color),
            shape: GhostShape::of(*ghost.shape),
            since,
            pin,
            pending: false,
        }
    }
}

/// What a UI offers for bots' ghosts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct BotsView {
    /// The colors a picker offers, in order. A bot may have a color that is
    /// no longer offered.
    pub offered_colors: Vec<GhostColor>,
    /// The shapes a picker offers, in order. A bot may have a shape that is
    /// no longer offered.
    pub offered_shapes: Vec<GhostShape>,
    /// The ghost a picker suggests for a new bot ([`Ghost::suggest`]).
    pub free_ghost: GhostView,
    /// The most characters a bot's name may hold: a longer one is cut.
    pub max_name_chars: u32,
}

/// A bot that a new chat becomes at once.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct NewBotView {
    pub name: String,
    pub ghost: GhostView,
}

/// A bot's ghost, of a color and a shape that this version knows.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct GhostView {
    pub color: GhostColor,
    pub shape: GhostShape,
}

impl GhostView {
    /// `ghost`, if this version knows its color and its shape.
    pub(crate) fn of(ghost: &Ghost) -> Option<Self> {
        Some(Self {
            color: GhostColor::of(*ghost.color)?,
            shape: GhostShape::of(*ghost.shape)?,
        })
    }
}

impl From<GhostView> for Ghost {
    fn from(view: GhostView) -> Self {
        Self::new(view.color.into(), view.shape.into())
    }
}

/// The color a bot's ghost is drawn in. A UI draws each, offered or not.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum GhostColor {
    Lime,
    Aqua,
    Sky,
    Blue,
    Ink,
    Orchid,
    Plum,
    Pink,
}

impl GhostColor {
    /// `color`, or `None` if this version doesn't know it.
    pub(crate) fn of(color: ghost::GhostColor) -> Option<Self> {
        match color {
            ghost::GhostColor::Lime => Some(Self::Lime),
            ghost::GhostColor::Aqua => Some(Self::Aqua),
            ghost::GhostColor::Sky => Some(Self::Sky),
            ghost::GhostColor::Blue => Some(Self::Blue),
            ghost::GhostColor::Ink => Some(Self::Ink),
            ghost::GhostColor::Orchid => Some(Self::Orchid),
            ghost::GhostColor::Plum => Some(Self::Plum),
            ghost::GhostColor::Pink => Some(Self::Pink),
            ghost::GhostColor::Unknown => None,
        }
    }
}

impl From<GhostColor> for ghost::GhostColor {
    fn from(color: GhostColor) -> Self {
        match color {
            GhostColor::Lime => Self::Lime,
            GhostColor::Aqua => Self::Aqua,
            GhostColor::Sky => Self::Sky,
            GhostColor::Blue => Self::Blue,
            GhostColor::Ink => Self::Ink,
            GhostColor::Orchid => Self::Orchid,
            GhostColor::Plum => Self::Plum,
            GhostColor::Pink => Self::Pink,
        }
    }
}

/// The outline a bot's ghost is drawn with. A UI draws each, offered or
/// not.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum GhostShape {
    Round,
    Tall,
    Wide,
    Square,
    Waves,
    Points,
}

impl GhostShape {
    /// `shape`, or `None` if this version doesn't know it.
    pub(crate) fn of(shape: ghost::GhostShape) -> Option<Self> {
        match shape {
            ghost::GhostShape::Round => Some(Self::Round),
            ghost::GhostShape::Tall => Some(Self::Tall),
            ghost::GhostShape::Wide => Some(Self::Wide),
            ghost::GhostShape::Square => Some(Self::Square),
            ghost::GhostShape::Waves => Some(Self::Waves),
            ghost::GhostShape::Points => Some(Self::Points),
            ghost::GhostShape::Unknown => None,
        }
    }
}

impl From<GhostShape> for ghost::GhostShape {
    fn from(shape: GhostShape) -> Self {
        match shape {
            GhostShape::Round => Self::Round,
            GhostShape::Tall => Self::Tall,
            GhostShape::Wide => Self::Wide,
            GhostShape::Square => Self::Square,
            GhostShape::Waves => Self::Waves,
            GhostShape::Points => Self::Points,
        }
    }
}

// --- Homes --- //

/// A home: one `lexebot`, on the cloud desktop or the user's machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct HomeView {
    pub id: String,
    pub kind: HomeKind,
    /// e.g. "Cloud" or "Work laptop".
    pub name: String,
    /// Where a new chat goes.
    pub selected: bool,
    pub state: HomeState,
    /// A cloud home's disk, as this device last heard, through sleep and
    /// offline; `None` for a machine home, until a measure, and while it has
    /// no computer.
    pub disk: Option<DiskView>,
    /// What deleting it does, and how far a deletion is; `None` for a home
    /// that can't be deleted, as the cloud home, which stays with the
    /// account's desktop.
    pub deletion: Option<DeletionView>,
    /// A machine home's sandbox, as its `lexebot` last said; `None` for the
    /// cloud home, and for a machine home that hasn't said, as before its
    /// session opens or from a `lexebot` older than the sandbox.
    pub sandbox: Option<SandboxView>,
    /// A newer release of `lexebot` that a machine home has ready, while its
    /// session is open and its last status names one, whatever its state.
    pub update: Option<HomeUpdate>,
    /// For a cloud home on a new computer, when the one before was deleted,
    /// in unix seconds: its files from before then are gone.
    pub files_gone_before: Option<u64>,
    /// Its connections to the user's mail, calendar and files, as the log
    /// says, by address. Of the disconnected, only the last shows, so that
    /// the user sees it went, and only while no other is to its account.
    pub connections: Vec<ConnectionView>,
    /// Its connectors, as the log says, by name. Of the removed, only the
    /// last shows, while no other is at its server.
    pub connectors: Vec<ConnectorView>,
    /// What it can connect, and the flow this device runs on it.
    pub connect: HomeConnectView,
    /// What a new chat on it starts from.
    pub new_chat: NewChatView,
    /// What this device browses on its computer.
    pub files: HomeFilesView,
    /// What its agent keeps about the user, which a new chat on it starts
    /// with.
    pub memory: MemoryView,
    /// The secrets its agent may use by name, which only a cloud home keeps.
    pub secrets: HomeSecretsView,
    /// Who can read a new chat on this home, by how the home reaches its
    /// models now: `unchecked` if it calls them directly, else `tee`, where
    /// each model's own level ([`ModelView::level`]) applies. `None` until
    /// the home reports its checker, as before a machine home's session
    /// opens.
    pub level: Option<PrivacyLevelView>,
    /// What its checker last verified of its models' enclave: a cloud
    /// home's as this device kept it, a machine home's as its last status
    /// said. `None` until it reports.
    pub enclave: Option<EnclaveCheckView>,
    /// Its last status came without `sets_effort`: its `lexebot` is older
    /// than efforts, so a UI hides the effort menu. `false` before any
    /// status. Kept while the home sleeps, and cleared only by a later
    /// status that has `sets_effort`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub lacks_effort: bool,
    /// The last status advertised enforcement of the account privacy lock.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub enforces_tee_only: bool,
    /// This UI shows shared links and the session supports sharing from Files.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub shares_files: bool,
    /// This home offers publication of chat snapshots.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub shares_snapshots: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub file_share: Option<FileShareView>,
    /// An incognito chat can start on this home now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub incognito: bool,
}

/// The part of an opening the page drew that a first chat quotes.
/// Connecting mail can hide the link without changing these words.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct DrawnOpening {
    pub home: String,
    pub greeting: String,
    pub paragraphs: Vec<String>,
}

/// What a new chat on a home starts from, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewChatView {
    /// The opening of the account's first chat, which the page draws as
    /// the agent's message: a bold `greeting`, then `paragraphs`, then the
    /// `tasks` to press, each sent as it reads. `connect` is the quiet line
    /// under them, which starts `connect` for mail with the opening;
    /// `None` once mail is connected, or where it can't be.
    Opening {
        greeting: String,
        paragraphs: Vec<String>,
        tasks: Vec<String>,
        connect: Option<String>,
    },
    /// The plain page's `suggestions`, each sent as it reads, by what the
    /// home has connected.
    Plain { suggestions: Vec<String> },
    /// The page waits, quiet but for its composer, until the sync can say
    /// whether a chat on the home would be the account's first.
    Waiting,
}

/// What a home's agent keeps about the user from one chat for the next,
/// as notes: who they are, what they work on, how they like things done.
/// The agent changes it with its memory tools, as `remember`, and the user
/// a note at a time, with `add_memory_entry`, `change_memory_entry` and
/// `remove_memory_entry`. This device's changes show at once, before the
/// log has them.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct MemoryView {
    /// Whether this device can edit, add or clear notes. A machine home
    /// can require pairing even when its notes are already here. Absent
    /// when read-only and in snapshots from before this field existed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub can_edit: bool,
    /// The notes as one text, a line each. Empty until someone writes it,
    /// and once cleared.
    // TODO(ai): Remove once the web and the app show a home's memory as
    // cards.
    pub text: String,
    /// The notes, as a list shows them: those that came up, the latest
    /// first, then those that never did, as their lines stood.
    pub entries: Vec<MemoryEntryView>,
    /// The bytes that the notes' texts hold together, in UTF-8.
    pub len: u32,
    /// The most bytes that the notes' texts may hold together. A change
    /// that would leave more is refused, unless it adds none.
    pub max_len: u32,
    /// Who changed it last, and when; `None` until someone does.
    pub changed: Option<ChangeView>,
}

/// A note of a home's memory.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct MemoryEntryView {
    /// Names it to `change_memory_entry` and `remove_memory_entry`. It is
    /// the note's for as long as the note is there, and no one else's.
    pub id: String,
    pub text: String,
    /// When it was written, in unix milliseconds by its writer's clock.
    /// `None` for a line of a text from before notes had dates.
    pub recorded: Option<u64>,
    /// When it last came up, likewise: was written or changed, or was of
    /// use to the agent in a chat. `None` for such a line until it does.
    pub last_came_up: Option<u64>,
}

/// A change of a home's memory, or of what the user set about themselves.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ChangeView {
    pub by: ChangeAuthor,
    /// In unix milliseconds, by its writer's clock.
    pub at: u64,
}

/// Who made a [`ChangeView`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum ChangeAuthor {
    /// A home's agent, with its tools.
    Agent,
    /// The user, on a device: this one or another.
    User,
}

/// A home's connector: a service's own MCP server, whose tools its agent
/// calls.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ConnectorView {
    /// `remove_connector` names it, as does a `connect_connector` that
    /// signs in to it again.
    pub id: String,
    /// What the user calls it, such as "HEY".
    pub name: String,
    /// Its server's host, such as "mcp.hey.com".
    pub host: String,
    /// The key of the listed service it connects; `None` for an address
    /// the user added, which takes a pasted token whatever it is.
    pub listed: Option<String>,
    /// That service, as its home lists it, while its session says.
    pub service: Option<ListedConnectorView>,
    pub state: ConnectorStateView,
    /// Its server's tools, as its home last listed them.
    pub tools: Vec<ConnectorToolView>,
    /// The nonempty groups in display order, with their headings.
    pub tool_groups: Vec<ConnectorToolGroupView>,
    /// A `remove_connector` of it waits for its home's answer.
    pub removing: bool,
}

/// Whether a connector works, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectorStateView {
    Connected,
    /// The server refused its sign-in, as `why` says, until the user signs
    /// in again.
    SignIn {
        why: String,
    },
    /// Final. Unless `revoked`, its home only forgot its sign-in, which the
    /// user takes away at the service.
    Removed {
        revoked: bool,
    },
    /// A state this version doesn't know.
    Unknown,
}

/// A tool of a connector's server.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ConnectorToolView {
    pub name: String,
    /// One line, as the server gives it.
    pub title: Option<String>,
    /// What the home's record says it does.
    pub kind: ConnectorToolKind,
    /// Whether a call of it asks the user first: unless the user allowed it
    /// always, or it is a listed service's tool and the mode is `auto` or
    /// its server says it changes nothing.
    pub asks: bool,
    /// Whether the user allowed it always, as it is now, so that it asks
    /// no more until `ask_again`: never one that would not ask anyway.
    pub always_allowed: bool,
    /// Whether its home asks before every call of it, whatever the user
    /// allows, so that it can't be allowed always; `false` from a home
    /// that doesn't say.
    pub always_asks: bool,
}

/// What a connector tool does, in the order Settings shows the groups.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum ConnectorToolKind {
    /// Its record says read-only, and the service doesn't hold it to send.
    Reads,
    /// Its record says it doesn't send, and it can make a change.
    Writes,
    /// The service's rules hold it to reach other people.
    Sends,
    /// The record says neither that it reads nor whether it sends.
    Other,
}

/// The heading for the connector's tools of one kind.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ConnectorToolGroupView {
    pub kind: ConnectorToolKind,
    pub heading: String,
}

/// A service a home offers a connector to.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ListedConnectorView {
    /// A `listed` target names it.
    pub key: String,
    pub name: String,
    /// Its server's host.
    pub host: String,
    /// Who runs its server.
    pub run_by: String,
    /// What the agent reaches through it, such as "mail, calendar and
    /// to-dos".
    pub what: String,
    /// Where the user makes an API token that its server takes in place of
    /// a sign-in, if it takes one: "In the web app: Settings > Account &
    /// Security > API Token". An address takes one whatever it is.
    pub token_at: Option<String>,
}

/// What a `connect_connector` connects, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectTarget {
    /// The listed service of `key`.
    Listed { key: String },
    /// The server at `url`, an https URL, named `name`, else by its host.
    Address { url: String, name: Option<String> },
    /// Connector `connector`, signed in to again.
    Again { connector: String },
    /// A named account at the same server as `connector`.
    Another { connector: String, name: String },
}

/// A home's connection to the user's mail, calendar or files at a provider.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ConnectionView {
    /// `disconnect` names it.
    pub id: String,
    pub provider: ConnectionProvider,
    /// The account's address, as the provider names it.
    pub address: String,
    pub grants: Vec<Grant>,
    pub state: ConnectionState,
    /// The other homes connected to the same account, by name. Google
    /// revokes per account, so disconnecting a Google connection ends
    /// theirs too.
    pub also_on: Vec<String>,
    /// Where the user takes lexe.bot's access away at the provider, as they
    /// must for a connection disconnected but not revoked; `None` for a
    /// provider this version doesn't know.
    pub revoke_at: Option<String>,
}

/// Where a connection is.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum ConnectionProvider {
    Google,
    Microsoft,
    Dropbox,
    /// A provider this version doesn't know.
    Unknown,
}

/// What a connection gives the agent.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum Grant {
    Mail,
    Calendar,
    /// The user's cloud files.
    Files,
}

/// Whether a connection works, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectionState {
    Connected,
    /// The provider refused its token, as `why` says, until the user
    /// connects again.
    Broken {
        why: String,
    },
    /// Final. Unless `revoked`, its home only forgot its token, which the
    /// user takes away at `revoke_at`.
    Disconnected {
        revoked: bool,
    },
    /// A state this version doesn't know.
    Unknown,
}

/// What a home can connect, and the flow this device runs on it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct HomeConnectView {
    /// Whether this home accepts a second account, once it says what it
    /// connects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub another_connector: Option<bool>,
    /// What it can connect, as its session last said; `None` before it
    /// said, as while it sleeps. `connect` wakes it all the same.
    pub can: Option<ConnectableView>,
    /// The services it offers connectors to, as its session last said;
    /// `None` before it said, as while it sleeps, and from a home that
    /// connects none.
    pub listed: Option<Vec<ListedConnectorView>>,
    /// The flow this device runs on it, until `dismiss_connection`.
    pub flow: Option<ConnectFlowView>,
}

/// What a home can connect, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectableView {
    /// It connects each of `providers`, with any of the grants each has.
    Ready { providers: Vec<ConnectableProvider> },
    /// It connects nothing, nor uses its connections, as `why` says.
    Unavailable { why: String },
}

/// A provider a home connects, and what a connection there can grant.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ConnectableProvider {
    pub provider: ConnectionProvider,
    pub grants: Vec<Grant>,
}

/// A flow this device runs that connects the user's mail, calendar or
/// files, or a connector.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ConnectFlowView {
    /// `unknown`, with no `grants`, for a connector's flow.
    pub provider: ConnectionProvider,
    pub grants: Vec<Grant>,
    /// The name of the connector it connects, for a connector's flow.
    pub connector: Option<String>,
    /// Whether it starts by a token the user pasted, which needs no
    /// sign-in.
    pub pasted: bool,
    /// As a wallet's flow: `starting` while the home makes the provider's
    /// sign-in, `open` with its `link`, which the UI opens in the device's
    /// browser, then `connected`, `expired` or `failed`, as the home says.
    pub state: ConnectState,
}

/// Whether a machine home runs the agent's programs in a sandbox, tagged by
/// its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SandboxView {
    /// It does, so in `auto` mode they run without asking.
    InForce,
    /// It can't run or doesn't hold, as `why` says, so the tools in `asks`,
    /// which run programs, ask for approval every time, whatever the mode.
    /// No tool is refused.
    Off { why: String, asks: Vec<String> },
    /// A state this version doesn't know.
    Unknown,
}

/// A newer release of `lexebot` that a machine home has downloaded and
/// checked, ready to restart into.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct HomeUpdate {
    /// Its name, as `lexebot --version` says it, e.g. "0.1.0-27347bf13d3d".
    pub release: String,
    /// This device asked the home to restart into it, with `update_lexebot`,
    /// and the home has neither refused nor closed its session since.
    pub restarting: bool,
}

/// Deleting a machine home with `delete_home`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct DeletionView {
    /// What it does, for the user to read before confirming.
    pub warning: String,
    /// How far a deletion is, if one was asked for. Once done, the home
    /// leaves `homes`.
    pub state: Option<DeletionState>,
}

/// How far deleting a home is, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeletionState {
    /// Retiring it in the log, which waits up to 2 minutes for the server
    /// to take it, then fails.
    Asked,
    /// The server forgets it.
    Working,
    /// The server didn't, saying why; `delete_home` tries again.
    Failed { error: ErrorView },
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum HomeKind {
    /// The account's lexe.cloud desktop.
    Cloud,
    /// The user's own machine.
    Machine,
}

/// How a home is, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HomeState {
    /// The cloud desktop sleeps. `wake` wakes it, as do focus, the answer a
    /// turn waits for, and a routine of its that is on, as it is saved.
    Asleep,
    /// The cloud home's computer was deleted, at unix second `deleted_at`,
    /// and it has none, in place of `asleep`. Its chats are kept, its files
    /// not. A wake of the user's makes it a new one, but no routine's.
    NoComputer {
        deleted_at: u64,
        next: NextComputer,
    },
    /// The cloud desktop wakes.
    Waking {
        step: WakeStep,
    },
    /// The machine's `lexebot` isn't connected.
    Offline,
    /// Opening the session to its `lexebot`, or, once asked to
    /// `start_over`, starting over.
    Connecting,
    /// Its session failed to open, or broke, as `error` says, and the
    /// client tries it again by itself. Each try shows this still, with the
    /// latest failure's words, until the session opens or finds the home
    /// asleep or offline.
    Unreachable {
        error: ErrorView,
    },
    /// This device must pair with the machine before using it: `pair` with
    /// the code the machine shows.
    Unpaired {
        pairing: PairingState,
    },
    Online {
        computer: ComputerView,
    },
    /// Its session is open, but it refused the server's log, so it runs and
    /// writes nothing until `start_over`, as `halt` says. Unlike `failed`,
    /// a wake doesn't help.
    Halted {
        halt: HaltView,
    },
    /// A wake of the home's failed, or the home didn't connect in the time
    /// that a wake or a start over gave it, as `error` says. The client
    /// doesn't try again: this shows until a wake, or until its session
    /// opens.
    Failed {
        error: ErrorView,
    },
}

/// Why a home halted, and starting it over, in words for the user.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct HaltView {
    pub title: String,
    /// The home's words for why it halted, then what starting over does.
    pub body: String,
    /// The label of the act that sends `start_over`.
    pub action: String,
    /// What the UI asks before it sends `start_over`.
    pub confirm: String,
}

impl HaltView {
    /// The view of home `name`, of `kind`, that halted for `why`, which it
    /// may end with a period or not.
    pub(crate) fn new(why: &str, name: &str, kind: HomeKind) -> Self {
        let why = why.trim_end_matches('.');
        // Starting over restarts a machine home's `lexebot`, not the
        // computer, and deletes its replica. The cloud home keeps no copy of
        // the log, only how far it read.
        let (who, action, lost) = match kind {
            HomeKind::Machine => (
                format!("lexebot on {name}"),
                "Restart lexebot".to_owned(),
                format!(
                    " lexebot then deletes the copy on {name}, with anything \
                     that only that copy has."
                ),
            ),
            _ => (name.to_owned(), format!("Restart {name}"), String::new()),
        };
        Self {
            title: format!("{who} stopped to keep your chats safe"),
            body: format!(
                "{why}. {who} runs nothing until you restart it with the \
                 server's copy."
            ),
            action,
            confirm: format!(
                "Restart {who} with the server's copy of your chats?{lost} If \
                 you don't know why the server's copy changed, contact Lexe \
                 first."
            ),
        }
    }
}

/// A cloud computer's disk: the filesystem that holds the agent's home.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct DiskView {
    /// "Disk".
    pub label: String,
    /// e.g. "12 GB of 40 GB used".
    pub usage: String,
    /// e.g. "12 GB".
    pub used: String,
    /// e.g. "40 GB".
    pub total: String,
    pub used_bytes: u64,
    pub total_bytes: u64,
    /// The share used, from 0 to 1, for a bar.
    pub fraction: f64,
    /// Once it is almost full: 90 % used, or under 1 GiB free.
    pub warning: Option<DiskWarningView>,
}

/// That a disk is almost full, in words for the user. Nothing is refused.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct DiskWarningView {
    pub title: String,
    pub body: String,
}

impl DiskView {
    pub(crate) fn new(disk: DiskUse) -> Self {
        let DiskUse {
            total_bytes,
            used_bytes,
        } = disk;
        let (used, total) = (Self::size(used_bytes), Self::size(total_bytes));
        let warning = disk.almost_full().then(|| DiskWarningView {
            title: "This computer's disk is almost full".to_owned(),
            body: format!(
                "{used} of {total} is used. Once the disk is full, commands \
                 fail and files can't be saved. Ask the agent to delete \
                 files you don't need."
            ),
        });
        let fraction = match total_bytes {
            0 => 0.0,
            _ => (used_bytes as f64 / total_bytes as f64).min(1.0),
        };
        Self {
            label: "Disk".to_owned(),
            usage: format!("{used} of {total} used"),
            used,
            total,
            used_bytes,
            total_bytes,
            fraction,
            warning,
        }
    }

    /// `bytes` in words, as the web's Files page says a file's size: in
    /// units of 1024, to one decimal under 10, e.g. "1.5 GB" or "12 GB".
    fn size(bytes: u64) -> String {
        const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
        match bytes {
            1 => return "1 byte".to_owned(),
            ..1024 => return format!("{bytes} bytes"),
            _ => (),
        }
        let mut size = bytes as f64 / 1024.0;
        let mut unit = 0;
        while size >= 1024.0 && unit < UNITS.len() - 1 {
            size /= 1024.0;
            unit += 1;
        }
        let unit = UNITS[unit];
        if size >= 10.0 {
            return format!("{} {unit}", size.round());
        }
        let shown = format!("{size:.1}");
        let shown = shown.strip_suffix(".0").unwrap_or(&shown);
        format!("{shown} {unit}")
    }
}

/// When a cloud home with no computer gets a new one.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum NextComputer {
    /// With the plan, which isn't active.
    WithPlan,
    /// When the user next uses the home, as the plan is active.
    WhenUsed,
}

/// How far waking the cloud desktop is.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum WakeStep {
    /// lexe.cloud places the desktop on a host.
    Placing,
    /// Still placing after a host that is up would have readied the
    /// desktop, so it waits for lexe.cloud to boot one.
    Booting,
    /// Checking the host runs a release lexe.cloud published.
    Verifying,
    /// Handing the host the desktop's keys.
    Provisioning,
    /// `lexebot` starts.
    Starting,
}

/// Where pairing with a machine is, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PairingState {
    /// Waits for the code.
    NeedsCode {
        /// Why the last code failed.
        error: Option<ErrorView>,
    },
    Checking,
}

/// The computer the agent's tools act on.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum ComputerView {
    /// Asleep, or not started.
    Absent,
    Starting,
    Ready,
    Failed,
}

// --- Credits --- //

/// The account's credit and plan, and what the user may do about them.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct CreditsView {
    /// The same summary for chat and Credits. Present on account reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub summary: Option<CreditsSummary>,
    /// The credit bought or given, in USD micro-dollars, as the server says
    /// it. It never expires, and is spent once the week's allowance is,
    /// while the plan is active.
    pub balance_micro: i64,
    /// The same, in words.
    pub balance: String,
    /// What a credit is worth and what spends credits, as the Credits page
    /// says under its lead: `1,000 credits are worth $1. Credits pay for
    /// your agent's models and web searches, and for the time Cloud's
    /// computer is awake and the data that it sends.` On the free tier, the
    /// balance alone runs the computer, so while it is under a credit, the
    /// words leave the computer out.
    pub worth: String,
    /// Why credit was refused, in words.
    pub why_out_message: Option<String>,
    /// The free tier's day's credits, while the server says them: to an
    /// account without an active plan, while the tier is on and gives some.
    pub free: Option<FreeView>,
    /// Its monthly plan, if it has one.
    pub plan: Option<PlanView>,
    /// Its card and wallets, and which of them pays for what.
    pub methods: MethodsView,
    /// The flow this device follows that connects a wallet, until
    /// `dismiss_connect`.
    pub connect: Option<ConnectView>,
    /// What the user may do now.
    pub can: CanView,
    pub offer: OfferView,
    /// The payment this device started, until `dismiss_payment`.
    pub payment: Option<PaymentView>,
    /// Stripe's page for the card and the renewal, as `open_portal` asks
    /// for it, until `dismiss_payment`.
    pub portal: Option<PortalView>,
    /// The change this device asked for, while the server answers.
    pub changing: Option<CreditsChange>,
}

/// What chat and Credits show from the last read of the account.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct CreditsSummary {
    /// Credits usable by chat. Includes saved credits that can be spent.
    /// Rounds up when spending daily credits is possible, down otherwise.
    /// Zero with Normal or Low is a positive balance under one credit.
    pub left: u64,
    pub refill: Option<CreditsRefill>,
    pub standing: CreditsStanding,
    pub action: CreditsAction,
    pub plan: CreditsPlan,
    /// The monthly price, when the client can show it for this plan.
    pub plan_price: Option<CreditsPlanPrice>,
    pub plan_weekly_credits: u64,
    pub weekly_left: u64,
    /// Non-expiring credits, including those kept while access is paused.
    pub saved: u64,
    /// Outstanding debt, rounded up to whole credits.
    pub owed: u64,
    /// What the daily tier would refill to without an eligibility pause.
    pub daily_credits: Option<u64>,
    /// The amount of a trial grant still waiting to arrive.
    pub trial_waiting: Option<u64>,
    /// Cloud's computer has spent its pool while other homes can still run.
    pub computer_spent: bool,
}

/// Why an account read says it is out of credit.
#[cfg(test)]
pub(crate) fn credit_reason(credits: &CreditsView) -> Option<WhyOut> {
    match credits.summary.as_ref().expect("Account summary").standing {
        CreditsStanding::Out { why } => Some(why),
        _ => None,
    }
}

/// The next credit refill. Times are in Unix seconds.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CreditsRefill {
    Daily { credits: u64, at: u64 },
    Weekly { at: u64 },
}

/// Whether chat can spend and whether its usable credits are low.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CreditsStanding {
    Normal,
    Low,
    Out { why: WhyOut },
}

/// The primary action available in this client.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum CreditsAction {
    SeePlan,
    BuyCredits,
    ReviewPayment,
    AddEmail,
    None,
}

/// The plan's status at the top of Credits. Times are in Unix seconds.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CreditsPlan {
    Free,
    NoPlan,
    Renews {
        at: u64,
    },
    Ends {
        at: u64,
        files_at: Option<u64>,
    },
    Complimentary {
        until: u64,
        files_at: Option<u64>,
    },
    PaymentDue {
        since: u64,
        grace_until: u64,
        paused: bool,
        files_at: Option<u64>,
        failed_price: Option<String>,
    },
    AppleRetrying {
        since: u64,
        files_at: Option<u64>,
    },
    Ended {
        at: u64,
        files_at: Option<u64>,
    },
    Broken {
        at: u64,
    },
    Unknown,
}

/// The monthly plan price or the StoreKit product that supplies it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CreditsPlanPrice {
    Usd { amount: String },
    AppStore { product: String },
}

/// What an account pays with, tagged by its `kind`: the card that Stripe
/// keeps, or a connected wallet by its id, or, for extra credits alone, an
/// invoice that any wallet pays.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PayWith {
    Card,
    Wallet { id: i64 },
    Invoice,
}

impl PayWith {
    /// As the server names it: its method, and a wallet's id.
    pub(crate) fn wire(self) -> (api::PayMethod, Option<i64>) {
        match self {
            Self::Card => (api::PayMethod::Card, None),
            Self::Wallet { id } => (api::PayMethod::Wallet, Some(id)),
            Self::Invoice => (api::PayMethod::Invoice, None),
        }
    }
}

/// An account's card and wallets, and which of them pays for what. The
/// first one added pays for both the plan and extra credits; one added
/// later pays for nothing until picked. Nothing is charged to one that
/// isn't picked for what it pays.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct MethodsView {
    /// The card that Stripe keeps, which its user manages there.
    pub card: Option<CardView>,
    /// Oldest first.
    pub wallets: Vec<WalletView>,
    /// What pays for the plan's months: the card or a wallet.
    pub plan: Option<PayWith>,
    /// What pays for extra credits.
    pub top_up: Option<PayWith>,
}

/// The card that Stripe keeps for the account.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct CardView {
    /// `Visa ending in 4242`, `Card ending in 4242` for a brand this version
    /// doesn't know, `Link`, or `Card` until Stripe says which.
    pub name: String,
}

/// A change of the plan or of what pays, tagged by its `kind`, which this
/// device asked for: `set_plan_method`, `set_renewal` or `remove_wallet`.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CreditsChange {
    PlanMethod,
    Renewal { renews: bool },
    RemoveWallet { id: i64 },
}

/// Why an account can spend nothing: at all, or for
/// [`WhyOut::ComputerSpent`], on Cloud.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum WhyOut {
    /// It has no plan, which spending needs, credit or not.
    NoPlan,
    /// Its plan is due, and paused past its grace: paying for a month from
    /// then brings it back.
    Lapsed,
    /// Its plan ended, as its user turned renewal off or its free time ran
    /// out: restarting it, for a month from then, brings it back.
    Ended,
    /// Its plan lapsed 45 days ago or more, and its computer is deleted.
    Broken,
    /// Its plan is paused while Apple tries again to charge for it.
    Retrying,
    /// Its plan is active, but this week's allowance and the credit are
    /// spent.
    UsedUp,
    /// Its plan is active, but its credit is below zero by what is left of
    /// this week's allowance, or more; or on the free tier, by all of the
    /// day's credits, or more, which pay no debt.
    BelowZero,
    /// On the free tier, the day's credits and the balance are spent, and
    /// the next day's credits will pay.
    DaySpent,
    /// On the free tier, the balance is spent, and the day's credits wait
    /// for the account to show what a farm of accounts can't, as a
    /// confirmed address.
    Door,
    /// On the free tier, the balance is spent, and the day's credits wait
    /// for a device of its person to sign in, as none has for 30 days.
    SignIn,
    /// On the free tier, the balance its cloud computer ran on is spent
    /// while the day's credits are not, which Cloud can't run on, as this
    /// client starts Cloud only with its computer
    /// ([`CreditsSummary::computer_spent`] where it starts Cloud without it).
    ComputerSpent,
    /// Its plan, or the free tier's pause, is in a state this version
    /// doesn't know.
    Unknown,
}

impl WhyOut {
    /// What a refusal for want of credit says of it, to an account whose
    /// credit is `balance_micro` and whose free tier's day is `free`: why,
    /// and what to do about it where the user `pays` for that here
    /// ([`Self::asks`]), else why alone.
    pub(crate) fn message(
        self,
        balance_micro: i64,
        free: Option<&api::FreeStatus>,
        pays: Pays,
    ) -> String {
        let asks = self.asks(pays);
        let message = match (self, asks) {
            (Self::NoPlan | Self::Broken, true) =>
                "lexe.bot needs a plan to run. Start the plan to go on.",
            (Self::NoPlan | Self::Broken, false) =>
                "lexe.bot needs a plan to run.",
            (Self::Lapsed, true) =>
                "Your plan has lapsed. Pay for a month from today to go on.",
            (Self::Ended, true) =>
                "Your plan has lapsed. Restart the plan to go on.",
            (Self::Lapsed | Self::Ended, false) => "Your plan has lapsed.",
            (Self::UsedUp, true) =>
                "This week's credits are used up. Buy credits to go on \
                 now, or wait for the weekly credits to reset.",
            (Self::UsedUp, false) =>
                "This week's credits are used up until they reset.",
            (Self::BelowZero, _) => {
                let below = credit::below_zero_words(balance_micro);
                // Buying credits requires a plan. Free accounts have none.
                let ask = match (asks, free) {
                    (false, _) => "",
                    (true, Some(_)) => " Start the plan to go on.",
                    (true, None) => " Buy credits to go on.",
                };
                return format!("Your balance is {below} below zero.{ask}");
            }
            (Self::Retrying, _) =>
                "Your plan is paused, as the App Store couldn't renew it. \
                 Check the payment method in your Apple account.",
            (Self::DaySpent, _) => "You have used your free credits for now.",
            (Self::Door, _) => {
                let daily = free.map_or(0, |free| free.daily_micro);
                let daily = credit::day_spendable(daily, balance_micro);
                let daily = credit::free_words(daily);
                let ask = if asks {
                    ", or start the plan to go on"
                } else {
                    ""
                };
                return format!(
                    "Add an email address in Settings to get {daily} each \
                     day{ask}."
                );
            }
            (Self::SignIn, _) =>
                "Your free credits were paused while you were away.",
            (Self::ComputerSpent, true) =>
                "You have used the credits your cloud computer runs on. Start \
                 the plan to go on.",
            (Self::ComputerSpent, false) =>
                "You have used the credits your cloud computer runs on.",
            (Self::Unknown, _) => "Your account is out of credit.",
        };
        message.to_owned()
    }

    /// Whether a refusal for it asks for what pays, where the user `pays`:
    /// here, or through Apple. A plan due is paid by the method picked for
    /// it, so a client that sells through Apple asks nothing of it.
    pub(crate) fn asks(self, pays: Pays) -> bool {
        match (self, pays) {
            (_, Pays::Here) => true,
            (Self::Lapsed, Pays::ThroughApple) => false,
            (_, Pays::ThroughApple) => true,
            (_, Pays::Elsewhere) => false,
        }
    }
}

/// The free tier's day's credits, which an account without an active plan
/// gets while the tier is on, in words.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct FreeView {
    /// What the balance pays for, while it is at least a credit, said under
    /// its amount: `Your cloud computer runs on them.`
    pub balance: Option<String>,
    /// What the Routines page says of them: `With a plan, routines on Cloud
    /// run at their set times. Without one, a routine on Cloud runs when
    /// Cloud is next awake.`
    pub routines: String,
    /// What a routine on the cloud home says of its next run: `Runs when
    /// Cloud is next awake. With a plan it runs at its set time.`
    pub routine_wait: String,
}

/// An account's monthly plan.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PlanView {
    pub name: String,
    /// While active, this week's credits.
    pub allowance: Option<AllowanceView>,
    pub standing: PlanStanding,
    /// Where Apple's subscription for it stands, while it has one that Apple
    /// hasn't ended.
    pub apple: Option<AppleRenewal>,
}

/// Where Apple's subscription for a plan stands. Its user turns its renewal
/// on and off at Apple.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum AppleRenewal {
    /// Apple renews it.
    Renews,
    /// Its renewal is off at Apple, which charges nothing more unless its
    /// user turns it back on there. The plan's standing says whether a card
    /// or a wallet renews it.
    Ends,
    /// Apple's charge failed, and Apple tries again: the plan's standing is
    /// `retrying`.
    Retrying,
    /// A state this version doesn't know.
    Unknown,
}

impl From<api::AppleRenewal> for AppleRenewal {
    fn from(renewal: api::AppleRenewal) -> Self {
        match renewal {
            api::AppleRenewal::Renews => Self::Renews,
            api::AppleRenewal::Ends => Self::Ends,
            api::AppleRenewal::Retrying => Self::Retrying,
            api::AppleRenewal::Unknown => Self::Unknown,
        }
    }
}

/// Where a plan stands, and what its user may do about it, tagged by its
/// `kind`. Times are in unix seconds.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlanStanding {
    /// Paid for, or `free`, until `until`. `renews` is its user's switch;
    /// what pays then is `methods.plan`, if it can. Renewal off, its
    /// computer is kept until `breaks_at`, which an older server doesn't
    /// say.
    Active {
        until: u64,
        renews: bool,
        free: bool,
        breaks_at: Option<u64>,
    },
    /// The months paid for ended with renewal on, so a payment is due.
    Due { due: DueView },
    /// It ended at `on`, as its user turned renewal off, or as its `free`
    /// time ran out. `comeback` restarts it.
    Ended {
        on: u64,
        free: bool,
        comeback: ComebackView,
    },
    /// It ended at `on`, long enough ago that its computer is deleted.
    Broken { on: u64 },
    /// Apple's charge for the month from `since` failed, and Apple tries
    /// again. The account spends nothing meanwhile, and its computer is
    /// deleted on or after `breaks_at`, unless a charge succeeds.
    Retrying { since: u64, breaks_at: u64 },
    /// A standing this version doesn't know.
    Unknown,
}

/// What a plan that is due owes, and how the last try to pay it went.
/// Times are in unix seconds.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct DueView {
    /// When the months paid for ended.
    pub since: u64,
    /// Until when the account may spend while it is due.
    pub grace_until: u64,
    /// Past the grace: the account spends nothing until it is paid.
    pub paused: bool,
    /// The months a payment buys, always 1, and what it costs, in words:
    /// `$25`.
    pub months: u32,
    pub price: String,
    /// When its month ends if paid now.
    pub paid_until: u64,
    /// The computer is deleted on or after this, unless it is paid.
    pub breaks_at: u64,
    /// The last failed try, if one failed.
    pub failure: Option<PlanFailureView>,
}

/// A failed try to pay what a plan owes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PlanFailureView {
    /// When it failed, in unix seconds.
    pub at: u64,
    /// The name of the wallet that failed to pay, as it was then; none for
    /// the card.
    pub wallet: Option<String>,
    /// What it tried to charge, in words: `$25`.
    pub price: String,
    /// Why, as the wallet, Stripe or lexe.bot said, if they did.
    pub why: Option<String>,
    /// When it is tried again by itself, in unix seconds; none if it isn't.
    /// `retry_plan` tries at once.
    pub next_attempt_at: Option<u64>,
}

/// How a plan or a payment is paid.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum PayMethod {
    /// Through Apple's In-App Purchase, in the iPhone app.
    Apple,
    /// Through Stripe, by card or by Link.
    Card,
    /// Given by Lexe.
    Comp,
    /// On a dev server, which fakes money.
    Dev,
    /// A Lightning invoice, which any wallet pays: top-ups only.
    Invoice,
    /// The account's connected wallet, over Lightning.
    Wallet,
    /// A method this version doesn't know.
    Other,
}

/// An active plan's allowance this week: a quota, which charges draw on
/// before the credit, not an amount of credit.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct AllowanceView {
    /// The whole week's, in whole credits, without the unit: `5,000`.
    pub size: String,
    /// What is left of it, in whole credits, without the unit: `3,515`, and
    /// `0` once `used_up`. It and the balance, each in whole credits, add up
    /// to what the account may spend.
    pub left: String,
    /// The share of it used, a whole number from 0 to 100, rounded down: 100
    /// only once `used_up`.
    pub percent_used: u8,
    pub used_up: bool,
    /// What the account owes past it, in words: `1,234 credits`, as far
    /// below zero as `left` would read. None for less than 1% of the
    /// allowance or less than a credit.
    pub over: Option<String>,
    /// When the next week's allowance starts, in unix seconds.
    pub resets_at: u64,
}

/// What brings a lapsed plan back: a payment for a month from its day.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ComebackView {
    /// The months it pays for: always 1.
    pub months: u32,
    /// What it costs, in words: `$25`.
    pub price: String,
    /// When the months end if paid now, with any free after them, in unix
    /// seconds.
    pub paid_until: u64,
    /// When the plan breaks, in unix seconds, and its computer is deleted.
    pub breaks_at: u64,
}

/// A connected wallet.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct WalletView {
    /// The server's id for it, never reused, by which intents name it. 0
    /// from an older server.
    pub id: i64,
    pub kind: WalletKind,
    pub name: String,
    /// In unix seconds.
    pub connected_at: u64,
    /// When its connection expires, in unix seconds, if it does.
    pub expires_at: Option<u64>,
    pub standing: WalletStanding,
    /// It can be charged: it is `ready` or `retrying`.
    pub pays: bool,
}

/// How a wallet is connected.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum WalletKind {
    /// LexeConnect, to a Lexe wallet.
    Lexe,
    /// Nostr Wallet Connect.
    Nwc,
    /// A kind this version doesn't know.
    Other,
}

/// Whether a wallet can pay, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WalletStanding {
    /// It pays when charged.
    Ready,
    /// It failed the plan's renewal, as `why` says, which is tried again at
    /// `at`, in unix seconds.
    Retrying { why: String, at: u64 },
    /// Its connection was revoked, or can't be opened, as `why` says: it
    /// pays nothing until it is connected again.
    Revoked { why: String },
    /// Its connection expired at `expires_at`: it pays nothing until it is
    /// connected again.
    Expired,
    /// It is connected to be read alone, and pays nothing: staging asks no
    /// more of a Lexe wallet.
    ReadOnly,
    /// A standing this version doesn't know, of which the UI says nothing.
    Unknown,
}

/// A flow that connects a wallet.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ConnectView {
    pub by: ConnectBy,
    pub state: ConnectState,
    /// The wallet it connects again, by its id, which the new connection
    /// replaces.
    pub replaces: Option<i64>,
    /// Once connected, which wallet it is, by its id.
    pub wallet: Option<i64>,
}

/// How a flow connects a wallet, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectBy {
    /// LexeConnect, to a Lexe wallet.
    Lexe,
    /// Nostr Wallet Connect, approved in `wallet`: none for a flow another
    /// page started, as when a wallet's page returns to a new one.
    Nwc { wallet: Option<NwcWallet> },
    /// An NWC connection string the user pasted.
    Pasted,
}

/// Where a flow that connects a wallet stands, tagged by its `kind`. A
/// pasted string goes from `starting` to `connected` or `failed`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConnectState {
    /// Asking the server for it.
    Starting,
    /// Waiting for the user to approve it in their wallet: the UI opens
    /// `link`, or shows it as a QR code for their phone, until
    /// `expires_at`, in unix seconds by this device's clock. Whoever has the
    /// link could take the flow in the user's place.
    Open {
        link: Secret,
        expires_at: u64,
    },
    /// The wallet's page returned its approval, which the server checks.
    Completing,
    /// The wallet is connected, as `credits.methods` shows, and `wallet`
    /// names.
    Connected,
    /// The wallet was refused, as `why` says.
    Rejected {
        why: Option<String>,
    },
    /// Nobody approved it in time.
    Expired,
    Failed {
        error: ErrorView,
    },
}

/// The NWC wallets the user may pick, each of which a UI connects the one
/// way it can, by `connect_wallet`:
/// - Alby Hub and Coinos by `nwc`: the user approves on the wallet's page,
///   which returns them to `/connect/nwc/return`.
/// - Alby Go by `nwc`: the user approves in its app, which opens the link, a
///   `nostr+walletauth` URI, and the server hears of it.
/// - Zeus, Primal and any other by `pasted`: the wallet makes a connection
///   string that the user pastes, and the pick only names it.
///
/// The server gives a link for any of them, but only these three approve
/// by one.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum NwcWallet {
    /// Alby Hub.
    Alby,
    AlbyGo,
    Coinos,
    /// Any other wallet.
    Other,
    Primal,
    Zeus,
}

/// What the user may do now.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct CanView {
    /// Connect a wallet, as the offer takes one, for the plan or extra
    /// credits.
    pub connect_wallet: bool,
    /// Add a card, as the offer takes one, and none is saved.
    pub add_card: bool,
    /// Buy extra credits by an invoice, as the offer takes one.
    pub invoice: bool,
}

/// What lexe.bot offers: its plan, and top-ups of credit. Each amount is in
/// USD cents, and in words.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct OfferView {
    /// A month of the plan: `$25`.
    pub plan_price: String,
    /// The plan's weekly allowance: `5,000 credits`.
    pub allowance: String,
    /// The same, as the plan's: `5,000 weekly credits`.
    pub weekly: String,
    /// The least a top-up may be.
    pub top_up_min_cents: i64,
    pub top_up_min: String,
    /// What a UI suggests a top-up be.
    pub top_up_default_cents: i64,
    pub top_up_default: String,
    /// The most a top-up may be.
    pub top_up_max_cents: i64,
    pub top_up_max: String,
    /// Whether a Lexe wallet connects here to be read alone, so that it
    /// pays nothing.
    pub lexe_read_only: bool,
    /// The months free after those the account's first payment for the plan
    /// pays for. 0 once it has paid, or where none are offered.
    pub plan_free_months: u32,
    /// What a web search is charged: `75 credits`. `None` if the server
    /// gives no price.
    pub search_price: Option<String>,
    /// What the iPhone app sells through Apple, where the server takes
    /// Apple's payments.
    pub apple: Option<AppleOfferView>,
}

/// What the iPhone app sells through Apple's In-App Purchase, as the ids of
/// its products at Apple, whose prices StoreKit gives.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct AppleOfferView {
    /// The account's UUID, which the app starts each purchase with, as
    /// StoreKit's `appAccountToken`.
    pub account_token: String,
    /// The plan, as a subscription that renews monthly.
    pub plan_product: String,
    /// Packs of credit, smallest first.
    pub packs: Vec<ApplePackView>,
}

/// A pack of credit that Apple sells.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ApplePackView {
    pub product: String,
    /// The credit it adds, in words: `10,000 credits`.
    pub credit: String,
}

/// What became of a purchase that the iPhone app sent to lexe.bot.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[serde(rename_all = "snake_case")]
pub enum AppleOutcome {
    /// Added to this account now.
    Credited,
    /// Added already: the app sent it before, or lexe.bot heard of it from
    /// Apple.
    Already,
    /// It belongs to another lexe.bot account, which it was added to.
    OtherAccount,
    /// Bought in Apple's sandbox, as a test build buys: nothing was charged,
    /// and nothing was added.
    Sandbox,
    /// lexe.bot refused it, so nothing was added.
    Refused,
    /// Bought with an offer lexe.bot can't read yet, so nothing was added:
    /// the app leaves it unfinished, to send it again.
    Unread,
    /// An outcome this version doesn't know.
    Unknown,
}

impl From<api::AppleOutcome> for AppleOutcome {
    fn from(outcome: api::AppleOutcome) -> Self {
        match outcome {
            api::AppleOutcome::Credited => Self::Credited,
            api::AppleOutcome::Already => Self::Already,
            api::AppleOutcome::OtherAccount => Self::OtherAccount,
            api::AppleOutcome::Sandbox => Self::Sandbox,
            api::AppleOutcome::Refused => Self::Refused,
            api::AppleOutcome::Unread => Self::Unread,
            api::AppleOutcome::Unknown => Self::Unknown,
        }
    }
}

/// A payment this device started: on Stripe's page, or by the connected
/// wallet, or one under way that a new payment waits on.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PaymentView {
    pub purpose: PaymentPurpose,
    pub method: PayMethod,
    /// What it costs, in words: `$50`. None for a card saved alone, and for
    /// the plan until the server says.
    pub price: Option<String>,
    /// The months of the plan it buys, once the server says.
    pub months: Option<u32>,
    /// The credit a top-up buys, in words: `25,000 credits`.
    pub buys: Option<String>,
    /// What it costs over Lightning, in sats, once the server says.
    pub sats: Option<u64>,
    pub state: PaymentState,
    /// The wallet it charges, by name, if known.
    pub wallet: Option<String>,
}

/// What a payment is for.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum PaymentPurpose {
    Plan,
    TopUp,
    /// A card saved, for nothing now: by `set_plan_method` or `add_card`.
    Card,
}

/// Where a payment is, tagged by its `kind`. Only the server's word marks
/// it paid, which the client reads while its page is open or its charge
/// under way.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PaymentState {
    /// Asking the server for Stripe's page or the wallet's charge, or
    /// asking again.
    Starting,
    /// Stripe's page, which the UI opens at `url`, until it closes at
    /// `expires_at`, in unix seconds.
    Ready { url: String, expires_at: u64 },
    /// The connected wallet is being charged, which may take a while:
    /// there is no page to open. It stays so until the server says it was
    /// paid or failed.
    Charging,
    /// A Lightning invoice for `sats`, which the UI shows to pay from any
    /// wallet, until it expires at `expires_at`, in unix seconds. Then it
    /// shows `expired`, though a payment the server says came in time
    /// still shows `paid`.
    Invoice {
        invoice: String,
        sats: u64,
        expires_at: u64,
    },
    /// A charge of the wallet whose answer never came, which may have gone
    /// through. `check_payment` asks again as before, which charges nothing
    /// more if it did: the UI's "Try again". `dismiss_payment` forgets it
    /// once a read of the credit since it was asked shows what it bought;
    /// until then the payment stays, with `cant_check`.
    Unconfirmed {
        /// `dismiss_payment` came before such a read: the UI says the
        /// credit can't be checked now.
        cant_check: bool,
    },
    /// For the plan, when the months it bought end, in unix seconds; none
    /// for a card saved alone, or a top-up.
    Paid { paid_until: Option<u64> },
    Failed {
        error: ErrorView,
        /// Why, in `error`'s words, unless those only say that it failed.
        why: Option<String>,
    },
    /// Its page closed unpaid.
    Expired,
}

impl PaymentState {
    /// Failed, for the reason that `error` says.
    pub(crate) fn failed(error: ErrorView) -> Self {
        let why = Some(error.message.clone());
        Self::Failed { error, why }
    }
}

/// Stripe's page for the card and the renewal, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PortalView {
    /// Asking the server for it.
    Starting,
    /// Its `url`, good for one visit, which the UI opens.
    Ready {
        url: String,
    },
    Failed {
        error: ErrorView,
    },
}

/// The account's credit history, newest first, as `open_credits` reads it,
/// a page at a time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct CreditHistoryView {
    /// What the account has: as the history's first page said it, or the
    /// account since, whichever is newer.
    pub credits: Option<CreditsView>,
    pub entries: Vec<CreditEntryView>,
    /// Whether older entries remain, which `more_credits` reads.
    pub more: bool,
    /// Whether a page is being read.
    pub loading: bool,
    /// Why the last read failed. `more_credits` tries an older page again,
    /// or `refresh_credits` the first.
    pub error: Option<ErrorView>,
}

/// A line of the credit history.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct CreditEntryView {
    pub kind: CreditKind,
    /// In unix seconds: when a payment or adjustment was made, or, where
    /// `day`, the time of the latest charge of the UTC day whose usage it
    /// sums, in that day.
    pub at: u64,
    pub day: bool,
    /// In USD micro-dollars: positive for credit, negative for a charge,
    /// all of it, whatever paid for it.
    pub micro: i64,
    /// The same, in words with its sign: `+5,000 credits`, `−1 credit`.
    /// None for a payment for the plan, which buys no credit.
    pub amount: Option<String>,
    /// What a payment or a top-up paid, in words: `$25`.
    pub paid: Option<String>,
    /// The months a payment for the plan bought.
    pub period: Option<PeriodView>,
    /// What paid for a day's usage.
    pub from: Option<DrawnFrom>,
    /// The part of a credit that paid what the account owed, in words:
    /// `1,234 credits`. None for less than a credit.
    pub owed: Option<String>,
    /// An adjustment's reason.
    pub note: Option<String>,
}

/// What a credit entry is.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum CreditKind {
    /// A payment for the plan.
    Payment,
    /// Credit bought.
    TopUp,
    /// Credit or a debit by Lexe's hand.
    Adjustment,
    /// A day's use of the cloud home's computer.
    Compute,
    /// A day's use of models.
    Models,
    /// A day's web searches.
    WebSearch,
    /// One this version doesn't know.
    Other,
}

/// Months of the plan, in unix seconds.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct PeriodView {
    pub from: u64,
    pub to: u64,
}

/// What paid for a day's usage, tagged by its `kind`: the week's
/// allowance, which is drawn on first, the credit, or both.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DrawnFrom {
    Allowance,
    Credits,
    Both {
        /// The part the credit paid, in words without a sign: `144 credits`.
        credits: String,
    },
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{api::ModelInfo, ids::ModelId};
    use serde_json::json;

    use super::*;

    /// A model with `price`'s input and output micro-dollars per million
    /// tokens, if priced, and a cached input price, which a turn leaves out.
    fn model(id: &str, price: Option<(u64, u64)>) -> ModelInfo {
        ModelInfo {
            id: ModelId::from(id),
            name: id.to_uppercase(),
            list_price: price.map(|(input_micro, output_micro)| ModelPrice {
                input_micro,
                output_micro,
                cached_input_micro: Some(1),
            }),
            price: None,
            sees_images: false,
            efforts: Vec::new(),
            free: false,
            level: PrivacyLevel::Tee,
        }
    }

    /// Sends go unasked in a chat only while changes do, so beside an
    /// approval mode that asks, the setting speaks of routines alone.
    #[test]
    fn a_send_setting_says_where_it_sends_unasked() {
        let detail = |mode, approval| SendView::new(mode, approval).detail;
        let asks = detail(SendMode::Ask, ApprovalMode::Ask);
        assert_eq!(asks, detail(SendMode::Ask, ApprovalMode::Auto));
        assert!(asks.starts_with("The agent asks before it sends a mail"));

        let routines = detail(SendMode::Auto, ApprovalMode::Ask);
        assert!(routines.starts_with("The agent still asks in a chat"));
        assert!(routines.contains("A routine that goes ahead"));

        let everywhere = detail(SendMode::Auto, ApprovalMode::Auto);
        assert!(everywhere.starts_with("The agent sends mail from your"));
    }

    /// Where the agent offers to connect mail, only a setting that asks says
    /// that it always does. Each other says that a send may go unasked, and
    /// names the section of Settings where the user has it ask.
    #[test]
    fn a_send_setting_says_what_connecting_mail_allows() {
        let always = "always asks";
        let unasked = "without asking";
        for approval in [ApprovalMode::Ask, ApprovalMode::Auto] {
            let asks = SendView::new(SendMode::Ask, approval).mail;
            assert!(asks.contains(always), "{asks}");
            assert!(!asks.contains(unasked), "{asks}");

            let mail = SendView::new(SendMode::Auto, approval).mail;
            assert!(!mail.contains(always), "{mail}");
            assert!(mail.contains(unasked), "{mail}");
            let there = "change this under \"Agent\" in Settings.";
            assert!(mail.ends_with(there), "{mail}");
        }
    }

    fn costs(models: Vec<ModelInfo>) -> Vec<Option<f64>> {
        let default = models[0].id.clone();
        let response = ModelsResponse {
            models,
            default,
            outside: Vec::new(),
        };
        let views = ModelView::list(response).into_iter();
        views.map(|view| view.relative_cost).collect()
    }

    /// The cheapest is 1, and each other is its 3:1 turn against the
    /// cheapest's, however they are ordered; a model without a price has
    /// none.
    #[test]
    fn costs_are_against_the_cheapest_turn() {
        let models = vec![
            // Its turn is 3 * 3 + 8.5 = 17.5 against 3 * 1 + 2 = 5, where a
            // 1:1 turn would give 11.5 against 3.
            model("glm", Some((3_000_000, 8_500_000))),
            model("deepseek", Some((1_000_000, 2_000_000))),
            model("qwen", None),
            model("kimi", Some((4_000_000, 20_000_000))),
        ];
        assert_eq!(costs(models), [Some(3.5), Some(1.0), None, Some(6.4)]);
    }

    /// A cost needs two models with a price, and the cheapest not free.
    #[test]
    fn a_cost_needs_another_to_compare() {
        let alone = vec![model("glm", Some((3_000_000, 8_500_000)))];
        assert_eq!(costs(alone), [None]);
        let unpriced = vec![
            model("glm", Some((3_000_000, 8_500_000))),
            model("qwen", None),
        ];
        assert_eq!(costs(unpriced), [None, None]);
        let free =
            vec![model("free", Some((0, 0))), model("glm", Some((1, 1)))];
        assert_eq!(costs(free), [None, None]);
    }

    /// Each model's price in credits, as the server gives it. Recent text
    /// is at the cached input price, or the input price where a model has
    /// none apart.
    #[test]
    fn prices_read_in_credits() {
        let priced = |id, cached_input_micro| {
            let mut model = model(id, None);
            model.price = Some(ModelPrice {
                input_micro: 2_700_000,
                output_micro: 8_625_000,
                cached_input_micro,
            });
            model
        };
        let response = ModelsResponse {
            models: vec![
                priced("glm", Some(675_000)),
                priced("uncached", None),
                model("qwen", None),
            ],
            default: ModelId::from("glm"),
            outside: Vec::new(),
        };
        let prices = ModelView::list(response)
            .into_iter()
            .map(|view| view.price)
            .collect::<Vec<_>>();

        let price = |per_words: &str, per_tokens: &str| PriceView {
            per_words: per_words.to_owned(),
            per_tokens: per_tokens.to_owned(),
        };
        let glm = ModelPriceView {
            reads: price("3.8", "2,700"),
            recent: price("0.9", "675"),
            writes: price("12.1", "8,625"),
        };
        let uncached = ModelPriceView {
            recent: glm.reads.clone(),
            ..glm.clone()
        };
        assert_eq!(prices, [Some(glm), Some(uncached), None]);
    }

    /// A model's efforts show in the order the server lists them, and one
    /// without any shows none, as does each of a server from before efforts.
    #[test]
    fn a_model_shows_its_efforts_in_order() {
        let response = json!({
            "models": [
                {
                    "id": "flash",
                    "name": "Flash",
                    "efforts": ["none", "low", "high", "xhigh", "max"],
                },
                { "id": "llama", "name": "Llama", "efforts": [] },
                { "id": "older", "name": "Older" },
            ],
            "default": "flash",
        });
        let response = serde_json::from_value(response).unwrap();
        let views = ModelView::list(response).into_iter();
        let efforts = views.map(|view| view.efforts).collect::<Vec<_>>();
        let flash = ["none", "low", "high", "xhigh", "max"].map(str::to_owned);
        assert_eq!(efforts, [flash.to_vec(), Vec::new(), Vec::new()]);
    }

    /// A server from before list prices gives models a client shows
    /// without a cost, and one from before images models that see none.
    #[test]
    fn an_older_servers_models_have_no_cost() {
        let older = json!({
            "models": [
                { "id": "glm-5.3", "name": "GLM 5.3" },
                { "id": "kimi-k3", "name": "Kimi K3" },
            ],
            "default": "kimi-k3",
        });
        let older = serde_json::from_value::<ModelsResponse>(older).unwrap();
        let views = ModelView::list(older);
        let views = views.iter().map(|view| {
            let id = view.id.as_str();
            (id, view.default, view.relative_cost, view.sees_images)
        });
        assert_eq!(
            views.collect::<Vec<_>>(),
            [
                ("glm-5.3", false, None, false),
                ("kimi-k3", true, None, false)
            ]
        );
    }

    /// A disk's words and bar, and its warning at 90 % used or under
    /// 1 GiB free, whichever comes first; none below both.
    #[test]
    fn a_disk_says_its_use_and_warns_once_almost_full() {
        const GIB: u64 = 1 << 30;
        let view = |total_bytes, used_bytes| {
            DiskView::new(DiskUse {
                total_bytes,
                used_bytes,
            })
        };

        let third = view(30 * GIB, 10 * GIB);
        assert_eq!(third.label, "Disk");
        assert_eq!(third.usage, "10 GB of 30 GB used");
        assert_eq!(
            (third.used.as_str(), third.total.as_str()),
            ("10 GB", "30 GB")
        );
        assert_eq!((third.used_bytes, third.total_bytes), (10 * GIB, 30 * GIB));
        assert!((third.fraction - 1.0 / 3.0).abs() < 1e-9);
        assert_eq!(third.warning, None);

        let warning = DiskWarningView {
            title: "This computer's disk is almost full".to_owned(),
            body: "36 GB of 40 GB is used. Once the disk is full, commands \
                   fail and files can't be saved. Ask the agent to delete \
                   files you don't need."
                .to_owned(),
        };
        assert_eq!(view(40 * GIB, 36 * GIB).warning, Some(warning));
        assert_eq!(view(40 * GIB, 36 * GIB - 1).warning, None);
        // Under 1 GiB free on a large disk, and on one under 10 GiB before
        // it is 90 % used
        assert!(view(1 << 40, (1 << 40) - GIB / 2).warning.is_some());
        assert!(view(8 * GIB, 7 * GIB + 1).warning.is_some());
        assert_eq!(view(8 * GIB, 7 * GIB).warning, None);
    }

    /// Sizes in words, as the web's Files page says a file's.
    #[test]
    fn sizes_read_as_on_the_files_page() {
        let cases = [
            (0, "0 bytes"),
            (1, "1 byte"),
            (1023, "1023 bytes"),
            (1024, "1 KB"),
            (1536, "1.5 KB"),
            (10 * 1024 - 1, "10 KB"),
            (5 << 30, "5 GB"),
            ((39 << 30) + (1 << 29), "40 GB"),
            (2 << 40, "2 TB"),
        ];
        for (bytes, words) in cases {
            assert_eq!(DiskView::size(bytes), words, "{bytes}");
        }
    }

    /// A reset's date reads as lexe.bot's mails write it, in UTC, across
    /// leap days and a century that has none.
    #[test]
    fn dates_read_as_the_mails_write_them() {
        let cases = [
            (0, "January 1, 1970"),
            (951_782_400, "February 29, 2000"),
            (1_709_251_199, "February 29, 2024"),
            (1_795_000_000, "November 18, 2026"),
            (1_798_675_199, "December 30, 2026"),
            (4_107_542_399, "February 28, 2100"),
            (4_107_542_400, "March 1, 2100"),
        ];
        for (secs, date) in cases {
            assert_eq!(ErrorView::date(secs), date, "{secs}");
        }
        let notice = ErrorView::account_reset(Some(1_795_000_000)).message;
        let words = "This account was reset on November 18, 2026. Sign in \
                     with the account's new password.";
        assert_eq!(notice, words);
    }

    /// The app's and the web's tests of adding a computer show this sentence
    /// as it is, so a change to it changes them.
    #[test]
    fn an_outdated_lexebot_is_refused_in_these_words() {
        let words = "Update lexebot on that computer, then try again.";
        let refusal = ErrorView::new(ErrorKind::Other, words);
        assert_eq!(ErrorView::lexebot_outdated(), refusal);
    }
}
