//! Cutting tool output to two limits, lines and bytes, whichever comes
//! first, as Pi does. Lines are never cut, but for a last line longer than
//! the byte limit, whose end is kept.

/// The most lines of output a model reads at once. The client keeps as many
/// of a running tool's output, by a copy in its `live_output`.
pub const MAX_LINES: usize = 2000;
/// The most bytes of output a model reads at once, copied as for
/// [`MAX_LINES`].
pub const MAX_BYTES: usize = 50 * 1024;
/// The most characters of one line a tool shows, such as a line `search`
/// matched.
pub const MAX_LINE_CHARS: usize = 500;

/// What was kept of some text, and what was cut.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Truncation {
    pub content: String,
    /// Which limit cut it, if one did.
    pub cut_by: Option<Limit>,
    pub total_lines: usize,
    /// Whole lines kept.
    pub output_lines: usize,
    pub output_bytes: usize,
    /// The kept text starts inside its line: the end of one long line.
    pub last_line_partial: bool,
    /// The first line alone is over the byte limit, so nothing was kept.
    pub first_line_exceeds_limit: bool,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Limit {
    Lines,
    Bytes,
}

/// The lines of `content`, where a final newline doesn't start a line.
fn lines(content: &str) -> Vec<&str> {
    if content.is_empty() {
        return Vec::new();
    }
    let mut lines = content.split('\n').collect::<Vec<_>>();
    if content.ends_with('\n') {
        lines.pop();
    }
    lines
}

fn untouched(content: &str, total_lines: usize) -> Truncation {
    Truncation {
        content: content.to_owned(),
        cut_by: None,
        total_lines,
        output_lines: total_lines,
        output_bytes: content.len(),
        last_line_partial: false,
        first_line_exceeds_limit: false,
    }
}

/// The first lines of `content` that fit, as for a file.
pub fn head(content: &str, max_lines: usize, max_bytes: usize) -> Truncation {
    let lines = lines(content);
    let total_lines = lines.len();
    if total_lines <= max_lines && content.len() <= max_bytes {
        return untouched(content, total_lines);
    }
    if lines[0].len() > max_bytes {
        return Truncation {
            content: String::new(),
            cut_by: Some(Limit::Bytes),
            total_lines,
            output_lines: 0,
            output_bytes: 0,
            last_line_partial: false,
            first_line_exceeds_limit: true,
        };
    }

    let mut kept = Vec::new();
    let mut kept_bytes = 0;
    let mut cut_by = Limit::Lines;
    for (index, line) in lines.iter().take(max_lines).enumerate() {
        let line_bytes = line.len() + usize::from(index > 0);
        if kept_bytes + line_bytes > max_bytes {
            cut_by = Limit::Bytes;
            break;
        }
        kept.push(*line);
        kept_bytes += line_bytes;
    }
    let content = kept.join("\n");
    Truncation {
        output_bytes: content.len(),
        content,
        cut_by: Some(cut_by),
        total_lines,
        output_lines: kept.len(),
        last_line_partial: false,
        first_line_exceeds_limit: false,
    }
}

/// The last lines of `content` that fit, as for a command's output, which
/// ends with its errors and results.
pub(super) fn tail(
    content: &str,
    max_lines: usize,
    max_bytes: usize,
) -> Truncation {
    let lines = lines(content);
    let total_lines = lines.len();
    if total_lines <= max_lines && content.len() <= max_bytes {
        return untouched(content, total_lines);
    }

    let mut kept = Vec::new();
    let mut kept_bytes = 0;
    let mut cut_by = Limit::Lines;
    let mut last_line_partial = false;
    for line in lines.iter().rev().take(max_lines) {
        let line_bytes = line.len() + usize::from(!kept.is_empty());
        if kept_bytes + line_bytes > max_bytes {
            cut_by = Limit::Bytes;
            if kept.is_empty() {
                let end = end_at_char(line, max_bytes);
                kept.push(end);
                last_line_partial = true;
            }
            break;
        }
        kept.push(*line);
        kept_bytes += line_bytes;
    }
    kept.reverse();
    let content = kept.join("\n");
    Truncation {
        output_bytes: content.len(),
        content,
        cut_by: Some(cut_by),
        total_lines,
        output_lines: kept.len(),
        last_line_partial,
        first_line_exceeds_limit: false,
    }
}

/// `line`, cut to `max_chars` characters and marked so if it was, and
/// whether it was.
pub fn line(line: &str, max_chars: usize) -> (String, bool) {
    match line.char_indices().nth(max_chars) {
        Some((end, _)) => {
            let kept = &line[..end];
            (format!("{kept}... [truncated]"), true)
        }
        None => (line.to_owned(), false),
    }
}

/// A byte count, short, as Pi writes it.
pub(super) fn size(bytes: usize) -> String {
    let bytes_f64 = bytes as f64;
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1}KB", bytes_f64 / 1024.0)
    } else {
        format!("{:.1}MB", bytes_f64 / (1024.0 * 1024.0))
    }
}

/// The last `max_bytes` of `text`, from a character's start.
fn end_at_char(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut start = text.len() - max_bytes;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn text_within_both_limits_is_untouched() {
        let kept = head("a\nb\n", 2, 100);
        assert_eq!(kept.cut_by, None);
        assert_eq!((kept.content.as_str(), kept.total_lines), ("a\nb\n", 2));
        assert_eq!(tail("", 2, 100).total_lines, 0);
    }

    #[test]
    fn the_head_keeps_whole_lines_from_the_start() {
        let text = (1..=5)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let by_lines = head(&text, 3, 1000);
        assert_eq!(by_lines.content, "line 1\nline 2\nline 3");
        assert_eq!(by_lines.cut_by, Some(Limit::Lines));
        assert_eq!(by_lines.output_lines, 3);

        let by_bytes = head(&text, 100, 14);
        assert_eq!(by_bytes.content, "line 1\nline 2");
        assert_eq!(by_bytes.cut_by, Some(Limit::Bytes));

        let long_first = head("0123456789\nx", 100, 5);
        assert!(long_first.first_line_exceeds_limit);
        assert_eq!(long_first.content, "");
    }

    #[test]
    fn the_tail_keeps_the_end_and_part_of_a_long_line() {
        let text = (1..=5).map(|i| format!("{i}\n")).collect::<String>();
        let by_lines = tail(&text, 2, 1000);
        assert_eq!(by_lines.content, "4\n5");
        assert_eq!(by_lines.total_lines, 5);

        let long_last = tail("short\nabcdé€xyz", 100, 6);
        assert!(long_last.last_line_partial);
        assert_eq!(long_last.content, "€xyz");
        assert_eq!(long_last.cut_by, Some(Limit::Bytes));
    }

    #[test]
    fn long_lines_are_cut_at_a_character() {
        assert_eq!(line("short", 5), ("short".to_owned(), false));
        let cut = ("héllo... [truncated]".to_owned(), true);
        assert_eq!(line("héllo world", 5), cut);
    }

    #[test]
    fn sizes_read_like_pis() {
        assert_eq!(size(512), "512B");
        assert_eq!(size(50 * 1024), "50.0KB");
        assert_eq!(size(3 * 1024 * 1024 / 2), "1.5MB");
    }
}
