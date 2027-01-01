//! A computer reached over TCP, through the tool server on it.

use std::{
    ffi::OsStr,
    net::SocketAddr,
    ops::Range,
    path::{Path, PathBuf},
    time::Duration,
};

use async_trait::async_trait;
use lexe_bot_core::session::ComputerState;
use tokio::{net::TcpStream, sync::watch};

use crate::computer::{
    self, Computer, ComputerError, Connection, DirEntry, Disk, Exec,
    ExecStream, FileRead, FileStat, private,
    protocol::{self, Call, Reply},
};

/// A client of the tool server at an address. Its state is whatever its
/// owner last set, as the owner learns whether the computer has started.
pub struct RemoteComputer {
    addr: SocketAddr,
    state: watch::Sender<ComputerState>,
}

impl RemoteComputer {
    /// The computer whose tool server listens at `addr`, now in `state`.
    pub fn new(addr: SocketAddr, state: ComputerState) -> Self {
        let (state, _) = watch::channel(state);
        Self { addr, state }
    }

    /// Moves it to `state`, waking whoever waits for it to be ready.
    pub fn set_state(&self, state: ComputerState) {
        self.state.send_replace(state);
    }

    /// Whether its tool server answers, and its computer is ready.
    pub async fn ping(&self) -> Result<(), ComputerError> {
        self.call_once(&Call::Ping).await.and_then(helpers::ok)
    }

    /// Opens a connection and sends `call` on it.
    async fn call(&self, call: &Call) -> Result<TcpStream, ComputerError> {
        let connect = TcpStream::connect(self.addr);
        let mut stream =
            tokio::time::timeout(helpers::CONNECT_TIMEOUT, connect)
                .await
                .map_err(|_| ComputerError::Unavailable)?
                .map_err(|_| ComputerError::Unavailable)?;
        protocol::send(&mut stream, call)
            .await
            .map_err(helpers::lost)?;
        Ok(stream)
    }

    /// Makes `call`, and returns its one reply.
    async fn call_once(&self, call: &Call) -> Result<Reply, ComputerError> {
        let mut stream = self.call(call).await?;
        helpers::reply(&mut stream).await
    }

    /// The size of the file at `path`, as its directory lists it.
    async fn listed_size(&self, path: &Path) -> Option<u64> {
        let (dir, name) = (path.parent()?, path.file_name()?);
        let entries = self.list(dir).await.ok()?;
        let entry =
            entries.into_iter().find(|e| OsStr::new(&e.name) == name)?;
        Some(entry.size)
    }
}

#[async_trait]
impl Computer for RemoteComputer {
    fn state(&self) -> ComputerState {
        *self.state.borrow()
    }

    async fn ready(&self) -> Result<(), ComputerError> {
        let mut state = self.state.subscribe();
        // The sender lives in `self`, so it outlives the wait.
        let state = state
            .wait_for(|state| *state != ComputerState::Starting)
            .await
            .map_err(|_| ComputerError::Unavailable)?;
        match *state {
            ComputerState::Ready => Ok(()),
            _ => Err(ComputerError::Unavailable),
        }
    }

    async fn exec(&self, cmd: Exec) -> Result<ExecStream, ComputerError> {
        let cmd = Exec {
            cwd: cmd.cwd.map(|cwd| self.expand_home(&cwd)),
            // Not for the tool server to do, as an older one would run the
            // command as any other.
            argv: match cmd.private {
                true => private::argv(cmd.argv),
                false => cmd.argv,
            },
            private: false,
            ..cmd
        };
        let mut stream = self.call(&Call::from(cmd)).await?;
        helpers::ok(helpers::reply(&mut stream).await?)?;
        // Each reply is an event, until the exit. Dropping the stream hangs
        // up, which kills the command.
        let events =
            futures_util::stream::unfold(Some(stream), |stream| async {
                let mut stream = stream?;
                let event = protocol::recv_reply(&mut stream)
                    .await
                    .ok()??
                    .into_event()?;
                Some((event, Some(stream)))
            });
        Ok(ExecStream::new(events))
    }

