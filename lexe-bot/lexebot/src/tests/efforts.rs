//! A chat's effort: its record keeps the one asked for, and its turns run at
//! it on a model that takes it.

use std::collections::BTreeMap;

use lexe_bot_agent::test_utils::endpoint::Reply;
use lexe_bot_core::{
    api::Provider,
    ids::{Effort, ModelId},
    log::{Body, HomeKind, Outcome, Record, Request, Settings},
};

use super::{
    models::{UNAVAILABLE, last_model, provider, settings},
    paired::refused,
    routines::{chat_starting, daily_far_off, ended, routine},
    *,
};

const DEEPSEEK: &str = "deepseek-v4";
const GLM: &str = "glm-5.3";
const KIMI: &str = "kimi-k3";
/// Why an effort that a chat's model doesn't take is refused.
const NOT_TAKEN: &str = "This model doesn't take that effort.";

/// A provider of three models: GLM, the default, takes `high` and `max`,
/// KIMI `low` and `high`, and DeepSeek no effort.
pub(super) fn with_efforts() -> Provider {
    let efforts = [(GLM, ["high", "max"]), (KIMI, ["low", "high"])];
    let efforts = efforts.map(|(model, efforts)| {
        (ModelId::from(model), efforts.map(Effort::from).to_vec())
    });
    Provider {
        efforts: BTreeMap::from(efforts),
        ..provider(GLM, &[GLM, KIMI, DEEPSEEK])
    }
}

/// The account's settings, with `effort` its choice for new chats.
pub(super) fn effort_setting(effort: &str) -> Body {
    let Body::Settings(settings) = settings(None) else {
        unreachable!()
    };
    Body::Settings(Settings {
        effort: Some(Effort::from(effort)),
        ..settings
    })
}

impl World {
    /// A cloud home's world, whose provider is [`with_efforts`]'s.
    async fn of_efforts() -> Self {
        let world = Self::new(HomeKind::Cloud).await;
        world.backend.set_provider(with_efforts());
        world
    }

    /// Makes `effort` the choice for new chats in the settings the account
    /// has, and keeps the rest of them.
    pub(super) fn choose_effort(&mut self, effort: &str) {
        let settings = self.model().settings().unwrap().clone();
        let settings = Settings {
            effort: Some(Effort::from(effort)),
            ..settings
        };
        self.device.write(&self.backend, Body::Settings(settings));
    }

    /// Creates `chat` on `model` at `effort`, and waits for its first turn
    /// to end.
    async fn chat_at(
        &mut self,
        chat: ChatId,
        model: Option<&str>,
        effort: Option<&str>,
    ) {
        self.first_turn(chat, model, effort, false).await;
    }

    /// Creates `chat` with a request that names `effort` outright, `None`
    /// for the model's default, and waits for its first turn to end.
    async fn chat_named(&mut self, chat: ChatId, effort: Option<&str>) {
        self.first_turn(chat, None, effort, true).await;
    }

    /// Creates `chat` on `model` at `effort`, which its request names
    /// outright if `names_effort`, and waits for its first turn to end.
    async fn first_turn(
        &mut self,
        chat: ChatId,
        model: Option<&str>,
        effort: Option<&str>,
        names_effort: bool,
    ) {
        let request = Request::NewChat {
            chat,
            text: "hi".to_owned(),
            attachments: Vec::new(),
            model: model.map(ModelId::from),
            effort: effort.map(Effort::from),
            names_effort,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        let new = self.request(None, request);
        self.answered(new).await;
    }

    /// Asks for `effort` in `chat`, and returns how that ended.
    async fn set_effort(
        &mut self,
        chat: ChatId,
        effort: Option<&str>,
    ) -> Outcome {
        let effort = effort.map(Effort::from);
        let set = self.request(Some(chat), Request::SetEffort { effort });
        self.answered(set).await;
        self.outcome(set).unwrap()
    }

    /// Moves `chat` to `model`, and waits for the answer.
    async fn set_model(&mut self, chat: ChatId, model: &str) {
        let model = ModelId::from(model);
        let set = self.request(Some(chat), Request::SetModel { model });
        self.answered(set).await;
    }

    /// Sends a message to `chat`, and waits for its turn to end.
    async fn turn_in(&mut self, chat: ChatId) {
        let send = self.send(chat, "again");
        self.answered(send).await;
    }

    /// The effort each of `chat`'s records names, in order.
    fn chat_efforts(&self, chat: ChatId) -> Vec<Option<Effort>> {
        let effort = |record: Record| match record.body {
            Body::Chat { effort, .. } => effort,
            _ => unreachable!(),
        };
        self.chat_records(chat).into_iter().map(effort).collect()
    }
}

fn some(effort: &str) -> Option<Effort> {
    Some(Effort::from(effort))
}

/// The effort of the harness's last turn.
fn last_effort(harness: &ScriptedHarness) -> Option<Effort> {
    harness.turns().last().unwrap().effort.clone()
}

/// `count` turns that each answer a message.
fn answers(count: usize) -> Vec<Vec<Step>> {
    (0..count).map(|_| vec![say("Hi")]).collect()
}

/// A new chat records the effort its request names, or else the account's
/// setting of the moment, or else none, and runs at it. It keeps it once the
/// account chooses another.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_keeps_the_effort_it_started_on() {
    let mut world = World::of_efforts().await;
    let (running, harness) = world.start(answers(5)).await;
    let [none, named, set] = std::array::from_fn(|_| chat_id());

