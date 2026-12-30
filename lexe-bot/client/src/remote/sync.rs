//! The log: this device's replica of it, kept in step with the server's over
//! the live socket, and this device's outbox, appended once the replica is
//! up to date.
//!
//! The replica is the log's ciphertext. It only grows: a server whose log
//! is shorter than the replica, or differs from it, is refused for good.
//! Only the model reads what a record says, once it checked its signature.
//!
//! The replica is a cache, stamped with its reader's [`REPLICA_VERSION`]. A
//! reader that finds another stamp drops it, and reads the log again from
//! the start, keeping what the server can't give back: the old replica's
//! last entry, which the server must still hold with the same entries
//! before it, and up to which this device's records count as checked. The
//! outbox is kept apart, so it stays.
//!
//! A refusal lasts: the device keeps why, and what made it refuse never
//! enters the replica, so that a restart comes back up refused.
//!
//! The outbox is appended as [`outbox`](super::outbox) keeps it, but for a
//! purge, which goes by itself, as [`purge`] sends it.
//!
//! A `settings` record is whole, and the latest wins, so one made from an
//! old copy puts back what another device changed since. A live sync may
//! hold an old copy: after a sleep its socket is dead, and looks open until
//! [`Ctx::READ_IDLE`] has passed. So the settings this device changed are
//! made into a record only after a read of the log that reached its end:
//! the catch-up as the sync goes live, and after that a read made for them,
//! which the record follows at once. It is then appended as any other.

use std::{collections::BTreeSet, time::Duration};

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::{
    FutureExt, Stream, StreamExt,
    future::{self, Either},
    stream,
};
use lexe_bot_core::{
    api::{
        AppendRequest, AppendResponse, BotErrorKind, LiveEpoch, LiveMessage,
        LiveStart, LogEntry, ReadResponse, SealedRecord,
    },
    log::{REPLICA_VERSION, SignedRecord, erase},
    mark,
    seal::{self, LogKey},
};
use lexe_crypto::ed25519;
use serde::{Deserialize, Serialize};

use crate::{
    account::{Mark, Verdict},
    client::{Account, Effect},
    platform::{Kept, KeptData, Socket, SocketMessage},
    remote::{Ctx, KeptError, Outdated, TaskError},
    update::Update,
    view::{ErrorKind, ErrorView, SyncState},
};

mod purge;

/// What a sync task waits on.
enum Input {
    /// The log entries that had arrived, in order.
    Socket(Vec<SocketMessage>),
    /// The socket closed.
    Closed,
    /// The device stored what changed of the outbox it keeps: records to
    /// append, or settings changed, to write after a read of the log.
    Outbox,
    /// The user acted, as by focus or a request.
    Retry,
    /// The account is no longer unlocked.
    Stop,
}

/// How a connection to the log ended, short of an error.
enum Ended {
    /// The socket closed: connect again, sooner if the connection did any
    /// good.
    Closed {
        useful: bool,
    },
    Stopped,
    /// The server's log doesn't continue the replica.
    Refused(ErrorView),
}

/// Where a read of the log ends.
#[derive(Copy, Clone)]
enum End {
    /// At the log's end, which was here and moves to wherever each page
    /// says it is, as a catch-up reads: the live socket starts there.
    Moving(u64),
    /// At the log's end as the first page says it. What is appended
    /// meanwhile is left, so that a log growing all through a turn can't
    /// hold the read.
    First,
}

/// How a read of the log ended.
enum Read {
    /// Every record up to its end is applied and in the replica.
    ToEnd,
    /// The server gave no more records short of the end it named.
    Short,
    /// The connection ended with it.
    Ended(Ended),
}

/// How far the server's entries took the replica.
enum Took {
    /// To this sequence number.
    Up(u64),
    /// Not on: they show that this device's records aren't as it wrote
    /// them.
    Refused(ErrorView),
}

/// What the device keeps of its replica besides the entries.
#[derive(Copy, Clone, Serialize, Deserialize)]
struct Stamp {
    /// The [`REPLICA_VERSION`] of the reader that laid it out.
    version: u32,
    /// The log's epoch, unknown while the replica is empty until its first
    /// read, unless its first writer named it.
    epoch: Option<u32>,
    /// The last entry of the replica it replaced, if it was rebuilt.
    mark: Option<Mark>,
    /// Whether the replica holds part of a first sync, one that hasn't yet
    /// reached the log's end.
    // compat: A replica stamped before this field counts as whole.
    #[serde(default)]
    first_sync: bool,
}

/// What a sync task keeps across connections.
struct Sync {
    log_key: LogKey,
    account_pk: ed25519::PublicKey,
    /// The `n` after this device's last appended record.
    sent: u64,
    /// The replica's last entry's sequence number, as this task last read
    /// or appended it.
    replica: u64,
}

impl Ctx {
    /// How many records the replica gives at once, when it is read, and
    /// the bytes they may take.
    const REPLICA_PAGE: u32 = 1000;
    const REPLICA_PAGE_BYTES: usize = 16 * 1024 * 1024;
    /// How many log entries the live socket gives at once, and the bytes
    /// they may take.
    const LIVE_BATCH: usize = 256;
    const LIVE_BATCH_BYTES: usize = 16 * 1024 * 1024;
    /// The most records nobody signed that the log may hold, whose hashes
    /// the replica keeps, before it is refused.
    const MAX_UNSIGNED: u64 = match cfg!(test) {
        true => 3,
        false => 10_000,
    };
    /// The longest log entry the server sends: a sealed record, in base64,
    /// in JSON.
    const MAX_ENTRY_LEN: usize = seal::MAX_RECORD_LEN.div_ceil(3) * 4 + 1024;
    /// How many records a read asks for, the most the server gives.
    const READ_PAGE: u32 = 1000;
    /// The longest page of the log the server sends: it stops once the
    /// records take 8 MiB, so the last may pass that by a record, then
    /// base64 and JSON.
    const MAX_READ_RESPONSE: usize =
        (8 * 1024 * 1024 + seal::MAX_RECORD_LEN).div_ceil(3) * 4
            + Self::READ_PAGE as usize * 128;
    /// The least time between two connections to the log that the user's
    /// acts make sooner.
    const RETRY_GAP: Duration = Duration::from_secs(5);
    /// How long to wait for the live log to show a successful append.
    const APPEND_ECHO: Duration = Duration::from_secs(5);
    /// About how long the log's records are worked on before the platform's
    /// other work gets a turn: on the web, a UI on the same thread.
    const SLICE_MS: u64 = 10;
    /// Where the device keeps why the log is refused.
    const REFUSED: &str = "refused";
    /// Where the device keeps the replica's [`Stamp`].
    const REPLICA: &str = "replica";
    /// Why a log is refused that doesn't hold what the device read.
    const SHORTER: &str = "lexe.bot's server has an older copy of your chats \
                           than this device has";
    const DIFFERS: &str = "lexe.bot's server has a different copy of your \
                           chats than this device has";
    /// Why an unlock fails whose old replica won't read whole, as one a
    /// newer build laid out, with the ways out: a newer build reads it, and
    /// a sign-out drops it.
    const UNREADABLE: &str = "This device's copy of your chats can't be \
                              read. Update lexe.bot, or sign out of this \
                              device and sign in again.";

