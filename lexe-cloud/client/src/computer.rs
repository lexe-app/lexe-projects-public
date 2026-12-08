//! The container the browser service runs in, as the browser's driver reaches
//! it ([`Machine`]): its commands run as the service's children, in the home
//! directory, its files are the file system's, and its loopback is the
//! service's own.

use std::{
    env,
    io::{self, SeekFrom},
    ops::Range,
    path::{Path, PathBuf},
    process::Stdio,
};

use anyhow::Context;
use async_trait::async_trait;
use lexe_cloud_browser::machine::{
    Connection, Exec, ExecOutput, ExitStatus, FileRead, Machine, MachineError,
};
use tokio::{
    fs,
    io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::TcpStream,
    process::Command,
};

/// This container, whose home directory is `home`.
pub struct ThisComputer {
    home: PathBuf,
}

impl ThisComputer {
    /// The most bytes of a command's output, on each of stdout and stderr,
    /// that are kept. The rest is read and dropped, so that the command
    /// doesn't block on a full pipe.
    const MAX_OUTPUT: u64 = 1 << 20;

    /// This container, with the home directory `$HOME` names.
    pub fn from_env() -> anyhow::Result<Self> {
        let home = env::var_os("HOME").context("HOME is not set")?;
        Ok(Self::new(PathBuf::from(home)))
    }

    pub fn new(home: PathBuf) -> Self {
        Self { home }
    }

    /// `error`, of the file at `path`, as the machine's.
    fn error(path: &Path, error: io::Error) -> MachineError {
        let path = path.to_owned();
        match error.kind() {
            io::ErrorKind::NotFound => MachineError::NotFound(path),
            io::ErrorKind::PermissionDenied =>
                MachineError::PermissionDenied(path),
            io::ErrorKind::AlreadyExists => MachineError::Exists(path),
            io::ErrorKind::DirectoryNotEmpty => MachineError::NotEmpty(path),
            _ => MachineError::Other(error.to_string()),
        }
    }

    /// Reads `from` to its end, keeping its first [`Self::MAX_OUTPUT`]
    /// bytes.
    async fn output(from: Option<impl AsyncRead + Unpin>) -> Vec<u8> {
        let Some(mut from) = from else {
            return Vec::new();
        };
        let mut kept = Vec::new();
        let _ = (&mut from)
            .take(Self::MAX_OUTPUT)
            .read_to_end(&mut kept)
            .await;
        let _ = tokio::io::copy(&mut from, &mut tokio::io::sink()).await;
        kept
    }
}

#[async_trait]
impl Machine for ThisComputer {
    async fn ready(&self) -> Result<(), MachineError> {
        Ok(())
    }

    async fn exec(&self, exec: Exec) -> Result<ExecOutput, MachineError> {
        let Exec {
            argv,
            env,
            stdin,
            timeout,
        } = exec;
        let Some((program, args)) = argv.split_first() else {
            return Err(MachineError::Other("An empty command".to_owned()));
        };
        let mut child = Command::new(program)
            .args(args)
            .current_dir(&self.home)
            .envs(env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| MachineError::Other(format!("{program}: {e}")))?;

        // Its input, and its output to its end, as it exits.
        let (input, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let writing = async move {
            if let Some(mut input) = input {
                // A command that exits without reading it all is no error.
                let _ = input.write_all(&stdin).await;
            }
        };
        let ran = async {
            let ((), stdout, stderr, status) = tokio::join!(
                writing,
                Self::output(stdout),
                Self::output(stderr),
                child.wait(),
            );
            (stdout, stderr, status)
        };

        // Past its timeout, the child is dropped, which kills it.
        let ran = match timeout {
            Some(timeout) => tokio::time::timeout(timeout, ran).await.ok(),
            None => Some(ran.await),
        };
        let Some((stdout, stderr, status)) = ran else {
            return Ok(ExecOutput {
                stdout: Vec::new(),
                stderr: Vec::new(),
                status: Some(ExitStatus::Killed),
            });
        };
        let status = status.map_err(|e| MachineError::Other(e.to_string()))?;
        let status = match status.code() {
            Some(code) => ExitStatus::Code(code),
            None => ExitStatus::Killed,
        };
        Ok(ExecOutput {
            stdout,
            stderr,
            status: Some(status),
        })
    }

    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<FileRead, MachineError> {
        let path = self.home.join(path);
        let error = |e| Self::error(&path, e);
        let mut file = fs::File::open(&path).await.map_err(error)?;
        let size = file.metadata().await.map_err(error)?.len();
        let range = range.unwrap_or(0..size);
        let (start, end) = (range.start.min(size), range.end.min(size));
        file.seek(SeekFrom::Start(start)).await.map_err(error)?;
        let mut data = Vec::new();
        let len = end.saturating_sub(start);
        file.take(len).read_to_end(&mut data).await.map_err(error)?;
        Ok(FileRead { data, size })
    }

    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), MachineError> {
        let path = self.home.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|e| Self::error(parent, e))?;
        }
        fs::write(&path, data)
            .await
            .map_err(|e| Self::error(&path, e))
    }

    async fn rename(&self, from: &Path, to: &Path) -> Result<(), MachineError> {
        let (from, to) = (self.home.join(from), self.home.join(to));
        fs::rename(&from, to)
            .await
            .map_err(|e| Self::error(&from, e))
    }

    async fn connect(&self, port: u16) -> Result<Connection, MachineError> {
        let stream = TcpStream::connect(("127.0.0.1", port)).await;
        let stream = stream.map_err(|e| MachineError::Other(e.to_string()))?;
        Ok(Box::new(stream))
    }
}

