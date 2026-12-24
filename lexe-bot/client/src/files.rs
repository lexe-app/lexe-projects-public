//! The files on the homes' computers, which this device browses: a folder
//! and a file per home, listed and read live through the home's session,
//! and kept in memory.
//!
//! A request goes to a home only while its session is open, so a listing
//! wakes no computer; one asked of a home out of reach goes once its session
//! opens. Each that is sent gets a new number, and an answer counts only if
//! it is to the latest sent for its folder or file. One unanswered for
//! [`ANSWER_WAIT`], as from a home too old to know the request, fails.
//!
//! A folder lists a part at a time, each request after the first naming the
//! last entry it got, and shows once it is whole, up to ten parts. The home
//! keeps nothing between the parts, so whatever starts the listing over
//! drops those gathered.
//!
//! What shows of a cloud home stays as its session ends, and what is opened
//! while it is out of reach shows this device's copy ([`copies`]), until the
//! home answers. Each says so in its view, as `copy`.
//!
//! [`copies`]: crate::copies
//!
//! A cloud home's Trash lists as a folder does. The calls that read a file
//! by ranges, upload one in pieces, make, rename and remove files, and move
//! them to the Trash and back, answer their caller rather than a view, as a
//! file's bytes can't ride a view. Each is sent at once, to a home whose
//! session is open and whose status says it takes them, and fails
//! otherwise; it fails too if the session ends before its answer, or none
//! comes in [`CALL_WAIT`]. The UI drives a transfer, a call at a time: the
//! client keeps nothing of it but the call in flight. Only the file that
//! shows, if this device copies it, is read whole by the client itself, once,
//! and the UI's reads of it are answered from that.
//!
//! What the user edits of the file that shows is saved by an intent, as it
//! wakes the home, and the file's view says how it goes.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    mem,
    time::Duration,
};

use lexe_bot_core::{
    ids::{ChatId, FileHash, HomeId, UploadId},
    log::HomeKind,
    session::{
        FileAfter, FileChangedOutcome, FileEntry, FileKind as WireKind,
        FileOutcome, FileRangeOutcome, FileTrashedOutcome, FileWrittenOutcome,
        FilesOutcome, MAX_COPY_LEN, MAX_FILE_CHUNK_LEN, MAX_FILE_ENTRIES,
        MAX_FILE_LEN, TRASH_DAYS, ToHome, TrashEntry, TrashListedOutcome,
        TrashRestoredOutcome, WatchedFile,
    },
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use self::saves::{Save, UNSURE, Unsaved};
use crate::{
    account::AccountState,
    client::{Answer, Effect},
    copies::{CopyHead, CopyKind},
    credit::helpers::grouped,
    markdown::{self, Align, Inline, MAX_TABLE_CELLS, MdBlock},
    view::{ErrorKind, ErrorView, HomeState},
};

mod saves;

/// How long a home has to answer: more than the 30 s it may wait for its
/// computer.
pub const ANSWER_WAIT: Duration = match cfg!(test) {
    true => Duration::from_millis(500),
    false => Duration::from_secs(45),
};
/// How long a home has to answer a call: more than the 30 s it may wait for
/// its computer and a piece's minute on a slow link, about 200 kbit/s.
pub const CALL_WAIT: Duration = match cfg!(test) {
    true => Duration::from_millis(500),
    false => Duration::from_secs(2 * 60),
};
/// The most entries of a folder that a client gathers and shows, in ten
/// `files` messages. Its views carry a folder's listing whole, so one
/// without end would stall the UI. Of a folder that holds more, the
/// listing says so.
const MAX_FOLDER_ENTRIES: usize = 10 * MAX_FILE_ENTRIES;

/// What a UI says of how long a home's Trash keeps what is in it.
pub fn trash_note() -> String {
    format!(
        "Files and folders in the Trash are deleted for good after \
         {TRASH_DAYS} days."
    )
}

// --- Views --- //

/// What this device browses on a home's computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct HomeFilesView {
    /// The folder `list_files` asked for last.
    pub folder: Option<FolderView>,
    /// The file `read_file` asked for last, until `close_file`.
    pub file: Option<FileView>,
    /// The home takes the calls that read a file by ranges and change
    /// files, as its status said while its session is open; false from a
    /// home too old to know them.
    pub changes_files: bool,
    /// The home has a Trash, as its last status said: a cloud home whose
    /// `lexebot` knows it.
    pub has_trash: bool,
    /// The Trash that `list_trash` asked for last.
    pub trash: Option<TrashState>,
}

/// A folder on a home's computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct FolderView {
    /// As asked until the home answers, then as it resolved: relative to
    /// the agent's working directory, empty for that directory, or
    /// absolute. On a computer, empty for the list of the folders it
    /// shares, else from `~` or absolute.
    pub path: String,
    /// On a computer, the shared folder that holds `path`, which a trail
    /// shows whole: as the home's listing said, or until it lists, as the
    /// folder it replaced implies.
    pub share: Option<String>,
    pub state: FolderState,
    /// What shows isn't known to be current.
    pub copy: Option<CopyView>,
    /// What is removed from it goes to the home's Trash, from which the
    /// user can put it back: it is in the home folder of a home that has
    /// one. Elsewhere, a removal is for good.
    pub trashes: bool,
}

/// A folder or a file that shows as this device has it, while what its home
/// has isn't known: a copy, or what showed as the home went out of reach.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct CopyView {
    /// When the home last had it as it shows, as far as this device knows,
    /// in unix milliseconds.
    pub matched_at: u64,
}

/// Where a folder's listing is, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FolderState {
    /// Asked of the home, or to be once its session opens.
    Loading,
    /// Folders first, then by name. `more` says the folder holds others
    /// besides, which aren't shown. `read_only` says nothing in it may be
    /// changed: the list of a computer's shared folders, or one it shares
    /// to read only.
    Listed {
        entries: Vec<FileEntryView>,
        more: bool,
        read_only: bool,
    },
    /// As `why` says, for the user.
    Failed { why: String },
}

/// An entry of a folder.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct FileEntryView {
    pub name: String,
    pub kind: FileKind,
    /// In bytes, for a file alone.
    pub size: Option<u64>,
    /// Not put there by a person: a name that begins with `.`, or
    /// `lost+found` at the home's root. A UI leaves it out until asked.
    pub hidden: bool,
    /// This device has a copy of it, which opens while its home is out of
    /// reach: never so on a machine home.
    pub kept: bool,
}

impl FileEntryView {
    /// Whether an entry named `name`, in the home's root if `root`, is
    /// hidden.
    fn is_hidden(name: &str, root: bool) -> bool {
        name.starts_with('.') || (root && name == "lost+found")
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    File,
    Dir,
    /// A link, a socket, a device, or a kind this version doesn't know,
    /// which a UI doesn't open.
    Other,
}

/// A file on a home's computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct FileView {
    /// As asked until the home reads it, then as it resolved.
    pub path: String,
    /// As `read_file` was given it. A home may spell the path it answers
    /// another way, so the UI that asked finds the file by this one.
    pub asked_path: String,
    /// The path's last part, under which it downloads.
    pub name: String,
    pub state: FileState,
    /// What shows isn't known to be current. One too large to show from here
    /// is then read by `read_file_range`, though its home is out of reach.
    pub copy: Option<CopyView>,
    /// What its home has in its place, if it said so since: `read_file`
    /// shows it.
    pub newer: Option<Newer>,
    /// The chat that opened this page. Absent for a read from Files,
    /// even if the path is the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub page_chat: Option<String>,
    /// Why the last update failed. The last readable text stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub refresh_error: Option<String>,
    /// What tells the file as it shows from any other version of it, where
    /// it shows as text: opaque, and the `base` that `save_file` takes. An
    /// editor keeps the one it began from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub version: Option<String>,
    /// The file may be edited and saved: it shows as text, its home takes
    /// saves, as its last status said, its folder isn't shared to read only,
    /// and it is at most 1 MiB, the most that a save takes. On a computer,
    /// false until a folder of the shared folder that holds it has listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub editable: bool,
    /// How the last `save_file` of it goes; none before one, once it is
    /// saved, and once the file is read again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "uniffi", uniffi(default))]
    pub save: Option<FileSaveState>,
}

/// How the save of a file goes until it lands, tagged by its `kind`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileSaveState {
    /// Going to the home, or waiting for its answer; `waking` while it waits
    /// for a cloud home to wake.
    Saving { waking: bool },
    /// Not saved: the file isn't the save's `base`, as it holds something
    /// else or is gone. `read_file` shows what the home has.
    Changed,
    /// Not saved, or not known to be, as `why` says, for the user. If it was
    /// saved after all, a `save_file` from the same `base` still lands.
    Failed { why: String },
}

/// What a home has in the place of a file that shows.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum Newer {
    /// Another version.
    Changed,
    /// Nothing, or no longer a file.
    Gone,
}

/// Where a file is, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileState {
    /// Asked of the home, or to be once its session opens.
    Loading,
    /// UTF-8 `text`, which downloads as it is, with its `markdown` for a
    /// name ending in `.md` or `.markdown`, parsed as a reply's is. For
    /// `.csv`, it is a table of the file's rows, and a note of those left
    /// out, if any, or `None` for a file with no row or too many columns.
    Text {
        /// In bytes.
        size: u64,
        text: String,
        markdown: Option<Vec<MdBlock>>,
    },
    /// Not UTF-8: downloadable, not shown.
    Binary {
        size: u64,
        /// The bytes, to download: base64 in JSON.
        #[serde(with = "lexe_serde::base64_or_bytes")]
        #[cfg_attr(feature = "ts", ts(type = "string"))]
        data: Vec<u8>,
    },
    /// Too large to send: `size` bytes, over the `limit`.
    TooLarge { size: u64, limit: u64 },
    /// As `why` says, for the user.
    Failed { why: String },
}

/// Where the Trash's listing is, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TrashState {
    /// Asked of the home, or to be once its session opens.
    Loading,
    /// Newest first. The home deletes each for good once it has been there
    /// [`TRASH_DAYS`].
    Listed { entries: Vec<TrashEntryView> },
    /// As `why` says, for the user.
    Failed { why: String },
}

/// A file or folder in the Trash.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct TrashEntryView {
    /// Its id in the Trash, which `restore_trash` and `delete_trash` take.
    pub id: String,
    /// Its own name, which it had where it was.
    pub name: String,
    /// The folder it was in, as `list_files` takes it.
    pub from: String,
    /// When it was moved to the Trash, in unix milliseconds.
    pub deleted_at: u64,
    pub folder: bool,
}

/// A range of a file, as `read_file_range` reads it.
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct FileRangeView {
    /// Where `data` starts in the file.
    pub offset: u64,
    /// The file's whole size as it is now, which a transfer checks stays
    /// the same.
    pub size: u64,
    /// Shorter than asked only at the file's end. On the web, a
    /// `Uint8Array`.
    #[cfg_attr(feature = "ts", ts(type = "Uint8Array<ArrayBuffer>"))]
    pub data: Vec<u8>,
}

/// How far an upload is, as `write_file` answers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct FileWrittenView {
    /// The upload's id, which its next pieces and `cancel_upload` give.
    pub upload: String,
    /// The bytes the home holds of it, which the next piece starts at.
    pub taken: u64,
}

// --- State --- //

