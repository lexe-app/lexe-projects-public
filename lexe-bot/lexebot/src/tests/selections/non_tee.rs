//! Confirmed choices outside a TEE through the running home.

use lexe_bot_agent::test_utils::endpoint::Reply;

use super::*;
use crate::{privacy, run::ReleaseGates, tap::Tap, test_utils::TapWiring};

const UNAVAILABLE: &str =
    "This model choice is unavailable. Choose a model again.";

fn listing() -> Provider {
    let mut provider = models::provider("a", &["a", "b", "unknown"]);
    provider.levels.insert("a".into(), PrivacyLevel::Tee);
    provider.levels.insert("b".into(), PrivacyLevel::Zdr);
    provider
}

async fn machine() -> (World, ChatId) {
    let world = World::new(HomeKind::Machine).await;
    let chat = chat_id();
    world.backend.set_provider(listing());
    world.write_as_home(vec![models::old_chat(
        &world,
        chat,
        "a",
        Some(PrivacyLevel::Tee),
    )]);
    (world, chat)
}

async fn start(world: &mut World, endpoint: &ScriptedEndpoint) -> Running {
    endpoint.set_aside(test_utils::is_title);
    world.account.provider_url = endpoint.url().to_owned();
    if world.kind == HomeKind::Machine {
        world.account.write_state_dir(
            world.dir.path(),
            &world.backend.url,
            world.home,
        );
    }
    let wiring = TapWiring {
        computer: world.computer(),
        sites: Reach::Public,
    };
    let gates = ReleaseGates {
        accept_choices: true,
        enforce_tee_only: true,
        ..ReleaseGates::default()
    };
    let running = Running::start_with_gates(
        world.start_config().await,
        &wiring,
        gates,
        None,
    )
    .await
    .unwrap();
    if world.kind == HomeKind::Cloud {
        checked_start(world, &running).await;
    } else {
        world
            .until("the saved home prompt", |model| {
                model.prompt(&world.home).is_some().then_some(())
            })
            .await;
    }
    assert!(running.home.log.accepts_choices());
    assert!(running.home.tap.enforces_tee_only());
    running
}

fn edit(world: &mut World, change: PrivacyChange) {
    let after = world.model().privacy().revision;
    let body = Body::Privacy(Privacy::V1 { after, change });
    world.device.write(&world.backend, body);
}

fn choose(world: &mut World, chat: ChatId, target: ModelTarget) -> RecordRef {
    let body = selection(world, chat, target);
    world.device.write(&world.backend, body)
}

async fn assert_refusal(world: &World, chat: ChatId, re: RecordRef, why: &str) {
    world.answered(re).await;
    assert_eq!(ack(world, re), refused(why));
    assert_eq!(world.chat_records(chat).len(), 1);
    assert_eq!(world.model().chat(&chat).unwrap().model, Some("a".into()));
}

async fn assert_choice(
    world: &World,
    running: &Running,
    chat: ChatId,
    re: RecordRef,
    target: &ModelTarget,
) {
    world.answered(re).await;
    let seq = world.model().seq();
    replayed(running, seq).await;
    assert_eq!(ack(world, re), Some(Outcome::Done));
    let records = world.chat_records(chat);
    let revision = records.last().unwrap().as_ref();
    for model in [world.model(), running.home.log.read(Clone::clone)] {
        let (request, intent) =
            model.selection_result(&chat, &revision).unwrap();
        assert_eq!(request, re);
        assert_eq!(&intent.target, target);
        let chosen = model.chat(&chat).unwrap();
        assert_eq!(chosen.model.as_ref(), Some(target.model()));
        assert_eq!(chosen.level, Some(PrivacyLevel::Unchecked));
        assert!(!model.running(&chat));
    }
    assert!(matches!(
        &records.last().unwrap().body,
        Body::Chat {
            level: Some(PrivacyLevel::Unchecked),
            re: None,
            ..
        }
    ));
}

