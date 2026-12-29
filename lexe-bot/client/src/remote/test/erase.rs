//! Erasing a deleted chat: what the account shows of it, and the purges a
//! device sends and takes.

use std::iter;

use lexe_bot_core::log::{BlobRef, erase, model::Rejection};

use super::*;
use crate::{test_utils::Logged, view::NewChatView};

/// Longer than a device waits, in tests, for the log to stand still before
/// it plans a purge.
const QUIET: Duration = Duration::from_secs(1);

/// Whether the account's view says that deleting a chat erases it.
fn erases(w: &Watch) -> Option<bool> {
    match &w.session {
        Some(SessionView::Ready { account }) => Some(account.erases),
        _ => None,
    }
}

/// Whether the account's view says that clearing a memory erases its
/// entries.
fn erases_entries(w: &Watch) -> Option<bool> {
    match &w.session {
        Some(SessionView::Ready { account }) => Some(account.erases_entries),
        _ => None,
    }
}

/// Has lexe.bot erase deleted chats from each device's next connection,
/// and waits until `watch`'s device knows it.
pub(super) async fn start_erasing(platform: &TestPlatform, watch: &mut Watch) {
    {
        let mut servers = platform.servers();
        servers.erases = true;
        servers.live.clear();
    }
    watch.until("erasing", |w| erases(w) == Some(true)).await;
}

/// Has lexe.bot erase a memory's entries too from each device's next
/// connection, and waits until `watch`'s device knows it.
pub(super) async fn start_erasing_entries(
    platform: &TestPlatform,
    watch: &mut Watch,
) {
    platform.servers().erases_entries = true;
    start_erasing(platform, watch).await;
    watch
        .until("erasing entries", |w| erases_entries(w) == Some(true))
        .await;
}

/// Each purge in `writer`'s log that a reader takes, in log order: its
/// `n`, and the numbers it names.
fn purge_records(writer: &Writer, servers: &Servers) -> Vec<(u64, Vec<u64>)> {
    let pk = *writer.account_key.public_key();
    let mut model = Model::new(pk, servers.epochs.read);
    let log = servers.logs.get(&writer.account).into_iter().flatten();
    let purges = log.filter_map(|entry| {
        let signed = writer.log_key.open_record(&entry.data.0).ok()?;
        let record = model.apply(entry.seq, signed).ok()?.record;
        match record.body {
            Body::Purge { seqs, .. } => Some((record.n, seqs)),
            _ => None,
        }
    });
    let named = |(n, runs): (u64, Vec<(u64, u64)>)| {
        let named = runs.into_iter().flat_map(|(first, n)| first..first + n);
        (n, named.collect::<Vec<_>>())
    };
    purges.map(named).collect()
}

/// The numbers that each purge in `writer`'s log names, in log order, but
/// for those that name none.
fn purges(writer: &Writer, servers: &Servers) -> Vec<Vec<u64>> {
    let purges = purge_records(writer, servers).into_iter();
    let named = purges.map(|(_, named)| named);
    named.filter(|named| !named.is_empty()).collect()
}

/// The number of the record `name` in `writer`'s log.
fn seq_of(writer: &Writer, servers: &Servers, name: RecordRef) -> u64 {
    let pk = *writer.account_key.public_key();
    let mut model = Model::new(pk, servers.epochs.read);
    let mut log = servers.logs[&writer.account].iter();
    let found = log.find(|entry| {
        let signed = writer.log_key.open_record(&entry.data.0).unwrap();
        let applied = model.apply(entry.seq, signed);
        applied.is_ok_and(|applied| applied.record.as_ref() == name)
    });
    found.expect("In the log").seq
}

/// Whether lexe.bot holds a husk at `seq` of `writer`'s log.
fn is_husk(writer: &Writer, servers: &Servers, seq: u64) -> bool {
    let entry = &servers.logs[&writer.account][seq as usize - 1];
    let signed = writer.log_key.open_record(&entry.data.0).unwrap();
    let pk = writer.account_key.public_key();
    signed.husk_hash(pk, seq).is_some()
}

/// How many purges the devices sent.
fn purges_sent(servers: &Servers) -> usize {
    let urls = servers.urls.iter();
    urls.filter(|url| url.ends_with("/v1/log/purge")).count()
}

/// Has lexe.bot refuse purges as ones it doesn't take now.
fn refuse_purges(servers: &mut Servers) {
    let error = ErrorResponse::new(BotErrorKind::NotEnabled, "Not erasing");
    servers.refuse_on = Some(("/v1/log/purge", 404, error));
}

/// Has lexe.bot refuse purges as too many.
fn limit_purges(servers: &mut Servers) {
    let error = ErrorResponse::new(BotErrorKind::RateLimited, "Slow down");
    servers.refuse_on = Some(("/v1/log/purge", 429, error));
}

