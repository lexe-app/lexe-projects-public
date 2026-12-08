//! The browser service's protocol, between the CLI and the service that
//! runs in each computer ([`service`](crate::service)), over the desktop's
//! browser stream.
//!
//! Each request is one connection, answered by one reply. Both are frames: a
//! 4-byte big-endian length, then that many bytes of JSON, at most
//! [`MAX_REQUEST`] in a request and [`MAX_REPLY`] in a reply.
//!
//! - A request: `{"v": 1, "session": "<name>", "step": {"kind": "ping"}}`. The
//!   session names the browser session the step runs in: at most
//!   [`MAX_SESSION_NAME`] bytes.
//! - A reply: `{"ok": {...}}`, or `{"error": {"kind": "...", "msg": "..."}}`.
//!
//! A `ping` answers `{"ok": {"version": "<the service's version>"}}`.
//!
//! A program in the computer can reach the service's port, a page in a
//! browser there among them. A page's request opens with an HTTP method's
//! name, which no frame's length starts with, so [`recv`] refuses it before
//! it reads a frame.

use std::io;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The protocol's version, which every request names.
pub const PROTOCOL_VERSION: u32 = 1;
/// The longest request: a step's arguments, such as a URL or text to type.
pub const MAX_REQUEST: usize = 1 << 20;
/// The longest reply: what a page gives back, such as a screenshot.
pub const MAX_REPLY: usize = 16 << 20;
// No frame's length starts with a letter, as HTTP does.
const _: () = assert!(MAX_REQUEST <= MAX_REPLY);
const _: () = assert!(MAX_REPLY >> 24 < b'A' as usize);
/// The longest session name, in bytes.
pub const MAX_SESSION_NAME: usize = 64;
/// The session a step runs in unless the caller names another.
pub const DEFAULT_SESSION: &str = "default";

/// One step for the browser to take.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// [`PROTOCOL_VERSION`].
    pub v: u32,
    /// The browser session, by name.
    pub session: String,
    pub step: Step,
}

/// What a [`Request`] asks, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    /// Answers [`Pong`].
    Ping,
    /// A step this version doesn't know, from a newer client.
    #[serde(other)]
    Unknown,
}

/// The answer to a [`Request`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Ok(serde_json::Value),
    Error(StepError),
}

/// What a [`Step::Ping`] answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Pong {
    /// The service's version.
    pub version: String,
}

/// Why a step failed.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, thiserror::Error)]
#[error("{msg}")]
pub struct StepError {
    pub kind: ErrorKind,
    pub msg: String,
}

/// What kind of [`StepError`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The request's frame, its JSON, or its session name is malformed.
    BadRequest,
    /// The request is for a version of the protocol the service doesn't
    /// speak.
    UnknownVersion,
    /// The service doesn't know the step.
    UnknownStep,
    /// A kind this version doesn't know, from a newer service.
    #[serde(other)]
    Other,
}

impl Step {
    /// Its `kind`, as the service logs it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Ping => "ping",
            Self::Unknown => "unknown",
        }
    }
}

impl ErrorKind {
    /// Its name on the wire, as the service logs it.
    pub fn name(self) -> &'static str {
        match self {
            Self::BadRequest => "bad_request",
            Self::UnknownVersion => "unknown_version",
            Self::UnknownStep => "unknown_step",
            Self::Other => "other",
        }
    }
}

impl StepError {
    pub fn new(kind: ErrorKind, msg: impl Into<String>) -> Self {
        Self {
            kind,
            msg: msg.into(),
        }
    }
}

/// Whether `session` is a session's name: not empty, and at most
/// [`MAX_SESSION_NAME`] bytes.
pub fn check_session(session: &str) -> Result<(), StepError> {
    if session.is_empty() || session.len() > MAX_SESSION_NAME {
        let msg =
            format!("A session's name is 1 to {MAX_SESSION_NAME} bytes long");
        return Err(StepError::new(ErrorKind::BadRequest, msg));
    }
    Ok(())
}

/// Sends `request` and reads the reply, as a client does; `None` if the
/// service closed without one.
pub async fn call(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    request: &Request,
) -> io::Result<Option<Reply>> {
    send(stream, request, MAX_REQUEST).await?;
    recv(stream, MAX_REPLY).await
}

