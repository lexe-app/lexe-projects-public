use std::{
    fs::{self, Permissions},
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process, thread,
    time::Duration,
};

use serde_json::json;
use tokio::time;

use super::*;
use crate::browser::fake::{FakeBrowser, Site};

/// The directory of the tests' browser, as lexe.bot's.
const DIR: &str = ".local/share/lexe-bot";

#[tokio::test]
async fn a_call_starts_the_browser_and_the_next_reuses_it() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let driver = test_driver();

    let loaded = open(&driver, &*computer, "https://example.com/").await;
    assert_eq!(loaded.unwrap().title, "Example");
    assert_eq!(browser.starts(), 1);
    let start = &computer.execs()[0];
    assert_eq!(start.argv[..2], ["sh", "-c"]);
    assert_eq!(start.argv[4..7], [DIR, "600", "test-browser"]);
    assert!(
        start
            .argv
            .iter()
            .any(|arg| arg == "--remote-debugging-port=0")
    );
    let display = ("DISPLAY".to_owned(), ":7".to_owned());
    assert_eq!(start.env, [display]);

    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    assert_eq!(browser.starts(), 1);
}

#[tokio::test]
async fn a_running_browser_is_attached_by_its_file_or_its_log() {
    // By `DevToolsActivePort`.
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let port = browser.run();
    let port_file = FakeBrowser::port_file(port);
    write(&*computer, &config().port_file(), &port_file).await;
    let driver = test_driver();
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    assert_eq!(browser.starts(), 1);

    // By its log, for a file not written, or half written.
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let port = browser.run();
    write(&*computer, &config().port_file(), &format!("{port}\n")).await;
    let log = format!(
        "[1:1:ERROR:bus.cc] Failed to connect to the bus\n\n\
         DevTools listening on ws://127.0.0.1:{port}/devtools/browser/fake\n"
    );
    write(&*computer, &config().log(), &log).await;
    let driver = test_driver();
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    assert_eq!(browser.starts(), 1);
}

#[tokio::test]
async fn a_stale_file_starts_a_browser() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    // A browser that has since closed wrote it.
    let stale = FakeBrowser::port_file(39999);
    write(&*computer, &config().port_file(), &stale).await;

    let driver = test_driver();
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    assert_eq!(browser.starts(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_unused_browser_is_closed_and_started_again() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let driver = test_driver();

    // Each call puts the close off.
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    time::sleep(config().idle - Duration::from_secs(60)).await;
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    time::sleep(config().idle - Duration::from_secs(60)).await;
    assert_eq!(browser.closes(), 0);

    time::sleep(Duration::from_secs(120)).await;
    assert_eq!(browser.closes(), 1);
    assert!(!browser.is_running());

    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    assert_eq!(browser.starts(), 2);
}

#[tokio::test]
async fn a_dead_browser_or_a_closed_tab_is_noticed() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let driver = test_driver();
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();

    browser.die();
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    assert_eq!(browser.starts(), 2);

    // The browser restored the call's tab, which the call found again.
    let created = || {
        let methods = browser.methods();
        methods
            .iter()
            .filter(|m| *m == "Target.createTarget")
            .count()
    };
    assert_eq!(created(), 0);

    browser.close_tabs();
    let loaded = open(&driver, &*computer, "https://example.com/").await;
    assert_eq!(loaded.unwrap().url, "https://example.com/");
    assert_eq!(browser.starts(), 2);
    assert_eq!(created(), 1);
}

#[tokio::test]
async fn a_failed_load_says_so_and_a_download_is_saved() {
    let (browser, computer) = FakeBrowser::on_machine();
    browser.serve_download("https://example.com/report");
    let driver = test_driver();

    let failed = open(&driver, &*computer, "https://nowhere.example/").await;
    let Err(DriverError::Failed(why)) = failed else {
        panic!("loaded");
    };
    assert_eq!(why, "The page didn't load: net::ERR_NAME_NOT_RESOLVED");

    let url = Url::parse("https://example.com/report").unwrap();
    let outcome = driver.open(&*computer, None, &url, &mut |_| ()).await;
    let outcome = outcome.unwrap();
    assert!(matches!(outcome.shown, Shown::Nothing));
    let [download] = &outcome.happened.downloads.kept[..] else {
        panic!("Not one download");
    };
    assert_eq!(download.name, "report.pdf");
    let path = format!("{}/report.pdf", FakeBrowser::DOWNLOADS);
    assert_eq!(download.path, path);
    assert_eq!(download.saved, Saved::Done { bytes: 1234 });
}

