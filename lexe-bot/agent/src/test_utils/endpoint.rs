//! A chat completions endpoint on loopback that answers from a script, for
//! testing a provider client, or a harness through one.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    task::{JoinHandle, JoinSet},
};

/// An endpoint that answers each request with its script's next reply, and
/// keeps each request's body and bearer key. As vLLM's do, it refuses a
/// request with a call whose arguments aren't JSON. A request it sets aside
/// ([`Self::set_aside`]) is answered and kept apart. Stops when dropped.
pub struct ScriptedEndpoint {
    url: String,
    shared: Arc<Shared>,
    server: JoinHandle<()>,
}

struct Shared {
    replies: Mutex<VecDeque<Reply>>,
    aside: Mutex<Option<Aside>>,
    requests: Mutex<Vec<Vec<u8>>>,
    /// Each request's bearer key, if it had one.
    keys: Mutex<Vec<Option<String>>>,
    /// Stalled responses whose client has gone.
    hangups: AtomicUsize,
    /// A permit for each held response that may go on.
    released: Semaphore,
}

/// The requests set aside from the script, and their own replies.
struct Aside {
    picks: fn(&Value) -> bool,
    replies: VecDeque<Reply>,
    requests: Vec<Value>,
}

/// What the endpoint answers a request with.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// Streams these chunks, then `[DONE]`.
    Stream(Vec<Value>),
    /// Streams these chunks, then holds the response open until the client
    /// goes.
    Stall(Vec<Value>),
    /// Streams the first chunks, then the rest and `[DONE]` once
    /// [`ScriptedEndpoint::release`] lets it.
    Held(Vec<Value>, Vec<Value>),
    /// Streams these chunks, then closes the connection, as one that drops
    /// mid-stream.
    Cut(Vec<Value>),
    /// Fails with this status and body.
    Status(u16, String),
    /// Waits for [`ScriptedEndpoint::release`], then fails with this status.
    HeldStatus(u16, String),
}

impl Reply {
    /// A response of `text`.
    pub fn text(text: &str) -> Self {
        Self::reasoned("", text)
    }

    /// A response of `text`, after `reasoning`.
    pub fn reasoned(reasoning: &str, text: &str) -> Self {
        let mut chunks = vec![delta(json!({ "role": "assistant" }))];
        if !reasoning.is_empty() {
            chunks.push(delta(json!({ "reasoning": reasoning })));
        }
        if !text.is_empty() {
            chunks.push(delta(json!({ "content": text })));
        }
        chunks.push(finish("stop"));
        chunks.push(usage(100, 10));
        Self::Stream(chunks)
    }

    /// A response of `text` that calls tools: `(id, name, arguments)`.
    pub fn calls(text: &str, calls: &[(&str, &str, &str)]) -> Self {
        let mut chunks = vec![delta(json!({ "role": "assistant" }))];
        if !text.is_empty() {
            chunks.push(delta(json!({ "content": text })));
        }
        for (index, (id, name, arguments)) in calls.iter().enumerate() {
            let call = |function: Value, id: Option<&str>| {
                let call =
                    json!({ "index": index, "id": id, "function": function });
                delta(json!({ "tool_calls": [call] }))
            };
            // The id and name first, then the arguments in two pieces.
            let (head, tail) = arguments.split_at(arguments.len() / 2);
            chunks.push(call(json!({ "name": name }), Some(id)));
            chunks.push(call(json!({ "arguments": head }), None));
            chunks.push(call(json!({ "arguments": tail }), None));
        }
        chunks.push(finish("tool_calls"));
        chunks.push(usage(100, 10));
        Self::Stream(chunks)
    }

    /// The refusal of a request longer than the model's context, as vLLM
    /// words it.
    pub fn too_long() -> Self {
        let message = "This model's maximum context length is 262144 tokens. \
                       However, your prompt contains 300090 input tokens, \
                       which exceeds this limit even without any output \
                       tokens. Please reduce the length of the input prompt.";
        let body = json!({ "error": { "message": message } });
        Self::Status(400, body.to_string())
    }

    /// Tinfoil's refusal of a key at its spend cap.
    pub fn at_cap() -> Self {
        let error = json!({
            "message": "Spend limit reached for this API key.",
            "type": "insufficient_quota",
            "code": "insufficient_quota",
        });
        Self::Status(429, json!({ "error": error }).to_string())
    }

