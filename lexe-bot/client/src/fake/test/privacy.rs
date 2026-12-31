//! Privacy edits through the fake's UI API.

use super::*;
use crate::{
    intent::PrivacyChangeView,
    view::{PrivacyEditOutcome, PrivacyEditView, PrivacyView},
};

fn view(mirror: &Mirror) -> Option<&PrivacyView> {
    mirror.settings.as_ref()?.privacy.as_ref()
}

#[tokio::test(start_paused = true)]
async fn privacy_race_exposes_both_outcomes_to_the_ui() {
    let client = client("privacy_race".parse().unwrap());
    let mut ui = Ui::new(&client);
    ui.until("the privacy settings", |m| view(m).is_some())
        .await;
    let seen = view(&ui.mirror).unwrap().seen.clone();
    let intent = || {
        serde_json::from_value::<Intent>(json!({
            "kind": "set_privacy",
            "change": { "kind": "tee_only", "value": false },
            "seen": seen,
        }))
        .unwrap()
    };

    client.dispatch(intent());
    let overtaken = PrivacyEditView {
        change: PrivacyChangeView::TeeOnly { value: false },
        outcome: PrivacyEditOutcome::Changed,
    };
    ui.until("the overtaken unlock", |m| {
        view(m).and_then(|p| p.last_edit.as_ref()) == Some(&overtaken)
    })
    .await;
    let after = view(&ui.mirror).unwrap().clone();
    assert_ne!(seen, after.seen);
    assert!(after.tee_only);

    client.dispatch(intent());
    ui.drain();
    assert_eq!(
        ui.errors.last().unwrap().message,
        "Privacy settings changed. Review them and try again.",
    );
    assert_eq!(view(&Mirror::snapshot(&client)), Some(&after));
}

#[tokio::test(start_paused = true)]
async fn the_home_refuses_a_locked_send_even_if_the_device_missed_it() {
    let client = client(Scenario::PrivacyLock);
    let mut ui = Ui::new(&client);
    ui.until("the chat and both enforcing homes", |m| {
        m.chats.iter().any(|c| c.title == "Weekend plans")
            && m.homes.len() == 2
            && m.homes.iter().all(|h| h.enforces_tee_only)
    })
    .await;
    let chat = ui
        .mirror
        .chats
        .iter()
        .find(|c| c.title == "Weekend plans")
        .unwrap();
    let chat = Some(chat.id.clone());
    client.dispatch(Intent::OpenChat { chat: chat.clone() });
    ui.until("the recorded choice", |m| {
        m.chat.as_ref().and_then(|c| c.recorded_model.as_deref()) == Some("bay")
    })
    .await;
    client.dispatch(Intent::Send {
        chat,
        text: "quick".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    ui.until("the lock refusal", |m| {
        m.blocks.iter().any(|b| matches!(
            &b.content,
            BlockContent::TurnEnd { outcome: TurnOutcome::Failed { message }, .. }
            if message == "This account sends chats to TEE models only. \
                           This chat's model or route is outside a TEE."
        ))
    }).await;
}