/// What this device browses on each home.
#[derive(Default)]
pub(crate) struct Files {
    homes: BTreeMap<HomeId, HomeFiles>,
    /// The number of the last request sent, a call's or not.
    requests: u64,
    /// The calls sent, by request, until answered.
    calls: BTreeMap<u64, (HomeId, Call)>,
    /// The homes that take calls, as their status says.
    takes_calls: BTreeSet<HomeId>,
    /// The homes that have a Trash, as their last status said.
    trashes: BTreeSet<HomeId>,
    /// The homes that check a save's base, as their last status said, kept
    /// while their session is closed: a save then wakes them.
    checks_writes: BTreeSet<HomeId>,
    /// The cloud homes whose session is open and that run without their
    /// computer, so without files, as their last status said.
    no_computer: BTreeSet<HomeId>,
}

/// A call of this device's, and where its answer goes.
pub(crate) enum Call {
    Range(Answer<FileRangeView>),
    Write {
        upload: UploadId,
        answer: Answer<FileWrittenView>,
    },
    /// A folder made, a rename or a removal, or a deletion from the Trash.
    Change(Answer<()>),
    /// A move to the Trash, answered with its entry there.
    Trash(Answer<TrashEntryView>),
    /// An entry of the Trash put back, answered with where it went.
    Restore(Answer<String>),
    /// The next range of a [`Download`]: that of the copied file that a home
    /// said changed, if `refresh`, or else that of the file that shows.
    Download {
        refresh: bool,
    },
    /// The piece of the save of the file at this path, as the home resolves
    /// it.
    Save(String),
    /// The read that tells whether the save at this path landed.
    SaveCheck(String),
}

#[derive(Default)]
struct HomeFiles {
    folder: Option<Asked<FolderState>>,
    /// The parts of `folder`'s listing gathered so far, while the request
    /// for the next is out, with that request.
    parts: Option<(u64, Parts)>,
    /// On a computer, the shared folder that holds `folder`.
    share: Option<String>,
    /// On a computer, whether each shared folder is to read only, as the
    /// last listing in it said.
    read_only: BTreeMap<String, bool>,
    file: Option<ShownFile>,
    /// The saves under way, by path as the home resolves it.
    saves: BTreeMap<String, Save>,
    /// The Trash, and where the home is with its listing.
    trash: Option<(TrashState, Ask)>,
}

/// A folder or a file asked for.
struct Asked<S> {
    path: String,
    state: S,
    ask: Ask,
    /// When the home last had it as it shows, in unix milliseconds.
    matched_at: u64,
    /// What shows isn't known to be current: a copy, or what showed as the
    /// home's session ended.
    stale: bool,
}

/// A folder's listing, gathered a part at a time: the first part, with the
/// entries of each part since.
struct Parts {
    path: String,
    share: Option<String>,
    read_only: bool,
    entries: Vec<FileEntry>,
}

/// What a part of a folder's listing makes of it.
enum Gathered {
    /// The next part is to be asked for.
    More(Parts),
    /// The listing is over, as this says.
    Whole(FilesOutcome),
}

/// Where a home is with what was asked of it.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Ask {
    /// To be sent once the home's session is open.
    Waiting,
    /// The request sent last, if its session is still open.
    Sent(u64),
    /// A watch reported a change after Files asked. The answer can
    /// still show, but cannot replace the newer copy.
    Changed(u64),
    /// Answered, or left unanswered too long.
    Over,
}

/// The file that `read_file` asked for last.
pub(crate) struct ShownFile {
    /// Its `path` becomes the path as the home answered.
    asked: Asked<FileState>,
    /// The path as `read_file` was given it.
    asked_path: String,
    /// Only Cloud resolves input paths relative to its working directory.
    cloud: bool,
    /// The SHA-256 of what shows, once it is read whole.
    hash: Option<FileHash>,
    /// What the home has in its place since.
    newer: Option<Newer>,
    /// Only an explicit `open_page` follows changes.
    page: Option<Page>,
    /// The bytes of one too large for a view, where this device reads it
    /// whole, for its copy: the UI's reads of it are answered from them.
    download: Option<Download>,
    /// Those that wait for more of them.
    reads: Vec<RangeRead>,
    /// Why its last save didn't land, if it didn't.
    unsaved: Option<Unsaved>,
    /// What its saves that got no answer may have left in the file since it
    /// was read, for a save to take for its user's own text.
    maybe_saved: Vec<FileHash>,
}

#[derive(Default)]
struct Page {
    chat: Option<ChatId>,
    /// At least one turn ended in the stretch of log being applied.
    ended: bool,
    error: Option<String>,
    refresh: Refresh,
}

/// A turn ending during the opening read or a previous turn's read needs
/// one more read. A watch in progress can serve that turn too.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Refresh {
    #[default]
    Idle,
    /// Waiting for the opening read, machine session or Cloud watch.
    Due,
    Watch,
    Turn,
    /// Another turn ended while the previous check was in flight.
    Again,
}

/// A read of a range that waits for a [`Download`].
struct RangeRead {
    offset: u64,
    len: u64,
    answer: Answer<FileRangeView>,
}

/// The bytes of a file that this device reads whole, a range at a time, or
/// loads from its copy.
pub(crate) struct Download {
    /// As the home resolves it.
    path: String,
    /// The request for the next range, while one is under way.
    request: Option<u64>,
    /// The file's, once known.
    size: Option<u64>,
    /// As far as read.
    data: Vec<u8>,
}

/// What a range made of its [`Download`].
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Read {
    /// More is to be read.
    More,
    Whole,
    /// The file changed as it was read, or is too large to copy.
    Changed,
}

impl AccountState {
    // --- Calls --- //

    /// Sends `home`, named as its view names it, the call that `message`
    /// makes of a new request number, whose answer goes to `call`; or
    /// fails it at once, unless the home's session is open and the home
    /// takes calls.
    pub fn call_files(
        &mut self,
        home: &str,
        message: impl FnOnce(u64) -> ToHome,
        call: Call,
    ) {
        let reads = matches!(call, Call::Range(_));
        match self.callable_home(home, reads) {
            Ok(home) => _ = self.send_call(home, message, call),
            Err(error) => call.fail(error),
        }
    }

    /// Sends `home` the call to its Trash that `message` makes, as
    /// [`Self::call_files`] does, or fails it at once if the home has no
    /// Trash.
    pub fn call_trash(
        &mut self,
        home: &str,
        message: impl FnOnce(u64) -> ToHome,
        call: Call,
    ) {
        let home = self.callable_home(home, false).and_then(|home| match self
            .files
            .trashes
            .contains(&home)
        {
            true => Ok(home),
            false => Err(ErrorView::new(ErrorKind::Other, helpers::NO_TRASH)),
        });
        match home {
            Ok(home) => _ = self.send_call(home, message, call),
            Err(error) => call.fail(error),
        }
    }

    /// Sends `home` the call that `message` makes of its request number,
    /// which this gives.
    fn send_call(
        &mut self,
        home: HomeId,
        message: impl FnOnce(u64) -> ToHome,
        call: Call,
    ) -> u64 {
        self.files.requests += 1;
        let request = self.files.requests;
        self.files.calls.insert(request, (home, call));
        self.send_request(home, request, message(request), CALL_WAIT);
        request
    }

    /// Sends `home` `message`, which has `wait` to be answered.
    fn send_request(
        &mut self,
        home: HomeId,
        request: u64,
        message: ToHome,
        wait: Duration,
    ) {
        self.effects.push(Effect::Session { home, message });
        self.effects.push(Effect::FilesDeadline {
            home,
            request,
            wait,
        });
    }

    /// Cancels upload `upload` to `home`, if the home can be told.
    pub fn cancel_upload(&mut self, home: &str, upload: &str) {
        if let Ok(upload) = upload.parse::<UploadId>()
            && let Ok(home) = self.callable_home(home, false)
        {
            let message = ToHome::WriteCancel { upload };
            self.effects.push(Effect::Session { home, message });
        }
    }

    /// `home`, if a call can go to it now: one that only `reads`, or one
    /// that changes its files.
    fn callable_home(
        &self,
        home: &str,
        reads: bool,
    ) -> Result<HomeId, ErrorView> {
        let home = self.known_home(home)?;
        if !self.is_online(home) {
            return Err(ErrorView::new(ErrorKind::Other, helpers::OFFLINE));
        }
        if !self.files.takes_calls.contains(&home) {
            let why = match reads {
                true =>
                    "This computer needs an update before large files \
                         can be opened or downloaded there.",
                false =>
                    "This computer needs an update before files can be \
                          changed there.",
            };
            return Err(ErrorView::new(ErrorKind::Other, why));
        }
        Ok(home)
    }

    pub fn is_machine(&self, home: HomeId) -> bool {
        self.home(&home)
            .is_some_and(|h| *h.home_kind == HomeKind::Machine)
    }

    fn is_online(&self, home: HomeId) -> bool {
        let state = self.home_states.get(&home);
        matches!(state, Some(HomeState::Online { .. }))
    }

    /// `home` answered `read_file_range` `request` with `outcome`, at `now`.
    pub fn file_range_read(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: FileRangeOutcome,
        now: u64,
    ) {
        let answer = match outcome {
            FileRangeOutcome::Read { offset, size, data } =>
                Ok(FileRangeView { offset, size, data }),
            FileRangeOutcome::Failed { why } => Err(helpers::failed(why)),
            FileRangeOutcome::Unknown => Err(helpers::unknown()),
        };
        match self.take_call(home, request) {
            Some(Call::Range(call)) => {
                let _ = call.send(answer);
            }
            Some(Call::Download { refresh }) =>
                self.downloaded(home, request, refresh, answer, now),
            Some(call) => call.fail(helpers::unknown()),
            None => (),
        }
    }

    /// `home` answered `write_file` `request` with `outcome`, at `now`.
    pub fn file_written(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: FileWrittenOutcome,
        now: u64,
    ) {
        match (self.take_call(home, request), outcome) {
            (Some(Call::Save(at)), outcome) =>
                self.save_answered(home, &at, outcome, now),
            (
                Some(Call::Write { upload, answer }),
                FileWrittenOutcome::Written { taken },
            ) => {
                let upload = upload.to_string();
                let _ = answer.send(Ok(FileWrittenView { upload, taken }));
            }
            (Some(call), FileWrittenOutcome::Failed { why }) =>
                call.fail(helpers::failed(why)),
            (Some(call), _) => call.fail(helpers::unknown()),
            (None, _) => (),
        }
    }

    /// `home` answered `make_folder`, `rename_file` or `remove_file`
    /// `request` with `outcome`.
    pub fn file_changed(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: FileChangedOutcome,
    ) {
        match (self.take_call(home, request), outcome) {
            (Some(Call::Change(answer)), FileChangedOutcome::Done) => {
                let _ = answer.send(Ok(()));
            }
            (Some(call), FileChangedOutcome::Failed { why }) =>
                call.fail(helpers::failed(why)),
            (Some(call), _) => call.fail(helpers::unknown()),
            (None, _) => (),
        }
    }

    /// `home` answered `trash_file` `request` with `outcome`.
    pub fn file_trashed(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: FileTrashedOutcome,
    ) {
        match (self.take_call(home, request), outcome) {
            (Some(Call::Trash(answer)), FileTrashedOutcome::Done { entry }) => {
                let _ = answer.send(Ok(helpers::trash_entry(entry)));
            }
            (Some(call), FileTrashedOutcome::Failed { why }) =>
                call.fail(helpers::failed(why)),
            (Some(call), _) => call.fail(helpers::unknown()),
            (None, _) => (),
        }
    }

