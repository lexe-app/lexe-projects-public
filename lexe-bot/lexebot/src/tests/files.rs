//! Files: a client lists, reads and changes the files on the cloud home's
//! computer in its session, and on a machine home those in the folders the
//! computer shares.

use std::{
    collections::BTreeSet,
    fs::{self, Permissions},
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    time::Instant,
};

use lexe_bot_core::{
    ids::{FileHash, UploadId},
    log::HomeKind,
    session::{
        ClientEvent, FileAfter, FileChangedOutcome, FileEntry, FileKind,
        FileOutcome, FileRangeOutcome, FileWrittenOutcome, FilesOutcome,
        MAX_FILE_CHUNK_LEN, MAX_FILE_ENTRIES, MAX_FILE_LEN, ToClient, ToHome,
    },
};
use lexe_byte_array::ByteArray;

use super::{
    folders::MachineHome,
    sessions::{RelayClient, device_key},
    *,
};
use crate::{
    files::{InFlight, Piece, Upload, sort_key},
    folders::Access,
    local::{LocalReply, LocalRequest, ToCli},
    mark::Marks,
    start::MachineFiles,
};

impl RelayClient {
    /// A client of the world's home whose session is open.
    pub(super) async fn admitted(world: &World) -> Self {
        let mut client = Self::connect(world, device_key()).await;
        assert_eq!(client.event().await, ClientEvent::Open);
        client
    }

    /// A device paired with `machine`, its session open.
    async fn paired(world: &World, machine: &mut MachineHome) -> Self {
        machine.local.send(LocalRequest::Pair).await.unwrap();
        let code = loop {
            if let Some(ToCli::Local(LocalReply::PairCode { code, .. })) =
                machine.local.recv().await.unwrap()
            {
                break code;
            }
        };
        let mut client = Self::connect(world, device_key()).await;
        assert_eq!(client.event().await, ClientEvent::Open);
        assert_eq!(client.event().await, ClientEvent::PairRequired);
        client.pair(&code).await;
        assert_eq!(client.event().await, ClientEvent::Paired);
        client
    }

    /// Lists `path` as request `request`.
    pub(super) async fn list(
        &mut self,
        request: u64,
        path: &str,
    ) -> FilesOutcome {
        self.list_after(request, path, None).await
    }

