use std::{
    fs::{self, Permissions},
    io,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process, thread,
    time::Duration,
};

use serde_json::json;
use tokio::time;
use tracing::Level;
use tracing_subscriber::fmt::format::FmtSpan;

use super::*;
use crate::{
    driver::{
        act::{Admit, Guarded, Key, Typed},
        live::{
            FrameOutcome, Input, KeyAct, PointerAct, PointerButton, ViewerId,
        },
    },
    fake::{FakeBrowser, MemoryMachine, Reaction, Site, node},
    machine::Connection,
    page::View,
};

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

/// A browser that lists the tabs it restored only a while after it answers,
/// as Brave started in a computer just woken does, gives each session its tab
/// back under its number, and opens none: whether the idle closer closed it,
/// or it died as the computer slept, and a new driver reads the kept file.
/// The lists meanwhile number no more tabs than one would: the next new tab's
/// number is 5, after the two restored ones' first numbers.
#[tokio::test(start_paused = true)]
async fn a_browser_that_lists_its_restored_tabs_late_gives_them_back() {
    #[derive(Debug)]
    enum Away {
        Idle,
        Slept,
    }

    let one = Some(Session::new(&[1; 16]).unwrap());
    for away in [Away::Idle, Away::Slept] {
        let (browser, computer) = FakeBrowser::on_machine();
        serve(&browser, "https://example.com/", "Example");
        serve(&browser, "https://example.org/", "Other");
        serve(&browser, "https://example.net/", "Third");
        let mut driver = test_driver();
        open_in(&driver, &*computer, one, "https://example.com/")
            .await
            .unwrap();
        open_in(&driver, &*computer, None, "https://example.org/")
            .await
            .unwrap();
        let numbers = [(1, Some(InUse::Here)), (2, Some(InUse::Elsewhere))];
        assert_eq!(listed(&driver, &*computer, one).await, numbers);
        match away {
            Away::Idle => {
                time::sleep(config().idle + Duration::from_secs(1)).await;
                assert_eq!(browser.closes(), 1, "{away:?}");
            }
            Away::Slept => {
                browser.die();
                driver = test_driver();
            }
        }
        let created = browser.sent("Target.createTarget").len();

        browser.list_restored_after(Duration::from_millis(700));
        let example = read(&driver, &*computer, one).await.unwrap();
        assert_eq!(example.title, "Example", "{away:?}");
        let tabs = listed(&driver, &*computer, one).await;
        assert_eq!(tabs, numbers, "{away:?}");
        let now_created = browser.sent("Target.createTarget").len();
        assert_eq!(now_created, created, "{away:?}");
        assert_eq!(browser.starts(), 2, "{away:?}");

        let net = Url::parse("https://example.net/").unwrap();
        let opened = driver
            .open_tab(&*computer, one, Some(&net), &mut |_| ())
            .await
            .unwrap();
        let Shown::Page { new_tab, .. } = opened.shown else {
            panic!("No page");
        };
        assert_eq!(new_tab, Some(5), "{away:?}");
    }
}

/// A tab the browser restored behind another, and hasn't loaded, answers its
/// attach as one that crashed until it has been in front a while: a
/// session's first step brings it to the front before it attaches, and tries
/// the attach again until the tab has its page, detaching each that failed.
#[tokio::test(start_paused = true)]
async fn a_restored_tab_not_yet_loaded_is_waited_for() {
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

    // The computer slept, which killed both. Session one's tab, t1, comes
    // back behind the other's.
    drop(driver);
    browser.die();
    let loading = Duration::from_millis(1_500);
    browser.load_restored_after(loading);
    let sent = |method: &str| browser.sent(method).len();
    let (activated, attached, detached) = (
        sent("Target.activateTarget"),
        sent("Target.attachToTarget"),
        sent("Target.detachFromTarget"),
    );
    let driver = test_driver();
    let began = Instant::now();
    let example = read(&driver, &*computer, one).await.unwrap();
    let took = began.elapsed();
    assert_eq!(example.title, "Example");
    assert!(took <= loading + Open::RELOAD_POLL, "{took:?}");

    // The new driver's commands for t1, whose ids follow their order.
    let of_t1 = |command: &&Value| command["params"]["targetId"] == "t1";
    let activates = &browser.sent("Target.activateTarget")[activated..];
    let activate = activates.iter().find(of_t1).unwrap();
    let attaches = &browser.sent("Target.attachToTarget")[attached..];
    let attaches = attaches.iter().filter(of_t1).collect::<Vec<_>>();
    assert!(activate["id"].as_u64() < attaches[0]["id"].as_u64());
    // Each attach but the last failed, and its session was detached.
    let failed = (1..attaches.len()).map(|n| match n {
        1 => json!("s-t1"),
        n => json!(format!("s-t1~{n}")),
    });
    let failed = failed.collect::<Vec<_>>();
    let detaches = &browser.sent("Target.detachFromTarget")[detached..];
    let detaches = detaches.iter().map(|detach| &detach["params"]["sessionId"]);
    assert!(failed.len() > 1);
    assert_eq!(detaches.cloned().collect::<Vec<_>>(), failed);
}

/// After a start, when no tab has been used since, the first tab past
/// `Config::max_tabs` closes the lowest-numbered tab no session uses before
/// any session's. With every tab a session's, the lowest-numbered goes.
#[tokio::test(start_paused = true)]
async fn a_start_closes_no_sessions_tabs_before_a_sessions() {
    let session = |n: u8| Some(Session::new(&[n; 16]).unwrap());
    let url = |n: u8| format!("https://example.com/{n}");

    // Session 1's tab is 1, session 2's is 6, and 2-5 are no session's.
    let (browser, computer) = FakeBrowser::on_machine();
    let on = &*computer;
    for n in 1..=7 {
        serve(&browser, &url(n), "Example");
    }
    let driver = test_driver();
    open_in(&driver, on, session(1), &url(1)).await.unwrap();
    open_in(&driver, on, session(2), &url(2)).await.unwrap();
    for n in 3..=6 {
        let url = Url::parse(&url(n)).unwrap();
        driver
            .open_tab(on, session(2), Some(&url), &mut |_| ())
            .await
            .unwrap();
    }
    drop(driver);
    browser.die();
    let driver = test_driver();
    // The start numbers the tabs of no session anew, above the sessions'.
    let numbers = |tabs: &[(u32, Option<InUse>)]| {
        tabs.iter().map(|(number, _)| *number).collect::<Vec<_>>()
    };
    let before = listed(&driver, on, None).await;
    let no_sessions = before.iter().filter(|(_, in_use)| in_use.is_none());
    let lowest = no_sessions.map(|(number, _)| *number).min().unwrap();
    // A third session, so that no session lets go of a tab.
    let seventh = Url::parse(&url(7)).unwrap();
    driver
        .open_tab(on, session(3), Some(&seventh), &mut |_| ())
        .await
        .unwrap();
    let after = numbers(&listed(&driver, on, None).await);
    let gone = numbers(&before).into_iter().filter(|n| !after.contains(n));
    assert_eq!(gone.collect::<Vec<_>>(), [lowest], "{before:?} {after:?}");
    let loaded = read(&driver, on, session(1)).await.unwrap();
    assert_eq!(loaded.url, url(1));

    // Six sessions, a tab each, and a seventh session's first open.
    let (browser, computer) = FakeBrowser::on_machine();
    let on = &*computer;
    for n in 1..=7 {
        serve(&browser, &url(n), "Example");
    }
    let driver = test_driver();
    for n in 1..=6 {
        open_in(&driver, on, session(n), &url(n)).await.unwrap();
    }
    drop(driver);
    browser.die();
    let driver = test_driver();
    open_in(&driver, on, session(7), &url(7)).await.unwrap();
    let why = read(&driver, on, session(1)).await.err().unwrap();
    assert!(why.to_string().contains(Driver::NO_TAB), "{why}");
    for n in 2..=7 {
        let loaded = read(&driver, on, session(n)).await.unwrap();
        assert_eq!(loaded.url, url(n));
    }
}

/// A kept address that no tab the browser restored is at, as a tab's that a
/// person closed after the last call, holds up the start that looks for it
/// for `Driver::RESTORING`: its session then has no tab, the kept file names
/// it no more, and the next start doesn't wait.
#[tokio::test(start_paused = true)]
async fn a_kept_address_that_never_comes_back_holds_one_start() {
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

    // The computer slept, which killed both, and the browser restores no
    // tab at session one's address.
    drop(driver);
    browser.die();
    browser.close_tab("t1");
    let driver = test_driver();
    let began = Instant::now();
    let other = read(&driver, &*computer, None).await.unwrap();
    let took = began.elapsed();
    assert_eq!(other.title, "Other");
    let bound = Driver::RESTORING..Driver::RESTORING + Duration::from_secs(1);
    assert!(bound.contains(&took), "{took:?}");
    let why = read(&driver, &*computer, one).await.err().unwrap();
    assert!(why.to_string().contains(Driver::NO_TAB), "{why}");
    let file = computer.file(&config().tabs_file).unwrap();
    let file = serde_json::from_slice::<Value>(&file).unwrap();
    let tab = json!({
        "chat": null, "target": "t2", "number": 2,
        "url": "https://example.org/",
    });
    assert_eq!(file["tabs"], json!([tab]));

    // It slept again.
    drop(driver);
    browser.die();
    let driver = test_driver();
    let began = Instant::now();
    let other = read(&driver, &*computer, None).await.unwrap();
    let took = began.elapsed();
    assert_eq!(other.title, "Other");
    assert!(took < Open::RESTORE_POLL, "{took:?}");
}

/// A start of the browser by the live view alone, which keeps nothing itself,
/// leaves the kept file without an address no restored tab is at as it ends,
/// so the next start doesn't wait for it.
#[tokio::test(start_paused = true)]
async fn the_live_views_start_drops_a_lost_tab_from_the_file() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    let one = Session::new(&[1; 16]).unwrap();
    let viewed = Session::new(&[2; 16]).unwrap();
    let driver = test_driver();
    open_in(&driver, &*computer, Some(one), "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, Some(viewed), "https://example.org/")
        .await
        .unwrap();

    // The computer slept, which killed both, and the browser restores no
    // tab at session one's address.
    drop(driver);
    browser.die();
    browser.close_tab("t1");
    let driver = Arc::new(test_driver());
    let machine = computer.clone() as Arc<dyn Machine>;
    let framed = driver.frame(machine, ViewerId(1), viewed, None, 640).await;
    assert!(matches!(framed, FrameOutcome::Frame { .. }), "{framed:?}");
    let file = computer.file(&config().tabs_file).unwrap();
    let file = serde_json::from_slice::<Value>(&file).unwrap();
    let targets = file["tabs"].as_array().unwrap().iter();
    let targets = targets.map(|tab| &tab["target"]).collect::<Vec<_>>();
    assert_eq!(targets, [&json!("t2")]);

    // It slept again.
    drop(driver);
    browser.die();
    let driver = test_driver();
    let began = Instant::now();
    let other = read(&driver, &*computer, Some(viewed)).await.unwrap();
    let took = began.elapsed();
    assert_eq!(other.title, "Other");
    assert!(took < Open::RESTORE_POLL, "{took:?}");
}

