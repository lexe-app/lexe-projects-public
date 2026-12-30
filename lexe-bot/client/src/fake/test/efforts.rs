//! The fake's homes follow the rules a real home does for a chat's reasoning
//! effort. What a turn asks its model for, no client sees.

use super::*;
use crate::view::AskedEffortView;

/// The settings `mirror` shows.
fn settings(mirror: &Mirror) -> &SettingsView {
    mirror.settings.as_ref().expect("Shown once ready")
}

/// The cloud home's first chat opened, on a client whose cloud home is
/// awake.
async fn opened() -> (Client, Ui, String) {
    let client = client(Scenario::ConnectionsNone);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let chat = open(&client, &mut ui, "Three days in Lisbon").await;
    (client, ui, chat)
}

/// Opens the chat titled `title`, and returns its id.
async fn open(client: &Client, ui: &mut Ui, title: &str) -> String {
    ui.until("the chats", |m| !m.chats.is_empty()).await;
    let chat = ui.mirror.chats.iter().find(|chat| chat.title == title);
    let chat = chat.expect("Seeded").id.clone();
    client.dispatch(Intent::OpenChat {
        chat: Some(chat.clone()),
    });
    ui.until("open", |m| shown(m).is_some_and(|c| c.id == chat))
        .await;
    chat
}

fn shown(mirror: &Mirror) -> Option<&ChatView> {
    mirror.chat.as_ref()
}

fn set_effort(chat: &str, effort: Option<&str>) -> Intent {
    Intent::SetEffort {
        chat: chat.to_owned(),
        effort: effort.map(str::to_owned),
    }
}

fn set_model(chat: &str, model: &str) -> Intent {
    Intent::SetModel {
        chat: chat.to_owned(),
        model: model.to_owned(),
    }
}

/// Waits until the open chat shows `effort`.
async fn until_effort(ui: &mut Ui, effort: Option<&str>) {
    let what = format!("the effort {effort:?}");
    ui.until(&what, |m| {
        shown(m).is_some_and(|c| c.effort.as_deref() == effort)
    })
    .await;
}

/// Waits until the open chat shows `model`, and returns the effort it shows
/// then.
async fn effort_on(ui: &mut Ui, model: &str) -> Option<String> {
    ui.until(model, |m| {
        shown(m).is_some_and(|c| c.model.as_deref() == Some(model))
    })
    .await;
    shown(&ui.mirror).unwrap().effort.clone()
}

/// Waits for the next error, and returns its words.
async fn refusal(ui: &mut Ui) -> String {
    while ui.errors.is_empty() {
        let next = timeout(Duration::from_secs(600), ui.updates.next());
        let update = next.await.expect("An error").expect("The client lives");
        ui.apply(update);
    }
    ui.errors.remove(0).message
}

/// Sends a new chat's message, asking for `model` and `effort`, as a
/// composer that names no effort, and waits until its home has made the
/// chat; returns its id.
async fn new_chat(
    client: &Client,
    ui: &mut Ui,
    model: Option<&str>,
    effort: Option<&str>,
) -> String {
    send_new_chat(client, ui, model, effort, false).await
}

/// As [`new_chat`], as a composer that names its effort if `names_effort`.
async fn send_new_chat(
    client: &Client,
    ui: &mut Ui,
    model: Option<&str>,
    effort: Option<&str>,
    names_effort: bool,
) -> String {
    let before = shown(&ui.mirror).map(|chat| chat.id.clone());
    client.dispatch(Intent::Send {
        chat: None,
        text: "A quick one".to_owned(),
        model: model.map(str::to_owned),
        effort: effort.map(str::to_owned),
        names_effort,
        attachments: Vec::new(),
        bot: None,
    });
    ui.until("the new chat", |m| {
        shown(m).is_some_and(|c| Some(&c.id) != before.as_ref() && c.held)
    })
    .await;
    shown(&ui.mirror).unwrap().id.clone()
}

