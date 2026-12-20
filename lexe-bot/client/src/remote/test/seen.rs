//! How far a device read the log, as it tells a cloud home: the chained
//! hash through its replica's last entry, which the server can't take back.

use lexe_bot_core::{log::erase, mark::Mark, session::SeenMark};

use super::*;

/// A config that tells cloud homes how far the device read.
fn seeing() -> Config {
    Config {
        sends_seen: true,
        ..config()
    }
}

/// What `received` holds of how far the device read.
fn heard_seen(received: &Mutex<Vec<ToHome>>) -> Vec<Option<SeenMark>> {
    let received = received.lock().unwrap();
    let seen = received.iter().filter_map(|message| match message {
        ToHome::Seen { read } => Some(*read),
        _ => None,
    });
    seen.collect()
}

/// How far `client` read the log, as it tells a cloud home.
fn seen(client: &Client) -> Option<SeenMark> {
    client
        .inner()
        .read(|state| state.session.account()?.state.seen())
}

/// How far a device that read the server's log through `last` read it, as
/// the log's own entries chain.
pub(super) fn read_to(
    platform: &TestPlatform,
    writer: &Writer,
    last: u64,
) -> Option<SeenMark> {
    let servers = platform.servers();
    let pk = writer.account_key.public_key();
    let entries = servers.logs[&writer.account]
        .iter()
        .take_while(|entry| entry.seq <= last)
        .collect::<Vec<_>>();
    let hash = entries.iter().fold(Mark::START, |chain, entry| {
        let sealed = &entry.data.0;
        let opened = writer.log_key.open_record(sealed).ok();
        let hash = erase::entry_hash(pk, entry.seq, sealed, opened.as_ref());
        Mark::chain(&chain, &hash)
    });
    let seq = entries.last()?.seq;
    let epoch = servers.epochs.read;
    Some(SeenMark { epoch, seq, hash })
}

/// Waits until `client` says it read the log as `read`.
pub(super) async fn seen_is(client: &Client, read: Option<SeenMark>) {
    poll_until("seen", async || seen(client) == read).await;
}

/// Waits until `client` says it read the whole of the server's log, which
/// its sign-in may have added to.
async fn read_whole(client: &Client, platform: &TestPlatform, writer: &Writer) {
    poll_until("seen whole", async || {
        seen(client) == read_to(platform, writer, u64::MAX)
    })
    .await;
}

/// A device chains every entry it took as the log's own entries chain:
/// another device's record, one forged, one nobody can read and one
/// replayed, as they come live, as another device reads them a page of
/// any size at a time, and as the replica gives them after a restart.
#[tokio::test]
async fn the_chain_is_the_logs_own() {
    let (client, platform, watch) = signed_up().await;
    let writer = Writer::of(&client);
    {
        let mut servers = platform.servers();
        let chat = ChatId::from_rng(&mut SysRng::new());
        writer.write(&mut servers, Writer::device(), Body::Delete { chat });
        let replayed = servers.logs[&writer.account].last().unwrap().clone();
        writer.forge(&mut servers);
        let junk = SealedRecord(vec![7; 100]);
        servers.push(writer.account, vec![junk], Writer::now());
        servers.push(writer.account, vec![replayed.data], Writer::now());
    }
    let whole = read_to(&platform, &writer, u64::MAX);
    assert!(whole.is_some_and(|whole| whole.seq > 4));
    seen_is(&client, whole).await;
    let (client, _watch) = restarted(client, watch, &platform).await;
    seen_is(&client, whole).await;

    for page in [1, 2, 3] {
        platform.servers().read_page = Some(page);
        let (client, watch, device) =
            sign_in_elsewhere_with(&platform, writer.account, config()).await;
        read_whole(&client, &platform, &writer).await;
        let (client, _watch) = restarted(client, watch, &device).await;
        read_whole(&client, &platform, &writer).await;
    }
}

/// A server that reorders this device's records is refused, and the device
/// still says it read as far as before them, across a restart too.
#[tokio::test]
async fn refused_entries_never_enter_the_chain() {
    let (client, platform, mut watch) = signed_up().await;
    let writer = Writer::of(&client);
    log_holds(&platform, writer.account, 1).await;
    let before = read_to(&platform, &writer, 1);
    seen_is(&client, before).await;

    // Both written while the server takes no appends, then sent as one.
    platform.servers().refuse_appends = true;
    for text in ["One", "Two"] {
        client.dispatch(Intent::Send {
            chat: None,
            text: text.to_owned(),
            model: None,
            attachments: Vec::new(),
            bot: None,
        });
    }
    let offline =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Offline { .. }));
    watch.until("offline", offline).await;
    {
        let mut servers = platform.servers();
        servers.refuse_appends = false;
        servers.reverse_appends = true;
    }
    let refused =
        |w: &Watch| matches!(w.sync(), Some(SyncState::Refused { .. }));
    watch.until("refused", refused).await;
    assert_eq!(seen(&client), before);

    let (client, _watch) = restarted(client, watch, &platform).await;
    seen_is(&client, before).await;
}

