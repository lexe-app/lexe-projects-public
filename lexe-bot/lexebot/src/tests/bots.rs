//! Bots: chats made bots, and the routines in them.

use lexe_bot_core::{
    ghost::{Ghost, GhostColor, GhostShape},
    log::{HomeKind, Outcome, Request, Routine, Schedule},
};

use super::{
    refusals::{ack, refused},
    routines::routine,
    *,
};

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
