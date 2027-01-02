//! The inference tap: every model request goes through it. It checks the
//! model before each try, names the provider's prompt cache for the chat,
//! takes out what the home holds in confidence, retries what may be
//! retried, waits for a refill of a key at its cap, counts the tokens each
//! model used for `home/usage`, and sends prefills. It times each try until
//! its answer begins, in one line of the log, and a cloud home reports a
//! slow one to the backend (`home/slow`).
//!
//! A turn on an outside model takes the other route
//! ([`crate::outside`]), where each try needs a lease, and nothing else does.

use std::{
    collections::{BTreeMap, BTreeSet},
    slice,
    str::FromStr,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use futures_util::{future::BoxFuture, stream};
use lexe_bot_agent::provider::{
    self, Event, FirstByte, Provider, ProviderError, Request, Response,
    ResponseStream, SummaryRedaction,
};
use lexe_bot_core::{
    api::{self, RequestEnd, SlowRequest, StartTimings},
    enclave::PrivacyLevel,
    ids::{ChatId, Effort, HomeId, ModelId, NodeId},
    keys::CacheSecret,
    log::{ModelTarget, Usage, model::Model},
    outside::OutsideModel,
    session::{IncognitoCache, IncognitoPrivacy},
};
use lexe_byte_array::ByteArray;
use lexe_hex::hex;
use lexe_sha256::sha256;
use secrecy::ExposeSecret;
use tokio::{
    sync::{RwLock, RwLockWriteGuard},
    task::JoinHandle,
    time::Instant,
};

use crate::{
    connections::tools::declarations::Declarations,
    log::HomeLog,
    outside::{self, Need, Outside, Refused, Used},
    privacy,
    secrets::Secrets,
};

/// Makes a client of the provider from what `home/start` gives for it.
pub type Connect =
    Arc<dyn Fn(&api::Provider) -> Arc<dyn Provider> + Send + Sync>;

/// Sends a slow request's report to the backend.
pub type SendSlow =
    Arc<dyn Fn(SlowRequest) -> BoxFuture<'static, ()> + Send + Sync>;

/// Wraps the provider. See the module docs.
pub struct Tap {
    connect: Connect,
    declarations: Option<Declarations>,
    /// The provider's client, which a probe's new key replaces.
    client: Mutex<Client>,
    /// Names the provider's prompt caches, for the account alone.
    cache: CacheSecret,
    models: Vec<ModelId>,
    default_model: ModelId,
    /// Those of `models` that see images.
    sees_images: Vec<ModelId>,
    /// The reasoning efforts of each of `models` that takes any.
    efforts: BTreeMap<ModelId, Vec<Effort>>,
    route: Route,
    /// Each model's tokens since the last report.
    usage: Arc<Mutex<BTreeMap<ModelId, Usage>>>,
    /// When each chat was last prefilled.
    prefilled: Mutex<BTreeMap<ChatId, Instant>>,
    /// What each chat's prefills used since [`Self::take_prefilled`] last
    /// took it, by model.
    prefill_used: Mutex<BTreeMap<ChatId, BTreeMap<ModelId, Usage>>>,
    /// Taken out of every request.
    secrets: Arc<Secrets>,
    /// Whether the account may yet lift the key's cap.
    funding: Arc<dyn Funding>,
    /// Probes may overlap each other. A choice excludes them on this tap.
    refills: RwLock<()>,
    /// A cloud home's reports of its slow requests.
    slow: Option<Arc<SlowReports>>,
    privacy: Option<Arc<HomeLog>>,
    /// A cloud home's way to the models outside a TEE, if its gate is open.
    outside: Option<OutsideWay>,
}

/// A cloud home's way to the models outside a TEE.
pub enum OutsideWay {
    Open(Arc<Outside>),
    /// It has none while it has no computer to keep the log's mark on.
    NoComputer,
}

/// One private run's provider. It shares funding, checks and usage with
/// the home, and holds only the cache values of this chat.
pub(crate) struct IncognitoProvider {
    tap: Arc<Tap>,
    log: Arc<HomeLog>,
    cache: IncognitoCache,
    confirmed: IncognitoPrivacy,
}

impl IncognitoProvider {
    /// As [`Tap::ask`], for the chat's title.
    pub(crate) async fn ask(
        &self,
        request: Request,
    ) -> Result<Response, ProviderError> {
        let asked = self.tap.send(request, Purpose::Background, Some(self));
        asked.await?.response().await
    }
}

#[async_trait]
impl Provider for IncognitoProvider {
    async fn stream(
        &self,
        request: Request,
    ) -> Result<ResponseStream, ProviderError> {
        self.tap.send(request, Purpose::Turn, Some(self)).await
    }

    async fn stream_summary(
        &self,
        request: Request,
        redact: &SummaryRedaction<'_>,
    ) -> Result<ResponseStream, ProviderError> {
        self.tap
            .send(request, Purpose::Summary(redact), Some(self))
            .await
    }
}

/// Only a personal machine can be configured to call a provider directly.
#[derive(Copy, Clone, Eq, PartialEq)]
pub enum Route {
    Checked,
    DirectMachine,
    UncheckedCloud,
}

impl Route {
    fn level(self) -> PrivacyLevel {
        match self {
            Self::Checked => PrivacyLevel::Tee,
            Self::DirectMachine | Self::UncheckedCloud =>
                PrivacyLevel::Unchecked,
        }
    }

    fn authorize_background(
        self,
        level: PrivacyLevel,
    ) -> Result<PrivacyLevel, &'static str> {
        match self {
            Self::DirectMachine => Ok(level),
            Self::Checked if level == PrivacyLevel::Tee => Ok(level),
            Self::Checked => Err("Choose a model that runs in an enclave."),
            Self::UncheckedCloud =>
                Err("The cloud home can't verify its model provider."),
        }
    }

    /// A provider from before levels listed only TEE models. A missing
    /// entry in a populated map has no such guarantee. Free may have
    /// levels for models outside its list.
    fn listings(self, provider: &api::Provider) -> BTreeMap<ModelId, Listing> {
        let models =
            if self == Self::DirectMachine && provider.models.is_empty() {
                slice::from_ref(&provider.default_model)
            } else {
                provider.models.as_slice()
            };
        let mut listings = BTreeMap::<_, Listing>::new();
        for model in models {
            let listed = provider.levels.get(model).copied();
            let level = if provider.levels.is_empty() {
                PrivacyLevel::Tee
            } else {
                listed.unwrap_or(PrivacyLevel::Unchecked)
            };
            listings
                .entry(model.clone())
                .and_modify(|entry| entry.selection_level = None)
                .or_insert(Listing {
                    level: self.level().max(level),
                    selection_level: listed
                        .filter(|_| !provider.models.is_empty()),
                });
        }
        listings
    }
}

struct Listing {
    level: PrivacyLevel,
    /// The explicit level agreed by the start and refill listings.
    /// Duplicate IDs or changed capabilities invalidate this evidence.
    selection_level: Option<PrivacyLevel>,
}

/// Permission for a turn never extends to automatic titles or prefills.
#[derive(Copy, Clone)]
enum Purpose<'a> {
    Turn,
    Background,
    Summary(&'a SummaryRedaction<'a>),
}

/// The first route's client, the key it calls with and the models still
/// served.
struct Client {
    key: String,
    key_generation: u64,
    inner: Arc<dyn Provider>,
    listings: BTreeMap<ModelId, Listing>,
    /// The models that only the outside route may serve.
    outside: BTreeSet<ModelId>,
}

/// The retries of a request that failed in a way that may pass.
struct Retries {
    step: Duration,
    tries: usize,
}

impl Client {
    /// Whether `model` may take the first route, which an outside one never
    /// does.
    fn authorize(
        &self,
        route: Route,
        model: &ModelId,
    ) -> Result<PrivacyLevel, &'static str> {
        let listing = self
            .listings
            .get(model)
            .filter(|_| !self.outside.contains(model))
            .ok_or("That model isn't available")?;
        route.authorize_background(listing.level)
    }
}

/// What the backend says of the home's account, whose credit the refills of
/// the key's cap follow, by starting the home again.
#[async_trait]
pub trait Funding: Send + Sync {
    async fn probe(&self) -> Probe;
}

/// What starting the home again told.
pub enum Probe {
    /// The account has credit, and the backend gives the home this provider,
    /// whose key a start may have replaced.
    Funded(api::Provider),
    /// The account has no credit left.
    NoCredit,
    /// The backend failed: the account may have credit.
    Unknown,
}

/// Reports a home's slow requests, a minute apart at most, each in a task
/// of its own, so that no turn waits on it.
pub struct SlowReports {
    home: HomeId,
    /// A wait for an answer longer than this is slow.
    slow_ms: u32,
    send: SendSlow,
    /// When the last report went, and how many slow requests went
    /// unreported since.
    last: Mutex<Option<(Instant, u32)>>,
    /// The last report's send, until a stop waits for it.
    sending: Mutex<Option<JoinHandle<()>>>,
}

/// Times a try of a model request from its send until its answer begins,
/// or it ends without one, then logs the times and reports them if the
/// wait was slow. Dropped before then, it ended as stopped.
struct RequestClock {
    model: ModelId,
    attempt: u32,
    sent: Instant,
    headers: Option<Instant>,
    first_byte: FirstByte,
    slow: Option<Arc<SlowReports>>,
    ended: bool,
}

impl Tap {
    /// How long a prefill keeps the cache warm enough not to send another.
    const PREFILL_INTERVAL: Duration = Duration::from_secs(60);
    /// How often a request that failed in a way that may pass is sent.
    const TRIES: usize = 5;
    /// How long before the first retry; each waits twice as long as the
    /// last.
    const RETRY_WAIT: Duration = if cfg!(test) {
        Duration::from_millis(10)
    } else {
        Duration::from_millis(500)
    };
    /// The longest a refusal's `Retry-After` may ask to wait before a retry,
    /// in place of the step's wait. One that asks longer fails at once.
    const MAX_ASKED_WAIT: Duration = Duration::from_secs(8);
    /// How often a request refused at the key's cap is sent again.
    const CAP_RETRY: Duration = if cfg!(test) {
        Duration::from_millis(10)
    } else {
        Duration::from_secs(10)
    };
    /// How long it waits for a refill. A refill follows lexerouter's usage
    /// feed, whose entries trail usage by about 70 seconds, and the backend
    /// reads the feed every 10, so two minutes outlast that lag.
    const CAP_WAIT: Duration = if cfg!(test) {
        Duration::from_millis(200)
    } else {
        Duration::from_secs(120)
    };
    /// Each probe's budget includes waiting for a choice on this tap.
    const PROBE_TIMEOUT: Duration = if cfg!(test) {
        Duration::from_millis(50)
    } else {
        Duration::from_secs(5)
    };

    const NO_COMPUTER: &str = "Models outside a TEE need the cloud computer, \
                               which isn't running now. Choose a TEE model.";

    /// A tap of the client `connect` makes for `provider`, which reports its
    /// slow requests to `slow` if any.
    pub fn new(
        connect: Connect,
        cache: CacheSecret,
        provider: &api::Provider,
        route: Route,
        secrets: Arc<Secrets>,
        funding: Arc<dyn Funding>,
        slow: Option<SlowReports>,
    ) -> Self {
        let client = Client {
            key: provider.key.clone(),
            key_generation: 0,
            inner: connect(provider),
            listings: route.listings(provider),
            outside: BTreeSet::new(),
        };
        Self {
            connect,
            declarations: None,
            client: Mutex::new(client),
            cache,
            models: provider.models.clone(),
            default_model: provider.default_model.clone(),
            sees_images: provider.sees_images.clone(),
            efforts: provider.efforts.clone(),
            route,
            usage: Arc::new(Mutex::new(BTreeMap::new())),
            prefilled: Mutex::new(BTreeMap::new()),
            prefill_used: Mutex::new(BTreeMap::new()),
            secrets,
            funding,
            refills: RwLock::new(()),
            slow: slow.map(Arc::new),
            privacy: None,
            outside: None,
        }
    }

