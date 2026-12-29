//! Erasing: husks in place of records, purges, and what a log owes.

use lexe_sha256::sha256;
use serde::Serialize;
use serde_json::Value;

use super::*;
use crate::log::erase::{HUSK_VERSION, entry_hash, husk, replaces};

/// `value` as the log's JSON.
fn to_json(value: &impl Serialize) -> Value {
    serde_json::to_value(value).expect("Records serialize")
}

/// The fields that this release's list empties in `body`, a body as JSON:
/// its own, and those of its payload, request or outcome, under the key it
/// names.
/// Restated from the design apart from [`Body::blanked`], which the tests
/// check against it.
fn fields_emptied(body: &Value) -> Vec<(Option<&'static str>, &'static str)> {
    let kind = |key: &str| body[key]["kind"].as_str().unwrap_or_default();
    let body_kind = body["kind"].as_str().unwrap_or_default();
    let (own, nested, fields): (&[&str], _, &[&str]) = match body_kind {
        "node" => (
            &["harness"],
            Some("payload"),
            match kind("payload") {
                "user" => &["text", "attachments", "tz"],
                "assistant" => &["text", "reasoning", "usage"],
                "tool_call" => &["call", "name", "input", "reason", "preview"],
                "approval" => &["sig"],
                "tool_result" => &["call", "output"],
                "summary" => &["text"],
                "effect" => &["what", "detail"],
                _ => &[],
            },
        ),
        "chat" => (&["title"], None, &[]),
        "request" => (
            &[],
            Some("request"),
            match kind("request") {
                "new_chat" => &["text", "attachments", "tz", "opening"],
                "send" | "edit" => &["text", "attachments", "tz"],
                "rename" => &["title"],
                "set_bot" => &["name"],
                "approve" => &["sig"],
                _ => &[],
            },
        ),
        "ack" => (&[], Some("outcome"), &["message"]),
        "memory" => (&["text"], None, &[]),
        _ => (&[], None, &[]),
    };
    let own = own.iter().map(|field| (None, *field));
    own.chain(fields.iter().map(|field| (nested, *field)))
        .collect()
}

/// Whether `body`, as JSON, holds content: a field that this release's
/// list empties that isn't empty.
fn holds_content(body: &Value) -> bool {
    fields_emptied(body).into_iter().any(|(nested, field)| {
        let value = &nested.map_or(body, |key| &body[key])[field];
        !value.is_null() && *value != json!("") && *value != json!([])
    })
}

/// `body`, as JSON, without the fields that this release's list empties.
fn kept(body: &Value) -> Value {
    let mut kept = body.clone();
    for (nested, field) in fields_emptied(body) {
        let of = match nested {
            Some(key) => &mut kept[key],
            None => &mut kept,
        };
        if let Some(object) = of.as_object_mut() {
            object.remove(field);
        }
    }
    kept
}

/// The files that `body`, as JSON, refers to.
fn files(body: &Value) -> Vec<BlobHash> {
    let message = match body["kind"].as_str() {
        Some("request") => &body["request"],
        Some("node") => &body["payload"],
        _ => return Vec::new(),
    };
    let attached = message["attachments"].as_array().into_iter().flatten();
    let output = message["output"].as_array().into_iter().flatten();
    let output = output
        .filter(|part| part["kind"] == "blob")
        .map(|part| &part["blob"]);
    attached
        .chain(output)
        .map(|file| serde_json::from_value(file["hash"].clone()).unwrap())
        .collect()
}

/// The markers that [`Honest`] wrote into `body`, as JSON.
fn markers(body: &Value) -> Vec<String> {
    let text = body.to_string();
    let markers = text.match_indices("<m").filter_map(|(at, _)| {
        let marker = &text[at..=at + text[at..].find('>')?];
        (marker.len() > "<m>".len()).then(|| marker.to_owned())
    });
    markers.collect()
}

/// What `model` shows of the chats not deleted, their nodes' content
/// included, the work pending and the memories.
fn shown(model: &Model) -> String {
    let chats = model.chats().map(|chat| {
        let ids = chat.nodes.iter().chain(&chat.head);
        let nodes = ids.map(|id| model.node(id)).collect::<Vec<_>>();
        (chat, model.path(&chat.id), nodes)
    });
    let chats = chats.collect::<Vec<_>>();
    let pending = model.pending.values().collect::<Vec<_>>();
    let memories = model.memories().collect::<Vec<_>>();
    format!("{chats:?}\n{pending:?}\n{memories:?}")
}