#[cfg(test)]
mod test {
    use std::time::{Duration, Instant};

    use lexe_tokio::task::LxTask;
    use tokio::net::TcpListener;

    use super::*;

    fn exec(argv: &[&str]) -> Exec {
        Exec {
            argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
            ..Exec::default()
        }
    }

    /// Commands run in the home directory, with the environment given on
    /// top of the service's, and take their input whole.
    #[tokio::test]
    async fn commands_run_in_the_home_with_their_input() {
        let home = tempfile::tempdir().unwrap();
        let computer = ThisComputer::new(home.path().to_owned());
        let script = "pwd; echo \"$GREETING\"; cat; echo oops >&2; exit 3";
        let output = computer
            .exec(Exec {
                env: vec![("GREETING".to_owned(), "hi".to_owned())],
                stdin: b"typed".to_vec(),
                ..exec(&["sh", "-c", script])
            })
            .await
            .unwrap();
        let home = home.path().canonicalize().unwrap();
        let home = home.to_str().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout, format!("{home}\nhi\ntyped"));
        assert_eq!(output.stderr, b"oops\n");
        assert_eq!(output.status, Some(ExitStatus::Code(3)));

        let missing = computer.exec(exec(&["no-such-command-here"])).await;
        assert!(matches!(missing, Err(MachineError::Other(_))));
    }

    /// A command is killed at its timeout, and its output is kept only to a
    /// bound, which doesn't hold it up.
    #[tokio::test]
    async fn commands_are_bounded() {
        let home = tempfile::tempdir().unwrap();
        let computer = ThisComputer::new(home.path().to_owned());
        let started = Instant::now();
        let output = computer
            .exec(Exec {
                timeout: Some(Duration::from_millis(200)),
                ..exec(&["sleep", "10"])
            })
            .await
            .unwrap();
        assert_eq!(output.status, Some(ExitStatus::Killed));
        assert!(started.elapsed() < Duration::from_secs(5));

        let output = computer
            .exec(exec(&["sh", "-c", "head -c 3000000 /dev/zero"]))
            .await
            .unwrap();
        assert_eq!(output.stdout.len() as u64, ThisComputer::MAX_OUTPUT);
        assert_eq!(output.status, Some(ExitStatus::Code(0)));
    }

    /// Files are the home's, by a relative path, written with their
    /// directories, read whole or in part, and renamed.
    #[tokio::test]
    async fn files_are_the_homes() {
        let home = tempfile::tempdir().unwrap();
        let computer = ThisComputer::new(home.path().to_owned());
        let file = Path::new("a/b/file");
        computer.write(file, b"0123456789").await.unwrap();
        let written = fs::read(home.path().join(file)).await.unwrap();
        assert_eq!(written, b"0123456789");

        let read = computer.read(file, None).await.unwrap();
        assert_eq!((read.data.as_slice(), read.size), (&b"0123456789"[..], 10));
        let read = computer.read(file, Some(2..5)).await.unwrap();
        assert_eq!((read.data.as_slice(), read.size), (&b"234"[..], 10));
        let read = computer.read(file, Some(8..100)).await.unwrap();
        assert_eq!(read.data, b"89");

        let moved = Path::new("moved");
        computer.rename(file, moved).await.unwrap();
        let gone = computer.read(file, None).await;
        assert!(matches!(gone, Err(MachineError::NotFound(_))));
        assert_eq!(computer.read(moved, None).await.unwrap().size, 10);
    }

    /// A connection reaches a port of the loopback.
    #[tokio::test]
    async fn connections_reach_the_loopback() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let computer = ThisComputer::new(PathBuf::from("/"));
        let accepted =
            LxTask::spawn("accept", async move { listener.accept().await });
        let mut connection = computer.connect(port).await.unwrap();
        connection.write_all(b"hi").await.unwrap();
        let (mut stream, _) = accepted.await.unwrap().unwrap();
        let mut heard = [0; 2];
        stream.read_exact(&mut heard).await.unwrap();
        assert_eq!(&heard, b"hi");
    }
}