async fn refuse(target: ModelTarget, unlocked: bool, why: &str) {
    let (mut world, chat) = machine().await;
    if unlocked {
        edit(&mut world, PrivacyChange::TeeOnly(false));
    }
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = start(&mut world, &endpoint).await;
    let re = choose(&mut world, chat, target);
    assert_refusal(&world, chat, re, why).await;
    assert!(endpoint.requests().is_empty());
    running.stop().await;
}

#[tokio::test]
async fn a_locked_account_refuses_a_confirmed_zdr_choice() {
    refuse(
        ModelTarget::ZdrConfirmed("b".into()),
        false,
        privacy::TEE_ONLY,
    )
    .await;
}

#[tokio::test]
async fn a_zdr_choice_refuses_an_unlisted_model() {
    refuse(
        ModelTarget::ZdrConfirmed("missing".into()),
        true,
        "That model isn't available on this home.",
    )
    .await;
}

#[tokio::test]
async fn a_zdr_choice_refuses_a_model_with_no_known_level() {
    refuse(
        ModelTarget::ZdrConfirmed("unknown".into()),
        true,
        "This home can't tell how that model handles your data. \
         Choose another model.",
    )
    .await;
}

#[tokio::test]
async fn a_zdr_choice_refuses_a_tee_model_on_the_direct_route() {
    refuse(
        ModelTarget::ZdrConfirmed("a".into()),
        true,
        "That model runs in a TEE. Choose it again.",
    )
    .await;
}

#[tokio::test]
async fn a_zdr_warning_off_choice_refuses_when_the_warning_is_on() {
    refuse(
        ModelTarget::ZdrWarningOff("b".into()),
        true,
        "Confirm this switch before choosing a model outside a TEE.",
    )
    .await;
}

#[tokio::test]
async fn a_confirmed_zdr_choice_succeeds_with_the_warning_on() {
    let (mut world, chat) = machine().await;
    edit(&mut world, PrivacyChange::TeeOnly(false));
    let endpoint =
        ScriptedEndpoint::start([Reply::text("On the new model")]).await;
    let running = start(&mut world, &endpoint).await;
    let target = ModelTarget::ZdrConfirmed("b".into());
    let re = choose(&mut world, chat, target.clone());
    assert_choice(&world, &running, chat, re, &target).await;
    assert_eq!(
        world.chat_levels(chat),
        [Some(PrivacyLevel::Tee), Some(PrivacyLevel::Unchecked)]
    );
    assert!(endpoint.requests().is_empty());

    let send = world.send(chat, "Use the new model");
    world.answered(send).await;
    assert_eq!(ack(&world, send), Some(Outcome::Done));
    let requests = endpoint.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["model"], "b");
    world.assert_clean().await;
    running.stop().await;
}

#[tokio::test]
async fn a_zdr_warning_off_choice_succeeds_with_the_warning_off() {
    let (mut world, chat) = machine().await;
    edit(&mut world, PrivacyChange::TeeOnly(false));
    edit(&mut world, PrivacyChange::WarnOnSwitch(false));
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = start(&mut world, &endpoint).await;
    let target = ModelTarget::ZdrWarningOff("b".into());
    let re = choose(&mut world, chat, target.clone());
    assert_choice(&world, &running, chat, re, &target).await;
    assert!(endpoint.requests().is_empty());
    running.stop().await;
}

#[tokio::test]
async fn an_effective_privacy_edit_invalidates_a_named_revision_on_replay() {
    let (mut world, chat) = machine().await;
    edit(&mut world, PrivacyChange::TeeOnly(false));
    let re = choose(&mut world, chat, ModelTarget::ZdrConfirmed("b".into()));
    assert!(world.model().selection_candidate(&re).is_some());
    edit(&mut world, PrivacyChange::NonTeeMemory(true));
    assert!(world.model().selection_candidate(&re).is_none());

    let endpoint = ScriptedEndpoint::start([]).await;
    let running = start(&mut world, &endpoint).await;
    assert_refusal(&world, chat, re, UNAVAILABLE).await;
    assert!(endpoint.requests().is_empty());
    running.stop().await;
}

