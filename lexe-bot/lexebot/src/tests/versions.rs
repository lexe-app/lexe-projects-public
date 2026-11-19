//! A home names its lexebot to the backend, and one the backend says is too
//! old waits, running nothing, until the backend takes it.

use std::{collections::BTreeSet, future, path::Path, pin::Pin};

use lexe_bot_core::version;

use super::*;
use crate::{
    backend::Backend,
    cli::{Connection, Waiting},
    local::About,
    start::MachineFiles,
    test_utils::backend::Route,
};

/// Each request, and each of the home's sockets, says what lexebot it is.
#[tokio::test(flavor = "multi_thread")]
async fn names_itself_to_the_backend() {
    let world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(Vec::new()).await;
    let home = world.home;
    let open = |_: &Model| {
        let live = world.backend.calls(Route::Live) > 0;
        (live && world.backend.relay_connected(&home)).then_some(())
    };
    world.until("both sockets", open).await;

    let this = Some(Backend::software().to_string());
    assert_eq!(world.backend.clients(), BTreeSet::from([this]));
    running.stop().await;
}

/// A running home that the backend says is too old, as its live socket
/// closes, stops but stays up. It runs no turn, a machine home says why on
/// its socket, as `lexebot status` shows, and it asks `home/start` again
/// after each wait. Once the backend takes it, it runs again.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_told_to_update_waits_until_taken() {
    for kind in [HomeKind::Machine, HomeKind::Cloud] {
        let mut world = World::new(kind).await;
        let socket = world.dir.path().join(MachineFiles::SOCKET);
        let harness = ScriptedHarness::new(vec![vec![say("Hello")]]);
        let wiring = world.wiring(Arc::new(harness));
        let start = world.start_config().await;
        let run = Running::run(start, &wiring, future::pending());
        tokio::pin!(run);
        let running = async {
            while world.backend.calls(Route::Live) == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        before_end(&mut run, running).await;
        if kind == HomeKind::Machine {
            let about = before_end(&mut run, about(&socket)).await;
            assert_eq!(about.version.as_deref(), Some(version::VERSION));
        }

        // Refused once it starts again, then after a wait.
        world.backend.set_outdated(true);
        before_end(&mut run, world.backend.wait_refused_starts(2)).await;
        if kind == HomeKind::Machine {
            let open = Connection::open(&socket);
            let error = before_end(&mut run, open).await.err().unwrap();
            assert!(error.is::<Waiting>(), "{error:#}");
            assert_eq!(
                error.to_string(),
                "Waiting: This lexebot is too old for lexe.bot: update it."
            );
        }
        let chat = ChatId::from_rng(&mut SysRng::new());
        let re = world.new_chat(chat, "Hi");
        before_end(&mut run, world.backend.wait_refused_starts(4)).await;
        let pending = world.model().pending(&world.home).any(|p| p.re == re);
        assert!(pending, "{kind:?}");

        world.backend.set_outdated(false);
        before_end(&mut run, world.answered(re)).await;
    }
}

/// `future`'s output, unless `run` ends first or it takes too long.
async fn before_end<T>(
    run: &mut Pin<&mut impl Future<Output = anyhow::Result<()>>>,
    future: impl Future<Output = T>,
) -> T {
    tokio::select! {
        ran = run.as_mut() => panic!("Ran: {:?}", ran.err()),
        done = tokio::time::timeout(PATIENCE, future) => done.unwrap(),
    }
}

/// The home's [`About`], once it runs and answers on `socket`.
async fn about(socket: &Path) -> About {
    loop {
        match Connection::open(socket).await {
            Ok(conn) => return conn.about,
            Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
        }
    }
}
