//! The computer: where the agent's tools act. On a cloud home it is the
//! tenant's container, reached over TCP through its tool server
//! ([`remote`], [`server`]). On a machine home it is the machine itself
//! ([`local`]). The harness's loop runs apart from it, so a reply that needs
//! no tool doesn't wait for it to start.

use std::{
    fmt, future,
    ops::Range,
    path::{Path, PathBuf},
    pin::Pin,
    time::Duration,
};

use async_trait::async_trait;
use futures_core::Stream;
use lexe_bot_core::session::ComputerState;
use tokio::io::{AsyncRead, AsyncWrite};

pub mod local;
mod private;
mod protocol;
pub mod remote;
pub mod server;

/// The most bytes one [`Computer::write`] takes. The tool server carries
/// them in one frame, in base64, a third larger than they are.
pub const MAX_WRITE: u64 = 32 << 20;

/// The machine the agent's tools act on. A path it is given is from where
/// commands start, unless it is absolute or starts with `~`, the home
/// directory.
#[async_trait]
pub trait Computer: Send + Sync {
    /// Where it is now.
    fn state(&self) -> ComputerState;

    /// Waits until it is ready, as a tool call made before then must. Fails
    /// if it failed, or is absent with nothing starting it.
    async fn ready(&self) -> Result<(), ComputerError>;

    /// Starts `cmd`. Dropping the stream kills it.
    async fn exec(&self, cmd: Exec) -> Result<ExecStream, ComputerError>;

    /// `path` with a leading `~` expanded, as an argument of a command
    /// takes it: dropped where commands start in the home directory, and
    /// otherwise made the home directory's absolute path.
    fn expand_home(&self, path: &Path) -> PathBuf;

    /// The file at `path`, or the bytes of it in `range`, with its size.
    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<FileRead, ComputerError>;

    /// What is at `path`, or what a link there leads to.
    async fn stat(&self, path: &Path) -> Result<FileStat, ComputerError>;

    /// Writes `data`, at most [`MAX_WRITE`] bytes, to `path`, replacing the
    /// file, and creating it and its parent directories if missing.
    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), ComputerError>;

    /// Appends `data`, at most [`MAX_WRITE`] bytes, to the file at `path`,
    /// creating the file, but not its directory, if missing: if `private`,
    /// as one that only its owner reads and writes.
    async fn append(
        &self,
        path: &Path,
        data: &[u8],
        private: bool,
    ) -> Result<(), ComputerError>;

    /// What the directory at `path` holds.
    async fn list(&self, path: &Path) -> Result<Vec<DirEntry>, ComputerError>;

    /// Makes a directory at `path`, in one that exists. Anything at `path`
    /// fails it.
    async fn create_dir(&self, path: &Path) -> Result<(), ComputerError>;

    /// Renames `from` to `to`, which may be in another directory. If
    /// `replace`, it replaces what is at `to` as `rename(2)` does; otherwise
    /// anything there fails it. Never the home directory, nor one that holds
    /// it.
    async fn rename(
        &self,
        from: &Path,
        to: &Path,
        replace: bool,
    ) -> Result<(), ComputerError>;

    /// Renames the file at `from` over the one at `to`, as [`Self::rename`]
    /// does, with the permission bits of the one it replaces. Fails if
    /// nothing is at `to`, or a link.
    async fn replace(
        &self,
        from: &Path,
        to: &Path,
    ) -> Result<(), ComputerError>;

    /// Removes the file at `path`, or the directory: with what is in it if
    /// `recursive`, and otherwise only if it is empty. A link is removed,
    /// not what it leads to. Never the home directory, nor one that holds
    /// it.
    async fn remove(
        &self,
        path: &Path,
        recursive: bool,
    ) -> Result<(), ComputerError>;

    /// The filesystem that holds the agent's home directory.
    async fn disk(&self) -> Result<Disk, ComputerError>;

    /// Opens a stream to `port` on the computer's own loopback, which
    /// carries bytes both ways until either end closes it.
    async fn connect(&self, port: u16) -> Result<Connection, ComputerError>;
}

/// The computer of a home started without one. It stays absent for the
/// run: every call fails at once with [`Self::WHY`], which the model reads.
pub struct NoComputer;

impl NoComputer {
    pub const WHY: &str = "There is no computer on the free plan, so no file \
                           can be read from it or saved to it.";

    fn error<T>() -> Result<T, ComputerError> {
        Err(ComputerError::Other(Self::WHY.to_owned()))
    }
}

#[async_trait]
impl Computer for NoComputer {
    fn state(&self) -> ComputerState {
        ComputerState::Absent
    }

    async fn ready(&self) -> Result<(), ComputerError> {
        Self::error()
    }

    async fn exec(&self, _: Exec) -> Result<ExecStream, ComputerError> {
        Self::error()
    }

    fn expand_home(&self, path: &Path) -> PathBuf {
        path.to_owned()
    }

    async fn read(
        &self,
        _: &Path,
        _: Option<Range<u64>>,
    ) -> Result<FileRead, ComputerError> {
        Self::error()
    }

    async fn stat(&self, _: &Path) -> Result<FileStat, ComputerError> {
        Self::error()
    }

    async fn write(&self, _: &Path, _: &[u8]) -> Result<(), ComputerError> {
        Self::error()
    }

    async fn append(
        &self,
        _: &Path,
        _: &[u8],
        _: bool,
    ) -> Result<(), ComputerError> {
        Self::error()
    }

    async fn list(&self, _: &Path) -> Result<Vec<DirEntry>, ComputerError> {
        Self::error()
    }

    async fn create_dir(&self, _: &Path) -> Result<(), ComputerError> {
        Self::error()
    }

