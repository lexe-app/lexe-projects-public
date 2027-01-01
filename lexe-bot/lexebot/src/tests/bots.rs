//! Bots: chats made bots, and the routines in them.

use std::{collections::HashSet, iter};

use lexe_bot_agent::{harness::RunOf, test_utils::endpoint::Reply};
use lexe_bot_core::{
    ghost::{Ghost, GhostColor, GhostShape},
    ids::{Effort, RoutineId, WriterId},
    log::{Body, HomeKind, Outcome, OwnChat, Request, Routine, Schedule},
};
use serde_json::{Map, json};

use super::{
    efforts::effort_setting,
    memory::{last, system},
    refusals::{ack, refused},
    routines::{
        ask_settings, auto_settings, chat_starting, daily_far_off, ended,
        routine, routine_records,
    },
    *,
};
use crate::time;

/// Asks the home to make `chat` a bot drawn as `ghost`, or with `None` a
/// chat again, and with `name` to rename it.
fn set_bot(
    world: &mut World,
    chat: ChatId,
    name: Option<&str>,
    ghost: Option<Ghost>,
) -> RecordRef {
    let (name, pin) = (name.map(str::to_owned), None);
    world.request(Some(chat), Request::SetBot { name, ghost, pin })
}

/// A daily schedule at 09:00 UTC.
fn daily() -> Schedule {
    Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "UTC".to_owned(),
    }
}

/// A `set_bot` makes a chat a bot and renames it, answered by an ack
/// alone. One that pins the bot keeps its ghost, one that changes the
/// ghost alone keeps the title and the pin, and one whose name cleans to
/// nothing is refused. One with no ghost makes the bot a chat again, which
/// keeps its title, and deletes its routines.
#[tokio::test(flavor = "multi_thread")]
async fn set_bot_names_and_ends_a_bot() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    world.device.write(&world.backend, effort_setting("high"));
    let (running, _) = world.start(vec![vec![say("Hi")]]).await;
    let chat = chat_id();
    world.new_chat(chat, "Hello");
    world.path_is(chat, &["user: Hello", "assistant: Hi"]).await;
    ended(&world, chat).await;

    let sky = Ghost::new(GhostColor::Sky, GhostShape::Tall);
    let made = set_bot(&mut world, chat, Some("Shopper"), Some(sky.clone()));
    world.answered(made).await;
    let model = world.model();
    let renamed = model.chat(&chat).unwrap();
    assert_eq!(renamed.title, "Shopper");
    assert_eq!(renamed.effort, Some(Effort::from("high")));
    assert_eq!(model.bot(&chat).map(|bot| &bot.ghost), Some(&sky));
    assert_eq!(ack(&world, made), Some(Outcome::Done));

    let pin = Request::SetBot {
        name: None,
        ghost: Some(sky),
        pin: Some(true),
    };
    let pinned = world.request(Some(chat), pin);
    let pink = Ghost::new(GhostColor::Pink, GhostShape::Tall);
    let changed = set_bot(&mut world, chat, None, Some(pink.clone()));
    let empty = set_bot(&mut world, chat, Some(" \n"), None);
    for re in [pinned, changed, empty] {
        world.answered(re).await;
    }
    assert!(refused(&world, empty));
    let model = world.model();
    assert_eq!(model.chat(&chat).unwrap().title, "Shopper");
    let bot = model.bot(&chat).map(|bot| (&bot.ghost, bot.pin.is_some()));
    assert_eq!(bot, Some((&pink, true)));

    let checks = Routine {
        chat: Some(chat),
        ..routine(home, daily(), "Check the prices")
    };
    let re = world.request(None, Request::Routine(checks.clone()));
    world.answered(re).await;
    let ended = set_bot(&mut world, chat, None, None);
    world.answered(ended).await;
    let model = world.model();
    assert_eq!(model.bot(&chat), None);
    assert_eq!(model.chat(&chat).unwrap().title, "Shopper");
    assert!(model.routine(&checks.id).is_none());
    running.stop().await;
    world.assert_clean().await;
}

