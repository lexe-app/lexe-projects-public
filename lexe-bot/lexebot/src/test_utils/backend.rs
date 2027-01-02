//! A fake of lexe.bot's backend, in memory and in process, with the routes
//! a home uses: auth, the log and its blobs, `home/start`, the
//! alarm, usage, the start's timings, the outside route's key, the relay's
//! two ends, the connect flows and the vault; the providers' return route; a
//! device's purge; and those `lexebot login` uses: the password's two steps,
//! `PUT /v1/homes` and the attach mailbox. It keeps one account.
//!
//! It checks signatures and tokens, and the scope of a token for a route
//! that names a home. A machine home's key, once registered, signs in for
//! that home alone; a home key it knows but no home has answers 404, as
//! before a device registers it or once one removed its home, even once the
//! account is gone. Any other key is the account's, which acts for every
//! home but a machine home whose floor a test passed, keyed or not. A route
//! that names a home a device removed answers 404, whoever asks.
//!
//! Tests can hold appends past a number of records, to stop a home as if
//! killed between two of its records, and then drop them unapplied, and
//! can have a route send more than a home takes.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    iter,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{
        Path, Query, Request, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade, close_code},
    },
    http::{HeaderMap, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use lexe_bot_core::{
    api::{
        Account, AlarmRequest, AppendIfRequest, AppendRequest, AppendResponse,
        AttachQuery, AttachRead, AttachWrite, AuthResponse, BotErrorKind,
        BusyRequest, ConnectClients, ConnectReturn, Empty, ErrorData,
        ErrorResponse, FlowResponse, HomeConnectQuery, HomeConnectRequest,
        HomeConnectResponse, HomeQuery, HomeStartRequest, HomeStartResponse,
        HomeStatus, LiveStart, LogEntry, LoginCodeRequest, LoginFinishRequest,
        LoginFinishResponse, LoginStartRequest, LoginStartResponse, MailedCode,
        Offer, OutsideKeyRequest, OutsideKeyResponse, Provider, PurgeRequest,
        PurgeResponse, PutHomeRequest, PutVaultRequest, ReadQuery,
        ReadResponse, RelayEvent, RelayMessage, SealedHusk, SealedRecord,
        SignedPayload, SignedRequest, SlowRequest, StartTimings, TokenMessage,
        UsageReport, VaultResponse,
    },
    attach::{AttachFlow, AttachMessage},
    ids::{AccountNumber, BlobHash, HomeId, ModelId},
    keys::{KdfParams, SealedSeed},
    log::HomeKind,
    outside::{OutsideModel, OutsideProvider},
    seal, version,
};
use lexe_byte_array::ByteArray;
use lexe_crypto::{
    ed25519,
    rng::{RngExt, SysRng},
};
use lexe_hex::hex;
use lexe_sha256::sha256;
use tokio::{
    net::TcpListener,
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
};

use crate::{backend::Backend, login::SignInBy, time};

/// The fake backend, serving until dropped.
pub struct FakeBackend {
    /// `http://127.0.0.1:<port>`.
    pub url: String,
    addr: SocketAddr,
    state: Arc<Fake>,
    router: Router,
    /// What serves `router` at `addr`, unless it stopped listening.
    server: Mutex<Option<JoinHandle<()>>>,
}

/// A route whose replies the fake can make too long for a home to take.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Route {
    Read,
    Live,
    Relay,
}

/// A call of the outside route's key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OutsideCall {
    Ask(OutsideKeyRequest),
    GiveBack,
}

/// The log's epoch as each way to it says: 0 for all at first.
#[derive(Copy, Clone, Debug, Default)]
pub struct Epochs {
    pub read: u32,
    pub live: u32,
    /// The epoch an append must name, else it is refused with `WrongEpoch`.
    pub append: u32,
}

impl Epochs {
    /// The epochs of a log that every route says is of `epoch`.
    pub fn all(epoch: u32) -> Self {
        Self {
            read: epoch,
            live: epoch,
            append: epoch,
        }
    }
}

/// Signals that the append arrived and waits for the test to release it.
struct AppendHold {
    arrived: oneshot::Sender<()>,
    release: oneshot::Receiver<()>,
}

/// What the routes share.
struct Fake {
    inner: Mutex<Inner>,
    /// Each route's calls so far, and how many more to make too long.
    routes: Mutex<BTreeMap<Route, (usize, usize)>>,
    /// The log's last sequence number, for the live log.
    latest: watch::Sender<u64>,
    gate: watch::Sender<AppendGate>,
    /// How many appends the gate holds.
    held: watch::Sender<usize>,
    /// While reads are held, how many more must come before they all go on.
    read_hold: watch::Sender<Option<usize>>,
    /// How many times the live sockets open so far were stalled.
    stalls: watch::Sender<u64>,
    /// A one-shot barrier just before the next append can commit.
    next_append: Mutex<Option<AppendHold>>,
    ordinary_calls: AtomicUsize,
    guarded_calls: Mutex<Vec<AppendIfRequest>>,
    lack_append_if: AtomicBool,
    /// How many discovery HEADs reached the router.
    append_if_probes: AtomicUsize,
    hold_append_if_probe: Mutex<Option<oneshot::Sender<()>>>,
    delay_append_if: Mutex<Option<oneshot::Sender<(AppendRequest, u64)>>>,
    truncate_conflict: AtomicBool,
    /// How many appends to take but answer as failed.
    lose: AtomicUsize,
    /// How many appends to answer as taken but never keep.
    hide: AtomicUsize,
    /// How many appends to refuse, as a failing server would.
    refuse_appends: AtomicUsize,
    /// How many reads to answer from one record late.
    misread: AtomicUsize,
    /// How many of the next records the live socket leaves out.
    skip_live: AtomicUsize,
    /// How many records a read gives at most, as a cap on its bytes would.
    read_page: AtomicUsize,
    /// While set, how it refuses each read whose `after` is at least the
    /// one given.
    refuse_reads: Mutex<Option<(u64, StatusCode, BotErrorKind)>>,
    /// How many reads it refused so.
    refused_reads: watch::Sender<usize>,
    /// The `after` of each read it answered, in order.
    answered_reads: Mutex<Vec<u64>>,
    /// The log's epoch, as each route says it.
    epochs: Mutex<Epochs>,
    /// What each next live socket sends first, as a later backend might.
    live_first: Mutex<VecDeque<Vec<String>>>,
    /// What each next relay socket of a home sends first, likewise.
    relay_first: Mutex<VecDeque<Vec<Message>>>,
    /// How many alarms to refuse.
    refuse_alarms: AtomicUsize,
    /// How many busy reports to refuse.
    refuse_busy: AtomicUsize,
    /// Whether `home/timings` answers 404, as a backend without the route.
    lack_timings: AtomicBool,
    /// Whether `home/slow` answers 404, likewise.
    lack_slow: AtomicBool,
    /// How long `home/timings` and `home/slow` hold each answer.
    hold_reports: Mutex<Duration>,
    /// What `home/start` gives.
    provider: Mutex<Provider>,
    /// What `home/outside` gives, or how it refuses.
    outside: Mutex<Result<OutsideKeyResponse, (StatusCode, BotErrorKind)>>,
    /// The calls of `home/outside`, in order, answered or not.
    outside_calls: watch::Sender<Vec<OutsideCall>>,
    /// How many gives-back of the key to refuse.
    refuse_gives_back: AtomicUsize,
    /// Whether `home/start` answers 409 `NoCredit`, as for an account with
    /// no credit left.
    no_credit: AtomicBool,
    /// Whether the backend takes this lexebot no more: `home/start`
    /// answers 426 `UpdateRequired`, and the live socket closes with it.
    outdated: watch::Sender<bool>,
    /// How many starts it refused for want of credit or as too old.
    refused_starts: watch::Sender<usize>,
    /// While set, how it refuses each `home/start`: the status and the
    /// body.
    refuse_starts: Mutex<Option<(StatusCode, String)>>,
    /// What each request and each of the home's sockets said its client
    /// is, if anything.
    clients: Mutex<BTreeSet<Option<String>>>,
    /// How it refuses the account, once it was deleted or reset.
    gone: watch::Sender<Option<Gone>>,
    /// How many times it dropped every home's sockets, as a restart of the
    /// backend drops them, and a home's removal drops the home's. A socket's
    /// token is checked as it opens, and a removal after that check must
    /// still drop the socket, so each socket watches the count from its
    /// request on.
    drops: watch::Sender<u64>,
    /// A route whose sockets the deletion leaves open, as if their close
    /// were lost.
    spared: Mutex<Option<Route>>,
    /// How many sign-ins came with a key that the account's deletion or
    /// reset refuses.
    gone_sign_ins: AtomicUsize,
    /// How many sign-ins came with a home key that no home has.
    unknown_keys: AtomicUsize,
    /// While set, how `/v1/auth` refuses each sign-in.
    refuse_sign_ins: Mutex<Option<(StatusCode, BotErrorKind)>>,
    /// How many sign-ins it refused so.
    refused_sign_ins: watch::Sender<usize>,
    /// The attach mailbox's flows, each with its messages so far.
    attach: watch::Sender<HashMap<AttachFlow, Vec<AttachMessage>>>,
    /// The account's password, once a test sets it.
    password: Mutex<Option<Password>>,
    /// The codes mailed to sign in, oldest first.
    mailed: Mutex<Vec<Mailed>>,
    /// How many times `login/code` was asked.
    login_codes: AtomicUsize,
    /// How many homes devices may put, if any number may not.
    home_quota: Mutex<Option<usize>>,
    /// How many appends to refuse as a bad request, as a backend does one
    /// it won't ever take.
    reject_appends: AtomicUsize,
    /// How many `PUT /v1/homes/{home}` to refuse as bad requests.
    refuse_puts: AtomicUsize,
    /// Whether `DELETE /v1/homes/{home}` answers 405, as on a backend
    /// without the route.
    lack_deletes: AtomicBool,
    /// Whether the password's two steps answer for any account number with
    /// the password's account, as a backend with that bug would.
    mix_up_accounts: AtomicBool,
    /// The OAuth clients `home/start` gives.
    connect: Mutex<ConnectClients>,
    /// Whether `home/start` turns bots on.
    bots: AtomicBool,
    /// How to refuse each of the next writes of a vault.
    vault_refusals: Mutex<VecDeque<(StatusCode, BotErrorKind)>>,
    /// How many writes of a vault to keep but answer 503.
    lose_vault_answers: AtomicUsize,
    /// How many reads of a vault came.
    vault_reads: AtomicUsize,
    /// Whether reads of a vault wait to go on.
    vault_read_hold: watch::Sender<bool>,
    /// How many reads of a vault to answer 503.
    refuse_vault_reads: AtomicUsize,
    /// How many writes of a vault came, answered or not.
    vault_puts: AtomicUsize,
    /// How to refuse the next flow opened, if at all.
    refuse_flow: Mutex<Option<(StatusCode, BotErrorKind)>>,
    /// The sealed blobs, by their hashes in hex.
    blobs: Mutex<BTreeMap<String, Vec<u8>>>,
    /// How many reads of a blob came.
    blob_reads: AtomicUsize,
    /// How many reads of a blob to refuse, as a spent read budget does.
    refuse_blob_reads: AtomicUsize,
    /// How many uploads of a blob came.
    blob_puts: AtomicUsize,
    /// While uploads of a blob are held, how many more must come before
    /// they all go on.
    blob_put_hold: watch::Sender<Option<usize>>,
}

/// How the fake refuses an account that was deleted or reset.
struct Gone {
    /// What it answers, and closes sockets with.
    error: ErrorResponse,
    /// After a reset: the tokens minted before it, which it refuses, and the
    /// keys of the new seed, the only ones it signs in. After a deletion, it
    /// refuses every token and key.
    reset: Option<(BTreeSet<String>, Vec<ed25519::PublicKey>)>,
}

