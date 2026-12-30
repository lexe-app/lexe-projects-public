//! A cloud home that falls asleep while a turn of the user's waits on it,
//! as when its computer goes to sleep mid-turn: the client wakes it for
//! that turn, once, and holds the user's stop of the chat's turns, through
//! its newest request, until that request ends. The stop goes as each of
//! the capable home's sessions opens, once the log has the request.

use lexe_bot_core::session::{Run, RunState};

use super::*;

/// The cloud home of a device signed up with credit, online.
async fn online() -> (Client, Arc<TestPlatform>, Watch, HomeId) {
    let (client, platform, mut watch) = signed_up_with_credit().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    lexebot_up(&platform, &client, home);
    watch.until("online", state_is(home, ONLINE)).await;
    (client, platform, watch, home)
}

/// Sends `text` in `chat`, or a new chat.
fn send(client: &Client, chat: Option<ChatId>, text: &str) {
    client.dispatch(Intent::Send {
        chat: chat.map(|chat| chat.to_string()),
        text: text.to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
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
    send(client, None, text);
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

/// The turns that the stops of `chat` that `home`'s `lexebot` took named.
fn stops_taken(
    platform: &TestPlatform,
    home: HomeId,
    chat: ChatId,
) -> Vec<Option<RecordRef>> {
    let received = platform.servers().lexebots[&home].received.clone();
    let received = received.lock().unwrap();
    let turns = received.iter().filter_map(|message| match message {
        ToHome::Stop { chat: of, turn } if *of == chat => Some(*turn),
        _ => None,
    });
    turns.collect()
}

/// How many stops the device holds.
fn held(client: &Client) -> Option<usize> {
    client
        .inner()
        .read(|state| Some(state.session.account()?.state.held_stops.len()))
}

/// The request that the stop the device holds for `chat` names.
fn held_name(client: &Client, chat: ChatId) -> Option<RecordRef> {
    client
        .inner()
        .read(|state| state.session.account()?.state.held_stop(&chat))
}

/// Waits for the outbox to store the held Stop.
async fn wait_stop_kept(platform: &TestPlatform) {
    poll_until("the held stop is kept", async || {
        let kept = platform.native.load("outbox".into()).await.unwrap();
        let kept = kept.map(|kept| serde_json::from_slice::<Value>(&kept));
        kept.transpose().unwrap().is_some_and(|kept| {
            kept["held_stops"]
                .as_array()
                .is_some_and(|stops| stops.len() == 1)
        })
    })
    .await;
}

/// Waits for a command sent after status and its Stop resend.
async fn focus_seen(
    platform: &TestPlatform,
    client: &Client,
    home: HomeId,
    chat: ChatId,
) {
    client.dispatch(Intent::Focus {
        chat: Some(chat.to_string()),
    });
    let received = platform.servers().lexebots[&home].received.clone();
    poll_until("focus after status", async || {
        received
            .lock()
            .unwrap()
            .contains(&ToHome::Focus { chat: Some(chat) })
    })
    .await;
}

/// Ends `chat`'s turn opened by `re` stopped, as `home` does on another
/// device's stop: writes the chat the turn began, then the ack.
fn end_stopped(
    client: &Client,
    platform: &TestPlatform,
    home: HomeId,
    chat: ChatId,
    re: RecordRef,
) {
    let writer = Writer::of(client);
    let began = Body::Chat {
        chat,
        home,
        title: "Hi".to_owned(),
        model: None,
        effort: None,
        level: None,
        re: None,
    };
    let ack = Body::Ack {
        re,
        outcome: Outcome::Stopped,
        cut: false,
    };
    for body in [began, ack] {
        writer.write(&mut platform.servers(), home.into(), body);
    }
}

/// The request that the newest of `home`'s requests the log has, a `send`,
/// names in `after_stop`.
fn newest_after_stop(
    client: &Client,
    platform: &TestPlatform,
    home: HomeId,
) -> Option<RecordRef> {
    let model = Writer::of(client).read(&platform.servers());
    let newest = model.pending(&home).last().expect("A request");
    let Request::Send { after_stop, .. } = &newest.request else {
        panic!("Not a send");
    };
    *after_stop
}

/// Brings `home`'s `lexebot` up as one older than named stops, whose status
/// says nothing of them.
fn older_up(platform: &TestPlatform, client: &Client, home: HomeId) {
    let mut greeting = FakeLexebot::greeting();
    for message in &mut greeting {
        if let ToClient::Status { stops_through, .. } = message {
            *stops_through = false;
        }
    }
    lexebot_greets(platform, client, home, greeting);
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
#[tokio::test(start_paused = true)]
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
#[tokio::test(start_paused = true)]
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

/// The user's stop stays held once its home's session takes it, the chat
/// showing it stopping: it goes once each session, as the session opens,
/// until the home answers its request, which lets it go.
#[tokio::test(start_paused = true)]
async fn a_held_stop_goes_once_a_session_until_its_turn_ends() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, re) = asked(&client, &platform, home);
    slept(&platform, &mut watch, home).await;
    stopped(&client, &mut watch, chat).await;
    assert_eq!(held(&client), Some(1));

    lexebot_up(&platform, &client, home);
    watch.until("online again", state_is(home, ONLINE)).await;
    let named = async || stops_taken(&platform, home, chat) == [Some(re)];
    poll_until("the stop", named).await;
    // The same stop asked again goes no more this session.
    client.dispatch(Intent::Stop {
        chat: chat.to_string(),
    });
    focus_seen(&platform, &client, home, chat).await;
    assert_eq!(stops_taken(&platform, home, chat), [Some(re)]);
    assert_eq!(held(&client), Some(1));
    assert_eq!(run_in(&watch, chat), Some(RunView::Stopping));

    let sends = platform.servers().lexebots[&home].sends.clone();
    for run in [RunState::Thinking, RunState::Idle] {
        sends.lock().unwrap().push(ToClient::Run(Run {
            chat,
            state: run,
            error: None,
        }));
        poll_until("the run report", async || {
            client.inner().read(|state| {
                let account = state.session.account().unwrap();
                account.state.run_going(&chat) == (run == RunState::Thinking)
            })
        })
        .await;
        assert!(client.inner().read(|state| {
            let account = state.session.account().unwrap();
            account.state.turn_open(&chat)
                && account.state.run(&chat) == RunView::Stopping
        }));
    }

    // An older replacement ignores the target. Keep it for a capable home.
    slept(&platform, &mut watch, home).await;
    older_up(&platform, &client, home);
    watch.until("the older home", state_is(home, ONLINE)).await;
    focus_seen(&platform, &client, home, chat).await;
    assert!(stops_taken(&platform, home, chat).is_empty());

    // The next capable session takes it again.
    slept(&platform, &mut watch, home).await;
    lexebot_up(&platform, &client, home);
    watch
        .until("online once more", state_is(home, ONLINE))
        .await;
    let named = async || stops_taken(&platform, home, chat) == [Some(re)];
    poll_until("the stop again", named).await;

    end_stopped(&client, &platform, home, chat, re);
    let idle = |w: &Watch| run_in(w, chat) == Some(RunView::Idle);
    watch.until("idle", idle).await;
    assert_eq!(held(&client), Some(0));
    assert_eq!(stops_taken(&platform, home, chat), [Some(re)]);
}

/// The user's stop names the chat's newest request: after two sends in a
/// chat on a home asleep, it is held naming the second. A session that
/// opens while the outbox has both takes no stop, and the stop goes,
/// naming the second, once the log has them.
#[tokio::test(start_paused = true)]
async fn a_stop_names_the_chats_newest_request() {
    let (client, platform, mut watch, home) = online().await;
    slept(&platform, &mut watch, home).await;
    platform.servers().hold_appends = true;
    send(&client, None, "Hi");
    watch.until("the new chat", |w| w.chats.len() == 1).await;
    let chat = watch.chats[0].id.parse::<ChatId>().unwrap();
    send(&client, Some(chat), "And this");
    stopped(&client, &mut watch, chat).await;
    assert_eq!(held(&client), Some(1));

    lexebot_up(&platform, &client, home);
    watch.until("online again", state_is(home, ONLINE)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(stops_taken(&platform, home, chat).is_empty());
    assert_eq!(run_in(&watch, chat), Some(RunView::Stopping));

    platform.servers().hold_appends = false;
    let writer = Writer::of(&client);
    let logged = |s: &Servers| writer.read(s).pending(&home).count() == 2;
    servers_hold(&platform, "both logged", logged).await;
    let model = writer.read(&platform.servers());
    let second = model.pending(&home).last().unwrap().re;
    let named = async || stops_taken(&platform, home, chat) == [Some(second)];
    poll_until("the stop", named).await;
    assert_eq!(held_name(&client, chat), Some(second));
}

/// The user's stop names the chat's newest request at the press, though
/// another device's message reaches the log before it: held while the
/// outbox has its request, the stop keeps that name, and goes naming it
/// once the log has the request.
#[tokio::test(start_paused = true)]
async fn a_held_stop_keeps_its_name_past_another_devices_message() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, first) = asked(&client, &platform, home);
    slept(&platform, &mut watch, home).await;

    // Sync can't read her message while it awaits an append. Delay the
    // outbox store's completion so sync can keep reading the socket.
    let (release, held) = oneshot::channel();
    *platform.clearing.hold_outbox.lock().unwrap() = Some(held);
    send(&client, Some(chat), "And this");
    let mine = client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        account.state.outbox.last().unwrap().record.as_ref()
    });
    stopped(&client, &mut watch, chat).await;
    assert_eq!(held_name(&client, chat), Some(mine));

    let writer = Writer::of(&client);
    let request = Request::Send {
        text: "Hers".to_owned(),
        attachments: Vec::new(),
        tz: None,
        after_stop: None,
        continues: false,
    };
    let hers = Body::Request {
        home,
        chat: Some(chat),
        request,
        run: None,
        trial: None,
    };
    let hers = writer.write(&mut platform.servers(), Writer::device(), hers);
    poll_until("hers read", async || {
        client.inner().read(|state| {
            let account = state.session.account().expect("Unlocked");
            let pending = account.state.model.pending(&home);
            pending.map(|p| p.re).eq([first, hers])
        })
    })
    .await;
    assert!(client.inner().read(|state| {
        let account = state.session.account().expect("Unlocked");
        let mut outbox = account.state.outbox.iter();
        outbox.any(|m| !m.kept && m.record.as_ref() == mine)
    }));
    assert_eq!(held_name(&client, chat), Some(mine));
    watch.apply_sent();
    assert_eq!(run_in(&watch, chat), Some(RunView::Stopping));

    release.send(()).unwrap();
    let logged = |s: &Servers| writer.read(s).pending(&home).count() == 3;
    servers_hold(&platform, "all logged", logged).await;
    let model = writer.read(&platform.servers());
    let logged = model.pending(&home).map(|p| p.re).collect::<Vec<_>>();
    assert_eq!(logged, [first, hers, mine]);
    lexebot_up(&platform, &client, home);
    let taken = async || stops_taken(&platform, home, chat) == [Some(mine)];
    poll_until("the stop", taken).await;
}

