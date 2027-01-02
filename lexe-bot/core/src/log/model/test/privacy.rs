//! Account privacy edits, as signed and replayed by two devices.

use super::*;
use crate::log::{
    PrivacyChange::{NonTeeMemory, TeeOnly, UnlockedModel, WarnOnSwitch},
    erase::{entry_hash, replaces},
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
        effort_fixed: false,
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

/// A lock whose `after` names a record that the log doesn't hold takes
/// effect, as any stale lock does, and invalidates outstanding grants.
#[test]
fn a_lock_may_name_a_relock_that_the_log_lacks() {
    let mut log = Log::new();
    update(&mut log, TeeOnly(false));
    let unlocked = log.model.privacy().revision;
    let record = RecordRef {
        writer: WriterId::from_array([0xd2; 16]),
        n: 7,
    };
    let lost = Some(PrivacyRevision { seq: 0, record });
    let record = log.ok(device(), edit(lost, TeeOnly(true)));
    let locked = log.model.privacy().clone();
    assert!(locked.tee_only);
    let seq = log.model.seq();
    assert_eq!(locked.revision, Some(PrivacyRevision { seq, record }));

    for after in [unlocked, lost] {
        log.ok(device(), edit(after, TeeOnly(false)));
        assert_eq!(*log.model.privacy(), locked);
    }
    restart(&mut log);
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
    // Only the last two name this chat's history and privacy revisions.
    for (request, matches) in
        [(&tee, false), (&confirmed, true), (&suppressed, true)]
    {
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
        let expected = if matches { intent.as_ref() } else { None };
        assert_eq!(model.selection_candidate(&re), expected);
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
    log.forges(&home_key(home()), device(), body);

    // Drops alone rule out every candidate. Check scope on a clean log.
    let (mut log, record) = selection_request();
    let body = record.body;
    let own = log.ok(home(), body.clone());
    let routine = routine_of(home()).id;
    let trial = log.request(with_trial(body.clone(), routine));
    let run = RoutineRun { routine, at: 1 };
    assert_eq!(
        log.rejects(device(), with_run(body, run)),
        Rejection::NotHome
    );
    let model = read(&log.records);
    assert!(model.selection_context(&chat(1)).is_some());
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
    let other = log.ok(
        other_home(),
        chat_body_on(other_home(), chat(2), "Other", None),
    );
    assert_eq!(
        log.rejects(other_home(), body.clone()),
        Rejection::NotItsHome
    );
    // Same count as this chat's first record, but a different writer.
    assert_eq!(other.n, 0);
    let wrong = log.request(about(c, tee_selection(other)));
    let current = log.request(body);
    let model = replay(&log.records);
    assert_eq!(model.selection_candidate(&chatless), None);
    assert_eq!(model.selection_candidate(&reserved), None);
    assert_eq!(model.selection_candidate(&wrong), None);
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
    let re = log.request(body);
    let rewritten = log.ok(home(), chat_body(c, "Chat", Some(re)));
    assert_eq!(pending(&log.model, home()), [re]);
    assert_eq!(log.model.selection_candidate(&re), None);
    log.ok(home(), ack(re));
    assert_eq!(log.model.selection_candidate(&re), None);
    log.ok(home(), ack(re));
    let early = RecordRef {
        writer: device(),
        n: log.model.next_n(&device()),
    };
    log.ok(home(), ack(early));
    let body = about(c, tee_selection(rewritten));
    assert_eq!(log.request(body.clone()), early);
    assert_eq!(log.model.selection_candidate(&early), None);
    assert!(pending(&log.model, home()).is_empty());
    let stray = log.model.stray_answers().iter().map(|(_, why)| *why);
    assert_eq!(
        stray.collect::<Vec<_>>(),
        [StrayAnswer::WrongKind, StrayAnswer::Second]
    );

    let chatless = log.request(request_to(home(), None, request));
    let cancelled = log.request(body);
    assert!(log.model.selection_candidate(&cancelled).is_some());
    let seq = log.model.seq();
    log.ok(device(), Body::Delete { chat: c });
    let replay = read(&log.records);
    assert_eq!(pending(&replay, home()), [chatless]);
    assert_eq!(replay.selection_context(&c), None);
    assert_eq!(replay.selection_candidate(&cancelled), None);
    assert!(!replay.owed().seqs().contains(&seq));
    log.ok(device(), home_body(home(), true));
    assert!(pending(&read(&log.records), home()).is_empty());
}

fn select_at(
    log: &mut Log,
    chat: ChatId,
    context: SelectionContext,
) -> RecordRef {
    let intent = ModelSelection {
        target: ModelTarget::Tee(ModelId::from("a")),
        selection: context.selection,
        history: context.history,
        privacy: context.privacy,
    };
    select_model(log, chat, intent)
}

fn select_model(
    log: &mut Log,
    chat: ChatId,
    intent: ModelSelection,
) -> RecordRef {
    let request = Request::SelectModel {
        intent: Some(intent),
    };
    log.request(about(chat, request))
}

// Reopen each record so replay sees the writer's serialized fields.
fn replay(records: &[Option<SignedRecord>]) -> Model {
    let key = AgentSecret::new(Secret::new([7; 32])).derive_log_key();
    let mut rng = FastRng::from_u64(1);
    let records = records
        .iter()
        .map(|entry| {
            let sealed = key.seal_signed(&mut rng, entry.as_ref()?).unwrap();
            Some(key.open_record(&sealed).unwrap())
        })
        .collect::<Vec<_>>();
    read(&records)
}

#[test]
fn every_accepted_chat_rewrite_invalidates_a_selection() {
    let mut log = Log::new();
    let c = chat(1);
    let write = |title: &str, model: &str, effort: Option<&str>| Body::Chat {
        chat: c,
        home: home(),
        title: title.to_owned(),
        model: Some(ModelId::from(model)),
        effort: effort.map(Effort::from),
        level: None,
        re: None,
    };
    let selection = log.ok(home(), write("Chat", "a", None));
    let mut context = SelectionContext {
        selection,
        history: None,
        privacy: None,
    };
    assert_eq!(log.model.selection_context(&c), Some(context));
    let first = select_at(&mut log, c, context);
    let mut current = first;
    for change in [
        write("Chat", "b", None),
        write("Chat", "a", None),
        write("Title", "a", None),
        write("Title", "a", Some("high")),
        write("Title", "a", Some("high")),
    ] {
        assert!(log.model.selection_candidate(&current).is_some());
        context.selection = log.ok(home(), change);
        assert_eq!(log.model.selection_context(&c), Some(context));
        assert_eq!(log.model.selection_candidate(&current), None);
        assert_eq!(log.model.selection_candidate(&first), None);
        current = select_at(&mut log, c, context);
    }
    log.ok(device(), home_body(other_home(), false));
    log.ok(
        other_home(),
        chat_body_on(other_home(), chat(2), "Other", None),
    );
    assert_eq!(
        log.rejects(other_home(), chat_body(c, "X", None)),
        Rejection::NotItsHome
    );
    let model = replay(&log.records);
    assert_eq!(model.selection_context(&c), Some(context));
    assert!(model.selection_candidate(&current).is_some());
    assert_eq!(model.selection_candidate(&first), None);
    log.ok(device(), home_body(home(), true));
    let model = replay(&log.records);
    assert_eq!(model.selection_context(&c), None);
    assert_eq!(model.selection_candidate(&current), None);
    assert!(model.selection_context(&chat(2)).is_some());
}

#[test]
fn history_tracks_nodes_rewinds_and_the_forks_own_head() {
    let (mut log, _) = selection_request();
    let c = chat(1);
    let mut context = log.model.selection_context(&c).unwrap();
    let empty = select_at(&mut log, c, context);
    let node = log.ok(home(), user(1, c, None, None));
    context.history = Some(node);
    let at_node = select_at(&mut log, c, context);
    assert_eq!(log.model.selection_candidate(&empty), None);
    assert_eq!(
        log.rejects(home(), head(c, Some(9), None)),
        Rejection::UnknownNode
    );
    assert_eq!(
        log.rejects(home(), user(2, c, None, None)),
        Rejection::NotAtHead
    );
    assert_eq!(log.model.selection_context(&c), Some(context));

    let f = chat(2);
    let fork = log.request(request_to(
        home(),
        None,
        Request::Fork {
            chat: f,
            from_chat: c,
            head: Some(id(1)),
        },
    ));
    let selection = log.ok(home(), chat_body(f, "Fork", Some(fork)));
    let adopted = log.ok(home(), head(f, Some(1), None));
    let fork_context = SelectionContext {
        selection,
        history: Some(adopted),
        privacy: None,
    };
    assert_eq!(log.model.selection_context(&f), Some(fork_context));
    let wrong = select_at(
        &mut log,
        f,
        SelectionContext {
            selection,
            ..context
        },
    );
    let on_fork = select_at(&mut log, f, fork_context);
    assert!(log.model.selection_candidate(&at_node).is_some());
    let rewind = log.ok(home(), head(c, None, None));
    context.history = Some(rewind);
    assert_eq!(log.model.selection_context(&c), Some(context));
    assert_eq!(log.model.selection_candidate(&empty), None);
    let rewound = select_at(&mut log, c, context);
    assert!(log.model.selection_candidate(&rewound).is_some());
    context.history = Some(log.ok(home(), head(c, Some(1), None)));
    assert_eq!(log.model.selection_candidate(&at_node), None);
    assert_eq!(log.model.selection_candidate(&rewound), None);
    context.selection = log.ok(home(), chat_body(c, "New title", None));
    let model = replay(&log.records);
    assert_eq!(model.selection_context(&c), Some(context));
    assert_eq!(model.selection_context(&f), Some(fork_context));
    assert!(model.selection_candidate(&on_fork).is_some());
    for re in [wrong, empty, at_node, rewound] {
        assert_eq!(model.selection_candidate(&re), None);
    }
}

#[test]
fn predicted_revisions_cannot_catch_up_to_a_selection() {
    let (mut log, _) = selection_request();
    let c = chat(1);
    let mut context = log.model.selection_context(&c).unwrap();
    let writer = home().into();
    context.selection = RecordRef {
        writer,
        n: log.model.next_n(&writer),
    };
    let future_chat = select_at(&mut log, c, context);
    log.ok(home(), chat_body(c, "New", None));
    assert_eq!(log.model.selection_context(&c), Some(context));
    assert_eq!(replay(&log.records).selection_candidate(&future_chat), None);

    context.history = Some(RecordRef {
        writer,
        n: log.model.next_n(&writer),
    });
    let future_head = select_at(&mut log, c, context);
    log.ok(home(), head(c, None, None));
    assert_eq!(log.model.selection_context(&c), Some(context));
    assert_eq!(replay(&log.records).selection_candidate(&future_head), None);

    let other = WriterId::from_array([0xd2; 16]);
    let record = RecordRef {
        writer: other,
        n: 0,
    };
    let seq = log.model.seq() + 2;
    context.privacy = Some(PrivacyRevision { seq, record });
    let future_edit = select_at(&mut log, c, context);
    log.ok(other, edit(None, TeeOnly(false)));
    let fresh = select_at(&mut log, c, context);
    let model = replay(&log.records);
    assert_eq!(model.selection_context(&c), Some(context));
    assert_eq!(model.selection_candidate(&future_edit), None);
    assert!(model.selection_candidate(&fresh).is_some());
}

#[test]
fn selections_follow_only_effective_privacy_edits() {
    let (mut log, _) = selection_request();
    let c = chat(1);
    update(&mut log, TeeOnly(false));
    let context = log.model.selection_context(&c).unwrap();
    let revision = context.privacy.unwrap();
    let current = select_at(&mut log, c, context);
    let mut wrong_seq = revision;
    wrong_seq.seq += 1;
    let mut wrong_record = revision;
    wrong_record.record.n += 1;
    for privacy in [None, Some(wrong_seq), Some(wrong_record)] {
        let stale =
            select_at(&mut log, c, SelectionContext { privacy, ..context });
        assert_eq!(log.model.selection_candidate(&stale), None);
    }
    log.ok(device(), edit(None, NonTeeMemory(true)));
    assert!(replay(&log.records).selection_candidate(&current).is_some());
    update(&mut log, TeeOnly(true));
    assert_eq!(log.model.selection_candidate(&current), None);
    let locked = log.model.selection_context(&c).unwrap();
    let fresh = select_at(&mut log, c, locked);
    assert!(log.model.selection_candidate(&fresh).is_some());
    update(&mut log, TeeOnly(true));
    assert_eq!(log.model.selection_candidate(&fresh), None);
    update(&mut log, TeeOnly(false));
    assert_eq!(log.model.selection_candidate(&current), None);
    let unlocked = log.model.selection_context(&c).unwrap();
    let before_reset = select_at(&mut log, c, unlocked);
    assert!(log.model.selection_candidate(&before_reset).is_some());
    log.ok(device(), Body::Privacy(Privacy::Unknown));
    let model = replay(&log.records);
    assert_eq!(model.selection_candidate(&before_reset), None);
    assert_eq!(model.selection_candidate(&fresh), None);
    assert_eq!(model.selection_candidate(&current), None);
}

#[test]
fn gaps_hide_selections_even_when_the_references_match() {
    let (mut log, choice) = selection_request();
    let re = log.request(choice.body);
    assert!(log.model.selection_candidate(&re).is_some());
    let seq = log.model.seq();
    let mut gap = log.model.clone();
    let next = record(device(), gap.next_n(&device()), Body::Unknown);
    gap.apply(seq + 2, SignedRecord::sign(&account_key(), next))
        .unwrap();
    assert!(gap.skips().is_empty());
    assert_eq!(gap.selection_candidate(&re), None);
    *log.counts.get_mut(&device()).unwrap() += 1;
    log.ok(device(), Body::Unknown);
    let model = replay(&log.records);
    assert!(model.missing().is_empty());
    assert_eq!(model.selection_candidate(&re), None);
    assert_eq!(model.selection_context(&chat(1)), None);
}

#[test]
fn uncounted_positions_hide_selections_live_and_from_a_hash() {
    let (mut log, choice) = selection_request();
    let index = log.records.len();
    let re = log.request(choice.body);
    assert!(log.model.selection_candidate(&re).is_some());

    let lock = edit(None, TeeOnly(true));
    let other = WriterId::from_array([0xd2; 16]);
    let edit = record(other, 0, lock.clone());
    let forged = SignedRecord::sign(&home_key(home()), edit.clone());
    let sign = |record| SignedRecord::sign(&account_key(), record);
    let epoch = sign(Record { epoch: 1, ..edit });
    let repeated = sign(record(device(), 0, lock.clone()));
    let overflow = sign(record(other, u64::MAX, lock));
    for (entry, drop_cause, rejection) in [
        (forged, Some(DropCause::Signature), None),
        (epoch, Some(DropCause::Epoch), None),
        (repeated, None, Some(Rejection::Replayed)),
        (overflow, None, Some(Rejection::Overflow)),
    ] {
        // Insert immediately before or after the request. A hash-only
        // replica calls apply_unreadable at exactly the same position.
        for at in [index, index + 1] {
            let seq = at as u64 + 1;
            let mut records = log.records.clone();
            records.insert(at, Some(entry.clone()));
            let live = replay(&records);
            assert_eq!(
                live.dropped().last.back().copied(),
                drop_cause.map(|c| (seq, c))
            );
            assert_eq!(
                live.rejected().last().copied(),
                rejection.map(|r| (seq, r))
            );
            records[at] = None;
            let cached = replay(&records);
            assert_eq!(cached.rejected(), [(seq, Rejection::Unreadable)]);
            for model in [&live, &cached] {
                assert!(model.missing().is_empty());
                assert!(model.skips().is_empty());
                assert_eq!(model.privacy(), log.model.privacy());
                assert_eq!(pending(model, home()), [re]);
                assert_eq!(model.selection_context(&chat(1)), None);
                assert_eq!(model.selection_candidate(&re), None);
            }
        }
    }
}

#[test]
fn counted_rejections_and_unknown_kinds_keep_selection_context() {
    let (mut log, choice) = selection_request();
    let context = log.model.selection_context(&chat(1)).unwrap();
    let unrelated = |log: &mut Log| {
        log.ok(device(), Body::Unknown);
        assert_eq!(
            log.rejects(home(), edit(None, TeeOnly(true))),
            Rejection::NotDevice
        );
    };
    unrelated(&mut log);
    let re = log.request(choice.body);
    unrelated(&mut log);
    let model = replay(&log.records);
    assert_eq!(model.selection_context(&chat(1)), Some(context));
    assert!(model.selection_candidate(&re).is_some());
}

fn empty_husk(signed: &SignedRecord, seq: u64, hash: [u8; 32]) -> Record {
    let mut record = signed.record.clone();
    record.body = Body::Purged {
        v: 8,
        seq,
        hash,
        was: Box::new(record.body),
    };
    record
}

#[test]
fn purging_a_selection_removes_only_its_evidence() {
    let (mut log, choice) = selection_request();
    let context = log.model.selection_context(&chat(1)).unwrap();
    let index = log.records.len();
    let re = log.request(choice.body.clone());
    let seq = log.model.seq();
    let other = log.request(choice.body);
    assert!(log.model.selection_candidate(&re).is_some());
    log.ok(
        device(),
        Body::Purge {
            seqs: vec![(seq, 1)],
            blobs: vec![],
        },
    );

    // List 8 accepts this standalone husk, though a reader holding the
    // original cannot replace it since a selection has nothing to blank.
    let original = log.records[index].as_ref().unwrap();
    let hash = [0xab; 32];
    assert!(husk(original, seq, hash).is_none());
    let record = empty_husk(original, seq, hash);
    let replacement = SignedRecord::sign(&account_key(), record);
    assert!(!replaces(
        account_key().public_key(),
        seq,
        &replacement,
        original,
        hash
    ));
    let held = replay(&log.records);
    log.records[index] = Some(replacement);
    let erased = replay(&log.records);
    for model in [&log.model, &held, &erased] {
        assert_eq!(pending(model, home()), [re, other]);
        assert_eq!(model.selection_context(&chat(1)), Some(context));
        assert_eq!(model.selection_candidate(&re), None);
        assert!(model.selection_candidate(&other).is_some());
    }
}

#[test]
fn a_husk_cannot_supply_either_chat_revision() {
    let (mut log, _) = selection_request();
    let c = chat(1);
    let chat_seq = log.model.seq();
    log.ok(home(), user(1, c, None, None));
    let node_seq = log.model.seq();
    let context = log.model.selection_context(&c).unwrap();
    let re = select_at(&mut log, c, context);
    assert!(replay(&log.records).selection_candidate(&re).is_some());
    for seq in [chat_seq, node_seq] {
        let mut records = log.records.clone();
        let entry = &mut records[seq as usize - 1];
        let replacement =
            husk(entry.as_ref().unwrap(), seq, [0xab; 32]).unwrap();
        *entry = Some(SignedRecord::sign(&account_key(), replacement));
        let model = replay(&records);
        assert_eq!(model.dropped().count, 0);
        assert!(model.rejected().is_empty());
        assert_eq!(pending(&model, home()), [re]);
        assert_eq!(model.selection_context(&c), None);
        assert_eq!(model.selection_candidate(&re), None);

        let mut held = log.model.clone();
        let purge = Body::Purge {
            seqs: vec![(seq, 1)],
            blobs: vec![],
        };
        let signed = parse(&log, &json!(purge).to_string()).unwrap();
        held.apply(held.seq() + 1, signed).unwrap();
        assert_eq!(held.selection_context(&c), None);
        assert_eq!(held.selection_candidate(&re), None);
    }
}

fn model_chat(model: &str, re: Option<RecordRef>) -> Body {
    titled_chat("Chat", model, re)
}

fn titled_chat(title: &str, model: &str, re: Option<RecordRef>) -> Body {
    Body::Chat {
        chat: chat(1),
        home: home(),
        title: title.to_owned(),
        model: Some(ModelId::from(model)),
        effort: None,
        level: None,
        re,
    }
}

fn pending_selection() -> (Log, RecordRef) {
    let (mut log, choice) = selection_request();
    let re = log.request(choice.body);
    (log, re)
}

fn no_result(log: &Log, revision: RecordRef) {
    for model in [&log.model, &replay(&log.records)] {
        assert_eq!(model.selection_result(&chat(1), &revision), None);
    }
}

#[test]
fn only_the_selection_the_ack_answers_succeeds() {
    let (mut log, _) = selection_request();
    let c = chat(1);
    log.ok(home(), user(1, c, None, None));
    update(&mut log, TeeOnly(false));
    let context = log.model.selection_context(&c).unwrap();
    let first = select_at(&mut log, c, context);
    let first_seq = log.model.seq();
    let re = select_at(&mut log, c, context);
    let intent = log.model.selection_candidate(&re).unwrap().clone();
    let revision = log.ok(home(), model_chat("a", None));
    no_result(&log, revision);
    assert_eq!(log.model.selection_candidate(&re), None);

    // Another writer can interleave without changing any revision.
    log.ok(device(), Body::Read { chat: c, seen: 1 });
    let (_, _, accepted) = log.write(home(), ack(re));
    assert_eq!(accepted.unwrap().answered.unwrap().re, re);
    assert_eq!(pending(&log.model, home()), [first]);
    log.ok(home(), ack(first));
    log.ok(
        device(),
        Body::Purge {
            seqs: vec![(first_seq, 1)],
            blobs: vec![],
        },
    );
    for model in [&log.model, &replay(&log.records)] {
        assert_eq!(model.selection_result(&c, &revision), Some((re, &intent)));
        assert_eq!(model.selection_result(&c, &context.selection), None);
        assert_eq!(model.selection_result(&chat(2), &revision), None);
        let other = RecordRef {
            writer: other_home().into(),
            ..revision
        };
        assert_eq!(model.selection_result(&c, &other), None);
    }
    let rewrite = log.ok(home(), model_chat("a", None));
    no_result(&log, revision);
    no_result(&log, rewrite);
}

#[test]
fn a_same_model_selection_keeps_the_exact_target_and_request() {
    let c = chat(1);
    let id = ModelId::from("a");
    for (target, locked, warns) in [
        (ModelTarget::Tee(id.clone()), true, true),
        (ModelTarget::ZdrConfirmed(id.clone()), false, true),
        (ModelTarget::ZdrConfirmed(id.clone()), false, false),
        (ModelTarget::ZdrWarningOff(id), false, false),
    ] {
        let mut log = Log::new();
        if !locked {
            update(&mut log, TeeOnly(false));
        }
        if !warns {
            update(&mut log, WarnOnSwitch(false));
        }
        let selection = log.ok(home(), model_chat("a", None));
        let intent = ModelSelection {
            target,
            selection,
            history: None,
            privacy: log.model.privacy().revision,
        };
        let first = select_model(&mut log, c, intent.clone());

        let revision = log.ok(home(), titled_chat("New title", "a", None));
        no_result(&log, revision);
        log.ok(home(), ack(first));
        let expected = Some((first, &intent));
        assert_eq!(log.model.selection_result(&c, &revision), expected);

        let again = ModelSelection {
            selection: revision,
            ..intent.clone()
        };
        let second = select_model(&mut log, c, again);
        assert!(log.model.selection_candidate(&second).is_some());
        log.ok(
            home(),
            Body::Ack {
                re: second,
                outcome: refusal(),
                cut: false,
            },
        );
        for model in [&log.model, &replay(&log.records)] {
            assert_eq!(model.selection_result(&c, &revision), expected);
        }
    }
}

#[test]
fn a_faulty_pair_confirms_nothing_when_privacy_forbids_the_choice() {
    let c = chat(1);
    for (target, locked, warns) in [
        (ModelTarget::ZdrConfirmed("b".into()), true, true),
        (ModelTarget::ZdrWarningOff("b".into()), true, false),
        (ModelTarget::ZdrWarningOff("b".into()), false, true),
    ] {
        let mut log = Log::new();
        if !locked {
            update(&mut log, TeeOnly(false));
        }
        if !warns {
            update(&mut log, WarnOnSwitch(false));
        }
        let selection = log.ok(home(), model_chat("a", None));
        let intent = ModelSelection {
            target,
            selection,
            history: None,
            privacy: log.model.privacy().revision,
        };
        let re = select_model(&mut log, c, intent);
        assert!(log.model.selection_candidate(&re).is_some());
        let revision = log.ok(
            home(),
            Body::Chat {
                chat: c,
                home: home(),
                title: "Chat".to_owned(),
                model: Some("b".into()),
                effort: None,
                level: Some(PrivacyLevel::Unchecked),
                re: None,
            },
        );
        assert!(!log.model.selection_waiting(&re));
        log.ok(home(), ack(re));

        for model in [&log.model, &replay(&log.records)] {
            assert_eq!(model.selection_result(&c, &revision), None);
            let chat = model.chat(&c).unwrap();
            assert_eq!(chat.model, Some("b".into()));
            assert_eq!(chat.level, Some(PrivacyLevel::Unchecked));
            assert!(model.pending(&home()).next().is_none());
        }
    }
}

fn refusal() -> Outcome {
    Outcome::Failed {
        message: "Refused".to_owned(),
    }
}

#[test]
fn a_title_change_and_an_ack_for_another_request_prove_no_selection() {
    let mut log = Log::new();
    let c = chat(1);
    let selection = log.ok(home(), model_chat("a", None));
    let re = log.request(about(c, tee_selection(selection)));
    let other = log.request(about(c, Request::SetEffort { effort: None }));
    let revision = log.ok(home(), titled_chat("New title", "a", None));
    let (_, _, answer) = log.write(home(), ack(other));
    assert_eq!(answer.unwrap().answered.unwrap().re, other);
    no_result(&log, revision);
    log.ok(home(), ack(re));
    no_result(&log, revision);
}

#[test]
fn a_replayed_ack_breaks_continuity_even_from_a_hash() {
    let (mut log, re) = pending_selection();
    let revision = log.ok(home(), model_chat("a", None));
    log.ok(home(), ack(re));
    let c = chat(1);
    assert!(log.model.selection_result(&c, &revision).is_some());
    let repeated = log.records.last().unwrap().clone();
    for entry in [repeated, None] {
        let mut records = log.records.clone();
        records.push(entry);
        let model = replay(&records);
        assert!(model.skips().is_empty() && model.missing().is_empty());
        assert_eq!(model.selection_result(&c, &revision), None);
    }
}

#[test]
fn a_selection_result_needs_the_original_device_request() {
    for own in [false, true] {
        let (mut log, choice) = selection_request();
        let re = if own {
            log.ok(home(), choice.body)
        } else {
            log.request(with_trial(choice.body, routine_of(home()).id))
        };
        let revision = log.ok(home(), model_chat("a", None));
        log.ok(home(), ack(re));
        no_result(&log, revision);
    }

    let (mut log, re) = pending_selection();
    let mut restarted = replay(&log.records);
    // A machine reapplies its pairing gate when it reads the request.
    assert!(restarted.selection_candidate(&re).is_some());
    restarted.withhold(&re);
    assert_eq!(restarted.selection_candidate(&re), None);
    let next = log.records.len();
    let revision = log.ok(home(), model_chat("a", None));
    log.model.withhold(&re);
    let (_, _, accepted) = log.write(home(), ack(re));
    assert!(accepted.unwrap().answered.unwrap().withheld);
    assert_eq!(log.model.selection_result(&chat(1), &revision), None);
    for entry in &log.records[next..] {
        restarted
            .apply(restarted.seq() + 1, entry.clone().unwrap())
            .unwrap();
    }
    assert_eq!(restarted.selection_result(&chat(1), &revision), None);
}

#[test]
fn a_selection_needs_one_matching_chat_then_the_homes_next_count() {
    for (model, linked) in
        [(None, false), (Some("A"), false), (Some("a"), true)]
    {
        let (mut log, re) = pending_selection();
        let body = match model {
            Some(id) => model_chat(id, linked.then_some(re)),
            None => chat_body(chat(1), "Chat", None),
        };
        let revision = log.ok(home(), body);
        log.ok(home(), ack(re));
        no_result(&log, revision);
    }

    // A matching chat written before the request cannot be its result.
    let (mut log, _) = selection_request();
    let revision = log.ok(home(), model_chat("a", None));
    let re = log.request(about(chat(1), tee_selection(revision)));
    log.ok(home(), ack(re));
    no_result(&log, revision);

    let (mut log, re) = pending_selection();
    let first = log.ok(home(), model_chat("a", None));
    let second = log.ok(home(), model_chat("a", None));
    log.ok(home(), ack(re));
    no_result(&log, first);
    no_result(&log, second);
}

#[test]
fn even_a_rejected_record_interrupts_the_homes_answer() {
    let (mut log, re) = pending_selection();
    let revision = log.ok(home(), model_chat("a", None));
    assert_eq!(
        log.rejects(home(), edit(None, TeeOnly(true))),
        Rejection::NotDevice
    );
    log.ok(home(), ack(re));
    assert!(log.model.selection_context(&chat(1)).is_some());
    no_result(&log, revision);

    let (mut log, re) = pending_selection();
    let revision = log.ok(home(), model_chat("a", None));
    let writer = WriterId::from(home());
    *log.counts.get_mut(&writer).unwrap() += 1;
    log.ok(home(), ack(re));
    no_result(&log, revision);
}

#[test]
fn early_stray_and_failed_acks_cannot_confirm_a_selection() {
    let (mut log, choice) = selection_request();
    let re = choice.as_ref();
    log.ok(home(), ack(re));
    assert_eq!(log.request(choice.body), re);
    let revision = log.ok(home(), model_chat("a", None));
    let (_, _, second) = log.write(home(), ack(re));
    assert!(second.unwrap().answered.is_none());
    no_result(&log, revision);

    let (mut log, re) = pending_selection();
    log.ok(device(), home_body(other_home(), false));
    // Even if the count would fit, the other home cannot answer.
    log.ok(other_home(), Body::Unknown);
    log.ok(other_home(), Body::Unknown);
    let revision = log.ok(home(), model_chat("a", None));
    let (_, wrong, stray) = log.write(other_home(), ack(re));
    assert_eq!(wrong.n, revision.n + 1);
    assert!(stray.unwrap().answered.is_none());
    no_result(&log, revision);

    for (outcome, cut) in [
        (Outcome::Done, true),
        (Outcome::Stopped, false),
        (refusal(), false),
    ] {
        let (mut log, re) = pending_selection();
        let revision = log.ok(home(), model_chat("a", None));
        log.ok(home(), Body::Ack { re, outcome, cut });
        log.ok(home(), ack(re));
        no_result(&log, revision);
    }
}

#[test]
fn a_selection_result_requires_unchanged_context() {
    let (mut log, re) = pending_selection();
    let revision = log.ok(home(), model_chat("a", None));
    update(&mut log, TeeOnly(true));
    log.ok(home(), ack(re));
    no_result(&log, revision);

    let (mut log, re) = pending_selection();
    log.ok(home(), head(chat(1), None, None));
    let revision = log.ok(home(), model_chat("a", None));
    log.ok(home(), ack(re));
    no_result(&log, revision);

    for (writer, change) in [
        (home().into(), head(chat(1), None, None)),
        (device(), edit(None, TeeOnly(true))),
        (device(), Body::Delete { chat: chat(1) }),
        (device(), home_body(home(), true)),
    ] {
        let (mut log, re) = pending_selection();
        let revision = log.ok(home(), model_chat("a", None));
        log.ok(home(), ack(re));
        assert!(log.model.selection_result(&chat(1), &revision).is_some());
        log.ok(writer, change);
        no_result(&log, revision);
    }
}

#[test]
fn a_selection_result_needs_every_original_on_replay_and_after_purge() {
    let (mut log, _) = selection_request();
    let c = chat(1);
    let previous = log.model.seq();
    log.ok(home(), user(1, c, None, None));
    let history = log.model.seq();
    let context = log.model.selection_context(&c).unwrap();
    let re = select_at(&mut log, c, context);
    let request = log.model.seq();
    let revision = log.ok(home(), model_chat("a", None));
    let written = log.model.seq();
    log.ok(home(), ack(re));
    let confirmed = log.model.seq();
    assert!(
        replay(&log.records)
            .selection_result(&c, &revision)
            .is_some()
    );

    for seq in [previous, history, request, written, confirmed] {
        // Even a content-free request or Done can have a standalone husk.
        let mut records = log.records.clone();
        let entry = &mut records[seq as usize - 1];
        let signed = entry.as_ref().unwrap();
        let hash = [0xab; 32];
        let replacement = husk(signed, seq, hash)
            .unwrap_or_else(|| empty_husk(signed, seq, hash));
        *entry = Some(SignedRecord::sign(&account_key(), replacement));
        let erased = replay(&records);
        assert_eq!(erased.dropped().count, 0);
        assert!(erased.rejected().is_empty());
        assert_eq!(erased.selection_result(&c, &revision), None);

        // Readers holding originals can see the purge on either side
        // of the ack, after the chat has replaced its predecessor.
        let purge = Body::Purge {
            seqs: vec![(seq, 1)],
            blobs: vec![],
        };
        let signed = parse(&log, &json!(purge).to_string()).unwrap();
        for after in [written, confirmed] {
            if seq > after {
                continue;
            }
            let mut records = log.records.clone();
            records.insert(after as usize, Some(signed.clone()));
            let held = replay(&records);
            assert!(held.skips().is_empty() && held.rejected().is_empty());
            assert_eq!(held.selection_result(&c, &revision), None);
        }
    }
}

#[test]
fn a_later_list_can_hide_a_rewrite_of_another_chat() {
    let (a, b) = (chat(1), chat(2));
    for changed in [a, b] {
        let (mut log, re) = pending_selection();
        let revision = log.ok(home(), model_chat("a", None));
        log.ok(home(), ack(re));
        let next = log.request(about(a, tee_selection(revision)));
        let index = log.records.len();
        log.ok(home(), chat_body(changed, "Title", None));
        let seq = log.model.seq();
        log.ok(
            device(),
            Body::Purge {
                seqs: vec![(seq, 1)],
                blobs: vec![],
            },
        );

        let check = |model: &Model, intact: bool| {
            assert_eq!(model.selection_context(&a).is_some(), intact);
            assert_eq!(model.selection_candidate(&next).is_some(), intact);
            assert_eq!(model.selection_result(&a, &revision).is_some(), intact);
            assert!(model.writers().eq(log.model.writers()));
            assert!(model.rejected().is_empty() && model.dropped().count == 0);
        };
        check(&log.model, changed == b);
        check(&replay(&log.records), changed == b);

        let held = log.records[index].as_ref().unwrap();
        let hash = [0xab; 32];
        for (list, destination) in
            [(7, changed), (HUSK_VERSION, b), (HUSK_VERSION + 1, b)]
        {
            let mut record = husk(held, seq, hash).unwrap();
            let Body::Purged { v, was, .. } = &mut record.body else {
                panic!()
            };
            *v = list;
            **was = chat_body(destination, "", None);
            let signed = SignedRecord::sign(&account_key(), record);
            let allowed =
                replaces(account_key().public_key(), seq, &signed, held, hash);
            assert_eq!(allowed, list > HUSK_VERSION || changed == destination);
            if allowed {
                let mut records = log.records.clone();
                records[index] = Some(signed);
                let model = replay(&records);
                assert!(model.chat(&destination).unwrap().title.is_empty());
                check(&model, changed == b && list <= HUSK_VERSION);
            }
        }
    }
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