    /// A rate limit's refusal, which goes once the requests slow down.
    pub fn rate_limited() -> Self {
        let error = json!({
            "message": "Too many requests",
            "type": "rate_limit_exceeded",
        });
        Self::Status(429, json!({ "error": error }).to_string())
    }

    /// A response of `text` that is cut off, and never ends.
    pub fn stall(text: &str) -> Self {
        Self::Stall(partial(text))
    }

    /// A response's headers, and then nothing, until the client goes.
    pub fn silent() -> Self {
        Self::Stall(Vec::new())
    }

    /// A response of `text` whose connection then drops.
    pub fn cut(text: &str) -> Self {
        Self::Cut(partial(text))
    }

    /// A response of `first`, and of `rest` once released.
    pub fn held(first: &str, rest: &str) -> Self {
        let rest = delta(json!({ "content": rest }));
        Self::Held(partial(first), vec![rest, finish("stop"), usage(100, 10)])
    }

    /// The same, with `reason` as its finish reason: `length` for a response
    /// cut off at its token limit.
    pub fn ended_for(self, reason: &str) -> Self {
        let Self::Stream(mut chunks) = self else {
            return self;
        };
        for chunk in &mut chunks {
            if chunk["choices"][0]["finish_reason"].is_string() {
                chunk["choices"][0]["finish_reason"] = json!(reason);
            }
        }
        Self::Stream(chunks)
    }

    /// The same, with its usage set: `input` tokens in, `output` out.
    pub fn with_usage(self, input: u64, output: u64) -> Self {
        let Self::Stream(mut chunks) = self else {
            return self;
        };
        chunks.retain(|chunk| chunk.get("usage").is_none());
        chunks.push(usage(input, output));
        Self::Stream(chunks)
    }
}

/// The chunks of a response that has written `text` so far.
fn partial(text: &str) -> Vec<Value> {
    let role = delta(json!({ "role": "assistant" }));
    vec![role, delta(json!({ "content": text }))]
}

/// `chunks` as server-sent events.
fn events(chunks: &[Value]) -> String {
    chunks
        .iter()
        .map(|chunk| format!("data: {chunk}\n\n"))
        .collect()
}

/// A chunk with `delta`.
fn delta(delta: Value) -> Value {
    let choice = json!({ "index": 0, "delta": delta, "finish_reason": null });
    json!({ "choices": [choice] })
}

/// A chunk that ends the message for `reason`.
fn finish(reason: &str) -> Value {
    json!({ "choices": [{ "index": 0, "delta": {}, "finish_reason": reason }] })
}

/// The chunk after the last, with the response's usage.
fn usage(input: u64, output: u64) -> Value {
    json!({
        "choices": [],
        "usage": {
            "prompt_tokens": input,
            "completion_tokens": output,
            "prompt_tokens_details": { "cached_tokens": 0 },
        },
    })
}

impl ScriptedEndpoint {
    /// Starts an endpoint on a free loopback port.
    pub async fn start(replies: impl IntoIterator<Item = Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = Arc::new(Shared {
            replies: Mutex::new(replies.into_iter().collect()),
            aside: Mutex::new(None),
            requests: Mutex::new(Vec::new()),
            keys: Mutex::new(Vec::new()),
            hangups: AtomicUsize::new(0),
            released: Semaphore::new(0),
        });
        let server = tokio::spawn({
            let shared = shared.clone();
            async move {
                let mut answers = JoinSet::new();
                while let Ok((stream, _)) = listener.accept().await {
                    while answers.try_join_next().is_some() {}
                    answers.spawn(answer(stream, shared.clone()));
                }
            }
        });
        Self {
            url: format!("http://127.0.0.1:{port}/v1"),
            shared,
            server,
        }
    }

    /// The base URL, under which `/chat/completions` answers.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The bodies of the requests made so far, in order.
    pub fn requests(&self) -> Vec<Value> {
        self.shared
            .requests
            .lock()
            .unwrap()
            .iter()
            .map(|body| serde_json::from_slice(body).expect("Captured JSON"))
            .collect()
    }

