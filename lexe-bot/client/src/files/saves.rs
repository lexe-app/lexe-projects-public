//! Saving a file its user edited, as `save_file` asks: one piece of an
//! upload that names its base, so that the home replaces the file only if it
//! still holds what the user began from.
//!
//! A save goes once the home's session is open and its status came, and
//! wakes a cloud home asleep, but makes it no computer. If the home says that
//! the file changed, or no answer comes, the piece may have landed all the
//! same, so the client reads the file: one that holds the saved bytes is
//! saved. One that still holds the base never got them, so they go again,
//! once.
//!
//! If no read can tell, the save fails as unsure, and the file that shows
//! remembers what it may hold by now. The next save of it then takes that for
//! its user's own text, and replaces it.
//!
//! A save goes on though its file is closed, and says so if it then fails.
//! The home doesn't watch a file while it is saved, or it would report the
//! save itself as a change.

use lexe_bot_core::{
    ids::{FileHash, HomeId, UploadId},
    session::{FileOutcome, FileWrittenOutcome, MAX_FILE_CHUNK_LEN, ToHome},
};
use lexe_crypto::rng::SysRng;

use super::{
    Ask, Call, FileSaveState, Files, HomeFiles, Refresh, ShownFile,
    helpers::{name, read_state},
};
use crate::{
    account::AccountState,
    client::Effect,
    copies::CopyKind,
    update::Update,
    view::{ErrorKind, ErrorView, HomeState},
};

/// A save under way.
pub(super) struct Save {
    /// The opening request. A machine may have answered with another
    /// spelling, which keys this save.
    asked_path: String,
    /// What the file held as its user began to edit it, and shows.
    base: FileHash,
    /// What the file was last found to hold, `base` at first: the base that
    /// the piece names.
    found: FileHash,
    /// What earlier saves from the file that shows may have left in it, as
    /// its [`ShownFile::maybe_saved`] had it as this one began.
    maybe_saved: Vec<FileHash>,
    /// What it is to hold.
    data: Vec<u8>,
    /// The SHA-256 of `data`.
    hash: FileHash,
    step: Step,
    /// It goes again if the home turns out never to have got it.
    resends: bool,
    /// The home was woken for it since its session last closed.
    woken: bool,
}

/// Where a [`Save`] is.
#[derive(Copy, Clone, Eq, PartialEq)]
enum Step {
    /// Its piece is to be sent once the home can take it.
    Unsent,
    /// Its piece awaits an answer.
    Sent,
    /// Its piece may have landed, for this doubt, so the file is to be read
    /// once the home can take it.
    Unsure(Doubt),
    /// That read awaits an answer.
    Checking(Doubt),
}

/// Why a piece that no `written` answered may have landed.
#[derive(Copy, Clone, Eq, PartialEq)]
enum Doubt {
    /// The home said that the file changed, as it also does of a piece that
    /// landed, sent again.
    Changed,
    /// The home never answered.
    Unanswered,
}

/// How the last save of the file that shows ended, unless it landed.
#[derive(Clone)]
pub(super) enum Unsaved {
    /// The file isn't the save's base.
    Changed,
    /// As this says, for the user.
    Failed(String),
    /// It may have landed all the same, as this says for the user: the home
    /// never said, and no read could tell.
    Unsure(String),
}

impl AccountState {
    // --- Intents --- //

    /// Saves `text` in the file at `path` on `home`, which shows, if it is
    /// still at version `base`. What this device can tell won't land shows
    /// so at once, and sends nothing.
    pub fn save_file(
        &mut self,
        home: HomeId,
        path: &str,
        text: String,
        base: &str,
    ) -> Result<(), ErrorView> {
        let other = |message| ErrorView::new(ErrorKind::Other, message);
        let refusal = self.files.refuses_saves(home);
        // A home that is coming without a wake may turn out to be asleep, as
        // one whose session just broke, and is then woken.
        let state = self.home_states.get(&home);
        let waking = matches!(state, Some(HomeState::Waking { .. }));
        let woken = waking || !self.is_coming(&home);
        let files = self.files.homes.get_mut(&home);
        let Some(HomeFiles {
            file: Some(file),
            saves,
            ..
        }) = files
        else {
            return Err(other("That file isn't open"));
        };
        // The editor returns FileView.path. Treating it as input again
        // could save a literal @name over a sibling named name.
        if file.asked.path != path {
            return Err(other("That file isn't open"));
        }
        let at = file.resolved();
        if saves.contains_key(&at) {
            return Err(other("This file is still being saved"));
        }

        // One that loads, or shows no text, isn't at another version.
        let Some((hash, shown)) = file.text() else {
            return Err(other("That file isn't open"));
        };
        if hash.to_string() != base {
            file.unsaved = Some(Unsaved::Changed);
            return Ok(());
        }
        let data = helpers::to_save(shown, text).into_bytes();
        let large = data.len() as u64 > MAX_FILE_CHUNK_LEN;
        let refusal = refusal.or(large.then_some(helpers::TOO_LARGE));
        file.unsaved = refusal.map(|why| Unsaved::Failed(why.to_owned()));
        if refusal.is_some() {
            return Ok(());
        }

        let save = Save {
            asked_path: file.asked_path.clone(),
            base: hash,
            found: hash,
            maybe_saved: file.maybe_saved.clone(),
            hash: FileHash::of(&data),
            data,
            step: Step::Unsent,
            resends: true,
            woken,
        };
        saves.insert(at, save);
        if self.is_online(home) {
            self.send_saves(home);
            return Ok(());
        }
        match self.cannot_come(home) {
            Some(why) => self.fail_waiting_saves(home, why),
            None => self.effects.push(Effect::Ready { home, make: false }),
        }
        Ok(())
    }

