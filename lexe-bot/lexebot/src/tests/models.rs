//! A chat keeps the model it last used, whatever the defaults do, and the
//! level its first turn went at, or, from before levels, its next turn. A
//! computer keeps the level that a chat's home signed, whatever a husk
//! names.

use std::collections::BTreeMap;

use lexe_bot_agent::test_utils::endpoint::Reply;
use lexe_bot_core::{
    api::Provider,
    enclave::PrivacyLevel,
    ids::{Effort, ModelId, WriterId},
    log::{Body, HomeKind, Mode, Record, Request, Settings, erase},
};
use serde_json::Map;

use super::{
    chat_only::vouch,
    paired::{forge, refused},
    *,
};

const DEEPSEEK: &str = "deepseek-v4";
const GLM: &str = "glm-5.3";
const KIMI: &str = "kimi-k3";
pub(super) const UNAVAILABLE: &str = "That model isn't available";
const LOCKED: &str = "Choose a model that runs in an enclave.";

/// The account's settings, with `model` its choice for new chats.
pub(super) fn settings(model: Option<&str>) -> Body {
    Body::Settings(Settings {
        model: model.map(ModelId::from),
        model_fixed: false,
        effort: None,
        effort_fixed: false,
        mode: Mode::Ask.into(),
        send: Default::default(),
        unattended: false,
        wallet_budget: None,
        memory: true,
        rest: Map::new(),
    })
}

/// A provider of `models`, defaulting to `default`.
pub(super) fn provider(default: &str, models: &[&str]) -> Provider {
    Provider {
        key: "fake-provider-key".to_owned(),
        models: models.iter().copied().map(ModelId::from).collect(),
        default_model: ModelId::from(default),
        sees_images: Vec::new(),
        levels: BTreeMap::new(),
        efforts: BTreeMap::new(),
    }
}

impl World {
    /// The `chat` records the home wrote of `chat`, in order.
    pub(super) fn chat_records(&self, chat: ChatId) -> Vec<Record> {
        let home = WriterId::from(self.home);
        test_utils::records(&self.backend, &self.account)
            .into_iter()
            .filter(|record| record.writer == home)
            .filter(|record| {
                matches!(record.body, Body::Chat { chat: c, .. } if c == chat)
            })
            .collect()
    }

    /// The model `chat` records.
    fn chat_model(&self, chat: ChatId) -> Option<ModelId> {
        self.model().chat(&chat).unwrap().model.clone()
    }

    /// The level each of `chat`'s records names, in order.
    pub(super) fn chat_levels(
        &self,
        chat: ChatId,
    ) -> Vec<Option<PrivacyLevel>> {
        let records = self.chat_records(chat).into_iter();
        let level = |record: Record| match record.body {
            Body::Chat { level, .. } => level,
            _ => unreachable!(),
        };
        records.map(level).collect()
    }
}

/// A chat titled "Old" on `model`, written by its home at `level`.
pub(super) fn old_chat(
    world: &World,
    chat: ChatId,
    model: &str,
    level: Option<PrivacyLevel>,
) -> Body {
    Body::Chat {
        chat,
        home: world.home,
        title: "Old".to_owned(),
        model: Some(ModelId::from(model)),
        effort: None,
        level,
        re: None,
    }
}

/// Writes `chat` as a chat of another cloud home of the account.
pub(super) fn write_their_chat(world: &mut World, chat: ChatId) {
    let other = HomeId::from_rng(&mut SysRng::new());
    let cloud = HomeKind::Cloud;
    world.device.add_home(&world.backend, other, cloud, "Cloud");
    let (account, backend) = (&world.account, &world.backend);
    let mut as_other = Device::as_home_after(account, other, cloud, backend);
    let their_chat = Body::Chat {
        chat,
        home: other,
        title: "Theirs".to_owned(),
        model: None,
        effort: None,
        level: None,
        re: None,
    };
    as_other.write(&world.backend, their_chat);
}

/// Writes a chat from before levels on `model`, with one exchange.
pub(super) fn before_levels(world: &World, chat: ChatId, model: &str) {
    world.write_as_home(vec![old_chat(world, chat, model, None)]);
    let asked = Payload::User {
        text: "hello".to_owned(),
        attachments: Vec::new(),
        author: WriterId::from(world.home),
        from: None,
        tz: None,
    };
    world.write_node(chat, asked);
    let answer = Payload::Assistant {
        text: "Hi".to_owned(),
        reasoning: None,
        model: ModelId::from(model),
        usage: None,
    };
    world.write_node(chat, answer);
}