/// `log`'s records, each that [`Model::owed`] names replaced by its husk,
/// whose content the tests check is gone; and the markers erased, but for
/// those a record left in place holds, as a replay's original.
fn husked(log: &Log, owed: &Owed) -> (Vec<Option<SignedRecord>>, Vec<String>) {
    let (mut records, mut erased) = (log.records.clone(), Vec::new());
    for &seq in owed.seqs() {
        let slot = &mut records[seq as usize - 1];
        let signed = slot.as_ref().expect("A counted record");
        let hash = sha256::digest(&signed.json).to_array();
        let husk = husk(signed, seq, hash).expect("What is owed has a husk");
        let Body::Purged { was, .. } = &husk.body else {
            panic!("Not a husk: {husk:?}");
        };
        let (record, was) = (to_json(&signed.record.body), to_json(was));
        assert!(!holds_content(&was), "{seq}: {was}");
        assert_eq!(kept(&record), kept(&was), "{seq}");
        erased.extend(markers(&record));
        let husk = SignedRecord::sign(&account_key(), husk);
        let account_pk = *account_key().public_key();
        assert!(replaces(&account_pk, seq, &husk, signed, hash), "{seq}");
        *slot = Some(husk);
    }
    let left = records.iter().flatten();
    let left = left
        .flat_map(|signed| markers(&to_json(&signed.record.body)))
        .collect::<BTreeSet<_>>();
    erased.retain(|marker| !left.contains(marker));
    (records, erased)
}

/// What `log` owes, by the rules restated apart from the model's notes:
/// from each record's verdict as a reader of the whole log finds it, and
/// the chat each is of by its fields.
fn owed_by_the_rules(log: &Log) -> Owed {
    // Each record the reader didn't drop, and as it accepted it, if it did.
    let mut reader = Model::new(*account_key().public_key(), 0);
    let mut counted = Vec::new();
    for (seq, record) in (1..).zip(&log.records) {
        let Some(signed) = record else {
            reader.apply_unreadable(seq).unwrap();
            continue;
        };
        match reader.apply(seq, signed.clone()) {
            Ok(accepted) => counted.push((seq, signed, Some(accepted.record))),
            Err(NotApplied::Dropped) => (),
            Err(NotApplied::Rejected { .. }) =>
                counted.push((seq, signed, None)),
            Err(NotApplied::OutOfOrder) => panic!("Out of order"),
        }
    }

    // The chats deleted, each routed request's chat, each home's last
    // clear, and what the purges named.
    let mut deleted = BTreeSet::new();
    let mut routed = BTreeMap::new();
    let mut cleared = BTreeMap::new();
    let mut purged = BTreeSet::new();
    for (seq, _, accepted) in &counted {
        let Some(record) = accepted else { continue };
        match &record.body {
            Body::Delete { chat } => drop(deleted.insert(*chat)),
            Body::Request { chat, request, .. } =>
                drop(routed.insert(record.as_ref(), chat.or(request.creates()))),
            Body::Memory(memory) if memory.text.is_empty() =>
                drop(cleared.insert(memory.home, *seq)),
            Body::Purge { seqs, .. } => purged.extend(
                seqs.iter().flat_map(|&(first, count)| first..first + count),
            ),
            _ => (),
        }
    }

    // The nodes that a chat not deleted reaches.
    let model = &log.model;
    let mut reached = BTreeSet::new();
    let mut next = model
        .chats()
        .flat_map(|chat| chat.nodes.iter().chain(&chat.head))
        .copied()
        .collect::<Vec<_>>();
    while let Some(id) = next.pop() {
        let Some(entry) = model.node(&id) else {
            continue;
        };
        if reached.insert(entry.seq) {
            next.extend(entry.node.parent);
        }
    }

    let is_deleted =
        |chat: Option<ChatId>| chat.is_some_and(|chat| deleted.contains(&chat));
    let mut seqs = BTreeSet::new();
    for (seq, signed, _) in &counted {
        let body = &signed.record.body;
        if purged.contains(seq) || !holds_content(&to_json(body)) {
            continue;
        }
        let owed = match body {
            Body::Chat { chat, .. } => is_deleted(Some(*chat)),
            Body::Node(node) =>
                is_deleted(Some(node.chat)) && !reached.contains(seq),
            Body::Request { chat, request, .. } =>
                is_deleted(chat.or(request.creates())),
            Body::Ack { re, .. } =>
                is_deleted(routed.get(re).copied().flatten()),
            Body::Memory(memory) =>
                cleared.get(&memory.home).is_some_and(|at| seq < at),
            _ => false,
        };
        if owed {
            seqs.insert(*seq);
        }
    }

    // Each file, by the records that refer to it, as the purges left them.
    let mut refs = BTreeMap::<BlobHash, BTreeSet<u64>>::new();
    for (seq, signed, accepted) in &counted {
        for file in files(&to_json(&signed.record.body)) {
            refs.entry(file).or_default().insert(*seq);
        }
        if let Some(Record {
            body: Body::Purge { seqs, blobs },
            ..
        }) = accepted
        {
            let named = |seq: &u64| {
                seqs.iter()
                    .any(|&(first, count)| (first..first + count).contains(seq))
            };
            for of in refs.values_mut() {
                of.retain(|seq| !named(seq));
            }
            refs.retain(|file, of| !blobs.contains(file) && !of.is_empty());
        }
    }
    let blobs = refs
        .into_iter()
        .filter(|(_, of)| of.is_subset(&seqs))
        .map(|(file, of)| (file, *of.last().expect("A record")))
        .collect();
    Owed { seqs, blobs }
}

