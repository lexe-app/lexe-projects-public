//! A connector's flow over a home's session: what a pasted token reaches,
//! and how long a flow waits for its home.

use lexe_bot_core::{ids::ConnectorId, session::CONNECTOR_WAIT_SECS};
use tokio::time::Instant;

use super::*;
use crate::{
    connections::{SILENT_WAIT, START_WAIT},
    remote::sessions::{self, FLOWS_KEPT},
    view::ConnectTarget,
};

/// What a flow that no word of its home reached in time shows.
const UNHEARD: &str = "Couldn't reach Cloud. Try again.";

/// A token pasted for a connector goes to its home in each start of its
/// flow, and nowhere else: no view, error, stored value or session holds
/// it. A flow pasted while its home is out of reach starts as the home's
/// session opens, and Cancel cancels it. A flow whose home says no word of
/// it, as one older than `connect_begun`, outlasts a list of the
/// connector's tools, then fails at [`SILENT_WAIT`] and is cancelled there,
/// and still shows a connect that the home made before the cancel.
#[tokio::test]
async fn pastes_a_connectors_token_and_keeps_it_nowhere() {
    const TOKEN: &str = "5f0d1c4e2a9b8c7d6e5f4a3b2c1d0e9f";
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let mut updates = client.subscribe();
    let paste = paste(cloud, Some(TOKEN));
    assert!(!format!("{paste:?}").contains(TOKEN));

    // The first starts as the session opens.
    client.dispatch(paste.clone());
    watch
        .until("starting", |w| flow(w, cloud) == starting())
        .await;
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    let sent = || starts(&received);
    poll_until("the first start", async || !sent().is_empty()).await;
    client.dispatch(Intent::DismissConnection {
        home: cloud.to_string(),
    });
    let cancel = ToHome::ConnectCancel { flow: sent()[0].0 };
    let cancelled = async || received.lock().unwrap().contains(&cancel);
    poll_until("its cancel", cancelled).await;
    watch.until("dismissed", |w| flow(w, cloud).is_none()).await;

    // The home says nothing of the second, which starts still past a list's
    // time, until its silence's.
    tokio::time::pause();
    let sent_at = Instant::now();
    client.dispatch(paste);
    poll_until("the second start", async || sent().len() == 2).await;
    let listed = Duration::from_secs(CONNECTOR_WAIT_SECS + 1);
    for waited in [listed, SILENT_WAIT - Duration::from_secs(1)] {
        tokio::time::sleep_until(sent_at + waited).await;
        assert_eq!(flow(caught_up(&mut watch), cloud), starting());
        assert_eq!(cancels(&received), 1);
    }
    let unheard = |w: &Watch| failed(w, cloud).as_deref() == Some(UNHEARD);
    watch.until("unheard", unheard).await;
    assert!(sent_at.elapsed() >= SILENT_WAIT);
    let sent = sent();
    assert!(
        sent.iter()
            .all(|(_, token)| token.as_deref() == Some(TOKEN))
    );
    let &[_, (second, _)] = &sent[..] else {
        panic!("Two starts: {sent:?}");
    };
    let cancel = ToHome::ConnectCancel { flow: second };
    let cancelled = async || received.lock().unwrap().contains(&cancel);
    poll_until("its cancel at the deadline", cancelled).await;

    let connected = ConnectOutcome::ConnectorConnected {
        connector: ConnectorId::from_array([1; 16]),
    };
    sends.lock().unwrap().push(ToClient::ConnectEnded {
        flow: second,
        outcome: connected,
    });
    let done = Some(ConnectState::Connected);
    watch
        .until("connected late", |w| flow(w, cloud) == done)
        .await;
    tokio::time::resume();

    // Every view and error sent, every value stored, and what each session
    // kept of its flow.
    let mut shown = Vec::new();
    while let Some(Some(update)) = updates.next().now_or_never() {
        shown.push(serde_json::to_string(&update).unwrap());
    }
    assert!(shown.len() > 2);
    assert!(shown.iter().all(|update| !update.contains(TOKEN)));
    let written = platform.written.lock().unwrap();
    assert!(written.iter().all(|value| !holds(value, TOKEN)));
    let kept = FLOWS_KEPT.take();
    assert!(!kept.is_empty());
    assert!(kept.iter().all(|kept| !kept.contains(TOKEN)), "{kept:?}");
}

