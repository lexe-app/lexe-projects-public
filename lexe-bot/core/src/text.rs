//! Labels, such as a chat's title, a routine's name or a tool call's
//! detail, and the characters that can make one read as other than it is;
//! a text's emphasis, and the text without its marks; its quotes, and their
//! markers; a tool call's preview, a few such labels; links that open the host
//! they show; and names made clear of those taken.

use std::{collections::HashSet, ops::Range};

use pulldown_cmark::{Event, Parser, Tag};

/// The most lines of a call's [`preview`] that its node keeps and a client
/// shows.
pub const PREVIEW_LINES: usize = 12;
/// The most characters of a call's [`preview`], its line breaks among them.
pub const PREVIEW_CHARS: usize = 1_200;

/// `text` as a label of at most `max` characters: on one line, each run of
/// white space one space, without control characters or those that
/// [`misleads`], and with no space at either end. `None` if nothing is
/// left.
pub fn label(text: &str, max: usize) -> Option<String> {
    let dropped = |c: char| c.is_control() && !c.is_whitespace() || misleads(c);
    let kept = text.replace(dropped, "");
    let line = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = match line.char_indices().nth(max) {
        Some((end, _)) => line[..end].trim_end().to_owned(),
        None => line,
    };
    (!line.is_empty()).then_some(line)
}

/// `text` as a [`label`] of at most `max` characters, or why `what`, as
/// "The question", isn't one, in words a model can act on.
pub fn checked_label(
    text: &str,
    what: &str,
    max: usize,
) -> Result<String, String> {
    let label =
        label(text, usize::MAX).ok_or_else(|| format!("{what} is empty."))?;
    let chars = label.chars().count();
    match chars > max {
        true => Err(format!(
            "{what} has {chars} characters, and may have at most {max}."
        )),
        false => Ok(label),
    }
}

/// `text` as a [`label`], cut if it is over `max` characters to end in "…"
/// within `max`. `None` if nothing is left.
pub fn cut_label(text: &str, max: usize) -> Option<String> {
    let line = label(text, usize::MAX)?;
    if line.chars().count() <= max {
        return Some(line);
    }
    let kept = label(&line, max.saturating_sub(1)).unwrap_or_default();
    Some(kept + "…")
}

/// A span of emphasis or strong emphasis in a text, as CommonMark finds it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmphasisSpan {
    /// Where it runs in the text, in bytes, from its opening marks to its
    /// closing ones.
    pub range: Range<usize>,
    /// Strong emphasis, which two marks open and two close, else emphasis,
    /// one each.
    pub strong: bool,
}

impl EmphasisSpan {
    /// How many marks open it, and as many close it.
    pub fn marks(&self) -> usize {
        if self.strong { 2 } else { 1 }
    }
}

/// `text`'s spans of emphasis and strong emphasis, as CommonMark finds them:
/// in order of where each starts, a span before those inside it. The rest
/// of Markdown counts only where it keeps a mark from being one, as in code.
pub fn emphasis_spans(text: &str) -> Vec<EmphasisSpan> {
    Parser::new(text)
        .into_offset_iter()
        .filter_map(|(event, range)| {
            let strong = match event {
                Event::Start(Tag::Emphasis) => false,
                Event::Start(Tag::Strong) => true,
                _ => return None,
            };
            Some(EmphasisSpan { range, strong })
        })
        .collect()
}

/// `text` without the marks of its [`emphasis_spans`]: `Plan **three**
/// days` gives `Plan three days`. Every other character stays as written,
/// other Markdown, escapes and an unpaired mark among them.
pub fn without_emphasis(text: &str) -> String {
    let marks = emphasis_spans(text)
        .into_iter()
        .flat_map(|span| {
            let Range { start, end } = span.range;
            let len = span.marks();
            (start..start + len).chain(end - len..end)
        })
        .collect::<HashSet<_>>();
    text.char_indices()
        .filter(|(at, _)| !marks.contains(at))
        .map(|(_, c)| c)
        .collect()
}

/// The most quotes nested in one another that [`quote_lines`] finds.
const MAX_QUOTE_DEPTH: usize = 10;

/// A line of a text, and the quotes it is in: see [`quote_lines`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuoteLine {
    /// Its bytes in the text, without the line break that ends it.
    pub range: Range<usize>,
    /// How many quotes it is in.
    pub depth: usize,
    /// How many of its first bytes are the quotes' markers: for each, its
    /// `>`, any indentation before it and the one space after it. A line
    /// that continues a paragraph may have fewer markers than `depth`, or
    /// none.
    pub marks: usize,
}

