//! `lexebot login` and `logout` against the fake backend.

use std::{collections::BTreeMap, fs, path::Path};

use lexe_bot_core::{
    api::{HomeConfig, PutHomeRequest},
    ids::AccountNumber,
    log::{Body, Home},
};
use secrecy::{ExposeSecret, SecretString};

use super::*;
use crate::{
    backend::Backend,
    local,
    login::{self, Found, Leaving, Locked, Login, Unfinished},
    start::{self, AnotherRuns, RunLock},
};

const PASSWORD: &str = "correct horse battery staple";

fn options(backend: &FakeBackend) -> Login {
    Login {
        backend_url: backend.url.clone(),
        provider_url: "http://127.0.0.1:1/v1".to_owned(),
        name: "Test machine".to_owned(),
    }
}

/// Login makes this machine a home, as a device of the account: the log
/// names it with the key it made and keeps, the backend routes to it, and it
/// runs. Another login says so and changes nothing. Logout retires it, has
/// the backend forget it, so that it no longer counts against the quota,
/// and leaves nothing behind.
#[tokio::test(flavor = "multi_thread")]
async fn login_makes_a_home_and_logout_unmakes_it() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let password = SecretString::new(PASSWORD.to_owned());
    let options = options(&backend);
    backend.set_home_quota(1);
    let locked = lock(&dir);

    let config = login::login(&locked, &options, account.number, &password)
        .await
        .unwrap();
    assert_eq!(config.account_pk, *account.account_key().public_key());
    let home = config.home;
    let model = test_utils::model(&backend, &account);
    let named = model.home(&home).unwrap().clone();
    assert_eq!(named.home_kind, HomeKind::Machine);
    assert_eq!(named.name, "Test machine");
    assert!(!named.retired);
    let start = Start::machine(&dir, VaultKind::Files).unwrap();
    assert_eq!(start.config, config);
    assert_eq!(named.pk, *start.home_key.public_key());
    let a = account.agent_secret();
    assert_eq!(start.secret.expose_secret(), a.expose_secret());
    let put = PutHomeRequest {
        kind: HomeKind::Machine,
        name: "Test machine".to_owned(),
    };
    assert_eq!(backend.homes(), BTreeMap::from([(home, put)]));

    // Another login waits for this one's lock, then changes nothing.
    let error = Locked::take(&dir, VaultKind::Files).err().unwrap();
    assert!(error.to_string().contains("Another"), "{error}");
    let error = login::login(&locked, &options, account.number, &password)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("already home"), "{error}");
    assert_eq!(start::read_machine_config(&dir).unwrap(), config);
    assert_eq!(backend.log().len(), 1);

    // The home runs.
    let wiring = TestWiring {
        harness: Arc::new(ScriptedHarness::new(Vec::new())),
        computer: Arc::new(MemoryComputer::new(ComputerState::Ready)),
    };
    let running = Running::start(start, &wiring).await.unwrap();
    running.stop().await;

    let leaving = Leaving::read(&locked).await.unwrap();
    assert_eq!(leaving.named.as_ref().unwrap(), &named);
    let retiring = leaving.check(&password).await.unwrap();
    assert!(retiring.retire().await.unwrap());
    retiring.delete().await.unwrap();
    let model = test_utils::model(&backend, &account);
    let retired = model.home(&home).unwrap();
    assert!(retired.retired);
    assert_eq!(retired.name, "Test machine");
    assert!(backend.homes().is_empty());
    login::forget(&locked, &config).unwrap();
    assert!(!dir.exists());

    // Within the quota again.
    let locked = lock(&dir);
    login::login(&locked, &options, account.number, &password)
        .await
        .unwrap();
}