/// Has the settings name `effort` for new chats.
async fn choose_effort(client: &Client, ui: &mut Ui, effort: Option<&str>) {
    client.dispatch(Intent::SetNewChatEffort {
        effort: effort.map(str::to_owned),
    });
    ui.until("the setting", |m| {
        let settings = m.settings.as_ref();
        settings.is_some_and(|s| s.effort.as_deref() == effort)
    })
    .await;
}

#[tokio::test]
async fn the_fake_refuses_model_selections() {
    let (client, mut ui, _) = opened().await;
    let before = shown(&ui.mirror).unwrap().model.clone();
    for named in [true, false] {
        let record = client
            .inner()
            .update_account(|a| {
                let chat = a.state.open.unwrap();
                let home = a.state.model.chat(&chat).unwrap().home;
                let body = Body::Request {
                    home,
                    chat: named.then_some(chat),
                    request: Request::SelectModel { intent: None },
                    run: None,
                    trial: None,
                };
                a.state.write(0, body, &a.keys).unwrap()
            })
            .unwrap();
        client.inner().run(vec![Effect::Append(vec![record])]);
        assert!(refusal(&mut ui).await.contains("too old"));
        assert_eq!(shown(&ui.mirror).unwrap().model, before);
    }
}

/// Each model lists the efforts its namesake takes, in order, and one takes
/// none.
#[tokio::test]
async fn the_models_list_their_efforts() {
    let client = client(Scenario::SignedIn);
    let mut ui = Ui::new(&client);
    ui.until("the models", |m| !m.models.is_empty()).await;
    let efforts = |id: &str| {
        let model = ui.mirror.models.iter().find(|model| model.id == id);
        model.expect("Listed").efforts.join(" ")
    };
    assert_eq!(efforts(script::MODEL), "none low high xhigh max");
    assert_eq!(efforts("glm-5.3"), "low high max");
    assert_eq!(efforts("kimi-k3.1-pro"), "low high max");
    assert_eq!(efforts(script::EFFORTLESS_MODEL), "");
}

/// In `model_quiet`, chats and new chats run on the model that takes no
/// effort.
#[tokio::test(start_paused = true)]
async fn a_scenario_shows_a_model_with_no_efforts() {
    let client = client(Scenario::ModelQuiet);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    open(&client, &mut ui, "Three days in Lisbon").await;
    let none = Some(script::EFFORTLESS_MODEL);
    let settings = ui.mirror.settings.as_ref().unwrap();
    assert_eq!(settings.new_chat_model.as_deref(), none);
    assert_eq!(shown(&ui.mirror).unwrap().model.as_deref(), none);
}

/// A chat keeps the effort asked for while it is on a model that lacks it,
/// where its turns run with none, and has it back on one that takes it.
#[tokio::test(start_paused = true)]
async fn a_chat_keeps_an_effort_its_model_lacks() {
    let (client, mut ui, chat) = opened().await;
    client.dispatch(set_effort(&chat, Some("xhigh")));
    until_effort(&mut ui, Some("xhigh")).await;

    for (model, effort) in [
        ("glm-5.3", None),
        (script::EFFORTLESS_MODEL, None),
        (script::MODEL, Some("xhigh")),
    ] {
        client.dispatch(set_model(&chat, model));
        assert_eq!(effort_on(&mut ui, model).await.as_deref(), effort);
    }
}

