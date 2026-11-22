//! A cloud home measures its computer's disk once the computer answers,
//! then as runs end, at most once per [`Running::DISK_EVERY`], and its
//! status says the last measure. A machine home never measures.

use std::time::Instant;

use lexe_bot_agent::computer::Disk;
use lexe_bot_core::{log::HomeKind, session::DiskUse};

use super::*;

const GIB: u64 = 1 << 30;

#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_measures_as_it_answers_and_as_runs_end() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.computer.set_state(ComputerState::Starting);
    world.computer.set_disk(Some(Disk {
        total_bytes: 30 * GIB,
        free_bytes: 20 * GIB,
    }));
    let scripts = vec![vec![say("One")], vec![say("Two")]];
    let (running, _) = world.start(scripts).await;
    let quiet = Running::DISK_EVERY * 2;

    // Not before the computer answers
    tokio::time::sleep(quiet).await;
    assert!(world.computer.measured().is_empty());
    world.computer.set_state(ComputerState::Ready);
    let third = DiskUse {
        total_bytes: 30 * GIB,
        used_bytes: 10 * GIB,
    };
    until_shown(&world, &running, Some(third)).await;

    // Nor again until a run ends
    tokio::time::sleep(quiet).await;
    assert_eq!(world.computer.measured().len(), 1);
    world.computer.set_disk(Some(Disk {
        total_bytes: 30 * GIB,
        free_bytes: GIB / 2,
    }));
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let full = DiskUse {
        total_bytes: 30 * GIB,
        used_bytes: 30 * GIB - GIB / 2,
    };
    until_shown(&world, &running, Some(full)).await;

    // A run that ends soon after a measure waits for the next.
    let send = world.send(c, "again");
    world.answered(send).await;
    let measured = until_measured(&world, 3).await;
    for pair in measured.windows(2) {
        assert!(pair[1] - pair[0] >= Running::DISK_EVERY, "{measured:?}");
    }
    running.stop().await;
}

/// A tool server older than the measure fails it, which leaves the disk
/// unknown and the home as it was.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_tool_server_leaves_the_disk_unknown() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    until_measured(&world, 1).await;
    let new = world.new_chat(chat_id(), "hi");
    world.answered(new).await;
    let ToClient::Status { computer, disk, .. } = status(&running) else {
        unreachable!()
    };
    assert_eq!((computer, disk), (ComputerState::Ready, None));
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_never_measures() {
    let mut world = World::new(HomeKind::Machine).await;
    world.computer.set_disk(Some(Disk {
        total_bytes: 30 * GIB,
        free_bytes: 20 * GIB,
    }));
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    let new = world.new_chat(chat_id(), "hi");
    world.answered(new).await;
    tokio::time::sleep(Running::DISK_EVERY * 2).await;
    assert!(world.computer.measured().is_empty());
    let ToClient::Status { disk, .. } = status(&running) else {
        unreachable!()
    };
    assert_eq!(disk, None);
    running.stop().await;
}

/// The status a client that connects now is told.
fn status(running: &Running) -> ToClient {
    let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
    running.home.hub.connect(tx);
    match rx.try_recv() {
        Ok((_, Outbound::Session(status))) => status,
        _ => panic!("No status"),
    }
}

/// Waits until a status says the disk is `disk`.
async fn until_shown(world: &World, running: &Running, disk: Option<DiskUse>) {
    let shown = || match status(running) {
        ToClient::Status { disk, .. } => disk,
        _ => unreachable!(),
    };
    let deadline = tokio::time::Instant::now() + world.patience;
    while shown() != disk {
        assert!(tokio::time::Instant::now() < deadline, "{:?}", shown());
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Waits until the disk was measured `times` times, returning when.
async fn until_measured(world: &World, times: usize) -> Vec<Instant> {
    let deadline = tokio::time::Instant::now() + world.patience;
    loop {
        let measured = world.computer.measured();
        if measured.len() >= times {
            return measured;
        }
        assert!(tokio::time::Instant::now() < deadline, "{measured:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
