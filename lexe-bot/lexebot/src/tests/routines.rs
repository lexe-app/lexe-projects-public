//! Routines: answered, fired, and the alarm left behind.

use std::iter;

use lexe_bot_agent::{
    harness::RunOf, test_utils::endpoint::Reply, tools::ask::AskTool,
};
use lexe_bot_core::{
    browser::HandOver,
    ids::{RoutineId, WriterId},
    log::{
        Body, HomeKind, Mode, Outcome, OwnChat, Routine, RoutineRun, Schedule,
        Settings, model::Rejection,
    },
};
use lexe_cloud_browser::fake::{Site, node};
use serde_json::{Map, Value, json};

use super::{
    about::{set_about, zones},
    memory::texts,
    refusals::ack,
    *,
};
use crate::{
    browser::computer::fake_browser,
    schedule,
    test_utils::{Device, Lines, backend::Route},
    time,
};

pub(super) fn routine(
    home: HomeId,
    schedule: Schedule,
    prompt: &str,
) -> Routine {
    Routine {
        id: RoutineId::from_rng(&mut SysRng::new()),
        home,
        schedule: schedule.into(),
        prompt: prompt.to_owned(),
        name: None,
        chat: None,
        own_chat: None,
        enabled: true,
        auto: false,
        deleted: false,
        rest: Map::new(),
    }
}

/// The account's settings, in `auto` mode, with `unattended` as a device
/// wrote it.
fn settings(unattended: bool) -> Body {
    Body::Settings(Settings {
        model: None,
        model_fixed: false,
        effort: None,
        effort_fixed: false,
        mode: Mode::Auto.into(),
        send: Default::default(),
        unattended,
        wallet_budget: None,
        memory: true,
        rest: Map::new(),
    })
}

/// Saves the account's settings, in `auto` mode.
pub(super) fn auto_settings(world: &mut World) {
    world.device.write(&world.backend, settings(true));
}

/// Saves the account's settings, in `ask` mode.
pub(super) fn ask_settings(world: &mut World) {
    let settings = Settings {
        model: None,
        model_fixed: false,
        effort: None,
        effort_fixed: false,
        mode: Mode::Ask.into(),
        send: Default::default(),
        unattended: true,
        wallet_budget: None,
        memory: true,
        rest: Map::new(),
    };
    world.device.write(&world.backend, Body::Settings(settings));
}

/// A daily schedule at the hour twelve hours from now, which no test runs
/// long enough to reach.
pub(super) fn daily_far_off() -> Schedule {
    let hour = (time::now_secs() / 3600 + 12) % 24;
    Schedule::Cron {
        expr: format!("0 {hour} * * *"),
        tz: "UTC".to_owned(),
    }
}

/// The mode of each turn `harness` ran, in order.
fn modes(harness: &ScriptedHarness) -> Vec<Mode> {
    harness.turns().into_iter().map(|turn| turn.mode).collect()
}

/// The chat whose first message is `text`.
pub(super) fn chat_starting(model: &Model, text: &str) -> Option<ChatId> {
    let first = format!("user: {text}");
    model
        .chats()
        .find(|chat| path(model, &chat.id).first() == Some(&first))
        .map(|chat| chat.id)
}

/// A routine can neither use a stale account choice for a new chat nor
/// switch an existing chat to the provider's default.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_never_substitutes_a_model() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    world.write_as_home(vec![models::old_chat(&world, chat, "gone", None)]);
    world
        .device
        .write(&world.backend, models::settings(Some("gone")));
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = world.start_tapped(&endpoint).await;
    for chat in [None, Some(chat)] {
        let daily = Routine {
            chat,
            ..routine(world.home, daily_far_off(), "News")
        };
        let save = world.request(None, Request::Routine(daily.clone()));
        world.answered(save).await;
        let run = run_by_hand(&mut world, &daily).await;
        world.answered(run.re).await;
        assert_eq!(
            ack(&world, run.re),
            paired::refused("That model isn't available")
        );
    }
    world.assert_clean().await;
    running.stop().await;
    assert!(endpoint.requests().is_empty());
    assert!(endpoint.asides().is_empty());
}

/// A routine fires while the home is up, and the home leaves the next one's
/// time as its alarm.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_fires_and_leaves_its_alarm() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let (running, _) = world.start(vec![vec![say("Here is the news")]]).await;

    let at = time::now_ms() + 300;
    let once = routine(home, Schedule::At { at }, "Check the news");
    let daily = routine(home, daily_far_off(), "Good morning");
    let bad = Schedule::Cron {
        expr: "61 * * * *".to_owned(),
        tz: "UTC".to_owned(),
    };
    let bad = routine(home, bad, "Never");
    let requests = [once.clone(), daily.clone(), bad.clone()]
        .map(|routine| world.request(None, Request::Routine(routine)));
    for re in requests {
        world.answered(re).await;
    }
    let model = world.model();
    assert!(model.routine(&daily.id).is_some());
    assert!(model.routine(&bad.id).is_none());

    // It runs, starting a new chat with its prompt, from the home.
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
    // A stop while the run's turn is open would leave an alarm at once, for
    // the turn to go on, so the home stops only once the run has ended.
    world
        .until("the run's end", |model| {
            (!model.running(&chat)).then_some(())
        })
        .await;
    let model = world.model();
    let first = model.path(&chat)[0].clone();
    let Payload::User { author, tz, .. } = first.payload else {
        panic!("Not a user node");
    };
    assert_eq!(author, WriterId::from(home));
    // A routine that runs once keeps no zone for its message.
    assert_eq!(tz, None);
    // The log has its run, so it never runs again.
    assert_eq!(model.last_run(&once.id), Some(at));
    let runs = test_utils::records(&world.backend, &world.account)
        .into_iter()
        .filter_map(|record| match record.body {
            Body::Request { run, .. } => run,
            _ => None,
        })
        .collect::<Vec<_>>();
    let run = RoutineRun {
        routine: once.id,
        at,
    };
    assert_eq!(runs, [run]);

    // The alarm is the daily one's next time.
    let next = schedule::next_fire(&daily, time::now_ms()).unwrap() / 1000;
    world
        .until("the alarm", |_| {
            (world.backend.alarm(&home) == Some(Some(next))).then_some(())
        })
        .await;
    running.stop().await;
    assert_eq!(world.backend.alarm(&home), Some(Some(next)));
    world.assert_clean().await;
    let refused = test_utils::records(&world.backend, &world.account)
        .into_iter()
        .any(|record| {
            matches!(
                record.body,
                Body::Ack { re, outcome: Outcome::Failed { .. }, .. }
                    if re == requests[2]
            )
        });
    assert!(refused);
}

/// A due routine runs with no settings, as an account has until a device
/// saves them, and with settings in which an older device turned
/// unattended work off.
#[tokio::test(flavor = "multi_thread")]
async fn routines_run_whatever_the_settings_say() {
    for saved in [None, Some(settings(false))] {
        let mut world = World::new(HomeKind::Cloud).await;
        if let Some(saved) = saved {
            world.device.write(&world.backend, saved);
        }
        let at = time::now_ms();
        let due = routine(world.home, Schedule::At { at }, "Now");
        world.write_as_home(vec![Body::Routine {
            routine: due,
            re: None,
        }]);
        let (running, _) = world.start(vec![vec![say("Done")]]).await;
        let chat = world
            .until("the routine's chat", |model| chat_starting(model, "Now"))
            .await;
        world.path_is(chat, &["user: Now", "assistant: Done"]).await;
        running.stop().await;
    }
}

/// What `create_routine` and `list_routines` say, whatever the settings:
/// when the routine runs, and the routines.
#[tokio::test(flavor = "multi_thread")]
async fn the_tools_say_when_routines_run() {
    let create = "{\"prompt\": \"Water the plants\", \"at\": \
                  \"2030-01-01T09:00:00Z\"}";
    for on in [None, Some(false), Some(true)] {
        let mut world = World::new(HomeKind::Cloud).await;
        if let Some(on) = on {
            world.device.write(&world.backend, settings(on));
        }
        let replies = [
            Reply::calls("", &[("c1", "create_routine", create)]),
            Reply::calls("", &[("c2", "list_routines", "{}")]),
            Reply::text("Done"),
        ];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let running = world.start_agent(&endpoint).await;
        let chat = chat_id();
        world.new_chat(chat, "Remind me");
        let shown = world
            .until("the answer", |model| {
                let shown = path(model, &chat);
                (shown.last()? == "assistant: Done").then_some(shown)
            })
            .await;
        let result = |call: &str| {
            let prefix = format!("result {call}: ");
            let found = shown.iter().find_map(|s| s.strip_prefix(&prefix));
            found.unwrap().to_owned()
        };
        let (created, listed) = (result("c1"), result("c2"));

        let next = " in time zone UTC; it next runs Tuesday 2030-01-01 09:00, \
                    UTC (UTC+00:00)";
        assert!(created.starts_with("Created routine "), "{created}");
        assert!(created.ends_with(next), "{created}");
        assert!(listed.starts_with('['), "{listed}");
        assert!(listed.contains("Water the plants"), "{listed}");
        running.stop().await;
    }
}