/// A rename, a chat made a bot and renamed, and a fork each keep the
/// chat's effort, and the fork its model.
#[tokio::test(start_paused = true)]
async fn a_rename_and_a_fork_keep_the_effort() {
    let (client, mut ui, chat) = opened().await;
    client.dispatch(set_model(&chat, "glm-5.3"));
    effort_on(&mut ui, "glm-5.3").await;
    client.dispatch(set_effort(&chat, Some("max")));
    until_effort(&mut ui, Some("max")).await;

    let titled = |title: &'static str| {
        move |m: &Mirror| shown(m).is_some_and(|c| c.title == title)
    };
    client.dispatch(Intent::Rename {
        chat: chat.clone(),
        title: "Lisbon".to_owned(),
    });
    ui.until("renamed", titled("Lisbon")).await;
    until_effort(&mut ui, Some("max")).await;
    client.dispatch(Intent::SetBot {
        chat: chat.clone(),
        name: Some("Guide".to_owned()),
        color: None,
        shape: None,
        pin: None,
    });
    ui.until("a bot", titled("Guide")).await;
    assert_eq!(shown(&ui.mirror).unwrap().effort.as_deref(), Some("max"));

    client.dispatch(Intent::Fork {
        chat: chat.clone(),
        node: None,
    });
    ui.until("the fork", |m| {
        shown(m).is_some_and(|c| c.id != chat && c.held)
    })
    .await;
    let fork = shown(&ui.mirror).unwrap();
    assert_eq!(fork.model.as_deref(), Some("glm-5.3"));
    assert_eq!(fork.effort.as_deref(), Some("max"));
}

/// A new chat is recorded with its request's effort, else the settings' as
/// they stand then, else none; and with one its model lacks, which it runs
/// with once moved to a model that takes it.
#[tokio::test(start_paused = true)]
async fn a_new_chat_takes_its_requests_effort_or_the_settings() {
    let (client, mut ui, _) = opened().await;
    let effort = |ui: &Ui| shown(&ui.mirror).unwrap().effort.clone();
    new_chat(&client, &mut ui, None, None).await;
    assert_eq!(effort(&ui), None);

    choose_effort(&client, &mut ui, Some("xhigh")).await;
    new_chat(&client, &mut ui, None, None).await;
    assert_eq!(effort(&ui).as_deref(), Some("xhigh"));
    new_chat(&client, &mut ui, None, Some("low")).await;
    assert_eq!(effort(&ui).as_deref(), Some("low"));

    let chat = new_chat(&client, &mut ui, Some("glm-5.3"), None).await;
    assert_eq!(effort(&ui), None);
    // Of the settings as they stood when it was made.
    choose_effort(&client, &mut ui, None).await;
    client.dispatch(set_model(&chat, script::MODEL));
    let moved = effort_on(&mut ui, script::MODEL).await;
    assert_eq!(moved.as_deref(), Some("xhigh"));
    assert!(ui.errors.is_empty(), "{:?}", ui.errors);
}

/// A new chat whose send says the composer named its effort names it
/// outright: with none it runs on its model's default, whatever the settings
/// name.
#[tokio::test(start_paused = true)]
async fn a_new_chat_that_names_its_effort_outright_skips_the_settings() {
    let client = client(Scenario::ConnectionsNone);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let effort = |ui: &Ui| shown(&ui.mirror).unwrap().effort.clone();

    choose_effort(&client, &mut ui, Some("xhigh")).await;
    send_new_chat(&client, &mut ui, None, None, true).await;
    assert_eq!(effort(&ui), None);
    send_new_chat(&client, &mut ui, None, Some("low"), true).await;
    assert_eq!(effort(&ui).as_deref(), Some("low"));
    assert!(ui.errors.is_empty(), "{:?}", ui.errors);
}

/// In `sync_connecting` the sync connects and the settings load for a few
/// seconds, in which the log takes nothing. An effort picked meanwhile
/// shows at once and is pending, and one asked of a chat stays asked for;
/// each is written once the sync is live.
#[tokio::test(start_paused = true)]
async fn a_scenario_reads_the_settings_a_few_seconds_late() {
    let client = client(Scenario::SyncConnecting);
    let start = Instant::now();
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let first = settings(&ui.mirror);
    assert!(first.loading && !first.pending);
    assert_eq!(first.effort.as_deref(), Some("high"));
    assert_eq!(sync_state(&ui.mirror), Some(SyncState::Connecting));
    let chat = open(&client, &mut ui, "Three days in Lisbon").await;

    client.dispatch(Intent::SetNewChatEffort {
        effort: Some("low".to_owned()),
    });
    let low = |m: &Mirror| settings(m).effort.as_deref() == Some("low");
    ui.until("the pick", |m| low(m) && settings(m).pending)
        .await;
    assert!(settings(&ui.mirror).loading);
    client.dispatch(set_effort(&chat, Some("high")));
    let asked = |m: &Mirror| shown(m).is_some_and(|c| c.asked_effort.is_some());
    ui.until("the effort, asked for", asked).await;

    ui.until("the settings, read", |m| !settings(m).loading)
        .await;
    assert!(start.elapsed() >= Ctx::LIVE_AFTER);
    assert_eq!(sync_state(&ui.mirror), Some(SyncState::Live));
    assert!(asked(&ui.mirror));
    let written = |m: &Mirror| !settings(m).pending && !asked(m);
    ui.until("the pick written, and the answer", written).await;
    assert!(low(&ui.mirror));
    assert_eq!(shown(&ui.mirror).unwrap().effort.as_deref(), Some("high"));
}

