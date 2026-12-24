//! The tool server's protocol, between a [`RemoteComputer`] and [`serve`].
//!
//! Each call is one TCP connection. Both ends send frames: a 4-byte
//! big-endian length, then that many bytes of JSON. The client sends one
//! [`Call`], and the server answers with [`Reply`]s:
//!
//! - `ping`, `write`, `append`, `create_dir`, `rename`, `remove`: `ok`.
//! - `read`: `data`, with the file's size.
//! - `stat`: `stat`.
//! - `list`: `entries`.
//! - `disk`: `disk`, the filesystem that holds the agent's home.
//! - `exec`: `ok` once the command has started, then `stdout` and `stderr` as
//!   it prints, then `exit`. The client hangs up to kill the command, and the
//!   server kills it once the client has gone.
//! - `connect`: `ok` once connected to the port, after which the connection
//!   carries the port's bytes both ways, unframed. An end that closes closes
//!   the other's writing half, and a connection that carries nothing either way
//!   for [`IDLE`] is closed.
//!
//! Any call may be answered with `error` instead. Byte strings are base64. A
//! server hangs up on a call it can't read, as one older than the call does.
//!
//! While a call runs, the server sends a `heartbeat` every [`HEARTBEAT`], and
//! a client that hears nothing for [`PATIENCE`] gives up. The server drops a
//! client that sends no call within [`PATIENCE`].
//!
//! A page in a browser on the computer can send requests to the server's
//! port, as to any of the computer's own. Each opens with an HTTP method's
//! name, which no frame's length starts with, so [`recv`] refuses it
//! before it reads a frame.
//!
//! [`RemoteComputer`]: crate::computer::remote::RemoteComputer
//! [`serve`]: crate::computer::server::serve

use std::{fmt, io, path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::{
    computer::{
        ComputerError, DirEntry, Disk, EntryKind, EnvNames, Exec, ExecEvent,
        ExitStatus, FileStat, MAX_WRITE,
    },
    json,
};

/// The longest frame: a read's data, base64, with room to spare.
const MAX_FRAME: usize = 64 << 20;
// A frame's length never starts with a letter, as HTTP does.
const _: () = assert!(MAX_FRAME >> 24 < b'A' as usize);
// A write's data, in base64, fits in a frame, with a megabyte for its path.
const _: () =
    assert!(MAX_WRITE.div_ceil(3) * 4 + (1 << 20) <= MAX_FRAME as u64);

/// How often the server says it is there while a call runs.
pub(super) const HEARTBEAT: Duration = if cfg!(test) {
    Duration::from_millis(100)
} else {
    Duration::from_secs(5)
};
/// How long either side waits to hear from the other: three heartbeats.
pub(super) const PATIENCE: Duration = HEARTBEAT.saturating_mul(3);
/// How long a `connect` call's connection may carry nothing before the
/// server closes it.
pub(super) const IDLE: Duration = if cfg!(test) {
    Duration::from_millis(300)
} else {
    Duration::from_secs(15 * 60)
};

/// What a client asks of the server, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Call {
    /// Whether the computer is ready.
    Ping,
    Exec {
        argv: Vec<String>,
        cwd: Option<PathBuf>,
        env: Env,
        #[serde(with = "lexe_serde::base64_or_bytes")]
        stdin: Vec<u8>,
        timeout_ms: Option<u64>,
    },
    Read {
        path: PathBuf,
        /// From and to, in bytes.
        range: Option<(u64, u64)>,
    },
    Stat {
        path: PathBuf,
    },
    Write {
        path: PathBuf,
        #[serde(with = "lexe_serde::base64_or_bytes")]
        data: Vec<u8>,
    },
    Append {
        path: PathBuf,
        #[serde(with = "lexe_serde::base64_or_bytes")]
        data: Vec<u8>,
        /// A file it creates is its owner's alone. Absent when false.
        // compat: A server older than the field ignores it, so the file has
        // a new file's bits.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        private: bool,
    },
    List {
        path: PathBuf,
    },
    CreateDir {
        path: PathBuf,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        replace: bool,
        /// It replaces a file, never a link, and takes that file's
        /// permission bits. Absent when false.
        // compat: A server older than the field ignores it, so the file has
        // a new file's bits, and a link at `to` would be replaced: only the
        // home's own look at the folder's listing refuses one.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        keep_mode: bool,
    },
    Remove {
        path: PathBuf,
        recursive: bool,
    },
    Disk,
    Connect {
        port: u16,
    },
}

