//! Erasing a deleted chat: a device puts a husk in place of each of its
//! records and says so with a purge. A home reads the log the same across
//! the erase, a machine home takes the husks into its replica, and every
//! home removes the files it placed that the purge names.

use std::fs;

use lexe_bot_agent::uploads;
use lexe_bot_core::{
    api::{BotErrorKind, SealedRecord},
    ids::WriterId,
    log::{
        BlobRef, MAX_ATTACHMENTS, Memory, Schedule, erase,
        model::{DropCause, Rejection},
    },
};
use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;
use lexe_sha256::sha256;
use reqwest::StatusCode;
use serde_json::Map;

use super::{
    attachments::helpers::attach,
    rollback::{a_cloud_turn, assert_cloud_halts},
    routines::{auto_settings, chat_starting, ended, routine, runs},
    *,
};
use crate::{
    backend::Backend,
    log::{Gate, HomeLog, Reader},
    start::{Limits, MachineFiles},
    test_utils::{Device, Erasure},
    time,
};

/// A cloud home's mark, made before an erase, still holds after it, as each
/// husk hashes as the record it replaced. A record changed without a husk
/// still halts the home.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_homes_mark_holds_across_an_erase() {
    let mut world = World::new(HomeKind::Cloud).await;
    let gone = a_cloud_turn(&mut world).await;
    delete(&mut world, gone);
    erase(&mut world);

    let (running, _) = world.start(vec![vec![say("Again")]]).await;
    let new = world.new_chat(chat_id(), "again");
    world.answered(new).await;
    assert_eq!(running.home.log.halted(), None);
    running.stop().await;

    // The last record, sealed again: another ciphertext, and no husk.
    let last = world.backend.log().pop().unwrap();
    let records = test_utils::records(&world.backend, &world.account);
    let signer = world.account.home_key(&world.home, world.kind);
    let sealed = world
        .account
        .log_key()
        .seal_record(
            &mut SysRng::new(),
            signer.key_pair(),
            records.last().unwrap(),
        )
        .unwrap();
    world.backend.replace(last.seq, SealedRecord(sealed));
    assert_cloud_halts(&world, HomeLog::CHANGED_LOG).await;
}

/// A machine home puts the husks of the records that a purge names in
/// their place in its replica, and reads them at its next start. A husk
/// that names another hash than the record's halts it.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_takes_the_husks() {
    let mut world = World::new(HomeKind::Machine).await;
    let scripts = ["Noted", "Planned"].map(|reply| vec![say(reply)]).into();
    let (running, _) = world.start(scripts).await;
    let (gone, kept) = (chat_id(), chat_id());
    for (chat, text) in [(gone, "Notes"), (kept, "Plans")] {
        let new = world.new_chat(chat, text);
        world.answered(new).await;
    }

    delete(&mut world, gone);
    let before = world.backend.log();
    let erased = erase(&mut world);
    let husks = sealed_at(&world, &erased);
    world
        .until("the husks", |_| {
            let replica = replica(&world);
            let swapped = erased.iter().zip(&husks).all(|(&seq, husk)| {
                let record = &before[seq as usize - 1].data.0;
                holds(&replica, husk) && !holds(&replica, record)
            });
            swapped.then_some(())
        })
        .await;
    running.stop().await;

    let (running, _) = world.start(vec![vec![say("Again")]]).await;
    let send = world.send(kept, "again");
    world.answered(send).await;
    let path = [
        "user: Plans",
        "assistant: Planned",
        "user: again",
        "assistant: Again",
    ];
    world.path_is(kept, &path).await;
    assert_eq!(running.home.log.halted(), None);

    delete(&mut world, kept);
    let mut erasure = plan(&world);
    let Body::Purged { hash, .. } = &mut erasure.husks[0].1.body else {
        panic!("Not a husk");
    };
    *hash = [0; 32];
    world.device.purge(&world.backend, erasure).unwrap();
    let log = &running.home.log;
    let why = world.until("the halt", |_| log.halted()).await;
    assert_eq!(why, HomeLog::CHANGED_LOG);
    running.stop().await;
}

