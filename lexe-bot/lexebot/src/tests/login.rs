//! `lexebot login` and `logout` against the fake backend.

use std::{collections::BTreeMap, fs, future, path::Path};

use lexe_bot_core::{
    api::{HomeConfig, PutHomeRequest},
    ids::AccountNumber,
    log::{Body, Home},
};
use lexe_crypto::ed25519;
use secrecy::SecretString;
use serde_json::json;

use super::*;
use crate::{
    backend::Backend,
    cli::Connection,
    local,
    login::{
        self, CodeAsk, Found, Leaving, Locked, Login, SignInBy, Unfinished,
    },
    run::{Removed, Retired},
    start::{self, AnotherRuns, Credentials, MachineConfig, RunLock},
    test_utils::backend::{Epochs, Password},
    vault::{Changed, Kept},
};

const PASSWORD: &str = "correct horse battery staple";
/// An address that signs in to the account: its `+` must survive a URL.
const EMAIL: &str = "a+b@example.com";
/// A code no mail carries.
const WRONG_CODE: &str = "WRONG000";

fn options(backend: &FakeBackend) -> Login {
    Login {
        backend_url: backend.url.clone(),
        provider_url: "http://127.0.0.1:1/v1".to_owned(),
        name: "Test machine".to_owned(),
    }
}

/// Login makes this machine a home, as a device of the account: the log
/// names it with the key it made and keeps, which the backend knows, the
/// backend routes to it, and it runs. It keeps the home's keys, and not `A`.
/// Another login says so and changes nothing. Logout retires it, has
/// the backend forget it, so that it no longer counts against the quota,
/// and leaves nothing behind. By number, nothing asks for a mailed code.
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

    let config = login::login(
        &locked,
        &options,
        SignInBy::Number(account.number),
        &password,
    )
    .await
    .unwrap();
    assert_eq!(config.account_pk, *account.account_key().public_key());
    let home = config.home;
    let model = test_utils::model(&backend, &account);
    let named = model.home(&home).unwrap().clone();
    assert_eq!(*named.home_kind, HomeKind::Machine);
    assert_eq!(named.name, "Test machine");
    assert!(!named.retired);
    let start = Start::machine(&dir, VaultKind::Files).unwrap();
    assert_eq!(start.config, config);
    let home_key = start.credentials.home_key(&home);
    assert_eq!(named.pk, *home_key.public_key());
    let Credentials::Machine(kept) = &start.credentials else {
        panic!("Not a machine's credentials");
    };
    let keys = Kept::Keys {
        keys: account.agent_secret().derive_machine_keys(&home),
        home_key,
    };
    assert!(kept.same_keys(&keys));
    assert!(!dir.join(start::MachineFiles::SECRET).exists());
    let put = PutHomeRequest {
        kind: HomeKind::Machine,
        name: "Test machine".to_owned(),
        new: true,
        pk: Some(named.pk),
    };
    assert_eq!(backend.homes(), BTreeMap::from([(home, put)]));
    assert_eq!(backend.home_key(&home), Some(named.pk));

    // Another login waits for this one's lock, then changes nothing.
    let error = Locked::take(&dir, VaultKind::Files).err().unwrap();
    assert!(error.to_string().contains("Another"), "{error}");
    let error = login::login(
        &locked,
        &options,
        SignInBy::Number(account.number),
        &password,
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("already home"), "{error}");
    assert_eq!(start::read_machine_config(&dir).unwrap().config, config);
    assert_eq!(backend.log().len(), 1);

    // The home runs.
    let wiring = TestWiring {
        harness: Arc::new(ScriptedHarness::new(Vec::new())),
        computer: Arc::new(MemoryComputer::new(ComputerState::Ready)),
    };
    let running = Running::start(start, &wiring).await.unwrap();
    running.stop().await;
    assert!(backend.home_sign_ins(&home) > 0);

    let leaving = Leaving::read(&locked).await.unwrap();
    assert_eq!(leaving.named.as_ref().unwrap(), &named);
    assert!(!leaving.removed);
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
    login::login(
        &locked,
        &options,
        SignInBy::Number(account.number),
        &password,
    )
    .await
    .unwrap();
    assert_eq!(backend.login_codes(), 0);
}

