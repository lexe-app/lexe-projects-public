//! A backend that rolls the log back or changes a record halts the home,
//! which runs nothing more: a machine home, which keeps its replica, and a
//! cloud home, by its mark on its computer, across a restart too. A client
//! can start a halted home over.

use std::{fs, path::Path};

use lexe_bot_core::{
    api::SealedRecord,
    log::{Body, HomeKind, REPLICA_VERSION},
    mark::{Mark, MarkKey},
    session::ToHome,
};
use tokio::sync::oneshot;

use super::{
    sessions::{RelayClient, device_key},
    *,
};
use crate::{
    cli::Connection,
    home::Home,
    local::ToCli,
    log::HomeLog,
    mark::Marks,
    start::MachineFiles,
    test_utils::{Device, TestWiring},
};

/// Runs a turn on a machine home and stops it, returning the chat and the
/// replica's bytes.
async fn a_finished_turn(world: &mut World) -> (ChatId, Vec<u8>) {
    let (running, _) = world.start(vec![vec![say("Hi")]]).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    // The backend can show the ack before the machine has read it.
    world.read_by(&running).await;
    running.stop().await;
    let replica = world.dir.path().join(MachineFiles::REPLICA);
    (c, fs::read(replica).unwrap())
}

/// Starts the home again, and checks that it halted and stays halted: it
/// says so, writes nothing, and keeps its replica.
async fn assert_halts(world: &World, replica: &[u8]) {
    let records = world.backend.log().len();
    let (running, _) = world.start(vec![vec![say("Again")]]).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let local = Connection::open(&socket).await.unwrap();
    assert!(local.about.halted.is_some());
    tokio::time::sleep(Duration::from_millis(200)).await;
    running.stop().await;
    assert_eq!(world.backend.log().len(), records);
    let path = world.dir.path().join(MachineFiles::REPLICA);
    assert_eq!(fs::read(path).unwrap(), replica);
}

/// A backend whose log is shorter than the replica, here without the
/// turn's ack, would reopen the turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_shorter_log_halts_the_home() {
    let mut world = World::new(HomeKind::Machine).await;
    let (_, replica) = a_finished_turn(&mut world).await;
    world.backend.truncate(world.backend.log().len() - 1);
    assert_halts(&world, &replica).await;
}

/// A backend that shows another record where the home read one.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_record_halts_the_home() {
    let mut world = World::new(HomeKind::Machine).await;
    let (_, replica) = a_finished_turn(&mut world).await;
    // The same record, signed and sealed again: another ciphertext.
    let last = world.backend.log().pop().unwrap();
    let records = test_utils::records(&world.backend, &world.account);
    let record = records.last().unwrap();
    let signer = world.account.home_key(&world.home, world.kind);
    let sealed = world
        .account
        .log_key()
        .seal_record(&mut SysRng::new(), signer.key_pair(), record)
        .unwrap();
    world.backend.replace(last.seq, SealedRecord(sealed));
    assert_halts(&world, &replica).await;
}

/// A replica that a reader of another version stamped is read again from
/// the start, running nothing twice, and holds the backend to its last
/// record all the same: a log shorter than it halts the home as before.
#[tokio::test(flavor = "multi_thread")]
async fn a_rebuilt_replica_holds_the_backend_to_its_end() {
    let mut world = World::new(HomeKind::Machine).await;
    a_finished_turn(&mut world).await;
    let path = world.dir.path().join(MachineFiles::REPLICA);
    let restamp = || {
        let mut replica = fs::read(&path).unwrap();
        let other = (REPLICA_VERSION - 1).to_be_bytes();
        replica[8..12].copy_from_slice(&other);
        fs::write(&path, replica).unwrap();
    };

    restamp();
    let records = world.backend.log().len();
    let (running, _) = world.start(Vec::new()).await;
    assert_eq!(running.home.log.halted(), None);
    tokio::time::sleep(Duration::from_millis(200)).await;
    running.stop().await;
    assert_eq!(world.backend.log().len(), records);
    let replica = fs::read(&path).unwrap();
    assert_eq!(replica[8..12], REPLICA_VERSION.to_be_bytes());
    assert_eq!(replica[12..20], (records as u64).to_be_bytes());

    restamp();
    world.backend.truncate(records - 1);
    let (running, _) = world.start(Vec::new()).await;
    let log = &running.home.log;
    let why = world.until("the halt", |_| log.halted()).await;
    assert!(why.contains("an older copy"), "{why}");
    running.stop().await;
    assert_eq!(world.backend.log().len(), records - 1);
}