/// What the server answers, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Reply {
    Ok,
    /// The call still runs.
    Heartbeat,
    Data {
        #[serde(with = "lexe_serde::base64_or_bytes")]
        data: Vec<u8>,
        /// The whole file's size.
        // compat: Absent from a server older than the field.
        #[serde(default)]
        size: Option<u64>,
    },
    /// Times are in nanoseconds since 1970.
    Stat {
        entry: Kind,
        size: u64,
        modified: i64,
        changed: i64,
    },
    Entries {
        entries: Vec<Entry>,
    },
    /// In bytes; free is what an unprivileged user may still write.
    Disk {
        total_bytes: u64,
        free_bytes: u64,
    },
    Stdout {
        #[serde(with = "lexe_serde::base64_or_bytes")]
        data: Vec<u8>,
    },
    Stderr {
        #[serde(with = "lexe_serde::base64_or_bytes")]
        data: Vec<u8>,
    },
    /// The command's exit code, or `None` if it was killed.
    Exit {
        code: Option<i32>,
    },
    Error {
        error: Error,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Entry {
    name: String,
    kind: Kind,
    size: u64,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Kind {
    File,
    Dir,
    Symlink,
    Other,
}

/// A [`ComputerError`], tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum Error {
    Unavailable,
    NotFound { path: PathBuf },
    PermissionDenied { path: PathBuf },
    Exists { path: PathBuf },
    NotEmpty { path: PathBuf },
    Other { message: String },
}

/// A command's environment, whose `Debug` leaves out the values.
#[derive(Clone, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Env(pub Vec<(String, String)>);

impl fmt::Debug for Env {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&EnvNames(&self.0), f)
    }
}

impl From<Exec> for Call {
    fn from(exec: Exec) -> Self {
        Self::Exec {
            argv: exec.argv,
            cwd: exec.cwd,
            env: Env(exec.env),
            stdin: exec.stdin,
            timeout_ms: exec.timeout.map(|timeout| {
                u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX)
            }),
        }
    }
}

impl From<ExecEvent> for Reply {
    fn from(event: ExecEvent) -> Self {
        match event {
            ExecEvent::Stdout(data) => Self::Stdout { data },
            ExecEvent::Stderr(data) => Self::Stderr { data },
            ExecEvent::Exit(ExitStatus::Code(code)) =>
                Self::Exit { code: Some(code) },
            ExecEvent::Exit(ExitStatus::Killed) => Self::Exit { code: None },
        }
    }
}

impl Reply {
    /// The exec event this is, if it is one.
    pub(super) fn into_event(self) -> Option<ExecEvent> {
        match self {
            Self::Stdout { data } => Some(ExecEvent::Stdout(data)),
            Self::Stderr { data } => Some(ExecEvent::Stderr(data)),
            Self::Exit { code: Some(code) } =>
                Some(ExecEvent::Exit(ExitStatus::Code(code))),
            Self::Exit { code: None } =>
                Some(ExecEvent::Exit(ExitStatus::Killed)),
            _ => None,
        }
    }

    pub(super) fn entries(entries: Vec<DirEntry>) -> Self {
        let entries = entries
            .into_iter()
            .map(|entry| Entry {
                name: entry.name,
                kind: entry.kind.into(),
                size: entry.size,
            })
            .collect();
        Self::Entries { entries }
    }
}

impl From<Disk> for Reply {
    fn from(disk: Disk) -> Self {
        Self::Disk {
            total_bytes: disk.total_bytes,
            free_bytes: disk.free_bytes,
        }
    }
}

impl From<FileStat> for Reply {
    fn from(stat: FileStat) -> Self {
        Self::Stat {
            entry: stat.kind.into(),
            size: stat.size,
            modified: stat.modified,
            changed: stat.changed,
        }
    }
}

impl From<EntryKind> for Kind {
    fn from(kind: EntryKind) -> Self {
        match kind {
            EntryKind::File => Self::File,
            EntryKind::Dir => Self::Dir,
            EntryKind::Symlink => Self::Symlink,
            EntryKind::Other => Self::Other,
        }
    }
}

impl From<Kind> for EntryKind {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::File => Self::File,
            Kind::Dir => Self::Dir,
            Kind::Symlink => Self::Symlink,
            Kind::Other => Self::Other,
        }
    }
}