/// A routine made without a time zone is in the user's: that of their
/// latest message that gives one. The tool says so, and when it next runs
/// there, and a time to run once without an offset is read there too, as
/// `list_routines` shows it, with each routine's name.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_takes_the_users_zone() {
    let mut world = World::new(HomeKind::Cloud).await;
    auto_settings(&mut world);
    let daily = "{\"prompt\": \"Water the plants\", \"name\": \"Plants\", \
                 \"cron\": \"0 9 * * *\"}";
    let once = "{\"prompt\": \"Call Ana\", \"at\": \"2030-01-01T09:00\"}";
    let replies = [
        Reply::calls("", &[("c1", "create_routine", daily)]),
        Reply::calls("", &[("c2", "create_routine", once)]),
        Reply::calls("", &[("c3", "list_routines", "{}")]),
        Reply::text("Done"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    world.request(
        None,
        Request::NewChat {
            chat,
            text: "Remind me".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: Some("Europe/Berlin".to_owned()),
            opening: None,
            outside_confirmed: false,
        },
    );
    let shown = world
        .until("the answer", |model| {
            let shown = path(model, &chat);
            (shown.last()? == "assistant: Done").then_some(shown)
        })
        .await;
    let result = |call: &str| {
        let prefix = format!("result {call}: ");
        let found = shown.iter().find_map(|s| s.strip_prefix(&prefix));
        found.unwrap().to_owned()
    };

    // 09:00 in Berlin, an hour ahead of UTC in winter and two in summer.
    let daily = result("c1");
    let berlin = " in time zone Europe/Berlin; it next runs ";
    assert!(daily.contains(berlin), "{daily}");
    let winter = daily.ends_with(" 09:00, Europe/Berlin (UTC+01:00)");
    let summer = daily.ends_with(" 09:00, Europe/Berlin (UTC+02:00)");
    assert!(winter || summer, "{daily}");
    let once = result("c2");
    let next = "Tuesday 2030-01-01 09:00, Europe/Berlin (UTC+01:00)";
    assert!(once.ends_with(&format!("{berlin}{next}")), "{once}");
    let listed = result("c3");
    assert!(listed.contains(&format!("\"next\":\"{next}\"")), "{listed}");
    assert!(listed.contains("\"name\":\"Plants\""), "{listed}");

    let model = world.model();
    let mut schedules = model.routines().map(|routine| &*routine.schedule);
    let cron = Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "Europe/Berlin".to_owned(),
    };
    // 2030-01-01 08:00 UTC.
    let at = Schedule::At {
        at: 1_893_484_800_000,
    };
    assert!(schedules.any(|schedule| *schedule == cron));
    let mut schedules = model.routines().map(|routine| &*routine.schedule);
    assert!(schedules.any(|schedule| *schedule == at));
    running.stop().await;
}

/// A routine's run, which nobody attends, whose model keeps calling tools
/// ends at the most responses such a turn takes, stopped at its bound, not
/// failed. The user's message then goes on from its path with a count of its
/// own, which the run's calls don't use up.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_at_its_bound_goes_on_from_a_message() {
    // The most responses a routine's run takes.
    const MOST: usize = 100;
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let ls = [("s1", "shell", "{\"command\": \"ls\"}")];
    // The run's calls, then the message's, past where a count that went on
    // from the run's would stop them.
    let calls = iter::repeat_n(Reply::calls("", &ls), 2 * MOST + 1);
    let replies = calls.chain([Reply::text("Done")]);
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;

    let now = Schedule::At { at: time::now_ms() };
    let routine = routine(home, now, "Tidy up");
    let re = world.request(None, Request::Routine(routine));
    world.answered(re).await;
    let (chat, run) = world
        .until("the run's first user node", |model| {
            let chat = chat_starting(model, "Tidy up")?;
            match model.path(&chat).first()?.payload {
                Payload::User {
                    from: Some(run), ..
                } => Some((chat, run)),
                _ => None,
            }
        })
        .await;
    let stopped = Outcome::Steps { steps: MOST as u32 };
    turn_ended(&running, home, run).await;
    assert_eq!(world.outcome(run), Some(stopped.clone()));
    let called = ["assistant: ", "call s1", "result s1: ran bash -c ls"];
    let mut path = vec!["user: Tidy up"];
    path.extend(called.repeat(MOST));
    world.path_is(chat, &path).await;

    let send = world.send(chat, "Continue");
    turn_ended(&running, home, send).await;
    let acks = test_utils::records(&world.backend, &world.account)
        .into_iter()
        .filter_map(|record| match record.body {
            Body::Ack { re, outcome, .. } => Some((re, outcome)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(acks, [(run, stopped), (send, Outcome::Done)]);
    path.push("user: Continue");
    path.extend(called.repeat(MOST + 1));
    path.push("assistant: Done");
    world.path_is(chat, &path).await;
    assert_eq!(endpoint.requests().len(), 2 * MOST + 2);
    world.assert_clean().await;
    running.stop().await;
}

/// Waits for the home to read and finish a request that runs many calls.
async fn turn_ended(running: &Running, home: HomeId, re: RecordRef) {
    let log = &running.home.log;
    let mut applied = log.subscribe();
    let finished = async {
        loop {
            let done = log.read(|model| {
                model.user_node(&re).is_some()
                    && !model.pending(&home).any(|pending| pending.re == re)
            });
            if done {
                return;
            }
            applied.changed().await.expect("The log holds the sender");
        }
    };
    tokio::time::timeout(Duration::from_secs(60), finished)
        .await
        .unwrap_or_else(|_| panic!("Timed out waiting for turn {re:?} to end"));
}

/// A routine's run, which nobody attends, may end on a question, which
/// waits for the user however long they take. Their answer starts a turn
/// they attend.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_ends_on_a_question_the_user_answers() {
    let mut world = World::new(HomeKind::Cloud).await;
    auto_settings(&mut world);
    let ask = r#"{"question": "Which size?", "options": ["Small", "Large"]}"#;
    let asks = Reply::calls("", &[("q1", "ask_user", ask)]);
    let replies = iter::once(asks).chain(remembers());
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;

    let chat = run_to_its_end(&mut world, "Order a shirt").await;
    let asked = format!("result q1: {}", AskTool::ASKED);
    let path = ["user: Order a shirt", "assistant: ", "call q1", &asked];
    world.path_is(chat, &path).await;

    answer_attended(&mut world, chat, "Small").await;
    running.stop().await;
}

/// A routine's run may end on a hand-over of its browser's page, which
/// waits for the user however long they take, as a question does. Their
/// answer starts a turn they attend.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_ends_on_a_hand_over_the_user_answers() {
    const URL: &str = "https://example.com/";
    let mut world = World::new(HomeKind::Cloud).await;
    let (browser, computer) = fake_browser();
    world.computer = computer;
    let page = Site {
        title: "Sign in".to_owned(),
        nodes: Value::Array(vec![node(1, "RootWebArea", "Sign in", &[])]),
    };
    browser.serve(URL, page);
    auto_settings(&mut world);
    let open = format!(r#"{{"url": "{URL}"}}"#);
    let task = r#"{"task": "Sign in to example.com"}"#;
    let replies = [
        Reply::calls("", &[("o1", "browser_open", &open)]),
        Reply::calls("", &[("h1", "browser_hand_over", task)]),
    ];
    let replies = replies.into_iter().chain(remembers());
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_tapped(&endpoint).await;

    let chat = run_to_its_end(&mut world, "Book a table").await;
    let path = path(&world.model(), &chat);
    let handed = &path[path.len() - 2..];
    assert_eq!(handed[0], "call h1");
    assert!(handed[1].starts_with("result h1: Handed over."), "{path:?}");

    answer_attended(&mut world, chat, HandOver::DONE).await;
    running.stop().await;
}

/// An alarm the backend refuses is left again, not taken as left.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_alarm_update() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    world.backend.refuse_alarms(3);
    let (running, _) = world.start(Vec::new()).await;
    let daily = routine(home, daily_far_off(), "Good morning");
    let re = world.request(None, Request::Routine(daily.clone()));
    world.answered(re).await;
    let next = schedule::next_fire(&daily, time::now_ms()).unwrap() / 1000;
    world
        .until("the alarm", |_| {
            (world.backend.alarm(&home) == Some(Some(next))).then_some(())
        })
        .await;
    running.stop().await;
}

/// A home that stops just after it wrote a routine, before it read the
/// record back, leaves the routine's alarm.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_written_as_the_home_stops() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let (running, _) = world.start(Vec::new()).await;
    world
        .until("no alarm, and the live log", |_| {
            let live = world.backend.calls(Route::Live) > 0;
            (live && world.backend.alarm(&home) == Some(None)).then_some(())
        })
        .await;

    // The home reads nothing more of the log on its own. Its live socket,
    // open by now, stalls, and the read it reconnects with waits for a
    // second, which only a stop that reads the log makes.
    world.backend.hold_reads(2);
    world.backend.stall_live();

    // It writes a routine, which the backend takes, and doesn't wait to read
    // it back.
    let at = time::now_ms() + 3_600_000;
    let later = routine(home, Schedule::At { at }, "Later");
    let body = Body::Routine {
        routine: later.clone(),
        re: None,
    };
    running.home.log.hand(vec![body]).await.unwrap();
    world
        .until("the routine", |model| model.routine(&later.id).map(|_| ()))
        .await;

    // A stop waits for its read only so long. So the home stops once the
    // reconnect's read waits, which makes the stop's read the second, and
    // both go on at once.
    world.backend.wait_reads_left(1).await;
    running.stop().await;
    assert_eq!(world.backend.alarm(&home), Some(Some(at / 1000)));
}

