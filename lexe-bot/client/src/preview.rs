//! What a call will do, as its tool said, laid out by the forms of its lines:
//! the first says what the call acts on, its name and, after its last ` · `,
//! a detail; a line `Note: sentence` is a note, which ends in a list if its
//! own first `: ` leads two words or more, apart by `, `, and maybe how
//! many more there are, as ` and 5 more`; a line `Label: value` is a field, and
//! a change from one side to the other if its value holds one ` → `; any other
//! line is plain text. A tool starts each line with its own words, and what a
//! stranger wrote sits inside one, so that it can't move a split at the first
//! `: ` or at the last ` · `. A connector's call breaks that rule, as its lines
//! after the first are arguments, whose keys the model chose, so [`read_plain`]
//! reads them as plain text. A press that pays breaks it on every line, as the
//! model wrote what it presses and what it settles, so [`read_as_written`]
//! splits none. Once split, each part keeps a range of times on one line, as
//! [`tied`] ties it.

use crate::view::{
    NoteList, PreviewNote, PreviewRow, PreviewSubject, PreviewView,
};

/// The most characters of a field's label.
const MAX_LABEL_CHARS: usize = 20;
/// The most words of a field's label.
const MAX_LABEL_WORDS: usize = 3;

/// `lines`, the preview of a call of `tool` as [`text::preview`] caps it,
/// laid out by their forms. `None` if there are none.
///
/// [`text::preview`]: lexe_bot_core::text::preview
pub(crate) fn read(tool: &str, lines: Vec<String>) -> Option<PreviewView> {
    let mut lines = lines.into_iter();
    let (name, detail) = head(&lines.next()?);
    let mut rows = Vec::new();
    let mut notes = Vec::new();
    for line in lines {
        match line.split_once(": ") {
            Some(("Note", note)) => notes.push(read_note(note)),
            Some((label, value)) if is_label(label) =>
                rows.push(field(label, value)),
            _ => rows.push(PreviewRow::Text { text: tied(&line) }),
        }
    }
    Some(PreviewView {
        subject: subject(tool),
        name,
        detail,
        rows,
        notes,
    })
}

/// `lines`, a connector's call's preview, as [`read`] lays out its first
/// line, and every other line as plain text, whatever its form.
pub(crate) fn read_plain(lines: Vec<String>) -> Option<PreviewView> {
    let mut lines = lines.into_iter();
    let (name, detail) = head(&lines.next()?);
    let rows = lines.map(|line| PreviewRow::Text { text: tied(&line) });
    Some(PreviewView {
        subject: PreviewSubject::Other,
        name,
        detail,
        rows: rows.collect(),
        notes: Vec::new(),
    })
}

/// `lines`, the preview of a press that pays, each as written: as
/// [`read_plain`] reads them, but with the first line whole.
pub(crate) fn read_as_written(lines: Vec<String>) -> Option<PreviewView> {
    let name = tied(lines.first()?);
    let view = read_plain(lines)?;
    Some(PreviewView {
        name,
        detail: None,
        ..view
    })
}

/// What the preview of a call of `tool`, one of the agent's own, is of.
fn subject(tool: &str) -> PreviewSubject {
    match tool {
        "create_event" => PreviewSubject::AddedEvent,
        "update_event" => PreviewSubject::ChangedEvent,
        "delete_event" => PreviewSubject::DeletedEvent,
        _ => PreviewSubject::Other,
    }
}

/// A preview's first line, as what the call acts on and, after its last
/// ` · `, a detail.
fn head(first: &str) -> (String, Option<String>) {
    match first.rsplit_once(" · ") {
        Some((name, detail)) => (tied(name), Some(tied(detail))),
        None => (tied(first), None),
    }
}

/// Whether `label` is a field's: one to three words of ASCII letters,
/// starting with a capital, of at most 20 characters in all.
fn is_label(label: &str) -> bool {
    let is_word = |word: &str| {
        !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphabetic())
    };
    label.len() <= MAX_LABEL_CHARS
        && label.starts_with(|c: char| c.is_ascii_uppercase())
        && label.split(' ').count() <= MAX_LABEL_WORDS
        && label.split(' ').all(is_word)
}

