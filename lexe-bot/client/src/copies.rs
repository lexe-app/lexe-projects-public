//! The copies this device keeps of what its user opened on the account's
//! cloud homes, which open while their home sleeps: each file, up to
//! [`MAX_COPY_LEN`](lexe_bot_core::session::MAX_COPY_LEN), and the last
//! listing of each folder, in the [`FileCache`]'s size, the ones opened
//! longest ago going first.
//!
//! The account's state holds what each copy is of, its `CopyHead`, and
//! decides at once what is kept. The platform holds the heads and bodies,
//! sealed, and follows by `CopyJob`s, which the backend does in order.
//!
//! While a cloud home's session is open, it watches the files it is told
//! of: those this device has copies of, and the one that shows. A
//! copied file that the home says changed is read again, one at a time. The
//! one in Files offers the new version. A page opened in a chat takes it.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::Duration,
};

use lexe_bot_core::{
    api::DeletedDesktop,
    ids::{CopyId, FileHash, HomeId},
    session::{
        FileChange, FilesOutcome, MAX_FILE_LEN, MAX_WATCHED_FILES, ToHome,
        WatchedFile,
    },
};
use lexe_crypto::rng::SysRng;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::{
    account::AccountState,
    client::Effect,
    files::{Download, FileRangeView, Newer, PAGE_FAILED, Read, request_path},
};

/// How often a home is told anew which files to watch, at most.
pub const WATCH_EVERY: Duration = match cfg!(test) {
    true => Duration::from_millis(50),
    false => Duration::from_secs(1),
};
/// How often the copies' heads are kept anew while their home is awake, so
/// that they still say when they last matched if the client ends at once.
pub const MATCHED_EVERY: Duration = match cfg!(test) {
    true => Duration::from_millis(200),
    false => Duration::from_secs(5 * 60),
};
/// The longest that the paths a home is told to watch may be together, so
/// that they fit in a message.
const MAX_WATCHED_LEN: usize = 1024 * 1024;

/// How much of the homes' files this device keeps copies of, so that they
/// open while their home sleeps.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum FileCache {
    /// None.
    Off,
    /// 100 MB.
    #[default]
    Mb100,
    /// 500 MB.
    Mb500,
    /// 1 GB.
    Gb1,
}

/// What a copy is of, as the device keeps it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct CopyHead {
    pub home: HomeId,
    pub kind: CopyKind,
    /// As the home resolves it.
    pub path: String,
    /// The SHA-256 of the copy's bytes.
    pub hash: FileHash,
    /// The copy's, in bytes.
    pub size: u64,
    /// When the home last had it as it is here, in unix milliseconds: a
    /// file's, as far as the home said; a folder's, when it was listed.
    pub matched_at: u64,
    /// When the user last opened it, in unix milliseconds.
    pub opened_at: u64,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CopyKind {
    /// Its bytes.
    File,
    /// The [`FilesOutcome`] that listed it, as JSON.
    Folder,
}

/// What the platform is to do about the copies, in order.
pub(crate) enum CopyJob {
    /// Keep each head, with its body, or the body already kept.
    Keep(Vec<(CopyId, CopyHead, Option<Vec<u8>>)>),
    Remove(Vec<CopyId>),
    /// Give its body to [`AccountState::copy_loaded`].
    Load(CopyId, u64),
}

/// The copies this device keeps.
#[derive(Default)]
pub(crate) struct Copies {
    pub cache: FileCache,
    kept: BTreeMap<(HomeId, CopyKind, String), Kept>,
    /// What each home watches, while its session is open and it can.
    watches: BTreeMap<HomeId, Watch>,
    /// Homes whose status says they cannot watch files this session.
    pub no_watch: BTreeSet<HomeId>,
}

/// A copy kept.
struct Kept {
    id: CopyId,
    head: CopyHead,
    /// Identifies the body a load asked for, even across A → B → A.
    generation: u64,
    /// The home said that its file has changed, and it wasn't read since.
    differs: bool,
}

/// What a home watches for this device.
#[derive(Default)]
struct Watch {
    /// The files, as the home was last told.
    told: Vec<WatchedFile>,
    /// It was told within [`WATCH_EVERY`].
    told_lately: bool,
    /// The copied files that changed, to read again in turn.
    changed: VecDeque<String>,
    /// The one being read.
    reading: Option<Download>,
}