/// A home woken after a routine came due runs it then, and once: the log
/// has the run, so the home started again runs nothing more.
#[tokio::test(flavor = "multi_thread")]
async fn a_woken_home_fires_what_came_due() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    // The home's routine, due before the home runs.
    let at = time::now_ms();
    let once = routine(home, Schedule::At { at }, "While you slept");
    let body = Body::Routine {
        routine: once.clone(),
        re: None,
    };
    world.write_as_home(vec![body]);

    let (running, _) = world.start(vec![vec![say("Caught up")]]).await;
    let chat = world
        .until("the routine's chat", |model| {
            chat_starting(model, "While you slept")
        })
        .await;
    world
        .path_is(chat, &["user: While you slept", "assistant: Caught up"])
        .await;
    // A stop before the run's ack leaves its turn for the next start to
    // end, so the home stops only once the run has ended.
    world
        .until("the run's end", |model| {
            (!model.running(&chat)).then_some(())
        })
        .await;
    running.stop().await;
    assert_eq!(world.model().last_run(&once.id), Some(at));

    let records = world.backend.log().len();
    let (running, _) = world.start(Vec::new()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    running.stop().await;
    assert_eq!(world.backend.log().len(), records);
    world.assert_clean().await;
}

/// The turn that answers an `auto` routine's run goes ahead as in `auto`
/// mode, whatever the account's mode, here `ask`. Every other turn asks as
/// the account does: the user's message after it in its chat, a
/// regeneration of its reply, and a chat of the user's.
#[tokio::test(flavor = "multi_thread")]
async fn only_an_auto_routines_run_goes_ahead_unasked() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    ask_settings(&mut world);
    let scripts = ["Ran", "Asked", "Again", "Elsewhere"]
        .map(|reply| vec![say(reply)])
        .into();
    let (running, scripted) = world.start(scripts).await;

    let at = time::now_ms() + 300;
    let auto = Routine {
        auto: true,
        ..routine(home, Schedule::At { at }, "Unasked")
    };
    let re = world.request(None, Request::Routine(auto));
    world.answered(re).await;
    let chat = world
        .until("the run's chat", |model| chat_starting(model, "Unasked"))
        .await;
    world
        .until("the run's end", |model| {
            (!model.running(&chat)).then_some(())
        })
        .await;

    let re = world.send(chat, "And now?");
    world.answered(re).await;
    let node = user_node(&world.model(), &chat, "Unasked").unwrap();
    let re = world.request(Some(chat), Request::Regenerate { node });
    world.answered(re).await;
    let re = world.new_chat(chat_id(), "Elsewhere");
    world.answered(re).await;

    let asked = [Mode::Auto, Mode::Ask, Mode::Ask, Mode::Ask];
    assert_eq!(modes(&scripted), asked);
    running.stop().await;
}

/// A run keeps the mode it started with: at its gate, for a call that
/// `auto` still asks for, as a payment over the budget; after its routine
/// no longer has `auto`; and after the home restarts.
#[tokio::test(flavor = "multi_thread")]
async fn an_auto_run_keeps_its_mode() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let (running, before) = world.start(vec![vec![gated("c1", "pay")]]).await;

    let at = time::now_ms() + 300;
    let auto = Routine {
        auto: true,
        ..routine(home, Schedule::At { at }, "Pay the rent")
    };
    let re = world.request(None, Request::Routine(auto.clone()));
    world.answered(re).await;
    let (chat, call) = world
        .until("the run at its gate", |model| {
            let chat = chat_starting(model, "Pay the rent")?;
            Some((chat, model.awaited(&chat)?.id))
        })
        .await;

    // The user turns `auto` off, and the home restarts.
    let asked = Routine {
        auto: false,
        ..auto
    };
    let re = world.request(None, Request::Routine(asked));
    world.answered(re).await;
    running.stop().await;
    let (running, after) = world.start(vec![vec![say("Paid")]]).await;

    // The approval continues the run, which still goes ahead unasked.
    world.approve(chat, call, true);
    world
        .until("the run's end", |model| {
            (!model.running(&chat)).then_some(())
        })
        .await;
    assert_eq!(modes(&before), [Mode::Auto]);
    assert_eq!(modes(&after), [Mode::Auto]);
    running.stop().await;
    world.assert_clean().await;
}

/// A routine whose chat was deleted runs in a new chat, and goes on naming
/// the deleted chat, as the home writes no routine record. A routine whose
/// chat is live runs in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_outlives_its_chat() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let replies = ["Noted", "Planned"];
    let scripts = replies.map(|reply| vec![say(reply)]).into();
    let (running, _) = world.start(scripts).await;
    let (gone, live) = (chat_id(), chat_id());
    let chats = [(gone, "Notes", "Noted"), (live, "Plans", "Planned")];
    for (chat, text, reply) in chats {
        world.new_chat(chat, text);
        let asked = format!("user: {text}");
        let said = format!("assistant: {reply}");
        world.path_is(chat, &[&asked, &said]).await;
        ended(&world, chat).await;
    }
    running.stop().await;

    // While the home is down, routines due at once are saved, and then one
    // chat they post to is deleted, so the home reads both before any runs.
    let posting = |chat, prompt| Routine {
        chat: Some(chat),
        ..routine(home, Schedule::At { at: time::now_ms() }, prompt)
    };
    let first = posting(gone, "Sum up the notes");
    let second = posting(gone, "Tidy the notes");
    let kept = posting(live, "Plan the day");
    let saved = [&first, &second, &kept].map(|routine| Body::Routine {
        routine: routine.clone(),
        re: None,
    });
    world.write_as_home(saved.into());
    world
        .device
        .write(&world.backend, Body::Delete { chat: gone });
    let scripts = iter::repeat_n(vec![say("Done")], 3).collect();
    let (running, _) = world.start(scripts).await;
    for routine in [&first, &second] {
        let prompt = &routine.prompt;
        let ran = world
            .until("the run's chat", |model| chat_starting(model, prompt))
            .await;
        let asked = format!("user: {prompt}");
        world.path_is(ran, &[&asked, "assistant: Done"]).await;
        ended(&world, ran).await;
    }
    let planned = [
        "user: Plans",
        "assistant: Planned",
        "user: Plan the day",
        "assistant: Done",
    ];
    world.path_is(live, &planned).await;
    ended(&world, live).await;
    running.stop().await;

    let model = world.model();
    for routine in [&first, &second, &kept] {
        assert_eq!(model.routine(&routine.id), Some(routine));
        assert_eq!(routine_records(&world, routine.id), 1);
    }
    world.assert_clean().await;
}

/// Two routines whose chat was deleted while their home was down, one that
/// came due meanwhile and one due later. The home, started again, runs each
/// in a new chat, and leaves each as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_whose_chat_went_while_its_home_was_down() {
    let mut world = World::new(HomeKind::Cloud).await;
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

    let posting = |at, prompt| Routine {
        chat: Some(chat),
        ..routine(home, Schedule::At { at }, prompt)
    };
    let missed = posting(time::now_ms(), "Sum up the notes");
    let later = posting(time::now_ms() + 2_000, "Tidy the notes");
    let bodies = [&missed, &later].map(|routine| Body::Routine {
        routine: routine.clone(),
        re: None,
    });
    world.write_as_home(bodies.into());
    world.device.write(&world.backend, Body::Delete { chat });

    let scripts = ["Done", "Done"].map(|reply| vec![say(reply)]).into();
    let (running, _) = world.start(scripts).await;
    for routine in [&missed, &later] {
        let prompt = &routine.prompt;
        let ran = world
            .until("the run's chat", |model| chat_starting(model, prompt))
            .await;
        let asked = format!("user: {prompt}");
        world.path_is(ran, &[&asked, "assistant: Done"]).await;
        ended(&world, ran).await;
    }
    running.stop().await;

    let model = world.model();
    for routine in [&missed, &later] {
        assert_eq!(model.routine(&routine.id), Some(routine));
        assert_eq!(routine_records(&world, routine.id), 1);
    }
    world.assert_clean().await;
}

