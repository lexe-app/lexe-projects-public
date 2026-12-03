//! A home whose account has no credit left waits to start, and starts once
//! it has.

use std::sync::Mutex;

use lexe_bot_core::{api::BotErrorKind, log::HomeKind};
use reqwest::StatusCode;
use tokio::sync::oneshot;

use super::*;
use crate::{
    cli::{Connection, Waiting},
    local,
    start::MachineFiles,
    test_utils::Lines,
};

/// A machine home whose account has no credit left doesn't fail to start:
/// it waits, saying so on its socket as `lexebot status` shows, and starts
/// once the account has credit.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_waits_for_credit() {
    let world = World::new(HomeKind::Machine).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    world.backend.set_no_credit(true);
    let start = Running::start(world.start_config().await, &wiring);
    tokio::pin!(start);

    // Asked once two starts were refused, so it is waiting.
    let asked = async {
        world.backend.wait_refused_starts(2).await;
        Connection::open(&socket).await.err().unwrap()
    };
    let error = tokio::select! {
        started = &mut start => panic!("Started: {:?}", started.err()),
        error = asked => error,
    };
    assert!(error.is::<Waiting>(), "{error:#}");
    assert_eq!(
        error.to_string(),
        "Waiting: the account has no credit left."
    );

    world.backend.set_no_credit(false);
    let running = tokio::time::timeout(PATIENCE, start).await.unwrap();
    let local = Connection::open(&socket).await.unwrap();
    assert_eq!(local.about.home, world.home);
    running.unwrap().stop().await;
}

/// A start that fails for now while the home waits for credit, as when the
/// backend blips, leaves its socket telling each connection that the
/// account has no credit left.
#[tokio::test(flavor = "multi_thread")]
async fn a_blip_in_the_wait_for_credit_changes_no_reply() {
    let (lines, _logging) = Lines::capture();
    let world = World::new(HomeKind::Machine).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    world.backend.set_no_credit(true);
    let start = Running::start(world.start_config().await, &wiring);
    tokio::pin!(start);

    // Asked 20 times once a retry, refused for now, waits within the wait
    // for credit.
    let asked = async {
        world.backend.wait_refused_starts(1).await;
        let status = StatusCode::SERVICE_UNAVAILABLE;
        world.backend.refuse_starts(status, BotErrorKind::Server);
        let blipped = |line: &String| line.ends_with("; trying again");
        while !lines.lines().iter().any(blipped) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut said = Vec::new();
        for _ in 0..20 {
            let error = Connection::open(&socket).await.err().unwrap();
            said.push(error.to_string());
        }
        said
    };
    let said = tokio::select! {
        started = &mut start => panic!("Started: {:?}", started.err()),
        said = tokio::time::timeout(PATIENCE, asked) => said.unwrap(),
    };
    let no_credit = "Waiting: the account has no credit left.";
    assert!(said.iter().all(|said| said == no_credit), "{said:#?}");

    world.backend.let_starts_through();
    world.backend.set_no_credit(false);
    let running = tokio::time::timeout(PATIENCE, start).await.unwrap();
    running.unwrap().stop().await;
}

/// A stop while the home waits for credit ends the wait and the run
/// cleanly: `lexebot logout` finds the daemon by the socket it answers on,
/// and once it has stopped, the socket is gone and its lock free.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_ends_the_wait() {
    let world = World::new(HomeKind::Machine).await;
    let dir = world.dir.path();
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    world.backend.set_no_credit(true);
    let (stop, stopped) = oneshot::channel();
    let run = Running::run(world.start_config().await, &wiring, async {
        stopped.await.unwrap();
        Ok(())
    });

    let stop = Mutex::new(Some(stop));
    let logout = async {
        world.backend.wait_refused_starts(1).await;
        local::stop_daemon(dir, PATIENCE, |pid| {
            assert_eq!(pid, std::process::id());
            stop.lock().unwrap().take().unwrap().send(()).unwrap();
        })
        .await
        .unwrap()
    };
    // `stop_daemon` returns once it takes the lock the daemon held.
    let (ran, _lock) = tokio::join!(run, logout);
    ran.unwrap();
    assert!(!dir.join(MachineFiles::SOCKET).exists());
}