    world.chat_at(none, None, None).await;
    assert_eq!(last_effort(&harness), None);
    world.device.write(&world.backend, effort_setting("high"));
    world.chat_at(named, None, Some("max")).await;
    assert_eq!(last_effort(&harness), some("max"));
    world.chat_at(set, None, None).await;
    assert_eq!(last_effort(&harness), some("high"));

    world.device.write(&world.backend, effort_setting("max"));
    world.turn_in(set).await;
    assert_eq!(last_effort(&harness), some("high"));
    world.turn_in(none).await;
    assert_eq!(last_effort(&harness), None);
    assert_eq!(world.chat_efforts(none), [None]);
    assert_eq!(world.chat_efforts(named), [some("max")]);
    assert_eq!(world.chat_efforts(set), [some("high")]);

    world.assert_clean().await;
    running.stop().await;
}

/// A new chat whose request names its effort outright records that one and
/// runs at it, whatever the account's setting: none is the model's default.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_that_names_its_effort_skips_the_setting() {
    let mut world = World::of_efforts().await;
    world.device.write(&world.backend, effort_setting("high"));
    let (running, harness) = world.start(answers(2)).await;

    for effort in [None, Some("max")] {
        let chat = chat_id();
        world.chat_named(chat, effort).await;
        let effort = effort.map(Effort::from);
        assert_eq!(last_effort(&harness), effort);
        assert_eq!(world.chat_efforts(chat), [effort]);
    }

    world.assert_clean().await;
    running.stop().await;
}

/// `set_effort` changes its chat's effort, to one and back to none, and no
/// other chat's, nor anything else of its own. An ack answers it, and not
/// the chat's record.
#[tokio::test(flavor = "multi_thread")]
async fn set_effort_changes_its_chat_alone() {
    let mut world = World::of_efforts().await;
    let (running, harness) = world.start(answers(5)).await;
    let (a, b) = (chat_id(), chat_id());
    for chat in [a, b] {
        world.chat_at(chat, None, None).await;
    }

    assert_eq!(world.set_effort(a, Some("high")).await, Outcome::Done);
    world.turn_in(a).await;
    assert_eq!(last_effort(&harness), some("high"));
    world.turn_in(b).await;
    assert_eq!(last_effort(&harness), None);
    assert_eq!(world.set_effort(a, None).await, Outcome::Done);
    world.turn_in(a).await;
    assert_eq!(last_effort(&harness), None);

    assert_eq!(world.chat_efforts(a), [None, some("high"), None]);
    assert_eq!(world.chat_efforts(b), [None]);
    let bodies = world.chat_records(a).into_iter().map(|record| record.body);
    let [first, set, unset] =
        <[Body; 3]>::try_from(bodies.collect::<Vec<_>>()).unwrap();
    assert_eq!(first, unset);
    let mut with_effort = first;
    if let Body::Chat { effort, re, .. } = &mut with_effort {
        assert_eq!(*re, None);
        *effort = some("high");
    }
    assert_eq!(set, with_effort);

    world.assert_clean().await;
    running.stop().await;
}

