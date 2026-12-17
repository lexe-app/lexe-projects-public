//! A home's files: what this device asks goes in the home's session, once
//! open, and fails if the home never answers. A call goes at once to a home
//! that takes it, and fails otherwise.

use std::collections::BTreeSet;

use lexe_bot_core::session::{
    FileChangedOutcome, FileEntry, FileKind, FileOutcome, FileRangeOutcome,
    FileWrittenOutcome, FilesOutcome, MAX_FILE_CHUNK_LEN, MAX_FILE_LEN,
};

use super::*;
use crate::files::{FileEntryView, FileState, FolderState, FolderView};

/// What `home`'s folder and file show.
fn shown(w: &Watch, home: HomeId) -> (Option<FolderState>, Option<FileState>) {
    let shown = w.homes.iter().find(|h| h.id == home.to_string());
    let files = shown.map(|home| home.files.clone()).unwrap_or_default();
    let folder = files.folder.map(|folder| folder.state);
    (folder, files.file.map(|file| file.state))
}

/// Waits until `received` holds a `list_files`; returns its request.
async fn listing_asked(received: &Mutex<Vec<ToHome>>) -> u64 {
    for _ in 0..500 {
        let asked = received.lock().unwrap().iter().find_map(|m| match m {
            ToHome::ListFiles { request, .. } => Some(*request),
            _ => None,
        });
        if let Some(request) = asked {
            return request;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("No listing asked");
}

/// A folder asked of a home out of reach goes once its session opens, and
/// wakes nothing. An answer to another request changes nothing. A file the
/// home never answers for fails, as from a home too old to know the
/// request.
#[tokio::test]
async fn asks_once_open_and_fails_unanswered() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let home = cloud.to_string();
    let wakes = platform.servers().wakes;
    let path = "notes".to_owned();
    client.dispatch(Intent::ListFiles {
        home: home.clone(),
        path,
    });
    let loading = |w: &Watch| shown(w, cloud).0 == Some(FolderState::Loading);
    watch.until("loading", loading).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(platform.servers().wakes, wakes);

    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    let request = listing_asked(&received).await;
    let listed = FilesOutcome::Listed {
        path: "notes".to_owned(),
        entries: Vec::new(),
        more: false,
        share: None,
        read_only: false,
    };
    let stale = FilesOutcome::Failed {
        why: "Not this request's".to_owned(),
    };
    sends.lock().unwrap().extend([
        ToClient::Files {
            request: request + 1,
            outcome: stale,
        },
        ToClient::Files {
            request,
            outcome: listed,
        },
    ]);
    let empty = Some(FolderState::Listed {
        entries: Vec::new(),
        more: false,
        read_only: false,
    });
    watch.until("listed", |w| shown(w, cloud).0 == empty).await;

    let path = "notes/a.md".to_owned();
    client.dispatch(Intent::ReadFile { home, path });
    let why = "This computer didn't answer. Its lexebot may be too old to \
               show files."
        .to_owned();
    let failed = Some(FileState::Failed { why });
    watch
        .until("unanswered", |w| shown(w, cloud).1 == failed)
        .await;
}

/// A listing marks what a person didn't put there: a name that begins with
/// `.` in any folder, and `lost+found` at the home's root alone.
#[tokio::test]
async fn marks_hidden_entries() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;

    let root = [
        (".git", FileKind::Dir),
        ("lost+found", FileKind::Dir),
        ("notes", FileKind::Dir),
        (".env", FileKind::File),
        ("a.md", FileKind::File),
    ];
    let notes = [
        (".obsidian", FileKind::Dir),
        ("b.md", FileKind::File),
        ("lost+found", FileKind::File),
    ];
    for (path, entries, hidden) in [
        ("", &root[..], &[".git", "lost+found", ".env"][..]),
        ("notes", &notes[..], &[".obsidian"][..]),
    ] {
        received.lock().unwrap().clear();
        client.dispatch(Intent::ListFiles {
            home: cloud.to_string(),
            path: path.to_owned(),
        });
        let request = listing_asked(&received).await;
        let entries = entries
            .iter()
            .map(|&(name, kind)| FileEntry {
                name: name.to_owned(),
                kind,
                size: None,
            })
            .collect();
        let outcome = FilesOutcome::Listed {
            path: path.to_owned(),
            entries,
            more: false,
            share: None,
            read_only: false,
        };
        sends
            .lock()
            .unwrap()
            .push(ToClient::Files { request, outcome });
        let marked = |w: &Watch| match shown(w, cloud).0 {
            Some(FolderState::Listed { entries, .. }) => entries
                .iter()
                .filter(|entry| entry.hidden)
                .map(|entry| entry.name.clone())
                .eq(hidden.iter().map(|&name| name.to_owned())),
            _ => false,
        };
        watch.until(&format!("{path:?} listed"), marked).await;
    }
}

