//! The outside route (SPEC section 8): a cloud home's own way to models that
//! run outside a TEE, for an account whose lock is off. Each request there
//! takes a [`Lease`], which the home gives only while the log's [`Lock`]
//! lets it, and with it the route's key. The home asks the backend for the
//! key once a request needs it, keeps it in memory alone, and gives it back
//! when it can't or doesn't use it, which frees the key's share of the
//! account's credit.

use std::{
    convert::Infallible,
    future::{self, Future},
    sync::Arc,
    time::Duration,
};

use lexe_bot_agent::provider::{
    Message, Provider, ProviderError, Request, openai::OpenAi,
};
use lexe_bot_core::{
    api::{BotErrorKind, OutsideKeyRequest, OutsideKeyResponse},
    ids::{HomeId, ModelId},
    outside::OutsideProvider,
};
use reqwest::StatusCode;
use secrecy::SecretString;
use serde_json::json;
use tokio::{
    sync::{Mutex, watch},
    time::{self, Instant},
};

use crate::{
    backend::{Backend, BackendError, Backoff},
    log::lock::{Lock, Refusal},
    privacy,
    secrets::Secrets,
};

/// Turns `request` into one that may go outside. It asks for a host that
/// promises to keep nothing and for an answer paid from credits, and it
/// carries nothing that would link a chat's requests.
pub fn prepare(request: &mut Request) {
    /// The longest answer, if the request sets no limit, as the key is asked
    /// to pay for one.
    const MAX_TOKENS: u32 = 16_384;

    request.cache_key = None;
    request.cache_secret = None;
    request.max_tokens.get_or_insert(MAX_TOKENS);
    request.params.retain(|name, _| name == "reasoning_effort");
    request.params.insert(
        "provider".to_owned(),
        json!({ "min_privacy": "zdr", "usage": "credits" }),
    );
    // Only the home runs tools: one of the host's could send words on.
    request.tools.retain(|tool| tool["type"] == "function");
}

/// Makes a client of an outside provider that calls it with a key.
pub type Connect =
    Arc<dyn Fn(OutsideProvider, &str) -> Arc<dyn Provider> + Send + Sync>;

/// The outside route of a home. See the module docs.
pub struct Outside {
    lock: Lock,
    backend: Arc<Backend>,
    connect: Connect,
    home: HomeId,
    /// Takes each key out of whatever leaves the home.
    secrets: Arc<Secrets>,
    /// Locked through each call of the key's route, so that they don't
    /// cross.
    key: Mutex<Option<Key>>,
    uses: Arc<watch::Sender<Uses>>,
    /// How long the key goes unused before the home gives it back.
    idle: Duration,
}

/// What a request needs the key to pay for, and for which model.
#[derive(Clone, Debug)]
pub struct Need {
    pub model: ModelId,
    pub input_tokens: u64,
    pub max_output_tokens: u64,
}

/// Leave to send one request outside, which holds the key until it is
/// dropped.
pub struct Lease {
    lock: Lock,
    client: Arc<dyn Provider>,
    /// Names the key it holds, for [`Outside::lease`] if the provider
    /// refuses it.
    pub key_id: u64,
    used: Used,
}

/// Counts a lease in [`Uses`] while it lives.
pub struct Used(Arc<watch::Sender<Uses>>);

/// Why a request didn't go outside, or was cut off before its answer.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Refused {
    Lock(Refusal),
    /// The account's credit doesn't cover the request.
    NoCredit,
    /// The server doesn't offer the model, or names a provider that this
    /// version doesn't know.
    NotOffered,
    /// The server gave no key for now, or the provider refused two.
    NoKey,
    /// The provider has no host for the model that promises to keep nothing.
    NoHost,
}

struct Key {
    /// Tells it from the keys asked for before, though the server may give
    /// the same one again with a higher cap.
    id: u64,
    client: Arc<dyn Provider>,
    models: Vec<ModelId>,
}

