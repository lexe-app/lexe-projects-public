//! Clients: through the relay, mid-stream and pairing, and on the local
//! socket.

use std::{fs, time::Instant};

use axum::extract::ws;
use futures_util::{SinkExt, StreamExt, future};
use lexe_bot_agent::{agent::AgentHarness, test_utils::endpoint::Reply};
use lexe_bot_core::{
    api::TokenMessage,
    ids::WriterId,
    log::{Body, HomeKind, Mode, Outcome},
    session::{
        Abilities, ClientEvent, ClientSession, PairingCode, RunState,
        SandboxState, ToClient, ToHome,
    },
    version::Software,
};
use lexe_crypto::{ed25519, rng::RngExt};
use serde_json::json;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, tungstenite::Message,
};

use super::*;
use crate::{
    cli::Connection,
    local::{LocalReply, LocalRequest, ToCli},
    relay,
    start::MachineFiles,
    test_utils::backend::Route,
    time,
};

/// A client of the home through the relay, as a device of the account.
pub(super) struct RelayClient {
    socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    session: ClientSession,
}

impl RelayClient {
    pub(super) async fn connect(
        world: &World,
        device_key: ed25519::KeyPair,
    ) -> Self {
        Self::connect_with(world, device_key, Abilities::default()).await
    }

    /// Connects as a client whose auth says it does what `abilities` says.
    pub(super) async fn connect_with(
        world: &World,
        device_key: ed25519::KeyPair,
        abilities: Abilities,
    ) -> Self {
        let home = world.home;
        let socket = Self::open(world).await;
        let psk = world.account.agent_secret().derive_session_psk(&home);
        let session = ClientSession::new(
            &mut SysRng::new(),
            &psk,
            &home,
            world.account.account_key(),
            device_key,
            Software::this_build(Software::WEB, "web"),
            abilities,
        );
        let mut client = Self { socket, session };
        client.flush().await;
        client
    }

    /// A client's end of the relay to the home, which says nothing yet.
    async fn open(world: &World) -> WebSocketStream<MaybeTlsStream<TcpStream>> {
        let home = world.home;
        world
            .until("the relay", |_| {
                world.backend.relay_connected(&home).then_some(())
            })
            .await;
        let url = world.backend.url.replacen("http", "ws", 1);
        let url = format!("{url}/v1/relay/client?home={home}");
        let (mut socket, _) =
            tokio_tungstenite::connect_async(url).await.unwrap();
        let token = TokenMessage {
            token: world.backend.token(),
            client: None,
        };
        let token = serde_json::to_string(&token).unwrap();
        socket.send(Message::text(token)).await.unwrap();
        socket
    }

    async fn flush(&mut self) {
        for message in self.session.outgoing() {
            let message = Message::Binary(message.into());
            self.socket.send(message).await.unwrap();
        }
    }

    /// The session's next event.
    pub(super) async fn event(&mut self) -> ClientEvent {
        let next = async {
            loop {
                let message = self.socket.next().await.unwrap().unwrap();
                let Message::Binary(data) = message else {
                    continue;
                };
                let event = self.session.recv(&data).unwrap();
                self.flush().await;
                if let Some(event) = event {
                    return event;
                }
            }
        };
        tokio::time::timeout(PATIENCE, next)
            .await
            .expect("An event")
    }

    /// The next message from the home that `pick` takes.
    pub(super) async fn message<T>(
        &mut self,
        pick: impl Fn(&ToClient) -> Option<T>,
    ) -> T {
        loop {
            if let ClientEvent::Message(message) = self.event().await
                && let Some(picked) = pick(&message)
            {
                return picked;
            }
        }
    }

    pub(super) async fn send(&mut self, message: ToHome) {
        self.session.send(&message).unwrap();
        self.flush().await;
    }

    pub(super) async fn pair(&mut self, code: &str) {
        self.session.pair(&mut SysRng::new(), code).unwrap();
        self.flush().await;
    }
}

pub(super) fn device_key() -> ed25519::KeyPair {
    ed25519::KeyPair::from_seed(&device_seed())
}

fn device_seed() -> [u8; 32] {
    SysRng::new().gen_bytes()
}

/// Whether `socket` is seen to close before `deadline`.
async fn closes(
    socket: &mut WebSocketStream<MaybeTlsStream<TcpStream>>,
    deadline: tokio::time::Instant,
) -> bool {
    let closed = async {
        loop {
            match socket.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => return,
                Some(Ok(_)) => (),
            }
        }
    };
    // `timeout_at` polls its future before checking the deadline, so a
    // test that runs late would count a close that came after `deadline`.
    tokio::time::timeout_at(deadline, closed).await.is_ok()
        && tokio::time::Instant::now() < deadline
}