    /// The unlocked account with its replica read, and the outbox the device
    /// kept.
    pub(super) async fn read_replica(
        &self,
        mut account: Box<Account>,
    ) -> Result<Box<Account>, TaskError> {
        let keys = account.keys.clone();
        let (log_key, account_pk) = (&keys.log, keys.account.public_key());
        let stamp = self.stamp_replica(log_key, account_pk).await?;
        if let Some(epoch) = stamp.epoch {
            account.state.model.adopt(epoch);
        }
        if let Err(e) = self.load_outbox(log_key, &mut account.state).await {
            let message =
                format!("This device lost the changes it hadn't sent yet: {e}");
            let error = ErrorView::new(ErrorKind::Other, message);
            account.state.once.push(Update::Error { error });
        }

        // This device's records are checked against the outbox as when
        // they were fresh; anything else was checked then.
        let mut after = 0;
        let mut refused = None;
        while refused.is_none() {
            let page = self.platform.load_log(
                after,
                Self::REPLICA_PAGE,
                Self::REPLICA_PAGE_BYTES,
            );
            let page = page.await?;
            let Some(last) = page.last() else {
                break;
            };
            after = last.seq;
            let mut entries = page.into_iter();
            self.in_slices(|| {
                self.slice(&mut entries, |entry| {
                    let state = &mut account.state;
                    if refused.is_some() {
                        return;
                    }
                    state.replica_bytes += entry.data.size() as u64;
                    let sealed = match entry.data {
                        KeptData::Signed(sealed) => sealed,
                        KeptData::Unsigned { hash, dropped } => {
                            state.chain_on(entry.seq, &hash);
                            return state.apply_unsigned(entry.seq, dropped);
                        }
                        KeptData::Uncounted { hash } => {
                            state.chain_on(entry.seq, &hash);
                            return state.apply_uncounted(entry.seq);
                        }
                    };
                    let signed = log_key.open_record(&sealed).ok();
                    let (hash, husk) = helpers::hashed(
                        account_pk,
                        entry.seq,
                        &sealed,
                        signed.as_ref(),
                    );
                    if husk {
                        state.husks.insert(entry.seq);
                    }
                    match state.apply(entry.seq, signed, Some(hash), false) {
                        Ok(_) => state.chain_on(entry.seq, &hash),
                        Err(e) => refused = Some(helpers::refused(&e.message)),
                    }
                })
            })
            .await;
        }
        if let Some(error) = refused {
            let kept = KeptError::of(&error);
            self.keep_json(Self::REFUSED, Some(&kept)).await?;
        }
        // What a first sync kept may hold a chat that the log deletes further
        // on, so the sync goes on across restarts until it reaches the log's
        // end.
        let first_sync = after == 0 || stamp.first_sync;
        if first_sync && !stamp.first_sync {
            let stamp = Stamp {
                first_sync,
                ..stamp
            };
            self.keep_json(Self::REPLICA, Some(&stamp)).await?;
        }
        account.state.first_sync = first_sync;
        account.state.mark = stamp.mark.filter(|mark| mark.seq > after);
        account.state.settle_let_go(after);
        Ok(account)
    }

    /// Drops the replica if a reader of another [`REPLICA_VERSION`] laid it
    /// out, so that the log is read again from the start, unless the log is
    /// refused. The replica's stamp, with the mark a rebuilt replica must
    /// reach; an error if the replica to drop won't read whole.
    async fn stamp_replica(
        &self,
        log_key: &LogKey,
        account_pk: &ed25519::PublicKey,
    ) -> Result<Stamp, TaskError> {
        // compat: Replicas from before stamps are version 1's.
        let stamp = self.load_json::<Stamp>(Self::REPLICA).await?;
        let mut stamp = stamp.unwrap_or(Stamp {
            version: 1,
            epoch: None,
            mark: None,
            first_sync: false,
        });
        if stamp.version == REPLICA_VERSION {
            // compat: Those from before epochs are of epoch 0, unless they
            // hold nothing.
            if stamp.epoch.is_none() {
                let last = self.platform.last_log().await?;
                let holds = stamp.mark.is_some() || last.is_some();
                stamp.epoch = holds.then_some(0);
            }
            return Ok(stamp);
        }

        // compat: Of epoch 0, as above, if it held anything.
        let held =
            stamp.mark.is_some() || self.platform.last_log().await?.is_some();
        let epoch = stamp.epoch.or(held.then_some(0));
        // A refused replica stays, with the mark of the one it replaced, if
        // it was rebuilt: it is never the source of a chain.
        if self.platform.load(Self::REFUSED.into()).await?.is_some() {
            return Ok(Stamp { epoch, ..stamp });
        }

        // The mark, with the chain through it, is kept before the replica
        // goes, so that a rebuild cut short keeps it. A rebuild starts only
        // with that chain: a replica that won't read whole fails the unlock,
        // and the next one tries again.
        let last = self.replica_mark(log_key, account_pk).await;
        let last = last.map_err(|e| {
            tracing::error!("Reading the replica to drop failed: {e}");
            TaskError::other(Self::UNREADABLE)
        })?;
        let kept = Stamp {
            version: stamp.version,
            epoch,
            mark: stamp.mark.into_iter().chain(last).max_by_key(|m| m.seq),
            first_sync: false,
        };
        self.keep_json(Self::REPLICA, Some(&kept)).await?;
        self.write(|p| p.clear_log()).await?;
        let stamp = Stamp {
            version: REPLICA_VERSION,
            ..kept
        };
        self.keep_json(Self::REPLICA, Some(&stamp)).await?;
        Ok(stamp)
    }

    /// The replica's last entry, with the chained hash through it, as a
    /// rebuild must reach it again: `None` if the replica is empty, and an
    /// error if it won't read whole.
    async fn replica_mark(
        &self,
        log_key: &LogKey,
        account_pk: &ed25519::PublicKey,
    ) -> Result<Option<Mark>, TaskError> {
        let mut chain = mark::Mark {
            seq: 0,
            hash: mark::Mark::START,
        };
        let mut last = None;
        loop {
            let page = self.platform.load_log(
                chain.seq,
                Self::REPLICA_PAGE,
                Self::REPLICA_PAGE_BYTES,
            );
            let page = page.await?;
            if page.is_empty() {
                let chain = Some(chain.hash);
                return Ok(last.map(|last| Mark { chain, ..last }));
            }
            for kept in &page {
                if kept.seq != chain.seq + 1 {
                    return Err(TaskError::other(
                        "This device's copy of your chats is missing a part",
                    ));
                }
                let entry = helpers::mark(log_key, account_pk, kept);
                chain.hash = mark::Mark::chain(&chain.hash, &entry.hash);
                chain.seq = kept.seq;
                last = Some(entry);
            }
            self.platform.yield_now().await;
        }
    }

    /// Makes this device the first writer of `account`'s log, which names
    /// its `epoch` without reading it, as a sign-up does.
    pub(super) async fn first_writer(
        &self,
        account: &mut Account,
        epoch: u32,
    ) -> Result<(), TaskError> {
        self.keep_epoch(epoch, false).await?;
        account.state.model.adopt(epoch);
        Ok(())
    }

    /// Keeps `epoch` as the empty replica's, before it takes any entry, and
    /// whether a first sync fills it.
    async fn keep_epoch(
        &self,
        epoch: u32,
        first_sync: bool,
    ) -> Result<(), TaskError> {
        let stamp = Stamp {
            version: REPLICA_VERSION,
            epoch: Some(epoch),
            mark: None,
            first_sync,
        };
        self.keep_json(Self::REPLICA, Some(&stamp)).await
    }

