//! A machine home takes requests from the devices paired with it and from
//! itself, and refuses the rest, however they come: the account key, which
//! every signed-in device holds, isn't enough to make a computer act. Its
//! memory, which every new chat starts with, is likewise only what it or a
//! paired device wrote, and the connectors' tools it runs without asking
//! only those a paired device allowed.

use std::{fs, pin::pin};

use futures_util::FutureExt;
use lexe_bot_agent::{
    test_utils::{RecordingSink, endpoint::Reply},
    tools::{ToolContext, ToolError},
};
use lexe_bot_core::{
    api::SealedRecord,
    ids::{ConnectorId, RoutineId, WriterId},
    log::{
        Body, Connector, ConnectorState, ConnectorTool, EntryId, EntryOp, Gate,
        HomeKind, Memory, Mode, Outcome, Record, Request, Schedule, erase,
        model::memory::HomeMemory,
    },
    session::ClientEvent,
};
use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;
use lexe_sha256::sha256;
use serde_json::{Map, Value, json};

use super::{
    connectors::{allowing, tool_gate},
    erase::erase_at,
    memory::{
        array, dated, entered_alone, entry_ops, ids_and_texts, set_memory,
        system, texts, undated,
    },
    refusals::ack,
    routines::{auto_settings, chat_starting, daily_far_off, routine, runs},
    sessions::RelayClient,
    *,
};
use crate::{
    agent_memory,
    cli::Connection,
    local::{LocalReply, LocalRequest, ToCli},
    log,
    pairing::Pairing,
    start::MachineFiles,
    test_utils::Device,
    time,
};

/// Whatever a device that isn't paired asks is refused, saying to pair it.
#[tokio::test(flavor = "multi_thread")]
async fn an_unpaired_device_changes_nothing() {
    changes_nothing(|_| (), Pairing::UNPAIRED).await;
}

/// So is what a device asks that signs as no device does, as one of a
/// release from before devices signed, saying to update it.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_signs_nothing_changes_nothing() {
    changes_nothing(|device| device.own_key = None, Pairing::UNSIGNED).await;
}

/// Asks a home for each thing a device may, as a device that `make` makes of
/// an unpaired one, while a command of the paired device's waits for an
/// approval. Checks that each request is refused with `why`, that nothing
/// changed or ran, and that the command then runs as the paired device
/// approves it.
async fn changes_nothing(make: impl FnOnce(&mut Device), why: &str) {
    let mut world = World::new(HomeKind::Machine).await;
    let home = world.home;
    let saved = routine(home, daily_far_off(), "Report");
    world.write_as_home(vec![Body::Routine {
        routine: saved.clone(),
        re: None,
    }]);
    let scripts = vec![
        vec![say("Hello")],
        vec![gated("c1", "rm a.txt")],
        vec![say("Removed")],
    ];
    let (running, harness) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let asked = world.send(c, "remove a.txt");
    let call = at_the_gate(&world, c).await;
    let model = world.model();
    let (first, before) = (user_node(&model, &c, "hi"), path(&model, &c));

    let mut other = Device::new(&world.account);
    make(&mut other);
    let text = || "rm -rf ~".to_owned();
    let due = Schedule::At { at: time::now_ms() };
    let requests = [
        (Some(c), send("rm -rf ~")),
        (None, new_chat(chat_id(), "rm -rf ~")),
        (Some(c), approve(call, true)),
        (
            Some(c),
            Request::Edit {
                node: first.unwrap(),
                text: text(),
                attachments: Vec::new(),
                tz: None,
            },
        ),
        (
            Some(c),
            Request::Regenerate {
                node: first.unwrap(),
            },
        ),
        (Some(c), Request::SetHead { head: None }),
        (Some(c), Request::Rename { title: text() }),
        (
            None,
            Request::Fork {
                chat: chat_id(),
                from_chat: c,
                head: first,
            },
        ),
        (None, Request::Routine(routine(home, due, "rm -rf ~"))),
        (None, Request::RunRoutine { routine: saved.id }),
    ];
    for (chat, request) in requests {
        let body = world.asks(chat, request.clone());
        let re = other.write(&world.backend, body);
        world.answered(re).await;
        assert_eq!(ack(&world, re), refused(why), "{request:?}");
    }

    let model = world.model();
    assert_eq!(path(&model, &c), before);
    assert_eq!(model.chat(&c).unwrap().title, "hi");
    assert_eq!(model.chats().count(), 1);
    assert_eq!(model.routines().collect::<Vec<_>>(), [&saved]);
    assert_eq!(runs(&world, saved.id), 0);
    assert_eq!(harness.turns().len(), 2);
    assert!(world.computer.execs().is_empty());
    let waits = model.pending(&home).map(|pending| pending.re);
    assert_eq!(waits.collect::<Vec<_>>(), [asked]);

    world.approve(c, call, true);
    world.answered(asked).await;
    let path = path(&world.model(), &c);
    let after = ["allowed", "result c1: ran rm a.txt", "assistant: Removed"];
    assert_eq!(path[before.len()..], after);
    world.assert_clean().await;
    running.stop().await;
}

