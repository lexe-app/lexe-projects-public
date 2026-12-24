//! Saving the file that shows: one piece that names its base, which wakes a
//! home asleep, lands though its answer is lost, and never replaces what
//! another wrote.

use lexe_bot_core::session::{FileOutcome, MAX_FILE_LEN};

use super::*;
use crate::files::FileSaveState;

/// Why a save fails that may have landed.
const UNSURE: &str = "The connection broke before this computer said whether \
                      the file was saved. Save again to make sure.";

fn failed(why: &str) -> FileSaveState {
    let why = why.to_owned();
    FileSaveState::Failed { why }
}

/// The version of a file that reads `text`.
fn version(text: &str) -> String {
    FileHash::of(text.as_bytes()).to_string()
}

fn is_saved(file: &FileView) -> bool {
    is_current(file) && file.save.is_none()
}

/// A piece of an upload, as a home received it.
#[derive(Debug, Eq, PartialEq)]
struct Piece {
    path: String,
    offset: u64,
    data: Vec<u8>,
    last: bool,
    replace: bool,
    base: Option<FileHash>,
}

impl Piece {
    /// The one that saves `text` in the file at `path`, which read `base`.
    fn of(path: &str, text: &str, base: &str) -> Self {
        Self {
            path: path.to_owned(),
            offset: 0,
            data: text.as_bytes().to_vec(),
            last: true,
            replace: false,
            base: Some(FileHash::of(base.as_bytes())),
        }
    }
}

impl Setup {
    /// Opens `path`, and waits until it reads `text` and is watched, so that
    /// a save is all that is left to tell the home.
    async fn edit(&mut self, path: &str, text: &str) {
        self.open(path);
        self.until_shown(text, is_current).await;
        self.until_watching(path, text).await;
    }

    /// Waits until the home was last told to watch `path`, as it reads
    /// `text`.
    async fn until_watching(&self, path: &str, text: &str) {
        let file = WatchedFile {
            path: path.to_owned(),
            hash: FileHash::of(text.as_bytes()),
        };
        let told = async || {
            let watched = self.watched();
            watched.last().is_some_and(|files| files.contains(&file))
        };
        poll_until("the file watched", told).await;
    }

    /// Each set of files that the home was told to watch.
    fn watched(&self) -> Vec<Vec<WatchedFile>> {
        self.received(|message| match message {
            ToHome::WatchFiles { files } => Some(files.clone()),
            _ => None,
        })
    }

    /// Saves `text` in `path`, begun from the version that read `base`.
    fn save(&self, path: &str, text: &str, base: &str) {
        self.client.dispatch(Intent::SaveFile {
            home: self.cloud.to_string(),
            path: path.to_owned(),
            text: text.to_owned(),
            base: version(base),
        });
    }

    async fn until_save(&mut self, state: FileSaveState) {
        let state = Some(state);
        let shows = |w: &Watch| files(w).file.is_some_and(|f| f.save == state);
        self.watch.until(&format!("{state:?}"), shows).await;
    }

    /// The pieces that the home's `lexebot`, since it last came up,
    /// received.
    fn pieces(&self) -> Vec<Piece> {
        self.received(|message| match message.clone() {
            ToHome::WriteFile {
                path,
                offset,
                data,
                last,
                replace,
                base,
                ..
            } => Some(Piece {
                path,
                offset,
                data,
                last,
                replace,
                base,
            }),
            _ => None,
        })
    }

    async fn until_pieces(&self, n: usize) {
        let sent = async || self.pieces().len() == n;
        poll_until(&format!("{n} pieces"), sent).await;
    }

    /// What the file at `path` holds on the home's disk.
    fn on_disk(&self, path: &str) -> Vec<u8> {
        self.disk.lock().unwrap().files[path].clone()
    }

    async fn until_on_disk(&self, path: &str, data: &[u8]) {
        let holds = async || self.on_disk(path) == data;
        poll_until(&format!("{path} written"), holds).await;
    }

    /// Has the home answer again, after it fell silent.
    fn hears_again(&self) {
        let mut disk = self.disk.lock().unwrap();
        disk.silent = false;
        disk.silent_once_written = false;
    }

    /// Whether the file that shows may be edited.
    fn is_editable(&self) -> bool {
        files(&self.watch).file.unwrap().editable
    }
}

