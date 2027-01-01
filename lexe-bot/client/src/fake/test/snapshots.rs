use super::*;
use crate::view::{SnapshotReviewView, SnapshotStatus};

async fn review(scenario: Scenario) -> (Client, Ui, String) {
    let client = client(scenario);
    let mut ui = Ui::new(&client);
    ui.until("snapshot chat in the list", |m| {
        m.chats
            .iter()
            .any(|chat| chat.title == "Saturday river walk")
    })
    .await;
    let chat = ui
        .mirror
        .chats
        .iter()
        .find(|chat| chat.title == "Saturday river walk")
        .unwrap()
        .id
        .clone();
    client.dispatch(Intent::OpenChat {
        chat: Some(chat.clone()),
    });
    ui.until("the reply to share", |m| endpoint(m).is_some())
        .await;
    client.dispatch(Intent::ReviewSnapshot {
        chat: chat.clone(),
        through: endpoint(&ui.mirror).unwrap(),
    });
    ui.until("the preview", |m| snapshot(m).is_some()).await;
    (client, ui, chat)
}

fn endpoint(mirror: &Mirror) -> Option<String> {
    mirror
        .blocks
        .iter()
        .rev()
        .find_map(|block| match &block.content {
            BlockContent::Assistant {
                streaming: false,
                node,
                ..
            } => Some(node.clone()),
            _ => None,
        })
}

fn snapshot(mirror: &Mirror) -> Option<&SnapshotReviewView> {
    mirror.chat.as_ref()?.snapshot.as_ref()
}

#[tokio::test(start_paused = true)]
async fn publishing_records_one_copy_for_the_chat() {
    let (client, mut ui, chat) = review(Scenario::ChatSnapshots).await;
    let shown = snapshot(&ui.mirror).unwrap();
    assert_eq!(shown.messages.len(), 6);
    assert!(shown.messages.iter().all(|message| message.included));
    let review = shown.id.clone();
    let message = shown.messages[0].id.clone();
    client.dispatch(Intent::SelectSnapshotMessage {
        review: review.clone(),
        message,
        included: false,
    });
    ui.until("the unticked message", |m| {
        !snapshot(m).unwrap().messages[0].included
    })
    .await;
    let text = snapshot(&ui.mirror).unwrap().text.clone();
    for _ in 0..2 {
        client.dispatch(Intent::ShareSnapshot {
            review: review.clone(),
        });
    }

    ui.until("the replayed snapshot", |m| {
        let Some(SnapshotStatus::Shared { id }) =
            snapshot(m).map(|view| &view.status)
        else {
            return false;
        };
        account(m).is_some_and(|a| a.shares.len() == 1 && a.shares[0].id == *id)
    })
    .await;
    let copies = &account(&ui.mirror).unwrap().shares;
    assert_eq!(copies[0].snapshot_chat.as_deref(), Some(chat.as_str()));
    assert_eq!(copies[0].file_name, "chat-snapshot.md");
    assert!(
        copies[0]
            .link
            .expose()
            .starts_with("https://share.lexe.bot/")
    );
    assert_eq!(snapshot(&ui.mirror).unwrap().text, text);

    client.dispatch(Intent::StopShare {
        id: copies[0].id.clone(),
        revision: copies[0].revision,
    });
    ui.until("the revoked copy gone", |m| {
        account(m).unwrap().shares.is_empty()
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_failed_publish_keeps_the_review() {
    let (client, mut ui, _) = review(Scenario::ChatSnapshotFails).await;
    let before = snapshot(&ui.mirror).unwrap().clone();
    client.dispatch(Intent::ShareSnapshot {
        review: before.id.clone(),
    });
    ui.until("the failure", |m| {
        matches!(
            snapshot(m).map(|view| &view.status),
            Some(SnapshotStatus::Failed { .. })
        )
    })
    .await;
    let after = snapshot(&ui.mirror).unwrap();
    assert_eq!(after.id, before.id);
    assert_eq!(after.text, before.text);
    assert_eq!(after.messages, before.messages);
    assert!(account(&ui.mirror).unwrap().shares.is_empty());
}
