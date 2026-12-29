//! A home's memory: the lines of its `memory` record that wait, and the
//! entries its `memory_entry` records leave.

use lexe_sha256::sha256;

use super::*;
use crate::log::{
    EntryId, EntryOp, MAX_MEMORY_LEN,
    erase::husk,
    model::memory::{HomeMemory, MemoryEntry},
};

/// A `memory_entry` record of [`home`].
fn entry_body(op: EntryOp) -> Body {
    Body::MemoryEntry { home: home(), op }
}

pub(super) fn add(text: &str) -> Body {
    let text = text.to_owned();
    entry_body(EntryOp::Add { text, of: None })
}

/// An `add` of `text` that enters the line `of`.
pub(super) fn enter(of: EntryId, text: &str) -> Body {
    let (text, of) = (text.to_owned(), Some(of));
    entry_body(EntryOp::Add { text, of })
}

pub(super) fn change(entry: EntryId, text: &str) -> Body {
    let text = text.to_owned();
    entry_body(EntryOp::Change { entry, text })
}

pub(super) fn bump(entry: EntryId) -> Body {
    entry_body(EntryOp::Bump { entry })
}

pub(super) fn remove(entry: EntryId) -> Body {
    entry_body(EntryOp::Remove { entry })
}

/// Writes `body` as `writer` at `at`, which the model accepts.
fn ok_at(
    log: &mut Log,
    writer: impl Into<WriterId>,
    at: u64,
    body: Body,
) -> RecordRef {
    let (seq, name, result) = log.write_at(writer, at, body);
    result.unwrap_or_else(|e| panic!("seq {seq}: {e}"));
    name
}

/// The memory of [`home`], which some record wrote.
fn memory(log: &Log) -> &HomeMemory {
    log.model.memory(&home()).expect("A memory")
}

/// The entry `id` of [`home`]'s memory, or the line that waits.
fn entry(log: &Log, id: EntryId) -> Option<MemoryEntry<'_>> {
    memory(log)
        .listed()
        .into_iter()
        .find(|entry| entry.id == id)
}

/// What [`home`]'s memory lists, in its order: each text, when it was
/// recorded and when it last came up.
fn listed(log: &Log) -> Vec<(&str, Option<u64>, Option<u64>)> {
    let listed = memory(log).listed().into_iter();
    listed
        .map(|entry| (entry.text, entry.recorded, entry.last_came_up))
        .collect()
}

/// An `add` makes an entry under its own name, recorded and last come up
/// at the record's `at`, with the record's sequence number.
#[test]
fn an_add_makes_an_entry() {
    let mut log = Log::new();
    assert_eq!(log.model.memory(&home()), None);

    let tea = ok_at(&mut log, home(), 5_000, add("Likes tea"));
    let id = EntryId::of_add(tea);
    assert_eq!(id.line, None);
    let expected = MemoryEntry {
        id,
        text: "Likes tea",
        seq: Some(2),
        recorded: Some(5_000),
        last_came_up: Some(5_000),
        waits: false,
    };
    assert_eq!(memory(&log).listed(), [expected]);
    assert_eq!(memory(&log).text(), None);

    // A device's is an entry as the home's is.
    let novel = ok_at(&mut log, device(), 6_000, add("Works on a novel"));
    assert_eq!(novel.writer, device());
    let texts = [
        ("Likes tea", Some(5_000), Some(5_000)),
        ("Works on a novel", Some(6_000), Some(6_000)),
    ];
    assert_eq!(listed(&log), texts);
}

