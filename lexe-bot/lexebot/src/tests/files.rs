//! Files: a client lists and reads the files on the cloud home's computer
//! in its session.

use std::{collections::BTreeSet, path::Path, time::Instant};

use lexe_bot_core::{
    log::HomeKind,
    session::{
        ClientEvent, FileEntry, FileKind, FileOutcome, FilesOutcome,
        MAX_FILE_LEN, ToClient, ToHome,
    },
};

use super::{
    sessions::{RelayClient, device_key},
    *,
};
use crate::{cli::Connection, local::ToCli, mark::Marks, start::MachineFiles};

impl RelayClient {
    /// A client of the world's home whose session is open.
    async fn admitted(world: &World) -> Self {
        let mut client = Self::connect(world, device_key()).await;
        assert_eq!(client.event().await, ClientEvent::Open);
        client
    }

    /// Lists `path` as request `request`.
    async fn list(&mut self, request: u64, path: &str) -> FilesOutcome {
        let path = path.to_owned();
        self.send(ToHome::ListFiles { request, path }).await;
        self.message(|message| match message {
            ToClient::Files {
                request: r,
                outcome,
            } if *r == request => Some(outcome.clone()),
            _ => None,
        })
        .await
    }

    /// Reads `path` as request `request`.
    async fn read(&mut self, request: u64, path: &str) -> FileOutcome {
        let path = path.to_owned();
        self.send(ToHome::ReadFile { request, path }).await;
        self.message(|message| match message {
            ToClient::File {
                request: r,
                outcome,
            } if *r == request => Some(outcome.clone()),
            _ => None,
        })
        .await
    }
}

fn file(name: &str, size: u64) -> FileEntry {
    FileEntry {
        name: name.to_owned(),
        kind: FileKind::File,
        size: Some(size),
    }
}

fn dir(name: &str) -> FileEntry {
    FileEntry {
        name: name.to_owned(),
        kind: FileKind::Dir,
        size: None,
    }
}

fn listed(path: &str, entries: Vec<FileEntry>) -> FilesOutcome {
    FilesOutcome::Listed {
        path: path.to_owned(),
        entries,
        more: false,
    }
}

/// Writes `files` to the world's computer.
async fn write(world: &World, files: &[(&str, &[u8])]) {
    for (path, data) in files {
        world.computer.write(Path::new(path), data).await.unwrap();
    }
}

/// A client lists folders, folders first, and reads a file, each path
/// resolved as the agent's tools resolve theirs; browsing puts the home in
/// use.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_lists_and_reads_files() {
    let world = World::new(HomeKind::Cloud).await;
    write(
        &world,
        &[
            ("companies/acme/brief.md", b"# Acme"),
            ("companies/Zeta.md", b"z"),
            ("companies/beta/notes.md", b""),
            ("data.csv", b"a,b\n1,2\n"),
        ],
    )
    .await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    assert!(!running.home.in_use.at(Instant::now()));

    let top = listed("", vec![dir("companies"), file("data.csv", 8)]);
    assert_eq!(client.list(1, "").await, top);
    assert!(running.home.in_use.at(Instant::now()));
    let companies = vec![dir("acme"), dir("beta"), file("Zeta.md", 1)];
    assert_eq!(
        client.list(2, "~/companies/").await,
        listed("companies", companies)
    );

    let read = FileOutcome::Read {
        path: "companies/acme/brief.md".to_owned(),
        size: 6,
        data: b"# Acme".to_vec(),
    };
    assert_eq!(client.read(3, "./companies/acme/brief.md").await, read);
    running.stop().await;
}