/// A routine due before its home has read its chat's deletion is run in
/// that chat, and the log refuses the run. The home writes it once more, in
/// a new chat, where it runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_refused_for_its_deleted_chat() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let scripts = ["Noted", "Done"].map(|reply| vec![say(reply)]).into();
    let (running, _) = world.start(scripts).await;
    let chat = chat_id();
    world.new_chat(chat, "Notes");
    world
        .path_is(chat, &["user: Notes", "assistant: Noted"])
        .await;
    ended(&world, chat).await;
    // Due once the home no longer reads the log, below.
    let at = time::now_ms() + 6_000;
    let soon = Routine {
        chat: Some(chat),
        ..routine(home, Schedule::At { at }, "Sum up the notes")
    };
    let re = world.request(None, Request::Routine(soon.clone()));
    world.answered(re).await;
    world
        .until("the live log", |_| {
            (world.backend.calls(Route::Live) > 0).then_some(())
        })
        .await;

    // The home reads nothing more of the log on its own. Its live socket
    // stalls, and the read it reconnects with waits for a second, which
    // only the run's append makes. Only then is the chat deleted.
    world.backend.hold_reads(2);
    world.backend.stall_live();
    world.backend.wait_reads_left(1).await;
    world.device.write(&world.backend, Body::Delete { chat });

    let ran = world
        .until("the run's chat", |model| chat_starting(model, &soon.prompt))
        .await;
    world
        .path_is(ran, &["user: Sum up the notes", "assistant: Done"])
        .await;
    ended(&world, ran).await;
    running.stop().await;

    // The log refused the run in the deleted chat, and took the one in a
    // new chat, of the same occurrence.
    let model = world.model();
    assert!(
        matches!(model.rejected(), [(_, Rejection::ChatDeleted)]),
        "{:?}",
        model.rejected(),
    );
    let records = test_utils::records(&world.backend, &world.account);
    let runs = records
        .iter()
        .filter_map(|record| match &record.body {
            Body::Request {
                chat,
                run: Some(run),
                ..
            } if run.routine == soon.id => Some((*chat, run.at)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(runs, [(None, at)]);
    assert_eq!(model.routine(&soon.id), Some(&soon));
}

/// A try of a routine that is off, written in its chat before its home has
/// read the chat's deletion, is refused for it, and its ask stays answered.
/// The home writes it once more, still a try, in a new chat, where it runs,
/// and which the routine then names.
#[tokio::test(flavor = "multi_thread")]
async fn a_try_refused_for_its_deleted_chat() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let scripts = ["Noted", "Done"].map(|reply| vec![say(reply)]).into();
    let (running, _) = world.start(scripts).await;
    world.prompt_saved(&running).await;
    let notes = notes(&mut world).await;
    let off = Routine {
        chat: Some(notes),
        enabled: false,
        ..routine(home, daily_far_off(), "Sum up the notes")
    };
    let re = world.request(None, Request::Routine(off.clone()));
    world.answered(re).await;
    world.assert_clean().await;

    // The home's try is held until the chat is deleted, so that the log
    // takes it after the deletion.
    world.backend.hold_after(world.backend.appended());
    let asked = world.request(None, Request::RunRoutine { routine: off.id });
    world.backend.wait_held().await;
    world
        .device
        .write(&world.backend, Body::Delete { chat: notes });
    world.backend.release();

    world.answered(asked).await;
    assert_eq!(ack(&world, asked), Some(Outcome::Done));
    let tried = world
        .until("the try's chat", |model| chat_starting(model, &off.prompt))
        .await;
    world
        .path_is(tried, &["user: Sum up the notes", "assistant: Done"])
        .await;
    ended(&world, tried).await;
    posts_in(&world, &off, tried).await;
    running.stop().await;

    // The log refused the try in the deleted chat, and took the one in a
    // new chat, which is no run.
    let model = world.model();
    assert!(
        matches!(model.rejected(), [(_, Rejection::ChatDeleted)]),
        "{:?}",
        model.rejected(),
    );
    let records = test_utils::records(&world.backend, &world.account);
    let tries = records
        .iter()
        .filter_map(|record| match &record.body {
            Body::Request {
                chat,
                run,
                trial: Some(id),
                ..
            } if *id == off.id => Some((*chat, *run)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(tries, [(None, None)]);
    let kept = Routine {
        chat: Some(tried),
        ..off.clone()
    };
    assert_eq!(model.routine(&off.id), Some(&kept));
    assert_eq!(model.last_run(&off.id), None);
}

/// A chat of its own, called `name`.
fn own_chat(name: &str) -> Option<Box<OwnChat>> {
    Some(Box::new(OwnChat {
        name: Some(name.to_owned()),
        rest: Map::new(),
    }))
}

/// A routine whose chat was deleted, and one saved with no chat that is to
/// have its own, named: the next run of each makes one chat, titled as the
/// routine names it, if it does. The home writes that chat in the routine,
/// whose next run posts there.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_keeps_the_chat_its_run_made() {
    for name in [None, Some("Plants")] {
        let mut world = World::new(HomeKind::Cloud).await;
        auto_settings(&mut world);
        let replies = ["Noted", "Watered", "Watered again"];
        let scripts = replies.map(|reply| vec![say(reply)]).into();
        let (running, _) = world.start(scripts).await;
        let gone = notes(&mut world).await;
        let daily = Routine {
            chat: name.is_none().then_some(gone),
            own_chat: name.and_then(own_chat),
            ..routine(world.home, daily_far_off(), "Water the plants")
        };
        let re = world.request(None, Request::Routine(daily.clone()));
        world.answered(re).await;
        world
            .device
            .write(&world.backend, Body::Delete { chat: gone });
        world.read_by(&running).await;

        let first = run_by_hand(&mut world, &daily).await;
        posts_in(&world, &daily, first.chat).await;
        let watered = ["user: Water the plants", "assistant: Watered"];
        world.path_is(first.chat, &watered).await;
        ended(&world, first.chat).await;
        let second = run_by_hand(&mut world, &daily).await;
        assert_eq!(second.chat, first.chat);
        let again = ["user: Water the plants", "assistant: Watered again"];
        world.path_is(first.chat, &[watered, again].concat()).await;
        ended(&world, first.chat).await;
        running.stop().await;

        let model = world.model();
        let kept = Routine {
            chat: Some(first.chat),
            own_chat: None,
            ..daily
        };
        assert_eq!(model.routine(&kept.id), Some(&kept));
        assert_eq!(routine_records(&world, kept.id), 2);
        let chats = model.chats().map(|chat| chat.title.as_str());
        let title = name.unwrap_or("Water the plants");
        assert_eq!(chats.collect::<Vec<_>>(), [title]);
        world.assert_clean().await;
    }
}

/// A run asked for before the chat that the last run made exists posts to
/// that chat too, in a turn of its own.
#[tokio::test(flavor = "multi_thread")]
async fn runs_close_together_make_one_chat() {
    let mut world = World::new(HomeKind::Cloud).await;
    auto_settings(&mut world);
    let replies = ["Watered", "Watered again"];
    let scripts = replies.map(|reply| vec![say(reply)]).into();
    let (running, _) = world.start(scripts).await;
    world.prompt_saved(&running).await;
    let daily = Routine {
        own_chat: own_chat("Plants"),
        ..routine(world.home, daily_far_off(), "Water the plants")
    };
    let re = world.request(None, Request::Routine(daily.clone()));
    world.answered(re).await;

    // The run and its ack land, and the chat they make is held.
    world.backend.hold_after(world.backend.appended() + 2);
    let first = run_by_hand(&mut world, &daily).await;
    world.backend.wait_held().await;
    let run_now = Request::RunRoutine { routine: daily.id };
    let asked = world.request(None, run_now);
    world.read_by(&running).await;
    assert!(world.model().chat(&first.chat).is_none());
    world.backend.release();

    world.answered(asked).await;
    let path = [
        "user: Water the plants",
        "assistant: Watered",
        "user: Water the plants",
        "assistant: Watered again",
    ];
    world.path_is(first.chat, &path).await;
    ended(&world, first.chat).await;
    posts_in(&world, &daily, first.chat).await;
    running.stop().await;
    assert_eq!(runs(&world, daily.id), 2);
    assert_eq!(world.model().chats().count(), 1);
    assert_eq!(routine_records(&world, daily.id), 2);
    world.assert_clean().await;
}

/// A person gives a routine another chat after its run asked for one of its
/// own, and before the log has that one. The routine stays as they saved
/// it.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_during_a_run_keeps_its_chat() {
    let mut world = World::new(HomeKind::Cloud).await;
    auto_settings(&mut world);
    let scripts = ["Noted", "Watered"].map(|reply| vec![say(reply)]).into();
    let (running, _) = world.start(scripts).await;
    world.prompt_saved(&running).await;
    let notes = notes(&mut world).await;
    let daily = Routine {
        own_chat: own_chat("Plants"),
        ..routine(world.home, daily_far_off(), "Water the plants")
    };
    let re = world.request(None, Request::Routine(daily.clone()));
    world.answered(re).await;

    // The run and its ack land, and the chat they make is held.
    world.backend.hold_after(world.backend.appended() + 2);
    let ran = run_by_hand(&mut world, &daily).await;
    world.backend.wait_held().await;
    let edited = Routine {
        chat: Some(notes),
        own_chat: None,
        ..daily.clone()
    };
    let edit = world.request(None, Request::Routine(edited.clone()));
    world.read_by(&running).await;
    assert!(world.model().chat(&ran.chat).is_none());
    world.backend.release();

    world.answered(edit).await;
    world
        .path_is(ran.chat, &["user: Water the plants", "assistant: Watered"])
        .await;
    ended(&world, ran.chat).await;
    lane_done(&mut world).await;
    running.stop().await;
    assert_eq!(world.model().routine(&daily.id), Some(&edited));
    world.assert_clean().await;
}

/// A home that stopped once its run asked for the routine's chat, and
/// before it wrote the chat in the routine, makes the chat when it starts
/// again. The next run makes another, which the routine then names.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_stopped_before_it_kept_a_runs_chat() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let daily = Routine {
        own_chat: own_chat("Plants"),
        ..routine(home, daily_far_off(), "Water the plants")
    };
    let left = chat_id();
    world.write_as_home(vec![
        Body::Routine {
            routine: daily.clone(),
            re: None,
        },
        Body::Request {
            home,
            chat: None,
            request: Request::NewChat {
                chat: left,
                text: daily.prompt.clone(),
                attachments: Vec::new(),
                model: None,
                effort: None,
                names_effort: false,
                tz: None,
                opening: None,
                outside_confirmed: false,
            },
            run: Some(RoutineRun {
                routine: daily.id,
                at: time::now_ms(),
            }),
            trial: None,
        },
    ]);

    let replies = ["Watered", "Watered again"];
    let scripts = replies.map(|reply| vec![say(reply)]).into();
    let (running, _) = world.start(scripts).await;
    world
        .path_is(left, &["user: Water the plants", "assistant: Watered"])
        .await;
    ended(&world, left).await;
    lane_done(&mut world).await;
    assert_eq!(world.model().routine(&daily.id), Some(&daily));

    let ran = run_by_hand(&mut world, &daily).await;
    assert_ne!(ran.chat, left);
    posts_in(&world, &daily, ran.chat).await;
    let again = ["user: Water the plants", "assistant: Watered again"];
    world.path_is(ran.chat, &again).await;
    ended(&world, ran.chat).await;
    running.stop().await;
    world.assert_clean().await;
}