    // Commands start in the tool server's home directory. compat: An older
    // tool server takes `~` for a folder's name, so each call sends its
    // paths expanded.
    fn expand_home(&self, path: &Path) -> PathBuf {
        computer::in_home(path).unwrap_or(path).to_owned()
    }

    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<FileRead, ComputerError> {
        let call = Call::Read {
            path: self.expand_home(path),
            range: range.as_ref().map(|range| (range.start, range.end)),
        };
        let (data, size) = match self.call_once(&call).await? {
            Reply::Data { data, size } => (data, size),
            other => return Err(helpers::unexpected(other)),
        };
        let read = data.len() as u64;
        let size = match (size, range) {
            (Some(size), _) => size,
            (None, None) => read,
            // compat: A tool server older than the size leaves it out, so it
            // is as the directory lists the file, or else at least what was
            // read.
            (None, Some(range)) => {
                let read = range.start.saturating_add(read);
                self.listed_size(path).await.unwrap_or(read)
            }
        };
        Ok(FileRead { data, size })
    }

    async fn stat(&self, path: &Path) -> Result<FileStat, ComputerError> {
        let call = Call::Stat {
            path: self.expand_home(path),
        };
        match self.call_once(&call).await? {
            Reply::Stat {
                entry,
                size,
                modified,
                changed,
            } => Ok(FileStat {
                kind: entry.into(),
                size,
                modified,
                changed,
            }),
            other => Err(helpers::unexpected(other)),
        }
    }

    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), ComputerError> {
        let call = Call::Write {
            path: self.expand_home(path),
            data: data.to_vec(),
        };
        self.call_once(&call).await.and_then(helpers::ok)
    }

    async fn append(
        &self,
        path: &Path,
        data: &[u8],
        private: bool,
    ) -> Result<(), ComputerError> {
        let call = Call::Append {
            path: self.expand_home(path),
            data: data.to_vec(),
            private,
        };
        self.call_once(&call).await.and_then(helpers::ok)
    }

    async fn list(&self, path: &Path) -> Result<Vec<DirEntry>, ComputerError> {
        let call = Call::List {
            path: self.expand_home(path),
        };
        match self.call_once(&call).await? {
            Reply::Entries { entries } =>
                Ok(entries.into_iter().map(DirEntry::from).collect()),
            other => Err(helpers::unexpected(other)),
        }
    }

    async fn create_dir(&self, path: &Path) -> Result<(), ComputerError> {
        let call = Call::CreateDir {
            path: self.expand_home(path),
        };
        self.call_once(&call).await.and_then(helpers::ok)
    }

    async fn rename(
        &self,
        from: &Path,
        to: &Path,
        replace: bool,
    ) -> Result<(), ComputerError> {
        let call = Call::Rename {
            from: self.expand_home(from),
            to: self.expand_home(to),
            replace,
            keep_mode: false,
        };
        self.call_once(&call).await.and_then(helpers::ok)
    }

    async fn replace(
        &self,
        from: &Path,
        to: &Path,
    ) -> Result<(), ComputerError> {
        let call = Call::Rename {
            from: self.expand_home(from),
            to: self.expand_home(to),
            replace: true,
            keep_mode: true,
        };
        self.call_once(&call).await.and_then(helpers::ok)
    }

    async fn remove(
        &self,
        path: &Path,
        recursive: bool,
    ) -> Result<(), ComputerError> {
        let call = Call::Remove {
            path: self.expand_home(path),
            recursive,
        };
        self.call_once(&call).await.and_then(helpers::ok)
    }

    async fn disk(&self) -> Result<Disk, ComputerError> {
        match self.call_once(&Call::Disk).await? {
            Reply::Disk {
                total_bytes,
                free_bytes,
            } => Ok(Disk {
                total_bytes,
                free_bytes,
            }),
            other => Err(helpers::unexpected(other)),
        }
    }

    async fn connect(&self, port: u16) -> Result<Connection, ComputerError> {
        let mut stream = self.call(&Call::Connect { port }).await?;
        helpers::ok(helpers::reply(&mut stream).await?)?;
        Ok(Box::new(stream))
    }
}

mod helpers {
    use super::*;

    /// How long the tool server may take to accept a call.
    pub(super) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

