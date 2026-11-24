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
    let (running, scripted) = world.start(scripts).await;
    let home = running.home.clone();
    let later = || Instant::now() + InUse::PERSON_WINDOW;
    let busy = |at| {
        let home = home.clone();
        async move { home.report_busy(at).await }
    };
    busy(Instant::now()).await;
    assert!(world.backend.busy().is_empty());

    // A turn runs, past a device's request's while. The home is in use
    // just before the turn takes stops, which it does once the harness has
    // the turn.
    let chat = chat_id();
    world.new_chat(chat, "hi");
    world
        .until("a turn", |_| {
            let taken = !scripted.turns().is_empty();
            (taken && home.in_use.at(later())).then_some(())
        })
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

/// A device's request waiting as the home starts, as the one whose wake
/// started it, puts it in use for a while after its turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_waiting_at_start_puts_the_home_in_use() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    let home = running.home.clone();
    world.answered(new).await;
    let later = Instant::now() + Duration::from_secs(60);
    assert!(home.in_use.at(later));
    running.stop().await;
}

/// A busy report the backend refuses is made again at the next check; one
/// it takes isn't, for a minute.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_busy_report_is_made_again() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![Step::Wait]]).await;
    let home = running.home.clone();
    world.new_chat(chat_id(), "hi");
    let t = Instant::now();
    world
        .until("a turn", |_| home.in_use.at(t).then_some(()))
        .await;
    let check = |secs| t + Duration::from_secs(secs);

    world.backend.refuse_busy(1);
    home.report_busy(check(0)).await;
    assert!(world.backend.busy().is_empty());
    home.report_busy(check(10)).await;
    assert_eq!(world.backend.busy(), [world.home]);
    home.report_busy(check(20)).await;
    assert_eq!(world.backend.busy(), [world.home]);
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
