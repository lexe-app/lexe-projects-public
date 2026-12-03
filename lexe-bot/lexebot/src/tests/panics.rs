//! A panic in a task that serves the whole home stops the home, for its
//! service manager to start a fresh process; one in a turn fails the turn
//! alone.

use std::{
    future,
    sync::atomic::{AtomicBool, Ordering},
};

use async_trait::async_trait;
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
/// chat's next turn runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_panicked_turn_fails_and_the_next_runs() {
    let mut world = World::new(HomeKind::Cloud).await;
    let harness = Arc::new(PanicsOnce {
        scripted: ScriptedHarness::new(vec![vec![say("Hello")]]),
        panicked: AtomicBool::new(false),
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

    let acks = test_utils::records(&world.backend, &world.account)
        .into_iter()
        .filter_map(|record| match record.body {
            Body::Ack { re, outcome } => Some((re, outcome)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let why = "This turn failed on an error in lexe.bot itself. Try again.";
    let failed = Outcome::Failed {
        message: why.to_owned(),
    };
    assert_eq!(acks, [(first, failed), (next, Outcome::Done)]);
    running.stop().await;
}

/// The scripted harness, but its first turn panics.
struct PanicsOnce {
    scripted: ScriptedHarness,
    panicked: AtomicBool,
}

#[async_trait]
impl Harness for PanicsOnce {
    async fn run(
        &self,
        turn: Turn,
        computer: &dyn Computer,
        out: &mut dyn TurnSink,
        ctl: &mut TurnControl,
    ) -> Result<TurnEnd, HarnessError> {
        if !self.panicked.swap(true, Ordering::SeqCst) {
            panic!("A turn panicked, as the test asked");
        }
        self.scripted.run(turn, computer, out, ctl).await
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
