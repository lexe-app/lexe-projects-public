//! The Trash: a client moves what is in the cloud home's home folder to the
//! freedesktop.org Trash there, which the desktop's file manager shares,
//! lists it, puts it back and deletes it for good; as the home starts, it
//! deletes for good what has been there too long.

use std::{path::Path, time::Instant};

use jiff::{SignedDuration, Timestamp, tz::TimeZone};
use lexe_bot_core::{
    log::HomeKind,
    session::{
        FileChangedOutcome, FileTrashedOutcome, TRASH_DAYS, ToClient, ToHome,
        TrashEntry, TrashListedOutcome, TrashRestoredOutcome,
    },
};

use super::{
    files::{dir, failed, file, listed, sharing, write},
    sessions::RelayClient,
    *,
};
use crate::{mark::Marks, time};

impl RelayClient {
    /// Moves `path` to the Trash as request `request`.
    async fn trash(&mut self, request: u64, path: &str) -> FileTrashedOutcome {
        let path = path.to_owned();
        self.send(ToHome::TrashFile { request, path }).await;
        self.message(|message| match message {
            ToClient::FileTrashed {
                request: r,
                outcome,
            } if *r == request => Some(outcome.clone()),
            _ => None,
        })
        .await
    }

    /// Moves `path` to the Trash as request `request`, which must work.
    async fn trashed(&mut self, request: u64, path: &str) -> TrashEntry {
        match self.trash(request, path).await {
            FileTrashedOutcome::Done { entry } => entry,
            outcome => panic!("Not trashed: {outcome:?}"),
        }
    }

    /// Lists the Trash as request `request`.
    async fn list_trash(&mut self, request: u64) -> TrashListedOutcome {
        self.send(ToHome::ListTrash { request }).await;
        self.message(|message| match message {
            ToClient::TrashListed {
                request: r,
                outcome,
            } if *r == request => Some(outcome.clone()),
            _ => None,
        })
        .await
    }

    /// The ids of what is in the Trash, newest first, as request `request`.
    async fn trash_ids(&mut self, request: u64) -> Vec<String> {
        match self.list_trash(request).await {
            TrashListedOutcome::Listed { entries } =>
                entries.into_iter().map(|entry| entry.id).collect(),
            outcome => panic!("Not listed: {outcome:?}"),
        }
    }

    /// Puts entry `id` back as request `request`.
    async fn restore(
        &mut self,
        request: u64,
        id: &str,
    ) -> TrashRestoredOutcome {
        let id = id.to_owned();
        self.send(ToHome::RestoreTrash { request, id }).await;
        self.message(|message| match message {
            ToClient::TrashRestored {
                request: r,
                outcome,
            } if *r == request => Some(outcome.clone()),
            _ => None,
        })
        .await
    }

    /// Deletes entry `id` for good, or with no `id` all in the Trash, as
    /// request `request`.
    async fn delete_trash(
        &mut self,
        request: u64,
        id: Option<&str>,
    ) -> FileChangedOutcome {
        let id = id.map(str::to_owned);
        self.change(request, ToHome::DeleteTrash { request, id })
            .await
    }
}

/// The Trash, in the home folder.
const TRASH: &str = ".local/share/Trash";

fn restored(path: &str) -> TrashRestoredOutcome {
    TrashRestoredOutcome::Done {
        path: path.to_owned(),
    }
}

fn not_restored(why: &str) -> TrashRestoredOutcome {
    TrashRestoredOutcome::Failed {
        why: why.to_owned(),
    }
}

fn not_trashed(why: &str) -> FileTrashedOutcome {
    FileTrashedOutcome::Failed {
        why: why.to_owned(),
    }
}

/// An info as the desktop's file manager writes one, of an item that was
/// at `path` and trashed `days` ago.
fn info(path: &str, days: i64) -> String {
    let deleted = Timestamp::now() - SignedDuration::from_hours(24 * days);
    let deleted = deleted.to_zoned(TimeZone::UTC);
    let deleted = deleted.strftime("%Y-%m-%dT%H:%M:%S");
    format!("[Trash Info]\nPath={path}\nDeletionDate={deleted}\n")
}

/// Puts `id` in the world's Trash with `info`, as the desktop's file
/// manager does.
async fn trashed_by_desktop(world: &World, id: &str, info: &str) {
    let file = format!("{TRASH}/files/{id}");
    let info_path = format!("{TRASH}/info/{id}.trashinfo");
    write(world, &[(&file, b"x"), (&info_path, info.as_bytes())]).await;
}

