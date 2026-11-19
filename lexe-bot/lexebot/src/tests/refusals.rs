//! Requests whose answer the log would never take are refused once, with
//! a failed ack, and the home goes on.

use lexe_bot_core::{
    ids::RoutineId,
    log::{
        Body, HomeKind, Outcome, Record, Routine, Schedule, model::Rejection,
    },
};
use serde_json::Map;

use super::*;
use crate::test_utils::Device;

/// How the home answered request `re`, if it did with an ack.
fn ack(world: &World, re: RecordRef) -> Option<Outcome> {
    let records = test_utils::records(&world.backend, &world.account);
    let acks = records.into_iter().filter_map(|record| match record.body {
        Body::Ack { re: of, outcome } if of == re => Some(outcome),
        _ => None,
    });
    let acks = acks.collect::<Vec<_>>();
    assert!(acks.len() <= 1, "Answered twice");
    acks.into_iter().next()
}

fn refused(world: &World, re: RecordRef) -> bool {
    matches!(ack(world, re), Some(Outcome::Failed { .. }))
}

/// A routine request that reuses another home's routine id is refused,
/// whether the routine is live or deleted, in which case only the log
/// can tell.
#[tokio::test(flavor = "multi_thread")]
async fn another_homes_routine_id_is_refused() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let other = HomeId::from_rng(&mut SysRng::new());
    world
        .device
        .add_home(&world.backend, other, HomeKind::Machine, "Other");
    let mut as_other =
        Device::as_home(&world.account, other, HomeKind::Machine);
    let schedule = Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "UTC".to_owned(),
    };
    let theirs = |deleted| Routine {
        id: RoutineId::from_rng(&mut SysRng::new()),
        home: other,
        schedule: schedule.clone().into(),
        prompt: "Theirs".to_owned(),
        chat: None,
        enabled: true,
        auto: false,
        deleted,
        rest: Map::new(),
    };
    let (live, gone) = (theirs(false), theirs(true));
    for routine in [&live, &gone] {
        let body = Body::Routine {
            routine: routine.clone(),
            re: None,
        };
        as_other.write(&world.backend, body);
    }

    let home = world.home;
    let requests = [live, gone].map(|routine| {
        world.request(Request::Routine(Routine { home, ..routine }))
    });
    for re in requests {
        world.answered(re).await;
        assert!(refused(&world, re));
    }
    // The deleted one's record went to the log once, and was rejected.
    assert_eq!(world.model().rejected().len(), 1);
    running.stop().await;
}

/// A refused fork leaves no chat, so the log rejects a message to it, which
/// the home never sees.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_to_a_refused_fork_is_rejected() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let fork = chat_id();
    let home = world.home;
    let request = Request::Fork {
        chat: fork,
        home,
        from_chat: chat_id(),
        head: None,
    };
    let re = world.request(request);
    world.answered(re).await;
    assert!(refused(&world, re));

    let send = world.send(fork, "hi");
    let rename = world.request(Request::Rename {
        chat: fork,
        title: "Never".to_owned(),
    });
    let model = world.model();
    let rejected = model.rejected().iter().map(|(_, rejection)| *rejection);
    let unknown = [Rejection::UnknownChat, Rejection::UnknownChat];
    assert_eq!(rejected.collect::<Vec<_>>(), unknown);
    assert_eq!(model.pending(&home).count(), 0);
    assert_eq!((ack(&world, send), ack(&world, rename)), (None, None));
    running.stop().await;
}

/// A message whose request fits the log, but whose node doesn't, is
/// refused, and the chat goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_too_long_for_its_node_is_refused() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Hi")], vec![say("Still here")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;

    // The longest message whose request seals.
    let key = world.account.log_key();
    let seals = |len: usize| {
        let request = Request::Send {
            chat: c,
            text: "a".repeat(len),
            attachments: Vec::new(),
        };
        let record = Record {
            v: Record::VERSION,
            writer: world.device.writer,
            n: u64::MAX / 2,
            at: u64::MAX / 2,
            body: Body::Request { request, run: None },
        };
        let signer = world.account.account_key();
        key.seal_record(&mut SysRng::new(), &signer, &record)
            .is_ok()
    };
    let (mut fits, mut too_long) = (0, 1 << 20);
    while fits + 1 < too_long {
        let len = (fits + too_long) / 2;
        match seals(len) {
            true => fits = len,
            false => too_long = len,
        }
    }
    let long = world.send(c, &"a".repeat(fits));
    world.answered(long).await;
    let Some(Outcome::Failed { message }) = ack(&world, long) else {
        panic!("Not refused");
    };
    assert!(message.contains("Too long"), "{message}");

    let send = world.send(c, "still there?");
    world.answered(send).await;
    world
        .path_is(
            c,
            &[
                "user: hi",
                "assistant: Hi",
                "user: still there?",
                "assistant: Still here",
            ],
        )
        .await;
    world.assert_clean().await;
    running.stop().await;
}

/// `set_head` takes only a node of the chat's own tree, its fork's start
/// included, and `fork` only one of the chat it forks; neither takes a
/// node of a deleted chat.
#[tokio::test(flavor = "multi_thread")]
async fn heads_stay_on_their_trees() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("In a")], vec![say("In b")]];
    let (running, _) = world.start(scripts).await;
    let home = world.home;
    let (a, b) = (chat_id(), chat_id());
    for (chat, text) in [(a, "a"), (b, "b")] {
        let re = world.new_chat(chat, text);
        world.answered(re).await;
    }
    let in_b = user_node(&world.model(), &b, "b").unwrap();

    // Another chat's node.
    let set_head = Request::SetHead {
        chat: a,
        head: Some(in_b),
    };
    assert!(asked(&mut world, set_head).await);
    let fork = |chat, from_chat, head| Request::Fork {
        chat,
        home,
        from_chat,
        head: Some(head),
    };
    assert!(asked(&mut world, fork(chat_id(), a, in_b)).await);

    // A fork of b may move its head back onto b's message.
    let forked = chat_id();
    assert!(!asked(&mut world, fork(forked, b, in_b)).await);
    let back = Request::SetHead {
        chat: forked,
        head: Some(in_b),
    };
    assert!(!asked(&mut world, back.clone()).await);

    // Not once b is deleted.
    world.device.write(&world.backend, Body::Delete { chat: b });
    assert!(asked(&mut world, back).await);
    running.stop().await;
}

/// Asks `request` of the home, returning whether it was refused.
async fn asked(world: &mut World, request: Request) -> bool {
    let re = world.request(request);
    world.answered(re).await;
    refused(world, re)
}

/// A turn the provider refuses as the account has no credit left ends at
/// once, acked as such, for a client to tell.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_without_credit_ends_as_such() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![Step::NoCredit]]).await;
    let new = world.new_chat(chat_id(), "Hi");
    world.answered(new).await;
    assert_eq!(ack(&world, new), Some(Outcome::NoCredit));
    running.stop().await;
}
