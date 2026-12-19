//! The files on the cloud home's computer that its clients have copies of,
//! which it watches for each client, so that the client hears which of its
//! copies are out of date. A watch is nobody's act, so it doesn't keep the
//! computer awake.

use std::{
    collections::BTreeMap,
    panic::AssertUnwindSafe,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures_util::FutureExt;
use lexe_bot_agent::computer::{Computer, ComputerError, EntryKind, FileStat};
use lexe_bot_core::{
    ids::FileHash,
    session::{
        FileChange, MAX_COPY_LEN, MAX_FILE_CHUNK_LEN, MAX_WATCHED_FILES,
        ToClient, WatchedFile,
    },
};
use lexe_byte_array::ByteArray;
use lexe_sha256::sha256;
use tokio::sync::watch;

use crate::{files::helpers, home::Home, hub::ClientId, start::Place};

/// How long a watch waits between its checks, and the least time between a
/// file's first two reports.
pub(crate) const CHECK_EVERY: Duration = if cfg!(test) {
    Duration::from_millis(50)
} else {
    Duration::from_secs(5)
};
/// The longest wait between a file's reports, and how long one that never
/// holds still goes unreported.
pub(crate) const MAX_WAIT: Duration = if cfg!(test) {
    Duration::from_secs(2)
} else {
    Duration::from_secs(10 * 60)
};

/// The files each client watches, if any.
#[derive(Default)]
pub struct Watches(Mutex<BTreeMap<ClientId, watch::Sender<Vec<WatchedFile>>>>);

/// A watched file, as the checks found it.
struct Watched {
    /// The hash its client last gave.
    given: FileHash,
    /// What its client takes it to hold: what it gave, then what the last
    /// report was of.
    told: Holds,
    found: Option<Found>,
    /// When it was last reported, and how long the next report waits.
    reported: Option<(Instant, Duration)>,
}

/// What the last check found at a file's path.
struct Found {
    /// `None` if nothing is there, or no plain file.
    stat: Option<FileStat>,
    /// What it holds, once read under `stat`.
    holds: Option<Holds>,
    /// When a check first found `stat`.
    at: Instant,
    /// A later check found `stat` too, [`CHECK_EVERY`] on.
    still: bool,
    /// Since when no check found it still.
    moving_since: Instant,
}

/// What is at a file's path.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Holds {
    Nothing,
    Bytes(FileHash),
    /// More than any client has a copy of, so it isn't read.
    TooMuch(FileStat),
}

/// Takes `client`'s `watch_files` of `files`, in place of its last.
pub(crate) fn watch(
    home: &Arc<Home>,
    client: ClientId,
    mut files: Vec<WatchedFile>,
) {
    if !matches!(home.place, Place::Cloud { computer: Some(_) }) {
        return;
    }
    files.truncate(MAX_WATCHED_FILES);
    let Some(files) = home.watches.set(client, files) else {
        return;
    };
    let home = home.clone();
    tokio::spawn(async move {
        let watching = AssertUnwindSafe(follow(&home, client, files));
        tokio::select! {
            watched = watching.catch_unwind() => if watched.is_err() {
                home.end_if_poisoned();
                home.watches.remove(client);
            },
            () = home.stopped() => (),
        }
    });
}

/// Checks `files`, at once and every [`CHECK_EVERY`], and reports to
/// `client` each that differs from its copy, until the watch ends.
async fn follow(
    home: &Home,
    client: ClientId,
    mut files: watch::Receiver<Vec<WatchedFile>>,
) {
    let mut watched = BTreeMap::<String, Watched>::new();
    loop {
        let set = files.borrow_and_update().clone();
        watched = set
            .iter()
            .map(|WatchedFile { path, hash }| {
                let file = match watched.remove(path) {
                    Some(file) => file.given(*hash),
                    None => Watched::new(*hash),
                };
                (path.clone(), file)
            })
            .collect();
        for WatchedFile { path, .. } in &set {
            // Another set waits for the file being checked alone.
            if !matches!(files.has_changed(), Ok(false)) {
                break;
            }
            let file = watched.get_mut(path).expect("Made of the set");
            if let Some(change) = check(&*home.computer, path, file).await {
                let path = path.clone();
                home.hub
                    .send_to(client, ToClient::FileDiffers { path, change });
            }
        }
        tokio::select! {
            changed = files.changed() => if changed.is_err() {
                return;
            },
            () = tokio::time::sleep(CHECK_EVERY) => (),
        }
    }
}

/// Looks at `file`, at `path`, and reads it if need be, returning what to
/// report of it.
async fn check(
    computer: &dyn Computer,
    path: &str,
    file: &mut Watched,
) -> Option<FileChange> {
    let path = helpers::resolve(path);
    let stat = match computer.stat(&path).await {
        Ok(stat) => (stat.kind == EntryKind::File).then_some(stat),
        Err(ComputerError::NotFound(_)) => None,
        // It can't be told now, as while the computer starts, or on a tool
        // server older than the call.
        Err(_) => return None,
    };
    let now = Instant::now();
    file.look(now, stat);
    if file.to_read(now) {
        let hash = hash(computer, &path).await.ok()?;
        file.read(hash);
    }
    file.report(now)
}