/// The field `label`, set to `value`: a change from the side before its
/// ` → ` to the side after, if it holds one with text on both sides.
fn field(label: &str, value: &str) -> PreviewRow {
    let change = value.split_once(" → ").filter(|(from, to)| {
        !from.is_empty() && !to.is_empty() && !to.contains(" → ")
    });
    let (from, to) = match change {
        Some((from, to)) => (Some(tied(from)), tied(to)),
        None => (None, tied(value)),
    };
    PreviewRow::Field {
        label: tied(label),
        from,
        to,
    }
}

/// The note `text`, and the list it ends in, if any.
fn read_note(text: &str) -> PreviewNote {
    PreviewNote {
        text: tied(text),
        list: note_list(text),
    }
}

/// The list that the note `text` ends in: after its first `: `, two entries
/// or more, apart by `, `, each one word, and maybe ` and N more`. `None` if
/// it ends in none.
fn note_list(text: &str) -> Option<NoteList> {
    let (lead, listed) = text.split_once(": ")?;
    let (entries, more) = match listed.rsplit_once(" and ") {
        Some((entries, more)) if is_more(more) => (entries, Some(more)),
        _ => (listed, None),
    };
    let is_word =
        |entry: &str| !entry.is_empty() && !entry.contains(char::is_whitespace);
    let mut items = entries.split(", ").map(str::to_owned).collect::<Vec<_>>();
    if items.len() < 2 || !items.iter().all(|entry| is_word(entry)) {
        return None;
    }

    items.extend(more.map(|more| format!("and {more}")));
    Some(NoteList {
        lead: tied(&format!("{lead}:")),
        items,
    })
}

/// Whether `text` says how many more entries a list has: `5 more`.
fn is_more(text: &str) -> bool {
    text.strip_suffix(" more").is_some_and(|count| {
        !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit())
    })
}

/// `text` with the spaces that a line mustn't break at made no-break: on
/// either side of an en dash that stands alone, and between a clock's time
/// and its AM or PM, so that `3:00 – 3:30 PM` stays on one line. A line may
/// break after a dash even before a no-break space, so a word joiner holds
/// the dash to the space after it.
fn tied(text: &str) -> String {
    let mut tied = String::with_capacity(text.len());
    let mut words = text.split(' ').peekable();
    while let Some(word) = words.next() {
        tied.push_str(word);
        let Some(&next) = words.peek() else { break };
        let clock = word.ends_with(|c: char| c.is_ascii_digit())
            && ["AM", "PM"].into_iter().any(|half| {
                next.strip_prefix(half).is_some_and(|rest| {
                    !rest.starts_with(|c: char| c.is_alphanumeric())
                })
            });
        let tie = match word {
            "–" => "\u{2060}\u{a0}",
            _ if next == "–" || clock => "\u{a0}",
            _ => " ",
        };
        tied.push_str(tie);
    }
    tied
}

#[cfg(test)]
mod test {
    use lexe_bot_core::text;

    use super::*;

    /// What a client shows of a preview of `text`, of a call that is of no
    /// event, capped as a client caps it.
    fn shown(text: &str) -> Option<PreviewView> {
        read("shell", text::preview(text))
    }

    /// `text` as the reader writes it, where each `~` stands for a tie, as
    /// in TeX: a no-break space, joined to a dash before it. The helpers
    /// below take their texts so.
    fn nb(text: &str) -> String {
        text.replace("–~", "–\u{2060}~").replace('~', "\u{a0}")
    }

    /// A preview of `name`, `detail`, `rows` and `notes`.
    fn view(
        name: &str,
        detail: Option<&str>,
        rows: Vec<PreviewRow>,
        notes: &[&str],
    ) -> PreviewView {
        PreviewView {
            subject: PreviewSubject::Other,
            name: nb(name),
            detail: detail.map(nb),
            rows,
            notes: notes.iter().copied().map(note).collect(),
        }
    }

