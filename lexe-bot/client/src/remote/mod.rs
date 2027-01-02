//! The real backend: lexe.bot's servers and lexe.cloud's, over the
//! [`Platform`].
//!
//! - [`accounts`]: signing up, in and out, locking, recovering, and the
//!   password.
//! - [`blobs`]: the files attached to messages.
//! - [`cloud`]: waking and provisioning the cloud home.
//! - [`http`]: the servers' APIs.
//! - [`payments`]: paying on Stripe's pages, and the Customer Portal.
//! - [`sessions`]: the agent sessions with the homes, and pairing.
//! - [`sync`]: the replica of the log, and appending to it.
//! - [`wallet`]: connecting a wallet, and disconnecting it.
//!
//! What the device keeps, through the platform: its own identity and the
//! account's seed as secrets, the latter where the platform keeps secrets
//! safely or the user chose to stay unlocked, and the account's sealed seed,
//! so that it can unlock offline.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use futures_channel::{
    mpsc::{self, UnboundedSender},
    oneshot,
};
use futures_util::{
    StreamExt,
    future::{self, AbortHandle, Abortable},
    lock::Mutex as AsyncMutex,
};
use lexe_bot_core::{
    api::{
        AuthRequest, AuthResponse, BotErrorKind, HomeStatus, ModelsResponse,
        SignedPayload, SignedRequest, WakeTimings,
    },
    deploy::{self, NoSiteName},
    ids::{AccountNumber, HomeId},
    keys::{KdfParams, SealedSeed},
    log::{HomeKind, model::Model},
    session::{ShareOutcome, ToHome},
};
use lexe_cloud_core::{api::SiteName, hostd_api::HostdErrorKind};
use lexe_crypto::{
    ed25519,
    rng::{RngExt, SysRng},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    account::{AccountState, Paying},
    client::{
        Account, Answer, Backend, Client, Effect, File, Inner, Session, State,
    },
    config::Config,
    connections::{self, ConnectFlow},
    copies::{CopyJob, WATCH_EVERY},
    intent::{Intent, Secret},
    keys::{Device, Keys},
    platform::{
        self, BoxFuture, DEVICE_SECRET, Lease, MaybeSendSync, Platform,
        PlatformError, SeedKept,
    },
    remote::{
        accounts::{AwaitingCode, EmailFlow, NewRecovery},
        http::{ApiError, Http, Server},
        outbox::Keep,
        sessions::{Command, Start},
    },
    search,
    verification::{Host, Verification},
    view::{AttachmentView, ErrorKind, ErrorView, HomeState},
};

mod accounts;
mod apple;
mod attach;
mod blobs;
mod cloud;
mod copies;
mod credits;
mod desktop;
mod feedback;
mod home_keys;
mod http;
mod outbox;
mod payments;
mod reports;
mod sessions;
mod sync;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod test;
mod unattended;
mod verification;
mod wallet;

impl Client {
    /// A client of `config`'s servers, on `platform`. Fails if
    /// `config.cloud_url` names no site ([`deploy::site_name`]).
    pub fn new(
        config: Config,
        platform: Arc<dyn Platform>,
    ) -> Result<Self, NoSiteName> {
        let backend = Remote {
            cloud_site: deploy::site_name(&config.cloud_url)?,
            config: Arc::new(config),
            shared: Arc::new(Mutex::new(Shared::default())),
        };
        let backend = Box::new(backend);
        Ok(Self::with_backend(platform, Session::Starting, backend))
    }
}

struct Remote {
    config: Arc<Config>,
    /// The name of the site at `config.cloud_url`.
    cloud_site: SiteName,
    shared: Arc<Mutex<Shared>>,
}

/// What the backend's tasks share, besides the client's state.
#[derive(Default)]
struct Shared {
    device: Option<Device>,
    account: Option<StoredAccount>,
    /// The last load failed on what the device keeps, which only
    /// `reset_device` then forgets.
    unreadable: bool,
    /// lexe.bot's bearer token for the account key.
    token: Option<Token>,
    /// While one request mints that token, the others that wait for it.
    minting: Option<Vec<oneshot::Sender<()>>>,
    /// Serialize release floor and proof updates across desktop, service
    /// and key host checks. Network requests stay outside this lock.
    verification: Arc<AsyncMutex<()>>,
    /// lexe.cloud's for the user key.
    cloud_token: Option<Token>,
    /// While lexe.bot says that no account has the account key.
    unknown_key: Option<UnknownKey>,
    /// A sign-up or a sign-in by email, while the session awaits its code.
    awaiting: Option<AwaitingCode>,
    /// The new email that the unlocked account's `set_email` mailed a code
    /// to.
    email_flow: Option<EmailFlow>,
    /// The new recovery code that the unlocked account's
    /// `replace_recovery_code` made, until sent or dropped.
    new_recovery: Option<NewRecovery>,
    /// Counts the ends of unlocked sessions, and the starts of attempts to
    /// open one: what a task working for an earlier one finds changed.
    epoch: u64,
    /// The unlocked account's, while there is one.
    unlocked: Option<Unlocked>,
    /// The unlocked account's tasks, which end with it.
    tasks: Vec<Task>,
    /// The cloud homes waking, each by one task, with whether a wake asked
    /// for since makes a computer, if one was.
    waking: BTreeMap<HomeId, Option<bool>>,
    /// The homes whose `lexebot` should join the relay soon: the cloud homes
    /// this client woke, and the homes whose session closed after it opened.
    starting: BTreeMap<HomeId, Start>,
    /// The sessions that try their home or wait to try it again, each until
    /// told that the home is up.
    session_retries: BTreeMap<HomeId, oneshot::Sender<()>>,
    /// The cloud homes whose start failed, which show why until a wake or
    /// their session opens.
    failed_starts: BTreeSet<HomeId>,
    /// The cloud homes' wakes not reported yet, each by when it began, in
    /// unix milliseconds, with its steps so far.
    timed_wakes: BTreeMap<HomeId, (u64, WakeTimings)>,
    /// Each cloud home's tenant follower, by the token it holds while it is
    /// the home's one.
    following: BTreeMap<HomeId, Arc<()>>,
    /// What the server last said of the homes, once a read has.
    listed_homes: Option<Vec<HomeStatus>>,
    /// The machine homes whose key this session sends lexe.bot, or sent, or
    /// had refused.
    keys_taken: BTreeSet<HomeId>,
    /// The homes' sessions, each a task that takes [`Command`]s.
    sessions: BTreeMap<HomeId, UnboundedSender<Command>>,
    /// Tells the outbox's keeper that the outbox changed.
    outbox: Option<UnboundedSender<Keep>>,
    /// Tells the sync that the user acted.
    sync_retries: Option<UnboundedSender<()>>,
    /// The unlocked account's files to upload, which one task uploads in
    /// turn.
    uploads: Option<UnboundedSender<(File, Answer<AttachmentView>)>>,
    /// What the unlocked account asks of the copies of the homes' files,
    /// which one task does in turn.
    copies: Option<UnboundedSender<CopyJob>>,
    /// The account's intents, which one task runs in turn.
    intents: Option<UnboundedSender<Job>>,
    /// One pending wake for the homes poll, shared by all chats.
    turns: Option<mpsc::Sender<()>>,
    /// Serialize account reads, including those outside the homes poll.
    account_reads: Arc<AsyncMutex<()>>,
    /// Asks the task that reads the last payment started to read it now.
    payment_checks: Option<UnboundedSender<()>>,
    /// This client's hold on what the device keeps, while it has it.
    lease: Option<Lease>,
}

/// What the task that runs the account's intents does, in turn.
enum Job {
    Intent(Intent),
    /// Resets the account of the mailed link `token`, and answers.
    Reset {
        token: Secret,
        password: Secret,
        answer: Answer<()>,
    },
    /// Another client asked for the lease.
    Release,
    /// lexe.bot said that the unlocked account `epoch` names was deleted or
    /// reset, which `notice` tells the user.
    Gone {
        epoch: u64,
        notice: ErrorView,
    },
    /// A read of the unlocked account `epoch` names found `email` as its
    /// email, which the device keeps unless it has it.
    KeepEmail {
        epoch: u64,
        email: Option<String>,
    },
    /// lexe.bot said that this client is too old, in these words.
    UpdateRequired(String),
    /// Another client opened what this device keeps in a newer layout.
    NewerLayout,
}