/// A second press, after another message of the user's, moves the held
/// stop to that newer request.
#[tokio::test(start_paused = true)]
async fn a_second_stop_names_the_newer_request() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, first) = asked(&client, &platform, home);
    slept(&platform, &mut watch, home).await;
    stopped(&client, &mut watch, chat).await;
    assert_eq!(held_name(&client, chat), Some(first));

    send(&client, Some(chat), "And this");
    let writer = Writer::of(&client);
    let logged = |s: &Servers| writer.read(s).pending(&home).count() == 2;
    servers_hold(&platform, "both logged", logged).await;
    let model = writer.read(&platform.servers());
    let second = model.pending(&home).last().unwrap().re;
    client.dispatch(Intent::Stop {
        chat: chat.to_string(),
    });
    let moved = async || held_name(&client, chat) == Some(second);
    poll_until("the hold moved", moved).await;

    lexebot_up(&platform, &client, home);
    let named = async || stops_taken(&platform, home, chat) == [Some(second)];
    poll_until("the stop", named).await;
}

/// A home that doesn't say it stops through a named request reads a stop
/// as one of the turn open. It gets one send while the device keeps
/// showing Stopping, and a capable home can still retry the named stop.
#[tokio::test(start_paused = true)]
async fn an_older_home_takes_a_held_stop_once() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, re) = asked(&client, &platform, home);
    slept(&platform, &mut watch, home).await;
    stopped(&client, &mut watch, chat).await;

    older_up(&platform, &client, home);
    let named = async || stops_taken(&platform, home, chat) == [Some(re)];
    poll_until("the stop", named).await;
    wait_stop_kept(&platform).await;
    assert_eq!(run_in(&watch, chat), Some(RunView::Stopping));

    slept(&platform, &mut watch, home).await;
    let (client, mut watch) = restarted(client, watch, &platform).await;
    watch
        .until("stopping after restart", |w| {
            run_in(w, chat) == Some(RunView::Stopping)
        })
        .await;
    older_up(&platform, &client, home);
    watch.until("online again", state_is(home, ONLINE)).await;
    focus_seen(&platform, &client, home, chat).await;
    assert!(stops_taken(&platform, home, chat).is_empty());

    slept(&platform, &mut watch, home).await;
    lexebot_up(&platform, &client, home);
    poll_until("the named stop", named).await;
    end_stopped(&client, &platform, home, chat, re);
    watch
        .until("idle", |w| run_in(w, chat) == Some(RunView::Idle))
        .await;
}