/// How the home uses its key.
#[derive(Copy, Clone, Default)]
struct Uses {
    /// How many times the home asked for a key.
    asked: u64,
    leases: usize,
    /// When the home last asked for the key, or held a lease. `None` while
    /// it has nothing to give back.
    last: Option<Instant>,
}

impl Outside {
    /// How long a request waits, in all its tries, for the home to read and
    /// check its log.
    pub const LOG_WAIT: Duration = Duration::from_secs(60);
    /// How long a call of the key's route may take.
    const KEY_TIMEOUT: Duration = Duration::from_secs(10);
    const IDLE: Duration = Duration::from_secs(30 * 60);
    /// The longest key taken, which leaves ample room for one like the first
    /// route's: a short prefix and a random string.
    const MAX_KEY_LEN: usize = 256;

    pub fn new(
        lock: Lock,
        backend: Arc<Backend>,
        connect: Connect,
        home: HomeId,
        secrets: Arc<Secrets>,
    ) -> Self {
        Self {
            lock,
            backend,
            connect,
            home,
            secrets,
            key: Mutex::new(None),
            uses: Arc::default(),
            idle: Self::IDLE,
        }
    }

    /// The client that a home calls the provider with.
    pub fn client(provider: OutsideProvider, key: &str) -> Arc<dyn Provider> {
        let key = SecretString::new(key.to_owned());
        Arc::new(OpenAi::new(Self::address(provider), Some(key)))
    }