impl FileCache {
    /// In bytes.
    fn size(self) -> u64 {
        match self {
            Self::Off => 0,
            Self::Mb100 => 100_000_000,
            Self::Mb500 => 500_000_000,
            Self::Gb1 => 1_000_000_000,
        }
    }
}

impl Copies {
    /// The copies that the device keeps as `heads`, and those it is to
    /// remove: past the cache's size, or an earlier one of the same thing,
    /// as a removal that failed leaves.
    pub fn new(
        cache: FileCache,
        mut heads: Vec<(CopyId, CopyHead)>,
    ) -> (Self, Vec<CopyId>) {
        heads.sort_by_key(|(_, head)| head.opened_at);
        let mut copies = Self {
            cache,
            ..Self::default()
        };
        let mut gone = Vec::new();
        for (id, head) in heads {
            let place = (head.home, head.kind, head.path.clone());
            let differs = false;
            let kept = Kept {
                id,
                head,
                generation: 0,
                differs,
            };
            let earlier = copies.kept.insert(place, kept);
            gone.extend(earlier.map(|copy| copy.id));
        }
        gone.extend(copies.take_excess(|_| {}));
        (copies, gone)
    }

    /// Whether a copy of the `kind` at `path` on `home` is kept.
    pub fn has(&self, home: HomeId, kind: CopyKind, path: String) -> bool {
        self.kept.contains_key(&(home, kind, path))
    }

    /// The hash of the copy of the file at `path` on `home`, if it has
    /// `size` and the home, which watches it, hasn't said that it changed.
    pub fn current(
        &self,
        home: HomeId,
        path: &str,
        size: u64,
    ) -> Option<FileHash> {
        let copy = self.kept.get(&Self::file(home, path))?;
        let current = self.watches.contains_key(&home)
            && !copy.differs
            && copy.head.size == size;
        current.then_some(copy.head.hash)
    }

    pub fn refreshing(&self, home: HomeId, path: &str) -> bool {
        self.needs_refresh(home, path)
            && self.watches.get(&home).is_some_and(|watch| {
                watch.reading.as_ref().is_some_and(|d| d.path() == path)
                    || watch.changed.iter().any(|queued| queued == path)
            })
    }

    pub fn needs_refresh(&self, home: HomeId, path: &str) -> bool {
        self.kept
            .get(&Self::file(home, path))
            .is_some_and(|copy| copy.differs)
    }

    /// Where the copy of the file at `path` on `home` is kept.
    fn file(home: HomeId, path: &str) -> (HomeId, CopyKind, String) {
        (home, CopyKind::File, path.to_owned())
    }

    /// Takes out the copies past the cache's size, the ones opened longest
    /// ago first.
    fn take_excess(
        &mut self,
        mut changed: impl FnMut(&CopyHead),
    ) -> Vec<CopyId> {
        let mut copies = self.kept.values().collect::<Vec<_>>();
        copies.sort_by_key(|copy| Reverse(copy.head.opened_at));
        let mut left = self.cache.size();
        let excess = copies.into_iter().filter(|copy| {
            let fits = left.checked_sub(copy.head.cost());
            left = fits.unwrap_or(0);
            fits.is_none()
        });
        let excess = excess
            .map(|copy| {
                if copy.differs {
                    changed(&copy.head);
                }
                copy.id
            })
            .collect::<Vec<_>>();
        self.kept.retain(|_, copy| !excess.contains(&copy.id));
        excess
    }
}

impl CopyHead {
    /// What the copy counts for in the cache: its bytes, and an allowance
    /// for its head, so that a great many small ones count too.
    fn cost(&self) -> u64 {
        self.size + 1024
    }
}

impl AccountState {
    // --- What is kept --- //

    /// Sets how much this device keeps, dropping at once what no longer
    /// fits.
    pub fn set_file_cache(&mut self, cache: FileCache) {
        self.copies.cache = cache;
        self.drop_excess();
        let homes = self.copies.watches.keys().copied().collect::<Vec<_>>();
        for home in homes {
            self.watch_files(home);
        }
    }

    /// Whether this device keeps copies of `home`'s files.
    pub fn copies_of(&self, home: HomeId) -> bool {
        self.copies.cache != FileCache::Off && self.is_cloud(&home)
    }

