//! An account's first chat, as a UI sees it.

use lexe_bot_core::version;

use super::*;
use crate::view::NewChatView;

/// What a new chat on the cloud home starts from.
fn new_chat(mirror: &Mirror) -> Option<&NewChatView> {
    Some(&cloud_connect(mirror)?.new_chat)
}

fn opening(mirror: &Mirror) -> bool {
    matches!(new_chat(mirror), Some(NewChatView::Opening { .. }))
}

fn from_opening(mirror: &Mirror, text: &str) -> Intent {
    let cloud = cloud_connect(mirror).expect("Seeded");
    Intent::SendFromOpening {
        opening: cloud.new_chat.drawn(cloud.id.clone()),
        text: text.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
    }
}

fn send(chat: Option<String>, text: &str) -> Intent {
    Intent::Send {
        chat,
        text: text.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    }
}

/// A new account's cloud home starts a new chat from the opening. A task
/// pressed starts the first chat, as one marked with the opening: the
/// agent ends its first answer with a next step, and asks the name in its
/// next. A new chat then starts from the plain page.
#[tokio::test(start_paused = true)]
async fn a_new_account_starts_from_the_opening() {
    let client = client(Scenario::FirstChat);
    let mut ui = Ui::new(&client);
    ui.until("the opening", opening).await;
    let Some(NewChatView::Opening {
        greeting, tasks, ..
    }) = new_chat(&ui.mirror).cloned()
    else {
        unreachable!("The opening");
    };
    assert_eq!(greeting, "Hi, I'm your agent. Nice to meet you.");

    client.dispatch(from_opening(&ui.mirror, &tasks[1]));
    let next_step = |b: &BlockContent| finished_with(b, "Shall I connect");
    ui.until("the next step", |m| has(m, next_step)).await;
    let plain =
        |m: &Mirror| matches!(new_chat(m), Some(NewChatView::Plain { .. }));
    assert!(plain(&ui.mirror));

    let chat = ui.mirror.chat.as_ref().map(|chat| chat.id.clone());
    client.dispatch(send(chat, "Thanks"));
    let name = |b: &BlockContent| finished_with(b, "call you?");
    ui.until("the name", |m| has(m, name)).await;
}

/// A first chat that asks to look at the notes gets that reply, whose
/// write waits for an approval.
#[tokio::test(start_paused = true)]
async fn a_first_chat_still_looks_at_the_notes() {
    let client = client(Scenario::FirstChat);
    let mut ui = Ui::new(&client);
    ui.until("the opening", opening).await;
    client.dispatch(from_opening(&ui.mirror, "Look at my notes"));
    let approval =
        |b: &BlockContent| matches!(b, BlockContent::Approval { .. });
    ui.until("the approval", |m| has(m, approval)).await;
}

/// A free account's opening speaks of the computer that a plan brings, and
/// its first task needs none.
#[tokio::test(start_paused = true)]
async fn a_free_account_starts_from_its_opening() {
    let client = client(Scenario::FirstChatFree);
    let mut ui = Ui::new(&client);
    ui.until("the opening", opening).await;
    let Some(NewChatView::Opening {
        paragraphs, tasks, ..
    }) = new_chat(&ui.mirror)
    else {
        unreachable!("The opening");
    };
    assert!(paragraphs[0].starts_with("I can search the web"));
    assert_eq!(tasks[0], "Plan a long weekend in Lisbon for two");

    client.dispatch(from_opening(&ui.mirror, &tasks[0]));
    // The Lisbon task asks for a "long" weekend, so the fake gives its
    // long reply. The turn ends when the day's credits are charged.
    ui.until("the free turn's charge", |m| {
        m.credits
            .as_ref()
            .and_then(|c| c.summary.as_ref())
            .is_some_and(|summary| summary.left == 31 && summary.saved == 0)
    })
    .await;
    let cloud = cloud_connect(&ui.mirror).expect("Seeded");
    assert_eq!(
        cloud.state,
        HomeState::Online {
            computer: ComputerView::Absent
        }
    );
    assert!(!cloud.files.changes_files);
    assert_eq!(
        ui.mirror.chat.as_ref().unwrap().model.as_deref(),
        Some(script::MODEL)
    );
}

/// The connect line connects mail, then starts the first chat with its
/// message, which opens and gets an answer.
#[tokio::test(start_paused = true)]
async fn the_connect_line_starts_the_first_chat() {
    let client = client(Scenario::FirstChat);
    let mut ui = Ui::new(&client);
    ui.until("the opening", opening).await;
    let cloud = cloud_connect(&ui.mirror).expect("Seeded").id.clone();
    client.dispatch(Intent::Connect {
        opening: Some(new_chat(&ui.mirror).unwrap().drawn(cloud.clone())),
        home: cloud,
        provider: view::ConnectionProvider::Google,
        grants: vec![view::Grant::Mail],
        first_chat_model: None,
        first_chat_effort: None,
        first_chat_names_effort: false,
    });

    let asked = "Look through this week's mail and tell me what you could \
                 take off my hands.";
    let sent = |b: &BlockContent| match b {
        BlockContent::User { text, .. } => text == asked,
        _ => false,
    };
    ui.until("the first chat", |m| has(m, sent)).await;
    assert_eq!(ui.mirror.chats.len(), 1);
    let answered = |b: &BlockContent| match b {
        BlockContent::Assistant { streaming, .. } => !streaming,
        _ => false,
    };
    ui.until("the answer", |m| has(m, answered)).await;
}

/// Settings name the build at their foot, which opens the Debug page. Its
/// entry shows the opening again, in a free account's words if asked, on
/// an account that has chats. The chat sent from it is marked as the
/// account's first, and the plain page is back.
#[tokio::test(start_paused = true)]
async fn the_debug_page_shows_the_opening_again() {
    let client = client(Scenario::SignedIn);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let settings = Mirror::snapshot(&client).settings.expect("Ready");
    let build = version::VERSION;
    assert_eq!(settings.version, format!("lexe.bot {build}"));
    assert!(!opening(&ui.mirror));

    client.dispatch(Intent::ShowOpening { free: true });
    ui.until("the opening", opening).await;
    let Some(NewChatView::Opening { tasks, .. }) =
        new_chat(&ui.mirror).cloned()
    else {
        unreachable!("The opening");
    };
    assert_eq!(tasks[0], "Plan a long weekend in Lisbon for two");

    client.dispatch(from_opening(&ui.mirror, &tasks[1]));
    let next_step = |b: &BlockContent| finished_with(b, "Shall I connect");
    ui.until("the next step", |m| has(m, next_step)).await;
    assert!(!opening(&ui.mirror));
}