    pub fn with_privacy(mut self, log: Option<Arc<HomeLog>>) -> Self {
        self.privacy = log;
        self
    }

    /// Serves the outside models too, of those that `provider` doesn't run
    /// in TEEs, by the `outside` way. Without the computer that it needs,
    /// each is refused with the reason.
    pub fn with_outside(
        mut self,
        outside: Option<OutsideWay>,
        provider: &api::Provider,
    ) -> Self {
        if outside.is_none() {
            return self;
        }
        let client = self.client.get_mut().unwrap();
        for model in helpers::outside_models(provider) {
            let id = ModelId::from(model.id);
            client.outside.insert(id.clone());
            if !self.models.contains(&id) {
                self.models.push(id.clone());
            }
            if model.sees_images && !self.sees_images.contains(&id) {
                self.sees_images.push(id.clone());
            }
            let efforts = model.efforts.iter().copied().map(Effort::from);
            self.efforts.insert(id, efforts.collect());
        }
        self.outside = outside;
        self
    }

    pub(crate) fn incognito(
        self: &Arc<Self>,
        log: Arc<HomeLog>,
        cache: IncognitoCache,
        confirmed: IncognitoPrivacy,
    ) -> IncognitoProvider {
        IncognitoProvider {
            tap: self.clone(),
            log,
            cache,
            confirmed,
        }
    }

    pub(crate) fn with_connection_declarations(
        mut self,
        declarations: Option<Declarations>,
    ) -> Self {
        self.declarations = declarations;
        self
    }

    pub fn enforces_tee_only(&self) -> bool {
        self.privacy.is_some()
    }

    pub fn check_lock(
        &self,
        model: &Model,
        level: PrivacyLevel,
    ) -> Result<(), &'static str> {
        let Some(log) = &self.privacy else {
            return Ok(());
        };
        if level != PrivacyLevel::Tee && log.is_relocked() {
            return Err(privacy::TEE_ONLY);
        }
        privacy::authorize(model, level)
    }

    pub fn allows_memory(&self, model: &Model, chosen: &ModelId) -> bool {
        !self.enforces_tee_only()
            || self
                .authorize(chosen)
                .is_ok_and(|level| privacy::allows_memory(model, level))
    }

    /// Whether a panic poisoned one of its locks.
    pub(crate) fn is_poisoned(&self) -> bool {
        let slow = self.slow.as_ref().is_some_and(|slow| slow.is_poisoned());
        self.client.is_poisoned()
            || self.usage.is_poisoned()
            || self.prefilled.is_poisoned()
            || self.prefill_used.is_poisoned()
            || slow
    }

    pub fn default_model(&self) -> &ModelId {
        &self.default_model
    }

    /// Check the exact model for a turn, even for a new chat or a chat whose
    /// words have already left the enclaves.
    pub fn authorize(
        &self,
        model: &ModelId,
    ) -> Result<PrivacyLevel, &'static str> {
        if !self.is_outside(model) {
            return self.authorize_first(model);
        }
        match &self.outside {
            Some(OutsideWay::Open(_)) => Ok(PrivacyLevel::Zdr),
            Some(OutsideWay::NoComputer) | None => Err(Self::NO_COMPUTER),
        }
    }

    /// As [`Self::authorize`], for what only the first route may take.
    pub fn authorize_first(
        &self,
        model: &ModelId,
    ) -> Result<PrivacyLevel, &'static str> {
        self.client.lock().unwrap().authorize(self.route, model)
    }

    /// Whether only the outside route may serve `model`.
    pub fn is_outside(&self, model: &ModelId) -> bool {
        self.client.lock().unwrap().outside.contains(model)
    }

    pub(crate) async fn hold_refills(&self) -> RwLockWriteGuard<'_, ()> {
        self.refills.write().await
    }

    /// Route and listing evidence only. A writer must recheck the exact
    /// target at commit. Each later turn must authorize every attempt.
    pub(crate) fn can_select_tee(&self, model: &ModelId) -> bool {
        if model.0.is_empty() || model.0.contains(char::is_whitespace) {
            return false;
        }
        let client = self.client.lock().unwrap();
        client.listings.get(model).is_some_and(|listing| {
            listing.selection_level == Some(PrivacyLevel::Tee)
        }) && client.authorize(self.route, model) == Ok(PrivacyLevel::Tee)
    }

    /// Checks one target against the current route, listing and account.
    pub(crate) fn selection_level(
        &self,
        model: &Model,
        target: &ModelTarget,
    ) -> Result<Option<PrivacyLevel>, &'static str> {
        if let ModelTarget::Tee(id) = target {
            return Ok(self.can_select_tee(id).then_some(PrivacyLevel::Tee));
        }

        let id = target.model();
        let level = match self.is_outside(id) {
            true => self.authorize(id)?,
            false => self.first_zdr_level(id)?,
        };
        if !self.enforces_tee_only() {
            return Err("This home can't switch to a model outside a TEE.");
        }
        self.check_lock(model, level)?;
        if matches!(target, ModelTarget::ZdrWarningOff(_))
            && model.privacy().warn_on_switch
        {
            return Err(
                "Confirm this switch before choosing a model outside a TEE.",
            );
        }
        Ok(Some(level))
    }

    /// The level of `model`, listed as outside a TEE on the first route.
    fn first_zdr_level(
        &self,
        model: &ModelId,
    ) -> Result<PrivacyLevel, &'static str> {
        let client = self.client.lock().unwrap();
        let listing = client
            .listings
            .get(model)
            .filter(|_| self.models.contains(model))
            .ok_or("That model isn't available on this home.")?;
        match listing.selection_level {
            Some(PrivacyLevel::Zdr) => client.authorize(self.route, model),
            Some(PrivacyLevel::Tee) =>
                Err("That model runs in a TEE. Choose it again."),
            _ => Err("This home can't tell how that model handles your data. \
                      Choose another model."),
        }
    }

    pub fn can_prefill(&self, level: PrivacyLevel) -> bool {
        self.route.authorize_background(level).is_ok()
    }

    /// The models the provider serves, which a chat may choose.
    pub fn models(&self) -> &[ModelId] {
        &self.models
    }

    /// The server lists models cheapest first. A direct provider without
    /// a list takes its own default.
    pub fn title_model(&self) -> Option<&ModelId> {
        if self.route == Route::DirectMachine {
            return Some(self.models.first().unwrap_or(&self.default_model));
        }
        let client = self.client.lock().unwrap();
        self.models
            .iter()
            .find(|model| client.authorize(self.route, model).is_ok())
    }

    /// Those of [`Self::models`] that see images.
    pub fn sees_images(&self) -> &[ModelId] {
        &self.sees_images
    }

    /// The reasoning efforts `model` takes, if any.
    pub fn efforts(&self, model: &ModelId) -> &[Effort] {
        self.efforts.get(model).map_or(&[], Vec::as_slice)
    }

    /// The key the provider is called with, which a refill may replace.
    pub fn key(&self) -> String {
        self.client.lock().unwrap().key.clone()
    }

    /// Takes the tokens counted since the last call.
    pub fn take_usage(&self) -> BTreeMap<ModelId, Usage> {
        std::mem::take(&mut self.usage.lock().unwrap())
    }

    /// Puts back usage that wasn't reported.
    pub fn restore_usage(&self, usage: BTreeMap<ModelId, Usage>) {
        let mut counts = self.usage.lock().unwrap();
        for (model, usage) in usage {
            Self::count(&mut counts, model, usage);
        }
    }

    /// Waits for the last slow request's report to go, if it may be going.
    pub async fn reported(&self) {
        let slow = self.slow.as_ref();
        let sending = slow.and_then(|slow| slow.sending.lock().unwrap().take());
        if let Some(sending) = sending {
            let _ = sending.await;
        }
    }

    /// Prefills the provider's cache with `request`, the chat's next, unless
    /// the chat was prefilled lately, and holds what it used for
    /// [`Self::take_prefilled`].
    pub async fn prefill(&self, chat: ChatId, request: Request) {
        {
            let mut prefilled = self.prefilled.lock().unwrap();
            let now = Instant::now();
            let recent = prefilled.get(&chat).is_some_and(|at| {
                now.duration_since(*at) < Self::PREFILL_INTERVAL
            });
            if recent {
                return;
            }
            prefilled.insert(chat, now);
        }
        let request = Request {
            max_tokens: Some(1),
            ..request
        };
        // A prefill doesn't wait out a cap: a refill comes, or the turn's
        // own request waits for it.
        let response = match self.ask(request).await {
            Ok(response) => response,
            Err(error) => return tracing::debug!("Prefill failed: {error:?}"),
        };
        if let Some(usage) = response.usage {
            let mut used = self.prefill_used.lock().unwrap();
            let used = used.entry(chat).or_default();
            Self::count(used, response.model, usage);
        }
    }

    /// What `chat`'s prefills used since this last took it, by model.
    pub fn take_prefilled(&self, chat: ChatId) -> BTreeMap<ModelId, Usage> {
        let mut used = self.prefill_used.lock().unwrap();
        used.remove(&chat).unwrap_or_default()
    }

    /// Whether `chat`'s prefills used anything since it was last taken.
    #[cfg(test)]
    pub fn has_prefilled(&self, chat: ChatId) -> bool {
        self.prefill_used.lock().unwrap().contains_key(&chat)
    }

    /// Sends a title request or prefill and reads the whole response.
    /// A refusal at the key's cap fails at once.
    pub async fn ask(
        &self,
        request: Request,
    ) -> Result<Response, ProviderError> {
        self.send(request, Purpose::Background, None)
            .await?
            .response()
            .await
    }

    /// The provider's cache namespace for the account, Tinfoil's
    /// `user_cache_secret`: the cache secret's hash under a label of its
    /// own, which only the account's homes, cloud and machine, derive. It is
    /// the only wall between accounts whose keys share an organization at
    /// the provider. The proxy on a host passes it through.
    fn cache_namespace(&self) -> provider::CacheSecret {
        const DOMAIN: &[u8] = b"lexe.bot/user-cache-secret/v1";
        let digest = sha256::digest_many(&[DOMAIN, self.cache.expose_secret()]);
        provider::CacheSecret(hex::encode(digest.as_slice()))
    }

    /// The provider's cache key for the chat whose path starts at `root`,
    /// which the harness gives as the request's key. Hashing the root with
    /// the cache secret keeps the secret from the provider and the cache
    /// from other accounts, and a chat's forks share the key.
    fn cache_key(&self, root: Option<&str>) -> String {
        const DOMAIN: &[u8] = b"lexe.bot/cache-key/v1";
        let root = root.and_then(|root| NodeId::from_str(root).ok());
        let root = root.as_ref().map_or(&[][..], |root| root.as_slice());
        let secret = self.cache.expose_secret();
        let digest = sha256::digest_many(&[DOMAIN, secret, root]);
        hex::encode(&digest.as_slice()[..16])
    }

    fn count(
        counts: &mut BTreeMap<ModelId, Usage>,
        model: ModelId,
        usage: Usage,
    ) {
        let total = counts.entry(model).or_default();
        *total = total.saturating_add(usage);
    }

    /// Keep the probe and publication together. Only a new key warrants
    /// an immediate retry.
    async fn probe(
        &self,
        key_generation: u64,
        probed_key: &mut Option<u64>,
    ) -> Result<bool, ProviderError> {
        let _probe = self.refills.read().await;
        // Once Funding starts, even a timeout counts for the refused key.
        *probed_key = Some(key_generation);
        match self.funding.probe().await {
            Probe::Funded(provider) => Ok(self.rekey(&provider)),
            Probe::NoCredit => Err(ProviderError::NoCredit),
            Probe::Unknown => Ok(false),
        }
    }

    /// A refill may withdraw a model or change its level even with the
    /// same key. Never widen access until the home starts again.
    fn rekey(&self, provider: &api::Provider) -> bool {
        let mut client = self.client.lock().unwrap();
        let listings = self.route.listings(provider);
        client.listings.retain(|model, old| {
            let Some(new) = listings.get(model) else {
                return false;
            };

            // Ordinary turns use the capabilities from startup. A change
            // makes that view unsafe for an explicit selection.
            if old.selection_level != new.selection_level
                || self.sees_images.contains(model)
                    != provider.sees_images.contains(model)
                || self.efforts.get(model) != provider.efforts.get(model)
            {
                old.selection_level = None;
            }
            old.level == new.level
        });
        // A model that now runs in TEEs waits for the next start.
        let outside = helpers::outside_models(provider)
            .map(|model| ModelId::from(model.id))
            .collect::<BTreeSet<_>>();
        client.outside.retain(|model| outside.contains(model));
        if client.key == provider.key {
            return false;
        }
        self.secrets.add(&provider.key);
        client.key.clone_from(&provider.key);
        client.key_generation += 1;
        client.inner = (self.connect)(provider);
        tracing::info!("The backend gave the home a new key");
        true
    }

    /// Whether the same request may yet succeed: the network or the
    /// provider failed, rather than the request.
    fn retryable(error: &ProviderError) -> bool {
        match error {
            ProviderError::Unreachable(_) | ProviderError::Transport(_) => true,
            ProviderError::Status { status, .. } =>
                *status == 429 || *status >= 500,
            // The user has waited minutes already, and would wait as long
            // again for each try.
            ProviderError::FirstTimeout(_) | ProviderError::IdleTimeout(_) =>
                false,
            ProviderError::TooLong(_)
            | ProviderError::AtCap(_)
            | ProviderError::NoCredit
            | ProviderError::Failed(_)
            | ProviderError::EndedEarly
            | ProviderError::Response(_)
            | ProviderError::Unchecked(_) => false,
        }
    }

    /// How long to wait before sending again a request that failed with
    /// `error`: as long as its refusal's `Retry-After` asks, up to
    /// [`Self::MAX_ASKED_WAIT`], or else `step`. `None` if it isn't sent
    /// again.
    fn retry_wait(error: &ProviderError, step: Duration) -> Option<Duration> {
        if !Self::retryable(error) {
            return None;
        }
        match error {
            ProviderError::Status {
                retry_after: Some(asked),
                ..
            } => (*asked <= Self::MAX_ASKED_WAIT).then_some(*asked),
            _ => Some(step),
        }
    }
}