/// A machine home stopped after it read a purge, and before it could fetch
/// the husks, fetches them at its next start.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_fetches_the_husks_left() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![say("Noted")]]).await;
    let gone = chat_id();
    let new = world.new_chat(gone, "Notes");
    world.answered(new).await;
    world.read_by(&running).await;

    // The live log brings the purge, but each read is refused.
    let failing = StatusCode::SERVICE_UNAVAILABLE;
    world.backend.refuse_reads(1, failing, BotErrorKind::Server);
    delete(&mut world, gone);
    let before = world.backend.log();
    let erased = erase(&mut world);
    world.read_by(&running).await;
    let refused = world.backend.wait_refused_reads(1);
    tokio::time::timeout(PATIENCE, refused).await.unwrap();
    running.stop().await;
    let held = replica(&world);
    for &seq in &erased {
        assert!(holds(&held, &before[seq as usize - 1].data.0));
    }

    world.backend.let_reads_through();
    let husks = sealed_at(&world, &erased);
    let (running, _) = world.start(Vec::new()).await;
    world
        .until("the husks", |_| {
            let replica = replica(&world);
            husks.iter().all(|husk| holds(&replica, husk)).then_some(())
        })
        .await;
    assert_eq!(running.home.log.halted(), None);
    running.stop().await;
}

/// A machine home keeps only the hash of a record that no writer signed.
/// A purge may still name it, as a device can make a husk of any record
/// that opens ([`erase::husk`]): the home takes a husk that carries that
/// hash, and halts at one that carries another.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_kept_as_its_hash_takes_a_husk_of_that_hash() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![say("Noted")]]).await;
    let gone = chat_id();
    let new = world.new_chat(gone, "Notes");
    world.answered(new).await;

    // Two records that no writer signed, which the home reads before any
    // husk takes their place.
    let stranger = ed25519::KeyPair::from_seed(&[7; 32]);
    let writer = world.device.writer;
    let mut forger = Device::with_signer(&world.account, writer, stranger);
    let forged = ["Likes tea", "Likes coffee"].map(|text| {
        let memory = Memory {
            home: world.home,
            text: text.to_owned(),
            rest: Map::new(),
        };
        forger.write(&world.backend, Body::Memory(memory));
        world.backend.log().len() as u64
    });
    world.read_by(&running).await;

    // The chat's husks, which the home takes after the first record's,
    // show that it took that one without a halt.
    let first = &sealed_at(&world, &forged[..1])[0];
    erase_at(&mut world, forged[0], sha256::digest(first).to_array());
    delete(&mut world, gone);
    let erased = erase(&mut world);
    let husks = sealed_at(&world, &erased);
    world
        .until("the husks", |_| {
            let replica = replica(&world);
            husks.iter().all(|husk| holds(&replica, husk)).then_some(())
        })
        .await;
    assert_eq!(running.home.log.halted(), None);

    erase_at(&mut world, forged[1], [0; 32]);
    let log = &running.home.log;
    let why = world.until("the halt", |_| log.halted()).await;
    assert_eq!(why, HomeLog::CHANGED_LOG);
    running.stop().await;
}

/// A machine home halts if the log still holds a record, not its husk, at
/// a number that a purge it accepted names.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_left_where_its_husk_should_be_halts() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![say("Noted")]]).await;
    let gone = chat_id();
    let new = world.new_chat(gone, "Notes");
    world.answered(new).await;
    world.read_by(&running).await;

    // The server takes the purge, then puts a record it names back, while
    // it refuses each read.
    let failing = StatusCode::SERVICE_UNAVAILABLE;
    world.backend.refuse_reads(1, failing, BotErrorKind::Server);
    delete(&mut world, gone);
    let before = world.backend.log();
    let seq = erase(&mut world)[0];
    let refused = world.backend.wait_refused_reads(1);
    tokio::time::timeout(PATIENCE, refused).await.unwrap();
    let record = before[seq as usize - 1].data.clone();
    world.backend.replace(seq, record);
    world.backend.let_reads_through();

    let log = &running.home.log;
    let why = world.until("the halt", |_| log.halted()).await;
    assert_eq!(why, HomeLog::CHANGED_LOG);
    running.stop().await;
}

/// A record of the home's that a device erased before the home read it
/// back still landed, as its husk carries its hash.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_erased_before_it_was_read_back_landed() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (home, account) = (world.home, &world.account);
    let agent = account.agent_secret().derive_agent_key_pair();
    let backend = Backend::new(&world.backend.url, agent);
    let log = HomeLog::new(
        WriterId::from(home),
        account.home_key(&home, world.kind),
        account.log_key(),
        *account.account_key().public_key(),
        Arc::new(backend),
        Reader::Cloud(Gate::Disk),
        Limits::default(),
    );
    log.catch_up().await.unwrap();
    log.check(None);
    tokio::spawn(log.clone().write());

    // The home reads nothing until its record is erased.
    world.backend.hold_reads(1000);
    let memory = |text: &str| {
        Body::Memory(Memory {
            home,
            text: text.to_owned(),
            rest: Map::new(),
        })
    };
    let append = log.queue(vec![memory("Likes tea")]).await.unwrap();
    world
        .until("the home's record", |_| {
            (world.backend.appended() == 1).then_some(())
        })
        .await;
    world.device.write(&world.backend, memory(""));
    assert_eq!(erase(&mut world).len(), 1);
    world.backend.hold_reads(0);

    let landed = tokio::time::timeout(PATIENCE, append).await.unwrap();
    let writer = WriterId::from(home);
    assert_eq!(landed.unwrap(), [RecordRef { writer, n: 0 }]);
    log.close();
}

