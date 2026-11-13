//! Routines: answered, fired, and the alarm left behind.

use lexe_bot_core::{
    ids::RoutineId,
    log::{Body, HomeKind, Outcome, Routine, Schedule},
};

use super::*;
use crate::{schedule, time};

fn routine(home: HomeId, schedule: Schedule, prompt: &str) -> Routine {
    Routine {
        id: RoutineId::from_rng(&mut SysRng::new()),
        home,
        schedule,
        prompt: prompt.to_owned(),
        chat: None,
        enabled: true,
        deleted: false,
    }
}

fn daily_at_nine() -> Schedule {
    Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "UTC".to_owned(),
    }
}

/// The chat whose first message is `text`.
fn chat_starting(model: &Model, text: &str) -> Option<ChatId> {
    let first = format!("user: {text}");
    model
        .chats()
        .find(|chat| path(model, &chat.id).first() == Some(&first))
        .map(|chat| chat.id)
}

/// A routine fires while the home is up, and the home leaves the next one's
/// time as its alarm.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_fires_and_leaves_its_alarm() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    let (running, _) = world.start(vec![vec![say("Here is the news")]]).await;

    let soon = Schedule::At {
        at: time::now_ms() + 300,
    };
    let once = routine(home, soon, "Check the news");
    let daily = routine(home, daily_at_nine(), "Good morning");
    let bad = Schedule::Cron {
        expr: "61 * * * *".to_owned(),
        tz: "UTC".to_owned(),
    };
    let bad = routine(home, bad, "Never");
    let requests = [once.clone(), daily.clone(), bad.clone()]
        .map(|routine| world.request(Request::Routine(routine)));
    for re in requests {
        world.answered(re).await;
    }
    let model = world.model();
    assert!(model.routine(&daily.id).is_some());
    assert!(model.routine(&bad.id).is_none());

    // It fires, starting a new chat with its prompt, from the home.
    let chat = world
        .until("the routine's chat", |model| {
            chat_starting(model, "Check the news")
        })
        .await;
    world
        .path_is(
            chat,
            &["user: Check the news", "assistant: Here is the news"],
        )
        .await;
    let model = world.model();
    let first = model.path(&chat)[0].clone();
    let Payload::User { author, .. } = first.payload else {
        panic!("Not a user node");
    };
    assert_eq!(author, lexe_bot_core::ids::WriterId::from(home));
    // The one-off is off now, so it never fires again.
    assert!(!model.routine(&once.id).unwrap().enabled);

    // The alarm is the daily one's next time.
    let next = schedule::next_fire(&daily, time::now_ms()).unwrap() / 1000;
    world
        .until("the alarm", |_| {
            (world.backend.alarm(&home) == Some(Some(next))).then_some(())
        })
        .await;
    running.stop().await;
    assert_eq!(world.backend.alarm(&home), Some(Some(next)));
    let model = world.model();
    assert_clean(&model, &home);
    let refused = test_utils::records(&world.backend, &world.account)
        .into_iter()
        .any(|record| {
            matches!(
                record.body,
                Body::Ack { re, outcome: Outcome::Failed { .. } }
                    if re == requests[2]
            )
        });
    assert!(refused);
}

/// A cloud home woken by its alarm fires what came due since the alarm.
#[tokio::test(flavor = "multi_thread")]
async fn a_woken_home_fires_what_came_due() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;

    // A daily routine whose time was two minutes ago.
    let due = jiff::Timestamp::now() - jiff::SignedDuration::from_mins(2);
    let due = due.to_zoned(jiff::tz::TimeZone::UTC);
    let expr = format!("{} {} * * *", due.minute(), due.hour());
    let schedule = Schedule::Cron {
        expr,
        tz: "UTC".to_owned(),
    };
    let daily = routine(home, schedule, "Daily digest");
    let (running, _) = world.start(Vec::new()).await;
    let re = world.request(Request::Routine(daily));
    world.answered(re).await;
    running.stop().await;
    assert!(chat_starting(&world.model(), "Daily digest").is_none());

    // Woken by an alarm three minutes ago, it fires the routine.
    let alarm = time::now_secs() - 3 * 60;
    world.backend.set_alarm(home, Some(alarm));
    let (running, _) = world.start(vec![vec![say("Digest")]]).await;
    let chat = world
        .until("the routine's chat", |model| {
            chat_starting(model, "Daily digest")
        })
        .await;
    world
        .path_is(chat, &["user: Daily digest", "assistant: Digest"])
        .await;
    running.stop().await;
    assert_clean(&world.model(), &home);
}