/// Login joins a log of another epoch than 0, as a reset leaves it, and
/// writes its home's record in that epoch; so does logout, retiring it.
#[tokio::test(flavor = "multi_thread")]
async fn login_writes_in_the_logs_epoch() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    backend.set_epochs(Epochs::all(2));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let password = SecretString::new(PASSWORD.to_owned());
    let locked = lock(&dir);
    let config = login::login(
        &locked,
        &options(&backend),
        SignInBy::Number(account.number),
        &password,
    )
    .await
    .unwrap();
    let epochs = || {
        let records = test_utils::records(&backend, &account);
        records
            .iter()
            .map(|record| record.epoch)
            .collect::<Vec<_>>()
    };
    assert_eq!(epochs(), [2]);
    let model = test_utils::model(&backend, &account);
    assert!(model.home(&config.home).is_some());

    let leaving = Leaving::read(&locked).await.unwrap();
    let retiring = leaving.check(&password).await.unwrap();
    assert!(retiring.retire().await.unwrap());
    assert_eq!(epochs(), [2, 2]);
    let model = test_utils::model(&backend, &account);
    assert!(model.home(&config.home).unwrap().retired);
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
    let config = login::login(
        &locked,
        &options(&backend),
        SignInBy::Number(account.number),
        &password,
    )
    .await
    .unwrap();
    // A machine new to lexebot shares no folder yet.
    let folders = dir.join(start::MachineFiles::FOLDERS);
    let folders = serde_json::from_slice::<serde_json::Value>(
        &fs::read(folders).unwrap(),
    );
    assert_eq!(folders.unwrap(), json!({ "version": 1, "shared": [] }));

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
    for name in [start::MachineFiles::KEYS, start::MachineFiles::HOME_KEY] {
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

/// A home whose `config.json` isn't what its keychain item vouches for, as
/// when the file was changed outside `lexebot`, or an earlier `lexebot`
/// made the item, doesn't start. Logout still retires it with the
/// password, reading nothing from the backend before, and leaves nothing.
#[tokio::test(flavor = "multi_thread")]
async fn logout_goes_through_a_changed_config() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let password = SecretString::new(PASSWORD.to_owned());
    start::create_state_dir(&dir).unwrap();
    let locked = Locked::take(&dir, VaultKind::ItemFile).unwrap();
    let config = login::login(
        &locked,
        &options(&backend),
        SignInBy::Number(account.number),
        &password,
    )
    .await
    .unwrap();
    drop(Start::machine(&dir, VaultKind::ItemFile).unwrap());

    let changed = HomeConfig {
        provider_url: Some("https://elsewhere.example/v1".to_owned()),
        ..config.clone()
    };
    let path = dir.join(start::MachineFiles::CONFIG);
    fs::write(&path, serde_json::to_vec_pretty(&changed).unwrap()).unwrap();
    let error = Start::machine(&dir, VaultKind::ItemFile).err().unwrap();
    assert!(error.is::<Changed>(), "{error:#}");
    let leaving = Leaving::read(&locked).await.unwrap();
    assert!(leaving.changed);
    assert!(leaving.kept.is_ok());
    assert!(leaving.named.is_none());

    let retiring = leaving.check(&password).await.unwrap();
    assert!(retiring.retire().await.unwrap());
    retiring.delete().await.unwrap();
    login::forget(&locked, &leaving.config).unwrap();
    assert!(!dir.exists());
    assert!(backend.homes().is_empty());
    let model = test_utils::model(&backend, &account);
    assert!(model.home(&config.home).unwrap().retired);
}

