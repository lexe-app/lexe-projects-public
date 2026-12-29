//! One home's memory: the text of its latest `memory` record, whose lines
//! wait, and the entries that its `memory_entry` records leave. The model
//! keeps one for each home ([`Model::memory`]). It is a type of its own, so
//! that whoever reads a home's memory from other records than the whole
//! log's reads them by the same rules.
//!
//! - A `memory` record replaces everything: each entry until then is gone, and
//!   each line of its text that isn't blank *waits*, as an entry with neither
//!   time, whose id names the record and the line.
//! - An `add` makes an entry. Without `of`, its id names the `add`, whose `at`
//!   is when the entry was recorded and when it last came up. With `of`, it
//!   *enters* a line: an entry takes the line's place under its id, with the
//!   `add`'s text and neither time. Such an `add` is rejected unless `of` names
//!   a line of the latest `memory` record that no `add` named before. So a line
//!   is entered once, whoever enters it.
//! - Each `memory`, `change` and `remove`, and each `add` without `of`, is the
//!   memory's last change ([`HomeMemory::changed`]). An `add` that enters a
//!   line isn't: it carries the line's text, so the memory says after it what
//!   it said. One that carries another text isn't either, as the rules read no
//!   text.
//! - A `change` replaces an entry's text, and a `bump` says that it came up.
//!   Each moves when it last came up to its record's `at`, if that is later,
//!   and nothing moves when it was recorded. A `remove` is final. Each of the
//!   three is rejected unless it names an entry of the home then.
//! - A text longer than [`MAX_MEMORY_LEN`] is cut to it, at a character's edge.
//! - A purge empties each text that a record it names says: the latest `memory`
//!   record's, and an entry's whose `add` or, once it was changed, latest
//!   `change` it names ([`HomeMemory::erase`]). So the memory is what a reader
//!   of the husks in those records' places holds.
//!
//! The rules read ids and never a text, so that a husk, whose text is
//! emptied, is judged as its record was. So no record is rejected for what
//! a text says or for its length, and an `add` that names a line its text
//! doesn't have makes an entry all the same.
//!
//! [`Model::memory`]: crate::log::model::Model::memory

use std::collections::{BTreeMap, BTreeSet};

use crate::log::{
    EntryId, EntryOp, MAX_MEMORY_LEN, Memory, RecordRef,
    model::{Change, Rejection},
};

/// A home's memory. See the [module docs](self).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HomeMemory {
    /// The home's latest `memory` record.
    text: Option<MemoryText>,
    /// The lines of `text` that an `add` named, whatever became of their
    /// entries since.
    entered: BTreeSet<u32>,
    entries: BTreeMap<EntryId, Entry>,
    /// The record that last changed what the memory says, which no `add`
    /// that enters a line does.
    changed: Option<Change>,
}

/// A home's latest `memory` record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MemoryText {
    /// The record's, its text cut to [`MAX_MEMORY_LEN`].
    pub memory: Memory,
    /// The record's name, which its lines' ids hold. Its writer is a
    /// device, or the home.
    pub name: RecordRef,
    /// Its sequence number. `None` while it isn't in the log yet.
    pub seq: Option<u64>,
    /// When it was written, in unix milliseconds by its writer's clock.
    pub at: u64,
}

/// An entry as the reducer keeps it, under its id.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Entry {
    text: String,
    /// The sequence number of the record that says `text`: its `add`, or its
    /// latest `change`. `None` while that record isn't in the log yet.
    said: Option<u64>,
    /// Its `add`'s sequence number.
    seq: Option<u64>,
    recorded: Option<u64>,
    last_came_up: Option<u64>,
}

