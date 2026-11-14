//! This machine as a computer, acted on as the user `botd` runs as.

use std::{
    future, io,
    ops::Range,
    path::{Path, PathBuf},
    pin::Pin,
    process::Stdio,
    task::{Context, Poll},
    time::Duration,
};

use async_trait::async_trait;
use futures_core::Stream;
use lexe_bot_core::session::ComputerState;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    process::{Child, Command},
    sync::mpsc,
};

use crate::computer::{
    Computer, ComputerError, DirEntry, EntryKind, Exec, ExecEvent, ExecStream,
    ExitStatus,
};

/// This machine. Commands run with `botd`'s environment, under the agent's
/// home directory, against which relative paths resolve.
///
/// Each command leads a session of its own, without a terminal. What it
/// leaves running in the background keeps running once it exits. On its
/// timeout, or once its stream is dropped, its process group is killed,
/// and with it all it started but what left the group, as a daemon does.
pub struct LocalComputer {
    home: PathBuf,
}

impl LocalComputer {
    pub fn new(home: PathBuf) -> Self {
        Self { home }
    }

    /// `path`, resolved against the home directory.
    fn path(&self, path: &Path) -> PathBuf {
        self.home.join(path)
    }
}

#[async_trait]
impl Computer for LocalComputer {
    fn state(&self) -> ComputerState {
        ComputerState::Ready
    }

    async fn ready(&self) -> Result<(), ComputerError> {
        Ok(())
    }

    async fn exec(&self, cmd: Exec) -> Result<ExecStream, ComputerError> {
        let Some((program, args)) = cmd.argv.split_first() else {
            return Err(ComputerError::Other("An empty command".to_owned()));
        };
        let cwd = cmd
            .cwd
            .as_deref()
            .map_or(self.home.clone(), |cwd| self.path(cwd));
        let mut command = Command::new(program);
        command
            .args(args)
            .current_dir(&cwd)
            .envs(cmd.env)
            .stdin(match cmd.stdin.is_empty() {
                true => Stdio::null(),
                false => Stdio::piped(),
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        // A session of its own: a process group, which killing it kills, and
        // no terminal, through which it could type into the one `botd` runs
        // in.
        #[cfg(unix)]
        // SAFETY: `setsid` is async-signal-safe.
        unsafe {
            command.pre_exec(|| match libc::setsid() {
                -1 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
        let mut child = command.spawn().map_err(|e| match e.kind() {
            io::ErrorKind::NotFound if !cwd.is_dir() =>
                ComputerError::NotFound(cwd),
            _ => ComputerError::Other(format!("Can't run {program}: {e}")),
        })?;

        if let Some(mut stdin) = child.stdin.take() {
            let data = cmd.stdin;
            tokio::spawn(async move {
                // A command that exits without reading it all is no error.
                let _ = stdin.write_all(&data).await;
            });
        }
        let (tx, rx) = mpsc::channel(16);
        tokio::spawn(helpers::run(child, cmd.timeout, tx));
        Ok(ExecStream::new(Events(rx)))
    }

    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<Vec<u8>, ComputerError> {
        let path = self.path(path);
        let error = |e| helpers::error(&path, e);
        let mut file = tokio::fs::File::open(&path).await.map_err(error)?;
        let mut data = Vec::new();
        match range {
            None => file.read_to_end(&mut data).await.map_err(error)?,
            Some(range) => {
                file.seek(io::SeekFrom::Start(range.start))
                    .await
                    .map_err(error)?;
                let len = range.end.saturating_sub(range.start);
                file.take(len).read_to_end(&mut data).await.map_err(error)?
            }
        };
        Ok(data)
    }

    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), ComputerError> {
        let path = self.path(path);
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| helpers::error(parent, e))?;
        }
        tokio::fs::write(&path, data)
            .await
            .map_err(|e| helpers::error(&path, e))
    }

    async fn list(&self, path: &Path) -> Result<Vec<DirEntry>, ComputerError> {
        let path = self.path(path);
        let error = |e| helpers::error(&path, e);
        let mut dir = tokio::fs::read_dir(&path).await.map_err(error)?;
        let mut entries = Vec::new();
        while let Some(entry) = dir.next_entry().await.map_err(error)? {
            // Neither follows a symlink.
            let (Ok(kind), Ok(metadata)) =
                (entry.file_type().await, entry.metadata().await)
            else {
                // Gone since it was listed.
                continue;
            };
            let kind = if kind.is_file() {
                EntryKind::File
            } else if kind.is_dir() {
                EntryKind::Dir
            } else if kind.is_symlink() {
                EntryKind::Symlink
            } else {
                EntryKind::Other
            };
            entries.push(DirEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                kind,
                size: if kind == EntryKind::File {
                    metadata.len()
                } else {
                    0
                },
            });
        }
        Ok(entries)
    }
}

/// A running command's process group, killed when dropped.
struct Group(Option<u32>);

impl Group {
    fn kill(&self) {
        helpers::kill_group(self.0);
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
    }
}

/// A command's events, as its runner sends them.
struct Events(mpsc::Receiver<ExecEvent>);

impl Stream for Events {
    type Item = ExecEvent;

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<ExecEvent>> {
        self.0.poll_recv(cx)
    }
}

mod helpers {
    use super::*;