/// An entry's records are a device's or its home's: another home's, and
/// one for a home unknown or retired, are rejected, whatever they do.
#[test]
fn an_entrys_writers() {
    let mut log = Log::new();
    log.ok(device(), home_body(other_home(), false));
    let tea = EntryId::of_add(log.ok(home(), add("Likes tea")));
    log.ok(device(), change(tea, "Likes green tea"));
    log.ok(device(), bump(tea));

    for body in [add("Likes coffee"), bump(tea), remove(tea)] {
        let rejection = log.rejects(other_home(), body);
        assert_eq!(rejection, Rejection::NotItsHome);
    }
    let op = EntryOp::Add {
        text: "Likes coffee".to_owned(),
        of: None,
    };
    let unknown = Body::MemoryEntry {
        home: third_home(),
        op: op.clone(),
    };
    assert_eq!(log.rejects(device(), unknown), Rejection::UnknownHome);
    assert_eq!(log.model.memory(&third_home()), None);

    log.ok(device(), home_body(other_home(), true));
    let home = other_home();
    let retired = Body::MemoryEntry { home, op };
    assert_eq!(log.rejects(device(), retired), Rejection::HomeRetired);
    assert_eq!(log.model.memory(&other_home()), None);
    assert_eq!(listed(&log), [("Likes green tea", Some(0), Some(0))]);
}

/// A `change`, a `bump` and a `remove` name an entry of the home then: one
/// that names none, or another home's, is rejected, and leaves a home
/// that has no memory without one.
#[test]
fn an_entry_that_isnt_there() {
    let mut log = Log::new();
    log.ok(device(), home_body(other_home(), false));
    let nobodys = EntryId::of_add(RecordRef {
        writer: device(),
        n: 40,
    });
    for body in [change(nobodys, "Likes tea"), bump(nobodys), remove(nobodys)] {
        assert_eq!(log.rejects(device(), body), Rejection::NoEntry);
    }
    assert_eq!(log.model.memory(&home()), None);

    // An entry is its home's alone.
    let tea = EntryId::of_add(log.ok(device(), add("Likes tea")));
    for op in [
        EntryOp::Change {
            entry: tea,
            text: "Likes coffee".to_owned(),
        },
        EntryOp::Bump { entry: tea },
        EntryOp::Remove { entry: tea },
    ] {
        let home = other_home();
        let theirs = Body::MemoryEntry { home, op };
        assert_eq!(log.rejects(device(), theirs), Rejection::NoEntry);
    }
    assert_eq!(log.model.memory(&other_home()), None);
    assert_eq!(listed(&log), [("Likes tea", Some(0), Some(0))]);

    // A line that waits is no entry until an `add` enters it.
    let text = log.ok(device(), memory_body(home(), "Likes tea"));
    let line = EntryId::of_line(text, 0);
    assert!(entry(&log, line).is_some_and(|entry| entry.waits));
    for body in [change(line, "Likes coffee"), bump(line), remove(line)] {
        assert_eq!(log.rejects(device(), body), Rejection::NoEntry);
    }
}

/// A `change` replaces the entry's text, and moves when it last came up to
/// its record's `at` if that is later, and never when it was recorded.
#[test]
fn a_change_replaces_the_text() {
    let mut log = Log::new();
    let tea = EntryId::of_add(ok_at(&mut log, home(), 5_000, add("Likes tea")));

    ok_at(&mut log, home(), 7_000, change(tea, "Likes green tea"));
    assert_eq!(
        listed(&log),
        [("Likes green tea", Some(5_000), Some(7_000))]
    );

    // One written earlier, as a device offline writes it, holds the text,
    // as it is later in the log, and moves no time back.
    ok_at(&mut log, device(), 6_000, change(tea, "Likes black tea"));
    assert_eq!(
        listed(&log),
        [("Likes black tea", Some(5_000), Some(7_000))]
    );
    assert_eq!(entry(&log, tea).unwrap().seq, Some(2));
}