/// On a computer, a folder shows the shared folder that holds it and whether
/// it may change: as the home answers, and while it loads or if it fails, as
/// the folder it replaced implies. An answer that says neither, as an older
/// home's, reads as a cloud home's.
#[tokio::test]
async fn shows_the_shared_folder_that_holds_a_folder() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let (received, sends) = lexebot_heard(&platform, &client, home);
    watch.until("online", online(home)).await;
    let folder = |w: &Watch| -> Option<FolderView> {
        let shown = w.homes.iter().find(|h| h.id == home.to_string())?;
        shown.files.folder.clone()
    };
    // Lists `path`; waits until it loads, in `share` as it implies, and
    // answers `outcome`, which shows in `share` after.
    let mut step = async |path: &str,
                          loading: Option<&str>,
                          outcome: FilesOutcome,
                          after: FolderView| {
        received.lock().unwrap().clear();
        client.dispatch(Intent::ListFiles {
            home: home.to_string(),
            path: path.to_owned(),
        });
        let request = listing_asked(&received).await;
        let loading = FolderView {
            path: path.to_owned(),
            share: loading.map(str::to_owned),
            state: FolderState::Loading,
            copy: None,
        };
        watch
            .until(path, |w| folder(w).as_ref() == Some(&loading))
            .await;
        let answer = ToClient::Files { request, outcome };
        sends.lock().unwrap().push(answer);
        let after = |w: &Watch| folder(w).as_ref() == Some(&after);
        watch.until(&format!("{path} answered"), after).await;
    };
    // A listing of the folders `dirs`, as the home answers it and as it
    // shows.
    let listed = |path: &str, share: Option<&str>, read_only, dirs: &[&str]| {
        let share = share.map(str::to_owned);
        let entries = dirs.iter().map(|&name| FileEntry {
            name: name.to_owned(),
            kind: FileKind::Dir,
            size: None,
        });
        let outcome = FilesOutcome::Listed {
            path: path.to_owned(),
            entries: entries.collect(),
            more: false,
            share: share.clone(),
            read_only,
        };
        let entries = dirs.iter().map(|&name| FileEntryView {
            name: name.to_owned(),
            kind: crate::files::FileKind::Dir,
            size: None,
            hidden: false,
            kept: false,
        });
        let state = FolderState::Listed {
            entries: entries.collect(),
            more: false,
            read_only,
        };
        let after = FolderView {
            path: path.to_owned(),
            share,
            state,
            copy: None,
        };
        (outcome, after)
    };

    let shares = ["~/lexebot", "~/code", "~/code/lib"];
    let (outcome, after) = listed("", None, true, &shares);
    step("", None, outcome, after).await;

    // The deepest shared folder that holds it.
    let src = "~/code/lib/src";
    let (outcome, after) = listed(src, Some("~/code/lib"), true, &[]);
    step(src, Some("~/code/lib"), outcome, after).await;

    // Kept up to the shared folder, and through a failure.
    let why = "~/code/lib is not in a folder this computer shares.";
    let outcome = FilesOutcome::Failed {
        why: why.to_owned(),
    };
    let after = FolderView {
        path: "~/code/lib".to_owned(),
        share: Some("~/code/lib".to_owned()),
        state: FolderState::Failed {
            why: why.to_owned(),
        },
        copy: None,
    };
    step("~/code/lib", Some("~/code/lib"), outcome, after).await;

    // Out of it, the trail knows no shared folder until the home says.
    let (outcome, after) = listed("~/code", Some("~/code"), false, &[]);
    step("~/code", None, outcome, after).await;

    // An older home's answer, which says neither.
    let json = r#"{"kind":"listed","path":"notes","entries":[],"more":false}"#;
    let outcome = serde_json::from_str::<FilesOutcome>(json).unwrap();
    let (_, after) = listed("notes", None, false, &[]);
    step("notes", None, outcome, after).await;
}

