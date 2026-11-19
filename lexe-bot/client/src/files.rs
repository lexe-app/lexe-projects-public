//! The files on the homes' computers, which this device browses: a folder
//! and a file per home, listed and read live through the home's session,
//! and kept in memory alone.
//!
//! A request goes to a home only while its session is open, so a listing
//! wakes no computer; one asked of a home out of reach goes once its session
//! opens. Each that is sent gets a new number, and an answer counts only if
//! it is to the latest sent for its folder or file. One unanswered for
//! [`ANSWER_WAIT`], as from a home too old to know the request, fails.

use std::{collections::BTreeMap, time::Duration};

use lexe_bot_core::{
    ids::HomeId,
    session::{FileKind as WireKind, FileOutcome, FilesOutcome, ToHome},
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::{
    account::AccountState,
    client::Effect,
    markdown::{self, MdBlock},
    view::HomeState,
};

/// How long a home has to answer: more than the 30 s it may wait for its
/// computer.
pub const ANSWER_WAIT: Duration = match cfg!(test) {
    true => Duration::from_millis(500),
    false => Duration::from_secs(45),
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
}

/// A folder on a home's computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct FolderView {
    /// As asked until the home answers, then as it resolved: relative to
    /// the agent's working directory, empty for that directory, or
    /// absolute.
    pub path: String,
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
    /// besides, which aren't shown.
    Listed {
        entries: Vec<FileEntryView>,
        more: bool,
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

// --- State --- //

/// What this device browses on each home.
#[derive(Default)]
pub(crate) struct Files {
    homes: BTreeMap<HomeId, HomeFiles>,
    /// The number of the last request sent.
    requests: u64,
}

#[derive(Default)]
struct HomeFiles {
    folder: Option<Asked<FolderState>>,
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
    // --- Intents --- //

    /// Lists the folder at `path` on `home`, in the place of the one shown.
    pub fn list_files(&mut self, home: HomeId, path: String) -> Vec<Effect> {
        let files = self.files.homes.entry(home).or_default();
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
                [session, Effect::FilesDeadline { home, request }]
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
        let Some(folder) = self.folder_asked(home, request) else {
            return;
        };
        folder.state = match outcome {
            FilesOutcome::Listed {
                path,
                entries,
                more,
            } => {
                folder.path = path;
                let entries = entries.into_iter().map(|entry| FileEntryView {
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

    /// `home` left `request` unanswered for [`ANSWER_WAIT`]: what it was
    /// for fails, if it still waits for it.
    pub fn files_unanswered(&mut self, home: HomeId, request: u64) {
        let why = || helpers::UNANSWERED.to_owned();
        if let Some(folder) = self.folder_asked(home, request) {
            folder.state = FolderState::Failed { why: why() };
        }
        if let Some(file) = self.file_asked(home, request) {
            file.state = FileState::Failed { why: why() };
        }
    }

    /// `home`'s folder, if it waits for `request`'s answer.
    fn folder_asked(
        &mut self,
        home: HomeId,
        request: u64,
    ) -> Option<&mut Asked<FolderState>> {
        let folder = self.files.homes.get_mut(&home)?.folder.as_mut()?;
        let loading = matches!(folder.state, FolderState::Loading);
        (loading && folder.request == Some(request)).then_some(folder)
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
        let Some(files) = self.files.homes.get(&home) else {
            return HomeFilesView::default();
        };
        let folder = files.folder.as_ref().map(|folder| FolderView {
            path: folder.path.clone(),
            state: folder.state.clone(),
        });
        let file = files.file.as_ref().map(|file| FileView {
            path: file.path.clone(),
            name: helpers::name(&file.path).to_owned(),
            state: file.state.clone(),
        });
        HomeFilesView { folder, file }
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
