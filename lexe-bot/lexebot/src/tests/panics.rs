//! A panic in a task that serves the whole home stops the home, for its
//! service manager to start a fresh process, as does one caught elsewhere
//! that poisoned a lock on state the whole home shares. Otherwise one in a
//! turn fails the turn alone, and one in a chat's lane outside a turn fails
//! what the lane held.

use std::{
    future,
    sync::atomic::{AtomicBool, Ordering},
};

use async_trait::async_trait;
use futures_util::future::BoxFuture;
use lexe_bot_core::log::Outcome;

use super::*;
use crate::{run::Panicked, test_utils::Lines};

/// A cloud home one of whose tasks panics, here the one that measures its
/// computer's disk, stops, and `run` ends with [`Panicked`].
#[tokio::test(flavor = "multi_thread")]
async fn a_panicked_task_stops_the_home() {
    let (lines, _logging) = Lines::capture();
    let world = World::new(HomeKind::Cloud).await;
    world.computer.panic_on_disk(true);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let start = world.start_config().await;
    let run = Running::run(start, &wiring, future::pending());

    let ran = tokio::time::timeout(PATIENCE, run).await.unwrap();
    let error = ran.unwrap_err();
    assert!(error.is::<Panicked>(), "{error:#}");
    let lines = lines.lines();
    assert!(
        lines.iter().any(|line| line.ends_with("Stopping")),
        "{lines:#?}"
    );
}

/// A turn whose harness panics fails, saying only that it failed, and the
/// chat's next turn runs. The home goes on, as the panic poisoned nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_panicked_turn_fails_and_the_next_runs() {
    helpers::fails_alone(At::Turn).await;
}

/// The same for a chat's lane that panics outside a turn holding no lock,
/// here as it asks the harness for the turn. Its planning holds only the
/// log's read lock, which a panic doesn't poison, so a fault there fails
/// the same way.
#[tokio::test(flavor = "multi_thread")]
async fn a_panicked_lane_fails_its_turn_and_the_next_runs() {
    helpers::fails_alone(At::Lane).await;
}

/// A chat's lane that panics outside a turn, here on a lock the test
/// poisoned as it plans the turn an approval continues, fails what it held,
/// the turn and the approval, and its run goes idle, saying so. The lock
/// guards the turns stopped in any chat, so the home then stops. One
/// started without `run`, as here, serves on: the chat's next message
/// starts a fresh lane.
#[tokio::test(flavor = "multi_thread")]
async fn a_lane_that_panics_ends_what_it_held() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![gated("c1", "rm a.txt")], vec![say("Hello")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let mut watcher = Watcher::new(&running, c);
    let first = world.new_chat(c, "remove a.txt");
    world
        .path_is(c, &["user: remove a.txt", "call c1 (gated)"])
        .await;
    watcher.until_run(RunState::WaitingApproval).await;

    poison(&running.home.log.asked_stops);
    let call = head(&world.model(), &c).unwrap();
    let approve = world.approve(c, call, true);
    let turn = "An error in lexe.bot itself stopped the agent. Try again.";
    let error = watcher.until_run(RunState::Idle).await;
    assert_eq!(error.as_deref(), Some(turn));
    world.answered(first).await;
    world.answered(approve).await;
    stops(&running).await;

    running.home.log.asked_stops.clear_poison();
    let next = world.send(c, "hi");
    world.answered(next).await;
    let request =
        "This request failed on an error in lexe.bot itself. Try again.";
    let failed = |why: &str| Outcome::Failed {
        message: why.to_owned(),
    };
    let acks = [
        (first, failed(turn)),
        (approve, failed(request)),
        (next, Outcome::Done),
    ];
    assert_eq!(helpers::acks(&world), acks);
    running.stop().await;
}

