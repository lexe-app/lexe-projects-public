//! A browser, which keeps the account's seed across restarts while its
//! user chooses to: on unless switched off.

use super::*;

/// A browser's client, its platform and its updates.
fn browser_client() -> (Client, Arc<TestPlatform>, Watch) {
    let platform = browser();
    let client = Client::new(config(), platform.clone()).unwrap();
    let watch = Watch::new(&client);
    (client, platform, watch)
}

/// Restarts `platform`'s client, as a reload does.
fn reload(
    client: Client,
    watch: Watch,
    platform: &Arc<TestPlatform>,
) -> (Client, Watch) {
    drop(watch);
    drop(client);
    let client = Client::new(config(), platform.clone()).unwrap();
    let watch = Watch::new(&client);
    (client, watch)
}

/// Whether the browser keeps a seed.
async fn seed_kept(platform: &TestPlatform) -> bool {
    let seed = platform.native.load_secret("seed".to_owned()).await;
    seed.unwrap().is_some()
}

/// Locked, with the choice to keep the account unlocked `keep`.
fn locked(keep: bool) -> impl Fn(&Watch) -> bool {
    move |w| {
        matches!(
            w.session,
            Some(SessionView::Locked { keep_unlocked, .. })
                if keep_unlocked == Some(keep)
        )
    }
}

/// Ready, with the choice to keep the account unlocked `keep`.
fn ready(keep: bool) -> impl Fn(&Watch) -> bool {
    move |w| match &w.session {
        Some(SessionView::Ready { account }) =>
            account.keep_unlocked == Some(keep),
        _ => false,
    }
}

/// A browser offers the choice, on until switched off, and keeps the seed
/// by it: across a restart while on; forgotten at once when switched off,
/// as the session goes on, so the next start is locked; kept at once when
/// switched on again while unlocked.
#[tokio::test(start_paused = true)]
async fn keeps_the_seed_while_chosen() {
    let (client, platform, mut watch) = browser_client();
    watch.until("start", Watch::started).await;
    assert_eq!(
        watch.session,
        Some(SessionView::SignedOut {
            error: None,
            sign_up_unfinished: false,
            keep_unlocked: Some(true),
        })
    );
    sign_up(&client, &mut watch).await;
    assert!(ready(true)(&watch));
    assert!(seed_kept(&platform).await);
    let (client, mut watch) = reload(client, watch, &platform);
    watch.until("ready again", ready(true)).await;

    // Switched off, the session goes on without a kept seed.
    client.dispatch(Intent::KeepUnlocked { keep: false });
    watch.until("switched off", ready(false)).await;
    poll_until("the seed forgotten", async || !seed_kept(&platform).await)
        .await;
    let (client, mut watch) = reload(client, watch, &platform);
    watch.until("locked", locked(false)).await;
    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    watch.until("unlocked", ready(false)).await;
    assert!(!seed_kept(&platform).await);

    // Switched on while unlocked, the seed is kept at once.
    client.dispatch(Intent::KeepUnlocked { keep: true });
    watch.until("switched on", ready(true)).await;
    poll_until("the seed kept", async || seed_kept(&platform).await).await;
    let (_client, mut watch) = reload(client, watch, &platform);
    watch.until("ready again", ready(true)).await;
}

/// Switched off, a browser forgets the seed before it keeps the choice: a
/// delete that fails says why, and leaves the choice on and the seed kept.
#[tokio::test(start_paused = true)]
async fn a_failed_switch_off_keeps_the_choice() {
    let (client, platform, mut watch) = browser_client();
    sign_up(&client, &mut watch).await;
    platform.clearing.forgets_failing.store(1, Ordering::SeqCst);
    client.dispatch(Intent::KeepUnlocked { keep: false });
    watch.until("the failure", disk_failed).await;
    assert!(ready(true)(&watch));
    assert!(seed_kept(&platform).await);

    let (_client, mut watch) = reload(client, watch, &platform);
    watch.until("ready again", ready(true)).await;
}

/// A start that finds the choice off beside a kept seed, as a switch cut
/// short between its writes would leave them, forgets the seed unread and
/// is locked.
#[tokio::test(start_paused = true)]
async fn a_start_with_the_choice_off_forgets_the_seed() {
    let (client, platform, mut watch) = browser_client();
    sign_up(&client, &mut watch).await;
    drop(watch);
    drop(client);
    let off = Some(b"false".to_vec());
    platform
        .native
        .store("keep-unlocked".to_owned(), off)
        .await
        .unwrap();
    assert!(seed_kept(&platform).await);

    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("locked", locked(false)).await;
    assert!(!seed_kept(&platform).await);
}

/// Locked, a browser forgets the seed, whatever its choice, and the next
/// start is locked; unlocking keeps the seed again, as chosen.
#[tokio::test(start_paused = true)]
async fn forgets_the_seed_on_lock() {
    let (client, platform, mut watch) = browser_client();
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::Lock);
    watch.until("locked", locked(true)).await;
    assert!(!seed_kept(&platform).await);

    let (client, mut watch) = reload(client, watch, &platform);
    watch.until("still locked", locked(true)).await;
    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    watch.until("unlocked", ready(true)).await;
    assert!(seed_kept(&platform).await);
}