    /// `home` answered `restore_trash` `request` with `outcome`.
    pub fn trash_restored(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: TrashRestoredOutcome,
    ) {
        match (self.take_call(home, request), outcome) {
            (
                Some(Call::Restore(answer)),
                TrashRestoredOutcome::Done { path },
            ) => {
                let _ = answer.send(Ok(path));
            }
            (Some(call), TrashRestoredOutcome::Failed { why }) =>
                call.fail(helpers::failed(why)),
            (Some(call), _) => call.fail(helpers::unknown()),
            (None, _) => (),
        }
    }

    /// `home`'s status said whether it `takes_calls` and `has_trash`.
    pub fn files_status(
        &mut self,
        home: HomeId,
        takes_calls: bool,
        has_trash: bool,
    ) {
        for (set, holds) in [
            (&mut self.files.takes_calls, takes_calls),
            (&mut self.files.trashes, has_trash),
        ] {
            match holds {
                true => set.insert(home),
                false => set.remove(&home),
            };
        }
    }

    /// Fails each call of `home`'s still in flight, as `why` says: its
    /// session ended, so no answer will come.
    pub fn fail_calls(&mut self, home: HomeId, why: ErrorView) {
        let ended = self
            .files
            .calls
            .extract_if(.., |_, (on, _)| *on == home)
            .map(|(_, (_, call))| call);
        for call in ended {
            call.fail(why.clone());
        }
        if let Some(file) = self.files.shown(home)
            && file.download.as_ref().is_some_and(|d| d.request.is_some())
        {
            file.fail_download(why);
        }
        self.saves_unanswered(home);
    }

    /// `home`'s session ended, at `now`: its calls in flight fail, and
    /// whether it takes calls and has a Trash waits for its next status.
    /// What shows of a cloud home stays, as a copy does, and what still
    /// loads of one shows its copy.
    pub fn files_session_ended(&mut self, home: HomeId, now: u64) {
        let why = "The connection to this computer broke. Try again.";
        self.fail_calls(home, ErrorView::new(ErrorKind::Network, why));
        self.files_status(home, false, false);
        self.files.no_computer.remove(&home);
        self.watch_ended(home, now);
        let machine = self.is_machine(home);
        if let Some(file) = self.files.shown(home) {
            if file.refreshing() {
                // Only a later turn still needs its first read.
                file.asked.ask = Ask::Over;
                if machine {
                    file.refresh_failed(why.to_owned());
                } else {
                    file.stop_refresh(why);
                }
            } else if file.asked.ask != Ask::Over {
                file.asked.ask = Ask::Waiting;
                // The resend starts after any turn the first read missed.
                if let Some(page) = &mut file.page {
                    page.refresh = Refresh::Idle;
                }
            }
        }
        // A listing under way starts over in the next session.
        if let Some(files) = self.files.homes.get_mut(&home) {
            files.parts = None;
        }
        if !self.is_cloud(&home) {
            return;
        }
        if let Some(files) = self.files.homes.get_mut(&home) {
            if let Some(folder) = &mut files.folder {
                folder.stale = true;
            }
            if let Some(file) = &mut files.file {
                file.asked.stale = true;
            }
        }
        self.load_shown(home, now);
    }

    /// The call of `home`'s that `request` names, which its answer ends.
    fn take_call(&mut self, home: HomeId, request: u64) -> Option<Call> {
        let calls = &mut self.files.calls;
        let (on, _) = calls.get(&request)?;
        (*on == home).then(|| calls.remove(&request).expect("Just got").1)
    }

    // --- Files read whole --- //

    /// Starts to read the file at `path` on `home` whole, as [`Call`]'s
    /// `refresh` says why.
    pub fn download(
        &mut self,
        home: HomeId,
        path: String,
        refresh: bool,
    ) -> Download {
        let mut download = Download::new(path);
        self.read_on(home, &mut download, refresh);
        download
    }

    /// Asks `home` for the next range of `download`.
    pub fn read_on(
        &mut self,
        home: HomeId,
        download: &mut Download,
        refresh: bool,
    ) {
        let (path, offset) =
            (request_path(&download.path).into_owned(), download.read());
        let message = |request| ToHome::ReadFileRange {
            request,
            path,
            offset,
            len: MAX_FILE_CHUNK_LEN,
            refresh,
        };
        let call = Call::Download { refresh };
        download.request = Some(self.send_call(home, message, call));
    }

    /// `home` answered `request`, for the next range of a [`Download`], at
    /// `now`.
    fn downloaded(
        &mut self,
        home: HomeId,
        request: u64,
        refresh: bool,
        answer: Result<FileRangeView, ErrorView>,
        now: u64,
    ) {
        if refresh {
            return self.changed_file_read(home, request, answer.ok(), now);
        }
        let Some(file) = self.files.shown(home) else {
            return;
        };
        // One given up since is another file's, or an earlier read's.
        let asked = |download: &mut Download| download.is_asked(request);
        let Some(mut download) = file.download.take_if(asked) else {
            return;
        };
        let range = match answer {
            Ok(range) => range,
            Err(error) => return file.fail_download(error),
        };
        match download.take(range) {
            Read::More => {
                self.read_on(home, &mut download, false);
                if let Some(file) = self.files.shown(home) {
                    file.download = Some(download);
                    file.answer_reads();
                }
            }
            Read::Whole => {
                let (path, data) = (download.path.clone(), &download.data);
                let (hash, data) = (FileHash::of(data), data.clone());
                file.hash = Some(hash);
                file.asked.matched_at = now;
                file.download = Some(download);
                file.answer_reads();
                self.keep_copy(home, CopyKind::File, path, hash, data, now);
                self.watch_files(home);
            }
            // The page finds that it changed, as it reads on by itself.
            Read::Changed => {
                let reads = std::mem::take(&mut file.reads);
                self.pass_reads(home, download.path, reads);
            }
        }
    }

    /// Reads up to `len` bytes from `offset` of the file at `path` on
    /// `home`, for `answer`: from what this device reads or has read whole
    /// of the file that shows, if it is that one, or else from the home.
    pub fn read_file_range(
        &mut self,
        home: &str,
        path: String,
        offset: u64,
        len: u64,
        answer: Answer<FileRangeView>,
    ) {
        let read = RangeRead {
            offset,
            len,
            answer,
        };
        if let Ok(home) = self.known_home(home)
            && let Some(file) = self.files.shown(home)
            && file.download.is_some()
            && file.resolved() == helpers::resolve(&path)
        {
            file.reads.push(read);
            return file.answer_reads();
        }
        self.pass_read(home, path, read);
    }

    /// Passes `reads` of the file at `path`, whose [`Download`] ended, on to
    /// `home`.
    fn pass_reads(
        &mut self,
        home: HomeId,
        path: String,
        reads: Vec<RangeRead>,
    ) {
        for read in reads {
            self.pass_read(
                &home.to_string(),
                request_path(&path).into_owned(),
                read,
            );
        }
    }

    fn pass_read(&mut self, home: &str, path: String, read: RangeRead) {
        let RangeRead {
            offset,
            len,
            answer,
        } = read;
        let message = |request| ToHome::ReadFileRange {
            request,
            path,
            offset,
            len,
            refresh: false,
        };
        self.call_files(home, message, Call::Range(answer));
    }

    // --- Intents --- //

    /// Lists the folder at `path` on `home`, in the place of the one shown.
    pub fn list_files(&mut self, home: HomeId, path: String, now: u64) {
        let files = self.files.homes.entry(home).or_default();
        files.share = files.share_of(&path);
        files.folder = Some(Asked::new(path, FolderState::Loading));
        files.parts = None;
        self.ask_files(home, now);
    }

    /// Reads the file at `path` on `home`, in the place of the one shown.
    pub fn read_file(&mut self, home: HomeId, path: String, now: u64) {
        self.close_file(home);
        let cloud = self.is_cloud(&home);
        let files = self.files.homes.entry(home).or_default();
        files.file = Some(ShownFile::new(path, cloud));
        self.ask_files(home, now);
    }

    /// Opens a page that follows its home until closed or replaced.
    pub fn open_page(&mut self, home: HomeId, path: String, now: u64) {
        let html = path.rsplit_once('.').is_some_and(|(_, ext)| {
            ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm")
        });
        let chat = self.open;
        if !html || chat.is_some_and(|id| self.chat_home(&id) != Some(home)) {
            return;
        }
        // A personal retry is still the same opening. Keep its text and
        // watch hash, including while the request waits for a session.
        if let Some(file) = self.files.shown(home)
            && file.asked_path == path
            && file.shows_page()
            && let Some(page) = &mut file.page
            && page.chat == chat
        {
            if matches!(page.refresh, Refresh::Idle | Refresh::Due)
                && file.asked.ask == Ask::Over
            {
                page.refresh = Refresh::Idle;
                page.error = None;
                file.newer = None;
                file.asked.ask = Ask::Waiting;
                self.ask_files(home, now);
            }
            return;
        }
        self.read_file(home, path, now);
        if let Some(file) = self.files.shown(home) {
            file.page = Some(Page {
                chat,
                ..Page::default()
            });
        }
    }

    /// The home acks each request that joined the turn. Any remaining
    /// request with a user node joined it too. A queued send has none.
    pub fn page_turn_ended(&mut self, home: HomeId, chat: ChatId) {
        if self.open == Some(chat)
            && let Some(file) = self.files.shown(home)
            && let Some(page) = &mut file.page
            && page.chat == Some(chat)
            && !self.model.open_turn(&chat).any(|p| p.user_node.is_some())
        {
            page.ended = true;
        }
    }

    /// One check at the end of a live batch or the whole catch-up.
    pub fn refresh_after_sync(&mut self) {
        if let Some(chat) = self.open
            && let Some(home) = self.model.chat(&chat).map(|c| c.home)
            && let Some(file) = self.files.shown(home)
            && let Some(page) = &mut file.page
            && page.chat == Some(chat)
            && mem::take(&mut page.ended)
        {
            let path = file.asked_path.clone();
            self.refresh_page(home, &path);
        }
    }

    /// Leave the page with its chat, even before the UI sees the switch.
    /// A deleted chat may no longer have a home in the model.
    pub fn close_chat_page(&mut self, chat: ChatId) {
        let home = self.files.homes.iter().find_map(|(home, files)| {
            let page = files.file.as_ref()?.page.as_ref()?;
            (page.chat == Some(chat)).then_some(*home)
        });
        if let Some(home) = home {
            self.close_file(home);
        }
    }

    /// Checks the open page at turn end. Never send a personal read to
    /// Cloud, even to a home too old to watch files.
    pub fn refresh_page(&mut self, home: HomeId, path: &str) {
        let online = self.is_online(home);
        let machine = self.is_machine(home);
        let files = self.files.homes.get_mut(&home);
        let Some(file) = files
            .and_then(|f| f.file.as_mut())
            .filter(|f| f.asked_path == path)
        else {
            return;
        };
        let Some(page) = &mut file.page else { return };
        if page.chat != self.open {
            return;
        }
        if !online {
            // The account log can catch up before the machine reconnects.
            // Its next read covers every turn and any retry in the gap.
            if machine
                && file.asked.ask == Ask::Over
                && matches!(file.asked.state, FileState::Text { .. })
            {
                page.refresh = Refresh::Due;
            }
            return;
        }
        if page.refresh != Refresh::Idle {
            page.refresh = match page.refresh {
                Refresh::Watch => Refresh::Turn,
                Refresh::Turn => Refresh::Again,
                pending => pending,
            };
            return;
        }
        if file.asked.ask != Ask::Over {
            page.refresh = Refresh::Due;
            return;
        }
        if !matches!(file.asked.state, FileState::Text { .. }) {
            return;
        }
        page.refresh = Refresh::Turn;
        if machine {
            self.files.requests += 1;
            let request = self.files.requests;
            let path = path.to_owned();
            file.asked.ask = Ask::Sent(request);
            let message = ToHome::ReadFile { request, path };
            self.send_request(home, request, message, ANSWER_WAIT);
        } else {
            let path = file.resolved();
            self.queue_refresh(home, &path);
        }
    }