    /// Keeps `data`, whose SHA-256 is `hash`, as the copy of the `kind` at
    /// `path` on `home`, which the user opened, as the home gave it at
    /// `now`.
    pub fn keep_copy(
        &mut self,
        home: HomeId,
        kind: CopyKind,
        path: String,
        hash: FileHash,
        data: Vec<u8>,
        now: u64,
    ) {
        if !self.copies_of(home) {
            return;
        }
        let head = CopyHead {
            home,
            kind,
            path,
            hash,
            size: data.len() as u64,
            matched_at: now,
            opened_at: now,
        };
        self.put_copy(head, data);
    }

    /// `home` listed a folder at `now`, as `outcome`: keeps its copy, and
    /// drops those of what was in it and no longer is.
    pub fn folder_listed(
        &mut self,
        home: HomeId,
        outcome: &FilesOutcome,
        now: u64,
    ) {
        let FilesOutcome::Listed {
            path,
            entries,
            more,
            ..
        } = outcome
        else {
            return;
        };
        if !self.copies_of(home) {
            return;
        }
        if !more {
            let names = entries.iter().map(|entry| entry.name.as_str());
            let names = names.collect::<BTreeSet<_>>();
            self.drop_copies(|copy| {
                let name = helpers::entry_of(path, &copy.path);
                copy.home == home && name.is_some_and(|n| !names.contains(n))
            });
            self.watch_files(home);
        }
        let data = serde_json::to_vec(outcome).expect("Listings serialize");
        let hash = FileHash::of(&data);
        let (kind, path) = (CopyKind::Folder, path.clone());
        self.keep_copy(home, kind, path, hash, data, now);
    }

    /// Puts the copy that `head` says, of `data`, in the place of any of the
    /// same thing.
    fn put_copy(&mut self, head: CopyHead, data: Vec<u8>) {
        let place = (head.home, head.kind, head.path.clone());
        let last = self.copies.kept.get(&place);
        let id = match last {
            Some(last) => last.id,
            None => CopyId::from_rng(&mut SysRng::new()),
        };
        let same = last.is_some_and(|last| last.head.hash == head.hash);
        let generation =
            last.map_or(0, |copy| copy.generation + u64::from(!same));
        let body = (!same).then_some(data);
        let keep = CopyJob::Keep(vec![(id, head.clone(), body)]);
        self.effects.push(Effect::Copies(keep));
        let differs = false;
        self.copies.kept.insert(
            place,
            Kept {
                id,
                head,
                generation,
                differs,
            },
        );
        self.drop_excess();
    }

    /// Drops each copy that `gone` picks.
    pub fn drop_copies(&mut self, gone: impl Fn(&CopyHead) -> bool) {
        let gone = self
            .copies
            .kept
            .extract_if(.., |_, copy| gone(&copy.head))
            .map(|(_, copy)| copy.id)
            .collect::<Vec<_>>();
        self.remove_copies(gone);
    }

    /// The platform couldn't keep copies `ids`.
    pub fn copies_not_kept(&mut self, ids: &[CopyId]) {
        self.copies.kept.retain(|_, copy| !ids.contains(&copy.id));
        self.remove_copies(ids.to_vec());
    }

    fn drop_excess(&mut self) {
        // Eviction ends the comparison even for a file queued behind
        // another download. Keep its notice in Files.
        let excess = self.copies.take_excess(|head| {
            if let Some(file) = self.files.shown(head.home)
                && !file.refreshing_at(&head.path)
            {
                file.outdate(&head.path, Newer::Changed, head.matched_at);
            }
        });
        self.remove_copies(excess);
    }

    fn remove_copies(&mut self, ids: Vec<CopyId>) {
        if !ids.is_empty() {
            self.effects.push(Effect::Copies(CopyJob::Remove(ids)));
        }
    }

    /// The server said that `home`'s computer was deleted, and with it the
    /// files that this device has copies of, unless they are another's made
    /// since.
    pub fn desktop_deleted(&mut self, home: HomeId, deleted: &DeletedDesktop) {
        let gone = |matched_at| {
            !deleted.replaced || matched_at < deleted.at.saturating_mul(1000)
        };
        self.drop_copies(|copy| copy.home == home && gone(copy.matched_at));
        if let Some(file) = self.files.shown(home) {
            file.outdate_if(gone);
        }
    }

