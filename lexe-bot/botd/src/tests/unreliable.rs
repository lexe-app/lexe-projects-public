//! A backend that misbehaves: stalls the live log, loses responses, and
//! replays, withholds or reorders records. The home goes on, and answers
//! each request once.

use lexe_bot_core::log::{Body, HomeKind, model::Rejection};

use super::*;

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
    assert_clean(&world.model(), &world.home);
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
    assert_clean(&world.model(), &world.home);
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
        request: Request::NewChat {
            chat,
            home,
            text: text.to_owned(),
            attachments: Vec::new(),
            model: None,
        },
        run: None,
    };

    // Withheld: the device's next record never reaches the log.
    let _ = world.device.seal(new_chat(chat_id(), "withheld"));
    let first = world.request(match new_chat(a, "one") {
        Body::Request { request, .. } => request,
        _ => unreachable!(),
    });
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