    /// Lists `path` from just after `after`, as request `request`.
    async fn list_after(
        &mut self,
        request: u64,
        path: &str,
        after: Option<FileAfter>,
    ) -> FilesOutcome {
        let path = path.to_owned();
        self.send(ToHome::ListFiles {
            request,
            path,
            after,
        })
        .await;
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
            refresh: false,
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
            base,
        } = piece;
        let write = ToHome::WriteFile {
            request,
            path,
            upload,
            offset,
            data,
            last,
            replace,
            base,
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
    pub(super) async fn change(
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

pub(super) fn file(name: &str, size: u64) -> FileEntry {
    FileEntry {
        name: name.to_owned(),
        kind: FileKind::File,
        size: Some(size),
    }
}

pub(super) fn dir(name: &str) -> FileEntry {
    FileEntry {
        name: name.to_owned(),
        kind: FileKind::Dir,
        size: None,
    }
}

pub(super) fn listed(path: &str, entries: Vec<FileEntry>) -> FilesOutcome {
    FilesOutcome::Listed {
        path: path.to_owned(),
        entries,
        more: false,
        share: None,
        read_only: false,
        after: None,
    }
}

/// Writes `files` to the world's computer.
pub(super) async fn write(world: &World, files: &[(&str, &[u8])]) {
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
        base: None,
    }
}

/// The whole of upload `upload`, `data`, in place of `base` at `path`.
fn save(upload: u8, path: &str, data: &[u8], base: &[u8]) -> Piece {
    Piece {
        base: Some(FileHash::of(base)),
        ..piece(upload, path, 0, data, true)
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

/// A `make_folder` of `path`, as request `request`.
fn make(request: u64, path: &str) -> ToHome {
    ToHome::MakeFolder {
        request,
        path: path.to_owned(),
    }
}

/// A `rename_file` from `from` to `to`, as request `request`.
fn rename(request: u64, from: &str, to: &str) -> ToHome {
    ToHome::RenameFile {
        request,
        from: from.to_owned(),
        to: to.to_owned(),
    }
}

/// A `remove_file` of `path`, as request `request`.
fn remove(request: u64, path: &str, recursive: bool) -> ToHome {
    ToHome::RemoveFile {
        request,
        path: path.to_owned(),
        recursive,
    }
}

pub(super) fn failed(why: &str) -> FileChangedOutcome {
    FileChangedOutcome::Failed {
        why: why.to_owned(),
    }
}

/// What a write whose base isn't the file at its path comes to.
fn changed() -> FileWrittenOutcome {
    FileWrittenOutcome::Changed {
        why: "This file changed since you opened it.".to_owned(),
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
            why: why("This folder doesn't exist.")
        }
    );
    assert_eq!(
        client.read(2, "nowhere.md").await,
        FileOutcome::Failed {
            why: why("This file doesn't exist.")
        }
    );
    running.stop().await;
}

/// What a listing goes on from after `entry`.
fn after_of(entry: &FileEntry) -> FileAfter {
    FileAfter {
        name: entry.name.clone(),
        dir: entry.kind == FileKind::Dir,
    }
}

/// The last part of the listing of `path`, from just after `after`, which
/// holds `entries`.
fn last_part(
    path: &str,
    entries: Vec<FileEntry>,
    after: Option<FileAfter>,
) -> FilesOutcome {
    FilesOutcome::Listed {
        path: path.to_owned(),
        entries,
        more: false,
        share: None,
        read_only: false,
        after,
    }
}

/// The names of `entries`.
fn names(entries: &[FileEntry]) -> Vec<&str> {
    entries.iter().map(|entry| entry.name.as_str()).collect()
}

/// A folder of more than a message lists comes in parts, each from just
/// after the last entry of the part before, which joined are its one
/// listing: folders first, then by name in any case, without what the home
/// hides. Past its last entry, a part is empty; a folder that a message
/// lists whole comes in one.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_lists_in_parts() {
    let world = World::new(HomeKind::Cloud).await;
    // Each name in three cases, and every fifth entry a folder.
    let entries = (0..2345)
        .map(|n| {
            let name = format!("entry-{:03}", n / 3);
            let name = match n % 3 {
                0 => name.to_uppercase(),
                1 => format!("E{}", &name[1..]),
                _ => name,
            };
            match n % 5 {
                0 => dir(&name),
                _ => file(&name, 1),
            }
        })
        .collect::<Vec<_>>();
    let computer = &world.computer;
    computer.create_dir(Path::new("many")).await.unwrap();
    for entry in &entries {
        let path = format!("many/{}", entry.name);
        match entry.kind {
            FileKind::Dir => computer.create_dir(Path::new(&path)).await,
            _ => computer.write(Path::new(&path), b"a").await,
        }
        .unwrap();
    }
    // What uploads left, which the home hides.
    for upload in 1..=3 {
        let path = format!("many/{}", gathered(upload));
        computer.write(Path::new(&path), b"a").await.unwrap();
    }
    for n in 0..MAX_FILE_ENTRIES {
        let path = format!("full/file-{n:04}");
        computer.write(Path::new(&path), b"a").await.unwrap();
    }
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    let mut sorted = entries;
    sorted.sort_by_cached_key(|e| sort_key(e.kind == FileKind::Dir, &e.name));
    let folders = sorted.iter().filter(|e| e.kind == FileKind::Dir).count();
    assert_eq!(names(&sorted[..2]), ["ENTRY-000", "entry-001"]);
    let files = &sorted[folders..folders + 4];
    assert_eq!(
        names(files),
        ["Entry-000", "entry-000", "ENTRY-001", "Entry-001"]
    );

    let (mut joined, mut parts, mut after) = (Vec::new(), Vec::new(), None);
    for request in 1..=3 {
        let asked = after.clone();
        let FilesOutcome::Listed {
            entries,
            more,
            after: echoed,
            ..
        } = client.list_after(request, "many", asked.clone()).await
        else {
            panic!("Part {request} not listed");
        };
        assert_eq!(echoed, asked, "Part {request}");
        after = entries.last().map(after_of);
        parts.push((entries.len(), more));
        joined.extend(entries);
    }
    assert_eq!(parts, [(1000, true), (1000, true), (345, false)]);
    assert_eq!(joined, sorted);

    let past = Some(FileAfter {
        name: "zzz".to_owned(),
        dir: false,
    });
    let empty = last_part("many", Vec::new(), past.clone());
    assert_eq!(client.list_after(4, "many", past).await, empty);

    let FilesOutcome::Listed { entries, more, .. } =
        client.list(5, "full").await
    else {
        panic!("Not listed");
    };
    assert_eq!((entries.len(), more), (MAX_FILE_ENTRIES, false));
    running.stop().await;
}

/// A part goes on from where its `after` sorts, though the folder changed
/// since the part before: an entry removed, or one added before it, neither
/// repeats an entry nor skips one that stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_part_goes_on_from_where_after_sorts() {
    let world = World::new(HomeKind::Cloud).await;
    let entries = (0..1500)
        .map(|n| file(&format!("file-{n:04}"), 1))
        .collect::<Vec<_>>();
    for entry in &entries {
        let path = format!("many/{}", entry.name);
        world.computer.write(Path::new(&path), b"a").await.unwrap();
    }
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    let FilesOutcome::Listed { entries: first, .. } =
        client.list(1, "many").await
    else {
        panic!("Not listed");
    };
    assert_eq!(first, entries[..1000]);
    let last = first.last().unwrap();
    world
        .computer
        .remove(Path::new(&format!("many/{}", last.name)), false)
        .await
        .unwrap();
    let added = Path::new("many/file-0500a");
    world.computer.write(added, b"a").await.unwrap();

    let after = Some(after_of(last));
    let rest = last_part("many", entries[1000..].to_vec(), after.clone());
    assert_eq!(client.list_after(2, "many", after).await, rest);
    running.stop().await;
}

/// A machine home whose home folder holds `notes.md`, `code`, shared to
/// change, and `docs`, shared to read, each with a file, and a device
/// paired with it. Outside the home folder is `secret.md`.
pub(super) async fn sharing(
    world: &World,
    endpoint: &ScriptedEndpoint,
) -> (MachineHome, RelayClient) {
    let mut machine = MachineHome::start(world, endpoint).await;
    let (home, outside) = (&machine.home, &machine.outside);
    fs::create_dir(home.join("code")).unwrap();
    let files = [
        (home.join("notes.md"), "mine"),
        (home.join("code/main.rs"), "fn main() {}"),
        (home.join("docs/plan.md"), "plan"),
        (outside.join("secret.md"), "secret"),
    ];
    for (path, data) in files {
        fs::write(path, data).unwrap();
    }
    share(&mut machine, "code", Access::Change).await;
    share(&mut machine, "docs", Access::Read).await;
    let client = RelayClient::paired(world, &mut machine).await;
    (machine, client)
}

/// Shares the folder `rel` in `machine`'s home folder, to `access`.
async fn share(machine: &mut MachineHome, rel: &str, access: Access) {
    let path = machine.home.join(rel);
    let share = LocalRequest::Share { path, access };
    machine.folders(share).await.unwrap();
}

/// The listing of `path` in the share `share`, with `entries`.
fn in_share(
    path: &str,
    share: &str,
    read_only: bool,
    entries: Vec<FileEntry>,
) -> FilesOutcome {
    FilesOutcome::Listed {
        path: path.to_owned(),
        entries,
        more: false,
        share: Some(share.to_owned()),
        read_only,
        after: None,
    }
}

/// Why a client's request for `path` on a machine home fails, if no share
/// holds it.
fn unshared(path: &str) -> String {
    format!("{path} is not in a folder this computer shares.")
}

/// A device browses a machine home's shares: the top lists them in the
/// list's order, by their paths, reading none, and each listing within one
/// says which share holds it and whether it may be changed.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_browses_the_shares() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let (mut machine, mut client) = sharing(&world, &endpoint).await;

