//! The CLI: talks to a running `botd` over its local socket.

use std::{collections::BTreeSet, io::Write, path::Path};

use anyhow::{Context, bail};
use lexe_bot_core::{
    ids::{ChatId, NodeId},
    log::{Node, Outcome, Payload, RecordRef, Request},
    session::{DeltaField, RunState, ToClient, ToHome},
};
use lexe_crypto::rng::SysRng;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    net::{
        UnixStream,
        unix::{OwnedReadHalf, OwnedWriteHalf},
    },
};

use crate::local::{About, FromCli, LocalReply, LocalRequest, ToCli};

/// A connection to `botd`'s local socket.
pub struct Connection {
    lines: Lines<BufReader<OwnedReadHalf>>,
    write: OwnedWriteHalf,
    /// The home, as `botd` says first.
    pub about: About,
}

impl Connection {
    pub async fn open(socket: &Path) -> anyhow::Result<Self> {
        let stream = UnixStream::connect(socket).await.with_context(|| {
            format!("No botd at {}; is it running?", socket.display())
        })?;
        let (read, write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let first = lines.next_line().await?.context("botd hung up")?;
        let ToCli::Local(LocalReply::About(about)) =
            serde_json::from_str(&first)?
        else {
            bail!("botd didn't say who it is");
        };
        Ok(Self {
            lines,
            write,
            about,
        })
    }

    pub async fn send(
        &mut self,
        message: impl Into<FromCli>,
    ) -> anyhow::Result<()> {
        let mut line = serde_json::to_vec(&message.into())?;
        line.push(b'\n');
        self.write.write_all(&line).await?;
        Ok(())
    }

    /// The next line from `botd`; `None` once it hangs up.
    pub async fn recv(&mut self) -> anyhow::Result<Option<ToCli>> {
        let Some(line) = self.lines.next_line().await? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_str(&line)?))
    }

    /// Waits for a reply that `pick` takes, skipping others.
    async fn reply<T>(
        &mut self,
        mut pick: impl FnMut(LocalReply) -> Option<T>,
    ) -> anyhow::Result<T> {
        loop {
            match self.recv().await?.context("botd hung up")? {
                ToCli::Local(LocalReply::Error { message }) =>
                    bail!("{message}"),
                ToCli::Local(reply) =>
                    if let Some(picked) = pick(reply) {
                        return Ok(picked);
                    },
                ToCli::Session(_) => (),
            }
        }
    }

    /// Submits `request`, returning its name in the log.
    async fn submit(&mut self, request: Request) -> anyhow::Result<RecordRef> {
        self.send(LocalRequest::Submit { request }).await?;
        self.reply(|reply| match reply {
            LocalReply::Submitted { re } => Some(re),
            _ => None,
        })
        .await
    }

    /// Approves or denies the gated call `chat` waits on.
    async fn approve(
        &mut self,
        chat: ChatId,
        allow: bool,
    ) -> anyhow::Result<()> {
        let nodes = self.path(chat).await?;
        let Some(call) = nodes.last().filter(|node| {
            matches!(node.payload, Payload::ToolCall { gate: Some(_), .. })
        }) else {
            println!("Nothing waits for approval.");
            return Ok(());
        };
        let call = call.id;
        let request = Request::Approve {
            chat,
            call,
            allow,
            sig: None,
        };
        self.submit(request).await?;
        Ok(())
    }

    /// A request that sends `text` to `chat`, or starts a chat with it.
    fn message(&self, chat: Option<ChatId>, text: String) -> (ChatId, Request) {
        let attachments = Vec::new();
        let Some(chat) = chat else {
            let chat = ChatId::from_rng(&mut SysRng::new());
            let home = self.about.home;
            let model = None;
            let request = Request::NewChat {
                chat,
                home,
                text,
                attachments,
                model,
            };
            return (chat, request);
        };
        let request = Request::Send {
            chat,
            text,
            attachments,
        };
        (chat, request)
    }

    async fn path(&mut self, chat: ChatId) -> anyhow::Result<Vec<Node>> {
        self.send(LocalRequest::Path { chat }).await?;
        self.reply(|reply| match reply {
            LocalReply::Path { chat: of, nodes } if of == chat => Some(nodes),
            _ => None,
        })
        .await
    }
}