/// A save is one piece with its base. The file then shows what was saved, as
/// its version, with no sign of a newer one or of the save, and opens so
/// from this device's copy.
#[tokio::test(start_paused = true)]
async fn a_save_writes_one_piece_with_its_base() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.edit("a.md", "one").await;
    let file = s.until_shown("one", |file| file.editable).await;
    assert_eq!(file.version, Some(version("one")));
    // As a home says that lost the file for a moment.
    s.differs("a.md", FileChange::Gone);
    s.until_shown("one", |file| file.newer.is_some()).await;

    s.save("a.md", "two", "one");
    let file = s.until_shown("two", is_saved).await;
    assert_eq!(file.version, Some(version("two")));
    assert!(file.editable);
    assert_eq!(s.pieces(), [Piece::of("a.md", "two", "one")]);
    assert_eq!(s.on_disk("a.md"), b"two");

    // Its copy, which a client that starts anew reads.
    s.until_kept(1).await;
    s.restart().await;
    s.open("a.md");
    s.until_shown("two", is_copy).await;
}

/// A save to a home asleep wakes it, says so, and lands once it is awake.
#[tokio::test(start_paused = true)]
async fn a_save_wakes_the_home() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.edit("a.md", "one").await;
    s.sleep().await;
    let asleep = state_is(s.cloud, HomeState::Asleep);
    s.watch.until("asleep", asleep).await;
    assert!(s.is_editable());

    let wakes = s.platform.servers().wakes;
    s.save("a.md", "two", "one");
    s.until_save(FileSaveState::Saving { waking: true }).await;
    servers_hold(&s.platform, "the wake", |held| held.wakes > wakes).await;
    s.wake().await;
    s.until_shown("two", is_saved).await;
    assert_eq!(s.on_disk("a.md"), b"two");
    assert_eq!(s.pieces().len(), 1);
}

/// A file that another changed isn't replaced: the save says so, and the
/// file shows as it did.
#[tokio::test(start_paused = true)]
async fn a_changed_file_isnt_replaced() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.edit("a.md", "one").await;
    s.write("a.md", b"other");
    s.save("a.md", "two", "one");
    s.until_save(FileSaveState::Changed).await;
    let file = s.until_shown("one", |_| true).await;
    assert_eq!(file.version, Some(version("one")));
    assert_eq!(s.on_disk("a.md"), b"other");
    // Watched again, as it still shows.
    s.until_watching("a.md", "one").await;

    // Read again, which forgets the save, it takes one over what it holds.
    s.open("a.md");
    s.until_shown("other", is_saved).await;
    s.save("a.md", "two", "other");
    s.until_shown("two", is_saved).await;
    assert_eq!(s.on_disk("a.md"), b"two");
}

/// The session drops once the piece landed, before its answer: the client
/// reads the file in the next, and it holds the piece's bytes, so the save
/// landed. If another wrote the file since, it changed.
#[tokio::test(start_paused = true)]
async fn a_save_whose_answer_is_lost_is_checked() {
    for (since, landed) in [(None, true), (Some(b"other"), false)] {
        let mut s = Setup::awake(&[("a.md", b"one")]).await;
        s.edit("a.md", "one").await;
        s.disk.lock().unwrap().silent_once_written = true;
        s.save("a.md", "two", "one");
        s.until_on_disk("a.md", b"two").await;
        s.sleep().await;
        if let Some(since) = since {
            s.write("a.md", since);
        }
        s.hears_again();
        s.wake().await;
        match landed {
            true => _ = s.until_shown("two", is_saved).await,
            false => {
                s.until_save(FileSaveState::Changed).await;
                s.until_shown("one", |_| true).await;
                assert_eq!(s.on_disk("a.md"), b"other");
            }
        }
        assert_eq!(s.pieces(), []);
    }
}

/// A piece that the session dropped before the home took it goes again in
/// the next.
#[tokio::test(start_paused = true)]
async fn a_save_that_never_arrived_goes_again() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.edit("a.md", "one").await;
    s.disk.lock().unwrap().silent = true;
    s.save("a.md", "two", "one");
    s.until_pieces(1).await;
    s.sleep().await;
    s.disk.lock().unwrap().silent = false;
    s.wake().await;
    s.until_shown("two", is_saved).await;
    assert_eq!(s.pieces(), [Piece::of("a.md", "two", "one")]);
}

