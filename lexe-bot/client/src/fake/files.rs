//! The fake homes' files, which their sessions list, read and change a
//! moment after they are asked, as a real home's do: "Cloud"'s, a small tree
//! on its computer, with a folder that lists in parts, and a Trash; "Work
//! laptop"'s, the two folders it shares, one to read only, beneath the list
//! of them. "Cloud" watches the files it is told to, and what this device
//! keeps of them stays in memory ([`Kept`]).

use std::{borrow::Cow, ops::Range};

use lexe_bot_core::{
    ids::{CopyId, FileHash, UploadId},
    session::{
        FileAfter, FileChange, FileChangedOutcome, FileEntry, FileKind,
        FileOutcome, FileRangeOutcome, FileTrashedOutcome, FileWrittenOutcome,
        FilesOutcome, MAX_FILE_ENTRIES, MAX_FILE_LEN, ShareOutcome, TrashEntry,
        TrashListedOutcome, TrashRestoredOutcome,
    },
    text,
};

use super::*;
use crate::copies::{CopyHead, CopyJob, CopyKind, FileCache};

/// A home's files, by path from the agent's working directory or on a
/// computer from its home folder, each folder listed as well as what is in
/// it; and the uploads under way.
#[derive(Default)]
pub(super) struct Tree {
    entries: BTreeMap<String, Content>,
    /// On a computer, the folders it shares, as `<folders>` shows them,
    /// each with whether to read only; none on a cloud home.
    shares: Vec<(&'static str, bool)>,
    uploads: BTreeMap<UploadId, Upload>,
    /// The files to watch, with the hash this device has of each, or was
    /// last told of.
    watched: BTreeMap<String, FileHash>,
    /// The files that [`Scenario::FilesChange`] changed, or is about to.
    edited: BTreeSet<String>,
    /// [`Scenario::FilesFallAsleep`] put the home to sleep, or is about to.
    slept: bool,
    /// On the cloud home, what is in its Trash, by id.
    trash: BTreeMap<String, Trashed>,
}

/// What is in the Trash: what was at a path, with all a folder held.
struct Trashed {
    /// Its own name, where it was.
    name: String,
    /// The folder it was in.
    from: String,
    /// In unix seconds.
    deleted: u64,
    /// What it was, by path from it: `""` for itself.
    content: Vec<(String, Content)>,
}

/// A file of the tree, or a folder, or a link.
enum Content {
    File(Cow<'static, [u8]>),
    /// A file of `size` bytes, too many to keep, of which `make` makes any
    /// range. It grows by `growth` bytes as each range is read, as a log
    /// being written does.
    Made {
        size: u64,
        make: fn(Range<u64>) -> Vec<u8>,
        growth: u64,
    },
    Folder,
    /// A folder the agent may not open.
    Denied,
    /// A folder the agent may open, but change nothing in.
    Locked,
    /// A folder whose listing says there are more than it sends: as a home
    /// older than `after` lists one, from its start whatever is asked, and
    /// echoing none.
    Partial,
    /// A link, which a client doesn't open.
    Link,
}

impl Content {
    fn is_folder(&self) -> bool {
        matches!(
            self,
            Self::Folder | Self::Denied | Self::Locked | Self::Partial
        )
    }
}

/// An upload under way: the bytes taken so far for the file at `path`.
struct Upload {
    path: String,
    data: Vec<u8>,
}

/// A piece of an upload, as [`ToHome::WriteFile`] carries it.
struct Piece {
    upload: UploadId,
    offset: u64,
    data: Vec<u8>,
    last: bool,
    replace: bool,
    base: Option<FileHash>,
}

/// What this device keeps of the homes' files, as a platform does, though not
/// sealed.
#[derive(Default)]
pub(super) struct Kept {
    pub cache: FileCache,
    pub copies: BTreeMap<CopyId, (CopyHead, Vec<u8>)>,
}

/// What "Cloud" starts with, by path. The folders that hold these are made
/// too. Its root also holds what a person didn't put there, as a cloud
/// home's does, which a UI hides.
fn seed() -> Vec<(&'static str, Content)> {
    let text = |text: &'static str| Content::File(text.as_bytes().into());
    let bytes = |bytes: &'static [u8]| Content::File(bytes.into());
    vec![
        (".bash_history", text("ls\ncat notes/summary.md\n")),
        (".cache", Content::Folder),
        ("archive.zip", bytes(ARCHIVE)),
        ("companies/acme/brief.md", text(BRIEF)),
        ("companies/acme/log.md", text(LOG)),
        ("companies/acme/open-questions.md", text(QUESTIONS)),
        ("companies/acme/proposal.pdf", bytes(PROPOSAL)),
        ("data.csv", text(DATA)),
        ("heatmap.svg", heatmap::content()),
        ("logo.png", bytes(LOGO)),
        ("lost+found", Content::Folder),
        (
            "notes/call-notes.txt",
            text(include_str!("texts/call-notes.txt")),
        ),
        ("notes/daily", Content::Partial),
        ("notes/daily/2026-11-17.md", text(DAY)),
        ("notes/daily/2026-11-18.md", text(DAY)),
        ("notes/drafts", Content::Folder),
        (
            "notes/interview.txt",
            text(include_str!("texts/interview.txt")),
        ),
        ("notes/latest", Content::Link),
        ("notes/locked", Content::Locked),
        (
            "notes/locked/rates.txt",
            text(include_str!("texts/rates.txt")),
        ),
        ("notes/requests.txt", server_log::excerpt()),
        ("notes/summary.md", text(script::SUMMARY)),
        ("notes/windows.txt", text(include_str!("texts/windows.txt"))),
        ("private", Content::Denied),
        (
            "recording.wav",
            Content::Made {
                size: 3_481_600,
                make: recording,
                growth: 0,
            },
        ),
        ("server.log", server_log::content()),
    ]
}

/// What "Work laptop" starts with, by path from its home folder: in the two
/// folders it shares, and in one it doesn't.
fn laptop_seed() -> Vec<(&'static str, Content)> {
    let text = |text: &'static str| Content::File(text.as_bytes().into());
    vec![
        ("Documents/acme/brief.md", text(BRIEF)),
        ("Documents/data.csv", text(DATA)),
        ("Documents/terms.txt", text(include_str!("texts/terms.txt"))),
        ("Downloads/archive.zip", Content::File(ARCHIVE.into())),
        ("lexebot/notes/2026-11-18.md", text(DAY)),
        ("lexebot/todo.md", text(QUESTIONS)),
    ]
}

const BRIEF: &str = "\
# Acme Robotics

Acme builds picking robots for mid-sized warehouses. They raised a $40M
Series B in March and are expanding into Europe.

## Key people

| Name | Role | Last contact |
|---|---|---|
| Dana Whitfield | CEO | 12 November |
| Raj Patel | Head of operations | 3 November |
| Lena Brandt | Procurement | Not yet |

## What they need

- A payments provider for 9 new countries by Q2
- Payouts to contractors in local currency
- One contract, not one per country

## Next steps

1. Send Raj the pricing sheet
2. Ask Dana for an introduction to Lena
3. Draft a proposal once the open questions are answered
";

const QUESTIONS: &str = "\
# Open questions

- [ ] Which 9 countries, and in what order?
- [ ] Do contractors invoice Acme, or does Acme pay on a schedule?
- [x] Is there a budget for this year? Yes: from January.
";

const LOG: &str = "\
# Log

## 14 November

Raj replied: pricing first, then a call with procurement.

## 12 November

Intro call with Dana. Expansion is the priority for next year.
";

const IDEAS: &str = "\
# Ideas

- A newsletter for Acme's contractors
- Ask Raj about a pilot in Poland
";

const DAY: &str = "\
# Notes

Calls in the morning, then the pricing sheet for Raj.
";

const DATA: &str = "\
country,contractors,currency
Germany,42,EUR
France,31,EUR
Poland,18,PLN
Sweden,9,SEK
";

/// A logo: a 32 by 32 pixel PNG.
const LOGO: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d,
    0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0x20,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x73, 0x7a, 0x7a, 0xf4, 0x00, 0x00, 0x00,
    0x7b, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0xed, 0x97, 0xdb, 0x0d, 0x00,
    0x21, 0x08, 0x04, 0xed, 0xe4, 0x4a, 0xb4, 0x70, 0x8b, 0xb8, 0xab, 0xc0,
    0xc7, 0xc2, 0x22, 0x9b, 0x0b, 0x24, 0xfe, 0x3a, 0x23, 0x89, 0x3c, 0x5a,
    0xab, 0x00, 0xe3, 0xe9, 0xe3, 0x5d, 0x9d, 0x34, 0x70, 0x98, 0x08, 0x0a,
    0xa6, 0x8a, 0x78, 0xe1, 0x2e, 0x09, 0x16, 0xdc, 0x24, 0xc1, 0x86, 0x43,
    0x12, 0x27, 0x17, 0xcd, 0x82, 0x22, 0x61, 0x01, 0x23, 0x22, 0xe1, 0x70,
    0x97, 0x04, 0x0b, 0xbe, 0x93, 0x08, 0x7f, 0xbd, 0x29, 0x0b, 0x6c, 0x38,
    0x9c, 0x85, 0x12, 0x28, 0x01, 0x59, 0x81, 0x6b, 0xdf, 0x30, 0xbd, 0x10,
    0x49, 0x94, 0xe2, 0xf4, 0x66, 0x24, 0xd1, 0x8e, 0xd3, 0x07, 0x12, 0x89,
    0x91, 0x4c, 0x62, 0x28, 0x95, 0x18, 0xcb, 0x25, 0x16, 0x13, 0x99, 0xd5,
    0xec, 0xb7, 0xf1, 0x01, 0xb9, 0x2d, 0x2c, 0x6a, 0x9d, 0xf5, 0x60, 0x40,
    0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// The start of a zip archive, which isn't UTF-8.
const ARCHIVE: &[u8] = &[
    0x50, 0x4b, 0x03, 0x04, 0x14, 0x00, 0x00, 0x00, 0x08, 0x00, 0x8f, 0x5a,
    0x7a, 0x5b, 0xd3, 0x1c, 0x9e, 0x41,
];

/// A one-page PDF.
const PROPOSAL: &[u8] = b"\
    %PDF-1.4\n\
    1 0 obj\n\
    << /Type /Catalog /Pages 2 0 R >>\n\
    endobj\n\
    2 0 obj\n\
    << /Type /Pages /Kids [3 0 R] /Count 1 >>\n\
    endobj\n\
    3 0 obj\n\
    << /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 \
    0 R /Resources << /Font << /F1 5 0 R >> >> >>\n\
    endobj\n\
    4 0 obj\n\
    << /Length 129 >>\n\
    stream\n\
    BT /F1 24 Tf 72 700 Td (Proposal for Acme Robotics) Tj /F1 12 Tf \
    0 -36 Td (Payouts to contractors in 9 countries, from Q2.) Tj ET\n\
    endstream\n\
    endobj\n\
    5 0 obj\n\
    << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\n\
    endobj\n\
    xref\n\
    0 6\n\
    0000000000 65535 f \n\
    0000000009 00000 n \n\
    0000000058 00000 n \n\
    0000000115 00000 n \n\
    0000000241 00000 n \n\
    0000000421 00000 n \n\
    trailer\n\
    << /Size 6 /Root 1 0 R >>\n\
    startxref\n\
    491\n\
    %%EOF\n";

/// The bytes from `range` of "recording.wav", which only a download reads.
fn recording(range: Range<u64>) -> Vec<u8> {
    range.map(|at| (at % 251) as u8).collect()
}

/// "heatmap.svg": a grid of coloured cells, larger than a `file` message
/// carries. Each cell is a line of the same length, so that any range of
/// the picture is made alone.
mod heatmap {
    use super::*;