    /// The note `text`, with the list that it ends in, if any, which
    /// [`a_notes_list_is_read`] tests.
    fn note(text: &str) -> PreviewNote {
        PreviewNote {
            text: nb(text),
            list: note_list(text),
        }
    }

    /// The field `label`, changed from `from` to `to`.
    fn changed(label: &str, from: &str, to: &str) -> PreviewRow {
        PreviewRow::Field {
            label: label.to_owned(),
            from: Some(nb(from)),
            to: nb(to),
        }
    }

    /// The field `label`, set to `to`.
    fn set(label: &str, to: &str) -> PreviewRow {
        PreviewRow::Field {
            label: label.to_owned(),
            from: None,
            to: nb(to),
        }
    }

    /// The plain line `text`.
    fn plain(text: &str) -> PreviewRow {
        PreviewRow::Text { text: nb(text) }
    }

    /// A preview is of an event only where its call is one of the agent's
    /// own tools for them.
    #[test]
    fn a_preview_says_what_it_is_of() {
        let read_as = |tool: &str| {
            let lines = text::preview("“Sync” · Fri, Dec 18, 2026, 3:00 PM");
            read(tool, lines).map(|view| view.subject)
        };
        let cases = [
            ("create_event", PreviewSubject::AddedEvent),
            ("update_event", PreviewSubject::ChangedEvent),
            ("delete_event", PreviewSubject::DeletedEvent),
            ("send_mail", PreviewSubject::Other),
        ];
        for (tool, subject) in cases {
            assert_eq!(read_as(tool), Some(subject), "{tool}");
        }
    }

    /// A home's change of everything: the event's name and when it is, the
    /// note of whom it emails, and a row for each thing, in order.
    #[test]
    fn a_change_is_laid_out() {
        let everything = "“Weekly sync” · a repeating event, first on \
                          Fri, Dec 18, 2026, 3:00 PM\n\
                          Note: Emails the 8 guests: bo@example.com, \
                          cy@example.com, dee@example.com and 5 more\n\
                          Title: “Weekly sync” → “Team sync”\n\
                          Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM → \
                          5:00 – 6:00 PM\n\
                          Changes how the event repeats\n\
                          Place: none → Room 4\n\
                          New description\n\
                          Invites: fay@example.com, gil@example.com, \
                          hal@example.com and 1 more\n\
                          Uninvites: bo@example.com\n\
                          Answers: accepted";
        let laid_out = view(
            "“Weekly sync”",
            Some("a repeating event, first on Fri, Dec 18, 2026, 3:00~PM"),
            vec![
                changed("Title", "“Weekly sync”", "“Team sync”"),
                changed(
                    "Time",
                    "Fri, Dec 18, 2026, 3:00~–~4:00~PM",
                    "5:00~–~6:00~PM",
                ),
                plain("Changes how the event repeats"),
                changed("Place", "none", "Room 4"),
                plain("New description"),
                set(
                    "Invites",
                    "fay@example.com, gil@example.com, hal@example.com and \
                     1 more",
                ),
                set("Uninvites", "bo@example.com"),
                set("Answers", "accepted"),
            ],
            &["Emails the 8 guests: bo@example.com, cy@example.com, \
               dee@example.com and 5 more"],
        );
        assert_eq!(shown(everything), Some(laid_out));
    }