/// A `set_bot` of the chat that a pending `new_chat` creates, as "New bot"
/// sends them, waits for the chat, then makes it a bot.
#[tokio::test(flavor = "multi_thread")]
async fn set_bot_on_a_requested_chat_waits() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    world.new_chat(chat, "Watch the prices");
    let lime = Ghost::new(GhostColor::Lime, GhostShape::Round);
    let made = set_bot(&mut world, chat, Some("Shopper"), Some(lime.clone()));

    let (running, _) = world.start(vec![vec![say("On it")]]).await;
    world.answered(made).await;
    world
        .path_is(chat, &["user: Watch the prices", "assistant: On it"])
        .await;
    ended(&world, chat).await;
    let model = world.model();
    assert_eq!(model.chat(&chat).unwrap().title, "Shopper");
    assert_eq!(model.bot(&chat).map(|bot| &bot.ghost), Some(&lime));
    assert_eq!(ack(&world, made), Some(Outcome::Done));
    running.stop().await;
    world.assert_clean().await;
}

/// At the update, a routine that repeats in a chat makes it a bot (rule A):
/// a chat with one named routine takes its name, and one whose routine has
/// no name, or that has two, keeps its own. Each bot gets a ghost of its
/// own, and no routine moves. A one-off that ran is deleted (rule D), its
/// chat left a chat, and one still to run stays where it is. With bots off,
/// none of this happens.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_in_a_chat_makes_it_a_bot() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let scripts = iter::repeat_n(vec![say("Sure")], 4).collect();
    let (running, _) = world.start(scripts).await;
    let chats = [
        (chat_id(), "Plants"),
        (chat_id(), "Trips"),
        (chat_id(), "Notes"),
    ];
    for (chat, text) in chats {
        world.new_chat(chat, text);
        let asked = format!("user: {text}");
        world.path_is(chat, &[&asked, "assistant: Sure"]).await;
        ended(&world, chat).await;
    }
    let [(plants, _), (trips, _), (notes, _)] = chats;
    let posting = |chat, name: Option<&str>, prompt| Routine {
        name: name.map(str::to_owned),
        chat: Some(chat),
        ..routine(home, daily_far_off(), prompt)
    };
    let repeating = [
        posting(plants, Some("Water the plants"), "Water the plants"),
        posting(trips, None, "Find flights"),
        posting(notes, Some("Sum up"), "Sum up the notes"),
        posting(notes, Some("Tidy up"), "Tidy the notes"),
    ];
    let done = routine(home, Schedule::At { at: time::now_ms() }, "Call Ana");
    let at = time::now_ms() + 3_600_000;
    let ahead = Routine {
        chat: Some(trips),
        ..routine(home, Schedule::At { at }, "Pack")
    };
    for routine in repeating.iter().chain([&done, &ahead]) {
        let re = world.request(None, Request::Routine(routine.clone()));
        world.answered(re).await;
    }
    let called = world
        .until("the one-off's run", |model| {
            chat_starting(model, "Call Ana")
        })
        .await;
    ended(&world, called).await;
    running.stop().await;
    let before = world.model();
    assert_eq!(before.bots().count(), 0);
    assert!(before.routine(&done.id).is_some());

    world.backend.set_bots(true);
    let (running, _) = world.start(Vec::new()).await;
    world
        .until("the bots", |model| {
            let moved = model.bots().count() == 3;
            (moved && model.routine(&done.id).is_none()).then_some(())
        })
        .await;
    running.stop().await;
    let model = world.model();
    let title = |model: &Model, chat| model.chat(&chat).unwrap().title.clone();
    assert_eq!(title(&model, plants), "Water the plants");
    for chat in [trips, notes] {
        assert_eq!(title(&model, chat), title(&before, chat));
    }
    let ghosts = model.bots().map(|bot| &bot.ghost).collect::<HashSet<_>>();
    assert_eq!(ghosts.len(), 3);
    assert_eq!(model.bot(&called), None);
    for routine in repeating.iter().chain([&ahead]) {
        assert_eq!(model.routine(&routine.id), Some(routine));
        assert_eq!(routine_records(&world, routine.id), 1);
    }
    world.assert_clean().await;
}