    // A share that is gone is listed, and fails as it opens.
    fs::create_dir(machine.home.join("old")).unwrap();
    share(&mut machine, "old", Access::Change).await;
    fs::remove_dir(machine.home.join("old")).unwrap();
    let top = FilesOutcome::Listed {
        path: String::new(),
        entries: ["~/lexebot", "~/code", "~/docs", "~/old"].map(dir).to_vec(),
        more: false,
        share: None,
        read_only: true,
        after: None,
    };
    assert_eq!(client.list(1, "").await, top);
    let gone = FilesOutcome::Failed {
        why: "This folder doesn't exist.".to_owned(),
    };
    assert_eq!(client.list(2, "~/old").await, gone);

    // A share lists by its path from `~` or `/`, and reads.
    fs::create_dir(machine.home.join("code/lib")).unwrap();
    let code = vec![dir("lib"), file("main.rs", 12)];
    let code = in_share("~/code", "~/code", false, code);
    assert_eq!(client.list(3, "~/code").await, code);
    let real = machine.home.join("code");
    assert_eq!(client.list(4, real.to_str().unwrap()).await, code);
    let docs = in_share("~/docs", "~/docs", true, vec![file("plan.md", 4)]);
    assert_eq!(client.list(5, "~/docs/").await, docs);
    let plan = FileOutcome::Read {
        path: "~/docs/plan.md".to_owned(),
        size: 4,
        data: b"plan".to_vec(),
    };
    assert_eq!(client.read(6, "~/docs/plan.md").await, plan);