#[tokio::test]
async fn a_browser_that_cant_start_says_why() {
    let (_, computer) = FakeBrowser::on_machine();
    computer.on_exec(|_| ExecOutput {
        stdout: Vec::new(),
        stderr: b"Missing X server or $DISPLAY\n".to_vec(),
        status: Some(ExitStatus::Code(1)),
    });
    let driver = test_driver();
    let failed = open(&driver, &*computer, "https://example.com/").await;
    let Err(DriverError::Failed(why)) = failed else {
        panic!("started");
    };
    assert!(why.ends_with("Missing X server or $DISPLAY"), "{why}");

    computer.on_exec(|_| ExecOutput {
        stdout: Vec::new(),
        stderr: Vec::new(),
        status: Some(ExitStatus::Code(127)),
    });
    let failed = open(&driver, &*computer, "https://example.com/").await;
    let Err(DriverError::Failed(why)) = failed else {
        panic!("started");
    };
    assert_eq!(
        why,
        "The browser, test-browser, isn't installed on this computer"
    );
}

/// The start script, run by `sh` with a stand-in for the browser, removes
/// the lock that a browser killed with its computer left, though it names
/// another computer, and prints the endpoint the browser writes. On Linux,
/// a browser of ours that holds the lock but didn't answer is killed.
#[test]
fn a_start_clears_the_lock_of_a_killed_browser() {
    // Like Chromium, it refuses a profile with a lock. Otherwise it takes
    // the lock and writes its port file.
    const BROWSER: &str = r#"#!/bin/sh
        for arg; do
            case $arg in --user-data-dir=*) dir=${arg#*=} ;; esac
        done
        [ -L "$dir/SingletonLock" ] && { echo "Profile in use" >&2; exit 21; }
        ln -s "test-$$" "$dir/SingletonLock"
        printf '9222\n/devtools/browser/x' >"$dir/DevToolsActivePort"
        sleep 10
    "#;
    let home = tempfile::tempdir().unwrap();
    let profile = home.path().join(DIR).join("browser");
    let lock = profile.join("SingletonLock");
    fs::create_dir_all(&profile).unwrap();
    let browser = home.path().join("browser");
    fs::write(&browser, BROWSER).unwrap();
    fs::set_permissions(&browser, Permissions::from_mode(0o755)).unwrap();
    let start = || {
        let started = process::Command::new("sh")
            .args(["-c", Driver::START, "sh", DIR, "50"])
            .arg(&browser)
            .current_dir(home.path())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&started.stderr);
        assert!(started.status.success(), "{stderr}");
        assert_eq!(started.stdout, b"9222\n/devtools/browser/x");
        // The browser that holds the lock now.
        let holder = fs::read_link(&lock).unwrap();
        let holder = holder.to_str().unwrap().strip_prefix("test-").unwrap();
        holder.parse::<u32>().unwrap()
    };

    symlink("other-computer-4242", &lock).unwrap();
    let first = start();
    // The first runs on, as if it didn't answer.
    let second = start();
    assert_ne!(second, first);
    if cfg!(target_os = "linux") {
        // Killed, and gone or a zombie, whose command line is empty.
        thread::sleep(Duration::from_millis(200));
        let cmdline = fs::read(format!("/proc/{first}/cmdline"));
        assert!(cmdline.unwrap_or_default().is_empty(), "{first} runs");
    }
    for pid in [first, second] {
        let _ = process::Command::new("kill").arg(pid.to_string()).output();
    }
}

