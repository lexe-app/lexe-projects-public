//! A home's files: what this device asks goes in the home's session, once
//! open, and fails if the home never answers. A call goes at once to a home
//! that takes it, and fails otherwise.

use std::collections::BTreeSet;

use lexe_bot_core::{
    ids::FileHash,
    session::{
        FileAfter, FileChangedOutcome, FileEntry, FileKind, FileOutcome,
        FileRangeOutcome, FileTrashedOutcome, FileWrittenOutcome, FilesOutcome,
        MAX_FILE_CHUNK_LEN, MAX_FILE_ENTRIES, MAX_FILE_LEN, TrashEntry,
        TrashListedOutcome, TrashRestoredOutcome,
    },
};

use super::*;
use crate::files::{
    FileEntryView, FileState, FolderState, FolderView, TrashEntryView,
    TrashState,
};

/// What `home`'s folder and file show.
fn shown(w: &Watch, home: HomeId) -> (Option<FolderState>, Option<FileState>) {
    let shown = w.homes.iter().find(|h| h.id == home.to_string());
    let files = shown.map(|home| home.files.clone()).unwrap_or_default();
    let folder = files.folder.map(|folder| folder.state);
    (folder, files.file.map(|file| file.state))
}

/// Waits until `received` holds a `list_files`; returns its request.
async fn listing_asked(received: &Mutex<Vec<ToHome>>) -> u64 {
    nth_listing(received, 1).await.0
}

/// Waits until `received` holds `n` `list_files`; returns the request and
/// `after` of the `n`th.
async fn nth_listing(
    received: &Mutex<Vec<ToHome>>,
    n: usize,
) -> (u64, Option<FileAfter>) {
    for _ in 0..500 {
        if let Some(asked) = listings(received).into_iter().nth(n - 1) {
            return asked;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("No listing {n} asked");
}

/// The request and `after` of each `list_files` in `received`.
fn listings(received: &Mutex<Vec<ToHome>>) -> Vec<(u64, Option<FileAfter>)> {
    let received = received.lock().unwrap();
    let asked = received.iter().filter_map(|message| match message {
        ToHome::ListFiles { request, after, .. } =>
            Some((*request, after.clone())),
        _ => None,
    });
    asked.collect()
}

#[tokio::test(start_paused = true)]
async fn only_a_ui_showing_links_announces_a_share_receiver() {
    for shows_shared_links in [false, true] {
        let mut config = config();
        if shows_shared_links {
            config.shows_shared_links = true;
        }
        let (client, platform) = client_with(config);
        let (client, platform, mut watch) =
            sign_up_shown(client, platform).await;
        let cloud = *platform.servers().homes.keys().next().unwrap();
        let home = cloud.to_string();
        let mut greeting = FakeLexebot::greeting();
        let ToClient::Status {
            shares_files,
            changes_files,
            ..
        } = &mut greeting[0]
        else {
            panic!("Expected a status");
        };
        *shares_files = true;
        *changes_files = true;
        lexebot_greets(&platform, &client, cloud, greeting);
        let received = platform.servers().lexebots[&cloud].received.clone();

        watch
            .until("the home's file abilities", |watch| {
                watch
                    .homes
                    .iter()
                    .any(|h| h.id == home && h.files.changes_files)
            })
            .await;
        let shown = watch.homes.iter().find(|h| h.id == home).unwrap();
        assert_eq!(shown.shares_files, shows_shared_links);

        let path = "notes/first.md".to_owned();
        client.dispatch(Intent::ShareFile {
            home: home.clone(),
            path: path.clone(),
        });
        if shows_shared_links {
            poll_until("the Files share request", async || {
                received
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|message| matches!(message, ToHome::ShareFile { .. }))
            })
            .await;
            let received = received.lock().unwrap();
            let mut shares = received.iter().filter(|message| {
                matches!(
                    message,
                    ToHome::ShareReceiver | ToHome::ShareFile { .. }
                )
            });
            assert!(matches!(shares.next(), Some(ToHome::ShareReceiver)));
            assert!(matches!(
                shares.next(),
                Some(ToHome::ShareFile { path: asked, .. }) if asked == &path
            ));
            assert!(shares.next().is_none());
        } else {
            watch
                .until("the share refusal", |watch| {
                    watch.errors.iter().any(|error| {
                        error.message
                            == "File sharing is unavailable on this home."
                    })
                })
                .await;
            client.dispatch(Intent::ListFiles {
                home,
                path: "notes".to_owned(),
            });
            listing_asked(&received).await;
            assert!(!received.lock().unwrap().iter().any(|message| {
                matches!(
                    message,
                    ToHome::ShareReceiver | ToHome::ShareFile { .. }
                )
            }));
        }
    }
}

/// A folder asked of a home out of reach goes once its session opens, and
/// wakes nothing. An answer to another request changes nothing. A file the
/// home never answers for fails, as from a home too old to know the
/// request.
#[tokio::test(start_paused = true)]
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
        after: None,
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
    let why = "This computer didn't answer. The lexebot on this computer \
               may be too old to show files."
        .to_owned();
    let failed = Some(FileState::Failed { why });
    watch
        .until("unanswered", |w| shown(w, cloud).1 == failed)
        .await;
}

