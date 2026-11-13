//! The account's log, as a home reads and writes it: the model of every
//! record so far, kept up to date from the live log, and this home's
//! records, appended in order.
//!
//! The model is fed by one reader in sequence order, this home's own
//! records included, so that everything the home does it decides from the
//! log alone. One writer task owns the home's record count and sends its
//! records in order; an append hands it records, and returns once they are
//! in the model and the model took them. No lock is held while a record is
//! sent, so an append never waits on another caller's future.
//!
//! The log only grows. A backend that shows a shorter log than the home
//! read, or another record where the home read one, could reopen what the
//! home finished, so the home halts: it runs nothing more, and keeps its
//! replica. Removing the replica by hand starts it over.

use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    ops::Range,
    path::Path,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use futures_util::{SinkExt, StreamExt};
use lexe_bot_core::{
    api::{LogEntry, SealedRecord},
    ids::{ChatId, NodeId, RoutineId, WriterId},
    keys::HomeKey,
    log::{
        Body, Record, RecordRef,
        model::{Model, NotApplied, Rejection},
    },
    seal::{LogKey, TooLong},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::{ed25519, rng::SysRng};
use lexe_sha256::sha256;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::Message;

use crate::{
    backend::{Backend, BackendError, Backoff},
    time,
};

/// The log, as one home sees it.
pub struct HomeLog {
    me: WriterId,
    /// Signs this home's records.
    signer: HomeKey,
    key: LogKey,
    backend: Arc<Backend>,
    seen: RwLock<Seen>,
    /// The last sequence number applied.
    applied: watch::Sender<u64>,
    /// Batches to the writer, which sends them in order.
    writes: mpsc::Sender<Batch>,
    /// The writer's end, until it runs.
    writer: Mutex<Option<mpsc::Receiver<Batch>>>,
    /// What became of each of this home's records since it started, by `n`:
    /// the hash of the first ciphertext seen with that `n`, and whether the
    /// model took it.
    mine: Mutex<BTreeMap<u64, Applied>>,
    replica: Option<Mutex<Replica>>,
    /// Why the home halted, once it has.
    halted: watch::Sender<Option<String>>,
    /// Set once the home stops, which ends every wait for the log.
    closed: watch::Sender<bool>,
    /// How many appends have waited longer than [`Self::PATIENCE`] for the
    /// log to show their records.
    stuck: watch::Sender<usize>,
}

type Applied = ([u8; 32], Result<(), Rejection>);

/// Records for the writer to append, and where it says what became of them:
/// the `n`s they took and their ciphertexts' hashes, once the backend took
/// them.
struct Batch {
    bodies: Vec<Body>,
    sent: oneshot::Sender<Result<(Range<u64>, Vec<[u8; 32]>), AppendError>>,
}

/// What the home has read of the log.
struct Seen {
    model: Model,
    /// Each chat's latest `head` record that the model took.
    moves: BTreeMap<ChatId, HeadMove>,
    /// When each routine's latest record that the model took was written,
    /// in unix milliseconds by the home's clock, as only homes write them.
    changed: BTreeMap<RoutineId, u64>,
    /// Each record's ciphertext's hash, by sequence number from 1.
    hashes: Vec<[u8; 32]>,
}

impl Seen {
    fn new(account_pk: ed25519::PublicKey) -> Self {
        Self {
            model: Model::new(account_pk),
            moves: BTreeMap::new(),
            changed: BTreeMap::new(),
            hashes: Vec::new(),
        }
    }
}

/// Where a chat's `head` record moved its head, and at which sequence
/// number.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct HeadMove {
    pub seq: u64,
    pub head: Option<NodeId>,
}