/// Logout retires this machine's home whole, as a later device last wrote
/// it: with a field this version doesn't know.
#[tokio::test(flavor = "multi_thread")]
async fn logout_keeps_what_a_later_device_wrote() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let password = SecretString::new(PASSWORD.to_owned());
    let locked = lock(&dir);
    let config = login::login(
        &locked,
        &options(&backend),
        SignInBy::Number(account.number),
        &password,
    )
    .await
    .unwrap();
    let home = |backend: &FakeBackend| {
        let model = test_utils::model(backend, &account);
        serde_json::to_value(model.home(&config.home).unwrap()).unwrap()
    };
    let mut later = home(&backend);
    later["color"] = json!("teal");
    let body = Body::Home(serde_json::from_value(later.clone()).unwrap());
    Device::new(&account).write(&backend, body);

    let leaving = Leaving::read(&locked).await.unwrap();
    let retiring = leaving.check(&password).await.unwrap();
    assert!(retiring.retire().await.unwrap());
    later["retired"] = json!(true);
    assert_eq!(home(&backend), later);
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
    login::login(
        &locked,
        &options(&backend),
        SignInBy::Number(account.number),
        &password,
    )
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
/// log names already. One that asks finds the home its first try added,
/// with its key.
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
            // Failed, as a server does, once the home was added.
            false => backend.refuse_appends(1),
        }
        let locked = lock(&dir);
        let error = login::login(
            &locked,
            &options,
            SignInBy::Number(account.number),
            &password,
        )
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
        assert_eq!(login::find(&locked).unwrap(), found_home(config));
        assert_eq!(backend.log().len(), records);
        let model = test_utils::model(&backend, &account);
        let named = model.home(&home).unwrap();
        let start = Start::machine(&dir, VaultKind::Files).unwrap();
        let home_key = start.credentials.home_key(&home);
        assert_eq!(named.pk, *home_key.public_key());
    }
}

