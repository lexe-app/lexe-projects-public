//! The quotes and lists of a message that a person typed, line by line: what
//! a sent message shows of its Markdown's blocks, beside its emphasis
//! ([`text::emphasis_spans`]).
//!
//! [`text::emphasis_spans`]: crate::text::emphasis_spans

use std::{borrow::Cow, iter, ops::Range};

use pulldown_cmark::{Event, Parser, Tag};

/// The most quotes and list items nested in one another that
/// [`message_lines`] finds.
const MAX_DEPTH: usize = 10;

/// The most times a text is parsed to find where its items end: see [`Read`].
/// Nearly any text takes at most three.
const MAX_PARSES: usize = 50;

/// A quote, or a list's item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Container {
    /// Where its first marker is in the text, in bytes, which no other
    /// container shares.
    pub start: usize,
    pub kind: ContainerKind,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ContainerKind {
    Quote,
    Item {
        /// The `start` of its list's first item.
        list: usize,
        /// Where an ordered item's number and its `.` or `)` are in the
        /// text, in bytes.
        number: Option<Range<usize>>,
    },
}

impl Container {
    /// In `text`, an ordered item's number and its `.` or `)`, as typed.
    pub fn number<'a>(&self, text: &'a str) -> Option<&'a str> {
        match &self.kind {
            ContainerKind::Item { number, .. } =>
                number.clone().map(|number| &text[number]),
            ContainerKind::Quote => None,
        }
    }
}

/// A line of a message, and the quotes and items it is in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MessageLine {
    /// Its bytes in the text, without the line break that ends it.
    pub range: Range<usize>,
    /// What it is in, outermost first.
    pub containers: Vec<Container>,
    /// Where the marker of each of `containers` ends, in bytes from the
    /// line's start, each starting where the one before it ends. A quote's
    /// is its `>`, any indentation before it and the one space after it. An
    /// item's, on its first line, is its `-` or number, any indentation
    /// before it and the spaces to its text; on a later line, the
    /// indentation that keeps the line in the item. A line that goes on
    /// with a quote's paragraph may have fewer than `containers`, or none.
    pub marks: Vec<usize>,
}

impl MessageLine {
    /// How many of its first bytes are markers.
    pub fn markers(&self) -> usize {
        self.marks.last().copied().unwrap_or_default()
    }
}

/// `text`'s lines, with the quotes and list items each is in, as CommonMark
/// finds them but for three rules. A quote's first `>` is followed by a
/// space: any other is text, as in `>:(`. A line is in an item only by the
/// item's marker or its indentation, where CommonMark has one with neither go
/// on with the item's paragraph. And at most `MAX_DEPTH` are nested in one
/// another: the rest is text, as is all in a quote that is text.
///
/// Blank lines between two items are in the first of them, and those after
/// a list's text are in none of it.
pub fn message_lines(text: &str) -> Vec<MessageLine> {
    let (_, lines) = Read::parse(text);
    lines.into_iter().map(Line::counted).collect()
}

/// A message's text as it is parsed: with a blank line before each line that
/// CommonMark would have go on with a paragraph in an item, though it has
/// neither the item's marker nor its indentation.
pub(crate) struct Read<'a> {
    text: Cow<'a, str>,
    /// Where each of those blank lines is in `text`.
    added: Vec<Range<usize>>,
}

