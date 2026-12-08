//! The files on the home's computer, which a client browses and changes in
//! its session: listed, read, uploaded, made, renamed and removed live
//! through the computer, as the agent's tools reach it, and never written to
//! the log.
//!
//! Only the cloud home answers. On a user's own machine, a read reaches
//! whatever that user can read, and what a device may browse there is not
//! designed yet, so a machine home refuses every request.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    panic::AssertUnwindSafe,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::FutureExt;
use lexe_bot_agent::{
    computer::{ComputerError, DirEntry, EntryKind, FileRead},
    tools,
};
use lexe_bot_core::{
    ids::UploadId,
    session::{
        FileChangedOutcome, FileEntry, FileKind, FileOutcome, FileRangeOutcome,
        FileWrittenOutcome, FilesOutcome, MAX_FILE_CHUNK_LEN, MAX_FILE_ENTRIES,
        MAX_FILE_LEN, ToClient,
    },
};
use tokio::sync::Notify;

use crate::{home::Home, hub::ClientId, mark::Marks, start::Place};

/// How long a request waits for the computer to be ready, as a tool call
/// does, before it fails.
const READY_WAIT: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    Duration::from_secs(30)
};

/// What a request that panicked fails with, in place of the panic's
/// message, which the panic hook logged.
pub(crate) const PANICKED: &str =
    "This request failed on an error in lexe.bot itself. Try again.";

/// Answers `client`'s `list_files` `request` for `path`.
pub(crate) fn list(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    path: String,
) {
    let message = move |listed: Result<_, String>| ToClient::Files {
        request,
        outcome: listed.unwrap_or_else(|why| FilesOutcome::Failed { why }),
    };
    spawn(home, client, message, |home| async move {
        listing(&home, &path).await
    });
}

/// Answers `client`'s `read_file` `request` for `path`.
pub(crate) fn read(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    path: String,
) {
    let message = move |read: Result<_, String>| ToClient::File {
        request,
        outcome: read.unwrap_or_else(|why| FileOutcome::Failed { why }),
    };
    spawn(home, client, message, |home| async move {
        reading(&home, &path).await
    });
}

/// Answers `client`'s `read_file_range` `request`: at most `len` bytes of
/// `path` from `offset`, and never more than [`MAX_FILE_CHUNK_LEN`].
pub(crate) fn read_range(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    path: String,
    offset: u64,
    len: u64,
) {
    let message = move |read: Result<_, String>| ToClient::FileRange {
        request,
        outcome: read.unwrap_or_else(|why| FileRangeOutcome::Failed { why }),
    };
    spawn(home, client, message, move |home| async move {
        let path = helpers::ready(&home, &path).await?;
        let range = offset..offset.saturating_add(len.min(MAX_FILE_CHUNK_LEN));
        let read = home.computer.read(&path, Some(range)).await;
        let FileRead { data, size } = read.map_err(|e| Act::Read.why(e))?;
        Ok(FileRangeOutcome::Read { offset, size, data })
    });
}

/// Takes `client`'s `write_file` `request`, a piece of an upload: see
/// [`Upload`].
pub(crate) fn write(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    piece: Piece,
) {
    let message = move |written: Result<_, String>| ToClient::FileWritten {
        request,
        outcome: match written {
            Ok(taken) => FileWrittenOutcome::Written { taken },
            Err(why) => FileWrittenOutcome::Failed { why },
        },
    };
    // A piece is matched to its upload as it comes, so that one taken after
    // a cancel finds the upload gone.
    let key = (client, piece.upload);
    let upload = helpers::changeable(home, &piece.path)
        .and_then(|path| home.uploads.piece(key, path, piece.offset));
    let upload = match upload {
        Ok((upload, started)) => {
            if started {
                tokio::spawn(upload.clone().idle_out(home.clone(), key));
            }
            upload
        }
        Err(why) => {
            stop(home, home.uploads.remove(key));
            home.hub.send_to(client, message(Err(why)));
            return;
        }
    };
    let served = spawn(home, client, message, move |home| async move {
        let mut taken = upload.taken.lock().await;
        // A piece that panics fails as one that fails does, which stops its
        // upload. The panic hook logs the panic.
        let gathered = upload.gather(&home, &mut taken, &piece);
        let written = AssertUnwindSafe(gathered)
            .catch_unwind()
            .await
            .unwrap_or_else(|_| {
                home.end_if_poisoned();
                Err(PANICKED.to_owned())
            });
        if written.is_err() || piece.last {
            home.uploads.forget(key, &upload);
            if written.is_err() && taken.is_some() {
                helpers::remove_gathered(&home, &upload.gathering).await;
            }
            *taken = None;
        }
        upload.stirred.notify_one();
        written
    });
    if !served {
        stop(home, home.uploads.remove(key));
    }
}

