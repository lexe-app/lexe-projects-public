//! A machine home's local socket: the session's messages as plain JSON
//! lines, with no handshake, since whoever can open the socket is the
//! machine's user. Besides those, it takes what only the machine's own CLI
//! asks: to submit a request as the home's own, a pairing code, the chats
//! and their paths, and the daemon's log.

use std::{
    fs, future, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{bail, ensure};
use lexe_bot_core::{
    ids::{AccountNumber, ChatId, HomeId, ModelId},
    log::{
        Body, Mode, Node, Outcome, RecordRef, Request,
        model::{Chat, Model},
    },
    session::{ToClient, ToHome},
};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::{broadcast, mpsc},
    task::JoinSet,
};

use crate::{
    home::Home,
    hub::{ClientId, Hub, Outbound},
    logging, time,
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
pub enum LocalRequest {
    /// Appends `request` to the log as the home's own. It must be of this
    /// home, as the log requires of a home's request.
    Submit { request: Request },
    /// Opens a pairing code, replacing any open one.
    Pair,
    /// The account's chats.
    Chats,
    /// A chat's nodes from its root to its head.
    Path { chat: ChatId },
    /// The daemon's latest log lines, and those to come.
    Logs,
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
    /// Whether every command asks for approval whatever the mode, as on a
    /// machine.
    pub commands_ask: bool,
    /// How many records were read that no writer signed, or that don't
    /// open, which only a writer's bug or the server's tampering makes.
    pub unauthentic: u64,
    /// The sequence numbers of the last few.
    pub unauthentic_last: Vec<u64>,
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

/// The socket at `path`, which only its owner may open, replacing any
/// left by an earlier run.
pub fn bind(path: &Path) -> io::Result<UnixListener> {
    let _ = fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(listener)
}

/// Stops each `botd` that answers on the socket at `path`, calling `stop`
/// with its pid, until none does. Fails if one still answers `patience`
/// after it was stopped.
pub async fn stop_all(
    path: &Path,
    patience: Duration,
    stop: impl Fn(u32),
) -> anyhow::Result<()> {
    let shown = path.display();
    while let Ok(stream) = UnixStream::connect(path).await {
        let pid = stream.peer_cred().ok().and_then(|cred| cred.pid());
        let pid = pid.and_then(|pid| u32::try_from(pid).ok());
        drop(stream);
        let Some(pid) = pid else {
            bail!("A botd answers at {shown}, and won't say who it is");
        };
        stop(pid);
        let deadline = tokio::time::Instant::now() + patience;
        while UnixStream::connect(path).await.is_ok() {
            ensure!(
                tokio::time::Instant::now() < deadline,
                "botd (pid {pid}) at {shown} doesn't stop; stop it, then try \
                 again",
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    Ok(())
}

/// Serves the socket at `path` for as long as the home runs.
pub async fn serve(home: Arc<Home>, listener: UnixListener, path: PathBuf) {
    let _bound = Bound::new(path);
    let mut conns = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => {
                    conns.spawn(Conn::serve(home.clone(), stream));
                }
                Err(error) => tracing::warn!("Local socket: {error}"),
            },
            Some(_) = conns.join_next() => (),
            () = home.stopped() => break,
        }
    }
}

/// The socket as bound, removed when [`serve`] ends or is cut off. A
/// `botd` that started since may have replaced it; that one is left, so
/// that a logout can still find and stop it.
struct Bound {
    path: PathBuf,
    id: Option<(u64, u64)>,
}

impl Bound {
    fn new(path: PathBuf) -> Self {
        let id = Self::file_id(&path);
        Self { path, id }
    }

    /// The device and inode of the file at `path`, if any.
    fn file_id(path: &Path) -> Option<(u64, u64)> {
        use std::os::unix::fs::MetadataExt;
        fs::symlink_metadata(path)
            .ok()
            .map(|meta| (meta.dev(), meta.ino()))
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        if self.id.is_some() && Self::file_id(&self.path) == self.id {
            let _ = fs::remove_file(&self.path);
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
            commands_ask: home.commands_ask(),
            unauthentic: unauthentic.count,
            unauthentic_last: unauthentic.last.into(),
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
            FromCli::Local(LocalRequest::Submit { request }) => {
                let id = home.id();
                let ours =
                    home.log.read(|model| helpers::is_of(model, &request, id));
                if !ours {
                    return error("Not a request of this home".to_owned());
                }
                let body = Body::Request { request, run: None };
                let re = match home.log.append(vec![body]).await {
                    Ok(refs) => refs[0],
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
                    return error("This botd keeps no log".to_owned());
                };
                self.logs = Some(rx);
                let lines =
                    recent.into_iter().map(|line| LocalReply::Log { line });
                return lines.map(ToCli::Local).collect();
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
        self.home.hub.disconnect(self.client);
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

    /// Whether `request` is of home `home`: it names the home, or it is
    /// about one of the home's chats, made or asked for.
    pub(super) fn is_of(
        model: &Model,
        request: &Request,
        home: HomeId,
    ) -> bool {
        if let Some(named) = request.named_home() {
            return named == home;
        }
        let Some(chat) = request.chat() else {
            return false;
        };
        let requested = || {
            model.pending(&home).any(|pending| {
                let makes = matches!(
                    pending.request,
                    Request::NewChat { .. } | Request::Fork { .. }
                );
                makes && pending.request.chat() == Some(chat)
            })
        };
        match model.chat(&chat) {
            Some(made) => made.home == home,
            None => requested(),
        }
    }
}
