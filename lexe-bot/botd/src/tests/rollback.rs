//! A backend that rolls the log back or changes a record halts a machine
//! home, which runs nothing more and keeps its replica.

use std::fs;

use lexe_bot_core::{api::SealedRecord, log::HomeKind};

use super::*;
use crate::{cli::Connection, start::MachineFiles};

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