/// A computer's files, as a `lexebot` that takes calls serves them: a file
/// or folder by path, with no `/` at the end.
#[derive(Default)]
pub(super) struct Disk {
    pub files: BTreeMap<String, Vec<u8>>,
    folders: BTreeSet<String>,
    /// The uploads under way, and the bytes each took.
    uploads: BTreeMap<String, Vec<u8>>,
    /// Fails a piece that would take an upload past this many bytes.
    room: Option<u64>,
    /// Answers nothing.
    silent: bool,
}

impl Disk {
    /// The answer to `message`, if about files.
    fn answer(&mut self, message: &ToHome) -> Option<ToClient> {
        if self.silent {
            return None;
        }
        let failed = |why: &str| why.to_owned();
        let changed = |result: Result<(), String>| match result {
            Ok(()) => FileChangedOutcome::Done,
            Err(why) => FileChangedOutcome::Failed { why },
        };
        let answer = match message.clone() {
            ToHome::ListFiles { request, path } => {
                let under = match path.is_empty() {
                    true => String::new(),
                    false => format!("{path}/"),
                };
                let entries = self.files.iter().filter_map(|(at, data)| {
                    let name = at.strip_prefix(&under)?.to_owned();
                    let (kind, size) = (FileKind::File, data.len() as u64);
                    let size = Some(size);
                    let entry = FileEntry { name, kind, size };
                    (!entry.name.contains('/')).then_some(entry)
                });
                let outcome = FilesOutcome::Listed {
                    entries: entries.collect(),
                    path,
                    more: false,
                    share: None,
                    read_only: false,
                };
                ToClient::Files { request, outcome }
            }
            ToHome::ReadFile { request, path } => {
                let (data, limit) = (self.files.get(&path), MAX_FILE_LEN);
                let size = data.map_or(0, |data| data.len() as u64);
                let outcome = match data.cloned() {
                    Some(_) if size > limit =>
                        FileOutcome::TooLarge { size, limit },
                    Some(data) => FileOutcome::Read { path, size, data },
                    None => FileOutcome::Failed {
                        why: failed("No such file."),
                    },
                };
                ToClient::File { request, outcome }
            }
            ToHome::ReadFileRange {
                request,
                path,
                offset,
                len,
                refresh: _,
            } => {
                let outcome = match self.files.get(&path) {
                    Some(data) => {
                        let size = data.len() as u64;
                        let range = offset.min(size)..(offset + len).min(size);
                        let data = data
                            [range.start as usize..range.end as usize]
                            .to_vec();
                        FileRangeOutcome::Read { offset, size, data }
                    }
                    None => FileRangeOutcome::Failed {
                        why: failed("No such file."),
                    },
                };
                ToClient::FileRange { request, outcome }
            }
            ToHome::WriteFile {
                request,
                path,
                upload,
                offset,
                data,
                last,
                replace,
            } => {
                let upload = upload.to_string();
                let written = self.write(&path, &upload, offset, data, replace);
                let outcome = match written {
                    Err(why) => {
                        self.uploads.remove(&upload);
                        FileWrittenOutcome::Failed { why }
                    }
                    Ok(_)
                        if last
                            && !replace
                            && self.files.contains_key(&path) =>
                    {
                        self.uploads.remove(&upload);
                        let why = failed("Something is already there.");
                        FileWrittenOutcome::Failed { why }
                    }
                    Ok(taken) => {
                        if last {
                            let data = self.uploads.remove(&upload).unwrap();
                            self.files.insert(path, data);
                        }
                        FileWrittenOutcome::Written { taken }
                    }
                };
                ToClient::FileWritten { request, outcome }
            }
            ToHome::MakeFolder { request, path } => ToClient::FileChanged {
                request,
                outcome: changed(match self.folders.insert(path) {
                    true => Ok(()),
                    false => Err(failed("Something is already there.")),
                }),
            },
            ToHome::RenameFile { request, from, to } => ToClient::FileChanged {
                request,
                outcome: changed(match self.files.contains_key(&to) {
                    true => Err(failed("Something is already there.")),
                    false => match self.files.remove(&from) {
                        Some(data) => {
                            self.files.insert(to, data);
                            Ok(())
                        }
                        None => Err(failed("No such file or folder.")),
                    },
                }),
            },
            ToHome::RemoveFile {
                request,
                path,
                recursive,
            } => {
                let under = format!("{path}/");
                let holds = self.files.keys().any(|at| at.starts_with(&under));
                let result = match (self.folders.contains(&path), holds) {
                    (true, true) if !recursive =>
                        Err(failed("This folder isn't empty.")),
                    (true, _) => {
                        self.folders.remove(&path);
                        self.files.retain(|at, _| !at.starts_with(&under));
                        Ok(())
                    }
                    (false, _) => match self.files.remove(&path) {
                        Some(_) => Ok(()),
                        None => Err(failed("No such file or folder.")),
                    },
                };
                ToClient::FileChanged {
                    request,
                    outcome: changed(result),
                }
            }
            _ => return None,
        };
        Some(answer)
    }

