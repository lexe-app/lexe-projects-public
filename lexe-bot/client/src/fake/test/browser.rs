//! The fake homes' browsers, as a UI's live view sees them.

use super::*;
use crate::{
    live_view::{
        LiveButton, LiveControl, LiveInput, LivePointerAct, LiveView,
        LiveViewEvent, LiveViewState,
    },
    view::{HomeKind, QuestionState},
};

/// The widest picture the tests ask for.
const MAX_WIDTH: u32 = 640;

const SHOP: &str = "A mug from the shop";

/// Opens the seeded chat on the shop once the session is ready, and waits
/// for its hand-over card: the chat's id.
async fn open_shop(client: &Client, ui: &mut Ui) -> String {
    ui.until("ready", ready).await;
    let chat = ui.mirror.chats.iter().find(|c| c.title == SHOP);
    let chat = chat.expect("Seeded").id.clone();
    client.dispatch(Intent::OpenChat {
        chat: Some(chat.clone()),
    });
    ui.until("the hand-over", |m| hand_over(m).is_some()).await;
    chat
}

/// The hand-over card's task, answers and state.
fn hand_over(mirror: &Mirror) -> Option<(&str, &[String], &QuestionState)> {
    mirror.blocks.iter().find_map(|block| match &block.content {
        BlockContent::HandOver {
            task,
            answers,
            state,
            ..
        } => Some((task.as_str(), answers.as_slice(), state)),
        _ => None,
    })
}

/// The view's events until one shows a state that `done` holds of, going
/// on whenever the view pauses: that state, and the frames drawn on the
/// way.
async fn until_view(
    view: &LiveView,
    what: &str,
    done: impl Fn(&LiveViewState) -> bool,
) -> (LiveViewState, Vec<Vec<u8>>) {
    let mut frames = Vec::new();
    let events = async {
        loop {
            let state = match view.next().await {
                LiveViewEvent::Frame {
                    data,
                    width,
                    height,
                    view,
                } => {
                    assert_eq!((width, height), (1280, 800));
                    frames.push(data);
                    view
                }
                LiveViewEvent::State { view } => view,
                LiveViewEvent::Paused => {
                    view.go_on();
                    continue;
                }
                LiveViewEvent::Closed { why } => panic!("No {what}: {why}"),
            };
            if done(&state) {
                return state;
            }
        }
    };
    let state = timeout(Duration::from_secs(600), events).await;
    let state = state.unwrap_or_else(|_| panic!("No {what}"));
    (state, frames)
}

fn press(act: LivePointerAct, (x, y): (i32, i32)) -> LiveInput {
    LiveInput::Pointer {
        act,
        x,
        y,
        button: LiveButton::Left,
        clicks: 1,
    }
}