/// Whether `path` is on the world's computer.
async fn there(world: &World, path: &str) -> bool {
    world.computer.stat(Path::new(path)).await.is_ok()
}

/// A client moves a file and a folder to the Trash, each under its own
/// name; its info says where it was, percent-encoded, and when, and the
/// Trash lists it so, newest first. Each is a person's act, which puts the
/// home in use, and the status says the home has a Trash.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_moves_files_to_the_trash() {
    let world = World::new(HomeKind::Cloud).await;
    write(
        &world,
        &[
            ("Notes été/ça va #1.md", b"hi"),
            ("projects/site/index.html", b"<p>"),
            ("keep.md", b"keep"),
        ],
    )
    .await;
    let older = info("/home/agent/old.md", 2);
    trashed_by_desktop(&world, "old.md", &older).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let has_trash = client
        .message(|message| match message {
            ToClient::Status { has_trash, .. } => Some(*has_trash),
            _ => None,
        })
        .await;
    assert!(has_trash);
    assert!(!running.home.in_use.at(Instant::now()));

    let before = time::now_secs();
    let entry = client.trashed(1, "Notes été/ça va #1.md").await;
    assert!(running.home.in_use.at(Instant::now()));
    let deleted = entry.deleted;
    assert!((before..=time::now_secs()).contains(&deleted), "{deleted}");
    let expected = TrashEntry {
        id: "ça va #1.md".to_owned(),
        name: "ça va #1.md".to_owned(),
        from: "Notes été".to_owned(),
        deleted,
        folder: false,
    };
    assert_eq!(entry, expected);
    let kept = world
        .computer
        .read(Path::new(&format!("{TRASH}/files/ça va #1.md")), None)
        .await;
    assert_eq!(kept.unwrap().data, b"hi");
    let text = world
        .computer
        .read(
            Path::new(&format!("{TRASH}/info/ça va #1.md.trashinfo")),
            None,
        )
        .await
        .unwrap()
        .data;
    let text = String::from_utf8(text).unwrap();
    let path = "/home/agent/Notes%20%C3%A9t%C3%A9/%C3%A7a%20va%20%231.md";
    assert!(text.starts_with(&format!("[Trash Info]\nPath={path}\n")));
    assert!(text.contains("\nDeletionDate=20"), "{text}");

    let folder = client.trashed(2, "projects").await;
    assert!(folder.folder);
    assert_eq!(
        (folder.from.as_str(), folder.name.as_str()),
        ("", "projects")
    );
    let top = listed("", vec![dir(".local"), file("keep.md", 4)]);
    assert_eq!(client.list(3, "").await, top);

    // The item trashed first and the folder were trashed in one second or
    // in two, so their order is by id or by time.
    let TrashListedOutcome::Listed { entries } = client.list_trash(4).await
    else {
        panic!("Not listed");
    };
    assert_eq!(entries.len(), 3);
    assert!(entries.contains(&entry), "{entries:?}");
    assert!(entries.contains(&folder), "{entries:?}");
    let old = &entries[2];
    assert_eq!((old.id.as_str(), old.from.as_str()), ("old.md", ""));
    running.stop().await;
}

/// What can't go to the Trash: the home folder, the home's own folder, the
/// Trash, what holds it or is in it, what is outside the home folder, and
/// what isn't there. Nothing moves.
#[tokio::test(flavor = "multi_thread")]
async fn not_all_goes_to_the_trash() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("a.md", b"a"), (Marks::SLOTS[0], b"mark")]).await;
    trashed_by_desktop(&world, "b.md", &info("/home/agent/b.md", 1)).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    let home = "The home folder can't be changed.";
    let own = "This is lexe.bot's own folder, so it can't be changed.";
    let outside = "Only what is in the home folder goes to the Trash.";
    let trash = "The Trash can't go in the Trash.";
    let in_trash = "This file or folder is in the Trash already.";
    let cases = [
        ("", home),
        ("~", home),
        (Marks::DIR, own),
        (Marks::SLOTS[0], own),
        ("/etc/hosts", outside),
        ("../a.md", outside),
        ("docs/../a.md", outside),
        (".local", trash),
        (".local/share", trash),
        (TRASH, trash),
        (".local/share/Trash/files/b.md", in_trash),
        ("nowhere.md", "This file or folder doesn't exist."),
        ("nowhere/a.md", "This file or folder doesn't exist."),
    ];
    for (request, (path, why)) in (1..).zip(cases) {
        let trashed = client.trash(request, path).await;
        assert_eq!(trashed, not_trashed(why), "{path}");
    }
    assert!(there(&world, "a.md").await);
    assert!(there(&world, Marks::SLOTS[0]).await);
    assert_eq!(client.trash_ids(20).await, ["b.md"]);
    running.stop().await;
}

