//! What a home's model calls that no node keeps used: each in a `usage`
//! record of the home's, which names a node of the request it counts in.

use async_trait::async_trait;
use lexe_bot_core::{log::Usage, session::ToHome};
use tokio::sync::watch;

use super::{chat_only::vouch, rollback::status, *};

/// What the test provider's every call but a title's uses.
const FIXED: Usage = Usage {
    input_tokens: 100,
    output_tokens: 1,
    cached_tokens: 0,
};

/// A call off the path, as a summary is, counts at the chat's head: the
/// node its turn stored last.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_off_the_path_counts_at_the_head() {
    let mut world = World::new(HomeKind::Cloud).await;
    let glm = ModelId::from("glm-5.3");
    let script = vec![say("Summed up"), summary(&glm), say("Done")];
    let (running, _) = world.start(vec![script]).await;
    let chat = chat_id();
    let re = world.new_chat(chat, "Go");
    world.answered(re).await;
    world.assert_clean().await;

    let used = used_by_node(&world.model(), &chat);
    assert_eq!(used, [vec![], vec![(glm, FIXED)], vec![]]);
    running.stop().await;
}

/// A call off the path at the start of a regenerate counts at the message
/// regenerated, in its first request. In a fork whose message is the
/// parent chat's node, its record isn't written, and the turn goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_regenerate_counts_at_its_message() {
    let mut world = World::new(HomeKind::Cloud).await;
    let glm = ModelId::from("glm-5.3");
    let scripts = vec![
        vec![say("Hi")],
        vec![summary(&glm), say("Again")],
        vec![summary(&glm), say("Once more")],
    ];
    let (running, _) = world.start(scripts).await;
    let chat = chat_id();
    let re = world.new_chat(chat, "Go");
    world.answered(re).await;
    let go = user_node(&world.model(), &chat, "Go").unwrap();
    let regenerate = Request::Regenerate { node: go };
    let re = world.request(Some(chat), regenerate.clone());
    world.answered(re).await;
    world.path_is(chat, &["user: Go", "assistant: Again"]).await;

    let fork = chat_id();
    let request = Request::Fork {
        chat: fork,
        from_chat: chat,
        head: Some(go),
    };
    let re = world.request(None, request);
    world.answered(re).await;
    let re = world.request(Some(fork), regenerate);
    world.answered(re).await;
    world
        .path_is(fork, &["user: Go", "assistant: Once more"])
        .await;
    world.assert_clean().await;

    let model = world.model();
    let used = model
        .usage(&go)
        .map(|(called, used)| (called.clone(), *used));
    assert_eq!(used.collect::<Vec<_>>(), [(glm, FIXED)]);
    running.stop().await;
}

/// What a prefill used counts in the request of the message it was for: at
/// the node of the message sent next, which steers a turn or opens one.
#[tokio::test(flavor = "multi_thread")]
async fn a_prefill_counts_at_the_next_message() {
    let mut world = World::new(HomeKind::Cloud).await;
    let glm = ModelId::from("glm-5.3");
    let scripts = vec![
        vec![Step::Wait, say("Both")],
        vec![say("Hi")],
        vec![say("Sure")],
    ];
    let (running, _) = world.start(scripts).await;

    // A message that steers the open turn.
    let steered = chat_id();
    world.new_chat(steered, "Go");
    let go = |model: &Model| user_node(model, &steered, "Go");
    world.until("the first message", go).await;
    prefill(&world, &running, steered).await;
    let re = world.send(steered, "And this");
    world.answered(re).await;

    // A message that opens a turn of its own.
    let opened = chat_id();
    let re = world.new_chat(opened, "Hi");
    world.answered(re).await;
    prefill(&world, &running, opened).await;
    let re = world.send(opened, "More");
    world.answered(re).await;
    world.assert_clean().await;

    let model = world.model();
    let steered = used_by_node(&model, &steered);
    assert_eq!(steered, [vec![], vec![(glm.clone(), FIXED)], vec![]]);
    let opened = used_by_node(&model, &opened);
    assert_eq!(opened, [vec![], vec![], vec![(glm, FIXED)], vec![]]);
    running.stop().await;
}