/// A listing marks what a person didn't put there: a name that begins with
/// `.` in any folder, and `lost+found` at the home's root alone.
#[tokio::test(start_paused = true)]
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
            after: None,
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
#[tokio::test(start_paused = true)]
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
            trashes: false,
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
            after: None,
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
            trashes: false,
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
        trashes: false,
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

/// The names of `n` files, in the order a home lists them.
pub(super) fn file_names(n: usize) -> Vec<String> {
    (0..n).map(|n| format!("file-{n:05}")).collect()
}

/// A disk whose folder `big` holds the files `names`.
fn big_disk(names: &[String]) -> Arc<Mutex<Disk>> {
    let files = names.iter().map(|name| (format!("big/{name}"), Vec::new()));
    let disk = Disk {
        files: files.collect(),
        ..Disk::default()
    };
    Arc::new(Mutex::new(disk))
}

/// A part of `big`'s listing, of the files `names`, after `after`.
fn part(
    names: &[String],
    more: bool,
    after: Option<FileAfter>,
) -> FilesOutcome {
    let entries = names.iter().map(|name| FileEntry {
        name: name.clone(),
        kind: FileKind::File,
        size: Some(0),
    });
    FilesOutcome::Listed {
        path: "big".to_owned(),
        entries: entries.collect(),
        more,
        share: None,
        read_only: false,
        after,
    }
}

/// What a listing goes on from after the file `name`.
fn after(name: &str) -> Option<FileAfter> {
    Some(FileAfter {
        name: name.to_owned(),
        dir: false,
    })
}

/// Has the home answer `list_files` `request` with `outcome`.
fn answer(sends: &Mutex<Vec<ToClient>>, request: u64, outcome: FilesOutcome) {
    sends
        .lock()
        .unwrap()
        .push(ToClient::Files { request, outcome });
}

/// Lists `big` on `home`.
fn list_big(client: &Client, home: HomeId) {
    client.dispatch(Intent::ListFiles {
        home: home.to_string(),
        path: "big".to_owned(),
    });
}

/// Waits until `home`'s folder shows the files `names`, and `more`; fails
/// if it shows anything else first, but that it loads.
async fn until_whole(
    watch: &mut Watch,
    home: HomeId,
    names: &[String],
    more: bool,
) {
    let whole = |w: &Watch| match shown(w, home).0 {
        None | Some(FolderState::Loading) => false,
        Some(FolderState::Listed {
            entries, more: m, ..
        }) => {
            let shown = entries.iter().map(|entry| entry.name.as_str());
            let whole = shown.eq(names.iter().map(String::as_str));
            assert!(whole && m == more, "Shown: {} entries", entries.len());
            true
        }
        Some(state) => panic!("Shown: {state:?}"),
    };
    watch.until("the whole folder", whole).await;
}

/// A folder of more than a message lists shows nothing new until its last
/// part is in, then all of it, in order: each part asked for after the last
/// entry of the part before.
#[tokio::test(start_paused = true)]
async fn shows_a_folder_once_all_its_parts_are_in() {
    let (client, platform, mut watch) = signed_up().await;
    let names = file_names(2345);
    let disk = big_disk(&names);
    let cloud = serving(&platform, &client, &mut watch, false, &disk).await;
    let cloud = cloud.parse::<HomeId>().unwrap();
    list_big(&client, cloud);
    until_whole(&mut watch, cloud, &names, false).await;

    let received = platform.servers().lexebots[&cloud].received.clone();
    let asked = listings(&received).into_iter().map(|(_, after)| after);
    let expected = [None, after(&names[999]), after(&names[1999])];
    assert!(asked.eq(expected));
}

