//! The fake homes' files, as a UI sees them.

use std::{sync::mpsc, thread};

use lexe_bot_core::session::MAX_FILE_LEN;
use tokio::time::Instant;

use super::*;
use crate::{
    copies::FileCache,
    files::{
        FileKind, FileSaveState, FileState, FileView, FolderState,
        HomeFilesView, Newer, TrashEntryView, TrashState,
    },
    markdown::MdBlock,
    view::FileShareView,
};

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
    let FolderState::Listed { entries, more, .. } = folder.state else {
        panic!("Not listed: {folder:?}");
    };
    let names = entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>();
    let expected = [
        ".cache",
        "archive",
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
    let FileState::Text { text, markdown, .. } = state else {
        panic!("Not text: {state:?}");
    };
    assert!(text.starts_with("country,contractors,currency\n"));
    let blocks = markdown.unwrap();
    assert!(
        matches!(&blocks[..], [MdBlock::Table { rows, .. }] if rows.len() == 4)
    );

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

/// An empty folder, a folder holding more than its listing sends, a link,
/// which the cloud home lists but doesn't open, and a folder that lists in
/// parts, which shows whole.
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
    let FolderState::Listed { entries, more, .. } = notes else {
        panic!("Not listed: {notes:?}");
    };
    let kinds = entries
        .iter()
        .map(|e| (e.name.as_str(), e.kind, e.size.is_some()))
        .collect::<Vec<_>>();
    let expected = [
        ("daily", FileKind::Dir, false),
        ("drafts", FileKind::Dir, false),
        ("locked", FileKind::Dir, false),
        ("call-notes.txt", FileKind::File, true),
        ("interview.txt", FileKind::File, true),
        ("latest", FileKind::Other, false),
        ("requests.txt", FileKind::File, true),
        ("summary.md", FileKind::File, true),
        ("windows.txt", FileKind::File, true),
    ];
    assert_eq!((kinds.as_slice(), more), (expected.as_slice(), false));
    let summary = entries.iter().find(|e| e.name == "summary.md").unwrap();
    assert_eq!(summary.size, Some(script::SUMMARY.len() as u64));

    let drafts = listing("notes/drafts").await;
    let empty = FolderState::Listed {
        entries: Vec::new(),
        more: false,
        read_only: false,
    };
    assert_eq!(drafts, empty);

    let daily = listing("notes/daily").await;
    let FolderState::Listed { entries, more, .. } = daily else {
        panic!("Not listed: {daily:?}");
    };
    assert_eq!((entries.len(), more), (2, true));

    let archive = listing("archive").await;
    let FolderState::Listed { entries, more, .. } = archive else {
        panic!("Not listed: {archive:?}");
    };
    let names = entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>();
    assert_eq!((names.len(), more), (1237, false));
    let first = ["2023", "2024", "2025", "scan-0001.pdf"];
    assert_eq!((&names[..4], names[1236]), (&first[..], "scan-1234.pdf"));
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

/// A machine home's files are the folders it shares: their list at the top,
/// which can't change, and beneath each, its files, as on a cloud home, but
/// unchanged in one shared to read only. What no shared folder holds is
/// refused.
#[tokio::test(start_paused = true)]
async fn a_machine_home_shows_its_shares() {
    // A scenario whose machine home is paired.
    let client = client(Scenario::SandboxInForce);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Work laptop")).await;
    ui.until("taking calls", |m| files(m, "Work laptop").changes_files)
        .await;
    let home = home_id(&ui.mirror, "Work laptop");
    let list = |path: &str| {
        let (home, path) = (home.clone(), path.to_owned());
        client.dispatch(Intent::ListFiles { home, path });
    };
    let shown = |ui: &Ui| {
        let folder = files(&ui.mirror, "Work laptop").folder.clone();
        let folder = folder.expect("A folder");
        let FolderState::Listed {
            entries, read_only, ..
        } = folder.state
        else {
            panic!("Not listed: {folder:?}");
        };
        let names = entries.into_iter().map(|e| e.name).collect::<Vec<_>>();
        (folder.share, read_only, names)
    };

    list("");
    ui.until("the shares", listed("Work laptop", "")).await;
    let names = vec!["~/lexebot".to_owned(), "~/Documents".to_owned()];
    assert_eq!(shown(&ui), (None, true, names));

    list("~/Documents/acme/");
    ui.until("acme", listed("Work laptop", "~/Documents/acme"))
        .await;
    let share = Some("~/Documents".to_owned());
    assert_eq!(shown(&ui), (share, true, vec!["brief.md".to_owned()]));

    list("~/lexebot");
    ui.until("its own", listed("Work laptop", "~/lexebot"))
        .await;
    let share = Some("~/lexebot".to_owned());
    let names = vec!["notes".to_owned(), "todo.md".to_owned()];
    assert_eq!(shown(&ui), (share, false, names));

    list("~/Downloads");
    ui.until("refused", listed("Work laptop", "~/Downloads"))
        .await;
    let folder = files(&ui.mirror, "Work laptop").folder.clone().unwrap();
    let why = "~/Downloads is not in a folder this computer shares.";
    let why = why.to_owned();
    assert_eq!(folder.state, FolderState::Failed { why });

    let path = "~/Documents/data.csv".to_owned();
    client.dispatch(Intent::ReadFile {
        home: home.clone(),
        path,
    });
    ui.until("the data", read("Work laptop", "~/Documents/data.csv"))
        .await;
    let file = files(&ui.mirror, "Work laptop").file.clone().unwrap();
    assert!(matches!(file.state, FileState::Text { .. }));
    // Known from the listing of "acme", in the same shared folder.
    assert!(!file.editable);

    let path = "~/lexebot/todo.md".to_owned();
    client.dispatch(Intent::ReadFile {
        home: home.clone(),
        path,
    });
    ui.until("the list", read("Work laptop", "~/lexebot/todo.md"))
        .await;
    let file = files(&ui.mirror, "Work laptop").file.clone().unwrap();
    assert!(file.editable);

    let path = |path: &str| path.to_owned();
    let made = client.make_folder(home.clone(), path("~/lexebot/drafts"));
    made.await.unwrap();
    let refused = |result: Result<(), ErrorView>| result.unwrap_err().message;
    let made = client.make_folder(home.clone(), path("~/Documents/new"));
    let read_only = "This computer shares this folder to read only, so \
                     nothing in the folder can be changed from here.";
    assert_eq!(refused(made.await), read_only);
    let made = client.make_folder(home.clone(), path("new"));
    let top = "The list of shared folders can't be changed from here.";
    assert_eq!(refused(made.await), top);
    let removed = client.remove_file(home, path("~/lexebot"), true);
    let share = "A shared folder can't be renamed or removed from here.";
    assert_eq!(refused(removed.await), share);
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

/// The cloud home has a Trash, which starts with a file and a folder: what
/// is in its home folder goes there, lists newest first, comes back where it
/// was under a free name, and is deleted for good, one or all. A machine
/// home has none, so a call to one fails at once.
#[tokio::test(start_paused = true)]
async fn the_cloud_home_has_a_trash() {
    // A scenario whose cloud home is awake.
    let client = client(Scenario::ConnectionsNone);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Cloud")).await;
    ui.until("taking calls", |m| files(m, "Cloud").changes_files)
        .await;
    assert!(files(&ui.mirror, "Cloud").has_trash);
    let home = home_id(&ui.mirror, "Cloud");
    let path = |path: &str| path.to_owned();
    let list = |path: &str| {
        let (home, path) = (home.clone(), path.to_owned());
        client.dispatch(Intent::ListFiles { home, path });
    };
    let trash = async |ui: &mut Ui| {
        let home = home.clone();
        client.dispatch(Intent::ListTrash { home });
        let loading = |m: &Mirror| {
            let trash = files(m, "Cloud").trash.as_ref();
            trash.map(|trash| matches!(trash, TrashState::Loading))
        };
        ui.until("the trash asked", |m| loading(m) == Some(true))
            .await;
        ui.until("the trash", |m| loading(m) == Some(false)).await;
        let trash = files(&ui.mirror, "Cloud").trash.clone().unwrap();
        let TrashState::Listed { entries } = trash else {
            panic!("Not listed: {trash:?}");
        };
        entries
    };
    let ids = |entries: &[TrashEntryView]| {
        entries.iter().map(|e| e.id.clone()).collect::<Vec<_>>()
    };

    // What is in the home folder goes to the Trash; elsewhere, for good.
    list("notes");
    ui.until("notes", listed("Cloud", "notes")).await;
    assert!(files(&ui.mirror, "Cloud").folder.as_ref().unwrap().trashes);
    list("/etc");
    ui.until("/etc", listed("Cloud", "/etc")).await;
    assert!(!files(&ui.mirror, "Cloud").folder.as_ref().unwrap().trashes);

    let seeded = trash(&mut ui).await;
    assert_eq!(ids(&seeded), ["ideas.md", "drafts-2025"]);
    assert_eq!(seeded[0].from, "notes");
    assert!(seeded[1].folder);
    assert!(seeded[0].deleted_at > seeded[1].deleted_at);

    let entry = client.trash_file(home.clone(), path("notes/summary.md"));
    let entry = entry.await.unwrap();
    assert_eq!(
        (entry.id.as_str(), entry.name.as_str(), entry.from.as_str()),
        ("summary.md", "summary.md", "notes")
    );
    assert!(!entry.folder && entry.deleted_at > seeded[0].deleted_at);
    let outside = client.trash_file(home.clone(), path("/etc/hosts")).await;
    let why = "Only what is in the home folder goes to the Trash.";
    assert_eq!(outside.unwrap_err().message, why);
    assert_eq!(ids(&trash(&mut ui).await)[0], "summary.md");

    // Undone, then back under a free name.
    let back = client.restore_trash(home.clone(), path("summary.md")).await;
    assert_eq!(back.unwrap(), "notes/summary.md");
    client
        .trash_file(home.clone(), path("notes/summary.md"))
        .await
        .unwrap();
    let new = client.write_file(
        home.clone(),
        path("notes/summary.md"),
        None,
        0,
        b"new".to_vec(),
        true,
        false,
    );
    new.await.unwrap();
    let back = client.restore_trash(home.clone(), path("summary.md")).await;
    assert_eq!(back.unwrap(), "notes/summary 2.md");
    let back = client
        .restore_trash(home.clone(), path("drafts-2025"))
        .await;
    assert_eq!(back.unwrap(), "drafts-2025");
    list("drafts-2025");
    ui.until("drafts", listed("Cloud", "drafts-2025")).await;

    // Deleted for good, one, then all.
    let gone = client.delete_trash(home.clone(), path("summary.md")).await;
    let why = "This file or folder isn't in the Trash.";
    assert_eq!(gone.unwrap_err().message, why);
    client
        .delete_trash(home.clone(), path("ideas.md"))
        .await
        .unwrap();
    client
        .trash_file(home.clone(), path("data.csv"))
        .await
        .unwrap();
    assert_eq!(ids(&trash(&mut ui).await), ["data.csv"]);
    client.empty_trash(home.clone()).await.unwrap();
    assert!(trash(&mut ui).await.is_empty());

    // A machine home has no Trash.
    let client = super::client(Scenario::SandboxInForce);
    let mut ui = Ui::new(&client);
    ui.until("the laptop", online("Work laptop")).await;
    ui.until("taking calls", |m| files(m, "Work laptop").changes_files)
        .await;
    assert!(!files(&ui.mirror, "Work laptop").has_trash);
    let laptop = home_id(&ui.mirror, "Work laptop");
    let trashed = client.trash_file(laptop, path("~/lexebot/todo.md")).await;
    assert_eq!(trashed.unwrap_err().message, "This computer has no Trash.");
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

    // A cancel runs on the calling thread, so one that never returns would
    // hang the test's runtime. Made from a thread of its own, it fails the
    // test instead.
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

/// Asleep, the home's files that this device has copies of open, its large
/// picture whole, and the others wait; the listing says which is which.
/// Signing out leaves no copy, but the setting stays.
#[tokio::test(start_paused = true)]
async fn opens_copies_while_asleep() {
    let client = client(Scenario::FilesAsleep);
    let mut ui = Ui::new(&client);
    ui.until("ready", ready).await;
    let home = home_id(&ui.mirror, "Cloud");
    let list = |path: &str| {
        let (home, path) = (home.clone(), path.to_owned());
        client.dispatch(Intent::ListFiles { home, path });
    };
    let read_file = |path: &str| {
        let (home, path) = (home.clone(), path.to_owned());
        client.dispatch(Intent::ReadFile { home, path });
    };
    let shown = |ui: &Ui| files(&ui.mirror, "Cloud").file.clone().unwrap();

    list("companies/acme");
    ui.until("acme", listed("Cloud", "companies/acme")).await;
    let folder = files(&ui.mirror, "Cloud").folder.clone().unwrap();
    assert!(folder.copy.is_some());
    let FolderState::Listed { entries, .. } = folder.state else {
        panic!("Not listed: {folder:?}");
    };
    let kept = entries.iter().filter(|e| e.kept).map(|e| e.name.as_str());
    assert_eq!(kept.collect::<Vec<_>>(), ["brief.md"]);

    read_file("companies/acme/brief.md");
    ui.until("the brief", read("Cloud", "companies/acme/brief.md"))
        .await;
    assert!(shown(&ui).copy.is_some());
    read_file("heatmap.svg");
    ui.until("the picture", read("Cloud", "heatmap.svg")).await;
    assert!(shown(&ui).copy.is_some());
    let path = "heatmap.svg".to_owned();
    let range = client.read_file_range(home.clone(), path, 0, 1 << 20).await;
    assert!(range.unwrap().data.starts_with(b"<svg "));

    read_file("data.csv");
    tokio::time::sleep(Duration::from_secs(60)).await;
    ui.drain();
    assert_eq!(shown(&ui).state, FileState::Loading);
    client.dispatch(Intent::Wake { home: home.clone() });
    ui.until("the data", read("Cloud", "data.csv")).await;
    assert_eq!(shown(&ui).copy, None);

    let size = FileCache::Mb500;
    client.dispatch(Intent::SetFileCache { size });
    client.dispatch(Intent::SignOut);
    ui.until("signed out", |m| {
        matches!(m.session, Some(SessionView::SignedOut { .. }))
    })
    .await;
    client.dispatch(Intent::SignIn {
        name: "1234 567 894".to_owned(),
        password: Secret::new("a long and unusual passphrase"),
    });
    ui.until("ready again", ready).await;
    let Some(SessionView::Ready { account }) = &ui.mirror.session else {
        unreachable!("Just ready");
    };
    assert_eq!(account.file_cache, size);
    ui.until("the home", |m| m.homes.iter().any(|h| h.name == "Cloud"))
        .await;
}

/// An open file that changes says so, and shows the change once asked; one
/// that is deleted says that.
#[tokio::test(start_paused = true)]
async fn says_that_an_open_file_changed() {
    let client = client(Scenario::FilesChange);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Cloud")).await;
    let home = home_id(&ui.mirror, "Cloud");
    let read_file = |path: &str| {
        let (home, path) = (home.clone(), path.to_owned());
        client.dispatch(Intent::ReadFile { home, path });
    };
    let newer = |newer: Option<Newer>| {
        move |m: &Mirror| {
            let file = files(m, "Cloud").file.as_ref();
            file.is_some_and(|file| file.newer == newer)
        }
    };
    let text = |ui: &Ui| match files(&ui.mirror, "Cloud").file.clone() {
        Some(FileView {
            state: FileState::Text { text, .. },
            ..
        }) => text,
        file => panic!("Not text: {file:?}"),
    };

    read_file("notes/summary.md");
    ui.until("the summary", read("Cloud", "notes/summary.md"))
        .await;
    let before = text(&ui);
    ui.until("changed", newer(Some(Newer::Changed))).await;
    assert_eq!(text(&ui), before);
    read_file("notes/summary.md");
    ui.until("the change", |m| {
        read("Cloud", "notes/summary.md")(m) && newer(None)(m)
    })
    .await;
    let after = text(&ui);
    assert!(after.starts_with(&before) && after.len() > before.len());

    read_file("data.csv");
    ui.until("the data", read("Cloud", "data.csv")).await;
    assert!(files(&ui.mirror, "Cloud").file.as_ref().unwrap().editable);
    ui.until("gone", newer(Some(Newer::Gone))).await;
}

/// The text and version of `name`'s file, and how its save goes.
fn edited(
    mirror: &Mirror,
    name: &str,
) -> (String, String, Option<FileSaveState>) {
    match files(mirror, name).file.clone() {
        Some(FileView {
            state: FileState::Text { text, .. },
            version: Some(version),
            save,
            ..
        }) => (text, version, save),
        file => panic!("Not text: {file:?}"),
    }
}

/// A file saved shows what was saved, and never as changed by another, on
/// either home, with copies kept and without. A later read finds it.
#[tokio::test(start_paused = true)]
async fn a_save_lands() {
    for (scenario, name, path, cache) in [
        (
            Scenario::ConnectionsNone,
            "Cloud",
            "notes/summary.md",
            FileCache::Mb100,
        ),
        (
            Scenario::ConnectionsNone,
            "Cloud",
            "notes/summary.md",
            FileCache::Off,
        ),
        (
            Scenario::SandboxInForce,
            "Work laptop",
            "~/lexebot/todo.md",
            FileCache::Mb100,
        ),
    ] {
        let client = client(scenario);
        let mut ui = Ui::new(&client);
        ui.until("online", online(name)).await;
        ui.until("taking calls", |m| files(m, name).changes_files)
            .await;
        client.dispatch(Intent::SetFileCache { size: cache });
        let home = home_id(&ui.mirror, name);
        let read_file = || {
            let (home, path) = (home.clone(), path.to_owned());
            client.dispatch(Intent::ReadFile { home, path });
        };
        read_file();
        ui.until("the file", read(name, path)).await;
        let (_, base, _) = edited(&ui.mirror, name);

        let text = "# Saved\n".to_owned();
        client.dispatch(Intent::SaveFile {
            home: home.clone(),
            path: path.to_owned(),
            text: text.clone(),
            base: base.clone(),
        });
        ui.until("saved", |m| {
            let (shown, version, save) = edited(m, name);
            shown == text && version != base && save.is_none()
        })
        .await;
        // The home says what changed of the files it watches right after
        // each answer, so before the next.
        let (folder, _) = path.rsplit_once('/').unwrap();
        for path in [folder, "", folder] {
            let (home, asked) = (home.clone(), path.to_owned());
            client.dispatch(Intent::ListFiles { home, path: asked });
            ui.until("a folder", listed(name, path)).await;
        }
        let newer = files(&ui.mirror, name).file.as_ref().unwrap().newer;
        assert_eq!(newer, None, "{name} {cache:?}");

        client.dispatch(Intent::CloseFile { home: home.clone() });
        ui.until("closed", |m| files(m, name).file.is_none()).await;
        read_file();
        ui.until("read again", read(name, path)).await;
        assert_eq!(edited(&ui.mirror, name).0, text);
    }
}

/// A file that changed since it was opened refuses a save, and its text
/// stays; read again, it takes the save.
#[tokio::test(start_paused = true)]
async fn a_changed_file_refuses_a_save() {
    let client = client(Scenario::FilesChange);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Cloud")).await;
    let home = home_id(&ui.mirror, "Cloud");
    let path = "notes/call-notes.txt";
    let read_file = || {
        let (home, path) = (home.clone(), path.to_owned());
        client.dispatch(Intent::ReadFile { home, path });
    };
    let save = |base: String| {
        client.dispatch(Intent::SaveFile {
            home: home.clone(),
            path: path.to_owned(),
            text: "Mine\n".to_owned(),
            base,
        });
    };
    let newer = |m: &Mirror| {
        let file = files(m, "Cloud").file.as_ref();
        file.is_some_and(|file| file.newer.is_some())
    };

    read_file();
    ui.until("the notes", read("Cloud", path)).await;
    let (before, base, _) = edited(&ui.mirror, "Cloud");
    ui.until("changed", newer).await;
    save(base.clone());
    ui.until("refused", |m| {
        edited(m, "Cloud").2 == Some(FileSaveState::Changed)
    })
    .await;
    let (text, version, _) = edited(&ui.mirror, "Cloud");
    assert_eq!((text, version), (before, base.clone()));

    read_file();
    ui.until("the change", |m| read("Cloud", path)(m) && !newer(m))
        .await;
    let (text, version, save_shown) = edited(&ui.mirror, "Cloud");
    assert!(text.ends_with("Added after you opened this file.\n"));
    assert_eq!(save_shown, None);
    assert_ne!(version, base);
    save(version);
    ui.until("saved", |m| edited(m, "Cloud").0 == "Mine\n")
        .await;
}

/// A save shows for a while before it lands, or before its home refuses it,
/// as it does one in a folder that the agent may not change. A text of more
/// than half the most that a save takes may be edited too.
#[tokio::test(start_paused = true)]
async fn a_save_takes_a_while() {
    let client = client(Scenario::ConnectionsNone);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Cloud")).await;
    let home = home_id(&ui.mirror, "Cloud");
    let locked = "This computer doesn't give lexe.bot permission to change \
                  this folder.";
    for (path, refusal) in [
        ("notes/call-notes.txt", None),
        ("notes/requests.txt", None),
        ("notes/locked/rates.txt", Some(locked)),
    ] {
        client.dispatch(Intent::ReadFile {
            home: home.clone(),
            path: path.to_owned(),
        });
        ui.until("the file", read("Cloud", path)).await;
        assert!(files(&ui.mirror, "Cloud").file.as_ref().unwrap().editable);
        let (before, base, _) = edited(&ui.mirror, "Cloud");

        let asked = Instant::now();
        client.dispatch(Intent::SaveFile {
            home: home.clone(),
            path: path.to_owned(),
            text: "Mine\n".to_owned(),
            base,
        });
        let saving = Some(FileSaveState::Saving { waking: false });
        ui.until("saving", |m| edited(m, "Cloud").2 == saving).await;
        ui.until("answered", |m| edited(m, "Cloud").2 != saving)
            .await;
        assert!(asked.elapsed() >= Ctx::SAVED_AFTER);
        let (text, _, save) = edited(&ui.mirror, "Cloud");
        let failed = refusal.map(|why| FileSaveState::Failed {
            why: why.to_owned(),
        });
        assert_eq!(save, failed);
        let shown = if refusal.is_some() { &before } else { "Mine\n" };
        assert_eq!(text, shown);
    }
}

/// The cloud home falls asleep a while after a file opens, which then shows
/// from this device's copy. A save wakes it, says so, and lands, and the home
/// stays awake.
#[tokio::test(start_paused = true)]
async fn a_save_wakes_a_home_that_fell_asleep() {
    let client = client(Scenario::FilesFallAsleep);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Cloud")).await;
    let home = home_id(&ui.mirror, "Cloud");
    let path = "notes/call-notes.txt";
    let read_file = || {
        let (home, path) = (home.clone(), path.to_owned());
        client.dispatch(Intent::ReadFile { home, path });
    };
    let asleep = |m: &Mirror| {
        let home = m.homes.iter().find(|home| home.name == "Cloud");
        home.unwrap().state == HomeState::Asleep
    };

    read_file();
    ui.until("the notes", read("Cloud", path)).await;
    let (before, base, _) = edited(&ui.mirror, "Cloud");
    ui.until("asleep", asleep).await;
    let file = files(&ui.mirror, "Cloud").file.as_ref().unwrap();
    assert!(file.editable && file.copy.is_some());
    assert_eq!(edited(&ui.mirror, "Cloud").0, before);

    let asked = Instant::now();
    client.dispatch(Intent::SaveFile {
        home: home.clone(),
        path: path.to_owned(),
        text: "Mine\n".to_owned(),
        base,
    });
    let saving = |waking| {
        let saving = Some(FileSaveState::Saving { waking });
        move |m: &Mirror| edited(m, "Cloud").2 == saving
    };
    ui.until("waking", saving(true)).await;
    ui.until("awake", saving(false)).await;
    let woke = asked.elapsed();
    let visible = Duration::from_secs(2)..Duration::from_secs(3);
    assert!(visible.contains(&woke), "{woke:?}");
    ui.until("saved", |m| {
        let (text, _, save) = edited(m, "Cloud");
        text == "Mine\n" && save.is_none()
    })
    .await;

    // The file opened again doesn't have it sleep again.
    read_file();
    tokio::time::sleep(Duration::from_secs(60)).await;
    ui.drain();
    assert!(online("Cloud")(&ui.mirror));
    let file = files(&ui.mirror, "Cloud").file.as_ref().unwrap();
    assert_eq!((file.newer, file.copy.is_some()), (None, false));
    assert_eq!(edited(&ui.mirror, "Cloud").0, "Mine\n");
}

/// A home with an update to restart into doesn't check a save's base, so its
/// files can't be edited, though they change otherwise.
#[tokio::test(start_paused = true)]
async fn an_older_home_has_no_editable_files() {
    let client = client(Scenario::UpdateReady);
    let mut ui = Ui::new(&client);
    ui.until("online", online("Work laptop")).await;
    ui.until("taking calls", |m| files(m, "Work laptop").changes_files)
        .await;
    let home = home_id(&ui.mirror, "Work laptop");
    let path = "~/lexebot".to_owned();
    client.dispatch(Intent::ListFiles {
        home: home.clone(),
        path,
    });
    ui.until("its own", listed("Work laptop", "~/lexebot"))
        .await;
    let path = "~/lexebot/todo.md".to_owned();
    client.dispatch(Intent::ReadFile { home, path });
    ui.until("the list", read("Work laptop", "~/lexebot/todo.md"))
        .await;
    let file = files(&ui.mirror, "Work laptop").file.as_ref().unwrap();
    assert!(file.version.is_some() && !file.editable);
}

#[tokio::test(start_paused = true)]
async fn shared_links_wait_for_their_creator() {
    let (client, mut ui) = started(Scenario::SharedLinks).await;
    ui.until("the shareable home and both copies", |m| {
        m.homes.iter().any(|h| h.shares_files)
            && account(m).is_some_and(|a| a.shares.len() == 2)
    })
    .await;
    let home = home_id(&ui.mirror, "Cloud");
    let laptop = home_id(&ui.mirror, "Work laptop");
    let copies = &account(&ui.mirror).unwrap().shares;
    assert!(copies[0].source.is_some());
    assert_eq!(copies[1].home, laptop);
    assert!(copies[1].source.is_none());
    let offline = copies[1].clone();
    client.dispatch(Intent::StopShare {
        id: offline.id.clone(),
        revision: offline.revision,
    });

    let share = |path: &str| Intent::ShareFile {
        home: home.clone(),
        path: path.to_owned(),
    };
    let file =
        |m: &Mirror| m.homes.iter().find(|h| h.id == home)?.file_share.clone();
    client.dispatch(share("notes/summary.md"));
    ui.until("sharing", |m| {
        matches!(file(m), Some(FileShareView::Sharing { .. }))
    })
    .await;
    ui.until("the new Files copy", |m| {
        let Some(FileShareView::Shared { path, id }) = file(m) else {
            return false;
        };
        let copies = &account(m).unwrap().shares;
        path == "notes/summary.md" && copies.len() == 3 && copies[0].id == id
    })
    .await;
    let new = account(&ui.mirror).unwrap().shares[0].clone();
    assert_eq!(new.home, home);
    assert_eq!(new.file_name, "summary.md");
    assert!(new.source.is_none());
    client.dispatch(Intent::StopShare {
        id: new.id.clone(),
        revision: new.revision,
    });
    ui.until("stopping", |m| account(m).unwrap().shares[0].stopping)
        .await;
    ui.until("the stopped copy gone", |m| {
        account(m).unwrap().shares.iter().all(|s| s.id != new.id)
    })
    .await;

    client.dispatch(share("server.log"));
    ui.until("the failed share", |m| {
        matches!(file(m), Some(FileShareView::Failed { path, why })
            if path == "server.log"
            && why == "The copy was not shared. The file could not be read.")
    })
    .await;
    let copies = &account(&ui.mirror).unwrap().shares;
    assert_eq!(copies.len(), 2);
    let waiting = copies.iter().find(|s| s.id == offline.id).unwrap();
    assert!(waiting.stopping);
    assert_eq!(
        waiting.stop_notice.as_deref(),
        Some(
            "This link stays live until the computer that shared it is \
              back and stops sharing."
        )
    );
}

#[tokio::test(start_paused = true)]
async fn approving_a_second_share_keeps_both_calls_links() {
    let (client, mut ui) = started(Scenario::SharedLinks).await;
    let first =
        |m: &Mirror| account(m)?.shares.iter().find_map(|s| s.source.clone());
    ui.until("the first call's link", |m| first(m).is_some())
        .await;
    let first = first(&ui.mirror).unwrap();
    client.dispatch(Intent::OpenChat {
        chat: Some(first.chat.clone()),
    });
    let asked = |m: &Mirror| {
        m.blocks.iter().find_map(|b| match &b.content {
            BlockContent::Approval {
                call,
                state: ApprovalState::Asked { .. },
                ..
            } => Some(call.clone()),
            _ => None,
        })
    };
    ui.until("the second question", |m| asked(m).is_some())
        .await;
    let call = asked(&ui.mirror).unwrap();
    assert_ne!(first.call, call);
    client.dispatch(Intent::Approve {
        chat: first.chat.clone(),
        call: call.clone(),
        allow: true,
    });
    ui.until("the second share's turn to end", |m| {
        m.chat.as_ref().is_some_and(|c| c.run == RunView::Idle)
            && account(m).is_some_and(|a| a.shares.len() == 3)
    })
    .await;
    let copies = &account(&ui.mirror).unwrap().shares;
    let second = copies[0].source.as_ref().unwrap();
    assert_eq!(second.chat, first.chat);
    assert_eq!(second.call, call);
    assert_eq!(copies[1].source.as_ref(), Some(&first));
}