/// A stop pressed while the outbox has the chat's newest request stops the
/// turn that the log has at once, unheld, and the held stop goes, naming
/// the newest, once the log has it.
#[tokio::test(start_paused = true)]
async fn a_stop_ahead_of_its_request_stops_the_logged_turn_at_once() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, first) = asked(&client, &platform, home);
    platform.servers().hold_appends = true;
    send(&client, Some(chat), "And this");
    stopped(&client, &mut watch, chat).await;
    let unheld = async || stops_taken(&platform, home, chat) == [Some(first)];
    poll_until("the logged turn's stop", unheld).await;
    let named = held_name(&client, chat);
    assert_ne!(named, Some(first));

    platform.servers().hold_appends = false;
    let writer = Writer::of(&client);
    let logged = |s: &Servers| writer.read(s).pending(&home).count() == 2;
    servers_hold(&platform, "both logged", logged).await;
    let model = writer.read(&platform.servers());
    let second = model.pending(&home).last().unwrap().re;
    assert_eq!(named, Some(second));
    let both = [Some(first), Some(second)];
    let taken = async || stops_taken(&platform, home, chat) == both;
    poll_until("the held stop", taken).await;
}

/// A message sent while the user's stop of its chat is held names the
/// stop's request, as word of the stop for a home that missed it; one sent
/// once the stop is let go names none.
#[tokio::test(start_paused = true)]
async fn a_send_while_a_stop_is_held_names_its_request() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, re) = asked(&client, &platform, home);
    stopped(&client, &mut watch, chat).await;
    let writer = Writer::of(&client);
    let logged = |s: &Servers| writer.read(s).pending(&home).count() == 2;

    send(&client, Some(chat), "And this");
    servers_hold(&platform, "the message logged", logged).await;
    assert_eq!(newest_after_stop(&client, &platform, home), Some(re));

    end_stopped(&client, &platform, home, chat, re);
    poll_until("the stop let go", async || held(&client) == Some(0)).await;
    send(&client, Some(chat), "And more");
    servers_hold(&platform, "the next logged", logged).await;
    assert_eq!(newest_after_stop(&client, &platform, home), None);
}