/// Logout retires only a machine home that the log names with this
/// machine's key, whatever `config.json` says. Without the key, it retires
/// nothing, and removes what this machine keeps.
#[tokio::test(flavor = "multi_thread")]
async fn logout_retires_only_this_machine() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let password = SecretString::new(PASSWORD.to_owned());
    let locked = lock(&dir);
    let config =
        login::login(&locked, &options(&backend), account.number, &password)
            .await
            .unwrap();

    // `config.json` changed to name another machine home, or the cloud home.
    let mut device = Device::new(&account);
    let cloud = HomeId::from_rng(&mut SysRng::new());
    let other = HomeId::from_rng(&mut SysRng::new());
    device.add_home(&backend, cloud, HomeKind::Cloud, "Cloud");
    device.add_home(&backend, other, HomeKind::Machine, "Other");
    let records = backend.log().len();
    let path = dir.join(start::MachineFiles::CONFIG);
    for (home, why) in [(other, "another key"), (cloud, "Cloud home")] {
        let changed = HomeConfig {
            home,
            ..config.clone()
        };
        fs::write(&path, serde_json::to_vec(&changed).unwrap()).unwrap();
        let leaving = Leaving::read(&locked).await.unwrap();
        let error = leaving.check(&password).await.err().unwrap();
        assert!(error.to_string().contains(why), "{error}");
    }
    assert_eq!(backend.log().len(), records);
    fs::write(&path, serde_json::to_vec(&config).unwrap()).unwrap();

    // Its secrets gone.
    for name in [start::MachineFiles::SECRET, start::MachineFiles::HOME_KEY] {
        fs::remove_file(dir.join(name)).unwrap();
    }
    let leaving = Leaving::read(&locked).await.unwrap();
    assert!(leaving.kept.is_err());
    let error = leaving.check(&password).await.err().unwrap();
    assert!(error.to_string().contains("can't read"), "{error}");
    leaving.abandon(&locked).unwrap();
    assert!(!dir.exists());
    assert_eq!(backend.log().len(), records);
    assert!(backend.homes().contains_key(&config.home));
}

/// Logout finishes no unfinished login: it retires what the log may name,
/// and removes the rest.
#[tokio::test(flavor = "multi_thread")]
async fn logout_undoes_an_unfinished_login() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let password = SecretString::new(PASSWORD.to_owned());
    let locked = lock(&dir);
    backend.lose_responses(1);
    login::login(&locked, &options(&backend), account.number, &password)
        .await
        .unwrap_err();

    let leaving = Leaving::read(&locked).await.unwrap();
    let home = leaving.config.home;
    let retiring = leaving.check(&password).await.unwrap();
    assert!(retiring.retire().await.unwrap());
    retiring.delete().await.unwrap();
    login::forget(&locked, &leaving.config).unwrap();
    assert!(!dir.exists());
    assert!(backend.homes().is_empty());
    let model = test_utils::model(&backend, &account);
    assert!(model.home(&home).unwrap().retired);
}

/// One `lexebot` runs a home: a second refuses to start, and leaves the
/// first's socket. Logout stops the one that answers on it, and proves
/// that none is left by taking its lock, failing if one won't stop.
#[tokio::test(flavor = "multi_thread")]
async fn logout_stops_the_daemon() {
    let world = World::new(HomeKind::Machine).await;
    let dir = world.dir.path();
    let socket = dir.join(start::MachineFiles::SOCKET);
    let (running, _) = world.start(Vec::new()).await;
    let second = Start::machine(dir, VaultKind::Files).err().unwrap();
    assert!(second.is::<AnotherRuns>(), "{second:#}");
    assert!(tokio::net::UnixStream::connect(&socket).await.is_ok());

    let (stop, stopped) = tokio::sync::oneshot::channel();
    let stop = std::sync::Mutex::new(Some(stop));
    let stopping = tokio::spawn(async move {
        stopped.await.unwrap();
        running.stop().await;
    });
    let lock = local::stop_daemon(dir, PATIENCE, |pid| {
        assert_eq!(pid, std::process::id());
        stop.lock().unwrap().take().unwrap().send(()).unwrap();
    })
    .await
    .unwrap();
    stopping.await.unwrap();
    assert!(!socket.exists());
    assert!(
        Start::machine(dir, VaultKind::Files)
            .err()
            .unwrap()
            .is::<AnotherRuns>()
    );
    drop(lock);

    // One that answers, and won't stop.
    let _daemon = RunLock::try_take(dir).unwrap().unwrap();
    let _listener = tokio::net::UnixListener::bind(&socket).unwrap();
    let patience = Duration::from_millis(300);
    let error = local::stop_daemon(dir, patience, |_| ()).await.err();
    let error = error.unwrap().to_string();
    assert!(error.contains("still runs"), "{error}");
}

