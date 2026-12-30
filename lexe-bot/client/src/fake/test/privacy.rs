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
