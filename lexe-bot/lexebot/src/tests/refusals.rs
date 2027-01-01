//! Requests the home can't do, as one whose answer the log would never
//! take or one of a kind it doesn't know, are refused once, with a failed
//! ack, and the home goes on.

use futures_util::FutureExt;
use lexe_bot_core::{
    ids::RoutineId,
    log::{
        Body, HomeKind, Outcome, Record, Routine, Schedule, model::Rejection,
    },
};
use serde_json::{Map, json};

use super::*;
use crate::{lanes, pairing::Pairing, plan::Answers, test_utils::Device};

/// How the home answered request `re`, if it did with an ack.
pub(super) fn ack(world: &World, re: RecordRef) -> Option<Outcome> {
    let records = test_utils::records(&world.backend, &world.account);
    let acks = records.into_iter().filter_map(|record| match record.body {
        Body::Ack {
            re: of, outcome, ..
        } if of == re => Some(outcome),
        _ => None,
    });
    let acks = acks.collect::<Vec<_>>();
    assert!(acks.len() <= 1, "Answered twice");
    acks.into_iter().next()
}

pub(super) fn refused(world: &World, re: RecordRef) -> bool {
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
        name: None,
        chat: None,
        own_chat: None,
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
        world.request(None, Request::Routine(Routine { home, ..routine }))
    });
    for re in requests {
        world.answered(re).await;
        assert!(refused(&world, re));
    }
    // The deleted one's record went to the log once, and was rejected.
    assert_eq!(world.model().rejected().len(), 1);
    running.stop().await;
}

/// Requests of a kind this lexebot doesn't know, as a later client writes
/// them, are refused with an ack that says to update, and the chat goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_later_kind_is_refused() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Hi")], vec![say("Still here")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;

    let later = later_kinds(&mut world, c);
    let send = world.send(c, "still there?");
    for re in later.into_iter().chain([send]) {
        world.answered(re).await;
    }
    let message = "Cloud's software is too old for this request. Cloud \
                   updates by itself, so try again later";
    for re in later {
        let failed = Outcome::Failed {
            message: message.to_owned(),
        };
        assert_eq!(ack(&world, re), Some(failed));
    }
    let expected = [
        "user: hi",
        "assistant: Hi",
        "user: still there?",
        "assistant: Still here",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// Requests of a kind this lexebot doesn't know, pending when the home
/// starts, are refused then, and only once.
#[tokio::test(flavor = "multi_thread")]
async fn a_later_kind_pending_at_a_start_is_refused_once() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![say("Hi")]]).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    running.stop().await;

    let later = later_kinds(&mut world, c);
    let (running, _) = world.start(Vec::new()).await;
    for re in later {
        world.answered(re).await;
    }
    running.stop().await;
    let (running, _) = world.start(vec![vec![say("Still here")]]).await;
    let send = world.send(c, "still there?");
    world.answered(send).await;

    let message = "This computer's lexebot is too old for this request, so \
                   run `lexebot update` on this computer, then try again";
    for re in later {
        let failed = Outcome::Failed {
            message: message.to_owned(),
        };
        assert_eq!(ack(&world, re), Some(failed));
    }
    world.assert_clean().await;
    running.stop().await;
}

/// Writes requests of a kind this lexebot doesn't know, as a later client
/// would: one about chat `c`, and one about no chat.
fn later_kinds(world: &mut World, c: ChatId) -> [RecordRef; 2] {
    let home = world.home;
    let about_c = json!({
        "kind": "request",
        "home": home,
        "chat": c,
        "request": { "kind": "pin_chat", "pinned": true },
        "run": null,
    });
    let about_none = json!({
        "kind": "request",
        "home": home,
        "chat": null,
        "request": { "kind": "set_reminder", "at": 1_800_000_000_000_u64 },
        "run": null,
    });
    [about_c, about_none]
        .map(|body| world.device.write_json(&world.backend, body))
}

