//! Markdown, parsed in the core so that both UIs render the same tree.
//!
//! [`parse`] reads CommonMark, with GitHub's tables, strikethrough, task
//! lists, footnotes and bare links, and `$` math, into [`MdBlock`]s of
//! [`Inline`]s. A `$` that begins an amount, as in `$5`, is text, not math.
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
//! - An image becomes a link to it, labelled with its alt text, so that no
//!   message makes a UI load anything; and no link is inside another, so an
//!   image inside a link is only its alt text.
//! - Nesting stops at [`MAX_BLOCK_DEPTH`] quotes and lists, and at
//!   [`MAX_INLINE_DEPTH`] spans; deeper ones are flattened into their parent.
//!
//! [`MarkdownStream`] parses a message as it streams in, reparsing only its
//! unfinished tail.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

use pulldown_cmark::{
    Alignment, CodeBlockKind, Event, HeadingLevel, LinkType, Options, Parser,
    Tag,
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// The most quotes and lists nested in one another.
pub const MAX_BLOCK_DEPTH: usize = 10;
/// The most emphasis, strong, strikethrough and link spans nested in one
/// another.
pub const MAX_INLINE_DEPTH: usize = 10;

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
    /// TeX, between `$` (inline) or `$$` (`display`).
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
    Parsed::new(text).blocks
}

/// A message's markdown as it streams in. A top-level block can't change once
/// the next one has started and its first two lines are whole, so each
/// [`push`](Self::push) reparses the text from the line where the last such
/// block starts.
///
/// A link reference or footnote definition can change any earlier block, and
/// so can a DEL character, which turns off `amounts::hide` for the whole text.
/// So a text with any of them is reparsed whole each time.
#[derive(Clone, Debug, Default)]
pub struct MarkdownStream {
    text: String,
    /// The blocks before `tail`.
    done: Vec<MdBlock>,
    /// Where the unfinished tail starts: the start of a line.
    tail: usize,
    tail_blocks: Vec<MdBlock>,
    /// Whether the text has a definition or a DEL.
    whole: bool,
    /// How many bytes all parses so far have read.
    #[cfg(test)]
    parsed_len: usize,
}

impl MarkdownStream {
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends `delta` to the text.
    pub fn push(&mut self, delta: &str) {
        self.text.push_str(delta);
        self.reparse();
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text's blocks, equal to [`parse`]'s.
    pub fn blocks(&self) -> Vec<MdBlock> {
        self.done.iter().chain(&self.tail_blocks).cloned().collect()
    }

    fn reparse(&mut self) {
        let tail = &self.text[self.tail..];
        #[cfg(test)]
        {
            self.parsed_len += tail.len();
        }
        let Parsed {
            mut blocks,
            starts,
            has_definitions,
        } = Parsed::new(tail);

        if self.whole {
            self.tail_blocks = blocks;
            return;
        }
        if has_definitions || tail.contains(amounts::STAND_IN) {
            self.whole = true;
            self.done.clear();
            self.tail = 0;
            return self.reparse();
        }

        // A block is done once the line where the next one starts, and the
        // line after it, which can make it a table's head, are whole.
        let settled = tail.rmatch_indices('\n').nth(1).map(|(i, _)| i);
        let next = starts
            .iter()
            .map(|&start| tail[..start].rfind('\n').map_or(0, |i| i + 1))
            .enumerate()
            .skip(1)
            .rfind(|(_, line)| settled.is_some_and(|settled| *line <= settled));
        match next {
            Some((next, line)) if starts.len() == blocks.len() => {
                let rest = blocks.split_off(next);
                self.done.append(&mut blocks);
                self.tail += line;
                self.tail_blocks = rest;
            }
            _ => self.tail_blocks = blocks,
        }
    }
}

// --- Parsing --- //

/// A text's blocks, where each starts, and whether it has a link reference
/// or footnote definition.
struct Parsed {
    blocks: Vec<MdBlock>,
    /// The byte offset of each block's first event, but the footnotes'.
    starts: Vec<usize>,
    has_definitions: bool,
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
    },
    /// The table's head or one of its rows.
    Row { head: bool, cells: Vec<Vec<Inline>> },
    /// A container too deep, or of a kind not enabled: what it holds goes
    /// to the frame below.
    Flat,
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
    /// A link, or `None` for one whose URL is refused: its text stays.
    Link(Option<String>),
}

/// Builds blocks from a parser's events.
struct Builder {
    stack: Vec<Frame>,
    block_depth: usize,
    inline_depth: usize,
    /// The offset of the latest event at the top level.
    top_start: usize,
    starts: Vec<usize>,
    footnotes: Footnotes,
}

