//! The files on the homes' computers, which this device browses: a folder
//! and a file per home, listed and read live through the home's session,
//! and kept in memory alone.
//!
//! A request goes to a home only while its session is open, so a listing
//! wakes no computer; one asked of a home out of reach goes once its session
//! opens. Each that is sent gets a new number, and an answer counts only if
//! it is to the latest sent for its folder or file. One unanswered for
//! [`ANSWER_WAIT`], as from a home too old to know the request, fails.
//!
//! The calls that read a file by ranges, upload one in pieces, and make,
//! rename and remove files answer their caller rather than a view, as a
//! file's bytes can't ride a view. Each is sent at once, to a home whose
//! session is open and whose status says it takes them, and fails
//! otherwise; it fails too if the session ends before its answer, or none
//! comes in [`CALL_WAIT`]. The UI drives a transfer, a call at a time: the
//! client keeps nothing of it but the call in flight.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use lexe_bot_core::{
    ids::{HomeId, UploadId},
    session::{
        FileChangedOutcome, FileKind as WireKind, FileOutcome,
        FileRangeOutcome, FileWrittenOutcome, FilesOutcome, ToHome,
    },
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::{
    account::AccountState,
    client::{Answer, Effect},
    markdown::{self, MdBlock},
    view::{ErrorKind, ErrorView, HomeState},
};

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
    /// The path's last part, under which it downloads.
    pub name: String,
    pub state: FileState,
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
    /// name ending in `.md` or `.markdown`, parsed as a reply's is.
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
}

/// A call of this device's, and where its answer goes.
pub(crate) enum Call {
    Range(Answer<FileRangeView>),
    Write {
        upload: UploadId,
        answer: Answer<FileWrittenView>,
    },
    /// A folder made, a rename or a removal.
    Change(Answer<()>),
}

#[derive(Default)]
struct HomeFiles {
    folder: Option<Asked<FolderState>>,
    /// On a computer, the shared folder that holds `folder`.
    share: Option<String>,
    file: Option<Asked<FileState>>,
}