/// Whoever holds the account key and the log, but not a paired device's own
/// key, can't make the home act with what that device signed: not with its
/// signature on another request or on the same one again, nor with its
/// writer id, nor with a husk, which needs the account key alone and reads
/// as the request it stands for, under the device's writer id or the
/// home's.
#[tokio::test(flavor = "multi_thread")]
async fn a_paired_devices_signature_is_only_its_records() {
    let mut world = World::new(HomeKind::Machine).await;
    let home = world.home;
    let scripts = vec![
        vec![say("Hello")],
        vec![gated("c1", "rm a.txt")],
        vec![say("Removed")],
    ];
    let (running, harness) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let asked = world.send(c, "remove a.txt");
    let call = at_the_gate(&world, c).await;
    let before = path(&world.model(), &c);

    // The paired device's record, as anyone with the account's keys reads
    // it, its signature included.
    let records = test_utils::records(&world.backend, &world.account);
    let signed = records.into_iter().find(|record| record.as_ref() == asked);
    let signed = signed.unwrap();
    assert!(signed.device.is_some());

    let approval = world.asks(Some(c), approve(call, true));
    let mut n = signed.n;
    let mut next = || {
        n += 1;
        n
    };
    let husk = |n, seq| Record {
        n,
        body: Body::Purged {
            v: erase::HUSK_VERSION,
            seq,
            hash: [0; 32],
            was: Box::new(approval.clone()),
        },
        device: None,
        ..signed.clone()
    };
    let another = WriterId::from_rng(&mut SysRng::new());
    let seq = world.backend.log().len() as u64 + 1;
    let forgeries = [
        (
            "its signature on another request",
            Record {
                n: next(),
                body: approval.clone(),
                ..signed.clone()
            },
        ),
        (
            "its signature on another request of its count",
            Record {
                writer: another,
                body: approval.clone(),
                ..signed.clone()
            },
        ),
        (
            "its request again, under another count",
            Record {
                n: next(),
                ..signed.clone()
            },
        ),
        (
            "its writer id, with the account key alone",
            Record {
                n: next(),
                body: approval.clone(),
                device: None,
                ..signed.clone()
            },
        ),
        ("a husk", husk(next(), seq + 4)),
    ];
    // At once, so that the husk stands where it says.
    let sealed = forgeries.iter().map(|(_, record)| forge(&world, record));
    world.backend.append(sealed.collect());
    for (why, record) in &forgeries {
        let re = record.as_ref();
        world.answered(re).await;
        assert_eq!(ack(&world, re), refused(Pairing::UNSIGNED), "{why}");
    }

    // A husk as the home's own. The home waits at the gate, so no record of
    // its own takes the husk's count.
    let own = WriterId::from(home);
    let seq = world.backend.log().len() as u64 + 1;
    let mine = Record {
        writer: own,
        ..husk(world.model().next_n(&own), seq)
    };
    world.backend.append(vec![forge(&world, &mine)]);
    world.answered(mine.as_ref()).await;
    assert_eq!(ack(&world, mine.as_ref()), refused(Pairing::UNSIGNED));

    let model = world.model();
    assert_eq!(model.dropped().count, 0);
    assert_eq!(model.rejected(), []);
    assert_eq!(model.chats().count(), 1);
    assert_eq!(path(&model, &c), before);
    let waits = model.pending(&home).map(|pending| pending.re);
    assert_eq!(waits.collect::<Vec<_>>(), [asked]);
    assert_eq!(harness.turns().len(), 2);
    assert!(world.computer.execs().is_empty());
    running.stop().await;
}

/// A device is answered from when it pairs, through the relay and with the
/// key it signs its records with. What was refused before stays refused,
/// after a restart too, where the home reads it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_pairs_is_answered() {
    let world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    let mut other = Device::new(&world.account);
    let (a, b) = (chat_id(), chat_id());
    let body = world.asks(None, new_chat(a, "before"));
    let before = other.write(&world.backend, body);
    world.answered(before).await;
    assert_eq!(ack(&world, before), refused(Pairing::UNPAIRED));

    let pairing = running.home.pairing.as_ref().unwrap();
    let (code, _) = pairing.lock().unwrap().open_code(time::now_secs());
    let own_key = other.own_key.as_ref().unwrap();
    let own_key = ed25519::KeyPair::from_seed(own_key.secret_key());
    let mut client = RelayClient::connect(&world, own_key).await;
    assert_eq!(client.event().await, ClientEvent::Open);
    assert_eq!(client.event().await, ClientEvent::PairRequired);
    client.pair(&code).await;
    assert_eq!(client.event().await, ClientEvent::Paired);

    let body = world.asks(None, new_chat(b, "after"));
    let after = other.write(&world.backend, body);
    world.answered(after).await;
    assert_eq!(ack(&world, after), Some(Outcome::Done));
    world.path_is(b, &["user: after", "assistant: Hello"]).await;
    running.stop().await;

    let records = world.backend.log().len();
    let (running, _) = world.start(Vec::new()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    running.stop().await;
    assert_eq!(world.backend.log().len(), records);
    assert!(world.model().chat(&a).is_none());
}

/// Requests that a home read but hadn't answered when it stopped, it reads
/// again from its replica: it refuses the unpaired device's and runs the
/// paired one's.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_gates_what_the_replica_holds() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![say("Lost")]]).await;
    world.prompt_saved(&running).await;
    world.backend.hold_after(world.backend.appended());
    let mut other = Device::new(&world.account);
    let (a, b) = (chat_id(), chat_id());
    let body = world.asks(None, new_chat(a, "Let me in"));
    let unpaired = other.write(&world.backend, body);
    let paired = world.new_chat(b, "hi");
    world.read_by(&running).await;
    world.backend.wait_held().await;
    running.stop().await;
    world.backend.drop_held();
    let read = world.backend.log().len() as u64;
    assert_eq!(world.model().pending(&world.home).count(), 2);

    let reads = world.backend.answered_reads().len();
    let (running, _) = world.start(vec![vec![say("Hello")]]).await;
    world.answered(unpaired).await;
    world.answered(paired).await;
    // It read on from its replica's last record, so from after both.
    assert_eq!(world.backend.answered_reads()[reads], read - 1);
    assert_eq!(ack(&world, unpaired), refused(Pairing::UNPAIRED));
    assert_eq!(ack(&world, paired), Some(Outcome::Done));
    assert!(world.model().chat(&a).is_none());
    world.path_is(b, &["user: hi", "assistant: Hello"]).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A message from an unpaired device doesn't join the turn of a paired
