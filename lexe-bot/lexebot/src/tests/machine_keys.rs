//! A machine home's keys. A machine that keeps `A`, as one logged in before
//! machines signed in with their home key, runs on the agent key until the
//! backend knows its home key, then keeps the keys `A` derives in its
//! place. One past the backend's floor waits for its key, saying why.

use std::{fs, time::Instant};

use lexe_bot_core::api::BotErrorKind;
use lexe_crypto::ed25519;
use lexe_hex::hex;
use reqwest::StatusCode;
use secrecy::ExposeSecret;
use tokio::sync::oneshot;

use super::*;
use crate::{
    cli::Connection,
    login::{Leaving, Locked},
    run::Unregistered,
    secrets::Secrets,
    start::MachineFiles,
    test_utils::Lines,
    vault::{Kept, OldSecret, Vault},
};

/// Once a device registered its home key, a machine that keeps `A` signs in
/// with it, and keeps the keys `A` derives in place of `A`, which the
/// running home then holds nowhere, not even to scrub it. Nothing it logs
/// shows a secret it holds.
#[tokio::test]
async fn an_old_machine_moves_to_its_keys() {
    let (lines, _logging) = Lines::capture();
    let world = World::new(HomeKind::Machine).await;
    keep_a(&world);
    world.backend.register_home_key(world.home, home_pk(&world));
    let (running, _) = world.start(Vec::new()).await;
    let a = world.account.agent_secret();
    let agent_key = a.derive_agent_key_pair();
    for secret in [a.expose_secret(), agent_key.secret_key()] {
        let secret = hex::encode(secret);
        assert_eq!(running.home.secrets.scrub(&secret), secret);
    }
    let home_key = world.account.home_key(&world.home, HomeKind::Machine);
    let home_key = hex::encode(home_key.expose_secret());
    assert_eq!(running.home.secrets.scrub(&home_key), Secrets::MARKER);
    running.stop().await;

    assert!(world.backend.home_sign_ins(&world.home) > 0);
    assert!(keeps_keys(&world));
    assert!(!world.dir.path().join(MachineFiles::SECRET).exists());
    let logged = lines.lines().join("\n");
    for secret in held(&world) {
        assert!(!logged.contains(&secret), "A secret in the log: {logged}");
    }
}

/// A machine that keeps `A`, whose home key the backend doesn't know yet,
/// as before a device registers it, runs on the agent key and keeps `A`.
/// It tries its key again at its next start.
#[tokio::test]
async fn an_old_machine_runs_on_its_agent_key_until_its_key_is_known() {
    let world = World::new(HomeKind::Machine).await;
    keep_a(&world);
    let (running, _) = world.start(Vec::new()).await;
    running.stop().await;
    assert_eq!(world.backend.home_sign_ins(&world.home), 0);
    assert!(world.dir.path().join(MachineFiles::SECRET).exists());
    assert!(!world.dir.path().join(MachineFiles::KEYS).exists());

    world.backend.register_home_key(world.home, home_pk(&world));
    let (running, _) = world.start(Vec::new()).await;
    running.stop().await;
    assert!(keeps_keys(&world));
}

/// Once the backend's floor passed, the agent key no longer acts for a
/// machine without a key, which then doesn't start: it says to open
/// lexe.bot. `lexebot run` waits so, saying it on its socket, and starts
/// on its key once a device registered it.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_machine_past_the_floor_waits_for_its_key() {
    let world = World::new(HomeKind::Machine).await;
    keep_a(&world);
    world.backend.pass_floor(world.home);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let start = Running::start(world.start_config().await, &wiring).await;
    let error = start.err().expect("Started past the floor");
    assert!(error.is::<Unregistered>(), "{error:#}");
    let why = "Open lexe.bot on your phone or in a browser once, signed in, \
               to finish this computer's update";
    assert_eq!(error.to_string(), why);

    let (stop, stopped) = oneshot::channel::<()>();
    let run = Running::run(world.start_config().await, &wiring, async {
        let _ = stopped.await;
        Ok(())
    });
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let check = async {
        let waiting = loop {
            match Connection::open(&socket).await {
                Err(e) if e.to_string().starts_with("Waiting") => break e,
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        };
        assert_eq!(waiting.to_string(), format!("Waiting: {why}."));
        assert!(!keeps_keys(&world));

        world.backend.register_home_key(world.home, home_pk(&world));
        while !keeps_keys(&world) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        stop.send(()).unwrap();
    };
    let (exit, ()) =
        tokio::time::timeout(PATIENCE, async { tokio::join!(run, check) })
            .await
            .expect("The machine moved to its key");
    assert_eq!(exit.unwrap(), Exit::Stopped);
    assert!(world.backend.home_sign_ins(&world.home) > 0);
}

/// A machine that keeps `A`, running on the agent key, whose floor passes,
/// as the backend restarts, has a device register its home key meanwhile:
/// once the agent key is refused at its relay, it starts again on its home
/// key, keeping the keys `A` derives in its place.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_machine_moves_to_its_key_once_the_floor_passes() {
    past_the_floor_while_running(true).await;
}