/// A login whose append's answer is lost, or that fails at the backend
/// without being refused, keeps what it made, and finishes later without
/// writing its home's record twice, or asking the backend for a home the
/// log names already.
#[tokio::test(flavor = "multi_thread")]
async fn an_unfinished_login_finishes() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    let temp = tempfile::tempdir().unwrap();
    let password = SecretString::new(PASSWORD.to_owned());
    let options = options(&backend);

    for (lost, records) in [(true, 1), (false, 2)] {
        let dir = temp.path().join(format!("state-{lost}"));
        match lost {
            // Taken, and answered as failed.
            true => backend.lose_responses(1),
            // Failed, as a server does.
            false => backend.refuse_appends(1),
        }
        let locked = lock(&dir);
        let error = login::login(&locked, &options, account.number, &password)
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("unfinished"), "{error:#}");
        let Found::Unfinished(unfinished) = login::find(&locked).unwrap()
        else {
            panic!("No unfinished login");
        };
        let home = unfinished.config.home;
        assert!(backend.homes().contains_key(&home));
        // No home starts until the login finishes.
        assert!(Start::machine(&dir, VaultKind::Files).is_err());

        // A resume that finds the home's record in the log is done, whatever
        // the backend would now say of the home.
        if lost {
            backend.refuse_puts(1);
        }
        let config = login::finish(&locked, &unfinished, &password)
            .await
            .unwrap();
        backend.refuse_puts(0);
        assert_eq!(config, unfinished.config);
        assert_eq!(login::find(&locked).unwrap(), Found::Home(config));
        assert_eq!(backend.log().len(), records);
        let model = test_utils::model(&backend, &account);
        let named = model.home(&home).unwrap();
        let start = Start::machine(&dir, VaultKind::Files).unwrap();
        assert_eq!(named.pk, *start.home_key.public_key());
    }
}

/// A login cut short by a crash recovers: a `config.json` that doesn't
/// parse beside the login's record is the login's, which then finishes,
/// and one that hadn't kept its home's secrets yet is undone.
#[tokio::test(flavor = "multi_thread")]
async fn a_login_cut_short_recovers() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let password = SecretString::new(PASSWORD.to_owned());
    let locked = lock(&dir);
    backend.lose_responses(1);
    login::login(&locked, &options(&backend), account.number, &password)
        .await
        .unwrap_err();
    let Found::Unfinished(unfinished) = login::find(&locked).unwrap() else {
        panic!("No unfinished login");
    };

    let config = dir.join(start::MachineFiles::CONFIG);
    fs::write(&config, r#"{"backend_u"#).unwrap();
    let found = login::find(&locked).unwrap();
    assert_eq!(found, Found::Unfinished(unfinished.clone()));
    let finished = login::finish(&locked, &unfinished, &password)
        .await
        .unwrap();
    assert_eq!(login::find(&locked).unwrap(), Found::Home(finished));

    // Its record written, and half its secrets.
    let dir = temp.path().join("cut");
    let locked = lock(&dir);
    let unkept = Unfinished {
        kept: false,
        ..unfinished
    };
    let marker = dir.join(start::MachineFiles::LOGIN);
    fs::write(&marker, serde_json::to_vec(&unkept).unwrap()).unwrap();
    let secret = dir.join(start::MachineFiles::SECRET);
    fs::write(&secret, "00").unwrap();
    assert_eq!(login::find(&locked).unwrap(), Found::Nothing);
    assert!(!secret.exists());
    assert!(!marker.exists());
}