/// A flow whose home says it has begun waits for its end, however long the
/// home takes, as a pasted token's lists may: no deadline fails it, and
/// none cancels it.
#[tokio::test]
async fn a_begun_flow_waits_for_its_end() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (received, sends) = lexebot_begins(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;

    tokio::time::pause();
    client.dispatch(paste(cloud, Some("api-token")));
    poll_until("the start", async || starts(&received).len() == 1).await;
    tokio::time::sleep(SILENT_WAIT + Duration::from_secs(1)).await;
    assert_eq!(flow(caught_up(&mut watch), cloud), starting());

    let connected = ConnectOutcome::ConnectorConnected {
        connector: ConnectorId::from_array([1; 16]),
    };
    sends.lock().unwrap().push(ToClient::ConnectEnded {
        flow: starts(&received)[0].0,
        outcome: connected,
    });
    let done = Some(ConnectState::Connected);
    watch.until("connected", |w| flow(w, cloud) == done).await;
    assert_eq!(cancels(&received), 0);
}

/// A flow's start sent again, as a session opens after one closed, has the
/// whole of [`SILENT_WAIT`] from then: the deadline of the send before
/// counts no more.
#[tokio::test]
async fn a_start_sent_again_waits_anew() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (received, _) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;

    tokio::time::pause();
    let sent_at = Instant::now();
    client.dispatch(paste(cloud, None));
    poll_until("the start", async || starts(&received).len() == 1).await;
    tokio::time::sleep(SILENT_WAIT / 2).await;
    platform.servers().lexebots.remove(&cloud);
    watch.until("closed", |w| !online(cloud)(w)).await;
    let (again, _) = lexebot_heard(&platform, &client, cloud);
    poll_until("the start again", async || !starts(&again).is_empty()).await;
    let resent_at = Instant::now();
    assert_eq!(starts(&again), starts(&received));

    // Past the first send's deadline it starts still, until the second's.
    let first = sent_at + SILENT_WAIT + Duration::from_secs(1);
    let second = resent_at + SILENT_WAIT - Duration::from_secs(1);
    for at in [first, second] {
        tokio::time::sleep_until(at).await;
        assert_eq!(flow(caught_up(&mut watch), cloud), starting());
    }
    let unheard = |w: &Watch| failed(w, cloud).as_deref() == Some(UNHEARD);
    watch.until("unheard", unheard).await;
    assert!(sent_at.elapsed() >= SILENT_WAIT + SILENT_WAIT / 2);
    poll_until("its cancel", async || cancels(&again) == 1).await;
    assert_eq!(cancels(&received), 0);
}

/// A begun flow whose session closes has [`SILENT_WAIT`] from the close for
/// a session to send it again. With none, it fails, and its token goes no
/// more: the home's next session is sent its cancel, and no start.
#[tokio::test]
async fn a_begun_flow_fails_once_its_session_stays_closed() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (received, _) = lexebot_begins(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;

    // Begun, it outlasts a send's limit until its session closes.
    tokio::time::pause();
    client.dispatch(paste(cloud, Some("api-token")));
    poll_until("the start", async || starts(&received).len() == 1).await;
    tokio::time::sleep(SILENT_WAIT / 2).await;
    platform.servers().lexebots.remove(&cloud);
    watch.until("closed", |w| !online(cloud)(w)).await;
    let closed_at = Instant::now();
    tokio::time::sleep_until(closed_at + SILENT_WAIT - Duration::from_secs(1))
        .await;
    assert_eq!(flow(caught_up(&mut watch), cloud), starting());
    let unheard = |w: &Watch| failed(w, cloud).as_deref() == Some(UNHEARD);
    watch.until("unheard", unheard).await;
    let shown = home_connect(&watch, cloud).and_then(|c| c.flow.as_ref());
    assert!(shown.is_some_and(|flow| !flow.pasted));

    let (again, _) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    poll_until("its cancel", async || cancels(&again) == 1).await;
    assert!(starts(&again).is_empty());
}

