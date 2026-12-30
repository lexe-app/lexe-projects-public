//! The chats whose turn was cut off at the model's limit on output tokens, and
//! what a Continue gets there.

use super::*;
use crate::view::ModelSelectionOutcome;

/// What `block` shows, for a test to list a chat's.
fn kind(block: &Block) -> &'static str {
    match &block.content {
        BlockContent::User {
            continues: true, ..
        } => "continuation",
        BlockContent::User { .. } => "message",
        BlockContent::Reasoning { .. } => "thought",
        BlockContent::ToolCall { .. } => "call",
        BlockContent::Assistant { .. } => "reply",
        BlockContent::TurnEnd {
            outcome: TurnOutcome::Cut,
            ..
        } => "cut",
        _ => "other",
    }
}

fn kinds(mirror: &Mirror) -> Vec<&'static str> {
    mirror.blocks.iter().map(kind).collect()
}

/// Whether each turn shown is over with what it cost on its message.
fn priced(mirror: &Mirror) -> bool {
    mirror.blocks.iter().all(|block| match &block.content {
        BlockContent::User { cost, .. } => cost.is_some(),
        _ => true,
    })
}

/// A client of `scenario` with its first chat open, titled `title`, which
/// shows `shown`, over and with what each turn cost. And the chat's id.
async fn opened(
    scenario: Scenario,
    title: &str,
    shown: &[&str],
) -> (Client, Ui, String) {
    let client = client(scenario);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let first = ui.mirror.chats.first().expect("Seeded");
    assert_eq!(first.title, title);
    let chat = first.id.clone();
    client.dispatch(Intent::OpenChat {
        chat: Some(chat.clone()),
    });
    ui.until("its last block", |m| {
        m.blocks.last().map(kind) == shown.last().copied()
    })
    .await;
    assert_eq!(kinds(&ui.mirror), shown, "{scenario:?}");
    assert!(priced(&ui.mirror), "{scenario:?}");
    let view = ui.mirror.chat.as_ref().expect("Open");
    assert_eq!((view.run, view.pending), (RunView::Idle, false));
    (client, ui, chat)
}

/// Continues `chat`, which shows `shown`: a turn with a thought and a reply
/// that says `words` follows, with nothing to approve, and ends finished.
async fn goes_on(
    client: &Client,
    ui: &mut Ui,
    chat: String,
    shown: &[&str],
    words: &str,
) {
    client.dispatch(Intent::Continue { chat });
    ui.until("the turn over", |m| {
        has(m, |block| finished_with(block, words))
            && priced(m)
            && m.chat.as_ref().is_some_and(|c| c.run == RunView::Idle)
    })
    .await;
    let mut shown = shown.to_vec();
    shown.extend(["continuation", "thought", "reply"]);
    assert_eq!(kinds(&ui.mirror), shown);
    assert!(ui.errors.is_empty(), "{:?}", ui.errors);
}

/// Each scenario's chat is the first in the list, and shows its turn with
/// what it cost, over and cut off. A Continue gets the rest, and the note
/// stays above it once that turn is over.
#[tokio::test(start_paused = true)]
async fn a_cut_turn_shows_its_note() {
    let cases = [
        (
            Scenario::CutThinking,
            "Launch plan page",
            vec!["message", "thought", "cut"],
            "goes live on Saturday",
        ),
        (
            Scenario::CutAnswer,
            "Launch plan summary",
            vec!["message", "thought", "reply", "cut"],
            "That is the whole plan",
        ),
        (
            Scenario::CutAfterCalls,
            "Launch notes",
            vec!["message", "call", "thought", "cut"],
            "the money came back",
        ),
    ];
    for (scenario, title, shown, words) in cases {
        let (client, mut ui, chat) = opened(scenario, title, &shown).await;
        goes_on(&client, &mut ui, chat, &shown, words).await;
    }
}

/// The balance falls by what the continuation says it cost, which is what
/// the fake charges for a turn, in whole credits.
#[tokio::test(start_paused = true)]
async fn a_continuation_costs_what_the_balance_falls_by() {
    // What the account may spend, in whole credits, once it is read.
    let spendable = |m: &Mirror| {
        let words = &m.credits.as_ref()?.spendable;
        let digits = words.chars().filter(char::is_ascii_digit);
        digits.collect::<String>().parse::<i64>().ok()
    };
    let shown = ["message", "thought", "cut"];
    let (client, mut ui, chat) =
        opened(Scenario::CutThinking, "Launch plan page", &shown).await;
    ui.until("the balance", |m| spendable(m).is_some()).await;
    let before = spendable(&ui.mirror).expect("Read");

    goes_on(&client, &mut ui, chat, &shown, "goes live on Saturday").await;
    // The turn is charged once it is over.
    ui.until("the charge", |m| {
        spendable(m).is_some_and(|now| now != before)
    })
    .await;
    let after = spendable(&ui.mirror).expect("Read");
    let charged = World::TURN_MICRO / credit::CREDIT_MICRO;
    assert_eq!(before - after, charged);

    let cost =
        ui.mirror
            .blocks
            .iter()
            .rev()
            .find_map(|block| match &block.content {
                BlockContent::User { cost, .. } => cost.as_ref(),
                _ => None,
            });
    let cost = cost.expect("Over");
    assert_eq!(cost.credits, format!("{charged} credits"));
}

