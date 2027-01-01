//! A machine home on Tinfoil sends its turns, and its searches, through
//! `tinfoil-proxy`, here a script that says its version, then prints the
//! ready line the proxy prints once it has checked the enclave, with the
//! address of a [`Listener`] as the one it listens at.

use std::{
    env, fs, io,
    net::{SocketAddr, TcpListener},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
};

use lexe_bot_agent::test_utils::endpoint::Reply;
use lexe_bot_core::{
    enclave::PrivacyLevel,
    session::{IncognitoOutcome, IncognitoPath, IncognitoRefusal},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    task::JoinHandle,
};

use super::{incognito, models, *};
use crate::{
    proxy::{Proxy, Serves, State, write_fake_proxy},
    run::ReleaseGates,
    start::Search,
    test_utils::search::FakeSearch,
    web::search::WebSearch,
};

/// What the fake proxy does once started.
enum Acts {
    /// Says it listens at this address, waits for `go`, and runs until
    /// killed.
    Ready(SocketAddr),
    /// Runs as `Ready` and prints a diagnostic containing provider data.
    Loud(SocketAddr),
    /// Says why its checks failed, and exits.
    Fails,
    /// Fails its first starts, this many, then acts as `Ready`.
    FailsThenReady(usize, SocketAddr),
    /// Runs until killed, saying nothing.
    Hangs,
}

/// A fake `tinfoil-proxy` in a directory of its own, which records each of
/// its starts.
struct FakeProxy {
    dir: TempDir,
}

impl FakeProxy {
    /// A fake that says it is [`Proxy::VERSION`] and `acts` once started.
    fn new(acts: Acts) -> Self {
        Self::saying(Proxy::VERSION, acts)
    }