/// A resumed login whose home isn't its own is refused and undone: the
/// backend's home of its id has another key, or none of the account's has
/// that id and its key is another home's.
#[tokio::test(flavor = "multi_thread")]
async fn a_resumed_login_finds_its_home_or_is_undone() {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    let account = Account::new();
    backend.set_password(account.password(PASSWORD));
    let temp = tempfile::tempdir().unwrap();
    let password = SecretString::new(PASSWORD.to_owned());
    let options = options(&backend);
    let other = *ed25519::KeyPair::from_seed(&[9; 32]).public_key();

    for keyed in [true, false] {
        let dir = temp.path().join(format!("state-{keyed}"));
        let locked = lock(&dir);
        backend.refuse_appends(1);
        login::login(
            &locked,
            &options,
            SignInBy::Number(account.number),
            &password,
        )
        .await
        .unwrap_err();
        let Found::Unfinished(unfinished) = login::find(&locked).unwrap()
        else {
            panic!("No unfinished login");
        };
        let home = unfinished.config.home;
        let pk = backend.home_key(&home).unwrap();
        match keyed {
            // The home has another key.
            true => {
                backend.unregister_home_key(&home);
                backend.register_home_key(home, other);
            }
            // A device removed the home, and the key is another home's.
            false => {
                backend.remove_home(&home);
                let elsewhere = HomeId::from_rng(&mut SysRng::new());
                backend.register_home_key(elsewhere, pk);
            }
        }

        let error = login::finish(&locked, &unfinished, &password)
            .await
            .unwrap_err();
        let error = format!("{error:#}");
        assert!(error.contains("refused the home"), "{error}");
        assert!(!dir.exists());
        assert!(!backend.homes().contains_key(&home));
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
    login::login(
        &locked,
        &options(&backend),
        SignInBy::Number(account.number),
        &password,
    )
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
    assert_eq!(login::find(&locked).unwrap(), found_home(finished));

    // Its record written, and half its secrets.
    let dir = temp.path().join("cut");
    let locked = lock(&dir);
    let unkept = Unfinished {
        kept: false,
        ..unfinished
    };
    let marker = dir.join(start::MachineFiles::LOGIN);
    fs::write(&marker, serde_json::to_vec(&unkept).unwrap()).unwrap();
    let keys = dir.join(start::MachineFiles::KEYS);
    fs::write(&keys, "00").unwrap();
    assert_eq!(login::find(&locked).unwrap(), Found::Nothing);
    assert!(!keys.exists());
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
    let error = login::login(
        &locked,
        &options,
        SignInBy::Number(account.number),
        &password,
    )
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
    login::login(
        &locked,
        &options,
        SignInBy::Number(account.number),
        &password,
    )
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
    let error = login::login(
        &locked,
        &options,
        SignInBy::Number(account.number),
        &password,
    )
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

/// What a state directory holds once login wrote `config` there.
fn found_home(config: HomeConfig) -> Found {
    let json = serde_json::to_vec_pretty(&config).unwrap();
    Found::Home(MachineConfig { config, json })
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
    let nobody = AccountNumber::new(9_876_543_215).unwrap();

    for (number, password) in [(account.number, &wrong), (nobody, &password)] {
        let locked = lock(&dir);
        let by = SignInBy::Number(number);
        let error = login::login(&locked, &options, by, password)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "Wrong account number or password");
        assert!(!dir.exists());
    }
    // A backend that hands out another account's seed.
    backend.mix_up_accounts();
    let locked = lock(&dir);
    let by = SignInBy::Number(nobody);
    let error = login::login(&locked, &options, by, &password)
        .await
        .unwrap_err();
    let not = format!("not {nobody}");
    assert!(error.to_string().contains(&not), "{error}");
    drop(locked);
    assert!(!dir.exists());

    backend.set_home_quota(0);
    let locked = lock(&dir);
    login::login(
        &locked,
        &options,
        SignInBy::Number(account.number),
        &password,
    )
    .await
    .unwrap_err();
    assert!(!dir.exists());
    assert!(backend.log().is_empty());
    assert!(backend.homes().is_empty());
}

/// A home stops once the log retires it, as a device's removal does, and
/// doesn't start again: a machine says it was removed from the account,
/// though the backend still knows its key, and the cloud home that it is
/// retired.
#[tokio::test(flavor = "multi_thread")]
async fn a_retired_home_stops() {
    for kind in [HomeKind::Machine, HomeKind::Cloud] {
        let mut world = World::new(kind).await;
        let (running, _) = world.start(Vec::new()).await;
        retire(&mut world);
        tokio::time::timeout(PATIENCE, running.retired())
            .await
            .expect("The home saw its retirement");
        running.stop().await;

        let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
        let start = Running::start(world.start_config().await, &wiring).await;
        let error = start.err().expect("A retired home doesn't start");
        match kind {
            HomeKind::Machine => assert!(error.is::<Removed>(), "{error:#}"),
            _ => assert!(error.is::<Retired>(), "{error:#}"),
        }
    }
}

/// A machine whose home the log retires while it runs, as a device's
/// removal does before the backend forgets the home, says so as it does
/// once the backend no longer knows its key, whether it keeps its keys or
/// `A`, and stops, leaving its files.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_retired_while_it_runs_says_it_was_removed() {
    for keeps_a in [false, true] {
        let (lines, _logging) = test_utils::Lines::capture();
        let mut world = World::new(HomeKind::Machine).await;
        if keeps_a {
            machine_keys::keep_a(&world);
        }
        let dir = world.dir.path().to_owned();
        let held = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
        let stop = future::pending::<anyhow::Result<()>>();
        let run = Running::run(world.start_config().await, &wiring, stop);
        let retiring = async {
            // The socket answers once the home runs.
            let socket = dir.join(start::MachineFiles::SOCKET);
            while Connection::open(&socket).await.is_err() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            retire(&mut world);
        };
        let (exit, ()) = tokio::time::timeout(PATIENCE, async {
            tokio::join!(run, retiring)
        })
        .await
        .expect("The retired machine stopped");
        assert_eq!(exit.unwrap(), Exit::Stopped);

        let logged = lines.lines();
        let removed = Removed.to_string();
        let said =
            |line: &String| line.contains("WARN") && line.contains(&removed);
        assert!(logged.iter().any(said), "{logged:?}");
        let retired = |line: &String| line.contains("retired");
        assert!(!logged.iter().any(retired), "{logged:?}");
        for path in held {
            assert!(path.exists(), "{}", path.display());
        }
    }
}

/// Retires `world`'s home in the log, as a device does.
fn retire(world: &mut World) {
    let home = world.model().home(&world.home).unwrap().clone();
    let retired = Body::Home(Home {
        retired: true,
        ..home
    });
    world.device.write(&world.backend, retired);
}

