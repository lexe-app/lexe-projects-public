//! The fake homes' files, as a UI sees them.

use std::{sync::mpsc, thread};

use lexe_bot_core::session::MAX_FILE_LEN;

use super::*;
use crate::files::{FileKind, FileState, FolderState, HomeFilesView};

/// The files that `name`'s view shows.
fn files<'a>(mirror: &'a Mirror, name: &str) -> &'a HomeFilesView {
    let home = mirror.homes.iter().find(|home| home.name == name);
    &home.expect("The home").files
}

fn online(name: &str) -> impl Fn(&Mirror) -> bool {
    move |mirror| {
        let home = mirror.homes.iter().find(|home| home.name == name);
        matches!(home.map(|h| &h.state), Some(HomeState::Online { .. }))
    }
}

fn home_id(mirror: &Mirror, name: &str) -> String {
    let home = mirror.homes.iter().find(|home| home.name == name);
    home.expect("The home").id.clone()
}

/// Whether `name`'s folder at `path`, as its home resolves it, has loaded.
fn listed<'a>(name: &'a str, path: &'a str) -> impl Fn(&Mirror) -> bool + 'a {
    move |mirror| {
        let folder = files(mirror, name).folder.as_ref();
        folder.is_some_and(|f| {
            f.path == path && !matches!(f.state, FolderState::Loading)
        })
    }
}

/// Whether `name`'s file at `path` has loaded.
fn read<'a>(name: &'a str, path: &'a str) -> impl Fn(&Mirror) -> bool + 'a {
    move |mirror| {
        let file = files(mirror, name).file.as_ref();
        file.is_some_and(|f| {
            f.path == path && !matches!(f.state, FileState::Loading)
        })
    }
}

/// The cloud home's folders, and each kind of file it shows.
#[tokio::test(start_paused = true)]
async fn lists_and_reads_the_cloud_homes_files() {
    // A scenario whose cloud home is awake.
    let client = client(Scenario::ConnectionsNone);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Cloud")).await;
    let home = home_id(&ui.mirror, "Cloud");
    let list = |path: &str| {
        let (home, path) = (home.clone(), path.to_owned());
        client.dispatch(Intent::ListFiles { home, path });
    };
    let read_file = |path: &str| {
        let (home, path) = (home.clone(), path.to_owned());
        client.dispatch(Intent::ReadFile { home, path });
    };

    list("");
    ui.until("the top folder", listed("Cloud", "")).await;
    let folder = files(&ui.mirror, "Cloud").folder.clone().unwrap();
    let FolderState::Listed { entries, more } = folder.state else {
        panic!("Not listed: {folder:?}");
    };
    let names = entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>();
    let expected = [
        ".cache",
        "companies",
        "lost+found",
        "notes",
        "private",
        ".bash_history",
        "archive.zip",
        "data.csv",
        "heatmap.svg",
        "logo.png",
        "recording.wav",
        "server.log",
    ];
    assert_eq!((names.as_slice(), more), (expected.as_slice(), false));
    let hidden = entries.iter().filter(|e| e.hidden).map(|e| e.name.as_str());
    let expected = [".cache", "lost+found", ".bash_history"];
    assert!(hidden.eq(expected));

    list("~/companies/acme/");
    ui.until("acme", listed("Cloud", "companies/acme")).await;
    let folder = files(&ui.mirror, "Cloud").folder.clone().unwrap();
    assert_eq!(folder.path, "companies/acme");
    let FolderState::Listed { entries, .. } = folder.state else {
        panic!("Not listed: {folder:?}");
    };
    assert_eq!(entries.len(), 4);

    list("private");
    ui.until("a refusal", listed("Cloud", "private")).await;
    let folder = files(&ui.mirror, "Cloud").folder.clone().unwrap();
    assert!(matches!(folder.state, FolderState::Failed { .. }));

    read_file("companies/acme/brief.md");
    ui.until("the brief", read("Cloud", "companies/acme/brief.md"))
        .await;
    let file = files(&ui.mirror, "Cloud").file.clone().unwrap();
    assert_eq!(file.name, "brief.md");
    let FileState::Text { text, markdown, .. } = file.state else {
        panic!("Not text: {file:?}");
    };
    assert!(text.starts_with("# Acme Robotics"));
    assert!(markdown.is_some_and(|blocks| blocks.len() > 5));

    read_file("data.csv");
    ui.until("the data", read("Cloud", "data.csv")).await;
    let state = files(&ui.mirror, "Cloud").file.clone().unwrap().state;
    assert!(matches!(state, FileState::Text { markdown: None, .. }));

    read_file("logo.png");
    ui.until("the logo", read("Cloud", "logo.png")).await;
    let state = files(&ui.mirror, "Cloud").file.clone().unwrap().state;
    assert!(matches!(state, FileState::Binary { size: 180, .. }));

    read_file("recording.wav");
    ui.until("the recording", read("Cloud", "recording.wav"))
        .await;
    let state = files(&ui.mirror, "Cloud").file.clone().unwrap().state;
    assert!(matches!(state, FileState::TooLarge { .. }));

    client.dispatch(Intent::CloseFile { home: home.clone() });
    ui.until("closed", |m| files(m, "Cloud").file.is_none())
        .await;
}

