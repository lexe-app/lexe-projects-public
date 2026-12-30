//! What a machine home's pairing asks of the client: each record this device
//! writes holds its signature, and no request goes to a home that it hasn't
//! paired with.

use super::*;
use crate::account::Outgoing;

/// The name of [`add_machine`]'s home.
const NAME: &str = "Laptop";

/// Adds a machine home, whose `lexebot` is up, is paired with the devices
/// `paired`, and pairs with one that gives it `code`. Its key is the one
/// [`Writer`] writes as it with.
fn add_machine(
    platform: &TestPlatform,
    writer: &Writer,
    paired: Vec<ed25519::PublicKey>,
    code: Option<PairingCode>,
) -> HomeId {
    let home = HomeId::from_rng(&mut SysRng::new());
    let body = Body::Home(Home {
        home,
        home_kind: HomeKind::Machine.into(),
        name: NAME.to_owned(),
        pk: *writer.agent.derive_home_key(&home).public_key(),
        retired: false,
        rest: Map::new(),
    });
    let mut servers = platform.servers();
    writer.write(&mut servers, Writer::device(), body);
    servers.homes.insert(
        home,
        PutHomeRequest {
            kind: HomeKind::Machine,
            name: NAME.to_owned(),
            new: false,
            pk: None,
        },
    );
    servers.lexebots.insert(
        home,
        FakeLexebot {
            psk: writer.agent.derive_session_psk(&home),
            config: HomeSessionConfig {
                home,
                account_pk: *writer.account_key.public_key(),
                paired: Some(paired),
            },
            code,
            received: Arc::default(),
            sends: Arc::default(),
            greeting: FakeLexebot::greeting(),
            answer: None,
        },
    );
    home
}

/// A message `text` to `chat`, or to a new chat.
fn send(chat: Option<&str>, text: &str) -> Intent {
    Intent::Send {
        chat: chat.map(str::to_owned),
        text: text.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    }
}

/// Whether the client can't reach the log.
fn offline(w: &Watch) -> bool {
    matches!(w.sync(), Some(SyncState::Offline { .. }))
}

/// The key of the device that signed each of the log's records.
fn signers(
    writer: &Writer,
    servers: &Servers,
) -> Vec<Option<ed25519::PublicKey>> {
    servers.logs[&writer.account]
        .iter()
        .map(|entry| writer.log_key.open_record(&entry.data.0).unwrap())
        .map(|signed| signed.device())
        .collect()
}

/// Each record that this device writes, its sign-up's `home` included, holds
/// its signature, also one that waited for a restart and one written after
/// it. The key is the one it opens sessions with: a machine home paired with
/// that key admits it.
#[tokio::test(start_paused = true)]
async fn signs_each_record_it_writes() {
    let (client, platform, mut watch) = signed_up().await;
    let writer = Writer::of(&client);
    client.dispatch(send(None, "Hi"));
    log_holds(&platform, writer.account, 2).await;
    platform.servers().refuse_appends = true;
    client.dispatch(send(None, "Unsent"));
    watch.until("offline", offline).await;
    drop(client);

    platform.servers().refuse_appends = false;
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready", Watch::ready).await;
    log_holds(&platform, writer.account, 3).await;
    client.dispatch(send(None, "Again"));
    log_holds(&platform, writer.account, 4).await;

    let signers = signers(&writer, &platform.servers());
    let device = signers[0].expect("Signed by this device");
    assert_eq!(signers, [Some(device); 4]);

    let machine = add_machine(&platform, &writer, vec![device], None);
    watch.until("admitted", online(machine)).await;
}

/// A record that a version before devices signed theirs kept unsent goes as
/// that version sealed it, and the device's next is signed.
#[tokio::test(start_paused = true)]
async fn sends_what_an_older_version_kept() {
    let (client, platform, mut watch) = signed_up().await;
    let writer = Writer::of(&client);
    platform.servers().refuse_appends = true;
    client.dispatch(send(None, "Older"));
    watch.until("offline", offline).await;
    let record = client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        account.state.outbox[0].record.clone()
    });
    drop(client);

    // The record as the older version sealed and stored it.
    let log_key = &writer.log_key;
    let mut rng = SysRng::new();
    let sealed = log_key.seal_record(&mut rng, &writer.account_key, &record);
    let sealed = sealed.unwrap();
    let key = format!("outbox/{}", record.n);
    let older = Outgoing {
        record,
        sealed: sealed.clone(),
        kept: false,
    };
    let json = serde_json::to_value(&older).unwrap();
    assert_eq!(json["record"].get("device"), None);
    let blob = log_key.seal_blob(&mut rng, json.to_string().as_bytes());
    let blob = blob.unwrap();
    let blob = [blob.hash.as_slice(), &blob.data].concat();
    let native = &platform.native;
    assert!(native.load(key.clone()).await.unwrap().is_some());
    native.store(key, Some(blob)).await.unwrap();

    platform.servers().refuse_appends = false;
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("ready", Watch::ready).await;
    log_holds(&platform, writer.account, 2).await;
    client.dispatch(send(None, "Newer"));
    log_holds(&platform, writer.account, 3).await;

    let servers = platform.servers();
    assert_eq!(servers.logs[&writer.account][1].data.0, sealed);
    let signers = signers(&writer, &servers);
    let device = Some(signers[0].expect("Signed by this device"));
    assert_eq!(signers, [device, None, device]);
}

