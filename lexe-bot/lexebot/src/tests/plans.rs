//! The turn a plan runs, worked out before its preparation is written, and
//! the moves of a chat's head that stop its open turn.

use lexe_bot_core::{
    enclave::PrivacyLevel,
    ids::Effort,
    log::{Gate, HomeKind, Memory, Outcome, RoutineRun},
};
use serde_json::Map;

use super::{
    efforts::with_efforts,
    models::settings,
    routines::{daily_far_off, routine},
    *,
};
use crate::{
    home::Home,
    plan::{self, Plan, Rules, TurnPlan},
};

/// For each kind of turn the planner opens, the turn that
/// [`TurnPlan::turn`] works out from the log as read is the one
/// [`Home::turn`](crate::home::Home::turn) reads once the preparation is
/// written. The world's home only plans, and a second home reads.
#[tokio::test(flavor = "multi_thread")]
async fn a_plans_turn_is_the_one_its_preparation_leaves() {
    let mut world = World::new(HomeKind::Machine).await;
    world.backend.set_provider(with_efforts());
    let (reader, _dir) = reader(&mut world).await;
    let [c, d, e, f, g] = std::array::from_fn(|_| chat_id());
    // Each home's new chats start with its memory, the same for both.
    for home in [world.home, reader.home.id()] {
        let memory = Memory {
            home,
            text: "Likes tea".to_owned(),
            rest: Map::new(),
        };
        world.device.write(&world.backend, Body::Memory(memory));
    }
    // The reader enters its memory's line, and the turns below start with
    // the note as it is from then on.
    let reading = reader.home.id();
    world
        .until("the reader's note", |model| {
            let memory = model.memory(&reading)?;
            (!memory.waits()).then_some(())
        })
        .await;

    // A new chat, a message, an edit and a regeneration.
    world.new_chat(c, "hi");
    assert_eq!(check(&world, &reader, c).await, ["chat", "user"]);
    world.end_at(c, assistant("Hello"), Outcome::Done);
    world.send(c, "more");
    assert_eq!(check(&world, &reader, c).await, ["user"]);
    world.end_at(c, assistant("Sure"), Outcome::Done);
    let more = user_node(&world.model(), &c, "more").unwrap();
    world.request(
        Some(c),
        Request::Edit {
            node: more,
            text: "less".to_owned(),
            attachments: Vec::new(),
            tz: None,
        },
    );
    assert_eq!(check(&world, &reader, c).await, ["head", "user"]);
    world.end_at(c, assistant("Fine"), Outcome::Done);
    let hi = user_node(&world.model(), &c, "hi").unwrap();
    world.request(Some(c), Request::Regenerate { node: hi });
    assert_eq!(check(&world, &reader, c).await, ["head"]);

    // A new chat on a model and at an effort of its own.
    world.request(
        None,
        Request::NewChat {
            chat: d,
            text: "hi".to_owned(),
            attachments: Vec::new(),
            model: Some(ModelId::from("kimi-k3")),
            effort: Some(Effort::from("high")),
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        },
    );
    assert_eq!(check(&world, &reader, d).await, ["chat", "user"]);

    // A chat that names no model records one first.
    world.write_as_home(vec![Body::Chat {
        chat: e,
        home: world.home,
        title: "Old".to_owned(),
        model: None,
        effort: Some(Effort::from("max")),
        level: None,
        re: None,
    }]);
    world.send(e, "hi");
    assert_eq!(check(&world, &reader, e).await, ["chat", "user"]);

    // A message at a call without a result, which the harness takes.
    world.new_chat(f, "list files");
    check(&world, &reader, f).await;
    world.end_at(f, call(None), Outcome::Stopped);
    world.send(f, "and more");
    assert!(check(&world, &reader, f).await.is_empty());

    // An approval of the gated call a turn waits at.
    world.new_chat(g, "remove a file");
    check(&world, &reader, g).await;
    let call = world.write_node(g, call(Some(Gate::Approval)));
    world.approve(g, call, true);
    assert!(check(&world, &reader, g).await.is_empty());

    reader.stop().await;
}

