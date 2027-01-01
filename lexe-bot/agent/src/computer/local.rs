//! This machine as a computer, acted on as the user `lexebot` runs as.

use std::{
    env,
    ffi::{OsStr, OsString},
    fmt,
    fs::{File, Permissions},
    future,
    io::{self, Read, Seek, Write},
    net::{Ipv4Addr, SocketAddr},
    ops::Range,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::fs::{MetadataExt, PermissionsExt},
    },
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
    fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, RenameFlags},
    io::Errno,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    process::{Child, Command},
    sync::{mpsc, watch},
};

use crate::{
    computer::{
        self, Computer, ComputerError, Connection, DirEntry, Disk, EntryKind,
        Exec, ExecEvent, ExecStream, ExitStatus, FileRead, FileStat,
        local::reach::{Reach, Whitelist},
    },
    incognito,
};

/// What a machine home's agent reaches in the folders the user governs.
pub mod reach;

/// This machine. Commands run with `lexebot`'s environment, under the agent's
/// home directory. They start, and relative paths resolve, in the working
/// directory: the bounds' `workdir`, or else the home directory. A path
/// from `~` is from the home directory.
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
#[derive(Clone, Debug)]
pub struct Fence {
    /// The places file calls refuse, by the real path of what each opens,
    /// whatever the whitelist says.
    pub protected: Vec<Protected>,
    /// The sandbox and the whitelist, which their owner may change between
    /// two calls.
    pub bounds: watch::Receiver<Bounds>,
    /// Variables each command in the sandbox runs with, over `lexebot`'s own.
    pub env: Vec<(String, String)>,
    /// Whether [`Computer::connect`] is refused, so that no stream reaches
    /// this machine's own services.
    pub loopback_closed: bool,
}

/// What a fence keeps calls within, as it is now.
#[derive(Clone, Debug, Default)]
pub struct Bounds {
    /// What runs each command in a sandbox; `None` to run commands as they
    /// are.
    pub sandbox: Option<Arc<dyn Wrapper>>,
    /// What file calls reach in the governed roots, by the real path of
    /// what each opens; `None` for all but the protected places.
    pub whitelist: Option<Arc<Whitelist>>,
    /// Where a command starts that names no directory, and relative paths
    /// resolve: the home directory if `None`.
    pub workdir: Option<PathBuf>,
}

/// What runs commands in a sandbox.
pub trait Wrapper: fmt::Debug + Send + Sync {
    /// The program, with its arguments, that runs a command starting now in
    /// the sandbox, the command's program and arguments following them.
    fn argv(&self) -> Result<Vec<String>, String>;

    /// The same for a private command ([`Exec::private`]), or why it has no
    /// such sandbox.
    fn private_argv(&self) -> Result<Vec<String>, String> {
        Err("this computer can't keep a command in memory".to_owned())
    }

    /// What that program's process does to itself before it runs, if
    /// anything. It runs between `fork` and `exec`, so it must be
    /// async-signal-safe.
    fn confine(&self) -> Option<fn() -> io::Result<()>> {
        None
    }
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

impl Default for Fence {
    fn default() -> Self {
        Self {
            protected: Vec::new(),
            bounds: Bounds::default().fixed(),
            env: Vec::new(),
            loopback_closed: false,
        }
    }
}

impl Bounds {
    /// These bounds, never to change.
    pub fn fixed(self) -> watch::Receiver<Self> {
        watch::channel(self).1
    }
}

/// A wrapper that never changes.
impl Wrapper for Vec<String> {
    fn argv(&self) -> Result<Vec<String>, String> {
        Ok(self.clone())
    }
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

    /// `path`, resolved: after a leading `~`, against the home directory,
    /// and otherwise against the working directory.
    fn path(&self, path: &Path) -> PathBuf {
        match computer::in_home(path) {
            Some(rest) => self.home.join(rest),
            None => self.workdir().join(path),
        }
    }

