//! `shell`: a bash command, whose output streams as it prints.

use std::{fmt::Display, time::Duration};

use async_trait::async_trait;
use lexe_bot_core::log::{Gate, Mode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    computer::{Exec, ExecEvent, ExecStream, ExitStatus},
    tools::{
        Tool, ToolContext, ToolError, args, changes,
        truncate::{self, Limit},
    },
};

/// How much of a command's output is kept, of which the model reads the
/// end.
const KEEP: usize = 4 << 20;
/// The longest timeout, as Pi takes it.
const MAX_TIMEOUT_SECS: f64 = 2_147_483.647;

pub struct ShellTool;

/// `shell`, each of whose commands is a private one ([`Exec::private`]).
pub struct PrivateShellTool;

impl ShellTool {
    /// The line that ends a non-zero exit's result, which the client reads.
    fn exited(code: impl Display) -> String {
        format!("Command exited with code {code}")
    }
}

#[derive(Deserialize)]
struct Input {
    command: String,
    timeout: Option<f64>,
}

#[async_trait]
impl Tool for ShellTool {
    fn name(&self) -> &str {
        "shell"
    }

    fn description(&self) -> &str {
        "Execute a bash command. It starts in the home directory, unless the \
         prompt names another folder for commands. Returns stdout and \
         stderr. Output is truncated to last 2000 lines or 50KB (whichever \
         is hit first). Optionally provide a timeout in seconds. The exit \
         status is reported for you: a command that exits non-zero has the \
         line \"Command exited with code N\" after its output, and one that \
         exits 0 has no such line. Never append `echo $?` or anything else \
         to a command to learn its status."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "Shell command to execute",
                },
                "timeout": {
                    "type": "number",
                    "description": "Timeout in seconds (optional, no default \
                        timeout)",
                },
            },
            "required": ["command"],
        })
    }

    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        changes(mode)
    }

    fn needs_computer(&self) -> bool {
        true
    }

    fn runs_programs(&self) -> bool {
        true
    }

    fn snippet(&self) -> Option<&str> {
        Some("Execute bash commands (ls, grep, find, etc.)")
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let exec = Exec {
            env: cx.env().to_vec(),
            ..Exec::default()
        };
        Self::execute(exec, &input, cx).await
    }
}

#[async_trait]
impl Tool for PrivateShellTool {
    fn name(&self) -> &str {
        ShellTool.name()
    }

    fn description(&self) -> &str {
        "Execute a bash command that leaves nothing behind. It starts in the \
         home directory, unless the prompt names another folder for \
         commands, and reads what you can read, but it can't change, make or \
         delete a file there. It writes only to /tmp, which is in memory, \
         starts empty for each command, and is gone when the command ends, \
         with every process it started. So do the work that shares a \
         temporary file in one command, and run nothing in the background \
         for later. To keep a file the user asked for, print what it holds \
         and use the write tool. A program that must install something or \
         save its settings fails here. Returns stdout and stderr. Output is \
         truncated to last 2000 lines or 50KB (whichever is hit first). \
         Optionally provide a timeout in seconds. The exit status is \
         reported for you: a command that exits non-zero has the line \
         \"Command exited with code N\" after its output, and one that exits \
         0 has no such line."
    }

    fn schema(&self) -> Value {
        ShellTool.schema()
    }

    fn gate(&self, mode: Mode, input: &Value) -> Option<Gate> {
        ShellTool.gate(mode, input)
    }

    fn needs_computer(&self) -> bool {
        ShellTool.needs_computer()
    }

    fn runs_programs(&self) -> bool {
        ShellTool.runs_programs()
    }

    fn snippet(&self) -> Option<&str> {
        ShellTool.snippet()
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let exec = Exec {
            env: Self::ENV
                .map(|(name, dir)| (name.to_owned(), dir.to_owned()))
                .to_vec(),
            private: true,
            ..Exec::default()
        };
        ShellTool::execute(exec, &input, cx).await
    }
}

impl PrivateShellTool {
    /// Where programs put what they would keep elsewhere.
    const ENV: [(&str, &str); 4] = [
        ("TMPDIR", "/tmp"),
        ("XDG_CACHE_HOME", "/tmp"),
        ("XDG_RUNTIME_DIR", "/tmp"),
        ("XDG_STATE_HOME", "/tmp"),
    ];
}