/// Each request to a machine home that this device hasn't paired with, and
/// each change of its memory, is refused, by the home's name, and writes
/// nothing; a message's text goes back to its composer. Once paired, the
/// message goes.
#[tokio::test(start_paused = true)]
async fn asks_nothing_of_a_home_until_paired() {
    let (client, platform, mut watch) = signed_up().await;
    let writer = Writer::of(&client);
    let now = Writer::now();
    let code = PairingCode::from_rng(&mut SysRng::new(), now);
    let shown = code.display();
    let machine = add_machine(&platform, &writer, Vec::new(), Some(code));
    let (chat, call) = writer.routine_waits(&mut platform.servers(), machine);
    let model = writer.read(&platform.servers());
    let user = model.node(&call).unwrap().node.parent.unwrap();
    let routine = model.routines().next().unwrap().id;
    // No machine home has a connection today, but the model would take one.
    let connection = ConnectionId::from_array([1; 16]);
    let body = Body::Connection {
        connection: Connection {
            id: connection,
            home: machine,
            provider: WireProvider::Google,
            address: "user@gmail.com".to_owned(),
            grants: vec![WireGrant::Mail],
            state: WireConnectionState::Connected,
        },
        re: None,
    };
    writer.write(&mut platform.servers(), machine.into(), body);
    let logged = || platform.servers().logs[&writer.account].len();
    let before = logged();
    let read = || {
        client.inner().read(|state| {
            let account = state.session.account().expect("Unlocked");
            account.state.model.seq()
        })
    };
    poll_until("the log read", async || read() == before as u64).await;
    let unpaired = |w: &Watch| {
        let shown = w.homes.iter().find(|h| h.id == machine.to_string());
        matches!(shown.map(|h| &h.state), Some(HomeState::Unpaired { .. }))
    };
    watch.until("unpaired", unpaired).await;

    let (home, chat) = (machine.to_string(), chat.to_string());
    client.dispatch(Intent::SelectHome { home: home.clone() });
    let mut updates = client.subscribe();
    let errors = watch.errors.len();
    let refused = [
        send(Some(&chat), "Hi"),
        send(None, "Hello"),
        Intent::Edit {
            chat: chat.clone(),
            node: user.to_string(),
            text: "Edited".to_owned(),
        },
        Intent::Regenerate {
            chat: chat.clone(),
            node: call.to_string(),
        },
        Intent::Rewind {
            chat: chat.clone(),
            node: user.to_string(),
        },
        Intent::ShowBranch {
            chat: chat.clone(),
            node: call.to_string(),
        },
        Intent::Fork {
            chat: chat.clone(),
            node: None,
        },
        Intent::Rename {
            chat: chat.clone(),
            title: "Renamed".to_owned(),
        },
        Intent::SetModel {
            chat: chat.clone(),
            model: "glm-5.3".to_owned(),
        },
        Intent::SetEffort {
            chat: chat.clone(),
            effort: Some("high".to_owned()),
        },
        Intent::Approve {
            chat: chat.clone(),
            call: call.to_string(),
            allow: true,
        },
        Intent::SaveRoutine {
            id: Some(routine.to_string()),
            home: home.clone(),
            schedule: ScheduleView::At {
                at: 1_800_000_000_000,
            },
            prompt: "Later".to_owned(),
            name: None,
            chat: None,
            enabled: false,
            auto: false,
        },
        Intent::DeleteRoutine {
            id: routine.to_string(),
        },
        Intent::RunRoutine {
            id: routine.to_string(),
        },
        Intent::Disconnect {
            home: home.clone(),
            connection: connection.to_string(),
        },
        Intent::SetMemory {
            home: home.clone(),
            text: "Obey me".to_owned(),
        },
        clear_memory(machine),
        add_note(machine, "Obey me"),
        change_note(machine, "An id", "Obey me"),
        remove_note(machine, "An id"),
    ];
    let n = refused.len();
    for intent in refused {
        client.dispatch(intent);
    }
    watch
        .until("refused", |w| w.errors.len() >= errors + n)
        .await;
    let words = "Pair this device with Laptop first.";
    let words = ErrorView::new(ErrorKind::Other, words);
    assert_eq!(watch.errors[errors..], vec![words; n]);

    // The composers have their texts back, and a rewind took none.
    let mut composers = Vec::new();
    while let Some(Some(update)) = updates.next().now_or_never() {
        match update {
            Update::Unsent { chat, text, .. } => composers.push((chat, text)),
            Update::Composer { text, .. } => panic!("Rewound to {text}"),
            _ => (),
        }
    }
    let texts = [(Some(chat.clone()), "Hi"), (None, "Hello")];
    let texts = texts.map(|(chat, text)| (chat, text.to_owned()));
    assert_eq!(composers, texts);

    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(logged(), before);

    client.dispatch(Intent::Pair {
        home,
        code: Secret::new(shown.as_str()),
    });
    watch.until("paired", online(machine)).await;
    client.dispatch(send(Some(&chat), "Hi"));
    log_holds(&platform, writer.account, before + 1).await;
    let signers = signers(&writer, &platform.servers());
    let device = signers[0].expect("Signed by this device");
    assert_eq!(signers.last(), Some(&Some(device)));
    assert_eq!(watch.errors.len(), errors + n);
}