/// An entry of a home's memory, or a line that waits, as
/// [`HomeMemory::listed`] gives it. The times are in unix milliseconds, by
/// the clocks of the records' writers.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct MemoryEntry<'a> {
    pub id: EntryId,
    pub text: &'a str,
    /// The sequence number of the `add` that made it. `None` for a line
    /// that waits, and for an entry whose `add` isn't in the log yet.
    pub seq: Option<u64>,
    /// When it was recorded. `None` for a line of a text, entered or not.
    pub recorded: Option<u64>,
    /// When it last came up: was recorded, changed or bumped. `None` for a
    /// line of a text that no record changed or bumped.
    pub last_came_up: Option<u64>,
    /// Whether it is a line that waits: no `add` entered it yet.
    pub waits: bool,
}

impl HomeMemory {
    /// Reads the home's `memory` record `name`, written at `at`: it
    /// replaces everything. `seq` is the record's sequence number, if it is
    /// in the log.
    pub fn write(
        &mut self,
        name: RecordRef,
        seq: Option<u64>,
        at: u64,
        mut memory: Memory,
    ) {
        cut(&mut memory.text);
        let writer = name.writer;
        *self = Self {
            text: Some(MemoryText {
                memory,
                name,
                seq,
                at,
            }),
            changed: Some(Change { writer, at }),
            ..Self::default()
        };
    }

    /// Reads `op`, of the home's `memory_entry` record `name`, written at
    /// `at`. `seq` is the record's sequence number, if it is in the log.
    pub fn apply(
        &mut self,
        name: RecordRef,
        seq: Option<u64>,
        at: u64,
        op: EntryOp,
    ) -> Result<(), Rejection> {
        match op {
            EntryOp::Add { mut text, of } => {
                // A line's entry has neither time: its text is from
                // before entries were.
                let (id, dated) = match of {
                    Some(line) => (self.enter(line)?, None),
                    None => (EntryId::of_add(name), Some(at)),
                };
                cut(&mut text);
                let entry = Entry {
                    text,
                    said: seq,
                    seq,
                    recorded: dated,
                    last_came_up: dated,
                };
                self.entries.insert(id, entry);
                // Entering a line is no change of what the memory says.
                if of.is_some() {
                    return Ok(());
                }
            }
            EntryOp::Change { entry, mut text } => {
                let entry = self.entry_mut(&entry)?;
                cut(&mut text);
                entry.text = text;
                entry.said = seq;
                entry.last_came_up = entry.last_came_up.max(Some(at));
            }
            EntryOp::Bump { entry } => {
                let entry = self.entry_mut(&entry)?;
                entry.last_came_up = entry.last_came_up.max(Some(at));
                // What the memory says is as it was.
                return Ok(());
            }
            EntryOp::Remove { entry } => {
                self.entries.remove(&entry).ok_or(Rejection::NoEntry)?;
            }
            EntryOp::Unknown => return Ok(()),
        }
        let writer = name.writer;
        self.changed = Some(Change { writer, at });
        Ok(())
    }

    /// Notes that an `add` named the line `of`, and returns it, if it is a
    /// line of the latest `memory` record that none named before. Whether
    /// the text has such a line isn't checked: see the module docs.
    fn enter(&mut self, of: EntryId) -> Result<EntryId, Rejection> {
        let latest = self.text.as_ref().map(|text| text.name);
        let named = RecordRef {
            writer: of.writer,
            n: of.n,
        };
        match of.line {
            Some(line)
                if latest == Some(named) && self.entered.insert(line) =>
                Ok(of),
            _ => Err(Rejection::NoLine),
        }
    }

    fn entry_mut(&mut self, id: &EntryId) -> Result<&mut Entry, Rejection> {
        self.entries.get_mut(id).ok_or(Rejection::NoEntry)
    }

    /// The home's latest `memory` record, unless nobody wrote one.
    pub fn text(&self) -> Option<&MemoryText> {
        self.text.as_ref()
    }

    /// Empties each text whose record a purge names, as `named` says of its
    /// sequence number: the latest `memory` record's, and an entry's. A
    /// reader of the record's husk reads no text there either, and all else
    /// as it was.
    pub fn erase(&mut self, named: impl Fn(u64) -> bool) {
        if let Some(text) = &mut self.text
            && text.seq.is_some_and(&named)
        {
            text.memory.text.clear();
        }
        for entry in self.entries.values_mut() {
            if entry.said.is_some_and(&named) {
                entry.text.clear();
            }
        }
    }