    /// Whoever gives the address of a provider can read every prompt, so it
    /// is fixed here.
    const fn address(provider: OutsideProvider) -> &'static str {
        match provider {
            OutsideProvider::TrustedRouter =>
                "https://api.trustedrouter.com/v1",
        }
    }

    /// Leave to send a request of `need`, once the log's checks pass, for
    /// which it waits until `log_deadline`. Asks for a key if the home holds
    /// none for the model, or holds the one that the provider `refused`.
    pub async fn lease(
        &self,
        need: &Need,
        refused: Option<u64>,
        log_deadline: Instant,
    ) -> Result<Lease, Refused> {
        self.lock.admit(log_deadline).await.map_err(Refused::Lock)?;

        let mut held = self.key.lock().await;
        let usable = held.as_ref().filter(|key| {
            refused != Some(key.id) && key.models.contains(&need.model)
        });
        let (id, client) = match usable {
            Some(key) => (key.id, key.client.clone()),
            None => {
                let key = self.ask(need).await?;
                let usable = (key.id, key.client.clone());
                *held = Some(key);
                usable
            }
        };
        // Counted before the key is free to be given back.
        Ok(Lease {
            lock: self.lock.clone(),
            client,
            key_id: id,
            used: Used::new(self.uses.clone()),
        })
    }

    /// Gives the key back once nothing may go outside, or after
    /// [`Self::IDLE`] without a lease, and never while a lease holds it.
    pub async fn tend_key(&self) -> Infallible {
        let mut uses = self.uses.subscribe();
        let mut backoff = Backoff::new();
        loop {
            let Uses { leases, last, .. } = *uses.borrow_and_update();
            let due = async {
                match last.filter(|_| leases == 0) {
                    Some(last) => tokio::select! {
                        () = self.lock.closed() => (),
                        () = time::sleep_until(last + self.idle) => (),
                    },
                    None => future::pending().await,
                }
            };
            tokio::select! {
                () = due => if !self.give_back().await {
                    backoff.wait().await;
                },
                changed = uses.changed() =>
                    changed.expect("The route holds the sender"),
            }
        }
    }

    /// Gives the key back as the home stops, once no lease holds it, which
    /// the turns that end drop.
    pub async fn stop(&self) {
        let mut uses = self.uses.subscribe();
        let _ = uses.wait_for(|uses| uses.leases == 0).await;
        self.give_back().await;
    }

    /// Asks the backend for a key that can pay for `need`.
    async fn ask(&self, need: &Need) -> Result<Key, Refused> {
        let Need {
            model,
            input_tokens,
            max_output_tokens,
        } = need;
        let request = OutsideKeyRequest {
            home: self.home,
            input_tokens: *input_tokens,
            max_output_tokens: *max_output_tokens,
            model: model.clone(),
        };
        // Noted first, as the backend may have given a key that a call cut
        // short doesn't bring.
        let mut id = 0;
        self.uses.send_modify(|uses| {
            uses.asked += 1;
            uses.last = Some(Instant::now());
            id = uses.asked;
        });

        let asked = self.backend.outside_key(&request);
        let OutsideKeyResponse {
            key,
            models,
            provider,
        } = match time::timeout(Self::KEY_TIMEOUT, asked).await {
            Ok(Ok(given)) => given,
            Ok(Err(error)) => {
                tracing::warn!("No key for the outside route: {error}");
                return Err(Refused::by(&error));
            }
            Err(_) => {
                tracing::warn!("No key for the outside route in time");
                return Err(Refused::NoKey);
            }
        };
        let provider = provider
            .filter(|_| models.contains(model))
            .ok_or(Refused::NotOffered)?;
        if !Self::is_key(&key) {
            tracing::warn!("The outside route's key doesn't look like one");
            return Err(Refused::NoKey);
        }
        self.secrets.add(&key);
        Ok(Key {
            id,
            client: (self.connect)(provider, &key),
            models,
        })
    }

    /// Whether `key` looks like one. The home takes the words of a key out of
    /// all that it stores and sends, so a server could send a phrase in its
    /// place, to learn whether a chat holds it or to damage one that does.
    fn is_key(key: &str) -> bool {
        (Secrets::MIN_LEN..=Self::MAX_KEY_LEN).contains(&key.len())
            && key.bytes().all(|byte| byte.is_ascii_graphic())
    }

    /// Gives the key back, if there is one and no lease holds it. Returns
    /// whether nothing is left to give back.
    async fn give_back(&self) -> bool {
        let mut held = self.key.lock().await;
        let Uses { leases, last, .. } = *self.uses.borrow();
        if leases > 0 || last.is_none() {
            return true;
        }
        *held = None;

        let giving = self.backend.give_back_outside_key(self.home);
        let failed = match time::timeout(Self::KEY_TIMEOUT, giving).await {
            Ok(Err(error)) if error.is_transient() => error.to_string(),
            Ok(_) => {
                self.uses.send_modify(|uses| uses.last = None);
                return true;
            }
            Err(_) => "No answer in time".to_owned(),
        };
        tracing::warn!("Failed to give back the outside route's key: {failed}");
        false
    }
}

impl Need {
    /// A request this long is one that a host may refuse as too long.
    const LONG: u64 = 32_000;

    /// What `request` needs, overestimated.
    pub fn of(request: &Request) -> Self {
        /// Most text has about four bytes a token, and code about three.
        const BYTES_PER_TOKEN: usize = 3;
        /// The most of an image that the harness sends.
        const IMAGE_TOKENS: usize = 2_700;

        let mut bytes = request
            .tools
            .iter()
            .map(|tool| tool.to_string().len())
            .sum::<usize>();
        let mut images_sent = 0;
        for message in &request.messages {
            bytes += match message {
                Message::System { text } | Message::Tool { text, .. } =>
                    text.len(),
                Message::User { text, images } => {
                    images_sent += images.len();
                    text.len()
                }
                Message::Assistant { text, calls } => calls
                    .iter()
                    .map(|call| call.name.len() + call.arguments.len())
                    .fold(text.len(), usize::saturating_add),
            };
        }
        let input =
            bytes.div_ceil(BYTES_PER_TOKEN) + images_sent * IMAGE_TOKENS;
        Self {
            model: request.model.clone(),
            input_tokens: u64::try_from(input).unwrap_or(u64::MAX),
            max_output_tokens: request.max_tokens.map_or(0, u64::from),
        }
    }