/// What the backend keeps of an account's password.
#[derive(Clone)]
pub struct Password {
    pub account: AccountNumber,
    /// The address it signs in with, if any.
    pub email: Option<String>,
    pub kdf: KdfParams,
    /// The auth secret's SHA-256.
    pub auth_hash: [u8; 32],
    pub sealed_seed: SealedSeed,
}

#[derive(Default)]
struct Inner {
    log: Vec<LogEntry>,
    /// The sequence numbers of the records that a purge replaced.
    replaced: BTreeSet<u64>,
    /// How many records came through the append route: the homes'.
    appended: usize,
    /// Each token minted, with the home it acts for alone, if a home key
    /// signed in for it.
    tokens: BTreeMap<String, Option<HomeId>>,
    /// The home keys known, each with its home while registered.
    home_keys: HashMap<ed25519::PublicKey, Option<HomeId>>,
    /// The machine homes that the agent key no longer acts for, as once
    /// the deployment's `lexebot` floor reached the release that signs in
    /// with home keys. Below it, the agent key acts for every home.
    past_floor: BTreeSet<HomeId>,
    /// The homes devices removed, which no route serves.
    removed: BTreeSet<HomeId>,
    alarms: BTreeMap<HomeId, Option<u64>>,
    /// The homes devices told of, as they last put them. A key put alone
    /// changes only the key.
    put_homes: BTreeMap<HomeId, PutHomeRequest>,
    usage: Vec<UsageReport>,
    /// The busy reports, in order.
    busy: Vec<BusyRequest>,
    /// The start timings reported, answered or not.
    timings: Vec<StartTimings>,
    /// The slow requests reported, answered or not.
    slow: Vec<SlowRequest>,
    /// Each home's end of the relay.
    homes: BTreeMap<HomeId, mpsc::UnboundedSender<RelayMessage>>,
    /// Each client's end of the relay: its home, and its socket.
    clients: BTreeMap<u32, (HomeId, mpsc::UnboundedSender<Option<Vec<u8>>>)>,
    next_conn: u32,
    /// The open connect flows, by state.
    flows: BTreeMap<String, Flow>,
    /// Each home's vault, as last written.
    vaults: BTreeMap<HomeId, VaultResponse>,
}

/// An open connect flow.
struct Flow {
    home: HomeId,
    expires_at: u64,
    /// What the provider's redirect brought, once it came.
    returned: Option<ConnectReturn>,
}

/// A code mailed to sign in, which redeems once, within its tries.
struct Mailed {
    flow: String,
    email: String,
    code: String,
    tries: usize,
}

/// Which appends the fake takes.
#[derive(Copy, Clone, Debug, Default)]
struct AppendGate {
    /// Appends that would take the records appended through the route past
    /// this many wait.
    hold_after: Option<usize>,
    hold_replies: bool,
    hold_refresh: bool,
    /// Bumped to drop the appends waiting, unapplied.
    epoch: u64,
}

impl FakeBackend {
    /// Serves on a free port of localhost.
    pub async fn start() -> Self {
        Self::start_on(SocketAddr::from(([127, 0, 0, 1], 0))).await
    }

    pub async fn start_on(addr: SocketAddr) -> Self {
        let provider = Provider {
            key: "fake-provider-key".to_owned(),
            models: vec![ModelId::from("glm-5.3"), ModelId::from("kimi-k3")],
            default_model: ModelId::from("glm-5.3"),
            sees_images: Vec::new(),
            levels: BTreeMap::new(),
            efforts: BTreeMap::new(),
        };
        let outside = OutsideKeyResponse {
            key: "fake-outside-key".to_owned(),
            models: OutsideModel::ALL
                .iter()
                .map(|model| ModelId::from(model.id))
                .collect(),
            provider: Some(OutsideProvider::TrustedRouter),
        };
        let state = Arc::new(Fake {
            inner: Mutex::new(Inner::default()),
            routes: Mutex::new(BTreeMap::new()),
            latest: watch::channel(0).0,
            gate: watch::channel(AppendGate::default()).0,
            held: watch::channel(0).0,
            read_hold: watch::channel(None).0,
            stalls: watch::channel(0).0,
            next_append: Mutex::default(),
            ordinary_calls: AtomicUsize::new(0),
            guarded_calls: Mutex::default(),
            lack_append_if: AtomicBool::new(false),
            append_if_probes: AtomicUsize::new(0),
            hold_append_if_probe: Mutex::default(),
            delay_append_if: Mutex::default(),
            truncate_conflict: AtomicBool::new(false),
            lose: AtomicUsize::new(0),
            hide: AtomicUsize::new(0),
            refuse_appends: AtomicUsize::new(0),
            misread: AtomicUsize::new(0),
            skip_live: AtomicUsize::new(0),
            read_page: AtomicUsize::new(usize::MAX),
            refuse_reads: Mutex::new(None),
            refused_reads: watch::channel(0).0,
            answered_reads: Mutex::new(Vec::new()),
            epochs: Mutex::new(Epochs::default()),
            live_first: Mutex::new(VecDeque::new()),
            relay_first: Mutex::new(VecDeque::new()),
            refuse_alarms: AtomicUsize::new(0),
            refuse_busy: AtomicUsize::new(0),
            lack_timings: AtomicBool::new(false),
            lack_slow: AtomicBool::new(false),
            hold_reports: Mutex::new(Duration::ZERO),
            provider: Mutex::new(provider),
            outside: Mutex::new(Ok(outside)),
            outside_calls: watch::channel(Vec::new()).0,
            refuse_gives_back: AtomicUsize::new(0),
            no_credit: AtomicBool::new(false),
            outdated: watch::channel(false).0,
            refused_starts: watch::channel(0).0,
            refuse_starts: Mutex::new(None),
            clients: Mutex::new(BTreeSet::new()),
            gone: watch::channel(None).0,
            drops: watch::channel(0).0,
            spared: Mutex::new(None),
            gone_sign_ins: AtomicUsize::new(0),
            unknown_keys: AtomicUsize::new(0),
            refuse_sign_ins: Mutex::new(None),
            refused_sign_ins: watch::channel(0).0,
            attach: watch::channel(HashMap::new()).0,
            password: Mutex::new(None),
            mailed: Mutex::new(Vec::new()),
            login_codes: AtomicUsize::new(0),
            home_quota: Mutex::new(None),
            reject_appends: AtomicUsize::new(0),
            refuse_puts: AtomicUsize::new(0),
            lack_deletes: AtomicBool::new(false),
            mix_up_accounts: AtomicBool::new(false),
            connect: Mutex::new(ConnectClients::default()),
            bots: AtomicBool::new(false),
            vault_refusals: Mutex::default(),
            lose_vault_answers: AtomicUsize::new(0),
            vault_reads: AtomicUsize::new(0),
            vault_read_hold: watch::channel(false).0,
            refuse_vault_reads: AtomicUsize::new(0),
            vault_puts: AtomicUsize::new(0),
            refuse_flow: Mutex::new(None),
            blobs: Mutex::default(),
            blob_reads: AtomicUsize::new(0),
            refuse_blob_reads: AtomicUsize::new(0),
            blob_puts: AtomicUsize::new(0),
            blob_put_hold: watch::channel(None).0,
        });
        let router = Router::new()
            .route("/v1/auth", post(auth))
            .route("/v1/login/start", post(login_start))
            .route("/v1/login/code", post(login_code))
            .route("/v1/login/finish", post(login_finish))
            .route("/v1/account", get(account))
            .route("/v1/homes/{home}", put(put_home).delete(delete_home))
            .route("/v1/attach/1", post(attach_open))
            .route("/v1/attach/2", get(attach_reply))
            .route("/v1/attach/3", post(attach_answer))
            .route("/v1/log/append", post(append))
            .route("/v1/log/append-if", post(append_if))
            .route("/v1/log/read", get(read))
            .route("/v1/log/live", get(live))
            .route("/v1/log/purge", post(purge))
            .route("/v1/home/start", post(home_start))
            .route(
                "/v1/home/outside",
                post(outside_key).delete(give_back_outside_key),
            )
            .route("/v1/home/alarm", put(alarm))
            .route("/v1/home/usage", post(usage))
            .route("/v1/home/busy", put(busy))
            .route("/v1/home/timings", post(timings))
            .route("/v1/home/slow", post(slow))
            .route("/v1/relay/home", get(relay_home))
            .route("/v1/relay/client", get(relay_client))
            .route("/v1/home/connect", post(open_flow).get(flow_return))
            .route("/v1/connect/return", get(connect_return))
            .route("/v1/home/vault", get(vault).put(put_vault))
            .route("/v1/blob/{hash}", get(blob).put(upload_blob))
            .with_state(state.clone())
            .layer(middleware::from_fn_with_state(state.clone(), gone));
        let listener = TcpListener::bind(addr).await.expect("Binds");
        let addr = listener.local_addr().unwrap();
        let server = Self::serve(listener, router.clone());
        Self {
            url: format!("http://{addr}"),
            addr,
            state,
            router,
            server: Mutex::new(Some(server)),
        }
    }

    fn serve(listener: TcpListener, router: Router) -> JoinHandle<()> {
        tokio::spawn(async move {
            axum::serve(listener, router).await.expect("Serves");
        })
    }

    /// Stops listening until [`Self::listen_again`], so that a connection
    /// to it is refused, as one to a backend that is down. A connection
    /// open already is still served.
    pub async fn stop_listening(&self) {
        let server = self.server.lock().unwrap().take().expect("Listens");
        server.abort();
        // Its listener closes as it ends.
        let _ = server.await;
    }

    pub async fn listen_again(&self) {
        let listener = TcpListener::bind(self.addr).await.expect("Binds");
        let server = Self::serve(listener, self.router.clone());
        *self.server.lock().unwrap() = Some(server);
    }

    /// Lets the account log in with the password that `password` keeps.
    pub fn set_password(&self, password: Password) {
        *self.state.password.lock().unwrap() = Some(password);
    }

    /// The code last mailed to `email` to sign in, as a fake mailer keeps
    /// it for reading.
    pub fn mailed_code(&self, email: &str) -> Option<String> {
        let mailed = self.state.mailed.lock().unwrap();
        let last = mailed.iter().rev().find(|m| same_address(&m.email, email));
        last.map(|mailed| mailed.code.clone())
    }

    /// How many times `login/code` was asked.
    pub fn login_codes(&self) -> usize {
        self.state.login_codes.load(Ordering::SeqCst)
    }

    /// Answers the password's two steps for any account number with the
    /// password's account.
    pub fn mix_up_accounts(&self) {
        self.state.mix_up_accounts.store(true, Ordering::SeqCst);
    }

    /// Lets devices put at most `quota` homes, as the backend's quota for
    /// an account does; a deleted one doesn't count.
    pub fn set_home_quota(&self, quota: usize) {
        *self.state.home_quota.lock().unwrap() = Some(quota);
    }

    /// Refuses the next `appends` as bad requests.
    pub fn reject_appends(&self, appends: usize) {
        self.state.reject_appends.store(appends, Ordering::SeqCst);
    }

    /// Keeps `sealed` as the blob named `hash`, which it may not be.
    pub fn put_blob(&self, hash: BlobHash, sealed: Vec<u8>) {
        let mut blobs = self.state.blobs.lock().unwrap();
        blobs.insert(hash.to_string(), sealed);
    }

    /// The sealed blob named `hash`, if it has one.
    pub fn blob(&self, hash: &BlobHash) -> Option<Vec<u8>> {
        self.state
            .blobs
            .lock()
            .unwrap()
            .get(&hash.to_string())
            .cloned()
    }

    pub fn blobs(&self) -> BTreeMap<String, Vec<u8>> {
        self.state.blobs.lock().unwrap().clone()
    }

    /// How many uploads of a blob came.
    pub fn blob_puts(&self) -> usize {
        self.state.blob_puts.load(Ordering::SeqCst)
    }

    /// Holds each upload of a blob until `puts` have come, counting from
    /// now, then keeps them all and holds no more.
    pub fn hold_blob_puts(&self, puts: usize) {
        let puts = Some(puts).filter(|puts| *puts > 0);
        self.state.blob_put_hold.send_replace(puts);
    }