/// `text`'s lines, with the quotes each is in. A quote is a CommonMark block
/// quote whose first line's `>` is followed by a space, at the top of the
/// text or straight inside another quote, at most `MAX_QUOTE_DEPTH` deep.
/// Any other `>` is text, as in `>:(`.
///
/// Two quotes are never on adjacent lines without being one, so the lines'
/// depths alone say where each quote begins and ends.
pub fn quote_lines(text: &str) -> Vec<QuoteLine> {
    let mut lines = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    while start <= text.len() {
        let rest = &bytes[start..];
        let len = rest.iter().position(|b| matches!(b, b'\n' | b'\r'));
        let len = len.unwrap_or(rest.len());
        lines.push(QuoteLine {
            range: start..start + len,
            depth: 0,
            marks: 0,
        });
        let crlf = rest[len..].starts_with(b"\r\n");
        start += len + if crlf { 2 } else { 1 };
    }

    // Whether each open element is a quote by the rule.
    let mut open = Vec::new();
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                let counts = matches!(tag, Tag::BlockQuote(_))
                    && text[range.clone()].starts_with("> ")
                    && open.len() < MAX_QUOTE_DEPTH
                    && open.iter().all(|counts| *counts);
                open.push(counts);
                if !counts {
                    continue;
                }
                let first =
                    lines.partition_point(|l| l.range.end < range.start);
                for line in &mut lines[first..] {
                    if line.range.start >= range.end {
                        break;
                    }
                    line.depth = open.len();
                }
            }
            Event::End(_) => {
                open.pop();
            }
            _ => (),
        }
    }
    for line in &mut lines {
        line.marks = quote_marks(&bytes[line.range.clone()], line.depth);
    }
    lines
}

/// How many of the first bytes of `line`, in `depth` quotes, are their
/// markers. Each is at most three columns in, or after a tab that starts
/// there, as pulldown-cmark takes it.
fn quote_marks(line: &[u8], depth: usize) -> usize {
    let mut marks = 0;
    let mut column = 0;
    // The column a marker takes of a tab after it, as its one space.
    let mut taken = 0;
    for _ in 0..depth {
        let mut at = marks;
        let most = column + taken + 3;
        while column < most
            && let Some(b @ (b' ' | b'\t')) = line.get(at)
        {
            column += if *b == b' ' { 1 } else { 4 - column % 4 };
            at += 1;
        }
        if line.get(at) != Some(&b'>') {
            break;
        }
        marks = at + 1;
        column += 1;
        taken = usize::from(line.get(marks) == Some(&b'\t'));
        if line.get(marks) == Some(&b' ') {
            marks += 1;
            column += 1;
        }
    }
    marks
}

/// The first line of `text`, a message, as the title of a chat it starts:
/// trimmed, without the markers of the quotes it is in ([`quote_lines`]) or
/// the marks of its emphasis ([`without_emphasis`]). `> **Plan** three days`
/// gives `Plan three days`, and `>:(` itself. Empty if nothing else is on
/// the line.
pub fn title_line(text: &str) -> String {
    // Its end is trimmed last: a quote's `>` counts by the space after it.
    let line = text.lines().next().unwrap_or_default().trim_start();
    let marks = quote_lines(line).first().map_or(0, |line| line.marks);
    without_emphasis(line[marks..].trim())
}

/// `text`, what a tool says a call will do, as the call's preview: its
/// lines, each a [`label`], without the empty ones, cut if over
/// [`PREVIEW_LINES`] lines or [`PREVIEW_CHARS`] characters to end in "…"
/// within both. Empty if nothing is left. The harness keeps it so on the
/// call's node, and a client shows it so again, as a home of another
/// release may have written the node.
pub fn preview(text: &str) -> Vec<String> {
    let mut lines = text.lines().filter_map(|line| label(line, usize::MAX));
    let kept = lines.by_ref().take(PREVIEW_LINES).collect::<Vec<_>>();
    let joined = kept.join("\n");
    if joined.chars().nth(PREVIEW_CHARS).is_none() && lines.next().is_none() {
        return kept;
    }
    // The longest start that leaves room for the mark.
    let end = joined.char_indices().nth(PREVIEW_CHARS - 1);
    let end = end.map_or(joined.len(), |(end, _)| end);
    let cut = format!("{}…", joined[..end].trim_end());
    cut.split('\n').map(str::to_owned).collect()
}