    /// Takes `data` at `offset` of upload `upload` of the file at `path`,
    /// which may `replace` one there; the bytes the upload then holds.
    fn write(
        &mut self,
        path: &str,
        upload: &str,
        offset: u64,
        data: Vec<u8>,
        replace: bool,
    ) -> Result<u64, String> {
        if offset == 0 && !replace && self.files.contains_key(path) {
            return Err("Something is already there.".to_owned());
        }
        let taken = self.uploads.entry(upload.to_owned()).or_default();
        if taken.len() as u64 != offset {
            return Err("A piece came out of order.".to_owned());
        }
        taken.extend(data);
        let taken = taken.len() as u64;
        match self.room {
            Some(room) if taken > room => Err("The disk is full.".to_owned()),
            _ => Ok(taken),
        }
    }
}

/// Brings the cloud home's `lexebot` up, taking calls and watching files if
/// `takes_calls`, and serving `disk`, then waits until it is online; returns
/// its id, as its view names it.
pub(super) async fn serving(
    platform: &TestPlatform,
    client: &Client,
    watch: &mut Watch,
    takes_calls: bool,
    disk: &Arc<Mutex<Disk>>,
) -> String {
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let status = ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox: None,
        lexebot: None,
        update: None,
        halted: None,
        disk: None,
        changes_files: takes_calls,
        watches_files: takes_calls,
        enclaves: None,
    };
    lexebot_greets(platform, client, cloud, vec![status]);
    let disk = disk.clone();
    platform.servers().lexebots.get_mut(&cloud).unwrap().answer =
        Some(Arc::new(move |message| {
            disk.lock().unwrap().answer(message)
        }));
    let changes = |w: &Watch| {
        w.homes
            .iter()
            .any(|h| h.id == cloud.to_string() && h.files.changes_files)
    };
    match takes_calls {
        true => watch.until("taking calls", changes).await,
        false => watch.until("online", online(cloud)).await,
    }
    cloud.to_string()
}

