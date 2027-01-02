//! A home that halted: how it and what waits for it show, starting it over,
//! and what the client refuses it.

use lexe_bot_core::{
    ids::ConnectorId,
    log::{Connector, ConnectorState},
};

use super::*;
use crate::view::{ConnectTarget, HaltView};

/// Why the fake home halts, in `lexebot`'s words.
const CHANGED_LOG: &str = "lexe.bot's server sent a copy of your chats that \
                           doesn't match the copy it sent before";

/// A ready home's status, running nothing, that says it halted for `why`,
/// or not.
fn status(why: Option<&str>) -> ToClient {
    ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox: None,
        lexebot: None,
        update: None,
        halted: why.map(str::to_owned),
        disk: None,
        changes_files: false,
        checks_writes: false,
        watches_files: false,
        has_trash: false,
        sets_secret_uses: false,
        stops_through: false,
        sets_effort: false,
        selects_model: false,
        shares_files: false,
        enforces_tee_only: false,
        incognito: false,
        no_computer: false,
        privacy_edit: None,
        reaches_outside_tee: false,
        enclaves: None,
    }
}

/// How a home that halted for [`CHANGED_LOG`] shows.
fn halted_home() -> HomeState {
    HomeState::Halted { halt: halt() }
}

/// The core's words for a home that halted for [`CHANGED_LOG`].
fn halt() -> HaltView {
    HaltView {
        title: "Cloud stopped to keep your chats safe".to_owned(),
        body: format!(
            "{CHANGED_LOG}. Cloud runs nothing until you restart it with the \
             server's copy."
        ),
        action: "Restart Cloud".to_owned(),
        confirm: "Restart Cloud with the server's copy of your chats? If you \
                  don't know why the server's copy changed, contact Lexe \
                  first."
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
        effort: None,
        level: None,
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
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    }
}

/// Waits until `received` holds a `start_over`.
async fn start_over_sent(received: &Mutex<Vec<ToHome>>) {
    let sent = || received.lock().unwrap().contains(&ToHome::StartOver);
    poll_until("start over sent", async || sent()).await;
}

/// A home shows halted while its status says so, and so does the run of
/// each request that waits for it, a new chat's and a message's. A status
/// that no longer says so shows the home online, and the requests thinking.
#[tokio::test(start_paused = true)]
async fn shows_a_halted_home_as_halted() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let chat = chat_on(&client, &platform, cloud);
    let (_, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    client.dispatch(send(Some(chat)));
    client.dispatch(send(None));
    let thinking = vec![RunView::Thinking; 2];
    watch.until("thinking", |w| runs(w) == thinking).await;

    sends.lock().unwrap().push(status(Some(CHANGED_LOG)));
    let halted = state_is(cloud, halted_home());
    let halted_runs = vec![RunView::Halted; 2];
    watch
        .until("halted", |w| halted(w) && runs(w) == halted_runs)
        .await;

    sends.lock().unwrap().push(status(None));
    let online = state_is(cloud, ONLINE);
    watch
        .until("online again", |w| online(w) && runs(w) == thinking)
        .await;
}

/// A cloud home that wakes halted shows so, and once asleep again, asleep:
/// the device knows nothing of a halt until the home wakes.
#[tokio::test(start_paused = true)]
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

/// A halted home whose session closes never shows online: the update that
/// forgets its halt shows it connecting.
#[tokio::test(start_paused = true)]
async fn never_shows_a_halted_home_online_as_it_closes() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (_, sends) = lexebot_heard(&platform, &client, cloud);
    sends.lock().unwrap().push(status(Some(CHANGED_LOG)));
    watch.until("halted", state_is(cloud, halted_home())).await;

    platform.servers().lexebots.remove(&cloud);
    let (online, asleep) = (online(cloud), state_is(cloud, HomeState::Asleep));
    let shown_online = Cell::new(false);
    watch
        .until("asleep", |w| {
            shown_online.set(shown_online.get() || online(w));
            asleep(w)
        })
        .await;
    assert!(!shown_online.get());
}