impl ShellTool {
    /// Runs the command that `input` gives as `exec` says.
    async fn execute(
        exec: Exec,
        input: &Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let Input { command, timeout } =
            args::read(&Self, input).map_err(ToolError::Failed)?;
        let duration = match timeout {
            None => None,
            Some(secs) if secs.is_finite() && secs > 0.0 =>
                Some(Duration::from_secs_f64(secs.min(MAX_TIMEOUT_SECS))),
            Some(_) => {
                let msg = "Invalid timeout: must be a finite number of seconds";
                return Err(ToolError::Failed(msg.to_owned()));
            }
        };
        let exec = Exec {
            argv: vec!["bash".to_owned(), "-c".to_owned(), command],
            timeout: duration,
            ..exec
        };
        let mut events = cx.computer().await?.exec(exec).await?;

        let mut output = Output::default();
        // Events that end without the exit, as a runner that failed leaves
        // them, say no status.
        let status = loop {
            match events.next().await {
                Some(ExecEvent::Stdout(data) | ExecEvent::Stderr(data)) => {
                    cx.output(&String::from_utf8_lossy(&data));
                    output.push(&data);
                }
                Some(ExecEvent::Exit(status)) => break Some(status),
                None => break None,
            }
        };

        let text = output.text();
        let status = match (status, timeout) {
            (Some(ExitStatus::Code(0)), _) if text.is_empty() =>
                return Ok("(no output)".to_owned()),
            (Some(ExitStatus::Code(0)), _) => return Ok(text),
            (Some(ExitStatus::Code(code)), _) => Self::exited(code),
            (Some(ExitStatus::Killed), Some(secs)) =>
                format!("Command timed out after {secs} seconds"),
            (Some(ExitStatus::Killed), None) => "Command was killed".to_owned(),
            (None, _) => ExecStream::NO_EXIT.to_owned(),
        };
        let text = match text.is_empty() {
            true => status,
            false => format!("{text}\n\n{status}"),
        };
        Err(ToolError::Failed(text))
    }
}

/// A command's output: its last bytes, and the lines and bytes before them.
#[derive(Default)]
struct Output {
    kept: Vec<u8>,
    dropped_lines: usize,
    dropped_bytes: usize,
    /// Whether a NUL byte came, which makes it binary.
    binary: bool,
}

impl Output {
    fn push(&mut self, data: &[u8]) {
        self.binary |= data.contains(&0);
        self.kept.extend_from_slice(data);
        if self.kept.len() > KEEP {
            let cut = self.kept.len() - KEEP / 2;
            self.dropped_bytes += cut;
            let dropped = self.kept.drain(..cut);
            self.dropped_lines += dropped.filter(|byte| *byte == b'\n').count();
        }
    }

    /// What the model reads: the last lines that fit, with a note on what
    /// was cut; or, for binary output, its size.
    fn text(&self) -> String {
        if self.binary {
            let size = truncate::size(self.dropped_bytes + self.kept.len());
            return format!("[Binary output: {size}]");
        }
        let text = String::from_utf8_lossy(&self.kept);
        let kept =
            truncate::tail(&text, truncate::MAX_LINES, truncate::MAX_BYTES);
        let Some(cut_by) = kept.cut_by else {
            return kept.content.trim_end_matches('\n').to_owned();
        };
        let end = self.dropped_lines + kept.total_lines;
        let start = end + 1 - kept.output_lines;
        let note = if kept.last_line_partial {
            let line = text.trim_end_matches('\n').rsplit('\n').next();
            let line = truncate::size(line.unwrap_or_default().len());
            let shown = truncate::size(kept.output_bytes);
            format!("[Showing last {shown} of line {end} (line is {line}).]")
        } else {
            match cut_by {
                Limit::Lines =>
                    format!("[Showing lines {start}-{end} of {end}.]"),
                Limit::Bytes => format!(
                    "[Showing lines {start}-{end} of {end} ({} limit).]",
                    truncate::size(truncate::MAX_BYTES)
                ),
            }
        };
        let content = &kept.content;
        format!("{content}\n\n{note}")
    }
}