    // The deepest share holds a path.
    share(&mut machine, "code/lib", Access::Read).await;
    let lib = in_share("~/code/lib", "~/code/lib", true, Vec::new());
    assert_eq!(client.list(7, "~/code/lib").await, lib);

    // An upload's file gathers beside the file it becomes, unlisted.
    let first = piece(1, "~/code/new.txt", 0, b"ab", false);
    let taken = FileWrittenOutcome::Written { taken: 2 };
    assert_eq!(client.write(8, first).await, taken);
    let code_dir = fs::read_dir(machine.home.join("code")).unwrap();
    assert_eq!(code_dir.count(), 3);
    assert_eq!(client.list(9, "~/code").await, code);
    let last = piece(1, "~/code/new.txt", 2, b"c", true);
    let taken = FileWrittenOutcome::Written { taken: 3 };
    assert_eq!(client.write(10, last).await, taken);
    let code = vec![dir("lib"), file("main.rs", 12), file("new.txt", 3)];
    let code = in_share("~/code", "~/code", false, code);
    assert_eq!(client.list(11, "~/code").await, code);

    // A place `lexebot` protects isn't listed, though a share holds it.
    #[cfg(target_os = "macos")]
    {
        share(&mut machine, "Library", Access::Read).await;
        let library = in_share("~/Library", "~/Library", true, Vec::new());
        assert_eq!(client.list(12, "~/Library").await, library);
    }

    // The top lists whole whatever `after` says, and echoes none.
    let top = client.list(13, "").await;
    let after = Some(FileAfter {
        name: "~/code".to_owned(),
        dir: true,
    });
    assert_eq!(client.list_after(14, "", after).await, top);
    machine.running.stop().await;
}

/// Nothing that no share holds is served, though the agent reaches it: the
/// rest of the home folder, a tool's place, a folder outside the home
/// folder, the home's state, or a link out of a share. A guarded place
/// stays closed in a share that holds it.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_is_refused_what_no_share_holds() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let (mut machine, mut client) = sharing(&world, &endpoint).await;
    let (home, outside) = (machine.home.clone(), machine.outside.clone());
    fs::create_dir_all(home.join(".cargo/bin")).unwrap();
    fs::write(home.join(".cargo/bin/tool"), "tool").unwrap();
    symlink(outside.join("secret.md"), home.join("code/out.md")).unwrap();
    symlink(&outside, home.join("code/outside")).unwrap();
    symlink(home.join(".cargo/bin"), home.join("code/tools")).unwrap();
    let secret = outside.join("secret.md");
    let secret = secret.to_str().unwrap();
    let state = world.dir.path().join(MachineFiles::FOLDERS);
    let state = state.to_str().unwrap();

    // Each is refused by the path it resolves to.
    let refused = [
        ("~/notes.md", "~/notes.md"),
        ("notes.md", "notes.md"),
        ("~/code/../notes.md", "~/notes.md"),
        ("~/.cargo/bin/tool", "~/.cargo/bin/tool"),
        (secret, secret),
        (state, state),
        ("~/code/out.md", "~/code/out.md"),
        ("~/code/outside/secret.md", "~/code/outside/secret.md"),
        ("~/code/tools/tool", "~/code/tools/tool"),
    ];
    for (request, (path, shown)) in (1..).zip(refused) {
        let why = unshared(shown);
        let read = client.read(request, path).await;
        assert_eq!(read, FileOutcome::Failed { why }, "{path}");
    }
    let refused = ["~", "~/.cargo", "~/code/outside"];
    for (request, path) in (11..).zip(refused) {
        let why = unshared(path);
        let listed = client.list(request, path).await;
        assert_eq!(listed, FilesOutcome::Failed { why }, "{path}");
    }

    // Shared, the home folder serves, but not a guarded place in it.
    fs::create_dir(home.join(".ssh")).unwrap();
    fs::write(home.join(".ssh/id"), "key").unwrap();
    share(&mut machine, "", Access::Read).await;
    let notes = client.read(21, "~/notes.md").await;
    assert!(matches!(notes, FileOutcome::Read { .. }), "{notes:?}");
    let why = "~/.ssh/id holds keys or logins, so it stays closed unless \
        this computer shares ~/.ssh/id by name."
        .to_owned();
    assert_eq!(
        client.read(22, "~/.ssh/id").await,
        FileOutcome::Failed { why }
    );
    machine.running.stop().await;
}

