//! A machine home's local socket: the session's messages as plain JSON
//! lines, with no handshake, since whoever can open the socket is the
//! machine's user. Besides those, it takes what only the machine's own CLI
//! asks: to submit a request as the home's own, a pairing code, the chats
//! and their paths, and the daemon's log.

use std::{
    convert::Infallible,
    fs, future, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::bail;
use lexe_bot_core::{
    ids::{AccountNumber, ChatId, HomeId, ModelId},
    log::{
        Mode, Node, Outcome, RecordRef, Request,
        model::{Chat, Model},
    },
    session::{ToClient, ToHome},
};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::{broadcast, mpsc},
    task::JoinSet,
};

use crate::{
    folders::{Access, Share},
    home::Home,
    hub::{ClientId, Hub, Outbound},
    logging,
    proxy::{self, Proxied},
    release,
    start::{MachineFiles, RunLock},
    time,
};

/// A line from the CLI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FromCli {
    Local(LocalRequest),
    Session(ToHome),
}

/// What only the local socket takes, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // Few, and short-lived
pub enum LocalRequest {
    /// Appends `request`, about `chat`, to the log as the home's own. The
    /// chat must be this home's, as the log requires of a home's request.
    Submit {
        chat: Option<ChatId>,
        request: Request,
    },
    /// Opens a pairing code, replacing any open one.
    Pair,
    /// The account's chats.
    Chats,
    /// A chat's nodes from its root to its head.
    Path { chat: ChatId },
    /// The daemon's latest log lines, and those to come.
    Logs,
    /// The folders shared with the agent.
    Folders,
    /// Shares the folder at `path` to `access`, or changes the access it is
    /// shared to.
    Share { path: PathBuf, access: Access },
    /// Stops sharing the folder shared at exactly `path`.
    Unshare { path: PathBuf },
}

/// A line to the CLI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToCli {
    Local(LocalReply),
    Session(ToClient),
}

/// What only the local socket sends, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LocalReply {
    /// Sent first.
    About(About),
    /// Sent alone, in place of [`About`], while the home waits to start as
    /// its account has no credit left.
    NoCredit,
    /// Sent alone, in place of [`About`], while the home waits to start as
    /// the backend refuses its key.
    KeyRefused,
    /// Sent alone, in place of [`About`], while the home waits as this
    /// lexebot is too old, `why`: for the backend, or for the account's log,
    /// which a later release reset.
    UpdateRequired {
        why: String,
    },
    /// A submitted request is in the log as `re`.
    Submitted {
        re: RecordRef,
    },
    /// A submitted request was answered.
    Answered {
        re: RecordRef,
        outcome: Outcome,
    },
    /// A pairing code, as shown, open until `expires_at`, unix seconds.
    PairCode {
        code: String,
        expires_at: u64,
    },
    Chats {
        chats: Vec<ChatSummary>,
    },
    Path {
        chat: ChatId,
        nodes: Vec<Node>,
    },
    Log {
        line: String,
    },
    /// The folders shared with the agent, `~/lexe.bot` first.
    Folders {
        shared: Vec<Share>,
    },
    Error {
        message: String,
    },
}

/// The home, as the local socket tells the CLI first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct About {
    pub home: HomeId,
    pub account: AccountNumber,
    /// The last sequence number read from the log.
    pub seq: u64,
    /// Why the home halted and runs nothing, if it has.
    pub halted: Option<String>,
    /// Why the log is unavailable now, if it is.
    pub log: Option<String>,
    /// The mode the settings give, which gates the agent's calls.
    pub mode: Mode,
    /// Why the sandbox is off, if it is: every call that runs a program then
    /// asks for approval, whatever the mode.
    pub sandbox_off: Option<String>,
    /// How many records were read that no writer signed, or that don't
    /// open, which only a writer's bug or the server's tampering makes.
    pub unauthentic: u64,
    /// The sequence numbers of the last few.
    pub unauthentic_last: Vec<u64>,
    /// The daemon's [`VERSION`](crate::release::VERSION).
    // compat: Absent from builds before numbered releases.
    #[serde(default)]
    pub version: Option<String>,
    /// How the model's enclave is checked, if the home's turns go through
    /// `tinfoil-proxy`.
    // compat: Absent from a daemon older than the field.
    #[serde(default)]
    pub enclave: Option<proxy::State>,
}

/// A chat, as `chats` lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatSummary {
    pub chat: ChatId,
    pub home: HomeId,
    pub title: String,
    pub model: Option<ModelId>,
    pub running: bool,
    /// When its head was written, unix milliseconds.
    pub updated: Option<u64>,
}

/// A machine home's socket, bound at its path, which is removed when this is
/// dropped.
pub struct Socket {
    listener: UnixListener,
    path: PathBuf,
}