#[tokio::test]
async fn relocking_before_the_zdr_pair_leaves_the_model_and_level_unchanged() {
    let (mut world, chat) = machine().await;
    edit(&mut world, PrivacyChange::TeeOnly(false));
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = start(&mut world, &endpoint).await;
    let (choice, release) = world.backend.hold_next_append();
    let re = choose(&mut world, chat, ModelTarget::ZdrConfirmed("b".into()));
    let seq = world.model().seq();
    tokio::time::timeout(PATIENCE, choice)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(world.backend.guarded_calls()[0].after, seq);

    edit(&mut world, PrivacyChange::TeeOnly(true));
    replayed(&running, seq + 1).await;
    release.send(()).unwrap();
    assert_refusal(&world, chat, re, UNAVAILABLE).await;
    assert_eq!(world.chat_levels(chat), [Some(PrivacyLevel::Tee)]);
    assert!(world.model().privacy().tee_only);
    assert!(endpoint.requests().is_empty());
    world.assert_clean().await;
    running.stop().await;
}

#[tokio::test]
async fn relocking_after_the_zdr_pair_keeps_the_choice_and_blocks_each_send() {
    let (mut world, chat) = machine().await;
    edit(&mut world, PrivacyChange::TeeOnly(false));
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = start(&mut world, &endpoint).await;
    let target = ModelTarget::ZdrConfirmed("b".into());
    let re = choose(&mut world, chat, target.clone());
    assert_choice(&world, &running, chat, re, &target).await;

    edit(&mut world, PrivacyChange::TeeOnly(true));
    for text in ["First try", "Second try"] {
        let send = world.send(chat, text);
        world.answered(send).await;
        assert_eq!(ack(&world, send), refused(privacy::TEE_ONLY));
    }
    assert_eq!(ack(&world, re), Some(Outcome::Done));
    assert_eq!(world.chat_records(chat).len(), 2);
    let model = world.model();
    assert!(model.privacy().tee_only);
    assert_eq!(model.chat(&chat).unwrap().model, Some("b".into()));
    assert!(endpoint.requests().is_empty());
    world.assert_clean().await;
    running.stop().await;
}

#[tokio::test]
async fn a_machine_restart_answers_a_pending_zdr_choice_once() {
    let (mut world, chat) = machine().await;
    edit(&mut world, PrivacyChange::TeeOnly(false));
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = start(&mut world, &endpoint).await;
    world.backend.hold_after(world.backend.appended());
    let target = ModelTarget::ZdrConfirmed("b".into());
    let re = choose(&mut world, chat, target.clone());
    let seq = world.model().seq();
    tokio::time::timeout(PATIENCE, world.backend.wait_held())
        .await
        .unwrap();
    assert_eq!(world.backend.guarded_calls()[0].after, seq);

    running.stop().await;
    world.backend.drop_held();
    assert_eq!(world.model().seq(), seq);
    assert_eq!(ack(&world, re), None);
    let replacement = start(&mut world, &endpoint).await;
    assert_choice(&world, &replacement, chat, re, &target).await;
    assert_eq!(world.model().seq(), seq + 2);
    replacement.stop().await;

    let replay = start(&mut world, &endpoint).await;
    assert_choice(&world, &replay, chat, re, &target).await;
    assert_eq!(world.model().seq(), seq + 2);
    assert!(endpoint.requests().is_empty());
    world.assert_clean().await;
    replay.stop().await;

    // Exercise switching back after the machine gains a checked route.
    edit(&mut world, PrivacyChange::TeeOnly(true));
    let back = choose(&mut world, chat, ModelTarget::Tee("a".into()));
    let log = super::recovery::restart(&world).await;
    let (tap, calls) = Tap::for_choice(&listing());
    let revision =
        tokio::time::timeout(PATIENCE, log.model_choice(&tap, chat, back))
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    assert_eq!(calls(), 0);
    for model in [world.model(), log.read(Clone::clone)] {
        assert_eq!(model.selection_result(&chat, &revision).unwrap().0, back);
        let found = model.chat(&chat).unwrap();
        assert_eq!(found.model, Some("a".into()));
        assert_eq!(found.level, Some(PrivacyLevel::Unchecked));
    }
    log.close();
}

