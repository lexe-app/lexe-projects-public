//! Runs the host's tools: `tpm2-tools`, `cryptsetup`, `mount`, `systemctl`
//! and others.

use std::{
    process::{Output, Stdio},
    time::Duration,
};

use anyhow::{Context, anyhow};
use tokio::{io::AsyncWriteExt, process::Command};

/// Runs `cmd` with `stdin` as its input, and returns its output whatever its
/// exit status. Secrets go in `stdin`, never in arguments or files.
pub async fn output(
    mut cmd: Command,
    stdin: Option<&[u8]>,
    timeout: Duration,
) -> anyhow::Result<Output> {
    let program = program(&cmd);
    let stdin_cfg = match stdin {
        Some(_) => Stdio::piped(),
        None => Stdio::null(),
    };
    cmd.stdin(stdin_cfg)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let run = async {
        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to run {program}"))?;
        if let Some(input) = stdin {
            // Dropping the pipe closes it, which ends the input.
            let mut pipe = child.stdin.take().expect("Piped above");
            pipe.write_all(input)
                .await
                .with_context(|| format!("Failed to write to {program}"))?;
        }
        child
            .wait_with_output()
            .await
            .with_context(|| format!("Failed to wait for {program}"))
    };
    tokio::time::timeout(timeout, run)
        .await
        .with_context(|| format!("{program} timed out"))?
}

/// Runs `cmd` like [`output`] and returns its stdout, if it exits 0.
pub async fn run(
    cmd: Command,
    stdin: Option<&[u8]>,
    timeout: Duration,
) -> anyhow::Result<Vec<u8>> {
    let program = program(&cmd);
    let output = output(cmd, stdin, timeout).await?;
    if !output.status.success() {
        return Err(failed(&program, &output));
    }
    Ok(output.stdout)
}

/// The error for a command that exited with `output`'s status.
pub fn failed(program: &str, output: &Output) -> anyhow::Error {
    let status = output.status;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stderr = stderr.trim();
    anyhow!("{program} failed ({status}): {stderr}")
}

fn program(cmd: &Command) -> String {
    cmd.as_std().get_program().to_string_lossy().into_owned()
}
