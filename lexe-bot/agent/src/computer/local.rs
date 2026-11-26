//! This machine as a computer, acted on as the user `lexebot` runs as.

use std::{
    env,
    ffi::{OsStr, OsString},
    fs::File,
    future,
    io::{self, Read, Seek, Write},
    ops::Range,
    os::fd::{AsFd, OwnedFd},
    path::{Component, Path, PathBuf},
    pin::Pin,
    process::Stdio,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

use async_trait::async_trait;
use futures_core::Stream;
use lexe_bot_core::session::ComputerState;
use rustix::{
    fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags},
    io::Errno,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
    sync::mpsc,
};

use crate::computer::{
    Computer, ComputerError, DirEntry, Disk, EntryKind, Exec, ExecEvent,
    ExecStream, ExitStatus, FileRead,
};

/// This machine. Commands run with `lexebot`'s environment, under the agent's
/// home directory, against which relative paths resolve.
///
/// Each command leads a session of its own, without a terminal. What it
/// leaves running in the background keeps running once it exits. On its
/// timeout, or once its stream is dropped, its process group is killed,
/// and with it all it started but what left the group, as a daemon does.
/// A sandbox changes none of this.
pub struct LocalComputer {
    home: PathBuf,
    fence: Arc<Fence>,
}

/// What keeps a local computer's calls out of places.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Fence {
    /// The places file calls refuse, by the real path of what each opens.
    pub protected: Vec<Protected>,
    /// The program, with its arguments, that runs each command in a
    /// sandbox, the command's program and arguments following them. Empty
    /// to run commands as they are.
    pub sandbox: Vec<String>,
    /// Variables each command in the sandbox runs with, over `lexebot`'s own.
    pub env: Vec<(String, String)>,
}

/// A place the agent's file calls can't reach, or can only read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Protected {
    /// Its real path, as a file opened there reports it.
    pub path: PathBuf,
    pub access: Access,
}

/// What file calls may do in a protected place.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Access {
    /// Neither read, listed nor written.
    None,
    /// Read and list, but not write.
    Read,
}

impl LocalComputer {
    pub fn new(home: PathBuf) -> Self {
        Self::fenced(home, Fence::default())
    }