    /// A delete, and a change that emails nobody, whose last line says so,
    /// plainly.
    #[test]
    fn a_delete_is_laid_out() {
        let deletes = "“Standup” · Fri, Dec 18, 2026, 3:00 PM (an occurrence \
                       of a repeating event)\n\
                       Note: Emails the guest, bo@example.com\n\
                       Deletes this occurrence";
        let laid_out = view(
            "“Standup”",
            Some(
                "Fri, Dec 18, 2026, 3:00~PM (an occurrence of a repeating \
                 event)",
            ),
            vec![plain("Deletes this occurrence")],
            &["Emails the guest, bo@example.com"],
        );
        assert_eq!(shown(deletes), Some(laid_out));

        let quiet = "An untitled event · Fri, Dec 18, 2026 (all day)\n\
                     Answers: declined\n\
                     Doesn't email your answer to the organizer";
        let laid_out = view(
            "An untitled event",
            Some("Fri, Dec 18, 2026 (all day)"),
            vec![
                set("Answers", "declined"),
                plain("Doesn't email your answer to the organizer"),
            ],
            &[],
        );
        assert_eq!(shown(quiet), Some(laid_out));
    }

    /// An older home's sentences: its first line a name with no detail, and
    /// the rest plain, but for those of a field's form.
    #[test]
    fn an_older_homes_preview_is_laid_out() {
        let moves = "“cool event with cool people”, Fri, Dec 18, 2026, \
                     12:30 PM\n\
                     Moves the event to Fri, Dec 18, 2026, 1:30 – 2:30 PM\n\
                     Emails the guest, bo@example.com";
        let laid_out = view(
            "“cool event with cool people”, Fri, Dec 18, 2026, 12:30~PM",
            None,
            vec![
                plain("Moves the event to Fri, Dec 18, 2026, 1:30~–~2:30~PM"),
                plain("Emails the guest, bo@example.com"),
            ],
            &[],
        );
        assert_eq!(shown(moves), Some(laid_out));

        let older = "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                     Renames the event to “Lunch”; New place: Room 4\n\
                     New place: Room 4\n\
                     Emails the 3 guests: a@example.com, b@example.com, \
                     c@example.com";
        let laid_out = view(
            "“Sync”, Fri, Dec 18, 2026, 3:00~PM",
            None,
            vec![
                plain("Renames the event to “Lunch”; New place: Room 4"),
                set("New place", "Room 4"),
                plain(
                    "Emails the 3 guests: a@example.com, b@example.com, \
                     c@example.com",
                ),
            ],
            &[],
        );
        assert_eq!(shown(older), Some(laid_out));
    }

    /// A label is one to three words of letters, from a capital, of 20
    /// characters at most; a change has one ` → `, with text on both sides;
    /// a name is what comes before the first line's last ` · `.
    #[test]
    fn forms_are_read_strictly() {
        let lines = "“Tea · cake” · Fri, Dec 18, 2026\n\
                     Place: Hall → Room 4 → Room 5\n\
                     Place: none →\n\
                     Moved from: Room 4\n\
                     Where it moves to: Room 5\n\
                     Placeholder elsewhere: Room 5\n\
                     place: Room 5\n\
                     Room 4: Room 5";
        let laid_out = view(
            "“Tea · cake”",
            Some("Fri, Dec 18, 2026"),
            vec![
                set("Place", "Hall → Room 4 → Room 5"),
                set("Place", "none →"),
                set("Moved from", "Room 4"),
                plain("Where it moves to: Room 5"),
                plain("Placeholder elsewhere: Room 5"),
                plain("place: Room 5"),
                plain("Room 4: Room 5"),
            ],
            &[],
        );
        assert_eq!(shown(lines), Some(laid_out));
    }

    /// A note ends in a list if words apart by commas, two or more, follow
    /// its first `: `, and maybe how many more there are; else in none.
    #[test]
    fn a_notes_list_is_read() {
        let lists: [(&str, &str, &[&str]); 2] = [
            (
                "Emails the 2 guests: amy@example.com, bo@example.com",
                "Emails the 2 guests:",
                &["amy@example.com", "bo@example.com"],
            ),
            (
                "Emails the 8 guests: a@x.example, b@x.example, c@x.example \
                 and 5 more",
                "Emails the 8 guests:",
                &["a@x.example", "b@x.example", "c@x.example", "and 5 more"],
            ),
        ];
        for (text, lead, items) in lists {
            let list = NoteList {
                lead: lead.to_owned(),
                items: items.iter().copied().map(str::to_owned).collect(),
            };
            let note = PreviewNote {
                text: text.to_owned(),
                list: Some(list),
            };
            assert_eq!(read_note(text), note);
        }

        let sentences = [
            "Emails the guest, bo@example.com",
            "Emails your answer to the organizer, amy@example.com",
            "Charges: once a month, on the 1st",
            "Emails the 1 guests: amy@example.com",
            "Emails the 6 guests: amy@example.com and 5 more",
            "Emails the 2 guests: amy@example.com, ",
            "Emails the guests: a@x.example, b@x.example and more",
            "Emails the guests: a@x.example, b@x.example and some more",
        ];
        for text in sentences {
            let note = PreviewNote {
                text: text.to_owned(),
                list: None,
            };
            assert_eq!(read_note(text), note);
        }
    }