/// A start with no kept address to find, as of a session whose tab showed
/// the new tab's page, lists the browser's tabs once, as it did before it
/// waited for the tabs a browser restores, and doesn't wait.
#[tokio::test(start_paused = true)]
async fn a_start_with_no_address_to_find_lists_once() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "chrome://newtab/", "New Tab");
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    driver
        .open_tab(&*computer, one, None, &mut |_| ())
        .await
        .unwrap();
    let file = computer.file(&config().tabs_file).unwrap();
    let file = serde_json::from_slice::<Value>(&file).unwrap();
    assert_eq!(file["tabs"][0]["url"], "");

    // The computer slept, which killed both.
    drop(driver);
    browser.die();
    browser.list_restored_after(Duration::from_millis(700));
    let driver = test_driver();
    let lists = browser.sent("Target.getTargets").len();
    let began = Instant::now();
    driver.tabs(&*computer, one, &mut |_| ()).await.unwrap();
    let took = began.elapsed();
    assert!(took < Open::RESTORE_POLL, "{took:?}");
    let lists = browser.sent("Target.getTargets").len() - lists;
    assert_eq!(lists, 5);
}

/// A tab is given to one kept address: an address looked for twice needs
/// two tabs at it.
#[test]
fn an_address_looked_for_twice_needs_two_tabs() {
    let (com, org) = ("https://example.com/", "https://example.org/");
    let all_listed = |urls: &[&str], listed: &[&str]| {
        helpers::all_listed(urls, listed.iter().copied())
    };
    assert!(all_listed(&[com, org], &[org, com]));
    assert!(!all_listed(&[com, com], &[com, org]));
    assert!(all_listed(&[com, com], &[com, org, com]));
    assert!(!all_listed(&[org], &["about:blank"]));
    // The empty address, of a page not kept, is never looked for.
    assert!(all_listed(&["", ""], &[]));
    assert!(all_listed(&[], &[com]));
}

/// A tab a call closed is listed no more, though the browser answers the
/// close before the tab is gone: not in the close's own answer, under a new
/// number.
#[tokio::test]
async fn a_closed_tab_is_listed_no_more() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    for session in [one, None] {
        open_in(&driver, &*computer, session, "https://example.com/")
            .await
            .unwrap();
    }
    let left = driver.close(&*computer, None, 2, &mut |_| ()).await;
    let left = left
        .unwrap()
        .into_iter()
        .map(|tab| (tab.number, tab.in_use));
    assert_eq!(left.collect::<Vec<_>>(), [(1, Some(InUse::Elsewhere))]);
    assert_eq!(browser.tab_count(), 1);
}

/// Closing the browser's last tab answers that the browser closed with it,
/// as a real browser exits with its last tab, and the next open starts it
/// again.
#[tokio::test]
async fn closing_the_last_tab_says_the_browser_closed_with_it() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    browser.exit_with_last_tab();
    let driver = test_driver();
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();

    let closed = driver.close(&*computer, None, 1, &mut |_| ()).await;
    let Err(DriverError::Failed(why)) = closed else {
        panic!("Not the last tab's answer");
    };
    assert_eq!(why, Driver::LAST_TAB);
    assert_eq!(browser.port(), None);

    let loaded = open(&driver, &*computer, "https://example.com/").await;
    assert_eq!(loaded.unwrap().url, "https://example.com/");
    assert_eq!(browser.starts(), 2);
}

/// A call the browser didn't answer in time says how to get past a page that
/// hangs, in the caller's words, and nothing of the page; and another
/// session can then close the tab, and open the page again.
#[tokio::test(start_paused = true)]
async fn a_call_the_browser_didnt_answer_says_how_to_get_past_it() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/hangs";
    let nodes = vec![
        node(1, "RootWebArea", "Hangs", &[2]),
        node(2, "button", "Spin", &[]),
    ];
    let site = Site {
        title: "Hangs".to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(url, site);
    let words = Words {
        hung: "Close its tab from elsewhere.",
        ..Words::LEXEBOT
    };
    let driver = Driver::with_words(config(), words);
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);

    browser.hold_presses();
    let spin = Act::Click {
        reference: reference(&lines, "Spin"),
    };
    let spun = driver.act(on, None, spin, &mut |_| ()).await;
    let Err(DriverError::Failed(why)) = spun else {
        panic!("Clicked");
    };
    let hung = "The browser didn't answer in time. Close its tab from \
                elsewhere.";
    assert_eq!(why, hung);
    for page in ["Hangs", "Spin", "example.com"] {
        assert!(!why.contains(page), "{why}");
    }

    let other = Some(Session::new(&[1; 16]).unwrap());
    open_in(&driver, on, other, "https://example.com/hangs")
        .await
        .unwrap();
    let left = driver.close(on, other, 1, &mut |_| ()).await.unwrap();
    assert!(left.iter().all(|tab| tab.number != 1));
    let loaded = open(&driver, on, url).await.unwrap();
    assert_eq!(loaded.url, url);
}

/// A session whose own tab hangs closes it by its number, and opens the page
/// again in a new tab, as [`Words::LEXEBOT`]'s `hung` says: the close asks
/// the browser, not the page. With the browser's last tab, the browser
/// exits, and the open starts it again.
#[tokio::test(start_paused = true)]
async fn a_session_closes_its_own_tab_that_hangs() {
    let own = |tabs: Vec<(u32, Option<InUse>)>| {
        let own = tabs.iter().find(|(_, in_use)| *in_use == Some(InUse::Here));
        own.map(|(number, _)| *number)
    };
    for last in [false, true] {
        let (browser, computer) = FakeBrowser::on_machine();
        let (url, elsewhere) = ("https://example.com/", "https://other.com/");
        serve(&browser, url, "Example");
        serve(&browser, elsewhere, "Other");
        let (driver, on) = (test_driver(), &*computer);
        match last {
            true => browser.exit_with_last_tab(),
            false => {
                let other = Some(Session::new(&[1; 16]).unwrap());
                open_in(&driver, on, other, elsewhere).await.unwrap();
            }
        }
        open(&driver, on, url).await.unwrap();
        let hung = own(listed(&driver, on, None).await).unwrap();

        browser.hang(url);
        let Err(DriverError::Failed(why)) = read(&driver, on, None).await
        else {
            panic!("Read a page that hangs");
        };
        let hang = Words::LEXEBOT.hung;
        assert_eq!(why, format!("The browser didn't answer in time. {hang}"));

        // The close waits on no call to the page, not even until it times out.
        let began = time::Instant::now();
        let closed = driver.close(on, None, hung, &mut |_| ()).await;
        assert!(began.elapsed() < Duration::from_secs(1));
        match (last, closed) {
            (false, Ok(left)) =>
                assert!(left.iter().all(|tab| tab.number != hung)),
            (true, Err(DriverError::Failed(why))) =>
                assert_eq!(why, Driver::LAST_TAB),
            (_, closed) =>
                panic!("Closed with last {last}: {:?}", closed.err()),
        }
        let loaded = open(&driver, on, url).await.unwrap();
        assert_eq!(loaded.url, url);
        let new = own(listed(&driver, on, None).await).unwrap();
        assert_ne!(new, hung);
        assert_eq!(browser.starts(), if last { 2 } else { 1 });
    }
}

/// A page that crashes its tab as it is read, as one too large for the
/// computer's memory does, fails the read at once, in words that say so and
/// what may read it.
#[tokio::test(start_paused = true)]
async fn a_page_that_crashes_as_it_is_read_says_so() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/huge";
    serve(&browser, url, "Huge");
    let words = Words {
        read_large: "Read it elsewhere.",
        ..Words::LEXEBOT
    };
    let driver = Driver::with_words(config(), words);
    let on = &*computer;
    open(&driver, on, url).await.unwrap();

    browser.crash_as_read(url);
    let began = time::Instant::now();
    let Err(DriverError::Failed(why)) = read(&driver, on, None).await else {
        panic!("Read a page that crashed");
    };
    assert!(began.elapsed() < Duration::from_secs(1));
    let crashed = "The page crashed its tab, most likely by running out of \
                   the computer's memory, as a very large page does. \
                   Opening it again would likely crash it again. Read it \
                   elsewhere.";
    assert_eq!(why, crashed);
}

/// A tab that crashed fails a read and an act at once, sending its page
/// nothing, until it goes elsewhere: a reload, a step back, or a page
/// opened in it, each read.
#[tokio::test(start_paused = true)]
async fn a_crashed_tab_says_so_until_it_goes_elsewhere() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (url, elsewhere) = ("https://example.com/huge", "https://other.com/");
    serve(&browser, url, "Huge");
    serve(&browser, elsewhere, "Other");
    let (driver, on) = (test_driver(), &*computer);
    open(&driver, on, url).await.unwrap();
    let tab = browser.sent("Page.navigate")[0]["sessionId"].clone();
    let shown = |outcome: Outcome| match outcome.shown {
        Shown::Page { loaded, .. } => loaded.title,
        _ => panic!("No page"),
    };

    browser.crash(url);
    let sent = browser.sent_on(&tab);
    let began = time::Instant::now();
    let reading = read(&driver, on, None).await;
    let tab_key = Act::Press(Key::named("Tab").unwrap());
    let acted = driver.act(on, None, tab_key, &mut |_| ()).await;
    let read_large = Words::LEXEBOT.read_large;
    let crashed = format!("{} {read_large}", helpers::CRASHED);
    for failed in [reading.err(), acted.err()] {
        let Some(DriverError::Failed(why)) = failed else {
            panic!("Not failed");
        };
        assert_eq!(why, crashed);
    }
    assert!(began.elapsed() < Duration::from_secs(1));
    assert_eq!(browser.sent_on(&tab), sent);

    let reloaded = driver.act(on, None, Act::Reload, &mut |_| ()).await;
    assert_eq!(shown(reloaded.unwrap()), "Huge");
    let loaded = open(&driver, on, elsewhere).await.unwrap();
    assert_eq!(loaded.title, "Other");
    browser.crash(elsewhere);
    let back = driver.act(on, None, Act::Back, &mut |_| ()).await;
    assert_eq!(shown(back.unwrap()), "Huge");
    browser.crash(url);
    let loaded = open(&driver, on, elsewhere).await.unwrap();
    assert_eq!(loaded.title, "Other");
    let loaded = read(&driver, on, None).await.unwrap();
    assert_eq!(loaded.url, elsewhere);
}

/// A tab that crashed before a call attached to it, as one whose process the
/// kernel killed, is waited for as a tab not yet loaded is, and then fails
/// the call once in the words of a crash, no sooner than `Driver::RELOADING`,
/// and is closed, with no session of it left attached: its session has no
/// tab, and opens one anew at once. The other session's tab stays.
#[tokio::test(start_paused = true)]
async fn a_tab_that_crashed_before_says_so_once_and_is_closed() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (url, other) = ("https://example.com/huge", "https://example.org/");
    let elsewhere = "https://example.net/";
    serve(&browser, url, "Huge");
    serve(&browser, other, "Other");
    serve(&browser, elsewhere, "Third");
    let (one, on) = (Some(Session::new(&[1; 16]).unwrap()), &*computer);
    let driver = test_driver();
    open_in(&driver, on, one, url).await.unwrap();
    open_in(&driver, on, None, other).await.unwrap();

    // A new driver starts the browser for the other session's tab, and
    // session one's, which no call has used since, crashes.
    drop(driver);
    browser.die();
    let driver = test_driver();
    read(&driver, on, None).await.unwrap();
    browser.crash(url);
    let starts = browser.starts();
    let attached = browser.sent("Target.attachToTarget").len();
    let detached = browser.sent("Target.detachFromTarget").len();
    let began = Instant::now();
    let Err(DriverError::Failed(why)) = read(&driver, on, one).await else {
        panic!("Read a tab that crashed");
    };
    let took = began.elapsed();
    let read_large = Words::LEXEBOT.read_large;
    assert_eq!(why, format!("{} {read_large}", helpers::CRASHED));
    let bound = Driver::RELOADING..Driver::RELOADING + Open::RELOAD_POLL;
    assert!(bound.contains(&took), "{took:?}");
    let attaches = browser.sent("Target.attachToTarget").len() - attached;
    let detaches = browser.sent("Target.detachFromTarget").len() - detached;
    assert!(attaches > 1);
    assert_eq!(detaches, attaches);

    // The tab, 1, is gone, and the session has none until it opens one.
    let others = [(2, Some(InUse::Elsewhere))];
    assert_eq!(listed(&driver, on, one).await, others);
    let began = Instant::now();
    let why = read(&driver, on, one).await.err().unwrap();
    assert!(why.to_string().contains(Driver::NO_TAB), "{why}");
    let loaded = open_in(&driver, on, one, elsewhere).await.unwrap();
    assert_eq!(loaded.title, "Third");
    assert!(began.elapsed() < Duration::from_secs(1));
    // In a tab of a new number, beside the other session's.
    let tabs = listed(&driver, on, one).await;
    let [(2, Some(InUse::Elsewhere)), (new, Some(InUse::Here))] = tabs[..]
    else {
        panic!("{tabs:?}");
    };
    assert!(new > 2, "{tabs:?}");
    assert_eq!(browser.starts(), starts);
    let loaded = read(&driver, on, None).await.unwrap();
    assert_eq!(loaded.title, "Other");
}