    /// A read or the first status may have held up a turn's check.
    pub fn refresh_again(&mut self, home: HomeId) {
        if let Some(file) = self.files.shown(home)
            && file.asked.ask == Ask::Over
            && let Some(page) = &mut file.page
            && page.refresh == Refresh::Due
        {
            page.refresh = Refresh::Idle;
            let path = file.asked_path.clone();
            self.refresh_page(home, &path);
        }
    }

    /// Closes the file shown on `home`.
    pub fn close_file(&mut self, home: HomeId) {
        let files = self.files.homes.get_mut(&home);
        let Some(file) = files.and_then(|files| files.file.take()) else {
            return;
        };
        let path = file.resolved();
        // A changed copy still needs its bytes after the page closes.
        if file.refreshing() && !self.copies.needs_refresh(home, &path) {
            self.cancel_refresh(home, &path);
        }
        // A download to save goes on without the page.
        self.pass_reads(home, path, file.reads);
        self.watch_files(home);
    }

    /// Lists `home`'s Trash, in the place of the listing shown.
    pub fn list_trash(&mut self, home: HomeId) {
        let files = self.files.homes.entry(home).or_default();
        files.trash = Some((TrashState::Loading, Ask::Waiting));
        if self.is_online(home) {
            self.send_files(home);
        }
    }

    /// The user wakes `home`, so a copy of a folder that shows is to be
    /// listed again. A file is watched instead, so that its text doesn't
    /// move.
    pub fn list_on_wake(&mut self, home: HomeId) {
        let Some(files) = self.files.homes.get_mut(&home) else {
            return;
        };
        if let Some(folder) = &mut files.folder
            && folder.stale
        {
            folder.ask = Ask::Waiting;
            files.parts = None;
        }
    }

    /// Asks `home` for what loads, or while its session isn't open, loads
    /// its copies.
    fn ask_files(&mut self, home: HomeId, now: u64) {
        match self.is_online(home) {
            true => self.send_files(home),
            false => self.load_shown(home, now),
        }
    }

    /// Loads the copies, if this device has them, of what still loads on
    /// `home`.
    fn load_shown(&mut self, home: HomeId, now: u64) {
        let Some(files) = self.files.homes.get(&home) else {
            return;
        };
        let folder = files
            .folder
            .as_ref()
            .filter(|folder| matches!(folder.state, FolderState::Loading))
            .map(|folder| (CopyKind::Folder, helpers::resolve(&folder.path)));
        let file = files
            .file
            .as_ref()
            .filter(|file| file.awaits_body())
            .map(|file| (CopyKind::File, file.resolved()));
        for (kind, path) in folder.into_iter().chain(file) {
            self.load_copy(home, kind, path, now);
        }
    }

    // --- Session messages --- //

    /// Sends `home`, whose session is open, the requests that it hasn't
    /// answered, each with a new number.
    pub fn send_files(&mut self, home: HomeId) {
        let Some(files) = self.files.homes.get_mut(&home) else {
            return;
        };
        let requests = &mut self.files.requests;
        let mut next = |ask: &mut Ask| {
            *requests += 1;
            *ask = Ask::Sent(*requests);
            *requests
        };
        let mut sends = Vec::new();
        if let Some(folder) = &mut files.folder
            && folder.ask != Ask::Over
        {
            // From the folder's start.
            files.parts = None;
            let request = next(&mut folder.ask);
            let path = folder.path.clone();
            let after = None;
            let message = ToHome::ListFiles {
                request,
                path,
                after,
            };
            sends.push((request, message));
        }
        if let Some(file) = &mut files.file
            && file.asked.ask == Ask::Waiting
        {
            let request = next(&mut file.asked.ask);
            let path = file.asked_path.clone();
            sends.push((request, ToHome::ReadFile { request, path }));
        }
        if let Some((_, ask)) = &mut files.trash
            && *ask != Ask::Over
        {
            let request = next(ask);
            sends.push((request, ToHome::ListTrash { request }));
        }
        for (request, message) in sends {
            self.send_request(home, request, message, ANSWER_WAIT);
        }
    }

    /// Asks `home`, whose session is open, for the file that shows anew, so
    /// that the answer to an earlier request is void.
    fn read_anew(&mut self, home: HomeId) {
        self.files.requests += 1;
        let request = self.files.requests;
        let Some(file) = self.files.shown(home) else {
            return;
        };
        file.asked.ask = Ask::Sent(request);
        let path = file.asked_path.clone();
        let message = ToHome::ReadFile { request, path };
        self.send_request(home, request, message, ANSWER_WAIT);
    }

    /// `home` answered `list_files` `request` with `outcome`, at `now`: if
    /// it is to the folder's latest request, a part of its listing, after
    /// which the next is asked for, or the listing shows whole.
    pub fn files_listed(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: FilesOutcome,
        now: u64,
    ) {
        let Some(files) = self.files.homes.get_mut(&home) else {
            return;
        };
        if !files.folder.as_mut().is_some_and(|f| f.answered(request)) {
            return;
        }
        // Those gathered for another request are another listing's.
        let parts = files.parts.take().filter(|(asked, _)| *asked == request);
        let parts = parts.map(|(_, parts)| parts);
        let outcome = match Parts::gather(parts, outcome) {
            Gathered::More(parts) => return self.list_on(home, parts),
            Gathered::Whole(outcome) => outcome,
        };
        files.list(outcome.clone(), now, false);
        self.folder_listed(home, &outcome, now);
    }

    /// Asks `home` for the part of its folder's listing after `parts`, the
    /// folder showing as it did meanwhile.
    fn list_on(&mut self, home: HomeId, parts: Parts) {
        let Some(files) = self.files.homes.get_mut(&home) else {
            return;
        };
        let Some(folder) = &mut files.folder else {
            return;
        };
        self.files.requests += 1;
        let request = self.files.requests;
        folder.ask = Ask::Sent(request);
        let message = ToHome::ListFiles {
            request,
            path: folder.path.clone(),
            after: parts.after(),
        };
        files.parts = Some((request, parts));
        self.send_request(home, request, message, ANSWER_WAIT);
    }

    /// `home` answered `list_trash` `request` with `outcome`, which shows if
    /// it is to the Trash's latest request.
    pub fn trash_listed(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: TrashListedOutcome,
    ) {
        let files = self.files.homes.get_mut(&home);
        let Some((state, ask)) = files.and_then(|files| files.trash.as_mut())
        else {
            return;
        };
        if !ask.answered(request) {
            return;
        }
        *state = match outcome {
            TrashListedOutcome::Listed { entries } => TrashState::Listed {
                entries: entries
                    .into_iter()
                    .map(helpers::trash_entry)
                    .collect(),
            },
            TrashListedOutcome::Failed { why } => TrashState::Failed { why },
            TrashListedOutcome::Unknown => TrashState::Failed {
                why: helpers::UNKNOWN.to_owned(),
            },
        };
    }

    /// `home` answered `read_file` `request` with `outcome`, at `now`, which
    /// shows if it is to the file's latest request.
    pub fn file_read(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: FileOutcome,
        now: u64,
    ) {
        match self.take_call(home, request) {
            Some(Call::SaveCheck(at)) =>
                return self.save_checked(home, &at, outcome, now),
            Some(call) => return call.fail(helpers::unknown()),
            None => (),
        }
        let Some(file) = self.files.shown(home) else {
            return;
        };
        let changed = matches!(file.asked.ask, Ask::Changed(_));
        if !file.asked.answered(request) {
            return;
        }
        // A reconnect may answer after the page showed a cached copy.
        // Keep that text on failure, just as for a machine refresh.
        let retained = file.shows_page();
        match outcome {
            FileOutcome::Read { path, size, data } => {
                let hash = FileHash::of(&data);
                if retained {
                    if size != data.len() as u64 || path != file.asked.path {
                        file.refresh_failed(PAGE_FAILED.to_owned());
                        return self.refresh_again(home);
                    }
                    if !file.replace_page(&data, hash, now) {
                        return self.refresh_again(home);
                    }
                } else {
                    let state = helpers::read_state(&path, size, data.clone());
                    file.show(path, state, now);
                    file.hash = Some(hash);
                    file.download = None;
                }
                let path = file.resolved();
                if changed {
                    // A pending transfer will compare when it finishes.
                    // It may already have finished, failed or been evicted.
                    if !self.copies.refreshing(home, &path)
                        && self.copies.current(home, &path, size) != Some(hash)
                    {
                        file.outdate(&path, Newer::Changed, now);
                    }
                } else {
                    // A successful open supersedes older copy transfers.
                    self.cancel_refresh(home, &path);
                    self.keep_copy(home, CopyKind::File, path, hash, data, now);
                }
            }
            FileOutcome::Failed { why } if retained => file.refresh_failed(why),
            _ if retained => file.refresh_failed(PAGE_FAILED.to_owned()),
            FileOutcome::TooLarge { size, limit } =>
                self.large_file(home, size, limit, now),
            FileOutcome::Failed { why } => file.asked.failed(why),
            FileOutcome::Unknown =>
                file.asked.failed(helpers::UNKNOWN.to_owned()),
        }
        self.watch_files(home);
        self.refresh_again(home);
    }

    /// The file that shows on `home` is too large to send: `size` bytes, over
    /// the `limit`, at `now`. One that this device copies is read whole, at
    /// once, unless its copy is still the home's.
    fn large_file(&mut self, home: HomeId, size: u64, limit: u64, now: u64) {
        let copies = self.copies_of(home)
            && size <= MAX_COPY_LEN
            && self.files.takes_calls.contains(&home);
        let Some(file) = self.files.shown(home) else {
            return;
        };
        let (path, hash) = (file.resolved(), file.hash);
        let state = FileState::TooLarge { size, limit };
        // Save passes this back as input. A smaller offline copy may
        // have replaced it with a resolved name starting with @ or ~.
        file.show(file.asked_path.clone(), state, now);
        let copy = self.copies.current(home, &path, size);
        if copy.is_some() && copy == hash {
            return;
        }
        let download = match copy {
            Some(_) => {
                self.load_copy(home, CopyKind::File, path.clone(), now);
                Some(Download::new(path))
            }
            None => copies.then(|| self.download(home, path, false)),
        };
        if let Some(file) = self.files.shown(home) {
            file.hash = None;
            file.download = download;
        }
    }