#[async_trait]
impl Provider for Tap {
    /// Sends `request`, waiting a while for a refill if the key is at its
    /// cap. Dropping it, as a stop does, stops the wait. Logs the detail of
    /// a failure, whose words are the user's.
    async fn stream(
        &self,
        request: Request,
    ) -> Result<ResponseStream, ProviderError> {
        let stream = self.send(request, Purpose::Turn, None).await;
        stream.inspect_err(|e| tracing::warn!("A model request failed: {e:?}"))
    }

    async fn stream_summary(
        &self,
        request: Request,
        redact: &SummaryRedaction<'_>,
    ) -> Result<ResponseStream, ProviderError> {
        let stream = self.send(request, Purpose::Summary(redact), None).await;
        stream.inspect_err(|e| tracing::warn!("A model request failed: {e:?}"))
    }
}

impl Tap {
    /// Checks the model before each attempt and counts the response's usage.
    /// Only turns probe the backend at the key's cap. The turn retries
    /// immediately with a new key or every [`Self::CAP_RETRY`]
    /// until [`Self::CAP_WAIT`] expires or the account runs out of credit.
    /// Expiry means [`ProviderError::NoCredit`] unless a local choice
    /// blocked every probe for the refused key.
    async fn send(
        &self,
        mut request: Request,
        purpose: Purpose<'_>,
        incognito: Option<&IncognitoProvider>,
    ) -> Result<ResponseStream, ProviderError> {
        // The provider merges params into the body after writing the model.
        if request.params.contains_key("model") {
            return Err(ProviderError::Failed(Some(
                "Conflicting model selection".to_owned(),
            )));
        }
        // The first route refuses an outside model.
        if !matches!(purpose, Purpose::Background)
            && incognito.is_none()
            && let Some(OutsideWay::Open(outside)) = &self.outside
            && self.is_outside(&request.model)
        {
            return self.send_outside(outside, request, purpose).await;
        }

        let model = request.model.clone();
        let (key, namespace) = match incognito {
            Some(private) => (
                hex::encode(&private.cache.key),
                provider::CacheSecret(hex::encode(&private.cache.namespace)),
            ),
            None => (
                self.cache_key(request.cache_key.as_deref()),
                self.cache_namespace(),
            ),
        };
        request.cache_key = Some(key);
        request.cache_secret = Some(namespace);
        if incognito.is_some() {
            // OpenAI merges provider params after the cache fields.
            request.params.remove("prompt_cache_key");
            request.params.remove("user_cache_secret");
        }
        let privacy = incognito.map(|run| &run.log).or(self.privacy.as_ref());
        let mut sent_memory = None;
        let mut retries = Retries::new();
        let mut attempt = 0;
        let mut cap_deadline = None;
        let mut probed_key = None;
        let (inner, clock) = loop {
            if incognito.is_some_and(|run| run.log.halted().is_some()) {
                return Err(privacy::provider_failure(
                    "The home's account log halted.",
                ));
            }
            let authorize = |account: Option<&Model>| {
                let client = self.client.lock().unwrap();
                let level = client.authorize(self.route, &model)?;
                let allows_memory = match account {
                    Some(account) => {
                        if let Some(run) = incognito {
                            privacy::incognito(account, level, run.confirmed)?;
                        } else {
                            privacy::authorize(account, level)?;
                        }
                        privacy::allows_memory(account, level)
                    }
                    None => true,
                };
                Ok((client.inner.clone(), client.key_generation, allows_memory))
            };
            let (inner, key_generation, allows_memory) = match privacy {
                Some(log) => log.read(|account| authorize(Some(account))),
                None => authorize(None),
            }
            .map_err(privacy::provider_failure)?;

            let private = incognito.is_some();
            self.ready(
                &mut request,
                purpose,
                allows_memory,
                private,
                &mut sent_memory,
            )?;
            attempt += 1;
            let mut clock = (!private).then(|| {
                RequestClock::new(model.clone(), attempt, self.slow.clone())
            });
            let sent = inner.stream(request.clone()).await;
            if let Some(clock) = &mut clock {
                clock.responded(&sent);
            }
            match sent {
                Ok(inner) => break (inner, clock),
                Err(ProviderError::AtCap(message))
                    if !matches!(purpose, Purpose::Background) =>
                {
                    let deadline = *cap_deadline
                        .get_or_insert_with(|| Instant::now() + Self::CAP_WAIT);
                    let probe = self.probe(key_generation, &mut probed_key);
                    let result =
                        tokio::time::timeout(Self::PROBE_TIMEOUT, probe);
                    if let Ok(changed) = result.await
                        && changed?
                    {
                        continue;
                    }
                    let left =
                        deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        if probed_key != Some(key_generation) {
                            return Err(ProviderError::AtCap(message));
                        }
                        return Err(ProviderError::NoCredit);
                    }
                    if !private {
                        tracing::info!("At the key's cap, waiting: {message}");
                    }
                    tokio::time::sleep(Self::CAP_RETRY.min(left)).await;
                }
                Err(error) => retries.after(error, private).await?,
            }
        };
        Ok(self.counted(inner, model, clock, None))
    }

    /// Sends a turn's `request` on the outside route, where each try needs a
    /// lease of its own. A key that the provider refuses is asked for again
    /// once.
    async fn send_outside(
        &self,
        outside: &Outside,
        mut request: Request,
        purpose: Purpose<'_>,
    ) -> Result<ResponseStream, ProviderError> {
        outside::prepare(&mut request);
        // `ready` applies them too, but the key has to cover them.
        if let Some(declarations) = &self.declarations {
            declarations.apply(&mut request);
        }
        let need = Need::of(&request);
        let model = &need.model;
        let mut refused_key = None;
        let mut sent_memory = None;
        let mut retries = Retries::new();
        let mut attempt = 0;
        let log_deadline = Instant::now() + Outside::LOG_WAIT;
        let (inner, used, clock) = loop {
            let lease = outside.lease(&need, refused_key, log_deadline).await?;
            let allows_memory = self
                .authorize_outside(model)
                .map_err(privacy::provider_failure)?;
            self.ready(
                &mut request,
                purpose,
                allows_memory,
                false,
                &mut sent_memory,
            )?;
            attempt += 1;
            let mut clock =
                RequestClock::new(model.clone(), attempt, self.slow.clone());
            let request = request.clone();
            let sent = lease
                .send(async |client| client.stream(request).await)
                .await;
            if let Ok(sent) = &sent {
                clock.responded(sent);
            }
            match sent {
                Ok(Ok(inner)) => break (inner, lease.into_used(), clock),
                Ok(Err(error)) if Refused::is_of_key(&error) => {
                    tracing::info!("The outside route's key failed: {error:?}");
                    if refused_key.replace(lease.key_id).is_some() {
                        return Err(Refused::NoKey.into());
                    }
                }
                Ok(Err(error)) =>
                    retries.after(need.refusal(error), false).await?,
                // The next lease waits for what may pass, if time is left.
                Err(Refused::Lock(refusal))
                    if refusal.may_pass() && retries.take() => {}
                Err(refused) => return Err(refused.into()),
            }
        };
        Ok(self.counted(inner, need.model, Some(clock), Some(used)))
    }

    /// Whether a turn on the outside `model` may use the shared memory, if
    /// the account lets it run there at all.
    fn authorize_outside(&self, model: &ModelId) -> Result<bool, &'static str> {
        let log = self.privacy.as_ref().ok_or(privacy::TEE_ONLY)?;
        if !self.is_outside(model) {
            return Err(Refused::NOT_OFFERED);
        }
        log.read(|account| {
            self.check_lock(account, PrivacyLevel::Zdr)?;
            Ok(privacy::allows_memory(account, PrivacyLevel::Zdr))
        })
    }

    /// Readies `request` for a try. The first takes out what the home
    /// withholds, and notes in `sent_memory` whether the body may hold a
    /// memory exchange. Retries keep the same body, so one fails if access
    /// to memory was revoked since and the body holds such an exchange.
    fn ready(
        &self,
        request: &mut Request,
        purpose: Purpose<'_>,
        allows_memory: bool,
        private: bool,
        sent_memory: &mut Option<bool>,
    ) -> Result<(), ProviderError> {
        if let Some(sent_memory) = *sent_memory {
            let has_memory = || match purpose {
                Purpose::Summary(redact) =>
                    redact(privacy::withhold_tool).is_some(),
                _ => true,
            };
            return match !allows_memory && sent_memory && has_memory() {
                true => Err(privacy::provider_failure(privacy::MEMORY_OFF)),
                false => Ok(()),
            };
        }

        if !allows_memory {
            match purpose {
                Purpose::Summary(redact) => {
                    if let Some(message) = redact(privacy::withhold_tool) {
                        *request
                            .messages
                            .last_mut()
                            .expect("Summary transcript") = message;
                    }
                }
                _ => privacy::redact(request),
            }
        }
        *sent_memory = Some(
            allows_memory
                && (matches!(purpose, Purpose::Summary(_))
                    || privacy::contains_memory(request)),
        );
        // Grant changes can affect the next request, including the next step
        // of a turn. Retries reuse this request's snapshot.
        if !private && let Some(declarations) = &self.declarations {
            declarations.apply(request);
        }
        self.secrets.scrub_request(request);
        Ok(())
    }

    /// The answer `inner`, which ends the clock at its first event, as that
    /// begins the answer unless it fails, logs a failure's detail, and counts
    /// the usage that the final response reports. A private one has no clock.
    /// It holds the outside route's key while it lasts.
    fn counted(
        &self,
        inner: ResponseStream,
        model: ModelId,
        clock: Option<RequestClock>,
        used: Option<Used>,
    ) -> ResponseStream {
        let private = clock.is_none();
        let state = (inner, self.usage.clone(), model, clock, used);
        let events = stream::unfold(
            state,
            move |(mut inner, usage, model, mut clock, used)| async move {
                let event = inner.next().await;
                if let Some(mut clock) = clock.take() {
                    match &event {
                        Some(Ok(_)) => clock.end(RequestEnd::Began, None),
                        Some(Err(error)) => clock.failed(error),
                        None => clock.end(RequestEnd::Failed, None),
                    }
                }
                let event = event?;
                if !private && let Err(e) = &event {
                    tracing::warn!("A model response failed: {e:?}");
                }
                if let Ok(Event::Done(response)) = &event
                    && let Some(used) = response.usage
                {
                    let counts = &mut usage.lock().unwrap();
                    Self::count(counts, model.clone(), used);
                }
                Some((event, (inner, usage, model, clock, used)))
            },
        );
        ResponseStream::new(events)
    }
}

