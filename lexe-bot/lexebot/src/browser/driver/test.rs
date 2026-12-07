use std::{
    fs::{self, Permissions},
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process, thread,
    time::Duration,
};

use lexe_bot_agent::{computer::Computer, test_utils::ExecOutput};
use serde_json::json;
use tokio::time;

use super::*;
use crate::browser::fake::{FakeBrowser, Site};

#[tokio::test]
async fn a_call_starts_the_browser_and_the_next_reuses_it() {
    let (browser, computer) = FakeBrowser::on_computer();
    serve(&browser, "https://example.com/", "Example");
    let driver = test_driver();

    let loaded = open(&driver, &*computer, "https://example.com/").await;
    assert_eq!(loaded.unwrap().title, "Example");
    assert_eq!(browser.starts(), 1);
    let start = &computer.execs()[0];
    assert_eq!(start.argv[..2], ["sh", "-c"]);
    assert_eq!(start.argv[4..7], [Driver::DIR, "600", "test-browser"]);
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
    let (browser, computer) = FakeBrowser::on_computer();
    serve(&browser, "https://example.com/", "Example");
    let port = browser.run();
    write(&*computer, Driver::PORT_FILE, &FakeBrowser::port_file(port)).await;
    let driver = test_driver();
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    assert_eq!(browser.starts(), 1);

    // By its log, for a file not written, or half written.
    let (browser, computer) = FakeBrowser::on_computer();
    serve(&browser, "https://example.com/", "Example");
    let port = browser.run();
    write(&*computer, Driver::PORT_FILE, &format!("{port}\n")).await;
    let log = format!(
        "[1:1:ERROR:bus.cc] Failed to connect to the bus\n\n\
         DevTools listening on ws://127.0.0.1:{port}/devtools/browser/fake\n"
    );
    write(&*computer, Driver::LOG, &log).await;
    let driver = test_driver();
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    assert_eq!(browser.starts(), 1);
}

#[tokio::test]
async fn a_stale_file_starts_a_browser() {
    let (browser, computer) = FakeBrowser::on_computer();
    serve(&browser, "https://example.com/", "Example");
    // A browser that has since closed wrote it.
    let stale = FakeBrowser::port_file(39999);
    write(&*computer, Driver::PORT_FILE, &stale).await;

    let driver = test_driver();
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    assert_eq!(browser.starts(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_unused_browser_is_closed_and_started_again() {
    let (browser, computer) = FakeBrowser::on_computer();
    serve(&browser, "https://example.com/", "Example");
    let driver = test_driver();

    // Each call puts the close off.
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    time::sleep(Driver::IDLE - Duration::from_secs(60)).await;
    open(&driver, &*computer, "https://example.com/")
        .await
        .unwrap();
    time::sleep(Driver::IDLE - Duration::from_secs(60)).await;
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
    let (browser, computer) = FakeBrowser::on_computer();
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
    let (browser, computer) = FakeBrowser::on_computer();
    browser.serve_download("https://example.com/report");
    let driver = test_driver();

    let failed = open(&driver, &*computer, "https://nowhere.example/").await;
    let Err(ToolError::Failed(why)) = failed else {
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
    let (_, computer) = FakeBrowser::on_computer();
    computer.on_exec(|_| ExecOutput {
        stdout: Vec::new(),
        stderr: b"Missing X server or $DISPLAY\n".to_vec(),
        status: ExitStatus::Code(1),
    });
    let driver = test_driver();
    let failed = open(&driver, &*computer, "https://example.com/").await;
    let Err(ToolError::Failed(why)) = failed else {
        panic!("started");
    };
    assert!(why.ends_with("Missing X server or $DISPLAY"), "{why}");

    computer.on_exec(|_| ExecOutput {
        stdout: Vec::new(),
        stderr: Vec::new(),
        status: ExitStatus::Code(127),
    });
    let failed = open(&driver, &*computer, "https://example.com/").await;
    let Err(ToolError::Failed(why)) = failed else {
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
    let profile = home.path().join(Driver::DIR).join("browser");
    let lock = profile.join("SingletonLock");
    fs::create_dir_all(&profile).unwrap();
    let browser = home.path().join("browser");
    fs::write(&browser, BROWSER).unwrap();
    fs::set_permissions(&browser, Permissions::from_mode(0o755)).unwrap();
    let start = || {
        let started = process::Command::new("sh")
            .args(["-c", Driver::START, "sh", Driver::DIR, "50"])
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

fn test_driver() -> Driver {
    Driver::new(Config {
        command: "test-browser".to_owned(),
        display: ":7".to_owned(),
        max_read: Config::MAX_READ,
    })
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
    computer: &dyn Computer,
    url: &str,
) -> Result<Loaded, ToolError> {
    let url = Url::parse(url).unwrap();
    let outcome = driver.open(computer, None, &url, &mut |_| ()).await?;
    match outcome.shown {
        Shown::Page { loaded, .. } => Ok(loaded),
        _ => panic!("No page"),
    }
}

async fn write(computer: &dyn Computer, path: &str, text: &str) {
    computer
        .write(Path::new(path), text.as_bytes())
        .await
        .unwrap();
}