/// `start_over` goes on the halted home's open session, and the home shows
/// connecting until it is up again, not asleep while its `lexebot` starts
/// again. A message sent before the halt then runs.
#[tokio::test(start_paused = true)]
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
#[tokio::test(start_paused = true)]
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

    let why = "This home hasn't stopped, so there is nothing to restart";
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

/// A start over asked of a cloud home asleep rides the wake that it asks
/// for: once that wake fails, a later one, by a focus, sends none.
#[tokio::test(start_paused = true)]
async fn drops_a_start_over_whose_wake_failed() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let unreachable = ErrorResponse::new(BotErrorKind::Connect, "unreachable");
    platform.servers().refuse_provision = Some((503, unreachable));
    client.dispatch(Intent::StartOver {
        home: cloud.to_string(),
    });
    let failed = |w: &Watch| {
        let shown = w.homes.iter().find(|h| h.id == cloud.to_string());
        matches!(shown.map(|h| &h.state), Some(HomeState::Failed { .. }))
    };
    watch.until("failed", failed).await;

    platform.servers().refuse_provision = None;
    client.dispatch(Intent::Focus { chat: None });
    provisioned(&platform, 1).await;
    let (received, _) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let received = received.lock().unwrap();
    assert!(!received.contains(&ToHome::StartOver), "{received:?}");
}

/// A start over that its home neither refuses nor acts on, as a `lexebot`
/// that doesn't know it, shows connecting for the start's grace, then the
/// home as its status says.
#[tokio::test(start_paused = true)]
async fn ends_a_start_over_its_home_ignores() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    sends.lock().unwrap().push(status(Some(CHANGED_LOG)));
    let halted = state_is(cloud, halted_home());
    watch.until("halted", &halted).await;

    client.dispatch(Intent::StartOver {
        home: cloud.to_string(),
    });
    let connecting = state_is(cloud, HomeState::Connecting);
    watch.until("starting over", &connecting).await;
    start_over_sent(&received).await;
    let left = Cell::new(false);
    let waits = watch.until("never", |w| {
        left.set(left.get() || !connecting(w));
        false
    });
    let _ = tokio::time::timeout(Duration::from_millis(1500), waits).await;
    assert!(!left.get(), "{:?}", watch.homes);
    watch.until("halted again", &halted).await;
}