    pub fn fenced(home: PathBuf, fence: Fence) -> Self {
        Self {
            home,
            fence: Arc::new(fence),
        }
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
        let failed = |e: io::Error| match e.kind() {
            io::ErrorKind::NotFound if !cwd.is_dir() =>
                ComputerError::NotFound(cwd.clone()),
            _ => ComputerError::Other(format!("Can't run {program}: {e}")),
        };
        let mut command = match self.fence.sandbox.split_first() {
            None => Command::new(program),
            Some((sandbox, sandbox_args)) => {
                // Found here, as the sandbox would report a program it can't
                // find as its own failure.
                let found =
                    helpers::find(program, &cmd.env, &cwd).map_err(failed)?;
                let mut command = Command::new(sandbox);
                command.args(sandbox_args).arg(found).envs(
                    self.fence.env.iter().map(|(key, value)| (key, value)),
                );
                command
            }
        };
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
        // no terminal, through which it could type into the one `lexebot` runs
        // in.
        // SAFETY: `setsid` is async-signal-safe.
        unsafe {
            command.pre_exec(|| match libc::setsid() {
                -1 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
        let mut child = command.spawn().map_err(failed)?;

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
    ) -> Result<FileRead, ComputerError> {
        let fence = self.fence.clone();
        helpers::blocking(self.path(path), move |path| {
            let mut file = fence.open(path)?;
            let mut data = Vec::new();
            match range {
                None => file.read_to_end(&mut data)?,
                Some(range) => {
                    file.seek(io::SeekFrom::Start(range.start))?;
                    let len = range.end.saturating_sub(range.start);
                    (&file).take(len).read_to_end(&mut data)?
                }
            };
            let size = file.metadata()?.len();
            Ok(FileRead { data, size })
        })
        .await
    }

    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), ComputerError> {
        let (fence, data) = (self.fence.clone(), data.to_vec());
        helpers::blocking(self.path(path), move |path| {
            fence.create(path)?.write_all(&data)
        })
        .await
    }

    async fn list(&self, path: &Path) -> Result<Vec<DirEntry>, ComputerError> {
        let fence = self.fence.clone();
        helpers::blocking(self.path(path), move |path| fence.list(path)).await
    }

    async fn disk(&self) -> Result<Disk, ComputerError> {
        helpers::blocking(self.home.clone(), |home| {
            let stat = rustix::fs::statvfs(home)?;
            Ok(Disk {
                total_bytes: stat.f_blocks * stat.f_frsize,
                free_bytes: stat.f_bavail * stat.f_frsize,
            })
        })
        .await
    }
}

/// File calls, each refused by what it opens: a link swapped in after a
/// check can't lead one elsewhere, as nothing is checked by name.
impl Fence {
    /// The file or directory at `path`, opened to read.
    fn open(&self, path: &Path) -> io::Result<File> {
        let file = File::open(path)?;
        self.check(&file, None, false)?;
        Ok(file)
    }

    /// The file at `path`, opened to write and emptied: created, with the
    /// directories it needs, if missing.
    fn create(&self, path: &Path) -> io::Result<File> {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        else {
            return Err(io::ErrorKind::IsADirectory.into());
        };
        let dir = self.dir(parent)?;
        // A file that is there is opened, and checked, before it is emptied.
        // One that isn't is created in the checked directory, never through
        // a link. Another process may create it in between, so twice.
        for _ in 0..2 {
            let flags = OFlags::WRONLY | OFlags::CLOEXEC;
            match rustix::fs::openat(&dir, name, flags, Mode::empty()) {
                Ok(fd) => {
                    self.check(&fd, None, true)?;
                    let file = File::from(fd);
                    file.set_len(0)?;
                    return Ok(file);
                }
                Err(Errno::NOENT) => (),
                Err(e) => return Err(e.into()),
            }
            self.check(&dir, Some(name), true)?;
            let flags =
                flags | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW;
            match rustix::fs::openat(&dir, name, flags, helpers::MODE_FILE) {
                Ok(fd) => return Ok(File::from(fd)),
                Err(Errno::EXIST) => (),
                Err(e) => return Err(e.into()),
            }
        }
        Err(io::Error::other("A link to a file that doesn't exist"))
    }

    /// The directory at `path`, opened, with each directory it lacks
    /// created.
    fn dir(&self, path: &Path) -> io::Result<OwnedFd> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let mut dir = rustix::fs::openat(CWD, ".", flags, Mode::empty())?;
        for component in path.components() {
            let name = match component {
                Component::RootDir => OsStr::new("/"),
                Component::ParentDir => OsStr::new(".."),
                Component::Normal(name) => name,
                Component::CurDir | Component::Prefix(_) => continue,
            };
            dir = match rustix::fs::openat(&dir, name, flags, Mode::empty()) {
                Err(Errno::NOENT) => {
                    self.check(&dir, Some(name), true)?;
                    match rustix::fs::mkdirat(&dir, name, helpers::MODE_DIR) {
                        Ok(()) | Err(Errno::EXIST) => (),
                        Err(e) => return Err(e.into()),
                    }
                    rustix::fs::openat(&dir, name, flags, Mode::empty())?
                }
                opened => opened?,
            };
        }
        Ok(dir)
    }

    /// What the directory at `path` holds.
    fn list(&self, path: &Path) -> io::Result<Vec<DirEntry>> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let dir = rustix::fs::openat(CWD, path, flags, Mode::empty())?;
        self.check(&dir, None, false)?;
        let mut entries = Vec::new();
        for entry in Dir::read_from(&dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if [&b"."[..], b".."].contains(&name.to_bytes()) {
                continue;
            }
            let flags = AtFlags::SYMLINK_NOFOLLOW;
            let Ok(stat) = rustix::fs::statat(&dir, name, flags) else {
                // Gone since it was listed.
                continue;
            };
            let kind = match FileType::from_raw_mode(stat.st_mode) {
                FileType::RegularFile => EntryKind::File,
                FileType::Directory => EntryKind::Dir,
                FileType::Symlink => EntryKind::Symlink,
                _ => EntryKind::Other,
            };
            entries.push(DirEntry {
                name: String::from_utf8_lossy(name.to_bytes()).into_owned(),
                kind,
                size: match kind {
                    EntryKind::File => u64::try_from(stat.st_size).unwrap_or(0),
                    _ => 0,
                },
            });
        }
        Ok(entries)
    }