impl Parsed {
    fn new(text: &str) -> Self {
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_MATH;
        // `hidden` is as long as `text`, so offsets into it index `text`.
        let hidden = amounts::hide(text);
        let parser = Parser::new_ext(&hidden, options);
        let has_definitions =
            parser.reference_definitions().iter().next().is_some();
        let mut builder = Builder {
            stack: vec![Frame::Blocks {
                kind: BlocksKind::Root,
                blocks: Vec::new(),
            }],
            block_depth: 0,
            inline_depth: 0,
            top_start: 0,
            starts: Vec::new(),
            footnotes: Footnotes::default(),
        };
        for (event, range) in parser.into_offset_iter() {
            if builder.stack.len() == 1 {
                builder.top_start = range.start;
            }
            builder.event(event);
        }
        builder.close_implicit();
        let Builder {
            stack,
            starts,
            footnotes,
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
        }
    }
}

impl Builder {
    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(_) => self.end(),
            Event::Text(text) => match self.stack.last_mut() {
                Some(Frame::Code { text: code, .. }) => code.push_str(&text),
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
            Event::InlineMath(text) => self.push_inline(Inline::Math {
                text: text.into_string(),
                display: false,
            }),
            Event::DisplayMath(text) => self.push_inline(Inline::Math {
                text: text.into_string(),
                display: true,
            }),
            Event::SoftBreak => self.push_inline(Inline::SoftBreak),
            Event::HardBreak => self.push_inline(Inline::HardBreak),
            Event::Rule => self.push_block(MdBlock::Rule),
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
                _ => Frame::Flat,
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
                let url = safe_url(url).filter(|_| !self.in_link());
                self.nest_inline(InlinesKind::Link(url))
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
            | Tag::MetadataBlock(_) => Frame::Flat,
        };
        self.stack.push(frame);
    }

    /// Whether the inlines being built are inside a link.
    fn in_link(&self) -> bool {
        self.stack.iter().any(|frame| {
            matches!(
                frame,
                Frame::Inlines {
                    kind: InlinesKind::Link(Some(_)),
                    ..
                }
            )
        })
    }

    /// `frame`, a quote or list, unless that is too deep.
    fn nest_block(&mut self, frame: Frame) -> Frame {
        if self.block_depth >= MAX_BLOCK_DEPTH {
            return Frame::Flat;
        }
        self.block_depth += 1;
        frame
    }

    /// A span of `kind` in a paragraph, unless that is too deep.
    fn nest_inline(&mut self, kind: InlinesKind) -> Frame {
        self.open_implicit();
        if self.inline_depth >= MAX_INLINE_DEPTH {
            return Frame::Flat;
        }
        self.inline_depth += 1;
        Frame::Inlines {
            kind,
            inlines: Vec::new(),
        }
    }

    fn end(&mut self) {
        self.close_implicit();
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
                        items.push(ListItem { checked, blocks });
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
            Frame::Table { align, head, rows } =>
                self.push_block(MdBlock::Table { align, head, rows }),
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
            Frame::Flat => (),
        }
    }

    fn end_inlines(&mut self, kind: InlinesKind, inlines: Vec<Inline>) {
        let span = match kind {
            InlinesKind::Paragraph | InlinesKind::ImplicitParagraph => {
                let inlines = autolinks::linkify(inlines);
                return self.push_block(MdBlock::Paragraph { inlines });
            }
            InlinesKind::Heading(level) => {
                let inlines = autolinks::linkify(inlines);
                return self.push_block(MdBlock::Heading { level, inlines });
            }
            InlinesKind::Cell => {
                if let Some(Frame::Row { cells, .. }) = self.stack.last_mut() {
                    cells.push(autolinks::linkify(inlines));
                }
                return;
            }
            InlinesKind::Emphasis => Inline::Emphasis { inlines },
            InlinesKind::Strong => Inline::Strong { inlines },
            InlinesKind::Strikethrough => Inline::Strikethrough { inlines },
            InlinesKind::Link(Some(url)) => Inline::Link { url, inlines },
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
            self.starts.push(self.top_start);
        }
        let frame = self
            .stack
            .iter_mut()
            .rev()
            .find(|frame| !matches!(frame, Frame::Flat));
        if let Some(Frame::Blocks { blocks, .. }) = frame {
            blocks.push(block);
        }
    }

    fn push_text(&mut self, text: &str) {
        self.push_inline(Inline::Text {
            text: text.to_owned(),
        });
    }

    /// Adds `inline` to the nearest frame that holds inlines, merging text.
    fn push_inline(&mut self, inline: Inline) {
        self.open_implicit();
        let frame = self
            .stack
            .iter_mut()
            .rev()
            .find(|frame| !matches!(frame, Frame::Flat));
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
            .find(|frame| !matches!(frame, Frame::Flat))
            .is_some_and(|frame| matches!(frame, Frame::Blocks { .. }));
        if holds_blocks {
            self.stack.push(Frame::Inlines {
                kind: InlinesKind::ImplicitParagraph,
                inlines: Vec::new(),
            });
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
            | Inline::Link { inlines, .. } => visit_inlines(inlines, on_inline),
            _ => (),
        }
    }
}

