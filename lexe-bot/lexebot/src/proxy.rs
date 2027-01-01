//! A machine home's `tinfoil-proxy`: Tinfoil's own program, patched only to
//! refuse requests from web pages, which checks Tinfoil's enclave before a
//! turn reaches it. For the models, that is the enclave of Tinfoil's router,
//! which, Tinfoil says, checks the model's enclave in turn before passing a
//! request on to it. The proxy checks the enclave's hardware evidence and
//! that its code is Tinfoil's signed release, then listens on loopback and
//! passes each request on over TLS pinned to the key the enclave attested.
//!
//! A home whose provider is Tinfoil's runs it as a child process, once it
//! has said it is the version `lexebot` runs, and sends every turn through
//! it, none until it has checked the enclave. It runs a second one for its
//! searches, pinned to Tinfoil's search enclave ([`Serves::Search`]). A
//! cloud home's host runs the same program, of the same version, as two
//! services.

use std::{
    convert::Infallible,
    env,
    ffi::OsString,
    fs, future, io,
    net::SocketAddr,
    os::unix::fs::MetadataExt,
    path::{self, Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};
#[cfg(test)]
use std::{os::unix::fs::PermissionsExt, process::Command as StdCommand};

use async_trait::async_trait;
use lexe_bot_agent::provider::{
    Provider, ProviderError, Request, ResponseStream, openai::OpenAi,
};
use lexe_bot_core::api;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command},
    sync::{oneshot, watch},
    time::Instant,
};

use crate::{
    backend::{Backend, BackendError, Backoff},
    tap::Connect,
};

/// A machine home's proxy, as found at its start.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Proxy {
    /// Its program, or why there is none.
    pub program: Result<PathBuf, String>,
    pub serves: Serves,
    /// The server's path, such as `/v1`, which requests keep at the proxy.
    pub path: String,
    /// How long each start has to check the enclave and listen.
    pub ready_within: Duration,
}

/// Which of Tinfoil's enclaves a proxy checks and passes requests on to.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Serves {
    /// The router's, which Tinfoil's SDK picks from Tinfoil's routers, and
    /// which passes each request on to the model's.
    Models,
    /// Tinfoil's search server's, pinned to its host and to the repository
    /// whose signed release it must run.
    Search,
}

/// Where the proxy is in its checks.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// It is starting, or starting again after it exited.
    Starting,
    /// It checked the enclave, said its version, the one `lexebot` runs,
    /// and listens at this address.
    Ready {
        address: SocketAddr,
        version: String,
    },
    /// It couldn't, for this reason, and is started again from time to
    /// time.
    Failed(String),
}

/// The running proxy, as turns reach it.
#[derive(Clone)]
pub struct Proxied {
    state: watch::Receiver<State>,
    path: String,
    ready_within: Duration,
}

/// A client of the provider through the proxy, with a key `home/start`
/// gave.
struct Client {
    proxied: Proxied,
    key: String,
    /// The client of the proxy's address, as of its last start.
    inner: Mutex<Option<(SocketAddr, Arc<OpenAi>)>>,
}

/// What stderr said about the proxy's start.
#[derive(Default)]
struct StartupLog {
    first_error: Option<String>,
    acknowledged_go: bool,
}

impl Proxy {
    /// Tinfoil's endpoint, which `lexebot login` names unless told another.
    pub const TINFOIL_URL: &str = "https://inference.tinfoil.sh/v1";
    /// The version a machine home's proxy must say it is: the one
    /// lexe.cloud's image pins in
    /// `public/lexe-cloud/nix/pkgs/tinfoil-proxy/source.json`, so that a
    /// cloud home and a machine home check the enclave alike.
    pub const VERSION: &str = "0.4.1";
    /// The program's name, beside `lexebot`'s.
    pub const PROGRAM: &str = "tinfoil-proxy";
    /// Names the program, in place of the one beside `lexebot`.
    pub const VAR: &str = "LEXEBOT_TINFOIL_PROXY";
    pub const READY_WITHIN: Duration = Duration::from_secs(60);
    /// The longest verification document read.
    pub(crate) const MAX_DOCUMENT: usize = 64 << 10;
    /// How long a read of the document may take.
    const READ_WITHIN: Duration = Duration::from_secs(5);

    /// The proxy of a machine home whose provider is at `provider_url`, if
    /// that is Tinfoil's: the program [`Self::VAR`] names, or else the one
    /// beside this executable. Never one on `$PATH`, where a program earlier
    /// on it would see every turn.
    pub fn of(provider_url: &str) -> Option<Self> {
        let url = reqwest::Url::parse(provider_url).ok()?;
        let tinfoil = reqwest::Url::parse(Self::TINFOIL_URL).expect("A URL");
        if url.host_str() != tinfoil.host_str() {
            return None;
        }
        let var = env::var_os(Self::VAR).filter(|var| !var.is_empty());
        Some(Self {
            program: Self::program(var, env::current_exe()),
            serves: Serves::Models,
            path: url.path().to_owned(),
            ready_within: Self::READY_WITHIN,
        })
    }