/// A purge removes the folder of each file it erases from the home's
/// computer, but one that a file still shown in a chat shares.
#[tokio::test(flavor = "multi_thread")]
async fn an_erased_chats_files_are_removed() {
    let mut world = World::new(HomeKind::Cloud).await;
    let scripts = vec![vec![say("Read both")], vec![say("Read it")]];
    let (running, _) = world.start(scripts).await;
    let only = attach(&world, "only.txt", b"only");
    let shared = attach(&world, "shared.txt", b"shared");
    let (gone, kept) = (chat_id(), chat_id());
    let files = [vec![only.clone(), shared.clone()], vec![shared.clone()]];
    for (chat, attachments) in [gone, kept].into_iter().zip(files) {
        let new = world.request(None, new_chat_with(chat, attachments));
        world.answered(new).await;
    }
    let computer = world.computer.clone();
    let placed = |file| computer.file(uploads::path(file)).is_some();
    assert!(placed(&only) && placed(&shared));

    // The purge names the shared file too, as it would another file of the
    // erased chat whose hash starts with the same digits.
    delete(&mut world, gone);
    let mut erasure = plan(&world);
    let Body::Purge { blobs, .. } = &mut erasure.purge else {
        panic!("Not a purge");
    };
    assert_eq!(*blobs, [only.hash]);
    blobs.push(shared.hash);
    world.device.purge(&world.backend, erasure).unwrap();
    world
        .until("the file's removal", |_| (!placed(&only)).then_some(()))
        .await;
    assert!(placed(&shared));
    running.stop().await;
}

/// A folder that a request pending at the home refers to stays when a
/// purge names its file, and goes once the request is answered with no
/// message that refers to it, without a restart.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_held_back_is_removed_later() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![say("Read both")]]).await;
    let only = attach(&world, "only.txt", b"only");
    let shared = attach(&world, "shared.txt", b"shared");
    let gone = chat_id();
    let attachments = vec![only.clone(), shared.clone()];
    let new = world.request(None, new_chat_with(gone, attachments));
    world.answered(new).await;

    // A message of too many files, the shared one among them, which the
    // home refuses at once, but whose refusal the server holds: until it
    // lands, the request is pending and refers to the file.
    world.backend.hold_after(world.backend.appended());
    let too_many = vec![shared.clone(); MAX_ATTACHMENTS + 1];
    let refused = world.request(None, new_chat_with(chat_id(), too_many));
    world.backend.wait_held().await;

    // The purge names the shared file too, as it would another file of the
    // erased chat whose hash starts with the same digits.
    delete(&mut world, gone);
    let mut erasure = plan(&world);
    let Body::Purge { blobs, .. } = &mut erasure.purge else {
        panic!("Not a purge");
    };
    assert_eq!(*blobs, [only.hash]);
    blobs.push(shared.hash);
    world.device.purge(&world.backend, erasure).unwrap();
    let computer = world.computer.clone();
    let placed = |file| computer.file(uploads::path(file)).is_some();
    world
        .until("the file's removal", |_| (!placed(&only)).then_some(()))
        .await;
    assert!(placed(&shared));

    world.backend.release();
    world.answered(refused).await;
    world
        .until("the held file's removal", |_| {
            (!placed(&shared)).then_some(())
        })
        .await;
    running.stop().await;
}

/// A routine whose run's chat is erased doesn't run that occurrence again,
/// as the run's request, now a husk, still says it ran.
#[tokio::test(flavor = "multi_thread")]
async fn an_erased_run_does_not_run_again() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    auto_settings(&mut world);
    let (running, _) = world.start(vec![vec![say("Here is the news")]]).await;
    let at = time::now_ms() + 300;
    let once = routine(home, Schedule::At { at }, "Check the news");
    let saved = world.request(None, Request::Routine(once.clone()));
    world.answered(saved).await;
    let chat = world
        .until("the run's chat", |model| {
            chat_starting(model, "Check the news")
        })
        .await;
    ended(&world, chat).await;
    running.stop().await;

    delete(&mut world, chat);
    erase(&mut world);
    assert_eq!(world.model().last_run(&once.id), Some(at));

    let (running, harness) = world.start(vec![vec![say("Again")]]).await;
    world.read_by(&running).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    running.stop().await;
    assert!(harness.turns().is_empty());
    assert_eq!(runs(&world, once.id), 1);
}