/// Write the wire form so the same test can run on an older home.
#[tokio::test(flavor = "multi_thread")]
async fn select_model_is_refused_even_during_a_turn() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Working"), Step::Wait], vec![say("Done")]];
    let (running, harness) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "go");
    world.path_is(c, &["user: go", "assistant: Working"]).await;
    let chats = world.chat_records(c);
    let selection = chats.last().unwrap().as_ref();
    let records = test_utils::records(&world.backend, &world.account);
    let history = records
        .iter()
        .rev()
        .find(|r| matches!(r.body, Body::Node(_)));
    let history = history.unwrap().as_ref();
    let select = |target| {
        json!({
            "kind": "select_model", "target": target, "selection": selection,
            "history": history, "privacy": null,
        })
    };
    let tee = select(json!({"tee": "glm-5.3"}));
    let cases = [
        (Some(c), tee.clone()),
        (Some(c), select(json!({"zdr_confirmed": "b"}))),
        (Some(c), select(json!({"zdr_warning_off": "b"}))),
        (Some(c), select(json!({"other": "b"}))),
        (Some(c), json!({"kind": "select_model"})),
        (None, tee),
    ];
    let failed = Outcome::Failed {
        message: running.home.too_old().to_owned(),
    };
    for (live, requests) in [(true, &cases[..]), (false, &cases[..1])] {
        for (chat, request) in requests {
            let body = json!({
                "kind": "request", "home": world.home, "chat": chat,
                "request": request, "run": null,
            });
            let re = world.device.write_json(&world.backend, body);
            world.answered(re).await;
            assert_eq!(ack(&world, re), Some(failed.clone()));
        }
        world.read_by(&running).await;
        assert_eq!(world.model().running(&c), live);
        assert_eq!(world.chat_records(c), chats);
        assert_eq!(harness.turns().len(), 1);
        if live {
            running.home.stop(c, None);
            world.answered(new).await;
        }
    }
    let send = world.send(c, "again");
    world.answered(send).await;
    assert_eq!(ack(&world, send), Some(Outcome::Done));
    world.assert_clean().await;
    running.stop().await;
}

/// Starts the conditional writer and reserves a lane for a competing refusal.
async fn hold_choice_lane(
    world: &World,
    key: lanes::LaneKey,
    scripts: Vec<Vec<Step>>,
) -> (Running, Arc<ScriptedHarness>) {
    let harness = Arc::new(ScriptedHarness::new(scripts));
    let running = selections::start_accepting(world, harness.clone()).await;
    world.prompt_saved(&running).await;
    let home = &running.home;
    let (held, _) = mpsc::unbounded_channel();
    assert!(home.lanes.lock().unwrap().insert(key, held).is_none());
    (running, harness)
}

/// A refusal already in the queue answers one withheld choice. The same
/// lane must still refuse the other request for its own reason.
#[tokio::test]
async fn a_stale_withheld_batch_replans_its_sibling() {
    let world = World::new(HomeKind::Machine).await;
    let (running, harness) = hold_choice_lane(&world, None, Vec::new()).await;
    let home = &running.home;

    let mut other = Device::new(&world.account);
    let select = world.asks(None, Request::SelectModel { intent: None });
    let choice = other.write(&world.backend, select);
    let run = Request::RunRoutine {
        routine: RoutineId::from_rng(&mut SysRng::new()),
    };
    let sibling = other.write(&world.backend, world.asks(None, run));
    world.read_by(&running).await;
    let why = Pairing::UNPAIRED;
    assert_eq!(home.log.withheld(), [(choice, why), (sibling, why)]);

    let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
    let client = home.hub.connect(tx);
    home.hub.submitted(client, choice);
    home.hub.submitted(client, sibling);

    // Queue both batches on this thread before the writer can run.
    let first = Answers::refused([choice], "Earlier");
    assert!(home.log.try_hand(first.bodies));
    let mut lane = Box::pin(lanes::routine_lane(home));
    assert!(lane.as_mut().now_or_never().is_none());
    assert_eq!(home.log.waiting(), 2);
    tokio::time::timeout(PATIENCE, lane).await.unwrap().unwrap();

    assert_eq!(ack(&world, choice), paired::refused("Earlier"));
    let refusal = ack(&world, sibling);
    assert_eq!(refusal, paired::refused(why));
    let mut told = Vec::new();
    while let Ok((_, message)) = rx.try_recv() {
        if let Outbound::Answered { re, outcome } = message {
            told.push((re, outcome));
        }
    }
    assert_eq!(told, [(sibling, refusal.unwrap())]);
    assert!(harness.turns().is_empty());
    world.assert_clean().await;
    running.stop().await;
}

