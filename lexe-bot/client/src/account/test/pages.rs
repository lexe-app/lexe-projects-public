//! A page follows its chat without a second read of a watched file.

use futures_channel::oneshot;
use lexe_bot_core::{
    ids::{ChatId, CopyId, FileHash, HomeId},
    log::{Body, HomeKind, Outcome, Payload, RecordRef, Request},
    session::{
        ComputerState, FileChange, FileOutcome, FileRangeOutcome,
        FileWrittenOutcome, MAX_COPY_LEN, MAX_FILE_CHUNK_LEN, MAX_FILE_LEN,
        ToClient, ToHome,
    },
};
use lexe_byte_array::ByteArray;

use super::with_homes;
use crate::{
    account::AccountState,
    blocks::test::{Log, asks, chat, home, id, other_device, started_on},
    client::Effect,
    copies::{Copies, CopyHead, CopyJob, CopyKind, FileCache},
    files::{FileSaveState, FileState, FileView, Newer},
    view::{ComputerView, HomeState, RunView, SyncState},
};

const ASKED: &str = "~/pages/a.html";
const PATH: &str = "pages/a.html";

/// Take the actual file reads. No other message can accompany them except
/// the watch itself.
fn reads(state: &mut AccountState, home: HomeId) -> Vec<ToHome> {
    std::mem::take(&mut state.effects)
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Session { home: on, message } => {
                assert_eq!(on, home);
                (!matches!(message, ToHome::WatchFiles { .. }))
                    .then_some(message)
            }
            Effect::Wake(_) | Effect::Ready { .. } => panic!("Woke a home"),
            _ => None,
        })
        .collect()
}

fn whole(state: &mut AccountState, home: HomeId) -> u64 {
    let messages = reads(state, home);
    let [ToHome::ReadFile { request, path }] = &messages[..] else {
        panic!("Expected one read_file");
    };
    assert_eq!(path, ASKED);
    *request
}

fn range(state: &mut AccountState, home: HomeId, at: u64) -> u64 {
    let messages = reads(state, home);
    let [
        ToHome::ReadFileRange {
            request,
            path,
            offset,
            len,
            refresh: true,
        },
    ] = &messages[..]
    else {
        panic!("Expected one non-personal range read");
    };
    assert_eq!(path, PATH);
    assert_eq!((*offset, *len), (at, MAX_FILE_CHUNK_LEN));
    *request
}

fn answer(state: &mut AccountState, home: HomeId, request: u64, text: &str) {
    let outcome = FileOutcome::Read {
        path: PATH.into(),
        size: text.len() as u64,
        data: text.as_bytes().to_vec(),
    };
    state.file_read(home, request, outcome, 1);
}

fn piece(offset: u64, size: u64, data: &[u8]) -> FileRangeOutcome {
    FileRangeOutcome::Read {
        offset,
        size,
        data: data.into(),
    }
}

fn shown(state: &AccountState, home: HomeId, expected: &str) -> FileView {
    let file = state.home_files_view(home).file.unwrap();
    assert_eq!((&*file.asked_path, &*file.path), (ASKED, PATH));
    assert!(
        matches!(&file.state, FileState::Text { text, .. } if text == expected)
    );
    file
}

fn cloud_page(cache: FileCache, watches: bool) -> (AccountState, HomeId) {
    let (mut state, home, _) = with_homes();
    state.set_file_cache(cache);
    state.session_opened(home);
    state.watch_status(home, watches);
    state.open_page(home, ASKED.into(), 0);
    let request = whole(&mut state, home);
    answer(&mut state, home, request, "old");
    (state, home)
}

fn signed_page(kind: HomeKind) -> Log {
    let mut log = started_on(Log::with_home(kind));
    let state = &mut log.state;
    state.set_file_cache(FileCache::Off);
    state.session_opened(home());
    state.set_home_state(
        home(),
        HomeState::Online {
            computer: ComputerView::Ready,
        },
    );
    state.watch_status(home(), kind == HomeKind::Cloud);
    state.open_page(home(), ASKED.into(), 0);
    let request = whole(state, home());
    answer(state, home(), request, "old");
    log
}

fn send(log: &mut Log) -> RecordRef {
    let request = Request::Send {
        text: "Change the page".to_owned(),
        attachments: Vec::new(),
        tz: None,
        after_stop: None,
        continues: false,
    };
    log.write(other_device(), asks(Some(chat()), request))
}

fn take(log: &mut Log, from: RecordRef, n: u8) {
    let user = Payload::User {
        text: "Change the page".to_owned(),
        attachments: Vec::new(),
        author: from.writer,
        from: Some(from),
        tz: None,
    };
    log.node_at(id(n), 0, user, None);
}

fn ack(log: &mut Log, re: RecordRef, outcome: Outcome) {
    log.write(
        home().into(),
        Body::Ack {
            re,
            outcome,
            cut: false,
        },
    );
}

fn complete(log: &mut Log, n: u8) {
    let turn = send(log);
    take(log, turn, n);
    ack(log, turn, Outcome::Done);
}

fn end_offline(kind: HomeKind) -> Log {
    let mut log = signed_page(kind);
    log.state.session_ended(home(), 1);
    let offline = if kind == HomeKind::Machine {
        HomeState::Offline
    } else {
        HomeState::Asleep
    };
    log.state.set_home_state(home(), offline);
    for n in 3..5 {
        complete(&mut log, n);
        log.state.set_sync(SyncState::Live);
        shown(&log.state, home(), "old");
        assert!(reads(&mut log.state, home()).is_empty());
    }
    log
}

#[test]
fn a_machine_checks_once_when_it_reconnects_after_a_turn() {
    for retry in [false, true] {
        let mut log = end_offline(HomeKind::Machine);
        let state = &mut log.state;
        if retry {
            state.open_page(home(), ASKED.into(), 2);
            assert!(reads(state, home()).is_empty());
        }
        state.session_opened(home());
        let request = whole(state, home());
        answer(state, home(), request, "new");
        shown(state, home(), "new");
        assert!(reads(state, home()).is_empty());
    }
}

#[test]
fn a_reconnect_read_belongs_only_to_the_open_machine_page() {
    let mut log = end_offline(HomeKind::Machine);
    log.state.close_file(home());
    log.state.session_opened(home());
    assert!(reads(&mut log.state, home()).is_empty());

    let mut log = end_offline(HomeKind::Machine);
    let state = &mut log.state;
    state.read_file(home(), ASKED.into(), 2);
    state.session_opened(home());
    let request = whole(state, home());
    answer(state, home(), request, "files");
    assert_eq!(shown(state, home(), "files").page_chat, None);
    assert!(reads(state, home()).is_empty());

    let mut log = end_offline(HomeKind::Cloud);
    log.state.session_opened(home());
    log.state.watch_status(home(), true);
    assert!(reads(&mut log.state, home()).is_empty());
}

#[test]
fn a_disconnect_keeps_only_the_machine_check_not_yet_sent() {
    for (again, leave) in [(true, false), (true, true), (false, false)] {
        let mut log = signed_page(HomeKind::Machine);
        complete(&mut log, 3);
        log.state.set_sync(SyncState::Live);
        let late = whole(&mut log.state, home());
        if again {
            complete(&mut log, 4);
            log.state.set_sync(SyncState::Live);
        }
        let state = &mut log.state;
        assert!(reads(state, home()).is_empty());
        state.session_ended(home(), 1);
        state.set_home_state(home(), HomeState::Offline);
        let file = shown(state, home(), "old");
        assert!(file.refresh_error.is_some());
        assert_eq!(file.version, Some(FileHash::of(b"old").to_string()));
        if leave {
            state.open_chat(None, 2);
        }
        assert!(reads(state, home()).is_empty());
        state.session_opened(home());
        answer(state, home(), late, "late");
        if leave {
            assert!(state.home_files_view(home()).file.is_none());
        } else {
            let retained = shown(state, home(), "old");
            assert_eq!(retained.refresh_error, file.refresh_error);
            assert_eq!(retained.version, file.version);
            if again {
                let request = whole(state, home());
                answer(state, home(), request, "new");
                assert_eq!(shown(state, home(), "new").refresh_error, None);
            }
        }
        assert!(reads(state, home()).is_empty());
    }
}

