//! Chats through every request a user can make.

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::Computer,
    harness::{
        Control, Harness, HarnessError, Turn, TurnControl, TurnEnd, TurnSink,
    },
    test_utils::{NOT_APPROVED, ScriptedHarness, Step, endpoint::Reply},
};
use lexe_bot_core::{
    ids::{Effort, ModelId, WriterId},
    log::{Body, HomeKind, Outcome, Request},
};
use tokio::sync::watch;

use super::{efforts::effort_setting, *};
use crate::{log::HomeLog, test_utils::Device};

/// A chat's whole life, on a machine home.
#[tokio::test(flavor = "multi_thread")]
async fn a_chats_life() {
    let mut world = World::new(HomeKind::Machine).await;
    let scripts = vec![
        // A reply.
        vec![say("Hello there")],
        // A tool call.
        vec![exec("c1", "ls"), say("One file")],
        // A gated call, allowed, and what follows it.
        vec![gated("c2", "rm a.txt")],
        vec![say("Removed")],
        // A gated call, denied.
        vec![gated("c3", "rm b.txt")],
        vec![say("Kept it")],
        // Stopped mid-turn.
        vec![say("Working"), Step::Wait, say("Never said")],
        // Steered mid-turn.
        vec![say("Thinking"), Step::Wait, say("Did both")],
        // An edit, and a regeneration.
        vec![say("Hi again")],
        vec![say("Hi once more")],
        // After the model changed.
        vec![say("From kimi")],
    ];
    let (running, harness) = world.start(scripts).await;
    let c = chat_id();

    // A new chat, and its reply.
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    world
        .path_is(c, &["user: hi", "assistant: Hello there"])
        .await;
    assert_eq!(world.model().chat(&c).unwrap().title, "hi");

    // A tool call runs on the computer.
    let send = world.send(c, "list files");
    world.answered(send).await;
    let model = world.model();
    assert_eq!(
        path(&model, &c)[2..],
        [
            "user: list files",
            "call c1",
            "result c1: ran ls",
            "assistant: One file",
        ]
    );

    // A gated call waits, the chat still running, until it is approved.
    let send = world.send(c, "remove a.txt");
    let call = world
        .until("the gated call", |model| {
            let head = head(model, &c)?;
            (path(model, &c).last()? == "call c2 (gated)").then_some(head)
        })
        .await;
    assert!(world.model().running(&c));
    assert!(world.computer.execs().iter().all(|e| e.argv[0] != "rm"));
    let approve = world.approve(c, call, true);
    world.answered(send).await;
    let model = world.model();
    assert_eq!(
        path(&model, &c)[6..],
        [
            "user: remove a.txt",
            "call c2 (gated)",
            "allowed",
            "result c2: ran rm a.txt",
            "assistant: Removed",
        ]
    );
    let approval = model.node(&head(&model, &c).unwrap()).unwrap();
    let approval = model.node(&approval.node.parent.unwrap()).unwrap();
    let approval = model.node(&approval.node.parent.unwrap()).unwrap();
    assert_eq!(approval.node.re, Some(approve));

    // A gated call, denied, never runs.
    let send = world.send(c, "remove b.txt");
    let call = world
        .until("the gated call", |model| {
            let head = head(model, &c)?;
            (path(model, &c).last()? == "call c3 (gated)").then_some(head)
        })
        .await;
    world.approve(c, call, false);
    world.answered(send).await;
    let model = world.model();
    assert_eq!(
        path(&model, &c)[11..],
        [
            "user: remove b.txt",
            "call c3 (gated)",
            "denied",
            "error c3: Denied",
            "assistant: Kept it",
        ]
    );
    let rms = world
        .computer
        .execs()
        .iter()
        .filter(|e| e.argv[0] == "rm")
        .count();
    assert_eq!(rms, 1);

    // An approval of a call that waits for none is refused.
    let late = world.approve(c, call, true);
    world.answered(late).await;

    // Stopped mid-turn.
    let send = world.send(c, "work");
    world
        .until("the turn to start", |model| {
            path(model, &c)
                .last()
                .is_some_and(|last| last == "assistant: Working")
                .then_some(())
        })
        .await;
    running.home.stop(c, None);
    world.answered(send).await;
    assert_eq!(
        path(&world.model(), &c).last().unwrap(),
        "assistant: Working"
    );

    // Steered mid-turn: the second message joins the first's turn, and
    // both are answered when it ends.
    let first = world.send(c, "first");
    world
        .until("the turn to start", |model| {
            path(model, &c)
                .last()
                .is_some_and(|last| last == "assistant: Thinking")
                .then_some(())
        })
        .await;
    let second = world.send(c, "second");
    world.answered(first).await;
    world.answered(second).await;
    let model = world.model();
    let tail = path(&model, &c);
    assert_eq!(
        tail[tail.len() - 4..],
        [
            "user: first",
            "assistant: Thinking",
            "user: second",
            "assistant: Did both",
        ]
    );
    let second_node = user_node(&model, &c, "second").unwrap();
    let Payload::User { from, author, .. } =
        &model.node(&second_node).unwrap().node.payload
    else {
        panic!("Not a user node");
    };
    assert_eq!(*from, Some(second));
    assert_eq!(*author, world.device.writer);

    // Rewind to before "first".
    let first_node = user_node(&model, &c, "first").unwrap();
    let parent = model.node(&first_node).unwrap().node.parent;
    let rewind = world.request(Some(c), Request::SetHead { head: parent });
    world.answered(rewind).await;
    assert_eq!(
        path(&world.model(), &c).last().unwrap(),
        "assistant: Working"
    );

    // Edit the first message: a sibling of it, and a turn.
    let hi = user_node(&model, &c, "hi").unwrap();
    let edit = world.request(
        Some(c),
        Request::Edit {
            node: hi,
            text: "hello".to_owned(),
            attachments: Vec::new(),
            tz: None,
        },
    );
    world.answered(edit).await;
    world
        .path_is(c, &["user: hello", "assistant: Hi again"])
        .await;

    // Regenerate from it: another reply beside the first.
    let model = world.model();
    let hello = user_node(&model, &c, "hello").unwrap();
    let regenerate =
        world.request(Some(c), Request::Regenerate { node: hello });
    world.answered(regenerate).await;
    world
        .path_is(c, &["user: hello", "assistant: Hi once more"])
        .await;
    assert_eq!(world.model().node(&hello).unwrap().children.len(), 2);

    // Fork from the edited message: shared history, a chat of its own.
    let f = chat_id();
    let fork = world.request(
        None,
        Request::Fork {
            chat: f,
            from_chat: c,
            head: Some(hello),
        },
    );
    world.answered(fork).await;
    let model = world.model();
    assert_eq!(path(&model, &f), ["user: hello"]);
    assert_eq!(model.chat(&f).unwrap().title, "hi (copy)");

    // Rename, and change the model: one the provider has, one it hasn't.
    let rename = world.request(
        Some(c),
        Request::Rename {
            title: "Greetings".to_owned(),
        },
    );
    let set_model = world.request(
        Some(c),
        Request::SetModel {
            model: ModelId::from("kimi-k3"),
        },
    );
    let bad_model = world.request(
        Some(c),
        Request::SetModel {
            model: ModelId::from("no-such-model"),
        },
    );
    world.answered(bad_model).await;
    let model = world.model();
    let chat = model.chat(&c).unwrap();
    assert_eq!(chat.title, "Greetings");
    assert_eq!(chat.model, Some(ModelId::from("kimi-k3")));
    let _ = (rename, set_model);
    let acks = test_utils::records(&world.backend, &world.account)
        .into_iter()
        .filter_map(|record| match record.body {
            Body::Ack { re, outcome, .. } => Some((re, outcome)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let outcome = |re| {
        acks.iter()
            .find(|(of, _)| *of == re)
            .map(|(_, o)| o.clone())
    };
    assert!(matches!(outcome(bad_model), Some(Outcome::Failed { .. })));
    assert!(matches!(outcome(late), Some(Outcome::Failed { .. })));

    // The next turn runs on the chat's model.
    let send = world.send(c, "again");
    world.answered(send).await;
    let turns = harness.turns();
    assert_eq!(turns.last().unwrap().model, ModelId::from("kimi-k3"));
    assert_eq!(turns[0].model, ModelId::from("glm-5.3"));

    world.assert_clean().await;
    running.stop().await;
}

/// Two chats run their turns at once.
#[tokio::test(flavor = "multi_thread")]
async fn two_chats_at_once() {
    let mut world = World::new(HomeKind::Cloud).await;
    let script = || vec![say("Working"), Step::Wait, say("Done")];
    let (running, _) = world.start(vec![script(), script()]).await;
    let (a, b) = (chat_id(), chat_id());
    let new_a = world.new_chat(a, "a");
    let new_b = world.new_chat(b, "b");

    // Both turns wait mid-way at once.
    world
        .until("both turns to start", |model| {
            let working = |chat| {
                path(model, chat)
                    .last()
                    .is_some_and(|last| last == "assistant: Working")
            };
            (working(&a) && working(&b)).then_some(())
        })
        .await;
    assert!(world.model().running(&a));
    assert!(world.model().running(&b));

    // Each goes on when its own message comes.
    let more_b = world.send(b, "go on");
    world.answered(new_b).await;
    world.answered(more_b).await;
    assert!(world.model().running(&a));
    world.send(a, "go on");
    world.answered(new_a).await;
    world
        .path_is(
            a,
            &[
                "user: a",
                "assistant: Working",
                "user: go on",
                "assistant: Done",
            ],
        )
        .await;

    world.assert_clean().await;
    running.stop().await;
}

/// A message sent to a chat that waits at a gate moves it on: the call ends
/// as not approved, and a later approval of it is refused. An approval that
/// comes first still opens the gate, and a message after it follows.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_moves_on_from_a_gate() {
    let not_approved = format!("error c1: {NOT_APPROVED}");
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![gated("c1", "rm a.txt")],
        vec![say("Kept it")],
        vec![gated("c2", "rm b.txt")],
        vec![Step::Wait, say("Removed it")],
    ];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let gate = |name: &'static str| {
        move |model: &Model| {
            let head = head(model, &c)?;
            (path(model, &c).last()? == name).then_some(head)
        }
    };

    let new = world.new_chat(c, "remove a.txt");
    let call = world.until("the first gate", gate("call c1 (gated)")).await;
    // Until the turn waits at its gate, a message would join it, and its
    // script ends at the call.
    Watcher::new(&running, c)
        .until_run(RunState::WaitingApproval)
        .await;
    let send = world.send(c, "never mind");
    world.answered(new).await;
    world.answered(send).await;
    world
        .path_is(
            c,
            &[
                "user: remove a.txt",
                "call c1 (gated)",
                &not_approved,
                "user: never mind",
                "assistant: Kept it",
            ],
        )
        .await;
    let late = world.approve(c, call, true);
    world.answered(late).await;

    // The approval first, then a message, both while it waits, in one
    // append. The home applies a batch a record at a time, so the approved
    // turn may begin before the message shows, and its script waits for it.
    let send = world.send(c, "remove b.txt");
    let call = world
        .until("the second gate", gate("call c2 (gated)"))
        .await;
    let approve = Request::Approve {
        call,
        allow: true,
        sig: None,
    };
    let message = Request::Send {
        text: "and then?".to_owned(),
        attachments: Vec::new(),
        tz: None,
        after_stop: None,
        continues: false,
    };
    let after = world.requests(vec![(Some(c), approve), (Some(c), message)])[1];
    world.answered(send).await;
    world.answered(after).await;
    let model = world.model();
    let tail = path(&model, &c);
    assert_eq!(
        tail[5..],
        [
            "user: remove b.txt",
            "call c2 (gated)",
            "allowed",
            "result c2: ran rm b.txt",
            "user: and then?",
            "assistant: Removed it",
        ]
    );

    let rms = world
        .computer
        .execs()
        .iter()
        .map(|e| e.argv.join(" "))
        .collect::<Vec<_>>();
    assert_eq!(rms, ["rm b.txt"]);
    let acks = test_utils::records(&world.backend, &world.account)
        .into_iter()
        .filter_map(|record| match record.body {
            Body::Ack { re, outcome, .. } => Some((re, outcome)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let refused = acks.iter().any(|(re, outcome)| {
        *re == late && matches!(outcome, Outcome::Failed { .. })
    });
    assert!(refused);
    world.assert_clean().await;
    running.stop().await;
}

/// A message to a chat whose head is a call without a result never lands
/// under the call: the harness closes the call first. So after a stop at a
/// gate, and after a turn that failed just after storing a call.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_never_lands_under_an_open_call() {
    let not_approved = format!("error c1: {NOT_APPROVED}");
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![gated("c1", "rm a.txt")],
        vec![say("Kept it")],
        vec![exec("c2", "ls")],
        vec![say("Listed nothing")],
    ];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();

    // Stopped at a gate, then a message.
    let new = world.new_chat(c, "remove a.txt");
    let call = world
        .until("the gate", |model| {
            let last = path(model, &c).last()?.clone();
            (last == "call c1 (gated)")
                .then(|| head(model, &c))
                .flatten()
        })
        .await;
    running.home.stop(c, None);
    world.answered(new).await;
    let send = world.send(c, "never mind");
    world.answered(send).await;
    world
        .path_is(
            c,
            &[
                "user: remove a.txt",
                "call c1 (gated)",
                &not_approved,
                "user: never mind",
                "assistant: Kept it",
            ],
        )
        .await;
    let late = world.approve(c, call, true);
    world.answered(late).await;

    // A turn that fails just after storing a call, then a message.
    world.computer.set_state(ComputerState::Failed);
    let send = world.send(c, "list files");
    world.answered(send).await;
    assert_eq!(path(&world.model(), &c).last().unwrap(), "call c2");
    world.computer.set_state(ComputerState::Ready);
    let again = world.send(c, "try again");
    world.answered(again).await;
    let model = world.model();
    assert_eq!(
        path(&model, &c)[5..],
        [
            "user: list files",
            "call c2",
            "error c2: Interrupted; not run again",
            "user: try again",
            "assistant: Listed nothing",
        ]
    );
    assert!(world.computer.execs().is_empty());
    world.assert_clean().await;
    running.stop().await;
}

/// A regeneration or an edit of the message whose turn is running waits
/// for that turn, then puts its reply beside the turn's, not under it, even
/// if the turn's reply lands after the request. A delete during a turn
/// ends it, and the home writes nothing more.
#[tokio::test(flavor = "multi_thread")]
async fn requests_about_a_running_turn() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![say("Working")],
        vec![say("Again")],
        vec![say("Busy")],
        vec![say("Edited")],
        vec![say("Busy"), Step::Wait],
    ];
    let (running, _) = world.start(scripts).await;
    world.prompt_saved(&running).await;
    let c = chat_id();
    let last_is = |chat, text: &'static str| {
        move |model: &Model| {
            let last = path(model, &chat).last()?.clone();
            (last == text).then_some(())
        }
    };

    // Regenerate the first message after its turn wrote it, but before
    // the turn's reply lands.
    world.backend.hold_after(world.backend.appended() + 2);
    world.new_chat(c, "hi");
    world.backend.wait_held().await;
    let hi = user_node(&world.model(), &c, "hi").unwrap();
    let regenerate = world.request(Some(c), Request::Regenerate { node: hi });
    world.backend.release();
    world.answered(regenerate).await;
    world.path_is(c, &["user: hi", "assistant: Again"]).await;
    assert_eq!(world.model().node(&hi).unwrap().children.len(), 2);

    // Edit the next message the same way.
    world.backend.hold_after(world.backend.appended() + 1);
    world.send(c, "second");
    world.backend.wait_held().await;
    let second = user_node(&world.model(), &c, "second").unwrap();
    let edit = world.request(
        Some(c),
        Request::Edit {
            node: second,
            text: "second, edited".to_owned(),
            attachments: Vec::new(),
            tz: None,
        },
    );
    world.backend.release();
    world.answered(edit).await;
    world
        .path_is(
            c,
            &[
                "user: hi",
                "assistant: Again",
                "user: second, edited",
                "assistant: Edited",
            ],
        )
        .await;

    // Delete the chat while a turn runs.
    let send = world.send(c, "third");
    world.until("the turn", last_is(c, "assistant: Busy")).await;
    world.device.write(&world.backend, Body::Delete { chat: c });
    let deleted_at = world.backend.log().len();
    let home = world.home;
    world
        .until("the turn to end", |model| {
            let pending = model.pending(&home).any(|p| p.re == send);
            let idle = running.home.lanes.lock().unwrap().is_empty();
            (!pending && idle).then_some(())
        })
        .await;
    let records = test_utils::records(&world.backend, &world.account);
    let after = records[deleted_at..]
        .iter()
        .filter(|record| record.writer == WriterId::from(home));
    assert_eq!(after.count(), 0);
    let model = world.model();
    assert_eq!(model.rejected(), []);
    assert_eq!(model.stray_answers(), []);
    running.stop().await;
}