    /// The proxy for the searches of a home whose models this one serves:
    /// the same program, pinned to Tinfoil's search enclave.
    pub fn search(&self) -> Self {
        Self {
            program: self.program.clone(),
            serves: Serves::Search,
            path: "/mcp".to_owned(),
            ready_within: self.ready_within,
        }
    }

    /// The program: `var`'s path, made absolute, if set, else the one beside
    /// `exe`, this executable, with its links resolved.
    fn program(
        var: Option<OsString>,
        exe: io::Result<PathBuf>,
    ) -> Result<PathBuf, String> {
        if let Some(var) = var {
            let name = Self::VAR;
            return path::absolute(&var)
                .map_err(|e| format!("{name} can't be made absolute: {e}"));
        }
        let exe = exe.and_then(fs::canonicalize).map_err(|e| {
            format!("lexebot can't find its own executable: {e}")
        })?;
        let dir = exe.parent().unwrap_or(Path::new("/"));
        Ok(dir.join(Self::PROGRAM))
    }

    /// Runs the proxy, again after the house backoff whenever it exits or
    /// fails, until the returned future is dropped, which kills it. The
    /// returned [`Proxied`] tells its state, and makes its clients.
    pub fn run(
        self,
        quiet_while_serving: bool,
    ) -> (Proxied, impl Future<Output = Infallible>) {
        let (state, receiver) = watch::channel(State::Starting);
        let proxied = Proxied {
            state: receiver,
            path: self.path.clone(),
            ready_within: self.ready_within,
        };
        let running = async move {
            let enclave = self.serves.enclave();
            let mut backoff = Backoff::new();
            loop {
                match self.once(&state, quiet_while_serving).await {
                    Ok(status) => {
                        tracing::warn!(
                            "tinfoil-proxy for {enclave} exited ({status}); \
                             starting it again"
                        );
                        state.send_replace(State::Starting);
                        // It got ready, so the backoff starts over.
                        backoff = Backoff::new();
                    }
                    Err(why) => {
                        // Said once, not at each try.
                        let again = matches!(
                            &*state.borrow(),
                            State::Failed(was) if *was == why
                        );
                        if !again {
                            tracing::warn!(
                                "tinfoil-proxy couldn't check {enclave}: {why}"
                            );
                        }
                        state.send_replace(State::Failed(why));
                    }
                }
                backoff.wait().await;
            }
        };
        (proxied, running)
    }

    /// Runs the program once: until it has said its version and checked the
    /// enclave, as it tells `state`, then until it exits, returning how.
    /// Reports a nonzero exit before the proxy acknowledges `go` as a
    /// failed start.
    ///
    /// Once the proxy has checked the enclave, it prints a ready line and
    /// waits up to 60 s for `go` on stdin before it serves. `lexebot`
    /// writes `go` as soon as it reads that line, waiting on nothing between.
    async fn once(
        &self,
        state: &watch::Sender<State>,
        quiet_while_serving: bool,
    ) -> Result<ExitStatus, String> {
        let program = self.program.as_deref().map_err(String::clone)?;
        helpers::ensure_ours(program)?;
        let deadline = Instant::now() + self.ready_within;
        let version = self.version(program, deadline).await?;
        let shown = program.display();
        let mut child = helpers::command(program, self.serves)
            .spawn()
            .map_err(|e| format!("{shown} doesn't run: {e}"))?;
        let stdin = child.stdin.take().expect("Piped");
        let stdout = child.stdout.take().expect("Piped");
        let stderr = child.stderr.take().expect("Piped");
        let (ready, listening) = oneshot::channel();
        tokio::spawn(helpers::read_events(stdout, ready));
        let mut lines = BufReader::new(stderr).lines();

        let mut log = StartupLog::default();
        let ready = async {
            tokio::select! {
                Ok(address) = listening => {
                    if helpers::go(stdin).await.is_ok() {
                        return Ok(address);
                    }
                    log.read(&mut lines, true).await;
                }
                () = log.read(&mut lines, true) => (),
            }
            Err(child.wait().await)
        };
        let ready = tokio::time::timeout_at(deadline, ready).await;
        let address = match ready {
            Ok(Ok(address)) => address,
            Ok(Err(status)) => return Err(log.failure(status)),
            Err(_) => {
                helpers::kill(&mut child).await;
                return Err(Self::not_ready(self.ready_within));
            }
        };

        let enclave = self.serves.enclave();
        tracing::info!(
            "tinfoil-proxy {version} checked {enclave}, and listens at \
             {address}"
        );
        state.send_replace(State::Ready { address, version });

        // Requests can reach the child as soon as it reads `go`.
        log.read(&mut lines, !quiet_while_serving).await;
        let status = child.wait().await.map_err(|e| e.to_string())?;
        // A concurrent fork can hold the stdin reader until exec, so a
        // successful write doesn't mean the proxy read `go`.
        if !status.success() && !log.acknowledged_go {
            return Err(log.failure(Ok(status)));
        }
        Ok(status)
    }