    /// How many reads of a blob came.
    pub fn blob_reads(&self) -> usize {
        self.state.blob_reads.load(Ordering::SeqCst)
    }

    /// Refuses the next `reads` of a blob with 429 `RateLimited`, as a
    /// spent read budget does.
    pub fn refuse_blob_reads(&self, reads: usize) {
        self.state.refuse_blob_reads.store(reads, Ordering::SeqCst);
    }

    /// Refuses the next `puts` of a home as bad requests.
    pub fn refuse_puts(&self, puts: usize) {
        self.state.refuse_puts.store(puts, Ordering::SeqCst);
    }

    /// Answers each `DELETE /v1/homes/{home}` with 405, as a backend
    /// without the route does.
    pub fn lack_deletes(&self) {
        self.state.lack_deletes.store(true, Ordering::SeqCst);
    }

    /// The homes devices told of, as they last put them. A key put alone
    /// changes only the key.
    pub fn homes(&self) -> BTreeMap<HomeId, PutHomeRequest> {
        self.state.inner.lock().unwrap().put_homes.clone()
    }

    /// Gives `provider` from `home/start`, as for a real model.
    pub fn set_provider(&self, provider: Provider) {
        *self.state.provider.lock().unwrap() = provider;
    }

    /// Gives `outside` from `home/outside`, or refuses each ask so.
    pub fn set_outside(
        &self,
        outside: Result<OutsideKeyResponse, (StatusCode, BotErrorKind)>,
    ) {
        *self.state.outside.lock().unwrap() = outside;
    }

    /// What `home/outside` gives.
    pub fn outside(&self) -> OutsideKeyResponse {
        self.state.outside.lock().unwrap().clone().expect("Gives")
    }

    /// Refuses the next `times` gives-back of the outside route's key, as a
    /// failing server would.
    pub fn refuse_gives_back(&self, times: usize) {
        self.state.refuse_gives_back.store(times, Ordering::SeqCst);
    }

    /// The calls of `home/outside` so far, in order.
    pub fn outside_calls(&self) -> Vec<OutsideCall> {
        self.state.outside_calls.borrow().clone()
    }

    /// Waits until `home/outside` was called `calls` times.
    pub async fn wait_outside_calls(&self, calls: usize) -> Vec<OutsideCall> {
        let mut made = self.state.outside_calls.subscribe();
        let made = made.wait_for(|made| made.len() >= calls).await;
        made.expect("The fake holds the sender").clone()
    }

    /// Answers each `home/start` with 409 `NoCredit` while `no_credit`, as
    /// for an account with no credit left.
    pub fn set_no_credit(&self, no_credit: bool) {
        self.state.no_credit.store(no_credit, Ordering::SeqCst);
    }

    /// Takes this lexebot no more while `outdated`: `home/start` answers 426
    /// `UpdateRequired`, and the live socket closes with it.
    pub fn set_outdated(&self, outdated: bool) {
        self.state.outdated.send_replace(outdated);
    }

    /// What each request and each of the home's sockets said its client is,
    /// if anything.
    pub fn clients(&self) -> BTreeSet<Option<String>> {
        self.state.clients.lock().unwrap().clone()
    }

    /// Deletes the account, as the backend does at once: every route but
    /// the password's two steps answers 410 `AccountDeleted`, and every
    /// socket is closed with it.
    pub fn delete_account(&self) {
        let kind = BotErrorKind::AccountDeleted;
        let error = ErrorResponse::new(kind, "This account was deleted.");
        self.state
            .gone
            .send_replace(Some(Gone { error, reset: None }));
    }

    /// Resets the account by email at `at`, as the backend does at once:
    /// the keys and tokens of before are answered 410 `AccountReset`, and
    /// their sockets closed with it, while `keys`, the new seed's, sign in
    /// to an empty log of the next epoch.
    pub fn reset_account(&self, keys: Vec<ed25519::PublicKey>, at: u64) {
        let mut inner = self.state.inner.lock().unwrap();
        let gone = Gone {
            error: account_reset(at),
            reset: Some((inner.tokens.keys().cloned().collect(), keys)),
        };
        self.state.gone.send_replace(Some(gone));
        inner.log.clear();
        drop(inner);
        self.state.latest.send_replace(0);
        let mut epochs = self.state.epochs.lock().unwrap();
        *epochs = Epochs::all(epochs.read + 1);
    }

    /// Deletes the account, but leaves `route`'s sockets open, as if their
    /// close were lost, and answers requests but sign-ins as before, so that
    /// only the other route's close tells the home.
    pub fn delete_account_sparing(&self, route: Route) {
        *self.state.spared.lock().unwrap() = Some(route);
        self.delete_account();
    }

    /// How many sign-ins came with a key that the account's deletion or
    /// reset refuses. Once a home learns that its account is gone, it asks
    /// nothing more with the token it holds, so anything more it asks
    /// starts with a sign-in. What it asked with that token before it
    /// learned, as while a close was on its way, proves nothing and isn't
    /// counted.
    pub fn sign_ins_after_gone(&self) -> usize {
        self.state.gone_sign_ins.load(Ordering::SeqCst)
    }

    /// Refuses each sign-in with `status` and `kind`, until
    /// [`Self::let_sign_ins_through`].
    pub fn refuse_sign_ins(&self, status: StatusCode, kind: BotErrorKind) {
        *self.state.refuse_sign_ins.lock().unwrap() = Some((status, kind));
    }

    /// Waits until `/v1/auth` has refused `n` sign-ins so.
    pub async fn wait_refused_sign_ins(&self, n: usize) {
        let mut refused = self.state.refused_sign_ins.subscribe();
        let _ = refused.wait_for(|refused| *refused >= n).await;
    }

    pub fn let_sign_ins_through(&self) {
        *self.state.refuse_sign_ins.lock().unwrap() = None;
    }

    /// Refuses each `home/start` with `status` and `kind`, until
    /// [`Self::let_starts_through`].
    pub fn refuse_starts(&self, status: StatusCode, kind: BotErrorKind) {
        let error = ErrorResponse::new(kind, format!("{kind:?}"));
        let body = serde_json::to_string(&error).unwrap();
        *self.state.refuse_starts.lock().unwrap() = Some((status, body));
    }

    /// Refuses each `home/start` with `status` and `page`, a body that isn't
    /// lexe.bot's own error, as a proxy's, until
    /// [`Self::let_starts_through`].
    pub fn refuse_starts_with_page(&self, status: StatusCode, page: &str) {
        let refusal = Some((status, page.to_owned()));
        *self.state.refuse_starts.lock().unwrap() = refusal;
    }

    pub fn let_starts_through(&self) {
        *self.state.refuse_starts.lock().unwrap() = None;
    }

    /// Waits until `home/start` has refused `starts` starts for want of
    /// credit or as too old.
    pub async fn wait_refused_starts(&self, starts: usize) {
        let mut refused = self.state.refused_starts.subscribe();
        let _ = refused.wait_for(|refused| *refused >= starts).await;
    }

    /// The log's records, as sealed.
    pub fn log(&self) -> Vec<LogEntry> {
        self.state.inner.lock().unwrap().log.clone()
    }

    /// Stalls the live sockets open now: they send nothing more, and answer
    /// no ping.
    pub fn stall_live(&self) {
        self.state.stalls.send_modify(|stalls| *stalls += 1);
    }

    /// Makes the next `times` replies of `route` too long for a home to
    /// take: a longer body, or a longer first message.
    pub fn bloat(&self, route: Route, times: usize) {
        self.state
            .routes
            .lock()
            .unwrap()
            .entry(route)
            .or_default()
            .1 = times;
    }

    /// How many times `route` was called.
    pub fn calls(&self, route: Route) -> usize {
        let routes = self.state.routes.lock().unwrap();
        routes.get(&route).map_or(0, |(calls, _)| *calls)
    }

    pub fn ordinary_calls(&self) -> usize {
        self.state.ordinary_calls.load(Ordering::SeqCst)
    }

    pub fn guarded_calls(&self) -> Vec<AppendIfRequest> {
        self.state.guarded_calls.lock().unwrap().clone()
    }

    pub fn lack_append_if(&self) {
        self.state.lack_append_if.store(true, Ordering::SeqCst);
    }

    /// How many times a home probed the conditional append route.
    pub fn append_if_probes(&self) -> usize {
        self.state.append_if_probes.load(Ordering::SeqCst)
    }

    /// Leaves the next HEAD unanswered and signals when it arrives.
    pub fn hold_append_if_probe(&self) -> oneshot::Receiver<()> {
        let (send, receive) = oneshot::channel();
        *self.state.hold_append_if_probe.lock().unwrap() = Some(send);
        receive
    }

