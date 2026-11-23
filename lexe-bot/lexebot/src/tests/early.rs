//! A waking cloud home asks its model before its computer answers, and
//! streams the words, but stores nothing, runs no tool and moves no mark
//! until its log is checked against its mark.

use std::collections::BTreeMap;

use lexe_bot_agent::test_utils::endpoint::Reply;
use lexe_bot_core::{
    log::{HomeKind, Schedule},
    mark::MarkKey,
    session::RunState,
};

use super::{
    approvals::{LISTED, lists},
    refusals::refused,
    rollback::{a_cloud_turn, slots, status},
    routines::{chat_starting, routine},
    *,
};
use crate::{log::HomeLog, time};

/// A cloud home after a turn of `chat`, started again with a message to
/// `chat` waiting and its computer starting.
struct Waking {
    running: Running,
    harness: Arc<ScriptedHarness>,
    chat: ChatId,
    send: RecordRef,
    /// The log's length and the mark's slots before the start.
    records: usize,
    marked: [Option<Vec<u8>>; 2],
}

impl Waking {
    /// Runs a turn, and has the home read two records of the device's and
    /// mark them. Then cuts the last `cut` records off the log, sends a
    /// message, and starts the home on `script`, its computer starting.
    async fn start(world: &mut World, cut: usize, script: Vec<Step>) -> Self {
        let chat = a_cloud_turn(world).await;
        let (running, _) = world.start(Vec::new()).await;
        for _ in 0..2 {
            let deleted = chat_id();
            world
                .device
                .write(&world.backend, Body::Delete { chat: deleted });
        }
        world.read_by(&running).await;
        running.stop().await;
        world.backend.truncate(world.backend.log().len() - cut);

        world.computer.set_state(ComputerState::Starting);
        let send = world.send(chat, "again");
        let (records, marked) = (world.backend.log().len(), slots(world));
        let (running, harness) = world.start(vec![script]).await;
        Self {
            running,
            harness,
            chat,
            send,
            records,
            marked,
        }
    }

    /// Checks that the home wrote nothing, to the log or to its mark.
    async fn assert_unmoved(&self, world: &World) {
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(world.backend.log().len(), self.records);
        assert_eq!(slots(world), self.marked);
    }
}

/// Waits until a new watcher of `chat` has seen `words` streamed as an item,
/// and returns the item.
async fn streamed(running: &Running, chat: ChatId, words: &str) -> NodeId {
    let mut watcher = Watcher::new(running, chat);
    let mut seen = BTreeMap::<NodeId, String>::new();
    let wait = async {
        loop {
            let (_, message) = watcher.0.recv().await.expect("Connected");
            if let Outbound::Session(ToClient::Delta { item, text, .. }) =
                message
            {
                let seen = seen.entry(item).or_default();
                seen.push_str(&text);
                if seen == words {
                    return item;
                }
            }
        }
    };
    tokio::time::timeout(PATIENCE, wait)
        .await
        .expect("Timed out waiting for the words")
}

/// Waits until `watcher` is told its chat's run ended.
async fn idle(watcher: &mut Watcher) {
    let wait = async {
        loop {
            let (_, message) = watcher.0.recv().await.expect("Connected");
            if let Outbound::Session(ToClient::Run(run)) = message
                && run.state == RunState::Idle
            {
                return;
            }
        }
    };
    tokio::time::timeout(PATIENCE, wait)
        .await
        .expect("Timed out waiting for the run's end")
}

/// The records past the first `from`, described, with each node named by
/// its order of appearance, as ids differ from run to run.
fn shape(world: &World, from: usize) -> Vec<String> {
    let mut names = BTreeMap::new();
    let mut name = |id: NodeId| {
        let next = names.len();
        *names.entry(id).or_insert(next)
    };
    let records = test_utils::records(&world.backend, &world.account);
    let shape = records[from..].iter().map(|record| match &record.body {
        Body::Node(node) => {
            let parent = node.parent.map(&mut name);
            let (id, node) = (name(node.id), describe(node));
            format!("{node} #{id} after {parent:?}")
        }
        Body::Head { head, .. } => format!("head {:?}", head.map(&mut name)),
        Body::Ack { outcome, .. } => format!("ack {outcome:?}"),
        _ => "other".to_owned(),
    });
    shape.collect()
}

