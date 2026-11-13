//! The inference tap: every model request goes through it. It picks a model
//! the provider serves, names the provider's prompt cache for the account,
//! counts the tokens each model used for `home/usage`, and sends prefills.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use lexe_bot_core::{
    api,
    ids::{ChatId, ModelId},
    keys::CacheSecret,
    log::Usage,
};
use lexe_byte_array::ByteArray;
use lexe_hex::hex;
use lexe_sha256::sha256;
use secrecy::ExposeSecret;

use crate::agent::{Completed, Completion, Provider, ProviderError};

/// Wraps the provider. See the module docs.
pub struct Tap {
    inner: Arc<dyn Provider>,
    /// The provider's prompt cache namespace: the account's alone.
    cache_key: String,
    models: Vec<ModelId>,
    default_model: ModelId,
    /// Each model's tokens since the last report.
    usage: Mutex<BTreeMap<ModelId, Usage>>,
    /// When each chat was last prefilled.
    prefilled: Mutex<BTreeMap<ChatId, Instant>>,
}

impl Tap {
    /// How long a prefill keeps the cache warm enough not to send another.
    const PREFILL_INTERVAL: Duration = Duration::from_secs(60);

    pub fn new(
        inner: Arc<dyn Provider>,
        cache: &CacheSecret,
        provider: &api::Provider,
    ) -> Self {
        Self {
            inner,
            cache_key: Self::cache_key(cache),
            models: provider.models.clone(),
            default_model: provider.default_model.clone(),
            usage: Mutex::new(BTreeMap::new()),
            prefilled: Mutex::new(BTreeMap::new()),
        }
    }

    /// The cache namespace: a hash of the cache secret, so that the
    /// provider sees no secret and no other account shares it.
    fn cache_key(cache: &CacheSecret) -> String {
        const DOMAIN: &[u8] = b"lexe.bot/cache-key/v1";
        let digest = sha256::digest_many(&[DOMAIN, cache.expose_secret()]);
        hex::encode(&digest.as_slice()[..16])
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
        for (model, usage) in usage {
            self.count(model, usage);
        }
    }

    /// Prefills the provider's cache with `request`, the chat's next, unless
    /// the chat was prefilled lately.
    pub async fn prefill(&self, chat: ChatId, request: Completion) {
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
        let request = Completion {
            max_tokens: Some(1),
            ..request
        };
        if let Err(error) = self.complete(request).await {
            tracing::debug!("Prefill failed: {error}");
        }
    }

    fn count(&self, model: ModelId, usage: Usage) {
        let mut counts = self.usage.lock().unwrap();
        let total = counts.entry(model).or_insert(Usage {
            input_tokens: 0,
            output_tokens: 0,
            cached_tokens: 0,
        });
        total.input_tokens += usage.input_tokens;
        total.output_tokens += usage.output_tokens;
        total.cached_tokens += usage.cached_tokens;
    }
}

#[async_trait]
impl Provider for Tap {
    async fn complete(
        &self,
        request: Completion,
    ) -> Result<Completed, ProviderError> {
        let model = self.model(Some(&request.model));
        let request = Completion {
            model: model.clone(),
            cache_key: Some(self.cache_key.clone()),
            ..request
        };
        let completed = self.inner.complete(request).await?;
        if let Some(usage) = completed.usage {
            self.count(model, usage);
        }
        Ok(completed)
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::keys::AgentSecret;
    use secrecy::Secret;

    use super::*;

    /// Answers each request with fixed usage, keeping what it was sent.
    #[derive(Default)]
    struct Recorder(Mutex<Vec<Completion>>);

    #[async_trait]
    impl Provider for Recorder {
        async fn complete(
            &self,
            request: Completion,
        ) -> Result<Completed, ProviderError> {
            self.0.lock().unwrap().push(request);
            let usage = Usage {
                input_tokens: 10,
                output_tokens: 2,
                cached_tokens: 8,
            };
            Ok(Completed { usage: Some(usage) })
        }
    }

    fn request(model: &str) -> Completion {
        Completion {
            model: ModelId::from(model),
            messages: Vec::new(),
            tools: Vec::new(),
            max_tokens: None,
            cache_key: None,
        }
    }

    #[tokio::test]
    async fn the_tap_picks_names_counts_and_prefills() {
        let recorder = Arc::new(Recorder::default());
        let provider = api::Provider {
            key: "key".to_owned(),
            models: vec![ModelId::from("glm-5.3"), ModelId::from("kimi-k3")],
            default_model: ModelId::from("glm-5.3"),
        };
        let cache =
            AgentSecret::new(Secret::new([1; 32])).derive_cache_secret();
        let tap = Tap::new(recorder.clone(), &cache, &provider);

        tap.complete(request("kimi-k3")).await.unwrap();
        tap.complete(request("no-such-model")).await.unwrap();
        let chat = ChatId::from_array([1; 16]);
        tap.prefill(chat, request("kimi-k3")).await;
        tap.prefill(chat, request("kimi-k3")).await;

        let sent = recorder.0.lock().unwrap().clone();
        let models =
            sent.iter().map(|r| r.model.0.as_str()).collect::<Vec<_>>();
        assert_eq!(models, ["kimi-k3", "glm-5.3", "kimi-k3"]);
        let key = Tap::cache_key(&cache);
        assert_eq!(key.len(), 32);
        assert!(sent.iter().all(|r| r.cache_key.as_ref() == Some(&key)));
        assert_eq!(sent[2].max_tokens, Some(1));

        let usage = tap.take_usage();
        assert_eq!(usage[&ModelId::from("kimi-k3")].input_tokens, 20);
        assert_eq!(usage[&ModelId::from("glm-5.3")].output_tokens, 2);
        assert!(tap.take_usage().is_empty());
        tap.restore_usage(usage.clone());
        assert_eq!(tap.take_usage(), usage);
    }
}
