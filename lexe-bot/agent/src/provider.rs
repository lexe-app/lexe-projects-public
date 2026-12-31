//! The model provider: an OpenAI-style chat completions endpoint, sent the
//! conversation so far, which streams the model's response back.
//!
//! `lexebot` wraps a [`Provider`] to choose the model, set the cache key and
//! secret and count tokens, so the harness holds one as a trait object.

use std::{
    fmt, future,
    pin::Pin,
    sync::{Arc, OnceLock},
    time::Duration,
};

use async_trait::async_trait;
use futures_core::Stream;
use lexe_bot_core::{ids::ModelId, log::Usage};
use serde_json::{Map, Value};
use tokio::time::Instant;

pub mod openai;

/// A model behind a chat completions endpoint.
#[async_trait]
pub trait Provider: Send + Sync {
    /// Sends `request`, and returns its response as it streams. Dropping the
    /// stream cancels the request.
    async fn stream(
        &self,
        request: Request,
    ) -> Result<ResponseStream, ProviderError>;

    /// Sends a summary request. A route with restricted access can replace
    /// its transcript with the redacted message from `redact`.
    async fn stream_summary(
        &self,
        request: Request,
        _redact: &SummaryRedaction<'_>,
    ) -> Result<ResponseStream, ProviderError> {
        self.stream(request).await
    }
}

/// Renders the transcript again if any tool's content needs replacing.
pub type SummaryRedaction<'a> =
    dyn Fn(fn(&str) -> Option<&'static str>) -> Option<Message> + Sync + 'a;

/// A request for the model's next message.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub model: ModelId,
    pub messages: Vec<Message>,
    /// The tools' declarations, as the endpoint takes them.
    pub tools: Vec<Value>,
    /// Caps the response's tokens. One token sends the request only to
    /// fill the provider's cache with its prefix.
    pub max_tokens: Option<u32>,
    /// Groups requests that share a prefix in the provider's cache.
    pub cache_key: Option<String>,
    /// The provider's cache namespace, within the key's.
    pub cache_secret: Option<CacheSecret>,
    /// Set in the request's body over everything else, for what only some
    /// endpoints take, such as reasoning settings.
    pub params: Map<String, Value>,
}

/// What the provider derives a prompt cache's namespace from, with the
/// key's identity: only requests that carry the same one share a cache.
/// Tinfoil's `user_cache_secret`. Opaque, and not for logs.
#[derive(Clone, Eq, PartialEq)]
pub struct CacheSecret(pub String);

impl fmt::Debug for CacheSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CacheSecret(..)")
    }
}

/// A message of the conversation, as the model reads it.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    System {
        text: String,
    },
    /// The user's message: its text, then the images it shows the model.
    User {
        text: String,
        images: Vec<Image>,
    },
    /// What the model said. Its reasoning is never sent as part of it.
    Assistant {
        text: String,
        calls: Vec<ToolCall>,
    },
    /// The result of call `call`.
    Tool {
        call: String,
        text: String,
    },
}

/// An image a message shows the model, as sent. Its bytes are not for logs.
#[derive(Clone, PartialEq)]
pub struct Image {
    /// `image/jpeg`, `image/png`, `image/gif` or `image/webp`.
    pub media_type: &'static str,
    pub data: Arc<[u8]>,
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Image")
            .field("media_type", &self.media_type)
            .field("len", &self.data.len())
            .finish()
    }
}

/// A tool call the model made.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    /// The provider's id for the call, which its result names.
    pub id: String,
    pub name: String,
    /// The arguments, as the JSON text the model wrote.
    pub arguments: String,
}

/// A response as it streams: deltas, then the whole response.
pub struct ResponseStream {
    events: Pin<Box<dyn Stream<Item = Result<Event, ProviderError>> + Send>>,
    first_byte: FirstByte,
}

/// When a response's body began to come, as the provider that reads it notes
/// it. A copy reads it after the response is gone.
#[derive(Clone, Debug, Default)]
pub struct FirstByte(Arc<OnceLock<Instant>>);

/// A piece of a streaming response.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// More of the text.
    Text(String),
    /// More of the reasoning.
    Reasoning(String),
    /// More of the `index`th call's arguments. Its id and name come once,
    /// with the call's first piece.
    ToolCall {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments: String,
    },
    /// The response, whole. Nothing follows it.
    Done(Response),
}

/// A model's whole response.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    /// The model that answered.
    pub model: ModelId,
    pub text: String,
    pub reasoning: Option<String>,
    pub calls: Vec<ToolCall>,
    pub usage: Option<Usage>,
    pub stop: Stop,
}

/// Why a response ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Stop {
    /// The model finished its message.
    End,
    /// The model stopped to have its tool calls run.
    ToolCalls,
    /// The response hit its token limit, so its last part may be cut off.
    Length,
    /// Another reason, as the endpoint gave it.
    Other(String),
}

