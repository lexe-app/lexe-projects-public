//! The browser of an incognito chat: a run has one of its own, which its
//! device alone watches, and which leaves nothing behind.

use std::{
    collections::BTreeMap, env, fs::Permissions, future,
    os::unix::fs::PermissionsExt, process::Stdio,
};

use lexe_bot_agent::computer::local::{Bounds, Fence, LocalComputer};
use lexe_bot_core::session::{BrowserControlOutcome, BrowserFrameOutcome};
use lexe_cloud_browser::fake::{FakeBrowser, Reaction, Site, node};
use tokio::{io, net::TcpListener};

use super::{
    tools::{result, start},
    *,
};
use crate::{
    browser::private::{Folders, PrivateBrowser},
    test_utils::{Lines, search::FakeSearch},
};

const SHOP: &str = "https://quokka.example/shop";
const NEXT: &str = "https://quokka.example/next";

/// A real computer whose browser is a script, which writes wherever it is
/// told to and runs on, and whose DevTools are the fake's.
struct Rig {
    fake: FakeBrowser,
    /// The computer's home directory.
    files: tempfile::TempDir,
    /// The script, and what it says it was given.
    bin: tempfile::TempDir,
    computer: Arc<LocalComputer>,
}

/// What the script says of itself.
struct Seen {
    /// Where it was started.
    folder: PathBuf,
    /// Its process and its child's.
    processes: [String; 2],
    args: Vec<String>,
}

/// How a run ends.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum End {
    Asked,
    Stopped,
    Lost,
}

impl Rig {
    /// Writes a marker to each place a program may take for its files, and
    /// says where that was, its two processes and its arguments.
    const BROWSER: &str = r#"#!/bin/sh
        for arg; do
            case $arg in --user-data-dir=*) profile=${arg#*=} ;; esac
        done
        for dir in "$profile" "$HOME" "$TMPDIR" "$XDG_CACHE_HOME" \
            "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_STATE_HOME" .; do
            echo quokka >"$dir/quokka-file" || exit
        done
        echo "quokka log" >&2
        sleep 600 &
        printf '%s\n' "$PWD" "$$" "$!" "$@" >"$0-seen.part"
        mv "$0-seen.part" "$0-seen"
        printf '%s' "$(cat "$0-port")" >"$profile/DevToolsActivePort"
        wait
    "#;

    async fn new() -> Self {
        let fake = FakeBrowser::default();
        let port = fake.run();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let devtools = fake.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut fake = devtools.connect(port).unwrap();
                tokio::spawn(async move {
                    let _ =
                        io::copy_bidirectional(&mut stream, &mut fake).await;
                });
            }
        });

        let (files, bin) =
            (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let brave = bin.path().join("brave");
        fs::write(&brave, Self::BROWSER).unwrap();
        fs::set_permissions(&brave, Permissions::from_mode(0o755)).unwrap();
        let port = FakeBrowser::port_file(addr.port());
        fs::write(bin.path().join("brave-port"), port).unwrap();

        let path = env::var("PATH").unwrap();
        let path = format!("{}:{path}", bin.path().display());
        let bounds = Bounds {
            sandbox: Some(Arc::new(vec!["env".to_owned()])),
            ..Bounds::default()
        };
        let fence = Fence {
            bounds: bounds.fixed(),
            env: vec![("PATH".to_owned(), path)],
            ..Fence::default()
        };
        let computer =
            Arc::new(LocalComputer::fenced(files.path().to_owned(), fence));
        Self {
            fake,
            files,
            bin,
            computer,
        }
    }

    fn seen(&self) -> Option<Seen> {
        Seen::read(self.bin.path())
    }

    /// Waits until the browser is told to go to a page.
    async fn asked(&self, world: &World) {
        let asked = |_: &Model| {
            (!self.fake.sent("Page.navigate").is_empty()).then_some(())
        };
        world.until("the page to be asked for", asked).await;
    }

    /// Waits until nothing is left of the browser.
    async fn gone(&self, world: &World) {
        let seen = self.seen().expect("The browser ran");
        let gone = |_: &Model| seen.is_gone().then_some(());
        world.until("the browser and its files to go", gone).await;
    }
}

