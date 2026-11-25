//! A new chat whose home takes its turn before the log has the chat, as a
//! cloud home does while its computer starts, before which it writes
//! nothing.

use std::cell::RefCell;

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
        });
        watch.until("the new chat queued", |w| waits(w, None)).await;
        let chat = watch.chat.as_ref().unwrap().id.parse::<ChatId>();
        let chat = chat.unwrap();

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
        };
        let delta = ToClient::Delta {
            chat: self.chat,
            item: NodeId::from_array([7; 16]),
            field: DeltaField::Text,
            text: "Day one".to_owned(),
        };
        let sends = [status, ToClient::Run(run), delta];
        self.sends.lock().unwrap().extend(sends);
        let id = self.chat.to_string();
        self.watch.until("the turn taken", |w| taken(w, &id)).await;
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
            },
            harness: None,
        };
        writer.write(&mut servers, self.home.into(), Body::Node(node));
    }
}

/// Whether `w` shows chat `id` thinking, open and in the list, under the
/// answer it streams.
fn taken(w: &Watch, id: &str) -> bool {
    let thinking = |pending: bool, run| !pending && run == RunView::Thinking;
    let open = w
        .chat
        .as_ref()
        .is_some_and(|chat| chat.id == id && thinking(chat.pending, chat.run));
    let listed = w
        .chats
        .iter()
        .any(|chat| chat.id == id && thinking(chat.pending, chat.run));
    let streams = w.blocks.iter().any(|block| {
        matches!(
            block.content,
            BlockContent::Assistant {
                streaming: true,
                ..
            }
        )
    });
    open && listed && streams
}

/// Whether `w` shows the open chat, `id` if given, waiting for its home,
/// open and in the list, with no answer.
fn waits(w: &Watch, id: Option<&str>) -> bool {
    let queued = |pending: bool, run| pending && run == RunView::Queued;
    let Some(open) = w.chat.as_ref() else {
        return false;
    };
    let ours = id.is_none_or(|id| open.id == id);
    let listed = w
        .chats
        .iter()
        .any(|chat| chat.id == open.id && queued(chat.pending, chat.run));
    let answer = w
        .blocks
        .iter()
        .any(|block| matches!(block.content, BlockContent::Assistant { .. }));
    ours && queued(open.pending, open.run) && listed && !answer
}

/// A new chat that its home took shows thinking, not waiting for the home,
/// open and in the list, under the answer it streams, before the log has
/// the chat and after. Its title is its home's throughout.
#[tokio::test]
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
#[tokio::test]
async fn a_new_chat_waits_again_once_its_home_goes() {
    let mut new = NewChat::new().await;
    new.take().await;

    new.platform.servers().lexebots.remove(&new.home);
    let id = new.chat.to_string();
    new.watch
        .until("waiting again", |w| waits(w, Some(&id)))
        .await;
}
