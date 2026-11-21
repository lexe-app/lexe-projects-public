//! The files on the home's computer, which a client browses in its session:
//! listed and read live through the computer, as the agent's `list` and
//! `read` tools do, and never written to the log.
//!
//! Only the cloud home answers. On a user's own machine, a read reaches
//! whatever that user can read, and what a device may browse there is not
//! designed yet, so a machine home refuses every request.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    ffi::OsStr,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use lexe_bot_agent::{
    computer::{ComputerError, EntryKind},
    tools,
};
use lexe_bot_core::session::{
    FileEntry, FileKind, FileOutcome, FilesOutcome, MAX_FILE_ENTRIES,
    MAX_FILE_LEN, ToClient,
};

use crate::{home::Home, hub::ClientId, mark::Marks, start::Place};

/// How long a request waits for the computer to be ready, as a tool call
/// does, before it fails.
const READY_WAIT: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    Duration::from_secs(30)
};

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

/// Sends `client` the `message` of what `serve` gives, served off the task
/// that reads its session, so that a slow computer holds up none of its
/// other messages. A client with too many requests in flight is told so at
/// once.
fn spawn<T, F>(
    home: &Arc<Home>,
    client: ClientId,
    message: impl FnOnce(Result<T, String>) -> ToClient + Send + 'static,
    serve: impl FnOnce(Arc<Home>) -> F,
) where
    F: Future<Output = Result<T, String>> + Send + 'static,
{
    if !home.files.start(client) {
        let why = "Too many requests at once. Try again in a moment.";
        home.hub.send_to(client, message(Err(why.to_owned())));
        return;
    }
    let served = serve(home.clone());
    let home = home.clone();
    tokio::spawn(async move {
        let served = tokio::select! {
            served = served => Some(served),
            () = home.stopped() => None,
        };
        home.files.finish(client);
        if let Some(served) = served {
            home.hub.send_to(client, message(served));
        }
    });
}

/// The folder at `path`: folders first, then by name, as many as a message
/// lists. The agent's home lists without the mark's folder, which is the
/// home's own, not the user's; reading it isn't refused.
async fn listing(home: &Home, path: &str) -> Result<FilesOutcome, String> {
    let path = helpers::ready(home, path).await?;
    let mut entries = home
        .computer
        .list(&path)
        .await
        .map_err(|e| Target::Folder.why(e))?;
    if path.as_os_str().is_empty() {
        entries.retain(|e| e.name != Marks::DIR);
    }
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
    })
}

/// The file at `path`, or its size if a message can't carry it.
async fn reading(home: &Home, path: &str) -> Result<FileOutcome, String> {
    let path = helpers::ready(home, path).await?;
    let data = home
        .computer
        .read(&path, Some(0..MAX_FILE_LEN + 1))
        .await
        .map_err(|e| Target::File.why(e))?;
    let size = data.len() as u64;
    if size <= MAX_FILE_LEN {
        let path = helpers::shown(&path);
        return Ok(FileOutcome::Read { path, size, data });
    }
    // The read stopped past the limit, so the size comes from the folder's
    // listing, or failing that, is at least what was read.
    let size = helpers::size(home, &path).await.unwrap_or(size);
    Ok(FileOutcome::TooLarge {
        size,
        limit: MAX_FILE_LEN,
    })
}

/// How many requests each client has in flight.
#[derive(Default)]
pub struct InFlight(Mutex<BTreeMap<ClientId, usize>>);

impl InFlight {
    /// How many of a client's requests may be in flight at once.
    const MAX: usize = 4;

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

/// What a request acts on.
#[derive(Copy, Clone)]
enum Target {
    Folder,
    File,
}

impl Target {
    /// Why the computer failed to act on this, in words for the user, never
    /// the computer's own.
    fn why(self, error: ComputerError) -> String {
        let (what, verb) = match self {
            Self::Folder => ("folder", "list"),
            Self::File => ("file", "read"),
        };
        match error {
            ComputerError::Unavailable =>
                "The computer isn't running.".to_owned(),
            ComputerError::NotFound(_) => format!("No such {what}."),
            ComputerError::PermissionDenied(_) =>
                format!("The computer doesn't let the agent open this {what}."),
            ComputerError::Other(e) => {
                tracing::debug!("A client's file request failed: {e}");
                format!("Couldn't {verb} this {what}.")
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
        if matches!(home.place, Place::Machine { .. }) {
            return Err(
                "Files aren't available on this computer yet.".to_owned()
            );
        }
        let why = match tokio::time::timeout(READY_WAIT, home.computer.ready())
            .await
        {
            Ok(Ok(())) => return Ok(resolve(path)),
            Ok(Err(_)) => "The computer isn't running.",
            Err(_) => "The computer is still starting. Try again in a moment.",
        };
        Err(why.to_owned())
    }

    /// The size of the file at `path`, as its folder lists it.
    pub(super) async fn size(home: &Home, path: &Path) -> Option<u64> {
        let (folder, name) = (path.parent()?, path.file_name()?);
        let entries = home.computer.list(folder).await.ok()?;
        let entry =
            entries.into_iter().find(|e| OsStr::new(&e.name) == name)?;
        Some(entry.size)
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