    /// The exact HTTP bodies of the requests kept by [`Self::requests`].
    pub fn request_bytes(&self) -> Vec<Vec<u8>> {
        self.shared.requests.lock().unwrap().clone()
    }

    /// The bearer keys of the requests made so far, in order: `None` for a
    /// request without one.
    pub fn keys(&self) -> Vec<Option<String>> {
        self.shared.keys.lock().unwrap().clone()
    }

    /// How many replies are left.
    pub fn replies_left(&self) -> usize {
        self.shared.replies.lock().unwrap().len()
    }

    /// Adds `replies` to the script's end, as for a reply that names what
    /// an earlier call found.
    pub fn push(&self, replies: impl IntoIterator<Item = Reply>) {
        self.shared.replies.lock().unwrap().extend(replies);
    }

    /// Sets aside the requests `picks` matches, as a home's side requests
    /// that a test's script doesn't answer: each is kept from
    /// [`Self::requests`] and [`Self::keys`], in [`Self::asides`], and is
    /// answered with the next reply [`Self::push_aside`] adds, or once none
    /// is left with an empty response that reports no usage.
    pub fn set_aside(&self, picks: fn(&Value) -> bool) {
        let aside = Aside {
            picks,
            replies: VecDeque::new(),
            requests: Vec::new(),
        };
        *self.shared.aside.lock().unwrap() = Some(aside);
    }

    /// Adds `replies` for the requests set aside.
    pub fn push_aside(&self, replies: impl IntoIterator<Item = Reply>) {
        let mut aside = self.shared.aside.lock().unwrap();
        let aside = aside.as_mut().expect("Nothing is set aside");
        aside.replies.extend(replies);
    }

    /// The bodies of the requests set aside so far, in order.
    pub fn asides(&self) -> Vec<Value> {
        let aside = self.shared.aside.lock().unwrap();
        aside
            .as_ref()
            .map_or_else(Vec::new, |aside| aside.requests.clone())
    }

    /// Lets the next held response, or the next to come, go on.
    pub fn release(&self) {
        self.shared.released.add_permits(1);
    }

    /// Waits until the clients of `n` stalled responses have hung up.
    pub async fn hangups(&self, n: usize) {
        while self.shared.hangups.load(Ordering::SeqCst) < n {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

impl Drop for ScriptedEndpoint {
    fn drop(&mut self) {
        self.server.abort();
    }
}

/// Answers requests on `stream` in order until a reply closes it.
async fn answer(mut stream: TcpStream, shared: Arc<Shared>) {
    while let Some((bytes, key)) = read_request(&mut stream).await {
        let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
            break;
        };
        let reply = match shared.set_aside(&body) {
            Some(reply) => reply,
            None => shared.scripted(&body, bytes, key),
        };
        if !write_reply(&mut stream, &shared, reply).await {
            break;
        }
    }
}

/// Writes a reply and returns whether the connection can be reused.
async fn write_reply(
    stream: &mut TcpStream,
    shared: &Shared,
    reply: Reply,
) -> bool {
    let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                connection: close\r\n\r\n";
    let held = matches!(reply, Reply::HeldStatus(..));
    match reply {
        Reply::Stream(chunks) => {
            // A long turn can reuse one port for all its complete replies.
            let sse = format!("{}data: [DONE]\n\n", events(&chunks));
            let len = sse.len();
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                 content-length: {len}\r\n\r\n{sse}"
            );
            return stream.write_all(reply.as_bytes()).await.is_ok();
        }
        Reply::Stall(chunks) => {
            let sse = format!("{head}{}", events(&chunks));
            if stream.write_all(sse.as_bytes()).await.is_err() {
                return false;
            }
            // Hold on until the client hangs up.
            let mut buf = [0; 64];
            while matches!(stream.read(&mut buf).await, Ok(1..)) {}
            shared.hangups.fetch_add(1, Ordering::SeqCst);
        }
        Reply::Held(first, rest) => {
            let sse = format!("{head}{}", events(&first));
            if stream.write_all(sse.as_bytes()).await.is_err() {
                return false;
            }
            shared.released.acquire().await.unwrap().forget();
            let sse = format!("{}data: [DONE]\n\n", events(&rest));
            let _ = stream.write_all(sse.as_bytes()).await;
        }
        // Dropping the stream closes the connection.
        Reply::Cut(chunks) => {
            let sse = format!("{head}{}", events(&chunks));
            let _ = stream.write_all(sse.as_bytes()).await;
        }
        Reply::Status(status, body) | Reply::HeldStatus(status, body) => {
            if held {
                shared.released.acquire().await.unwrap().forget();
            }
            let len = body.len();
            let head = format!(
                "HTTP/1.1 {status} Scripted\r\n\
                 content-type: application/json\r\n\
                 content-length: {len}\r\nconnection: close\r\n\r\n"
            );
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(body.as_bytes()).await;
        }
    }
    false
}

impl Shared {
    /// Keeps `body` and `key`, and returns the script's reply to `body`.
    fn scripted(
        &self,
        body: &Value,
        bytes: Vec<u8>,
        key: Option<String>,
    ) -> Reply {
        let refusal = bad_arguments(body);
        self.requests.lock().unwrap().push(bytes);
        self.keys.lock().unwrap().push(key);
        match refusal {
            Some(refusal) => Reply::Status(400, refusal),
            None => self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Reply::Status(500, "No reply left".into())),
        }
    }