/// Checks that the home's one mark lies past `chat`'s call `call` and
/// before its result, so the home marked the log before it ran the call.
pub(super) fn assert_marked_before(world: &World, chat: &ChatId, call: &str) {
    let model = world.model();
    let seq = |prefix: String| {
        let path = model.path(chat);
        let node = path
            .into_iter()
            .find(|node| describe(node).starts_with(&prefix))
            .unwrap_or_else(|| panic!("No {prefix}"));
        model.node(&node.id).unwrap().seq
    };
    let called = seq(format!("call {call}"));
    let ran = seq(format!("result {call}"));
    let key = MarkKey::derive(&world.account.agent_secret(), &world.home);
    let [Some(signed), None] = slots(world) else {
        panic!("One mark");
    };
    let marked = key.verify(&signed).unwrap().seq;
    assert!(
        called <= marked && marked < ran,
        "{called}, {marked}, {ran}"
    );
}

/// A waking home asks its model for a message's reply before its computer
/// answers, and a watcher sees the words, but nothing is stored or marked.
/// Once checked, it stores the turn as one run after the check would, the
/// reply as the item streamed.
#[tokio::test(flavor = "multi_thread")]
async fn a_waking_home_streams_before_the_check() {
    let mut world = World::new(HomeKind::Cloud).await;
    let waking = Waking::start(&mut world, 0, vec![say("Again")]).await;
    let chat = waking.chat;
    let item = streamed(&waking.running, chat, "Again").await;
    let turns = waking.harness.turns();
    let asked = turns[0].path.iter().map(describe).collect::<Vec<_>>();
    assert_eq!(asked, ["user: hi", "assistant: Hi", "user: again"]);
    waking.assert_unmoved(&world).await;
    let (ToClient::Status { computer, .. }, _) = status(&waking.running) else {
        panic!("No status");
    };
    assert_eq!(computer, ComputerState::Starting);

    world.computer.set_state(ComputerState::Ready);
    world.answered(waking.send).await;
    world.assert_clean().await;
    let model = world.model();
    let user = user_node(&model, &chat, "again").unwrap();
    assert_eq!(turns[0].path.last().map(|node| node.id), Some(user));
    assert_eq!(head(&model, &chat), Some(item));
    assert_eq!(model.node(&item).unwrap().node.parent, Some(user));
    assert_eq!(waking.harness.turns().len(), 1);
    let early = shape(&world, waking.records);
    waking.running.stop().await;

    // The same turn, run once the computer has answered.
    let mut after = World::new(HomeKind::Cloud).await;
    let chat = a_cloud_turn(&mut after).await;
    let send = after.send(chat, "again");
    let records = after.backend.log().len();
    let (running, _) = after.start(vec![vec![say("Again")]]).await;
    after.answered(send).await;
    after.assert_clean().await;
    assert_eq!(shape(&after, records), early);
    running.stop().await;
}

/// A waking home whose log fails the check, shorter than its mark or
/// changed there, halts: it stores nothing of what it streamed, runs no
/// tool, and leaves no watcher with the words.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_check_keeps_nothing_streamed() {
    for (cut, why) in [(2, HomeLog::SHORTER_LOG), (1, HomeLog::CHANGED_LOG)] {
        let mut world = World::new(HomeKind::Cloud).await;
        let script = vec![say("Again"), exec("c1", "ls")];
        let waking = Waking::start(&mut world, cut, script).await;
        let chat = waking.chat;
        streamed(&waking.running, chat, "Again").await;
        let mut watcher = Watcher::new(&waking.running, chat);

        world.computer.set_state(ComputerState::Ready);
        let log = &waking.running.home.log;
        assert_eq!(world.until("the halt", |_| log.halted()).await, why);
        idle(&mut watcher).await;
        assert_eq!(Watcher::new(&waking.running, chat).streamed(), "");
        waking.assert_unmoved(&world).await;
        assert!(world.computer.execs().is_empty());
        waking.running.stop().await;
    }
}

