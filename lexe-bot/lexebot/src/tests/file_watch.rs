//! The files a client has copies of: the cloud home watches them, and tells
//! the client as they change.

use std::{path::Path, time::Instant};

use lexe_bot_core::{
    ids::{FileHash, UploadId},
    log::HomeKind,
    session::{
        FileChange, FileRangeOutcome, MAX_WATCHED_FILES, ToClient, ToHome,
        WatchedFile,
    },
};
use lexe_byte_array::ByteArray;

use super::{files::write, sessions::RelayClient, *};
use crate::files::watch::CHECK_EVERY;

impl RelayClient {
    /// Watches `files`, each by what its client has of it.
    async fn watch_files(&mut self, files: &[(&str, &[u8])]) {
        let files = files.iter().map(|(path, data)| WatchedFile {
            path: (*path).to_owned(),
            hash: FileHash::of(data),
        });
        let files = files.collect();
        self.send(ToHome::WatchFiles { files }).await;
    }

    /// The next report of a watched file.
    async fn differs(&mut self) -> (String, FileChange) {
        self.message(|message| match message {
            ToClient::FileDiffers { path, change } =>
                Some((path.clone(), *change)),
            _ => None,
        })
        .await
    }

    /// Asserts that no report comes for a few checks.
    async fn nothing_differs(&mut self) {
        let differs =
            tokio::time::timeout(CHECK_EVERY * 6, self.differs()).await;
        assert!(differs.is_err(), "{differs:?}");
    }
}

fn changed(path: &str) -> (String, FileChange) {
    (path.to_owned(), FileChange::Changed)
}

fn gone(path: &str) -> (String, FileChange) {
    (path.to_owned(), FileChange::Gone)
}

/// A client hears of a file that differs from its copy, even by as many
/// bytes, and of one that is gone or no longer a file; none of it, nor a
/// refresh, puts the home in use.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_hears_of_its_copies_changes() {
    let world = World::new(HomeKind::Cloud).await;
    let files: [(&str, &[u8]); 4] = [
        ("a.md", b"one"),
        ("b.md", b"b"),
        ("c", b"c"),
        ("d.md", b"d"),
    ];
    write(&world, &files).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let watches_files = client
        .message(|message| match message {
            ToClient::Status { watches_files, .. } => Some(*watches_files),
            _ => None,
        })
        .await;
    assert!(watches_files);

    // One changed while no one watched, by a path from `~`.
    client
        .watch_files(&[
            ("a.md", b"one"),
            ("b.md", b"b"),
            ("c", b"c"),
            ("~/d.md", b"old"),
        ])
        .await;
    assert_eq!(client.differs().await, changed("~/d.md"));
    client.nothing_differs().await;

    write(&world, &[("a.md", b"two")]).await;
    assert_eq!(client.differs().await, changed("a.md"));
    let computer = &world.computer;
    computer.remove(Path::new("b.md"), false).await.unwrap();
    assert_eq!(client.differs().await, gone("b.md"));
    computer.remove(Path::new("c"), false).await.unwrap();
    computer.create_dir(Path::new("c")).await.unwrap();
    assert_eq!(client.differs().await, gone("c"));
    client.nothing_differs().await;

    let refresh = ToHome::ReadFileRange {
        request: 1,
        path: "a.md".to_owned(),
        offset: 0,
        len: 9,
        refresh: true,
    };
    client.send(refresh).await;
    let read = client
        .message(|message| match message {
            ToClient::FileRange { outcome, .. } => Some(outcome.clone()),
            _ => None,
        })
        .await;
    let (offset, size, data) = (0, 3, b"two".to_vec());
    assert_eq!(read, FileRangeOutcome::Read { offset, size, data });
    assert!(!running.home.in_use.at(Instant::now()));
    running.stop().await;
}

/// A write with a base is a change like any other to a client that watches
/// the file, the one that wrote it included, until it names the new hash.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_hears_of_a_write_with_a_base() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("a.md", b"old")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    client.watch_files(&[("a.md", b"old")]).await;

    let save = ToHome::WriteFile {
        request: 1,
        path: "a.md".to_owned(),
        upload: UploadId::from_array([1; 16]),
        offset: 0,
        data: b"new".to_vec(),
        last: true,
        replace: true,
        base: Some(FileHash::of(b"old")),
    };
    client.send(save).await;
    assert_eq!(client.differs().await, changed("a.md"));
    client.watch_files(&[("a.md", b"new")]).await;
    client.nothing_differs().await;
    running.stop().await;
}

/// A set takes the place of the one before, and only its first files count;
/// an empty one ends the watch, as the session's end does.
#[tokio::test(flavor = "multi_thread")]
async fn a_set_replaces_the_one_before() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("a", b"a"), ("b", b"b"), ("z", b"z")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let until_none = || async {
        let deadline = Instant::now() + PATIENCE;
        while !running.home.watches.is_empty() {
            assert!(Instant::now() < deadline, "The watch goes on");
            tokio::time::sleep(CHECK_EVERY).await;
        }
    };

    client.watch_files(&[("a", b"a")]).await;
    client.watch_files(&[("b", b"b")]).await;
    write(&world, &[("a", b"A"), ("b", b"B")]).await;
    assert_eq!(client.differs().await, changed("b"));
    client.nothing_differs().await;

    let many = (0..MAX_WATCHED_FILES)
        .map(|n| format!("many/{n}"))
        .collect::<Vec<_>>();
    let mut many = many
        .iter()
        .map(|path| (path.as_str(), &b"m"[..]))
        .collect::<Vec<_>>();
    write(&world, &many).await;
    many.push(("z", b"old"));
    client.watch_files(&many).await;
    client.nothing_differs().await;

    client.watch_files(&[]).await;
    until_none().await;
    client.watch_files(&[("a", b"A")]).await;
    client.nothing_differs().await;
    assert!(!running.home.watches.is_empty());
    drop(client);
    until_none().await;
    running.stop().await;
}

/// A machine home says it watches no files, and watches none.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_watches_no_files() {
    let world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(Vec::new()).await;
    let files = vec![WatchedFile {
        path: "a".to_owned(),
        hash: FileHash::of(b"a"),
    }];
    running.home.take(0, ToHome::WatchFiles { files });
    assert!(running.home.watches.is_empty());
    running.stop().await;
}