    const HEAD: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" \
                        viewBox=\"0 0 2000 1280\">\n";
    const TAIL: &str = "</svg>\n";
    const COLUMNS: u64 = 250;
    const ROWS: u64 = 160;
    /// A cell's line, as [`cell`] makes it.
    pub(super) const CELL_LEN: u64 = 62;

    pub(super) fn content() -> Content {
        let size = (HEAD.len() + TAIL.len()) as u64 + COLUMNS * ROWS * CELL_LEN;
        Content::Made {
            size,
            make,
            growth: 0,
        }
    }

    fn make(range: Range<u64>) -> Vec<u8> {
        let cells = COLUMNS * ROWS;
        let head = HEAD.len() as u64;
        let line = |n: u64| match n {
            0 => HEAD.to_owned(),
            n if n <= cells => cell(n - 1),
            _ => TAIL.to_owned(),
        };
        // The lines that hold `range`: the head is line 0, each cell's
        // follows, then the tail's.
        let line_of = |at: u64| match at.checked_sub(head) {
            None => 0,
            Some(at) => (at / CELL_LEN + 1).min(cells + 1),
        };
        let start_of = |n: u64| match n {
            0 => 0,
            n => head + (n - 1) * CELL_LEN,
        };
        let first = line_of(range.start);
        let mut made = Vec::new();
        for n in first..=line_of(range.end.saturating_sub(1)) {
            made.extend_from_slice(line(n).as_bytes());
        }
        let skip = (range.start - start_of(first)) as usize;
        let take = (range.end - range.start) as usize;
        made.into_iter().skip(skip).take(take).collect()
    }

