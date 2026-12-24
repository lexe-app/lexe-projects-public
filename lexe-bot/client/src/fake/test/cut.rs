//! The chats whose turn was cut off at the model's limit on output tokens.

use super::*;

/// What `block` shows, for a test to list a chat's.
fn kind(block: &Block) -> &'static str {
    match &block.content {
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

/// Each scenario's chat is the first in the list, and shows its turn with
/// what it cost, over and cut off. "Continue" gets the reply any message
/// does, and the note stays above it once that turn is over.
#[tokio::test(start_paused = true)]
async fn a_cut_turn_shows_its_note() {
    let cases = [
        (
            Scenario::CutThinking,
            "Launch plan page",
            vec!["message", "thought", "cut"],
        ),
        (
            Scenario::CutAnswer,
            "Launch plan summary",
            vec!["message", "thought", "reply", "cut"],
        ),
        (
            Scenario::CutAfterCalls,
            "Launch notes",
            vec!["message", "call", "thought", "cut"],
        ),
    ];
    for (scenario, title, mut shown) in cases {
        let client = client(scenario);
        let mut ui = Ui::new(&client);
        ui.until("ready", ready).await;
        let first = ui.mirror.chats.first().expect("Seeded");
        assert_eq!(first.title, title);
        let chat = first.id.clone();
        client.dispatch(Intent::OpenChat {
            chat: Some(chat.clone()),
        });
        ui.until("the note", |m| {
            m.blocks.last().is_some_and(|block| kind(block) == "cut")
        })
        .await;
        assert_eq!(kinds(&ui.mirror), shown, "{scenario:?}");
        let priced = has(&ui.mirror, |block| {
            matches!(block, BlockContent::User { cost: Some(_), .. })
        });
        assert!(priced, "{scenario:?}");
        let view = ui.mirror.chat.as_ref().expect("Open");
        assert_eq!((view.run, view.pending), (RunView::Idle, false));

        client.dispatch(Intent::Send {
            chat: Some(chat.clone()),
            text: "Continue".to_owned(),
            model: None,
            effort: None,
            attachments: Vec::new(),
            bot: None,
        });
        // The reply's last call waits for an approval, then the turn ends.
        let asked = |m: &Mirror| {
            m.blocks.iter().find_map(|block| match &block.content {
                BlockContent::Approval {
                    call,
                    state: ApprovalState::Asked { .. },
                    ..
                } => Some(call.clone()),
                _ => None,
            })
        };
        ui.until("the approval", |m| asked(m).is_some()).await;
        client.dispatch(Intent::Approve {
            chat,
            call: asked(&ui.mirror).expect("Waited for"),
            allow: true,
        });
        ui.until("the turn over", |m| {
            has(m, |block| finished_with(block, "Saved"))
                && m.chat.as_ref().is_some_and(|c| c.run == RunView::Idle)
        })
        .await;

        let goes_on = shown.len();
        shown.push("message");
        assert_eq!(kinds(&ui.mirror)[..=goes_on], shown, "{scenario:?}");
        let BlockContent::User { text, .. } =
            &ui.mirror.blocks[goes_on].content
        else {
            panic!("Not a message");
        };
        assert_eq!(text, "Continue");
        assert!(ui.errors.is_empty(), "{:?}", ui.errors);
    }
}
