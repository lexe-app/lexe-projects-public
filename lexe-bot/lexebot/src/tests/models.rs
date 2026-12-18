//! A chat keeps the model it last used, whatever the defaults do.

use lexe_bot_core::{
    api::Provider,
    ids::{ModelId, WriterId},
    log::{Body, HomeKind, Mode, Record, Request, Settings},
};
use serde_json::Map;

use super::*;

const DEEPSEEK: &str = "deepseek-v4";
const GLM: &str = "glm-5.3";
const KIMI: &str = "kimi-k3";

/// The account's settings, with `model` its choice for new chats.
fn settings(model: Option<&str>) -> Body {
    Body::Settings(Settings {
        model: model.map(ModelId::from),
        model_fixed: false,
        mode: Mode::Ask.into(),
        send: Default::default(),
        unattended: false,
        wallet_budget: None,
        memory: true,
        rest: Map::new(),
    })
}

/// A provider of `models`, defaulting to `default`.
fn provider(default: &str, models: &[&str]) -> Provider {
    Provider {
        key: "fake-provider-key".to_owned(),
        models: models.iter().copied().map(ModelId::from).collect(),
        default_model: ModelId::from(default),
        sees_images: Vec::new(),
    }
}

impl World {
    /// The `chat` records the home wrote of `chat`, in order.
    fn chat_records(&self, chat: ChatId) -> Vec<Record> {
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
}

/// The model of the harness's last turn.
fn last_model(harness: &ScriptedHarness) -> ModelId {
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

/// A chat that names no model records the one its next turn runs on,
/// before the turn's first node, and only once.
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

    // The account's choice, recorded once, title kept, answering nothing,
    // ahead of the turn's first node.
    let records = world.chat_records(a);
    assert_eq!(records.len(), 2);
    let Body::Chat {
        title, model, re, ..
    } = &records[1].body
    else {
        unreachable!()
    };
    assert_eq!(title, "Old");
    assert_eq!(*model, Some(ModelId::from(KIMI)));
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

/// A chat whose model the provider no longer serves runs on the account's
/// setting if the provider serves that, else on the provider's default,
/// and on its own model again once the provider serves it again. Its
/// record names its own model throughout.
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

    // Its model gone, the chat runs on the account's setting if it is
    // served, else on the provider's default.
    world.backend.set_provider(provider(GLM, &[GLM, DEEPSEEK]));
    let scripts = (0..3).map(|_| vec![say("Hi")]).collect();
    let (running, harness) = world.start(scripts).await;
    let turns = [(Some(DEEPSEEK), DEEPSEEK), (Some(KIMI), GLM), (None, GLM)];
    for (setting, ran_on) in turns {
        world.device.write(&world.backend, settings(setting));
        let send = world.send(a, "again");
        world.answered(send).await;
        assert_eq!(last_model(&harness), ModelId::from(ran_on));
        assert_eq!(world.chat_model(a), Some(ModelId::from(KIMI)));
    }
    running.stop().await;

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