/// Takes `client`'s `write_cancel` of `upload`.
pub(crate) fn cancel(home: &Arc<Home>, client: ClientId, upload: UploadId) {
    stop(home, home.uploads.remove((client, upload)));
}

/// Stops each upload of `client`'s, which has gone.
pub(crate) fn client_gone(home: &Arc<Home>, client: ClientId) {
    stop(home, home.uploads.remove_client(client));
}

/// Answers `client`'s `make_folder` `request` for `path`.
pub(crate) fn make_folder(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    path: String,
) {
    change(home, client, request, |home| async move {
        let path = helpers::changeable(&home, &path)?;
        helpers::wait(&home).await?;
        let made = home.computer.create_dir(&path).await;
        made.map_err(|e| Act::MakeFolder.why(e))
    });
}

/// Answers `client`'s `rename_file` `request` from `from` to `to`.
pub(crate) fn rename(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    from: String,
    to: String,
) {
    change(home, client, request, |home| async move {
        let from = helpers::changeable(&home, &from)?;
        let to = helpers::changeable(&home, &to)?;
        helpers::wait(&home).await?;
        let renamed = home.computer.rename(&from, &to, false).await;
        renamed.map_err(|e| Act::Rename.why(e))
    });
}

/// Answers `client`'s `remove_file` `request` for `path`.
pub(crate) fn remove(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    path: String,
    recursive: bool,
) {
    change(home, client, request, move |home| async move {
        let path = helpers::changeable(&home, &path)?;
        helpers::wait(&home).await?;
        let removed = home.computer.remove(&path, recursive).await;
        removed.map_err(|e| Act::Remove.why(e))
    });
}

/// Answers `client`'s `request` to change files with what `serve` gives.
fn change<F>(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    serve: impl FnOnce(Arc<Home>) -> F,
) where
    F: Future<Output = Result<(), String>> + Send + 'static,
{
    let message = move |changed: Result<(), String>| ToClient::FileChanged {
        request,
        outcome: match changed {
            Ok(()) => FileChangedOutcome::Done,
            Err(why) => FileChangedOutcome::Failed { why },
        },
    };
    spawn(home, client, message, serve);
}

/// Removes what each of `uploads` gathered, as it stops, once a piece being
/// written to it is done.
fn stop(home: &Arc<Home>, uploads: impl IntoIterator<Item = Arc<Upload>>) {
    for upload in uploads {
        upload.stirred.notify_one();
        let home = home.clone();
        tokio::spawn(async move {
            let stopped = async {
                if upload.taken.lock().await.take().is_some() {
                    helpers::remove_gathered(&home, &upload.gathering).await;
                }
            };
            tokio::select! {
                () = stopped => (),
                () = home.stopped() => (),
            }
        });
    }
}

