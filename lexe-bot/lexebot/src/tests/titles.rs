//! Automatic titles after a chat's first turn and the renames that win.

use std::{collections::BTreeMap, path::Path};

use async_trait::async_trait;
use lexe_bot_agent::{test_utils::endpoint::Reply, tools::Tool};
use lexe_bot_core::{
    enclave::PrivacyLevel,
    ids::Effort,
    log::{ModelSelection, ModelTarget},
};
use tokio::task::JoinHandle;

use super::{
    attachments::helpers,
    efforts::{effort_setting, with_efforts},
    *,
};
use crate::{
    agent::{RealWiring, Site, Watch, Wiring},
    plan::Rules,
    sandbox::Walls,
    tap::{Connect, Tap},
    title::{self, INSTRUCTION},
};

/// The answer to each test's first message.
const ANSWER: &str = "Plant them in May, once the frost has passed.";

/// A first turn's title is the model's, cleaned, in a `chat` record of the
/// home's that answers nothing. The model reads the instruction, then the
/// person's message and the answer, each under its label.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_answer_gets_the_models_title() {
    let mut world = World::new(HomeKind::Cloud).await;
    let titles = [Reply::text("\"Planting tomatoes.\"")];
    let (running, endpoint) = start(&mut world, vec![answer()], titles).await;
    let chat = chat_id();
    world.new_chat(chat, "When do I plant tomatoes?\nI live in Ohio.");
    titled(&world, chat, "Planting tomatoes").await;
    world.assert_clean().await;

    let asides = endpoint.asides();
    assert_eq!(asides.len(), 1);
    let messages = &asides[0]["messages"];
    assert_eq!(messages[0]["content"], INSTRUCTION);
    let read = format!(
        "The person wrote:\nWhen do I plant tomatoes?\nI live in Ohio.\n\n\
         The answer began:\n{ANSWER}"
    );
    assert_eq!(messages[1]["content"], read);
    assert_eq!(asides[0]["model"], "glm-5.3");
    assert_eq!(asides[0]["max_tokens"], 2_048);
    assert_eq!(asides[0].get("tools"), None);

    let glm = Some(ModelId::from("glm-5.3"));
    let chats = chat_records(&world);
    assert_eq!(
        chats,
        [
            ("When do I plant tomatoes?".to_owned(), glm.clone(), None),
            ("Planting tomatoes".to_owned(), glm, None),
        ]
    );
    running.stop().await;
}

/// The person sees the first words while the response making a call is
/// still streaming. The chat keeps those words before the call. Only the
/// answering model gets the reminder to write them.
#[tokio::test(flavor = "multi_thread")]
async fn the_person_sees_the_opening_but_not_the_reminder() {
    let mut world = World::new(HomeKind::Cloud).await;
    let opener = "I'll compare kettle prices at a few shops.";
    let calls = [("c1", "read_skill", r#"{"name":"shopping"}"#)];
    let Reply::Stream(mut first) = Reply::calls(opener, &calls) else {
        unreachable!("Streams");
    };
    // Hold back the end of the response, so the call can't finish.
    let rest = first.split_off(first.len() - 2);
    let replies = [Reply::Held(first, rest), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_tapped(&endpoint).await;
    endpoint.push_aside([Reply::text("Kettles")]);
    let chat = chat_id();
    let mut watcher = Watcher::new(&running, chat);
    let re = world.new_chat(chat, "Find me a kettle");

    let check = |event: &Outbound| {
        assert!(!format!("{event:?}").contains(OPENING_REMINDER));
    };
    let opening = async {
        loop {
            let (_, event) = watcher.0.recv().await.expect("Connected");
            check(&event);
            if let Outbound::Session(ToClient::Delta { field, text, .. }) =
                event
            {
                assert_eq!(field, DeltaField::Text);
                return text;
            }
        }
    };
    assert_eq!(
        tokio::time::timeout(PATIENCE, opening).await.unwrap(),
        opener
    );
    endpoint.release();
    world.answered(re).await;
    titled(&world, chat, "Kettles").await;
    running.stop().await;
    while let Ok((_, event)) = watcher.0.try_recv() {
        check(&event);
    }

    let path = path(&world.model(), &chat);
    assert_eq!(path[1], format!("assistant: {opener}"));
    assert_eq!(path[2], "call c1");
    assert!(path[3].starts_with("result c1: "));
    assert_eq!(path[4], "assistant: Done");

    let requests = endpoint.requests();
    assert_eq!(requests.len(), 2);
    let sent = &requests[0]["messages"][1]["content"];
    assert!(sent.as_str().unwrap().contains(OPENING_REMINDER));
    assert_eq!(sent, &requests[1]["messages"][1]["content"]);
    let records = test_utils::records(&world.backend, &world.account);
    assert!(
        !serde_json::to_string(&records)
            .unwrap()
            .contains(OPENING_REMINDER)
    );
    let titles = endpoint.asides();
    assert_eq!(titles.len(), 1);
    assert!(!titles[0].to_string().contains(OPENING_REMINDER));
}

/// A first turn that is stopped, waits at a call for the person, or fails
/// gets no title; one that runs to its end does. The model reads the names
/// of a message's files, and the person's text cut short.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_turn_cut_short_gets_no_title() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![
        vec![say("Partly"), Step::Wait],
        vec![gated("c1", "rm -r build")],
        vec![Step::NoCredit],
        answer(),
    ];
    let titles = [Reply::text("Reading the report")];
    let (running, endpoint) = start(&mut world, scripts, titles).await;

    let stopped = chat_id();
    let new = world.new_chat(stopped, "Stop me");
    world
        .path_is(stopped, &["user: Stop me", "assistant: Partly"])
        .await;
    running.home.stop(stopped, None);
    world.answered(new).await;
    assert_eq!(world.outcome(new), Some(Outcome::Stopped));

    let waiting = chat_id();
    world.new_chat(waiting, "Clean up");
    world
        .path_is(waiting, &["user: Clean up", "call c1 (gated)"])
        .await;

    let failed = chat_id();
    let new = world.new_chat(failed, "Fail");
    world.answered(new).await;
    assert_eq!(world.outcome(new), Some(Outcome::NoCredit));

    let done = chat_id();
    let file = helpers::attach(&world, "report.pdf", b"report");
    let long = "a".repeat(2_100);
    let new = world.request(
        None,
        Request::NewChat {
            chat: done,
            text: long.clone(),
            attachments: vec![file],
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        },
    );
    world.answered(new).await;
    assert_eq!(world.outcome(new), Some(Outcome::Done));
    titled(&world, done, "Reading the report").await;

    let asides = endpoint.asides();
    assert_eq!(asides.len(), 1);
    let read = format!(
        "The person wrote:\n{}…\n\nThe person attached:\nreport.pdf\n\n\
         The answer began:\n{ANSWER}",
        &long[..2_000],
    );
    assert_eq!(asides[0]["messages"][1]["content"], read);
    let model = world.model();
    assert_eq!(model.chat(&stopped).unwrap().title, "Stop me");
    assert_eq!(model.chat(&waiting).unwrap().title, "Clean up");
    assert_eq!(model.chat(&failed).unwrap().title, "Fail");
    running.stop().await;
}

/// A chat's second turn gets no title, though its first did.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_turn_gets_no_title() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![answer(), vec![say("Water them daily")], answer()];
    let titles = [Reply::text("Tomatoes"), Reply::text("Peppers")];
    let (running, endpoint) = start(&mut world, scripts, titles).await;
    let chat = chat_id();
    let first = world.new_chat(chat, "When do I plant tomatoes?");
    world.answered(first).await;
    assert_eq!(world.outcome(first), Some(Outcome::Done));
    titled(&world, chat, "Tomatoes").await;
    let second = world.send(chat, "And then?");
    world.answered(second).await;
    assert_eq!(world.outcome(second), Some(Outcome::Done));

    let later = chat_id();
    let new = world.new_chat(later, "When do I plant peppers?");
    world.answered(new).await;
    assert_eq!(world.outcome(new), Some(Outcome::Done));
    titled(&world, later, "Peppers").await;
    assert_eq!(endpoint.asides().len(), 2);
    assert_eq!(world.model().chat(&chat).unwrap().title, "Tomatoes");
    world.assert_clean().await;
    running.stop().await;
}

