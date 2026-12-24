//! A client of an OpenAI-style chat completions endpoint, such as Tinfoil's,
//! streaming each response as server-sent events.
//!
//! What it allows for, from the endpoints it has been run against:
//!
//! - Reasoning streams as `reasoning` (GLM and Kimi on Tinfoil) or as
//!   `reasoning_content` (DeepSeek's and Moonshot's own APIs). No model it was
//!   run against needs its reasoning sent back, so no message has a field for
//!   it.
//! - Usage comes with every chunk, or once after the last; the last wins. The
//!   cached part of the input is `prompt_tokens_details.cached_tokens`, or
//!   DeepSeek's `prompt_cache_hit_tokens`, or Kimi's `cached_tokens`.
//! - A call's id and name come with its first piece, or with all of it at once,
//!   and the stop reason may come with its last piece.
//! - Chunks carry fields of the endpoint's own, such as Tinfoil's padding.
//! - A user message's images go after its text, as `image_url` parts that hold
//!   data URLs, which Tinfoil's models that see images take.

use std::{
    collections::{HashSet, VecDeque},
    error::Error as _,
    iter,
    net::IpAddr,
    pin::Pin,
    time::Duration,
};

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_core::Stream;
use futures_util::StreamExt;
use lexe_bot_core::{ids::ModelId, log::Usage};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use crate::{
    json,
    provider::{
        CacheSecret, Event, FirstByte, Image, Message, Provider, ProviderError,
        Request, Response, ResponseStream, Stop, ToolCall,
    },
};

/// A chat completions endpoint.
pub struct OpenAi {
    client: reqwest::Client,
    url: String,
    key: Option<SecretString>,
    /// [`Self::FIRST_TIMEOUT`], but in tests.
    first_timeout: Duration,
    /// [`Self::IDLE_TIMEOUT`], but in tests.
    idle_timeout: Duration,
}

impl OpenAi {
    /// How long a connection may take to open.
    const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
    /// How long a response's answer may take to begin: from the request's
    /// send until a chunk carries text, reasoning or a call, whatever else
    /// comes meanwhile, such as a chunk with only the role or a proxy's
    /// keep-alive. A model may think in silence for minutes.
    const FIRST_TIMEOUT: Duration = Duration::from_secs(300);
    /// How long a response may go quiet once its answer has begun: a model
    /// still answering sends its next chunk within seconds.
    const IDLE_TIMEOUT: Duration = Duration::from_secs(90);
    /// How much of an error body goes in the error.
    const MAX_ERROR_LEN: usize = 500;

    /// The endpoint under `base_url`, such as
    /// `https://inference.tinfoil.sh/v1`, with `key` as its bearer token.
    /// It follows no redirect, which would send the request's prompt and
    /// key on to wherever the endpoint names, in the clear if it says so.
    pub fn new(base_url: &str, key: Option<SecretString>) -> Self {
        let builder = reqwest::Client::builder()
            .connect_timeout(Self::CONNECT_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none());
        // A variable such as `HTTP_PROXY` would send a request for an
        // endpoint on this machine, prompt and key, through that proxy.
        let builder = match Self::on_loopback(base_url) {
            true => builder.no_proxy(),
            false => builder,
        };
        let client = builder
            .build()
            .expect("The client's TLS backend is built in");
        let base_url = base_url.trim_end_matches('/');
        let url = format!("{base_url}/chat/completions");
        Self {
            client,
            url,
            key,
            first_timeout: Self::FIRST_TIMEOUT,
            idle_timeout: Self::IDLE_TIMEOUT,
        }
    }

    /// Whether `base_url`'s host is this machine.
    fn on_loopback(base_url: &str) -> bool {
        let Ok(url) = reqwest::Url::parse(base_url) else {
            return false;
        };
        let host = url.host_str().unwrap_or_default();
        let ip = host.trim_start_matches('[').trim_end_matches(']');
        host == "localhost"
            || ip.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }

    /// The request's body.
    fn body(request: &Request) -> Value {
        let messages = request
            .messages
            .iter()
            .map(Self::message)
            .collect::<Vec<_>>();
        let mut body = Map::new();
        body.insert("model".to_owned(), json!(request.model.0));
        body.insert("messages".to_owned(), json!(messages));
        body.insert("stream".to_owned(), json!(true));
        body.insert(
            "stream_options".to_owned(),
            json!({ "include_usage": true }),
        );
        if !request.tools.is_empty() {
            body.insert("tools".to_owned(), json!(request.tools));
        }
        if let Some(max_tokens) = request.max_tokens {
            body.insert("max_tokens".to_owned(), json!(max_tokens));
        }
        if let Some(cache_key) = &request.cache_key {
            body.insert("prompt_cache_key".to_owned(), json!(cache_key));
        }
        if let Some(CacheSecret(secret)) = &request.cache_secret {
            body.insert("user_cache_secret".to_owned(), json!(secret));
        }
        body.extend(request.params.clone());
        Value::Object(body)
    }

    /// A message, as the endpoint takes it.
    fn message(message: &Message) -> Value {
        match message {
            Message::System { text } =>
                json!({ "role": "system", "content": text }),
            Message::User { text, images } if images.is_empty() =>
                json!({ "role": "user", "content": text }),
            Message::User { text, images } => {
                let text = json!({ "type": "text", "text": text });
                let images = images.iter().map(|image| {
                    let url = Self::data_url(image);
                    json!({ "type": "image_url", "image_url": { "url": url } })
                });
                let content =
                    iter::once(text).chain(images).collect::<Vec<_>>();
                json!({ "role": "user", "content": content })
            }
            Message::Assistant { text, calls } if calls.is_empty() =>
                json!({ "role": "assistant", "content": text }),
            Message::Assistant { text, calls } => {
                let calls = calls
                    .iter()
                    .map(|call| {
                        json!({
                            "id": call.id,
                            "type": "function",
                            "function": {
                                "name": call.name,
                                "arguments": call.arguments,
                            },
                        })
                    })
                    .collect::<Vec<_>>();
                json!({
                    "role": "assistant",
                    "content": text,
                    "tool_calls": calls,
                })
            }
            Message::Tool { call, text } => json!({
                "role": "tool",
                "tool_call_id": call,
                "content": text,
            }),
        }
    }