    /// Cell `n`'s line: a square coloured by where it is.
    pub(super) fn cell(n: u64) -> String {
        let (column, row) = (n % COLUMNS, n / COLUMNS);
        let x = column as f64 / COLUMNS as f64 * 6.0;
        let y = row as f64 / ROWS as f64 * 4.0;
        let heat = ((x.sin() + y.cos() + 2.0) / 4.0 * 255.0) as u8;
        let (red, blue) = (heat, 255 - heat);
        let (x, y) = (column * 8, row * 8);
        format!(
            "<rect x=\"{x:04}\" y=\"{y:04}\" width=\"8\" height=\"8\" \
             fill=\"#{red:02x}40{blue:02x}\"/>\n"
        )
    }
}

/// "server.log": a log larger than a `file` message carries, which a
/// server writes to as it is read.
mod server_log {
    use super::*;

    /// A line of the log, as [`line()`] makes it.
    pub(super) const LINE_LEN: u64 = 40;

    pub(super) fn content() -> Content {
        Content::Made {
            size: 60_000 * LINE_LEN,
            make,
            growth: 100 * LINE_LEN,
        }
    }

    /// "requests.txt": the first 768 KiB of its lines, which a save carries,
    /// though they are more than a web page's editor takes.
    pub(super) fn excerpt() -> Content {
        Content::Made {
            size: 768 * 1024 / LINE_LEN * LINE_LEN,
            make,
            growth: 0,
        }
    }

    fn make(range: Range<u64>) -> Vec<u8> {
        let first = range.start / LINE_LEN;
        let last = range.end.div_ceil(LINE_LEN);
        let made = (first..last).flat_map(|n| line(n).into_bytes());
        let skip = (range.start - first * LINE_LEN) as usize;
        let take = (range.end - range.start) as usize;
        made.skip(skip).take(take).collect()
    }

    /// Line `n`: a request, a second after the one before.
    pub(super) fn line(n: u64) -> String {
        let (hours, minutes, seconds) = (n / 3600 % 24, n / 60 % 60, n % 60);
        let status = if n.is_multiple_of(17) { 404 } else { 200 };
        format!(
            "{hours:02}:{minutes:02}:{seconds:02} GET /api/items/{:05} {status} \
             {:03}ms\n",
            n % 100_000,
            n % 997,
        )
    }
}

/// Whether `message` is about a home's files.
pub(super) fn is_for(message: &ToHome) -> bool {
    matches!(
        message,
        ToHome::ListFiles { .. }
            | ToHome::ShareFile { .. }
            | ToHome::ReadFile { .. }
            | ToHome::ReadFileRange { .. }
            | ToHome::WatchFiles { .. }
            | ToHome::WriteFile { .. }
            | ToHome::WriteCancel { .. }
            | ToHome::MakeFolder { .. }
            | ToHome::RenameFile { .. }
            | ToHome::RemoveFile { .. }
            | ToHome::TrashFile { .. }
            | ToHome::ListTrash { .. }
            | ToHome::RestoreTrash { .. }
            | ToHome::DeleteTrash { .. }
    )
}

impl Ctx {
    /// How long after a file is opened [`Scenario::FilesChange`] changes it.
    const EDITED_AFTER: Duration = Duration::from_secs(4);
    /// How long a home takes to answer a save: long enough to see that it
    /// saves.
    pub(super) const SAVED_AFTER: Duration = Duration::from_millis(800);
    /// How long after a file is opened the cloud home falls asleep in
    /// [`Scenario::FilesFallAsleep`].
    const ASLEEP_AFTER: Duration = Duration::from_secs(8);

    /// Answers `message`, a request of this device's session with `home` for
    /// its files, a moment later, and a save a longer one. A cancelled upload
    /// is gone at once.
    pub(super) fn answer_files(&self, home: HomeId, message: ToHome) {
        let ctx = self.clone();
        let latency = match &message {
            ToHome::WriteCancel { .. } => None,
            ToHome::WriteFile { base: Some(_), .. }
            | ToHome::ShareFile { .. } => Some(Self::SAVED_AFTER),
            _ => Some(Self::LATENCY),
        };
        let opens = matches!(message, ToHome::ReadFile { .. });
        self.platform.spawn(Box::pin(async move {
            if let Some(latency) = latency {
                ctx.platform.sleep(latency).await;
            }
            {
                let now = ctx.platform.now_ms() / 1000;
                let mut world = ctx.lock();
                if !world.home(home).session {
                    return;
                }
                let answer = match message {
                    ToHome::ShareFile { request, path } => {
                        let outcome = ctx.share_file(&mut world, home, &path);
                        Some(ToClient::ShareFinished { request, outcome })
                    }
                    _ => world.home(home).files.answer(message, now),
                };
                if let Some(answer) = answer {
                    ctx.send(&mut world, home, answer);
                }
                ctx.report_changes(&mut world, home);
            }
            match ctx.scenario {
                Scenario::FilesChange => ctx.edit_watched(home).await,
                Scenario::FilesFallAsleep if opens =>
                    ctx.fall_asleep(home).await,
                _ => (),
            }
        }));
    }

    fn share_file(
        &self,
        world: &mut World,
        home: HomeId,
        path: &str,
    ) -> ShareOutcome {
        let path = resolve(path);
        // The server log changes during the read.
        if path == "server.log" || world.home(home).files.size(&path).is_err() {
            let why = "The copy was not shared. The file could not be read.";
            return ShareOutcome::Failed {
                why: why.to_owned(),
            };
        }
        let now = self.platform.now_ms();
        let copy = shares::record(home, name(&path), now, None);
        let id = copy.id.clone();
        self.write_locked(world, home.into(), Body::Share(copy));
        ShareOutcome::Done { id }
    }

    /// Says which of the files that `home` watches changed.
    fn report_changes(&self, world: &mut World, home: HomeId) {
        for report in world.home(home).files.changes() {
            self.send(world, home, report);
        }
    }