/// Records that no writer signed, or that don't open, take only their hash
/// in the replica, and a machine home that has read more of them than its
/// bound halts, saying why, after a restart too.
#[tokio::test(flavor = "multi_thread")]
async fn unauthentic_records_fill_nothing() {
    let world = World::new(HomeKind::Machine).await;
    let stranger = lexe_crypto::ed25519::KeyPair::from_seed(&[7; 32]);
    let mut forger =
        Device::with_signer(&world.account, world.device.writer, stranger);
    for _ in 0..3 {
        let chat = chat_id();
        forger.write(&world.backend, Body::Delete { chat });
    }
    let big = Request::Send {
        text: "x".repeat(500_000),
        attachments: Vec::new(),
        tz: None,
        after_stop: None,
        continues: false,
    };
    forger.write(
        &world.backend,
        Body::Request {
            home: world.home,
            chat: Some(chat_id()),
            request: big,
            run: None,
            trial: None,
        },
    );
    world.backend.append(vec![SealedRecord(vec![0; 100_000])]);
    let seq = world.backend.log().len() as u64;

    let (running, _) = world.start(Vec::new()).await;
    running.stop().await;
    let replica = world.dir.path().join(MachineFiles::REPLICA);
    assert!(fs::metadata(&replica).unwrap().len() < 20_000);

    // Started again with a bound of 4, it reads the 5 from the replica.
    let mut start = world.start_config().await;
    start.limits.max_unauthentic = 4;
    let wiring = TestWiring {
        harness: Arc::new(ScriptedHarness::new(Vec::new())),
        computer: world.computer.clone(),
    };
    let running = Running::start(start, &wiring).await.unwrap();
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let local = Connection::open(&socket).await.unwrap();
    assert_eq!(local.about.unauthentic, 5);
    assert_eq!(local.about.unauthentic_last.last(), Some(&seq));
    let halted = local.about.halted.clone().unwrap();
    assert!(halted.contains("more than 4"), "{halted}");
    running.stop().await;
}

/// A backend rolled back and regrown while a home is away from its live
/// log is caught as the home comes back: the record it read last is
/// another now. A cloud home, with no replica, keeps that record's hash.
#[tokio::test(flavor = "multi_thread")]
async fn a_rollback_while_away_halts_the_home() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![say("Hi")]]).await;
    let new = world.new_chat(chat_id(), "hi");
    world.answered(new).await;

    // Away, rolled back by two, and regrown past where it was. The stall
    // takes hold first, so that the socket delivers nothing of it.
    world.backend.stall_live();
    tokio::time::sleep(Duration::from_millis(50)).await;
    world.backend.truncate(world.backend.log().len() - 2);
    for _ in 0..3 {
        let chat = chat_id();
        world.device.write(&world.backend, Body::Delete { chat });
    }
    let log = &running.home.log;
    let why = world.until("the halt", |_| log.halted()).await;
    assert_eq!(why, HomeLog::CHANGED_LOG);
    running.stop().await;
}