/// A tab that crashed before, the browser's only one, is closed as any is,
/// beside a blank tab, so that the browser runs on, and the session's next
/// open has a tab.
#[tokio::test(start_paused = true)]
async fn a_crashed_only_tab_is_closed_and_the_browser_runs_on() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (url, other) = ("https://example.com/huge", "https://example.org/");
    serve(&browser, url, "Huge");
    serve(&browser, other, "Other");
    browser.exit_with_last_tab();
    let (one, on) = (Some(Session::new(&[1; 16]).unwrap()), &*computer);
    let driver = test_driver();
    open_in(&driver, on, one, url).await.unwrap();
    assert_eq!(browser.tab_count(), 1);

    // A new driver starts the browser for a session with no tab, and the
    // tab, which no call has used since, crashes.
    drop(driver);
    browser.die();
    let driver = test_driver();
    listed(&driver, on, None).await;
    browser.crash(url);
    let starts = browser.starts();
    let Err(DriverError::Failed(why)) = read(&driver, on, one).await else {
        panic!("Read a tab that crashed");
    };
    let read_large = Words::LEXEBOT.read_large;
    assert_eq!(why, format!("{} {read_large}", helpers::CRASHED));
    let loaded = open_in(&driver, on, one, other).await.unwrap();
    assert_eq!(loaded.title, "Other");
    assert_eq!(browser.starts(), starts);
}

/// A tab whose page hangs as a call attaches to it fails the call as a hang
/// does, and stays open: only a tab that answers as crashed is closed.
#[tokio::test(start_paused = true)]
async fn a_tab_that_hangs_as_it_is_attached_stays() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    serve(&browser, url, "Example");
    let (one, on) = (Some(Session::new(&[1; 16]).unwrap()), &*computer);
    let driver = test_driver();
    open_in(&driver, on, one, url).await.unwrap();

    drop(driver);
    browser.die();
    let driver = test_driver();
    listed(&driver, on, None).await;
    browser.hang(url);
    let Err(DriverError::Failed(why)) = read(&driver, on, one).await else {
        panic!("Read a page that hangs");
    };
    let hang = Words::LEXEBOT.hung;
    assert_eq!(why, format!("The browser didn't answer in time. {hang}"));
    assert_eq!(browser.sent("Target.closeTarget"), Vec::<Value>::new());
    assert_eq!(browser.tab_count(), 1);
}

/// A page that crashes its tab as it loads ends the wait for its load at
/// once, and its open fails as a read of it would.
#[tokio::test(start_paused = true)]
async fn a_page_that_crashes_as_it_loads_ends_the_wait() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (url, huge) = ("https://example.com/", "https://example.com/huge");
    serve(&browser, url, "Example");
    serve(&browser, huge, "Huge");
    let (driver, on) = (test_driver(), &*computer);
    open(&driver, on, url).await.unwrap();

    browser.crash_as_loaded(huge);
    let began = time::Instant::now();
    let Err(DriverError::Failed(why)) = open(&driver, on, huge).await else {
        panic!("Opened a page that crashed");
    };
    assert!(began.elapsed() < Duration::from_secs(1));
    let read_large = Words::LEXEBOT.read_large;
    assert_eq!(why, format!("{} {read_large}", helpers::CRASHED));
}

/// A frame of another process whose process crashes as it is read shows as
/// left unread, at once, and the page's other lines as they are. A later
/// read leaves it so without asking it.
#[tokio::test(start_paused = true)]
async fn a_frame_whose_process_crashes_is_left_unread() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (url, frame_url) = ("https://example.com/", "https://ads.example/");
    let site = |title: &str, nodes| Site {
        title: title.to_owned(),
        nodes: Value::Array(nodes),
    };
    let page = vec![
        node(1, "RootWebArea", "Framed", &[2, 5]),
        node(2, "button", "Stay", &[]),
        node(5, "Iframe", "Ad", &[]),
    ];
    browser.serve(url, site("Framed", page));
    let frame = vec![
        node(1, "RootWebArea", "Ad", &[2]),
        node(2, "button", "Buy", &[]),
    ];
    browser.serve(frame_url, site("Ad", frame));
    browser.serve_remote(url, 5, frame_url);
    let (driver, on) = (test_driver(), &*computer);
    let loaded = open(&driver, on, url).await.unwrap();
    let lines = loaded.text.view(View::Full);
    assert!(lines.iter().any(|line| line.contains("\"Buy\"")));
    let frame_reads = || {
        let reads = browser.sent("Accessibility.getFullAXTree");
        let reads = reads.iter().filter(|read| {
            read["sessionId"]
                .as_str()
                .is_some_and(|on| on.starts_with("r-"))
        });
        reads.count()
    };
    assert_eq!(frame_reads(), 1);

    browser.crash_as_read(frame_url);
    let began = time::Instant::now();
    for _ in 0..2 {
        let loaded = read(&driver, on, None).await.unwrap();
        let lines = loaded.text.view(View::Full);
        assert!(lines.iter().any(|line| line.contains("\"Stay\"")));
        let unread = "This frame could not be read.";
        assert!(lines.iter().any(|line| line.trim() == unread), "{lines:?}");
        assert!(!lines.iter().any(|line| line.contains("\"Buy\"")));
    }
    assert!(began.elapsed() < Duration::from_secs(1));
    assert_eq!(frame_reads(), 2);
}

/// A page whose renderer holds more DOM nodes than [`Open::MAX_NODES`] is
/// not asked for its tree, which the browser would build whole, and its
/// read fails as one too large to read does. One at the bound is read.
#[tokio::test]
async fn a_page_of_too_many_nodes_isnt_asked_for_its_tree() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (url, huge) = ("https://example.com/", "https://example.com/huge");
    serve(&browser, url, "Example");
    serve(&browser, huge, "Huge");
    browser.count(huge, json!(Open::MAX_NODES + 1));
    let (driver, on) = (test_driver(), &*computer);
    open(&driver, on, url).await.unwrap();
    let trees = || browser.sent("Accessibility.getFullAXTree").len();
    let before = trees();

    let Err(failed) = open(&driver, on, huge).await else {
        panic!("Read a page of too many nodes");
    };
    let too_large = Words::LEXEBOT.too_large().to_string();
    assert_eq!(failed.to_string(), too_large);
    assert_eq!(trees(), before);

    browser.count(huge, json!(Open::MAX_NODES));
    let loaded = read(&driver, on, None).await.unwrap();
    assert_eq!(loaded.title, "Huge");
    assert_eq!(trees(), before + 1);
}

/// A frame of another process whose renderer holds more DOM nodes than
/// [`Open::MAX_NODES`] isn't asked for its tree and shows as too large to
/// read, and the page's other lines as they are. A session's nodes are
/// counted once a read, not once a frame.
#[tokio::test]
async fn a_frame_of_too_many_nodes_shows_as_too_large() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (url, frame_url) = ("https://example.com/", "https://ads.example/");
    let site = |title: &str, nodes| Site {
        title: title.to_owned(),
        nodes: Value::Array(nodes),
    };
    let page = vec![
        node(1, "RootWebArea", "Framed", &[2, 3, 5]),
        node(2, "button", "Stay", &[]),
        node(3, "Iframe", "Menu", &[]),
        node(5, "Iframe", "Ad", &[]),
    ];
    browser.serve(url, site("Framed", page));
    let menu = vec![
        node(10, "RootWebArea", "Menu", &[11]),
        node(11, "link", "Home", &[]),
    ];
    browser.serve_frame(url, 3, Value::Array(menu));
    let frame = vec![
        node(1, "RootWebArea", "Ad", &[2]),
        node(2, "button", "Buy", &[]),
    ];
    browser.serve(frame_url, site("Ad", frame));
    browser.serve_remote(url, 5, frame_url);
    browser.count(frame_url, json!(Open::MAX_NODES + 1));
    let (driver, on) = (test_driver(), &*computer);

    let loaded = open(&driver, on, url).await.unwrap();
    let lines = loaded.text.view(View::Full);
    for shown in ["\"Stay\"", "\"Home\""] {
        assert!(lines.iter().any(|line| line.contains(shown)), "{lines:?}");
    }
    let large = "This frame is too large to read.";
    assert!(lines.iter().any(|line| line.trim() == large), "{lines:?}");
    assert!(!lines.iter().any(|line| line.contains("\"Buy\"")));
    let trees = browser.sent("Accessibility.getFullAXTree");
    let on_frame = trees.iter().filter(|tree| {
        tree["sessionId"]
            .as_str()
            .is_some_and(|on| on.starts_with("r-"))
    });
    assert_eq!(on_frame.count(), 0);
    assert_eq!(browser.sent("Memory.getDOMCounters").len(), 2);
}

/// A browser that refuses to count a renderer's DOM nodes, or whose count
/// is unreadable, has its pages read as before.
#[tokio::test]
async fn a_browser_that_wont_count_is_read_as_before() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (url, odd) = ("https://example.com/", "https://odd.example/");
    serve(&browser, url, "Example");
    serve(&browser, odd, "Odd");
    browser.count(odd, json!("many"));
    let (driver, on) = (test_driver(), &*computer);
    let loaded = open(&driver, on, odd).await.unwrap();
    assert_eq!(loaded.title, "Odd");

    browser.refuse_counts();
    let loaded = open(&driver, on, url).await.unwrap();
    assert_eq!(loaded.title, "Example");
    assert_eq!(browser.sent("Memory.getDOMCounters").len(), 2);
}

/// A closed tab the browser still lists past [`Driver::CLOSING`], as a page
/// might keep it, is open again: listed, under a new number, and counted
/// against the bound, which closes it first, as no call has used it.
#[tokio::test(start_paused = true)]
async fn a_closed_tab_that_stays_is_listed_again() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let session = |n: u8| Some(Session::new(&[n; 16]).unwrap());
    let driver = test_driver();
    for n in 1..=6 {
        open_in(&driver, &*computer, session(n), "https://example.com/")
            .await
            .unwrap();
    }
    browser.keep_closed_tabs();
    let left = driver.close(&*computer, session(1), 6, &mut |_| ()).await;
    assert_eq!(left.unwrap().len(), 5);

    time::advance(Driver::CLOSING).await;
    let tabs = listed(&driver, &*computer, session(1)).await;
    assert_eq!((tabs.len(), tabs[5]), (6, (7, None)));

    // A seventh tab is one past the bound.
    open_in(&driver, &*computer, session(7), "https://example.com/")
        .await
        .unwrap();
    let closes = browser.sent("Target.closeTarget");
    let closed = closes.iter().map(|close| &close["params"]["targetId"]);
    assert_eq!(closed.collect::<Vec<_>>(), [&json!("t6"), &json!("t6")]);
}