impl Socket {
    /// Binds the socket at `path`, which only its owner may open, replacing
    /// any left by an earlier run.
    pub fn bind(path: &Path) -> io::Result<Self> {
        let _ = fs::remove_file(path);
        let socket = Self {
            listener: UnixListener::bind(path)?,
            path: path.to_owned(),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(socket)
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Stops the `lexebot` that runs the home at `state_dir`, if one does, calling
/// `stop` with the pid that answers on its socket. Proves that none is left
/// by taking the [`RunLock`] a daemon holds, for the caller to hold. Fails
/// if it can't within `patience`.
pub async fn stop_daemon(
    state_dir: &Path,
    patience: Duration,
    stop: impl Fn(u32),
) -> anyhow::Result<RunLock> {
    if let Some(lock) = RunLock::try_take(state_dir)? {
        return Ok(lock);
    }
    let socket = state_dir.join(MachineFiles::SOCKET);
    let pid = match UnixStream::connect(&socket).await {
        Ok(stream) => stream.peer_cred().ok().and_then(|cred| cred.pid()),
        Err(_) => None,
    };
    let pid = pid.and_then(|pid| u32::try_from(pid).ok());
    if let Some(pid) = pid {
        stop(pid);
    }

    let deadline = tokio::time::Instant::now() + patience;
    loop {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if let Some(lock) = RunLock::try_take(state_dir)? {
            return Ok(lock);
        }
        if tokio::time::Instant::now() >= deadline {
            let dir = state_dir.display();
            let pid =
                pid.map(|pid| format!(" (pid {pid})")).unwrap_or_default();
            bail!(
                "A lexebot{pid} still runs the home at {dir}; stop it, then try again"
            );
        }
    }
}

/// Serves `socket` for as long as the home runs.
pub async fn serve(home: Arc<Home>, socket: Socket) {
    let mut conns = JoinSet::new();
    loop {
        tokio::select! {
            accepted = socket.listener.accept() => match accepted {
                Ok((stream, _)) => {
                    conns.spawn(Conn::serve(home.clone(), stream));
                }
                Err(error) => tracing::warn!("Local socket: {error}"),
            },
            // A connection that ended may have panicked.
            Some(_) = conns.join_next() => home.end_if_poisoned(),
            () = home.stopped() => break,
        }
    }
}

/// Answers each connection to `socket` with `reply` alone, which says why
/// the home waits to start.
pub async fn serve_waiting(socket: &Socket, reply: LocalReply) -> Infallible {
    let mut conns = JoinSet::new();
    loop {
        tokio::select! {
            accepted = socket.listener.accept() => match accepted {
                Ok((stream, _)) => {
                    conns.spawn(helpers::waiting(stream, reply.clone()));
                }
                Err(error) => tracing::warn!("Local socket: {error}"),
            },
            Some(_) = conns.join_next() => (),
        }
    }
}

/// One CLI's connection, admitted as a client of the hub.
struct Conn {
    home: Arc<Home>,
    client: ClientId,
    /// The daemon's log lines, once the CLI asks for them.
    logs: Option<broadcast::Receiver<String>>,
}

impl Conn {
    /// How long a connection has to say something.
    const FIRST_LINE: Duration = if cfg!(test) {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(10)
    };

    /// Serves the CLI on `stream` until it hangs up.
    async fn serve(home: Arc<Home>, stream: UnixStream) {
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let (seq, mode) =
            home.log.read(|model| (model.seq(), Home::mode(model)));
        let unauthentic = home.log.read_unauthentic();
        let about = LocalReply::About(About {
            home: home.id(),
            account: home.config.account,
            seq,
            halted: home.log.halted(),
            log: home.log.unavailable(),
            mode,
            sandbox_off: home.sandbox_off.clone(),
            unauthentic: unauthentic.count,
            unauthentic_last: unauthentic.last.into(),
            version: Some(release::VERSION.clone()),
            enclave: home.proxy.as_ref().map(Proxied::state),
        });
        if Self::write(&mut write, &ToCli::Local(about)).await.is_err() {
            return;
        }
        // A connection takes a client of the hub only once it says something,
        // which it must within the deadline.
        let first = tokio::time::timeout(Self::FIRST_LINE, lines.next_line());
        let Ok(Ok(Some(first))) = first.await else {
            return;
        };
        let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let client = home.hub.connect(tx);
        let mut conn = Self {
            home,
            client,
            logs: None,
        };
        for reply in conn.take(&first).await {
            if Self::write(&mut write, &reply).await.is_err() {
                return;
            }
        }
        loop {
            let replies = tokio::select! {
                line = lines.next_line() => match line {
                    Ok(Some(line)) => conn.take(&line).await,
                    _ => return,
                },
                outbound = rx.recv() => match outbound {
                    Some((_, Outbound::Session(message))) =>
                        vec![ToCli::Session(message)],
                    Some((_, Outbound::Answered { re, outcome })) =>
                        vec![ToCli::Local(LocalReply::Answered { re, outcome })],
                    // The hub closed it, as it fell behind.
                    None => return,
                },
                line = conn.next_log() =>
                    vec![ToCli::Local(LocalReply::Log { line })],
            };
            for reply in replies {
                if Self::write(&mut write, &reply).await.is_err() {
                    return;
                }
            }
        }
    }

    /// Takes a line from the CLI, returning the replies.
    async fn take(&mut self, line: &str) -> Vec<ToCli> {
        let error = |message| vec![ToCli::Local(LocalReply::Error { message })];
        let message = match serde_json::from_str::<FromCli>(line) {
            Ok(message) => message,
            Err(e) => return error(format!("Malformed message: {e}")),
        };
        let home = &self.home;
        let reply = match message {
            FromCli::Session(message) => {
                home.take(self.client, message);
                return Vec::new();
            }
            FromCli::Local(LocalRequest::Submit { chat, request }) => {
                let id = home.id();
                let ours =
                    home.log.read(|model| helpers::is_of(model, chat, id));
                if !ours {
                    return error("Not a chat of this home".to_owned());
                }
                let re = match home.request(chat, request).await {
                    Ok(re) => re,
                    Err(e) => return error(e.to_string()),
                };
                home.hub.submitted(self.client, re);
                LocalReply::Submitted { re }
            }
            FromCli::Local(LocalRequest::Pair) => {
                let Some(pairing) = &home.pairing else {
                    return error("A cloud home pairs nothing".to_owned());
                };
                let now = time::now_secs();
                let (code, expires_at) = pairing.lock().unwrap().open_code(now);
                LocalReply::PairCode { code, expires_at }
            }
            FromCli::Local(LocalRequest::Chats) => LocalReply::Chats {
                chats: home.log.read(|model| {
                    model
                        .chats()
                        .map(|chat| ChatSummary::of(model, chat))
                        .collect()
                }),
            },
            FromCli::Local(LocalRequest::Path { chat }) => {
                let nodes = home.log.read(|model| {
                    model.path(&chat).into_iter().cloned().collect()
                });
                LocalReply::Path { chat, nodes }
            }
            FromCli::Local(LocalRequest::Logs) => {
                let Some((recent, rx)) = logging::subscribe() else {
                    return error("This lexebot keeps no log".to_owned());
                };
                self.logs = Some(rx);
                let lines =
                    recent.into_iter().map(|line| LocalReply::Log { line });
                return lines.map(ToCli::Local).collect();
            }
            FromCli::Local(
                request @ (LocalRequest::Folders
                | LocalRequest::Share { .. }
                | LocalRequest::Unshare { .. }),
            ) => {
                let Some(folders) = &home.folders else {
                    return error("This home shares no folders".to_owned());
                };
                let changed = match request {
                    LocalRequest::Share { path, access } =>
                        folders.share(&path, access).map(drop),
                    LocalRequest::Unshare { path } => folders.unshare(&path),
                    _ => Ok(()),
                };
                if let Err(why) = changed {
                    return error(why);
                }
                LocalReply::Folders {
                    shared: folders.list(),
                }
            }
        };
        vec![ToCli::Local(reply)]
    }

    /// The next log line, once the CLI asked for them.
    async fn next_log(&mut self) -> String {
        let Some(rx) = &mut self.logs else {
            return future::pending().await;
        };
        loop {
            match rx.recv().await {
                Ok(line) => return line,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) =>
                    return future::pending().await,
            }
        }
    }

    async fn write(
        write: &mut (impl AsyncWriteExt + Unpin),
        message: &ToCli,
    ) -> io::Result<()> {
        let mut line = serde_json::to_vec(message).expect("Serializes");
        line.push(b'\n');
        write.write_all(&line).await
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        self.home.disconnect(self.client);
    }
}

impl ChatSummary {
    fn of(model: &Model, chat: &Chat) -> Self {
        let head = chat.head.and_then(|head| model.node(&head));
        Self {
            chat: chat.id,
            home: chat.home,
            title: chat.title.clone(),
            model: chat.model.clone(),
            running: model.running(&chat.id),
            updated: head.map(|entry| entry.node.at),
        }
    }
}

mod helpers {
    use super::*;

    /// Says `reply` on `stream`, why the home waits, then holds it open
    /// until the CLI hangs up or the deadline passes. Meanwhile
    /// [`stop_daemon`] can read this daemon's pid from the connection, which
    /// it can't once this end has closed.
    pub(super) async fn waiting(mut stream: UnixStream, reply: LocalReply) {
        let reply = ToCli::Local(reply);
        if Conn::write(&mut stream, &reply).await.is_ok() {
            let mut byte = [0; 1];
            let hung_up = stream.read(&mut byte);
            let _ = tokio::time::timeout(Conn::FIRST_LINE, hung_up).await;
        }
    }

    /// Whether `chat` is none, or one of home `home`'s chats, made or asked
    /// for.
    pub(super) fn is_of(
        model: &Model,
        chat: Option<ChatId>,
        home: HomeId,
    ) -> bool {
        let Some(chat) = chat else { return true };
        match model.chat(&chat) {
            Some(made) => made.home == home,
            None => model
                .pending(&home)
                .any(|pending| pending.request.creates() == Some(chat)),
        }
    }
}