/// Tells the task that runs the account's intents that the unlocked account
/// `epoch` names was deleted or reset.
#[derive(Clone)]
struct Gone {
    epoch: u64,
    jobs: UnboundedSender<Job>,
}

/// Tells the task that runs the intents that lexe.bot said this client is
/// too old.
#[derive(Clone)]
struct Outdated(Arc<Mutex<Shared>>);

/// What the device keeps of its account: enough to unlock it offline.
#[derive(Clone, Serialize, Deserialize)]
struct StoredAccount {
    number: AccountNumber,
    email: Option<String>,
    kdf: KdfParams,
    sealed_seed: SealedSeed,
    /// The account's sign-in generation when the device signed in, or last
    /// changed the password: a token's answer with a later one means the
    /// password changed since. Absent, as a device
    /// signed in before there was one keeps it, it is 0.
    #[serde(default)]
    sign_in_generation: u64,
}

/// An error as the device keeps it, apart from [`ErrorView`], which changes
/// with the views. Its kind is kept as written, so that one that a later
/// build wrote, which this one doesn't know, loads as `other`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct KeptError {
    kind: String,
    message: String,
}

impl KeptError {
    fn of(error: &ErrorView) -> Self {
        let kind = serde_json::to_value(error.kind).expect("Kinds serialize");
        Self {
            kind: kind.as_str().unwrap_or_default().to_owned(),
            message: error.message.clone(),
        }
    }

    fn view(&self) -> ErrorView {
        let kind = serde_json::from_value(self.kind.as_str().into());
        ErrorView::new(kind.unwrap_or(ErrorKind::Other), self.message.clone())
    }
}

/// An unlocked account, as the tasks working for it hold it: its own keys,
/// and the epoch that names it, so that no task reaches another's.
#[derive(Clone)]
struct Unlocked {
    epoch: u64,
    keys: Arc<Keys>,
}

/// A task of an unlocked account's.
struct Task {
    abort: AbortHandle,
    /// Ends once the task has.
    done: oneshot::Receiver<()>,
}

/// A bearer token, until it expires.
struct Token {
    token: String,
    /// Unix seconds.
    expires_at: u64,
}

/// lexe.bot's refusal of the account key, as no account has it.
/// [`Ctx::token`] asks again only once `until_ms` passes.
struct UnknownKey {
    until_ms: u64,
    /// The wait that `until_ms` was drawn from at random, which the next
    /// refusal doubles.
    wait: Duration,
}

/// What a backend task works with.
#[derive(Clone)]
struct Ctx {
    client: Weak<Inner>,
    platform: Arc<dyn Platform>,
    config: Arc<Config>,
    shared: Arc<Mutex<Shared>>,
    bot: Http,
    cloud: Http,
    /// The name of lexe.cloud's site, which each request signed for
    /// lexe.cloud names.
    cloud_site: SiteName,
    /// The unlocked account the task works for, if any.
    me: Option<Unlocked>,
}

