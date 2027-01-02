//! A device sends a cloud home the record that turns the lock on, which the
//! home waits for until the log settles it.

use std::{path::Path, slice};

use lexe_bot_core::{
    log::{Privacy, PrivacyChange, PrivacyRevision},
    session::{Relock, ToHome},
};

use super::{
    rollback::{assert_cloud_halts, marked, slots, status},
    *,
};
use crate::{
    log::HomeLog, mark::Marks, relocks::RelockFiles, run::ReleaseGates,
};

async fn start(world: &World, enforce_tee_only: bool) -> Running {
    let gates = ReleaseGates {
        enforce_tee_only,
        ..ReleaseGates::default()
    };
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    Running::start_with_gates(world.start_config().await, &wiring, gates, None)
        .await
        .unwrap()
}

pub(super) fn send(running: &Running, record: &Relock) {
    let (_, client) = status(running);
    let record = record.clone();
    running.home.take(client, ToHome::Relock { record });
}

fn privacy_edit(running: &Running) -> Option<RecordRef> {
    match status(running) {
        (ToClient::Status { privacy_edit, .. }, _) => privacy_edit,
        (other, _) => panic!("{other:?}"),
    }
}

/// Waits until the home says that it acts on `edit`.
pub(super) async fn acts_on(world: &World, running: &Running, edit: RecordRef) {
    let what = format!("the home to act on {edit:?}");
    world
        .until(&what, |_| {
            (privacy_edit(running) == Some(edit)).then_some(())
        })
        .await;
}

fn waiting(running: &Running) -> Vec<Relock> {
    running.home.log.relocks().0
}

/// The relocks that each file on the computer holds, if it can be read.
fn kept(world: &World) -> [Option<Vec<Relock>>; 2] {
    RelockFiles::FILES.map(|file| {
        let json = world.computer.file(file)?;
        serde_json::from_slice(&json).ok()
    })
}

/// Waits until the computer keeps no relock.
async fn none_kept(world: &World) {
    let none = [Some(Vec::new()), Some(Vec::new())];
    world
        .until("the files to empty", |_| {
            (kept(world) == none).then_some(())
        })
        .await;
}

fn write(
    world: &mut World,
    after: Option<RecordRef>,
    change: PrivacyChange,
) -> RecordRef {
    let after = after.map(|record| PrivacyRevision { seq: 0, record });
    let edit = Privacy::V1 { after, change };
    world.device.write(&world.backend, Body::Privacy(edit))
}

/// A home whose gate is closed takes no relock, and neither does a machine
/// home.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_cloud_home_that_enforces_the_lock_takes_a_relock() {
    for (kind, gate) in [(HomeKind::Cloud, false), (HomeKind::Machine, true)] {
        let mut world = World::new(kind).await;
        let running = start(&world, gate).await;
        let (_, relock, _) = world.device.relock();
        send(&running, &relock);
        assert_eq!(waiting(&running), []);
        let edit = world.device.relock();
        world.backend.append(vec![edit.2]);
        world.read_by(&running).await;
        assert_eq!(privacy_edit(&running), None);
        running.stop().await;
        assert_eq!(kept(&world), [None, None]);
    }
}

/// A relock waits until the log shows its record, through a kill of the
/// home just after it says that it took it.
#[tokio::test(flavor = "multi_thread")]
async fn a_relock_outlasts_the_home_until_the_log_has_it() {
    let mut world = World::new(HomeKind::Cloud).await;
    let unlock = write(&mut world, None, PrivacyChange::TeeOnly(false));
    let running = start(&world, true).await;
    acts_on(&world, &running, unlock).await;

    let (re, relock, sealed) = world.device.relock();
    send(&running, &relock);
    assert_eq!(waiting(&running), slice::from_ref(&relock));
    acts_on(&world, &running, re).await;
    drop(running);
    let stored = Some(vec![relock.clone()]);
    assert_eq!(kept(&world), [stored.clone(), stored]);

    // The first file was cut short, as by a kill.
    let file = Path::new(RelockFiles::FILES[0]);
    world.computer.write(file, b"[\"").await.unwrap();
    let running = start(&world, true).await;
    acts_on(&world, &running, re).await;
    assert_eq!(waiting(&running), slice::from_ref(&relock));

    let settled = world.backend.append(vec![sealed]);
    none_kept(&world).await;
    assert!(marked(&world) >= Some(settled));
    acts_on(&world, &running, re).await;
    // The home no longer has to wait for it.
    send(&running, &relock);
    assert_eq!(waiting(&running), []);
    running.stop().await;
}