/// `url`, if a UI may link to it.
fn safe_url(url: String) -> Option<String> {
    let (scheme, rest) = url.split_once(':')?;
    let is = |name: &str| scheme.eq_ignore_ascii_case(name);
    if is("mailto") {
        return Some(url);
    }

    // Browsers skip any `/` and `\` after the scheme, then take what comes
    // before an `@` as userinfo and a `\` as the path's start. Either makes
    // the host opened other than the one shown, as
    // `https://bank.example@evil.example` opens `evil.example`. They first
    // drop every tab and line break, but this check reads the text as
    // written, so a URL with one is refused.
    let authority = rest.trim_start_matches(['/', '\\']);
    let end = authority.find(['/', '?', '#']).unwrap_or(authority.len());
    let misleads = authority[..end].contains(['@', '\\'])
        || url.contains(['\t', '\n', '\r']);
    ((is("http") || is("https")) && !misleads).then_some(url)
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

/// Bare URLs, which GitHub links as it does those in `<>`.
mod autolinks {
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
            let Some(len) = url_len(&text[start..]).filter(|_| begins_word)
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
        let rest = text
            .strip_prefix("https://")
            .or_else(|| text.strip_prefix("http://"))?;
        let scheme = text.len() - rest.len();
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '<')
            .unwrap_or(rest.len());
        let mut url = &text[..scheme + end];
        loop {
            let trimmed =
                url.trim_end_matches(['?', '!', '.', ',', ':', '*', '_', '~']);
            let opens = trimmed.matches('(').count();
            let trimmed = match trimmed.strip_suffix(')') {
                Some(inner) if trimmed.matches(')').count() > opens => inner,
                _ => trimmed,
            };
            if trimmed.len() == url.len() {
                break;
            }
            url = trimmed;
        }
        let host = &url[scheme..];
        host.starts_with(char::is_alphanumeric).then_some(url.len())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod test {
    use std::time::{Duration, Instant};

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

    /// Streams `text` in pieces of `len` bytes, or less to keep characters
    /// whole.
    fn stream(text: &str, len: usize) -> MarkdownStream {
        let mut stream = MarkdownStream::new();
        let mut rest = text;
        while !rest.is_empty() {
            let mut end = len.min(rest.len());
            while !rest.is_char_boundary(end) {
                end += 1;
            }
            let (piece, after) = rest.split_at(end);
            stream.push(piece);
            rest = after;
        }
        stream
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
                    | Inline::Link { inlines, .. } =>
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
                        blocks: vec![paragraph(vec![text("done")])],
                    },
                    ListItem {
                        checked: Some(false),
                        blocks: vec![paragraph(vec![text("todo")])],
                    },
                ],
            },
            MdBlock::List {
                start: Some(2),
                items: vec![
                    ListItem {
                        checked: None,
                        blocks: vec![paragraph(vec![text("two")])],
                    },
                    ListItem {
                        checked: None,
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
        ];
        for (input, inlines) in cases {
            assert_eq!(parse(input), vec![paragraph(inlines)], "{input}");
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

    #[test]
    fn adversarial_input_parses() {
        let inputs = [
            "`".repeat(20_000),
            "```\n".to_owned() + &"code\n".repeat(10_000),
            "|".repeat(5_000) + "\n" + &"|-".repeat(2_500) + "\n",
            "a\\".repeat(10_000),
            "$".repeat(10_000) + "x",
            "<".repeat(10_000),
            "* ".repeat(10_000),
            "1. ".repeat(5_000),
            "\u{0}\u{fffd}\r\n\r".repeat(5_000),
        ];
        for input in inputs {
            let blocks = parse(&input);
            assert_eq!(stream(&input, 997).blocks(), blocks);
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

    /// Pieces of markdown that interact across lines and blocks.
    fn piece() -> impl Strategy<Value = &'static str> {
        prop::sample::select(vec![
            "a",
            "b c",
            " ",
            "\n",
            "\n\n",
            "- ",
            "* ",
            "1. ",
            "2) ",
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
            "0",
            "42",
            "(",
            "-",
            ".",
            "[x]",
            "[x]: https://x\n",
            "(https://y)",
            "https://z.test/(p",
            "[^a]",
            "[^A]: ",
            "[^b]:",
            "![",
            "](",
            ")",
            "|",
            "|---|",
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

        /// However it is cut, a streamed text parses as it does whole.
        #[test]
        fn streaming_equals_parsing(
            pieces in prop::collection::vec(piece(), 0..60),
            len in 1usize..12,
        ) {
            let text = pieces.concat();
            prop_assert_eq!(stream(&text, len).blocks(), parse(&text));
        }
    }
}
