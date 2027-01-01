//! The app's platform: tasks on tokio; HTTP with reqwest and WebSockets with
//! tokio-tungstenite, both over rustls with ring and the webpki roots; and
//! storage in one SQLite database, with secrets in the app's [`SecretStore`],
//! such as the OS keychain, or else in the database, which only its user can
//! read. The copies of homes' files have a database of their own, in the OS's
//! cache directory.

use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use futures_channel::mpsc;
use futures_util::{SinkExt, StreamExt, future};
use lexe_bot_core::ids::CopyId;
use lexe_byte_array::ByteArray;
#[cfg(test)]
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, config::DbConfig, params};
use tokio::runtime::Handle;
use tokio_tungstenite::{
    Connector, connect_async_tls_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

use crate::platform::{
    BoxFuture, CONNECT_TIMEOUT, HttpRequest, HttpResponse, Kept, KeptData,
    Lease, Method, Platform, PlatformError, SealedCopy, SeedKept, Socket,
    SocketMessage,
};

/// The app's [`Platform`]. A clone shares its databases.
#[derive(Clone)]
pub struct NativePlatform {
    runtime: Handle,
    http: reqwest::Client,
    tls: Arc<rustls::ClientConfig>,
    store: Database,
    /// The copies' database; `None` where it couldn't be opened, and none
    /// are kept.
    copies: Option<Database>,
    /// Whether a newer build laid out the database, which this one leaves
    /// as it is and can't read until a clear.
    newer: Arc<AtomicBool>,
    /// Where secrets go; `None` for the database.
    secrets: Option<Arc<dyn SecretStore>>,
    /// The file whose lock is the lease; `None` in memory, where this
    /// client is the only one.
    lock: Option<PathBuf>,
}

/// A database, which its clones share.
#[derive(Clone)]
struct Database {
    runtime: Handle,
    db: Arc<Mutex<Connection>>,
    /// Counts the database's clears: what was asked of it before one isn't
    /// done after it.
    clears: Arc<AtomicU64>,
}

/// Where the app keeps secrets, such as the OS keychain.
pub trait SecretStore: Send + Sync + 'static {
    fn load(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>>;

    /// Stores `value` under `key`, or deletes the key for `None`.
    fn store(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>>;

    /// Deletes every secret it stored for the client. A store begun before
    /// must not land after it, or an account signed out of would keep its
    /// seed.
    fn clear(&self) -> BoxFuture<'static, Result<(), PlatformError>>;
}

impl NativePlatform {
    /// The database's layout, in its `user_version`, which is 0 in a new
    /// database. A build that changes the layout raises it, and adds the
    /// step from the last to [`Self::UPGRADES`].
    const STORE_VERSION: u32 = 1;
    /// The steps that upgrade the database, each from its index to the
    /// next version.
    const UPGRADES: [&str; Self::STORE_VERSION as usize] = [
        // compat: Databases from before the replica kept the log in `log`.
        "DROP TABLE IF EXISTS log;
         CREATE TABLE IF NOT EXISTS replica (
             seq INTEGER PRIMARY KEY,
             at INTEGER NOT NULL,
             kind INTEGER NOT NULL,
             data BLOB NOT NULL
         );
         CREATE TABLE IF NOT EXISTS kv (
             key TEXT PRIMARY KEY,
             value BLOB NOT NULL
         );
         CREATE TABLE IF NOT EXISTS secrets (
             key TEXT PRIMARY KEY,
             value BLOB NOT NULL
         );",
    ];
    /// The platform's own marks on the database, which the client's clear
    /// leaves. An older build passes over a table it doesn't know, so they
    /// are outside the versioned layout.
    const MARKS: &str =
        "CREATE TABLE IF NOT EXISTS marks (mark TEXT PRIMARY KEY);";
    /// The mark that the database's secrets are in a [`SecretStore`].
    const SECRETS_IN_STORE: &str = "secrets_in_store";
    /// The copies' database's layout, in its `user_version`. One of another
    /// layout is deleted, not upgraded.
    const COPIES_VERSION: u32 = 1;
    /// A deleted copy's space goes back to the device at once.
    const COPIES: &str = "PRAGMA auto_vacuum = FULL;
         CREATE TABLE copies (
             id BLOB PRIMARY KEY,
             head BLOB NOT NULL,
             body BLOB NOT NULL
         );";

    /// A platform that keeps everything in memory, as the fake client needs.
    /// Spawns on `runtime`, whose timer must be enabled, and its IO too for
    /// any request.
    pub fn new(runtime: Handle) -> Self {
        let db = Connection::open_in_memory().expect("SQLite opens in memory");
        Self::with_db(runtime, db, None).expect("A new database is set up")
    }

    /// A platform that keeps its database in directory `dir`, and secrets
    /// in `secrets` if given, else in the database. Spawns on `runtime`,
    /// whose IO and timer must both be enabled, as `enable_all` does.
    pub fn open(
        runtime: Handle,
        dir: &Path,
        secrets: Option<Arc<dyn SecretStore>>,
    ) -> Result<Self, PlatformError> {
        std::fs::create_dir_all(dir).map_err(storage)?;
        let path = dir.join("lexe-bot.sqlite");
        helpers::create_private(&path).map_err(storage)?;
        #[cfg(unix)]
        helpers::make_private(dir, &path).map_err(storage)?;
        let db = Connection::open(&path).map_err(storage)?;
        let lock = dir.join("lexe-bot.lock");
        helpers::create_private(&lock).map_err(storage)?;
        let platform = Self::with_db(runtime, db, secrets)?;
        Ok(Self {
            lock: Some(lock),
            ..platform
        })
    }

    /// This platform, with its copies of homes' files in directory `dir`, the
    /// OS's cache, rather than in memory. A database there that doesn't open
    /// is made anew; where that fails too, no copies are kept.
    pub fn with_copies_in(self, dir: &Path) -> Self {
        let path = dir.join("lexe-bot-copies.sqlite");
        let opened = helpers::open_copies(dir, &path).or_else(|e| {
            tracing::warn!("The copies of files are made anew: {e}");
            helpers::remove_database(&path).map_err(storage)?;
            helpers::open_copies(dir, &path)
        });
        let copies = opened
            .inspect_err(|e| tracing::warn!("No files are copied: {e}"))
            .ok()
            .map(|db| Database::new(self.runtime.clone(), db));
        Self { copies, ..self }
    }

    /// A platform that keeps its database in `dir`, as [`Self::open`] does,
    /// and its secrets in `store`, into which it first moves those that the
    /// database keeps, as a build that gains a store does. If the move fails,
    /// the secrets stay in the database, which this platform goes on using,
    /// and the next open tries again.
    pub async fn open_moving_into(
        runtime: Handle,
        dir: &Path,
        store: Arc<dyn SecretStore>,
    ) -> Result<Self, PlatformError> {
        let mut platform = Self::open(runtime, dir, Some(store.clone()))?;
        if let Err(e) = platform.move_secrets(&*store).await {
            let why = "The database keeps the secrets until the next open";
            tracing::warn!("{why}: {e}");
            platform.secrets = None;
        }
        Ok(platform)
    }

    /// Moves the secrets that the database keeps into `store`, and marks
    /// them as there, unless the database marks them as there already and
    /// keeps none.
    ///
    /// Until a move finishes, the client reads and writes the secrets in the
    /// database, so its copies are the newest, and any in the store are what
    /// a move cut short or an earlier install left. So this clears the
    /// store, writes each secret to it and reads it back, and only once
    /// every one reads back equal removes the database's and marks them as
    /// in the store, in one transaction.
    async fn move_secrets(
        &self,
        store: &dyn SecretStore,
    ) -> Result<(), PlatformError> {
        let (in_store, kept) = self
            .db(|db| {
                let in_store = helpers::marked(db, Self::SECRETS_IN_STORE)?;
                Ok((in_store, helpers::secrets(db)?))
            })
            .await?;
        if in_store && kept.is_empty() {
            return Ok(());
        }

        store.clear().await?;
        for (key, value) in &kept {
            store.store(key.clone(), Some(value.clone())).await?;
            if store.load(key.clone()).await?.as_ref() != Some(value) {
                let error = format!("The store read back another {key}");
                return Err(PlatformError::Storage(error));
            }
        }
        let moved = kept.len();
        self.db(move |db| helpers::moved(db, &kept)).await?;
        tracing::info!(moved, "Moved the secrets into the store");
        Ok(())
    }

    fn with_db(
        runtime: Handle,
        mut db: Connection,
        secrets: Option<Arc<dyn SecretStore>>,
    ) -> Result<Self, PlatformError> {
        // What is deleted, secrets among it, is overwritten.
        db.execute_batch("PRAGMA secure_delete = ON;")
            .map_err(storage)?;
        let newer = helpers::upgrade(&mut db).map_err(storage)?;
        // Without the store, the client would find no secrets, and make the
        // device a new identity.
        if secrets.is_none()
            && !newer
            && helpers::marked(&db, Self::SECRETS_IN_STORE).map_err(storage)?
        {
            return Err(PlatformError::in_store());
        }

        let provider = rustls::crypto::ring::default_provider();
        let roots = rustls::RootCertStore::from_iter(
            webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
        );
        let tls =
            rustls::ClientConfig::builder_with_provider(Arc::new(provider))
                .with_safe_default_protocol_versions()
                .expect("ring supports the default versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
        let http = Self::http_builder(tls.clone())
            .build()
            .expect("The HTTP client builds");

        let copies = Connection::open_in_memory().map_err(storage)?;
        helpers::lay_out_copies(&copies).map_err(storage)?;

        Ok(Self {
            http,
            tls: Arc::new(tls),
            store: Database::new(runtime.clone(), db),
            copies: Some(Database::new(runtime.clone(), copies)),
            runtime,
            newer: Arc::new(AtomicBool::new(newer)),
            secrets,
            lock: None,
        })
    }

    fn http_builder(mut tls: rustls::ClientConfig) -> reqwest::ClientBuilder {
        // Retire a silent shared connection before a request times out.
        const PING_INTERVAL: Duration = Duration::from_secs(15);
        const PING_TIMEOUT: Duration = Duration::from_secs(10);

        // Share one connection across the concurrent attestation, key and
        // status requests. WebSocket upgrades still use HTTP/1.1.
        tls.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        reqwest::Client::builder()
            .use_preconfigured_tls(tls)
            .gzip(true)
            .http2_keep_alive_interval(PING_INTERVAL)
            .http2_keep_alive_timeout(PING_TIMEOUT)
            .http2_keep_alive_while_idle(false)
    }

    /// Runs `query` on the database, off the runtime's workers, unless the
    /// database was cleared since: a task cancelled before a sign-out may
    /// have asked, and its work outlives it.
    fn db<T: Send + 'static>(
        &self,
        query: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> BoxFuture<'static, Result<T, PlatformError>> {
        let newer = self.newer.clone();
        self.store.run(move |db| {
            if newer.load(Ordering::SeqCst) {
                return Err(PlatformError::newer());
            }
            query(db).map_err(storage)
        })
    }

    /// Runs `query` on the copies' database, as [`Self::db`] does.
    fn copies<T: Send + 'static>(
        &self,
        query: impl FnOnce(&mut Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> BoxFuture<'static, Result<T, PlatformError>> {
        let Some(copies) = &self.copies else {
            let unsupported = PlatformError::Unsupported("Copies of files");
            return Box::pin(future::ready(Err(unsupported)));
        };
        copies.run(move |db| query(db).map_err(storage))
    }
}

#[cfg(test)]
impl NativePlatform {
    /// Every row that its databases keep, each with its table's name.
    pub(crate) async fn rows(&self) -> Vec<(String, Vec<Value>)> {
        let read = |db: &mut Connection| {
            let mut query = db.prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table'
                 ORDER BY name",
            )?;
            let tables = query
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            let mut rows = Vec::new();
            for table in tables {
                let select = format!("SELECT * FROM {table} ORDER BY 1");
                let mut query = db.prepare(&select)?;
                let columns = query.column_count();
                let read = query.query_map([], |row| {
                    let values = (0..columns).map(|n| row.get(n));
                    let values = values.collect::<rusqlite::Result<_>>()?;
                    Ok((table.clone(), values))
                })?;
                for row in read {
                    rows.push(row?);
                }
            }
            Ok(rows)
        };
        let mut rows = self.db(read).await.unwrap();
        rows.extend(self.copies(read).await.unwrap());
        rows
    }
}

impl Database {
    fn new(runtime: Handle, db: Connection) -> Self {
        Self {
            runtime,
            db: Arc::new(Mutex::new(db)),
            clears: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Runs `job` as [`Self::holding`] does, unless the database is cleared
    /// before its turn.
    fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Connection) -> Result<T, PlatformError>
        + Send
        + 'static,
    ) -> BoxFuture<'static, Result<T, PlatformError>> {
        let asked = self.clears.load(Ordering::SeqCst);
        let clears = self.clears.clone();
        self.holding(move |db| {
            // Checked holding the database, so no clear comes between this
            // and the commit.
            if clears.load(Ordering::SeqCst) != asked {
                let error = "The database was cleared meanwhile";
                return Err(PlatformError::Storage(error.to_owned()));
            }
            job(db)
        })
    }

    /// Clears the database with `job`. Holding it waits for the job that
    /// holds it; any asked for before then is turned away.
    fn clear(
        &self,
        job: impl FnOnce(&mut Connection) -> Result<(), PlatformError>
        + Send
        + 'static,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let clears = self.clears.clone();
        self.holding(move |db| {
            clears.fetch_add(1, Ordering::SeqCst);
            job(db)
        })
    }

    /// Runs `job` holding the database, off the runtime's workers.
    fn holding<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Connection) -> Result<T, PlatformError>
        + Send
        + 'static,
    ) -> BoxFuture<'static, Result<T, PlatformError>> {
        let db = self.db.clone();
        let task = self.runtime.spawn_blocking(move || {
            let mut db = db.lock().unwrap_or_else(|e| e.into_inner());
            job(&mut db)
        });
        Box::pin(async move { task.await.map_err(storage)? })
    }
}