#[test]
fn only_a_personal_read_survives_another_disconnect() {
    for offline in [true, false] {
        for retry in [false, true] {
            let mut log = signed_page(HomeKind::Machine);
            if !offline {
                complete(&mut log, 3);
                log.state.set_sync(SyncState::Live);
                whole(&mut log.state, home());
            } else {
                log.state.session_ended(home(), 1);
                log.state.set_home_state(home(), HomeState::Offline);
            }
            complete(&mut log, 4);
            let state = &mut log.state;
            state.set_sync(SyncState::Live);
            if !offline {
                state.session_ended(home(), 1);
                state.set_home_state(home(), HomeState::Offline);
            }
            if retry {
                state.open_page(home(), ASKED.into(), 2);
            }
            assert!(reads(state, home()).is_empty());
            state.session_opened(home());
            let late = whole(state, home());

            // No further turn ended before this connection broke.
            state.session_ended(home(), 3);
            state.set_home_state(home(), HomeState::Offline);
            state.session_opened(home());
            answer(state, home(), late, "late");
            let file = shown(state, home(), "old");
            if retry {
                let request = whole(state, home());
                answer(state, home(), request, "new");
                shown(state, home(), "new");
            } else {
                assert!(file.refresh_error.is_some());
            }
            assert!(reads(state, home()).is_empty());
        }
    }
}

#[test]
fn resending_an_interrupted_open_covers_the_turn_it_missed() {
    let mut log = signed_page(HomeKind::Machine);
    log.state.close_file(home());
    log.state.open_page(home(), ASKED.into(), 1);
    let stale = whole(&mut log.state, home());
    complete(&mut log, 3);
    let state = &mut log.state;
    state.set_sync(SyncState::Live);
    assert!(reads(state, home()).is_empty());
    state.session_ended(home(), 2);
    state.set_home_state(home(), HomeState::Offline);
    assert!(reads(state, home()).is_empty());
    state.session_opened(home());
    let request = whole(state, home());
    answer(state, home(), stale, "old");
    answer(state, home(), request, "new");
    shown(state, home(), "new");
    assert!(reads(state, home()).is_empty());
}

fn cloud_status(state: &mut AccountState, watches_files: bool) {
    let status = ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox: None,
        lexebot: None,
        update: None,
        halted: None,
        disk: None,
        changes_files: true,
        checks_writes: true,
        watches_files,
        has_trash: false,
        sets_secret_uses: false,
        stops_through: true,
        sets_effort: true,
        selects_model: false,
        shares_files: false,
        enforces_tee_only: false,
        incognito: false,
        no_computer: false,
        privacy_edit: None,
        reaches_outside_tee: false,
        enclaves: None,
    };
    state.on_message(home(), status, 1);
}

#[test]
fn a_turn_before_cloud_status_waits_for_watch_support() {
    for watches in [true, false] {
        let mut log = signed_page(HomeKind::Cloud);
        log.state.session_ended(home(), 1);
        log.state.session_opened(home());
        complete(&mut log, 3);
        let state = &mut log.state;
        state.set_sync(SyncState::Live);
        assert!(reads(state, home()).is_empty());
        assert_eq!(shown(state, home(), "old").refresh_error, None);

        cloud_status(state, watches);
        cloud_status(state, watches);
        if watches {
            let request = range(state, home(), 0);
            state.file_range_read(home(), request, piece(0, 3, b"old"), 2);
            assert_eq!(shown(state, home(), "old").refresh_error, None);
        } else {
            let error = shown(state, home(), "old").refresh_error.unwrap();
            assert!(error.contains("automatic updates"));
            assert!(reads(state, home()).is_empty());
            state.open_page(home(), ASKED.into(), 2);
            let retry = whole(state, home());
            answer(state, home(), retry, "old");
            assert_eq!(shown(state, home(), "old").refresh_error, None);
        }
        assert!(reads(state, home()).is_empty());
    }
}

#[test]
fn status_alone_cannot_clear_a_read_failure() {
    let mut log = signed_page(HomeKind::Cloud);
    let state = &mut log.state;
    state.open_page(home(), ASKED.into(), 1);
    let retry = whole(state, home());
    let failure = FileOutcome::Failed {
        why: "Missing".into(),
    };
    state.file_read(home(), retry, failure, 2);
    state.session_ended(home(), 3);
    state.session_opened(home());
    for watches in [false, true] {
        cloud_status(state, watches);
        let file = shown(state, home(), "old");
        assert_eq!(file.refresh_error.as_deref(), Some("Missing"));
        assert!(reads(state, home()).is_empty());
    }
}

#[test]
fn a_files_save_keeps_the_chat_and_its_turns() {
    let mut log = signed_page(HomeKind::Cloud);
    let state = &mut log.state;
    cloud_status(state, true);
    let file = open_for_save(state, home(), ASKED, PATH);
    assert_eq!(file.page_chat, None);
    state
        .save_file(home(), PATH, "new".into(), &file.version.unwrap())
        .unwrap();
    let messages = reads(state, home());
    let [ToHome::WriteFile { request: save, .. }] = &messages[..] else {
        panic!("Expected one save")
    };
    state.open_page(home(), ASKED.into(), 2);
    let opening = whole(state, home());
    answer(state, home(), opening, "old");
    complete(&mut log, 3);
    // The save lands between accepting the ack and finishing the batch.
    let state = &mut log.state;
    state.file_written(
        home(),
        *save,
        FileWrittenOutcome::Written { taken: 3 },
        3,
    );
    assert_eq!(
        shown(state, home(), "new").page_chat,
        Some(chat().to_string())
    );
    assert!(reads(state, home()).is_empty());
    state.set_sync(SyncState::Live);
    let request = range(state, home(), 0);
    state.file_range_read(home(), request, piece(0, 3, b"new"), 4);
    assert!(reads(state, home()).is_empty());

    complete(&mut log, 4);
    let state = &mut log.state;
    state.set_sync(SyncState::Live);
    let late = range(state, home(), 0);
    state.open_chat(None, 5);
    state.file_range_read(home(), late, piece(0, 4, b"late"), 6);
    assert!(state.home_files_view(home()).file.is_none());
    assert!(reads(state, home()).is_empty());
}

#[test]
fn a_turn_ends_with_a_follow_up_still_pending() {
    let mut log = signed_page(HomeKind::Machine);
    let first = send(&mut log);
    take(&mut log, first, 3);
    let next = send(&mut log);
    assert_eq!(log.state.run(&chat()), RunView::Thinking);
    ack(&mut log, first, Outcome::Done);
    log.state.set_sync(SyncState::Live);
    assert_eq!(log.state.run(&chat()), RunView::Thinking);
    let request = whole(&mut log.state, home());
    let ended = log.state.seqs[&chat()].turn_ended;

    // The stop may follow a write, but adds no unread reply.
    take(&mut log, next, 4);
    ack(&mut log, next, Outcome::Stopped);
    log.state.set_sync(SyncState::Live);
    assert_eq!(log.state.seqs[&chat()].turn_ended, ended);
    assert_eq!(log.state.run(&chat()), RunView::Idle);
    assert!(reads(&mut log.state, home()).is_empty());
    answer(&mut log.state, home(), request, "first");
    let request = whole(&mut log.state, home());
    answer(&mut log.state, home(), request, "second");
    shown(&log.state, home(), "second");
    assert!(reads(&mut log.state, home()).is_empty());
}

#[test]
fn joined_acks_and_a_catch_up_each_read_once() {
    let mut log = signed_page(HomeKind::Cloud);
    let first = send(&mut log);
    take(&mut log, first, 3);
    let steer = send(&mut log);
    take(&mut log, steer, 4);
    // The acks can arrive in different batches.
    ack(&mut log, first, Outcome::Done);
    log.state.set_sync(SyncState::Live);
    assert!(reads(&mut log.state, home()).is_empty());
    ack(&mut log, steer, Outcome::Done);
    log.state.set_sync(SyncState::Live);
    let request = range(&mut log.state, home(), 0);
    log.state
        .file_range_read(home(), request, piece(0, 3, b"one"), 1);
    shown(&log.state, home(), "one");
    assert!(reads(&mut log.state, home()).is_empty());

    log.state.set_sync(SyncState::Connecting);
    for n in 5..9 {
        let turn = send(&mut log);
        take(&mut log, turn, n);
        ack(&mut log, turn, Outcome::Done);
    }
    assert!(reads(&mut log.state, home()).is_empty());
    log.state.set_sync(SyncState::Live);
    log.state.set_sync(SyncState::Live);
    let request = range(&mut log.state, home(), 0);
    log.state
        .file_range_read(home(), request, piece(0, 3, b"two"), 2);
    shown(&log.state, home(), "two");
    assert!(reads(&mut log.state, home()).is_empty());
}