    /// Loads the copy of the `kind` at `path` on `home`, if it is kept, as
    /// its user opened it at `now`: whether it is.
    pub fn load_copy(
        &mut self,
        home: HomeId,
        kind: CopyKind,
        path: String,
        now: u64,
    ) -> bool {
        let Some(copy) = self.copies.kept.get_mut(&(home, kind, path)) else {
            return false;
        };
        copy.head.opened_at = now;
        let head = CopyJob::Keep(vec![(copy.id, copy.head.clone(), None)]);
        let jobs = [head, CopyJob::Load(copy.id, copy.generation)];
        self.effects.extend(jobs.map(Effect::Copies));
        true
    }

    /// The platform gave copy `id`'s `body`, or none if it is missing or
    /// unreadable, which drops the copy. What loads it shows, unless its
    /// home answered first.
    pub fn copy_loaded(
        &mut self,
        id: CopyId,
        generation: u64,
        body: Option<Vec<u8>>,
    ) {
        let copy = self.copies.kept.values().find(|copy| copy.id == id);
        let Some(copy) = copy else { return };
        let head = &copy.head;
        // Replacing the body reuses its id. A delayed load (even a
        // missing body) belongs only to the version it asked for.
        if copy.generation != generation {
            if head.kind == CopyKind::File
                && self
                    .files
                    .shown(head.home)
                    .is_some_and(|file| file.awaits_copy(&head.path))
            {
                self.effects
                    .push(Effect::Copies(CopyJob::Load(id, copy.generation)));
            }
            return;
        }
        let head = head.clone();
        let shown = body.is_some_and(|body| match head.kind {
            CopyKind::File => {
                self.show_file_copy(&head, body);
                true
            }
            CopyKind::Folder => self.show_folder_copy(&head, &body),
        });
        if !shown {
            self.drop_copies(|copy| *copy == head);
            if head.kind == CopyKind::File {
                self.copy_missing(head.home, &head.path);
            }
        }
    }

    // --- While the home is awake --- //

    /// `home`'s status said whether it watches files.
    pub fn watch_status(&mut self, home: HomeId, watches: bool) {
        if !self.is_cloud(&home) {
            return;
        }
        match watches {
            true => {
                self.copies.no_watch.remove(&home);
                self.copies.watches.entry(home).or_default();
                self.refresh_again(home);
            }
            false => {
                self.copies.no_watch.insert(home);
                if self.copies.watches.remove(&home).is_some()
                    && let Some(file) = self.files.shown(home)
                {
                    file.await_watch();
                }
            }
        }
        self.watch_files(home);
    }

    /// Tells `home` which files to watch, if that changed and it wasn't told
    /// within [`WATCH_EVERY`], after which [`Self::watch_again`] does. The
    /// file that shows is then current until the home says otherwise.
    pub fn watch_files(&mut self, home: HomeId) {
        self.tell_watch(home, false);
    }

    /// Tells `home` which files to watch as [`Self::watch_files`] does, but
    /// though it was told lately.
    pub fn watch_files_at_once(&mut self, home: HomeId) {
        self.tell_watch(home, true);
    }

    fn tell_watch(&mut self, home: HomeId, at_once: bool) {
        let files = self.files_to_watch(home);
        let Some(watch) = self.copies.watches.get_mut(&home) else {
            return;
        };
        if watch.told != files && (at_once || !watch.told_lately) {
            watch.told = files;
            let files = watch
                .told
                .iter()
                .map(|file| WatchedFile {
                    path: request_path(&file.path).into_owned(),
                    hash: file.hash,
                })
                .collect();
            let message = ToHome::WatchFiles { files };
            self.effects.push(Effect::Session { home, message });
            if !watch.told_lately {
                watch.told_lately = true;
                self.effects.push(Effect::WatchAgain(home));
            }
        }
        if let Some(file) = self.files.shown(home) {
            file.watched(&watch.told);
        }
    }

    /// [`WATCH_EVERY`] passed since `home` was told which files to watch.
    pub fn watch_again(&mut self, home: HomeId) {
        if let Some(watch) = self.copies.watches.get_mut(&home) {
            watch.told_lately = false;
            self.watch_files(home);
        }
    }