/// A deleted chat's records owed, erased: a reader of the log with husks in
/// their place reads it as the reader who read the records and then the
/// purge, which emptied what it held of them. A husk of the home's record
/// counts for the home.
#[test]
fn a_husk_reads_as_its_record() {
    let mut log = Log::new();
    let c = chat(1);
    let asked = log.request(new_chat(c));
    log.ok(home(), chat_body(c, "Trip", None));
    log.ok(home(), user(1, c, None, Some(asked)));
    log.ok(home(), assistant(2, c, 1));
    log.ok(home(), ack(asked));
    log.ok(device(), Body::Delete { chat: c });
    let owed = log.model.owed();
    assert_eq!(owed.seqs(), &BTreeSet::from([2, 3, 4, 5]));

    let (mut records, _) = husked(&log, &owed);
    log.ok(device(), owed.purge());
    records.push(log.records.last().unwrap().clone());
    let read = read(&records);
    assert_eq!(format!("{read:?}"), format!("{:?}", log.model));
    assert_eq!(read.dropped().count, 0);
    assert!(read.owed().is_empty());
    assert_eq!(log.model.chats[&c].title, "");
    let payload = &log.model.node(&id(1)).unwrap().node.payload;
    assert!(matches!(payload, Payload::User { text, .. } if text.is_empty()));

    // The home's records counted as husks: its ack, after them, skipped
    // nothing.
    assert!(read.skips().is_empty());
    assert_eq!(read.next_n(&home().into()), 4);
}

/// A try's request is erased with its deleted chat, as any request: its
/// husk, of this release's list, keeps the routine the try names, and a
/// reader of the log erased reads it as the reader who read along.
#[test]
fn a_husk_of_a_try_reads_as_its_request() {
    let mut log = Log::new();
    let routine = routine_of(home());
    let id = routine.id;
    log.ok(home(), Body::Routine { routine, re: None });
    let c = chat(1);
    let (tried, asked, result) = log.write(home(), with_trial(new_chat(c), id));
    result.unwrap();
    log.ok(home(), chat_body(c, "Mail", None));
    log.ok(home(), user(1, c, None, Some(asked)));
    log.ok(home(), ack(asked));
    log.ok(device(), Body::Delete { chat: c });
    let owed = log.model.owed();
    assert!(owed.seqs().contains(&tried));

    let (mut records, _) = husked(&log, &owed);
    let husk = records[tried as usize - 1].as_ref().unwrap();
    let Body::Purged { v, was, .. } = &husk.record.body else {
        panic!("Not a husk");
    };
    assert_eq!(*v, HUSK_VERSION);
    assert!(matches!(**was, Body::Request { trial, .. } if trial == Some(id)));
    log.ok(device(), owed.purge());
    records.push(log.records.last().unwrap().clone());
    let read = read(&records);
    assert_eq!(format!("{read:?}"), format!("{:?}", log.model));
    assert_eq!(read.dropped().count, 0);
}