/// In `sync_slow` the log takes a few seconds to take what this device
/// writes: a setting changed is pending for as long, and a chat shows the
/// effort asked for until its home answers.
#[tokio::test(start_paused = true)]
async fn a_scenario_takes_a_few_seconds_to_take_a_change() {
    let client = client(Scenario::SyncSlow);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let chat = open(&client, &mut ui, "Three days in Lisbon").await;

    let changed = Instant::now();
    client.dispatch(Intent::FixNewChatEffort {
        effort: Some("high".to_owned()),
    });
    ui.until("the change, pending", |m| settings(m).pending)
        .await;
    let fixed = settings(&ui.mirror);
    assert_eq!(fixed.effort.as_deref(), Some("high"));
    assert!(fixed.effort_fixed);
    ui.until("the change, written", |m| !settings(m).pending)
        .await;
    assert!(changed.elapsed() >= Ctx::SLOW);

    let asked = Instant::now();
    client.dispatch(set_effort(&chat, Some("low")));
    let low = Some(AskedEffortView {
        effort: Some("low".to_owned()),
    });
    let waits = |m: &Mirror| shown(m).is_some_and(|c| c.asked_effort == low);
    ui.until("the effort, asked for", waits).await;
    assert_ne!(shown(&ui.mirror).unwrap().effort.as_deref(), Some("low"));
    let answered =
        |m: &Mirror| shown(m).is_some_and(|c| c.asked_effort.is_none());
    ui.until("the answer", answered).await;
    assert!(asked.elapsed() >= Ctx::SLOW);
    assert_eq!(shown(&ui.mirror).unwrap().effort.as_deref(), Some("low"));
}

/// A setting changed while the sync is live is pending for two of the
/// server's answers: the read of the log that a device makes before it
/// writes its settings, then the append.
#[tokio::test(start_paused = true)]
async fn a_setting_changed_is_pending_for_a_read_and_an_append() {
    let client = client(Scenario::SignedIn);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;

    let changed = Instant::now();
    client.dispatch(Intent::FixNewChatEffort {
        effort: Some("high".to_owned()),
    });
    ui.until("the change, pending", |m| settings(m).pending)
        .await;
    ui.until("the change, written", |m| !settings(m).pending)
        .await;
    assert!(settings(&ui.mirror).effort_fixed);
    let pending = changed.elapsed();
    assert!(pending >= Ctx::LATENCY * 2, "{pending:?}");
    assert!(pending < Ctx::LATENCY * 3, "{pending:?}");
}

/// In `effort_fixed` the settings fix the effort for new chats: one picked
/// for a new chat leaves it as it is, until it is unfixed.
#[tokio::test(start_paused = true)]
async fn a_scenario_fixes_the_effort_for_new_chats() {
    let client = client(Scenario::EffortFixed);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let fixed = |m: &Mirror| {
        let settings = settings(m);
        (settings.effort.clone(), settings.effort_fixed)
    };
    let high = Some("high".to_owned());
    assert_eq!(fixed(&ui.mirror), (high.clone(), true));

    let pick = || Intent::SetNewChatEffort {
        effort: Some("low".to_owned()),
    };
    client.dispatch(pick());
    client.dispatch(Intent::UnfixNewChatEffort);
    let unfixed =
        |m: &Mirror| !settings(m).effort_fixed && !settings(m).pending;
    ui.until("unfixed", unfixed).await;
    assert_eq!(fixed(&ui.mirror), (high, false));

    client.dispatch(pick());
    let low = |m: &Mirror| settings(m).effort.as_deref() == Some("low");
    ui.until("the pick", low).await;
}