    /// What `error`, by which the provider refused the request, means here.
    /// Each host words it its own way that a request is too long, and a chat
    /// that is compacted for nothing loses less than one that can't go on.
    pub fn refusal(&self, error: ProviderError) -> ProviderError {
        let ProviderError::Status {
            status, message, ..
        } = &error
        else {
            return error;
        };
        let words = message.to_lowercase();
        if words.contains("no route candidates") {
            return Refused::NoHost.into();
        }
        let says_length = ["context", "length", "too long", "too many tokens"]
            .iter()
            .any(|says| words.contains(says));
        let too_long = matches!(status, 400 | 413 | 422)
            && (says_length || self.input_tokens > Self::LONG);
        match too_long {
            true => ProviderError::TooLong(message.clone()),
            false => error,
        }
    }
}

impl Lease {
    /// Runs the request that `send` makes with the client, if the checks
    /// still pass, and cuts it off if they stop passing before its answer
    /// begins. An answer that began goes on.
    pub async fn send<T, F>(
        &self,
        send: impl FnOnce(Arc<dyn Provider>) -> F,
    ) -> Result<T, Refused>
    where
        F: Future<Output = T>,
    {
        // Nothing may wait between this check and the request's first poll.
        if let Some(refusal) = self.lock.refusal() {
            return Err(Refused::Lock(refusal));
        }
        tokio::select! {
            biased;
            refusal = self.lock.revoked() => Err(Refused::Lock(refusal)),
            sent = send(self.client.clone()) => Ok(sent),
        }
    }

    /// What holds the key while the answer streams.
    pub fn into_used(self) -> Used {
        self.used
    }
}

impl Used {
    fn new(uses: Arc<watch::Sender<Uses>>) -> Self {
        uses.send_modify(|uses| {
            uses.leases += 1;
            uses.last = Some(Instant::now());
        });
        Self(uses)
    }
}

impl Drop for Used {
    fn drop(&mut self) {
        self.0.send_modify(|uses| {
            uses.leases -= 1;
            uses.last = Some(Instant::now());
        });
    }
}

impl From<Refused> for ProviderError {
    fn from(refused: Refused) -> Self {
        privacy::provider_failure(refused.words())
    }
}

impl Refused {
    /// The [words](Self::words) of them all.
    pub const WORDS: [&str; 7] = [
        privacy::TEE_ONLY,
        Refusal::GAP,
        Refusal::LATE,
        Self::NO_CREDIT,
        Self::NOT_OFFERED,
        Self::NO_KEY,
        Self::NO_HOST,
    ];
    const NO_CREDIT: &str = "The account's credit is too little for this \
                             model. Add credits, or choose another model.";
    pub const NOT_OFFERED: &str =
        "This model isn't available now. Choose another model.";
    const NO_KEY: &str = "Couldn't get access to this model. Try again in a \
                          moment, or choose another model.";
    const NO_HOST: &str = "No provider that meets lexe.bot's privacy \
                           requirements can run this model now. Try again \
                           later, or choose another model.";

    /// Whether `error` refuses the key, which another may mend: it is at its
    /// cap, or the provider no longer knows it.
    pub fn is_of_key(error: &ProviderError) -> bool {
        matches!(
            error,
            ProviderError::AtCap(_) | ProviderError::Status { status: 401, .. }
        )
    }

    /// Why, for the person.
    pub fn words(self) -> &'static str {
        match self {
            Self::Lock(refusal) => refusal.words(),
            Self::NoCredit => Self::NO_CREDIT,
            Self::NotOffered => Self::NOT_OFFERED,
            Self::NoKey => Self::NO_KEY,
            Self::NoHost => Self::NO_HOST,
        }
    }

    /// What the backend's `error` to an ask for a key means.
    fn by(error: &BackendError) -> Self {
        match error {
            _ if error.kind() == Some(BotErrorKind::NoCredit) => Self::NoCredit,
            BackendError::Api { status, .. }
                if *status == StatusCode::NOT_FOUND =>
                Self::NotOffered,
            _ => Self::NoKey,
        }
    }
}