    // --- The home's state --- //

    /// `home`'s status said whether it `checks_writes`, or that it runs with
    /// `no_computer`, for the saves that wait for its session.
    pub fn saves_status(
        &mut self,
        home: HomeId,
        checks_writes: bool,
        no_computer: bool,
    ) {
        // One without its computer checks none for now, so what it said with
        // it stands for when it is next woken.
        if no_computer {
            self.files.no_computer.insert(home);
        } else {
            self.files.no_computer.remove(&home);
            match checks_writes {
                true => self.files.checks_writes.insert(home),
                false => self.files.checks_writes.remove(&home),
            };
        }
        self.send_saves(home);
    }

    /// `home`'s session ended, so no answer to its saves will come: they are
    /// checked on in the next.
    pub(super) fn saves_unanswered(&mut self, home: HomeId) {
        let Some(files) = self.files.homes.get_mut(&home) else {
            return;
        };
        for save in files.saves.values_mut() {
            save.step = match save.step {
                Step::Sent => Step::Unsure(Doubt::Unanswered),
                Step::Checking(doubt) => Step::Unsure(doubt),
                Step::Unsent | Step::Unsure(_) => continue,
            };
            save.woken = false;
        }
    }

    /// `home` shows another state: if its session won't open by itself, it
    /// is woken for the saves that wait for it, once, and else they fail.
    pub fn saves_wait(&mut self, home: HomeId) {
        if self.is_coming(&home) {
            return;
        }
        let why = self.cannot_come(home);
        let Some(files) = self.files.homes.get_mut(&home) else {
            return;
        };
        let waiting = files.saves.values_mut();
        let mut wakes = false;
        for save in waiting.filter(|save| save.step.waits()) {
            wakes |= !save.woken;
            save.woken = true;
        }
        let why = match (why, self.home_states.get(&home)) {
            (Some(why), _) => why,
            (None, _) if wakes =>
                return self.effects.push(Effect::Ready { home, make: false }),
            (None, Some(HomeState::Failed { error })) => error.message.clone(),
            (None, _) => helpers::SLEPT.to_owned(),
        };
        self.fail_waiting_saves(home, why);
    }

    /// Why `home`'s session can't open until the user acts, if it can't.
    fn cannot_come(&self, home: HomeId) -> Option<String> {
        if self.is_coming(&home) {
            None
        } else if let Err(unpaired) = self.refuse_unpaired(&home) {
            Some(unpaired.message)
        } else if !self.is_cloud(&home) {
            Some(super::helpers::OFFLINE.to_owned())
        } else if self.has_no_computer(&home) {
            Some(helpers::NO_COMPUTER.to_owned())
        } else if !self.wakes_on_ready() {
            Some(self.no_credit().message)
        } else {
            None
        }
    }

    // --- Session messages --- //

    /// Sends `home` what its saves wait to send, if its session is open and
    /// its status came.
    fn send_saves(&mut self, home: HomeId) {
        if !self.is_online(home) || self.unheard.contains_key(&home) {
            return;
        }
        let cloud = self.is_cloud(&home);
        let refusal = self.files.refuses_saves(home);
        let Some(files) = self.files.homes.get_mut(&home) else {
            return;
        };
        let mut sends = Vec::new();
        let mut refused = Vec::new();
        for (at, save) in &mut files.saves {
            let (step, piece) = match (save.step, refusal) {
                (Step::Sent | Step::Checking(_), _) => continue,
                (Step::Unsure(doubt), _) => (Step::Checking(doubt), None),
                (Step::Unsent, None) =>
                    (Step::Sent, Some((save.data.clone(), save.found))),
                (Step::Unsent, Some(why)) => {
                    refused.push((at.clone(), why));
                    continue;
                }
            };
            save.step = step;
            // Cloud interprets a leading @ or ~ as input syntax.
            let path = if cloud { &save.asked_path } else { at };
            sends.push((at.clone(), path.clone(), piece));
        }
        for (at, why) in refused {
            self.save_failed(home, &at, Unsaved::Failed(why.to_owned()));
        }
        if sends.is_empty() {
            return;
        }

        // Before the pieces, for the home not to report them.
        self.watch_files_at_once(home);
        for (at, path, piece) in sends {
            let Some((data, base)) = piece else {
                let message = |request| ToHome::ReadFile { request, path };
                self.send_call(home, message, Call::SaveCheck(at));
                continue;
            };
            let message = |request| ToHome::WriteFile {
                request,
                path,
                upload: UploadId::from_rng(&mut SysRng::new()),
                offset: 0,
                data,
                last: true,
                replace: false,
                base: Some(base),
            };
            self.send_call(home, message, Call::Save(at));
        }
    }