/// A provider of GLM, the default, and KIMI, which the server lists at
/// `levels`.
fn with_levels(levels: &[(&str, PrivacyLevel)]) -> Provider {
    let levels = levels
        .iter()
        .map(|(model, level)| (ModelId::from(*model), *level));
    Provider {
        levels: levels.collect(),
        ..provider(GLM, &[GLM, KIMI])
    }
}

/// The model of the harness's last turn.
pub(super) fn last_model(harness: &ScriptedHarness) -> ModelId {
    harness.turns().last().unwrap().model.clone()
}

/// A new chat that names no model records the account's choice of the
/// moment, and keeps it once the account chooses another, which new chats
/// then start on.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_keeps_the_model_it_started_on() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("One")], vec![say("Two")], vec![say("Three")]];
    let (running, harness) = world.start(scripts).await;
    let (a, b) = (chat_id(), chat_id());

    // No choice yet: the provider's default, in the record that makes it.
    let new = world.new_chat(a, "first");
    world.answered(new).await;
    assert_eq!(world.chat_model(a), Some(ModelId::from(GLM)));
    assert_eq!(world.chat_records(a).len(), 1);
    assert_eq!(last_model(&harness), ModelId::from(GLM));

    // The account chooses another: the chat stays.
    world.device.write(&world.backend, settings(Some(KIMI)));
    let send = world.send(a, "again");
    world.answered(send).await;
    assert_eq!(last_model(&harness), ModelId::from(GLM));
    assert_eq!(world.chat_model(a), Some(ModelId::from(GLM)));

    // A new chat starts on the new choice.
    let new = world.new_chat(b, "second");
    world.answered(new).await;
    assert_eq!(world.chat_model(b), Some(ModelId::from(KIMI)));
    assert_eq!(last_model(&harness), ModelId::from(KIMI));

    world.assert_clean().await;
    running.stop().await;
}

/// A chat made without a turn, as a bot's is, that names no model records
/// the one its next turn runs on and that turn's level, before the turn's
/// first node, and only once.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_without_a_model_records_one_once() {
    let mut world = World::new(HomeKind::Cloud).await;
    let a = chat_id();
    let mut as_home = Device::as_home(&world.account, world.home, world.kind);
    as_home.write(
        &world.backend,
        Body::Chat {
            chat: a,
            home: world.home,
            title: "Old".to_owned(),
            model: None,
            effort: Some(Effort::from("high")),
            level: None,
            re: None,
        },
    );
    world.device.write(&world.backend, settings(Some(KIMI)));
    let scripts = vec![vec![say("One")], vec![say("Two")]];
    let (running, harness) = world.start(scripts).await;

    let send = world.send(a, "hello");
    world.answered(send).await;
    let send = world.send(a, "again");
    world.answered(send).await;
    world
        .path_is(
            a,
            &[
                "user: hello",
                "assistant: One",
                "user: again",
                "assistant: Two",
            ],
        )
        .await;

    // The account's choice, recorded once, title and effort kept, answering
    // nothing, ahead of the turn's first node.
    let records = world.chat_records(a);
    assert_eq!(records.len(), 2);
    let Body::Chat {
        title,
        model,
        effort,
        re,
        ..
    } = &records[1].body
    else {
        unreachable!()
    };
    assert_eq!(title, "Old");
    assert_eq!(*model, Some(ModelId::from(KIMI)));
    assert_eq!(*effort, Some(Effort::from("high")));
    assert_eq!(*re, None);
    let hello = user_node(&world.model(), &a, "hello").unwrap();
    let hello = test_utils::records(&world.backend, &world.account)
        .into_iter()
        .find(|record| match &record.body {
            Body::Node(node) => node.id == hello,
            _ => false,
        })
        .unwrap();
    assert!(records[1].n < hello.n);
    let tee = Some(PrivacyLevel::Tee);
    assert_eq!(world.chat_levels(a), [None, tee]);
    let kimi = ModelId::from(KIMI);
    assert!(harness.turns().iter().all(|turn| turn.model == kimi));

    world.assert_clean().await;
    running.stop().await;
}