/// How many live sockets the devices opened.
fn live_sockets(servers: &Servers) -> usize {
    let clients = servers.clients.iter();
    clients.filter(|(url, _)| url == "/v1/log/live").count()
}

/// Whether an append is held.
fn appending(servers: &Servers) -> bool {
    servers.held.iter().any(|url| url.ends_with("/log/append"))
}

/// Lands the purge kept on its way, then the appends held meanwhile.
fn land_late(platform: &TestPlatform) {
    let now = platform.now_ms() / 1000;
    let mut servers = platform.servers();
    servers.land_delayed(now);
    servers.hold_appends = false;
}

/// How many records `client`'s outbox holds.
fn outbox(client: &Client) -> usize {
    client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        account.state.outbox.len()
    })
}

/// How many purges let go `client`'s device remembers.
fn let_go(client: &Client) -> usize {
    client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        account.state.let_go.len()
    })
}

/// Writes a message to `chat`.
fn send(client: &Client, chat: ChatId) {
    client.dispatch(Intent::Send {
        chat: Some(chat.to_string()),
        text: "After".to_owned(),
        model: None,
        effort: None,
        attachments: Vec::new(),
        bot: None,
    });
}

/// Has `client` let its purge of `chat` go: the first send goes
/// unanswered and stays on its way, the second is refused, and a message
/// to `other` is written behind it, whose append is held.
async fn let_purge_go(
    client: &Client,
    platform: &TestPlatform,
    chat: ChatId,
    other: ChatId,
) {
    {
        let mut servers = platform.servers();
        servers.delay_purge = true;
        refuse_purges(&mut servers);
    }
    client.dispatch(Intent::Delete {
        chat: chat.to_string(),
    });
    servers_hold(platform, "the refusal", |s| purges_sent(s) == 2).await;
    platform.servers().hold_appends = true;
    send(client, other);
    servers_hold(platform, "the append", appending).await;
    assert_eq!(let_go(client), 1);
}

/// Stops `client`'s device while its append is held, which then goes
/// unanswered, and starts it again from what it stored, until it appends
/// its outbox again, held.
async fn restart(
    client: Client,
    watch: Watch,
    platform: &Arc<TestPlatform>,
) -> (Client, Watch) {
    let held = |s: &Servers| {
        let held = s.held.iter();
        held.filter(|url| url.ends_with("/log/append")).count()
    };
    let before = held(&platform.servers());
    drop((client, watch));
    {
        let mut servers = platform.servers();
        servers.kill_bot(Down::Unanswered);
        servers.hold_appends = false;
    }
    let lost = |s: &Servers| {
        s.unanswered.iter().any(|url| url.ends_with("/log/append"))
    };
    servers_hold(platform, "the lost append", lost).await;
    {
        let mut servers = platform.servers();
        servers.bot_down = None;
        servers.hold_appends = true;
    }

    let client = Client::new(config(), platform.clone()).unwrap();
    let watch = Watch::new(&client);
    servers_hold(platform, "the append again", |s| held(s) > before).await;
    (client, watch)
}

/// Whether `device`'s replica holds husks at each of `seqs`.
pub(super) async fn holds_husks(
    device: &TestPlatform,
    writer: &Writer,
    seqs: &[u64],
) -> bool {
    let pk = writer.account_key.public_key();
    let replica = device.native.load_log(0, u32::MAX, usize::MAX);
    let replica = replica.await.unwrap();
    seqs.iter().all(|&seq| {
        let Some(KeptData::Signed(sealed)) =
            replica.get(seq as usize - 1).map(|kept| &kept.data)
        else {
            return false;
        };
        let signed = writer.log_key.open_record(sealed);
        signed.is_ok_and(|signed| signed.husk_hash(pk, seq).is_some())
    })
}

/// A request for a new chat on `home`.
fn new_chat(home: HomeId) -> Body {
    let request = Request::NewChat {
        chat: ChatId::from_rng(&mut SysRng::new()),
        text: "Hi".to_owned(),
        attachments: Vec::new(),
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
    };
    Body::Request {
        home,
        chat: None,
        request,
        run: None,
        trial: None,
    }
}

/// A chat of `home`'s, `nodes` messages long.
pub(super) fn long_chat(chat: ChatId, home: HomeId, nodes: usize) -> Vec<Body> {
    let title = Body::Chat {
        chat,
        home,
        title: "Long".to_owned(),
        model: None,
        effort: None,
        level: None,
        re: None,
    };
    let mut parent = None;
    let nodes = (0..nodes).map(|i| {
        let id = NodeId::from_rng(&mut SysRng::new());
        let payload = Payload::User {
            text: format!("Message {i}"),
            attachments: Vec::new(),
            author: home.into(),
            from: None,
            tz: None,
        };
        Body::Node(Node {
            id,
            chat,
            parent: parent.replace(id),
            at: 1_700_000_000_000 + i as u64,
            re: None,
            payload,
            harness: None,
        })
    });
    iter::once(title).chain(nodes).collect()
}

