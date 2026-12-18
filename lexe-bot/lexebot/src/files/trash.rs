//! The cloud home's Trash, which a client moves what is in the home folder
//! to, lists, puts back from and deletes from for good. It is the
//! freedesktop.org Trash in the home folder, which the desktop's file
//! manager shares: `files/` holds each item under its id, and `info/` a
//! `<id>.trashinfo` saying where it was and when it was trashed. As the home
//! starts, it deletes for good what has been there more than
//! [`TRASH_DAYS`], whoever trashed it.

use std::{
    collections::BTreeSet,
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use jiff::{SignedDuration, Timestamp, civil::DateTime, tz::TimeZone};
use lexe_bot_agent::computer::{Computer, ComputerError, EntryKind};
use lexe_bot_core::{
    session::{
        FileTrashedOutcome, MAX_FILE_ENTRIES, TRASH_DAYS, ToClient, TrashEntry,
        TrashListedOutcome, TrashRestoredOutcome,
    },
    text,
};
use lexe_crypto::rng::{RngExt, SysRng};
use lexe_hex::hex;
use percent_encoding::AsciiSet;

use super::{Act, Target, change, spawn};
use crate::{home::Home, hub::ClientId, mark::Marks, start::Place};

/// The Trash, in the home folder.
const DIR: &str = ".local/share/Trash";
/// The home folder, as an info's `Path=` gives it: where the computer's
/// tool server starts.
const HOME: &str = "/home/agent";
/// What an info's file name ends with, after the id.
const INFO: &str = ".trashinfo";
/// What the file that reserves an id for an item before it moves ends with.
const RESERVING: &str = ".reserving";
/// How an info's `DeletionDate=` gives a time: the desktop's local time,
/// which is UTC.
const DATE: &str = "%Y-%m-%dT%H:%M:%S";
/// What an info's `Path=` percent-encodes, as GLib does: all but the
/// unreserved characters of RFC 3986 and `/`.
const ENCODED: &AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'/');
/// How long the sweep waits for the computer before it asks again.
const READY_RETRY: Duration = Duration::from_secs(60);
/// How old a reservation left by a move that never finished is before the
/// sweep removes it.
const LEFTOVER: SignedDuration = SignedDuration::from_hours(24);

/// Why a home without a Trash refuses a request of it.
const NO_TRASH: &str = "This computer has no Trash.";
/// Why an `id` that names no entry fails.
const NOT_IN_TRASH: &str = "This file or folder isn't in the Trash.";

/// Answers `client`'s `trash_file` `request` for `path`.
pub(crate) fn trash(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    path: String,
) {
    let message = move |trashed| ToClient::FileTrashed {
        request,
        outcome: match trashed {
            Ok(entry) => FileTrashedOutcome::Done { entry },
            Err(why) => FileTrashedOutcome::Failed { why },
        },
    };
    spawn(home, client, message, |home| async move {
        trashing(&home, &path).await
    });
}

/// Answers `client`'s `list_trash` `request`.
pub(crate) fn list(home: &Arc<Home>, client: ClientId, request: u64) {
    let message = move |listed| ToClient::TrashListed {
        request,
        outcome: match listed {
            Ok(entries) => TrashListedOutcome::Listed { entries },
            Err(why) => TrashListedOutcome::Failed { why },
        },
    };
    spawn(home, client, message, |home| async move {
        let computer = helpers::computer(&home)?;
        super::helpers::wait(&home).await?;
        let mut entries = helpers::entries(computer)
            .await
            .map_err(|e| Act::ListTrash.why(e))?;
        entries.truncate(MAX_FILE_ENTRIES);
        Ok(entries)
    });
}

/// Answers `client`'s `restore_trash` `request` for entry `id`.
pub(crate) fn restore(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    id: String,
) {
    let message = move |restored| ToClient::TrashRestored {
        request,
        outcome: match restored {
            Ok(path) => TrashRestoredOutcome::Done { path },
            Err(why) => TrashRestoredOutcome::Failed { why },
        },
    };
    spawn(home, client, message, |home| async move {
        restoring(&home, &id).await
    });
}

/// Answers `client`'s `delete_trash` `request` for entry `id`, or for all
/// that is in the Trash.
pub(crate) fn delete(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    id: Option<String>,
) {
    change(home, client, request, |home| async move {
        let computer = helpers::computer(&home)?;
        let id = id.as_deref().map(helpers::checked).transpose()?;
        super::helpers::wait(&home).await?;
        match id {
            Some(id) => match helpers::delete_entry(computer, id).await {
                Ok(true) => Ok(()),
                Ok(false) => Err(NOT_IN_TRASH.to_owned()),
                Err(error) => Err(Act::Delete.why(error)),
            },
            None => helpers::empty(computer).await,
        }
    });
}

