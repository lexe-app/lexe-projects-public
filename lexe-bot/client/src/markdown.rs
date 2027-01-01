//! Markdown, parsed in the core so that both UIs render the same tree.
//!
//! [`parse`] reads CommonMark, with GitHub's tables, strikethrough, task
//! lists, footnotes and bare links, and math between `$` or `\(` and `\)`,
//! or for display `$$` or `\[` and `\]`, into [`MdBlock`]s of [`Inline`]s.
//! A formula's TeX is as written: nothing in it is read as markdown. A `$`
//! that begins an amount, as in `$5`, is text, not math.
//!
//! Footnotes are numbered 1, 2, 3 in the order first referenced, whatever
//! their labels, and their notes gather in one [`MdBlock::Footnotes`] at the
//! end. As on GitHub, a reference with no note is the text written, so while
//! a message streams, a reference is text until its note begins.
//!
//! A model's output is untrusted, so the tree is safe to render as it is:
//!
//! - Raw HTML is text, and an HTML block is a code block.
//! - A link keeps its URL only for `http`, `https` and `mailto`, and not for an
//!   `http` or `https` URL with userinfo or a `\` before its path, which opens
//!   a host other than the one it reads as, or with a tab or line break, which
//!   a browser drops. Any other becomes its text. A bare URL is a link only for
//!   `http` and `https`, and a footnote's reference links only to its note's
//!   link.
//! - A link to a path on the chat's computer, such as `~/notes/trip.md`, keeps
//!   the path, apart from the URLs, as an [`Inline::File`], for a UI to open
//!   itself.
//! - An image becomes a link to it, labelled with its alt text, so that no
//!   message makes a UI load anything; and no link is inside another, so an
//!   image inside a link is only its alt text.
//! - Nesting stops at [`MAX_BLOCK_DEPTH`] quotes and lists, and at
//!   [`MAX_INLINE_DEPTH`] spans; deeper ones are flattened into their parent.
//! - Past a bound, a message is shown as written: past [`MAX_FORMULAS`], a
//!   formula is its text, past [`MAX_TABLE_CELLS`], a table is a code block of
//!   its source, and past [`MAX_BLOCKS`], the rest of the message is.
//!
//! [`MarkdownStream`] parses a message as it streams in, reparsing only its
//! unfinished tail.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    iter, mem,
    ops::Range,
    slice,
};

use lexe_bot_core::{
    message::{Container, ContainerKind, MessageLine, message_lines},
    text::{self, EmphasisSpan},
};
use percent_encoding::percent_decode_str;
use pulldown_cmark::{
    Alignment, CodeBlockKind, CowStr, Event, HeadingLevel, LinkType, Options,
    Parser, Tag, TagEnd,
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// The most quotes and lists nested in one another.
pub const MAX_BLOCK_DEPTH: usize = 10;
/// The most emphasis, strong, strikethrough and link spans nested in one
/// another.
pub const MAX_INLINE_DEPTH: usize = 10;
/// The most formulas a message draws, the first in its text. Each after
/// them is its text as written, delimiters and all.
pub const MAX_FORMULAS: usize = 500;
/// The most cells a message draws in tables, their heads' included. Its
/// tables draw in their text's order, and one whose cells would pass what
/// is left is a code block of its source lines, as written, and draws none.
pub const MAX_TABLE_CELLS: usize = 2_000;
/// The most blocks a message draws, counted as they start: each paragraph,
/// heading, code block, rule, table row (its head's too), quote, list item
/// and footnote's note, but a paragraph that begins a quote, item or note,
/// which counts with it, and a table shown as its source, which counts one.
/// At the block that would pass it, the message ends what it has open, and
/// the rest of its text, from that block's first byte, is a code block.
pub const MAX_BLOCKS: usize = 1_000;

/// The counts past which a message is shown as written.
#[derive(Clone, Copy, Debug)]
struct Bounds {
    formulas: usize,
    table_cells: usize,
    blocks: usize,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            formulas: MAX_FORMULAS,
            table_cells: MAX_TABLE_CELLS,
            blocks: MAX_BLOCKS,
        }
    }
}

/// What a text has drawn, counted against [`Bounds`].
#[derive(Clone, Copy, Debug, Default)]
struct Counts {
    formulas: usize,
    table_cells: usize,
    blocks: usize,
}

/// A block of markdown, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MdBlock {
    Paragraph {
        inlines: Vec<Inline>,
    },
    Heading {
        /// 1 to 6.
        level: u8,
        inlines: Vec<Inline>,
    },
    Quote {
        blocks: Vec<MdBlock>,
    },
    List {
        /// The first item's number, for an ordered list.
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    /// A code block, shown as it is.
    Code {
        /// The fence's first word, such as `rust`.
        lang: Option<String>,
        text: String,
    },
    Table {
        /// Each column's alignment.
        align: Vec<Align>,
        /// The header's cells.
        head: Vec<Vec<Inline>>,
        /// Each row's cells, which may be fewer or more than the columns.
        rows: Vec<Vec<Vec<Inline>>>,
    },
    /// A thematic break.
    Rule,
    /// The footnotes' notes, at the end: those referenced, in the order first
    /// referenced, then those never referenced. Each is numbered by its
    /// place, from 1. A note that is only a link to a URL is labelled with
    /// the URL's host and path.
    Footnotes {
        notes: Vec<Vec<MdBlock>>,
    },
}

/// An item of a list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct ListItem {
    /// For a task list's item: whether it is ticked.
    pub checked: Option<bool>,
    /// For an ordered item of a person's message: its number and its `.` or
    /// `)`, as typed, such as `3)`. None in a reply, which is numbered from
    /// its list's `start`.
    pub marker: Option<String>,
    pub blocks: Vec<MdBlock>,
}

/// A table column's alignment.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

/// A span of text, tagged by its `kind`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Inline {
    Text {
        text: String,
    },
    Code {
        text: String,
    },
    /// TeX, between `$` or `\(` and `\)`, or for `display` `$$` or `\[`
    /// and `\]`.
    Math {
        text: String,
        display: bool,
    },
    Emphasis {
        inlines: Vec<Inline>,
    },
    Strong {
        inlines: Vec<Inline>,
    },
    Strikethrough {
        inlines: Vec<Inline>,
    },
    /// An `http`, `https` or `mailto` link, or an image's URL.
    Link {
        url: String,
        inlines: Vec<Inline>,
    },
    /// A link to a file or a folder on the chat's computer, or an image's
    /// path there. Only the computer knows whether it is there, and may be
    /// shown.
    File {
        /// From `~` or `/`, as the link has it, but for the `/` that ends a
        /// folder's. Never a URL.
        path: String,
        /// Whether the link says it is a folder, by a `/` at its end, or as
        /// `~`.
        folder: bool,
        inlines: Vec<Inline>,
    },
    /// A line break in a paragraph's source, which CommonMark shows as a
    /// space.
    SoftBreak,
    /// A line break shown as one.
    HardBreak,
    /// A reference to the footnote numbered `number`, with its note's link
    /// if the note is only a link.
    FootnoteRef {
        number: u32,
        url: Option<String>,
    },
}

/// Parses `text`.
pub fn parse(text: &str) -> Vec<MdBlock> {
    parse_within(text, Bounds::default())
}

/// `text`, a person's message, as blocks: the quotes and lists that
/// [`message_lines`] finds as [`MdBlock::Quote`]s and [`MdBlock::List`]s, and
/// each run of lines between them as an [`MdBlock::Paragraph`], blank lines
/// and all. Its [`text::emphasis_spans`] are [`Inline::Emphasis`] and
/// [`Inline::Strong`]. All are without their marks, but for an ordered item's
/// number, its [`ListItem::marker`], and the rest is as typed, in
/// [`Inline::Text`]. Past [`MAX_INLINE_DEPTH`] spans nested in one another, a
/// span is its text as typed.
///
/// Each block, and each item of a list, is whole lines. The line breaks
/// inside a paragraph are in its text, and the one between two blocks or two
/// items is in neither.
pub fn parse_message(text: &str) -> Vec<MdBlock> {
    let lines = message_lines(text);
    let spans = text::emphasis_spans(text);
    message_blocks(text, &lines, &mut spans.iter().peekable(), 0)
}

/// The spans of a message left to draw, in order.
type Spans<'a> = iter::Peekable<slice::Iter<'a, EmphasisSpan>>;

/// The blocks of `lines`, some of `text`'s, which are in the same `depth`
/// quotes and items, with the `spans` in them, which are taken.
fn message_blocks(
    text: &str,
    lines: &[MessageLine],
    spans: &mut Spans<'_>,
    depth: usize,
) -> Vec<MdBlock> {
    let start = |line: &MessageLine| {
        line.containers.get(depth).map(|container| container.start)
    };
    // Where the quote or the list that a line is in starts.
    let block = |line: &MessageLine| match line.containers.get(depth)?.kind {
        ContainerKind::Item { list, .. } => Some(list),
        ContainerKind::Quote => start(line),
    };
    let item = |lines: &[MessageLine], spans: &mut Spans<'_>| ListItem {
        checked: None,
        marker: lines[0].containers[depth].number(text).map(str::to_owned),
        blocks: message_blocks(text, lines, spans, depth + 1),
    };
    lines
        .chunk_by(|a, b| block(a) == block(b))
        .map(|run| match run[0].containers.get(depth) {
            None => {
                let range = run[0].range.start..run[run.len() - 1].range.end;
                let inlines = emphasis_within(text, run, range, spans, 0);
                MdBlock::Paragraph { inlines }
            }
            Some(Container {
                kind: ContainerKind::Quote,
                ..
            }) => {
                let blocks = message_blocks(text, run, spans, depth + 1);
                MdBlock::Quote { blocks }
            }
            Some(first) => {
                let number = first.number(text).map(|n| &n[..n.len() - 1]);
                let items = run.chunk_by(|a, b| start(a) == start(b));
                MdBlock::List {
                    start: number.and_then(|n| n.parse::<u64>().ok()),
                    items: items.map(|lines| item(lines, spans)).collect(),
                }
            }
        })
        .collect()
}

/// `text`'s `range`, which is in `lines`, without their markers.
fn without_markers(
    text: &str,
    lines: &[MessageLine],
    range: Range<usize>,
) -> String {
    let markers = |line: &MessageLine| {
        let start = line.range.start;
        start..start + line.markers()
    };
    let mut kept = String::new();
    let mut at = range.start;
    let first = lines.partition_point(|line| markers(line).end <= at);
    for marks in lines[first..].iter().map(markers) {
        if marks.start >= range.end {
            break;
        }
        kept.push_str(text.get(at..marks.start).unwrap_or_default());
        at = marks.end;
    }
    kept.push_str(text.get(at..range.end).unwrap_or_default());
    kept
}

/// The inlines of `text`'s `range`, which is in `lines`, `depth` spans deep,
/// with the `spans` that start within it, which are taken.
fn emphasis_within(
    text: &str,
    lines: &[MessageLine],
    range: Range<usize>,
    spans: &mut Spans<'_>,
    depth: usize,
) -> Vec<Inline> {
    let mut inlines = Vec::new();
    let typed = |inlines: &mut Vec<Inline>, part: Range<usize>| {
        let text = without_markers(text, lines, part);
        if !text.is_empty() {
            inlines.push(Inline::Text { text });
        }
    };
    let mut at = range.start;
    // Each span comes before those inside it, which end within it.
    while let Some(span) = spans.next_if(|span| span.range.end <= range.end) {
        let Range { start, end } = span.range;
        // Too deep: it and those inside it stay in the text around them.
        if depth == MAX_INLINE_DEPTH {
            while spans.next_if(|inner| inner.range.end <= end).is_some() {}
            continue;
        }
        typed(&mut inlines, at..start);
        let marks = span.marks();
        let inner = start + marks..end - marks;
        let inner = emphasis_within(text, lines, inner, spans, depth + 1);
        inlines.push(if span.strong {
            Inline::Strong { inlines: inner }
        } else {
            Inline::Emphasis { inlines: inner }
        });
        at = end;
    }
    typed(&mut inlines, at..range.end);
    inlines
}

fn parse_within(text: &str, bounds: Bounds) -> Vec<MdBlock> {
    Parsed::new(text, bounds, Counts::default()).into_blocks(text)
}

/// The code block of a text's `rest`, past [`Bounds::blocks`].
fn rest_block(rest: &str) -> MdBlock {
    MdBlock::Code {
        lang: None,
        text: rest.to_owned(),
    }
}

/// A message's markdown as it streams in. A top-level block can't change once
/// the next one has started and its first two lines are whole, so each
/// [`settle`](Self::settle) reparses the text from the line where the last
/// such block starts, which takes in each piece [`append`](Self::append)ed
/// since. A piece that no render shows is then never parsed alone.
///
/// A link reference or footnote definition can change any earlier block, and
/// so can a DEL character, which turns off `amounts::hide` for the whole text.
/// So a text with any of them is reparsed whole each time.
///
/// Past [`MAX_BLOCKS`], the text after the cut is a code block of its own,
/// so once the cut can't move, it isn't parsed again. The text before the
/// cut is parsed as if it ended there, which can undo the start of the block
/// the cut falls in, and so change the block before it. So when a cut falls
/// in the first two lines of the text a push reparses, the text is reparsed
/// from its start.
///
/// While the text's last paragraph, heading or table cell has a mark open at
/// its end, the stream draws it closed there, so that no mark shows as
/// written until its closer comes; see [`blocks`](Self::blocks). This costs
/// one more parse of the tail. Once [`finish`](Self::finish)ed, the text is
/// drawn as written.
#[derive(Clone, Debug, Default)]
pub struct MarkdownStream {
    text: String,
    /// The blocks before `tail`.
    done: Vec<MdBlock>,
    /// Where the unfinished tail starts: the start of a line.
    tail: usize,
    tail_blocks: Vec<MdBlock>,
    /// What `done` drew.
    done_counts: Counts,
    /// Whether the text has a definition or a DEL.
    whole: bool,
    bounds: Bounds,
    /// Where the text is cut, past [`Bounds::blocks`].
    cut: Option<usize>,
    /// Whether `cut` can't move, as [`Cut::settles`] says.
    cut_settled: bool,
    /// Whether the text is whole, so that nothing in it is closed.
    finished: bool,
    /// Whether text was appended since the last parse.
    unsettled: bool,
    /// How many bytes all parses so far have read.
    #[cfg(test)]
    parsed_len: usize,
}

impl MarkdownStream {
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends `delta` to the text, which [`settle`](Self::settle) parses.
    pub fn append(&mut self, delta: &str) {
        self.text.push_str(delta);
        self.unsettled = true;
    }

    /// Parses what was appended since the last parse, for
    /// [`blocks`](Self::blocks) to show.
    pub fn settle(&mut self) {
        if self.unsettled {
            self.reparse();
        }
    }

    /// Appends `delta` and parses it, as a render after each piece does.
    #[cfg(test)]
    pub fn push(&mut self, delta: &str) {
        self.append(delta);
        self.settle();
    }

    /// How many bytes all parses so far have read.
    #[cfg(test)]
    pub fn parsed_len(&self) -> usize {
        self.parsed_len
    }

    /// Ends the text, which is then drawn as [`parse`] draws it, with what is
    /// open at its end left open.
    pub fn finish(&mut self) {
        if !self.finished {
            self.finished = true;
            self.reparse();
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text's blocks: once finished, [`parse`]'s of the text. Until then,
    /// [`parse`]'s of the text with what its last paragraph, heading or table
    /// cell has open closed at its end, as `Leaf::close` says, and so of the
    /// text itself when it has nothing open. Each emphasis, strong,
    /// strikethrough or code span open is closed there, a link whose address
    /// has begun ends with no address, and a mark at the very end that opens
    /// nothing yet is left out. None of this changes which blocks the text
    /// has: where it would, the text is drawn as written. A text past
    /// `bracket_math::MAX_ROUNDS` is the exception: its settled blocks may
    /// keep formulas that [`parse`] leaves as text.
    pub fn blocks(&self) -> Vec<MdBlock> {
        debug_assert!(!self.unsettled, "A stream's blocks before it settled");
        let rest = self.cut.map(|cut| rest_block(&self.text[cut..]));
        let blocks = self.done.iter().chain(&self.tail_blocks).cloned();
        blocks.chain(rest).collect()
    }

    fn reparse(&mut self) {
        self.unsettled = false;
        if self.cut_settled {
            return;
        }
        let start = self.tail;
        let tail = &self.text[start..];
        #[cfg(test)]
        {
            self.parsed_len += tail.len();
        }
        let parsed = Parsed::new(tail, self.bounds, self.done_counts);
        let closed = match self.finished {
            true => None,
            false => parsed.close(tail),
        };
        let Parsed {
            mut blocks,
            starts,
            has_definitions,
            cut,
            ..
        } = parsed;
        self.cut = cut.map(|cut| start + cut.at);

        let parsed = &tail[..cut.map_or(tail.len(), |cut| cut.at)];
        let needs_whole = has_definitions || parsed.contains(amounts::STAND_IN);
        if !self.whole && needs_whole {
            self.whole = true;
            return self.reparse_from_start();
        }

        // A block is done once the line where the next one starts, and the
        // line after it, which can make it a table's head, are whole in the
        // text parsed, up to the cut if there is one. Each line that starts
        // before `settled(text)` is whole, and so is the line after it.
        let line =
            |start: usize| tail[..start].rfind('\n').map_or(0, |i| i + 1);
        let settled = |text: &str| {
            text.rmatch_indices('\n').nth(1).map_or(0, |(i, _)| i + 1)
        };
        let kept = settled(parsed);

        // The text before a cut is parsed as if it ended there. So a cut in
        // the tail's first two lines, which leaves none of the tail settled,
        // can undo the start of a block there, and with it the end of the
        // block before the tail. Cut at its heading, `1. # a` is `1. `, which
        // can't interrupt a paragraph and so continues it.
        if start > 0 && kept == 0 {
            return self.reparse_from_start();
        }

        // Once the cut can't move, nothing after it changes what comes
        // before, so the text is parsed no more.
        self.cut_settled =
            cut.is_some_and(|cut| line(cut.settles) < settled(tail));
        let next = match self.whole {
            true => None,
            false => starts
                .iter()
                .map(|&(start, _)| line(start))
                .enumerate()
                .skip(1)
                .rfind(|&(_, line)| line < kept),
        };
        match next {
            Some((next, line)) if starts.len() == blocks.len() => {
                let rest = blocks.split_off(next);
                self.done.append(&mut blocks);
                self.done_counts = starts[next].1;
                self.tail += line;
                self.tail_blocks = rest;
            }
            _ => self.tail_blocks = blocks,
        }

        // If the last leaf has a mark open, the rest of the tail is parsed
        // again, closed. The leaf is past the tail's new start, so the
        // closed text is the text itself up to that start.
        if let Some(mut closed) = closed {
            closed.text.drain(..self.tail - start);
            #[cfg(test)]
            {
                self.parsed_len += closed.text.len();
            }
            let written = mem::take(&mut self.tail_blocks);
            self.tail_blocks =
                closed.parse(written, self.bounds, self.done_counts);
        }
    }

    /// Reparses the text from its start, as the blocks before the tail may
    /// have changed.
    fn reparse_from_start(&mut self) {
        self.done.clear();
        self.done_counts = Counts::default();
        self.tail = 0;
        self.reparse();
    }
}

// --- Parsing --- //

/// A text's blocks, where each starts, and whether it has a link reference
/// or footnote definition.
struct Parsed {
    blocks: Vec<MdBlock>,
    /// The byte offset of each block's first event, but the footnotes', and
    /// what the text drew before it.
    starts: Vec<(usize, Counts)>,
    has_definitions: bool,
    /// Where the text is cut, past [`Bounds::blocks`]: the rest is not in
    /// `blocks`.
    cut: Option<Cut>,
    /// The text's last paragraph, heading or table cell, if it has one.
    leaf: Option<Leaf>,
    /// The most frames [`Builder`]'s stack held.
    #[cfg(test)]
    longest_stack: usize,
}

/// Where a text is cut, past [`Bounds::blocks`].
#[derive(Copy, Clone)]
struct Cut {
    /// Where the rest starts.
    at: usize,
    /// Once the line here and the next are whole, no text added moves the
    /// cut. A block's start can't move once its line and the next are whole,
    /// but lines up to a paragraph's or heading's end can turn it into a
    /// heading, a paragraph or a link reference definition, which may count
    /// otherwise. So this is where the block past the bound in the whole
    /// text starts, or ends if it is a paragraph or heading.
    settles: usize,
}

/// A text with what its last leaf had open closed, as [`Leaf::close`] says.
struct Closed {
    text: String,
    /// Whether `text` ends with [`LEFT_OUT`].
    left_out: bool,
}

/// What ends a [`Closed`] text in place of the marks left out there, and isn't
/// drawn. Without it, the rest of their line could mean something else: `- `
/// under a paragraph underlines it, where ``- ` `` is a list item. So it is
/// punctuation, as the marks are, but means nothing in markdown.
const LEFT_OUT: char = ',';

impl Closed {
    /// The text's blocks, after text that drew `counts`, or `written`, the
    /// blocks of the text as written, if closing it changed which they are. A
    /// stream keeps the blocks before its tail as the text has them, and a
    /// block that closing made would go again at the next piece.
    fn parse(
        &self,
        written: Vec<MdBlock>,
        bounds: Bounds,
        counts: Counts,
    ) -> Vec<MdBlock> {
        let blocks =
            Parsed::new_closed(&self.text, self.left_out, bounds, counts)
                .into_blocks(&self.text);
        match same_blocks(&blocks, &written) {
            true => blocks,
            false => written,
        }
    }
}

/// Whether `a` and `b` are the same kinds of block, nested alike, whatever
/// their inlines. Paragraphs don't count, as one of only marks left out isn't
/// drawn.
fn same_blocks(a: &[MdBlock], b: &[MdBlock]) -> bool {
    let counted =
        |block: &&MdBlock| !matches!(block, MdBlock::Paragraph { .. });
    let mut b = b.iter().filter(counted);
    a.iter()
        .filter(counted)
        .all(|a| b.next().is_some_and(|b| same_block(a, b)))
        && b.next().is_none()
}

fn same_block(a: &MdBlock, b: &MdBlock) -> bool {
    use MdBlock::*;
    match (a, b) {
        (Heading { level: a, .. }, Heading { level: b, .. }) => a == b,
        (Quote { blocks: a }, Quote { blocks: b }) => same_blocks(a, b),
        (
            List { start, items },
            List {
                start: b,
                items: more,
            },
        ) =>
            start == b
                && items.len() == more.len()
                && iter::zip(items, more).all(|(a, b)| {
                    a.checked == b.checked && same_blocks(&a.blocks, &b.blocks)
                }),
        (Table { rows: a, .. }, Table { rows: b, .. }) => a.len() == b.len(),
        (Footnotes { notes: a }, Footnotes { notes: b }) =>
            a.len() == b.len()
                && iter::zip(a, b).all(|(a, b)| same_blocks(a, b)),
        (Code { .. }, Code { .. }) | (Rule, Rule) => a == b,
        _ => false,
    }
}

/// A container being built, on [`Builder`]'s stack.
enum Frame {
    /// The document, a quote, or a list item.
    Blocks {
        kind: BlocksKind,
        blocks: Vec<MdBlock>,
    },
    List {
        start: Option<u64>,
        items: Vec<ListItem>,
    },
    Inlines {
        kind: InlinesKind,
        inlines: Vec<Inline>,
    },
    /// A code block, or an HTML block shown as one.
    Code { lang: Option<String>, text: String },
    Table {
        align: Vec<Align>,
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
        /// Where it starts, what the text had drawn then, and how many
        /// footnote labels it had referenced.
        start: usize,
        before: Counts,
        labels: usize,
    },
    /// The table's head or one of its rows.
    Row { head: bool, cells: Vec<Vec<Inline>> },
    /// A table past [`Bounds::table_cells`], from `start`, to be a code block
    /// of its source once `open` more ends close it.
    Source { start: usize, open: usize },
    /// A run of containers too deep, or of kinds not enabled, and its
    /// length: what they hold goes to the frame below. A run is one frame,
    /// so that nesting past the limits makes no walk down the stack longer.
    Flat(usize),
}

enum BlocksKind {
    Root,
    Quote,
    Item {
        checked: Option<bool>,
    },
    /// A footnote's note, by its label's key.
    Note(String),
}

enum InlinesKind {
    Paragraph,
    /// Text directly in a list item, as in a tight list. It has no events
    /// of its own: the next block, or the item's end, closes it.
    ImplicitParagraph,
    Heading(u8),
    Cell,
    Emphasis,
    Strong,
    Strikethrough,
    /// A link, or `None` for one whose target is refused: its text stays.
    Link(Option<Target>),
}

/// Where a link leads.
enum Target {
    Url(String),
    /// As [`Inline::File`] has them.
    File {
        path: String,
        folder: bool,
    },
}

/// Builds blocks from a parser's events.
struct Builder<'a> {
    /// The text parsed, as written.
    text: &'a str,
    /// Whether the events have each amount's `$` [hidden](amounts::hide).
    hides_amounts: bool,
    /// Whether the text ends with [`LEFT_OUT`].
    left_out: bool,
    bounds: Bounds,
    /// What the text has drawn, from the text before it on.
    counts: Counts,
    /// Where the block that passed [`Bounds::blocks`] starts, if one has.
    cut: Option<usize>,
    /// The last paragraph, heading or table cell so far, unless a block
    /// other than one that holds it has started since.
    leaf: Option<Leaf>,
    stack: Vec<Frame>,
    block_depth: usize,
    inline_depth: usize,
    /// How many links with a [`Target`] are open.
    open_links: usize,
    /// Where the event being built starts.
    at: usize,
    /// The offset of the latest event at the top level, and the counts then.
    top: (usize, Counts),
    starts: Vec<(usize, Counts)>,
    footnotes: Footnotes,
    #[cfg(test)]
    longest_stack: usize,
}

impl Parsed {
    /// Parses `text`, after text that drew `counts`. A text cut past
    /// [`Bounds::blocks`] is parsed again up to the cut, so that nothing
    /// after the cut, such as a definition, changes what comes before.
    fn new(text: &str, bounds: Bounds, counts: Counts) -> Self {
        Self::new_closed(text, false, bounds, counts)
    }