    /// How long a command's output may go quiet, once it has exited, before
    /// it is taken to have ended, as a background process it started may
    /// hold the output open.
    const EXIT_QUIET: Duration = Duration::from_millis(100);
    /// The longest output is collected once a command has exited, as a
    /// background process may write to it for ever.
    const EXIT_GRACE: Duration = Duration::from_secs(1);

    pub(super) fn error(path: &Path, e: io::Error) -> ComputerError {
        match e.kind() {
            io::ErrorKind::NotFound => ComputerError::NotFound(path.to_owned()),
            io::ErrorKind::PermissionDenied =>
                ComputerError::PermissionDenied(path.to_owned()),
            _ => {
                let path = path.display();
                ComputerError::Other(format!("{path}: {e}"))
            }
        }
    }

    /// Sends `child`'s output to `tx` until it exits, then its exit. Kills its
    /// process group after `timeout`, or once `tx`'s receiver is gone.
    pub(super) async fn run(
        mut child: Child,
        timeout: Option<Duration>,
        tx: mpsc::Sender<ExecEvent>,
    ) {
        let mut group = Group(child.id());
        let mut stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        let deadline = async {
            match timeout {
                Some(timeout) => tokio::time::sleep(timeout).await,
                None => future::pending().await,
            }
        };
        tokio::pin!(deadline);

        let mut timed_out = false;
        let status = loop {
            tokio::select! {
                () = tx.closed() => return,
                () = &mut deadline, if !timed_out => {
                    timed_out = true;
                    group.kill();
                }
                event = output(&mut stdout, ExecEvent::Stdout) =>
                    if !send(&tx, event).await { return },
                event = output(&mut stderr, ExecEvent::Stderr) =>
                    if !send(&tx, event).await { return },
                status = child.wait() => break status,
            }
        };
        // Reaped, so dropping the group no longer kills it. Its id names no
        // other group while a process it started lives, and what it started
        // dies with it if it times out or its receiver goes before its
        // output ends. Otherwise, what it started keeps running.
        let pgid = group.0.take();
        let grace = tokio::time::sleep(EXIT_GRACE);
        tokio::pin!(grace);
        while stdout.is_some() || stderr.is_some() {
            let event = tokio::select! {
                () = tx.closed() => {
                    kill_group(pgid);
                    return;
                }
                () = &mut deadline, if !timed_out => {
                    timed_out = true;
                    kill_group(pgid);
                    break;
                }
                () = &mut grace => break,
                () = tokio::time::sleep(EXIT_QUIET) => break,
                event = output(&mut stdout, ExecEvent::Stdout) => event,
                event = output(&mut stderr, ExecEvent::Stderr) => event,
            };
            if !send(&tx, event).await {
                kill_group(pgid);
                return;
            }
        }

        let status = match status.ok().and_then(|status| status.code()) {
            Some(code) if !timed_out => ExitStatus::Code(code),
            _ => ExitStatus::Killed,
        };
        let _ = tx.send(ExecEvent::Exit(status)).await;
    }

    /// The next output from `pipe`, as `event`. Once the pipe closes, sets
    /// it to `None` and returns `None`, then pends forever.
    pub(super) async fn output(
        pipe: &mut Option<impl AsyncRead + Unpin>,
        event: fn(Vec<u8>) -> ExecEvent,
    ) -> Option<ExecEvent> {
        let Some(reader) = pipe else {
            return future::pending().await;
        };
        let mut buf = vec![0; 8192];
        match reader.read(&mut buf).await {
            Ok(0) | Err(_) => {
                *pipe = None;
                None
            }
            Ok(n) => {
                buf.truncate(n);
                Some(event(buf))
            }
        }
    }