/// A one-off that ran stays while its run's turn runs, so the turn notes
/// it by name, and is deleted once the turn ended (rule D).
#[tokio::test(flavor = "multi_thread")]
async fn a_one_off_stays_until_its_run_ends() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    let home = world.home;
    auto_settings(&mut world);
    let script = vec![say("Calling"), Step::Wait];
    let (running, harness) = world.start(vec![script]).await;
    let call = Routine {
        name: Some("Call Ana".to_owned()),
        ..routine(home, Schedule::At { at: time::now_ms() }, "Call Ana")
    };
    let re = world.request(None, Request::Routine(call.clone()));
    world.answered(re).await;
    let chat = world
        .until("the run's chat", |model| chat_starting(model, "Call Ana"))
        .await;
    let calling = ["user: Call Ana", "assistant: Calling"];
    world.path_is(chat, &calling).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(world.model().routine(&call.id).is_some());
    let named = RunOf::Routine {
        name: call.name.clone(),
    };
    let turns = harness.turns();
    let runs = turns[0].runs.values().cloned().collect::<Vec<_>>();
    assert_eq!(runs, [named]);

    running.home.stop(chat, None);
    world
        .until("the one-off's delete", |model| {
            model.routine(&call.id).is_none().then_some(())
        })
        .await;
    running.stop().await;
    world.assert_clean().await;
}

/// At the update, routines that repeat in no chat move into bots of their
/// own (rule C): one that ran into its latest run's chat, which takes its
/// name and keeps its effort, and one that never ran into a new chat titled
/// by its prompt, at the account's effort. A restart then writes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_routine_moves_to_its_last_runs_chat() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let news = Routine {
        name: Some("Morning news".to_owned()),
        ..routine(home, daily_far_off(), "Read me the news")
    };
    let week = routine(home, daily_far_off(), "Sum up my week");
    world.choose_effort("high");
    let (running, _) = world.start(vec![vec![say("Here it is")]]).await;
    for routine in [&news, &week] {
        let re = world.request(None, Request::Routine(routine.clone()));
        world.answered(re).await;
    }
    let re = world.request(None, Request::RunRoutine { routine: news.id });
    world.answered(re).await;
    let ran = world
        .until("the run's chat", |model| {
            chat_starting(model, "Read me the news")
        })
        .await;
    ended(&world, ran).await;
    running.stop().await;

    world.choose_effort("max");
    world.backend.set_bots(true);
    let (running, _) = world.start(Vec::new()).await;
    world
        .until("the bots", |model| {
            (model.bots().count() == 2).then_some(())
        })
        .await;
    running.stop().await;
    let model = world.model();
    assert_eq!(model.routine(&news.id).unwrap().chat, Some(ran));
    let effort = |chat| model.chat(&chat).unwrap().effort.clone();
    assert_eq!(model.chat(&ran).unwrap().title, "Morning news");
    assert_eq!(effort(ran), Some(Effort::from("high")));
    let made = model.routine(&week.id).unwrap().chat.unwrap();
    assert_ne!(made, ran);
    assert_eq!(model.chat(&made).unwrap().title, "Sum up my week");
    assert_eq!(effort(made), Some(Effort::from("max")));
    assert!(model.path(&made).is_empty());

    let records = world.backend.log().len();
    let (running, _) = world.start(Vec::new()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    running.stop().await;
    assert_eq!(world.backend.log().len(), records);
    world.assert_clean().await;
}