impl<'a> Read<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self::parse(text).0
    }

    /// `text` as it is parsed, and its lines.
    ///
    /// A blank line may change what follows it: in `1. a⏎b⏎2. c`, the `2. c`
    /// is under text once `b` is out of the item, and so text too. So each
    /// parse may find other lines that need one, until one finds the same.
    /// The first line it gets wrong is a later one each time.
    fn parse(text: &'a str) -> (Self, Vec<Line>) {
        let mut read = Self {
            text: Cow::Borrowed(text),
            added: Vec::new(),
        };
        let mut ends = Vec::new();
        let mut parses = 1;
        loop {
            let mut lines = Lines::new(text);
            for found in found(text, &read) {
                lines.put(found);
            }
            let next = lines.item_ends(&ends);
            if next == ends || parses == MAX_PARSES {
                return (read, lines.lines);
            }
            read = Self::with(text, &next);
            ends = next;
            parses += 1;
        }
    }

    /// `text` with a blank line before each of `ends`.
    fn with(text: &str, ends: &[ItemEnd]) -> Self {
        let mut read = String::with_capacity(text.len() + 2 * ends.len());
        let mut added = Vec::with_capacity(ends.len());
        let mut at = 0;
        for ItemEnd { line, quotes } in ends {
            read.push_str(&text[at..*line]);
            let start = read.len();
            read.push_str(&text[*line..line + quotes]);
            read.push('\n');
            added.push(start..read.len());
            at = *line;
        }
        read.push_str(&text[at..]);
        let text = Cow::Owned(read);
        Self { text, added }
    }

    /// What pulldown-cmark finds, and where each is in the message's own text.
    pub(crate) fn events(
        &self,
    ) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
        // How much was added before each of `added`.
        let before = self.added.iter().scan(0, |sum, added| {
            let before = *sum;
            *sum += added.len();
            Some(before)
        });
        let before = before.collect::<Vec<_>>();
        let own = move |at: usize| {
            let next = self.added.partition_point(|added| added.start < at);
            let Some(last) = next.checked_sub(1) else {
                return at;
            };
            let Range { start, end } = self.added[last];
            // A place within an added line is the next line's start.
            start + at.saturating_sub(end) - before[last]
        };
        Parser::new(&self.text)
            .into_offset_iter()
            .map(move |(event, at)| (event, own(at.start)..own(at.end)))
    }
}

/// A line that [`Read`] has a blank line before.
#[derive(Eq, PartialEq)]
struct ItemEnd {
    /// Where the line starts in the message.
    line: usize,
    /// How many of its first bytes are the markers of the quotes that it goes
    /// on with, which the blank line has too, so as to end none.
    quotes: usize,
}

/// A container, and where it reaches in the text.
struct Found {
    container: Container,
    /// Whether it is one by the message's rules, and not text.
    counts: bool,
    /// Where CommonMark ends it, which for an item may be past blank lines.
    end: usize,
    /// Where the next item of its list starts.
    next: Option<usize>,
}

/// The quotes and items of `text`, read as `read`, each before those inside
/// it, down to [`MAX_DEPTH`].
fn found(text: &str, read: &Read<'_>) -> Vec<Found> {
    let mut all = Vec::<Found>::new();
    // For each open element, whether what is in it counts, and for a list,
    // its last item's place in `all`.
    let mut open = Vec::<(bool, Option<usize>)>::new();
    let mut depth = 0;
    for (event, range) in read.events() {
        let tag = match event {
            Event::Start(tag) => tag,
            Event::End(end) => {
                open.pop();
                use pulldown_cmark::TagEnd::{BlockQuote, Item};
                if matches!(end, BlockQuote(_) | Item) {
                    depth -= 1;
                }
                continue;
            }
            _ => continue,
        };
        let within = open.last().is_none_or(|(counts, _)| *counts);
        // Where a tab is in part the indentation of what this is in, its
        // range may start at the marker of that, or on the line above.
        let outer: &[u8] = match tag {
            Tag::Item => b" \t\r\n>",
            _ => b" \t\r\n",
        };
        let indent = text[range.clone()]
            .bytes()
            .take_while(|b| outer.contains(b))
            .count();
        let start = range.start + indent;
        let kind = match tag {
            Tag::BlockQuote(_) | Tag::Item if depth >= MAX_DEPTH => {
                open.push((false, None));
                depth += 1;
                continue;
            }
            Tag::BlockQuote(_) => ContainerKind::Quote,
            Tag::Item => {
                let rest = &text.as_bytes()[start..];
                let digits =
                    rest.iter().take_while(|b| b.is_ascii_digit()).count();
                let last = open.last().and_then(|(_, last)| *last);
                let list =
                    last.map_or(start, |last| match all[last].container.kind {
                        ContainerKind::Item { list, .. } => list,
                        ContainerKind::Quote => start,
                    });
                let number = (digits > 0).then(|| start..start + digits + 1);
                ContainerKind::Item { list, number }
            }
            Tag::List(_) => {
                open.push((within, None));
                continue;
            }
            _ => {
                open.push((false, None));
                continue;
            }
        };
        if let ContainerKind::Item { .. } = kind
            && let Some((_, last)) = open.last_mut()
            && let Some(last) = last.replace(all.len())
        {
            all[last].next = Some(start);
        }
        let counts = within
            && (kind != ContainerKind::Quote
                || text[start..].starts_with("> "));
        all.push(Found {
            container: Container { start, kind },
            counts,
            end: range.end,
            next: None,
        });
        open.push((counts, None));
        depth += 1;
    }
    all
}

