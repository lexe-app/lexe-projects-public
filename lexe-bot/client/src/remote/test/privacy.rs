//! Account privacy through the remote client, its outbox and the log.

use lexe_bot_core::log::{
    ModelChoice, Privacy, PrivacyChange, PrivacyRevision,
};

use super::*;
use crate::{
    intent::PrivacyChangeView,
    view::{ModelChoiceView, PrivacyEditOutcome, PrivacyEditView, PrivacyView},
};

const STALE: &str = "Privacy settings changed. Review them and try again.";
const WAITING: &str = "Wait for the last privacy change to finish.";

fn view(watch: &Watch) -> &PrivacyView {
    watch.settings.as_ref().unwrap().privacy.as_ref().unwrap()
}

async fn open() -> (Client, Arc<TestPlatform>, Watch, Writer) {
    let (client, platform, mut watch) = signed_up().await;
    watch
        .until("the live account privacy view", |w| {
            w.sync() == Some(&SyncState::Live)
                && w.settings.as_ref().is_some_and(|s| s.privacy.is_some())
        })
        .await;
    let writer = Writer::of(&client);
    (client, platform, watch, writer)
}

fn edit(client: &Client, seen: &str, change: PrivacyChangeView) {
    client.dispatch(Intent::SetPrivacy {
        seen: seen.to_owned(),
        change,
    });
}

async fn shows(
    watch: &mut Watch,
    change: PrivacyChangeView,
    outcome: PrivacyEditOutcome,
) {
    let expected = PrivacyEditView { change, outcome };
    watch
        .until("this device's privacy edit", |w| {
            w.settings
                .as_ref()
                .and_then(|s| s.privacy.as_ref())
                .and_then(|p| p.last_edit.as_ref())
                == Some(&expected)
        })
        .await;
}

async fn update(client: &Client, watch: &mut Watch, change: PrivacyChangeView) {
    edit(client, &view(watch).seen, change.clone());
    shows(watch, change, PrivacyEditOutcome::Done).await;
}

fn record(after: Option<PrivacyRevision>, change: PrivacyChange) -> Body {
    Body::Privacy(Privacy::V1 { after, change })
}

fn privacy_records(platform: &TestPlatform, writer: &Writer) -> Vec<Privacy> {
    let servers = platform.servers();
    let pk = *writer.account_key.public_key();
    let mut model = Model::new(pk, servers.epochs.read);
    servers.logs[&writer.account]
        .iter()
        .filter_map(|entry| {
            let signed = writer.log_key.open_record(&entry.data.0).ok()?;
            match model.apply(entry.seq, signed).ok()?.record.body {
                Body::Privacy(edit) => Some(edit),
                _ => None,
            }
        })
        .collect()
}