/// A `bump` moves when the entry last came up to its record's `at`, if
/// that is later, and nothing else.
#[test]
fn a_bump_moves_when_it_last_came_up() {
    let mut log = Log::new();
    let tea =
        EntryId::of_add(ok_at(&mut log, device(), 5_000, add("Likes tea")));
    let changed = memory(&log).changed();
    let writer = device();
    assert_eq!(changed, Some(Change { writer, at: 5_000 }));

    ok_at(&mut log, home(), 8_000, bump(tea));
    assert_eq!(listed(&log), [("Likes tea", Some(5_000), Some(8_000))]);
    ok_at(&mut log, home(), 7_000, bump(tea));
    assert_eq!(listed(&log), [("Likes tea", Some(5_000), Some(8_000))]);

    // What the memory says is as the device left it.
    assert_eq!(memory(&log).changed(), changed);
}

/// A `remove` is final: every later record that names the entry is
/// rejected, and of two writers' records for one entry, the removal holds
/// whichever the log has first.
#[test]
fn a_removal_is_final() {
    let mut log = Log::new();
    let tea = EntryId::of_add(log.ok(home(), add("Likes tea")));
    let novel = EntryId::of_add(log.ok(home(), add("Works on a novel")));

    log.ok(device(), remove(tea));
    assert_eq!(listed(&log), [("Works on a novel", Some(0), Some(0))]);
    for body in [change(tea, "Likes coffee"), bump(tea), remove(tea)] {
        assert_eq!(log.rejects(home(), body), Rejection::NoEntry);
    }
    assert_eq!(listed(&log), [("Works on a novel", Some(0), Some(0))]);

    // The other way round, the change holds until the removal.
    log.ok(home(), change(novel, "Finished the novel"));
    log.ok(device(), remove(novel));
    assert!(memory(&log).listed().is_empty());
    assert!(memory(&log).is_empty());
}

/// Who last changed what a memory says: the writer of its latest `memory`,
/// `add` that enters no line, `change` or `remove`.
#[test]
fn who_last_changed_a_memory() {
    let mut log = Log::new();
    let changed = |log: &Log| memory(log).changed().map(|c| (c.writer, c.at));
    let agent = WriterId::from(home());

    ok_at(&mut log, device(), 1_000, memory_body(home(), "Likes tea"));
    assert_eq!(changed(&log), Some((device(), 1_000)));
    let novel = ok_at(&mut log, home(), 2_000, add("Works on a novel"));
    assert_eq!(changed(&log), Some((agent, 2_000)));
    let novel = EntryId::of_add(novel);
    ok_at(
        &mut log,
        device(),
        3_000,
        change(novel, "Finished the novel"),
    );
    assert_eq!(changed(&log), Some((device(), 3_000)));
    ok_at(&mut log, home(), 4_000, remove(novel));
    assert_eq!(changed(&log), Some((agent, 4_000)));

    // A rejected record changes nothing, and neither does a change of a
    // kind this release doesn't know.
    assert_eq!(log.rejects(device(), bump(novel)), Rejection::NoEntry);
    ok_at(&mut log, device(), 5_000, entry_body(EntryOp::Unknown));
    assert_eq!(changed(&log), Some((agent, 4_000)));
}

/// An `add` that enters a line leaves who last changed the memory as it
/// was: after a device's text, the device, whoever enters its lines.
#[test]
fn entering_a_line_is_no_change_of_the_memory() {
    let mut log = Log::new();
    let changed = |log: &Log| memory(log).changed().map(|c| (c.writer, c.at));

    let text = "Likes tea\nWorks on a novel";
    let text = ok_at(&mut log, device(), 1_000, memory_body(home(), text));
    let tea = EntryId::of_line(text, 0);
    ok_at(&mut log, home(), 2_000, enter(tea, "Likes tea"));
    assert_eq!(changed(&log), Some((device(), 1_000)));
    let novel = EntryId::of_line(text, 1);
    ok_at(&mut log, device(), 3_000, enter(novel, "Works on a novel"));
    assert_eq!(changed(&log), Some((device(), 1_000)));
    let said = listed(&log).into_iter().map(|(text, ..)| text);
    assert_eq!(said.collect::<Vec<_>>(), ["Likes tea", "Works on a novel"]);

    // A change of an entered line is one as any entry's is.
    ok_at(&mut log, home(), 4_000, change(tea, "Likes green tea"));
    assert_eq!(changed(&log), Some((WriterId::from(home()), 4_000)));
}