/// `set_model` changes its chat's model, and no other chat's.
#[tokio::test(flavor = "multi_thread")]
async fn set_model_changes_its_chat_alone() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = (0..4).map(|_| vec![say("Hi")]).collect();
    let (running, harness) = world.start(scripts).await;
    let (a, b) = (chat_id(), chat_id());
    let new = world.new_chat(a, "a");
    world.answered(new).await;
    let new = world.new_chat(b, "b");
    world.answered(new).await;

    let set_model = world.request(
        Some(a),
        Request::SetModel {
            model: ModelId::from(KIMI),
        },
    );
    world.answered(set_model).await;
    assert_eq!(world.chat_model(a), Some(ModelId::from(KIMI)));
    assert_eq!(world.chat_model(b), Some(ModelId::from(GLM)));

    let send = world.send(a, "in a");
    world.answered(send).await;
    assert_eq!(last_model(&harness), ModelId::from(KIMI));
    let send = world.send(b, "in b");
    world.answered(send).await;
    assert_eq!(last_model(&harness), ModelId::from(GLM));

    world.assert_clean().await;
    running.stop().await;
}

/// A fork goes on with the model of the chat it forks from.
#[tokio::test(flavor = "multi_thread")]
async fn a_fork_keeps_its_sources_model() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Hi")], vec![say("Forked")]];
    let (running, harness) = world.start(scripts).await;
    let (c, f) = (chat_id(), chat_id());
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let set_model = world.request(
        Some(c),
        Request::SetModel {
            model: ModelId::from(KIMI),
        },
    );
    world.answered(set_model).await;

    let head = head(&world.model(), &c);
    let fork = world.request(
        None,
        Request::Fork {
            chat: f,
            from_chat: c,
            head,
        },
    );
    world.answered(fork).await;
    assert_eq!(world.chat_model(f), Some(ModelId::from(KIMI)));
    let send = world.send(f, "go on");
    world.answered(send).await;
    assert_eq!(last_model(&harness), ModelId::from(KIMI));
    assert_eq!(world.chat_records(f).len(), 1);

    world.assert_clean().await;
    running.stop().await;
}

/// The provider's default changing between two turns moves no chat.
#[tokio::test(flavor = "multi_thread")]
async fn the_providers_default_moves_no_chat() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (a, b) = (chat_id(), chat_id());
    let (running, _) = world.start(vec![vec![say("One")]]).await;
    let new = world.new_chat(a, "first");
    world.answered(new).await;
    assert_eq!(world.chat_model(a), Some(ModelId::from(GLM)));
    running.stop().await;

    // A new default: the chat stays, and a new chat takes it.
    world.backend.set_provider(provider(KIMI, &[GLM, KIMI]));
    let scripts = vec![vec![say("Two")], vec![say("Other")]];
    let (running, harness) = world.start(scripts).await;
    let send = world.send(a, "again");
    world.answered(send).await;
    assert_eq!(last_model(&harness), ModelId::from(GLM));
    let new = world.new_chat(b, "second");
    world.answered(new).await;
    assert_eq!(world.chat_model(b), Some(ModelId::from(KIMI)));
    assert_eq!(world.chat_records(a).len(), 1);

    world.assert_clean().await;
    running.stop().await;
}

/// A chat whose model disappears waits for it or an explicit change,
/// even if the account names another available model.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_whose_model_is_gone() {
    let mut world = World::new(HomeKind::Cloud).await;
    let a = chat_id();
    let (running, _) = world.start(vec![vec![say("One")]]).await;
    let new = world.new_chat(a, "first");
    world.answered(new).await;
    let set_model = world.request(
        Some(a),
        Request::SetModel {
            model: ModelId::from(KIMI),
        },
    );
    world.answered(set_model).await;
    running.stop().await;

    world.backend.set_provider(provider(GLM, &[GLM, DEEPSEEK]));
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = world.start_tapped(&endpoint).await;
    for setting in [Some(DEEPSEEK), Some(KIMI), None] {
        world.device.write(&world.backend, settings(setting));
        let send = world.send(a, "again");
        world.answered(send).await;
        assert_eq!(world.outcome(send), refused(UNAVAILABLE));
        assert_eq!(world.chat_model(a), Some(ModelId::from(KIMI)));
    }
    running.stop().await;
    assert!(endpoint.requests().is_empty());
    assert!(endpoint.asides().is_empty());

    // Back in the list, its model runs it again.
    let every = provider(GLM, &[GLM, KIMI, DEEPSEEK]);
    world.backend.set_provider(every);
    let (running, harness) = world.start(vec![vec![say("Back")]]).await;
    let send = world.send(a, "once more");
    world.answered(send).await;
    assert_eq!(last_model(&harness), ModelId::from(KIMI));
    assert_eq!(world.chat_records(a).len(), 2);

    world.assert_clean().await;
    running.stop().await;
}