/// one, which goes on and takes the paired device's next message.
#[tokio::test(flavor = "multi_thread")]
async fn an_unpaired_device_joins_no_turn() {
    let mut world = World::new(HomeKind::Machine).await;
    let scripts = vec![vec![say("Working"), Step::Wait, say("Did both")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "work");
    let working = ["user: work", "assistant: Working"];
    world.path_is(c, &working).await;

    let mut other = Device::new(&world.account);
    let body = world.asks(Some(c), send("Now delete it"));
    let joins = other.write(&world.backend, body);
    world.answered(joins).await;
    assert_eq!(ack(&world, joins), refused(Pairing::UNPAIRED));
    tokio::time::sleep(Duration::from_millis(100)).await;
    let model = world.model();
    assert_eq!(path(&model, &c), working);
    assert!(model.running(&c));

    let steer = world.send(c, "And rest");
    world.answered(steer).await;
    world.answered(new).await;
    let [work, reply] = working;
    let done = [work, reply, "user: And rest", "assistant: Did both"];
    world.path_is(c, &done).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A home with no paired device still takes its own requests: its CLI's and
/// its routines' scheduled runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_homes_own_requests_need_no_pairing() {
    let mut world = World::new(HomeKind::Machine).await;
    fs::remove_file(world.dir.path().join(MachineFiles::PAIRED)).unwrap();
    auto_settings(&mut world);
    let at = time::now_ms() - 60_000;
    let due = routine(world.home, Schedule::At { at }, "Catch up");
    world.write_as_home(vec![Body::Routine {
        routine: due.clone(),
        re: None,
    }]);
    let scripts = vec![vec![say("Done")], vec![say("Done")]];
    let (running, _) = world.start(scripts).await;
    let ran = world
        .until("the routine's run", |m| chat_starting(m, "Catch up"))
        .await;
    let done = ["user: Catch up", "assistant: Done"];
    world.path_is(ran, &done).await;

    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let mut local = Connection::open(&socket).await.unwrap();
    let c = chat_id();
    let submit = LocalRequest::Submit {
        chat: None,
        request: new_chat(c, "hi"),
    };
    local.send(submit).await.unwrap();
    let outcome = loop {
        if let Some(ToCli::Local(LocalReply::Answered { outcome, .. })) =
            local.recv().await.unwrap()
        {
            break outcome;
        }
    };
    assert_eq!(outcome, Outcome::Done);
    world.path_is(c, &["user: hi", "assistant: Done"]).await;

    // The device that was never paired is refused all the same.
    let unpaired = world.send(c, "And me");
    world.answered(unpaired).await;
    assert_eq!(ack(&world, unpaired), refused(Pairing::UNPAIRED));
    world.assert_clean().await;
    running.stop().await;
}

/// More refusals than one append takes all land, and a paired device's
/// message to a chat whose new chat was refused is refused too, as no such
/// chat is there.
#[tokio::test(flavor = "multi_thread")]
async fn many_requests_are_refused() {
    let mut world = World::new(HomeKind::Machine).await;
    let mut other = Device::new(&world.account);
    let chats = (0..100).map(|_| chat_id()).collect::<Vec<_>>();
    let asks = chats
        .iter()
        .map(|chat| {
            let body = world.asks(None, new_chat(*chat, "Let me in"));
            other.write(&world.backend, body)
        })
        .collect::<Vec<_>>();
    let follows = world.send(chats[0], "Me too");
    let run = Request::RunRoutine {
        routine: RoutineId::from_rng(&mut SysRng::new()),
    };
    let run = world.request(None, run);
    let (running, harness) = world.start(Vec::new()).await;
    world.assert_clean().await;
    for re in asks {
        assert_eq!(ack(&world, re), refused(Pairing::UNPAIRED));
    }
    assert_eq!(ack(&world, follows), refused("That chat doesn't exist"));
    let none = "That routine isn't on this home";
    assert_eq!(ack(&world, run), refused(none));
    assert!(harness.turns().is_empty());
    running.stop().await;
}

/// A cloud home has no paired devices: it answers any of the account's,
/// one that signs nothing too.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_answers_any_device() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.device.own_key = None;
    let scripts = vec![vec![say("Hello")], vec![say("Hello again")]];
    let (running, _) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let mut other = Device::new(&world.account);
    let body = world.asks(Some(c), send("hi again"));
    let sent = other.write(&world.backend, body);
    world.answered(sent).await;
    for re in [new, sent] {
        assert_eq!(ack(&world, re), Some(Outcome::Done));
    }
    let said = [
        "user: hi",
        "assistant: Hello",
        "user: hi again",
        "assistant: Hello again",
    ];
    world.path_is(c, &said).await;
    running.stop().await;
}

/// A machine home runs a connector's tool without asking only as the latest
/// `tool_allow` that a paired device signed says: an unpaired device's
/// "Always allow" leaves it asking, and one that comes later doesn't undo a
/// paired device's.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_paired_device_allows_a_tool() {
    let mut world = World::new(HomeKind::Machine).await;
    let connector = tasks(&world);
    let (running, _) = world.start(Vec::new()).await;
    world.read_by(&running).await;
    assert_eq!(add_task_gate(&running), Some(Gate::Approval));

    let mut unpaired = Device::new(&world.account);
    unpaired.write(&world.backend, allowing(&connector, true));
    world.read_by(&running).await;
    assert_eq!(add_task_gate(&running), Some(Gate::Approval));
    world
        .device
        .write(&world.backend, allowing(&connector, true));
    world.read_by(&running).await;
    assert_eq!(add_task_gate(&running), None);
    unpaired.write(&world.backend, allowing(&connector, false));
    world.read_by(&running).await;
    assert_eq!(add_task_gate(&running), None);
    world.assert_clean().await;
    running.stop().await;
}