    /// As [`new`](Self::new), of a text that ends with [`LEFT_OUT`] if
    /// `left_out`.
    fn new_closed(
        text: &str,
        left_out: bool,
        bounds: Bounds,
        counts: Counts,
    ) -> Self {
        let mut end = text.len();
        // The cuts after the first depend only on the text up to it, so the
        // cut settles where the first does.
        let mut settles = None;
        loop {
            let left_out = left_out && end == text.len();
            let parsed = Self::build(&text[..end], left_out, bounds, counts);
            match parsed.cut {
                Some(cut) if cut.at < end => {
                    settles.get_or_insert(cut.settles);
                    end = cut.at;
                }
                _ => {
                    let cut = settles.map(|settles| Cut { at: end, settles });
                    return Self { cut, ..parsed };
                }
            }
        }
    }

    /// Parses `text`, after text that drew `counts`, up to where it passes
    /// [`Bounds::blocks`], if it does.
    fn build(
        text: &str,
        left_out: bool,
        bounds: Bounds,
        counts: Counts,
    ) -> Self {
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_MATH;
        // `hidden` and `masked` are as long as `text`, so offsets into them
        // index `text`.
        let hidden = amounts::hide(text);
        let (masked, formulas) = bracket_math::mask(&hidden, options);
        let parser = Parser::new_ext(&masked, options);
        let has_definitions =
            parser.reference_definitions().iter().next().is_some();
        let mut builder = Builder {
            text,
            hides_amounts: matches!(hidden, Cow::Owned(_)),
            left_out,
            bounds,
            counts,
            cut: None,
            leaf: None,
            stack: vec![Frame::Blocks {
                kind: BlocksKind::Root,
                blocks: Vec::new(),
            }],
            block_depth: 0,
            inline_depth: 0,
            open_links: 0,
            at: 0,
            top: (0, counts),
            starts: Vec::new(),
            footnotes: Footnotes::default(),
            #[cfg(test)]
            longest_stack: 0,
        };
        let mut formulas = bracket_math::Formulas::new(formulas);
        let mut events = parser.into_offset_iter();
        let mut cut = None;
        while let Some((event, range)) = events.next() {
            // Whether a cut here is at a paragraph or heading. Text cuts only
            // where it opens a paragraph in a list item.
            let at_leaf = bracket_math::is_inline(&event)
                || matches!(
                    event,
                    Event::Start(Tag::Paragraph | Tag::Heading { .. })
                );
            formulas.feed(event, range, &mut |event, range| {
                builder.event(event, range)
            });
            let Some(at) = builder.cut else {
                continue;
            };
            // pulldown-cmark puts an item's task list marker in its first
            // paragraph, so a paragraph or heading ends with the first event
            // past its text but that marker. A paragraph in a tight list item
            // has no events of its own, so then that event is the next block's
            // start, or its item's end.
            let settles = match at_leaf {
                true => events
                    .find(|(event, _)| {
                        !bracket_math::is_inline(event)
                            && !matches!(event, Event::TaskListMarker(_))
                    })
                    .map_or(text.len(), |(event, range)| match event {
                        Event::End(_) => range.end,
                        _ => range.start,
                    }),
                false => at,
            };
            cut = Some(Cut { at, settles });
            break;
        }
        builder.close_implicit();
        #[cfg(test)]
        let longest_stack = builder.longest_stack;
        let Builder {
            stack,
            starts,
            footnotes,
            leaf,
            ..
        } = builder;
        let Some(Frame::Blocks { mut blocks, .. }) = stack.into_iter().next()
        else {
            unreachable!("The root is never popped");
        };
        let has_definitions = has_definitions || footnotes.has_notes();
        footnotes.gather(&mut blocks);
        if matches!(hidden, Cow::Owned(_)) {
            amounts::show(&mut blocks);
        }
        Self {
            blocks,
            starts,
            has_definitions,
            cut,
            leaf,
            #[cfg(test)]
            longest_stack,
        }
    }

    /// `text`, which this parsed, with what its last leaf has open closed at
    /// its end, as [`Leaf::close`] says; `None` if it has nothing open, or
    /// is cut past [`Bounds::blocks`].
    fn close(&self, text: &str) -> Option<Closed> {
        let leaf = self.leaf.as_ref().filter(|_| self.cut.is_none())?;
        leaf.close(text)
    }

    /// The blocks of `text`, which this parsed, with the code block of what
    /// is past the cut.
    fn into_blocks(self, text: &str) -> Vec<MdBlock> {
        let Self {
            mut blocks, cut, ..
        } = self;
        blocks.extend(cut.map(|cut| rest_block(&text[cut.at..])));
        blocks
    }
}

impl Builder<'_> {
    /// Builds `event`, at `range` of the text.
    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        if self.stack.len() == 1 {
            self.top = (range.start, self.counts);
        }
        self.at = range.start;
        if self.cut.is_some() {
            return;
        }
        if let Some(Frame::Source { start, open }) = self.stack.last_mut() {
            match event {
                Event::Start(_) => *open += 1,
                Event::End(_) => *open -= 1,
                _ => (),
            }
            if *open == 0 {
                let text = self.text[*start..range.end].to_owned();
                self.stack.pop();
                self.push_block(MdBlock::Code { lang: None, text });
            }
            return;
        }
        self.follow_leaf(&event, &range);
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(_) => self.end(),
            Event::Text(text) => match self.stack.last_mut() {
                Some(Frame::Code { text: code, .. }) => code.push_str(&text),
                _ if self.left_out && range.end == self.text.len() =>
                    self.push_last_text(&text),
                _ => self.push_text(&text),
            },
            Event::Html(html) => match self.stack.last_mut() {
                Some(Frame::Code { text: code, .. }) => code.push_str(&html),
                _ => self.push_text(&html),
            },
            Event::InlineHtml(html) => self.push_text(&html),
            Event::FootnoteReference(label) => {
                let reference = self.footnotes.reference(&label);
                self.push_inline(reference);
            }
            Event::Code(text) => self.push_inline(Inline::Code {
                text: text.into_string(),
            }),
            Event::InlineMath(tex) => self.push_math(&tex, false, range.start),
            Event::DisplayMath(tex) => self.push_math(&tex, true, range.start),
            Event::SoftBreak => self.push_inline(Inline::SoftBreak),
            Event::HardBreak => self.push_inline(Inline::HardBreak),
            Event::Rule =>
                if self.count_block() {
                    self.push_block(MdBlock::Rule);
                },
            Event::TaskListMarker(ticked) => {
                let item =
                    self.stack.iter_mut().rev().find_map(|frame| match frame {
                        Frame::Blocks {
                            kind: BlocksKind::Item { checked },
                            ..
                        } => Some(checked),
                        _ => None,
                    });
                if let Some(checked) = item {
                    *checked = Some(ticked);
                }
            }
        }
        #[cfg(test)]
        {
            self.longest_stack = self.longest_stack.max(self.stack.len());
        }
    }

    /// Follows the last paragraph, heading or table cell through `event`, at
    /// `range`.
    fn follow_leaf(&mut self, event: &Event<'_>, range: &Range<usize>) {
        match event {
            Event::Start(Tag::Paragraph) =>
                self.leaf = Some(Leaf::new(true, range.start)),
            Event::Start(Tag::Heading { .. } | Tag::TableCell) =>
                self.leaf = Some(Leaf::new(false, range.start)),
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::TableCell,
            ) =>
                if let Some(leaf) = &mut self.leaf {
                    leaf.ended = true;
                },
            _ if bracket_math::is_inline(event) => {
                if matches!(self.stack.last(), Some(Frame::Code { .. })) {
                    return;
                }
                // Text directly in a list item is a paragraph with no events
                // of its own.
                let leaf = match &mut self.leaf {
                    Some(leaf) if !leaf.ended => leaf,
                    leaf => leaf.insert(Leaf::new(true, range.start)),
                };
                leaf.inline(event, range);
            }
            Event::Start(_) | Event::Rule => self.leaf = None,
            _ => (),
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        let frame = match tag {
            Tag::Paragraph => {
                self.close_implicit();
                Frame::Inlines {
                    kind: InlinesKind::Paragraph,
                    inlines: Vec::new(),
                }
            }
            Tag::Heading { level, .. } => {
                self.close_implicit();
                Frame::Inlines {
                    kind: InlinesKind::Heading(heading_level(level)),
                    inlines: Vec::new(),
                }
            }
            Tag::BlockQuote(_) => {
                self.close_implicit();
                self.nest_block(Frame::Blocks {
                    kind: BlocksKind::Quote,
                    blocks: Vec::new(),
                })
            }
            Tag::List(start) => {
                self.close_implicit();
                self.nest_block(Frame::List {
                    start,
                    items: Vec::new(),
                })
            }
            // An item is flat if its list is.
            Tag::Item => match self.stack.last() {
                Some(Frame::List { .. }) => Frame::Blocks {
                    kind: BlocksKind::Item { checked: None },
                    blocks: Vec::new(),
                },
                _ => Frame::Flat(1),
            },
            Tag::CodeBlock(kind) => {
                self.close_implicit();
                let lang = match kind {
                    CodeBlockKind::Fenced(info) =>
                        info.split_whitespace().next().map(str::to_owned),
                    CodeBlockKind::Indented => None,
                };
                Frame::Code {
                    lang,
                    text: String::new(),
                }
            }
            Tag::HtmlBlock => {
                self.close_implicit();
                Frame::Code {
                    lang: None,
                    text: String::new(),
                }
            }
            Tag::Table(align) => {
                self.close_implicit();
                Frame::Table {
                    align: align.into_iter().map(Align::from).collect(),
                    head: Vec::new(),
                    rows: Vec::new(),
                    start: self.at,
                    before: self.counts,
                    labels: self.footnotes.labels.len(),
                }
            }
            Tag::TableHead => Frame::Row {
                head: true,
                cells: Vec::new(),
            },
            Tag::TableRow => Frame::Row {
                head: false,
                cells: Vec::new(),
            },
            Tag::TableCell => Frame::Inlines {
                kind: InlinesKind::Cell,
                inlines: Vec::new(),
            },
            Tag::Emphasis => self.nest_inline(InlinesKind::Emphasis),
            Tag::Strong => self.nest_inline(InlinesKind::Strong),
            Tag::Strikethrough => self.nest_inline(InlinesKind::Strikethrough),
            Tag::Link {
                link_type,
                dest_url,
                ..
            }
            | Tag::Image {
                link_type,
                dest_url,
                ..
            } => {
                let url = match link_type {
                    LinkType::Email => format!("mailto:{dest_url}"),
                    _ => dest_url.into_string(),
                };
                // A link inside a link, as an image in one is, keeps only
                // its text.
                let target = self.target(url).filter(|_| self.open_links == 0);
                self.nest_inline(InlinesKind::Link(target))
            }
            // Never flat, so that each note its references number is kept.
            Tag::FootnoteDefinition(label) => {
                self.close_implicit();
                self.block_depth += 1;
                Frame::Blocks {
                    kind: BlocksKind::Note(Footnotes::key(&label)),
                    blocks: Vec::new(),
                }
            }
            Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Superscript
            | Tag::Subscript
            | Tag::MetadataBlock(_) => Frame::Flat(1),
        };
        if self.counts_as_block(&frame) && !self.count_block() {
            return;
        }
        match (self.stack.last_mut(), frame) {
            (Some(Frame::Flat(run)), Frame::Flat(more)) => *run += more,
            (_, frame) => self.stack.push(frame),
        }
    }

    /// Where a link to `url` leads, if a UI may link there.
    fn target(&self, url: String) -> Option<Target> {
        // A hidden `$` is a control character, which no path may hold.
        let file = match self.hides_amounts {
            true => file_path(&url.replace(amounts::STAND_IN, "$")),
            false => file_path(&url),
        };
        file.or_else(|| safe_url(url).map(Target::Url))
    }

    /// `frame`, a quote or list, unless that is too deep.
    fn nest_block(&mut self, frame: Frame) -> Frame {
        if self.block_depth >= MAX_BLOCK_DEPTH {
            return Frame::Flat(1);
        }
        self.block_depth += 1;
        frame
    }

    /// Whether `frame`, just started, is a block that counts against
    /// [`Bounds::blocks`]: a paragraph, heading or code block, a table's
    /// row, or a quote, list item or note that is kept, but a paragraph
    /// that begins one of them.
    fn counts_as_block(&self, frame: &Frame) -> bool {
        match frame {
            Frame::Inlines {
                kind: InlinesKind::Paragraph | InlinesKind::ImplicitParagraph,
                ..
            } => !self.begins_container(),
            Frame::Inlines {
                kind: InlinesKind::Heading(_),
                ..
            }
            | Frame::Code { .. }
            | Frame::Row { .. }
            | Frame::Blocks { .. } => true,
            _ => false,
        }
    }

    /// Whether a paragraph starting now begins a quote, list item or note.
    fn begins_container(&self) -> bool {
        let container = self
            .stack
            .iter()
            .rev()
            .find(|frame| !matches!(frame, Frame::Flat(_)));
        matches!(
            container,
            Some(Frame::Blocks { kind, blocks })
                if blocks.is_empty() && !matches!(kind, BlocksKind::Root)
        )
    }

    /// Counts a block that starts here, unless that passes
    /// [`Bounds::blocks`], which cuts the text here instead. Whether it
    /// counted.
    fn count_block(&mut self) -> bool {
        if self.counts.blocks >= self.bounds.blocks {
            self.cut = Some(self.at);
            return false;
        }
        self.counts.blocks += 1;
        true
    }

    /// A span of `kind` in a paragraph, unless that is too deep.
    fn nest_inline(&mut self, kind: InlinesKind) -> Frame {
        self.open_implicit();
        if self.inline_depth >= MAX_INLINE_DEPTH {
            return Frame::Flat(1);
        }
        self.inline_depth += 1;
        if matches!(kind, InlinesKind::Link(Some(_))) {
            self.open_links += 1;
        }
        Frame::Inlines {
            kind,
            inlines: Vec::new(),
        }
    }

    fn end(&mut self) {
        self.close_implicit();
        // A run of flats ends one container at a time.
        if let Some(Frame::Flat(run @ 2..)) = self.stack.last_mut() {
            *run -= 1;
            return;
        }
        let frame = self.stack.pop().expect("Every end has a start");
        match frame {
            Frame::Blocks { kind, blocks } => match kind {
                BlocksKind::Root => unreachable!("The root has no end"),
                BlocksKind::Quote => {
                    self.block_depth -= 1;
                    self.push_block(MdBlock::Quote { blocks });
                }
                BlocksKind::Item { checked } => {
                    if let Some(Frame::List { items, .. }) =
                        self.stack.last_mut()
                    {
                        items.push(ListItem {
                            checked,
                            marker: None,
                            blocks,
                        });
                    }
                }
                BlocksKind::Note(key) => {
                    self.block_depth -= 1;
                    self.footnotes.notes.push((key, blocks));
                }
            },
            Frame::List { start, items } => {
                self.block_depth -= 1;
                self.push_block(MdBlock::List { start, items });
            }
            Frame::Inlines { kind, inlines } => self.end_inlines(kind, inlines),
            Frame::Code { lang, text } =>
                self.push_block(MdBlock::Code { lang, text }),
            Frame::Table {
                align, head, rows, ..
            } => self.push_block(MdBlock::Table { align, head, rows }),
            Frame::Row { head, cells } => {
                if let Some(Frame::Table {
                    head: table_head,
                    rows,
                    ..
                }) = self.stack.last_mut()
                {
                    match head {
                        true => *table_head = cells,
                        false => rows.push(cells),
                    }
                }
            }
            Frame::Flat(_) | Frame::Source { .. } => (),
        }
    }

    fn end_inlines(&mut self, kind: InlinesKind, inlines: Vec<Inline>) {
        let span = match kind {
            // All it had was marks left out.
            InlinesKind::Paragraph
                if inlines.is_empty() && self.in_left_out_leaf() =>
                return,
            InlinesKind::Paragraph | InlinesKind::ImplicitParagraph => {
                let inlines = autolinks::linkify(inlines);
                return self.push_block(MdBlock::Paragraph { inlines });
            }
            InlinesKind::Heading(level) => {
                let inlines = autolinks::linkify(inlines);
                return self.push_block(MdBlock::Heading { level, inlines });
            }
            InlinesKind::Cell => {
                let [
                    ..,
                    Frame::Table {
                        start,
                        before,
                        labels,
                        ..
                    },
                    Frame::Row { cells, .. },
                ] = self.stack.as_mut_slice()
                else {
                    return;
                };
                cells.push(autolinks::linkify(inlines));
                self.counts.table_cells += 1;
                // Past the bound, the table and the row this cell is in are
                // open, and the table is its source, which counts as one
                // block, and as no cell, formula or reference to a note.
                if self.counts.table_cells > self.bounds.table_cells {
                    let source = Frame::Source {
                        start: *start,
                        open: 2,
                    };
                    self.counts = Counts {
                        blocks: before.blocks + 1,
                        ..*before
                    };
                    self.footnotes.forget(*labels);
                    self.stack.truncate(self.stack.len() - 2);
                    self.stack.push(source);
                    self.leaf = None;
                }
                return;
            }
            InlinesKind::Emphasis => Inline::Emphasis { inlines },
            InlinesKind::Strong => Inline::Strong { inlines },
            InlinesKind::Strikethrough => Inline::Strikethrough { inlines },
            InlinesKind::Link(Some(target)) => {
                self.open_links -= 1;
                match target {
                    Target::Url(url) => Inline::Link { url, inlines },
                    Target::File { path, folder } => Inline::File {
                        path,
                        folder,
                        inlines,
                    },
                }
            }
            InlinesKind::Link(None) => {
                self.inline_depth -= 1;
                for inline in inlines {
                    self.push_inline(inline);
                }
                return;
            }
        };
        self.inline_depth -= 1;
        self.push_inline(span);
    }

    /// Adds `block` to the nearest frame that holds blocks.
    fn push_block(&mut self, block: MdBlock) {
        self.close_implicit();
        if self.stack.len() == 1 {
            self.starts.push(self.top);
        }
        let frame = self
            .stack
            .iter_mut()
            .rev()
            .find(|frame| !matches!(frame, Frame::Flat(_)));
        if let Some(Frame::Blocks { blocks, .. }) = frame {
            blocks.push(block);
        }
    }

    fn push_text(&mut self, text: &str) {
        self.push_inline(Inline::Text {
            text: text.to_owned(),
        });
    }

    /// Adds `text`, the last of a text that ends with [`LEFT_OUT`], without
    /// it, nor a line break that only it follows.
    fn push_last_text(&mut self, text: &str) {
        let text = text.strip_suffix(LEFT_OUT).unwrap_or(text);
        if !text.is_empty() {
            return self.push_text(text);
        }
        if let Some(Frame::Inlines { inlines, .. }) = self.stack.last_mut() {
            inlines.pop_if(|inline| {
                matches!(inline, Inline::SoftBreak | Inline::HardBreak)
            });
        }
    }

    /// Whether the last leaf so far is the one that [`LEFT_OUT`] ends.
    fn in_left_out_leaf(&self) -> bool {
        let leaf = self.leaf.as_ref();
        self.left_out && leaf.is_some_and(|leaf| leaf.end == self.text.len())
    }

    /// Adds a formula of `tex`, written from `start`, or past the bound its
    /// text, as written but for any line's container marks, and for a table
    /// cell's escaped pipes, which a cell shows as `|`.
    fn push_math(&mut self, tex: &str, display: bool, start: usize) {
        if self.counts.formulas < self.bounds.formulas {
            self.counts.formulas += 1;
            let text = tex.to_owned();
            return self.push_inline(Inline::Math { text, display });
        }
        let bracketed = self.text.as_bytes()[start] == b'\\';
        let (open, close) = match (bracketed, display) {
            (false, false) => ("$", "$"),
            (false, true) => ("$$", "$$"),
            (true, false) => ("\\(", "\\)"),
            (true, true) => ("\\[", "\\]"),
        };
        self.push_text(&format!("{open}{tex}{close}"));
    }

    /// Adds `inline` to the nearest frame that holds inlines, merging text.
    fn push_inline(&mut self, inline: Inline) {
        self.open_implicit();
        let frame = self
            .stack
            .iter_mut()
            .rev()
            .find(|frame| !matches!(frame, Frame::Flat(_)));
        let Some(Frame::Inlines { inlines, .. }) = frame else {
            return;
        };
        match (inlines.last_mut(), inline) {
            (Some(Inline::Text { text }), Inline::Text { text: more }) =>
                text.push_str(&more),
            (_, inline) => inlines.push(inline),
        }
    }

    /// Opens an implicit paragraph if inlines would go into a block
    /// container.
    fn open_implicit(&mut self) {
        let holds_blocks = self
            .stack
            .iter()
            .rev()
            .find(|frame| !matches!(frame, Frame::Flat(_)))
            .is_some_and(|frame| matches!(frame, Frame::Blocks { .. }));
        let paragraph = Frame::Inlines {
            kind: InlinesKind::ImplicitParagraph,
            inlines: Vec::new(),
        };
        if holds_blocks
            && (!self.counts_as_block(&paragraph) || self.count_block())
        {
            self.stack.push(paragraph);
        }
    }

    /// Closes an implicit paragraph on top of the stack.
    fn close_implicit(&mut self) {
        let Some(Frame::Inlines {
            kind: InlinesKind::ImplicitParagraph,
            ..
        }) = self.stack.last()
        else {
            return;
        };
        let Some(Frame::Inlines { inlines, .. }) = self.stack.pop() else {
            unreachable!("Just matched");
        };
        self.end_inlines(InlinesKind::ImplicitParagraph, inlines);
    }
}