#[test]
fn an_endpoint_is_read_as_the_browser_writes_it() {
    let endpoint = |port, path: &str| {
        Some(Endpoint {
            port,
            path: path.to_owned(),
        })
    };
    let path = "/devtools/browser/22dc57fa-d2f2-4fe7-8eb3-d15496f993ed";
    assert_eq!(
        Endpoint::parse(&format!("39361\n{path}")),
        endpoint(39361, path)
    );
    let line = format!("\nDevTools listening on ws://127.0.0.1:9334{path}\n");
    assert_eq!(Endpoint::parse(&line), endpoint(9334, path));
    assert_eq!(Endpoint::parse("39361\n"), None);
    assert_eq!(Endpoint::parse("39361\n/json/version"), None);
}

#[tokio::test]
async fn a_new_driver_gives_each_session_its_tab_back() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, None, "https://example.org/")
        .await
        .unwrap();
    // Tab 1 closed, its number is given to no other tab.
    driver
        .close(&*computer, None, 1, &mut |_| ())
        .await
        .unwrap();
    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    let numbers = [(2, Some(InUse::Elsewhere)), (3, Some(InUse::Here))];
    assert_eq!(listed(&driver, &*computer, one).await, numbers);

    // `lexebot` restarted, and attaches to the browser that ran on.
    drop(driver);
    let port = browser.port().unwrap();
    let port_file = FakeBrowser::port_file(port);
    write(&*computer, &config().port_file(), &port_file).await;
    let driver = test_driver();
    let example = read(&driver, &*computer, one).await.unwrap();
    assert_eq!(example.title, "Example");
    let other = read(&driver, &*computer, None).await.unwrap();
    assert_eq!(other.title, "Other");
    assert_eq!(listed(&driver, &*computer, one).await, numbers);
    assert_eq!(browser.starts(), 1);

    // The computer slept, which killed both.
    drop(driver);
    browser.die();
    let driver = test_driver();
    let example = read(&driver, &*computer, one).await.unwrap();
    assert_eq!(example.title, "Example");
    let other = read(&driver, &*computer, None).await.unwrap();
    assert_eq!(other.title, "Other");
    assert_eq!(listed(&driver, &*computer, one).await, numbers);
    assert_eq!(browser.starts(), 2);
}

#[tokio::test]
async fn the_kept_file_follows_the_sessions_tabs() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, None, "https://example.org/")
        .await
        .unwrap();
    let kept = || {
        let file = computer.file(&config().tabs_file).unwrap();
        serde_json::from_slice::<Value>(&file).unwrap()
    };
    let other = json!({
        "chat": null, "target": "t2", "number": 2,
        "url": "https://example.org/",
    });
    let expected = json!({
        "last": 2,
        "tabs": [
            {
                "chat": "01".repeat(16), "target": "t1", "number": 1,
                "url": "https://example.com/",
            },
            other.clone(),
        ],
    });
    assert_eq!(kept(), expected);

    // A tab a person closed goes at the next call.
    browser.close_tab("t1");
    driver.tabs(&*computer, None, &mut |_| ()).await.unwrap();
    assert_eq!(kept()["tabs"], json!([other]));

    // An address too long to keep is left out.
    let long = format!("https://example.org/?{}", "a".repeat(Kept::MAX_URL));
    serve(&browser, &long, "Long");
    open_in(&driver, &*computer, None, &long).await.unwrap();
    assert_eq!(kept()["tabs"][0]["url"], "");

    // A tab a call closed goes too.
    driver
        .close(&*computer, None, 2, &mut |_| ())
        .await
        .unwrap();
    assert_eq!(kept()["tabs"], json!([]));
}

