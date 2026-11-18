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
    collections::{BTreeMap, VecDeque},
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    ops::Range,
    path::Path,
    sync::{Arc, Mutex, RwLock, Weak},
    time::{Duration, Instant},
};

use futures_util::{SinkExt, StreamExt};
use lexe_bot_core::{
    api::{LogEntry, SealedRecord},
    ids::{ChatId, NodeId, RoutineId, WriterId},
    keys::HomeKey,
    log::{
        Body, Record, RecordRef, SignedRecord,
        model::{Model, NotApplied, Rejection},
    },
    seal::{LogKey, TooLong},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::{ed25519, rng::SysRng};
use lexe_sha256::sha256;
use serde::Deserialize;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::Message;

use crate::{
    backend::{Backend, BackendError, Backoff, Unreachable},
    start::Limits,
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
    /// Who waits for each of this home's records on its way, by `n`. An
    /// entry goes once its record shows, or once its waiter has gone, as the
    /// next batch goes out.
    mine: Mutex<BTreeMap<u64, Weak<Awaited>>>,
    replica: Option<Mutex<Replica>>,
    /// How many records a home with a replica reads that no writer signed,
    /// or that don't open, before it halts: the replica keeps their hashes.
    max_unauthentic: u64,
    /// How large a home's replica may grow before it halts.
    max_replica_bytes: u64,
    /// Why the home halted, once it has.
    halted: watch::Sender<Option<String>>,
    /// Set once the home stops, which ends every wait for the log.
    closed: watch::Sender<bool>,
    /// Why the log is unavailable now, if it is.
    unavailable: watch::Sender<Unavailable>,
}

type Applied = ([u8; 32], Result<(), Rejection>);

/// What became of an append's records, by `n`, as the model applies them:
/// the hash of the first ciphertext seen with that `n`, and whether the
/// model took it.
#[derive(Default)]
struct Awaited(Mutex<BTreeMap<u64, Applied>>);

/// Records for the writer to append, who waits for them, if anyone, and
/// where it says what became of them: the `n`s they took and their
/// ciphertexts' hashes, once the backend took them.
struct Batch {
    bodies: Vec<Body>,
    awaited: Weak<Awaited>,
    sent: Option<Sent>,
}

type Sent = oneshot::Sender<Result<(Range<u64>, Vec<[u8; 32]>), AppendError>>;

/// What the home has read of the log.
struct Seen {
    model: Model,
    /// Each chat's latest `head` record that the model took.
    moves: BTreeMap<ChatId, HeadMove>,
    /// When each routine's latest record that the model took was written,
    /// in unix milliseconds by the home's clock, as only homes write them.
    changed: BTreeMap<RoutineId, u64>,
    /// The last record read: its sequence number and its ciphertext's
    /// hash, which a read again must match.
    last: Option<(u64, [u8; 32])>,
    unauthentic: Unauthentic,
}

/// The records read that no writer signed, or that don't open.
#[derive(Clone, Debug, Default)]
pub struct Unauthentic {
    pub count: u64,
    /// The sequence numbers of the last few, oldest first.
    pub last: VecDeque<u64>,
}

impl Seen {
    fn new(account_pk: ed25519::PublicKey) -> Self {
        Self {
            model: Model::new(account_pk),
            moves: BTreeMap::new(),
            changed: BTreeMap::new(),
            last: None,
            unauthentic: Unauthentic::default(),
        }
    }

    /// Whether the record at `seq`, whose ciphertext's hash is `hash`, is
    /// the model's next. A record read again must be the last one read, or
    /// the backend changed it, which is returned.
    fn next(&self, seq: u64, hash: [u8; 32]) -> Result<bool, String> {
        match self.last {
            Some((last, theirs)) if seq == last && hash != theirs =>
                Err(format!("The backend changed record {seq}")),
            _ => Ok(seq == self.model.seq() + 1),
        }
    }
}

impl Unauthentic {
    /// How many sequence numbers it keeps.
    const LAST: usize = 8;

    fn note(&mut self, seq: u64) {
        self.count += 1;
        if self.last.len() == Self::LAST {
            self.last.pop_front();
        }
        self.last.push_back(seq);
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
    /// writer `me`, which signs with `signer`. A home with a replica halts
    /// once it read more than `limits.max_unauthentic` records that no
    /// writer signed, or that don't open, or a log that would make its
    /// replica pass `limits.max_replica_bytes`.
    pub async fn open(
        me: WriterId,
        signer: HomeKey,
        key: LogKey,
        account_pk: ed25519::PublicKey,
        backend: Arc<Backend>,
        replica: Option<Replica>,
        limits: Limits,
    ) -> Result<Arc<Self>, BackendError> {
        let Limits {
            max_unauthentic,
            max_replica_bytes,
        } = limits;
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
            max_unauthentic,
            max_replica_bytes,
            halted: watch::channel(None).0,
            closed: watch::channel(false).0,
            unavailable: watch::channel(Unavailable::default()).0,
        };
        if let Some(replica) = &log.replica {
            let entries = replica.lock().unwrap().take_entries();
            for (seq, kept) in entries {
                match kept {
                    Kept::Record(data) => log.apply(seq, &data, false),
                    Kept::Hash(hash) => log.apply_unauthentic(seq, hash),
                }
            }
        }
        // The backend must still have the last record the replica has, as
        // the catch-up checks.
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
        let Unavailable { stuck, broken } = self.unavailable.borrow().clone();
        let patience = Self::PATIENCE;
        broken.or_else(|| {
            (stuck > 0).then(|| {
                format!("{stuck} appends wait over {patience:?} for the log")
            })
        })
    }

    /// Changes as [`Self::unavailable`] may.
    pub fn subscribe_unavailable(&self) -> watch::Receiver<Unavailable> {
        self.unavailable.subscribe()
    }

    /// Notes why the backend's log doesn't read as a log, or that it does
    /// again.
    fn note_broken(&self, broken: Option<String>) {
        self.unavailable.send_if_modified(|unavailable| {
            let changed = unavailable.broken != broken;
            unavailable.broken = broken;
            changed
        });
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
        let awaited = Arc::new(Awaited::default());
        let (sent, taken) = oneshot::channel();
        let batch = Batch {
            bodies,
            awaited: Arc::downgrade(&awaited),
            sent: Some(sent),
        };
        self.writes
            .send(batch)
            .await
            .map_err(|_| AppendError::Stopped)?;
        let (ns, hashes) = taken.await.map_err(|_| AppendError::Stopped)??;

        // The model must take each, and not another record with its `n`.
        let outcomes = self.outcomes(&awaited, ns.clone()).await?;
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

    /// How many of this home's records on their way have an entry for their
    /// waiter.
    #[cfg(test)]
    pub fn awaited(&self) -> usize {
        self.mine.lock().unwrap().len()
    }

    /// Hands `bodies` to the writer, to append as this home's records after
    /// those before them, waiting for nothing more: the log takes them or
    /// not, if they ever show.
    pub async fn hand(&self, bodies: Vec<Body>) -> Result<(), AppendError> {
        if bodies.is_empty() {
            return Ok(());
        }
        let batch = Batch {
            bodies,
            awaited: Weak::new(),
            sent: None,
        };
        self.writes
            .send(batch)
            .await
            .map_err(|_| AppendError::Stopped)
    }

    /// The writer: sends the records handed to it, in order, for as long as
    /// the home runs. It alone counts this home's records. Run once.
    /// When the home stops or halts, it says what it leaves unsent: the
    /// next start writes it again from the log, as after a kill.
    pub async fn write(self: Arc<Self>) {
        let mut writes = self.writer.lock().unwrap().take().expect("Once");
        let mut next_n = 0;
        loop {
            let Batch {
                bodies,
                awaited,
                sent,
            } = tokio::select! {
                batch = writes.recv() => match batch {
                    Some(batch) => batch,
                    None => return,
                },
                _ = self.ended() => return self.leave_unsent(&mut writes, &[]),
            };
            // The log may hold records of this home that the writer didn't
            // count, as before a restart, or after a refusal.
            next_n = next_n.max(self.read(|model| model.next_n(&self.me)));
            let ns = next_n..next_n + bodies.len() as u64;
            let kinds = bodies.iter().map(helpers::kind).collect::<Vec<_>>();
            let result = self.write_one(ns.clone(), bodies, awaited).await;
            let ended = matches!(
                result,
                Err(AppendError::Stopped | AppendError::Halted(_))
            );
            if result.is_ok() {
                next_n = ns.end;
            }
            if let Some(sent) = sent {
                let _ = sent.send(result);
            }
            if ended {
                return self.leave_unsent(&mut writes, &kinds);
            }
        }
    }

    /// Says what the writer leaves unsent as the home stops or halts: the
    /// batch it was sending, of `kinds`, and those queued, which it ends.
    fn leave_unsent(
        &self,
        writes: &mut mpsc::Receiver<Batch>,
        kinds: &[&'static str],
    ) {
        let mut left = kinds.to_vec();
        while let Ok(Batch { bodies, sent, .. }) = writes.try_recv() {
            left.extend(bodies.iter().map(helpers::kind));
            if let Some(sent) = sent {
                let _ = sent.send(Err(AppendError::Stopped));
            }
        }
        writes.close();
        if !left.is_empty() {
            let left = left.join(", ");
            tracing::warn!("Left unsent as the home stopped: {left}");
        }
    }

    /// Resolves once the home stops or halts, with the error that says so.
    async fn ended(&self) -> AppendError {
        let mut closed = self.closed.subscribe();
        let mut halted = self.halted.subscribe();
        tokio::select! {
            _ = closed.wait_for(|closed| *closed) => AppendError::Stopped,
            _ = halted.wait_for(Option::is_some) =>
                AppendError::Halted(self.halted().unwrap_or_default()),
        }
    }

    /// Seals and sends `bodies` as records `ns`, for `awaited`, if it
    /// waits, and returns their hashes.
    async fn write_one(
        &self,
        ns: Range<u64>,
        bodies: Vec<Body>,
        awaited: Weak<Awaited>,
    ) -> Result<(Range<u64>, Vec<[u8; 32]>), AppendError> {
        if let Some(why) = self.halted() {
            return Err(AppendError::Halted(why));
        }
        let sealed = self.seal(ns.start, bodies)?;
        {
            let mut mine = self.mine.lock().unwrap();
            mine.retain(|_, waiter| waiter.strong_count() > 0);
            if awaited.strong_count() > 0 {
                mine.extend(ns.clone().map(|n| (n, awaited.clone())));
            }
        }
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
        awaited: &Awaited,
        ns: Range<u64>,
    ) -> Result<Vec<Applied>, AppendError> {
        let mut applied = self.subscribe();
        let start = tokio::time::Instant::now();
        let mut stuck = None;
        let mut wait = Duration::from_millis(250);
        let mut read_at = start + wait;
        loop {
            {
                let mut outcomes = awaited.0.lock().unwrap();
                if ns.clone().all(|n| outcomes.contains_key(&n)) {
                    let outcomes =
                        ns.map(|n| outcomes.remove(&n).expect("Has"));
                    return Ok(outcomes.collect());
                }
            }
            tokio::select! {
                error = self.ended() => return Err(error),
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
                    stuck = Some(Stuck::new(&self.unavailable));
                }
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
        let mut failing_since = None;
        let mut stuck = None;
        loop {
            let sent = tokio::select! {
                sent = self.backend.append(sealed.clone()) => sent,
                error = self.ended() => return Err(error),
            };
            let error = match sent {
                Ok(_) => return Ok(()),
                Err(error) if error.is_transient() => error,
                Err(error) => return Err(error.into()),
            };
            tracing::warn!("Append failed, retrying: {error}");
            // Failing past its patience, the log counts as unavailable.
            let since = *failing_since.get_or_insert_with(Instant::now);
            tokio::select! {
                () = backoff.wait() => (),
                error = self.ended() => return Err(error),
            }
            if stuck.is_none() && since.elapsed() >= Self::PATIENCE {
                stuck = Some(Stuck::new(&self.unavailable));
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
        let mut unreachable = Unreachable::new("the live log", &self.backend);
        while self.halted().is_none() {
            match self.follow_once(&mut unreachable).await {
                Ok(()) => tracing::info!("The live log closed; reconnecting"),
                Err(error) => unreachable.failed(&error),
            }
            backoff.wait().await;
        }
    }

    /// Follows the live log from the last record read, after a catch-up
    /// anchored on it, until the socket closes or fails.
    async fn follow_once(
        &self,
        unreachable: &mut Unreachable,
    ) -> Result<(), BackendError> {
        self.catch_up().await?;
        let mut socket = self.backend.live(self.seq()).await?;
        unreachable.reached();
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
            let data = match &message {
                Message::Text(text) => text.as_bytes(),
                Message::Binary(data) => data.as_ref(),
                Message::Close(frame) =>
                    return self.backend.closed(frame.as_ref()),
                _ => continue,
            };
            let Some(entry) = self.live_entry(data)? else {
                continue;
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

    /// The entry a live log message carries, or none for a keepalive.
    /// Anything else is a broken backend.
    fn live_entry(
        &self,
        data: &[u8],
    ) -> Result<Option<LogEntry>, BackendError> {
        /// What the backend sends now and then, for browsers to see.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Keepalive {
            keepalive: bool,
        }
        if let Ok(entry) = serde_json::from_slice::<LogEntry>(data) {
            return Ok(Some(entry));
        }
        match serde_json::from_slice::<Keepalive>(data) {
            Ok(Keepalive { keepalive: true }) => Ok(None),
            _ => Err(self.broken("The live log sent what isn't an entry")),
        }
    }

    /// Reads every record the backend has after the model's. Each page
    /// starts again at the last record read, which anchors it: the backend
    /// must still have that record, and go on from it with no gap, to a
    /// `latest` no lower than the page's last, and each page must advance.
    /// A backend that does otherwise is broken.
    pub async fn catch_up(&self) -> Result<(), BackendError> {
        let mut limit = Self::READ_LIMIT;
        loop {
            let after = self.seq();
            let from = after.saturating_sub(1);
            // A body too long to take is asked for again with fewer records,
            // down to the anchor and one more.
            let read = match self.backend.read(from, limit).await {
                Err(BackendError::TooLong { .. }) if limit > 2 => {
                    limit /= 2;
                    continue;
                }
                read => read?,
            };
            if read.latest < after {
                self.halt(Self::SHORTER_LOG);
                return Ok(());
            }
            let seqs = read.records.iter().map(|entry| entry.seq);
            let last = read.records.last().map_or(from, |entry| entry.seq);
            let anchored = after == 0 || !read.records.is_empty();
            let broken = if !anchored || !seqs.eq(from + 1..=last) {
                Some("doesn't go on from the last record read")
            } else if read.latest < last {
                Some("ends before its last record")
            } else if last <= after && read.latest > after {
                Some("doesn't advance")
            } else {
                None
            };
            if let Some(why) = broken {
                return Err(self.broken(&format!("The backend's log {why}")));
            }
            for entry in read.records {
                self.apply(entry.seq, &entry.data.0, true);
            }
            if self.halted().is_some() || last >= read.latest {
                self.note_broken(None);
                return Ok(());
            }
        }
    }

    /// Notes that the backend's log doesn't read as a log, for `why`.
    fn broken(&self, why: &str) -> BackendError {
        self.note_broken(Some(why.to_owned()));
        BackendError::Broken(why.to_owned())
    }

    /// Applies the record at `seq`, the model's next, whose ciphertext is
    /// `data`, keeping it in the replica if `keep`: all of an authentic
    /// record, one the model accepted or rejected, and only the hash of one
    /// that no writer signed or that doesn't open. A record read again must
    /// be the one read, or the home halts.
    fn apply(&self, seq: u64, data: &[u8], keep: bool) {
        let hash = sha256::digest(data).to_array();
        let mut seen = self.seen.write().unwrap();
        match seen.next(seq, hash) {
            Ok(true) if self.halted().is_none() => (),
            Ok(_) => return,
            Err(why) => {
                drop(seen);
                return self.halt(&why);
            }
        }
        let authentic = match self.key.open_record(data) {
            Ok(record) => self.reduce(&mut seen, seq, record, hash),
            Err(error) => {
                tracing::warn!("Record {seq} doesn't open: {error}");
                let _ = seen.model.apply_unreadable(seq);
                false
            }
        };
        seen.last = Some((seq, hash));
        if keep && let Some(replica) = &self.replica {
            let kept = match authentic {
                true => Kept::Record(data.to_vec()),
                false => Kept::Hash(hash),
            };
            let mut replica = replica.lock().unwrap();
            if replica.len_after(&kept) > self.max_replica_bytes {
                drop(replica);
                drop(seen);
                let max = self.max_replica_bytes;
                let why = format!(
                    "Record {seq} would take the replica past {max} bytes"
                );
                return self.halt(&why);
            }
            if let Err(error) = replica.append(seq, &kept) {
                tracing::warn!("Failed to keep record {seq}: {error}");
            }
        }
        if !authentic {
            seen.unauthentic.note(seq);
        }
        drop(seen);
        self.after_apply(seq);
    }

    /// Applies record `seq` from the replica, which kept only its hash, as
    /// no writer signed it or it doesn't open.
    fn apply_unauthentic(&self, seq: u64, hash: [u8; 32]) {
        let mut seen = self.seen.write().unwrap();
        if seen.next(seq, hash) != Ok(true) {
            return;
        }
        let _ = seen.model.apply_unreadable(seq);
        seen.last = Some((seq, hash));
        seen.unauthentic.note(seq);
        drop(seen);
        self.after_apply(seq);
    }

    /// Hands authentic `record`, at `seq`, to the model, and notes what it
    /// says of the home's own records. Returns whether it was authentic:
    /// accepted, or rejected, but not dropped.
    fn reduce(
        &self,
        seen: &mut Seen,
        seq: u64,
        record: SignedRecord,
        hash: [u8; 32],
    ) -> bool {
        // Whose record it is, once the model checked its signature.
        let outcome = match seen.model.apply(seq, record) {
            Ok(accepted) => {
                let record = accepted.record;
                match &record.body {
                    Body::Head { chat, head, .. } => {
                        let head = *head;
                        seen.moves.insert(*chat, HeadMove { seq, head });
                    }
                    Body::Routine { routine, .. } => {
                        seen.changed.insert(routine.id, record.at);
                    }
                    _ => (),
                }
                (record.as_ref(), Ok(()))
            }
            Err(NotApplied::Rejected { re, rejection }) => (re, Err(rejection)),
            Err(NotApplied::Dropped | NotApplied::OutOfOrder) => return false,
        };
        let (re, outcome) = outcome;
        if re.writer == self.me {
            let waiter = self.mine.lock().unwrap().remove(&re.n);
            if let Some(awaited) = waiter.and_then(|waiter| waiter.upgrade()) {
                awaited.0.lock().unwrap().insert(re.n, (hash, outcome));
            }
        }
        true
    }

    /// Tells the waiters that record `seq` is applied, unless a home with a
    /// replica has now read too many unauthentic records, which halts it.
    fn after_apply(&self, seq: u64) {
        let unauthentic = self.read_unauthentic().count;
        if self.replica.is_some() && unauthentic > self.max_unauthentic {
            let max = self.max_unauthentic;
            let why = format!(
                "Read {unauthentic} records that no writer signed or that \
                 don't open, more than {max}"
            );
            self.halt(&why);
        }
        self.applied.send_replace(seq);
    }

    /// The records read that no writer signed, or that don't open.
    pub fn read_unauthentic(&self) -> Unauthentic {
        self.seen.read().unwrap().unauthentic.clone()
    }

    fn seq(&self) -> u64 {
        self.read(|model| model.seq())
    }
}

/// Why the log is unavailable.
#[derive(Clone, Debug, Default)]
pub struct Unavailable {
    /// How many appends wait past [`HomeLog::PATIENCE`] for the log to show
    /// their records.
    stuck: usize,
    /// Why the backend's last read didn't read as a log, if it didn't.
    broken: Option<String>,
}

/// An append that waits past [`HomeLog::PATIENCE`], counted while it does.
struct Stuck<'a>(&'a watch::Sender<Unavailable>);

impl<'a> Stuck<'a> {
    fn new(unavailable: &'a watch::Sender<Unavailable>) -> Self {
        unavailable.send_modify(|unavailable| unavailable.stuck += 1);
        Self(unavailable)
    }
}

impl Drop for Stuck<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|unavailable| unavailable.stuck -= 1);
    }
}

// --- Replica --- //

/// The log's ciphertext in a file, so that a restarting machine home reads
/// only what is new. As a cache, it drops whatever doesn't read cleanly,
/// to be read again.
pub struct Replica {
    /// Opened to append.
    file: File,
    /// How long the file is.
    len: u64,
    /// The entries read when it was opened, until taken.
    entries: Vec<(u64, Kept)>,
}

/// What the replica keeps of a record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Kept {
    /// An authentic record's ciphertext.
    Record(Vec<u8>),
    /// The hash of the ciphertext of a record that no writer signed, or
    /// that doesn't open, which a home needs only to tell that the backend
    /// changed it.
    Hash([u8; 32]),
}

impl Replica {
    /// Each entry's header: its sequence number and its length, big-endian.
    const HEADER_LEN: usize = 8 + 4;
    /// Set in an entry's length if it is a hash alone.
    const HASH_ONLY: u32 = 1 << 31;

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
            let end = start + (len & !Self::HASH_ONLY) as usize;
            let Some(body) = data.get(start..end) else {
                break;
            };
            let kept = match len & Self::HASH_ONLY != 0 {
                true => match <[u8; 32]>::try_from(body) {
                    Ok(hash) => Kept::Hash(hash),
                    Err(_) => break,
                },
                false => Kept::Record(body.to_vec()),
            };
            if seq != entries.len() as u64 + 1 {
                break;
            }
            entries.push((seq, kept));
            at = end;
        }
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path)?;
        let len = at as u64;
        file.set_len(len)?;
        Ok(Self { file, len, entries })
    }

    fn take_entries(&mut self) -> Vec<(u64, Kept)> {
        std::mem::take(&mut self.entries)
    }

    /// How long the file would be with `kept`.
    fn len_after(&self, kept: &Kept) -> u64 {
        let body = match kept {
            Kept::Record(data) => data.len(),
            Kept::Hash(hash) => hash.len(),
        };
        self.len + (Self::HEADER_LEN + body) as u64
    }

    fn append(&mut self, seq: u64, kept: &Kept) -> io::Result<()> {
        let (body, flag) = match kept {
            Kept::Record(data) => (data.as_slice(), 0),
            Kept::Hash(hash) => (hash.as_slice(), Self::HASH_ONLY),
        };
        let len = u32::try_from(body.len())
            .ok()
            .filter(|len| len & Self::HASH_ONLY == 0)
            .ok_or_else(|| io::Error::other("Too long to keep"))?;
        let len = (len | flag).to_be_bytes();
        let entry = [&seq.to_be_bytes()[..], &len, body].concat();
        self.file.write_all(&entry)?;
        self.len += entry.len() as u64;
        Ok(())
    }
}