    /// Time out the next guarded POST. Poll the returned future to
    /// deliver that same request, even after the writer has stopped.
    pub fn delay_append_if(
        &self,
    ) -> impl Future<Output = Result<u64, BotErrorKind>> + '_ {
        let (send, receive) = oneshot::channel();
        *self.state.delay_append_if.lock().unwrap() = Some(send);
        async move {
            let (request, after) = receive.await.unwrap();
            self.state.commit(request, Some(after))
        }
    }

    pub fn truncate_conflict(&self) {
        self.state.truncate_conflict.store(true, Ordering::SeqCst);
    }

    /// Takes the next `appends` appends, but answers them as failed.
    pub fn lose_responses(&self, appends: usize) {
        self.state.lose.store(appends, Ordering::SeqCst);
    }

    /// Answers the next `reads` reads from one record later than asked.
    pub fn misread(&self, reads: usize) {
        self.state.misread.store(reads, Ordering::SeqCst);
    }

    /// Leaves the next `records` records out of the live socket.
    pub fn skip_live(&self, records: usize) {
        self.state.skip_live.store(records, Ordering::SeqCst);
    }

    /// Gives each read at most `records` records.
    pub fn page_reads(&self, records: usize) {
        self.state.read_page.store(records, Ordering::SeqCst);
    }

    /// Refuses each read whose `after` is at least `after` with `status`
    /// and `kind`, as a rate limit or a failing server would, until
    /// [`Self::let_reads_through`].
    pub fn refuse_reads(
        &self,
        after: u64,
        status: StatusCode,
        kind: BotErrorKind,
    ) {
        *self.state.refuse_reads.lock().unwrap() = Some((after, status, kind));
    }

    pub fn let_reads_through(&self) {
        *self.state.refuse_reads.lock().unwrap() = None;
    }

    /// Waits until it has refused `reads` reads.
    pub async fn wait_refused_reads(&self, reads: usize) {
        let mut refused = self.state.refused_reads.subscribe();
        let _ = refused.wait_for(|refused| *refused >= reads).await;
    }

    /// The `after` of each read it answered, in order.
    pub fn answered_reads(&self) -> Vec<u64> {
        self.state.answered_reads.lock().unwrap().clone()
    }

    /// Has the routes say the log is of `epochs`, as if a later release
    /// reset the account's data.
    pub fn set_epochs(&self, epochs: Epochs) {
        *self.state.epochs.lock().unwrap() = epochs;
    }

    /// The log's epoch, as each route says it.
    pub fn epochs(&self) -> Epochs {
        *self.state.epochs.lock().unwrap()
    }

    /// Sends `messages` first on a live socket, after its epoch, the next
    /// that has nothing queued before it.
    pub fn open_live_with(&self, messages: &[&str]) {
        let messages = messages.iter().map(|m| m.to_string()).collect();
        self.state.live_first.lock().unwrap().push_back(messages);
    }

    /// Sends `messages` first on a home's relay socket, the next that has
    /// nothing queued before it.
    pub fn open_relay_with(&self, messages: Vec<Message>) {
        self.state.relay_first.lock().unwrap().push_back(messages);
    }

    /// Refuses the next `appends` appends, as a failing server would.
    pub fn refuse_appends(&self, appends: usize) {
        self.state.refuse_appends.store(appends, Ordering::SeqCst);
    }

    /// Answers the next `appends` appends as taken, but never keeps them.
    pub fn hide_appends(&self, appends: usize) {
        self.state.hide.store(appends, Ordering::SeqCst);
    }

    /// Refuses the next `alarms` alarms, as a failing server would.
    pub fn refuse_alarms(&self, alarms: usize) {
        self.state.refuse_alarms.store(alarms, Ordering::SeqCst);
    }

    /// Refuses the next `reports` busy reports, as a rate limit would.
    pub fn refuse_busy(&self, reports: usize) {
        self.state.refuse_busy.store(reports, Ordering::SeqCst);
    }

    /// Answers each report of a start's timings 404, as a backend without
    /// the route.
    pub fn lack_timings(&self) {
        self.state.lack_timings.store(true, Ordering::SeqCst);
    }

    /// Answers each report of a slow request 404, likewise.
    pub fn lack_slow(&self) {
        self.state.lack_slow.store(true, Ordering::SeqCst);
    }

    /// Holds the answer to each report of a start's timings or a slow
    /// request for `hold`, once it is kept, as a backend that hangs.
    pub fn hold_reports(&self, hold: Duration) {
        *self.state.hold_reports.lock().unwrap() = hold;
    }

    /// Appends the record at `seq` again, as a server replaying it would.
    pub fn replay(&self, seq: u64) {
        let index = usize::try_from(seq - 1).unwrap();
        let data = self.state.inner.lock().unwrap().log[index].data.clone();
        self.state.push(vec![data]);
    }

    /// Drops the log's records after the first `len`, as a server rolling
    /// it back would.
    pub fn truncate(&self, len: usize) {
        let mut inner = self.state.inner.lock().unwrap();
        inner.log.truncate(len);
        let latest = inner.log.len() as u64;
        drop(inner);
        self.state.latest.send_replace(latest);
    }

    /// Replaces the record at `seq` with `data`, as a server rewriting it
    /// would.
    pub fn replace(&self, seq: u64, data: SealedRecord) {
        let mut inner = self.state.inner.lock().unwrap();
        let index = usize::try_from(seq - 1).unwrap();
        inner.log[index].data = data;
    }

    /// Appends `records` at once, as a device would, past any hold.
    pub fn append(&self, records: Vec<SealedRecord>) -> u64 {
        self.state.push(records)
    }

    /// Erases records in place, as a device's `POST /v1/log/purge` does.
    pub fn purge(
        &self,
        request: PurgeRequest,
    ) -> Result<PurgeResponse, BotErrorKind> {
        self.state.purge(request).map_err(|(_, kind)| kind)
    }

    /// Holds every append that would take the records appended through the
    /// route, which homes use and devices don't, past `records`.
    pub fn hold_after(&self, records: usize) {
        self.state
            .gate
            .send_modify(|gate| gate.hold_after = Some(records));
    }

    /// Holds the next append before commit. Wait for arrival, then release it.
    pub fn hold_next_append(
        &self,
    ) -> (oneshot::Receiver<()>, oneshot::Sender<()>) {
        let (arrived, arrival) = oneshot::channel();
        let (release, released) = oneshot::channel();
        let mut next = self.state.next_append.lock().unwrap();
        assert!(next.is_none());
        *next = Some(AppendHold {
            arrived,
            release: released,
        });
        (arrival, release)
    }

    /// How many records came through the append route so far.
    pub fn appended(&self) -> usize {
        self.state.inner.lock().unwrap().appended
    }

    /// Holds replies after commit until [`Self::release`].
    pub fn hold_append_replies(&self) {
        self.state.gate.send_modify(|gate| gate.hold_replies = true);
    }

    /// Return 401 on conditional appends and pause token issuance.
    pub fn hold_append_refresh(&self) {
        self.state.gate.send_modify(|gate| gate.hold_refresh = true);
    }

    /// Releases held appends and token requests.
    pub fn release(&self) {
        self.state.gate.send_modify(|gate| {
            gate.hold_after = None;
            gate.hold_replies = false;
            gate.hold_refresh = false;
        });
    }

    /// Drops the appends held, unapplied, and takes every one after.
    pub fn drop_held(&self) {
        self.state.gate.send_modify(|gate| {
            gate.epoch += 1;
            gate.hold_after = None;
        });
    }

    /// Waits until an append or token request is held.
    pub async fn wait_held(&self) {
        let mut held = self.state.held.subscribe();
        let _ = held.wait_for(|held| *held > 0).await;
    }

    /// Holds each read until `reads` have come, counting from now, then
    /// answers them all and holds no more.
    pub fn hold_reads(&self, reads: usize) {
        let reads = Some(reads).filter(|reads| *reads > 0);
        self.state.read_hold.send_replace(reads);
    }

    /// Waits until at most `left` of the reads [`Self::hold_reads`] holds
    /// for are still to come.
    pub async fn wait_reads_left(&self, left: usize) {
        let mut hold = self.state.read_hold.subscribe();
        let _ = hold.wait_for(|hold| hold.is_none_or(|n| n <= left)).await;
    }

    /// The alarm the home last left, in unix seconds: `Some(None)` if it
    /// cleared it, and `None` if it left none.
    pub fn alarm(&self, home: &HomeId) -> Option<Option<u64>> {
        self.state.inner.lock().unwrap().alarms.get(home).copied()
    }

    pub fn set_alarm(&self, home: HomeId, at: Option<u64>) {
        self.state.inner.lock().unwrap().alarms.insert(home, at);
    }

    /// The usage reports so far.
    pub fn usage(&self) -> Vec<UsageReport> {
        self.state.inner.lock().unwrap().usage.clone()
    }

    /// The homes that said they were busy so far, a report at a time.
    pub fn busy(&self) -> Vec<HomeId> {
        let busy = &self.state.inner.lock().unwrap().busy;
        busy.iter().map(|report| report.home).collect()
    }

    /// The busy reports so far.
    pub fn busy_reports(&self) -> Vec<BusyRequest> {
        self.state.inner.lock().unwrap().busy.clone()
    }

    /// The start timings reported so far, those answered 404 included.
    pub fn timings(&self) -> Vec<StartTimings> {
        self.state.inner.lock().unwrap().timings.clone()
    }

    /// The slow requests reported so far, those answered 404 included.
    pub fn slow(&self) -> Vec<SlowRequest> {
        self.state.inner.lock().unwrap().slow.clone()
    }

    /// Whether `home` holds the relay's home end.
    pub fn relay_connected(&self, home: &HomeId) -> bool {
        let inner = self.state.inner.lock().unwrap();
        inner.homes.get(home).is_some_and(|tx| !tx.is_closed())
    }

    /// A bearer token, for a client of the relay.
    pub fn token(&self) -> String {
        self.state.mint_token(None)
    }

    /// Knows `pk` as a home key that no home has, as before a device
    /// registers it: a sign-in with it answers 404 `NotFound`.
    pub fn know_home_key(&self, pk: ed25519::PublicKey) {
        let mut inner = self.state.inner.lock().unwrap();
        inner.home_keys.entry(pk).or_insert(None);
    }

    /// Registers `pk` as machine home `home`'s key, as a device's
    /// `PUT /v1/homes/{home}` does.
    pub fn register_home_key(&self, home: HomeId, pk: ed25519::PublicKey) {
        let mut inner = self.state.inner.lock().unwrap();
        inner.home_keys.insert(pk, Some(home));
    }

    /// Knows the key registered for `home` as no home's, as before a device
    /// registered it, while the home stays.
    pub fn unregister_home_key(&self, home: &HomeId) {
        self.state.inner.lock().unwrap().unregister(home);
    }

    /// The key registered for `home`, if any.
    pub fn home_key(&self, home: &HomeId) -> Option<ed25519::PublicKey> {
        let inner = self.state.inner.lock().unwrap();
        inner.registered(home)
    }

    /// Removes home `home`, as a device's `DELETE /v1/homes/{home}` does.
    pub fn remove_home(&self, home: &HomeId) {
        self.state.inner.lock().unwrap().remove_home(home);
        self.state.drop_sockets();
    }

    /// How many sign-ins came with a home key that no home has.
    pub fn unknown_key_sign_ins(&self) -> usize {
        self.state.unknown_keys.load(Ordering::SeqCst)
    }

    /// Passes the floor for machine home `home`: the agent key no longer
    /// acts for it.
    pub fn pass_floor(&self, home: HomeId) {
        self.state.inner.lock().unwrap().past_floor.insert(home);
    }

    /// Drops every home's sockets, as a restart of the backend does.
    pub fn restart(&self) {
        self.state.drop_sockets();
    }

    /// How many tokens were minted for `home`'s key.
    pub fn home_sign_ins(&self, home: &HomeId) -> usize {
        let inner = self.state.inner.lock().unwrap();
        inner
            .tokens
            .values()
            .filter(|of| *of == &Some(*home))
            .count()
    }

    /// Message `n`, from 1, of attach flow `flow`, once it came.
    pub async fn attach_message(
        &self,
        flow: AttachFlow,
        n: usize,
    ) -> AttachMessage {
        let mut flows = self.state.attach.subscribe();
        let came = flows
            .wait_for(|flows| flows.get(&flow).is_some_and(|m| m.len() >= n))
            .await
            .unwrap();
        came[&flow][n - 1].clone()
    }

    /// Writes `reply`, message 2 of attach flow `flow`, as a device does.
    pub fn attach_reply(&self, flow: AttachFlow, reply: AttachMessage) {
        let written = self.state.attach.send_if_modified(|flows| {
            let messages = flows.get_mut(&flow).filter(|m| m.len() == 1);
            messages.map(|messages| messages.push(reply)).is_some()
        });
        assert!(written, "No flow waits for its reply");
    }

    /// Gives `clients` from `home/start`.
    pub fn set_connect(&self, clients: ConnectClients) {
        *self.state.connect.lock().unwrap() = clients;
    }

    /// Turns bots on or off from `home/start`, for homes that start later.
    pub fn set_bots(&self, on: bool) {
        self.state.bots.store(on, Ordering::SeqCst);
    }

    /// Refuses the next connect flow opened with `status` and `kind`.
    pub fn refuse_flow(&self, status: StatusCode, kind: BotErrorKind) {
        *self.state.refuse_flow.lock().unwrap() = Some((status, kind));
    }

    /// How many connect flows are open.
    pub fn open_flows(&self) -> usize {
        self.state.inner.lock().unwrap().flows.len()
    }

    /// Ends every open connect flow, as their 10 minutes passing would.
    pub fn expire_flows(&self) {
        self.state.inner.lock().unwrap().flows.clear();
    }

    /// `home`'s vault, as last written.
    pub fn vault(&self, home: &HomeId) -> VaultResponse {
        self.state.inner.lock().unwrap().vault(home)
    }

    /// Refuses the next `puts` writes of a vault with `status` and `kind`.
    pub fn refuse_vault_puts(
        &self,
        puts: usize,
        status: StatusCode,
        kind: BotErrorKind,
    ) {
        let refusals = iter::repeat_n((status, kind), puts);
        *self.state.vault_refusals.lock().unwrap() = refusals.collect();
    }

    /// Keeps the next `puts` writes of a vault but answers each 503, as a
    /// backend that restarts before it answers would.
    pub fn lose_vault_answers(&self, puts: usize) {
        self.state.lose_vault_answers.store(puts, Ordering::SeqCst);
    }

    /// How many reads of a vault came.
    pub fn vault_reads(&self) -> usize {
        self.state.vault_reads.load(Ordering::SeqCst)
    }

    /// Holds each read of a vault, or with `false` lets them go on.
    pub fn hold_vault_reads(&self, hold: bool) {
        self.state.vault_read_hold.send_replace(hold);
    }

    /// Answers the next `reads` reads of a vault 503.
    pub fn refuse_vault_reads(&self, reads: usize) {
        self.state.refuse_vault_reads.store(reads, Ordering::SeqCst);
    }

    /// How many writes of a vault came, answered or not.
    pub fn vault_puts(&self) -> usize {
        self.state.vault_puts.load(Ordering::SeqCst)
    }

    /// Replaces `home`'s vault with `vault`, as another writer, or a server
    /// rolling it back, would.
    pub fn set_vault(&self, home: HomeId, vault: VaultResponse) {
        self.state.inner.lock().unwrap().vaults.insert(home, vault);
    }
}