    /// `home` answered the piece of the save at `at` with `outcome`, at
    /// `now`.
    pub(super) fn save_answered(
        &mut self,
        home: HomeId,
        at: &str,
        outcome: FileWrittenOutcome,
        now: u64,
    ) {
        match outcome {
            FileWrittenOutcome::Written { .. } =>
                self.save_landed(home, at, now),
            FileWrittenOutcome::Changed { .. } =>
                self.check_save(home, at, Doubt::Changed),
            FileWrittenOutcome::Failed { why } =>
                self.save_failed(home, at, Unsaved::Failed(why)),
            FileWrittenOutcome::Unknown => {
                let why = super::helpers::UNKNOWN.to_owned();
                self.save_failed(home, at, Unsaved::Failed(why));
            }
        }
    }

    /// `home` never answered the piece of the save at `at`.
    pub(super) fn save_unanswered(&mut self, home: HomeId, at: &str) {
        self.check_save(home, at, Doubt::Unanswered);
    }

    /// Reads the file at `at` on `home`, to tell whether its save landed,
    /// which is in `doubt`.
    fn check_save(&mut self, home: HomeId, at: &str, doubt: Doubt) {
        let files = self.files.homes.get_mut(&home);
        if let Some(save) = files.and_then(|files| files.saves.get_mut(at)) {
            save.step = Step::Unsure(doubt);
            self.send_saves(home);
        }
    }

    /// `home` read the file at `at`, whose save may have landed, as
    /// `outcome`, at `now`.
    pub(super) fn save_checked(
        &mut self,
        home: HomeId,
        at: &str,
        outcome: FileOutcome,
        now: u64,
    ) {
        let found = match outcome {
            FileOutcome::Read { data, .. } => FileHash::of(&data),
            FileOutcome::TooLarge { .. } =>
                return self.save_failed(home, at, Unsaved::Changed),
            FileOutcome::Failed { why } =>
                return self.save_unread(home, at, why),
            FileOutcome::Unknown => {
                let why = super::helpers::UNKNOWN.to_owned();
                return self.save_unread(home, at, why);
            }
        };
        let files = self.files.homes.get_mut(&home);
        let Some(save) = files.and_then(|files| files.saves.get_mut(at)) else {
            return;
        };
        let known = found == save.base || save.maybe_saved.contains(&found);
        if found == save.hash {
            self.save_landed(home, at, now);
        } else if !known {
            self.save_failed(home, at, Unsaved::Changed);
        } else if save.resends {
            save.resends = false;
            save.found = found;
            save.step = Step::Unsent;
            self.send_saves(home);
        } else {
            let why = Unsaved::Failed(helpers::BROKE.to_owned());
            self.save_failed(home, at, why);
        }
    }

    /// The save at `at` on `home` landed, as the home said at `now`: the
    /// file shows it, unless it shows another version by now, and so does
    /// this device's copy.
    fn save_landed(&mut self, home: HomeId, at: &str, now: u64) {
        let Some(files) = self.files.homes.get_mut(&home) else {
            return;
        };
        let Some(Save {
            asked_path,
            base,
            data,
            hash,
            ..
        }) = files.saves.remove(at)
        else {
            return;
        };
        // A machine reopening the original absolute path may still
        // owe the answer that identifies it as the saved ~/ path.
        let shown = files.file.as_mut().filter(|file| {
            file.resolved() == at
                || (!file.cloud
                    && file.awaits_body()
                    && file.asked_path == asked_path)
        });
        if let Some(file) = shown {
            if file.hash == Some(base)
                || (file.page.is_some()
                    && file.asked.ask == Ask::Over
                    && file.awaits_body())
            {
                let path = file.asked.path.clone();
                let size = data.len() as u64;
                let state = read_state(&path, size, data.clone());
                file.show(path, state, now);
                file.hash = Some(hash);
            }
            // A read under way may answer with what the save replaced.
            let resend =
                matches!(file.asked.ask, Ask::Sent(_) | Ask::Changed(_));
            if let Some(page) = &mut file.page {
                page.error = None;
                if resend {
                    page.refresh = Refresh::Idle;
                } else {
                    page.finish();
                }
            }
            if resend {
                self.read_anew(home);
            }
        }
        self.cancel_refresh(home, at);
        self.keep_copy(home, CopyKind::File, at.to_owned(), hash, data, now);
        self.watch_files(home);
        self.refresh_again(home);
    }