/// A text's lines, as containers are put on them.
struct Lines<'a> {
    text: &'a str,
    lines: Vec<Line>,
}

/// A line, and how far its markers so far reach.
struct Line {
    /// The line with all the quotes and items it is in, those that are text by
    /// the message's rules too, which are the innermost.
    line: MessageLine,
    /// How many of them aren't text.
    counted: usize,
    /// The column after them.
    column: usize,
    /// The column that the indentation of what follows counts from, which
    /// is past `column` where a tab is in part a marker's space.
    base: usize,
    /// Whether it lacks a container's marker, and so those inside it too.
    lacks: bool,
}

impl Line {
    /// The line with what it is in by the message's rules.
    fn counted(self) -> MessageLine {
        let mut line = self.line;
        line.containers.truncate(self.counted);
        line.marks.truncate(self.counted);
        line
    }

    /// The quotes and items whose markers it has.
    fn marked(&self) -> &[Container] {
        &self.line.containers[..self.line.marks.len()]
    }

    /// Whether it lacks the marker of an item it is in.
    fn lacks_item(&self) -> bool {
        self.line.containers[self.line.marks.len()..]
            .iter()
            .any(|container| container.kind != ContainerKind::Quote)
    }

    /// Whether it has no marker of an item that `above` has one of.
    fn leaves_item(&self, above: &Self) -> bool {
        above.marked().iter().enumerate().any(|(i, container)| {
            container.kind != ContainerKind::Quote
                && self.marked().get(i) != Some(container)
        })
    }
}

impl<'a> Lines<'a> {
    fn new(text: &'a str) -> Self {
        let bytes = text.as_bytes();
        let mut start = Some(0);
        let lines = iter::from_fn(|| {
            let from = start?;
            let rest = &bytes[from..];
            let len = rest.iter().position(|b| matches!(b, b'\n' | b'\r'));
            let end = from + len.unwrap_or(rest.len());
            start = len.map(|_| match bytes[end..].starts_with(b"\r\n") {
                true => end + 2,
                false => end + 1,
            });
            Some(Line {
                line: MessageLine {
                    range: from..end,
                    containers: Vec::new(),
                    marks: Vec::new(),
                },
                counted: 0,
                column: 0,
                base: 0,
                lacks: false,
            })
        });
        let lines = lines.collect();
        Self { text, lines }
    }

    /// The place of the line that byte `at` is on.
    fn at(&self, at: usize) -> usize {
        self.lines.partition_point(|l| l.line.range.end < at)
    }