/// A machine that keeps `A`, running on the agent key, whose floor passes,
/// as the backend restarts, with its home key still unknown: once the
/// agent key is refused at its relay, it offers its home key again, and
/// waits, saying to open lexe.bot, until a device registers it.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_machine_waits_for_its_key_once_the_floor_passes() {
    past_the_floor_while_running(false).await;
}

/// A machine that keeps `A` runs on the agent key, then its floor passes,
/// as the backend restarts, with its home key registered meanwhile if
/// `registered`, else only once it waits for it. It ends on its home key.
async fn past_the_floor_while_running(registered: bool) {
    let world = World::new(HomeKind::Machine).await;
    keep_a(&world);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let (stop, stopped) = oneshot::channel::<()>();
    let run = Running::run(world.start_config().await, &wiring, async {
        let _ = stopped.await;
        Ok(())
    });
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let check = async {
        while Connection::open(&socket).await.is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!keeps_keys(&world));

        if registered {
            world.backend.register_home_key(world.home, home_pk(&world));
        }
        world.backend.pass_floor(world.home);
        world.backend.restart();
        if !registered {
            let waiting = loop {
                match Connection::open(&socket).await {
                    Err(e) if e.to_string().starts_with("Waiting") => break e,
                    _ => tokio::time::sleep(Duration::from_millis(10)).await,
                }
            };
            let why = Unregistered.to_string();
            assert_eq!(waiting.to_string(), format!("Waiting: {why}."));
            assert!(!keeps_keys(&world));
            world.backend.register_home_key(world.home, home_pk(&world));
        }
        while !keeps_keys(&world) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        stop.send(()).unwrap();
    };
    let (exit, ()) =
        tokio::time::timeout(PATIENCE, async { tokio::join!(run, check) })
            .await
            .expect("The machine moved to its key");
    assert_eq!(exit.unwrap(), Exit::Stopped);
    assert!(world.backend.home_sign_ins(&world.home) > 0);
    assert!(!world.dir.path().join(MachineFiles::SECRET).exists());
}

/// A machine that keeps `A`, running on the agent key below the floor,
/// offers its home key again every [`Running::KEY_CHECK`], saying nothing
/// above debug while the backend doesn't know it. Once a device registered
/// it, the machine starts again on it, keeping the keys `A` derives in its
/// place.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_machine_offers_its_key_while_it_runs() {
    let (lines, _logging) = Lines::capture();
    let world = World::new(HomeKind::Machine).await;
    keep_a(&world);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let (stop, stopped) = oneshot::channel::<()>();
    let run = Running::run(world.start_config().await, &wiring, async {
        let _ = stopped.await;
        Ok(())
    });
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let check = async {
        while Connection::open(&socket).await.is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let before = lines.lines().len();
        // The start's offer, then the first check's.
        while world.backend.unknown_key_sign_ins() < 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let said = lines.lines()[before..].join("\n");
        assert!(!said.contains("home key"), "{said}");
        assert!(!keeps_keys(&world));

        world.backend.register_home_key(world.home, home_pk(&world));
        while !keeps_keys(&world) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        stop.send(()).unwrap();
    };
    // Two checks pass: the one the backend doesn't know the key at, and
    // the one it takes it at.
    let patience = PATIENCE + 2 * Running::KEY_CHECK;
    let (exit, ()) =
        tokio::time::timeout(patience, async { tokio::join!(run, check) })
            .await
            .expect("The machine moved to its key");
    assert_eq!(exit.unwrap(), Exit::Stopped);
    assert!(!world.dir.path().join(MachineFiles::SECRET).exists());
}

/// A machine that keeps `A`, whose start couldn't ask the backend about its
/// home key, says so, runs on the agent key, and asks again soon, not an
/// [`Running::KEY_CHECK`] later: once a device registered the key, the
/// machine keeps the keys `A` derives in its place.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_machine_that_couldnt_ask_asks_again_soon() {
    let (lines, _logging) = Lines::capture();
    let world = World::new(HomeKind::Machine).await;
    keep_a(&world);
    world
        .backend
        .refuse_sign_ins(StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let (stop, stopped) = oneshot::channel::<()>();
    let run = Running::run(world.start_config().await, &wiring, async {
        let _ = stopped.await;
        Ok(())
    });
    let check = async {
        // The home key's offer, then the agent key's first sign-in.
        world.backend.wait_refused_sign_ins(2).await;
        world.backend.register_home_key(world.home, home_pk(&world));
        world.backend.let_sign_ins_through();
        let registered = Instant::now();
        while !keeps_keys(&world) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(registered.elapsed() < Running::KEY_CHECK);
        stop.send(()).unwrap();
    };
    let (exit, ()) =
        tokio::time::timeout(PATIENCE, async { tokio::join!(run, check) })
            .await
            .expect("The machine moved to its key");
    assert_eq!(exit.unwrap(), Exit::Stopped);
    assert!(!world.dir.path().join(MachineFiles::SECRET).exists());
    // It ran on the agent key, and its running offer, not a start, found
    // the key taken.
    let logged = lines.lines();
    for said in [
        "Couldn't ask the backend whether it takes this machine's home key",
        "The backend takes this machine's home key now",
    ] {
        assert!(logged.iter().any(|line| line.contains(said)), "{logged:?}");
    }
}