/// A routine that runs once, saved as one that is to have its own chat,
/// runs in a new chat titled by its prompt, and its record stays as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_one_off_keeps_no_chat() {
    let mut world = World::new(HomeKind::Cloud).await;
    auto_settings(&mut world);
    let (running, _) = world.start(vec![vec![say("Watered")]]).await;
    let once = Routine {
        own_chat: own_chat("Plants"),
        ..routine(
            world.home,
            Schedule::At { at: time::now_ms() },
            "Water the plants",
        )
    };
    let re = world.request(None, Request::Routine(once.clone()));
    world.answered(re).await;
    let ran = world
        .until("the run's chat", |model| chat_starting(model, &once.prompt))
        .await;
    world
        .path_is(ran, &["user: Water the plants", "assistant: Watered"])
        .await;
    ended(&world, ran).await;
    lane_done(&mut world).await;
    running.stop().await;

    let model = world.model();
    assert_eq!(model.chat(&ran).unwrap().title, "Water the plants");
    assert_eq!(model.routine(&once.id), Some(&once));
    assert_eq!(routine_records(&world, once.id), 1);
    world.assert_clean().await;
}

/// A routine saved with a live chat no longer asks for its own, which a
/// device from before own chats leaves in the record it edits.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_with_a_chat_ends_the_ask_for_one() {
    let mut world = World::new(HomeKind::Cloud).await;
    auto_settings(&mut world);
    let (running, _) = world.start(vec![vec![say("Noted")]]).await;
    let notes = notes(&mut world).await;
    let asks = Routine {
        chat: Some(notes),
        own_chat: own_chat("Plants"),
        ..routine(world.home, daily_far_off(), "Water the plants")
    };
    let re = world.request(None, Request::Routine(asks.clone()));
    world.answered(re).await;
    running.stop().await;
    let saved = Routine {
        own_chat: None,
        ..asks
    };
    assert_eq!(world.model().routine(&saved.id), Some(&saved));
    world.assert_clean().await;
}

/// Waits until the home has answered a request about no chat that it gets
/// now, and so has written all that was due in that lane before it.
async fn lane_done(world: &mut World) {
    let far_off = daily_far_off();
    save(world, far_off, None, "Anything").await;
}

/// A routine run by hand runs at once, in its chat, as an occurrence now,
/// and writes no routine record. An occurrence after it still runs, once.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_runs_by_hand() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let replies = ["Planned", "Ran", "Ran", "Ran"];
    let scripts = replies.map(|reply| vec![say(reply)]).into();
    let (running, _) = world.start(scripts).await;
    let live = chat_id();
    let planned = ["user: Plans", "assistant: Planned"];
    world.new_chat(live, "Plans");
    world.path_is(live, &planned).await;
    ended(&world, live).await;

    // Far enough ahead that both runs by hand come first.
    let now = time::now_ms();
    let at = now + 8_000;
    let ahead = Routine {
        chat: Some(live),
        ..routine(home, Schedule::At { at }, "Plan the day")
    };
    let daily = routine(home, daily_far_off(), "Sum up");
    for routine in [&ahead, &daily] {
        let re = world.request(None, Request::Routine(routine.clone()));
        world.answered(re).await;
    }
    for routine in [&ahead, &daily] {
        let run_now = Request::RunRoutine {
            routine: routine.id,
        };
        let re = world.request(None, run_now);
        world.answered(re).await;
        assert_eq!(ack(&world, re), Some(Outcome::Done));
        let ran = world.model().last_run(&routine.id);
        assert!(ran.is_some_and(|ran| now < ran && ran < at), "{ran:?}");
    }
    let ran = ["user: Plan the day", "assistant: Ran"];
    world.path_is(live, &[planned, ran].concat()).await;
    ended(&world, live).await;
    let summed = world
        .until("the run's chat", |model| chat_starting(model, "Sum up"))
        .await;
    world
        .path_is(summed, &["user: Sum up", "assistant: Ran"])
        .await;
    ended(&world, summed).await;

    world.path_is(live, &[planned, ran, ran].concat()).await;
    ended(&world, live).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    running.stop().await;
    let model = world.model();
    assert_eq!(model.last_run(&ahead.id), Some(at));
    assert_eq!(model.chats().count(), 2);
    for routine in [&ahead, &daily] {
        assert_eq!(routine_records(&world, routine.id), 1);
    }
}

/// A routine that is off, run by hand, is tried: the try goes as a run does
/// and counts as none. Nobody attends it, and it asks or goes ahead as the
/// routine's `auto` says, whatever the account's mode, here `ask`. It posts
/// in the routine's chat while that is live, else in a new chat, its message
/// in the routine's zone over the user's. The routine stays off, with no
/// last run, and the home writes it no record, so turned on it runs the
/// occurrence it missed, as if never tried.
#[tokio::test(flavor = "multi_thread")]
async fn a_routine_that_is_off_is_tried_by_hand() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    ask_settings(&mut world);
    let new_york = "America/New_York";
    set_about(&mut world, None, Some(new_york));
    let replies = ["Noted", "Tried", "Tried", "Ran"];
    let scripts = replies.map(|reply| vec![say(reply)]).into();
    let (running, scripted) = world.start(scripts).await;
    let notes = notes(&mut world).await;

    let paris = Schedule::Cron {
        expr: "0 9 * * *".to_owned(),
        tz: "Europe/Paris".to_owned(),
    };
    let ahead = Routine {
        chat: Some(notes),
        enabled: false,
        auto: true,
        ..routine(home, paris, "Plan the day")
    };
    let at = time::now_ms() - 60_000;
    let missed = Routine {
        enabled: false,
        ..routine(home, Schedule::At { at }, "Sum up")
    };
    for routine in [&ahead, &missed] {
        let re = world.request(None, Request::Routine(routine.clone()));
        world.answered(re).await;
    }

    // In the routine's chat, which is live, in the routine's zone.
    let tried = try_by_hand(&mut world, &ahead).await;
    assert_eq!(tried, notes);
    let planned = ["user: Plan the day", "assistant: Tried"];
    world.path_is(notes, &[NOTES, planned].concat()).await;
    ended(&world, notes).await;
    let expected = [new_york, "Europe/Paris"].map(|zone| Some(zone.to_owned()));
    assert_eq!(zones(&world.model(), &notes), expected);

    // In a new chat, as the routine posts to none.
    let tried = try_by_hand(&mut world, &missed).await;
    world
        .path_is(tried, &["user: Sum up", "assistant: Tried"])
        .await;
    ended(&world, tried).await;

    let model = world.model();
    for routine in [&ahead, &missed] {
        assert_eq!(model.routine(&routine.id), Some(routine));
        assert_eq!(routine_records(&world, routine.id), 1);
        assert_eq!(model.last_run(&routine.id), None);
        assert_eq!(runs(&world, routine.id), 0);
    }
    assert_eq!(attended(&scripted), [true, false, false]);
    assert_eq!(modes(&scripted), [Mode::Ask, Mode::Auto, Mode::Ask]);

    // Turned on, it runs the occurrence it missed, in a chat of its own.
    let on = Routine {
        enabled: true,
        ..missed.clone()
    };
    let re = world.request(None, Request::Routine(on));
    world.answered(re).await;
    world
        .until("the run", |model| {
            (model.last_run(&missed.id) == Some(at)).then_some(())
        })
        .await;
    all_ended(&world).await;
    let model = world.model();
    let ran = model
        .chats()
        .find(|chat| ![notes, tried].contains(&chat.id));
    let ran = ran.expect("The run's chat").id;
    world
        .path_is(ran, &["user: Sum up", "assistant: Ran"])
        .await;
    assert_eq!(runs(&world, missed.id), 1);
    assert_eq!(attended(&scripted), [true, false, false, false]);
    world.assert_clean().await;
    running.stop().await;
}

/// A run by hand of a routine that is unknown, deleted or another home's,
/// or one that names a chat, is refused in plain words, and the home writes
/// nothing else.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_by_hand_refused() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let (running, _) = world.start(vec![vec![say("Noted")]]).await;
    let chat = chat_id();
    world.new_chat(chat, "Notes");
    world
        .path_is(chat, &["user: Notes", "assistant: Noted"])
        .await;
    ended(&world, chat).await;
    let other = HomeId::from_rng(&mut SysRng::new());
    world
        .device
        .add_home(&world.backend, other, HomeKind::Machine, "Other");
    let mut as_other =
        Device::as_home(&world.account, other, HomeKind::Machine);

    let on = routine(home, daily_far_off(), "On");
    let deleted = Routine {
        deleted: true,
        ..routine(home, daily_far_off(), "Deleted")
    };
    let theirs = routine(other, daily_far_off(), "Theirs");
    for routine in [&on, &deleted] {
        let re = world.request(None, Request::Routine(routine.clone()));
        world.answered(re).await;
    }
    let body = Body::Routine {
        routine: theirs.clone(),
        re: None,
    };
    as_other.write(&world.backend, body);
    world.read_by(&running).await;

    let records = world.backend.log().len();
    let unknown = RoutineId::from_rng(&mut SysRng::new());
    let none = "That routine isn't on this home";
    let cases = [
        (None, unknown, none),
        (None, deleted.id, none),
        (None, theirs.id, none),
        (Some(chat), on.id, "Not a request about a chat"),
    ];
    for (chat, routine, words) in cases {
        let re = world.request(chat, Request::RunRoutine { routine });
        world.answered(re).await;
        let message = words.to_owned();
        let failed = Outcome::Failed { message };
        assert_eq!(ack(&world, re), Some(failed));
    }
    running.stop().await;
    // Each request, and its ack.
    assert_eq!(world.backend.log().len(), records + 2 * cases.len());
    assert_eq!(world.model().chats().count(), 1);
    assert_eq!(world.model().last_run(&on.id), None);
}