    /// `home` left `request` unanswered for as long as it had, at `now`:
    /// what it was for fails, if it still waits for it and shows no copy.
    pub fn files_unanswered(&mut self, home: HomeId, request: u64, now: u64) {
        let why = || helpers::UNANSWERED.to_owned();
        if let Some(files) = self.files.homes.get_mut(&home) {
            if let Some(folder) = &mut files.folder
                && folder.answered(request)
            {
                folder.failed(why());
                files.parts = None;
            }
            if let Some((state, ask)) = &mut files.trash
                && ask.answered(request)
                && matches!(state, TrashState::Loading)
            {
                *state = TrashState::Failed { why: why() };
            }
            if let Some(file) = &mut files.file
                && file.asked.answered(request)
            {
                if file.shows_page() {
                    file.refresh_failed(why());
                } else {
                    file.asked.failed(why());
                }
                self.watch_files(home);
                self.refresh_again(home);
            }
        }
        let Some(call) = self.take_call(home, request) else {
            return;
        };
        let why = "This computer didn't answer in time. Try again.";
        let why = ErrorView::new(ErrorKind::Other, why);
        match call {
            Call::Download { refresh } =>
                self.downloaded(home, request, refresh, Err(why), now),
            Call::Save(at) => self.save_unanswered(home, &at),
            Call::SaveCheck(at) =>
                self.save_unread(home, &at, UNSURE.to_owned()),
            call => call.fail(why),
        }
    }

    // --- Copies --- //

    /// Shows `data`, the copy of `head`'s file, if that still loads, or
    /// answers the reads that wait for it.
    pub fn show_file_copy(&mut self, head: &CopyHead, data: Vec<u8>) {
        let Some(file) = self.files.shown(head.home) else {
            return;
        };
        if !file.awaits_copy(&head.path) {
            return;
        }
        let (path, size) = (head.path.clone(), data.len() as u64);
        if file.awaits_body() {
            let state = match size > MAX_FILE_LEN {
                true => FileState::TooLarge {
                    size,
                    limit: MAX_FILE_LEN,
                },
                false => helpers::read_state(&path, size, data.clone()),
            };
            // A UI reads a large file by passing this path back, even
            // after closing the view that started the download.
            let shown = if size > MAX_FILE_LEN {
                request_path(&path).into_owned()
            } else {
                path.clone()
            };
            file.show(shown, state, head.matched_at);
            file.asked.stale = true;
        }
        if matches!(file.asked.state, FileState::TooLarge { .. }) {
            file.download = Some(Download {
                size: Some(size),
                data,
                ..Download::new(path)
            });
            file.answer_reads();
        }
        file.hash = Some(head.hash);
        self.watch_files(head.home);
    }

    /// Shows the copy of `head`'s folder, whose listing is `body`, if that
    /// still loads: whether the listing reads.
    pub fn show_folder_copy(&mut self, head: &CopyHead, body: &[u8]) -> bool {
        let listed = serde_json::from_slice::<FilesOutcome>(body);
        let Ok(listed @ FilesOutcome::Listed { .. }) = listed else {
            return false;
        };
        if let Some(files) = self.files.homes.get_mut(&head.home)
            && let Some(folder) = &files.folder
            && matches!(folder.state, FolderState::Loading)
            && helpers::resolve(&folder.path) == head.path
        {
            files.list(listed, head.matched_at, true);
        }
        true
    }

    /// The copy of the file at `path` on `home` is missing, so if the file
    /// that shows waits for it, it is read from the home.
    pub fn copy_missing(&mut self, home: HomeId, path: &str) {
        let Some(file) = self.files.shown(home) else {
            return;
        };
        let awaited = file.download.as_ref().is_some_and(Download::is_new);
        if awaited && file.resolved() == path {
            let download = self.download(home, path.to_owned(), false);
            if let Some(file) = self.files.shown(home) {
                file.download = Some(download);
            }
        }
    }

    // --- Views --- //

    /// What this device browses on `home`.
    pub fn home_files_view(&self, home: HomeId) -> HomeFilesView {
        let changes_files = self.files.takes_calls.contains(&home);
        let has_trash = self.files.trashes.contains(&home);
        let Some(files) = self.files.homes.get(&home) else {
            return HomeFilesView {
                changes_files,
                has_trash,
                ..HomeFilesView::default()
            };
        };
        let folder = files.folder.as_ref().map(|folder| {
            let mut state = folder.state.clone();
            if let FolderState::Listed { entries, .. } = &mut state {
                for entry in entries {
                    entry.kept = self.is_kept(home, &folder.path, entry);
                }
            }
            let shows = matches!(folder.state, FolderState::Listed { .. });
            FolderView {
                path: folder.path.clone(),
                share: files.share.clone(),
                state,
                copy: folder.copy(shows),
                trashes: has_trash && helpers::in_home_folder(&folder.path),
            }
        });
        let file = files.file.as_ref().map(|file| FileView {
            path: file.asked.path.clone(),
            asked_path: file.asked_path.clone(),
            name: helpers::name(&file.asked.path).to_owned(),
            state: file.asked.state.clone(),
            copy: file.asked.copy(file.hash.is_some()),
            newer: file.newer,
            page_chat: file
                .page
                .as_ref()
                .and_then(|p| p.chat)
                .map(|c| c.to_string()),
            refresh_error: file.page.as_ref().and_then(|page| {
                let manual = page.refresh == Refresh::Due
                    && file.asked.ask == Ask::Over
                    && self.copies.no_watch.contains(&home);
                page.error
                    .clone()
                    .or_else(|| manual.then(|| MANUAL_REFRESH.to_owned()))
            }),
            version: file.text().map(|(hash, _)| hash.to_string()),
            editable: file
                .text()
                .is_some_and(|(_, t)| t.len() as u64 <= MAX_FILE_CHUNK_LEN)
                && self.files.refuses_saves(home).is_none()
                && (self.is_cloud(&home)
                    || files.is_changeable(&file.asked.path)),
            save: self.save_view(home, files, file),
        });
        HomeFilesView {
            folder,
            file,
            changes_files,
            has_trash,
            trash: files.trash.as_ref().map(|(state, _)| state.clone()),
        }
    }

    /// Whether this device has a copy of `entry` of `folder` on `home`.
    fn is_kept(
        &self,
        home: HomeId,
        folder: &str,
        entry: &FileEntryView,
    ) -> bool {
        let kind = match entry.kind {
            FileKind::File => CopyKind::File,
            FileKind::Dir => CopyKind::Folder,
            FileKind::Other => return false,
        };
        let name = &entry.name;
        let path = match folder {
            "" => name.clone(),
            folder => helpers::resolve(&format!("{folder}/{name}")),
        };
        self.copies.has(home, kind, path)
    }
}

impl Files {
    /// The file that shows on `home`.
    pub fn shown(&mut self, home: HomeId) -> Option<&mut ShownFile> {
        self.homes.get_mut(&home)?.file.as_mut()
    }

    /// Whether the file at `path` on `home`, as it resolves it, is being
    /// saved.
    pub fn is_saving(&self, home: HomeId, path: &str) -> bool {
        let files = self.homes.get(&home);
        files.is_some_and(|files| files.saves.contains_key(path))
    }
}

impl Call {
    /// Answers the caller with `error`.
    pub fn fail(self, error: ErrorView) {
        // A caller that stopped waiting needs no answer.
        let _ = match self {
            Self::Range(answer) => answer.send(Err(error)).is_ok(),
            Self::Write { answer, .. } => answer.send(Err(error)).is_ok(),
            Self::Change(answer) => answer.send(Err(error)).is_ok(),
            Self::Trash(answer) => answer.send(Err(error)).is_ok(),
            Self::Restore(answer) => answer.send(Err(error)).is_ok(),
            // Whoever fails it ends its download or its save too.
            Self::Download { .. } | Self::Save(_) | Self::SaveCheck(_) => true,
        };
    }
}

impl HomeFiles {
    /// Shows `outcome` in the place of the folder asked for, as the home had
    /// it `at`: `stale` if from its copy.
    fn list(&mut self, outcome: FilesOutcome, at: u64, stale: bool) {
        let Some(folder) = &mut self.folder else {
            return;
        };
        folder.matched_at = at;
        folder.stale = stale;
        folder.state = match outcome {
            FilesOutcome::Listed {
                path,
                entries,
                more,
                share,
                read_only,
                after: _,
            } => {
                let root = path.is_empty();
                folder.path = path;
                if let Some(share) = &share {
                    self.read_only.insert(share.clone(), read_only);
                }
                self.share = share;
                let entries = entries.into_iter().map(|entry| FileEntryView {
                    hidden: FileEntryView::is_hidden(&entry.name, root),
                    name: entry.name,
                    kind: match entry.kind {
                        WireKind::File => FileKind::File,
                        WireKind::Dir => FileKind::Dir,
                        WireKind::Other | WireKind::Unknown => FileKind::Other,
                    },
                    size: entry.size,
                    // The view says.
                    kept: false,
                });
                FolderState::Listed {
                    entries: entries.collect(),
                    more,
                    read_only,
                }
            }
            FilesOutcome::Failed { why } => FolderState::Failed { why },
            FilesOutcome::Unknown => FolderState::Failed {
                why: helpers::UNKNOWN.to_owned(),
            },
        };
    }

    /// The shared folder that holds `path` on a computer, as the folder
    /// shown implies: the one that holds that folder too, or if that is the
    /// list of them, the deepest it lists that holds `path`.
    fn share_of(&self, path: &str) -> Option<String> {
        let holds = |share: &str| helpers::holds(share, path);
        if let Some(share) = &self.share
            && holds(share)
        {
            return Some(share.clone());
        }
        // Of the folders at `""`, a computer's list alone is read only.
        let top = self
            .folder
            .as_ref()
            .filter(|folder| folder.path.is_empty())?;
        let FolderState::Listed {
            entries,
            read_only: true,
            ..
        } = &top.state
        else {
            return None;
        };
        entries
            .iter()
            .map(|entry| entry.name.as_str())
            .filter(|share| holds(share))
            .max_by_key(|share| share.len())
            .map(str::to_owned)
    }

    /// Whether the file at `path` on a computer may change: the deepest
    /// shared folder known to hold it isn't to read only.
    fn is_changeable(&self, path: &str) -> bool {
        self.read_only
            .iter()
            .filter(|(share, _)| helpers::holds(share, path))
            .max_by_key(|(share, _)| share.len())
            .is_some_and(|(_, read_only)| !read_only)
    }
}

impl Parts {
    /// What `part` makes of the listing whose parts before it are `parts`,
    /// or which it starts. The next part is asked for if this one echoes
    /// the `after` it was asked, holds an entry, and says the folder holds
    /// more, until [`MAX_FOLDER_ENTRIES`] are gathered. One that doesn't
    /// echo its `after` lists from the start again, as a home older than
    /// the field does, or the list of a computer's shared folders: it is
    /// left out, and the folder holds more. One that failed fails the
    /// listing.
    fn gather(parts: Option<Self>, part: FilesOutcome) -> Gathered {
        let FilesOutcome::Listed {
            path,
            entries,
            more,
            share,
            read_only,
            after,
        } = part
        else {
            return Gathered::Whole(part);
        };
        let asked = parts.as_ref().and_then(Self::after);
        let mut parts = parts.unwrap_or(Self {
            path,
            share,
            read_only,
            entries: Vec::new(),
        });
        if after != asked {
            return Gathered::Whole(parts.whole(true));
        }
        let ended = entries.is_empty();
        parts.entries.extend(entries);
        match more && !ended && parts.entries.len() < MAX_FOLDER_ENTRIES {
            true => Gathered::More(parts),
            false => Gathered::Whole(parts.whole(more)),
        }
    }