    /// No read tells whether the save at `at` on `home` landed, as `why`
    /// says. Unless the home said that the file changed, its file may hold
    /// it by now, which the next save of it is to know.
    pub(super) fn save_unread(&mut self, home: HomeId, at: &str, why: String) {
        let files = self.files.homes.get_mut(&home);
        let Some(HomeFiles { file, saves, .. }) = files else {
            return;
        };
        let Some(save) = saves.get(at) else {
            return;
        };
        if let Step::Unsure(Doubt::Changed) | Step::Checking(Doubt::Changed) =
            save.step
        {
            return self.save_failed(home, at, Unsaved::Changed);
        }
        if let Some(file) = file
            && file.resolved() == at
            && file.hash == Some(save.base)
        {
            file.maybe_saved.push(save.hash);
        }
        self.save_failed(home, at, Unsaved::Unsure(why));
    }

    /// The save at `at` on `home` ended as `why` says, which shows on its
    /// file, or as an error once that is closed.
    pub(super) fn save_failed(&mut self, home: HomeId, at: &str, why: Unsaved) {
        let Some(files) = self.files.homes.get_mut(&home) else {
            return;
        };
        let Some(save) = files.saves.remove(at) else {
            return;
        };
        match &mut files.file {
            Some(file) if file.resolved() == at => file.unsaved = Some(why),
            _ => {
                let name = name(&save.asked_path);
                let error = match why {
                    Unsaved::Changed => format!(
                        "Couldn't save {name}: the file changed since you \
                         opened it."
                    ),
                    Unsaved::Failed(why) =>
                        format!("Couldn't save {name}. {why}"),
                    // Its own words tell the user to save again, who can't.
                    Unsaved::Unsure(_) => format!(
                        "Can't tell whether {name} was saved. Open the file \
                         to check."
                    ),
                };
                let error = ErrorView::new(ErrorKind::Other, error);
                self.once.push(Update::Error { error });
            }
        }
        self.watch_files(home);
    }

    /// Ends each save of `home`'s that waits for its session, as lexe.bot
    /// says that its computer was deleted.
    pub fn fail_saves_without_computer(&mut self, home: HomeId) {
        self.fail_waiting_saves(home, helpers::NO_COMPUTER.to_owned());
    }

    /// Ends each save of `home`'s that waits for its session, which won't
    /// open, as `why` says: one never sent fails so, and another may have
    /// landed.
    pub fn fail_waiting_saves(&mut self, home: HomeId, why: String) {
        let Some(files) = self.files.homes.get(&home) else {
            return;
        };
        let waiting = files.saves.iter();
        let waiting = waiting.filter(|(_, save)| save.step.waits());
        let waiting = waiting.map(|(at, save)| (at.clone(), save.step));
        for (at, step) in waiting.collect::<Vec<_>>() {
            match step {
                Step::Unsent =>
                    self.save_failed(home, &at, Unsaved::Failed(why.clone())),
                _ => self.save_unread(home, &at, UNSURE.to_owned()),
            }
        }
    }

    // --- Views --- //

    /// How the save of `file`, which shows of `files`, `home`'s, goes.
    pub(super) fn save_view(
        &self,
        home: HomeId,
        files: &HomeFiles,
        file: &ShownFile,
    ) -> Option<FileSaveState> {
        if files.saves.contains_key(&file.resolved()) {
            let waking = self.is_cloud(&home) && !self.is_online(home);
            return Some(FileSaveState::Saving { waking });
        }
        file.unsaved.clone().map(|unsaved| match unsaved {
            Unsaved::Changed => FileSaveState::Changed,
            Unsaved::Failed(why) | Unsaved::Unsure(why) =>
                FileSaveState::Failed { why },
        })
    }
}

impl Step {
    /// Whether it waits for the home's session, rather than for an answer.
    fn waits(self) -> bool {
        matches!(self, Self::Unsent | Self::Unsure(_))
    }
}

impl Files {
    /// Why a save to `home` fails at once, if it does, as its last status
    /// said.
    pub(super) fn refuses_saves(&self, home: HomeId) -> Option<&'static str> {
        if self.no_computer.contains(&home) {
            Some(helpers::NO_FILES)
        } else if !self.checks_writes.contains(&home) {
            Some(helpers::CANT_SAVE)
        } else {
            None
        }
    }
}