/// The relay's sessions are bounded: once 16 haven't passed their `Auth`,
/// another `Open` is closed at once, each of them is closed at its
/// deadline, and a client that authenticates still gets in.
#[tokio::test(flavor = "multi_thread")]
async fn relay_sessions_are_bounded() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let opened = tokio::time::Instant::now();
    let mut sockets = Vec::new();
    for _ in 0..17 {
        sockets.push(RelayClient::open(&world).await);
    }

    // A session's deadline starts at its `Open`, so none ends before
    // `AUTH_DEADLINE` has passed since `opened`, and a socket seen closed
    // by then was turned away by the cap. The backend may forward the
    // `Open`s out of order, so that can be any one of them.
    let by = opened + relay::AUTH_DEADLINE;
    assert!(tokio::time::Instant::now() < by, "Opening took too long");
    let turned_away =
        future::join_all(sockets.iter_mut().map(|s| closes(s, by))).await;
    assert_eq!(turned_away.iter().filter(|closed| **closed).count(), 1);
    for (socket, turned_away) in sockets.iter_mut().zip(turned_away) {
        assert!(turned_away || closes(socket, by + PATIENCE).await);
    }

    let mut client = RelayClient::connect(&world, device_key()).await;
    assert!(matches!(client.event().await, ClientEvent::Open));
    running.stop().await;
}

/// A later relay's messages to the home, one of a type it doesn't know and
/// one of text, are skipped, and the relay goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_later_relays_messages_are_skipped() {
    let world = World::new(HomeKind::Cloud).await;
    let later = [&9u32.to_be_bytes()[..], &[3], b"later"].concat();
    let text = r#"{"notice":{"kind":"later"}}"#;
    world.backend.open_relay_with(vec![
        ws::Message::Binary(later.into()),
        ws::Message::Text(text.into()),
    ]);
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::connect(&world, device_key()).await;
    assert!(matches!(client.event().await, ClientEvent::Open));
    assert_eq!(world.backend.calls(Route::Relay), 1);
    running.stop().await;
}

/// A connection to the local socket that says nothing is hung up on.
#[tokio::test(flavor = "multi_thread")]
async fn the_local_socket_hangs_up_on_silence() {
    use tokio::io::{AsyncBufReadExt, BufReader};

    let world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(Vec::new()).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let stream = tokio::net::UnixStream::connect(&socket).await.unwrap();
    let mut lines = BufReader::new(stream).lines();
    let read_all =
        async { while lines.next_line().await.unwrap().is_some() {} };
    let hung_up = tokio::time::timeout(Duration::from_secs(2), read_all);
    assert!(hung_up.await.is_ok());
    running.stop().await;
}

/// A client that starts watching mid-reply gets the reply so far, then the
/// rest.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_connects_mid_stream() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(vec![vec![say("Hello there friend")]]).await;
    // The prompt, then the chat and its user node, go in; the reply waits.
    world.backend.hold_after(3);
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.backend.wait_held().await;

    let mut client = RelayClient::connect(&world, device_key()).await;
    assert_eq!(client.event().await, ClientEvent::Open);
    let runs = client
        .message(|message| match message {
            ToClient::Status { runs, .. } => Some(runs.clone()),
            _ => None,
        })
        .await;
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].chat, runs[0].state), (c, RunState::Thinking));

    client.send(ToHome::Watch { chat: Some(c) }).await;
    let text = client
        .message(|message| match message {
            ToClient::Delta { chat, text, .. } if *chat == c =>
                Some(text.clone()),
            _ => None,
        })
        .await;
    assert_eq!(text, "Hello there friend");

    world.backend.release();
    let node = client
        .message(|message| match message {
            ToClient::Item { chat, node } if *chat == c => Some(*node),
            _ => None,
        })
        .await;
    world.answered(new).await;
    assert_eq!(head(&world.model(), &c), Some(node));
    client
        .message(|message| match message {
            ToClient::Run(run) if run.state == RunState::Idle => Some(()),
            _ => None,
        })
        .await;
    running.stop().await;
}

