//! The model provider: an OpenAI-style chat completions endpoint, sent the
//! conversation so far, which streams the model's response back.
//!
//! `lexebot` wraps a [`Provider`] to choose the model, set the cache key and
//! secret and count tokens, so the harness holds one as a trait object.

use std::{fmt, future, pin::Pin};

use async_trait::async_trait;
use futures_core::Stream;
use lexe_bot_core::{ids::ModelId, log::Usage};
use serde_json::{Map, Value};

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
}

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
    User {
        text: String,
    },
    /// What the model said. Its reasoning is never sent back.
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
pub struct ResponseStream(
    Pin<Box<dyn Stream<Item = Result<Event, ProviderError>> + Send>>,
);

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

/// Why a model call failed.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ProviderError {
    /// The endpoint couldn't be reached, or the connection broke.
    #[error("Transport: {0}")]
    Transport(String),
    /// The endpoint refused the request.
    #[error("Status {status}: {message}")]
    Status { status: u16, message: String },
    /// The model refused the request as longer than its context.
    #[error("Too long: {0}")]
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
    /// The response failed, or isn't one.
    #[error("Bad response: {0}")]
    Response(String),
}

impl ResponseStream {
    pub fn new<S>(events: S) -> Self
    where
        S: Stream<Item = Result<Event, ProviderError>> + Send + 'static,
    {
        Self(Box::pin(events))
    }

    /// The next piece; `None` after [`Event::Done`] or an error.
    pub async fn next(&mut self) -> Option<Result<Event, ProviderError>> {
        future::poll_fn(|cx| self.0.as_mut().poll_next(cx)).await
    }

    /// Reads the rest of the stream, for a caller that wants no deltas.
    pub async fn response(mut self) -> Result<Response, ProviderError> {
        while let Some(event) = self.next().await {
            if let Event::Done(response) = event? {
                return Ok(response);
            }
        }
        Err(ProviderError::Response("It ended early".to_owned()))
    }
}