/// The hash of the file at `path`, read a piece at a time, and hashed off
/// the threads that serve the agent.
async fn hash(
    computer: &dyn Computer,
    path: &Path,
) -> Result<FileHash, ComputerError> {
    let mut context = sha256::Context::new();
    let mut at = 0;
    loop {
        let range = at..at + MAX_FILE_CHUNK_LEN;
        let piece = computer.read(path, Some(range)).await?.data;
        at += piece.len() as u64;
        let last = piece.is_empty() || at > MAX_COPY_LEN;
        let hashing = tokio::task::spawn_blocking(move || {
            context.update(&piece);
            context
        });
        context = hashing
            .await
            .map_err(|e| ComputerError::Other(e.to_string()))?;
        if last {
            return Ok(FileHash::from_array(context.finish().to_array()));
        }
    }
}

impl Watches {
    /// Whether a panic poisoned its lock.
    pub(crate) fn is_poisoned(&self) -> bool {
        self.0.is_poisoned()
    }

    /// Ends `client`'s watch.
    pub(crate) fn remove(&self, client: ClientId) {
        self.0.lock().unwrap().remove(&client);
    }

    /// Has `client` watch `files`, returning what a new watch follows, if
    /// it needs one.
    fn set(
        &self,
        client: ClientId,
        files: Vec<WatchedFile>,
    ) -> Option<watch::Receiver<Vec<WatchedFile>>> {
        let mut watches = self.0.lock().unwrap();
        if files.is_empty() {
            watches.remove(&client);
            return None;
        }
        if let Some(watch) = watches.get(&client) {
            watch.send_replace(files);
            return None;
        }
        let (tx, rx) = watch::channel(files);
        watches.insert(client, tx);
        Some(rx)
    }
}

impl Watched {
    fn new(given: FileHash) -> Self {
        Self {
            given,
            told: Holds::Bytes(given),
            found: None,
            reported: None,
        }
    }

    /// The file as its client's next set gives it. The same `hash` again is
    /// of a copy the client has yet to refresh, so what it was told stays.
    fn given(mut self, hash: FileHash) -> Self {
        if self.given != hash {
            self.given = hash;
            self.told = Holds::Bytes(hash);
        }
        self
    }

    /// Takes what a check at `now` found at its path.
    fn look(&mut self, now: Instant, stat: Option<FileStat>) {
        let mut moving_since = now;
        if let Some(found) = &mut self.found {
            let unmoved = now.saturating_duration_since(found.at);
            if found.stat == stat {
                found.still |= unmoved >= CHECK_EVERY;
                return;
            }
            if !found.still {
                moving_since = found.moving_since;
            }
            if unmoved >= MAX_WAIT {
                self.reported = None;
            }
        }
        let holds = match stat {
            None => Some(Holds::Nothing),
            Some(stat) if stat.size > MAX_COPY_LEN =>
                Some(Holds::TooMuch(stat)),
            Some(_) => None,
        };
        self.found = Some(Found {
            stat,
            holds,
            at: now,
            still: false,
            moving_since,
        });
    }

    /// Whether a report could go at `now`: the file holds still, so that
    /// one being written is reported once, or hasn't for [`MAX_WAIT`]; and
    /// the last report was long enough ago, so that one written over and
    /// over is reported ever less often.
    fn is_due(&self, now: Instant) -> bool {
        let settled = self.found.as_ref().is_some_and(|found| {
            let moving = now.saturating_duration_since(found.moving_since);
            found.still || moving >= MAX_WAIT
        });
        let waited = self
            .reported
            .is_none_or(|(at, wait)| now.saturating_duration_since(at) >= wait);
        settled && waited
    }

    /// Whether what it holds must be read, to tell at `now`.
    fn to_read(&self, now: Instant) -> bool {
        let unread = self.found.as_ref().is_some_and(|f| f.holds.is_none());
        unread && self.is_due(now)
    }

    /// Takes what it holds, read as it was last found.
    fn read(&mut self, hash: FileHash) {
        if let Some(found) = &mut self.found {
            found.holds = Some(Holds::Bytes(hash));
        }
    }

    /// What to report of it at `now`, if anything.
    fn report(&mut self, now: Instant) -> Option<FileChange> {
        if !self.is_due(now) {
            return None;
        }
        let found = self.found.as_mut()?;
        let holds = found.holds.filter(|holds| *holds != self.told)?;
        found.moving_since = now;
        self.told = holds;
        let wait = match self.reported {
            Some((_, wait)) => (wait * 2).min(MAX_WAIT),
            None => CHECK_EVERY,
        };
        self.reported = Some((now, wait));
        Some(match holds {
            Holds::Nothing => FileChange::Gone,
            Holds::Bytes(_) | Holds::TooMuch(_) => FileChange::Changed,
        })
    }
}