    /// Unmarks the replica as a first sync's, once the sync has reached the
    /// log's end, so that the next unlock lists every chat at once.
    async fn end_first_sync(&self) -> Result<(), TaskError> {
        let Some(stamp) = self.load_json::<Stamp>(Self::REPLICA).await? else {
            return Ok(());
        };
        let stamp = Stamp {
            first_sync: false,
            ..stamp
        };
        self.keep_json(Self::REPLICA, Some(&stamp)).await
    }

    /// Keeps the replica in step with the server's log, and appends the
    /// outbox, while the account is unlocked. `kept` says when what the
    /// device keeps of the outbox changed, and `retries` when the user
    /// acted.
    pub(super) async fn sync(
        &self,
        kept: UnboundedReceiver<()>,
        retries: UnboundedReceiver<()>,
    ) {
        let keys = self.with_keys(|keys| {
            (keys.agent.derive_log_key(), *keys.account.public_key())
        });
        let Ok((log_key, account_pk)) = keys else {
            return;
        };
        match self.load_json::<KeptError>(Self::REFUSED).await {
            Ok(None) => (),
            Ok(Some(kept)) =>
                return self.set_sync(SyncState::Refused { error: kept.view() }),
            Err(e) => return self.error(e),
        }
        let mut sync = Sync {
            log_key,
            account_pk,
            sent: 0,
            replica: 0,
        };
        let kept = kept
            .map(|()| Input::Outbox)
            .chain(stream::once(async { Input::Stop }));
        let inputs = stream::select(kept, retries.map(|()| Input::Retry));
        let mut inputs = Box::pin(inputs);

        let mut backoff = Duration::from_secs(1);
        let mut rejoin = false;
        // Whether the last try ended as lexe.bot refused a request's token.
        let mut token_refused = false;
        // When, in unix milliseconds, a wait may next end for the user.
        let mut retry_at = 0;
        while self.check_current().is_ok() {
            let connected = self.connect_log(&mut sync, &mut inputs, rejoin);
            rejoin = true;
            match connected.await {
                Ok(Ended::Stopped) | Err(TaskError::Stopped) => return,
                Ok(Ended::Refused(error)) => {
                    if self.check_current().is_err() {
                        return;
                    }
                    let kept = KeptError::of(&error);
                    if let Err(e) =
                        self.keep_json(Self::REFUSED, Some(&kept)).await
                    {
                        self.error(e);
                    }
                    return self.set_sync(SyncState::Refused { error });
                }
                Ok(Ended::Closed { useful: true }) =>
                    backoff = Duration::from_secs(1),
                Ok(Ended::Closed { useful: false }) => (),
                // The request dropped its token, if the device still held it,
                // so the next try, at once, takes the next, whose mint tells
                // whether this device must sign out. A second refusal in a
                // row waits, as any error.
                Err(e)
                    if e.bot_kind() == Some(BotErrorKind::Unauthorized)
                        && !token_refused =>
                {
                    token_refused = true;
                    continue;
                }
                Err(e) => {
                    let error = e.retrying_view();
                    self.set_sync(SyncState::Offline { error });
                }
            }
            token_refused = false;

            // Wait to connect again: what this device writes meanwhile is
            // kept, and sent then. An act of the user's ends the wait sooner,
            // though no sooner than RETRY_GAP after the last wait one ended.
            let millis = |duration: Duration| duration.as_millis() as u64;
            let mut until =
                self.platform.now_ms() + millis(Self::jittered(backoff));
            loop {
                let now = self.platform.now_ms();
                let left = until.saturating_sub(now);
                if left == 0 {
                    break;
                }
                let sleep = self.platform.sleep(Duration::from_millis(left));
                match future::select(sleep, inputs.next()).await {
                    Either::Left(((), _)) => break,
                    Either::Right((Some(Input::Outbox), _)) => (),
                    Either::Right((Some(Input::Retry), _)) => {
                        let at = retry_at.max(now);
                        if at < until {
                            until = at;
                            retry_at = at + millis(Self::RETRY_GAP);
                        }
                    }
                    Either::Right(_) => return,
                }
            }
            backoff = (backoff * 2).min(Self::MAX_BACKOFF);
        }
    }

    /// Has the sync, if it waits to connect again, connect sooner, as the
    /// user acted.
    pub(super) fn retry_sync(&self) {
        if let Some(retries) = &self.lock().sync_retries {
            let _ = retries.unbounded_send(());
        }
    }