/// Why a backend task stopped.
#[derive(Debug, thiserror::Error)]
enum TaskError {
    #[error(transparent)]
    Api(#[from] ApiError),
    #[error(transparent)]
    Platform(#[from] PlatformError),
    /// The client is gone, or the account locked or signed out.
    #[error("Stopped")]
    Stopped,
    /// The cloud home's host issued another provision key in place of the
    /// one a request was sealed to: see [`Self::of_sealed`].
    #[error("The provision key was replaced: {0}")]
    KeyReplaced(ApiError),
    /// The provision key a request was sealed to was used up, or expired:
    /// see [`Self::of_sealed`].
    #[error("The provision key was used up: {0}")]
    KeyUsed(ApiError),
    #[error("{}", .0.message)]
    Other(ErrorView),
}

impl Backend for Remote {
    fn start(&self, inner: &Arc<Inner>) {
        let ctx = self.ctx(inner);
        let (intents, mut queued) = mpsc::unbounded();
        ctx.lock().intents = Some(intents);
        let watcher = ctx.clone();
        ctx.platform.spawn(Box::pin(async move {
            watcher.platform.newer_layout().await;
            if let Some(intents) = &watcher.lock().intents {
                let _ = intents.unbounded_send(Job::NewerLayout);
            }
        }));
        let runner = ctx.clone();
        runner.spawn_guarded(Box::pin(async move {
            if ctx.take_lease().await {
                ctx.start().await;
            }
            // One at a time, so that what one keeps can't race another's.
            while let Some(job) = queued.next().await {
                match job {
                    Job::Intent(intent) => ctx.account(intent).await,
                    Job::Reset {
                        token,
                        password,
                        answer,
                    } => {
                        let reset = ctx.reset_account(token, password).await;
                        let _ = answer.send(reset.map_err(|e| e.view()));
                    }
                    Job::Release => ctx.release().await,
                    Job::Gone { epoch, notice } =>
                        ctx.forget_gone(epoch, notice).await,
                    Job::KeepEmail { epoch, email } =>
                        ctx.keep_read_email(epoch, email).await,
                    // Nothing more runs until the client starts again.
                    Job::UpdateRequired(message) =>
                        return ctx.update_required(message).await,
                    Job::NewerLayout => ctx.newer_layout().await,
                }
            }
        }));
    }

    fn run(&self, inner: &Arc<Inner>, effect: Effect) {
        let ctx = self.ctx(inner);
        let effect = match effect {
            Effect::Account(intent) => return ctx.queue(Job::Intent(intent)),
            Effect::Reset {
                token,
                password,
                answer,
            } => {
                let job = Job::Reset {
                    token,
                    password,
                    answer,
                };
                return ctx.queue(job);
            }
            // These ask for no account, so no session ends them.
            Effect::AskReset { email, answer } => {
                let asker = ctx.clone();
                let ask = async move { asker.ask_reset(email).await };
                return ctx.answer(answer, Box::pin(ask));
            }
            Effect::LookAtLink { token, answer } => {
                let asker = ctx.clone();
                let ask = async move { asker.look_at_link(&token).await };
                return ctx.answer(answer, Box::pin(ask));
            }
            Effect::StopRenewal { token, answer } => {
                let asker = ctx.clone();
                let ask = async move { asker.stop_renewal(&token).await };
                return ctx.answer(answer, Box::pin(ask));
            }
            Effect::AskSignupPolicy { answer } => {
                let asker = ctx.clone();
                let ask = async move { asker.signup_policy().await };
                return ctx.answer(answer, Box::pin(ask));
            }
            Effect::JoinWaitlist { email, answer } => {
                let asker = ctx.clone();
                let ask = async move { asker.join_waitlist(email).await };
                return ctx.answer(answer, Box::pin(ask));
            }
            Effect::ConfirmWaitlist { token, answer } => {
                let asker = ctx.clone();
                let ask = async move {
                    asker
                        .follow_waitlist_link("/waitlist/confirm", &token)
                        .await
                };
                return ctx.answer(answer, Box::pin(ask));
            }
            Effect::LeaveWaitlist { token, answer } => {
                let asker = ctx.clone();
                let ask = async move {
                    asker.follow_waitlist_link("/waitlist/leave", &token).await
                };
                return ctx.answer(answer, Box::pin(ask));
            }
            effect => effect,
        };

        // The rest are the unlocked account's.
        let unlocked = ctx.lock().unlocked.clone();
        let ctx = ctx.with_me(unlocked);
        let task: BoxFuture<'static, ()> = match effect {
            Effect::Account(_)
            | Effect::Reset { .. }
            | Effect::AskReset { .. }
            | Effect::LookAtLink { .. }
            | Effect::StopRenewal { .. }
            | Effect::AskSignupPolicy { .. }
            | Effect::JoinWaitlist { .. }
            | Effect::ConfirmWaitlist { .. }
            | Effect::LeaveWaitlist { .. } => unreachable!("Run above"),
            Effect::Attach { file, answer } => {
                let uploads = ctx.lock().uploads.clone();
                match uploads {
                    Some(uploads) => {
                        let _ = uploads.unbounded_send((file, answer));
                    }
                    None => {
                        let _ = answer.send(Err(ErrorView::locked()));
                    }
                }
                return;
            }
            Effect::Download { hash, answer } => {
                let ctx = ctx.clone();
                Box::pin(async move {
                    let opened = ctx.download(hash).await;
                    let _ = answer.send(opened.map_err(|e| e.view()));
                })
            }
            Effect::Report { report, answer } => {
                let ctx = ctx.clone();
                Box::pin(async move {
                    let sent = ctx.report(report).await;
                    let _ = answer.send(sent.map_err(|e| e.view()));
                })
            }
            Effect::PublishSnapshot {
                review,
                chat,
                home,
                document,
            } => {
                // TODO(ai): Send on the paired session once homes advertise
                // snapshot sharing.
                drop((chat, home, document));
                inner.update_account(|account| {
                    account.state.snapshot_finished(
                        review,
                        Err("Snapshot sharing is unavailable in this chat."
                            .to_owned()),
                    );
                });
                return;
            }
            Effect::Feedback { draft, answer } => {
                let ctx = ctx.clone();
                Box::pin(async move {
                    let _ = answer.send(ctx.send_feedback(draft).await);
                })
            }
            Effect::AppleTransactions {
                transactions,
                answer,
            } => {
                let ctx = ctx.clone();
                Box::pin(async move {
                    let sent = ctx.apple_transactions(transactions).await;
                    let _ = answer.send(sent.map_err(|e| e.view()));
                })
            }
            Effect::DesktopHost {
                epoch,
                expected,
                answer,
            } => {
                let ctx = ctx.clone();
                Box::pin(async move {
                    let _ =
                        answer.send(ctx.desktop_host(epoch, expected).await);
                })
            }
            Effect::DesktopStream { host, answer } => {
                let ctx = ctx.clone();
                Box::pin(async move {
                    let _ = answer.send(ctx.desktop_stream(host).await);
                })
            }
            Effect::Wake(home) => {
                // The user's own wake asks again, whatever was refused.
                ctx.update_account(|account| account.state.refused_wake = None);
                let ctx = ctx.clone();
                Box::pin(async move { ctx.wake(home, true).await })
            }
            // A flow's start goes to the session as the flow's id alone, so
            // that it is sent only while the flow starts, and the flow fails
            // if no session sends it in time.
            Effect::Session { home, message } => {
                match sessions::started_flow(&message) {
                    Some(flow) => {
                        let pressed = ConnectFlow::PRESSED;
                        let wait = connections::START_WAIT;
                        ctx.flow_deadline(home, flow, pressed, wait);
                        ctx.command(home, Command::Start(flow));
                    }
                    None => {
                        let share = match &message {
                            ToHome::ShareFile { request, .. } => Some(*request),
                            _ => None,
                        };
                        if !ctx.command(home, Command::Send(message))
                            && let Some(request) = share
                        {
                            ctx.update_account(|account| {
                                account.state.file_share_finished(
                                    home,
                                    request,
                                    ShareOutcome::Unknown,
                                )
                            });
                        }
                    }
                }
                return;
            }
            Effect::Incognito(home) => {
                ctx.command(home, Command::Incognito);
                return;
            }
            // The outbox keeps the stop while it is held.
            Effect::Stop { home, chat } => {
                ctx.outbox_changed();
                let due = ctx.read_account(|a| a.state.stop_due(&chat));
                if let Ok(Some(turn)) = due {
                    ctx.command(home, Command::Stop { chat, turn });
                }
                return;
            }
            Effect::Ready { home, make } => {
                ctx.retry_sync();
                return ctx.make_ready(home, make);
            }
            Effect::DeleteHome(home) => {
                let ctx = ctx.clone();
                Box::pin(async move { ctx.delete_home(home).await })
            }
            Effect::Credits { read, before } => {
                let ctx = ctx.clone();
                Box::pin(
                    async move { ctx.read_credit_page(read, before).await },
                )
            }
            Effect::Pair { home, code } => {
                ctx.command(home, Command::Pair(code));
                return;
            }
            Effect::Pay { n, purchase } => {
                let (checks, checked) = mpsc::unbounded();
                ctx.lock().payment_checks = Some(checks);
                let ctx = ctx.clone();
                Box::pin(async move { ctx.pay(n, purchase, checked).await })
            }
            Effect::CheckPayment => {
                let ready = ctx.read_account(|a| {
                    a.state.paying.as_ref().is_some_and(Paying::followed)
                });
                let checks = ctx.lock().payment_checks.clone();
                match (ready, checks) {
                    (Ok(true), Some(checks)) => {
                        let _ = checks.unbounded_send(());
                    }
                    _ => ctx.refresh_credit(),
                }
                return;
            }
            Effect::ForgetTopUp(top_up) => {
                let ctx = ctx.clone();
                Box::pin(async move { ctx.forget_top_up(&top_up).await })
            }
            Effect::Portal => {
                let ctx = ctx.clone();
                Box::pin(async move { ctx.open_portal().await })
            }
            Effect::Connect { n, nwc, replaces } => {
                let ctx = ctx.clone();
                Box::pin(
                    async move { ctx.connect_wallet(n, nwc, replaces).await },
                )
            }
            Effect::CompleteConnect {
                n,
                flow_id,
                approval,
            } => {
                let ctx = ctx.clone();
                Box::pin(async move {
                    ctx.complete_connect(n, flow_id, approval).await
                })
            }
            Effect::PasteWallet {
                n,
                uri,
                wallet,
                replaces,
            } => {
                let ctx = ctx.clone();
                Box::pin(async move {
                    ctx.paste_wallet(n, uri, wallet, replaces).await
                })
            }
            Effect::OpenAttach { n, secret } => {
                let ctx = ctx.clone();
                Box::pin(async move { ctx.open_attach(n, secret).await })
            }
            Effect::ApproveAttach { n, asking } => {
                let ctx = ctx.clone();
                Box::pin(async move { ctx.approve_attach(n, asking).await })
            }
            Effect::AttachDeadline { n } => {
                let ctx = ctx.clone();
                Box::pin(async move { ctx.attach_deadline(n).await })
            }
            Effect::SetRenewal { renews } => {
                let ctx = ctx.clone();
                Box::pin(async move { ctx.set_renewal(renews).await })
            }
            Effect::SetPlanMethod(request) => {
                let ctx = ctx.clone();
                Box::pin(async move { ctx.set_plan_method(request).await })
            }
            Effect::RemoveWallet { id } => {
                let ctx = ctx.clone();
                Box::pin(async move { ctx.remove_wallet(id).await })
            }
            Effect::FilesDeadline {
                home,
                request,
                wait,
            } => {
                let ctx = ctx.clone();
                Box::pin(async move {
                    ctx.files_deadline(home, request, wait).await
                })
            }
            Effect::Copies(job) => {
                if let Some(copies) = &ctx.lock().copies {
                    let _ = copies.unbounded_send(job);
                }
                return;
            }
            Effect::WatchAgain(home) => {
                let ctx = ctx.clone();
                Box::pin(async move {
                    ctx.platform.sleep(WATCH_EVERY).await;
                    ctx.update_account(|a| a.state.watch_again(home));
                })
            }
            Effect::SecretDeadline { home, request } => {
                let ctx = ctx.clone();
                Box::pin(
                    async move { ctx.secret_deadline(home, request).await },
                )
            }
            Effect::ModelQuiet { chat, count } => {
                let ctx = ctx.clone();
                Box::pin(async move { ctx.model_quiet(chat, count).await })
            }
            Effect::Search { n } =>
                Box::pin(search::run(ctx.client.clone(), n)),
            Effect::Append(_) => return ctx.outbox_changed(),
        };
        ctx.spawn_task(task);
    }

    fn sends_feedback(&self) -> bool {
        self.config.environment.feedback_key().is_some()
    }
}

/// A client that is gone lets go of the lease, and its intents' task ends.
impl Drop for Remote {
    fn drop(&mut self) {
        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.lease = None;
        shared.intents = None;
    }
}

impl Remote {
    fn ctx(&self, inner: &Arc<Inner>) -> Ctx {
        let platform = inner.platform.clone();
        let backend_url = &self.config.backend_url;
        let cloud_url = &self.config.cloud_url;
        Ctx {
            client: Arc::downgrade(inner),
            bot: Http::bot(
                platform.clone(),
                format!("{backend_url}/v1"),
                &self.config.software,
                Outdated(self.shared.clone()),
            ),
            cloud: Http::cloud(platform.clone(), format!("{cloud_url}/api/v1")),
            cloud_site: self.cloud_site.clone(),
            platform,
            config: self.config.clone(),
            shared: self.shared.clone(),
            me: None,
        }
    }
}

impl Ctx {
    /// The longest wait before connecting again.
    const MAX_BACKOFF: Duration = Duration::from_secs(60);
    /// How long a socket may say nothing before it is taken for dead: two of
    /// the backend's keepalives.
    const READ_IDLE: Duration = Duration::from_secs(60);