/// A chat renamed before its first turn ends keeps the person's title, and
/// the model isn't asked for one.
#[tokio::test(flavor = "multi_thread")]
async fn a_rename_before_the_call_wins() {
    let mut world = World::new(HomeKind::Cloud).await;
    let partly = vec![say("Partly"), Step::Wait, say(ANSWER)];
    let titles = [Reply::text("Peppers")];
    let (running, endpoint) =
        start(&mut world, vec![partly, answer()], titles).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "Tomatoes?");
    world
        .path_is(chat, &["user: Tomatoes?", "assistant: Partly"])
        .await;
    rename(&mut world, chat, "Mine").await;
    world.send(chat, "Go on");
    world.answered(new).await;

    let later = chat_id();
    world.new_chat(later, "When do I plant peppers?");
    titled(&world, later, "Peppers").await;
    assert_eq!(endpoint.asides().len(), 1);
    assert_eq!(world.model().chat(&chat).unwrap().title, "Mine");
    world.assert_clean().await;
    running.stop().await;
}

/// A chat renamed while the model writes its title keeps the person's
/// title: the model's is dropped.
#[tokio::test(flavor = "multi_thread")]
async fn a_rename_during_the_call_wins() {
    let mut world = World::new(HomeKind::Cloud).await;
    let provider = models::provider("kimi-k3", &["glm-5.3", "kimi-k3"]);
    let kimi = ModelId::from("kimi-k3");
    world.backend.set_provider(provider);
    let titles = [Reply::held("Planting", " tomatoes"), Reply::text("Peppers")];
    let scripts = vec![answer(), answer()];
    let (running, endpoint) = start(&mut world, scripts, titles).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "When do I plant tomatoes?");
    asked(&world, &endpoint, 1).await;
    rename(&mut world, chat, "Mine").await;
    world.read_by(&running).await;
    endpoint.release();
    world
        .until("the discarded title's usage", |model| {
            let first = model.user_node(&new)?;
            model.usage(&first).next().map(|_| ())
        })
        .await;

    let later = chat_id();
    world.new_chat(later, "When do I plant peppers?");
    titled(&world, later, "Peppers").await;
    assert_eq!(endpoint.asides()[0]["model"], "glm-5.3");
    let model = world.model();
    let kept = model.chat(&chat).unwrap();
    assert_eq!(kept.title, "Mine");
    assert_eq!(kept.model, Some(kimi));
    assert_eq!(world.chat_levels(chat), [Some(PrivacyLevel::Tee); 2]);
    world.assert_clean().await;
    running.stop().await;
}

