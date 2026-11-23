//! A home names its lexebot to the backend, and one the backend says is too
//! old waits, running nothing, until the backend takes it.

use std::{collections::BTreeSet, fs, future, path::Path};

use lexe_bot_core::log::model::DropCause;

use super::*;
use crate::{
    backend::Backend,
    cli::{Connection, Waiting},
    local::About,
    release,
    start::MachineFiles,
    test_utils::backend::{Epochs, Route},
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
            let version = release::VERSION.as_str();
            assert_eq!(about.version.as_deref(), Some(version));
        }

        // Refused once it starts again, then after a wait.
        world.backend.set_outdated(true);
        before_end(&mut run, world.backend.wait_refused_starts(2)).await;
        if kind == HomeKind::Machine {
            let open = Connection::open(&socket);
            let error = before_end(&mut run, open).await.err().unwrap();
            assert!(error.is::<Waiting>(), "{error:#}");
            let why = "Waiting: This lexebot is too old for lexe.bot: run \
                       `lexebot update`.";
            assert_eq!(error.to_string(), why);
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

/// Where a home meets a log of another epoch.
#[derive(Copy, Clone, Debug)]
enum Met {
    /// The live socket's first frame.
    Live,
    /// A read's field.
    Read,
    /// An append refused with `WrongEpoch`.
    Append,
}

/// A home that meets a log of another epoch, as a later release leaves one
/// when it resets the account's data, stops for good, wherever it meets
/// it: it reads and writes nothing more, keeps its replica byte for byte,
/// says why on its socket, and stays up.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_meeting_another_epoch_stops_but_stays_up() {
    for met in [Met::Live, Met::Read, Met::Append] {
        let mut world = World::new(HomeKind::Machine).await;
        let replica = world.dir.path().join(MachineFiles::REPLICA);
        let socket = world.dir.path().join(MachineFiles::SOCKET);
        let (running, _) = world.start(vec![vec![say("Hello")]]).await;
        let re = world.new_chat(chat_id(), "Hi");
        world.answered(re).await;
        running.stop().await;
        let before = fs::read(&replica).unwrap();

        let reset = match met {
            Met::Live => Epochs {
                live: 1,
                ..Epochs::default()
            },
            Met::Read => Epochs {
                read: 1,
                ..Epochs::default()
            },
            Met::Append => Epochs {
                append: 1,
                ..Epochs::default()
            },
        };
        let lives = world.backend.calls(Route::Live);
        if !matches!(met, Met::Append) {
            world.backend.set_epochs(reset);
        }
        let harness = ScriptedHarness::new(vec![vec![say("Never")]]);
        let wiring = world.wiring(Arc::new(harness));
        let start = world.start_config().await;
        let run = Running::run(start, &wiring, future::pending());
        tokio::pin!(run);
        // Running, it finds its next append refused.
        if let Met::Append = met {
            let running = async {
                while world.backend.calls(Route::Live) == lives {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            before_end(&mut run, running).await;
            world.backend.set_epochs(reset);
            world.new_chat(chat_id(), "Again");
        }

        let waiting = async {
            loop {
                match Connection::open(&socket).await {
                    Err(error) if error.is::<Waiting>() =>
                        return error.to_string(),
                    _ => tokio::time::sleep(Duration::from_millis(10)).await,
                }
            }
        };
        let why = "Waiting: This account was reset by a newer lexe.bot than \
                   this lexebot knows: run `lexebot update`.";
        assert_eq!(before_end(&mut run, waiting).await, why, "{met:?}");
        let kept = fs::read(&replica).unwrap();
        if !matches!(met, Met::Append) {
            assert_eq!(kept, before, "{met:?}");
        }

        // What comes to the log after is never read.
        let logged = world.backend.log().len();
        world.new_chat(chat_id(), "Still there?");
        let wait = tokio::time::sleep(Duration::from_millis(300));
        before_end(&mut run, wait).await;
        assert_eq!(fs::read(&replica).unwrap(), kept, "{met:?}");
        assert_eq!(world.backend.log().len(), logged + 1, "{met:?}");
    }
}

/// A home whose replica is empty, as on its first start, takes the epoch of
/// the log it first reads: it writes in it, and drops a record of another
/// though a device signed it. A machine home stamps its replica with it,
/// and holds it after a restart.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_replica_takes_the_epoch_it_reads() {
    for kind in [HomeKind::Machine, HomeKind::Cloud] {
        let mut world = World::of_epoch(kind, 3).await;
        let replica = world.dir.path().join(MachineFiles::REPLICA);
        for start in ["first", "again"] {
            let (running, _) = world.start(vec![vec![say("Hello")]]).await;
            let re = world.new_chat(chat_id(), "Hi");
            world.answered(re).await;
            if kind == HomeKind::Machine {
                let stamp = fs::read(&replica).unwrap();
                assert_eq!(stamp[52..56], 3u32.to_be_bytes(), "{start}");
            }

            world.device.epoch = 4;
            world.new_chat(chat_id(), "Of another epoch");
            world.device.epoch = 3;
            let seq = world.backend.log().len() as u64;
            let log = &running.home.log;
            let dropped = |_: &Model| {
                let last =
                    log.read(|model| model.dropped().last.back().copied());
                (last == Some((seq, DropCause::Epoch))).then_some(())
            };
            world.until("the record dropped", dropped).await;
            running.stop().await;
        }
        assert_eq!(world.model().dropped().count, 2, "{kind:?}");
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