    /// One connection to the server's log, until its socket closes: a
    /// `rejoin` if not the sync's first. A sync offline stays so, with its
    /// words, until a connection goes live.
    async fn connect_log(
        &self,
        sync: &mut Sync,
        inputs: &mut (impl Stream<Item = Input> + Unpin),
        rejoin: bool,
    ) -> Result<Ended, TaskError> {
        self.update_account(|account| {
            if !matches!(account.state.sync, SyncState::Offline { .. }) {
                account.state.set_sync(SyncState::Connecting);
            }
        });
        let token = self.token().await?;

        if let Some(error) = self.too_unsigned().or_else(|| self.too_big(0)) {
            return Ok(Ended::Refused(error));
        }

        // The server's log must hold the replica's last entry, unchanged, or
        // while the replica is rebuilt, the last of the one it replaced.
        let last = self.platform.last_log().await?;
        sync.replica = last.as_ref().map_or(0, |last| last.seq);
        let (model, mark) = self.read_account(|account| {
            (account.state.model.seq(), account.state.mark)
        })?;
        let anchor = mark.or_else(|| {
            let last = last.as_ref()?;
            Some(helpers::mark(&sync.log_key, &sync.account_pk, last))
        });

        // A task of a client before this one on the device may have appended
        // to the replica after the model read it, and an append that failed
        // leaves the replica behind the model. So read on from where both
        // reach.
        let mut seq = model.min(sync.replica);
        let after = anchor.map_or(0, |anchor| anchor.seq.saturating_sub(1));
        let path = format!("/log/read?after={after}&limit=1");
        let read = self
            .bot
            .get_at_most::<ReadResponse>(
                &path,
                Some(&token),
                Self::MAX_ENTRY_LEN,
            )
            .await
            .inspect_err(|e| self.forget_refused(&token, e))?;
        if self.reset(read.epoch).await? {
            return Ok(Ended::Stopped);
        }
        self.note_erases(read.erases, read.erases_entries);
        if let Some(anchor) = anchor {
            if read.latest < anchor.seq {
                return Ok(Ended::Refused(helpers::refused(Self::SHORTER)));
            }
            let first = read.records.first();
            let (log_key, pk) = (&sync.log_key, &sync.account_pk);
            let matches = |entry: &LogEntry| {
                helpers::matches(log_key, pk, &anchor, entry)
            };
            if !first.is_some_and(matches) {
                return Ok(Ended::Refused(helpers::refused(Self::DIFFERS)));
            }
        }

        // Caught up to the log's end, wherever it moves meanwhile; the live
        // socket then has only what is appended.
        let from = seq;
        let end = End::Moving(read.latest);
        if let Read::Ended(ended) = self.read_on(sync, &mut seq, end).await? {
            return Ok(ended);
        }
        let mut useful = seq > from;

        let url = format!("{}/v1/log/live", self.ws_base());
        let connected =
            self.platform
                .connect(url, Self::MAX_ENTRY_LEN, Self::READ_IDLE);
        let Socket { tx, rx } =
            connected.await.map_err(|e| self.bot.unreachable(e))?;
        let token = self.token().await?;
        let start = LiveStart {
            token,
            after: seq,
            client: Some(self.config.software.clone()),
        };
        let start = serde_json::to_string(&start).expect("Serializes");
        let _ = tx.unbounded_send(SocketMessage::Text(start));

        let socket = helpers::batches(rx)
            .map(Input::Socket)
            .chain(stream::once(async { Input::Closed }));
        let mut inputs = stream::select(Box::pin(socket), inputs);
        // The server says the log's epoch first, once it takes the socket.
        let mut epoch_said = false;
        let mut echo_by = None;
        let mut erasing = purge::Erasing::new();
        loop {
            if let Some(ended) = self.fetch_husks(sync).await? {
                return Ok(ended);
            }
            if let Some(ended) = self.send_purge(sync, &mut erasing).await? {
                return Ok(ended);
            }
            // The settings changed are written straight after a read of
            // the log made for them: the socket may have died unseen, as
            // after a sleep, and the copy be an old one. As the sync goes
            // live, its catch-up stands for that read (`go_live`).
            if epoch_said && self.settings_to_write()? {
                let from = seq;
                match self.read_on(sync, &mut seq, End::First).await? {
                    Read::Ended(ended) => return Ok(ended),
                    Read::ToEnd => self.write_settings(),
                    Read::Short => (),
                }
                if seq > from {
                    useful = true;
                    self.arm_purge(&mut erasing);
                }
            }
            let before = sync.sent;
            match self.send_outbox(sync).await {
                Err(TaskError::Api(e))
                    if e.bot_kind() == Some(BotErrorKind::WrongEpoch) =>
                    return Ok(Ended::Stopped),
                sent => sent?,
            }
            // After sleep even a dead socket can have a keepalive queued.
            // Wait for the append itself, once per successful send.
            if sync.sent != before && echo_by.is_none() {
                let wait = Self::APPEND_ECHO.as_millis() as u64;
                echo_by = Some(self.platform.now_ms() + wait);
            }
            let next = erasing.plan_at.into_iter().chain(echo_by).min();
            let input = match next {
                Some(at) => {
                    let left = at.saturating_sub(self.platform.now_ms());
                    let quiet =
                        self.platform.sleep(Duration::from_millis(left));
                    match future::select(inputs.next(), quiet).await {
                        Either::Left((input, _)) => input,
                        Either::Right(((), _)) => {
                            if echo_by == Some(at) {
                                return Ok(Ended::Closed { useful });
                            }
                            erasing.plan_at = None;
                            match self.plan_purge(sync, &mut erasing).await? {
                                Some(ended) => return Ok(ended),
                                None => continue,
                            }
                        }
                    }
                }
                None => inputs.next().await,
            };
            match input {
                Some(Input::Socket(messages)) => {
                    // A refusal that stops the client stops this too, a 401
                    // closes it, and any other fails it, as a refused read
                    // does.
                    let refusal = messages
                        .iter()
                        .find_map(|message| self.bot.close_refusal(message));
                    if let Some(e) = refusal {
                        return match e.bot_kind() {
                            Some(
                                BotErrorKind::AccountDeleted
                                | BotErrorKind::AccountReset
                                | BotErrorKind::UpdateRequired,
                            ) => Ok(Ended::Stopped),
                            // It asks the socket to authenticate again, as a
                            // password change does: only a refused request
                            // says that the token ended.
                            Some(BotErrorKind::Unauthorized) =>
                                Ok(Ended::Closed { useful }),
                            _ => Err(e.into()),
                        };
                    }
                    useful = true;
                    let mut entries = Vec::new();
                    for message in helpers::live_messages(&messages)? {
                        match message {
                            LiveMessage::Epoch(LiveEpoch {
                                epoch: said,
                                erases,
                                erases_entries,
                            }) => {
                                if self.reset(said).await? {
                                    return Ok(Ended::Stopped);
                                }
                                self.note_erases(erases, erases_entries);
                                if !epoch_said {
                                    self.go_live(rejoin).await;
                                    self.arm_purge(&mut erasing);
                                }
                                epoch_said = true;
                            }
                            LiveMessage::Entry(entry) if epoch_said =>
                                entries.push(entry),
                            LiveMessage::Entry(_) =>
                                return Err(TaskError::other(
                                    "lexe.bot's server sent a change out of \
                                     order",
                                )),
                            LiveMessage::Keepalive | LiveMessage::Unknown => (),
                        }
                    }
                    let changed = !entries.is_empty();
                    // A read for the settings took those up to `seq` first,
                    // as it does all through a turn. They still say that
                    // the socket lives.
                    entries.retain(|entry| entry.seq > seq);
                    let took = self.take_entries(sync, seq, seq, entries);
                    match took.await? {
                        Took::Up(up) => seq = up,
                        Took::Refused(error) =>
                            return Ok(Ended::Refused(error)),
                    }
                    if changed {
                        let echoed = |account: &Account| {
                            let first = account.state.outbox.first();
                            first.is_none_or(|mine| mine.record.n >= sync.sent)
                        };
                        if echo_by.is_some() && self.read_account(echoed)? {
                            echo_by = None;
                        }
                        self.arm_purge(&mut erasing);
                    }
                }
                Some(Input::Outbox | Input::Retry) => (),
                Some(Input::Closed) => return Ok(Ended::Closed { useful }),
                Some(Input::Stop) | None => return Ok(Ended::Stopped),
            }
        }
    }

    /// Shows the sync live, as the server took its socket, writes the
    /// settings changed while it wasn't, for which the catch-up is the read
    /// of the log, and reads what the account and its homes are now.
    async fn go_live(&self, rejoin: bool) {
        let first_sync = self.read_account(|account| account.state.first_sync);
        self.set_sync(SyncState::Live);
        self.write_settings();
        // The catch-up appended all it read, so the replica reaches the log's
        // end.
        if first_sync.unwrap_or(false)
            && let Err(e) = self.end_first_sync().await
        {
            self.error(e);
        }
        self.refresh_credit();
        // A home that the log names only now, as after a sign-in, is acted on
        // at once, not at the next read of the homes.
        if rejoin {
            let ctx = self.clone();
            self.spawn_task(Box::pin(async move { ctx.rejoined().await }));
        } else if let Err(e) = self.show_homes().await {
            self.error(e);
        }
    }

    /// Reads the log on from `seq` to `end`, a page at a time, at the pace
    /// the device takes them, and moves `seq` as far as it took them.
    async fn read_on(
        &self,
        sync: &mut Sync,
        seq: &mut u64,
        end: End,
    ) -> Result<Read, TaskError> {
        // The log's end, once known.
        let mut latest = match end {
            End::Moving(latest) => Some(latest),
            End::First => None,
        };
        while latest.is_none_or(|latest| *seq < latest) {
            let path =
                format!("/log/read?after={seq}&limit={}", Self::READ_PAGE);
            let token = self.token().await?;
            let page = self.bot.get_at_most::<ReadResponse>(
                &path,
                Some(&token),
                Self::MAX_READ_RESPONSE,
            );
            let page =
                page.await.inspect_err(|e| self.forget_refused(&token, e))?;
            if self.reset(page.epoch).await? {
                return Ok(Read::Ended(Ended::Stopped));
            }
            self.note_erases(page.erases, page.erases_entries);
            let to = match (end, latest) {
                (End::First, Some(first)) => first,
                (_, known) => page.latest.max(known.unwrap_or(0)),
            };
            latest = Some(to);
            if page.records.is_empty() {
                break;
            }
            match self.take_entries(sync, *seq, to, page.records).await? {
                Took::Up(up) => *seq = up,
                Took::Refused(error) =>
                    return Ok(Read::Ended(Ended::Refused(error))),
            }
        }
        Ok(match latest {
            Some(latest) if *seq < latest => Read::Short,
            _ => Read::ToEnd,
        })
    }