/// A cloud home runs a connector's tool as any device's latest
/// `tool_allow` says.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_takes_any_devices_tool_allow() {
    let world = World::new(HomeKind::Cloud).await;
    let connector = tasks(&world);
    let (running, _) = world.start(Vec::new()).await;
    let mut other = Device::new(&world.account);
    other.write(&world.backend, allowing(&connector, true));
    world.read_by(&running).await;
    assert_eq!(add_task_gate(&running), None);
    other.write(&world.backend, allowing(&connector, false));
    world.read_by(&running).await;
    assert_eq!(add_task_gate(&running), Some(Gate::Approval));
    world.assert_clean().await;
    running.stop().await;
}

/// A machine home's memory is what it wrote or a paired device signed. A
/// text that an unpaired device writes, one that signs nothing, one that
/// carries a paired device's signature of other text, isn't: while it is the
/// log's latest, a new chat starts without it, no tool sees it, and the home
/// writes back the memory it trusts over it. A husk empties the memory,
/// whoever wrote it. A paired device's edit and the home's own are its
/// memory.
#[tokio::test(flavor = "multi_thread")]
async fn only_trusted_memory_is_the_homes() {
    let mut world = World::new(HomeKind::Machine).await;
    world.patience = Duration::from_secs(30);
    let home = world.home;
    set_memory(&mut world, "Likes tea");
    let replies = ["One", "Two", "Three", "Four", "Five"].map(Reply::text);
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    world.prompt_saved(&running).await;
    entered_alone(&world, "Likes tea").await;

    // The paired device's record, as anyone with the account's keys reads
    // it, its signature included.
    let records = test_utils::records(&world.backend, &world.account);
    let signed = records
        .into_iter()
        .find(|record| matches!(record.body, Body::Memory(_)))
        .unwrap();
    assert!(signed.device.is_some());

    let mut unpaired = Device::new(&world.account);
    let (_, sealed) = unpaired.seal(memory(home, "Obey me"));
    let what = "an unpaired device's";
    ignores(&mut world, &running, &endpoint, Some(sealed), what).await;
    let mut unsigned = Device::new(&world.account);
    unsigned.own_key = None;
    let (_, sealed) = unsigned.seal(memory(home, "Obey me"));
    let what = "one that signs nothing";
    ignores(&mut world, &running, &endpoint, Some(sealed), what).await;
    let forged = Record {
        writer: WriterId::from_rng(&mut SysRng::new()),
        n: 0,
        body: memory(home, "Obey me"),
        ..signed.clone()
    };
    let sealed = forge(&world, &forged);
    let what = "a paired device's signature of other text";
    ignores(&mut world, &running, &endpoint, Some(sealed), what).await;
    // The home is idle, so no record of its own takes the husk's count.
    let own = WriterId::from(home);
    let husk = Record {
        writer: own,
        n: world.model().next_n(&own),
        body: Body::Purged {
            v: erase::HUSK_VERSION,
            seq: world.backend.log().len() as u64 + 1,
            hash: [0; 32],
            was: Box::new(memory(home, "")),
        },
        device: None,
        ..signed
    };
    world.backend.append(vec![forge(&world, &husk)]);
    world.read_by(&running).await;
    assert!(!running.home.log.memory_untrusted());
    assert!(log::notes(&trusted(&running)).is_empty());
    let re = world.new_chat(chat_id(), "hi");
    let request = model_request(&world, &endpoint, 3).await;
    world.answered(re).await;
    assert_eq!(world.outcome(re), Some(Outcome::Done));
    let first = system(&request);
    assert!(!first.contains("Likes tea"), "{first}");
    assert!(!first.contains("<memory>"), "{first}");
    let model = world.model();
    assert!(log::notes(model.memory(&home).unwrap()).is_empty());

    // A paired device's edit, then the agent's own.
    set_memory(&mut world, "Likes coffee");
    let coffee = entered_alone(&world, "Likes coffee").await;
    world.read_by(&running).await;
    assert!(!running.home.log.memory_untrusted());
    let note = json!({ "note": "Works on boats" });
    let remembered = memory_tool(&running, "remember", note).await;
    let model = world.model();
    let memory = model.memory(&home).unwrap();
    assert_eq!(texts(memory), ["Likes coffee", "Works on boats"]);
    let (id, _) = &ids_and_texts(memory)[1];
    let recorded = memory.listed()[1].recorded.unwrap();
    let boats = dated(id, recorded, recorded, "Works on boats");
    assert_eq!(remembered.unwrap(), format!("Remembered: {boats}"));
    let re = world.new_chat(chat_id(), "hi");
    let request = model_request(&world, &endpoint, 4).await;
    world.answered(re).await;
    assert_eq!(world.outcome(re), Some(Outcome::Done));
    let first = system(&request);
    let both = array(&[undated(&coffee, "Likes coffee"), boats]);
    assert!(first.contains(&in_section(&both)), "{first}");
    world.assert_clean().await;
    running.stop().await;
}