    /// What the next part goes on from: the last entry gathered.
    fn after(&self) -> Option<FileAfter> {
        self.entries.last().map(|entry| FileAfter {
            name: entry.name.clone(),
            dir: entry.kind == WireKind::Dir,
        })
    }

    /// The listing, as one from the folder's start that lists it whole:
    /// with `more` if it holds others besides.
    fn whole(self, more: bool) -> FilesOutcome {
        let Self {
            path,
            share,
            read_only,
            entries,
        } = self;
        FilesOutcome::Listed {
            path,
            entries,
            more,
            share,
            read_only,
            after: None,
        }
    }
}

impl<S> Asked<S> {
    fn new(path: String, state: S) -> Self {
        Self {
            path,
            state,
            ask: Ask::Waiting,
            matched_at: 0,
            stale: false,
        }
    }

    /// Takes the answer to `request`, if it is the latest sent: whether it
    /// is.
    fn answered(&mut self, request: u64) -> bool {
        self.ask.answered(request)
    }

    /// As its view says, if it `shows` what the home has.
    fn copy(&self, shows: bool) -> Option<CopyView> {
        let matched_at = self.matched_at;
        (shows && self.stale).then_some(CopyView { matched_at })
    }
}

impl Asked<FolderState> {
    /// The home didn't list it, as `why` says: a copy of it stays.
    fn failed(&mut self, why: String) {
        if matches!(self.state, FolderState::Loading) {
            self.state = FolderState::Failed { why };
        }
    }
}

impl Asked<FileState> {
    /// The home didn't read it, as `why` says: a copy of it stays.
    fn failed(&mut self, why: String) {
        if matches!(self.state, FileState::Loading) {
            self.state = FileState::Failed { why };
        }
    }
}

impl Ask {
    /// Takes the answer to `request`, if it is the latest sent: whether it
    /// is.
    fn answered(&mut self, request: u64) -> bool {
        let answered =
            *self == Self::Sent(request) || *self == Self::Changed(request);
        if answered {
            *self = Self::Over;
        }
        answered
    }
}

/// Send a resolved Cloud path back without reinterpreting a literal
/// first component as a model's @ prefix or the home directory.
pub(crate) fn request_path(path: &str) -> Cow<'_, str> {
    if path.starts_with('@') || path == "~" || path.starts_with("~/") {
        Cow::Owned(format!("./{path}"))
    } else {
        Cow::Borrowed(path)
    }
}

const MANUAL_REFRESH: &str = "This home doesn't support automatic updates. \
                              Refresh the page to check for changes.";

pub(crate) const PAGE_FAILED: &str =
    "Couldn't refresh the page. Try again to see the latest version.";

impl ShownFile {
    /// A watch can supersede the opening read and then lose the
    /// connection. Its failure still admits a copy or a later watch.
    fn awaits_body(&self) -> bool {
        matches!(self.asked.state, FileState::Loading)
            || (matches!(self.asked.state, FileState::Failed { .. })
                && self.page.as_ref().is_some_and(|p| p.error.is_some()))
    }

    pub fn awaits_copy(&self, path: &str) -> bool {
        let awaited = self.download.as_ref().is_some_and(Download::is_new);
        (self.awaits_body() || awaited) && self.resolved() == path
    }

    fn shows_page(&self) -> bool {
        self.page.is_some()
            && matches!(self.asked.state, FileState::Text { .. })
    }

    /// Records the change and returns whether to update a chat page too.
    pub fn changed(&mut self, path: &str) -> bool {
        if self.resolved() != path {
            return false;
        }
        let follows = self.shows_page() || self.awaits_body();
        let Some(page) = &mut self.page else {
            if let Ask::Sent(request) = self.asked.ask {
                self.asked.ask = Ask::Changed(request);
            }
            return false;
        };
        if !follows {
            return false;
        }
        // A change after dispatch supersedes the opening read, whichever
        // answer arrives first. A turn waiting on it joins this transfer.
        self.asked.ask = Ask::Over;
        self.asked.path = path.to_owned();
        page.refresh = match page.refresh {
            Refresh::Idle => Refresh::Watch,
            Refresh::Due => Refresh::Turn,
            pending => pending,
        };
        true
    }

    fn refreshing(&self) -> bool {
        self.page.as_ref().is_some_and(|page| {
            matches!(
                page.refresh,
                Refresh::Turn | Refresh::Again | Refresh::Watch
            )
        })
    }

    pub fn refreshing_at(&self, path: &str) -> bool {
        self.refreshing() && self.resolved() == path
    }

    /// An open session may not have reported its capabilities yet.
    /// Keep the turn due without overwriting a real read error.
    pub fn await_watch(&mut self) {
        if !self.shows_page() {
            self.stop_refresh(MANUAL_REFRESH);
        } else if self.refreshing()
            && let Some(page) = &mut self.page
        {
            page.refresh = Refresh::Due;
        }
    }

    fn stop_refresh(&mut self, why: &str) {
        if self.refreshing() {
            self.refresh_failed(why.to_owned());
            if let Some(page) = &mut self.page {
                page.refresh = Refresh::Idle;
            }
        }
    }

    pub fn refresh_failed(&mut self, why: String) {
        if let Some(page) = &mut self.page {
            if matches!(self.asked.state, FileState::Loading) {
                self.asked.failed(why.clone());
            }
            page.error = Some(why);
            page.finish();
        }
    }

    pub fn replace_page(
        &mut self,
        data: &[u8],
        hash: FileHash,
        now: u64,
    ) -> bool {
        let size = data.len() as u64;
        if size > MAX_FILE_LEN {
            self.refresh_failed(PAGE_FAILED.to_owned());
            return false;
        }
        if self.hash != Some(hash) {
            let state =
                helpers::read_state(&self.asked.path, size, data.to_vec());
            if !matches!(state, FileState::Text { .. }) {
                self.refresh_failed(PAGE_FAILED.to_owned());
                return false;
            }
            self.asked.state = state;
            self.maybe_saved.clear();
            self.unsaved = None;
        }
        self.asked.matched_at = now;
        self.asked.stale = false;
        self.newer = None;
        self.hash = Some(hash);
        if let Some(page) = &mut self.page {
            page.error = None;
            page.finish();
        }
        true
    }

    fn new(path: String, cloud: bool) -> Self {
        Self {
            cloud,
            asked_path: path.clone(),
            asked: Asked::new(path, FileState::Loading),
            hash: None,
            newer: None,
            page: None,
            download: None,
            reads: Vec::new(),
            unsaved: None,
            maybe_saved: Vec::new(),
        }
    }

    /// A computer answers with its own spelling, even for an absolute
    /// input. On Cloud, resolve only the input: a returned @ may be literal.
    fn resolved(&self) -> String {
        if self.cloud {
            helpers::resolve(&self.asked_path)
        } else {
            self.asked.path.clone()
        }
    }

    /// Its text, with its SHA-256, if it shows as text.
    fn text(&self) -> Option<(FileHash, &str)> {
        match &self.asked.state {
            FileState::Text { text, .. } => Some((self.hash?, text)),
            _ => None,
        }
    }

    /// Shows `state`, as the home had the file at `path` `at`.
    fn show(&mut self, path: String, state: FileState, at: u64) {
        self.asked.path = path;
        self.asked.state = state;
        self.asked.matched_at = at;
        self.asked.stale = false;
        self.newer = None;
        self.maybe_saved.clear();
    }

    /// What its home is to watch, once it is read whole.
    pub fn to_watch(&self) -> Option<WatchedFile> {
        let (path, hash) = (self.resolved(), self.hash?);
        Some(WatchedFile { path, hash })
    }

    /// Its home watches `files`. If it is one of them, it is current until
    /// the home says otherwise, unless the home is still to answer for it.
    /// One that has a newer version says that instead.
    pub fn watched(&mut self, files: &[WatchedFile]) {
        let Some(shown) = self.to_watch() else {
            return;
        };
        let watched = files.iter().find(|file| file.path == shown.path);
        if self.asked.ask == Ask::Over
            && watched.is_some_and(|w| *w == shown || self.newer.is_some())
        {
            self.asked.stale = false;
        }
    }

    /// Its home stopped watching `files` at `now`. If it is one of them, it
    /// was current until then, unless the home said otherwise.
    pub fn unwatched(&mut self, files: &[WatchedFile], now: u64) {
        if !self.asked.stale
            && self.newer.is_none()
            && self.to_watch().is_some_and(|file| files.contains(&file))
        {
            self.asked.matched_at = now;
        }
    }

    /// The file at `path` is `newer` on its home than what shows, as the
    /// home said at `now`, if it is this one.
    pub fn outdate(&mut self, path: &str, newer: Newer, now: u64) {
        if self.resolved() != path {
            return;
        }
        if newer == Newer::Gone {
            self.asked.ask = Ask::Over;
            if self.hash.is_none() {
                // Neither a late range nor a pending local load can
                // complete this download once its copy is gone.
                let why = "This file is no longer there.".to_owned();
                self.fail_download(helpers::failed(why.clone()));
                self.asked.state = FileState::Failed { why };
            }
            if let Some(page) = &mut self.page {
                page.refresh = Refresh::Idle;
                page.error = None;
            }
        }
        if self.hash.is_none() {
            return;
        }
        if !self.asked.stale && self.newer.is_none() {
            self.asked.matched_at = now;
        }
        self.newer = Some(newer);
    }

    /// The file at `path`, if it is this one, reads as `hash` on its home at
    /// `now`.
    pub fn compare(&mut self, path: &str, hash: FileHash, now: u64) {
        if self.hash == Some(hash) && self.resolved() == path {
            self.newer = None;
        } else {
            self.outdate(path, Newer::Changed, now);
        }
    }

    /// It is gone from its home, if that deleted what matched when `gone`
    /// says.
    pub fn outdate_if(&mut self, gone: impl Fn(u64) -> bool) {
        if self.hash.is_some() && gone(self.asked.matched_at) {
            self.newer = Some(Newer::Gone);
        }
    }

    /// Answers the reads that the bytes read so far hold.
    fn answer_reads(&mut self) {
        let Some(download) = &self.download else {
            return;
        };
        let Some(size) = download.size else {
            return;
        };
        let held = |read: &mut RangeRead| {
            let end = read.offset.saturating_add(read.len).min(size);
            end <= download.read()
        };
        for read in self.reads.extract_if(.., held) {
            let offset = read.offset.min(size);
            let end = offset.saturating_add(read.len).min(size);
            let data = download.data[offset as usize..end as usize].to_vec();
            let _ = read.answer.send(Ok(FileRangeView { offset, size, data }));
        }
    }

    /// Ends a download under way, whose reads fail as `why` says.
    fn fail_download(&mut self, why: ErrorView) {
        self.download = None;
        for read in self.reads.drain(..) {
            let _ = read.answer.send(Err(why.clone()));
        }
    }
}

impl Page {
    fn finish(&mut self) {
        self.refresh = match self.refresh {
            Refresh::Due | Refresh::Again => Refresh::Due,
            _ => Refresh::Idle,
        };
    }
}

impl Download {
    fn new(path: String) -> Self {
        Self {
            path,
            request: None,
            size: None,
            data: Vec::new(),
        }
    }

    /// Nothing is read yet, nor asked of the home: its copy loads.
    fn is_new(&self) -> bool {
        self.request.is_none() && self.size.is_none()
    }