/// A move into a bot of its own (rule C), for a routine that never ran and
/// for one that ran, is one append of its `chat`, `bot` and `routine`
/// records, in order, which the model takes. The gate holds any append that
/// would take two records more, so a move split across appends would land
/// its first part while the gate holds the rest.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_lands_in_one_append() {
    for runs in [false, true] {
        let mut world = World::new(HomeKind::Cloud).await;
        let home = world.home;
        auto_settings(&mut world);
        let news = Routine {
            name: Some("Morning news".to_owned()),
            ..routine(home, daily_far_off(), "Read me the news")
        };
        let (running, _) = world.start(vec![vec![say("Here it is")]]).await;
        let re = world.request(None, Request::Routine(news.clone()));
        world.answered(re).await;
        if runs {
            let run = Request::RunRoutine { routine: news.id };
            let re = world.request(None, run);
            world.answered(re).await;
            let ran = world
                .until("the run's chat", |model| {
                    chat_starting(model, "Read me the news")
                })
                .await;
            ended(&world, ran).await;
        }
        running.stop().await;

        let at = world.backend.log().len();
        world.backend.hold_after(world.backend.appended() + 2);
        world.backend.set_bots(true);
        let (running, _) = world.start(Vec::new()).await;
        world.backend.wait_held().await;
        assert_eq!(world.backend.log().len(), at);
        world.backend.release();
        let bot = world
            .until("the move", |model| model.routine(&news.id)?.chat)
            .await;
        running.stop().await;

        let records = test_utils::records(&world.backend, &world.account);
        let moved = records[at..]
            .iter()
            .map(|record| &record.body)
            .collect::<Vec<_>>();
        let whole = match moved.as_slice() {
            [
                Body::Chat { chat, .. },
                Body::Bot { chat: of, .. },
                Body::Routine { routine, .. },
            ] => *chat == bot && *of == bot && routine.chat == Some(bot),
            _ => false,
        };
        assert!(whole, "{moved:#?}");
        world.assert_clean().await;
    }
}

/// With bots on, a routine that is to have its own chat goes into a bot as
/// any other that names no chat (rule C), called as the routine is. Its run
/// posts there and makes no chat.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_that_asks_for_its_own_chat_gets_a_bot() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    auto_settings(&mut world);
    let (running, _) = world.start(vec![vec![say("Watered")]]).await;
    let daily = Routine {
        name: Some("Gardener".to_owned()),
        own_chat: Some(Box::new(OwnChat {
            name: Some("Plants".to_owned()),
            rest: Map::new(),
        })),
        ..routine(world.home, daily_far_off(), "Water the plants")
    };
    let re = world.request(None, Request::Routine(daily.clone()));
    world.answered(re).await;
    let bot = world.model().routine(&daily.id).unwrap().chat.unwrap();
    let re = world.request(None, Request::RunRoutine { routine: daily.id });
    world.answered(re).await;
    world
        .path_is(bot, &["user: Water the plants", "assistant: Watered"])
        .await;
    ended(&world, bot).await;
    running.stop().await;

    let model = world.model();
    assert_eq!(model.chat(&bot).unwrap().title, "Gardener");
    assert!(model.bot(&bot).is_some());
    assert_eq!(model.chats().count(), 1);
    assert_eq!(routine_records(&world, daily.id), 1);
    world.assert_clean().await;
}

/// With bots on, a routine made in no chat gets a bot of its own in the
/// same append. Once its bot is deleted, the home deletes it (rule B), and
/// runs it nowhere else.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_of_a_deleted_bot_is_deleted() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    let home = world.home;
    let (running, _) = world.start(Vec::new()).await;
    let daily = routine(home, daily_far_off(), "Check the prices");
    let re = world.request(None, Request::Routine(daily.clone()));
    world.answered(re).await;
    let model = world.model();
    let bot = model.routine(&daily.id).unwrap().chat.unwrap();
    assert!(model.bot(&bot).is_some());
    assert_eq!(model.chat(&bot).unwrap().title, "Check the prices");

    world
        .device
        .write(&world.backend, Body::Delete { chat: bot });
    world
        .until("the routine's delete", |model| {
            model.routine(&daily.id).is_none().then_some(())
        })
        .await;
    running.stop().await;
    assert_eq!(world.model().chats().count(), 0);
    world.assert_clean().await;
}

