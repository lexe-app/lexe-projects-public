//! Bots: chats made bots, and the routines in them.

use std::{collections::HashSet, iter};

use lexe_bot_core::{
    ghost::{Ghost, GhostColor, GhostShape},
    log::{Body, HomeKind, Outcome, Request, Routine, Schedule},
};

use super::{
    refusals::{ack, refused},
    routines::{
        auto_settings, chat_starting, daily_far_off, ended, routine,
        routine_records,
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
    let name = name.map(str::to_owned);
    world.request(Some(chat), Request::SetBot { name, ghost })
}

/// A daily schedule at 09:00 UTC.
fn daily() -> Schedule {
    Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "UTC".to_owned(),
    }
}

/// A `set_bot` makes a chat a bot and renames it, answered by an ack
/// alone. One that changes the ghost alone keeps the title, and one whose
/// name cleans to nothing is refused. One with no ghost makes the bot a
/// chat again, which keeps its title, and deletes its routines.
#[tokio::test(flavor = "multi_thread")]
async fn set_bot_names_and_ends_a_bot() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    let (running, _) = world.start(vec![vec![say("Hi")]]).await;
    let chat = chat_id();
    world.new_chat(chat, "Hello");
    world.path_is(chat, &["user: Hello", "assistant: Hi"]).await;

    let sky = Ghost::new(GhostColor::Sky, GhostShape::Tall);
    let made = set_bot(&mut world, chat, Some("Shopper"), Some(sky.clone()));
    world.answered(made).await;
    let model = world.model();
    assert_eq!(model.chat(&chat).unwrap().title, "Shopper");
    assert_eq!(model.bot(&chat).map(|bot| &bot.ghost), Some(&sky));
    assert_eq!(ack(&world, made), Some(Outcome::Done));

    let pink = Ghost::new(GhostColor::Pink, GhostShape::Tall);
    let changed = set_bot(&mut world, chat, None, Some(pink.clone()));
    let empty = set_bot(&mut world, chat, Some(" \n"), None);
    for re in [changed, empty] {
        world.answered(re).await;
    }
    assert!(refused(&world, empty));
    let model = world.model();
    assert_eq!(model.chat(&chat).unwrap().title, "Shopper");
    assert_eq!(model.bot(&chat).map(|bot| &bot.ghost), Some(&pink));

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

/// At the update, routines that repeat in no chat move into bots of their
/// own (rule C): one that ran into its latest run's chat, which takes its
/// name, and one that never ran into a new chat titled by its prompt. A
/// restart then writes nothing.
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
    assert_eq!(model.chat(&ran).unwrap().title, "Morning news");
    let made = model.routine(&week.id).unwrap().chat.unwrap();
    assert_ne!(made, ran);
    assert_eq!(model.chat(&made).unwrap().title, "Sum up my week");
    assert!(model.path(&made).is_empty());

    let records = world.backend.log().len();
    let (running, _) = world.start(Vec::new()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    running.stop().await;
    assert_eq!(world.backend.log().len(), records);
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