/// A move of the chat's head written while a turn runs stops the turn, as
/// the user's stop does, then goes: a rewind, a switch to another branch,
/// an edit and a regeneration, and a rewind the home reads only as it
/// starts again.
#[tokio::test(flavor = "multi_thread")]
async fn a_head_move_stops_the_running_turn_then_goes() {
    let mut world = World::new(HomeKind::Cloud).await;
    let busy = || vec![say("Busy"), Step::Wait, say("Never said")];
    let scripts = vec![
        vec![say("Hi")],
        busy(),
        busy(),
        busy(),
        vec![say("Edited")],
        busy(),
        vec![say("Again")],
        busy(),
    ];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let hi = head(&world.model(), &c);

    // A rewind.
    let one = send_busy(&mut world, c, "one").await;
    let one_leaf = head(&world.model(), &c);
    let rewind = world.request(Some(c), Request::SetHead { head: hi });
    world.answered(rewind).await;
    let mut expected = vec!["user: hi", "assistant: Hi"];
    world.path_is(c, &expected).await;

    // A switch to the branch the rewind left.
    let two = send_busy(&mut world, c, "two").await;
    let switch = world.request(Some(c), Request::SetHead { head: one_leaf });
    world.answered(switch).await;
    expected.extend(["user: one", "assistant: Busy"]);
    world.path_is(c, &expected).await;

    // An edit of the running turn's message.
    let three = send_busy(&mut world, c, "three").await;
    let node = user_node(&world.model(), &c, "three").unwrap();
    let edit = Request::Edit {
        node,
        text: "three, edited".to_owned(),
        attachments: Vec::new(),
        tz: None,
    };
    let edit = world.request(Some(c), edit);
    world.answered(edit).await;
    expected.extend(["user: three, edited", "assistant: Edited"]);
    world.path_is(c, &expected).await;

    // A regeneration of the running turn's message.
    let four = send_busy(&mut world, c, "four").await;
    let node = user_node(&world.model(), &c, "four").unwrap();
    let regenerate = world.request(Some(c), Request::Regenerate { node });
    world.answered(regenerate).await;
    expected.extend(["user: four", "assistant: Again"]);
    world.path_is(c, &expected).await;

    // A rewind written while the home is down, which leaves the turn open.
    let five = send_busy(&mut world, c, "five").await;
    running.stop().await;
    let rewind = world.request(Some(c), Request::SetHead { head: hi });
    let (running, _) = world.start(vec![busy()]).await;
    world.answered(rewind).await;
    world.path_is(c, &["user: hi", "assistant: Hi"]).await;

    for send in [one, two, three, four, five] {
        assert_eq!(outcome(&world, send), Some(Outcome::Stopped));
    }
    world.assert_clean().await;
    running.stop().await;
}