    /// A random wait from half of `backoff` to all of it, so that clients
    /// that lost the server together connect again apart.
    fn jittered(backoff: Duration) -> Duration {
        let half = backoff / 2;
        half + half.mul_f64(SysRng::new().gen_f64())
    }

    /// Queues `job` for the task that runs the account's intents in turn.
    fn queue(&self, job: Job) {
        let mut shared = self.lock();
        // A lock or a sign-out overtakes at once any attempt under way,
        // which stops at its next step; it then runs after it.
        if matches!(job, Job::Intent(Intent::Lock | Intent::SignOut)) {
            shared.epoch += 1;
        }
        if let Some(intents) = &shared.intents {
            let _ = intents.unbounded_send(job);
        }
    }

    /// Spawns `ask`, then sends its answer to `answer`.
    fn answer<T: MaybeSendSync + 'static>(
        &self,
        answer: Answer<T>,
        ask: BoxFuture<'static, Result<T, ErrorView>>,
    ) {
        self.spawn_guarded(Box::pin(async move {
            let _ = answer.send(ask.await);
        }));
    }

    // --- The lease --- //

    /// How many times `use_here` tries for the lease, and how far apart.
    const LEASE_TRIES: u32 = 40;
    const LEASE_RETRY: Duration = Duration::from_millis(250);
    /// How long a client asked for the lease waits to store what it wrote,
    /// within the time the asker tries for.
    const FLUSH_TIMEOUT: Duration = Duration::from_secs(5);

    /// Takes the lease, unless another client holds it: whether it did.
    async fn take_lease(&self) -> bool {
        let session = match self.platform.lease().await {
            Ok(Some(lease)) => {
                self.hold(lease);
                return true;
            }
            Ok(None) => Session::OpenElsewhere { error: None },
            Err(e) => Session::Failed {
                error: TaskError::from(e).view(),
                unreadable: false,
            },
        };
        self.set_session(session);
        false
    }

    /// Asks the client that holds the lease to let go, and takes it, then
    /// opens what the device keeps.
    async fn use_here(&self) {
        self.platform.ask_for_lease();
        for _ in 0..Self::LEASE_TRIES {
            match self.platform.lease().await {
                Ok(Some(lease)) => {
                    self.hold(lease);
                    return self.start().await;
                }
                Ok(None) => self.platform.sleep(Self::LEASE_RETRY).await,
                Err(e) => {
                    let error = Some(TaskError::from(e).view());
                    return self.set_session(Session::OpenElsewhere { error });
                }
            }
        }
        let error = ErrorView::new(
            ErrorKind::Other,
            "lexe.bot is still open in another tab or window",
        );
        let error = Some(error);
        self.set_session(Session::OpenElsewhere { error });
    }

    /// Holds `lease`, until another client asks for it.
    fn hold(&self, lease: Lease) {
        self.lock().lease = Some(lease);
        let ctx = self.clone();
        self.platform.spawn(Box::pin(async move {
            ctx.platform.lease_asked().await;
            if let Some(intents) = &ctx.lock().intents {
                let _ = intents.unbounded_send(Job::Release);
            }
        }));
    }

    /// Lets the lease go to the client that asked, once what this one wrote
    /// is stored: the session ends here, and what the device keeps, its
    /// seed too, stays for that client.
    async fn release(&self) {
        self.flush_outbox().await;
        self.end_session().await;
        self.lock().lease = None;
        self.set_session(Session::OpenElsewhere { error: None });
    }

    /// Stops all this client does, as lexe.bot said it is too old, and
    /// shows lexe.bot's `message` until the client is started again. What
    /// the account wrote stays stored, and the lease goes, to a newer
    /// client on this device that asks for it.
    async fn update_required(&self, message: String) {
        self.flush_outbox().await;
        self.end_session().await;
        self.lock().lease = None;
        self.set_session(Session::UpdateRequired { message });
    }

    /// Stops for good, as another client opened what this device keeps in
    /// a newer layout, which this one can't read.
    async fn newer_layout(&self) {
        self.end_session().await;
        let mut shared = self.lock();
        shared.lease = None;
        shared.device = None;
        drop(shared);
        self.set_session(Session::newer_layout());
    }

    // --- Storage --- //

    const DEVICE: &str = DEVICE_SECRET;
    const ACCOUNT: &str = "account";
    const SEED: &str = "seed";
    /// This device's choice to keep the account unlocked, as JSON, where
    /// the platform leaves it to the user: absent while never made.
    const KEEP_UNLOCKED: &str = "keep-unlocked";
    /// The user's agreement that what they send goes to the AI models, as
    /// JSON: `true`, or absent until given.
    const MODEL_CONSENT: &str = "model-consent";
    /// How often storage that another client holds up is tried again.
    const BLOCKED_RETRY: Duration = match cfg!(test) {
        true => Duration::from_millis(10),
        false => Duration::from_secs(1),
    };

    /// Reads what the device keeps, and opens the account if its seed is
    /// kept. While another client holds storage open in an older layout,
    /// it fails, saying so, and tries again.
    async fn start(&self) {
        let loaded = loop {
            match self.load().await {
                Err(TaskError::Platform(e @ PlatformError::Blocked)) => {
                    let error = TaskError::from(e).view();
                    let unreadable = false;
                    self.set_session(Session::Failed { error, unreadable });
                    self.platform.sleep(Self::BLOCKED_RETRY).await;
                }
                loaded => break loaded,
            }
        };
        let unfinished = self.load_sign_up().await.ok().flatten().is_some();
        self.update(|state| state.sign_up_unfinished = unfinished);
        // A platform without the storage the client needs has nothing to
        // reset.
        let unreadable = loaded.as_ref().is_err_and(|e| {
            !matches!(e, TaskError::Platform(PlatformError::Unsupported(_)))
        });
        self.lock().unreadable = unreadable;
        let session = match loaded {
            Ok(None) => Session::SignedOut { error: None },
            Ok(Some((account, None))) => Session::Locked {
                number: account.number,
                error: None,
            },
            Ok(Some((account, Some(keys)))) => {
                let epoch = self.lock().epoch;
                return self.unlock_with(&account, keys, epoch).await;
            }
            Err(e) => Session::Failed {
                error: e.view(),
                unreadable,
            },
        };
        self.set_session(session);
    }