impl From<Entry> for DirEntry {
    fn from(entry: Entry) -> Self {
        Self {
            name: entry.name,
            kind: entry.kind.into(),
            size: entry.size,
        }
    }
}

impl From<ComputerError> for Error {
    fn from(error: ComputerError) -> Self {
        match error {
            ComputerError::Unavailable => Self::Unavailable,
            ComputerError::NotFound(path) => Self::NotFound { path },
            ComputerError::PermissionDenied(path) =>
                Self::PermissionDenied { path },
            ComputerError::Exists(path) => Self::Exists { path },
            ComputerError::NotEmpty(path) => Self::NotEmpty { path },
            ComputerError::Other(message) => Self::Other { message },
            // Only a machine home's own computer refuses so, in process.
            refused @ (ComputerError::Unshared(_)
            | ComputerError::ReadOnly(_)) => Self::Other {
                message: refused.to_string(),
            },
        }
    }
}

impl From<Error> for ComputerError {
    fn from(error: Error) -> Self {
        match error {
            Error::Unavailable => Self::Unavailable,
            Error::NotFound { path } => Self::NotFound(path),
            Error::PermissionDenied { path } => Self::PermissionDenied(path),
            Error::Exists { path } => Self::Exists(path),
            Error::NotEmpty { path } => Self::NotEmpty(path),
            Error::Other { message } => Self::Other(message),
        }
    }
}

/// Sends `message` as one frame.
pub(super) async fn send(
    stream: &mut (impl AsyncWrite + Unpin),
    message: &impl Serialize,
) -> io::Result<()> {
    let json = serde_json::to_vec(message)?;
    if json.len() > MAX_FRAME {
        let len = json.len();
        let msg = format!("A frame of {len} bytes is too long");
        return Err(io::Error::new(io::ErrorKind::InvalidInput, msg));
    }
    let len = u32::try_from(json.len()).expect("Checked above");
    stream.write_all(&len.to_be_bytes()).await?;
    stream.write_all(&json).await?;
    stream.flush().await
}

/// Reads the next reply but for heartbeats, as a client does; `None` if the
/// stream ends before one starts. Fails if the server goes quiet for
/// [`PATIENCE`].
pub(super) async fn recv_reply(
    stream: &mut (impl AsyncRead + Unpin),
) -> io::Result<Option<Reply>> {
    loop {
        let reply = tokio::time::timeout(PATIENCE, recv(stream))
            .await
            .map_err(|_| {
                let msg = "The tool server went quiet";
                io::Error::new(io::ErrorKind::TimedOut, msg)
            })??;
        if reply != Some(Reply::Heartbeat) {
            return Ok(reply);
        }
    }
}