/// A machine removed from the account, as a device's removal deletes its
/// home key, doesn't start: `lexebot run` stops, saying how to add it
/// again, and forgets nothing, which only `lexebot logout` does. Logout
/// then takes no password: it retires nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_removed_machine_stops() {
    let world = World::new(HomeKind::Machine).await;
    let dir = world.dir.path();
    let (running, _) = world.start(Vec::new()).await;
    running.stop().await;

    world.backend.remove_home(&world.home);
    let wiring = TestWiring {
        harness: Arc::new(ScriptedHarness::new(Vec::new())),
        computer: world.computer.clone(),
    };
    let start = Running::start(world.start_config().await, &wiring).await;
    let error = start.err().expect("A removed machine doesn't start");
    assert!(error.is::<Removed>(), "{error:#}");
    let removed = "This computer was removed from the account. Run `lexebot \
                   logout`, then `lexebot login` to add it again.";
    assert_eq!(error.to_string(), removed);

    let (lines, logging) = test_utils::Lines::capture();
    let stop = future::pending::<anyhow::Result<()>>();
    let run = Running::run(world.start_config().await, &wiring, stop);
    let exit = tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
    drop(logging);
    assert_eq!(exit, Exit::Stopped);
    said_removed_and_forgot_nothing(&lines.lines(), dir);

    let locked = Locked::take(dir, VaultKind::Files).unwrap();
    let leaving = Leaving::read(&locked).await.unwrap();
    assert!(leaving.removed);
    assert!(leaving.gone.is_none());
    login::forget(&locked, &leaving.config).unwrap();
    assert!(!dir.exists());
}

/// A machine removed while it runs stops so too, once it signs in again:
/// the backend drops a removed home's sockets, and refuses its token.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_removed_while_it_runs_stops() {
    let (lines, _logging) = test_utils::Lines::capture();
    let world = World::new(HomeKind::Machine).await;
    let dir = world.dir.path();
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let stop = future::pending::<anyhow::Result<()>>();
    let run = Running::run(world.start_config().await, &wiring, stop);
    let remove = async {
        let socket = dir.join(start::MachineFiles::SOCKET);
        while Connection::open(&socket).await.is_err() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        world.backend.remove_home(&world.home);
    };
    let (exit, ()) =
        tokio::time::timeout(PATIENCE, async { tokio::join!(run, remove) })
            .await
            .expect("The removed machine stopped");
    assert_eq!(exit.unwrap(), Exit::Stopped);
    said_removed_and_forgot_nothing(&lines.lines(), dir);
}

/// Asserts that the removed machine at `dir` said so in `logged`, and still
/// holds what only `lexebot logout` forgets.
fn said_removed_and_forgot_nothing(logged: &[String], dir: &Path) {
    let removed = Removed.to_string();
    assert!(
        logged.iter().any(|line| line.contains(&removed)),
        "{logged:?}"
    );
    let held = [
        start::MachineFiles::KEYS,
        start::MachineFiles::HOME_KEY,
        start::MachineFiles::CONFIG,
        start::MachineFiles::REPLICA,
    ];
    for name in held {
        assert!(dir.join(name).exists(), "{name}");
    }
}

/// A backend that keeps `account`'s password, with `EMAIL` as its address.
async fn with_email(account: &Account) -> FakeBackend {
    crate::install_crypto();
    let backend = FakeBackend::start().await;
    backend.set_password(Password {
        email: Some(EMAIL.to_owned()),
        ..account.password(PASSWORD)
    });
    backend
}

/// Login by email: once the password is the address's account's, the
/// backend mails a code, and the code from the mail finishes the login. The
/// home's config keeps the account's number, which only the backend named,
/// and by which logout signs in, with no code.
#[tokio::test(flavor = "multi_thread")]
async fn login_by_email_takes_a_mailed_code() {
    let account = Account::new();
    let backend = with_email(&account).await;
    let temp = tempfile::tempdir().unwrap();
    let locked = lock(&temp.path().join("state"));
    let password = SecretString::new(PASSWORD.to_owned());

    let mut asks = Vec::new();
    let mut ask_code = |ask| {
        asks.push(ask);
        anyhow::Ok(backend.mailed_code(EMAIL).unwrap())
    };
    let by = SignInBy::Email {
        email: EMAIL.to_owned(),
        ask_code: &mut ask_code,
    };
    let config = login::login(&locked, &options(&backend), by, &password)
        .await
        .unwrap();
    assert_eq!(asks, [CodeAsk::First { mail_kept: true }]);
    assert_eq!(config.account, account.number);
    assert_eq!(backend.login_codes(), 1);

    let leaving = Leaving::read(&locked).await.unwrap();
    let retiring = leaving.check(&password).await.unwrap();
    assert!(retiring.retire().await.unwrap());
    assert_eq!(backend.login_codes(), 1);
}