impl Writer {
    /// Purges the records at `seqs` as another device does: puts their husks
    /// in their places, each naming its record's hash, or a wrong one if
    /// `spoiled`, and appends the purge.
    pub(super) fn purge(
        &self,
        servers: &mut Servers,
        seqs: &[u64],
        spoiled: bool,
    ) {
        let pk = self.account_key.public_key();
        let log = servers.logs.get_mut(&self.account).unwrap();
        for &seq in seqs {
            let entry = &mut log[seq as usize - 1];
            let sealed = &entry.data.0;
            let signed = self.log_key.open_record(sealed).unwrap();
            let mut hash = erase::entry_hash(pk, seq, sealed, Some(&signed));
            if spoiled {
                hash[0] ^= 1;
            }
            let husk = erase::husk(&signed, seq, hash).unwrap();
            let key = &self.account_key;
            let husk = self.log_key.seal_record(&mut SysRng::new(), key, &husk);
            entry.data = SealedRecord(husk.unwrap());
        }
        let purged = servers.purged.entry(self.account).or_default();
        purged.extend(seqs);
        let body = Body::Purge {
            seqs: seqs.iter().map(|&seq| (seq, 1)).collect(),
            blobs: Vec::new(),
        };
        self.write(servers, Self::device(), body);
    }
}

/// The account says whether lexe.bot erases deleted chats as the log's
/// reads and its live socket say: not until one says so, and no longer
/// once one doesn't.
#[tokio::test(start_paused = true)]
async fn the_account_says_whether_chats_are_erased() {
    let (_client, platform, mut watch) = signed_up().await;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(erases(&watch), Some(false));

    // The socket closes, and the next connection's read says it.
    for erasing in [true, false] {
        {
            let mut servers = platform.servers();
            servers.erases = erasing;
            servers.live.clear();
        }
        watch
            .until("the flag", |w| erases(w) == Some(erasing))
            .await;
    }
}

/// A chat deleted on one device is erased on each: that device purges its
/// records, once, another device live meanwhile puts the husks in place of
/// what it holds, and one signed in later reads the husks as they are. An
/// erased chat still counts as one the account had, so a new chat starts
/// from the plain page there too.
#[tokio::test(start_paused = true)]
async fn a_deleted_chat_is_erased_on_every_device() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let number = writer.account;
    let (_b, mut b_watch, b_device) =
        sign_in_elsewhere_with(&platform, number, config()).await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    let id = chat.to_string();
    b_watch
        .until("the chat", |w| w.chats.iter().any(|c| c.id == id))
        .await;

    a.dispatch(Intent::Delete { chat: id });
    servers_hold(&platform, "the purge", |s| purges(&writer, s).len() == 1)
        .await;
    let erased = purges(&writer, &platform.servers()).remove(0);
    assert!(writer.read(&platform.servers()).owed().is_empty());
    poll_until("A's husks", async || {
        holds_husks(&platform, &writer, &erased).await
    })
    .await;
    poll_until("B's husks", async || {
        holds_husks(&b_device, &writer, &erased).await
    })
    .await;

    // C reads the husks in place, and owes nothing.
    let (_c, mut c_watch, c_device) =
        sign_in_elsewhere_with(&platform, number, config()).await;
    c_watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    // The log shows live before the device has stored what it read.
    poll_until("C's husks", async || {
        holds_husks(&c_device, &writer, &erased).await
    })
    .await;
    tokio::time::sleep(QUIET).await;
    assert_eq!(purges(&writer, &platform.servers()).len(), 1);
    while let Some(Some(update)) = c_watch.updates.next().now_or_never() {
        c_watch.apply(update);
    }
    let home = home.to_string();
    let shown = c_watch.homes.iter().find(|h| h.id == home);
    let new_chat = shown.map(|h| &h.new_chat);
    let plain = matches!(new_chat, Some(NewChatView::Plain { .. }));
    assert!(plain, "{new_chat:?}");
    for watch in [&watch, &b_watch, &c_watch] {
        assert_eq!(watch.errors, []);
    }
}