impl From<LocalRequest> for FromCli {
    fn from(request: LocalRequest) -> Self {
        Self::Local(request)
    }
}

impl From<ToHome> for FromCli {
    fn from(message: ToHome) -> Self {
        Self::Session(message)
    }
}

/// `botd status`.
pub async fn status(socket: &Path) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    let About {
        home,
        account,
        seq,
        halted,
    } = &conn.about;
    println!("home      {home}");
    println!("account   {account}");
    println!("log       read to {seq}");
    if let Some(why) = halted {
        println!("HALTED    {why}");
    }
    loop {
        let message = conn.recv().await?.context("botd hung up")?;
        if let ToCli::Session(ToClient::Status { computer, runs }) = message {
            println!("computer  {computer:?}");
            for run in runs {
                let error =
                    run.error.map(|e| format!(": {e}")).unwrap_or_default();
                println!("running   {} {:?}{error}", run.chat, run.state);
            }
            return Ok(());
        }
    }
}

/// `botd pair`.
pub async fn pair(socket: &Path) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    conn.send(LocalRequest::Pair).await?;
    let (code, expires_at) = conn
        .reply(|reply| match reply {
            LocalReply::PairCode { code, expires_at } =>
                Some((code, expires_at)),
            _ => None,
        })
        .await?;
    let minutes = expires_at.saturating_sub(crate::time::now_secs()) / 60;
    println!("Pairing code: {code}");
    println!("Type it on the new device within {minutes} minutes.");
    Ok(())
}

/// `botd chats`.
pub async fn chats(socket: &Path) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    conn.send(LocalRequest::Chats).await?;
    let mut chats = conn
        .reply(|reply| match reply {
            LocalReply::Chats { chats } => Some(chats),
            _ => None,
        })
        .await?;
    chats.sort_by_key(|chat| std::cmp::Reverse(chat.updated));
    for chat in chats {
        let here = if chat.home == conn.about.home {
            ""
        } else {
            " (another home)"
        };
        let running = if chat.running { " [running]" } else { "" };
        println!("{}  {}{here}{running}", chat.chat, chat.title);
    }
    Ok(())
}

/// `botd logs`: the daemon's log, followed.
pub async fn logs(socket: &Path) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    conn.send(LocalRequest::Logs).await?;
    while let Some(line) = conn.recv().await? {
        match line {
            ToCli::Local(LocalReply::Log { line }) => println!("{line}"),
            ToCli::Local(LocalReply::Error { message }) => bail!("{message}"),
            _ => (),
        }
    }
    Ok(())
}

/// `botd send`: sends `text` to `chat`, or to a new chat, and prints the
/// reply as it streams, until the home answers.
pub async fn send(
    socket: &Path,
    chat: Option<ChatId>,
    text: String,
) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    let (chat, request) = conn.message(chat, text);
    conn.send(ToHome::Watch { chat: Some(chat) }).await?;
    let re = conn.submit(request).await?;
    let mut view = View::new(Some(chat));
    view.mine.insert(re);
    loop {
        match conn.recv().await?.context("botd hung up")? {
            ToCli::Local(LocalReply::Answered {
                re: answered,
                outcome,
            }) if answered == re => {
                let nodes = conn.path(chat).await?;
                view.show_new(&nodes);
                view.end_line();
                return match outcome {
                    Outcome::Failed { message } => bail!("{message}"),
                    _ => Ok(()),
                };
            }
            ToCli::Session(message) => view.take(&mut conn, message).await?,
            _ => (),
        }
    }
}

