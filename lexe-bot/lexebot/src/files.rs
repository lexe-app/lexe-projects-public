//! The files on the home's computer, which a client browses and changes in
//! its session: listed, read, uploaded, made, renamed and removed live
//! through the computer, and never written to the log. On the cloud home,
//! a client may move what is in the home folder to the [`trash`] instead.
//!
//! On the cloud home, a client reaches what the agent's tools reach. A
//! machine home's agent reaches much of the user's machine, but a client
//! reaches only the folders the computer shares with the agent: the top of
//! its files lists them, and a path is served only if a share holds it, by
//! its name and by its real path, where a guarded place stays closed.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    panic::AssertUnwindSafe,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::FutureExt;
use lexe_bot_agent::{
    computer::{Computer, ComputerError, DirEntry, EntryKind, FileRead},
    tools,
};
use lexe_bot_core::{
    ids::{FileHash, NodeId, UploadId},
    session::{
        FileAfter, FileChangedOutcome, FileEntry, FileKind, FileOutcome,
        FileRangeOutcome, FileWrittenOutcome, FilesOutcome, MAX_FILE_CHUNK_LEN,
        MAX_FILE_ENTRIES, MAX_FILE_LEN, ShareOutcome, ToClient,
    },
};
use lexe_crypto::rng::SysRng;
use tokio::sync::Notify;

use crate::{
    folders::{Access, Folders, Share},
    home::Home,
    hub::ClientId,
    mark::Marks,
    share::{self as sharing, LogDelivery, ShareDelivery},
    start::Place,
};

pub(crate) mod trash;
pub(crate) mod watch;

/// How long a request waits for the computer to be ready, as a tool call
/// does, before it fails.
const READY_WAIT: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    Duration::from_secs(30)
};

/// Why a home without a computer refuses a file message.
pub(crate) const NO_FILES: &str = "Your agent has no computer, so it has no \
                                   files. Start the plan to give it one.";

/// What a request that panicked fails with, in place of the panic's
/// message, which the panic hook logged.
pub(crate) const PANICKED: &str =
    "This request failed on an error in lexe.bot itself. Try again.";

/// Answers `client`'s `list_files` `request` for `path`, from just after
/// `after`.
pub(crate) fn list(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    path: String,
    after: Option<FileAfter>,
) {
    let message = move |listed: Result<_, String>| ToClient::Files {
        request,
        outcome: listed.unwrap_or_else(|why| FilesOutcome::Failed { why }),
    };
    spawn(home, client, message, |home| async move {
        listing(&home, &path, after).await
    });
}