/// A view of the hand-over's tab watches it, takes its control and signs
/// in by a click. Answered "Done" while it holds control, the agent's next
/// call waits, saying so in its title and the view's state, until the view
/// gives back control; then the agent replies.
#[tokio::test(start_paused = true)]
async fn signs_in_through_a_hand_over() {
    let client = client(Scenario::BrowserHandOver);
    let mut ui = Ui::new(&client);
    let chat = open_shop(&client, &mut ui).await;
    let (task, answers, state) = hand_over(&ui.mirror).expect("The card");
    assert_eq!(task, "Sign in to shop.example");
    assert_eq!(answers, [HandOver::DONE, HandOver::COULD_NOT]);
    assert_eq!(*state, QuestionState::Waiting);

    let view = client.live_view(&chat, MAX_WIDTH).expect("A cloud chat");
    let (state, frames) = until_view(&view, "a frame", |_| true).await;
    let watching = LiveViewState {
        host: Some("shop.example".to_owned()),
        title: "Sign in · Shop".to_owned(),
        control: LiveControl::None,
        waiting: false,
    };
    assert_eq!(state, watching);
    assert_eq!(frames.len(), 1);

    // The caret blinks: the frames change.
    let (_, blinks) = until_view(&view, "a blink", |_| true).await;
    assert_ne!(blinks, frames);

    // The sign-in's button, pressed in control.
    view.take_control().await.expect("Control");
    let mine = |state: &LiveViewState| state.control == LiveControl::Mine;
    until_view(&view, "control", mine).await;
    let button = (640, 496);
    view.input(vec![
        press(LivePointerAct::Move, button),
        press(LivePointerAct::Down, button),
        press(LivePointerAct::Up, button),
    ]);
    let signed_in =
        |state: &LiveViewState| state.title == "Your account · Shop";
    until_view(&view, "the account page", signed_in).await;

    client.dispatch(Intent::Send {
        chat: Some(chat.clone()),
        text: HandOver::DONE.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    until_view(&view, "the agent waiting", |state| state.waiting).await;
    ui.until("the waiting title", |m| {
        has(m, |block| match block {
            BlockContent::ToolCall { title, .. } =>
                title.action == agent_browser::WAITING,
            _ => false,
        })
    })
    .await;
    let picked = Some(0);
    assert_eq!(
        hand_over(&ui.mirror).unwrap().2,
        &QuestionState::Answered { picked }
    );

    view.give_back().await.expect("Given back");
    let back = |state: &LiveViewState| {
        state.control == LiveControl::None && !state.waiting
    };
    until_view(&view, "control given back", back).await;
    let reply = |m: &Mirror| {
        has(m, |block| finished_with(block, script::SIGNED_IN_REPLY))
    };
    ui.until("the reply", reply).await;
    view.close();
}

/// Another device holds the tab's control until this one takes it.
#[tokio::test(start_paused = true)]
async fn takes_control_from_another_device() {
    let client = client(Scenario::BrowserElsewhere);
    let mut ui = Ui::new(&client);
    let chat = open_shop(&client, &mut ui).await;

    let view = client.live_view(&chat, MAX_WIDTH).expect("A cloud chat");
    let (state, _) = until_view(&view, "a frame", |_| true).await;
    assert_eq!(state.control, LiveControl::Other);

    view.take_control().await.expect("Control");
    let mine = |state: &LiveViewState| state.control == LiveControl::Mine;
    until_view(&view, "control", mine).await;
}

/// A message about the browser gets a hand-over card, after a browser call
/// that offers to watch its tab.
#[tokio::test(start_paused = true)]
async fn a_message_gets_a_hand_over() {
    let client = client(Scenario::BrowserHandOver);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let cloud = ui.mirror.homes.iter().find(|h| h.kind == HomeKind::Cloud);
    let cloud = cloud.expect("Seeded").id.clone();
    client.dispatch(Intent::SelectHome { home: cloud });
    client.dispatch(Intent::Send {
        chat: None,
        text: script::BROWSER_ASK.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    ui.until("the card", |m| {
        hand_over(m).is_some_and(|(.., state)| *state == QuestionState::Waiting)
    })
    .await;
    let watches = |block: &BlockContent| match block {
        BlockContent::ToolCall { name, watch, .. } =>
            name.as_deref() == Some("browser_open") && *watch,
        _ => false,
    };
    assert!(has(&ui.mirror, watches));
}

/// Only a cloud home's chat has a live view.
#[tokio::test(start_paused = true)]
async fn a_machine_has_no_browser() {
    let client = client(Scenario::BrowserHandOver);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let machine = ui.mirror.homes.iter().find(|h| h.kind == HomeKind::Machine);
    let machine = machine.expect("Seeded").id.clone();
    let chat = ui.mirror.chats.iter().find(|c| c.home == machine);
    let chat = chat.expect("A chat on the machine").id.clone();

    let refused = client.live_view(&chat, MAX_WIDTH).err().expect("Refused");
    assert_eq!(refused.message, "Only Cloud's agent has a browser.");
}