/// A device sends the keystrokes it held while the home slept before its
/// mark, and the mark is what checks a home without a computer. Those
/// keystrokes prefill the chat once the mark checks the home, and only
/// once, however many came.
#[tokio::test(flavor = "multi_thread")]
async fn a_prefill_waits_for_the_check() {
    let mut world = World::without_computer().await;
    let chat = a_slept_chat(&mut world).await;
    let (running, _) = world.start(Vec::new()).await;
    world.read_by(&running).await;
    let (_, client) = status(&running);
    for _ in 0..3 {
        running.home.take(client, ToHome::Typing { chat });
    }
    assert!(!running.home.log.is_checked());
    assert_eq!(running.home.waiting_prefills.lock().unwrap().len(), 1);

    vouch(&running, None);
    prefilled(&running, chat).await;
    let used = running.home.tap.take_prefilled(chat);
    let glm = ModelId::from("glm-5.3");
    assert_eq!(used.into_iter().collect::<Vec<_>>(), [(glm, FIXED)]);
    assert!(running.home.waiting_prefills.lock().unwrap().is_empty());
    running.stop().await;
}

/// A send that wakes a home without its computer is in the log before the
/// device's held keystroke and mark arrive, and the send's turn makes the
/// chat's next request itself. So the keystroke prefills nothing, and the
/// turn runs once the mark checks the home.
#[tokio::test(flavor = "multi_thread")]
async fn a_waking_send_takes_the_prefills_place() {
    let mut world = World::without_computer().await;
    let chat = a_slept_chat(&mut world).await;
    let send = world.send(chat, "again");
    let (running, _) = world.start(vec![vec![say("Again")]]).await;
    world.read_by(&running).await;
    let (_, client) = status(&running);
    running.home.take(client, ToHome::Typing { chat });
    assert!(running.home.waiting_prefills.lock().unwrap().is_empty());

    vouch(&running, None);
    world.answered(send).await;
    let expected = [
        "user: hi",
        "assistant: Hello",
        "user: again",
        "assistant: Again",
    ];
    world.path_is(chat, &expected).await;
    world.assert_clean().await;
    assert!(!running.home.tap.has_prefilled(chat));
    assert!(
        used_by_node(&world.model(), &chat)
            .iter()
            .all(Vec::is_empty)
    );
    running.stop().await;
    assert!(world.backend.usage().is_empty());
}

/// A send that the home reads while a keystroke's prefill waits for the
/// check takes the prefill's place too, as its turn is under way when the
/// check ends.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_while_a_prefill_waits_takes_its_place() {
    let mut world = World::without_computer().await;
    let chat = a_slept_chat(&mut world).await;
    let (running, _) = world.start(vec![vec![Step::Wait]]).await;
    world.read_by(&running).await;
    let (_, client) = status(&running);
    running.home.take(client, ToHome::Typing { chat });
    let send = world.send(chat, "again");
    world.read_by(&running).await;

    // The turn waits until it is stopped, so it is under way when the
    // waiting prefill reads the chat.
    vouch(&running, None);
    let waiting = &running.home.waiting_prefills;
    let chose = |_: &Model| waiting.lock().unwrap().is_empty().then_some(());
    world.until("the prefill to read the chat", chose).await;
    running.home.stop(chat, None);
    world.answered(send).await;
    world.assert_clean().await;
    assert!(!running.home.tap.has_prefilled(chat));
    running.stop().await;
    assert!(world.backend.usage().is_empty());
}

/// A stop ends the turn at once while the log is slow to take what a call
/// off the path used: nothing waits for the record, which lands at the
/// head once the log takes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_waits_for_no_usage_record() {
    let mut world = World::new(HomeKind::Cloud).await;
    let glm = ModelId::from("glm-5.3");
    let script = vec![say("Summed up"), summary(&glm), Step::Wait];
    let (running, _) = world.start(vec![script]).await;
    world.prompt_saved(&running).await;
    let chat = chat_id();

    // The log holds what follows the message and the reply.
    world.backend.hold_after(world.backend.appended() + 3);
    let re = world.new_chat(chat, "Go");
    world.backend.wait_held().await;
    world
        .path_is(chat, &["user: Go", "assistant: Summed up"])
        .await;
    let mut watcher = Watcher::new(&running, chat);
    running.home.stop(chat, None);
    watcher.until_run(RunState::Idle).await;

    world.backend.release();
    world.answered(re).await;
    world.assert_clean().await;
    let used = used_by_node(&world.model(), &chat);
    assert_eq!(used, [vec![], vec![(glm, FIXED)]]);
    running.stop().await;
}