/// A crash between an upgrade's write of the keys and its removal of `A`
/// leaves both: the next start runs on the keys and removes `A`. An `A`
/// that can't be removed is said at `error`, and the home starts anyway.
#[tokio::test]
async fn a_machine_removes_an_a_left_beside_its_keys() {
    let (lines, _logging) = Lines::capture();
    let world = World::new(HomeKind::Machine).await;
    let secret = world.dir.path().join(MachineFiles::SECRET);
    let a = hex::encode(world.account.agent_secret().expose_secret());
    fs::write(&secret, &a).unwrap();
    let (running, _) = world.start(Vec::new()).await;
    running.stop().await;
    assert!(!secret.exists());
    assert!(world.backend.home_sign_ins(&world.home) > 0);

    // `remove_file` can't remove a directory.
    fs::create_dir(&secret).unwrap();
    let (running, _) = world.start(Vec::new()).await;
    running.stop().await;
    assert!(secret.exists());
    let vault = Vault::of(VaultKind::Files, world.dir.path(), world.home);
    assert_eq!(vault.old_secret(), Some(secret.clone()));
    let said = OldSecret(secret).to_string();
    let logged = lines.lines();
    let error = logged.iter().find(|line| line.contains(&said));
    assert!(
        error.is_some_and(|line| line.contains("ERROR")),
        "{logged:?}"
    );
}

/// Only the backend's 404 `NotFound` to a machine's home key, as `logout`
/// reads the log, says that the machine was removed from the account. Any
/// other refusal, as a fault's, leaves logout to ask for the password, as
/// does a machine that keeps `A`, whose home key no device has registered.
#[tokio::test(flavor = "multi_thread")]
async fn only_an_unknown_home_key_says_a_machine_was_removed() {
    let world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(Vec::new()).await;
    running.stop().await;
    let removed = || async {
        let locked = Locked::take(world.dir.path(), VaultKind::Files).unwrap();
        let leaving = Leaving::read(&locked).await.unwrap();
        assert!(leaving.gone.is_none());
        leaving.removed
    };

    assert!(!removed().await);
    let faults = [
        (StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server),
        (StatusCode::NOT_FOUND, BotErrorKind::General),
        (StatusCode::UNAUTHORIZED, BotErrorKind::Unauthorized),
    ];
    for (status, kind) in faults {
        world.backend.refuse_sign_ins(status, kind);
        assert!(!removed().await, "{status}");
    }
    let unknown = (StatusCode::NOT_FOUND, BotErrorKind::NotFound);
    world.backend.refuse_sign_ins(unknown.0, unknown.1);
    assert!(removed().await);
    world.backend.let_sign_ins_through();

    keep_a(&world);
    assert!(!removed().await);
    world.backend.refuse_sign_ins(unknown.0, unknown.1);
    assert!(!removed().await);
}

/// The cloud home starts as before: on the agent key, with no home key of
/// its own registered.
#[tokio::test]
async fn the_cloud_home_starts_on_the_agent_key() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    running.stop().await;
    assert_eq!(world.backend.home_sign_ins(&world.home), 0);
    assert_eq!(world.backend.home_key(&world.home), None);
}

/// Leaves `world`'s machine home as a machine logged in before machines
/// signed in with their home key: its vault keeps `A`, and the backend
/// knows its home key as no home's.
pub(super) fn keep_a(world: &World) {
    let dir = world.dir.path();
    fs::remove_file(dir.join(MachineFiles::KEYS)).unwrap();
    world
        .account
        .write_old_state_dir(dir, &world.backend.url, world.home);
    world.backend.unregister_home_key(&world.home);
    assert_eq!(world.backend.home_key(&world.home), None);
}

fn home_pk(world: &World) -> ed25519::PublicKey {
    let home_key = world.account.home_key(&world.home, HomeKind::Machine);
    *home_key.public_key()
}

/// Whether `world`'s machine keeps the keys `A` derives, and not `A`.
fn keeps_keys(world: &World) -> bool {
    let vault = Vault::of(VaultKind::Files, world.dir.path(), world.home);
    let a = world.account.agent_secret();
    let keys = Kept::Keys {
        keys: a.derive_machine_keys(&world.home),
        home_key: world.account.home_key(&world.home, HomeKind::Machine),
    };
    vault
        .load_unchecked()
        .is_ok_and(|kept| kept.same_keys(&keys))
}

/// The secrets `world`'s machine holds, or held, in hex.
fn held(world: &World) -> Vec<String> {
    let a = world.account.agent_secret();
    let keys = a.derive_machine_keys(&world.home);
    let home_key = world.account.home_key(&world.home, HomeKind::Machine);
    let secrets = [
        *a.expose_secret(),
        *a.derive_agent_key_pair().secret_key(),
        *home_key.expose_secret(),
        *keys.log_key.expose_secret(),
        *keys.session_psk.expose_secret(),
        *keys.cache_secret.expose_secret(),
    ];
    secrets.iter().map(|secret| hex::encode(secret)).collect()
}