    /// The files for `home` to watch: the one that shows, then those copied,
    /// the last opened first. One being saved is left out, as the home would
    /// report the save.
    fn files_to_watch(&mut self, home: HomeId) -> Vec<WatchedFile> {
        let shown = self.files.shown(home);
        let shown = shown.and_then(|file| file.to_watch());
        let shown = shown.filter(|shown| {
            let path = shown.path.clone();
            !self.copies.has(home, CopyKind::File, path)
        });
        let of_home =
            |copy: &&CopyHead| copy.home == home && copy.kind == CopyKind::File;
        let heads = self.copies.kept.values().map(|copy| &copy.head);
        let mut copied = heads.filter(of_home).collect::<Vec<_>>();
        copied.sort_by_key(|copy| Reverse(copy.opened_at));
        let copied = copied.into_iter().map(|copy| WatchedFile {
            path: copy.path.clone(),
            hash: copy.hash,
        });
        let mut len = 0;
        let fits = |file: &WatchedFile| {
            len += request_path(&file.path).len();
            len <= MAX_WATCHED_LEN
        };
        let files = shown.into_iter().chain(copied);
        let files =
            files.filter(|file| !self.files.is_saving(home, &file.path));
        let files = files.take_while(fits);
        files.take(MAX_WATCHED_FILES).collect()
    }

    /// `home` said at `now` that the file at `path`, which it watches, has
    /// changed as `change` says.
    pub fn file_differs(
        &mut self,
        home: HomeId,
        path: &str,
        change: FileChange,
        now: u64,
    ) {
        if !self.copies.watches.contains_key(&home) {
            return;
        }
        // The home echoes the watch's request spelling.
        let path = path.strip_prefix("./").unwrap_or(path);
        match change {
            FileChange::Changed => (),
            FileChange::Gone => {
                self.drop_copies(|copy| {
                    copy.home == home
                        && copy.kind == CopyKind::File
                        && copy.path == path
                });
                self.cancel_refresh(home, path);
                self.outdate(home, path, Newer::Gone, now);
                return self.watch_files(home);
            }
            FileChange::Unknown => return,
        }
        let place = Copies::file(home, path);
        let page = self.files.shown(home).is_some_and(|f| f.changed(path));
        let Some(copy) = self.copies.kept.get_mut(&place) else {
            if page {
                return self.queue_refresh(home, path);
            }
            return self.outdate(home, path, Newer::Changed, now);
        };
        if !copy.differs {
            copy.differs = true;
            copy.head.matched_at = now;
            let head = CopyJob::Keep(vec![(copy.id, copy.head.clone(), None)]);
            self.effects.push(Effect::Copies(head));
        }
        self.queue_refresh(home, path);
    }

    /// Share one range transfer between a watched copy and an open page.
    pub fn queue_refresh(&mut self, home: HomeId, path: &str) {
        let Some(watch) = self.copies.watches.get_mut(&home) else {
            if let Some(file) = self.files.shown(home) {
                file.await_watch();
            }
            return;
        };
        if !watch.changed.iter().any(|queued| queued == path) {
            watch.changed.push_back(path.to_owned());
        }
        self.read_changed(home);
    }

    /// Discard the request number too, even if this path opens again.
    pub fn cancel_refresh(&mut self, home: HomeId, path: &str) {
        if let Some(watch) = self.copies.watches.get_mut(&home) {
            watch.changed.retain(|queued| queued != path);
            if watch.reading.take_if(|d| d.path() == path).is_some() {
                self.read_changed(home);
            }
        }
    }

    /// The file at `path` on `home` is `newer` than what shows, if it shows.
    fn outdate(&mut self, home: HomeId, path: &str, newer: Newer, now: u64) {
        if let Some(file) = self.files.shown(home) {
            file.outdate(path, newer, now);
        }
    }

