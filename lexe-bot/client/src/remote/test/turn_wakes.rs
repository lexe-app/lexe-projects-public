//! A cloud home that falls asleep while a turn of the user's waits on it,
//! as when its computer goes to sleep mid-turn: the client wakes it for
//! that turn, once.

use super::*;

/// The cloud home of a device signed up with credit, online.
async fn online() -> (Client, Arc<TestPlatform>, Watch, HomeId) {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    lexebot_up(&platform, &client, home);
    watch.until("online", state_is(home, ONLINE)).await;
    (client, platform, watch, home)
}

/// Sends `text` in a new chat, and waits until the log holds `n` of the
/// home's requests unanswered.
async fn sent(
    client: &Client,
    platform: &TestPlatform,
    home: HomeId,
    text: &str,
    n: usize,
) {
    client.dispatch(Intent::Send {
        chat: None,
        text: text.to_owned(),
        model: None,
        attachments: Vec::new(),
        bot: None,
    });
    let writer = Writer::of(client);
    let asked = |s: &Servers| writer.read(s).pending(&home).count() == n;
    servers_hold(platform, "the logged request", asked).await;
}

/// Puts `home`'s computer to sleep, which ends its session, and waits until
/// it shows asleep.
async fn slept(platform: &TestPlatform, watch: &mut Watch, home: HomeId) {
    {
        let mut servers = platform.servers();
        servers.lexebots.remove(&home);
        servers.asleep = true;
    }
    shown_until(watch, home, asleep).await;
}

/// A home whose computer goes to sleep under a send of the user's that it
/// hasn't answered is woken for the send, with no act of the user's. Asleep
/// again under the same send, it stays asleep.
#[tokio::test]
async fn a_home_asleep_under_a_send_is_woken_once() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let wakes = platform.servers().wakes;

    slept(&platform, &mut watch, home).await;
    servers_hold(&platform, "the wake", |s| s.wakes == wakes + 1).await;
    lexebot_up(&platform, &client, home);
    watch.until("online again", state_is(home, ONLINE)).await;

    slept(&platform, &mut watch, home).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(platform.servers().wakes, wakes + 1);
}

/// A wake refused for want of credit stands until the account may spend
/// more, and so a home asleep under a newer send isn't woken for it, which
/// the server would refuse too.
#[tokio::test]
async fn a_refused_wake_blocks_the_wake_for_a_send() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let wakes = platform.servers().wakes;

    // The credit is spent, and the wake for the send is refused.
    platform.servers().balance_micro = -1;
    slept(&platform, &mut watch, home).await;
    let refused = |s: &Servers| s.refused_wakes == 1;
    servers_hold(&platform, "the refused wake", refused).await;
    shown_until(&mut watch, home, failed).await;

    // Up again with no wake, then asleep under another send.
    lexebot_up(&platform, &client, home);
    watch.until("online again", state_is(home, ONLINE)).await;
    sent(&client, &platform, home, "Again", 2).await;
    slept(&platform, &mut watch, home).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let servers = platform.servers();
    assert_eq!((servers.refused_wakes, servers.wakes), (1, wakes));
}