/// Put back, an item returns where it was, its folder made again if gone,
/// and under a free name if its own is taken there; one trashed with the
/// name of one in the Trash gets a number, as the file manager's do.
#[tokio::test(flavor = "multi_thread")]
async fn put_back_returns_an_item_where_it_was() {
    let world = World::new(HomeKind::Cloud).await;
    write(
        &world,
        &[
            ("notes/plan.md", b"one"),
            ("docs/plan.md", b"two"),
            ("site.v2/index.html", b"<p>"),
        ],
    )
    .await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    // The folder it was in is gone, and made again.
    let plan = client.trashed(1, "notes/plan.md").await;
    assert_eq!(plan.id, "plan.md");
    assert!(!there(&world, "notes").await);
    assert_eq!(
        client.restore(2, "plan.md").await,
        restored("notes/plan.md")
    );
    let notes = listed("notes", vec![file("plan.md", 3)]);
    assert_eq!(client.list(3, "notes").await, notes);
    assert!(client.trash_ids(4).await.is_empty());
    assert!(!there(&world, &format!("{TRASH}/info/plan.md.trashinfo")).await);

    // Two of one name in the Trash, the second numbered; each comes back
    // to a free name where it was.
    assert_eq!(client.trashed(5, "notes/plan.md").await.id, "plan.md");
    assert_eq!(client.trashed(6, "docs/plan.md").await.id, "plan.2.md");
    write(
        &world,
        &[("notes/plan.md", b"new"), ("notes/plan 2.md", b"")],
    )
    .await;
    let back = client.restore(7, "plan.md").await;
    assert_eq!(back, restored("notes/plan 3.md"));
    assert_eq!(
        client.restore(8, "plan.2.md").await,
        restored("docs/plan.md")
    );
    let read = world
        .computer
        .read(Path::new("notes/plan 3.md"), None)
        .await;
    assert_eq!(read.unwrap().data, b"one");

    // A folder's new name has no extension.
    assert!(client.trashed(9, "site.v2").await.folder);
    write(&world, &[("site.v2/new.html", b"")]).await;
    assert_eq!(client.restore(10, "site.v2").await, restored("site.v2 2"));
    let site = listed("site.v2 2", vec![file("index.html", 3)]);
    assert_eq!(client.list(11, "site.v2 2").await, site);

    // One that is gone fails.
    let gone = not_restored("This file or folder isn't in the Trash.");
    assert_eq!(client.restore(12, "site.v2").await, gone);
    running.stop().await;
}

/// An entry is deleted for good, and the Trash emptied, with each entry's
/// line in its cache of folders' sizes.
#[tokio::test(flavor = "multi_thread")]
async fn trash_is_deleted_for_good() {
    let world = World::new(HomeKind::Cloud).await;
    write(
        &world,
        &[("a.md", b"a"), ("docs/b.md", b"b"), ("c.md", b"c")],
    )
    .await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    for (request, path) in [(1, "a.md"), (2, "docs"), (3, "c.md")] {
        client.trashed(request, path).await;
    }
    let sizes = format!("{TRASH}/directorysizes");
    let lines = "1 1700000000 docs\n2 1700000000 other%20one\n";
    write(&world, &[(&sizes, lines.as_bytes())]).await;

    let done = FileChangedOutcome::Done;
    assert_eq!(client.delete_trash(4, Some("docs")).await, done);
    let mut ids = client.trash_ids(5).await;
    ids.sort();
    assert_eq!(ids, ["a.md", "c.md"]);
    assert!(!there(&world, &format!("{TRASH}/files/docs")).await);
    assert!(!there(&world, &format!("{TRASH}/info/docs.trashinfo")).await);
    let left = world.computer.read(Path::new(&sizes), None).await;
    assert_eq!(left.unwrap().data, b"2 1700000000 other%20one\n");
    let gone = failed("This file or folder isn't in the Trash.");
    assert_eq!(client.delete_trash(6, Some("docs")).await, gone);

    assert_eq!(client.delete_trash(7, None).await, done);
    assert!(client.trash_ids(8).await.is_empty());
    for folder in ["files", "info"] {
        let folder = Path::new(TRASH).join(folder);
        // The in-memory computer's folder goes with its last file.
        let held = world.computer.list(&folder).await.unwrap_or_default();
        assert!(held.is_empty(), "{folder:?}");
    }
    assert!(!there(&world, &sizes).await);
    assert_eq!(client.delete_trash(9, None).await, done);
    running.stop().await;
}