/// A `set_bot` is erased with its deleted chat, as any request: its husk,
/// of this release's list, empties its name and keeps its ghost, and a
/// reader of the log erased reads it as the reader who read along.
#[test]
fn a_set_bot_husk_keeps_its_ghost() {
    let mut log = Log::new();
    let c = chat(1);
    let ghost = Some(Ghost::new(GhostColor::Sky, GhostShape::Tall));
    let opened = log.request(new_chat(c));
    let set_bot = Request::SetBot {
        name: Some("Shopper".to_owned()),
        ghost: ghost.clone(),
        pin: None,
    };
    let (seq, asked, result) =
        log.write(device(), request_to(home(), Some(c), set_bot));
    result.unwrap();
    log.ok(home(), chat_body(c, "Shopper", None));
    log.ok(home(), bot_body(c, ghost.clone()));
    log.ok(home(), ack(asked));
    log.ok(home(), ack(opened));
    log.ok(device(), Body::Delete { chat: c });
    let owed = log.model.owed();
    assert!(owed.seqs().contains(&seq));

    let (mut records, _) = husked(&log, &owed);
    let husk = records[seq as usize - 1].as_ref().unwrap();
    let Body::Purged { v, was, .. } = &husk.record.body else {
        panic!("Not a husk");
    };
    assert_eq!(*v, HUSK_VERSION);
    let Body::Request { request, .. } = &**was else {
        panic!("Not a request");
    };
    assert_eq!(
        *request,
        Request::SetBot {
            name: None,
            ghost,
            pin: None,
        }
    );
    log.ok(device(), owed.purge());
    records.push(log.records.last().unwrap().clone());
    let read = read(&records);
    assert_eq!(format!("{read:?}"), format!("{:?}", log.model));
    assert_eq!(read.dropped().count, 0);
}

/// A `set_effort` holds no content, so its chat's delete leaves it, while
/// the husks of the chat's record and of its `new_chat`, of this release's
/// list, keep their efforts: a reader of the log erased reads it as the
/// reader who read along.
#[test]
fn husks_keep_efforts() {
    let mut log = Log::new();
    let c = chat(1);
    let effort = Some(Effort::from("high"));
    let new_chat = Request::NewChat {
        chat: c,
        text: "Hi".to_owned(),
        attachments: vec![],
        model: None,
        effort: effort.clone(),
        names_effort: false,
        tz: None,
        opening: None,
    };
    let (opened, opener, result) =
        log.write(device(), request_to(home(), None, new_chat));
    result.unwrap();
    let set_effort = Request::SetEffort {
        effort: effort.clone(),
    };
    let (set, asked, result) =
        log.write(device(), request_to(home(), Some(c), set_effort));
    result.unwrap();
    let with_effort = Body::Chat {
        chat: c,
        home: home(),
        title: "Trip".to_owned(),
        model: None,
        effort: effort.clone(),
        level: None,
        re: None,
    };
    let (titled, _, result) = log.write(home(), with_effort);
    result.unwrap();
    log.ok(home(), ack(asked));
    log.ok(home(), ack(opener));
    log.ok(device(), Body::Delete { chat: c });
    let owed = log.model.owed();
    assert!(!owed.seqs().contains(&set));

    let (mut records, _) = husked(&log, &owed);
    for seq in [opened, titled] {
        let husk = records[seq as usize - 1].as_ref().unwrap();
        let Body::Purged { v, was, .. } = &husk.record.body else {
            panic!("Not a husk");
        };
        assert_eq!(*v, HUSK_VERSION);
        let (Body::Chat { effort: kept, .. }
        | Body::Request {
            request: Request::NewChat { effort: kept, .. },
            ..
        }) = &**was
        else {
            panic!("Neither a chat nor a new chat");
        };
        assert_eq!(*kept, effort);
    }
    log.ok(device(), owed.purge());
    records.push(log.records.last().unwrap().clone());
    let read = read(&records);
    assert_eq!(format!("{read:?}"), format!("{:?}", log.model));
    assert_eq!(read.dropped().count, 0);
}