/// A move of the chat's head written while a turn waits at its gate ends
/// the turn as stopped, then goes, also when the home reads it only as it
/// starts again.
#[tokio::test(flavor = "multi_thread")]
async fn a_head_move_ends_a_turn_at_its_gate_then_goes() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![gated("c1", "rm a.txt")],
        vec![say("Kept it")],
        vec![gated("c2", "rm b.txt")],
    ];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();

    // An edit of the turn's message.
    let new = world.new_chat(c, "remove a.txt");
    until_gate(&world, c, "c1").await;
    let node = user_node(&world.model(), &c, "remove a.txt").unwrap();
    let edit = Request::Edit {
        node,
        text: "keep a.txt".to_owned(),
        attachments: Vec::new(),
        tz: None,
    };
    let edit = world.request(Some(c), edit);
    world.answered(edit).await;
    let kept = ["user: keep a.txt", "assistant: Kept it"];
    world.path_is(c, &kept).await;
    let kept_it = head(&world.model(), &c);

    // A rewind written while the home is down.
    let send = world.send(c, "remove b.txt");
    until_gate(&world, c, "c2").await;
    running.stop().await;
    let rewind = world.request(Some(c), Request::SetHead { head: kept_it });
    let (running, _) = world.start(Vec::new()).await;
    world.answered(rewind).await;
    world.path_is(c, &kept).await;

    assert_eq!(outcome(&world, new), Some(Outcome::Stopped));
    assert_eq!(outcome(&world, send), Some(Outcome::Stopped));
    world.assert_clean().await;
    running.stop().await;
}

/// What isn't a move of the chat's head behind its open turn stops nothing:
/// a message sent while the turn runs joins it, and a rewind written once
/// the turn ended just goes.
#[tokio::test(flavor = "multi_thread")]
async fn a_steer_or_a_later_move_stops_nothing() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![say("Hi")],
        vec![say("Busy"), Step::Wait, say("Steered")],
    ];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let hi = head(&world.model(), &c);

    // A message while the turn runs.
    let work = send_busy(&mut world, c, "work").await;
    let steer = world.send(c, "and this");
    world.answered(work).await;
    world.answered(steer).await;
    let expected = [
        "user: hi",
        "assistant: Hi",
        "user: work",
        "assistant: Busy",
        "user: and this",
        "assistant: Steered",
    ];
    world.path_is(c, &expected).await;

    // A rewind after the turn.
    let rewind = world.request(Some(c), Request::SetHead { head: hi });
    world.answered(rewind).await;
    world.path_is(c, &["user: hi", "assistant: Hi"]).await;

    assert_eq!(outcome(&world, work), Some(Outcome::Done));
    assert_eq!(outcome(&world, steer), Some(Outcome::Done));
    world.assert_clean().await;
    running.stop().await;
}