/// An empty folder, a folder holding more than its listing sends, and a
/// link, which the cloud home lists but doesn't open.
#[tokio::test(start_paused = true)]
async fn lists_the_odd_cases() {
    // A scenario whose cloud home is awake.
    let client = client(Scenario::ConnectionsNone);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Cloud")).await;
    let home = home_id(&ui.mirror, "Cloud");

    let mut listing = async |path: &str| {
        let (home, asked) = (home.clone(), path.to_owned());
        client.dispatch(Intent::ListFiles { home, path: asked });
        ui.until(path, listed("Cloud", path)).await;
        files(&ui.mirror, "Cloud").folder.clone().unwrap().state
    };

    let notes = listing("notes").await;
    let FolderState::Listed { entries, more } = notes else {
        panic!("Not listed: {notes:?}");
    };
    let kinds = entries
        .iter()
        .map(|e| (e.name.as_str(), e.kind, e.size))
        .collect::<Vec<_>>();
    let expected = [
        ("daily", FileKind::Dir, None),
        ("drafts", FileKind::Dir, None),
        ("latest", FileKind::Other, None),
        (
            "summary.md",
            FileKind::File,
            Some(script::SUMMARY.len() as u64),
        ),
    ];
    assert_eq!((kinds.as_slice(), more), (expected.as_slice(), false));

    let drafts = listing("notes/drafts").await;
    let empty = FolderState::Listed {
        entries: Vec::new(),
        more: false,
    };
    assert_eq!(drafts, empty);

    let daily = listing("notes/daily").await;
    let FolderState::Listed { entries, more } = daily else {
        panic!("Not listed: {daily:?}");
    };
    assert_eq!((entries.len(), more), (2, true));
}

/// A folder asked of a home asleep loads once it wakes, and wakes nothing.
#[tokio::test(start_paused = true)]
async fn lists_once_the_home_wakes() {
    let client = client(Scenario::SignedIn);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let home = home_id(&ui.mirror, "Cloud");
    let path = String::new();
    client.dispatch(Intent::ListFiles {
        home: home.clone(),
        path,
    });
    tokio::time::sleep(Duration::from_secs(60)).await;
    ui.drain();
    let cloud = ui.mirror.homes.iter().find(|h| h.name == "Cloud").unwrap();
    assert_eq!(cloud.state, HomeState::Asleep);
    let folder = cloud.files.folder.as_ref().unwrap();
    assert!(matches!(folder.state, FolderState::Loading));

    client.dispatch(Intent::Wake { home });
    ui.until("listed", listed("Cloud", "")).await;
    let folder = files(&ui.mirror, "Cloud").folder.clone().unwrap();
    assert!(matches!(folder.state, FolderState::Listed { .. }));
}

/// A machine home shows no files yet, and changes none.
#[tokio::test(start_paused = true)]
async fn a_machine_home_shows_none() {
    // A scenario whose machine home is paired.
    let client = client(Scenario::SandboxInForce);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Work laptop")).await;
    let home = home_id(&ui.mirror, "Work laptop");
    let path = String::new();
    client.dispatch(Intent::ListFiles {
        home: home.clone(),
        path,
    });
    ui.until("refused", listed("Work laptop", "")).await;
    let folder = files(&ui.mirror, "Work laptop").folder.clone().unwrap();
    let why = "Files aren't available on this computer yet.".to_owned();
    assert_eq!(folder.state, FolderState::Failed { why: why.clone() });

    let path = "notes".to_owned();
    let refused = client.make_folder(home, path).await.unwrap_err();
    assert_eq!(refused.message, why);
}

