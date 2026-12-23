//! `search`: the lines of files that match a pattern. The search runs on
//! the computer, with ripgrep, or with grep where it has none.

use async_trait::async_trait;
use lexe_bot_core::log::{Gate, Mode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    computer::{Computer, Exec, ExecEvent, ExitStatus},
    tools::{self, Tool, ToolContext, ToolError, args, truncate},
};

/// How many matches are shown unless the model asks for more.
const DEFAULT_LIMIT: usize = 100;
/// The most of the search's output that is read.
const MAX_OUTPUT: usize = 1 << 20;
/// The most of its errors that is read.
const MAX_ERRORS: usize = 4096;

pub struct SearchTool;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Input {
    pattern: String,
    path: Option<String>,
    glob: Option<String>,
    ignore_case: Option<bool>,
    literal: Option<bool>,
    context: Option<f64>,
    limit: Option<f64>,
}

#[async_trait]
impl Tool for SearchTool {
    fn name(&self) -> &str {
        "search"
    }

    fn description(&self) -> &str {
        "Search file contents for a pattern. Returns matching lines with file \
         paths and line numbers. Respects .gitignore. Output is truncated to \
         100 matches or 50KB (whichever is hit first). Long lines are \
         truncated to 500 chars."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "Search pattern (regex or literal string)",
                },
                "path": {
                    "type": "string",
                    "description": "Directory or file to search (default: \
                        current directory)",
                },
                "glob": {
                    "type": "string",
                    "description": "Filter files by glob pattern, e.g. '*.ts' \
                        or '**/*.spec.ts'",
                },
                "ignoreCase": {
                    "type": "boolean",
                    "description": "Case-insensitive search (default: false)",
                },
                "literal": {
                    "type": "boolean",
                    "description": "Treat pattern as literal string instead of \
                        regex (default: false)",
                },
                "context": {
                    "type": "number",
                    "description": "Number of lines to show before and after \
                        each match (default: 0)",
                },
                "limit": {
                    "type": "number",
                    "description": "Maximum number of matches to return \
                        (default: 100)",
                },
            },
            "required": ["pattern"],
        })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn needs_computer(&self) -> bool {
        true
    }

    fn runs_programs(&self) -> bool {
        true
    }

    fn snippet(&self) -> Option<&str> {
        Some("Search file contents for patterns (respects .gitignore)")
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input =
            args::read::<Input>(self, &input).map_err(ToolError::Failed)?;
        // Models send numbers as floats; a count is whole.
        let limit = input
            .limit
            .map_or(DEFAULT_LIMIT, |limit| limit.max(1.0) as usize);
        let computer = cx.computer().await?;
        let exec = Self::command(&input, computer);
        Self::search(computer, exec, limit).await
    }
}