/// Why a model call failed. Its words are the user's, and its fields hold the
/// detail a developer needs, for logs.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ProviderError {
    /// No connection to the endpoint could be made.
    #[error("The model couldn't be reached. Try again.")]
    Unreachable(String),
    /// The connection broke.
    #[error("The model's connection broke. Try again.")]
    Transport(String),
    /// The response's answer didn't begin within this long of the request's
    /// send.
    #[error("The model didn't answer. Try again, or pick another model.")]
    FirstTimeout(Duration),
    /// The response said nothing for this long once its answer had begun.
    #[error("The model stopped answering. Try again, or pick another model.")]
    IdleTimeout(Duration),
    /// The endpoint refused the request.
    #[error("{}", Self::status_words(*.status, .message))]
    Status {
        status: u16,
        message: String,
        /// How long its `Retry-After` asked to wait before sending again.
        retry_after: Option<Duration>,
    },
    /// The model refused the request as longer than its context.
    #[error("This chat is too long for the model: {0}")]
    TooLong(String),
    /// The endpoint refused the key as at its cap, which a refill may lift,
    /// with the endpoint's words, which are for logs alone.
    #[error("The provider refused the key at its cap")]
    AtCap(String),
    /// The key is at its cap, and no refill lifts it.
    #[error(
        "The account is out of credit. The Credits page shows how to go on."
    )]
    NoCredit,
    /// The provider failed mid-response, with its message if it gave one.
    #[error("{}", Self::failed_words(.0.as_deref()))]
    Failed(Option<String>),
    /// The response ended before it was whole.
    #[error("The model's answer was cut off. Try again.")]
    EndedEarly,
    /// The response can't be read.
    #[error(
        "The model's answer couldn't be read. Try again, or pick another \
         model."
    )]
    Response(String),
    /// Tinfoil's enclave couldn't be checked, for this reason, so the
    /// request wasn't sent.
    #[error("Tinfoil's enclave couldn't be checked: {0}")]
    Unchecked(String),
}

impl ProviderError {
    /// The words for a refusal with `status`. Only a refusal of the request
    /// itself gives the endpoint's `message`.
    fn status_words(status: u16, message: &str) -> String {
        match status {
            300..=399 => format!(
                "The model couldn't be reached (redirect {status}). Try again."
            ),
            429 => "The model is busy. Try again in a moment, or pick another \
                    model."
                .to_owned(),
            500..=599 => format!(
                "The model's provider failed ({status}). Try again, or pick \
                 another model."
            ),
            _ => format!("The model refused the request ({status}): {message}"),
        }
    }

    /// The words for a failure mid-response, with the provider's `message`.
    fn failed_words(message: Option<&str>) -> String {
        match message {
            Some(message) => format!(
                "The model's provider failed ({message}). Try again, or pick \
                 another model."
            ),
            None => "The model's provider failed. Try again, or pick another \
                     model."
                .to_owned(),
        }
    }
}

impl ResponseStream {
    pub fn new<S>(events: S) -> Self
    where
        S: Stream<Item = Result<Event, ProviderError>> + Send + 'static,
    {
        Self {
            events: Box::pin(events),
            first_byte: FirstByte::default(),
        }
    }

    /// When its body's first byte came, which only a provider that reads
    /// the body notes.
    pub fn first_byte(&self) -> FirstByte {
        self.first_byte.clone()
    }

    /// The next piece; `None` after [`Event::Done`] or an error.
    pub async fn next(&mut self) -> Option<Result<Event, ProviderError>> {
        future::poll_fn(|cx| self.events.as_mut().poll_next(cx)).await
    }

    /// Reads the rest of the stream, for a caller that wants no deltas.
    pub async fn response(mut self) -> Result<Response, ProviderError> {
        while let Some(event) = self.next().await {
            if let Event::Done(response) = event? {
                return Ok(response);
            }
        }
        Err(ProviderError::EndedEarly)
    }
}

impl FirstByte {
    /// When it came, if it has.
    pub fn get(&self) -> Option<Instant> {
        self.0.get().copied()
    }

    /// Notes that it came now, unless it came before.
    fn note(&self) {
        self.0.get_or_init(Instant::now);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// A refusal blames the provider for its own failures, and else gives
    /// the endpoint's reason; a failure mid-response gives the provider's.
    #[test]
    fn failures_say_whose_they_are() {
        let words = |status| {
            let message = "Bad key".to_owned();
            let retry_after = None;
            ProviderError::Status {
                status,
                message,
                retry_after,
            }
            .to_string()
        };
        assert_eq!(
            words(307),
            "The model couldn't be reached (redirect 307). Try again."
        );
        assert_eq!(
            words(429),
            "The model is busy. Try again in a moment, or pick another model."
        );
        assert_eq!(
            words(503),
            "The model's provider failed (503). Try again, or pick another \
             model."
        );
        assert_eq!(words(400), "The model refused the request (400): Bad key");

        let failed = |message: Option<&str>| {
            ProviderError::Failed(message.map(str::to_owned)).to_string()
        };
        assert_eq!(
            failed(Some("Overloaded")),
            "The model's provider failed (Overloaded). Try again, or pick \
             another model."
        );
        assert_eq!(
            failed(None),
            "The model's provider failed. Try again, or pick another model."
        );
    }
}