    /// The next reply on `stream`, or the error it carries.
    pub(super) async fn reply(
        stream: &mut TcpStream,
    ) -> Result<Reply, ComputerError> {
        match protocol::recv_reply(stream).await.map_err(lost)? {
            Some(Reply::Error { error }) => Err(error.into()),
            Some(reply) => Ok(reply),
            None =>
                Err(ComputerError::Other("The tool server hung up".to_owned())),
        }
    }

    pub(super) fn ok(reply: Reply) -> Result<(), ComputerError> {
        match reply {
            Reply::Ok => Ok(()),
            other => Err(unexpected(other)),
        }
    }

    pub(super) fn unexpected(_: Reply) -> ComputerError {
        let msg = "The tool server answered out of turn";
        ComputerError::Other(msg.to_owned())
    }

    pub(super) fn lost(e: std::io::Error) -> ComputerError {
        ComputerError::Other(format!("Lost the tool server: {e}"))
    }
}

#[cfg(test)]
mod test {
    use std::sync::Arc;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;
    use crate::{
        computer::{
            ExecEvent, ExitStatus, local::LocalComputer, server::serve,
        },
        test_utils::{
            MemoryComputer,
            checks::{check_computer, gone, sh},
        },
    };

    /// A tool server for `computer` on a free loopback port.
    async fn server(computer: Arc<dyn Computer>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(serve(listener, computer));
        addr
    }

    /// Through a tool server, a remote computer does what the computer
    /// behind it does.
    #[tokio::test]
    async fn the_remote_computer_acts_through_the_tool_server() {
        let home = tempfile::tempdir().unwrap();
        let local = LocalComputer::new(home.path().to_owned());
        let addr = server(Arc::new(local)).await;
        let remote = RemoteComputer::new(addr, ComputerState::Ready);
        remote.ping().await.unwrap();
        check_computer(&remote, home.path()).await;

        // Hanging up mid-command kills it, once the server sees it.
        let exec = sh("echo $$; sleep 30");
        let mut events = remote.exec(exec).await.unwrap();
        let Some(ExecEvent::Stdout(pid)) = events.next().await else {
            panic!("No pid");
        };
        let pid = String::from_utf8(pid).unwrap().trim().parse().unwrap();
        drop(events);
        assert!(gone(pid).await, "{pid} still runs");
    }