impl SearchTool {
    /// The command that searches as `input` asks on `computer`: ripgrep
    /// where there is one, else grep, each printing a NUL after a file's
    /// name.
    fn command(input: &Input, computer: &dyn Computer) -> Exec {
        let path = input.path.as_deref().filter(|path| !path.is_empty());
        let path = tools::model_path(path.unwrap_or("."));
        let path = computer.expand_home(path);
        let path = path.to_string_lossy();
        let path = if path.is_empty() { "." } else { &path };

        let mut rg = vec![
            "rg",
            "--line-number",
            "--with-filename",
            "--no-heading",
            "--color=never",
            "--null",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
        let mut grep =
            ["grep", "-r", "-n", "-H", "--null", "--exclude-dir=.git"]
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>();
        if input.ignore_case == Some(true) {
            rg.push("-i".to_owned());
            grep.push("-i".to_owned());
        }
        match input.literal == Some(true) {
            true => {
                rg.push("-F".to_owned());
                grep.push("-F".to_owned());
            }
            false => grep.push("-E".to_owned()),
        }
        let context = input.context.filter(|lines| *lines > 0.0);
        if let Some(lines) = context.map(|lines| lines as usize) {
            rg.push(format!("--context={lines}"));
            grep.push(format!("--context={lines}"));
        }
        if let Some(glob) =
            input.glob.as_deref().filter(|glob| !glob.is_empty())
        {
            rg.push(format!("--glob={glob}"));
            grep.push(format!("--include={glob}"));
        }
        for args in [&mut rg, &mut grep] {
            args.extend(["-e", &input.pattern, "--", path].map(str::to_owned));
        }

        let quoted = |args: Vec<String>| {
            args.iter()
                .map(|arg| Self::quote(arg))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let (rg, grep) = (quoted(rg), quoted(grep));
        let script = format!(
            "if command -v rg >/dev/null 2>&1; then exec {rg}; \
             else exec {grep}; fi"
        );
        Exec {
            argv: vec!["sh".to_owned(), "-c".to_owned(), script],
            ..Exec::default()
        }
    }

    /// `arg`, quoted for `sh`.
    fn quote(arg: &str) -> String {
        let arg = arg.replace('\'', r"'\''");
        format!("'{arg}'")
    }

    /// Runs `exec`, a search, reading up to `limit` matches.
    async fn search(
        computer: &dyn Computer,
        exec: Exec,
        limit: usize,
    ) -> Result<String, ToolError> {
        let mut events = computer.exec(exec).await?;
        let mut results = Results::new(limit);
        let mut errors = Vec::new();
        // Ends early once there are more matches than wanted, which kills it.
        let status = loop {
            match events.next().await {
                Some(ExecEvent::Stdout(data)) =>
                    if !results.push(&data) {
                        break None;
                    },
                Some(ExecEvent::Stderr(data)) => {
                    let room = MAX_ERRORS.saturating_sub(errors.len());
                    errors.extend_from_slice(&data[..data.len().min(room)]);
                }
                Some(ExecEvent::Exit(status)) => break Some(status),
                None => break None,
            }
        };
        if results.lines.is_empty() {
            return match status {
                Some(ExitStatus::Code(0 | 1)) =>
                    Ok("No matches found".to_owned()),
                _ => {
                    let errors =
                        String::from_utf8_lossy(&errors).trim().to_owned();
                    let errors = match errors.is_empty() {
                        true => "The search failed".to_owned(),
                        false => errors,
                    };
                    Err(ToolError::Failed(errors))
                }
            };
        }
        Ok(results.text())
    }
}

/// A search's output so far, parsed into the lines shown.
struct Results {
    limit: usize,
    /// Bytes of a line not yet ended.
    partial: Vec<u8>,
    /// Bytes read so far.
    read: usize,
    lines: Vec<String>,
    matches: usize,
    /// Whether there were more matches than shown.
    more: bool,
    /// Whether a line was cut short.
    long_lines: bool,
}

impl Results {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            partial: Vec::new(),
            read: 0,
            lines: Vec::new(),
            matches: 0,
            more: false,
            long_lines: false,
        }
    }

    /// Adds output. Returns `false` once no more is wanted.
    fn push(&mut self, data: &[u8]) -> bool {
        self.read += data.len();
        self.partial.extend_from_slice(data);
        while let Some(end) =
            self.partial.iter().position(|byte| *byte == b'\n')
        {
            let line = self.partial.drain(..=end).collect::<Vec<_>>();
            if !self.line(&String::from_utf8_lossy(&line[..end])) {
                return false;
            }
        }
        self.read < MAX_OUTPUT
    }

    /// Adds a line of output, `path NUL number : text` for a match, or with
    /// `-` for `:` for a line of context. Returns `false` once no more is
    /// wanted.
    fn line(&mut self, line: &str) -> bool {
        // Lines without a file, such as the `--` between runs of context,
        // are skipped.
        let Some((path, rest)) = line.split_once('\0') else {
            return true;
        };
        let number_len = rest.bytes().take_while(u8::is_ascii_digit).count();
        let (number, rest) = rest.split_at(number_len);
        let (is_match, text) = match rest.split_at_checked(1) {
            Some((":", text)) => (true, text),
            Some(("-", text)) => (false, text),
            _ => return true,
        };
        if number.is_empty() {
            return true;
        }
        if is_match {
            if self.matches == self.limit {
                self.more = true;
                return false;
            }
            self.matches += 1;
        }

        let path = path.strip_prefix("./").unwrap_or(path);
        let (text, cut) =
            truncate::line(&text.replace('\r', ""), truncate::MAX_LINE_CHARS);
        self.long_lines |= cut;
        let mark = if is_match { ':' } else { '-' };
        self.lines
            .push(format!("{path}{mark}{number}{mark} {text}"));
        true
    }