/// A one-off due in a bot that was deleted while its home was down. The
/// home, started again, deletes it with the bot's other routine (rule B),
/// and runs it nowhere.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_bots_one_off_never_runs() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    let home = world.home;
    let (running, _) = world.start(Vec::new()).await;
    let (daily, bot) = bot_of(&mut world, "Prices", "Check the prices").await;
    running.stop().await;

    let call = Routine {
        chat: Some(bot),
        ..routine(home, Schedule::At { at: time::now_ms() }, "Call Ana")
    };
    let saved = Body::Routine {
        routine: call.clone(),
        re: None,
    };
    world.write_as_home(vec![saved]);
    world
        .device
        .write(&world.backend, Body::Delete { chat: bot });

    let (running, _) = world.start(Vec::new()).await;
    world
        .until("the routines' deletes", |model| {
            let deleted = [&daily, &call]
                .iter()
                .all(|routine| model.routine(&routine.id).is_none());
            deleted.then_some(())
        })
        .await;
    running.stop().await;
    assert_eq!(world.model().chats().count(), 0);
    world.assert_clean().await;
}

/// With bots on, a one-off due in a chat that was never a bot, deleted
/// while its home was down. The home, started again, runs it once in a new
/// chat, and deletes it once the run's turn ended (rule D).
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_chats_one_off_runs_in_a_new_chat() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    let home = world.home;
    auto_settings(&mut world);
    let (running, _) = world.start(vec![vec![say("Noted")]]).await;
    let chat = chat_id();
    world.new_chat(chat, "Notes");
    world
        .path_is(chat, &["user: Notes", "assistant: Noted"])
        .await;
    ended(&world, chat).await;
    running.stop().await;

    let sum = Routine {
        chat: Some(chat),
        ..routine(home, Schedule::At { at: time::now_ms() }, "Sum up")
    };
    let saved = Body::Routine {
        routine: sum.clone(),
        re: None,
    };
    world.write_as_home(vec![saved]);
    world.device.write(&world.backend, Body::Delete { chat });

    let (running, _) = world.start(vec![vec![say("Done")]]).await;
    let ran = world
        .until("the run's chat", |model| chat_starting(model, "Sum up"))
        .await;
    world
        .path_is(ran, &["user: Sum up", "assistant: Done"])
        .await;
    ended(&world, ran).await;
    world
        .until("the one-off's delete", |model| {
            model.routine(&sum.id).is_none().then_some(())
        })
        .await;
    running.stop().await;
    let chats = world.model().chats().map(|c| c.id).collect::<Vec<_>>();
    assert_eq!(chats, [ran]);
    world.assert_clean().await;
}