    /// Whether this device keeps settings that it changed and can write
    /// them now
    /// ([`AccountState::settings_to_write`](crate::account::AccountState::settings_to_write)).
    /// Only then is the log read for them: a read made while the write
    /// can't follow would be made again at each turn of the loop.
    fn settings_to_write(&self) -> Result<bool, TaskError> {
        self.read_account(|account| account.state.settings_to_write())
    }

    /// Applies the server's entries after `seq`, then adds them to the
    /// replica as the model judged them, and says how far that took it. The
    /// replica is up to date once it reaches `latest`. One that makes the
    /// log refused stays out of the replica, with what follows it.
    async fn take_entries(
        &self,
        sync: &mut Sync,
        mut seq: u64,
        latest: u64,
        entries: Vec<LogEntry>,
    ) -> Result<Took, TaskError> {
        for entry in &entries {
            if entry.seq != seq + 1 {
                return Err(TaskError::other(
                    "lexe.bot's server sent your chats out of order",
                ));
            }
            seq = entry.seq;
        }
        // At most this, as the replica keeps some of them as hashes.
        let bytes = entries.iter().map(|entry| entry.data.0.len() as u64);
        if let Some(error) = self.too_big(bytes.sum()) {
            return Ok(Took::Refused(error));
        }
        // A rebuild reads the old replica's last entry again, which the
        // server must not have changed since it was checked.
        let mark = self.read_account(|account| account.state.mark)?;
        let changed = |entry: &LogEntry| {
            mark.is_some_and(|mark| {
                let (log_key, pk) = (&sync.log_key, &sync.account_pk);
                entry.seq == mark.seq
                    && !helpers::matches(log_key, pk, &mark, entry)
            })
        };
        if entries.iter().any(changed) {
            return Ok(Took::Refused(helpers::refused(Self::DIFFERS)));
        }

        // Opened, applied, then kept, a slice at a time.
        let mut opened = Vec::with_capacity(entries.len());
        let mut sealed = entries.iter();
        self.in_slices(|| {
            self.slice(&mut sealed, |entry| {
                let sealed = &entry.data.0;
                let signed = sync.log_key.open_record(sealed).ok();
                let (hash, husk) = helpers::hashed(
                    &sync.account_pk,
                    entry.seq,
                    sealed,
                    signed.as_ref(),
                );
                opened.push((entry.seq, signed, hash, husk));
            })
        })
        .await;
        let mut opened = opened.into_iter();
        let mut verdicts = Vec::with_capacity(entries.len());
        let mut refused = None;
        let mut turn_ended = false;
        let mut went_live = Vec::new();
        let mut first_ended = false;
        let mut heard = BTreeSet::new();
        self.in_slices(|| {
            let more = self.update_account(|account| {
                let more =
                    self.slice(&mut opened, |(seq, signed, hash, husk)| {
                        if refused.is_some() {
                            return;
                        }
                        let state = &mut account.state;
                        // One the model judged, read again as an append that
                        // failed left it out of the replica, must be the
                        // same, and is kept as it was judged.
                        if seq <= state.model.seq() {
                            match state.unstored.get(&seq) {
                                Some(&(verdict, judged)) if judged == hash =>
                                    verdicts.push((verdict, hash)),
                                _ =>
                                    refused =
                                        Some(helpers::refused(Self::DIFFERS)),
                            }
                            return;
                        }
                        // Up to the mark, as from the replica, this device's
                        // records were checked when they were fresh.
                        let fresh =
                            state.mark.is_none_or(|mark| seq > mark.seq);
                        if state.rebuilt_differs(seq, &hash) {
                            refused = Some(helpers::refused(Self::DIFFERS));
                            return;
                        }
                        if husk {
                            state.husks.insert(seq);
                        }
                        match state.apply(seq, signed, Some(hash), fresh) {
                            Ok(verdict) => {
                                state.chain_on(seq, &hash);
                                verdicts.push((verdict, hash));
                            }
                            Err(error) => {
                                let message = &error.message;
                                refused = Some(helpers::refused(message));
                            }
                        }
                    });
                turn_ended |= std::mem::take(&mut account.state.turn_ended);
                heard.append(&mut account.state.homes_heard);
                if !more && seq >= latest && refused.is_none() {
                    first_ended = account.state.first_sync;
                    went_live = account.state.set_sync(SyncState::Live);
                }
                more
            });
            more == Some(true)
        })
        .await;
        if turn_ended && let Some(turns) = &mut self.lock().turns {
            // A pending wake already covers this batch.
            let _ = turns.try_send(());
        }
        self.run_effects(went_live);
        // A home that wrote is up, so its session, if it waits to try again,
        // tries at once.
        for home in heard {
            self.retry_session(home);
        }

        let first = entries.first().map_or(0, |entry| entry.seq);
        let judged = verdicts.iter().copied();
        let kept = entries.into_iter().zip(judged).map(|(entry, verdict)| {
            let data = match verdict {
                (Verdict::Signed, _) => KeptData::Signed(entry.data.0),
                (Verdict::Uncounted, hash) => KeptData::Uncounted { hash },
                (verdict, hash) => KeptData::Unsigned {
                    hash,
                    dropped: verdict == Verdict::Dropped,
                },
            };
            Kept {
                seq: entry.seq,
                at: entry.at,
                data,
            }
        });
        let kept = kept.collect::<Vec<_>>();
        let bytes =
            kept.iter().map(|kept| kept.data.size() as u64).sum::<u64>();
        // Those the replica holds already, as a client before this one
        // appended them, count but aren't appended again.
        let unkept = kept
            .into_iter()
            .skip_while(|kept| kept.seq <= sync.replica)
            .collect::<Vec<_>>();
        let replica = unkept.last().map_or(sync.replica, |kept| kept.seq);
        if let Err(e) = self.write(|p| p.append_log(unkept)).await {
            // How the model judged them stays, for a read of them again.
            self.update_account(|account| {
                let judged = (first..).zip(verdicts);
                let unstored = judged.filter(|(seq, _)| *seq > sync.replica);
                account.state.unstored.extend(unstored);
            });
            return Err(e);
        }
        sync.replica = replica;
        if first_ended {
            self.end_first_sync().await?;
        }
        self.update_account(|account| {
            let state = &mut account.state;
            state.replica_bytes += bytes;
            state.settle_let_go(replica);
            state.unstored.retain(|&seq, _| seq > replica);
            // The old replica's mark goes once the replica holds past it.
            if state.mark.is_some_and(|mark| replica >= mark.seq) {
                state.mark = None;
            }
        });
        self.send_seen();
        // The log may have taken records of the outbox, which the device then
        // keeps no more.
        self.outbox_changed();
        if let Some(error) = refused {
            return Ok(Took::Refused(error));
        }
        if let Some(error) = self.too_unsigned() {
            return Ok(Took::Refused(error));
        }
        Ok(Took::Up(seq))
    }