/// A tab whose close the browser refused, with `success: false`, isn't left
/// out: the close's answer lists it, under a new number.
#[tokio::test]
async fn a_tab_whose_close_was_refused_is_listed() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    for session in [one, None] {
        open_in(&driver, &*computer, session, "https://example.com/")
            .await
            .unwrap();
    }
    browser.refuse_closes();
    let left = driver.close(&*computer, None, 2, &mut |_| ()).await;
    let left = left
        .unwrap()
        .into_iter()
        .map(|tab| (tab.number, tab.in_use));
    let expected = [(1, Some(InUse::Elsewhere)), (3, None)];
    assert_eq!(left.collect::<Vec<_>>(), expected);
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

    // A tab a call closed goes too, though it was the browser's last.
    let closed = driver.close(&*computer, None, 2, &mut |_| ()).await;
    let Err(DriverError::Failed(why)) = closed else {
        panic!("Not the last tab's answer");
    };
    assert_eq!(why, Driver::LAST_TAB);
    assert_eq!(kept()["tabs"], json!([]));
}

#[tokio::test(start_paused = true)]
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
    // Session `None`'s tab, and the tabs forgotten.
    let forgotten = |targets: &[&str]| {
        let forgotten =
            targets.iter().map(|t| json!({ "target": t, "url": other }));
        let forgotten = forgotten.collect::<Vec<_>>();
        let tabs = [tab(0, 1, URL)];
        let kept = json!({ "last": 1, "tabs": tabs, "forgotten": forgotten });
        kept.to_string()
    };

    // As written, with fields it doesn't know.
    let known = json!({
        "last": 1,
        "tabs": [{
            "chat": null, "target": "t1", "number": 1, "url": URL,
            "title": "Example",
        }],
        "forgotten": [{ "target": "t2", "url": other }],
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
        // More tabs forgotten than the browser keeps, a target forgotten
        // twice, and one that is a tab's.
        (URL, forgotten(&["f1", "f2", "f3", "f4", "f5", "f6", "f7"])),
        (URL, forgotten(&["f1", "f1"])),
        (URL, forgotten(&["f1", "t0-1"])),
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

/// Forgetting a session's tab closes it, and leaves another session's tab
/// and its number as they were; the kept file then names neither the session
/// nor its tab's address. The next tab opened takes the next number.
#[tokio::test(start_paused = true)]
async fn forgetting_closes_the_sessions_tab_and_keeps_the_others() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    let session = |n: u8| Some(Session::new(&[n; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, session(1), "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, session(2), "https://example.org/")
        .await
        .unwrap();

    let forgotten = driver.forget(&*computer, session(1)).await.unwrap();
    assert_eq!(forgotten, Forgotten::Closed);
    let file = computer.file(&config().tabs_file).unwrap();
    let file = String::from_utf8(file).unwrap();
    assert!(!file.contains(&"01".repeat(16)), "{file}");
    assert!(!file.contains("example.com"), "{file}");
    assert_eq!(browser.tab_count(), 1);
    let other = read(&driver, &*computer, session(2)).await.unwrap();
    assert_eq!(other.title, "Other");
    let numbers = [(2, Some(InUse::Here))];
    assert_eq!(listed(&driver, &*computer, session(2)).await, numbers);

    open_in(&driver, &*computer, session(3), "https://example.com/")
        .await
        .unwrap();
    let numbers = [(2, Some(InUse::Elsewhere)), (3, Some(InUse::Here))];
    assert_eq!(listed(&driver, &*computer, session(3)).await, numbers);
}

/// Forgetting never starts the browser: with it dead, closed by the idle
/// closer, or not run since a new driver came, the session's tab is to be
/// closed at its next start, and the kept file says so, without the session.
#[tokio::test(start_paused = true)]
async fn forgetting_never_starts_the_browser() {
    #[derive(Debug)]
    enum Away {
        Dead,
        Idle,
        NewDriver,
    }

    let url = "https://example.com/";
    let one = Some(Session::new(&[1; 16]).unwrap());
    for away in [Away::Dead, Away::Idle, Away::NewDriver] {
        let (browser, computer) = FakeBrowser::on_machine();
        serve(&browser, url, "Example");
        let mut driver = test_driver();
        open_in(&driver, &*computer, one, url).await.unwrap();
        match away {
            Away::Dead => browser.die(),
            Away::Idle => {
                time::sleep(config().idle + Duration::from_secs(1)).await;
                assert_eq!(browser.closes(), 1);
            }
            // The computer slept, which killed both.
            Away::NewDriver => {
                browser.die();
                driver = test_driver();
            }
        }

        let forgotten = driver.forget(&*computer, one).await.unwrap();
        assert_eq!(forgotten, Forgotten::ClosesAtStart, "{away:?}");
        assert_eq!(browser.starts(), 1, "{away:?}");
        let file = computer.file(&config().tabs_file).unwrap();
        let file = serde_json::from_slice::<Value>(&file).unwrap();
        assert_eq!(file["tabs"], json!([]), "{away:?}");
        let pair = json!([{ "target": "t1", "url": url }]);
        assert_eq!(file["forgotten"], pair, "{away:?}");
    }
}

/// A tab forgotten while the browser was away is closed as the next call, of
/// another session, starts the browser, which restored it, before the call
/// answers; the kept file then lists no tab forgotten.
#[tokio::test(start_paused = true)]
async fn a_forgotten_tab_is_closed_as_the_browser_starts_again() {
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
    browser.die();
    let forgotten = driver.forget(&*computer, one).await.unwrap();
    assert_eq!(forgotten, Forgotten::ClosesAtStart);

    let other = read(&driver, &*computer, None).await.unwrap();
    assert_eq!(other.title, "Other");
    assert_eq!(browser.starts(), 2);
    assert_eq!(browser.tab_count(), 1);
    let closes = browser.sent("Target.closeTarget");
    let closed = closes.iter().map(|close| &close["params"]["targetId"]);
    assert_eq!(closed.collect::<Vec<_>>(), [&json!("t1")]);
    let numbers = [(2, Some(InUse::Here))];
    assert_eq!(listed(&driver, &*computer, None).await, numbers);
    let file = computer.file(&config().tabs_file).unwrap();
    let file = serde_json::from_slice::<Value>(&file).unwrap();
    assert_eq!(file.get("forgotten"), None);
}

/// A tab forgotten while the browser was away is closed as a new driver
/// attaches to the browser that ran on, by its target: not another tab at
/// its address.
#[tokio::test(start_paused = true)]
async fn a_forgotten_tab_is_closed_as_a_new_driver_attaches() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    // Session `None`'s tab is t1, and session one's t2, at the same address.
    for session in [None, one] {
        open_in(&driver, &*computer, session, "https://example.com/")
            .await
            .unwrap();
    }

    // `lexebot` restarted, and found no browser, as no port file says where
    // the one that ran on is.
    drop(driver);
    let forgotten = test_driver().forget(&*computer, one).await.unwrap();
    assert_eq!(forgotten, Forgotten::ClosesAtStart);

    // It restarted again, and attaches to the browser.
    let port_file = FakeBrowser::port_file(browser.port().unwrap());
    write(&*computer, &config().port_file(), &port_file).await;
    let driver = test_driver();
    let numbers = [(1, Some(InUse::Here))];
    assert_eq!(listed(&driver, &*computer, None).await, numbers);
    assert_eq!(browser.starts(), 1);
    let closes = browser.sent("Target.closeTarget");
    let closed = closes.iter().map(|close| &close["params"]["targetId"]);
    assert_eq!(closed.collect::<Vec<_>>(), [&json!("t2")]);
    let file = computer.file(&config().tabs_file).unwrap();
    let file = serde_json::from_slice::<Value>(&file).unwrap();
    assert_eq!(file.get("forgotten"), None);
}

/// Forgetting the browser's last tab leaves a blank tab in its place, so the
/// browser, which exits with its last tab, runs on; so does forgetting a tab
/// while the browser is away that is its only tab as it starts again.
#[tokio::test(start_paused = true)]
async fn forgetting_the_browsers_last_tab_leaves_it_running() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    browser.exit_with_last_tab();
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    let urls = async || {
        let tabs = driver.tabs(&*computer, None, &mut |_| ()).await.unwrap();
        tabs.into_iter().map(|tab| tab.url).collect::<Vec<_>>()
    };

    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    let forgotten = driver.forget(&*computer, one).await.unwrap();
    assert_eq!(forgotten, Forgotten::Closed);
    assert!(browser.is_running());
    assert_eq!(urls().await, ["about:blank"]);
    assert_eq!(browser.starts(), 1);

    // The session's tab is the blank one, then the browser's only tab.
    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    browser.die();
    let forgotten = driver.forget(&*computer, one).await.unwrap();
    assert_eq!(forgotten, Forgotten::ClosesAtStart);
    assert_eq!(urls().await, ["about:blank"]);
    assert!(browser.is_running());
    assert_eq!(browser.starts(), 2);
}

/// Forgetting doesn't wait for a person who holds the session's tab, whose
/// hold ends as the tab closes, well before the answer, nor for one who holds
/// the screen.
#[tokio::test(start_paused = true)]
async fn forgetting_doesnt_wait_for_a_person() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let session = |n: u8| Session::new(&[n; 16]).unwrap();
    let driver = test_driver();
    for n in [1, 2] {
        let url = "https://example.com/";
        open_in(&driver, &*computer, Some(session(n)), url)
            .await
            .unwrap();
    }
    let forget = async |n: u8| {
        let forget = driver.forget(&*computer, Some(session(n)));
        let bound = Driver::CLOSING + Driver::SAVING;
        time::timeout(bound, forget).await.unwrap()
    };

    // A hand on session 1's tab.
    let hold = driver.hold(session(1), ViewerId(1)).unwrap();
    time::sleep(Duration::from_secs(1)).await;
    assert!(!hold.is_ended());
    let start = Instant::now();
    let ended = async {
        while !hold.is_ended() {
            time::sleep(Duration::from_millis(10)).await;
        }
        start.elapsed()
    };
    let (forgotten, ended) = tokio::join!(forget(1), ended);
    assert_eq!(forgotten.unwrap(), Forgotten::Closed);
    assert!(ended < Duration::from_secs(1), "{ended:?}");
    assert!(start.elapsed() >= Driver::SAVING);

    // The screen in hand for an hour.
    driver.hold_screen(Some(Instant::now() + Duration::from_secs(3600)));
    assert_eq!(forget(2).await.unwrap(), Forgotten::Closed);
    assert_eq!(browser.tab_count(), 1);
}

/// Forgetting a session without a tab does nothing: with the browser there,
/// with it away, and with no kept file, which it then doesn't write.
#[tokio::test(start_paused = true)]
async fn forgetting_a_session_without_a_tab_does_nothing() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let session = |n: u8| Some(Session::new(&[n; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, session(1), "https://example.com/")
        .await
        .unwrap();
    let file = computer.file(&config().tabs_file);
    assert!(file.is_some());

    let forgotten = driver.forget(&*computer, session(2)).await.unwrap();
    assert_eq!(forgotten, Forgotten::NoTab);
    browser.die();
    let forgotten = driver.forget(&*computer, session(2)).await.unwrap();
    assert_eq!(forgotten, Forgotten::NoTab);
    assert_eq!(computer.file(&config().tabs_file), file);
    assert_eq!(browser.tab_count(), 1);

    let (browser, computer) = FakeBrowser::on_machine();
    let forgotten = test_driver().forget(&*computer, session(2)).await;
    assert_eq!(forgotten.unwrap(), Forgotten::NoTab);
    assert_eq!(computer.file(&config().tabs_file), None);
    assert_eq!(browser.starts(), 0);
}

/// A tab the browser won't close fails the forgetting, in words that say so:
/// one it still lists [`Driver::CLOSING`] after its close, and one whose
/// close it refused, at once. Either is no session's after.
#[tokio::test(start_paused = true)]
async fn a_tab_the_browser_wont_close_fails_the_forgetting() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let session = |n: u8| Some(Session::new(&[n; 16]).unwrap());
    let driver = test_driver();
    for n in [1, 2, 3] {
        open_in(&driver, &*computer, session(n), "https://example.com/")
            .await
            .unwrap();
    }
    let wont = async |n: u8| {
        let start = Instant::now();
        let failed = driver.forget(&*computer, session(n)).await;
        (failed.err().unwrap().to_string(), start.elapsed())
    };
    let why = "The browser didn't close the tab.".to_owned();

    browser.keep_closed_tabs();
    assert_eq!(wont(1).await, (why.clone(), Driver::CLOSING));
    browser.refuse_closes();
    assert_eq!(wont(2).await, (why, Duration::ZERO));

    for n in [1, 2] {
        let why = read(&driver, &*computer, session(n)).await.err().unwrap();
        let why = why.to_string();
        assert!(why.contains(Driver::NO_TAB), "{n}: {why}");
    }
}

/// While forgetting waits for the browser to save its session without the
/// tab, the kept file names the tab to close but not the session, and still
/// does once another session's call ends; after [`Driver::SAVING`], the tab
/// is closed, and the file names neither.
#[tokio::test(start_paused = true)]
async fn a_forgotten_tab_stays_kept_until_the_browser_saved_its_session() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    serve(&browser, "https://example.net/", "Another");
    let session = |n: u8| Some(Session::new(&[n; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, session(1), "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, session(2), "https://example.org/")
        .await
        .unwrap();
    let file = || {
        let file = computer.file(&config().tabs_file).unwrap();
        String::from_utf8(file).unwrap()
    };
    let to_close = || {
        let file = serde_json::from_str::<Value>(&file()).unwrap();
        file["forgotten"].clone()
    };
    let pair = json!([{ "target": "t1", "url": "https://example.com/" }]);

    let start = Instant::now();
    let meanwhile = async {
        time::sleep(Duration::from_secs(1)).await;
        assert!(!file().contains(&"01".repeat(16)), "{}", file());
        assert_eq!(to_close(), pair);
        // A call that changes what the file holds.
        open_in(&driver, &*computer, session(2), "https://example.net/")
            .await
            .unwrap();
        assert!(file().contains("example.net"), "{}", file());
        assert_eq!(to_close(), pair);
    };
    let forget = driver.forget(&*computer, session(1));
    let (forgotten, ()) = tokio::join!(forget, meanwhile);
    assert_eq!(forgotten.unwrap(), Forgotten::Closed);
    assert!(start.elapsed() >= Driver::SAVING);
    let file = file();
    assert!(!file.contains(&"01".repeat(16)), "{file}");
    assert!(!file.contains("example.com"), "{file}");
}

/// A browser killed as forgetting waits for it to save its session restores
/// the tab at its next start, which the next call, of another session,
/// makes: the tab is closed before the call answers, and the kept file then
/// lists no tab to close.
#[tokio::test(start_paused = true)]
async fn a_browser_killed_as_it_forgets_closes_the_tab_at_its_next_start() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    browser.save_after(Duration::from_secs(3));
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, None, "https://example.org/")
        .await
        .unwrap();
    let to_close = || {
        let file = computer.file(&config().tabs_file).unwrap();
        let file = serde_json::from_slice::<Value>(&file).unwrap();
        file.get("forgotten").cloned()
    };

    let killed = async {
        time::sleep(Duration::from_secs(1)).await;
        browser.die();
    };
    let (forgotten, ()) = tokio::join!(driver.forget(&*computer, one), killed);
    assert_eq!(forgotten.unwrap(), Forgotten::ClosesAtStart);
    let pair = json!([{ "target": "t1", "url": "https://example.com/" }]);
    assert_eq!(to_close(), Some(pair));
    // Back, as it closed less than 3 s before.
    assert_eq!(browser.tab_count(), 2);

    let other = read(&driver, &*computer, None).await.unwrap();
    assert_eq!(other.title, "Other");
    assert_eq!(browser.starts(), 2);
    assert_eq!(browser.tab_count(), 1);
    let closes = browser.sent("Target.closeTarget");
    let closed = closes.iter().map(|close| &close["params"]["targetId"]);
    assert_eq!(closed.collect::<Vec<_>>(), [&json!("t1"), &json!("t1")]);
    assert_eq!(to_close(), None);
}

/// A tab to close that a browser killed as forgetting waits restored, and
/// lists only a while after it answers, is closed at its next start all the
/// same, before the call answers; the kept file then lists no tab to close.
#[tokio::test(start_paused = true)]
async fn a_tab_to_close_restored_late_is_closed_at_the_start() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    browser.save_after(Duration::from_secs(3));
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, None, "https://example.org/")
        .await
        .unwrap();
    let to_close = || {
        let file = computer.file(&config().tabs_file).unwrap();
        let file = serde_json::from_slice::<Value>(&file).unwrap();
        file.get("forgotten").cloned()
    };

    let killed = async {
        time::sleep(Duration::from_secs(1)).await;
        browser.die();
    };
    let (forgotten, ()) = tokio::join!(driver.forget(&*computer, one), killed);
    assert_eq!(forgotten.unwrap(), Forgotten::ClosesAtStart);
    assert_eq!(browser.tab_count(), 2);

    browser.list_restored_after(Duration::from_millis(700));
    let other = read(&driver, &*computer, None).await;
    assert_eq!(browser.starts(), 2);
    assert_eq!(browser.tab_count(), 1);
    let closes = browser.sent("Target.closeTarget");
    let closed = closes.iter().map(|close| &close["params"]["targetId"]);
    assert_eq!(closed.collect::<Vec<_>>(), [&json!("t1"), &json!("t1")]);
    assert_eq!(to_close(), None);
    assert_eq!(other.unwrap().title, "Other");
}