/// A device that read another's purge, but restarted before it fetched
/// the husks, finds what is left to fetch in its replica, and fetches it.
#[tokio::test(start_paused = true)]
async fn a_device_fetches_the_husks_after_a_restart() {
    let (client, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&client);
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) =
        an_answered_chat(&client, &platform, &mut watch, home).await;

    // The device reads the purge, but its read of the husks waits.
    platform.servers().hold_log_reads = true;
    {
        let mut servers = platform.servers();
        writer.write(&mut servers, Writer::device(), Body::Delete { chat });
        let owed = writer.read(&servers).owed();
        let seqs = owed.seqs().iter().copied().collect::<Vec<_>>();
        writer.purge(&mut servers, &seqs, false);
    }
    let fetching = |s: &Servers| s.held.iter().any(|u| u.contains("/log/read"));
    servers_hold(&platform, "the fetch", fetching).await;
    let erased = purges(&writer, &platform.servers()).remove(0);
    assert!(!holds_husks(&platform, &writer, &erased).await);

    drop((client, watch));
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    platform.servers().hold_log_reads = false;
    poll_until("the husks", async || {
        holds_husks(&platform, &writer, &erased).await
    })
    .await;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(watch.errors, []);
    assert_eq!(purges_sent(&platform.servers()), 0);
}

/// A purge refused as the log moved past it is planned again once the
/// device read on, and lands.
#[tokio::test(start_paused = true)]
async fn a_purge_the_log_moved_past_is_planned_again() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;

    platform.servers().hold_purges = true;
    a.dispatch(Intent::Delete {
        chat: chat.to_string(),
    });
    let held = |s: &Servers| s.held.iter().any(|u| u.ends_with("/log/purge"));
    servers_hold(&platform, "the held purge", held).await;
    {
        let mut servers = platform.servers();
        writer.write(&mut servers, Writer::device(), new_chat(home));
        servers.hold_purges = false;
    }
    servers_hold(&platform, "the purge", |s| purges(&writer, s).len() == 1)
        .await;
    assert_eq!(purges_sent(&platform.servers()), 2);
    assert!(writer.read(&platform.servers()).owed().is_empty());
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(watch.errors, []);
}

/// While lexe.bot doesn't erase, a deleted chat stays. A purge refused as
/// lexe.bot stopped erasing waits, unshown, for the next connection, and
/// the first that erases erases the chat, as one deleted before this
/// release.
#[tokio::test(start_paused = true)]
async fn a_chat_deleted_while_lexe_bot_does_not_erase_is_erased_later() {
    let (a, platform, mut watch) = signed_up().await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    a.dispatch(Intent::Delete {
        chat: chat.to_string(),
    });
    let deleted = |s: &Servers| writer.read(s).chat(&chat).is_none();
    servers_hold(&platform, "the deletion", deleted).await;
    tokio::time::sleep(QUIET).await;
    assert_eq!(purges_sent(&platform.servers()), 0);

    // lexe.bot says that it erases, then refuses the purge as it doesn't.
    platform.servers().hold_purges = true;
    start_erasing(&platform, &mut watch).await;
    let held = |s: &Servers| s.held.iter().any(|u| u.ends_with("/log/purge"));
    servers_hold(&platform, "the held purge", held).await;
    {
        let mut servers = platform.servers();
        servers.erases = false;
        servers.hold_purges = false;
    }
    servers_hold(&platform, "the refusal", |s| purges_sent(s) == 1).await;
    tokio::time::sleep(QUIET).await;
    assert_eq!(purges_sent(&platform.servers()), 1);
    assert!(purges(&writer, &platform.servers()).is_empty());

    // The next connection erases it.
    {
        let mut servers = platform.servers();
        servers.erases = true;
        servers.live.clear();
    }
    servers_hold(&platform, "the purge", |s| purges(&writer, s).len() == 1)
        .await;
    assert!(writer.read(&platform.servers()).owed().is_empty());
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(watch.errors, []);
}

/// While lexe.bot erases deleted chats but not a memory's entries, a removed
/// entry's text stays as a deleted chat goes. The first connection that says
/// lexe.bot erases entries too erases it.
#[tokio::test(start_paused = true)]
async fn a_removed_entry_is_erased_only_once_lexe_bot_erases_entries() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let add = {
        let mut servers = platform.servers();
        let op = EntryOp::Add {
            text: "Has a cat".to_owned(),
            of: None,
        };
        let body = Body::MemoryEntry { home, op };
        let name = writer.write(&mut servers, Writer::device(), body);
        let entry = EntryId::of_add(name);
        let op = EntryOp::Remove { entry };
        let body = Body::MemoryEntry { home, op };
        writer.write(&mut servers, Writer::device(), body);
        seq_of(&writer, &servers, name)
    };

    // The chat's purge goes `after` both records, so the device has read
    // them, and leaves the entry.
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    a.dispatch(Intent::Delete {
        chat: chat.to_string(),
    });
    servers_hold(&platform, "the chat's purge", |s| {
        purges(&writer, s).len() == 1
    })
    .await;
    let sent = purges_sent(&platform.servers());
    tokio::time::sleep(QUIET).await;
    {
        let servers = platform.servers();
        assert_eq!(purges_sent(&servers), sent);
        let purges = purges(&writer, &servers);
        assert!(!purges.iter().flatten().any(|&seq| seq == add));
        assert!(!is_husk(&writer, &servers, add));
    }

    start_erasing_entries(&platform, &mut watch).await;
    servers_hold(&platform, "the entry's purge", |s| {
        purges(&writer, s).iter().flatten().any(|&seq| seq == add)
    })
    .await;
    {
        let servers = platform.servers();
        assert!(is_husk(&writer, &servers, add));
        assert!(writer.read(&servers).owed().is_empty());
    }
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(watch.errors, []);
}