    /// The account the device keeps, if any, with its keys if it keeps the
    /// seed. The client takes this device's choice to keep it, if any, and
    /// the user's consent to the models.
    async fn load(
        &self,
    ) -> Result<Option<(StoredAccount, Option<Keys>)>, TaskError> {
        if self.platform.seed_kept() == SeedKept::Chosen {
            // On unless switched off, and read leniently, as no secret.
            let kept = self.platform.load(Self::KEEP_UNLOCKED.into()).await?;
            let keep = kept.and_then(|json| serde_json::from_slice(&json).ok());
            let keep = keep.unwrap_or(true);
            self.update(|state| state.keep_unlocked = Some(keep));
            // A seed kept with the choice off, as a switch cut short would
            // leave it, goes unread; one that won't go is tried next start.
            if !keep && let Err(e) = self.forget_seed().await {
                tracing::warn!("Couldn't forget a kept seed: {e}");
            }
        }
        // Read leniently too: anything but `true` asks again.
        let consent = self.platform.load(Self::MODEL_CONSENT.into()).await?;
        let consent =
            consent.and_then(|json| serde_json::from_slice(&json).ok());
        self.update(|state| state.model_consent = consent.unwrap_or(false));
        let device = self.platform.load_secret(Self::DEVICE.into()).await?;
        let account = self.platform.load(Self::ACCOUNT.into()).await?;
        let account = account
            .map(|json| serde_json::from_slice::<StoredAccount>(&json))
            .transpose()
            .map_err(|e| TaskError::storage(e.to_string()))?;
        let device = match device {
            Some(json) => serde_json::from_slice::<Device>(&json)
                .map_err(|e| TaskError::storage(e.to_string()))?,
            None => {
                // A kept account without its device, as when a database is
                // restored without its secrets, still holds the lost
                // device's unsent records. No other device can send them,
                // so they go before anything reads them.
                if account.is_some() {
                    let dropped = self.drop_outbox().await?;
                    if dropped > 0 {
                        tracing::warn!(
                            "The device is new: dropped {dropped} records \
                             the lost one hadn't sent"
                        );
                    }
                }
                self.new_device().await?
            }
        };
        let seed = match account.is_some() && self.keeps_seed() {
            true => self.platform.load_secret(Self::SEED.into()).await?,
            false => None,
        };

        let mut shared = self.lock();
        shared.device = Some(device);
        shared.account = account.clone();
        drop(shared);
        let seed = seed.and_then(|seed| <[u8; 32]>::try_from(seed).ok());
        let keys = seed.map(Keys::from_seed_bytes);
        Ok(account.map(|account| (account, keys)))
    }

    /// A new identity for this device, kept.
    async fn new_device(&self) -> Result<Device, TaskError> {
        let device = Device::from_rng(&mut SysRng::new());
        let json = serde_json::to_vec(&device).expect("A device serializes");
        self.write(|p| p.store_secret(Self::DEVICE.into(), Some(json)))
            .await?;
        Ok(device)
    }

    /// Deletes everything the device keeps, then gives it a new identity, as
    /// the last was the account's. The choices to keep an account unlocked,
    /// and how much to keep of homes' files, are the device's, so they are
    /// kept again. The consent to the models was given for the account's
    /// sign-in here, so it goes.
    async fn clear_device(&self) -> Result<(), TaskError> {
        let file_cache = self.platform.load(Self::FILE_CACHE.into()).await;
        self.write(|p| p.clear()).await?;
        self.update(|state| state.model_consent = false);
        let device = self.new_device().await?;
        self.lock().device = Some(device);
        if let Ok(Some(size)) = file_cache {
            self.write(|p| p.store(Self::FILE_CACHE.into(), Some(size)))
                .await?;
        }
        match self.read_state(|state| state.keep_unlocked).flatten() {
            Some(keep) =>
                self.keep_json(Self::KEEP_UNLOCKED, Some(&keep)).await,
            None => Ok(()),
        }
    }

    /// Keeps `account`, and its seed where [`Self::keeps_seed`], unless the
    /// attempt `epoch` names was overtaken. A seed kept beside another
    /// account's record goes first, so that wherever the writes are cut
    /// short, a record is kept with its own seed or none.
    async fn keep(
        &self,
        epoch: u64,
        account: &StoredAccount,
        keys: &Keys,
    ) -> Result<(), TaskError> {
        self.check_epoch(epoch)?;
        let stored = self.lock().account.clone();
        if stored.is_some_and(|kept| kept.sealed_seed != account.sealed_seed) {
            self.forget_seed().await?;
        }
        self.keep_account(account).await?;
        self.keep_seed(epoch, keys).await
    }

    /// Keeps `account`: sealed, it unlocks nothing alone.
    async fn keep_account(
        &self,
        account: &StoredAccount,
    ) -> Result<(), TaskError> {
        let json = serde_json::to_vec(account).expect("Accounts serialize");
        self.write(|p| p.store(Self::ACCOUNT.into(), Some(json)))
            .await?;
        self.lock().account = Some(account.clone());
        Ok(())
    }

    /// Keeps the seed where [`Self::keeps_seed`], unless the attempt `epoch`
    /// names was overtaken. A lock or sign-out that overtook it while the
    /// seed was stored runs once it ends, and deletes the seed.
    async fn keep_seed(
        &self,
        epoch: u64,
        keys: &Keys,
    ) -> Result<(), TaskError> {
        self.check_epoch(epoch)?;
        if self.keeps_seed() {
            let seed = keys.seed_bytes().to_vec();
            self.write(|p| p.store_secret(Self::SEED.into(), Some(seed)))
                .await?;
        }
        self.check_epoch(epoch)
    }

    /// Deletes the account's kept seed, if any.
    async fn forget_seed(&self) -> Result<(), TaskError> {
        self.write(|p| p.store_secret(Self::SEED.into(), None))
            .await
    }

    /// Whether the device keeps the account's seed across restarts: always
    /// where the platform keeps secrets safely, else while this device's
    /// user chooses to.
    fn keeps_seed(&self) -> bool {
        match self.platform.seed_kept() {
            SeedKept::Always => true,
            SeedKept::Chosen => self
                .read_state(|state| state.keep_unlocked == Some(true))
                .unwrap_or(false),
        }
    }

    /// The value kept under `key`, as JSON, if any.
    async fn load_json<T: DeserializeOwned>(
        &self,
        key: &str,
    ) -> Result<Option<T>, TaskError> {
        let kept = self.platform.load(key.to_owned()).await?;
        let kept = kept.map(|json| serde_json::from_slice(&json)).transpose();
        kept.map_err(|e| TaskError::storage(e.to_string()))
    }

    /// Keeps `value` under `key`, as JSON, or with `None` deletes the key.
    async fn keep_json<T: Serialize>(
        &self,
        key: &str,
        value: Option<&T>,
    ) -> Result<(), TaskError> {
        let json = value.map(|value| serde_json::to_vec(value).expect("JSON"));
        self.write(|p| p.store(key.to_owned(), json)).await
    }

    /// Asks `ask` of what the device keeps while this client holds the
    /// lease and this task's account, if any, is still unlocked. Letting
    /// go, as a dropped client does, and a lock or a sign-out take the lock
    /// this checks and asks under. So the next client's reads and clears,
    /// and a sign-out's clear, are asked after every write that passed.
    async fn write<T>(
        &self,
        ask: impl FnOnce(
            &dyn Platform,
        ) -> BoxFuture<'static, Result<T, PlatformError>>,
    ) -> Result<T, TaskError> {
        let asked = {
            let shared = self.lock();
            let overtaken =
                self.me.as_ref().is_some_and(|me| me.epoch != shared.epoch);
            if shared.lease.is_none() || overtaken {
                return Err(TaskError::Stopped);
            }
            ask(self.platform.as_ref())
        };
        Ok(asked.await?)
    }

    // --- The client --- //