    /// `image` as a data URL.
    fn data_url(image: &Image) -> String {
        let (media_type, data) =
            (image.media_type, STANDARD.encode(&image.data));
        format!("data:{media_type};base64,{data}")
    }

    /// What a response of `status` with `body` refuses, asking to wait
    /// `retry_after` before sending again. vLLM, which serves the models on
    /// Tinfoil, says when a request is longer than the model's context.
    /// Tinfoil refuses a key at its cap with 429 `insufficient_quota`, and
    /// its other 429s are rate limits. lexerouter's fake Tinfoil refuses it
    /// with 402.
    fn refusal(
        status: u16,
        body: &str,
        retry_after: Option<Duration>,
    ) -> ProviderError {
        // Its body may name where it redirects to.
        if (300..400).contains(&status) {
            let message = "A redirect, which isn't followed".to_owned();
            return ProviderError::Status {
                status,
                message,
                retry_after,
            };
        }
        let message = Self::error_message(body);
        if status == 400 && message.contains("maximum context length") {
            return ProviderError::TooLong(message);
        }
        let at_cap = match status {
            402 => true,
            429 => Self::is_quota(body),
            _ => false,
        };
        if at_cap {
            return ProviderError::AtCap(message);
        }
        ProviderError::Status {
            status,
            message,
            retry_after,
        }
    }

    /// How long a refusal's `Retry-After` asks to wait, if it says so in
    /// seconds.
    fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
        let value = headers.get(reqwest::header::RETRY_AFTER)?;
        let secs = value.to_str().ok()?.trim().parse().ok()?;
        Some(Duration::from_secs(secs))
    }

    /// Whether an error body's code or type is `insufficient_quota`.
    fn is_quota(body: &str) -> bool {
        let Ok(json) = serde_json::from_str::<Value>(body) else {
            return false;
        };
        let error = &json["error"];
        ["code", "type"]
            .into_iter()
            .any(|field| error[field] == "insufficient_quota")
    }

    /// The message of an error body: OpenAI's `{ error: { message } }`, or the
    /// body itself, shortened.
    fn error_message(body: &str) -> String {
        let json = serde_json::from_str::<Value>(body).ok();
        let error = json.as_ref().map(|json| json.get("error").unwrap_or(json));
        let message = error.and_then(Self::message_in).unwrap_or(body);
        Self::shorten(message)
    }

    /// The message in an error object: its `message`, or the error itself.
    fn message_in(error: &Value) -> Option<&str> {
        let message = error.get("message").and_then(Value::as_str);
        message.or_else(|| error.as_str())
    }

    /// `message`, trimmed and cut at [`Self::MAX_ERROR_LEN`] characters. An
    /// endpoint may echo a request's image, so each data URL in it is cut to
    /// `data:…`, keeping the image out of errors and logs.
    fn shorten(message: &str) -> String {
        let message = Self::without_data_urls(message.trim());
        match message.char_indices().nth(Self::MAX_ERROR_LEN) {
            Some((end, _)) => {
                let kept = &message[..end];
                format!("{kept}…")
            }
            None => message,
        }
    }

    /// `text` with what follows each `data:` cut to `…`, up to the first
    /// character a data URL can't hold.
    fn without_data_urls(text: &str) -> String {
        const SCHEME: &str = "data:";
        let in_url =
            |c: char| c.is_ascii_alphanumeric() || "+/=;,.-_%".contains(c);
        let mut kept = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(at) = rest.find(SCHEME) {
            let (before, url) = rest.split_at(at + SCHEME.len());
            let end = url.find(|c| !in_url(c)).unwrap_or(url.len());
            kept.push_str(before);
            if end > 0 {
                kept.push('…');
            }
            rest = &url[end..];
        }
        kept.push_str(rest);
        kept
    }

    /// Why a request couldn't be sent: no connection was made, or the one
    /// made broke.
    fn send_error(e: reqwest::Error) -> ProviderError {
        match e.is_connect() {
            true => ProviderError::Unreachable(Self::detail(e)),
            false => ProviderError::Transport(Self::detail(e)),
        }
    }

    /// `e` and its causes, such as a refused connection, which reqwest's own
    /// words leave out, but not its URL.
    fn detail(e: reqwest::Error) -> String {
        let e = e.without_url();
        let causes = iter::successors(e.source(), |&cause| cause.source());
        causes.fold(e.to_string(), |detail, cause| format!("{detail}: {cause}"))
    }
}

#[async_trait]
impl Provider for OpenAi {
    async fn stream(
        &self,
        request: Request,
    ) -> Result<ResponseStream, ProviderError> {
        let body =
            serde_json::to_vec(&Self::body(&request)).expect("Serializes");
        let mut http = self
            .client
            .post(&self.url)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body);
        if let Some(key) = &self.key {
            http = http.bearer_auth(key.expose_secret());
        }
        let deadline = Instant::now() + self.first_timeout;
        let sent = tokio::time::timeout_at(deadline, http.send()).await;
        let response = sent
            .map_err(|_| ProviderError::FirstTimeout(self.first_timeout))?
            .map_err(Self::send_error)?;

        let status = response.status();
        if !status.is_success() {
            let retry_after = Self::retry_after(response.headers());
            let body = tokio::time::timeout_at(deadline, response.text()).await;
            let body = body.ok().and_then(Result::ok).unwrap_or_default();
            return Err(Self::refusal(status.as_u16(), &body, retry_after));
        }

        let bytes = response.bytes_stream();
        Ok(Reading::new(bytes, request.model, self, deadline).stream())
    }
}

/// A response being read: its bytes, and the events parsed from them.
struct Reading<S> {
    bytes: Pin<Box<S>>,
    parser: Parser,
    events: VecDeque<Event>,
    /// Set once the response is whole or has failed.
    done: bool,
    /// When the answer must have begun by: [`OpenAi::FIRST_TIMEOUT`] after
    /// the request's send. `None` once a chunk has carried some of it, after
    /// which each read may wait `idle_timeout`.
    deadline: Option<Instant>,
    first_timeout: Duration,
    idle_timeout: Duration,
    first_byte: FirstByte,
}

