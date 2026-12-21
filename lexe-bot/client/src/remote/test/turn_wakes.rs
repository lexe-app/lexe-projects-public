//! A cloud home that falls asleep while a turn of the user's waits on it,
//! as when its computer goes to sleep mid-turn: the client wakes it for
//! that turn, once, and holds the user's stop of the turn until the home's
//! session opens.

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

/// The chat and the request of the one turn `home` hasn't answered.
fn asked(
    client: &Client,
    platform: &TestPlatform,
    home: HomeId,
) -> (ChatId, RecordRef) {
    let model = Writer::of(client).read(&platform.servers());
    let [pending] = model.pending(&home).collect::<Vec<_>>()[..] else {
        panic!("Not one request");
    };
    (pending.chat.expect("A chat's"), pending.re)
}

/// What `w` shows the agent doing in `chat`, if it shows the chat.
fn run_in(w: &Watch, chat: ChatId) -> Option<RunView> {
    let chat = chat.to_string();
    Some(w.chats.iter().find(|summary| summary.id == chat)?.run)
}

/// Stops `chat`, and waits until it shows stopping.
async fn stopped(client: &Client, watch: &mut Watch, chat: ChatId) {
    client.dispatch(Intent::Stop {
        chat: chat.to_string(),
    });
    let stopping = |w: &Watch| run_in(w, chat) == Some(RunView::Stopping);
    watch.until("stopping", stopping).await;
}

/// How many stops of `chat` `home`'s `lexebot` took.
fn stops_taken(platform: &TestPlatform, home: HomeId, chat: ChatId) -> usize {
    let received = platform.servers().lexebots[&home].received.clone();
    let received = received.lock().unwrap();
    let stop = ToHome::Stop { chat, turn: None };
    received.iter().filter(|message| **message == stop).count()
}

/// How many stops the device holds.
fn held(client: &Client) -> Option<usize> {
    client
        .inner()
        .read(|state| Some(state.session.account()?.state.held_stops.len()))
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

/// The user's stop of a turn on a home asleep under it is held, as the chat
/// shows, until the home's session opens, which takes it once.
#[tokio::test]
async fn a_stop_is_held_until_the_session_opens() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, _) = asked(&client, &platform, home);
    slept(&platform, &mut watch, home).await;
    stopped(&client, &mut watch, chat).await;
    assert_eq!(held(&client), Some(1));

    lexebot_up(&platform, &client, home);
    watch.until("online again", state_is(home, ONLINE)).await;
    poll_until("the stop", async || stops_taken(&platform, home, chat) > 0)
        .await;
    let ran = |w: &Watch| run_in(w, chat) == Some(RunView::Thinking);
    watch.until("no longer stopping", ran).await;
    assert_eq!(stops_taken(&platform, home, chat), 1);
    assert_eq!(held(&client), Some(0));
}

/// A held stop ends with its turn, as when another device's stop ended it:
/// the chat shows idle, and the home's next session takes no stop.
#[tokio::test]
async fn a_held_stop_ends_with_its_turn() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, re) = asked(&client, &platform, home);
    slept(&platform, &mut watch, home).await;
    stopped(&client, &mut watch, chat).await;

    // The home ends the turn stopped, as on another device's stop: it
    // writes the chat the turn began, then the ack.
    let writer = Writer::of(&client);
    let title = "Hi".to_owned();
    let began = Body::Chat {
        chat,
        home,
        title,
        model: None,
        re: None,
    };
    let ack = Body::Ack {
        re,
        outcome: Outcome::Stopped,
    };
    for body in [began, ack] {
        writer.write(&mut platform.servers(), home.into(), body);
    }
    let idle = |w: &Watch| run_in(w, chat) == Some(RunView::Idle);
    watch.until("idle", idle).await;

    lexebot_up(&platform, &client, home);
    watch.until("online again", state_is(home, ONLINE)).await;
    poll_until("the stop let go", async || held(&client) == Some(0)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(stops_taken(&platform, home, chat), 0);
}

/// A held stop outlives the app: started again, the device shows the chat
/// stopping, and the home's session takes the stop as it opens.
#[tokio::test]
async fn a_held_stop_outlives_a_restart() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, _) = asked(&client, &platform, home);
    slept(&platform, &mut watch, home).await;
    stopped(&client, &mut watch, chat).await;
    poll_until("the stop kept", async || {
        let kept = platform.native.load("outbox".into()).await.unwrap();
        let kept = kept.map(|kept| serde_json::from_slice::<Value>(&kept));
        let kept = kept.transpose().unwrap();
        kept.is_some_and(|kept| kept["stops"].as_array().unwrap().len() == 1)
    })
    .await;

    let (client, mut watch) = restarted(client, watch, &platform).await;
    let stopping = |w: &Watch| run_in(w, chat) == Some(RunView::Stopping);
    watch.until("stopping again", stopping).await;
    lexebot_up(&platform, &client, home);
    poll_until("the stop", async || stops_taken(&platform, home, chat) > 0)
        .await;
}
