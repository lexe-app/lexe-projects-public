//! The log: this device's replica of it, kept in step with the server's over
//! the live socket, and this device's outbox, appended once the replica is
//! up to date.
//!
//! The replica is the log's ciphertext. It only grows: a server whose log
//! is shorter than the replica, or differs from it, is refused for good.
//! Only the model reads what a record says, once it checked its signature.
//!
//! The outbox is kept on the device, sealed as a blob under the log key, so
//! that what this device wrote survives a restart before it is appended.

use std::time::Duration;

use futures_channel::mpsc::UnboundedReceiver;
use futures_util::{
    Stream, StreamExt,
    future::{self, Either},
    stream,
};
use lexe_bot_core::{
    api::{
        AppendRequest, AppendResponse, LiveStart, LogEntry, ReadResponse,
        SealedRecord,
    },
    ids::BlobHash,
    log::{Record, SignedRecord},
    seal::{self, LogKey},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::SysRng;

use crate::{
    account::AccountState,
    client::Account,
    platform::{Socket, SocketMessage},
    remote::{Ctx, TaskError},
    view::{ErrorKind, ErrorView, SyncState},
};

/// What a sync task waits on.
enum Input {
    /// The log entries that had arrived, in order.
    Socket(Vec<SocketMessage>),
    /// The socket closed.
    Closed,
    /// This device wrote to the outbox.
    Outbox,
    /// The account is no longer unlocked.
    Stop,
}

/// How a connection to the log ended, short of an error.
enum Ended {
    /// The socket closed: connect again.
    Closed,
    Stopped,
    /// The server's log doesn't continue the replica.
    Refused(ErrorView),
}

/// What a sync task keeps across connections.
struct Sync {
    log_key: LogKey,
    /// The `n` after this device's last appended record.
    sent: u64,
    /// The `n`s of the outbox as the device keeps it.
    kept: Option<Vec<u64>>,
}

impl Ctx {
    const OUTBOX: &str = "outbox";
    /// How many records the replica gives at once, when it is read.
    const REPLICA_PAGE: u32 = 1000;
    /// The most log entries the live socket gives at once.
    const LIVE_BATCH: usize = 256;
    /// The longest log entry the server sends: a sealed record, in base64,
    /// in JSON.
    const MAX_ENTRY_LEN: usize = seal::MAX_RECORD_LEN.div_ceil(3) * 4 + 1024;

    /// The unlocked account with its replica read, and the outbox the device
    /// kept.
    pub(super) async fn read_replica(
        &self,
        mut account: Box<Account>,
    ) -> Result<Box<Account>, TaskError> {
        let log_key = account.keys.agent.derive_log_key();
        match self.load_outbox(&log_key).await {
            Ok(outbox) => account.state.outbox = outbox,
            Err(e) => account.state.errors.push(ErrorView::new(
                ErrorKind::Other,
                format!("Lost what this device hadn't sent: {e}"),
            )),
        }

        // Applying is the costly part, so it holds up no task.
        let mut log_key = log_key;
        let mut after = 0;
        loop {
            let page =
                self.platform.load_log(after, Self::REPLICA_PAGE).await?;
            let Some(last) = page.last() else {
                return Ok(account);
            };
            after = last.seq;
            (account, log_key) = self
                .blocking(move || {
                    let opened = helpers::open(&log_key, &page);
                    helpers::apply(&mut account.state, opened);
                    (account, log_key)
                })
                .await;
        }
    }

    /// Keeps the replica in step with the server's log, and appends the
    /// outbox, while the account is unlocked. `outbox` says when this
    /// device wrote.
    pub(super) async fn sync(&self, epoch: u64, outbox: UnboundedReceiver<()>) {
        let Ok(log_key) = self.with_keys(|keys| keys.agent.derive_log_key())
        else {
            return;
        };
        let mut sync = Sync {
            log_key,
            sent: 0,
            kept: None,
        };
        let inputs = outbox
            .map(|()| Input::Outbox)
            .chain(stream::once(async { Input::Stop }));
        let mut inputs = Box::pin(inputs);

        let mut backoff = Duration::from_secs(1);
        while self.check_epoch(epoch).is_ok() {
            match self.connect_log(&mut sync, &mut inputs).await {
                Ok(Ended::Stopped) | Err(TaskError::Stopped) => return,
                Ok(Ended::Refused(error)) => {
                    return self.set_sync(SyncState::Refused { error });
                }
                Ok(Ended::Closed) => backoff = Duration::from_secs(1),
                Err(e) => self.set_sync(SyncState::Offline { error: e.view() }),
            }

            // Wait to connect again, keeping what this device writes.
            let mut wait = self.platform.sleep(backoff);
            loop {
                match future::select(wait, inputs.next()).await {
                    Either::Left(((), _)) => break,
                    Either::Right((Some(Input::Outbox), sleeping)) => {
                        wait = sleeping;
                        if let Err(e) = self.keep_outbox(&mut sync).await {
                            self.error(e);
                        }
                    }
                    Either::Right(_) => return,
                }
            }
            backoff = (backoff * 2).min(Self::MAX_BACKOFF);
        }
    }

    /// One connection to the server's log, until its socket closes.
    async fn connect_log(
        &self,
        sync: &mut Sync,
        inputs: &mut (impl Stream<Item = Input> + Unpin),
    ) -> Result<Ended, TaskError> {
        self.set_sync(SyncState::Connecting);
        let token = self.token().await?;

        // The server's log must hold the replica's last entry, unchanged.
        let last = self.platform.last_log().await?;
        let mut seq = last.as_ref().map_or(0, |last| last.seq);
        let path = format!("/log/read?after={}&limit=1", seq.saturating_sub(1));
        let read = self
            .bot
            .get_at_most::<ReadResponse>(
                &path,
                Some(&token),
                Self::MAX_ENTRY_LEN,
            )
            .await?;
        if read.latest < seq {
            let error = "The server's log is shorter than this device's copy";
            return Ok(Ended::Refused(helpers::refused(error)));
        }
        if last.is_some() && read.records.first() != last.as_ref() {
            let error = "The server's log differs from this device's copy";
            return Ok(Ended::Refused(helpers::refused(error)));
        }

        let url = format!("{}/v1/log/live", self.ws_base());
        let Socket { tx, rx } =
            self.platform.connect(url, Self::MAX_ENTRY_LEN).await?;
        let start = LiveStart { token, after: seq };
        let start = serde_json::to_string(&start).expect("Serializes");
        let _ = tx.unbounded_send(SocketMessage::Text(start));
        if seq >= read.latest {
            self.set_sync(SyncState::Live);
        }

        let socket = rx
            .ready_chunks(Self::LIVE_BATCH)
            .map(Input::Socket)
            .chain(stream::once(async { Input::Closed }));
        let mut inputs = stream::select(Box::pin(socket), inputs);
        loop {
            self.keep_outbox(sync).await?;
            if seq >= read.latest {
                self.send_outbox(sync).await?;
            }
            match inputs.next().await {
                Some(Input::Socket(messages)) =>
                    seq = self
                        .take_entries(sync, seq, read.latest, messages)
                        .await?,
                Some(Input::Outbox) => (),
                Some(Input::Closed) => return Ok(Ended::Closed),
                Some(Input::Stop) | None => return Ok(Ended::Stopped),
            }
        }
    }

    /// Adds the server's entries after `seq` to the replica, then applies
    /// them, and gives the last one's sequence number. The replica is up to
    /// date once that reaches `latest`.
    async fn take_entries(
        &self,
        sync: &Sync,
        mut seq: u64,
        latest: u64,
        messages: Vec<SocketMessage>,
    ) -> Result<u64, TaskError> {
        let mut entries = Vec::with_capacity(messages.len());
        for message in &messages {
            let json = match message {
                SocketMessage::Text(text) => text.as_bytes(),
                SocketMessage::Binary(bytes) => bytes,
            };
            let entry =
                serde_json::from_slice::<LogEntry>(json).map_err(|e| {
                    TaskError::other(&format!("A bad log entry: {e}"))
                })?;
            if entry.seq != seq + 1 {
                return Err(TaskError::other(
                    "The server sent the log out of order",
                ));
            }
            seq = entry.seq;
            entries.push(entry);
        }

        let opened = helpers::open(&sync.log_key, &entries);
        self.platform.append_log(entries).await?;
        self.update(|state| {
            if let Some(account) = state.session.account_mut() {
                helpers::apply(&mut account.state, opened);
                if seq >= latest {
                    account.state.sync = SyncState::Live;
                }
            }
        });
        Ok(seq)
    }

    /// Appends the outbox's records that weren't, as many at once as an
    /// append takes.
    async fn send_outbox(&self, sync: &mut Sync) -> Result<(), TaskError> {
        loop {
            let (records, next) = self.read_account(|account| {
                let unsent = account
                    .state
                    .outbox
                    .iter()
                    .filter(|record| record.n >= sync.sent);
                let mut records = Vec::new();
                let mut len = 0;
                let mut next = sync.sent;
                for record in unsent.take(AppendRequest::MAX_RECORDS) {
                    let sealed = sync
                        .log_key
                        .seal_record(
                            &mut SysRng::new(),
                            &account.keys.account,
                            record,
                        )
                        .expect("`write` takes only records that seal");
                    len += sealed.len();
                    if len > seal::MAX_APPEND_LEN {
                        break;
                    }
                    records.push(SealedRecord(sealed));
                    next = record.n + 1;
                }
                (records, next)
            })?;
            if records.is_empty() {
                return Ok(());
            }

            // A retry of an append that landed repeats its records' `n`s, so
            // the model rejects them.
            let token = self.token().await?;
            let request = AppendRequest { records };
            self.bot
                .post::<_, AppendResponse>(
                    "/log/append",
                    &request,
                    Some(&token),
                )
                .await?;
            sync.sent = next;
        }
    }

    /// Keeps the outbox on the device, if it changed.
    async fn keep_outbox(&self, sync: &mut Sync) -> Result<(), TaskError> {
        let outbox = self.read_account(|account| {
            let outbox = &account.state.outbox;
            let ns = outbox.iter().map(|record| record.n);
            let kept = sync
                .kept
                .as_ref()
                .is_some_and(|kept| kept.iter().copied().eq(ns));
            (!kept).then(|| outbox.clone())
        })?;
        let Some(outbox) = outbox else {
            return Ok(());
        };

        let data = match outbox.is_empty() {
            true => None,
            false => {
                let json = serde_json::to_vec(&outbox).expect("Serializes");
                let sealed = sync
                    .log_key
                    .seal_blob(&mut SysRng::new(), &json)
                    .map_err(|e| TaskError::storage(e.to_string()))?;
                Some([sealed.hash.as_slice(), &sealed.data].concat())
            }
        };
        self.platform.store(Self::OUTBOX.into(), data).await?;
        sync.kept = Some(outbox.iter().map(|record| record.n).collect());
        Ok(())
    }

    /// The outbox the device kept: the hash of the sealed blob, then the
    /// blob.
    async fn load_outbox(
        &self,
        log_key: &LogKey,
    ) -> Result<Vec<Record>, TaskError> {
        let Some(kept) = self.platform.load(Self::OUTBOX.into()).await? else {
            return Ok(Vec::new());
        };
        let (hash, sealed) = kept
            .split_first_chunk::<32>()
            .ok_or_else(|| TaskError::storage("Truncated".to_owned()))?;
        let json = log_key
            .open_blob(&BlobHash::from_array(*hash), sealed)
            .map_err(|e| TaskError::storage(e.to_string()))?;
        serde_json::from_slice(&json)
            .map_err(|e| TaskError::storage(e.to_string()))
    }

    fn set_sync(&self, sync: SyncState) {
        self.update(|state| {
            if let Some(account) = state.session.account_mut() {
                account.state.sync = sync;
            }
        });
    }
}

mod helpers {
    use super::*;

    /// Opens each entry's record, `None` for one that doesn't open.
    pub(super) fn open(
        log_key: &LogKey,
        entries: &[LogEntry],
    ) -> Vec<(u64, Option<SignedRecord>)> {
        let open = |entry: &LogEntry| log_key.open_record(&entry.data.0).ok();
        entries.iter().map(|e| (e.seq, open(e))).collect()
    }

    pub(super) fn apply(
        state: &mut AccountState,
        opened: Vec<(u64, Option<SignedRecord>)>,
    ) {
        for (seq, signed) in opened {
            match signed {
                Some(signed) => state.apply(seq, signed),
                None => state.apply_unreadable(seq),
            }
        }
    }

    pub(super) fn refused(message: &str) -> ErrorView {
        let message = format!("{message}, so it is no longer synced");
        ErrorView::new(ErrorKind::Other, message)
    }
}

/// What reading a long replica costs, as an account opens: `just
/// wasm-bench`. In a browser it also reads the replica from IndexedDB.
#[cfg(all(test, target_arch = "wasm32"))]
mod bench {
    use lexe_bot_core::{
        ids::{ChatId, HomeId, ModelId, NodeId, WriterId},
        log::{Body, Home, HomeKind, Node, Payload},
    };
    use lexe_crypto::ed25519;
    use wasm_bindgen_test::{console_log, wasm_bindgen_test};

    use super::*;
    use crate::{
        keys::Keys,
        platform::{Platform, PlatformError, web::WebPlatform},
    };

    const RECORDS: u64 = 100_000;
    const NODES_PER_CHAT: u64 = 100;

    #[wasm_bindgen_test]
    #[ignore]
    async fn reads_a_long_replica() {
        let keys = Keys::from_seed_bytes([7; 32]);
        let log_key = keys.agent.derive_log_key();
        let device = WriterId::from_array([1; 16]);
        let home = HomeId::from_array([2; 16]);
        let home_key = keys.agent.derive_home_key(&home);

        // A home, then chats whose nodes take turns, as the home writes
        // them.
        let mut rng = SysRng::new();
        let mut entries = Vec::new();
        let mut seal = |writer, n, body, key| {
            let record = Record {
                v: Record::VERSION,
                writer,
                n,
                at: 0,
                body,
            };
            let sealed = log_key.seal_record(&mut rng, key, &record).unwrap();
            let seq = entries.len() as u64 + 1;
            let data = SealedRecord(sealed);
            entries.push(LogEntry { seq, at: 0, data });
        };
        let pk = *home_key.public_key();
        let body = Body::Home(Home {
            home,
            home_kind: HomeKind::Cloud,
            name: "Cloud".to_owned(),
            pk,
            retired: false,
        });
        seal(device, 0, body, &keys.account);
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
                        },
                        _ => Payload::Assistant {
                            text: text.clone(),
                            reasoning: None,
                            model: ModelId::from("glm-5.3"),
                            usage: None,
                        },
                    };
                    let id = NodeId::from_array((n as u128).to_be_bytes());
                    let node = Node {
                        id,
                        chat,
                        parent: parent.replace(id),
                        at: 0,
                        re: None,
                        payload,
                        harness: None,
                    };
                    Body::Node(node)
                }
            };
            seal(home.into(), n, body, home_key.key_pair());
        }
        let bytes = entries.iter().map(|e| e.data.0.len()).sum::<usize>();
        console_log!("{RECORDS} records, {bytes} bytes sealed");

        let platform = WebPlatform::new();
        let stored = match platform.clear().await {
            Ok(()) => {
                for page in entries.chunks(1000) {
                    platform.append_log(page.to_vec()).await.unwrap();
                }
                true
            }
            Err(PlatformError::Unsupported(_)) => false,
            Err(e) => panic!("{e}"),
        };
        if stored {
            let start = js_sys::Date::now();
            let mut after = 0;
            loop {
                let page =
                    platform.load_log(after, Ctx::REPLICA_PAGE).await.unwrap();
                let Some(last) = page.last() else { break };
                after = last.seq;
            }
            assert_eq!(after, RECORDS);
            let ms = js_sys::Date::now() - start;
            console_log!("Read from IndexedDB: {ms} ms");
            platform.clear().await.unwrap();
        }

        // The signature checks alone, which most of applying is.
        let message = text.as_bytes();
        let sig = home_key.key_pair().sign_raw(message);
        let start = js_sys::Date::now();
        for _ in 0..10_000 {
            ed25519::verify::signed_bytes_by_signer(&pk, message, &sig)
                .unwrap();
        }
        let ms = js_sys::Date::now() - start;
        console_log!("10,000 signature checks: {ms} ms");

        let mut state = AccountState::new(device, *keys.account.public_key());
        let start = js_sys::Date::now();
        let opened = helpers::open(&log_key, &entries);
        let opening = js_sys::Date::now() - start;
        helpers::apply(&mut state, opened);
        let applying = js_sys::Date::now() - start - opening;
        assert_eq!(state.model.seq(), RECORDS);
        assert_eq!(state.model.rejected(), []);
        assert_eq!(state.model.dropped().count, 0);
        let per_record = (opening + applying) * 1000.0 / RECORDS as f64;
        console_log!(
            "Opened in {opening} ms, applied in {applying} ms: \
             {per_record:.1} µs a record"
        );
    }
}