impl<S, B> Reading<S>
where
    S: Stream<Item = Result<B, reqwest::Error>> + Send + 'static,
    B: AsRef<[u8]> + 'static,
{
    /// The response `bytes` bring to a request for `model` that `openai`
    /// sent, whose answer must begin by `deadline`.
    fn new(
        bytes: S,
        model: ModelId,
        openai: &OpenAi,
        deadline: Instant,
    ) -> Self {
        Self {
            bytes: Box::pin(bytes),
            parser: Parser::new(model),
            events: VecDeque::new(),
            done: false,
            deadline: Some(deadline),
            first_timeout: openai.first_timeout,
            idle_timeout: openai.idle_timeout,
            first_byte: FirstByte::default(),
        }
    }

    fn stream(self) -> ResponseStream {
        let first_byte = self.first_byte.clone();
        let events = futures_util::stream::unfold(self, Self::next);
        ResponseStream {
            first_byte,
            ..ResponseStream::new(events)
        }
    }

    async fn next(mut self) -> Option<(Result<Event, ProviderError>, Self)> {
        loop {
            if let Some(event) = self.events.pop_front() {
                return Some((Ok(event), self));
            }
            if self.done {
                return None;
            }
            let by = self
                .deadline
                .unwrap_or_else(|| Instant::now() + self.idle_timeout);
            let read = tokio::time::timeout_at(by, self.bytes.next());
            let parsed = match read.await {
                Ok(Some(Ok(bytes))) => {
                    if !bytes.as_ref().is_empty() {
                        self.first_byte.note();
                    }
                    self.parser.push(bytes.as_ref())
                }
                Ok(Some(Err(e))) =>
                    Err(ProviderError::Transport(OpenAi::detail(e))),
                Ok(None) => self.parser.end(),
                Err(_) => Err(match self.deadline {
                    Some(_) => ProviderError::FirstTimeout(self.first_timeout),
                    None => ProviderError::IdleTimeout(self.idle_timeout),
                }),
            };
            match parsed {
                Ok(events) => {
                    // A chunk with only the role makes no event, so the
                    // answer has begun only once one carries some of it.
                    if !events.is_empty() {
                        self.deadline = None;
                    }
                    self.events.extend(events);
                }
                Err(e) => {
                    self.done = true;
                    return Some((Err(e), self));
                }
            }
            self.done |= self.parser.is_done();
        }
    }
}

// --- Parsing --- //

/// Turns a response's bytes, as server-sent events, into [`Event`]s.
struct Parser {
    /// Bytes of a line not yet ended.
    line: Vec<u8>,
    /// The data of the event being read.
    data: String,
    /// The response being built; `None` once it is whole.
    response: Option<Assembler>,
}

/// A response being built from its chunks.
struct Assembler {
    model: ModelId,
    text: String,
    reasoning: String,
    calls: Vec<ToolCall>,
    usage: Option<Usage>,
    stop: Option<Stop>,
}

impl Parser {
    fn new(model: ModelId) -> Self {
        Self {
            line: Vec::new(),
            data: String::new(),
            response: Some(Assembler::new(model)),
        }
    }

    /// Whether the response is whole.
    fn is_done(&self) -> bool {
        self.response.is_none()
    }

    /// The events in `bytes`, the response's next bytes.
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<Event>, ProviderError> {
        let mut events = Vec::new();
        for &byte in bytes {
            if byte != b'\n' {
                self.line.push(byte);
                continue;
            }
            let line = std::mem::take(&mut self.line);
            self.line(&line, &mut events)?;
        }
        Ok(events)
    }

    /// The events left once the response has ended: the whole response, if
    /// it was complete.
    fn end(&mut self) -> Result<Vec<Event>, ProviderError> {
        let mut events = Vec::new();
        let line = std::mem::take(&mut self.line);
        self.line(&line, &mut events)?;
        self.line(b"", &mut events)?;
        match self.response.take() {
            Some(response) if response.stop.is_some() =>
                events.push(Event::Done(response.finish())),
            Some(_) => return Err(ProviderError::EndedEarly),
            None => (),
        }
        Ok(events)
    }

    /// Reads one line of the event stream. A blank line ends an event.
    fn line(
        &mut self,
        line: &[u8],
        events: &mut Vec<Event>,
    ) -> Result<(), ProviderError> {
        let line = String::from_utf8_lossy(line);
        let line = line.strip_suffix('\r').unwrap_or(&line);
        if line.is_empty() {
            let data = std::mem::take(&mut self.data);
            return self.event(&data, events);
        }
        // Comments, which start with a colon, and other fields are ignored.
        if let Some(data) = line.strip_prefix("data:") {
            let data = data.strip_prefix(' ').unwrap_or(data);
            if !self.data.is_empty() {
                self.data.push('\n');
            }
            self.data.push_str(data);
        }
        Ok(())
    }

    /// Reads one event's data: a chunk of the response, or its end.
    fn event(
        &mut self,
        data: &str,
        events: &mut Vec<Event>,
    ) -> Result<(), ProviderError> {
        let Some(response) = &mut self.response else {
            return Ok(());
        };
        match data {
            "" => Ok(()),
            "[DONE]" => {
                let response = self.response.take().expect("Checked above");
                if response.stop.is_none() {
                    return Err(ProviderError::EndedEarly);
                }
                events.push(Event::Done(response.finish()));
                Ok(())
            }
            chunk => response.chunk(chunk, events),
        }
    }
}

impl Assembler {
    fn new(model: ModelId) -> Self {
        Self {
            model,
            text: String::new(),
            reasoning: String::new(),
            calls: Vec::new(),
            usage: None,
            stop: None,
        }
    }