/// The preview of a press that pays ([`GateReason::Pays`]): what it
/// presses, on the page at `place`, then a line `more` of what it presses,
/// if given, then what it `settles`. The page's words and the model's are
/// in it, so a client draws each line as it is, by none of its forms.
///
/// [`GateReason::Pays`]: crate::log::GateReason::Pays
pub fn press_preview(
    pressed: &str,
    place: &str,
    more: Option<&str>,
    settles: &str,
) -> String {
    let more = more.map(|more| format!("{more}\n")).unwrap_or_default();
    format!("Press {pressed} on {place}\n{more}{settles}")
}

/// Whether `url` is an `http` or `https` address that opens the host it
/// shows. Browsers skip any `/` and `\` after the scheme, then take what
/// comes before an `@` as userinfo and a `\` as the path's start. Either
/// makes the host opened other than the one shown, as
/// `https://bank.example@evil.example` opens `evil.example`. They first
/// drop every tab and line break, but this check reads the text as
/// written, so an address with one is refused.
pub fn web_link(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    let web = ["http", "https"]
        .iter()
        .any(|web| scheme.eq_ignore_ascii_case(web));
    let authority = rest.trim_start_matches(['/', '\\']);
    let end = authority.find(['/', '?', '#']).unwrap_or(authority.len());
    let misleads = authority[..end].contains(['@', '\\'])
        || url.contains(['\t', '\n', '\r']);
    web && !misleads
}

/// Whether `c` can make a label read as other than it is: a bidirectional
/// embedding, override or isolate, as [`reorders`] says; a direction mark,
/// which can move the punctuation and spaces beside it; or a zero-width
/// space, word joiner or byte order mark, which hides in a word. The
/// joiners (U+200C, U+200D) can't, and scripts and emoji need them.
pub fn misleads(c: char) -> bool {
    let unseen = [
        '\u{061C}', '\u{200B}', '\u{200E}', '\u{200F}', '\u{2060}', '\u{FEFF}',
    ];
    reorders(c) || unseen.contains(&c)
}

