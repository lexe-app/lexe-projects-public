//! A home that halted: how it and what waits for it show, and starting it
//! over.

use super::*;
use crate::view::HaltView;

/// Why the fake home halts, in `lexebot`'s words.
const CHANGED_LOG: &str =
    "The server's log differs from what this home last read";

/// A ready home's status, running nothing, that says it halted for `why`,
/// or not.
fn status(why: Option<&str>) -> ToClient {
    ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox: None,
        lexebot: None,
        halted: why.map(str::to_owned),
    }
}

/// How a home that halted for [`CHANGED_LOG`] shows.
fn halted_home() -> HomeState {
    HomeState::Halted { halt: halt() }
}

/// The core's words for a home that halted for [`CHANGED_LOG`].
fn halt() -> HaltView {
    HaltView {
        title: "This home has stopped".to_owned(),
        body: format!(
            "{CHANGED_LOG}. It runs nothing until it is started over, which \
             has it read the log again as the server now gives it."
        ),
        action: "Start over".to_owned(),
        confirm: "Start this home over? It will take the server's log as it \
                  is now. Do this only if you know why the log changed."
            .to_owned(),
    }
}

/// Each chat's run.
fn runs(w: &Watch) -> Vec<RunView> {
    w.chats.iter().map(|chat| chat.run).collect()
}

/// Writes a chat on `home`, and returns it.
fn chat_on(client: &Client, platform: &TestPlatform, home: HomeId) -> ChatId {
    let chat = ChatId::from_rng(&mut SysRng::new());
    let body = Body::Chat {
        chat,
        home,
        title: "Older".to_owned(),
        model: None,
        re: None,
    };
    Writer::of(client).write(&mut platform.servers(), home.into(), body);
    chat
}

/// A message to `chat`, or to a new chat.
fn send(chat: Option<ChatId>) -> Intent {
    Intent::Send {
        chat: chat.map(|chat| chat.to_string()),
        text: "Waits".to_owned(),
        model: None,
    }
}

/// Waits until `received` holds a `start_over`.
async fn start_over_sent(received: &Mutex<Vec<ToHome>>) {
    let sent = || received.lock().unwrap().contains(&ToHome::StartOver);
    poll_until("start over sent", async || sent()).await;
}

/// A home shows halted while its status says so, and so does the run of
/// each request that waits for it, a new chat's and a message's. A status
/// that no longer says so shows the home online, and the requests queued.
#[tokio::test]
async fn shows_a_halted_home_as_halted() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let chat = chat_on(&client, &platform, cloud);
    let (_, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    client.dispatch(send(Some(chat)));
    client.dispatch(send(None));
    let queued = vec![RunView::Queued; 2];
    watch.until("queued", |w| runs(w) == queued).await;

    sends.lock().unwrap().push(status(Some(CHANGED_LOG)));
    let halted = state_is(cloud, halted_home());
    let halted_runs = vec![RunView::Halted; 2];
    watch
        .until("halted", |w| halted(w) && runs(w) == halted_runs)
        .await;

    sends.lock().unwrap().push(status(None));
    let online = state_is(cloud, ONLINE);
    watch
        .until("online again", |w| online(w) && runs(w) == queued)
        .await;
}

/// A cloud home that wakes halted shows so, and once asleep again, asleep:
/// the device knows nothing of a halt until the home wakes.
#[tokio::test]
async fn shows_a_home_that_wakes_halted() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    for _ in 0..2 {
        let (_, sends) = lexebot_heard(&platform, &client, cloud);
        sends.lock().unwrap().push(status(Some(CHANGED_LOG)));
        watch.until("halted", state_is(cloud, halted_home())).await;
        platform.servers().lexebots.remove(&cloud);
        watch
            .until("asleep", state_is(cloud, HomeState::Asleep))
            .await;
    }
}

/// `start_over` goes on the halted home's open session, and the home shows
/// connecting until it is up again, not asleep while its `lexebot` starts
/// again. A message sent before the halt then runs.
#[tokio::test]
async fn starts_a_halted_home_over() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let chat = chat_on(&client, &platform, cloud);
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    client.dispatch(send(Some(chat)));
    sends.lock().unwrap().push(status(Some(CHANGED_LOG)));
    let halted = state_is(cloud, halted_home());
    let waits = vec![RunView::Halted];
    watch
        .until("halted", |w| halted(w) && runs(w) == waits)
        .await;

    client.dispatch(Intent::StartOver {
        home: cloud.to_string(),
    });
    let connecting = state_is(cloud, HomeState::Connecting);
    watch.until("starting over", &connecting).await;
    start_over_sent(&received).await;

    // The home stops, and is away a while as it starts again.
    platform.servers().lexebots.remove(&cloud);
    let left = Cell::new(false);
    let away = watch.until("never", |w| {
        left.set(left.get() || !connecting(w));
        false
    });
    let _ = tokio::time::timeout(Duration::from_millis(1200), away).await;
    assert!(!left.get(), "{:?}", watch.homes);

    // Up again, it read the log anew, and answered what waited.
    Writer::of(&client).answer(&mut platform.servers(), cloud);
    lexebot_up(&platform, &client, cloud);
    let online = state_is(cloud, ONLINE);
    let ran = vec![RunView::Idle];
    watch.until("ran", |w| online(w) && runs(w) == ran).await;
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
}

/// A start over asked of a cloud home asleep wakes it, and goes once its
/// session opens. Refused, it shows nothing, and the home shows as its next
/// status says; the session it ends is then as any other's.
#[tokio::test]
async fn shows_a_refused_start_over_as_the_home_is() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    client.dispatch(Intent::StartOver {
        home: cloud.to_string(),
    });
    provisioned(&platform, 1).await;
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    start_over_sent(&received).await;
    watch
        .until("starting over", state_is(cloud, HomeState::Connecting))
        .await;

    let why = "This home hasn't halted, so it has nothing to start over";
    let refused = ToClient::StartOverRefused {
        why: why.to_owned(),
    };
    sends.lock().unwrap().extend([refused, status(None)]);
    watch.until("online", state_is(cloud, ONLINE)).await;
    platform.servers().lexebots.remove(&cloud);
    watch
        .until("asleep", state_is(cloud, HomeState::Asleep))
        .await;
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
}