async fn offline(platform: &TestPlatform, watch: &mut Watch) {
    platform.servers().kill_bot(Down::Proxied);
    watch
        .until("offline", |w| {
            matches!(w.sync(), Some(SyncState::Offline { .. }))
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn projects_privacy_choices_and_effective_memory() {
    let (client, platform, mut watch, writer) = open().await;
    let initial = view(&watch);
    assert!(initial.tee_only && initial.warn_on_switch);
    assert!(!initial.non_tee_memory && !initial.non_tee_memory_allowed);
    assert_eq!(initial.unlocked_model, ModelChoiceView::Unset);
    assert_eq!(initial.last_edit, None);

    update(
        &client,
        &mut watch,
        PrivacyChangeView::TeeOnly { value: false },
    )
    .await;
    assert!(!view(&watch).tee_only);
    update(
        &client,
        &mut watch,
        PrivacyChangeView::NonTeeMemory { value: true },
    )
    .await;
    assert!(view(&watch).non_tee_memory);
    assert!(view(&watch).non_tee_memory_allowed);
    update(
        &client,
        &mut watch,
        PrivacyChangeView::WarnOnSwitch { value: false },
    )
    .await;
    assert!(!view(&watch).warn_on_switch);
    update(
        &client,
        &mut watch,
        PrivacyChangeView::WarnOnSwitch { value: true },
    )
    .await;
    assert!(view(&watch).warn_on_switch);

    for value in [
        ModelChoiceView::Fixed {
            model: "a".to_owned(),
        },
        ModelChoiceView::LastUsed {
            model: "b".to_owned(),
        },
        ModelChoiceView::Unset,
    ] {
        update(
            &client,
            &mut watch,
            PrivacyChangeView::UnlockedModel {
                value: value.clone(),
            },
        )
        .await;
        assert_eq!(view(&watch).unlocked_model, value);
    }
    {
        let mut settings = client.inner().read(|state| {
            state.session.account().unwrap().state.settings_with(&[])
        });
        settings.memory = false;
        settings.model = Some(ModelId("locked".to_owned()));
        settings.model_fixed = true;
        writer.write(
            &mut platform.servers(),
            Writer::device(),
            Body::Settings(settings),
        );
    }
    watch
        .until("the locked default", |w| {
            view(w).locked_model.as_deref() == Some("locked")
        })
        .await;
    assert!(view(&watch).locked_model_fixed);
    assert!(view(&watch).non_tee_memory);
    assert!(!view(&watch).non_tee_memory_allowed);
    update(
        &client,
        &mut watch,
        PrivacyChangeView::NonTeeMemory { value: false },
    )
    .await;
    assert!(!view(&watch).non_tee_memory);
    update(
        &client,
        &mut watch,
        PrivacyChangeView::TeeOnly { value: true },
    )
    .await;
    assert!(view(&watch).tee_only);
}

#[tokio::test(start_paused = true)]
async fn declines_a_stale_grant_and_writes_a_stale_restriction() {
    let (client, platform, mut watch, writer) = open().await;
    let seen = view(&watch).seen.clone();
    writer.write(
        &mut platform.servers(),
        Writer::device(),
        record(None, PrivacyChange::NonTeeMemory(true)),
    );
    watch
        .until("the other device's preference", |w| view(w).non_tee_memory)
        .await;

    edit(&client, &seen, PrivacyChangeView::TeeOnly { value: false });
    watch
        .until("the stale grant refusal", |w| {
            w.errors.iter().any(|err| err.message == STALE)
        })
        .await;
    assert_eq!(privacy_records(&platform, &writer).len(), 1);
    assert_eq!(view(&watch).last_edit, None);

    let restriction = PrivacyChangeView::WarnOnSwitch { value: true };
    edit(&client, &seen, restriction.clone());
    shows(&mut watch, restriction, PrivacyEditOutcome::Done).await;
    assert!(view(&watch).tee_only);
    assert!(view(&watch).non_tee_memory);
    assert_eq!(
        privacy_records(&platform, &writer),
        vec![
            Privacy::V1 {
                after: None,
                change: PrivacyChange::NonTeeMemory(true)
            },
            Privacy::V1 {
                after: None,
                change: PrivacyChange::WarnOnSwitch(true)
            },
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn queued_privacy_holds_grants_and_allows_restrictions_offline() {
    let (client, platform, mut watch, writer) = open().await;
    let seen = view(&watch).seen.clone();
    offline(&platform, &mut watch).await;

    let unlock = PrivacyChangeView::TeeOnly { value: false };
    edit(&client, &seen, unlock.clone());
    shows(&mut watch, unlock, PrivacyEditOutcome::Pending).await;
    assert!(view(&watch).tee_only);
    assert!(!view(&watch).asked.tee_only);
    assert!(view(&watch).in_force.tee_only);
    assert_eq!(view(&watch).seen, seen);

    edit(
        &client,
        &seen,
        PrivacyChangeView::NonTeeMemory { value: true },
    );
    watch
        .until("the pending edit refusal", |w| {
            w.errors.iter().any(|err| err.message == WAITING)
        })
        .await;

    let restrict = PrivacyChangeView::WarnOnSwitch { value: true };
    edit(&client, &seen, restrict.clone());
    shows(&mut watch, restrict.clone(), PrivacyEditOutcome::Pending).await;
    assert!(privacy_records(&platform, &writer).is_empty());

    platform.servers().bot_down = None;
    shows(&mut watch, restrict, PrivacyEditOutcome::Done).await;
    assert!(!view(&watch).tee_only);
    assert!(!view(&watch).non_tee_memory);
    assert_eq!(
        privacy_records(&platform, &writer),
        vec![
            Privacy::V1 {
                after: None,
                change: PrivacyChange::TeeOnly(false)
            },
            Privacy::V1 {
                after: None,
                change: PrivacyChange::WarnOnSwitch(true)
            },
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn replay_remembers_the_overtaken_edit() {
    let (client, platform, mut watch, writer) = open().await;
    let before = view(&watch).seen.clone();
    offline(&platform, &mut watch).await;
    let unlock = PrivacyChangeView::TeeOnly { value: false };
    edit(&client, &before, unlock.clone());
    shows(&mut watch, unlock.clone(), PrivacyEditOutcome::Pending).await;
    assert!(!view(&watch).asked.tee_only);
    {
        let mut servers = platform.servers();
        writer.write(
            &mut servers,
            Writer::device(),
            record(None, PrivacyChange::WarnOnSwitch(true)),
        );
        servers.bot_down = None;
    }
    shows(&mut watch, unlock.clone(), PrivacyEditOutcome::Changed).await;
    assert!(view(&watch).tee_only);
    assert!(view(&watch).asked.tee_only);
    assert_ne!(view(&watch).seen, before);

    let (_client, mut watch) = restarted(client, watch, &platform).await;
    shows(&mut watch, unlock, PrivacyEditOutcome::Changed).await;
    assert!(view(&watch).tee_only);
    assert!(view(&watch).asked.tee_only);
}

#[tokio::test(start_paused = true)]
async fn queued_relock_survives_a_later_memory_restriction() {
    let (client, platform, mut watch, _) = open().await;
    update(
        &client,
        &mut watch,
        PrivacyChangeView::TeeOnly { value: false },
    )
    .await;
    update(
        &client,
        &mut watch,
        PrivacyChangeView::NonTeeMemory { value: true },
    )
    .await;
    offline(&platform, &mut watch).await;

    let seen = view(&watch).seen.clone();
    let relock = PrivacyChangeView::TeeOnly { value: true };
    let restrict = PrivacyChangeView::NonTeeMemory { value: false };
    edit(&client, &seen, relock);
    edit(&client, &seen, restrict.clone());
    shows(&mut watch, restrict.clone(), PrivacyEditOutcome::Pending).await;
    let prefs = view(&watch);
    assert!(!prefs.tee_only && prefs.non_tee_memory);
    assert!(prefs.non_tee_memory_allowed);
    assert!(prefs.asked.tee_only && !prefs.asked.non_tee_memory);
    assert!(prefs.in_force.tee_only && !prefs.in_force.non_tee_memory_allowed);

    platform.servers().bot_down = None;
    shows(&mut watch, restrict, PrivacyEditOutcome::Done).await;
    let prefs = view(&watch);
    assert!(prefs.tee_only && prefs.asked.tee_only);
    assert!(!prefs.non_tee_memory && !prefs.asked.non_tee_memory);
}

#[tokio::test(start_paused = true)]
async fn queued_relock_overrides_a_queued_unlock() {
    let (client, platform, mut watch, _) = open().await;
    offline(&platform, &mut watch).await;
    let seen = view(&watch).seen.clone();
    let unlock = PrivacyChangeView::TeeOnly { value: false };
    let relock = PrivacyChangeView::TeeOnly { value: true };

    edit(&client, &seen, unlock.clone());
    shows(&mut watch, unlock, PrivacyEditOutcome::Pending).await;
    assert!(!view(&watch).asked.tee_only);
    edit(&client, &seen, relock.clone());
    shows(&mut watch, relock.clone(), PrivacyEditOutcome::Pending).await;
    assert!(view(&watch).asked.tee_only);

    platform.servers().bot_down = None;
    shows(&mut watch, relock, PrivacyEditOutcome::Done).await;
    assert!(view(&watch).tee_only && view(&watch).asked.tee_only);
}

#[tokio::test(start_paused = true)]
async fn a_later_edit_by_this_device_replaces_the_last_edit() {
    let (client, _platform, mut watch, _writer) = open().await;
    update(
        &client,
        &mut watch,
        PrivacyChangeView::WarnOnSwitch { value: false },
    )
    .await;
    update(
        &client,
        &mut watch,
        PrivacyChangeView::TeeOnly { value: false },
    )
    .await;
    assert!(!view(&watch).tee_only);
    assert!(!view(&watch).warn_on_switch);
}

#[tokio::test(start_paused = true)]
async fn unknown_privacy_restores_defaults_and_supplies_the_predecessor() {
    let (client, platform, mut watch, writer) = open().await;
    for change in [
        PrivacyChangeView::TeeOnly { value: false },
        PrivacyChangeView::NonTeeMemory { value: true },
        PrivacyChangeView::WarnOnSwitch { value: false },
        PrivacyChangeView::UnlockedModel {
            value: ModelChoiceView::Fixed {
                model: "a".to_owned(),
            },
        },
    ] {
        update(&client, &mut watch, change).await;
    }
    let revision = {
        let mut servers = platform.servers();
        let record = writer.write(
            &mut servers,
            Writer::device(),
            Body::Privacy(Privacy::Unknown),
        );
        let seq = writer.read(&servers).seq();
        PrivacyRevision { seq, record }
    };
    watch
        .until("the safe privacy defaults", |w| view(w).tee_only)
        .await;
    let safe = view(&watch);
    assert!(safe.warn_on_switch);
    assert!(!safe.non_tee_memory && !safe.non_tee_memory_allowed);
    assert_eq!(safe.unlocked_model, ModelChoiceView::Unset);

    let change = PrivacyChangeView::UnlockedModel {
        value: ModelChoiceView::LastUsed {
            model: "b".to_owned(),
        },
    };
    update(&client, &mut watch, change).await;
    assert_eq!(
        privacy_records(&platform, &writer).pop(),
        Some(Privacy::V1 {
            after: Some(revision),
            change: PrivacyChange::UnlockedModel(ModelChoice::LastUsed(
                ModelId("b".to_owned())
            )),
        })
    );
}