    /// Whether a line of the home's latest `memory` record waits.
    pub fn waits(&self) -> bool {
        let text = self.text.as_ref().map_or("", |text| &*text.memory.text);
        lines(text).any(|(line, _)| !self.entered.contains(&line))
    }

    /// Whether `id` is an entry. A line that waits is none.
    pub fn is_entry(&self, id: &EntryId) -> bool {
        self.entries.contains_key(id)
    }

    /// The record that last changed what the memory says: a `memory`, an
    /// `add` that enters no line, a `change` or a `remove`.
    pub fn changed(&self) -> Option<Change> {
        self.changed
    }

    /// The lines that wait and the entries, as the memory shows them: those
    /// that never came up first, by their lines' numbers, then the others
    /// by when they last came up, the latest last.
    pub fn listed(&self) -> Vec<MemoryEntry<'_>> {
        let waiting = self.text.iter().flat_map(|text| {
            lines(&text.memory.text)
                .filter(|(line, _)| !self.entered.contains(line))
                .map(|(line, line_text)| MemoryEntry {
                    id: EntryId::of_line(text.name, line),
                    text: line_text,
                    seq: None,
                    recorded: None,
                    last_came_up: None,
                    waits: true,
                })
        });
        let entries = self.entries.iter().map(|(id, entry)| MemoryEntry {
            id: *id,
            text: &entry.text,
            seq: entry.seq,
            recorded: entry.recorded,
            last_came_up: entry.last_came_up,
            waits: false,
        });
        let mut listed = waiting.chain(entries).collect::<Vec<_>>();
        // Only a line never came up, and every line is of the one text.
        // Of two that last came up at the same time, the one added first
        // comes first, and one not in the log yet last.
        listed.sort_by_key(|entry| {
            let line = match entry.last_came_up {
                Some(_) => None,
                None => entry.id.line,
            };
            let seq = entry.seq.unwrap_or(u64::MAX);
            (entry.last_came_up, line, seq, entry.id)
        });
        listed
    }

    /// The bytes that count toward [`MAX_MEMORY_LEN`]: of the entries'
    /// texts, and of the lines that wait.
    pub fn len(&self) -> usize {
        self.listed().iter().map(|entry| entry.text.len()).sum()
    }

    /// Whether it holds no entry, and no line waits.
    pub fn is_empty(&self) -> bool {
        self.listed().is_empty()
    }

    /// Whether it is no more than its latest `memory` record, if it has
    /// one: no record made an entry since, or entered a line.
    pub fn is_text_alone(&self) -> bool {
        self.entered.is_empty() && self.entries.is_empty()
    }

    /// The memory as one text: the latest `memory` record's as it is, while
    /// the memory is no more than that ([`Self::is_text_alone`]), and then
    /// the lines that wait and the entries' texts, as [`Self::listed`]
    /// orders them, each on a line. A machine home writes this back over
    /// a memory it doesn't trust.
    pub fn joined(&self) -> String {
        if self.is_text_alone() {
            let text = self.text.as_ref().map(|text| &*text.memory.text);
            return text.unwrap_or_default().to_owned();
        }
        let texts = self.listed().into_iter().map(|entry| entry.text);
        texts.collect::<Vec<_>>().join("\n")
    }
}

/// The lines of `text` that aren't blank, without the spaces around them,
/// each with its number, from 0.
fn lines(text: &str) -> impl Iterator<Item = (u32, &str)> {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    (0..).zip(lines)
}

/// Cuts `text` to [`MAX_MEMORY_LEN`], at a character's edge.
fn cut(text: &mut String) {
    let len = text.floor_char_boundary(MAX_MEMORY_LEN);
    text.truncate(len);
}