/// Each line of a `memory` record that isn't blank waits, numbered from 0
/// without the blank ones, without the spaces around it, and with neither
/// time.
#[test]
fn a_texts_lines_wait() {
    let mut log = Log::new();
    let text = "Likes tea\n\n  Works on a novel  \r\n \nAllergic to nuts\n";
    let name = log.ok(device(), memory_body(home(), text));

    let lines = ["Likes tea", "Works on a novel", "Allergic to nuts"];
    let expected = (0..).zip(lines).map(|(line, text)| MemoryEntry {
        id: EntryId::of_line(name, line),
        text,
        seq: None,
        recorded: None,
        last_came_up: None,
        waits: true,
    });
    assert_eq!(memory(&log).listed(), expected.collect::<Vec<_>>());
    assert_eq!(memory(&log).text().unwrap().name, name);

    // The text itself is kept as it was written.
    assert_eq!(memory(&log).text().unwrap().memory.text, text);
    assert_eq!(memory(&log).joined(), text);
    assert!(memory(&log).is_text_alone());
}

/// An `add` with `of` enters a line: an entry under the line's id, with
/// the `add`'s text and neither time, which the line no longer waits
/// beside. A change or a bump then dates when it last came up alone.
#[test]
fn an_add_enters_a_line() {
    let mut log = Log::new();
    let text =
        log.ok(device(), memory_body(home(), "Likes tea\nWorks on a novel"));
    let (tea, novel) = (EntryId::of_line(text, 0), EntryId::of_line(text, 1));

    ok_at(&mut log, home(), 5_000, enter(novel, "Works on a novel"));
    let entered = MemoryEntry {
        id: novel,
        text: "Works on a novel",
        seq: Some(3),
        recorded: None,
        last_came_up: None,
        waits: false,
    };
    assert_eq!(entry(&log, novel), Some(entered));
    assert!(entry(&log, tea).unwrap().waits);
    assert_eq!(memory(&log).listed().len(), 2);
    assert!(!memory(&log).is_text_alone());

    // The entry holds the text its `add` carries, not the line's.
    ok_at(&mut log, device(), 6_000, enter(tea, "Likes green tea"));
    let texts = [
        ("Likes green tea", None, None),
        ("Works on a novel", None, None),
    ];
    assert_eq!(listed(&log), texts);

    ok_at(&mut log, home(), 7_000, bump(tea));
    ok_at(&mut log, home(), 8_000, change(novel, "Finished the novel"));
    let texts = [
        ("Likes green tea", None, Some(7_000)),
        ("Finished the novel", None, Some(8_000)),
    ];
    assert_eq!(listed(&log), texts);
}

/// A line is entered once, whoever enters it: a second `add` that names
/// it is rejected, even after the entry is removed.
#[test]
fn a_line_is_entered_once() {
    let mut log = Log::new();
    let text = log.ok(device(), memory_body(home(), "Likes tea"));
    let tea = EntryId::of_line(text, 0);

    log.ok(home(), enter(tea, "Likes tea"));
    let again = enter(tea, "Likes tea, again");
    assert_eq!(log.rejects(device(), again.clone()), Rejection::NoLine);
    assert_eq!(listed(&log), [("Likes tea", None, None)]);

    log.ok(device(), remove(tea));
    assert_eq!(log.rejects(home(), again), Rejection::NoLine);
    assert!(memory(&log).listed().is_empty());
}