    async fn rename(
        &self,
        _: &Path,
        _: &Path,
        _: bool,
    ) -> Result<(), ComputerError> {
        Self::error()
    }

    async fn replace(&self, _: &Path, _: &Path) -> Result<(), ComputerError> {
        Self::error()
    }

    async fn remove(&self, _: &Path, _: bool) -> Result<(), ComputerError> {
        Self::error()
    }

    async fn disk(&self) -> Result<Disk, ComputerError> {
        Self::error()
    }

    async fn connect(&self, _: u16) -> Result<Connection, ComputerError> {
        Self::error()
    }
}

/// The rest of `path` after a leading `~`, the home directory, if it has
/// one.
pub fn in_home(path: &Path) -> Option<&Path> {
    path.strip_prefix("~").ok()
}

/// A stream to a port of the computer, from [`Computer::connect`].
pub type Connection = Box<dyn Duplex>;

/// A byte stream both ways.
pub trait Duplex: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Duplex for T {}

/// A command to run.
#[derive(Clone, Default, Eq, PartialEq)]
pub struct Exec {
    /// The program and its arguments, as for `execve`: a shell command is
    /// `["sh", "-c", command]`.
    pub argv: Vec<String>,
    /// The working directory; `None` for where commands start.
    pub cwd: Option<PathBuf>,
    /// Set on top of the computer's environment.
    pub env: Vec<(String, String)>,
    /// Written to its standard input, which is then closed.
    pub stdin: Vec<u8>,
    /// Killed after this long.
    pub timeout: Option<Duration>,
    /// Whether it leaves nothing on the computer: it changes no file but in
    /// temporary folders of its own, `/tmp` among them, which are in memory,
    /// start empty and end with it, as does each process it started. A
    /// computer that can't run it so refuses it.
    pub private: bool,
}

/// An environment as a `Debug` shows it: the names alone, as a value may be
/// a secret.
pub(crate) struct EnvNames<'a>(pub &'a [(String, String)]);

/// A running command's output, then its exit. Nothing follows the exit.
pub struct ExecStream(Pin<Box<dyn Stream<Item = ExecEvent> + Send>>);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExecEvent {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Exit(ExitStatus),
}

/// How a command ended.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ExitStatus {
    Code(i32),
    /// Killed by a signal, or for its timeout.
    Killed,
}

/// What a [`Computer::read`] read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileRead {
    pub data: Vec<u8>,
    /// The whole file's size, in bytes, as it was read.
    pub size: u64,
}

/// What a [`Computer::stat`] found. A file whose bytes change has another
/// one from then on.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct FileStat {
    pub kind: EntryKind,
    /// In bytes, for a file.
    pub size: u64,
    /// When its bytes were last written, in nanoseconds since 1970, which a
    /// program may set.
    pub modified: i64,
    /// When anything of it last changed, likewise, which none may.
    pub changed: i64,
}

/// An entry of a directory.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirEntry {
    pub name: String,
    pub kind: EntryKind,
    /// In bytes, for a file.
    pub size: u64,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    Other,
}

/// A filesystem's size and what of it is free, in bytes.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Disk {
    pub total_bytes: u64,
    /// What an unprivileged user may still write.
    pub free_bytes: u64,
}

/// Why the computer couldn't do something.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ComputerError {
    /// It failed, or is absent with nothing starting it.
    #[error("The computer is unavailable")]
    Unavailable,
    #[error("No such file or directory: {0}")]
    NotFound(PathBuf),
    #[error("Permission denied: {0}")]
    PermissionDenied(PathBuf),
    #[error("Already exists: {0}")]
    Exists(PathBuf),
    #[error("Directory not empty: {0}")]
    NotEmpty(PathBuf),
    /// A machine home's whitelist keeps the agent out of the real path.
    #[error(
        "{0} is not in a folder the user shares with you. If the task needs \
         it, call request_folder."
    )]
    Unshared(PathBuf),
    /// A machine home's whitelist lets the agent only read the real path:
    /// a share to read holds it, or nothing does outside the roots.
    #[error(
        "{0} is open to you to read only. If the task needs to change it, \
         call request_folder with access \"change\"."
    )]
    ReadOnly(PathBuf),
    #[error("{0}")]
    Other(String),
}

impl fmt::Debug for Exec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Exec")
            .field("argv", &self.argv)
            .field("cwd", &self.cwd)
            .field("env", &EnvNames(&self.env))
            .field("stdin", &self.stdin)
            .field("timeout", &self.timeout)
            .field("private", &self.private)
            .finish()
    }
}

impl fmt::Debug for EnvNames<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|(name, _)| name))
            .finish()
    }
}

impl ExecStream {
    /// What a model reads of a command whose events end without its exit,
    /// as its runner failed.
    pub const NO_EXIT: &str =
        "The command's runner failed; its exit status is unknown.";

    pub fn new(events: impl Stream<Item = ExecEvent> + Send + 'static) -> Self {
        Self(Box::pin(events))
    }

    /// The next output, or the exit; `None` after the exit.
    pub async fn next(&mut self) -> Option<ExecEvent> {
        future::poll_fn(|cx| self.0.as_mut().poll_next(cx)).await
    }

    /// Everything until the exit: standard output, standard error and the
    /// exit status, `None` if the stream ends without one.
    pub async fn output(mut self) -> (Vec<u8>, Vec<u8>, Option<ExitStatus>) {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        while let Some(event) = self.next().await {
            match event {
                ExecEvent::Stdout(data) => stdout.extend(data),
                ExecEvent::Stderr(data) => stderr.extend(data),
                ExecEvent::Exit(status) =>
                    return (stdout, stderr, Some(status)),
            }
        }
        (stdout, stderr, None)
    }
}