    /// The version `program` says it is, which must be [`Self::VERSION`],
    /// by `deadline`. Fails with why it isn't, saying what to do.
    async fn version(
        &self,
        program: &Path,
        deadline: Instant,
    ) -> Result<String, String> {
        let said = tokio::time::timeout_at(deadline, helpers::version(program));
        let version = said
            .await
            .unwrap_or_else(|_| Err(Self::not_ready(self.ready_within)))?;
        let expected = Self::VERSION;
        if version == expected {
            return Ok(version);
        }
        let is = match version.as_str() {
            // What a build that wasn't stamped with its version says.
            "devel" => "was built without a version".to_owned(),
            _ => format!("is {version}"),
        };
        let shown = program.display();
        let var = Self::VAR;
        Err(format!(
            "tinfoil-proxy {is}, and lexebot runs {expected}; put \
             tinfoil-proxy {expected} at {shown}, or name one in {var}, as \
             lexebot's README says"
        ))
    }

    /// The verification document of the proxy at `address`, which says
    /// what it last verified. Fails with why it can't be read.
    pub(crate) async fn document(
        address: SocketAddr,
    ) -> Result<Vec<u8>, String> {
        // On loopback, so never through a proxy `HTTP_PROXY` names, nor
        // wherever a redirect points.
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Self::READ_WITHIN)
            .build()
            .expect("A client of loopback builds");
        let url = format!("http://{address}/verification-document");
        let response = client.get(url).send().await;
        let response = response.map_err(|e| e.without_url().to_string())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("it answered {status}"));
        }
        let body = Backend::body(response, Self::MAX_DOCUMENT).await;
        body.map_err(|e| match e {
            BackendError::TooLong { max } => {
                format!("its document is over {max} bytes")
            }
            e => e.to_string(),
        })
    }

    /// Why a turn fails while the proxy isn't ready within `ready_within`.
    fn not_ready(ready_within: Duration) -> String {
        format!(
            "tinfoil-proxy didn't finish its checks within {ready_within:?}"
        )
    }
}

impl Serves {
    /// The enclave, in a log's words.
    fn enclave(self) -> &'static str {
        match self {
            Self::Models => "Tinfoil's router enclave",
            Self::Search => "Tinfoil's search enclave",
        }
    }

    /// The flags that pick the enclave, after the proxy's own.
    fn pin(self) -> &'static [&'static str] {
        match self {
            Self::Models => &[],
            Self::Search => &[
                "--host",
                "websearch.tinfoil.sh",
                "--repo",
                "tinfoilsh/confidential-websearch",
            ],
        }
    }
}

impl Proxied {
    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }

    /// Returns at the next change of its state that this hasn't returned
    /// for; never once the proxy has stopped.
    pub(crate) async fn changed(&mut self) {
        if self.state.changed().await.is_err() {
            future::pending::<()>().await;
        }
    }

    /// A proxy whose state is what `state` holds, as a test sets it.
    #[cfg(test)]
    pub(crate) fn fake(state: watch::Receiver<State>) -> Self {
        Self {
            state,
            path: "/v1".to_owned(),
            ready_within: Proxy::READY_WITHIN,
        }
    }

    /// The server's URL at the proxy, once it has checked the enclave,
    /// waiting for that while it starts. Fails with why it hasn't.
    pub async fn url(&self) -> Result<String, String> {
        Ok(self.url_at(self.ready().await?))
    }

    /// The server's URL at the proxy's `address`.
    fn url_at(&self, address: SocketAddr) -> String {
        let path = &self.path;
        format!("http://{address}{path}")
    }

    /// Makes clients that call the provider through the proxy.
    pub fn connect(&self) -> Connect {
        let proxied = self.clone();
        Arc::new(move |provider: &api::Provider| {
            Arc::new(Client {
                proxied: proxied.clone(),
                key: provider.key.clone(),
                inner: Mutex::new(None),
            })
        })
    }

    /// The proxy's address, once it has checked the enclave, waiting for
    /// that while it starts. Fails with why it hasn't.
    async fn ready(&self) -> Result<SocketAddr, String> {
        let mut state = self.state.clone();
        let ready = async {
            loop {
                match &*state.borrow_and_update() {
                    State::Starting => (),
                    State::Ready { address, .. } => return Ok(*address),
                    State::Failed(why) => return Err(why.clone()),
                }
                if state.changed().await.is_err() {
                    return Err("lexebot is stopping".to_owned());
                }
            }
        };
        tokio::time::timeout(self.ready_within, ready)
            .await
            .unwrap_or_else(|_| Err(Proxy::not_ready(self.ready_within)))
    }
}

#[async_trait]
impl Provider for Client {
    async fn stream(
        &self,
        request: Request,
    ) -> Result<ResponseStream, ProviderError> {
        let address = self
            .proxied
            .ready()
            .await
            .map_err(ProviderError::Unchecked)?;
        self.inner(address).stream(request).await
    }
}