    /// The bounds' `workdir`, or else the home directory.
    fn workdir(&self) -> PathBuf {
        let workdir = self.fence.bounds.borrow().workdir.clone();
        workdir.unwrap_or_else(|| self.home.clone())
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
        let bounds = self.fence.bounds.borrow().clone();
        let cwd = match cmd.cwd.as_deref() {
            Some(cwd) => self.path(cwd),
            None => self.workdir(),
        };
        let failed = |e: io::Error| match e.kind() {
            io::ErrorKind::NotFound if !cwd.is_dir() =>
                ComputerError::NotFound(cwd.clone()),
            _ => ComputerError::Other(format!("Can't run {program}: {e}")),
        };
        let wrapper = match (&bounds.sandbox, cmd.private) {
            (Some(sandbox), false) => sandbox.argv(),
            (Some(sandbox), true) => sandbox.private_argv(),
            (None, false) => Ok(Vec::new()),
            (None, true) =>
                Err("only a sandbox keeps a command in memory".to_owned()),
        };
        let wrapper = wrapper.map_err(|why| {
            ComputerError::Other(format!("Can't run {program}: {why}"))
        })?;
        let confine = bounds
            .sandbox
            .as_ref()
            .and_then(|sandbox| sandbox.confine());
        let mut command = match wrapper.split_first() {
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
        // in. Then the sandbox's own confinement.
        // SAFETY: `setsid` is async-signal-safe, as `confine` must be.
        unsafe {
            command.pre_exec(move || {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                confine.map_or(Ok(()), |confine| confine())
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

    fn expand_home(&self, path: &Path) -> PathBuf {
        let at_home = self.fence.bounds.borrow().workdir.is_none();
        match computer::in_home(path) {
            Some(rest) if at_home => rest.to_owned(),
            Some(rest) => self.home.join(rest),
            None => path.to_owned(),
        }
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

    async fn stat(&self, path: &Path) -> Result<FileStat, ComputerError> {
        let fence = self.fence.clone();
        helpers::blocking(self.path(path), move |path| fence.stat(path)).await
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

    async fn append(
        &self,
        path: &Path,
        data: &[u8],
        private: bool,
    ) -> Result<(), ComputerError> {
        let (fence, data) = (self.fence.clone(), data.to_vec());
        helpers::blocking(self.path(path), move |path| {
            fence.append(path, private)?.write_all(&data)
        })
        .await
    }

    async fn list(&self, path: &Path) -> Result<Vec<DirEntry>, ComputerError> {
        let fence = self.fence.clone();
        helpers::blocking(self.path(path), move |path| fence.list(path)).await
    }

    async fn create_dir(&self, path: &Path) -> Result<(), ComputerError> {
        let fence = self.fence.clone();
        helpers::blocking(self.path(path), move |path| fence.create_dir(path))
            .await
    }

    async fn rename(
        &self,
        from: &Path,
        to: &Path,
        replace: bool,
    ) -> Result<(), ComputerError> {
        let (fence, home, to) =
            (self.fence.clone(), self.home.clone(), self.path(to));
        let moved = to.clone();
        let renamed = helpers::blocking(self.path(from), move |from| {
            fence.rename(&home, from, &moved, replace)
        });
        // Only what is at `to` can be there already.
        match renamed.await {
            Err(ComputerError::Exists(_)) => Err(ComputerError::Exists(to)),
            renamed => renamed,
        }
    }

    async fn replace(
        &self,
        from: &Path,
        to: &Path,
    ) -> Result<(), ComputerError> {
        let (fence, home, from) =
            (self.fence.clone(), self.home.clone(), self.path(from));
        helpers::blocking(self.path(to), move |to| {
            fence.replace(&home, &from, to)
        })
        .await
    }

    async fn remove(
        &self,
        path: &Path,
        recursive: bool,
    ) -> Result<(), ComputerError> {
        let (fence, home) = (self.fence.clone(), self.home.clone());
        helpers::blocking(self.path(path), move |path| {
            fence.remove(&home, path, recursive)
        })
        .await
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

    async fn connect(&self, port: u16) -> Result<Connection, ComputerError> {
        if self.fence.loopback_closed {
            let msg = "This computer opens no streams to its own ports";
            return Err(ComputerError::Other(msg.to_owned()));
        }
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let connect = TcpStream::connect(addr);
        match tokio::time::timeout(helpers::CONNECT_TIMEOUT, connect).await {
            Ok(Ok(stream)) => Ok(Box::new(stream)),
            Ok(Err(e)) => Err(ComputerError::Other(format!(
                "Can't connect to port {port}: {e}"
            ))),
            Err(_) => Err(ComputerError::Other(format!(
                "Port {port} didn't answer in time"
            ))),
        }
    }
}

/// File calls, each refused by what it opens: a link swapped in after a
/// check can't lead one elsewhere, as nothing is checked by name. A rename or
/// a removal acts in the opened and checked directories that hold what it
/// moves or removes, but on that by name, so what is swapped in there
/// between its check and the act is moved or removed unchecked.
impl Fence {
    /// The file or directory at `path`, opened to read.
    fn open(&self, path: &Path) -> io::Result<File> {
        let file = File::open(path).map_err(|e| self.missing(path, e))?;
        self.check(&file, None, false)?;
        Ok(file)
    }

    /// What is at `path`, opened without waiting, as a pipe would for a
    /// writer.
    fn stat(&self, path: &Path) -> io::Result<FileStat> {
        let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = rustix::fs::openat(CWD, path, flags, Mode::empty())
            .map_err(|e| self.missing(path, e.into()))?;
        self.check(&file, None, false)?;
        let stat = File::from(file).metadata()?;
        let kind = match stat.file_type() {
            kind if kind.is_file() => EntryKind::File,
            kind if kind.is_dir() => EntryKind::Dir,
            _ => EntryKind::Other,
        };
        let nanos = |secs: i64, nanos: i64| {
            secs.saturating_mul(1_000_000_000).saturating_add(nanos)
        };
        Ok(FileStat {
            kind,
            size: match kind {
                EntryKind::File => stat.len(),
                _ => 0,
            },
            modified: nanos(stat.mtime(), stat.mtime_nsec()),
            changed: nanos(stat.ctime(), stat.ctime_nsec()),
        })
    }

    /// `e`, which opening `path` failed with, but the refusal of `path` if
    /// it is missing from a directory the agent can't read, so that a
    /// closed place's names can't be probed.
    fn missing(&self, path: &Path, e: io::Error) -> io::Error {
        if e.kind() != io::ErrorKind::NotFound {
            return e;
        }
        match self.parent(path) {
            Ok((dir, name)) => self.check(&dir, Some(name), false).err(),
            Err(_) => None,
        }
        .unwrap_or(e)
    }

    /// The file at `path`, opened to write and emptied: created, with the
    /// directories it needs, if missing.
    fn create(&self, path: &Path) -> io::Result<File> {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        else {
            return Err(io::ErrorKind::IsADirectory.into());
        };
        let dir = self.dir(parent)?;
        // Emptied only once it is checked.
        let file =
            self.writable(&dir, name, OFlags::empty(), helpers::MODE_FILE)?;
        file.set_len(0)?;
        Ok(file)
    }

    /// The file at `path`, opened to append to: created, but not its
    /// directory, if missing, as its owner's alone if `private`.
    fn append(&self, path: &Path, private: bool) -> io::Result<File> {
        let (dir, name) = self.parent(path)?;
        let mode = match private {
            true => helpers::MODE_PRIVATE,
            false => helpers::MODE_FILE,
        };
        self.writable(&dir, name, OFlags::APPEND, mode)
    }

    /// The file `name` in `dir`, opened to write, with `flags` besides. A
    /// file that is there is opened, and checked. One that isn't is created
    /// in the checked directory with `mode`, never through a link.
    fn writable(
        &self,
        dir: &OwnedFd,
        name: &OsStr,
        flags: OFlags,
        mode: Mode,
    ) -> io::Result<File> {
        // Another process may create it in between, so twice.
        let flags = flags | OFlags::WRONLY | OFlags::CLOEXEC;
        for _ in 0..2 {
            match rustix::fs::openat(dir, name, flags, Mode::empty()) {
                Ok(fd) => {
                    self.check(&fd, None, true)?;
                    return Ok(File::from(fd));
                }
                Err(Errno::NOENT) => (),
                Err(e) => return Err(e.into()),
            }
            self.check(dir, Some(name), true)?;
            let flags =
                flags | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW;
            match rustix::fs::openat(dir, name, flags, mode) {
                Ok(fd) => return Ok(File::from(fd)),
                Err(Errno::EXIST) => (),
                Err(e) => return Err(e.into()),
            }
        }
        Err(io::Error::other("A link to a file that doesn't exist"))
    }

    /// Makes a directory at `path`, in one that exists.
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        let (dir, name) = self.parent(path)?;
        self.check(&dir, Some(name), true)?;
        Ok(rustix::fs::mkdirat(&dir, name, helpers::MODE_DIR)?)
    }

    /// Renames `from` to `to`, replacing what is there only if `replace`.
    fn rename(
        &self,
        home: &Path,
        from: &Path,
        to: &Path,
        replace: bool,
    ) -> io::Result<()> {
        let (from_dir, from_name) = self.parent(from)?;
        let (to_dir, to_name) = self.parent(to)?;
        self.check(&from_dir, None, true)?;
        self.check(&to_dir, None, true)?;
        self.check_uprooted(home, &from_dir, from_name)?;
        self.check(&to_dir, Some(to_name), true)?;
        let flags = match replace {
            true => RenameFlags::empty(),
            false => RenameFlags::NOREPLACE,
        };
        rustix::fs::renameat_with(
            &from_dir, from_name, &to_dir, to_name, flags,
        )?;
        Ok(())
    }

    /// Renames the file `from` over the one at `to`, whose permission bits it
    /// takes first, so that it is never at `to` with others. Fails on a link
    /// at `to`, which it would replace, and not what the link leads to.
    fn replace(&self, home: &Path, from: &Path, to: &Path) -> io::Result<()> {
        // Without the set-id bits, which a write clears too.
        let bits = |file: &File| file.metadata().map(|m| m.mode() & 0o777);
        let flags = OFlags::RDONLY
            | OFlags::NOFOLLOW
            | OFlags::NONBLOCK
            | OFlags::CLOEXEC;
        let old = rustix::fs::openat(CWD, to, flags, Mode::empty())
            .map_err(|e| self.missing(to, e.into()))?;
        self.check(&old, None, false)?;
        let kept = bits(&File::from(old))?;
        let file = self.open(from)?;
        if bits(&file)? != kept {
            self.check(&file, None, true)?;
            file.set_permissions(Permissions::from_mode(kept))?;
        }
        self.rename(home, from, to, true)
    }

    /// Removes what is at `path`: a directory only if empty, unless
    /// `recursive`.
    fn remove(
        &self,
        home: &Path,
        path: &Path,
        recursive: bool,
    ) -> io::Result<()> {
        let (dir, name) = self.parent(path)?;
        self.check(&dir, None, true)?;
        self.check_uprooted(home, &dir, name)?;
        let stat = rustix::fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
        let flags = match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory if recursive =>
                return helpers::remove_tree(dir.as_fd(), name),
            FileType::Directory => AtFlags::REMOVEDIR,
            _ => AtFlags::empty(),
        };
        Ok(rustix::fs::unlinkat(&dir, name, flags)?)
    }

    /// The directory that holds `path`, opened, and the name of `path` in
    /// it.
    fn parent<'a>(&self, path: &'a Path) -> io::Result<(OwnedFd, &'a OsStr)> {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        else {
            return Err(io::ErrorKind::InvalidInput.into());
        };
        let parent = match parent.as_os_str().is_empty() {
            true => Path::new("."),
            false => parent,
        };
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let dir = rustix::fs::openat(CWD, parent, flags, Mode::empty())?;
        Ok((dir, name))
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
        let dir = rustix::fs::openat(CWD, path, flags, Mode::empty())
            .map_err(|e| self.missing(path, e.into()))?;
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

    /// Refuses the entry `name` of `dir`, to be moved or removed with all it
    /// holds, if it can't be written, or it is or holds the home directory
    /// `home`, a protected place, a governed root, or a place the whitelist
    /// keeps from being changed.
    fn check_uprooted(
        &self,
        home: &Path,
        dir: &OwnedFd,
        name: &OsStr,
    ) -> io::Result<()> {
        let flags = OFlags::RDONLY
            | OFlags::DIRECTORY
            | OFlags::NOFOLLOW
            | OFlags::CLOEXEC;
        let real = match rustix::fs::openat(dir, name, flags, Mode::empty()) {
            Ok(fd) => helpers::real_path(fd)?,
            // Not a directory, so it holds nothing.
            Err(Errno::NOTDIR | Errno::LOOP) =>
                return self.check(dir, Some(name), true),
            Err(e) => return Err(e.into()),
        };
        let whitelist = self.bounds.borrow().whitelist.clone();
        self.check_real(&real, true, whitelist.as_deref())?;
        let home = helpers::real_path(File::open(home)?)?;
        let held = |place: &Path| place.starts_with(&real);
        let kept = whitelist.iter().flat_map(|whitelist| {
            let places = whitelist
                .places
                .iter()
                .filter(|place| place.kind.reach() < Reach::Change);
            places.map(|place| &place.path).chain(&whitelist.roots)
        });
        let refused = held(&home)
            || self.protected.iter().any(|place| held(&place.path))
            || kept.into_iter().any(|place| held(place));
        match refused {
            true => Err(io::ErrorKind::PermissionDenied.into()),
            false => Ok(()),
        }
    }

    /// Refuses what `opened` is, or its entry `name`, if a protected place
    /// or the whitelist keeps it from being read, or written if `write`.
    fn check(
        &self,
        opened: impl AsFd,
        name: Option<&OsStr>,
        write: bool,
    ) -> io::Result<()> {
        let whitelist = self.bounds.borrow().whitelist.clone();
        if self.protected.is_empty() && whitelist.is_none() {
            return Ok(());
        }
        let mut real = helpers::real_path(opened)?;
        if let Some(name) = name {
            real.push(name);
        }
        self.check_real(&real, write, whitelist.as_deref())
    }

    /// Refuses the real path `real` as [`Self::check`] does. The whitelist's
    /// refusal says, in the model's words, what the agent can do about it.
    fn check_real(
        &self,
        real: &Path,
        write: bool,
        whitelist: Option<&Whitelist>,
    ) -> io::Result<()> {
        let protected = self.protected.iter().any(|place| {
            real.starts_with(&place.path)
                && (write || place.access == Access::None)
        });
        if protected {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let reach = whitelist.map_or(Reach::Change, |w| w.reach(real));
        let refusal = match reach {
            Reach::None => ComputerError::Unshared(real.to_owned()),
            Reach::Read if write => ComputerError::ReadOnly(real.to_owned()),
            Reach::Read | Reach::Change => return Ok(()),
        };
        Err(io::Error::new(io::ErrorKind::PermissionDenied, refusal))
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
    /// How long a port may take to accept a connection.
    pub(super) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
    /// A created file's and directory's modes, before the umask.
    pub(super) const MODE_FILE: Mode = Mode::from_raw_mode(0o666);
    pub(super) const MODE_DIR: Mode = Mode::from_raw_mode(0o777);
    /// The mode of a file created for its owner alone.
    pub(super) const MODE_PRIVATE: Mode = Mode::from_raw_mode(0o600);

    pub(super) fn error(path: &Path, e: io::Error) -> ComputerError {
        let refusal = e.get_ref().and_then(|e| e.downcast_ref());
        if let Some(refusal @ ComputerError::Unshared(_))
        | Some(refusal @ ComputerError::ReadOnly(_)) = refusal
        {
            return refusal.clone();
        }
        match e.kind() {
            io::ErrorKind::NotFound => ComputerError::NotFound(path.to_owned()),
            io::ErrorKind::PermissionDenied =>
                ComputerError::PermissionDenied(path.to_owned()),
            io::ErrorKind::AlreadyExists =>
                ComputerError::Exists(path.to_owned()),
            io::ErrorKind::DirectoryNotEmpty =>
                ComputerError::NotEmpty(path.to_owned()),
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
        let call =
            incognito::carry(move || call(&path).map_err(|e| error(&path, e)));
        // A panic's message is for the log alone, not for a tool's result,
        // which the model and the chat read.
        tokio::task::spawn_blocking(call).await.map_err(|_| {
            ComputerError::Other("A file call failed on a fault".to_owned())
        })?
    }

    /// Removes the directory `name` in `dir` with all it holds, never
    /// following a link.
    pub(super) fn remove_tree(
        dir: BorrowedFd<'_>,
        name: impl rustix::path::Arg + Copy,
    ) -> io::Result<()> {
        let flags = OFlags::RDONLY
            | OFlags::DIRECTORY
            | OFlags::NOFOLLOW
            | OFlags::CLOEXEC;
        let tree = rustix::fs::openat(dir, name, flags, Mode::empty())?;
        // Read whole before anything goes, as a directory read while its
        // entries are removed may skip some.
        let names = Dir::read_from(&tree)?
            .map(|entry| entry.map(|entry| entry.file_name().to_owned()))
            .collect::<Result<Vec<_>, _>>()?;
        for name in &names {
            let name = name.as_c_str();
            if [&b"."[..], b".."].contains(&name.to_bytes()) {
                continue;
            }
            let flags = AtFlags::SYMLINK_NOFOLLOW;
            let removed = match rustix::fs::statat(&tree, name, flags) {
                Ok(stat)
                    if FileType::from_raw_mode(stat.st_mode)
                        == FileType::Directory =>
                    remove_tree(tree.as_fd(), name),
                Ok(_) => rustix::fs::unlinkat(&tree, name, AtFlags::empty())
                    .map_err(io::Error::from),
                Err(e) => Err(e.into()),
            };
            match removed {
                // Gone since it was listed.
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                removed => removed?,
            }
        }
        Ok(rustix::fs::unlinkat(dir, name, AtFlags::REMOVEDIR)?)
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
    /// process group after `timeout`, once `tx`'s receiver is gone, or if it
    /// panics, which ends `tx` without the exit.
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
        // Reaped. The group's id names no other group while a process it
        // started lives, so the group stays armed until the output ends:
        // what it started dies on a timeout, or as the group drops if the
        // receiver goes or the runner panics before then.
        let grace = tokio::time::sleep(EXIT_GRACE);
        tokio::pin!(grace);
        while stdout.is_some() || stderr.is_some() {
            let event = tokio::select! {
                () = tx.closed() => return,
                () = &mut deadline, if !timed_out => {
                    timed_out = true;
                    group.kill();
                    break;
                }
                () = &mut grace => break,
                () = tokio::time::sleep(EXIT_QUIET) => break,
                event = output(&mut stdout, ExecEvent::Stdout) => event,
                event = output(&mut stderr, ExecEvent::Stderr) => event,
            };
            if !send(&tx, event).await {
                return;
            }
        }
        // What it started keeps running from here.
        group.0 = None;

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
    use crate::{
        computer::local::reach::{Place, PlaceKind},
        test_utils::checks::{self, argv, sh},
    };

    fn denied<T>(result: Result<T, ComputerError>) -> bool {
        matches!(result, Err(ComputerError::PermissionDenied(_)))
    }

    /// A file call that panics fails without the panic's message.
    #[tokio::test]
    async fn a_panicking_file_call_fails_without_its_message() {
        let call = |_: &Path| -> io::Result<()> { panic!("For the log alone") };
        let failed = helpers::blocking(PathBuf::from("a"), call).await;
        let Err(ComputerError::Other(why)) = failed else {
            panic!("Not failed: {failed:?}");
        };
        assert_eq!(why, "A file call failed on a fault");
    }

    /// A runner that ends before its command's output does, as one that
    /// panics, or here one aborted, kills what the command started, even
    /// once the command has exited, as a dropped stream does.
    #[tokio::test]
    async fn a_runner_that_ends_early_kills_what_its_command_started() {
        // Ignores SIGPIPE, so it outlives its output's closing, and writes on
        // once `sh` exits.
        let writer = "(trap '' PIPE; while true; do echo x; sleep 0.01; done) \
                      & echo $! >&2";
        let mut command = Command::new("sh");
        command
            .args(["-c", writer])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // SAFETY: `setsid` is async-signal-safe.
        unsafe {
            command.pre_exec(|| match libc::setsid() {
                -1 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
        let child = command.spawn().unwrap();
        let (tx, rx) = mpsc::channel(16);
        let runner = tokio::spawn(helpers::run(child, None, tx));
        let mut events = ExecStream::new(Events(rx));
        let pid = checks::pid(&mut events, true).await;

        // By now `sh` has exited, and the runner waits to send the writer's
        // output, which is left unread.
        tokio::time::sleep(Duration::from_millis(200)).await;
        runner.abort();
        let gone = checks::gone(pid).await;
        if !gone {
            // SAFETY: Only sends a signal.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        assert!(gone, "{pid} still ran");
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
        let bounds = Bounds {
            sandbox: Some(Arc::new(argv(&["/usr/bin/env", "SANDBOXED=yes"]))),
            ..Bounds::default()
        };
        let fence = Fence {
            protected: Vec::new(),
            bounds: bounds.fixed(),
            env: vec![("FENCED".to_owned(), "too".to_owned())],
            ..Fence::default()
        };
        let computer = LocalComputer::fenced(home.path().to_owned(), fence);
        let exec = sh("echo $SANDBOXED $FENCED");
        let (stdout, _, _) = computer.exec(exec).await.unwrap().output().await;
        assert_eq!(stdout, b"yes too\n");
        checks::check_computer(&computer, home.path()).await;
        checks::check_descendants(&computer).await;
    }

    /// A sandbox's confinement runs in its process before it starts, so a
    /// command whose confinement fails doesn't run.
    #[tokio::test]
    async fn a_sandbox_confines_its_process_first() {
        /// A sandbox whose confinement fails.
        #[derive(Debug)]
        struct Refusing;
        impl Wrapper for Refusing {
            fn argv(&self) -> Result<Vec<String>, String> {
                Ok(argv(&["/usr/bin/env"]))
            }
            fn confine(&self) -> Option<fn() -> io::Result<()>> {
                Some(|| Err(io::Error::from_raw_os_error(libc::EPERM)))
            }
        }
        let home = tempfile::tempdir().unwrap();
        let bounds = Bounds {
            sandbox: Some(Arc::new(Refusing)),
            ..Bounds::default()
        };
        let fence = Fence {
            bounds: bounds.fixed(),
            ..Fence::default()
        };
        let computer = LocalComputer::fenced(home.path().to_owned(), fence);
        let refused = computer.exec(sh("true")).await.err();
        let refused = refused.map(|e| e.to_string()).unwrap_or_default();
        assert!(refused.contains("Operation not permitted"), "{refused}");
    }

    /// A machine home's computer opens no stream to the machine's own
    /// ports, where the person's services listen.
    #[tokio::test]
    async fn a_closed_loopback_refuses_connections() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let home = tempfile::tempdir().unwrap();
        let open = LocalComputer::new(home.path().to_owned());
        open.connect(port).await.unwrap();

        let fence = Fence {
            loopback_closed: true,
            ..Fence::default()
        };
        let fenced = LocalComputer::fenced(home.path().to_owned(), fence);
        let refused = fenced.connect(port).await.err();
        assert!(
            matches!(refused, Some(ComputerError::Other(_))),
            "{refused:?}"
        );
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

    /// Appending, making a directory, renaming and removing refuse a
    /// protected place, however the path gets there, and renaming and
    /// removing refuse a directory that holds one or the home. Elsewhere,
    /// and on a link to a protected place, they go through.
    #[tokio::test]
    async fn changes_keep_out_of_protected_places() {
        let temp = tempfile::tempdir().unwrap();
        let outer = temp.path().canonicalize().unwrap();
        let home = outer.join("home");
        let (hidden, read_only) = (home.join("box/hidden"), home.join("ro"));
        fs::create_dir_all(&hidden).unwrap();
        fs::create_dir(&read_only).unwrap();
        fs::write(hidden.join("key"), "the key").unwrap();
        fs::write(read_only.join("plist"), "kept").unwrap();
        fs::write(home.join("plain"), "plain").unwrap();
        symlink(&hidden, home.join("to-hidden")).unwrap();
        symlink(&read_only, home.join("to-ro")).unwrap();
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
        let path = Path::new;

        let files = ["box/hidden/key", "to-hidden/key", "to-hidden/new"];
        for file in files.into_iter().chain(["ro/plist", "to-ro/new"]) {
            let appended = computer.append(path(file), b"x", false).await;
            assert!(denied(appended), "{file}");
        }
        for dir in ["box/hidden/made", "to-hidden/made", "ro/made", "to-ro/m"] {
            assert!(denied(computer.create_dir(path(dir)).await), "{dir}");
        }
        // Out of a protected place, into one, one, what holds one, and what
        // holds the home.
        let moves = [
            ("box/hidden/key", "key"),
            ("ro/plist", "plist"),
            ("to-ro/plist", "plist"),
            ("plain", "box/hidden/plain"),
            ("plain", "to-ro/plain"),
            ("box/hidden", "hidden"),
            ("box", "box2"),
            ("", "home2"),
        ];
        for (from, to) in moves {
            let renamed = computer.rename(path(from), path(to), false).await;
            assert!(denied(renamed), "{from} to {to}");
        }
        let renamed = computer.rename(&outer, path("outer"), false).await;
        assert!(denied(renamed));
        let gone =
            ["box/hidden/key", "to-hidden/key", "ro/plist", "box/hidden"];
        for gone in gone.into_iter().chain(["box", ""]) {
            let removed = computer.remove(path(gone), true).await;
            assert!(denied(removed), "{gone}");
        }
        assert!(denied(computer.remove(&outer, true).await));
        assert_eq!(fs::read_to_string(hidden.join("key")).unwrap(), "the key");
        assert_eq!(fs::read(read_only.join("plist")).unwrap(), b"kept");
        assert!(!hidden.join("made").exists());
        assert!(!read_only.join("made").exists());

        // A link is renamed and removed itself, not what it leads to.
        computer
            .rename(path("to-ro"), path("ro-link"), false)
            .await
            .unwrap();
        computer.remove(path("ro-link"), false).await.unwrap();
        assert!(read_only.join("plist").exists());

        computer.append(path("plain"), b"!", false).await.unwrap();
        computer.create_dir(path("made")).await.unwrap();
        let moved = path("made/plain");
        computer.rename(path("plain"), moved, false).await.unwrap();
        assert_eq!(fs::read(home.join(moved)).unwrap(), b"plain!");
        computer.remove(path("made"), true).await.unwrap();
        assert!(!home.join("made").exists());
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

    /// A fence whose whitelist governs `root` alone, with `places`, kept
    /// current through the sender returned.
    fn whitelisted(
        root: &Path,
        places: Vec<Place>,
    ) -> (Fence, watch::Sender<Bounds>) {
        let (tx, bounds) = watch::channel(Bounds::default());
        tx.send_modify(|bounds| {
            bounds.whitelist = Some(Arc::new(Whitelist {
                roots: vec![root.to_owned()],
                places,
            }));
        });
        let fence = Fence {
            bounds,
            ..Fence::default()
        };
        (fence, tx)
    }

    fn place(path: &Path, kind: PlaceKind) -> Place {
        Place {
            path: path.to_owned(),
            kind,
        }
    }

    fn unshared<T>(result: Result<T, ComputerError>) -> bool {
        matches!(result, Err(ComputerError::Unshared(_)))
    }

    fn read_only<T>(result: Result<T, ComputerError>) -> bool {
        matches!(result, Err(ComputerError::ReadOnly(_)))
    }

    /// With a whitelist, file calls reach a share as it is shared and
    /// nothing else in the governed root, however the path gets there,
    /// though what they ask for is missing. Outside the root they read, and
    /// change only a temporary folder and a share to change.
    #[tokio::test]
    async fn a_whitelist_lets_file_calls_reach_only_shares() {
        let temp = tempfile::tempdir().unwrap();
        let outer = temp.path().canonicalize().unwrap();
        let home = outer.join("home");
        let (site, docs) = (home.join("dev/site"), home.join("docs"));
        let closed = home.join("closed");
        let (tmp, work) = (outer.join("tmp"), outer.join("work"));
        for dir in [&site, &docs, &closed, &tmp, &work] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(site.join("f"), "f").unwrap();
        fs::write(docs.join("a"), "doc").unwrap();
        fs::write(closed.join("key"), "the key").unwrap();
        fs::write(outer.join("out"), "out").unwrap();
        symlink(&closed, site.join("to-closed")).unwrap();
        symlink(docs.join("a"), site.join("to-doc")).unwrap();
        let places = vec![
            place(&site, PlaceKind::Shared(Reach::Change)),
            place(&docs, PlaceKind::Shared(Reach::Read)),
            place(&tmp, PlaceKind::Tool(Reach::Change)),
            place(&work, PlaceKind::Shared(Reach::Change)),
        ];
        let (fence, _tx) = whitelisted(&home, places);
        let computer = LocalComputer::fenced(home.clone(), fence);
        let path = Path::new;

        computer.write(path("dev/site/a"), b"x").await.unwrap();
        computer.create_dir(path("dev/site/b")).await.unwrap();
        let (from, to) = (path("dev/site/a"), path("dev/site/b/a"));
        computer.rename(from, to, false).await.unwrap();
        assert_eq!(computer.list(path("dev/site")).await.unwrap().len(), 4);
        computer.remove(path("dev/site/b"), true).await.unwrap();

        for file in ["docs/a", "dev/site/to-doc"] {
            let read = computer.read(path(file), None).await.unwrap();
            assert_eq!(read.data, b"doc", "{file}");
            assert!(read_only(computer.write(path(file), b"x").await));
        }
        // The refusal names the real path, here the link's target.
        let refused = computer.write(path("dev/site/to-doc"), b"x").await;
        let doc = docs.join("a");
        let doc = doc.display();
        let words = format!(
            "{doc} is open to you to read only. If the task needs to change \
             it, call request_folder with access \"change\"."
        );
        assert_eq!(refused.unwrap_err().to_string(), words);
        assert_eq!(computer.list(path("docs")).await.unwrap().len(), 1);
        assert!(read_only(
            computer.append(path("docs/new"), b"x", false).await
        ));
        assert!(read_only(computer.create_dir(path("docs/made")).await));
        assert!(read_only(computer.remove(path("docs/a"), false).await));

        let files = ["closed/key", "dev/site/to-closed/key", "closed/gone"];
        for file in files.into_iter().chain(["dev/gone", "gone"]) {
            assert!(unshared(computer.read(path(file), None).await), "{file}");
            let written = computer.write(path(file), b"x").await;
            assert!(unshared(written), "{file}");
        }
        for dir in ["", "dev", "closed", "dev/site/to-closed"] {
            assert!(unshared(computer.list(path(dir)).await), "{dir:?}");
        }
        // Out of a read share, into one, into a closed place, and the share
        // itself, which its closed folder holds.
        let moves = [
            ("docs/a", "dev/site/a", read_only as fn(_) -> bool),
            ("dev/site/f", "docs/f", read_only),
            ("dev/site/f", "closed/f", unshared),
            ("dev/site", "dev/site2", unshared),
        ];
        for (from, to, refused) in moves {
            let renamed = computer.rename(path(from), path(to), false).await;
            assert!(refused(renamed), "{from} to {to}");
        }
        assert!(unshared(computer.remove(path("dev/site"), true).await));

        assert_eq!(fs::read_to_string(closed.join("key")).unwrap(), "the key");
        assert_eq!(fs::read(docs.join("a")).unwrap(), b"doc");
        assert_eq!(fs::read(site.join("f")).unwrap(), b"f");
        let made = [home.join("gone"), closed.join("gone"), docs.join("made")];
        for made in made {
            assert!(!made.exists(), "{made:?}");
        }

        let out = outer.join("out");
        assert_eq!(computer.read(&out, None).await.unwrap().data, b"out");
        assert_eq!(computer.list(&outer).await.unwrap().len(), 4);
        assert!(read_only(computer.write(&out, b"x").await));
        let new = outer.join("new/a");
        assert!(read_only(computer.write(&new, b"x").await));
        assert!(read_only(computer.remove(&out, false).await));
        for dir in [&tmp, &work] {
            computer.write(&dir.join("new/a"), b"x").await.unwrap();
            assert_eq!(fs::read(dir.join("new/a")).unwrap(), b"x");
        }
        assert_eq!(fs::read(&out).unwrap(), b"out");
        assert!(!outer.join("new").exists());
    }

    /// In a share, what holds a place that may not be changed can't be
    /// moved or removed, and a guarded place stays closed until shared by
    /// name.
    #[tokio::test]
    async fn a_share_keeps_what_it_holds() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let (work, kept) = (home.join("work"), home.join("work/sub/kept"));
        let guarded = home.join("work/.ssh");
        for dir in [&kept, &guarded] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(guarded.join("id"), "the key").unwrap();
        let places = vec![
            place(&work, PlaceKind::Shared(Reach::Change)),
            place(&kept, PlaceKind::Shared(Reach::Read)),
            place(&guarded, PlaceKind::Guarded),
        ];
        let (fence, tx) = whitelisted(&home, places);
        let computer = LocalComputer::fenced(home.clone(), fence);
        let path = Path::new;

        let renamed = computer.rename(path("work/sub"), path("work/s"), false);
        assert!(denied(renamed.await));
        assert!(denied(computer.remove(path("work/sub"), true).await));
        let renamed = computer.rename(path("work/.ssh"), path("work/s"), false);
        assert!(unshared(renamed.await));
        assert!(unshared(computer.read(path("work/.ssh/id"), None).await));

        tx.send_modify(|bounds| {
            let mut whitelist = (**bounds.whitelist.as_ref().unwrap()).clone();
            let shared = PlaceKind::Shared(Reach::Read);
            whitelist.places.push(place(&guarded, shared));
            bounds.whitelist = Some(Arc::new(whitelist));
        });
        let read = computer.read(path("work/.ssh/id"), None).await.unwrap();
        assert_eq!(read.data, b"the key");
        assert!(kept.exists());
    }

    /// A command that names no directory starts in the bounds' `workdir`,
    /// and a relative path resolves there, but one from `~` in the home
    /// directory.
    #[tokio::test]
    async fn a_command_starts_in_the_workdir() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let own = home.join("own");
        fs::create_dir(&own).unwrap();
        let bounds = Bounds {
            workdir: Some(own.clone()),
            ..Bounds::default()
        };
        let fence = Fence {
            bounds: bounds.fixed(),
            ..Fence::default()
        };
        let computer = LocalComputer::fenced(home.clone(), fence);
        let (stdout, _, _) =
            computer.exec(sh("pwd -P")).await.unwrap().output().await;
        assert_eq!(stdout, format!("{}\n", own.display()).into_bytes());

        computer.write(Path::new("note"), b"hi").await.unwrap();
        assert_eq!(fs::read(own.join("note")).unwrap(), b"hi");
        computer.write(Path::new("~/note"), b"home").await.unwrap();
        assert_eq!(fs::read(home.join("note")).unwrap(), b"home");
        let expanded = computer.expand_home(Path::new("~/note"));
        assert_eq!(expanded, home.join("note"));
    }
}