impl Platform for NativePlatform {
    fn now_ms(&self) -> u64 {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("The clock is after 1970");
        u64::try_from(since_epoch.as_millis()).expect("Before the year 500M")
    }

    fn spawn(&self, task: BoxFuture<'static, ()>) {
        self.runtime.spawn(task);
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        Box::pin(tokio::time::sleep(duration))
    }

    fn yield_now(&self) -> BoxFuture<'static, ()> {
        Box::pin(tokio::task::yield_now())
    }

    fn run_blocking(
        &self,
        work: Box<dyn FnOnce() + Send + 'static>,
    ) -> BoxFuture<'static, ()> {
        let task = self.runtime.spawn_blocking(work);
        Box::pin(async move {
            if let Err(e) = task.await
                && e.is_panic()
            {
                std::panic::resume_unwind(e.into_panic());
            }
        })
    }

    fn fetch(
        &self,
        request: HttpRequest,
    ) -> BoxFuture<'static, Result<HttpResponse, PlatformError>> {
        let method = match request.method {
            Method::Get => reqwest::Method::GET,
            Method::Post => reqwest::Method::POST,
            Method::Put => reqwest::Method::PUT,
            Method::Delete => reqwest::Method::DELETE,
        };
        let mut builder = self
            .http
            .request(method, &request.url)
            .timeout(request.timeout);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        if let Some(body) = request.body {
            builder = builder.body(body);
        }
        let max = request.max_response_len;
        // Time the wake's largest body here to separate transfer from parsing.
        let attest = request.url.ends_with("/attest");
        Box::pin(async move {
            let began = attest.then(Instant::now);
            let mut response = builder.send().await.map_err(network)?;
            let headers = began.map(|start| (start, start.elapsed()));
            let status = response.status().as_u16();
            let too_long = PlatformError::TooLong { max };
            if response
                .content_length()
                .is_some_and(|len| len > max as u64)
            {
                return Err(too_long);
            }
            let mut body = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(network)? {
                if body.len() + chunk.len() > max {
                    return Err(too_long);
                }
                body.extend_from_slice(&chunk);
            }
            if let Some((start, headers)) = headers {
                tracing::info!(
                    headers_ms = headers.as_millis() as u64,
                    body_done_ms = start.elapsed().as_millis() as u64,
                    "Read attestation response"
                );
            }
            Ok(HttpResponse { status, body })
        })
    }

    fn connect(
        &self,
        url: String,
        max_message_len: usize,
        read_idle: Duration,
    ) -> BoxFuture<'static, Result<Socket, PlatformError>> {
        let connector = Connector::Rustls(self.tls.clone());
        let runtime = self.runtime.clone();
        let config = WebSocketConfig::default()
            .max_message_size(Some(max_message_len))
            .max_frame_size(Some(max_message_len));
        Box::pin(async move {
            let connected = connect_async_tls_with_config(
                url.clone(),
                Some(config),
                true,
                Some(connector),
            );
            let connected = tokio::time::timeout(CONNECT_TIMEOUT, connected);
            let slow = |_| network(format!("{url} took too long to open"));
            let (socket, _) =
                connected.await.map_err(slow)?.map_err(network)?;
            let (mut sink, mut stream) = socket.split();
            let (mut in_tx, in_rx) = mpsc::channel(Socket::QUEUE);
            let (out_tx, mut out_rx) = mpsc::unbounded::<SocketMessage>();

            // Hand on what arrives until the socket closes, or the client
            // stops listening or falls too far behind.
            runtime.spawn(async move {
                loop {
                    // A ping counts as heard.
                    let next = tokio::time::timeout(read_idle, stream.next());
                    let Ok(Some(Ok(message))) = next.await else {
                        break;
                    };
                    let message = match message {
                        Message::Text(text) =>
                            SocketMessage::Text(text.as_str().to_owned()),
                        Message::Binary(data) =>
                            SocketMessage::Binary(data.to_vec()),
                        Message::Close(frame) => {
                            if let Some(frame) = frame {
                                let _ = in_tx.try_send(SocketMessage::Close {
                                    code: frame.code.into(),
                                    reason: frame.reason.to_string(),
                                });
                            }
                            break;
                        }
                        Message::Ping(_)
                        | Message::Pong(_)
                        | Message::Frame(_) => continue,
                    };
                    if in_tx.try_send(message).is_err() {
                        break;
                    }
                }
            });
            // Send what the client sends, and close once it's done.
            runtime.spawn(async move {
                while let Some(message) = out_rx.next().await {
                    let message = match message {
                        SocketMessage::Text(text) => Message::text(text),
                        SocketMessage::Binary(data) => Message::binary(data),
                        SocketMessage::Close { .. } => break,
                    };
                    if sink.send(message).await.is_err() {
                        return;
                    }
                }
                let _ = sink.close().await;
            });

            Ok(Socket {
                tx: out_tx,
                rx: in_rx,
            })
        })
    }

    /// A lock on a file in the data directory, which a second process
    /// finds held.
    fn lease(
        &self,
    ) -> BoxFuture<'static, Result<Option<Lease>, PlatformError>> {
        let Some(path) = self.lock.clone() else {
            return Box::pin(async { Ok(Some(Lease::new(()))) });
        };
        Box::pin(async move {
            let file = OpenOptions::new().write(true).open(&path);
            let file = file.map_err(storage)?;
            match helpers::try_lock(&file) {
                Ok(true) => Ok(Some(Lease::new(file))),
                Ok(false) => Ok(None),
                Err(e) => Err(storage(e)),
            }
        })
    }

    /// Processes can't ask each other.
    fn ask_for_lease(&self) {}

    fn lease_asked(&self) -> BoxFuture<'static, ()> {
        Box::pin(future::pending())
    }

    /// A newer build's database is found as it opens, so this never
    /// completes.
    fn newer_layout(&self) -> BoxFuture<'static, ()> {
        Box::pin(future::pending())
    }

    fn load_log(
        &self,
        after: u64,
        limit: u32,
        max_bytes: usize,
    ) -> BoxFuture<'static, Result<Vec<Kept>, PlatformError>> {
        self.db(move |db| {
            let mut query = db.prepare_cached(
                "SELECT seq, at, kind, data FROM replica WHERE seq > ?1
                 ORDER BY seq LIMIT ?2",
            )?;
            let mut rows = query.query(params![after, limit])?;
            let mut entries = Vec::new();
            let mut bytes = 0;
            while let Some(row) = rows.next()? {
                let entry = helpers::entry(row)?;
                bytes += entry.data.size();
                if bytes > max_bytes && !entries.is_empty() {
                    break;
                }
                entries.push(entry);
            }
            Ok(entries)
        })
    }

    fn last_log(
        &self,
    ) -> BoxFuture<'static, Result<Option<Kept>, PlatformError>> {
        self.db(|db| {
            db.query_row(
                "SELECT seq, at, kind, data FROM replica
                 ORDER BY seq DESC LIMIT 1",
                [],
                helpers::entry,
            )
            .optional()
        })
    }

    fn append_log(
        &self,
        entries: Vec<Kept>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let db = self.db(move |db| {
            let tx = db.transaction()?;
            let last =
                tx.query_row("SELECT MAX(seq) FROM replica", [], |row| {
                    row.get::<_, Option<u64>>(0)
                })?;
            let next = last.unwrap_or(0) + 1;
            for (expected, entry) in (next..).zip(&entries) {
                if entry.seq != expected {
                    return Ok(Err(expected));
                }
                let (kind, data) = entry.data.kind();
                tx.execute(
                    "INSERT INTO replica (seq, at, kind, data)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![entry.seq, entry.at, kind, data],
                )?;
            }
            tx.commit()?;
            Ok(Ok(()))
        });
        Box::pin(async move {
            db.await?.map_err(|expected| {
                let message = format!("The replica wants {expected} next");
                PlatformError::Storage(message)
            })
        })
    }

    /// `secure_delete` overwrites what each entry held.
    fn replace_log(
        &self,
        entries: Vec<Kept>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let db = self.db(move |db| {
            let tx = db.transaction()?;
            for entry in &entries {
                let (kind, data) = entry.data.kind();
                let replaced = tx.execute(
                    "UPDATE replica SET at = ?2, kind = ?3, data = ?4
                     WHERE seq = ?1",
                    params![entry.seq, entry.at, kind, data],
                )?;
                if replaced == 0 {
                    return Ok(Err(entry.seq));
                }
            }
            tx.commit()?;
            Ok(Ok(()))
        });
        Box::pin(async move {
            db.await?.map_err(|seq| {
                let message = format!("The replica holds no entry {seq}");
                PlatformError::Storage(message)
            })
        })
    }

    fn clear_log(&self) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.db(|db| db.execute("DELETE FROM replica", []).map(drop))
    }

    fn load(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        self.db(move |db| helpers::get(db, "kv", &key))
    }

    fn store(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.db(move |db| helpers::set(db, "kv", &key, value.as_deref()))
    }

    fn store_all(
        &self,
        writes: Vec<(String, Option<Vec<u8>>)>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.db(move |db| {
            let tx = db.transaction()?;
            for (key, value) in &writes {
                helpers::set(&tx, "kv", key, value.as_deref())?;
            }
            tx.commit()
        })
    }

    fn seed_kept(&self) -> SeedKept {
        SeedKept::Always
    }

    fn load_secret(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        match &self.secrets {
            Some(secrets) => secrets.load(key),
            None => self.db(move |db| helpers::get(db, "secrets", &key)),
        }
    }

    fn store_secret(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        match &self.secrets {
            Some(secrets) => secrets.store(key, value),
            None => self.db(move |db| {
                helpers::set(db, "secrets", &key, value.as_deref())
            }),
        }
    }

    /// The secret store first, then the database in one transaction, once
    /// the store is clear: a clear that fails part way leaves the account's
    /// record, never its seed without it. A failure to clear the copies, as
    /// where the OS deleted their database, fails nothing: what is left is
    /// sealed under a key that goes, and the next account's client deletes
    /// what it can't open.
    fn clear(&self) -> BoxFuture<'static, Result<(), PlatformError>> {
        let platform = self.clone();
        Box::pin(async move {
            if let Some(secrets) = &platform.secrets {
                secrets.clear().await?;
            }
            if let Some(copies) = &platform.copies {
                let clear = |db: &mut Connection| {
                    helpers::empty(db).map_err(storage)?;
                    helpers::lay_out_copies(db).map_err(storage)
                };
                if let Err(e) = copies.clear(clear).await {
                    tracing::warn!("Couldn't clear the copies of files: {e}");
                }
            }
            let newer = platform.newer.clone();
            let in_store = platform.secrets.is_some();
            let db = platform.store.clear(move |db| {
                // A newer build's layout, which this one can't know, goes
                // whole, its marks too.
                if newer.load(Ordering::SeqCst) {
                    helpers::empty(db).map_err(storage)?;
                    helpers::upgrade(db).map_err(storage)?;
                    if in_store {
                        let mark = NativePlatform::SECRETS_IN_STORE;
                        helpers::mark(db, mark).map_err(storage)?;
                    }
                    newer.store(false, Ordering::SeqCst);
                    return Ok(());
                }
                let tx = db.transaction().map_err(storage)?;
                tx.execute_batch(
                    "DELETE FROM replica; DELETE FROM kv; DELETE FROM secrets;",
                )
                .map_err(storage)?;
                tx.commit().map_err(storage)
            });
            db.await
        })
    }

    fn copy_heads(
        &self,
    ) -> BoxFuture<'static, Result<Vec<(CopyId, Vec<u8>)>, PlatformError>> {
        self.copies(|db| {
            let mut query = db.prepare("SELECT id, head FROM copies")?;
            let rows = query.query_map([], |row| {
                Ok((CopyId::from_array(row.get(0)?), row.get(1)?))
            })?;
            rows.collect()
        })
    }

    fn copy_body(
        &self,
        id: CopyId,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        self.copies(move |db| {
            let query = "SELECT body FROM copies WHERE id = ?1";
            let body = db.query_row(query, [id.as_array()], |row| row.get(0));
            body.optional()
        })
    }

    fn store_copies(
        &self,
        copies: Vec<SealedCopy>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.copies(move |db| {
            let tx = db.transaction()?;
            for SealedCopy { id, head, body } in &copies {
                let id = id.as_array();
                match body {
                    Some(body) => tx.execute(
                        "INSERT OR REPLACE INTO copies (id, head, body)
                         VALUES (?1, ?2, ?3)",
                        params![id, head, body],
                    )?,
                    None => tx.execute(
                        "UPDATE copies SET head = ?2 WHERE id = ?1",
                        params![id, head],
                    )?,
                };
            }
            tx.commit()
        })
    }

    fn remove_copies(
        &self,
        ids: Vec<CopyId>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.copies(move |db| {
            let tx = db.transaction()?;
            for id in &ids {
                let query = "DELETE FROM copies WHERE id = ?1";
                tx.execute(query, [id.as_array()])?;
            }
            tx.commit()
        })
    }
}