/// Deletes for good what has been in the cloud home's Trash more than
/// [`TRASH_DAYS`], once its computer is ready, with what a move into it
/// left that never finished.
pub(crate) async fn sweep(home: Arc<Home>) {
    while home.computer.ready().await.is_err() {
        tokio::time::sleep(READY_RETRY).await;
    }
    match swept(&*home.computer, Timestamp::now()).await {
        Ok(0) => (),
        Ok(deleted) => tracing::info!(
            "Deleted {deleted} entries from the Trash for good, as they were \
             old"
        ),
        Err(error) => {
            tracing::warn!("Couldn't empty the Trash of what was old");
            tracing::debug!(
                "Couldn't empty the Trash of what was old: {error}"
            );
        }
    }
}

/// Moves the file or folder at `path`, in the home folder, to the Trash,
/// under the first id free for its name, as [`text::trash_id`] numbers
/// them. The id is reserved by its info, then the item moves; a
/// move that fails takes the info away again. An item only moves, never
/// copies, so one on another disk fails.
async fn trashing(home: &Home, path: &str) -> Result<TrashEntry, String> {
    let computer = helpers::computer(home)?;
    let path = helpers::trashable(home, path)?;
    super::helpers::wait(home).await?;

    let name = path.file_name().expect("A trashable path has a name");
    let name = name.to_str().expect("A path from a string is one");
    let folder = path.parent().expect("A trashable path has a parent");
    let entries = computer.list(folder).await.map_err(|e| Act::Trash.why(e))?;
    let kind = entries
        .iter()
        .find(|entry| entry.name == name)
        .map(|entry| entry.kind)
        .ok_or_else(|| Act::Trash.why(ComputerError::NotFound(path.clone())))?;

    let info = Info {
        path: Path::new(HOME).join(&path),
        deleted: Timestamp::now(),
    };
    let reserved = helpers::reserve(computer, name, &info.text()).await;
    let id = reserved.map_err(|e| Act::Trash.why(e))?;
    if let Err(error) = computer.rename(&path, &helpers::file(&id), false).await
    {
        helpers::remove_quietly(computer, &helpers::info(&id)).await;
        return Err(Act::Trash.why(error));
    }
    Ok(info.entry(id, kind == EntryKind::Dir))
}

/// Puts entry `id` back where it was, as its info says, making its folder
/// again if gone, and under a name made free as
/// [`text::free_file_name`] makes one if its own is taken there. Gives
/// where it went, in the form `list_files` takes.
async fn restoring(home: &Home, id: &str) -> Result<String, String> {
    let computer = helpers::computer(home)?;
    let id = helpers::checked(id)?;
    super::helpers::wait(home).await?;

    let info = match computer.read(&helpers::info(id), None).await {
        Ok(read) => Info::parse(&String::from_utf8_lossy(&read.data)),
        Err(ComputerError::NotFound(_)) => return Err(NOT_IN_TRASH.to_owned()),
        Err(error) => return Err(Act::Restore.why(error)),
    };
    let Some(info) = info else {
        let why = "The Trash has no record of where this file or folder was.";
        return Err(why.to_owned());
    };
    let to = helpers::shown(&info.path);
    let to = Path::new(&to);
    let refused = to.as_os_str().is_empty()
        || to.starts_with(Marks::DIR)
        || helpers::in_trash(to);
    if refused {
        let why = "This file or folder can't be put back where it was.";
        return Err(why.to_owned());
    }

    // Whether it is a folder, which names it with no extension. A link
    // that leads nowhere is none, and if nothing is there, the move says.
    let trashed = helpers::file(id);
    let folder = match computer.stat(&trashed).await {
        Ok(stat) => stat.kind == EntryKind::Dir,
        Err(ComputerError::NotFound(_)) => false,
        Err(error) => return Err(Act::Restore.why(error)),
    };
    let parent = to.parent().expect("A path with a name has a parent");
    let name = info.name();
    helpers::make_folders(computer, parent)
        .await
        .map_err(|e| Act::Restore.why(e))?;
    let entries = computer
        .list(parent)
        .await
        .map_err(|e| Act::Restore.why(e))?;
    let taken = entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>();
    let name = if folder {
        text::free_name(name, &taken)
    } else {
        text::free_file_name(name, &taken)
    };
    let to = parent.join(name);
    match computer.rename(&trashed, &to, false).await {
        Ok(()) => (),
        Err(ComputerError::NotFound(_)) => return Err(NOT_IN_TRASH.to_owned()),
        Err(error) => return Err(Act::Restore.why(error)),
    }

    helpers::remove_quietly(computer, &helpers::info(id)).await;
    helpers::forget_size(computer, id).await;
    Ok(to.to_string_lossy().into_owned())
}

