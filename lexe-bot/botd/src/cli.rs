//! The CLI: talks to a running `botd` over its local socket.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, VecDeque},
    io::{self, Write},
    path::Path,
};

use anyhow::{Context, bail};
use lexe_bot_core::{
    ids::{ChatId, NodeId},
    log::{Node, Outcome, Part, Payload, RecordRef, Request},
    session::{DeltaField, Run, RunState, ToClient, ToHome},
};
use lexe_crypto::rng::SysRng;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    net::{
        UnixStream,
        unix::{OwnedReadHalf, OwnedWriteHalf},
    },
};

use crate::{
    local::{About, ChatSummary, FromCli, LocalReply, LocalRequest, ToCli},
    time,
};

/// A connection to `botd`'s local socket.
pub struct Connection {
    lines: Lines<BufReader<OwnedReadHalf>>,
    write: OwnedWriteHalf,
    /// What came while [`Self::reply`] waited for something else, in order.
    later: VecDeque<ToCli>,
    /// The home, as `botd` says first.
    pub about: About,
}

impl Connection {
    pub async fn open(socket: &Path) -> anyhow::Result<Self> {
        let stream = UnixStream::connect(socket).await.with_context(|| {
            let socket = socket.display();
            format!("No botd at {socket}; is it running?")
        })?;
        Self::on(stream).await
    }

    /// A connection on `stream`, once `botd` says who it is.
    async fn on(stream: UnixStream) -> anyhow::Result<Self> {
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
            later: VecDeque::new(),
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
        if let Some(message) = self.later.pop_front() {
            return Ok(Some(message));
        }
        self.read().await
    }

    async fn read(&mut self) -> anyhow::Result<Option<ToCli>> {
        let Some(line) = self.lines.next_line().await? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_str(&line)?))
    }

    /// Waits for a reply that `pick` takes, keeping the others for
    /// [`Self::recv`].
    async fn reply<T>(
        &mut self,
        mut pick: impl FnMut(&LocalReply) -> Option<T>,
    ) -> anyhow::Result<T> {
        loop {
            let message = self.read().await?.context("botd hung up")?;
            match &message {
                ToCli::Local(LocalReply::Error { message }) =>
                    bail!("{message}"),
                ToCli::Local(reply) =>
                    if let Some(picked) = pick(reply) {
                        return Ok(picked);
                    },
                ToCli::Session(_) => (),
            }
            self.later.push_back(message);
        }
    }

    /// Submits `request`, returning its name in the log.
    async fn submit(&mut self, request: Request) -> anyhow::Result<RecordRef> {
        self.send(LocalRequest::Submit { request }).await?;
        self.reply(|reply| match reply {
            LocalReply::Submitted { re } => Some(*re),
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
            LocalReply::Path { chat: of, nodes } if *of == chat =>
                Some(nodes.clone()),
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
    conn.send(ToHome::Watch { chat: None }).await?;
    let About {
        home,
        account,
        seq,
        halted,
        log,
        unauthentic,
        unauthentic_last,
    } = &conn.about;
    println!("home      {home}");
    println!("account   {account}");
    println!("log       read to {seq}");
    if let Some(why) = halted {
        println!("HALTED    {why}");
    }
    if let Some(why) = log {
        println!("LOG       {why}");
    }
    if *unauthentic > 0 {
        let last = unauthentic_last.iter().map(u64::to_string);
        let last = last.collect::<Vec<_>>().join(", ");
        println!("DROPPED   {unauthentic} records no writer signed, or that");
        println!("          don't open, the last at {last}");
    }
    loop {
        let message = conn.recv().await?.context("botd hung up")?;
        if let ToCli::Session(ToClient::Status { computer, runs }) = message {
            println!("computer  {computer:?}");
            for run in runs {
                let Run { chat, state, error } = run;
                let error = error.map(|e| format!(": {e}")).unwrap_or_default();
                println!("running   {chat} {state:?}{error}");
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
                Some((code.clone(), *expires_at)),
            _ => None,
        })
        .await?;
    let minutes = expires_at.saturating_sub(time::now_secs()) / 60;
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
            LocalReply::Chats { chats } => Some(chats.clone()),
            _ => None,
        })
        .await?;
    chats.sort_by_key(|chat| Reverse(chat.updated));
    for chat in chats {
        let here = if chat.home == conn.about.home {
            ""
        } else {
            " (another home)"
        };
        let running = if chat.running { " [running]" } else { "" };
        let ChatSummary { chat, title, .. } = chat;
        println!("{chat}  {title}{here}{running}");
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
    conn.send(ToHome::Watch { chat }).await?;
    if let Some(chat) = chat {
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
                let _ = io::stdout().flush();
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
                            Part::Text { text } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join("");
                    let label = if *is_error { "error" } else { "result" };
                    let text = text.trim_end();
                    println!("[{label}] {text}");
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

#[cfg(test)]
mod test {
    use lexe_bot_core::ids::{AccountNumber, HomeId, WriterId};
    use lexe_byte_array::ByteArray;

    use super::*;

    /// A reply waited for keeps what came before it, such as an answer.
    #[tokio::test]
    async fn a_reply_keeps_what_came_first() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        let about = About {
            home: HomeId::from_array([1; 16]),
            account: AccountNumber::new(1_234_567_890).unwrap(),
            seq: 0,
            halted: None,
            log: None,
            unauthentic: 0,
            unauthentic_last: Vec::new(),
        };
        let re = RecordRef {
            writer: WriterId::from_array([2; 16]),
            n: 0,
        };
        let chat = ChatId::from_array([3; 16]);
        let lines = [
            LocalReply::About(about),
            LocalReply::Answered {
                re,
                outcome: Outcome::Done,
            },
            LocalReply::Path {
                chat,
                nodes: Vec::new(),
            },
        ];
        for line in lines {
            let mut json = serde_json::to_vec(&ToCli::Local(line)).unwrap();
            json.push(b'\n');
            theirs.write_all(&json).await.unwrap();
        }

        let mut conn = Connection::on(ours).await.unwrap();
        assert!(conn.path(chat).await.unwrap().is_empty());
        let answered = conn.recv().await.unwrap().unwrap();
        let ToCli::Local(LocalReply::Answered { re: answered, .. }) = answered
        else {
            panic!("Not the answer");
        };
        assert_eq!(answered, re);
    }
}