/// A paragraph, heading or table cell, as its events go by. If a text ends
/// in it, it may have marks open there, which [`Leaf::close`] closes.
struct Leaf {
    /// Whether it is a paragraph, which may go on past a line break.
    paragraph: bool,
    /// Where its first inline event starts, past a heading's `#`s, or where
    /// it starts itself until that has come.
    start: usize,
    /// Where its last inline event ends.
    end: usize,
    /// Whether its end has come.
    ended: bool,
    /// How many spans the latest event is in.
    depth: usize,
    /// Where each of its texts is that no span holds: the only text whose
    /// marks may still open one.
    texts: Vec<Range<usize>>,
}

impl Leaf {
    fn new(paragraph: bool, start: usize) -> Self {
        Self {
            paragraph,
            start,
            end: start,
            ended: false,
            depth: 0,
            texts: Vec::new(),
        }
    }

    /// Follows `event`, an inline one, at `range`.
    fn inline(&mut self, event: &Event<'_>, range: &Range<usize>) {
        if self.end == self.start {
            self.start = range.start;
        }
        match event {
            Event::Start(_) => self.depth += 1,
            Event::End(_) => self.depth -= 1,
            Event::Text(_) if self.depth == 0 => self.texts.push(range.clone()),
            _ => (),
        }
        self.end = self.end.max(range.end);
    }

    /// `text`, whose last leaf this is, with what the leaf has open closed at
    /// the text's end; `None` if it has nothing open there. The leaf is open
    /// if the text ends in it: a paragraph may be followed by spaces, a line
    /// break and a quote's `>`, a heading or cell by spaces. In its text that
    /// no span holds:
    ///
    /// - A run of backticks that opens a code span is closed by a run as long,
    ///   after a space if the code ends with a backtick. What follows the run
    ///   is code, so nothing in it is closed.
    /// - A link whose address has begun, as in `[text](http`, ends with no
    ///   address, `[text]()`, so that its text shows plainly. Its address goes,
    ///   and what its text has open stays as written.
    /// - Each run of `*` or `_`, and each `~~`, that can open a span is closed
    ///   by as many of its marks as no span took, the last first. A run of two
    ///   or more `*` can open by CommonMark's rule, so inside a word too, as
    ///   bold does in Chinese, which has no spaces between words; any other
    ///   only by its rule for `_`, so not inside a word, where a single `*` is
    ///   more often arithmetic, as in `2*3`.
    /// - A `*`, `_`, `~`, backtick or backslash at the very end, which opens
    ///   nothing yet, is left out, with [`LEFT_OUT`] in its place.
    ///
    /// A `$` with no closer stays text, being too often money. Code, a closed
    /// code span and raw HTML are as written.
    fn close(&self, text: &str) -> Option<Closed> {
        let rest = &text[self.end..];
        let open = match self.paragraph {
            true =>
                rest.bytes().all(|b| b.is_ascii_whitespace() || b == b'>')
                    && rest.bytes().filter(|&b| b == b'\n').count() <= 1,
            false => rest.bytes().all(|b| b == b' ' || b == b'\t'),
        };
        if !open {
            return None;
        }
        let bytes = text.as_bytes();
        let mut in_text = vec![false; self.end - self.start];
        for range in &self.texts {
            in_text[range.start - self.start..range.end - self.start]
                .fill(true);
        }
        let in_text = |i: usize| in_text[i - self.start];
        let escaped = |i: usize| {
            let backslashes =
                bytes[..i].iter().rev().take_while(|&&b| b == b'\\').count();
            !backslashes.is_multiple_of(2)
        };

        // Leave out what opens nothing yet at the end.
        let mut end = self.end;
        let mut left_out = false;
        loop {
            end = self.start + text[self.start..end].trim_ascii_end().len();
            if end == self.start {
                break;
            }
            let last = end - 1;
            let mark = b"*_~`\\".contains(&bytes[last]);
            if !mark || !in_text(last) || escaped(last) {
                break;
            }
            end = last;
            left_out = true;
        }

        // Read the text up to a code span's opener, if one is open: the runs
        // that open emphasis or strikethrough, as where each starts, its mark
        // and how many of its marks are open; the brackets open; and the
        // parentheses open, each with the bracket of the link whose address
        // it begins, if it begins one.
        let mut opened = Vec::new();
        let mut code = None;
        let mut brackets = Vec::new();
        let mut parens = Vec::new();
        let mut i = self.start;
        while i < end {
            let mark = bytes[i];
            if !b"*_~`[]()".contains(&mark) || escaped(i) {
                i += 1;
                continue;
            }
            if b"*_~`".contains(&mark) {
                let len =
                    bytes[i..end].iter().take_while(|&&b| b == mark).count();
                let run = i..i + len;
                let open = run.clone().filter(|&j| in_text(j)).count();
                i = run.end;
                if open == 0 {
                    continue;
                }
                if mark == b'`' {
                    code = Some(run);
                    break;
                }
                let strikes = run.len() == 2 && open == 2;
                if (mark != b'~' || strikes) && can_open(&text[..end], &run) {
                    opened.push((run.start, mark, open));
                }
                continue;
            }
            if in_text(i) {
                match mark {
                    b'[' => brackets.push(i),
                    b']' => {
                        let paren = i + 1;
                        if let Some(bracket) = brackets.pop()
                            && paren < end
                            && bytes[paren] == b'('
                            && in_text(paren)
                        {
                            parens.push((paren, Some(bracket)));
                            i = paren;
                        }
                    }
                    b'(' => parens.push((i, None)),
                    _ => {
                        parens.pop();
                    }
                }
            }
            i += 1;
        }

        let link = parens
            .iter()
            .rev()
            .find_map(|&(paren, bracket)| Some((bracket?, paren)));
        let (cut, mut closers) = match (link, code) {
            (Some((bracket, paren)), _) => {
                // What was left out went with the address.
                left_out = false;
                opened.retain(|&(start, ..)| start < bracket);
                (paren + 1, String::from(")"))
            }
            (None, Some(run)) => {
                let space = if bytes[end - 1] == b'`' { " " } else { "" };
                (end, space.to_owned() + &"`".repeat(run.len()))
            }
            (None, None) => (end, String::new()),
        };
        for &(_, mark, open) in opened.iter().rev() {
            closers.extend(iter::repeat_n(char::from(mark), open));
        }
        if closers.is_empty() && !left_out {
            return None;
        }
        // After the closers, so that each still follows what it closes.
        closers.extend(left_out.then_some(LEFT_OUT));
        Some(Closed {
            text: text[..cut].to_owned() + &closers,
            left_out,
        })
    }
}

/// Whether the run of marks at `run` of `text` can open a span: a run of two
/// or more `*` if it is left-flanking, by CommonMark's rule; any other by
/// its rule for `_`, which adds that it is right-flanking only after
/// punctuation.
fn can_open(text: &str, run: &Range<usize>) -> bool {
    let before = text[..run.start].chars().next_back();
    let after = text[run.end..].chars().next();
    let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
    let punctuation = |c: Option<char>| {
        c.is_some_and(|c| {
            c.is_ascii_punctuation()
                || (!c.is_ascii() && !c.is_alphanumeric() && !c.is_whitespace())
        })
    };
    let left = !space(after)
        && (!punctuation(after) || space(before) || punctuation(before));
    let right = !space(before)
        && (!punctuation(before) || space(after) || punctuation(after));
    let stars = run.len() >= 2 && text.as_bytes()[run.start] == b'*';
    left && (stars || !right || punctuation(before))
}

/// A text's footnotes, as it is parsed.
#[derive(Default)]
struct Footnotes {
    /// The labels referenced, as first written, in the order first
    /// referenced.
    labels: Vec<String>,
    /// Each label's place in `labels`, by its key.
    places: HashMap<String, usize>,
    /// Each note, by its label's key, in the order defined.
    notes: Vec<(String, Vec<MdBlock>)>,
}

impl Footnotes {
    /// The most characters of a URL shown as the text of a note's link.
    const LINK_TEXT_MAX: usize = 40;

    /// What a label matches by. pulldown-cmark matches labels by their case
    /// folding, which differs from lowercase only in a few letters, such as
    /// `ß`; a reference whose label matches its note's only there is text.
    fn key(label: &str) -> String {
        label.to_lowercase()
    }

    fn has_notes(&self) -> bool {
        !self.notes.is_empty()
    }

    /// A reference to `label`, numbered by the label's place in `labels`
    /// until [`gather`](Self::gather) numbers it as its note.
    fn reference(&mut self, label: &str) -> Inline {
        let next = self.labels.len();
        let place = *self.places.entry(Self::key(label)).or_insert(next);
        if place == next {
            self.labels.push(label.to_owned());
        }
        Inline::FootnoteRef {
            number: Self::number(place),
            url: None,
        }
    }

    /// Forgets the labels past the first `len`, all of whose references
    /// were dropped.
    fn forget(&mut self, len: usize) {
        for label in self.labels.drain(len..) {
            self.places.remove(&Self::key(&label));
        }
    }

    /// The number of the footnote at `place`, from 0.
    fn number(place: usize) -> u32 {
        u32::try_from(place + 1).unwrap_or(u32::MAX)
    }

    /// Adds the notes to the end of `blocks`, the first of each label, and
    /// numbers each reference as its note.
    fn gather(self, blocks: &mut Vec<MdBlock>) {
        let Self {
            labels,
            places,
            notes,
        } = self;
        if labels.is_empty() && notes.is_empty() {
            return;
        }

        // Those referenced, in the order first referenced, then the rest in
        // the order defined.
        let mut seen = HashSet::new();
        let mut notes = notes
            .into_iter()
            .filter(|(key, _)| seen.insert(key.clone()))
            .collect::<Vec<_>>();
        notes.sort_by_key(|(key, _)| {
            places.get(key).copied().unwrap_or(usize::MAX)
        });

        // What each label's references become.
        let mut references = vec![None; labels.len()];
        for (place, (key, note)) in notes.iter_mut().enumerate() {
            if let Some(&label) = places.get(key) {
                references[label] = Some(Inline::FootnoteRef {
                    number: Self::number(place),
                    url: Self::only_link(note),
                });
            }
        }

        if !notes.is_empty() {
            let notes = notes.into_iter().map(|(_, note)| note).collect();
            blocks.push(MdBlock::Footnotes { notes });
        }
        let number_each = &mut |inline: &mut Inline| {
            let Inline::FootnoteRef { number, .. } = inline else {
                return;
            };
            let label = *number as usize - 1;
            *inline = references[label].clone().unwrap_or_else(|| {
                let label = &labels[label];
                Inline::Text {
                    text: format!("[^{label}]"),
                }
            });
        };
        visit(blocks, &mut |_: &mut MdBlock| (), number_each);
    }

    /// The link of a note that is only a link. If the link's text is its
    /// URL, it becomes the URL's host and path, cut in the middle when long.
    fn only_link(note: &mut [MdBlock]) -> Option<String> {
        let [MdBlock::Paragraph { inlines }] = note else {
            return None;
        };
        let [Inline::Link { url, inlines }] = inlines.as_mut_slice() else {
            return None;
        };
        if let [Inline::Text { text }] = inlines.as_mut_slice()
            && text == url
        {
            *text = Self::link_text(url);
        }
        Some(url.clone())
    }

    /// `url`'s host, less `www.`, and path, as `example.com/a/page.html`,
    /// or cut in the middle when long: `example.com/…/page.html`.
    fn link_text(url: &str) -> String {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let rest = rest.strip_prefix("www.").unwrap_or(rest);
        let end = rest.find(['?', '#']).unwrap_or(rest.len());
        let shown = rest[..end].trim_end_matches('/');
        let max = Self::LINK_TEXT_MAX;
        let len = shown.chars().count();
        if len <= max {
            return if shown.is_empty() { url } else { shown }.to_owned();
        }

        // The host and the path's last part, if they fit, else as many
        // characters from each end.
        if let Some((host, path)) = shown.split_once('/')
            && let Some((_, last)) = path.rsplit_once('/')
        {
            let cut = format!("{host}/…/{last}");
            if cut.chars().count() <= max {
                return cut;
            }
        }
        let at = |n| shown.char_indices().nth(n).map_or(shown.len(), |c| c.0);
        let (head, tail) = (max / 2, max - 1 - max / 2);
        format!("{}…{}", &shown[..at(head)], &shown[at(len - tail)..])
    }
}

/// Calls `on_block` on each block of `blocks` and `on_inline` on each inline,
/// each before what it holds.
fn visit(
    blocks: &mut [MdBlock],
    on_block: &mut impl FnMut(&mut MdBlock),
    on_inline: &mut impl FnMut(&mut Inline),
) {
    for block in blocks {
        on_block(block);
        match block {
            MdBlock::Paragraph { inlines }
            | MdBlock::Heading { inlines, .. } =>
                visit_inlines(inlines, on_inline),
            MdBlock::Quote { blocks } => visit(blocks, on_block, on_inline),
            MdBlock::List { items, .. } => items
                .iter_mut()
                .for_each(|item| visit(&mut item.blocks, on_block, on_inline)),
            MdBlock::Table { head, rows, .. } => head
                .iter_mut()
                .chain(rows.iter_mut().flatten())
                .for_each(|cell| visit_inlines(cell, on_inline)),
            MdBlock::Footnotes { notes } => notes
                .iter_mut()
                .for_each(|note| visit(note, on_block, on_inline)),
            MdBlock::Code { .. } | MdBlock::Rule => (),
        }
    }
}

fn visit_inlines(
    inlines: &mut [Inline],
    on_inline: &mut impl FnMut(&mut Inline),
) {
    for inline in inlines {
        on_inline(inline);
        match inline {
            Inline::Emphasis { inlines }
            | Inline::Strong { inlines }
            | Inline::Strikethrough { inlines }
            | Inline::Link { inlines, .. }
            | Inline::File { inlines, .. } => visit_inlines(inlines, on_inline),
            _ => (),
        }
    }
}

/// The bytes of text, URLs and paths in `blocks`: about what a copy copies.
#[cfg(test)]
pub(crate) fn text_bytes(blocks: &[MdBlock]) -> usize {
    let bytes = std::cell::Cell::new(0);
    let add = |text: &str| bytes.set(bytes.get() + text.len());
    let on_block = &mut |block: &mut MdBlock| {
        if let MdBlock::Code { text, .. } = block {
            add(text);
        }
    };
    let on_inline = &mut |inline: &mut Inline| match inline {
        Inline::Text { text }
        | Inline::Code { text }
        | Inline::Math { text, .. } => add(text),
        Inline::Link { url, .. } => add(url),
        Inline::File { path, .. } => add(path),
        _ => (),
    };
    visit(&mut blocks.to_vec(), on_block, on_inline);
    bytes.get()
}

/// A reply of at least `len` bytes: lines of prose with marks and links,
/// `lines` to a paragraph, or all in one paragraph if `None`.
#[cfg(test)]
pub(crate) fn prose(len: usize, lines: Option<usize>) -> String {
    let line = "Some *words* with `code` and a [link](https://a.test).";
    let mut reply = String::new();
    for i in 1.. {
        if reply.len() >= len {
            break;
        }
        reply.push_str(line);
        let ends = lines.is_some_and(|lines| i % lines == 0);
        reply.push_str(if ends { "\n\n" } else { "\n" });
    }
    reply
}

/// `url`, if a UI may link to it: a `mailto`, or a web page that opens the
/// host it shows.
fn safe_url(url: String) -> Option<String> {
    let (scheme, _) = url.split_once(':')?;
    let mail = scheme.eq_ignore_ascii_case("mailto");
    (mail || text::web_link(&url)).then_some(url)
}

/// The file or folder on the chat's computer that `target`, a link's, names:
/// a path from `~` or `/`, with its percent-escapes decoded if that gives
/// UTF-8, as markdown viewers do. A relative path, another user's `~name`, a
/// `//host` and a path with a control character are none.
fn file_path(target: &str) -> Option<Target> {
    let path = percent_decode_str(target)
        .decode_utf8()
        .unwrap_or(Cow::Borrowed(target));
    let home = path == "~" || path.starts_with("~/");
    let absolute = path.starts_with('/') && !path.starts_with("//");
    if !(home || absolute) || path.contains(char::is_control) {
        return None;
    }
    let (path, folder) = match path.strip_suffix('/') {
        Some("") => ("/", true),
        Some(folder) => (folder, true),
        None => (&*path, path == "~"),
    };
    Some(Target::File {
        path: path.to_owned(),
        folder,
    })
}