#[cfg(test)]
mod test {
    use std::sync::Mutex as StdMutex;

    use lexe_bot_agent::provider::CacheSecret;
    use lexe_bot_core::outside::OutsideModel;
    use tokio::{sync::oneshot, task::AbortHandle};

    use super::*;
    use crate::{
        log::lock::test::{World, within},
        test_utils::backend::OutsideCall,
    };

    /// An outside route on a home whose checks pass.
    struct Route {
        world: World,
        outside: Arc<Outside>,
        secrets: Arc<Secrets>,
        /// The keys it made clients with.
        keys: Arc<StdMutex<Vec<String>>>,
        tending: Option<AbortHandle>,
    }

    impl Route {
        async fn open() -> Self {
            Self::with_idle(Outside::IDLE).await
        }

        async fn with_idle(idle: Duration) -> Self {
            let world = World::open().await;
            let keys = Arc::new(StdMutex::new(Vec::new()));
            let connect = {
                let keys = keys.clone();
                move |_: OutsideProvider, key: &str| {
                    keys.lock().unwrap().push(key.to_owned());
                    let client = OpenAi::new("http://127.0.0.1:9", None);
                    Arc::new(client) as Arc<dyn Provider>
                }
            };
            let secrets = Arc::new(Secrets::new([]));
            let agent = world.account.agent_secret().derive_agent_key_pair();
            let mut outside = Outside::new(
                world.lock.clone(),
                Arc::new(Backend::new(&world.fake.url, agent)),
                Arc::new(connect),
                World::home(),
                secrets.clone(),
            );
            outside.idle = idle;
            Self {
                world,
                outside: Arc::new(outside),
                secrets,
                keys,
                tending: None,
            }
        }

        fn tend_key(&mut self) {
            let outside = self.outside.clone();
            let tending = tokio::spawn(async move { outside.tend_key().await });
            self.tending = Some(tending.abort_handle());
        }

        async fn lease(&self) -> Result<Lease, Refused> {
            self.lease_for(&need(), None).await
        }

        async fn lease_for(
            &self,
            need: &Need,
            refused: Option<u64>,
        ) -> Result<Lease, Refused> {
            let deadline = Instant::now() + Outside::LOG_WAIT;
            within(self.outside.lease(need, refused, deadline)).await
        }
    }

    impl Drop for Route {
        fn drop(&mut self) {
            if let Some(tending) = &self.tending {
                tending.abort();
            }
        }
    }

    fn need() -> Need {
        Need {
            model: ModelId::from(OutsideModel::ALL[0].id),
            input_tokens: 1000,
            max_output_tokens: 16_384,
        }
    }

    fn ask(need: &Need) -> OutsideCall {
        OutsideCall::Ask(OutsideKeyRequest {
            home: World::home(),
            input_tokens: need.input_tokens,
            max_output_tokens: need.max_output_tokens,
            model: need.model.clone(),
        })
    }

    /// A request that can't go outside doesn't ask for the key, and the
    /// requests that can share one.
    #[tokio::test]
    async fn the_key_is_asked_for_once_a_request_may_go() {
        let mut route = Route::open().await;
        route.world.set_tee_only(true);
        within(route.world.lock.closed()).await;
        let refused = route.lease().await.err();
        assert_eq!(refused, Some(Refused::Lock(Refusal::Locked)));
        assert_eq!(route.world.fake.outside_calls(), []);

        route.world.set_tee_only(false);
        route.world.refuses(None).await;
        let first = route.lease().await.unwrap();
        let second = route.lease().await.unwrap();
        assert_eq!(first.key_id, second.key_id);
        assert_eq!(route.world.fake.outside_calls(), [ask(&need())]);

        let keys = route.keys.lock().unwrap();
        let [key] = &keys[..] else { panic!("{keys:?}") };
        assert_eq!(*key, route.world.fake.outside().key);
        assert!(!route.secrets.scrub(key).contains(key));
    }

