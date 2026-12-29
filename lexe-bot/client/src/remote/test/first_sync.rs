//! A device's first sync, which reads the account's whole log: its chat
//! list shows only the chats it made until the sync ends, so that it never
//! lists one that the log deletes further on. It goes on across restarts
//! until it reaches the log's end. A setting changed meanwhile, or on a
//! device that is behind the log after its first sync, is written once the
//! device has read the account's latest settings, and changes nothing else
//! of them.

use std::{cell::Cell, time::Instant};

use super::{
    seen::{read_to, seen_is},
    *,
};

/// An account whose log holds chats that its cloud home wrote, the first of
/// which another device deleted last.
struct Filled {
    platform: Arc<TestPlatform>,
    writer: Writer,
    home: HomeId,
    /// The records from before the chats, which the sign-up wrote.
    before: usize,
    /// How many records the log holds.
    len: usize,
    deleted: ChatId,
}

impl Filled {
    async fn new(chats: usize) -> Self {
        let (client, platform, watch) = signed_up().await;
        let writer = Writer::of(&client);
        let home = *platform.servers().homes.keys().next().unwrap();
        // Nobody reads the log as it fills.
        drop((client, watch));
        let mut servers = platform.servers();
        servers.live.clear();

        let before = servers.logs[&writer.account].len();
        let ids = (0..chats)
            .map(|_| ChatId::from_rng(&mut SysRng::new()))
            .collect::<Vec<_>>();
        let bodies = ids
            .iter()
            .enumerate()
            .flat_map(|(i, chat)| Self::chat(i, *chat, home));
        writer.write_all(&mut servers, home.into(), bodies);
        let delete = Body::Delete { chat: ids[0] };
        writer.write(&mut servers, Writer::device(), delete);

        let len = servers.logs[&writer.account].len();
        drop(servers);
        Self {
            platform,
            writer,
            home,
            before,
            len,
            deleted: ids[0],
        }
    }

    /// The records of chat `i`, `chat`: its title, a message and the reply.
    fn chat(i: usize, chat: ChatId, home: HomeId) -> [Body; 3] {
        let asked = NodeId::from_rng(&mut SysRng::new());
        let node = |id, parent, payload| {
            Body::Node(Node {
                id,
                chat,
                parent,
                at: 1_700_000_000_000 + i as u64 * 60_000,
                re: None,
                payload,
                harness: None,
            })
        };
        let message = Payload::User {
            text: format!("Question {i}"),
            attachments: Vec::new(),
            author: home.into(),
            from: None,
            tz: None,
        };
        let reply = Payload::Assistant {
            text: format!("Answer {i}"),
            reasoning: None,
            model: ModelId::from("glm-5.3"),
            usage: None,
        };
        [
            Body::Chat {
                chat,
                home,
                title: format!("Chat {i}"),
                model: None,
                effort: None,
                level: None,
                re: None,
            },
            node(asked, None, message),
            node(NodeId::from_rng(&mut SysRng::new()), Some(asked), reply),
        ]
    }

    /// A client that signs in on another device, its watch, which has seen
    /// nothing of the account yet, and the device.
    async fn sign_in(&self) -> (Client, Watch, Arc<TestPlatform>) {
        let device = another_device(&self.platform);
        let client = Client::new(config(), device.clone()).unwrap();
        let mut watch = Watch::new(&client);
        watch.until("start", Watch::started).await;
        client.dispatch(Intent::SignIn {
            name: self.writer.account.to_string(),
            password: Secret::new(PASSWORD),
        });
        (client, watch, device)
    }

    /// Has the sync's probe and first read go through, the read giving all
    /// but the log's last `unread` records, and holds the next.
    fn first_page_but(&self, unread: usize) {
        let mut servers = self.platform.servers();
        let len = servers.logs[&self.writer.account].len();
        servers.read_page = Some(len - unread);
        servers.log_reads_left = Some(2);
    }
}

fn live(w: &Watch) -> bool {
    w.sync() == Some(&SyncState::Live)
}