/// A purge refused as too many goes again on the same connection once a
/// random 60 to 120 s have passed, and lands.
#[tokio::test(start_paused = true)]
async fn a_rate_limited_purge_goes_again_after_a_wait() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    let sockets = live_sockets(&platform.servers());

    limit_purges(&mut platform.servers());
    a.dispatch(Intent::Delete {
        chat: chat.to_string(),
    });
    servers_hold(&platform, "the refusal", |s| purges_sent(s) == 1).await;
    platform.servers().refuse_on = None;
    tokio::time::sleep(Duration::from_secs(59)).await;
    assert_eq!(purges_sent(&platform.servers()), 1);
    tokio::time::sleep(Duration::from_secs(62)).await;
    servers_hold(&platform, "the purge", |s| purges(&writer, s).len() == 1)
        .await;
    {
        let servers = platform.servers();
        assert_eq!(purges_sent(&servers), 2);
        assert_eq!(live_sockets(&servers), sockets);
        assert!(writer.read(&servers).owed().is_empty());
    }
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(watch.errors, []);
}

/// A message written while a purge refused as too many waits lets the
/// purge go, and lands; once the wait ends, a new purge, of a new `n`,
/// erases the chat.
#[tokio::test(start_paused = true)]
async fn a_record_written_while_a_purge_waits_lets_it_go() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    let (other, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;

    limit_purges(&mut platform.servers());
    a.dispatch(Intent::Delete {
        chat: chat.to_string(),
    });
    servers_hold(&platform, "the refusal", |s| purges_sent(s) == 1).await;
    send(&a, other);
    let sent = |s: &Servers| writer.read(s).pending(&home).count() == 1;
    servers_hold(&platform, "the message", sent).await;
    poll_until("the outbox", async || outbox(&a) == 0).await;
    poll_until("forgotten", async || let_go(&a) == 0).await;
    assert_eq!(purges_sent(&platform.servers()), 1);

    platform.servers().refuse_on = None;
    tokio::time::sleep(Duration::from_secs(121)).await;
    servers_hold(&platform, "the purge", |s| purges(&writer, s).len() == 1)
        .await;
    let records = purge_records(&writer, &platform.servers());
    let [(let_go_n, named), (n, _)] = &records[..] else {
        panic!("Not two purges: {records:?}");
    };
    assert!(named.is_empty());
    assert!(n > let_go_n);
    assert!(writer.read(&platform.servers()).owed().is_empty());
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(watch.errors, []);
}

/// A purge refused for good, here as naming a record past the log's end,
/// stops purges for the connection, and the warning says only the
/// refusal's kind and code, as its words may name the log's numbers.
#[tokio::test(start_paused = true)]
async fn a_refused_purge_is_logged_by_its_kind_and_code() {
    let (logged, _capture) = Logged::capture();
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;

    let error =
        ErrorResponse::new(BotErrorKind::Rejection, "Husk 12 is after 11");
    platform.servers().refuse_on = Some(("/v1/log/purge", 400, error));
    a.dispatch(Intent::Delete {
        chat: chat.to_string(),
    });
    servers_hold(&platform, "the refusal", |s| purges_sent(s) == 1).await;
    tokio::time::sleep(Duration::from_secs(150)).await;
    assert_eq!(purges_sent(&platform.servers()), 1);

    let code = BotErrorKind::Rejection.code();
    let logged = logged.text();
    let warned = logged.lines().filter(|line| line.contains("a purge"));
    let said = format!(
        "WARN message=lexe.bot refused a purge kind=Some(Rejection) \
         code={code}"
    );
    assert_eq!(warned.collect::<Vec<_>>(), [said]);
    assert!(!logged.contains("Husk 12"), "{logged}");
}