/// Deletes for good each entry of the Trash deleted more than
/// [`TRASH_DAYS`] before `now`, and each reservation older than
/// [`LEFTOVER`], going on past what fails. An entry whose info doesn't say
/// when stays. Gives how many entries went.
async fn swept(
    computer: &dyn Computer,
    now: Timestamp,
) -> Result<usize, ComputerError> {
    let infos = Path::new(DIR).join("info");
    let names = match computer.list(&infos).await {
        Ok(entries) => entries.into_iter().map(|entry| entry.name),
        Err(ComputerError::NotFound(_)) => return Ok(0),
        Err(error) => return Err(error),
    };
    let days = i64::try_from(TRASH_DAYS).expect("Few days");
    let oldest = now - SignedDuration::from_hours(24 * days);
    let mut deleted = 0;
    for name in names {
        if name.ends_with(RESERVING) {
            let path = infos.join(&name);
            let stat = computer.stat(&path).await.ok();
            let modified = stat.and_then(|stat| {
                Timestamp::from_nanosecond(stat.modified.into()).ok()
            });
            if modified.is_some_and(|at| now.duration_since(at) > LEFTOVER) {
                helpers::remove_quietly(computer, &path).await;
            }
            continue;
        }
        let Some(id) = name.strip_suffix(INFO) else {
            continue;
        };
        let info = helpers::read_info(computer, id).await;
        let old = info.is_some_and(|info| info.deleted < oldest);
        if !old {
            continue;
        }
        match helpers::delete_entry(computer, id).await {
            Ok(was) => deleted += usize::from(was),
            // The error may name the entry, which no log above debug does.
            Err(error) =>
                tracing::debug!("Couldn't delete {id} from the Trash: {error}"),
        }
    }
    Ok(deleted)
}

/// What an entry's info says.
#[derive(Debug, Eq, PartialEq)]
struct Info {
    /// Where it was: absolute, without `.`s and `..`s, and with a name.
    path: PathBuf,
    deleted: Timestamp,
}

impl Info {
    /// The info, as the Trash keeps it.
    fn text(&self) -> String {
        let path = self.path.to_string_lossy();
        let path = percent_encoding::utf8_percent_encode(&path, ENCODED);
        let deleted = self.deleted.to_zoned(TimeZone::UTC).strftime(DATE);
        format!("[Trash Info]\nPath={path}\nDeletionDate={deleted}\n")
    }

    /// The info of `text`, or `None` if it isn't one this reads: its group,
    /// with an absolute `Path=`, percent-encoded UTF-8, and a
    /// `DeletionDate=`.
    fn parse(text: &str) -> Option<Self> {
        let (mut path, mut deleted, mut in_group) = (None, None, false);
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_group = line == "[Trash Info]";
            } else if let Some((key, value)) = line.split_once('=')
                && in_group
            {
                match key.trim_end() {
                    "Path" => path = Some(value.trim_start()),
                    "DeletionDate" => deleted = Some(value.trim_start()),
                    _ => (),
                }
            }
        }

        let path = percent_encoding::percent_decode_str(path?);
        let path = PathBuf::from(path.decode_utf8().ok()?.into_owned());
        let mut components = path.components();
        let plain = components.next() == Some(Component::RootDir)
            && components.all(|c| matches!(c, Component::Normal(_)));
        if !plain || path.file_name().is_none() {
            return None;
        }
        let deleted = DateTime::strptime(DATE, deleted?).ok()?;
        let deleted = TimeZone::UTC.to_timestamp(deleted).ok()?;
        Some(Self { path, deleted })
    }

    /// Its name where it was.
    fn name(&self) -> &str {
        let name = self.path.file_name().expect("An info's path has a name");
        name.to_str().expect("An info's path is UTF-8")
    }

    /// The entry `id` that this is the info of.
    fn entry(&self, id: String, folder: bool) -> TrashEntry {
        let from = self.path.parent().expect("An info's path has a parent");
        TrashEntry {
            id,
            name: self.name().to_owned(),
            from: helpers::shown(from),
            deleted: u64::try_from(self.deleted.as_second()).unwrap_or(0),
            folder,
        }
    }
}

