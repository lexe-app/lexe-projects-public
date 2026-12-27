//! Account privacy edits, as signed and replayed by two devices.

use super::*;
use crate::log::PrivacyChange::{
    NonTeeMemory, TeeOnly, UnlockedModel, WarnOnSwitch,
};

fn edit(after: Option<PrivacyRevision>, change: PrivacyChange) -> Body {
    Body::Privacy(Privacy::V1 { after, change })
}

fn update(log: &mut Log, change: PrivacyChange) {
    let after = log.model.privacy().revision;
    let record = log.ok(device(), edit(after, change));
    let seq = log.model.seq();
    assert_eq!(
        log.model.privacy().revision,
        Some(PrivacyRevision { seq, record })
    );
}

fn restart(log: &mut Log) {
    let model = read(&log.records);
    assert_eq!(model.privacy(), log.model.privacy());
    assert_eq!(model.settings(), log.model.settings());
    log.model = model;
}

#[test]
fn only_devices_can_change_privacy() {
    let mut log = Log::new();
    let unlock = edit(None, TeeOnly(false));
    assert_eq!(log.rejects(home(), unlock.clone()), Rejection::NotDevice);
    log.forges(&home_key(home()), device(), unlock.clone());
    assert_eq!(log.model.privacy(), &PrivacyPreferences::default());
    assert!(unlock.blanked().is_none());
    log.ok(device(), unlock);
    assert!(!log.model.privacy().tee_only);
}

#[test]
fn each_mode_keeps_its_own_choice() {
    let mut log = Log::new();
    let prefs = log.model.privacy();
    assert!(prefs.revision.is_none());
    assert!(prefs.tee_only);
    assert!(!prefs.non_tee_memory);
    assert!(prefs.warn_on_switch);
    assert_eq!(prefs.unlocked_model, ModelChoice::Unset);
    assert!(log.model.settings().is_none());

    let paid = ModelId::from("kimi-k3");
    let mut settings = Settings {
        model: Some(paid.clone()),
        model_fixed: true,
        mode: Mode::Auto.into(),
        send: Default::default(),
        effort: None,
        unattended: true,
        wallet_budget: None,
        memory: true,
        rest: Map::new(),
    };
    log.ok(device(), Body::Settings(settings.clone()));
    update(&mut log, TeeOnly(false));
    update(
        &mut log,
        UnlockedModel(ModelChoice::Fixed(ModelId::from("a"))),
    );
    update(&mut log, NonTeeMemory(true));
    update(&mut log, WarnOnSwitch(false));
    assert!(log.model.non_tee_memory_allowed());
    assert!(!log.model.privacy().warn_on_switch);
    assert!(log.model.settings().unwrap().model_fixed);

    // A legacy settings copy can veto memory, but cannot set consent.
    let before = log.model.privacy().clone();
    settings.memory = false;
    settings
        .rest
        .insert("privacy".into(), json!({"tee_only": true}));
    log.ok(device(), Body::Settings(settings.clone()));
    restart(&mut log);
    assert!(!log.model.non_tee_memory_allowed());
    assert_eq!(*log.model.privacy(), before);
    assert_eq!(
        before.unlocked_model,
        ModelChoice::Fixed(ModelId::from("a"))
    );

    settings.memory = true;
    settings.model_fixed = false;
    log.ok(device(), Body::Settings(settings));
    update(&mut log, WarnOnSwitch(true));
    assert!(log.model.non_tee_memory_allowed());
    let last = ModelChoice::LastUsed(ModelId::from("b"));
    update(&mut log, UnlockedModel(last.clone()));
    update(&mut log, TeeOnly(true));
    restart(&mut log);
    assert!(!log.model.non_tee_memory_allowed());
    assert!(log.model.privacy().warn_on_switch);
    assert_eq!(log.model.privacy().unlocked_model, last);
    let locked = log.model.settings().unwrap();
    assert_eq!(locked.model.as_ref(), Some(&paid));
    assert!(!locked.model_fixed);

    update(&mut log, TeeOnly(false));
    assert!(log.model.non_tee_memory_allowed());
    update(&mut log, UnlockedModel(ModelChoice::Unset));
    assert_eq!(log.model.privacy().unlocked_model, ModelChoice::Unset);
}