    /// Adds a chunk, as JSON text, and the deltas it carries to `events`.
    fn chunk(
        &mut self,
        chunk: &str,
        events: &mut Vec<Event>,
    ) -> Result<(), ProviderError> {
        let chunk = serde_json::from_str::<Chunk>(chunk).map_err(|e| {
            let why = json::error(&e);
            ProviderError::Response(format!("A chunk doesn't parse: {why}"))
        })?;
        if let Some(error) = chunk.error {
            let message = OpenAi::message_in(&error).map(OpenAi::shorten);
            let message = message.filter(|message| !message.is_empty());
            return Err(ProviderError::Failed(message));
        }
        if let Some(usage) = chunk.usage {
            self.usage = Some(usage.into());
        }
        // Only one choice is asked for.
        let Some(choice) = chunk.choices.into_iter().flatten().next() else {
            return Ok(());
        };

        let delta = choice.delta.unwrap_or_default();
        if let Some(text) = delta.content.filter(|text| !text.is_empty()) {
            self.text.push_str(&text);
            events.push(Event::Text(text));
        }
        let reasoning = delta.reasoning.or(delta.reasoning_content);
        if let Some(reasoning) = reasoning.filter(|text| !text.is_empty()) {
            self.reasoning.push_str(&reasoning);
            events.push(Event::Reasoning(reasoning));
        }
        let calls = delta.tool_calls.into_iter().flatten().enumerate();
        for (position, call) in calls {
            events.push(self.call(call.index.unwrap_or(position), call)?);
        }

        if let Some(reason) = choice.finish_reason {
            self.stop = Some(match reason.as_str() {
                "stop" => Stop::End,
                "tool_calls" => Stop::ToolCalls,
                "length" => Stop::Length,
                _ => Stop::Other(reason),
            });
        }
        Ok(())
    }

    /// Adds a piece of the `index`th call.
    fn call(
        &mut self,
        index: usize,
        delta: CallDelta,
    ) -> Result<Event, ProviderError> {
        if index > self.calls.len() {
            let msg = format!("Call {index} came before the calls before it");
            return Err(ProviderError::Response(msg));
        }
        if index == self.calls.len() {
            self.calls.push(ToolCall {
                id: String::new(),
                name: String::new(),
                arguments: String::new(),
            });
        }
        let call = &mut self.calls[index];
        let function = delta.function.unwrap_or_default();
        // Some endpoints repeat the id and name with every piece.
        let id = delta.id.filter(|id| !id.is_empty() && call.id.is_empty());
        let name = function
            .name
            .filter(|name| !name.is_empty() && call.name.is_empty());
        let arguments = function.arguments.unwrap_or_default();
        if let Some(id) = &id {
            call.id.clone_from(id);
        }
        if let Some(name) = &name {
            call.name.clone_from(name);
        }
        call.arguments.push_str(&arguments);
        Ok(Event::ToolCall {
            index,
            id,
            name,
            arguments,
        })
    }

    /// The whole response. A call with no id, or with the id of a call
    /// before it, gets one of its own, so that each names its result alone.
    fn finish(self) -> Response {
        let mut ids = HashSet::new();
        let calls = self
            .calls
            .into_iter()
            .enumerate()
            .map(|(index, mut call)| {
                if call.id.is_empty() || ids.contains(&call.id) {
                    call.id = format!("call_{index}");
                    while ids.contains(&call.id) {
                        call.id.push('_');
                    }
                }
                ids.insert(call.id.clone());
                call
            })
            .collect();
        Response {
            model: self.model,
            text: self.text,
            reasoning: (!self.reasoning.is_empty()).then_some(self.reasoning),
            calls,
            usage: self.usage,
            stop: self.stop.expect("A whole response has a stop reason"),
        }
    }
}

/// A chunk of a streaming response, of which only what is read is named.
#[derive(Deserialize)]
struct Chunk {
    choices: Option<Vec<Choice>>,
    usage: Option<WireUsage>,
    error: Option<Value>,
}

#[derive(Deserialize)]
struct Choice {
    delta: Option<Delta>,
    finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
struct Delta {
    content: Option<String>,
    reasoning: Option<String>,
    reasoning_content: Option<String>,
    tool_calls: Option<Vec<CallDelta>>,
}

#[derive(Deserialize)]
struct CallDelta {
    index: Option<usize>,
    id: Option<String>,
    function: Option<FunctionDelta>,
}

#[derive(Default, Deserialize)]
struct FunctionDelta {
    name: Option<String>,
    arguments: Option<String>,
}

#[derive(Deserialize)]
struct WireUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
    prompt_tokens_details: Option<PromptDetails>,
    /// DeepSeek's.
    prompt_cache_hit_tokens: Option<u64>,
    /// Kimi's.
    cached_tokens: Option<u64>,
}

#[derive(Deserialize)]
struct PromptDetails {
    cached_tokens: Option<u64>,
}

impl From<WireUsage> for Usage {
    fn from(usage: WireUsage) -> Self {
        let cached = usage
            .prompt_tokens_details
            .and_then(|details| details.cached_tokens)
            .or(usage.prompt_cache_hit_tokens)
            .or(usage.cached_tokens);
        Self {
            input_tokens: usage.prompt_tokens,
            output_tokens: usage.completion_tokens,
            cached_tokens: cached.unwrap_or(0),
        }
    }
}

#[cfg(test)]
mod test {
    use std::sync::Arc;

    use futures_util::stream::{self, BoxStream};

    use super::*;
    use crate::test_utils::endpoint::Reply;

    #[test]
    fn loopback_endpoints_are_this_machine() {
        let on_loopback = [
            "http://127.0.0.1:7445/v1",
            "http://127.1.2.3/v1",
            "http://[::1]:8080/v1",
            "http://localhost:3000",
        ];
        for url in on_loopback {
            assert!(OpenAi::on_loopback(url), "{url}");
        }
        let elsewhere = [
            "https://inference.tinfoil.sh/v1",
            "http://10.0.0.1/v1",
            "http://localhost.example/v1",
            "not a url",
        ];
        for url in elsewhere {
            assert!(!OpenAi::on_loopback(url), "{url}");
        }
    }