    /// Why the log is refused, if it holds more records that nobody signed
    /// than [`Self::MAX_UNSIGNED`].
    fn too_unsigned(&self) -> Option<ErrorView> {
        let unsigned = self.read_account(|account| account.state.unsigned);
        let unsigned = unsigned.ok()?;
        (unsigned > Self::MAX_UNSIGNED).then(|| {
            let error = format!(
                "lexe.bot's server has {unsigned} changes to your chats \
                     that your account didn't sign"
            );
            helpers::refused(&error)
        })
    }

    /// Why the log is refused, if the replica would take more than
    /// [`Config::max_replica_bytes`](crate::config::Config::max_replica_bytes)
    /// with `more`.
    fn too_big(&self, more: u64) -> Option<ErrorView> {
        let bytes = self.read_account(|account| account.state.replica_bytes);
        let max = self.config.max_replica_bytes;
        (bytes.ok()?.saturating_add(more) > max).then(|| {
            let error = format!(
                "Your chats would take more than {max} bytes on this \
                     device"
            );
            helpers::refused(&error)
        })
    }

    /// Runs `slice` until it says there is no more, the platform's other work
    /// first each time: what woke the caller may have taken a while itself,
    /// such as reading a page of the replica.
    async fn in_slices(&self, mut slice: impl FnMut() -> bool) {
        loop {
            self.platform.yield_now().await;
            if !slice() {
                return;
            }
        }
    }

    /// Runs `each` on the next of `items` until a slice's time is up, and
    /// says whether any are left.
    fn slice<I: ExactSizeIterator>(
        &self,
        items: &mut I,
        mut each: impl FnMut(I::Item),
    ) -> bool {
        let end = self.platform.now_ms() + Self::SLICE_MS;
        for item in items.by_ref() {
            each(item);
            if self.platform.now_ms() >= end {
                break;
            }
        }
        items.len() > 0
    }

    /// Appends the outbox's kept records that weren't, as many at once as
    /// an append takes.
    async fn send_outbox(&self, sync: &mut Sync) -> Result<(), TaskError> {
        loop {
            let (epoch, records, next) = self.read_account(|account| {
                let outbox = account.state.outbox.iter();
                let kept = outbox.take_while(|mine| mine.kept);
                let unsent = kept.filter(|mine| mine.record.n >= sync.sent);
                // A purge goes by itself, as `send_purge` sends it.
                let unsent = unsent.take_while(|mine| !mine.purges());
                let mut records = Vec::new();
                let mut len = 0;
                let mut next = sync.sent;
                for mine in unsent.take(AppendRequest::MAX_RECORDS) {
                    len += mine.sealed.len();
                    if len > seal::MAX_APPEND_LEN {
                        break;
                    }
                    records.push(SealedRecord(mine.sealed.clone()));
                    next = mine.record.n + 1;
                }
                (account.state.model.epoch(), records, next)
            })?;
            // The first read names the epoch, before anything is sent.
            let Some(epoch) = epoch else {
                return Ok(());
            };
            if records.is_empty() {
                return Ok(());
            }

            // A retry of an append that landed repeats its records, which
            // the model rejects as replays.
            let token = self.token().await?;
            let request = AppendRequest { epoch, records };
            self.bot
                .post::<_, AppendResponse>(
                    "/log/append",
                    &request,
                    Some(&token),
                )
                .await
                .inspect_err(|e| self.forget_refused(&token, e))?;
            sync.sent = next;
        }
    }

    /// Keeps whether lexe.bot erases deletes, for the account's view, and
    /// whether it also erases a memory's entries, as the server said.
    fn note_erases(&self, erases: bool, erases_entries: bool) {
        let was = self.read_account(|account| {
            (account.state.erases, account.state.erases_entries)
        });
        if was.is_ok_and(|was| was != (erases, erases_entries)) {
            self.update_account(|account| {
                account.state.erases = erases;
                account.state.erases_entries = erases_entries;
            });
        }
    }

    fn set_sync(&self, sync: SyncState) {
        let effects =
            self.update_account(|account| account.state.set_sync(sync));
        self.run_effects(effects.unwrap_or_default());
    }

    /// Writes the `settings` record that holds the settings changed while
    /// the copy of the log was behind, now that it is up to date
    /// ([`AccountState::write_settings`](crate::account::AccountState::write_settings)).
    fn write_settings(&self) {
        let now = self.platform.now_ms();
        let written = self.update_account(|account| {
            account.state.write_settings(now, &account.keys)
        });
        match written {
            Some(Ok(effects)) => self.run_effects(effects),
            Some(Err(error)) => self.error(TaskError::Other(error)),
            None => (),
        }
    }

    /// Runs `effects`, as the client runs an intent's.
    pub(super) fn run_effects(&self, effects: Vec<Effect>) {
        if let Some(client) = self.client.upgrade() {
            client.run(effects);
        }
    }

    /// Whether the server's log is of another epoch than the replica's, as
    /// it `said`: a later release reset the account's data, which only an
    /// update can follow. Then the client stops, as one too old, reading and
    /// writing nothing more and keeping its replica. An empty replica, whose
    /// epoch is unknown, takes the one said.
    async fn reset(&self, said: u32) -> Result<bool, TaskError> {
        let (epoch, first_sync) = self.read_account(|account| {
            (account.state.model.epoch(), account.state.first_sync)
        })?;
        let Some(epoch) = epoch else {
            self.keep_epoch(said, first_sync).await?;
            self.update_account(|account| account.state.model.adopt(said))
                .ok_or(TaskError::Stopped)?;
            return Ok(false);
        };
        if said == epoch {
            return Ok(false);
        }
        tracing::error!("The log's epoch is {said}, not {epoch}");
        Outdated(self.shared.clone()).tell(Outdated::RESET);
        Ok(true)
    }
}

mod helpers {
    use super::*;

    /// The hash a reader keeps of `sealed`, the log's entry at `seq`
    /// ([`erase::entry_hash`]).
    pub(super) fn hash(
        log_key: &LogKey,
        account_pk: &ed25519::PublicKey,
        seq: u64,
        sealed: &[u8],
    ) -> [u8; 32] {
        let signed = log_key.open_record(sealed).ok();
        erase::entry_hash(account_pk, seq, sealed, signed.as_ref())
    }

    /// The hash a reader keeps of `sealed`, the log's entry at `seq`, which
    /// opened as `opened` ([`erase::entry_hash`]), and whether it is a husk
    /// that holds there.
    pub(super) fn hashed(
        account_pk: &ed25519::PublicKey,
        seq: u64,
        sealed: &[u8],
        opened: Option<&SignedRecord>,
    ) -> ([u8; 32], bool) {
        match opened.and_then(|signed| signed.husk_hash(account_pk, seq)) {
            Some(hash) => (hash, true),
            None => (erase::entry_hash(account_pk, seq, sealed, None), false),
        }
    }

    /// The replica's entry `kept`, as a reader checks it.
    pub(super) fn mark(
        log_key: &LogKey,
        account_pk: &ed25519::PublicKey,
        kept: &Kept,
    ) -> Mark {
        let hash = match &kept.data {
            KeptData::Signed(sealed) =>
                self::hash(log_key, account_pk, kept.seq, sealed),
            KeptData::Unsigned { hash, .. } | KeptData::Uncounted { hash } =>
                *hash,
        };
        Mark {
            seq: kept.seq,
            at: kept.at,
            hash,
            chain: None,
        }
    }