    /// Reads the next copied file of `home`'s that changed, unless one is
    /// being read.
    fn read_changed(&mut self, home: HomeId) {
        let Some(watch) = self.copies.watches.get_mut(&home) else {
            return;
        };
        if watch.reading.is_some() {
            return;
        }
        // One read since, as its user opened it, or dropped, needs no read.
        let kept = &self.copies.kept;
        let page = self.files.shown(home);
        let next =
            std::iter::from_fn(|| watch.changed.pop_front()).find(|path| {
                let copy = kept.get(&Copies::file(home, path));
                copy.is_some_and(|copy| copy.differs)
                    || page.as_ref().is_some_and(|f| f.refreshing_at(path))
            });
        let Some(path) = next else {
            return;
        };
        let download = self.download(home, path, true);
        if let Some(watch) = self.copies.watches.get_mut(&home) {
            watch.reading = Some(download);
        }
    }

    /// `home` answered `request`, for the next range of the changed file
    /// being read again, at `now`: with `range`, or failing.
    pub fn changed_file_read(
        &mut self,
        home: HomeId,
        request: u64,
        range: Option<FileRangeView>,
        now: u64,
    ) {
        let Some(watch) = self.copies.watches.get_mut(&home) else {
            return;
        };
        let asked = |reading: &mut Download| reading.is_asked(request);
        let Some(mut reading) = watch.reading.take_if(asked) else {
            return;
        };
        let path = reading.path().to_owned();
        // A watch change after dispatch can invalidate even the first
        // chunk. Discard that answer and start once from offset zero.
        if watch.changed.contains(&path) {
            return self.read_changed(home);
        }
        let copy = self.copies.kept.get(&Copies::file(home, &path));
        let page = self.files.shown(home).filter(|f| f.refreshing_at(&path));
        // A personal read may already have replaced this copy.
        if page.is_none() && copy.is_none_or(|c| !c.differs) {
            if copy.is_none() {
                self.outdate(home, &path, Newer::Changed, now);
            }
            return self.read_changed(home);
        }
        // Only a kept copy warrants reading past the display limit.
        let range = range.filter(|r| copy.is_some() || r.size <= MAX_FILE_LEN);
        let read = range.map_or(Read::Changed, |range| reading.take(range));
        match read {
            Read::More => {
                self.read_on(home, &mut reading, true);
                if let Some(watch) = self.copies.watches.get_mut(&home) {
                    watch.reading = Some(reading);
                }
                return;
            }
            Read::Whole => {
                let data = reading.into_data();
                let hash = FileHash::of(&data);
                if let Some(file) = page {
                    file.replace_page(&data, hash, now);
                } else if let Some(file) = self.files.shown(home) {
                    file.compare(&path, hash, now);
                }
                if let Some(copy) = copy {
                    let head = CopyHead {
                        hash,
                        size: data.len() as u64,
                        matched_at: now,
                        ..copy.head.clone()
                    };
                    self.put_copy(head, data);
                } else {
                    self.keep_copy(home, CopyKind::File, path, hash, data, now);
                }
                self.watch_files(home);
            }
            Read::Changed =>
                if let Some(file) = page {
                    file.refresh_failed(PAGE_FAILED.to_owned());
                } else {
                    self.outdate(home, &path, Newer::Changed, now);
                },
        }
        self.refresh_again(home);
        self.read_changed(home);
    }

    /// Keeps when the copies of each home that watches its files last
    /// matched, which is `now`.
    pub fn copies_matched(&mut self, now: u64) {
        let homes = self.copies.watches.keys().copied().collect::<Vec<_>>();
        for home in homes {
            self.home_matched(home, now);
        }
    }

    /// `home`'s session ended at `now`: what it watched matched until then,
    /// but for what it said changed.
    pub fn watch_ended(&mut self, home: HomeId, now: u64) {
        self.home_matched(home, now);
        self.copies.no_watch.remove(&home);
        let Some(watch) = self.copies.watches.remove(&home) else {
            return;
        };
        let Some(file) = self.files.shown(home) else {
            return;
        };
        file.unwatched(&watch.told, now);
        // One that changed, and wasn't read again in time.
        if let Some(WatchedFile { path, .. }) = file.to_watch() {
            let copy = self.copies.kept.get(&Copies::file(home, &path));
            if copy.is_some_and(|copy| copy.differs) {
                file.outdate(&path, Newer::Changed, now);
            }
        }
    }