/// Why a save fails that may have landed, as its home never said.
pub(super) const UNSURE: &str = "The connection broke before this computer \
                                 said whether the file was saved. Save again \
                                 to make sure.";

mod helpers {
    /// Why a save fails on a home that can't check its base.
    pub(super) const CANT_SAVE: &str =
        "This computer needs an update before files can be edited there.";
    /// Why a save of more than a piece fails.
    pub(super) const TOO_LARGE: &str =
        "This text is too large to save here: the most is 1 MiB.";
    /// Why a save fails that its home lost twice.
    pub(super) const BROKE: &str = "The connection to this computer broke \
                                    before the file was saved. Try again.";
    /// Why a save fails whose home fell asleep again.
    pub(super) const SLEPT: &str = "This computer went to sleep before the \
                                    file was saved. Try again.";
    /// Why a save fails on a cloud home that runs without its computer, in
    /// the words that the home fails its files' other requests in.
    pub(super) const NO_FILES: &str = "Your agent has no computer, so it has \
                                       no files. Start the plan to give it \
                                       one.";
    /// Why a save fails whose home's computer was deleted.
    pub(super) const NO_COMPUTER: &str =
        "This computer was deleted, and its files with it.";

    /// `text`, which a UI made of a file that read `base`, as the file is to
    /// hold it. A web page's text field ends each line with a line feed
    /// alone, and Dart drops a byte-order mark as it decodes, so both are
    /// put back: every line ends in CRLF if every line of `base` did, and a
    /// mark that began `base` begins the file.
    pub(super) fn to_save(base: &str, text: String) -> String {
        const MARK: char = '\u{feff}';

        let crlf = base.matches("\r\n").count();
        let ends_crlf = crlf > 0
            && crlf == base.matches('\n').count()
            && crlf == base.matches('\r').count();
        let mut text = match ends_crlf {
            true => text
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .replace('\n', "\r\n"),
            false => text,
        };
        if base.starts_with(MARK) && !text.starts_with(MARK) {
            text.insert(0, MARK);
        }
        text
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        ids::WriterId,
        log::model::Model,
        session::{FileRangeOutcome, FilesOutcome},
    };
    use lexe_byte_array::ByteArray;

    use super::{helpers::to_save, *};
    use crate::{
        files::FileView,
        keys::{Device, Keys},
        view::ComputerView,
    };

    /// An account and a computer of its user's, whose session is open and
    /// which checks a save's base.
    fn with_computer() -> (AccountState, HomeId) {
        let account = Keys::from_seed_bytes([1; 32]).account;
        let device = Device::with_writer(WriterId::from_array([2; 16]));
        let mut state =
            AccountState::new(device, Model::new(*account.public_key(), 0));
        let home = HomeId::from_array([3; 16]);
        let computer = ComputerView::Absent;
        state.set_home_state(home, HomeState::Online { computer });
        state.saves_status(home, true, false);
        (state, home)
    }

    /// The request of the one message about files that `state` sent since
    /// this was last called, with that message.
    fn sent(state: &mut AccountState) -> (u64, ToHome) {
        let effects = std::mem::take(&mut state.effects);
        let sent = effects.into_iter().filter_map(|effect| match effect {
            Effect::Session { message, .. } => match message {
                ToHome::ListFiles { request, .. }
                | ToHome::ReadFile { request, .. }
                | ToHome::WriteFile { request, .. } => Some((request, message)),
                _ => None,
            },
            _ => None,
        });
        let sent = sent.collect::<Vec<_>>();
        let Ok([sent]) = <[_; 1]>::try_from(sent) else {
            panic!("Not one message");
        };
        sent
    }

    /// Opens the file at `path` on `home`, which reads `text`.
    fn open(state: &mut AccountState, home: HomeId, path: &str, text: &str) {
        state.read_file(home, path.to_owned(), 0);
        let (request, _) = sent(state);
        state.file_read(home, request, read(path, text), 0);
    }

    fn file(state: &AccountState, home: HomeId) -> FileView {
        state.home_files_view(home).file.unwrap()
    }

    /// Saves `text` over the version of `path` that shows.
    fn save(state: &mut AccountState, home: HomeId, path: &str, text: &str) {
        let base = file(state, home).version.unwrap();
        state.save_file(home, path, text.to_owned(), &base).unwrap();
    }

    fn failed(why: &str) -> Option<FileSaveState> {
        let why = why.to_owned();
        Some(FileSaveState::Failed { why })
    }