/// A husk that doesn't hold, by H1 to H4, is dropped as a record with a
/// bad signature is: it counts for nobody, and its entry hashes as its
/// bytes do. One that holds hashes as what it replaced.
#[test]
fn a_husk_that_doesnt_hold_is_dropped() {
    let mut log = Log::new();
    let c = chat(1);
    let asked = log.request(new_chat(c));
    log.ok(home(), chat_body(c, "Trip", None));
    let (seq, _, result) = log.write(home(), user(1, c, None, Some(asked)));
    result.unwrap();
    let signed = log.records[seq as usize - 1].clone().unwrap();
    let good = husk(&signed, seq, [0xab; 32]).unwrap();
    let Body::Purged { was, .. } = &good.body else {
        panic!("Not a husk");
    };
    let blank = (**was).clone();

    let account_pk = *account_key().public_key();
    let log_key = AgentSecret::new(Secret::new([7; 32])).derive_log_key();
    let mut rng = FastRng::from_u64(1);
    let mut seal = |key: &ed25519::KeyPair, record: &Record| {
        let sealed = log_key.seal_record(&mut rng, key, record).unwrap();
        let opened = log_key.open_record(&sealed).unwrap();
        (sealed, opened)
    };
    let (sealed, opened) = seal(&account_key(), &good);
    let hash = entry_hash(&account_pk, seq, &sealed, Some(&opened));
    assert_eq!(hash, [0xab; 32]);
    let hash = entry_hash(&account_pk, seq, &sealed, None);
    assert_eq!(hash, sha256::digest(&sealed).to_array());

    let cases = [
        (
            "H1: signed by the home's key",
            home_key(home()),
            None,
            blank.clone(),
        ),
        ("H2: at another number", account_key(), Some(seq), blank),
        (
            "H3: of a home",
            account_key(),
            None,
            home_body(other_home(), false),
        ),
        (
            "H4: with content",
            account_key(),
            None,
            signed.record.body.clone(),
        ),
    ];
    for (why, key, names, was) in cases {
        let at = log.records.len() as u64 + 1;
        let body = Body::Purged {
            v: 1,
            seq: names.unwrap_or(at),
            hash: [0xab; 32],
            was: Box::new(was),
        };
        let record = Record {
            body,
            ..good.clone()
        };
        let (sealed, opened) = seal(&key, &record);
        let before = view(&log.model);
        log.records.push(Some(opened.clone()));
        let result = log.model.apply(at, opened.clone());
        assert_eq!(result, Err(NotApplied::Dropped), "{why}");
        assert_eq!(view(&log.model), before, "{why}");
        let last = log.model.dropped().last.back();
        assert_eq!(last, Some(&(at, DropCause::Signature)), "{why}");
        let hash = entry_hash(&account_pk, at, &sealed, Some(&opened));
        assert_eq!(hash, sha256::digest(&sealed).to_array(), "{why}");
    }
}

/// A reader checks a husk of a later list against its own: it reads one
/// that its list finds empty, and drops one that holds what its list
/// empties.
#[test]
fn a_husk_of_a_later_list_is_checked_against_this_releases() {
    let mut log = Log::new();
    let c = chat(1);
    log.request(new_chat(c));
    let (seq, _, result) = log.write(home(), chat_body(c, "Trip", None));
    result.unwrap();
    let signed = log.records[seq as usize - 1].as_ref().unwrap();
    let mut husk = husk(signed, seq, [0xab; 32]).unwrap();
    let Body::Purged { v, .. } = &mut husk.body else {
        panic!("Not a husk");
    };
    *v = HUSK_VERSION + 1;

    let mut records = log.records.clone();
    records[seq as usize - 1] =
        Some(SignedRecord::sign(&account_key(), husk.clone()));
    let read_later = read(&records);
    assert_eq!(read_later.dropped().count, 0);
    assert_eq!(read_later.chat(&c).unwrap().title, "");

    let Body::Purged { was, .. } = &mut husk.body else {
        panic!("Not a husk");
    };
    **was = chat_body(c, "Trip", None);
    records[seq as usize - 1] = Some(SignedRecord::sign(&account_key(), husk));
    let read_full = read(&records);
    let last = read_full.dropped().last.back();
    assert_eq!(last, Some(&(seq, DropCause::Signature)));
    assert_eq!(read_full.chat(&c), None);
}