/// A halted home tells every client why, in words for its user, and a
/// keystroke asks its model nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_halted_home_says_why() {
    let mut world = World::new(HomeKind::Machine).await;
    let (c, _) = a_finished_turn(&mut world).await;
    world.backend.truncate(world.backend.log().len() - 1);
    let (running, _) = world.start(Vec::new()).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let mut local = Connection::open(&socket).await.unwrap();
    let halted = Some(HomeLog::SHORTER_LOG.to_owned());
    assert_eq!(local.about.halted, halted);
    // The connection takes a client of the hub, told the status, once it
    // says something.
    local.send(ToHome::Typing { chat: c }).await.unwrap();
    let status = async {
        loop {
            if let Some(ToCli::Session(ToClient::Status {
                halted: said, ..
            })) = local.recv().await.unwrap()
                && said == halted
            {
                return;
            }
        }
    };
    tokio::time::timeout(PATIENCE, status).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    running.stop().await;
    assert!(world.backend.usage().is_empty());
}

/// A log that would take a machine home's replica past its bound halts the
/// home, saying why, however authentic its records.
#[tokio::test(flavor = "multi_thread")]
async fn a_log_too_large_for_the_replica_halts_the_home() {
    let mut world = World::new(HomeKind::Machine).await;
    // Authentic, though the log rejects it, as no such chat exists.
    world.send(chat_id(), &"x".repeat(100_000));

    let mut start = world.start_config().await;
    start.limits.max_replica_bytes = 50_000;
    let wiring = TestWiring {
        harness: Arc::new(ScriptedHarness::new(Vec::new())),
        computer: world.computer.clone(),
    };
    let running = Running::start(start, &wiring).await.unwrap();
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let local = Connection::open(&socket).await.unwrap();
    let halted = local.about.halted.clone().unwrap();
    assert!(halted.contains("at most 50000 bytes"), "{halted}");
    running.stop().await;
    let replica = world.dir.path().join(MachineFiles::REPLICA);
    assert!(fs::metadata(replica).unwrap().len() <= 50_000);
}

// --- A cloud home's mark --- //

/// Runs a turn on a cloud home and stops it, which marks how far it read
/// on its computer, returning the chat.
pub(super) async fn a_cloud_turn(world: &mut World) -> ChatId {
    let (running, _) = world.start(vec![vec![say("Hi")]]).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    running.stop().await;
    c
}

/// The mark's slots on the world's computer.
pub(super) fn slots(world: &World) -> [Option<Vec<u8>>; 2] {
    Marks::SLOTS.map(|slot| world.computer.file(slot))
}

/// How far the log is marked.
pub(super) fn marked(world: &World) -> Option<u64> {
    let key = MarkKey::derive(&world.account.agent_secret(), &world.home);
    let slots = slots(world).into_iter().flatten();
    slots.filter_map(|slot| Some(key.verify(&slot)?.seq)).max()
}

/// The status a client that connects to the home now is told, and the
/// client's id.
pub(super) fn status(running: &Running) -> (ToClient, ClientId) {
    let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
    let client = running.home.hub.connect(tx);
    match rx.try_recv() {
        Ok((_, Outbound::Session(status))) => (status, client),
        _ => panic!("No status"),
    }
}

/// Starts a cloud home again, and checks that it halts for `why` and
/// stays halted: it writes nothing, to the log or to its mark.
pub(super) async fn assert_cloud_halts(world: &World, why: &str) {
    let (records, marked) = (world.backend.log().len(), slots(world));
    let (running, _) = world.start(vec![vec![say("Again")]]).await;
    let log = &running.home.log;
    assert_eq!(world.until("the halt", |_| log.halted()).await, why);
    tokio::time::sleep(Duration::from_millis(200)).await;
    running.stop().await;
    assert_eq!(world.backend.log().len(), records);
    assert_eq!(slots(world), marked);
}

/// A log rolled back while a cloud home slept, here by the turn's ack,
/// would reopen the turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_halts_on_a_shorter_log() {
    let mut world = World::new(HomeKind::Cloud).await;
    a_cloud_turn(&mut world).await;
    world.backend.truncate(world.backend.log().len() - 1);
    assert_cloud_halts(&world, HomeLog::SHORTER_LOG).await;
}