/// Sends `message` as one frame, of at most `max` bytes.
pub async fn send(
    stream: &mut (impl AsyncWrite + Unpin),
    message: &impl Serialize,
    max: usize,
) -> io::Result<()> {
    let json = serde_json::to_vec(message)?;
    if json.len() > max {
        let len = json.len();
        let msg = format!("A frame of {len} bytes is too long");
        return Err(io::Error::new(io::ErrorKind::InvalidInput, msg));
    }
    let len = u32::try_from(json.len()).expect("Checked above");
    stream.write_all(&len.to_be_bytes()).await?;
    stream.write_all(&json).await?;
    stream.flush().await
}

/// Reads one frame, of at most `max` bytes, as `T`; `None` if the stream
/// ends before one starts.
pub async fn recv<T: DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
    max: usize,
) -> io::Result<Option<T>> {
    let Some(json) = recv_frame(stream, max).await? else {
        return Ok(None);
    };
    parse(&json).map(Some)
}

/// Reads one frame's JSON, of at most `max` bytes; `None` if the stream ends
/// before one starts. A stream that opens as an HTTP request is refused.
pub async fn recv_frame(
    stream: &mut (impl AsyncRead + Unpin),
    max: usize,
) -> io::Result<Option<Vec<u8>>> {
    let mut json = Vec::new();
    let started = read_frame(stream, max, &mut json).await?;
    Ok(started.then_some(json))
}

/// [`recv_frame`], into `json`: `false` if the stream ends before a frame
/// starts. `json` grows only as the frame's bytes arrive, whatever length it
/// declares.
async fn read_frame(
    stream: &mut (impl AsyncRead + Unpin),
    max: usize,
    json: &mut Vec<u8>,
) -> io::Result<bool> {
    let mut len = [0; 4];
    match stream.read_exact(&mut len).await {
        Ok(_) => (),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
        Err(e) => return Err(e),
    }
    // A method, or its first four characters, with the space after it:
    // `GET `, `POST`, `OPTI`.
    if len[0].is_ascii_alphabetic()
        && len.iter().all(|b| b.is_ascii_alphabetic() || *b == b' ')
    {
        let msg = "The connection opened with text, as HTTP does, not with a \
                   browser frame";
        return Err(io::Error::new(io::ErrorKind::InvalidData, msg));
    }
    let len = usize::try_from(u32::from_be_bytes(len)).expect("usize ≥ u32");
    if len > max {
        let msg = format!("A frame of {len} bytes is too long");
        return Err(io::Error::new(io::ErrorKind::InvalidData, msg));
    }
    let read = stream.take(len as u64).read_to_end(json).await?;
    if read < len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(true)
}

/// Parses a frame's `json` as `T`. The error says where it failed, never
/// what it read.
pub fn parse<T: DeserializeOwned>(json: &[u8]) -> io::Result<T> {
    serde_json::from_slice(json).map_err(|e| {
        let (line, column) = (e.line(), e.column());
        let msg = format!("Malformed frame at line {line}, column {column}");
        io::Error::new(io::ErrorKind::InvalidData, msg)
    })
}

#[cfg(test)]
mod test {
    use std::time::Duration;

    use lexe_tokio::task::LxTask;
    use serde_json::json;

    use super::*;