/// A device that starts watching while a response streams 2,000 calls gets
/// what the response keeps open, which fits its queue, and stays connected
/// to the turn's end.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_watching_many_calls_stays_connected() {
    let mut world = World::new(HomeKind::Cloud).await;
    let ids = (0..2000).map(|n| format!("c{n}")).collect::<Vec<_>>();
    let ls = "{\"command\": \"ls\"}";
    let calls = ids
        .iter()
        .map(|id| (id.as_str(), "shell", ls))
        .collect::<Vec<_>>();
    let Reply::Stream(mut first) = Reply::calls("", &calls) else {
        unreachable!("Streams");
    };
    // The response's end waits, after a word that shows its calls came.
    let rest = first.split_off(first.len() - 2);
    let said = json!({ "index": 0, "delta": { "content": "All called" } });
    first.push(json!({ "choices": [said] }));
    let endpoint = ScriptedEndpoint::start([Reply::Held(first, rest)]).await;
    let running = world.start_agent(&endpoint).await;
    let c = chat_id();
    // A client with room for the whole stream follows it.
    let (tx, mut follows) = mpsc::channel(1 << 20);
    let hub = &running.home.hub;
    hub.watch(hub.connect(tx), Some(c));
    world.new_chat(c, "Call them all");
    let called = async {
        loop {
            let (_, message) = follows.recv().await.expect("Connected");
            if let Outbound::Session(ToClient::Delta {
                field: DeltaField::Text,
                ..
            }) = message
            {
                return;
            }
        }
    };
    tokio::time::timeout(PATIENCE, called).await.unwrap();

    let mut device = RelayClient::connect(&world, device_key()).await;
    assert_eq!(device.event().await, ClientEvent::Open);
    device.send(ToHome::Watch { chat: Some(c) }).await;
    let call = |message: &ToClient| {
        matches!(
            message,
            ToClient::Delta {
                field: DeltaField::ToolName,
                ..
            }
        )
    };
    for _ in 0..AgentHarness::MAX_CALLS {
        device.message(|message| call(message).then_some(())).await;
    }
    running.home.stop(c, None);
    let more = device
        .message(|message| match message {
            ToClient::Run(run) if run.state == RunState::Idle => Some(false),
            message => call(message).then_some(true),
        })
        .await;
    assert!(!more, "More calls than the most a response makes");
    running.stop().await;
}

/// A person's focus on a client puts the home in use.
#[tokio::test(flavor = "multi_thread")]
async fn a_focus_puts_the_home_in_use() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let home = running.home.clone();
    let mut client = RelayClient::connect(&world, device_key()).await;
    assert_eq!(client.event().await, ClientEvent::Open);
    assert!(!home.in_use.at(Instant::now()));

    client.send(ToHome::Focus { chat: None }).await;
    world
        .until("in use", |_| home.in_use.at(Instant::now()).then_some(()))
        .await;
    running.stop().await;
}

/// A machine home pairs a device that has its code, and only that one.
#[tokio::test(flavor = "multi_thread")]
async fn pairing() {
    let world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(Vec::new()).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let mut local = Connection::open(&socket).await.unwrap();
    local.send(LocalRequest::Pair).await.unwrap();
    let code = loop {
        if let Some(ToCli::Local(LocalReply::PairCode { code, .. })) =
            local.recv().await.unwrap()
        {
            break code;
        }
    };

    // An unpaired device may only pair.
    let seed = device_seed();
    let device = ed25519::KeyPair::from_seed(&seed);
    let mut client = RelayClient::connect(&world, device).await;
    assert_eq!(client.event().await, ClientEvent::Open);
    assert_eq!(client.event().await, ClientEvent::PairRequired);

    // A wrong code fails, and a right one pairs.
    let wrong =
        code.replacen(&code[..1], if &code[..1] == "1" { "2" } else { "1" }, 1);
    client.pair(&wrong).await;
    assert_eq!(client.event().await, ClientEvent::PairFailed);
    client.pair(&code).await;
    assert_eq!(client.event().await, ClientEvent::Paired);

    // Its status says the sandbox is off, as the test's wiring has it.
    let sandbox = client
        .message(|message| match message {
            ToClient::Status { sandbox, .. } => Some(sandbox.clone()),
            _ => None,
        })
        .await;
    let why = "A test's wiring".to_owned();
    assert_eq!(sandbox, Some(SandboxState::Off { why }));

    let paired =
        fs::read_to_string(world.dir.path().join(MachineFiles::PAIRED))
            .unwrap();
    let device = ed25519::KeyPair::from_seed(&seed);
    assert!(paired.contains(&device.public_key().to_string()));

    // The paired device is admitted at once from then on.
    let mut again = RelayClient::connect(&world, device).await;
    assert_eq!(again.event().await, ClientEvent::Open);
    again
        .message(|message| {
            matches!(message, ToClient::Status { .. }).then_some(())
        })
        .await;

    // Pairing used up the code, so another device fails.
    let mut other = RelayClient::connect(&world, device_key()).await;
    assert_eq!(other.event().await, ClientEvent::Open);
    assert_eq!(other.event().await, ClientEvent::PairRequired);
    other.pair(&code).await;
    assert_eq!(other.event().await, ClientEvent::PairFailed);
    running.stop().await;
}