/// A begun flow whose session closes starts again, with its token, as a
/// session opens within [`SILENT_WAIT`] of the close, and then waits for its
/// end past the close's limit.
#[tokio::test]
async fn a_begun_flow_starts_again_as_its_session_reopens() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (received, _) = lexebot_begins(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;

    tokio::time::pause();
    client.dispatch(paste(cloud, Some("api-token")));
    poll_until("the start", async || starts(&received).len() == 1).await;
    platform.servers().lexebots.remove(&cloud);
    watch.until("closed", |w| !online(cloud)(w)).await;
    let closed_at = Instant::now();
    let (again, _) = lexebot_begins(&platform, &client, cloud);
    poll_until("the start again", async || !starts(&again).is_empty()).await;
    assert_eq!(starts(&again), starts(&received));
    assert!(closed_at.elapsed() < SILENT_WAIT);

    tokio::time::sleep_until(closed_at + SILENT_WAIT + Duration::from_secs(1))
        .await;
    assert_eq!(flow(caught_up(&mut watch), cloud), starting());
}

/// A flow pressed on a cloud home that starts but never connects fails as
/// the start does, and never goes: the home's session that opens later
/// sends neither its start, nor its token, nor a cancel.
#[tokio::test]
async fn a_flow_no_session_sends_in_time_fails_unsent() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();

    tokio::time::pause();
    let pressed_at = Instant::now();
    client.dispatch(paste(cloud, Some("api-token")));
    let unheard = |w: &Watch| failed(w, cloud).as_deref() == Some(UNHEARD);
    watch.until("unheard", unheard).await;
    assert!(pressed_at.elapsed() >= START_WAIT);

    let (received, _) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(starts(&received).is_empty());
    assert_eq!(cancels(&received), 0);
}

/// A flow pressed on a cloud home asleep waits for the home's wake past
/// [`START_WAIT`], and starts as the session opens.
#[tokio::test]
async fn a_pressed_flow_waits_for_its_homes_wake() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let waking = |w: &Watch| {
        let shown = w.homes.iter().find(|h| h.id == cloud.to_string());
        matches!(shown.map(|h| &h.state), Some(HomeState::Waking { .. }))
    };

    // lexe.bot holds the wake's answer past the press's limit.
    tokio::time::pause();
    platform.servers().hold_wakes = true;
    let pressed_at = Instant::now();
    client.dispatch(paste(cloud, Some("api-token")));
    tokio::time::sleep_until(pressed_at + START_WAIT * 3 / 2).await;
    let shown = caught_up(&mut watch);
    assert!(waking(shown));
    assert_eq!(flow(shown, cloud), starting());

    platform.servers().hold_wakes = false;
    provisioned(&platform, 1).await;
    let (received, _) = lexebot_heard(&platform, &client, cloud);
    poll_until("the start", async || starts(&received).len() == 1).await;
    tokio::time::sleep_until(pressed_at + START_WAIT * 3).await;
    assert_eq!(flow(caught_up(&mut watch), cloud), starting());
}

/// A flow pressed on a cloud home asleep fails as soon as the home's wake
/// fails.
#[tokio::test]
async fn a_pressed_flow_fails_with_its_homes_wake() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let words = "lexe.cloud: No host is free right now. Wake it again in a \
                 few minutes.";
    platform.servers().fail_wakes =
        vec![refused(503, BotErrorKind::NoHostCapacity, words)];

    tokio::time::pause();
    let pressed_at = Instant::now();
    client.dispatch(paste(cloud, Some("api-token")));
    let unheard = |w: &Watch| failed(w, cloud).as_deref() == Some(UNHEARD);
    watch.until("unheard", unheard).await;
    assert!(pressed_at.elapsed() < START_WAIT);
}

/// A flow pressed on a machine home that is off, which nothing brings up,
/// fails at [`START_WAIT`].
#[tokio::test]
async fn a_pressed_flow_fails_on_a_home_nothing_brings_up() {
    let (client, platform, mut watch) = signed_up().await;
    let laptop = machine_home(&platform, &Writer::of(&client), "Laptop", false);
    let listed = |w: &Watch| w.homes.iter().any(|h| h.id == laptop.to_string());
    watch.until("the laptop", listed).await;

    tokio::time::pause();
    let pressed_at = Instant::now();
    client.dispatch(paste(laptop, Some("api-token")));
    let words = Some("Couldn't reach Laptop. Try again.");
    let unheard = |w: &Watch| failed(w, laptop).as_deref() == words;
    watch.until("unheard", unheard).await;
    let elapsed = pressed_at.elapsed();
    assert!(
        START_WAIT <= elapsed && elapsed < START_WAIT * 2,
        "{elapsed:?}"
    );
}