    /// The home asks anew for a key that the provider refused, or that
    /// isn't for the model, but not for one that it replaced meanwhile.
    #[tokio::test]
    async fn a_key_that_cant_pay_is_asked_for_again() {
        let route = Route::open().await;
        let refused = route.lease().await.unwrap().key_id;
        let asked_again = route.lease_for(&need(), Some(refused)).await;
        let key_id = asked_again.unwrap().key_id;
        assert_ne!(key_id, refused);
        let late = route.lease_for(&need(), Some(refused)).await;
        assert_eq!(late.unwrap().key_id, key_id);
        let calls = [ask(&need()), ask(&need())];
        assert_eq!(route.world.fake.outside_calls(), calls);

        let other = Need {
            model: ModelId::from("other"),
            ..need()
        };
        let unoffered = route.lease_for(&other, None).await;
        assert_eq!(unoffered.err(), Some(Refused::NotOffered));
        assert_eq!(route.world.fake.outside_calls()[2..], [ask(&other)]);
    }

    /// Text that isn't a key, or a key that the home doesn't use, is never
    /// taken out of what the home stores and sends.
    #[tokio::test]
    async fn only_a_key_becomes_a_secret() {
        let route = Route::open().await;
        let given = route.world.fake.outside();
        let taken = "k".repeat(Outside::MAX_KEY_LEN);
        let refused_keys = [
            "a phrase in some chat".to_owned(),
            "une-clé-pas-si-secrète".to_owned(),
            "a-key-of-two\nlines-long".to_owned(),
            "too-short".to_owned(),
            format!("{taken}k"),
        ];
        let answers = refused_keys
            .map(|key| {
                let key_given = OutsideKeyResponse {
                    key,
                    ..given.clone()
                };
                (key_given, Refused::NoKey)
            })
            .into_iter()
            .chain([
                (
                    OutsideKeyResponse {
                        models: Vec::new(),
                        ..given.clone()
                    },
                    Refused::NotOffered,
                ),
                (
                    OutsideKeyResponse {
                        provider: None,
                        ..given.clone()
                    },
                    Refused::NotOffered,
                ),
            ]);
        for (answer, why) in answers {
            route.world.fake.set_outside(Ok(answer.clone()));
            assert_eq!(route.lease().await.err(), Some(why));
            assert_eq!(route.secrets.scrub(&answer.key), answer.key);
        }

        let answer = OutsideKeyResponse {
            key: taken.clone(),
            ..given
        };
        route.world.fake.set_outside(Ok(answer));
        assert!(route.lease().await.is_ok());
        assert_eq!(route.secrets.scrub(&taken), Secrets::MARKER);
    }

    /// The tries of a request share one deadline, past which a lease waits
    /// for nothing and is given only if every check passes.
    #[tokio::test]
    async fn a_lease_past_its_deadline_waits_for_nothing() {
        let route = Route::open().await;
        let (need, past) = (need(), Instant::now());
        let lease = || within(route.outside.lease(&need, None, past));
        assert!(lease().await.is_ok());

        route.world.fake.stop_listening().await;
        route.world.fake.restart();
        let refusal = within(route.world.lock.revoked()).await;
        assert_eq!(refusal, Refusal::NotFollowing);
        let refused = lease().await.err();
        assert_eq!(refused, Some(Refused::Lock(Refusal::NotFollowing)));
    }

    /// The prompts go to this host alone, and [`OpenAi`]'s own test holds
    /// that it follows no redirect from there.
    #[test]
    fn the_providers_address_is_fixed() {
        assert_eq!(
            Outside::address(OutsideProvider::TrustedRouter),
            "https://api.trustedrouter.com/v1"
        );
    }