/// A relay session that panics, here as a device asks to pair while the
/// test has poisoned the pairing's lock, closes the device's end, as a
/// session that ends does, so that the device connects again. The lock
/// guards the home's pairing, so the home then stops.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_that_panics_closes_its_peer() {
    let world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::connect(&world, device_key()).await;
    assert_eq!(client.event().await, ClientEvent::Open);
    assert_eq!(client.event().await, ClientEvent::PairRequired);

    poison(running.home.pairing.as_ref().unwrap());
    client.pair("1234 5678").await;
    let deadline = tokio::time::Instant::now() + PATIENCE;
    assert!(closes(&mut client.socket, deadline).await);
    stops(&running).await;
    running.stop().await;
}

/// The local socket tells how many records the model dropped as not
/// signed by their writer.
#[tokio::test(flavor = "multi_thread")]
async fn the_local_socket_counts_dropped_records() {
    let world = World::new(HomeKind::Machine).await;
    let stranger = ed25519::KeyPair::from_seed(&[7; 32]);
    let mut forger =
        Device::with_signer(&world.account, world.device.writer, stranger);
    forger.write(&world.backend, Body::Delete { chat: chat_id() });
    let seq = world.backend.log().len() as u64;
    let (running, _) = world.start(Vec::new()).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let local = Connection::open(&socket).await.unwrap();
    assert_eq!(
        (local.about.unauthentic, local.about.unauthentic_last),
        (1, vec![seq])
    );
    running.stop().await;
}

