//! The inference tap: every model request goes through it. It picks a model
//! the provider serves, names the provider's prompt cache for the chat,
//! takes out what the home holds in confidence, retries what may be
//! retried, waits for a refill of a key at its cap, counts the tokens each
//! model used for `home/usage`, and sends prefills.

use std::{
    collections::BTreeMap,
    str::FromStr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use futures_util::stream;
use lexe_bot_agent::provider::{
    self, Event, Provider, ProviderError, Request, ResponseStream,
};
use lexe_bot_core::{
    api,
    ids::{ChatId, ModelId, NodeId},
    keys::CacheSecret,
    log::Usage,
};
use lexe_byte_array::ByteArray;
use lexe_hex::hex;
use lexe_sha256::sha256;
use secrecy::ExposeSecret;

use crate::secrets::Secrets;

/// Makes a client of the provider from what `home/start` gives for it.
pub type Connect =
    Arc<dyn Fn(&api::Provider) -> Arc<dyn Provider> + Send + Sync>;

/// Wraps the provider. See the module docs.
pub struct Tap {
    connect: Connect,
    /// The provider's client, which a probe's new key replaces.
    client: Mutex<Client>,
    /// Names the provider's prompt caches, for the account alone.
    cache: CacheSecret,
    models: Vec<ModelId>,
    default_model: ModelId,
    /// Each model's tokens since the last report.
    usage: Arc<Mutex<BTreeMap<ModelId, Usage>>>,
    /// When each chat was last prefilled.
    prefilled: Mutex<BTreeMap<ChatId, Instant>>,
    /// Taken out of every request.
    secrets: Arc<Secrets>,
    /// Whether the account may yet lift the key's cap.
    funding: Arc<dyn Funding>,
}

/// The provider's client, and the key it calls with.
struct Client {
    key: String,
    inner: Arc<dyn Provider>,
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

impl Tap {
    /// How long a prefill keeps the cache warm enough not to send another.
    const PREFILL_INTERVAL: Duration = Duration::from_secs(60);
    /// How often a request that failed in a way that may pass is sent.
    const TRIES: u32 = 3;
    /// How long before the first retry; each waits twice as long.
    const RETRY_AFTER: Duration = if cfg!(test) {
        Duration::from_millis(10)
    } else {
        Duration::from_millis(500)
    };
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
    /// How long the backend has to answer each probe.
    const PROBE_TIMEOUT: Duration = if cfg!(test) {
        Duration::from_millis(50)
    } else {
        Duration::from_secs(5)
    };

    /// A tap of the client `connect` makes for `provider`.
    pub fn new(
        connect: Connect,
        cache: CacheSecret,
        provider: &api::Provider,
        secrets: Arc<Secrets>,
        funding: Arc<dyn Funding>,
    ) -> Self {
        let client = Client {
            key: provider.key.clone(),
            inner: connect(provider),
        };
        Self {
            connect,
            client: Mutex::new(client),
            cache,
            models: provider.models.clone(),
            default_model: provider.default_model.clone(),
            usage: Arc::new(Mutex::new(BTreeMap::new())),
            prefilled: Mutex::new(BTreeMap::new()),
            secrets,
            funding,
        }
    }

    /// `wanted` if the provider serves it, else the provider's default.
    pub fn model(&self, wanted: Option<&ModelId>) -> ModelId {
        wanted
            .filter(|model| self.models.contains(model))
            .unwrap_or(&self.default_model)
            .clone()
    }

    /// The models the provider serves, which a chat may choose.
    pub fn models(&self) -> &[ModelId] {
        &self.models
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

    /// Prefills the provider's cache with `request`, the chat's next, unless
    /// the chat was prefilled lately.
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
        let response = match self.send(request, false).await {
            Ok(stream) => stream.response().await,
            Err(error) => Err(error),
        };
        if let Err(error) = response {
            tracing::debug!("Prefill failed: {error:?}");
        }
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
        let total = counts.entry(model).or_insert(Usage {
            input_tokens: 0,
            output_tokens: 0,
            cached_tokens: 0,
        });
        total.input_tokens += usage.input_tokens;
        total.output_tokens += usage.output_tokens;
        total.cached_tokens += usage.cached_tokens;
    }

    /// Calls the provider with `provider`'s key from now on, as a start
    /// would, and returns whether it is new.
    fn rekey(&self, provider: &api::Provider) -> bool {
        let mut client = self.client.lock().unwrap();
        if client.key == provider.key {
            return false;
        }
        self.secrets.add(&provider.key);
        *client = Client {
            key: provider.key.clone(),
            inner: (self.connect)(provider),
        };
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
        let stream = self.send(request, true).await;
        stream.inspect_err(|e| tracing::warn!("A model request failed: {e:?}"))
    }
}

impl Tap {
    /// Sends `request` until it starts streaming, or fails for good, and
    /// counts its usage. If `wait_at_cap`, a request refused at the key's
    /// cap probes the backend: it fails as [`ProviderError::NoCredit`] once
    /// the account has no credit left, is sent again at once with a new
    /// key, and else every [`Self::CAP_RETRY`], for [`Self::CAP_WAIT`],
    /// after which it fails as [`ProviderError::NoCredit`] too.
    async fn send(
        &self,
        request: Request,
        wait_at_cap: bool,
    ) -> Result<ResponseStream, ProviderError> {
        let model = self.model(Some(&request.model));
        let cache_key = self.cache_key(request.cache_key.as_deref());
        let mut request = Request {
            model: model.clone(),
            cache_key: Some(cache_key),
            cache_secret: Some(self.cache_namespace()),
            ..request
        };
        self.secrets.scrub_request(&mut request);

        let mut wait = Self::RETRY_AFTER;
        let mut tries = 1;
        let mut cap_deadline = None;
        let inner = loop {
            let inner = self.client.lock().unwrap().inner.clone();
            match inner.stream(request.clone()).await {
                Ok(inner) => break inner,
                Err(ProviderError::AtCap(message)) if wait_at_cap => {
                    let deadline = *cap_deadline
                        .get_or_insert_with(|| Instant::now() + Self::CAP_WAIT);
                    let probe = self.funding.probe();
                    match tokio::time::timeout(Self::PROBE_TIMEOUT, probe).await
                    {
                        Ok(Probe::NoCredit) =>
                            return Err(ProviderError::NoCredit),
                        Ok(Probe::Funded(provider))
                            if self.rekey(&provider) =>
                            continue,
                        Ok(Probe::Funded(_) | Probe::Unknown) | Err(_) => (),
                    }
                    let left =
                        deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(ProviderError::NoCredit);
                    }
                    tracing::info!("At the key's cap, waiting: {message}");
                    tokio::time::sleep(Self::CAP_RETRY.min(left)).await;
                }
                Err(error)
                    if tries < Self::TRIES && Self::retryable(&error) =>
                {
                    tracing::debug!("Retrying a model request: {error:?}");
                    tokio::time::sleep(wait).await;
                    wait *= 2;
                    tries += 1;
                }
                Err(error) => return Err(error),
            }
        };

        // Logs a failure's detail, and counts the usage the final response
        // reports.
        let state = (inner, self.usage.clone(), model);
        let events =
            stream::unfold(state, |(mut inner, usage, model)| async move {
                let event = inner.next().await?;
                if let Err(e) = &event {
                    tracing::warn!("A model response failed: {e:?}");
                }
                if let Ok(Event::Done(response)) = &event
                    && let Some(used) = response.usage
                {
                    let counts = &mut usage.lock().unwrap();
                    Self::count(counts, model.clone(), used);
                }
                Some((event, (inner, usage, model)))
            });
        Ok(ResponseStream::new(events))
    }
}

#[cfg(test)]
mod test {
    use std::iter;

    use lexe_bot_agent::{
        harness::HarnessError,
        provider::{Message, Response, Stop, openai::OpenAi},
        test_utils::endpoint::{Reply, ScriptedEndpoint},
    };
    use lexe_bot_core::keys::AgentSecret;
    use secrecy::Secret;

    use super::*;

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

    /// Fails every request with `error`, counting each.
    struct Failing {
        error: ProviderError,
        sent: Mutex<u32>,
    }

    #[async_trait]
    impl Provider for Failing {
        async fn stream(
            &self,
            _: Request,
        ) -> Result<ResponseStream, ProviderError> {
            *self.sent.lock().unwrap() += 1;
            Err(self.error.clone())
        }
    }

    /// The account's credit and the home's key, as the backend tells them
    /// after `delay`, and how often it was asked.
    struct Funds {
        funded: bool,
        key: &'static str,
        delay: Duration,
        asked: Mutex<u32>,
    }

    impl Funds {
        fn new(funded: bool) -> Self {
            Self {
                funded,
                key: "key",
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
                true => Probe::Funded(provider(self.key)),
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
            let response = Response {
                model: request.model,
                text: "Hi".to_owned(),
                reasoning: None,
                calls: Vec::new(),
                usage: None,
                stop: Stop::End,
            };
            Ok(ResponseStream::new(stream::iter([Ok(Event::Done(
                response,
            ))])))
        }
    }

    /// A tap over `connect`'s clients, whose account is `funding`'s.
    fn capped_tap(connect: Connect, funding: Arc<Funds>) -> Tap {
        let cache =
            AgentSecret::new(Secret::new([1; 32])).derive_cache_secret();
        let secrets = Arc::new(Secrets::new(Vec::<String>::new()));
        Tap::new(connect, cache, &provider("key"), secrets, funding)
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
            let inner = Arc::new(Failing {
                error: error.clone(),
                sent: Mutex::new(0),
            });
            let funds = Arc::new(Funds::new(true));
            let tap = capped_tap(fixed(inner.clone()), funds);
            let failed = tap.stream(request("glm-5-3", None)).await.err();
            assert_eq!(failed, Some(error));
            *inner.sent.lock().unwrap()
        };
        let detail = || "Connection refused".to_owned();
        let unreachable = ProviderError::Unreachable(detail());
        assert_eq!(tries(unreachable).await, Tap::TRIES);
        assert_eq!(tries(ProviderError::Transport(detail())).await, Tap::TRIES);
        let timeout = ProviderError::FirstTimeout(Duration::from_secs(300));
        assert_eq!(tries(timeout).await, 1);
    }

    const NEW_KEY: &str = "tk_new_0123456789abcdef";

    /// A probe's new key, as the backend mints for a key lexerouter lost,
    /// replaces the one at its cap, and is kept from what the home sends.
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
            key: NEW_KEY,
            ..Funds::new(true)
        };
        let cache =
            AgentSecret::new(Secret::new([1; 32])).derive_cache_secret();
        let secrets = Arc::new(Secrets::new(Vec::<String>::new()));
        let funding = Arc::new(funds);
        let tap = Tap::new(
            connect,
            cache,
            &provider("tk_old_0123456789abcdef"),
            secrets.clone(),
            funding,
        );

        let response = tap.stream(request("glm-5-3", None)).await.unwrap();
        assert_eq!(response.response().await.unwrap().text, "Hi");
        assert_eq!((old.sent(), new.sent()), (1, 1));
        let sent = format!("key {NEW_KEY}");
        assert_eq!(secrets.scrub(&sent), "key [secret]");
    }

    /// The wait ends when the request is dropped, as a stop or shutdown
    /// drops it; and a prefill doesn't wait, nor ask the backend.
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
        let chat = ChatId::from_array([1; 16]);
        tap.prefill(chat, request("glm-5-3", None)).await;
        assert_eq!(inner.sent(), sent + 1);
        assert_eq!(*funds.asked.lock().unwrap(), asked);
    }

    /// A secret of the home's, which every request names.
    const SECRET: &str =
        "abababababababababababababababababababababababababababababababab";

    fn request(model: &str, root: Option<NodeId>) -> Request {
        Request {
            model: ModelId::from(model),
            messages: vec![Message::User {
                text: format!("A is {SECRET}"),
            }],
            tools: Vec::new(),
            max_tokens: None,
            cache_key: root.map(|root| root.to_string()),
            cache_secret: None,
            params: Default::default(),
        }
    }

    #[tokio::test]
    async fn the_tap_picks_names_retries_counts_and_prefills() {
        let flaky = Arc::new(Flaky::default());
        let provider = api::Provider {
            key: "key".to_owned(),
            models: vec![ModelId::from("glm-5-3"), ModelId::from("kimi-k3")],
            default_model: ModelId::from("glm-5-3"),
        };
        let secret = AgentSecret::new(Secret::new([1; 32]));
        let cache = secret.derive_cache_secret();
        let secrets = Arc::new(Secrets::new([SECRET.to_owned()]));
        let funding = Arc::new(Funds::new(true));
        let connect = fixed(flaky.clone());
        let tap = Tap::new(connect, cache, &provider, secrets, funding);
        let a = NodeId::from_array([1; 16]);
        let b = NodeId::from_array([2; 16]);

        for request in [request("kimi-k3", Some(a)), request("nope", Some(b))] {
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
    /// each build their tap from the account's `A`, agree, and other
    /// accounts differ.
    #[test]
    fn an_accounts_homes_share_its_cache_namespace() {
        let provider = api::Provider {
            key: "key".to_owned(),
            models: vec![ModelId::from("glm-5-3")],
            default_model: ModelId::from("glm-5-3"),
        };
        let namespace = |agent: [u8; 32]| {
            let cache =
                AgentSecret::new(Secret::new(agent)).derive_cache_secret();
            let secrets = Arc::new(Secrets::new(Vec::<String>::new()));
            let connect = fixed(Arc::new(Flaky::default()));
            let funding = Arc::new(Funds::new(true));
            Tap::new(connect, cache, &provider, secrets, funding)
                .cache_namespace()
        };
        assert_eq!(namespace([1; 32]), namespace([1; 32]));
        assert_ne!(namespace([1; 32]), namespace([2; 32]));
    }
}