/// A rebuilt replica states the old one's chain while it reads short of
/// it, across a restart too, and its own once it reads on, unrefused. The
/// old one holds an entry of each kind it keeps: signed records, husks, an
/// unsigned entry that opened, one that didn't, and an uncounted one, so
/// the rebuild must chain each as the old one did.
#[tokio::test]
async fn a_rebuild_states_the_old_chain() {
    let (client, platform, mut watch) = signed_up().await;
    super::erase::start_erasing(&platform, &mut watch).await;
    let writer = Writer::of(&client);
    let home = *platform.servers().homes.keys().next().unwrap();
    // Written unheard, so that the device reads the husks in place.
    let purged = {
        let mut servers = platform.servers();
        servers.mute_live = true;
        let chat = ChatId::from_rng(&mut SysRng::new());
        for body in super::erase::long_chat(chat, home, 1) {
            writer.write(&mut servers, Writer::device(), body);
        }
        writer.write(&mut servers, Writer::device(), Body::Delete { chat });
        let replayed = servers.logs[&writer.account].last().unwrap().clone();
        let owed = writer.read(&servers).owed();
        let purged = owed.seqs().iter().copied().collect::<Vec<_>>();
        writer.purge(&mut servers, &purged, false);
        writer.forge(&mut servers);
        let junk = SealedRecord(vec![7; 100]);
        servers.push(writer.account, vec![junk], Writer::now());
        servers.push(writer.account, vec![replayed.data], Writer::now());
        servers.mute_live = false;
        servers.live.clear();
        purged
    };
    let read = read_to(&platform, &writer, u64::MAX);
    seen_is(&client, read).await;
    let latest = platform.servers().logs[&writer.account].len() as u64;
    poll_until("the replica", async || {
        let last = platform.native.last_log().await.unwrap();
        last.is_some_and(|last| last.seq == latest)
    })
    .await;
    assert!(super::erase::holds_husks(&platform, &writer, &purged).await);
    let replica = platform.native.load_log(0, u32::MAX, usize::MAX);
    let replica = replica.await.unwrap();
    let holds = |kind: fn(&KeptData) -> bool| {
        replica.iter().filter(|kept| kind(&kept.data)).count()
    };
    assert_eq!(holds(|data| matches!(data, KeptData::Unsigned { .. })), 2);
    assert_eq!(holds(|data| matches!(data, KeptData::Uncounted { .. })), 1);
    drop((client, watch));

    // The rebuild's probe and its first read, of one entry, go through,
    // and its next read waits.
    rebuilds(&platform).await;
    {
        let mut servers = platform.servers();
        servers.read_page = Some(1);
        servers.log_reads_left = Some(2);
    }
    let client = Client::new(config(), platform.clone()).unwrap();
    let watch = Watch::new(&client);
    poll_until("one entry", async || {
        let last = platform.native.last_log().await.unwrap();
        last.is_some_and(|last| last.seq == 1)
    })
    .await;
    assert_eq!(seen(&client), read);
    let (client, watch) = restarted(client, watch, &platform).await;
    seen_is(&client, read).await;

    platform.servers().log_reads_left = None;
    let mut watch = watch;
    watch
        .until("live", |w| w.sync() == Some(&SyncState::Live))
        .await;
    seen_is(&client, read).await;
    let chat = ChatId::from_rng(&mut SysRng::new());
    let body = Body::Delete { chat };
    writer.write(&mut platform.servers(), Writer::device(), body);
    seen_is(&client, read_to(&platform, &writer, u64::MAX)).await;
}