    /// The account as the client holds it, unlocked, before it reads the
    /// replica.
    fn open(
        &self,
        account: &StoredAccount,
        keys: Keys,
        epoch: u64,
    ) -> Result<Box<Account>, TaskError> {
        let device = self.lock().device.clone().ok_or(TaskError::Stopped)?;
        let account_pk = *keys.account.public_key();
        let model = Model::awaiting_epoch(account_pk);
        let mut state = AccountState::new(device, model);
        state.device_name = Some(self.config.device_name.clone());
        state.pays = self.config.pays;
        state.bots = self.config.bots;
        state.shows_connectors = self.config.shows_connectors;
        state.without_computer = self.config.without_computer;
        state.verification = Verification::new(&self.config);
        Ok(Box::new(Account {
            number: account.number,
            email: account.email.clone(),
            email_refused: false,
            changing_password: false,
            deletion: None,
            email_change: None,
            no_recovery_code: false,
            recovery_change: None,
            keys: Arc::new(keys),
            epoch,
            state,
        }))
    }

    /// Opens the account with its keys and reads the replica; then, unless
    /// the attempt `epoch` started was overtaken, the account is ready.
    async fn unlock_with(
        &self,
        account: &StoredAccount,
        keys: Keys,
        epoch: u64,
    ) {
        let read = async {
            let opened = self.open(account, keys, epoch)?;
            // As the opened account's, the read keeps nothing once a lock
            // or a sign-out overtakes the unlock.
            let ctx = self.with_me(Some(Unlocked::of(&opened)));
            let mut account = ctx.read_replica(opened).await?;
            if let Some(top_up) = ctx.kept_top_up(account.number).await? {
                account.state.kept_top_up(top_up);
            }
            account.state.kept_credits =
                ctx.kept_credit(account.number).await?;
            let verification = &mut account.state.verification;
            verification.cloud_home = ctx.kept_checks(Host::CloudHome).await;
            verification.key_host = ctx.kept_checks(Host::KeyHost).await;
            verification.enclaves = ctx.kept_enclave_checks().await;
            account.state.copies = ctx.kept_copies(&account.keys).await;
            Ok(account)
        };
        let session = match read.await {
            Ok(account) => Session::Ready(account),
            Err(TaskError::Stopped) => return,
            Err(e) => Session::Locked {
                number: account.number,
                error: Some(e.view()),
            },
        };
        let ready = match &session {
            Session::Ready(account) => Some(Unlocked::of(account)),
            _ => None,
        };
        if !self.set_session_in(epoch, session) {
            return;
        }
        if let Some(me) = ready {
            self.with_me(Some(me)).ready();
        }
    }