impl Client {
    /// The client of the proxy at `address`.
    fn inner(&self, address: SocketAddr) -> Arc<OpenAi> {
        if let Some((at, client)) = &*self.inner.lock().unwrap()
            && *at == address
        {
            return client.clone();
        }

        // The home can't see this lock to stop when a panic poisons it, so
        // build the client, which can panic, outside it.
        let key = SecretString::new(self.key.clone());
        let url = self.proxied.url_at(address);
        let client = Arc::new(OpenAi::new(&url, Some(key)));
        *self.inner.lock().unwrap() = Some((address, client.clone()));
        client
    }
}

impl StartupLog {
    /// The pinned proxy logs this after reading `go`. A renamed or
    /// suppressed message can classify a later crash as a failed start.
    /// Readiness depends on the `go` write. Recheck the message on each
    /// proxy version bump.
    const SERVING: &str = "starting HTTP proxy server";

    /// Drains stderr and observes the acknowledgement. When quiet, no
    /// serving-phase stderr reaches diagnostics or a returned error.
    async fn read(
        &mut self,
        lines: &mut Lines<BufReader<ChildStderr>>,
        forward: bool,
    ) {
        while let Ok(Some(line)) = lines.next_line().await {
            if forward {
                tracing::debug!("tinfoil-proxy: {line}");
            }
            self.record(&line, forward);
        }
    }

    fn record(&mut self, line: &str, forward: bool) {
        #[derive(Deserialize)]
        struct Line {
            #[serde(default)]
            level: String,
            #[serde(default)]
            msg: String,
            error: Option<String>,
        }

        let Ok(line) = serde_json::from_str::<Line>(line) else {
            if !forward {
                return;
            }
            // What it prints as it exits, such as its usage.
            let line = line.trim();
            if !line.is_empty() {
                self.first_error.get_or_insert_with(|| line.to_owned());
            }
            return;
        };
        self.acknowledged_go |= line.msg == Self::SERVING;
        if forward && matches!(line.level.as_str(), "error" | "fatal" | "panic")
        {
            let msg = line.msg;
            self.first_error.get_or_insert_with(|| match line.error {
                Some(error) => format!("{msg}: {error}"),
                None => msg,
            });
        }
    }

    fn failure(self, status: io::Result<ExitStatus>) -> String {
        let status = status.map_or_else(|e| e.to_string(), |s| s.to_string());
        match self.first_error {
            Some(error) => format!("tinfoil-proxy failed ({status}): {error}"),
            None => format!("tinfoil-proxy failed ({status})"),
        }
    }
}

mod helpers {
    use super::*;

    /// The command of a proxy that `serves`: on loopback, at a port the
    /// system picks, logging JSON lines to stderr, and printing its events
    /// to stdout, the first once it is ready. It holds no credential, as the
    /// key goes in each request. With no `HOME`, it keeps its cache secret
    /// in memory and writes no file.
    pub(super) fn command(program: &Path, serves: Serves) -> Command {
        let mut command = base(program);
        command
            .args([
                "--bind",
                "127.0.0.1",
                "--port",
                "0",
                "--log-format",
                "json",
                "--transport",
                "tls",
                "--handshake",
            ])
            .args(serves.pin())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// A command of `program` with nothing of the user's in its
    /// environment. Killed when dropped, and on Linux when `lexebot` exits.
    fn base(program: &Path) -> Command {
        let mut command = Command::new(program);
        command.env_clear().kill_on_drop(true);
        #[cfg(target_os = "linux")]
        die_with_parent(&mut command);
        command
    }

    /// Has the system kill the child once `lexebot` exits, even as a crash
    /// or a SIGKILL ends it. Linux sends the signal as the thread that
    /// started the child exits, which a runtime's worker does only with the
    /// runtime, unless `block_in_place` hands it to the blocking pool.
    /// Nothing `lexebot` links calls `block_in_place`.
    #[cfg(target_os = "linux")]
    fn die_with_parent(command: &mut Command) {
        // SAFETY: Only reads this process's id.
        let parent = unsafe { libc::getpid() };
        // SAFETY: Between fork and exec, the closure makes only calls that
        // are async-signal-safe, and allocates nothing.
        unsafe {
            command.pre_exec(move || {
                if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                    return Err(io::Error::last_os_error());
                }
                // `lexebot` may have exited before the signal was set.
                if libc::getppid() != parent {
                    return Err(io::Error::from_raw_os_error(libc::ESRCH));
                }
                Ok(())
            });
        }
    }

