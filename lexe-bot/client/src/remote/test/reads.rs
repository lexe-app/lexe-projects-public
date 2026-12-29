//! A reply the user didn't see happen marks its chat `unread`, on every
//! device, until they see it on one: the device whose user sees the chat
//! writes a `read`, once per reply, and none while they can't. One written
//! offline lands later, and the chat stays clear meanwhile. A turn that
//! ended before the account's first `read` never shows unread.

use super::*;

/// Turns that end before any read show nothing unread. Seeing one of
/// their chats writes the account's first read, after which a turn that
/// ends in a chat with no read of its own shows unread, and the other
/// chat from before stays clear, here and on a device signed in after.
#[tokio::test(start_paused = true)]
async fn reads_start_with_the_first() {
    let unseen = Unseen::new().await;
    let (chat, first, before) = (&unseen.chat, &unseen.first, &unseen.before);
    assert_eq!(unseen.reads(first).len(), 1);
    assert!(unseen.reads(before).is_empty());
    assert!(unseen.reads(chat).is_empty());

    let number = unseen.writer.account;
    let (_other, mut other_watch) =
        sign_in_elsewhere(&unseen.platform, number).await;
    other_watch.until("unread there", |w| unread(w, chat)).await;
    for watch in [&unseen.watch, &other_watch] {
        assert!(!unread(watch, first));
        assert!(!unread(watch, before));
    }
}

