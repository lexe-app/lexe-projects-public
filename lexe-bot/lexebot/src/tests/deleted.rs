//! A home whose account is deleted or reset stops asking the backend and ends
//! its run cleanly, and a machine home forgets what it kept for the account.
//! One whose key is refused, unless as a machine's home key the backend
//! doesn't know, forgets nothing, and waits.

use std::{
    collections::BTreeMap, fs, future, path::Path, pin::Pin, time::Instant,
};

use lexe_bot_core::api::BotErrorKind;
use reqwest::StatusCode;
use secrecy::SecretString;
use tokio::sync::oneshot;

use super::*;
use crate::{
    cli::{self, Connection},
    login::{self, Locked, Login, SignInBy},
    run::Unregistered,
    start::MachineFiles,
    test_utils::backend::Route,
};

/// What a machine home keeps for its account, which it forgets.
const FORGOTTEN: [&str; 6] = [
    MachineFiles::KEYS,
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
/// When a test resets the account: November 18, 2026.
pub(super) const RESET_AT: u64 = 1_795_000_000;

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
    until_idle(&world, &mut run, &[Route::Live, Route::Relay]).await;
    for name in FORGOTTEN.iter().chain(&KEPT) {
        assert!(dir.join(name).exists(), "{name}");
    }

    world.backend.delete_account();
    tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
    assert_eq!(world.backend.sign_ins_after_gone(), 0);
    assert_forgotten(dir);
}

/// A machine home whose account was deleted or reset before it starts
/// learns so from its first request, and forgets as it would running.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_forgets_an_account_gone_before_it_starts() {
    for reset in [false, true] {
        let world = World::new(HomeKind::Machine).await;
        let dir = world.dir.path();
        write_others(dir);
        match reset {
            false => world.backend.delete_account(),
            true => world
                .backend
                .reset_account(world.account.reset().keys(), RESET_AT),
        }

        let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
        let start = world.start_config().await;
        Running::run(start, &wiring, future::pending())
            .await
            .unwrap();
        assert_eq!(world.backend.sign_ins_after_gone(), 1, "{reset}");
        assert_forgotten(dir);
    }
}

/// A machine that keeps `A`, waiting past the backend's floor for a device to
/// register its home key, whose account is deleted or reset meanwhile: the
/// backend answers 404 for that key for ever, as it names no account, but
/// refuses the agent key, which the machine signs in with each round too.
/// The machine then forgets as at a start, and ends its run cleanly.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_waiting_for_its_key_learns_its_account_is_gone() {
    for reset in [false, true] {
        let world = World::new(HomeKind::Machine).await;
        let dir = world.dir.path();
        write_others(dir);
        machine_keys::keep_a(&world);
        world.backend.pass_floor(world.home);
        let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
        let run = Running::run(
            world.start_config().await,
            &wiring,
            future::pending(),
        );
        let socket = dir.join(MachineFiles::SOCKET);
        let waiting = format!("Waiting: {Unregistered}.");
        let gone = async {
            while !Connection::open(&socket)
                .await
                .is_err_and(|e| e.to_string() == waiting)
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            match reset {
                false => world.backend.delete_account(),
                true => world
                    .backend
                    .reset_account(world.account.reset().keys(), RESET_AT),
            }
        };
        let (exit, ()) =
            tokio::time::timeout(PATIENCE, async { tokio::join!(run, gone) })
                .await
                .expect("The machine learned its account is gone");
        assert_eq!(exit.unwrap(), Exit::Stopped, "{reset}");
        assert_forgotten(dir);
        assert!(!dir.join(MachineFiles::SECRET).exists(), "{reset}");
    }
}