/// `len` bytes that differ from one range to the next.
pub(super) fn bytes(len: usize) -> Vec<u8> {
    (0..len).map(|at| (at % 251) as u8).collect()
}

/// A file over two ranges long downloads in three, each with the file's
/// size; one that isn't there fails.
#[tokio::test]
async fn downloads_a_file_by_ranges() {
    let (client, platform, mut watch) = signed_up().await;
    let disk = Arc::new(Mutex::new(Disk::default()));
    let file = bytes(2 * MAX_FILE_CHUNK_LEN as usize + 1000);
    let path = "recording.wav".to_owned();
    disk.lock()
        .unwrap()
        .files
        .insert(path.clone(), file.clone());
    let home = serving(&platform, &client, &mut watch, true, &disk).await;

    let mut read = Vec::new();
    let mut ranges = 0;
    while read.len() < file.len() {
        let offset = read.len() as u64;
        let range = client
            .read_file_range(home.clone(), path.clone(), offset, u64::MAX)
            .await
            .unwrap();
        assert_eq!((range.offset, range.size), (offset, file.len() as u64));
        assert!(range.data.len() as u64 <= MAX_FILE_CHUNK_LEN);
        read.extend(range.data);
        ranges += 1;
    }
    assert_eq!((ranges, read == file), (3, true));

    let missing = "missing.wav".to_owned();
    let error = client
        .read_file_range(home, missing, 0, MAX_FILE_CHUNK_LEN)
        .await
        .unwrap_err();
    assert_eq!(error.message, "No such file.");
}

/// A file uploads in three pieces, which become the file at the last. An
/// upload that fails midway leaves nothing, and says why; one onto a file
/// that is there fails unless it may replace it.
#[tokio::test]
async fn uploads_a_file_in_pieces() {
    let (client, platform, mut watch) = signed_up().await;
    let disk = Arc::new(Mutex::new(Disk::default()));
    let home = serving(&platform, &client, &mut watch, true, &disk).await;
    let piece = MAX_FILE_CHUNK_LEN as usize;
    let file = bytes(2 * piece + 1000);
    let upload = async |path: &str, replace: bool| {
        let mut id = None;
        for (i, data) in file.chunks(piece).enumerate() {
            let last = (i + 1) * piece >= file.len();
            let written = client
                .write_file(
                    home.clone(),
                    path.to_owned(),
                    id.clone(),
                    (i * piece) as u64,
                    data.to_vec(),
                    last,
                    replace,
                )
                .await?;
            assert_eq!(written.taken, (i * piece + data.len()) as u64);
            id = Some(written.upload);
        }
        Ok::<_, ErrorView>(())
    };

    upload("notes/report.pdf", false).await.unwrap();
    {
        let disk = disk.lock().unwrap();
        assert_eq!(disk.files["notes/report.pdf"], file);
        assert!(disk.uploads.is_empty());
    }

    let error = upload("notes/report.pdf", false).await.unwrap_err();
    assert_eq!(error.message, "Something is already there.");
    upload("notes/report.pdf", true).await.unwrap();

    disk.lock().unwrap().room = Some(piece as u64 + 1);
    let error = upload("notes/big.bin", false).await.unwrap_err();
    assert_eq!(error.message, "The disk is full.");
    let disk = disk.lock().unwrap();
    assert!(!disk.files.contains_key("notes/big.bin"));
    assert!(disk.uploads.is_empty());
}