    /// Refuses `program` unless it, the directory that holds it, and the
    /// one that holds the link to it are this user's or root's, and no one
    /// else may write them. Otherwise another user could replace what sees
    /// every turn.
    pub(super) fn ensure_ours(program: &Path) -> Result<(), String> {
        let shown = program.display();
        let real = program.canonicalize().map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => {
                let version = Proxy::VERSION;
                let var = Proxy::VAR;
                format!(
                    "there is no {shown}. lexebot's package puts \
                     tinfoil-proxy {version} beside lexebot; or name one in \
                     {var}, as lexebot's README says"
                )
            }
            _ => format!("{shown} can't be resolved: {e}"),
        })?;
        // SAFETY: Only reads this process's user id.
        let uid = unsafe { libc::getuid() };
        let dirs = [program.parent(), real.parent()].into_iter().flatten();
        for path in [real.as_path()].into_iter().chain(dirs) {
            let metadata = fs::metadata(path).map_err(|e| {
                format!("{} can't be read: {e}", path.display())
            })?;
            if let Some(why) =
                refusal(path, metadata.uid(), metadata.mode(), uid)
            {
                return Err(why);
            }
        }
        Ok(())
    }

    /// Why `path`, with `owner` and `mode`, is refused, if it is: unless
    /// user `uid` or root owns it, and no one else may write it.
    pub(super) fn refusal(
        path: &Path,
        owner: u32,
        mode: u32,
        uid: u32,
    ) -> Option<String> {
        let shown = path.display();
        if owner != uid && owner != 0 {
            return Some(format!(
                "{shown} belongs to another user (uid {owner}); chown it to \
                 yourself or root"
            ));
        }
        if mode & 0o022 != 0 {
            return Some(format!(
                "{shown} is writable by others (mode {mode:o}); chmod go-w it"
            ));
        }
        None
    }

    /// The version `program --version` says.
    pub(super) async fn version(program: &Path) -> Result<String, String> {
        let shown = program.display();
        let output = base(program)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .await
            .map_err(|e| format!("{shown} doesn't run: {e}"))?;
        let unsaid = "tinfoil-proxy didn't say its version";
        let status = output.status;
        if !status.success() {
            return Err(format!("{unsaid} ({status})"));
        }
        said_version(&output.stdout).ok_or_else(|| unsaid.to_owned())
    }

    /// The version in `output`, which `--version` prints as
    /// `tinfoil-proxy version 0.4.1` and a newline.
    pub(super) fn said_version(output: &[u8]) -> Option<String> {
        let output = str::from_utf8(output).ok()?.strip_suffix('\n')?;
        let version = output.strip_prefix("tinfoil-proxy version ")?;
        let plain = !version.is_empty()
            && version.chars().all(|c| c.is_ascii_graphic());
        plain.then(|| version.to_owned())
    }

    /// Reads the proxy's stdout to its end, sending `ready` the address of
    /// its ready line. The proxy goes on printing events as it serves,
    /// which would wait on a full pipe and kill it on a closed one, so this
    /// reads for as long as the proxy runs.
    pub(super) async fn read_events(
        stdout: ChildStdout,
        ready: oneshot::Sender<SocketAddr>,
    ) {
        let mut ready = Some(ready);
        let mut lines = BufReader::new(stdout).split(b'\n');
        while let Ok(Some(line)) = lines.next_segment().await {
            if let Some(address) = listens(&line)
                && let Some(ready) = ready.take()
            {
                let _ = ready.send(address);
            }
        }
    }

    /// The address `line` gives, if it is the proxy's ready line.
    pub(super) fn listens(line: &[u8]) -> Option<SocketAddr> {
        /// An event, in the fields read.
        #[derive(Deserialize)]
        struct Event {
            event: String,
            listen: Option<String>,
        }

        let Ok(event) = serde_json::from_slice::<Event>(line) else {
            // Without the line, which may hold anything.
            tracing::debug!("tinfoil-proxy printed a line that isn't an event");
            return None;
        };
        match event.event.as_str() {
            "ready" => event.listen?.parse().ok(),
            // A `verification` line says the proxy verified the enclave
            // anew, which the checker reads once its last read is stale; a
            // `tokens` line counts the tokens it passed on.
            _ => None,
        }
    }

    /// Writes `go` to the proxy's stdin and closes the writer.
    pub(super) async fn go(mut stdin: ChildStdin) -> io::Result<()> {
        stdin.write_all(b"go\n").await
    }

    /// Kills `child` and waits for it.
    pub(super) async fn kill(child: &mut Child) {
        if let Err(e) = child.kill().await {
            tracing::warn!("Failed to kill tinfoil-proxy: {e}");
        }
    }
}

#[cfg(test)]
pub(crate) fn write_fake_proxy(program: &Path, script: &str) {
    // Keep the writable descriptor out of the test runner. A concurrent
    // fork could inherit it and make exec fail with ETXTBSY.
    let written = StdCommand::new("/bin/sh")
        .env_clear()
        .args(["-c", "umask 077; printf '%s' \"$2\" > \"$1\"", "write-fake"])
        .arg(program)
        .arg(script)
        .status()
        .unwrap();
    assert!(
        written.success(),
        "Writing the fake proxy failed: {written}"
    );
    fs::set_permissions(program, fs::Permissions::from_mode(0o700)).unwrap();
}

#[cfg(test)]
mod test {
    use super::*;

    /// The version is lexe.cloud's pin.
    #[test]
    fn the_version_is_lexe_clouds() {
        #[derive(Deserialize)]
        struct Source {
            version: String,
        }
        let json = include_str!(
            "../../../lexe-cloud/nix/pkgs/tinfoil-proxy/source.json"
        );
        let source = serde_json::from_str::<Source>(json).unwrap();
        assert_eq!(source.version, Proxy::VERSION);
    }