/// Sends `client` the `message` of what `serve` gives, served off the task
/// that reads its session, so that a slow computer holds up none of its
/// other messages. A client with too many requests in flight is told so at
/// once, and `false` returned. A request that panics fails with
/// [`PANICKED`].
fn spawn<T, F>(
    home: &Arc<Home>,
    client: ClientId,
    message: impl FnOnce(Result<T, String>) -> ToClient + Send + 'static,
    serve: impl FnOnce(Arc<Home>) -> F,
) -> bool
where
    F: Future<Output = Result<T, String>> + Send + 'static,
{
    if !home.files.start(client) {
        let why = "Too many requests at once. Try again in a moment.";
        home.hub.send_to(client, message(Err(why.to_owned())));
        return false;
    }
    let served = AssertUnwindSafe(serve(home.clone())).catch_unwind();
    let home = home.clone();
    tokio::spawn(async move {
        let served = tokio::select! {
            served = served => Some(served.unwrap_or_else(|_| {
                home.end_if_poisoned();
                Err(PANICKED.to_owned())
            })),
            () = home.stopped() => None,
        };
        home.files.finish(client);
        if let Some(served) = served {
            home.hub.send_to(client, message(served));
        }
    });
    true
}

/// The folder at `path`: folders first, then by name, as many as a message
/// lists, without the files that uploads gather in, which it removes if
/// their uploads have stopped. The agent's home lists without the mark's
/// folder, which is the home's own, not the user's; reading it isn't
/// refused.
async fn listing(home: &Arc<Home>, path: &str) -> Result<FilesOutcome, String> {
    let path = helpers::ready(home, path).await?;
    let mut entries = home
        .computer
        .list(&path)
        .await
        .map_err(|e| Act::List.why(e))?;

    let leftovers = home.uploads.leftovers(&entries);
    if !leftovers.is_empty() {
        let (home, path) = (home.clone(), path.clone());
        tokio::spawn(async move {
            let removed = async {
                for name in leftovers {
                    helpers::remove_gathered(&home, &path.join(name)).await;
                }
            };
            tokio::select! {
                () = removed => (),
                () = home.stopped() => (),
            }
        });
    }

    let home_dir = path.as_os_str().is_empty();
    let hidden = |name: &str| {
        Upload::id_of(name).is_some() || (home_dir && name == Marks::DIR)
    };
    entries.retain(|e| !hidden(&e.name));
    entries.sort_by_cached_key(|e| {
        (
            e.kind != EntryKind::Dir,
            e.name.to_lowercase(),
            e.name.clone(),
        )
    });
    let more = entries.len() > MAX_FILE_ENTRIES;
    let entries = entries
        .into_iter()
        .take(MAX_FILE_ENTRIES)
        .map(|entry| {
            let kind = match entry.kind {
                EntryKind::File => FileKind::File,
                EntryKind::Dir => FileKind::Dir,
                EntryKind::Symlink | EntryKind::Other => FileKind::Other,
            };
            FileEntry {
                name: entry.name,
                kind,
                size: (kind == FileKind::File).then_some(entry.size),
            }
        })
        .collect();
    Ok(FilesOutcome::Listed {
        path: helpers::shown(&path),
        entries,
        more,
        share: None,
        read_only: false,
    })
}

/// The file at `path`, or its size if a message can't carry it.
async fn reading(home: &Home, path: &str) -> Result<FileOutcome, String> {
    let path = helpers::ready(home, path).await?;
    let FileRead { data, size } = home
        .computer
        .read(&path, Some(0..MAX_FILE_LEN))
        .await
        .map_err(|e| Act::Read.why(e))?;
    if size > MAX_FILE_LEN {
        let limit = MAX_FILE_LEN;
        return Ok(FileOutcome::TooLarge { size, limit });
    }
    let (path, size) = (helpers::shown(&path), data.len() as u64);
    Ok(FileOutcome::Read { path, size, data })
}

/// How many requests each client has in flight.
#[derive(Default)]
pub struct InFlight(Mutex<BTreeMap<ClientId, usize>>);

impl InFlight {
    /// How many of a client's requests may be in flight at once. A page may
    /// have an upload's piece, a download's range, a picture's range and a
    /// change in flight together, and this leaves as many again for the
    /// rest, such as listings.
    pub const MAX: usize = 8;

    /// Whether a panic poisoned its lock.
    pub(crate) fn is_poisoned(&self) -> bool {
        self.0.is_poisoned()
    }