    /// What is on `line` after its markers so far.
    fn rest(&self, line: &Line) -> &'a [u8] {
        let Range { start, end } = line.line.range;
        &self.text.as_bytes()[start + line.line.markers()..end]
    }

    /// Whether `line` has only spaces after its markers so far.
    fn blank(&self, line: &Line) -> bool {
        self.rest(line).trim_ascii().is_empty()
    }

    /// The lines that are to have a blank line before them, where those of
    /// `known` have one: any that goes on with an item's paragraph without
    /// the item's marker, and any known that leaves an item.
    fn item_ends(&self, known: &[ItemEnd]) -> Vec<ItemEnd> {
        let mut known = known.iter().map(|end| end.line).peekable();
        let pairs = self.lines.windows(2).filter_map(|pair| {
            let [above, line] = pair else { return None };
            let start = line.line.range.start;
            let is_known = known.next_if_eq(&start).is_some();
            let ends = line.lacks_item() && !self.blank(line)
                || is_known && line.leaves_item(above);
            let quotes = iter::zip(line.marked(), &line.line.marks)
                .rfind(|(c, _)| {
                    c.kind == ContainerKind::Quote && c.start < start
                })
                .map_or(0, |(_, mark)| *mark);
            ends.then_some(ItemEnd {
                line: start,
                quotes,
            })
        });
        pairs.collect()
    }

    /// Puts `found` on its lines, after those it is in.
    fn put(&mut self, found: Found) {
        let first = self.at(found.container.start);
        let after =
            |at: usize| self.lines.partition_point(|l| l.line.range.start < at);
        let mut last = after(found.end).max(first + 1);
        if let ContainerKind::Item { .. } = found.container.kind {
            while last > first + 1 && self.blank(&self.lines[last - 1]) {
                last -= 1;
            }
            if let Some(next) = found.next {
                last = self.at(next).max(first + 1);
            }
        }

        // How many columns in an item's text is, which its first line says.
        let mut width = 0;
        for i in first..last {
            let rest = self.rest(&self.lines[i]);
            let line = &mut self.lines[i];
            let mut markers = Markers::after(line, rest);
            let has = !line.lacks
                && match &found.container.kind {
                    ContainerKind::Quote => markers.quote(),
                    ContainerKind::Item { number, .. } if i == first => {
                        let len = number.as_ref().map_or(1, |n| n.len());
                        width = markers.item(len);
                        true
                    }
                    ContainerKind::Item { .. } => markers.indent(width),
                };
            let Markers {
                at, column, base, ..
            } = markers;
            if has {
                line.line.marks.push(line.line.markers() + at);
                (line.column, line.base) = (column, base);
            }
            line.lacks |= !has;
            line.line.containers.push(found.container.clone());
            line.counted += usize::from(found.counts);
        }
    }
}

/// Reads one container's marker at the start of `rest`, the rest of a line.
struct Markers<'a> {
    rest: &'a [u8],
    /// How many of its bytes are read.
    at: usize,
    column: usize,
    base: usize,
}

impl<'a> Markers<'a> {
    fn after(line: &Line, rest: &'a [u8]) -> Self {
        let (column, base) = (line.column, line.base);
        Self {
            rest,
            at: 0,
            column,
            base,
        }
    }

    /// Reads spaces and tabs while before `column`.
    fn space(&mut self, column: usize) {
        while self.column < column
            && let Some(b @ (b' ' | b'\t')) = self.rest.get(self.at)
        {
            self.column += if *b == b' ' { 1 } else { 4 - self.column % 4 };
            self.at += 1;
        }
    }

    /// Reads the one space after a marker. A tab's other columns count as
    /// what follows, so it is left.
    fn one_space(&mut self) {
        let next = self.rest.get(self.at);
        if next == Some(&b' ') {
            self.at += 1;
            self.column += 1;
        }
        self.base = self.column + usize::from(next == Some(&b'\t'));
    }

    /// A quote's: whether it is there, at most three columns in, or after a
    /// tab that starts there, as pulldown-cmark takes it.
    fn quote(&mut self) -> bool {
        self.space(self.base + 3);
        if self.rest.get(self.at) != Some(&b'>') {
            return false;
        }
        self.at += 1;
        self.column += 1;
        self.one_space();
        true
    }

    /// An item's own, `len` bytes long after any indentation: how many
    /// columns in its text is. Past four spaces after it, or with nothing
    /// after it, only the first is the marker's.
    fn item(&mut self, len: usize) -> usize {
        let from = self.base;
        self.space(usize::MAX);
        self.at += len;
        self.column += len;
        let (at, column) = (self.at, self.column);
        self.space(usize::MAX);
        if self.at == self.rest.len() || self.column > column + 4 {
            (self.at, self.column) = (at, column);
            self.one_space();
            self.base = self.base.max(column + 1);
        } else {
            self.base = self.column;
        }
        self.base - from
    }