/// Asks to run a routine that its home reads together, here from two
/// devices, make one run, which answers them all, or, of a routine that is
/// off, one try. An ask after that run makes another, and an ask of another
/// routine makes its own.
#[tokio::test(flavor = "multi_thread")]
async fn asks_read_together_make_one_run() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let report = routine(home, daily_far_off(), "Report");
    let tidy = routine(home, daily_far_off(), "Tidy");
    let off = Routine {
        enabled: false,
        ..routine(home, daily_far_off(), "Off")
    };
    let saved = [&report, &tidy, &off].map(|routine| Body::Routine {
        routine: routine.clone(),
        re: None,
    });
    world.write_as_home(saved.into());

    // Two devices ask for one routine, and for the one that is off, and one
    // for the other, before the home reads any.
    let mut other = Device::new(&world.account);
    let ask = |routine: &Routine| Request::RunRoutine {
        routine: routine.id,
    };
    let asks = [
        world.request(None, ask(&report)),
        other.write(&world.backend, world.asks(None, ask(&report))),
        world.request(None, ask(&tidy)),
        world.request(None, ask(&off)),
        other.write(&world.backend, world.asks(None, ask(&off))),
    ];
    let scripts = iter::repeat_n(vec![say("Ran")], 5).collect();
    let (running, _) = world.start(scripts).await;
    for re in asks {
        world.answered(re).await;
        assert_eq!(ack(&world, re), Some(Outcome::Done));
    }
    assert_eq!(runs(&world, report.id), 1);
    assert_eq!(runs(&world, tidy.id), 1);
    assert_eq!((runs(&world, off.id), tries(&world, off.id)), (0, 1));

    let again = world.request(None, ask(&report));
    world.answered(again).await;
    assert_eq!(ack(&world, again), Some(Outcome::Done));
    assert_eq!(runs(&world, report.id), 2);
    all_ended(&world).await;
    running.stop().await;
}

/// An occurrence that comes due while an ask to run its routine waits is
/// left to the run by hand, so the two make one run.
#[tokio::test(flavor = "multi_thread")]
async fn a_due_occurrence_is_left_to_a_run_by_hand() {
    // A machine leaves no alarm before it runs what is due.
    let mut world = World::new(HomeKind::Machine).await;
    let home = world.home;
    auto_settings(&mut world);
    let at = time::now_ms() - 60_000;
    let due = routine(home, Schedule::At { at }, "Catch up");
    world.write_as_home(vec![Body::Routine {
        routine: due.clone(),
        re: None,
    }]);
    // The lane answers a routine request first, so that the scheduler
    // comes to the occurrence while the ask waits.
    let other = routine(home, daily_far_off(), "Other");
    world.request(None, Request::Routine(other));
    let asked = world.request(None, Request::RunRoutine { routine: due.id });

    let scripts = iter::repeat_n(vec![say("Caught up")], 2).collect();
    let (running, _) = world.start(scripts).await;
    world.answered(asked).await;
    assert_eq!(ack(&world, asked), Some(Outcome::Done));
    all_ended(&world).await;
    running.stop().await;
    assert_eq!(runs(&world, due.id), 1);
    let ran = world.model().last_run(&due.id);
    assert!(ran.is_some_and(|ran| ran > at), "{ran:?}");
}