/// A folder or a file asked for.
struct Asked<S> {
    path: String,
    state: S,
    /// The latest request sent for it, if any.
    request: Option<u64>,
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
    ) -> Vec<Effect> {
        let reads = matches!(call, Call::Range(_));
        let home = match self.callable_home(home, reads) {
            Ok(home) => home,
            Err(error) => {
                call.fail(error);
                return Vec::new();
            }
        };
        self.files.requests += 1;
        let request = self.files.requests;
        self.files.calls.insert(request, (home, call));
        let message = message(request);
        let wait = CALL_WAIT;
        vec![
            Effect::Session { home, message },
            Effect::FilesDeadline {
                home,
                request,
                wait,
            },
        ]
    }

    /// Cancels upload `upload` to `home`, if the home can be told.
    pub fn cancel_upload(&self, home: &str, upload: &str) -> Vec<Effect> {
        let Ok(upload) = upload.parse::<UploadId>() else {
            return Vec::new();
        };
        let Ok(home) = self.callable_home(home, false) else {
            return Vec::new();
        };
        let message = ToHome::WriteCancel { upload };
        vec![Effect::Session { home, message }]
    }

    /// `home`, if a call can go to it now: one that only `reads`, or one
    /// that changes its files.
    fn callable_home(
        &self,
        home: &str,
        reads: bool,
    ) -> Result<HomeId, ErrorView> {
        let home = self.known_home(home)?;
        let online = matches!(
            self.home_states.get(&home),
            Some(HomeState::Online { .. })
        );
        if !online {
            let why = "This computer isn't online, so its files can't be \
                       reached now.";
            return Err(ErrorView::new(ErrorKind::Other, why));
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

    /// `home` answered `read_file_range` `request` with `outcome`.
    pub fn file_range_read(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: FileRangeOutcome,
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
            Some(call) => call.fail(helpers::unknown()),
            None => (),
        }
    }

    /// `home` answered `write_file` `request` with `outcome`.
    pub fn file_written(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: FileWrittenOutcome,
    ) {
        match (self.take_call(home, request), outcome) {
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

    /// `home`'s status said whether it `takes_calls`.
    pub fn files_status(&mut self, home: HomeId, takes_calls: bool) {
        match takes_calls {
            true => self.files.takes_calls.insert(home),
            false => self.files.takes_calls.remove(&home),
        };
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
    }

    /// `home`'s session ended: its calls in flight fail, and whether it
    /// takes calls waits for its next status.
    pub fn files_session_ended(&mut self, home: HomeId) {
        let why = "The connection to this computer broke. Try again.";
        self.fail_calls(home, ErrorView::new(ErrorKind::Network, why));
        self.files.takes_calls.remove(&home);
    }

    /// The call of `home`'s that `request` names, which its answer ends.
    fn take_call(&mut self, home: HomeId, request: u64) -> Option<Call> {
        let calls = &mut self.files.calls;
        let (on, _) = calls.get(&request)?;
        (*on == home).then(|| calls.remove(&request).expect("Just got").1)
    }

    // --- Intents --- //

    /// Lists the folder at `path` on `home`, in the place of the one shown.
    pub fn list_files(&mut self, home: HomeId, path: String) -> Vec<Effect> {
        let files = self.files.homes.entry(home).or_default();
        files.share = files.share_of(&path);
        files.folder = Some(Asked::new(path, FolderState::Loading));
        self.send_files(home)
    }

    /// Reads the file at `path` on `home`, in the place of the one shown.
    pub fn read_file(&mut self, home: HomeId, path: String) -> Vec<Effect> {
        let files = self.files.homes.entry(home).or_default();
        files.file = Some(Asked::new(path, FileState::Loading));
        self.send_files(home)
    }

    /// Closes the file shown on `home`.
    pub fn close_file(&mut self, home: HomeId) {
        if let Some(files) = self.files.homes.get_mut(&home) {
            files.file = None;
        }
    }

    /// The requests for what loads on `home`, each sent anew, if its session
    /// is open, with a deadline for its answer.
    fn send_files(&mut self, home: HomeId) -> Vec<Effect> {
        if !matches!(
            self.home_states.get(&home),
            Some(HomeState::Online { .. })
        ) {
            return Vec::new();
        }
        self.files_to_send(home)
            .into_iter()
            .flat_map(|(request, message)| {
                let session = Effect::Session { home, message };
                let wait = ANSWER_WAIT;
                let deadline = Effect::FilesDeadline {
                    home,
                    request,
                    wait,
                };
                [session, deadline]
            })
            .collect()
    }

    // --- Session messages --- //

    /// The requests for what loads on `home`, each with a new number, for a
    /// session that opens to send.
    pub fn files_to_send(&mut self, home: HomeId) -> Vec<(u64, ToHome)> {
        let Some(files) = self.files.homes.get_mut(&home) else {
            return Vec::new();
        };
        let requests = &mut self.files.requests;
        let mut next = || {
            *requests += 1;
            *requests
        };
        let mut sends = Vec::new();
        if let Some(folder) = &mut files.folder
            && matches!(folder.state, FolderState::Loading)
        {
            let request = next();
            folder.request = Some(request);
            let path = folder.path.clone();
            sends.push((request, ToHome::ListFiles { request, path }));
        }
        if let Some(file) = &mut files.file
            && matches!(file.state, FileState::Loading)
        {
            let request = next();
            file.request = Some(request);
            let path = file.path.clone();
            sends.push((request, ToHome::ReadFile { request, path }));
        }
        sends
    }

    /// `home` answered `list_files` `request` with `outcome`, which shows if
    /// it is to the folder's latest request.
    pub fn files_listed(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: FilesOutcome,
    ) {
        let Some((folder, held)) = self.folder_asked(home, request) else {
            return;
        };
        folder.state = match outcome {
            FilesOutcome::Listed {
                path,
                entries,
                more,
                share,
                read_only,
            } => {
                let root = path.is_empty();
                folder.path = path;
                *held = share;
                let entries = entries.into_iter().map(|entry| FileEntryView {
                    hidden: FileEntryView::is_hidden(&entry.name, root),
                    name: entry.name,
                    kind: match entry.kind {
                        WireKind::File => FileKind::File,
                        WireKind::Dir => FileKind::Dir,
                        WireKind::Other | WireKind::Unknown => FileKind::Other,
                    },
                    size: entry.size,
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

    /// `home` answered `read_file` `request` with `outcome`, which shows if
    /// it is to the file's latest request.
    pub fn file_read(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: FileOutcome,
    ) {
        let Some(file) = self.file_asked(home, request) else {
            return;
        };
        file.state = match outcome {
            FileOutcome::Read { path, size, data } => {
                file.path = path;
                helpers::read_state(&file.path, size, data)
            }
            FileOutcome::TooLarge { size, limit } =>
                FileState::TooLarge { size, limit },
            FileOutcome::Failed { why } => FileState::Failed { why },
            FileOutcome::Unknown => FileState::Failed {
                why: helpers::UNKNOWN.to_owned(),
            },
        };
    }

    /// `home` left `request` unanswered for as long as it had: what it was
    /// for fails, if it still waits for it.
    pub fn files_unanswered(&mut self, home: HomeId, request: u64) {
        let why = || helpers::UNANSWERED.to_owned();
        if let Some((folder, _)) = self.folder_asked(home, request) {
            folder.state = FolderState::Failed { why: why() };
        }
        if let Some(file) = self.file_asked(home, request) {
            file.state = FileState::Failed { why: why() };
        }
        if let Some(call) = self.take_call(home, request) {
            let why = "This computer didn't answer in time. Try again.";
            call.fail(ErrorView::new(ErrorKind::Other, why));
        }
    }

    /// `home`'s folder and the share that holds it, if the folder waits for
    /// `request`'s answer.
    fn folder_asked(
        &mut self,
        home: HomeId,
        request: u64,
    ) -> Option<(&mut Asked<FolderState>, &mut Option<String>)> {
        let files = self.files.homes.get_mut(&home)?;
        let folder = files.folder.as_mut()?;
        let loading = matches!(folder.state, FolderState::Loading);
        let waits = loading && folder.request == Some(request);
        waits.then_some((folder, &mut files.share))
    }

    /// `home`'s file, if it waits for `request`'s answer.
    fn file_asked(
        &mut self,
        home: HomeId,
        request: u64,
    ) -> Option<&mut Asked<FileState>> {
        let file = self.files.homes.get_mut(&home)?.file.as_mut()?;
        let loading = matches!(file.state, FileState::Loading);
        (loading && file.request == Some(request)).then_some(file)
    }

    // --- Views --- //

    /// What this device browses on `home`.
    pub fn home_files_view(&self, home: HomeId) -> HomeFilesView {
        let changes_files = self.files.takes_calls.contains(&home);
        let Some(files) = self.files.homes.get(&home) else {
            return HomeFilesView {
                changes_files,
                ..HomeFilesView::default()
            };
        };
        let folder = files.folder.as_ref().map(|folder| FolderView {
            path: folder.path.clone(),
            share: files.share.clone(),
            state: folder.state.clone(),
        });
        let file = files.file.as_ref().map(|file| FileView {
            path: file.path.clone(),
            name: helpers::name(&file.path).to_owned(),
            state: file.state.clone(),
        });
        HomeFilesView {
            folder,
            file,
            changes_files,
        }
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
        };
    }
}

impl HomeFiles {
    /// The shared folder that holds `path` on a computer, as the folder
    /// shown implies: the one that holds that folder too, or if that is the
    /// list of them, the deepest it lists that holds `path`.
    fn share_of(&self, path: &str) -> Option<String> {
        let holds = |share: &str| {
            let rest = path.strip_prefix(share);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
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
}

impl<S> Asked<S> {
    fn new(path: String, state: S) -> Self {
        Self {
            path,
            state,
            request: None,
        }
    }
}

mod helpers {
    use super::*;

    /// Why a request failed that its home never answered.
    pub(super) const UNANSWERED: &str = "This computer didn't answer. Its lexebot may be too old to show \
         files.";
    /// Why a request failed whose answer this version doesn't know.
    pub(super) const UNKNOWN: &str = "This computer answered in a way this version of lexe.bot doesn't \
         know. Update it to see this.";

    /// A call failed, as `why` says.
    pub(super) fn failed(why: String) -> ErrorView {
        ErrorView::new(ErrorKind::Other, why)
    }

    /// A call answered in a way this version doesn't know.
    pub(super) fn unknown() -> ErrorView {
        ErrorView::new(ErrorKind::Other, UNKNOWN)
    }

    /// The last part of `path`.
    pub(super) fn name(path: &str) -> &str {
        let path = path.trim_end_matches('/');
        path.rsplit('/').next().unwrap_or(path)
    }

    /// What a file read at `path` shows: its text, and for a markdown file
    /// its markdown, if it is UTF-8.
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
        let markdown = (name.ends_with(".md") || name.ends_with(".markdown"))
            .then(|| markdown::parse(&text));
        FileState::Text {
            size,
            text,
            markdown,
        }
    }
}