fn network(error: impl std::fmt::Display) -> PlatformError {
    PlatformError::Network(error.to_string())
}

fn storage(error: impl std::fmt::Display) -> PlatformError {
    PlatformError::Storage(error.to_string())
}

mod helpers {
    use std::io;

    use super::*;

    /// Takes `file`'s exclusive lock, held until it closes, unless another
    /// open file holds it: whether it did, at once. On unix, it is `flock`,
    /// as std's `File::try_lock` is on Linux and Apple's platforms, where
    /// std doesn't offer it on Android.
    pub(super) fn try_lock(file: &File) -> io::Result<bool> {
        #[cfg(unix)]
        {
            use rustix::{
                fs::{FlockOperation, flock},
                io::Errno,
            };
            match flock(file, FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => Ok(true),
                Err(Errno::WOULDBLOCK) => Ok(false),
                Err(e) => Err(e.into()),
            }
        }
        #[cfg(not(unix))]
        match file.try_lock() {
            Ok(()) => Ok(true),
            Err(std::fs::TryLockError::WouldBlock) => Ok(false),
            Err(std::fs::TryLockError::Error(e)) => Err(e),
        }
    }

    /// Creates the file at `path`, if it isn't there, readable by its owner
    /// alone.
    pub(super) fn create_private(path: &Path) -> io::Result<()> {
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        options.open(path).map(drop)
    }

