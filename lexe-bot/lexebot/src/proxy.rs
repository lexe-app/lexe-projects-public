//! A machine home's `tinfoil-proxy`: Tinfoil's own program, patched only to
//! refuse requests from web pages, which checks Tinfoil's enclave before a
//! turn reaches it. For the models, that is the enclave of Tinfoil's router,
//! which, Tinfoil says, checks the model's enclave in turn before passing a
//! request on to it. The proxy checks the enclave's hardware evidence, that
//! its code is Tinfoil's signed release, and that the TLS key it answers with
//! is the attested one, then listens on loopback and passes each request on,
//! sealed to the enclave.
//!
//! A home whose provider is Tinfoil's runs it as a child process, and sends
//! every turn through it, none until it has checked the enclave and said it
//! is the version `lexebot` runs. It runs a second one for its searches,
//! pinned to Tinfoil's search enclave ([`Serves::Search`]). A cloud home's
//! host runs the same program, of the same version, as two services.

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

use async_trait::async_trait;
use lexe_bot_agent::provider::{
    Provider, ProviderError, Request, ResponseStream, openai::OpenAi,
};
use lexe_bot_core::api;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    sync::watch,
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

impl Proxy {
    /// Tinfoil's endpoint, which `lexebot login` names unless told another.
    pub const TINFOIL_URL: &str = "https://inference.tinfoil.sh/v1";
    /// The version a machine home's proxy must say it is: the one
    /// lexe.cloud's image pins in
    /// `public/lexe-cloud/nix/pkgs/tinfoil-proxy/source.json`, so that a
    /// cloud home and a machine home check the enclave alike.
    pub const VERSION: &str = "0.2.3";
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
    pub fn run(self) -> (Proxied, impl Future<Output = Infallible>) {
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
                match self.once(&state).await {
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

    /// Runs the program once: until it has checked the enclave and said its
    /// version, as it tells `state`, then until it exits, returning how.
    /// Fails with why it didn't get that far.
    async fn once(
        &self,
        state: &watch::Sender<State>,
    ) -> Result<ExitStatus, String> {
        let program = self.program.as_deref().map_err(String::clone)?;
        helpers::ensure_ours(program)?;
        let shown = program.display();
        let mut child = helpers::command(program, self.serves)
            .spawn()
            .map_err(|e| format!("{shown} doesn't run: {e}"))?;
        let stderr = child.stderr.take().expect("Piped");
        let mut lines = BufReader::new(stderr).lines();
        let deadline = Instant::now() + self.ready_within;

        // Until it says it listens, keeping its first error.
        let mut error = None;
        let ready = async {
            while let Ok(Some(line)) = lines.next_line().await {
                tracing::debug!("tinfoil-proxy: {line}");
                if let Some(address) = helpers::read(&line, &mut error) {
                    return Ok(address);
                }
            }
            Err(child.wait().await)
        };
        let ready = tokio::time::timeout_at(deadline, ready).await;
        let address = match ready {
            Ok(Ok(address)) => address,
            Ok(Err(status)) => {
                let status =
                    status.map_or_else(|e| e.to_string(), |s| s.to_string());
                let error = error.map(|error| format!(": {error}"));
                let error = error.unwrap_or_default();
                return Err(format!("tinfoil-proxy failed ({status}){error}"));
            }
            Err(_) => {
                helpers::kill(&mut child).await;
                return Err(Self::not_ready(self.ready_within));
            }
        };

        let version = match self.version(address, program, deadline).await {
            Ok(version) => version,
            Err(why) => {
                helpers::kill(&mut child).await;
                return Err(why);
            }
        };
        let enclave = self.serves.enclave();
        tracing::info!(
            "tinfoil-proxy {version} checked {enclave}, and listens at \
             {address}"
        );
        state.send_replace(State::Ready { address, version });

        while let Ok(Some(line)) = lines.next_line().await {
            tracing::debug!("tinfoil-proxy: {line}");
        }
        child.wait().await.map_err(|e| e.to_string())
    }

    /// The version of `program`'s proxy at `address`, which must say it is
    /// [`Self::VERSION`] by `deadline`. Fails with why it doesn't, saying
    /// what to do.
    async fn version(
        &self,
        address: SocketAddr,
        program: &Path,
        deadline: Instant,
    ) -> Result<String, String> {
        let said = tokio::time::timeout_at(deadline, helpers::version(address));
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

mod helpers {
    use super::*;

    /// The command of a proxy that `serves`: on loopback, at a port the
    /// system picks, logging JSON lines to stderr, with nothing of the
    /// user's in its environment. It holds no credential, as the key goes in
    /// each request. Killed when dropped, and on Linux when `lexebot` exits.
    pub(super) fn command(program: &Path, serves: Serves) -> Command {
        let mut command = Command::new(program);
        command
            .args([
                "--bind",
                "127.0.0.1",
                "--port",
                "0",
                "--log-format",
                "json",
            ])
            .args(serves.pin())
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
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

    /// Reads a `line` of the proxy's log: the address it listens at, if it
    /// says that, as it does once it has checked the enclave. Keeps its
    /// first error in `error`.
    pub(super) fn read(
        line: &str,
        error: &mut Option<String>,
    ) -> Option<SocketAddr> {
        /// A line of the JSON log, in the fields read.
        #[derive(Deserialize)]
        struct Line {
            #[serde(default)]
            level: String,
            #[serde(default)]
            msg: String,
            address: Option<String>,
            error: Option<String>,
        }

        let Ok(line) = serde_json::from_str::<Line>(line) else {
            // What it prints as it exits, such as its usage.
            let line = line.trim();
            if !line.is_empty() {
                error.get_or_insert_with(|| line.to_owned());
            }
            return None;
        };
        if line.msg == "starting HTTP proxy server" {
            return line.address?.parse().ok();
        }
        if matches!(line.level.as_str(), "error" | "fatal" | "panic") {
            let msg = line.msg;
            error.get_or_insert(match line.error {
                Some(error) => format!("{msg}: {error}"),
                None => msg,
            });
        }
        None
    }

    /// The version the proxy at `address` says it is, in its verification
    /// document.
    pub(super) async fn version(address: SocketAddr) -> Result<String, String> {
        /// The document, in the field read.
        #[derive(Deserialize)]
        struct Document {
            runtime: Runtime,
        }
        #[derive(Deserialize)]
        struct Runtime {
            software: Software,
        }
        #[derive(Deserialize)]
        struct Software {
            version: String,
        }

        let unsaid =
            |e: String| format!("tinfoil-proxy didn't say its version: {e}");
        let document = Proxy::document(address).await.map_err(unsaid)?;
        // Not serde's error, which may quote the document.
        let document = serde_json::from_slice::<Document>(&document)
            .map_err(|_| unsaid("its document is malformed".to_owned()))?;
        Ok(document.runtime.software.version)
    }

    /// Kills `child` and waits for it.
    pub(super) async fn kill(child: &mut Child) {
        if let Err(e) = child.kill().await {
            tracing::warn!("Failed to kill tinfoil-proxy: {e}");
        }
    }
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
        use std::os::unix::fs::PermissionsExt;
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

    /// The proxy's log says where it listens once it has checked the
    /// enclave, and what failed if it didn't.
    #[test]
    fn the_log_says_when_it_is_ready() {
        let mut error = None;
        let starting = r#"{"level":"info","msg":"initializing secure client"}"#;
        assert_eq!(helpers::read(starting, &mut error), None);
        let ready = r#"{"address":"127.0.0.1:54321","enclave_host":"inference.tinfoil.sh","level":"info","msg":"starting HTTP proxy server"}"#;
        let address = helpers::read(ready, &mut error);
        assert_eq!(address, Some(SocketAddr::from(([127, 0, 0, 1], 54321))));
        assert_eq!(error, None);

        let failed = r#"{"error":"attestation failed","level":"error","msg":"failed to create HTTP client"}"#;
        assert_eq!(helpers::read(failed, &mut error), None);
        assert_eq!(
            helpers::read("Error: attestation failed", &mut error),
            None
        );
        let said = "failed to create HTTP client: attestation failed";
        assert_eq!(error.as_deref(), Some(said));

        let mut error = None;
        helpers::read("", &mut error);
        helpers::read("Error: unknown flag: --port", &mut error);
        helpers::read("Usage:", &mut error);
        let said = "Error: unknown flag: --port";
        assert_eq!(error.as_deref(), Some(said));
    }
}