/// An id is only ever a name right in the Trash's `files/`: none reaches
/// past it, to restore or delete what is elsewhere.
#[tokio::test(flavor = "multi_thread")]
async fn an_id_reaches_nothing_outside_the_trash() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("secret.md", b"s"), ("files.md", b"f")]).await;
    trashed_by_desktop(&world, "a.md", &info("/home/agent/a.md", 1)).await;
    // An info for an id that names the info folder.
    let info_path = format!("{TRASH}/info/...trashinfo");
    write(&world, &[(&info_path, info("/home/agent/x", 1).as_bytes())]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    let not_in = "This file or folder isn't in the Trash.";
    let ids = [
        "",
        ".",
        "..",
        "../info",
        "../files",
        "../../../../secret.md",
        "/home/agent/secret.md",
        "a.md/",
        "a.md\0",
        "\0",
    ];
    for (request, id) in (1..).zip(ids) {
        assert_eq!(client.restore(request, id).await, not_restored(not_in));
        let deleted = client.delete_trash(request + 100, Some(id)).await;
        assert_eq!(deleted, failed(not_in), "{id:?}");
    }
    assert!(there(&world, "secret.md").await);
    assert!(there(&world, "files.md").await);
    assert!(there(&world, &format!("{TRASH}/info/a.md.trashinfo")).await);
    assert_eq!(client.trash_ids(50).await, ["a.md"]);
    running.stop().await;
}

/// As the home starts, it deletes for good what has been in the Trash more
/// than its days, whoever trashed it, from anywhere, and leaves what is
/// younger, and what its info doesn't say the age of.
#[tokio::test(flavor = "multi_thread")]
async fn the_home_empties_the_trash_of_what_is_old() {
    let world = World::new(HomeKind::Cloud).await;
    let days = i64::try_from(TRASH_DAYS).unwrap();
    let entries = [
        ("old.md", info("/home/agent/old.md", days + 1)),
        ("far.txt", info("/tmp/far.txt", days + 1)),
        ("young.md", info("/home/agent/young.md", days - 1)),
        (
            "odd.md",
            "[Trash Info]\nPath=/home/agent/odd.md\nDeletionDate=then\n"
                .to_owned(),
        ),
    ];
    for (id, info) in &entries {
        trashed_by_desktop(&world, id, info).await;
    }
    let (running, _) = world.start(Vec::new()).await;

    let deadline = Instant::now() + PATIENCE;
    while there(&world, &format!("{TRASH}/files/far.txt")).await
        || there(&world, &format!("{TRASH}/files/old.md")).await
    {
        assert!(Instant::now() < deadline, "The old stays");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    for id in ["old.md", "far.txt"] {
        let info = format!("{TRASH}/info/{id}.trashinfo");
        assert!(!there(&world, &info).await, "{id}");
    }
    for id in ["young.md", "odd.md"] {
        assert!(there(&world, &format!("{TRASH}/files/{id}")).await, "{id}");
        let info = format!("{TRASH}/info/{id}.trashinfo");
        assert!(there(&world, &info).await, "{id}");
    }
    let mut client = RelayClient::admitted(&world).await;
    assert_eq!(client.trash_ids(1).await, ["young.md"]);
    running.stop().await;
}

/// A machine home has no Trash: its status says so, and it refuses each
/// request of one.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_has_no_trash() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let (machine, mut client) = sharing(&world, &endpoint).await;
    let has_trash = client
        .message(|message| match message {
            ToClient::Status { has_trash, .. } => Some(*has_trash),
            _ => None,
        })
        .await;
    assert!(!has_trash);

    let no_trash = "This computer has no Trash.";
    assert_eq!(
        client.trash(1, "~/code/main.rs").await,
        not_trashed(no_trash)
    );
    let not_listed = TrashListedOutcome::Failed {
        why: no_trash.to_owned(),
    };
    assert_eq!(client.list_trash(2).await, not_listed);
    assert_eq!(client.restore(3, "main.rs").await, not_restored(no_trash));
    assert_eq!(
        client.delete_trash(4, Some("main.rs")).await,
        failed(no_trash)
    );
    assert_eq!(client.delete_trash(5, None).await, failed(no_trash));
    assert!(machine.home.join("code/main.rs").exists());
    machine.running.stop().await;
}