    /// Whether `request` asked for its next range.
    pub fn is_asked(&self, request: u64) -> bool {
        self.request == Some(request)
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn into_data(self) -> Vec<u8> {
        self.data
    }

    /// How many bytes are read.
    fn read(&self) -> u64 {
        self.data.len() as u64
    }

    /// Adds `range`, which answers its request.
    pub fn take(&mut self, range: FileRangeView) -> Read {
        self.request = None;
        let size = *self.size.get_or_insert(range.size);
        let end = self.read() + range.data.len() as u64;
        if range.offset != self.read()
            || range.size != size
            || size > MAX_COPY_LEN
            || end > size
            || (range.data.is_empty() && end < size)
        {
            return Read::Changed;
        }
        self.data.extend(range.data);
        match end < size {
            true => Read::More,
            false => Read::Whole,
        }
    }
}

mod helpers {
    use super::*;

    /// Why a request failed that its home never answered.
    pub(super) const UNANSWERED: &str = "This computer didn't answer. The \
                                         lexebot on this computer may be too \
                                         old to show files.";
    /// Why a request failed whose answer this version doesn't know.
    pub(super) const UNKNOWN: &str = "This version of lexe.bot can't read \
                                      this computer's answer. Update \
                                      lexe.bot to see the answer.";

    /// Why a call or a save fails on a home out of reach.
    pub(super) const OFFLINE: &str = "This computer isn't online, so its \
                                      files can't be reached now.";

    /// Why a call to the Trash of a home without one fails.
    pub(super) const NO_TRASH: &str = "This computer has no Trash.";

    /// A call failed, as `why` says.
    pub(super) fn failed(why: String) -> ErrorView {
        ErrorView::new(ErrorKind::Other, why)
    }

    /// A call answered in a way this version doesn't know.
    pub(super) fn unknown() -> ErrorView {
        ErrorView::new(ErrorKind::Other, UNKNOWN)
    }

    /// `path` as a cloud home resolves it: relative to the agent's working
    /// directory, its home, or absolute, without any `.`.
    pub(super) fn resolve(path: &str) -> String {
        let path = path.strip_prefix('@').unwrap_or(path);
        let path = match path.strip_prefix('~') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') =>
                rest.trim_start_matches('/'),
            _ => path,
        };
        let parts = path.split('/').filter(|p| !matches!(*p, "" | "."));
        let parts = parts.collect::<Vec<_>>().join("/");
        match path.starts_with('/') {
            true => format!("/{parts}"),
            false => parts,
        }
    }

    /// Whether `path` is the shared folder `share`, or is in it.
    pub(super) fn holds(share: &str, path: &str) -> bool {
        let rest = path.strip_prefix(share);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }

    /// Whether `path` is in a cloud home's home folder, as it resolves it:
    /// from there, without `..`.
    pub(super) fn in_home_folder(path: &str) -> bool {
        let path = resolve(path);
        !path.starts_with('/') && !path.split('/').any(|part| part == "..")
    }

    /// `entry` as a view shows it.
    pub(super) fn trash_entry(entry: TrashEntry) -> TrashEntryView {
        let TrashEntry {
            id,
            name,
            from,
            deleted,
            folder,
        } = entry;
        TrashEntryView {
            id,
            name,
            from,
            deleted_at: deleted.saturating_mul(1000),
            folder,
        }
    }

    /// The last part of `path`.
    pub(super) fn name(path: &str) -> &str {
        let path = path.trim_end_matches('/');
        path.rsplit('/').next().unwrap_or(path)
    }

    /// What a file read at `path` shows: its text, and for a markdown file
    /// its markdown, if it is UTF-8. A CSV file's rows are a table there.
    pub(super) fn read_state(
        path: &str,
        size: u64,
        data: Vec<u8>,
    ) -> FileState {
        let text = match String::from_utf8(data) {
            Ok(text) => text,
            Err(e) => {
                let data = e.into_bytes();
                return FileState::Binary { size, data };
            }
        };
        let name = name(path).to_lowercase();
        let markdown = if name.ends_with(".md") || name.ends_with(".markdown") {
            Some(markdown::parse(&text))
        } else if name.ends_with(".csv") {
            csv_blocks(&text)
        } else {
            None
        };
        FileState::Text {
            size,
            text,
            markdown,
        }
    }

    /// The rows of `text`, a CSV file's, as a table with the first as its
    /// head, then a note of the rows left out, if any: those from the first
    /// that would take the table past [`MAX_TABLE_CELLS`]. `None` if there is
    /// no row, or if the head and one row would pass it.
    fn csv_blocks(text: &str) -> Option<Vec<MdBlock>> {
        let mut rows = csv_rows(text);
        let total = rows.len();
        let mut columns = 0;
        let mut shown = 0;
        for row in &rows {
            let widest = columns.max(row.len());
            // The head counts with a row under it.
            let height = (shown + 1).max(2);
            if widest * height > MAX_TABLE_CELLS {
                break;
            }
            columns = widest;
            shown += 1;
        }
        // No row, or a head without the row that comes after it.
        if shown == 0 || (shown == 1 && total > 1) {
            return None;
        }

        rows.truncate(shown);
        let cells = |row: Vec<String>| {
            row.iter().map(|cell| csv_cell(cell)).collect::<Vec<_>>()
        };
        let mut rows = rows.into_iter().map(cells);
        let mut head = rows.next()?;
        head.resize(columns, Vec::new());
        let table = MdBlock::Table {
            align: vec![Align::None; columns],
            head,
            rows: rows.collect::<Vec<_>>(),
        };
        if shown == total {
            return Some(vec![table]);
        }

        // The head is no row of the counts.
        let rows = match shown - 1 {
            1 => "row".to_owned(),
            shown => format!("{} rows", grouped(shown as u64)),
        };
        let total = grouped(total as u64 - 1);
        let text = format!(
            "The first {rows} of {total}. Download the file for the rest."
        );
        let inlines = vec![Inline::Text { text }];
        Some(vec![table, MdBlock::Paragraph { inlines }])
    }

    /// The rows of CSV `text`, each its cells. No text is refused: a quote
    /// never closed runs to the text's end, and what follows a closing quote
    /// joins its cell. A line with nothing on it is no row.
    pub(super) fn csv_rows(text: &str) -> Vec<Vec<String>> {
        // A spreadsheet's export may begin with a byte-order mark.
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut chars = text.chars().peekable();
        let mut rows = Vec::new();
        let mut row = Vec::new();
        let mut cell = String::new();
        // Whether the cell is inside quotes, and whether it has begun, as an
        // empty one in quotes has.
        let mut quoted = false;
        let mut begun = false;

        while let Some(c) = chars.next() {
            match c {
                '"' if quoted =>
                    if chars.next_if_eq(&'"').is_some() {
                        cell.push('"');
                    } else {
                        quoted = false;
                    },
                _ if quoted => cell.push(c),
                '"' if !begun => {
                    quoted = true;
                    begun = true;
                }
                ',' => {
                    row.push(mem::take(&mut cell));
                    begun = false;
                }
                '\r' | '\n' => {
                    if c == '\r' {
                        chars.next_if_eq(&'\n');
                    }
                    if begun || !row.is_empty() {
                        row.push(mem::take(&mut cell));
                        rows.push(mem::take(&mut row));
                    }
                    begun = false;
                }
                _ => {
                    cell.push(c);
                    begun = true;
                }
            }
        }
        // The last row needs no line end.
        if begun || !row.is_empty() {
            row.push(cell);
            rows.push(row);
        }
        rows
    }

    /// A CSV cell's text as it is, with its line ends as hard breaks.
    fn csv_cell(cell: &str) -> Vec<Inline> {
        let cell = cell.replace("\r\n", "\n");
        let mut inlines = Vec::new();
        for (i, line) in cell.split(['\r', '\n']).enumerate() {
            if i > 0 {
                inlines.push(Inline::HardBreak);
            }
            if !line.is_empty() {
                let text = line.to_owned();
                inlines.push(Inline::Text { text });
            }
        }
        inlines
    }
}

#[cfg(test)]
mod test {
    use std::ops::Range;

    use lexe_bot_core::{ids::WriterId, log::model::Model};
    use lexe_byte_array::ByteArray;

    use super::{
        helpers::{csv_rows, read_state, resolve},
        *,
    };
    use crate::keys::{Device, Keys};

    /// The request and `after` of the one `list_files` that `state` sent
    /// since this was last called.
    fn asked(state: &mut AccountState) -> (u64, Option<FileAfter>) {
        let effects = std::mem::take(&mut state.effects);
        let asked = effects.into_iter().filter_map(|effect| match effect {
            Effect::Session {
                message: ToHome::ListFiles { request, after, .. },
                ..
            } => Some((request, after)),
            _ => None,
        });
        let asked = asked.collect::<Vec<_>>();
        let Ok([asked]) = <[_; 1]>::try_from(asked) else {
            panic!("Not one listing asked");
        };
        asked
    }

    /// A session that ends while a folder lists drops the parts gathered:
    /// none shows, and the next session lists the folder from its start.
    /// Driven here, as the old request's wait in a test is shorter than a
    /// session's wait to open again.
    #[test]
    fn lists_from_the_start_after_the_session_ends() {
        let account = Keys::from_seed_bytes([1; 32]).account;
        let device = Device::with_writer(WriterId::from_array([2; 16]));
        let mut state =
            AccountState::new(device, Model::new(*account.public_key(), 0));
        let home = HomeId::from_array([3; 16]);
        let entries = (0..1500).map(|n| FileEntry {
            name: format!("file-{n:04}"),
            kind: WireKind::File,
            size: Some(0),
        });
        let entries = entries.collect::<Vec<_>>();
        let part = |range: Range<usize>, more, after| FilesOutcome::Listed {
            path: "big".to_owned(),
            entries: entries[range].to_vec(),
            more,
            share: None,
            read_only: false,
            after,
        };
        let folder = |state: &AccountState| {
            state
                .home_files_view(home)
                .folder
                .map(|folder| folder.state)
        };

        state.session_opened(home);
        state.list_files(home, "big".to_owned(), 0);
        let (request, after) = asked(&mut state);
        assert_eq!(after, None);
        state.files_listed(home, request, part(0..1000, true, None), 0);
        let last = FileAfter {
            name: "file-0999".to_owned(),
            dir: false,
        };
        assert_eq!(asked(&mut state).1.as_ref(), Some(&last));

        state.session_ended(home, 0);
        assert_eq!(folder(&state), Some(FolderState::Loading));
        state.session_opened(home);
        let (request, after) = asked(&mut state);
        assert_eq!(after, None);
        state.files_listed(home, request, part(0..1000, true, None), 0);
        let (request, after) = asked(&mut state);
        assert_eq!(after.as_ref(), Some(&last));
        let rest = part(1000..1500, false, Some(last));
        state.files_listed(home, request, rest, 0);
        let Some(FolderState::Listed { entries, more, .. }) = folder(&state)
        else {
            panic!("Not listed");
        };
        assert_eq!((entries.len(), more), (1500, false));
    }