    /// A fake that says it is `version` and `acts` once started.
    fn saying(version: &str, acts: Acts) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let shown = dir.path().display();
        let sleep = env::split_paths(&env::var_os("PATH").unwrap())
            .map(|dir| dir.join("sleep"))
            .find(|sleep| sleep.is_file())
            .expect("sleep is on PATH");
        let sleep = sleep.display();
        let ready = |address: SocketAddr, stderr: &str| {
            format!(
                "echo '{{\"event\":\"ready\",\"listen\":\"{address}\"}}'\n\
                 read go\n\
                 [ \"$go\" = go ] || exit 1\n\
                 echo '{{\"level\":\"info\",\"msg\":\"starting HTTP proxy server\"}}' >&2\n\
                 {stderr}\n\
                 : > \"$dir/serving-$$\"\n\
                 exec '{sleep}' 3600"
            )
        };
        let fails = "echo '{\"error\":\"the measurement is not the \
                     release'\"'\"'s\",\"level\":\"error\",\
                     \"msg\":\"failed to create HTTP client\"}' >&2\n\
                     exit 1";
        let acts = match acts {
            Acts::Ready(address) => ready(address, ""),
            Acts::Loud(address) => ready(
                address,
                &format!("echo 'malformed upstream body: {PRIVATE_BODY}' >&2"),
            ),
            Acts::Fails => fails.to_owned(),
            Acts::FailsThenReady(n, address) => format!(
                "if [ $(wc -l < '{shown}/pids') -le {n} ]; then\n\
                 {fails}\n\
                 fi\n\
                 {ready}",
                ready = ready(address, ""),
            ),
            Acts::Hangs => format!("exec '{sleep}' 3600"),
        };
        let script = format!(
            "#!/bin/sh\n\
             dir='{shown}'\n\
             if [ \"$1\" = --version ]; then\n\
             echo 'tinfoil-proxy version {version}'\n\
             exit 0\n\
             fi\n\
             echo $$ >> '{shown}/pids'\n\
             printf '%s\\n' \"$@\" > '{shown}/args'\n\
             /usr/bin/env > '{shown}/env'\n\
             {acts}\n"
        );
        let fake = Self { dir };
        write_fake_proxy(&fake.program(), &script);
        fake
    }

    fn program(&self) -> PathBuf {
        self.dir.path().join(Proxy::PROGRAM)
    }

    /// The proxy of `program`, which has `ready_within` to get ready.
    fn proxy(program: PathBuf, ready_within: Duration) -> Proxy {
        Proxy {
            program: Ok(program),
            serves: Serves::Models,
            path: "/v1".to_owned(),
            ready_within,
        }
    }

    /// The process ids of its starts, in order.
    fn pids(&self) -> Vec<i32> {
        let pids = fs::read_to_string(self.dir.path().join("pids"));
        let pids = pids.unwrap_or_default();
        pids.lines().map(|pid| pid.parse().unwrap()).collect()
    }

    /// Waits until it has started `n` times, each start within [`PATIENCE`]
    /// of the one before.
    async fn started(&self, n: usize) -> Vec<i32> {
        let mut seen = 0;
        let mut deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            let pids = self.pids();
            if pids.len() >= n {
                return pids;
            }
            if pids.len() > seen {
                seen = pids.len();
                deadline = tokio::time::Instant::now() + PATIENCE;
            }
            assert!(tokio::time::Instant::now() < deadline, "Not started");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// Waits until process `pid` has written its acknowledgement.
    async fn acknowledged_go(&self, pid: i32) {
        let mark = self.dir.path().join(format!("serving-{pid}"));
        let deadline = tokio::time::Instant::now() + PATIENCE;
        while !mark.exists() {
            assert!(
                tokio::time::Instant::now() < deadline,
                "Proxy {pid} hasn't acknowledged go"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    /// What it was last started with: its arguments and its environment.
    fn started_with(&self) -> (String, String) {
        let read = |name| fs::read_to_string(self.dir.path().join(name));
        (read("args").unwrap(), read("env").unwrap())
    }
}

/// The fake proxy's listener. It answers the checker's
/// `GET /verification-document` with a 404, and passes every other request
/// on, here to a scripted endpoint.
struct Listener {
    address: SocketAddr,
    endpoint: ScriptedEndpoint,
    server: JoinHandle<()>,
}

impl Listener {
    /// Starts a listener in front of an endpoint that answers with
    /// `replies`, and sets title requests aside.
    async fn start(replies: impl IntoIterator<Item = Reply>) -> Self {
        let endpoint = ScriptedEndpoint::start(replies).await;
        endpoint.set_aside(test_utils::is_title);
        let (address, server) = Self::serve(endpoint.url()).await;
        Self {
            address,
            endpoint,
            server,
        }
    }

    /// Serves, at a port of its own, as a proxy would in front of the server
    /// at `url`, until the task is aborted.
    async fn serve(url: &str) -> (SocketAddr, JoinHandle<()>) {
        let to = url.split('/').nth(2).unwrap();
        let to = to.parse::<SocketAddr>().unwrap();
        let listener =
            tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(Self::answer(stream, to));
            }
        });
        (address, server)
    }

    /// The state of a proxy that is ready at this listener.
    fn ready(&self) -> State {
        State::Ready {
            address: self.address,
            version: Proxy::VERSION.to_owned(),
        }
    }

    /// Answers the request on `stream`, or passes it on to the endpoint at
    /// `to`.
    async fn answer(mut stream: TcpStream, to: SocketAddr) {
        // Up to the end of the request line.
        let mut read = Vec::new();
        let mut buf = [0; 4096];
        while !read.contains(&b'\n') {
            let Ok(n @ 1..) = stream.read(&mut buf).await else {
                return;
            };
            read.extend_from_slice(&buf[..n]);
        }

        if read.starts_with(b"GET /verification-document ") {
            let response = "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\
                            connection: close\r\n\r\n";
            let _ = stream.write_all(response.as_bytes()).await;
            return;
        }
        let Ok(mut endpoint) = TcpStream::connect(to).await else {
            return;
        };
        if endpoint.write_all(&read).await.is_ok() {
            let _ =
                tokio::io::copy_bidirectional(&mut stream, &mut endpoint).await;
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.server.abort();
    }
}

/// Stands for Tinfoil, which a home that runs the proxy never dials.
struct Tinfoil(TcpListener);

impl Tinfoil {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        Self(listener)
    }

    fn url(&self) -> String {
        format!("http://{}/v1", self.0.local_addr().unwrap())
    }

    fn assert_undialed(&self) {
        let accepted = self.0.accept().map(|_| ());
        let error = accepted.expect_err("Tinfoil was dialed");
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
    }
}