#[test]
fn only_the_opening_that_saw_the_ack_follows_it() {
    let mut log = signed_page(HomeKind::Cloud);
    let turn = send(&mut log);
    take(&mut log, turn, 3);
    ack(&mut log, turn, Outcome::Done);
    let state = &mut log.state;
    state.close_file(home());
    state.open_page(home(), ASKED.into(), 1);
    let opening = whole(state, home());
    state.set_sync(SyncState::Live);
    answer(state, home(), opening, "fresh");
    assert!(reads(state, home()).is_empty());

    // A refresh in progress belongs to that chat, even at the same path.
    let turn = send(&mut log);
    take(&mut log, turn, 4);
    ack(&mut log, turn, Outcome::Done);
    let state = &mut log.state;
    state.set_sync(SyncState::Live);
    let late = range(state, home(), 0);
    state.open_chat(None, 2);
    assert!(state.home_files_view(home()).file.is_none());
    state.read_file(home(), ASKED.into(), 3);
    let request = whole(state, home());
    answer(state, home(), request, "files");
    state.file_range_read(home(), late, piece(0, 4, b"late"), 4);
    shown(state, home(), "files");
    state.open_chat(Some(chat()), 5);
    let turn = send(&mut log);
    take(&mut log, turn, 5);
    ack(&mut log, turn, Outcome::Done);
    log.state.set_sync(SyncState::Live);
    assert!(reads(&mut log.state, home()).is_empty());
}