/// A chat's lane that panics on a poisoned lock, here the one on the turns
/// stopped in any chat, stops the home before its log is checked too, as
/// while its computer starts, when failing what the lane held waits for
/// the check.
#[tokio::test(flavor = "multi_thread")]
async fn a_lane_that_panics_before_the_check_stops_the_home() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.computer.set_state(ComputerState::Starting);
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;

    poison(&running.home.log.asked_stops);
    world.new_chat(chat_id(), "hi");
    stops(&running).await;

    running.home.log.asked_stops.clear_poison();
    running.stop().await;
}

/// A panic that poisons the hub's lock, which every client's messages go
/// through, stops the home. Here the test poisons it before a chat's lane
/// takes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_poisoned_hub_stops_the_home() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;

    poison(running.home.hub.state());
    world.new_chat(chat_id(), "hi");
    stops(&running).await;

    running.home.hub.state().clear_poison();
    running.stop().await;
}

mod helpers {
    use super::*;

    /// Runs a chat whose first turn panics `at`: that turn fails, saying
    /// only that it failed, the chat's next turn runs, and the home goes on.
    pub(super) async fn fails_alone(at: At) {
        let mut world = World::new(HomeKind::Cloud).await;
        let harness = Arc::new(PanicsOnce {
            at,
            panicked: AtomicBool::new(false),
            scripted: ScriptedHarness::new(vec![vec![say("Hello")]]),
        });
        let running = world.start_with(harness).await;
        let c = chat_id();

        let first = world.new_chat(c, "hi");
        world.answered(first).await;
        let next = world.send(c, "again");
        world.answered(next).await;
        world
            .path_is(c, &["user: hi", "user: again", "assistant: Hello"])
            .await;

        let why = "An error in lexe.bot itself stopped the agent. Try again.";
        let failed = Outcome::Failed {
            message: why.to_owned(),
        };
        assert_eq!(acks(&world), [(first, failed), (next, Outcome::Done)]);
        assert!(!*running.home.panicked.borrow());
        running.stop().await;
    }

    /// The acks in the log, in order.
    pub(super) fn acks(world: &World) -> Vec<(RecordRef, Outcome)> {
        test_utils::records(&world.backend, &world.account)
            .into_iter()
            .filter_map(|record| match record.body {
                Body::Ack { re, outcome, .. } => Some((re, outcome)),
                _ => None,
            })
            .collect()
    }
}

/// The scripted harness, but its first turn panics where `at` says.
struct PanicsOnce {
    at: At,
    panicked: AtomicBool,
    scripted: ScriptedHarness,
}

/// Where [`PanicsOnce`] panics: in the turn, or in the lane as it asks the
/// harness for the turn, before it has the turn to catch the panic in.
#[derive(Copy, Clone, Eq, PartialEq)]
enum At {
    Turn,
    Lane,
}

#[async_trait]
impl Harness for PanicsOnce {
    // Not `async`, so that it can panic before it returns the turn.
    fn run<'s, 'c, 'o, 'k, 'r>(
        &'s self,
        turn: Turn,
        computer: &'c dyn Computer,
        out: &'o mut dyn TurnSink,
        ctl: &'k mut TurnControl,
    ) -> BoxFuture<'r, Result<TurnEnd, HarnessError>>
    where
        's: 'r,
        'c: 'r,
        'o: 'r,
        'k: 'r,
        Self: 'r,
    {
        let first = !self.panicked.swap(true, Ordering::SeqCst);
        if first && self.at == At::Lane {
            panic!("A lane panicked, as the test asked");
        }
        Box::pin(async move {
            if first {
                panic!("A turn panicked, as the test asked");
            }
            self.scripted.run(turn, computer, out, ctl).await
        })
    }

    async fn compact(&self, turn: Turn) -> Result<Payload, HarnessError> {
        self.scripted.compact(turn).await
    }
}

#[async_trait]
impl Agent for PanicsOnce {
    fn prompt(&self) -> Prompt {
        self.scripted.prompt()
    }

    async fn request(
        &self,
        turn: &Turn,
        computer: &dyn Computer,
    ) -> Option<ProviderRequest> {
        self.scripted.request(turn, computer).await
    }
}