    /// Changes each file that `home` was just told to watch, a while later.
    async fn edit_watched(&self, home: HomeId) {
        let paths = self.lock().home(home).files.take_unedited();
        if paths.is_empty() {
            return;
        }
        self.platform.sleep(Self::EDITED_AFTER).await;
        let mut world = self.lock();
        for path in paths {
            world.home(home).files.edit(path);
        }
        self.report_changes(&mut world, home);
    }

    /// Puts `home`, a cloud home, to sleep a while later, the first time:
    /// its session ends, and it shows asleep until it is woken.
    async fn fall_asleep(&self, home: HomeId) {
        {
            let mut world = self.lock();
            let fake = world.home(home);
            if fake.kind != HomeKind::Cloud || fake.files.slept {
                return;
            }
            fake.files.slept = true;
        }
        self.platform.sleep(Self::ASLEEP_AFTER).await;
        {
            let mut world = self.lock();
            let fake = world.home(home);
            fake.awake = false;
            fake.session = false;
            fake.computer = ComputerState::Absent;
        }
        // The world is let go first, as a save under way wakes the home,
        // which takes it.
        let now = self.platform.now_ms();
        if let Some(client) = self.client.upgrade() {
            client.update_account(|account| {
                account.state.session_ended(home, now);
                account.state.set_home_state(home, HomeState::Asleep);
            });
        }
    }

    /// Does `job` at once, as the remote backend does in a task.
    pub(super) fn do_copy_job(&self, job: CopyJob) {
        let mut kept = self.kept();
        match job {
            CopyJob::Keep(copies) =>
                for (id, head, body) in copies {
                    let last = kept.copies.remove(&id);
                    let body = body.or(last.map(|(_, body)| body));
                    let copy = (head, body.unwrap_or_default());
                    kept.copies.insert(id, copy);
                },
            CopyJob::Remove(ids) =>
                kept.copies.retain(|id, _| !ids.contains(id)),
            CopyJob::Load(id, generation) => {
                let body = kept.copies.get(&id).map(|(_, body)| body.clone());
                drop(kept);
                if let Some(client) = self.client.upgrade() {
                    client.update_account(|account| {
                        account.state.copy_loaded(id, generation, body);
                    });
                }
            }
        }
    }
}

impl Kept {
    /// The copies, as the account's state has them.
    pub(super) fn state(&self) -> Copies {
        let copies = self.copies.iter();
        let heads = copies.map(|(id, (head, _))| (*id, head.clone()));
        Copies::new(self.cache, heads.collect()).0
    }
}

impl World {
    /// What this device keeps at `now`, having opened a few of "Cloud"'s
    /// folders and files 3 hours ago.
    pub(super) fn files_opened(&mut self, now: u64) -> Kept {
        let cloud = self.homes.values_mut().find(|h| h.kind == HomeKind::Cloud);
        let cloud = cloud.expect("Seeded");
        let folders = ["", "companies", "companies/acme", "notes"];
        let folders = folders.map(|path| (CopyKind::Folder, path));
        let files =
            ["companies/acme/brief.md", "heatmap.svg", "notes/summary.md"];
        let files = files.map(|path| (CopyKind::File, path));
        let mut kept = Kept::default();
        for (kind, path) in folders.into_iter().chain(files) {
            let data = match kind {
                CopyKind::Folder =>
                    serde_json::to_vec(&cloud.files.list(path, None)).ok(),
                CopyKind::File => cloud.files.bytes(path),
            };
            let data = data.expect("Seeded");
            let at = now - 3 * 60 * 60 * 1000;
            let head = CopyHead {
                home: cloud.id,
                kind,
                path: path.to_owned(),
                hash: FileHash::of(&data),
                size: data.len() as u64,
                matched_at: at,
                opened_at: at,
            };
            let id = CopyId::from_rng(&mut SysRng::new());
            kept.copies.insert(id, (head, data));
        }
        kept
    }
}

impl Tree {
    /// "Cloud"'s files as it starts, and the folders that hold them.
    pub(super) fn cloud() -> Self {
        let mut tree = Self::seeded(seed());
        tree.seed_archive();
        tree
    }

    /// `archive`, a folder of more than a listing holds: a folder for each
    /// of three years, and 1,234 scans.
    fn seed_archive(&mut self) {
        let entries = &mut self.entries;
        entries.insert("archive".to_owned(), Content::Folder);
        for year in 2023..=2025 {
            entries.insert(format!("archive/{year}"), Content::Folder);
        }
        for n in 1..=1234 {
            let scan = Content::File(PROPOSAL.into());
            entries.insert(format!("archive/scan-{n:04}.pdf"), scan);
        }
    }

    /// Puts what "Cloud"'s Trash starts with in it, trashed before `now`,
    /// in unix seconds: a file a few hours ago, and a folder days ago.
    pub(super) fn seed_trash(&mut self, now: u64) {
        let text = |text: &'static str| Content::File(text.as_bytes().into());
        let trashed = [
            (
                "ideas.md",
                "notes",
                3 * 60 * 60,
                vec![(String::new(), text(IDEAS))],
            ),
            (
                "drafts-2025",
                "",
                9 * 24 * 60 * 60,
                vec![
                    (String::new(), Content::Folder),
                    ("/pitch.md".to_owned(), text(QUESTIONS)),
                ],
            ),
        ];
        for (name, from, ago, content) in trashed {
            let trashed = Trashed {
                name: name.to_owned(),
                from: from.to_owned(),
                deleted: now.saturating_sub(ago),
                content,
            };
            self.trash.insert(name.to_owned(), trashed);
        }
    }

    /// "Work laptop"'s files as it starts: its own folder, which it shares
    /// to change, and `~/Documents`, which it shares to read only.
    pub(super) fn laptop() -> Self {
        let shares = vec![("~/lexebot", false), ("~/Documents", true)];
        Self {
            shares,
            ..Self::seeded(laptop_seed())
        }
    }