    /// Whether the server's `entry` is the one `mark` notes.
    pub(super) fn matches(
        log_key: &LogKey,
        account_pk: &ed25519::PublicKey,
        mark: &Mark,
        entry: &LogEntry,
    ) -> bool {
        mark.seq == entry.seq
            && mark.at == entry.at
            && mark.hash
                == self::hash(log_key, account_pk, entry.seq, &entry.data.0)
    }

    /// The live socket's `messages`, read, but for its closes.
    pub(super) fn live_messages(
        messages: &[SocketMessage],
    ) -> Result<Vec<LiveMessage>, TaskError> {
        let json = messages.iter().filter_map(|message| match message {
            SocketMessage::Text(text) => Some(text.as_bytes()),
            SocketMessage::Binary(bytes) => Some(bytes.as_slice()),
            SocketMessage::Close { .. } => None,
        });
        json.map(|json| {
            LiveMessage::read(json).map_err(|e| {
                let message =
                    format!("lexe.bot's server sent a damaged change: {e}");
                TaskError::other(&message)
            })
        })
        .collect()
    }

    /// The live socket's messages, as many as had arrived, and no more than
    /// take [`Ctx::LIVE_BATCH_BYTES`] past the first.
    pub(super) fn batches(
        rx: impl Stream<Item = SocketMessage> + Unpin,
    ) -> impl Stream<Item = Vec<SocketMessage>> {
        stream::unfold(rx, async |mut rx| {
            let first = rx.next().await?;
            let len = |message: &SocketMessage| match message {
                SocketMessage::Text(text) => text.len(),
                SocketMessage::Binary(bytes) => bytes.len(),
                SocketMessage::Close { .. } => 0,
            };
            let mut bytes = len(&first);
            let mut batch = vec![first];
            while batch.len() < Ctx::LIVE_BATCH && bytes < Ctx::LIVE_BATCH_BYTES
            {
                let Some(Some(message)) = rx.next().now_or_never() else {
                    break;
                };
                bytes += len(&message);
                batch.push(message);
            }
            Some((batch, rx))
        })
    }

