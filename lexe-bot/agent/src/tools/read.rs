//! `read`: a text file, a page at a time.

use async_trait::async_trait;
use lexe_bot_core::log::{Gate, Mode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::{
    Tool, ToolContext, ToolError, args, model_path,
    truncate::{self, Limit},
};

/// The most of a file that is read.
pub(super) const MAX_FILE: u64 = 16 << 20;
/// How much of a file is checked for a NUL byte, which makes it binary.
const BINARY_CHECK: usize = 8000;

pub struct ReadTool;

#[derive(Deserialize)]
struct Input {
    path: String,
    offset: Option<f64>,
    limit: Option<f64>,
}

#[async_trait]
impl Tool for ReadTool {
    fn name(&self) -> &str {
        "read"
    }

    fn description(&self) -> &str {
        "Read the contents of a file. Output is truncated to 2000 lines or \
         50KB (whichever is hit first). Use offset/limit for large files. \
         When you need the full file, continue with offset until complete."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the file to read (relative or \
                        absolute)",
                },
                "offset": {
                    "type": "number",
                    "description": "Line number to start reading from \
                        (1-indexed)",
                },
                "limit": {
                    "type": "number",
                    "description": "Maximum number of lines to read",
                },
            },
            "required": ["path"],
        })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn needs_computer(&self) -> bool {
        true
    }

    fn snippet(&self) -> Option<&str> {
        Some("Read file contents")
    }

    fn guidelines(&self) -> &[&str] {
        &["Use read to examine files instead of cat or sed."]
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let Input {
            path: shown,
            offset,
            limit,
        } = args::read(self, &input).map_err(ToolError::Failed)?;
        let computer = cx.computer().await?;
        let data = computer
            .read(model_path(&shown), Some(0..MAX_FILE))
            .await?
            .data;
        if data[..data.len().min(BINARY_CHECK)].contains(&0) {
            let size = truncate::size(data.len());
            return Ok(format!(
                "[{shown} is a binary file ({size} read). Use shell to inspect \
                    it.]"
            ));
        }
        let mut output =
            Self::page(&String::from_utf8_lossy(&data), offset, limit, &shown)?;
        if u64::try_from(data.len()).is_ok_and(|len| len == MAX_FILE) {
            let size = truncate::size(data.len());
            output.push_str(&format!(
                "\n\n[Only the file's first {size} were read. Use shell for \
                    the rest.]"
            ));
        }
        Ok(output)
    }
}