/// A save of a version that no longer shows fails as changed, and the home
/// hears nothing of it.
#[tokio::test(start_paused = true)]
async fn a_save_of_an_older_version_isnt_sent() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.edit("a.md", "one").await;
    let all = |message: &ToHome| Some(message.clone());
    let before = s.received(all).len();
    s.save("a.md", "two", "zero");
    s.until_save(FileSaveState::Changed).await;
    s.until_shown("one", |_| true).await;

    // The next it hears is what is asked of it after.
    s.list("");
    let heard = async || s.received(all).len() > before;
    poll_until("the listing asked", heard).await;
    let next = &s.received(all)[before];
    assert!(matches!(next, ToHome::ListFiles { .. }), "{next:?}");
}

/// A second save of a file is refused while the first is under way, which
/// goes on.
#[tokio::test(start_paused = true)]
async fn a_second_save_is_refused_while_one_is_under_way() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.edit("a.md", "one").await;
    s.disk.lock().unwrap().silent = true;
    s.save("a.md", "two", "one");
    s.until_save(FileSaveState::Saving { waking: false }).await;
    s.save("a.md", "three", "one");
    s.watch.until("the refusal", |w| !w.errors.is_empty()).await;
    let messages = s.watch.errors.iter().map(|e| e.message.as_str());
    let messages = messages.collect::<Vec<_>>();
    assert_eq!(messages, ["This file is still being saved"]);
    s.until_save(FileSaveState::Saving { waking: false }).await;
    s.until_pieces(1).await;
    assert_eq!(s.pieces(), [Piece::of("a.md", "two", "one")]);
}

/// The bytes sent keep the base's line ends and its byte-order mark, which a
/// UI's text lacks, and show as sent; a base of mixed ends takes the text as
/// it is.
#[tokio::test(start_paused = true)]
async fn a_save_keeps_line_ends_and_a_byte_order_mark() {
    for (base, text, sent) in [
        ("a\r\nb\r\n", "a\nc\n", "a\r\nc\r\n"),
        ("a\r\nb\n", "a\nc\n", "a\nc\n"),
        ("\u{feff}a\n", "c\n", "\u{feff}c\n"),
    ] {
        let mut s = Setup::awake(&[("a.txt", base.as_bytes())]).await;
        // What it shows is the file's bytes, whole.
        s.edit("a.txt", base).await;
        s.save("a.txt", text, base);
        let file = s.until_shown(sent, is_saved).await;
        assert_eq!(file.version, Some(version(sent)));
        assert_eq!(s.pieces(), [Piece::of("a.txt", sent, base)]);
    }
}

/// The home isn't watching the file as the piece arrives, and is told of the
/// version saved after, so it has no change to report.
#[tokio::test(start_paused = true)]
async fn the_home_doesnt_report_a_save() {
    let mut s = Setup::awake(&[("a.md", b"one"), ("b.md", b"b")]).await;
    s.edit("b.md", "b").await;
    s.edit("a.md", "one").await;
    // Told a moment ago of "a.md", it is told again at once.
    s.save("a.md", "two", "one");
    s.until_shown("two", is_saved).await;
    s.until_watching("a.md", "two").await;

    let told = s.received(|message| match message {
        ToHome::WatchFiles { files } => {
            let watched = files.iter().find(|file| file.path == "a.md");
            Some(Some(watched.map(|file| file.hash)))
        }
        ToHome::WriteFile { .. } => Some(None),
        _ => None,
    });
    let piece = told.iter().position(|told| told.is_none()).unwrap();
    assert_eq!(told[piece - 1], Some(None), "{told:?}");
    let two = FileHash::of(b"two");
    assert!(
        told[piece + 1..]
            .iter()
            .all(|told| *told == Some(Some(two))),
        "{told:?}"
    );
    s.until_shown("two", is_saved).await;
}

