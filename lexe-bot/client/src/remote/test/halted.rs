//! A home that halted: how it and what waits for it show.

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