/// A purge whose husk doesn't stand for the record the device holds there
/// refuses the log, as one that differs.
#[tokio::test(start_paused = true)]
async fn a_husk_of_another_record_refuses_the_log() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    {
        let mut servers = platform.servers();
        writer.write(&mut servers, Writer::device(), Body::Delete { chat });
        let owed = writer.read(&servers).owed();
        let seqs = owed.seqs().iter().copied().collect::<Vec<_>>();
        writer.purge(&mut servers, &seqs, true);
    }
    let refused =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Refused { .. }));
    watch.until("refused", refused).await;
    let Some(SyncState::Refused { error }) = watch.sync() else {
        unreachable!("Refused");
    };
    let message = &error.message;
    let differs = "lexe.bot's server has a different copy";
    assert!(message.starts_with(differs), "{message}");
    assert_eq!(purges_sent(&platform.servers()), 0);
}

/// A record of this device's that another device erased before this one
/// read it back is found landed, by its husk.
#[tokio::test(start_paused = true)]
async fn a_record_erased_before_its_writer_read_it_is_found_landed() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;

    // The device's message lands, but the socket doesn't say so.
    platform.servers().mute_live = true;
    a.dispatch(Intent::Send {
        chat: Some(chat.to_string()),
        text: "Bye".to_owned(),
        model: None,
        effort: None,
        attachments: Vec::new(),
        bot: None,
    });
    let sent = |s: &Servers| writer.read(s).pending(&home).count() == 1;
    servers_hold(&platform, "the message", sent).await;
    {
        let mut servers = platform.servers();
        writer.write(&mut servers, Writer::device(), Body::Delete { chat });
        let owed = writer.read(&servers).owed();
        let seqs = owed.seqs().iter().copied().collect::<Vec<_>>();
        writer.purge(&mut servers, &seqs, false);
        servers.mute_live = false;
        servers.live.clear();
    }
    let erased = purges(&writer, &platform.servers()).remove(0);
    poll_until("the husks", async || {
        holds_husks(&platform, &writer, &erased).await
    })
    .await;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(outbox(&a), 0);
    assert_eq!(watch.errors, []);
    assert_eq!(purges_sent(&platform.servers()), 0);
}

/// Deleting a chat that another was forked from erases none of what the
/// fork still shows.
#[tokio::test(start_paused = true)]
async fn a_fork_keeps_the_history_it_shows() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, user, reply) =
        an_answered_chat(&a, &platform, &mut watch, home).await;
    let fork = ChatId::from_rng(&mut SysRng::new());
    {
        let mut servers = platform.servers();
        let title = "Fork".to_owned();
        let body = Body::Chat {
            chat: fork,
            home,
            title,
            model: None,
            effort: None,
            level: None,
            re: None,
        };
        writer.write(&mut servers, home.into(), body);
        let body = Body::Head {
            chat: fork,
            head: Some(reply),
            re: None,
        };
        writer.write(&mut servers, home.into(), body);
    }
    let fork_id = fork.to_string();
    watch
        .until("the fork", |w| w.chats.iter().any(|c| c.id == fork_id))
        .await;

    a.dispatch(Intent::Delete {
        chat: chat.to_string(),
    });
    servers_hold(&platform, "the purge", |s| purges(&writer, s).len() == 1)
        .await;
    {
        let servers = platform.servers();
        let erased = purges(&writer, &servers).remove(0);
        let model = writer.read(&servers);
        for node in [user, reply] {
            assert!(!erased.contains(&model.node(&node).unwrap().seq));
        }
        let path = model.path(&fork);
        let Payload::User { text, .. } = &path[0].payload else {
            panic!("Not a user's message");
        };
        assert_eq!(text, "Hi");
    }
    a.dispatch(Intent::OpenChat {
        chat: Some(fork_id),
    });
    let shown = reply.to_string();
    watch
        .until("the reply", |w| w.last_reply() == Some(shown.as_str()))
        .await;
    assert_eq!(watch.errors, []);
}

/// More owed than one purge takes goes in several.
#[tokio::test(start_paused = true)]
async fn a_long_chat_is_erased_in_several_purges() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let chat = ChatId::from_rng(&mut SysRng::new());
    let nodes = PurgeRequest::MAX_HUSKS + 10;
    {
        let mut servers = platform.servers();
        writer.write_all(
            &mut servers,
            home.into(),
            long_chat(chat, home, nodes),
        );
        writer.write(&mut servers, Writer::device(), Body::Delete { chat });
    }
    let account = writer.account;
    let erased = |s: &Servers| s.purged.get(&account).map_or(0, BTreeSet::len);
    servers_hold(&platform, "the purges", |s| erased(s) == nodes + 1).await;
    let purges = purges(&writer, &platform.servers());
    let lens = purges.iter().map(Vec::len).collect::<Vec<_>>();
    assert_eq!(
        lens,
        [PurgeRequest::MAX_HUSKS, nodes + 1 - PurgeRequest::MAX_HUSKS]
    );
    assert!(writer.read(&platform.servers()).owed().is_empty());
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(watch.errors, []);
}