/// A relock that the log settled stays on the computer until a mark covers
/// the record that settled it. So a home killed before that stays locked on
/// a log rolled back to before the record.
#[tokio::test(flavor = "multi_thread")]
async fn a_settled_relock_is_kept_until_a_mark_covers_it() {
    let mut world = World::new(HomeKind::Cloud).await;
    let unlock = write(&mut world, None, PrivacyChange::TeeOnly(false));
    let running = start(&world, true).await;
    world.prompt_saved(&running).await;
    acts_on(&world, &running, unlock).await;
    world
        .until("the unlock's mark", |_| marked(&world).map(drop))
        .await;
    let (re, relock, sealed) = world.device.relock();
    send(&running, &relock);
    acts_on(&world, &running, re).await;

    world.computer.refuse_writes_to(&Marks::SLOTS);
    let settled = world.backend.append(vec![sealed.clone()]);
    // The home tries the mark again.
    world
        .until("two refused marks", |_| {
            (world.computer.refused_writes() >= 2).then_some(())
        })
        .await;
    assert_eq!(waiting(&running), []);
    let stored = Some(vec![relock.clone()]);
    assert_eq!(kept(&world), [stored.clone(), stored]);
    assert!(marked(&world) < Some(settled));
    drop(running);

    world.backend.truncate(world.backend.log().len() - 1);
    assert!(!world.model().privacy().tee_only);
    let running = start(&world, true).await;
    acts_on(&world, &running, re).await;
    assert_eq!(waiting(&running), [relock]);
    assert!(running.home.log.is_relocked());

    let settled = world.backend.append(vec![sealed]);
    world.read_by(&running).await;
    assert!(!kept(&world).contains(&Some(Vec::new())));
    world.computer.refuse_writes_to(&[]);
    none_kept(&world).await;
    assert!(marked(&world) >= Some(settled));
    running.stop().await;
}

/// A status names no relock before the computer has it, though the home
/// waits for it from the start.
#[tokio::test(flavor = "multi_thread")]
async fn a_status_names_only_a_relock_that_is_kept() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.computer.set_state(ComputerState::Starting);
    let running = start(&world, true).await;
    let (re, relock, _) = world.device.relock();
    send(&running, &relock);
    assert_eq!(waiting(&running), [relock]);
    assert_eq!(privacy_edit(&running), None);

    world.computer.set_state(ComputerState::Ready);
    acts_on(&world, &running, re).await;
    assert!(kept(&world).iter().all(Option::is_some));
    running.stop().await;
}

/// Each device's last relock waits, and the last to arrive is named.
#[tokio::test(flavor = "multi_thread")]
async fn each_devices_last_relock_waits() {
    let mut world = World::new(HomeKind::Cloud).await;
    let running = start(&world, true).await;
    let (_, first, _) = world.device.relock();
    let (re, second, _) = world.device.relock();
    let (other_re, other, _) = Device::new(&world.account).relock();

    for relock in [&second, &first, &other] {
        send(&running, relock);
    }
    assert_eq!(waiting(&running), [second.clone(), other.clone()]);
    acts_on(&world, &running, other_re).await;
    send(&running, &second);
    assert_eq!(waiting(&running), [other, second]);
    acts_on(&world, &running, re).await;
    running.stop().await;
}