impl ReadTool {
    /// The lines of `text` from `offset` on, at most `limit` of them, and as
    /// many as fit, with a note on where to go on from.
    fn page(
        text: &str,
        offset: Option<f64>,
        limit: Option<f64>,
        shown: &str,
    ) -> Result<String, ToolError> {
        let lines = text.split('\n').collect::<Vec<_>>();
        let total = lines.len();
        // Models send numbers as floats; a line number is whole.
        let start = offset
            .filter(|offset| *offset > 0.0)
            .map_or(0, |offset| (offset - 1.0) as usize);
        let start_shown = start + 1;
        if start >= total {
            let offset = offset.unwrap_or_default();
            return Err(ToolError::Failed(format!(
                "Offset {offset} is beyond end of file ({total} lines total)"
            )));
        }
        let end = limit.map(|limit| {
            start.saturating_add(limit.max(0.0) as usize).min(total)
        });
        let selected = lines[start..end.unwrap_or(total)].join("\n");

        let kept =
            truncate::head(&selected, truncate::MAX_LINES, truncate::MAX_BYTES);
        if kept.first_line_exceeds_limit {
            let size = truncate::size(lines[start].len());
            let max_bytes = truncate::MAX_BYTES;
            let limit = truncate::size(max_bytes);
            return Ok(format!(
                "[Line {start_shown} is {size}, exceeds {limit} limit. Use \
                 shell: sed -n '{start_shown}p' {shown} | head -c \
                 {max_bytes}]"
            ));
        }
        if let Some(cut_by) = kept.cut_by {
            let end_shown = start_shown + kept.output_lines - 1;
            let next = end_shown + 1;
            let limit = match cut_by {
                Limit::Lines => String::new(),
                Limit::Bytes => {
                    let limit = truncate::size(truncate::MAX_BYTES);
                    format!(" ({limit} limit)")
                }
            };
            let content = &kept.content;
            return Ok(format!(
                "{content}\n\n[Showing lines {start_shown}-{end_shown} of \
                 {total}{limit}. Use offset={next} to continue.]"
            ));
        }
        match end.filter(|end| *end < total) {
            Some(end) => {
                let remaining = total - end;
                let next = end + 1;
                let content = &kept.content;
                Ok(format!(
                    "{content}\n\n[{remaining} more lines in file. Use \
                     offset={next} to continue.]"
                ))
            }
            None => Ok(kept.content),
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::session::ComputerState;

    use super::*;
    use crate::{
        computer::{Computer, ComputerError},
        test_utils::MemoryComputer,
        tools::test::{failure, run},
    };

    fn computer(files: &[(&str, &[u8])]) -> MemoryComputer {
        let computer = MemoryComputer::new(ComputerState::Ready);
        for (path, data) in files {
            let write = computer.write(std::path::Path::new(path), data);
            futures_executor::block_on(write).unwrap();
        }
        computer
    }

    fn read(
        computer: &MemoryComputer,
        input: Value,
    ) -> Result<String, ToolError> {
        run(&ReadTool, computer, input).0
    }

    #[test]
    fn a_file_is_read_a_page_at_a_time() {
        let text = (1..=10).map(|i| format!("line {i}")).collect::<Vec<_>>();
        let text = text.join("\n");
        let computer = computer(&[("notes.txt", text.as_bytes())]);

        let all = read(&computer, json!({ "path": "notes.txt" }));
        assert_eq!(all.unwrap(), text);
        let page = read(
            &computer,
            json!({
                "path": "~/notes.txt",
                "offset": 3,
                "limit": 2,
            }),
        );
        assert_eq!(
            page.unwrap(),
            "line 3\nline 4\n\n[6 more lines in file. Use offset=5 to \
                continue.]"
        );
        let rest =
            read(&computer, json!({ "path": "notes.txt", "offset": 9.0 }));
        assert_eq!(rest.unwrap(), "line 9\nline 10");

        let beyond =
            read(&computer, json!({ "path": "notes.txt", "offset": 11 }));
        assert_eq!(
            failure(beyond),
            "Offset 11 is beyond end of file (10 lines total)"
        );
        let missing = read(&computer, json!({ "path": "gone.txt" }));
        assert!(matches!(
            missing,
            Err(ToolError::Computer(ComputerError::NotFound(_)))
        ));
        let invalid = read(&computer, json!({ "file": "notes.txt" }));
        let path = "Give `path`: Path to the file to read (relative or \
                    absolute).";
        assert_eq!(failure(invalid), path);
        let text =
            read(&computer, json!({ "path": "notes.txt", "offset": "10" }));
        let number = "Give `offset` as a number, such as 10.";
        assert_eq!(failure(text), number);
    }

    #[test]
    fn a_long_file_is_cut_with_a_note() {
        let many = (1..=2500).map(|i| format!("{i}\n")).collect::<String>();
        let wide = format!("short\n{}\nend", "x".repeat(truncate::MAX_BYTES));
        let huge = "y".repeat(truncate::MAX_BYTES + 1);
        let computer = computer(&[
            ("many.txt", many.as_bytes()),
            ("wide.txt", wide.as_bytes()),
            ("huge.txt", huge.as_bytes()),
            ("blob.bin", &[1, 0, 2]),
        ]);

        let read_many = read(&computer, json!({ "path": "many.txt" })).unwrap();
        assert!(read_many.starts_with("1\n2\n"));
        assert!(read_many.ends_with(
            "2000\n\n[Showing lines 1-2000 of 2501. Use offset=2001 to \
                continue.]"
        ));

        let read_wide = read(&computer, json!({ "path": "wide.txt" })).unwrap();
        assert_eq!(
            read_wide,
            "short\n\n[Showing lines 1-1 of 3 (50.0KB limit). Use offset=2 to \
                continue.]"
        );

        let read_huge = read(&computer, json!({ "path": "huge.txt" })).unwrap();
        assert_eq!(
            read_huge,
            "[Line 1 is 50.0KB, exceeds 50.0KB limit. Use shell: \
             sed -n '1p' huge.txt | head -c 51200]"
        );

        let read_blob = read(&computer, json!({ "path": "blob.bin" })).unwrap();
        assert_eq!(
            read_blob,
            "[blob.bin is a binary file (3B read). Use shell to inspect it.]"
        );
    }
}