/// A chat's model changed while the model writes its title keeps the new
/// model, and takes the title.
#[tokio::test(flavor = "multi_thread")]
async fn a_model_change_during_the_call_is_kept() {
    let mut world = World::new(HomeKind::Cloud).await;
    let titles = [Reply::held("Planting", " tomatoes")];
    let (running, endpoint) = start(&mut world, vec![answer()], titles).await;
    let chat = chat_id();
    world.new_chat(chat, "When do I plant tomatoes?");
    asked(&world, &endpoint, 1).await;
    let kimi = ModelId::from("kimi-k3");
    let set = world.request(
        Some(chat),
        Request::SetModel {
            model: kimi.clone(),
        },
    );
    world.answered(set).await;
    world.read_by(&running).await;
    endpoint.release();

    titled(&world, chat, "Planting tomatoes").await;
    assert_eq!(world.model().chat(&chat).unwrap().model, Some(kimi));
    world.assert_clean().await;
    running.stop().await;
}

/// A title's use goes to the log in the title's own batch, so that no
/// write waits ahead of the title: a log that holds every append past the
/// next record holds both.
#[tokio::test(flavor = "multi_thread")]
async fn a_title_goes_with_its_use() {
    let mut world = World::new(HomeKind::Cloud).await;
    let titles = [Reply::held("Planting", " tomatoes")];
    let (running, endpoint) = start(&mut world, vec![answer()], titles).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "When do I plant tomatoes?");
    world.answered(new).await;
    asked(&world, &endpoint, 1).await;

    world.backend.hold_after(world.backend.appended() + 1);
    endpoint.release();
    world.backend.wait_held().await;
    let model = world.model();
    let first = model.path(&chat)[0].id;
    assert_eq!(
        model.chat(&chat).unwrap().title,
        "When do I plant tomatoes?"
    );
    assert_eq!(model.usage(&first).count(), 0);

    world.backend.release();
    titled(&world, chat, "Planting tomatoes").await;
    let model = world.model();
    let used = model.usage(&first).map(|(called, used)| {
        (called.clone(), used.input_tokens, used.output_tokens)
    });
    let glm = ModelId::from("glm-5.3");
    assert_eq!(used.collect::<Vec<_>>(), [(glm, 100, 10)]);
    world.assert_clean().await;
    running.stop().await;
}

/// A title that comes while a model change of the chat waits, the log slow
/// to answer the change, hands its use to the writer's line at once, and is
/// written once the change is answered. Its use is logged once.
#[tokio::test(flavor = "multi_thread")]
async fn a_title_that_waits_out_a_model_change_logs_its_use_once() {
    let mut world = World::new(HomeKind::Cloud).await;
    let titles = [Reply::held("Planting", " tomatoes")];
    let (running, endpoint) = start(&mut world, vec![answer()], titles).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "When do I plant tomatoes?");
    world.answered(new).await;
    asked(&world, &endpoint, 1).await;

    // The log holds the change's answer, so the change waits as the title
    // comes.
    world.backend.hold_after(world.backend.appended());
    let kimi = ModelId::from("kimi-k3");
    let model = kimi.clone();
    let set = world.request(Some(chat), Request::SetModel { model });
    world.backend.wait_held().await;
    endpoint.release();
    let log = &running.home.log;
    world
        .until("the title's use in the writer's line", |_| {
            (log.waiting() == 1).then_some(())
        })
        .await;

    world.backend.release();
    world.answered(set).await;
    titled(&world, chat, "Planting tomatoes").await;
    let model = world.model();
    assert_eq!(model.chat(&chat).unwrap().model, Some(kimi));
    let first = model.path(&chat)[0].id;
    let used = model.usage(&first).map(|(called, used)| {
        (called.clone(), used.input_tokens, used.output_tokens)
    });
    let glm = ModelId::from("glm-5.3");
    assert_eq!(used.collect::<Vec<_>>(), [(glm, 100, 10)]);
    world.assert_clean().await;
    running.stop().await;
}

/// A pending selection separates usage from the title only in its own
/// chat. After a refusal the title can still replace the first line.
#[tokio::test]
async fn a_title_waits_for_a_selection_in_its_chat() {
    for same_chat in [true, false] {
        let mut world = World::new(HomeKind::Cloud).await;
        world.backend.set_provider(with_efforts());
        let other = chat_id();
        recorded_title(&world, other, "glm-5.3", "Peppers?");
        let chat = chat_id();
        let high = Some(Effort::from("high"));
        let (running, endpoint, first, task) = held_title(
            &mut world,
            chat,
            PrivacyLevel::Tee,
            high.clone(),
            false,
        )
        .await;
        world.prompt_saved(&running).await;

        // Hold the refusal until the title has made its queue decision.
        // On one thread we can't observe append_if's temporary permit.
        world.backend.hold_after(world.backend.appended());
        let selected = if same_chat { chat } else { other };
        let re = request_selection(&mut world, selected, "kimi-k3");
        tokio::time::timeout(PATIENCE, world.backend.wait_held())
            .await
            .unwrap();
        world.read_by(&running).await;
        endpoint.release();
        world
            .until("the title's usage in the queue", |_| {
                (running.home.log.waiting() == 1).then_some(())
            })
            .await;
        world.backend.release();
        tokio::time::timeout(PATIENCE, task).await.unwrap().unwrap();

        world.assert_clean().await;
        assert!(refusals::refused(&world, re));
        let model = world.model();
        let kept = model.chat(&chat).unwrap();
        assert_eq!(kept.title, "Planting tomatoes");
        assert_eq!(kept.model, Some(ModelId::from("glm-5.3")));
        assert_eq!(kept.effort, high);
        assert_eq!(world.chat_levels(chat), [Some(PrivacyLevel::Tee); 2]);
        assert_eq!(world.chat_records(other).len(), 1);
        let title = model.selection_context(&chat).unwrap().selection;
        let usage = title_usage(&world, chat, first);
        if same_chat {
            assert!(usage < title.n);
        } else {
            assert_eq!(usage, title.n + 1);
        }
        running.stop().await;
    }
}

