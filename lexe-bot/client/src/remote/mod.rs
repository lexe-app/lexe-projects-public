//! The real backend: lexe.bot's servers and lexe.cloud's, over the
//! [`Platform`].
//!
//! - [`accounts`]: signing up, in and out, locking, recovering, and the
//!   password.
//! - [`cloud`]: waking and provisioning the cloud home.
//! - [`http`]: the servers' APIs.
//! - [`sessions`]: the agent sessions with the homes, and pairing.
//! - [`sync`]: the replica of the log, and appending to it.
//!
//! What the device keeps, through the platform: its own identity and the
//! account's seed as secrets, the latter only where the platform keeps
//! secrets safely, and the account's sealed seeds, so that it can unlock
//! offline.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use futures_channel::mpsc::{self, UnboundedSender};
use lexe_bot_core::{
    api::{
        AuthRequest, AuthResponse, ModelsResponse, SignedPayload, SignedRequest,
    },
    ids::{AccountNumber, HomeId},
    keys::{KdfParams, SealedSeed},
    log::HomeKind,
    session::ToHome,
};
use lexe_crypto::{ed25519, rng::SysRng};
use serde::{Deserialize, Serialize};

use crate::{
    account::AccountState,
    client::{Account, Backend, Client, Effect, Inner, Session, State},
    config::Config,
    keys::{Device, Keys},
    platform::{BoxFuture, Platform, PlatformError},
    remote::{
        http::{ApiError, Http},
        sessions::Command,
    },
    view::{ErrorKind, ErrorView, ModelView},
};

mod accounts;
mod cloud;
mod http;
mod sessions;
mod sync;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod test;

impl Client {
    /// A client of `config`'s servers, on `platform`.
    pub fn new(config: Config, platform: Arc<dyn Platform>) -> Self {
        let backend = Remote {
            config: Arc::new(config),
            shared: Arc::new(Mutex::new(Shared::default())),
        };
        Self::with_backend(platform, Session::Starting, Box::new(backend))
    }
}

struct Remote {
    config: Arc<Config>,
    shared: Arc<Mutex<Shared>>,
}

/// What the backend's tasks share, besides the client's state.
#[derive(Default)]
struct Shared {
    device: Option<Device>,
    account: Option<StoredAccount>,
    /// lexe.bot's bearer token for the account key.
    token: Option<Token>,
    /// lexe.cloud's for the user key.
    cloud_token: Option<Token>,
    /// Counts the account's locks and sign-outs, each of which ends the
    /// tasks working for it.
    epoch: u64,
    /// The cloud homes waking, each by one task.
    waking: BTreeSet<HomeId>,
    /// The homes' sessions, each a task that takes [`Command`]s.
    sessions: BTreeMap<HomeId, UnboundedSender<Command>>,
    /// Tells the sync task that this device wrote.
    outbox: Option<UnboundedSender<()>>,
}

/// What the device keeps of its account: enough to unlock it offline.
#[derive(Clone, Serialize, Deserialize)]
struct StoredAccount {
    number: AccountNumber,
    email: Option<String>,
    kdf: KdfParams,
    sealed_seed: SealedSeed,
    sealed_wallet_seed: Option<SealedSeed>,
}

/// A bearer token, until it expires.
struct Token {
    token: String,
    /// Unix seconds.
    expires_at: u64,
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
    #[error("{}", .0.message)]
    Other(ErrorView),
}

impl Backend for Remote {
    fn start(&self, inner: &Arc<Inner>) {
        let ctx = self.ctx(inner);
        inner
            .platform
            .spawn(Box::pin(async move { ctx.start().await }));
    }

    fn run(&self, inner: &Arc<Inner>, effect: Effect) {
        let ctx = self.ctx(inner);
        let task: BoxFuture<'static, ()> = match effect {
            Effect::Account(intent) =>
                Box::pin(async move { ctx.account(intent).await }),
            Effect::Wake(home) => Box::pin(async move { ctx.wake(home).await }),
            Effect::Session { home, message } => {
                let focus = matches!(message, ToHome::Focus { .. });
                let sent = ctx.command(home, Command::Send(message));
                // Focus wakes a cloud home that sleeps, so that it is up by
                // the time the user sends.
                if sent || !focus || !ctx.is_cloud(home) {
                    return;
                }
                Box::pin(async move { ctx.wake(home).await })
            }
            Effect::Pair { home, code } => {
                ctx.command(home, Command::Pair(code));
                return;
            }
            Effect::Append(_) => {
                if let Some(outbox) = &ctx.lock().outbox {
                    let _ = outbox.unbounded_send(());
                }
                return;
            }
        };
        inner.platform.spawn(task);
    }
}