    /// The indentation that keeps a later line in an item `width` columns
    /// wide: whether it is all there.
    fn indent(&mut self, width: usize) -> bool {
        self.base += width;
        self.space(self.base);
        self.column >= self.base
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The quotes typed in `fixtures/quotes.json` and the lists typed in
    /// `fixtures/lists.json`, and their markers, which the web's message box
    /// finds too.
    #[test]
    fn message_lines_found() {
        let quotes = include_str!("../../fixtures/quotes.json");
        let lists = include_str!("../../fixtures/lists.json");
        for (fixture, name, least) in
            [(quotes, "quotes", 40), (lists, "lists", 100)]
        {
            let fixture = serde_json::from_str::<serde_json::Value>(fixture);
            let cases = fixture.unwrap()["cases"].as_array().unwrap().clone();
            assert!(cases.len() > least);
            for case in cases {
                let typed = case["typed"].as_str().unwrap();
                let found = case[name].as_str().unwrap();
                assert_eq!(tagged(typed), found, "{typed:?}");
            }
        }
    }

    /// An ordered item's number and its `.` or `)`, and which items share a
    /// list.
    #[test]
    fn items_of_a_list() {
        let text = "> 7) a\n> 12) b\n\n- c";
        let items = message_lines(text).into_iter().flat_map(|line| {
            line.containers.into_iter().filter_map(|c| match c.kind {
                ContainerKind::Item { list, number } =>
                    Some((c.start, list, number.map(|n| &text[n]))),
                ContainerKind::Quote => None,
            })
        });
        let items = items.collect::<Vec<_>>();
        assert_eq!(
            items,
            [(2, 2, Some("7)")), (9, 2, Some("12)")), (16, 16, None)]
        );
    }

    /// `text` with each of its lists in `<ul>` or `<ol>`, each item in
    /// `<li>`, each quote in `<q>`, and each line's markers in `<m>`.
    fn tagged(text: &str) -> String {
        // The list that a container is an item of.
        let list = |c: Option<&Container>| match c?.kind {
            ContainerKind::Item { list, .. } => Some(list),
            ContainerKind::Quote => None,
        };
        let tags = |c: &Container| match &c.kind {
            ContainerKind::Quote => ("q", ""),
            ContainerKind::Item { number: None, .. } => ("li", "ul"),
            ContainerKind::Item { .. } => ("li", "ol"),
        };
        let wrap = |slash: &str, tag: &str| match tag {
            "" => String::new(),
            tag => format!("<{slash}{tag}>"),
        };

        let lines = message_lines(text);
        let mut tagged = String::new();
        let mut open = Vec::<Container>::new();
        let mut end = 0;
        for line in lines.iter().map(Some).chain([None]) {
            let next = line.map_or(&[][..], |line| &line.containers);
            let same = iter::zip(&open, next).take_while(|(a, b)| a == b);
            let same = same.count();
            // The next item of an open list starts no list, and ends none.
            let goes_on = list(open.get(same)).is_some()
                && list(open.get(same)) == list(next.get(same));

            for (i, container) in open.iter().enumerate().skip(same).rev() {
                let (tag, outer) = tags(container);
                tagged += &wrap("/", tag);
                if !(goes_on && i == same) {
                    tagged += &wrap("/", outer);
                }
            }
            let Some(line) = line else { break };
            tagged += &text[end..line.range.start];
            for (i, container) in next.iter().enumerate().skip(same) {
                let (tag, outer) = tags(container);
                if !(goes_on && i == same) {
                    tagged += &wrap("", outer);
                }
                tagged += &wrap("", tag);
            }
            let (markers, rest) =
                text[line.range.clone()].split_at(line.markers());
            if !markers.is_empty() {
                tagged += &format!("<m>{markers}</m>");
            }
            tagged += rest;
            end = line.range.end;
            open = next.to_vec();
        }
        tagged
    }
}