/// Each scenario of a continued turn shows the cut turn, its note, then the
/// continuation, each turn with what it cost.
#[tokio::test(start_paused = true)]
async fn a_continued_turn_follows_its_note() {
    let cases = [
        (
            Scenario::ContinuedThinking,
            "Launch plan page",
            vec!["message", "thought", "cut"],
            "goes live on Saturday",
        ),
        (
            Scenario::ContinuedAnswer,
            "Launch plan summary",
            vec!["message", "thought", "reply", "cut"],
            "That is the whole plan",
        ),
        (
            Scenario::ContinuedAfterCalls,
            "Launch notes",
            vec!["message", "call", "thought", "cut"],
            "the money came back",
        ),
    ];
    for (scenario, title, mut shown, words) in cases {
        shown.extend(["continuation", "thought", "reply"]);
        let (_client, ui, _) = opened(scenario, title, &shown).await;
        let last = ui.mirror.blocks.last().expect("A reply");
        assert!(finished_with(&last.content, words), "{scenario:?}");
    }
}

/// A continuation cut off again ends with a note of its own, under the first
/// turn's, and a Continue there finishes it.
#[tokio::test(start_paused = true)]
async fn a_continuation_cut_again_goes_on() {
    let shown = [
        "message",
        "thought",
        "reply",
        "cut",
        "continuation",
        "thought",
        "reply",
        "cut",
    ];
    let scenario = Scenario::ContinuedCutAgain;
    let (client, mut ui, chat) =
        opened(scenario, "Launch plan summary", &shown).await;
    goes_on(&client, &mut ui, chat, &shown, "the kindest answers").await;
}

/// Try a turn on a chat where even Continue would otherwise be valid.
async fn held_while_switching(
    turn: impl FnOnce(String, String) -> Intent,
) -> Ui {
    let (client, mut ui, chat) = opened(
        Scenario::ModelChoiceSlow,
        "Launch plan summary",
        &["message", "thought", "reply", "cut"],
    )
    .await;
    let BlockContent::User { node, .. } = &ui.mirror.blocks[0].content else {
        panic!("Expected a user message");
    };
    let intent = turn(chat.clone(), node.clone());
    let seen = ui
        .mirror
        .chat
        .as_ref()
        .unwrap()
        .model_selection_seen
        .clone()
        .unwrap();
    client.dispatch(Intent::SelectModel {
        chat,
        model: "glm-5.3".to_owned(),
        seen,
    });

    // Dispatch before the view can disable the control.
    client.dispatch(intent);
    ui.drain();
    assert_eq!(ui.errors.len(), 1);
    assert_eq!(
        ui.errors[0].message,
        "Wait for the model to finish switching."
    );
    let outcome = |m: &Mirror, expected| {
        m.chat
            .as_ref()
            .and_then(|c| c.model_selection.as_ref())
            .is_some_and(|choice| choice.outcome == expected)
    };
    assert!(outcome(&ui.mirror, ModelSelectionOutcome::Pending));
    assert!(client.inner().read(|s| {
        let state = &s.session.account().unwrap().state;
        !state
            .unanswered()
            .any(|r| r.chat == state.open && r.request.is_turn())
    }));
    ui.until("confirmed choice", |m| {
        outcome(m, ModelSelectionOutcome::Done)
    })
    .await;
    assert_eq!(ui.mirror.chat.as_ref().unwrap().run, RunView::Idle);
    ui
}

#[tokio::test(start_paused = true)]
async fn a_pending_choice_returns_an_unsent_message() {
    let ui = held_while_switching(|chat, _| Intent::Send {
        chat: Some(chat),
        text: "My draft".to_owned(),
        attachments: Vec::new(),
        model: None,
        effort: None,
        names_effort: false,
        bot: None,
    })
    .await;
    let chat = ui.mirror.chat.unwrap().id;
    assert_eq!(ui.unsent, Some((Some(chat), "My draft".to_owned(), vec![])));
}

#[tokio::test(start_paused = true)]
async fn a_pending_choice_blocks_continue() {
    held_while_switching(|chat, _| Intent::Continue { chat }).await;
}

#[tokio::test(start_paused = true)]
async fn a_pending_choice_blocks_edit() {
    held_while_switching(|chat, node| Intent::Edit {
        chat,
        node,
        text: "Revised".to_owned(),
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_pending_choice_blocks_regenerate() {
    held_while_switching(|chat, node| Intent::Regenerate { chat, node }).await;
}