/// The device sees a reply as it comes, and writes one `read` of each.
/// While it says the user can't see the chat, though it is open, a reply
/// stays unread, and it writes nothing.
#[tokio::test(start_paused = true)]
async fn reads_each_reply_the_user_sees() {
    let mut unseen = Unseen::new().await;
    let chat = unseen.chat.clone();
    let ended = unseen.ended();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(unseen.reads(&chat).is_empty());

    unseen.view(Some(&chat));
    unseen.watch.until("read", |w| !unread(w, &chat)).await;
    unseen.until_reads(&chat, 1).await;
    // Told again, it writes no other.
    unseen.view(Some(&chat));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(unseen.reads(&chat), [ended]);

    // A reply that comes while the user sees the chat never shows unread.
    unseen.ask(Some(&chat), "Again").await;
    let ended = unseen.ended();
    unseen.until_reads(&chat, 2).await;
    unseen
        .watch
        .until("the reply", |w| {
            assert!(!unread(w, &chat), "Unread");
            w.last_reply().is_some() && w.messages().len() == 2
        })
        .await;
    assert_eq!(unseen.reads(&chat)[1], ended);

    unseen.view(None);
    unseen.ask(Some(&chat), "Third").await;
    unseen.watch.until("unread", |w| unread(w, &chat)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(unseen.reads(&chat).len(), 2);
}

/// Seen on another device, the chat shows read on this one too.
#[tokio::test(start_paused = true)]
async fn a_read_clears_the_chat_on_every_device() {
    let mut unseen = Unseen::new().await;
    let chat = unseen.chat.clone();
    let ended = unseen.ended();
    let number = unseen.writer.account;
    let (other, mut other_watch) =
        sign_in_elsewhere(&unseen.platform, number).await;
    other_watch
        .until("unread there", |w| unread(w, &chat))
        .await;

    other.dispatch(Intent::OpenChat {
        chat: Some(chat.clone()),
    });
    other.dispatch(Intent::Viewing {
        chat: Some(chat.clone()),
    });
    other_watch.until("read there", |w| !unread(w, &chat)).await;
    unseen.watch.until("read here", |w| !unread(w, &chat)).await;
    assert_eq!(unseen.reads(&chat), [ended]);
}

/// A `read` that can't be appended waits in the outbox, which keeps the
/// chat clear, until it lands.
#[tokio::test(start_paused = true)]
async fn an_offline_read_lands_later() {
    let mut unseen = Unseen::new().await;
    let chat = unseen.chat.clone();
    let ended = unseen.ended();
    unseen.platform.servers().refuse_appends = true;
    unseen.view(Some(&chat));
    unseen.watch.until("read", |w| !unread(w, &chat)).await;
    unseen
        .watch
        .until("offline", |w| {
            assert!(!unread(w, &chat), "Unread");
            matches!(w.sync(), Some(SyncState::Offline { .. }))
        })
        .await;
    assert!(unseen.reads(&chat).is_empty());

    unseen.platform.servers().refuse_appends = false;
    unseen.until_reads(&chat, 1).await;
    unseen
        .watch
        .until("live", |w| {
            assert!(!unread(w, &chat), "Unread");
            w.sync() == Some(&SyncState::Live)
        })
        .await;
    assert_eq!(unseen.reads(&chat), [ended]);
}

/// A turn the user stopped brings no reply to read, so its chat stays
/// clear.
#[tokio::test(start_paused = true)]
async fn a_stopped_turn_is_no_new_reply() {
    let mut unseen = Unseen::new().await;
    let chat = unseen.chat.clone();
    unseen.view(Some(&chat));
    unseen.watch.until("read", |w| !unread(w, &chat)).await;
    unseen.view(None);

    unseen.stop_a_turn(&chat).await;
    unseen.next_reply().await;
    assert!(!unread(&unseen.watch, &chat), "Unread");
}

/// A device signed up and live, with three chats its cloud home answered:
/// two before any read, which show nothing unread, of which the user then
/// saw `first`, and `chat` after, which the user didn't see, so that it
/// shows unread.
struct Unseen {
    client: Client,
    watch: Watch,
    platform: Arc<TestPlatform>,
    writer: Writer,
    home: HomeId,
    /// Answered before any read, and never seen.
    before: String,
    /// Answered before any read, and seen: the account's first read.
    first: String,
    /// Answered after the first read, and not seen.
    chat: String,
}

impl Unseen {
    async fn new() -> Self {
        let (client, platform, mut watch) = signed_up().await;
        let writer = Writer::of(&client);
        let home = cloud_home(&platform).await;
        watch
            .until("live", |w| w.sync() == Some(&SyncState::Live))
            .await;
        let mut unseen = Self {
            client,
            watch,
            platform,
            writer,
            home,
            before: String::new(),
            first: String::new(),
            chat: String::new(),
        };

        // Two turns end before any read: neither shows unread.
        unseen.before = unseen.ask(None, "Hi").await;
        unseen.first = unseen.ask(None, "Hey").await;
        unseen
            .watch
            .until("the answers", |w| {
                assert!(w.chats.iter().all(|c| !c.unread), "Unread");
                let ended = |c: &ChatSummary| c.held && c.run == RunView::Idle;
                w.chats.len() == 2 && w.chats.iter().all(ended)
            })
            .await;

        // Seeing one writes the account's first read.
        let first = unseen.first.clone();
        unseen.view(Some(&first));
        unseen.until_reads(&first, 1).await;
        unseen.view(None);

        let chat = unseen.ask(None, "Hello").await;
        unseen.watch.until("unread", |w| unread(w, &chat)).await;
        unseen.chat = chat;
        unseen
    }

    /// Sends `text` to `chat`, or a new chat, and has the home answer it:
    /// the chat, by its id.
    async fn ask(&mut self, chat: Option<&str>, text: &str) -> String {
        self.client.dispatch(Intent::Send {
            chat: chat.map(str::to_owned),
            text: text.to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        let (platform, writer, home) =
            (&self.platform, &self.writer, self.home);
        let mut asked = None;
        poll_until("the request", async || {
            let model = writer.read(&platform.servers());
            asked = model.pending(&home).next().and_then(|p| p.chat);
            asked.is_some()
        })
        .await;
        writer.answer(&mut platform.servers(), home);
        asked.expect("Asked").to_string()
    }

    /// Sends a message to `chat`, whose turn the home ends as the user
    /// stopped it.
    async fn stop_a_turn(&self, chat: &str) {
        self.client.dispatch(Intent::Send {
            chat: Some(chat.to_owned()),
            text: "Again".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        let (platform, writer, home) =
            (&self.platform, &self.writer, self.home);
        let mut re = None;
        poll_until("the request", async || {
            let model = writer.read(&platform.servers());
            re = model.pending(&home).next().map(|pending| pending.re);
            re.is_some()
        })
        .await;
        let ack = Body::Ack {
            re: re.expect("Asked"),
            outcome: Outcome::Stopped,
            cut: false,
        };
        writer.write(&mut platform.servers(), home.into(), ack);
    }

    /// Has a new chat answered, which comes after all before it in the log,
    /// and waits until it shows unread.
    async fn next_reply(&mut self) {
        let next = self.ask(None, "Next").await;
        self.watch
            .until("the next reply", |w| unread(w, &next))
            .await;
    }

    /// Tells the client which chat the user can see.
    fn view(&self, chat: Option<&str>) {
        self.client.dispatch(Intent::Viewing {
            chat: chat.map(str::to_owned),
        });
    }

    /// The records the log holds that its model accepts, in order, each
    /// with its sequence number.
    fn bodies(&self) -> Vec<(u64, Body)> {
        let servers = self.platform.servers();
        let pk = *self.writer.account_key.public_key();
        let mut model = Model::new(pk, servers.epochs.read);
        let entries = servers.logs.get(&self.writer.account).into_iter();
        entries
            .flatten()
            .filter_map(|entry| {
                let signed = self.writer.log_key.open_record(&entry.data.0);
                let accepted = model.apply(entry.seq, signed.ok()?).ok()?;
                Some((entry.seq, accepted.record.body))
            })
            .collect()
    }

    /// The sequence number of the last ack, which ended the last turn.
    fn ended(&self) -> u64 {
        let bodies = self.bodies().into_iter().rev();
        let mut acks =
            bodies.filter(|(_, body)| matches!(body, Body::Ack { .. }));
        acks.next().expect("A turn ended").0
    }

    /// How far each of `chat`'s `read`s in the log says it was seen, in
    /// order.
    fn reads(&self, chat: &str) -> Vec<u64> {
        let bodies = self.bodies().into_iter();
        bodies
            .filter_map(|(_, body)| match body {
                Body::Read { chat: read, seen } if read.to_string() == chat =>
                    Some(seen),
                _ => None,
            })
            .collect()
    }

    /// Waits until the log holds `count` reads of `chat`.
    async fn until_reads(&self, chat: &str, count: usize) {
        let what = format!("{count} reads");
        poll_until(&what, async || self.reads(chat).len() >= count).await;
    }
}

/// Whether the list shows `chat` unread.
fn unread(watch: &Watch, chat: &str) -> bool {
    watch.chats.iter().any(|c| c.id == chat && c.unread)
}