/// A device changes what a share to change holds, but nothing in a share
/// to read, at the top, or a share itself or what holds one.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_changes_only_what_may_change() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let (mut machine, mut client) = sharing(&world, &endpoint).await;
    let done = FileChangedOutcome::Done;

    // In a share to change, as on the cloud home, but not out of it.
    assert_eq!(client.change(1, make(1, "~/code/src")).await, done);
    let moved = rename(2, "~/code/main.rs", "~/code/src/main.rs");
    assert_eq!(client.change(2, moved).await, done);
    let out = rename(3, "~/code/src/main.rs", "~/main.rs");
    assert_eq!(client.change(3, out).await, failed(&unshared("~/main.rs")));

    // Nothing in a share to read.
    let read_only = "This computer shares this folder to read only, so \
        nothing in the folder can be changed from here.";
    let changes = [
        make(4, "~/docs/new"),
        rename(5, "~/docs/plan.md", "~/docs/plan2.md"),
        rename(6, "~/code/src/main.rs", "~/docs/main.rs"),
        remove(7, "~/docs/plan.md", false),
    ];
    for (request, change) in (4..).zip(changes) {
        let changed = client.change(request, change).await;
        assert_eq!(changed, failed(read_only), "Request {request}");
    }
    let upload = piece(1, "~/docs/new.txt", 0, b"new", true);
    assert_eq!(client.write(8, upload).await, not_written(read_only));

    // Nothing at the top, nor a share, nor what holds one.
    let top = "The list of shared folders can't be changed from here.";
    assert_eq!(client.change(9, make(9, "new")).await, failed(top));
    assert_eq!(client.change(10, remove(10, "", true)).await, failed(top));
    let upload = piece(2, "new.txt", 0, b"new", true);
    assert_eq!(client.write(11, upload).await, not_written(top));
    fs::create_dir_all(machine.home.join("code/src/deep")).unwrap();
    share(&mut machine, "code/src/deep", Access::Change).await;
    let shared =
        failed("A shared folder can't be renamed or removed from here.");
    let changes = [
        rename(12, "~/code", "~/code2"),
        remove(13, "~/code", true),
        remove(14, "~/code/src", true),
        rename(15, "~/code/src/deep", "~/code/deep"),
    ];
    for (request, change) in (12..).zip(changes) {
        let changed = client.change(request, change).await;
        assert_eq!(changed, shared, "Request {request}");
    }
    let main = fs::read(machine.home.join("code/src/main.rs")).unwrap();
    assert_eq!(main, b"fn main() {}");
    assert!(machine.home.join("docs/plan.md").exists());
    machine.running.stop().await;
}