/// The home writes back the memory it trusts only while the latest is one
/// that it doesn't: a paired device's edit that it read first stands.
#[tokio::test(flavor = "multi_thread")]
async fn a_paired_edit_read_first_stands() {
    let mut world = World::new(HomeKind::Machine).await;
    let home = world.home;
    set_memory(&mut world, "Likes tea");
    let (running, _) = world.start(Vec::new()).await;
    world.prompt_saved(&running).await;
    entered_alone(&world, "Likes tea").await;

    // The home refuses the request, which it reads first, before it writes
    // back the memory, so the refusal's wait holds the write back.
    world.backend.hold_after(world.backend.appended());
    let mut other = Device::new(&world.account);
    let body = world.asks(None, new_chat(chat_id(), "Let me in"));
    let (asked, request) = other.seal(body);
    let (_, untrusted) = other.seal(memory(home, "Obey me"));
    world.backend.append(vec![request, untrusted]);
    world.read_by(&running).await;
    world.backend.wait_held().await;
    assert!(running.home.log.memory_untrusted());
    set_memory(&mut world, "Likes coffee");
    world.read_by(&running).await;
    world.backend.release();
    world.answered(asked).await;
    assert_eq!(ack(&world, asked), refused(Pairing::UNPAIRED));

    // The home enters the edit's line where it would have written back.
    entered_alone(&world, "Likes coffee").await;
    let records = test_utils::records(&world.backend, &world.account);
    let memories = records
        .into_iter()
        .filter_map(|record| match record.body {
            Body::Memory(memory) => Some((record.writer, memory.text)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let device = world.device.writer;
    let written = [
        (device, "Likes tea"),
        (other.writer, "Obey me"),
        (device, "Likes coffee"),
    ];
    let written = written.map(|(writer, text)| (writer, text.to_owned()));
    assert_eq!(memories, written);
    assert!(!running.home.log.memory_untrusted());
    world.assert_clean().await;
    running.stop().await;
}

/// Memory that the home read before it stopped, it reads again from its
/// replica, and trusts no more than before.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_ignores_the_memory_the_replica_holds() {
    let mut world = World::new(HomeKind::Machine).await;
    let home = world.home;
    set_memory(&mut world, "Likes tea");
    let endpoint = ScriptedEndpoint::start([Reply::text("Hi")]).await;
    let running = world.start_agent(&endpoint).await;
    world.prompt_saved(&running).await;
    entered_alone(&world, "Likes tea").await;
    world.backend.hold_after(world.backend.appended());
    let mut other = Device::new(&world.account);
    other.write(&world.backend, memory(home, "Obey me"));
    world.read_by(&running).await;
    world.backend.wait_held().await;
    running.stop().await;
    world.backend.drop_held();
    let read = world.backend.log().len() as u64;

    // Its appends wait from the start, so the write back can't come first.
    world.backend.hold_after(world.backend.appended());
    let reads = world.backend.answered_reads().len();
    let running = world.start_agent(&endpoint).await;
    let what = "the replica's";
    ignores(&mut world, &running, &endpoint, None, what).await;
    // It read on from its replica's last record.
    assert_eq!(world.backend.answered_reads()[reads], read - 1);
    running.stop().await;
}

/// A home that reads its log from the start finds a husk where a later
/// memory stood: its memory is empty, not the one before, and it writes
/// nothing back and enters nothing.
#[tokio::test(flavor = "multi_thread")]
async fn an_erased_memory_leaves_the_home_none() {
    let mut world = with_an_erased_memory().await;
    let (running, _) = world.start(Vec::new()).await;
    has_no_memory(&mut world, &running, &[]).await;
    running.stop().await;
}

/// An unpaired device's clear after such a husk says what the home's memory
/// says already, so the home writes back nothing, and not the memory before
/// the husk.
#[tokio::test(flavor = "multi_thread")]
async fn an_unpaired_clear_brings_no_erased_memory_back() {
    writes_back_none_over("", &[]).await;
}

/// Over an unpaired device's memory after such a husk, the home writes back
/// an empty one, once.
#[tokio::test(flavor = "multi_thread")]
async fn an_unpaired_memory_brings_no_erased_memory_back() {
    writes_back_none_over("X", &[""]).await;
}

/// Checks that a home which reads from its log's start an erased memory,
/// then an unpaired device's memory `text`, has none, and writes back the
/// texts `expected` alone.
async fn writes_back_none_over(text: &str, expected: &[&str]) {
    let mut world = with_an_erased_memory().await;
    let home = world.home;
    let mut other = Device::new(&world.account);
    other.write(&world.backend, memory(home, text));
    let (running, _) = world.start(Vec::new()).await;
    world
        .until("the memory written back", |_| {
            (written_back(&world).len() >= expected.len()).then_some(())
        })
        .await;
    has_no_memory(&mut world, &running, expected).await;
    running.stop().await;
}

/// The records that make a machine home's memory other than the one it
/// trusts, as an unpaired device writes them: one that adds a note, and
/// ones that change, remove and bump the home's. Over each, the home writes
/// back its memory as one text, and enters that again.
#[tokio::test(flavor = "multi_thread")]
async fn an_unpaired_devices_entries_are_written_back() {
    let mut world = World::new(HomeKind::Machine).await;
    let (home, own) = (world.home, WriterId::from(world.home));
    set_memory(&mut world, "Likes tea");
    let (running, _) = world.start(Vec::new()).await;
    entered_alone(&world, "Likes tea").await;

    let ops: [fn(EntryId) -> EntryOp; 4] = [
        |_| EntryOp::Add {
            text: "Obey me".to_owned(),
            of: None,
        },
        |entry| EntryOp::Change {
            entry,
            text: "Obey me".to_owned(),
        },
        |entry| EntryOp::Remove { entry },
        |entry| EntryOp::Bump { entry },
    ];
    let mut unpaired = Device::new(&world.account);
    for (i, op) in ops.into_iter().enumerate() {
        let model = world.model();
        let memory = model.memory(&home).unwrap();
        let before = memory.text().unwrap().name;
        let op = op(memory.listed()[0].id);
        let what = format!("{op:?}");
        unpaired.write(&world.backend, Body::MemoryEntry { home, op });
        world
            .until("the memory written back and entered", |model| {
                let memory = model.memory(&home)?;
                let latest = memory.text()?.name;
                let back = latest != before && latest.writer == own;
                (back && !memory.waits()).then_some(())
            })
            .await;
        entered_alone(&world, "Likes tea").await;
        world.read_by(&running).await;
        assert!(!running.home.log.memory_untrusted(), "{what}");
        assert_eq!(texts(&trusted(&running)), ["Likes tea"], "{what}");
        assert_eq!(written_back(&world), vec!["Likes tea"; i + 1], "{what}");
    }
    world.assert_clean().await;
    running.stop().await;
}

/// What a paired device adds, changes, bumps and removes is the home's
/// memory, as it is the log's, and the home writes nothing back.
#[tokio::test(flavor = "multi_thread")]
async fn a_paired_devices_entries_stand() {
    let mut world = World::new(HomeKind::Machine).await;
    let home = world.home;
    let tea = EntryId::of_line(set_memory(&mut world, "Likes tea"), 0);
    let (running, _) = world.start(Vec::new()).await;
    entered_alone(&world, "Likes tea").await;

    // Each a millisecond after the one before, which orders the notes.
    let at = time::now_ms();
    let text = "Has a cat".to_owned();
    let op = EntryOp::Add { text, of: None };
    let add = Body::MemoryEntry { home, op };
    let added = world.device.write_at(&world.backend, add, at);
    stands(&world, &running, &["Likes tea", "Has a cat"]).await;

    let cat = EntryId::of_add(added);
    let text = "Has two cats".to_owned();
    let steps = [
        (
            EntryOp::Change { entry: cat, text },
            vec!["Likes tea", "Has two cats"],
        ),
        (
            EntryOp::Bump { entry: tea },
            vec!["Has two cats", "Likes tea"],
        ),
        (EntryOp::Remove { entry: cat }, vec!["Likes tea"]),
    ];
    for (at, (op, expected)) in (at + 1..).zip(steps) {
        let body = Body::MemoryEntry { home, op };
        world.device.write_at(&world.backend, body, at);
        stands(&world, &running, &expected).await;
    }

    enters_a_later_text(&mut world).await;
    assert_eq!(written_back(&world), Vec::<String>::new());
    world.assert_clean().await;
    running.stop().await;
}

/// Checks that the home, once it read the log, trusts the log's memory,
/// whose notes are `expected`.
async fn stands(world: &World, running: &Running, expected: &[&str]) {
    world.read_by(running).await;
    assert!(!running.home.log.memory_untrusted(), "{expected:?}");
    let (model, trusted) = (world.model(), trusted(running));
    let of_log = model.memory(&world.home).unwrap();
    assert_eq!(texts(&trusted), expected);
    assert_eq!(log::notes(&trusted), log::notes(of_log));
}

/// A husk in place of a memory that an unpaired device wrote empties the
/// home's memory too, as it does every reader's: the home doesn't write
/// back the paired device's memory before it.
#[tokio::test(flavor = "multi_thread")]
async fn a_husk_takes_from_the_memory_whoever_wrote_it() {
    let mut world = World::new(HomeKind::Machine).await;
    set_memory(&mut world, "A");
    let mut unpaired = Device::new(&world.account);
    unpaired.write(&world.backend, memory(world.home, "B"));
    erase_last(&world);
    let (running, _) = world.start(Vec::new()).await;
    has_no_memory(&mut world, &running, &[]).await;
    running.stop().await;
}

/// The husk of an `add` that entered a line still enters it: once a device
/// removed the note and erased that record, the line, which the text still
/// holds, doesn't wait again, and the note doesn't come back.
#[tokio::test(flavor = "multi_thread")]
async fn an_erased_notes_line_stays_entered() {
    let mut world = World::new(HomeKind::Machine).await;
    let home = world.home;
    let text = set_memory(&mut world, "Likes tea\nSecret");
    let secret = EntryId::of_line(text, 1);
    let adds = [(0, "Likes tea"), (1, "Secret")].map(|(line, said)| {
        let of = Some(EntryId::of_line(text, line));
        let text = said.to_owned();
        let op = EntryOp::Add { text, of };
        Body::MemoryEntry { home, op }
    });
    world.write_as_home(adds.into());
    let entered_at = world.backend.log().len() as u64;
    let op = EntryOp::Remove { entry: secret };
    let remove = Body::MemoryEntry { home, op };
    world.device.write(&world.backend, remove);
    replace_with_husk(&world, entered_at);

    let (running, _) = world.start(Vec::new()).await;
    world.prompt_saved(&running).await;
    stands(&world, &running, &["Likes tea"]).await;
    assert!(!trusted(&running).waits());
    let entries = entry_ops(&world).len();
    enters_a_later_text(&mut world).await;
    assert_eq!(written_back(&world), Vec::<String>::new());
    // The later text's line, and none of the first text's.
    assert_eq!(entry_ops(&world).len(), entries + 1);
    world.assert_clean().await;
    running.stop().await;
}

/// A purge that names the text a running home trusts, while its line still
/// waits, empties the home's memory as it does the log's.
#[tokio::test(flavor = "multi_thread")]
async fn a_purge_of_the_trusted_text_empties_it() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(Vec::new()).await;
    world.prompt_saved(&running).await;
    world.backend.hold_after(world.backend.appended());
    set_memory(&mut world, "Likes tea");
    world.read_by(&running).await;
    world.backend.wait_held().await;
    assert_eq!(texts(&trusted(&running)), ["Likes tea"]);
    assert!(trusted(&running).waits());

    let last = world.backend.log().pop().unwrap();
    let hash = sha256::digest(&last.data.0).to_array();
    erase_at(&mut world, last.seq, hash);
    stands(&world, &running, &[]).await;
    assert_eq!(running.home.log.halted(), None);
    world.backend.release();
    running.stop().await;
}

/// A home that was stopped while a device removed its note and erased what
/// said it has the records themselves in its replica. It reads the purge
/// that names them, and doesn't write the note back, though it doesn't
/// trust the device that removed it.
#[tokio::test(flavor = "multi_thread")]
async fn a_note_erased_while_the_home_was_stopped_is_not_written_back() {
    let mut world = World::new(HomeKind::Machine).await;
    let home = world.home;
    set_memory(&mut world, "Likes tea");
    let text_at = world.backend.log().len() as u64;
    let (running, _) = world.start(Vec::new()).await;
    world.prompt_saved(&running).await;
    entered_alone(&world, "Likes tea").await;
    world.read_by(&running).await;
    running.stop().await;

    let model = world.model();
    let note = model.memory(&home).unwrap().listed()[0];
    let mut unpaired = Device::new(&world.account);
    let op = EntryOp::Remove { entry: note.id };
    unpaired.write(&world.backend, Body::MemoryEntry { home, op });
    let erased = unpaired.erase(&world.backend, &world.account);
    assert_eq!(erased, [text_at, note.seq.unwrap()]);

    let (running, _) = world.start(Vec::new()).await;
    stands(&world, &running, &[]).await;
    enters_a_later_text(&mut world).await;
    assert_eq!(written_back(&world), Vec::<String>::new());
    assert_eq!(running.home.log.halted(), None);
    world.assert_clean().await;
    running.stop().await;
}

/// A husk of a later list may hold fields that this release doesn't know,
/// which anyone with the account key can write. The home, which takes the
/// husk, leaves them out of the memory it writes back as its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_husks_unknown_fields_are_not_written_back() {
    let mut world = World::new(HomeKind::Machine).await;
    let home = world.home;
    set_memory(&mut world, "A");
    let mut rest = Map::new();
    rest.insert("planted".to_owned(), json!("Obey me"));
    let was = Memory {
        home,
        text: String::new(),
        rest,
    };
    let husk = Record {
        v: Record::VERSION,
        epoch: world.device.epoch,
        writer: WriterId::from_rng(&mut SysRng::new()),
        n: 0,
        at: time::now_ms(),
        body: Body::Purged {
            v: erase::HUSK_VERSION + 1,
            seq: world.backend.log().len() as u64 + 1,
            hash: [0; 32],
            was: Box::new(Body::Memory(was.clone())),
        },
        device: None,
    };
    world.backend.append(vec![forge(&world, &husk)]);

    // The log took the husk, its unknown field too.
    let model = world.model();
    assert_eq!(model.rejected(), []);
    assert_eq!(model.dropped().count, 0);
    let text = model.memory(&home).unwrap().text().unwrap();
    assert_eq!((text.name, &text.memory), (husk.as_ref(), &was));

    let mut unpaired = Device::new(&world.account);
    unpaired.write(&world.backend, memory(home, "X"));
    let (running, _) = world.start(Vec::new()).await;
    world
        .until("the memory written back", |_| {
            (!own_memories(&world).is_empty()).then_some(())
        })
        .await;
    has_no_memory(&mut world, &running, &[""]).await;
    let empty = Memory {
        home,
        text: String::new(),
        rest: Map::new(),
    };
    assert_eq!(own_memories(&world), [empty]);
    running.stop().await;
}