/// A turn running in a chat that is deleted and erased stops. Its record
/// that lands after the purge is owed, and the next purge erases it.
#[tokio::test(flavor = "multi_thread")]
async fn an_erased_chats_turn_leaves_nothing_owed() {
    let mut world = World::new(HomeKind::Cloud).await;
    let script = vec![say("Busy"), Step::Wait];
    let (running, _) = world.start(vec![script]).await;
    world.prompt_saved(&running).await;

    // The turn's reply is held until the chat is erased.
    world.backend.hold_after(world.backend.appended() + 2);
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.backend.wait_held().await;
    delete(&mut world, c);
    erase(&mut world);
    world.backend.release();

    // The released reply lands only once the fake takes it, which may be
    // after the turn ends.
    let home = world.home;
    world
        .until("the turn to end and its reply to be owed", |model| {
            let pending = model.pending(&home).any(|p| p.re == new);
            let idle = running.home.lanes.lock().unwrap().is_empty();
            let owed = !model.owed().is_empty();
            (!pending && idle && owed).then_some(())
        })
        .await;
    erase(&mut world);
    assert!(world.model().owed().is_empty());
    world.read_by(&running).await;
    assert_eq!(running.home.log.halted(), None);
    running.stop().await;
}

/// Only a device erases: the log rejects a home's purge, and drops each
/// husk that a home's key signed, as nobody's.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_cannot_erase() {
    let mut world = World::new(HomeKind::Cloud).await;
    let gone = a_cloud_turn(&mut world).await;
    delete(&mut world, gone);
    let erasure = plan(&world);
    let husks = erasure.husks.iter().map(|(seq, _)| *seq);
    let husks = husks.collect::<Vec<_>>();

    let (account, backend) = (&world.account, &world.backend);
    let mut home =
        Device::as_home_after(account, world.home, world.kind, backend);
    let purge = home.purge(backend, erasure).unwrap();
    let model = world.model();
    assert!(model.rejected().contains(&(purge, Rejection::NotDevice)));
    let dropped = model.dropped();
    assert_eq!(dropped.count, husks.len() as u64);
    let by_signature = |(seq, cause): &(u64, DropCause)| {
        husks.contains(seq) && *cause == DropCause::Signature
    };
    assert!(dropped.last.iter().all(by_signature));
}

/// Deletes `chat`, as a device does.
fn delete(world: &mut World, chat: ChatId) {
    world.device.write(&world.backend, Body::Delete { chat });
}

/// Erases what the log owes, as a device does, and returns the sequence
/// numbers of the records it erased, which must be some.
fn erase(world: &mut World) -> Vec<u64> {
    let erased = world.device.erase(&world.backend, &world.account);
    assert!(!erased.is_empty(), "Nothing was owed");
    erased
}

/// What the log owes to erase first, as a device plans it.
fn plan(world: &World) -> Erasure {
    let erasure = world.device.plan(&world.backend, &world.account);
    erasure.expect("Nothing was owed")
}

/// Erases the record at `seq` alone, with a husk that carries `hash`, as a
/// device can of any record that opens, whether the model took it or not.
pub(super) fn erase_at(world: &mut World, seq: u64, hash: [u8; 32]) {
    let log = world.backend.log();
    let sealed = &log[seq as usize - 1].data.0;
    let signed = world.account.log_key().open_record(sealed).unwrap();
    let husk = erase::husk(&signed, seq, hash).unwrap();
    let erasure = Erasure {
        after: log.len() as u64,
        husks: vec![(seq, husk)],
        purge: Body::Purge {
            seqs: vec![(seq, 1)],
            blobs: Vec::new(),
        },
    };
    world.device.purge(&world.backend, erasure).unwrap();
}

/// A new chat `chat` that asks to read `attachments`.
fn new_chat_with(chat: ChatId, attachments: Vec<BlobRef>) -> Request {
    Request::NewChat {
        chat,
        text: "Read this".to_owned(),
        attachments,
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    }
}

/// The ciphertexts of the log's records at `seqs`, in order.
fn sealed_at(world: &World, seqs: &[u64]) -> Vec<Vec<u8>> {
    let log = world.backend.log();
    let sealed = seqs.iter().map(|&seq| log[seq as usize - 1].data.0.clone());
    sealed.collect()
}

/// A machine home's replica, as the file holds it now.
fn replica(world: &World) -> Vec<u8> {
    fs::read(world.dir.path().join(MachineFiles::REPLICA)).unwrap()
}

/// Whether `data` holds `part`.
fn holds(data: &[u8], part: &[u8]) -> bool {
    data.windows(part.len()).any(|window| window == part)
}