/// A text that shows may be edited up to a piece's size, and what doesn't
/// show as text may not, for its bytes or its size, nor may anything on a
/// home that doesn't check a save's base, which a save says.
#[tokio::test(start_paused = true)]
async fn says_whether_a_file_is_editable() {
    let most = vec![b'a'; MAX_FILE_CHUNK_LEN as usize];
    let over = vec![b'a'; most.len() + 1];
    let large = vec![b'a'; MAX_FILE_LEN as usize + 1];
    let files_on_disk: [(&str, &[u8]); 6] = [
        ("a.md", b"one"),
        ("data.csv", b"a,b\n"),
        ("logo.png", b"\xff\xfe"),
        ("most.txt", &most),
        ("over.txt", &over),
        ("large.txt", &large),
    ];
    let mut s = Setup::awake(&files_on_disk).await;
    for (path, text, editable) in [
        ("a.md", true, true),
        ("data.csv", true, true),
        ("logo.png", false, false),
        ("most.txt", true, true),
        ("over.txt", true, false),
        ("large.txt", false, false),
    ] {
        s.open(path);
        let read = |w: &Watch| {
            files(w).file.is_some_and(|file| {
                file.path == path && file.state != FileState::Loading
            })
        };
        s.watch.until(path, read).await;
        let file = files(&s.watch).file.unwrap();
        assert_eq!(file.editable, editable, "{path}");
        assert_eq!(file.version.is_some(), text, "{path}");
    }

    s.sleep().await;
    s.disk.lock().unwrap().unchecked = true;
    s.wake().await;
    s.open("a.md");
    let file = s.until_shown("one", is_current).await;
    assert!(!file.editable);
    s.save("a.md", "two", "one");
    let why = "This computer needs an update before files can be edited \
               there.";
    s.until_save(failed(why)).await;
    assert_eq!(s.pieces(), []);
}

/// A home that no longer checks a save's base once it is awake is sent none.
#[tokio::test(start_paused = true)]
async fn a_save_waits_for_what_the_home_says() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.edit("a.md", "one").await;
    s.sleep().await;
    s.save("a.md", "two", "one");
    s.disk.lock().unwrap().unchecked = true;
    s.wake().await;
    let failed = |w: &Watch| {
        let save = files(w).file.and_then(|file| file.save);
        matches!(save, Some(FileSaveState::Failed { .. }))
    };
    s.watch.until("the failure", failed).await;
    assert_eq!(s.pieces(), []);
}

/// A save of up to a piece goes, and one of more fails at once, by the bytes
/// it would send, with its line ends.
#[tokio::test(start_paused = true)]
async fn a_save_over_a_piece_isnt_sent() {
    let most = MAX_FILE_CHUNK_LEN as usize;
    let mut s = Setup::awake(&[("a.txt", b"a\r\n"), ("b.txt", b"b")]).await;
    let why = "This text is too large to save here: the most is 1 MiB.";
    let too_large = failed(why);
    s.edit("a.txt", "a\r\n").await;
    s.save("a.txt", &"\n".repeat(most / 2 + 1), "a\r\n");
    s.until_save(too_large.clone()).await;
    s.edit("b.txt", "b").await;
    s.save("b.txt", &"b".repeat(most + 1), "b");
    s.until_save(too_large).await;
    assert_eq!(s.pieces(), []);

    let text = "b".repeat(most);
    s.save("b.txt", &text, "b");
    s.until_shown(&text, is_saved).await;
}

/// The home says that the file changed, as it holds what is saved by now:
/// the save landed.
#[tokio::test(start_paused = true)]
async fn a_changed_file_that_holds_the_save_is_saved() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.edit("a.md", "one").await;
    s.write("a.md", b"two");
    s.save("a.md", "two", "one");
    s.until_shown("two", is_saved).await;
    assert_eq!(s.pieces(), [Piece::of("a.md", "two", "one")]);
}

/// A read that can't tell whether a save landed leaves it unsure, in the
/// home's words, unless the home said that the file changed. A file too
/// large to read is neither what was saved nor its base.
#[tokio::test(start_paused = true)]
async fn a_read_that_cant_tell_leaves_a_save_unsure() {
    let starting = "The computer is still starting.";
    let unknown = "This version of lexe.bot can't read this computer's \
                   answer. Update lexe.bot to see the answer.";
    let why = starting.to_owned();
    let size = MAX_FILE_LEN + 1;
    let limit = MAX_FILE_LEN;
    for (reads_as, unsure) in [
        (FileOutcome::Failed { why }, failed(starting)),
        (FileOutcome::Unknown, failed(unknown)),
        (
            FileOutcome::TooLarge { size, limit },
            FileSaveState::Changed,
        ),
    ] {
        // The home said that it changed.
        let mut s = Setup::awake(&[("a.md", b"one")]).await;
        s.edit("a.md", "one").await;
        s.write("a.md", b"other");
        s.disk.lock().unwrap().reads_as = Some(reads_as.clone());
        s.save("a.md", "two", "one");
        s.until_save(FileSaveState::Changed).await;

        // Its answer was lost.
        let mut s = Setup::awake(&[("a.md", b"one")]).await;
        s.edit("a.md", "one").await;
        s.disk.lock().unwrap().silent_once_written = true;
        s.save("a.md", "two", "one");
        s.until_on_disk("a.md", b"two").await;
        s.sleep().await;
        s.hears_again();
        s.disk.lock().unwrap().reads_as = Some(reads_as);
        s.wake().await;
        s.until_save(unsure).await;
        s.until_shown("one", |_| true).await;
        s.until_watching("a.md", "one").await;
    }
}