    /// Refuses what `opened` is, or its entry `name`, if a protected place
    /// keeps it from being read, or written if `write`.
    fn check(
        &self,
        opened: impl AsFd,
        name: Option<&OsStr>,
        write: bool,
    ) -> io::Result<()> {
        if self.protected.is_empty() {
            return Ok(());
        }
        let mut real = helpers::real_path(opened)?;
        if let Some(name) = name {
            real.push(name);
        }
        let refused = self.protected.iter().any(|place| {
            real.starts_with(&place.path)
                && (write || place.access == Access::None)
        });
        match refused {
            true => Err(io::ErrorKind::PermissionDenied.into()),
            false => Ok(()),
        }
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
    /// A created file's and directory's modes, before the umask.
    pub(super) const MODE_FILE: Mode = Mode::from_raw_mode(0o666);
    pub(super) const MODE_DIR: Mode = Mode::from_raw_mode(0o777);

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

    /// Runs `call` on `path` on a thread that may block.
    pub(super) async fn blocking<T: Send + 'static>(
        path: PathBuf,
        call: impl FnOnce(&Path) -> io::Result<T> + Send + 'static,
    ) -> Result<T, ComputerError> {
        let call = move || call(&path).map_err(|e| error(&path, e));
        tokio::task::spawn_blocking(call).await.map_err(|e| {
            ComputerError::Other(format!("A file call failed: {e}"))
        })?
    }