    /// Opens the copies' database at `path` in `dir`, both made if they
    /// aren't there.
    pub(super) fn open_copies(
        dir: &Path,
        path: &Path,
    ) -> Result<Connection, PlatformError> {
        std::fs::create_dir_all(dir).map_err(storage)?;
        create_private(path).map_err(storage)?;
        let db = Connection::open(path).map_err(storage)?;
        lay_out_copies(&db).map_err(storage)?;
        Ok(db)
    }

    /// Lays out a new copies' database. Fails for one of another layout.
    pub(super) fn lay_out_copies(db: &Connection) -> rusqlite::Result<()> {
        let version = db.pragma_query_value(None, "user_version", |row| {
            row.get::<_, u32>(0)
        })?;
        if version != NativePlatform::COPIES_VERSION {
            db.execute_batch(NativePlatform::COPIES)?;
            let version = NativePlatform::COPIES_VERSION;
            db.pragma_update(None, "user_version", version)?;
        }
        Ok(())
    }

    /// Deletes the database at `path`, with its journal.
    pub(super) fn remove_database(path: &Path) -> io::Result<()> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        for suffix in ["", "-journal"] {
            let file = path.with_file_name(format!("{name}{suffix}"));
            match std::fs::remove_file(file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => (),
            }
        }
        Ok(())
    }

    /// Makes `dir` this user's alone, and the database at `path` in it with
    /// its journal's files, whatever modes they had: a symlink, or a file of
    /// another user's, is refused.
    #[cfg(unix)]
    pub(super) fn make_private(dir: &Path, path: &Path) -> io::Result<()> {
        use std::{
            fs::Permissions,
            os::unix::fs::{MetadataExt, PermissionsExt},
        };

        // SAFETY: `geteuid` has no preconditions, and never fails.
        let me = unsafe { libc::geteuid() };
        let own = |path: &Path, dir: bool, mode: u32| -> io::Result<()> {
            let found = std::fs::symlink_metadata(path)?;
            let kind = if dir { found.is_dir() } else { found.is_file() };
            if !kind || found.uid() != me {
                let path = path.display();
                let error = format!("{path} isn't this user's own");
                return Err(io::Error::other(error));
            }
            std::fs::set_permissions(path, Permissions::from_mode(mode))?;
            let set = std::fs::symlink_metadata(path)?.permissions().mode();
            if set & 0o777 != mode {
                let error = format!("{} keeps mode {set:o}", path.display());
                return Err(io::Error::other(error));
            }
            Ok(())
        };
        own(dir, true, 0o700)?;
        own(path, false, 0o600)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        for suffix in ["-wal", "-shm", "-journal"] {
            let sibling = path.with_file_name(format!("{name}{suffix}"));
            // SQLite removes these as a write ends, which another
            // connection's may at any moment: one that is gone needs nothing.
            match own(&sibling, false, 0o600) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                owned => owned?,
            }
        }
        Ok(())
    }

    /// Upgrades `db` to [`NativePlatform::STORE_VERSION`], with the
    /// [`NativePlatform::MARKS`], as one: whether it was newer, which leaves
    /// it as it is.
    pub(super) fn upgrade(db: &mut Connection) -> rusqlite::Result<bool> {
        let tx = db.transaction()?;
        let version = tx.pragma_query_value(None, "user_version", |row| {
            row.get::<_, u32>(0)
        })?;
        let newer = version > NativePlatform::STORE_VERSION;
        if version < NativePlatform::STORE_VERSION {
            for upgrade in &NativePlatform::UPGRADES[version as usize..] {
                tx.execute_batch(upgrade)?;
            }
            let version = NativePlatform::STORE_VERSION;
            tx.pragma_update(None, "user_version", version)?;
        }
        if !newer {
            tx.execute_batch(NativePlatform::MARKS)?;
        }
        tx.commit()?;
        Ok(newer)
    }

    /// Empties `db`, its layout too.
    pub(super) fn empty(db: &Connection) -> rusqlite::Result<()> {
        let reset = DbConfig::SQLITE_DBCONFIG_RESET_DATABASE;
        db.set_db_config(reset, true)?;
        let vacuumed = db.execute_batch("VACUUM");
        db.set_db_config(reset, false)?;
        vacuumed
    }

    pub(super) fn entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<Kept> {
        let kind = row.get::<_, u8>(2)?;
        let data = KeptData::from_kind(kind, row.get(3)?);
        let data = data.ok_or_else(|| {
            let message = format!("A replica entry of kind {kind}");
            rusqlite::Error::InvalidParameterName(message)
        })?;
        Ok(Kept {
            seq: row.get(0)?,
            at: row.get(1)?,
            data,
        })
    }

    /// The value at `key` in `table`, a name of ours.
    pub(super) fn get(
        db: &Connection,
        table: &'static str,
        key: &str,
    ) -> rusqlite::Result<Option<Vec<u8>>> {
        let query = format!("SELECT value FROM {table} WHERE key = ?1");
        db.query_row(&query, [key], |row| row.get(0)).optional()
    }

    /// Sets or deletes the value at `key` in `table`, a name of ours.
    pub(super) fn set(
        db: &Connection,
        table: &'static str,
        key: &str,
        value: Option<&[u8]>,
    ) -> rusqlite::Result<()> {
        match value {
            Some(value) => {
                let query = format!(
                    "INSERT INTO {table} (key, value) VALUES (?1, ?2)
                     ON CONFLICT (key) DO UPDATE SET value = ?2"
                );
                db.execute(&query, params![key, value])?;
            }
            None => {
                let query = format!("DELETE FROM {table} WHERE key = ?1");
                db.execute(&query, [key])?;
            }
        }
        Ok(())
    }

    /// Every secret that `db` keeps, by key.
    pub(super) fn secrets(
        db: &Connection,
    ) -> rusqlite::Result<Vec<(String, Vec<u8>)>> {
        let mut query =
            db.prepare("SELECT key, value FROM secrets ORDER BY key")?;
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    }

    /// Removes `secrets` from `db`, each only if its value is unchanged,
    /// and marks them as in the store, in one transaction.
    pub(super) fn moved(
        db: &mut Connection,
        secrets: &[(String, Vec<u8>)],
    ) -> rusqlite::Result<()> {
        let tx = db.transaction()?;
        for (key, value) in secrets {
            tx.execute(
                "DELETE FROM secrets WHERE key = ?1 AND value = ?2",
                params![key, value],
            )?;
        }
        mark(&tx, NativePlatform::SECRETS_IN_STORE)?;
        tx.commit()
    }

    /// Whether `db` has `mark`.
    pub(super) fn marked(
        db: &Connection,
        mark: &str,
    ) -> rusqlite::Result<bool> {
        let query = "SELECT EXISTS (SELECT 1 FROM marks WHERE mark = ?1)";
        db.query_row(query, [mark], |row| row.get(0))
    }

    pub(super) fn mark(db: &Connection, mark: &str) -> rusqlite::Result<()> {
        let query = "INSERT OR IGNORE INTO marks (mark) VALUES (?1)";
        db.execute(query, [mark]).map(drop)
    }
}