/// A change goes by the real place: through a link, the share that holds
/// the real folder decides, whichever share holds the link.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_goes_by_the_real_place() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let (machine, mut client) = sharing(&world, &endpoint).await;
    let home = machine.home.clone();
    symlink(home.join("code"), home.join("docs/to-code")).unwrap();
    symlink(home.join("docs"), home.join("code/to-docs")).unwrap();

    // Through a share to read, into one to change.
    let done = FileChangedOutcome::Done;
    let made = client.change(1, make(1, "~/docs/to-code/new")).await;
    assert_eq!(made, done);
    let upload = piece(1, "~/docs/to-code/new.txt", 0, b"new", true);
    let written = FileWrittenOutcome::Written { taken: 3 };
    assert_eq!(client.write(2, upload).await, written);
    assert!(home.join("code/new").is_dir());
    assert_eq!(fs::read(home.join("code/new.txt")).unwrap(), b"new");

    // Through a share to change, into one to read.
    let read_only = "This computer shares this folder to read only, so \
        nothing in the folder can be changed from here.";
    let made = client.change(3, make(3, "~/code/to-docs/new")).await;
    assert_eq!(made, failed(read_only));
    let upload = piece(2, "~/code/to-docs/new.txt", 0, b"new", true);
    assert_eq!(client.write(4, upload).await, not_written(read_only));
    assert!(!home.join("docs/new").exists());
    assert!(!home.join("docs/new.txt").exists());
    machine.running.stop().await;
}

/// A change to the list holds from the next request: a folder no longer
/// shared is refused, and one shared again serves.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_to_the_list_holds_at_once() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let (mut machine, mut client) = sharing(&world, &endpoint).await;
    let code = in_share("~/code", "~/code", false, vec![file("main.rs", 12)]);
    assert_eq!(client.list(1, "~/code").await, code);

    let path = machine.home.join("code");
    machine
        .folders(LocalRequest::Unshare { path })
        .await
        .unwrap();
    let why = unshared("~/code");
    assert_eq!(client.list(2, "~/code").await, FilesOutcome::Failed { why });
    let why = unshared("~/code/main.rs");
    assert_eq!(
        client.read(3, "~/code/main.rs").await,
        FileOutcome::Failed { why }
    );
    let top = ["~/lexebot", "~/docs"].map(dir).to_vec();
    let FilesOutcome::Listed { entries, .. } = client.list(4, "").await else {
        panic!("A listing");
    };
    assert_eq!(entries, top);

    share(&mut machine, "code", Access::Read).await;
    let code = in_share("~/code", "~/code", true, vec![file("main.rs", 12)]);
    assert_eq!(client.list(5, "~/code").await, code);
    machine.running.stop().await;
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
    let after = None;
    other
        .send(ToHome::ListFiles {
            request: 2,
            path,
            after,
        })
        .await;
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
        let (path, after) = (String::new(), None);
        client
            .send(ToHome::ListFiles {
                request,
                path,
                after,
            })
            .await;
    }
    let why = "Too many requests are under way at once. Try again in a moment."
        .to_owned();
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

    let why = "This file doesn't exist.".to_owned();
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
    let why = "Too many uploads are under way at once. Try again in a moment.";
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

/// A write with a base replaces the file that is still its base, whatever
/// its `replace`, and answers as any upload does.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_replaces_its_base() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("docs/a.md", b"old")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    let written = FileWrittenOutcome::Written { taken: 3 };
    let first = save(1, "~/docs/a.md", b"new", b"old");
    assert_eq!(client.write(1, first).await, written);
    let again = Piece {
        replace: true,
        ..save(2, "docs/a.md", b"end", b"new")
    };
    assert_eq!(client.write(2, again).await, written);
    let docs = listed("docs", vec![file("a.md", 3)]);
    assert_eq!(client.list(3, "docs").await, docs);
    let read = world.computer.read(Path::new("docs/a.md"), None).await;
    assert_eq!(read.unwrap().data, b"end");
    assert_eq!(gathering(&world, "docs").await, Vec::<String>::new());
    running.stop().await;
}

/// A write whose base isn't what is at its path, or with nothing there,
/// fails as changed, though it says `replace`, and leaves the folder as it
/// was.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_fails_if_its_base_changed() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("docs/a.md", b"theirs")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;

    for (request, path) in [(1, "docs/a.md"), (2, "docs/gone.md")] {
        for replace in [false, true] {
            let piece = Piece {
                replace,
                ..save(1, path, b"mine", b"old")
            };
            assert_eq!(client.write(request, piece).await, changed(), "{path}");
        }
    }
    let entries = world.computer.list(Path::new("docs")).await.unwrap();
    let names = entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["a.md"]);
    let read = world.computer.read(Path::new("docs/a.md"), None).await;
    assert_eq!(read.unwrap().data, b"theirs");
    running.stop().await;
}