mod helpers {
    use super::*;

    /// What kind of record `body` makes, as its `kind` names it.
    pub(super) fn kind(body: &Body) -> &'static str {
        match body {
            Body::Home(_) => "home",
            Body::Settings(_) => "settings",
            Body::Request { .. } => "request",
            Body::Delete { .. } => "delete",
            Body::Chat { .. } => "chat",
            Body::Node(_) => "node",
            Body::Head { .. } => "head",
            Body::Ack { .. } => "ack",
            Body::Routine { .. } => "routine",
            Body::Prompt(_) => "prompt",
            Body::Connection { .. } => "connection",
            Body::Deposit(_) => "deposit",
            Body::Unknown => "unknown",
        }
    }
}

#[cfg(test)]
mod test {
    use std::fs;

    use super::*;

    /// Its entries, a record's ciphertext or a hash alone, read back as they
    /// were kept, up to the first that doesn't follow or is torn.
    #[test]
    fn the_replica_keeps_what_reads_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replica");
        let mut replica = Replica::open(&path).unwrap();
        assert!(replica.take_entries().is_empty());
        let one = Kept::Record(b"one".to_vec());
        let two = Kept::Hash([2; 32]);
        replica.append(1, &one).unwrap();
        replica.append(2, &two).unwrap();
        drop(replica);

        let mut replica = Replica::open(&path).unwrap();
        let entries = replica.take_entries();
        assert_eq!(entries, [(1, one), (2, two)]);
        // A torn entry, then one out of order, are dropped.
        replica.append(3, &Kept::Record(b"three".to_vec())).unwrap();
        replica.file.write_all(&[0, 0, 0]).unwrap();
        drop(replica);
        let len = fs::metadata(&path).unwrap().len();
        let mut replica = Replica::open(&path).unwrap();
        assert_eq!(replica.take_entries().len(), 3);
        assert_eq!(fs::metadata(&path).unwrap().len(), len - 3);
        replica.append(5, &Kept::Record(b"five".to_vec())).unwrap();
        drop(replica);
        let mut replica = Replica::open(&path).unwrap();
        assert_eq!(replica.take_entries().len(), 3);
    }
}