#[cfg(test)]
impl Watches {
    /// Whether no client watches anything.
    pub(crate) fn is_empty(&self) -> bool {
        self.0.lock().unwrap().is_empty()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// How many checks take [`MAX_WAIT`].
    const MAX: u32 = (MAX_WAIT.as_millis() / CHECK_EVERY.as_millis()) as u32;

    /// A file as a check finds it after `writes` writes, all of one size.
    fn stat(writes: u32) -> FileStat {
        FileStat {
            kind: EntryKind::File,
            size: 4,
            modified: writes.into(),
            changed: writes.into(),
        }
    }

    /// The hash of what the file holds after `writes` writes.
    fn written(writes: u32) -> FileHash {
        FileHash::of(&writes.to_le_bytes())
    }

    /// The reports of a file that its client has as of no write, each with
    /// the number of its check, where `found` gives how many writes each
    /// check finds it after, or that nothing is there.
    fn reports(
        checks: u32,
        found: impl Fn(u32) -> Option<u32>,
    ) -> Vec<(u32, FileChange)> {
        let start = Instant::now();
        let mut file = Watched::new(written(0));
        let mut reports = Vec::new();
        for n in 0..checks {
            let now = start + CHECK_EVERY * n;
            let writes = found(n);
            file.look(now, writes.map(stat));
            if file.to_read(now) {
                file.read(written(writes.expect("Read only if there")));
            }
            reports.extend(file.report(now).map(|change| (n, change)));
        }
        reports
    }

    /// A file being written is reported once it holds still.
    #[test]
    fn a_file_being_written_is_reported_once() {
        let writing = reports(MAX, |n| Some(n.min(9)));
        assert_eq!(writing, [(10, FileChange::Changed)]);
        // One that holds what its client has isn't, nor one that holds it
        // again by then.
        assert_eq!(reports(MAX, |_| Some(0)), []);
        assert_eq!(reports(MAX, |n| Some(u32::from(n == 5))), []);
    }

    /// A file that goes, then comes back as it was, is reported twice.
    #[test]
    fn a_file_gone_and_back_is_reported_twice() {
        let gone = reports(MAX, |n| (!(5..20).contains(&n)).then_some(0));
        let expected = [(6, FileChange::Gone), (21, FileChange::Changed)];
        assert_eq!(gone, expected);
    }

    /// A file written every third check, for good, is reported ever less
    /// often, and as at first again once it has held still for a while.
    #[test]
    fn a_file_that_never_stops_changing_is_reported_ever_less_often() {
        let still = 6 * MAX..8 * MAX;
        let writes = |n: u32| {
            let before = n.min(still.start);
            let after = n.saturating_sub(still.end);
            Some(before / 3 + after.div_ceil(3))
        };
        let at = reports(still.end + 30, writes)
            .into_iter()
            .map(|(n, change)| {
                assert_eq!(change, FileChange::Changed);
                n
            })
            .collect::<Vec<_>>();
        let waits = at.windows(2).map(|at| at[1] - at[0]).collect::<Vec<_>>();
        let again = at.iter().position(|n| *n > still.end).unwrap();
        let (busy, after) = waits.split_at(again - 1);
        let (first, rest) = busy.split_at(6);
        assert_eq!(first, [3, 3, 4, 8, 16, 32]);
        let seldom = |wait: &u32| (MAX..MAX + 3).contains(wait);
        assert!(rest.len() > 3 && rest.iter().all(seldom), "{rest:?}");
        assert_eq!(after[1..], [3, 3, 4, 8]);
    }

    /// A file that no check finds still is reported all the same, as seldom
    /// as any is.
    #[test]
    fn a_file_that_never_holds_still_is_reported() {
        let reported =
            [MAX, 2 * MAX, 3 * MAX].map(|n| (n, FileChange::Changed));
        assert_eq!(reports(3 * MAX + 1, Some), reported);
    }

    /// The same hash given again repeats no report, and another is what the
    /// file is told from next.
    #[test]
    fn a_set_given_again_repeats_no_report() {
        let start = Instant::now();
        let now = |n| start + CHECK_EVERY * n;
        let mut file = Watched::new(written(0));
        file.look(now(0), Some(stat(1)));
        file.look(now(1), Some(stat(1)));
        assert!(file.to_read(now(1)));
        file.read(written(1));
        assert_eq!(file.report(now(1)), Some(FileChange::Changed));
        let mut file = file.given(written(0));
        assert_eq!(file.report(now(5)), None);
        let mut file = file.given(written(1));
        assert_eq!(file.report(now(5)), None);
        let mut file = file.given(written(2));
        assert_eq!(file.report(now(5)), Some(FileChange::Changed));
    }
}