/// A husk of a list this release knows holds only what it knows, as a
/// record it erases does: one that holds a field, a kind or a version it
/// doesn't know is dropped, and counts for nobody. One of a later list may,
/// as a later release's: it counts for its writer.
#[test]
fn a_husk_of_a_known_list_is_wholly_known() {
    let mut log = Log::new();
    let c = chat(1);
    let asked = log.request(new_chat(c));
    log.ok(home(), chat_body(c, "Trip", None));

    // A husk of a record of the home's, at the next number, as JSON.
    let husk_of = |log: &Log, body: Body| {
        let n = log.model.next_n(&home().into());
        let signed = SignedRecord::sign(
            &home_key(home()),
            record(home().into(), n, body),
        );
        let at = log.records.len() as u64 + 1;
        to_json(&husk(&signed, at, [0xab; 32]).expect("Holds content"))
    };
    let tool_result = Payload::ToolResult {
        call: "call_1".to_owned(),
        output: vec![Part::Text {
            text: "Done".to_owned(),
        }],
        is_error: false,
    };
    let failed = Outcome::Failed {
        message: "No credit".to_owned(),
    };
    let said = Body::Node(node(id(9), c, None, assistant_payload()));
    let called = Body::Node(node(id(9), c, None, tool_call_payload(None)));
    let set_bot = Request::SetBot {
        name: Some("Shopper".to_owned()),
        ghost: Some(Ghost::new(GhostColor::Sky, GhostShape::Tall)),
        pin: None,
    };
    let unknown = |kind: &str| json!({ "kind": kind });
    let cases = [
        (
            "a field of the husk's",
            said.clone(),
            "/body",
            "unknown_field",
            json!(1),
        ),
        (
            "a device's signature",
            said.clone(),
            "",
            "device",
            json!({ "pk": "01".repeat(32), "sig": "02".repeat(64) }),
        ),
        (
            "a field of a node's",
            said.clone(),
            "/body/was",
            "unknown_field",
            json!(1),
        ),
        (
            "a field of a memory's, which it keeps",
            memory_body(home(), "Trains"),
            "/body/was",
            "unknown_field",
            json!(1),
        ),
        (
            "a payload",
            said.clone(),
            "/body/was",
            "payload",
            unknown("unknown_payload"),
        ),
        (
            "a request",
            send(c),
            "/body/was",
            "request",
            unknown("unknown_request"),
        ),
        (
            "an outcome",
            Body::Ack {
                re: asked,
                outcome: failed,
                cut: false,
            },
            "/body/was",
            "outcome",
            unknown("unknown_outcome"),
        ),
        (
            "a part",
            Body::Node(node(id(9), c, None, tool_result)),
            "/body/was/payload",
            "output",
            json!([unknown("unknown_part")]),
        ),
        ("a record's version", said.clone(), "", "v", json!(2)),
        (
            "a call's preview, which list 1 doesn't name",
            called,
            "/body/was/payload",
            "preview",
            json!("Pays"),
        ),
        (
            "a new chat's opening, which list 4 doesn't name",
            new_chat(c),
            "/body/was/request",
            "opening",
            json!("Hi, I'm your agent."),
        ),
        (
            "a ghost's color",
            request_to(home(), Some(c), set_bot),
            "/body/was/request/ghost",
            "color",
            json!("unknown_teal"),
        ),
    ];
    let sign = |json: &Value| {
        let json = serde_json::to_vec(json).unwrap();
        let sig = SignedRecord::sign_json(&account_key(), &json);
        SignedRecord::parse(sig, json).unwrap()
    };
    for (why, body, at_path, field, value) in cases {
        for v in 1..=HUSK_VERSION {
            let mut json = husk_of(&log, body.clone());
            json["body"]["v"] = json!(v);
            json.pointer_mut(at_path).unwrap()[field] = value.clone();
            let at = log.records.len() as u64 + 1;
            let signed = sign(&json);
            let before = view(&log.model);
            log.records.push(Some(signed.clone()));
            let result = log.model.apply(at, signed);
            assert_eq!(result, Err(NotApplied::Dropped), "{why}, {v}");
            assert_eq!(view(&log.model), before, "{why}, {v}");
            let last = log.model.dropped().last.back();
            assert_eq!(last, Some(&(at, DropCause::Signature)), "{why}, {v}");
        }
    }

    // Of list 1 or 2, as an older device wrote it, holding all it knows.
    for v in [1, 2] {
        let mut json = husk_of(&log, said.clone());
        json["body"]["v"] = json!(v);
        let n = log.model.next_n(&home().into());
        let at = log.records.len() as u64 + 1;
        let signed = sign(&json);
        log.records.push(Some(signed.clone()));
        let result = log.model.apply(at, signed);
        assert_ne!(result, Err(NotApplied::Dropped), "{v}");
        assert_eq!(log.model.next_n(&home().into()), n + 1, "{v}");
    }

    // Of a later list, with a payload this release doesn't know.
    let mut json = husk_of(&log, said);
    json["body"]["v"] = json!(HUSK_VERSION + 1);
    json["body"]["was"]["payload"] = unknown("unknown_payload");
    let n = log.model.next_n(&home().into());
    let at = log.records.len() as u64 + 1;
    let result = log.model.apply(at, sign(&json));
    assert_ne!(result, Err(NotApplied::Dropped));
    assert_eq!(log.model.next_n(&home().into()), n + 1);
}