    /// Tinfoil's URLs run the proxy, keeping their path, and the search's
    /// beside it; others don't.
    #[test]
    fn only_tinfoil_runs_the_proxy() {
        let proxy = Proxy::of(Proxy::TINFOIL_URL).unwrap();
        assert_eq!(proxy.serves, Serves::Models);
        assert_eq!(proxy.path, "/v1");
        assert_eq!(proxy.ready_within, Proxy::READY_WITHIN);
        let search = proxy.search();
        assert_eq!(search.program, proxy.program);
        assert_eq!(search.serves, Serves::Search);
        assert_eq!(search.path, "/mcp");
        let proxy = Proxy::of("https://inference.tinfoil.sh/v1/").unwrap();
        assert_eq!(proxy.path, "/v1/");
        let others = [
            "https://inference.example/v1",
            "https://tinfoil.sh/v1",
            "http://127.0.0.1:7445/v1",
            "not a url",
        ];
        for url in others {
            assert_eq!(Proxy::of(url), None, "{url}");
        }
    }

    /// The variable's program, else the one beside the executable.
    #[test]
    fn the_program_is_the_variables_or_beside_lexebot() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().canonicalize().unwrap();
        let exe = dir.join("lexebot");
        fs::write(&exe, "").unwrap();

        let var = Some(OsString::from("/opt/tinfoil-proxy"));
        let program = Proxy::program(var, Ok(exe.clone())).unwrap();
        assert_eq!(program, Path::new("/opt/tinfoil-proxy"));
        let var = Some(OsString::from("bin/tinfoil-proxy"));
        let program = Proxy::program(var, Ok(exe.clone())).unwrap();
        assert!(program.is_absolute());
        assert!(program.ends_with("bin/tinfoil-proxy"));

        let program = Proxy::program(None, Ok(exe.clone())).unwrap();
        assert_eq!(program, dir.join(Proxy::PROGRAM));
        // Beside the executable a link names.
        let link = dir.join("link");
        std::os::unix::fs::symlink(&exe, &link).unwrap();
        assert_eq!(Proxy::program(None, Ok(link)).unwrap(), program);