/// A home that answers neither a save nor the read that checks on it leaves
/// it unsure. The next save, from the version that still shows, lands: over
/// the first, if that landed, and else over the base.
#[tokio::test(start_paused = true)]
async fn a_save_lands_over_one_unsure() {
    for landed in [true, false] {
        let mut s = Setup::awake(&[("a.md", b"one")]).await;
        s.edit("a.md", "one").await;
        {
            let mut disk = s.disk.lock().unwrap();
            disk.silent = !landed;
            disk.silent_once_written = landed;
        }
        s.save("a.md", "two", "one");
        s.until_save(failed(UNSURE)).await;
        let shown = s.until_shown("one", |_| true).await;
        assert_eq!(shown.version, Some(version("one")));

        s.hears_again();
        s.save("a.md", "three", "one");
        s.until_shown("three", is_saved).await;
        assert_eq!(s.on_disk("a.md"), b"three");
        let mut pieces = vec![
            Piece::of("a.md", "two", "one"),
            Piece::of("a.md", "three", "one"),
        ];
        if landed {
            pieces.push(Piece::of("a.md", "three", "two"));
        }
        assert_eq!(s.pieces(), pieces);
    }
}

/// A piece that the home couldn't take fails its save in the home's words,
/// and the file is watched again.
#[tokio::test(start_paused = true)]
async fn a_save_fails_in_the_homes_words() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.edit("a.md", "one").await;
    s.disk.lock().unwrap().room = Some(1);
    s.save("a.md", "two", "one");
    s.until_save(failed("The disk is full.")).await;
    s.until_watching("a.md", "one").await;
    let watched = s.watched();
    assert_eq!(watched.first(), watched.last());
    assert!(watched.len() > 1);
}

/// A save makes no computer for a cloud home whose computer was deleted,
/// whether or not this device knows of that yet, and says that it was.
#[tokio::test(start_paused = true)]
async fn a_save_makes_no_computer() {
    let deleted = "This computer was deleted, and its files with it.";
    for known in [true, false] {
        let mut s = Setup::awake(&[("a.md", b"one")]).await;
        s.edit("a.md", "one").await;
        s.sleep().await;
        let asleep = state_is(s.cloud, HomeState::Asleep);
        s.watch.until("asleep", asleep).await;
        let wakes = s.platform.servers().wakes;
        match known {
            true => {
                s.platform.servers().delete_desktop(DELETED_AT);
                let gone = |w: &Watch| {
                    let state = w.homes.first().map(|home| &home.state);
                    matches!(state, Some(HomeState::NoComputer { .. }))
                };
                s.watch.until("no computer", gone).await;
            }
            false => delete_unread(&s.platform).await,
        }

        s.save("a.md", "two", "one");
        if !known {
            servers_hold(&s.platform, "the wake refused", |held| {
                held.computerless_wakes == 1
            })
            .await;
            s.platform.servers().hold_homes = false;
        }
        s.until_save(failed(deleted)).await;
        let servers = s.platform.servers();
        assert_eq!((servers.makes, servers.wakes), (0, wakes));
        assert_eq!(servers.computerless_wakes, u32::from(!known));
    }
}

/// lexe.bot goes out of reach as it wakes the home for a save: the save
/// fails, saying so, or that it may have landed if its piece went before.
#[tokio::test(start_paused = true)]
async fn a_save_fails_without_lexe_bot() {
    for sent in [false, true] {
        let mut s = Setup::awake(&[("a.md", b"one")]).await;
        s.edit("a.md", "one").await;
        s.platform.servers().hold_wakes = true;
        if sent {
            s.disk.lock().unwrap().silent_once_written = true;
            s.save("a.md", "two", "one");
            s.until_on_disk("a.md", b"two").await;
            s.sleep().await;
        } else {
            s.sleep().await;
            s.save("a.md", "two", "one");
        }
        let placing = HomeState::Waking {
            step: WakeStep::Placing,
        };
        let placing = state_is(s.cloud, placing);
        s.watch.until("waking", placing).await;
        s.until_save(FileSaveState::Saving { waking: true }).await;
        {
            let mut servers = s.platform.servers();
            servers.kill_bot(Down::Unanswered);
            servers.hold_wakes = false;
        }
        let why = match sent {
            true => UNSURE,
            false => "Can't reach lexe.bot. Try again.",
        };
        s.until_save(failed(why)).await;
    }
}

