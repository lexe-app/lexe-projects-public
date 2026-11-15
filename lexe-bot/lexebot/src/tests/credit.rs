//! A home whose account has no credit left waits to start, and starts once
//! it has.

use std::sync::Mutex;

use lexe_bot_core::log::HomeKind;
use tokio::sync::oneshot;

use super::*;
use crate::{
    cli::{Connection, Waiting},
    local,
    start::MachineFiles,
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