/// A home takes no relock under a home's id, as no home may change the
/// lock.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_writes_no_relock() {
    let world = World::new(HomeKind::Cloud).await;
    let running = start(&world, true).await;
    let writer = world.home.into();
    let key = world.account.account_key();
    let mut forger = Device::with_signer(&world.account, writer, key);
    send(&running, &forger.relock().1);
    assert_eq!(waiting(&running), []);
    running.stop().await;
}

/// Another device's lock that names a relock, or a later record of its
/// writer, ends the wait for it, as for a relock whose device is lost. None
/// of the device's other edits does.
#[tokio::test(flavor = "multi_thread")]
async fn another_devices_lock_that_names_a_relock_ends_its_wait() {
    use PrivacyChange::{TeeOnly, WarnOnSwitch};

    let mut world = World::new(HomeKind::Cloud).await;
    let running = start(&world, true).await;
    let mut lost = Device::new(&world.account);
    lost.write(&world.backend, Body::Delete { chat: chat_id() });
    let (re, relock, _) = lost.relock();

    let other = RecordRef {
        writer: world.device.writer,
        ..re
    };
    let named = |n| RecordRef { n, ..re };
    send(&running, &relock);
    for (after, change) in [
        (None, TeeOnly(true)),
        (Some(other), TeeOnly(true)),
        (Some(named(re.n - 1)), TeeOnly(true)),
        (Some(re), TeeOnly(false)),
        (Some(re), WarnOnSwitch(true)),
    ] {
        write(&mut world, after, change);
        world.read_by(&running).await;
        assert_eq!(waiting(&running), slice::from_ref(&relock));
        assert_eq!(running.home.log.relocks().1, Some(re));
    }

    let edit = write(&mut world, Some(re), TeeOnly(true));
    world.read_by(&running).await;
    assert_eq!(waiting(&running), []);
    acts_on(&world, &running, edit).await;
    assert!(running.home.log.read(|model| model.privacy().tee_only));

    let (_, later, _) = lost.relock();
    send(&running, &later);
    assert_eq!(waiting(&running), [later]);
    write(&mut world, Some(named(re.n + 2)), TeeOnly(true));
    world.read_by(&running).await;
    assert_eq!(waiting(&running), []);
    running.stop().await;
}

/// A device that lost the relock's record writes its next privacy edit at
/// the same `n`, which ends the wait.
#[tokio::test(flavor = "multi_thread")]
async fn the_devices_own_next_edit_ends_the_wait() {
    let mut world = World::new(HomeKind::Cloud).await;
    let running = start(&world, true).await;
    let (re, relock, _) = world.device.relock();
    send(&running, &relock);
    world.device.forget(1);
    world
        .device
        .write(&world.backend, Body::Delete { chat: chat_id() });
    world.read_by(&running).await;
    assert_eq!(waiting(&running), [relock]);

    let edit = write(&mut world, None, PrivacyChange::NonTeeMemory(false));
    assert_eq!(edit.n, re.n + 1);
    world.read_by(&running).await;
    assert_eq!(waiting(&running), []);
    acts_on(&world, &running, edit).await;
    running.stop().await;
}

/// The home marks its log at a privacy edit. So, killed before anything else
/// would mark it, it halts on a log rolled back to before the edit.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_marks_a_privacy_edit() {
    let mut world = World::new(HomeKind::Cloud).await;
    let running = start(&world, true).await;
    world.prompt_saved(&running).await;
    assert_eq!(slots(&world), [None, None]);
    write(&mut world, None, PrivacyChange::TeeOnly(true));
    world
        .until("the mark", |_| slots(&world)[0].is_some().then_some(()))
        .await;
    drop(running);

    world.backend.truncate(world.backend.log().len() - 1);
    assert_cloud_halts(&world, HomeLog::SHORTER_LOG).await;
}