/// Why an append failed.
#[derive(Debug, thiserror::Error)]
pub enum AppendError {
    #[error(transparent)]
    Backend(#[from] BackendError),
    #[error(transparent)]
    TooLong(#[from] TooLong),
    /// The log has another record with its `n`, or the model rejected it.
    #[error("The log refused this home's record: {0}")]
    Refused(String),
    #[error("The home halted: {0}")]
    Halted(String),
    #[error("The home is stopping")]
    Stopped,
}

impl HomeLog {
    const READ_LIMIT: u32 = 1000;
    /// How many batches may wait for the writer.
    const WRITES: usize = 64;
    /// The longest an append waits between its reads of the log.
    const MAX_READ_WAIT: Duration = Duration::from_secs(30);
    /// How long an append waits for the log to show its records before the
    /// log counts as unavailable. It waits on all the same.
    pub const PATIENCE: Duration = if cfg!(test) {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(30)
    };
    /// How often the live log is pinged. A socket that hears nothing for two
    /// of these is dropped for a new one.
    const PING_INTERVAL: Duration = if cfg!(test) {
        Duration::from_millis(100)
    } else {
        Duration::from_secs(30)
    };
    const SHORTER_LOG: &str =
        "The backend's log is shorter than this home read";

    /// Reads the log from the replica, if any, and then the backend, as
    /// writer `me`, which signs with `signer`.
    pub async fn open(
        me: WriterId,
        signer: HomeKey,
        key: LogKey,
        account_pk: ed25519::PublicKey,
        backend: Arc<Backend>,
        replica: Option<Replica>,
    ) -> Result<Arc<Self>, BackendError> {
        let (writes, writer) = mpsc::channel(Self::WRITES);
        let log = Self {
            me,
            signer,
            key,
            backend,
            seen: RwLock::new(Seen::new(account_pk)),
            applied: watch::channel(0).0,
            writes,
            writer: Mutex::new(Some(writer)),
            mine: Mutex::new(BTreeMap::new()),
            replica: replica.map(Mutex::new),
            halted: watch::channel(None).0,
            closed: watch::channel(false).0,
            stuck: watch::channel(0).0,
        };
        if let Some(replica) = &log.replica {
            let entries = replica.lock().unwrap().take_entries();
            for (seq, data) in entries {
                log.apply(seq, &data, false);
            }
        }
        // The backend must still have the last record the replica has.
        let last = log.seq();
        if last > 0 {
            let read = log.backend.read(last - 1, 1).await?;
            match read.records.first() {
                Some(entry) => log.apply(entry.seq, &entry.data.0, true),
                None => log.halt(Self::SHORTER_LOG),
            }
        }
        log.catch_up().await?;
        Ok(Arc::new(log))
    }

    /// Reads the model. `f` must not block.
    pub fn read<T>(&self, f: impl FnOnce(&Model) -> T) -> T {
        f(&self.seen.read().unwrap().model)
    }

    /// Reads the model, and each chat's latest head move. `f` must not
    /// block.
    pub fn read_moves<T>(
        &self,
        f: impl FnOnce(&Model, &BTreeMap<ChatId, HeadMove>) -> T,
    ) -> T {
        let seen = self.seen.read().unwrap();
        f(&seen.model, &seen.moves)
    }

    /// Reads the model, and when each routine last changed. `f` must not
    /// block.
    pub fn read_routines<T>(
        &self,
        f: impl FnOnce(&Model, &BTreeMap<RoutineId, u64>) -> T,
    ) -> T {
        let seen = self.seen.read().unwrap();
        f(&seen.model, &seen.changed)
    }

    /// The last sequence number applied, which changes as records arrive.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.applied.subscribe()
    }

    /// Why the home halted, if it has.
    pub fn halted(&self) -> Option<String> {
        self.halted.borrow().clone()
    }

    /// Ends every wait for the log, as the home stops.
    pub fn close(&self) {
        self.closed.send_replace(true);
    }

    /// Why the log is unavailable now, if it is.
    pub fn unavailable(&self) -> Option<String> {
        let stuck = *self.stuck.borrow();
        let patience = Self::PATIENCE;
        (stuck > 0).then(|| {
            format!("{stuck} appends wait over {patience:?} for the log")
        })
    }

    /// Changes as [`Self::unavailable`] may.
    pub fn subscribe_unavailable(&self) -> watch::Receiver<usize> {
        self.stuck.subscribe()
    }

    /// Resolves once the home halts.
    pub async fn halts(&self) {
        let mut halted = self.halted.subscribe();
        let _ = halted.wait_for(Option::is_some).await;
    }

    /// Halts the home: it runs nothing more.
    fn halt(&self, why: &str) {
        match self.replica {
            Some(_) => tracing::error!(
                "Halted: {why}. Remove the replica to start over."
            ),
            None => tracing::error!("Halted: {why}"),
        }
        self.halted.send_if_modified(|halted| {
            let first = halted.is_none();
            halted.get_or_insert_with(|| why.to_owned());
            first
        });
    }

    /// Appends `bodies` as this home's records, in order, and returns their
    /// names once the model took them. The writer sends them.
    pub async fn append(
        &self,
        bodies: Vec<Body>,
    ) -> Result<Vec<RecordRef>, AppendError> {
        if bodies.is_empty() {
            return Ok(Vec::new());
        }
        let (sent, taken) = oneshot::channel();
        let batch = Batch { bodies, sent };
        self.writes
            .send(batch)
            .await
            .map_err(|_| AppendError::Stopped)?;
        let (ns, hashes) = taken.await.map_err(|_| AppendError::Stopped)??;

        // The model must take each, and not another record with its `n`.
        let outcomes = self.outcomes(ns.clone()).await?;
        let refused = hashes.iter().zip(outcomes).find_map(
            |(hash, outcome)| match outcome {
                (theirs, _) if theirs != *hash =>
                    Some("Another record has its number".to_owned()),
                (_, Err(rejection)) => Some(rejection.to_string()),
                (_, Ok(())) => None,
            },
        );
        if let Some(why) = refused {
            return Err(AppendError::Refused(why));
        }
        Ok(ns.map(|n| RecordRef { writer: self.me, n }).collect())
    }

    /// The writer: sends the records handed to it, in order, for as long as
    /// the home runs. It alone counts this home's records. Run once.
    pub async fn write(self: Arc<Self>) {
        let mut writes = self.writer.lock().unwrap().take().expect("Once");
        let mut next_n = 0;
        while let Some(Batch { bodies, sent }) = writes.recv().await {
            // The log may hold records of this home that the writer didn't
            // count, as before a restart, or after a refusal.
            next_n = next_n.max(self.read(|model| model.next_n(&self.me)));
            let ns = next_n..next_n + bodies.len() as u64;
            let result = self.write_one(ns.clone(), bodies).await;
            if result.is_ok() {
                next_n = ns.end;
            }
            let _ = sent.send(result);
        }
    }

    /// Seals and sends `bodies` as records `ns`, returning their hashes.
    async fn write_one(
        &self,
        ns: Range<u64>,
        bodies: Vec<Body>,
    ) -> Result<(Range<u64>, Vec<[u8; 32]>), AppendError> {
        if let Some(why) = self.halted() {
            return Err(AppendError::Halted(why));
        }
        let sealed = self.seal(ns.start, bodies)?;
        let hashes = sealed
            .iter()
            .map(|record| sha256::digest(&record.0).to_array())
            .collect::<Vec<_>>();
        self.send(sealed, &ns).await?;
        Ok((ns, hashes))
    }

    /// `bodies` as this home's records from `first_n`, sealed.
    fn seal(
        &self,
        first_n: u64,
        bodies: Vec<Body>,
    ) -> Result<Vec<SealedRecord>, TooLong> {
        let mut rng = SysRng::new();
        let at = time::now_ms();
        (first_n..)
            .zip(bodies)
            .map(|(n, body)| {
                let record = Record {
                    v: Record::VERSION,
                    writer: self.me,
                    n,
                    at,
                    body,
                };
                let signer = self.signer.key_pair();
                self.key
                    .seal_record(&mut rng, signer, &record)
                    .map(SealedRecord)
            })
            .collect()
    }

    /// What became of this home's records `ns`, once the model has them,
    /// however long that takes, unless the home stops or halts first. It
    /// reads the log itself with backoff, so as not to depend on the live
    /// log alone, and past [`Self::PATIENCE`] counts as stuck.
    async fn outcomes(
        &self,
        ns: Range<u64>,
    ) -> Result<Vec<Applied>, AppendError> {
        let mut applied = self.subscribe();
        let mut closed = self.closed.subscribe();
        let mut halted = self.halted.subscribe();
        let start = tokio::time::Instant::now();
        let mut stuck = None;
        let mut wait = Duration::from_millis(250);
        let mut read_at = start + wait;
        loop {
            {
                let mut mine = self.mine.lock().unwrap();
                if ns.clone().all(|n| mine.contains_key(&n)) {
                    let outcomes = ns.map(|n| mine.remove(&n).expect("Has"));
                    return Ok(outcomes.collect());
                }
            }
            if let Some(why) = self.halted() {
                return Err(AppendError::Halted(why));
            }
            if *closed.borrow_and_update() {
                return Err(AppendError::Stopped);
            }
            tokio::select! {
                changed = applied.changed() =>
                    changed.expect("The log holds the sender"),
                () = tokio::time::sleep_until(read_at) => {
                    if let Err(error) = self.catch_up().await {
                        tracing::debug!("Failed to read the log: {error}");
                    }
                    wait = (wait * 2).min(Self::MAX_READ_WAIT);
                    read_at = tokio::time::Instant::now() + wait;
                }
                () = tokio::time::sleep_until(start + Self::PATIENCE),
                    if stuck.is_none() =>
                {
                    tracing::warn!("Records {ns:?} wait for the log");
                    stuck = Some(Stuck::new(&self.stuck));
                }
                _ = closed.changed() => (),
                _ = halted.changed() => (),
            }
        }
    }

    /// Sends records `ns`, retrying while the backend is unreachable, until
    /// the backend took them or the log shows they landed.
    async fn send(
        &self,
        sealed: Vec<SealedRecord>,
        ns: &Range<u64>,
    ) -> Result<(), AppendError> {
        let mut backoff = Backoff::new();
        loop {
            let error = match self.backend.append(sealed.clone()).await {
                Ok(_) => return Ok(()),
                Err(error) if error.is_transient() => error,
                Err(error) => return Err(error.into()),
            };
            tracing::warn!("Append failed, retrying: {error}");
            backoff.wait().await;
            if let Some(why) = self.halted() {
                return Err(AppendError::Halted(why));
            }
            // A failed response may hide an append that landed.
            if self.catch_up().await.is_ok() {
                let next_n = self.read(|model| model.next_n(&self.me));
                if next_n >= ns.end {
                    return Ok(());
                }
            }
        }
    }

    /// Follows the live log for good, reconnecting as needed.
    pub async fn follow(self: Arc<Self>) {
        let mut backoff = Backoff::new();
        while self.halted().is_none() {
            match self.follow_once().await {
                Ok(()) => tracing::info!("The live log closed; reconnecting"),
                Err(error) => tracing::warn!("The live log failed: {error}"),
            }
            backoff.wait().await;
        }
    }

    async fn follow_once(&self) -> Result<(), BackendError> {
        let mut socket = self.backend.live(self.seq()).await?;
        let mut ping = tokio::time::interval(Self::PING_INTERVAL);
        let mut heard = Instant::now();
        loop {
            let message = tokio::select! {
                message = socket.next() => match message {
                    Some(message) => message?,
                    None => return Ok(()),
                },
                _ = ping.tick() => {
                    if heard.elapsed() > 2 * Self::PING_INTERVAL {
                        return Err(BackendError::Silent);
                    }
                    socket.send(Message::Ping(Default::default())).await?;
                    continue;
                }
            };
            heard = Instant::now();
            let entry = match &message {
                Message::Text(text) =>
                    serde_json::from_str::<LogEntry>(text.as_str()),
                Message::Binary(data) => serde_json::from_slice(data),
                Message::Close(_) => return Ok(()),
                _ => continue,
            };
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    tracing::warn!("Malformed live log entry: {error}");
                    continue;
                }
            };
            // Read what the socket skipped.
            if entry.seq > self.seq() + 1 {
                self.catch_up().await?;
            }
            self.apply(entry.seq, &entry.data.0, true);
            if self.halted().is_some() {
                return Ok(());
            }
        }
    }

    /// Reads every record the backend has after the model's.
    async fn catch_up(&self) -> Result<(), BackendError> {
        let mut limit = Self::READ_LIMIT;
        loop {
            let after = self.seq();
            // A body too long to take is asked for again with fewer records.
            let read = match self.backend.read(after, limit).await {
                Err(BackendError::TooLong { .. }) if limit > 1 => {
                    limit /= 2;
                    continue;
                }
                read => read?,
            };
            if read.latest < after {
                self.halt(Self::SHORTER_LOG);
                return Ok(());
            }
            let last = read.records.last().map(|entry| entry.seq);
            for entry in read.records {
                self.apply(entry.seq, &entry.data.0, true);
            }
            match last {
                Some(last) if last < read.latest => continue,
                _ => return Ok(()),
            }
        }
    }

    /// Applies the record at `seq`, the model's next, keeping its
    /// ciphertext in the replica if `keep`. A record the model has must be
    /// the one it read, or the home halts.
    fn apply(&self, seq: u64, data: &[u8], keep: bool) {
        let mut seen = self.seen.write().unwrap();
        let Seen {
            model,
            moves,
            changed,
            hashes,
        } = &mut *seen;
        let hash = sha256::digest(data).to_array();
        if seq <= model.seq() {
            let index =
                seq.checked_sub(1).and_then(|i| usize::try_from(i).ok());
            if index.and_then(|index| hashes.get(index)) != Some(&hash) {
                drop(seen);
                let why = format!("The backend changed record {seq}");
                self.halt(&why);
            }
            return;
        }
        if seq != model.seq() + 1 || self.halted().is_some() {
            return;
        }
        hashes.push(hash);
        if keep && let Some(replica) = &self.replica {
            let mut replica = replica.lock().unwrap();
            if let Err(error) = replica.append(seq, data) {
                tracing::warn!("Failed to keep record {seq}: {error}");
            }
        }
        match self.key.open_record(data) {
            Ok(record) => {
                // Whose record it is, once the model checked its signature.
                let outcome = match model.apply(seq, record) {
                    Ok(accepted) => {
                        let record = accepted.record;
                        match &record.body {
                            Body::Head { chat, head, .. } => {
                                let head = *head;
                                moves.insert(*chat, HeadMove { seq, head });
                            }
                            Body::Routine { routine, .. } => {
                                changed.insert(routine.id, record.at);
                            }
                            _ => (),
                        }
                        Some((record.as_ref(), Ok(())))
                    }
                    Err(NotApplied::Rejected { re, rejection }) =>
                        Some((re, Err(rejection))),
                    Err(NotApplied::Dropped | NotApplied::OutOfOrder) => None,
                };
                if let Some((re, outcome)) = outcome
                    && re.writer == self.me
                {
                    let mut mine = self.mine.lock().unwrap();
                    mine.entry(re.n).or_insert((hash, outcome));
                }
            }
            Err(error) => {
                tracing::warn!("Record {seq} doesn't open: {error}");
                let _ = model.apply_unreadable(seq);
            }
        }
        drop(seen);
        self.applied.send_replace(seq);
    }

    fn seq(&self) -> u64 {
        self.read(|model| model.seq())
    }
}