/// A log rolled back while a cloud home slept and regrown to the length it
/// had.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_halts_on_a_regrown_log() {
    let mut world = World::new(HomeKind::Cloud).await;
    a_cloud_turn(&mut world).await;
    let records = world.backend.log().len();
    world.backend.truncate(records - 2);
    for _ in 0..2 {
        let chat = chat_id();
        world.device.write(&world.backend, Body::Delete { chat });
    }
    assert_eq!(world.backend.log().len(), records);
    assert_cloud_halts(&world, HomeLog::CHANGED_LOG).await;
}

/// A cloud home marks a gated call's approval before the call runs. So,
/// killed before it could mark its stop, it halts on a log rolled back to
/// the call still waiting, where a second approval would run it twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_halts_on_an_approval_taken_back() {
    let mut world = World::new(HomeKind::Cloud).await;
    let script = vec![gated("c1", "echo hi"), say("Done")];
    let (running, _) = world.start(vec![script]).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.path_is(c, &["user: hi", "call c1 (gated)"]).await;
    let waiting = world.backend.log().len() as u64;
    let call = head(&world.model(), &c).unwrap();
    world.approve(c, call, true);
    world.answered(new).await;
    assert_eq!(world.computer.execs().len(), 1);

    // Its one mark is the tool's, past the approval and before the end.
    let secret = world.account.agent_secret();
    let key = MarkKey::derive(&secret, &world.home);
    let [Some(signed), None] = slots(&world) else {
        panic!("One mark");
    };
    let seq = key.verify(&signed).unwrap().seq;
    assert!(waiting < seq && seq < world.backend.log().len() as u64);

    drop(running);
    world.backend.truncate(waiting as usize);
    assert_cloud_halts(&world, HomeLog::SHORTER_LOG).await;
    assert_eq!(world.computer.execs().len(), 1);
}

/// A log that only grew while a cloud home slept is what it read, and
/// more, so the home goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_goes_on_with_a_grown_log() {
    let mut world = World::new(HomeKind::Cloud).await;
    let c = a_cloud_turn(&mut world).await;
    let send = world.send(c, "again");
    let (running, _) = world.start(vec![vec![say("Again")]]).await;
    world.answered(send).await;
    let expected = [
        "user: hi",
        "assistant: Hi",
        "user: again",
        "assistant: Again",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    assert_eq!(running.home.log.halted(), None);
    running.stop().await;
}

/// A computer without a valid mark, one never written, cut short, or not
/// signed by the home, starts a cloud home as a new reader, which takes the
/// log as it finds it, here rolled back.
#[tokio::test(flavor = "multi_thread")]
async fn no_valid_mark_reads_the_log_anew() {
    let spoils: [fn(&[u8]) -> Option<Vec<u8>>; 3] = [
        |_| None,
        |signed| Some(signed[..Mark::LEN - 1].to_vec()),
        |signed| {
            let mut changed = signed.to_vec();
            changed[7] ^= 1;
            Some(changed)
        },
    ];
    for spoil in spoils {
        let mut world = World::new(HomeKind::Cloud).await;
        a_cloud_turn(&mut world).await;
        let [Some(signed), None] = slots(&world) else {
            panic!("One mark");
        };
        world.computer = Arc::new(MemoryComputer::new(ComputerState::Ready));
        if let Some(spoiled) = spoil(&signed) {
            let slot = Path::new(Marks::SLOTS[0]);
            world.computer.write(slot, &spoiled).await.unwrap();
        }
        world.backend.truncate(world.backend.log().len() - 1);

        let (running, _) = world.start(vec![vec![say("Again")]]).await;
        let log = &running.home.log;
        world
            .until("the check", |_| log.is_checked().then_some(()))
            .await;
        world.assert_clean().await;
        assert_eq!(log.halted(), None);
        running.stop().await;
    }
}