/// Lets the held reads of the log through, `page` records a read.
fn read_on(platform: &TestPlatform, page: usize) {
    let mut servers = platform.servers();
    servers.read_page = Some(page);
    servers.log_reads_left = None;
}

/// Waits until the replica on `device` ends at `seq`.
async fn kept_to(device: &TestPlatform, seq: usize) {
    poll_until("the replica", async || {
        let last = device.native.last_log().await.unwrap();
        last.is_some_and(|last| last.seq == seq as u64)
    })
    .await;
}

/// The replica's stamp on `device`.
async fn stamp(device: &TestPlatform) -> Value {
    let stamp = device.native.load("replica".into()).await.unwrap();
    serde_json::from_slice::<Value>(&stamp.unwrap()).unwrap()
}

/// The most chats `watch` listed before the sync was live, until it lists
/// `chats` live; and whether it ever listed `deleted`.
async fn listed_until_live(
    watch: &mut Watch,
    chats: usize,
    deleted: ChatId,
) -> (usize, bool) {
    let deleted = deleted.to_string();
    let (early, listed) = (Cell::new(0), Cell::new(false));
    watch
        .until("the whole list", |w| {
            if !live(w) {
                early.set(early.get().max(w.chats.len()));
            }
            listed.set(listed.get() || w.chats.iter().any(|c| c.id == deleted));
            live(w) && w.chats.len() == chats
        })
        .await;
    (early.get(), listed.get())
}

/// A first sync lists none of the chats it reads until it has read the
/// whole log, so never one that the log deletes later; then it lists every
/// other.
#[tokio::test(start_paused = true)]
async fn a_first_sync_never_lists_a_chat_it_deletes() {
    let filled = Filled::new(20).await;
    // Five records a read, so that the sync takes many.
    filled.platform.servers().read_page = Some(5);
    let (_client, mut watch, _) = filled.sign_in().await;

    let (early, listed) =
        listed_until_live(&mut watch, 19, filled.deleted).await;
    assert_eq!(early, 0, "Chats listed before the sync ended");
    assert!(!listed, "Listed the deleted chat");
}

/// A first sync cut short, whose replica holds a chat's creation but not
/// the delete further on, goes on after a restart: it lists no chat until
/// the sync ends, then every chat but that one. Once it has ended, a
/// restart lists them at once.
#[tokio::test(start_paused = true)]
async fn a_first_sync_cut_short_goes_on_after_a_restart() {
    let filled = Filled::new(20).await;
    // The sign-up's records and two chats, the deleted one first.
    let first_page = filled.before + 6;
    filled.first_page_but(filled.len - first_page);
    let (client, mut watch, device) = filled.sign_in().await;
    watch.until("ready", Watch::ready).await;
    kept_to(&device, first_page).await;

    let (client, mut watch) = restarted(client, watch, &device).await;
    read_on(&filled.platform, 5);
    let (early, listed) =
        listed_until_live(&mut watch, 19, filled.deleted).await;
    assert_eq!(early, 0, "Chats listed before the sync ended");
    assert!(!listed, "Listed the deleted chat");

    poll_until("the sync's end kept", async || {
        stamp(&device).await["first_sync"] == false
    })
    .await;
    filled.platform.servers().hold_log_reads = true;
    let (_client, mut watch) = restarted(client, watch, &device).await;
    watch
        .until("the list, at once", |w| w.chats.len() == 19)
        .await;
    assert!(!live(&watch));
}

/// A first sync cut short says it read as far as it kept, across a restart
/// too, and the whole log once it reads on.
#[tokio::test(start_paused = true)]
async fn a_first_sync_states_what_it_kept() {
    let filled = Filled::new(20).await;
    let (platform, writer) = (&filled.platform, &filled.writer);
    let first_page = filled.before + 6;
    filled.first_page_but(filled.len - first_page);
    let (client, mut watch, device) = filled.sign_in().await;
    watch.until("ready", Watch::ready).await;
    kept_to(&device, first_page).await;
    let read = read_to(platform, writer, first_page as u64);
    seen_is(&client, read).await;

    let (client, _watch) = restarted(client, watch, &device).await;
    seen_is(&client, read).await;
    read_on(platform, 100);
    seen_is(&client, read_to(platform, writer, u64::MAX)).await;
}

