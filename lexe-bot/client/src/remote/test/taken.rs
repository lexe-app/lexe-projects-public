//! A chat whose home took its turn or is heard from, which shows working,
//! not waiting for its home, though the log may not have the chat: a cloud
//! home takes a new chat's turn while its computer starts, before which it
//! writes nothing.

use std::cell::{Cell, RefCell};

use lexe_bot_core::session::{DeltaField, Run, RunState};

use super::*;

/// A new chat's first message, whose first line is longer than a title.
const TEXT: &str = "Plan a long weekend in Lisbon for two, with a day trip to \
                    Sintra and a dinner by the sea";

/// The title a home gives the chat [`TEXT`] starts: its first line, cut.
const TITLE: &str =
    "Plan a long weekend in Lisbon for two, with a day trip to Si…";

/// A new chat on an online cloud home, asked for and in the server's log.
struct NewChat {
    client: Client,
    platform: Arc<TestPlatform>,
    watch: Watch,
    home: HomeId,
    chat: ChatId,
    /// The request that asks for it.
    re: RecordRef,
    /// What the home sends.
    sends: Arc<Mutex<Vec<ToClient>>>,
}

impl NewChat {
    async fn new() -> Self {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        let (_, sends) = lexebot_heard(&platform, &client, home);
        watch.until("online", online(home)).await;
        client.dispatch(Intent::Send {
            chat: None,
            text: TEXT.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        watch.until("the new chat", |w| w.chat.is_some()).await;
        let id = watch.chat.as_ref().unwrap().id.clone();
        watch
            .until("the new chat working", |w| working(w, &id))
            .await;
        let chat = id.parse::<ChatId>().unwrap();

        let writer = Writer::of(&client);
        let asked = || {
            let model = writer.read(&platform.servers());
            let mut pending = model.pending(&home);
            pending.find(|asked| asked.chat == Some(chat)).map(|a| a.re)
        };
        poll_until("the request in the log", async || asked().is_some()).await;
        Self {
            re: asked().expect("Asked"),
            client,
            platform,
            watch,
            home,
            chat,
            sends,
        }
    }

    /// Has the home take the turn while its computer starts: it reports
    /// the run and streams the answer, and writes nothing yet. Waits until
    /// the chat shows it.
    async fn take(&mut self) {
        let run = Run {
            chat: self.chat,
            state: RunState::Thinking,
            error: None,
        };
        let status = ToClient::Status {
            computer: ComputerState::Starting,
            runs: vec![run.clone()],
            sandbox: None,
            lexebot: None,
            update: None,
            halted: None,
            disk: None,
            changes_files: false,
            checks_writes: false,
            watches_files: false,
            has_trash: false,
            sets_secret_uses: false,
            stops_through: false,
            sets_effort: false,
            selects_model: false,
            shares_files: false,
            enforces_tee_only: false,
            incognito: false,
            no_computer: false,
            privacy_edit: None,
            reaches_outside_tee: false,
            enclaves: None,
        };
        let delta = ToClient::Delta {
            chat: self.chat,
            item: Self::reply(),
            field: DeltaField::Text,
            text: "Day one".to_owned(),
        };
        let sends = [status, ToClient::Run(run), delta];
        self.sends.lock().unwrap().extend(sends);
        let id = self.chat.to_string();
        self.watch.until("the turn taken", |w| taken(w, &id)).await;
    }

    /// Has the home report the run ended, as it does once the log took its
    /// answer, which the client may read later.
    fn end(&self) {
        let run = Run {
            chat: self.chat,
            state: RunState::Idle,
            error: None,
        };
        let status = ToClient::Status {
            computer: ComputerState::Ready,
            runs: Vec::new(),
            sandbox: None,
            lexebot: None,
            update: None,
            halted: None,
            disk: None,
            changes_files: false,
            checks_writes: false,
            watches_files: false,
            has_trash: false,
            sets_secret_uses: false,
            stops_through: false,
            sets_effort: false,
            selects_model: false,
            shares_files: false,
            enforces_tee_only: false,
            incognito: false,
            no_computer: false,
            privacy_edit: None,
            reaches_outside_tee: false,
            enclaves: None,
        };
        let sends = [ToClient::Run(run), status];
        self.sends.lock().unwrap().extend(sends);
    }

    /// Has the home write what it prepared for the turn, as it does once
    /// its computer is ready: the chat, and the user's message.
    fn prepare(&self) {
        let writer = Writer::of(&self.client);
        let mut servers = self.platform.servers();
        let body = Body::Chat {
            chat: self.chat,
            home: self.home,
            title: TITLE.to_owned(),
            model: None,
            effort: None,
            level: None,
            re: None,
        };
        writer.write(&mut servers, self.home.into(), body);
        let node = Node {
            id: NodeId::from_rng(&mut SysRng::new()),
            chat: self.chat,
            parent: None,
            at: 0,
            re: None,
            payload: Payload::User {
                text: TEXT.to_owned(),
                attachments: Vec::new(),
                author: self.re.writer,
                from: Some(self.re),
                tz: None,
            },
            harness: None,
        };
        writer.write(&mut servers, self.home.into(), Body::Node(node));
    }

    /// Has the home write the reply it streamed, and the turn's end.
    fn answer(&self) {
        let writer = Writer::of(&self.client);
        let mut servers = self.platform.servers();
        let parent = writer.read(&servers).chat(&self.chat).unwrap().head;
        let node = Node {
            id: Self::reply(),
            chat: self.chat,
            parent,
            at: 0,
            re: None,
            payload: Payload::Assistant {
                text: "Day one".to_owned(),
                reasoning: None,
                model: ModelId::from("glm-5.3"),
                usage: None,
            },
            harness: None,
        };
        writer.write(&mut servers, self.home.into(), Body::Node(node));
        let ack = Body::Ack {
            re: self.re,
            outcome: Outcome::Done,
            cut: false,
        };
        writer.write(&mut servers, self.home.into(), ack);
    }

    /// The reply the home streams.
    fn reply() -> NodeId {
        NodeId::from_array([7; 16])
    }
}

/// Whether `w` shows chat `id` thinking, open and in the list, under the
/// answer it streams.
fn taken(w: &Watch, id: &str) -> bool {
    let streams = w.blocks.iter().any(|block| {
        matches!(
            block.content,
            BlockContent::Assistant {
                streaming: true,
                ..
            }
        )
    });
    working(w, id) && streams
}

/// Whether `w` shows chat `id` thinking, open and in the list.
fn working(w: &Watch, id: &str) -> bool {
    shown_all(w, id, |pending, run| !pending && run == RunView::Thinking)
}

/// Whether `w` shows chat `id` idle, open and in the list.
fn idle(w: &Watch, id: &str) -> bool {
    shown_all(w, id, |pending, run| !pending && run == RunView::Idle)
}

/// Whether `w` shows chat `id` queued for its home, open and in the list,
/// with no answer.
fn queued(w: &Watch, id: &str) -> bool {
    let answer = w
        .blocks
        .iter()
        .any(|block| matches!(block.content, BlockContent::Assistant { .. }));
    shown_all(w, id, |pending, run| pending && run == RunView::Queued)
        && !answer
}

/// Whether `w` shows chat `id` pending or queued, open or in the list.
fn waiting(w: &Watch, id: &str) -> bool {
    let waits =
        |&(pending, run): &(bool, RunView)| pending || run == RunView::Queued;
    shown(w, id).iter().any(waits)
}

/// Whether `w` shows chat `id` open and in the list, each as `holds` of its
/// `pending` and run.
fn shown_all(
    w: &Watch,
    id: &str,
    holds: impl Fn(bool, RunView) -> bool,
) -> bool {
    let shown = shown(w, id);
    shown.len() == 2
        && shown.into_iter().all(|(pending, run)| holds(pending, run))
}

/// Chat `id`'s `pending` and run as `w` shows it, open and in the list.
fn shown(w: &Watch, id: &str) -> Vec<(bool, RunView)> {
    let open = w.chat.iter().map(|chat| (&chat.id, chat.pending, chat.run));
    let listed = w
        .chats
        .iter()
        .map(|chat| (&chat.id, chat.pending, chat.run));
    open.chain(listed)
        .filter(|(chat, ..)| *chat == id)
        .map(|(_, pending, run)| (pending, run))
        .collect()
}

/// A new chat that its home took shows thinking, not waiting for the home,
/// open and in the list, under the answer it streams, before the log has
/// the chat and after. Its title is its home's throughout.
#[tokio::test(start_paused = true)]
async fn shows_a_new_chat_taken_before_the_log_has_it() {
    let mut new = NewChat::new().await;
    new.take().await;

    new.prepare();
    let id = new.chat.to_string();
    let titles = RefCell::new(BTreeSet::new());
    let written = |w: &Watch| {
        let open = w.chat.iter().map(|chat| (&chat.id, &chat.title));
        let listed = w.chats.iter().map(|chat| (&chat.id, &chat.title));
        let ours = open.chain(listed).filter(|(chat, _)| **chat == id);
        titles
            .borrow_mut()
            .extend(ours.map(|(_, title)| title.clone()));
        taken(w, &id) && w.messages() == [(true, TEXT.to_owned())]
    };
    new.watch.until("the message in the log", written).await;
    // Those shown before the log had the chat, and after.
    assert_eq!(titles.into_inner(), BTreeSet::from([TITLE.to_owned()]));
}

/// A new chat that its home took waits for its home again, with nothing of
/// what streamed, once the home's session ends before the log has the chat.
#[tokio::test(start_paused = true)]
async fn a_new_chat_waits_again_once_its_home_goes() {
    let mut new = NewChat::new().await;
    new.take().await;

    new.platform.servers().lexebots.remove(&new.home);
    let id = new.chat.to_string();
    new.watch.until("waiting again", |w| queued(w, &id)).await;
}

/// A new chat whose home ended its turn before the log had the chat, and
/// then before it had the turn's end, never shows waiting for its home
/// again, open or in the list: its run shows idle until the log catches
/// up.
#[tokio::test(start_paused = true)]
async fn a_new_chat_stays_taken_once_its_run_ends() {
    let mut new = NewChat::new().await;
    new.take().await;
    let id = new.chat.to_string();
    let waited = Cell::new(false);
    let noted = |w: &Watch| {
        waited.set(waited.get() || waiting(w, &id));
        idle(w, &id)
    };

    new.end();
    new.watch.until("the run ended", noted).await;

    new.prepare();
    let written = |w: &Watch| w.messages() == [(true, TEXT.to_owned())];
    new.watch
        .until("the chat in the log", |w| noted(w) && written(w))
        .await;

    new.answer();
    let reply = NewChat::reply().to_string();
    let answered = |w: &Watch| w.last_reply() == Some(reply.as_str());
    new.watch
        .until("the turn's end in the log", |w| noted(w) && answered(w))
        .await;
    assert!(!waited.get());
}

/// A turn sent to a home whose open session was heard from shows working,
/// never waiting for its home, from its send until the log has it, though
/// the home hasn't reported it: in a chat of the log's and in a new one.
/// Once the session ends before the home took it, it waits again.
#[tokio::test(start_paused = true)]
async fn a_sent_turn_works_until_its_session_ends() {
    for new in [false, true] {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        lexebot_heard(&platform, &client, home);
        watch.until("online", online(home)).await;
        let chat = match new {
            true => None,
            false => {
                let chat = a_chat(&client, &platform, &mut watch, home).await;
                let chat = Some(chat.to_string());
                client.dispatch(Intent::OpenChat { chat: chat.clone() });
                chat
            }
        };
        client.dispatch(Intent::Send {
            chat,
            text: TEXT.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });

        // Whether a view since the send showed a chat waiting for its home.
        let waited = Cell::new(false);
        let noted = |w: &Watch| {
            let open = w.chat.iter().map(|chat| (chat.pending, chat.run));
            let listed = w.chats.iter().map(|chat| (chat.pending, chat.run));
            let waits = open
                .chain(listed)
                .any(|(pending, run)| pending || run == RunView::Queued);
            waited.set(waited.get() || waits);
            w.chat.is_some()
        };
        watch.until("the chat open", noted).await;
        let id = watch.chat.as_ref().unwrap().id.clone();
        let chat = id.parse::<ChatId>().unwrap();
        let writer = Writer::of(&client);
        let asked = || {
            let model = writer.read(&platform.servers());
            model.pending(&home).any(|asked| asked.chat == Some(chat))
        };
        watch
            .until("the turn in the log", |w| {
                noted(w) && working(w, &id) && asked()
            })
            .await;
        assert!(!waited.get());

        platform.servers().lexebots.remove(&home);
        let waits = |w: &Watch| {
            shown_all(w, &id, |pending, run| {
                pending == new && run == RunView::Queued
            })
        };
        watch.until("waiting again", waits).await;
    }
}