/// A record owed that this release can't husk, a request whose model's id
/// is too long for its husk, is set aside with one warning: the device
/// erases what else is owed, but not the file the record refers to, and
/// goes on to erase a chat deleted later.
#[tokio::test(start_paused = true)]
async fn a_record_that_cant_be_husked_is_set_aside() {
    let (logged, _capture) = Logged::capture();
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let account = writer.account;
    let home = *platform.servers().homes.keys().next().unwrap();
    let file = BlobRef {
        hash: BlobHash::from_array([7; 32]),
        name: None,
        media_type: "image/png".to_owned(),
        size: 1,
        rest: Default::default(),
    };

    // Owed: chat `before`'s record, the request for chat `held`, and the
    // message in it, both with the file. `held`'s own record holds nothing.
    let before = ChatId::from_rng(&mut SysRng::new());
    let held = ChatId::from_rng(&mut SysRng::new());
    let mut owed = Vec::new();
    {
        let mut servers = platform.servers();
        let mut write = |writer_id: WriterId, body, is_owed: bool| {
            writer.write(&mut servers, writer_id, body);
            if is_owed {
                owed.push(servers.logs[&account].len() as u64);
            }
        };
        let chat = |chat, title: &str| Body::Chat {
            chat,
            home,
            title: title.to_owned(),
            model: None,
            effort: None,
            level: None,
            re: None,
        };
        write(home.into(), chat(before, "Before"), true);
        let request = Request::NewChat {
            chat: held,
            text: "Hi".to_owned(),
            attachments: vec![file.clone()],
            model: Some(ModelId("m".repeat(PurgeRequest::MAX_HUSK_LEN))),
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
        };
        let asked = Body::Request {
            home,
            chat: None,
            request,
            run: None,
            trial: None,
        };
        write(Writer::device(), asked, true);
        write(home.into(), chat(held, ""), false);
        let payload = Payload::User {
            text: "Hi".to_owned(),
            attachments: vec![file.clone()],
            author: home.into(),
            from: None,
            tz: None,
        };
        let node = Node {
            id: NodeId::from_rng(&mut SysRng::new()),
            chat: held,
            parent: None,
            at: 1_700_000_000_000,
            re: None,
            payload,
            harness: None,
        };
        write(home.into(), Body::Node(node), true);
        for chat in [before, held] {
            write(Writer::device(), Body::Delete { chat }, false);
        }
        servers.blobs.insert((account, file.hash), vec![1]);
        let model = writer.read(&servers);
        assert_eq!(model.owed().seqs(), &BTreeSet::from_iter(owed.clone()));
    }

    // The request stays owed, with the file.
    let (first, request, message) = (owed[0], owed[1], owed[2]);
    let left = |s: &Servers| {
        let owed = writer.read(s).owed();
        assert_eq!(owed.seqs(), &BTreeSet::from([request]));
        assert_eq!(owed.blobs().collect::<Vec<_>>(), [&file.hash]);
        assert!(s.blobs.contains_key(&(account, file.hash)));
    };
    servers_hold(&platform, "the purge", |s| purges(&writer, s).len() == 1)
        .await;
    assert_eq!(purges(&writer, &platform.servers()), [[first, message]]);
    left(&platform.servers());

    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    a.dispatch(Intent::Delete {
        chat: chat.to_string(),
    });
    servers_hold(&platform, "the next", |s| purges(&writer, s).len() == 2)
        .await;
    left(&platform.servers());
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(watch.errors, []);
    let logged = logged.text();
    let warned = logged.lines().filter(|line| line.contains("Can't erase"));
    let warned = warned.collect::<Vec<_>>();
    assert_eq!(warned, ["WARN message=Can't erase: a husk is too long"]);
}

/// That `client` took its purge, let go, as landed once it landed late: it
/// refuses nothing and shows nothing, keeps nothing, and holds the husks.
/// Another reader takes the message written meanwhile, and drops the purge
/// that named nothing in its place as a replay.
async fn landed_late(
    client: &Client,
    platform: &TestPlatform,
    watch: &mut Watch,
    home: HomeId,
) {
    let writer = Writer::of(client);
    let sent = |s: &Servers| writer.read(s).pending(&home).count() == 1;
    servers_hold(platform, "the message", sent).await;
    let erased = purges(&writer, &platform.servers()).remove(0);
    poll_until("the husks", async || {
        holds_husks(platform, &writer, &erased).await
    })
    .await;
    poll_until("the outbox", async || outbox(client) == 0).await;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(watch.errors, []);
    assert_eq!(let_go(client), 0);
    let model = writer.read(&platform.servers());
    let rejected = model.rejected().iter().map(|&(_, why)| why);
    assert_eq!(rejected.collect::<Vec<_>>(), [Rejection::Replayed]);
    assert!(model.owed().is_empty());
}

