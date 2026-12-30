//! A home killed at every step of a turn, and started again.

use std::{collections::BTreeMap, fs, path::Path};

use async_trait::async_trait;
use lexe_bot_agent::tools::Tool;
use lexe_bot_core::{
    api::BotErrorKind,
    ids::WriterId,
    log::{Body, HomeKind, Record},
};
use reqwest::StatusCode;
use tokio::sync::oneshot;

use super::*;
use crate::{
    agent::{Site, Watch, Wiring},
    sandbox::Walls,
    start::MachineFiles,
    tap::{Connect, Tap},
    test_utils::{Lines, TestWiring},
};

/// The turn's scripts: a call and a gated call; then, once it is approved,
/// the model's reply. A reply ends the turn, since the scripted harness
/// can't tell one followed by calls from its last.
fn scripts() -> [Vec<Step>; 2] {
    [
        vec![exec("c1", "ls"), gated("c2", "rm a.txt")],
        vec![say("Done")],
    ]
}

/// What a home killed partway through the turn has left to play, judged
/// from the path it left: the first script from its first step not
/// started, and the whole second.
fn left(model: &Model, chat: &ChatId) -> Vec<Vec<Step>> {
    let path = path(model, chat);
    let has = |node: &str| path.iter().any(|n| n == node);
    let [first, second] = scripts();
    if !has("call c2 (gated)") {
        let started = ["call c1", "call c2 (gated)"]
            .iter()
            .take_while(|node| has(node))
            .count();
        return vec![first[started..].to_vec(), second];
    }
    vec![second]
}

/// The home's records, with node ids numbered in the order they appear and
/// times left out, so that two runs compare.
fn normalized(records: &[Record], home: &HomeId) -> Vec<String> {
    let mut ids = BTreeMap::new();
    let mut number = |id: &NodeId| {
        let next = ids.len();
        *ids.entry(*id).or_insert(next)
    };
    records
        .iter()
        .filter(|record| record.writer == WriterId::from(*home))
        .map(|record| {
            let body = match &record.body {
                Body::Node(node) => {
                    let id = number(&node.id);
                    let parent = node.parent.as_ref().map(&mut number);
                    format!(
                        "node {id} under {parent:?} re {:?}: {}",
                        node.re.map(|re| re.n),
                        describe(node),
                    )
                }
                Body::Head { head, .. } =>
                    format!("head {:?}", head.as_ref().map(&mut number)),
                Body::Ack { re, outcome, .. } =>
                    format!("ack {} {outcome:?}", re.n),
                Body::Chat { title, .. } => format!("chat {title}"),
                Body::Prompt(_) => "prompt".to_owned(),
                body => format!("{body:?}"),
            };
            format!("{}: {body}", record.n)
        })
        .collect()
}

/// What a run of the turn left.
struct Run {
    /// The home's records, normalized.
    log: Vec<String>,
    /// How often each command ran.
    ran: BTreeMap<String, usize>,
    killed: bool,
}

