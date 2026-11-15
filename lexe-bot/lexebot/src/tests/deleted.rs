//! A home whose account is deleted stops asking the backend and ends its run
//! cleanly, and a machine home forgets what it kept for the account.

use std::{collections::BTreeMap, fs, future, path::Path, pin::Pin};

use super::*;
use crate::{
    backend,
    login::{Leaving, Locked},
    start::MachineFiles,
    test_utils::backend::Route,
};

/// What a machine home keeps for its account, which it forgets.
const FORGOTTEN: [&str; 6] = [
    MachineFiles::SECRET,
    MachineFiles::HOME_KEY,
    MachineFiles::CONFIG,
    MachineFiles::PAIRED,
    MachineFiles::REPLICA,
    MachineFiles::SOCKET,
];
/// What the machine's service keeps, which outlives the home.
const KEPT: [&str; 3] = [
    MachineFiles::SERVICE,
    MachineFiles::LOG,
    MachineFiles::RUN_LOCK,
];

/// A machine home whose account is deleted while it runs learns so from its
/// sockets' close, asks the backend nothing more, forgets what it kept for
/// the account and ends its run cleanly, so that its service doesn't start
/// it again. What the service keeps stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_running_home_forgets_its_deleted_account() {
    let world = World::new(HomeKind::Machine).await;
    let dir = world.dir.path();
    write_others(dir);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let run =
        Running::run(world.start_config().await, &wiring, future::pending());
    tokio::pin!(run);
    until_open(&world, &mut run, &[Route::Live, Route::Relay]).await;
    for name in FORGOTTEN.iter().chain(&KEPT) {
        assert!(dir.join(name).exists(), "{name}");
    }

    world.backend.delete_account();
    tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
    assert_eq!(world.backend.requests_after_deletion(), 0);
    assert_forgotten(dir);
}

/// A machine home whose account was deleted before it starts learns so
/// from its first request, and forgets as it would running.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_forgets_an_account_deleted_before_it_starts() {
    let world = World::new(HomeKind::Machine).await;
    let dir = world.dir.path();
    write_others(dir);
    world.backend.delete_account();

    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let start = world.start_config().await;
    Running::run(start, &wiring, future::pending())
        .await
        .unwrap();
    assert_eq!(world.backend.requests_after_deletion(), 1);
    assert_forgotten(dir);
}

/// Either socket's close alone tells a running home that its account was
/// deleted, and the home asks the backend nothing more.
#[tokio::test(flavor = "multi_thread")]
async fn either_close_tells_the_home() {
    for (closed, spared) in
        [(Route::Live, Route::Relay), (Route::Relay, Route::Live)]
    {
        let world = World::new(HomeKind::Machine).await;
        write_others(world.dir.path());
        let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
        let start = world.start_config().await;
        let run = Running::run(start, &wiring, future::pending());
        tokio::pin!(run);
        until_open(&world, &mut run, &[closed, spared]).await;

        world.backend.delete_account_sparing(spared);
        let ran = tokio::time::timeout(PATIENCE, run).await;
        ran.unwrap_or_else(|_| panic!("Not told by {closed:?}"))
            .unwrap();
        assert_eq!(world.backend.requests_after_deletion(), 0, "{closed:?}");
        assert_forgotten(world.dir.path());
    }
}

/// A cloud home whose account is deleted ends its run cleanly too, and
/// forgets nothing: its credentials are its host's.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_forgets_nothing() {
    let world = World::new(HomeKind::Cloud).await;
    let before = files(world.dir.path());
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let run =
        Running::run(world.start_config().await, &wiring, future::pending());
    tokio::pin!(run);
    until_open(&world, &mut run, &[Route::Live, Route::Relay]).await;

    world.backend.delete_account();
    tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
    assert_eq!(world.backend.requests_after_deletion(), 0);
    assert_eq!(files(world.dir.path()), before);
}

/// Logout learns that the account was deleted as it reads the log with the
/// agent key, which leaves nothing to retire.
#[tokio::test(flavor = "multi_thread")]
async fn logout_learns_the_account_was_deleted() {
    let world = World::new(HomeKind::Machine).await;
    let locked = Locked::take(world.dir.path(), VaultKind::Files).unwrap();
    let leaving = Leaving::read(&locked).await.unwrap();
    assert!(!leaving.deleted);

    world.backend.delete_account();
    let leaving = Leaving::read(&locked).await.unwrap();
    assert!(leaving.deleted);
}

/// A key that `/v1/auth` refuses as one no account has, as a deleted
/// account's once its keys are dropped, can't be told from a fault, so the
/// home forgets nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_key_forgets_nothing() {
    let world = World::new(HomeKind::Machine).await;
    let dir = world.dir.path();
    world.backend.refuse_keys();

    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let start = world.start_config().await;
    let error = Running::run(start, &wiring, future::pending())
        .await
        .unwrap_err();
    assert!(!backend::says_deleted(&error), "{error:#}");
    let kept = [
        MachineFiles::SECRET,
        MachineFiles::HOME_KEY,
        MachineFiles::CONFIG,
    ];
    for name in kept {
        assert!(dir.join(name).exists(), "{name}");
    }
}

/// Writes what a paired device and the machine's service leave in `dir`.
fn write_others(dir: &Path) {
    fs::write(dir.join(MachineFiles::PAIRED), "[]").unwrap();
    fs::write(dir.join(MachineFiles::SERVICE), "lexebot\n").unwrap();
    fs::write(dir.join(MachineFiles::LOG), "").unwrap();
}

/// Asserts that the home in `dir` forgot what it kept for its account, and
/// that what its service keeps stays.
fn assert_forgotten(dir: &Path) {
    for name in FORGOTTEN {
        assert!(!dir.join(name).exists(), "{name}");
    }
    for name in KEPT {
        assert!(dir.join(name).exists(), "{name}");
    }
}

/// Each file in `dir`, by name, with what it holds.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            (name, fs::read(entry.path()).unwrap())
        })
        .collect()
}

/// Runs `run` until the home holds each of `sockets` open, failing if it
/// ends first.
async fn until_open(
    world: &World,
    run: &mut Pin<&mut impl Future<Output = anyhow::Result<()>>>,
    sockets: &[Route],
) {
    let is_open = |route: &Route| match route {
        Route::Live => world.backend.calls(Route::Live) > 0,
        Route::Relay => world.backend.relay_connected(&world.home),
        Route::Read => unreachable!("Not a socket"),
    };
    let open = async {
        while !sockets.iter().all(is_open) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        ran = run.as_mut() => panic!("Ran: {:?}", ran.err()),
        opened = tokio::time::timeout(PATIENCE, open) => opened.unwrap(),
    }
}