/// A queued title wins ahead of a choice. Behind it, only the title's use
/// lands.
#[tokio::test]
async fn the_choice_and_title_share_the_writer_in_both_orders() {
    for title_first in [false, true] {
        let mut world = World::new(HomeKind::Cloud).await;
        let old = ModelId::from("glm-5.3");
        let new = ModelId::from("kimi-k3");
        let mut listing = with_efforts();
        listing.levels.insert(old.clone(), PrivacyLevel::Tee);
        listing.levels.insert(new.clone(), PrivacyLevel::Tee);
        world.backend.set_provider(listing);
        let chat = chat_id();
        let (running, endpoint, first, task) =
            held_title(&mut world, chat, PrivacyLevel::Tee, None, true).await;
        world.prompt_saved(&running).await;
        tokio::time::pause();

        if title_first {
            world.backend.hold_after(world.backend.appended());
            endpoint.release();
            tokio::time::timeout(PATIENCE, world.backend.wait_held())
                .await
                .unwrap();
        } else {
            world.backend.hold_append_replies();
        }
        let re = request_selection(&mut world, chat, &new.0);
        let seq = world.model().seq();
        if !title_first {
            tokio::time::timeout(PATIENCE, world.backend.wait_held())
                .await
                .unwrap();
            world.read_by(&running).await;
            endpoint.release();
        }
        world
            .until("the second writer batch", |_| {
                (running.home.log.waiting() == 1).then_some(())
            })
            .await;
        if !title_first {
            world.backend.lose_responses(1);
        }
        world.backend.release();
        tokio::time::timeout(PATIENCE, task).await.unwrap().unwrap();
        world.answered(re).await;
        world
            .until("the title call's usage", |model| {
                model.usage(&first).next().map(|_| ())
            })
            .await;
        world.read_by(&running).await;

        let records = test_utils::records(&world.backend, &world.account);
        let [change, first_after, second_after] = &records[seq as usize..]
        else {
            panic!("Expected exactly three records after the request");
        };
        let model = world.model();
        let chosen = model.chat(&chat).unwrap();
        assert!(matches!(change.body, Body::Chat { .. }));
        if title_first {
            assert!(matches!(first_after.body, Body::Usage { .. }));
            assert!(
                matches!(second_after.body, Body::Ack { re: acked, outcome: Outcome::Failed { .. }, .. } if acked == re)
            );
            assert_eq!(chosen.model.as_ref(), Some(&old));
            assert_eq!(chosen.title, "Planting tomatoes");
            let posts = world.backend.guarded_calls();
            assert!(!posts.is_empty());
            assert!(posts.iter().all(|p| p.records.len() == 1));
        } else {
            assert!(
                matches!(first_after.body, Body::Ack { re: acked, outcome: Outcome::Done, .. } if acked == re)
            );
            assert!(matches!(second_after.body, Body::Usage { .. }));
            assert_eq!(chosen.model.as_ref(), Some(&new));
            assert_eq!(chosen.title, "Tomatoes?");
            assert_eq!(
                running.home.log.read(|m| m
                    .selection_result(&chat, &change.as_ref())
                    .map(|(request, _)| request)),
                Some(re)
            );
            let posts = world.backend.guarded_calls();
            assert_eq!((posts[0].after, posts[0].records.len()), (seq, 2));
            assert!(posts.iter().all(|post| *post == posts[0]));
        }
        title_usage(&world, chat, first);
        assert!(running.home.log.halted().is_none());
        world.assert_clean().await;
        running.stop().await;
        tokio::time::resume();
    }
}

/// A late title would invalidate the confirmed revision even if the
/// person picked the model the chat already had.
#[tokio::test]
async fn a_late_title_preserves_a_confirmed_selection() {
    let cases = [(true, "glm-5.3"), (true, "kimi-k3"), (false, "kimi-k3")];
    for (same_chat, target) in cases {
        let mut world = World::without_computer().await;
        let chat = chat_id();
        let selected = if same_chat { chat } else { chat_id() };
        if !same_chat {
            recorded_title(&world, selected, "glm-5.3", "Tomatoes?");
        }

        // Until a device vouches, the home can read the synthetic pair
        // but cannot race it with a refusal.
        let (running, endpoint, first, task) =
            held_title(&mut world, chat, PrivacyLevel::Zdr, None, false).await;
        assert!(!running.home.log.is_checked());
        let re = request_selection(&mut world, selected, target);
        recorded_title(&world, selected, target, "Tomatoes?");
        world.write_as_home(vec![Body::Ack {
            re,
            outcome: Outcome::Done,
            cut: false,
        }]);
        world.read_by(&running).await;
        let revision = world
            .model()
            .selection_context(&selected)
            .unwrap()
            .selection;
        let confirmed = |model: &Model| {
            model
                .selection_result(&selected, &revision)
                .map(|(request, _)| request)
        };
        assert_eq!(running.home.log.read(confirmed), Some(re));
        chat_only::vouch(&running, None);
        endpoint.release();
        tokio::time::timeout(PATIENCE, task).await.unwrap().unwrap();

        world
            .until("the late title's usage", |model| {
                model.usage(&first).next().map(|_| ())
            })
            .await;
        world.read_by(&running).await;
        let model = world.model();
        assert_eq!(confirmed(&model), Some(re));
        let chosen = model.chat(&selected).unwrap();
        assert_eq!(chosen.title, "Tomatoes?");
        assert_eq!(chosen.model, Some(ModelId::from(target)));
        if !same_chat {
            let titled = model.chat(&chat).unwrap();
            assert_eq!(titled.title, "Planting tomatoes");
            assert_eq!(titled.model, Some(ModelId::from("glm-5.3")));
        }
        assert_eq!(world.chat_levels(chat), [Some(PrivacyLevel::Zdr); 2]);
        title_usage(&world, chat, first);
        world.assert_clean().await;
        running.stop().await;
    }
}