#[test]
fn stale_grants_cannot_undo_restrictions_or_anchor_more_grants() {
    let mut log = Log::new();
    let other = WriterId::from_array([0xd2; 16]);
    update(&mut log, TeeOnly(false));
    update(&mut log, NonTeeMemory(true));
    update(&mut log, WarnOnSwitch(false));
    let old = log.model.privacy().revision;
    update(&mut log, TeeOnly(true));
    update(&mut log, NonTeeMemory(false));
    update(&mut log, WarnOnSwitch(true));
    let locked = log.model.privacy().clone();
    restart(&mut log);

    // The right position alone cannot identify the edit.
    let mut wrong = locked.revision.unwrap();
    wrong.record.writer = other;
    log.ok(other, edit(Some(wrong), TeeOnly(false)));
    assert_eq!(*log.model.privacy(), locked);

    for change in [TeeOnly(false), NonTeeMemory(true), WarnOnSwitch(false)] {
        let record = log.ok(other, edit(old, change));
        let seq = log.model.seq();
        let stale = Some(PrivacyRevision { seq, record });
        log.ok(other, edit(stale, TeeOnly(false)));
        assert_eq!(*log.model.privacy(), locked);
    }
    restart(&mut log);
    update(&mut log, TeeOnly(false));
    assert!(!log.model.privacy().tee_only);
    assert!(!log.model.non_tee_memory_allowed());
    assert!(log.model.privacy().warn_on_switch);
}

#[test]
fn an_offline_restriction_cannot_hide_an_intervening_relock() {
    let mut log = Log::new();
    let other = WriterId::from_array([0xd2; 16]);
    update(&mut log, TeeOnly(false));
    update(&mut log, NonTeeMemory(true));
    let old = log.model.privacy().revision;
    // The offline device knows its next record's name. It can only
    // predict its position, and the other device relocks there first.
    let queued = PrivacyRevision {
        record: RecordRef {
            writer: other,
            n: 0,
        },
        seq: log.model.seq() + 1,
    };
    update(&mut log, TeeOnly(true));
    assert_eq!(log.ok(other, edit(old, NonTeeMemory(false))), queued.record);
    restart(&mut log);
    log.ok(other, edit(Some(queued), TeeOnly(false)));
    assert!(log.model.privacy().tee_only);
    assert!(!log.model.privacy().non_tee_memory);
    update(&mut log, TeeOnly(false));
    assert!(!log.model.privacy().tee_only);
}

#[test]
fn a_repeated_lock_invalidates_grants_and_only_one_fresh_grant_wins() {
    let mut log = Log::new();
    let other = WriterId::from_array([0xd2; 16]);
    update(&mut log, TeeOnly(true));
    let old = log.model.privacy().revision;
    update(&mut log, TeeOnly(true));
    let locked = log.model.privacy().revision;
    log.ok(other, edit(old, TeeOnly(false)));
    assert!(log.model.privacy().tee_only);

    update(&mut log, TeeOnly(false));
    let unlocked = log.model.privacy().clone();
    log.ok(other, edit(locked, NonTeeMemory(true)));
    restart(&mut log);
    assert_eq!(*log.model.privacy(), unlocked);
    assert!(!unlocked.tee_only && !unlocked.non_tee_memory);
}