/// Reads one frame; `None` if the stream ends before one starts. A stream
/// that opens as an HTTP request is refused.
pub(super) async fn recv<T: DeserializeOwned>(
    stream: &mut (impl AsyncRead + Unpin),
) -> io::Result<Option<T>> {
    let mut len = [0; 4];
    match stream.read_exact(&mut len).await {
        Ok(_) => (),
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    // A method, or its first four characters, with the space after it:
    // `GET `, `POST`, `OPTI`.
    if len[0].is_ascii_alphabetic()
        && len.iter().all(|b| b.is_ascii_alphabetic() || *b == b' ')
    {
        let msg = "The connection opened as HTTP, which the tool server \
                   never takes";
        return Err(io::Error::new(io::ErrorKind::InvalidData, msg));
    }
    let len = usize::try_from(u32::from_be_bytes(len)).expect("usize ≥ u32");
    if len > MAX_FRAME {
        let msg = format!("A frame of {len} bytes is too long");
        return Err(io::Error::new(io::ErrorKind::InvalidData, msg));
    }
    let mut json = vec![0; len];
    stream.read_exact(&mut json).await?;
    let message = serde_json::from_slice(&json).map_err(|e| {
        io::Error::new(io::ErrorKind::InvalidData, json::error(&e))
    })?;
    Ok(Some(message))
}

#[cfg(test)]
mod test {
    use serde_json::json;

    use super::*;

    #[test]
    fn messages_are_tagged_json() {
        let call = Call::Write {
            path: PathBuf::from("a.txt"),
            data: b"hi".to_vec(),
        };
        let json = serde_json::to_value(&call).unwrap();
        assert_eq!(
            json,
            json!({ "kind": "write", "path": "a.txt", "data": "aGk=" })
        );
        assert_eq!(serde_json::from_value::<Call>(json).unwrap(), call);

        for private in [false, true] {
            let call = Call::Append {
                path: PathBuf::from("a.txt"),
                data: b"hi".to_vec(),
                private,
            };
            let mut expected =
                json!({ "kind": "append", "path": "a.txt", "data": "aGk=" });
            if private {
                expected["private"] = json!(true);
            }
            let json = serde_json::to_value(&call).unwrap();
            assert_eq!(json, expected);
            assert_eq!(serde_json::from_value::<Call>(json).unwrap(), call);
        }

        let call = Call::Rename {
            from: PathBuf::from("a.txt"),
            to: PathBuf::from("b/a.txt"),
            replace: false,
            keep_mode: false,
        };
        let json = serde_json::to_value(&call).unwrap();
        assert_eq!(
            json,
            json!({
                "kind": "rename",
                "from": "a.txt",
                "to": "b/a.txt",
                "replace": false,
            })
        );
        assert_eq!(serde_json::from_value::<Call>(json).unwrap(), call);

        let call = Call::Rename {
            from: PathBuf::from("a.txt"),
            to: PathBuf::from("b.txt"),
            replace: true,
            keep_mode: true,
        };
        let json = serde_json::to_value(&call).unwrap();
        assert_eq!(
            json,
            json!({
                "kind": "rename",
                "from": "a.txt",
                "to": "b.txt",
                "replace": true,
                "keep_mode": true,
            })
        );
        assert_eq!(serde_json::from_value::<Call>(json).unwrap(), call);

        let reply = Reply::Error {
            error: ComputerError::NotFound(PathBuf::from("/x")).into(),
        };
        assert_eq!(
            serde_json::to_value(&reply).unwrap(),
            json!({
                "kind": "error",
                "error": { "kind": "not_found", "path": "/x" },
            })
        );
        let reply = Reply::Error {
            error: ComputerError::Exists(PathBuf::from("/x")).into(),
        };
        assert_eq!(
            serde_json::to_value(&reply).unwrap(),
            json!({ "kind": "error", "error": { "kind": "exists", "path": "/x" } })
        );
    }

    #[tokio::test]
    async fn frames_round_trip() {
        let (mut client, mut server) = tokio::io::duplex(64);
        let call = Call::Exec {
            argv: vec!["cat".to_owned()],
            cwd: None,
            env: Env::default(),
            stdin: vec![0, 1, 2],
            timeout_ms: Some(5),
        };
        let sent = call.clone();
        let writer =
            tokio::spawn(async move { send(&mut client, &sent).await });
        assert_eq!(recv::<Call>(&mut server).await.unwrap(), Some(call));
        writer.await.unwrap().unwrap();
        // The client has gone.
        assert_eq!(recv::<Call>(&mut server).await.unwrap(), None);

        // A frame too long is refused unread.
        let (mut client, mut server) = tokio::io::duplex(64);
        let len = u32::try_from(MAX_FRAME + 1).unwrap();
        client.write_all(&len.to_be_bytes()).await.unwrap();
        let error = recv::<Call>(&mut server).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);

        // A frame that doesn't parse is refused without quoting it.
        let (mut client, mut server) = tokio::io::duplex(64);
        let json = br#"{"kind":"marker-5b1c"}"#;
        let len = u32::try_from(json.len()).unwrap();
        client.write_all(&len.to_be_bytes()).await.unwrap();
        client.write_all(json).await.unwrap();
        let error = recv::<Reply>(&mut server).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!error.to_string().contains("marker-5b1c"), "{error}");
    }

    /// A page in a browser on the computer can reach the tool server's
    /// port, and every request it can make opens with a method. However
    /// the request goes on, a frame in its body included, it is refused as
    /// HTTP at its first four bytes, so no page can make a call.
    #[tokio::test]
    async fn http_is_refused_by_its_opening() {
        for method in ["GET", "HEAD", "POST", "OPTIONS", "PUT", "patch"] {
            let call = serde_json::to_vec(&Call::Ping).unwrap();
            let mut request = format!(
                "{method} / HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
                call.len() + 4,
            )
            .into_bytes();
            request.extend(u32::try_from(call.len()).unwrap().to_be_bytes());
            request.extend(call);
            let mut stream = &request[..];
            let error = recv::<Call>(&mut stream).await.unwrap_err();
            assert!(error.to_string().contains("HTTP"), "{method}: {error}");
            // Nothing past the opening was read.
            assert_eq!(stream.len(), request.len() - 4, "{method}");
        }
    }
}
