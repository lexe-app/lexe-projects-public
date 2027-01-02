//! A backend that misbehaves: stalls the live log, loses responses,
//! replays, withholds or reorders records, and sends more than a home
//! takes. The home goes on, and answers each request once.

use lexe_bot_core::log::{Body, HomeKind, Outcome, model::Rejection};

use super::*;
use crate::test_utils::backend::Route;

/// A live log that goes silent is dropped for a new one, and an append
/// waiting for its records reads them.
#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_live_log() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Hi")], vec![say("Hi again")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;

    world.backend.stall_live();
    let send = world.send(c, "still there?");
    world.answered(send).await;
    world
        .path_is(
            c,
            &[
                "user: hi",
                "assistant: Hi",
                "user: still there?",
                "assistant: Hi again",
            ],
        )
        .await;
    world.assert_clean().await;
    running.stop().await;
}

/// An append whose record landed, but whose response was lost, isn't
/// appended again.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_response() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![say("Hi")]]).await;
    world.backend.lose_responses(2);
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    world.path_is(c, &["user: hi", "assistant: Hi"]).await;
    world.assert_clean().await;
    running.stop().await;
}

/// Replayed records are rejected, the home's own and a device's request
/// alike, and the replayed request isn't answered again.
#[tokio::test(flavor = "multi_thread")]
async fn replayed_records() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Hi")], vec![say("Hi again")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;

    let log = world.backend.log();
    let request = 2;
    let ack = log.len() as u64;
    world.backend.replay(request);
    world.backend.replay(ack);
    let send = world.send(c, "again");
    world.answered(send).await;
    world
        .path_is(
            c,
            &[
                "user: hi",
                "assistant: Hi",
                "user: again",
                "assistant: Hi again",
            ],
        )
        .await;
    let model = world.model();
    let rejected = model.rejected().iter().map(|(_, why)| *why);
    let rejected = rejected.collect::<Vec<_>>();
    assert_eq!(rejected, [Rejection::Replayed, Rejection::Replayed]);
    assert_eq!(model.stray_answers(), []);
    running.stop().await;
}

/// A record the backend withholds, and two it reorders: the home answers
/// what the log shows, each once.
#[tokio::test(flavor = "multi_thread")]
async fn withheld_and_reordered_records() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("One")], vec![say("Two")]];
    let (running, _) = world.start(scripts).await;
    let (a, b) = (chat_id(), chat_id());
    let home = world.home;
    let new_chat = |chat, text: &str| Body::Request {
        home,
        chat: None,
        request: Request::NewChat {
            chat,
            text: text.to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        },
        run: None,
        trial: None,
    };

    // Withheld: the device's next record never reaches the log.
    let _ = world.device.seal(new_chat(chat_id(), "withheld"));
    let first = world.request(
        None,
        match new_chat(a, "one") {
            Body::Request { request, .. } => request,
            _ => unreachable!(),
        },
    );
    world.answered(first).await;
    assert_eq!(world.model().skips().len(), 1);

    // Reordered: the later of two records lands first, so the earlier is
    // a replay.
    let (early, early_sealed) = world.device.seal(new_chat(chat_id(), "early"));
    let (late, late_sealed) = world.device.seal(new_chat(b, "two"));
    world.backend.append(vec![late_sealed, early_sealed]);
    world.answered(late).await;
    world.path_is(b, &["user: two", "assistant: Two"]).await;

    let model = world.model();
    assert!(model.pending(&home).all(|p| p.re != early));
    assert_eq!(model.chats().count(), 2);
    let rejected = model.rejected().iter().map(|(_, why)| *why);
    assert_eq!(rejected.collect::<Vec<_>>(), [Rejection::Replayed]);
    running.stop().await;
}

/// A backend that sends more than a home takes, in a read, on the live log
/// or on the relay, is refused before it takes the home's memory: the home
/// reads fewer records at a time, or connects again, and goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_backend_that_sends_too_much() {
    let mut world = World::new(HomeKind::Cloud).await;
    let routes = [Route::Read, Route::Live, Route::Relay];
    for route in routes {
        world.backend.bloat(route, 2);
    }
    let (running, _) = world.start(vec![vec![say("Still here")]]).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    world
        .path_is(c, &["user: hi", "assistant: Still here"])
        .await;

    // Each reply too long cost a call more.
    let home = world.home;
    world
        .until("each route's third call", |_| {
            let called = routes.iter().all(|&r| world.backend.calls(r) >= 3);
            (called && world.backend.relay_connected(&home)).then_some(())
        })
        .await;
    running.stop().await;

    // A backend whose reads are too long even for one record is broken.
    world.backend.bloat(Route::Read, usize::MAX);
    let wiring = TestWiring {
        harness: Arc::new(ScriptedHarness::new(Vec::new())),
        computer: world.computer.clone(),
    };
    let start = Running::start(world.start_config().await, &wiring).await;
    let error = format!("{:#}", start.err().unwrap());
    assert!(error.contains("sent more than"), "{error}");
}

