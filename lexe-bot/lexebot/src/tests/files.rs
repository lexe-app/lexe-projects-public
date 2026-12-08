//! Files: a client lists, reads and changes the files on the cloud home's
//! computer in its session.

use std::{collections::BTreeSet, path::Path, time::Instant};

use lexe_bot_core::{
    ids::UploadId,
    log::HomeKind,
    session::{
        ClientEvent, FileChangedOutcome, FileEntry, FileKind, FileOutcome,
        FileRangeOutcome, FileWrittenOutcome, FilesOutcome, MAX_FILE_CHUNK_LEN,
        MAX_FILE_LEN, ToClient, ToHome,
    },
};
use lexe_byte_array::ByteArray;

use super::{
    sessions::{RelayClient, device_key},
    *,
};
use crate::{
    cli::Connection,
    files::{InFlight, Piece, Upload},
    local::ToCli,
    mark::Marks,
    start::MachineFiles,
};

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

    /// Reads `len` bytes of `path` from `offset`, as request `request`.
    async fn read_range(
        &mut self,
        request: u64,
        path: &str,
        offset: u64,
        len: u64,
    ) -> FileRangeOutcome {
        let path = path.to_owned();
        let read = ToHome::ReadFileRange {
            request,
            path,
            offset,
            len,
        };
        self.send(read).await;
        self.message(|message| match message {
            ToClient::FileRange {
                request: r,
                outcome,
            } if *r == request => Some(outcome.clone()),
            _ => None,
        })
        .await
    }

    /// Sends `piece` as request `request`.
    async fn write(
        &mut self,
        request: u64,
        piece: Piece,
    ) -> FileWrittenOutcome {
        let Piece {
            path,
            upload,
            offset,
            data,
            last,
            replace,
        } = piece;
        let write = ToHome::WriteFile {
            request,
            path,
            upload,
            offset,
            data,
            last,
            replace,
        };
        self.send(write).await;
        self.message(|message| match message {
            ToClient::FileWritten {
                request: r,
                outcome,
            } if *r == request => Some(outcome.clone()),
            _ => None,
        })
        .await
    }

    /// Sends `change`, which is request `request`.
    async fn change(
        &mut self,
        request: u64,
        change: ToHome,
    ) -> FileChangedOutcome {
        self.send(change).await;
        self.message(|message| match message {
            ToClient::FileChanged {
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
        share: None,
        read_only: false,
    }
}

/// Writes `files` to the world's computer.
async fn write(world: &World, files: &[(&str, &[u8])]) {
    for (path, data) in files {
        world.computer.write(Path::new(path), data).await.unwrap();
    }
}

/// A piece of upload `upload`, which doesn't replace a file at `path`.
fn piece(
    upload: u8,
    path: &str,
    offset: u64,
    data: &[u8],
    last: bool,
) -> Piece {
    Piece {
        path: path.to_owned(),
        upload: UploadId::from_array([upload; 16]),
        offset,
        data: data.to_vec(),
        last,
        replace: false,
    }
}

/// The name of the file that upload `upload` gathers in.
fn gathered(upload: u8) -> String {
    format!(".lexe-bot-upload-{}", UploadId::from_array([upload; 16]))
}

/// The names of the files that uploads gather in, in `dir`.
async fn gathering(world: &World, dir: &str) -> Vec<String> {
    let entries = world.computer.list(Path::new(dir)).await.unwrap();
    entries
        .into_iter()
        .map(|entry| entry.name)
        .filter(|name| name.starts_with(".lexe-bot-upload-"))
        .collect()
}

/// Waits for the files that uploads gather in, in `dir`, to be `names`.
async fn until_gathering(world: &World, dir: &str, names: &[String]) {
    let deadline = Instant::now() + PATIENCE;
    while gathering(world, dir).await != names {
        assert!(Instant::now() < deadline, "Uploads' files stay");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn failed(why: &str) -> FileChangedOutcome {
    FileChangedOutcome::Failed {
        why: why.to_owned(),
    }
}

fn not_written(why: &str) -> FileWrittenOutcome {
    FileWrittenOutcome::Failed {
        why: why.to_owned(),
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

/// A machine home shows and changes no files yet.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_refuses() {
    let world = World::new(HomeKind::Machine).await;
    write(&world, &[("notes.md", b"mine")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let mut local = Connection::open(&socket).await.unwrap();
    let path = || "notes.md".to_owned();
    let Piece {
        upload,
        data,
        offset,
        last,
        replace,
        ..
    } = piece(1, "", 0, b"new", true);
    let requests = [
        ToHome::ReadFile {
            request: 1,
            path: path(),
        },
        ToHome::ReadFileRange {
            request: 2,
            path: path(),
            offset: 0,
            len: 4,
        },
        ToHome::WriteFile {
            request: 3,
            path: path(),
            upload,
            offset,
            data,
            last,
            replace,
        },
        ToHome::MakeFolder {
            request: 4,
            path: "new".to_owned(),
        },
        ToHome::RenameFile {
            request: 5,
            from: path(),
            to: "new.md".to_owned(),
        },
    ];
    for request in requests {
        local.send(request).await.unwrap();
    }

    // Each fails in the same words.
    let why = "Files aren't available on this computer yet.".to_owned();
    let mut answered = BTreeSet::new();
    while answered.len() < 5 {
        let Some(ToCli::Session(message)) = local.recv().await.unwrap() else {
            continue;
        };
        let (request, failed) = match message {
            ToClient::File { request, outcome } =>
                (request, outcome == FileOutcome::Failed { why: why.clone() }),
            ToClient::FileRange { request, outcome } => (
                request,
                outcome == FileRangeOutcome::Failed { why: why.clone() },
            ),
            ToClient::FileWritten { request, outcome } =>
                (request, outcome == not_written(&why)),
            ToClient::FileChanged { request, outcome } =>
                (request, outcome == failed(&why)),
            _ => continue,
        };
        assert!(failed, "Request {request}");
        answered.insert(request);
    }
    assert_eq!(answered, BTreeSet::from([1, 2, 3, 4, 5]));
    let read = world.computer.read(Path::new("notes.md"), None).await;
    assert_eq!(read.unwrap().data, b"mine");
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

    let max = InFlight::MAX as u64;
    for request in 1..=max {
        let path = String::new();
        client.send(ToHome::ListFiles { request, path }).await;
    }
    let why = "Too many requests at once. Try again in a moment.".to_owned();
    assert_eq!(client.list(max + 1, "").await, FilesOutcome::Failed { why });
    world.computer.set_state(ComputerState::Ready);
    let listing = listed("", vec![file("notes.md", 2)]);
    let mut answered = BTreeSet::new();
    while answered.len() < InFlight::MAX {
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
    assert_eq!(answered, (1..=max).collect::<BTreeSet<_>>());

    // One that waits too long fails.
    world.computer.set_state(ComputerState::Starting);
    let why = "The computer is still starting. Try again in a moment.";
    let failed = FileOutcome::Failed {
        why: why.to_owned(),
    };
    assert_eq!(client.read(max + 2, "notes.md").await, failed);
    running.stop().await;
}

/// A request that panics fails, without the panic's message, and frees its
/// place among the client's requests in flight.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_panics_fails() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("notes.md", b"hi")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    world.computer.panic_on_list(true);
    let why = "This request failed on an error in lexe.bot itself. Try again.";
    let failed = FilesOutcome::Failed {
        why: why.to_owned(),
    };
    let max = InFlight::MAX as u64;
    for request in 1..=max {
        assert_eq!(client.list(request, "").await, failed);
    }
    world.computer.panic_on_list(false);
    let listing = listed("", vec![file("notes.md", 2)]);
    assert_eq!(client.list(max + 1, "").await, listing);
    assert!(!*running.home.panicked.borrow());
    running.stop().await;
}

/// A file reads in ranges, each with the file's size as it is then, and no
/// range is longer than a message carries.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_reads_in_ranges() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("song.wav", b"0123456789")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    let read = |offset, data: &[u8], size| FileRangeOutcome::Read {
        offset,
        size,
        data: data.to_vec(),
    };
    assert_eq!(
        client.read_range(1, "song.wav", 0, 4).await,
        read(0, b"0123", 10)
    );
    assert_eq!(
        client.read_range(2, "~/song.wav", 4, 4).await,
        read(4, b"4567", 10)
    );
    assert_eq!(
        client.read_range(3, "song.wav", 8, 4).await,
        read(8, b"89", 10)
    );

    // The file shrinks midway.
    write(&world, &[("song.wav", b"012345")]).await;
    assert_eq!(
        client.read_range(4, "song.wav", 4, 4).await,
        read(4, b"45", 6)
    );

    let big = vec![7; MAX_FILE_CHUNK_LEN as usize + 5];
    write(&world, &[("big.bin", &big)]).await;
    let FileRangeOutcome::Read { data, size, .. } =
        client.read_range(5, "big.bin", 0, u64::MAX).await
    else {
        panic!("Not read");
    };
    let lens = (data.len() as u64, size);
    assert_eq!(lens, (MAX_FILE_CHUNK_LEN, MAX_FILE_CHUNK_LEN + 5));

    let why = "No such file.".to_owned();
    let missing = FileRangeOutcome::Failed { why };
    assert_eq!(client.read_range(6, "nowhere", 0, 4).await, missing);
    running.stop().await;
}

/// An upload's pieces gather out of the listing, and it lands under its
/// name at the last.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_lands_at_its_last_piece() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("docs/old.md", b"old")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    let path = "~/docs/report.pdf";
    let first = piece(1, path, 0, b"abc", false);
    assert_eq!(
        client.write(1, first).await,
        FileWrittenOutcome::Written { taken: 3 }
    );
    let second = piece(1, path, 3, b"de", false);
    assert_eq!(
        client.write(2, second).await,
        FileWrittenOutcome::Written { taken: 5 }
    );
    let docs = listed("docs", vec![file("old.md", 3)]);
    assert_eq!(client.list(3, "docs").await, docs);
    let gathered = world.computer.list(Path::new("docs")).await.unwrap();
    assert_eq!(gathered.len(), 2, "{gathered:?}");

    let last = piece(1, path, 5, b"f", true);
    assert_eq!(
        client.write(4, last).await,
        FileWrittenOutcome::Written { taken: 6 }
    );
    let docs = listed("docs", vec![file("old.md", 3), file("report.pdf", 6)]);
    assert_eq!(client.list(5, "docs").await, docs);
    let read = world
        .computer
        .read(Path::new("docs/report.pdf"), None)
        .await;
    assert_eq!(read.unwrap().data, b"abcdef");
    assert!(running.home.in_use.at(Instant::now()));

    // An empty file lands in one piece.
    let empty = piece(2, "empty.txt", 0, b"", true);
    assert_eq!(
        client.write(6, empty).await,
        FileWrittenOutcome::Written { taken: 0 }
    );
    let top = listed("", vec![dir("docs"), file("empty.txt", 0)]);
    assert_eq!(client.list(7, "").await, top);
    running.stop().await;
}

/// A piece out of order fails its upload, which leaves nothing, and so do
/// a cancel and the client's going.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_upload_leaves_nothing() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let broke = not_written("The upload stopped. Try again.");

    // Out of order: past where the upload is, then the first piece of one
    // the home doesn't know.
    client.write(1, piece(1, "a.bin", 0, b"ab", false)).await;
    assert_eq!(gathering(&world, "").await.len(), 1);
    assert_eq!(
        client.write(2, piece(1, "a.bin", 3, b"c", true)).await,
        broke
    );
    assert_eq!(gathering(&world, "").await, Vec::<String>::new());
    assert_eq!(
        client.write(3, piece(1, "a.bin", 2, b"c", true)).await,
        broke
    );
    assert_eq!(
        client.write(4, piece(2, "b.bin", 5, b"c", true)).await,
        broke
    );
    assert_eq!(gathering(&world, "").await, Vec::<String>::new());

    // A cancel, after which the upload's next piece fails.
    client.write(5, piece(3, "c.bin", 0, b"ab", false)).await;
    let upload = UploadId::from_array([3; 16]);
    client.send(ToHome::WriteCancel { upload }).await;
    until_gathering(&world, "", &[]).await;
    assert_eq!(
        client.write(6, piece(3, "c.bin", 2, b"c", true)).await,
        broke
    );

    // A client has only so many uploads at once.
    for upload in 4..8 {
        let first = piece(upload, &format!("{upload}.bin"), 0, b"x", false);
        let written = FileWrittenOutcome::Written { taken: 1 };
        assert_eq!(client.write(upload.into(), first).await, written);
    }
    let fifth = piece(8, "8.bin", 0, b"x", false);
    let why = "Too many uploads at once. Try again in a moment.";
    assert_eq!(client.write(8, fifth).await, not_written(why));
    assert_eq!(gathering(&world, "").await.len(), 4);

    // The client goes.
    drop(client);
    until_gathering(&world, "", &[]).await;
    let listing = world.computer.list(Path::new("")).await.unwrap();
    assert!(listing.is_empty(), "{listing:?}");
    running.stop().await;
}

/// A piece that panics fails its upload as one that fails does: what the
/// upload gathered goes, and so does the upload, whose next piece fails.
#[tokio::test(flavor = "multi_thread")]
async fn a_piece_that_panics_stops_its_upload() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    let first = piece(1, "a.bin", 0, b"ab", false);
    let written = FileWrittenOutcome::Written { taken: 2 };
    assert_eq!(client.write(1, first).await, written);
    world.computer.panic_on_append(true);
    let why = "This request failed on an error in lexe.bot itself. Try again.";
    let second = piece(1, "a.bin", 2, b"c", false);
    assert_eq!(client.write(2, second).await, not_written(why));
    world.computer.panic_on_append(false);
    assert_eq!(gathering(&world, "").await, Vec::<String>::new());

    let broke = not_written("The upload stopped. Try again.");
    let again = piece(1, "a.bin", 2, b"c", true);
    assert_eq!(client.write(3, again).await, broke);
    assert!(!*running.home.panicked.borrow());
    running.stop().await;
}

/// An upload replaces a file only if it says so, and fails, leaving
/// nothing, if a file comes to its name before its last piece.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_replaces_only_if_asked() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("a.txt", b"old")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let there = not_written("Something is already there.");

    assert_eq!(
        client.write(1, piece(1, "a.txt", 0, b"new", true)).await,
        there
    );
    let replace = Piece {
        replace: true,
        ..piece(2, "a.txt", 0, b"new", true)
    };
    let written = FileWrittenOutcome::Written { taken: 3 };
    assert_eq!(client.write(2, replace).await, written);
    let read = world.computer.read(Path::new("a.txt"), None).await;
    assert_eq!(read.unwrap().data, b"new");

    client.write(3, piece(3, "b.txt", 0, b"new", false)).await;
    write(&world, &[("b.txt", b"theirs")]).await;
    assert_eq!(
        client.write(4, piece(3, "b.txt", 3, b"!", true)).await,
        there
    );
    let read = world.computer.read(Path::new("b.txt"), None).await;
    assert_eq!(read.unwrap().data, b"theirs");
    assert_eq!(gathering(&world, "").await, Vec::<String>::new());

    // A folder isn't replaced, nor is the home folder or the home's own.
    write(&world, &[("c/d.txt", b"d")]).await;
    let replace = Piece {
        replace: true,
        ..piece(4, "c", 0, b"new", true)
    };
    let written = client.write(5, replace).await;
    assert!(matches!(written, FileWrittenOutcome::Failed { .. }));
    let home = not_written("The home folder can't be changed.");
    assert_eq!(client.write(6, piece(5, "~", 0, b"", true)).await, home);
    let own =
        not_written("This is lexe.bot's own folder, so it can't be changed.");
    let mark = format!("{}/x", Marks::DIR);
    assert_eq!(client.write(7, piece(6, &mark, 0, b"", true)).await, own);
    assert_eq!(gathering(&world, "").await, Vec::<String>::new());
    running.stop().await;
}

/// A client makes, renames and removes folders and files, never over what
/// is there, and never the home folder or the home's own.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_changes_files() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("a.txt", b"a"), ("b.txt", b"b")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let done = FileChangedOutcome::Done;
    let make = |request, path: &str| ToHome::MakeFolder {
        request,
        path: path.to_owned(),
    };
    let rename = |request, from: &str, to: &str| ToHome::RenameFile {
        request,
        from: from.to_owned(),
        to: to.to_owned(),
    };
    let remove = |request, path: &str, recursive| ToHome::RemoveFile {
        request,
        path: path.to_owned(),
        recursive,
    };

    // Folders.
    assert_eq!(client.change(1, make(1, "docs")).await, done);
    let there = failed("Something is already there.");
    assert_eq!(client.change(2, make(2, "docs")).await, there);
    assert_eq!(client.change(3, make(3, "a.txt")).await, there);
    let no_folder = failed("No such folder.");
    assert_eq!(client.change(4, make(4, "x/y")).await, no_folder);
    let top = listed("", vec![dir("docs"), file("a.txt", 1), file("b.txt", 1)]);
    assert_eq!(client.list(5, "").await, top);

    // Renames.
    assert_eq!(
        client.change(6, rename(6, "a.txt", "docs/a.md")).await,
        done
    );
    assert_eq!(
        client.change(7, rename(7, "b.txt", "docs/a.md")).await,
        there
    );
    let missing = failed("No such file or folder.");
    assert_eq!(client.change(8, rename(8, "zzz", "z")).await, missing);
    assert_eq!(client.change(9, rename(9, "docs", "papers")).await, done);
    let papers = listed("papers", vec![file("a.md", 1)]);
    assert_eq!(client.list(10, "papers").await, papers);

    // Removals.
    let not_empty = failed("This folder isn't empty.");
    let removed = client.change(11, remove(11, "papers", false)).await;
    assert_eq!(removed, not_empty);
    assert_eq!(client.change(12, remove(12, "papers", true)).await, done);
    assert_eq!(client.change(13, remove(13, "b.txt", false)).await, done);
    assert_eq!(client.change(14, remove(14, "b.txt", false)).await, missing);
    assert_eq!(client.list(15, "").await, listed("", Vec::new()));

    // The home folder and the home's own aren't changed.
    let home = failed("The home folder can't be changed.");
    let own = failed("This is lexe.bot's own folder, so it can't be changed.");
    write(&world, &[(Marks::SLOTS[0], b"mark")]).await;
    let mark = Marks::DIR;
    assert_eq!(client.change(16, remove(16, "~", true)).await, home);
    assert_eq!(client.change(17, remove(17, "", true)).await, home);
    assert_eq!(client.change(18, rename(18, "", "x")).await, home);
    assert_eq!(client.change(19, remove(19, mark, true)).await, own);
    assert_eq!(client.change(20, rename(20, mark, "x")).await, own);
    assert_eq!(client.change(21, make(21, &format!("{mark}/x"))).await, own);
    let read = client.read(22, Marks::SLOTS[0]).await;
    assert!(matches!(read, FileOutcome::Read { .. }), "{read:?}");
    assert!(running.home.in_use.at(Instant::now()));
    running.stop().await;
}