#[tokio::test]
async fn a_kept_file_not_as_written_is_none() {
    const URL: &str = "https://example.com/";
    let other = "https://example.net/";
    // Session 0 is `None`.
    let tab = |session: u8, number: u32, url: &str| {
        let id = (session > 0).then(|| format!("{session:02x}").repeat(16));
        let target = format!("t{session}-{number}");
        json!({ "chat": id, "target": target, "number": number, "url": url })
    };
    let kept = |last: u32, tabs: Vec<Value>| {
        json!({ "last": last, "tabs": tabs }).to_string()
    };

    // As written, with fields it doesn't know.
    let known = json!({
        "last": 1,
        "tabs": [{
            "chat": null, "target": "t1", "number": 1, "url": URL,
            "title": "Example",
        }],
        "more": true,
    });
    let read_known = read_kept(URL, &known.to_string()).await;
    assert_eq!(read_known.unwrap().title, "Example");

    // Each would give session `None` its tab, if it were read.
    let seven = (0..7).map(|session| {
        let url = if session == 0 { URL } else { other };
        tab(session, u32::from(session) + 1, url)
    });
    let padded = kept(1, vec![tab(0, 1, URL)]) + &" ".repeat(64 << 10);
    let long = format!("{URL}?{}", "a".repeat(Kept::MAX_URL));
    let bad = [
        (URL, "{".to_owned()),
        (URL, padded),
        // More tabs than the browser keeps.
        (URL, kept(7, seven.collect())),
        // A session, or a number, twice.
        (URL, kept(2, vec![tab(0, 1, other), tab(0, 2, URL)])),
        (URL, kept(1, vec![tab(1, 1, other), tab(0, 1, URL)])),
        // A number not given, or no room for more.
        (URL, kept(1, vec![tab(0, 0, URL)])),
        (URL, kept(1, vec![tab(0, 2, URL)])),
        (URL, kept(u32::MAX, vec![tab(0, 1, URL)])),
        // An address too long to keep.
        (long.as_str(), kept(1, vec![tab(0, 1, &long)])),
    ];
    for (url, file) in bad {
        let why = read_kept(url, &file).await.err().unwrap().to_string();
        let file = &file[..file.len().min(200)];
        assert!(why.contains(Driver::NO_TAB), "{file}: {why}");
    }

    // An address `browser_open` wouldn't open matches no tab, though a new
    // tab shows it.
    let (_browser, computer) = FakeBrowser::on_machine();
    let newtab = kept(1, vec![tab(0, 1, "chrome://newtab/")]);
    write(&*computer, &config().tabs_file, &newtab).await;
    let answer = read(&test_driver(), &*computer, None).await;
    let why = answer.err().unwrap().to_string();
    assert!(why.contains(Driver::NO_TAB), "{why}");
}