        let gone = Err(io::Error::from(io::ErrorKind::NotFound));
        assert!(Proxy::program(None, gone).is_err());
    }

    /// A program, or its directory, that others may write is refused.
    #[test]
    fn a_program_others_may_write_is_refused() {
        let set = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap()
        };
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap().join("bin");
        fs::create_dir(&dir).unwrap();
        set(&dir, 0o755);
        let program = dir.join(Proxy::PROGRAM);
        fs::write(&program, "").unwrap();
        set(&program, 0o755);
        helpers::ensure_ours(&program).unwrap();

        for mode in [0o775, 0o757] {
            set(&program, mode);
            let error = helpers::ensure_ours(&program).unwrap_err();
            let shown = program.display();
            let said = format!(
                "{shown} is writable by others (mode 100{mode:o}); chmod go-w \
                 it"
            );
            assert_eq!(error, said);
        }
        set(&program, 0o755);

        set(&dir, 0o775);
        let error = helpers::ensure_ours(&program).unwrap_err();
        assert!(
            error.starts_with(&format!("{} is", dir.display())),
            "{error}"
        );
        set(&dir, 0o755);

        // A link in a directory others may write, to a program that is fine.
        let open = temp.path().canonicalize().unwrap().join("open");
        fs::create_dir(&open).unwrap();
        set(&open, 0o777);
        let link = open.join(Proxy::PROGRAM);
        std::os::unix::fs::symlink(&program, &link).unwrap();
        let error = helpers::ensure_ours(&link).unwrap_err();
        assert!(
            error.starts_with(&format!("{} is", open.display())),
            "{error}"
        );

        let missing = dir.join("missing");
        let error = helpers::ensure_ours(&missing).unwrap_err();
        assert!(error.contains(Proxy::VAR), "{error}");
    }

    /// A program, or its directory, that a user other than this one or root
    /// owns is refused. Making another user's file takes root, so that case
    /// goes through the uid alone.
    #[test]
    fn a_program_another_user_owns_is_refused() {
        helpers::ensure_ours(Path::new("/bin/sh")).unwrap();

        let program = Path::new("/Users/Shared/bin/tinfoil-proxy");
        let (uid, other) = (501, 502);
        let mode = 0o100755;
        assert_eq!(helpers::refusal(program, uid, mode, uid), None);
        assert_eq!(helpers::refusal(program, 0, mode, uid), None);
        let said = "/Users/Shared/bin/tinfoil-proxy belongs to another user \
                    (uid 502); chown it to yourself or root";
        let refused = helpers::refusal(program, other, mode, uid);
        assert_eq!(refused.as_deref(), Some(said));
    }

    /// The ready line says where the proxy listens; no other line does.
    #[test]
    fn the_ready_line_says_where_it_listens() {
        let ready = br#"{"event":"ready","listen":"127.0.0.1:54321","verification":{"enclave":"inference.tinfoil.sh"}}"#;
        let address = helpers::listens(ready);
        assert_eq!(address, Some(SocketAddr::from(([127, 0, 0, 1], 54321))));

        let others: [&[u8]; 6] = [
            br#"{"event":"verification","verification":{}}"#,
            br#"{"event":"tokens","upstreamed":12,"downstreamed":34}"#,
            br#"{"event":"ready","listen":"localhost:54321"}"#,
            br#"{"event":"ready"}"#,
            br#"{"level":"info","msg":"starting HTTP proxy server"}"#,
            b"\xff not JSON",
        ];
        for line in others {
            assert_eq!(helpers::listens(line), None, "{line:?}");
        }
    }

    /// The proxy's log says what failed: its first error, or else the
    /// first line that isn't JSON.
    #[test]
    fn the_log_says_what_failed() {
        let mut log = StartupLog::default();
        let starting = r#"{"level":"info","msg":"initializing secure client"}"#;
        log.record(starting, true);
        assert_eq!(log.first_error, None);

        log.record(FAILURE_LOG, true);
        log.record("Error: attestation failed", true);
        let said = "failed to create HTTP client: attestation failed";
        assert_eq!(log.first_error.as_deref(), Some(said));

        let mut log = StartupLog::default();
        log.record("", true);
        log.record("Error: unknown flag: --port", true);
        log.record("Usage:", true);
        let said = "Error: unknown flag: --port";
        assert_eq!(log.first_error.as_deref(), Some(said));
    }

    /// `--version` says the version in one line; nothing else does.
    #[test]
    fn the_version_line_says_the_version() {
        let said = helpers::said_version;
        assert_eq!(said(b"tinfoil-proxy version 0.4.1\n").unwrap(), "0.4.1");
        assert_eq!(said(b"tinfoil-proxy version devel\n").unwrap(), "devel");
        let others: [&[u8]; 6] = [
            b"tinfoil-proxy version 0.4.1",
            b"tinfoil-proxy version \n",
            b"tinfoil-proxy version 0.4.1 extra\n",
            b"tinfoil-proxy version 0.4.1\nmore\n",
            b"other version 0.4.1\n",
            b"tinfoil-proxy version \xff\n",
        ];
        for output in others {
            assert_eq!(said(output), None, "{output:?}");
        }
    }

    /// A ready proxy is told `go` and has its stdin closed, and is then
    /// ready at the address its ready line says, as the version it says.
    #[tokio::test]
    async fn a_proxy_is_told_go_once_ready() {
        let fake = Fake::new(
            Proxy::VERSION,
            &format!(
                "echo '{READY}'\n\
                 read go\n\
                 echo \"$go\" > \"$dir/stdin\"\n\
                 while read more; do :; done\n\
                 : > \"$dir/closed\"\n\
                 echo '{{\"event\":\"tokens\",\"upstreamed\":1}}'"
            ),
        );
        let (state, receiver) = watch::channel(State::Starting);
        let proxy = fake.proxy();
        let once = proxy.once(&state, false);
        let exited = tokio::time::timeout(Duration::from_secs(10), once);
        assert!(exited.await.unwrap().unwrap().success());

        let ready = State::Ready {
            address: SocketAddr::from(([127, 0, 0, 1], 54321)),
            version: Proxy::VERSION.to_owned(),
        };
        assert_eq!(*receiver.borrow(), ready);
        assert_eq!(fs::read_to_string(fake.dir.join("stdin")).unwrap(), "go\n");
        assert!(fake.ran("closed"));
    }

    /// A program that says another version is never started.
    #[tokio::test]
    async fn another_version_never_starts() {
        let cases = [
            ("0.2.3", "is 0.2.3"),
            ("0.3.0", "is 0.3.0"),
            ("devel", "was built without a version"),
        ];
        for (version, is) in cases {
            let fake = Fake::new(version, &format!("echo '{READY}'"));
            let (state, _) = watch::channel(State::Starting);
            let error = fake.proxy().once(&state, false).await.unwrap_err();
            let shown = fake.program.display();
            let said = format!(
                "tinfoil-proxy {is}, and lexebot runs 0.4.1; put \
                 tinfoil-proxy 0.4.1 at {shown}, or name one in \
                 LEXEBOT_TINFOIL_PROXY, as lexebot's README says"
            );
            assert_eq!(error, said);
            assert!(fake.ran("version"));
            assert!(!fake.ran("started"));
        }
    }

    /// A program that others may write is never run, even to ask its
    /// version.
    #[tokio::test]
    async fn a_refused_program_never_runs() {
        let fake = Fake::new(Proxy::VERSION, &format!("echo '{READY}'"));
        let mode = fs::Permissions::from_mode(0o775);
        fs::set_permissions(&fake.program, mode).unwrap();
        let (state, _) = watch::channel(State::Starting);
        let error = fake.proxy().once(&state, false).await.unwrap_err();
        assert!(error.contains("is writable by others"), "{error}");
        assert!(!fake.ran("version"));
        assert!(!fake.ran("started"));
    }

    /// A proxy that exits before it is ready, or before it reads `go`,
    /// says why: its first error, and how it exited.
    #[tokio::test]
    async fn a_proxy_that_exits_says_why() {
        let bodies = [
            format!("echo '{FAILURE_LOG}' >&2\nexit 1"),
            format!(
                "exec 0<&-\necho '{FAILURE_LOG}' >&2\necho '{READY}'\nexit 1"
            ),
        ];
        for body in bodies {
            let fake = Fake::new(Proxy::VERSION, &body);
            let (state, _) = watch::channel(State::Starting);
            let error = fake.proxy().once(&state, false).await.unwrap_err();
            assert_eq!(error, START_FAILURE, "{body}");
        }
    }

    #[tokio::test]
    async fn a_proxy_that_exits_with_stdin_held_still_fails_to_start() {
        // The duplicate stands in for a concurrent fork that holds the
        // pipe open. Reading from it makes the fake wait for the write.
        let fake = Fake::new(
            Proxy::VERSION,
            &format!(
                "exec 3<&0\n\
                 exec 0<&-\n\
                 echo '{READY}'\n\
                 read go <&3 && [ \"$go\" = go ] || exit 2\n\
                 echo '{FAILURE_LOG}' >&2\n\
                 echo 'Error: later error' >&2\n\
                 exit 1"
            ),
        );
        let deadline = Duration::from_secs(10);
        let proxy = fake.proxy();
        let (state, observed) = watch::channel(State::Starting);
        let result =
            tokio::time::timeout(deadline, proxy.once(&state, false)).await;
        assert_eq!(result.unwrap().unwrap_err(), START_FAILURE);
        assert!(matches!(*observed.borrow(), State::Ready { .. }));

        let (mut proxied, run) = proxy.run(false);
        let failed = async {
            loop {
                if let State::Failed(why) = proxied.state() {
                    return why;
                }
                proxied.changed().await;
            }
        };
        let why = tokio::select! {
            result = tokio::time::timeout(deadline, failed) => result.unwrap(),
            never = run => match never {},
        };
        assert_eq!(why, START_FAILURE);
        assert_eq!(proxied.url().await.unwrap_err(), START_FAILURE);
    }

    #[tokio::test]
    async fn a_proxy_that_acknowledges_go_can_exit_with_an_error() {
        let fake = Fake::new(
            Proxy::VERSION,
            &format!(
                "echo '{READY}'\n\
                 read go && [ \"$go\" = go ] || exit 2\n\
                 echo '{{\"level\":\"info\",\"msg\":\"starting HTTP proxy server\"}}' >&2\n\
                 echo '{FAILURE_LOG}' >&2\n\
                 exit 1"
            ),
        );
        let (state, observed) = watch::channel(State::Starting);
        let proxy = fake.proxy();
        let exited = tokio::time::timeout(
            Duration::from_secs(10),
            proxy.once(&state, false),
        );
        assert_eq!(exited.await.unwrap().unwrap().code(), Some(1));
        assert!(matches!(*observed.borrow(), State::Ready { .. }));
    }

    const FAILURE_LOG: &str = r#"{"error":"attestation failed","level":"error","msg":"failed to create HTTP client"}"#;
    const START_FAILURE: &str = "tinfoil-proxy failed (exit status: 1): failed to create HTTP client: \
         attestation failed";

    /// A ready line of the proxy's.
    const READY: &str =
        r#"{"event":"ready","listen":"127.0.0.1:54321","verification":{}}"#;

    /// A fake `tinfoil-proxy`: a shell script in a directory of its own,
    /// `$dir` to its body, that says its version, else runs the body. Each
    /// run leaves a mark there, `version` or `started`.
    struct Fake {
        /// Removed on drop.
        _temp: tempfile::TempDir,
        dir: PathBuf,
        program: PathBuf,
    }

    impl Fake {
        fn new(version: &str, body: &str) -> Self {
            let temp = tempfile::tempdir().unwrap();
            let dir = temp.path().canonicalize().unwrap();
            let program = dir.join(Proxy::PROGRAM);
            let shown = dir.display();
            let script = format!(
                "#!/bin/sh\n\
                 dir='{shown}'\n\
                 if [ \"$1\" = --version ]; then\n\
                 : > \"$dir/version\"\n\
                 echo 'tinfoil-proxy version {version}'\n\
                 exit 0\n\
                 fi\n\
                 : > \"$dir/started\"\n\
                 {body}\n"
            );
            write_fake_proxy(&program, &script);
            Self {
                _temp: temp,
                dir,
                program,
            }
        }

        /// The proxy for search that runs this program.
        fn proxy(&self) -> Proxy {
            Proxy {
                program: Ok(self.program.clone()),
                serves: Serves::Search,
                path: "/mcp".to_owned(),
                ready_within: Duration::from_secs(10),
            }
        }

        /// Whether a run left the mark `name`.
        fn ran(&self, name: &str) -> bool {
            self.dir.join(name).exists()
        }
    }
}