/// An `add` enters a line of the home's latest `memory` record alone: one
/// that names another record, an earlier text, no line, or an entry is
/// rejected, as is any while the home has no text.
#[test]
fn an_add_enters_only_the_latest_texts_lines() {
    let mut log = Log::new();
    let nobodys = RecordRef {
        writer: device(),
        n: 40,
    };
    let no_text = enter(EntryId::of_line(nobodys, 0), "Likes tea");
    assert_eq!(log.rejects(device(), no_text.clone()), Rejection::NoLine);
    assert_eq!(log.model.memory(&home()), None);

    let first = log.ok(device(), memory_body(home(), "Likes tea"));
    let added = log.ok(home(), add("Works on a novel"));
    let second = log.ok(home(), memory_body(home(), "Likes coffee"));

    // The first text's line went with it, and another record has none.
    let earlier = enter(EntryId::of_line(first, 0), "Likes tea");
    assert_eq!(log.rejects(device(), earlier), Rejection::NoLine);
    assert_eq!(log.rejects(device(), no_text), Rejection::NoLine);
    let of_add = enter(EntryId::of_line(added, 0), "Works on a novel");
    assert_eq!(log.rejects(device(), of_add), Rejection::NoLine);

    // The record's name alone names no line of it.
    let whole = enter(EntryId::of_add(second), "Likes coffee");
    assert_eq!(log.rejects(device(), whole), Rejection::NoLine);
    // Another writer's record of the same count isn't the text either.
    let theirs = RecordRef {
        writer: device(),
        n: second.n,
    };
    let other = enter(EntryId::of_line(theirs, 0), "Likes coffee");
    assert_eq!(log.rejects(device(), other), Rejection::NoLine);

    assert_eq!(listed(&log), [("Likes coffee", None, None)]);
    log.ok(device(), enter(EntryId::of_line(second, 0), "Likes coffee"));
    assert!(!entry(&log, EntryId::of_line(second, 0)).unwrap().waits);
}

/// A `memory` record replaces everything: each entry until then is gone,
/// for good, and its own lines wait, whichever lines of the text before
/// were entered.
#[test]
fn a_memory_record_replaces_the_entries() {
    let mut log = Log::new();
    let first = log.ok(device(), memory_body(home(), "Likes tea"));
    let tea = EntryId::of_line(first, 0);
    log.ok(home(), enter(tea, "Likes tea"));
    let novel = EntryId::of_add(log.ok(home(), add("Works on a novel")));
    assert_eq!(memory(&log).listed().len(), 2);

    let second = log.ok(device(), memory_body(home(), "Likes coffee"));
    assert_eq!(listed(&log), [("Likes coffee", None, None)]);
    assert!(memory(&log).is_text_alone());
    for gone in [tea, novel] {
        for body in [change(gone, "Likes tea"), bump(gone), remove(gone)] {
            assert_eq!(log.rejects(home(), body), Rejection::NoEntry);
        }
    }

    // Line 0 of the new text is another line than line 0 of the old.
    let coffee = EntryId::of_line(second, 0);
    log.ok(home(), enter(coffee, "Likes coffee"));
    assert!(!entry(&log, coffee).unwrap().waits);

    // A cleared memory holds nothing.
    log.ok(device(), memory_body(home(), ""));
    assert!(memory(&log).is_empty());
    assert_eq!(log.rejects(home(), bump(coffee)), Rejection::NoEntry);
}