#[test]
fn switching_chats_discards_a_pending_page_read() {
    let mut log = signed_page(HomeKind::Machine);
    let other = ChatId::from_array([0xc2; 16]);
    let request = Request::NewChat {
        chat: other,
        text: "Hello".to_owned(),
        attachments: Vec::new(),
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    let re = log.write(other_device(), asks(None, request));
    log.write(
        home().into(),
        Body::Chat {
            chat: other,
            home: home(),
            title: "Other".to_owned(),
            model: None,
            effort: None,
            level: None,
            re: None,
        },
    );
    ack(&mut log, re, Outcome::Done);
    log.state.set_sync(SyncState::Live);
    let state = &mut log.state;
    state.open_page(HomeId::from_array([0xab; 16]), ASKED.into(), 0);
    assert!(reads(state, home()).is_empty());
    state.refresh_page(home(), ASKED);
    let late = whole(state, home());
    state.open_chat(Some(other), 1);
    state.open_page(home(), ASKED.into(), 2);
    let fresh = whole(state, home());
    answer(state, home(), fresh, "second chat");
    answer(state, home(), late, "first chat");
    let file = shown(state, home(), "second chat");
    assert_eq!(file.page_chat, Some(other.to_string()));
    let turn = send(&mut log);
    ack(&mut log, turn, Outcome::Stopped);
    log.state.set_sync(SyncState::Live);
    assert!(reads(&mut log.state, home()).is_empty());
}

#[test]
fn files_text_is_not_the_chat_page_at_the_same_path() {
    for large in [false, true] {
        let mut log = signed_page(HomeKind::Cloud);
        let state = &mut log.state;
        state.read_file(home(), ASKED.into(), 1);
        let request = whole(state, home());
        answer(state, home(), request, "files");
        assert_eq!(shown(state, home(), "files").page_chat, None);
        state.open_page(home(), ASKED.into(), 2);
        let request = whole(state, home());
        let file = state.home_files_view(home()).file.unwrap();
        assert_eq!(file.page_chat, Some(chat().to_string()));
        assert_eq!(file.state, FileState::Loading);
        let outcome = if large {
            FileOutcome::TooLarge {
                size: MAX_FILE_LEN + 1,
                limit: MAX_FILE_LEN,
            }
        } else {
            FileOutcome::Read {
                path: PATH.into(),
                size: 1,
                data: vec![0xff],
            }
        };
        state.file_read(home(), request, outcome, 3);
        let file = state.home_files_view(home()).file.unwrap();
        assert_eq!(file.page_chat, Some(chat().to_string()));
        assert!(matches!(
            (large, file.state),
            (true, FileState::TooLarge { .. })
                | (false, FileState::Binary { .. })
        ));
        assert!(reads(state, home()).is_empty());
    }
}

#[test]
fn a_failed_manual_retry_keeps_the_hash_for_the_next_change() {
    for kind in [HomeKind::Cloud, HomeKind::Machine] {
        let mut log = signed_page(kind);
        let state = &mut log.state;
        state.refresh_page(home(), ASKED);
        let failed = if kind == HomeKind::Machine {
            whole(state, home())
        } else {
            range(state, home(), 0)
        };
        state.files_unanswered(home(), failed, 1);
        assert!(shown(state, home(), "old").refresh_error.is_some());
        state.open_page(home(), ASKED.into(), 2);
        let retry = whole(state, home());
        state.open_page(home(), ASKED.into(), 3);
        assert!(reads(state, home()).is_empty());
        let failure = FileOutcome::Failed {
            why: "Missing".into(),
        };
        state.file_read(home(), retry, failure, 4);
        let file = shown(state, home(), "old");
        assert_eq!(file.refresh_error.as_deref(), Some("Missing"));
        let watch = state.files.shown(home()).unwrap().to_watch().unwrap();
        assert_eq!(watch.hash, FileHash::of(b"old"));
        if kind == HomeKind::Cloud {
            state.file_differs(home(), PATH, FileChange::Changed, 5);
            let request = range(state, home(), 0);
            state.file_range_read(home(), request, piece(0, 3, b"new"), 6);
        } else {
            let turn = send(&mut log);
            take(&mut log, turn, 3);
            ack(&mut log, turn, Outcome::Done);
            log.state.set_sync(SyncState::Live);
            let request = whole(&mut log.state, home());
            answer(&mut log.state, home(), request, "new");
        }
        assert_eq!(shown(&log.state, home(), "new").refresh_error, None);
        assert!(reads(&mut log.state, home()).is_empty());
    }
}

#[test]
fn old_cloud_reads_only_on_a_personal_retry() {
    let mut log = signed_page(HomeKind::Cloud);
    log.state.watch_status(home(), false);
    let turn = send(&mut log);
    ack(&mut log, turn, Outcome::Stopped);
    let state = &mut log.state;
    state.set_sync(SyncState::Live);
    assert!(reads(state, home()).is_empty());
    assert!(shown(state, home(), "old").refresh_error.is_some());
    state.open_page(home(), ASKED.into(), 1);
    let request = whole(state, home());
    state.files_unanswered(home(), request, 2);
    assert!(shown(state, home(), "old").refresh_error.is_some());
    state.open_page(home(), ASKED.into(), 3);
    let request = whole(state, home());
    answer(state, home(), request, "back");
    assert_eq!(shown(state, home(), "back").refresh_error, None);
    assert!(reads(state, home()).is_empty());
}

#[test]
fn watch_and_turn_share_the_ranges_and_recover_after_failure() {
    for cache in [FileCache::Off, FileCache::Mb100] {
        let (mut state, home) = cloud_page(cache, true);
        state.file_differs(home, PATH, FileChange::Changed, 2);
        state.refresh_page(home, ASKED);
        let request = range(&mut state, home, 0);
        state.files_unanswered(home, request, 3);
        assert!(shown(&state, home, "old").refresh_error.is_some());
        let watched = state.files.shown(home).unwrap().to_watch().unwrap();
        assert_eq!(watched.hash, FileHash::of(b"old"));
        assert!(reads(&mut state, home).is_empty());

        state.file_differs(home, PATH, FileChange::Changed, 4);
        let request = range(&mut state, home, 0);
        state.file_range_read(home, request, piece(0, 3, b"ne"), 5);
        let request = range(&mut state, home, 2);
        shown(&state, home, "old");
        state.file_range_read(home, request, piece(2, 3, b"w"), 6);
        let page = shown(&state, home, "new");
        assert_eq!((page.refresh_error, page.newer), (None, None));
        let kept = state.copies.current(home, PATH, 3);
        assert_eq!(
            kept,
            (cache != FileCache::Off).then(|| FileHash::of(b"new"))
        );
        assert!(reads(&mut state, home).is_empty());

        // A watch completed before idle doesn't cover the turn's last edit.
        state.refresh_page(home, ASKED);
        let request = range(&mut state, home, 0);
        state.file_range_read(home, request, piece(0, 4, b"last"), 8);
        shown(&state, home, "last");
        assert!(reads(&mut state, home).is_empty());
    }
}

#[test]
fn no_personal_read_on_old_cloud_or_after_losing_the_watch() {
    for watches in [false, true] {
        let (mut state, home) = cloud_page(FileCache::Off, watches);
        state.refresh_page(home, ASKED);
        if watches {
            let late = range(&mut state, home, 0);
            state.watch_status(home, false);
            state.file_range_read(home, late, piece(0, 4, b"late"), 2);
        }
        state.refresh_page(home, ASKED);
        let page = shown(&state, home, "old");
        assert!(page.refresh_error.unwrap().contains("automatic updates"));
        assert!(reads(&mut state, home).is_empty());

        state.watch_status(home, true);
        state.refresh_page(home, ASKED);
        let request = range(&mut state, home, 0);
        state.session_ended(home, 3);
        state.set_home_state(home, HomeState::Asleep);
        state.refresh_page(home, ASKED);
        assert!(shown(&state, home, "old").copy.is_some());
        assert!(reads(&mut state, home).is_empty());
        state.session_opened(home);
        state.watch_status(home, true);
        state.file_range_read(home, request, piece(0, 4, b"late"), 4);
        shown(&state, home, "old");
        state.file_differs(home, PATH, FileChange::Changed, 5);
        let request = range(&mut state, home, 0);
        state.file_range_read(home, request, piece(0, 3, b"new"), 6);
        assert_eq!(shown(&state, home, "new").refresh_error, None);
    }
}

#[test]
fn refresh_belongs_to_one_opening_not_just_a_path() {
    for cache in [FileCache::Off, FileCache::Mb100] {
        let (mut state, home) = cloud_page(cache, true);
        state.refresh_page(home, "other.html");
        let machine = state.selected.unwrap();
        state.session_opened(machine);
        state.refresh_page(machine, ASKED);
        assert!(reads(&mut state, home).is_empty());
        state.file_differs(home, PATH, FileChange::Changed, 2);
        let late = range(&mut state, home, 0);
        state.open_page(home, "other.html".into(), 3);
        let _ = reads(&mut state, home);
        state.open_page(home, ASKED.into(), 4);
        let request = whole(&mut state, home);
        answer(&mut state, home, request, "fresh");
        state.refresh_page(home, ASKED);
        let current = range(&mut state, home, 0);
        state.file_range_read(home, late, piece(0, 4, b"late"), 5);
        shown(&state, home, "fresh");
        state.file_differs(home, PATH, FileChange::Gone, 6);
        state.file_range_read(home, current, piece(0, 4, b"late"), 7);
        assert_eq!(shown(&state, home, "fresh").newer, Some(Newer::Gone));
        assert!(!state.copies.has(home, CopyKind::File, PATH.into()));
        state.close_file(home);
        state.refresh_page(home, ASKED);
        assert!(reads(&mut state, home).is_empty());
        assert!(state.home_files_view(home).file.is_none());

        state.read_file(home, ASKED.into(), 8);
        let request = whole(&mut state, home);
        answer(&mut state, home, request, "files");
        state.refresh_page(home, ASKED);
        assert!(reads(&mut state, home).is_empty());
        state.file_differs(home, PATH, FileChange::Changed, 9);
        if cache != FileCache::Off {
            let request = range(&mut state, home, 0);
            state.file_range_read(home, request, piece(0, 3, b"new"), 10);
        }
        assert_eq!(shown(&state, home, "files").newer, Some(Newer::Changed));
        assert!(reads(&mut state, home).is_empty());
    }
}

#[test]
fn only_a_kept_copy_reads_past_the_display_limit() {
    for cache in [FileCache::Off, FileCache::Mb100] {
        for size in [MAX_FILE_LEN + 1, MAX_COPY_LEN + 1] {
            let (mut state, home) = cloud_page(cache, true);
            state.file_differs(home, PATH, FileChange::Changed, 2);
            let request = range(&mut state, home, 0);
            let chunk = vec![b'a'; MAX_FILE_CHUNK_LEN as usize];
            state.file_range_read(home, request, piece(0, size, &chunk), 3);
            if cache != FileCache::Off && size <= MAX_COPY_LEN {
                let next = range(&mut state, home, MAX_FILE_CHUNK_LEN);
                state.file_range_read(
                    home,
                    next,
                    piece(MAX_FILE_CHUNK_LEN, size, &chunk),
                    4,
                );
                let last = range(&mut state, home, MAX_FILE_LEN);
                state.file_range_read(
                    home,
                    last,
                    piece(MAX_FILE_LEN, size, b"a"),
                    5,
                );
                assert!(state.copies.current(home, PATH, size).is_some());
            }
            assert!(shown(&state, home, "old").refresh_error.is_some());
            assert!(reads(&mut state, home).is_empty());
            state.refresh_page(home, ASKED);
            let request = range(&mut state, home, 0);
            state.file_range_read(home, request, piece(0, 1, &[0xff]), 6);
            assert!(shown(&state, home, "old").refresh_error.is_some());
            assert!(reads(&mut state, home).is_empty());
        }
    }
}

#[test]
fn machine_turns_during_open_and_refresh_each_leave_one_read_due() {
    let (mut state, _, home) = with_homes();
    state.session_opened(home);
    state.open_page(home, ASKED.into(), 0);
    let opening = whole(&mut state, home);
    state.refresh_page(home, ASKED);
    assert!(reads(&mut state, home).is_empty());
    answer(&mut state, home, opening, "old");
    let first = whole(&mut state, home);
    state.refresh_page(home, ASKED);
    state.files_unanswered(home, first, 2);
    assert!(shown(&state, home, "old").refresh_error.is_some());
    let second = whole(&mut state, home);
    answer(&mut state, home, second, "new");
    assert_eq!(shown(&state, home, "new").refresh_error, None);
    assert!(reads(&mut state, home).is_empty());
    state.refresh_page(home, ASKED);
    let late = whole(&mut state, home);
    state.refresh_page(home, ASKED);
    state.close_file(home);
    answer(&mut state, home, late, "late");
    assert!(reads(&mut state, home).is_empty());
}

#[test]
fn a_retry_offline_waits_for_the_session_without_waking_it() {
    let (mut state, home) = cloud_page(FileCache::Off, true);
    state.session_ended(home, 2);
    state.set_home_state(home, HomeState::Asleep);
    state.open_page(home, ASKED.into(), 3);
    state.refresh_page(home, ASKED);
    let file = shown(&state, home, "old");
    assert!(file.copy.is_some());
    assert!(file.refresh_error.is_none());
    assert!(reads(&mut state, home).is_empty());
    state.session_opened(home);
    state.watch_status(home, true);
    let request = whole(&mut state, home);
    answer(&mut state, home, request, "back");
    shown(&state, home, "back");
    assert!(reads(&mut state, home).is_empty());
}

#[test]
fn failed_open_is_not_an_automatic_refresh_error() {
    let (mut state, home, _) = with_homes();
    state.session_opened(home);
    state.watch_status(home, true);
    state.open_page(home, "notes.txt".into(), 0);
    assert!(reads(&mut state, home).is_empty());
    state.open_page(home, ASKED.into(), 0);
    let request = whole(&mut state, home);
    state.files_unanswered(home, request, 1);
    let file = state.home_files_view(home).file.unwrap();
    assert!(matches!(file.state, FileState::Failed { .. }));
    assert_eq!(file.refresh_error, None);
    state.refresh_page(home, ASKED);
    assert!(reads(&mut state, home).is_empty());
}

#[test]
fn a_watch_after_dispatch_invalidates_the_incomplete_version() {
    for cache in [FileCache::Off, FileCache::Mb100] {
        let (mut state, home) = cloud_page(cache, true);
        state.refresh_page(home, ASKED);
        let first = range(&mut state, home, 0);
        let size = MAX_FILE_CHUNK_LEN + 1;
        let chunk = vec![b'a'; MAX_FILE_CHUNK_LEN as usize];
        state.file_range_read(home, first, piece(0, size, &chunk), 1);
        let last = range(&mut state, home, MAX_FILE_CHUNK_LEN);
        for _ in 0..2 {
            state.file_differs(home, PATH, FileChange::Changed, 2);
        }
        assert!(reads(&mut state, home).is_empty());
        state.file_range_read(
            home,
            last,
            piece(MAX_FILE_CHUNK_LEN, size, b"b"),
            3,
        );
        shown(&state, home, "old");
        let next = range(&mut state, home, 0);
        state.file_range_read(home, next, piece(0, 3, b"new"), 4);
        shown(&state, home, "new");
        assert!(reads(&mut state, home).is_empty());
    }
}

fn in_files() -> (AccountState, HomeId) {
    let (mut state, home, _) = with_homes();
    state.session_opened(home);
    state.watch_status(home, true);
    state.read_file(home, ASKED.into(), 0);
    let request = whole(&mut state, home);
    answer(&mut state, home, request, "old");
    (state, home)
}

#[test]
fn files_offers_the_new_version_after_failure_or_cache_eviction() {
    for evict in [false, true] {
        let (mut state, home) = in_files();
        state.file_differs(home, PATH, FileChange::Changed, 2);
        let request = range(&mut state, home, 0);
        if evict {
            state.set_file_cache(FileCache::Off);
            state.file_range_read(home, request, piece(0, 3, b"new"), 3);
        } else {
            state.file_differs(home, PATH, FileChange::Changed, 3);
            state.files_unanswered(home, request, 4);
            let next = range(&mut state, home, 0);
            state.file_range_read(home, next, piece(0, 3, b"new"), 5);
            assert_eq!(
                state.copies.current(home, PATH, 3),
                Some(FileHash::of(b"new"))
            );
        }
        assert_eq!(shown(&state, home, "old").newer, Some(Newer::Changed));
        assert!(reads(&mut state, home).is_empty());
    }
}

#[test]
fn a_failed_open_does_not_cancel_an_earlier_copy_refresh() {
    let (mut state, home) = in_files();
    state.file_differs(home, PATH, FileChange::Changed, 2);
    let earlier = range(&mut state, home, 0);
    state.open_page(home, ASKED.into(), 3);
    let personal = whole(&mut state, home);
    state.files_unanswered(home, personal, 4);
    state.file_range_read(home, earlier, piece(0, 3, b"new"), 5);
    assert_eq!(
        state.copies.current(home, PATH, 3),
        Some(FileHash::of(b"new"))
    );
    assert!(matches!(
        state.home_files_view(home).file.unwrap().state,
        FileState::Failed { .. }
    ));
    assert!(reads(&mut state, home).is_empty());
}

#[test]
fn close_keeps_a_changed_copy_queued_or_between_chunks() {
    for queued in [false, true] {
        let (mut state, home) = cloud_page(FileCache::Mb100, true);
        let other = "other.html";
        let blocker = queued.then(|| {
            state.keep_copy(
                home,
                CopyKind::File,
                other.into(),
                FileHash::of(b"x"),
                vec![b'x'],
                1,
            );
            state.file_differs(home, other, FileChange::Changed, 2);
            let messages = reads(&mut state, home);
            let [
                ToHome::ReadFileRange {
                    request,
                    path,
                    refresh: true,
                    ..
                },
            ] = &messages[..]
            else {
                panic!("No blocker")
            };
            assert_eq!(path, other);
            *request
        });
        state.file_differs(home, PATH, FileChange::Changed, 3);
        if let Some(request) = blocker {
            state.close_file(home);
            state.file_range_read(home, request, piece(0, 1, b"y"), 4);
        }
        let first = range(&mut state, home, 0);
        state.file_range_read(home, first, piece(0, 3, b"n"), 5);
        let last = range(&mut state, home, 1);
        if !queued {
            state.close_file(home);
        }
        state.open_page(home, other.into(), 6);
        let messages = reads(&mut state, home);
        let [ToHome::ReadFile { request, .. }] = &messages[..] else {
            panic!("No open")
        };
        state.file_read(
            home,
            *request,
            FileOutcome::Read {
                path: other.into(),
                size: 1,
                data: vec![b'y'],
            },
            7,
        );
        state.file_range_read(home, last, piece(1, 3, b"ew"), 8);
        assert_eq!(
            state.copies.current(home, PATH, 3),
            Some(FileHash::of(b"new"))
        );
        let other = state.home_files_view(home).file.unwrap();
        assert!(
            matches!(other.state, FileState::Text { text, .. } if text == "y")
        );
        assert!(reads(&mut state, home).is_empty());
    }
}

#[test]
fn close_discards_a_display_only_refresh() {
    let (mut state, home) = cloud_page(FileCache::Off, true);
    state.file_differs(home, PATH, FileChange::Changed, 2);
    let request = range(&mut state, home, 0);
    state.close_file(home);
    state.file_range_read(home, request, piece(0, 3, b"n"), 3);
    assert!(reads(&mut state, home).is_empty());
    assert!(!state.copies.has(home, CopyKind::File, PATH.into()));
}

#[test]
fn a_cached_page_survives_an_unreadable_reconnect_answer() {
    for outcome in [
        FileOutcome::TooLarge {
            size: MAX_FILE_LEN + 1,
            limit: MAX_FILE_LEN,
        },
        FileOutcome::Read {
            path: PATH.into(),
            size: 1,
            data: vec![0xff],
        },
    ] {
        let (mut state, home) = cloud_page(FileCache::Mb100, true);
        state.close_file(home);
        state.session_ended(home, 2);
        state.set_home_state(home, HomeState::Asleep);
        state.open_page(home, ASKED.into(), 3);
        let (id, generation) = load(&state);
        state.copy_loaded(id, generation, Some(b"old".to_vec()));
        assert!(shown(&state, home, "old").copy.is_some());
        state.session_opened(home);
        state.watch_status(home, true);
        let request = whole(&mut state, home);
        state.file_read(home, request, outcome, 4);
        assert!(shown(&state, home, "old").refresh_error.is_some());
        assert!(reads(&mut state, home).is_empty());
        state.file_differs(home, PATH, FileChange::Changed, 5);
        let refresh = range(&mut state, home, 0);
        state.file_range_read(home, refresh, piece(0, 3, b"new"), 6);
        assert!(shown(&state, home, "new").refresh_error.is_none());
        assert!(reads(&mut state, home).is_empty());
    }
}

#[test]
fn a_listing_does_not_resend_a_machine_refresh() {
    let (mut state, _, home) = with_homes();
    state.session_opened(home);
    state.open_page(home, ASKED.into(), 0);
    let first = whole(&mut state, home);
    answer(&mut state, home, first, "old");
    state.refresh_page(home, ASKED);
    let request = whole(&mut state, home);
    state.list_files(home, String::new(), 1);
    assert!(matches!(
        &reads(&mut state, home)[..],
        [ToHome::ListFiles { .. }]
    ));
    answer(&mut state, home, request, "new");
    shown(&state, home, "new");
}

#[test]
fn literal_at_in_a_cloud_name_survives_watch_and_read() {
    let (mut state, home, _) = with_homes();
    state.session_opened(home);
    state.watch_status(home, true);
    for (asked, path, wire, data) in [
        ("~/deck.html", "deck.html", "deck.html", b"a"),
        ("~/@deck.html", "@deck.html", "./@deck.html", b"b"),
    ] {
        state.open_page(home, asked.into(), 0);
        let messages = reads(&mut state, home);
        let [
            ToHome::ReadFile {
                request,
                path: sent,
            },
        ] = &messages[..]
        else {
            panic!("No open")
        };
        assert_eq!(sent, asked);
        state.file_read(
            home,
            *request,
            FileOutcome::Read {
                path: path.into(),
                size: 1,
                data: data.to_vec(),
            },
            1,
        );
        state.watch_again(home);
        assert!(state.effects.iter().any(|effect| matches!(effect,
            Effect::Session { message: ToHome::WatchFiles { files }, .. }
            if files.iter().any(|f| f.path == wire && f.hash == FileHash::of(data)))));
        state.file_differs(home, wire, FileChange::Changed, 2);
        let messages = reads(&mut state, home);
        let [
            ToHome::ReadFileRange {
                request,
                path: sent,
                refresh: true,
                ..
            },
        ] = &messages[..]
        else {
            panic!("No refresh")
        };
        assert_eq!(sent, wire);
        state.file_range_read(home, *request, piece(0, 1, data), 3);
        assert_eq!(
            state.copies.current(home, path, 1),
            Some(FileHash::of(data))
        );
    }
    state.file_differs(home, "deck.html", FileChange::Changed, 4);
    let messages = reads(&mut state, home);
    let [ToHome::ReadFileRange { request, path, .. }] = &messages[..] else {
        panic!("No refresh")
    };
    assert_eq!(path, "deck.html");
    state.file_range_read(home, *request, piece(0, 1, b"c"), 5);
    assert_eq!(
        state.copies.current(home, "deck.html", 1),
        Some(FileHash::of(b"c"))
    );
    assert_eq!(
        state.copies.current(home, "@deck.html", 1),
        Some(FileHash::of(b"b"))
    );
    let file = state.home_files_view(home).file.unwrap();
    assert!(matches!(file.state, FileState::Text { text, .. } if text == "b"));
}

fn load(state: &AccountState) -> (CopyId, u64) {
    state
        .effects
        .iter()
        .find_map(|effect| match effect {
            Effect::Copies(CopyJob::Load(id, generation)) =>
                Some((*id, *generation)),
            _ => None,
        })
        .expect("No load")
}

#[test]
fn a_change_during_open_wins_in_either_answer_order() {
    for opening_first in [false, true] {
        let (mut state, home) = cloud_page(FileCache::Mb100, true);
        state.close_file(home);
        state.open_page(home, ASKED.into(), 2);
        let opening = whole(&mut state, home);
        state.file_differs(home, PATH, FileChange::Changed, 3);
        let watch = range(&mut state, home, 0);
        if opening_first {
            answer(&mut state, home, opening, "old");
        }
        state.file_range_read(home, watch, piece(0, 3, b"new"), 4);
        if !opening_first {
            answer(&mut state, home, opening, "old");
        }
        shown(&state, home, "new");
        assert_eq!(
            state.copies.current(home, PATH, 3),
            Some(FileHash::of(b"new"))
        );
        assert!(reads(&mut state, home).is_empty());
    }
}

#[test]
fn a_deleted_file_cannot_return_with_a_late_opening_answer() {
    for (cached, page) in
        [(false, false), (true, false), (false, true), (true, true)]
    {
        let (mut state, home) = cloud_page(FileCache::Mb100, true);
        state.close_file(home);
        if cached {
            state.session_ended(home, 2);
            state.set_home_state(home, HomeState::Asleep);
        }
        if page {
            state.open_page(home, ASKED.into(), 3);
        } else {
            state.read_file(home, ASKED.into(), 3);
        }
        if cached {
            let (id, generation) = load(&state);
            state.copy_loaded(id, generation, Some(b"old".to_vec()));
            state.session_opened(home);
            state.watch_status(home, true);
        }
        let opening = whole(&mut state, home);
        state.file_differs(home, PATH, FileChange::Gone, 4);
        answer(&mut state, home, opening, "old");
        if cached {
            assert_eq!(shown(&state, home, "old").newer, Some(Newer::Gone));
        } else {
            assert!(matches!(
                state.home_files_view(home).file.unwrap().state,
                FileState::Failed { .. }
            ));
        }
        assert!(!state.copies.has(home, CopyKind::File, PATH.into()));
        assert!(reads(&mut state, home).is_empty());
    }
}

#[test]
fn a_delayed_load_cannot_install_or_drop_a_newer_copy() {
    for body in [Some(b"old".to_vec()), None] {
        let (mut state, home) = cloud_page(FileCache::Mb100, true);
        state.close_file(home);
        state.session_ended(home, 2);
        state.set_home_state(home, HomeState::Asleep);
        state.open_page(home, ASKED.into(), 3);
        let (id, generation) = load(&state);
        state.session_opened(home);
        state.watch_status(home, true);
        let opening = whole(&mut state, home);
        state.file_differs(home, PATH, FileChange::Changed, 4);
        let watch = range(&mut state, home, 0);
        state.file_range_read(home, watch, piece(0, 3, b"new"), 5);
        state.copy_loaded(id, generation, body);
        answer(&mut state, home, opening, "new");
        shown(&state, home, "new");
        assert_eq!(
            state.copies.current(home, PATH, 3),
            Some(FileHash::of(b"new"))
        );
        // An ordinary offline opening can still be loading as the
        // previous load for this id comes back.
        state.session_ended(home, 6);
        state.set_home_state(home, HomeState::Asleep);
        state.read_file(home, ASKED.into(), 7);
        state.copy_loaded(id, generation, Some(b"old".to_vec()));
        assert_eq!(
            state.home_files_view(home).file.unwrap().state,
            FileState::Loading
        );
        let (current, version) = load(&state);
        assert_eq!(current, id);
        assert_ne!(version, generation);
        state.copy_loaded(current, version, Some(b"new".to_vec()));
        shown(&state, home, "new");
        assert!(reads(&mut state, home).is_empty());
    }
}

#[test]
fn eviction_preserves_queued_and_repeated_files_notices() {
    for queued in [false, true] {
        for cache in [FileCache::Mb100, FileCache::Off] {
            let (mut state, home, _) = with_homes();
            // Four newer copies push the displayed one past 100 MB.
            let heads = (2..=5).map(|n| {
                let head = CopyHead {
                    home,
                    kind: CopyKind::File,
                    path: format!("other{n}"),
                    hash: FileHash::of(b"x"),
                    size: 25_000_000,
                    matched_at: 1,
                    opened_at: n,
                };
                (CopyId::from_array([n as u8; 16]), head)
            });
            state.copies = Copies::new(FileCache::Mb500, heads.collect()).0;
            state.session_opened(home);
            state.watch_status(home, true);
            state.read_file(home, ASKED.into(), 0);
            let request = whole(&mut state, home);
            answer(&mut state, home, request, "old");
            let path = if queued { "other5" } else { PATH };
            state.file_differs(home, path, FileChange::Changed, 2);
            let messages = reads(&mut state, home);
            let [ToHome::ReadFileRange { request, .. }] = &messages[..] else {
                panic!("No range")
            };
            state.file_differs(home, PATH, FileChange::Changed, 3);
            state.set_file_cache(cache);
            assert!(!state.copies.has(home, CopyKind::File, PATH.into()));
            state.file_range_read(home, *request, piece(0, 1, b"z"), 4);
            assert_eq!(shown(&state, home, "old").newer, Some(Newer::Changed));
            assert!(reads(&mut state, home).is_empty());
        }
    }
}

fn save_read(state: &mut AccountState, home: HomeId, expected: &str) -> u64 {
    let messages = reads(state, home);
    let [
        ToHome::ReadFileRange {
            request,
            path,
            refresh: false,
            ..
        },
    ] = &messages[..]
    else {
        panic!("Expected one personal read")
    };
    assert_eq!(path, expected);
    *request
}

#[test]
fn a_large_file_keeps_its_literal_name_when_save_outlives_the_view() {
    for (asked, wire) in [
        ("~/@deck.pdf", "./@deck.pdf"),
        ("~/~/deck.pdf", "./~/deck.pdf"),
    ] {
        for close in [false, true] {
            let (mut state, home, _) = with_homes();
            state.session_opened(home);
            state.files_status(home, true, false);
            state.read_file(home, asked.into(), 0);
            let messages = reads(&mut state, home);
            let [ToHome::ReadFile { request, .. }] = &messages[..] else {
                panic!("No open")
            };
            let size = MAX_FILE_LEN + 1;
            state.file_read(
                home,
                *request,
                FileOutcome::TooLarge {
                    size,
                    limit: MAX_FILE_LEN,
                },
                1,
            );
            let copying = save_read(&mut state, home, wire);
            let file = state.home_files_view(home).file.unwrap();
            let (tx, mut rx) = oneshot::channel();
            state.read_file_range(&home.to_string(), file.path, 0, 1, tx);
            assert!(reads(&mut state, home).is_empty());
            if close {
                state.close_file(home);
            } else {
                // An invalid offset makes the save continue independently.
                state.file_range_read(home, copying, piece(1, size, b"x"), 2);
            }
            let forwarded = save_read(&mut state, home, wire);
            state.file_range_read(home, forwarded, piece(0, size, b"L"), 3);
            assert_eq!(rx.try_recv().unwrap().unwrap().unwrap().data, b"L");
        }
    }
}

#[test]
fn an_offline_large_file_serves_ranges_from_the_right_copy() {
    for path in ["@deck.pdf", "~/deck.pdf"] {
        let (mut state, home, _) = with_homes();
        state.set_home_state(home, HomeState::Asleep);
        for (name, byte) in [(path, b'L'), ("deck.pdf", b'D')] {
            let data = vec![byte; MAX_FILE_LEN as usize + 1];
            state.keep_copy(
                home,
                CopyKind::File,
                name.into(),
                FileHash::of(&data),
                data,
                1,
            );
        }
        state.read_file(home, format!("~/{path}"), 2);
        let (id, generation) = load(&state);
        let data = vec![b'L'; MAX_FILE_LEN as usize + 1];
        state.copy_loaded(id, generation, Some(data));
        let file = state.home_files_view(home).file.unwrap();
        assert_eq!(file.path, format!("./{path}"));
        let (tx, mut rx) = oneshot::channel();
        state.read_file_range(
            &home.to_string(),
            file.path,
            MAX_FILE_LEN,
            1,
            tx,
        );
        assert_eq!(rx.try_recv().unwrap().unwrap().unwrap().data, b"L");
        assert!(reads(&mut state, home).is_empty());
    }
}

#[test]
fn the_watch_limit_includes_the_literal_prefix() {
    const LIMIT: usize = 1024 * 1024;
    for extra in [0, 1] {
        let (mut state, home, _) = with_homes();
        let path = "@".repeat(LIMIT - 2 + extra);
        state.keep_copy(
            home,
            CopyKind::File,
            path,
            FileHash::of(b"x"),
            vec![b'x'],
            1,
        );
        state.session_opened(home);
        state.watch_status(home, true);
        let sent = state.effects.iter().find_map(|effect| match effect {
            Effect::Session {
                message: ToHome::WatchFiles { files },
                ..
            } => Some(files.iter().map(|file| file.path.len()).sum::<usize>()),
            _ => None,
        });
        assert_eq!(sent, (extra == 0).then_some(LIMIT));
    }
}

#[test]
fn files_keeps_the_readers_version_and_the_newer_copy() {
    for opening_first in [true, false] {
        for bytes in [b"new", b"old"] {
            let (mut state, home) = in_files();
            state.read_file(home, ASKED.into(), 2);
            let opening = whole(&mut state, home);
            state.file_differs(home, PATH, FileChange::Changed, 3);
            let watch = range(&mut state, home, 0);
            if opening_first {
                answer(&mut state, home, opening, "old");
            }
            state.file_range_read(home, watch, piece(0, 3, bytes), 4);
            if !opening_first {
                answer(&mut state, home, opening, "old");
            }
            let newer = (bytes != b"old").then_some(Newer::Changed);
            assert_eq!(shown(&state, home, "old").newer, newer);
            assert_eq!(
                state.copies.current(home, PATH, 3),
                Some(FileHash::of(bytes))
            );
            assert!(reads(&mut state, home).is_empty());
        }
    }
}

#[test]
fn an_interrupted_open_can_show_the_copy_and_resume_watching() {
    for load_first in [true, false] {
        let (mut state, home) = cloud_page(FileCache::Mb100, true);
        state.close_file(home);
        state.open_page(home, ASKED.into(), 2);
        let opening = whole(&mut state, home);
        state.file_differs(home, PATH, FileChange::Changed, 3);
        let interrupted = range(&mut state, home, 0);
        state.session_ended(home, 4);
        state.set_home_state(home, HomeState::Asleep);
        let (id, generation) = load(&state);
        if load_first {
            state.copy_loaded(id, generation, Some(b"old".to_vec()));
            assert!(shown(&state, home, "old").copy.is_some());
        }
        state.session_opened(home);
        state.watch_status(home, true);
        assert!(state.effects.iter().any(|effect| matches!(effect,
            Effect::Session { message: ToHome::WatchFiles { files }, .. }
            if files.iter().any(|f| f.path == PATH && f.hash == FileHash::of(b"old")))));
        assert!(reads(&mut state, home).is_empty());
        state.file_differs(home, PATH, FileChange::Changed, 5);
        let fresh = range(&mut state, home, 0);
        state.file_range_read(home, fresh, piece(0, 3, b"new"), 6);
        if !load_first {
            state.copy_loaded(id, generation, Some(b"old".to_vec()));
        }
        answer(&mut state, home, opening, "old");
        state.file_range_read(home, interrupted, piece(0, 3, b"old"), 7);
        assert!(shown(&state, home, "new").refresh_error.is_none());
        assert!(reads(&mut state, home).is_empty());
    }
}

#[test]
fn a_missing_body_cannot_remove_its_identical_replacement() {
    let (mut state, home) = cloud_page(FileCache::Mb100, true);
    state.close_file(home);
    state.session_ended(home, 2);
    state.set_home_state(home, HomeState::Asleep);
    state.open_page(home, ASKED.into(), 3);
    let (id, generation) = load(&state);
    state.session_opened(home);
    state.watch_status(home, true);
    whole(&mut state, home);
    for bytes in [b"new", b"old"] {
        state.file_differs(home, PATH, FileChange::Changed, 4);
        let watch = range(&mut state, home, 0);
        state.file_range_read(home, watch, piece(0, 3, bytes), 5);
        state.watch_again(home);
    }
    state.copy_loaded(id, generation, None);
    shown(&state, home, "old");
    assert_eq!(
        state.copies.current(home, PATH, 3),
        Some(FileHash::of(b"old"))
    );
    assert!(!state.effects.iter().any(|effect| matches!(effect,
        Effect::Copies(CopyJob::Remove(ids)) if ids.contains(&id))));
    assert!(reads(&mut state, home).is_empty());
}

#[test]
fn saving_a_small_copy_that_grew_uses_its_literal_name() {
    for (path, wire) in
        [("@deck.pdf", "./@deck.pdf"), ("~/deck.pdf", "./~/deck.pdf")]
    {
        let (mut state, home, _) = with_homes();
        state.set_home_state(home, HomeState::Asleep);
        state.keep_copy(
            home,
            CopyKind::File,
            path.into(),
            FileHash::of(b"x"),
            vec![b'x'],
            1,
        );
        let asked = format!("~/{path}");
        state.read_file(home, asked.clone(), 2);
        let (id, generation) = load(&state);
        state.copy_loaded(id, generation, Some(vec![b'x']));
        assert_eq!(state.home_files_view(home).file.unwrap().path, path);
        state.session_opened(home);
        state.files_status(home, true, false);
        let messages = reads(&mut state, home);
        let [
            ToHome::ReadFile {
                request,
                path: sent,
            },
        ] = &messages[..]
        else {
            panic!("No open")
        };
        assert_eq!(sent, &asked);
        let size = MAX_FILE_LEN + 1;
        state.file_read(
            home,
            *request,
            FileOutcome::TooLarge {
                size,
                limit: MAX_FILE_LEN,
            },
            3,
        );
        let copying = save_read(&mut state, home, wire);
        let file = state.home_files_view(home).file.unwrap();
        let (tx, mut rx) = oneshot::channel();
        state.read_file_range(&home.to_string(), file.path, 0, 1, tx);
        assert!(reads(&mut state, home).is_empty());
        state.file_range_read(home, copying, piece(0, size, b"L"), 4);
        assert_eq!(rx.try_recv().unwrap().unwrap().unwrap().data, b"L");
        save_read(&mut state, home, wire);
    }
}

#[test]
fn a_save_supersedes_older_ranges_and_uses_the_original_path() {
    for asked in ["~/@deck.html", "~/~/deck.html"] {
        let (mut state, home, _) = with_homes();
        let path = &asked[2..];
        let wire = format!("./{path}");
        state.set_home_state(
            home,
            HomeState::Online {
                computer: ComputerView::Absent,
            },
        );
        state.watch_status(home, true);
        state.saves_status(home, true, false);
        state.open_page(home, asked.into(), 1);
        let messages = reads(&mut state, home);
        let [ToHome::ReadFile { request, .. }] = &messages[..] else {
            panic!("No open")
        };
        state.file_read(
            home,
            *request,
            FileOutcome::Read {
                path: path.into(),
                size: 3,
                data: b"old".to_vec(),
            },
            2,
        );
        state.refresh_page(home, asked);
        let messages = reads(&mut state, home);
        let [
            ToHome::ReadFileRange {
                request: late,
                path: sent,
                refresh: true,
                ..
            },
        ] = &messages[..]
        else {
            panic!("No refresh")
        };
        assert_eq!(sent, &wire);
        let file = state.home_files_view(home).file.unwrap();
        state
            .save_file(home, &file.path, "new".into(), &file.version.unwrap())
            .unwrap();
        assert!(state.effects.iter().any(|effect| matches!(effect,
            Effect::Session { message: ToHome::WatchFiles { files }, .. }
            if files.is_empty())));
        let output = reads(&mut state, home);
        let [
            ToHome::WriteFile {
                request,
                path: sent,
                ..
            },
        ] = &output[..]
        else {
            panic!("No save")
        };
        assert_eq!(sent, asked);
        state.file_written(
            home,
            *request,
            FileWrittenOutcome::Written { taken: 3 },
            3,
        );
        state.file_range_read(home, *late, piece(0, 3, b"old"), 4);
        let file = state.home_files_view(home).file.unwrap();
        assert!(
            matches!(file.state, FileState::Text { text, .. } if text == "new")
        );
        assert_eq!(
            state.copies.current(home, path, 3),
            Some(FileHash::of(b"new"))
        );
        assert!(reads(&mut state, home).is_empty());
    }
}

fn open_for_save(
    state: &mut AccountState,
    home: HomeId,
    asked: &str,
    answered: &str,
) -> FileView {
    state.read_file(home, asked.into(), 1);
    let messages = reads(state, home);
    let [ToHome::ReadFile { request, path }] = &messages[..] else {
        panic!("Expected one open")
    };
    assert_eq!(path, asked);
    state.file_read(
        home,
        *request,
        FileOutcome::Read {
            path: answered.into(),
            size: 3,
            data: b"old".to_vec(),
        },
        2,
    );
    state.home_files_view(home).file.unwrap()
}

#[test]
fn a_save_cannot_target_an_identical_sibling() {
    for literal in ["@deck.html", "~/deck.html"] {
        let (mut state, home, _) = with_homes();
        let computer = ComputerView::Absent;
        state.set_home_state(home, HomeState::Online { computer });
        state.saves_status(home, true, false);
        let asked = format!("~/{literal}");
        let old = open_for_save(&mut state, home, &asked, literal);
        assert_eq!(old.path, literal);
        let other = open_for_save(&mut state, home, "~/deck.html", "deck.html");
        assert_eq!(other.version, old.version);
        let base = old.version.unwrap();
        let saved = state.save_file(home, &old.path, "new".into(), &base);
        assert_eq!(saved.unwrap_err().message, "That file isn't open");
        assert!(reads(&mut state, home).is_empty());
    }
}

const ABSOLUTE: &str = "/Users/me/lexebot/deck.html";
const ANSWERED: &str = "~/lexebot/deck.html";

fn machine_save() -> (AccountState, HomeId, u64) {
    let (mut state, _, home) = with_homes();
    let computer = ComputerView::Absent;
    state.set_home_state(home, HomeState::Online { computer });
    state.saves_status(home, true, false);
    let old = open_for_save(&mut state, home, ABSOLUTE, ANSWERED);
    let base = old.version.unwrap();
    state
        .save_file(home, &old.path, "new".into(), &base)
        .unwrap();
    let output = reads(&mut state, home);
    let [
        ToHome::WriteFile {
            request,
            path: sent,
            ..
        },
    ] = &output[..]
    else {
        panic!("Expected one save")
    };
    assert_eq!(sent, ANSWERED);
    (state, home, *request)
}

#[test]
fn a_machine_save_follows_the_answered_path() {
    let (mut state, home, request) = machine_save();
    let reopened = open_for_save(&mut state, home, ANSWERED, ANSWERED);
    assert_eq!(reopened.save, Some(FileSaveState::Saving { waking: false }));
    let base = reopened.version.unwrap();
    assert!(
        state
            .save_file(home, ANSWERED, "two".into(), &base)
            .is_err()
    );
    assert!(reads(&mut state, home).is_empty());
    state.file_written(
        home,
        request,
        FileWrittenOutcome::Written { taken: 3 },
        3,
    );
    let file = state.home_files_view(home).file.unwrap();
    assert_eq!(file.save, None);
    assert!(
        matches!(file.state, FileState::Text { text, .. } if text == "new")
    );
}

#[test]
fn a_machine_save_lands_before_the_reopen_answers() {
    let other = "/Users/other/lexebot/deck.html";
    for path in [ANSWERED, other, ABSOLUTE] {
        let (mut state, home, save) = machine_save();
        state.read_file(home, path.into(), 3);
        let messages = reads(&mut state, home);
        let [ToHome::ReadFile { request, .. }] = &messages[..] else {
            panic!("Expected a reopen")
        };
        state.file_written(
            home,
            save,
            FileWrittenOutcome::Written { taken: 3 },
            4,
        );
        let read = |path: &str, data: &[u8]| FileOutcome::Read {
            path: path.into(),
            size: data.len() as u64,
            data: data.into(),
        };
        let answered = if path == other { other } else { ANSWERED };
        state.file_read(home, *request, read(answered, b"old"), 5);
        if path != other {
            let messages = reads(&mut state, home);
            let [
                ToHome::ReadFile {
                    request,
                    path: sent,
                },
            ] = &messages[..]
            else {
                panic!("Expected one fresh read of {path}")
            };
            assert_eq!(sent, path);
            let file = state.home_files_view(home).file.unwrap();
            assert_eq!(file.state, FileState::Loading);
            state.file_read(home, *request, read(ANSWERED, b"new"), 6);
        }
        let file = state.home_files_view(home).file.unwrap();
        let expected = if path == other { "old" } else { "new" };
        assert!(
            matches!(file.state, FileState::Text { text, .. } if text == expected)
        );
        assert_eq!(file.path, answered);
        assert_eq!(file.save, None);
        assert!(reads(&mut state, home).is_empty());
    }
}

fn open_large(state: &mut AccountState, home: HomeId, size: u64) {
    state.files_status(home, true, false);
    state.read_file(home, ASKED.into(), 2);
    let opening = whole(state, home);
    let limit = MAX_FILE_LEN;
    state.file_read(home, opening, FileOutcome::TooLarge { size, limit }, 3);
}

#[test]
fn a_final_range_cannot_restore_a_deleted_file() {
    let (mut state, home) = in_files();
    let size = MAX_FILE_LEN + 1;
    open_large(&mut state, home, size);
    let chunk = vec![b'x'; MAX_FILE_CHUNK_LEN as usize];
    for offset in [0, MAX_FILE_CHUNK_LEN] {
        let request = save_read(&mut state, home, PATH);
        state.file_range_read(home, request, piece(offset, size, &chunk), 4);
    }
    let last = save_read(&mut state, home, PATH);
    let (tx, mut rx) = oneshot::channel();
    state.read_file_range(&home.to_string(), PATH.into(), size - 1, 1, tx);
    assert!(rx.try_recv().unwrap().is_none());
    state.file_differs(home, PATH, FileChange::Gone, 5);
    state.file_range_read(home, last, piece(size - 1, size, b"z"), 6);
    assert!(!state.copies.has(home, CopyKind::File, PATH.into()));
    assert!(rx.try_recv().unwrap().unwrap().is_err());
    assert!(reads(&mut state, home).is_empty());
}

#[test]
fn deletion_answers_reads_waiting_for_a_local_body() {
    let (mut state, home) = in_files();
    let size = MAX_FILE_LEN + 1;
    let data = vec![b'x'; size as usize];
    state.keep_copy(
        home,
        CopyKind::File,
        PATH.into(),
        FileHash::of(&data),
        data.clone(),
        1,
    );
    state.watch_again(home);
    open_large(&mut state, home, size);
    let (id, generation) = load(&state);
    let (tx, mut rx) = oneshot::channel();
    state.read_file_range(&home.to_string(), PATH.into(), 0, 1, tx);
    assert!(rx.try_recv().unwrap().is_none());
    state.file_differs(home, PATH, FileChange::Gone, 4);
    assert!(rx.try_recv().unwrap().unwrap().is_err());
    state.copy_loaded(id, generation, Some(data));
    assert!(!state.copies.has(home, CopyKind::File, PATH.into()));
    assert!(matches!(
        state.home_files_view(home).file.unwrap().state,
        FileState::Failed { .. }
    ));
    assert!(reads(&mut state, home).is_empty());
}