#[cfg(test)]
mod test {
    use std::path::Path;

    use futures_executor::block_on;
    use lexe_bot_core::{ids::NodeId, session::ComputerState};
    use lexe_byte_array::ByteArray;

    use super::*;
    use crate::{
        computer::local::LocalComputer,
        test_utils::{ExecOutput, MemoryComputer, RecordingSink},
        tools::test::{failure, run},
    };

    fn output(stdout: &str, status: ExitStatus) -> ExecOutput {
        ExecOutput {
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
            status,
        }
    }

    #[test]
    fn a_command_runs_with_bash() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        computer
            .on_exec(|exec| output(&exec.argv.join(" "), ExitStatus::Code(0)));
        let (result, streamed) =
            run(&ShellTool, &computer, json!({ "command": "ls -a" }));
        assert_eq!(result.unwrap(), "bash -c ls -a");
        assert_eq!(streamed, "bash -c ls -a");

        let input = json!({ "command": "sleep 9", "timeout": 1.5 });
        run(&ShellTool, &computer, input).0.unwrap();
        let timeout = computer.execs()[1].timeout;
        assert_eq!(timeout, Some(Duration::from_millis(1500)));
        let input = json!({ "command": "sleep 9", "timeout": -1 });
        let (result, _) = run(&ShellTool, &computer, input);
        assert!(failure(result).starts_with("Invalid timeout"));
    }

    /// What a tool that wraps `shell` sets in the environment goes to that
    /// call's command alone, and its `Debug` shows the names alone.
    #[test]
    fn a_calls_environment_goes_to_its_command() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        computer.on_exec(|_| output("", ExitStatus::Code(0)));
        let mut sink = RecordingSink::default();
        let item = NodeId::from_array([9; 16]);
        let env = vec![("STRIPE_KEY".to_owned(), "sk_test_4eC39H".to_owned())];
        let mut cx = ToolContext::new(&computer, &mut sink, item);
        cx.set_env(env.clone());
        let input = json!({ "command": "true" });
        block_on(ShellTool.run(input.clone(), &mut cx)).unwrap();
        run(&ShellTool, &computer, input).0.unwrap();

        let execs = computer.execs();
        assert_eq!(execs[0].env, env);
        assert_eq!(execs[1].env, []);
        let shown = format!("{:?}", execs[0]);
        assert!(shown.contains(r#"env: ["STRIPE_KEY"]"#), "{shown}");
        assert!(!shown.contains("sk_test"), "{shown}");
    }

    /// A private shell's command is a private one, whose programs are told
    /// of no place but `/tmp`, and a computer without a sandbox refuses it.
    #[test]
    fn a_private_command_says_so() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        let input = json!({ "command": "ls", "timeout": 2 });
        run(&PrivateShellTool, &computer, input.clone()).0.unwrap();
        run(&ShellTool, &computer, input).0.unwrap();
        let execs = computer.execs();
        assert!(execs[0].private && !execs[1].private);
        assert!(execs[0].env.iter().all(|(_, dir)| dir == "/tmp"));
        let same = Exec {
            env: Vec::new(),
            private: false,
            ..execs[0].clone()
        };
        assert_eq!(same, execs[1]);
    }

    #[tokio::test]
    async fn a_computer_without_a_sandbox_runs_no_private_command() {
        let home = tempfile::tempdir().unwrap();
        let computer = LocalComputer::new(home.path().to_owned());
        let mut sink = RecordingSink::default();
        let item = NodeId::from_array([1; 16]);
        let mut cx = ToolContext::new(&computer, &mut sink, item);
        let input = json!({ "command": "echo hi > a.txt" });
        let refused = PrivateShellTool.run(input, &mut cx).await.unwrap_err();
        assert!(refused.to_string().contains("only a sandbox"), "{refused}");
        assert!(!home.path().join("a.txt").exists());
    }

    /// The description says the exit status is reported, in the line the
    /// result gives, so that the model adds nothing to a command to learn
    /// it.
    #[test]
    fn the_description_says_the_status_is_reported() {
        let line = ShellTool::exited("N");
        let said = format!(
            "Execute a bash command. It starts in the home directory, unless \
             the prompt names another folder for commands. Returns stdout \
             and stderr. Output is truncated to last 2000 lines or 50KB \
             (whichever is hit first). Optionally provide a timeout in \
             seconds. The exit status is reported for you: a command that \
             exits non-zero has the line \"{line}\" after its output, and \
             one that exits 0 has no such line. Never append `echo $?` or \
             anything else to a command to learn its status."
        );
        assert_eq!(ShellTool.description(), said);
    }

    #[test]
    fn a_failed_command_says_how_it_ended() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        computer.on_exec(|exec| match exec.timeout {
            Some(_) => output("", ExitStatus::Killed),
            None => output("oops\n", ExitStatus::Code(2)),
        });
        let (result, _) = run(&ShellTool, &computer, json!({ "command": "x" }));
        assert_eq!(failure(result), "oops\n\nCommand exited with code 2");
        let input = json!({ "command": "x", "timeout": 0.5 });
        let (result, _) = run(&ShellTool, &computer, input);
        assert_eq!(failure(result), "Command timed out after 0.5 seconds");

        computer.on_exec(|_| output("", ExitStatus::Code(0)));
        let (result, _) = run(&ShellTool, &computer, json!({ "command": "x" }));
        assert_eq!(result.unwrap(), "(no output)");
    }

    /// A command whose runner failed, so that its events end without its
    /// exit, fails saying so, whether or not it had a timeout.
    #[test]
    fn a_command_whose_runner_failed_says_so() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        computer.on_exec(|_| output("partial\n", ExitStatus::Code(0)));
        computer.lose_exits(true);
        let inputs = [
            json!({ "command": "x" }),
            json!({ "command": "x", "timeout": 5 }),
        ];
        let failed = "partial\n\nThe command's runner failed; its exit status \
                      is unknown.";
        for input in inputs {
            let (result, _) = run(&ShellTool, &computer, input);
            assert_eq!(failure(result), failed);
        }
    }

    #[test]
    fn long_output_keeps_its_end() {
        let mut output = Output::default();
        for i in 1..=2500 {
            output.push(format!("{i}\n").as_bytes());
        }
        let text = output.text();
        assert!(text.starts_with("501\n502\n"), "{}", &text[..20]);
        assert!(text.ends_with("2500\n\n[Showing lines 501-2500 of 2500.]"));

        // Past what is kept, lines are still counted.
        let mut output = Output::default();
        let line = format!("{}\n", "z".repeat(1023));
        for _ in 0..(KEEP / 1024 + 10) {
            output.push(line.as_bytes());
        }
        let lines = KEEP / 1024 + 10;
        let first = lines - 49;
        let note = format!(
            "[Showing lines {first}-{lines} of {lines} (50.0KB limit).]"
        );
        assert!(output.text().ends_with(&note), "{note}");

        let mut output = Output::default();
        output.push(
            format!("start\n{}", "w".repeat(truncate::MAX_BYTES + 5))
                .as_bytes(),
        );
        assert!(output.text().ends_with(
            "\n\n[Showing last 50.0KB of line 2 (line is 50.0KB).]"
        ));
    }

    #[test]
    fn binary_output_is_reported_with_its_size() {
        let mut output = Output::default();
        output.push(b"text, then ");
        output.push(&[0; 50 * 1024]);
        assert_eq!(output.text(), "[Binary output: 50.0KB]");
    }

    /// The real thing: standard error comes with standard output.
    #[tokio::test]
    async fn a_command_runs_on_this_machine() {
        let home = tempfile::tempdir().unwrap();
        let computer = LocalComputer::new(home.path().to_owned());
        let input =
            json!({ "command": "echo hi > a.txt; cat a.txt nope 2>&1" });
        let mut sink = crate::test_utils::RecordingSink::default();
        let item = NodeId::from_array([1; 16]);
        let mut cx = ToolContext::new(&computer, &mut sink, item);
        let result = ShellTool.run(input, &mut cx).await;
        let text = failure(result);
        assert!(text.starts_with("hi\ncat: nope"), "{text}");
        assert!(text.ends_with("Command exited with code 1"), "{text}");
        assert!(Path::new(&home.path().join("a.txt")).exists());
    }
}