/// Runs the turn to its end, killing the home once it has appended `kill`
/// records, if it gets that far, and starting it again.
async fn run(kill: Option<usize>) -> Run {
    let mut world = World::new(HomeKind::Machine).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    if let Some(kill) = kill {
        world.backend.hold_after(kill);
    }

    // The first home's start may itself be held, so it runs on a task of
    // its own.
    let scripted = Arc::new(ScriptedHarness::new(scripts()));
    let wiring = TestWiring {
        harness: scripted,
        computer: world.computer.clone(),
    };
    let start = world.start_config().await;
    let mut first = tokio::spawn(async move {
        let wiring: &dyn Wiring = &wiring;
        let running = Running::start(start, wiring).await.unwrap();
        std::future::pending::<()>().await;
        drop(running);
    });

    // Drive the turn: approve the gated call once it waits.
    let mut approved = false;
    let mut killed = false;
    let mut second = None;
    loop {
        let model = world.model();
        if !model.pending(&world.home).any(|p| p.re == new) {
            break;
        }
        let waits = path(&model, &c)
            .last()
            .is_some_and(|last| last == "call c2 (gated)");
        if waits && !approved {
            approved = true;
            let call = head(&model, &c).unwrap();
            world.approve(c, call, true);
        }
        let held = tokio::time::timeout(
            Duration::from_millis(10),
            world.backend.wait_held(),
        )
        .await
        .is_ok();
        if held && !killed {
            // Kill it, drop what it was appending, and start another.
            killed = true;
            first.abort();
            let _ = (&mut first).await;
            world.backend.drop_held();
            let model = world.model();
            let (running, _) = world.start(left(&model, &c)).await;
            second = Some(running);
            break;
        }
    }
    if killed {
        loop {
            let model = world.model();
            if !model.pending(&world.home).any(|p| p.re == new) {
                break;
            }
            let waits = path(&model, &c)
                .last()
                .is_some_and(|last| last == "call c2 (gated)");
            if waits && !approved {
                approved = true;
                let call = head(&model, &c).unwrap();
                world.approve(c, call, true);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    world.answered(new).await;
    world.assert_clean().await;
    first.abort();
    if let Some(running) = second {
        running.stop().await;
    }

    let records = test_utils::records(&world.backend, &world.account);
    let mut ran = BTreeMap::new();
    for exec in world.computer.execs() {
        *ran.entry(exec.argv.join(" ")).or_default() += 1;
    }
    Run {
        log: normalized(&records, &world.home),
        ran,
        killed,
    }
}

/// Killed after each of its records, a home ends the turn with the log an
/// uninterrupted run leaves, but for the error result of a call it was
/// killed during, and runs no call twice.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_killed_anywhere_goes_on() {
    let whole = run(None).await;
    let ran =
        BTreeMap::from([("ls".to_owned(), 1), ("rm a.txt".to_owned(), 1)]);
    assert_eq!(whole.ran, ran);
    let len = whole.log.len();

    let mut interruptions = Vec::new();
    for kill in 0..len {
        let run = run(Some(kill)).await;
        let log = &run.log;
        assert!(run.killed, "Never killed after {kill}");
        assert_eq!(run.ran, ran, "Killed after {kill}");
        assert_eq!(log.len(), len, "Killed after {kill}: {log:#?}");
        for (got, want) in log.iter().zip(&whole.log) {
            // A call killed while it ran ends in an error, not its result.
            let interrupted = got.contains("error c")
                && got.ends_with("Interrupted; not run again")
                && want.contains("result c");
            if interrupted {
                interruptions.push(kill);
            } else {
                assert_eq!(got, want, "Killed after {kill}: {log:#?}");
            }
        }
    }
    // Only a kill between a call's start and its result leaves an error:
    // after the ungated call's node, and after the gated one's approval.
    let after = |node: &str| {
        whole
            .log
            .iter()
            .position(|record| record.contains(node))
            .unwrap()
            + 1
    };
    assert_eq!(interruptions, [after("call c1"), after("allowed")]);
}

/// A home starts only with the key the log names for it: the model would
/// drop all it wrote with another.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_starts_only_with_its_named_key() {
    /// Why the home didn't start, if it didn't; else stops it.
    async fn start(world: &World) -> Option<String> {
        let wiring = TestWiring {
            harness: Arc::new(ScriptedHarness::new(Vec::new())),
            computer: world.computer.clone(),
        };
        match Running::start(world.start_config().await, &wiring).await {
            Ok(running) => {
                running.stop().await;
                None
            }
            Err(error) => Some(error.to_string()),
        }
    }

    let world = World::new(HomeKind::Machine).await;

    // Another key in the state directory.
    let path = world.dir.path().join(MachineFiles::HOME_KEY);
    let named = fs::read_to_string(&path).unwrap();
    fs::write(&path, "ab".repeat(32)).unwrap();
    let error = start(&world).await.unwrap();
    assert!(error.contains("another key"), "{error}");

    // A home the log doesn't name.
    let unnamed = HomeId::from_rng(&mut SysRng::new());
    let backend = &world.backend.url;
    world
        .account
        .write_state_dir(world.dir.path(), backend, unnamed);
    let error = start(&world).await.unwrap();
    assert!(error.contains("no home"), "{error}");

    // Its own.
    let home = world.home;
    world
        .account
        .write_state_dir(world.dir.path(), backend, home);
    assert_eq!(fs::read_to_string(&path).unwrap(), named);
    assert_eq!(start(&world).await, None);
}

/// A clean stop isn't the user's: a running turn stays open in the log,
/// unanswered, as if the home were killed, the cloud home's alarm is now,
/// and the next start goes on with the turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_clean_stop_leaves_the_turn_open() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    let scripts = vec![vec![exec("c1", "ls"), Step::Wait]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "list files");
    world
        .path_is(c, &["user: list files", "call c1", "result c1: ran ls"])
        .await;
    running.stop().await;

    let model = world.model();
    assert!(model.pending(&home).any(|pending| pending.re == new));
    let alarm = world.backend.alarm(&home).flatten().unwrap();
    assert!(alarm <= crate::time::now_secs());

    let (running, _) = world.start(vec![vec![say("Two files")]]).await;
    world.answered(new).await;
    let expected = [
        "user: list files",
        "call c1",
        "result c1: ran ls",
        "assistant: Two files",
    ];
    world.path_is(c, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A replacement replays both saved Stop answers before dispatch.
#[tokio::test]
async fn a_saved_stop_is_replayed_before_any_turn_starts() {
    for late_reply in [false, true] {
        let mut world = World::new(HomeKind::Cloud).await;
        let chat = chat_id();
        let scripts = vec![vec![exec("c1", "ls"), Step::Wait, Step::Wait]];
        let (first, _) = world.start(scripts).await;
        world.prompt_saved(&first).await;
        let opener = world.new_chat(chat, "list files");
        let path = ["user: list files", "call c1", "result c1: ran ls"];
        world.path_is(chat, &path).await;
        let joined = world.send(chat, "all files");
        world
            .path_is(chat, &[path[0], path[1], path[2], "user: all files"])
            .await;
        world.read_by(&first).await;

        let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let client = first.home.hub.connect(tx);
        first.home.hub.submitted(client, opener);
        first.home.hub.submitted(client, joined);
        if late_reply {
            world.backend.hold_append_replies();
        } else {
            world.backend.hold_after(world.backend.appended());
        }
        first.home.stop(chat, Some(joined));
        tokio::time::timeout(PATIENCE, world.backend.wait_held())
            .await
            .unwrap();
        first.home.stop(chat, Some(joined));

        let mut choice = None;
        if !late_reply {
            while let Ok((_, message)) = rx.try_recv() {
                assert!(!matches!(message, Outbound::Answered { .. }));
            }
            assert_eq!(
                (world.outcome(opener), world.outcome(joined)),
                (None, None)
            );
            // The competing choice reaches the log before the stopped acks.
            choice = Some(
                world
                    .request(Some(chat), Request::SelectModel { intent: None }),
            );
            world.backend.release();
            for expected in [opener, joined] {
                let answered = async {
                    while let Some((_, message)) = rx.recv().await {
                        if let Outbound::Answered { re, outcome } = message {
                            return (re, outcome);
                        }
                    }
                    panic!("The client disconnected");
                };
                assert_eq!(
                    tokio::time::timeout(PATIENCE, answered).await.unwrap(),
                    (expected, Outcome::Stopped),
                );
                assert!(!first.home.log.read(|model| {
                    model.open_turn(&chat).any(|pending| pending.re == expected)
                }));
            }
        }
        assert_eq!(world.outcome(opener), Some(Outcome::Stopped));
        assert_eq!(world.outcome(joined), Some(Outcome::Stopped));
        first.stop().await;

        // A page ends between the two Stopped acks, with no session.
        let first_ack = test_utils::records(&world.backend, &world.account)
            .iter()
            .position(|record| {
                matches!(
                    &record.body,
                    Body::Ack { re, outcome: Outcome::Stopped, .. } if *re == opener
                )
            })
            .unwrap() as u64 + 1;
        if late_reply {
            world.backend.page_reads(2);
            world.backend.refuse_reads(
                first_ack - 1,
                StatusCode::SERVICE_UNAVAILABLE,
                BotErrorKind::Server,
            );
            let partial = Arc::new(ScriptedHarness::new(vec![]));
            {
                // Drop this start just after it reads the opener's answer.
                let start = world.start_with(partial.clone());
                tokio::pin!(start);
                let refused = world.backend.wait_refused_reads(1);
                tokio::select! {
                    _ = &mut start => panic!("Started with only one Stopped answer read"),
                    ready = tokio::time::timeout(PATIENCE, refused) => ready.unwrap(),
                }
            }
            assert!(partial.turns().is_empty());
            assert_eq!(world.computer.execs().len(), 1);
            world.backend.let_reads_through();
        }
        let reads_before = world.backend.answered_reads().len();
        let start = world.start(vec![vec![say("Next")]]);
        let (second, harness) =
            tokio::time::timeout(PATIENCE, start).await.unwrap();
        if late_reply {
            let reads = world.backend.answered_reads();
            assert!(reads[reads_before..].contains(&(first_ack - 1)));
            world.backend.release();
        }
        assert!(harness.turns().is_empty());
        assert!(second.home.clock.timings().asked_ms.is_none());
        assert_eq!(world.computer.execs().len(), 1);
        if let Some(choice) = choice {
            world.answered(choice).await;
            assert!(matches!(
                world.outcome(choice),
                Some(Outcome::Failed { .. })
            ));
        }
        let next = world.send(chat, "next");
        world.answered(next).await;
        assert_eq!(world.outcome(next), Some(Outcome::Done));
        assert_eq!(harness.turns().len(), 1);
        assert_eq!(world.computer.execs().len(), 1);

        let acks = test_utils::records(&world.backend, &world.account)
            .into_iter()
            .filter_map(|record| match record.body {
                Body::Ack { re, outcome, .. }
                    if [opener, joined].contains(&re) =>
                    Some((re, outcome)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            acks,
            [(opener, Outcome::Stopped), (joined, Outcome::Stopped)]
        );
        world.assert_clean().await;
        second.stop().await;
    }
}

/// Replay honors a logged `after_stop` and runs the new turn.
#[tokio::test]
async fn a_logged_send_after_stop_wins_before_the_homes_answers() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    let (running, _) = world.start(vec![vec![Step::Wait]]).await;
    let opener = world.new_chat(chat, "first");
    world.path_is(chat, &["user: first"]).await;
    world.prompt_saved(&running).await;
    world.backend.hold_after(world.backend.appended());
    running.home.stop(chat, Some(opener));
    tokio::time::timeout(PATIENCE, world.backend.wait_held())
        .await
        .unwrap();

    let next = world.request(
        Some(chat),
        Request::Send {
            text: "next".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: Some(opener),
            continues: false,
        },
    );
    running.stop().await;
    world.backend.drop_held();
    assert_eq!(world.outcome(opener), None);
    let (replacement, _) =
        world.start(vec![vec![Step::Wait], vec![say("Here")]]).await;
    world.answered(next).await;
    assert_eq!(world.outcome(opener), Some(Outcome::Stopped));
    assert_eq!(world.outcome(next), Some(Outcome::Done));
    world
        .path_is(chat, &["user: first", "user: next", "assistant: Here"])
        .await;
    assert!(world.computer.execs().is_empty());
    world.assert_clean().await;
    replacement.stop().await;
}

/// A turn that waits for the user's approval, at its gate, can't go on by
/// itself, so a cloud home that stops leaves no alarm for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_at_a_gate_leaves_no_alarm() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    let (running, _) = world.start(vec![vec![gated("c1", "rm a.txt")]]).await;
    let c = chat_id();
    let new = world.new_chat(c, "remove a.txt");
    world
        .path_is(c, &["user: remove a.txt", "call c1 (gated)"])
        .await;
    running.stop().await;
    assert!(
        world
            .model()
            .pending(&home)
            .any(|pending| pending.re == new)
    );
    assert_eq!(world.backend.alarm(&home), Some(None));
}

/// A stop whose task is stuck in a call that doesn't yield, here the
/// computer's watch, ends anyway, saying so.
#[tokio::test(flavor = "multi_thread")]
async fn a_stuck_task_doesnt_hold_the_stop() {
    let (lines, _logging) = Lines::capture();
    let world = World::new(HomeKind::Cloud).await;
    let (started, has_started) = oneshot::channel();
    let (unstick, stuck) = std::sync::mpsc::channel::<()>();
    let watch: Watch = Box::pin(async move {
        let _ = started.send(());
        let _ = stuck.recv();
    });
    let wiring = StuckWiring {
        wiring: world.wiring(Arc::new(ScriptedHarness::new(Vec::new()))),
        watch: Mutex::new(Some(watch)),
    };
    let start = world.start_config().await;
    let running = Running::start(start, &wiring).await.unwrap();
    has_started.await.unwrap();

    let stopped = tokio::time::timeout(PATIENCE, running.stop()).await;
    let _ = unstick.send(());
    assert!(stopped.is_ok(), "The stop waited for the stuck task");
    let lines = lines.lines();
    let warned = "The home's aborted tasks didn't end in time";
    assert!(
        lines.iter().any(|line| line.ends_with(warned)),
        "{lines:#?}"
    );
}

/// The world's wiring, but its computer's watch is `watch`.
struct StuckWiring {
    wiring: TestWiring,
    watch: Mutex<Option<Watch>>,
}

#[async_trait]
impl Wiring for StuckWiring {
    fn connect(&self, url: &str) -> Connect {
        self.wiring.connect(url)
    }

    async fn walls(
        &self,
        state_dir: &Path,
        proxy: Option<&Path>,
    ) -> anyhow::Result<Walls> {
        self.wiring.walls(state_dir, proxy).await
    }

    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
        site: &Site,
        bots: bool,
    ) -> Arc<dyn Agent> {
        self.wiring.harness(tap, tools, site, bots)
    }

    fn computer(&self, site: &Site) -> (Arc<dyn Computer>, Option<Watch>) {
        let (computer, _) = self.wiring.computer(site);
        (computer, self.watch.lock().unwrap().take())
    }
}