/// A purge whose first send went unanswered, refused when sent again, and
/// let go as a message is written, lands late, before the message: the
/// device takes it as landed.
#[tokio::test(start_paused = true)]
async fn a_purge_let_go_that_lands_late_is_taken_as_landed() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    let (other, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;

    let_purge_go(&a, &platform, chat, other).await;
    land_late(&platform);
    landed_late(&a, &platform, &mut watch, home).await;
}

/// The same, with the message written behind the purge while its first
/// send was on its way.
#[tokio::test(start_paused = true)]
async fn a_purge_let_go_for_a_message_behind_it_is_taken_as_landed() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    let (other, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;

    {
        let mut servers = platform.servers();
        servers.delay_purge = true;
        servers.hold_purges = true;
    }
    a.dispatch(Intent::Delete {
        chat: chat.to_string(),
    });
    let held = |s: &Servers| s.held.iter().any(|u| u.ends_with("/log/purge"));
    servers_hold(&platform, "the held purge", held).await;
    send(&a, other);
    poll_until("the message", async || outbox(&a) == 2).await;
    {
        let mut servers = platform.servers();
        refuse_purges(&mut servers);
        servers.hold_appends = true;
        servers.hold_purges = false;
    }
    servers_hold(&platform, "the append", appending).await;
    assert_eq!(purges_sent(&platform.servers()), 2);
    assert_eq!(let_go(&a), 1);

    land_late(&platform);
    landed_late(&a, &platform, &mut watch, home).await;
}

/// A purge let go as a message is written, with the device stopped and
/// started again before the purge lands late: the device knows it from
/// what it stored, and takes it as landed.
#[tokio::test(start_paused = true)]
async fn a_purge_let_go_that_lands_after_a_restart_is_taken_as_landed() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    let (other, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;

    let_purge_go(&a, &platform, chat, other).await;
    let (a, mut watch) = restart(a, watch, &platform).await;
    land_late(&platform);
    landed_late(&a, &platform, &mut watch, home).await;
}

/// That `client`, whose append is held, forgets its purge let go, which
/// never lands, once the append lands; and that a new purge, of a new `n`,
/// erases the chat at the next connection.
async fn forgotten(
    client: &Client,
    platform: &TestPlatform,
    writer: &Writer,
    watch: &mut Watch,
) {
    {
        let mut servers = platform.servers();
        servers.delayed.clear();
        servers.hold_appends = false;
    }
    poll_until("forgotten", async || let_go(client) == 0).await;
    poll_until("the outbox", async || outbox(client) == 0).await;

    // The next connection erases the chat.
    {
        let mut servers = platform.servers();
        servers.refuse_on = None;
        servers.live.clear();
    }
    servers_hold(platform, "the purge", |s| purges(writer, s).len() == 1).await;
    let records = purge_records(writer, &platform.servers());
    let [(let_go_n, named), (n, _)] = &records[..] else {
        panic!("Not two purges: {records:?}");
    };
    assert!(named.is_empty());
    assert!(n > let_go_n);
    assert!(writer.read(&platform.servers()).owed().is_empty());
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    assert_eq!(watch.errors, []);
}

/// A purge let go that never lands is forgotten once the replica holds the
/// entry it would have been, and a new purge, of a new `n`, erases the
/// chat later.
#[tokio::test(start_paused = true)]
async fn a_purge_let_go_that_never_lands_is_forgotten() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    let (other, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;

    let_purge_go(&a, &platform, chat, other).await;
    forgotten(&a, &platform, &writer, &mut watch).await;
}

/// The same, with the device stopped and started again before its append
/// lands: it knows the purge it let go from what it stored until then.
#[tokio::test(start_paused = true)]
async fn a_purge_let_go_before_a_restart_that_never_lands_is_forgotten() {
    let (a, platform, mut watch) = signed_up().await;
    start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&a);
    let home = *platform.servers().homes.keys().next().unwrap();
    let (chat, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;
    let (other, _, _) = an_answered_chat(&a, &platform, &mut watch, home).await;

    let_purge_go(&a, &platform, chat, other).await;
    let (a, mut watch) = restart(a, watch, &platform).await;
    assert_eq!(let_go(&a), 1);
    forgotten(&a, &platform, &writer, &mut watch).await;
}