/// `botd chat`: a chat in the terminal, `chat` or a new one.
pub async fn chat(socket: &Path, chat: Option<ChatId>) -> anyhow::Result<()> {
    let mut conn = Connection::open(socket).await?;
    let mut chat = chat;
    let mut view = View::new(chat);
    if let Some(chat) = chat {
        conn.send(ToHome::Watch { chat: Some(chat) }).await?;
        let nodes = conn.path(chat).await?;
        view.show_new(&nodes);
    }
    println!("Type a message; /stop, /approve, /deny or /quit.");
    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    loop {
        tokio::select! {
            line = stdin.next_line() => {
                let Some(line) = line? else { return Ok(()) };
                let line = line.trim();
                match (line, chat) {
                    ("", _) => (),
                    ("/quit", _) => return Ok(()),
                    ("/stop", Some(chat)) =>
                        conn.send(ToHome::Stop { chat }).await?,
                    ("/approve" | "/deny", Some(chat)) =>
                        conn.approve(chat, line == "/approve").await?,
                    (text, _) => {
                        let (to, request) = conn.message(chat, text.to_owned());
                        if chat.is_none() {
                            chat = Some(to);
                            view.chat = chat;
                            conn.send(ToHome::Watch { chat }).await?;
                        }
                        let re = conn.submit(request).await?;
                        view.mine.insert(re);
                    }
                }
            }
            line = conn.recv() => match line?.context("botd hung up")? {
                ToCli::Session(message) => view.take(&mut conn, message).await?,
                ToCli::Local(LocalReply::Answered {
                    outcome: Outcome::Failed { message }, ..
                }) => {
                    view.end_line();
                    println!("! {message}");
                }
                _ => (),
            },
        }
    }
}

/// A chat as the terminal shows it: each node once, and the reply's text
/// as it streams.
struct View {
    /// None until a new chat's first message.
    chat: Option<ChatId>,
    /// The requests sent from here, whose messages the terminal shows as
    /// typed.
    mine: BTreeSet<RecordRef>,
    shown: BTreeSet<NodeId>,
    /// The item whose text is being printed.
    streaming: Option<NodeId>,
}

impl View {
    fn new(chat: Option<ChatId>) -> Self {
        Self {
            chat,
            mine: BTreeSet::new(),
            shown: BTreeSet::new(),
            streaming: None,
        }
    }

    async fn take(
        &mut self,
        conn: &mut Connection,
        message: ToClient,
    ) -> anyhow::Result<()> {
        match message {
            ToClient::Delta {
                chat,
                item,
                field: DeltaField::Text,
                text,
            } if Some(chat) == self.chat => {
                if self.streaming != Some(item) {
                    self.end_line();
                    print!("bot: ");
                    self.streaming = Some(item);
                }
                print!("{text}");
                let _ = std::io::stdout().flush();
            }
            ToClient::Item { chat, node } if Some(chat) == self.chat => {
                if self.streaming == Some(node) {
                    self.shown.insert(node);
                }
                let nodes = conn.path(chat).await?;
                self.show_new(&nodes);
            }
            ToClient::Run(run) if Some(run.chat) == self.chat =>
                match run.state {
                    RunState::WaitingApproval => {
                        self.end_line();
                        println!("(waiting for /approve or /deny)");
                    }
                    RunState::Idle => self.end_line(),
                    _ => (),
                },
            _ => (),
        }
        Ok(())
    }

    /// Prints the nodes not yet shown.
    fn show_new(&mut self, nodes: &[Node]) {
        for node in nodes {
            if !self.shown.insert(node.id) {
                continue;
            }
            if self.streaming == Some(node.id) {
                continue;
            }
            self.end_line();
            match &node.payload {
                Payload::User { from: Some(re), .. }
                    if self.mine.contains(re) =>
                    (),
                Payload::User { text, .. } => println!("you: {text}"),
                Payload::Assistant { text, .. } => println!("bot: {text}"),
                Payload::ToolCall {
                    name, input, gate, ..
                } => {
                    let gated = if gate.is_some() {
                        " (needs approval)"
                    } else {
                        ""
                    };
                    println!("[{name} {input}]{gated}");
                }
                Payload::Approval { allow, .. } => {
                    let verdict = if *allow { "allowed" } else { "denied" };
                    println!("[{verdict}]");
                }
                Payload::ToolResult {
                    output, is_error, ..
                } => {
                    let text = output
                        .iter()
                        .filter_map(|part| match part {
                            lexe_bot_core::log::Part::Text { text } =>
                                Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("");
                    let label = if *is_error { "error" } else { "result" };
                    println!("[{label}] {}", text.trim_end());
                }
                Payload::Summary { text } => println!("[summary] {text}"),
                Payload::Effect { what, .. } => println!("[effect] {what}"),
                Payload::Unknown => (),
            }
        }
    }

    fn end_line(&mut self) {
        if self.streaming.take().is_some() {
            println!();
        }
    }
}