    /// Reads `sse` in pieces of `size` bytes, returning its events.
    fn parse(sse: &str, model: &str, size: usize) -> Vec<Event> {
        let mut parser = Parser::new(ModelId::from(model));
        let mut events = Vec::new();
        for piece in sse.as_bytes().chunks(size) {
            events.extend(parser.push(piece).unwrap());
        }
        events.extend(parser.end().unwrap());
        assert!(parser.is_done());
        events
    }

    /// Reads `sse` in pieces of every size from one byte up, checking that
    /// they all agree, and returns the response.
    fn response(sse: &str, model: &str) -> Response {
        let whole = parse(sse, model, sse.len());
        for size in [1, 2, 7, 64, 1000] {
            let pieces = parse(sse, model, size);
            // Deltas may be split differently, but never the response.
            assert_eq!(pieces.last(), whole.last(), "In pieces of {size}");
        }
        match whole.last() {
            Some(Event::Done(response)) => response.clone(),
            other => panic!("Not done: {other:?}"),
        }
    }

    /// The text of the deltas of each kind.
    fn deltas(events: &[Event]) -> (String, String, String) {
        let (mut text, mut reasoning, mut arguments) =
            (String::new(), String::new(), String::new());
        for event in events {
            match event {
                Event::Text(delta) => text.push_str(delta),
                Event::Reasoning(delta) => reasoning.push_str(delta),
                Event::ToolCall { arguments: a, .. } => arguments.push_str(a),
                Event::Done(_) => (),
            }
        }
        (text, reasoning, arguments)
    }

    fn read_call(id: &str) -> ToolCall {
        ToolCall {
            id: id.to_owned(),
            name: "read".to_owned(),
            arguments: "{\"path\": \"notes.txt\"}".to_owned(),
        }
    }

    fn usage(input: u64, output: u64) -> Option<Usage> {
        Some(Usage {
            input_tokens: input,
            output_tokens: output,
            cached_tokens: 0,
        })
    }

    fn request() -> Request {
        Request {
            model: ModelId::from("glm-5-3"),
            messages: vec![Message::User {
                text: "Hi".to_owned(),
                images: Vec::new(),
            }],
            tools: Vec::new(),
            max_tokens: None,
            cache_key: None,
            cache_secret: None,
            params: Map::new(),
        }
    }

    /// Responses recorded from Tinfoil, to a request with one tool and then
    /// to the same request with the call's result.
    #[test]
    fn recorded_responses_parse() {
        let deepseek = "deepseek-v4-1-flash";
        let call = include_str!("testdata/deepseek-v4-1-flash-call.sse");
        let response = response(call, deepseek);
        assert_eq!(response.model, ModelId::from(deepseek));
        assert_eq!(
            response.calls,
            [read_call("chatcmpl-tool-9de67e961722df08")]
        );
        assert_eq!(response.stop, Stop::ToolCalls);
        assert_eq!((response.text.as_str(), response.reasoning), ("", None));
        assert_eq!(response.usage, usage(321, 39));
        let events = parse(call, deepseek, 5);
        assert!(matches!(
            &events[0],
            Event::ToolCall { index: 0, id: Some(_), name: Some(name), .. }
                if name == "read",
        ));
        assert_eq!(deltas(&events).2, read_call("").arguments);

        let text = include_str!("testdata/deepseek-v4-1-flash-text.sse");
        let response = self::response(text, deepseek);
        assert_eq!(response.text, "notes.txt says: \"Buy oat milk.\"");
        assert_eq!(response.stop, Stop::End);
        assert!(response.calls.is_empty());

        // GLM reasons, as `reasoning`, and its stop reason comes with the
        // call's last piece.
        let glm = "glm-5-3";
        let call = include_str!("testdata/glm-5-3-call.sse");
        let response = self::response(call, glm);
        assert_eq!(
            response.calls,
            [read_call("chatcmpl-tool-aa3dc13dd3a35ac4")]
        );
        let reasoning = response.reasoning.unwrap();
        assert!(reasoning.starts_with("The user wants me to read"));
        assert_eq!(deltas(&parse(call, glm, 9)).1, reasoning);
        assert_eq!(response.usage, usage(188, 46));

        // Its reasoning goes on after its text has started.
        let text = include_str!("testdata/glm-5-3-text.sse");
        let response = self::response(text, glm);
        assert_eq!(response.text, "notes.txt says: **Buy oat milk.**");
        assert!(response.reasoning.unwrap().ends_with("Simple answer."));

        // Kimi sends a call whole, after its reasoning.
        let kimi = "kimi-k3-1-pro";
        let call = include_str!("testdata/kimi-k3-1-pro-call.sse");
        let response = self::response(call, kimi);
        assert_eq!(
            response.calls,
            [read_call("chatcmpl-tool-aa559ebdd76b4355")]
        );
        assert!(response.reasoning.is_some());
        let text = include_str!("testdata/kimi-k3-1-pro-text.sse");
        let response = self::response(text, kimi);
        assert_eq!(response.text, "notes.txt says: “Buy oat milk.”");
    }