    #[tokio::test]
    async fn a_key_refused_says_why() {
        let route = Route::open().await;
        let given = route.world.fake.outside();
        let refusals = [
            (StatusCode::CONFLICT, BotErrorKind::NoCredit),
            (StatusCode::NOT_FOUND, BotErrorKind::NotFound),
            (StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server),
        ];
        let unknown_provider = OutsideKeyResponse {
            provider: None,
            ..given
        };
        let answers =
            refusals.map(Err).into_iter().chain([Ok(unknown_provider)]);
        let mut refused = Vec::new();
        for answer in answers {
            route.world.fake.set_outside(answer);
            refused.push(route.lease().await.err().unwrap());
        }
        let expected = [
            Refused::NoCredit,
            Refused::NotOffered,
            Refused::NoKey,
            Refused::NotOffered,
        ];
        assert_eq!(refused, expected);
        assert!(route.keys.lock().unwrap().is_empty());
    }

    /// The lock gives the key back, but only once no request uses it.
    #[tokio::test]
    async fn a_lock_gives_the_key_back() {
        for by_relock in [false, true] {
            let mut route = Route::open().await;
            route.tend_key();
            let lease = route.lease().await.unwrap();
            if by_relock {
                let (_, relock, _) = route.world.device.relock();
                route.world.log.relock(relock);
            } else {
                route.world.set_tee_only(true);
            }
            within(route.world.lock.closed()).await;
            assert!(route.outside.give_back().await);
            assert_eq!(route.world.fake.outside_calls(), [ask(&need())]);

            // An answer that began goes on.
            let used = lease.into_used();
            assert!(route.outside.give_back().await);
            assert_eq!(route.world.fake.outside_calls(), [ask(&need())]);
            drop(used);
            let calls = within(route.world.fake.wait_outside_calls(2)).await;
            assert_eq!(calls, [ask(&need()), OutsideCall::GiveBack]);
        }
    }

    #[tokio::test]
    async fn an_unused_key_is_given_back() {
        let mut route = Route::with_idle(Duration::from_millis(50)).await;
        route.world.fake.refuse_gives_back(1);
        route.tend_key();
        drop(route.lease().await.unwrap());
        // One that fails is tried again.
        let given =
            [ask(&need()), OutsideCall::GiveBack, OutsideCall::GiveBack];
        let calls = within(route.world.fake.wait_outside_calls(3)).await;
        assert_eq!(calls, given);

        // The next request asks again.
        drop(route.lease().await.unwrap());
        let calls = within(route.world.fake.wait_outside_calls(5)).await;
        assert_eq!(calls[3..], given[..2]);
    }

    /// The stop gives back a key once the requests that use it end, and a
    /// home that asked for none has none to give back.
    #[tokio::test]
    async fn a_stop_gives_the_key_back() {
        let route = Route::open().await;
        within(route.outside.stop()).await;
        assert_eq!(route.world.fake.outside_calls(), []);

        let lease = route.lease().await.unwrap();
        let stopping = route.outside.stop();
        tokio::pin!(stopping);
        assert!(futures_util::poll!(&mut stopping).is_pending());
        assert_eq!(route.world.fake.outside_calls(), [ask(&need())]);
        drop(lease);
        within(stopping).await;
        let calls = [ask(&need()), OutsideCall::GiveBack];
        assert_eq!(route.world.fake.outside_calls(), calls);
    }

    /// The checks hold at the moment of sending, and until the answer
    /// begins.
    #[tokio::test]
    async fn a_lock_stops_a_request_until_its_answer_begins() {
        let mut route = Route::open().await;
        let lease = route.lease().await.unwrap();
        let sent = within(lease.send(|_| async { "answer" })).await;
        assert_eq!(sent, Ok("answer"));

        let (sent, was_sent) = oneshot::channel();
        let unanswered = lease.send(|_| async {
            sent.send(()).unwrap();
            future::pending::<()>().await;
        });
        let locking = async {
            was_sent.await.unwrap();
            route.world.set_tee_only(true);
        };
        let (cut_off, ()) =
            within(async { tokio::join!(unanswered, locking) }).await;
        let locked = Refused::Lock(Refusal::Locked);
        assert_eq!(cut_off, Err(locked));

        let refused = lease.send(|_| async { panic!("Sent") });
        assert_eq!(within(refused).await, Err::<(), _>(locked));
    }