    /// Counts a request of `client`'s in, unless it has too many.
    fn start(&self, client: ClientId) -> bool {
        let mut counts = self.0.lock().unwrap();
        let count = counts.entry(client).or_default();
        if *count >= Self::MAX {
            return false;
        }
        *count += 1;
        true
    }

    /// Counts a request of `client`'s out.
    fn finish(&self, client: ClientId) {
        let mut counts = self.0.lock().unwrap();
        if let Entry::Occupied(mut count) = counts.entry(client) {
            *count.get_mut() -= 1;
            if *count.get() == 0 {
                count.remove();
            }
        }
    }
}

/// A piece of an upload, as a `write_file` carries it.
pub(crate) struct Piece {
    pub path: String,
    pub upload: UploadId,
    pub offset: u64,
    pub data: Vec<u8>,
    pub last: bool,
    pub replace: bool,
}

/// The uploads under way, by their clients and ids.
#[derive(Default)]
pub struct Uploads(Mutex<BTreeMap<(ClientId, UploadId), Arc<Upload>>>);

/// An upload under way. Its pieces come in order, one at a time, and gather
/// in a file beside the file it becomes, which takes that file's name at
/// the last piece, so that no file is seen half written. A piece that
/// fails, a cancel, its client's going, or [`Upload::IDLE`] without a
/// piece stops it, and removes the gathered file. A home that stops or
/// crashes leaves that file, which no listing shows, and the next listing
/// of its folder removes it, since no upload under way gathers there.
pub(crate) struct Upload {
    /// The file it becomes, as its first piece resolved it.
    path: PathBuf,
    /// Where its pieces gather. It never exists before the upload is in
    /// [`Uploads`], so a listing doesn't take it for a leftover.
    gathering: PathBuf,
    /// The bytes it has taken, until it stops. Its pieces and its stop are
    /// taken one at a time under this lock.
    taken: tokio::sync::Mutex<Option<u64>>,
    /// Woken as each piece is written, and as it stops.
    stirred: Notify,
}

impl Uploads {
    /// How many uploads a client may have under way at once.
    const MAX: usize = 4;

    /// Whether a panic poisoned its lock.
    pub(crate) fn is_poisoned(&self) -> bool {
        self.0.is_poisoned()
    }

    /// The upload `key` that a piece for `path` at `offset` continues, or
    /// that it starts at 0, and whether it started.
    fn piece(
        &self,
        key: (ClientId, UploadId),
        path: PathBuf,
        offset: u64,
    ) -> Result<(Arc<Upload>, bool), String> {
        let mut uploads = self.0.lock().unwrap();
        if let Some(upload) = uploads.get(&key) {
            return match upload.path == path {
                true => Ok((upload.clone(), false)),
                false => Err(Upload::BROKE.to_owned()),
            };
        }
        if offset != 0 {
            return Err(Upload::BROKE.to_owned());
        }
        let (client, id) = key;
        let under_way = uploads.keys().filter(|(c, _)| *c == client).count();
        if under_way >= Self::MAX {
            let why = "Too many uploads at once. Try again in a moment.";
            return Err(why.to_owned());
        }
        let gathering =
            path.with_file_name(format!("{}{id}", Upload::GATHERING));
        let upload = Arc::new(Upload {
            path,
            gathering,
            taken: tokio::sync::Mutex::new(Some(0)),
            stirred: Notify::new(),
        });
        uploads.insert(key, upload.clone());
        Ok((upload, true))
    }

    fn remove(&self, key: (ClientId, UploadId)) -> Option<Arc<Upload>> {
        self.0.lock().unwrap().remove(&key)
    }

    /// Removes each of `client`'s uploads.
    fn remove_client(&self, client: ClientId) -> Vec<Arc<Upload>> {
        let mut uploads = self.0.lock().unwrap();
        uploads
            .extract_if(.., |(c, _), _| *c == client)
            .map(|(_, upload)| upload)
            .collect()
    }

    /// Whether `upload` is still `key`'s.
    fn holds(&self, key: (ClientId, UploadId), upload: &Arc<Upload>) -> bool {
        let uploads = self.0.lock().unwrap();
        uploads.get(&key).is_some_and(|u| Arc::ptr_eq(u, upload))
    }