/// Whether `c` is a bidirectional embedding, override or isolate, which
/// can make the text after it read backwards.
pub fn reorders(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Whether `a` and `b` name the same thing, whatever their case, by Unicode
/// lowercase.
pub fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `name`, or with the first number from 2 that makes it clear of
/// `taken`, as "Alby Hub 2".
pub fn free_name(name: &str, taken: &[&str]) -> String {
    if !taken.contains(&name) {
        return name.to_owned();
    }
    (2..)
        .map(|n| format!("{name} {n}"))
        .find(|numbered| !taken.contains(&numbered.as_str()))
        .expect("Some number is free")
}

/// A file's `name` made clear of `taken` as [`free_name`] makes a name, the
/// number before its extension, as "plan 2.md".
pub fn free_file_name(name: &str, taken: &[&str]) -> String {
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    let stems = taken.iter().filter_map(|t| t.strip_suffix(extension));
    let stems = stems.collect::<Vec<_>>();
    free_name(stem, &stems) + extension
}

/// The id of the `n`th item named `name` in a freedesktop.org Trash, from
/// 1, numbered as GLib numbers one, before its first `.`: "plan.md",
/// "plan.2.md", "notes.2".
pub fn trash_id(name: &str, n: usize) -> String {
    match (n, name.find('.')) {
        (1, _) => name.to_owned(),
        (n, Some(dot)) => {
            let (stem, rest) = name.split_at(dot);
            format!("{stem}.{n}{rest}")
        }
        (n, None) => format!("{name}.{n}"),
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn trash_ids() {
        assert_eq!(trash_id("plan.md", 1), "plan.md");
        assert_eq!(trash_id("plan.md", 2), "plan.2.md");
        assert_eq!(trash_id("a.tar.gz", 3), "a.3.tar.gz");
        assert_eq!(trash_id("notes", 2), "notes.2");
        assert_eq!(trash_id(".env", 2), ".2.env");
    }

    #[test]
    fn free_names() {
        assert_eq!(free_name("Alby Hub", &["Lexe"]), "Alby Hub");
        let taken = ["Alby Hub", "Alby Hub 2"];
        assert_eq!(free_name("Alby Hub", &taken), "Alby Hub 3");

        let taken = ["plan.md", "plan 2.md", "plan 3", ".env"];
        assert_eq!(free_file_name("plan.md", &taken), "plan 3.md");
        assert_eq!(free_file_name("plan", &taken), "plan");
        assert_eq!(free_file_name(".env", &taken), ".env 2");
        assert_eq!(free_file_name("notes", &["notes"]), "notes 2");
        assert_eq!(free_file_name("a.tar.gz", &["a.tar.gz"]), "a.tar 2.gz");
    }

    #[test]
    fn labels() {
        let label = |text: &str| label(text, 10);
        assert_eq!(label("Water them").as_deref(), Some("Water them"));
        assert_eq!(
            label(" Wa\u{7}ter\n\tthem ").as_deref(),
            Some("Water them")
        );
        assert_eq!(label("\u{202E}Water\u{200F}").as_deref(), Some("Water"));
        assert_eq!(label("Water the plants").as_deref(), Some("Water the"));
        assert_eq!(label("語".repeat(12).as_str()), Some("語".repeat(10)));
        assert_eq!(label("👩\u{200D}🌾").as_deref(), Some("👩\u{200D}🌾"));
        assert_eq!(label(" \n\u{200B} "), None);
    }

    #[test]
    fn cut_labels() {
        let cut = |text: &str| cut_label(text, 10);
        assert_eq!(cut(" Water\nthem ").as_deref(), Some("Water them"));
        assert_eq!(cut("Water the plants").as_deref(), Some("Water the…"));
        assert_eq!(cut("Watering a lot").as_deref(), Some("Watering…"));
        assert_eq!(cut("語".repeat(12).as_str()), Some("語".repeat(9) + "…"));
        assert_eq!(cut(" \u{200B} "), None);
    }

    /// Emphasis and strong emphasis lose their marks, as CommonMark finds
    /// them; every other character stays.
    #[test]
    fn emphasis_marks_dropped() {
        let cases = [
            ("Can you plan **three days**", "Can you plan three days"),
            ("*quiet*", "quiet"),
            ("***cheap***", "cheap"),
            ("__a__ and _b_", "a and b"),
            ("snake_case_name", "snake_case_name"),
            ("2*3*4", "234"),
            ("Plan a trip", "Plan a trip"),
            ("Plan **a trip", "Plan **a trip"),
            ("\\*a\\*", "\\*a\\*"),
            ("`*a*` and *b*", "`*a*` and b"),
            (
                "# A [*link*](https://a.example) &amp; *b*",
                "# A [link](https://a.example) &amp; b",
            ),
            ("> **Lisbon** in 3 days", "> Lisbon in 3 days"),
        ];
        for (text, kept) in cases {
            assert_eq!(without_emphasis(text), kept, "{text:?}");
        }
    }

    /// The spans of the emphasis typed in `fixtures/emphasis.json`, which
    /// the web's message box finds too.
    #[test]
    fn emphasis_spans_found() {
        let fixture = include_str!("../../fixtures/emphasis.json");
        let fixture = serde_json::from_str::<serde_json::Value>(fixture);
        let cases = fixture.unwrap()["cases"].as_array().unwrap().clone();
        assert!(cases.len() > 30);
        for case in cases {
            let typed = case["typed"].as_str().unwrap();
            let spans = case["spans"].as_str().unwrap();
            assert_eq!(tagged(typed), spans, "{typed:?}");
        }
    }

    /// A title's line drops the markers of its quotes and emphasis, and
    /// nothing else.
    #[test]
    fn title_lines() {
        let cases = [
            ("> **Plan** three days", "Plan three days"),
            ("> > deep", "deep"),
            ("  > a  \n> b", "a"),
            (">:(", ">:("),
            (">a\n> b", ">a"),
            ("a > b", "a > b"),
            ("- > a", "- > a"),
            ("Plan *three*\n> days", "Plan three"),
            ("> \n> a", ""),
            ("> > \r\na", ""),
            ("\na", ""),
            ("", ""),
        ];
        for (text, line) in cases {
            assert_eq!(title_line(text), line, "{text:?}");
        }
    }

    /// The quotes typed in `fixtures/quotes.json`, and their markers, which
    /// the web's message box finds too.
    #[test]
    fn quote_lines_found() {
        let fixture = include_str!("../../fixtures/quotes.json");
        let fixture = serde_json::from_str::<serde_json::Value>(fixture);
        let cases = fixture.unwrap()["cases"].as_array().unwrap().clone();
        assert!(cases.len() > 40);
        for case in cases {
            let typed = case["typed"].as_str().unwrap();
            let quotes = case["quotes"].as_str().unwrap();
            assert_eq!(quoted(typed), quotes, "{typed:?}");
        }
    }

    /// `text` with each of its quotes in `<q>`, and each line's markers in
    /// `<m>`.
    fn quoted(text: &str) -> String {
        let lines = quote_lines(text);
        let mut quoted = String::new();
        let mut depth = 0;
        for (i, line) in lines.iter().enumerate() {
            quoted += &"<q>".repeat(line.depth.saturating_sub(depth));
            let (markers, rest) = text[line.range.clone()].split_at(line.marks);
            if !markers.is_empty() {
                quoted += &format!("<m>{markers}</m>");
            }
            quoted += rest;

            depth = line.depth;
            let next = lines.get(i + 1);
            let closes = depth.saturating_sub(next.map_or(0, |n| n.depth));
            quoted += &"</q>".repeat(closes);
            let end = next.map_or(text.len(), |next| next.range.start);
            quoted += &text[line.range.end..end];
        }
        quoted
    }

    /// `text` with each of its [`emphasis_spans`] in a tag: `<em>` for
    /// emphasis, `<strong>` for strong emphasis.
    fn tagged(text: &str) -> String {
        let spans = emphasis_spans(text);
        let tag =
            |span: &EmphasisSpan| if span.strong { "strong" } else { "em" };
        let mut tagged = String::new();
        for at in 0..=text.len() {
            // Inner spans close first, and outer ones open first.
            for span in spans.iter().rev().filter(|s| s.range.end == at) {
                tagged.push_str(&format!("</{}>", tag(span)));
            }
            for span in spans.iter().filter(|s| s.range.start == at) {
                tagged.push_str(&format!("<{}>", tag(span)));
            }
            if let Some(c) = text.get(at..).and_then(|rest| rest.chars().next())
            {
                tagged.push(c);
            }
        }
        tagged
    }

    /// A preview keeps at most 12 lines and 1,200 characters in all, each
    /// line a label, and no empty line. A cut ends in "…" within both.
    #[test]
    fn previews() {
        assert_eq!(preview("Deletes it"), ["Deletes it"]);
        let messy = " a\u{1b}[1m \r\n\n\tb\u{7}\n";
        assert_eq!(preview(messy), ["a[1m", "b"]);
        let misleading = "\u{202E}“Sync”\u{200B}\nDeletes it";
        assert_eq!(preview(misleading), ["“Sync”", "Deletes it"]);
        assert_eq!(preview("a\n \t\u{3000}\nb"), ["a", "b"]);
        let numbers = (1..=13).map(|n| n.to_string()).collect::<Vec<_>>();
        let twelve = &numbers[..12];
        assert_eq!(preview(&twelve.join("\n")), twelve);
        let mut cut = twelve.to_vec();
        cut[11].push('…');
        assert_eq!(preview(&numbers.join("\n")), cut);

        let most = "é".repeat(1200);
        assert_eq!(preview(&most), [most.as_str()]);
        let cut = format!("{}…", "é".repeat(1199));
        assert_eq!(preview(&format!("{most}é")), [cut]);
        let lines = format!("a\n{}", "b".repeat(1300));
        let cut = format!("{}…", "b".repeat(1197));
        assert_eq!(preview(&lines), ["a".to_owned(), cut]);
        let at_break = format!("{}\n{}", "x".repeat(1198), "y".repeat(10));
        let cut = format!("{}…", "x".repeat(1198));
        assert_eq!(preview(&at_break), [cut]);

        assert!(preview(" \n\u{7}\n").is_empty());
        assert!(preview("").is_empty());
    }

    #[test]
    fn web_links() {
        for url in [
            "https://shop.example/a?b=1#c",
            "HTTP://shop.example",
            "https://shop.example/@me",
        ] {
            assert!(web_link(url), "{url}");
        }
        for url in [
            "mailto:a@b.example",
            "javascript:alert(1)",
            "shop.example",
            "https://bank.example@evil.example/",
            "https:\\\\evil.example\\bank.example",
            "https://shop.example/\tx",
        ] {
            assert!(!web_link(url), "{url}");
        }
    }

    #[test]
    fn what_misleads() {
        let reordering =
            ('\u{202A}'..='\u{202E}').chain('\u{2066}'..='\u{2069}');
        for c in reordering {
            assert!(reorders(c) && misleads(c), "{c:?}");
        }
        for c in [
            '\u{061C}', '\u{200B}', '\u{200E}', '\u{200F}', '\u{2060}',
            '\u{FEFF}',
        ] {
            assert!(misleads(c) && !reorders(c), "{c:?}");
        }
        for c in [
            'a', ' ', '語', '\u{200C}', '\u{200D}', '\u{202F}', '\u{206A}',
        ] {
            assert!(!misleads(c), "{c:?}");
        }
    }
}