/// A browser the idle closer closes as forgetting waits, as a person would,
/// saved its session without the tab: the tab is closed, the kept file holds
/// nothing of it, and the next start has no tab to close.
#[tokio::test(start_paused = true)]
async fn a_browser_the_closer_closes_has_saved_what_it_forgot() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    browser.save_after(Duration::from_secs(3));
    let one = Some(Session::new(&[1; 16]).unwrap());
    // Shorter than `Driver::SAVING`.
    let idle = Duration::from_secs(1);
    let driver = Driver::new(Config { idle, ..config() });
    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, None, "https://example.org/")
        .await
        .unwrap();

    let forgotten = driver.forget(&*computer, one).await.unwrap();
    assert_eq!(forgotten, Forgotten::Closed);
    assert_eq!(browser.closes(), 1);
    assert!(!browser.is_running());
    let file = computer.file(&config().tabs_file).unwrap();
    let file = String::from_utf8(file).unwrap();
    assert!(!file.contains("example.com"), "{file}");
    assert!(!file.contains("\"t1\""), "{file}");

    let other = read(&driver, &*computer, None).await.unwrap();
    assert_eq!(other.title, "Other");
    assert_eq!(browser.starts(), 2);
    assert_eq!(browser.sent("Target.closeTarget").len(), 1);
}

/// Forgetting a session as another's forgetting waits forgets both, each
/// taking only its own tab off those to close.
#[tokio::test(start_paused = true)]
async fn forgetting_two_sessions_at_once_forgets_both() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let session = |n: u8| Some(Session::new(&[n; 16]).unwrap());
    let driver = test_driver();
    for n in [1, 2, 3] {
        open_in(&driver, &*computer, session(n), "https://example.com/")
            .await
            .unwrap();
    }
    // The kept file's tabs to close, by target.
    let to_close = || {
        let file = computer.file(&config().tabs_file).unwrap();
        let file = serde_json::from_slice::<Value>(&file).unwrap();
        let pairs = file["forgotten"].as_array().cloned().unwrap_or_default();
        let targets = pairs.into_iter().map(|pair| pair["target"].clone());
        targets.collect::<Vec<_>>()
    };

    let start = Instant::now();
    let first = driver.forget(&*computer, session(1));
    let second = async {
        time::sleep(Duration::from_secs(1)).await;
        driver.forget(&*computer, session(2)).await
    };
    let looks = async {
        time::sleep(Duration::from_secs(2)).await;
        let both = to_close();
        // The first answered, and the second, which began 1 s later, not yet.
        let half = Duration::from_millis(500);
        time::sleep_until(start + Driver::SAVING + half).await;
        (both, to_close())
    };
    let (first, second, looks) = tokio::join!(first, second, looks);
    assert_eq!(first.unwrap(), Forgotten::Closed);
    assert_eq!(second.unwrap(), Forgotten::Closed);
    let (both, later) = looks;
    assert_eq!(both, [json!("t1"), json!("t2")]);
    assert_eq!(later, [json!("t2")]);
    assert_eq!(to_close(), Vec::<Value>::new());
    assert_eq!(browser.tab_count(), 1);
}

/// A tab forgotten while the browser was away, closed as the live view's
/// start of the browser gives the sessions their tabs back, leaves the kept
/// file as that start ends, though the live view keeps nothing.
#[tokio::test(start_paused = true)]
async fn a_forgotten_tab_closed_at_a_start_leaves_the_file_at_once() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    let one = Session::new(&[1; 16]).unwrap();
    let viewed = Session::new(&[2; 16]).unwrap();
    let driver = Arc::new(test_driver());
    open_in(&driver, &*computer, Some(one), "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, Some(viewed), "https://example.org/")
        .await
        .unwrap();
    browser.die();
    let forgotten = driver.forget(&*computer, Some(one)).await.unwrap();
    assert_eq!(forgotten, Forgotten::ClosesAtStart);

    let machine = computer.clone() as Arc<dyn Machine>;
    let framed = driver.frame(machine, ViewerId(1), viewed, None, 640).await;
    assert!(matches!(framed, FrameOutcome::Frame { .. }), "{framed:?}");
    assert_eq!(browser.starts(), 2);
    assert_eq!(browser.tab_count(), 1);
    let file = computer.file(&config().tabs_file).unwrap();
    let file = serde_json::from_slice::<Value>(&file).unwrap();
    assert_eq!(file.get("forgotten"), None);
}

/// A browser that won't start leaves the sessions' tabs with the driver, for
/// the browser's next start to give back, though the kept file holds none.
#[tokio::test(start_paused = true)]
async fn a_browser_that_wont_start_keeps_the_sessions_for_the_next() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    browser.die();
    // The driver alone holds the sessions.
    write(&*computer, &config().tabs_file, "{}").await;

    computer.on_exec(|_| ExecOutput {
        stdout: Vec::new(),
        stderr: Vec::new(),
        status: Some(ExitStatus::Code(127)),
    });
    assert!(read(&driver, &*computer, one).await.is_err());
    let starting = browser.clone();
    computer.on_exec(move |exec| starting.exec(exec));
    let loaded = read(&driver, &*computer, one).await.unwrap();
    assert_eq!(loaded.title, "Example");
    assert_eq!(browser.starts(), 2);
}

