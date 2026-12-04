//! A running tool's output, as the device keeps it while the tool runs: only
//! what the tool's result will keep of it, its last lines.

/// The most lines of a running tool's output kept. A copy of the agent's
/// `tools::truncate::MAX_LINES`, which cuts the tool's result: the client
/// doesn't depend on the agent.
pub(crate) const MAX_LINES: usize = 2_000;
/// The most bytes of a running tool's output kept. A copy of the agent's
/// `tools::truncate::MAX_BYTES`, as for [`MAX_LINES`].
pub(crate) const MAX_BYTES: usize = 50 * 1024;

/// A running tool's output so far: its last lines, at most [`MAX_LINES`]
/// within [`MAX_BYTES`], as the agent's cut keeps them, and a count of the
/// lines before them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct LiveOutput {
    /// The output's end, from where `start` says.
    kept: String,
    /// The line breaks before `kept`.
    dropped_lines: usize,
    start: Start,
}

/// Where a [`LiveOutput`]'s kept text starts.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Start {
    /// At the output's start: nothing was dropped.
    #[default]
    Output,
    /// At a line's start.
    Line,
    /// Inside a last line longer than [`MAX_BYTES`], at a character's start.
    /// No line after it fits beside it, so it goes once one comes.
    InLine,
}

impl LiveOutput {
    /// Appends `text`, then drops what no longer fits: at a cost of about
    /// `text` and what is kept, however much came before.
    pub fn push(&mut self, text: &str) {
        self.push_within(text, MAX_LINES, MAX_BYTES);
    }

    fn push_within(&mut self, text: &str, max_lines: usize, max_bytes: usize) {
        self.kept.push_str(text);
        let in_line = self.start == Start::InLine;
        let start = tail_start(&self.kept, in_line, max_lines, max_bytes);
        if start == 0 {
            return;
        }
        self.dropped_lines += self.kept[..start].matches('\n').count();
        self.start = match self.kept.as_bytes()[start - 1] {
            b'\n' => Start::Line,
            _ => Start::InLine,
        };
        self.kept.drain(..start);
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty() && self.start == Start::Output
    }

    /// The output as a UI shows it: what is kept, under a line that says
    /// what isn't, if anything.
    pub fn text(&self) -> String {
        let kept = &self.kept;
        match (self.start, self.dropped_lines) {
            (Start::Output, _) => kept.clone(),
            (_, 0) => format!("[Earlier output not shown]\n{kept}"),
            (_, 1) => format!("[1 earlier line not shown]\n{kept}"),
            (_, n) => format!("[{n} earlier lines not shown]\n{kept}"),
        }
    }
}

/// Where the last lines of `text` that fit start: as many whole lines as
/// fit in `max_lines` and `max_bytes`, or the end of a last line longer than
/// `max_bytes`, from a character's start. As for the agent's cut, a final
/// line break starts no line and counts toward neither. If `in_line`, the
/// first line is the end of one too long to keep whole beside another.
/// Reads only as far back as it keeps, and the line before.
fn tail_start(
    text: &str,
    in_line: bool,
    max_lines: usize,
    max_bytes: usize,
) -> usize {
    let body = text.strip_suffix('\n').unwrap_or(text);
    let line_start = |end: usize| body[..end].rfind('\n').map_or(0, |i| i + 1);
    let mut start = line_start(body.len());
    if body.len() - start > max_bytes {
        let mut start = body.len() - max_bytes;
        while !body.is_char_boundary(start) {
            start += 1;
        }
        return start;
    }
    for _ in 1..max_lines {
        if start == 0 {
            break;
        }
        let earlier = line_start(start - 1);
        if (earlier == 0 && in_line) || body.len() - earlier > max_bytes {
            break;
        }
        start = earlier;
    }
    start
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod test {
    use proptest::prelude::*;

    use super::*;

    /// `text`, pushed in `pieces` of `len` bytes or so, within small bounds.
    fn streamed(text: &str, len: usize) -> LiveOutput {
        let mut output = LiveOutput::default();
        let mut rest = text;
        while !rest.is_empty() {
            let mut end = len.min(rest.len());
            while !rest.is_char_boundary(end) {
                end += 1;
            }
            let (piece, after) = rest.split_at(end);
            output.push_within(piece, 3, 12);
            rest = after;
        }
        output
    }

    #[test]
    fn short_output_is_kept_whole() {
        let mut output = LiveOutput::default();
        assert!(output.is_empty());
        output.push("a\nb\n");
        output.push("c");
        assert_eq!(output.text(), "a\nb\nc");
    }

    #[test]
    fn long_lines_are_cut_by_bytes() {
        let mut output = LiveOutput::default();
        let line = format!("{}\n", "x".repeat(99));
        for _ in 0..1_000 {
            output.push(&line);
        }
        // 512 lines of 100 bytes with their breaks, but for the last line's,
        // fit in 51,200 bytes.
        let text = output.text();
        let (note, kept) = text.split_once('\n').unwrap();
        assert_eq!(note, "[488 earlier lines not shown]");
        assert_eq!(kept.len(), 512 * 100);
    }

    #[test]
    fn a_line_cut_by_bytes_goes_once_a_line_follows() {
        let whole = "é😀bba😀\n\n";
        let mut output = LiveOutput::default();
        for piece in ["é😀bba😀", "\n", "\n"] {
            output.push_within(piece, 3, 12);
        }
        assert_eq!(output, streamed(whole, whole.len()));
        assert_eq!(output.text(), "[1 earlier line not shown]\n\n");
    }

    /// A piece of output: short lines and characters of each width.
    fn piece() -> impl Strategy<Value = String> {
        prop::collection::vec(
            prop_oneof!["a", "bb", "é", "語", "😀", "\n", "\n\n"],
            0..8,
        )
        .prop_map(|parts| parts.concat())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2_000))]

        /// However the output comes, what is kept is the cut of all of it.
        #[test]
        fn streaming_keeps_what_the_whole_keeps(
            pieces in prop::collection::vec(piece(), 0..40),
            len in 1usize..9,
        ) {
            let text = pieces.concat();
            prop_assert_eq!(streamed(&text, len), streamed(&text, text.len()));
        }
    }
}