/// Only a request that moves the chat's head, written behind its open
/// turn's request, stops the turn: not a message, nor a move of another
/// chat, nor one written before the turn's request. A move behind a turn
/// at its gate has a home that stops come back for it.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_head_move_behind_a_turn_stops_it() {
    let mut world = World::new(HomeKind::Cloud).await;
    let [c, d, e, f, g] = std::array::from_fn(|_| chat_id());
    let chats = [c, d, e, f, g].map(|chat| Body::Chat {
        chat,
        home: world.home,
        title: "Chat".to_owned(),
        model: None,
        effort: None,
        level: None,
        re: None,
    });
    world.write_as_home(chats.into());
    let behind = |world: &World, chat| {
        let model = world.model();
        let opener = model.open_turn(&chat).next().unwrap();
        plan::head_move_behind(&model, opener)
    };

    // A message, and moves of other chats or before the turn.
    world.send(c, "hi");
    world.send(c, "and this");
    world.request(Some(d), Request::SetHead { head: None });
    world.send(d, "hi");
    assert!(!behind(&world, c) && !behind(&world, d));

    // A rewind or a switch, an edit and a regeneration.
    let hi = world.write_node(c, assistant("Hi"));
    world.request(Some(c), Request::SetHead { head: Some(hi) });
    world.send(e, "hi");
    let edit = Request::Edit {
        node: hi,
        text: "edited".to_owned(),
        attachments: Vec::new(),
        tz: None,
    };
    world.request(Some(e), edit);
    world.send(f, "hi");
    world.request(Some(f), Request::Regenerate { node: hi });
    assert!(behind(&world, c) && behind(&world, e) && behind(&world, f));

    // A turn at its gate goes on once a move waits behind it.
    let send = world.send(g, "remove a.txt");
    let message = Payload::User {
        text: "remove a.txt".to_owned(),
        attachments: Vec::new(),
        author: send.writer,
        from: Some(send),
        tz: None,
    };
    world.write_node(g, message);
    world.write_node(g, call(Some(Gate::Approval)));
    assert!(!plan::goes_on(&world.model(), &g));
    world.request(Some(g), Request::SetHead { head: None });
    assert!(plan::goes_on(&world.model(), &g));
}

/// A turn at its gate goes on for a message only if the message joins the
/// turn. Neither a routine's run nor a message after one moves a person's
/// turn on, and no message moves a run's turn on.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_joining_message_moves_a_gate() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    let [persons, runs, switching] = std::array::from_fn(|_| chat_id());
    let chats = [persons, runs, switching].map(|chat| Body::Chat {
        chat,
        home,
        title: "Chat".to_owned(),
        model: None,
        effort: None,
        level: None,
        re: None,
    });
    world.write_as_home(chats.into());
    let plants = routine(home, daily_far_off(), "Water the plants");
    let saved = Body::Routine {
        routine: plants.clone(),
        re: None,
    };
    world.write_as_home(vec![saved]);
    // Writes a run of `plants` in `chat`, as the home does: its request.
    let run = |world: &World, chat, at| {
        let request = Body::Request {
            home,
            chat: Some(chat),
            request: Request::Send {
                text: "Water the plants".to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues: false,
            },
            run: Some(RoutineRun {
                routine: plants.id,
                at,
            }),
            trial: None,
        };
        world.write_as_home(vec![request]);
        let records = test_utils::records(&world.backend, &world.account);
        records.last().unwrap().as_ref()
    };
    // Writes `chat`'s message of request `from`, and a gated call under it.
    let at_gate = |world: &World, chat, from: RecordRef| {
        let message = Payload::User {
            text: "remove a.txt".to_owned(),
            attachments: Vec::new(),
            author: from.writer,
            from: Some(from),
            tz: None,
        };
        world.write_node(chat, message);
        world.write_node(chat, call(Some(Gate::Approval)));
    };

    // Refusing a switch neither opens a gate nor blocks a later steer.
    let from = world.send(switching, "remove a.txt");
    at_gate(&world, switching, from);
    world.request(Some(switching), Request::SelectModel { intent: None });
    assert!(!plan::goes_on(&world.model(), &switching));
    let send = world.send(switching, "and this");
    let model = world.model();
    assert!(plan::goes_on(&model, &switching));
    let opener = model.open_turn(&switching).next().unwrap();
    let steers = plan::steers(
        &model,
        switching,
        opener,
        &Default::default(),
        &mut SysRng::new(),
    );
    assert_eq!(steers.len(), 1);
    assert_eq!(steers[0].0, send);
    assert_eq!(plan::joined(&model, &switching, &Outcome::Done), [from]);

    // A person's turn at its gate, with a run, then a message, behind it.
    let send = world.send(persons, "remove a.txt");
    at_gate(&world, persons, send);
    run(&world, persons, 1);
    world.send(persons, "and this");
    assert!(!plan::goes_on(&world.model(), &persons));

    // A run's turn at its gate, with a message behind it.
    let ran = run(&world, runs, 2);
    at_gate(&world, runs, ran);
    world.send(runs, "and this");
    assert!(!plan::goes_on(&world.model(), &runs));
}