/// A bot deleted while its routine runs ends the run, whether the run's
/// turn is running or its request waits behind the person's turn: the
/// home answers neither, writes nothing more in the chat, and deletes the
/// routine (rule B).
#[tokio::test(flavor = "multi_thread")]
async fn a_bot_deleted_mid_run_ends_the_run() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    auto_settings(&mut world);
    let home = world.home;
    let busy = || vec![say("Busy"), Step::Wait];
    let (running, _) = world.start(vec![busy(), busy()]).await;
    let (prices, running_bot) =
        bot_of(&mut world, "Prices", "Check the prices").await;
    let (stock, waiting_bot) =
        bot_of(&mut world, "Stock", "Check the stock").await;

    let re = world.request(None, Request::RunRoutine { routine: prices.id });
    world.answered(re).await;
    let ran = ["user: Check the prices", "assistant: Busy"];
    world.path_is(running_bot, &ran).await;
    world.send(waiting_bot, "How is the stock?");
    let asked = ["user: How is the stock?", "assistant: Busy"];
    world.path_is(waiting_bot, &asked).await;
    let re = world.request(None, Request::RunRoutine { routine: stock.id });
    world.answered(re).await;
    world
        .until("the waiting run", |model| {
            let mut waiting = model
                .pending(&home)
                .filter(|pending| pending.chat == Some(waiting_bot));
            waiting.any(|pending| pending.run.is_some()).then_some(())
        })
        .await;

    let deleted_at = world.backend.log().len();
    for chat in [running_bot, waiting_bot] {
        world.device.write(&world.backend, Body::Delete { chat });
    }
    world
        .until("the routines' deletes", |model| {
            let ids = [prices.id, stock.id];
            let gone = ids.iter().all(|id| model.routine(id).is_none());
            let idle = model.pending(&home).next().is_none();
            (gone && idle).then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    running.stop().await;
    let records = test_utils::records(&world.backend, &world.account);
    let written = records[deleted_at..]
        .iter()
        .filter(|record| record.writer == WriterId::from(home))
        .map(|record| &record.body)
        .collect::<Vec<_>>();
    let deleted = |body: &&Body| match body {
        Body::Routine { routine, .. } => routine.deleted,
        _ => false,
    };
    let two_deletes = written.len() == 2 && written.iter().all(deleted);
    assert!(two_deletes, "{written:#?}");
    world.assert_clean().await;
}

/// With bots on, a routine run by hand posts in its bot, and a change from
/// a client older than bots, which names no chat, keeps it there.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_clients_chatless_edit_keeps_the_bot() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    auto_settings(&mut world);
    let home = world.home;
    let (running, _) = world.start(vec![vec![say("Prices are up")]]).await;
    let daily = Routine {
        name: Some("Shopper".to_owned()),
        ..routine(home, daily_far_off(), "Check the prices")
    };
    let re = world.request(None, Request::Routine(daily.clone()));
    world.answered(re).await;
    let bot = world.model().routine(&daily.id).unwrap().chat.unwrap();
    assert_eq!(world.model().chat(&bot).unwrap().title, "Shopper");

    let re = world.request(None, Request::RunRoutine { routine: daily.id });
    world.answered(re).await;
    let ran = ["user: Check the prices", "assistant: Prices are up"];
    world.path_is(bot, &ran).await;
    ended(&world, bot).await;

    let edited = Routine {
        prompt: "Check the prices twice".to_owned(),
        ..daily.clone()
    };
    let re = world.request(None, Request::Routine(edited.clone()));
    world.answered(re).await;
    running.stop().await;
    let model = world.model();
    let kept = Routine {
        chat: Some(bot),
        ..edited
    };
    assert_eq!(model.routine(&daily.id), Some(&kept));
    assert_eq!(model.chats().count(), 1);
    assert_eq!(model.bots().count(), 1);
    world.assert_clean().await;
}

/// A move into a bot keeps an occurrence that came due before it: a routine
/// that runs each hour, last changed two hours ago while its home was
/// down, runs that occurrence at once in its new bot.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_keeps_a_missed_occurrence() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    auto_settings(&mut world);
    let home = world.home;
    let hourly = Schedule::Cron {
        expr: "0 * * * *".to_owned(),
        tz: "UTC".to_owned(),
    };
    let hourly = routine(home, hourly, "Check the prices");
    let (account, backend) = (&world.account, &world.backend);
    let mut writer = Device::as_home_after(account, home, world.kind, backend);
    let body = Body::Routine {
        routine: hourly.clone(),
        re: None,
    };
    writer.write_at(backend, body, time::now_ms() - 2 * 3_600_000);

    let started = time::now_ms();
    let (running, _) = world.start(vec![vec![say("Prices are up")]]).await;
    let bot = world
        .until("the bot", |model| model.routine(&hourly.id)?.chat)
        .await;
    let ran = ["user: Check the prices", "assistant: Prices are up"];
    world.path_is(bot, &ran).await;
    ended(&world, bot).await;
    running.stop().await;
    let ran = world.model().last_run(&hourly.id).unwrap();
    assert!(ran <= started, "{ran} is after {started}");
    world.assert_clean().await;
}

/// The rest of the first line of a chat's path, as `path` shows it, that
/// starts with `start`, such as `"result c1: "`.
fn after<'a>(shown: &'a [String], start: &str) -> &'a str {
    let found = shown.iter().find_map(|line| line.strip_prefix(start));
    found.unwrap_or_else(|| panic!("No {start:?} in {shown:?}"))
}

/// Waits until `chat`'s path ends with the assistant's `last` words and the
/// chat's turn has ended, and returns the path. A stop before the turn's
/// ack leaves the turn for the next start to end.
async fn answered_with(world: &World, chat: ChatId, last: &str) -> Vec<String> {
    let last = format!("assistant: {last}");
    world
        .until(&last, |model| {
            let shown = path(model, &chat);
            (!model.running(&chat) && *shown.last()? == last).then_some(shown)
        })
        .await
}