mod helpers {
    use super::*;

    /// The home's computer, which keeps its Trash, on a cloud home.
    pub(super) fn computer(home: &Home) -> Result<&dyn Computer, String> {
        match home.place {
            Place::Cloud { .. } => Ok(&*home.computer),
            Place::Machine { .. } => Err(NO_TRASH.to_owned()),
        }
    }

    /// `path`, resolved as for `list_files`, if what is there may go to the
    /// Trash: in the home folder, by a path from it without `..`, and
    /// neither the home's own folder, the Trash, what holds the Trash, nor
    /// what is in it. As [`Target::changeable`], this guards against a
    /// slip, not a path through a link.
    pub(super) fn trashable(
        home: &Home,
        path: &str,
    ) -> Result<PathBuf, String> {
        let path = Target::changeable(home, path)?.path;
        if !path.components().all(|c| matches!(c, Component::Normal(_))) {
            let why = "Only what is in the home folder goes to the Trash.";
            return Err(why.to_owned());
        }
        if Path::new(DIR).starts_with(&path) {
            return Err("The Trash can't go in the Trash.".to_owned());
        }
        if in_trash(&path) {
            let why = "This file or folder is in the Trash already.";
            return Err(why.to_owned());
        }
        Ok(path)
    }

    /// Whether `path`, from the home folder, is in the Trash.
    pub(super) fn in_trash(path: &Path) -> bool {
        path.starts_with(DIR)
    }

    /// `id`, if it names an entry right in `files/`: not empty, not `.` or
    /// `..`, and with no `/` or NUL. This keeps a client's request in the
    /// Trash.
    pub(super) fn checked(id: &str) -> Result<&str, String> {
        let named = !id.is_empty()
            && id != "."
            && id != ".."
            && !id.contains(['/', '\0']);
        if named {
            Ok(id)
        } else {
            Err(NOT_IN_TRASH.to_owned())
        }
    }

    /// Where entry `id` is kept.
    pub(super) fn file(id: &str) -> PathBuf {
        Path::new(DIR).join("files").join(id)
    }

    /// Entry `id`'s info.
    pub(super) fn info(id: &str) -> PathBuf {
        Path::new(DIR).join("info").join(format!("{id}{INFO}"))
    }

    /// `path`, absolute, in the form `list_files` takes: from the home
    /// folder if in it, and otherwise as it is.
    pub(super) fn shown(path: &Path) -> String {
        let shown = path.strip_prefix(HOME).unwrap_or(path);
        shown.to_string_lossy().into_owned()
    }

    /// Reserves the first id for `name` that no entry nor info has, by
    /// putting `text` as its info, which nothing replaces, and gives it.
    /// Makes the Trash's folders if missing.
    pub(super) async fn reserve(
        computer: &dyn Computer,
        name: &str,
        text: &str,
    ) -> Result<String, ComputerError> {
        let random = hex::encode(&SysRng::new().gen_bytes::<8>());
        let reserving = Path::new(DIR)
            .join("info")
            .join(format!("{random}{RESERVING}"));
        computer.write(&reserving, text.as_bytes()).await?;
        match computer.create_dir(&Path::new(DIR).join("files")).await {
            Ok(()) | Err(ComputerError::Exists(_)) => (),
            Err(error) => {
                remove_quietly(computer, &reserving).await;
                return Err(error);
            }
        }

        let reserved = async {
            let taken = ids(computer).await?;
            // A clash is a race with another move into the Trash.
            let free = (1..)
                .map(|n| text::trash_id(name, n))
                .filter(|id| !taken.contains(id))
                .take(16);
            for id in free {
                match computer.rename(&reserving, &info(&id), false).await {
                    Ok(()) => return Ok(id),
                    Err(ComputerError::Exists(_)) => (),
                    Err(error) => return Err(error),
                }
            }
            Err(ComputerError::Other("No free name in the Trash".to_owned()))
        };
        let reserved = reserved.await;
        if reserved.is_err() {
            remove_quietly(computer, &reserving).await;
        }
        reserved
    }

