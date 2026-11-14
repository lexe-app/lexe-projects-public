//! The inference tap: every model request goes through it. It picks a model
//! the provider serves, names the provider's prompt cache for the chat,
//! takes out what the home holds in confidence, retries what may be
//! retried, counts the tokens each model used for `home/usage`, and sends
//! prefills.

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

/// Wraps the provider. See the module docs.
pub struct Tap {
    inner: Arc<dyn Provider>,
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

    pub fn new(
        inner: Arc<dyn Provider>,
        cache: CacheSecret,
        provider: &api::Provider,
        secrets: Arc<Secrets>,
    ) -> Self {
        Self {
            inner,
            cache,
            models: provider.models.clone(),
            default_model: provider.default_model.clone(),
            usage: Arc::new(Mutex::new(BTreeMap::new())),
            prefilled: Mutex::new(BTreeMap::new()),
            secrets,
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
        let response = match self.stream(request).await {
            Ok(stream) => stream.response().await,
            Err(error) => Err(error),
        };
        if let Err(error) = response {
            tracing::debug!("Prefill failed: {error}");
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

    /// Whether the same request may yet succeed: the network or the
    /// provider failed, rather than the request.
    fn retryable(error: &ProviderError) -> bool {
        match error {
            ProviderError::Transport(_) => true,
            ProviderError::Status { status, .. } =>
                *status == 429 || *status >= 500,
            ProviderError::TooLong(_)
            | ProviderError::AtCap(_)
            | ProviderError::NoCredit
            | ProviderError::Response(_) => false,
        }
    }
}

#[async_trait]
impl Provider for Tap {
    async fn stream(
        &self,
        request: Request,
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

        // Sends it until it starts streaming, or fails for good.
        let mut wait = Self::RETRY_AFTER;
        let mut tries = 1;
        let inner = loop {
            match self.inner.stream(request.clone()).await {
                Ok(inner) => break inner,
                Err(error)
                    if tries < Self::TRIES && Self::retryable(&error) =>
                {
                    tracing::debug!("Retrying a model request: {error}");
                    tokio::time::sleep(wait).await;
                    wait *= 2;
                    tries += 1;
                }
                Err(error) => return Err(error),
            }
        };

        // Counts the usage the final response reports.
        let state = (inner, self.usage.clone(), model);
        let events =
            stream::unfold(state, |(mut inner, usage, model)| async move {
                let event = inner.next().await?;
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
    use lexe_bot_agent::provider::{Message, Response, Stop};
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
                let down = "Unreachable".to_owned();
                return Err(ProviderError::Transport(down));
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
        let tap = Tap::new(flaky.clone(), cache, &provider, secrets);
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
            let inner = Arc::new(Flaky::default());
            Tap::new(inner, cache, &provider, secrets).cache_namespace()
        };
        assert_eq!(namespace([1; 32]), namespace([1; 32]));
        assert_ne!(namespace([1; 32]), namespace([2; 32]));
    }
}