/// A record its count rejects, as a replay, is erased with its chat, and
/// its files with it: its husk is rejected the same, so a reader of the log
/// erased reads it as the reader who read along.
#[test]
fn a_replay_is_erased_with_its_chat() {
    let file = BlobRef {
        hash: BlobHash::from_array([1; 32]),
        name: None,
        media_type: "image/png".to_owned(),
        size: 1,
        rest: Map::new(),
    };
    let new_chat = Request::NewChat {
        chat: chat(1),
        text: "Hi".to_owned(),
        attachments: vec![file.clone()],
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
    };
    let mut log = Log::new();
    let (asked, re, _) =
        log.write(device(), request_to(home(), None, new_chat));
    let (titled, ..) = log.write(home(), chat_body(chat(1), "Trip", None));

    // The server gives the request again, later.
    let again = log.records[asked as usize - 1].clone();
    log.records.push(again.clone());
    let replayed = log.records.len() as u64;
    let result = log.model.apply(replayed, again.unwrap());
    assert_eq!(rejection(result, re), Rejection::Replayed);

    log.ok(device(), Body::Delete { chat: chat(1) });
    let owed = log.model.owed();
    assert_eq!(owed.seqs(), &BTreeSet::from([asked, titled, replayed]));
    assert_eq!(owed.blobs().collect::<Vec<_>>(), [&file.hash]);

    let (mut records, _) = husked(&log, &owed);
    log.ok(device(), owed.purge());
    records.push(log.records.last().unwrap().clone());
    let read = read(&records);
    assert_eq!(format!("{read:?}"), format!("{:?}", log.model));
    let last = read.rejected().last();
    assert_eq!(last, Some(&(replayed, Rejection::Replayed)));
    assert!(read.owed().is_empty());
}

/// A fork keeps the nodes it shows once the chat it came from is deleted,
/// while the rest of that chat is owed; deleting the fork too gives them
/// up.
#[test]
fn a_fork_keeps_what_it_shows() {
    let mut log = Log::new();
    let (a, b) = (chat(1), chat(2));
    let asked = log.request(new_chat(a));
    log.ok(home(), chat_body(a, "Trip", None));
    log.ok(home(), user(1, a, None, Some(asked)));
    log.ok(home(), assistant(2, a, 1));
    log.ok(home(), ack(asked));

    // The fork, from the answer, and a turn of it.
    let fork = Request::Fork {
        chat: b,
        from_chat: a,
        head: Some(id(2)),
    };
    let forked = log.request(request_to(home(), None, fork));
    log.ok(home(), chat_body(b, "Trip again", Some(forked)));
    log.ok(home(), head(b, Some(2), None));
    let sent = log.request(send(b));
    log.ok(home(), user(3, b, Some(2), Some(sent)));
    log.ok(home(), ack(sent));

    // A turn of the first chat after the fork.
    let sent = log.request(send(a));
    log.ok(home(), user(4, a, Some(2), Some(sent)));
    log.ok(home(), ack(sent));

    let seq_of = |log: &Log, n| log.model.node(&id(n)).unwrap().seq;
    let owes = |log: &Log, n| log.model.owed().seqs().contains(&seq_of(log, n));
    log.ok(device(), Body::Delete { chat: a });
    assert_eq!(
        [1, 2, 3, 4].map(|n| owes(&log, n)),
        [false, false, false, true]
    );
    log.ok(device(), Body::Delete { chat: b });
    assert_eq!([1, 2, 3, 4].map(|n| owes(&log, n)), [true; 4]);
}

/// What a log owes: a deleted chat's records that hold content, rejected
/// ones and an answer placed before its request included; a home's
/// memories from before it was cleared, whoever wrote them; and the files
/// that only those refer to. With records set aside, it owes neither them
/// nor the files they refer to.
#[test]
fn what_a_log_owes() {
    let file = |byte| BlobRef {
        hash: BlobHash::from_array([byte; 32]),
        name: None,
        media_type: "image/png".to_owned(),
        size: 1,
        rest: Map::new(),
    };
    let new_chat_with = |chat, attachments| {
        let new_chat = Request::NewChat {
            chat,
            text: "Hi".to_owned(),
            attachments,
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
        };
        request_to(home(), None, new_chat)
    };
    let mut log = Log::new();
    log.ok(device(), home_body(other_home(), false));
    let (m1, _, _) = log.write(device(), memory_body(home(), "Trains"));
    let m2 = log.write(other_home(), memory_body(home(), "Boats"));
    assert_eq!(rejection(m2.2, m2.1), Rejection::NotItsHome);
    log.ok(device(), memory_body(home(), ""));
    log.ok(home(), memory_body(home(), "Ships"));

    // Chat `a` shares a file with chat `b`.
    let (a, b) = (chat(1), chat(2));
    let new_chat_a = new_chat_with(a, vec![file(1), file(2)]);
    let (asked, asked_ref, _) = log.write(device(), new_chat_a);
    let (titled, ..) = log.write(home(), chat_body(a, "Trip", None));
    let (first, ..) = log.write(home(), user(1, a, None, Some(asked_ref)));
    log.ok(device(), new_chat_with(b, vec![file(2)]));
    log.ok(home(), chat_body(b, "Plans", None));

    // An answer the server placed before its request.
    let re = RecordRef {
        writer: device(),
        n: log.model.next_n(&device()),
    };
    let outcome = Outcome::Failed {
        message: "No credit".to_owned(),
    };
    let (early, ..) = log.write(
        home(),
        Body::Ack {
            re,
            outcome,
            cut: false,
        },
    );
    let (sent, ..) = log.write(device(), send(a));

    log.ok(device(), Body::Delete { chat: a });
    let (late, name, result) = log.write(home(), assistant(5, a, 1));
    assert_eq!(rejection(result, name), Rejection::ChatDeleted);

    let owed = log.model.owed();
    let seqs = [m1, m2.0, asked, titled, first, early, sent, late];
    assert_eq!(owed.seqs(), &BTreeSet::from(seqs));
    let blobs = owed.blobs().copied().collect::<Vec<_>>();
    assert_eq!(blobs, [file(1).hash]);

    let owed = log.model.owed_except(&BTreeSet::from([asked, sent]));
    let seqs = [m1, m2.0, titled, first, early, late];
    assert_eq!(owed.seqs(), &BTreeSet::from(seqs));
    assert_eq!(owed.blobs().count(), 0);
}