/// Forgetting a session whose tab went since the last call, as a person
/// closed it, answers that it had none, and takes the session and its tab's
/// address out of the kept file; another session's tab stays as it was.
#[tokio::test(start_paused = true)]
async fn forgetting_a_session_whose_tab_went_takes_it_out_of_the_file() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    let session = |n: u8| Some(Session::new(&[n; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, session(1), "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, session(2), "https://example.org/")
        .await
        .unwrap();
    let file = || {
        let file = computer.file(&config().tabs_file).unwrap();
        String::from_utf8(file).unwrap()
    };

    browser.close_tab("t1");
    let before = file();
    assert!(before.contains(&"01".repeat(16)), "{before}");
    assert!(before.contains("example.com"), "{before}");
    let forgotten = driver.forget(&*computer, session(1)).await.unwrap();
    assert_eq!(forgotten, Forgotten::NoTab);
    let after = file();
    assert!(!after.contains(&"01".repeat(16)), "{after}");
    assert!(!after.contains("example.com"), "{after}");
    assert!(browser.sent("Target.closeTarget").is_empty());
    let other = read(&driver, &*computer, session(2)).await.unwrap();
    assert_eq!(other.title, "Other");
    let numbers = [(2, Some(InUse::Here))];
    assert_eq!(listed(&driver, &*computer, session(2)).await, numbers);
}

/// A browser that fails as it comes back while forgetting waits takes the
/// sessions the driver held with it: forgetting answers that the tab closes
/// at the next start, as the kept file still names it, and the next start
/// closes it.
#[tokio::test(start_paused = true)]
async fn a_browser_that_fails_as_it_comes_back_leaves_the_tab_to_close() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    browser.save_after(Duration::from_secs(3));
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, None, "https://example.org/")
        .await
        .unwrap();
    let to_close = || {
        let file = computer.file(&config().tabs_file).unwrap();
        let file = serde_json::from_slice::<Value>(&file).unwrap();
        file.get("forgotten").cloned()
    };

    // Killed, then started again by another call, whose first list of the
    // browser's tabs fails.
    let comes_back = async {
        time::sleep(Duration::from_secs(1)).await;
        browser.die();
        browser.fail_next_list();
        read(&driver, &*computer, None).await
    };
    let forget = driver.forget(&*computer, one);
    let (forgotten, failed) = tokio::join!(forget, comes_back);
    assert!(failed.is_err());
    assert_eq!(browser.starts(), 2);
    assert_eq!(forgotten.unwrap(), Forgotten::ClosesAtStart);
    let pair = json!([{ "target": "t1", "url": "https://example.com/" }]);
    assert_eq!(to_close(), Some(pair));

    let other = read(&driver, &*computer, None).await.unwrap();
    assert_eq!(other.title, "Other");
    assert_eq!(browser.starts(), 3);
    assert_eq!(browser.tab_count(), 1);
    assert_eq!(to_close(), None);
}