    /// Through the tool server, a connection carries a port's bytes both
    /// ways. Once the client closes its half, the port reads to its end;
    /// once the port closes, the client does. A connection that carries
    /// nothing for a while is closed, and one to a port nothing listens on
    /// fails.
    #[tokio::test]
    async fn a_connection_reaches_a_port() {
        let home = tempfile::tempdir().unwrap();
        let local = LocalComputer::new(home.path().to_owned());
        let addr = server(Arc::new(local)).await;
        let remote = RemoteComputer::new(addr, ComputerState::Ready);

        // Echoes what it reads, then says bye once the client has closed.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let (mut reader, mut writer) = stream.split();
                    let _ = tokio::io::copy(&mut reader, &mut writer).await;
                    let _ = writer.write_all(b"bye").await;
                });
            }
        });
        let mut connection = remote.connect(port).await.unwrap();
        connection.write_all(b"hello").await.unwrap();
        let mut echoed = [0; 5];
        connection.read_exact(&mut echoed).await.unwrap();
        assert_eq!(&echoed, b"hello");
        connection.shutdown().await.unwrap();
        let mut rest = Vec::new();
        connection.read_to_end(&mut rest).await.unwrap();
        assert_eq!(rest, b"bye");

        // Silent on both ends, it is closed.
        let mut connection = remote.connect(port).await.unwrap();
        let mut rest = Vec::new();
        let read = connection.read_to_end(&mut rest);
        tokio::time::timeout(protocol::IDLE * 20, read)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rest, b"");

        // Says hi, then closes, whatever the client does.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let _ = stream.write_all(b"hi").await;
            }
        });
        let mut connection = remote.connect(port).await.unwrap();
        let mut said = Vec::new();
        connection.read_to_end(&mut said).await.unwrap();
        assert_eq!(said, b"hi");

        // Nothing listens on a port that was just freed.
        let freed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = freed.local_addr().unwrap().port();
        drop(freed);
        let refused = remote.connect(port).await.err();
        let Some(ComputerError::Other(msg)) = refused else {
            panic!("Not refused: {refused:?}");
        };
        assert!(msg.contains(&port.to_string()), "{msg}");
    }

    /// A page in the agent's browser can post to the tool server's port, a
    /// call's frame in the body. The server hangs up without an answer, and
    /// runs nothing.
    #[tokio::test]
    async fn the_tool_server_hangs_up_on_http() {
        let home = tempfile::tempdir().unwrap();
        let local = LocalComputer::new(home.path().to_owned());
        let addr = server(Arc::new(local)).await;

        let call = serde_json::to_vec(&Call::from(sh("touch posted"))).unwrap();
        let len = u32::try_from(call.len()).unwrap().to_be_bytes();
        let body = [&len[..], &call].concat();
        let head = format!(
            "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
            body.len(),
        );
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(&body).await.unwrap();
        let mut answer = Vec::new();
        // A reset, as the server may close before it has read it all.
        let _ = stream.read_to_end(&mut answer).await;
        assert_eq!(answer, b"");
        assert!(!home.path().join("posted").exists());
    }

    /// A computer whose reads take a while.
    struct Slow;

    #[async_trait]
    impl Computer for Slow {
        fn state(&self) -> ComputerState {
            ComputerState::Ready
        }

        async fn ready(&self) -> Result<(), ComputerError> {
            Ok(())
        }

        async fn exec(&self, _: Exec) -> Result<ExecStream, ComputerError> {
            Err(ComputerError::Unavailable)
        }

        fn expand_home(&self, path: &Path) -> PathBuf {
            path.to_owned()
        }

        async fn read(
            &self,
            _: &Path,
            _: Option<Range<u64>>,
        ) -> Result<FileRead, ComputerError> {
            tokio::time::sleep(protocol::PATIENCE * 4).await;
            let data = b"late".to_vec();
            Ok(FileRead { data, size: 4 })
        }

        async fn stat(&self, _: &Path) -> Result<FileStat, ComputerError> {
            Err(ComputerError::Unavailable)
        }

        async fn write(&self, _: &Path, _: &[u8]) -> Result<(), ComputerError> {
            Err(ComputerError::Unavailable)
        }

        async fn append(
            &self,
            _: &Path,
            _: &[u8],
            _: bool,
        ) -> Result<(), ComputerError> {
            Err(ComputerError::Unavailable)
        }

        async fn list(&self, _: &Path) -> Result<Vec<DirEntry>, ComputerError> {
            Err(ComputerError::Unavailable)
        }

        async fn create_dir(&self, _: &Path) -> Result<(), ComputerError> {
            Err(ComputerError::Unavailable)
        }

        async fn rename(
            &self,
            _: &Path,
            _: &Path,
            _: bool,
        ) -> Result<(), ComputerError> {
            Err(ComputerError::Unavailable)
        }

        async fn replace(
            &self,
            _: &Path,
            _: &Path,
        ) -> Result<(), ComputerError> {
            Err(ComputerError::Unavailable)
        }

        async fn remove(&self, _: &Path, _: bool) -> Result<(), ComputerError> {
            Err(ComputerError::Unavailable)
        }

        async fn disk(&self) -> Result<Disk, ComputerError> {
            Err(ComputerError::Unavailable)
        }

        async fn connect(&self, _: u16) -> Result<Connection, ComputerError> {
            Err(ComputerError::Unavailable)
        }
    }

    /// A call, or a command, that runs longer than a client waits to hear
    /// from the server goes on, as the server's heartbeats say it still
    /// runs. A server that goes quiet is given up on, and a client that
    /// sends no call is dropped.
    #[tokio::test]
    async fn calls_have_deadlines() {
        let addr = server(Arc::new(Slow)).await;
        let remote = RemoteComputer::new(addr, ComputerState::Ready);
        let read = remote.read(Path::new("a"), None).await;
        assert_eq!(read.unwrap().data, b"late");

        let home = tempfile::tempdir().unwrap();
        let local = LocalComputer::new(home.path().to_owned());
        let addr = server(Arc::new(local)).await;
        let remote = RemoteComputer::new(addr, ComputerState::Ready);
        let exec = sh("sleep 0.3; echo hi");
        let (stdout, _, status) =
            remote.exec(exec).await.unwrap().output().await;
        let hi = (&b"hi\n"[..], Some(ExitStatus::Code(0)));
        assert_eq!((&stdout[..], status), hi);

        // A server that never answers.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let quiet = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((stream, _)) = listener.accept().await {
                held.push(stream);
            }
        });
        let remote = RemoteComputer::new(quiet, ComputerState::Ready);
        let read = remote.read(Path::new("a"), None).await;
        let Err(ComputerError::Other(msg)) = read else {
            panic!("Not given up on: {read:?}");
        };
        assert!(msg.contains("quiet"), "{msg}");

        // A client that sends no call.
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let mut buf = [0; 1];
        let read = tokio::time::timeout(
            protocol::PATIENCE * 10,
            tokio::io::AsyncReadExt::read(&mut stream, &mut buf),
        );
        assert_eq!(read.await.unwrap().unwrap(), 0);
    }

    /// A tool server older than the disk's measure, or than `stat`, hangs
    /// up on it, as on any call it can't read, which fails it.
    #[tokio::test]
    async fn an_older_tool_server_fails_newer_calls() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let _ = protocol::recv::<serde_json::Value>(&mut stream).await;
            }
        });
        let remote = RemoteComputer::new(addr, ComputerState::Ready);
        let disk = remote.disk().await;
        assert!(matches!(disk, Err(ComputerError::Other(_))), "{disk:?}");
        let stat = remote.stat(Path::new("a")).await;
        assert!(matches!(stat, Err(ComputerError::Other(_))), "{stat:?}");
    }

    /// A tool server older than the size leaves it out of a read, which has
    /// it from the directory's listing instead.
    #[tokio::test]
    async fn an_older_tool_servers_read_has_a_size() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let call = protocol::recv(&mut stream).await.unwrap().unwrap();
                let reply = match call {
                    Call::Read { .. } =>
                        serde_json::json!({ "kind": "data", "data": "aGk=" }),
                    Call::List { .. } => serde_json::json!({
                        "kind": "entries",
                        "entries": [{ "name": "a.txt", "kind": "file", "size": 9 }],
                    }),
                    other => panic!("{other:?}"),
                };
                protocol::send(&mut stream, &reply).await.unwrap();
            }
        });
        let remote = RemoteComputer::new(addr, ComputerState::Ready);
        let path = Path::new("docs/a.txt");
        let read = remote.read(path, Some(0..2)).await.unwrap();
        let data = b"hi".to_vec();
        assert_eq!(read, FileRead { data, size: 9 });
        // A whole file's size is what was read.
        assert_eq!(remote.read(path, None).await.unwrap().size, 2);
    }

    /// Its state is its owner's to set, and a call made before it is ready
    /// waits for it.
    #[tokio::test]
    async fn the_remote_computer_waits_until_ready() {
        let memory = Arc::new(MemoryComputer::new(ComputerState::Ready));
        memory.on_exec(|_| crate::test_utils::ExecOutput {
            stdout: b"hi".to_vec(),
            stderr: Vec::new(),
            status: ExitStatus::Code(0),
        });
        let addr = server(memory.clone()).await;
        let remote = RemoteComputer::new(addr, ComputerState::Starting);
        let wait = async {
            remote.ready().await.unwrap();
            remote.exec(sh("echo hi")).await.unwrap().output().await
        };
        let start = async { remote.set_state(ComputerState::Ready) };
        let ((stdout, _, status), ()) = tokio::join!(wait, start);
        let hi = (&b"hi"[..], Some(ExitStatus::Code(0)));
        assert_eq!((&stdout[..], status), hi);
        assert_eq!(memory.execs().len(), 1);

        remote.set_state(ComputerState::Failed);
        assert_eq!(remote.ready().await, Err(ComputerError::Unavailable));

        // No tool server. Port 1 has none, and is never given out to a test.
        let addr = SocketAddr::from(([127, 0, 0, 1], 1));
        let remote = RemoteComputer::new(addr, ComputerState::Ready);
        assert_eq!(remote.ping().await, Err(ComputerError::Unavailable));
        let error = remote.read(Path::new("a"), None).await;
        assert_eq!(error, Err(ComputerError::Unavailable));
    }
}