/// A machine home whose account is reset by email while it runs learns so
/// from its sockets' close, asks the backend nothing more, forgets what it
/// kept for the account as for a deletion, and ends its run cleanly.
/// `lexebot login` with the new password then joins the account as a new
/// home, in the log's new epoch.
#[tokio::test(flavor = "multi_thread")]
async fn a_reset_account_is_joined_as_a_new_home() {
    let world = World::new(HomeKind::Machine).await;
    let dir = world.dir.path();
    write_others(dir);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let run =
        Running::run(world.start_config().await, &wiring, future::pending());
    tokio::pin!(run);
    until_idle(&world, &mut run, &[Route::Live, Route::Relay]).await;

    let appended = world.backend.appended();
    let new = world.account.reset();
    world.backend.reset_account(new.keys(), RESET_AT);
    tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
    assert_eq!(world.backend.sign_ins_after_gone(), 0);
    assert_eq!(world.backend.appended(), appended);
    assert_forgotten(dir);

    let password = "a new password";
    world.backend.set_password(new.password(password));
    let options = Login {
        backend_url: world.backend.url.clone(),
        provider_url: new.provider_url.clone(),
        name: "Test machine".to_owned(),
    };
    let locked = Locked::take(dir, VaultKind::Files).unwrap();
    let by = SignInBy::Number(new.number);
    let password = SecretString::new(password.to_owned());
    let config = login::login(&locked, &options, by, &password)
        .await
        .unwrap();
    assert_ne!(config.home, world.home);
    let records = test_utils::records(&world.backend, &new);
    let epochs = records.iter().map(|record| record.epoch);
    assert_eq!(epochs.collect::<Vec<_>>(), [1]);
    let model = test_utils::model(&world.backend, &new);
    assert!(model.home(&config.home).is_some());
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
        until_idle(&world, &mut run, &[closed, spared]).await;

        world.backend.delete_account_sparing(spared);
        let ran = tokio::time::timeout(PATIENCE, run).await;
        ran.unwrap_or_else(|_| panic!("Not told by {closed:?}"))
            .unwrap();
        assert_eq!(world.backend.sign_ins_after_gone(), 0, "{closed:?}");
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
    until_idle(&world, &mut run, &[Route::Live, Route::Relay]).await;

    world.backend.delete_account();
    tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
    assert_eq!(world.backend.sign_ins_after_gone(), 0);
    assert_eq!(files(world.dir.path()), before);
}

/// `lexebot logout` on a machine whose home hasn't learned that its
/// account was deleted learns it as it reads the log, says so, asks for no
/// password, retires nothing, and removes what lexebot keeps here.
#[tokio::test(flavor = "multi_thread")]
async fn logout_forgets_a_deleted_account() {
    let world = World::new(HomeKind::Machine).await;
    let account = world.account.number;
    let left = format!("Account {account} was deleted");
    logs_out_with_nothing_to_retire(&world, FakeBackend::delete_account, &left)
        .await;
}

/// `lexebot logout` on a machine that a device removed from the account,
/// whose home key the backend then doesn't know, learns it as it reads the
/// log, says so, asks for no password, retires nothing, and removes what
/// lexebot keeps here.
#[tokio::test(flavor = "multi_thread")]
async fn logout_forgets_a_removed_machine() {
    let world = World::new(HomeKind::Machine).await;
    let (account, home) = (world.account.number, world.home);
    let left = format!("Home {home} was removed from account {account}");
    let remove = |backend: &FakeBackend| backend.remove_home(&home);
    logs_out_with_nothing_to_retire(&world, remove, &left).await;
}

/// `lexebot logout` on `world`'s machine home, once it ran and `leave` left
/// it nothing to retire: it says `left`, asks for no password, and removes
/// what lexebot keeps here as a logout does: the home's secrets, paired
/// devices and replica, and its state directory. The command runs in a
/// process of its own, with no input, whose output this reads, as a person
/// would, and whose memory guard can't be undone.
async fn logs_out_with_nothing_to_retire(
    world: &World,
    leave: impl FnOnce(&FakeBackend),
    left: &str,
) {
    let dir = world.dir.path().to_owned();
    let (running, _) = world.start(Vec::new()).await;
    running.stop().await;
    fs::write(dir.join(MachineFiles::PAIRED), "[]").unwrap();
    let home_files = [
        MachineFiles::KEYS,
        MachineFiles::HOME_KEY,
        MachineFiles::PAIRED,
        MachineFiles::REPLICA,
    ];
    for name in home_files {
        assert!(dir.join(name).exists(), "{name}");
    }
    leave(&world.backend);

    // Its own home directory, where it finds no service to remove.
    let user_home = tempfile::tempdir().unwrap();
    let (_, path) = module_path!().split_once("::").unwrap();
    let test = format!("{path}::logout_in_a_process_of_its_own");
    let mut logout =
        std::process::Command::new(std::env::current_exe().unwrap());
    logout
        .args([test.as_str(), "--exact", "--ignored", "--nocapture"])
        .env(LOGOUT_DIR, &dir)
        .env("HOME", user_home.path())
        .env_remove("XDG_CONFIG_HOME");
    let output = tokio::task::spawn_blocking(move || logout.output())
        .await
        .unwrap()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    let home = world.home;
    let said = [
        format!("{left}, which leaves nothing to"),
        "retire; logout removes what lexebot keeps here.".to_owned(),
        format!("Removed what lexebot kept for home {home}."),
    ];
    for line in said {
        assert!(stdout.lines().any(|said| said == line), "{stdout}");
    }
    assert!(!dir.exists());
}