/// In `effort_refused` the cloud home refuses each `set_effort` a few
/// seconds after it is asked: the chat shows the effort asked for until
/// then, and keeps its own.
#[tokio::test(start_paused = true)]
async fn a_scenario_refuses_each_effort_asked_for() {
    let client = client(Scenario::EffortRefused);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let chat = open(&client, &mut ui, "Three days in Lisbon").await;
    let before = shown(&ui.mirror).unwrap().effort.clone();

    let asked = Instant::now();
    client.dispatch(set_effort(&chat, Some("high")));
    let high = Some(AskedEffortView {
        effort: Some("high".to_owned()),
    });
    let waits = |m: &Mirror| shown(m).is_some_and(|c| c.asked_effort == high);
    ui.until("the effort, asked for", waits).await;

    let words = refusal(&mut ui).await;
    let why = "This model doesn't take that effort.";
    assert!(words.ends_with(why), "{words}");
    assert!(asked.elapsed() >= Ctx::SLOW);
    let answered =
        |m: &Mirror| shown(m).is_some_and(|c| c.asked_effort.is_none());
    ui.until("the answer", answered).await;
    assert_eq!(shown(&ui.mirror).unwrap().effort, before);
}

/// `set_effort` is taken if the model of the chat's next turn takes the
/// effort, and refused otherwise, which leaves the chat's as it was. None
/// is always taken.
#[tokio::test(start_paused = true)]
async fn an_effort_the_model_lacks_is_refused() {
    let (client, mut ui, chat) = opened().await;
    client.dispatch(set_model(&chat, "glm-5.3"));
    effort_on(&mut ui, "glm-5.3").await;
    client.dispatch(set_effort(&chat, Some("high")));
    until_effort(&mut ui, Some("high")).await;

    client.dispatch(set_effort(&chat, Some("xhigh")));
    let words = refusal(&mut ui).await;
    let why = "This model doesn't take that effort.";
    assert!(words.ends_with(why), "{words}");
    let view = shown(&ui.mirror).unwrap();
    assert_eq!(view.effort.as_deref(), Some("high"));
    assert_eq!(view.model.as_deref(), Some("glm-5.3"));

    client.dispatch(set_model(&chat, script::EFFORTLESS_MODEL));
    effort_on(&mut ui, script::EFFORTLESS_MODEL).await;
    client.dispatch(set_effort(&chat, None));
    client.dispatch(set_model(&chat, "glm-5.3"));
    assert_eq!(effort_on(&mut ui, "glm-5.3").await, None);
    assert!(ui.errors.is_empty(), "{:?}", ui.errors);
}