    /// A tree of `seed`, and the folders that hold it.
    fn seeded(seed: Vec<(&'static str, Content)>) -> Self {
        let mut tree = Self::default();
        for (path, content) in seed {
            tree.put(path, content);
        }
        tree
    }

    /// Writes `data` to the file at `path`, as the agent's tools do.
    pub(super) fn write_file(&mut self, path: &str, data: Vec<u8>) {
        self.put(&resolve(path), Content::File(data.into()));
    }

    /// Puts `content` at `path`, a resolved one, and makes the folders that
    /// hold it.
    fn put(&mut self, path: &str, content: Content) {
        let mut folder = parent(path);
        while !folder.is_empty() {
            let entry = self.entries.entry(folder.to_owned());
            entry.or_insert(Content::Folder);
            folder = parent(folder);
        }
        self.entries.insert(path.to_owned(), content);
    }

    /// The render-cost scenes' files, in `render-cost`: `lines.txt` and
    /// `one-line.txt`, each as large as a client reads, in lines and in one;
    /// and `many`, a folder of 1,000 files.
    pub(super) fn render_cost(&mut self) {
        let len = MAX_FILE_LEN as usize;
        let mut lines = String::with_capacity(len + 100);
        for n in 0.. {
            if lines.len() >= len {
                break;
            }
            lines.push_str(&server_log::line(n));
        }
        lines.truncate(len);
        const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
        let line = (0..len).map(|i| CHARS[i % CHARS.len()]).collect();
        let file = |data: Vec<u8>| Content::File(Cow::Owned(data));
        let entries = &mut self.entries;
        entries.insert("render-cost".to_owned(), Content::Folder);
        entries.insert("render-cost/lines.txt".to_owned(), file(lines.into()));
        entries.insert("render-cost/one-line.txt".to_owned(), file(line));
        entries.insert("render-cost/many".to_owned(), Content::Folder);
        for i in 1..=1_000 {
            let path = format!("render-cost/many/file-{i:04}.txt");
            entries.insert(path, file(b"a\n".to_vec()));
        }
    }

    /// The answer to `message`, a home's, at `now`, in unix seconds.
    fn answer(&mut self, message: ToHome, now: u64) -> Option<ToClient> {
        let answer = match message {
            ToHome::ListFiles {
                request,
                path,
                after,
            } => ToClient::Files {
                request,
                outcome: self.list(&path, after),
            },
            ToHome::ReadFile { request, path } => ToClient::File {
                request,
                outcome: self.read(&path),
            },
            ToHome::ReadFileRange {
                request,
                path,
                offset,
                len,
                refresh: _,
            } => ToClient::FileRange {
                request,
                outcome: self
                    .read_range(&path, offset, len)
                    .unwrap_or_else(|why| FileRangeOutcome::Failed { why }),
            },
            ToHome::WatchFiles { files } => {
                let files = files.into_iter();
                let files = files.map(|file| (file.path, file.hash));
                self.watched = files.collect();
                return None;
            }
            ToHome::WriteCancel { upload } => {
                self.uploads.remove(&upload);
                return None;
            }
            ToHome::WriteFile {
                request,
                path,
                upload,
                offset,
                data,
                last,
                replace,
                base,
            } => ToClient::FileWritten {
                request,
                outcome: {
                    let piece = Piece {
                        upload,
                        offset,
                        data,
                        last,
                        replace,
                        base,
                    };
                    let written = self.write(&path, piece);
                    let written = written.unwrap_or_else(|why| {
                        FileWrittenOutcome::Failed { why }
                    });
                    if !matches!(written, FileWrittenOutcome::Written { .. }) {
                        self.uploads.remove(&upload);
                    }
                    written
                },
            },
            ToHome::MakeFolder { request, path } => ToClient::FileChanged {
                request,
                outcome: changed(self.make_folder(&path)),
            },
            ToHome::RenameFile { request, from, to } => ToClient::FileChanged {
                request,
                outcome: changed(self.rename(&from, &to)),
            },
            ToHome::RemoveFile {
                request,
                path,
                recursive,
            } => ToClient::FileChanged {
                request,
                outcome: changed(self.remove(&path, recursive)),
            },
            ToHome::TrashFile { request, path } => ToClient::FileTrashed {
                request,
                outcome: match self.trash(&path, now) {
                    Ok(entry) => FileTrashedOutcome::Done { entry },
                    Err(why) => FileTrashedOutcome::Failed { why },
                },
            },
            ToHome::ListTrash { request } => ToClient::TrashListed {
                request,
                outcome: match self.trash_entries() {
                    Ok(entries) => TrashListedOutcome::Listed { entries },
                    Err(why) => TrashListedOutcome::Failed { why },
                },
            },
            ToHome::RestoreTrash { request, id } => ToClient::TrashRestored {
                request,
                outcome: match self.restore(&id) {
                    Ok(path) => TrashRestoredOutcome::Done { path },
                    Err(why) => TrashRestoredOutcome::Failed { why },
                },
            },
            ToHome::DeleteTrash { request, id } => ToClient::FileChanged {
                request,
                outcome: changed(self.delete_trash(id.as_deref())),
            },
            _ => return None,
        };
        Some(answer)
    }

    /// What to say of the files watched that aren't as this device has them,
    /// each once.
    fn changes(&mut self) -> Vec<ToClient> {
        let mut changes = Vec::new();
        let mut watched = std::mem::take(&mut self.watched);
        watched.retain(|path, hash| {
            let data = self.bytes(path);
            let found = data.map(|data| FileHash::of(&data));
            let change = match found {
                None => FileChange::Gone,
                Some(found) if found == *hash => return true,
                Some(found) => {
                    *hash = found;
                    FileChange::Changed
                }
            };
            let path = path.clone();
            changes.push(ToClient::FileDiffers { path, change });
            found.is_some()
        });
        self.watched = watched;
        changes
    }

    /// Takes the files watched that [`Scenario::FilesChange`] is still to
    /// change.
    fn take_unedited(&mut self) -> Vec<String> {
        let watched = self.watched.keys();
        let paths = watched.filter(|path| !self.edited.contains(*path));
        let paths = paths.cloned().collect::<Vec<_>>();
        self.edited.extend(paths.iter().cloned());
        paths
    }

    /// Changes the file at `path`, as [`Scenario::FilesChange`] says.
    fn edit(&mut self, path: String) {
        if path == "data.csv" {
            self.entries.remove(&path);
        } else if let Some(mut data) = self.bytes(&path) {
            data.extend(b"\nAdded after you opened this file.\n");
            self.entries.insert(path, Content::File(data.into()));
        }
    }

    /// The bytes of the file at `path`, if there is one.
    fn bytes(&self, path: &str) -> Option<Vec<u8>> {
        match self.entries.get(&resolve(path))? {
            Content::File(data) => Some(data.to_vec()),
            Content::Made { size, make, .. } => Some(make(0..*size)),
            _ => None,
        }
    }

    /// The part of the folder at `path` from just after `after`, as a home
    /// lists it: folders first, then by name, at most as many as a message
    /// lists. On a computer, `""` is the list of the folders it shares.
    fn list(&self, path: &str, after: Option<FileAfter>) -> FilesOutcome {
        if path.is_empty() && !self.shares.is_empty() {
            return self.shared_list();
        }
        let failed = |why: &str| FilesOutcome::Failed {
            why: why.to_owned(),
        };
        let (share, read_only) = match self.share(path) {
            Ok(Some((share, read_only))) => (Some(share.to_owned()), read_only),
            Ok(None) => (None, false),
            Err(why) => return failed(&why),
        };
        let path = resolve(path);
        match self.entries.get(&path) {
            Some(Content::Denied) =>
                return failed(
                    "This computer doesn't give lexe.bot permission to open \
                     this folder.",
                ),
            _ if !self.is_folder(&path) =>
                return failed("This folder doesn't exist."),
            _ => (),
        }
        let mut entries = self
            .children(&path)
            .map(|(name, content)| {
                let (kind, size) = match content {
                    Content::File(data) =>
                        (FileKind::File, Some(data.len() as u64)),
                    Content::Made { size, .. } => (FileKind::File, Some(*size)),
                    Content::Link => (FileKind::Other, None),
                    Content::Folder
                    | Content::Denied
                    | Content::Locked
                    | Content::Partial => (FileKind::Dir, None),
                };
                let name = name.to_owned();
                FileEntry { name, kind, size }
            })
            .collect::<Vec<_>>();
        let key = |e: &FileEntry| sort_key(e.kind == FileKind::Dir, &e.name);
        entries.sort_by_cached_key(key);
        let (entries, more, after) = match self.entries.get(&path) {
            Some(Content::Partial) => (entries, true, None),
            _ => {
                let start = after.as_ref().map_or(0, |after| {
                    let after = sort_key(after.dir, &after.name);
                    entries.partition_point(|e| key(e) <= after)
                });
                let more = entries.len() - start > MAX_FILE_ENTRIES;
                let part = entries.into_iter().skip(start);
                (part.take(MAX_FILE_ENTRIES).collect(), more, after)
            }
        };
        FilesOutcome::Listed {
            path: self.shown(path),
            entries,
            more,
            share,
            read_only,
            after,
        }
    }

    /// The list of the folders a computer shares, which can't change.
    fn shared_list(&self) -> FilesOutcome {
        let entries = self.shares.iter().map(|(share, _)| FileEntry {
            name: (*share).to_owned(),
            kind: FileKind::Dir,
            size: None,
        });
        FilesOutcome::Listed {
            path: String::new(),
            entries: entries.collect(),
            more: false,
            share: None,
            read_only: true,
            after: None,
        }
    }

    /// The file at `path`, if a `file` message carries it.
    fn read(&mut self, path: &str) -> FileOutcome {
        if let Err(why) = self.share(path) {
            return FileOutcome::Failed { why };
        }
        let resolved = resolve(path);
        let size = match self.size(&resolved) {
            Ok(size) => size,
            Err(why) => return FileOutcome::Failed { why },
        };
        if size > MAX_FILE_LEN {
            let limit = MAX_FILE_LEN;
            return FileOutcome::TooLarge { size, limit };
        }
        match self.read_range(path, 0, size) {
            Ok(FileRangeOutcome::Read { size, data, .. }) =>
                FileOutcome::Read {
                    path: self.shown(resolved),
                    size,
                    data,
                },
            _ => FileOutcome::Failed {
                why: "Couldn't read this file.".to_owned(),
            },
        }
    }

    /// Up to `len` bytes from `offset` of the file at `path`.
    fn read_range(
        &mut self,
        path: &str,
        offset: u64,
        len: u64,
    ) -> Result<FileRangeOutcome, String> {
        self.share(path)?;
        let path = resolve(path);
        let size = self.size(&path)?;
        let range = offset.min(size)..offset.saturating_add(len).min(size);
        let data = match self.entries.get_mut(&path) {
            Some(Content::File(data)) =>
                data[range.start as usize..range.end as usize].to_vec(),
            Some(Content::Made { size, make, growth }) => {
                let data = make(range);
                *size += *growth;
                data
            }
            _ => unreachable!("`size` found a file"),
        };
        Ok(FileRangeOutcome::Read { offset, size, data })
    }

    /// Takes `piece` of the upload of the file at `path`, as
    /// [`ToHome::WriteFile`] says.
    fn write(
        &mut self,
        path: &str,
        piece: Piece,
    ) -> Result<FileWrittenOutcome, String> {
        let Piece {
            upload,
            offset,
            data,
            last,
            replace,
            base,
        } = piece;
        self.check_shared(path, false)?;
        let path = resolve(path);
        if base.is_some() {
            if !self.is_folder(parent(&path)) {
                return Ok(file_changed());
            }
            self.check_unlocked(parent(&path))?;
        }
        // The check of the base, at the last piece, is a save's own.
        if offset == 0 && base.is_none() {
            self.check_new(&path, replace)?;
        }
        if offset == 0 {
            self.uploads.insert(
                upload,
                Upload {
                    path: path.clone(),
                    data: Vec::new(),
                },
            );
        }
        let taken = match self.uploads.get_mut(&upload) {
            Some(taken)
                if taken.path == path && taken.data.len() as u64 == offset =>
                taken,
            _ => return Err("This upload broke off. Try again.".to_owned()),
        };
        taken.data.extend(data);
        let taken = taken.data.len() as u64;
        if last {
            match base {
                Some(base) if !self.is_base(&path, base)? =>
                    return Ok(file_changed()),
                Some(_) => (),
                None => self.check_new(&path, replace)?,
            }
            let upload = self.uploads.remove(&upload).expect("Just found");
            self.entries.insert(path, Content::File(upload.data.into()));
        }
        Ok(FileWrittenOutcome::Written { taken })
    }

    /// Whether the file at `path` is still `base`; fails if no read gives it
    /// whole.
    fn is_base(&self, path: &str, base: FileHash) -> Result<bool, String> {
        if matches!(self.entries.get(path), Some(Content::Link)) {
            return Err(LINK.to_owned());
        }
        if !self.entries.contains_key(path) {
            return Ok(false);
        }
        if self.size(path)? > MAX_FILE_LEN {
            return Err("This file is too large to save here.".to_owned());
        }
        let data = self.bytes(path);
        Ok(data.is_some_and(|data| FileHash::of(&data) == base))
    }

    /// Makes a folder at `path`.
    fn make_folder(&mut self, path: &str) -> Result<(), String> {
        self.check_shared(path, false)?;
        let path = resolve(path);
        self.check_new(&path, false)?;
        self.entries.insert(path, Content::Folder);
        Ok(())
    }

    /// Renames what is at `from` to `to`, with all a folder holds.
    fn rename(&mut self, from: &str, to: &str) -> Result<(), String> {
        self.check_shared(from, true)?;
        self.check_shared(to, false)?;
        let (from, to) = (resolve(from), resolve(to));
        self.check_changeable(&from)?;
        if to == from || to.starts_with(&format!("{from}/")) {
            return Err("A folder can't go inside itself.".to_owned());
        }
        self.check_new(&to, false)?;
        let moved = self.take(&from);
        for (path, content) in moved {
            let path = format!("{to}{}", &path[from.len()..]);
            self.entries.insert(path, content);
        }
        Ok(())
    }

    /// Removes what is at `path`: a folder only if empty, unless
    /// `recursive`.
    fn remove(&mut self, path: &str, recursive: bool) -> Result<(), String> {
        self.check_shared(path, true)?;
        let path = resolve(path);
        self.check_changeable(&path)?;
        if !recursive && self.children(&path).next().is_some() {
            return Err("This folder isn't empty.".to_owned());
        }
        self.take(&path);
        Ok(())
    }

    /// Moves what is at `path` to the Trash at `now`, in unix seconds, as
    /// a cloud home does: only what is in its home folder.
    fn trash(&mut self, path: &str, now: u64) -> Result<TrashEntry, String> {
        self.check_trash()?;
        let path = resolve(path);
        if path.is_empty() {
            return Err("The home folder can't be changed.".to_owned());
        }
        if path.starts_with('/') || path.split('/').any(|part| part == "..") {
            let why = "Only what is in the home folder goes to the Trash.";
            return Err(why.to_owned());
        }
        self.check_changeable(&path)?;
        let name = name(&path).to_owned();
        let id = (1..)
            .map(|n| text::trash_id(&name, n))
            .find(|id| !self.trash.contains_key(id))
            .expect("Some id is free");
        let taken = self.take(&path).into_iter();
        let content =
            taken.map(|(at, content)| (at[path.len()..].to_owned(), content));
        let trashed = Trashed {
            name,
            from: parent(&path).to_owned(),
            deleted: now,
            content: content.collect(),
        };
        let entry = trashed.entry(id.clone());
        self.trash.insert(id, trashed);
        Ok(entry)
    }

    /// What is in the Trash, newest first.
    fn trash_entries(&self) -> Result<Vec<TrashEntry>, String> {
        self.check_trash()?;
        let trash = self.trash.iter();
        let mut entries = trash
            .map(|(id, trashed)| trashed.entry(id.clone()))
            .collect::<Vec<_>>();
        entries.sort_by(|a, b| {
            b.deleted.cmp(&a.deleted).then_with(|| a.id.cmp(&b.id))
        });
        Ok(entries)
    }

    /// Puts entry `id` of the Trash back where it was, making its folder
    /// again if gone, and under a free name if its own is taken there.
    fn restore(&mut self, id: &str) -> Result<String, String> {
        self.check_trash()?;
        let trashed = self
            .trash
            .remove(id)
            .ok_or_else(|| NOT_IN_TRASH.to_owned())?;
        let from = trashed.from.as_str();
        let mut folder = String::new();
        for part in from.split('/').filter(|part| !part.is_empty()) {
            folder = join(&folder, part);
            self.entries
                .entry(folder.clone())
                .or_insert(Content::Folder);
        }
        let taken = self.children(from).map(|(name, _)| name);
        let taken = taken.collect::<Vec<_>>();
        let name = match trashed.is_folder() {
            true => text::free_name(&trashed.name, &taken),
            false => text::free_file_name(&trashed.name, &taken),
        };
        let to = join(from, &name);
        for (rest, content) in trashed.content {
            self.entries.insert(format!("{to}{rest}"), content);
        }
        Ok(to)
    }

    /// Deletes entry `id` of the Trash for good, or with no `id`, all that
    /// is in it.
    fn delete_trash(&mut self, id: Option<&str>) -> Result<(), String> {
        self.check_trash()?;
        match id {
            Some(id) => match self.trash.remove(id) {
                Some(_) => Ok(()),
                None => Err(NOT_IN_TRASH.to_owned()),
            },
            None => {
                self.trash.clear();
                Ok(())
            }
        }
    }

    /// Fails unless the home has a Trash: a cloud home.
    fn check_trash(&self) -> Result<(), String> {
        match self.shares.is_empty() {
            true => Ok(()),
            false => Err("This computer has no Trash.".to_owned()),
        }
    }

    /// Takes what is at `path` out of the tree, with all a folder holds.
    fn take(&mut self, path: &str) -> Vec<(String, Content)> {
        let under = format!("{path}/");
        self.entries
            .extract_if(.., |at, _| at == path || at.starts_with(&under))
            .collect()
    }

    /// On a computer, the folder it shares that holds `path` and whether to
    /// read only, or why `path` is refused; `None` on a cloud home.
    fn share(
        &self,
        path: &str,
    ) -> Result<Option<(&'static str, bool)>, String> {
        if self.shares.is_empty() {
            return Ok(None);
        }
        let resolved = resolve(path);
        let holds = |share: &str| {
            let share = resolve(share);
            resolved == share || resolved.starts_with(&format!("{share}/"))
        };
        let share = self.shares.iter().find(|(share, _)| holds(share));
        match share {
            Some(share) if path.starts_with(['~', '/']) => Ok(Some(*share)),
            _ =>
                Err(format!("{path} is not in a folder this computer shares.")),
        }
    }

    /// Fails unless what is at `path` may change, and if `moves`, be
    /// renamed or removed: on a computer, in a folder it shares to change,
    /// and not that folder itself.
    fn check_shared(&self, path: &str, moves: bool) -> Result<(), String> {
        if !self.shares.is_empty() && !path.starts_with(['~', '/']) {
            return Err(TOP.to_owned());
        }
        match self.share(path)? {
            Some((_, true)) => Err(READ_ONLY.to_owned()),
            Some((share, false))
                if moves && resolve(share) == resolve(path) =>
                Err(SHARE.to_owned()),
            _ => Ok(()),
        }
    }

    /// `path`, resolved, as the home answers it: on a computer, from `~`.
    fn shown(&self, path: String) -> String {
        match self.shares.is_empty() {
            true => path,
            false => format!("~/{path}"),
        }
    }

    /// The size of the file at `path`, or why it can't be read.
    fn size(&self, path: &str) -> Result<u64, String> {
        match self.entries.get(path) {
            Some(Content::File(data)) => Ok(data.len() as u64),
            Some(Content::Made { size, .. }) => Ok(*size),
            Some(_) => Err("Couldn't read this file.".to_owned()),
            None => Err("This file doesn't exist.".to_owned()),
        }
    }

    /// Fails unless a file or folder may be put at `path`: in a folder that
    /// is there, and in the place of a file only if `replace`.
    fn check_new(&self, path: &str, replace: bool) -> Result<(), String> {
        if !self.is_folder(parent(path)) {
            return Err("This folder doesn't exist.".to_owned());
        }
        self.check_unlocked(parent(path))?;
        match self.entries.get(path) {
            None => Ok(()),
            Some(Content::File(_) | Content::Made { .. }) if replace => Ok(()),
            Some(_) => Err(format!("{} is already there.", name(path))),
        }
    }

    /// Fails if the agent may change nothing in the folder at `path`.
    fn check_unlocked(&self, path: &str) -> Result<(), String> {
        match self.entries.get(path) {
            Some(Content::Denied | Content::Locked) => Err(DENIED.to_owned()),
            _ => Ok(()),
        }
    }

    /// Fails unless what is at `path` may be renamed or removed.
    fn check_changeable(&self, path: &str) -> Result<(), String> {
        match self.entries.get(path) {
            None => Err("This file or folder doesn't exist.".to_owned()),
            Some(Content::Denied | Content::Locked) =>
                Err(DENIED_CHANGE.to_owned()),
            Some(_) => self
                .check_unlocked(parent(path))
                .map_err(|_| DENIED_CHANGE.to_owned()),
        }
    }

    /// Whether `path` is a folder: the agent's working directory, or one in
    /// the tree.
    fn is_folder(&self, path: &str) -> bool {
        path.is_empty()
            || self.entries.get(path).is_some_and(Content::is_folder)
    }

    /// What the folder at `path` holds, by name.
    fn children<'a>(
        &'a self,
        path: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a Content)> + 'a {
        self.entries.iter().filter_map(move |(at, content)| {
            let name = match path.is_empty() {
                true => at.as_str(),
                false => at.strip_prefix(path)?.strip_prefix('/')?,
            };
            (!name.contains('/')).then_some((name, content))
        })
    }
}

/// Why the computer refuses a change in a folder the agent may not change, a
/// save's too, in `lexebot`'s words.
const DENIED: &str =
    "This computer doesn't give lexe.bot permission to change this folder.";
/// Why the computer refuses to rename, remove or trash a folder the agent may
/// not change, or what is in it, in `lexebot`'s words.
const DENIED_CHANGE: &str = "This computer doesn't give lexe.bot permission \
                             to change this file or folder.";
/// Why a change to the list of a computer's shared folders fails.
const TOP: &str = "The list of shared folders can't be changed from here.";
/// Why renaming or removing a shared folder fails.
const SHARE: &str = "A shared folder can't be renamed or removed from here.";
/// Why a change in a folder shared to read only fails.
const READ_ONLY: &str = "This computer shares this folder to read only, so \
                         nothing in the folder can be changed from here.";

/// Why a save to a link fails.
const LINK: &str = "This is a link to another file, so it can't be saved here.";

/// Why an id that names nothing in the Trash fails.
const NOT_IN_TRASH: &str = "This file or folder isn't in the Trash.";

impl Trashed {
    /// Its entry, as `id`.
    fn entry(&self, id: String) -> TrashEntry {
        TrashEntry {
            id,
            name: self.name.clone(),
            from: self.from.clone(),
            deleted: self.deleted,
            folder: self.is_folder(),
        }
    }