/// A `set_effort` is answered while a turn runs, which keeps the effort it
/// began at. The chat's next turn, and its prefill, have the new one.
#[tokio::test(flavor = "multi_thread")]
async fn a_running_turn_keeps_its_effort() {
    let mut world = World::of_efforts().await;
    let scripts = vec![vec![say("Working"), Step::Wait], vec![say("Hi")]];
    let (running, harness) = world.start(scripts).await;
    let a = chat_id();
    let new = world.new_chat(a, "go");
    world.path_is(a, &["user: go", "assistant: Working"]).await;

    assert_eq!(world.set_effort(a, Some("max")).await, Outcome::Done);
    assert!(world.model().running(&a));
    assert_eq!(harness.turns().len(), 1);
    assert_eq!(last_effort(&harness), None);
    running.home.stop(a, None);
    world.answered(new).await;

    world.read_by(&running).await;
    let home = &running.home;
    let next = home.log.read(|model| home.turn(model, &a, None));
    assert_eq!(next.effort, some("max"));
    world.turn_in(a).await;
    assert_eq!(harness.turns().len(), 2);
    assert_eq!(last_effort(&harness), some("max"));

    world.assert_clean().await;
    running.stop().await;
}

/// A turn that goes on after an approval takes the model and the effort its
/// chat has by then, though it began on others.
#[tokio::test(flavor = "multi_thread")]
async fn an_approved_turn_takes_its_chats_model_and_effort() {
    let mut world = World::of_efforts().await;
    world.device.write(&world.backend, effort_setting("max"));
    let scripts = vec![vec![gated("c1", "rm a.txt")], vec![say("Removed")]];
    let (running, harness) = world.start(scripts).await;
    let a = chat_id();
    let new = world.new_chat(a, "remove it");
    let waiting = ["user: remove it", "call c1 (gated)"];
    world.path_is(a, &waiting).await;
    assert_eq!(last_model(&harness), ModelId::from(GLM));
    assert_eq!(last_effort(&harness), some("max"));

    world.set_model(a, KIMI).await;
    assert_eq!(world.set_effort(a, Some("low")).await, Outcome::Done);
    assert_eq!(harness.turns().len(), 1);
    let call = head(&world.model(), &a).unwrap();
    world.approve(a, call, true);
    world.answered(new).await;
    assert_eq!(harness.turns().len(), 2);
    assert_eq!(last_model(&harness), ModelId::from(KIMI));
    assert_eq!(last_effort(&harness), some("low"));

    world.assert_clean().await;
    running.stop().await;
}

/// An effort is refused, and the chat's record left as it was, where the
/// chat's model doesn't take that effort, or is gone, which the refusal then
/// says, as a send's does. None is taken on any.
#[tokio::test(flavor = "multi_thread")]
async fn an_effort_the_model_lacks_is_refused() {
    let mut world = World::of_efforts().await;
    let [glm, deepseek, gone] = std::array::from_fn(|_| chat_id());
    world.write_as_home(vec![models::old_chat(&world, gone, "gone", None)]);
    let (running, _) = world.start(answers(2)).await;
    world.chat_at(glm, None, Some("max")).await;
    world.chat_at(deepseek, Some(DEEPSEEK), None).await;

    for (chat, effort, why) in [
        (glm, "low", NOT_TAKEN),
        (deepseek, "high", NOT_TAKEN),
        (gone, "low", UNAVAILABLE),
    ] {
        let outcome = world.set_effort(chat, Some(effort)).await;
        assert_eq!(Some(outcome), refused(why), "{effort}");
    }
    let send = world.send(gone, "again");
    world.answered(send).await;
    assert_eq!(world.outcome(send), refused(UNAVAILABLE));
    assert_eq!(world.chat_efforts(glm), [some("max")]);
    assert_eq!(world.chat_efforts(deepseek), [None]);
    assert_eq!(world.chat_efforts(gone), [None]);

    assert_eq!(world.set_effort(deepseek, None).await, Outcome::Done);
    assert_eq!(world.set_effort(gone, None).await, Outcome::Done);

    world.assert_clean().await;
    running.stop().await;
}

