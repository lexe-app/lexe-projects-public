//! The computer the browser runs on, as the driver reaches it: the commands
//! it runs there, the files it reads and writes, and the loopback on which
//! the browser's DevTools listen. A path that is relative is of the agent's
//! home directory, where a command runs too.

use std::{
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};

/// The computer the browser runs on.
#[async_trait]
pub trait Machine: Send + Sync {
    /// Waits until it is ready. Fails if it failed, or is absent with
    /// nothing starting it.
    async fn ready(&self) -> Result<(), MachineError>;

    /// Runs `exec` to its end.
    async fn exec(&self, exec: Exec) -> Result<ExecOutput, MachineError>;

    /// The file at `path`, or the bytes of it in `range`, with its size.
    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<FileRead, MachineError>;

    /// Writes `data` to `path`, replacing the file, and creating it and its
    /// parent directories if missing.
    async fn write(&self, path: &Path, data: &[u8])
    -> Result<(), MachineError>;

    /// Renames the file `from` to `to`, replacing what is at `to` as
    /// `rename(2)` does.
    async fn rename(&self, from: &Path, to: &Path) -> Result<(), MachineError>;

    /// Opens a stream to `port` on the computer's own loopback, which
    /// carries bytes both ways until either end closes it.
    async fn connect(&self, port: u16) -> Result<Connection, MachineError>;
}

/// A stream to a port of the computer, from [`Machine::connect`].
pub type Connection = Box<dyn Duplex>;

/// A byte stream both ways.
pub trait Duplex: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T: AsyncRead + AsyncWrite + Send + Unpin> Duplex for T {}

/// A command to run.
#[derive(Clone, Default)]
pub struct Exec {
    /// The program and its arguments, as for `execve`: a shell command is
    /// `["sh", "-c", command]`.
    pub argv: Vec<String>,
    /// Set on top of the computer's environment.
    pub env: Vec<(String, String)>,
    /// Written to its standard input, which is then closed.
    pub stdin: Vec<u8>,
    /// Killed after this long.
    pub timeout: Option<Duration>,
}

/// What a command printed, and how it ended.
pub struct ExecOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// `None` if it ended without one, as its runner failed.
    pub status: Option<ExitStatus>,
}

/// How a command ended.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ExitStatus {
    Code(i32),
    /// Killed by a signal, or for its timeout.
    Killed,
}

/// What a [`Machine::read`] read.
pub struct FileRead {
    pub data: Vec<u8>,
    /// The whole file's size, in bytes, as it was read.
    pub size: u64,
}

/// Why the computer couldn't do something.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum MachineError {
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
    #[error("{0}")]
    Other(String),
}