impl Retries {
    fn new() -> Self {
        Self {
            step: Tap::RETRY_WAIT,
            tries: 1,
        }
    }

    /// Takes one more try, if one is left.
    fn take(&mut self) -> bool {
        let left = self.tries < Tap::TRIES;
        self.tries += usize::from(left);
        left
    }

    /// Waits to send again the request that failed with `error`, or gives
    /// `error` back if it isn't sent again.
    async fn after(
        &mut self,
        error: ProviderError,
        private: bool,
    ) -> Result<(), ProviderError> {
        let Some(wait) = Tap::retry_wait(&error, self.step) else {
            return Err(error);
        };
        if !self.take() {
            return Err(error);
        }
        if !private {
            tracing::debug!("Retrying a model request: {error:?}");
        }
        tokio::time::sleep(wait).await;
        self.step *= 2;
        Ok(())
    }
}

impl SlowReports {
    /// How long after a report the next may go.
    const EVERY: Duration = Duration::from_secs(60);

    /// Reports of `home`'s requests that wait over `slow_ms` for their
    /// answer, which `send` sends.
    pub fn new(home: HomeId, slow_ms: u32, send: SendSlow) -> Self {
        Self {
            home,
            slow_ms,
            send,
            last: Mutex::new(None),
            sending: Mutex::new(None),
        }
    }

    fn is_poisoned(&self) -> bool {
        self.last.is_poisoned() || self.sending.is_poisoned()
    }

    /// Sends `report`, unless a report went less than [`Self::EVERY`] ago,
    /// in which case the next report counts it as dropped.
    fn offer(&self, mut report: SlowRequest) {
        let now = Instant::now();
        let mut last = self.last.lock().unwrap();
        if let Some((at, dropped)) = &mut *last
            && now < *at + Self::EVERY
        {
            *dropped += 1;
            return;
        }
        report.dropped = last.map_or(0, |(_, dropped)| dropped);
        *last = Some((now, 0));
        drop(last);
        let sending = tokio::spawn((self.send)(report));
        *self.sending.lock().unwrap() = Some(sending);
    }
}

impl RequestClock {
    /// The clock of the `attempt`th send of a request to `model`, sent now.
    fn new(
        model: ModelId,
        attempt: u32,
        slow: Option<Arc<SlowReports>>,
    ) -> Self {
        Self {
            model,
            attempt,
            sent: Instant::now(),
            headers: None,
            first_byte: FirstByte::default(),
            slow,
            ended: false,
        }
    }

    /// Notes that the response to the send came now: its headers, or the
    /// error that ended it.
    fn responded(&mut self, sent: &Result<ResponseStream, ProviderError>) {
        match sent {
            Ok(stream) => {
                self.headers = Some(Instant::now());
                self.first_byte = stream.first_byte();
            }
            Err(error) => self.failed(error),
        }
    }

    /// Ends it as `error` ended the request. A refusal's headers came now.
    fn failed(&mut self, error: &ProviderError) {
        let (end, status) = match error {
            ProviderError::FirstTimeout(_) | ProviderError::IdleTimeout(_) =>
                (RequestEnd::Timeout, None),
            ProviderError::Unreachable(_) | ProviderError::Transport(_) =>
                (RequestEnd::Transport, None),
            ProviderError::Status { status, .. } =>
                (RequestEnd::Refused, Some(*status)),
            ProviderError::TooLong(_)
            | ProviderError::AtCap(_)
            | ProviderError::NoCredit => (RequestEnd::Refused, None),
            ProviderError::Failed(_)
            | ProviderError::EndedEarly
            | ProviderError::Response(_)
            | ProviderError::Unchecked(_) => (RequestEnd::Failed, None),
        };
        if end == RequestEnd::Refused {
            self.headers.get_or_insert_with(Instant::now);
        }
        self.end(end, status);
    }

    /// Ends it now as `end`, with a refusal's `status` if it gave one,
    /// unless it has ended: logs the times, and reports them if the wait
    /// was slow.
    fn end(&mut self, end: RequestEnd, status: Option<u16>) {
        if std::mem::replace(&mut self.ended, true) {
            return;
        }
        // Each time from the send, kept under the hour the backend takes.
        let ms = |at: Instant| {
            let ms = at.duration_since(self.sent).as_millis();
            let ms = u32::try_from(ms).unwrap_or(u32::MAX);
            ms.min(StartTimings::MAX_MS - 1)
        };
        let headers_ms = self.headers.map(ms);
        let first_byte_ms = self.first_byte.get().map(ms);
        let waited_ms = ms(Instant::now());
        tracing::info!(
            model = %self.model,
            attempt = self.attempt,
            headers_ms,
            first_byte_ms,
            waited_ms,
            ?end,
            status,
            "Timed a model request"
        );

        if let Some(reports) = &self.slow
            && waited_ms > reports.slow_ms
        {
            reports.offer(SlowRequest {
                home: reports.home,
                model: self.model.clone(),
                attempt: self.attempt,
                headers_ms,
                first_byte_ms,
                waited_ms,
                end,
                dropped: 0,
            });
        }
    }
}

impl Drop for RequestClock {
    fn drop(&mut self) {
        self.end(RequestEnd::Stopped, None);
    }
}

mod helpers {
    use super::*;

    /// The models that only the outside route may serve, which are none that
    /// `provider` runs in TEEs.
    pub(super) fn outside_models(
        provider: &api::Provider,
    ) -> impl Iterator<Item = &'static OutsideModel> {
        // A provider from before levels listed only TEE models.
        let unlevelled = match provider.levels.is_empty() {
            true => provider.models.as_slice(),
            false => &[],
        };
        let levelled = provider.levels.iter();
        let tee_models = levelled
            .filter(|(_, level)| **level == PrivacyLevel::Tee)
            .map(|(model, _)| model)
            .chain(unlevelled);
        OutsideModel::ALL.iter().filter_map(move |model| {
            OutsideModel::find(&ModelId::from(model.id), tee_models.clone())
        })
    }
}

#[cfg(test)]
mod test {
    use std::{collections::VecDeque, iter};

    use futures_util::FutureExt;
    use lexe_bot_agent::{
        harness::HarnessError,
        provider::{Message, Response, Stop, openai::OpenAi},
        test_utils::endpoint::{Reply, ScriptedEndpoint},
    };
    use lexe_bot_core::{
        api::SealedRecord,
        keys::AgentSecret,
        log::{Body, Privacy, PrivacyChange},
    };
    use secrecy::Secret;

    use super::*;
    use crate::{
        backend::Backend,
        log::lock::test::{World, within},
        test_utils::backend::OutsideCall,
    };

    /// Fails each request's first try as unreachable, then answers it with
    /// fixed usage, keeping what it was sent.
    #[derive(Default)]
    struct Flaky(Mutex<Vec<Request>>);

    #[async_trait]
    impl Provider for Flaky {
        async fn stream(
            &self,
            request: Request,
        ) -> Result<ResponseStream, ProviderError> {
            let mut sent = self.0.lock().unwrap();
            sent.push(request.clone());
            if sent.len() % 2 == 1 {
                let down = "Connection refused".to_owned();
                return Err(ProviderError::Unreachable(down));
            }
            let usage = Usage {
                input_tokens: 10,
                output_tokens: 2,
                cached_tokens: 8,
            };
            let response = Response {
                model: request.model,
                text: "Hi".to_owned(),
                reasoning: None,
                calls: Vec::new(),
                usage: Some(usage),
                stop: Stop::End,
            };
            let events = [Ok(Event::Done(response))];
            Ok(ResponseStream::new(stream::iter(events)))
        }
    }

    /// An answer of "Hi" from `model`, with no usage.
    fn hi(model: ModelId) -> ResponseStream {
        let response = Response {
            model,
            text: "Hi".to_owned(),
            reasoning: None,
            calls: Vec::new(),
            usage: None,
            stop: Stop::End,
        };
        ResponseStream::new(stream::iter([Ok(Event::Done(response))]))
    }

    /// Fails each request with the next of its errors, and answers once they
    /// run out, noting when each was sent.
    struct Failing {
        errors: Mutex<VecDeque<ProviderError>>,
        sent: Mutex<Vec<Instant>>,
    }

    impl Failing {
        fn new(errors: impl IntoIterator<Item = ProviderError>) -> Arc<Self> {
            Arc::new(Self {
                errors: Mutex::new(errors.into_iter().collect()),
                sent: Mutex::new(Vec::new()),
            })
        }

        /// How long it was between each send and the next.
        fn waits(&self) -> Vec<Duration> {
            let sent = self.sent.lock().unwrap();
            sent.windows(2).map(|pair| pair[1] - pair[0]).collect()
        }
    }

    #[async_trait]
    impl Provider for Failing {
        async fn stream(
            &self,
            request: Request,
        ) -> Result<ResponseStream, ProviderError> {
            self.sent.lock().unwrap().push(Instant::now());
            match self.errors.lock().unwrap().pop_front() {
                Some(error) => Err(error),
                None => Ok(hi(request.model)),
            }
        }
    }

