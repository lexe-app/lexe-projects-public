//! The tools of an incognito chat: what each gives the model, and that none
//! leaves a record of what it was given or found.

use std::{
    collections::BTreeSet,
    env,
    fs::OpenOptions,
    future,
    io::{self, Write},
    net::SocketAddr,
    os::unix::fs::OpenOptionsExt,
    process::Command,
};

use axum::Router;
use lexe_bot_agent::computer::local::LocalComputer;
use tokio::net::TcpListener;

use super::*;
use crate::{
    logging,
    start::Search,
    test_utils::{
        Lines,
        search::{FakeSearch, Next},
    },
};

/// In every private text of these tests.
const PRIVATE: &str = "quokka";
/// The tools of an incognito chat. A home without a computer has the last
/// four.
const OFFERED: [&str; 7] = [
    "read",
    "list",
    "search",
    "read_page",
    "web_search",
    "read_skill",
    "ask_user",
];
/// The tools of an ordinary chat that an incognito one goes without, some
/// of which a home lacks: each would write, keep or send something, or
/// isn't yet audited.
const NOT_OFFERED: [&str; 54] = [
    // Memory, settings, routines and grants.
    "remember",
    "change_memory",
    "bump_memory",
    "forget_memory",
    "edit_memory",
    "set_about_user",
    "create_routine",
    "list_routines",
    "delete_routine",
    "end_bot",
    "share_document",
    "request_folder",
    "secret_request",
    // Connected accounts, and their setup.
    "offer_connection",
    "list_connections",
    "disconnect_account",
    "search_mail",
    "read_mail",
    "save_attachment",
    "draft_mail",
    "send_mail",
    "list_calendars",
    "list_events",
    "create_event",
    "update_event",
    "delete_event",
    "search_cloud_files",
    "list_cloud_folder",
    "read_cloud_file",
    "save_cloud_file",
    "upload_cloud_file",
    "offer_connector",
    "list_connector_tools",
    "call_connector_tool",
    // Cards.
    "show_pictures",
    "show_products",
    "show_places",
    "show_order",
    // Files, programs and the browser.
    "write",
    "edit",
    "save_file",
    "shell",
    "browser_open",
    "browser_read",
    "browser_tabs",
    "browser_click",
    "browser_type",
    "browser_choose",
    "browser_key",
    "browser_back",
    "browser_upload",
    "browser_hand_over",
    // Names that no home has.
    "delete_routines",
    "no_such_tool",
];

/// A home whose incognito chats search the web at `search` and run on
/// `computer`.
async fn start(
    world: &mut World,
    search: &FakeSearch,
    computer: Arc<dyn Computer>,
    sites: Reach,
    replies: impl IntoIterator<Item = Reply>,
) -> (ScriptedEndpoint, Running) {
    let provider = script(world, replies).await;
    let mut start = world.start_config().await;
    start.search = Some(Search::Host(Some(search.url.clone())));
    let wiring = TapWiring { computer, sites };
    let running = wire(world, start, &wiring, true).await;
    (provider, running)
}

/// Reads `device`'s events to the turn's outcome, adding its nodes to
/// `path`.
async fn outcome(
    device: &mut RelayClient,
    path: &mut Vec<Node>,
) -> IncognitoOutcome {
    loop {
        match private_event(device).await {
            IncognitoEvent::Node { node, .. } => path.push(node),
            IncognitoEvent::Delta { .. } => (),
            IncognitoEvent::Finished { outcome, .. } => return outcome,
            _ => panic!("Expected a turn's events"),
        }
    }
}

/// The result of the provider's `call` on `path`, and whether it is an
/// error.
fn result<'a>(path: &'a [Node], call: &str) -> (&'a str, bool) {
    path.iter()
        .find_map(|node| match &node.payload {
            Payload::ToolResult {
                call: of,
                output,
                is_error,
            } if of == call => match &output[..] {
                [Part::Text { text }] => Some((text.as_str(), *is_error)),
                _ => panic!("Expected one text"),
            },
            _ => None,
        })
        .unwrap_or_else(|| panic!("No result of {call}"))
}

/// The names of the tools `request` declares.
fn declared(request: &Value) -> BTreeSet<&str> {
    let tools = request["tools"].as_array().unwrap().iter();
    tools
        .map(|tool| tool["function"]["name"].as_str().unwrap())
        .collect()
}