/// The agent's home lists without the mark's folder, though other dot
/// names show, and the mark still reads.
#[tokio::test(flavor = "multi_thread")]
async fn the_marks_folder_is_not_listed() {
    let world = World::new(HomeKind::Cloud).await;
    let slot = Marks::SLOTS[0];
    write(&world, &[(".env", b"A=1"), (slot, b"mark")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    let top = listed("", vec![file(".env", 3)]);
    assert_eq!(client.list(1, "").await, top);
    assert_eq!(client.list(2, "~").await, top);
    let FilesOutcome::Listed { entries, .. } = client.list(3, Marks::DIR).await
    else {
        panic!("Not listed");
    };
    assert!(!entries.is_empty());
    let read = client.read(4, slot).await;
    assert!(matches!(read, FileOutcome::Read { .. }), "{read:?}");
    running.stop().await;
}

/// A file over the limit is not sent: its size is.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_over_the_limit_is_not_sent() {
    let world = World::new(HomeKind::Cloud).await;
    let size = MAX_FILE_LEN + 1000;
    write(&world, &[("big.bin", &vec![7; size as usize])]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let too_large = FileOutcome::TooLarge {
        size,
        limit: MAX_FILE_LEN,
    };
    assert_eq!(client.read(1, "big.bin").await, too_large);
    running.stop().await;
}

/// A missing path fails in words the user can read.
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_path_fails() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let why = |why: &str| why.to_owned();
    assert_eq!(
        client.list(1, "nowhere").await,
        FilesOutcome::Failed {
            why: why("No such folder.")
        }
    );
    assert_eq!(
        client.read(2, "nowhere.md").await,
        FileOutcome::Failed {
            why: why("No such file.")
        }
    );
    running.stop().await;
}

/// A machine home shows no files yet.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_refuses() {
    let world = World::new(HomeKind::Machine).await;
    write(&world, &[("notes.md", b"mine")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let mut local = Connection::open(&socket).await.unwrap();
    let path = "notes.md".to_owned();
    local
        .send(ToHome::ReadFile { request: 1, path })
        .await
        .unwrap();
    let outcome = loop {
        if let Some(ToCli::Session(ToClient::File { outcome, .. })) =
            local.recv().await.unwrap()
        {
            break outcome;
        }
    };
    let why = "Files aren't available on this computer yet.".to_owned();
    assert_eq!(outcome, FileOutcome::Failed { why });
    running.stop().await;
}

/// An answer goes to the client that asked alone.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_reaches_only_its_client() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("notes.md", b"hi")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut asking = RelayClient::admitted(&world).await;
    let mut other = RelayClient::admitted(&world).await;
    asking.list(1, "").await;

    // Were the answer the other's too, it would come before the answer to
    // the other's own request.
    let path = String::new();
    other.send(ToHome::ListFiles { request: 2, path }).await;
    let first = other
        .message(|message| match message {
            ToClient::Files { request, .. } => Some(*request),
            _ => None,
        })
        .await;
    assert_eq!(first, 2);
    running.stop().await;
}

/// A request waits for the computer to start, for a while; meanwhile a
/// client has only so many in flight.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_waits_for_the_computer() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("notes.md", b"hi")]).await;
    world.computer.set_state(ComputerState::Starting);
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    for request in 1..=4 {
        let path = String::new();
        client.send(ToHome::ListFiles { request, path }).await;
    }
    let why = "Too many requests at once. Try again in a moment.".to_owned();
    assert_eq!(client.list(5, "").await, FilesOutcome::Failed { why });
    world.computer.set_state(ComputerState::Ready);
    let listing = listed("", vec![file("notes.md", 2)]);
    let mut answered = BTreeSet::new();
    while answered.len() < 4 {
        let (request, outcome) = client
            .message(|message| match message {
                ToClient::Files { request, outcome } =>
                    Some((*request, outcome.clone())),
                _ => None,
            })
            .await;
        assert_eq!(outcome, listing);
        answered.insert(request);
    }
    assert_eq!(answered, BTreeSet::from([1, 2, 3, 4]));

    // One that waits too long fails.
    world.computer.set_state(ComputerState::Starting);
    let why = "The computer is still starting. Try again in a moment.";
    let failed = FileOutcome::Failed {
        why: why.to_owned(),
    };
    assert_eq!(client.read(6, "notes.md").await, failed);
    running.stop().await;
}