    /// The account's credit and the home's key, as the backend tells them
    /// after `delay`, and how often it was asked.
    struct Funds {
        funded: bool,
        provider: api::Provider,
        delay: Duration,
        asked: Mutex<u32>,
    }

    impl Funds {
        fn new(funded: bool) -> Self {
            Self {
                funded,
                provider: provider("key"),
                delay: Duration::ZERO,
                asked: Mutex::new(0),
            }
        }
    }

    #[async_trait]
    impl Funding for Funds {
        async fn probe(&self) -> Probe {
            *self.asked.lock().unwrap() += 1;
            tokio::time::sleep(self.delay).await;
            match self.funded {
                true => Probe::Funded(self.provider.clone()),
                false => Probe::NoCredit,
            }
        }
    }

    /// The provider as `home/start` gives it, with `key`.
    fn provider(key: &str) -> api::Provider {
        api::Provider {
            key: key.to_owned(),
            models: vec![ModelId::from("glm-5-3")],
            default_model: ModelId::from("glm-5-3"),
            sees_images: Vec::new(),
            levels: BTreeMap::new(),
            efforts: BTreeMap::new(),
        }
    }

    /// Connects every key to `inner`.
    fn fixed(inner: Arc<impl Provider + 'static>) -> Connect {
        Arc::new(move |_| inner.clone())
    }

    /// Refuses requests at the key's cap until `refused` of them were,
    /// then answers them, counting each.
    struct Capped {
        refused: u32,
        sent: Mutex<u32>,
    }

    impl Capped {
        fn new(refused: u32) -> Self {
            Self {
                refused,
                sent: Mutex::new(0),
            }
        }

        fn sent(&self) -> u32 {
            *self.sent.lock().unwrap()
        }
    }

    #[async_trait]
    impl Provider for Capped {
        async fn stream(
            &self,
            request: Request,
        ) -> Result<ResponseStream, ProviderError> {
            let mut sent = self.sent.lock().unwrap();
            *sent += 1;
            if *sent <= self.refused {
                let message = "Key is over its limit".to_owned();
                return Err(ProviderError::AtCap(message));
            }
            Ok(hi(request.model))
        }
    }

    /// A tap over `connect`'s clients, whose account is `funding`'s.
    fn capped_tap(connect: Connect, funding: Arc<Funds>) -> Tap {
        test_tap(&provider("key"), Route::Checked, connect, funding)
    }

    fn test_tap(
        provider: &api::Provider,
        route: Route,
        connect: Connect,
        funding: Arc<dyn Funding>,
    ) -> Tap {
        let cache =
            AgentSecret::new(Secret::new([1; 32])).derive_cache_secret();
        let secrets = Arc::new(Secrets::new(Vec::<String>::new()));
        Tap::new(connect, cache, provider, route, secrets, funding, None)
    }

    impl Tap {
        pub(crate) fn for_choice(
            provider: &api::Provider,
        ) -> (Arc<Self>, impl Fn() -> u32 + use<>) {
            Self::with_cap(provider, 0, Arc::new(Funds::new(true)))
        }

        pub(crate) fn with_cap(
            provider: &api::Provider,
            refused: u32,
            funding: Arc<dyn Funding>,
        ) -> (Arc<Self>, impl Fn() -> u32 + use<>) {
            let calls = Arc::new(Capped::new(refused));
            let tap = test_tap(
                provider,
                Route::Checked,
                fixed(calls.clone()),
                funding,
            );
            (Arc::new(tap), move || calls.sent())
        }

        pub(crate) async fn test_turn(
            &self,
            model: &str,
        ) -> Result<ResponseStream, ProviderError> {
            self.stream(request(model, None)).await
        }

        // Bypass ordering to challenge the checks at send and confirmation.
        pub(crate) fn refill(&self, provider: &api::Provider) {
            assert!(!self.rekey(provider));
        }
    }

    fn listing_tap(provider: &api::Provider, route: Route) -> Tap {
        test_tap(
            provider,
            route,
            fixed(Arc::new(Capped::new(0))),
            Arc::new(Funds::new(true)),
        )
    }

    #[test]
    fn a_tee_selection_needs_the_exact_offered_model() {
        use PrivacyLevel::{Tee, Unchecked};
        let mut free = provider("key");
        let offered = free.default_model.clone();
        let other = ModelId::from("GLM-5-3");
        free.levels =
            BTreeMap::from([(offered.clone(), Tee), (other.clone(), Tee)]);
        let tap = listing_tap(&free, Route::Checked);
        assert!(tap.can_select_tee(&offered));
        assert!(!tap.can_select_tee(&other));
        assert!(tap.authorize(&other).is_err());
        assert_eq!(tap.title_model(), Some(&offered));

        free.models.clear();
        let empty = listing_tap(&free, Route::Checked);
        assert!(!empty.can_select_tee(&offered));
        assert!(empty.authorize(&offered).is_err());
        assert_eq!(empty.title_model(), None);

        let direct = listing_tap(&free, Route::DirectMachine);
        assert!(!direct.can_select_tee(&offered));
        assert_eq!(direct.authorize(&offered), Ok(Unchecked));
        assert_eq!(direct.title_model(), Some(&offered));
        assert!(direct.can_prefill(Unchecked));

        for id in ["", "glm-5-3 ", "glm 5"] {
            let id = ModelId::from(id);
            free.models = vec![id.clone()];
            free.levels.insert(id.clone(), Tee);
            assert!(!listing_tap(&free, Route::Checked).can_select_tee(&id));
        }
    }

    #[test]
    fn a_legacy_listing_allows_turns_but_never_a_tee_selection() {
        use PrivacyLevel::Tee;
        let legacy = provider("key");
        let model = &legacy.default_model;
        let mut explicit = legacy.clone();
        explicit.levels.insert(model.clone(), Tee);
        for key in ["key", NEW_KEY] {
            for (start, next) in [(&legacy, &explicit), (&explicit, &legacy)] {
                let tap = listing_tap(start, Route::Checked);
                let listed = !start.levels.is_empty();
                assert_eq!(tap.can_select_tee(model), listed);
                let mut refill = next.clone();
                refill.key = key.to_owned();
                assert_eq!(tap.rekey(&refill), key == NEW_KEY);
                assert!(!tap.can_select_tee(model));
                tap.rekey(&explicit);
                assert!(!tap.can_select_tee(model));
                assert_eq!(tap.authorize(model), Ok(Tee));
                assert_eq!(tap.title_model(), Some(model));
                assert!(tap.can_prefill(Tee));
            }
        }
    }

    #[test]
    fn a_refill_can_only_narrow_tee_selection() {
        use PrivacyLevel::{Tee, Unchecked, Zdr};
        let mut start = provider("key");
        let model = start.default_model.clone();
        let other = ModelId::from("other");
        start.models.push(other.clone());
        start.levels =
            BTreeMap::from([(model.clone(), Tee), (other.clone(), Tee)]);
        start.sees_images.push(model.clone());
        start
            .efforts
            .insert(model.clone(), vec![Effort::from("high")]);

        for key in ["key", NEW_KEY] {
            let mut next = start.clone();
            next.key = key.to_owned();
            next.models.reverse();
            next.default_model = other.clone();
            let tap = listing_tap(&start, Route::Checked);
            assert_eq!(tap.rekey(&next), key == NEW_KEY);
            assert!(tap.can_select_tee(&model));
            assert_eq!(tap.title_model(), Some(&model));

            let check = |changed: &api::Provider, ordinary| {
                let tap = listing_tap(&start, Route::Checked);
                assert!(tap.can_select_tee(&model));
                assert_eq!(tap.rekey(changed), key == NEW_KEY);
                assert!(!tap.can_select_tee(&model));
                assert!(tap.can_select_tee(&other));
                assert_eq!(tap.authorize(&model).ok(), ordinary);
                assert_eq!(tap.sees_images(), start.sees_images);
                assert_eq!(tap.efforts(&model), start.efforts[&model]);

                tap.rekey(&start);
                assert!(!tap.can_select_tee(&model));
                assert_eq!(tap.authorize(&model).ok(), ordinary);

                // Check additions as well as withdrawals.
                let reverse = listing_tap(changed, Route::Checked);
                reverse.rekey(&start);
                assert!(!reverse.can_select_tee(&model));
                assert!(reverse.can_select_tee(&other));
            };

            let mut removed = next.clone();
            removed.models = vec![other.clone()];
            check(&removed, None);
            let mut changed = next.clone();
            changed.levels.remove(&model);
            check(&changed, None);
            for level in [Zdr, Unchecked] {
                changed.levels.insert(model.clone(), level);
                check(&changed, None);
            }
            let mut duplicate = next.clone();
            duplicate.models.push(model.clone());
            check(&duplicate, Some(Tee));

            let mut text_only = next.clone();
            text_only.sees_images.clear();
            check(&text_only, Some(Tee));
            next.efforts.clear();
            check(&next, Some(Tee));
        }
    }

    /// Even helpers that call the tap directly can't ask for a blocked
    /// model, override one in params or trigger a funding probe.
    #[tokio::test]
    async fn a_refused_model_never_reaches_the_provider() {
        use PrivacyLevel::{Tee, Unchecked, Zdr};
        let (glm, kimi) = (ModelId::from("glm-5-3"), ModelId::from("kimi-k3"));
        let provider = api::Provider {
            models: vec![glm.clone(), kimi.clone(), "unlisted-level".into()],
            levels: BTreeMap::from([(glm.clone(), Tee), (kimi.clone(), Zdr)]),
            ..provider("key")
        };
        let inner = Arc::new(Capped::new(0));
        let funds = Arc::new(Funds::new(true));
        let tap = |route| {
            test_tap(&provider, route, fixed(inner.clone()), funds.clone())
        };
        let checked = tap(Route::Checked);
        assert!(checked.can_select_tee(&glm));
        assert!(!checked.can_select_tee(&kimi));
        assert_eq!(checked.authorize(&glm), Ok(Tee));
        assert!(checked.can_prefill(Tee));
        assert!(!checked.can_prefill(Zdr));
        assert!(!checked.can_prefill(Unchecked));
        let direct = tap(Route::DirectMachine);
        assert!(!direct.can_select_tee(&glm));
        assert_eq!(direct.title_model(), Some(&glm));
        assert!(direct.can_prefill(Unchecked));
        assert_eq!(direct.authorize(&glm), Ok(Unchecked));
        assert_eq!(direct.authorize(&kimi), Ok(Unchecked));
        assert!(direct.ask(request("gone", None)).await.is_err());
        let cloud = tap(Route::UncheckedCloud);
        assert!(!cloud.can_select_tee(&glm));
        assert_eq!(cloud.title_model(), None);
        assert!(!cloud.can_prefill(Tee));
        assert!(cloud.ask(request("glm-5-3", None)).await.is_err());
        for (id, model) in [(1, "kimi-k3"), (2, "gone"), (3, "unlisted-level")]
        {
            assert!(checked.stream(request(model, None)).await.is_err());
            assert!(checked.ask(request(model, None)).await.is_err());
            let chat = ChatId::from_array([id; 16]);
            checked.prefill(chat, request(model, None)).await;
        }
        let mut conflicting = request("glm-5-3", None);
        conflicting
            .params
            .insert("model".to_owned(), "kimi-k3".into());
        assert!(checked.stream(conflicting).await.is_err());
        assert_eq!(inner.sent(), 0);
        assert_eq!(*funds.asked.lock().unwrap(), 0);
    }