impl World {
    /// Starts the machine home with the agent crate's harness, its turns
    /// through `proxy` in place of `tinfoil`.
    async fn start_proxied(&self, proxy: Proxy, tinfoil: &Tinfoil) -> Running {
        self.start_searching(proxy, None, tinfoil).await
    }

    /// [`Self::start_proxied`], its searches through `search`, if any.
    async fn start_searching(
        &self,
        proxy: Proxy,
        search: Option<Proxy>,
        tinfoil: &Tinfoil,
    ) -> Running {
        let mut start = self.start_config().await;
        start.provider_url = tinfoil.url();
        start.tinfoil_proxy = Some(proxy);
        start.search = search.map(Search::Proxy);
        let wiring = TapWiring {
            computer: self.computer.clone(),
            sites: Reach::Public,
        };
        Running::start(start, &wiring).await.unwrap()
    }
}

/// The proxy's state, once it isn't starting.
async fn settled(running: &Running) -> State {
    state_where(running, |state| *state != State::Starting).await
}

/// The proxy's state, once `done` holds of it.
async fn state_where(
    running: &Running,
    done: impl Fn(&State) -> bool,
) -> State {
    let proxied = running.home.proxy.as_ref().expect("A proxy");
    let deadline = tokio::time::Instant::now() + PATIENCE;
    loop {
        let state = proxied.state();
        if done(&state) {
            return state;
        }
        assert!(tokio::time::Instant::now() < deadline, "Still {state:?}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Whether process `pid`, a child of the test's, runs or awaits its reaping.
fn alive(pid: i32) -> bool {
    // SAFETY: Signal 0 only checks that the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Waits until process `pid`, a child of the test's, has exited and been
/// reaped.
async fn gone(pid: i32) {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while alive(pid) {
        assert!(tokio::time::Instant::now() < deadline, "Still running");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// Each turn goes through the proxy, which holds no credential and gets
/// nothing of the user's environment, and none to Tinfoil itself.
#[tokio::test(flavor = "multi_thread")]
async fn turns_go_through_the_proxy_alone() {
    let mut world = World::new(HomeKind::Machine).await;
    let listener = Listener::start([Reply::text("Hi")]).await;
    let fake = FakeProxy::new(Acts::Ready(listener.address));
    let tinfoil = Tinfoil::new();
    let proxy = FakeProxy::proxy(fake.program(), PATIENCE);
    let running = world.start_proxied(proxy, &tinfoil).await;

    let chat = ChatId::from_rng(&mut SysRng::new());
    let asked = world.new_chat(chat, "Hello");
    world.answered(asked).await;
    world.path_is(chat, &["user: Hello", "assistant: Hi"]).await;
    assert_eq!(settled(&running).await, listener.ready());
    let (args, env) = fake.started_with();
    let args = args.lines().collect::<Vec<_>>();
    let want = [
        "--bind",
        "127.0.0.1",
        "--port",
        "0",
        "--log-format",
        "json",
        "--transport",
        "tls",
        "--handshake",
    ];
    assert_eq!(args, want);
    assert!(!env.lines().any(|line| line.starts_with("HOME=")), "{env}");
    // The key went in the request, as `home/start` gave it.
    let keys = listener.endpoint.keys();
    assert_eq!(keys, [Some("fake-provider-key".to_owned())]);
    tinfoil.assert_undialed();
    running.stop().await;
}

const PRIVATE_BODY: &str = "private malformed upstream reply";

#[tokio::test]
async fn the_model_proxy_keeps_private_errors_out_of_diagnostics() {
    let world = World::new(HomeKind::Machine).await;
    incognito::model_sees_images(&world);
    let mut image =
        incognito::png(NodeId::from_rng(&mut SysRng::new()), [9, 17, 47]);
    let url = incognito::image_url(&image);
    let replies = [
        Reply::text("private answer"),
        Reply::Status(400, format!("{PRIVATE_BODY} {url}")),
    ];
    let listener = Listener::start(replies).await;
    listener.endpoint.set_aside(test_utils::is_title);
    let fake = FakeProxy::new(Acts::Loud(listener.address));
    let tinfoil = Tinfoil::new();
    let mut start = world.start_config().await;
    start.provider_url = tinfoil.url();
    start.tinfoil_proxy = Some(FakeProxy::proxy(fake.program(), PATIENCE));
    let wiring = TapWiring {
        computer: world.computer(),
        sites: Reach::Public,
    };
    let (diagnostics, _capture) =
        test_utils::Lines::capture_at(tracing::Level::DEBUG);
    let running = Running::start_with_gates(
        start,
        &wiring,
        ReleaseGates {
            incognito: true,
            ..ReleaseGates::default()
        },
        None,
    )
    .await
    .unwrap();
    world.prompt_saved(&running).await;
    world.read_by(&running).await;
    assert_eq!(settled(&running).await, listener.ready());
    let pid = fake.started(1).await[0];
    fake.acknowledged_go(pid).await;
    let mut device = incognito::connect(&world, true).await;
    assert!(incognito::capable(&mut device).await);
    let before = incognito::Saved::read(&world, &running.home);

    for outcome in [
        IncognitoOutcome::Done,
        IncognitoOutcome::Failed {
            why: IncognitoRefusal::Turn,
        },
    ] {
        let (run, user) =
            incognito::open_turn(&running.home, world.device.writer);
        image.node = user.id;
        let path = IncognitoPath {
            nodes: vec![user],
            images: vec![image.clone()],
        };
        incognito::run_images(&mut device, &run, path).await;
        incognito::finished(&mut device, outcome).await;
        assert_eq!(incognito::Saved::read(&world, &running.home), before);
    }
    let requests = listener.endpoint.requests();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert_eq!(
            incognito::image_urls(request).collect::<Vec<_>>(),
            [url.as_str()]
        );
    }
    tinfoil.assert_undialed();

    // SAFETY: Only signals a child of this test.
    assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
    // The restart warning follows the stderr drain and child reaping.
    let lines = world
        .until("the proxy to report its exit", |_| {
            let lines = diagnostics.lines().join("\n");
            lines
                .contains("tinfoil-proxy for Tinfoil's router enclave exited")
                .then_some(lines)
        })
        .await;
    assert!(!lines.contains(PRIVATE_BODY));
    assert!(!lines.contains("private answer"));
    assert!(!lines.contains(&url));
    running.stop().await;
}

/// A computer that checks its provider's enclave records TEE at the next
/// turn of a chat made without a turn, but unchecked at a chat from before
/// levels that has nodes, as of a fork of it: that chat's messages may have
/// gone out before the computer checked anything.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_from_before_levels_on_a_computer_is_unchecked() {
    use PrivacyLevel::{Tee, Unchecked};
    let mut world = World::new(HomeKind::Machine).await;
    let listener =
        Listener::start([Reply::text("Hi"), Reply::text("Hi")]).await;
    let fake = FakeProxy::new(Acts::Ready(listener.address));
    let tinfoil = Tinfoil::new();
    let [old, made, fork] = std::array::from_fn(|_| chat_id());
    models::before_levels(&world, old, "glm-5.3");
    let unturned = models::old_chat(&world, made, "glm-5.3", None);
    world.write_as_home(vec![unturned]);
    let proxy = FakeProxy::proxy(fake.program(), PATIENCE);
    let running = world.start_proxied(proxy, &tinfoil).await;

    let request = Request::Fork {
        chat: fork,
        from_chat: old,
        head: head(&world.model(), &old),
    };
    let forked = world.request(None, request);
    world.answered(forked).await;
    for chat in [old, made] {
        let send = world.send(chat, "again");
        world.answered(send).await;
        assert_eq!(world.outcome(send), Some(Outcome::Done));
    }
    assert_eq!(world.chat_levels(old), [None, Some(Unchecked)]);
    assert_eq!(world.chat_levels(fork), [Some(Unchecked)]);
    assert_eq!(world.chat_levels(made), [None, Some(Tee)]);

    world.assert_clean().await;
    running.stop().await;
}

/// A computer that checks its provider's enclave forks another home's TEE
/// chat at TEE, the level that the other home signed, though a husk under
/// that home's writer id names unchecked.
#[tokio::test(flavor = "multi_thread")]
async fn a_computers_fork_takes_the_level_its_sources_home_signed() {
    use PrivacyLevel::{Tee, Unchecked};
    let mut world = World::new(HomeKind::Machine).await;
    let listener = Listener::start([]).await;
    let fake = FakeProxy::new(Acts::Ready(listener.address));
    let tinfoil = Tinfoil::new();
    let (theirs, fork) = (chat_id(), chat_id());
    let other = HomeId::from_rng(&mut SysRng::new());
    let cloud = HomeKind::Cloud;
    world.device.add_home(&world.backend, other, cloud, "Cloud");
    let (account, backend) = (&world.account, &world.backend);
    let mut as_other = Device::as_home_after(account, other, cloud, backend);
    let chat = Body::Chat {
        chat: theirs,
        home: other,
        title: "Theirs".to_owned(),
        model: Some(ModelId::from("glm-5.3")),
        effort: None,
        level: Some(Tee),
        re: None,
    };
    as_other.write(backend, chat);
    let answer = Node {
        id: NodeId::from_rng(&mut SysRng::new()),
        chat: theirs,
        parent: None,
        at: crate::time::now_ms(),
        re: None,
        payload: Payload::Assistant {
            text: "Hi".to_owned(),
            reasoning: None,
            model: ModelId::from("glm-5.3"),
            usage: None,
        },
        harness: None,
    };
    as_other.write(backend, Body::Node(answer));
    models::husks(&world, other, theirs, &[Unchecked]);
    assert_eq!(world.model().chat(&theirs).unwrap().level, Some(Unchecked));
    let proxy = FakeProxy::proxy(fake.program(), PATIENCE);
    let running = world.start_proxied(proxy, &tinfoil).await;

    let request = Request::Fork {
        chat: fork,
        from_chat: theirs,
        head: head(&world.model(), &theirs),
    };
    let forked = world.request(None, request);
    world.answered(forked).await;
    assert_eq!(world.chat_levels(fork), [Some(Tee)]);

    world.assert_clean().await;
    running.stop().await;
}

/// A proxy that can't be run, or fails its checks, or doesn't finish them
/// in time, or is of another version or of none, fails each turn in words
/// that say why, while the home runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_proxy_that_cant_check_fails_each_turn() {
    let missing = tempfile::tempdir().unwrap();
    let missing = missing.path().join(Proxy::PROGRAM);
    let fails = FakeProxy::new(Acts::Fails);
    let hangs = FakeProxy::new(Acts::Hangs);
    let open = FakeProxy::new(Acts::Hangs);
    fs::set_permissions(open.program(), fs::Permissions::from_mode(0o777))
        .unwrap();
    let open_shown = open.program().display().to_string();
    let quick = Duration::from_millis(500);
    let older = FakeProxy::saying("0.2.2", Acts::Hangs);
    let devel = FakeProxy::saying("devel", Acts::Hangs);
    let other_version = |fake: &FakeProxy, is: &str| {
        let expected = Proxy::VERSION;
        let shown = fake.program().display().to_string();
        let said = format!(
            "tinfoil-proxy {is}, and lexebot runs {expected}; put \
             tinfoil-proxy {expected} at {shown}, or name one in \
             LEXEBOT_TINFOIL_PROXY, as lexebot's README says"
        );
        (fake.program(), PATIENCE, said)
    };
    let cases = [
        (
            missing.clone(),
            PATIENCE,
            format!(
                "there is no {}. lexebot's package puts tinfoil-proxy {} \
                 beside lexebot; or name one in LEXEBOT_TINFOIL_PROXY, as \
                 lexebot's README says",
                missing.display(),
                Proxy::VERSION,
            ),
        ),
        (
            fails.program(),
            PATIENCE,
            "tinfoil-proxy failed (exit status: 1): failed to create HTTP \
             client: the measurement is not the release's"
                .to_owned(),
        ),
        (
            hangs.program(),
            quick,
            "tinfoil-proxy didn't finish its checks within 500ms".to_owned(),
        ),
        (
            open.program(),
            PATIENCE,
            format!("{open_shown} is writable by others"),
        ),
        other_version(&older, "is 0.2.2"),
        other_version(&devel, "was built without a version"),
    ];
    for (program, ready_within, said) in cases {
        let mut world = World::new(HomeKind::Machine).await;
        let tinfoil = Tinfoil::new();
        let hung = program == hangs.program();
        let proxy = FakeProxy::proxy(program, ready_within);
        let running = world.start_proxied(proxy, &tinfoil).await;

        let chat = ChatId::from_rng(&mut SysRng::new());
        let asked = world.new_chat(chat, "Hello");
        world.answered(asked).await;
        let Some(Outcome::Failed { message }) = world.outcome(asked) else {
            panic!("The turn didn't fail");
        };
        let checked = "Tinfoil's enclave couldn't be checked: ";
        assert!(message.starts_with(checked), "{message}");
        assert!(message.contains(&said), "{message}");
        let state = settled(&running).await;
        assert!(matches!(state, State::Failed(why) if why.contains(&said)));
        tinfoil.assert_undialed();
        if hung {
            // Killed, and started again.
            let pids = hangs.started(2).await;
            gone(pids[0]).await;
        }
        running.stop().await;
    }
    // A proxy of another version was never started.
    assert!(older.pids().is_empty());
    assert!(devel.pids().is_empty());
}

/// A proxy that dies is started again, and the next turn goes through it.
#[tokio::test(flavor = "multi_thread")]
async fn a_proxy_that_dies_is_started_again() {
    let mut world = World::new(HomeKind::Machine).await;
    let replies = [Reply::text("One"), Reply::text("Two")];
    let listener = Listener::start(replies).await;
    let fake = FakeProxy::new(Acts::Ready(listener.address));
    let tinfoil = Tinfoil::new();
    let proxy = FakeProxy::proxy(fake.program(), PATIENCE);
    let running = world.start_proxied(proxy, &tinfoil).await;

    let chat = ChatId::from_rng(&mut SysRng::new());
    let asked = world.new_chat(chat, "First");
    world.answered(asked).await;
    let [first] = fake.started(1).await[..] else {
        panic!("Started more than once");
    };
    fake.acknowledged_go(first).await;
    // SAFETY: Only signals a process of the test's.
    assert_eq!(unsafe { libc::kill(first, libc::SIGKILL) }, 0);
    let pids = fake.started(2).await;
    assert_eq!(settled(&running).await, listener.ready());

    let sent = world.send(chat, "Second");
    world.answered(sent).await;
    let path = [
        "user: First",
        "assistant: One",
        "user: Second",
        "assistant: Two",
    ];
    world.path_is(chat, &path).await;
    running.stop().await;
    gone(pids[1]).await;
    tinfoil.assert_undialed();
}

/// A proxy that dies once it got ready starts again within the backoff's
/// first step, however many starts failed before.
#[tokio::test(flavor = "multi_thread")]
async fn a_proxy_that_was_ready_starts_the_backoff_over() {
    let world = World::new(HomeKind::Machine).await;
    let listener = Listener::start([]).await;
    // Five failed starts double the backoff's step from 250 ms to 8 s, whose
    // waits last at least 4 s.
    let fake = FakeProxy::new(Acts::FailsThenReady(5, listener.address));
    let tinfoil = Tinfoil::new();
    let proxy = FakeProxy::proxy(fake.program(), PATIENCE);
    let running = world.start_proxied(proxy, &tinfoil).await;
    let pids = fake.started(6).await;
    let ready = listener.ready();
    state_where(&running, |state| *state == ready).await;
    fake.acknowledged_go(pids[5]).await;

    let killed = tokio::time::Instant::now();
    // SAFETY: Only signals a process of the test's.
    assert_eq!(unsafe { libc::kill(pids[5], libc::SIGKILL) }, 0);
    fake.started(7).await;
    let waited = killed.elapsed();
    assert!(waited < Duration::from_secs(4), "{waited:?}");
    running.stop().await;
}

/// A home that stops kills its proxy.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_that_stops_kills_its_proxy() {
    let world = World::new(HomeKind::Machine).await;
    let listener = Listener::start([]).await;
    let fake = FakeProxy::new(Acts::Ready(listener.address));
    let tinfoil = Tinfoil::new();
    let proxy = FakeProxy::proxy(fake.program(), PATIENCE);
    let running = world.start_proxied(proxy, &tinfoil).await;
    assert_eq!(settled(&running).await, listener.ready());
    let [pid] = fake.started(1).await[..] else {
        panic!("Started more than once");
    };
    assert!(alive(pid));

    running.stop().await;
    gone(pid).await;
}

/// The search limit spans responses and holds within a batch. A new
/// message starts the count over, even when it steers a pending call.
#[tokio::test(flavor = "multi_thread")]
async fn searches_are_limited_per_request() {
    let mut world = World::new(HomeKind::Cloud).await;
    routines::ask_settings(&mut world);
    let server = FakeSearch::start().await;
    let limit = WebSearch::MAX_SEARCHES;
    let query = r#"{"query":"quokka","count":1}"#;
    let ids = (1..=limit + 1).map(|n| format!("s{n}")).collect::<Vec<_>>();
    let calls = ids
        .iter()
        .map(|id| (id.as_str(), "web_search", query))
        .collect::<Vec<_>>();
    let endpoint = ScriptedEndpoint::start([
        Reply::calls("", &calls[..1]),
        Reply::calls("", &calls[1..]),
        Reply::text("Done"),
        Reply::calls("", &[("next", "web_search", query)]),
        Reply::calls("", &[("gate", "shell", r#"{"command":"ls"}"#)]),
        Reply::calls("", &[("steered", "web_search", query)]),
        Reply::text("Done"),
    ])
    .await;
    let mut start = world.start_config().await;
    start.search = Some(Search::Host(Some(server.url.clone())));
    let wiring = EndpointWiring {
        url: endpoint.url().to_owned(),
        computer: world.computer(),
    };
    let running = Running::start(start, &wiring).await.unwrap();
    let chat = chat_id();
    let new = world.new_chat(chat, "Find quokkas");
    world.answered(new).await;
    assert_eq!(server.searches().len(), limit);

    let mut watcher = Watcher::new(&running, chat);
    let next = world.send(chat, "Search again and list my files");
    watcher.until_run(RunState::WaitingApproval).await;
    let steer = world.send(chat, "Skip the files and search again");
    world.answered(next).await;
    world.answered(steer).await;
    running.stop().await;
    assert_eq!(server.searches().len(), limit + 2);

    let requests = endpoint.requests();
    let results = requests[2]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|msg| msg["role"] == "tool")
        .map(|msg| msg["content"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(results.len(), limit + 1);
    let check = |result: &str, number| {
        let found = serde_json::from_str::<Value>(result).unwrap();
        assert_eq!(found["results"].as_array().unwrap().len(), 1);
        assert_eq!(
            found["searches"],
            format!("Search {number} of {limit} for this request.")
        );
    };
    for (index, result) in results[..limit].iter().enumerate() {
        check(result, index + 1);
    }
    let refusal = format!(
        "This request has reached its limit of {limit} web searches. \
         A new message from the user allows more."
    );
    assert_eq!(results[limit], refusal);

    let search = requests[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["function"]["name"] == "web_search")
        .unwrap();
    let description = search["function"]["description"].as_str().unwrap();
    let at_limit = format!(
        "If a search says this request has reached its limit, work from \
         what you have read. In one plain sentence of your own, tell the \
         user you kept this request to {limit} web searches and they can \
         ask you to search more."
    );
    assert!(description.contains(&at_limit), "{description}");

    check(memory::last(&requests[4]), 1);
    check(memory::last(&requests[6]), 1);
}

/// A search goes through a second proxy, pinned to Tinfoil's search enclave,
/// with the key the turns go with, and the model reads its results.
#[tokio::test(flavor = "multi_thread")]
async fn searches_go_through_a_pinned_proxy() {
    let mut world = World::new(HomeKind::Machine).await;
    let search = json!({ "query": "quokka diet" }).to_string();
    let replies = [
        Reply::calls("", &[("c1", "web_search", &search)]),
        Reply::text("Found it"),
    ];
    let listener = Listener::start(replies).await;
    let fake = FakeProxy::new(Acts::Ready(listener.address));
    let server = FakeSearch::start().await;
    let (search_at, search_server) = Listener::serve(&server.url).await;
    let search_fake = FakeProxy::new(Acts::Ready(search_at));
    let tinfoil = Tinfoil::new();
    let proxy = FakeProxy::proxy(fake.program(), PATIENCE);
    let search = Proxy {
        program: Ok(search_fake.program()),
        ..proxy.search()
    };
    let running = world.start_searching(proxy, Some(search), &tinfoil).await;

    let chat = ChatId::from_rng(&mut SysRng::new());
    let asked = world.new_chat(chat, "What do quokkas eat?");
    world.answered(asked).await;
    let (args, env) = search_fake.started_with();
    let args = args.lines().collect::<Vec<_>>();
    let want = [
        "--bind",
        "127.0.0.1",
        "--port",
        "0",
        "--log-format",
        "json",
        "--transport",
        "tls",
        "--handshake",
        "--host",
        "websearch.tinfoil.sh",
        "--repo",
        "tinfoilsh/confidential-websearch",
    ];
    assert_eq!(args, want);
    assert!(!env.lines().any(|line| line.starts_with("HOME=")), "{env}");
    let searches = server.searches();
    let [asked] = searches.as_slice() else {
        panic!("Not one search: {searches:?}");
    };
    assert_eq!(asked.query, "quokka diet");
    assert_eq!(asked.key, "fake-provider-key");
    assert_eq!(asked.pii_check.as_deref(), Some("false"));
    assert_eq!(asked.injection_check.as_deref(), Some("true"));
    let requests = listener.endpoint.requests();
    let read = requests.last().unwrap().to_string();
    assert!(read.contains("Result 1 for quokka diet"), "{read}");
    tinfoil.assert_undialed();
    running.stop().await;
    search_server.abort();
}

/// A search proxy that fails its checks holds up no turn: the model answers,
/// and a search says why it can't be made.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_search_proxy_holds_up_no_turn() {
    let mut world = World::new(HomeKind::Machine).await;
    let search = json!({ "query": "quokka diet" }).to_string();
    let replies = [
        Reply::calls("", &[("c1", "web_search", &search)]),
        Reply::text("Couldn't search"),
    ];
    let listener = Listener::start(replies).await;
    let fake = FakeProxy::new(Acts::Ready(listener.address));
    let fails = FakeProxy::new(Acts::Fails);
    let tinfoil = Tinfoil::new();
    let proxy = FakeProxy::proxy(fake.program(), PATIENCE);
    let search = Proxy {
        program: Ok(fails.program()),
        ..proxy.search()
    };
    let running = world.start_searching(proxy, Some(search), &tinfoil).await;

    let chat = ChatId::from_rng(&mut SysRng::new());
    let asked = world.new_chat(chat, "What do quokkas eat?");
    world.answered(asked).await;
    let requests = listener.endpoint.requests();
    let read = requests.last().unwrap().to_string();
    let said = "Web search isn't available for now: tinfoil-proxy failed \
                (exit status: 1): failed to create HTTP client";
    assert!(read.contains(said), "{read}");
    assert_eq!(settled(&running).await, listener.ready());
    tinfoil.assert_undialed();
    running.stop().await;
}

/// A cloud home, and a machine home on another provider, run no proxy, and
/// send their turns to the provider. Only the cloud home searches.
#[tokio::test(flavor = "multi_thread")]
async fn other_homes_run_no_proxy() {
    for kind in [HomeKind::Machine, HomeKind::Cloud] {
        let mut world = World::new(kind).await;
        let endpoint = ScriptedEndpoint::start([Reply::text("Hi")]).await;
        endpoint.set_aside(test_utils::is_title);
        world.account.provider_url = endpoint.url().to_owned();
        match kind {
            HomeKind::Machine => world.account.write_state_dir(
                world.dir.path(),
                &world.backend.url,
                world.home,
            ),
            _ => world.account.write_credentials(
                world.dir.path(),
                &world.backend.url,
                world.home,
            ),
        }
        let start = world.start_config().await;
        assert_eq!(start.tinfoil_proxy, None);
        let wiring = TapWiring {
            computer: world.computer.clone(),
            sites: Reach::Public,
        };
        let running = Running::start(start, &wiring).await.unwrap();
        assert!(running.home.proxy.is_none());

        let chat = ChatId::from_rng(&mut SysRng::new());
        let asked = world.new_chat(chat, "Hello");
        world.answered(asked).await;
        world.path_is(chat, &["user: Hello", "assistant: Hi"]).await;
        let request = endpoint.requests().remove(0);
        let tools = request["tools"].as_array().unwrap().iter();
        let searches = tools
            .map(|tool| &tool["function"]["name"])
            .any(|name| name == "web_search");
        assert_eq!(searches, matches!(kind, HomeKind::Cloud), "{kind:?}");
        running.stop().await;
    }
}