    /// Whether it is a folder.
    fn is_folder(&self) -> bool {
        let mut content = self.content.iter();
        content.any(|(at, content)| at.is_empty() && content.is_folder())
    }
}

/// Where an entry named `name`, a folder if `dir`, sorts in a listing, as a
/// home sorts it, and so where a listing goes on from after it.
fn sort_key(dir: bool, name: &str) -> (bool, String, String) {
    (!dir, name.to_lowercase(), name.to_owned())
}

/// What a change came to.
fn changed(result: Result<(), String>) -> FileChangedOutcome {
    match result {
        Ok(()) => FileChangedOutcome::Done,
        Err(why) => FileChangedOutcome::Failed { why },
    }
}

/// A save's file isn't its base.
fn file_changed() -> FileWrittenOutcome {
    let why = "This file changed since you opened it.".to_owned();
    FileWrittenOutcome::Changed { why }
}

/// The folder that holds `path`: `""` for the agent's working directory.
fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The last part of `path`.
pub(super) fn name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// `name` in the folder at `folder`: `""` for the agent's working
/// directory.
fn join(folder: &str, name: &str) -> String {
    match folder {
        "" => name.to_owned(),
        folder => format!("{folder}/{name}"),
    }
}

/// `path` as the agent's tools resolve it, in the tree's terms: `~/` and
/// `./` dropped, and no trailing `/`.
fn resolve(path: &str) -> String {
    let path = path.strip_prefix('@').unwrap_or(path);
    let (home, path) = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => (true, rest),
        _ => (false, path),
    };
    let absolute = !home && path.starts_with('/');
    let parts = path.split('/').filter(|part| !matches!(*part, "" | "."));
    let relative = parts.collect::<Vec<_>>().join("/");
    match absolute {
        true => format!("/{relative}"),
        false => relative,
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The made files are as their names say: each line of the made ones the
    /// length the ranges count on, and the PDF's index where it says.
    #[test]
    fn the_made_files_hold_together() {
        assert_eq!(heatmap::cell(39_999).len() as u64, heatmap::CELL_LEN);
        assert_eq!(server_log::line(86_399).len() as u64, server_log::LINE_LEN);
        let at = PROPOSAL
            .windows(10)
            .position(|w| w == b"startxref\n")
            .unwrap();
        let xref = std::str::from_utf8(&PROPOSAL[at + 10..]).unwrap();
        let xref = xref.lines().next().unwrap().parse::<usize>().unwrap();
        assert_eq!(&PROPOSAL[xref..xref + 4], b"xref");
    }
}