impl Seen {
    /// What the script in `bin` said of itself; `None` before it ran.
    fn read(bin: &Path) -> Option<Self> {
        let seen = fs::read_to_string(bin.join("brave-seen")).ok()?;
        let mut lines = seen.lines().map(str::to_owned);
        Some(Self {
            folder: PathBuf::from(lines.next().unwrap()),
            processes: [lines.next().unwrap(), lines.next().unwrap()],
            args: lines.collect(),
        })
    }

    fn is_gone(&self) -> bool {
        !self.folder.exists() && !self.processes.iter().any(|pid| runs(pid))
    }
}

/// Whether process `pid` runs, and isn't a zombie, whose command line is
/// empty.
fn runs(pid: &str) -> bool {
    let line = fs::read(format!("/proc/{pid}/cmdline"));
    line.is_ok_and(|line| !line.is_empty())
}

/// A shop's page, each element on a row of its own.
fn shop() -> Site {
    let editable = json!({ "value": "plaintext" });
    let mut field = node(2, "textbox", "quokka field", &[]);
    field["properties"] = json!([{ "name": "editable", "value": editable }]);
    let mut sizes = node(3, "combobox", "quokka size", &[11, 12]);
    sizes["value"] = json!({ "value": "Small" });
    let option = |id, name| {
        let mut option = node(id, "option", name, &[]);
        option["properties"] = json!([]);
        option
    };
    let nodes = vec![
        node(1, "RootWebArea", "quokka shop", &[2, 3, 4, 5]),
        field,
        sizes,
        option(11, "Small"),
        option(12, "Large"),
        node(4, "button", "quokka button", &[]),
        node(5, "button", "quokka photo", &[]),
    ];
    Site {
        title: "quokka shop".to_owned(),
        nodes: Value::Array(nodes),
    }
}