/// A replica with entries and no mark, as one kept before the mark existed,
/// counts as whole, so a restart lists its chats at once.
#[tokio::test(start_paused = true)]
async fn a_replica_kept_before_the_mark_lists_its_chats_at_once() {
    let filled = Filled::new(20).await;
    let first_page = filled.before + 6;
    filled.first_page_but(filled.len - first_page);
    let (client, mut watch, device) = filled.sign_in().await;
    watch.until("ready", Watch::ready).await;
    kept_to(&device, first_page).await;
    drop((client, watch));

    let mut kept = stamp(&device).await;
    assert_eq!(kept["first_sync"], true);
    kept.as_object_mut().unwrap().remove("first_sync");
    let kept = serde_json::to_vec(&kept).unwrap();
    device
        .native
        .store("replica".into(), Some(kept))
        .await
        .unwrap();

    let client = Client::new(config(), device.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("the kept chats", |w| w.chats.len() == 2).await;
    assert!(!live(&watch));
}

/// A first sync opens no chat that its list hides, and shows no routine's
/// run waiting in one. Once it ends, the chat opens and the run shows, and
/// a chat that the log deleted is no such chat.
#[tokio::test(start_paused = true)]
async fn a_first_sync_opens_no_chat_it_hides() {
    let filled = Filled::new(20).await;
    let (waits_in, _) = {
        let mut servers = filled.platform.servers();
        filled.writer.routine_waits(&mut servers, filled.home)
    };
    // A record that the held read has, so that the sync goes on.
    let unread = Body::Delete {
        chat: ChatId::from_rng(&mut SysRng::new()),
    };
    filled.writer.write(
        &mut filled.platform.servers(),
        Writer::device(),
        unread,
    );
    filled.first_page_but(1);
    let read = filled.platform.servers().logs[&filled.writer.account].len() - 1;
    let (client, mut watch, _) = filled.sign_in().await;
    watch.until("ready", Watch::ready).await;
    // The routine's run, once the sync has read all it can.
    let waiting = || {
        client.inner().read(|state| {
            let account = state.session.account()?;
            let all_read = account.state.model.seq() == read as u64;
            all_read.then(|| account.state.routine_views(0)[0].waiting.clone())
        })
    };
    poll_until("the first page", async || waiting().is_some()).await;
    assert_eq!(waiting(), Some(None), "Showed a run in a hidden chat");

    let open = |chat: ChatId| {
        client.dispatch(Intent::OpenChat {
            chat: Some(chat.to_string()),
        });
    };
    open(waits_in);
    let answered = |w: &Watch| !w.errors.is_empty() || w.chat.is_some();
    watch.until("an answer", answered).await;
    assert!(watch.chat.is_none(), "Opened a hidden chat");
    let refused = "This chat shows once your chats have loaded";
    assert_eq!(watch.errors[0].message, refused);

    read_on(&filled.platform, 1000);
    watch.until("live", live).await;
    let shown = |w: &Watch| w.routines.first().and_then(|r| r.waiting.clone());
    let in_its_chat = |w: &Watch| {
        shown(w).is_some_and(|waiting| waiting.chat == waits_in.to_string())
    };
    watch.until("the run, waiting", in_its_chat).await;
    open(waits_in);
    let opened = |w: &Watch| {
        w.chat
            .as_ref()
            .is_some_and(|c| c.id == waits_in.to_string())
    };
    watch.until("the chat, open", opened).await;
    open(filled.deleted);
    watch.until("no such chat", |w| w.errors.len() == 2).await;
    assert_eq!(watch.errors[1].message, "That chat doesn't exist");
}

/// A chat this device makes while its first sync reads the log is listed
/// at once, alone, and with every other chat once the sync ends.
#[tokio::test(start_paused = true)]
async fn a_chat_made_during_a_first_sync_is_listed_at_once() {
    let filled = Filled::new(20).await;
    // The first page holds the sign-up's records and two chats.
    filled.first_page_but(filled.len - (filled.before + 6));
    let (client, mut watch, _) = filled.sign_in().await;
    watch.until("ready", Watch::ready).await;
    poll_until("the first read", async || {
        client.inner().read(|state| {
            let account = state.session.account();
            account
                .is_some_and(|a| a.state.model.chat(&filled.deleted).is_some())
        })
    })
    .await;

    client.dispatch(Intent::Send {
        chat: None,
        text: "Plan a trip".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    watch.until("a chat", |w| !w.chats.is_empty()).await;
    let titles = |w: &Watch| {
        let titles = w.chats.iter().map(|chat| chat.title.clone());
        titles.collect::<Vec<_>>()
    };
    assert_eq!(titles(&watch), ["Plan a trip"]);

    filled.platform.servers().log_reads_left = None;
    watch
        .until("the whole list", |w| live(w) && w.chats.len() == 20)
        .await;
    assert_eq!(titles(&watch)[0], "Plan a trip");
    let deleted = filled.deleted.to_string();
    assert!(!watch.chats.iter().any(|chat| chat.id == deleted));
}

/// The settings another device wrote last: approvals asked for, a model,
/// memory off, and a field this version doesn't know.
fn their_settings() -> Value {
    json!({
        "model": "glm-5.3",
        "mode": "ask",
        "unattended": true,
        "wallet_budget": null,
        "memory": false,
        "theme": "dark",
    })
}

/// Has another device write `settings` at the log's end.
fn write_settings(filled: &Filled, settings: Value) {
    let settings = serde_json::from_value::<Settings>(settings).unwrap();
    let mut servers = filled.platform.servers();
    let body = Body::Settings(settings);
    filled.writer.write(&mut servers, Writer::device(), body);
}

/// The account's settings, as the server's log has them.
fn written(filled: &Filled) -> Value {
    let servers = filled.platform.servers();
    let settings = filled.writer.read(&servers).settings().cloned();
    serde_json::to_value(settings).unwrap()
}

/// A device signed in to the account once another has written
/// [`their_settings`] at the log's end: its first sync has read all of the
/// log but that record, and the next read is held.
async fn their_settings_unread(filled: &Filled) -> (Client, Watch) {
    write_settings(filled, their_settings());
    filled.first_page_but(1);
    let read = filled.platform.servers().logs[&filled.writer.account].len() - 1;
    let (client, mut watch, _) = filled.sign_in().await;
    watch.until("the settings", |w| w.settings.is_some()).await;
    poll_until("the first page", async || {
        client.inner().read(|state| {
            let account = state.session.account();
            account.is_some_and(|a| a.state.model.seq() == read as u64)
        })
    })
    .await;
    (client, watch)
}

/// Whether `watch` shows `effort` as the settings' effort for new chats.
fn shows_effort(effort: &'static str) -> impl Fn(&Watch) -> bool {
    move |w| {
        let settings = w.settings.as_ref();
        settings.is_some_and(|s| s.effort.as_deref() == Some(effort))
    }
}

/// Whether `watch` shows `model` as the settings' model.
fn shows_model(model: &'static str) -> impl Fn(&Watch) -> bool {
    move |w| {
        let settings = w.settings.as_ref();
        settings.is_some_and(|s| s.model.as_deref() == Some(model))
    }
}

/// The Settings page's pick of `model` as `watch` shows the page: the rest
/// as it shows them.
fn pick_model(watch: &Watch, model: &str) -> Intent {
    let shown = watch.settings.as_ref().expect("Shown once ready");
    Intent::SetSettings {
        model: Some(model.to_owned()),
        model_fixed: shown.model_fixed,
        mode: shown.mode,
        send: shown.send.mode,
        memory: shown.memory,
    }
}

/// Sets the settings' effort for new chats to `effort`.
fn set_effort(effort: &str) -> Intent {
    Intent::SetNewChatEffort {
        effort: Some(effort.to_owned()),
    }
}

/// Waits until the account's settings have `value` as `field`, as the
/// server's log has them, and checks that they are [`their_settings`] with
/// that alone changed, and that `watch` was told of no error.
async fn theirs_but(
    filled: &Filled,
    watch: &mut Watch,
    field: &str,
    value: &str,
) {
    let set = async || written(filled)[field] == value;
    poll_until(field, set).await;
    let mut theirs = their_settings();
    theirs[field] = json!(value);
    assert_eq!(written(filled), theirs);
    watch.apply_sent();
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
}

/// What `device` keeps of the settings changed that no record holds yet.
async fn kept_changes(device: &TestPlatform) -> Option<Vec<u8>> {
    device.native.load("outbox/settings".into()).await.unwrap()
}

/// Whether `watch` shows the settings as loading, and as pending.
fn waits(watch: &Watch) -> (bool, bool) {
    let settings = watch.settings.as_ref().expect("Shown once ready");
    (settings.loading, settings.pending)
}

/// Sets the effort for new chats on a device whose first sync has read
/// `older` as the account's settings, or none, and not the latest: the
/// effort shows at once and nothing is written, and once the sync has ended
/// the latest settings stand, with that effort. The settings show as
/// loading until the sync has ended, and as pending from the change until
/// the log has it.
async fn sets_the_effort_alone(older: Option<Value>) {
    let filled = Filled::new(2).await;
    if let Some(older) = older {
        write_settings(&filled, older);
    }
    let (client, mut watch) = their_settings_unread(&filled).await;
    assert_eq!(waits(&watch), (true, false));

    client.dispatch(set_effort("high"));
    watch.until("the effort, shown", shows_effort("high")).await;
    assert_eq!(waits(&watch), (true, true));
    assert_eq!(written(&filled), their_settings());

    read_on(&filled.platform, 1000);
    theirs_but(&filled, &mut watch, "effort", "high").await;
    let settled = |w: &Watch| waits(w) == (false, false);
    watch.until("the settings, read and written", settled).await;
}

/// A device whose first sync has read no settings yet sets the effort for
/// new chats alone: a record made then would hold the rest as an account
/// starts, and replace the settings another device wrote last.
#[tokio::test(start_paused = true)]
async fn a_first_sync_sets_the_effort_alone() {
    sets_the_effort_alone(None).await;
}

/// So does one that has read only older settings, which a record made then
/// would put back in place of the latest.
#[tokio::test(start_paused = true)]
async fn a_first_sync_sets_the_effort_alone_on_older_settings() {
    let older = json!({
        "model": "kimi-k2.5",
        "mode": "auto",
        "unattended": true,
        "wallet_budget": null,
    });
    sets_the_effort_alone(Some(older)).await;
}

/// A device in its first sync whose Settings page picks a model, and sends
/// the rest as the page shows them, sets the model alone: the rest of what
/// it sent is what an account starts with, which would turn back the
/// settings another device wrote last.
#[tokio::test(start_paused = true)]
async fn a_first_sync_sets_the_model_alone() {
    let filled = Filled::new(2).await;
    let (client, mut watch) = their_settings_unread(&filled).await;

    client.dispatch(pick_model(&watch, "kimi-k2.5"));
    watch
        .until("the model, shown", shows_model("kimi-k2.5"))
        .await;
    assert_eq!(written(&filled), their_settings());

    read_on(&filled.platform, 1000);
    theirs_but(&filled, &mut watch, "model", "kimi-k2.5").await;
}

/// A device past its first sync, started again while the server holds back
/// the log, so that it is behind by what another device writes then,
/// [`their_settings`]: the settings it holds and shows are older ones.
async fn behind_their_settings(
    filled: &Filled,
) -> (Client, Watch, Arc<TestPlatform>) {
    let older = json!({
        "model": "kimi-k2.5",
        "mode": "auto",
        "unattended": true,
        "wallet_budget": null,
    });
    write_settings(filled, older);
    let len = filled.platform.servers().logs[&filled.writer.account].len();
    let (client, mut watch, device) = filled.sign_in().await;
    watch.until("live", live).await;
    poll_until("the replica, whole", async || {
        let last = device.native.last_log().await.unwrap();
        let ended = stamp(&device).await["first_sync"] == false;
        ended && last.is_some_and(|last| last.seq >= len as u64)
    })
    .await;

    filled.platform.servers().hold_log_reads = true;
    let (client, mut watch) = restarted(client, watch, &device).await;
    watch
        .until("the older settings", shows_model("kimi-k2.5"))
        .await;
    write_settings(filled, their_settings());
    (client, watch, device)
}

/// A device behind the log that sets the effort for new chats changes the
/// effort alone: once it has caught up, the settings another device wrote
/// meanwhile stand, with that effort.
#[tokio::test(start_paused = true)]
async fn a_device_behind_the_log_sets_the_effort_alone() {
    let filled = Filled::new(2).await;
    let (client, mut watch, _) = behind_their_settings(&filled).await;

    client.dispatch(set_effort("high"));
    watch.until("the effort, shown", shows_effort("high")).await;
    filled.platform.servers().hold_log_reads = false;
    theirs_but(&filled, &mut watch, "effort", "high").await;
}

/// A device behind the log whose Settings page picks a model, and sends
/// the rest as the page shows them, changes the model alone.
#[tokio::test(start_paused = true)]
async fn a_device_behind_the_log_sets_the_model_alone() {
    let filled = Filled::new(2).await;
    let (client, mut watch, _) = behind_their_settings(&filled).await;

    client.dispatch(pick_model(&watch, "kimi-k3"));
    watch
        .until("the model, shown", shows_model("kimi-k3"))
        .await;
    filled.platform.servers().hold_log_reads = false;
    theirs_but(&filled, &mut watch, "model", "kimi-k3").await;
}

/// An effort picked for a new chat on a device behind the log, where
/// another device has fixed the effort meanwhile, is dropped once the device
/// has caught up: the settings stand as the other device wrote them.
#[tokio::test(start_paused = true)]
async fn an_effort_picked_behind_the_log_yields_to_one_fixed_since() {
    let filled = Filled::new(2).await;
    let (client, mut watch, _) = behind_their_settings(&filled).await;
    let mut fixed = their_settings();
    fixed["effort"] = json!("low");
    fixed["effort_fixed"] = json!(true);
    write_settings(&filled, fixed.clone());

    client.dispatch(set_effort("high"));
    watch.until("the effort, shown", shows_effort("high")).await;
    filled.platform.servers().hold_log_reads = false;
    let theirs = |w: &Watch| {
        let settings = w.settings.as_ref().expect("Shown once ready");
        settings.effort_fixed && !settings.pending
    };
    watch.until("their effort, fixed", theirs).await;
    assert!(shows_effort("low")(&watch));
    assert_eq!(written(&filled), fixed);
    watch.apply_sent();
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
}

/// A setting changed behind the log is kept on the device, as the outbox
/// is, and kept again when it is changed again: a client started again
/// shows it as last changed, and writes it once it has caught up. Then the
/// device keeps it no more.
#[tokio::test(start_paused = true)]
async fn a_setting_changed_behind_the_log_outlives_a_restart() {
    let filled = Filled::new(2).await;
    let (client, watch, device) = behind_their_settings(&filled).await;

    client.dispatch(set_effort("low"));
    let kept = async || kept_changes(&device).await.is_some();
    poll_until("the change, kept", kept).await;
    let low = kept_changes(&device).await;
    client.dispatch(set_effort("high"));
    let kept_again = async || kept_changes(&device).await != low;
    poll_until("the later change, kept", kept_again).await;
    let (_client, mut watch) = restarted(client, watch, &device).await;
    watch.until("the effort, shown", shows_effort("high")).await;

    filled.platform.servers().hold_log_reads = false;
    theirs_but(&filled, &mut watch, "effort", "high").await;
    let gone = async || kept_changes(&device).await.is_none();
    poll_until("the kept change, gone", gone).await;
}

/// The setting that a lost device had changed and not written goes with
/// its outbox, before a new device reads either.
#[tokio::test(start_paused = true)]
async fn a_lost_devices_changed_setting_is_dropped() {
    let filled = Filled::new(2).await;
    let (client, watch, device) = behind_their_settings(&filled).await;
    client.dispatch(set_effort("high"));
    let kept = async || kept_changes(&device).await.is_some();
    poll_until("the change, kept", kept).await;
    drop((client, watch));

    // The keychain lost: the device, and the seed with it.
    for secret in ["device", "seed"] {
        let secret = secret.to_owned();
        device.native.store_secret(secret, None).await.unwrap();
    }
    let client = Client::new(config(), device.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let locked =
        |w: &Watch| matches!(w.session, Some(SessionView::Locked { .. }));
    watch.until("locked", locked).await;
    assert_eq!(kept_changes(&device).await, None);
}

/// What this leaves: a device can't tell that it is behind while its sync
/// shows live, as after a sleep, when the socket it holds brings nothing
/// more. A setting it changes then is written at once, from the settings
/// it holds, and takes the place of those another device wrote meanwhile.
/// Closing this needs the server, or a record that holds one setting.
#[tokio::test(start_paused = true)]
async fn a_device_that_seems_live_still_replaces_their_settings() {
    let filled = Filled::new(2).await;
    let (client, mut watch, _) = filled.sign_in().await;
    watch.until("live", live).await;
    watch.until("the settings", |w| w.settings.is_some()).await;

    filled.platform.servers().mute_live = true;
    write_settings(&filled, their_settings());
    client.dispatch(set_effort("high"));
    let set = async || written(&filled)["effort"] == "high";
    poll_until("the effort", set).await;
    let latest = written(&filled);
    assert_eq!(latest["mode"], "auto");
    assert_eq!(latest.get("theme"), None);
}

/// Measures a device's first sync of logs of 51 and 5,000 chats, with one
/// more deleted at the end: how long it takes, the updates it sends, and
/// for how long it lists the deleted chat.
#[tokio::test]
#[ignore = "A measurement: run with --ignored --nocapture"]
async fn measures_a_first_sync() {
    for chats in [51, 5_000] {
        let filled_at = Instant::now();
        let filled = Filled::new(chats + 1).await;
        let filled_in = filled_at.elapsed();
        let (_client, mut watch, _) = filled.sign_in().await;
        let start = Instant::now();

        let deleted = filled.deleted.to_string();
        let (mut ready, mut synced) = (None, None);
        let (mut updates, mut lists) = (0, 0);
        let (mut listed, mut unlisted) = (None, None);
        // Until the sync is live, and quiet for a second.
        let end = Duration::from_secs(1);
        loop {
            let wait = if synced.is_some() { end } else { WAIT };
            let Ok(update) =
                tokio::time::timeout(wait, watch.updates.next()).await
            else {
                assert!(synced.is_some(), "No sync");
                break;
            };
            let update = update.expect("The client lives");
            let at = start.elapsed();
            updates += 1;
            if matches!(update, Update::Chats { .. }) {
                lists += 1;
            }
            watch.apply(update);
            if watch.ready() {
                ready.get_or_insert(at);
            }
            let shows = watch.chats.iter().any(|chat| chat.id == deleted);
            match (shows, listed) {
                (true, None) => listed = Some(at),
                (false, Some(_)) if unlisted.is_none() => unlisted = Some(at),
                _ => (),
            }
            if synced.is_none() && live(&watch) {
                synced = Some(at);
            }
        }
        let (ready, synced) = (ready.unwrap(), synced.unwrap());
        let listed = listed.zip(unlisted).map(|(from, to)| to - from);
        println!(
            "{chats} chats, {len} records (filled in {filled_in:?}): ready \
             {ready:?} after the sign-in, the first sync {sync:?} more; \
             {updates} updates, {lists} of the chat list, the last of {shown} \
             chats; the deleted chat listed for {listed:?}",
            len = filled.len,
            sync = synced - ready,
            shown = watch.chats.len(),
        );
    }
}