/// The memory lists first what never came up, by its lines' numbers, then
/// the rest by when it last came up, the latest last; and of two that last
/// came up at once, the one added first comes first.
#[test]
fn a_memorys_order() {
    let mut log = Log::new();
    let text = "Line 0\nLine 1\nLine 2\nLine 3";
    let text = log.ok(device(), memory_body(home(), text));
    let line = |line| EntryId::of_line(text, line);

    // Entered out of order, lines stay in the text's.
    log.ok(home(), enter(line(2), "Line 2"));
    log.ok(home(), enter(line(0), "Line 0"));
    let late = EntryId::of_add(ok_at(&mut log, home(), 9_000, add("Late")));
    let early = EntryId::of_add(ok_at(&mut log, home(), 4_000, add("Early")));
    let twin = EntryId::of_add(ok_at(&mut log, device(), 4_000, add("Twin")));
    let texts = |log: &Log| {
        let listed = memory(log).listed().into_iter();
        listed
            .map(|entry| entry.text.to_owned())
            .collect::<Vec<_>>()
    };
    let order = [
        "Line 0", "Line 1", "Line 2", "Line 3", "Early", "Twin", "Late",
    ];
    assert_eq!(texts(&log), order);

    // A line that came up sorts with the dated, and one that came up last
    // is the last.
    ok_at(&mut log, home(), 5_000, bump(line(0)));
    ok_at(&mut log, home(), 9_500, bump(early));
    let order = [
        "Line 1", "Line 2", "Line 3", "Twin", "Line 0", "Late", "Early",
    ];
    assert_eq!(texts(&log), order);

    // At the same time, by their `add`s' sequence numbers.
    ok_at(&mut log, home(), 9_500, bump(twin));
    ok_at(&mut log, home(), 9_500, bump(late));
    let order = [
        "Line 1", "Line 2", "Line 3", "Line 0", "Late", "Early", "Twin",
    ];
    assert_eq!(texts(&log), order);

    // As one text, it is the same, each on a line.
    assert_eq!(memory(&log).joined(), order.join("\n"));
}

/// A memory counts the bytes of its entries' texts and of the lines that
/// wait, and nothing else of them.
#[test]
fn a_memorys_length() {
    let mut log = Log::new();
    assert_eq!(HomeMemory::default().len(), 0);
    let text = log.ok(device(), memory_body(home(), " Likes tea \n\nCafé\n"));
    assert_eq!(memory(&log).len(), "Likes tea".len() + "Café".len());

    log.ok(home(), enter(EntryId::of_line(text, 0), "Likes green tea"));
    let novel = EntryId::of_add(log.ok(home(), add("Works on a novel")));
    let len = "Likes green tea".len() + "Café".len() + "Works on a novel".len();
    assert_eq!(memory(&log).len(), len);

    log.ok(home(), change(novel, "Novel"));
    log.ok(home(), remove(EntryId::of_line(text, 0)));
    assert_eq!(memory(&log).len(), "Café".len() + "Novel".len());
}

/// An entry's text longer than the cap is cut to it, at a character's edge,
/// whether an `add` or a `change` wrote it, and neither is rejected for it.
#[test]
fn an_entrys_text_is_cut() {
    let mut log = Log::new();
    // The last `é` would straddle the cap.
    let long = "a".repeat(MAX_MEMORY_LEN - 1) + "é and more";
    let cut = "a".repeat(MAX_MEMORY_LEN - 1);

    let added = EntryId::of_add(log.ok(home(), add(&long)));
    assert_eq!(entry(&log, added).unwrap().text, cut);
    let short = EntryId::of_add(log.ok(home(), add("Likes tea")));
    log.ok(home(), change(short, &long));
    assert_eq!(entry(&log, short).unwrap().text, cut);

    let text = log.ok(device(), memory_body(home(), "Likes tea"));
    let line = EntryId::of_line(text, 0);
    log.ok(home(), enter(line, &long));
    assert_eq!(entry(&log, line).unwrap().text, cut);
}

/// A change of a kind this release doesn't know is accepted and changes
/// nothing, but for a home that isn't its record's to write.
#[test]
fn an_unknown_change_changes_nothing() {
    let mut log = Log::new();
    log.ok(device(), home_body(other_home(), false));
    let tea = EntryId::of_add(log.ok(home(), add("Likes tea")));
    let before = memory(&log).clone();

    log.ok(device(), entry_body(EntryOp::Unknown));
    log.ok(home(), entry_body(EntryOp::Unknown));
    assert_eq!(*memory(&log), before);
    assert!(entry(&log, tea).is_some());

    let unknown = entry_body(EntryOp::Unknown);
    assert_eq!(log.rejects(other_home(), unknown), Rejection::NotItsHome);
}