    /// What the model reads, with notes on what was cut.
    fn text(&self) -> String {
        // The match limit already caps the lines.
        let kept = truncate::head(
            &self.lines.join("\n"),
            usize::MAX,
            truncate::MAX_BYTES,
        );
        let mut notes = Vec::new();
        if self.more {
            let (limit, more) = (self.limit, self.limit.saturating_mul(2));
            notes.push(format!(
                "{limit} matches limit reached. Use limit={more} for more, or \
                 refine pattern"
            ));
        }
        if kept.cut_by.is_some() || self.read >= MAX_OUTPUT {
            notes.push(format!(
                "{} limit reached",
                truncate::size(truncate::MAX_BYTES)
            ));
        }
        if self.long_lines {
            let max_chars = truncate::MAX_LINE_CHARS;
            notes.push(format!(
                "Some lines truncated to {max_chars} chars. Use read tool \
                 to see full lines"
            ));
        }
        match notes.is_empty() {
            true => kept.content,
            false => {
                let (content, notes) = (&kept.content, notes.join(". "));
                format!("{content}\n\n[{notes}]")
            }
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::session::ComputerState;

    use super::*;
    use crate::{
        computer::local::LocalComputer, test_utils::MemoryComputer,
        tools::test::failure,
    };

    fn input(json: Value) -> Input {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn output_is_parsed_and_cut() {
        let mut results = Results::new(2);
        let output =
            "a.rs\x001:fn main() {\n./b.rs\x003-  x\n--\nb.rs\x004:  y\n";
        // In pieces, as a command prints.
        let (head, tail) = output.split_at(9);
        assert!(results.push(head.as_bytes()));
        assert!(results.push(tail.as_bytes()));
        assert_eq!(
            results.text(),
            "a.rs:1: fn main() {\nb.rs-3-   x\nb.rs:4:   y"
        );
        // One more match than wanted stops it.
        assert!(!results.push(b"c.rs\x009:z\n"));
        assert!(results.text().ends_with(
            "\n\n[2 matches limit reached. Use limit=4 for more, or refine \
                pattern]"
        ));

        let mut results = Results::new(5);
        let long = format!(
            "l.txt\x001:{}\n",
            "q".repeat(truncate::MAX_LINE_CHARS + 1)
        );
        results.push(long.as_bytes());
        assert!(results.text().ends_with(
            "... [truncated]\n\n[Some lines truncated to 500 chars. Use read \
             tool to see full lines]"
        ));
    }

    #[test]
    fn arguments_are_quoted_for_the_shell() {
        assert_eq!(SearchTool::quote("it's"), r"'it'\''s'");
        let input = input(json!({
            "pattern": "a'b",
            "path": "~/src",
            "glob": "*.rs",
            "ignoreCase": true,
            "literal": true,
            "context": 2,
        }));
        let computer = MemoryComputer::new(ComputerState::Ready);
        let exec = SearchTool::command(&input, &computer);
        let script = &exec.argv[2];
        assert!(
            script.contains(
                "'rg' '--line-number' '--with-filename' '--no-heading' \
             '--color=never' '--null' '-i' '-F' '--context=2' \
             '--glob=*.rs' '-e' 'a'\\''b' '--' 'src'"
            ),
            "{script}"
        );
        assert!(script.contains("'--include=*.rs' '-e' 'a'\\''b' '--' 'src'"));
    }

    /// The real thing, with ripgrep if this machine has it, and with grep.
    #[tokio::test]
    async fn files_are_searched_on_the_computer() {
        let home = tempfile::tempdir().unwrap();
        let computer = LocalComputer::new(home.path().to_owned());
        let files = [
            ("src/main.rs", "fn main() {\n    println!(\"Hello\");\n}\n"),
            ("notes.txt", "hello world\nbye\n"),
        ];
        for (path, text) in files {
            computer
                .write(std::path::Path::new(path), text.as_bytes())
                .await
                .unwrap();
        }
        /// Searches as `json` asks, with `PATH` set to `path_env`.
        async fn search_with(
            computer: &dyn Computer,
            json: Value,
            path_env: Option<&str>,
        ) -> Result<String, ToolError> {
            let mut exec = SearchTool::command(&input(json), computer);
            if let Some(path_env) = path_env {
                exec.env.push(("PATH".to_owned(), path_env.to_owned()));
            }
            SearchTool::search(computer, exec, DEFAULT_LIMIT).await
        }
        let search = |json, path_env| search_with(&computer, json, path_env);

        // With grep alone.
        let grep = Some("/usr/bin:/bin");
        for path_env in [None, grep] {
            let found = search(
                json!({ "pattern": "hello", "ignoreCase": true }),
                path_env,
            );
            let mut lines = found.await.unwrap();
            let mut sorted = lines.lines().collect::<Vec<_>>();
            sorted.sort_unstable();
            lines = sorted.join("\n");
            assert_eq!(
                lines,
                "notes.txt:1: hello world\nsrc/main.rs:2:     \
                    println!(\"Hello\");"
            );

            for path in ["notes.txt", "~/notes.txt"] {
                let found =
                    search(json!({ "pattern": "bye", "path": path }), path_env);
                assert_eq!(found.await.unwrap(), "notes.txt:2: bye");
            }
            let found = search(json!({ "pattern": "nothing here" }), path_env);
            assert_eq!(found.await.unwrap(), "No matches found");
            let found =
                search(json!({ "pattern": "x", "path": "gone" }), path_env);
            assert!(!failure(found.await).is_empty());
        }
    }
}