/// Of two marks, the newer cut short, the older counts: a log that reaches
/// it goes on, and one that doesn't halts the home.
#[tokio::test(flavor = "multi_thread")]
async fn the_valid_slot_wins() {
    for (cut, halted) in [(0, None), (1, Some(HomeLog::SHORTER_LOG))] {
        let mut world = World::new(HomeKind::Cloud).await;
        let c = a_cloud_turn(&mut world).await;
        let older = world.backend.log().len();
        let send = world.send(c, "again");
        let (running, _) = world.start(vec![vec![say("Again")]]).await;
        world.answered(send).await;
        running.stop().await;
        let [Some(_), Some(newer)] = slots(&world) else {
            panic!("Two marks");
        };
        let slot = Path::new(Marks::SLOTS[1]);
        world.computer.write(slot, &newer[..40]).await.unwrap();

        world.backend.truncate(older - cut);
        let (running, _) = world.start(Vec::new()).await;
        let log = &running.home.log;
        world
            .until("the check", |_| log.is_checked().then_some(()))
            .await;
        assert_eq!(log.halted().as_deref(), halted);
        running.stop().await;
    }
}

/// A cloud home writes nothing before its computer answers, as it can't
/// check its log before: the computer shows as starting, a send's turn
/// asks the model but stores nothing, and a keystroke prefills nothing, as
/// that turn's request fills the cache. Then the send's turn is stored,
/// once.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_waits_for_its_computer() {
    let mut world = World::new(HomeKind::Cloud).await;
    let c = a_cloud_turn(&mut world).await;
    world.computer.set_state(ComputerState::Starting);
    let (running, harness) = world.start(vec![vec![say("Again")]]).await;
    let send = world.send(c, "again");
    let records = world.backend.log().len();
    let (status, client) = status(&running);
    let ToClient::Status { computer, .. } = status else {
        panic!("{status:?}");
    };
    assert_eq!(computer, ComputerState::Starting);
    world
        .until("the turn", |_| (!harness.turns().is_empty()).then_some(()))
        .await;
    running.home.take(client, ToHome::Typing { chat: c });
    assert!(running.home.waiting_prefills.lock().unwrap().is_empty());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(world.backend.log().len(), records);
    assert_eq!(harness.turns().len(), 1);

    world.computer.set_state(ComputerState::Ready);
    world.answered(send).await;
    let expected = [
        "user: hi",
        "assistant: Hi",
        "user: again",
        "assistant: Again",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    assert_eq!(harness.turns().len(), 1);
    running.stop().await;
    assert!(world.backend.usage().is_empty());
}

/// A halted cloud home tells its clients why, and a keystroke asks its
/// model nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_halted_cloud_home_says_why() {
    let mut world = World::new(HomeKind::Cloud).await;
    let c = a_cloud_turn(&mut world).await;
    world.backend.truncate(world.backend.log().len() - 1);
    let (running, _) = world.start(Vec::new()).await;
    let said = world
        .until("the halt in the status", |_| match status(&running) {
            (ToClient::Status { halted, .. }, client) =>
                halted.map(|why| (why, client)),
            _ => None,
        })
        .await;
    let (why, client) = said;
    assert_eq!(why, HomeLog::SHORTER_LOG);

    running.home.take(client, ToHome::Typing { chat: c });
    tokio::time::sleep(Duration::from_millis(100)).await;
    running.stop().await;
    assert!(world.backend.usage().is_empty());
}

// --- Starting over --- //

/// Runs a turn on the home, then has it read a record of the device's, and
/// stops it, returning the chat. A log cut by that record halts the home,
/// and taken as it is, reopens no turn.
async fn a_turn_then_a_record(world: &mut World) -> ChatId {
    let (running, _) = world.start(vec![vec![say("Hi")]]).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let chat = chat_id();
    world.device.write(&world.backend, Body::Delete { chat });
    let records = world.backend.log().len() as u64;
    let log = &running.home.log;
    world
        .until("the record", |_| {
            (log.read(|model| model.seq()) == records).then_some(())
        })
        .await;
    running.stop().await;
    c
}