/// A stop of a chat with no request unanswered names none.
#[tokio::test(start_paused = true)]
async fn a_stop_of_an_idle_chat_names_no_request() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, re) = asked(&client, &platform, home);
    end_stopped(&client, &platform, home, chat, re);
    let idle = |w: &Watch| run_in(w, chat) == Some(RunView::Idle);
    watch.until("idle", idle).await;

    client.dispatch(Intent::Stop {
        chat: chat.to_string(),
    });
    let plain = async || stops_taken(&platform, home, chat) == [None];
    poll_until("the stop", plain).await;
    assert_eq!(held(&client), Some(0));
}

/// A held stop whose request the log refuses is let go: the chat shows it
/// stopping no more, and the home's session takes no stop.
#[tokio::test(start_paused = true)]
async fn a_held_stop_of_a_refused_request_is_let_go() {
    let (client, platform, mut watch, home) = online().await;
    slept(&platform, &mut watch, home).await;
    platform.servers().hold_appends = true;
    send(&client, None, "Hi");
    watch.until("the new chat", |w| w.chats.len() == 1).await;
    let chat = watch.chats[0].id.parse::<ChatId>().unwrap();
    stopped(&client, &mut watch, chat).await;

    // Another device's new chat of the same ID lands first, so the log
    // refuses this device's.
    let request = Request::NewChat {
        chat,
        text: "Hers".to_owned(),
        attachments: Vec::new(),
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
    };
    let hers = Body::Request {
        home,
        chat: None,
        request,
        run: None,
        trial: None,
    };
    let writer = Writer::of(&client);
    writer.write(&mut platform.servers(), Writer::device(), hers);
    platform.servers().hold_appends = false;
    poll_until("the stop let go", async || held(&client) == Some(0)).await;
    let stopping = |w: &Watch| run_in(w, chat) == Some(RunView::Stopping);
    watch.until("not stopping", |w| !stopping(w)).await;

    lexebot_up(&platform, &client, home);
    watch.until("online again", state_is(home, ONLINE)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(stops_taken(&platform, home, chat).is_empty());
}

/// A held stop whose request its home's retiring cancels is let go: the
/// chat shows it stopping no more.
#[tokio::test(start_paused = true)]
async fn a_held_stop_of_a_retired_homes_request_is_let_go() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, _) = asked(&client, &platform, home);
    slept(&platform, &mut watch, home).await;
    stopped(&client, &mut watch, chat).await;

    let writer = Writer::of(&client);
    {
        let mut servers = platform.servers();
        let retired = Home {
            retired: true,
            ..writer.read(&servers).home(&home).unwrap().clone()
        };
        writer.write(&mut servers, Writer::device(), Body::Home(retired));
    }
    poll_until("the stop let go", async || held(&client) == Some(0)).await;
    let stopping = |w: &Watch| run_in(w, chat) == Some(RunView::Stopping);
    watch.until("not stopping", |w| !stopping(w)).await;
}