/// A folder of more than a client shows, 10,000 entries, shows that many,
/// and that it holds more, from ten parts and no eleventh.
#[tokio::test(start_paused = true)]
async fn stops_at_the_most_a_folder_shows() {
    let (client, platform, mut watch) = signed_up().await;
    let most = 10 * MAX_FILE_ENTRIES;
    let names = file_names(most + 500);
    let disk = big_disk(&names);
    let cloud = serving(&platform, &client, &mut watch, false, &disk).await;
    let cloud = cloud.parse::<HomeId>().unwrap();
    list_big(&client, cloud);
    until_whole(&mut watch, cloud, &names[..most], true).await;

    tokio::time::sleep(Duration::from_millis(100)).await;
    let received = platform.servers().lexebots[&cloud].received.clone();
    assert_eq!(listings(&received).len(), 10);
}

/// A home older than `after` lists from the start whatever is asked, and
/// echoes none: the folder shows its first part, and that it holds more,
/// once the second part says so, with no entry twice.
#[tokio::test(start_paused = true)]
async fn shows_an_older_homes_first_part() {
    let (client, platform, mut watch) = signed_up().await;
    let names = file_names(2345);
    let disk = big_disk(&names);
    disk.lock().unwrap().from_start = true;
    let cloud = serving(&platform, &client, &mut watch, false, &disk).await;
    let cloud = cloud.parse::<HomeId>().unwrap();
    list_big(&client, cloud);
    until_whole(&mut watch, cloud, &names[..1000], true).await;

    let received = platform.servers().lexebots[&cloud].received.clone();
    let asked = listings(&received).into_iter().map(|(_, after)| after);
    assert!(asked.eq([None, after(&names[999])]));
}

/// A folder listed again while its parts gather starts over, and a late
/// answer to the request before changes nothing.
#[tokio::test(start_paused = true)]
async fn a_relist_starts_the_parts_over() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    let names = file_names(2345);
    list_big(&client, cloud);
    let (first, _) = nth_listing(&received, 1).await;
    answer(&sends, first, part(&names[..1000], true, None));
    let (second, _) = nth_listing(&received, 2).await;

    // The page lists it again, and the second part comes late.
    list_big(&client, cloud);
    let (again, asked) = nth_listing(&received, 3).await;
    assert_eq!(asked, None);
    let late = part(&names[1000..2000], true, after(&names[999]));
    answer(&sends, second, late);
    answer(&sends, again, part(&names[..1000], true, None));
    let (last, asked) = nth_listing(&received, 4).await;
    assert_eq!(asked, after(&names[999]));
    let rest = part(&names[1000..], false, after(&names[999]));
    answer(&sends, last, rest);
    until_whole(&mut watch, cloud, &names, false).await;
    assert_eq!(listings(&received).len(), 4);
}