fn next() -> Site {
    let nodes = vec![
        node(1, "RootWebArea", "quokka next", &[2]),
        node(2, "paragraph", "", &[3]),
        node(3, "StaticText", "quokka plushies", &[]),
    ];
    Site {
        title: "quokka next".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// The answer to `device`'s ask for a picture of `chat`'s tab.
async fn frame(device: &mut RelayClient, chat: ChatId) -> BrowserFrameOutcome {
    device
        .send(ToHome::BrowserFrame {
            request: 7,
            chat,
            after: None,
            max_width: 800,
        })
        .await;
    device
        .message(|message| match message {
            ToClient::BrowserFrame {
                request: 7,
                outcome,
            } => Some(outcome.clone()),
            _ => None,
        })
        .await
}

/// The answer to `device`'s ask to take `chat`'s tab.
async fn take(device: &mut RelayClient, chat: ChatId) -> BrowserControlOutcome {
    device
        .send(ToHome::BrowserControl {
            request: 8,
            chat,
            take: true,
        })
        .await;
    device
        .message(|message| match message {
            ToClient::BrowserControl {
                request: 8,
                outcome,
            } => Some(outcome.clone()),
            _ => None,
        })
        .await
}

/// Each browser tool works, the run's device watches it and no other
/// device does, and the turn's end leaves nothing of it.
#[tokio::test]
async fn each_browser_tool_runs_and_keeps_nothing() {
    let mut world = World::new(HomeKind::Cloud).await;
    let rig = Rig::new().await;
    rig.fake.serve(SHOP, shop());
    rig.fake.serve(NEXT, next());
    rig.fake.on_click(5, vec![Reaction::Chooser]);
    fs::write(rig.files.path().join("quokka.jpg"), "quokka photo").unwrap();
    let shop = format!(r#"{{"url":"{SHOP}"}}"#);
    let next = format!(r#"{{"url":"{NEXT}"}}"#);
    let secret = r#"{"ref":"e1","element":"it","secret":"quokka-secret",
                     "site":"quokka.example"}"#;
    let pays = r#"{"ref":"e3","element":"it","pays":true,"settles":"quokka"}"#;
    let calls = [
        ("c-open", "browser_open", shop.as_str()),
        (
            "c-type",
            "browser_type",
            r#"{"ref":"e1","element":"it","text":"quokka text"}"#,
        ),
        (
            "c-choose",
            "browser_choose",
            r#"{"ref":"e2","element":"it","option":"Large"}"#,
        ),
        (
            "c-click",
            "browser_click",
            r#"{"ref":"e3","element":"it","pays":false}"#,
        ),
        ("c-key", "browser_key", r#"{"key":"End","pays":false}"#),
        (
            "c-upload",
            "browser_upload",
            r#"{"ref":"e4","element":"it","path":"quokka.jpg"}"#,
        ),
        // Refused, each in its own words.
        ("c-secret", "browser_type", secret),
        ("c-pays", "browser_click", pays),
        ("c-hand", "browser_hand_over", r#"{"why":"quokka"}"#),
        ("c-next", "browser_open", next.as_str()),
        ("c-read", "browser_read", "{}"),
        ("c-back", "browser_back", "{}"),
        ("c-tabs", "browser_tabs", "{}"),
    ];
    let search = FakeSearch::start().await;
    let (_provider, running) = start(
        &mut world,
        &search,
        rig.computer.clone(),
        Reach::Public,
        [Reply::calls("", &calls), Reply::stall("quokka partial")],
    )
    .await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    let mut other = connect(&world, true).await;
    assert!(capable(&mut device).await);
    assert!(capable(&mut other).await);
    let (before, files) = (Saved::read(&world, home), disk(rig.files.path()));
    let (diagnostics, _capture) = Lines::capture_at(tracing::Level::DEBUG);
    trace_probe("public diagnostic");

    let (run, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    until_text(&mut device, "quokka partial", &mut path).await;

    for (call, found) in [
        ("c-open", "quokka shop"),
        ("c-type", "quokka field"),
        ("c-choose", "Large"),
        ("c-click", ""),
        ("c-key", ""),
        ("c-upload", "quokka photo"),
        ("c-next", "quokka plushies"),
        ("c-read", "quokka plushies"),
        ("c-back", "quokka shop"),
        ("c-tabs", "quokka shop"),
    ] {
        let (text, is_error) = result(&path, call);
        assert!(!is_error, "{call}: {text}");
        assert!(text.contains(found), "{call}: {text}");
    }
    for (call, why) in [
        ("c-secret", "can't use the user's saved secrets"),
        ("c-pays", "can't ask the user to approve"),
        ("c-hand", "Tool browser_hand_over not found"),
    ] {
        let (text, is_error) = result(&path, call);
        assert!(is_error && text.contains(why), "{call}: {text}");
    }
    let uploaded = rig.files.path().join("quokka.jpg");
    let uploaded = uploaded.canonicalize().unwrap();
    assert_eq!(rig.fake.files(), [[uploaded.to_str().unwrap()]]);

    // All it writes goes to a folder in memory that only its user reads.
    let Seen { folder, args, .. } = rig.seen().unwrap();
    assert!(folder.starts_with("/dev/shm"), "{folder:?}");
    let mode = fs::metadata(&folder).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    assert!(folder.join("quokka-file").exists());
    assert!(args.iter().any(|arg| arg == "--headless=new"));
    assert_eq!(disk(rig.files.path()), files);

    let BrowserFrameOutcome::Frame { .. } = frame(&mut device, run.chat).await
    else {
        panic!("The run's device sees no picture");
    };
    let others = frame(&mut other, run.chat).await;
    assert!(matches!(others, BrowserFrameOutcome::Closed { .. }));
    let taken = take(&mut other, run.chat).await;
    assert!(matches!(taken, BrowserControlOutcome::Refused { .. }));

    stop(&mut device, &run).await;
    let ended = outcome(&mut device, &mut path).await;
    assert_eq!(ended, IncognitoOutcome::Stopped);
    rig.gone(&world).await;
    let closed = frame(&mut device, run.chat).await;
    assert!(matches!(closed, BrowserFrameOutcome::Closed { .. }));
    assert_eq!(disk(rig.files.path()), files);
    assert_eq!(Saved::read(&world, home), before);
    no_private(&diagnostics);
    running.stop().await;
}

/// The browser goes with its run, however that ends: at a question to the
/// user, at Stop and as the session is lost, both during a call that waits
/// for a page.
#[tokio::test]
async fn a_browser_ends_with_its_run() {
    for end in [End::Asked, End::Stopped, End::Lost] {
        let mut world = World::new(HomeKind::Cloud).await;
        let rig = Rig::new().await;
        rig.fake.serve(SHOP, shop());
        if end != End::Asked {
            rig.fake.stall(SHOP);
        }
        let shop = format!(r#"{{"url":"{SHOP}"}}"#);
        let question = r#"{"question":"Which quokka?","options":["A","B"]}"#;
        let calls = [
            ("c-open", "browser_open", shop.as_str()),
            ("c-ask", "ask_user", question),
        ];
        let search = FakeSearch::start().await;
        let (_provider, running) = start(
            &mut world,
            &search,
            rig.computer.clone(),
            Reach::Public,
            [Reply::calls("", &calls)],
        )
        .await;
        let home = &running.home;
        let mut device = connect(&world, true).await;
        assert!(capable(&mut device).await);
        let before = Saved::read(&world, home);
        let (run, user) = open_turn(home, world.device.writer);
        let mut path = vec![user];
        run_path(&mut device, &run, &path).await;

        if end != End::Asked {
            rig.asked(&world).await;
            assert!(rig.seen().unwrap().folder.exists());
        }
        match end {
            End::Asked => {
                let ended = outcome(&mut device, &mut path).await;
                assert_eq!(ended, IncognitoOutcome::Done);
                assert!(!result(&path, "c-open").1);
            }
            End::Stopped => {
                stop(&mut device, &run).await;
                let ended = outcome(&mut device, &mut path).await;
                assert_eq!(ended, IncognitoOutcome::Stopped);
            }
            End::Lost => drop(device),
        }
        rig.gone(&world).await;
        world
            .until("the run to end", |_| {
                let free = !home.in_use.working(Instant::now());
                (free && is_free(home, &run)).then_some(())
            })
            .await;
        assert_eq!(disk(rig.files.path()), BTreeMap::new(), "{end:?}");
        assert_eq!(Saved::read(&world, home), before, "{end:?}");
        running.stop().await;
    }
}

/// A computer that gives the browser no folder in memory has none of it on
/// its disk instead.
#[tokio::test]
async fn without_a_folder_in_memory_no_browser_starts() {
    let mut world = World::new(HomeKind::Cloud).await;
    let computer = world.computer.clone();
    let search = FakeSearch::start().await;
    let call = ("c-open", "browser_open", r#"{"url":"https://a.example/"}"#);
    let (_provider, running) = start(
        &mut world,
        &search,
        computer.clone(),
        Reach::Public,
        [Reply::calls("", &[call]), Reply::stall("quokka partial")],
    )
    .await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let mut after = Saved::read(&world, home);
    let (run, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    until_text(&mut device, "quokka partial", &mut path).await;
    let (text, is_error) = result(&path, "c-open");
    assert!(is_error && text.contains(PrivateBrowser::UNMADE), "{text}");

    stop(&mut device, &run).await;
    outcome(&mut device, &mut path).await;
    // The folder's command alone.
    after.execs += 1;
    assert_eq!(Saved::read(&world, home), after);
    running.stop().await;
}

/// Names a folder for [`a_home_runs_until_killed`] to run, and say there
/// where its browser's script is.
const KILLED: &str = "LEXEBOT_TEST_INCOGNITO_KILLED";

/// A home killed in a run, with no time to end anything, leaves no browser
/// and no file of one: its computer, which runs on, sees it gone.
#[tokio::test]
async fn a_killed_home_leaves_no_browser() {
    let dir = tempfile::tempdir().unwrap();
    let (_, path) = module_path!().split_once("::").unwrap();
    let test = format!("{path}::a_home_runs_until_killed");
    let mut home = tokio::process::Command::new(env::current_exe().unwrap())
        .args([test.as_str(), "--exact", "--ignored"])
        .env(KILLED, dir.path())
        // It leaves its own files too.
        .env("TMPDIR", dir.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let ready = dir.path().join("ready");
    let bin = poll("the home's browser to open a page", || {
        fs::read_to_string(&ready).ok()
    });
    let seen = Seen::read(Path::new(&bin.await)).unwrap();
    assert!(seen.folder.join("quokka-file").exists());
    assert!(seen.processes.iter().all(|pid| runs(pid)));

    home.kill().await.unwrap();
    let gone = || seen.is_gone().then_some(());
    poll("the browser and its files to go", gone).await;
}

#[tokio::test]
#[ignore = "a_killed_home_leaves_no_browser runs it alone, and kills it"]
async fn a_home_runs_until_killed() {
    let Some(dir) = env::var_os(KILLED).map(PathBuf::from) else {
        return;
    };
    let mut world = World::new(HomeKind::Cloud).await;
    let rig = Rig::new().await;
    rig.fake.stall(SHOP);
    let shop = format!(r#"{{"url":"{SHOP}"}}"#);
    let call = ("c-open", "browser_open", shop.as_str());
    let search = FakeSearch::start().await;
    let (_provider, running) = start(
        &mut world,
        &search,
        rig.computer.clone(),
        Reach::Public,
        [Reply::calls("", &[call])],
    )
    .await;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let (run, user) = open_turn(&running.home, world.device.writer);
    run_path(&mut device, &run, &[user]).await;
    rig.asked(&world).await;
    let part = dir.join("ready.part");
    fs::write(&part, rig.bin.path().to_str().unwrap()).unwrap();
    fs::rename(part, dir.join("ready")).unwrap();
    future::pending::<()>().await;
}

/// A home that starts removes the browser folders that an earlier process
/// of its own left, with what still runs there, and no other home's.
#[tokio::test]
async fn a_start_removes_folders_left_in_memory() {
    let mut world = World::new(HomeKind::Cloud).await;
    let rig = Rig::new().await;
    let left = left_folder(&Folders::of(world.home));
    let others = left_folder(&Folders::of(HomeId::from_array([0xee; 16])));
    let mut browser = tokio::process::Command::new("sleep")
        .arg("600")
        .current_dir(left.path())
        .kill_on_drop(true)
        .spawn()
        .unwrap();

    let search = FakeSearch::start().await;
    let (_provider, running) =
        start(&mut world, &search, rig.computer.clone(), Reach::Public, [])
            .await;
    let killed = tokio::time::timeout(PATIENCE, browser.wait()).await;
    assert!(
        !killed
            .expect("What runs there is killed")
            .unwrap()
            .success()
    );
    world
        .until("the folder to go", |_| {
            (!left.path().exists()).then_some(())
        })
        .await;
    assert!(others.path().join("quokka-file").exists());
    running.stop().await;
}

/// A process removes no folder of one that still runs, nor of a home whose id
/// is its own but for the last byte, and does remove what a killed one left,
/// though a browser that it left there still names the folder.
#[tokio::test]
async fn only_folders_of_a_homes_dead_processes_go() {
    let rig = Rig::new().await;
    let computer = &*rig.computer;
    let home = HomeId::from_array([7; 16]);
    let mut alike = [7; 16];
    alike[15] = 8;
    let alike = HomeId::from_array(alike);

    let (running, keeper) = Folders::of(home).make(computer).await;
    let (others_running, _keeper) = Folders::of(alike).make(computer).await;
    let others_left = left_folder(&Folders::of(alike));
    let left = left_folder(&Folders::of(home));
    let mut browser = tokio::process::Command::new("sh")
        .args(["-c", "sleep 600; :", "sh"])
        .arg(format!("--user-data-dir={}/profile", left.path().display()))
        .kill_on_drop(true)
        .spawn()
        .unwrap();

    let starts = Folders::of(home);
    let (own, _own_keeper) = starts.make(computer).await;
    starts.remove_left(computer).await;
    assert!(!left.path().exists());
    assert!(!browser.wait().await.unwrap().success());
    for kept in [&running, &others_running, others_left.path(), &own] {
        assert!(kept.exists(), "{kept:?}");
    }

    // The running process's folder goes as its browser ends.
    drop(keeper);
    poll("the folder to go", || (!running.exists()).then_some(())).await;
}

/// Chromium keeps a socket in its temporary folder, and doesn't start if the
/// socket's path is longer than the system takes.
#[tokio::test]
async fn a_folders_path_leaves_room_for_chromiums_socket() {
    const MAX: usize = 107;
    let rig = Rig::new().await;
    let folders = Folders::of(HomeId::from_array([0xff; 16]));
    let (folder, _keeper) = folders.make(&*rig.computer).await;
    let socket = folder.join(".org.chromium.Chromium.XXXXXX/SingletonSocket");
    let len = socket.as_os_str().len();
    assert!(len <= MAX, "{socket:?} has {len} bytes");
}

/// A folder in memory that a killed process, whose folders are `folders`,
/// left behind.
fn left_folder(folders: &Folders) -> tempfile::TempDir {
    let prefix = folders.prefix().strip_prefix("/dev/shm/").unwrap();
    let folder = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir_in("/dev/shm")
        .unwrap();
    fs::write(folder.path().join("quokka-file"), "quokka").unwrap();
    folder
}

/// What `look` finds, once it does.
async fn poll<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let found = async {
        loop {
            if let Some(found) = look() {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    let found = tokio::time::timeout(PATIENCE, found).await;
    found.unwrap_or_else(|_| panic!("Waited for {what}"))
}