    /// Removes `upload`, if it is still `key`'s.
    fn forget(
        &self,
        key: (ClientId, UploadId),
        upload: &Arc<Upload>,
    ) -> Option<Arc<Upload>> {
        let mut uploads = self.0.lock().unwrap();
        let held = uploads.get(&key).is_some_and(|u| Arc::ptr_eq(u, upload));
        held.then(|| uploads.remove(&key)).flatten()
    }

    /// The names of the files among `entries` that uploads gathered in but
    /// no upload under way does, as a stop or crash of the home leaves them.
    fn leftovers(&self, entries: &[DirEntry]) -> Vec<String> {
        let uploads = self.0.lock().unwrap();
        let under_way = |id| uploads.keys().any(|(_, u)| *u == id);
        entries
            .iter()
            .filter(|e| e.kind == EntryKind::File)
            .filter(|e| Upload::id_of(&e.name).is_some_and(|id| !under_way(id)))
            .map(|e| e.name.clone())
            .collect()
    }
}

impl Upload {
    /// What starts the name of a file that an upload gathers in, before the
    /// upload's id.
    const GATHERING: &str = ".lexe-bot-upload-";
    /// Why a piece out of order, or of an upload that has stopped, fails.
    const BROKE: &str = "The upload stopped. Try again.";
    /// How long an upload waits for its next piece before it stops.
    pub const IDLE: Duration = if cfg!(test) {
        Duration::from_secs(3)
    } else {
        Duration::from_secs(10 * 60)
    };

    /// The id of the upload that gathers in a file named `name`, if one
    /// does.
    fn id_of(name: &str) -> Option<UploadId> {
        name.strip_prefix(Self::GATHERING)?.parse().ok()
    }

    /// Stops the upload, `key`, as a cancel does, once no piece has been
    /// written to it for [`Self::IDLE`]; or ends as the upload stops.
    async fn idle_out(
        self: Arc<Self>,
        home: Arc<Home>,
        key: (ClientId, UploadId),
    ) {
        loop {
            let stirred =
                tokio::time::timeout(Self::IDLE, self.stirred.notified());
            let idle = tokio::select! {
                stirred = stirred => stirred.is_err(),
                () = home.stopped() => return,
            };
            if idle {
                stop(&home, home.uploads.forget(key, &self));
                return;
            }
            if !home.uploads.holds(key, &self) {
                return;
            }
        }
    }

    /// Writes `piece` after the bytes the upload has `taken`, and at its last
    /// gives the gathered file its name, returning how many it has taken.
    async fn gather(
        &self,
        home: &Home,
        taken: &mut Option<u64>,
        piece: &Piece,
    ) -> Result<u64, String> {
        helpers::wait(home).await?;
        let len = piece.data.len() as u64;
        let at = taken
            .filter(|at| *at == piece.offset && len <= MAX_FILE_CHUNK_LEN)
            .ok_or(Self::BROKE)?;
        // A file there fails the upload at once, unless it may be replaced,
        // and again as the last piece lands.
        if at == 0 && !piece.replace {
            let there = home.computer.read(&self.path, Some(0..0)).await;
            if there.is_ok() {
                return Err("Something is already there.".to_owned());
            }
        }

        if let Err(error) =
            home.computer.append(&self.gathering, &piece.data).await
        {
            // The computer's error doesn't say that its disk is full, but
            // what is free on the disk does.
            let disk = home.computer.disk().await;
            if disk.is_ok_and(|disk| disk.free_bytes < len) {
                return Err("The disk is full.".to_owned());
            }
            return Err(Act::Upload.why(error));
        }
        let at = at + len;
        *taken = Some(at);

        if piece.last {
            let renamed = home.computer.rename(
                &self.gathering,
                &self.path,
                piece.replace,
            );
            renamed.await.map_err(|e| Act::Upload.why(e))?;
        }
        Ok(at)
    }
}