impl Drop for FakeBackend {
    fn drop(&mut self) {
        if let Some(server) = self.server.get_mut().unwrap() {
            server.abort();
        }
    }
}

impl Inner {
    /// The key registered for `home`, if any.
    fn registered(&self, home: &HomeId) -> Option<ed25519::PublicKey> {
        let mut keys = self.home_keys.iter();
        keys.find(|(_, of)| *of == &Some(*home)).map(|(pk, _)| *pk)
    }

    /// Whether a token minted for `of`, a home's or the account's, acts for
    /// `home`.
    fn acts_for(&self, of: Option<HomeId>, home: &HomeId) -> bool {
        match of {
            Some(of) => of == *home,
            None => !self.past_floor.contains(home),
        }
    }

    /// Why a token for `of`, the account's if `None`, may not act for
    /// `home`: 404 `NotFound` for a removed home, whoever asks, and 403
    /// `InsufficientScope` out of its scope.
    fn home_refusal(
        &self,
        of: Option<HomeId>,
        home: &HomeId,
    ) -> Option<(StatusCode, BotErrorKind)> {
        if self.removed.contains(home) {
            return Some((StatusCode::NOT_FOUND, BotErrorKind::NotFound));
        }
        let scope = (StatusCode::FORBIDDEN, BotErrorKind::InsufficientScope);
        (!self.acts_for(of, home)).then_some(scope)
    }

    /// Knows `home`'s key as no home's.
    fn unregister(&mut self, home: &HomeId) {
        for of in self.home_keys.values_mut() {
            if *of == Some(*home) {
                *of = None;
            }
        }
    }

    /// Forgets `home`, its key and the tokens of its key, which then
    /// signs in no more.
    fn remove_home(&mut self, home: &HomeId) -> Option<PutHomeRequest> {
        self.unregister(home);
        self.tokens.retain(|_, of| *of != Some(*home));
        self.removed.insert(*home);
        self.put_homes.remove(home)
    }

    /// Appends `records`, returning the first's sequence number.
    fn push(&mut self, records: Vec<SealedRecord>) -> u64 {
        let first_seq = self.log.len() as u64 + 1;
        let at = time::now_secs();
        for (seq, data) in (first_seq..).zip(records) {
            self.log.push(LogEntry { seq, at, data });
        }
        first_seq
    }

    /// `home`'s vault: version 0, with none sealed, before the first write.
    fn vault(&self, home: &HomeId) -> VaultResponse {
        let vault = self.vaults.get(home).cloned();
        vault.unwrap_or(VaultResponse {
            version: 0,
            sealed: None,
        })
    }
}

impl Fake {
    fn push(&self, records: Vec<SealedRecord>) -> u64 {
        let mut inner = self.inner.lock().unwrap();
        let first_seq = inner.push(records);
        let latest = inner.log.len() as u64;
        drop(inner);
        self.latest.send_replace(latest);
        first_seq
    }

    /// Check the position and append under the same lock, including
    /// for a POST delivered after its caller timed out.
    fn commit(
        &self,
        request: AppendRequest,
        after: Option<u64>,
    ) -> Result<u64, BotErrorKind> {
        let mut inner = self.inner.lock().unwrap();
        let epochs = self.epochs.lock().unwrap();
        if after.is_some() && request.epoch != epochs.append {
            return Err(BotErrorKind::WrongEpoch);
        }
        let end = inner.log.len() as u64;
        if after.is_some_and(|after| after != end) {
            return Err(BotErrorKind::LogMoved);
        }
        inner.appended += request.records.len();
        let first_seq = inner.push(request.records);
        self.latest.send_replace(inner.log.len() as u64);
        Ok(first_seq)
    }

    /// Erases records in place, as [`PurgeRequest`] says, in one go: replaces
    /// each husk's entry, keeping its time, appends the purge, and deletes
    /// the blobs. Or refuses it all, with why: first, as the backend does, a
    /// purge over its limits, with 413 `TooLong`.
    fn purge(
        &self,
        request: PurgeRequest,
    ) -> Result<PurgeResponse, (StatusCode, BotErrorKind)> {
        let PurgeRequest {
            epoch,
            after,
            purge,
            husks,
            blobs,
        } = request;
        let max_husk = PurgeRequest::MAX_HUSK_LEN;
        let too_long = husks.len() > PurgeRequest::MAX_HUSKS
            || blobs.len() > PurgeRequest::MAX_BLOBS
            || husks.iter().any(|husk| husk.data.0.len() > max_husk)
            || purge.0.len() > seal::MAX_RECORD_LEN;
        if too_long {
            return Err((StatusCode::PAYLOAD_TOO_LARGE, BotErrorKind::TooLong));
        }
        if epoch != self.epochs.lock().unwrap().append {
            return Err((StatusCode::CONFLICT, BotErrorKind::WrongEpoch));
        }
        let mut inner = self.inner.lock().unwrap();
        if after != inner.log.len() as u64 {
            return Err((StatusCode::CONFLICT, BotErrorKind::LogMoved));
        }
        let mut seqs = BTreeSet::new();
        let bad_husk = husks.iter().any(|husk| {
            husk.seq == 0
                || husk.seq > after
                || !seqs.insert(husk.seq)
                || inner.replaced.contains(&husk.seq)
        });
        if bad_husk {
            return Err((StatusCode::BAD_REQUEST, BotErrorKind::Rejection));
        }

        for SealedHusk { seq, data } in husks {
            inner.log[seq as usize - 1].data = data;
            inner.replaced.insert(seq);
        }
        let seq = inner.push(vec![purge]);
        drop(inner);
        self.latest.send_replace(seq);
        let mut kept = self.blobs.lock().unwrap();
        for blob in blobs {
            kept.remove(&blob.to_string());
        }
        Ok(PurgeResponse { seq })
    }

    /// A token, for `home` alone if a home key signed in for it.
    fn mint_token(&self, home: Option<HomeId>) -> String {
        let token = hex::encode(&SysRng::new().gen_bytes::<32>());
        self.inner
            .lock()
            .unwrap()
            .tokens
            .insert(token.clone(), home);
        token
    }

    /// Counts a call of `route`, returning whether to make its reply too
    /// long.
    fn call(&self, route: Route) -> bool {
        let mut routes = self.routes.lock().unwrap();
        let (calls, bloats) = routes.entry(route).or_default();
        *calls += 1;
        let bloat = *bloats > 0;
        *bloats = bloats.saturating_sub(1);
        bloat
    }

    /// What the account's deletion or reset answers to `token`, if it
    /// refuses it.
    fn refusal(&self, token: &str) -> Option<ErrorResponse> {
        let gone = self.gone.borrow();
        let gone = gone.as_ref()?;
        let refused = gone
            .reset
            .as_ref()
            .is_none_or(|(before, _)| before.contains(token));
        refused.then(|| gone.error.clone())
    }

    /// What the account's deletion or reset answers to a sign-in with `pk`,
    /// if it refuses it.
    fn key_refusal(&self, pk: &ed25519::PublicKey) -> Option<ErrorResponse> {
        let gone = self.gone.borrow();
        let gone = gone.as_ref()?;
        let refused = gone
            .reset
            .as_ref()
            .is_none_or(|(_, keys)| !keys.contains(pk));
        refused.then(|| gone.error.clone())
    }

    fn is_outdated(&self) -> bool {
        *self.outdated.borrow()
    }

    /// Notes what a request or socket said its client is.
    fn heard(&self, client: Option<String>) {
        self.clients.lock().unwrap().insert(client);
    }

    /// What to close a socket of `route` opened with `token` with, if the
    /// account's deletion or reset closes it.
    fn closes(&self, route: Route, token: &str) -> Option<ErrorResponse> {
        let spared = *self.spared.lock().unwrap() == Some(route);
        self.refusal(token).filter(|_| !spared)
    }

    /// Returns once a socket of `route` opened with `token` is to be closed,
    /// with what to close it with.
    async fn until_closes(&self, route: Route, token: &str) -> ErrorResponse {
        let _ = self.gone.subscribe().wait_for(Option::is_some).await;
        match self.closes(route, token) {
            Some(error) => error,
            None => std::future::pending().await,
        }
    }

    /// Drops every home's sockets.
    fn drop_sockets(&self) {
        self.drops.send_modify(|drops| *drops += 1);
    }

    fn minted(&self, token: &str) -> bool {
        self.inner.lock().unwrap().tokens.contains_key(token)
    }

    /// Whether `headers` carry a token the fake minted.
    /// Whether the password's two steps take `account` as `password`'s.
    fn is_account(&self, password: &Password, account: AccountNumber) -> bool {
        password.account == account
            || self.mix_up_accounts.load(Ordering::SeqCst)
    }

    /// Whether `email` signs in to `password`'s account.
    fn is_email(password: &Password, email: &str) -> bool {
        password
            .email
            .as_deref()
            .is_some_and(|ours| same_address(ours, email))
    }

    /// Redeems `code`, mailed to `email`, which costs one of its tries if
    /// it is wrong.
    fn redeem(&self, email: &str, code: &MailedCode) -> bool {
        let mut mailed = self.mailed.lock().unwrap();
        let Some(index) = mailed
            .iter()
            .position(|m| m.flow == code.flow && same_address(&m.email, email))
        else {
            return false;
        };
        let entry = &mut mailed[index];
        entry.tries -= 1;
        let right = entry.code == code.code;
        if right || entry.tries == 0 {
            mailed.remove(index);
        }
        right
    }

    fn authorized(&self, headers: &HeaderMap) -> bool {
        self.minted(bearer(headers))
    }

    /// Refuses `headers`' token for a route that names `home`: 401 for one
    /// it didn't mint, else as [`Inner::home_refusal`] says.
    fn scoped(&self, headers: &HeaderMap, home: &HomeId) -> Option<Response> {
        let inner = self.inner.lock().unwrap();
        let Some(of) = inner.tokens.get(bearer(headers)) else {
            return Some(unauthorized());
        };
        let (status, kind) = inner.home_refusal(*of, home)?;
        Some(error(status, kind))
    }

    /// Refuses `headers`' token for a route only a device calls: 401 for
    /// one it didn't mint, and 403 `InsufficientScope` for a home's.
    fn device_scoped(&self, headers: &HeaderMap) -> Option<Response> {
        let inner = self.inner.lock().unwrap();
        let scope = BotErrorKind::InsufficientScope;
        match inner.tokens.get(bearer(headers)) {
            None => Some(unauthorized()),
            Some(Some(_)) => Some(error(StatusCode::FORBIDDEN, scope)),
            Some(None) => None,
        }
    }

    /// Holds a report's answer as long as [`FakeBackend::hold_reports`]
    /// says.
    async fn hold_report(&self) {
        let hold = *self.hold_reports.lock().unwrap();
        tokio::time::sleep(hold).await;
    }
}

/// Counts a held append while it lives.
struct Held<'a>(&'a watch::Sender<usize>);

impl<'a> Held<'a> {
    fn new(held: &'a watch::Sender<usize>) -> Self {
        held.send_modify(|held| *held += 1);
        Self(held)
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|held| *held -= 1);
    }
}

/// The bearer token `headers` carry, if any, else "".
fn bearer(headers: &HeaderMap) -> &str {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .unwrap_or_default()
}

fn unauthorized() -> Response {
    error(StatusCode::UNAUTHORIZED, BotErrorKind::Unauthorized)
}

/// The account's deletion or reset, as the backend answers it.
fn gone_answer(error: ErrorResponse) -> Response {
    (StatusCode::GONE, Json(error)).into_response()
}

fn error(status: StatusCode, kind: BotErrorKind) -> Response {
    let body = ErrorResponse::new(kind, format!("{kind:?}"));
    (status, Json(body)).into_response()
}

// --- Routes --- //

