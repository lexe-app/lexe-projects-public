//! The user's consent to send what they write to the AI models, which the
//! device keeps for the account's sign-in there: across restarts and locks,
//! until a sign-out.

use super::*;

/// The key it is kept under.
const KEY: &str = "model-consent";

/// Ready, with the consent `given` or not.
fn ready(given: bool) -> impl Fn(&Watch) -> bool {
    move |w| match &w.session {
        Some(SessionView::Ready { account }) => account.model_consent == given,
        _ => false,
    }
}

/// What the device keeps under [`KEY`].
async fn kept(platform: &TestPlatform) -> Option<Vec<u8>> {
    platform.native.load(KEY.to_owned()).await.unwrap()
}

/// Restarts `platform`'s client, as relaunching the app does.
fn restart(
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

/// A new account hasn't consented. Its consent is kept, and read again at
/// the next start; another device it signs in on hasn't consented.
#[tokio::test(start_paused = true)]
async fn keeps_the_consent_across_a_restart() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    assert!(ready(false)(&watch));
    assert_eq!(kept(&platform).await, None);

    client.dispatch(Intent::ConsentToModels);
    watch.until("the consent", ready(true)).await;
    assert_eq!(kept(&platform).await, Some(b"true".to_vec()));
    let (_client, mut watch) = restart(client, watch, &platform);
    watch.until("ready again", ready(true)).await;

    let number = *platform.servers().accounts.keys().next().unwrap();
    let (_other, other_watch) = sign_in_elsewhere(&platform, number).await;
    assert!(ready(false)(&other_watch));
}

/// A lock keeps the consent, through a restart while locked.
#[tokio::test(start_paused = true)]
async fn a_lock_keeps_the_consent() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::ConsentToModels);
    watch.until("the consent", ready(true)).await;

    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { .. }))
        })
        .await;
    let (client, mut watch) = restart(client, watch, &platform);
    watch
        .until("locked again", |w| {
            matches!(w.session, Some(SessionView::Locked { .. }))
        })
        .await;
    client.dispatch(Intent::Unlock {
        password: Secret::new(PASSWORD),
    });
    watch.until("unlocked", ready(true)).await;
}

/// A sign-out forgets the consent with the account, so that signing in
/// again on the device asks for it anew.
#[tokio::test(start_paused = true)]
async fn a_sign_out_forgets_the_consent() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    client.dispatch(Intent::ConsentToModels);
    watch.until("the consent", ready(true)).await;

    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    assert_eq!(kept(&platform).await, None);

    let number = *platform.servers().accounts.keys().next().unwrap();
    client.dispatch(Intent::SignIn {
        name: number.to_string(),
        password: Secret::new(PASSWORD),
    });
    watch.until("signed in", Watch::ready).await;
    assert!(ready(false)(&watch));
    let (_client, mut watch) = restart(client, watch, &platform);
    watch.until("ready again", Watch::ready).await;
    assert!(ready(false)(&watch));
}

/// A consent that can't be kept stays unset, saying why, and can be given
/// again.
#[tokio::test(start_paused = true)]
async fn a_failed_store_leaves_the_consent_unset() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    *platform.clearing.stores_failing.lock().unwrap() = Some(KEY);

    client.dispatch(Intent::ConsentToModels);
    watch.until("the failure", disk_failed).await;
    assert!(ready(false)(&watch));
    assert_eq!(kept(&platform).await, None);

    *platform.clearing.stores_failing.lock().unwrap() = None;
    client.dispatch(Intent::ConsentToModels);
    watch.until("the consent", ready(true)).await;
}
