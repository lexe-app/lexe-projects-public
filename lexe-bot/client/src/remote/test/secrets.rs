//! The move of a device's secrets from the database into the app's store,
//! which a build with a store makes at its first start after a build without
//! one. Wherever the store fails, the user stays signed in, as the same
//! device.

use std::path::Path;

use futures_util::future;

use super::*;
use crate::platform::native::SecretStore;

/// Secrets in memory, as the keychain keeps them. It answers
/// [`Self::answer`]'s count of calls, then refuses every one, as the
/// keychain does once the user denies its dialog. While `garbles` is set,
/// it reads back other bytes than it was given.
struct Store {
    secrets: Mutex<BTreeMap<String, Vec<u8>>>,
    calls: AtomicUsize,
    answered: AtomicUsize,
    garbles: AtomicBool,
}

impl Store {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            secrets: Mutex::default(),
            calls: AtomicUsize::new(0),
            answered: AtomicUsize::new(usize::MAX),
            garbles: AtomicBool::new(false),
        })
    }

    /// Answers the next `calls` calls, then refuses every one.
    fn answer(&self, calls: usize) {
        self.calls.store(0, Ordering::SeqCst);
        self.answered.store(calls, Ordering::SeqCst);
    }

    /// The secrets it keeps, by key.
    fn kept(&self) -> Vec<(String, Vec<u8>)> {
        self.secrets.lock().unwrap().clone().into_iter().collect()
    }

    /// Keeps `secrets` as an earlier install or move left them.
    fn left(&self, secrets: &[(&str, Vec<u8>)]) {
        let secrets = secrets.iter().map(|(k, v)| (k.to_string(), v.clone()));
        self.secrets.lock().unwrap().extend(secrets);
    }

    fn call(
        &self,
    ) -> Result<MutexGuard<'_, BTreeMap<String, Vec<u8>>>, PlatformError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if call >= self.answered.load(Ordering::SeqCst) {
            let error = "User interaction is not allowed.".to_owned();
            return Err(PlatformError::Storage(error));
        }
        Ok(self.secrets.lock().unwrap())
    }
}

impl SecretStore for Store {
    fn load(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        let garbles = self.garbles.load(Ordering::SeqCst);
        let loaded = self.call().map(|secrets| {
            let mut value = secrets.get(&key).cloned();
            if garbles && let Some(value) = &mut value {
                value.push(0);
            }
            value
        });
        Box::pin(future::ready(loaded))
    }

    fn store(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let stored = self.call().map(|mut secrets| match value {
            Some(value) => drop(secrets.insert(key, value)),
            None => drop(secrets.remove(&key)),
        });
        Box::pin(future::ready(stored))
    }

    fn clear(&self) -> BoxFuture<'static, Result<(), PlatformError>> {
        let cleared = self.call().map(|mut secrets| secrets.clear());
        Box::pin(future::ready(cleared))
    }
}

/// `platform`'s device, as it opens again over `native`.
fn reopened(
    platform: &TestPlatform,
    native: NativePlatform,
) -> Arc<TestPlatform> {
    Arc::new(TestPlatform {
        native,
        servers: platform.servers.clone(),
        full: AtomicBool::new(false),
        leases: Arc::default(),
        clearing: Clearing::default(),
        tabs: OtherTabs::default(),
        written: Mutex::default(),
        late_appends: Mutex::default(),
        held_load: Mutex::default(),
        own_hold: Arc::default(),
        seed_kept: platform.seed_kept,
    })
}

/// The device's identity, while the client is unlocked.
fn identity(client: &Client) -> WriterId {
    client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        account.state.device.writer
    })
}

/// The database in `dir`, which [`NativePlatform::open`] makes there.
fn database(dir: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(dir.join("lexe-bot.sqlite")).unwrap()
}

/// The secrets that the database in `dir` keeps, by key.
fn in_database(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let db = database(dir);
    let mut query = db
        .prepare("SELECT key, value FROM secrets ORDER BY key")
        .unwrap();
    let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)));
    rows.unwrap().collect::<Result<_, _>>().unwrap()
}

/// Puts `secrets` back in the database in `dir`, and takes away its mark
/// that they are in the store, as a crash before a move's removal leaves it.
fn unmoved(dir: &Path, secrets: &[(String, Vec<u8>)]) {
    let db = database(dir);
    db.execute("DELETE FROM marks", []).unwrap();
    for (key, value) in secrets {
        let insert = "INSERT INTO secrets (key, value) VALUES (?1, ?2)";
        db.execute(insert, (key, value)).unwrap();
    }
}