/// A first response that calls the computer's tool before the check runs
/// it only once checked, and after the home marks the call.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_call_runs_once_checked() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.computer.set_state(ComputerState::Starting);
    let endpoint = ScriptedEndpoint::start(lists()).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "List my files");
    let records = world.backend.log().len();
    world
        .until("the first request", |_| {
            (endpoint.requests().len() == 1).then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(world.backend.log().len(), records);
    assert_eq!(slots(&world), [None, None]);
    assert!(world.computer.execs().is_empty());
    assert_eq!(endpoint.requests().len(), 1);

    world.computer.set_state(ComputerState::Ready);
    world.answered(new).await;
    let unasked = ["user: List my files", "assistant: ", "call s1"];
    world
        .path_is(chat, &[&unasked[..], &LISTED[..]].concat())
        .await;
    assert_eq!(world.computer.execs().len(), 1);
    assert_marked_before(&world, &chat, "s1");
    running.stop().await;
}

/// An open turn resumed at a gated call whose approval waits runs and
/// stores nothing before the check, and runs the call once after.
#[tokio::test(flavor = "multi_thread")]
async fn a_resumed_approval_waits_for_the_check() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![gated("c1", "echo hi")]]).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    world.path_is(chat, &["user: hi", "call c1 (gated)"]).await;
    running.stop().await;
    let call = head(&world.model(), &chat).unwrap();
    world.approve(chat, call, true);

    world.computer.set_state(ComputerState::Starting);
    let (records, marked) = (world.backend.log().len(), slots(&world));
    let (running, harness) = world.start(vec![vec![say("Done")]]).await;
    world
        .until("the resumed turn", |_| {
            (!harness.turns().is_empty()).then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(world.computer.execs().is_empty());
    assert_eq!(world.backend.log().len(), records);
    assert_eq!(slots(&world), marked);

    world.computer.set_state(ComputerState::Ready);
    world.answered(new).await;
    let expected = [
        "user: hi",
        "call c1 (gated)",
        "allowed",
        "result c1: ran echo hi",
        "assistant: Done",
    ];
    world.path_is(chat, &expected).await;
    world.assert_clean().await;
    assert_eq!(world.computer.execs().len(), 1);
    running.stop().await;
}

/// A waking home whose log refuses the turn's preparation once checked
/// refuses the message, and stores and shows nothing of what it streamed.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_preparation_keeps_nothing_streamed() {
    let mut world = World::new(HomeKind::Cloud).await;
    let waking = Waking::start(&mut world, 0, vec![say("Again")]).await;
    let chat = waking.chat;
    streamed(&waking.running, chat, "Again").await;
    let mut watcher = Watcher::new(&waking.running, chat);

    world.backend.reject_appends(1);
    world.computer.set_state(ComputerState::Ready);
    world.answered(waking.send).await;
    assert!(refused(&world, waking.send));
    idle(&mut watcher).await;
    assert_eq!(Watcher::new(&waking.running, chat).streamed(), "");
    world.path_is(chat, &["user: hi", "assistant: Hi"]).await;
    assert_eq!(waking.harness.turns().len(), 1);
    waking.running.stop().await;
}