    /// Each copy that `home` watches matches at `now`, unless the home said
    /// that it changed.
    fn home_matched(&mut self, home: HomeId, now: u64) {
        let Some(watch) = self.copies.watches.get(&home) else {
            return;
        };
        let mut heads = Vec::new();
        for WatchedFile { path, hash } in &watch.told {
            let copy = self.copies.kept.get_mut(&Copies::file(home, path));
            if let Some(copy) = copy
                && copy.head.hash == *hash
                && !copy.differs
            {
                copy.head.matched_at = now;
                heads.push((copy.id, copy.head.clone(), None));
            }
        }
        if !heads.is_empty() {
            self.effects.push(Effect::Copies(CopyJob::Keep(heads)));
        }
    }
}

mod helpers {
    /// The name of the entry of `folder` that `path` is, or is in, if it is
    /// in `folder`.
    pub(super) fn entry_of<'a>(folder: &str, path: &'a str) -> Option<&'a str> {
        let rest = match folder {
            "" if path.starts_with('/') => return None,
            "" => path,
            folder => path
                .strip_prefix(folder.trim_end_matches('/'))?
                .strip_prefix('/')?,
        };
        let name = rest.split('/').next()?;
        (!matches!(name, "" | "..")).then_some(name)
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;

    use super::{helpers::entry_of, *};

    const MB: u64 = 1_000_000;

    /// The copies of three files, opened in this order, of so many MB.
    fn copies(cache: FileCache, sizes: [u64; 3]) -> (Copies, Vec<CopyId>) {
        let heads = (1..).zip(sizes).map(|(n, size)| {
            let head = CopyHead {
                home: HomeId::from_array([1; 16]),
                kind: CopyKind::File,
                path: format!("{n}.md"),
                hash: FileHash::of(b""),
                size: size * MB,
                matched_at: 0,
                opened_at: n,
            };
            (CopyId::from_array([n as u8; 16]), head)
        });
        Copies::new(cache, heads.collect())
    }

    /// What doesn't fit goes, the copy opened longest ago first, as the
    /// device loads its copies and as the size is lowered.
    #[test]
    fn drops_the_copies_opened_longest_ago() {
        let id = |n| CopyId::from_array([n; 16]);
        let (copies, gone) = self::copies(FileCache::Mb100, [30, 30, 30]);
        assert_eq!((copies.kept.len(), gone), (3, vec![]));
        let (copies, gone) = self::copies(FileCache::Mb100, [30, 50, 40]);
        assert_eq!((copies.kept.len(), gone), (2, vec![id(1)]));
        // The oldest goes though it alone would still fit.
        let (copies, gone) = self::copies(FileCache::Mb100, [5, 70, 40]);
        assert_eq!((copies.kept.len(), gone), (1, vec![id(2), id(1)]));

        let (mut copies, gone) = self::copies(FileCache::Gb1, [30, 50, 40]);
        assert_eq!(gone, vec![]);
        copies.cache = FileCache::Mb100;
        assert_eq!(copies.take_excess(|_| {}), vec![id(1)]);
        copies.cache = FileCache::Off;
        assert_eq!(copies.take_excess(|_| {}).len(), 2);
        assert!(copies.kept.is_empty());
    }

    /// Of two copies of one thing, the one opened last stays.
    #[test]
    fn keeps_one_copy_of_a_thing() {
        let (copies, _) = self::copies(FileCache::Mb100, [1, 1, 1]);
        let heads = copies.kept.into_values().map(|copy| {
            let path = "a.md".to_owned();
            (copy.id, CopyHead { path, ..copy.head })
        });
        let heads = heads.rev().collect();
        let (copies, gone) = Copies::new(FileCache::Mb100, heads);
        assert_eq!((copies.kept.len(), gone.len()), (1, 2));
        assert_eq!(copies.kept.into_values().next().unwrap().head.opened_at, 3);
    }

    /// The entry of a folder that holds a path, if one does.
    #[test]
    fn finds_the_entry_of_a_folder() {
        for (folder, path, entry) in [
            ("", "a.md", Some("a.md")),
            ("", "notes/a.md", Some("notes")),
            ("", "../a.md", None),
            ("", "/etc/hosts", None),
            ("notes", "notes/old/a.md", Some("old")),
            ("notes", "notes", None),
            ("notes", "notes2/a.md", None),
            ("/", "/etc/hosts", Some("etc")),
            ("/etc", "/etc/hosts", Some("hosts")),
        ] {
            assert_eq!(entry_of(folder, path), entry, "{folder:?} {path:?}");
        }
    }
}