    /// A press's preview read as written keeps each line as it is: a note,
    /// a change and a split of the first line are read as none of them.
    #[test]
    fn a_preview_as_written_reads_no_forms() {
        let preview = "Press “Pay · now” on shop.example\n\
                       Note: no charge today\n\
                       Total: $289 → $0";
        let as_written = view(
            "Press “Pay · now” on shop.example",
            None,
            vec![plain("Note: no charge today"), plain("Total: $289 → $0")],
            &[],
        );
        assert_eq!(read_as_written(text::preview(preview)), Some(as_written));
    }

    /// A press's card of three or four lines, with a line more of what it
    /// presses after the first, draws each line as written.
    #[test]
    fn a_press_card_draws_each_line_as_written() {
        let place = "shop.example, in a frame from pay.example";
        let more = "Described as “Pay · now”";
        let settles = "Note: no charge today";
        let three =
            text::press_preview("“Place order”", place, Some(more), settles);
        let four = format!("{three}\nTotal: $289 → $0");
        let first = "Press “Place order” on shop.example, in a frame from \
                     pay.example";
        let mut rows = vec![plain(more), plain(settles)];
        let as_written = view(first, None, rows.clone(), &[]);
        assert_eq!(read_as_written(text::preview(&three)), Some(as_written));
        rows.push(plain("Total: $289 → $0"));
        let as_written = view(first, None, rows, &[]);
        assert_eq!(read_as_written(text::preview(&four)), Some(as_written));
    }

    /// A range of times keeps to one line, across days or all day, its dash
    /// joined to the space after it, as does a time and its AM or PM; other
    /// spaces stay.
    #[test]
    fn times_are_tied() {
        let cases = [
            (
                "Fri, Dec 18, 2026, 3:00 – 4:00 PM",
                "Fri, Dec 18, 2026, 3:00~–~4:00~PM",
            ),
            (
                "Fri, Dec 18, 2026, 11:30 PM – Sat, Dec 19, 2026, 1:00 AM",
                "Fri, Dec 18, 2026, 11:30~PM~–~Sat, Dec 19, 2026, 1:00~AM",
            ),
            (
                "Fri, Dec 18, 2026 – Sat, Dec 19, 2026 (all day)",
                "Fri, Dec 18, 2026~–~Sat, Dec 19, 2026 (all day)",
            ),
            ("Moves it to Room 4", "Moves it to Room 4"),
            ("Invites 2 AMAs, 3:00–4:00", "Invites 2 AMAs, 3:00–4:00"),
        ];
        for (text, said) in cases {
            assert_eq!(tied(text), nb(said), "{text}");
        }
        let range = "3:00\u{a0}–\u{2060}\u{a0}4:00\u{a0}PM";
        assert_eq!(tied("3:00 – 4:00 PM"), range);
    }

    /// A preview of one line is a name alone; one of none, nothing.
    #[test]
    fn a_short_preview_is_laid_out() {
        let name = view("Deletes it", None, Vec::new(), &[]);
        assert_eq!(shown("Deletes it"), Some(name));
        assert_eq!(shown(" \n\u{7}\n"), None);
        assert_eq!(read("shell", Vec::new()), None);
    }
}