/// With the log out of reach and the writer's line full, a call's use is
/// lost rather than waited for: a stop ends the turn at once, though its
/// run tells of a use as it returns, and once the log is back only what
/// the line held lands.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_line_loses_a_use_and_holds_up_no_stop() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (returned, mut runs) = watch::channel(0);
    let scripts = vec![vec![Step::Wait]];
    let harness = UsedAtEnd(ScriptedHarness::new(scripts), returned);
    let running = world.start_with(Arc::new(harness)).await;
    let chat = chat_id();
    let re = world.new_chat(chat, "Go");
    world.path_is(chat, &["user: Go"]).await;

    // The log holds the writer's next send, and the line behind it fills.
    world.backend.hold_after(world.backend.appended());
    let go = world.model().path(&chat)[0].id;
    let kimi = ModelId::from("kimi-k3");
    let filler = Body::Usage {
        chat,
        node: go,
        model: kimi.clone(),
        usage: FIXED,
    };
    let log = &running.home.log;
    log.hand(vec![filler.clone()]).await.unwrap();
    world.backend.wait_held().await;
    let mut filled = 1_u64;
    while log.try_hand(vec![filler.clone()]) {
        filled += 1;
    }

    running.home.stop(chat, None);
    let returned = tokio::time::timeout(PATIENCE, runs.wait_for(|n| *n == 1));
    assert!(returned.await.is_ok_and(|runs| runs.is_ok()));

    world.backend.release();
    world.answered(re).await;
    world.assert_clean().await;
    let held = Usage {
        input_tokens: FIXED.input_tokens * filled,
        output_tokens: FIXED.output_tokens * filled,
        cached_tokens: 0,
    };
    let used = used_by_node(&world.model(), &chat);
    assert_eq!(used, [vec![(kimi, held)]]);
    running.stop().await;
}

/// A home that is stopping logs no call's use, as it stores no more of the
/// turn, for its next start to go on with.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopping_home_logs_no_use() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (returned, mut runs) = watch::channel(0);
    let scripts = vec![vec![say("Hi"), Step::Wait]];
    let harness = UsedAtEnd(ScriptedHarness::new(scripts), returned);
    let running = world.start_with(Arc::new(harness)).await;
    let chat = chat_id();
    world.new_chat(chat, "Go");
    world.path_is(chat, &["user: Go", "assistant: Hi"]).await;

    // The home starts to stop, as `Running::stop` does first, with its log
    // still open, and the turn's run returns, telling of a call's use.
    running.home.shutdown.send_replace(true);
    let returned = tokio::time::timeout(PATIENCE, runs.wait_for(|n| *n == 1));
    assert!(returned.await.is_ok_and(|runs| runs.is_ok()));

    // A record the home writes after it lands alone.
    let hi = world.model().path(&chat)[1].id;
    let kimi = ModelId::from("kimi-k3");
    let record = Body::Usage {
        chat,
        node: hi,
        model: kimi.clone(),
        usage: FIXED,
    };
    running.home.log.append(vec![record]).await.unwrap();
    let used = used_by_node(&world.model(), &chat);
    assert_eq!(used, [vec![], vec![(kimi, FIXED)]]);
    running.stop().await;
}

/// A step that tells the sink what a summary's call of `model` used.
fn summary(model: &ModelId) -> Step {
    Step::Used {
        model: model.clone(),
        usage: FIXED,
    }
}

/// Runs a new chat's turn on a home without its computer, which its mark
/// checks, and stops the home, as it sleeps. Returns the chat.
async fn a_slept_chat(world: &mut World) -> ChatId {
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    vouch(&running, None);
    let chat = chat_id();
    let re = world.new_chat(chat, "hi");
    world.answered(re).await;
    running.stop().await;
    chat
}

/// Prefills `chat` as a keystroke does, once the home has read the whole
/// log, and waits until the prefill used something.
async fn prefill(world: &World, running: &Running, chat: ChatId) {
    world.read_by(running).await;
    running.home.prefill(chat);
    prefilled(running, chat).await;
}

/// What the `usage` records of each node of `chat`'s path name it for.
fn used_by_node(model: &Model, chat: &ChatId) -> Vec<Vec<(ModelId, Usage)>> {
    let used = |node: &Node| {
        let used = model.usage(&node.id);
        used.map(|(called, used)| (called.clone(), *used)).collect()
    };
    model.path(chat).into_iter().map(used).collect()
}

/// A scripted harness that, as each run of a turn returns, tells the sink
/// what a summary's call used, as one under way at a stop would, and counts
/// the runs.
struct UsedAtEnd(ScriptedHarness, watch::Sender<usize>);

#[async_trait]
impl Harness for UsedAtEnd {
    async fn run(
        &self,
        turn: Turn,
        computer: &dyn Computer,
        out: &mut dyn TurnSink,
        ctl: &mut TurnControl,
    ) -> Result<TurnEnd, HarnessError> {
        let end = self.0.run(turn, computer, out, ctl).await;
        out.used(&ModelId::from("glm-5.3"), FIXED).await;
        self.1.send_modify(|runs| *runs += 1);
        end
    }

    async fn compact(&self, turn: Turn) -> Result<Payload, HarnessError> {
        self.0.compact(turn).await
    }
}

#[async_trait]
impl Agent for UsedAtEnd {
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