/// A save goes on once its file is closed. If it fails, an error names the
/// file. If it lands, nothing says so, and the file opens from its copy as
/// saved.
#[tokio::test(start_paused = true)]
async fn a_save_ends_once_its_file_is_closed() {
    for changed in [true, false] {
        let mut s = Setup::awake(&[("a.md", b"one")]).await;
        s.edit("a.md", "one").await;
        s.disk.lock().unwrap().silent = true;
        s.save("a.md", "two", "one");
        s.until_pieces(1).await;
        s.close();
        s.watch.until("closed", |w| files(w).file.is_none()).await;
        if changed {
            s.write("a.md", b"other");
        }
        s.hears_again();
        if changed {
            s.watch.until("the error", |w| !w.errors.is_empty()).await;
            let errors = s.watch.errors.iter().map(|e| e.message.as_str());
            let error = "Couldn't save a.md: the file changed since you \
                         opened it.";
            assert_eq!(errors.collect::<Vec<_>>(), [error]);
            assert_eq!(s.on_disk("a.md"), b"other");
            continue;
        }

        s.until_watching("a.md", "two").await;
        assert_eq!(s.on_disk("a.md"), b"two");
        s.sleep().await;
        s.open("a.md");
        s.until_shown("two", is_copy).await;
        assert!(s.watch.errors.is_empty(), "{:?}", s.watch.errors);
    }
}

/// Two files saved while the home sleeps each land once it is awake, with
/// one wake.
#[tokio::test(start_paused = true)]
async fn two_files_save_at_once() {
    let mut s = Setup::awake(&[("a.md", b"one"), ("b.md", b"b")]).await;
    s.edit("a.md", "one").await;
    s.edit("b.md", "b").await;
    s.sleep().await;
    let asleep = state_is(s.cloud, HomeState::Asleep);
    s.watch.until("asleep", asleep).await;
    let wakes = s.platform.servers().wakes;
    s.save("b.md", "bee", "b");
    s.until_save(FileSaveState::Saving { waking: true }).await;
    s.open("a.md");
    s.until_shown("one", |file| file.save.is_none()).await;
    s.save("a.md", "two", "one");
    s.until_save(FileSaveState::Saving { waking: true }).await;

    servers_hold(&s.platform, "the wake", |held| held.wakes > wakes).await;
    s.wake().await;
    s.until_shown("two", |file| file.save.is_none()).await;
    s.until_on_disk("b.md", b"bee").await;
    let pieces = [
        Piece::of("a.md", "two", "one"),
        Piece::of("b.md", "bee", "b"),
    ];
    assert_eq!(s.pieces(), pieces);
    assert_eq!(s.platform.servers().wakes, wakes + 1);
    assert!(s.watch.errors.is_empty(), "{:?}", s.watch.errors);
}

/// A cloud home woken without its computer has no files to save in, which
/// the save says. Its files may be edited again once it sleeps, and a save
/// lands once it is awake with its computer.
#[tokio::test(start_paused = true)]
async fn a_home_without_its_computer_takes_no_save() {
    let mut s = Setup::awake(&[("a.md", b"one")]).await;
    s.edit("a.md", "one").await;
    s.sleep().await;
    s.disk.lock().unwrap().no_computer = true;
    s.save("a.md", "two", "one");
    s.wake().await;
    let why = "Your agent has no computer, so it has no files. Start the \
               plan to give it one.";
    s.until_save(failed(why)).await;
    assert_eq!(s.pieces(), []);
    assert!(!s.is_editable());

    s.sleep().await;
    s.disk.lock().unwrap().no_computer = false;
    s.until_shown("one", |file| file.editable).await;
    s.save("a.md", "two", "one");
    s.wake().await;
    s.until_shown("two", |file| file.save.is_none()).await;
}