    /// The real path of what `fd` opened, as the system reports it.
    #[cfg(target_os = "macos")]
    pub(super) fn real_path(fd: impl AsFd) -> io::Result<PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        let path = rustix::fs::getpath(fd)?;
        Ok(PathBuf::from(OsString::from_vec(path.into_bytes())))
    }

    /// The real path of what `fd` opened, as the system reports it.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn real_path(fd: impl AsFd) -> io::Result<PathBuf> {
        use std::os::fd::AsRawFd;
        let fd = fd.as_fd().as_raw_fd();
        std::fs::read_link(format!("/proc/self/fd/{fd}"))
    }

    /// The file `execvp` would run for `program`, given the environment
    /// `env` sets and the working directory `cwd`: the path itself if it has
    /// a slash, otherwise the first of its name on the `PATH`.
    pub(super) fn find(
        program: &str,
        env: &[(String, String)],
        cwd: &Path,
    ) -> io::Result<PathBuf> {
        let runnable = |file: &Path| {
            file.is_file()
                && rustix::fs::access(file, rustix::fs::Access::EXEC_OK).is_ok()
        };
        if program.contains('/') {
            let file = cwd.join(program);
            return match runnable(&file) {
                true => Ok(file),
                false => Err(io::ErrorKind::NotFound.into()),
            };
        }
        let path = env
            .iter()
            .rfind(|(name, _)| name == "PATH")
            .map(|(_, path)| OsString::from(path))
            .or_else(|| env::var_os("PATH"))
            .unwrap_or_default();
        env::split_paths(&path)
            .map(|dir| cwd.join(dir).join(program))
            .find(|file| runnable(file))
            .ok_or_else(|| io::ErrorKind::NotFound.into())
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
        if let Some(pgid) =
            pgid.and_then(|pgid| libc::pid_t::try_from(pgid).ok())
        {
            // SAFETY: Only sends a signal.
            unsafe { libc::killpg(pgid, libc::SIGKILL) };
        }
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
mod test {
    use std::{
        fs,
        os::unix::fs::symlink,
        sync::atomic::{AtomicBool, Ordering},
        thread,
    };

    use super::*;
    use crate::test_utils::checks::{self, argv, sh};

    fn denied<T>(result: Result<T, ComputerError>) -> bool {
        matches!(result, Err(ComputerError::PermissionDenied(_)))
    }

    #[tokio::test]
    async fn the_local_computer_acts_on_this_machine() {
        let home = tempfile::tempdir().unwrap();
        let computer = LocalComputer::new(home.path().to_owned());
        assert_eq!(computer.state(), ComputerState::Ready);
        checks::check_computer(&computer, home.path()).await;
        checks::check_descendants(&computer).await;
    }

    /// A sandbox runs each command, and the computer works as it does
    /// without one.
    #[tokio::test]
    async fn a_sandbox_runs_each_command() {
        let home = tempfile::tempdir().unwrap();
        // A sandbox that only marks what it runs.
        let fence = Fence {
            protected: Vec::new(),
            sandbox: argv(&["/usr/bin/env", "SANDBOXED=yes"]),
            env: vec![("FENCED".to_owned(), "too".to_owned())],
        };
        let computer = LocalComputer::fenced(home.path().to_owned(), fence);
        let exec = sh("echo $SANDBOXED $FENCED");
        let (stdout, _, _) = computer.exec(exec).await.unwrap().output().await;
        assert_eq!(stdout, b"yes too\n");
        checks::check_computer(&computer, home.path()).await;
        checks::check_descendants(&computer).await;
    }

    /// A command leads a session of its own, so it has no terminal.
    #[tokio::test]
    async fn a_command_leads_its_own_session() {
        let home = tempfile::tempdir().unwrap();
        let computer = LocalComputer::new(home.path().to_owned());
        let mut events = computer.exec(sh("echo $$; sleep 30")).await.unwrap();
        let pid = checks::pid(&mut events, false).await;
        // SAFETY: Only reads a process's session.
        assert_eq!(unsafe { libc::getsid(pid) }, pid);
    }

    /// File calls refuse a protected place, and writing to a place that may
    /// only be read, however the path gets there. Elsewhere they go
    /// through.
    #[tokio::test]
    async fn protected_places_are_refused() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let (hidden, read_only) = (home.join("hidden"), home.join("ro"));
        fs::create_dir_all(hidden.join("sub")).unwrap();
        fs::create_dir(&read_only).unwrap();
        fs::write(hidden.join("key"), "the key").unwrap();
        fs::write(read_only.join("plist"), "kept").unwrap();
        symlink(&hidden, home.join("to-hidden")).unwrap();
        symlink(hidden.join("key"), home.join("to-key")).unwrap();
        symlink(&read_only, home.join("to-ro")).unwrap();
        symlink(read_only.join("plist"), home.join("to-plist")).unwrap();
        symlink(read_only.join("new"), home.join("to-nothing")).unwrap();
        let fence = Fence {
            protected: vec![
                Protected {
                    path: hidden.clone(),
                    access: Access::None,
                },
                Protected {
                    path: read_only.clone(),
                    access: Access::Read,
                },
            ],
            ..Fence::default()
        };
        let computer = LocalComputer::fenced(home.clone(), fence);

        let key = hidden.join("key");
        let files =
            ["hidden/key", "to-key", "to-hidden/key", "hidden/sub/../key"];
        for file in files.iter().map(Path::new).chain([key.as_path()]) {
            assert!(denied(computer.read(file, None).await), "{file:?}");
            assert!(denied(computer.write(file, b"x").await), "{file:?}");
        }
        for new in ["hidden/new", "to-hidden/new", "hidden/made/new"] {
            let new = Path::new(new);
            assert!(denied(computer.write(new, b"x").await), "{new:?}");
        }
        for dir in ["hidden", "to-hidden", "hidden/sub", "hidden/sub/.."] {
            let dir = Path::new(dir);
            assert!(denied(computer.list(dir).await), "{dir:?}");
        }

        for file in ["ro/plist", "to-plist", "to-ro/plist"] {
            let file = Path::new(file);
            let read = computer.read(file, None).await;
            assert_eq!(read.unwrap().data, b"kept", "{file:?}");
            assert!(denied(computer.write(file, b"x").await), "{file:?}");
        }
        for new in ["ro/new", "to-ro/new", "ro/made/new"] {
            let new = Path::new(new);
            assert!(denied(computer.write(new, b"x").await), "{new:?}");
        }
        // A link to nothing there isn't followed to create it.
        let path = Path::new("to-nothing");
        assert!(computer.write(path, b"x").await.is_err());
        for dir in ["ro", "to-ro"] {
            let listed = computer.list(Path::new(dir)).await.unwrap();
            assert_eq!(listed.len(), 1, "{dir}");
        }

        assert_eq!(fs::read_to_string(&key).unwrap(), "the key");
        assert_eq!(fs::read(read_only.join("plist")).unwrap(), b"kept");
        let made = ["hidden/new", "hidden/made", "ro/new", "ro/made"];
        for made in made.map(|made| home.join(made)) {
            assert!(!made.exists(), "{made:?}");
        }

        computer.write(Path::new("a/b.txt"), b"hi").await.unwrap();
        let read = computer.read(Path::new("a/b.txt"), None).await;
        assert_eq!(read.unwrap().data, b"hi");
        assert!(computer.list(Path::new("")).await.is_ok());
    }

    /// A link to a protected file, swapped in and out for a plain file as
    /// calls are made on it, never leads one in.
    #[tokio::test]
    async fn a_link_swapped_in_leads_nowhere() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let hidden = home.join("hidden");
        fs::create_dir(&hidden).unwrap();
        let key = hidden.join("key");
        fs::write(&key, "the key").unwrap();
        let fence = Fence {
            protected: vec![Protected {
                path: hidden.clone(),
                access: Access::None,
            }],
            ..Fence::default()
        };
        let computer = LocalComputer::fenced(home.clone(), fence);
        let (next, swapped) = (home.join("next"), home.join("swapped"));
        let name = Path::new("swapped");

        // Unswapped, the plain file is read, and the link refused.
        fs::write(&swapped, "plain").unwrap();
        assert_eq!(computer.read(name, None).await.unwrap().data, b"plain");
        symlink(&key, &next).unwrap();
        fs::rename(&next, &swapped).unwrap();
        assert!(denied(computer.read(name, None).await));
        assert!(denied(computer.write(name, b"written").await));

        // Renames `swapped` to a plain file, then to a link to the key.
        let stop = Arc::new(AtomicBool::new(false));
        let swapper = thread::spawn({
            let (stop, key) = (stop.clone(), key.clone());
            move || {
                while !stop.load(Ordering::Relaxed) {
                    fs::write(&next, "plain").unwrap();
                    fs::rename(&next, &swapped).unwrap();
                    symlink(&key, &next).unwrap();
                    fs::rename(&next, &swapped).unwrap();
                }
            }
        });

        // Which the calls meet depends on how the threads run, but none
        // reads or writes the key.
        for _ in 0..500 {
            if let Ok(read) = computer.read(name, None).await {
                assert_ne!(read.data, b"the key");
            }
            let _ = computer.write(name, b"written").await;
        }
        stop.store(true, Ordering::Relaxed);
        swapper.join().unwrap();
        assert_eq!(fs::read_to_string(&key).unwrap(), "the key");
    }
}