    /// A home that no longer follows its log could miss a lock.
    #[tokio::test]
    async fn a_lost_log_stops_a_request_until_its_answer_begins() {
        let route = Route::open().await;
        let lease = route.lease().await.unwrap();
        route.world.fake.stop_listening().await;
        let unanswered = lease.send(|_| {
            route.world.fake.restart();
            future::pending::<()>()
        });
        let lost = Refused::Lock(Refusal::NotFollowing);
        assert_eq!(within(unanswered).await, Err(lost));
    }

    /// A request goes outside with nothing that would link it to another, and
    /// asks for what the home promises the person.
    #[test]
    fn a_request_is_readied_for_outside() {
        let function = json!({ "type": "function", "function": {} });
        let mut request = Request {
            model: need().model,
            messages: Vec::new(),
            tools: vec![json!({ "type": "web_search" }), function.clone()],
            max_tokens: None,
            cache_key: Some("chat".to_owned()),
            cache_secret: Some(CacheSecret("secret".to_owned())),
            params: Default::default(),
        };
        for name in ["reasoning_effort", "user", "provider"] {
            request.params.insert(name.to_owned(), json!("high"));
        }
        prepare(&mut request);

        assert_eq!(request.tools, [function]);
        assert_eq!(request.max_tokens, Some(16_384));
        assert_eq!(request.cache_key, None);
        assert_eq!(request.cache_secret, None);
        let params = json!({
            "provider": { "min_privacy": "zdr", "usage": "credits" },
            "reasoning_effort": "high",
        });
        assert_eq!(serde_json::to_value(&request.params).unwrap(), params);

        request.max_tokens = Some(1);
        prepare(&mut request);
        assert_eq!(request.max_tokens, Some(1));
    }

    #[test]
    fn a_need_covers_the_whole_request() {
        let text = "a".repeat(3_000);
        let request = Request {
            model: need().model,
            messages: vec![
                Message::System { text: text.clone() },
                Message::User {
                    text,
                    images: Vec::new(),
                },
            ],
            tools: vec![json!("b".repeat(298))],
            max_tokens: Some(50),
            cache_key: None,
            cache_secret: None,
            params: Default::default(),
        };
        let Need {
            model,
            input_tokens,
            max_output_tokens,
        } = Need::of(&request);
        assert_eq!(model, request.model);
        assert_eq!((input_tokens, max_output_tokens), (2_100, 50));
    }

    /// Hosts word it each their own way that a request is too long, or only
    /// say that it is bad.
    #[test]
    fn a_refusal_that_may_be_of_length_is_one() {
        let short = need();
        let long = Need {
            input_tokens: Need::LONG + 1,
            ..need()
        };
        let refusal = |need: &Need, status, message: &str| {
            need.refusal(ProviderError::Status {
                status,
                message: message.to_owned(),
                retry_after: None,
            })
        };
        let is_too_long =
            |error| matches!(error, ProviderError::TooLong { .. });

        for message in [
            "prompt is too long: 1000001 tokens > 1000000 maximum",
            "Your input exceeds the context window of this model",
            "context_length_exceeded",
        ] {
            assert!(is_too_long(refusal(&short, 400, message)), "{message}");
        }
        assert!(is_too_long(refusal(&long, 400, "Bad request")));
        assert!(!is_too_long(refusal(&short, 400, "Bad request")));
        assert!(!is_too_long(refusal(&long, 503, "Bad gateway")));

        // Compacting a chat mends none of these.
        let message = "No route candidates match the requested provider \
                       filters for this context length";
        let no_host = ProviderError::from(Refused::NoHost);
        assert_eq!(refusal(&long, 400, message), no_host);
        let at_cap = || ProviderError::AtCap("Out of context".to_owned());
        assert_eq!(long.refusal(at_cap()), at_cap());
    }
}