/// Neither a shorter log, one that changed an entry, one of another epoch
/// nor a server that fails takes away how far the device read, across a
/// restart too.
#[tokio::test]
async fn the_server_cant_empty_a_replica() {
    #[derive(Debug)]
    enum Server {
        Shorter,
        Differs,
        Reset,
        Fails,
    }
    for server in [
        Server::Shorter,
        Server::Differs,
        Server::Reset,
        Server::Fails,
    ] {
        let (client, platform, mut watch) = signed_up().await;
        let writer = Writer::of(&client);
        watch
            .until("live", |w| w.sync() == Some(&SyncState::Live))
            .await;
        let read = read_to(&platform, &writer, u64::MAX);
        seen_is(&client, read).await;

        {
            let mut servers = platform.servers();
            let log = servers.logs.get_mut(&writer.account).unwrap();
            match server {
                Server::Shorter => drop(log.pop()),
                Server::Differs => log[0].data.0[40] ^= 1,
                Server::Reset => servers.epochs.read = 1,
                Server::Fails => servers.kill_bot(Down::Proxied),
            }
            servers.live.clear();
        }
        let shown = |w: &Watch| match &server {
            Server::Shorter | Server::Differs =>
                matches!(w.sync(), Some(SyncState::Refused { .. })),
            Server::Reset => told(w, Outdated::RESET),
            Server::Fails =>
                matches!(w.sync(), Some(SyncState::Offline { .. })),
        };
        watch.until("the server's turn", shown).await;
        // A client told of another epoch stops, and keeps its replica,
        // which states the same after a restart, until its first read.
        match server {
            Server::Reset => platform.servers().hold_log_reads = true,
            _ => assert_eq!(seen(&client), read, "{server:?}"),
        }

        let (client, _watch) = restarted(client, watch, &platform).await;
        seen_is(&client, read).await;
    }
}

/// A cloud home hears how far the device read as its session opens, and
/// again as the replica grows; a machine home's session hears none of it.
#[tokio::test]
async fn seen_goes_only_to_cloud_homes() {
    let (client, platform) = client_with(seeing());
    let (client, platform, mut watch) = sign_up_shown(client, platform).await;
    let writer = Writer::of(&client);
    let cloud = cloud_home(&platform).await;
    let machine = HomeId::from_rng(&mut SysRng::new());
    let home = Home {
        home: machine,
        home_kind: HomeKind::Machine.into(),
        name: "Laptop".to_owned(),
        pk: *HomeKey::from_rng(&mut SysRng::new()).public_key(),
        retired: false,
        rest: Map::new(),
    };
    writer.write(&mut platform.servers(), Writer::device(), Body::Home(home));
    watch.until("the machine", shows(machine)).await;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let code = PairingCode::from_rng(&mut SysRng::new(), now);
    let shown = code.display();
    let (heard, _) = lexebot_heard(&platform, &client, cloud);
    let machine_heard = Arc::new(Mutex::new(Vec::new()));
    {
        let mut servers = platform.servers();
        servers.homes.insert(
            machine,
            PutHomeRequest {
                kind: HomeKind::Machine,
                name: "Laptop".to_owned(),
                new: false,
                pk: None,
            },
        );
        servers.lexebots.insert(
            machine,
            FakeLexebot {
                psk: writer.agent.derive_session_psk(&machine),
                config: HomeSessionConfig {
                    home: machine,
                    account_pk: *writer.account_key.public_key(),
                    paired: Some(Vec::new()),
                },
                code: Some(code),
                received: machine_heard.clone(),
                sends: Arc::default(),
                greeting: FakeLexebot::greeting(),
                answer: None,
            },
        );
    }
    watch
        .until("the cloud online", state_is(cloud, ONLINE))
        .await;
    let unpaired = |w: &Watch| {
        let found = w.homes.iter().find(|h| h.id == machine.to_string());
        found.is_some_and(|h| matches!(h.state, HomeState::Unpaired { .. }))
    };
    watch.until("the machine unpaired", unpaired).await;
    client.dispatch(Intent::Pair {
        home: machine.to_string(),
        code: Secret::new(shown.as_str()),
    });
    watch.until("paired", state_is(machine, ONLINE)).await;
    poll_until("seen", async || {
        let read = read_to(&platform, &writer, u64::MAX);
        heard_seen(&heard).last() == Some(&read)
    })
    .await;

    let chat = ChatId::from_rng(&mut SysRng::new());
    let body = Body::Delete { chat };
    writer.write(&mut platform.servers(), Writer::device(), body);
    let more = read_to(&platform, &writer, u64::MAX);
    poll_until("seen again", async || {
        heard_seen(&heard).last() == Some(&more)
    })
    .await;
    assert!(heard_seen(&machine_heard).is_empty());
}

/// A client whose config doesn't say so tells no home how far it read.
#[tokio::test]
async fn sends_no_seen_unless_its_config_says() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = cloud_home(&platform).await;
    let (heard, _) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", state_is(cloud, ONLINE)).await;
    let chat = ChatId::from_rng(&mut SysRng::new());
    let writer = Writer::of(&client);
    let body = Body::Delete { chat };
    writer.write(&mut platform.servers(), Writer::device(), body);
    let read = read_to(&platform, &writer, u64::MAX);
    seen_is(&client, read).await;
    assert!(heard_seen(&heard).is_empty());
}