/// Each act that would ask something new of a halted home is refused in the
/// halt's words, and writes nothing; a watch, a stop, a listing of its
/// files, a disconnect and a connector's removal still go.
#[tokio::test(start_paused = true)]
async fn refuses_new_acts_on_a_halted_home() {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let (chat, call) = writer.routine_waits(&mut platform.servers(), cloud);
    let model = writer.read(&platform.servers());
    let user = model.node(&call).unwrap().node.parent.unwrap();
    let routine = model.routines().next().unwrap().id;
    // The routine's run, the chat's open turn, which the stop names.
    let run = model.pending(&cloud).next().unwrap().re;
    let connection = Connection {
        id: ConnectionId::from_array([1; 16]),
        home: cloud,
        provider: WireProvider::Google,
        address: "user@gmail.com".to_owned(),
        grants: vec![WireGrant::Mail],
        state: WireConnectionState::Connected,
    };
    let connector = Connector {
        id: ConnectorId::from_array([2; 16]),
        home: cloud,
        server: "https://mcp.hey.com/mcp".to_owned(),
        name: "HEY".to_owned(),
        listed: Some("hey".to_owned()),
        tools: Vec::new(),
        state: ConnectorState::Connected,
        rest: serde_json::Map::new(),
    };
    // Written before the connection, so it shows by the time that does.
    let body = Body::Connector {
        connector: connector.clone(),
        re: None,
    };
    writer.write(&mut platform.servers(), cloud.into(), body);
    let body = Body::Connection {
        connection: connection.clone(),
        re: None,
    };
    writer.write(&mut platform.servers(), cloud.into(), body);
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    sends.lock().unwrap().push(status(Some(CHANGED_LOG)));
    let halted = state_is(cloud, halted_home());
    let connected = |w: &Watch| {
        let home = w.homes.iter().find(|h| h.id == cloud.to_string());
        home.is_some_and(|home| !home.connections.is_empty())
    };
    watch.until("halted", |w| halted(w) && connected(w)).await;

    let logged = || platform.servers().logs[&writer.account].len();
    let before = logged();
    let errors = watch.errors.len();
    let (home, chat_id) = (cloud.to_string(), chat.to_string());
    let refused = [
        send(Some(chat)),
        send(None),
        Intent::Edit {
            chat: chat_id.clone(),
            node: user.to_string(),
            text: "Edited".to_owned(),
        },
        Intent::Regenerate {
            chat: chat_id.clone(),
            node: call.to_string(),
        },
        Intent::Rewind {
            chat: chat_id.clone(),
            node: user.to_string(),
        },
        Intent::ShowBranch {
            chat: chat_id.clone(),
            node: call.to_string(),
        },
        Intent::Fork {
            chat: chat_id.clone(),
            node: None,
        },
        Intent::Rename {
            chat: chat_id.clone(),
            title: "Renamed".to_owned(),
        },
        Intent::SetModel {
            chat: chat_id.clone(),
            model: "glm-5.3".to_owned(),
        },
        Intent::SetEffort {
            chat: chat_id.clone(),
            effort: Some("high".to_owned()),
        },
        Intent::Approve {
            chat: chat_id.clone(),
            call: call.to_string(),
            allow: true,
        },
        Intent::SaveRoutine {
            id: Some(routine.to_string()),
            home: home.clone(),
            schedule: ScheduleView::At {
                at: 1_800_000_000_000,
            },
            prompt: "Later".to_owned(),
            name: None,
            posts: Some(RoutineChatView::Fresh),
            enabled: false,
            auto: false,
        },
        Intent::DeleteRoutine {
            id: routine.to_string(),
        },
        Intent::Connect {
            home: home.clone(),
            provider: ConnectionProvider::Google,
            grants: vec![Grant::Mail],
            opening: None,
            first_chat_model: None,
            first_chat_effort: None,
            first_chat_names_effort: false,
        },
        Intent::ConnectConnector {
            home: home.clone(),
            target: ConnectTarget::Listed {
                key: "hey".to_owned(),
            },
            token: None,
        },
    ];
    let n = refused.len();
    for intent in refused {
        client.dispatch(intent);
    }
    watch
        .until("refused", |w| w.errors.len() >= errors + n)
        .await;
    let HaltView { title, body, .. } = halt();
    let words = ErrorView::new(ErrorKind::Other, format!("{title}. {body}"));
    assert_eq!(watch.errors[errors..], vec![words; n]);

    client.dispatch(Intent::OpenChat {
        chat: Some(chat_id.clone()),
    });
    client.dispatch(Intent::Stop { chat: chat_id });
    client.dispatch(Intent::ListFiles {
        home: home.clone(),
        path: String::new(),
    });
    client.dispatch(Intent::Disconnect {
        home: home.clone(),
        connection: connection.id.to_string(),
    });
    client.dispatch(Intent::RemoveConnector {
        home,
        connector: connector.id.to_string(),
    });
    let went = || {
        let received = received.lock().unwrap();
        received.contains(&ToHome::Watch { chat: Some(chat) })
            && received.contains(&ToHome::Stop {
                chat,
                turn: Some(run),
            })
            && received
                .iter()
                .any(|message| matches!(message, ToHome::ListFiles { .. }))
    };
    poll_until("sent", async || went()).await;
    poll_until("the requests", async || logged() > before + 1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(logged(), before + 2);
    let model = writer.read(&platform.servers());
    let pending = model.pending(&cloud).map(|pending| &pending.request);
    let pending = pending.collect::<Vec<_>>();
    let removal = Request::RemoveConnector {
        connector: connector.id,
    };
    assert!(pending.contains(&&removal), "{pending:?}");
    let disconnect = |r: &&Request| matches!(r, Request::Disconnect { .. });
    assert!(pending.iter().any(disconnect), "{pending:?}");
}