/// A move that fails at any point leaves the secrets in the database, where
/// the client opens signed in; one that finishes leaves them in the store
/// alone, where it does too, and a build without the store then refuses to
/// open. A store that refuses afterwards fails the client as unreadable,
/// and costs it neither its identity nor its account.
#[tokio::test(start_paused = true)]
async fn moves_the_secrets_without_signing_out() {
    let install = tempfile::tempdir().unwrap();
    let dir = install.path();
    let open = |store: &Arc<Store>| {
        NativePlatform::open_moving_into(Handle::current(), dir, store.clone())
    };
    let native = NativePlatform::open(Handle::current(), dir, None).unwrap();
    let platform = reopened(&device(), native);
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let id = identity(&client);
    drop(client);
    let secrets = in_database(dir);
    let keys = secrets.iter().map(|(key, _)| key.as_str());
    assert_eq!(keys.collect::<Vec<_>>(), [DEVICE_SECRET, "seed"]);
    let signed_in = async |native: NativePlatform| {
        let client =
            Client::new(config(), reopened(&platform, native)).unwrap();
        let mut watch = Watch::new(&client);
        watch.until("ready", Watch::ready).await;
        assert_eq!(identity(&client), id);
    };

    // The store reads back other bytes.
    let store = Store::new();
    store.garbles.store(true, Ordering::SeqCst);
    signed_in(open(&store).await.unwrap()).await;
    assert_eq!(in_database(dir), secrets);
    store.garbles.store(false, Ordering::SeqCst);

    // The store refuses each of the move's five calls in turn: the clear,
    // then each secret's write and read.
    for answered in 0..5 {
        store.answer(answered);
        signed_in(open(&store).await.unwrap()).await;
        assert_eq!(in_database(dir), secrets);
    }
    store.answer(usize::MAX);
    signed_in(open(&store).await.unwrap()).await;
    assert_eq!(in_database(dir), []);
    assert_eq!(store.kept(), secrets);

    // A build without the store would find no secrets, and make the device
    // a new identity, so it refuses to open.
    let error = NativePlatform::open(Handle::current(), dir, None).err();
    assert_eq!(error, Some(PlatformError::in_store()));

    // A crash before the database's removal leaves the secrets in both
    // places, and a move that failed before a sign-out may have left older
    // ones in the store. The database's win, and the move finishes.
    unmoved(dir, &secrets);
    store.left(&[("seed", vec![1; 32]), ("old", vec![2])]);
    signed_in(open(&store).await.unwrap()).await;
    assert_eq!(in_database(dir), []);
    assert_eq!(store.kept(), secrets);

    // Moved, the store then refuses: the client fails as unreadable, and
    // keeps its account and its identity, signed in once the store reads.
    store.answer(0);
    let native = open(&store).await.unwrap();
    let client = Client::new(config(), reopened(&platform, native)).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("unreadable", unreadable).await;
    drop(client);
    store.answer(usize::MAX);
    assert_eq!(store.kept(), secrets);
    let native = open(&store).await.unwrap();
    assert!(native.load("account".to_owned()).await.unwrap().is_some());
    signed_in(native).await;
}

/// A new install whose first clear the store refuses, and which keeps no
/// secret before its next open, as one quit at once does, finds an earlier
/// install's secrets in the store. That open clears them, and the database's
/// mark outlasts a sign-out.
#[tokio::test(start_paused = true)]
async fn a_new_install_clears_the_store_first() {
    let install = tempfile::tempdir().unwrap();
    let dir = install.path();
    let open = |store: &Arc<Store>| {
        NativePlatform::open_moving_into(Handle::current(), dir, store.clone())
    };
    let store = Store::new();
    store.left(&[(DEVICE_SECRET, vec![1]), ("seed", vec![2; 32])]);

    store.answer(0);
    drop(open(&store).await.unwrap());
    assert_eq!(in_database(dir), []);
    assert_eq!(store.kept().len(), 2);

    store.answer(usize::MAX);
    let native = open(&store).await.unwrap();
    assert_eq!(store.kept(), []);

    native.clear().await.unwrap();
    let error = NativePlatform::open(Handle::current(), dir, None).err();
    assert_eq!(error, Some(PlatformError::in_store()));
}