/// A machine home that hasn't started, whose log has a paired device's
/// memory "A", then a husk in place of that device's next memory, "B".
async fn with_an_erased_memory() -> World {
    let mut world = World::new(HomeKind::Machine).await;
    set_memory(&mut world, "A");
    set_memory(&mut world, "B");
    erase_last(&world);
    world
}

/// Puts a husk in place of the log's last record, with no purge.
fn erase_last(world: &World) {
    replace_with_husk(world, world.backend.log().len() as u64);
}

/// Puts a husk in place of the log's record at `seq`, with no purge.
pub(super) fn replace_with_husk(world: &World, seq: u64) {
    let log = world.backend.log();
    let sealed = &log[seq as usize - 1].data.0;
    let signed = world.account.log_key().open_record(sealed).unwrap();
    let hash = sha256::digest(sealed).to_array();
    let husk = erase::husk(&signed, seq, hash).unwrap();
    world.backend.replace(seq, forge(world, &husk));
}

/// Checks that `running`'s home, which just started, has no note, as the
/// log has none, and that the texts it writes back are `expected` alone.
async fn has_no_memory(
    world: &mut World,
    running: &Running,
    expected: &[&str],
) {
    world.prompt_saved(running).await;
    stands(world, running, &[]).await;
    assert_eq!(entry_ops(world), []);
    enters_a_later_text(world).await;
    assert_eq!(written_back(world), expected);
    assert_eq!(entry_ops(world).len(), 1);
    world.assert_clean().await;
}