/// Where an entry named `name`, a folder if `dir`, sorts in a listing, and
/// so where a listing goes on from after it: folders first, then by name in
/// any case, then as it is.
pub(crate) fn sort_key(dir: bool, name: &str) -> (bool, String, String) {
    (!dir, name.to_lowercase(), name.to_owned())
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

/// Publishes a copy from Files, with the same scope as a Files read.
pub(crate) fn share(
    home: &Arc<Home>,
    client: ClientId,
    request: NodeId,
    path: String,
) {
    let message = move |copy: Result<_, String>| ToClient::ShareFinished {
        request,
        outcome: match copy {
            Ok(id) => ShareOutcome::Done { id },
            Err(why) => ShareOutcome::Failed { why },
        },
    };
    spawn(home, client, message, move |home| async move {
        let delivery = LogDelivery {
            home: home.id(),
            hub: home.hub.clone(),
            log: home.log.clone(),
            receiver: Some(client),
        };
        let Some(store) =
            home.share_store.as_ref().filter(|_| delivery.can_deliver())
        else {
            return Err("File sharing is unavailable.".to_owned());
        };
        if !sharing::valid_path(&path) {
            return Err("Select one file to share.".to_owned());
        }
        let target = Target::ready(&home, &path).await?;
        sharing::share_file(
            &*target.computer,
            &target.path,
            &**store,
            &delivery,
            None,
            &mut SysRng::new(),
        )
        .await
        .map_err(|why| why.to_string())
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
        let target = Target::ready(&home, &path).await?;
        let range = offset..offset.saturating_add(len.min(MAX_FILE_CHUNK_LEN));
        let read = target.computer.read(&target.path, Some(range)).await;
        let FileRead { data, size } =
            read.map_err(|e| target.why(Act::Read, e))?;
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
        outcome: written
            .unwrap_or_else(|why| FileWrittenOutcome::Failed { why }),
    };
    // A piece is matched to its upload as it comes, so that one taken after
    // a cancel finds the upload gone.
    let key = (client, piece.upload);
    let upload = Target::changeable(home, &piece.path).and_then(|target| {
        let path = target.path.clone();
        let upload = home.uploads.piece(key, path, piece.offset)?;
        Ok((upload, target))
    });
    let (upload, target) = match upload {
        Ok(((upload, started), target)) => {
            if started {
                tokio::spawn(upload.clone().idle_out(home.clone(), key));
            }
            (upload, target)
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
        let gathered = upload.gather(&home, &target, &mut taken, &piece);
        let written = AssertUnwindSafe(gathered)
            .catch_unwind()
            .await
            .unwrap_or_else(|_| {
                home.end_if_poisoned();
                Err(PANICKED.into())
            });
        if written.is_err() || piece.last {
            home.uploads.forget(key, &upload);
            if written.is_err() && taken.is_some() {
                helpers::remove_gathered(&home, &upload.gathering).await;
            }
            *taken = None;
        }
        upload.stirred.notify_one();
        match written {
            Ok(taken) => Ok(FileWrittenOutcome::Written { taken }),
            Err(Unwritten::Changed) => {
                let why = Unwritten::CHANGED.to_owned();
                Ok(FileWrittenOutcome::Changed { why })
            }
            Err(Unwritten::Failed(why)) => Err(why),
        }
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
        let target = Target::changeable(&home, &path)?;
        helpers::wait(&home).await?;
        let made = target.computer.create_dir(&target.path).await;
        made.map_err(|e| target.why(Act::MakeFolder, e))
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
        let from = Target::movable(&home, &from)?;
        let to = Target::changeable(&home, &to)?;
        helpers::wait(&home).await?;
        let renamed = from.computer.rename(&from.path, &to.path, false).await;
        renamed.map_err(|e| from.why(Act::Rename, e))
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
        let target = Target::movable(&home, &path)?;
        helpers::wait(&home).await?;
        let removed = target.computer.remove(&target.path, recursive).await;
        removed.map_err(|e| target.why(Act::Remove, e))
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
        let why =
            "Too many requests are under way at once. Try again in a moment.";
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

/// The folder at `path`, from just after `after`: folders first, then by
/// name, as many as a message lists, without what [`Target::hides`], and the
/// files that uploads gather in removed if their uploads have stopped. At
/// the top of a machine home's files, its shares, whatever `after` says.
async fn listing(
    home: &Arc<Home>,
    path: &str,
    after: Option<FileAfter>,
) -> Result<FilesOutcome, String> {
    if let Some(folders) = helpers::shares(home)?
        && path.is_empty()
    {
        return Ok(helpers::top(folders));
    }
    let target = Target::ready(home, path).await?;
    let mut entries = target
        .computer
        .list(&target.path)
        .await
        .map_err(|e| target.why(Act::List, e))?;

    let leftovers = home.uploads.leftovers(&entries);
    if !leftovers.is_empty() {
        let (home, path) = (home.clone(), target.path.clone());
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

    entries.retain(|e| !target.hides(&e.name));
    let key = |e: &DirEntry| sort_key(e.kind == EntryKind::Dir, &e.name);
    entries.sort_by_cached_key(key);
    // From where `after` sorts, though it is gone, so that a folder that
    // changes between parts repeats nothing, and skips nothing that stays.
    let start = after.as_ref().map_or(0, |after| {
        let after = sort_key(after.dir, &after.name);
        entries.partition_point(|e| key(e) <= after)
    });
    let more = entries.len() - start > MAX_FILE_ENTRIES;
    let entries = entries
        .into_iter()
        .skip(start)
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
    let (share, read_only) = target.share();
    Ok(FilesOutcome::Listed {
        path: target.shown(),
        entries,
        more,
        share,
        read_only,
        after,
    })
}

/// The file at `path`, or its size if a message can't carry it.
async fn reading(home: &Home, path: &str) -> Result<FileOutcome, String> {
    let target = Target::ready(home, path).await?;
    let read = target.read().await;
    let FileRead { data, size } = read.map_err(|e| target.why(Act::Read, e))?;
    if size > MAX_FILE_LEN {
        let limit = MAX_FILE_LEN;
        return Ok(FileOutcome::TooLarge { size, limit });
    }
    let (path, size) = (target.shown(), data.len() as u64);
    Ok(FileOutcome::Read { path, size, data })
}

/// A path a client gave, as its home serves it.
struct Target {
    /// What serves it: its home's computer, or on a machine home one that
    /// reaches only the shares, as they are now.
    computer: Arc<dyn Computer>,
    /// As the computer takes it.
    path: PathBuf,
    /// On a machine home, its shared folders, and the share that holds the
    /// path by name.
    shared: Option<(Arc<Folders>, Share)>,
}

impl Target {
    /// Why a change at the top of a machine home's files fails.
    const TOP: &str = "The list of shared folders can't be changed from here.";
    /// Why moving or removing a share, or what holds one, fails.
    const SHARE: &str =
        "A shared folder can't be renamed or removed from here.";
    /// Why a change in a share to read only fails.
    const READ_ONLY: &str = "This computer shares this folder to read only, \
        so nothing in the folder can be changed from here.";

    /// `path` on `home`, once its computer is ready to act on it, after
    /// waiting for up to [`READY_WAIT`].
    async fn ready(home: &Home, path: &str) -> Result<Self, String> {
        let target = Self::of(home, path)?;
        helpers::wait(home).await?;
        Ok(target)
    }

    /// `path` on `home`: on the cloud home, as the agent's tools resolve it;
    /// on a machine home, as [`helpers::named`] resolves it, unless no share
    /// holds it by that name. Its computer bounds its real path.
    fn of(home: &Home, path: &str) -> Result<Self, String> {
        let Some(folders) = helpers::shares(home)? else {
            return Ok(Self {
                computer: home.computer.clone(),
                path: helpers::resolve(path),
                shared: None,
            });
        };
        let named = helpers::named(folders, path);
        let share = named.as_deref().and_then(|named| folders.share_of(named));
        match (named, share) {
            (Some(named), Some(share)) => Ok(Self {
                computer: Arc::new(folders.files_computer()),
                path: named,
                shared: Some((folders.clone(), share)),
            }),
            (named, _) => {
                let shown = named.map_or_else(
                    || path.to_owned(),
                    |named| folders.shown(&named),
                );
                Err(helpers::unshared(&shown))
            }
        }
    }

    /// `path` on `home`, unless no client may change what is there: the top
    /// of a machine home's files; on the cloud home, its home folder or the
    /// home's own folder. The latter is told by the path as given, which
    /// guards against a slip, not a path through `..` or from `/`, as the
    /// agent's shell reaches it anyway.
    fn changeable(home: &Home, path: &str) -> Result<Self, String> {
        if let Some(folders) = helpers::shares(home)?
            && helpers::named(folders, path).is_none()
        {
            return Err(Self::TOP.to_owned());
        }
        let target = Self::of(home, path)?;
        let cloud = target.shared.is_none();
        let why = if cloud && target.path.as_os_str().is_empty() {
            "The home folder can't be changed."
        } else if cloud && target.path.starts_with(Marks::DIR) {
            "This is lexe.bot's own folder, so it can't be changed."
        } else {
            return Ok(target);
        };
        Err(why.to_owned())
    }

    /// [`Self::changeable`], unless it is a share or holds one, which no
    /// client moves or removes. Its computer refuses that too, by real
    /// paths.
    fn movable(home: &Home, path: &str) -> Result<Self, String> {
        let target = Self::changeable(home, path)?;
        if let Some((folders, _)) = &target.shared
            && folders
                .list()
                .iter()
                .any(|share| share.path.starts_with(&target.path))
        {
            return Err(Self::SHARE.to_owned());
        }
        Ok(target)
    }

    /// The file at the path, or as much of it as a message carries, with its
    /// size.
    async fn read(&self) -> Result<FileRead, ComputerError> {
        self.computer.read(&self.path, Some(0..MAX_FILE_LEN)).await
    }

    /// Whether the path itself is a link, even to nothing, as its folder
    /// lists it.
    async fn is_link(&self) -> bool {
        let (Some(dir), Some(name)) =
            (self.path.parent(), self.path.file_name())
        else {
            return false;
        };
        let listed = self.computer.list(dir).await;
        listed.is_ok_and(|entries| {
            entries
                .iter()
                .any(|e| e.kind == EntryKind::Symlink && *name == *e.name)
        })
    }

    /// Fails unless the file at the path is still `base`. One that no
    /// `read_file` gives whole fails as its read does, as no client has a
    /// base for it, and so does a link, whose place the upload would take
    /// while what it leads to kept its text.
    async fn check_base(&self, base: FileHash) -> Result<(), Unwritten> {
        if self.is_link().await {
            let why =
                "This is a link to another file, so it can't be saved here.";
            return Err(why.into());
        }
        let FileRead { data, size } = match self.read().await {
            Ok(read) => read,
            Err(ComputerError::NotFound(_)) => return Err(Unwritten::Changed),
            Err(error) => return Err(self.why(Act::Read, error).into()),
        };
        if size > MAX_FILE_LEN {
            return Err("This file is too large to save here.".into());
        }
        match FileHash::of(&data) == base {
            true => Ok(()),
            false => Err(Unwritten::Changed),
        }
    }

    /// The path as an answer gives it: on a machine home, from `~` in the
    /// home folder, and otherwise absolute.
    fn shown(&self) -> String {
        match &self.shared {
            Some((folders, _)) => folders.shown(&self.path),
            None => self.path.to_string_lossy().into_owned(),
        }
    }

    /// On a machine home, the share that holds the path, by its path, and
    /// whether it is shared to read only.
    fn share(&self) -> (Option<String>, bool) {
        match &self.shared {
            Some((folders, share)) => {
                let read_only = share.access == Access::Read;
                (Some(folders.shown(&share.path)), read_only)
            }
            None => (None, false),
        }
    }

    /// Whether the entry `name` of the folder at the path is left out of its
    /// listing: a file that an upload gathers in, and a place that is the
    /// home's own, not the user's: the cloud home's mark's folder, in its
    /// home folder, or one of `lexebot`'s on a machine. Neither is read.
    fn hides(&self, name: &str) -> bool {
        if Upload::id_of(name).is_some() {
            return true;
        }
        match &self.shared {
            Some((folders, _)) => folders.is_protected(&self.path.join(name)),
            None => self.path.as_os_str().is_empty() && name == Marks::DIR,
        }
    }

    /// Why the computer failed to `act` on the path, in words for the user,
    /// never the computer's own.
    fn why(&self, act: Act, error: ComputerError) -> String {
        let Some((folders, _)) = &self.shared else {
            return act.why(error);
        };
        match error {
            ComputerError::Unshared(real)
                if Folders::guarded(folders.home(), &real) =>
            {
                let shown = self.shown();
                format!(
                    "{shown} holds keys or logins, so it stays closed unless \
                     this computer shares {shown} by name."
                )
            }
            ComputerError::Unshared(_) => helpers::unshared(&self.shown()),
            ComputerError::ReadOnly(_) => Self::READ_ONLY.to_owned(),
            error => act.why(error),
        }
    }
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
    pub base: Option<FileHash>,
}

/// Why a piece of an upload wasn't written.
enum Unwritten {
    /// The file it replaces isn't its base.
    Changed,
    /// As it says, for the user.
    Failed(String),
}

impl Unwritten {
    /// What the user reads of [`Self::Changed`].
    const CHANGED: &str = "This file changed since you opened it.";
}

impl From<String> for Unwritten {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

impl From<&str> for Unwritten {
    fn from(why: &str) -> Self {
        Self::Failed(why.to_owned())
    }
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
            let why = "Too many uploads are under way at once. Try again in \
                       a moment.";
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

    /// Writes `piece`, to `target`, after the bytes the upload has `taken`,
    /// and at its last gives the gathered file its name, returning how many
    /// it has taken.
    async fn gather(
        &self,
        home: &Home,
        target: &Target,
        taken: &mut Option<u64>,
        piece: &Piece,
    ) -> Result<u64, Unwritten> {
        helpers::wait(home).await?;
        let len = piece.data.len() as u64;
        let at = taken
            .filter(|at| *at == piece.offset && len <= MAX_FILE_CHUNK_LEN)
            .ok_or(Self::BROKE)?;
        // A file there fails the upload at once, unless it may be replaced
        // or is the upload's base, and again as the last piece lands.
        if at == 0 && !piece.replace && piece.base.is_none() {
            let there = target.computer.read(&self.path, Some(0..0)).await;
            if there.is_ok() {
                return Err("Something is already there.".into());
            }
        }

        let computer = &target.computer;
        // Other accounts may have no right to read the file it replaces.
        let private = piece.base.is_some();
        let appended =
            computer.append(&self.gathering, &piece.data, private).await;
        if let Err(error) = appended {
            // The folder is gone, and the file with it.
            if piece.base.is_some()
                && matches!(error, ComputerError::NotFound(_))
            {
                return Err(Unwritten::Changed);
            }
            // The computer's error doesn't say that its disk is full, but
            // what is free on the disk does.
            let disk = computer.disk().await;
            if disk.is_ok_and(|disk| disk.free_bytes < len) {
                return Err("The disk is full.".into());
            }
            return Err(target.why(Act::Upload, error).into());
        }
        let at = at + len;
        *taken = Some(at);

        if piece.last {
            let (from, to) = (&self.gathering, &self.path);
            let landed = match piece.base {
                Some(base) => {
                    target.check_base(base).await?;
                    // What another writer puts there from here on is lost.
                    match computer.replace(from, to).await {
                        Err(ComputerError::NotFound(_)) =>
                            return Err(Unwritten::Changed),
                        landed => landed,
                    }
                }
                None => computer.rename(from, to, piece.replace).await,
            };
            landed.map_err(|e| target.why(Act::Upload, e))?;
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
    Trash,
    ListTrash,
    Restore,
    Delete,
    Empty,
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
            Self::Rename => ("file or folder", "rename this file or folder"),
            Self::Remove => ("file or folder", "remove this file or folder"),
            Self::Trash =>
                ("file or folder", "move this file or folder to the Trash"),
            Self::ListTrash => ("folder", "list the Trash"),
            Self::Restore => ("file or folder", "put this file or folder back"),
            Self::Delete => ("file or folder", "delete this file or folder"),
            Self::Empty => ("file or folder", "empty the Trash"),
        };
        match error {
            ComputerError::Unavailable =>
                "The computer isn't running.".to_owned(),
            ComputerError::NotFound(_) => format!("This {what} doesn't exist."),
            ComputerError::PermissionDenied(_)
            | ComputerError::Unshared(_)
            | ComputerError::ReadOnly(_) => match self {
                Self::List | Self::Read | Self::ListTrash => format!(
                    "This computer doesn't give lexe.bot permission to open \
                     this {what}."
                ),
                _ => format!(
                    "This computer doesn't give lexe.bot permission to change \
                     this {what}."
                ),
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

    /// A machine home's shared folders; `None` on the cloud home, which
    /// fails without a computer.
    pub(super) fn shares(home: &Home) -> Result<Option<&Arc<Folders>>, String> {
        match (&home.place, &home.folders) {
            (Place::Cloud { computer: None }, _) => Err(NO_FILES.to_owned()),
            (Place::Cloud { .. }, _) => Ok(None),
            (Place::Machine { .. }, Some(folders)) => Ok(Some(folders)),
            // A test's machine home, whose agent reaches all but the
            // protected places.
            (Place::Machine { .. }, None) =>
                Err("This computer shares no folders.".to_owned()),
        }
    }

    /// What serves `home`'s files: its computer, on the cloud home; on a
    /// machine home, one that reaches only its shares, as they are now.
    pub(super) fn computer(home: &Home) -> Result<Arc<dyn Computer>, String> {
        Ok(match shares(home)? {
            Some(folders) => Arc::new(folders.files_computer()),
            None => home.computer.clone(),
        })
    }

    /// The top of a machine home's files: a folder for each share, by its
    /// path, in the list's order. Nothing of them is read, so a share that
    /// is gone is listed, and fails to open. It goes on from no `after`,
    /// and echoes none, so a client that asks for more of it stops.
    pub(super) fn top(folders: &Folders) -> FilesOutcome {
        let shares = folders.list();
        let more = shares.len() > MAX_FILE_ENTRIES;
        let entries = shares
            .iter()
            .take(MAX_FILE_ENTRIES)
            .map(|share| FileEntry {
                name: folders.shown(&share.path),
                kind: FileKind::Dir,
                size: None,
            })
            .collect();
        FilesOutcome::Listed {
            path: String::new(),
            entries,
            more,
            share: None,
            read_only: true,
            after: None,
        }
    }

    /// On a machine home, the absolute path that `path` names, from `~`, the
    /// home folder, or from `/`, without its `.`s and `..`s; `None` for `""`
    /// or a bare name, which are at the top of its files.
    pub(super) fn named(folders: &Folders, path: &str) -> Option<PathBuf> {
        let path = match path.strip_prefix('~') {
            Some("") => folders.home().to_owned(),
            Some(rest) if rest.starts_with('/') =>
                folders.home().join(rest.trim_start_matches('/')),
            _ if path.starts_with('/') => PathBuf::from(path),
            _ => return None,
        };
        let mut named = PathBuf::new();
        for component in path.components() {
            match component {
                Component::CurDir => (),
                Component::ParentDir => {
                    named.pop();
                }
                component => named.push(component),
            }
        }
        Some(named)
    }

    /// Why a machine home refuses `shown`, a path no share holds.
    pub(super) fn unshared(shown: &str) -> String {
        let shown = if shown.is_empty() { "This" } else { shown };
        format!("{shown} is not in a folder this computer shares.")
    }

    /// Waits for the computer to be ready, for up to [`READY_WAIT`]; or
    /// fails at once without one.
    pub(super) async fn wait(home: &Home) -> Result<(), String> {
        if !home.place.has_computer() {
            return Err(NO_FILES.to_owned());
        }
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
        let removed = match computer(home) {
            Ok(computer) => computer.remove(gathering, false).await,
            Err(why) => Err(ComputerError::Other(why)),
        };
        match removed {
            Ok(()) | Err(ComputerError::NotFound(_)) => (),
            // The error may name the path, which no log above debug does.
            Err(error) => {
                tracing::warn!("Couldn't remove an upload");
                tracing::debug!("Couldn't remove an upload: {error}");
            }
        }
    }

    /// On the cloud home, `path` as the agent's tools resolve it, without its
    /// `.`s: relative to the agent's working directory, and empty for that
    /// directory.
    pub(super) fn resolve(path: &str) -> PathBuf {
        let path = tools::path(path);
        path.components()
            .filter(|c| *c != Component::CurDir)
            .collect()
    }
}