#[cfg(test)]
mod test {
    use http::Response;
    use rustls::server::Acceptor;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        time,
    };

    use super::*;
    use crate::platform::HTTP_TIMEOUT;

    fn entry(seq: u64) -> Kept {
        let hash = [seq as u8; 32];
        let data = match (seq % 2, seq % 3) {
            (0, _) => KeptData::Signed(vec![seq as u8; 3]),
            (_, 1) => KeptData::Uncounted { hash },
            (_, n) => KeptData::Unsigned {
                hash,
                dropped: n == 0,
            },
        };
        Kept {
            seq,
            at: 1_700_000_000 + seq,
            data,
        }
    }

    #[tokio::test]
    async fn stores_the_replica_values_and_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let platform =
            NativePlatform::open(Handle::current(), dir.path(), None).unwrap();
        assert_eq!(platform.last_log().await.unwrap(), None);

        let entries = (1..=5).map(entry).collect::<Vec<_>>();
        platform.append_log(entries[..3].to_vec()).await.unwrap();
        platform.append_log(entries[3..].to_vec()).await.unwrap();
        // Entries that don't follow those stored are refused, whole.
        let gap = vec![entry(6), entry(8)];
        platform.append_log(gap).await.unwrap_err();
        platform.append_log(vec![entry(5)]).await.unwrap_err();

        let all = platform.load_log(0, 100, usize::MAX).await.unwrap();
        assert_eq!(all, entries);
        let some = platform.load_log(1, 2, usize::MAX).await.unwrap();
        assert_eq!(some, entries[1..3]);
        // By bytes: 32, then 3, then 32 would pass 40; the first is given
        // whatever it takes.
        assert_eq!(platform.load_log(0, 100, 40).await.unwrap(), entries[..2]);
        assert_eq!(platform.load_log(0, 100, 1).await.unwrap(), entries[..1]);
        assert_eq!(platform.last_log().await.unwrap(), Some(entry(5)));

        // Entries are replaced in place, as one, and only those it holds.
        let mut entries = entries;
        let husk = |seq| Kept {
            seq,
            at: 1_700_000_000 + seq,
            data: KeptData::Signed(vec![0xee; 2]),
        };
        let missing = vec![husk(2), husk(6)];
        platform.replace_log(missing).await.unwrap_err();
        let all = platform.load_log(0, 100, usize::MAX).await.unwrap();
        assert_eq!(all, entries);
        platform.replace_log(vec![husk(2), husk(4)]).await.unwrap();
        entries[1] = husk(2);
        entries[3] = husk(4);
        let all = platform.load_log(0, 100, usize::MAX).await.unwrap();
        assert_eq!(all, entries);

        let key = || "device".to_owned();
        platform.store(key(), Some(vec![1])).await.unwrap();
        platform.store(key(), Some(vec![2])).await.unwrap();
        platform.store_secret(key(), Some(vec![3])).await.unwrap();
        assert_eq!(platform.load(key()).await.unwrap(), Some(vec![2]));
        assert_eq!(platform.load_secret(key()).await.unwrap(), Some(vec![3]));

        // It all survives a restart, and then a clear deletes it.
        drop(platform);
        let platform =
            NativePlatform::open(Handle::current(), dir.path(), None).unwrap();
        let all = platform.load_log(0, 100, usize::MAX).await.unwrap();
        assert_eq!(all, entries);
        assert_eq!(platform.load_secret(key()).await.unwrap(), Some(vec![3]));
        platform.store(key(), None).await.unwrap();
        assert_eq!(platform.load(key()).await.unwrap(), None);
        platform.clear().await.unwrap();
        assert_eq!(platform.last_log().await.unwrap(), None);
        assert_eq!(platform.load_secret(key()).await.unwrap(), None);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.path().join("lexe-bot.sqlite");
            let mode = std::fs::metadata(path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    fn copy(id: u8, head: u8, body: Option<u8>) -> SealedCopy {
        SealedCopy {
            id: CopyId::from_array([id; 16]),
            head: vec![head; 3],
            body: body.map(|byte| vec![byte; 5]),
        }
    }

    /// The heads and bodies `platform` keeps, by their ids' and own bytes.
    async fn kept_copies(platform: &NativePlatform) -> Vec<(u8, u8, u8)> {
        let mut kept = Vec::new();
        for (id, head) in platform.copy_heads().await.unwrap() {
            let body = platform.copy_body(id).await.unwrap().unwrap();
            kept.push((id.as_array()[0], head[0], body[0]));
        }
        kept.sort_unstable();
        kept
    }

    #[tokio::test]
    async fn keeps_copies_apart() {
        let [data, cache] = [(); 2].map(|()| tempfile::tempdir().unwrap());
        let open = || {
            let opened =
                NativePlatform::open(Handle::current(), data.path(), None);
            opened.unwrap().with_copies_in(cache.path())
        };
        let platform = open();
        let copies = vec![copy(1, 10, Some(11)), copy(2, 20, Some(21))];
        platform.store_copies(copies).await.unwrap();
        // One in place of the last, a head alone, and one of no copy kept.
        let copies = vec![copy(1, 12, Some(13)), copy(2, 22, None)];
        platform.store_copies(copies).await.unwrap();
        platform
            .store_copies(vec![copy(3, 30, None)])
            .await
            .unwrap();
        let kept = [(1, 12, 13), (2, 22, 21)];
        assert_eq!(kept_copies(&platform).await, kept);

        // They survive a restart, and go one by one.
        drop(platform);
        let platform = open();
        assert_eq!(kept_copies(&platform).await, kept);
        let ids = [1, 3].map(|id| CopyId::from_array([id; 16])).to_vec();
        platform.remove_copies(ids).await.unwrap();
        assert_eq!(kept_copies(&platform).await, [(2, 22, 21)]);
        let removed = CopyId::from_array([1; 16]);
        assert_eq!(platform.copy_body(removed).await.unwrap(), None);

        // Another layout's, a corrupt one and none are each made anew, the
        // rest of what is stored as it was.
        platform.store("k".to_owned(), Some(vec![1])).await.unwrap();
        drop(platform);
        let path = cache.path().join("lexe-bot-copies.sqlite");
        let other = Connection::open(&path).unwrap();
        other.pragma_update(None, "user_version", 9).unwrap();
        drop(other);
        for spoil in [None, Some(b"not a database, not even nearly".as_slice())]
        {
            if let Some(bytes) = spoil {
                std::fs::write(&path, bytes).unwrap();
            }
            let platform = open();
            assert_eq!(kept_copies(&platform).await, []);
            platform
                .store_copies(vec![copy(4, 40, Some(41))])
                .await
                .unwrap();
            assert_eq!(kept_copies(&platform).await, [(4, 40, 41)]);
        }
        std::fs::remove_file(&path).unwrap();
        let platform = open();
        assert_eq!(kept_copies(&platform).await, []);
        let value = platform.load("k".to_owned()).await.unwrap();
        assert_eq!(value, Some(vec![1]));

        // A clear deletes them with the rest.
        platform
            .store_copies(vec![copy(5, 50, Some(51))])
            .await
            .unwrap();
        platform.clear().await.unwrap();
        assert_eq!(kept_copies(&platform).await, []);
        platform
            .store_copies(vec![copy(6, 60, Some(61))])
            .await
            .unwrap();
        assert_eq!(kept_copies(&platform).await, [(6, 60, 61)]);

        // Their database deleted while it is open fails no clear.
        std::fs::remove_file(&path).unwrap();
        platform.clear().await.unwrap();
        assert_eq!(platform.load("k".to_owned()).await.unwrap(), None);
    }

    /// A database from before versions, with the table that once kept the
    /// log, is upgraded to this build's layout, its values kept.
    #[tokio::test]
    async fn upgrades_a_database_from_before_versions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lexe-bot.sqlite");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            "CREATE TABLE log (seq INTEGER PRIMARY KEY, data BLOB NOT NULL);
             CREATE TABLE kv (key TEXT PRIMARY KEY, value BLOB NOT NULL);
             INSERT INTO kv (key, value) VALUES ('account', x'01');",
        )
        .unwrap();
        drop(old);

        let platform =
            NativePlatform::open(Handle::current(), dir.path(), None).unwrap();
        let account = platform.load("account".to_owned()).await.unwrap();
        assert_eq!(account, Some(vec![1]));
        assert_eq!(platform.last_log().await.unwrap(), None);
        let db = Connection::open(&path).unwrap();
        let tables = db
            .prepare(
                "SELECT name FROM sqlite_master WHERE type = 'table'
                 ORDER BY name",
            )
            .unwrap()
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(tables, ["kv", "marks", "replica", "secrets"]);
        let version = db
            .pragma_query_value(None, "user_version", |row| {
                row.get::<_, u32>(0)
            })
            .unwrap();
        assert_eq!(version, NativePlatform::STORE_VERSION);
    }

    /// An old build that meets a newer build's database opens, reads it as
    /// an error and leaves it as it is, until a clear lays it out anew.
    #[tokio::test]
    async fn leaves_a_newer_database_until_a_clear() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lexe-bot.sqlite");
        let newer = Connection::open(&path).unwrap();
        let version = NativePlatform::STORE_VERSION + 1;
        newer.pragma_update(None, "user_version", version).unwrap();
        newer
            .execute_batch(
                "CREATE TABLE kv (key TEXT PRIMARY KEY, value BLOB);
                 CREATE TABLE notes (body TEXT);
                 INSERT INTO kv (key, value) VALUES ('account', x'01');",
            )
            .unwrap();
        drop(newer);

        let platform =
            NativePlatform::open(Handle::current(), dir.path(), None).unwrap();
        let key = || "account".to_owned();
        let error = platform.load(key()).await.unwrap_err();
        assert_eq!(error, PlatformError::newer());
        let error = platform.store(key(), Some(vec![2])).await.unwrap_err();
        assert_eq!(error, PlatformError::newer());
        let db = Connection::open(&path).unwrap();
        let kept = helpers::get(&db, "kv", "account").unwrap();
        assert_eq!(kept, Some(vec![1]));

        platform.clear().await.unwrap();
        assert_eq!(platform.load(key()).await.unwrap(), None);
        platform.store(key(), Some(vec![2])).await.unwrap();
        let notes = db.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'notes'",
            [],
            |row| row.get::<_, u32>(0),
        );
        assert_eq!(notes.unwrap(), 0);
        drop(platform);
        let platform =
            NativePlatform::open(Handle::current(), dir.path(), None).unwrap();
        assert_eq!(platform.load(key()).await.unwrap(), Some(vec![2]));
    }

    /// One process at a time holds the lease on a data directory.
    #[tokio::test]
    async fn leases_the_directory() {
        let dir = tempfile::tempdir().unwrap();
        let open = || NativePlatform::open(Handle::current(), dir.path(), None);
        let (first, second) = (open().unwrap(), open().unwrap());
        let lease = first.lease().await.unwrap();
        assert!(lease.is_some());
        assert!(second.lease().await.unwrap().is_none());
        drop(lease);
        assert!(second.lease().await.unwrap().is_some());
    }

    /// What was asked of the database before a clear that ran first does
    /// nothing, as when a task cancelled by a sign-out had asked.
    #[tokio::test]
    async fn turns_away_what_was_asked_before_a_clear() {
        let platform = NativePlatform::new(Handle::current());
        let (holding, held) = tokio::sync::oneshot::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let holder = platform.store.holding(move |_| {
            let _ = holding.send(());
            let _ = released.recv();
            Ok(())
        });
        held.await.unwrap();

        // Asked while the database is held, then cleared before it runs.
        let stored = platform.store("key".to_owned(), Some(b"value".to_vec()));
        platform.store.clears.fetch_add(1, Ordering::SeqCst);
        release.send(()).unwrap();
        holder.await.unwrap();
        assert!(stored.await.is_err());
        assert_eq!(platform.load("key".to_owned()).await.unwrap(), None);

        // A clear counts, and what is asked after it is done.
        platform.clear().await.unwrap();
        assert_eq!(platform.store.clears.load(Ordering::SeqCst), 2);
        let stored = platform.store("key".to_owned(), Some(b"value".to_vec()));
        stored.await.unwrap();
        assert!(platform.load("key".to_owned()).await.unwrap().is_some());
    }

    /// An existing database, and its directory, become this user's alone,
    /// whatever modes they had; a symlink in the database's place is
    /// refused.
    #[cfg(unix)]
    #[tokio::test]
    async fn makes_the_database_private() {
        use std::{fs::Permissions, os::unix::fs::PermissionsExt};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lexe-bot.sqlite");
        let journal = dir.path().join("lexe-bot.sqlite-journal");
        let set = |path: &Path, mode| {
            std::fs::set_permissions(path, Permissions::from_mode(mode))
                .unwrap()
        };
        let mode = |path: &Path| {
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777
        };
        drop(
            NativePlatform::open(Handle::current(), dir.path(), None).unwrap(),
        );
        std::fs::write(&journal, b"").unwrap();
        set(dir.path(), 0o755);
        set(&path, 0o644);
        set(&journal, 0o666);
        drop(
            NativePlatform::open(Handle::current(), dir.path(), None).unwrap(),
        );
        assert_eq!(mode(dir.path()), 0o700);
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(&journal), 0o600);

        let other = tempfile::tempdir().unwrap();
        let target = other.path().join("elsewhere");
        std::fs::write(&target, b"").unwrap();
        let linked = tempfile::tempdir().unwrap();
        let link = linked.path().join("lexe-bot.sqlite");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(
            NativePlatform::open(Handle::current(), linked.path(), None)
                .is_err()
        );
    }

    /// A journal's file that SQLite removes while the database is made
    /// private, as another connection's write ends, fails nothing.
    #[cfg(unix)]
    #[test]
    fn makes_the_database_private_beside_a_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lexe-bot.sqlite");
        helpers::create_private(&path).unwrap();
        let db = Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA synchronous = OFF; CREATE TABLE n (n);")
            .unwrap();

        // Each write makes the journal's file, then removes it.
        let done = Arc::new(AtomicBool::new(false));
        let writer = std::thread::spawn({
            let done = done.clone();
            move || {
                while !done.load(Ordering::SeqCst) {
                    db.execute("INSERT INTO n VALUES (1)", ()).unwrap();
                }
            }
        });
        let made = (0..5_000)
            .try_for_each(|_| helpers::make_private(dir.path(), &path));
        done.store(true, Ordering::SeqCst);
        writer.join().unwrap();
        made.unwrap();
    }

    #[tokio::test]
    async fn fetches() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1/echo", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = vec![0; 4096];
            let len = stream.read(&mut request).await.unwrap();
            let request = String::from_utf8_lossy(&request[..len]).to_string();
            assert!(request.starts_with("PUT /v1/echo HTTP/1.1"), "{request}");
            assert!(request.contains("authorization: Bearer t"), "{request}");
            assert!(request.ends_with("{}"), "{request}");
            let response = "HTTP/1.1 409 Conflict\r\ncontent-length: 2\r\n\
                            connection: close\r\n\r\nno";
            stream.write_all(response.as_bytes()).await.unwrap();
        });

        let platform = NativePlatform::new(Handle::current());
        let request = HttpRequest {
            method: Method::Put,
            url,
            headers: vec![("authorization".to_owned(), "Bearer t".to_owned())],
            body: Some(b"{}".to_vec()),
            max_response_len: 2,
            timeout: HTTP_TIMEOUT,
        };
        let response = platform.fetch(request.clone()).await.unwrap();
        assert_eq!(response.status, 409);
        assert_eq!(response.body, b"no");

        let nowhere = HttpRequest {
            method: Method::Get,
            url: "http://127.0.0.1:1/".to_owned(),
            headers: Vec::new(),
            body: None,
            max_response_len: 100,
            timeout: HTTP_TIMEOUT,
        };
        let error = platform.fetch(nowhere).await.unwrap_err();
        assert!(matches!(error, PlatformError::Network(_)));
    }

    #[tokio::test]
    async fn offers_http2_for_fetch_only() {
        let platform = NativePlatform::new(Handle::current());
        assert!(platform.tls.alpn_protocols.is_empty());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/attest", listener.local_addr().unwrap());
        let server = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut acceptor = Acceptor::default();
            let mut buf = [0; 4096];
            loop {
                let n = stream.read(&mut buf).await.unwrap();
                assert_ne!(n, 0);
                acceptor.read_tls(&mut &buf[..n]).unwrap();
                if let Some(hello) = acceptor.accept().unwrap() {
                    let hello = hello.client_hello();
                    let offered = hello.alpn().unwrap();
                    assert!(offered.eq([b"h2".as_slice(), b"http/1.1"]));
                    break;
                }
            }
        };
        let request = HttpRequest {
            method: Method::Post,
            url,
            headers: Vec::new(),
            body: None,
            max_response_len: 1024,
            timeout: HTTP_TIMEOUT,
        };
        // The test server closes after the ClientHello.
        let receive = tokio::time::timeout(HTTP_TIMEOUT, server);
        let (received, result) = tokio::join!(receive, platform.fetch(request));
        received.unwrap();
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn redials_after_a_silent_http2_connection() {
        // Use the same keep-alive policy over cleartext HTTP/2 on loopback.
        let mut platform = NativePlatform::new(Handle::current());
        platform.http = NativePlatform::http_builder((*platform.tls).clone())
            .http2_prior_knowledge()
            .build()
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let request = HttpRequest {
            method: Method::Get,
            url: format!("http://{}/", listener.local_addr().unwrap()),
            headers: Vec::new(),
            body: None,
            max_response_len: 1024,
            timeout: HTTP_TIMEOUT,
        };
        let accept = || async {
            let (socket, _) = listener.accept().await.unwrap();
            let mut conn = h2::server::handshake(socket).await.unwrap();
            let (_, respond) = conn.accept().await.unwrap().unwrap();
            (conn, respond)
        };

        // Keep the socket open but stop polling it, so no PING is answered.
        let first = tokio::spawn(platform.fetch(request.clone()));
        let _silent = time::timeout(HTTP_TIMEOUT, accept()).await.unwrap();
        time::pause();
        let failed = time::timeout(HTTP_TIMEOUT / 2, first).await.unwrap();
        time::resume();
        assert!(matches!(failed.unwrap(), Err(PlatformError::Network(_))));

        let second = tokio::spawn(platform.fetch(request));
        let (mut conn, mut respond) =
            time::timeout(HTTP_TIMEOUT, accept()).await.unwrap();
        respond.send_response(Response::new(()), true).unwrap();
        tokio::select! {
            result = second => assert_eq!(result.unwrap().unwrap().status, 200),
            _ = conn.accept() => panic!("Expected only the second request"),
        }
    }

    #[tokio::test]
    async fn fetch_limits_the_decoded_body() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/attest", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            // 64 'a' bytes compressed with gzip.
            let body = [
                31, 139, 8, 0, 0, 0, 0, 0, 0, 255, 75, 76, 164, 12, 0, 0, 85,
                101, 180, 137, 64, 0, 0, 0,
            ];
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut headers = Vec::new();
                while !headers.ends_with(b"\r\n\r\n") {
                    headers.push(stream.read_u8().await.unwrap());
                }
                let headers = String::from_utf8(headers).unwrap();
                assert!(headers.contains("accept-encoding: gzip"));
                let len = body.len();
                let response = format!(
                    "HTTP/1.1 200 OK\r\nconnection: close\r\n\
                     content-encoding: gzip\r\ncontent-length: {len}\r\n\r\n"
                );
                stream.write_all(response.as_bytes()).await.unwrap();
                stream.write_all(&body).await.unwrap();
            }
        });
        let platform = NativePlatform::new(Handle::current());
        let mut request = HttpRequest {
            method: Method::Post,
            url,
            headers: Vec::new(),
            body: None,
            max_response_len: 64,
            timeout: HTTP_TIMEOUT,
        };
        let response = platform.fetch(request.clone()).await.unwrap();
        assert_eq!(response.body, [b'a'; 64]);
        request.max_response_len = 63;
        let error = platform.fetch(request).await.unwrap_err();
        assert!(matches!(error, PlatformError::TooLong { max: 63 }));
        server.await.unwrap();
    }

    /// A request fails once its own timeout passes with no answer.
    #[tokio::test]
    async fn fetch_times_out() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        // Takes the connection, and never answers.
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            std::future::pending::<()>().await;
            drop(stream);
        });

        let platform = NativePlatform::new(Handle::current());
        let request = HttpRequest {
            method: Method::Get,
            url,
            headers: Vec::new(),
            body: None,
            max_response_len: 100,
            timeout: Duration::from_millis(200),
        };
        let error = platform.fetch(request).await.unwrap_err();
        assert!(matches!(error, PlatformError::Network(_)), "{error}");
        server.abort();
    }

    #[tokio::test]
    async fn connects() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/", listener.local_addr().unwrap());
        // Echoes two messages, then closes.
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket =
                tokio_tungstenite::accept_async(stream).await.unwrap();
            for _ in 0..2 {
                let message = socket.next().await.unwrap().unwrap();
                socket.send(message).await.unwrap();
            }
            socket.close(None).await.unwrap();
        });

        let platform = NativePlatform::new(Handle::current());
        let mut socket = platform
            .connect(url, 100, Duration::from_secs(60))
            .await
            .unwrap();
        let messages = [
            SocketMessage::Text("hi".to_owned()),
            SocketMessage::Binary(vec![1, 2]),
        ];
        for message in &messages {
            socket.tx.unbounded_send(message.clone()).unwrap();
        }
        let echoed = socket.rx.by_ref().take(2).collect::<Vec<_>>().await;
        assert_eq!(echoed, messages);
        // The server's close ends the stream.
        assert_eq!(socket.rx.next().await, None);
    }

    /// A socket that hears nothing for its read idle, as a dead connection
    /// doesn't, closes.
    #[tokio::test]
    async fn closes_a_silent_socket() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket =
                tokio_tungstenite::accept_async(stream).await.unwrap();
            let _ = socket.next().await;
        });

        let platform = NativePlatform::new(Handle::current());
        let idle = Duration::from_millis(100);
        let mut socket = platform.connect(url, 100, idle).await.unwrap();
        let ended =
            tokio::time::timeout(Duration::from_secs(5), socket.rx.next());
        assert_eq!(ended.await.unwrap(), None);
    }

    /// A consumer that falls too far behind loses the socket, rather than
    /// what waits for it growing without bound.
    #[tokio::test]
    async fn closes_on_a_consumer_too_slow() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/", listener.local_addr().unwrap());
        let sent = Socket::QUEUE * 4;
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket =
                tokio_tungstenite::accept_async(stream).await.unwrap();
            for i in 0..sent {
                let message = Message::text(i.to_string());
                if socket.send(message).await.is_err() {
                    return;
                }
            }
            let _ = socket.next().await;
        });

        let platform = NativePlatform::new(Handle::current());
        let socket = platform
            .connect(url, 100, Duration::from_secs(60))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;
        let taken = socket.rx.collect::<Vec<_>>().await;
        assert!(taken.len() <= Socket::QUEUE + 1, "{}", taken.len());
    }

    /// An answer or a message longer than the caller takes is refused,
    /// not read whole.
    #[tokio::test]
    async fn refuses_what_is_too_long() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        // An answer that says its length, one that doesn't, then a socket
        // that sends a message of 3 bytes.
        tokio::spawn(async move {
            let answers = [
                "content-length: 3\r\n\r\nabc",
                "transfer-encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n",
            ];
            for answer in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                let _ = stream.read(&mut [0; 4096]).await.unwrap();
                let response =
                    format!("HTTP/1.1 200 OK\r\nconnection: close\r\n{answer}");
                stream.write_all(response.as_bytes()).await.unwrap();
            }
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket =
                tokio_tungstenite::accept_async(stream).await.unwrap();
            socket.send(Message::binary(vec![0; 3])).await.unwrap();
            let _ = socket.next().await;
        });

        let platform = NativePlatform::new(Handle::current());
        for _ in 0..2 {
            let request = HttpRequest {
                method: Method::Get,
                url: format!("http://{addr}/"),
                headers: Vec::new(),
                body: None,
                max_response_len: 2,
                timeout: HTTP_TIMEOUT,
            };
            let error = platform.fetch(request).await.unwrap_err();
            assert!(matches!(error, PlatformError::TooLong { max: 2 }));
        }
        let url = format!("ws://{addr}/");
        let mut socket = platform
            .connect(url, 2, Duration::from_secs(60))
            .await
            .unwrap();
        assert_eq!(socket.rx.next().await, None);
    }
}