#[tokio::test]
async fn a_cloud_home_refuses_a_zdr_choice_before_the_lock_check() {
    for unlocked in [false, true] {
        let mut world = World::without_computer().await;
        let chat = chat_id();
        world.backend.set_provider(listing());
        world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
        if unlocked {
            edit(&mut world, PrivacyChange::TeeOnly(false));
        }
        let endpoint = ScriptedEndpoint::start([]).await;
        let running = start(&mut world, &endpoint).await;
        let re =
            choose(&mut world, chat, ModelTarget::ZdrConfirmed("b".into()));
        assert_refusal(
            &world,
            chat,
            re,
            "Choose a model that runs in an enclave.",
        )
        .await;
        assert!(endpoint.requests().is_empty());
        running.stop().await;
    }
}

#[tokio::test]
async fn the_first_turn_after_a_zdr_choice_obeys_memory_consent() {
    use super::super::memory;

    const SAVED: &str = "An account memory before the switch";
    const REMEMBERED: &str = "A memory from the old model";
    for granted in [false, true] {
        let mut world = World::new(HomeKind::Machine).await;
        world.backend.set_provider(listing());
        memory::set_memory(&mut world, SAVED);
        edit(&mut world, PrivacyChange::TeeOnly(false));
        edit(&mut world, PrivacyChange::NonTeeMemory(true));

        let arguments = format!(r#"{{"note":"{REMEMBERED}"}}"#);
        let endpoint = ScriptedEndpoint::start([
            Reply::calls(
                "I'll remember that.",
                &[("remember-1", "remember", &arguments)],
            ),
            Reply::text("Before switching"),
            Reply::text("After switching"),
        ])
        .await;
        let running = start(&mut world, &endpoint).await;
        memory::entered_alone(&world, SAVED).await;
        let chat = chat_id();
        let before = world.new_chat(chat, "Before the switch");
        world.answered(before).await;
        assert_eq!(ack(&world, before), Some(Outcome::Done));
        assert!(memory::system(&endpoint.requests()[0]).contains(SAVED));
        assert!(memory::last(&endpoint.requests()[1]).contains(REMEMBERED));
        if !granted {
            edit(&mut world, PrivacyChange::NonTeeMemory(false));
        }

        let target = ModelTarget::ZdrConfirmed("b".into());
        let re = choose(&mut world, chat, target.clone());
        assert_choice(&world, &running, chat, re, &target).await;
        assert_eq!(endpoint.requests().len(), 2);
        let after = world.send(chat, "After the switch");
        world.answered(after).await;
        assert_eq!(ack(&world, after), Some(Outcome::Done));

        let requests = endpoint.requests();
        assert_eq!(requests.len(), 3);
        let request = &requests[2];
        assert_eq!(request["model"], "b");
        assert_eq!(memory::system(request).contains("<memory>"), granted);
        assert_eq!(memory::system(request).contains(SAVED), granted);
        let messages = request["messages"].as_array().unwrap();
        let assistant = messages
            .iter()
            .find(|m| m["tool_calls"].is_array())
            .unwrap();
        let call = &assistant["tool_calls"][0];
        let result = messages.iter().find(|m| m["role"] == "tool").unwrap();
        assert_eq!(call["id"], result["tool_call_id"]);
        if granted {
            assert_eq!(call["function"]["arguments"], arguments);
            assert!(result["content"].as_str().unwrap().contains(REMEMBERED));
        } else {
            assert_eq!(call["function"]["arguments"], "{}");
            assert_eq!(result["content"], "[Shared memory was withheld.]");
            assert!(!request.to_string().contains(REMEMBERED));
        }
        running.stop().await;
    }
}