/// A chat moved to a model that lacks its effort runs at the model's
/// default, its record still naming the effort, and runs at it again once
/// moved back.
#[tokio::test(flavor = "multi_thread")]
async fn a_moved_chat_gets_its_effort_back() {
    let mut world = World::of_efforts().await;
    let (running, harness) = world.start(answers(3)).await;
    let a = chat_id();
    world.chat_at(a, None, Some("max")).await;
    assert_eq!(last_effort(&harness), some("max"));

    for (model, effort) in [(KIMI, None), (GLM, some("max"))] {
        world.set_model(a, model).await;
        world.turn_in(a).await;
        assert_eq!(last_model(&harness), ModelId::from(model));
        assert_eq!(last_effort(&harness), effort);
    }
    assert_eq!(world.chat_efforts(a), vec![some("max"); 3]);

    world.assert_clean().await;
    running.stop().await;
}

/// A new chat on a model that lacks the setting's effort records it all the
/// same, and runs at the model's default.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_runs_without_a_setting_its_model_lacks() {
    let mut world = World::of_efforts().await;
    world.device.write(&world.backend, effort_setting("max"));
    let (running, harness) = world.start(answers(1)).await;
    let a = chat_id();
    world.chat_at(a, Some(KIMI), None).await;
    assert_eq!(last_model(&harness), ModelId::from(KIMI));
    assert_eq!(last_effort(&harness), None);
    assert_eq!(world.chat_efforts(a), [some("max")]);

    world.assert_clean().await;
    running.stop().await;
}

/// A fork goes on at the effort of the chat it forks from.
#[tokio::test(flavor = "multi_thread")]
async fn a_fork_keeps_its_sources_effort() {
    let mut world = World::of_efforts().await;
    let (running, harness) = world.start(answers(2)).await;
    let (source, fork) = (chat_id(), chat_id());
    world.chat_at(source, None, Some("max")).await;
    let request = Request::Fork {
        chat: fork,
        from_chat: source,
        head: head(&world.model(), &source),
    };
    let forked = world.request(None, request);
    world.answered(forked).await;
    world.turn_in(fork).await;
    assert_eq!(last_effort(&harness), some("max"));
    assert_eq!(world.chat_efforts(fork), [some("max")]);

    world.assert_clean().await;
    running.stop().await;
}

/// A routine's run in a new chat starts at the account's effort.
#[tokio::test(flavor = "multi_thread")]
async fn a_routines_run_takes_the_settings_effort() {
    let mut world = World::of_efforts().await;
    world.device.write(&world.backend, effort_setting("high"));
    let (running, harness) = world.start(answers(1)).await;
    let news = routine(world.home, daily_far_off(), "Read me the news");
    let id = news.id;
    for request in [Request::Routine(news), Request::RunRoutine { routine: id }]
    {
        let re = world.request(None, request);
        world.answered(re).await;
    }
    let ran = world
        .until("the run's chat", |model| {
            chat_starting(model, "Read me the news")
        })
        .await;
    ended(&world, ran).await;
    assert_eq!(last_effort(&harness), some("high"));
    assert_eq!(world.chat_efforts(ran), [some("high")]);

    world.assert_clean().await;
    running.stop().await;
}

/// Through the agent's own harness and the home's tap, the provider is sent
/// the chat's effort with the turn's request and the prefill's, and none
/// once the chat has none.
#[tokio::test(flavor = "multi_thread")]
async fn an_effort_reaches_the_provider() {
    let mut world = World::of_efforts().await;
    let replies = ["Hi", "Filled", "Sure"].map(Reply::text);
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_tapped(&endpoint).await;
    let a = chat_id();
    world.chat_at(a, None, Some("max")).await;
    world.read_by(&running).await;
    running.home.prefill(a);
    prefilled(&running, a).await;
    assert_eq!(world.set_effort(a, None).await, Outcome::Done);
    world.turn_in(a).await;

    let requests = endpoint.requests();
    let sent = requests.iter().map(|body| body.get("reasoning_effort"));
    let sent = sent
        .map(|effort| effort.and_then(|effort| effort.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(sent, [Some("max"), Some("max"), None]);

    world.assert_clean().await;
    running.stop().await;
}