    /// The ids that the Trash's entries and infos have.
    async fn ids(
        computer: &dyn Computer,
    ) -> Result<BTreeSet<String>, ComputerError> {
        let files = computer.list(&Path::new(DIR).join("files")).await?;
        let infos = computer.list(&Path::new(DIR).join("info")).await?;
        let infos = infos.into_iter().filter_map(|entry| {
            entry.name.strip_suffix(INFO).map(str::to_owned)
        });
        Ok(files
            .into_iter()
            .map(|entry| entry.name)
            .chain(infos)
            .collect())
    }

    /// What is in the Trash, newest first: each entry with an info that
    /// [`Info::parse`] reads. An entry without one, or an info without an
    /// entry, is left out.
    pub(super) async fn entries(
        computer: &dyn Computer,
    ) -> Result<Vec<TrashEntry>, ComputerError> {
        let files = match computer.list(&Path::new(DIR).join("files")).await {
            Ok(files) => files,
            Err(ComputerError::NotFound(_)) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut entries = Vec::new();
        for file in files {
            let Some(info) = read_info(computer, &file.name).await else {
                continue;
            };
            entries.push(info.entry(file.name, file.kind == EntryKind::Dir));
        }
        entries.sort_by(|a, b| b.deleted.cmp(&a.deleted).then(a.id.cmp(&b.id)));
        Ok(entries)
    }

    /// Entry `id`'s info, or `None` if it has none this reads.
    pub(super) async fn read_info(
        computer: &dyn Computer,
        id: &str,
    ) -> Option<Info> {
        let read = match computer.read(&info(id), None).await {
            Ok(read) => read,
            Err(ComputerError::NotFound(_)) => return None,
            Err(error) => {
                tracing::debug!(
                    "Couldn't read the Trash's info of {id}: {error}"
                );
                return None;
            }
        };
        let info = Info::parse(&String::from_utf8_lossy(&read.data));
        if info.is_none() {
            tracing::debug!("The Trash's info of {id} doesn't parse");
        }
        info
    }

    /// Deletes entry `id` for good, then its info, and gives whether either
    /// was there.
    pub(super) async fn delete_entry(
        computer: &dyn Computer,
        id: &str,
    ) -> Result<bool, ComputerError> {
        let mut was = true;
        match computer.remove(&file(id), true).await {
            Ok(()) => (),
            Err(ComputerError::NotFound(_)) => was = false,
            Err(error) => return Err(error),
        }
        match computer.remove(&info(id), false).await {
            Ok(()) => was = true,
            Err(ComputerError::NotFound(_)) => (),
            Err(error) => return Err(error),
        }
        forget_size(computer, id).await;
        Ok(was)
    }

    /// Deletes all that is in the Trash for good, going on past what fails.
    pub(super) async fn empty(computer: &dyn Computer) -> Result<(), String> {
        let mut failed = None;
        for (folder, recursive) in [("files", true), ("info", false)] {
            let folder = Path::new(DIR).join(folder);
            let entries = match computer.list(&folder).await {
                Ok(entries) => entries,
                Err(ComputerError::NotFound(_)) => continue,
                Err(error) => {
                    failed = failed.or(Some(error));
                    continue;
                }
            };
            for entry in entries {
                let path = folder.join(entry.name);
                match computer.remove(&path, recursive).await {
                    Ok(()) | Err(ComputerError::NotFound(_)) => (),
                    Err(error) => failed = failed.or(Some(error)),
                }
            }
        }
        let sizes = Path::new(DIR).join("directorysizes");
        remove_quietly(computer, &sizes).await;
        match failed {
            Some(error) => Err(Act::Empty.why(error)),
            None => Ok(()),
        }
    }

    /// Makes the folder at `path` and those it is in, where missing.
    pub(super) async fn make_folders(
        computer: &dyn Computer,
        path: &Path,
    ) -> Result<(), ComputerError> {
        let mut made = PathBuf::new();
        for component in path.components() {
            made.push(component);
            if matches!(component, Component::Normal(_)) {
                match computer.create_dir(&made).await {
                    Ok(()) | Err(ComputerError::Exists(_)) => (),
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(())
    }

    /// Takes entry `id`'s line out of the Trash's `directorysizes`, the
    /// cache of its folders' sizes, if it has one.
    pub(super) async fn forget_size(computer: &dyn Computer, id: &str) {
        let path = Path::new(DIR).join("directorysizes");
        let Ok(read) = computer.read(&path, None).await else {
            return;
        };
        let sizes = String::from_utf8_lossy(&read.data);
        // `<size> <modified> <percent-encoded id>`
        let other = |line: &&str| {
            let named = line.splitn(3, ' ').nth(2).map(|named| {
                percent_encoding::percent_decode_str(named).decode_utf8_lossy()
            });
            named.is_none_or(|named| named != id)
        };
        let kept = sizes.lines().filter(other).collect::<Vec<_>>();
        if kept.len() == sizes.lines().count() {
            return;
        }
        let kept = kept.into_iter().map(|line| format!("{line}\n"));
        let kept = kept.collect::<String>();
        if let Err(error) = computer.write(&path, kept.as_bytes()).await {
            tracing::debug!("Couldn't change the Trash's sizes: {error}");
        }
    }

    /// Removes the file at `path`, if it is there, saying only in the log if
    /// that fails.
    pub(super) async fn remove_quietly(computer: &dyn Computer, path: &Path) {
        match computer.remove(path, false).await {
            Ok(()) | Err(ComputerError::NotFound(_)) => (),
            Err(error) =>
                tracing::debug!("Couldn't remove from the Trash: {error}"),
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_agent::test_utils::MemoryComputer;
    use lexe_bot_core::session::ComputerState;

    use super::*;

    /// The sweep removes a reservation a day old, which a move that never
    /// finished left, and leaves a newer one, of a move under way.
    #[tokio::test]
    async fn the_sweep_removes_what_moves_left() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        let reserving = Path::new(DIR).join(format!("info/a{RESERVING}"));
        computer.write(&reserving, b"[Trash Info]").await.unwrap();
        let modified = computer.stat(&reserving).await.unwrap().modified;
        let modified = Timestamp::from_nanosecond(modified.into()).unwrap();

        let soon = modified + SignedDuration::from_hours(23);
        assert_eq!(swept(&computer, soon).await, Ok(0));
        assert!(computer.file(&reserving).is_some());
        let later = modified + SignedDuration::from_hours(25);
        assert_eq!(swept(&computer, later).await, Ok(0));
        assert!(computer.file(&reserving).is_none());
    }

    #[test]
    fn infos_round_trip() {
        let deleted = "2026-11-30T21:05:09".parse::<DateTime>().unwrap();
        let info = Info {
            path: PathBuf::from("/home/agent/Notes été/old plan #1.md"),
            deleted: TimeZone::UTC.to_timestamp(deleted).unwrap(),
        };
        let text = info.text();
        assert_eq!(
            text,
            "[Trash Info]\n\
             Path=/home/agent/Notes%20%C3%A9t%C3%A9/old%20plan%20%231.md\n\
             DeletionDate=2026-11-30T21:05:09\n"
        );
        assert_eq!(Info::parse(&text), Some(info));
    }

    #[test]
    fn infos_parse_as_others_write_them() {
        let text = "[Other]\nPath=/elsewhere\n\n[Trash Info]\n\
                    DeletionDate = 2026-01-02T03:04:05\nPath = /tmp/a b\n";
        let info = Info::parse(text).unwrap();
        assert_eq!(info.path, Path::new("/tmp/a b"));
        let entry = info.entry("a b".to_owned(), false);
        assert_eq!(entry.from, "/tmp");
        assert_eq!(entry.name, "a b");

        let unread = [
            "Path=/home/agent/a\nDeletionDate=2026-01-02T03:04:05",
            "[Trash Info]\nPath=a\nDeletionDate=2026-01-02T03:04:05",
            "[Trash Info]\nPath=/home/agent/../a\n\
             DeletionDate=2026-01-02T03:04:05",
            "[Trash Info]\nPath=/\nDeletionDate=2026-01-02T03:04:05",
            "[Trash Info]\nPath=/home/agent/%FF\n\
             DeletionDate=2026-01-02T03:04:05",
            "[Trash Info]\nPath=/home/agent/a\nDeletionDate=yesterday",
            "[Trash Info]\nPath=/home/agent/a",
        ];
        for text in unread {
            assert_eq!(Info::parse(text), None, "{text}");
        }
    }

    #[test]
    fn only_a_plain_name_is_an_id() {
        for id in ["plan.md", "plan.2.md", ".env", "...", "a b"] {
            assert_eq!(helpers::checked(id), Ok(id));
        }
        for id in ["", ".", "..", "a/b", "/", "../info", "a\0b"] {
            assert!(helpers::checked(id).is_err(), "{id:?}");
        }
    }
}
