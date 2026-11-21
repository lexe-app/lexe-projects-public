//! A backend that rolls the log back or changes a record halts a machine
//! home, which runs nothing more and keeps its replica.

use std::fs;

use lexe_bot_core::{
    api::SealedRecord,
    log::{Body, HomeKind, REPLICA_VERSION},
    session::ToHome,
};

use super::*;
use crate::{
    cli::Connection,
    local::ToCli,
    log::HomeLog,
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
    assert!(why.contains("shorter"), "{why}");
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
    };
    forger.write(
        &world.backend,
        Body::Request {
            home: world.home,
            chat: Some(chat_id()),
            request: big,
            run: None,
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
    assert!(halted.contains("past 50000 bytes"), "{halted}");
    running.stop().await;
    let replica = world.dir.path().join(MachineFiles::REPLICA);
    assert!(fs::metadata(replica).unwrap().len() <= 50_000);
}
