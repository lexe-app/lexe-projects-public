//! Whether a home is in use, which a cloud home says each minute.

use std::time::Instant;

use super::*;
use crate::in_use::InUse;

/// A cloud home is in use while a turn runs, but not at its gate, and for
/// a while after a device's request; it says it is busy only then.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_is_busy_while_in_use() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![Step::Wait], vec![gated("c1", "ls")]];
    let (running, _) = world.start(scripts).await;
    let home = running.home.clone();
    let later = || Instant::now() + InUse::PERSON_WINDOW;
    let busy = |at| {
        let home = home.clone();
        async move { home.report_busy(at).await }
    };
    busy(Instant::now()).await;
    assert!(world.backend.busy().is_empty());

    // A turn runs, past a device's request's while.
    let chat = chat_id();
    world.new_chat(chat, "hi");
    world
        .until("a turn", |_| home.in_use.at(later()).then_some(()))
        .await;
    busy(later()).await;
    assert!(world.backend.busy().contains(&world.home));

    // Done, the request's while is left.
    home.stop(chat);
    world
        .until("its end", |_| (!home.in_use.at(later())).then_some(()))
        .await;
    assert!(home.in_use.at(Instant::now()));

    // A turn at its gate doesn't run.
    world.send(chat, "go on");
    world
        .until("the gate", |model| {
            let gated = path(model, &chat).last()? == "call c1 (gated)";
            (gated && !home.in_use.at(later())).then_some(())
        })
        .await;
    running.stop().await;
}

/// A machine home is in use as a cloud home is, but never says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_never_says_it_is_busy() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![Step::Wait]]).await;
    let home = running.home.clone();
    world.new_chat(chat_id(), "hi");
    world
        .until("a turn", |_| home.in_use.at(Instant::now()).then_some(()))
        .await;
    home.report_busy(Instant::now()).await;
    assert!(world.backend.busy().is_empty());
    running.stop().await;
}