/// `set_effort` is answered while the chat's turn runs, which goes on.
#[tokio::test(start_paused = true)]
async fn an_effort_is_set_during_a_turn() {
    let (client, mut ui, chat) = opened().await;
    client.dispatch(Intent::Send {
        chat: Some(chat.clone()),
        text: "Toil through my notes".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let thinking =
        |m: &Mirror| shown(m).is_some_and(|c| c.run == RunView::Thinking);
    ui.until("the turn", thinking).await;
    // The turn runs until it is stopped.
    client.dispatch(set_effort(&chat, Some("low")));
    until_effort(&mut ui, Some("low")).await;
    assert_ne!(shown(&ui.mirror).unwrap().run, RunView::Idle);

    client.dispatch(Intent::Stop { chat });
    ui.until("stopped", |m| {
        shown(m).is_some_and(|c| c.run == RunView::Idle)
    })
    .await;
    assert_eq!(shown(&ui.mirror).unwrap().effort.as_deref(), Some("low"));
}

/// During a turn, a `set_effort` behind a `set_model` waits for it, and is
/// judged on the model it leaves: taken on one that takes the effort,
/// though the turn's model lacks it, and refused the other way round.
#[tokio::test(start_paused = true)]
async fn an_effort_waits_behind_a_model_asked_before_it() {
    let none = script::EFFORTLESS_MODEL;
    for (from, to, taken) in [(none, "glm-5.3", true), ("glm-5.3", none, false)]
    {
        let (client, mut ui, chat) = opened().await;
        client.dispatch(set_model(&chat, from));
        effort_on(&mut ui, from).await;
        client.dispatch(Intent::Send {
            chat: Some(chat.clone()),
            text: "Toil through my notes".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        ui.until("the turn", |m| {
            shown(m).is_some_and(|c| c.run == RunView::Thinking)
        })
        .await;
        client.dispatch(set_model(&chat, to));
        client.dispatch(set_effort(&chat, Some("high")));
        client.dispatch(Intent::Stop { chat });

        if taken {
            until_effort(&mut ui, Some("high")).await;
            assert!(ui.errors.is_empty(), "{:?}", ui.errors);
        } else {
            let words = refusal(&mut ui).await;
            let why = "This model doesn't take that effort.";
            assert!(words.ends_with(why), "{words}");
        }
        assert_eq!(shown(&ui.mirror).unwrap().model.as_deref(), Some(to));
    }
}

/// A new chat that names no model is recorded with the one it runs on, so a
/// later change of the settings' model moves neither it nor its effort.
#[tokio::test(start_paused = true)]
async fn a_new_chat_keeps_the_model_it_started_on() {
    let (client, mut ui, _) = opened().await;
    new_chat(&client, &mut ui, None, Some("xhigh")).await;
    client.dispatch(Intent::SetSettings {
        model: Some("glm-5.3".to_owned()),
        model_fixed: false,
        mode: ApprovalMode::Ask,
        send: SendMode::Ask,
        memory: true,
    });
    ui.until("the setting", |m| {
        let settings = m.settings.as_ref();
        settings.is_some_and(|s| s.model.as_deref() == Some("glm-5.3"))
    })
    .await;
    let view = shown(&ui.mirror).unwrap();
    assert_eq!(view.model.as_deref(), Some(script::MODEL));
    assert_eq!(view.effort.as_deref(), Some("xhigh"));
}

/// "Work laptop" with an update ready is from before efforts, which only it
/// shows: it refuses `set_effort` as a kind it doesn't know, and ignores a
/// new chat's effort. Restarted into its update, it sets them.
#[tokio::test(start_paused = true)]
async fn a_home_from_before_efforts_sets_none() {
    let client = client(Scenario::UpdateReady);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let laptop = |m: &Mirror| {
        let laptop = m.homes.iter().find(|home| home.name == "Work laptop");
        laptop.expect("Seeded").clone()
    };
    for home in &ui.mirror.homes {
        let older = home.name == "Work laptop";
        assert_eq!(home.lacks_effort, older, "{}", home.name);
    }

    let chat = open(&client, &mut ui, "Weekly report").await;
    client.dispatch(set_effort(&chat, Some("high")));
    let words = refusal(&mut ui).await;
    assert!(words.contains("too old for this request"), "{words}");
    let home = laptop(&ui.mirror).id;
    client.dispatch(Intent::SelectHome { home: home.clone() });
    ui.until("selected", |m| laptop(m).selected).await;
    let made = new_chat(&client, &mut ui, None, Some("high")).await;
    let view = shown(&ui.mirror).unwrap();
    assert_eq!((&view.home, &view.effort), (&home, &None));

    client.dispatch(Intent::UpdateLexebot { home });
    ui.until("updated", |m| !laptop(m).lacks_effort).await;
    client.dispatch(set_effort(&made, Some("high")));
    until_effort(&mut ui, Some("high")).await;
}