/// Once the account is deleted, answers 410 `AccountDeleted` but to
/// sign-ins, which `auth` refuses by their key, to the password's two steps
/// and to the sockets, which close themselves. Once it is reset, does so to
/// each request with a token of before. A deletion that spares a route
/// passes every request on.
async fn gone(
    State(fake): State<Arc<Fake>>,
    request: Request,
    next: Next,
) -> Response {
    if request.method() == Method::HEAD
        && request.uri().path() == "/v1/log/append-if"
    {
        fake.append_if_probes.fetch_add(1, Ordering::SeqCst);
        let held = fake.hold_append_if_probe.lock().unwrap().take();
        if let Some(held) = held {
            let _ = held.send(());
            return std::future::pending().await;
        }
        if fake.lack_append_if.load(Ordering::SeqCst) {
            return StatusCode::NOT_FOUND.into_response();
        }
    }
    let client = request.headers().get(version::HEADER);
    fake.heard(client.map(|client| client.to_str().unwrap().to_owned()));
    let spares = fake.spared.lock().unwrap().is_some();
    if !spares && let Some(error) = fake.refusal(bearer(request.headers())) {
        let path = request.uri().path();
        let open = path == "/v1/auth"
            || path.starts_with("/v1/login/")
            || path == "/v1/log/live"
            || path.starts_with("/v1/relay/");
        if !open {
            return gone_answer(error);
        }
    }
    next.run(request).await
}

async fn auth(
    State(fake): State<Arc<Fake>>,
    Json(signed): Json<SignedRequest>,
) -> Response {
    let Ok(SignedPayload::Auth(request)) = signed.verify(time::now_secs())
    else {
        return error(StatusCode::UNAUTHORIZED, BotErrorKind::BadSignedRequest);
    };
    if let Some((status, kind)) = *fake.refuse_sign_ins.lock().unwrap() {
        fake.refused_sign_ins.send_modify(|refused| *refused += 1);
        return error(status, kind);
    }
    let home = fake
        .inner
        .lock()
        .unwrap()
        .home_keys
        .get(&request.pk)
        .copied();
    // A home key no home has names no account, so not one that's gone.
    if home == Some(None) {
        fake.unknown_keys.fetch_add(1, Ordering::SeqCst);
        return error(StatusCode::NOT_FOUND, BotErrorKind::NotFound);
    }
    if let Some(error) = fake.key_refusal(&request.pk) {
        fake.gone_sign_ins.fetch_add(1, Ordering::SeqCst);
        return gone_answer(error);
    }
    let mut gate = fake.gate.subscribe();
    if gate.borrow().hold_refresh {
        let _held = Held::new(&fake.held);
        let _ = gate.wait_for(|gate| !gate.hold_refresh).await;
    }
    let token = fake.mint_token(home.flatten());
    let expires_at = time::now_secs() + u64::from(request.lifetime_secs);
    let response = AuthResponse {
        token,
        expires_at,
        sign_in_generation: 0,
    };
    Json(response).into_response()
}

async fn append(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(request): Json<AppendRequest>,
) -> Response {
    fake.ordinary_calls.fetch_add(1, Ordering::SeqCst);
    append_batch(&fake, headers, request, None).await
}

async fn append_if(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(request): Json<AppendIfRequest>,
) -> Response {
    fake.guarded_calls.lock().unwrap().push(request.clone());
    let AppendIfRequest {
        epoch,
        after,
        records,
    } = request;
    let batch = AppendRequest { epoch, records };
    append_batch(&fake, headers, batch, Some(after)).await
}

async fn append_batch(
    fake: &Fake,
    headers: HeaderMap,
    request: AppendRequest,
    after: Option<u64>,
) -> Response {
    if !fake.authorized(&headers) {
        return unauthorized();
    }
    // The backend takes no more records at once.
    if request.records.len() > AppendRequest::MAX_RECORDS {
        return error(StatusCode::PAYLOAD_TOO_LARGE, BotErrorKind::TooLong);
    }
    if let Some(after) = after
        && let Some(send) = fake.delay_append_if.lock().unwrap().take()
    {
        let _ = send.send((request, after));
        return StatusCode::REQUEST_TIMEOUT.into_response();
    }
    if after.is_some() && fake.gate.borrow().hold_refresh {
        return unauthorized();
    }
    if take(&fake.refuse_appends) {
        return error(StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server);
    }
    if take(&fake.reject_appends) {
        return error(StatusCode::BAD_REQUEST, BotErrorKind::Rejection);
    }
    if after.is_none() && request.epoch != fake.epochs.lock().unwrap().append {
        return error(StatusCode::CONFLICT, BotErrorKind::WrongEpoch);
    }
    let next = fake.next_append.lock().unwrap().take();
    if let Some(hold) = next {
        let _ = hold.arrived.send(());
        let _ = hold.release.await;
    }
    let mut gate = fake.gate.subscribe();
    let epoch = gate.borrow().epoch;
    let mut holding = None;
    let taken = loop {
        let now = *gate.borrow_and_update();
        if now.epoch != epoch {
            break false;
        }
        let len = fake.inner.lock().unwrap().appended;
        let fits = now
            .hold_after
            .is_none_or(|max| len + request.records.len() <= max);
        if fits {
            break true;
        }
        if holding.is_none() {
            holding = Some(Held::new(&fake.held));
        }
        if gate.changed().await.is_err() {
            break false;
        }
    };
    drop(holding);
    if !taken {
        return error(StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server);
    }
    if after.is_some() && fake.lack_append_if.load(Ordering::SeqCst) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if take(&fake.hide) {
        let first_seq = fake.inner.lock().unwrap().log.len() as u64 + 1;
        return Json(AppendResponse { first_seq }).into_response();
    }
    let first_seq = match fake.commit(request, after) {
        Ok(seq) => seq,
        Err(BotErrorKind::LogMoved)
            if fake.truncate_conflict.swap(false, Ordering::SeqCst) =>
            return (StatusCode::CONFLICT, "{").into_response(),
        Err(kind) => return error(StatusCode::CONFLICT, kind),
    };
    if gate.borrow().hold_replies {
        let _held = Held::new(&fake.held);
        let _ = gate.wait_for(|gate| !gate.hold_replies).await;
    }
    if take(&fake.lose) {
        return error(StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server);
    }
    Json(AppendResponse { first_seq }).into_response()
}

/// Erases records in place, for a device ([`Fake::purge`]).
async fn purge(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(request): Json<PurgeRequest>,
) -> Response {
    if !fake.authorized(&headers) {
        return unauthorized();
    }
    match fake.purge(request) {
        Ok(purged) => Json(purged).into_response(),
        Err((status, kind)) => error(status, kind),
    }
}

async fn read(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Query(query): Query<ReadQuery>,
) -> Response {
    if !fake.authorized(&headers) {
        return unauthorized();
    }
    let refusal = *fake.refuse_reads.lock().unwrap();
    if let Some((_, status, kind)) =
        refusal.filter(|(after, ..)| query.after >= *after)
    {
        fake.refused_reads.send_modify(|refused| *refused += 1);
        return error(status, kind);
    }
    wait_hold(&fake.read_hold).await;
    let late = usize::from(take(&fake.misread));
    let page = fake.read_page.load(Ordering::SeqCst);
    fake.answered_reads.lock().unwrap().push(query.after);
    let inner = fake.inner.lock().unwrap();
    let records = inner
        .log
        .iter()
        .skip(query.after as usize + late)
        .take((query.limit as usize).min(page))
        .cloned()
        .collect();
    let latest = inner.log.len() as u64;
    let epoch = fake.epochs.lock().unwrap().read;
    let read = ReadResponse {
        epoch,
        records,
        latest,
        erases: false,
        erases_entries: false,
    };
    let mut json = serde_json::to_string(&read).expect("Serializes");
    drop(inner);
    // JSON padded with spaces past what a home takes.
    if fake.call(Route::Read) {
        let pad = (Backend::MAX_READ_BODY + 1).saturating_sub(json.len());
        json.push_str(&" ".repeat(pad));
    }
    ([(header::CONTENT_TYPE, "application/json")], json).into_response()
}

async fn live(State(fake): State<Arc<Fake>>, ws: WebSocketUpgrade) -> Response {
    let drops = fake.drops.subscribe();
    ws.on_upgrade(move |socket| live_socket(fake, drops, socket))
}

async fn live_socket(
    fake: Arc<Fake>,
    mut drops: watch::Receiver<u64>,
    mut socket: WebSocket,
) {
    let Some(Ok(Message::Text(first))) = socket.recv().await else {
        return;
    };
    let Ok(start) = serde_json::from_str::<LiveStart>(first.as_str()) else {
        return;
    };
    fake.heard(start.client.as_ref().map(ToString::to_string));
    if !fake.minted(&start.token) {
        return;
    }
    let epoch = fake.epochs.lock().unwrap().live;
    let epoch = format!("{{\"epoch\":{epoch}}}");
    if socket.send(Message::Text(epoch.into())).await.is_err() {
        return;
    }
    // Counted as a call only once it takes the stall count, so that a stall
    // after the call stalls it.
    let mut stalls = fake.stalls.subscribe();
    let stalled_at = *stalls.borrow();
    if fake.call(Route::Live) {
        let long = " ".repeat(Backend::MAX_ENTRY + 1);
        let _ = socket.send(Message::Text(long.into())).await;
    }
    let first = fake.live_first.lock().unwrap().pop_front();
    for message in first.unwrap_or_default() {
        let _ = socket.send(Message::Text(message.into())).await;
    }
    let mut sent = start.after;
    let mut latest = fake.latest.subscribe();
    let mut outdated = fake.outdated.subscribe();
    loop {
        if let Some(error) = fake.closes(Route::Live, &start.token) {
            return close_refused(&mut socket, error).await;
        }
        if fake.is_outdated() {
            return close_refused(&mut socket, too_old()).await;
        }
        let entries = {
            let inner = fake.inner.lock().unwrap();
            inner
                .log
                .iter()
                .skip(sent as usize)
                .skip_while(|_| take(&fake.skip_live))
                .cloned()
                .collect::<Vec<_>>()
        };
        for entry in entries {
            sent = entry.seq;
            let json = serde_json::to_string(&entry).expect("Serializes");
            if socket.send(Message::Text(json.into())).await.is_err() {
                return;
            }
        }
        // What the backend sends now and then, for browsers to see.
        let keepalive = "{\"keepalive\":true}";
        if socket.send(Message::Text(keepalive.into())).await.is_err() {
            return;
        }
        tokio::select! {
            changed = latest.changed() => if changed.is_err() { return },
            message = socket.recv() => match message {
                Some(Ok(_)) => (),
                _ => return,
            },
            stalled = stalls.wait_for(|stalls| *stalls > stalled_at) =>
                if stalled.is_ok() {
                    break;
                },
            // Closed at the loop's top.
            _ = fake.until_closes(Route::Live, &start.token) => (),
            _ = outdated.wait_for(|outdated| *outdated) => (),
            _ = drops.changed() => return,
        }
    }
    // Stalled: holds the socket open, and reads nothing from it.
    std::future::pending::<()>().await;
    drop(socket);
}

async fn login_start(
    State(fake): State<Arc<Fake>>,
    Json(request): Json<LoginStartRequest>,
) -> Response {
    let password = fake.password.lock().unwrap().clone();
    let kdf = match (password, request) {
        (Some(password), LoginStartRequest::Account(account))
            if fake.is_account(&password, account) =>
            password.kdf,
        (Some(password), LoginStartRequest::Email(email))
            if Fake::is_email(&password, &email) =>
            password.kdf,
        _ => KdfParams::from_rng(&mut SysRng::new()),
    };
    Json(LoginStartResponse { kdf }).into_response()
}