/// A turn at its gate takes an approval only while no move of the chat's
/// head waits behind it. Read with a move, even one written after it, the
/// approval opens no gate: the plan refuses it, and the turn is left to
/// stop with its call not run.
#[tokio::test(flavor = "multi_thread")]
async fn an_approval_read_with_a_move_opens_no_gate() {
    let mut world = World::new(HomeKind::Machine).await;
    let (reader, _dir) = reader(&mut world).await;
    let c = chat_id();
    world.new_chat(c, "remove a file");
    check(&world, &reader, c).await;
    let call = world.write_node(c, call(Some(Gate::Approval)));

    let approve = world.approve(c, call, true);
    let Plan::Turn(turn) = planned(&world, &reader, c).await else {
        panic!("Not a turn");
    };
    assert_eq!(turn.approval.map(|(re, _)| re), Some(approve));

    world.request(Some(c), Request::SetHead { head: None });
    let plan = planned(&world, &reader, c).await;
    assert!(matches!(plan, Plan::Answer(_)), "{plan:?}");
    assert_eq!(plan.requests(), [approve]);

    reader.stop().await;
}

/// A chat with no model runs on the default the plan checked, even if
/// the account chooses another model before the turn runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_plans_turn_runs_on_the_model_it_checked() {
    let mut world = World::new(HomeKind::Machine).await;
    let (reader, _dir) = reader(&mut world).await;
    let c = chat_id();
    world.write_as_home(vec![Body::Chat {
        chat: c,
        home: world.home,
        title: "Old".to_owned(),
        model: None,
        effort: None,
        level: Some(PrivacyLevel::Unchecked),
        re: None,
    }]);
    world.send(c, "hi");
    let Plan::Turn(plan) = planned(&world, &reader, c).await else {
        panic!("Not a turn");
    };
    let glm = ModelId::from("glm-5.3");
    assert_eq!(plan.model, glm);

    world
        .device
        .write(&world.backend, settings(Some("kimi-k3")));
    world.read_by(&reader).await;
    let home = &reader.home;
    let rules = rules(&world, home);
    let turn = home
        .log
        .read(|model| plan.turn(model, &rules, c, &home.prompt));
    assert_eq!(turn.model, glm);

    reader.stop().await;
}