/// A move of the chat's head written before an approval of the call its
/// turn waits at, the home reading both at once, cuts the turn off: the
/// call never runs, the approval is refused, the turn ends as stopped, and
/// the move goes. The call, a gated `rm` the scripted harness runs to its
/// end once approved, stands for one that can't be cancelled.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_before_an_approval_cuts_the_call_off() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(at_a_gate()).await;
    let (c, hi, send, call) = turn_at_a_gate(&mut world).await;
    running.stop().await;

    let rewind = world.request(Some(c), Request::SetHead { head: hi });
    let approve = world.approve(c, call, true);
    let (running, _) = world.start(Vec::new()).await;
    world.answered(rewind).await;
    world.path_is(c, &["user: hi", "assistant: Hi"]).await;

    assert!(!world.computer.execs().iter().any(removes));
    assert!(below(&world.model(), call).is_empty());
    assert_eq!(outcome(&world, send), Some(Outcome::Stopped));
    let refused = Outcome::Failed {
        message: "Nothing waits for this approval".to_owned(),
    };
    assert_eq!(outcome(&world, approve), Some(refused));
    world.assert_clean().await;
    running.stop().await;
}

/// A call that its turn began before a move of the chat's head was written
/// runs to its end, as one that can't be cancelled does: then the turn ends
/// as stopped, saying nothing more, and the move goes.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_begun_before_a_move_runs_to_its_end() {
    let mut world = World::new(HomeKind::Cloud).await;
    let mut scripts = at_a_gate();
    scripts.push(vec![say("Never said")]);
    let (harness, mut ends) = Ends::new(scripts);
    let running = world.start_with(harness).await;
    world.prompt_saved(&running).await;
    let (c, hi, send, call) = turn_at_a_gate(&mut world).await;
    let ran = |world: &World| {
        let execs = world.computer.execs();
        execs.iter().filter(|exec| removes(exec)).count()
    };

    // The approval goes in and the call runs; its result waits.
    world.backend.hold_after(world.backend.appended() + 1);
    world.approve(c, call, true);
    world.backend.wait_held().await;
    assert_eq!(ran(&world), 1);

    // The move stops the turn in its third run, after the reply's and the
    // one that reached the gate.
    let rewind = world.request(Some(c), Request::SetHead { head: hi });
    ended(&mut ends, 3, "The turn heard the move").await;
    world.backend.release();
    world.answered(rewind).await;
    world.path_is(c, &["user: hi", "assistant: Hi"]).await;

    assert_eq!(ran(&world), 1);
    let ran_call = ["allowed", "result c1: ran rm a.txt"];
    world
        .until("the call's result", |model| {
            (below(model, call) == ran_call).then_some(())
        })
        .await;
    assert_eq!(outcome(&world, send), Some(Outcome::Stopped));
    world.assert_clean().await;
    running.stop().await;
}

/// A message written after a move of the chat's head, the home reading both
/// at once while a turn waits at its gate, is no steer of that turn: the
/// turn ends as stopped, with its call never run, and the message opens a
/// turn of its own on the moved head.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_after_a_move_opens_its_own_turn() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(at_a_gate()).await;
    let (c, hi, send, call) = turn_at_a_gate(&mut world).await;
    running.stop().await;

    let rewind = world.request(Some(c), Request::SetHead { head: hi });
    let message = world.send(c, "never mind");
    let (running, _) = world.start(vec![vec![say("Fine")]]).await;
    world.answered(rewind).await;
    world.answered(message).await;
    let expected = [
        "user: hi",
        "assistant: Hi",
        "user: never mind",
        "assistant: Fine",
    ];
    world.path_is(c, &expected).await;

    assert!(!world.computer.execs().iter().any(removes));
    assert!(below(&world.model(), call).is_empty());
    assert_eq!(outcome(&world, send), Some(Outcome::Stopped));
    assert_eq!(outcome(&world, message), Some(Outcome::Done));
    world.assert_clean().await;
    running.stop().await;
}

/// A stop reaches a turn whose harness waits for its sink, as while the
/// log is slow to take a node.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_reaches_a_turn_waiting_for_the_log() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Partly"), say("Never")]];
    let (harness, mut ends) = Ends::new(scripts);
    let running = world.start_with(harness).await;
    world.prompt_saved(&running).await;

    // The chat and its message go in; the reply waits.
    world.backend.hold_after(world.backend.appended() + 2);
    let c = chat_id();
    let mut watcher = Watcher::new(&running, c);
    let new = world.new_chat(c, "hi");
    world.backend.wait_held().await;
    running.home.stop(c, None);
    ended(&mut ends, 1, "The turn heard the stop").await;

    world.backend.release();
    world.answered(new).await;
    world.path_is(c, &["user: hi", "assistant: Partly"]).await;
    // The home tells its watchers of the reply once it has read it back,
    // which may be after the reply is in the log.
    watcher.until_items(2).await;
    let acks = test_utils::records(&world.backend, &world.account);
    let stopped = acks.iter().any(|record| {
        matches!(
            &record.body,
            Body::Ack { re, outcome: Outcome::Stopped, .. } if *re == new
        )
    });
    assert!(stopped);
    world.assert_clean().await;
    assert_eq!(watcher.items(), 0);
    running.stop().await;
}

/// A stopped turn may still finish nodes, as the agent's harness closes the
/// calls it won't run. Each is stored, and watchers see it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_turn_finishes_its_closing_nodes() {
    /// Waits for a stop, then finishes two replies.
    struct Closes;

    #[async_trait]
    impl Harness for Closes {
        async fn run(
            &self,
            _: Turn,
            _: &dyn Computer,
            out: &mut dyn TurnSink,
            ctl: &mut TurnControl,
        ) -> Result<TurnEnd, HarnessError> {
            while ctl.recv().await.is_some_and(|c| c != Control::Stop) {}
            for text in ["Stopped", "Closed"] {
                let payload = Payload::Assistant {
                    text: text.to_owned(),
                    reasoning: None,
                    model: ModelId::from("glm-5.3"),
                    usage: None,
                };
                let item = out.begin();
                out.finish(item, payload, None).await?;
            }
            Ok(TurnEnd::Stopped)
        }

        async fn compact(&self, _: Turn) -> Result<Payload, HarnessError> {
            Err(HarnessError::Invalid("Never compacts".to_owned()))
        }
    }

    #[async_trait]
    impl Agent for Closes {
        fn prompt(&self) -> Prompt {
            Prompt {
                system: String::new(),
                tools: Vec::new(),
            }
        }

        async fn request(
            &self,
            _: &Turn,
            _: &dyn Computer,
        ) -> Option<ProviderRequest> {
            None
        }
    }

    let mut world = World::new(HomeKind::Cloud).await;
    let running = world.start_with(Arc::new(Closes)).await;
    let c = chat_id();
    let mut watcher = Watcher::new(&running, c);

    let new = world.new_chat(c, "hi");
    world.path_is(c, &["user: hi"]).await;
    running.home.stop(c, None);
    world.answered(new).await;
    let expected = ["user: hi", "assistant: Stopped", "assistant: Closed"];
    world.path_is(c, &expected).await;
    let records = test_utils::records(&world.backend, &world.account);
    let stopped = records.iter().any(|record| {
        matches!(
            &record.body,
            Body::Ack { re, outcome: Outcome::Stopped, .. } if *re == new
        )
    });
    assert!(stopped);

    assert_eq!(watcher.items(), world.model().path(&c).len());
    running.stop().await;
}