/// With bots on, a person's routine that repeats, made by hand in no chat,
/// which gets a bot of its own named after it.
async fn bot_of(
    world: &mut World,
    name: &str,
    prompt: &str,
) -> (Routine, ChatId) {
    let daily = Routine {
        name: Some(name.to_owned()),
        ..routine(world.home, daily_far_off(), prompt)
    };
    let re = world.request(None, Request::Routine(daily.clone()));
    world.answered(re).await;
    let bot = world.model().routine(&daily.id).unwrap().chat.unwrap();
    (daily, bot)
}

/// With bots on, `create_routine` posts in this chat. A one-off leaves the
/// chat as it is. A routine that repeats makes it a bot named `bot_name`,
/// and the next one joins that bot.
#[tokio::test(flavor = "multi_thread")]
async fn create_routine_makes_this_chat_a_bot() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    auto_settings(&mut world);
    let once = r#"{"prompt": "Call Ana", "name": "Call", "bot_name": "Ana",
                   "at": "2030-01-01T09:00:00Z"}"#;
    let daily = r#"{"prompt": "Check the prices", "name": "Prices",
                    "bot_name": "Shopper", "cron": "0 9 * * *"}"#;
    let weekly = r#"{"prompt": "Sum up the week", "name": "Week",
                     "cron": "0 9 * * 1"}"#;
    let replies = [
        Reply::calls("", &[("c1", "create_routine", once)]),
        Reply::calls("", &[("c2", "create_routine", daily)]),
        Reply::calls("", &[("c3", "create_routine", weekly)]),
        Reply::text("Done"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    world.new_chat(chat, "Watch the prices");
    let shown = answered_with(&world, chat, "Done").await;
    running.stop().await;

    let once = after(&shown, "result c1: ");
    assert!(once.ends_with(". It will post in this chat."), "{once}");
    let made = after(&shown, "result c2: ");
    let told = ". This chat is now the bot \"Shopper\", where each run posts.";
    assert!(made.contains(told), "{made}");
    let joined = after(&shown, "result c3: ");
    let posts = ". It posts in this bot, \"Shopper\".";
    assert!(joined.ends_with(posts), "{joined}");
    let model = world.model();
    assert_eq!(model.chat(&chat).unwrap().title, "Shopper");
    assert_eq!(model.bots().count(), 1);
    assert!(model.bot(&chat).is_some());
    assert_eq!(model.routines().count(), 3);
    assert!(model.routines().all(|routine| routine.chat == Some(chat)));
    world.assert_clean().await;
}

/// `end_bot` makes this chat a chat again and deletes its routines, but
/// not in a routine's run, which nobody attends.
#[tokio::test(flavor = "multi_thread")]
async fn end_bot_is_refused_unattended() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    auto_settings(&mut world);
    let replies = [
        Reply::calls("", &[("c1", "end_bot", "{}")]),
        Reply::text("Still a bot"),
        Reply::calls("", &[("c2", "end_bot", "{}")]),
        Reply::text("A chat again"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let (daily, bot) = bot_of(&mut world, "Shopper", "Check the prices").await;
    let re = world.request(None, Request::RunRoutine { routine: daily.id });
    world.answered(re).await;
    answered_with(&world, bot, "Still a bot").await;
    assert!(world.model().bot(&bot).is_some());

    world.send(bot, "Make this a chat again");
    let shown = answered_with(&world, bot, "A chat again").await;
    running.stop().await;
    let refused = after(&shown, "error c1: ");
    assert!(refused.contains("Only the person"), "{refused}");
    let again = "This chat is a chat again; 1 routine was deleted.";
    assert_eq!(after(&shown, "result c2: "), again);
    let model = world.model();
    assert_eq!(model.bot(&bot), None);
    assert!(model.routine(&daily.id).is_none());
    world.assert_clean().await;
}

/// In `ask` mode, `end_bot` waits for the person's approval.
#[tokio::test(flavor = "multi_thread")]
async fn end_bot_is_gated_in_ask() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    ask_settings(&mut world);
    let replies = [Reply::calls("", &[("c1", "end_bot", "{}")])];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let (_, bot) = bot_of(&mut world, "Shopper", "Check the prices").await;
    world.send(bot, "Make this a chat again");
    let gated = [
        "user: Make this a chat again",
        "assistant: ",
        "call c1 (gated)",
    ];
    world.path_is(bot, &gated).await;
    assert!(world.model().bot(&bot).is_some());
    running.stop().await;
}

/// Deleting the last routine of the bot a person is in has the model offer,
/// once, to make the chat a chat again. Deleting one of two doesn't.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_the_last_routine_offers_once() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    auto_settings(&mut world);
    let home = world.home;
    let (running, _) = world.start(Vec::new()).await;
    let (first, bot) = bot_of(&mut world, "Shopper", "Check the prices").await;
    let second = Routine {
        chat: Some(bot),
        ..routine(home, daily_far_off(), "Check the stock")
    };
    let re = world.request(None, Request::Routine(second.clone()));
    world.answered(re).await;
    running.stop().await;

    let delete = |id: RoutineId| json!({ "id": id }).to_string();
    let (first_id, second_id) = (delete(first.id), delete(second.id));
    let replies = [
        Reply::calls("", &[("c1", "delete_routine", &first_id)]),
        Reply::calls("", &[("c2", "delete_routine", &second_id)]),
        Reply::text("Both gone"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    world.send(bot, "Stop both");
    let shown = answered_with(&world, bot, "Both gone").await;
    running.stop().await;
    let deleted = format!("Deleted routine {}", first.id);
    assert_eq!(after(&shown, "result c1: "), deleted);
    let offer = after(&shown, "result c2: ");
    assert!(
        offer.contains("That was Shopper's last routine."),
        "{offer}"
    );
    assert!(world.model().bot(&bot).is_some());
    world.assert_clean().await;
}

/// A run's message ends with a note that names its routine, and once the
/// routine is deleted, says so. A bot's turns end their system prompt with
/// a `<bot>` section: its name and its routines.
#[tokio::test(flavor = "multi_thread")]
async fn a_runs_message_names_its_routine() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    auto_settings(&mut world);
    let replies = ["Checked", "You're welcome"].map(Reply::text);
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let (daily, bot) = bot_of(&mut world, "Prices", "Check the prices").await;
    let re = world.request(None, Request::RunRoutine { routine: daily.id });
    world.answered(re).await;
    answered_with(&world, bot, "Checked").await;

    let deleted = Routine {
        deleted: true,
        ..daily.clone()
    };
    let re = world.request(None, Request::Routine(deleted));
    world.answered(re).await;
    world.send(bot, "Thanks");
    answered_with(&world, bot, "You're welcome").await;
    running.stop().await;

    let requests = endpoint.requests();
    let Schedule::Cron { expr, .. } = &*daily.schedule else {
        unreachable!("A daily routine runs by cron");
    };
    let is_bot = "This chat is the bot \"Prices\", which the person keeps \
                  and comes back to by name.";
    let section = format!(
        "<bot>\n{is_bot} Its routines post here: \"Prices\" ({expr}, \
         UTC).\n</bot>"
    );
    assert!(system(&requests[0]).ends_with(&section));
    let ran = last(&requests[0]);
    assert!(ran.starts_with("Check the prices"), "{ran}");
    let named = "\n\n[Sent by the routine \"Prices\", ";
    assert!(ran.contains(named), "{ran}");
    let not_written = "; the person didn't write it just now]";
    assert!(ran.ends_with(not_written), "{ran}");
    assert!(!ran.contains(OPENING_REMINDER));

    let none = format!("<bot>\n{is_bot} It has no routines now.\n</bot>");
    assert!(system(&requests[1]).ends_with(&none));
    let ran = requests[1]["messages"][1]["content"].as_str().unwrap();
    let gone = "\n\n[Sent by a routine since deleted, ";
    assert!(ran.contains(gone) && ran.ends_with(not_written), "{ran}");
    assert!(!ran.contains(OPENING_REMINDER));
    assert!(last(&requests[1]).contains(OPENING_REMINDER));
    world.assert_clean().await;
}