/// A write's base is checked at its last piece, so a change to the file
/// since the first is caught; without a base on the last, the write isn't
/// checked, and replaces what is there.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_checks_its_base_at_its_last_piece() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("a.md", b"old")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    // A piece of an upload that may replace, with the first text as base.
    let piece = |upload, offset, data: &[u8], last| Piece {
        replace: true,
        base: Some(FileHash::of(b"old")),
        ..piece(upload, "a.md", offset, data, last)
    };

    let written = FileWrittenOutcome::Written { taken: 2 };
    assert_eq!(client.write(1, piece(1, 0, b"mi", false)).await, written);
    write(&world, &[("a.md", b"theirs")]).await;
    assert_eq!(client.write(2, piece(1, 2, b"ne", true)).await, changed());
    assert_eq!(gathering(&world, "").await, Vec::<String>::new());
    let read = world.computer.read(Path::new("a.md"), None).await;
    assert_eq!(read.unwrap().data, b"theirs");

    assert_eq!(client.write(3, piece(2, 0, b"mi", false)).await, written);
    let last = Piece {
        base: None,
        ..piece(2, 2, b"ne", true)
    };
    let written = FileWrittenOutcome::Written { taken: 4 };
    assert_eq!(client.write(4, last).await, written);
    let read = world.computer.read(Path::new("a.md"), None).await;
    assert_eq!(read.unwrap().data, b"mine");
    running.stop().await;
}

/// A save in several pieces, each with its base, lands over the file though
/// none says `replace`.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_in_pieces_lands_without_replace() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("a.md", b"old")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let pieces: [(u64, &[u8], bool); 3] =
        [(0, b"mi", false), (2, b"n", false), (3, b"e", true)];
    for (request, (offset, data, last)) in (1..).zip(pieces) {
        let piece = Piece {
            base: Some(FileHash::of(b"old")),
            ..piece(1, "a.md", offset, data, last)
        };
        let taken = offset + data.len() as u64;
        let written = FileWrittenOutcome::Written { taken };
        assert_eq!(client.write(request, piece).await, written);
    }
    let read = world.computer.read(Path::new("a.md"), None).await;
    assert_eq!(read.unwrap().data, b"mine");
    running.stop().await;
}

/// A save whose folder is gone fails as changed, in one piece and at the
/// first of several; an upload without a base says the folder is gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_whose_folder_is_gone_is_changed() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let whole = save(1, "docs/a.md", b"mine", b"old");
    assert_eq!(client.write(1, whole).await, changed());
    let first = Piece {
        last: false,
        ..save(2, "docs/a.md", b"mi", b"old")
    };
    assert_eq!(client.write(2, first).await, changed());
    let upload = piece(3, "docs/a.md", 0, b"mine", true);
    let no_folder = not_written("This folder doesn't exist.");
    assert_eq!(client.write(3, upload).await, no_folder);
    running.stop().await;
}

/// An empty file is a base like any other.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_file_is_a_base() {
    let world = World::new(HomeKind::Cloud).await;
    write(&world, &[("a.md", b"")]).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let written = FileWrittenOutcome::Written { taken: 3 };
    let first = save(1, "a.md", b"new", b"");
    assert_eq!(client.write(1, first).await, written);
    let again = save(2, "a.md", b"end", b"");
    assert_eq!(client.write(2, again).await, changed());
    let read = world.computer.read(Path::new("a.md"), None).await;
    assert_eq!(read.unwrap().data, b"new");
    running.stop().await;
}

/// A save to a link is refused, whether or not it leads anywhere, and the
/// link and its target stay as they were.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_to_a_link_is_refused() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let (machine, mut client) = sharing(&world, &endpoint).await;
    let code = machine.home.join("code");
    let (main, none) = (code.join("main.rs"), code.join("none"));
    symlink(&main, code.join("link")).unwrap();
    symlink(&none, code.join("dangling")).unwrap();

    let why = "This is a link to another file, so it can't be saved here.";
    let old = b"fn main() {}";
    for (request, name) in [(1, "link"), (2, "dangling")] {
        let path = format!("~/code/{name}");
        let written = client.write(request, save(1, &path, b"x", old)).await;
        assert_eq!(written, not_written(why), "{name}");
    }
    assert_eq!(fs::read_link(code.join("link")).unwrap(), main);
    assert_eq!(fs::read_link(code.join("dangling")).unwrap(), none);
    assert_eq!(fs::read(&main).unwrap(), old);
    assert!(!none.exists());
    assert_eq!(fs::read_dir(&code).unwrap().count(), 3);
    machine.running.stop().await;
}