/// A stop that finds a turn open before its lane begins it, as one sent to
/// a home just woken may, stops the turn as it begins: the log keeps the
/// message, and nothing of the reply.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_before_the_lane_begins_the_turn_stops_it() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Reply")], vec![say("Reply")]];
    let (running, _) = world.start(scripts).await;
    let home = running.home.clone();
    let (a, b) = (chat_id(), chat_id());

    // A lane held for chat a keeps the home from beginning its turn until
    // the stop has found it open.
    let (held, _stops) = mpsc::unbounded_channel();
    home.lanes.lock().unwrap().insert(Some(a), held);
    let new = world.new_chat(a, "in a");
    world
        .until("a's turn open at the home", |_| {
            home.log.read(|model| model.running(&a)).then_some(())
        })
        .await;
    home.stop(a, None);
    home.lanes.lock().unwrap().remove(&Some(a));

    // Another chat's request has the home look for work again.
    let other = world.new_chat(b, "in b");
    world.answered(new).await;
    world.answered(other).await;
    assert_eq!(outcome(&world, new), Some(Outcome::Stopped));
    world.path_is(a, &["user: in a"]).await;
    world.path_is(b, &["user: in b", "assistant: Reply"]).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A stop that finds no turn open stops nothing, and the stop of the turn
/// before stops no later one: the chat's next turn runs to its end.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_after_the_turn_stops_nothing() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Working"), Step::Wait], vec![say("Again")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();

    let new = world.new_chat(c, "hi");
    world.path_is(c, &["user: hi", "assistant: Working"]).await;
    running.home.stop(c, None);
    world.answered(new).await;
    assert_eq!(outcome(&world, new), Some(Outcome::Stopped));

    // Stopped again once the home has read the turn's end.
    world.read_by(&running).await;
    running.home.stop(c, None);
    let again = world.send(c, "again");
    world.answered(again).await;
    assert_eq!(outcome(&world, again), Some(Outcome::Done));
    let expected = [
        "user: hi",
        "assistant: Working",
        "user: again",
        "assistant: Again",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A stop that names its turn before the home has read the turn's request,
/// as a client's may when its session opens first, stops the turn as its
/// lane begins it: the log keeps the message, and nothing of the reply.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_named_before_its_request_stops_the_turn() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![say("Reply")]]).await;
    let c = chat_id();

    let request = Request::NewChat {
        chat: c,
        text: "hi".to_owned(),
        attachments: Vec::new(),
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    let body = world.asks(None, request);
    let (new, sealed) = world.device.seal(body);
    running.home.stop(c, Some(new));
    world.backend.append(vec![sealed]);
    world.answered(new).await;
    assert_eq!(outcome(&world, new), Some(Outcome::Stopped));
    world.path_is(c, &["user: hi"]).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A named stop that comes twice while its turn runs, as a client's may as
/// its session opens, stops the turn once: the chat's next turn runs to its
/// end.
#[tokio::test(flavor = "multi_thread")]
async fn a_named_stop_sent_twice_stops_its_turn_once() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Working"), Step::Wait], vec![say("Again")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();

    let new = world.new_chat(c, "hi");
    world.path_is(c, &["user: hi", "assistant: Working"]).await;
    running.home.stop(c, Some(new));
    running.home.stop(c, Some(new));
    world.answered(new).await;
    assert_eq!(outcome(&world, new), Some(Outcome::Stopped));

    world.read_by(&running).await;
    let again = world.send(c, "again");
    world.answered(again).await;
    assert_eq!(outcome(&world, again), Some(Outcome::Done));
    let expected = [
        "user: hi",
        "assistant: Working",
        "user: again",
        "assistant: Again",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A named stop that comes again once its turn has ended, as a client's
/// does as each session opens, stops nothing: the chat's next turn, running
/// then, goes on at the next message and ends done.
#[tokio::test(flavor = "multi_thread")]
async fn a_named_stop_again_after_its_turn_stops_nothing() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![say("Working"), Step::Wait],
        vec![say("Busy"), Step::Wait, say("Steered")],
    ];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.path_is(c, &["user: hi", "assistant: Working"]).await;
    running.home.stop(c, Some(new));
    world.answered(new).await;
    assert_eq!(outcome(&world, new), Some(Outcome::Stopped));

    // The same stop comes while the next turn waits.
    let work = send_busy(&mut world, c, "work").await;
    running.home.stop(c, Some(new));
    assert_eq!(noted(&running), []);
    let steer = world.send(c, "and this");
    world.answered(work).await;
    world.answered(steer).await;
    assert_eq!(outcome(&world, work), Some(Outcome::Done));
    let expected = [
        "user: hi",
        "assistant: Working",
        "user: work",
        "assistant: Busy",
        "user: and this",
        "assistant: Steered",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A stop naming a request behind the turn running, as a client's names
/// the chat's newest, stops that turn at once, and the named one as its
/// lane begins it. Its note goes once the named one has ended, so a request
/// after the stop is answered in full.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_through_a_later_request_stops_both_turns() {
    let mut world = World::new(HomeKind::Cloud).await;
    // Either reply may go to the last turn, as a turn stopped as it begins
    // may take a script.
    let scripts = vec![
        vec![say("Busy"), Step::Wait],
        vec![say("Again")],
        vec![say("Again")],
    ];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let work = world.new_chat(c, "work");
    world.path_is(c, &["user: work", "assistant: Busy"]).await;

    // The stop names the chat's next request, which the home hasn't read.
    let send = Request::Send {
        text: "more".to_owned(),
        attachments: Vec::new(),
        tz: None,
        after_stop: None,
        continues: false,
    };
    let body = world.asks(Some(c), send);
    let (more, sealed) = world.device.seal(body);
    running.home.stop(c, Some(more));
    world.answered(work).await;
    assert_eq!(outcome(&world, work), Some(Outcome::Stopped));

    world.backend.append(vec![sealed]);
    world.answered(more).await;
    assert_eq!(outcome(&world, more), Some(Outcome::Stopped));
    let again = world.send(c, "again");
    world.answered(again).await;
    assert_eq!(outcome(&world, again), Some(Outcome::Done));
    world.read_by(&running).await;
    assert_eq!(noted(&running), []);
    let expected = [
        "user: work",
        "assistant: Busy",
        "user: more",
        "user: again",
        "assistant: Again",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A stop naming a request the home hasn't read stops every turn of the
/// chat through it: the one open before it, as its lane begins it, and the
/// named one once the home reads it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_named_before_its_request_stops_the_turn_before() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Reply")], vec![say("Reply")]];
    let (running, _) = world.start(scripts).await;
    let home = running.home.clone();
    let (a, b) = (chat_id(), chat_id());

    // A lane held for chat a keeps the home from beginning its turn until
    // the stop is noted.
    let (held, _stops) = mpsc::unbounded_channel();
    home.lanes.lock().unwrap().insert(Some(a), held);
    let new = world.new_chat(a, "in a");
    world
        .until("a's turn open at the home", |_| {
            home.log.read(|model| model.running(&a)).then_some(())
        })
        .await;
    let send = Request::Send {
        text: "more".to_owned(),
        attachments: Vec::new(),
        tz: None,
        after_stop: None,
        continues: false,
    };
    // Another device's message: a later record of the world's device would
    // show the home had read this one.
    let body = world.asks(Some(a), send);
    let (more, sealed) = Device::new(&world.account).seal(body);
    home.stop(a, Some(more));
    home.lanes.lock().unwrap().remove(&Some(a));

    // Another chat's request has the home look for work again.
    let other = world.new_chat(b, "in b");
    world.answered(new).await;
    world.answered(other).await;
    assert_eq!(outcome(&world, new), Some(Outcome::Stopped));

    world.backend.append(vec![sealed]);
    world.answered(more).await;
    assert_eq!(outcome(&world, more), Some(Outcome::Stopped));
    world.path_is(a, &["user: in a", "user: more"]).await;
    world.path_is(b, &["user: in b", "assistant: Reply"]).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A stop naming a turn that has ended stops nothing and leaves the stops
/// noted for the chat as they are: with the chat's first turn ended and the
/// next stopped, the next's note waits for its end.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_of_an_ended_turn_leaves_the_next_ones_note() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Hi")], vec![say("Busy"), Step::Wait]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let work = send_busy(&mut world, c, "work").await;

    // The stopped turn's end waits, and its note with it.
    world.backend.hold_after(world.backend.appended());
    running.home.stop(c, Some(work));
    world.backend.wait_held().await;
    running.home.stop(c, Some(new));
    assert_eq!(noted(&running), [(c, work)]);

    world.backend.release();
    world.answered(work).await;
    assert_eq!(outcome(&world, work), Some(Outcome::Stopped));
    let expected =
        ["user: hi", "assistant: Hi", "user: work", "assistant: Busy"];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A stop that comes after the turn's last step, before its ack, ends
/// nothing: the turn ends done, the stop's note goes with it, and the
/// chat's next turn runs in full.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_before_the_turns_ack_stops_nothing() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Reply")], vec![say("Again")]];
    let (harness, mut ends) = Ends::new(scripts);
    let running = world.start_with(harness).await;
    world.prompt_saved(&running).await;
    let c = chat_id();

    // The chat, its message and the reply go in; the ack waits.
    world.backend.hold_after(world.backend.appended() + 3);
    let new = world.new_chat(c, "hi");
    ended(&mut ends, 1, "The turn's last step").await;
    world.backend.wait_held().await;
    let home = world.home;
    assert!(world.model().pending(&home).any(|p| p.re == new));
    running.home.stop(c, Some(new));

    world.backend.release();
    world.answered(new).await;
    assert_eq!(outcome(&world, new), Some(Outcome::Done));
    world.read_by(&running).await;
    let again = world.send(c, "again");
    world.answered(again).await;
    assert_eq!(outcome(&world, again), Some(Outcome::Done));
    world.read_by(&running).await;
    assert_eq!(noted(&running), []);
    let expected = [
        "user: hi",
        "assistant: Reply",
        "user: again",
        "assistant: Again",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A stop of a deleted chat stops nothing, and the home notes none: one
/// naming the chat's last request, which the deletion cancelled, or none.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_of_a_deleted_chat_notes_nothing() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Busy"), Step::Wait], vec![say("In b")]];
    let (running, _) = world.start(scripts).await;
    let (a, b) = (chat_id(), chat_id());
    let new = world.new_chat(a, "in a");
    world.path_is(a, &["user: in a", "assistant: Busy"]).await;
    world.device.write(&world.backend, Body::Delete { chat: a });
    world.answered(new).await;
    world.read_by(&running).await;

    running.home.stop(a, Some(new));
    assert_eq!(noted(&running), []);
    running.home.stop(a, None);
    assert_eq!(noted(&running), []);
    let other = world.new_chat(b, "in b");
    world.answered(other).await;
    assert_eq!(outcome(&world, other), Some(Outcome::Done));
    world.path_is(b, &["user: in b", "assistant: In b"]).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A stop naming a request the home hasn't read lasts
/// [`HomeLog::UNREAD_STOP_LASTS`] while the request stays unread, as one that
/// never reaches the log: a turn of the chat that begins inside that time
/// stops, and one that begins after runs in full. The clock is paused to
/// move it on, and runs while the home works.
// One thread, as `pause` needs.
#[tokio::test]
async fn a_stop_of_an_unread_request_lasts_a_while() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Reply")], vec![say("Reply")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let never = RecordRef {
        writer: world.device.writer,
        n: 1_000,
    };
    let half = HomeLog::UNREAD_STOP_LASTS / 2;

    // The first turn begins halfway, plus at most the world's patience.
    tokio::time::pause();
    running.home.stop(c, Some(never));
    tokio::time::advance(half).await;
    running.home.stop(c, Some(never));
    tokio::time::resume();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    assert_eq!(outcome(&world, new), Some(Outcome::Stopped));
    assert_eq!(noted(&running), [(c, never)]);

    // The next begins past the limit, by the real time the first took.
    tokio::time::pause();
    tokio::time::advance(half).await;
    tokio::time::resume();
    let again = world.send(c, "again");
    world.answered(again).await;
    assert_eq!(outcome(&world, again), Some(Outcome::Done));
    world.read_by(&running).await;
    assert_eq!(noted(&running), []);
    world
        .path_is(c, &["user: hi", "user: again", "assistant: Reply"])
        .await;
    world.assert_clean().await;
    running.stop().await;
}

/// A named stop of a turn waiting at its gate ends the turn as stopped at
/// once: the call never runs, and the chat's next turn runs in full.
#[tokio::test(flavor = "multi_thread")]
async fn a_named_stop_ends_a_turn_at_its_gate() {
    let mut world = World::new(HomeKind::Cloud).await;
    let mut scripts = at_a_gate();
    scripts.push(vec![say("Again")]);
    let (running, _) = world.start(scripts).await;
    let (c, _, send, call) = turn_at_a_gate(&mut world).await;

    running.home.stop(c, Some(send));
    world.answered(send).await;
    assert_eq!(outcome(&world, send), Some(Outcome::Stopped));
    assert!(!world.computer.execs().iter().any(removes));
    assert!(below(&world.model(), call).is_empty());

    world.read_by(&running).await;
    let again = world.send(c, "again");
    world.answered(again).await;
    assert_eq!(outcome(&world, again), Some(Outcome::Done));
    world.read_by(&running).await;
    assert_eq!(noted(&running), []);
    world.assert_clean().await;
    running.stop().await;
}

/// A message sent while its device held the user's stop, read with the
/// request the stop named and with no stop from a session, is word of the
/// stop: the named turn stops as it begins, with no step of the model, and
/// the message runs alone after it. Both are in the log before the home
/// starts, which reads the log to its end before it begins a turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_after_a_stop_stops_the_turn_it_names() {
    let mut world = World::new(HomeKind::Cloud).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    let more = world.request(Some(c), after_stop("and this", new));

    // The stopped turn takes the first script, and plays none of it.
    let scripts = vec![vec![say("Never")], vec![say("Reply")]];
    let (running, _) = world.start(scripts).await;
    world.answered(new).await;
    world.answered(more).await;
    assert_eq!(outcome(&world, new), Some(Outcome::Stopped));
    assert_eq!(outcome(&world, more), Some(Outcome::Done));
    let expected = ["user: hi", "user: and this", "assistant: Reply"];
    world.path_is(c, &expected).await;
    assert_eq!(noted(&running), []);
    world.assert_clean().await;
    running.stop().await;
}

/// Word of the user's stop, read while the turn it names runs, stops that
/// turn, and the message joins none: it runs after, in a turn of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_after_a_stop_stops_the_running_turn() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Busy"), Step::Wait], vec![say("Again")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let work = world.new_chat(c, "work");
    world.path_is(c, &["user: work", "assistant: Busy"]).await;

    let more = world.request(Some(c), after_stop("more", work));
    world.answered(work).await;
    world.answered(more).await;
    assert_eq!(outcome(&world, work), Some(Outcome::Stopped));
    assert_eq!(outcome(&world, more), Some(Outcome::Done));
    let expected = [
        "user: work",
        "assistant: Busy",
        "user: more",
        "assistant: Again",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A message that names a stop whose request has ended is a plain one: it
/// steers the chat's turn running, which ends done.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_after_an_ended_stop_is_a_plain_send() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![say("Hi")],
        vec![say("Busy"), Step::Wait, say("Steered")],
    ];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let work = send_busy(&mut world, c, "work").await;

    let steer = world.request(Some(c), after_stop("and this", new));
    world.answered(work).await;
    world.answered(steer).await;
    assert_eq!(outcome(&world, work), Some(Outcome::Done));
    assert_eq!(outcome(&world, steer), Some(Outcome::Done));
    let expected = [
        "user: hi",
        "assistant: Hi",
        "user: work",
        "assistant: Busy",
        "user: and this",
        "assistant: Steered",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A session's stop and word of it in a message stop the turn they name
/// once, whichever the home has first: the message runs after, in full.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_and_its_word_stop_the_turn_once() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![say("Busy"), Step::Wait],
        vec![say("Again")],
        vec![say("Busy"), Step::Wait],
        vec![say("Again")],
    ];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();

    // The session's stop first, and its word while the turn's end waits.
    let work = world.new_chat(c, "work");
    world.path_is(c, &["user: work", "assistant: Busy"]).await;
    world.backend.hold_after(world.backend.appended());
    running.home.stop(c, Some(work));
    world.backend.wait_held().await;
    let more = world.request(Some(c), after_stop("more", work));
    world.backend.release();
    world.answered(more).await;
    assert_eq!(outcome(&world, work), Some(Outcome::Stopped));
    assert_eq!(outcome(&world, more), Some(Outcome::Done));

    // Its word first, and the session's stop while the turn's end waits.
    let next = send_busy(&mut world, c, "next").await;
    world.backend.hold_after(world.backend.appended());
    let last = world.request(Some(c), after_stop("last", next));
    world.backend.wait_held().await;
    running.home.stop(c, Some(next));
    world.backend.release();
    world.answered(last).await;
    assert_eq!(outcome(&world, next), Some(Outcome::Stopped));
    assert_eq!(outcome(&world, last), Some(Outcome::Done));

    let expected = [
        "user: work",
        "assistant: Busy",
        "user: more",
        "assistant: Again",
        "user: next",
        "assistant: Busy",
        "user: last",
        "assistant: Again",
    ];
    world.path_is(c, &expected).await;
    assert_eq!(noted(&running), []);
    world.assert_clean().await;
    running.stop().await;
}

/// A rename, a model change, a stop and another chat's turn, each written
/// while the backend holds back a turn's append, wait on no one: the stop
/// reaches the turn at once, and the rest are answered once the backend
/// lets go.
#[tokio::test(flavor = "multi_thread")]
async fn requests_while_an_append_is_held() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Partly"), say("Never")], vec![say("In b")]];
    let (running, _) = world.start(scripts).await;
    world.prompt_saved(&running).await;
    let (a, b) = (chat_id(), chat_id());

    // Chat a and its message go in; its reply waits.
    world.backend.hold_after(world.backend.appended() + 2);
    let new = world.new_chat(a, "in a");
    world.backend.wait_held().await;
    let rename = world.request(
        Some(a),
        Request::Rename {
            title: "Renamed".to_owned(),
        },
    );
    let set_model = world.request(
        Some(a),
        Request::SetModel {
            model: ModelId::from("kimi-k3"),
        },
    );
    let other = world.new_chat(b, "in b");
    tokio::time::sleep(Duration::from_millis(100)).await;
    running.home.stop(a, None);
    tokio::time::sleep(Duration::from_millis(100)).await;

    world.backend.release();
    for re in [new, rename, set_model, other] {
        world.answered(re).await;
    }
    world.path_is(a, &["user: in a", "assistant: Partly"]).await;
    world.path_is(b, &["user: in b", "assistant: In b"]).await;
    let model = world.model();
    let chat = model.chat(&a).unwrap();
    assert_eq!(chat.title, "Renamed");
    assert_eq!(chat.model, Some(ModelId::from("kimi-k3")));
    let records = test_utils::records(&world.backend, &world.account);
    let stopped = records.iter().any(|record| {
        matches!(
            &record.body,
            Body::Ack { re, outcome: Outcome::Stopped, .. } if *re == new
        )
    });
    assert!(stopped);
    world.assert_clean().await;
    running.stop().await;
}