    /// On a computer, a file may be edited once a listing said that the
    /// deepest shared folder that holds it may change, whatever folder shows
    /// since.
    #[test]
    fn a_shared_folder_says_whether_its_files_are_editable() {
        let (mut state, home) = with_computer();
        open(&mut state, home, "~/code/lib/a.md", "one");
        assert!(!file(&state, home).editable);

        for (share, read_only, editable) in [
            ("", true, false),
            ("~/code", false, true),
            ("~/co", true, true),
            ("~/code/lib", true, false),
            ("~/code", false, false),
            ("~/code/lib", false, true),
        ] {
            state.list_files(home, share.to_owned(), 0);
            let (request, _) = sent(&mut state);
            let outcome = FilesOutcome::Listed {
                path: share.to_owned(),
                entries: Vec::new(),
                more: false,
                share: (!share.is_empty()).then(|| share.to_owned()),
                read_only,
                after: None,
            };
            state.files_listed(home, request, outcome, 0);
            let shown = file(&state, home).editable;
            assert_eq!(shown, editable, "{share:?} {read_only}");
        }

        state.saves_status(home, false, false);
        assert!(!file(&state, home).editable);
    }

    /// A save waits for the session of a computer that connects, and fails
    /// once the computer is offline, as one to a computer offline does at
    /// once. Neither is sent when it is back.
    #[test]
    fn a_save_fails_on_a_computer_offline() {
        let (mut state, home) = with_computer();
        open(&mut state, home, "~/a.md", "one");
        let offline = failed(
            "This computer isn't online, so its files can't be reached now.",
        );

        state.session_ended(home, 0);
        state.set_home_state(home, HomeState::Connecting);
        save(&mut state, home, "~/a.md", "two");
        let saving = Some(FileSaveState::Saving { waking: false });
        assert_eq!(file(&state, home).save, saving);
        state.set_home_state(home, HomeState::Offline);
        assert_eq!(file(&state, home).save, offline);

        save(&mut state, home, "~/a.md", "two");
        assert_eq!(file(&state, home).save, offline);
        state.effects.clear();
        let computer = ComputerView::Absent;
        state.set_home_state(home, HomeState::Online { computer });
        state.saves_status(home, true, false);
        assert!(state.effects.is_empty());
    }

    /// A save goes on though its file is closed, and shows if it is opened
    /// again. A file that shows another version by the time the save lands
    /// stays as it is.
    #[test]
    fn a_save_goes_on_without_its_file() {
        let (mut state, home) = with_computer();
        open(&mut state, home, "~/a.md", "one");
        save(&mut state, home, "~/a.md", "two");
        let (request, message) = sent(&mut state);
        assert!(matches!(message, ToHome::WriteFile { .. }));
        state.close_file(home);

        open(&mut state, home, "~/a.md", "three");
        let saving = Some(FileSaveState::Saving { waking: false });
        assert_eq!(file(&state, home).save, saving);
        let written = FileWrittenOutcome::Written { taken: 3 };
        state.file_written(home, request, written, 0);
        let shown = file(&state, home);
        assert_eq!(shown.save, None);
        let three = FileHash::of(b"three").to_string();
        assert_eq!(shown.version, Some(three));
    }

    /// A piece that its home never answers is checked on, and a file that
    /// still holds the base is sent the piece again once, and no more.
    #[test]
    fn a_lost_piece_goes_again_once() {
        let (mut state, home) = with_computer();
        open(&mut state, home, "~/a.md", "one");
        save(&mut state, home, "~/a.md", "two");
        for _ in 0..2 {
            let (request, message) = sent(&mut state);
            assert!(matches!(message, ToHome::WriteFile { .. }));
            state.files_unanswered(home, request, 0);
            let (request, message) = sent(&mut state);
            assert!(matches!(message, ToHome::ReadFile { .. }));
            // An answer to another call says nothing of it.
            let unknown = FileRangeOutcome::Unknown;
            state.file_range_read(home, request + 1, unknown, 0);
            state.file_read(home, request, read("~/a.md", "one"), 0);
        }
        assert!(state.effects.is_empty());
        let broke = "The connection to this computer broke before the file \
                     was saved. Try again.";
        assert_eq!(file(&state, home).save, failed(broke));
    }

    /// The base that the piece of a save names, which is the one message
    /// about files that `state` sent, and its request.
    fn piece(state: &mut AccountState) -> (u64, Option<FileHash>) {
        match sent(state) {
            (request, ToHome::WriteFile { base, .. }) => (request, base),
            (_, message) => panic!("Not a piece: {message:?}"),
        }
    }

    /// `home` says that the file of the save `request` changed, and then
    /// answers the read that checks on it as `outcome`.
    fn changed(
        state: &mut AccountState,
        home: HomeId,
        request: u64,
        outcome: FileOutcome,
    ) {
        let why = String::new();
        let written = FileWrittenOutcome::Changed { why };
        state.file_written(home, request, written, 0);
        let (request, message) = sent(state);
        assert!(matches!(message, ToHome::ReadFile { .. }));
        state.file_read(home, request, outcome, 0);
    }