/// The cloud home's tree takes the calls: a file read by ranges, the log
/// growing as it is read, an upload in pieces, a folder made, a rename and a
/// removal, each listed after.
#[tokio::test(start_paused = true)]
async fn the_cloud_home_takes_calls() {
    // A scenario whose cloud home is awake.
    let client = client(Scenario::ConnectionsNone);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Cloud")).await;
    ui.until("taking calls", |m| files(m, "Cloud").changes_files)
        .await;
    let home = home_id(&ui.mirror, "Cloud");

    let range = |path: &str, offset| {
        client.read_file_range(home.clone(), path.to_owned(), offset, 1 << 20)
    };
    let first = range("recording.wav", 0).await.unwrap();
    assert_eq!((first.size, first.data.len()), (3_481_600, 1 << 20));
    let last = range("recording.wav", 3 << 20).await.unwrap();
    assert_eq!(last.data.len(), 3_481_600 - (3 << 20));
    let log = range("server.log", 0).await.unwrap();
    let grown = range("server.log", 1 << 20).await.unwrap();
    assert!(grown.size > log.size, "{} {}", grown.size, log.size);
    let svg = range("heatmap.svg", 0).await.unwrap();
    assert!(svg.size > MAX_FILE_LEN);
    assert!(svg.data.starts_with(b"<svg "));

    let write = |path: &str, upload, offset, data: &[u8], last| {
        let (home, path) = (home.clone(), path.to_owned());
        client.write_file(
            home,
            path,
            upload,
            offset,
            data.to_vec(),
            last,
            false,
        )
    };
    let first = write("notes/new.txt", None, 0, b"Hello, ", false)
        .await
        .unwrap();
    let upload = Some(first.upload);
    write("notes/new.txt", upload, 7, b"world", true)
        .await
        .unwrap();
    let error = write("notes/new.txt", None, 0, b"Again", true)
        .await
        .unwrap_err();
    assert_eq!(error.message, "new.txt is already there.");

    let call = |result: Result<(), ErrorView>| result.unwrap();
    let path = |path: &str| path.to_owned();
    call(client.make_folder(home.clone(), path("notes/2027")).await);
    let moved = (path("notes/new.txt"), path("notes/2027/hello.txt"));
    call(client.rename_file(home.clone(), moved.0, moved.1).await);
    call(
        client
            .remove_file(home.clone(), path("notes/drafts"), false)
            .await,
    );

    client.dispatch(Intent::ListFiles {
        home: home.clone(),
        path: path("notes/2027"),
    });
    ui.until("the new folder", listed("Cloud", "notes/2027"))
        .await;
    let folder = files(&ui.mirror, "Cloud").folder.clone().unwrap();
    let FolderState::Listed { entries, .. } = folder.state else {
        panic!("Not listed: {folder:?}");
    };
    assert_eq!(entries[0].name, "hello.txt");
    assert_eq!(entries[0].size, Some(12));
}

/// A cancelled upload is gone at once, so a piece after the cancel breaks off.
#[tokio::test(start_paused = true)]
async fn cancels_an_upload() {
    // A scenario whose cloud home is awake.
    let client = client(Scenario::ConnectionsNone);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Cloud")).await;
    ui.until("taking calls", |m| files(m, "Cloud").changes_files)
        .await;
    let home = home_id(&ui.mirror, "Cloud");
    let write = |upload, offset, data: &[u8], last| {
        let (home, path) = (home.clone(), "notes/new.txt".to_owned());
        client.write_file(
            home,
            path,
            upload,
            offset,
            data.to_vec(),
            last,
            false,
        )
    };
    let first = write(None, 0, b"Hello, ", false).await.unwrap();

    // The fake answers a cancel on the calling thread, so a cancel that
    // never returns would hang the test's runtime. Made from a thread of its
    // own, it fails the test instead.
    let (cancelled, done) = mpsc::channel();
    let (canceller, at) = (client.clone(), home.clone());
    let upload = first.upload.clone();
    thread::spawn(move || {
        canceller.cancel_upload(at, upload);
        let _ = cancelled.send(());
    });
    done.recv_timeout(Duration::from_secs(60))
        .expect("The cancel returns");

    let upload = Some(first.upload);
    let error = write(upload, 7, b"world", true).await.unwrap_err();
    assert_eq!(error.message, "This upload broke off. Try again.");
}