/// A stop of a turn whose request the outbox still has is held, the chat
/// showing it stopping though the home's session is open, until the log
/// has the request: the session then takes it once, naming the turn, and
/// it stays held.
#[tokio::test(start_paused = true)]
async fn a_held_stop_waits_for_its_request_to_be_logged() {
    let (client, platform, mut watch, home) = online().await;
    platform.servers().hold_appends = true;
    send(&client, None, "Hi");
    watch.until("the new chat", |w| w.chats.len() == 1).await;
    let chat = watch.chats[0].id.parse::<ChatId>().unwrap();
    stopped(&client, &mut watch, chat).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(state_is(home, ONLINE)(&watch));
    assert_eq!(run_in(&watch, chat), Some(RunView::Stopping));
    assert!(stops_taken(&platform, home, chat).is_empty());
    assert_eq!(held(&client), Some(1));

    platform.servers().hold_appends = false;
    let writer = Writer::of(&client);
    let logged = |s: &Servers| writer.read(s).pending(&home).count() == 1;
    servers_hold(&platform, "the logged request", logged).await;
    let (_, re) = asked(&client, &platform, home);
    let taken = async || !stops_taken(&platform, home, chat).is_empty();
    poll_until("the stop", taken).await;
    assert_eq!(stops_taken(&platform, home, chat), [Some(re)]);
    assert_eq!(held(&client), Some(1));
}

/// A held stop ends with its turn, as when another device's stop ended it:
/// the chat shows idle, and the home's next session takes no stop.
#[tokio::test(start_paused = true)]
async fn a_held_stop_ends_with_its_turn() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, re) = asked(&client, &platform, home);
    slept(&platform, &mut watch, home).await;
    stopped(&client, &mut watch, chat).await;

    // The home ends the turn stopped, as on another device's stop.
    end_stopped(&client, &platform, home, chat, re);
    let idle = |w: &Watch| run_in(w, chat) == Some(RunView::Idle);
    watch.until("idle", idle).await;
    assert_eq!(held(&client), Some(0));

    lexebot_up(&platform, &client, home);
    watch.until("online again", state_is(home, ONLINE)).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(stops_taken(&platform, home, chat).is_empty());
}

/// A held stop outlives the app: started again, the device shows the chat
/// stopping, and the home's session takes the stop as it opens, naming the
/// turn.
#[tokio::test(start_paused = true)]
async fn a_held_stop_outlives_a_restart() {
    let (client, platform, mut watch, home) = online().await;
    sent(&client, &platform, home, "Hi", 1).await;
    let (chat, re) = asked(&client, &platform, home);
    slept(&platform, &mut watch, home).await;
    stopped(&client, &mut watch, chat).await;
    wait_stop_kept(&platform).await;

    let (client, mut watch) = restarted(client, watch, &platform).await;
    let stopping = |w: &Watch| run_in(w, chat) == Some(RunView::Stopping);
    watch.until("stopping again", stopping).await;
    lexebot_up(&platform, &client, home);
    let named = async || stops_taken(&platform, home, chat) == [Some(re)];
    poll_until("the stop", named).await;
}