fn heading_level(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

impl From<Alignment> for Align {
    fn from(align: Alignment) -> Self {
        match align {
            Alignment::None => Self::None,
            Alignment::Left => Self::Left,
            Alignment::Center => Self::Center,
            Alignment::Right => Self::Right,
        }
    }
}

/// Amounts of money, whose `$` never delimits math. `hide` replaces each
/// one's `$` before a text is parsed, and `show` puts it back in the blocks.
mod amounts {
    use super::*;

    /// What an amount's `$` is while its text is parsed. DEL is one byte, as
    /// `$` is, and means nothing to pulldown-cmark, which unlike the other
    /// control characters keeps it in a link's URL. A `&#127;` in a text with
    /// an amount comes back as `$` too.
    pub(super) const STAND_IN: &str = "\u{7f}";

    /// `text` with each `$` that [begins an amount](begins_amount) replaced
    /// by [`STAND_IN`], borrowed if it has none.
    ///
    /// This has two rare costs. TeX that begins with a number, as in `$5x$`,
    /// is text, though UIs show math as its source anyway. And DEL isn't
    /// punctuation, as `$` is, so a `**` between punctuation and an amount,
    /// as in `**Total:**$5`, closes nothing.
    ///
    /// [`show`] would turn a DEL already in the text into `$`, so a text that
    /// holds one is left as it is.
    pub(super) fn hide(text: &str) -> Cow<'_, str> {
        let mut hidden = Cow::Borrowed(text);
        if text.contains(STAND_IN) {
            return hidden;
        }
        let dollars = text.match_indices('$').map(|(i, _)| i);
        for i in dollars.filter(|&i| begins_amount(text, i)) {
            hidden.to_mut().replace_range(i..=i, STAND_IN);
        }
        hidden
    }

    /// Whether the `$` at `i` begins an amount, as in `$5`, `$(5)`, `$-5` or
    /// `$.5`. One that a backslash escapes doesn't, being text already, nor
    /// one after another `$`, which is half of display math's `$$`.
    fn begins_amount(text: &str, i: usize) -> bool {
        let (before, after) = text.as_bytes().split_at(i);
        let amount = matches!(
            after,
            [b'$', b'0'..=b'9', ..]
                | [b'$', b'(' | b'-' | b'.', b'0'..=b'9', ..]
        );
        let backslashes =
            before.iter().rev().take_while(|&&b| b == b'\\').count();
        amount && backslashes.is_multiple_of(2) && before.last() != Some(&b'$')
    }

    /// Puts back each `$` in `blocks` that [`hide`] replaced.
    pub(super) fn show(blocks: &mut [MdBlock]) {
        let on_block = &mut |block: &mut MdBlock| {
            if let MdBlock::Code { lang, text } = block {
                lang.iter_mut().chain([text]).for_each(show_dollars);
            }
        };
        let on_inline = &mut |inline: &mut Inline| match inline {
            Inline::Text { text }
            | Inline::Code { text }
            | Inline::Math { text, .. }
            | Inline::Link { url: text, .. }
            | Inline::FootnoteRef {
                url: Some(text), ..
            } => show_dollars(text),
            _ => (),
        };
        visit(blocks, on_block, on_inline);
    }

    fn show_dollars(text: &mut String) {
        if text.contains(STAND_IN) {
            *text = text.replace(STAND_IN, "$");
        }
    }
}

/// Math between `\(` and `\)`, or `\[` and `\]` for display, as models often
/// write it, which CommonMark reads as escaped brackets. `mask` finds each
/// formula in a first parse and blanks it out of the text for a second,
/// which reads nothing in it as markdown and whose events `Formulas::feed`
/// passes on with the formula's math in its place.
mod bracket_math {
    use super::*;

    /// What [`blank`] puts in place of each byte of a formula: no markdown,
    /// and not whitespace, so that each line of the formula stays a line of
    /// its paragraph.
    const BLANK: char = '\u{1a}';

    /// The most rounds in which [`mask`] finds a block that its formulas'
    /// blanks change. Each round parses the whole text, so a text that needs
    /// more draws none of its formulas.
    pub(super) const MAX_ROUNDS: usize = 8;

    pub(super) struct Formula {
        /// From the opener's `\` to just past the closer.
        range: Range<usize>,
        /// The bytes that [`blank`] blanks: `range` less each line break in
        /// it and what begins the next line before its text, such as a
        /// quote's `>`.
        blanked: Vec<Range<usize>>,
        /// The TeX between the brackets, as written.
        tex: String,
        display: bool,
    }

    /// `text` with each formula's bytes blanked, and the formulas.
    pub(super) fn mask(
        text: &str,
        options: Options,
    ) -> (Cow<'_, str>, Vec<Formula>) {
        let (mut formulas, blocks) = find(text, options);
        // A formula's bytes can shape the blocks around it. A backtick in
        // one, say, keeps a line that begins with ``` from opening a fence,
        // and its blank doesn't. So each round parses the masked text, and
        // the formulas of the first block that it changes stay text. A text
        // that needs more than `MAX_ROUNDS` such rounds draws none, so it is
        // parsed at most `MAX_ROUNDS + 2` times here. A stream parses each
        // tail apart, though, so a text past the bound may stream with
        // formulas drawn in its finished blocks and load later with none.
        for _ in 0..=MAX_ROUNDS {
            if formulas.is_empty() {
                break;
            }
            let masked = blank(text, &formulas);
            let Some(changed) = changed_block(&blocks, &masked, options) else {
                return (Cow::Owned(masked), formulas);
            };
            let count = formulas.len();
            formulas.retain(|formula| !changed.contains(&formula.range.start));
            // A change that no formula is in would come again, so then none
            // is drawn.
            if formulas.len() == count {
                break;
            }
        }
        (Cow::Borrowed(text), Vec::new())
    }

    /// The formulas in `text`, and its blocks. Both brackets of each formula
    /// are text of one paragraph, heading or table cell, so that none in
    /// code, a link's URL or raw HTML counts, and the block's end ends the
    /// search for a closer. They are also in the text of one link, or of
    /// none, so that the two parses agree on each link, and a link's end
    /// ends the search too. Inside a formula, any other bracket, or a link,
    /// is TeX.
    fn find(text: &str, options: Options) -> (Vec<Formula>, Vec<Block>) {
        let (mut formulas, mut blocks) = (Vec::new(), Vec::new());
        if !text.contains("\\(") && !text.contains("\\[") {
            return (formulas, blocks);
        }
        let mut leaf = Leaf::default();
        // The links that the next event is in, the innermost last.
        let mut links = Vec::new();
        let (mut code, mut autolink, mut table) = (false, false, false);
        for (event, range) in Parser::new_ext(text, options).into_offset_iter()
        {
            blocks.extend(block(&event, &range));
            if !is_inline(&event) {
                leaf.find(text, table, &mut formulas);
                leaf = Leaf::default();
            }
            match event {
                Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) => code = true,
                Event::End(TagEnd::CodeBlock | TagEnd::HtmlBlock) =>
                    code = false,
                Event::Start(Tag::Link {
                    link_type: LinkType::Autolink | LinkType::Email,
                    ..
                }) => autolink = true,
                Event::End(TagEnd::Link) => autolink = false,
                Event::Start(Tag::Table(_)) => table = true,
                Event::End(TagEnd::Table) => table = false,
                _ => (),
            }
            if code || !is_inline(&event) {
                continue;
            }
            match event {
                Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                    links.push(leaf.ends.len());
                    // Until it ends, every link that starts is inside it.
                    leaf.ends.push(usize::MAX);
                }
                Event::End(TagEnd::Link | TagEnd::Image) => {
                    if let Some(link) = links.pop() {
                        leaf.ends[link] = leaf.ends.len();
                    }
                }
                Event::Text(_) if !autolink =>
                    leaf.texts.push((range.clone(), links.last().copied())),
                _ => (),
            }
            if !matches!(event, Event::End(_)) {
                leaf.starts.push(range.start);
            }
        }
        leaf.find(text, table, &mut formulas);
        (formulas, blocks)
    }

    /// Whether `event` is part of a paragraph's text, not of the blocks
    /// around it.
    pub(super) fn is_inline(event: &Event<'_>) -> bool {
        match event {
            Event::Start(tag) => matches!(
                tag,
                Tag::Emphasis
                    | Tag::Strong
                    | Tag::Strikethrough
                    | Tag::Superscript
                    | Tag::Subscript
                    | Tag::Link { .. }
                    | Tag::Image { .. }
            ),
            Event::End(tag) => matches!(
                tag,
                TagEnd::Emphasis
                    | TagEnd::Strong
                    | TagEnd::Strikethrough
                    | TagEnd::Superscript
                    | TagEnd::Subscript
                    | TagEnd::Link
                    | TagEnd::Image
            ),
            Event::Text(_)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::InlineHtml(_)
            | Event::FootnoteReference(_)
            | Event::SoftBreak
            | Event::HardBreak => true,
            Event::Html(_) | Event::Rule | Event::TaskListMarker(_) => false,
        }
    }

    /// The events of a paragraph's, heading's or table cell's text, by where
    /// they are. An image is a link here, as it is in the blocks.
    #[derive(Default)]
    struct Leaf {
        /// Each text's, but an autolink's, and the link it is in.
        texts: Vec<(Range<usize>, Option<usize>)>,
        /// Each link's end, by the order they start, as how many links had
        /// started by then: those inside link `l` are `l + 1..ends[l]`.
        ends: Vec<usize>,
        /// Where each event starts, but those that end spans.
        starts: Vec<usize>,
    }

    impl Leaf {
        /// Adds the formulas of this leaf of `text` to `formulas`.
        fn find(&self, text: &str, table: bool, formulas: &mut Vec<Formula>) {
            let bytes = text.as_bytes();
            // The opener of the formula being read: where its `\` is,
            // whether it is `\[`, and the link it is in.
            let mut open: Option<(usize, bool, Option<usize>)> = None;
            let brackets = self
                .texts
                .iter()
                .flat_map(|(range, link)| range.clone().map(|at| (at, *link)));
            for (at, link) in brackets {
                let (opens, display) = match bytes[at] {
                    b'(' => (true, false),
                    b'[' => (true, true),
                    b')' => (false, false),
                    b']' => (false, true),
                    _ => continue,
                };
                // A bracket in text after an odd run of backslashes was
                // escaped by the last of them.
                let backslashes = bytes[..at]
                    .iter()
                    .rev()
                    .take_while(|&&b| b == b'\\')
                    .count();
                if backslashes.is_multiple_of(2) {
                    continue;
                }
                // An opener whose link has ended stays text.
                if open.is_some_and(|(.., outer)| !self.encloses(outer, link)) {
                    open = None;
                }
                match open {
                    None if opens => open = Some((at - 1, display, link)),
                    Some((start, opened, outer))
                        if !opens && opened == display && outer == link =>
                    {
                        open = None;
                        let range = start..at + 1;
                        formulas
                            .extend(self.formula(text, range, display, table));
                    }
                    _ => (),
                }
            }
        }

        /// Whether a text in link `inner` is also in link `outer`. Every
        /// text is in `None`, no link.
        fn encloses(&self, outer: Option<usize>, inner: Option<usize>) -> bool {
            match (outer, inner) {
                (None, _) => true,
                (Some(outer), Some(inner)) =>
                    (outer..self.ends[outer]).contains(&inner),
                (Some(_), None) => false,
            }
        }

        /// The formula at `range` of `text`, unless its TeX is blank.
        fn formula(
            &self,
            text: &str,
            range: Range<usize>,
            display: bool,
            table: bool,
        ) -> Option<Formula> {
            // Where the closer's `\` is.
            let end = range.end - 2;
            let mut tex = String::new();
            let mut blanked = Vec::new();
            // The line being read: where its blanks and its TeX start.
            let (mut line, mut from) = (range.start, range.start + 2);
            while let Some(newline) = text.get(from..end)?.find('\n') {
                let newline = from + newline;
                tex.push_str(&text[from..=newline]);
                let line_end =
                    newline - usize::from(text[..newline].ends_with('\r'));
                blanked.push(line..line_end);

                // The next line's text starts at its first event, or at the
                // `\` of the escape that the event follows.
                let next =
                    self.starts.partition_point(|&start| start <= newline);
                let mut start = *self.starts.get(next)?;
                if text.as_bytes()[start - 1] == b'\\' {
                    start -= 1;
                }
                (line, from) = (start, start);
            }
            tex.push_str(text.get(from..end)?);
            blanked.push(line..range.end);
            if tex.trim().is_empty() {
                return None;
            }
            // As in code, a table's `|` in TeX is escaped.
            if table {
                tex = tex.replace("\\|", "|");
            }
            Some(Formula {
                range,
                blanked,
                tex,
                display,
            })
        }
    }

    /// A block's kind, and where it is.
    type Block = (TagEnd, Range<usize>);

    /// The block that `event` starts or ends, if it does.
    fn block(event: &Event<'_>, range: &Range<usize>) -> Option<Block> {
        let kind = match event {
            _ if is_inline(event) => return None,
            Event::Start(tag) => tag.to_end(),
            Event::End(kind) => *kind,
            _ => return None,
        };
        Some((kind, range.clone()))
    }

    /// Where the first of `blocks` is that `masked` doesn't parse to, if
    /// one is.
    fn changed_block(
        blocks: &[Block],
        masked: &str,
        options: Options,
    ) -> Option<Range<usize>> {
        let mut parsed = Parser::new_ext(masked, options)
            .into_offset_iter()
            .filter_map(|(event, range)| block(&event, &range));
        let changed = blocks
            .iter()
            .find(|&block| parsed.next().as_ref() != Some(block));
        match changed {
            Some((_, range)) => Some(range.clone()),
            // `masked` has all of `blocks`, then more.
            None => parsed.next().map(|_| 0..masked.len()),
        }
    }

    /// `text` with each formula's bytes blanked.
    fn blank(text: &str, formulas: &[Formula]) -> String {
        let mut masked = String::with_capacity(text.len());
        let mut done = 0;
        for range in formulas.iter().flat_map(|formula| &formula.blanked) {
            masked.push_str(&text[done..range.start]);
            masked.extend(iter::repeat_n(BLANK, range.len()));
            done = range.end;
        }
        masked.push_str(&text[done..]);
        masked
    }

    /// A text's formulas, as its masked text's events go by.
    pub(super) struct Formulas {
        formulas: Vec<Formula>,
        /// The first that doesn't end before the last event fed.
        next: usize,
    }

    impl Formulas {
        pub(super) fn new(formulas: Vec<Formula>) -> Self {
            Self { formulas, next: 0 }
        }

        /// Passes `event`, at `range` of the masked text, on to `emit`, with
        /// each formula's math in place of its first blank, and the rest of
        /// its blanks and line breaks left out. Each event goes with where
        /// it is: a formula's math from its opener to its closer.
        pub(super) fn feed(
            &mut self,
            event: Event<'_>,
            range: Range<usize>,
            emit: &mut impl FnMut(Event<'_>, Range<usize>),
        ) {
            while self
                .formulas
                .get(self.next)
                .is_some_and(|formula| formula.range.end <= range.start)
            {
                self.next += 1;
            }
            let inside = self
                .formulas
                .get(self.next)
                .is_some_and(|formula| formula.range.contains(&range.start));
            let overlapping = self.formulas[self.next..]
                .iter_mut()
                .take_while(|formula| formula.range.start < range.end);
            match event {
                // A text with blanks in it is a slice of the masked text,
                // as blanks are no entity or escape.
                Event::Text(text) if text.len() == range.len() => {
                    let piece = |from: usize, to: usize| {
                        let piece = &text[from - range.start..to - range.start];
                        Event::Text(CowStr::Borrowed(piece))
                    };
                    let mut at = range.start;
                    for formula in overlapping {
                        let start = formula.range.start;
                        if at < start {
                            emit(piece(at, start), at..start);
                        }
                        if start >= range.start {
                            let tex = CowStr::from(mem::take(&mut formula.tex));
                            let math = match formula.display {
                                true => Event::DisplayMath(tex),
                                false => Event::InlineMath(tex),
                            };
                            emit(math, formula.range.clone());
                        }
                        at = at.max(formula.range.end.min(range.end));
                    }
                    if at < range.end {
                        emit(piece(at, range.end), at..range.end);
                    }
                }
                Event::SoftBreak | Event::HardBreak if inside => (),
                event => emit(event, range),
            }
        }
    }
}

/// Bare URLs, which GitHub links as it does those in `<>`.
mod autolinks {
    #[cfg(test)]
    use std::cell::Cell;

    use super::*;

    /// `inlines` with each bare `http` or `https` URL in their text, outside
    /// links, a link.
    pub(super) fn linkify(inlines: Vec<Inline>) -> Vec<Inline> {
        let mut linked = Vec::with_capacity(inlines.len());
        for inline in inlines {
            match inline {
                Inline::Text { text } => split(&text, &mut linked),
                Inline::Emphasis { inlines } => linked.push(Inline::Emphasis {
                    inlines: linkify(inlines),
                }),
                Inline::Strong { inlines } => linked.push(Inline::Strong {
                    inlines: linkify(inlines),
                }),
                Inline::Strikethrough { inlines } =>
                    linked.push(Inline::Strikethrough {
                        inlines: linkify(inlines),
                    }),
                inline => linked.push(inline),
            }
        }
        linked
    }