/// A tab a start closed while forgetting waited is no longer to close, as
/// the kept file says, though that browser died too and the next start
/// failed and took the sessions with it: forgetting answers `Closed`.
#[tokio::test(start_paused = true)]
async fn a_tab_closed_at_a_start_as_forgetting_waits_is_closed() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    browser.save_after(Duration::from_secs(3));
    let one = Some(Session::new(&[1; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, one, "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, None, "https://example.org/")
        .await
        .unwrap();
    let to_close = || {
        let file = computer.file(&config().tabs_file).unwrap();
        let file = serde_json::from_slice::<Value>(&file).unwrap();
        file.get("forgotten").cloned()
    };

    // Killed, then started again by another call, which closes the tab;
    // killed again, then started by a call whose first list of the
    // browser's tabs fails.
    let comes_back = async {
        time::sleep(Duration::from_secs(1)).await;
        browser.die();
        let other = read(&driver, &*computer, None).await.unwrap();
        assert_eq!(other.title, "Other");
        assert_eq!(to_close(), None);
        browser.die();
        browser.fail_next_list();
        read(&driver, &*computer, None).await
    };
    let forget = driver.forget(&*computer, one);
    let (forgotten, failed) = tokio::join!(forget, comes_back);
    assert!(failed.is_err());
    assert_eq!(browser.starts(), 3);
    assert_eq!(forgotten.unwrap(), Forgotten::Closed);
    assert_eq!(to_close(), None);
}

/// A forgetting whose kept file can't be written fails, in the computer's
/// words, and closes nothing: the session keeps its tab, which a forgetting
/// that can write the file then closes. So it is for a session whose tab
/// went: the file names it until a forgetting can write it.
#[tokio::test(start_paused = true)]
async fn a_forgetting_that_cant_be_kept_closes_nothing() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, "https://example.com/", "Example");
    serve(&browser, "https://example.org/", "Other");
    let session = |n: u8| Some(Session::new(&[n; 16]).unwrap());
    let driver = test_driver();
    open_in(&driver, &*computer, session(1), "https://example.com/")
        .await
        .unwrap();
    open_in(&driver, &*computer, session(2), "https://example.org/")
        .await
        .unwrap();
    let file = computer.file(&config().tabs_file);
    let cant = async |n: u8| {
        let failed = driver.forget(&*computer, session(n)).await;
        matches!(failed, Err(DriverError::Computer(_)))
    };

    computer.fail_writes(true);
    assert!(cant(1).await);
    assert!(browser.sent("Target.closeTarget").is_empty());
    assert_eq!(computer.file(&config().tabs_file), file);
    let loaded = read(&driver, &*computer, session(1)).await.unwrap();
    assert_eq!(loaded.title, "Example");
    // Session 2's tab, closed as a person closes one.
    browser.close_tab("t2");
    assert!(cant(2).await);
    assert_eq!(computer.file(&config().tabs_file), file);

    computer.fail_writes(false);
    let forgotten = driver.forget(&*computer, session(2)).await.unwrap();
    assert_eq!(forgotten, Forgotten::NoTab);
    assert_ne!(computer.file(&config().tabs_file), file);
    let forgotten = driver.forget(&*computer, session(1)).await.unwrap();
    assert_eq!(forgotten, Forgotten::Closed);
    assert_eq!(browser.sent("Target.closeTarget").len(), 1);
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

/// No line a subscriber of every level and target writes, through each step
/// of a call, a step that fails and one refused, carries a page's address,
/// title or text, what is typed, a secret, a file's name, a dialog's words,
/// the DevTools endpoint's id, a person's input in the view, or the picture
/// a click takes.
#[tokio::test(start_paused = true)]
async fn no_log_line_carries_a_pages_or_a_persons_words() {
    let (captured, _logging) = Captured::start();

    // Each found nowhere else.
    let host = "host-k7q.example";
    let path = "path-k7q";
    let unloaded = "unloaded-k7q.example";
    let title = "title-k7q";
    let text = "text-k7q";
    let typed = "typed-k7q";
    let secret = "secret-k7q";
    let hidden = "hidden-k7q";
    let changed = "HIDDEN-K7Q";
    let file = "file-k7q.pdf";
    let dialog = "dialog-k7q";
    let endpoint = "endpoint-k7q";
    let person = "person-k7q";
    let marks = [
        host,
        path,
        unloaded,
        title,
        text,
        typed,
        secret,
        hidden,
        changed,
        file,
        dialog,
        endpoint,
        person,
        FakeBrowser::SCREENSHOT,
    ];

    // The fake, its DevTools endpoint's id `endpoint`.
    let browser = FakeBrowser::default();
    let computer = Arc::new(MemoryMachine::default());
    let starting = browser.clone();
    computer.on_exec(move |exec| {
        let mut output = starting.exec(exec);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let id = format!("/devtools/browser/{endpoint}");
        let stdout = stdout.replace("/devtools/browser/fake", &id);
        output.stdout = stdout.into_bytes();
        output
    });
    let connecting = browser.clone();
    computer.on_connect(move |port| {
        let stream = connecting.connect(port)?;
        Ok(Box::new(stream) as Connection)
    });

    // A page of the marks, with three fields, a button that downloads a file
    // and one that opens a dialog.
    let address = format!("https://{host}/{path}");
    let field = |id: usize, name: &str| {
        let mut field = node(id, "textbox", name, &[]);
        let editable = json!({ "value": "plaintext" });
        field["properties"] =
            json!([{ "name": "editable", "value": editable }]);
        field
    };
    let (report, warn) = (format!("Report {text}"), format!("Warn {text}"));
    let nodes = vec![
        node(1, "RootWebArea", title, &[2, 3, 4, 5, 6]),
        field(2, "Name"),
        field(3, "Password"),
        node(4, "button", &report, &[]),
        node(5, "button", &warn, &[]),
        field(6, "Key"),
    ];
    let site = Site {
        title: title.to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(&address, site);
    browser.set_password(3);
    browser.reshape(6, |text| text.to_uppercase());
    browser.on_click(4, vec![Reaction::Download(file.to_owned())]);
    let alert = Reaction::Dialog("alert".to_owned(), dialog.to_owned());
    browser.on_click(5, vec![alert]);

    let driver = Arc::new(test_driver());
    let on = &*computer;
    let held = Session::new(b"k7q").unwrap();
    let session = Some(held);

    // A load that fails, then the page, read.
    let nowhere = Url::parse(&format!("https://{unloaded}/")).unwrap();
    let failed = driver.open(on, session, &nowhere, &mut |_| ()).await;
    assert!(matches!(failed, Err(DriverError::Failed(_))));
    let url = Url::parse(&address).unwrap();
    driver.open(on, session, &url, &mut |_| ()).await.unwrap();
    let (loaded, _) = driver.read(on, session, &mut |_| ()).await.unwrap();
    let lines = loaded.text.view(View::Full);
    let reference = |thing: &str| {
        let line = lines.iter().find(|line| line.contains(thing)).unwrap();
        let (_, rest) = line.rsplit_once('[').unwrap();
        rest.trim_end_matches(']').to_owned()
    };

    // Each act, and one refused: a button isn't typed into.
    let act =
        async |act: Act| driver.act(on, session, act, &mut |_: &str| ()).await;
    let click = |thing: &str| Act::Click {
        reference: reference(thing),
    };
    let type_into = |thing: &str, text: Typed| Act::Type {
        reference: reference(thing),
        text,
        enter: false,
    };
    let downloaded = act(click(&report)).await.unwrap().happened.downloads;
    assert_eq!(downloaded.kept[0].name, file);
    act(type_into("Name", Typed::Text(typed.to_owned())))
        .await
        .unwrap();
    let guarded = Guarded::new(secret.to_owned(), Anywhere);
    act(type_into("Password", Typed::Guarded(guarded)))
        .await
        .unwrap();
    let guarded = Guarded::new(hidden.to_owned(), Anywhere);
    act(type_into("Key", Typed::Guarded(guarded)))
        .await
        .unwrap();
    assert_eq!(browser.value_of(6).as_deref(), Some(changed));
    act(Act::Press(Key::named("Tab").unwrap())).await.unwrap();
    let dialogs = act(click(&warn)).await.unwrap().happened.dialogs;
    assert_eq!(dialogs.kept[0].message, dialog);
    let refused = act(type_into(&report, Typed::Text(typed.to_owned()))).await;
    assert!(matches!(refused, Err(DriverError::Refused { .. })));
    let sent = browser.sent("Page.captureScreenshot");
    assert!(!sent.is_empty());

    // A picture of the tab, and a person's hand on it.
    let viewer = ViewerId(1);
    let machine = computer.clone() as Arc<dyn Machine>;
    let framed = driver.frame(machine, viewer, held, None, 640).await;
    assert!(matches!(framed, FrameOutcome::Frame { .. }));
    let hold = driver.hold(held, viewer).unwrap();
    let pointer = |act| Input::Pointer {
        act,
        x: 50,
        y: 45,
        button: PointerButton::Left,
        clicks: 1,
    };
    let key = |act| Input::Key {
        act,
        key: "a".to_owned(),
        code: "KeyA".to_owned(),
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    };
    let paste = Input::Text {
        text: person.to_owned(),
    };
    let events = vec![
        pointer(PointerAct::Down),
        pointer(PointerAct::Up),
        key(KeyAct::Down),
        key(KeyAct::Up),
        paste,
    ];
    assert!(hold.send(events));
    time::sleep(Duration::from_secs(1)).await;
    drop(hold);
    let inserted = browser.sent("Input.insertText");
    assert!(inserted.iter().any(|sent| sent["params"]["text"] == person));

    // A tab that crashes as it is read, an act in it, which fails at once,
    // and a reload, after which it crashes again.
    browser.crash_as_read(&address);
    let crashed = driver.read(on, session, &mut |_| ()).await;
    assert!(matches!(crashed, Err(DriverError::Failed(_))));
    let refused = act(Act::Press(Key::named("Tab").unwrap())).await;
    assert!(matches!(refused, Err(DriverError::Failed(_))));
    let reloaded = act(Act::Reload).await;
    assert!(matches!(reloaded, Err(DriverError::Failed(_))));

    // The tab, closed: the browser's last.
    let tabs = driver.tabs(on, session, &mut |_| ()).await.unwrap();
    let tab = tabs.iter().find(|tab| tab.in_use == Some(InUse::Here));
    let number = tab.unwrap().number;
    let closed = driver.close(on, session, number, &mut |_| ()).await;
    assert!(matches!(closed, Err(DriverError::Failed(_))));

    // The tab forgotten, in each case: the browser's last; none; with the
    // browser dead, then closed as it starts again; with the browser killed
    // before it saved its session, then closed as it starts again; and one
    // the browser won't close.
    let again = Url::parse(&format!("{address}/again")).unwrap();
    serve(&browser, again.as_str(), title);
    driver.open(on, session, &again, &mut |_| ()).await.unwrap();
    let forget = async || driver.forget(on, session).await;
    assert_eq!(forget().await.unwrap(), Forgotten::Closed);
    assert_eq!(forget().await.unwrap(), Forgotten::NoTab);
    driver.open(on, session, &again, &mut |_| ()).await.unwrap();
    browser.die();
    assert_eq!(forget().await.unwrap(), Forgotten::ClosesAtStart);
    driver.tabs(on, None, &mut |_| ()).await.unwrap();
    driver.open(on, session, &again, &mut |_| ()).await.unwrap();
    browser.save_after(Driver::SAVING);
    let killed = async {
        time::sleep(Duration::from_secs(1)).await;
        browser.die();
    };
    let (forgotten, ()) = tokio::join!(forget(), killed);
    assert_eq!(forgotten.unwrap(), Forgotten::ClosesAtStart);
    driver.tabs(on, None, &mut |_| ()).await.unwrap();
    driver.open(on, session, &again, &mut |_| ()).await.unwrap();
    browser.keep_closed_tabs();
    assert!(matches!(forget().await, Err(DriverError::Failed(_))));

    // The subscriber took what was logged, and nothing carries a mark.
    tracing::trace!("The capture works");
    let logged = captured.lines();
    let works = logged.iter().any(|line| line.contains("The capture works"));
    assert!(works, "{logged:?}");
    for mark in marks {
        let leaked = logged.iter().find(|line| line.contains(mark));
        assert!(leaked.is_none(), "{mark}: {leaked:?}");
    }
}

/// A secret goes in only while the check still admits the tab's page, at
/// its main frame's address as the browser has it then: a page that changes
/// its address in the same document, as its field is focused or as the
/// field's text is selected, gets nothing.
#[tokio::test]
async fn a_secret_isnt_typed_once_the_page_moves_elsewhere() {
    // A page whose element 5 holds a frame of another process, whose
    // element 2 is a field.
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let frame_url = "https://example.com/login";
    let elsewhere = "https://example.com/elsewhere";
    let site = |title: &str, nodes| Site {
        title: title.to_owned(),
        nodes: Value::Array(nodes),
    };
    let page = vec![
        node(1, "RootWebArea", "Framed", &[5]),
        node(5, "Iframe", "Sign in", &[]),
    ];
    browser.serve(url, site("Framed", page));
    let mut field = node(2, "textbox", "Password", &[]);
    let editable = json!({ "value": "plaintext" });
    field["properties"] = json!([{ "name": "editable", "value": editable }]);
    let frame = vec![node(1, "RootWebArea", "Sign in", &[2]), field];
    browser.serve(frame_url, site("Sign in", frame));
    browser.serve_remote(url, 5, frame_url);
    let driver = test_driver();
    let on = &*computer;

    // Types the secret into the frame's field, on the page opened anew.
    let typed = async || {
        let loaded = open(&driver, on, url).await.unwrap();
        let lines = loaded.text.view(View::Full);
        let line = lines.iter().find(|line| line.contains("Password"));
        let (_, rest) = line.unwrap().rsplit_once('[').unwrap();
        let guarded = Guarded::new("hunter3".to_owned(), NotElsewhere);
        let act = Act::Type {
            reference: rest.trim_end_matches(']').to_owned(),
            text: Typed::Guarded(guarded),
            enter: false,
        };
        driver.act(on, None, act, &mut |_| ()).await
    };
    let inserts = || browser.sent("Input.insertText").len();

    // As the field is focused, then as its text is selected.
    let moved = "The page moved the cursor: nothing was typed.";
    browser.on_click(2, vec![Reaction::Push(elsewhere.to_owned())]);
    let Err(DriverError::Failed(why)) = typed().await else {
        panic!("Typed");
    };
    assert_eq!(why, moved);
    browser.on_click(2, Vec::new());
    browser.on_key("a", vec![Reaction::Push(elsewhere.to_owned())]);
    let Err(DriverError::Failed(why)) = typed().await else {
        panic!("Typed");
    };
    assert_eq!(why, moved);
    assert_eq!(inserts(), 0);

    // A page that stays gets it.
    browser.on_key("a", Vec::new());
    typed().await.unwrap();
    assert_eq!(inserts(), 1);
}

/// A field a secret went into reads as a password field from then on, in
/// the act's answer and each later read, whatever the page makes of what it
/// holds, and once its type changes. Another field, and a text typed
/// plainly, read as before.
#[tokio::test]
async fn a_field_a_secret_went_into_reads_as_a_password_field() {
    // Two fields, and a button that makes the first a search field.
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let page = |key: Value| {
        let nodes = vec![
            node(1, "RootWebArea", "Keys", &[2, 3, 4]),
            key,
            field(3, "textbox", "Note"),
            node(4, "button", "Search", &[]),
        ];
        Site {
            title: "Keys".to_owned(),
            nodes: Value::Array(nodes),
        }
    };
    browser.serve(url, page(field(2, "textbox", "Key")));
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let (key, note) = (reference(&lines, "Key"), reference(&lines, "Note"));
    let hidden_line = "textbox \"Key\" password [e1]";

    // The secret as typed, then as the page upper-cases it and cuts it.
    let reshapes: [Option<fn(&str) -> String>; 3] = [
        None,
        Some(|text| text.to_uppercase()),
        Some(|text| text.chars().take(7).collect()),
    ];
    let held = ["k7q-Quokka-secret", "K7Q-QUOKKA-SECRET", "k7q-Quo"];
    for (reshape, held) in reshapes.into_iter().zip(held) {
        if let Some(reshape) = reshape {
            browser.reshape(2, reshape);
        }
        let typed = type_into(&driver, on, &key, guarded("k7q-Quokka-secret"));
        let answer = said(&typed.await.unwrap());
        assert_eq!(browser.value_of(2).as_deref(), Some(held));
        assert!(!answer.to_lowercase().contains("k7q"), "{answer}");
        let read = read(&driver, on, None).await.unwrap();
        let seen = shown(&read);
        assert!(!seen.to_lowercase().contains("k7q"), "{seen}");
        assert!(read.text.find(View::Full, held).is_empty());
        assert!(seen.contains(hidden_line), "{seen}");
    }

    // A text typed plainly into the other field shows.
    let typed = type_into(&driver, on, &note, Typed::Text("Quokka".to_owned()));
    let answer = said(&typed.await.unwrap());
    assert!(
        answer.contains("textbox \"Note\" value=\"Quokka\" [e2]"),
        "{answer}"
    );
    let lines = read(&driver, on, None).await.unwrap().text.view(View::Full);
    let plain = [hidden_line, "textbox \"Note\" value=\"Quokka\" [e2]"];
    assert_eq!(lines[..2], plain);

    // The page makes the field a search field.
    let held = browser.value_of(2).unwrap();
    let mut search = field(2, "searchbox", "Key");
    search["value"] = json!({ "value": held });
    let page = page(search);
    browser.on_click(4, vec![Reaction::Change(page.nodes)]);
    let search = reference(&lines, "Search");
    let click = Act::Click { reference: search };
    let clicked = driver.act(on, None, click, &mut |_| ()).await.unwrap();
    let answer = said(&clicked);
    assert!(
        answer.contains("searchbox \"Key\" password [e1]"),
        "{answer}"
    );
    assert!(!answer.to_lowercase().contains("k7q"), "{answer}");
    let seen = shown(&read(&driver, on, None).await.unwrap());
    assert!(!seen.to_lowercase().contains("k7q"), "{seen}");
}

/// A field a secret went into stays hidden while its tab lives, though the
/// tab goes to another document and back to the field's.
#[tokio::test]
async fn a_hidden_field_stays_hidden_in_its_tab() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let next = "https://example.com/next";
    let nodes = vec![
        node(1, "RootWebArea", "Keys", &[2, 3]),
        field(2, "textbox", "Key"),
        node(3, "link", "Next", &[]),
    ];
    let site = Site {
        title: "Keys".to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(url, site);
    serve(&browser, next, "Next");
    browser.on_click(3, vec![Reaction::Go(next.to_owned())]);
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let key = reference(&lines, "Key");
    let typed = type_into(&driver, on, &key, guarded("k7q-Quokka-secret"));
    typed.await.unwrap();

    // Another document, then Back to the field's.
    let click = Act::Click {
        reference: reference(&lines, "Next"),
    };
    driver.act(on, None, click, &mut |_| ()).await.unwrap();
    assert_eq!(read(&driver, on, None).await.unwrap().title, "Next");
    let back = driver.act(on, None, Act::Back, &mut |_| ()).await.unwrap();
    let answer = said(&back);
    assert!(answer.contains("textbox \"Key\" password"), "{answer}");
    assert!(!answer.contains("k7q"), "{answer}");
    let seen = shown(&read(&driver, on, None).await.unwrap());
    assert!(seen.contains("textbox \"Key\" password"), "{seen}");
    assert!(!seen.contains("k7q"), "{seen}");
}

/// The fields a secret went into are read at each act on a thing of their
/// frames, for their values to hide in names: one gone holds nothing, but
/// one that can't be read fails the act, whose error carries nothing of the
/// value.
#[tokio::test(start_paused = true)]
async fn a_hidden_field_that_cant_be_read_fails_the_act() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let next = "https://example.com/next";
    let nodes = vec![
        node(1, "RootWebArea", "Codes", &[2, 3, 4]),
        field(2, "textbox", "Code"),
        node(3, "button", "Copy", &[]),
        node(4, "link", "Next", &[]),
    ];
    let site = Site {
        title: "Codes".to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(url, site);
    let nodes = vec![
        node(1, "RootWebArea", "Next", &[5]),
        node(5, "button", "Done", &[]),
    ];
    let site = Site {
        title: "Next".to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(next, site);
    browser.echo(2, 3);
    browser.on_click(4, vec![Reaction::Go(next.to_owned())]);
    let driver = test_driver();
    let on = &*computer;
    let click = |reference| Act::Click { reference };
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let code = reference(&lines, "Code");
    let typed = type_into(&driver, on, &code, guarded("k7q-Quokka-secret"));
    typed.await.unwrap();

    // Gone in the next document.
    let link = click(reference(&lines, "Next"));
    driver.act(on, None, link, &mut |_| ()).await.unwrap();
    let lines = read(&driver, on, None).await.unwrap().text.view(View::Full);
    let done = click(reference(&lines, "Done"));
    let done = driver.act(on, None, done, &mut |_| ()).await.unwrap();
    assert_eq!(done.did.unwrap(), "button \"Done\"");

    // Back, where its read goes unanswered.
    driver.act(on, None, Act::Back, &mut |_| ()).await.unwrap();
    let lines = read(&driver, on, None).await.unwrap().text.view(View::Full);
    let copy = click(reference(&lines, "Typed: \u{2022}\u{2022}\u{2022}"));
    browser.hold_reads(2);
    let copied = driver.act(on, None, copy, &mut |_| ()).await;
    let Err(DriverError::Failed(why)) = copied else {
        panic!("Clicked");
    };
    let hung = Words::LEXEBOT.hung;
    assert_eq!(why, format!("The browser didn't answer in time. {hung}"));
    assert!(!why.contains("k7q"));
}

/// A field's value that a secret went into shows as `•••` in the names of
/// its frame, its own too, as the browser computes them from it, typed or
/// changed: in the page's lines, an act's label of the field and a
/// refusal's. A value too short to hide in names shows in them.
#[tokio::test]
async fn a_hidden_value_shows_as_dots_in_names() {
    // A field named by itself, a field in a checkbox's label, and a
    // field for a short value named by itself, as the page's
    // `aria-labelledby` and `<label>` make their names.
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let nodes = vec![
        node(1, "RootWebArea", "Codes", &[2, 3, 4, 5]),
        field(2, "textbox", "Code"),
        field(3, "textbox", "Every"),
        node(4, "checkbox", "Remind me", &[]),
        field(5, "textbox", "Pin"),
    ];
    let site = Site {
        title: "Codes".to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(url, site);
    browser.echo(2, 2);
    browser.echo(3, 4);
    browser.echo(5, 5);
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let (code, every) = (reference(&lines, "Code"), reference(&lines, "Every"));
    let pin = reference(&lines, "Pin");

    // Typed, then upper-cased by the page.
    let named = [
        "textbox \"Typed: \u{2022}\u{2022}\u{2022}\" password [e1]",
        "checkbox \"Typed: \u{2022}\u{2022}\u{2022}\" [e3]",
    ];
    for reshape in [None, Some(str::to_uppercase as fn(&str) -> String)] {
        if let Some(reshape) = reshape {
            browser.reshape(2, reshape);
            browser.reshape(3, reshape);
        }
        for field in [&code, &every] {
            let typed = guarded("k7q-Quokka-secret");
            type_into(&driver, on, field, typed).await.unwrap();
        }
        let read = read(&driver, on, None).await.unwrap();
        let seen = shown(&read);
        assert!(!seen.to_lowercase().contains("k7q"), "{seen}");
        for line in named {
            assert!(seen.contains(line), "{seen}");
        }
        assert!(read.text.find(View::Full, "k7q").is_empty());
    }

    // An act's label of the field, and a refusal's.
    let typed = type_into(&driver, on, &code, guarded("k7q-Quokka-secret"));
    let did = typed.await.unwrap().did.unwrap();
    assert_eq!(did, "textbox \"Typed: \u{2022}\u{2022}\u{2022}\"");
    let choose = Act::Choose {
        reference: code,
        option: "One".to_owned(),
    };
    let refused = driver.act(on, None, choose, &mut |_| ()).await;
    let Err(DriverError::Refused { words, .. }) = refused else {
        panic!("Chosen");
    };
    assert_eq!(words, did);

    // Three characters: hidden as the value, not in names.
    type_into(&driver, on, &pin, guarded("x9z")).await.unwrap();
    let read = read(&driver, on, None).await.unwrap();
    let lines = read.text.view(View::Full).join("\n");
    assert!(
        lines.contains("textbox \"Typed: x9z\" password [e4]"),
        "{lines}"
    );
    assert_eq!(lines.matches("x9z").count(), 1, "{lines}");
}

/// A tab hides 100 fields that secrets went into at most: a secret for
/// another field is refused, and nothing typed, while one for a field
/// hidden already goes in.
#[tokio::test]
async fn a_secret_past_the_hidden_fields_cap_isnt_typed() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let nodes = vec![
        node(1, "RootWebArea", "Keys", &[2, 3]),
        field(2, "textbox", "Key"),
        field(3, "textbox", "Other"),
    ];
    let site = Site {
        title: "Keys".to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(url, site);
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let (key, other) = (reference(&lines, "Key"), reference(&lines, "Other"));
    type_into(&driver, on, &key, guarded("k7q-key"))
        .await
        .unwrap();

    // The tab's other hidden fields, to the cap.
    {
        let mut state = driver.state.lock().await;
        let open = state.open.as_mut().unwrap();
        let target = open.sessions.in_use[&None].clone();
        let tab = open.tabs.get_mut(&target).unwrap();
        let elsewhere = SessionId("elsewhere".to_owned());
        for id in 1..Refs::MAX_SECRETS {
            let id = dom::BackendNodeId(id as i64);
            assert!(tab.refs.hide(&elsewhere, id));
        }
    }

    let inserts = || browser.sent("Input.insertText").len();
    let typed = type_into(&driver, on, &other, guarded("k7q-other")).await;
    let Err(DriverError::Failed(why)) = typed else {
        panic!("Typed");
    };
    assert_eq!(why, Words::LEXEBOT.too_many_secrets().to_string());
    assert_eq!(inserts(), 1);
    assert_eq!(browser.value_of(3), None);
    type_into(&driver, on, &key, guarded("k7q-again"))
        .await
        .unwrap();
    assert_eq!(inserts(), 2);
}

/// [`Driver::new`]'s messages are in lexe.bot's agent's words, as they were
/// before a caller could give its own, and [`Driver::with_words`]'s in the
/// words given.
#[tokio::test]
async fn messages_are_in_the_callers_words() {
    let lexebot = Words::LEXEBOT;
    let said = [
        (lexebot.no_tab(), Driver::NO_TAB),
        (
            lexebot.no_such_tab(4),
            "There is no tab 4: browser_tabs lists the tabs.",
        ),
        (
            lexebot.pdf(),
            "The page is a PDF, which browser_read doesn't read. The shell \
             can download it, with `curl -LO <url>`, for pdftotext to read.",
        ),
        (
            lexebot.too_large(),
            "The page is too large for the browser tools to read. read_page \
             may read it.",
        ),
        (
            lexebot.unreached(),
            "Could not find a point of it to click, so it wasn't clicked. \
             browser_key may reach it with Tab, then Enter.",
        ),
        (
            lexebot.too_many_secrets(),
            "This tab hides as many fields that secrets went into as it can, \
             so the secret wasn't typed: close the tab with browser_tabs, \
             then open the page anew.",
        ),
    ];
    for (said, was) in said {
        assert_eq!(said.to_string(), was);
    }
    let list = "It is a list: choose from it with browser_choose.";
    assert_eq!(lexebot.a_list(), list);

    let (_browser, computer) = FakeBrowser::on_machine();
    let words = Words {
        open: "`open`",
        session: "session",
        switch: "`tab switch`",
        ..lexebot
    };
    let driver = Driver::with_words(config(), words);
    let why = read(&driver, &*computer, None).await.err().unwrap();
    let no_tab = "This session has no tab in the browser: open a page with \
                  `open`, or pick a tab with `tab switch`. The browser keeps \
                  a few tabs, closing those unused longest.";
    assert_eq!(why.to_string(), no_tab);
}

pub(super) fn test_driver() -> Driver {
    Driver::new(config())
}

/// What a subscriber wrote.
#[derive(Clone, Default)]
pub(super) struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    /// What a subscriber of every level and target writes while the guard
    /// lives, on this thread.
    pub(super) fn start() -> (Self, tracing::subscriber::DefaultGuard) {
        let captured = Self::default();
        let writer = captured.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(Level::TRACE)
            .with_span_events(FmtSpan::FULL)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        let guard = tracing::subscriber::set_default(subscriber);
        (captured, guard)
    }

    pub(super) fn lines(&self) -> Vec<String> {
        let bytes = self.0.lock().unwrap();
        let text = String::from_utf8_lossy(&bytes);
        text.lines().map(str::to_owned).collect()
    }
}

impl io::Write for Captured {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A check that refuses a page or a field at an address of `elsewhere`.
struct NotElsewhere;

impl Admit for NotElsewhere {
    fn page(&self, url: &str) -> Result<(), String> {
        match url.contains("elsewhere") {
            true => Err("It is elsewhere.".to_owned()),
            false => Ok(()),
        }
    }

    fn field(&self, url: &str) -> Result<(), String> {
        self.page(url)
    }
}

/// A check that admits every page and field.
pub(super) struct Anywhere;

impl Admit for Anywhere {
    fn page(&self, _url: &str) -> Result<(), String> {
        Ok(())
    }

    fn field(&self, _url: &str) -> Result<(), String> {
        Ok(())
    }
}

/// An editable field.
pub(super) fn field(id: usize, role: &str, name: &str) -> Value {
    let mut field = node(id, role, name, &[]);
    let editable = json!({ "value": "plaintext" });
    field["properties"] = json!([{ "name": "editable", "value": editable }]);
    field
}

/// `text`, as a secret any page may take.
pub(super) fn guarded(text: &str) -> Typed {
    Typed::Guarded(Guarded::new(text.to_owned(), Anywhere))
}

/// The reference of the first of `lines` that names `thing`, as `e3`.
pub(super) fn reference(lines: &[String], thing: &str) -> String {
    let named = format!("\"{thing}\"");
    let line = lines.iter().find(|line| line.contains(&named)).unwrap();
    let (_, rest) = line.rsplit_once('[').unwrap();
    rest.trim_end_matches(']').to_owned()
}

/// Types `text` into the thing of `reference` in session `None`'s tab.
async fn type_into(
    driver: &Driver,
    computer: &dyn Machine,
    reference: &str,
    text: Typed,
) -> Result<Outcome, DriverError> {
    let act = Act::Type {
        reference: reference.to_owned(),
        text,
        enter: false,
    };
    driver.act(computer, None, act, &mut |_| ()).await
}

/// All an act's answer says of the page: what it acted on, and the page's
/// address, title and lines, or the lines that changed.
pub(super) fn said(outcome: &Outcome) -> String {
    let mut said = outcome.did.clone().unwrap_or_default();
    match &outcome.shown {
        Shown::Page { loaded, .. } => said.push_str(&shown(loaded)),
        Shown::Changed { changed, .. } =>
            for (_, line) in changed {
                said.push('\n');
                said.push_str(line);
            },
        Shown::Nothing => (),
    }
    said
}

/// All a read shows: the page's address and title, and its lines in each
/// view.
fn shown(loaded: &Loaded) -> String {
    let full = loaded.text.view(View::Full).join("\n");
    let actions = loaded.text.view(View::Actions).join("\n");
    format!("{}\n{}\n{full}\n{actions}", loaded.url, loaded.title)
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

pub(super) fn serve(browser: &FakeBrowser, url: &str, title: &str) {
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

pub(super) async fn open(
    driver: &Driver,
    computer: &dyn Machine,
    url: &str,
) -> Result<Loaded, DriverError> {
    open_in(driver, computer, None, url).await
}

pub(super) async fn open_in(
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

pub(super) async fn read(
    driver: &Driver,
    computer: &dyn Machine,
    session: Option<Session>,
) -> Result<Loaded, DriverError> {
    let (loaded, _) = driver.read(computer, session, &mut |_| ()).await?;
    Ok(loaded)
}

/// The tabs' numbers, and which are in use, as `session` sees them.
pub(super) async fn listed(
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