/// A purge is a device's, and names numbers below its own, ascending and
/// apart, at most as many numbers and files as one purge takes.
#[test]
fn a_purge_names_what_came_before() {
    let purge = |seqs: Vec<(u64, u64)>| Body::Purge {
        seqs,
        blobs: vec![],
    };
    let mut log = Log::new();
    log.ok(device(), Body::Delete { chat: chat(1) });
    let rejection = log.rejects(home(), purge(vec![(1, 1)]));
    assert_eq!(rejection, Rejection::NotDevice);
    let bad = [
        vec![(0, 1)],
        vec![(1, 0)],
        vec![(1, 2), (2, 1)],
        vec![(2, 1), (1, 1)],
        vec![(u64::MAX, 2)],
    ];
    for seqs in bad {
        let rejection = log.rejects(device(), purge(seqs.clone()));
        assert_eq!(rejection, Rejection::BadPurge, "{seqs:?}");
    }
    let own = log.records.len() as u64 + 1;
    let rejection = log.rejects(device(), purge(vec![(own - 1, 2)]));
    assert_eq!(rejection, Rejection::BadPurge);
    log.ok(device(), purge(vec![(1, 2), (4, 1)]));

    let most = PurgeRequest::MAX_HUSKS as u64;
    let files = vec![BlobHash::from_array([1; 32]); PurgeRequest::MAX_BLOBS];
    Model::check_purge(most + 1, &[(1, most)], &files).unwrap();
    let too_many = Model::check_purge(most + 2, &[(1, most + 1)], &[]);
    assert_eq!(too_many, Err(Rejection::BadPurge));
    let files =
        vec![BlobHash::from_array([1; 32]); PurgeRequest::MAX_BLOBS + 1];
    let too_many = Model::check_purge(2, &[], &files);
    assert_eq!(too_many, Err(Rejection::BadPurge));
}

proptest! {
    /// Erasing what a log owes changes nothing but content: a reader of the
    /// log with husks in place of the records owed, and the purge that
    /// names them, reads it as the reader who read the records and then the
    /// purge did, and neither owes anything more. What is owed is what the
    /// rules, restated apart, say, and erased is all of its content.
    #[test]
    fn an_erased_log_reads_as_a_purged_one(
        actions in prop::collection::vec(arb_action(), 0..100),
    ) {
        let mut log = play(actions);
        let owed = log.model.owed();
        prop_assert_eq!(&owed, &owed_by_the_rules(&log));
        prop_assert_eq!(&owed.batch(), &owed);

        let (mut records, erased) = husked(&log, &owed);
        let shown_before = shown(&log.model);
        log.ok(device(), owed.purge());
        records.push(log.records.last().unwrap().clone());
        prop_assert_eq!(shown(&log.model), shown_before);

        let read = read(&records);
        prop_assert_eq!(format!("{read:?}"), format!("{:?}", log.model));
        prop_assert!(log.model.owed().is_empty());
        prop_assert!(read.owed().is_empty());
        let held = format!("{:?}", log.model);
        for marker in erased {
            prop_assert!(!held.contains(&marker), "{} is held", marker);
        }
    }
}