/// A new chat records the level of where its first turn goes, and each
/// record after copies it: TEE through the cloud home's checker, unchecked
/// from a machine home that calls its provider directly.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_records_where_its_first_turn_goes() {
    use PrivacyLevel::{Tee, Unchecked};
    for (kind, level) in
        [(HomeKind::Cloud, Tee), (HomeKind::Machine, Unchecked)]
    {
        let mut world = World::new(kind).await;
        let (running, _) = world.start(vec![vec![say("Hi")]]).await;
        let a = chat_id();
        let new = world.new_chat(a, "first");
        world.answered(new).await;
        let set_model = world.request(
            Some(a),
            Request::SetModel {
                model: ModelId::from(KIMI),
            },
        );
        world.answered(set_model).await;
        assert_eq!(world.chat_levels(a), [Some(level); 2], "{kind:?}");
        assert_eq!(world.model().chat(&a).unwrap().level, Some(level));

        world.assert_clean().await;
        running.stop().await;
    }
}

/// Neither a stale choice nor an unserved default can route a new chat.
/// A Free list admits only its one model, even with levels for both.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_never_substitutes_a_model() {
    use PrivacyLevel::{Tee, Zdr};
    let mut world = World::without_computer().await;
    let mut free = with_levels(&[(GLM, Tee), (KIMI, Tee)]);
    free.models.truncate(1);
    world.backend.set_provider(free);
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = world.start_tapped(&endpoint).await;
    vouch(&running, None);
    for (setting, chosen) in [(Some(GLM), Some(KIMI)), (Some(KIMI), None)] {
        world.device.write(&world.backend, settings(setting));
        let chat = chat_id();
        let new = world.request(
            None,
            Request::NewChat {
                chat,
                text: "first".to_owned(),
                attachments: Vec::new(),
                model: chosen.map(ModelId::from),
                effort: None,
                names_effort: false,
                tz: None,
                opening: None,
                outside_confirmed: false,
            },
        );
        world.answered(new).await;
        assert_eq!(world.outcome(new), refused(UNAVAILABLE));
        assert!(world.model().chat(&chat).is_none());
    }
    world.assert_clean().await;
    running.stop().await;

    assert!(endpoint.asides().is_empty());
    world.device.write(&world.backend, settings(None));
    for (provider, why) in [
        (provider(DEEPSEEK, &[GLM]), UNAVAILABLE),
        (with_levels(&[(GLM, Zdr), (KIMI, Tee)]), LOCKED),
        (with_levels(&[(KIMI, Tee)]), LOCKED),
        (with_levels(&[(GLM, PrivacyLevel::Unchecked)]), LOCKED),
    ] {
        world.backend.set_provider(provider);
        let running = world.start_tapped(&endpoint).await;
        vouch(&running, None);
        let new = world.new_chat(chat_id(), "first");
        world.answered(new).await;
        assert_eq!(world.outcome(new), refused(why));
        world.assert_clean().await;
        running.stop().await;
        assert!(endpoint.asides().is_empty());
    }
    assert!(endpoint.requests().is_empty());
}

/// A summary uses the same tap as a turn, even when asked for directly.
#[tokio::test(flavor = "multi_thread")]
async fn a_summary_cannot_use_a_blocked_model() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    before_levels(&world, chat, GLM);
    world
        .backend
        .set_provider(with_levels(&[(GLM, PrivacyLevel::Zdr)]));
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = world.start_tapped(&endpoint).await;
    world.read_by(&running).await;
    let home = &running.home;
    let turn = home.log.read(|model| home.turn(model, &chat, None));
    let result = home.harness.compact(turn).await;
    assert!(matches!(result, Err(HarnessError::Provider(_))));
    running.stop().await;
    assert!(endpoint.requests().is_empty());
    assert!(endpoint.asides().is_empty());
}