/// A routine's run that deletes its own routine, as one that follows an
/// order does once the order has arrived, needs no approval in "Go ahead
/// without asking" mode and ends as done with its reply. The routine is
/// gone, so the home leaves no alarm for it, and nothing is refused or
/// logged as an error.
// One thread runs every task, so that each logs where the test reads.
#[tokio::test]
async fn a_run_deletes_its_own_routine() {
    let (lines, _logging) = Lines::capture();
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let daily = routine(home, daily_far_off(), "Follow my order");
    let id = daily.id;
    let delete = json!({ "id": id }).to_string();
    let reply = "It has arrived, so I deleted this routine.";
    let replies = [
        Reply::calls("", &[("d1", "delete_routine", delete.as_str())]),
        Reply::text(reply),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let re = world.request(None, Request::Routine(daily.clone()));
    world.answered(re).await;
    let next = schedule::next_fire(&daily, time::now_ms()).unwrap() / 1000;
    world
        .until("its alarm", |_| {
            (world.backend.alarm(&home) == Some(Some(next))).then_some(())
        })
        .await;

    let re = world.request(None, Request::RunRoutine { routine: id });
    world.answered(re).await;
    let chat = world
        .until("the run's chat", |model| {
            chat_starting(model, "Follow my order")
        })
        .await;
    ended(&world, chat).await;
    let deleted = format!("result d1: Deleted routine {id}");
    let said = format!("assistant: {reply}");
    let path = [
        "user: Follow my order",
        "assistant: ",
        "call d1",
        deleted.as_str(),
        said.as_str(),
    ];
    world.path_is(chat, &path).await;

    assert!(world.model().routine(&id).is_none());
    world
        .until("no alarm", |_| {
            (world.backend.alarm(&home) == Some(None)).then_some(())
        })
        .await;
    world.assert_clean().await;
    running.stop().await;
    assert_eq!(runs(&world, id), 1);
    // The ask to run the routine, and the run. The routine's record
    // answers the request that made it.
    let outcomes = test_utils::records(&world.backend, &world.account)
        .into_iter()
        .filter_map(|record| match record.body {
            Body::Ack { outcome, .. } => Some(outcome),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(outcomes, vec![Outcome::Done; 2]);
    let lines = lines.lines();
    let stopped = |line: &String| line.ends_with("Stopping");
    assert!(lines.iter().any(stopped), "{lines:#?}");
    let failed =
        |line: &String| line.contains(" ERROR ") || line.contains("panicked");
    assert!(!lines.iter().any(failed), "{lines:#?}");
}

/// A message that a routine's run sent, once answered, is edited as a
/// person's is: the edit is a second version beside it, the person's, which
/// a turn they attend answers, and the first stays the run's. The routine's
/// next run goes on from the edit's answer, and its record stays as the
/// person saved it.
#[tokio::test(flavor = "multi_thread")]
async fn a_runs_message_is_edited_as_a_persons() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let replies = ["Noted", "Watered", "Watered the ferns", "Watered again"];
    let scripts = replies.map(|reply| vec![say(reply)]).into();
    let (running, scripted) = world.start(scripts).await;
    let notes = notes(&mut world).await;
    let plants =
        save(&mut world, daily_far_off(), Some(notes), "Water the plants")
            .await;

    let ran = run_by_hand(&mut world, &plants).await;
    let watered = ["user: Water the plants", "assistant: Watered"];
    world.path_is(notes, &[NOTES, watered].concat()).await;
    ended(&world, notes).await;
    let message = user_node(&world.model(), &notes, &plants.prompt).unwrap();

    let edit = edit(&mut world, notes, message, "Water the ferns");
    world.answered(edit).await;
    assert_eq!(ack(&world, edit), Some(Outcome::Done));
    let edited = ["user: Water the ferns", "assistant: Watered the ferns"];
    world.path_is(notes, &[NOTES, edited].concat()).await;

    // Two versions under the reply before them: the run's, which keeps its
    // answer, and the person's.
    let model = world.model();
    let ferns = user_node(&model, &notes, "Water the ferns").unwrap();
    let noted = model.node(&message).unwrap().node.parent.unwrap();
    assert_eq!(model.node(&noted).unwrap().children, [message, ferns]);
    assert_eq!(under(&model, message), ["assistant: Watered"]);
    assert_eq!(
        sender(&model, message),
        (WriterId::from(home), Some(ran.re))
    );
    assert_eq!(sender(&model, ferns), (world.device.writer, Some(edit)));
    assert_eq!(attended(&scripted), [true, false, true]);

    // The routine runs again, from the edit's answer.
    let again = run_by_hand(&mut world, &plants).await;
    let watered = ["user: Water the plants", "assistant: Watered again"];
    world
        .path_is(notes, &[NOTES, edited, watered].concat())
        .await;
    ended(&world, notes).await;
    assert_eq!(ack(&world, again.re), Some(Outcome::Done));
    assert_kept(&world, &[(&plants, 2, again.at)]).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A rewind to before a message that a routine's run sent, once answered,
/// goes as one before a person's: to the reply before it, or, where the
/// message is its chat's first, to the empty chat. Each routine's next run
/// goes on from there in the chat it posts to, or, posting to none, in a
/// new chat, and its record stays as the person saved it.
#[tokio::test(flavor = "multi_thread")]
async fn a_rewind_before_a_runs_message_goes_as_before_a_persons() {
    let mut world = World::new(HomeKind::Cloud).await;
    auto_settings(&mut world);
    let replies = ["Noted", "Watered", "Fed", "Watered again", "Fed again"];
    let scripts = replies.map(|reply| vec![say(reply)]).into();
    let (running, _) = world.start(scripts).await;
    let notes = notes(&mut world).await;
    let daily = daily_far_off();
    let plants =
        save(&mut world, daily.clone(), Some(notes), "Water the plants").await;
    let cat = save(&mut world, daily, None, "Feed the cat").await;

    // In the chat the routine posts to, back to the reply before it.
    run_by_hand(&mut world, &plants).await;
    let watered = ["user: Water the plants", "assistant: Watered"];
    world.path_is(notes, &[NOTES, watered].concat()).await;
    ended(&world, notes).await;
    let model = world.model();
    let message = user_node(&model, &notes, &plants.prompt).unwrap();
    let noted = model.node(&message).unwrap().node.parent;
    let rewind = world.request(Some(notes), Request::SetHead { head: noted });
    world.answered(rewind).await;
    world.path_is(notes, &NOTES).await;

    // In its own chat, whose first message it is, back to the empty chat.
    let fed = run_by_hand(&mut world, &cat).await;
    world
        .path_is(fed.chat, &["user: Feed the cat", "assistant: Fed"])
        .await;
    ended(&world, fed.chat).await;
    let rewind = world.request(Some(fed.chat), Request::SetHead { head: None });
    world.answered(rewind).await;
    world.path_is(fed.chat, &[]).await;
    assert!(world.model().chat(&fed.chat).is_some());

    // Each runs again from there: beside the message rewound past, and in a
    // new chat, which leaves the emptied one as it is.
    let watered = run_by_hand(&mut world, &plants).await;
    let again = ["user: Water the plants", "assistant: Watered again"];
    world.path_is(notes, &[NOTES, again].concat()).await;
    ended(&world, notes).await;
    let model = world.model();
    let rerun = model.path(&notes)[2].id;
    let siblings = &model.node(&noted.unwrap()).unwrap().children;
    assert_eq!(*siblings, [message, rerun]);
    let fed_again = run_by_hand(&mut world, &cat).await;
    assert_ne!(fed_again.chat, fed.chat);
    let again = ["user: Feed the cat", "assistant: Fed again"];
    world.path_is(fed_again.chat, &again).await;
    ended(&world, fed_again.chat).await;
    world.path_is(fed.chat, &[]).await;

    let kept = [(&plants, 2, watered.at), (&cat, 2, fed_again.at)];
    assert_kept(&world, &kept).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A move of the chat's head while a routine's run is still answering stops
/// the run as the person's stop does: it ends as stopped, keeping what it
/// had said. Then the move goes as for a person's message: an edit of the
/// run's message, its chat's first, and a rewind to before it in the chat
/// it posts to. Each routine is left as a stopped run leaves it, runs again
/// from where its head now is, and a restart runs nothing again.
#[tokio::test(flavor = "multi_thread")]
async fn a_head_move_stops_a_run_as_a_stop_does() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let busy = || vec![say("Busy"), Step::Wait, say("Never said")];
    let scripts = vec![
        vec![say("Noted")],
        busy(),
        busy(),
        vec![say("Fed the dog")],
        busy(),
        vec![say("Watered")],
        vec![say("Fed")],
    ];
    let (running, scripted) = world.start(scripts).await;
    let notes = notes(&mut world).await;
    let daily = daily_far_off();
    let cat = save(&mut world, daily.clone(), None, "Feed the cat").await;
    let busy_cat = ["user: Feed the cat", "assistant: Busy"];

    // The person's stop, which the moves below match.
    let stopped = run_by_hand(&mut world, &cat).await;
    world.path_is(stopped.chat, &busy_cat).await;
    running.home.stop(stopped.chat, None);
    world.answered(stopped.re).await;
    assert_eq!(ack(&world, stopped.re), Some(Outcome::Stopped));
    world.path_is(stopped.chat, &busy_cat).await;
    assert_kept(&world, &[(&cat, 1, stopped.at)]).await;

    // An edit of the run's message, its chat's first.
    let edited = run_by_hand(&mut world, &cat).await;
    world.path_is(edited.chat, &busy_cat).await;
    let message = user_node(&world.model(), &edited.chat, &cat.prompt).unwrap();
    let edit = edit(&mut world, edited.chat, message, "Feed the dog");
    world.answered(edit).await;
    assert_eq!(ack(&world, edited.re), Some(Outcome::Stopped));
    assert_eq!(ack(&world, edit), Some(Outcome::Done));
    let dog = ["user: Feed the dog", "assistant: Fed the dog"];
    world.path_is(edited.chat, &dog).await;
    let model = world.model();
    let fed_dog = user_node(&model, &edited.chat, "Feed the dog").unwrap();
    assert_eq!(model.node(&fed_dog).unwrap().node.parent, None);
    assert_eq!(under(&model, message), ["assistant: Busy"]);
    let run_sent = (WriterId::from(home), Some(edited.re));
    assert_eq!(sender(&model, message), run_sent);
    assert_eq!(sender(&model, fed_dog), (world.device.writer, Some(edit)));
    assert_kept(&world, &[(&cat, 2, edited.at)]).await;

    // A rewind to before the run's message, in the chat it posts to.
    let plants = save(&mut world, daily, Some(notes), "Water the plants").await;
    let rewound = run_by_hand(&mut world, &plants).await;
    let busy_plants = ["user: Water the plants", "assistant: Busy"];
    world.path_is(notes, &[NOTES, busy_plants].concat()).await;
    let model = world.model();
    let message = user_node(&model, &notes, &plants.prompt).unwrap();
    let noted = model.node(&message).unwrap().node.parent;
    let rewind = world.request(Some(notes), Request::SetHead { head: noted });
    world.answered(rewind).await;
    assert_eq!(ack(&world, rewound.re), Some(Outcome::Stopped));
    world.path_is(notes, &NOTES).await;
    assert_eq!(under(&world.model(), message), ["assistant: Busy"]);
    let kept = [(&cat, 2, edited.at), (&plants, 1, rewound.at)];
    assert_kept(&world, &kept).await;

    // Each runs again from where its head now is.
    let watered = run_by_hand(&mut world, &plants).await;
    let again = ["user: Water the plants", "assistant: Watered"];
    world.path_is(notes, &[NOTES, again].concat()).await;
    ended(&world, notes).await;
    let fed = run_by_hand(&mut world, &cat).await;
    let again = ["user: Feed the cat", "assistant: Fed"];
    world.path_is(fed.chat, &again).await;
    ended(&world, fed.chat).await;
    let turns = [true, false, false, true, false, false, false];
    assert_eq!(attended(&scripted), turns);
    let kept = [(&cat, 3, fed.at), (&plants, 2, watered.at)];
    assert_kept(&world, &kept).await;
    world.assert_clean().await;

    // Started again, the home runs nothing more.
    running.stop().await;
    let records = world.backend.log().len();
    let (running, _) = world.start(Vec::new()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    running.stop().await;
    assert_eq!(world.backend.log().len(), records);
}

/// A routine's run into a chat whose turn a person opened joins none of
/// that turn: the run waits, and so does a message the person sends after
/// it, as the log orders them. Once the person's turn ends, the run opens a
/// turn of its own, which nobody attends and whose note names its routine,
/// and then the message opens one that the person attends.
#[tokio::test(flavor = "multi_thread")]
async fn a_run_waits_for_a_persons_turn() {
    let mut world = World::new(HomeKind::Cloud).await;
    auto_settings(&mut world);
    let scripts = vec![
        vec![say("Noted")],
        vec![say("Thinking"), Step::Wait],
        vec![say("Watered")],
        vec![say("Planned")],
    ];
    let (running, scripted) = world.start(scripts).await;
    let notes = notes(&mut world).await;
    let (daily, prompt) = (daily_far_off(), "Water the plants");
    let plants = save(&mut world, daily, Some(notes), prompt).await;
    world.send(notes, "Plan the week");
    let thinking = ["user: Plan the week", "assistant: Thinking"];
    let thinking = [NOTES, thinking].concat();
    world.path_is(notes, &thinking).await;

    let watered = run_by_hand(&mut world, &plants).await;
    world.send(notes, "And the weekend?");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(path(&world.model(), &notes), thinking);
    assert_eq!(scripted.turns().len(), 2);

    running.home.stop(notes, None);
    let after = [
        "user: Water the plants",
        "assistant: Watered",
        "user: And the weekend?",
        "assistant: Planned",
    ];
    let all = [&thinking[..], &after[..]].concat();
    world.path_is(notes, &all).await;
    ended(&world, notes).await;
    assert_eq!(ack(&world, watered.re), Some(Outcome::Done));
    assert_eq!(attended(&scripted), [true, true, false, true]);
    let turns = scripted.turns();
    let run_notes = turns[2].runs.values().collect::<Vec<_>>();
    assert_eq!(run_notes, [&RunOf::Routine { name: None }]);
    world.assert_clean().await;
    running.stop().await;
}

/// A message a person sends while a routine's run is open in its chat
/// joins none of the run's turn, which goes in the routine's `auto` mode
/// and which nobody attends. The message waits, and once the run's turn
/// ends, it opens a turn of its own, which the person attends in the
/// account's `ask` mode.
#[tokio::test(flavor = "multi_thread")]
async fn a_persons_message_waits_for_a_runs_turn() {
    let mut world = World::new(HomeKind::Cloud).await;
    ask_settings(&mut world);
    let scripts = vec![
        vec![say("Noted")],
        vec![say("Watering"), Step::Wait],
        vec![say("Planned")],
    ];
    let (running, scripted) = world.start(scripts).await;
    let notes = notes(&mut world).await;
    let plants = Routine {
        chat: Some(notes),
        auto: true,
        ..routine(world.home, daily_far_off(), "Water the plants")
    };
    let re = world.request(None, Request::Routine(plants.clone()));
    world.answered(re).await;
    let ran = run_by_hand(&mut world, &plants).await;
    let watering = ["user: Water the plants", "assistant: Watering"];
    let watering = [NOTES, watering].concat();
    world.path_is(notes, &watering).await;

    world.send(notes, "Plan the week");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(path(&world.model(), &notes), watering);

    running.home.stop(notes, None);
    let planned = ["user: Plan the week", "assistant: Planned"];
    let all = [&watering[..], &planned[..]].concat();
    world.path_is(notes, &all).await;
    ended(&world, notes).await;
    assert_eq!(ack(&world, ran.re), Some(Outcome::Stopped));
    assert_eq!(modes(&scripted), [Mode::Ask, Mode::Auto, Mode::Ask]);
    assert_eq!(attended(&scripted), [true, false, true]);
    world.assert_clean().await;
    running.stop().await;
}

/// A message a person sends while a routine's run waits at its gate waits
/// too, as the run's turn takes no message: the gate stays open and the
/// message pending. Once the person approves the call, the run goes on, and
/// then the message opens a turn of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_behind_a_gated_run_waits() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    ask_settings(&mut world);
    let scripts = vec![
        vec![say("Noted")],
        vec![gated("c1", "pay")],
        vec![say("Paid")],
        vec![say("Planned")],
    ];
    let (running, scripted) = world.start(scripts).await;
    let notes = notes(&mut world).await;
    let (daily, prompt) = (daily_far_off(), "Pay the rent");
    let rent = save(&mut world, daily, Some(notes), prompt).await;
    let ran = run_by_hand(&mut world, &rent).await;
    let call = world
        .until("the run at its gate", |model| {
            Some(model.awaited(&notes)?.id)
        })
        .await;

    let send = world.send(notes, "Plan the week");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let model = world.model();
    assert_eq!(model.awaited(&notes).map(|node| node.id), Some(call));
    let waiting = model
        .pending(&home)
        .any(|pending| pending.re == send && pending.user_node.is_none());
    assert!(waiting);

    world.approve(notes, call, true);
    ended(&world, notes).await;
    let shown = path(&world.model(), &notes);
    let tail = [
        "assistant: Paid",
        "user: Plan the week",
        "assistant: Planned",
    ];
    assert_eq!(&shown[shown.len() - 3..], tail);
    assert_eq!(ack(&world, ran.re), Some(Outcome::Done));
    assert_eq!(ack(&world, send), Some(Outcome::Done));
    assert_eq!(attended(&scripted), [true, false, false, true]);
    world.assert_clean().await;
    running.stop().await;
}

/// What the agent remembers in a turn that answers a run, which only a
/// turn the user attends may.
const NOTE: &str = "Wears small";

/// The model's replies in a turn that remembers [`NOTE`].
fn remembers() -> [Reply; 2] {
    let input = format!(r#"{{"note": "{NOTE}"}}"#);
    let call = Reply::calls("", &[("m1", "remember", &input)]);
    [call, Reply::text("Noted")]
}

/// Has the home run a new routine of `prompt` at once, and waits until the
/// run ends, done: its chat.
async fn run_to_its_end(world: &mut World, prompt: &str) -> ChatId {
    let now = Schedule::At { at: time::now_ms() };
    let routine = routine(world.home, now, prompt);
    let id = routine.id;
    let re = world.request(None, Request::Routine(routine));
    world.answered(re).await;
    let chat = world
        .until("the run's chat", |model| chat_starting(model, prompt))
        .await;
    ended(world, chat).await;
    let records = test_utils::records(&world.backend, &world.account);
    let run = records.iter().find(|record| match &record.body {
        Body::Request { run: Some(run), .. } => run.routine == id,
        _ => false,
    });
    let run = run.expect("The run").as_ref();
    assert_eq!(ack(world, run), Some(Outcome::Done));
    chat
}

/// Has the user answer `answer` in `chat`, in a turn that goes as
/// [`remembers`] says, and checks that the memory changed: the user attends
/// the turn.
async fn answer_attended(world: &mut World, chat: ChatId, answer: &str) {
    let re = world.send(chat, answer);
    world.answered(re).await;
    assert_eq!(ack(world, re), Some(Outcome::Done));
    let model = world.model();
    let path = path(&model, &chat);
    assert_eq!(path.last().map(String::as_str), Some("assistant: Noted"));
    assert_eq!(texts(model.memory(&world.home).unwrap()), [NOTE]);
}

/// Waits until no turn of `chat` runs.
pub(super) async fn ended(world: &World, chat: ChatId) {
    world
        .until("the turn's end", |model| {
            (!model.running(&chat)).then_some(())
        })
        .await;
}

/// Waits until no turn of any chat runs.
async fn all_ended(world: &World) {
    world
        .until("the turns' end", |model| {
            let running = model.chats().any(|chat| model.running(&chat.id));
            (!running).then_some(())
        })
        .await;
}

/// Has a device run `routine`, which is off, by hand: the chat that its
/// try, a request with no run, posts to, or creates.
async fn try_by_hand(world: &mut World, routine: &Routine) -> ChatId {
    let run_now = Request::RunRoutine {
        routine: routine.id,
    };
    let asked = world.request(None, run_now);
    world.answered(asked).await;
    assert_eq!(ack(world, asked), Some(Outcome::Done));
    let records = test_utils::records(&world.backend, &world.account);
    let tried = records.iter().rev().find_map(|record| match &record.body {
        Body::Request {
            chat,
            request,
            run: None,
            trial: Some(id),
            ..
        } if *id == routine.id => chat.or(request.creates()),
        _ => None,
    });
    tried.expect("The try")
}

/// Waits until `routine`'s record names `chat`.
async fn posts_in(world: &World, routine: &Routine, chat: ChatId) {
    world
        .until("the routine to name its chat", |model| {
            let found = model.routine(&routine.id)?;
            (found.chat == Some(chat)).then_some(())
        })
        .await;
}

/// How many runs of routine `id` the log has.
pub(super) fn runs(world: &World, id: RoutineId) -> usize {
    test_utils::records(&world.backend, &world.account)
        .into_iter()
        .filter(|record| match &record.body {
            Body::Request { run: Some(run), .. } => run.routine == id,
            _ => false,
        })
        .count()
}

/// How many tries of routine `id` the log has.
fn tries(world: &World, id: RoutineId) -> usize {
    test_utils::records(&world.backend, &world.account)
        .into_iter()
        .filter(|record| match &record.body {
            Body::Request { trial, .. } => *trial == Some(id),
            _ => false,
        })
        .count()
}

/// How many `routine` records of routine `id` the log has.
pub(super) fn routine_records(world: &World, id: RoutineId) -> usize {
    test_utils::records(&world.backend, &world.account)
        .into_iter()
        .filter(|record| match &record.body {
            Body::Routine { routine, .. } => routine.id == id,
            _ => false,
        })
        .count()
}

// --- A run's message, edited and rewound --- //

/// The path of the person's chat that [`notes`] starts.
const NOTES: [&str; 2] = ["user: Notes", "assistant: Noted"];

/// Starts the person's chat "Notes", answered "Noted", and waits until its
/// turn ends.
async fn notes(world: &mut World) -> ChatId {
    let chat = chat_id();
    world.new_chat(chat, "Notes");
    world.path_is(chat, &NOTES).await;
    ended(world, chat).await;
    chat
}

/// Saves a routine of `prompt` on `schedule`, posting to `chat` if given,
/// as a device does.
async fn save(
    world: &mut World,
    schedule: Schedule,
    chat: Option<ChatId>,
    prompt: &str,
) -> Routine {
    let routine = Routine {
        chat,
        ..routine(world.home, schedule, prompt)
    };
    let re = world.request(None, Request::Routine(routine.clone()));
    world.answered(re).await;
    routine
}

/// A run of a routine, as the log has it.
pub(super) struct Ran {
    /// Its request.
    pub re: RecordRef,
    /// The occurrence it runs.
    at: u64,
    /// The chat it posts to, or creates.
    chat: ChatId,
}

/// Has a device run `routine` by hand: the run.
pub(super) async fn run_by_hand(world: &mut World, routine: &Routine) -> Ran {
    let run_now = Request::RunRoutine {
        routine: routine.id,
    };
    let asked = world.request(None, run_now);
    world.answered(asked).await;
    assert_eq!(ack(world, asked), Some(Outcome::Done));
    let records = test_utils::records(&world.backend, &world.account);
    let ran = records.iter().rev().find_map(|record| match &record.body {
        Body::Request {
            chat,
            request,
            run: Some(run),
            ..
        } if run.routine == routine.id => Some(Ran {
            re: record.as_ref(),
            at: run.at,
            chat: chat.or(request.creates())?,
        }),
        _ => None,
    });
    ran.expect("The run")
}

/// Asks to edit `chat`'s message `node` to `text`, as a device does.
fn edit(
    world: &mut World,
    chat: ChatId,
    node: NodeId,
    text: &str,
) -> RecordRef {
    let edit = Request::Edit {
        node,
        text: text.to_owned(),
        attachments: Vec::new(),
        tz: None,
    };
    world.request(Some(chat), edit)
}

/// The writer of message `node`, and the request it names.
fn sender(model: &Model, node: NodeId) -> (WriterId, Option<RecordRef>) {
    match &model.node(&node).unwrap().node.payload {
        Payload::User { author, from, .. } => (*author, *from),
        _ => panic!("Not a message"),
    }
}

/// The nodes right under `node`, described.
fn under(model: &Model, node: NodeId) -> Vec<String> {
    let children = &model.node(&node).unwrap().children;
    children
        .iter()
        .map(|child| describe(&model.node(child).unwrap().node))
        .collect()
}

/// Whether a person attended each turn `harness` ran, in order.
fn attended(harness: &ScriptedHarness) -> Vec<bool> {
    let turns = harness.turns();
    turns.into_iter().map(|turn| !turn.unattended).collect()
}

/// Checks each of `routines`, with how many times it ran and its last run's
/// occurrence: it is as the device saved it, on, the home having written it
/// nothing, and the home's alarm is the next of their runs.
async fn assert_kept(world: &World, routines: &[(&Routine, usize, u64)]) {
    let model = world.model();
    for &(routine, times, last) in routines {
        assert_eq!(model.routine(&routine.id), Some(routine));
        assert_eq!(routine_records(world, routine.id), 1);
        assert_eq!(runs(world, routine.id), times);
        assert_eq!(model.last_run(&routine.id), Some(last));
    }
    let next = routines
        .iter()
        .filter_map(|&(routine, _, last)| schedule::next_fire(routine, last))
        .min();
    let alarm = next.map(|next| next / 1000);
    let home = world.home;
    world
        .until("the alarm", |_| {
            (world.backend.alarm(&home) == Some(alarm)).then_some(())
        })
        .await;
}