/// The choice is the browser's, not the account's: signing out forgets the
/// seed with the account, and keeps the choice.
#[tokio::test(start_paused = true)]
async fn keeps_the_choice_past_sign_out() {
    let (client, platform, mut watch) = browser_client();
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::KeepUnlocked { keep: false });
    watch.until("switched off", ready(false)).await;
    client.dispatch(Intent::KeepUnlocked { keep: true });
    watch.until("switched on", ready(true)).await;
    poll_until("the seed kept", async || seed_kept(&platform).await).await;

    client.dispatch(Intent::KeepUnlocked { keep: false });
    watch.until("switched off again", ready(false)).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    assert!(!seed_kept(&platform).await);
    let account = platform.native.load("account".to_owned()).await;
    assert_eq!(account.unwrap(), None);

    let (_client, mut watch) = reload(client, watch, &platform);
    watch.until("start", Watch::started).await;
    assert!(matches!(
        watch.session,
        Some(SessionView::SignedOut {
            keep_unlocked: Some(false),
            ..
        })
    ));
}

/// A browser that kept the seed of an account since reset elsewhere opens
/// it, and forgets it all once lexe.bot refuses its stale key, as a device
/// does.
#[tokio::test(start_paused = true)]
async fn forgets_a_stale_seed() {
    const AT: u64 = 1_795_000_000;
    let (client, platform, mut watch) = browser_client();
    sign_up(&client, &mut watch).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    drop(watch);
    drop(client);
    let key = ed25519::KeyPair::from_seed(&SysRng::new().gen_bytes());
    platform
        .servers()
        .reset_account(number, *key.public_key(), AT);

    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    let reset = forgotten(ErrorView::account_reset(Some(AT)));
    watch.until("forgotten", reset).await;
    assert!(!seed_kept(&platform).await);
    let account = platform.native.load("account".to_owned()).await;
    assert_eq!(account.unwrap(), None);
}

/// A sign-out whose clear fails leaves the kept seed and the account open,
/// saying why, as a reload opens it: never signed out over a kept seed.
#[tokio::test(start_paused = true)]
async fn a_failed_sign_out_keeps_the_account_open() {
    let (client, platform, mut watch) = browser_client();
    sign_up(&client, &mut watch).await;
    platform.clearing.fails.store(true, Ordering::SeqCst);
    client.dispatch(Intent::SignOut);
    watch.until("the failure", disk_failed).await;
    assert!(ready(true)(&watch), "{:?}", watch.session);
    assert!(seed_kept(&platform).await);

    let (_client, mut watch) = reload(client, watch, &platform);
    watch.until("open again", ready(true)).await;
}

/// A tab that takes the account over opens it unlocked, by the kept seed,
/// and the tab that lets it go keeps the seed: letting go is no lock.
#[tokio::test(start_paused = true)]
async fn a_tab_letting_go_keeps_the_seed() {
    let (first, platform, mut watch) = browser_client();
    sign_up(&first, &mut watch).await;

    // Another tab, of the same storage.
    let tab = Arc::new(TestPlatform {
        native: platform.native.clone(),
        servers: platform.servers.clone(),
        full: AtomicBool::new(false),
        leases: platform.leases.clone(),
        clearing: Clearing::default(),
        tabs: OtherTabs::default(),
        written: Mutex::default(),
        late_appends: Mutex::default(),
        held_load: Mutex::default(),
        own_hold: Arc::default(),
        seed_kept: SeedKept::Chosen,
    });
    let second = Client::new(config(), tab).unwrap();
    let mut second_watch = Watch::new(&second);
    let elsewhere = |w: &Watch| {
        matches!(w.session, Some(SessionView::OpenElsewhere { .. }))
    };
    second_watch.until("open elsewhere", elsewhere).await;
    second.dispatch(Intent::UseHere);
    second_watch.until("ready here", ready(true)).await;
    watch.until("let go", elsewhere).await;
    assert!(seed_kept(&platform).await);
}

/// A browser kept unlocked through a password change on another device is
/// signed out at its first token once it starts again, and forgets the
/// seed it kept, so the next start is signed out too.
#[tokio::test(start_paused = true)]
async fn a_change_elsewhere_forgets_the_kept_seed() {
    let (client, platform, mut watch) = browser_client();
    sign_up(&client, &mut watch).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    drop(watch);
    drop(client);

    let (other, mut other_watch) = sign_in_elsewhere(&platform, number).await;
    let new = "another long and unusual passphrase";
    change_password(&other, &mut other_watch, PASSWORD, new).await;
    assert!(seed_kept(&platform).await);

    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch
        .until("signed out", forgotten(ErrorView::password_changed()))
        .await;
    assert!(!seed_kept(&platform).await);
    let (_client, mut watch) = reload(client, watch, &platform);
    watch
        .until("signed out", |w| {
            matches!(
                w.session,
                Some(SessionView::SignedOut { error: None, .. })
            )
        })
        .await;
}