/// A title that comes while an effort change of the chat waits, the log slow
/// to answer it, is written once the change is answered, and keeps the new
/// effort. The title's own request names no effort, on a model that takes
/// the chat's.
#[tokio::test(flavor = "multi_thread")]
async fn a_title_waits_out_an_effort_change() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_provider(with_efforts());
    world.device.write(&world.backend, effort_setting("max"));
    let titles = [Reply::held("Planting", " tomatoes")];
    let (running, endpoint) = start(&mut world, vec![answer()], titles).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "When do I plant tomatoes?");
    world.answered(new).await;
    asked(&world, &endpoint, 1).await;
    assert_eq!(endpoint.asides()[0]["model"], "glm-5.3");
    assert_eq!(endpoint.asides()[0].get("reasoning_effort"), None);

    // The log holds the change's answer, so the change waits as the title
    // comes, whose use then waits in the writer's line.
    world.backend.hold_after(world.backend.appended());
    let effort = Some(Effort::from("high"));
    let request = Request::SetEffort {
        effort: effort.clone(),
    };
    let set = world.request(Some(chat), request);
    world.backend.wait_held().await;
    endpoint.release();
    let log = &running.home.log;
    world
        .until("the title's use in the writer's line", |_| {
            (log.waiting() == 1).then_some(())
        })
        .await;

    world.backend.release();
    world.answered(set).await;
    titled(&world, chat, "Planting tomatoes").await;
    assert_eq!(world.model().chat(&chat).unwrap().effort, effort);
    world.assert_clean().await;
    running.stop().await;
}

/// A title the model doesn't give, as an empty answer, leaves the first,
/// and what its call used is logged all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_title_not_given_logs_its_use() {
    let mut world = World::new(HomeKind::Cloud).await;
    let titles = [Reply::text("")];
    let (running, _endpoint) = start(&mut world, vec![answer()], titles).await;
    let chat = chat_id();
    world.new_chat(chat, "When do I plant tomatoes?");
    let used = world
        .until("the title's use", |model| {
            let first = model.path(&chat).first()?.id;
            let used = model.usage(&first).map(|(called, used)| {
                (called.clone(), used.input_tokens, used.output_tokens)
            });
            let used = used.collect::<Vec<_>>();
            (!used.is_empty()).then_some(used)
        })
        .await;
    let glm = ModelId::from("glm-5.3");
    assert_eq!(used, [(glm, 100, 10)]);
    let title = world.model().chat(&chat).unwrap().title.clone();
    assert_eq!(title, "When do I plant tomatoes?");
    world.assert_clean().await;
    running.stop().await;
}

/// A chat deleted while the model writes its title gets neither the title
/// nor a record of what the call used.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_deleted_during_the_call_gets_no_record() {
    let mut world = World::new(HomeKind::Cloud).await;
    let titles = [Reply::held("Planting", " tomatoes"), Reply::text("Peppers")];
    let scripts = vec![answer(), answer()];
    let (running, endpoint) = start(&mut world, scripts, titles).await;
    let chat = chat_id();
    world.new_chat(chat, "When do I plant tomatoes?");
    asked(&world, &endpoint, 1).await;
    world.device.write(&world.backend, Body::Delete { chat });
    world.read_by(&running).await;
    endpoint.release();

    let later = chat_id();
    world.new_chat(later, "When do I plant peppers?");
    titled(&world, later, "Peppers").await;
    world.assert_clean().await;
    let records = test_utils::records(&world.backend, &world.account);
    let used = records.iter().filter(|record| {
        matches!(record.body, Body::Usage { chat: of, .. } if of == chat)
    });
    assert_eq!(used.count(), 0);
    running.stop().await;
}

/// A call that fails, an empty answer and a call that outlasts its bound
/// each leave the first title, and nothing is said.
#[tokio::test]
async fn a_title_that_doesnt_come_leaves_the_first() {
    let mut world = World::new(HomeKind::Cloud).await;
    let refused = r#"{"error":{"message":"Bad request"}}"#;
    let titles = [
        Reply::Status(400, refused.to_owned()),
        Reply::text(""),
        Reply::silent(),
        Reply::text("Peppers"),
    ];
    let scripts = vec![answer(), answer(), answer(), answer()];
    let (running, endpoint) = start(&mut world, scripts, titles).await;
    let mut chats = Vec::new();
    for (n, text) in ["Refused", "Empty", "Slow"].into_iter().enumerate() {
        let chat = chat_id();
        world.new_chat(chat, text);
        asked(&world, &endpoint, n + 1).await;
        chats.push((chat, text));
    }
    // The endpoint has taken the silent request, so its title timer is live.
    tokio::time::pause();
    tokio::time::advance(title::BOUND).await;
    tokio::time::resume();
    tokio::time::timeout(PATIENCE, endpoint.hangups(1))
        .await
        .unwrap();

    let later = chat_id();
    world.new_chat(later, "When do I plant peppers?");
    titled(&world, later, "Peppers").await;
    let model = world.model();
    for (chat, text) in chats {
        assert_eq!(model.chat(&chat).unwrap().title, text);
    }
    world.assert_clean().await;
    running.stop().await;
}

