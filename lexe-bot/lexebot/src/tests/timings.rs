//! A cloud home reports how long its start took, once; a machine home
//! never does.

use std::time::Instant;

use lexe_bot_agent::test_utils::endpoint::Reply;
use lexe_bot_core::{api::StartTimings, log::HomeKind};

use super::*;
use crate::timings::StartClock;

/// A start whose computer answers late, with a turn waiting, reports once
/// its check has ended and its turn's first token came, each step in order.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_reports_its_start_once() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.computer.set_state(ComputerState::Starting);
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    let replies = [Reply::text("Hello"), Reply::text("Again")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let late = Duration::from_millis(300);
    tokio::time::sleep(late).await;
    world.computer.set_state(ComputerState::Ready);
    world.answered(new).await;
    let timings = reported(&world).await;

    let StartTimings {
        home,
        caught_up_ms: Some(caught_up),
        started_ms: Some(started),
        computer_ms: Some(computer),
        checked_ms: Some(checked),
        mark_found: Some(false),
        asked_ms: Some(asked),
        first_token_ms: Some(first_token),
    } = timings
    else {
        panic!("Steps missing: {timings:?}");
    };
    assert_eq!(home, world.home);
    assert!(caught_up <= started, "{timings:?}");
    assert!(started <= computer, "{timings:?}");
    assert!(computer <= checked, "{timings:?}");
    assert!(u128::from(computer) >= late.as_millis(), "{timings:?}");
    assert!(started <= asked, "{timings:?}");
    assert!(asked <= first_token, "{timings:?}");

    // Not again for a later turn
    let send = world.send(chat, "again");
    world.answered(send).await;
    assert_eq!(world.backend.timings().len(), 1);
    running.stop().await;
}

/// A start with no turn reports once the wait is over, without a turn's
/// steps.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_without_a_turn_reports_after_the_wait() {
    let world = World::new(HomeKind::Cloud).await;
    let began = Instant::now();
    let (running, _) = world.start(Vec::new()).await;
    let timings = reported(&world).await;
    assert!(began.elapsed() >= StartClock::QUIET);
    assert!(timings.checked_ms.is_some(), "{timings:?}");
    assert_eq!((timings.asked_ms, timings.first_token_ms), (None, None));
    running.stop().await;
}

/// A first turn that never has a token holds the report until the latest
/// it waits, then it goes without the token.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_turn_without_a_token_reports_at_the_latest() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    world.new_chat(chat, "hi");
    let began = Instant::now();
    let endpoint = ScriptedEndpoint::start([Reply::silent()]).await;
    let running = world.start_agent(&endpoint).await;
    let timings = reported(&world).await;
    assert!(began.elapsed() >= StartClock::LATEST);
    assert!(timings.asked_ms.is_some(), "{timings:?}");
    assert_eq!(timings.first_token_ms, None);
    running.home.stop(chat);
    running.stop().await;
}

/// A backend without the route answers 404, and the home goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_backend_without_the_route_is_ignored() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.lack_timings();
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    let replies = [Reply::text("Hello"), Reply::text("Again")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    world.answered(new).await;
    reported(&world).await;
    let send = world.send(chat, "again");
    world.answered(send).await;
    world.assert_clean().await;
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_never_reports() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    let new = world.new_chat(chat_id(), "hi");
    world.answered(new).await;
    tokio::time::sleep(StartClock::QUIET + Duration::from_secs(1)).await;
    assert_eq!(world.backend.timings(), []);
    running.stop().await;
}

/// Waits for the start's one report.
async fn reported(world: &World) -> StartTimings {
    let timings = world
        .until("the start's timings", |_| {
            world.backend.timings().into_iter().next()
        })
        .await;
    assert_eq!(world.backend.timings().len(), 1);
    timings
}