/// An append that waits past [`HomeLog::PATIENCE`], counted while it does.
struct Stuck<'a>(&'a watch::Sender<usize>);

impl<'a> Stuck<'a> {
    fn new(count: &'a watch::Sender<usize>) -> Self {
        count.send_modify(|count| *count += 1);
        Self(count)
    }
}

impl Drop for Stuck<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|count| *count -= 1);
    }
}

// --- Replica --- //

/// The log's ciphertext in a file, so that a restarting machine home reads
/// only what is new. As a cache, it drops whatever doesn't read cleanly,
/// to be read again.
pub struct Replica {
    /// Opened to append.
    file: File,
    /// The entries read when it was opened, until taken.
    entries: Vec<(u64, Vec<u8>)>,
}

impl Replica {
    /// Each entry's header: its sequence number and its length, big-endian.
    const HEADER_LEN: usize = 8 + 4;

    /// Opens the replica at `path`, keeping its entries from sequence
    /// number 1 on, up to the first that doesn't follow or is torn.
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut data = Vec::new();
        if let Ok(mut file) = File::open(path) {
            file.read_to_end(&mut data)?;
        }
        let mut entries = Vec::new();
        let mut at = 0;
        while let Some(header) = data.get(at..at + Self::HEADER_LEN) {
            let seq = u64::from_be_bytes(header[..8].try_into().unwrap());
            let len = u32::from_be_bytes(header[8..].try_into().unwrap());
            let start = at + Self::HEADER_LEN;
            let Some(record) = data.get(start..start + len as usize) else {
                break;
            };
            if seq != entries.len() as u64 + 1 {
                break;
            }
            entries.push((seq, record.to_vec()));
            at = start + len as usize;
        }
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path)?;
        file.set_len(at as u64)?;
        Ok(Self { file, entries })
    }

    fn take_entries(&mut self) -> Vec<(u64, Vec<u8>)> {
        std::mem::take(&mut self.entries)
    }

    fn append(&mut self, seq: u64, data: &[u8]) -> io::Result<()> {
        let len = u32::try_from(data.len()).map_err(io::Error::other)?;
        let entry = [&seq.to_be_bytes()[..], &len.to_be_bytes(), data].concat();
        self.file.write_all(&entry)
    }
}

#[cfg(test)]
mod test {
    use std::fs;

    use super::*;

    #[test]
    fn the_replica_keeps_what_reads_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replica");
        let mut replica = Replica::open(&path).unwrap();
        assert!(replica.take_entries().is_empty());
        replica.append(1, b"one").unwrap();
        replica.append(2, b"two").unwrap();
        drop(replica);

        let mut replica = Replica::open(&path).unwrap();
        let entries = replica.take_entries();
        assert_eq!(entries, [(1, b"one".to_vec()), (2, b"two".to_vec())]);
        // A torn entry, then one out of order, are dropped.
        replica.append(3, b"three").unwrap();
        replica.file.write_all(&[0, 0, 0]).unwrap();
        drop(replica);
        let len = fs::metadata(&path).unwrap().len();
        let mut replica = Replica::open(&path).unwrap();
        assert_eq!(replica.take_entries().len(), 3);
        assert_eq!(fs::metadata(&path).unwrap().len(), len - 3);
        replica.append(5, b"five").unwrap();
        drop(replica);
        let mut replica = Replica::open(&path).unwrap();
        assert_eq!(replica.take_entries().len(), 3);
    }
}