/// A rename or a model change isn't held up by a running turn, and an edit
/// or a regeneration of another chat's message is refused.
#[tokio::test(flavor = "multi_thread")]
async fn changes_during_a_turn_and_other_chats_messages() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Hi")], vec![say("Working"), Step::Wait]];
    world.device.write(&world.backend, effort_setting("high"));
    let (running, _) = world.start(scripts).await;
    let (a, b) = (chat_id(), chat_id());
    let new = world.new_chat(a, "in a");
    world.answered(new).await;

    // Renamed and changed while b's turn waits.
    world.new_chat(b, "in b");
    world
        .until("b's turn", |model| {
            let last = path(model, &b).last()?.clone();
            (last == "assistant: Working").then_some(())
        })
        .await;
    let rename = world.request(
        Some(b),
        Request::Rename {
            title: "Renamed".to_owned(),
        },
    );
    let set_model = world.request(
        Some(b),
        Request::SetModel {
            model: ModelId::from("kimi-k3"),
        },
    );
    world.answered(rename).await;
    world.answered(set_model).await;
    let model = world.model();
    assert!(model.running(&b));
    let chat = model.chat(&b).unwrap();
    assert_eq!(chat.title, "Renamed");
    assert_eq!(chat.model, Some(ModelId::from("kimi-k3")));
    // Each kept the effort.
    assert_eq!(chat.effort, Some(Effort::from("high")));
    running.home.stop(b, None);

    // Chat a's message, edited or regenerated in chat b.
    let in_a = user_node(&world.model(), &a, "in a").unwrap();
    let edit = world.request(
        Some(b),
        Request::Edit {
            node: in_a,
            text: "no".to_owned(),
            attachments: Vec::new(),
            tz: None,
        },
    );
    let regenerate = world.request(Some(b), Request::Regenerate { node: in_a });
    world.answered(edit).await;
    world.answered(regenerate).await;
    let records = test_utils::records(&world.backend, &world.account);
    let refused = |request| {
        records.iter().any(|record| {
            matches!(
                &record.body,
                Body::Ack { re, outcome: Outcome::Failed { .. }, .. }
                    if *re == request
            )
        })
    };
    assert!(refused(edit) && refused(regenerate));
    world.assert_clean().await;
    running.stop().await;
}