    /// Keeps `body` apart if it is set aside, and returns its reply.
    fn set_aside(&self, body: &Value) -> Option<Reply> {
        let mut aside = self.aside.lock().unwrap();
        let aside = aside.as_mut().filter(|aside| (aside.picks)(body))?;
        aside.requests.push(body.clone());
        let reply = aside.replies.pop_front().unwrap_or_else(|| {
            let role = delta(json!({ "role": "assistant" }));
            Reply::Stream(vec![role, finish("stop")])
        });
        Some(reply)
    }
}

/// The refusal of a request with a call whose arguments aren't JSON, if it
/// has one.
fn bad_arguments(body: &Value) -> Option<String> {
    let messages = body["messages"].as_array()?;
    let calls = messages
        .iter()
        .filter_map(|message| message["tool_calls"].as_array())
        .flatten();
    for call in calls {
        let arguments = call["function"]["arguments"].as_str().unwrap_or("");
        if serde_json::from_str::<Value>(arguments).is_err() {
            let message = format!("Invalid arguments: {arguments}");
            return Some(
                json!({ "error": { "message": message } }).to_string(),
            );
        }
    }
    None
}

/// The body of the HTTP request on `stream`, and its bearer key.
async fn read_request(
    stream: &mut TcpStream,
) -> Option<(Vec<u8>, Option<String>)> {
    let mut data = Vec::new();
    let mut buf = [0; 4096];
    let head_end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        let n = stream.read(&mut buf).await.ok().filter(|n| *n > 0)?;
        data.extend_from_slice(&buf[..n]);
    };
    // Names match in any case; the key's case is kept.
    let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
    let header = |name: &str| {
        head.lines().find_map(|line| {
            let (field, value) = line.split_once(':')?;
            field.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    };
    let len = header("content-length")?.parse::<usize>().ok()?;
    let key = header("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::to_owned);
    while data.len() < head_end + len {
        let n = stream.read(&mut buf).await.ok().filter(|n| *n > 0)?;
        data.extend_from_slice(&buf[..n]);
    }
    Some((data[head_end..head_end + len].to_vec(), key))
}

#[cfg(test)]
mod test {
    use lexe_bot_core::ids::ModelId;
    use secrecy::SecretString;
    use serde_json::Map;

    use super::*;
    use crate::provider::{
        Event, Message, Provider, ProviderError, Request, Stop, ToolCall,
        openai::OpenAi,
    };

    fn request(text: &str) -> Request {
        Request {
            model: ModelId::from("glm-5-3"),
            messages: vec![Message::User {
                text: text.to_owned(),
                images: Vec::new(),
            }],
            tools: Vec::new(),
            max_tokens: None,
            cache_key: None,
            cache_secret: None,
            params: Map::new(),
        }
    }

    /// The client streams a response from the endpoint, end to end.
    #[tokio::test]
    async fn the_client_streams_from_the_endpoint() {
        let replies = [
            Reply::reasoned("Hmm", "Hello"),
            Reply::calls("", &[("c1", "read", "{\"path\":\"a\"}")]),
            Reply::Status(429, r#"{"error":{"message":"Slow down"}}"#.into()),
        ];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let provider = OpenAi::new(endpoint.url(), None);

        let mut stream = provider.stream(request("Hi")).await.unwrap();
        let mut events = Vec::new();
        while let Some(event) = stream.next().await {
            events.push(event.unwrap());
        }
        assert_eq!(events[0], Event::Reasoning("Hmm".to_owned()));
        assert_eq!(events[1], Event::Text("Hello".to_owned()));
        let Event::Done(response) = &events[2] else {
            panic!("Not done: {events:?}");
        };
        assert_eq!(response.text, "Hello");
        assert_eq!(response.stop, Stop::End);
        assert_eq!(response.usage.unwrap().input_tokens, 100);

        let stream = provider.stream(request("Read a")).await.unwrap();
        let response = stream.response().await.unwrap();
        assert_eq!(response.calls[0].arguments, "{\"path\":\"a\"}");

        let error = provider.stream(request("Again")).await.err().unwrap();
        assert_eq!(
            error,
            ProviderError::Status {
                status: 429,
                message: "Slow down".to_owned(),
                retry_after: None,
            }
        );

        let requests = endpoint.requests();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[0]["messages"][0]["content"], "Hi");
        assert_eq!(requests[0]["stream"], true);
    }

    /// A request with a call whose arguments aren't JSON is refused.
    #[tokio::test]
    async fn arguments_that_arent_json_are_refused() {
        let endpoint = ScriptedEndpoint::start([Reply::text("Hi")]).await;
        let provider = OpenAi::new(endpoint.url(), None);
        let mut request = request("Hi");
        request.messages.push(Message::Assistant {
            text: String::new(),
            calls: vec![ToolCall {
                id: "c1".to_owned(),
                name: "read".to_owned(),
                arguments: "{\"pa".to_owned(),
            }],
        });
        let error = provider.stream(request).await.err().unwrap();
        assert!(matches!(error, ProviderError::Status { status: 400, .. }));
        assert_eq!(endpoint.replies_left(), 1);
    }

    /// Each request's bearer key is kept as sent, and none for none.
    #[tokio::test]
    async fn keeps_each_requests_key() {
        let replies = [Reply::text("One"), Reply::text("Two")];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let key = Some(SecretString::from("sk-MixedCase".to_owned()));
        let keyed = OpenAi::new(endpoint.url(), key);
        keyed.stream(request("Hi")).await.unwrap();
        let keyless = OpenAi::new(endpoint.url(), None);
        keyless.stream(request("Hi")).await.unwrap();
        let keys = endpoint.keys();
        assert_eq!(keys, [Some("sk-MixedCase".to_owned()), None]);
    }

    /// A request set aside is answered from its own replies, then with
    /// nothing, and is kept apart from the script's.
    #[tokio::test]
    async fn a_request_set_aside_is_kept_apart() {
        let endpoint = ScriptedEndpoint::start([Reply::text("Script")]).await;
        endpoint.set_aside(|body| body["messages"][0]["content"] == "Aside");
        endpoint.push_aside([Reply::text("Kept")]);
        let provider = OpenAi::new(endpoint.url(), None);
        let ask = async |text| {
            let stream = provider.stream(request(text)).await.unwrap();
            stream.response().await.unwrap()
        };
        assert_eq!(ask("Aside").await.text, "Kept");
        let nothing = ask("Aside").await;
        assert_eq!((nothing.text.as_str(), nothing.usage), ("", None));
        assert_eq!(ask("Hi").await.text, "Script");
        assert_eq!(endpoint.asides().len(), 2);
        assert_eq!(endpoint.requests().len(), 1);
        assert_eq!(endpoint.keys(), [None]);
    }

    /// Dropping a stream hangs up on a response that hasn't ended.
    #[tokio::test]
    async fn a_dropped_stream_hangs_up() {
        let endpoint = ScriptedEndpoint::start([Reply::stall("Once")]).await;
        let provider = OpenAi::new(endpoint.url(), None);
        let mut stream = provider.stream(request("Hi")).await.unwrap();
        let first = stream.next().await.unwrap().unwrap();
        assert_eq!(first, Event::Text("Once".to_owned()));
        drop(stream);
        endpoint.hangups(1).await;
    }
}