/// The cheapest model the provider serves, its first, writes each chat's
/// title, whatever the chat's model: a dearer one, named or the default,
/// or the cheapest itself. Each call is counted under the cheapest, and in
/// its chat's first request, and each chat stays on its own model, the
/// default's if it named none.
#[tokio::test(flavor = "multi_thread")]
async fn the_cheapest_model_writes_each_title() {
    let mut world = World::new(HomeKind::Cloud).await;
    let glm = ModelId::from("glm-5.3");
    let kimi = ModelId::from("kimi-k3");
    world
        .backend
        .set_provider(models::provider("kimi-k3", &["glm-5.3", "kimi-k3"]));
    let titles = [
        Reply::text("Tomatoes").with_usage(7, 3),
        Reply::text("Peppers").with_usage(5, 2),
        Reply::text("Beans").with_usage(4, 1),
    ];
    let scripts = vec![answer(), answer(), answer()];
    let (running, endpoint) = start(&mut world, scripts, titles).await;
    let chats = [
        (None, "Tomatoes?", "Tomatoes"),
        (Some(kimi.clone()), "Peppers?", "Peppers"),
        (Some(glm.clone()), "Beans?", "Beans"),
    ];
    let mut made = Vec::new();
    for (model, text, title) in chats.clone() {
        let chat = new_chat_on(&mut world, text, model);
        titled(&world, chat, title).await;
        made.push(chat);
    }
    running.stop().await;

    let asides = endpoint.asides();
    let asked = asides.iter().map(|aside| &aside["model"]);
    assert_eq!(asked.collect::<Vec<_>>(), ["glm-5.3"; 3]);
    let kept = chat_records(&world)
        .into_iter()
        .map(|(title, model, _)| (title, model))
        .collect::<BTreeMap<_, _>>();
    let on = [("Tomatoes", &kimi), ("Peppers", &kimi), ("Beans", &glm)];
    for (title, model) in on {
        assert_eq!(kept[title].as_ref(), Some(model), "{title}");
    }
    // Each title's use counts in its chat's first request, at its message.
    let model = world.model();
    let counted = made
        .iter()
        .map(|chat| {
            let first = model.path(chat)[0].id;
            let used = model.usage(&first).map(|(called, used)| {
                (called.clone(), used.input_tokens, used.output_tokens)
            });
            used.collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let titled = [(7, 3), (5, 2), (4, 1)]
        .map(|(input, output)| vec![(glm.clone(), input, output)]);
    assert_eq!(counted, titled);
    assert_eq!(used(&world), BTreeMap::from([(glm, (16, 6))]));
}

/// The first TEE model titles both chats, even when a ZDR model costs
/// less and the default is a more expensive TEE model.
#[tokio::test(flavor = "multi_thread")]
async fn the_cheapest_tee_model_titles_both_levels() {
    let glm = "glm-5.3";
    let kimi = "kimi-k3";
    let default = "deepseek-v4";
    for order in [[kimi, glm, default], [glm, kimi, default]] {
        let mut world = World::new(HomeKind::Cloud).await;
        let mut provider = models::provider(default, &order);
        provider.levels = BTreeMap::from([
            (ModelId::from(kimi), PrivacyLevel::Zdr),
            (ModelId::from(glm), PrivacyLevel::Tee),
            (ModelId::from(default), PrivacyLevel::Tee),
        ]);
        world.backend.set_provider(provider);
        let titles = [Reply::text("Peppers"), Reply::text("Tomatoes")];
        let scripts = vec![answer(), answer()];
        // Resume a first turn whose chat has already returned to TEE.
        let b = new_chat_on(&mut world, "Peppers?", Some(ModelId::from(kimi)));
        recorded_title(&world, b, default, "Peppers?");
        let (running, endpoint) = start(&mut world, scripts, titles).await;
        titled(&world, b, "Peppers").await;
        let a = new_chat_on(&mut world, "Tomatoes?", None);
        titled(&world, a, "Tomatoes").await;
        world.assert_clean().await;
        running.stop().await;

        let asides = endpoint.asides();
        assert_eq!(asides.len(), 2);
        assert!(asides.iter().all(|call| call["model"] == glm));
        assert!(endpoint.requests().is_empty());
        assert_eq!(world.chat_levels(a), [Some(PrivacyLevel::Tee); 2]);
        assert_eq!(world.chat_levels(b), [Some(PrivacyLevel::Zdr); 2]);
        assert_eq!(
            world.model().chat(&b).unwrap().model,
            Some(ModelId::from(default))
        );
    }
}

/// A Free home may know the levels of models outside its one-model list.
/// Neither those models nor an unlisted default can write a title.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_tee_model_the_first_line_stays() {
    let kimi = "kimi-k3";
    for list in [&[kimi][..], &[]] {
        let mut world = World::without_computer().await;
        let mut provider = models::provider(kimi, list);
        provider.levels = BTreeMap::from([
            (ModelId::from(kimi), PrivacyLevel::Zdr),
            (ModelId::from("glm-5.3"), PrivacyLevel::Tee),
        ]);
        world.backend.set_provider(provider);
        let chat = chat_id();
        recorded_title(&world, chat, kimi, "Tomatoes?");
        let endpoint = ScriptedEndpoint::start([]).await;
        let running = world.start_tapped(&endpoint).await;
        chat_only::vouch(&running, None);
        assert_local_title(&mut world, running, endpoint, chat).await;
    }
}

/// A cloud home without a checker gets no exception for direct providers.
#[tokio::test(flavor = "multi_thread")]
async fn unchecked_cloud_keeps_the_first_line() {
    let mut world = World::new(HomeKind::Cloud).await;
    let endpoint = ScriptedEndpoint::start([]).await;
    endpoint.set_aside(test_utils::is_title);
    world.account.provider_url =
        endpoint.url().replace("127.0.0.1", "localhost");
    let chat = chat_id();
    recorded_title(&world, chat, "glm-5.3", "Tomatoes?");
    let running = start_home(&world, vec![answer()]).await;
    assert_local_title(&mut world, running, endpoint, chat).await;
}

/// Replay a completed opener so the turn won't start its own title task.
async fn held_title(
    world: &mut World,
    chat: ChatId,
    level: PrivacyLevel,
    effort: Option<Effort>,
    accept_choices: bool,
) -> (Running, ScriptedEndpoint, NodeId, JoinHandle<()>) {
    let text = "Tomatoes?";
    let new = world.new_chat(chat, text);
    world.write_as_home(vec![Body::Chat {
        chat,
        home: world.home,
        title: text.to_owned(),
        model: Some(ModelId::from("glm-5.3")),
        effort,
        level: Some(level),
        re: None,
    }]);
    world.write_node(
        chat,
        Payload::User {
            text: text.to_owned(),
            attachments: Vec::new(),
            author: new.writer,
            from: Some(new),
            tz: None,
        },
    );
    world.write_as_home(vec![Body::Ack {
        re: new,
        outcome: Outcome::Done,
        cut: false,
    }]);

    let titles = [Reply::held("Planting", " tomatoes")];
    let endpoint = title_endpoint(world, titles).await;
    let harness = Arc::new(ScriptedHarness::new(vec![]));
    let wiring = Tapped(world.wiring(harness));
    let config = world.start_config().await;
    let running = Running::start_with_choices(config, &wiring, accept_choices)
        .await
        .unwrap();
    world.read_by(&running).await;
    let first = running
        .home
        .log
        .read(|model| model.user_node(&new).unwrap());
    let task =
        tokio::spawn(title::held_title(running.home.clone(), chat, first));
    asked(world, &endpoint, 1).await;
    (running, endpoint, first, task)
}

fn request_selection(
    world: &mut World,
    chat: ChatId,
    target: &str,
) -> RecordRef {
    let context = world.model().selection_context(&chat).unwrap();
    let intent = ModelSelection {
        target: ModelTarget::Tee(ModelId::from(target)),
        selection: context.selection,
        history: context.history,
        privacy: context.privacy,
    };
    world.request(
        Some(chat),
        Request::SelectModel {
            intent: Some(intent),
        },
    )
}

/// The writer count of the title's sole usage record, on the opener.
fn title_usage(world: &World, chat: ChatId, first: NodeId) -> u64 {
    let records = test_utils::records(&world.backend, &world.account);
    let mut uses = records.into_iter().filter_map(|record| match record.body {
        Body::Usage {
            chat: of,
            node,
            model,
            usage,
        } if of == chat => {
            assert_eq!(node, first);
            assert_eq!(model, ModelId::from("glm-5.3"));
            assert_eq!((usage.input_tokens, usage.output_tokens), (100, 10));
            Some(record.n)
        }
        _ => None,
    });
    let n = uses.next().unwrap();
    assert_eq!(uses.next(), None);
    n
}

fn recorded_title(world: &World, chat: ChatId, model: &str, first: &str) {
    let mut record =
        models::old_chat(world, chat, model, Some(PrivacyLevel::Zdr));
    let Body::Chat { title, .. } = &mut record else {
        unreachable!()
    };
    *title = first.to_owned();
    world.write_as_home(vec![record]);
}

async fn assert_local_title(
    world: &mut World,
    running: Running,
    endpoint: ScriptedEndpoint,
    chat: ChatId,
) {
    let new = world.new_chat(chat_id(), "Tomatoes?\nMore");
    world.answered(new).await;
    assert!(matches!(world.outcome(new), Some(Outcome::Failed { .. })));
    let send = world.send(chat, "More");
    world.answered(send).await;
    assert!(matches!(world.outcome(send), Some(Outcome::Failed { .. })));
    world.read_by(&running).await;
    assert_no_writer(&running, chat);
    running.stop().await;

    assert!(endpoint.asides().is_empty());
    assert!(endpoint.requests().is_empty());
    assert!(used(world).is_empty());
    assert_eq!(world.model().chat(&chat).unwrap().title, "Tomatoes?");
}

/// A machine that calls its configured provider directly keeps using
/// that provider's first model, or its default when the list is empty.
#[tokio::test(flavor = "multi_thread")]
async fn a_direct_provider_keeps_its_title_requests() {
    let glm = "glm-5.3";
    let kimi = "kimi-k3";
    for (list, expected) in [(&[kimi, glm][..], kimi), (&[][..], glm)] {
        let mut world = World::new(HomeKind::Machine).await;
        world.backend.set_provider(models::provider(glm, list));
        let old = chat_id();
        let tee = Some(PrivacyLevel::Tee);
        world.write_as_home(vec![models::old_chat(&world, old, glm, tee)]);
        let titles = [Reply::text("Tomatoes")];
        let (running, endpoint) =
            start(&mut world, vec![answer()], titles).await;
        let chat = new_chat_on(&mut world, "Tomatoes?", None);
        titled(&world, chat, "Tomatoes").await;
        // The same route cannot title a chat that began in a TEE.
        assert_no_writer(&running, old);
        running.stop().await;

        let unchecked = Some(PrivacyLevel::Unchecked);
        assert_eq!(world.chat_levels(chat), [unchecked; 2]);
        let asides = endpoint.asides();
        assert_eq!(asides.len(), 1);
        assert_eq!(asides[0]["model"], expected);
        assert!(endpoint.requests().is_empty());
    }
}

/// Check the decision synchronously so a slow request cannot pass unnoticed.
fn assert_no_writer(running: &Running, chat: ChatId) {
    let home = &running.home;
    home.log.read(|model| {
        let found = model.chat(&chat).unwrap();
        assert_eq!(title::writer(&Rules::of(home), model, found), None);
    });
}

/// [`TestWiring`], whose tap calls the provider its start names, which
/// answers what the home asks of the model aside from turns.
struct Tapped(TestWiring);

#[async_trait]
impl Wiring for Tapped {
    fn connect(&self, url: &str) -> Connect {
        RealWiring::default().connect(url)
    }

    async fn walls(
        &self,
        state_dir: &Path,
        proxy: Option<&Path>,
    ) -> anyhow::Result<Walls> {
        self.0.walls(state_dir, proxy).await
    }

    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
        site: &Site,
        bots: bool,
    ) -> Arc<dyn Agent> {
        self.0.harness(tap, tools, site, bots)
    }

    fn computer(&self, site: &Site) -> (Arc<dyn Computer>, Option<Watch>) {
        self.0.computer(site)
    }
}