/// What a command of a tool prints: a search's match, or the page curl got.
fn printed(exec: &Exec) -> ExecOutput {
    let script = exec.argv.join(" ");
    let (stdout, stderr) = match script.contains("command -v rg") {
        true => ("notes.txt\x003:quokka match\n", ""),
        false => (
            "quokka page text",
            "\n@read_page\n200\n0\ntext/plain\nhttps://quokka.example/in\n",
        ),
    };
    ExecOutput {
        stdout: stdout.as_bytes().to_vec(),
        stderr: stderr.as_bytes().to_vec(),
        status: ExitStatus::Code(0),
    }
}

/// Each tool gives the model what it found, and the home's log, blobs, disk
/// and memory, the computer's files and the home's diagnostics hold nothing
/// of it.
#[tokio::test]
async fn each_tool_reads_and_keeps_nothing() {
    let mut world = World::new(HomeKind::Cloud).await;
    let computer = world.computer.clone();
    computer.on_exec(printed);
    let file = Path::new("quokka-dir/quokka-name.txt");
    computer.create_dir(file.parent().unwrap()).await.unwrap();
    computer.write(file, b"quokka file text").await.unwrap();
    let search = FakeSearch::start().await;
    let calls = [
        ("c-read", "read", r#"{"path":"quokka-dir/quokka-name.txt"}"#),
        ("c-list", "list", r#"{"path":"quokka-dir"}"#),
        ("c-search", "search", r#"{"pattern":"quokka pattern"}"#),
        (
            "c-page",
            "read_page",
            r#"{"url":"https://quokka.example/in"}"#,
        ),
        (
            "c-web",
            "web_search",
            r#"{"query":"quokka query","count":1}"#,
        ),
        ("c-skill", "read_skill", r#"{"name":"shopping"}"#),
    ];
    let question = r#"{"question":"Which quokka?","options":["Red","Blue"]}"#;
    let (provider, running) = start(
        &mut world,
        &search,
        computer.clone(),
        Reach::Public,
        [
            Reply::calls("quokka plan", &calls),
            Reply::calls("quokka ask", &[("c-ask", "ask_user", question)]),
        ],
    )
    .await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(&world, home);
    let (diagnostics, _capture) = Lines::capture_at(tracing::Level::DEBUG);
    trace_probe("public diagnostic");

    let (run, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    let ended = outcome(&mut device, &mut path).await;
    assert_eq!(ended, IncognitoOutcome::Done);

    for (call, found) in [
        ("c-read", "quokka file text"),
        ("c-list", "quokka-name.txt"),
        ("c-search", "quokka match"),
        ("c-page", "quokka page text"),
        ("c-web", "Result 1 for quokka query"),
        ("c-skill", "# Shopping"),
    ] {
        let (text, is_error) = result(&path, call);
        assert!(!is_error, "{call}: {text}");
        assert!(text.contains(found), "{call}: {text}");
    }
    assert!(!result(&path, "c-ask").1);
    assert_eq!(search.searches().len(), 1);

    // The question ended the turn, so the model wasn't asked again.
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    let offered = OFFERED.into_iter().chain(["probe"]).collect();
    assert_eq!(declared(&requests[0]), offered);
    let system = requests[0]["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("This chat is incognito"));

    // The search's command and curl, and nothing else.
    let mut after = before;
    after.execs += 2;
    assert_eq!(Saved::read(&world, home), after);
    no_private(&diagnostics);
    running.stop().await;
    assert_eq!(world.backend.log(), after.log);
}

/// A tool that fails says why to the model alone.
#[tokio::test]
async fn a_failed_tool_leaves_nothing_in_diagnostics() {
    let mut world = World::new(HomeKind::Cloud).await;
    let computer = world.computer.clone();
    computer.on_exec(|_| ExecOutput {
        stdout: Vec::new(),
        stderr: b"quokka failure".to_vec(),
        status: ExitStatus::Code(2),
    });
    let search = FakeSearch::start().await;
    search.answer_next(Next::Failed("quokka provider".to_owned()));
    let calls = [
        ("c-read", "read", r#"{"path":"quokka.txt"}"#),
        ("c-list", "list", r#"{"path":"quokka"}"#),
        ("c-search", "search", r#"{"pattern":"quokka"}"#),
        (
            "c-page",
            "read_page",
            r#"{"url":"https://quokka.example/"}"#,
        ),
        ("c-web", "web_search", r#"{"query":"quokka"}"#),
        ("c-skill", "read_skill", r#"{"name":"quokka"}"#),
        ("c-input", "read", r#"{"quokka":1}"#),
    ];
    let (_provider, running) = start(
        &mut world,
        &search,
        computer.clone(),
        Reach::Public,
        [Reply::calls("", &calls), Reply::stall("quokka partial")],
    )
    .await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(&world, home);
    let (diagnostics, _capture) = Lines::capture_at(tracing::Level::DEBUG);
    trace_probe("public diagnostic");

    let (run, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    until_text(&mut device, "quokka partial", &mut path).await;
    stop(&mut device, &run).await;
    let ended = outcome(&mut device, &mut path).await;
    assert_eq!(ended, IncognitoOutcome::Stopped);
    for (call, ..) in calls {
        let (text, is_error) = result(&path, call);
        assert!(is_error, "{call}: {text}");
    }

    let mut after = before;
    after.execs += 2;
    assert_eq!(Saved::read(&world, home), after);
    no_private(&diagnostics);
    running.stop().await;
}

/// On a machine without a sandbox, a tool that runs a program waits for an
/// approval, which the home keeps nothing of.
#[tokio::test]
async fn a_gated_tool_runs_once_approved() {
    let mut world = World::new(HomeKind::Machine).await;
    let computer = world.computer.clone();
    computer.on_exec(printed);
    let search = FakeSearch::start().await;
    let input = r#"{"pattern":"quokka pattern"}"#;
    let (_provider, running) = start(
        &mut world,
        &search,
        computer.clone(),
        Reach::Public,
        [
            Reply::calls("", &[("c-search", "search", input)]),
            Reply::stall("quokka partial"),
        ],
    )
    .await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(&world, home);
    let (diagnostics, _capture) = Lines::capture_at(tracing::Level::DEBUG);
    trace_probe("public diagnostic");

    let (run, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    let ended = outcome(&mut device, &mut path).await;
    let IncognitoOutcome::Approval { call, receipt } = ended else {
        panic!("Expected an approval, got {ended:?}");
    };
    assert_eq!(Saved::read(&world, home), before);

    approve(&mut device, &run, &path, call, receipt).await;
    until_text(&mut device, "quokka partial", &mut path).await;
    stop(&mut device, &run).await;
    let ended = outcome(&mut device, &mut path).await;
    assert_eq!(ended, IncognitoOutcome::Stopped);
    let (text, is_error) = result(&path, "c-search");
    assert!(!is_error && text.contains("quokka match"), "{text}");

    let mut after = before;
    after.execs += 1;
    assert_eq!(Saved::read(&world, home), after);
    no_private(&diagnostics);
    running.stop().await;
}

/// Without a computer, the home fetches a page itself, and neither it nor
/// the libraries it fetches with say which.
#[tokio::test]
async fn a_home_without_a_computer_reads_the_web() {
    let mut world = World::without_computer().await;
    let (search, site) = (FakeSearch::start().await, large_site().await);
    let page = r#"{"url":"http://quokka.example/quokka-page"}"#;
    let calls = [
        ("c-page", "read_page", page),
        ("c-web", "web_search", r#"{"query":"quokka","count":1}"#),
        ("c-read", "read", r#"{"path":"quokka.txt"}"#),
    ];
    let (provider, running) = start(
        &mut world,
        &search,
        Arc::new(NoComputer),
        Reach::Local(site),
        [Reply::calls("", &calls), Reply::stall("quokka partial")],
    )
    .await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(&world, home);
    let (diagnostics, _capture) = Lines::capture_at(tracing::Level::DEBUG);
    trace_probe("public diagnostic");

    let (run, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    until_text(&mut device, "quokka partial", &mut path).await;
    stop(&mut device, &run).await;
    outcome(&mut device, &mut path).await;
    let (text, is_error) = result(&path, "c-page");
    assert!(!is_error && text.contains("quokka line"), "{text}");
    let (text, is_error) = result(&path, "c-web");
    assert!(!is_error && text.contains("Result 1 for quokka"), "{text}");
    assert_eq!(result(&path, "c-read"), ("Tool read not found", true));

    let offered =
        BTreeSet::from(["read_page", "web_search", "read_skill", "ask_user"]);
    let with_probe = offered.into_iter().chain(["probe"]).collect();
    assert_eq!(declared(&provider.requests()[0]), with_probe);
    assert_eq!(Saved::read(&world, home), before);
    no_private(&diagnostics);
    running.stop().await;
}

/// A tool that an ordinary chat has and an incognito one doesn't is refused
/// by name, and every tool of an ordinary chat is either offered or listed
/// here as not.
#[tokio::test]
async fn tools_not_offered_are_refused_by_name() {
    for kind in [HomeKind::Machine, HomeKind::Cloud] {
        let mut world = World::new(kind).await;
        let computer = world.computer.clone();
        let search = FakeSearch::start().await;
        let calls = NOT_OFFERED.map(|name| (name, name, "{}"));
        let (provider, running) = start(
            &mut world,
            &search,
            computer,
            Reach::Public,
            [Reply::calls("", &calls), Reply::stall("partial")],
        )
        .await;
        let home = &running.home;
        let ordinary = home.log.read(|model| {
            let prompt = model.prompt(&world.home).expect("A saved prompt");
            json!({ "tools": prompt.tools })
        });
        let mut device = connect(&world, true).await;
        assert!(capable(&mut device).await);
        let before = Saved::read(&world, home);

        let (run, user) = open_turn(home, world.device.writer);
        let mut path = vec![user];
        run_path(&mut device, &run, &path).await;
        until_text(&mut device, "partial", &mut path).await;
        stop(&mut device, &run).await;
        outcome(&mut device, &mut path).await;
        for name in NOT_OFFERED {
            let not_found = format!("Tool {name} not found");
            assert_eq!(result(&path, name), (not_found.as_str(), true));
        }
        let requests = provider.requests();
        let offered = declared(&requests[0]);
        assert!(NOT_OFFERED.iter().all(|name| !offered.contains(name)));
        for name in declared(&ordinary) {
            assert!(
                offered.contains(name) || NOT_OFFERED.contains(&name),
                "{name} is neither offered nor listed as not"
            );
        }
        assert_eq!(Saved::read(&world, home), before);
        running.stop().await;
    }
}

/// Stop, and the loss of the session, each end the program of a tool that
/// would never end, and free the chat for another run.
#[tokio::test]
async fn an_interrupted_tool_leaves_no_program() {
    for lost in [false, true] {
        let mut world = World::new(HomeKind::Cloud).await;
        let files = tempfile::tempdir().unwrap();
        let pipe = files.path().join("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success());
        let search = FakeSearch::start().await;
        let input = r#"{"pattern":"quokka","path":"pipe"}"#;
        let (_provider, running) = start(
            &mut world,
            &search,
            Arc::new(LocalComputer::new(files.path().to_owned())),
            Reach::Public,
            [Reply::calls("", &[("c-search", "search", input)])],
        )
        .await;
        let home = &running.home;
        let mut device = connect(&world, true).await;
        assert!(capable(&mut device).await);
        let before = Saved::read(&world, home);
        let (run, user) = open_turn(home, world.device.writer);
        let mut path = vec![user];
        run_path(&mut device, &run, &path).await;

        // The pipe opens once the program reads it, which then waits for as
        // long as it stays open.
        let written = world
            .until("the program to read the pipe", |_| {
                let mut options = OpenOptions::new();
                let options = options.write(true);
                options.custom_flags(libc::O_NONBLOCK).open(&pipe).ok()
            })
            .await;
        assert!(home.in_use.working(Instant::now()));
        match lost {
            true => drop(device),
            false => {
                stop(&mut device, &run).await;
                let ended = outcome(&mut device, &mut path).await;
                assert_eq!(ended, IncognitoOutcome::Stopped);
            }
        }
        world
            .until("the program to end", |_| {
                let error = (&written).write(b"x").err()?;
                (error.kind() == io::ErrorKind::BrokenPipe).then_some(())
            })
            .await;
        world
            .until("the run to end", |_| {
                let free = !home.in_use.working(Instant::now());
                let private = home.incognito.as_ref().unwrap();
                (free && private.reserve(run.chat).is_some()).then_some(())
            })
            .await;
        assert_eq!(Saved::read(&world, home), before);
        assert_eq!(disk(files.path()), BTreeMap::new());
        running.stop().await;
    }
}

/// Set for [`a_tool_panics_in_a_process_of_its_own`] to run.
const PANICS: &str = "LEXEBOT_TEST_INCOGNITO_PANICS";

/// A panic inside a tool says nothing of what it held, to the log or to
/// standard error. It panics in a process of its own, whose log is set up
/// as a home's is.
#[test]
fn a_panicked_tool_leaves_nothing_in_diagnostics() {
    let (_, path) = module_path!().split_once("::").unwrap();
    let test = format!("{path}::a_tool_panics_in_a_process_of_its_own");
    let output = Command::new(env::current_exe().unwrap())
        .args([test.as_str(), "--exact", "--ignored", "--nocapture"])
        .env(PANICS, "1")
        .env("RUST_LOG", "info")
        .env("RUST_BACKTRACE", "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    assert!(stdout.contains("1 passed"), "{stdout}");
    assert!(stderr.contains("An incognito turn panicked"), "{stderr}");
    assert!(!stderr.contains(PRIVATE), "{stderr}");
    assert!(!stdout.contains(PRIVATE), "{stdout}");
}

#[tokio::test]
#[ignore = "a_panicked_tool_leaves_nothing_in_diagnostics runs it alone"]
async fn a_tool_panics_in_a_process_of_its_own() {
    if env::var_os(PANICS).is_none() {
        return;
    }
    logging::init("info");
    let mut world = World::new(HomeKind::Cloud).await;
    let call = ("c-panic", "panics", r#"{"text":"quokka"}"#);
    let (_provider, running) =
        start_session_home(&mut world, true, [Reply::calls("", &[call])]).await;
    let home = &running.home;
    let private = home.incognito.as_ref().unwrap();
    private.add_tool(Arc::new(Panics));
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(&world, home);
    let (run, user) = open_turn(home, world.device.writer);
    run_path(&mut device, &run, &[user]).await;
    let why = IncognitoRefusal::Turn;
    finished(&mut device, IncognitoOutcome::Failed { why }).await;
    assert_eq!(Saved::read(&world, home), before);
    assert!(private.reserve(run.chat).is_some());
    running.stop().await;
}

/// More images than a request may hold fail the turn for its size.
#[tokio::test]
async fn too_many_images_are_too_large() {
    let mut world = World::new(HomeKind::Cloud).await;
    model_sees_images(&world);
    let (provider, running) = start_session_home(&mut world, true, []).await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(&world, home);

    let (run, first) = open_turn(home, world.device.writer);
    let id = NodeId::from_rng(&mut SysRng::new());
    let second = Node {
        id,
        parent: Some(first.id),
        ..first.clone()
    };
    let run = IncognitoRun { turn: id, ..run };
    let images = (0..17_u8)
        .map(|n| png(if n < 9 { first.id } else { id }, [n, 1, 2]))
        .collect();
    let nodes = vec![first, second];
    run_images(&mut device, &run, IncognitoPath { nodes, images }).await;
    let why = IncognitoRefusal::TooLarge;
    finished(&mut device, IncognitoOutcome::Failed { why }).await;
    assert!(provider.requests().is_empty());
    assert_eq!(Saved::read(&world, home), before);
    running.stop().await;
}

/// A site whose one page takes more than one read to arrive, so that its
/// client still reads it after its headers.
async fn large_site() -> SocketAddr {
    let page = "quokka line\n".repeat((2 << 20) / 12);
    let site = Router::new().fallback(move || future::ready(page.clone()));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, site).await.unwrap() });
    addr
}

/// Reads `device`'s events until `text` streams, adding nodes to `path`.
async fn until_text(
    device: &mut RelayClient,
    text: &str,
    path: &mut Vec<Node>,
) {
    loop {
        match private_event(device).await {
            IncognitoEvent::Node { node, .. } => path.push(node),
            IncognitoEvent::Delta { text: seen, .. } if seen == text => return,
            IncognitoEvent::Delta { .. } => (),
            IncognitoEvent::Finished { outcome, .. } =>
                panic!("Ended early: {outcome:?}"),
            _ => panic!("Expected a turn's events"),
        }
    }
}

async fn stop(device: &mut RelayClient, run: &IncognitoRun) {
    let IncognitoRun { chat, turn, .. } = *run;
    send(device, IncognitoRequest::Stop { chat, turn }).await;
}

/// Checks that `diagnostics`, which hold the public line, hold nothing
/// private.
fn no_private(diagnostics: &Lines) {
    let lines = diagnostics.lines();
    assert!(lines.iter().any(|line| line.contains("public diagnostic")));
    let private = lines.iter().find(|line| {
        line.contains(PRIVATE) || line.contains("private title and input")
    });
    assert_eq!(private, None);
}

/// A tool that panics with what it was given.
struct Panics;

#[async_trait]
impl Tool for Panics {
    fn name(&self) -> &str {
        "panics"
    }

    fn description(&self) -> &str {
        "Panic."
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        input: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        panic!("Panicked with {input}");
    }
}
