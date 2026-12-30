//! A cloud home reports how long its start took, once, and its slow model
//! requests; a machine home never does.

use std::time::Instant;

use lexe_bot_agent::test_utils::endpoint::Reply;
use lexe_bot_core::{
    api::{RequestEnd, StartTimings},
    log::HomeKind,
};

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
    let began = Instant::now();
    let running = world.start_agent(&endpoint).await;
    world
        .until("the turn to ask while the computer is starting", |_| {
            running.home.clock.timings().asked_ms
        })
        .await;
    world.computer.set_state(ComputerState::Ready);
    world.answered(new).await;
    let report = reported(&world).await;
    let timings = world
        .until("the check and the first token", |_| {
            let timings = running.home.clock.timings();
            (timings.checked_ms.is_some() && timings.first_token_ms.is_some())
                .then_some(timings)
        })
        .await;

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
    assert!(started <= asked, "{timings:?}");
    assert!(asked <= computer, "{timings:?}");
    assert!(asked <= first_token, "{timings:?}");

    // The deadline can send a partial report before the check takes place.
    if report != timings {
        assert!(began.elapsed() >= StartClock::LATEST, "{report:?}");
    }
    assert_eq!(report.home, home);
    assert_eq!(report.caught_up_ms, Some(caught_up));
    assert_eq!(report.started_ms, Some(started));
    for (reported, timed) in [
        (report.computer_ms, computer),
        (report.checked_ms, checked),
        (report.asked_ms, asked),
        (report.first_token_ms, first_token),
    ] {
        if let Some(reported) = reported {
            assert_eq!(reported, timed);
        }
    }
    assert_eq!(report.mark_found, report.checked_ms.map(|_| false));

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
    running.home.stop(chat, None);
    running.stop().await;
}

/// A home that stops before its report is due reports what it timed so
/// far: here a turn that asked its model and had no token yet.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopping_home_reports_its_start_so_far() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    world.new_chat(chat, "hi");
    let began = Instant::now();
    let endpoint = ScriptedEndpoint::start([Reply::silent()]).await;
    let running = world.start_agent(&endpoint).await;
    let sent = |_: &_| (!endpoint.requests().is_empty()).then_some(());
    world.until("the turn's request", sent).await;
    assert!(began.elapsed() < StartClock::LATEST);
    running.stop().await;

    let timings = reported(&world).await;
    assert!(timings.asked_ms.is_some(), "{timings:?}");
    assert_eq!(timings.first_token_ms, None);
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

/// A turn stopped after a slow wait for its answer reports its request,
/// even to a backend without the route, which the home ignores.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_stopped_unanswered_is_reported() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.lack_slow();
    let chat = chat_id();
    world.new_chat(chat, "hi");
    let endpoint = ScriptedEndpoint::start([Reply::silent()]).await;
    let running = world.start_tapped(&endpoint).await;
    let sent = |_: &_| (!endpoint.requests().is_empty()).then_some(());
    world.until("the turn's request", sent).await;
    tokio::time::sleep(slow_wait()).await;
    running.home.stop(chat, None);

    let slow = world
        .until("the slow request", |_| {
            world.backend.slow().into_iter().next()
        })
        .await;
    assert_eq!(slow.home, world.home);
    assert_eq!((slow.attempt, slow.end), (1, RequestEnd::Stopped));
    assert!(slow.waited_ms > Running::SLOW_MS, "{slow:?}");
    world.assert_clean().await;
    running.stop().await;
}

/// A stop gives a backend that hangs one grace for both its reports, of
/// its start and of a slow request it cut off, short of hostd's kill.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_cuts_off_hung_reports() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.hold_reports(Duration::from_secs(60));
    let chat = chat_id();
    world.new_chat(chat, "hi");
    let endpoint = ScriptedEndpoint::start([Reply::silent()]).await;
    let running = world.start_tapped(&endpoint).await;
    let sent = world
        .until("the silent model request", |_| {
            (!endpoint.requests().is_empty()).then(tokio::time::Instant::now)
        })
        .await;
    // The tap timed the request before the endpoint saw it. A slow wait
    // exceeds SLOW_MS in whole milliseconds.
    let slow_at = sent + Duration::from_millis(u64::from(Running::SLOW_MS) + 1);
    tokio::time::sleep_until(slow_at).await;

    let stopping = Instant::now();
    tokio::time::timeout(PATIENCE, running.stop())
        .await
        .expect("Stop should cut off the held reports");
    assert_eq!(world.backend.timings().len(), 1);
    let slow = world.backend.slow();
    assert_eq!(slow.len(), 1);
    assert_eq!(slow[0].end, RequestEnd::Stopped);
    assert!(slow[0].waited_ms > Running::SLOW_MS);
    assert!(stopping.elapsed() >= Running::REPORT_GRACE);
}

/// A stop waits for the report of a slow request it cut off.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_waits_for_its_slow_report() {
    let mut world = World::new(HomeKind::Cloud).await;
    let endpoint = ScriptedEndpoint::start([Reply::silent()]).await;
    let running = world.start_tapped(&endpoint).await;
    reported(&world).await;

    world.new_chat(chat_id(), "hi");
    let sent = |_: &_| (!endpoint.requests().is_empty()).then_some(());
    world.until("the turn's request", sent).await;
    // The tap starts timing before the endpoint sees the request.
    tokio::time::sleep(slow_wait()).await;

    let hold = Duration::from_millis(500);
    world.backend.hold_reports(hold);

    let stopping = Instant::now();
    running.stop().await;
    let stopped = stopping.elapsed();
    assert!(stopped >= hold, "{stopped:?}");
    let slow = world.backend.slow();
    assert_eq!(slow.len(), 1, "{slow:?}");
    assert_eq!(slow[0].end, RequestEnd::Stopped);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_never_reports() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    let new = world.new_chat(chat_id(), "hi");
    world.answered(new).await;
    tokio::time::sleep(StartClock::QUIET + Duration::from_secs(1)).await;
    assert_eq!(world.backend.timings(), []);
    assert_eq!(world.backend.slow(), []);
    running.stop().await;
}

/// A little longer than a request waits before it is slow.
fn slow_wait() -> Duration {
    Duration::from_millis(u64::from(Running::SLOW_MS) + 100)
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