/// Starts the home, whose turns play `scripts`, and whose tap calls
/// an endpoint that answers its title requests with `titles`.
async fn start(
    world: &mut World,
    scripts: Vec<Vec<Step>>,
    titles: impl IntoIterator<Item = Reply>,
) -> (Running, ScriptedEndpoint) {
    let endpoint = title_endpoint(world, titles).await;
    (start_home(world, scripts).await, endpoint)
}

/// Gives this home a loopback provider with separate scripts for titles.
async fn title_endpoint(
    world: &mut World,
    titles: impl IntoIterator<Item = Reply>,
) -> ScriptedEndpoint {
    let endpoint = ScriptedEndpoint::start([]).await;
    endpoint.set_aside(test_utils::is_title);
    endpoint.push_aside(titles);
    world.account.provider_url = endpoint.url().to_owned();
    if matches!(world.kind, HomeKind::Machine) {
        world.account.write_state_dir(
            world.dir.path(),
            &world.backend.url,
            world.home,
        );
    }
    endpoint
}

async fn start_home(world: &World, scripts: Vec<Vec<Step>>) -> Running {
    let harness = Arc::new(ScriptedHarness::new(scripts));
    let wiring = Tapped(world.wiring(harness));
    let start = world.start_config().await;
    Running::start(start, &wiring).await.unwrap()
}