/// Mails a sign-in code, which [`FakeBackend::mailed_code`] reads, once the
/// password is the address's account's.
async fn login_code(
    State(fake): State<Arc<Fake>>,
    Json(request): Json<LoginCodeRequest>,
) -> Response {
    fake.login_codes.fetch_add(1, Ordering::SeqCst);
    let password = fake.password.lock().unwrap().clone();
    let proven = password.is_some_and(|password| {
        Fake::is_email(&password, &request.email)
            && password.auth_hash == request.auth_secret.sha256()
    });
    if !proven {
        return error(StatusCode::UNAUTHORIZED, BotErrorKind::BadLogin);
    }
    let mut rng = SysRng::new();
    let mailed = Mailed {
        flow: hex::encode(&rng.gen_bytes::<16>()),
        email: request.email,
        code: hex::encode(&rng.gen_bytes::<4>()).to_uppercase(),
        tries: SignInBy::CODE_TRIES,
    };
    let flow = mailed.flow.clone();
    fake.mailed.lock().unwrap().push(mailed);
    // As from a backend that sends no mail, since the tests read the code.
    let mail_kept = true;
    Json(FlowResponse { flow, mail_kept }).into_response()
}

async fn login_finish(
    State(fake): State<Arc<Fake>>,
    Json(request): Json<LoginFinishRequest>,
) -> Response {
    let password = fake.password.lock().unwrap().clone();
    let Some(password) = password else {
        return error(StatusCode::UNAUTHORIZED, BotErrorKind::BadLogin);
    };
    let (named, auth_secret, code) = match &request {
        LoginFinishRequest::Account {
            account,
            auth_secret,
        } => (fake.is_account(&password, *account), auth_secret, None),
        LoginFinishRequest::Email {
            email,
            auth_secret,
            code,
        } => (
            Fake::is_email(&password, email),
            auth_secret,
            Some((email, code)),
        ),
    };
    if !named || password.auth_hash != auth_secret.sha256() {
        return error(StatusCode::UNAUTHORIZED, BotErrorKind::BadLogin);
    }
    if let Some((email, code)) = code
        && !fake.redeem(email, code)
    {
        return error(StatusCode::FORBIDDEN, BotErrorKind::BadCode);
    }
    let response = LoginFinishResponse {
        sealed_seed: password.sealed_seed,
        sign_in_generation: 0,
    };
    Json(response).into_response()
}

/// The account whose password was set, whatever key asks.
async fn account(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
) -> Response {
    if !fake.authorized(&headers) {
        return unauthorized();
    }
    let password = fake.password.lock().unwrap().clone();
    let Some(password) = password else {
        return error(StatusCode::NOT_FOUND, BotErrorKind::NotFound);
    };
    Json(Account {
        account: password.account,
        email: password.email,
        email_refused: false,
        no_recovery_code: false,
        balance_micro: 0,
        spendable_micro: 0,
        plan: None,
        free: None,
        offer: Offer {
            plan_cents: 2_500,
            allowance_micro: 5_000_000,
            topup_min_cents: 1_000,
            topup_default_cents: 2_500,
            topup_max_cents: 100_000,
            plan_methods: Vec::new(),
            topup_methods: Vec::new(),
            lexe_read_only: false,
            plan_free_months: 0,
            search_micro: None,
            apple: None,
        },
        homes: Vec::new(),
        wallet: None,
        methods: Default::default(),
        connect: Vec::new(),
    })
    .into_response()
}

async fn put_home(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Path(home): Path<HomeId>,
    Json(request): Json<PutHomeRequest>,
) -> Response {
    if let Some(refusal) = fake.device_scoped(&headers) {
        return refusal;
    }
    if take(&fake.refuse_puts) {
        return error(StatusCode::BAD_REQUEST, BotErrorKind::Rejection);
    }
    if request.pk.is_some() && request.kind != HomeKind::Machine {
        return error(StatusCode::BAD_REQUEST, BotErrorKind::Rejection);
    }
    let quota = *fake.home_quota.lock().unwrap();
    let mut inner = fake.inner.lock().unwrap();
    let homes = &inner.put_homes;
    let pk = request.pk;
    // As the backend: with `new`, a put adds a home or fails; with a key
    // alone, it keeps the key of a home the account has, whose name stays,
    // or fails; otherwise it renames a home, else adds one.
    let put = match (request.new, pk, homes.get(&home)) {
        (true, _, Some(_)) =>
            return error(StatusCode::CONFLICT, BotErrorKind::Conflict),
        (false, Some(_), None) =>
            return error(StatusCode::NOT_FOUND, BotErrorKind::NotFound),
        (false, Some(pk), Some(had)) => PutHomeRequest {
            pk: Some(pk),
            ..had.clone()
        },
        (_, _, None) if quota.is_some_and(|quota| homes.len() >= quota) =>
            return error(
                StatusCode::PAYLOAD_TOO_LARGE,
                BotErrorKind::QuotaExceeded,
            ),
        _ => request,
    };
    // A home's key is registered once: a put without one keeps it.
    if let Some(pk) = pk {
        let taken = inner.home_keys.get(&pk).is_some_and(|of| of.is_some());
        let other = inner.registered(&home).is_some_and(|ours| ours != pk);
        if (taken && inner.registered(&home) != Some(pk)) || other {
            return error(StatusCode::CONFLICT, BotErrorKind::Conflict);
        }
        inner.home_keys.insert(pk, Some(home));
    }
    let status = HomeStatus {
        home,
        kind: put.kind,
        name: put.name.clone(),
        connected: false,
        desktop: None,
        without_computer: None,
        next_wake: None,
        alarm: None,
        deleted: None,
        has_key: inner.registered(&home).is_some(),
    };
    inner.put_homes.insert(home, put);
    Json(status).into_response()
}

async fn delete_home(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Path(home): Path<HomeId>,
) -> Response {
    if let Some(refusal) = fake.device_scoped(&headers) {
        return refusal;
    }
    if fake.lack_deletes.load(Ordering::SeqCst) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    if fake.inner.lock().unwrap().remove_home(&home).is_none() {
        return error(StatusCode::NOT_FOUND, BotErrorKind::NotFound);
    }
    fake.drop_sockets();
    StatusCode::NO_CONTENT.into_response()
}

/// Opens attach flow `flow` with message 1, once.
async fn attach_open(
    State(fake): State<Arc<Fake>>,
    Json(AttachWrite { flow, message }): Json<AttachWrite>,
) -> Response {
    let opened = fake.attach.send_if_modified(|flows| {
        let open = !flows.contains_key(&flow);
        if open {
            flows.insert(flow, vec![message]);
        }
        open
    });
    match opened {
        true => Json(Empty {}).into_response(),
        false => error(StatusCode::CONFLICT, BotErrorKind::Conflict),
    }
}

/// Message 2 of a flow, which it waits a moment for: 404 for a flow it
/// doesn't know.
async fn attach_reply(
    State(fake): State<Arc<Fake>>,
    Query(AttachQuery { flow }): Query<AttachQuery>,
) -> Response {
    let mut flows = fake.attach.subscribe();
    let came = |flows: &HashMap<_, Vec<_>>| {
        flows.get(&flow).is_none_or(|messages| messages.len() >= 2)
    };
    let wait = Duration::from_millis(200);
    let _ = tokio::time::timeout(wait, flows.wait_for(came)).await;
    let flows = flows.borrow();
    let Some(messages) = flows.get(&flow) else {
        return error(StatusCode::NOT_FOUND, BotErrorKind::NotFound);
    };
    let message = messages.get(1).cloned();
    Json(AttachRead { message }).into_response()
}

/// Writes message 3 of a flow replied to: 404 for any other.
async fn attach_answer(
    State(fake): State<Arc<Fake>>,
    Json(AttachWrite { flow, message }): Json<AttachWrite>,
) -> Response {
    let answered = fake.attach.send_if_modified(|flows| {
        let messages = flows.get_mut(&flow).filter(|m| m.len() == 2);
        messages.map(|messages| messages.push(message)).is_some()
    });
    match answered {
        true => Json(Empty {}).into_response(),
        false => error(StatusCode::NOT_FOUND, BotErrorKind::NotFound),
    }
}

async fn home_start(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(request): Json<HomeStartRequest>,
) -> Response {
    if let Some(refusal) = fake.scoped(&headers, &request.home) {
        return refusal;
    }
    if let Some(refusal) = fake.refuse_starts.lock().unwrap().clone() {
        return refusal.into_response();
    }
    if fake.no_credit.load(Ordering::SeqCst) {
        fake.refused_starts.send_modify(|refused| *refused += 1);
        return error(StatusCode::CONFLICT, BotErrorKind::NoCredit);
    }
    if fake.is_outdated() {
        fake.refused_starts.send_modify(|refused| *refused += 1);
        return (StatusCode::UPGRADE_REQUIRED, Json(too_old())).into_response();
    }
    let alarm = fake
        .inner
        .lock()
        .unwrap()
        .alarms
        .get(&request.home)
        .copied();
    let response = HomeStartResponse {
        provider: fake.provider.lock().unwrap().clone(),
        alarm: alarm.flatten(),
        connect: fake.connect.lock().unwrap().clone(),
        bots: fake.bots.load(Ordering::SeqCst),
    };
    Json(response).into_response()
}

async fn outside_key(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(request): Json<OutsideKeyRequest>,
) -> Response {
    if let Some(refusal) = fake.scoped(&headers, &request.home) {
        return refusal;
    }
    let ask = OutsideCall::Ask(request);
    fake.outside_calls.send_modify(|calls| calls.push(ask));
    match fake.outside.lock().unwrap().clone() {
        Ok(given) => Json(given).into_response(),
        Err((status, kind)) => error(status, kind),
    }
}

async fn give_back_outside_key(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Query(HomeQuery { home }): Query<HomeQuery>,
) -> Response {
    if let Some(refusal) = fake.scoped(&headers, &home) {
        return refusal;
    }
    fake.outside_calls
        .send_modify(|calls| calls.push(OutsideCall::GiveBack));
    if take(&fake.refuse_gives_back) {
        return error(StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server);
    }
    Json(Empty {}).into_response()
}

async fn alarm(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(request): Json<AlarmRequest>,
) -> Response {
    if let Some(refusal) = fake.scoped(&headers, &request.home) {
        return refusal;
    }
    if take(&fake.refuse_alarms) {
        return error(StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server);
    }
    let mut inner = fake.inner.lock().unwrap();
    inner.alarms.insert(request.home, request.at);
    Json(Empty {}).into_response()
}

async fn busy(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(report): Json<BusyRequest>,
) -> Response {
    if let Some(refusal) = fake.scoped(&headers, &report.home) {
        return refusal;
    }
    if take(&fake.refuse_busy) {
        return error(StatusCode::TOO_MANY_REQUESTS, BotErrorKind::RateLimited);
    }
    fake.inner.lock().unwrap().busy.push(report);
    Json(Empty {}).into_response()
}

async fn usage(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(report): Json<UsageReport>,
) -> Response {
    if !fake.authorized(&headers) {
        return unauthorized();
    }
    fake.inner.lock().unwrap().usage.push(report);
    Json(Empty {}).into_response()
}

async fn timings(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(timings): Json<StartTimings>,
) -> Response {
    if !fake.authorized(&headers) {
        return unauthorized();
    }
    fake.inner.lock().unwrap().timings.push(timings);
    fake.hold_report().await;
    if fake.lack_timings.load(Ordering::SeqCst) {
        return error(StatusCode::NOT_FOUND, BotErrorKind::NotFound);
    }
    Json(Empty {}).into_response()
}

async fn slow(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(slow): Json<SlowRequest>,
) -> Response {
    if !fake.authorized(&headers) {
        return unauthorized();
    }
    fake.inner.lock().unwrap().slow.push(slow);
    fake.hold_report().await;
    if fake.lack_slow.load(Ordering::SeqCst) {
        return error(StatusCode::NOT_FOUND, BotErrorKind::NotFound);
    }
    Json(Empty {}).into_response()
}