// Insert the literal body so duplicate keys reach the signed record.
fn parse(log: &Log, body: &str) -> Result<SignedRecord, serde_json::Error> {
    let record = record(device(), log.model.next_n(&device()), Body::Unknown);
    let bytes = serde_json::to_string(&record)
        .unwrap()
        .replace(r#"{"kind":"unknown"}"#, body)
        .into_bytes();
    let sig = SignedRecord::sign_json(&account_key(), &bytes);
    SignedRecord::parse(sig, bytes)
}

#[test]
fn numeric_kinds_preserve_old_husks_and_cannot_unlock() {
    let mut log = Log::new();
    let unlock = json!({
        "kind": 23, "version": "v1", "after": null,
        "change": {"tee_only": false},
    });
    assert!(parse(&log, &unlock.to_string()).is_err());

    // Buffered kinds in a husk can be indices. 15 meant About, which
    // never holds as a husk, even for a later list.
    let about = json!({"kind": 15, "home": home(), "text": ""});
    for was in [about, unlock] {
        let seq = log.model.seq() + 1;
        let body = json!({
            "kind": "purged", "v": 8, "seq": seq,
            "hash": "00".repeat(32), "was": was,
        });
        let signed = parse(&log, &body.to_string()).unwrap();
        if was["kind"] == 15 {
            let Body::Purged { was, .. } = &signed.record.body else {
                panic!()
            };
            assert!(matches!(**was, Body::About(_)));
        }
        assert_eq!(log.model.apply(seq, signed), Err(NotApplied::Dropped));
        assert_eq!(log.model.privacy(), &PrivacyPreferences::default());
    }
}

#[test]
fn unsupported_privacy_closes_access_even_after_unlock() {
    for unlocked in [false, true] {
        let mut log = Log::new();
        if unlocked {
            update(&mut log, TeeOnly(false));
            update(&mut log, NonTeeMemory(true));
            update(&mut log, WarnOnSwitch(false));
        }
        let after = log.model.privacy().revision;
        let valid =
            serde_json::to_string(&edit(after, TeeOnly(false))).unwrap();
        let signed = parse(&log, &valid).unwrap();
        assert_eq!(signed.record.body, edit(after, TeeOnly(false)));
        let change = r#"{"tee_only":false}"#;
        let mut bad = vec![
            r#"{"kind":"privacy"}"#.to_owned(),
            valid.replace(r#""v1""#, "0"),
            valid.replace(r#""v1""#, r#""v2""#),
            valid.replace(r#""v1""#, r#""v1","version":"v1""#),
            valid.replace(r#""v1""#, r#""v1","unknown":true"#),
            valid.replace(change, r#"{"tee_only":0}"#),
            valid.replace(change, r#"{"unknown":true}"#),
            valid.replace(change, r#"{"tee_only":true,"tee_only":false}"#),
            valid.replace(change, r#"["tee_only",false]"#),
            valid.replace(change, r#"{"unlocked_model":{"fixed":{"id":"a"}}}"#),
            valid.replace(change, r#"{"unlocked_model":0}"#),
            valid.replace(change, r#"{"unlocked_model":{"unset":null}}"#),
            valid.replace(
                change,
                r#"{"unlocked_model":{"fixed":"a","fixed":"b"}}"#,
            ),
        ];
        let predecessor = json!(after).to_string();
        bad.push(valid.replace(&format!(r#""after":{predecessor},"#), ""));
        bad.push(valid.replace(&predecessor, "1"));
        if let Some(PrivacyRevision { seq, record }) = after {
            let name = json!(record).to_string();
            let array = json!([record.writer, record.n]);
            bad.extend([
                valid.replace(&predecessor, &json!([seq, record]).to_string()),
                valid.replace(&name, &array.to_string()),
                valid.replace(r#""writer":"#, r#""extra":0,"writer":"#),
                valid.replace(r#""writer":"#, r#""n":0,"writer":"#),
                valid.replace(r#""seq":"#, r#""extra":0,"seq":"#),
            ]);
        }
        for body in bad {
            let signed = parse(&log, &body).unwrap();
            assert_eq!(
                signed.record.body,
                Body::Privacy(Privacy::Unknown),
                "{body}"
            );
            let seq = log.model.seq() + 1;
            let record = signed.record.as_ref();
            let mut records = log.records.clone();
            records.push(Some(signed));
            let expected = PrivacyPreferences {
                revision: Some(PrivacyRevision { seq, record }),
                ..PrivacyPreferences::default()
            };
            assert_eq!(read(&records).privacy(), &expected, "{body}");
        }
    }
}