/// A chat that stopped at a gate must still qualify on restart. The
/// approval can't send its history or run the call on another model.
#[tokio::test(flavor = "multi_thread")]
async fn a_resume_rechecks_the_model_before_approval() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![gated("c1", "rm a.txt")]]).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "remove it");
    world
        .path_is(chat, &["user: remove it", "call c1 (gated)"])
        .await;
    world.read_by(&running).await;
    running.stop().await;

    let call = head(&world.model(), &chat).unwrap();
    let approve = world.approve(chat, call, true);
    world.backend.set_provider(with_levels(&[
        (GLM, PrivacyLevel::Zdr),
        (KIMI, PrivacyLevel::Tee),
    ]));
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = world.start_tapped(&endpoint).await;
    world.assert_clean().await;
    assert_eq!(world.outcome(new), refused(LOCKED));
    assert_eq!(
        world.outcome(approve),
        refused("Nothing waits for this approval")
    );
    assert_eq!(head(&world.model(), &chat), Some(call));
    running.stop().await;
    assert!(endpoint.requests().is_empty());
    assert!(endpoint.asides().is_empty());
}

/// A fork takes the least private of its source's level and its own turn's.
#[tokio::test(flavor = "multi_thread")]
async fn a_fork_takes_the_least_private_level() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (c, f) = (chat_id(), chat_id());
    let unchecked = Some(PrivacyLevel::Unchecked);
    world.write_as_home(vec![old_chat(&world, c, GLM, unchecked)]);
    let (running, _) = world.start(Vec::new()).await;

    let fork = world.request(
        None,
        Request::Fork {
            chat: f,
            from_chat: c,
            head: None,
        },
    );
    world.answered(fork).await;
    assert_eq!(world.chat_levels(f), [Some(PrivacyLevel::Unchecked)]);

    world.assert_clean().await;
    running.stop().await;
}

/// A blocked model doesn't expose a fork, even of a pre-level chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_fork_records_no_new_exposure() {
    let mut world = World::new(HomeKind::Cloud).await;
    let zdr = PrivacyLevel::Zdr;
    world.backend.set_provider(with_levels(&[(GLM, zdr)]));
    let [old, made, f, g] = std::array::from_fn(|_| chat_id());
    before_levels(&world, old, GLM);
    world.write_as_home(vec![old_chat(&world, made, GLM, None)]);
    let (running, _) = world.start(Vec::new()).await;

    for (from_chat, chat) in [(old, f), (made, g)] {
        let head = head(&world.model(), &from_chat);
        let fork = Request::Fork {
            chat,
            from_chat,
            head,
        };
        let fork = world.request(None, fork);
        world.answered(fork).await;
        assert_eq!(world.chat_levels(chat), [None]);
    }

    world.assert_clean().await;
    running.stop().await;
}