impl Remote {
    fn ctx(&self, inner: &Arc<Inner>) -> Ctx {
        let platform = inner.platform.clone();
        let backend_url = &self.config.backend_url;
        let cloud_url = &self.config.cloud_url;
        Ctx {
            client: Arc::downgrade(inner),
            bot: Http::new(
                platform.clone(),
                format!("{backend_url}/v1"),
                "lexe.bot",
            ),
            cloud: Http::new(
                platform.clone(),
                format!("{cloud_url}/api/v1"),
                "lexe.cloud",
            ),
            platform,
            config: self.config.clone(),
            shared: self.shared.clone(),
        }
    }
}

impl Ctx {
    /// The longest wait before connecting again.
    const MAX_BACKOFF: Duration = Duration::from_secs(60);

    // --- Storage --- //

    const DEVICE: &str = "device";
    const ACCOUNT: &str = "account";
    const SEED: &str = "seed";

    /// Reads what the device keeps, and opens the account if its seed is
    /// kept.
    async fn start(&self) {
        let session = match self.load().await {
            Ok(None) => Session::SignedOut { error: None },
            Ok(Some((account, None))) => Session::Locked {
                number: account.number,
                error: None,
            },
            Ok(Some((account, Some(keys)))) =>
                return self.unlock_with(&account, keys).await,
            Err(e) => Session::SignedOut {
                error: Some(e.view()),
            },
        };
        self.set_session(session);
    }

