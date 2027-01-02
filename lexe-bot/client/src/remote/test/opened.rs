//! A home whose session opened: it shows online from its first message, as
//! it showed until then.

use std::cell::RefCell;

use lexe_bot_core::session::{Run, RunState};

use super::*;

/// A new chat that wakes its home shows the wake until the home greets its
/// session, then the run the greeting reports: never an online home that
/// it waits for, with nothing reported.
#[tokio::test(start_paused = true)]
async fn a_chat_goes_from_the_wake_to_its_run() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    client.dispatch(Intent::Send {
        chat: None,
        text: "Plan a trip".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    let step = WakeStep::Starting;
    let starting = state_is(home, HomeState::Waking { step });
    watch
        .until("the wake's last step", |w| starting(w) && w.chat.is_some())
        .await;
    let id = watch.chat.as_ref().unwrap().id.clone();

    // The home took the turn before its session opened, so its greeting
    // reports the run.
    let run = Run {
        chat: id.parse().unwrap(),
        state: RunState::Thinking,
        error: None,
    };
    let status = ToClient::Status {
        computer: ComputerState::Starting,
        runs: vec![run],
        sandbox: None,
        lexebot: None,
        update: None,
        halted: None,
        disk: None,
        changes_files: false,
        checks_writes: false,
        watches_files: false,
        has_trash: false,
        sets_secret_uses: false,
        stops_through: false,
        sets_effort: false,
        selects_model: false,
        shares_files: false,
        enforces_tee_only: false,
        incognito: false,
        no_computer: false,
        privacy_edit: None,
        reaches_outside_tee: false,
        enclaves: None,
    };
    lexebot_greets(&platform, &client, home, vec![status]);
    let online = online(home);
    let before = RefCell::new(None);
    let waited = Cell::new(false);
    let thinking = |w: &Watch| {
        let chat = w.chat.as_ref().filter(|chat| chat.id == id);
        let shown = w.homes.iter().find(|h| h.id == home.to_string());
        if !online(w) {
            *before.borrow_mut() = shown.map(|home| home.state.clone());
        }
        let waits = chat
            .is_some_and(|chat| chat.pending || chat.run == RunView::Queued);
        waited.set(waited.get() || online(w) && waits);
        online(w) && chat.is_some_and(|chat| chat.run == RunView::Thinking)
    };
    watch.until("the run", thinking).await;
    assert!(!waited.get());
    assert_eq!(before.into_inner(), Some(HomeState::Waking { step }));
}

/// A home shows online from its session's first message, a status or not,
/// and as it showed until then.
#[tokio::test(start_paused = true)]
async fn a_home_shows_online_from_its_first_message() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let chat = a_chat(&client, &platform, &mut watch, home).await;
    client.dispatch(Intent::OpenChat {
        chat: Some(chat.to_string()),
    });

    // A session opened says nothing yet: the device watches the open chat.
    lexebot_greets(&platform, &client, home, Vec::new());
    let (received, sends) = {
        let servers = platform.servers();
        let lexebot = &servers.lexebots[&home];
        (lexebot.received.clone(), lexebot.sends.clone())
    };
    let watching = ToHome::Watch { chat: Some(chat) };
    let opened = || received.lock().unwrap().contains(&watching);
    poll_until("the session open", async || opened()).await;
    let online = online(home);
    let shown = Cell::new(false);
    let watching = watch.until("nothing", |w| {
        shown.set(shown.get() || online(w));
        false
    });
    let _ = tokio::time::timeout(Duration::from_millis(300), watching).await;
    assert!(!shown.get());

    let connections = ToClient::Connections {
        state: ConnectionsState::Unknown,
    };
    sends.lock().unwrap().push(connections);
    watch.until("online", online).await;
}