/// A cancelled upload is told to the home, which drops it.
#[tokio::test]
async fn cancels_an_upload() {
    let (client, platform, mut watch) = signed_up().await;
    let disk = Arc::new(Mutex::new(Disk::default()));
    let home = serving(&platform, &client, &mut watch, true, &disk).await;
    let path = "notes/a.bin".to_owned();
    let written = client
        .write_file(home.clone(), path, None, 0, bytes(10), false, false)
        .await
        .unwrap();
    client.cancel_upload(home, written.upload.clone());
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let received = platform.servers().lexebots[&cloud].received.clone();
    let cancelled = async || {
        let received = received.lock().unwrap();
        received.iter().any(|message| {
            matches!(
                message,
                ToHome::WriteCancel { upload }
                    if upload.to_string() == written.upload
            )
        })
    };
    poll_until("the cancel", cancelled).await;
}

/// A folder is made, a file renamed and a folder removed, each as the home
/// says; and each fails as the home says.
#[tokio::test]
async fn makes_renames_and_removes() {
    let (client, platform, mut watch) = signed_up().await;
    let disk = Arc::new(Mutex::new(Disk::default()));
    disk.lock()
        .unwrap()
        .files
        .insert("data.csv".to_owned(), bytes(3));
    let home = serving(&platform, &client, &mut watch, true, &disk).await;
    let message = |result: Result<(), ErrorView>| result.unwrap_err().message;

    let notes = "notes".to_owned();
    client
        .make_folder(home.clone(), notes.clone())
        .await
        .unwrap();
    let made = client.make_folder(home.clone(), notes.clone()).await;
    assert_eq!(message(made), "Something is already there.");

    let (from, to) = ("data.csv".to_owned(), "notes/data.csv".to_owned());
    client
        .rename_file(home.clone(), from.clone(), to.clone())
        .await
        .unwrap();
    let renamed = client.rename_file(home.clone(), from, to + ".old").await;
    assert_eq!(message(renamed), "No such file or folder.");

    let removed = client.remove_file(home.clone(), notes.clone(), false).await;
    assert_eq!(message(removed), "This folder isn't empty.");
    client.remove_file(home, notes, true).await.unwrap();
    let disk = disk.lock().unwrap();
    assert!(disk.files.is_empty() && disk.folders.is_empty());
}

/// A call fails at once to a home out of reach, and to one whose status
/// doesn't say it takes calls, as one too old to know them; a call the home
/// never answers fails after a while, and one in flight fails as the session
/// ends.
#[tokio::test]
async fn fails_where_no_answer_can_come() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let home = cloud.to_string();
    let message = |result: Result<(), ErrorView>| result.unwrap_err().message;
    let make = |path: &str| client.make_folder(home.clone(), path.to_owned());

    assert_eq!(
        message(make("a").await),
        "This computer isn't online, so its files can't be reached now.",
    );

    let disk = Arc::new(Mutex::new(Disk::default()));
    serving(&platform, &client, &mut watch, false, &disk).await;
    assert_eq!(
        message(make("a").await),
        "This computer needs an update before files can be changed there.",
    );
    let read = client.read_file_range(home.clone(), "a".to_owned(), 0, 1);
    assert_eq!(
        read.await.unwrap_err().message,
        "This computer needs an update before large files can be opened or \
         downloaded there.",
    );
    assert!(disk.lock().unwrap().folders.is_empty());

    // Its session ends, and the next status says it takes calls.
    platform.servers().lexebots.remove(&cloud);
    let away = |w: &Watch| !online(cloud)(w);
    watch.until("away", away).await;
    serving(&platform, &client, &mut watch, true, &disk).await;
    disk.lock().unwrap().silent = true;
    assert_eq!(
        message(make("a").await),
        "This computer didn't answer in time. Try again.",
    );

    let made = make("b");
    let gone = async {
        let received = platform.servers().lexebots[&cloud].received.clone();
        let asked = async || {
            let received = received.lock().unwrap();
            received.iter().any(
                |m| matches!(m, ToHome::MakeFolder { path, .. } if path == "b"),
            )
        };
        poll_until("asked", asked).await;
        platform.servers().lexebots.remove(&cloud);
    };
    let (made, ()) = tokio::join!(made, gone);
    assert_eq!(
        message(made),
        "The connection to this computer broke. Try again.",
    );
}