/// A wrong code is asked for again, saying so, and the right one then
/// finishes the login.
#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_code_is_asked_again() {
    let account = Account::new();
    let backend = with_email(&account).await;
    let temp = tempfile::tempdir().unwrap();
    let locked = lock(&temp.path().join("state"));
    let password = SecretString::new(PASSWORD.to_owned());

    let mut asks = Vec::new();
    let mut ask_code = |ask| {
        asks.push(ask);
        anyhow::Ok(match asks.len() {
            1 => WRONG_CODE.to_owned(),
            _ => backend.mailed_code(EMAIL).unwrap(),
        })
    };
    let by = SignInBy::Email {
        email: EMAIL.to_owned(),
        ask_code: &mut ask_code,
    };
    let config = login::login(&locked, &options(&backend), by, &password)
        .await
        .unwrap();
    assert_eq!(asks, [CodeAsk::First { mail_kept: true }, CodeAsk::Again]);
    assert_eq!(config.account, account.number);
}

/// A code's tries, all wrong, stop the login, which says how to get a new
/// code. Nothing was written to the state directory before the seed would
/// open, so the login leaves nothing.
#[tokio::test(flavor = "multi_thread")]
async fn wrong_codes_stop_the_login_and_leave_nothing() {
    let account = Account::new();
    let backend = with_email(&account).await;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let locked = lock(&dir);
    let password = SecretString::new(PASSWORD.to_owned());

    let mut asks = 0;
    let mut ask_code = |_| {
        asks += 1;
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        anyhow::Ok(WRONG_CODE.to_owned())
    };
    let by = SignInBy::Email {
        email: EMAIL.to_owned(),
        ask_code: &mut ask_code,
    };
    let error = login::login(&locked, &options(&backend), by, &password)
        .await
        .unwrap_err();
    assert_eq!(asks, SignInBy::CODE_TRIES);
    assert!(
        error
            .to_string()
            .contains("`lexebot login --password` again"),
        "{error}"
    );
    drop(locked);
    assert!(!dir.exists());
}

/// A wrong password, or an address no account signs in with, is refused
/// before any code is mailed: none is asked for, and nothing is left.
#[tokio::test(flavor = "multi_thread")]
async fn a_bad_email_login_asks_for_no_code() {
    let account = Account::new();
    let backend = with_email(&account).await;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("state");
    let password = SecretString::new(PASSWORD.to_owned());
    let wrong = SecretString::new("wrong horse battery staple".to_owned());

    for (email, password) in
        [(EMAIL, &wrong), ("nobody@example.com", &password)]
    {
        let locked = lock(&dir);
        let mut ask_code =
            |_| -> anyhow::Result<String> { panic!("A code was asked for") };
        let by = SignInBy::Email {
            email: email.to_owned(),
            ask_code: &mut ask_code,
        };
        let error = login::login(&locked, &options(&backend), by, password)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "Wrong email or password");
        drop(locked);
        assert!(!dir.exists());
    }
    assert_eq!(backend.login_codes(), 2);
    assert_eq!(backend.mailed_code(EMAIL), None);
}

/// A backend shows the mail it kept for an address at `/fake/mail`, the
/// address encoded whole.
#[test]
fn fake_mail_names_the_whole_address() {
    let fake_mail = |url| login::fake_mail(url, "a+b@c.co").unwrap();
    for (backend, mail) in [
        (
            "https://staging.lexe.bot",
            "https://staging.lexe.bot/fake/mail?to=a%2Bb%40c.co",
        ),
        (
            "http://localhost:8080/",
            "http://localhost:8080/fake/mail?to=a%2Bb%40c.co",
        ),
    ] {
        let url = fake_mail(backend);
        assert_eq!(url.as_str(), mail);
        let (_, to) = url.query_pairs().find(|(key, _)| key == "to").unwrap();
        assert_eq!(to, "a+b@c.co");
    }
}