    /// Adds `text` to `inlines`, each URL in it that begins a word a link
    /// unless [`safe_url`] refuses it, which leaves it text.
    fn split(text: &str, inlines: &mut Vec<Inline>) {
        let mut added = 0;
        let mut from = 0;
        while let Some(start) = text[from..].find("http").map(|i| from + i) {
            let begins_word = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace() || "(*_~".contains(c));
            let Some(len) =
                begins_word.then_some(&text[start..]).and_then(url_len)
            else {
                from = start + "http".len();
                continue;
            };
            let end = start + len;
            from = end;
            let Some(url) = safe_url(text[start..end].to_owned()) else {
                continue;
            };
            if added < start {
                inlines.push(Inline::Text {
                    text: text[added..start].to_owned(),
                });
            }
            let shown = Inline::Text { text: url.clone() };
            inlines.push(Inline::Link {
                url,
                inlines: vec![shown],
            });
            added = end;
        }
        if added < text.len() {
            inlines.push(Inline::Text {
                text: text[added..].to_owned(),
            });
        }
    }

    /// The length of the URL that `text` begins with, if any: `http://` or
    /// `https://`, a host, and the rest up to a space or a `<`, less the
    /// punctuation that ends a sentence and any `)` that closes nothing.
    fn url_len(text: &str) -> Option<usize> {
        // A host begins with a letter or digit, which trimming never takes
        // off, so a URL without one is refused before it is read.
        let rest = text
            .strip_prefix("https://")
            .or_else(|| text.strip_prefix("http://"))
            .filter(|rest| rest.starts_with(char::is_alphanumeric))?;
        let scheme = text.len() - rest.len();
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '<')
            .unwrap_or(rest.len());
        let mut url = &text[..scheme + end];

        // Trimming punctuation takes off no parenthesis, so the counts
        // change only as a `)` comes off.
        let opens = url.matches('(').count();
        let mut closes = url.matches(')').count();
        #[cfg(test)]
        READ.set(READ.get() + 3 * url.len());
        loop {
            url =
                url.trim_end_matches(['?', '!', '.', ',', ':', '*', '_', '~']);
            match url.strip_suffix(')') {
                Some(inner) if closes > opens => {
                    url = inner;
                    closes -= 1;
                }
                _ => break,
            }
        }
        Some(url.len())
    }

    #[cfg(test)]
    thread_local! {
        /// The bytes read on this thread by `url_len`'s scans of a whole URL:
        /// the search for its end, and the counts of its parentheses.
        pub(super) static READ: Cell<usize> = const { Cell::new(0) };
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod test {
    use std::{
        cell::RefCell,
        iter,
        time::{Duration, Instant},
    };

    use proptest::prelude::*;

    use super::*;

    fn text(text: &str) -> Inline {
        Inline::Text {
            text: text.to_owned(),
        }
    }

    fn paragraph(inlines: Vec<Inline>) -> MdBlock {
        MdBlock::Paragraph { inlines }
    }

    fn math(text: &str, display: bool) -> Inline {
        Inline::Math {
            text: text.to_owned(),
            display,
        }
    }

    fn strong(inlines: Vec<Inline>) -> Inline {
        Inline::Strong { inlines }
    }

    fn link(url: &str, inlines: Vec<Inline>) -> Inline {
        Inline::Link {
            url: url.to_owned(),
            inlines,
        }
    }

    fn file(path: &str, folder: bool, label: &str) -> Inline {
        Inline::File {
            path: path.to_owned(),
            folder,
            inlines: vec![text(label)],
        }
    }

    /// A bare URL's link.
    fn bare(url: &str) -> Inline {
        link(url, vec![text(url)])
    }

    fn reference(number: u32, url: Option<&str>) -> Inline {
        Inline::FootnoteRef {
            number,
            url: url.map(str::to_owned),
        }
    }

    /// `text` in pieces of `len` bytes, or more to keep characters whole.
    fn in_pieces(text: &str, len: usize) -> impl Iterator<Item = &str> {
        let mut rest = text;
        iter::from_fn(move || {
            let mut end = len.min(rest.len());
            while !rest.is_char_boundary(end) {
                end += 1;
            }
            let (piece, after) = rest.split_at(end);
            rest = after;
            (!piece.is_empty()).then_some(piece)
        })
    }

    /// Streams `text` in pieces of `len` bytes.
    fn stream(text: &str, len: usize) -> MarkdownStream {
        stream_within(text, len, Bounds::default())
    }

    fn stream_within(text: &str, len: usize, bounds: Bounds) -> MarkdownStream {
        let mut stream = MarkdownStream {
            bounds,
            ..MarkdownStream::new()
        };
        in_pieces(text, len).for_each(|piece| stream.push(piece));
        stream
    }

    /// `text` with what its last leaf has open closed at its end.
    fn close(text: &str) -> Closed {
        close_within(text, Bounds::default())
    }

    fn close_within(text: &str, bounds: Bounds) -> Closed {
        let parsed = Parsed::new(text, bounds, Counts::default());
        parsed.close(text).unwrap_or_else(|| Closed {
            text: text.to_owned(),
            left_out: false,
        })
    }

    /// What a stream of `text` draws: its blocks, closed at its end.
    fn parse_closed(text: &str) -> Vec<MdBlock> {
        parse_closed_within(text, Bounds::default())
    }

    fn parse_closed_within(text: &str, bounds: Bounds) -> Vec<MdBlock> {
        let closed = close_within(text, bounds);
        closed.parse(parse_within(text, bounds), bounds, Counts::default())
    }

    /// Every text, URL and path in `blocks`, one after another.
    fn shown(blocks: &[MdBlock]) -> String {
        let shown = RefCell::new(String::new());
        let add = |text: &str| shown.borrow_mut().push_str(text);
        let on_block = &mut |block: &mut MdBlock| {
            if let MdBlock::Code { lang, text } = block {
                lang.iter().chain([&*text]).for_each(|text| add(text));
            }
        };
        let on_inline = &mut |inline: &mut Inline| match inline {
            Inline::Text { text }
            | Inline::Code { text }
            | Inline::Math { text, .. }
            | Inline::Link { url: text, .. }
            | Inline::File { path: text, .. }
            | Inline::FootnoteRef {
                url: Some(text), ..
            } => add(text),
            _ => (),
        };
        visit(&mut blocks.to_vec(), on_block, on_inline);
        shown.into_inner()
    }

    /// How many of the inlines in `blocks` are formulas.
    fn formulas(blocks: &[MdBlock]) -> usize {
        let mut blocks = blocks.to_vec();
        let mut count = 0;
        let on_inline = &mut |inline: &mut Inline| {
            count += usize::from(matches!(inline, Inline::Math { .. }));
        };
        visit(&mut blocks, &mut |_: &mut MdBlock| (), on_inline);
        count
    }

    /// How deep the blocks nest: quotes and lists, and spans.
    fn depth(blocks: &[MdBlock]) -> (usize, usize) {
        fn inlines_depth(inlines: &[Inline]) -> usize {
            inlines
                .iter()
                .map(|inline| match inline {
                    Inline::Emphasis { inlines }
                    | Inline::Strong { inlines }
                    | Inline::Strikethrough { inlines }
                    | Inline::Link { inlines, .. }
                    | Inline::File { inlines, .. } =>
                        1 + inlines_depth(inlines),
                    _ => 0,
                })
                .max()
                .unwrap_or(0)
        }
        blocks
            .iter()
            .map(|block| match block {
                MdBlock::Paragraph { inlines }
                | MdBlock::Heading { inlines, .. } =>
                    (0, inlines_depth(inlines)),
                MdBlock::Quote { blocks } => {
                    let (blocks, inlines) = depth(blocks);
                    (blocks + 1, inlines)
                }
                MdBlock::List { items, .. } => {
                    let (blocks, inlines) = items
                        .iter()
                        .map(|item| depth(&item.blocks))
                        .fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
                    (blocks + 1, inlines)
                }
                MdBlock::Table { head, rows, .. } => {
                    let cells = head.iter().chain(rows.iter().flatten());
                    (0, cells.map(|c| inlines_depth(c)).max().unwrap_or(0))
                }
                MdBlock::Footnotes { notes } => {
                    let (blocks, inlines) = notes
                        .iter()
                        .map(|note| depth(note))
                        .fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
                    (blocks + 1, inlines)
                }
                MdBlock::Code { .. } | MdBlock::Rule => (0, 0),
            })
            .fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)))
    }

    #[test]
    fn parses_a_reply() {
        let reply = "\
# Plan

Some *emphasis*, **strong**, ~~struck~~ and `code`, with $x^2$.
A [link](https://lexe.app \"Lexe\").

- [x] done
- [ ] todo

2. two
3. three

> quoted

```rust
fn main() {}
```

| a | b |
|:--|--:|
| 1 | 2 |

---
";
        let blocks = parse(reply);
        let expected = vec![
            MdBlock::Heading {
                level: 1,
                inlines: vec![text("Plan")],
            },
            paragraph(vec![
                text("Some "),
                Inline::Emphasis {
                    inlines: vec![text("emphasis")],
                },
                text(", "),
                Inline::Strong {
                    inlines: vec![text("strong")],
                },
                text(", "),
                Inline::Strikethrough {
                    inlines: vec![text("struck")],
                },
                text(" and "),
                Inline::Code {
                    text: "code".to_owned(),
                },
                text(", with "),
                Inline::Math {
                    text: "x^2".to_owned(),
                    display: false,
                },
                text("."),
                Inline::SoftBreak,
                text("A "),
                Inline::Link {
                    url: "https://lexe.app".to_owned(),
                    inlines: vec![text("link")],
                },
                text("."),
            ]),
            MdBlock::List {
                start: None,
                items: vec![
                    ListItem {
                        checked: Some(true),
                        marker: None,
                        blocks: vec![paragraph(vec![text("done")])],
                    },
                    ListItem {
                        checked: Some(false),
                        marker: None,
                        blocks: vec![paragraph(vec![text("todo")])],
                    },
                ],
            },
            MdBlock::List {
                start: Some(2),
                items: vec![
                    ListItem {
                        checked: None,
                        marker: None,
                        blocks: vec![paragraph(vec![text("two")])],
                    },
                    ListItem {
                        checked: None,
                        marker: None,
                        blocks: vec![paragraph(vec![text("three")])],
                    },
                ],
            },
            MdBlock::Quote {
                blocks: vec![paragraph(vec![text("quoted")])],
            },
            MdBlock::Code {
                lang: Some("rust".to_owned()),
                text: "fn main() {}\n".to_owned(),
            },
            MdBlock::Table {
                align: vec![Align::Left, Align::Right],
                head: vec![vec![text("a")], vec![text("b")]],
                rows: vec![vec![vec![text("1")], vec![text("2")]]],
            },
            MdBlock::Rule,
        ];
        assert_eq!(blocks, expected);
    }

    /// Nothing in a message makes a UI run or load anything.
    #[test]
    fn renders_untrusted_markdown_safely() {
        let blocks = parse(
            "<script>alert(1)</script>\n\n\
             [a](javascript:alert(1)) [b](JAVASCRIPT:x) [c](relative) \
             ![tracker](https://evil.example/t.png) <x@example.com> \
             <span>hi</span>",
        );
        let expected = vec![
            MdBlock::Code {
                lang: None,
                text: "<script>alert(1)</script>\n".to_owned(),
            },
            paragraph(vec![
                text("a b c "),
                Inline::Link {
                    url: "https://evil.example/t.png".to_owned(),
                    inlines: vec![text("tracker")],
                },
                text(" "),
                Inline::Link {
                    url: "mailto:x@example.com".to_owned(),
                    inlines: vec![text("x@example.com")],
                },
                text(" <span>hi</span>"),
            ]),
        ];
        assert_eq!(blocks, expected);
    }

    /// A link never holds another, as an image inside a link would.
    #[test]
    fn a_link_holds_no_link() {
        let blocks = parse(
            "[![logo](https://img.example/a.png) Lexe](https://lexe.app) \
             [*![x](https://img.example/x.png)*](https://outer.example)",
        );
        let expected = vec![paragraph(vec![
            Inline::Link {
                url: "https://lexe.app".to_owned(),
                inlines: vec![text("logo Lexe")],
            },
            text(" "),
            Inline::Link {
                url: "https://outer.example".to_owned(),
                inlines: vec![Inline::Emphasis {
                    inlines: vec![text("x")],
                }],
            },
        ])];
        assert_eq!(blocks, expected);
    }

    /// A link to a path from `~` or `/` keeps the path, decoded, and whether
    /// it is a folder's; any other that isn't a URL is its text.
    #[test]
    fn a_link_to_a_path_is_a_file() {
        let files = [
            ("~/notes/trip.md", "~/notes/trip.md", false),
            ("/var/log/app.log", "/var/log/app.log", false),
            ("~/notes/", "~/notes", true),
            ("/srv/", "/srv", true),
            ("~", "~", true),
            ("~/", "~", true),
            ("/", "/", true),
            // One `/` goes from the end.
            ("~/notes//", "~/notes/", true),
            // An escape is decoded, unless that isn't UTF-8.
            (
                "<~/My Documents/q3 report.pdf>",
                "~/My Documents/q3 report.pdf",
                false,
            ),
            (
                "~/My%20Documents/caf%C3%A9.md",
                "~/My Documents/café.md",
                false,
            ),
            ("%7E/a.md", "~/a.md", false),
            ("~/caf%E9%20a.md", "~/caf%E9%20a.md", false),
            ("~/100%.md", "~/100%.md", false),
            // Nothing else is read in it.
            ("~/a.md?b#c", "~/a.md?b#c", false),
            ("~/a/../b.md", "~/a/../b.md", false),
            // An amount in it keeps its `$`.
            ("~/$5.md", "~/$5.md", false),
        ];
        for (target, path, folder) in files {
            let parsed = parse(&format!("see [it]({target})"));
            let inlines = vec![text("see "), file(path, folder, "it")];
            assert_eq!(parsed, vec![paragraph(inlines)], "{target}");
        }

        let refused = [
            "",
            "notes/a.md",
            "./a.md",
            "../a.md",
            "~name/a.md",
            "~name",
            "//host/x",
            "%2F/host/x",
            "file:///etc/hosts",
            "~/a%0Ab.md",
            "~/a%00",
            "~/a%7Fb.md",
            "~/a&#127;b.md",
            "~/a%1F",
            "~/a%C2%85b.md",
        ];
        for target in refused {
            let parsed = parse(&format!("see [it]({target})"));
            assert_eq!(
                parsed,
                vec![paragraph(vec![text("see it")])],
                "{target}"
            );
        }
    }

    /// An image's path is a link with its alt text, and a link in a link, of
    /// either kind, is its text.
    #[test]
    fn a_file_link_is_as_other_links() {
        let blocks = parse(
            "![chart](~/out/chart.png) [![logo](~/a.png) Lexe](https://lexe.app) \
             [![logo](https://img.example/a.png)](~/notes/) \
             [![logo](~/a.png)](~/b.md) [pay $5](~/c.md)",
        );
        let expected = vec![paragraph(vec![
            file("~/out/chart.png", false, "chart"),
            text(" "),
            link("https://lexe.app", vec![text("logo Lexe")]),
            text(" "),
            file("~/notes", true, "logo"),
            text(" "),
            file("~/b.md", false, "logo"),
            text(" "),
            file("~/c.md", false, "pay $5"),
        ])];
        assert_eq!(blocks, expected);

        // As a link's address, a path shows no part of itself as it streams.
        let reply = "see [the notes](~/not";
        let shown = vec![paragraph(vec![text("see the notes")])];
        assert_eq!(stream(reply, 1).blocks(), shown);
    }

    /// The tag and fields that the web reads.
    #[test]
    fn a_file_link_is_tagged_file() {
        let json = serde_json::to_value(file("~/notes", true, "n")).unwrap();
        let expected = serde_json::json!({
            "kind": "file",
            "path": "~/notes",
            "folder": true,
            "inlines": [{ "kind": "text", "text": "n" }],
        });
        assert_eq!(json, expected);
    }

    /// A `$` that begins an amount of money never delimits math.
    #[test]
    fn an_amount_is_not_math() {
        let reply =
            "The total is **$1,200**, or **$950 after the yearly discount**.";
        let expected = vec![paragraph(vec![
            text("The total is "),
            strong(vec![text("$1,200")]),
            text(", or "),
            strong(vec![text("$950 after the yearly discount")]),
            text("."),
        ])];
        assert_eq!(parse(reply), expected);

        let amounts = [
            "$5 and $10",
            "costs $5-$10",
            "US$5",
            "$(1,200) and $(950)",
            "$.50 and $.75",
            "$-5 to $-1",
        ];
        for amount in amounts {
            assert_eq!(parse(amount), vec![paragraph(vec![text(amount)])]);
        }

        // An escaped `$` is text already, and one after an escaped
        // backslash still begins an amount.
        let escaped = [
            (r"\$5 and $10", "$5 and $10"),
            (r"\\$5 or x$", r"\$5 or x$"),
        ];
        for (input, shown) in escaped {
            assert_eq!(parse(input), vec![paragraph(vec![text(shown)])]);
        }
    }

    /// Math whose `$` begins no amount is math, as is display math however
    /// it begins.
    #[test]
    fn math_is_still_math() {
        let cases = [
            ("$x^2$", vec![math("x^2", false)]),
            (r"$$\sum_i x_i$$", vec![math(r"\sum_i x_i", true)]),
            ("$$1 + 1$$", vec![math("1 + 1", true)]),
            ("$a$ costs $5", vec![math("a", false), text(" costs $5")]),
            // The TeX is as written: no markdown, escape or entity in it.
            (r"$a_1 * b_2 * c$", vec![math("a_1 * b_2 * c", false)]),
            (
                r"$\{x\} \\ y &amp;$",
                vec![math(r"\{x\} \\ y &amp;", false)],
            ),
        ];
        for (input, inlines) in cases {
            assert_eq!(parse(input), vec![paragraph(inlines)], "{input}");
        }
    }

    /// Math between `\(` and `\)`, or `\[` and `\]` for display, is math, its
    /// TeX as written.
    #[test]
    fn bracketed_math_is_math() {
        let cases = [
            (r"\(x^2\)", vec![math("x^2", false)]),
            (r"\[x^2\]", vec![math("x^2", true)]),
            (
                r"So \( x \) and \[ y \].",
                vec![
                    text("So "),
                    math(" x ", false),
                    text(" and "),
                    math(" y ", true),
                    text("."),
                ],
            ),
            // No markdown, escape, entity or HTML in it.
            (r"\(a_1 * b_2 * c_3\)", vec![math("a_1 * b_2 * c_3", false)]),
            (
                r"\(\{x \mid x_i > 0\}\)",
                vec![math(r"\{x \mid x_i > 0\}", false)],
            ),
            (
                r"\[\begin{matrix} a & b \\ c & d \end{matrix}\]",
                vec![math(r"\begin{matrix} a & b \\ c & d \end{matrix}", true)],
            ),
            (
                r"\(a < b &amp; c <em>d</em> `e` [f](https://f.example)\)",
                vec![math(
                    r"a < b &amp; c <em>d</em> `e` [f](https://f.example)",
                    false,
                )],
            ),
            // Money keeps its `$` beside math of either kind.
            (
                r"\(x\) costs $5, $y$ costs $6",
                vec![
                    math("x", false),
                    text(" costs $5, "),
                    math("y", false),
                    text(" costs $6"),
                ],
            ),
            (
                r"\(\$5 + x\) is $5 more",
                vec![math(r"\$5 + x", false), text(" is $5 more")],
            ),
            // Another bracket inside is TeX: only the opener's closer ends it.
            (r"\[ \(x\) \]", vec![math(r" \(x\) ", true)]),
            (r"\(a \( [b, c\] \)", vec![math(r"a \( [b, c\] ", false)]),
            (r"\(a \\\)", vec![math(r"a \\", false)]),
            // The closer is in the opener's link, or in none: a link between
            // them is TeX, and an opener whose link ends first stays text.
            (
                r"[\(x\)](https://a.example)",
                vec![link("https://a.example", vec![math("x", false)])],
            ),
            (
                r"[\(x](https://a.example)\)",
                vec![link("https://a.example", vec![text("(x")]), text(")")],
            ),
            (
                r"[\(x](https://a.example)\(y\)",
                vec![
                    link("https://a.example", vec![text("(x")]),
                    math("y", false),
                ],
            ),
            (
                r"\(x [y\)](https://a.example)",
                vec![text("(x "), link("https://a.example", vec![text("y)")])],
            ),
            (
                r"\(x [y\)](https://a.example) z\)",
                vec![math(r"x [y\)](https://a.example) z", false)],
            ),
            (
                r"![\(x](https://a.example/a.png)\)",
                vec![
                    link("https://a.example/a.png", vec![text("(x")]),
                    text(")"),
                ],
            ),
        ];
        for (input, inlines) in cases {
            assert_eq!(parse(input), vec![paragraph(inlines)], "{input}");
        }
    }

    /// The closer is in the opener's image, as in a link.
    #[test]
    fn bracketed_math_in_nested_images() {
        let cases = [
            // An opener in an inner image stays text once a bracket comes
            // outside it: in the outer image,
            (
                r"![a ![\(x](b) y\) \(z\)](https://a.example)",
                vec![text("a (x y) "), math("z", false)],
            ),
            // or in the next inner image.
            (
                r"![a ![\(x](b) ![\(y\)](c)](https://a.example)",
                vec![text("a (x "), math("y", false)],
            ),
            // An inner image between brackets in the outer one's text is
            // TeX, and so is a closer in it.
            (
                r"![\(x ![y \)](b) z\)](https://a.example)",
                vec![math(r"x ![y \)](b) z", false)],
            ),
        ];
        for (input, inlines) in cases {
            let image = link("https://a.example", inlines);
            assert_eq!(parse(input), vec![paragraph(vec![image])], "{input}");
        }
    }

    /// Without both brackets in the text of one block, the brackets are the
    /// text they are in CommonMark.
    #[test]
    fn bracketed_math_needs_both_brackets_in_text() {
        let cases = [
            (r"\(x", "(x"),
            (r"x\)", "x)"),
            (r"\(x\] y", "(x] y"),
            (r"\(\) and \[ \]", "() and [ ]"),
            (r"\\(x\\)", r"\(x\)"),
        ];
        for (input, shown) in cases {
            assert_eq!(
                parse(input),
                vec![paragraph(vec![text(shown)])],
                "{input}"
            );
        }

        // In code, a link's URL, raw HTML or an autolink.
        let reply = "\
`\\(x\\)` [a](https://a.example/\\(b\\)) <span title=\"\\(c\\)\"> \
<https://d.example/\\(e\\)>

```
\\[f\\]
```

<div>
\\[g\\]
</div>
";
        let expected = vec![
            paragraph(vec![
                Inline::Code {
                    text: r"\(x\)".to_owned(),
                },
                text(" "),
                link("https://a.example/(b)", vec![text("a")]),
                text(r#" <span title="\(c\)"> "#),
                bare(r"https://d.example/\(e\)"),
            ]),
            MdBlock::Code {
                lang: None,
                text: "\\[f\\]\n".to_owned(),
            },
            MdBlock::Code {
                lang: None,
                text: "<div>\n\\[g\\]\n</div>\n".to_owned(),
            },
        ];
        assert_eq!(parse(reply), expected);

        // A blank line, or the end of a block, ends the search for a closer.
        let expected =
            vec![paragraph(vec![text("[a")]), paragraph(vec![text("]b]")])];
        assert_eq!(parse("\\[a\n\n\\]b\\]"), expected);
        let expected = vec![
            MdBlock::Heading {
                level: 1,
                inlines: vec![text("(a")],
            },
            paragraph(vec![text("b)")]),
        ];
        assert_eq!(parse("# \\(a\nb\\)"), expected);
    }

    /// A formula may span the lines of a quote's or a list item's text,
    /// without what begins each line, and be in a table's cell, a heading, a
    /// span or a link.
    #[test]
    fn bracketed_math_in_blocks() {
        let reply = "\
> Where \\[
> a = b \\\\
>   c = d
> \\]

- \\(x_1\\) and
  \\(x_2 *
  y\\)

| \\(a \\| b\\) | *\\(c\\)* |
|---|---|

# \\(h\\)

Text \\[e = mc^2\\] **\\(f\\)** [\\(g\\)](https://g.example)
";
        let expected = vec![
            MdBlock::Quote {
                blocks: vec![paragraph(vec![
                    text("Where "),
                    math("\na = b \\\\\nc = d\n", true),
                ])],
            },
            MdBlock::List {
                start: None,
                items: vec![ListItem {
                    checked: None,
                    marker: None,
                    blocks: vec![paragraph(vec![
                        math("x_1", false),
                        text(" and"),
                        Inline::SoftBreak,
                        math("x_2 *\ny", false),
                    ])],
                }],
            },
            MdBlock::Table {
                align: vec![Align::None, Align::None],
                head: vec![
                    vec![math("a | b", false)],
                    vec![Inline::Emphasis {
                        inlines: vec![math("c", false)],
                    }],
                ],
                rows: Vec::new(),
            },
            MdBlock::Heading {
                level: 1,
                inlines: vec![math("h", false)],
            },
            paragraph(vec![
                text("Text "),
                math("e = mc^2", true),
                text(" "),
                strong(vec![math("f", false)]),
                text(" "),
                link("https://g.example", vec![math("g", false)]),
            ]),
        ];
        assert_eq!(parse(reply), expected);
        for len in [1, 5] {
            assert_eq!(stream(reply, len).blocks(), expected);
        }
    }

    /// The formulas of a block that their blanks would change stay text, and
    /// other blocks' are drawn: here, a backtick keeps a line from opening
    /// a fence, a `|` a line from heading a table, and a `]` a paragraph
    /// from defining a link.
    #[test]
    fn bracketed_math_keeps_the_blocks() {
        let cases = [
            ("```\\(`\\)", vec![text("```(`)")]),
            (
                "\\(a|b\\)|c\n|---|---|",
                vec![text("(a|b)|c"), Inline::SoftBreak, text("|---|---|")],
            ),
            ("[a \\[x]\\] b]: /d", vec![text("[a [x]] b]: /d")]),
        ];
        for (block, inlines) in cases {
            let reply = format!("\\(y\\)\n\n{block}");
            let expected =
                vec![paragraph(vec![math("y", false)]), paragraph(inlines)];
            assert_eq!(parse(&reply), expected, "{block}");
            // Ended, as a stream would close the last paragraph's backticks.
            let ended = format!("{reply}\n\n");
            assert_eq!(stream(&ended, 1).blocks(), expected, "{block}");
        }
    }

    /// `\(y\)`, then `count` blocks that their formulas' blanks change, and
    /// those blocks as they are in CommonMark.
    fn changed_blocks(count: usize) -> (String, Vec<MdBlock>) {
        let reply = iter::once("\\(y\\)")
            .chain(iter::repeat_n("```\\(`\\)", count))
            .collect::<Vec<_>>()
            .join("\n\n");
        (reply, vec![paragraph(vec![text("```(`)")]); count])
    }

    /// With `MAX_ROUNDS` blocks that blanks change, their formulas stay text
    /// and the others are drawn.
    #[test]
    fn bracketed_math_keeps_max_rounds_blocks() {
        let (reply, changed) = changed_blocks(bracket_math::MAX_ROUNDS);
        let mut expected = vec![paragraph(vec![math("y", false)])];
        expected.extend(changed);
        assert_eq!(parse(&reply), expected);
        assert_eq!(stream(&(reply + "\n\n"), 1).blocks(), expected);
    }

    /// With one more, no formula is drawn, and each block is the text it is
    /// in CommonMark. Streamed, each tail is within the bound, so the first
    /// block keeps its formula.
    #[test]
    fn bracketed_math_past_max_rounds_is_text() {
        let (reply, changed) = changed_blocks(bracket_math::MAX_ROUNDS + 1);
        let mut expected = vec![paragraph(vec![text("(y)")])];
        expected.extend(changed);
        assert_eq!(parse(&reply), expected);
        let streamed = stream(&reply, 1).blocks();
        assert_eq!(streamed[0], paragraph(vec![math("y", false)]));
    }

    /// A stream draws what its last paragraph, heading or table cell has open
    /// closed at its end, and leaves out a mark at the very end that opens
    /// nothing yet.
    #[test]
    fn streaming_closes_what_is_open() {
        let closes = [
            (
                "**They're ex-racers, not bl",
                "**They're ex-racers, not bl**",
            ),
            ("Source: `uploads/re", "Source: `uploads/re`"),
            ("~~struck so", "~~struck so~~"),
            ("_a *b", "_a *b*_"),
            ("**see `foo", "**see `foo`**"),
            ("`a ``b``", "`a ``b`` `"),
            ("**$5", "**$5**"),
            ("a\n\n**b\n", "a\n\n**b**"),
            ("> **quoted\n> ", "> **quoted**"),
            ("- item **one", "- item **one**"),
            ("# Heading **so", "# Heading **so**"),
            ("| a |\n|---|\n| **x", "| a |\n|---|\n| **x**"),
            // Strong opens inside a word, as it does in text with no spaces.
            ("foo**bar", "foo**bar**"),
            ("这是**重要", "这是**重要**"),
            // A link's address goes, and what is open before it closes
            // after it.
            ("see [the docs](https://exa", "see [the docs]()"),
            ("**see [docs](http", "**see [docs]()**"),
            ("x [a](b [c](d", "x [a](b [c]()"),
            // What opens nothing yet is left out.
            ("a lone *", "a lone"),
            ("and **", "and"),
            ("a `", "a"),
            ("a \\", "a"),
            ("**b** *", "**b**"),
            ("`a``", "`a`"),
        ];
        for (text, closed) in closes {
            let Closed {
                text: mut shown,
                left_out,
            } = close(text);
            if left_out {
                assert_eq!(shown.pop(), Some(LEFT_OUT), "{text:?}");
            }
            assert_eq!(shown, closed, "{text:?}");
            assert_eq!(stream(text, 1).blocks(), parse(closed), "{text:?}");
        }

        let code = |text: &str| Inline::Code {
            text: text.to_owned(),
        };
        let drawn = [
            ("**bold so far", vec![strong(vec![text("bold so far")])]),
            (
                "Source: `uploads/re",
                vec![text("Source: "), code("uploads/re")],
            ),
            ("see [the docs](https://exa", vec![text("see the docs")]),
            ("foo**bar", vec![text("foo"), strong(vec![text("bar")])]),
            ("这是**重要", vec![text("这是"), strong(vec![text("重要")])]),
        ];
        for (text, inlines) in drawn {
            assert_eq!(stream(text, 3).blocks(), vec![paragraph(inlines)]);
        }

        // What is closed or in code, a `$` or `\(` with no closer, and a
        // single `*` or a `_` inside a word, is as written.
        let unchanged = [
            "2*3 and snake_case",
            "foo*bar",
            "2*3 = 6",
            "foo_bar",
            "2 * 3",
            "~5 minutes",
            "costs $5 and $x + y",
            "so \\(x + y",
            "\\*not emphasis",
            "`a` and **b**",
            "**b\n\n",
            "```\ncode **x",
            "    code **x",
            "<div>\n**x",
            "| **x |\n|---|\n",
        ];
        for text in unchanged {
            assert_eq!(close(text).text, text);
            assert_eq!(stream(text, 1).blocks(), parse(text), "{text:?}");
        }
    }

    /// Closing a text changes no block: a line of only marks after its
    /// bullet or number is still a list item, where without them it would
    /// underline the paragraph above, making it a heading, or continue it.
    #[test]
    fn streaming_closes_within_the_blocks() {
        let list = |start: Option<u64>| MdBlock::List {
            start,
            items: vec![ListItem {
                checked: None,
                marker: None,
                blocks: Vec::new(),
            }],
        };
        let steps = paragraph(vec![text("Steps:")]);
        let replies = [
            ("Steps:\n- **", vec![steps.clone(), list(None)]),
            ("Steps:\n- `", vec![steps.clone(), list(None)]),
            ("Steps:\n1. **", vec![steps.clone(), list(Some(1))]),
            // The stream has kept the paragraph by then, as the item's two
            // lines are whole.
            ("Steps:\n- `\n_\n", vec![steps, list(None)]),
            (
                "Steps:\n=`",
                vec![paragraph(vec![
                    text("Steps:"),
                    Inline::SoftBreak,
                    text("="),
                ])],
            ),
            (
                "# `",
                vec![MdBlock::Heading {
                    level: 1,
                    inlines: Vec::new(),
                }],
            ),
            // The last backtick keeps its line from opening a code block.
            ("c ```a\n```b `", parse("c ```a\n```b `")),
            ("c ```a\n```[b](`d", parse("c ```a\n```[b](`d")),
            ("|a|b|\n|-|-|\n```|`", parse("|a|b|\n|-|-|\n```|`")),
            // After a bullet or number, such a line is closed as code.
            ("- ```a`", parse("- ```a```")),
            ("1. ```a`", parse("1. ```a```")),
            ("> - ```a`", parse("> - ```a```")),
            ("- - ```a`", parse("- - ```a```")),
            ("- [ ] ```a`", parse("- [ ] ```a```")),
            // What stands in for the marks is never drawn: after an amount,
            // in a table's last cell, after a line break or a link.
            ("$5 **", parse("$5")),
            ("Steps:\n- $5 `", parse("Steps:\n- $5")),
            ("|a|\n|-|\n|$5 `", parse("|a|\n|-|\n|$5")),
            ("a  \n**", parse("a")),
            ("a\\\n**", parse("a")),
            (
                "see https://example.com/_",
                parse("see https://example.com/"),
            ),
            ("see <https://a.test>_", parse("see <https://a.test>")),
            ("> a\n> `", parse("> a")),
            ("a\n\n**", parse("a")),
        ];
        for (reply, blocks) in replies {
            for len in 1..=reply.len() {
                let mut stream = stream(reply, len);
                assert_eq!(stream.blocks(), blocks, "{reply:?} {len}");
                stream.finish();
                assert_eq!(stream.blocks(), parse(reply), "{reply:?} {len}");
            }
        }

        // So under low bounds, below a line of a table that has no head.
        let reply = "# |a|b|\n|-|-|\n- `\n_\n";
        let bounds = Bounds {
            formulas: 2,
            table_cells: 3,
            blocks: 5,
        };
        let blocks = vec![
            MdBlock::Heading {
                level: 1,
                inlines: vec![text("|a|b|")],
            },
            paragraph(vec![text("|-|-|")]),
            list(None),
        ];
        for len in 1..=reply.len() {
            let mut stream = stream_within(reply, len, bounds);
            assert_eq!(stream.blocks(), blocks, "{len}");
            assert_eq!(parse_closed_within(reply, bounds), blocks);
            stream.finish();
            assert_eq!(stream.blocks(), parse_within(reply, bounds), "{len}");
        }
    }

    /// A formula is the text it is in CommonMark until its closer comes, then
    /// math, as one between `$` is: streamed a byte at a time, neither kind
    /// is math, then text again.
    #[test]
    fn streaming_bracketed_math() {
        let mut streamed = MarkdownStream::new();
        streamed.push("So \\[ x_1 +");
        let shown = |text_: &str| vec![paragraph(vec![text(text_)])];
        assert_eq!(streamed.blocks(), shown("So [ x_1 +"));
        streamed.push(" y_1 \\");
        assert_eq!(streamed.blocks(), shown("So [ x_1 + y_1"));
        streamed.push("]");
        let closed =
            vec![paragraph(vec![text("So "), math(" x_1 + y_1 ", true)])];
        assert_eq!(streamed.blocks(), closed);

        let replies = [
            "a \\(x_1 * y_1\\) b $5\n\nc \\[\\{z\\}\\] d\n",
            "a $x_1 * y_1$ b $5\n\nc $$\\{z\\}$$ d\n",
        ];
        for reply in replies {
            let mut streamed = MarkdownStream::new();
            let mut maths = 0;
            for (i, c) in reply.char_indices() {
                streamed.push(&reply[i..i + c.len_utf8()]);
                let mut blocks = streamed.blocks();
                assert_eq!(blocks, parse_closed(streamed.text()));
                let mut now = 0;
                let count = &mut |inline: &mut Inline| {
                    now += usize::from(matches!(inline, Inline::Math { .. }));
                };
                visit(&mut blocks, &mut |_: &mut MdBlock| (), count);
                assert!(now >= maths, "{reply:?}: a formula went at {i}");
                maths = now;
            }
            assert_eq!(maths, 2, "{reply:?}");
        }
    }

    /// `count` formulas, `$` and bracketed, inline and display, in turn.
    fn formulas_text(count: usize, sep: &str) -> String {
        let formulas = ["$x$", "$$y$$", "\\(z\\)", "\\[w\\]"];
        let formulas = formulas.iter().cycle().take(count).copied();
        formulas.collect::<Vec<_>>().join(sep)
    }

    /// A message draws the first `MAX_FORMULAS` formulas, `$` and bracketed
    /// alike, in its text's order.
    #[test]
    fn a_message_draws_max_formulas() {
        let reply = formulas_text(MAX_FORMULAS, " ");
        let blocks = parse(&reply);
        assert_eq!(formulas(&blocks), MAX_FORMULAS);
        let [MdBlock::Paragraph { inlines }] = blocks.as_slice() else {
            panic!("{blocks:?}");
        };
        assert_eq!(inlines.last(), Some(&math("w", true)));
        assert_eq!(stream(&reply, 7).blocks(), blocks);
    }

    /// Past `MAX_FORMULAS`, each formula is the text written, delimiters and
    /// all, as are those of a later block.
    #[test]
    fn a_formula_past_the_bound_is_text() {
        let reply = format!(
            "{}\n\nAnd $v$, \\(u\\), \\[t\\] and $$s$$.",
            formulas_text(MAX_FORMULAS + 1, " "),
        );
        let blocks = parse(&reply);
        assert_eq!(formulas(&blocks), MAX_FORMULAS);
        let [MdBlock::Paragraph { inlines }, later] = blocks.as_slice() else {
            panic!("{blocks:?}");
        };
        let drawn = inlines.len() - 1;
        assert_eq!(inlines[drawn - 1], math("w", true));
        assert_eq!(inlines[drawn], text(" $x$"));
        let written = "And $v$, \\(u\\), \\[t\\] and $$s$$.";
        assert_eq!(*later, paragraph(vec![text(written)]));
        assert_eq!(stream(&reply, 7).blocks(), blocks);
    }

    /// A text of 64 KB of formulas, in one paragraph or one to a paragraph,
    /// draws only the first `MAX_FORMULAS`, streamed too.
    #[test]
    fn a_text_of_formulas_draws_max_formulas() {
        for (sep, len) in [(" ", 997), ("\n\n", 61)] {
            let count = 64 * 1024 / (4 + sep.len());
            let reply = formulas_text(count, sep);
            let blocks = parse(&reply);
            assert_eq!(formulas(&blocks), MAX_FORMULAS, "{sep:?}");
            assert_eq!(stream(&reply, len).blocks(), blocks, "{sep:?}");
        }
    }

    /// Past `MAX_FORMULAS`, a formula in a table's cell is its text as
    /// written but for the cell's escaped pipes, which the cell shows as
    /// `|`, as it does in its other text and in a formula drawn.
    #[test]
    fn a_formula_past_the_bound_in_a_cell_shows_its_pipes() {
        let row = "|\\(a\\|b\\)|$c\\|d$|e\\|f|\n";
        let reply = format!(
            "{}\n\n{row}|-|-|-|\n{row}",
            formulas_text(MAX_FORMULAS - 2, " "),
        );
        let blocks = parse(&reply);
        let MdBlock::Table { head, rows, .. } = &blocks[1] else {
            panic!("{blocks:?}");
        };
        let drawn = [math("a|b", false), math("c|d", false), text("e|f")];
        assert_eq!(*head, drawn.map(|inline| vec![inline]));
        let written = [text("\\(a|b\\)"), text("$c|d$"), text("e|f")];
        assert_eq!(*rows, [written.map(|inline| vec![inline])]);
        assert_eq!(stream(&reply, 7).blocks(), blocks);
    }

    /// A table of `rows` rows, its head's included, by `columns` cells,
    /// each of two digits, but the first, which is `first`.
    fn table_text(rows: usize, columns: usize, first: &str) -> String {
        let row = |r: usize| {
            let cells = (0..columns).map(|c| match r * columns + c {
                0 => first.to_owned(),
                i => format!("{:02}", i % 100),
            });
            format!("|{}|\n", cells.collect::<Vec<_>>().join("|"))
        };
        let rule = format!("|{}\n", "---|".repeat(columns));
        let mut text = row(0) + &rule;
        text.extend((1..rows).map(row));
        text
    }

    /// A table of `MAX_TABLE_CELLS` is a table.
    #[test]
    fn a_table_draws_max_table_cells() {
        let (rows, columns) = (100, MAX_TABLE_CELLS / 100);
        let reply = table_text(rows, columns, "a");
        let blocks = parse(&reply);
        let [
            MdBlock::Table {
                head, rows: body, ..
            },
        ] = blocks.as_slice()
        else {
            panic!("{blocks:?}");
        };
        assert_eq!(head.len(), columns);
        assert_eq!(body.len(), rows - 1);
        assert!(body.iter().all(|row| row.len() == columns));
        assert_eq!(stream(&reply, 7).blocks(), blocks);
    }

    /// A table of more cells is a code block of its source, and its formulas
    /// count for nothing.
    #[test]
    fn a_table_past_the_bound_is_its_source() {
        // 2,001 cells.
        let table = table_text(87, 23, "$a$");
        assert_eq!(87 * 23, MAX_TABLE_CELLS + 1);
        let after = formulas_text(MAX_FORMULAS, " ");
        let reply = format!("Before.\n\n{table}\n{after}");
        let blocks = parse(&reply);
        assert_eq!(blocks.len(), 3, "{blocks:?}");
        assert_eq!(blocks[0], paragraph(vec![text("Before.")]));
        let source = MdBlock::Code {
            lang: None,
            text: table.clone(),
        };
        assert_eq!(blocks[1], source);
        assert_eq!(formulas(&blocks), MAX_FORMULAS);
        assert_eq!(stream(&reply, 7).blocks(), blocks);
    }

    /// A text of 64 KB that is one table, tall or wide, is a code block of
    /// its source, streamed too.
    #[test]
    fn a_text_of_a_table_is_its_source() {
        for (rows, columns) in [(1_000, 20), (20, 1_000)] {
            let reply = table_text(rows, columns, "a");
            assert!(reply.len() > 60_000, "{}", reply.len());
            let blocks = parse(&reply);
            let source = MdBlock::Code {
                lang: None,
                text: reply.clone(),
            };
            assert_eq!(blocks, vec![source], "{rows} by {columns}");
            let streamed = stream(&reply, 997).blocks();
            assert_eq!(streamed, blocks, "{rows} by {columns}");
        }
    }

    /// A message's tables draw `MAX_TABLE_CELLS` cells in all: of ten tables
    /// of that many, tall or wide, the first is a table and the rest are
    /// their source, streamed too.
    #[test]
    fn a_message_draws_max_table_cells() {
        for (rows, columns) in [(100, 20), (2, 1_000)] {
            let table = table_text(rows, columns, "a");
            let reply = [table.as_str(); 10].join("\n");
            let source = MdBlock::Code {
                lang: None,
                text: table.clone(),
            };
            let mut expected = parse(&table);
            expected.extend(iter::repeat_n(source, 9));
            let blocks = parse(&reply);
            assert_eq!(blocks, expected, "{rows} by {columns}");
            let streamed = stream(&reply, 997).blocks();
            assert_eq!(streamed, blocks, "{rows} by {columns}");
        }
    }

    /// A table whose cells would pass what is left of `MAX_TABLE_CELLS` is
    /// its source and draws none, so a smaller one after it may draw.
    #[test]
    fn a_table_past_what_is_left_is_its_source() {
        // 1,500, 600 and 400 cells.
        let tables = [75, 30, 20].map(|rows| table_text(rows, 20, "a"));
        let reply = tables.join("\n");
        let source = MdBlock::Code {
            lang: None,
            text: tables[1].clone(),
        };
        let drawn = |table: &str| parse(table).remove(0);
        let expected = vec![drawn(&tables[0]), source, drawn(&tables[2])];
        let blocks = parse(&reply);
        assert_eq!(blocks, expected);
        for len in [7, 61] {
            assert_eq!(stream(&reply, len).blocks(), blocks, "{len}");
        }
    }

    /// A table shown as its source references no note, so a note referenced
    /// only there is numbered as one never referenced.
    #[test]
    fn a_table_shown_as_its_source_references_no_note() {
        let table = table_text(87, 23, "a[^x]");
        let reply = format!("{table}\nb[^y]\n\n[^x]: X.\n\n[^y]: Y.\n");
        let note = |text_: &str| vec![paragraph(vec![text(text_)])];
        let expected = vec![
            MdBlock::Code {
                lang: None,
                text: table.clone(),
            },
            paragraph(vec![text("b"), reference(1, None)]),
            MdBlock::Footnotes {
                notes: vec![note("Y."), note("X.")],
            },
        ];
        let blocks = parse(&reply);
        assert_eq!(blocks, expected);
        assert_eq!(stream(&reply, 7).blocks(), blocks);
    }

    /// `text` parsed with no bound on its blocks.
    fn parse_unbounded(text: &str) -> Vec<MdBlock> {
        let bounds = Bounds {
            blocks: usize::MAX,
            ..Bounds::default()
        };
        parse_within(text, bounds)
    }

    /// Texts of `MAX_BLOCKS` blocks, each with the block that passes the
    /// bound: paragraphs, a list's items, tight or loose, a quote's
    /// paragraphs, a table's rows, and notes, the last of whose references
    /// is before the cut.
    fn texts_at_max_blocks() -> Vec<(String, &'static str)> {
        let n = MAX_BLOCKS;
        vec![
            ("p\n\n".repeat(n), "q"),
            ("- a\n".repeat(n), "- b\n"),
            ("- a\n\n".repeat(n), "- b\n"),
            // One quote, whose first paragraph counts with it.
            ("> a\n>\n".repeat(n) + "> ", "b"),
            ("|h|\n|-|\n".to_owned() + &"|r|\n".repeat(n - 1), "|s|\n"),
            (
                "a[^1] b[^2]\n\n".to_owned()
                    + &"p\n\n".repeat(n - 2)
                    + "[^1]: One.\n\n",
                "[^2]: Two.",
            ),
        ]
    }

    /// A message of `MAX_BLOCKS` blocks draws them all.
    #[test]
    fn a_message_draws_max_blocks() {
        for (reply, _) in texts_at_max_blocks() {
            let blocks = parse(&reply);
            assert_eq!(blocks, parse_unbounded(&reply), "{reply}");
            assert_eq!(stream(&reply, 7).blocks(), blocks, "{reply}");
        }
    }

    /// At the block that passes `MAX_BLOCKS`, a message ends what it has
    /// open, and the rest of its text is a code block, after any notes. A
    /// reference whose note is past the cut is the text written.
    #[test]
    fn a_message_past_max_blocks_is_its_source() {
        for (at, past) in texts_at_max_blocks() {
            let reply = at.clone() + past;
            let mut expected = parse(&at);
            expected.push(rest_block(past));
            let blocks = parse(&reply);
            assert_eq!(blocks, expected, "{reply}");
            assert_eq!(stream(&reply, 7).blocks(), blocks, "{reply}");
        }

        let (notes, past) = texts_at_max_blocks().pop().unwrap();
        let blocks = parse(&(notes + past));
        let MdBlock::Paragraph { inlines } = &blocks[0] else {
            panic!("{:?}", blocks[0]);
        };
        let written = vec![text("a"), reference(1, None), text(" b[^2]")];
        assert_eq!(*inlines, written);
    }

    /// No text past the cut changes what comes before it: a definition, a
    /// note, a DEL or a formula.
    #[test]
    fn the_text_past_the_cut_changes_nothing_before_it() {
        let at = "[a] costs $5 or $6.[^n]\n\n".to_owned()
            + &"p\n\n".repeat(MAX_BLOCKS - 1);
        let reply = at.clone() + "q";
        let expected = parse(&reply);
        let mores = [
            "\n\n[a]: https://a.example",
            "\n\n[^n]: A note.",
            "\n\n\u{7f}",
            "\n\n\\(x\\) $y$",
        ];
        for more in mores {
            let longer = reply.clone() + more;
            let blocks = parse(&longer);
            assert_eq!(blocks[..MAX_BLOCKS], expected[..MAX_BLOCKS], "{more}");
            assert_eq!(
                blocks[MAX_BLOCKS],
                rest_block(&longer[at.len()..]),
                "{more}"
            );
            assert_eq!(stream(&longer, 7).blocks(), blocks, "{more}");
        }
    }

    /// A text of 64 KB of blocks draws `MAX_BLOCKS`, and the rest is its
    /// source, streamed too.
    #[test]
    fn a_text_of_blocks_draws_max_blocks() {
        let units = ["p\n\n", "- a\n", "# a\n", "> a\n\n", "```\na\n```\n"];
        for unit in units {
            let reply = unit.repeat(64 * 1024 / unit.len());
            let blocks = parse(&reply);
            let at = unit.repeat(MAX_BLOCKS);
            let mut expected = parse(&at);
            expected.push(rest_block(&reply[at.len()..]));
            assert_eq!(blocks, expected, "{unit:?}");
            assert_eq!(stream(&reply, 61).blocks(), blocks, "{unit:?}");
        }
    }

    /// An amount keeps its `$` in code, a link, an image and a table.
    #[test]
    fn an_amount_keeps_its_dollar() {
        let reply = "\
`$5 and $10` [pay $5](https://x.test/?a=$5) ![$5 off](https://x.test/$5.png)

```$5 x
costs $5 or $10
```

| item | cost |
|---|---|
| $1,200 | $(300) |
";
        let expected = vec![
            paragraph(vec![
                Inline::Code {
                    text: "$5 and $10".to_owned(),
                },
                text(" "),
                Inline::Link {
                    url: "https://x.test/?a=$5".to_owned(),
                    inlines: vec![text("pay $5")],
                },
                text(" "),
                Inline::Link {
                    url: "https://x.test/$5.png".to_owned(),
                    inlines: vec![text("$5 off")],
                },
            ]),
            MdBlock::Code {
                lang: Some("$5".to_owned()),
                text: "costs $5 or $10\n".to_owned(),
            },
            MdBlock::Table {
                align: vec![Align::None, Align::None],
                head: vec![vec![text("item")], vec![text("cost")]],
                rows: vec![vec![vec![text("$1,200")], vec![text("$(300)")]]],
            },
        ];
        assert_eq!(parse(reply), expected);
    }

    /// A text that holds a DEL hides no amount, even in the blocks before
    /// the DEL when it streams in last.
    #[test]
    fn a_text_with_the_stand_in_hides_no_amount() {
        let reply = "\u{7f} **$5**, or **$6**";
        let expected = vec![paragraph(vec![
            text("\u{7f} "),
            strong(vec![math("5**, or **", false), text("6")]),
        ])];
        assert_eq!(parse(reply), expected);

        let reply = "**$5**, or **$6**\n\nb\n\nc\n\n\u{7f}\n";
        for len in [1, 3] {
            assert_eq!(stream(reply, len).blocks(), parse(reply));
        }
    }

    /// A streamed `$` whose digit is still to come may be math until it
    /// comes, and a reply streamed a byte at a time ends as it parses.
    #[test]
    fn streaming_an_amount() {
        let mut streamed = MarkdownStream::new();
        streamed.push("$a **$");
        assert_eq!(
            streamed.blocks(),
            vec![paragraph(vec![math("a **", false)])]
        );
        streamed.push("5**");
        let expected = paragraph(vec![text("$a "), strong(vec![text("$5")])]);
        assert_eq!(streamed.blocks(), vec![expected]);

        let reply = "The total is **$1,200**, or **$950**.\n\n\
                     | a | b |\n|---|---|\n| $5 | $(6) |\n\n`$7` and $8\n";
        assert_eq!(stream(reply, 1).blocks(), parse(reply));
    }

    /// Footnotes are numbered in the order first referenced, whatever their
    /// labels and wherever their notes are, and the notes gather at the end.
    #[test]
    fn footnotes_gather_at_the_end() {
        let reply = "\
[^unused]: Never referenced.

b[^b], then a[^A], b again[^b], and none[^none].

[^a]: <https://www.example.com/a/?utm=1>
[^b]: Notes, with [a link](https://b.example/) and [^a].
[^b]: A second note for b, which doesn't count.
";
        let a = "https://www.example.com/a/?utm=1";
        let expected = vec![
            paragraph(vec![
                text("b"),
                reference(1, None),
                text(", then a"),
                reference(2, Some(a)),
                text(", b again"),
                reference(1, None),
                text(", and none[^none]."),
            ]),
            MdBlock::Footnotes {
                notes: vec![
                    vec![paragraph(vec![
                        text("Notes, with "),
                        link("https://b.example/", vec![text("a link")]),
                        text(" and "),
                        reference(2, Some(a)),
                        text("."),
                    ])],
                    vec![paragraph(vec![link(a, vec![text("example.com/a")])])],
                    vec![paragraph(vec![text("Never referenced.")])],
                ],
            },
        ];
        assert_eq!(parse(reply), expected);
        for len in [1, 7] {
            assert_eq!(stream(reply, len).blocks(), expected);
        }
    }

    /// A note that is only a link keeps its title, or shows its URL's host
    /// and path, cut in the middle when long.
    #[test]
    fn a_note_that_is_a_link() {
        let reply = "\
x[^1] y[^2] z[^3]

[^1]: https://www.ipma.pt/en/oclima/normais.clima/1991-2020/lisboa/monthly-normals.html
[^2]: [Visitors by month](https://visitlisboa.com/en/visitors)
[^3]: https://example.com/page.
";
        let long = "https://www.ipma.pt/en/oclima/normais.clima/1991-2020/\
                    lisboa/monthly-normals.html";
        let titled = "https://visitlisboa.com/en/visitors";
        let expected = vec![
            paragraph(vec![
                text("x"),
                reference(1, Some(long)),
                text(" y"),
                reference(2, Some(titled)),
                text(" z"),
                reference(3, None),
            ]),
            MdBlock::Footnotes {
                notes: vec![
                    vec![paragraph(vec![link(
                        long,
                        vec![text("ipma.pt/…/monthly-normals.html")],
                    )])],
                    vec![paragraph(vec![link(
                        titled,
                        vec![text("Visitors by month")],
                    )])],
                    vec![paragraph(vec![
                        bare("https://example.com/page"),
                        text("."),
                    ])],
                ],
            },
        ];
        assert_eq!(parse(reply), expected);

        let cases = [
            ("https://www.example.com/", "example.com"),
            ("http://example.com/a/b?q=1#top", "example.com/a/b"),
            ("https://example.com/#/a/b/c", "example.com"),
            (
                "https://example.com/a-path-of-one-very-long-segment-indeed",
                "example.com/a-path-o…long-segment-indeed",
            ),
            (
                "https://a-very-very-long-host-name.example.com/b/c",
                "a-very-very-long-hos…ame.example.com/b/c",
            ),
            ("https://", "https://"),
        ];
        for (url, shown) in cases {
            assert_eq!(Footnotes::link_text(url), shown, "{url}");
            assert!(shown.chars().count() <= Footnotes::LINK_TEXT_MAX);
        }
    }

    /// A footnote makes no link but those a link may be, and its reference
    /// links only to its note's link.
    #[test]
    fn a_footnote_makes_no_new_link() {
        let reply = "\
a[^1] b[^2] c[^3] d[^4]

[^1]: javascript:alert(1)
[^2]: [click](javascript:alert(1))
[^3]: <javascript:alert(1)>
[^4]: <a href=\"https://x.example\">https://y.example</a>
";
        let expected = vec![
            paragraph(vec![
                text("a"),
                reference(1, None),
                text(" b"),
                reference(2, None),
                text(" c"),
                reference(3, None),
                text(" d"),
                reference(4, None),
            ]),
            MdBlock::Footnotes {
                notes: vec![
                    vec![paragraph(vec![text("javascript:alert(1)")])],
                    vec![paragraph(vec![text("click")])],
                    vec![paragraph(vec![text("javascript:alert(1)")])],
                    vec![paragraph(vec![text(
                        "<a href=\"https://x.example\">https://y.example</a>",
                    )])],
                ],
            },
        ];
        assert_eq!(parse(reply), expected);
    }

    /// A reference is the text written until its note begins, in a later
    /// piece, and then its number, without going back.
    #[test]
    fn streaming_a_footnote() {
        let url = "https://a.example/page";
        let mut streamed = MarkdownStream::new();
        streamed.push("Mild[^1] in March.\n\n[^1");
        let written = paragraph(vec![text("Mild[^1] in March.")]);
        assert_eq!(
            streamed.blocks(),
            vec![written.clone(), paragraph(vec![text("[^1")])]
        );
        streamed.push("]");
        assert_eq!(
            streamed.blocks(),
            vec![written, paragraph(vec![text("[^1]")])]
        );

        streamed.push(": https://a.example/pa");
        let numbered = |url: &str, shown: &str| {
            vec![
                paragraph(vec![
                    text("Mild"),
                    reference(1, Some(url)),
                    text(" in March."),
                ]),
                MdBlock::Footnotes {
                    notes: vec![vec![paragraph(vec![link(
                        url,
                        vec![text(shown)],
                    )])]],
                },
            ]
        };
        let partial = "https://a.example/pa";
        assert_eq!(streamed.blocks(), numbered(partial, "a.example/pa"));
        streamed.push("ge\n");
        assert_eq!(streamed.blocks(), numbered(url, "a.example/page"));
        assert_eq!(streamed.blocks(), parse(streamed.text()));
    }

    /// A bare `http` or `https` URL that begins a word is a link, less the
    /// punctuation after it, outside code and links.
    #[test]
    fn a_bare_url_is_a_link() {
        let reply = "\
See https://a.example/x. Or (https://b.example/y_(z)), \
*https://c.example/?a=1&b=2*, `https://d.example`, \
[https://e.example](https://f.example), xhttps://g.example, http://.

| https://h.example |
|---|
";
        let expected = vec![
            paragraph(vec![
                text("See "),
                bare("https://a.example/x"),
                text(". Or ("),
                bare("https://b.example/y_(z)"),
                text("), "),
                Inline::Emphasis {
                    inlines: vec![bare("https://c.example/?a=1&b=2")],
                },
                text(", "),
                Inline::Code {
                    text: "https://d.example".to_owned(),
                },
                text(", "),
                link("https://f.example", vec![text("https://e.example")]),
                text(", xhttps://g.example, http://."),
            ]),
            MdBlock::Table {
                align: vec![Align::None],
                head: vec![vec![bare("https://h.example")]],
                rows: Vec::new(),
            },
        ];
        assert_eq!(parse(reply), expected);
    }

    /// A bare URL begins a word, and its host a letter or digit. A `)` after
    /// it is in it only if it closes a `(` in it.
    #[test]
    fn a_bare_url_begins_a_word_and_closes_its_parentheses() {
        let many = ")".repeat(1_000);
        let after_many = format!("https://a.example{many}");
        let cases = [
            (
                "xhttps://a.example https://b.example",
                vec![text("xhttps://a.example "), bare("https://b.example")],
            ),
            (
                "(https://-a.example https://b.example",
                vec![text("(https://-a.example "), bare("https://b.example")],
            ),
            ("https://).", vec![text("https://).")]),
            (
                "https://a.example/xhttps://b.example (https://c.example",
                vec![
                    bare("https://a.example/xhttps://b.example"),
                    text(" ("),
                    bare("https://c.example"),
                ],
            ),
            (
                "https://a.example/f(x)",
                vec![bare("https://a.example/f(x)")],
            ),
            (
                "(see https://a.example/x)",
                vec![text("(see "), bare("https://a.example/x"), text(")")],
            ),
            (
                "https://a.example/((x)))",
                vec![bare("https://a.example/((x))"), text(")")],
            ),
            (
                "https://a.example/f(x))).",
                vec![bare("https://a.example/f(x)"), text(")).")],
            ),
            (
                "https://a.example/x).).",
                vec![bare("https://a.example/x"), text(").).")],
            ),
            (
                after_many.as_str(),
                vec![bare("https://a.example"), text(&many)],
            ),
        ];
        for (input, inlines) in cases {
            assert_eq!(parse(input), vec![paragraph(inlines)], "{input}");
        }
    }

    /// `url_len` reads a URL three times, to find its end and count its
    /// parentheses, and nothing of an `http` inside a word or of a URL whose
    /// host it refuses.
    #[test]
    fn bare_urls_cost_their_length() {
        let texts = [
            "xhttps://".repeat(5_000),
            "https://a".to_owned() + &")".repeat(5_000),
            "(https://-".repeat(4_500),
        ];
        for text in texts {
            let before = autolinks::READ.get();
            parse(&text);
            let read = autolinks::READ.get() - before;
            assert!(read <= 3 * text.len(), "{read} for {}", text.len());
        }
    }

    /// An `http` or `https` URL with userinfo or a `\` before its path,
    /// written, bare or a footnote's, is no link, as a browser opens a host
    /// other than the one it reads as. A bare one stays text whole.
    #[test]
    fn a_link_opens_the_host_it_reads_as() {
        let reply = "\
[a](https://bank.example@evil.example/pay) \
[b](HTTPS://bank.example:pw@evil.example) \
[c](http:bank.example@evil.example) [d](http:/bank.example@evil.example) \
[e](http:\\bank.example@evil.example) \
[f](https://evil.example\\\\.bank.example) \
[g](https://evil.example\\\\@bank.example) \
<https://bank.example@evil.example> https://bank.example&#64;evil.example \
https://bank.example@evil.example/pay(https://x.example) see[^1]

[^1]: https://bank.example@evil.example/invoice
";
        let expected = vec![
            paragraph(vec![
                text(
                    "a b c d e f g https://bank.example@evil.example \
                     https://bank.example@evil.example \
                     https://bank.example@evil.example/pay(https://x.example) \
                     see",
                ),
                reference(1, None),
            ]),
            MdBlock::Footnotes {
                notes: vec![vec![paragraph(vec![text(
                    "https://bank.example@evil.example/invoice",
                )])]],
            },
        ];
        assert_eq!(parse(reply), expected);
    }

    /// An `@` after the host, an empty host, a space or a control character
    /// other than a tab or line break opens no host but the one shown, if any,
    /// so each stays a link. A bare URL ends at a space.
    #[test]
    fn a_link_that_reads_as_its_host_stays() {
        let reply = "[a](https://evil.example?@bank.example) \
                     [b](https://evil.example#@bank.example) \
                     [c](http:///evil.example) [d](https://) \
                     [e](<https://evil.example .bank.example>) \
                     https://evil.example/@bank.example \
                     https://evil.example .bank.example \
                     https://evil.example\u{1}.bank.example";
        let expected = vec![paragraph(vec![
            link("https://evil.example?@bank.example", vec![text("a")]),
            text(" "),
            link("https://evil.example#@bank.example", vec![text("b")]),
            text(" "),
            link("http:///evil.example", vec![text("c")]),
            text(" "),
            link("https://", vec![text("d")]),
            text(" "),
            link("https://evil.example .bank.example", vec![text("e")]),
            text(" "),
            bare("https://evil.example/@bank.example"),
            text(" "),
            bare("https://evil.example"),
            text(" .bank.example "),
            bare("https://evil.example\u{1}.bank.example"),
        ])];
        assert_eq!(parse(reply), expected);
    }

    /// Browsers drop every tab and line break from a URL, so an `http` or
    /// `https` one with any is no link, written in `<>` or as an entity,
    /// before its host or in it. An ordinary URL, a `mailto` and one with an
    /// amount's `$`, which is DEL while `safe_url` reads it, still link.
    #[test]
    fn a_link_with_a_tab_or_line_break_is_text() {
        // `~` marks the tab or line break: before the slashes a browser
        // skips, among them, or in the host.
        let urls = [
            "https:~//bank.example@evil.example/",
            "https:/~/bank.example@evil.example/",
            "https://bank.example~.evil.example/",
        ];
        let mut replies = Vec::new();
        for url in urls {
            for entity in ["&#9;", "&#10;", "&#13;"] {
                let url = url.replace('~', entity);
                replies.push(format!("[a](<{url}>)"));
                replies.push(format!("[a]({url})"));
            }
            // CommonMark allows no line break in `<>`, and neither a tab nor
            // a line break outside it, so only a tab in `<>` is tried raw.
            replies.push(format!("[a](<{}>)", url.replace('~', "\t")));
        }
        let text_only = vec![paragraph(vec![text("a")])];
        let linked = replies
            .iter()
            .map(|reply| (reply, parse(reply)))
            .filter(|(_, blocks)| *blocks != text_only)
            .collect::<Vec<_>>();
        assert!(linked.is_empty(), "{linked:#?}");

        let reply = "[a](https://bank.example/) [b](mailto:help@bank.example) \
                     [c](https://bank.example/pay?total=$5)";
        let expected = vec![paragraph(vec![
            link("https://bank.example/", vec![text("a")]),
            text(" "),
            link("mailto:help@bank.example", vec![text("b")]),
            text(" "),
            link("https://bank.example/pay?total=$5", vec![text("c")]),
        ])];
        assert_eq!(parse(reply), expected);
    }

    #[test]
    fn deep_nesting_is_flattened() {
        let quotes = ">".repeat(10_000) + " deep";
        let lists = (0..300).map(|i| format!("{}- {i}\n", "  ".repeat(i)));
        let lists = lists.collect::<String>();
        let spans = "*_".repeat(5_000) + "x" + &"_*".repeat(5_000);
        let links = "[".repeat(5_000) + "x" + &"](https://a)".repeat(5_000);
        for input in [quotes, lists, spans, links] {
            let blocks = parse(&input);
            let (blocks_depth, inlines_depth) = depth(&blocks);
            assert!(blocks_depth <= MAX_BLOCK_DEPTH, "{blocks_depth}");
            assert!(inlines_depth <= MAX_INLINE_DEPTH, "{inlines_depth}");
            // The text survives the flattening, and JSON takes it.
            let json = serde_json::to_string(&blocks).unwrap();
            let back = serde_json::from_str::<Vec<MdBlock>>(&json).unwrap();
            assert_eq!(back, blocks);
        }
        let blocks = parse(&(">".repeat(100) + " deep"));
        let json = serde_json::to_string(&blocks).unwrap();
        assert!(json.contains("deep"));
    }

    /// What nests past the limits goes to the deepest container kept, and a
    /// task marker to the deepest item kept.
    #[test]
    fn deep_nesting_flattens_into_the_deepest_kept() {
        fn wrap<T>(inner: T, times: usize, layer: impl Fn(T) -> T) -> T {
            (0..times).fold(inner, |inner, _| layer(inner))
        }

        let quotes = ">".repeat(MAX_BLOCK_DEPTH + 2) + " x";
        let quote = |blocks| vec![MdBlock::Quote { blocks }];
        let x = vec![paragraph(vec![text("x")])];
        assert_eq!(parse(&quotes), wrap(x.clone(), MAX_BLOCK_DEPTH, quote));

        let lists = "- ".repeat(MAX_BLOCK_DEPTH + 2) + "[x] x";
        let list = |checked, blocks| {
            let marker = None;
            let items = vec![ListItem {
                checked,
                marker,
                blocks,
            }];
            vec![MdBlock::List { start: None, items }]
        };
        let expected =
            wrap(list(Some(true), x), MAX_BLOCK_DEPTH - 1, |blocks| {
                list(None, blocks)
            });
        assert_eq!(parse(&lists), expected);

        let stars = "**".repeat(MAX_INLINE_DEPTH + 2);
        let spans = format!("{stars}x{stars}");
        let expected = wrap(vec![text("x")], MAX_INLINE_DEPTH, |inlines| {
            vec![strong(inlines)]
        });
        assert_eq!(parse(&spans), vec![paragraph(expected)]);

        // An image in another keeps only its text.
        let depth = MAX_INLINE_DEPTH + 2;
        let images = "![".repeat(depth) + "x" + &"](https://a)".repeat(depth);
        let expected = link("https://a", vec![text("x")]);
        assert_eq!(parse(&images), vec![paragraph(vec![expected])]);
    }

    /// Past the limits the Builder's stack stops growing: nesting a thousand
    /// deep takes no more frames than nesting just past them.
    #[test]
    fn deep_nesting_keeps_the_stack_short() {
        let nested = |depth: usize| {
            let images =
                "![".repeat(depth) + "x" + &"](https://a)".repeat(depth);
            [
                ">".repeat(depth) + " x",
                "- ".repeat(depth) + "x",
                "**".repeat(depth) + "x" + &"**".repeat(depth),
                ">".repeat(depth) + " " + &images,
                images,
            ]
        };
        let past = MAX_BLOCK_DEPTH.max(MAX_INLINE_DEPTH) + 1;
        let longest = |text: &str| {
            Parsed::new(text, Bounds::default(), Counts::default())
                .longest_stack
        };
        for (deep, shallow) in iter::zip(nested(1_000), nested(past)) {
            assert_eq!(longest(&deep), longest(&shallow), "{shallow}");
        }
    }

    /// Texts made to cost a parser the most, the last ones by opening many
    /// marks that a stream closes at their end.
    fn hostile_texts() -> Vec<String> {
        vec![
            "`".repeat(20_000),
            "```\n".to_owned() + &"code\n".repeat(10_000),
            "|".repeat(5_000) + "\n" + &"|-".repeat(2_500) + "\n",
            "a\\".repeat(10_000),
            "$".repeat(10_000) + "x",
            "<".repeat(10_000),
            "* ".repeat(10_000),
            "1. ".repeat(5_000),
            "\u{0}\u{fffd}\r\n\r".repeat(5_000),
            "\\(".repeat(10_000) + "\\)",
            "\\[a\n".repeat(5_000) + "\\]",
            "> \\(".repeat(5_000) + "\\)",
            "*a ".repeat(5_000),
            "_a **b ~~c ".repeat(2_000),
            "[".repeat(10_000) + "](x",
            "[a](".repeat(5_000),
            "`a ``b ".repeat(5_000) + "*c",
        ]
    }

    #[test]
    fn adversarial_input_parses() {
        for input in hostile_texts() {
            let blocks = parse_closed(&input);
            assert_eq!(stream(&input, 997).blocks(), blocks);
        }
    }

    /// Each push parses its tail, then at most the tail closed, whose
    /// closers are at most one more than the tail's bytes: about three tails
    /// in all, whatever the text. Finishing parses the tail. Run with
    /// `--nocapture` for the times.
    #[test]
    fn a_push_costs_about_its_tail() {
        for text in hostile_texts() {
            let start = Instant::now();
            parse(&text);
            let whole = start.elapsed();

            let mut stream = MarkdownStream::new();
            let mut slowest = Duration::ZERO;
            let start = Instant::now();
            for piece in in_pieces(&text, 997) {
                let tail = stream.text.len() + piece.len() - stream.tail;
                let parsed_len = stream.parsed_len;
                let pushed = Instant::now();
                stream.push(piece);
                slowest = slowest.max(pushed.elapsed());
                let parsed = stream.parsed_len - parsed_len;
                assert!(parsed <= 3 * tail + 1, "{parsed} > 3 * {tail} + 1");
            }
            let streaming = start.elapsed();

            // Finishing parses the tail once more.
            let tail = stream.text.len() - stream.tail;
            let parsed_len = stream.parsed_len;
            stream.finish();
            let parsed = stream.parsed_len - parsed_len;
            assert!(parsed <= tail, "{parsed} > {tail}");
            let head = text.chars().take(12).collect::<String>();
            let len = text.len();
            eprintln!(
                "{head:?}: {len} bytes, parse {whole:?}, stream {streaming:?}, \
                 slowest push {slowest:?}"
            );
        }
    }

    #[test]
    fn streaming_reparses_only_the_tail() {
        let paragraph = "Some text with *emphasis* and a [link](https://a).";
        let reply = (0..2_000)
            .map(|i| format!("{paragraph} {i}\n\n- item\n- item\n\n"))
            .collect::<String>();
        let stream = stream(&reply, 3);
        assert_eq!(stream.blocks(), parse(&reply));
        // Each piece reparses about one block, not the whole reply.
        let pieces = reply.len() / 3;
        assert!(stream.parsed_len < pieces * 100, "{}", stream.parsed_len);
    }

    /// Once its cut can't move, a stream parses no more of its text, though
    /// a definition has it parse the rest whole.
    #[test]
    fn streaming_past_a_settled_cut_parses_nothing() {
        for first in ["", "[a]: https://a\n\n"] {
            // The cut is at a paragraph, so it settles once the next starts.
            let reply = first.to_owned() + &"a\n\n".repeat(MAX_BLOCKS + 2);
            let mut stream = stream(&reply, 3);
            let parsed_len = stream.parsed_len;
            let more = "b\n\n".repeat(100);
            stream.push(&more);
            assert_eq!(stream.parsed_len, parsed_len, "{first}");
            assert_eq!(stream.blocks(), parse(&(reply + &more)), "{first}");
        }
    }

    /// The text before a cut is parsed as if it ended there, so a cut can
    /// undo the start of the block it falls in. Here the list item's last
    /// line underlines its text, making it a heading, the block past the
    /// bound, after a stream has kept the paragraph above the list. Cut at
    /// the heading, `1. ` is no item but that paragraph's last line,
    /// streamed too.
    #[test]
    fn streaming_a_cut_that_changes_the_block_before_it() {
        let reply = "# |a|b|\n|-|-|\n# |a|b|\n|-|-|\n1. **- - \n    `\n\t- ";
        let bounds = Bounds {
            formulas: 2,
            table_cells: 3,
            blocks: 5,
        };
        let heading = MdBlock::Heading {
            level: 1,
            inlines: vec![text("|a|b|")],
        };
        let blocks = vec![
            heading.clone(),
            paragraph(vec![text("|-|-|")]),
            heading,
            paragraph(vec![text("|-|-|"), Inline::SoftBreak, text("1.")]),
            rest_block("**- - \n    `\n\t- "),
        ];
        assert_eq!(parse_within(reply, bounds), blocks);
        for len in 1..=reply.len() {
            let stream = stream_within(reply, len, bounds);
            assert_eq!(stream.blocks(), blocks, "{len}");
        }

        // So at `MAX_BLOCKS`, where the push that cuts parses the text from
        // its start, and each other push about its tail.
        let at = "p\n\n".repeat(MAX_BLOCKS - 2);
        let reply = at.clone() + "q\n1. a\n   b\n   -\n";
        let mut blocks = parse(&at);
        blocks.push(paragraph(vec![text("q"), Inline::SoftBreak, text("1.")]));
        blocks.push(rest_block("a\n   b\n   -\n"));
        assert_eq!(parse(&reply), blocks);
        let mut stream = MarkdownStream::new();
        let mut from_start = 0;
        for piece in in_pieces(&reply, 1) {
            let tail = stream.text.len() + piece.len() - stream.tail;
            let parsed_len = stream.parsed_len;
            stream.push(piece);
            let parsed = stream.parsed_len - parsed_len;
            if parsed > 3 * tail + 1 {
                let len = stream.text.len();
                assert!(parsed <= tail + len, "{parsed} > {tail} + {len}");
                from_start += 1;
            }
        }
        assert_eq!(stream.blocks(), blocks);
        assert_eq!(from_start, 1);
    }

    /// A block's start can't move once its line and the next are whole, but
    /// the lines up to a paragraph's or heading's end can change whether it
    /// counts. Here the last line of a task list item, and of a note, which
    /// a stream parses whole, underlines its text for a moment, making it a
    /// heading past the bound, and a paragraph past the bound becomes a link
    /// reference definition. Each reply ends within the bound.
    #[test]
    fn streaming_a_cut_that_a_later_line_moves() {
        let bounds = Bounds {
            formulas: 2,
            table_cells: 3,
            blocks: 1,
        };
        for reply in [
            "- [ ] a\n  b\n  -c",
            "[^a]: a\n    b\n    -c\n",
            "p\n\n[a\nb\nc]: https://a\n",
        ] {
            let blocks = parse(reply);
            assert_eq!(parse_within(reply, bounds), blocks, "{reply:?}");
            for len in 1..=reply.len() {
                let stream = stream_within(reply, len, bounds);
                assert_eq!(stream.blocks(), blocks, "{reply:?} {len}");
            }
        }
    }

    /// A long reply, about 500 KB of every kind of block, parses in good
    /// time whole, and streamed in 20-byte pieces. The bounds are loose, so
    /// that a debug build on a machine loaded many times over passes; but a
    /// stream that read the whole text again at each piece, about 6 GB in
    /// all, takes minutes even on an idle one.
    #[test]
    fn parses_a_long_reply_in_good_time() {
        let reply = (0..2_500)
            .map(|i| {
                format!(
                    "## Part {i}\n\nSome **bold** text with `code`, a \
                     [link](https://example.com) and *more* words.\n\n\
                     - one\n- two, with ~~less~~\n\n\
                     ```rust\nfn part() -> u32 {{ {i} }}\n```\n\n\
                     | a | b |\n|---|---|\n| {i} | {i} |\n\n> Quoted.\n\n"
                )
            })
            .collect::<String>();

        let start = Instant::now();
        let blocks = parse(&reply);
        let whole = start.elapsed();
        let start = Instant::now();
        let streamed = stream(&reply, 20);
        let streaming = start.elapsed();

        assert_eq!(streamed.blocks(), blocks);
        assert!(whole < Duration::from_secs(10), "{whole:?}");
        assert!(streaming < Duration::from_secs(60), "{streaming:?}");
    }

    #[test]
    fn a_reference_definition_reparses_whole() {
        let reply = "[a] and [b]\n\n- x\n\n[a]: https://a\n\nmore [a]\n";
        for len in [1, 2, 5, 100] {
            let stream = stream(reply, len);
            assert!(stream.whole);
            assert_eq!(stream.blocks(), parse(reply));
        }
    }

    fn em(inlines: Vec<Inline>) -> Inline {
        Inline::Emphasis { inlines }
    }

    /// The inlines of `typed`, a person's message with no quote or list.
    fn inlines_of(typed: &str) -> Vec<Inline> {
        match parse_message(typed).as_slice() {
            [MdBlock::Paragraph { inlines }] => inlines.clone(),
            blocks => panic!("{blocks:?} for {typed:?}"),
        }
    }

    /// The text of a person's message's `blocks`, without the marks of their
    /// quotes, lists and spans.
    fn unmarked_blocks(blocks: &[MdBlock]) -> String {
        let text = |block: &MdBlock| match block {
            MdBlock::Paragraph { inlines } => unmarked(inlines),
            MdBlock::Quote { blocks } => unmarked_blocks(blocks),
            MdBlock::List { items, .. } => {
                let text = |item: &ListItem| unmarked_blocks(&item.blocks);
                items.iter().map(text).collect::<Vec<_>>().join("\n")
            }
            other => panic!("{other:?} in a person's message"),
        };
        blocks.iter().map(text).collect::<Vec<_>>().join("\n")
    }

    /// `inlines`' text, without the marks of their spans.
    fn unmarked(inlines: &[Inline]) -> String {
        let text = |inline: &Inline| match inline {
            Inline::Text { text } => text.clone(),
            Inline::Emphasis { inlines } | Inline::Strong { inlines } =>
                unmarked(inlines),
            other => panic!("{other:?} in a person's message"),
        };
        inlines.iter().map(text).collect()
    }

    /// A person's message is its emphasis, without its marks, and the rest
    /// as typed: line breaks, code, links and other Markdown among it.
    #[test]
    fn emphasis_of_a_message() {
        assert_eq!(inlines_of(""), []);
        assert_eq!(inlines_of("Plan a trip"), [text("Plan a trip")]);
        assert_eq!(
            inlines_of("Plan **three *quiet*\ndays** in `*Lisbon*`"),
            [
                text("Plan "),
                strong(vec![
                    text("three "),
                    em(vec![text("quiet")]),
                    text("\ndays"),
                ]),
                text(" in `*Lisbon*`"),
            ]
        );
        assert_eq!(
            inlines_of("***both***\n\n_a_"),
            [
                em(vec![strong(vec![text("both")])]),
                text("\n\n"),
                em(vec![text("a")])
            ]
        );
        assert_eq!(
            inlines_of("# [*a*](https://a.example)\n-b"),
            [
                text("# ["),
                em(vec![text("a")]),
                text("](https://a.example)\n-b"),
            ]
        );
    }

    /// Past `MAX_INLINE_DEPTH` spans in one another, a span and those
    /// inside it are their text as typed.
    #[test]
    fn emphasis_too_deep_typed() {
        // `*1 **2 *3 … 3* 2** 1*`, a span deeper than the most.
        let deepest = MAX_INLINE_DEPTH + 1;
        let mark = |n: usize| if n % 2 == 1 { "*" } else { "**" };
        let opens = (1..=deepest).map(|n| format!("{}{n} ", mark(n)));
        let closes = (1..=deepest).rev().map(|n| format!("{n}{}", mark(n)));
        let typed =
            opens.collect::<String>() + &closes.collect::<Vec<_>>().join(" ");

        // Into each span, to the deepest one drawn.
        let mut inlines = inlines_of(&typed);
        let mut depth = 0;
        while let Some(
            Inline::Emphasis { inlines: inner }
            | Inline::Strong { inlines: inner },
        ) = inlines.iter().find(|i| !matches!(i, Inline::Text { .. }))
        {
            inlines = inner.clone();
            depth += 1;
        }
        assert_eq!(depth, MAX_INLINE_DEPTH);
        let (last, mark) = (MAX_INLINE_DEPTH, mark(deepest));
        let typed = format!("{last} {mark}{deepest} {deepest}{mark} {last}");
        assert_eq!(inlines, [text(&typed)]);
    }

    /// A person's quotes are blocks without their markers, nested as typed,
    /// and each line break is in one paragraph's text or between two blocks.
    #[test]
    fn quotes_of_a_message() {
        let paragraph = |inlines: Vec<Inline>| MdBlock::Paragraph { inlines };
        let line = |line: &str| paragraph(vec![text(line)]);
        let quote = |blocks: Vec<MdBlock>| MdBlock::Quote { blocks };

        assert_eq!(parse_message("> a"), [quote(vec![line("a")])]);
        assert_eq!(
            parse_message("a\n> b\nlazy\n> > c\n\nd"),
            [
                line("a"),
                quote(vec![line("b\nlazy"), quote(vec![line("c")])]),
                line("\nd"),
            ]
        );
        // One blank line between, then two, then one at the end.
        assert_eq!(
            parse_message("> a\n\n> b\n\n\n> c\n"),
            [
                quote(vec![line("a")]),
                paragraph(vec![]),
                quote(vec![line("b")]),
                line("\n"),
                quote(vec![line("c")]),
                paragraph(vec![]),
            ]
        );
        // Emphasis goes on past a line's markers, and marks may be its own.
        assert_eq!(
            parse_message("> **a\n> b** *c*\n>:("),
            [quote(vec![paragraph(vec![
                strong(vec![text("a\nb")]),
                text(" "),
                em(vec![text("c")]),
                text("\n:("),
            ])])]
        );
        assert_eq!(parse_message(">:("), [line(">:(")]);
        assert_eq!(parse_message(""), [paragraph(vec![])]);
    }

    /// A person's lists are blocks without their bullets, each numbered item
    /// with its number as typed, and each line break is in one paragraph's
    /// text, or between two blocks or two items.
    #[test]
    fn lists_of_a_message() {
        let paragraph = |inlines: Vec<Inline>| MdBlock::Paragraph { inlines };
        let line = |line: &str| paragraph(vec![text(line)]);
        let item = |marker: Option<&str>, blocks: Vec<MdBlock>| ListItem {
            checked: None,
            marker: marker.map(str::to_owned),
            blocks,
        };
        let list = |start: Option<u64>, items: Vec<ListItem>| MdBlock::List {
            start,
            items,
        };

        assert_eq!(
            parse_message("a\n- **b**\n  c\n- d\n\ne"),
            [
                line("a"),
                list(
                    None,
                    vec![
                        item(
                            None,
                            vec![paragraph(vec![
                                strong(vec![text("b")]),
                                text("\nc"),
                            ])]
                        ),
                        item(None, vec![line("d")]),
                    ]
                ),
                line("\ne"),
            ]
        );
        // Numbers stay as typed, and blank lines are the item's above them.
        assert_eq!(
            parse_message("5) a\n\n5) b\n03) c"),
            [list(
                Some(5),
                vec![
                    item(Some("5)"), vec![line("a\n")]),
                    item(Some("5)"), vec![line("b")]),
                    item(Some("03)"), vec![line("c")]),
                ]
            )]
        );
        // Quotes and lists in one another, and an item with nothing in it.
        let quote = MdBlock::Quote {
            blocks: vec![list(None, vec![item(None, vec![line("b")])])],
        };
        assert_eq!(
            parse_message("1. a\n   > - b\n2."),
            [list(
                Some(1),
                vec![
                    item(Some("1."), vec![line("a"), quote]),
                    item(Some("2."), vec![paragraph(vec![])]),
                ]
            )]
        );
        // One list right after another.
        assert_eq!(
            parse_message("- a\n* [ ] b"),
            [
                list(None, vec![item(None, vec![line("a")])]),
                list(None, vec![item(None, vec![line("[ ] b")])]),
            ]
        );
    }

    /// Pieces of markdown that interact across lines and blocks.
    fn piece() -> impl Strategy<Value = &'static str> {
        prop::sample::select(vec![
            "a",
            "b c",
            " ",
            "\n",
            "\n\n",
            "\r\n",
            "- ",
            "* ",
            "1. ",
            "01. ",
            "2) ",
            "10. ",
            "> ",
            "# ",
            "## ",
            "```",
            "~~~",
            "    ",
            "  ",
            "`",
            "*",
            "_",
            "**",
            "~~",
            "$",
            "$$",
            "\\(",
            "\\)",
            "\\[",
            "\\]",
            "0",
            "42",
            "(",
            "-",
            ".",
            "[x]",
            "[x]: https://x\n",
            "(https://y)",
            "(~/y/)",
            "https://z.test/(p",
            "[^a]",
            "[^A]: ",
            "[^b]:",
            "![",
            "](",
            ")",
            "|",
            "|---|",
            "|a|b|\n|-|-|\n",
            ":-:",
            "---",
            "===",
            "<div>",
            "</div>",
            "\\",
            "- [ ] ",
            "&amp;",
            "é",
            "\t",
        ])
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2_000))]

        /// A person's message, too short to nest spans past the most,
        /// parses to its text without the marks the core finds, in text
        /// that is never empty or beside more.
        #[test]
        fn message_parsed_without_its_marks(
            pieces in prop::collection::vec(piece(), 0..12),
        ) {
            let typed = pieces.concat();
            let blocks = parse_message(&typed);

            // Its lines, without the markers and emphasis the core finds.
            let lines = message_lines(&typed);
            let mut unmarked = typed.clone();
            let marks = text::emphasis_spans(&typed).into_iter().flat_map(|s| {
                let Range { start, end } = s.range;
                [start..start + s.marks(), end - s.marks()..end]
            });
            let markers = lines.iter().map(|line| {
                line.range.start..line.range.start + line.markers()
            });
            let mut dropped = marks.chain(markers).collect::<Vec<_>>();
            dropped.sort_by_key(|range| range.start);
            for range in dropped.into_iter().rev() {
                unmarked.replace_range(range, "");
            }
            // The line break between two blocks is in neither.
            let unix = |text: String| text.replace("\r\n", "\n");
            prop_assert_eq!(unix(unmarked_blocks(&blocks)), unix(unmarked));

            fn tidy(inlines: &[Inline]) -> bool {
                let empty = |inline: &Inline| match inline {
                    Inline::Text { text } => text.is_empty(),
                    Inline::Emphasis { inlines } | Inline::Strong { inlines } =>
                        !tidy(inlines),
                    _ => false,
                };
                let texts = |pair: &[Inline]| {
                    matches!(pair, [Inline::Text { .. }, Inline::Text { .. }])
                };
                !inlines.iter().any(empty) && !inlines.windows(2).any(texts)
            }
            fn tidy_blocks(blocks: &[MdBlock]) -> bool {
                blocks.iter().all(|block| match block {
                    MdBlock::Paragraph { inlines } => tidy(inlines),
                    MdBlock::Quote { blocks } =>
                        !blocks.is_empty() && tidy_blocks(blocks),
                    MdBlock::List { items, .. } =>
                        !items.is_empty()
                            && items.iter().all(|item| {
                                !item.blocks.is_empty()
                                    && tidy_blocks(&item.blocks)
                            }),
                    _ => false,
                })
            }
            prop_assert!(tidy_blocks(&blocks), "{blocks:?}");
        }

        /// Closing a text at its end changes none of its blocks.
        #[test]
        fn closing_keeps_the_blocks(
            pieces in prop::collection::vec(piece(), 0..60),
        ) {
            let text = pieces.concat();
            prop_assert!(same_blocks(&parse_closed(&text), &parse(&text)));
        }

        /// What stands in for the marks left out is never drawn: no piece
        /// has a comma, so nothing drawn does.
        #[test]
        fn closing_draws_no_stand_in(
            pieces in prop::collection::vec(piece(), 0..60),
        ) {
            let text = pieces.concat();
            prop_assert!(!text.contains(LEFT_OUT));
            let low = Bounds {
                formulas: 2,
                table_cells: 3,
                blocks: 5,
            };
            for bounds in [Bounds::default(), low] {
                let blocks = parse_closed_within(&text, bounds);
                let shown = shown(&blocks);
                prop_assert!(!shown.contains(LEFT_OUT), "{blocks:?}");
            }
        }

        /// However it is cut, a streamed text parses as it does whole,
        /// closed at its end, and once finished, as written.
        #[test]
        fn streaming_equals_parsing(
            pieces in prop::collection::vec(piece(), 0..60),
            len in 1usize..12,
        ) {
            let text = pieces.concat();
            let mut stream = stream(&text, len);
            prop_assert_eq!(stream.blocks(), parse_closed(&text));
            stream.finish();
            prop_assert_eq!(stream.blocks(), parse(&text));
        }

        /// So it does past bounds low enough for a few pieces to pass.
        #[test]
        fn streaming_past_the_bounds_equals_parsing(
            pieces in prop::collection::vec(piece(), 0..60),
            len in 1usize..12,
        ) {
            let text = pieces.concat();
            let bounds = Bounds {
                formulas: 2,
                table_cells: 3,
                blocks: 5,
            };
            let mut stream = stream_within(&text, len, bounds);
            prop_assert_eq!(
                stream.blocks(),
                parse_closed_within(&text, bounds),
            );
            stream.finish();
            prop_assert_eq!(stream.blocks(), parse_within(&text, bounds));
        }

        /// A stream parses its pieces only as a render asks, so however few
        /// of them render, each render shows what a stream that renders
        /// every piece does, within the bounds and past them.
        #[test]
        fn streaming_with_renders_skipped_equals_parsing(
            pieces in prop::collection::vec((piece(), any::<bool>()), 0..60),
        ) {
            let low = Bounds {
                formulas: 2,
                table_cells: 3,
                blocks: 5,
            };
            for bounds in [Bounds::default(), low] {
                let mut stream = MarkdownStream {
                    bounds,
                    ..MarkdownStream::new()
                };
                let mut text = String::new();
                for (piece, renders) in &pieces {
                    stream.append(piece);
                    text.push_str(piece);
                    if *renders {
                        stream.settle();
                        prop_assert_eq!(
                            stream.blocks(),
                            parse_closed_within(&text, bounds),
                        );
                    }
                }
                stream.finish();
                prop_assert_eq!(stream.blocks(), parse_within(&text, bounds));
            }
        }
    }
}