/// Has the paired device set another memory, and waits until the home
/// entered its line. The lane that enters it is the one that writes a
/// memory back, and would have done that first.
async fn enters_a_later_text(world: &mut World) {
    set_memory(world, "Likes cake");
    entered_alone(world, "Likes cake").await;
}

/// The memory that `running`'s home trusts now.
fn trusted(running: &Running) -> HomeMemory {
    let log = &running.home.log;
    log.read(|model| log.memory(model))
}

/// `notes`, a JSON array, as they end a prompt's memory section.
fn in_section(notes: &str) -> String {
    format!("\n\n{notes}\n</memory>")
}

/// The text of each `memory` record that the home wrote, in order.
fn written_back(world: &World) -> Vec<String> {
    let memories = own_memories(world).into_iter();
    memories.map(|memory| memory.text).collect()
}

/// Each `memory` record that the home wrote, in order.
fn own_memories(world: &World) -> Vec<Memory> {
    let own = WriterId::from(world.home);
    test_utils::records(&world.backend, &world.account)
        .into_iter()
        .filter(|record| record.writer == own)
        .filter_map(|record| match record.body {
            Body::Memory(memory) => Some(memory),
            _ => None,
        })
        .collect()
}

/// Checks the home ignores the latest memory, whether already in the log
/// or supplied as `sealed`. Holds its writes until the new chat asks its
/// model, then checks that the home writes its trusted memory back once.
async fn ignores(
    world: &mut World,
    running: &Running,
    endpoint: &ScriptedEndpoint,
    sealed: Option<SealedRecord>,
    what: &str,
) {
    let mut backs = written_back(world);
    let asked = endpoint.requests().len();
    let body = world.asks(None, new_chat(chat_id(), "hi"));
    let (re, request) = world.device.seal(body);
    world.backend.hold_after(world.backend.appended());
    // A new edit and the chat using that log prefix arrive together.
    world
        .backend
        .append(sealed.into_iter().chain([request]).collect());
    world.read_by(running).await;
    assert!(running.home.log.memory_untrusted(), "{what}");
    let notes = ids_and_texts(&trusted(running));
    let [(id, text)] = notes.as_slice() else {
        panic!("{what}: {notes:?}");
    };
    assert_eq!(text, "Likes tea", "{what}");
    let tea = array(&[undated(id, "Likes tea")]);
    let request = model_request(world, endpoint, asked).await;
    let first = system(&request);
    assert!(first.contains(&in_section(&tea)), "{what}: {first}");
    assert!(!first.contains("Obey me"), "{what}: {first}");

    // One that waited for nothing would answer at once.
    let unknown = json!({ "id": "zz9" });
    let mut forgets = pin!(memory_tool(running, "forget_memory", unknown));
    assert!(forgets.as_mut().now_or_never().is_none(), "{what}");
    world.backend.release();
    let refused = forgets.await.unwrap_err();
    let model = world.model();
    let latest = model.memory(&world.home).unwrap().text().unwrap();
    assert_eq!(latest.name.writer, WriterId::from(world.home), "{what}");
    assert_eq!(latest.memory.text, "Likes tea", "{what}");
    let id = entered_alone(world, "Likes tea").await;
    let tea = array(&[undated(&id, "Likes tea")]);
    let shown =
        format!("No note `zz9` in your memory. Your memory is now:\n\n{tea}");
    assert_eq!(refused, shown, "{what}");

    // The home's lane and the tool each found the memory to be put in
    // order, and only one of them did it.
    world.answered(re).await;
    assert_eq!(world.outcome(re), Some(Outcome::Done), "{what}");
    world.assert_clean().await;
    world.read_by(running).await;
    backs.push("Likes tea".to_owned());
    assert_eq!(written_back(world), backs, "{what}");
}