    /// Kills the process group `pgid`, if any.
    pub(super) fn kill_group(pgid: Option<u32>) {
        #[cfg(unix)]
        if let Some(pgid) =
            pgid.and_then(|pgid| libc::pid_t::try_from(pgid).ok())
        {
            // SAFETY: Only sends a signal.
            unsafe { libc::killpg(pgid, libc::SIGKILL) };
        }
        // Elsewhere, `kill_on_drop` kills the command alone.
        #[cfg(not(unix))]
        let _ = pgid;
    }

    /// Sends `event`, if any; `false` if the receiver is gone.
    pub(super) async fn send(
        tx: &mpsc::Sender<ExecEvent>,
        event: Option<ExecEvent>,
    ) -> bool {
        match event {
            Some(event) => tx.send(event).await.is_ok(),
            None => true,
        }
    }
}

#[cfg(test)]
pub(super) mod test {
    use super::*;

    fn argv(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    pub(in crate::computer) fn sh(script: &str) -> Exec {
        Exec {
            argv: argv(&["sh", "-c", script]),
            ..Exec::default()
        }
    }

    /// Whether process `pid` has gone, waiting a while for it to.
    pub(in crate::computer) async fn gone(pid: i32) -> bool {
        for _ in 0..500 {
            // SAFETY: Signal 0 only checks that the process exists.
            if unsafe { libc::kill(pid, 0) } != 0 {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    /// Runs the checks every computer passes on `computer`, whose home is
    /// `home`, where it can run `sh`.
    pub(in crate::computer) async fn check_computer(
        computer: &dyn Computer,
        home: &Path,
    ) {
        // Output, in order, and the exit code.
        let exec = sh("echo out; echo err >&2; exit 3");
        let (stdout, stderr, status) =
            computer.exec(exec).await.unwrap().output().await;
        assert_eq!((&stdout[..], &stderr[..]), (&b"out\n"[..], &b"err\n"[..]));
        assert_eq!(status, ExitStatus::Code(3));

        // Standard input, the working directory, and the environment.
        std::fs::create_dir(home.join("sub")).unwrap();
        let exec = Exec {
            argv: argv(&["sh", "-c", "pwd; echo $GREETING; cat"]),
            cwd: Some(PathBuf::from("sub")),
            env: vec![("GREETING".to_owned(), "hello".to_owned())],
            stdin: b"piped".to_vec(),
            timeout: None,
        };
        let (stdout, _, status) =
            computer.exec(exec).await.unwrap().output().await;
        let stdout = String::from_utf8(stdout).unwrap();
        let sub = home.join("sub").canonicalize().unwrap();
        let sub = sub.display();
        assert_eq!(stdout, format!("{sub}\nhello\npiped"));
        assert_eq!(status, ExitStatus::Code(0));

        // A timeout kills it.
        let exec = Exec {
            timeout: Some(Duration::from_millis(100)),
            ..sh("echo started; sleep 30")
        };
        let (stdout, _, status) =
            computer.exec(exec).await.unwrap().output().await;
        assert_eq!(
            (&stdout[..], status),
            (&b"started\n"[..], ExitStatus::Killed)
        );

        // A program that doesn't exist.
        let exec = Exec {
            argv: argv(&["no-such-program-here"]),
            ..Exec::default()
        };
        assert!(computer.exec(exec).await.is_err());

        // Dropping the stream kills the command, and what it started.
        let exec = sh("sleep 30 & echo $!; wait");
        let mut events = computer.exec(exec).await.unwrap();
        let Some(ExecEvent::Stdout(pid)) = events.next().await else {
            panic!("No pid");
        };
        let pid = String::from_utf8(pid).unwrap().trim().parse().unwrap();
        drop(events);
        assert!(gone(pid).await, "{pid} still runs");

        // Files: written with their parents, read whole or in part, listed.
        computer
            .write(Path::new("docs/a.txt"), b"hello")
            .await
            .unwrap();
        let read = computer.read(Path::new("docs/a.txt"), None).await;
        assert_eq!(read.unwrap(), b"hello");
        let absolute = home.join("docs/a.txt");
        let read = computer.read(&absolute, Some(1..3)).await;
        assert_eq!(read.unwrap(), b"el");
        let read = computer.read(&absolute, Some(4..99)).await;
        assert_eq!(read.unwrap(), b"o");
        let missing = computer.read(Path::new("docs/b.txt"), None).await;
        assert_eq!(
            missing,
            Err(ComputerError::NotFound(home.join("docs/b.txt")))
        );

        let mut entries = computer.list(Path::new("")).await.unwrap();
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        let names = entries
            .iter()
            .map(|entry| (entry.name.as_str(), entry.kind))
            .collect::<Vec<_>>();
        assert_eq!(names, [("docs", EntryKind::Dir), ("sub", EntryKind::Dir)]);
        let entries = computer.list(Path::new("docs")).await.unwrap();
        assert_eq!(
            entries,
            [DirEntry {
                name: "a.txt".to_owned(),
                kind: EntryKind::File,
                size: 5,
            }]
        );
        assert!(computer.list(Path::new("nowhere")).await.is_err());
    }

    #[tokio::test]
    async fn the_local_computer_acts_on_this_machine() {
        let home = tempfile::tempdir().unwrap();
        let computer = LocalComputer::new(home.path().to_owned());
        assert_eq!(computer.state(), ComputerState::Ready);
        check_computer(&computer, home.path()).await;
    }

    /// A command that leaves a process in the background writing to its
    /// output ends soon after it exits. What it started dies with it if it
    /// times out then.
    #[tokio::test]
    async fn a_background_writer_doesnt_hold_the_command() {
        let home = tempfile::tempdir().unwrap();
        let computer = LocalComputer::new(home.path().to_owned());
        // The pid goes to standard error, apart from what the writer prints.
        let writer = "(while true; do echo x; sleep 0.01; done) & echo $! >&2";
        let start = std::time::Instant::now();
        let mut events = computer.exec(sh(writer)).await.unwrap();
        let pid = stderr_pid(&mut events).await;
        let (_, _, status) = events.output().await;
        assert_eq!(status, ExitStatus::Code(0));
        assert!(start.elapsed() < Duration::from_secs(3));
        // SAFETY: Only sends a signal.
        unsafe { libc::kill(pid, libc::SIGKILL) };

        let exec = Exec {
            timeout: Some(Duration::from_millis(300)),
            ..sh(writer)
        };
        let mut events = computer.exec(exec).await.unwrap();
        let pid = stderr_pid(&mut events).await;
        let (_, _, status) = events.output().await;
        assert_eq!(status, ExitStatus::Killed);
        assert!(gone(pid).await, "{pid} still runs");
    }

    /// The pid a command prints to standard error.
    async fn stderr_pid(events: &mut ExecStream) -> i32 {
        loop {
            match events.next().await {
                Some(ExecEvent::Stderr(pid)) =>
                    return String::from_utf8(pid)
                        .unwrap()
                        .trim()
                        .parse()
                        .unwrap(),
                Some(ExecEvent::Stdout(_)) => (),
                other => panic!("No pid: {other:?}"),
            }
        }
    }

    /// A command that leaves a process in the background, holding its
    /// output, still ends.
    #[tokio::test]
    async fn a_background_process_doesnt_hold_the_command() {
        let home = tempfile::tempdir().unwrap();
        let computer = LocalComputer::new(home.path().to_owned());
        let exec = sh("sleep 30 & echo $!");
        let (stdout, _, status) =
            computer.exec(exec).await.unwrap().output().await;
        assert_eq!(status, ExitStatus::Code(0));
        let pid = String::from_utf8(stdout).unwrap().trim().parse().unwrap();
        // It keeps running, as it was started to.
        // SAFETY: Signal 0 only checks that the process exists.
        assert_eq!(unsafe { libc::kill(pid, 0) }, 0);
        // SAFETY: Only sends a signal.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }

    /// A command leads a session of its own, so it has no terminal.
    #[tokio::test]
    async fn a_command_leads_its_own_session() {
        let home = tempfile::tempdir().unwrap();
        let computer = LocalComputer::new(home.path().to_owned());
        let mut events = computer.exec(sh("echo $$; sleep 30")).await.unwrap();
        let Some(ExecEvent::Stdout(pid)) = events.next().await else {
            panic!("No pid");
        };
        let pid = String::from_utf8(pid).unwrap().trim().parse().unwrap();
        // SAFETY: Only reads a process's session.
        assert_eq!(unsafe { libc::getsid(pid) }, pid);
    }
}