/// An append the backend takes and never shows wedges nothing: past its
/// patience the home says the log is unavailable, to its status and to the
/// chat's watchers; the user's stop ends the turn at once, detached from
/// the append, which nothing waits for then; and the home stops at once.
#[tokio::test(flavor = "multi_thread")]
async fn an_append_the_log_never_shows() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![say("Lost"), say("Never")]]).await;
    world.prompt_saved(&running).await;
    let c = chat_id();
    let mut watcher = Watcher::new(&running, c);
    world.backend.hold_after(world.backend.appended() + 2);
    let new = world.new_chat(c, "hi");
    world.backend.wait_held().await;
    world.backend.hide_appends(1);
    world.backend.release();

    // The reply's append waits, and the log counts as unavailable.
    let deadline = tokio::time::Instant::now() + PATIENCE;
    let error = loop {
        let error = watcher.run_error();
        if error.is_some() || tokio::time::Instant::now() > deadline {
            break error;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let error = error.expect("The run says the log is unavailable");
    assert!(error.contains("for the log"), "{error}");
    assert!(running.home.log.unavailable().is_some());

    // The stop's ack lands, and the turn writes nothing more.
    running.home.stop(c, None);
    world.answered(new).await;
    let records = test_utils::records(&world.backend, &world.account);
    let stopped = records.iter().any(|record| {
        matches!(
            &record.body,
            Body::Ack { re, outcome: Outcome::Stopped, .. } if *re == new
        )
    });
    assert!(stopped);
    assert_eq!(path(&world.model(), &c), ["user: hi"]);
    assert_eq!(running.home.log.awaited(), 0);
    let started = std::time::Instant::now();
    running.stop().await;
    assert!(started.elapsed() < Duration::from_secs(2));
}

/// A later backend's live log: a control message the home doesn't know is
/// skipped, as is a keepalive however it is written, and the entries after
/// them arrive on the same socket.
#[tokio::test(flavor = "multi_thread")]
async fn a_later_backends_control_messages_are_skipped() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.open_live_with(&[
        r#"{"notice":{"kind":"purge","before":9}}"#,
        r#"{ "keepalive" : true, "every" : 30 }"#,
    ]);
    let scripts = vec![vec![say("One")], vec![say("Two")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "one");
    world.answered(new).await;
    let send = world.send(c, "two");
    world.answered(send).await;
    let path = ["user: one", "assistant: One", "user: two", "assistant: Two"];
    world.path_is(c, &path).await;
    assert_eq!(world.backend.calls(Route::Live), 1);
    assert_eq!(running.home.log.unavailable(), None);
    running.stop().await;
}

/// A backend whose reads don't go on from the last record read, or whose
/// live log sends what isn't a JSON object, is broken: the home says so,
/// backs off and reconnects, and goes on once the backend does.
#[tokio::test(flavor = "multi_thread")]
async fn a_backend_that_reads_out_of_order() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("One")], vec![say("Two")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "one");
    world.answered(new).await;
    assert_eq!(world.backend.calls(Route::Live), 1);

    // Reads out of order, from the reconnect after a stall.
    world.backend.misread(usize::MAX);
    world.backend.stall_live();
    let log = &running.home.log;
    world
        .until("the home to say so", |_| {
            let why = log.unavailable()?;
            why.contains("doesn't go on").then_some(())
        })
        .await;

    // Fixed, but for one live socket that sends what isn't a JSON object.
    world.backend.misread(0);
    world.backend.open_live_with(&["[\"not\", \"an object\"]"]);
    let send = world.send(c, "two");
    world.answered(send).await;
    world
        .path_is(
            c,
            &["user: one", "assistant: One", "user: two", "assistant: Two"],
        )
        .await;
    world
        .until("the garbled socket, and one more", |_| {
            let calls = world.backend.calls(Route::Live);
            (calls >= 3 && log.unavailable().is_none()).then_some(())
        })
        .await;
    running.stop().await;
}

/// A backend that refuses every append holds up the home's writes, as their
/// order must, but no more: past its patience the home says the log is
/// unavailable, to its status and to the chat's watchers; it stops at once,
/// leaving what it couldn't write; and the next start writes it from the
/// log.
#[tokio::test(flavor = "multi_thread")]
async fn a_backend_that_refuses_appends() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("One"), Step::Wait]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let mut watcher = Watcher::new(&running, c);
    let new = world.new_chat(c, "one");
    world.path_is(c, &["user: one", "assistant: One"]).await;

    // A message steers the turn, whose user node the backend refuses.
    world.backend.refuse_appends(usize::MAX);
    let send = world.send(c, "two");
    let deadline = tokio::time::Instant::now() + PATIENCE;
    let error = loop {
        let error = watcher.run_error();
        if error.is_some() || tokio::time::Instant::now() > deadline {
            break error;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    assert!(error.expect("The run says so").contains("for the log"));
    assert!(running.home.log.unavailable().is_some());
    let started = std::time::Instant::now();
    running.stop().await;
    assert!(started.elapsed() < Duration::from_secs(2));

    world.backend.refuse_appends(0);
    let (running, _) = world.start(vec![vec![say("Two")]]).await;
    world.answered(new).await;
    world.answered(send).await;
    let expected =
        ["user: one", "assistant: One", "user: two", "assistant: Two"];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}