/// A message keeps the time zone its request gives only if the home knows
/// it and it is short enough; otherwise, as without one, it keeps none.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_keeps_a_zone_the_home_knows() {
    let mut world = World::new(HomeKind::Cloud).await;
    let long = format!("Europe/{}", "a".repeat(60));
    let zones = [
        (Some("Europe/Berlin"), Some("Europe/Berlin")),
        (Some(long.as_str()), None),
        (Some("Mars/Olympus_Mons"), None),
        (None, None),
    ];
    let scripts = zones.iter().map(|_| vec![say("Noted")]).collect();
    let (running, _) = world.start(scripts).await;
    let chat = chat_id();

    for (index, (sent, _)) in zones.iter().enumerate() {
        let text = format!("Message {index}");
        let request = match index {
            0 => Request::NewChat {
                chat,
                text,
                attachments: Vec::new(),
                model: None,
                effort: None,
                names_effort: false,
                tz: sent.map(str::to_owned),
                opening: None,
                outside_confirmed: false,
            },
            _ => Request::Send {
                text,
                attachments: Vec::new(),
                tz: sent.map(str::to_owned),
                after_stop: None,
                continues: false,
            },
        };
        let chat = (index > 0).then_some(chat);
        let re = world.request(chat, request);
        world.answered(re).await;
    }
    let kept = world
        .model()
        .path(&chat)
        .into_iter()
        .filter_map(|node| match &node.payload {
            Payload::User { tz, .. } => Some(tz.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    let expected = zones.map(|(_, kept)| kept.map(str::to_owned));
    assert_eq!(kept, expected);

    world.assert_clean().await;
    running.stop().await;
}

/// Sends `text` to `chat`, and waits until its turn runs, saying "Busy".
async fn send_busy(world: &mut World, chat: ChatId, text: &str) -> RecordRef {
    let send = world.send(chat, text);
    let user = format!("user: {text}");
    world
        .until("the turn", |model| {
            let path = path(model, &chat);
            let tail = &path[path.len().saturating_sub(2)..];
            (tail == [user.as_str(), "assistant: Busy"]).then_some(())
        })
        .await;
    send
}

/// The ack of a turn that ended on a response cut off at its token limit
/// says so, whether the turn failed, as one cut while thinking its first
/// response does, or is done. A response cut in a call is asked again, so its
/// turn's ack doesn't say so, nor does that of a turn that wasn't cut.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_turn_is_acked_cut() {
    let mut world = World::new(HomeKind::Cloud).await;
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = world.start_agent(&endpoint).await;
    let unanswered = Outcome::Failed {
        message: HarnessError::Unanswered { cut: true }.to_string(),
    };
    let cut = |reply: Reply| reply.ended_for("length");
    let calls = [("c1", "read", r#"{"path": "a.txt"}"#)];
    let cases = [
        // Cut while thinking, in its text, and while thinking after a call.
        (vec![cut(Reply::reasoned("Hmm", ""))], unanswered, true),
        (vec![cut(Reply::text("Half"))], Outcome::Done, true),
        (
            vec![Reply::calls("", &calls), cut(Reply::reasoned("Hmm", ""))],
            Outcome::Done,
            true,
        ),
        // Cut in a call, and not cut.
        (
            vec![cut(Reply::calls("", &calls)), Reply::text("Done")],
            Outcome::Done,
            false,
        ),
        (vec![Reply::text("Done")], Outcome::Done, false),
    ];
    for (replies, outcome, cut) in cases {
        let script = format!("{replies:?}");
        endpoint.push(replies);
        let new = world.new_chat(chat_id(), "hi");
        world.answered(new).await;
        assert_eq!(acked(&world, new), Some((outcome, cut)), "{script}");
        assert_eq!(endpoint.replies_left(), 0, "{script}");
    }
    world.assert_clean().await;
    running.stop().await;
}

/// A home that stops once a turn's cut reply is stored, but not its ack,
/// acks the turn as cut when it starts again, without asking the model.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_turn_is_acked_cut_after_a_restart() {
    let mut world = World::new(HomeKind::Cloud).await;
    let half = Reply::text("Half").ended_for("length");
    let endpoint = ScriptedEndpoint::start([half]).await;
    let running = world.start_agent(&endpoint).await;
    world.prompt_saved(&running).await;

    // The log holds what follows the chat, the message and the reply.
    world.backend.hold_after(world.backend.appended() + 3);
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.backend.wait_held().await;
    world.path_is(c, &["user: hi", "assistant: Half"]).await;
    running.stop().await;
    world.backend.drop_held();
    assert_eq!(acked(&world, new), None);

    let running = world.start_agent(&endpoint).await;
    world.answered(new).await;
    assert_eq!(acked(&world, new), Some((Outcome::Done, true)));
    assert_eq!(endpoint.requests().len(), 1);
    world.assert_clean().await;
    running.stop().await;
}

/// A scripted harness that counts the runs of a turn that have returned.
struct Ends(ScriptedHarness, watch::Sender<usize>);

impl Ends {
    /// The harness of `scripts`, and its count.
    fn new(scripts: Vec<Vec<Step>>) -> (Arc<Self>, watch::Receiver<usize>) {
        let (ends, count) = watch::channel(0);
        (Arc::new(Self(ScriptedHarness::new(scripts), ends)), count)
    }
}

#[async_trait]
impl Harness for Ends {
    async fn run(
        &self,
        turn: Turn,
        computer: &dyn Computer,
        out: &mut dyn TurnSink,
        ctl: &mut TurnControl,
    ) -> Result<TurnEnd, HarnessError> {
        let end = self.0.run(turn, computer, out, ctl).await;
        self.1.send_modify(|ends| *ends += 1);
        end
    }

    async fn compact(&self, turn: Turn) -> Result<Payload, HarnessError> {
        self.0.compact(turn).await
    }
}

#[async_trait]
impl Agent for Ends {
    fn prompt(&self) -> Prompt {
        self.0.prompt()
    }

    async fn request(
        &self,
        turn: &Turn,
        computer: &dyn Computer,
    ) -> Option<ProviderRequest> {
        self.0.request(turn, computer).await
    }
}

/// Waits until `runs` runs of a turn have returned, by [`Ends`]'s count.
async fn ended(ends: &mut watch::Receiver<usize>, runs: usize, what: &str) {
    let wait = ends.wait_for(|ends| *ends >= runs);
    let waited = tokio::time::timeout(PATIENCE, wait).await;
    assert!(waited.is_ok_and(|ends| ends.is_ok()), "{what}");
}

/// Waits until `chat`'s turn waits at gated call `call`, and returns the
/// call's node.
async fn until_gate(world: &World, chat: ChatId, call: &str) -> NodeId {
    let gated = format!("call {call} (gated)");
    world
        .until("the gate", |model| {
            let last = path(model, &chat).last()?.clone();
            (last == gated).then(|| head(model, &chat)).flatten()
        })
        .await
}

/// The scripts of [`turn_at_a_gate`]: a reply, then a gated `rm a.txt`.
fn at_a_gate() -> Vec<Vec<Step>> {
    vec![vec![say("Hi")], vec![gated("c1", "rm a.txt")]]
}

/// A new chat answered "Hi", then a message whose turn waits at gated call
/// `c1`, with the home's scripts from [`at_a_gate`]. Returns the chat, its
/// reply, the message's request, and the call's node.
async fn turn_at_a_gate(
    world: &mut World,
) -> (ChatId, Option<NodeId>, RecordRef, NodeId) {
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let hi = head(&world.model(), &c);
    let send = world.send(c, "remove a.txt");
    let call = until_gate(world, c, "c1").await;
    (c, hi, send, call)
}

/// Whether `exec` is the gated call of [`at_a_gate`].
fn removes(exec: &Exec) -> bool {
    exec.argv == ["rm", "a.txt"]
}

/// The nodes below `node`, each the first child of the one before,
/// described.
fn below(model: &Model, node: NodeId) -> Vec<String> {
    let mut below = Vec::new();
    let mut at = model.node(&node);
    while let Some(child) = at.and_then(|entry| entry.children.first()) {
        let entry = model.node(child).expect("A child");
        below.push(describe(&entry.node));
        at = Some(entry);
    }
    below
}

/// A message `text` from a device that holds the user's stop of the chat's
/// turns through `named`.
fn after_stop(text: &str, named: RecordRef) -> Request {
    Request::Send {
        text: text.to_owned(),
        attachments: Vec::new(),
        tz: None,
        after_stop: Some(named),
        continues: false,
    }
}

/// The stops `running`'s home has noted, by chat and the request each
/// names.
fn noted(running: &Running) -> Vec<(ChatId, RecordRef)> {
    let asked_stops = running.home.log.asked_stops.lock().unwrap();
    let stops = asked_stops
        .iter()
        .flat_map(|(chat, stops)| stops.keys().map(move |re| (*chat, *re)));
    stops.collect()
}

/// The outcome the home acked request `re` with, if it did.
fn outcome(world: &World, re: RecordRef) -> Option<Outcome> {
    acked(world, re).map(|(outcome, _)| outcome)
}

/// The outcome the home acked request `re` with, and whether the ack says
/// that the turn was cut off, if it did.
fn acked(world: &World, re: RecordRef) -> Option<(Outcome, bool)> {
    let records = test_utils::records(&world.backend, &world.account);
    records.into_iter().find_map(|record| match record.body {
        Body::Ack {
            re: acked,
            outcome,
            cut,
        } if acked == re => Some((outcome, cut)),
        _ => None,
    })
}