/// Asks the home to start over once it halts, as a client does, and waits
/// until it takes the request: a machine home through its socket, which it
/// closes as it stops, and a cloud home through the relay, until it clears
/// its mark.
async fn start_over(world: &World) {
    match world.kind {
        HomeKind::Machine => {
            let socket = world.dir.path().join(MachineFiles::SOCKET);
            let mut local = loop {
                match Connection::open(&socket).await {
                    Ok(local) if local.about.halted.is_some() => break local,
                    _ => tokio::time::sleep(Duration::from_millis(10)).await,
                }
            };
            local.send(ToHome::StartOver).await.unwrap();
            while let Ok(Some(_)) = local.recv().await {}
        }
        _ => {
            let mut client = RelayClient::connect(world, device_key()).await;
            let halted = |message: &ToClient| match message {
                ToClient::Status { halted, .. } =>
                    halted.is_some().then_some(()),
                _ => None,
            };
            client.message(halted).await;
            client.send(ToHome::StartOver).await;
            let cleared = [Some(Vec::new()), Some(Vec::new())];
            world
                .until("the cleared mark", |_| {
                    (slots(world) == cleared).then_some(())
                })
                .await;
        }
    }
}

/// A halted home that a client asks to start over forgets what it read,
/// and starts again in the same process, taking the log as it is: it runs
/// again, and a cloud home marks its computer anew.
#[tokio::test(flavor = "multi_thread")]
async fn a_halted_home_starts_over() {
    for kind in [HomeKind::Machine, HomeKind::Cloud] {
        let mut world = World::new(kind).await;
        let c = a_turn_then_a_record(&mut world).await;
        world.backend.truncate(world.backend.log().len() - 1);

        let harness = ScriptedHarness::new(vec![vec![say("Again")]]);
        let wiring = world.wiring(Arc::new(harness));
        let (stop, stopped) = oneshot::channel();
        let run = Running::run(world.start_config().await, &wiring, async {
            stopped.await.unwrap();
            Ok(())
        });
        tokio::pin!(run);
        before_end(&mut run, start_over(&world)).await;

        let send = world.send(c, "again");
        let expected = [
            "user: hi",
            "assistant: Hi",
            "user: again",
            "assistant: Again",
        ];
        before_end(&mut run, world.answered(send)).await;
        before_end(&mut run, world.path_is(c, &expected)).await;
        stop.send(()).unwrap();
        run.await.unwrap();

        if kind == HomeKind::Cloud {
            let secret = world.account.agent_secret();
            let key = MarkKey::derive(&secret, &world.home);
            let [Some(signed), Some(cleared)] = slots(&world) else {
                panic!("Two slots");
            };
            let seq = world.backend.log().len() as u64;
            assert_eq!(key.verify(&signed).map(|mark| mark.seq), Some(seq));
            assert!(cleared.is_empty());
        }
    }
}

/// A home that hasn't halted refuses to start over, telling the client
/// that asks why, and changes nothing: it runs on.
#[tokio::test(flavor = "multi_thread")]
async fn a_running_home_refuses_to_start_over() {
    for kind in [HomeKind::Machine, HomeKind::Cloud] {
        let mut world = World::new(kind).await;
        let (running, _) = world.start(vec![vec![say("Hi")]]).await;
        let log = &running.home.log;
        world
            .until("the check", |_| log.is_checked().then_some(()))
            .await;

        let (tx, mut told) = mpsc::channel(Hub::CLIENT_QUEUE);
        let client = running.home.hub.connect(tx);
        running.home.take(client, ToHome::StartOver);
        let refused = std::iter::from_fn(|| told.try_recv().ok()).find_map(
            |(_, told)| match told {
                Outbound::Session(ToClient::StartOverRefused { why }) =>
                    Some(why),
                _ => None,
            },
        );
        assert_eq!(refused.as_deref(), Some(Home::NOT_HALTED));
        assert!(!*running.home.starting_over.borrow());

        let new = world.new_chat(chat_id(), "hi");
        world.answered(new).await;
        running.stop().await;
    }
}