/// A TEE chat on a home that now calls its provider unchecked runs no turn,
/// moves to no model, and gets no cache prefill as the person types: each
/// is refused before anything is sent. A chat of another home gets no
/// prefill either, while an unchecked chat of the home does.
#[tokio::test(flavor = "multi_thread")]
async fn a_tee_chat_goes_nowhere_unchecked() {
    let mut world = World::new(HomeKind::Machine).await;
    let [a, b, theirs] = std::array::from_fn(|_| chat_id());
    let tee = Some(PrivacyLevel::Tee);
    let unchecked = Some(PrivacyLevel::Unchecked);
    let chats = vec![
        old_chat(&world, a, GLM, tee),
        old_chat(&world, b, GLM, unchecked),
    ];
    world.write_as_home(chats);
    write_their_chat(&mut world, theirs);
    let (running, harness) = world.start(vec![vec![say("Hi")]]).await;

    let send = world.send(a, "hello");
    world.answered(send).await;
    let refused = |why: &str| {
        Some(Outcome::Failed {
            message: why.to_owned(),
        })
    };
    let unchecked = "This chat stays in the enclaves, and this computer's \
                     model is no longer checked. Start a new chat to go on.";
    assert_eq!(world.outcome(send), refused(unchecked));
    let set_model = world.request(
        Some(a),
        Request::SetModel {
            model: ModelId::from(KIMI),
        },
    );
    world.answered(set_model).await;
    assert_eq!(world.outcome(set_model), refused(unchecked));
    assert!(harness.turns().is_empty());
    assert_eq!(world.chat_model(a), Some(ModelId::from(GLM)));

    // A copy cannot weaken the guard on the same history.
    let copy = chat_id();
    let fork = world.request(
        None,
        Request::Fork {
            chat: copy,
            from_chat: a,
            head: None,
        },
    );
    world.answered(fork).await;
    assert_eq!(world.chat_levels(copy), [tee]);
    let send = world.send(copy, "again");
    world.answered(send).await;
    assert_eq!(world.outcome(send), refused(unchecked));
    assert!(harness.turns().is_empty());

    // Typing in each chat: only the unchecked chat's prefill goes out.
    let home = &running.home;
    for chat in [a, theirs, b] {
        home.prefill(chat);
    }
    world
        .until("the unchecked chat's prefill", |_| {
            home.tap.has_prefilled(b).then_some(())
        })
        .await;
    assert!(!home.tap.has_prefilled(a));
    assert!(!home.tap.has_prefilled(theirs));

    world.assert_clean().await;
    running.stop().await;
}

/// A prefill that waits for the check reads its chat once the check ends,
/// and checks its model even if its history has already left a TEE.
#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_prefill_meets_the_guards() {
    use PrivacyLevel::{Tee, Zdr};
    let mut world = World::without_computer().await;
    world
        .backend
        .set_provider(with_levels(&[(GLM, Zdr), (KIMI, Tee)]));
    let [tee, exposed, stale, ours, theirs] =
        std::array::from_fn(|_| chat_id());
    let chats = vec![
        old_chat(&world, tee, GLM, Some(Tee)),
        old_chat(&world, exposed, GLM, Some(Zdr)),
        old_chat(&world, stale, DEEPSEEK, Some(Tee)),
        old_chat(&world, ours, KIMI, Some(Zdr)),
    ];
    world.write_as_home(chats);
    write_their_chat(&mut world, theirs);
    let endpoint =
        ScriptedEndpoint::start([Reply::text("Hi").with_usage(1, 1)]).await;
    let running = world.start_tapped(&endpoint).await;
    world.read_by(&running).await;

    // Typing in each chat before the check: each prefill waits.
    let home = &running.home;
    for chat in [tee, exposed, stale, theirs, ours] {
        home.prefill(chat);
    }
    assert!(!home.log.is_checked());
    assert_eq!(home.waiting_prefills.lock().unwrap().len(), 5);

    // Once each prefill has read its chat, only KIMI's went out.
    vouch(&running, None);
    prefilled(&running, ours).await;
    let waiting = &home.waiting_prefills;
    let read = |_: &Model| waiting.lock().unwrap().is_empty().then_some(());
    world.until("the prefills to read their chats", read).await;
    assert!(!home.tap.has_prefilled(tee));
    assert!(!home.tap.has_prefilled(exposed));
    assert!(!home.tap.has_prefilled(stale));
    assert!(!home.tap.has_prefilled(theirs));

    world.assert_clean().await;
    running.stop().await;
    let requests = endpoint.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["model"], KIMI);
}

/// A TEE chat whose model left the enclaves or the list needs an
/// explicit move to a served TEE model.
#[tokio::test(flavor = "multi_thread")]
async fn a_tee_chat_moves_off_a_model_out_of_the_enclaves() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_provider(with_levels(&[
        (GLM, PrivacyLevel::Zdr),
        (KIMI, PrivacyLevel::Tee),
    ]));
    let (a, b) = (chat_id(), chat_id());
    let tee = Some(PrivacyLevel::Tee);
    let chats = vec![
        old_chat(&world, a, GLM, tee),
        old_chat(&world, b, DEEPSEEK, tee),
    ];
    world.write_as_home(chats);
    let (running, harness) = world.start(vec![vec![say("Hi")]]).await;

    for (chat, why) in [(a, LOCKED), (b, UNAVAILABLE)] {
        let send = world.send(chat, "hello");
        world.answered(send).await;
        assert_eq!(world.outcome(send), refused(why));
    }
    assert!(harness.turns().is_empty());

    let set_model = world.request(
        Some(a),
        Request::SetModel {
            model: ModelId::from(KIMI),
        },
    );
    world.answered(set_model).await;
    let send = world.send(a, "again");
    world.answered(send).await;
    assert_eq!(world.outcome(send), Some(Outcome::Done));
    assert_eq!(last_model(&harness), ModelId::from(KIMI));

    world.assert_clean().await;
    running.stop().await;
}