/// Opens a flow for 10 minutes, at most 4 at once for a home.
async fn open_flow(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(request): Json<HomeConnectRequest>,
) -> Response {
    if let Some(refusal) = fake.scoped(&headers, &request.home) {
        return refusal;
    }
    if let Some((status, kind)) = fake.refuse_flow.lock().unwrap().take() {
        return error(status, kind);
    }
    let now = time::now_secs();
    let mut inner = fake.inner.lock().unwrap();
    inner.flows.retain(|_, flow| flow.expires_at > now);
    if inner.flows.contains_key(&request.state) {
        return error(StatusCode::CONFLICT, BotErrorKind::Conflict);
    }
    // A home's fifth flow forgets its oldest.
    let home = inner.flows.iter().filter(|(_, f)| f.home == request.home);
    let oldest = home.clone().min_by_key(|(_, f)| f.expires_at);
    let oldest = oldest.map(|(state, _)| state.clone());
    if let Some(oldest) = oldest.filter(|_| home.count() >= 4) {
        inner.flows.remove(&oldest);
    }
    let flow = Flow {
        home: request.home,
        expires_at: now + 600,
        returned: None,
    };
    let expires_at = flow.expires_at;
    inner.flows.insert(request.state, flow);
    Json(HomeConnectResponse { expires_at }).into_response()
}

/// A flow's return, to the home that opened it: 204 until the provider's
/// redirect came, and 404 for no open flow.
async fn flow_return(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Query(query): Query<HomeConnectQuery>,
) -> Response {
    if let Some(refusal) = fake.scoped(&headers, &query.home) {
        return refusal;
    }
    let inner = fake.inner.lock().unwrap();
    let open = inner.flows.get(&query.state).filter(|flow| {
        flow.home == query.home && flow.expires_at > time::now_secs()
    });
    match open {
        None => error(StatusCode::NOT_FOUND, BotErrorKind::NotFound),
        Some(Flow { returned: None, .. }) =>
            StatusCode::NO_CONTENT.into_response(),
        Some(Flow {
            returned: Some(returned),
            ..
        }) => Json(returned.clone()).into_response(),
    }
}

/// The providers' redirect: keeps the code or the error, with `iss`, of an
/// open flow, and answers the same page whatever it took.
async fn connect_return(
    State(fake): State<Arc<Fake>>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Response {
    let iss = query.get("iss").cloned();
    let returned = match (query.get("code"), query.get("error")) {
        (Some(code), _) => Some(ConnectReturn::Code {
            code: code.clone(),
            iss,
        }),
        (None, Some(error)) => Some(ConnectReturn::Error {
            error: error.clone(),
            description: query.get("error_description").cloned(),
            iss,
        }),
        (None, None) => None,
    };
    let mut inner = fake.inner.lock().unwrap();
    let flow = query
        .get("state")
        .and_then(|state| inner.flows.get_mut(state));
    if let Some(flow) = flow
        && flow.returned.is_none()
    {
        flow.returned = returned;
    }
    let headers = [
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
    ];
    (headers, "Go back to lexe.bot.").into_response()
}

async fn vault(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Query(HomeQuery { home }): Query<HomeQuery>,
) -> Response {
    if let Some(refusal) = fake.scoped(&headers, &home) {
        return refusal;
    }
    fake.vault_reads.fetch_add(1, Ordering::SeqCst);
    let mut held = fake.vault_read_hold.subscribe();
    let _ = held.wait_for(|held| !*held).await;
    if take(&fake.refuse_vault_reads) {
        return error(StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server);
    }
    Json(fake.inner.lock().unwrap().vault(&home)).into_response()
}

/// A blob's bytes, or 404 for a hash it has none of.
async fn blob(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Path(hash): Path<String>,
) -> Response {
    if !fake.authorized(&headers) {
        return unauthorized();
    }
    fake.blob_reads.fetch_add(1, Ordering::SeqCst);
    if take(&fake.refuse_blob_reads) {
        return error(StatusCode::TOO_MANY_REQUESTS, BotErrorKind::RateLimited);
    }
    match fake.blobs.lock().unwrap().get(&hash) {
        Some(sealed) => {
            let octets = [(header::CONTENT_TYPE, "application/octet-stream")];
            (octets, sealed.clone()).into_response()
        }
        None => error(StatusCode::NOT_FOUND, BotErrorKind::NotFound),
    }
}

/// Keeps a blob, whose hash must name it, as the backend checks.
async fn upload_blob(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Path(hash): Path<String>,
    body: axum::body::Bytes,
) -> Response {
    if !fake.authorized(&headers) {
        return unauthorized();
    }
    fake.blob_puts.fetch_add(1, Ordering::SeqCst);
    wait_hold(&fake.blob_put_hold).await;
    let named = BlobHash::from_array(sha256::digest(&body).to_array());
    if hash != named.to_string() {
        return error(StatusCode::BAD_REQUEST, BotErrorKind::Rejection);
    }
    fake.blobs.lock().unwrap().insert(hash, body.to_vec());
    Json(Empty {}).into_response()
}

/// While `hold` holds requests, waits until as many more as it says have
/// come, counting this one.
async fn wait_hold(hold: &watch::Sender<Option<usize>>) {
    hold.send_modify(|hold| {
        *hold = hold
            .map(|left| left.saturating_sub(1))
            .filter(|left| *left > 0);
    });
    let _ = hold.subscribe().wait_for(Option::is_none).await;
}

/// Keeps the vault's next version, and only that.
async fn put_vault(
    State(fake): State<Arc<Fake>>,
    headers: HeaderMap,
    Json(request): Json<PutVaultRequest>,
) -> Response {
    if let Some(refusal) = fake.scoped(&headers, &request.home) {
        return refusal;
    }
    fake.vault_puts.fetch_add(1, Ordering::SeqCst);
    let refusal = fake.vault_refusals.lock().unwrap().pop_front();
    if let Some((status, kind)) = refusal {
        return error(status, kind);
    }
    let mut inner = fake.inner.lock().unwrap();
    if request.version != inner.vault(&request.home).version + 1 {
        return error(StatusCode::CONFLICT, BotErrorKind::Conflict);
    }
    let vault = VaultResponse {
        version: request.version,
        sealed: Some(request.sealed),
    };
    inner.vaults.insert(request.home, vault);
    if take(&fake.lose_vault_answers) {
        return error(StatusCode::SERVICE_UNAVAILABLE, BotErrorKind::Server);
    }
    Json(Empty {}).into_response()
}

async fn relay_home(
    State(fake): State<Arc<Fake>>,
    Query(query): Query<HomeQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let drops = fake.drops.subscribe();
    ws.on_upgrade(move |socket| {
        relay_home_socket(fake, query.home, drops, socket)
    })
}

/// The home's end: replaces its old one, whose clients it hangs up on.
async fn relay_home_socket(
    fake: Arc<Fake>,
    home: HomeId,
    mut drops: watch::Receiver<u64>,
    mut socket: WebSocket,
) {
    let Some(token) = authenticate(&fake, &mut socket).await else {
        return;
    };
    let refusal = {
        let inner = fake.inner.lock().unwrap();
        let of = inner.tokens.get(&token).copied().flatten();
        inner.home_refusal(of, &home)
    };
    if let Some((_, kind)) = refusal {
        let error = ErrorResponse::new(kind, "Not for this home");
        close_refused(&mut socket, error).await;
        return;
    }
    if fake.call(Route::Relay) {
        let long = vec![0; Backend::MAX_RELAY_MESSAGE + 1];
        let _ = socket.send(Message::Binary(long.into())).await;
    }
    let first = fake.relay_first.lock().unwrap().pop_front();
    for message in first.unwrap_or_default() {
        let _ = socket.send(message).await;
    }
    let (tx, mut rx) = mpsc::unbounded_channel();
    {
        let mut inner = fake.inner.lock().unwrap();
        inner.homes.insert(home, tx);
        let old = inner
            .clients
            .iter()
            .filter(|(_, (of, _))| *of == home)
            .map(|(conn, _)| *conn)
            .collect::<Vec<_>>();
        for conn in old {
            if let Some((_, client)) = inner.clients.remove(&conn) {
                let _ = client.send(None);
            }
        }
    }
    loop {
        tokio::select! {
            message = socket.recv() => {
                let Some(Ok(message)) = message else { break };
                let Message::Binary(data) = message else { continue };
                let Ok(message) = RelayMessage::decode(&data) else { continue };
                let inner = fake.inner.lock().unwrap();
                let Some((_, client)) = inner.clients.get(&message.conn) else {
                    continue;
                };
                let _ = match message.event {
                    RelayEvent::Data(data) => client.send(Some(data)),
                    RelayEvent::Close => client.send(None),
                    RelayEvent::Open => Ok(()),
                };
            }
            Some(message) = rx.recv() => {
                let data = message.encode();
                if socket.send(Message::Binary(data.into())).await.is_err() {
                    break;
                }
            }
            _ = drops.changed() => break,
            error = fake.until_closes(Route::Relay, &token) =>
                return close_refused(&mut socket, error).await,
            else => break,
        }
    }
}

async fn relay_client(
    State(fake): State<Arc<Fake>>,
    Query(query): Query<HomeQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.on_upgrade(move |socket| relay_client_socket(fake, query.home, socket))
}

/// A client's end: numbered, and opened and closed at its home's.
async fn relay_client_socket(
    fake: Arc<Fake>,
    home: HomeId,
    mut socket: WebSocket,
) {
    if authenticate(&fake, &mut socket).await.is_none() {
        return;
    }
    let (tx, mut rx) = mpsc::unbounded_channel();
    let (conn, to_home) = {
        let mut inner = fake.inner.lock().unwrap();
        let Some(to_home) = inner.homes.get(&home).cloned() else {
            return;
        };
        inner.next_conn += 1;
        let conn = inner.next_conn;
        inner.clients.insert(conn, (home, tx));
        (conn, to_home)
    };
    let send = |event| to_home.send(RelayMessage { conn, event });
    let _ = send(RelayEvent::Open);
    loop {
        tokio::select! {
            message = socket.recv() => match message {
                Some(Ok(Message::Binary(data))) => {
                    let _ = send(RelayEvent::Data(data.to_vec()));
                }
                Some(Ok(_)) => (),
                _ => break,
            },
            data = rx.recv() => match data {
                Some(Some(data)) => {
                    let message = Message::Binary(data.into());
                    if socket.send(message).await.is_err() {
                        break;
                    }
                }
                _ => break,
            },
        }
    }
    let _ = send(RelayEvent::Close);
    fake.inner.lock().unwrap().clients.remove(&conn);
    let _ = socket.send(Message::Close(None)).await;
}

/// Takes a socket's first message, a token, if the fake minted it.
async fn authenticate(fake: &Fake, socket: &mut WebSocket) -> Option<String> {
    let Some(Ok(Message::Text(first))) = socket.recv().await else {
        return None;
    };
    let first = serde_json::from_str::<TokenMessage>(first.as_str()).ok()?;
    fake.heard(first.client.as_ref().map(ToString::to_string));
    fake.minted(&first.token).then_some(first.token)
}

/// Whether `a` and `b` are one address, as the backend compares them.
fn same_address(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Closes `socket` as the backend refuses: 1008, with `error` as the
/// reason.
async fn close_refused(socket: &mut WebSocket, error: ErrorResponse) {
    let reason = serde_json::to_string(&error).expect("Serializes");
    let frame = CloseFrame {
        code: close_code::POLICY,
        reason: reason.into(),
    };
    let _ = socket.send(Message::Close(Some(frame))).await;
}

/// The backend's refusal of a key or token of before the account's reset at
/// `at`.
pub fn account_reset(at: u64) -> ErrorResponse {
    let kind = BotErrorKind::AccountReset;
    ErrorResponse {
        data: Some(ErrorData {
            reset_at: Some(at),
            ..ErrorData::default()
        }),
        ..ErrorResponse::new(kind, "This account was reset.")
    }
}

/// The backend's refusal of a lexebot older than it takes.
fn too_old() -> ErrorResponse {
    let msg = "This lexebot is too old for lexe.bot, so update lexebot";
    ErrorResponse::new(BotErrorKind::UpdateRequired, msg)
}

/// Takes one of `count`, if any is left.
fn take(count: &AtomicUsize) -> bool {
    count
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |count| {
            count.checked_sub(1)
        })
        .is_ok()
}