    pub(super) fn refused(message: &str) -> ErrorView {
        let message = format!("{message}.");
        ErrorView::new(ErrorKind::Other, message)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// On a later server's live log, the epoch, the control messages this
    /// version doesn't know, keepalives however written and entries all
    /// read, in order. What isn't a JSON object is broken.
    #[test]
    fn a_later_servers_live_messages_read() {
        let entry = LogEntry {
            seq: 1,
            at: 2,
            data: SealedRecord(vec![3]),
        };
        let json = serde_json::to_string(&entry).unwrap();
        let text = |text: &str| SocketMessage::Text(text.to_owned());
        let messages = [
            text(r#"{"epoch":0}"#),
            text(r#"{"notice":{"kind":"purge","before":9}}"#),
            text(r#"{ "keepalive" : true, "every" : 30 }"#),
            text(&json),
            SocketMessage::Binary(json.clone().into_bytes()),
        ];
        let read = helpers::live_messages(&messages).unwrap();
        let expected = [
            LiveMessage::Epoch(LiveEpoch {
                epoch: 0,
                erases: false,
                erases_entries: false,
            }),
            LiveMessage::Unknown,
            LiveMessage::Keepalive,
            LiveMessage::Entry(entry.clone()),
            LiveMessage::Entry(entry),
        ];
        assert_eq!(read, expected);
        assert!(helpers::live_messages(&[text("[]")]).is_err());
    }
}

/// What reading a long replica costs, as an account opens, and the longest
/// it holds the thread: `just wasm-bench`. Reading the replica and taking the
/// log live need IndexedDB, so they run only in a browser.
#[cfg(all(test, target_arch = "wasm32"))]
mod bench {
    use std::{cell::Cell, rc::Rc, sync::Arc};

    use lexe_bot_core::{
        ids::{AccountNumber, ChatId, HomeId, ModelId, NodeId, WriterId},
        log::{Body, Home, HomeKind, Node, Payload, Record, model::Model},
        version::Software,
    };
    use lexe_byte_array::ByteArray;
    use lexe_crypto::{ed25519, rng::SysRng};
    use serde_json::Map;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_test::{console_log, wasm_bindgen_test};

    use super::*;
    use crate::{
        account::AccountState,
        client::{Backend, Client, Effect, Inner, Session},
        config::Config,
        keys::{Device, Keys},
        platform::{BoxFuture, Platform, PlatformError, web::WebPlatform},
        remote::{Remote, Unlocked},
    };

    const RECORDS: u64 = 100_000;
    const NODES_PER_CHAT: u64 = 100;
    const SEED: [u8; 32] = [7; 32];

    #[wasm_bindgen_test]
    #[ignore]
    async fn reads_a_long_replica() {
        let keys = Keys::from_seed_bytes(SEED);
        let log_key = keys.agent.derive_log_key();
        let entries = log(&keys);
        let bytes = entries.iter().map(|e| e.data.0.len()).sum::<usize>();
        console_log!("{RECORDS} records, {bytes} bytes sealed");

        // The signature checks alone, which most of applying is.
        let home_key = keys.agent.derive_home_key(&home());
        let message = [0x5a; 400];
        let sig = home_key.key_pair().sign_raw(&message);
        let pk = home_key.public_key();
        let start = js_sys::Date::now();
        for _ in 0..10_000 {
            ed25519::verify::signed_bytes_by_signer(pk, &message, &sig)
                .unwrap();
        }
        let ms = js_sys::Date::now() - start;
        console_log!("10,000 signature checks: {ms} ms");

        // Opening, then applying, with nothing else to run.
        let mut state = AccountState::new(
            Device::with_writer(device()),
            Model::new(*keys.account.public_key(), 0),
        );
        let start = js_sys::Date::now();
        let opened = entries
            .iter()
            .map(|entry| (entry.seq, log_key.open_record(&entry.data.0).ok()));
        let opened = opened.collect::<Vec<_>>();
        let opening = js_sys::Date::now() - start;
        for (seq, signed) in opened {
            let _ = state.apply(seq, signed, None, false);
        }
        let applying = js_sys::Date::now() - start - opening;
        assert_eq!(state.model.seq(), RECORDS);
        assert_eq!(state.model.rejected(), []);
        assert_eq!(state.model.dropped().count, 0);
        let per_record = (opening + applying) * 1000.0 / RECORDS as f64;
        console_log!(
            "Opened in {opening} ms, applied in {applying} ms: \
             {per_record:.1} µs a record"
        );

        let platform = Arc::new(WebPlatform::new());
        match platform.clear().await {
            Ok(()) => (),
            Err(PlatformError::Unsupported(_)) => return,
            Err(e) => panic!("{e}"),
        }
        let (client, ctx) = ctx(platform.clone());

        // As an account opens: the replica, from IndexedDB.
        for page in entries.chunks(1000) {
            let page = page.iter().map(|entry| Kept {
                seq: entry.seq,
                at: entry.at,
                data: KeptData::Signed(entry.data.0.clone()),
            });
            platform.append_log(page.collect()).await.unwrap();
        }
        let watch = Watch::start(&platform);
        let start = js_sys::Date::now();
        let read = ctx.read_replica(account()).await.unwrap();
        let ms = js_sys::Date::now() - start;
        let (timer, frames) = watch.stop();
        assert_eq!(read.state.model.seq(), RECORDS);
        console_log!(
            "Read the replica in {ms} ms: a timer waited at most {timer} ms, \
             and frames were at most {frames} ms apart"
        );

        // As a new device catches up: the log, live, as the socket gives it.
        platform.clear().await.unwrap();
        client
            .inner()
            .update(|state| state.session = Session::Ready(account()));
        let mut sync = Sync {
            log_key,
            account_pk: *keys.account.public_key(),
            sent: 0,
            replica: 0,
        };
        let ctx = ctx.with_me(Some(Unlocked {
            epoch: 0,
            keys: Arc::new(Keys::from_seed_bytes(SEED)),
        }));
        // A client stores what it takes only while it holds the lease.
        assert!(ctx.take_lease().await);
        let watch = Watch::start(&platform);
        let start = js_sys::Date::now();
        let mut seq = 0;
        for batch in entries.chunks(Ctx::LIVE_BATCH) {
            let batch = batch.to_vec();
            let took = ctx.take_entries(&mut sync, seq, RECORDS, batch);
            let Ok(Took::Up(up)) = took.await else {
                panic!("Not taken");
            };
            seq = up;
        }
        let ms = js_sys::Date::now() - start;
        let (timer, frames) = watch.stop();
        console_log!(
            "Took the log live in {ms} ms: a timer waited at most {timer} ms, \
             and frames were at most {frames} ms apart"
        );
        platform.clear().await.unwrap();
    }

    /// The longest the thread was held, as seen by a task that sleeps a
    /// millisecond at a time, and between animation frames.
    struct Watch {
        timer: Rc<Cell<f64>>,
        frames: Rc<Cell<f64>>,
        done: Rc<Cell<bool>>,
    }

    impl Watch {
        fn start(platform: &Arc<WebPlatform>) -> Self {
            let done = Rc::new(Cell::new(false));
            let longest = |wait: fn(&WebPlatform) -> BoxFuture<'static, ()>| {
                let longest = Rc::new(Cell::new(0.0_f64));
                let (seen, done, platform) =
                    (longest.clone(), done.clone(), platform.clone());
                platform.clone().spawn(Box::pin(async move {
                    while !done.get() {
                        let start = js_sys::Date::now();
                        wait(&platform).await;
                        seen.set(seen.get().max(js_sys::Date::now() - start));
                    }
                }));
                longest
            };
            Self {
                timer: longest(|p| p.sleep(Duration::from_millis(1))),
                frames: longest(|_| Box::pin(next_frame())),
                done,
            }
        }

        /// The longest a timer waited, and the longest between frames.
        fn stop(self) -> (f64, f64) {
            self.done.set(true);
            (self.timer.get(), self.frames.get())
        }
    }

    async fn next_frame() {
        let frame = js_sys::Promise::new(&mut |resolve, _reject| {
            let name = JsValue::from_str("requestAnimationFrame");
            let request = js_sys::Reflect::get(&js_sys::global(), &name);
            let request = request.unwrap().unchecked_into::<js_sys::Function>();
            request.call1(&JsValue::NULL, &resolve).unwrap();
        });
        let _ = wasm_bindgen_futures::JsFuture::from(frame).await;
    }

    /// A backend task's context, of a client with nothing else to run.
    fn ctx(platform: Arc<WebPlatform>) -> (Client, Ctx) {
        struct Idle;
        impl Backend for Idle {
            fn run(&self, _: &Arc<Inner>, _: Effect) {}
        }
        let session = Session::SignedOut { error: None };
        let client = Client::with_backend(platform, session, Box::new(Idle));
        let remote = Remote {
            config: Arc::new(Config::dev(
                "http://bot.test".to_owned(),
                "http://cloud.test".to_owned(),
                "Bench".to_owned(),
                Software::this_build(Software::APP, "test"),
            )),
            cloud_site: "cloud.test".parse().unwrap(),
            shared: Arc::default(),
        };
        let ctx = remote.ctx(client.inner());
        (client, ctx)
    }

    fn account() -> Box<Account> {
        let keys = Keys::from_seed_bytes(SEED);
        let state = AccountState::new(
            Device::with_writer(device()),
            Model::new(*keys.account.public_key(), 0),
        );
        Box::new(Account {
            number: AccountNumber::new(1_234_567_894).unwrap(),
            email: None,
            email_refused: false,
            changing_password: false,
            deletion: None,
            email_change: None,
            no_recovery_code: false,
            recovery_change: None,
            keys: Arc::new(keys),
            epoch: 0,
            state,
        })
    }

    fn device() -> WriterId {
        WriterId::from_array([1; 16])
    }

    fn home() -> HomeId {
        HomeId::from_array([2; 16])
    }

    /// A home, then chats whose nodes take turns, as the home writes them.
    fn log(keys: &Keys) -> Vec<LogEntry> {
        let log_key = keys.agent.derive_log_key();
        let home = home();
        let home_key = keys.agent.derive_home_key(&home);
        let mut rng = SysRng::new();
        let mut entries = Vec::new();
        let mut seal = |writer, n, body, key| {
            let record = Record {
                v: Record::VERSION,
                epoch: 0,
                writer,
                n,
                at: 0,
                body,
                device: None,
            };
            let sealed = log_key.seal_record(&mut rng, key, &record).unwrap();
            let seq = entries.len() as u64 + 1;
            let data = SealedRecord(sealed);
            entries.push(LogEntry { seq, at: 0, data });
        };
        let body = Body::Home(Home {
            home,
            home_kind: HomeKind::Cloud.into(),
            name: "Cloud".to_owned(),
            pk: *home_key.public_key(),
            retired: false,
            rest: Map::new(),
        });
        // This device refuses a record of its own that it takes fresh but
        // never wrote, so the device that made the account wrote this one.
        seal(WriterId::from_array([3; 16]), 0, body, &keys.account);

        let text =
            "A sentence of the kind a chat has, give or take. ".repeat(8);
        let mut parent = None;
        for n in 0..RECORDS - 1 {
            let chat = (n / NODES_PER_CHAT + 1) as u128;
            let chat = ChatId::from_array(chat.to_be_bytes());
            let body = match n % NODES_PER_CHAT {
                0 => {
                    parent = None;
                    Body::Chat {
                        chat,
                        home,
                        title: "A chat".to_owned(),
                        model: None,
                        effort: None,
                        level: None,
                        re: None,
                    }
                }
                i => {
                    let payload = match i % 2 {
                        1 => Payload::User {
                            text: text.clone(),
                            attachments: Vec::new(),
                            author: home.into(),
                            from: None,
                            tz: None,
                        },
                        _ => Payload::Assistant {
                            text: text.clone(),
                            reasoning: None,
                            model: ModelId::from("glm-5.3"),
                            usage: None,
                        },
                    };
                    let id = NodeId::from_array((n as u128).to_be_bytes());
                    Body::Node(Node {
                        id,
                        chat,
                        parent: parent.replace(id),
                        at: 0,
                        re: None,
                        payload,
                        harness: None,
                    })
                }
            };
            seal(home.into(), n, body, home_key.key_pair());
        }
        entries
    }
}