    /// Starts what the unlocked account runs, as its tasks.
    fn ready(&self) {
        let Some(me) = self.me.clone() else {
            return;
        };
        let (outbox, changed) = mpsc::unbounded();
        let (kept, sendable) = mpsc::unbounded();
        let (sync_retries, retries) = mpsc::unbounded();
        let (uploads, files) = mpsc::unbounded();
        let (copies, copy_jobs) = mpsc::unbounded();
        let (turns, ended) = mpsc::channel(0);
        let mut shared = self.lock();
        if shared.epoch != me.epoch {
            return;
        }
        shared.outbox = Some(outbox);
        shared.sync_retries = Some(sync_retries);
        shared.uploads = Some(uploads);
        shared.copies = Some(copies);
        shared.turns = Some(turns);
        shared.unlocked = Some(me);
        drop(shared);

        let ctx = self.clone();
        let keeper = async move { ctx.keep_outbox(changed, kept).await };
        self.spawn_task(Box::pin(keeper));
        let ctx = self.clone();
        let sync = async move { ctx.sync(sendable, retries).await };
        self.spawn_task(Box::pin(sync));
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move { ctx.upload_each(files).await }));
        let ctx = self.clone();
        let copies = async move { ctx.keep_copies(copy_jobs).await };
        self.spawn_task(Box::pin(copies));
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move { ctx.watch_homes(ended).await }));
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move { ctx.watch_deposit().await }));
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            if let Err(e) = ctx.read_models().await {
                ctx.error(e);
            }
        }));
    }

    /// Spawns `task` as one of the unlocked account's, which ends with it.
    fn spawn_task(&self, task: BoxFuture<'static, ()>) {
        let Some(me) = &self.me else {
            return;
        };
        let (abort, registration) = AbortHandle::new_pair();
        let (finished, done) = oneshot::channel();
        let mut shared = self.lock();
        if shared.epoch != me.epoch {
            return;
        }
        shared
            .tasks
            .retain_mut(|task| matches!(task.done.try_recv(), Ok(None)));
        shared.tasks.push(Task { abort, done });
        drop(shared);
        self.spawn_guarded(Box::pin(async move {
            let _ = Abortable::new(task, registration).await;
            let _ = finished.send(());
        }));
    }

    /// Spawns `task`. Where a panic can be caught, natively, one in `task`
    /// fails the session, saying why, rather than leave the client waiting
    /// on it for ever.
    fn spawn_guarded(&self, task: BoxFuture<'static, ()>) {
        #[cfg(not(target_arch = "wasm32"))]
        let task: BoxFuture<'static, ()> = {
            use futures_util::FutureExt;
            let ctx = self.clone();
            let task = std::panic::AssertUnwindSafe(task).catch_unwind();
            Box::pin(async move {
                if let Err(panic) = task.await {
                    let message = panic
                        .downcast_ref::<String>()
                        .map(String::as_str)
                        .or_else(|| panic.downcast_ref::<&str>().copied())
                        .unwrap_or("a bug");
                    let message = format!("lexe.bot failed: {message}");
                    let error = ErrorView::new(ErrorKind::Other, message);
                    let unreadable = false;
                    ctx.set_session(Session::Failed { error, unreadable });
                }
            })
        };
        self.platform.spawn(task);
    }

    /// Starts an attempt to change the session, as an account intent does:
    /// ends the unlocked account's session, if any, and gives the epoch
    /// that names the attempt, which a later one overtakes.
    async fn begin(&self) -> u64 {
        self.end_session().await;
        self.lock().epoch
    }

    /// Ends the unlocked account's session: its tokens go, and its tasks
    /// are cancelled and waited for, so that none acts once the state
    /// changes. Gives what the device keeps of the account.
    async fn end_session(&self) -> Option<StoredAccount> {
        let (tasks, account) = {
            let mut shared = self.lock();
            shared.epoch += 1;
            shared.unlocked = None;
            shared.token = None;
            shared.minting = None;
            shared.cloud_token = None;
            shared.unknown_key = None;
            shared.awaiting = None;
            shared.email_flow = None;
            shared.new_recovery = None;
            shared.sessions.clear();
            shared.waking.clear();
            shared.starting.clear();
            shared.session_retries.clear();
            shared.failed_starts.clear();
            shared.following.clear();
            shared.listed_homes = None;
            shared.keys_taken.clear();
            shared.outbox = None;
            shared.sync_retries = None;
            shared.uploads = None;
            shared.copies = None;
            shared.turns = None;
            (std::mem::take(&mut shared.tasks), shared.account.clone())
        };
        for task in &tasks {
            task.abort.abort();
        }
        for task in tasks {
            let _ = task.done.await;
        }
        account
    }

    /// Tells the outbox's keeper that the outbox changed.
    fn outbox_changed(&self) {
        if let Some(outbox) = &self.lock().outbox {
            let _ = outbox.unbounded_send(Keep::Changed);
        }
    }

    /// Waits until the outbox's keeper stored what it hadn't, for
    /// [`Self::FLUSH_TIMEOUT`] at most.
    async fn flush_outbox(&self) {
        let (flushed, stored) = oneshot::channel();
        let asked = self.lock().outbox.as_ref().is_some_and(|outbox| {
            outbox.unbounded_send(Keep::Flush(flushed)).is_ok()
        });
        if asked {
            let timeout = self.platform.sleep(Self::FLUSH_TIMEOUT);
            future::select(stored, timeout).await;
        }
    }

    /// This context, for the unlocked account `me`, whose lexe.bot API
    /// tells the account's runner if the account was deleted or reset.
    fn with_me(&self, me: Option<Unlocked>) -> Self {
        let jobs = self.lock().intents.clone();
        let gone = me.as_ref().zip(jobs).map(|(me, jobs)| Gone {
            epoch: me.epoch,
            jobs,
        });
        Self {
            bot: self.bot.telling(gone),
            me,
            ..self.clone()
        }
    }

    /// Reads the models a user may choose.
    async fn read_models(&self) -> Result<(), TaskError> {
        let token = self.token().await?;
        let response = self
            .bot
            .get::<ModelsResponse>("/models", Some(&token))
            .await?;
        self.update_account(|account| account.state.set_models(response));
        Ok(())
    }

    /// Whether `home`'s session is open.
    fn is_online(&self, home: HomeId) -> bool {
        let online = self.read_account(|account| {
            let state = account.state.home_states.get(&home);
            matches!(state, Some(HomeState::Online { .. }))
        });
        online.unwrap_or(false)
    }

    /// Whether `home` is a cloud home.
    fn is_cloud(&self, home: HomeId) -> bool {
        let kind = self.read_account(|account| {
            Some(*account.state.home(&home)?.home_kind)
        });
        kind.ok().flatten() == Some(HomeKind::Cloud)
    }

    fn set_session(&self, session: Session) {
        self.update(|state| state.session = session);
    }

    /// Sets the session, unless the attempt `epoch` started was overtaken:
    /// whether it did.
    fn set_session_in(&self, epoch: u64, session: Session) -> bool {
        let set = self.update(|state| {
            let current = self.lock().epoch == epoch;
            if current {
                state.session = session;
            }
            current
        });
        set == Some(true)
    }

    /// Reads the client's state, if the client is still there.
    fn read_state<R>(&self, read: impl FnOnce(&State) -> R) -> Option<R> {
        Some(self.client.upgrade()?.read(read))
    }

    /// Changes the client's state, if the client is still there.
    fn update<R>(&self, change: impl FnOnce(&mut State) -> R) -> Option<R> {
        Some(self.client.upgrade()?.update(change))
    }

    /// Changes this task's account, if it is still the unlocked one.
    fn update_account<R>(
        &self,
        change: impl FnOnce(&mut Account) -> R,
    ) -> Option<R> {
        let me = self.me.as_ref()?;
        let changed = self.update(|state| {
            let account = state.session.account_mut()?;
            (account.epoch == me.epoch).then(|| change(account))
        });
        changed.flatten()
    }

    /// Reads this task's account's keys.
    fn with_keys<R>(
        &self,
        read: impl FnOnce(&Keys) -> R,
    ) -> Result<R, TaskError> {
        let me = self.me.as_ref().ok_or(TaskError::Stopped)?;
        Ok(read(&me.keys))
    }

    /// Reads this task's account, if it is still the unlocked one.
    fn read_account<R>(
        &self,
        read: impl FnOnce(&Account) -> R,
    ) -> Result<R, TaskError> {
        let me = self.me.as_ref().ok_or(TaskError::Stopped)?;
        let client = self.client.upgrade().ok_or(TaskError::Stopped)?;
        let read = client.read(|state| {
            let account = state.session.account()?;
            (account.epoch == me.epoch).then(|| read(account))
        });
        read.ok_or(TaskError::Stopped)
    }

    /// The backend's URL for WebSockets.
    fn ws_base(&self) -> String {
        self.config.backend_url.replacen("http", "ws", 1)
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Unix seconds.
    fn now_secs(&self) -> u64 {
        self.platform.now_ms() / 1000
    }

    /// Runs `work` where it holds up no task, and gives back its result;
    /// an error if it panicked.
    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, TaskError> {
        platform::blocking(&*self.platform, work)
            .await
            .ok_or_else(|| TaskError::other("A task on this device failed"))
    }

    // --- Tokens --- //

    /// lexe.bot's bearer token for the account key, minted again shortly
    /// before it expires. The account's tasks often need it at once, and
    /// each mint spends the key's budget at lexe.bot, which the account's
    /// other devices share. So one request mints it while the rest wait.
    /// Once lexe.bot says that no account has the key, it fails at once
    /// until [`UnknownKey`]'s wait ends, then asks again.
    ///
    /// A mint whose answer says that the password changed since this device
    /// signed in, or last changed it, keeps no token: the session uses it only
    /// to have lexe.bot end it, apart, and signs out as if its account were
    /// reset.
    async fn token(&self) -> Result<String, TaskError> {
        let minting = loop {
            let minted = {
                let mut shared = self.lock();
                let now = self.now_secs();
                if let Some(token) =
                    shared.token.as_ref().filter(|t| fresh(t, now))
                {
                    return Ok(token.token.clone());
                }
                match self.start_mint(&mut shared) {
                    Ok(minting) => break minting,
                    Err(minted) => minted,
                }
            };
            // Whether or not that mint got a token, look again.
            let _ = minted.await;
        };
        self.mint(minting).await
    }

    /// Mints lexe.bot's token afresh, though one is cached, once no other
    /// mint is in flight, as the free tier's pause for want of a sign-in
    /// asks: a mint ends it. The cached token stays until the mint gets
    /// another, so a mint that fails leaves the other tasks the one they
    /// use.
    async fn mint_again(&self) -> Result<String, TaskError> {
        let minting = self.hold_mints().await;
        self.mint(minting).await
    }

    /// Mints lexe.bot's token and caches it, while `_minting` holds off
    /// every other mint: see [`Self::token`].
    async fn mint(&self, _minting: Minting<'_>) -> Result<String, TaskError> {
        let unknown = || TaskError::Other(ErrorView::account_unknown());
        let now_ms = self.platform.now_ms();
        if self
            .lock()
            .unknown_key
            .as_ref()
            .is_some_and(|k| k.waits(now_ms))
        {
            return Err(unknown());
        }
        let now = now_ms / 1000;
        let signed = self.with_keys(|keys| auth_request(&keys.account, now))?;
        let posted = self.bot.post::<_, AuthResponse>("/auth", &signed, None);
        let response = match posted.await {
            Ok(response) => response,
            Err(e) if e.bot_kind() == Some(BotErrorKind::NotFound) => {
                let now_ms = self.platform.now_ms();
                let mut shared = self.lock();
                let last = shared.unknown_key.take();
                let key = UnknownKey::at(now_ms, last.as_ref());
                shared.unknown_key = Some(key);
                return Err(unknown());
            }
            Err(e) => return Err(e.into()),
        };
        let mut shared = self.lock();
        shared.unknown_key = None;
        let account = shared.account.as_ref();
        let signed_in = account.map_or(0, |a| a.sign_in_generation);
        if response.sign_in_generation > signed_in {
            drop(shared);
            if let Some(gone) = self.bot.gone() {
                gone.tell(ErrorView::password_changed());
            }
            self.spawn_end_token(response.token);
            return Err(TaskError::Stopped);
        }
        shared.token = Some(Token {
            token: response.token.clone(),
            expires_at: response.expires_at,
        });
        Ok(response.token)
    }

    /// Drops the cached token if it is still `token`, which lexe.bot
    /// refused with `e` as ended or run out, so that the next request mints
    /// one. A token cached since stays, and nothing is ended: lexe.bot has
    /// no such token.
    fn forget_refused(&self, token: &str, e: &ApiError) {
        if e.bot_kind() != Some(BotErrorKind::Unauthorized) {
            return;
        }
        let mut shared = self.lock();
        if shared.token.as_ref().is_some_and(|t| t.token == token) {
            shared.token = None;
        }
    }

    /// Holds off every mint of lexe.bot's token until dropped, once none is
    /// in flight, so that the next mint follows what this task does.
    async fn hold_mints(&self) -> Minting<'_> {
        loop {
            let minted = match self.start_mint(&mut self.lock()) {
                Ok(minting) => return minting,
                Err(minted) => minted,
            };
            let _ = minted.await;
        }
    }

    /// Marks a mint in flight, unless one is: then what tells when it ends.
    fn start_mint(
        &self,
        shared: &mut Shared,
    ) -> Result<Minting<'_>, oneshot::Receiver<()>> {
        let Some(waiting) = shared.minting.as_mut() else {
            shared.minting = Some(Vec::new());
            return Ok(Minting(self));
        };
        let (done, minted) = oneshot::channel();
        waiting.push(done);
        Err(minted)
    }
}

