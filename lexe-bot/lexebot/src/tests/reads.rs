//! A `read`, which says how far a device's user saw a chat, asks nothing of
//! a home: whichever device writes it, the home refuses nothing and doesn't
//! halt, before a restart or after.

use super::*;
use crate::test_utils::Device;

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_reads_reads_by() {
    reads_change_nothing(HomeKind::Machine).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_reads_reads_by() {
    reads_change_nothing(HomeKind::Cloud).await;
}

/// Writes a read of a chat whose turn ended from the world's device and
/// from another, then checks that the home took both as the model does and
/// still answers, before and after a restart.
async fn reads_change_nothing(kind: HomeKind) {
    let mut world = World::new(kind).await;
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;

    // Both reads name the newest record, the turn's end.
    let seen = world.model().seq() - 1;
    world
        .device
        .write(&world.backend, Body::Read { chat: c, seen });
    let mut other = Device::new(&world.account);
    other.write(&world.backend, Body::Read { chat: c, seen });
    world.read_by(&running).await;
    let log = &running.home.log;
    assert_eq!(log.read(|model| model.seen(&c)), Some(seen));
    assert_eq!(log.halted(), None);
    assert_eq!(log.read_unauthentic().count, 0);
    world.assert_clean().await;
    running.stop().await;

    // Restarted, the home reads them again from its replica.
    let (running, _) = world.start(vec![vec![say("Again")]]).await;
    let asked = world.send(c, "again");
    world.answered(asked).await;
    let log = &running.home.log;
    assert_eq!(log.read(|model| model.seen(&c)), Some(seen));
    assert_eq!(log.halted(), None);
    assert_eq!(
        path(&world.model(), &c),
        [
            "user: hi",
            "assistant: Hello",
            "user: again",
            "assistant: Again",
        ]
    );
    world.assert_clean().await;
    running.stop().await;
}