/// A queued answer wins after a lane panics. Cleanup still owns the
/// failed turn, but a later message must run in a fresh lane.
#[tokio::test]
async fn a_stale_panic_cleanup_still_fails_the_turn() {
    let mut world = World::new(HomeKind::Machine).await;
    let chat = chat_id();
    world.write_as_home(vec![models::old_chat(&world, chat, "glm-5.3", None)]);
    let (running, harness) =
        hold_choice_lane(&world, Some(chat), vec![vec![say("Hello")]]).await;
    let home = &running.home;
    let turn = world.send(chat, "first");
    let choice =
        world.request(Some(chat), Request::SelectModel { intent: None });
    world.read_by(&running).await;

    // Hold an ordinary write ahead of both answers.
    world.backend.hold_after(0);
    assert!(home.log.try_hand(vec![Body::Prompt(home.prompt.clone())]));
    tokio::time::timeout(PATIENCE, world.backend.wait_held())
        .await
        .unwrap();
    let first = Answers::refused([choice], "Earlier");
    assert!(home.log.try_hand(first.bodies));

    // Wake dispatch and panic while planning the turn.
    poison(&home.log.asked_stops);
    home.lanes.lock().unwrap().remove(&Some(chat));
    world.device.write(&world.backend, models::settings(None));
    stops(&running).await;
    world
        .until("queued cleanup", |_| {
            (home.log.waiting() == 2).then_some(())
        })
        .await;
    home.log.asked_stops.clear_poison();

    let next = world.send(chat, "next");
    world.read_by(&running).await;
    world.backend.release();
    world.assert_clean().await;
    let why = "An error in lexe.bot itself stopped the agent. Try again.";
    assert_eq!(ack(&world, choice), paired::refused("Earlier"));
    assert_eq!(ack(&world, turn), paired::refused(why));
    assert_eq!(ack(&world, next), Some(Outcome::Done));
    world
        .path_is(chat, &["user: next", "assistant: Hello"])
        .await;
    assert_eq!(harness.turns().len(), 1);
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
        from_chat: chat_id(),
        head: None,
    };
    let re = world.request(None, request);
    world.answered(re).await;
    assert!(refused(&world, re));

    let send = world.send(fork, "hi");
    let rename = world.request(
        Some(fork),
        Request::Rename {
            title: "Never".to_owned(),
        },
    );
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
    // A device's signature takes more than its node does besides the text,
    // so only an older release's message, unsigned, fits where the node
    // doesn't.
    world.device.own_key = None;
    // The long message's turn starts before the log refuses its node.
    let scripts =
        vec![vec![say("Hi")], vec![say("Lost")], vec![say("Still here")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;

    // The longest message whose request seals.
    let key = world.account.log_key();
    let seals = |len: usize| {
        let request = Request::Send {
            text: "a".repeat(len),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        let record = Record {
            v: Record::VERSION,
            epoch: 0,
            writer: world.device.writer,
            n: u64::MAX / 2,
            at: u64::MAX / 2,
            body: world.asks(Some(c), request),
            device: None,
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
    let (a, b) = (chat_id(), chat_id());
    for (chat, text) in [(a, "a"), (b, "b")] {
        let re = world.new_chat(chat, text);
        world.answered(re).await;
    }
    let in_b = user_node(&world.model(), &b, "b").unwrap();

    // Another chat's node.
    let set_head = Request::SetHead { head: Some(in_b) };
    assert!(asked(&mut world, Some(a), set_head.clone()).await);
    let fork = |chat, from_chat, head| Request::Fork {
        chat,
        from_chat,
        head: Some(head),
    };
    assert!(asked(&mut world, None, fork(chat_id(), a, in_b)).await);

    // A fork of b may move its head back onto b's message.
    let forked = chat_id();
    assert!(!asked(&mut world, None, fork(forked, b, in_b)).await);
    assert!(!asked(&mut world, Some(forked), set_head.clone()).await);

    // Not once b is deleted.
    world.device.write(&world.backend, Body::Delete { chat: b });
    assert!(asked(&mut world, Some(forked), set_head).await);
    running.stop().await;
}

/// Asks `request` about `chat` of the home, returning whether it was
/// refused.
async fn asked(
    world: &mut World,
    chat: Option<ChatId>,
    request: Request,
) -> bool {
    let re = world.request(chat, request);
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