/// A second home of the account, which reads the log, and its state
/// directory.
async fn reader(world: &mut World) -> (Running, TempDir) {
    let home = HomeId::from_rng(&mut SysRng::new());
    let (account, backend) = (&world.account, &world.backend);
    world
        .device
        .add_home(backend, home, HomeKind::Machine, "Reader");
    let dir = tempfile::tempdir().unwrap();
    account.write_state_dir(dir.path(), &backend.url, home);
    world.device.pair(dir.path());
    let start = Start::machine(dir.path(), VaultKind::Files).unwrap();
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let reader = Running::start(start, &wiring).await.unwrap();
    let prompt = &reader.home.prompt;
    world
        .until("the reader's prompt", |model| {
            (model.prompt(&home) == Some(prompt)).then_some(())
        })
        .await;
    (reader, dir)
}

/// The world's home's rules, with the rest as `reader` has them.
fn rules<'a>(world: &World, reader: &'a Home) -> Rules<'a> {
    Rules {
        home: world.home,
        ..Rules::of(reader)
    }
}

/// The next step of `chat`'s lane for the world's home, from the log as
/// `reader` reads it.
async fn planned(world: &World, reader: &Running, chat: ChatId) -> Plan {
    world.read_by(reader).await;
    let home = &reader.home;
    let rules = rules(world, home);
    home.log.read_moves(|model, moves| {
        let moved = moves.get(&chat).copied();
        plan::plan(model, &rules, chat, moved, &mut SysRng::new())
    })
}

/// Plans `chat`'s open turn for the world's home, and checks that the turn
/// worked out from the log as `reader` reads it equals what `reader`'s
/// [`Home::turn`](crate::home::Home::turn) reads once the world's home
/// writes the preparation. Returns what the preparation writes.
async fn check(
    world: &World,
    reader: &Running,
    chat: ChatId,
) -> Vec<&'static str> {
    let plan = planned(world, reader, chat).await;
    let Plan::Turn(plan) = plan else {
        panic!("Not a turn: {plan:?}");
    };
    let home = &reader.home;
    let rules = rules(world, home);
    let TurnPlan {
        opener, prepare, ..
    } = &*plan;
    let worked_out = home
        .log
        .read(|model| plan.turn(model, &rules, chat, &home.prompt));

    world.write_as_home(prepare.clone());
    world.read_by(reader).await;
    let read = home.log.read(|model| home.turn(model, &chat, Some(opener)));
    assert_eq!(worked_out, read);

    prepare
        .iter()
        .map(|body| match body {
            Body::Chat { .. } => "chat",
            Body::Head { .. } => "head",
            Body::Node(_) => "user",
            _ => "other",
        })
        .collect()
}

impl World {
    /// Writes as the home a node of `payload` under `chat`'s head.
    pub(super) fn write_node(&self, chat: ChatId, payload: Payload) -> NodeId {
        let id = NodeId::from_rng(&mut SysRng::new());
        let node = Node {
            id,
            chat,
            parent: head(&self.model(), &chat),
            at: crate::time::now_ms(),
            re: None,
            payload,
            harness: None,
        };
        self.write_as_home(vec![Body::Node(node)]);
        id
    }

    /// Writes as the home a node of `payload` under `chat`'s head, then the
    /// acks that end its open turn with `outcome`.
    fn end_at(&self, chat: ChatId, payload: Payload, outcome: Outcome) {
        self.write_node(chat, payload);
        let joined = plan::joined(&self.model(), &chat, &outcome);
        let acks = joined
            .into_iter()
            .map(|re| Body::Ack {
                re,
                outcome: outcome.clone(),
                cut: false,
            })
            .collect();
        self.write_as_home(acks);
    }
}

fn assistant(text: &str) -> Payload {
    Payload::Assistant {
        text: text.to_owned(),
        reasoning: None,
        model: ModelId::from("glm-5.3"),
        usage: None,
    }
}

/// A call to list files, which waits at `gate`.
pub(super) fn call(gate: Option<Gate>) -> Payload {
    Payload::ToolCall {
        call: "c1".to_owned(),
        name: "exec".to_owned(),
        input: r#"{"argv": ["ls"]}"#.to_owned(),
        gate,
        reason: None,
        preview: None,
    }
}
