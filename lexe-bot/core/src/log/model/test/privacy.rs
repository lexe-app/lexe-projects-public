//! Account privacy edits, as signed and replayed by two devices.

use super::*;
use crate::log::{
    ModelTarget,
    PrivacyChange::{NonTeeMemory, TeeOnly, UnlockedModel, WarnOnSwitch},
    erase::entry_hash,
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
    signed_json(bytes)
}

fn signed_json(bytes: Vec<u8>) -> Result<SignedRecord, serde_json::Error> {
    let sig = SignedRecord::sign_json(&account_key(), &bytes);
    SignedRecord::parse(sig, bytes)
}

#[test]
fn model_selections_stay_pending_even_when_malformed() {
    let mut log = Log::new();
    let c = chat(1);
    let selection = log.ok(home(), chat_body(c, "Chat", None));
    let history = log.ok(home(), user(1, c, None, None));
    update(&mut log, TeeOnly(false));

    // Insert the request literally to preserve repeated fields.
    let envelope = request_to(home(), Some(c), Request::Unknown);
    let envelope = serde_json::to_string(&envelope).unwrap();
    let signed = |request: &str| {
        let body = envelope.replace(r#"{"kind":"unknown"}"#, request);
        parse(&log, &body).unwrap()
    };
    let select = |target, history, privacy| Request::SelectModel {
        intent: Some(ModelSelection {
            target,
            selection,
            history,
            privacy,
        }),
    };
    let model = ModelId::from("b");
    let tee = select(ModelTarget::Tee(model.clone()), None, None);
    let valid = json!({
        "kind": "select_model", "target": {"tee": "b"},
        "selection": selection, "history": null, "privacy": null,
    });
    assert_eq!(json!(tee), valid);
    assert_eq!(tee.names_chat(), None);
    assert_eq!(tee.creates(), None);
    assert!(!tee.moves_head() && !tee.is_turn());
    let confirmed = select(
        ModelTarget::ZdrConfirmed(model.clone()),
        Some(history),
        log.model.privacy().revision,
    );
    let suppressed = select(
        ModelTarget::ZdrWarningOff(model),
        Some(history),
        log.model.privacy().revision,
    );
    for request in [&tee, &confirmed, &suppressed] {
        let parsed = signed(&json!(request).to_string());
        assert_eq!(
            parsed.record.body,
            request_to(home(), Some(c), request.clone())
        );
        let Request::SelectModel { intent } = request else {
            panic!()
        };
        let mut model = log.model.clone();
        let re = parsed.record.as_ref();
        model.apply(model.seq() + 1, parsed).unwrap();
        assert_eq!(model.selection_candidate(&re), intent.as_ref());
    }

    let full = serde_json::to_string(&confirmed).unwrap();
    let empty = serde_json::to_string(&tee).unwrap();
    let target = r#"{"tee":"b"}"#;
    let mut bad = vec![
        r#"{"kind":15,"target":{"tee":"b"}}"#.to_owned(),
        empty.replace(target, r#"{"other":"b"}"#),
        empty.replace(target, r#"{"tee":"b","tee":"b"}"#),
        empty.replace(target, r#"{"tee":"b","zdr_confirmed":"b"}"#),
        empty.replace(target, r#"{"tee":{"a":{"b":1}}}"#),
        empty.replace(target, "0"),
        empty.replace(target, "null"),
        empty.replace(target, r#"{"tee":"b"},"extra":true"#),
        empty.replace(target, r#"["tee","b"]"#),
        empty.replace(r#""history":null"#, r#""history":null,"history":null"#),
        full.replace(r#""writer":"#, r#""extra":0,"writer":"#),
        full.replace(r#""seq":"#, r#""seq":1,"seq":"#),
        full.replace(
            &serde_json::to_string(&selection).unwrap(),
            &json!([selection.writer, selection.n]).to_string(),
        ),
    ];
    for key in ["target", "selection", "history", "privacy"] {
        let mut missing = valid.clone();
        missing.as_object_mut().unwrap().remove(key);
        bad.push(missing.to_string());
    }
    for request in bad {
        let mut model = log.model.clone();
        let accepted = model.apply(model.seq() + 1, signed(&request)).unwrap();
        let re = accepted.record.as_ref();
        let pending = model.pending(&home()).next().unwrap();
        assert_eq!(pending.re, re);
        assert_eq!(model.selection_candidate(&re), None);
        assert_eq!(pending.chat, Some(c));
        assert_eq!(
            pending.request,
            Request::SelectModel { intent: None },
            "{request}"
        );
        assert!(!model.running(&c));
    }

    // Numeric request kinds in buffered bodies retain their old meanings.
    let older = signed(r#"{"kind":12,"effort":null}"#);
    assert_eq!(
        older.record.body,
        request_to(home(), Some(c), Request::SetEffort { effort: None })
    );
}

fn tee_selection(selection: RecordRef) -> Request {
    Request::SelectModel {
        intent: Some(ModelSelection {
            target: ModelTarget::Tee(ModelId::from("a")),
            selection,
            history: None,
            privacy: None,
        }),
    }
}

fn selection_request() -> (Log, Record) {
    let mut log = Log::new();
    let c = chat(1);
    let selection = log.ok(home(), chat_body(c, "Chat", None));
    let body = about(c, tee_selection(selection));
    let record = record(device(), log.model.next_n(&device()), body);
    (log, record)
}

#[test]
fn only_an_original_pending_device_selection_is_a_candidate() {
    let (mut log, record) = selection_request();
    let re = record.as_ref();
    let key = ed25519::KeyPair::from_seed(&[0xde; 32]);
    let signed = SignedRecord::sign_from_device(&account_key(), &key, record);
    let log_key = AgentSecret::new(Secret::new([7; 32])).derive_log_key();
    let sealed = log_key
        .seal_signed(&mut FastRng::from_u64(1), &signed)
        .unwrap();
    let opened = log_key.open_record(&sealed).unwrap();
    assert_eq!(opened.device(), Some(*key.public_key()));
    let seq = log.model.seq() + 1;
    log.model.apply(seq, signed).unwrap();
    log.records.push(Some(opened));
    let mut replay = read(&log.records);
    let intent = log.model.selection_candidate(&re).unwrap();
    assert_eq!(intent.target, ModelTarget::Tee(ModelId::from("a")));
    assert_eq!(replay.selection_candidate(&re), Some(intent));
    replay.withhold(&re);
    assert_eq!(replay.selection_candidate(&re), None);
    assert_eq!(replay.withheld(&home()).next().unwrap().re, re);
}

#[test]
fn a_selection_checks_the_writer_epoch_and_original_scope() {
    let (mut log, mut record) = selection_request();
    record.epoch = 1;
    let body = record.body.clone();
    let (_, result) = log.append(&account_key(), record);
    assert_eq!(result, Err(NotApplied::Dropped));
    log.forges(&home_key(home()), device(), body.clone());
    let own = log.ok(home(), body.clone());
    let routine = routine_of(home()).id;
    let trial = log.request(with_trial(body.clone(), routine));
    let run = RoutineRun { routine, at: 1 };
    assert_eq!(
        log.rejects(device(), with_run(body, run)),
        Rejection::NotHome
    );
    let model = read(&log.records);
    assert_eq!(pending(&model, home()), [own, trial]);
    assert_eq!(model.pending(&home()).last().unwrap().trial, None);
    for name in [own, trial] {
        assert_eq!(model.selection_candidate(&name), None);
    }
}

#[test]
fn a_selection_needs_a_created_chat_at_its_position() {
    let mut log = Log::new();
    let c = chat(1);
    let request = tee_selection(RecordRef {
        writer: home().into(),
        n: 0,
    });
    let body = about(c, request.clone());
    assert_eq!(log.rejects(device(), body.clone()), Rejection::UnknownChat);
    let chatless = log.request(request_to(home(), None, request.clone()));
    log.request(new_chat(c));
    let reserved = log.request(body.clone());
    log.ok(home(), chat_body(c, "Chat", None));
    log.ok(device(), home_body(other_home(), false));
    let misrouted = request_to(other_home(), Some(c), request);
    assert_eq!(log.rejects(device(), misrouted), Rejection::OtherHome);
    assert_eq!(
        log.rejects(other_home(), body.clone()),
        Rejection::NotItsHome
    );
    let current = log.request(body);
    let model = read(&log.records);
    assert_eq!(model.selection_candidate(&chatless), None);
    assert_eq!(model.selection_candidate(&reserved), None);
    assert!(model.selection_candidate(&current).is_some());
}

#[test]
fn a_decoded_selection_alone_cannot_prove_intent() {
    let (log, record) = selection_request();
    let re = record.as_ref();
    let json = serde_json::to_string(&record).unwrap();
    let kind = r#""kind":"select_model""#;
    let run = r#","run":null"#;
    let positional = json!([1, 0, device(), re.n, 0, record.body]);
    for input in [
        json.replace(kind, r#""kind":15"#),
        json.replace(kind, r#""kind":15"#)
            .replace(run, r#","run":null,"extra":{"kind":"select_model"}"#),
        json.replace(run, ""),
        json.replace(run, r#","run":null,"trial":null"#),
        json.replace(run, r#","run":null,"extra":{"kind":15}"#),
        json.replace(run, r#","run":null,"x":1,"x":2"#),
        json.replace(r#""at":0"#, r#""at":0,"device":null"#),
        positional.to_string(),
    ] {
        assert_ne!(input, json);
        let signed = signed_json(input.into_bytes()).unwrap();
        let mut model = log.model.clone();
        let accepted = model.apply(model.seq() + 1, signed).unwrap();
        assert_eq!(accepted.record, record);
        assert_eq!(pending(&model, home()), [re]);
        assert_eq!(model.selection_candidate(&re), None);
    }
    let unknown = json.replace(kind, r#""kind":"15""#);
    let signed = signed_json(unknown.into_bytes()).unwrap();
    let mut model = log.model.clone();
    model.apply(model.seq() + 1, signed).unwrap();
    assert_eq!(
        model.pending(&home()).next().unwrap().request,
        Request::Unknown
    );
    assert_eq!(model.selection_candidate(&re), None);

    for input in [
        json.replace(kind, r#""kind":15,"kind":"select_model""#),
        json.replace(kind, r#""kind":{"kind":15}"#),
        json.replace(r#""kind":"request""#, r#""kind":2"#),
        json.replace(run, r#","run":null,"chat":null"#),
    ] {
        assert!(signed_json(input.into_bytes()).is_err());
    }
}

#[test]
fn selection_husks_keep_their_hash_rules_and_supply_no_candidate() {
    let (log, record) = selection_request();
    let seq = log.model.seq() + 1;
    let was = json!(record.body);
    let mut ordinal = was.clone();
    ordinal["request"]["kind"] = json!(15);
    let mut missing = was.clone();
    missing["request"]
        .as_object_mut()
        .unwrap()
        .remove("history");
    let pk = *account_key().public_key();
    for (list, body, holds) in [
        (7, &was, false),
        (8, &was, true),
        (7, &ordinal, false),
        (8, &ordinal, false),
        (8, &missing, false),
        (HUSK_VERSION + 1, &ordinal, true),
    ] {
        let husk = json!({
            "kind": "purged", "v": list, "seq": seq,
            "hash": "ab".repeat(32), "was": body,
        });
        let signed = parse(&log, &husk.to_string()).unwrap();
        let re = signed.record.as_ref();
        let bytes = signed.to_bytes();
        let hash = entry_hash(&pk, seq, &bytes, Some(&signed));
        let original = entry_hash(&pk, seq, &bytes, None);
        assert_eq!(hash, if holds { [0xab; 32] } else { original });
        let mut model = log.model.clone();
        let result = model.apply(seq, signed);
        if holds {
            assert_eq!(json!(result.unwrap().record.body), was);
            assert_eq!(pending(&model, home()), [re]);
        } else {
            assert_eq!(result, Err(NotApplied::Dropped));
        }
        assert_eq!(model.selection_candidate(&re), None);
    }
}

#[test]
fn only_an_ack_answers_a_model_selection() {
    let mut log = Log::new();
    let c = chat(1);
    let selection = log.ok(home(), chat_body(c, "Chat", None));
    let request = tee_selection(selection);
    let body = request_to(home(), Some(c), request.clone());
    let re = log.request(body.clone());
    log.ok(home(), chat_body(c, "Chat", Some(re)));
    assert_eq!(pending(&log.model, home()), [re]);
    log.ok(home(), ack(re));
    assert_eq!(log.model.selection_candidate(&re), None);
    log.ok(home(), ack(re));
    let early = RecordRef {
        writer: device(),
        n: log.model.next_n(&device()),
    };
    log.ok(home(), ack(early));
    assert_eq!(log.request(body.clone()), early);
    assert_eq!(log.model.selection_candidate(&early), None);
    assert!(pending(&log.model, home()).is_empty());
    let stray = log.model.stray_answers().iter().map(|(_, why)| *why);
    assert_eq!(
        stray.collect::<Vec<_>>(),
        [StrayAnswer::WrongKind, StrayAnswer::Second]
    );

    let chatless = log.request(request_to(home(), None, request));
    log.request(body);
    let seq = log.model.seq();
    log.ok(device(), Body::Delete { chat: c });
    let replay = read(&log.records);
    assert_eq!(pending(&replay, home()), [chatless]);
    assert!(!replay.owed().seqs().contains(&seq));
    log.ok(device(), home_body(home(), true));
    assert!(pending(&read(&log.records), home()).is_empty());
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
            "kind": "purged", "v": HUSK_VERSION + 1, "seq": seq,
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