/// While a save is in flight, only the file's owner can read what it
/// gathered; an upload without a base gathers in a file like any new one.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_gathers_in_a_private_file() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let (machine, mut client) = sharing(&world, &endpoint).await;
    let code = machine.home.join("code");
    fs::write(code.join("new"), "new").unwrap();
    let mode = |name: &str| {
        let stat = fs::metadata(code.join(name)).unwrap();
        stat.permissions().mode() & 0o777
    };

    let written = FileWrittenOutcome::Written { taken: 1 };
    let first = Piece {
        last: false,
        ..save(1, "~/code/main.rs", b"x", b"fn main() {}")
    };
    assert_eq!(client.write(1, first).await, written);
    assert_eq!(mode(&gathered(1)), 0o600);
    let first = piece(2, "~/code/other.rs", 0, b"x", false);
    assert_eq!(client.write(2, first).await, written);
    assert_eq!(mode(&gathered(2)), mode("new"));
    machine.running.stop().await;
}

/// A write with a base to what no `read_file` gives whole, a folder or a
/// file over the limit, fails in words of its own, and not as changed.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_to_what_no_read_gives_whole_fails() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let (machine, mut client) = sharing(&world, &endpoint).await;
    let code = machine.home.join("code");
    fs::create_dir(code.join("src")).unwrap();
    let big = vec![b'x'; MAX_FILE_LEN as usize + 1];
    fs::write(code.join("big.txt"), &big).unwrap();

    let refusals = [
        ("src", "Couldn't read this file."),
        ("big.txt", "This file is too large to save here."),
    ];
    for (request, (name, why)) in (1..).zip(refusals) {
        let path = format!("~/code/{name}");
        let written = client.write(request, save(1, &path, b"x", b"")).await;
        assert_eq!(written, not_written(why), "{name}");
    }
    let mut names = fs::read_dir(&code)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["big.txt", "main.rs", "src"]);
    machine.running.stop().await;
}

/// A write with a base keeps the file's permission bits, so a script still
/// runs; one without makes a new file, with a new file's bits.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_with_a_base_keeps_the_files_mode() {
    let world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let (machine, mut client) = sharing(&world, &endpoint).await;
    let script = machine.home.join("code/run.sh");
    fs::write(&script, "old").unwrap();
    fs::set_permissions(&script, Permissions::from_mode(0o755)).unwrap();
    let mode = || fs::metadata(&script).unwrap().permissions().mode() & 0o777;

    let written = FileWrittenOutcome::Written { taken: 3 };
    let saved = save(1, "~/code/run.sh", b"new", b"old");
    assert_eq!(client.write(1, saved).await, written);
    assert_eq!(fs::read(&script).unwrap(), b"new");
    assert_eq!(mode(), 0o755);

    let replace = Piece {
        replace: true,
        ..piece(2, "~/code/run.sh", 0, b"end", true)
    };
    assert_eq!(client.write(2, replace).await, written);
    assert_eq!(fs::read(&script).unwrap(), b"end");
    assert_eq!(mode() & 0o111, 0);
    machine.running.stop().await;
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

    // Folders.
    assert_eq!(client.change(1, make(1, "docs")).await, done);
    let there = failed("Something is already there.");
    assert_eq!(client.change(2, make(2, "docs")).await, there);
    assert_eq!(client.change(3, make(3, "a.txt")).await, there);
    let no_folder = failed("This folder doesn't exist.");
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
    let missing = failed("This file or folder doesn't exist.");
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

/// The status says the home changes files, and checks a write's base.
#[tokio::test(flavor = "multi_thread")]
async fn the_status_says_files_change() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = RelayClient::admitted(&world).await;
    let (changes_files, checks_writes) = client
        .message(|message| match message {
            ToClient::Status {
                changes_files,
                checks_writes,
                ..
            } => Some((*changes_files, *checks_writes)),
            _ => None,
        })
        .await;
    assert!(changes_files && checks_writes);
    running.stop().await;
}