/// The rules read no text: the same records with every text emptied, as
/// husks of them would have it, get the same verdicts, and leave the same
/// entries but for their texts. An `add` may so name a line that its text
/// doesn't have.
#[test]
fn the_rules_read_no_text() {
    /// Plays the records, with their texts or without; returns the log,
    /// and each entry's id, sequence number and times, in id order.
    fn play(
        with_text: bool,
    ) -> (Log, Vec<(EntryId, Option<u64>, Option<u64>, Option<u64>)>) {
        let t = |text: &'static str| if with_text { text } else { "" };
        let mut log = Log::new();
        let text = log.ok(
            device(),
            memory_body(home(), t("Likes tea\nWorks on a novel")),
        );
        let line = |line| EntryId::of_line(text, line);
        ok_at(
            &mut log,
            home(),
            1_000,
            enter(line(1), t("Works on a novel")),
        );
        // The text has no line 5, and holds no text at all once emptied.
        ok_at(
            &mut log,
            home(),
            2_000,
            enter(line(5), t("Allergic to nuts")),
        );
        let _ = log.write_at(device(), 3_000, enter(line(1), t("Again")));
        let added = ok_at(&mut log, device(), 4_000, add(t("Has a cat")));
        let added = EntryId::of_add(added);
        ok_at(&mut log, home(), 5_000, change(added, t("Has two cats")));
        ok_at(&mut log, home(), 6_000, bump(line(1)));
        ok_at(&mut log, device(), 7_000, remove(line(5)));
        let _ = log.write_at(home(), 8_000, change(line(5), t("Allergic")));
        let _ = log.write_at(home(), 9_000, bump(line(0)));

        let mut entries = memory(&log)
            .listed()
            .into_iter()
            .filter(|entry| !entry.waits)
            .map(|e| (e.id, e.seq, e.recorded, e.last_came_up))
            .collect::<Vec<_>>();
        entries.sort();
        (log, entries)
    }

    let (with, entries) = play(true);
    let (without, emptied) = play(false);
    let rejected = [
        (5, Rejection::NoLine),
        (10, Rejection::NoEntry),
        (11, Rejection::NoEntry),
    ];
    assert_eq!(with.model.rejected(), rejected);
    assert_eq!(without.model.rejected(), rejected);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries, emptied);
}

/// A husk of a `memory` record, which holds no text, is read as the record
/// was: the `add`s that entered its lines are accepted still, and each
/// record that names their entries.
#[test]
fn a_texts_husk_keeps_its_lines_entries() {
    let mut log = Log::new();
    let text =
        log.ok(device(), memory_body(home(), "Likes tea\nWorks on a novel"));
    let (tea, novel) = (EntryId::of_line(text, 0), EntryId::of_line(text, 1));
    ok_at(&mut log, home(), 1_000, enter(tea, "Likes tea"));
    ok_at(&mut log, home(), 2_000, enter(novel, "Works on a novel"));
    ok_at(&mut log, home(), 3_000, bump(tea));
    ok_at(
        &mut log,
        device(),
        4_000,
        change(novel, "Finished the novel"),
    );
    assert!(log.model.rejected().is_empty());

    // The husk in the text's place, at sequence number 2.
    let mut records = log.records.clone();
    let signed = records[1].as_ref().expect("The text");
    let hash = sha256::digest(&signed.json).to_array();
    let husk = husk(signed, 2, hash).expect("A text has a husk");
    records[1] = Some(SignedRecord::sign(&account_key(), husk));

    let reader = read(&records);
    assert!(reader.rejected().is_empty());
    assert_eq!(reader.dropped().count, 0);
    let of_reader = reader.memory(&home()).expect("A memory");
    assert_eq!(of_reader.text().unwrap().memory.text, "");
    assert_eq!(of_reader.listed(), memory(&log).listed());
    let texts = [
        ("Likes tea", None, Some(3_000)),
        ("Finished the novel", None, Some(4_000)),
    ];
    assert_eq!(listed(&log), texts);
}