/// A login whose home's record the backend refuses, or whose secrets
/// can't be kept, removes what it made, here and at the backend.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_login_is_undone() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let password = SecretString::new(PASSWORD.to_owned());
    let options = options(&backend);

    backend.reject_appends(1);
    let locked = lock(&dir);
    let error = login::login(&locked, &options, account.number, &password)
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("refused the home"),
        "{error:#}"
    );
    assert!(!dir.exists());
    assert!(backend.homes().is_empty());
    assert!(backend.log().is_empty());

    // The vault's second file fails to write.
    let locked = lock(&dir);
    fs::create_dir(dir.join(start::MachineFiles::HOME_KEY)).unwrap();
    login::login(&locked, &options, account.number, &password)
        .await
        .unwrap_err();
    let left = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name());
    assert_eq!(left.collect::<Vec<_>>(), [start::MachineFiles::HOME_KEY]);
    assert!(backend.homes().is_empty());
    fs::remove_dir_all(&dir).unwrap();

    // Deleting a home the backend lacks is done.
    let client = Backend::new(&backend.url, account.account_key());
    let home = HomeId::from_rng(&mut SysRng::new());
    client.delete_home(home).await.unwrap();

    // So is deleting one from a backend without the route, which keeps it.
    backend.lack_deletes();
    backend.reject_appends(1);
    let locked = lock(&dir);
    let error = login::login(&locked, &options, account.number, &password)
        .await
        .unwrap_err();
    assert!(!format!("{error:#}").contains("may still"), "{error:#}");
    assert!(!dir.exists());
    assert_eq!(backend.homes().len(), 1);
}

/// The state directory `dir`, made and locked as `lexebot login` does.
fn lock(dir: &Path) -> Locked {
    start::create_state_dir(dir).unwrap();
    Locked::take(dir, VaultKind::Files).unwrap()
}

/// A wrong password, an account that doesn't exist, a backend that unlocks
/// another account than the one asked for and one that refuses the home
/// all leave nothing, here or at the backend.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_login_leaves_nothing() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let options = options(&backend);
    let password = SecretString::new(PASSWORD.to_owned());
    let wrong = SecretString::new("wrong horse battery staple".to_owned());
    let nobody = AccountNumber::new(9_876_543_210).unwrap();

    for (number, password) in [(account.number, &wrong), (nobody, &password)] {
        let locked = lock(&dir);
        let error = login::login(&locked, &options, number, password)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "Wrong account number or password");
        assert!(!dir.exists());
    }
    // A backend that hands out another account's seed.
    backend.mix_up_accounts();
    let locked = lock(&dir);
    let error = login::login(&locked, &options, nobody, &password)
        .await
        .unwrap_err();
    let not = format!("not {nobody}");
    assert!(error.to_string().contains(&not), "{error}");
    drop(locked);
    assert!(!dir.exists());

    backend.set_home_quota(0);
    let locked = lock(&dir);
    login::login(&locked, &options, account.number, &password)
        .await
        .unwrap_err();
    assert!(!dir.exists());
    assert!(backend.log().is_empty());
    assert!(backend.homes().is_empty());
}

/// A home stops once the log retires it, as a device's logout does, and
/// doesn't start again.
#[tokio::test(flavor = "multi_thread")]
async fn a_retired_home_stops() {
    let mut world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(Vec::new()).await;
    let home = world.model().home(&world.home).unwrap().clone();
    world.device.write(
        &world.backend,
        Body::Home(Home {
            retired: true,
            ..home
        }),
    );
    tokio::time::timeout(PATIENCE, running.retired())
        .await
        .expect("The home saw its retirement");
    running.stop().await;

    let wiring = TestWiring {
        harness: Arc::new(ScriptedHarness::new(Vec::new())),
        computer: world.computer.clone(),
    };
    let start = Running::start(world.start_config().await, &wiring).await;
    let error = start.err().expect("A retired home doesn't start");
    assert!(error.is::<crate::run::Retired>(), "{error:#}");
}