    /// `text`, as a home reads it from the file at `path`.
    fn read(path: &str, text: &str) -> FileOutcome {
        FileOutcome::Read {
            path: path.to_owned(),
            size: text.len() as u64,
            data: text.as_bytes().to_vec(),
        }
    }

    /// Ends `home`'s session, and has it show offline.
    fn go_offline(state: &mut AccountState, home: HomeId) {
        state.session_ended(home, 0);
        state.set_home_state(home, HomeState::Connecting);
        state.set_home_state(home, HomeState::Offline);
        state.effects.clear();
    }

    fn come_online(state: &mut AccountState, home: HomeId) {
        let computer = ComputerView::Absent;
        state.set_home_state(home, HomeState::Online { computer });
        state.saves_status(home, true, false);
        state.effects.clear();
    }

    /// The errors that `state` is to show once.
    fn errors(state: &mut AccountState) -> Vec<String> {
        let once = std::mem::take(&mut state.once);
        let errors = once.into_iter().map(|update| match update {
            Update::Error { error } => error.message,
            _ => panic!("Not an error"),
        });
        errors.collect()
    }

    /// A computer goes offline once a piece went: its save may have landed,
    /// and says so. The next, still from the version that shows, replaces
    /// what the first left, and what the one after that left, in the file.
    #[test]
    fn a_save_replaces_what_unsure_ones_left() {
        let (mut state, home) = with_computer();
        open(&mut state, home, "~/a.md", "one");
        for text in ["two", "three"] {
            save(&mut state, home, "~/a.md", text);
            assert_eq!(piece(&mut state).1, Some(FileHash::of(b"one")));
            go_offline(&mut state, home);
            assert_eq!(file(&state, home).save, failed(UNSURE));
            come_online(&mut state, home);
        }

        // The first landed, and the second didn't.
        save(&mut state, home, "~/a.md", "four");
        let (request, base) = piece(&mut state);
        assert_eq!(base, Some(FileHash::of(b"one")));
        changed(&mut state, home, request, read("~/a.md", "two"));
        let (request, base) = piece(&mut state);
        assert_eq!(base, Some(FileHash::of(b"two")));
        let written = FileWrittenOutcome::Written { taken: 4 };
        state.file_written(home, request, written, 0);
        let shown = file(&state, home);
        assert_eq!(shown.save, None);
        let four = FileHash::of(b"four").to_string();
        assert_eq!(shown.version, Some(four));

        // What it shows is anew, so "two" is another's now.
        save(&mut state, home, "~/a.md", "five");
        let (request, _) = piece(&mut state);
        changed(&mut state, home, request, read("~/a.md", "two"));
        assert_eq!(file(&state, home).save, Some(FileSaveState::Changed));
    }

    /// A save that the home said is of a changed file has changed, though
    /// the home goes offline before a read tells more. The file remembers
    /// nothing of it.
    #[test]
    fn a_changed_save_stays_changed_offline() {
        let (mut state, home) = with_computer();
        open(&mut state, home, "~/a.md", "one");
        save(&mut state, home, "~/a.md", "two");
        let (request, _) = piece(&mut state);
        let why = String::new();
        let written = FileWrittenOutcome::Changed { why };
        state.file_written(home, request, written, 0);
        go_offline(&mut state, home);
        assert_eq!(file(&state, home).save, Some(FileSaveState::Changed));

        come_online(&mut state, home);
        save(&mut state, home, "~/a.md", "three");
        let (request, _) = piece(&mut state);
        changed(&mut state, home, request, read("~/a.md", "two"));
        assert_eq!(file(&state, home).save, Some(FileSaveState::Changed));
    }

    /// An answer this version doesn't know fails the save, in words for it.
    #[test]
    fn an_unknown_answer_fails_a_save() {
        let (mut state, home) = with_computer();
        open(&mut state, home, "~/a.md", "one");
        save(&mut state, home, "~/a.md", "two");
        let (request, _) = piece(&mut state);
        state.file_written(home, request, FileWrittenOutcome::Unknown, 0);
        let unknown = super::super::helpers::UNKNOWN;
        assert_eq!(file(&state, home).save, failed(unknown));
    }