/// What a request does.
#[derive(Copy, Clone)]
enum Act {
    List,
    Read,
    Upload,
    MakeFolder,
    Rename,
    Remove,
}

impl Act {
    /// Why the computer failed to do this, in words for the user, never the
    /// computer's own.
    fn why(self, error: ComputerError) -> String {
        // What it acts in or on, and what it does.
        let (what, does) = match self {
            Self::List => ("folder", "list this folder"),
            Self::Read => ("file", "read this file"),
            Self::Upload => ("folder", "upload this file"),
            Self::MakeFolder => ("folder", "make this folder"),
            Self::Rename => ("file or folder", "rename this"),
            Self::Remove => ("file or folder", "remove this"),
        };
        match error {
            ComputerError::Unavailable =>
                "The computer isn't running.".to_owned(),
            ComputerError::NotFound(_) => format!("No such {what}."),
            ComputerError::PermissionDenied(_)
            | ComputerError::Unshared(_)
            | ComputerError::ReadOnly(_) => match self {
                Self::List | Self::Read => format!(
                    "The computer doesn't let the agent open this {what}."
                ),
                _ =>
                    "The computer doesn't let the agent change this.".to_owned(),
            },
            ComputerError::Exists(_) =>
                "Something is already there.".to_owned(),
            ComputerError::NotEmpty(_) => "This folder isn't empty.".to_owned(),
            ComputerError::Other(e) => {
                tracing::debug!("A client's file request failed: {e}");
                format!("Couldn't {does}.")
            }
        }
    }
}

mod helpers {
    use super::*;

    /// `path` resolved, once the computer is ready to act on it: on the cloud
    /// home alone, after waiting for the computer for up to [`READY_WAIT`].
    pub(super) async fn ready(
        home: &Home,
        path: &str,
    ) -> Result<PathBuf, String> {
        served(home)?;
        wait(home).await?;
        Ok(resolve(path))
    }

    /// `path` resolved, on the cloud home alone, unless it is the home folder
    /// or in the home's own folder, which no client changes. The latter is
    /// told by the path as given, which guards against a slip, not a path
    /// through `..` or from `/`, as the agent's shell reaches it anyway.
    pub(super) fn changeable(
        home: &Home,
        path: &str,
    ) -> Result<PathBuf, String> {
        served(home)?;
        let path = resolve(path);
        let why = if path.as_os_str().is_empty() {
            "The home folder can't be changed."
        } else if path.starts_with(Marks::DIR) {
            "This is lexe.bot's own folder, so it can't be changed."
        } else {
            return Ok(path);
        };
        Err(why.to_owned())
    }

    /// Waits for the computer to be ready, for up to [`READY_WAIT`].
    pub(super) async fn wait(home: &Home) -> Result<(), String> {
        let ready = tokio::time::timeout(READY_WAIT, home.computer.ready());
        let why = match ready.await {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(_)) => "The computer isn't running.",
            Err(_) => "The computer is still starting. Try again in a moment.",
        };
        Err(why.to_owned())
    }

    /// Removes `gathering`, a file that an upload gathered in, if it is
    /// there.
    pub(super) async fn remove_gathered(home: &Home, gathering: &Path) {
        match home.computer.remove(gathering, false).await {
            Ok(()) | Err(ComputerError::NotFound(_)) => (),
            Err(error) => tracing::warn!("Couldn't remove an upload: {error}"),
        }
    }

    /// Fails on a machine home, which serves no files.
    fn served(home: &Home) -> Result<(), String> {
        match home.place {
            Place::Machine { .. } =>
                Err("Files aren't available on this computer yet.".to_owned()),
            Place::Cloud { .. } => Ok(()),
        }
    }

    /// `path` as the agent's tools resolve it, without its `.`s: relative to
    /// the agent's working directory, and empty for that directory.
    fn resolve(path: &str) -> PathBuf {
        let path = tools::path(path);
        path.components()
            .filter(|c| *c != Component::CurDir)
            .collect()
    }

    /// A resolved path, as an answer gives it.
    pub(super) fn shown(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }
}
