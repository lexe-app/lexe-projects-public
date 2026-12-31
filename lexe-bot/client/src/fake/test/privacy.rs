//! Privacy edits and model choices through the fake's UI API.

use lexe_bot_core::log::ModelSelection;

use super::*;
use crate::{
    intent::{ModelChoiceWarning, PrivacyChangeView},
    view::{
        ModelSelectionOutcome, PrivacyEditOutcome, PrivacyEditView,
        PrivacyLevelView, PrivacyView,
    },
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

async fn direct_choice_chat() -> (Client, Ui, ChatId) {
    let client = client(Scenario::PrivacyModelChoice);
    let mut ui = Ui::new(&client);
    ui.until("the seeded direct chat", |m| {
        m.chats.iter().any(|c| c.title == "A garden plan")
    })
    .await;
    let chat = ui
        .mirror
        .chats
        .iter()
        .find(|c| c.title == "A garden plan")
        .unwrap();
    let id = chat.id.parse().unwrap();
    client.dispatch(Intent::OpenChat {
        chat: Some(chat.id.clone()),
    });
    ui.until("the history and exact choices", |m| {
        !m.blocks.is_empty()
            && m.chat.as_ref().is_some_and(|c| {
                c.level == Some(PrivacyLevelView::Tee)
                    && c.model_choices
                        .iter()
                        .any(|m| m.model == script::BAY && m.warns)
            })
    })
    .await;
    (client, ui, id)
}

#[tokio::test(start_paused = true)]
async fn fake_direct_choice_confirms_without_sending_history() {
    let (client, mut ui, chat) = direct_choice_chat().await;
    let before = ui.mirror.blocks.clone();
    let option = ui
        .mirror
        .chat
        .as_ref()
        .unwrap()
        .model_choices
        .iter()
        .find(|m| m.model == script::BAY)
        .unwrap();
    assert_eq!(option.level, Some(PrivacyLevelView::Unchecked));
    let prefs = view(&ui.mirror).unwrap();
    assert!(!prefs.in_force.tee_only && prefs.in_force.warn_on_switch);
    client.dispatch(Intent::ChooseModel {
        chat: chat.to_string(),
        model: script::BAY.to_owned(),
        seen: option.seen.clone().unwrap(),
        warning: ModelChoiceWarning::Confirmed,
    });
    ui.until("the recorded switch", |m| {
        m.chat.as_ref().is_some_and(|c| {
            c.level == Some(PrivacyLevelView::Unchecked)
                && c.model_selection
                    .as_ref()
                    .is_some_and(|s| s.outcome == ModelSelectionOutcome::Done)
        })
    })
    .await;
    assert_eq!(ui.mirror.blocks, before);
}

#[tokio::test(start_paused = true)]
async fn fake_direct_choice_refuses_invalid_logged_targets() {
    let cases = [
        (
            false,
            ModelTarget::ZdrWarningOff(script::BAY.into()),
            "Confirm this switch before choosing a model outside a TEE.",
        ),
        (
            false,
            ModelTarget::ZdrConfirmed("absent".into()),
            "That model isn't available on this home.",
        ),
        (
            true,
            ModelTarget::ZdrConfirmed(script::BAY.into()),
            "This account sends chats to TEE models only. This chat's model or route is outside a TEE.",
        ),
    ];
    for (locked, target, why) in cases {
        let (client, mut ui, chat) = direct_choice_chat().await;
        if locked {
            client.dispatch(Intent::SetPrivacy {
                seen: view(&ui.mirror).unwrap().seen.clone(),
                change: PrivacyChangeView::TeeOnly { value: true },
            });
            ui.until("the lock in the log", |m| {
                view(m).is_some_and(|p| p.tee_only)
            })
            .await;
        }
        let record = client
            .inner()
            .update_account(|account| {
                let state = &mut account.state;
                let home = state.model.chat(&chat).unwrap().home;
                let seen = state.model.selection_context(&chat).unwrap();
                let intent = Some(ModelSelection {
                    target,
                    selection: seen.selection,
                    history: seen.history,
                    privacy: seen.privacy,
                });
                state
                    .write(
                        0,
                        Body::Request {
                            home,
                            chat: Some(chat),
                            request: Request::SelectModel { intent },
                            run: None,
                            trial: None,
                        },
                        &account.keys,
                    )
                    .unwrap()
            })
            .unwrap();
        client.inner().run(vec![Effect::Append(vec![record])]);
        ui.until("the home's refusal", |m| {
            let outcome = m
                .chat
                .as_ref()
                .and_then(|c| c.model_selection.as_ref())
                .map(|choice| &choice.outcome);
            match outcome {
                Some(ModelSelectionOutcome::Refused { message }) =>
                    message == why,
                _ => false,
            }
        })
        .await;
        let view = ui.mirror.chat.as_ref().unwrap();
        assert_eq!(view.recorded_model.as_deref(), Some(script::MODEL));
    }
}