    /// A save that fails once its file is closed, or another shows, says so
    /// by the file's name, and one that may have landed says that.
    #[test]
    fn a_save_of_a_closed_file_fails_with_an_error() {
        let (mut state, home) = with_computer();
        open(&mut state, home, "~/b/a.md", "one");
        save(&mut state, home, "~/b/a.md", "two");
        let (request, _) = piece(&mut state);
        state.close_file(home);
        let why = "The disk is full.".to_owned();
        let written = FileWrittenOutcome::Failed { why };
        state.file_written(home, request, written, 0);
        let full = "Couldn't save a.md. The disk is full.";
        assert_eq!(errors(&mut state), [full]);

        open(&mut state, home, "~/b/a.md", "one");
        save(&mut state, home, "~/b/a.md", "two");
        let (request, _) = piece(&mut state);
        open(&mut state, home, "~/c.md", "c");
        changed(&mut state, home, request, read("~/b/a.md", "other"));
        let changed = "Couldn't save a.md: the file changed since you opened \
                       it.";
        assert_eq!(errors(&mut state), [changed]);
        assert_eq!(file(&state, home).save, None);

        // One that shows says so itself.
        save(&mut state, home, "~/c.md", "d");
        let (request, _) = piece(&mut state);
        state.file_written(home, request, FileWrittenOutcome::Unknown, 0);
        assert!(errors(&mut state).is_empty());

        // One that may have landed doesn't say that it failed.
        open(&mut state, home, "~/b/a.md", "one");
        save(&mut state, home, "~/b/a.md", "two");
        piece(&mut state);
        state.close_file(home);
        go_offline(&mut state, home);
        let unsure = "Can't tell whether a.md was saved. Open the file to \
                      check.";
        assert_eq!(errors(&mut state), [unsure]);
    }

    /// A file that loads, or failed to, isn't open to save, rather than
    /// changed.
    #[test]
    fn a_file_that_loads_takes_no_save() {
        let (mut state, home) = with_computer();
        let base = FileHash::of(b"one").to_string();
        let refused = |state: &mut AccountState| {
            let text = "two".to_owned();
            let saved = state.save_file(home, "~/a.md", text, &base);
            assert_eq!(saved.unwrap_err().message, "That file isn't open");
            assert_eq!(file(state, home).save, None);
        };
        state.read_file(home, "~/a.md".to_owned(), 0);
        let (request, _) = sent(&mut state);
        refused(&mut state);
        let why = "No such file.".to_owned();
        state.file_read(home, request, FileOutcome::Failed { why }, 0);
        refused(&mut state);
        assert!(state.effects.is_empty());
    }

    /// A read under way as a save lands is asked for anew, and its first
    /// answer, of what the save replaced, changes nothing.
    #[test]
    fn a_save_voids_a_read_under_way() {
        let (mut state, home) = with_computer();
        open(&mut state, home, "~/a.md", "one");
        // As of a file shown from its copy, once the session opens.
        state.files.shown(home).unwrap().asked.ask = Ask::Waiting;
        state.send_files(home);
        let (first, _) = sent(&mut state);
        save(&mut state, home, "~/a.md", "two");
        let (request, _) = piece(&mut state);
        let written = FileWrittenOutcome::Written { taken: 3 };
        state.file_written(home, request, written, 0);

        let (anew, message) = sent(&mut state);
        assert!(matches!(message, ToHome::ReadFile { .. }));
        let two = Some(FileHash::of(b"two").to_string());
        state.file_read(home, first, read("~/a.md", "one"), 0);
        assert_eq!(file(&state, home).version, two);
        state.file_read(home, anew, read("~/a.md", "two"), 0);
        assert_eq!(file(&state, home).version, two);
    }

    /// The line ends and the byte-order mark that a UI drops come back, and
    /// what it keeps stays.
    #[test]
    fn keeps_line_ends_and_a_byte_order_mark() {
        for (base, text, saved) in [
            // Every line of the base ends in CRLF.
            ("a\r\nb\r\n", "a\nc\nb\n", "a\r\nc\r\nb\r\n"),
            ("a\r\nb", "a\r\nc\nd\re", "a\r\nc\r\nd\r\ne"),
            // Mixed, line feeds alone, or none.
            ("a\r\nb\nc", "a\nb\r\nd", "a\nb\r\nd"),
            ("a\r\nb\rc", "a\nd", "a\nd"),
            ("a\nb", "a\nc\n", "a\nc\n"),
            ("a", "a\nb\r\n", "a\nb\r\n"),
            ("", "a\n", "a\n"),
            // The mark, dropped and kept by the UI.
            ("\u{feff}a\n", "b\n", "\u{feff}b\n"),
            ("\u{feff}a\n", "\u{feff}b\n", "\u{feff}b\n"),
            ("\u{feff}a\r\n", "b\nc", "\u{feff}b\r\nc"),
            ("\u{feff}a", "", "\u{feff}"),
            ("a", "b", "b"),
        ] {
            let made = to_save(base, text.to_owned());
            assert_eq!(made, saved, "{base:?} {text:?}");
        }
    }
}