/// A part that fails fails the folder, which shows nothing of the parts
/// before.
#[tokio::test(start_paused = true)]
async fn a_failed_part_fails_the_folder() {
    let (client, platform, mut watch) = signed_up().await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let (received, sends) = lexebot_heard(&platform, &client, cloud);
    watch.until("online", online(cloud)).await;
    let names = file_names(2345);
    list_big(&client, cloud);
    let request = listing_asked(&received).await;
    answer(&sends, request, part(&names[..1000], true, None));
    let (request, _) = nth_listing(&received, 2).await;
    let why = "No such folder.".to_owned();
    let failed = FilesOutcome::Failed { why: why.clone() };
    answer(&sends, request, failed);

    let failed = |w: &Watch| match shown(w, cloud).0 {
        Some(FolderState::Listed { .. }) => panic!("A part showed"),
        Some(FolderState::Failed { why: shown }) => shown == why,
        _ => false,
    };
    watch.until("the failure", failed).await;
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
    pub room: Option<u64>,
    /// What it answers each read of a file whole, in place of the file.
    pub reads_as: Option<FileOutcome>,
    /// Answers nothing.
    pub silent: bool,
    /// Falls silent as a file is written, which it doesn't answer.
    pub silent_once_written: bool,
    /// Its home is too old to check a save's base, as its status says.
    pub unchecked: bool,
    /// Its home runs without its computer, so without files, as its status
    /// says.
    pub no_computer: bool,
    /// What is in its Trash, each file's entry with its bytes, oldest
    /// first.
    trash: Vec<(TrashEntry, Vec<u8>)>,
    /// Its home has no Trash, as its status says.
    no_trash: bool,
    /// Lists as a home older than `after` does: from the start whatever is
    /// asked, echoing none.
    from_start: bool,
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
            ToHome::ListFiles {
                request,
                path,
                after,
            } => {
                let under = match path.is_empty() {
                    true => String::new(),
                    false => format!("{path}/"),
                };
                let after = after.filter(|_| !self.from_start);
                let entries = self.files.iter().filter_map(|(at, data)| {
                    let name = at.strip_prefix(&under)?.to_owned();
                    let (kind, size) = (FileKind::File, data.len() as u64);
                    let size = Some(size);
                    let entry = FileEntry { name, kind, size };
                    (!entry.name.contains('/')).then_some(entry)
                });
                // Files alone, which sort by name.
                let before = |entry: &FileEntry| {
                    after.as_ref().is_some_and(|after| entry.name <= after.name)
                };
                let mut entries =
                    entries.skip_while(before).collect::<Vec<_>>();
                let more = entries.len() > MAX_FILE_ENTRIES;
                entries.truncate(MAX_FILE_ENTRIES);
                let outcome = FilesOutcome::Listed {
                    entries,
                    path,
                    more,
                    share: None,
                    read_only: false,
                    after,
                };
                ToClient::Files { request, outcome }
            }
            ToHome::ReadFile { request, path } => {
                let (data, limit) = (self.files.get(&path), MAX_FILE_LEN);
                let size = data.map_or(0, |data| data.len() as u64);
                let outcome = match data.cloned() {
                    _ if self.reads_as.is_some() =>
                        self.reads_as.clone().unwrap(),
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
                base,
            } => {
                let upload = upload.to_string();
                let replace = replace || base.is_some();
                let written = self.write(&path, &upload, offset, data, replace);
                let found = self.files.get(&path);
                let found = found.map(|data| FileHash::of(data));
                let outcome = match written {
                    Ok(_) if last && base.is_some() && found != base => {
                        self.uploads.remove(&upload);
                        let why = failed("This file changed.");
                        FileWrittenOutcome::Changed { why }
                    }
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
                            self.silent = self.silent_once_written;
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
            ToHome::TrashFile { request, path } => {
                let outcome = match self.files.remove(&path) {
                    Some(data) => {
                        let (from, name) = path.rsplit_once('/').unwrap();
                        let entry = TrashEntry {
                            id: name.to_owned(),
                            name: name.to_owned(),
                            from: from.to_owned(),
                            deleted: 1_700_000_000,
                            folder: false,
                        };
                        self.trash.push((entry.clone(), data));
                        FileTrashedOutcome::Done { entry }
                    }
                    None => FileTrashedOutcome::Failed {
                        why: failed("No such file or folder."),
                    },
                };
                ToClient::FileTrashed { request, outcome }
            }
            ToHome::ListTrash { request } => {
                let entries = self.trash.iter().rev();
                let entries = entries.map(|(entry, _)| entry.clone());
                let outcome = TrashListedOutcome::Listed {
                    entries: entries.collect(),
                };
                ToClient::TrashListed { request, outcome }
            }
            ToHome::RestoreTrash { request, id } => {
                let at = self.trash.iter().position(|(e, _)| e.id == id);
                let outcome = match at.map(|at| self.trash.remove(at)) {
                    Some((entry, data)) => {
                        let path = format!("{}/{}", entry.from, entry.name);
                        self.files.insert(path.clone(), data);
                        TrashRestoredOutcome::Done { path }
                    }
                    None => TrashRestoredOutcome::Failed {
                        why: failed("This file or folder isn't in the Trash."),
                    },
                };
                ToClient::TrashRestored { request, outcome }
            }
            ToHome::DeleteTrash { request, id } => {
                let before = self.trash.len();
                self.trash
                    .retain(|(e, _)| id.as_ref().is_some_and(|id| *id != e.id));
                let result = match (id, self.trash.len() < before) {
                    (Some(_), false) =>
                        Err(failed("This file or folder isn't in the Trash.")),
                    _ => Ok(()),
                };
                ToClient::FileChanged {
                    request,
                    outcome: changed(result),
                }
            }
            _ => return None,
        };
        (!self.silent).then_some(answer)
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
    let no_computer = disk.lock().unwrap().no_computer;
    let takes_calls = takes_calls && !no_computer;
    let status = ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox: None,
        lexebot: None,
        update: None,
        halted: None,
        disk: None,
        changes_files: takes_calls,
        checks_writes: takes_calls && !disk.lock().unwrap().unchecked,
        watches_files: takes_calls,
        has_trash: takes_calls && !disk.lock().unwrap().no_trash,
        sets_secret_uses: false,
        stops_through: false,
        sets_effort: false,
        selects_model: false,
        shares_files: false,
        enforces_tee_only: false,
        incognito: false,
        no_computer,
        privacy_edit: None,
        reaches_outside_tee: false,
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
#[tokio::test(start_paused = true)]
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
#[tokio::test(start_paused = true)]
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
#[tokio::test(start_paused = true)]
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
#[tokio::test(start_paused = true)]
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

/// A file goes to the Trash and back, and is deleted from it for good, one
/// or all, each as the home says; the Trash lists newest first, and what is
/// in the home folder alone goes there. A home whose status doesn't say it
/// has a Trash is asked none of this.
#[tokio::test(start_paused = true)]
async fn moves_files_to_the_trash_and_back() {
    let (client, platform, mut watch) = signed_up().await;
    let disk = Arc::new(Mutex::new(Disk::default()));
    for path in ["notes/plan.md", "notes/old.md"] {
        disk.lock().unwrap().files.insert(path.to_owned(), bytes(3));
    }
    let home = serving(&platform, &client, &mut watch, true, &disk).await;
    let cloud = home.parse::<HomeId>().unwrap();
    let path = |path: &str| path.to_owned();
    let files = |w: &Watch| {
        let home = w.homes.iter().find(|h| h.id == cloud.to_string());
        home.unwrap().files.clone()
    };
    assert!(files(&watch).has_trash);

    // The home folder trashes; elsewhere doesn't.
    for (folder, trashes) in [("notes", true), ("", true), ("/tmp", false)] {
        let (home, path) = (home.clone(), path(folder));
        client.dispatch(Intent::ListFiles { home, path });
        let shown = |w: &Watch| {
            let folder = files(w).folder.filter(|f| f.path == folder);
            folder.is_some_and(|f| !matches!(f.state, FolderState::Loading))
        };
        watch.until(folder, shown).await;
        assert_eq!(files(&watch).folder.unwrap().trashes, trashes, "{folder}");
    }

    let entry = |name: &str| TrashEntryView {
        id: name.to_owned(),
        name: name.to_owned(),
        from: "notes".to_owned(),
        deleted_at: 1_700_000_000_000,
        folder: false,
    };
    let trashed = client.trash_file(home.clone(), path("notes/plan.md"));
    assert_eq!(trashed.await.unwrap(), entry("plan.md"));
    let trashed = client.trash_file(home.clone(), path("notes/plan.md"));
    assert_eq!(
        trashed.await.unwrap_err().message,
        "No such file or folder."
    );
    client
        .trash_file(home.clone(), path("notes/old.md"))
        .await
        .unwrap();
    client.dispatch(Intent::ListTrash { home: home.clone() });
    let listed = TrashState::Listed {
        entries: vec![entry("old.md"), entry("plan.md")],
    };
    watch
        .until("the trash", |w| files(w).trash.as_ref() == Some(&listed))
        .await;

    let back = client.restore_trash(home.clone(), path("plan.md")).await;
    assert_eq!(back.unwrap(), "notes/plan.md");
    let back = client.restore_trash(home.clone(), path("plan.md")).await;
    assert_eq!(
        back.unwrap_err().message,
        "This file or folder isn't in the Trash."
    );
    assert!(disk.lock().unwrap().files.contains_key("notes/plan.md"));
    client
        .trash_file(home.clone(), path("notes/plan.md"))
        .await
        .unwrap();
    client
        .delete_trash(home.clone(), path("old.md"))
        .await
        .unwrap();
    assert_eq!(disk.lock().unwrap().trash.len(), 1);
    client.empty_trash(home.clone()).await.unwrap();
    assert!(disk.lock().unwrap().trash.is_empty());

    // Its session ends, and with it what its status said of a Trash, which
    // the next status doesn't say it has.
    platform.servers().lexebots.remove(&cloud);
    watch.until("away", |w| !online(cloud)(w)).await;
    watch.until("no Trash", |w| !files(w).has_trash).await;
    disk.lock().unwrap().no_trash = true;
    serving(&platform, &client, &mut watch, true, &disk).await;
    assert!(!files(&watch).has_trash);
    let received = platform.servers().lexebots[&cloud].received.clone();
    received.lock().unwrap().clear();
    let trashed = client.trash_file(home, path("notes/plan.md"));
    let no_trash = "This computer has no Trash.";
    assert_eq!(trashed.await.unwrap_err().message, no_trash);
    assert!(received.lock().unwrap().is_empty());
}

/// A call fails at once to a home out of reach, and to one whose status
/// doesn't say it takes calls, as one too old to know them; a call the home
/// never answers fails after a while, and one in flight fails as the session
/// ends.
#[tokio::test(start_paused = true)]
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