/// A flow dismissed while its home's session is closed is cancelled as the
/// next one opens, which sends no start of it.
#[tokio::test]
async fn a_cancel_while_closed_goes_as_a_session_opens() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (received, _) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;

    tokio::time::pause();
    client.dispatch(paste(cloud, Some("api-token")));
    poll_until("the start", async || starts(&received).len() == 1).await;
    let cancel = ToHome::ConnectCancel {
        flow: starts(&received)[0].0,
    };
    platform.servers().lexebots.remove(&cloud);
    watch.until("closed", |w| !online(cloud)(w)).await;
    client.dispatch(Intent::DismissConnection {
        home: cloud.to_string(),
    });
    watch.until("dismissed", |w| flow(w, cloud).is_none()).await;

    let (again, _) = lexebot_heard(&platform, &client, cloud);
    let cancelled = async || again.lock().unwrap().contains(&cancel);
    poll_until("its cancel", cancelled).await;
    assert!(starts(&again).is_empty());
    assert_eq!(cancels(&received), 0);
}

/// A paste of `token`, if any, for the connector at an address, on `home`.
fn paste(home: HomeId, token: Option<&str>) -> Intent {
    Intent::ConnectConnector {
        home: home.to_string(),
        target: ConnectTarget::Address {
            url: "https://tasks.example/mcp".to_owned(),
            name: None,
        },
        token: token.map(Secret::new),
    }
}

fn starting() -> Option<ConnectState> {
    Some(ConnectState::Starting)
}

/// The state of the flow this device runs on `home`, as `w` shows it.
fn flow(w: &Watch, home: HomeId) -> Option<ConnectState> {
    Some(home_connect(w, home)?.flow.as_ref()?.state.clone())
}

/// The words of the flow on `home` that `w` shows failed, if it failed.
fn failed(w: &Watch, home: HomeId) -> Option<String> {
    match flow(w, home)? {
        ConnectState::Failed { error } => Some(error.message),
        _ => None,
    }
}

/// What `watch` shows once it takes every update sent so far.
fn caught_up(watch: &mut Watch) -> &Watch {
    while let Some(Some(update)) = watch.updates.next().now_or_never() {
        watch.apply(update);
    }
    watch
}

/// The starts of connectors' flows that `received` holds, each with its
/// token.
fn starts(
    received: &Mutex<Vec<ToHome>>,
) -> Vec<(ConnectFlowId, Option<String>)> {
    let received = received.lock().unwrap();
    let starts = received.iter().filter_map(|message| match message {
        ToHome::ConnectConnector { flow, token, .. } =>
            Some((*flow, token.as_ref().map(|t| t.expose().to_owned()))),
        _ => None,
    });
    starts.collect()
}

/// How many cancels of flows `received` holds.
fn cancels(received: &Mutex<Vec<ToHome>>) -> usize {
    let received = received.lock().unwrap();
    let cancels = received
        .iter()
        .filter(|message| matches!(message, ToHome::ConnectCancel { .. }));
    cancels.count()
}

/// Brings `home`'s `lexebot` up, as a home that says it has begun each
/// flow sent to it; returns what its sessions receive, and what they are to
/// send.
#[allow(clippy::type_complexity)]
fn lexebot_begins(
    platform: &TestPlatform,
    client: &Client,
    home: HomeId,
) -> (Arc<Mutex<Vec<ToHome>>>, Arc<Mutex<Vec<ToClient>>>) {
    let writer = Writer::of(client);
    let begun = |message: &ToHome| {
        let flow = sessions::started_flow(message)?;
        Some(ToClient::ConnectBegun { flow })
    };
    let lexebot = FakeLexebot {
        psk: writer.agent.derive_session_psk(&home),
        config: HomeSessionConfig {
            home,
            account_pk: *writer.account_key.public_key(),
            paired: None,
        },
        code: None,
        received: Arc::default(),
        sends: Arc::default(),
        greeting: FakeLexebot::greeting(),
        answer: Some(Arc::new(begun)),
    };
    let heard = (lexebot.received.clone(), lexebot.sends.clone());
    platform.servers().lexebots.insert(home, lexebot);
    heard
}