/// Creates a chat on `model`, or on none, whose first message is `text`.
fn new_chat_on(
    world: &mut World,
    text: &str,
    model: Option<ModelId>,
) -> ChatId {
    let chat = chat_id();
    let request = Request::NewChat {
        chat,
        text: text.to_owned(),
        attachments: Vec::new(),
        model,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    world.request(None, request);
    chat
}

/// The input and output tokens the home reported, by model.
fn used(world: &World) -> BTreeMap<ModelId, (u64, u64)> {
    let mut used = BTreeMap::<ModelId, (u64, u64)>::new();
    for report in world.backend.usage() {
        for (model, usage) in report.models {
            let sum = used.entry(model).or_default();
            sum.0 += usage.input_tokens;
            sum.1 += usage.output_tokens;
        }
    }
    used
}

/// A turn that answers the first message.
fn answer() -> Vec<Step> {
    vec![say(ANSWER)]
}

/// Renames `chat` to `title`, as a person does, and waits for the answer.
async fn rename(world: &mut World, chat: ChatId, title: &str) {
    let title = title.to_owned();
    let rename = world.request(Some(chat), Request::Rename { title });
    world.answered(rename).await;
}

/// Waits until the model has been asked for `n` titles.
async fn asked(world: &World, endpoint: &ScriptedEndpoint, n: usize) {
    world
        .until(&format!("{n} title requests"), |_| {
            (endpoint.asides().len() == n).then_some(())
        })
        .await;
}

/// Waits until `chat`'s title is `title`.
async fn titled(world: &World, chat: ChatId, title: &str) {
    world
        .until(&format!("the title {title:?}"), |model| {
            (model.chat(&chat)?.title == title).then_some(())
        })
        .await;
}

/// The log's `chat` records: each one's title, model and the request it
/// answers.
fn chat_records(
    world: &World,
) -> Vec<(String, Option<ModelId>, Option<RecordRef>)> {
    let records = test_utils::records(&world.backend, &world.account);
    records
        .into_iter()
        .filter_map(|record| match record.body {
            Body::Chat {
                title, model, re, ..
            } => Some((title, model, re)),
            _ => None,
        })
        .collect()
}