    #[test]
    fn usage_reads_each_endpoints_cache_fields() {
        let usage = |json: &str| {
            Usage::from(serde_json::from_str::<WireUsage>(json).unwrap())
                .cached_tokens
        };
        let openai = r#"{"prompt_tokens":9,"completion_tokens":1,
            "prompt_tokens_details":{"cached_tokens":4}}"#;
        assert_eq!(usage(openai), 4);
        let deepseek = r#"{"prompt_tokens":9,"completion_tokens":1,
            "prompt_cache_hit_tokens":5}"#;
        assert_eq!(usage(deepseek), 5);
        let kimi = r#"{"prompt_tokens":9,"completion_tokens":1,
            "cached_tokens":6,"prompt_tokens_details":null}"#;
        assert_eq!(usage(kimi), 6);
    }

    #[test]
    fn a_broken_response_fails() {
        let model = || ModelId::from("m");
        let chunk = |data: &str| format!("data: {data}\n\n");

        // An error mid-stream, with a message and without.
        let mut parser = Parser::new(model());
        let error = chunk(r#"{"error":{"message":"Overloaded"}}"#);
        assert_eq!(
            parser.push(error.as_bytes()),
            Err(ProviderError::Failed(Some("Overloaded".to_owned()))),
        );
        let mut parser = Parser::new(model());
        let error = chunk(r#"{"error":{"code":500}}"#);
        assert_eq!(
            parser.push(error.as_bytes()),
            Err(ProviderError::Failed(None)),
        );

        // An end with no stop reason, by `[DONE]` or the stream's end.
        let text = chunk(r#"{"choices":[{"delta":{"content":"Hi"}}]}"#);
        let mut parser = Parser::new(model());
        let done = format!("{text}{}", chunk("[DONE]"));
        assert_eq!(
            parser.push(done.as_bytes()),
            Err(ProviderError::EndedEarly)
        );
        let mut parser = Parser::new(model());
        assert_eq!(parser.push(text.as_bytes()).unwrap().len(), 1);
        assert_eq!(parser.end(), Err(ProviderError::EndedEarly));

        // A second call before the first.
        let mut parser = Parser::new(model());
        let call =
            chunk(r#"{"choices":[{"delta":{"tool_calls":[{"index":1}]}}]}"#);
        assert!(parser.push(call.as_bytes()).is_err());
    }

    /// A chunk that doesn't parse fails without quoting what it holds,
    /// which may be the model's text.
    #[test]
    fn a_chunk_that_doesnt_parse_isnt_quoted() {
        let mut parser = Parser::new(ModelId::from("m"));
        let chunk = "data: {\"choices\":\"marker-5b1c\"}\n\n";
        let error = parser.push(chunk.as_bytes()).unwrap_err();
        assert!(matches!(error, ProviderError::Response(_)), "{error:?}");
        assert!(!format!("{error:?}").contains("marker-5b1c"), "{error:?}");
    }

    /// Each target model's refusal of a request longer than its context,
    /// recorded from Tinfoil, is read as such.
    #[test]
    fn a_request_too_long_is_refused_as_such() {
        let refusals = [
            include_str!("testdata/deepseek-v4-1-flash-too-long.json"),
            include_str!("testdata/glm-5-3-too-long.json"),
            include_str!("testdata/kimi-k3-1-pro-too-long.json"),
        ];
        for body in refusals {
            let refusal = OpenAi::refusal(400, body, None);
            let ProviderError::TooLong(message) = refusal else {
                panic!("Not too long: {refusal:?}");
            };
            let start = "This model's maximum context length";
            assert!(message.starts_with(start), "{message}");
        }
        let body = r#"{"error":{"message":"No"}}"#;
        let other = OpenAi::refusal(400, body, None);
        assert!(matches!(other, ProviderError::Status { status: 400, .. }));
    }

    /// A key at its cap, as Tinfoil and lexerouter's fake Tinfoil refuse
    /// it, and a rate limit, which isn't one.
    #[test]
    fn a_key_at_its_cap_is_refused_as_such() {
        let body = r#"{"error":{"message":"Key is over its limit"}}"#;
        let refusal = OpenAi::refusal(402, body, None);
        assert_eq!(
            refusal,
            ProviderError::AtCap("Key is over its limit".into())
        );

        let refused = |reply| match reply {
            Reply::Status(status, body) => OpenAi::refusal(status, &body, None),
            reply => panic!("Not a refusal: {reply:?}"),
        };
        let message = "Spend limit reached for this API key.";
        let at_cap = ProviderError::AtCap(message.into());
        assert_eq!(refused(Reply::at_cap()), at_cap);
        let rate_limited = refused(Reply::rate_limited());
        assert!(matches!(
            rate_limited,
            ProviderError::Status { status: 429, .. }
        ));
    }

    /// Calls with no id, or with the id of a call before them, get ids of
    /// their own.
    #[test]
    fn each_call_gets_an_id_of_its_own() {
        let mut parser = Parser::new(ModelId::from("m"));
        let call = |index: usize, id: &str| {
            format!(
                "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\
                 \"index\":{index},\"id\":\"{id}\",\"function\":\
                 {{\"name\":\"read\",\"arguments\":\"{{}}\"}}}}]}}}}]}}\n\n"
            )
        };
        let sse = [
            call(0, "x"),
            call(1, "x"),
            call(2, "call_1"),
            call(3, ""),
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\
             \"tool_calls\"}]}\n\ndata: [DONE]\n\n"
                .to_owned(),
        ]
        .concat();
        let events = parser.push(sse.as_bytes()).unwrap();
        let Some(Event::Done(response)) = events.last() else {
            panic!("Not done: {events:?}");
        };
        let ids = response.calls.iter().map(|call| call.id.as_str());
        assert_eq!(
            ids.collect::<Vec<_>>(),
            ["x", "call_1", "call_2", "call_3"]
        );
    }

    #[test]
    fn a_call_without_an_id_gets_one() {
        let mut parser = Parser::new(ModelId::from("m"));
        let sse = concat!(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"function":"#,
            r#"{"name":"list","arguments":"{}"}}]},"finish_reason":"#,
            r#""tool_calls"}]}"#,
            "\r\n\r\n: a comment\n\ndata: [DONE]\n\n",
        );
        let events = parser.push(sse.as_bytes()).unwrap();
        let Some(Event::Done(response)) = events.last() else {
            panic!("Not done: {events:?}");
        };
        assert_eq!(response.calls[0].id, "call_0");
        assert_eq!(response.calls[0].name, "list");
    }

    #[test]
    fn the_body_has_the_request() {
        let calls = vec![read_call("c1")];
        let request = Request {
            model: ModelId::from("glm-5-3"),
            messages: vec![
                Message::System {
                    text: "Be brief.".to_owned(),
                },
                Message::User {
                    text: "Hi".to_owned(),
                    images: Vec::new(),
                },
                Message::Assistant {
                    text: String::new(),
                    calls,
                },
                Message::Tool {
                    call: "c1".to_owned(),
                    text: "Buy oat milk.".to_owned(),
                },
                Message::Assistant {
                    text: "Done".to_owned(),
                    calls: Vec::new(),
                },
                Message::User {
                    text: "And this?".to_owned(),
                    images: vec![Image {
                        media_type: "image/png",
                        data: Arc::from(&b"PNG"[..]),
                    }],
                },
            ],
            tools: vec![json!({ "type": "function" })],
            max_tokens: Some(1),
            cache_key: Some("chat".to_owned()),
            cache_secret: Some(CacheSecret("ab".repeat(32))),
            params: Map::from_iter([("temperature".to_owned(), json!(0))]),
        };
        assert_eq!(
            OpenAi::body(&request),
            json!({
                "model": "glm-5-3",
                "messages": [
                    { "role": "system", "content": "Be brief." },
                    { "role": "user", "content": "Hi" },
                    {
                        "role": "assistant",
                        "content": "",
                        "tool_calls": [{
                            "id": "c1",
                            "type": "function",
                            "function": {
                                "name": "read",
                                "arguments": "{\"path\": \"notes.txt\"}",
                            },
                        }],
                    },
                    {
                        "role": "tool",
                        "tool_call_id": "c1",
                        "content": "Buy oat milk.",
                    },
                    { "role": "assistant", "content": "Done" },
                    {
                        "role": "user",
                        "content": [
                            { "type": "text", "text": "And this?" },
                            {
                                "type": "image_url",
                                "image_url": {
                                    "url": "data:image/png;base64,UE5H",
                                },
                            },
                        ],
                    },
                ],
                "stream": true,
                "stream_options": { "include_usage": true },
                "tools": [{ "type": "function" }],
                "max_tokens": 1,
                "prompt_cache_key": "chat",
                "user_cache_secret": "ab".repeat(32),
                "temperature": 0,
            })
        );
    }

    #[test]
    fn error_messages_are_read_from_the_body() {
        let body = r#"{"error":{"message":"Model not found","code":404}}"#;
        assert_eq!(OpenAi::error_message(body), "Model not found");
        assert_eq!(OpenAi::error_message(r#"{"error":"Bad key"}"#), "Bad key");
        assert_eq!(OpenAi::error_message(" Bad gateway\n"), "Bad gateway");
        let long = "x".repeat(OpenAi::MAX_ERROR_LEN + 10);
        assert_eq!(
            OpenAi::error_message(&long).chars().count(),
            OpenAi::MAX_ERROR_LEN + 1
        );

        // An echoed image is cut out, here and mid-stream.
        let echo = format!(
            "Bad image_url 'data:image/png;base64,{}' in metadata: x",
            "iVBORw0KGgo+/=".repeat(1000),
        );
        let body = json!({ "error": { "message": echo } }).to_string();
        let expected = "Bad image_url 'data:…' in metadata: x";
        assert_eq!(OpenAi::error_message(&body), expected);
        assert_eq!(OpenAi::error_message(&echo), expected);
        let mut parser = Parser::new(ModelId::from("m"));
        let error = format!("data: {body}\n\n");
        assert_eq!(
            parser.push(error.as_bytes()),
            Err(ProviderError::Failed(Some(expected.to_owned()))),
        );
    }

    /// Answers one request on `listener` with `head`, and no body.
    async fn answer(listener: tokio::net::TcpListener, head: String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = stream.read(&mut [0; 4096]).await;
        let response =
            format!("{head}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        stream.write_all(response.as_bytes()).await.unwrap();
    }

    /// A redirect is an error naming its status, and the request goes
    /// nowhere else.
    #[tokio::test]
    async fn redirects_arent_followed() {
        use tokio::net::TcpListener;

        let elsewhere = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = elsewhere.local_addr().unwrap();
        let redirecting = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", redirecting.local_addr().unwrap());
        let head = format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: \
             http://{target}/v1/chat/completions?secret=1"
        );
        tokio::spawn(answer(redirecting, head));
        let elsewhere = tokio::spawn(answer(
            elsewhere,
            "HTTP/1.1 500 Internal Server Error".to_owned(),
        ));

        let key = Some(SecretString::new("sk-test".to_owned()));
        let refused = OpenAi::new(&url, key).stream(request()).await.err();
        let Some(ProviderError::Status {
            status, message, ..
        }) = refused
        else {
            panic!("Not refused");
        };
        assert_eq!(status, 307);
        assert!(!message.contains("secret"), "{message}");
        assert!(!elsewhere.is_finished());
        elsewhere.abort();
    }

    /// A refusal keeps how long its `Retry-After` asks to wait, if it says
    /// so in seconds.
    #[tokio::test]
    async fn a_refusal_keeps_its_retry_after() {
        use tokio::net::TcpListener;

        let cases = [
            ("\r\nRetry-After: 3", Some(Duration::from_secs(3))),
            ("\r\nRetry-After: Wed, 02 Dec 2026 09:00:00 GMT", None),
            ("\r\nRetry-After: soon", None),
            ("", None),
        ];
        for (header, asked) in cases {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/v1", listener.local_addr().unwrap());
            let head = format!("HTTP/1.1 503 Service Unavailable{header}");
            tokio::spawn(answer(listener, head));
            let refused = OpenAi::new(&url, None).stream(request()).await.err();
            let Some(ProviderError::Status {
                status: 503,
                retry_after,
                ..
            }) = refused
            else {
                panic!("Not refused: {refused:?}");
            };
            assert_eq!(retry_after, asked, "{header}");
        }
    }

    /// A connection never made is unreachable, and one closed before the
    /// response came is broken. Neither's detail has the address.
    #[tokio::test]
    async fn a_connection_never_made_isnt_a_broken_one() {
        use tokio::{io::AsyncReadExt, net::TcpListener};

        // Nothing listens on a port just freed.
        let freed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = freed.local_addr().unwrap();
        let url = format!("http://{addr}/marker-5b1c");
        drop(freed);
        let error = OpenAi::new(&url, None).stream(request()).await.err();
        let Some(ProviderError::Unreachable(detail)) = error else {
            panic!("Not unreachable: {error:?}");
        };
        assert!(detail.contains("Connection refused"), "{detail}");
        assert!(!detail.contains("marker-5b1c"), "{detail}");

        // Each connection is closed once its request is read.
        let closing = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = closing.local_addr().unwrap();
        let url = format!("http://{addr}/marker-5b1c");
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = closing.accept().await.unwrap();
                let _ = stream.read(&mut [0; 4096]).await;
            }
        });
        let error = OpenAi::new(&url, None).stream(request()).await.err();
        let Some(ProviderError::Transport(detail)) = error else {
            panic!("Not broken: {error:?}");
        };
        assert!(!detail.contains("marker-5b1c"), "{detail}");
    }

    /// A response fails at its deadline while its headers don't come, or it
    /// sends nothing or only its role, and after the idle timeout once its
    /// answer has begun and it goes quiet.
    #[tokio::test]
    async fn quiet_responses_time_out() {
        use tokio::{net::TcpListener, time::Instant};

        use crate::test_utils::endpoint::ScriptedEndpoint;

        let first = Duration::from_millis(300);
        let idle = Duration::from_millis(100);
        let quiet = |url: &str| {
            let mut openai = OpenAi::new(url, None);
            openai.first_timeout = first;
            openai.idle_timeout = idle;
            openai
        };

        // Its connection is taken, and never answered.
        let mute = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", mute.local_addr().unwrap());
        let started = Instant::now();
        let error = quiet(&url).stream(request()).await.err();
        assert_eq!(error, Some(ProviderError::FirstTimeout(first)));
        assert!(started.elapsed() >= first);

        let replies = [Reply::silent(), Reply::stall(""), Reply::stall("Hi")];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let openai = quiet(endpoint.url());
        let timeouts = [
            (ProviderError::FirstTimeout(first), first),
            (ProviderError::FirstTimeout(first), first),
            (ProviderError::IdleTimeout(idle), idle),
        ];
        for (timeout, wait) in timeouts {
            let started = Instant::now();
            let stream = openai.stream(request()).await.unwrap();
            let error = stream.response().await.unwrap_err();
            assert_eq!(error, timeout);
            assert!(started.elapsed() >= wait);
        }
    }

    /// A response's body: each piece after its wait, then nothing more for
    /// ever.
    fn stalling(
        pieces: impl IntoIterator<
            Item = (Duration, String),
            IntoIter: Send + 'static,
        >,
    ) -> BoxStream<'static, Result<Vec<u8>, reqwest::Error>> {
        stream::iter(pieces)
            .then(|(wait, piece)| async move {
                tokio::time::sleep(wait).await;
                Ok(piece.into_bytes())
            })
            .chain(stream::pending())
            .boxed()
    }

    /// The response to a request sent now with the real timeouts, whose
    /// body is `bytes`.
    fn reading(
        bytes: BoxStream<'static, Result<Vec<u8>, reqwest::Error>>,
    ) -> ResponseStream {
        let openai = OpenAi::new("http://127.0.0.1:1/v1", None);
        let deadline = Instant::now() + OpenAi::FIRST_TIMEOUT;
        Reading::new(bytes, ModelId::from("m"), &openai, deadline).stream()
    }

    /// An event of a chunk with `delta`.
    fn delta(delta: Value) -> String {
        let choice = json!({ "delta": delta, "finish_reason": null });
        format!("data: {}\n\n", json!({ "choices": [choice] }))
    }

    /// A response that sends only its role, as often as it likes, fails
    /// once its answer hasn't begun by its deadline.
    #[tokio::test(start_paused = true)]
    async fn an_answer_must_begin_by_its_deadline() {
        let every = Duration::from_millis(50);
        let role = delta(json!({ "role": "assistant" }));
        let pieces = iter::repeat((every, role));
        let sent = Instant::now();
        let response = reading(stalling(pieces));
        let first_byte = response.first_byte();
        let error = response.response().await.unwrap_err();
        assert_eq!(error, ProviderError::FirstTimeout(OpenAi::FIRST_TIMEOUT));
        let waited = sent.elapsed();
        assert!(waited >= OpenAi::FIRST_TIMEOUT, "{waited:?}");
        assert!(waited < OpenAi::FIRST_TIMEOUT + every, "{waited:?}");
        // Its body began with its first role.
        assert_eq!(first_byte.get(), Some(sent + every));
    }

    /// An answer that begins just in time goes on past the deadline, each
    /// read waiting the idle timeout from the one before, and fails once
    /// one waits longer.
    #[tokio::test(start_paused = true)]
    async fn a_slow_start_in_time_goes_on() {
        let second = Duration::from_secs(1);
        let start = [
            (second, delta(json!({ "role": "assistant" }))),
            (
                OpenAi::FIRST_TIMEOUT - second * 2,
                delta(json!({ "reasoning": "Hmm" })),
            ),
        ];
        let more = iter::repeat_n(
            (
                OpenAi::IDLE_TIMEOUT - second,
                delta(json!({ "content": "a" })),
            ),
            8,
        );
        let finish =
            json!({ "choices": [{ "delta": {}, "finish_reason": "stop" }] });
        let end = [(second, format!("data: {finish}\n\ndata: [DONE]\n\n"))];
        let pieces = start.into_iter().chain(more);

        // It ends whole, minutes past the deadline.
        let whole = pieces.clone().chain(end);
        let response = reading(stalling(whole)).response().await.unwrap();
        assert_eq!(response.text, "a".repeat(8));

        // Then it goes quiet, and fails an idle timeout after its last read.
        let sent = Instant::now();
        let error = reading(stalling(pieces)).response().await.unwrap_err();
        assert_eq!(error, ProviderError::IdleTimeout(OpenAi::IDLE_TIMEOUT));
        let last_read = OpenAi::FIRST_TIMEOUT - second
            + (OpenAi::IDLE_TIMEOUT - second) * 8;
        let waited = sent.elapsed() - last_read;
        assert!(waited >= OpenAi::IDLE_TIMEOUT, "{waited:?}");
        assert!(waited < OpenAi::IDLE_TIMEOUT + second, "{waited:?}");
    }
}