    /// A file reads whole range by range, unless it changes meanwhile, or
    /// its home breaks the protocol.
    #[test]
    fn reads_a_file_whole() {
        let range = |offset, size, data: &[u8]| FileRangeView {
            offset,
            size,
            data: data.to_vec(),
        };
        let mut download = Download::new("a.md".to_owned());
        assert_eq!(download.take(range(0, 5, b"abc")), Read::More);
        assert_eq!(download.take(range(3, 5, b"de")), Read::Whole);
        assert_eq!(download.into_data(), b"abcde");
        let mut empty = Download::new("empty".to_owned());
        assert_eq!(empty.take(range(0, 0, b"")), Read::Whole);

        for changed in [
            range(3, 6, b"de"),
            range(2, 5, b"cde"),
            range(3, 5, b"def"),
            range(3, 5, b""),
        ] {
            let mut download = Download::new("a.md".to_owned());
            assert_eq!(download.take(range(0, 5, b"abc")), Read::More);
            assert_eq!(download.take(changed), Read::Changed);
        }
        let mut download = Download::new("a.md".to_owned());
        let large = range(0, MAX_COPY_LEN + 1, b"abc");
        assert_eq!(download.take(large), Read::Changed);
    }

    /// A cloud home answers `~/a.html` as `a.html`, and a computer answers a
    /// path under its home folder from `~/`. A file's view keeps the path
    /// asked for beside the path answered.
    #[test]
    fn keeps_the_path_asked_for() {
        let account = Keys::from_seed_bytes([1; 32]).account;
        let device = Device::with_writer(WriterId::from_array([2; 16]));
        let mut state =
            AccountState::new(device, Model::new(*account.public_key(), 0));
        let home = HomeId::from_array([3; 16]);
        state.session_opened(home);
        for (asked, answered) in [
            ("~/pages/a.html", "pages/a.html"),
            ("./pages/a.html", "pages/a.html"),
            ("/Users/me/pages/a.html", "~/pages/a.html"),
        ] {
            state.read_file(home, asked.to_owned(), 0);
            let effects = std::mem::take(&mut state.effects);
            let request = effects.into_iter().find_map(|effect| match effect {
                Effect::Session {
                    message: ToHome::ReadFile { request, .. },
                    ..
                } => Some(request),
                _ => None,
            });
            let outcome = FileOutcome::Read {
                path: answered.to_owned(),
                size: 2,
                data: b"Hi".to_vec(),
            };
            state.file_read(home, request.unwrap(), outcome, 0);

            let file = state.home_files_view(home).file.unwrap();
            assert_eq!(file.path, answered);
            assert_eq!(file.asked_path, asked);
            assert_eq!(file.name, "a.html");
            assert!(matches!(file.state, FileState::Text { .. }), "{asked}");
        }
    }

    /// Paths of one file resolve alike, as its cloud home does.
    #[test]
    fn resolves_a_path_as_its_home_does() {
        for (path, resolved) in [
            ("", ""),
            (".", ""),
            ("~", ""),
            ("notes/", "notes"),
            ("./notes//a.md", "notes/a.md"),
            ("~/notes/a.md", "notes/a.md"),
            ("@notes/a.md", "notes/a.md"),
            ("~notes", "~notes"),
            ("/", "/"),
            ("/etc/./hosts", "/etc/hosts"),
            ("../a.md", "../a.md"),
        ] {
            assert_eq!(resolve(path), resolved, "{path:?}");
        }
    }

    /// The markdown of a file named `name` that holds `text`.
    fn markdown_of(name: &str, text: &str) -> Option<Vec<MdBlock>> {
        let data = text.as_bytes().to_vec();
        let state = read_state(name, data.len() as u64, data);
        let FileState::Text {
            text: kept,
            markdown,
            ..
        } = state
        else {
            panic!("Not text: {state:?}");
        };
        assert_eq!(kept, text);
        markdown
    }

    fn text(text: &str) -> Inline {
        let text = text.to_owned();
        Inline::Text { text }
    }

    /// A table of `rows`, the first its head, of cells of one text each, or
    /// none if empty.
    fn table(rows: &[&[&str]]) -> MdBlock {
        let cell = |cell: &&str| match *cell {
            "" => Vec::new(),
            cell => vec![text(cell)],
        };
        let row = |row: &&[&str]| row.iter().map(cell).collect::<Vec<_>>();
        let mut rows = rows.iter().map(row);
        let head = rows.next().unwrap();
        MdBlock::Table {
            align: vec![Align::None; head.len()],
            head,
            rows: rows.collect::<Vec<_>>(),
        }
    }

    /// A CSV of a head and `rows` rows, `columns` wide.
    fn csv_of(columns: usize, rows: usize) -> String {
        let row = vec!["x"; columns].join(",") + "\n";
        row.repeat(rows + 1)
    }

    /// The columns and the rows under the head of `blocks`' table, and the
    /// text of the paragraph after it, if any.
    fn shape(blocks: &[MdBlock]) -> (usize, usize, Option<&str>) {
        let (MdBlock::Table { align, head, rows }, rest) =
            blocks.split_first().unwrap()
        else {
            panic!("No table: {blocks:?}");
        };
        assert_eq!(align.len(), head.len());
        let note = match rest {
            [] => None,
            [MdBlock::Paragraph { inlines }] => match &inlines[..] {
                [Inline::Text { text }] => Some(text.as_str()),
                _ => panic!("Not one text: {inlines:?}"),
            },
            _ => panic!("Not one paragraph: {rest:?}"),
        };
        (head.len(), rows.len(), note)
    }

    #[test]
    fn reads_the_rows_of_a_csv() {
        for (csv, rows) in [
            ("a,b\n1,2\n", &[&["a", "b"][..], &["1", "2"]][..]),
            ("a\r\nb\rc\nd", &[&["a"], &["b"], &["c"], &["d"]]),
            // A final line end starts no row, and the last row needs none.
            ("a\nb", &[&["a"], &["b"]]),
            ("a\nb\n", &[&["a"], &["b"]]),
            // A byte-order mark, before a quoted cell too.
            ("\u{feff}a,b", &[&["a", "b"]]),
            ("\u{feff}\"a,b\"", &[&["a,b"]]),
            // Quoted: a comma, a doubled quote and line ends.
            ("\"a,\"\"b\"\"\nc\r\nd\",e", &[&["a,\"b\"\nc\r\nd", "e"]]),
            ("\"\"", &[&[""]]),
            ("a,\"\",b", &[&["a", "", "b"]]),
            ("\"\"\"\"", &[&["\""]]),
            // After a closing quote, in a cell's middle, and never closed.
            ("\"a\"b,c", &[&["ab", "c"]]),
            ("\"a\"b\"c", &[&["ab\"c"]]),
            ("a\"b", &[&["a\"b"]]),
            ("a,\"b,c\nd", &[&["a", "b,c\nd"]]),
            // A blank line is no row, though one of a comma is.
            ("a\n\n\r\n\rb", &[&["a"], &["b"]]),
            (",", &[&["", ""]]),
            ("a,", &[&["a", ""]]),
            ("a,\nb", &[&["a", ""], &["b"]]),
            ("a,b\n1\n1,2,3", &[&["a", "b"], &["1"], &["1", "2", "3"]]),
            (" a , b ", &[&[" a ", " b "]]),
            ("", &[]),
            ("\n\r\n\r", &[]),
            ("\u{feff}", &[]),
        ] {
            assert_eq!(csv_rows(csv), rows, "{csv:?}");
        }
    }

    #[test]
    fn shows_a_csv_as_a_table() {
        for (csv, rows) in [
            ("a,b\n1,2\n", &[&["a", "b"][..], &["1", "2"]][..]),
            // Nothing is markdown.
            ("*a*,`b`\n$x$,\n", &[&["*a*", "`b`"], &["$x$", ""]]),
            // Rows shorter and longer than the head.
            ("a,b\n1\n", &[&["a", "b"], &["1"]]),
            (
                "a\n1,2,3\n4,5\n",
                &[&["a", "", ""], &["1", "2", "3"], &["4", "5"]],
            ),
            // A head alone.
            ("a,b\n", &[&["a", "b"]]),
        ] {
            let blocks = markdown_of("data.csv", csv);
            assert_eq!(blocks, Some(vec![table(rows)]), "{csv:?}");
        }
    }

    #[test]
    fn breaks_a_csv_cell_at_its_line_ends() {
        let blocks = markdown_of("data.csv", "a\n\"1\r\n2\r3\n\n4\"\n");
        let cell = vec![
            text("1"),
            Inline::HardBreak,
            text("2"),
            Inline::HardBreak,
            text("3"),
            Inline::HardBreak,
            Inline::HardBreak,
            text("4"),
        ];
        let table = MdBlock::Table {
            align: vec![Align::None],
            head: vec![vec![text("a")]],
            rows: vec![vec![cell]],
        };
        assert_eq!(blocks, Some(vec![table]));
    }

    #[test]
    fn knows_a_csv_by_its_name() {
        let csv = "a,b\n1,2\n";
        assert!(markdown_of("notes/DATA.CSV", csv).is_some());
        assert_eq!(markdown_of("data.txt", csv), None);
        assert_eq!(markdown_of("csv", csv), None);

        let data = b"a,b\n\xff,2\n".to_vec();
        let size = data.len() as u64;
        let state = read_state("data.csv", size, data.clone());
        assert_eq!(state, FileState::Binary { size, data });
    }

    #[test]
    fn shows_a_csv_of_no_rows_as_text() {
        for csv in ["", "\n", "\r\n\n\n", "\u{feff}"] {
            assert_eq!(markdown_of("data.csv", csv), None, "{csv:?}");
        }
    }

    /// A CSV's table holds up to `MAX_TABLE_CELLS`, its head's included, in
    /// whole rows, and says how many more there are.
    #[test]
    fn bounds_a_csv_table() {
        assert_eq!(MAX_TABLE_CELLS, 2_000);
        let blocks = |csv: &str| markdown_of("data.csv", csv).unwrap();
        let rest = |shown: &str, total: &str| {
            format!(
                "The first {shown} rows of {total}. Download the file for \
                 the rest."
            )
        };

        let full = blocks(&csv_of(10, 199));
        assert_eq!(shape(&full), (10, 199, None));
        let over = blocks(&csv_of(10, 200));
        assert_eq!(shape(&over), (10, 199, Some(&*rest("199", "200"))));
        let over = blocks(&csv_of(10, 12_344));
        assert_eq!(shape(&over), (10, 199, Some(&*rest("199", "12,344"))));
        let over = blocks(&csv_of(1, 2_000));
        assert_eq!(shape(&over), (1, 1_999, Some(&*rest("1,999", "2,000"))));

        // A wide row makes every row as wide, and one too wide ends the
        // table, though narrower ones follow.
        let wide = csv_of(1, 9) + &csv_of(100, 0) + &csv_of(1, 20);
        let over = blocks(&wide);
        assert_eq!(shape(&over), (100, 19, Some(&*rest("19", "31"))));
        let wide = csv_of(1, 9) + &csv_of(1_000, 0) + &csv_of(1, 20);
        let over = blocks(&wide);
        assert_eq!(shape(&over), (1, 9, Some(&*rest("9", "31"))));

        let over = blocks(&csv_of(1_000, 2));
        let note = "The first row of 2. Download the file for the rest.";
        assert_eq!(shape(&over), (1_000, 1, Some(note)));

        // Of too many columns for the head and a row, none shows.
        let widest = blocks(&csv_of(1_000, 1));
        assert_eq!(shape(&widest), (1_000, 1, None));
        assert_eq!(markdown_of("data.csv", &csv_of(1_001, 1)), None);
        assert_eq!(markdown_of("data.csv", &csv_of(1_001, 0)), None);
        let wide = csv_of(1, 0) + &csv_of(1_001, 0);
        assert_eq!(markdown_of("data.csv", &wide), None);
    }
}