/// Neither missing history nor prior exposure allows a non-TEE model.
/// An explicit return to TEE leaves the recorded exposure intact.
#[tokio::test(flavor = "multi_thread")]
async fn a_chats_level_is_history_and_never_permission() {
    use PrivacyLevel::{Tee, Zdr};
    let mut world = World::new(HomeKind::Cloud).await;
    world
        .backend
        .set_provider(with_levels(&[(GLM, Tee), (KIMI, Zdr)]));
    let [old, exposed, gone] = std::array::from_fn(|_| chat_id());
    before_levels(&world, old, GLM);
    before_levels(&world, gone, DEEPSEEK);
    world.write_as_home(vec![old_chat(&world, exposed, KIMI, Some(Zdr))]);
    let (running, harness) =
        world.start(vec![vec![say("Hi")], vec![say("Back")]]).await;
    for chat in [old, exposed] {
        let set = world.request(
            Some(chat),
            Request::SetModel {
                model: ModelId::from(KIMI),
            },
        );
        world.answered(set).await;
        assert_eq!(world.outcome(set), refused(LOCKED));
    }
    for (chat, why) in [(exposed, LOCKED), (gone, UNAVAILABLE)] {
        let send = world.send(chat, "again");
        world.answered(send).await;
        assert_eq!(world.outcome(send), refused(why));
    }
    assert!(harness.turns().is_empty());
    assert_eq!(world.chat_levels(gone), [None]);
    assert_eq!(world.chat_model(gone), Some(ModelId::from(DEEPSEEK)));

    let set = world.request(
        Some(exposed),
        Request::SetModel {
            model: ModelId::from(GLM),
        },
    );
    world.answered(set).await;
    for chat in [old, exposed] {
        let send = world.send(chat, "again");
        world.answered(send).await;
        assert_eq!(world.outcome(send), Some(Outcome::Done));
        assert_eq!(last_model(&harness), ModelId::from(GLM));
    }
    assert_eq!(world.chat_levels(old), [None, Some(Tee)]);
    assert_eq!(world.chat_levels(exposed), [Some(Zdr); 2]);
    world.assert_clean().await;
    running.stop().await;
}

/// What a computer refuses a TEE chat's turn with.
const NO_LONGER_CHECKED: &str = "This chat stays in the enclaves, and this \
                                 computer's model is no longer checked. \
                                 Start a new chat to go on.";

/// A husk naming a less private level, which an unpaired device can append
/// under the home's writer id, lowers the model's level of a computer's
/// TEE chat, but not the level the computer guards: its next turn is
/// refused, and its rename copies TEE.
#[tokio::test(flavor = "multi_thread")]
async fn a_husk_lowers_no_computers_chat() {
    use PrivacyLevel::{Tee, Unchecked};
    let mut world = World::new(HomeKind::Machine).await;
    let a = chat_id();
    world.write_as_home(vec![old_chat(&world, a, GLM, Some(Tee))]);
    let (running, harness) = world.start(vec![vec![say("Hi")]]).await;
    world.prompt_saved(&running).await;
    husks(&world, world.home, a, &[Unchecked]);
    world.read_by(&running).await;
    assert_eq!(world.model().chat(&a).unwrap().level, Some(Unchecked));

    let send = world.send(a, "hello");
    world.answered(send).await;
    assert_eq!(world.outcome(send), refused(NO_LONGER_CHECKED));
    assert!(harness.turns().is_empty());
    let title = "Renamed".to_owned();
    let rename = world.request(Some(a), Request::Rename { title });
    world.answered(rename).await;
    // Its own record, the husk as the record it stands for, and the rename.
    let levels = [Some(Tee), Some(Unchecked), Some(Tee)];
    assert_eq!(world.chat_levels(a), levels);

    world.assert_clean().await;
    running.stop().await;
}