    /// A refill that removes a model or takes it out of the enclave
    /// allows no second attempt, even if the key hasn't changed.
    #[tokio::test(start_paused = true)]
    async fn a_refill_can_only_narrow_the_list() {
        for key in ["key", NEW_KEY] {
            for removed in [true, false] {
                let mut next = provider(key);
                let glm = next.default_model.clone();
                if removed {
                    next.models.clear();
                } else {
                    next.levels.insert(glm.clone(), PrivacyLevel::Zdr);
                }
                let added = ModelId::from("added");
                next.models.push(added.clone());
                next.levels.insert(added.clone(), PrivacyLevel::Tee);
                let funds = Arc::new(Funds {
                    provider: next,
                    ..Funds::new(true)
                });
                let inner = Arc::new(Capped::new(1));
                let tap = capped_tap(fixed(inner.clone()), funds.clone());
                let result = tap.stream(request("glm-5-3", None)).await;
                assert!(matches!(result, Err(ProviderError::Failed(_))));
                assert_eq!(*funds.asked.lock().unwrap(), 1);
                tap.rekey(&provider(key));
                assert!(tap.authorize(&glm).is_err());
                assert!(tap.authorize(&added).is_err());
                assert_eq!(inner.sent(), 1);
            }
        }
    }

    /// A refill during retry backoff can revoke the model for both
    /// background requests, even with the same key.
    #[tokio::test(start_paused = true)]
    async fn background_retries_respect_a_refill() {
        let down = ProviderError::Transport("down".into());
        let inner = Failing::new([down.clone(), down]);
        let funds = Arc::new(Funds::new(true));
        let tap = capped_tap(fixed(inner.clone()), funds.clone());
        let chat = ChatId::from_array([1; 16]);
        let title = tap.ask(request("glm-5-3", None));
        let prefill = tap.prefill(chat, request("glm-5-3", None));
        tokio::pin!(title, prefill);
        assert!(title.as_mut().now_or_never().is_none());
        assert!(prefill.as_mut().now_or_never().is_none());
        assert_eq!(inner.sent.lock().unwrap().len(), 2);

        let mut next = provider("key");
        next.levels
            .insert(next.default_model.clone(), PrivacyLevel::Zdr);
        tap.rekey(&next);
        assert_eq!(tap.title_model(), None);
        assert!(matches!(title.await, Err(ProviderError::Failed(_))));
        prefill.await;
        assert_eq!(inner.sent.lock().unwrap().len(), 2);
        assert_eq!(*funds.asked.lock().unwrap(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_blocked_probe_resumes_when_the_choice_ends() {
        let funds = Arc::new(Funds::new(true));
        let (tap, sent) = Tap::with_cap(&provider("key"), 1, funds.clone());
        let held = tap.hold_refills().await;
        let turn = tap.test_turn("glm-5-3");
        tokio::pin!(turn);
        assert!(turn.as_mut().now_or_never().is_none());
        assert_eq!(sent(), 1);
        assert_eq!(*funds.asked.lock().unwrap(), 0);
        drop(held);
        tokio::time::timeout(Tap::CAP_WAIT, turn)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(sent(), 2);
        assert_eq!(*funds.asked.lock().unwrap(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_waiting_probe_still_observes_the_cap_deadline() {
        let funds = Arc::new(Funds::new(true));
        let (tap, sent) =
            Tap::with_cap(&provider("key"), u32::MAX, funds.clone());
        let held = tap.hold_refills().await;
        let turn = tap.test_turn("glm-5-3");
        tokio::pin!(turn);
        let started = Instant::now();
        assert!(turn.as_mut().now_or_never().is_none());
        assert_eq!(sent(), 1);
        let result = tokio::time::timeout(Tap::CAP_WAIT * 2, turn).await;
        let error = result.unwrap().err().unwrap();
        assert!(matches!(error, ProviderError::AtCap(_)));
        let words = "The provider refused the key at its cap";
        assert_eq!(error.to_string(), words);
        assert!(started.elapsed() >= Tap::CAP_WAIT);
        assert!(sent() > 1);
        assert_eq!(*funds.asked.lock().unwrap(), 0);
        assert!(tap.take_usage().is_empty());
        drop(held);
        assert!(tap.hold_refills().now_or_never().is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn a_probe_counts_only_for_the_key_that_was_refused() {
        for key in ["key", NEW_KEY] {
            let funds = Arc::new(Funds {
                provider: provider(key),
                delay: Tap::PROBE_TIMEOUT / 2,
                ..Funds::new(true)
            });
            let (tap, sent) =
                Tap::with_cap(&provider("key"), u32::MAX, funds.clone());
            let turn = tap.test_turn("glm-5-3");
            tokio::pin!(turn);
            assert!(turn.as_mut().now_or_never().is_none());
            assert_eq!(*funds.asked.lock().unwrap(), 1);

            // Queue the choice behind the first probe and block all later
            // probes, including the immediate retry with a replacement key.
            let _held = tokio::select! {
                held = tap.hold_refills() => held,
                _ = &mut turn => panic!("Turn ended during the first probe"),
            };
            let result = tokio::time::timeout(Tap::CAP_WAIT * 2, turn).await;
            let error = result.unwrap().err().unwrap();
            assert!(tap.key() == key);
            assert!(sent() > 1);
            assert_eq!(*funds.asked.lock().unwrap(), 1);
            if key == NEW_KEY {
                assert!(matches!(error, ProviderError::AtCap(_)));
            } else {
                assert_eq!(error, ProviderError::NoCredit);
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_balance_still_counts_as_a_probe() {
        struct Unknown;

        #[async_trait]
        impl Funding for Unknown {
            async fn probe(&self) -> Probe {
                Probe::Unknown
            }
        }

        let (tap, sent) =
            Tap::with_cap(&provider("key"), u32::MAX, Arc::new(Unknown));
        let started = Instant::now();
        let error = tap.test_turn("glm-5-3").await.err();
        assert_eq!(error, Some(ProviderError::NoCredit));
        assert!(started.elapsed() >= Tap::CAP_WAIT);
        assert!(sent() > 1);
    }

    /// A key at its cap is sent again until a refill lifts it, while its
    /// account has credit.
    #[tokio::test]
    async fn a_key_at_its_cap_waits_for_a_refill() {
        let (inner, funds) =
            (Arc::new(Capped::new(3)), Arc::new(Funds::new(true)));
        let tap = capped_tap(fixed(inner.clone()), funds.clone());
        let response = tap.stream(request("glm-5-3", None)).await.unwrap();
        assert_eq!(response.response().await.unwrap().text, "Hi");
        assert_eq!((inner.sent(), *funds.asked.lock().unwrap()), (4, 3));
    }

    /// One whose account has no credit left fails at once, as such.
    #[tokio::test]
    async fn a_key_at_its_cap_without_credit_fails_at_once() {
        let (inner, funds) =
            (Arc::new(Capped::new(3)), Arc::new(Funds::new(false)));
        let tap = capped_tap(fixed(inner.clone()), funds);
        let err = tap.stream(request("glm-5-3", None)).await.err();
        assert_eq!(err, Some(ProviderError::NoCredit));
        assert_eq!(inner.sent(), 1);
    }

    /// One never refilled fails as without credit after [`Tap::CAP_WAIT`],
    /// however slowly the backend answers.
    #[tokio::test]
    async fn a_key_at_its_cap_is_waited_on_a_while() {
        let inner = Arc::new(Capped::new(u32::MAX));
        let delay = Duration::from_secs(1);
        let funds = Funds {
            delay,
            ..Funds::new(true)
        };
        let tap = capped_tap(fixed(inner.clone()), Arc::new(funds));
        let started = Instant::now();
        let err = tap.stream(request("glm-5-3", None)).await.err();
        assert_eq!(err, Some(ProviderError::NoCredit));
        let waited = started.elapsed();
        assert!(waited >= Tap::CAP_WAIT, "{waited:?}");
        assert!(waited < delay, "{waited:?}");
        assert!(inner.sent() > 1);
    }

    /// A tap over the agent's provider, against `endpoint`.
    fn tinfoil_tap(endpoint: &ScriptedEndpoint, funding: Arc<Funds>) -> Tap {
        let url = endpoint.url().to_owned();
        capped_tap(
            Arc::new(move |_| Arc::new(OpenAi::new(&url, None))),
            funding,
        )
    }

    /// Tinfoil's refusal of a key at its cap, a 429, is waited out as a
    /// cap: a refill in time lets the turn go on, and without one it fails
    /// as without credit, in words for the user.
    #[tokio::test]
    async fn tinfoils_cap_is_waited_out() {
        let replies = [Reply::at_cap(), Reply::at_cap(), Reply::text("Hi")];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let funds = Arc::new(Funds::new(true));
        let tap = tinfoil_tap(&endpoint, funds.clone());
        let response = tap.stream(request("glm-5-3", None)).await.unwrap();
        assert_eq!(response.response().await.unwrap().text, "Hi");
        assert_eq!(*funds.asked.lock().unwrap(), 2);

        let replies = iter::repeat_n(Reply::at_cap(), 1_000);
        let endpoint = ScriptedEndpoint::start(replies).await;
        let funds = Arc::new(Funds::new(true));
        let tap = tinfoil_tap(&endpoint, funds);
        let started = Instant::now();
        let err = tap.stream(request("glm-5-3", None)).await.err().unwrap();
        assert!(started.elapsed() >= Tap::CAP_WAIT);
        assert_eq!(err, ProviderError::NoCredit);
        let words = HarnessError::NoCredit.to_string();
        assert!(words.starts_with("The account is out of credit."));
    }

    /// A rate limit's 429 is retried as before, and asks nothing of the
    /// account.
    #[tokio::test]
    async fn a_rate_limit_is_no_cap() {
        let replies = [Reply::rate_limited(), Reply::text("Hi")];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let funds = Arc::new(Funds::new(true));
        let tap = tinfoil_tap(&endpoint, funds.clone());
        let response = tap.stream(request("glm-5-3", None)).await.unwrap();
        assert_eq!(response.response().await.unwrap().text, "Hi");
        assert_eq!(*funds.asked.lock().unwrap(), 0);
    }

    /// A request that couldn't connect, or whose connection broke, is tried
    /// [`Tap::TRIES`] times in all, and one that timed out only once.
    #[tokio::test]
    async fn a_timeout_isnt_tried_again() {
        let tries = async |error: ProviderError| {
            let inner = Failing::new(iter::repeat_n(error.clone(), Tap::TRIES));
            let funds = Arc::new(Funds::new(true));
            let tap = capped_tap(fixed(inner.clone()), funds);
            let failed = tap.stream(request("glm-5-3", None)).await.err();
            assert_eq!(failed, Some(error));
            inner.sent.lock().unwrap().len()
        };
        let detail = || "Connection refused".to_owned();
        let unreachable = ProviderError::Unreachable(detail());
        assert_eq!(tries(unreachable).await, Tap::TRIES);
        assert_eq!(tries(ProviderError::Transport(detail())).await, Tap::TRIES);
        let timeout = ProviderError::FirstTimeout(Duration::from_secs(300));
        assert_eq!(tries(timeout).await, 1);
    }

    /// A request refused in a way that may pass is sent [`Tap::TRIES`]
    /// times at most, waiting twice as long before each retry as before the
    /// last, or as long as its refusal asks, up to [`Tap::MAX_ASKED_WAIT`].
    /// One that asks longer fails at once. Each fails in its refusal's
    /// words.
    #[tokio::test(start_paused = true)]
    async fn a_refused_request_is_tried_a_while() {
        let busy = |retry_after| ProviderError::Status {
            status: 503,
            message: "Busy".to_owned(),
            retry_after,
        };
        // The waits between its tries, and the request's error.
        let send = async |errors: Vec<ProviderError>| {
            let inner = Failing::new(errors);
            let funds = Arc::new(Funds::new(true));
            let tap = capped_tap(fixed(inner.clone()), funds);
            let sent = tap.stream(request("glm-5-3", None)).await;
            (inner.waits(), sent.err())
        };
        let step = Tap::RETRY_WAIT;
        let steps = vec![step, step * 2, step * 4, step * 8];

        // It succeeds on the fifth try, and fails after the fifth.
        assert_eq!(send(vec![busy(None); 4]).await, (steps.clone(), None));
        let (waits, failed) = send(vec![busy(None); 5]).await;
        assert_eq!(waits, steps);
        let words = "The model's provider failed (503). Try again, or pick \
                     another model.";
        assert_eq!(failed.unwrap().to_string(), words);

        // A refusal's `Retry-After` replaces its step's wait.
        let secs = Duration::from_secs;
        let max = Tap::MAX_ASKED_WAIT;
        let asked = vec![busy(Some(secs(3))), busy(None), busy(Some(max))];
        assert_eq!(send(asked).await, (vec![secs(3), step * 2, max], None));

        // One that asks longer fails at once.
        let long = busy(Some(max + secs(1)));
        assert_eq!(send(vec![long.clone()]).await, (Vec::new(), Some(long)));
    }

    /// An answer that broke once begun isn't sent again.
    #[tokio::test]
    async fn an_answer_begun_isnt_tried_again() {
        let replies = [Reply::cut("Hi"), Reply::text("Hi")];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let tap = tinfoil_tap(&endpoint, Arc::new(Funds::new(true)));
        let stream = tap.stream(request("glm-5-3", None)).await.unwrap();
        assert!(stream.response().await.is_err());
        assert_eq!(endpoint.replies_left(), 1);
    }

    const NEW_KEY: &str = "tk_new_0123456789abcdef";

    /// A probe's new key, as the backend mints for a key lexerouter lost,
    /// replaces the one at its cap, and is kept from what the home sends. The
    /// models' efforts stay as the start gave them.
    #[tokio::test]
    async fn a_probes_new_key_replaces_the_old() {
        let old = Arc::new(Capped::new(u32::MAX));
        let new = Arc::new(Capped::new(0));
        let connect: Connect = {
            let (old, new) = (old.clone(), new.clone());
            Arc::new(move |provider: &api::Provider| {
                match provider.key.as_str() {
                    NEW_KEY => new.clone(),
                    _ => old.clone(),
                }
            })
        };
        let funds = Funds {
            provider: provider(NEW_KEY),
            ..Funds::new(true)
        };
        let cache =
            AgentSecret::new(Secret::new([1; 32])).derive_cache_secret();
        let secrets = Arc::new(Secrets::new(Vec::<String>::new()));
        let funding = Arc::new(funds);
        let glm = ModelId::from("glm-5-3");
        let efforts = ["high", "max"].map(Effort::from);
        let old_provider = api::Provider {
            efforts: BTreeMap::from([(glm.clone(), efforts.to_vec())]),
            ..provider("tk_old_0123456789abcdef")
        };
        let tap = Tap::new(
            connect,
            cache,
            &old_provider,
            Route::Checked,
            secrets.clone(),
            funding,
            None,
        );

        let response = tap.stream(request("glm-5-3", None)).await.unwrap();
        assert_eq!(response.response().await.unwrap().text, "Hi");
        assert_eq!((old.sent(), new.sent()), (1, 1));
        let sent = format!("key {NEW_KEY}");
        assert_eq!(secrets.scrub(&sent), "key [secret]");
        assert_eq!(tap.efforts(&glm), efforts);
        assert!(tap.efforts(&ModelId::from("kimi-k3")).is_empty());
    }

    /// Dropping a turn stops the wait. Titles and prefills never probe.
    #[tokio::test]
    async fn a_wait_at_a_cap_stops_with_its_request() {
        let (inner, funds) =
            (Arc::new(Capped::new(u32::MAX)), Arc::new(Funds::new(true)));
        let tap = capped_tap(fixed(inner.clone()), funds.clone());
        let wait = Tap::CAP_RETRY * 2;
        let stream = tap.stream(request("glm-5-3", None));
        assert!(tokio::time::timeout(wait, stream).await.is_err());
        let sent = inner.sent();
        tokio::time::sleep(Tap::CAP_RETRY * 4).await;
        assert_eq!(inner.sent(), sent);

        let asked = *funds.asked.lock().unwrap();
        let title = tap.ask(request("glm-5-3", None)).await;
        assert!(matches!(title, Err(ProviderError::AtCap(_))));
        let chat = ChatId::from_array([1; 16]);
        tap.prefill(chat, request("glm-5-3", None)).await;
        assert_eq!(inner.sent(), sent + 2);
        assert_eq!(*funds.asked.lock().unwrap(), asked);
    }

    /// Answers each request, or fails it with its error, once the next of
    /// its delays is over.
    struct Delayed(Mutex<VecDeque<(Duration, Option<ProviderError>)>>);

    #[async_trait]
    impl Provider for Delayed {
        async fn stream(
            &self,
            request: Request,
        ) -> Result<ResponseStream, ProviderError> {
            let (delay, error) = self.0.lock().unwrap().pop_front().unwrap();
            tokio::time::sleep(delay).await;
            match error {
                Some(error) => Err(error),
                None => Ok(hi(request.model)),
            }
        }
    }

    /// A request that waits over 20 seconds for its answer to begin is
    /// reported, however its wait ended, at most once a minute; the next
    /// report counts those dropped in between.
    #[tokio::test(start_paused = true)]
    async fn slow_requests_are_reported_a_minute_apart() {
        let secs = Duration::from_secs;
        let refused = ProviderError::Status {
            status: 400,
            message: "Bad request".to_owned(),
            retry_after: None,
        };
        let timeout = ProviderError::FirstTimeout(secs(300));
        let delays = [
            (secs(1), None),
            (secs(21), None),
            (secs(1), Some(refused.clone())),
            (secs(600), None),
            (secs(21), None),
            (secs(300), Some(timeout.clone())),
            (secs(600), None),
        ];
        let inner = Arc::new(Delayed(Mutex::new(delays.into())));
        let reports = Arc::new(Mutex::new(Vec::new()));
        let send: SendSlow = {
            let reports = reports.clone();
            Arc::new(move |slow| {
                reports.lock().unwrap().push(slow);
                Box::pin(async {})
            })
        };
        let home = HomeId::from_array([1; 16]);
        let slow_reports = SlowReports::new(home, SlowRequest::SLOW_MS, send);
        let tap = Tap::new(
            fixed(inner),
            AgentSecret::new(Secret::new([1; 32])).derive_cache_secret(),
            &provider("key"),
            Route::Checked,
            Arc::new(Secrets::new(Vec::<String>::new())),
            Arc::new(Funds::new(true)),
            Some(slow_reports),
        );
        let ask = async || match tap.stream(request("glm-5-3", None)).await {
            Ok(stream) => stream.response().await.err(),
            Err(error) => Some(error),
        };
        let stop_after = async |wait: Duration| {
            tokio::time::timeout(wait, ask()).await.unwrap_err();
        };
        let reported = || reports.lock().unwrap().clone();

        // Fast, then slow: only the slow one is reported.
        assert_eq!(ask().await, None);
        assert_eq!(ask().await, None);
        let slow = SlowRequest {
            home,
            model: ModelId::from("glm-5-3"),
            attempt: 1,
            headers_ms: Some(21_000),
            first_byte_ms: None,
            waited_ms: 21_000,
            end: RequestEnd::Began,
            dropped: 0,
        };
        assert_eq!(reported(), slice::from_ref(&slow));

        // Neither a fast refusal nor a stop seconds in is slow.
        assert_eq!(ask().await, Some(refused));
        stop_after(secs(5)).await;
        assert_eq!(reported().len(), 1);

        // Another within the minute is dropped, and the next counts it.
        assert_eq!(ask().await, None);
        assert_eq!(reported().len(), 1);
        assert_eq!(ask().await, Some(timeout));
        let timed_out = SlowRequest {
            headers_ms: None,
            waited_ms: 300_000,
            end: RequestEnd::Timeout,
            dropped: 1,
            ..slow.clone()
        };
        assert_eq!(reported()[1], timed_out);

        // A stop after a slow wait says how long it waited.
        tokio::time::sleep(SlowReports::EVERY).await;
        stop_after(secs(25)).await;
        let stopped = SlowRequest {
            headers_ms: None,
            waited_ms: 25_000,
            end: RequestEnd::Stopped,
            ..slow
        };
        assert_eq!(reported()[2], stopped);
    }

    /// A secret of the home's, which every request names.
    const SECRET: &str =
        "abababababababababababababababababababababababababababababababab";

    fn request(model: &str, root: Option<NodeId>) -> Request {
        Request {
            model: ModelId::from(model),
            messages: vec![Message::User {
                text: format!("A is {SECRET}"),
                images: Vec::new(),
            }],
            tools: Vec::new(),
            max_tokens: None,
            cache_key: root.map(|root| root.to_string()),
            cache_secret: None,
            params: Default::default(),
        }
    }

    #[tokio::test]
    async fn the_tap_names_retries_counts_and_prefills() {
        let flaky = Arc::new(Flaky::default());
        let provider = api::Provider {
            key: "key".to_owned(),
            models: vec![ModelId::from("glm-5-3"), ModelId::from("kimi-k3")],
            default_model: ModelId::from("glm-5-3"),
            sees_images: Vec::new(),
            levels: BTreeMap::new(),
            efforts: BTreeMap::new(),
        };
        let secret = AgentSecret::new(Secret::new([1; 32]));
        let cache = secret.derive_cache_secret();
        let secrets = Arc::new(Secrets::new([SECRET.to_owned()]));
        let funding = Arc::new(Funds::new(true));
        let connect = fixed(flaky.clone());
        let tap = Tap::new(
            connect,
            cache,
            &provider,
            Route::Checked,
            secrets,
            funding,
            None,
        );
        let a = NodeId::from_array([1; 16]);
        let b = NodeId::from_array([2; 16]);

        for request in
            [request("kimi-k3", Some(a)), request("glm-5-3", Some(b))]
        {
            tap.stream(request).await.unwrap().response().await.unwrap();
        }
        let chat = ChatId::from_array([1; 16]);
        tap.prefill(chat, request("kimi-k3", Some(a))).await;
        tap.prefill(chat, request("kimi-k3", Some(a))).await;

        // Each was tried twice, and the prefill was sent once.
        let sent = flaky.0.lock().unwrap().clone();
        let models = sent.iter().map(|r| r.model.0.as_str());
        let models = models.collect::<Vec<_>>();
        let expected = ["kimi-k3", "kimi-k3", "glm-5-3", "glm-5-3"];
        assert_eq!(models[..4], expected);
        assert_eq!(models[4..], ["kimi-k3", "kimi-k3"]);
        assert_eq!(sent[5].max_tokens, Some(1));

        // A chat's key, the same for its forks, another for other chats.
        let keys = sent.iter().map(|r| r.cache_key.clone().unwrap());
        let keys = keys.collect::<Vec<_>>();
        assert_eq!(keys[0].len(), 32);
        assert_eq!(keys[0], keys[4]);
        assert_ne!(keys[0], keys[2]);
        assert_ne!(keys[0], a.to_string());

        // Each named the account's cache namespace, which is neither its
        // cache secret nor any chat's key.
        let namespace = tap.cache_namespace();
        assert!(
            sent.iter()
                .all(|r| r.cache_secret == Some(namespace.clone()))
        );
        assert_eq!(namespace.0.len(), 64);
        let cache = secret.derive_cache_secret();
        assert_ne!(namespace.0, hex::encode(cache.expose_secret()));
        assert!(!keys.contains(&namespace.0[..32].to_owned()));

        // None carried the secret.
        let scrubbed = [Message::User {
            text: "A is [secret]".to_owned(),
            images: Vec::new(),
        }];
        assert!(sent.iter().all(|r| r.messages == scrubbed));

        let usage = tap.take_usage();
        assert_eq!(usage[&ModelId::from("kimi-k3")].input_tokens, 20);
        assert_eq!(usage[&ModelId::from("glm-5-3")].output_tokens, 2);
        assert!(tap.take_usage().is_empty());
        tap.restore_usage(usage.clone());
        assert_eq!(tap.take_usage(), usage);
    }

    /// The namespace is the account's: its cloud and machine homes, which
    /// each build their tap from the cache secret the account's `A`
    /// derives, agree, and other accounts differ.
    #[test]
    fn an_accounts_homes_share_its_cache_namespace() {
        let provider = api::Provider {
            key: "key".to_owned(),
            models: vec![ModelId::from("glm-5-3")],
            default_model: ModelId::from("glm-5-3"),
            sees_images: Vec::new(),
            levels: BTreeMap::new(),
            efforts: BTreeMap::new(),
        };
        let namespace = |agent: [u8; 32]| {
            let cache =
                AgentSecret::new(Secret::new(agent)).derive_cache_secret();
            let secrets = Arc::new(Secrets::new(Vec::<String>::new()));
            let connect = fixed(Arc::new(Flaky::default()));
            let funding = Arc::new(Funds::new(true));
            Tap::new(
                connect,
                cache,
                &provider,
                Route::Checked,
                secrets,
                funding,
                None,
            )
            .cache_namespace()
        };
        assert_eq!(namespace([1; 32]), namespace([1; 32]));
        assert_ne!(namespace([1; 32]), namespace([2; 32]));
    }

    // --- The outside route --- //

    /// Fails each try with what the next of its steps gives, and answers
    /// once they run out, keeping what it was sent.
    struct Outsider {
        steps: Mutex<VecDeque<Step>>,
        sent: Mutex<Vec<Request>>,
    }

    type Step = Box<dyn FnOnce() -> ProviderError + Send>;

    #[async_trait]
    impl Provider for Outsider {
        async fn stream(
            &self,
            request: Request,
        ) -> Result<ResponseStream, ProviderError> {
            let model = request.model.clone();
            self.sent.lock().unwrap().push(request);
            let step = self.steps.lock().unwrap().pop_front();
            step.map_or_else(|| Ok(hi(model)), |step| Err(step()))
        }
    }

    /// Sends `turn` as [`send_turn_outside`] does, with a message alone.
    async fn send_outside(
        world: &World,
        steps: Vec<Step>,
    ) -> (Option<ProviderError>, usize, usize) {
        let turn = request(OutsideModel::ALL[0].id, None);
        send_turn_outside(world, turn, steps).await
    }

    /// Sends `turn`, on an outside model, from a home whose checks pass, and
    /// whose provider meets its tries with `steps`. Returns how it failed, if
    /// it did, how often it was sent, and how often a key was asked for.
    async fn send_turn_outside(
        world: &World,
        turn: Request,
        steps: Vec<Step>,
    ) -> (Option<ProviderError>, usize, usize) {
        let outsider = Arc::new(Outsider {
            steps: Mutex::new(steps.into()),
            sent: Mutex::default(),
        });
        let agent = world.account.agent_secret().derive_agent_key_pair();
        let client = outsider.clone();
        let outside = Outside::new(
            world.lock.clone(),
            Arc::new(Backend::new(&world.fake.url, agent)),
            Arc::new(move |_, _: &str| client.clone()),
            World::home(),
            Arc::new(Secrets::new([])),
        );
        let provider = provider("key");
        let first = Arc::new(Capped::new(0));
        let funding = Arc::new(Funds::new(true));
        let tap = capped_tap(fixed(first.clone()), funding)
            .with_privacy(Some(world.log.clone()))
            .with_outside(Some(OutsideWay::Open(Arc::new(outside))), &provider);

        let sent = within(tap.stream(turn)).await;
        assert_eq!(first.sent(), 0);
        let asks = world.fake.outside_calls();
        let asks = asks.iter().filter(|call| **call != OutsideCall::GiveBack);
        let sends = outsider.sent.lock().unwrap().len();
        (sent.err(), sends, asks.count())
    }

    fn status(status: u16, message: &str) -> ProviderError {
        ProviderError::Status {
            status,
            message: message.to_owned(),
            retry_after: None,
        }
    }

    #[tokio::test]
    async fn a_relock_between_two_tries_stops_the_second() {
        let mut world = World::open().await;
        let (_, relock, _) = world.device.relock();
        let log = world.log.clone();
        let relocks: Step = Box::new(move || {
            log.relock(relock);
            status(503, "Busy")
        });
        let sent = send_outside(&world, vec![relocks]).await;
        let locked = privacy::provider_failure(privacy::TEE_ONLY);
        assert_eq!(sent, (Some(locked), 1, 1));
    }

    /// A try that held shared memory isn't sent again once the account
    /// withdraws it, as one without any is.
    #[tokio::test]
    async fn shared_memory_withdrawn_between_two_tries_stops_the_second() {
        for (system, failed, sends) in [
            (
                "Help.\n\n<memory>\nLikes tea\n</memory>",
                Some(privacy::provider_failure(privacy::MEMORY_OFF)),
                1,
            ),
            ("Help.", None, 2),
        ] {
            let mut world = World::open().await;
            let after = world.log.read(|account| account.privacy().revision);
            let mut shares = |on| {
                let change = PrivacyChange::NonTeeMemory(on);
                let edit = Privacy::V1 { after, change };
                world.device.seal(Body::Privacy(edit)).1
            };
            let [shared, withdrawn] = [true, false].map(&mut shares);
            let log = world.log.clone();
            let apply = move |sealed: &SealedRecord| {
                log.apply_live(log.read(Model::seq) + 1, sealed);
                log.read(Model::non_tee_memory_allowed)
            };
            assert!(apply(&shared));

            let withdraws: Step = Box::new(move || {
                assert!(!apply(&withdrawn));
                status(503, "Busy")
            });
            let mut turn = request(OutsideModel::ALL[0].id, None);
            let text = system.to_owned();
            turn.messages.insert(0, Message::System { text });
            let sent = send_turn_outside(&world, turn, vec![withdraws]).await;
            assert_eq!(sent, (failed, sends, 1));
        }
    }

    /// Nothing that only the first route may take goes to an outside model
    /// there, even if the server lists it for that route too.
    #[tokio::test]
    async fn the_first_route_refuses_an_outside_model_at_every_level() {
        use PrivacyLevel::{Tee, Unchecked, Zdr};

        let world = World::open().await;
        let revision = world.log.read(|account| account.privacy().revision);
        let id = ModelId::from(OutsideModel::ALL[0].id);
        for route in [Route::Checked, Route::DirectMachine] {
            for level in [Tee, Zdr, Unchecked] {
                let mut listing = provider("key");
                listing.models.push(id.clone());
                listing.levels.insert(id.clone(), level);
                let first = Arc::new(Capped::new(0));
                let funding = Arc::new(Funds::new(true));
                let connect = fixed(first.clone());
                // The set of outside models comes from another listing, as
                // one that runs the model in TEEs would leave it out.
                let tap = test_tap(&listing, route, connect, funding)
                    .with_privacy(Some(world.log.clone()))
                    .with_outside(
                        Some(OutsideWay::NoComputer),
                        &provider("key"),
                    );
                let tap = Arc::new(tap);
                assert!(tap.is_outside(&id));

                let cache = IncognitoCache {
                    key: [1; 16],
                    namespace: [2; 32],
                };
                let confirmed = IncognitoPrivacy {
                    level: route.level().max(level),
                    revision: IncognitoPrivacy::revision(revision),
                    confirmed: true,
                };
                let incognito =
                    tap.incognito(world.log.clone(), cache, confirmed);
                let turn = || request(&id.0, None);
                let unavailable =
                    privacy::provider_failure("That model isn't available");
                for refused in [
                    tap.ask(turn()).await.err(),
                    incognito.ask(turn()).await.err(),
                    incognito.stream(turn()).await.err(),
                ] {
                    assert_eq!(refused.as_ref(), Some(&unavailable));
                }
                assert_eq!(first.sent(), 0);
            }
        }
    }

    #[tokio::test]
    async fn a_busy_outside_provider_is_tried_again() {
        let world = World::open().await;
        let busy: Step = Box::new(|| status(503, "Busy"));
        assert_eq!(send_outside(&world, vec![busy]).await, (None, 2, 1));
    }

    /// A key at its cap, or that the provider no longer knows, is asked for
    /// again once.
    #[tokio::test]
    async fn a_refused_outside_key_is_replaced_once() {
        let at_cap: fn() -> ProviderError = || {
            let message = "Insufficient credits for this request's upfront \
                           reservation";
            ProviderError::AtCap(message.to_owned())
        };
        let unknown: fn() -> ProviderError = || status(401, "Unknown key");
        let no_key = ProviderError::from(Refused::NoKey);
        for (errors, failed) in [
            (vec![at_cap], None),
            (vec![unknown], None),
            (vec![at_cap, at_cap], Some(no_key.clone())),
            (vec![unknown, at_cap], Some(no_key)),
        ] {
            let world = World::open().await;
            let steps = errors.into_iter().map(|error| Box::new(error) as Step);
            let sent = send_outside(&world, steps.collect()).await;
            assert_eq!(sent, (failed, 2, 2));
        }
    }

    /// A request that no host may take is never sent with less asked of the
    /// hosts.
    #[tokio::test]
    async fn a_request_that_no_host_may_take_fails_at_once() {
        let world = World::open().await;
        let no_host: Step = Box::new(|| {
            let message = "No route candidates match the requested provider \
                           filters";
            status(400, message)
        });
        let sent = send_outside(&world, vec![no_host]).await;
        assert_eq!(sent, (Some(Refused::NoHost.into()), 1, 1));
    }

    /// The server can't send a chat outside that is meant for an enclave.
    #[test]
    fn a_model_that_also_runs_in_tees_takes_the_first_route() {
        let [both, outside] =
            OutsideModel::ALL.map(|model| ModelId::from(model.id));
        let mut listing = provider("key");
        let tap = |listing: &api::Provider| {
            listing_tap(listing, Route::Checked)
                .with_outside(Some(OutsideWay::NoComputer), listing)
        };
        let before = tap(&listing);
        assert!(before.is_outside(&both) && before.is_outside(&outside));

        listing.models.push(both.clone());
        for levels in [&[][..], &[(both.clone(), PrivacyLevel::Tee)]] {
            listing.levels = levels.iter().cloned().collect();
            let tap = tap(&listing);
            assert!(!tap.is_outside(&both) && tap.is_outside(&outside));
            assert_eq!(tap.authorize(&both), Ok(PrivacyLevel::Tee));
        }

        // A later listing ends the outside route for it too.
        before.refill(&listing);
        assert!(!before.is_outside(&both) && before.is_outside(&outside));
    }
}