    #[test]
    fn messages_are_tagged_json() {
        let request = Request {
            v: PROTOCOL_VERSION,
            session: DEFAULT_SESSION.to_owned(),
            step: Step::Ping,
        };
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(
            json,
            json!({ "v": 1, "session": "default", "step": { "kind": "ping" } })
        );
        assert_eq!(serde_json::from_value::<Request>(json).unwrap(), request);
        let newer = json!({ "v": 1, "session": "s", "step": { "kind": "x" } });
        let newer = serde_json::from_value::<Request>(newer).unwrap();
        assert_eq!(newer.step, Step::Unknown);

        let pong = Pong {
            version: "1.2.3".to_owned(),
        };
        let reply = Reply::Ok(serde_json::to_value(pong).unwrap());
        assert_eq!(
            serde_json::to_value(&reply).unwrap(),
            json!({ "ok": { "version": "1.2.3" } })
        );
        let reply = Reply::Error(StepError::new(ErrorKind::UnknownStep, "no"));
        assert_eq!(
            serde_json::to_value(&reply).unwrap(),
            json!({ "error": { "kind": "unknown_step", "msg": "no" } })
        );
        let newer = json!({ "error": { "kind": "x", "msg": "m" } });
        let Reply::Error(error) = serde_json::from_value(newer).unwrap() else {
            panic!("expected an error");
        };
        assert_eq!(error.kind, ErrorKind::Other);

        for kind in [
            ErrorKind::BadRequest,
            ErrorKind::UnknownVersion,
            ErrorKind::UnknownStep,
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.name());
        }
    }

    #[test]
    fn session_names_are_bounded() {
        check_session("a").unwrap();
        check_session(&"a".repeat(MAX_SESSION_NAME)).unwrap();
        check_session("").unwrap_err();
        check_session(&"a".repeat(MAX_SESSION_NAME + 1)).unwrap_err();
    }

    #[tokio::test]
    async fn frames_round_trip() {
        let (mut client, mut server) = tokio::io::duplex(64);
        let request = Request {
            v: PROTOCOL_VERSION,
            session: "s".to_owned(),
            step: Step::Ping,
        };
        let sent = request.clone();
        let writer = LxTask::spawn("writer", async move {
            send(&mut client, &sent, MAX_REQUEST).await
        });
        let received = recv::<Request>(&mut server, MAX_REQUEST).await;
        assert_eq!(received.unwrap(), Some(request));
        writer.await.unwrap().unwrap();
        // The client has gone.
        let received = recv::<Request>(&mut server, MAX_REQUEST).await;
        assert_eq!(received.unwrap(), None);

        // A frame too long is refused unread, either way.
        let (mut client, mut server) = tokio::io::duplex(64);
        let len = u32::try_from(MAX_REQUEST + 1).unwrap();
        client.write_all(&len.to_be_bytes()).await.unwrap();
        let error = recv_frame(&mut server, MAX_REQUEST).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let long = "a".repeat(MAX_REQUEST);
        let error = send(&mut client, &long, MAX_REQUEST).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);

        // A frame that doesn't parse is refused without quoting it.
        let (mut client, mut server) = tokio::io::duplex(64);
        let json = br#"{"v":1,"session":"marker-5b1c"}"#;
        let len = u32::try_from(json.len()).unwrap();
        client.write_all(&len.to_be_bytes()).await.unwrap();
        client.write_all(json).await.unwrap();
        let error =
            recv::<Request>(&mut server, MAX_REQUEST).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!error.to_string().contains("marker-5b1c"), "{error}");
    }

    /// A frame's buffer holds the bytes that arrived, not the length the
    /// frame declares: the longest reply's, here.
    #[tokio::test]
    async fn declared_lengths_allocate_nothing() {
        let (mut client, mut server) = tokio::io::duplex(4096);
        let len = u32::try_from(MAX_REPLY).unwrap();
        client.write_all(&len.to_be_bytes()).await.unwrap();
        client.write_all(&[b' '; 1000]).await.unwrap();

        // The rest never comes.
        let mut json = Vec::new();
        let read = read_frame(&mut server, MAX_REPLY, &mut json);
        let waited = Duration::from_millis(100);
        tokio::time::timeout(waited, read).await.unwrap_err();
        assert_eq!(json.len(), 1000);
        assert!(json.capacity() < 4096, "{}", json.capacity());
    }

    /// A page in a browser on the computer can reach the service's port,
    /// and every request it can make opens with a method. However the
    /// request goes on, a frame in its body included, it is refused as HTTP
    /// at its first four bytes.
    #[tokio::test]
    async fn http_is_refused_by_its_opening() {
        for method in ["GET", "HEAD", "POST", "OPTIONS", "PUT", "patch"] {
            let request = Request {
                v: PROTOCOL_VERSION,
                session: DEFAULT_SESSION.to_owned(),
                step: Step::Ping,
            };
            let frame = serde_json::to_vec(&request).unwrap();
            let mut http = format!(
                "{method} / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
                frame.len() + 4,
            )
            .into_bytes();
            http.extend(u32::try_from(frame.len()).unwrap().to_be_bytes());
            http.extend(frame);
            let mut stream = &http[..];
            let error = recv_frame(&mut stream, MAX_REQUEST).await.unwrap_err();
            assert!(error.to_string().contains("HTTP"), "{method}: {error}");
            // Nothing past the opening was read.
            assert_eq!(stream.len(), http.len() - 4, "{method}");
        }
    }
}