/// A file that an upload gathered in, left by an earlier run of the home,
/// goes at its folder's next listing, unlisted; a live upload's file stays
/// through listings by any client.
#[tokio::test(flavor = "multi_thread")]
async fn a_listing_sweeps_what_uploads_left() {
    let world = World::new(HomeKind::Cloud).await;
    let left = format!("docs/{}", gathered(9));
    write(&world, &[("docs/a.md", b"a"), (&left, b"left")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut uploading = RelayClient::admitted(&world).await;
    let mut other = RelayClient::admitted(&world).await;

    let first = piece(1, "docs/b.bin", 0, b"ab", false);
    let written = FileWrittenOutcome::Written { taken: 2 };
    assert_eq!(uploading.write(1, first).await, written);
    let docs = listed("docs", vec![file("a.md", 1)]);
    assert_eq!(other.list(1, "docs").await, docs);
    assert_eq!(uploading.list(2, "docs").await, docs);
    until_gathering(&world, "docs", &[gathered(1)]).await;

    let last = piece(1, "docs/b.bin", 2, b"c", true);
    let written = FileWrittenOutcome::Written { taken: 3 };
    assert_eq!(uploading.write(3, last).await, written);
    let read = world.computer.read(Path::new("docs/b.bin"), None).await;
    assert_eq!(read.unwrap().data, b"abc");
    running.stop().await;
}

/// An upload that waits too long for its next piece stops as a cancel
/// does, though each piece gives it as long again.
#[tokio::test(flavor = "multi_thread")]
async fn an_idle_upload_stops() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    // Three pieces, further apart in all than the limit.
    let wait = Upload::IDLE * 2 / 3;
    for (request, offset) in [(1, 0), (2, 1), (3, 2)] {
        let piece = piece(1, "a.bin", offset, b"x", false);
        let written = FileWrittenOutcome::Written { taken: offset + 1 };
        assert_eq!(client.write(request, piece).await, written);
        tokio::time::sleep(wait).await;
    }

    until_gathering(&world, "", &[]).await;
    let broke = not_written("The upload stopped. Try again.");
    assert_eq!(
        client.write(4, piece(1, "a.bin", 3, b"x", true)).await,
        broke
    );
    running.stop().await;
}

/// The status says the home changes files.
#[tokio::test(flavor = "multi_thread")]
async fn the_status_says_files_change() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let changes_files = client
        .message(|message| match message {
            ToClient::Status { changes_files, .. } => Some(*changes_files),
            _ => None,
        })
        .await;
    assert!(changes_files);
    running.stop().await;
}