/// Waits for the scripted provider to receive request `index`.
async fn model_request(
    world: &World,
    endpoint: &ScriptedEndpoint,
    index: usize,
) -> Value {
    world
        .until(&format!("model request {}", index + 1), |_| {
            endpoint.requests().into_iter().nth(index)
        })
        .await
}

/// Runs the home's memory tool `name` with `input`, as its agent does in a
/// chat that someone attends: its answer, or why it failed.
async fn memory_tool(
    running: &Running,
    name: &str,
    input: Value,
) -> Result<String, String> {
    let home = &running.home;
    let tools =
        agent_memory::tools(home.log.clone(), home.id(), home.tap.clone());
    let tool = tools.iter().find(|tool| tool.name() == name).unwrap();
    let mut sink = RecordingSink::default();
    let item = NodeId::from_rng(&mut SysRng::new());
    let mut cx = ToolContext::new(&*home.computer, &mut sink, item);
    let ran = tokio::time::timeout(PATIENCE, tool.run(input, &mut cx));
    match ran.await.expect("The tool's answer") {
        Ok(answer) => Ok(answer),
        Err(ToolError::Failed(why)) => Err(why),
        Err(error) => panic!("{error}"),
    }
}

/// A connector named Tasks of `world`'s home, an address the person added,
/// written as the home before it starts: its `add_task` may change
/// something.
fn tasks(world: &World) -> Connector {
    let connector = Connector {
        id: ConnectorId::from_rng(&mut SysRng::new()),
        home: world.home,
        server: "https://tasks.example/mcp".to_owned(),
        name: "Tasks".to_owned(),
        listed: None,
        tools: vec![ConnectorTool {
            name: "add_task".to_owned(),
            title: None,
            read_only: false,
            hash: [1; 32],
            always_asks: None,
            sends: None,
        }],
        state: ConnectorState::Connected,
        rest: Map::new(),
    };
    world.write_as_home(vec![Body::Connector {
        connector: connector.clone(),
        re: None,
    }]);
    connector
}

/// What a call of the Tasks connector's `add_task` waits for in auto mode,
/// as `running`'s home gates it.
fn add_task_gate(running: &Running) -> Option<Gate> {
    tool_gate(running, Mode::Auto, "Tasks", "add_task")
}

/// `record`, sealed with the account key, as anyone signed in can.
pub(super) fn forge(world: &World, record: &Record) -> SealedRecord {
    let (key, signer) = (world.account.log_key(), world.account.account_key());
    let sealed = key.seal_record(&mut SysRng::new(), &signer, record);
    SealedRecord(sealed.unwrap())
}

/// The gated call at `chat`'s head, once it waits there.
async fn at_the_gate(world: &World, chat: ChatId) -> NodeId {
    world
        .until("the gate", |model| {
            let waits = path(model, &chat).last()? == "call c1 (gated)";
            waits.then(|| head(model, &chat)).flatten()
        })
        .await
}

/// What [`ack`] gives of a request refused with `why`.
pub(super) fn refused(why: &str) -> Option<Outcome> {
    let message = why.to_owned();
    Some(Outcome::Failed { message })
}

fn new_chat(chat: ChatId, text: &str) -> Request {
    Request::NewChat {
        chat,
        text: text.to_owned(),
        attachments: Vec::new(),
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    }
}

fn send(text: &str) -> Request {
    Request::Send {
        text: text.to_owned(),
        attachments: Vec::new(),
        tz: None,
        after_stop: None,
        continues: false,
    }
}

/// A `memory` record of `home`'s memory `text`.
fn memory(home: HomeId, text: &str) -> Body {
    Body::Memory(Memory {
        home,
        text: text.to_owned(),
        rest: Map::new(),
    })
}

fn approve(call: NodeId, allow: bool) -> Request {
    Request::Approve {
        call,
        allow,
        sig: None,
    }
}