/// Where [`logout_in_a_process_of_its_own`] logs out.
const LOGOUT_DIR: &str = "LEXEBOT_TEST_LOGOUT_DIR";

/// `lexebot logout` on the state directory `LOGOUT_DIR` names, with files
/// for a vault, for [`logs_out_with_nothing_to_retire`].
#[tokio::test(flavor = "multi_thread")]
#[ignore = "logs_out_with_nothing_to_retire runs it in a process of its own"]
async fn logout_in_a_process_of_its_own() {
    let Some(dir) = std::env::var_os(LOGOUT_DIR) else {
        return;
    };
    cli::logout(Path::new(&dir), None, VaultKind::Files)
        .await
        .unwrap();
}

/// A home whose key `/v1/auth` refuses for another reason than not knowing
/// it, as a clock far off, can't tell that from a fault. So it forgets
/// nothing, and rather than exit, for its service to start it again at
/// once, it waits, offering the key ever less often and saying so on its
/// socket, and starts once the key is taken.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_key_waits_and_forgets_nothing() {
    let world = World::new(HomeKind::Machine).await;
    let dir = world.dir.path();
    let socket = dir.join(MachineFiles::SOCKET);
    let refusal = (StatusCode::UNAUTHORIZED, BotErrorKind::Unauthorized);
    world.backend.refuse_sign_ins(refusal.0, refusal.1);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let start = world.start_config().await;
    let (stop, stopped) = oneshot::channel();
    let begun = Instant::now();
    let run = Running::run(start, &wiring, async {
        stopped.await.unwrap();
        Ok(())
    });
    tokio::pin!(run);

    // Three refusals take the first wait and twice that, each cut by up to
    // half at random, so from 15 ms to 30 ms.
    let refused = async {
        world.backend.wait_refused_sign_ins(3).await;
        let elapsed = begun.elapsed();
        (elapsed, Connection::open(&socket).await.err().unwrap())
    };
    let (elapsed, error) = tokio::select! {
        ran = &mut run => panic!("Ran: {:?}", ran.err()),
        refused = refused => refused,
    };
    assert!(elapsed >= Duration::from_millis(15), "{elapsed:?}");
    let waiting = "Waiting: the backend refuses this home's key.";
    assert_eq!(error.to_string(), waiting);

    world.backend.let_sign_ins_through();
    let started = async {
        loop {
            match Connection::open(&socket).await {
                Ok(local) => return local.about.home,
                Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    };
    let home = tokio::select! {
        ran = &mut run => panic!("Ran: {:?}", ran.err()),
        home = tokio::time::timeout(PATIENCE, started) => home.unwrap(),
    };
    assert_eq!(home, world.home);
    stop.send(()).unwrap();
    tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
    let kept = [
        MachineFiles::KEYS,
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

/// Runs `run` until the home holds each of `sockets` open and has made each
/// call of its start, failing if it ends first.
pub(super) async fn until_idle(
    world: &World,
    run: &mut Pin<&mut impl Future<Output = anyhow::Result<Exit>>>,
    sockets: &[Route],
) {
    let home = world.home;
    let is_open = |route: &Route| match route {
        Route::Live => world.backend.calls(Route::Live) > 0,
        Route::Relay => world.backend.relay_connected(&home),
        Route::Read => unreachable!("Not a socket"),
    };
    // A home saves its opening prompt, and a cloud home also leaves its
    // alarm and reads its vault.
    let started = || {
        let cloud = matches!(world.kind, HomeKind::Cloud);
        let cloud_started = world.backend.alarm(&home).is_some()
            && world.backend.vault_reads() > 0;
        world.model().prompt(&home).is_some() && (!cloud || cloud_started)
    };
    let idle = async {
        while !(sockets.iter().all(is_open) && started()) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        ran = run.as_mut() => panic!("Ran: {:?}", ran.err()),
        waited = tokio::time::timeout(PATIENCE, idle) => waited.unwrap(),
    }
}