/// Marks a mint of lexe.bot's token in flight until dropped, however the
/// mint ends, so that those that wait for it then look again.
struct Minting<'a>(&'a Ctx);

impl Drop for Minting<'_> {
    fn drop(&mut self) {
        self.0.lock().minting = None;
    }
}

/// A signed request for a bearer token for `key`, at `now` in unix seconds.
fn auth_request(key: &ed25519::KeyPair, now: u64) -> SignedRequest {
    let payload = SignedPayload::Auth(AuthRequest {
        pk: *key.public_key(),
        issued_at: now,
        lifetime_secs: AuthRequest::MAX_LIFETIME_SECS,
    });
    SignedRequest::sign(key, &payload)
}

/// Whether `token` lives on for at least a minute after `now`.
fn fresh(token: &Token, now: u64) -> bool {
    token.expires_at > now + 60
}

impl UnknownKey {
    /// lexe.bot's answer won't change soon, and each request spends the
    /// server's budget for failures from the device's address, which other
    /// devices there share. So the client waits `FIRST_WAIT` after a first
    /// refusal, then twice as long after each refusal that follows, up to
    /// `MAX_WAIT`. Each wait lasts a random time from half that to all of
    /// it, so that devices refused together, as by a wiped server, ask again
    /// apart.
    const FIRST_WAIT: Duration = Duration::from_secs(30);
    const MAX_WAIT: Duration = Duration::from_secs(15 * 60);

    /// A refusal at `now_ms`, after the refusal `last`, if any.
    fn at(now_ms: u64, last: Option<&Self>) -> Self {
        let wait = last.map_or(Self::FIRST_WAIT, |last| {
            (last.wait * 2).min(Self::MAX_WAIT)
        });
        Self {
            until_ms: now_ms + Ctx::jittered(wait).as_millis() as u64,
            wait,
        }
    }

    /// Whether the client still waits at `now_ms`.
    fn waits(&self, now_ms: u64) -> bool {
        now_ms < self.until_ms
    }
}

impl Gone {
    fn tell(&self, notice: ErrorView) {
        let epoch = self.epoch;
        let _ = self.jobs.unbounded_send(Job::Gone { epoch, notice });
    }
}

impl Outdated {
    /// What a client says when the account's log is of another epoch than
    /// its replica's, as a later release reset the account's data.
    const RESET: &str = "A newer version of lexe.bot reset this account, so \
                         update lexe.bot to go on";

    fn tell(&self, message: &str) {
        let shared = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(intents) = &shared.intents {
            let job = Job::UpdateRequired(message.to_owned());
            let _ = intents.unbounded_send(job);
        }
    }
}

impl Unlocked {
    fn of(account: &Account) -> Self {
        Self {
            epoch: account.epoch,
            keys: account.keys.clone(),
        }
    }
}

impl TaskError {
    fn storage(message: String) -> Self {
        Self::Platform(PlatformError::Storage(message))
    }

    fn other(message: &str) -> Self {
        Self::Other(ErrorView::new(ErrorKind::Other, message))
    }

    /// `e`, which refused a request sealed to a host's provision key. A
    /// host holds one key for a home at a time: the next one asked for
    /// replaces it, and the next request uses it up, opened or not. So as
    /// two devices wake a home at once, the host may refuse both: first the
    /// one whose key was replaced, and then the other, whose key that
    /// request used up.
    fn of_sealed(e: ApiError) -> Self {
        let ApiError::Refused {
            server: Server::Cloud,
            code,
            ..
        } = &e
        else {
            return Self::Api(e);
        };
        if *code == HostdErrorKind::Rejection.code() {
            Self::KeyReplaced(e)
        } else if *code == HostdErrorKind::NoProvisionKey.code() {
            Self::KeyUsed(e)
        } else {
            Self::Api(e)
        }
    }

    /// Whether the request may have gone through with no answer that says
    /// so: see [`ApiError::unanswered`].
    fn unanswered(&self) -> bool {
        matches!(self, Self::Api(e) if e.unanswered())
    }

    /// The kind of lexe.bot's refusal, if it refused.
    fn bot_kind(&self) -> Option<BotErrorKind> {
        match self {
            Self::Api(e) => e.bot_kind(),
            _ => None,
        }
    }

    /// Whether lexe.bot can't be reached, which says nothing of a home.
    fn bot_unreachable(&self) -> bool {
        matches!(
            self,
            Self::Api(ApiError::Network {
                server: Server::Bot
            })
        )
    }

    /// Whether a wake that failed with this may succeed if tried again:
    /// lexe.bot or lexe.cloud failed, lexe.cloud was out of reach, or a host
    /// was busy, rather than refused it. lexe.bot passes lexe.cloud's
    /// refusals on as 502 `Cloud`, and its refusal while no host has room,
    /// which lasts minutes, as 503 `NoHostCapacity`, so these may not pass,
    /// and nor may lexe.bot's absence, which the sync heals.
    fn may_pass(&self) -> bool {
        let Self::Api(e) = self else {
            return false;
        };
        match e {
            ApiError::Network { server } => *server == Server::Cloud,
            ApiError::Refused {
                server: Server::Bot,
                status: Some(status),
                code,
                ..
            } => {
                let refusal = matches!(
                    BotErrorKind::from_code(*code),
                    Some(BotErrorKind::Cloud | BotErrorKind::NoHostCapacity)
                );
                *status >= 500 && !refusal
            }
            // lexe.cloud's 503 `AtCapacity` says too many requests wait,
            // and another 503 may say that no host has room.
            ApiError::Refused {
                server: Server::Cloud,
                status: Some(503),
                code,
                ..
            } => *code == HostdErrorKind::AtCapacity.code(),
            ApiError::Refused {
                server: Server::Cloud,
                status: Some(status),
                ..
            } => *status >= 500,
            ApiError::Refused { status: None, .. }
            | ApiError::Malformed { .. } => false,
        }
    }

    /// `e`, from a request that sent an address typed in a field of kind
    /// `field`: lexe.bot's refusal of the address shows under that field.
    fn in_field(e: ApiError, field: ErrorKind) -> Self {
        match e.bot_kind() {
            Some(BotErrorKind::Rejection) =>
                Self::Other(ErrorView::new(field, e.to_string())),
            _ => Self::Api(e),
        }
    }

    /// What to tell the user of a sign-in by email, if `by_email`, else by
    /// account number. lexe.bot's `BadLogin` names neither, so the client,
    /// which knows what was typed, words it.
    fn sign_in_view(&self, by_email: bool) -> ErrorView {
        match self {
            Self::Api(e) if e.bot_kind() == Some(BotErrorKind::BadLogin) =>
                ErrorView::bad_login(by_email),
            _ => self.view(),
        }
    }

    /// What to tell the user of a request that asks the password again,
    /// whose `BadLogin` means a wrong password.
    fn password_view(&self) -> ErrorView {
        match self {
            Self::Api(e) if e.bot_kind() == Some(BotErrorKind::BadLogin) =>
                ErrorView::new(ErrorKind::BadLogin, "Wrong password"),
            _ => self.view(),
        }
    }

    /// What to tell the user.
    fn view(&self) -> ErrorView {
        match self {
            Self::Api(e) => e.view(),
            Self::Platform(e) =>
                ErrorView::new(ErrorKind::Other, e.to_string()),
            Self::Stopped => ErrorView::new(ErrorKind::Other, "Stopped"),
            Self::KeyReplaced(_) | Self::KeyUsed(_) =>
                ErrorView::cloud_not_started(),
            Self::Other(view) => view.clone(),
        }
    }

    /// What to tell the user of a failure the client tries again after.
    fn retrying_view(&self) -> ErrorView {
        match self {
            Self::Api(ApiError::Network { server }) =>
                ErrorView::unreachable_retrying(server),
            _ => self.view(),
        }
    }
}