/// A session of any length to 64 bytes comes back from the file of tabs,
/// as written; a longer one is refused.
#[tokio::test]
async fn a_session_of_any_length_to_64_bytes_comes_back() {
    let too_long = Session::new(&[1; 65]).err().unwrap().to_string();
    assert_eq!(too_long, "A session is at most 64 bytes, not 65");

    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    let short = Some(Session::new(b"k").unwrap());
    let long = Some(Session::new(&[2; 64]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, short, "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, long, "https://example.org/")
        .await
        .unwrap();
    let file = computer.file(&config().tabs_file).unwrap();
    let file = serde_json::from_slice::<Value>(&file).unwrap();
    let tabs = file["tabs"].as_array().unwrap().iter();
    let kept = tabs.map(|tab| tab["chat"].clone()).collect::<Vec<_>>();
    assert_eq!(kept, [json!("6b"), json!("02".repeat(64))]);

    // The computer slept, which killed the browser.
    drop(driver);
    browser.die();
    let driver = test_driver();
    let example = read(&driver, &*computer, short).await.unwrap();
    assert_eq!(example.title, "Example");
    let other = read(&driver, &*computer, long).await.unwrap();
    assert_eq!(other.title, "Other");
}

#[tokio::test]
async fn a_kept_tab_not_at_a_web_address_isnt_given_back() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "chrome://settings/", "Settings");
    let session = |n: u8| Some(Session::new(&[n; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, session(1), "https://example.com/")
        .await
        .unwrap();
    // A page `browser_open` wouldn't open, in tab `t2`.
    open(&driver, &*computer, "chrome://settings/")
        .await
        .unwrap();

    // `lexebot` restarted, and attaches to the browser that ran on, whose
    // kept file the agent's shell wrote: session 1's tab is the settings page,
    // session 2's a tab the browser lacks, and session 3's session 1's.
    drop(driver);
    let port = browser.port().unwrap();
    let port_file = FakeBrowser::port_file(port);
    write(&*computer, &config().port_file(), &port_file).await;
    let tab = |n: u8, target: &str| {
        let session = format!("{n:02x}").repeat(16);
        json!({ "chat": session, "target": target, "number": n, "url": "" })
    };
    let tabs = [tab(1, "t2"), tab(2, "t9"), tab(3, "t1")];
    let kept = json!({ "last": 3, "tabs": tabs });
    write(&*computer, &config().tabs_file, &kept.to_string()).await;
    let driver = test_driver();
    for n in [1, 2] {
        let why = read(&driver, &*computer, session(n)).await.err().unwrap();
        let why = why.to_string();
        assert!(why.contains(Driver::NO_TAB), "{n}: {why}");
    }
    let example = read(&driver, &*computer, session(3)).await.unwrap();
    assert_eq!(example.title, "Example");
}

/// A refusal's `Debug`, as a log would print it, leaves out the page's words.
#[test]
fn a_refusals_debug_leaves_out_the_pages_words() {
    let words = "Card 4242 4242 4242 4242".to_owned();
    let refusal = helpers::refusal("It is read-only.", Named::Thing, words);
    let debug = format!("{refusal:?}");
    let want = r#"Refused { why: "It is read-only.", named: Thing, .. }"#;
    assert_eq!(debug, want);
}

fn test_driver() -> Driver {
    Driver::new(config())
}

/// The config of the tests' driver: lexe.bot's, but for its browser.
pub(super) fn config() -> Config {
    Config {
        command: "test-browser".to_owned(),
        display: ":7".to_owned(),
        dir: DIR.to_owned(),
        tabs_file: format!("{DIR}/tabs.json"),
        max_tabs: 6,
        idle: Duration::from_secs(10 * 60),
        max_read: 64 << 20,
        waiting: "Waiting for you to give back the browser".to_owned(),
    }
}

fn serve(browser: &FakeBrowser, url: &str, title: &str) {
    let root = json!({
        "nodeId": "1", "ignored": false, "role": { "value": "RootWebArea" },
        "name": { "value": title }, "childIds": [], "backendDOMNodeId": 1,
    });
    let site = Site {
        title: title.to_owned(),
        nodes: json!([root]),
    };
    browser.serve(url, site);
}

async fn open(
    driver: &Driver,
    computer: &dyn Machine,
    url: &str,
) -> Result<Loaded, DriverError> {
    open_in(driver, computer, None, url).await
}

async fn open_in(
    driver: &Driver,
    computer: &dyn Machine,
    session: Option<Session>,
    url: &str,
) -> Result<Loaded, DriverError> {
    let url = Url::parse(url).unwrap();
    let outcome = driver.open(computer, session, &url, &mut |_| ()).await?;
    match outcome.shown {
        Shown::Page { loaded, .. } => Ok(loaded),
        _ => panic!("No page"),
    }
}

async fn read(
    driver: &Driver,
    computer: &dyn Machine,
    session: Option<Session>,
) -> Result<Loaded, DriverError> {
    let (loaded, _) = driver.read(computer, session, &mut |_| ()).await?;
    Ok(loaded)
}

/// The tabs' numbers, and which are in use, as `session` sees them.
async fn listed(
    driver: &Driver,
    computer: &dyn Machine,
    session: Option<Session>,
) -> Vec<(u32, Option<InUse>)> {
    let listed = driver.tabs(computer, session, &mut |_| ()).await.unwrap();
    let listed = listed.into_iter().map(|tab| (tab.number, tab.in_use));
    listed.collect()
}

/// What a new driver's read of session `None` answers with `kept` as the file
/// of [`Kept`], once a driver opened `url` in the session's tab and the browser
/// was killed.
async fn read_kept(url: &str, kept: &str) -> Result<Loaded, DriverError> {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, url, "Example");
    open(&test_driver(), &*computer, url).await.unwrap();
    browser.die();
    write(&*computer, &config().tabs_file, kept).await;
    read(&test_driver(), &*computer, None).await
}

async fn write(computer: &dyn Machine, path: &str, text: &str) {
    computer
        .write(Path::new(path), text.as_bytes())
        .await
        .unwrap();
}