/// A husk can change a cloud chat's historical level but cannot unlock it.
#[tokio::test(flavor = "multi_thread")]
async fn a_husk_cannot_unlock_a_cloud_chat() {
    use PrivacyLevel::{Tee, Zdr};
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_provider(with_levels(&[(GLM, Zdr)]));
    let a = chat_id();
    world.write_as_home(vec![old_chat(&world, a, GLM, Some(Tee))]);
    let (running, harness) = world.start(Vec::new()).await;
    world.prompt_saved(&running).await;
    husks(&world, world.home, a, &[Zdr]);
    let send = world.send(a, "again");
    world.answered(send).await;
    assert_eq!(world.model().chat(&a).unwrap().level, Some(Zdr));
    assert_eq!(world.outcome(send), refused(LOCKED));
    assert!(harness.turns().is_empty());

    world.assert_clean().await;
    running.stop().await;
}

/// A computer guards the level its own records name after a restart too,
/// as its replica holds them, and the husk as a husk.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_keeps_a_computers_chat_level() {
    use PrivacyLevel::{Tee, Unchecked};
    let mut world = World::new(HomeKind::Machine).await;
    let a = chat_id();
    world.write_as_home(vec![old_chat(&world, a, GLM, Some(Tee))]);
    let (running, _) = world.start(Vec::new()).await;
    world.prompt_saved(&running).await;
    husks(&world, world.home, a, &[Unchecked]);
    world.read_by(&running).await;
    running.stop().await;
    let read = world.backend.log().len() as u64;

    let reads = world.backend.answered_reads().len();
    let (running, harness) = world.start(vec![vec![say("Hi")]]).await;
    let send = world.send(a, "hello");
    world.answered(send).await;
    // It read on from its replica's last record.
    assert_eq!(world.backend.answered_reads()[reads], read - 1);
    assert_eq!(world.outcome(send), refused(NO_LONGER_CHECKED));
    assert!(harness.turns().is_empty());

    world.assert_clean().await;
    running.stop().await;
}

/// A chat that a computer wrote no `chat` record of, as one of husks alone,
/// takes the most private level that any of its records names.
#[tokio::test(flavor = "multi_thread")]
async fn a_computers_chat_of_husks_takes_their_most_private_level() {
    use PrivacyLevel::{Tee, Unchecked};
    let mut world = World::new(HomeKind::Machine).await;
    let (running, harness) = world.start(vec![vec![say("Hi")]]).await;
    world.prompt_saved(&running).await;
    let a = chat_id();
    husks(&world, world.home, a, &[Tee, Unchecked]);
    world.read_by(&running).await;
    assert_eq!(world.model().chat(&a).unwrap().level, Some(Unchecked));

    let send = world.send(a, "hello");
    world.answered(send).await;
    assert_eq!(world.outcome(send), refused(NO_LONGER_CHECKED));
    assert!(harness.turns().is_empty());

    world.assert_clean().await;
    running.stop().await;
}

/// Appends husks of `chat` records of `home`'s `chat` on GLM, one naming
/// each of `levels`, under `home`'s writer id, as anyone signed in can,
/// each standing where it says. `home` must be idle, so that no record of
/// its own takes their counts.
pub(super) fn husks(
    world: &World,
    home: HomeId,
    chat: ChatId,
    levels: &[PrivacyLevel],
) {
    let own = WriterId::from(home);
    let records = test_utils::records(&world.backend, &world.account);
    let base = records.into_iter().next().unwrap();
    let n = world.model().next_n(&own);
    let seq = world.backend.log().len() as u64 + 1;
    let husks = (0..).zip(levels).map(|(i, level)| {
        let was = Body::Chat {
            chat,
            home,
            title: String::new(),
            model: Some(ModelId::from(GLM)),
            effort: None,
            level: Some(*level),
            re: None,
        };
        let husk = Record {
            writer: own,
            n: n + i,
            body: Body::Purged {
                v: erase::HUSK_VERSION,
                seq: seq + i,
                hash: [0; 32],
                was: Box::new(was),
            },
            device: None,
            ..base.clone()
        };
        forge(world, &husk)
    });
    world.backend.append(husks.collect());
}