    /// The account the device keeps, if any, with its keys if it keeps the
    /// seed.
    async fn load(
        &self,
    ) -> Result<Option<(StoredAccount, Option<Keys>)>, TaskError> {
        let device =
            match self.platform.load_secret(Self::DEVICE.into()).await? {
                Some(json) => serde_json::from_slice::<Device>(&json)
                    .map_err(|e| TaskError::storage(e.to_string()))?,
                None => self.new_device().await?,
            };
        let account = self.platform.load(Self::ACCOUNT.into()).await?;
        let account = account
            .map(|json| serde_json::from_slice::<StoredAccount>(&json))
            .transpose()
            .map_err(|e| TaskError::storage(e.to_string()))?;
        let seed = match account.is_some() && self.platform.keeps_secrets() {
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
        self.platform
            .store_secret(Self::DEVICE.into(), Some(json))
            .await?;
        Ok(device)
    }

    /// Keeps `account`, and its seed where the platform keeps secrets
    /// safely.
    async fn keep(
        &self,
        account: &StoredAccount,
        keys: &Keys,
    ) -> Result<(), TaskError> {
        let json = serde_json::to_vec(account).expect("Accounts serialize");
        self.platform
            .store(Self::ACCOUNT.into(), Some(json))
            .await?;
        if self.platform.keeps_secrets() {
            let seed = keys.seed_bytes().to_vec();
            self.platform
                .store_secret(Self::SEED.into(), Some(seed))
                .await?;
        }
        self.lock().account = Some(account.clone());
        Ok(())
    }

    // --- The client --- //

    /// The account as the client holds it, unlocked, before it reads the
    /// replica.
    fn open(&self, account: &StoredAccount, keys: Keys) -> Box<Account> {
        let device = self.lock().device.clone().expect("Loaded at start");
        let account_pk = *keys.account.public_key();
        let mut state = AccountState::new(device.writer, account_pk);
        state.device_name = Some(self.config.device_name.clone());
        Box::new(Account {
            number: account.number,
            email: account.email.clone(),
            changing_password: false,
            keys,
            state,
        })
    }

    /// Opens the account with its keys and reads the replica; then the
    /// account is ready.
    async fn unlock_with(&self, account: &StoredAccount, keys: Keys) {
        let session = match self.read_replica(self.open(account, keys)).await {
            Ok(account) => Session::Ready(account),
            Err(e) => Session::Locked {
                number: account.number,
                error: Some(e.view()),
            },
        };
        let ready = matches!(session, Session::Ready(_));
        self.set_session(session);
        if ready {
            self.ready();
        }
    }

    /// Starts what an unlocked account runs.
    fn ready(&self) {
        let (outbox, wrote) = mpsc::unbounded();
        let mut shared = self.lock();
        shared.outbox = Some(outbox);
        let epoch = shared.epoch;
        drop(shared);
        let ctx = self.clone();
        let sync = async move { ctx.sync(epoch, wrote).await };
        self.platform.spawn(Box::pin(sync));

        let ctx = self.clone();
        let homes = async move { ctx.watch_homes().await };
        self.platform.spawn(Box::pin(homes));
        let ctx = self.clone();
        let models = async move {
            if let Err(e) = ctx.read_models().await {
                ctx.error(e);
            }
        };
        self.platform.spawn(Box::pin(models));
    }

    /// Reads the models a user may choose.
    async fn read_models(&self) -> Result<(), TaskError> {
        let token = self.token().await?;
        let response = self
            .bot
            .get::<ModelsResponse>("/models", Some(&token))
            .await?;
        let models = response.models.into_iter().map(|model| ModelView {
            default: model.id == response.default,
            id: model.id.0,
            name: model.name,
        });
        let models = models.collect::<Vec<_>>();
        self.update(|state| {
            if let Some(account) = state.session.account_mut() {
                account.state.models = models;
            }
        });
        Ok(())
    }

    /// Ends what the unlocked account ran: its tokens, and its tasks once
    /// they next look.
    fn forget(&self) -> Option<StoredAccount> {
        let mut shared = self.lock();
        shared.epoch += 1;
        shared.token = None;
        shared.cloud_token = None;
        shared.sessions.clear();
        shared.outbox = None;
        shared.account.clone()
    }

    /// Whether `home` is a cloud home.
    fn is_cloud(&self, home: HomeId) -> bool {
        let kind = self.update(|state| {
            let account = state.session.account_mut()?;
            Some(account.state.model.home(&home)?.home_kind)
        });
        kind.flatten() == Some(HomeKind::Cloud)
    }

    fn set_session(&self, session: Session) {
        self.update(|state| state.session = session);
    }

    /// Changes the client's state, if the client is still there.
    fn update<R>(&self, change: impl FnOnce(&mut State) -> R) -> Option<R> {
        Some(self.client.upgrade()?.update(change))
    }

    /// Reads the unlocked account's keys.
    fn with_keys<R>(
        &self,
        read: impl FnOnce(&Keys) -> R,
    ) -> Result<R, TaskError> {
        self.read_account(|account| read(&account.keys))
    }

    /// Reads the unlocked account.
    fn read_account<R>(
        &self,
        read: impl FnOnce(&Account) -> R,
    ) -> Result<R, TaskError> {
        let client = self.client.upgrade().ok_or(TaskError::Stopped)?;
        client
            .read(|state| state.session.account().map(read))
            .ok_or(TaskError::Stopped)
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

    /// Runs `work` where it holds up no task, and gives back its result.
    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let (tx, rx) = futures_channel::oneshot::channel();
        let work = Box::new(move || {
            let _ = tx.send(work());
        });
        self.platform.run_blocking(work).await;
        rx.await.expect("The work ran")
    }

    // --- Tokens --- //

    /// lexe.bot's bearer token for the account key, minted again shortly
    /// before it expires.
    async fn token(&self) -> Result<String, TaskError> {
        let now = self.now_secs();
        if let Some(token) =
            self.lock().token.as_ref().filter(|t| fresh(t, now))
        {
            return Ok(token.token.clone());
        }
        let signed = self.with_keys(|keys| auth_request(&keys.account, now))?;
        let response = self
            .bot
            .post::<_, AuthResponse>("/auth", &signed, None)
            .await?;
        let token = response.token.clone();
        self.lock().token = Some(Token {
            token: response.token,
            expires_at: response.expires_at,
        });
        Ok(token)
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

impl TaskError {
    fn storage(message: String) -> Self {
        Self::Platform(PlatformError::Storage(message))
    }

    fn other(message: &str) -> Self {
        Self::Other(ErrorView::new(ErrorKind::Other, message))
    }

    /// What to tell the user.
    fn view(&self) -> ErrorView {
        match self {
            Self::Api(e) => e.view(),
            Self::Platform(e @ PlatformError::Network(_)) =>
                ErrorView::new(ErrorKind::Network, e.to_string()),
            Self::Platform(e) =>
                ErrorView::new(ErrorKind::Other, e.to_string()),
            Self::Stopped => ErrorView::new(ErrorKind::Other, "Stopped"),
            Self::Other(view) => view.clone(),
        }
    }
}