/// The local socket: the session's messages, and the CLI's own.
#[tokio::test(flavor = "multi_thread")]
async fn the_local_socket() {
    let world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(vec![vec![say("Hello from here")]]).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let mut local = Connection::open(&socket).await.unwrap();
    assert_eq!(local.about.home, world.home);
    // A new account's mode, though the test's wiring has no sandbox, so
    // commands ask whatever the mode.
    assert_eq!(local.about.mode, Mode::Auto);
    assert!(local.about.sandbox_off.is_some());

    let c = chat_id();
    local.send(ToHome::Watch { chat: Some(c) }).await.unwrap();
    let request = Request::NewChat {
        chat: c,
        text: "hi".to_owned(),
        attachments: Vec::new(),
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    let submit = LocalRequest::Submit {
        chat: None,
        request,
    };
    local.send(submit).await.unwrap();
    let mut streamed = String::new();
    let mut submitted = None;
    let outcome = loop {
        match local.recv().await.unwrap().unwrap() {
            ToCli::Local(LocalReply::Submitted { re }) => submitted = Some(re),
            ToCli::Local(LocalReply::Answered { re, outcome }) => {
                assert_eq!(Some(re), submitted);
                break outcome;
            }
            ToCli::Session(ToClient::Delta { text, .. }) =>
                streamed.push_str(&text),
            _ => (),
        }
    };
    assert_eq!(outcome, Outcome::Done);
    assert_eq!(streamed, "Hello from here");
    // The home wrote the request as its own.
    let re = submitted.unwrap();
    assert_eq!(re.writer, WriterId::from(world.home));

    local.send(LocalRequest::Chats).await.unwrap();
    let chats = loop {
        if let Some(ToCli::Local(LocalReply::Chats { chats })) =
            local.recv().await.unwrap()
        {
            break chats;
        }
    };
    assert_eq!(chats.len(), 1);
    assert_eq!((chats[0].chat, chats[0].title.as_str()), (c, "hi"));

    local.send(LocalRequest::Path { chat: c }).await.unwrap();
    let nodes = loop {
        if let Some(ToCli::Local(LocalReply::Path { nodes, .. })) =
            local.recv().await.unwrap()
        {
            break nodes;
        }
    };
    let nodes = nodes.iter().map(describe).collect::<Vec<_>>();
    assert_eq!(nodes, ["user: hi", "assistant: Hello from here"]);

    // A keystroke prefills the provider's cache, whose tokens the home
    // reports as it stops.
    local.send(ToHome::Typing { chat: c }).await.unwrap();
    prefilled(&running, c).await;
    running.stop().await;
    let usage = world.backend.usage();
    assert_eq!(usage.len(), 1);
    assert_eq!(usage[0].home, world.home);
    let glm = &usage[0].models[&ModelId::from("glm-5.3")];
    assert_eq!((glm.input_tokens, glm.output_tokens), (100, 1));
}

/// The CLI's requests are the home's own, so they must be about its own
/// chats: one about another home's is refused, and the log never sees it.
#[tokio::test(flavor = "multi_thread")]
async fn the_cli_asks_only_about_its_homes_chats() {
    let mut world = World::new(HomeKind::Machine).await;
    let other = HomeId::from_rng(&mut SysRng::new());
    world
        .device
        .add_home(&world.backend, other, HomeKind::Cloud, "Cloud");
    let theirs = chat_id();
    let new_chat = Body::Request {
        home: other,
        chat: None,
        request: Request::NewChat {
            chat: theirs,
            text: "hi".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        },
        run: None,
        trial: None,
    };
    world.device.write(&world.backend, new_chat);
    let (running, _) = world.start(Vec::new()).await;
    world.prompt_saved(&running).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let mut local = Connection::open(&socket).await.unwrap();
    let records = world.backend.log().len();

    let request = Request::Send {
        text: "hi".to_owned(),
        attachments: Vec::new(),
        tz: None,
        after_stop: None,
        continues: false,
    };
    let submit = LocalRequest::Submit {
        chat: Some(theirs),
        request,
    };
    local.send(submit).await.unwrap();
    let message = loop {
        if let Some(ToCli::Local(LocalReply::Error { message })) =
            local.recv().await.unwrap()
        {
            break message;
        }
    };
    assert_eq!(message, "Not a chat of this home");
    assert_eq!(world.backend.log().len(), records);
    running.stop().await;
}

/// Two lines sent at once from the CLI, a new chat and a message to it,
/// both run, though the chat isn't made yet when the second is submitted.
#[tokio::test(flavor = "multi_thread")]
async fn the_cli_sends_to_a_chat_being_made() {
    let world = World::new(HomeKind::Machine).await;
    let scripts = vec![vec![say("First")], vec![say("Second")]];
    let (running, _) = world.start(scripts).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let mut local = Connection::open(&socket).await.unwrap();
    let c = chat_id();
    let new_chat = Request::NewChat {
        chat: c,
        text: "one".to_owned(),
        attachments: Vec::new(),
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    let send = Request::Send {
        text: "two".to_owned(),
        attachments: Vec::new(),
        tz: None,
        after_stop: None,
        continues: false,
    };
    for (chat, request) in [(None, new_chat), (Some(c), send)] {
        let submit = LocalRequest::Submit { chat, request };
        local.send(submit).await.unwrap();
    }
    let mut submitted = Vec::new();
    while submitted.len() < 2 {
        match local.recv().await.unwrap().unwrap() {
            ToCli::Local(LocalReply::Submitted { re }) => submitted.push(re),
            ToCli::Local(LocalReply::Error { message }) => panic!("{message}"),
            _ => (),
        }
    }
    for re in submitted {
        world.answered(re).await;
    }
    world.assert_clean().await;
    running.stop().await;
}

/// A code's three tries count across sessions, and an expired code pairs
/// nothing.
#[tokio::test(flavor = "multi_thread")]
async fn pairing_tries_and_expiry() {
    let world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(Vec::new()).await;
    let pairing = running.home.pairing.as_ref().unwrap();
    let (code, _) = pairing.lock().unwrap().open_code(time::now_secs());
    let first = if code.starts_with('1') { "2" } else { "1" };
    let wrong = [first, &code[1..]].concat();

    // Each of three sessions tries a wrong code; then the right one fails.
    for code in [&wrong, &wrong, &wrong, &code] {
        let mut client = RelayClient::connect(&world, device_key()).await;
        assert_eq!(client.event().await, ClientEvent::Open);
        assert_eq!(client.event().await, ClientEvent::PairRequired);
        client.pair(code).await;
        assert_eq!(client.event().await, ClientEvent::PairFailed);
    }

    // A code opened longer ago than it lives.
    let then = time::now_secs() - PairingCode::LIFETIME_SECS - 1;
    let (code, _) = pairing.lock().unwrap().open_code(then);
    let mut client = RelayClient::connect(&world, device_key()).await;
    assert_eq!(client.event().await, ClientEvent::Open);
    assert_eq!(client.event().await, ClientEvent::PairRequired);
    client.pair(&code).await;
    assert_eq!(client.event().await, ClientEvent::PairFailed);
    running.stop().await;
}