/// The user's stop before the check ends the turn there: once checked, the
/// log has the message and the stop, and nothing of the reply.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_before_the_check_keeps_no_reply() {
    let mut world = World::new(HomeKind::Cloud).await;
    let waking = Waking::start(&mut world, 0, vec![say("Again")]).await;
    let chat = waking.chat;
    streamed(&waking.running, chat, "Again").await;
    let mut watcher = Watcher::new(&waking.running, chat);
    waking.running.home.stop(chat);
    idle(&mut watcher).await;
    assert_eq!(Watcher::new(&waking.running, chat).streamed(), "");
    waking.assert_unmoved(&world).await;

    world.computer.set_state(ComputerState::Ready);
    world.answered(waking.send).await;
    world.assert_clean().await;
    let expected = ["user: hi", "assistant: Hi", "user: again"];
    world.path_is(chat, &expected).await;
    assert_eq!(waking.harness.turns().len(), 1);
    waking.running.stop().await;
}

/// A home stopped before the check stores nothing and leaves its mark, and
/// its next start runs the turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_stopped_before_the_check_stores_nothing() {
    let mut world = World::new(HomeKind::Cloud).await;
    let waking = Waking::start(&mut world, 0, vec![say("Again")]).await;
    let chat = waking.chat;
    streamed(&waking.running, chat, "Again").await;
    let (records, marked) = (waking.records, waking.marked.clone());
    let stopped = tokio::time::timeout(PATIENCE, waking.running.stop()).await;
    stopped.expect("Timed out waiting for the home to stop");
    assert_eq!(world.backend.log().len(), records);
    assert_eq!(slots(&world), marked);

    world.computer.set_state(ComputerState::Ready);
    let (running, _) = world.start(vec![vec![say("Again")]]).await;
    world.answered(waking.send).await;
    let expected = [
        "user: hi",
        "assistant: Hi",
        "user: again",
        "assistant: Again",
    ];
    world.path_is(chat, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// Before the check, a request about no chat, a rename and a due routine
/// wait, and the home writes nothing. Once checked, it answers each.
#[tokio::test(flavor = "multi_thread")]
async fn other_steps_wait_for_the_check() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = a_cloud_turn(&mut world).await;
    let home = world.home;
    let at = time::now_ms();
    let due = routine(home, Schedule::At { at }, "While you slept");
    world.write_as_home(vec![Body::Routine {
        routine: due,
        re: None,
    }]);
    let at = at + 3_600_000;
    let later = routine(home, Schedule::At { at }, "Later");
    let create = world.request(None, Request::Routine(later.clone()));
    let title = "Renamed".to_owned();
    let rename = world.request(Some(chat), Request::Rename { title });

    world.computer.set_state(ComputerState::Starting);
    let (records, marked) = (world.backend.log().len(), slots(&world));
    let (running, harness) = world.start(vec![vec![say("Caught up")]]).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(world.backend.log().len(), records);
    assert_eq!(slots(&world), marked);
    assert!(harness.turns().is_empty());

    world.computer.set_state(ComputerState::Ready);
    world.answered(create).await;
    world.answered(rename).await;
    let ran = world
        .until("the routine's chat", |model| {
            chat_starting(model, "While you slept")
        })
        .await;
    let expected = ["user: While you slept", "assistant: Caught up"];
    world.path_is(ran, &expected).await;
    world.assert_clean().await;
    let model = world.model();
    assert!(model.routine(&later.id).is_some());
    assert_eq!(model.chat(&chat).unwrap().title, "Renamed");
    running.stop().await;
}

/// A first request that the model refuses as too long before the check is
/// compacted only once checked: no second request goes before.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_request_too_long_compacts_once_checked() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.computer.set_state(ComputerState::Starting);
    let replies = [
        Reply::too_long(),
        Reply::text("We said hi"),
        Reply::text("Fine"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    let records = world.backend.log().len();
    world
        .until("the first request", |_| {
            (endpoint.requests().len() == 1).then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(endpoint.requests().len(), 1);
    assert_eq!(world.backend.log().len(), records);

    world.computer.set_state(ComputerState::Ready);
    world.answered(new).await;
    assert_eq!(endpoint.requests().len(), 3);
    let path = path(&world.model(), &chat);
    assert_eq!(path.last().map(String::as_str), Some("assistant: Fine"));
    running.stop().await;
}
