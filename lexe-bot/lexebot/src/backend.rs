//! A client of lexe.bot's backend, signed in with a key: a home's agent key
//! for the log, the routes a home calls, and the relay's home end; or the
//! account key for what `lexebot login` and `logout` do as a device, after the
//! password's two steps, which take no key.
//!
//! What the backend sends is capped before it is decoded or kept: a
//! response's body, and each message of a WebSocket. A backend that sends
//! more is broken, and the home connects again later.

use std::{
    fmt,
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use futures_util::SinkExt;
use lexe_bot_core::{
    api::{
        Account, AlarmRequest, AppendIfRequest, AppendRequest, AppendResponse,
        AttachQuery, AttachRead, AttachWrite, AuthRequest, AuthResponse,
        BotErrorKind, BusyRequest, ConnectReturn, Empty, ErrorCode, ErrorData,
        ErrorResponse, FlowResponse, HomeConnectQuery, HomeConnectRequest,
        HomeConnectResponse, HomeQuery, HomeStartRequest, HomeStartResponse,
        HomeStatus, LiveStart, LoginCodeRequest, LoginFinishRequest,
        LoginFinishResponse, LoginStartRequest, LoginStartResponse,
        OutsideKeyRequest, OutsideKeyResponse, PutHomeRequest, PutVaultRequest,
        ReadQuery, ReadResponse, SealedRecord, SignedPayload, SignedRequest,
        SlowRequest, StartTimings, TokenMessage, UsageReport, VaultResponse,
    },
    attach::{AttachFlow, AttachMessage},
    ids::{BlobHash, HomeId},
    seal::{MAX_BLOB_LEN, MAX_RECORD_LEN, SealedBlob},
    vault::MAX_VAULT_LEN,
    version::{self, Software},
};
use lexe_crypto::{
    ed25519,
    rng::{RngExt, SysRng},
};
use reqwest::{
    Method, StatusCode,
    header::{self, HeaderMap, HeaderValue},
};
use serde::{
    Serialize,
    de::{DeserializeOwned, IgnoredAny},
};
use tokio::{
    net::TcpStream,
    sync::{Mutex, watch},
    time::{Interval, MissedTickBehavior},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{
        self,
        client::IntoClientRequest,
        protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode},
    },
};

use crate::{
    tap::{Funding, Probe},
    time,
};

/// A WebSocket to the backend.
pub type WebSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// The backend, as one home sees it.
pub struct Backend {
    http: reqwest::Client,
    /// Without a trailing slash.
    url: String,
    key_pair: ed25519::KeyPair,
    sign_in: Mutex<SignIn>,
    /// Whether the backend said the account was deleted or reset, after
    /// which nothing asks it again.
    gone: watch::Sender<Option<Gone>>,
    /// Whether the backend said this lexebot is too old.
    outdated: watch::Sender<bool>,
    /// Whether the account's log is of another epoch than the replica's: a
    /// later release reset the account's data, which only an update follows.
    reset: watch::Sender<bool>,
    /// Whether the backend refused the token for a route as out of its
    /// scope.
    scope_refused: watch::Sender<bool>,
    /// Whether the backend refused the key at sign-in as one it doesn't
    /// know.
    key_unknown: watch::Sender<bool>,
}

/// A token, and the backend's refusal of the key, if it refused it last.
#[derive(Default)]
struct SignIn {
    token: Option<Token>,
    refused: Option<Refusal>,
}

struct Token {
    token: String,
    /// Unix seconds.
    expires_at: u64,
}

/// The backend's refusal of the key at `/v1/auth`, after which the key isn't
/// offered again until `until`.
struct Refusal {
    /// Whether it refused the key as one it doesn't know.
    unknown: bool,
    /// What it said.
    why: String,
    until: Instant,
    /// How long it waits until then, at most.
    wait: Duration,
}

/// Why the backend refuses the account's keys for good.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Gone {
    Deleted,
    /// Reset by email, at `at` in unix seconds, if the backend said when.
    /// Its new secret makes new keys, which only a new login holds.
    Reset {
        at: Option<u64>,
    },
}

/// Reads as what became of the account: "was deleted", or "was reset on
/// November 18, 2026", in UTC.
impl fmt::Display for Gone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self::Reset { at } = self else {
            return f.write_str("was deleted");
        };
        let at = at.and_then(|at| i64::try_from(at).ok());
        match at.and_then(|at| jiff::Timestamp::from_second(at).ok()) {
            Some(at) => write!(f, "was reset on {}", at.strftime("%B %-d, %Y")),
            None => f.write_str("was reset"),
        }
    }
}

/// Why a call to the backend failed.
#[derive(Debug, thiserror::Error)]
pub enum BackendError {
    #[error("Request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("WebSocket failed: {0}")]
    WebSocket(#[from] tungstenite::Error),
    /// A WebSocket heard nothing, not even a pong, for too long.
    #[error("The backend went silent")]
    Silent,
    /// A local check stopped this attempt. An earlier POST can still land.
    #[error("The conditional append is no longer eligible")]
    NotSent,
    #[error("The backend sent more than {max} bytes")]
    TooLong { max: usize },
    #[error("The backend sent malformed JSON: {0}")]
    Malformed(#[from] serde_json::Error),
    /// It answered with a redirect, which `lexebot` doesn't follow, as the
    /// request's body would go wherever it names, in the clear if it says
    /// so.
    #[error(
        "The backend answered {0}, a redirect, which lexebot doesn't follow"
    )]
    Redirected(StatusCode),
    /// The backend's log doesn't read as a log.
    #[error("{0}")]
    Broken(String),
    /// It answered `status`, saying why if the body was lexe.bot's own
    /// `{ code, msg }`. Any other body, as a proxy's page, may echo an
    /// address or a header, so none of it is kept.
    #[error(
        "The backend answered {status}{}",
        BackendError::saying(.said.as_ref())
    )]
    Api {
        status: StatusCode,
        said: Option<(ErrorCode, String)>,
    },
    /// It closed a WebSocket for a reason, lexe.bot's `{ code, msg }` in a
    /// 1008 close frame.
    #[error("The backend closed the socket: {msg}")]
    Closed { code: ErrorCode, msg: String },
    /// It said the account was deleted, so nothing asks it again.
    #[error("The account was deleted")]
    AccountDeleted,
    /// It said the account was reset, at `at` if it said when, as the key's
    /// requests and sockets are then answered; nothing asks it again.
    #[error("The account was reset")]
    AccountReset { at: Option<u64> },
    /// It refused the key at `/v1/auth`, as one it doesn't know if
    /// `unknown`, after which the key isn't offered again for a while.
    #[error("The backend refused the key: {why}")]
    KeyRefused { unknown: bool, why: String },
    /// The log is of another epoch than the replica's: a later release
    /// reset the account's data, which only an update can follow.
    #[error(
        "This account was reset by a newer lexe.bot than this lexebot \
         knows: run `lexebot update`"
    )]
    OtherEpoch,
}

impl BackendError {
    /// Whether the same call may yet succeed, as when the network, the
    /// server or this home's credentials failed rather than the request.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Http(_)
            | Self::WebSocket(_)
            | Self::Silent
            | Self::TooLong { .. }
            | Self::Malformed(_)
            | Self::Redirected(_)
            | Self::Broken(_)
            | Self::Closed { .. }
            | Self::KeyRefused { .. } => true,
            Self::NotSent
            | Self::AccountDeleted
            | Self::AccountReset { .. }
            | Self::OtherEpoch => false,
            Self::Api { status, .. } =>
                status.is_server_error()
                    || matches!(
                        *status,
                        StatusCode::UNAUTHORIZED
                            | StatusCode::FORBIDDEN
                            | StatusCode::REQUEST_TIMEOUT
                            | StatusCode::TOO_MANY_REQUESTS
                    ),
        }
    }
}

impl BackendError {
    /// Whether the failure may pass while the request stands: the backend
    /// couldn't be reached, failed, or asked to be called later. A start
    /// waits these out.
    pub fn may_pass(&self) -> bool {
        match self {
            Self::Http(_) => true,
            Self::Api { status, .. } =>
                status.is_server_error()
                    || matches!(
                        *status,
                        StatusCode::REQUEST_TIMEOUT
                            | StatusCode::TOO_MANY_REQUESTS
                    ),
            _ => false,
        }
    }

    /// A truncated conflict response can lose the LogMoved code.
    pub(crate) fn may_be_log_moved(&self) -> bool {
        self.kind() == Some(BotErrorKind::LogMoved)
            || matches!(
                self,
                Self::Api {
                    status: StatusCode::CONFLICT,
                    said: None,
                }
            )
    }

    /// Whether the backend refused the key at `/v1/auth` as one it doesn't
    /// know: a 404 that says `NotFound`.
    pub fn is_unknown_key(&self) -> bool {
        matches!(self, Self::KeyRefused { unknown: true, .. })
    }

    /// Whether the backend said this lexebot is too old.
    pub fn is_too_old(&self) -> bool {
        self.kind() == Some(BotErrorKind::UpdateRequired)
    }

    /// The kind of error the backend answered, if it is one this version
    /// knows.
    pub fn kind(&self) -> Option<BotErrorKind> {
        match self {
            Self::Api {
                said: Some((code, _)),
                ..
            }
            | Self::Closed { code, .. } => BotErrorKind::from_code(*code),
            Self::AccountDeleted => Some(BotErrorKind::AccountDeleted),
            Self::AccountReset { .. } => Some(BotErrorKind::AccountReset),
            Self::OtherEpoch => Some(BotErrorKind::WrongEpoch),
            _ => None,
        }
    }

    /// Why the backend refuses the account's keys for good, if this says it
    /// does.
    pub fn gone(&self) -> Option<Gone> {
        match self {
            Self::AccountReset { at } => Some(Gone::Reset { at: *at }),
            _ => (self.kind() == Some(BotErrorKind::AccountDeleted))
                .then_some(Gone::Deleted),
        }
    }

    /// What an answer's status is shown with: lexe.bot's message, if it
    /// said one.
    fn saying(said: Option<&(ErrorCode, String)>) -> String {
        said.map_or_else(String::new, |(_, msg)| format!(": {msg}"))
    }

    /// The error of `code`, `msg` and `data`, as the backend answered them:
    /// a reset carries when it was.
    fn answered(
        code: ErrorCode,
        data: Option<ErrorData>,
        api: impl FnOnce() -> Self,
    ) -> Self {
        match BotErrorKind::from_code(code) {
            Some(BotErrorKind::AccountReset) => Self::AccountReset {
                at: data.and_then(|data| data.reset_at),
            },
            _ => api(),
        }
    }
}

impl From<Gone> for BackendError {
    fn from(gone: Gone) -> Self {
        match gone {
            Gone::Deleted => Self::AccountDeleted,
            Gone::Reset { at } => Self::AccountReset { at },
        }
    }
}

/// Why the backend refuses the account's keys for good, if `error` comes of
/// its saying so.
pub fn says_gone(error: &anyhow::Error) -> Option<Gone> {
    said(error).find_map(BackendError::gone)
}

/// Whether `error` comes of the backend's refusing the key as one it
/// doesn't know.
pub fn says_unknown_key(error: &anyhow::Error) -> bool {
    said(error).any(BackendError::is_unknown_key)
}

/// Whether `error` comes of the backend's saying this lexebot is too old.
pub fn says_too_old(error: &anyhow::Error) -> bool {
    says(error, BotErrorKind::UpdateRequired)
}

/// Whether `error` comes of the backend's answering `kind`.
fn says(error: &anyhow::Error, kind: BotErrorKind) -> bool {
    said(error).any(|e| e.kind() == Some(kind))
}

/// The backend's errors that `error` comes of.
fn said(error: &anyhow::Error) -> impl Iterator<Item = &BackendError> {
    error
        .chain()
        .filter_map(|e| e.downcast_ref::<BackendError>())
}

/// What `home/start` tells of the home's account: 409 `NoCredit` once it has
/// none left, else the home's provider, whose key the start may have
/// replaced, as for one lexerouter lost.
pub struct StartFunding {
    pub backend: Arc<Backend>,
    pub home: HomeId,
}

#[async_trait]
impl Funding for StartFunding {
    async fn probe(&self) -> Probe {
        match self.backend.home_start(self.home).await {
            Ok(started) => Probe::Funded(started.provider),
            Err(e) if e.kind() == Some(BotErrorKind::NoCredit) =>
                Probe::NoCredit,
            Err(e) => {
                tracing::warn!("Failed to ask the backend for credit: {e}");
                Probe::Unknown
            }
        }
    }
}

impl Backend {
    /// How long a token is asked to live.
    const TOKEN_LIFETIME_SECS: u32 = AuthRequest::MAX_LIFETIME_SECS;
    /// How long before it expires a token is replaced.
    const TOKEN_MARGIN_SECS: u64 = 60;
    pub(crate) const TIMEOUT: Duration = Duration::from_secs(30);
    /// The route shared by the startup probe and guarded writes.
    const APPEND_IF: &str = "/v1/log/append-if";
    /// The route of the outside route's key.
    const OUTSIDE: &str = "/v1/home/outside";
    /// How long a home waits to discover conditional append on startup.
    const APPEND_IF_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
    /// The longest a response may pause, which cuts a stalled blob before
    /// its longer time is up.
    const STALL: Duration = Duration::from_secs(30);
    /// The most a `log/read` body may take. A reader that gets more asks for
    /// fewer records, down to one, which always fits. Smaller in tests, which
    /// send more than this.
    pub const MAX_READ_BODY: usize = if cfg!(test) {
        2 * Self::MAX_ENTRY
    } else {
        32 * 1024 * 1024
    };
    /// The most a log entry may take as JSON: a sealed record of at most
    /// `MAX_RECORD_LEN` bytes, in base64, and its numbers.
    pub const MAX_ENTRY: usize = MAX_RECORD_LEN.div_ceil(3) * 4 + 256;
    /// The most a relay message may take: its header, and one Noise
    /// message, which is at most 65,535 bytes.
    pub const MAX_RELAY_MESSAGE: usize = 5 + 65_535;
    /// The most a vault's response may take: a sealed vault of at most
    /// `MAX_VAULT_LEN` bytes, in base64, and its version.
    const MAX_VAULT_BODY: usize = MAX_VAULT_LEN.div_ceil(3) * 4 + 256;
    /// The most any other response may take.
    const MAX_BODY: usize = 64 * 1024;
    /// The slowest a blob may come, in bytes a second: 1 Mbit/s.
    const BLOB_RATE: u64 = 125_000;

    pub fn new(url: &str, key_pair: ed25519::KeyPair) -> Self {
        Self {
            http: Self::http(),
            url: url.trim_end_matches('/').to_owned(),
            key_pair,
            sign_in: Mutex::default(),
            gone: watch::channel(None).0,
            outdated: watch::channel(false).0,
            reset: watch::channel(false).0,
            scope_refused: watch::channel(false).0,
            key_unknown: watch::channel(false).0,
        }
    }

    /// What this lexebot says it is, to the backend and to clients.
    pub fn software() -> Software {
        Software::this_build(Software::LEXEBOT, std::env::consts::OS)
    }

    /// The header that names this lexebot on each request.
    fn software_header() -> (&'static str, HeaderValue) {
        let software = Self::software().to_string();
        let software = HeaderValue::from_str(&software).expect("ASCII");
        (version::HEADER, software)
    }

    /// Signs in, as every call and socket does first.
    pub async fn sign_in(&self) -> Result<(), BackendError> {
        self.token().await.map(drop)
    }

    /// Resolves once the key the backend refused may be offered again, at
    /// once if it didn't refuse it.
    pub async fn refusal_over(&self) {
        let until = self.sign_in.lock().await.refused.as_ref().map(|r| r.until);
        if let Some(until) = until {
            tokio::time::sleep_until(until.into()).await;
        }
    }

    /// Resolves once the backend says the account was deleted or reset,
    /// after which nothing asks it again.
    pub async fn gone(&self) -> Gone {
        let mut gone = self.gone.subscribe();
        let gone = gone.wait_for(Option::is_some).await;
        gone.ok()
            .and_then(|gone| *gone)
            .expect("Waits for one while `self` holds the sender")
    }

    /// Notes that the account's log is of another epoch than the replica's.
    pub fn note_reset(&self) {
        self.reset.send_replace(true);
    }

    /// Resolves once the account's log turns out to be of another epoch than
    /// the replica's, as the log or the backend says.
    pub async fn reset(&self) {
        let mut reset = self.reset.subscribe();
        let _ = reset.wait_for(|reset| *reset).await;
    }

    /// Resolves once the backend refuses the token for a route as out of its
    /// scope, as it does an agent token for a machine home once the oldest
    /// `lexebot` it takes signs in with home keys.
    pub async fn scope_refused(&self) {
        let mut refused = self.scope_refused.subscribe();
        let _ = refused.wait_for(|refused| *refused).await;
    }

    /// Resolves once the backend refuses the key at sign-in as one it
    /// doesn't know, as a removed machine home's.
    pub async fn key_unknown(&self) {
        let mut unknown = self.key_unknown.subscribe();
        let _ = unknown.wait_for(|unknown| *unknown).await;
    }

    /// Resolves once the backend says this lexebot is too old.
    pub async fn outdated(&self) {
        let mut outdated = self.outdated.subscribe();
        let _ = outdated.wait_for(|outdated| *outdated).await;
    }

    /// What closing a socket with `frame` says: nothing, unless the backend
    /// closed it for a reason, as lexe.bot's `{ code, msg }` in a 1008.
    pub fn closed(
        &self,
        frame: Option<&CloseFrame>,
    ) -> Result<(), BackendError> {
        let reason = frame
            .filter(|frame| frame.code == CloseCode::Policy)
            .and_then(|frame| {
                serde_json::from_str::<ErrorResponse>(&frame.reason).ok()
            });
        let Some(ErrorResponse { code, msg, data }) = reason else {
            return Ok(());
        };
        let closed = || BackendError::Closed { code, msg };
        self.noted(Err(BackendError::answered(code, data, closed)))
    }

    /// The backend's URL, without a trailing slash. It holds no token.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The password's first step, which takes no key: how to stretch it.
    pub async fn login_start(
        url: &str,
        body: &LoginStartRequest,
    ) -> Result<LoginStartResponse, BackendError> {
        Self::post_public(url, "/v1/login/start", body).await
    }

    /// A sign-in by email's middle step, which takes no key: has the backend
    /// mail the address a code, once the password is its account's.
    pub async fn login_code(
        url: &str,
        body: &LoginCodeRequest,
    ) -> Result<FlowResponse, BackendError> {
        Self::post_public(url, "/v1/login/code", body).await
    }

    /// The password's second step, which takes no key: the account's sealed
    /// seeds, for the right auth secret.
    pub async fn login_finish(
        url: &str,
        body: &LoginFinishRequest,
    ) -> Result<LoginFinishResponse, BackendError> {
        Self::post_public(url, "/v1/login/finish", body).await
    }

    /// Opens an `attach` flow with its message 1, as a machine that has no
    /// account yet and takes no key.
    pub async fn attach_open(
        url: &str,
        write: &AttachWrite,
    ) -> Result<(), BackendError> {
        Self::post_public::<_, Empty>(url, "/v1/attach/1", write).await?;
        Ok(())
    }

    /// Message 2 of `flow`, which the backend waits up to
    /// [`AttachRead::WAIT_SECS`] for: none if it hasn't come by then. Takes
    /// no key. An error doesn't quote the URL, whose query names the flow.
    pub async fn attach_reply(
        url: &str,
        flow: AttachFlow,
    ) -> Result<Option<AttachMessage>, BackendError> {
        let base = url.trim_end_matches('/');
        let read = async {
            let query = AttachQuery { flow };
            let url = format!("{base}/v1/attach/2");
            let response = Self::http().get(url).query(&query).send().await?;
            Self::parse::<AttachRead>(response, Self::MAX_BODY).await
        };
        match read.await {
            Ok(read) => Ok(read.message),
            Err(BackendError::Http(e)) =>
                Err(BackendError::Http(e.without_url())),
            Err(e) => Err(e),
        }
    }

    /// Writes message 3 of an `attach` flow, the machine's answer. Takes no
    /// key.
    pub async fn attach_answer(
        url: &str,
        write: &AttachWrite,
    ) -> Result<(), BackendError> {
        Self::post_public::<_, Empty>(url, "/v1/attach/3", write).await?;
        Ok(())
    }

    /// Forgets home `home`, which then no longer counts against the
    /// account's quota; done if the backend has no such home, or no such
    /// route yet. Takes the account key.
    pub async fn delete_home(&self, home: HomeId) -> Result<(), BackendError> {
        let path = format!("/v1/homes/{home}");
        let none: &[(&str, &str)] = &[];
        let deleted = self
            .call::<_, IgnoredAny>(Method::DELETE, &path, &none, Self::MAX_BODY)
            .await;
        match deleted {
            // A success, whatever its body says, if anything.
            Ok(_) | Err(BackendError::Malformed(_)) => Ok(()),
            Err(BackendError::Api { status, .. })
                if status == StatusCode::NOT_FOUND
                    || status == StatusCode::METHOD_NOT_ALLOWED =>
                Ok(()),
            Err(e) => Err(e),
        }
    }

    /// The account its key signs in to. Takes the account key.
    pub async fn account(&self) -> Result<Account, BackendError> {
        let none: &[(&str, &str)] = &[];
        self.call(Method::GET, "/v1/account", &none, Self::MAX_BODY)
            .await
    }

    /// Tells the backend of home `home`, or renames it. Takes the account
    /// key.
    pub async fn put_home(
        &self,
        home: HomeId,
        body: &PutHomeRequest,
    ) -> Result<HomeStatus, BackendError> {
        let path = format!("/v1/homes/{home}");
        self.call(Method::PUT, &path, body, Self::MAX_BODY).await
    }

    /// Appends `records`, written in the log's epoch `epoch`.
    pub async fn append(
        &self,
        epoch: u32,
        records: Vec<SealedRecord>,
    ) -> Result<AppendResponse, BackendError> {
        let body = AppendRequest { epoch, records };
        self.call(Method::POST, "/v1/log/append", &body, Self::MAX_BODY)
            .await
    }

    /// Probes the conditional append route. Only a 404 confirms absence.
    pub(crate) async fn supports_append_if(
        &self,
    ) -> Result<bool, BackendError> {
        let url = format!("{}{}", self.url, Self::APPEND_IF);
        let start = Instant::now();
        let reply = self
            .http
            .head(url)
            .timeout(Self::APPEND_IF_PROBE_TIMEOUT)
            .send()
            .await
            .map_err(reqwest::Error::without_url)?;
        let status = reply.status();
        let allow = reply
            .headers()
            .get(header::ALLOW)
            .and_then(|v| v.to_str().ok());
        let supported = match status {
            StatusCode::NOT_FOUND => false,
            StatusCode::METHOD_NOT_ALLOWED
                if allow.is_some_and(|v| {
                    v.split(',').any(|method| method.trim() == "POST")
                }) =>
                true,
            _ => return Err(BackendError::Api { status, said: None }),
        };
        let writer = if supported { "conditional" } else { "ordinary" };
        tracing::info!(
            ?status,
            ?allow,
            elapsed_ms = start.elapsed().as_millis() as u64,
            "Starting the {writer} writer after the append-if probe"
        );
        Ok(supported)
    }

    /// Appends at the checked log end, while the caller still permits it.
    pub(crate) async fn append_if(
        &self,
        body: &AppendIfRequest,
        eligible: impl Fn() -> bool,
    ) -> Result<AppendResponse, BackendError> {
        self.call_if(
            Method::POST,
            Self::APPEND_IF,
            body,
            Self::MAX_BODY,
            eligible,
        )
        .await
    }

    /// The records after `after`, at most `limit` of them, in a body of at
    /// most [`Self::MAX_READ_BODY`] bytes.
    pub async fn read(
        &self,
        after: u64,
        limit: u32,
    ) -> Result<ReadResponse, BackendError> {
        let query = ReadQuery { after, limit };
        let max = Self::MAX_READ_BODY;
        self.call(Method::GET, "/v1/log/read", &query, max).await
    }

    /// The live log: every record after `after`, then each one appended,
    /// each a message of at most [`Self::MAX_ENTRY`] bytes.
    pub async fn live(&self, after: u64) -> Result<WebSocket, BackendError> {
        let token = self.token().await?;
        let start = LiveStart {
            token,
            after,
            client: Some(Self::software()),
        };
        self.websocket("/v1/log/live", &start, Self::MAX_ENTRY)
            .await
    }

    pub async fn home_start(
        &self,
        home: HomeId,
    ) -> Result<HomeStartResponse, BackendError> {
        let body = HomeStartRequest { home };
        self.call(Method::POST, "/v1/home/start", &body, Self::MAX_BODY)
            .await
    }

    /// Leaves an alarm at `at`, unix seconds, or clears it.
    pub async fn set_alarm(
        &self,
        home: HomeId,
        at: Option<u64>,
    ) -> Result<(), BackendError> {
        let body = AlarmRequest { home, at };
        let _: serde_json::Value = self
            .call(Method::PUT, "/v1/home/alarm", &body, Self::MAX_BODY)
            .await?;
        Ok(())
    }

    pub async fn report_usage(
        &self,
        report: &UsageReport,
    ) -> Result<(), BackendError> {
        let _: serde_json::Value = self
            .call(Method::POST, "/v1/home/usage", report, Self::MAX_BODY)
            .await?;
        Ok(())
    }

    /// Reports how long the home's start took.
    pub async fn report_timings(
        &self,
        timings: &StartTimings,
    ) -> Result<(), BackendError> {
        let _: serde_json::Value = self
            .call(Method::POST, "/v1/home/timings", timings, Self::MAX_BODY)
            .await?;
        Ok(())
    }

    /// Reports a model request whose answer began late or never.
    pub async fn report_slow(
        &self,
        slow: &SlowRequest,
    ) -> Result<(), BackendError> {
        let _: serde_json::Value = self
            .call(Method::POST, "/v1/home/slow", slow, Self::MAX_BODY)
            .await?;
        Ok(())
    }

    /// Says the home is busy, so that its desktop doesn't sleep idle, and
    /// whether it is `working` ([`BusyRequest::working`]).
    pub async fn report_busy(
        &self,
        home: HomeId,
        working: bool,
    ) -> Result<(), BackendError> {
        let body = BusyRequest {
            home,
            working: Some(working),
        };
        let _: serde_json::Value = self
            .call(Method::PUT, "/v1/home/busy", &body, Self::MAX_BODY)
            .await?;
        Ok(())
    }

    /// Opens a connect flow at the backend, which the provider's redirect
    /// will name by `state`.
    pub async fn home_connect(
        &self,
        home: HomeId,
        state: &str,
    ) -> Result<HomeConnectResponse, BackendError> {
        let body = HomeConnectRequest {
            home,
            state: state.to_owned(),
        };
        self.call(Method::POST, "/v1/home/connect", &body, Self::MAX_BODY)
            .await
    }

    /// What the provider's redirect brought for the flow of `state`, once
    /// it came. An error doesn't quote the URL, whose query has the state.
    pub async fn connect_return(
        &self,
        home: HomeId,
        state: &str,
    ) -> Result<Option<ConnectReturn>, BackendError> {
        let query = HomeConnectQuery {
            home,
            state: state.to_owned(),
        };
        let path = "/v1/home/connect";
        let polled = self.call(Method::GET, path, &query, Self::MAX_BODY).await;
        polled.map_err(|e| match e {
            BackendError::Http(e) => BackendError::Http(e.without_url()),
            e => e,
        })
    }

    /// Asks for the home's key for the outside route, to pay for a request
    /// of the size that `request` gives.
    pub async fn outside_key(
        &self,
        request: &OutsideKeyRequest,
    ) -> Result<OutsideKeyResponse, BackendError> {
        let max = Self::MAX_BODY;
        self.call(Method::POST, Self::OUTSIDE, request, max).await
    }

    /// Gives back the share of the account's credit that the home's key for
    /// the outside route holds.
    pub async fn give_back_outside_key(
        &self,
        home: HomeId,
    ) -> Result<(), BackendError> {
        let query = HomeQuery { home };
        let max = Self::MAX_BODY;
        let given_back = self
            .call::<_, IgnoredAny>(Method::DELETE, Self::OUTSIDE, &query, max)
            .await;
        match given_back {
            // A success, whatever its body says, if anything.
            Ok(_) | Err(BackendError::Malformed(_)) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// The home's vault, as last written.
    pub async fn vault(
        &self,
        home: HomeId,
    ) -> Result<VaultResponse, BackendError> {
        let query = HomeQuery { home };
        let max = Self::MAX_VAULT_BODY;
        self.call(Method::GET, "/v1/home/vault", &query, max).await
    }

    /// Writes the home's vault's next version; 409 `Conflict` if another
    /// write came first.
    pub async fn put_vault(
        &self,
        body: &PutVaultRequest,
    ) -> Result<(), BackendError> {
        let _: serde_json::Value = self
            .call(Method::PUT, "/v1/home/vault", body, Self::MAX_BODY)
            .await?;
        Ok(())
    }

    /// The sealed blob `hash`, of at most [`MAX_BLOB_LEN`] bytes, whose
    /// plaintext is `size` bytes. Its time is [`Self::TIMEOUT`] and as long
    /// again as its body takes at [`Self::BLOB_RATE`]. A token refused as
    /// expired is replaced once.
    pub async fn blob(
        &self,
        hash: &BlobHash,
        size: u64,
    ) -> Result<Vec<u8>, BackendError> {
        // Sealing adds far less than the plaintext's own size.
        let sealed = size.saturating_mul(2).min(MAX_BLOB_LEN as u64);
        let timeout = Self::TIMEOUT
            + Duration::from_secs(sealed.div_ceil(Self::BLOB_RATE));
        let path = format!("/v1/blob/{hash}");
        let mut result = self.blob_once(&path, timeout).await;
        if let Err(BackendError::Api {
            status: StatusCode::UNAUTHORIZED,
            ..
        }) = result
        {
            self.sign_in.lock().await.token = None;
            result = self.blob_once(&path, timeout).await;
        }
        result
    }

    /// Uploads `sealed`, in [`Self::TIMEOUT`] and as long again as its body
    /// takes at [`Self::BLOB_RATE`]. The backend checks that its hash names
    /// it, and keeps one blob of a hash. A token refused as expired is
    /// replaced once.
    pub async fn put_blob(
        &self,
        sealed: &SealedBlob,
    ) -> Result<(), BackendError> {
        let len = sealed.data.len() as u64;
        let timeout =
            Self::TIMEOUT + Duration::from_secs(len.div_ceil(Self::BLOB_RATE));
        let path = format!("/v1/blob/{}", sealed.hash);
        let mut result = self.put_blob_once(&path, sealed, timeout).await;
        if let Err(BackendError::Api {
            status: StatusCode::UNAUTHORIZED,
            ..
        }) = result
        {
            self.sign_in.lock().await.token = None;
            result = self.put_blob_once(&path, sealed, timeout).await;
        }
        result
    }

    async fn put_blob_once(
        &self,
        path: &str,
        sealed: &SealedBlob,
        timeout: Duration,
    ) -> Result<(), BackendError> {
        let token = self.token().await?;
        let base = &self.url;
        let request = self.http.put(format!("{base}{path}"));
        let request = request.bearer_auth(token).timeout(timeout);
        let response = request.body(sealed.data.clone()).send().await?;
        let parsed = Self::parse::<serde_json::Value>(response, Self::MAX_BODY);
        self.noted(parsed.await).map(drop)
    }

    async fn blob_once(
        &self,
        path: &str,
        timeout: Duration,
    ) -> Result<Vec<u8>, BackendError> {
        let token = self.token().await?;
        let base = &self.url;
        let request = self.http.get(format!("{base}{path}"));
        let request = request.bearer_auth(token).timeout(timeout);
        let response = request.send().await?;
        if !response.status().is_success() {
            return self.noted(Err(Self::refusal(response).await));
        }
        Self::body(response, MAX_BLOB_LEN).await
    }

    /// The relay's home end, each of whose messages is at most
    /// [`Self::MAX_RELAY_MESSAGE`] bytes.
    pub async fn relay(&self, home: HomeId) -> Result<WebSocket, BackendError> {
        let token = self.token().await?;
        let path = format!("/v1/relay/home?home={home}");
        let first = TokenMessage {
            token,
            client: Some(Self::software()),
        };
        self.websocket(&path, &first, Self::MAX_RELAY_MESSAGE).await
    }

    /// Calls a route with a bearer token, as JSON both ways, with `body` as
    /// the query of a `GET`, taking a response of at most `max` bytes. A
    /// token refused as expired is replaced once.
    async fn call<B: Serialize, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
        max: usize,
    ) -> Result<R, BackendError> {
        self.call_if(method, path, body, max, || true).await
    }

    async fn call_if<B: Serialize, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
        max: usize,
        eligible: impl Fn() -> bool,
    ) -> Result<R, BackendError> {
        let mut result = self
            .call_once(method.clone(), path, body, max, &eligible)
            .await;
        if let Err(BackendError::Api {
            status: StatusCode::UNAUTHORIZED,
            ..
        }) = result
        {
            self.sign_in.lock().await.token = None;
            result = self.call_once(method, path, body, max, &eligible).await;
        }
        result
    }

    async fn call_once<B: Serialize, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
        max: usize,
        eligible: &impl Fn() -> bool,
    ) -> Result<R, BackendError> {
        let token = self.token().await?;
        let base = &self.url;
        let url = format!("{base}{path}");
        let request = self.http.request(method.clone(), url).bearer_auth(token);
        let request = match method {
            Method::GET | Method::DELETE => request.query(body),
            _ => request.json(body),
        };
        // Getting a token can wait, including on the retry after a 401.
        if !eligible() {
            return Err(BackendError::NotSent);
        }
        self.noted(Self::parse(request.send().await?, max).await)
    }

    /// Posts `body` to the route at `path` of the backend at `url`, which
    /// takes no token.
    async fn post_public<B: Serialize, R: DeserializeOwned>(
        url: &str,
        path: &str,
        body: &B,
    ) -> Result<R, BackendError> {
        let base = url.trim_end_matches('/');
        let url = format!("{base}{path}");
        let response = Self::http().post(url).json(body).send().await?;
        Self::parse(response, Self::MAX_BODY).await
    }

    /// A client whose every request names this lexebot.
    fn http() -> reqwest::Client {
        let (name, software) = Self::software_header();
        let mut headers = HeaderMap::new();
        headers.insert(name, software);
        reqwest::Client::builder()
            .default_headers(headers)
            .timeout(Self::TIMEOUT)
            .read_timeout(Self::STALL)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("A client with a timeout builds")
    }

    /// A bearer token with at least a minute left. Every call and socket
    /// takes one, so none asks the backend once it says the account was
    /// deleted or reset, nor while a [`Refusal`] of the key holds.
    async fn token(&self) -> Result<String, BackendError> {
        if let Some(gone) = *self.gone.borrow() {
            return Err(gone.into());
        }
        let mut sign_in = self.sign_in.lock().await;
        let now = time::now_secs();
        if let Some(token) = &sign_in.token
            && token.expires_at > now + Self::TOKEN_MARGIN_SECS
        {
            return Ok(token.token.clone());
        }
        if let Some(refused) = &sign_in.refused
            && Instant::now() < refused.until
        {
            return Err(refused.error());
        }
        let payload = SignedPayload::Auth(AuthRequest {
            pk: *self.key_pair.public_key(),
            issued_at: now,
            lifetime_secs: Self::TOKEN_LIFETIME_SECS,
        });
        let signed = SignedRequest::sign(&self.key_pair, &payload);
        let base = &self.url;
        let url = format!("{base}/v1/auth");
        let response = self.http.post(url).json(&signed).send().await?;
        let auth = Self::parse::<AuthResponse>(response, Self::MAX_BODY).await;
        let auth = match self.noted(auth) {
            Err(BackendError::Api { status, said })
                if matches!(
                    status,
                    StatusCode::UNAUTHORIZED
                        | StatusCode::FORBIDDEN
                        | StatusCode::NOT_FOUND
                ) =>
            {
                let kind = said
                    .as_ref()
                    .and_then(|(code, _)| BotErrorKind::from_code(*code));
                let unknown = status == StatusCode::NOT_FOUND
                    && kind == Some(BotErrorKind::NotFound);
                if unknown {
                    self.key_unknown.send_replace(true);
                }
                let why =
                    format!("{status}{}", BackendError::saying(said.as_ref()));
                let last = sign_in.refused.as_ref();
                let refused = Refusal::at(Instant::now(), last, unknown, why);
                let error = refused.error();
                sign_in.refused = Some(refused);
                return Err(error);
            }
            auth => auth?,
        };
        sign_in.refused = None;
        let fresh = Token {
            token: auth.token,
            expires_at: auth.expires_at,
        };
        Ok(sign_in.token.insert(fresh).token.clone())
    }

    /// `result`, once it notes whether the backend said the account was
    /// deleted or reset, this lexebot too old, or the log of another epoch.
    fn noted<R>(
        &self,
        result: Result<R, BackendError>,
    ) -> Result<R, BackendError> {
        let error = result.as_ref().err();
        if let Some(gone) = error.and_then(BackendError::gone) {
            self.gone.send_replace(Some(gone));
        }
        match error.and_then(BackendError::kind) {
            Some(BotErrorKind::UpdateRequired) => {
                self.outdated.send_replace(true);
            }
            Some(BotErrorKind::WrongEpoch) => self.note_reset(),
            Some(BotErrorKind::InsufficientScope) => {
                self.scope_refused.send_replace(true);
            }
            _ => (),
        }
        result
    }

    /// `response`'s JSON, if it succeeded and its body is at most `max`
    /// bytes, or the error it carries. A 204 reads as `null`.
    async fn parse<R: DeserializeOwned>(
        response: reqwest::Response,
        max: usize,
    ) -> Result<R, BackendError> {
        let status = response.status();
        if status == StatusCode::NO_CONTENT {
            return Ok(serde_json::from_slice(b"null")?);
        }
        if status.is_success() {
            let body = Self::body(response, max).await?;
            return Ok(serde_json::from_slice(&body)?);
        }
        Err(Self::refusal(response).await)
    }

    /// The error that `response`, which didn't succeed, carries.
    async fn refusal(response: reqwest::Response) -> BackendError {
        let status = response.status();
        // Its body may name where it redirects to.
        if status.is_redirection() {
            return BackendError::Redirected(status);
        }
        // An error too long to take still has its status.
        let body = Self::body(response, Self::MAX_BODY).await;
        let body = body.unwrap_or_default();
        let Ok(ErrorResponse { code, msg, data }) =
            serde_json::from_slice(&body)
        else {
            return BackendError::Api { status, said: None };
        };
        let api = || BackendError::Api {
            status,
            said: Some((code, msg)),
        };
        BackendError::answered(code, data, api)
    }

    /// `response`'s body, unless it is longer than `max` bytes, which is
    /// refused as soon as it shows.
    pub(crate) async fn body(
        mut response: reqwest::Response,
        max: usize,
    ) -> Result<Vec<u8>, BackendError> {
        let too_long = BackendError::TooLong { max };
        if response
            .content_length()
            .is_some_and(|len| len > max as u64)
        {
            return Err(too_long);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if body.len() + chunk.len() > max {
                return Err(too_long);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }

    /// Opens the WebSocket at `path`, sending `first` as its first message,
    /// and taking messages of at most `max` bytes.
    async fn websocket(
        &self,
        path: &str,
        first: &impl Serialize,
        max: usize,
    ) -> Result<WebSocket, BackendError> {
        let url = match self.url.strip_prefix("http") {
            Some(rest) => format!("ws{rest}{path}"),
            None => {
                let base = &self.url;
                format!("{base}{path}")
            }
        };
        let mut request = url.into_client_request()?;
        let (name, software) = Self::software_header();
        request.headers_mut().insert(name, software);
        let config = WebSocketConfig::default()
            .max_message_size(Some(max))
            .max_frame_size(Some(max));
        let (mut socket, _) = tokio_tungstenite::connect_async_with_config(
            request,
            Some(config),
            false,
        )
        .await?;
        let first = serde_json::to_string(first).expect("Serializes");
        socket.send(tungstenite::Message::text(first)).await?;
        Ok(socket)
    }
}

impl Refusal {
    /// How long the key waits after a first refusal. After each refusal
    /// that follows, it waits twice as long, up to `MAX_WAIT`: a deleted
    /// account's keys are refused for good, and its machine asks on. Each
    /// wait lasts a random time from half that to all of it, so that homes
    /// refused together offer their keys again apart.
    const FIRST_WAIT: Duration = if cfg!(test) {
        Duration::from_millis(10)
    } else {
        Duration::from_secs(30)
    };
    const MAX_WAIT: Duration = if cfg!(test) {
        Duration::from_millis(40)
    } else {
        Duration::from_secs(15 * 60)
    };

    /// A refusal at `now`, for `why`, after `last`, if the key was refused
    /// last.
    fn at(
        now: Instant,
        last: Option<&Self>,
        unknown: bool,
        why: String,
    ) -> Self {
        let wait = last.map_or(Self::FIRST_WAIT, |last| {
            (last.wait * 2).min(Self::MAX_WAIT)
        });
        Self {
            unknown,
            why,
            until: now + Backoff::jittered(wait),
            wait,
        }
    }

    /// What a call fails with until it is over.
    fn error(&self) -> BackendError {
        BackendError::KeyRefused {
            unknown: self.unknown,
            why: self.why.clone(),
        }
    }
}

/// Waits between tries of something that keeps failing, in steps from its
/// first wait, twice as long each time up to its longest. Each wait lasts a
/// random time from half its step to all of it, so that homes that failed
/// together try again apart. After its longest without a wait, it starts
/// short again.
pub struct Backoff {
    first: Duration,
    max: Duration,
    step: Duration,
    /// When the last wait ended.
    last: Instant,
}

impl Backoff {
    /// From a quarter of a second up to 30 seconds.
    pub fn new() -> Self {
        Self::between(Duration::from_millis(250), Duration::from_secs(30))
    }

    /// From `first` up to `max`.
    pub fn between(first: Duration, max: Duration) -> Self {
        Self {
            first,
            max,
            step: first,
            last: Instant::now(),
        }
    }

    pub async fn wait(&mut self) {
        if self.last.elapsed() > self.max {
            self.step = self.first;
        }
        tokio::time::sleep(Self::jittered(self.step)).await;
        self.step = (self.step * 2).min(self.max);
        self.last = Instant::now();
    }

    /// A random time from half of `step` to all of it.
    fn jittered(step: Duration) -> Duration {
        let half = step / 2;
        half + half.mul_f64(SysRng::new().gen_f64())
    }
}

/// Says at warn why the backend can't be reached, without flooding the
/// log: an error at once, the same one again only once a minute, and any
/// once the backend has been reached since.
pub struct Unreachable {
    /// What reaches it, such as "the relay".
    what: &'static str,
    url: String,
    /// The last error said, and when.
    said: Option<(String, Instant)>,
}

impl Unreachable {
    const EVERY: Duration = Duration::from_secs(60);

    /// For `what` reaching `backend`.
    pub fn new(what: &'static str, backend: &Backend) -> Self {
        Self {
            what,
            url: backend.url().to_owned(),
            said: None,
        }
    }

    /// Says why reaching the backend failed, unless it said so lately.
    pub fn failed(&mut self, error: &BackendError) {
        if let Some(line) = self.line(&error.to_string(), Instant::now()) {
            tracing::warn!("{line}");
        }
    }

    /// The backend was reached: the next error is said at once.
    pub fn reached(&mut self) {
        self.said = None;
    }

    /// The line that says `error` at `now`, if it is to be said.
    fn line(&mut self, error: &str, now: Instant) -> Option<String> {
        let lately = self.said.as_ref().is_some_and(|(said, at)| {
            said == error && now.duration_since(*at) < Self::EVERY
        });
        if lately {
            return None;
        }
        self.said = Some((error.to_owned(), now));
        let Self { what, url, .. } = self;
        Some(format!(
            "Reaching the backend at {url} for {what} failed: {error}"
        ))
    }
}

/// Paces a socket's pings, and finds the socket silent at the second ping
/// in a row with nothing heard since the ping before. A pause of this
/// process delays the pings, and after it only one comes late, the next a
/// period later, by when a message that waited out the pause is heard. So
/// a pause counts as one missed ping at most, however long it lasts.
pub struct Pings {
    pings: Interval,
    /// Pings since the socket was last heard.
    unheard: u8,
}

impl Pings {
    /// Every `period`, the first at once. The socket's opening counts as
    /// heard.
    pub fn every(period: Duration) -> Self {
        let mut pings = tokio::time::interval(period);
        pings.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Self { pings, unheard: 0 }
    }

    /// Notes that the socket sent something, a pong included.
    pub fn heard(&mut self) {
        self.unheard = 0;
    }

    /// Returns once a ping is due, or fails with [`BackendError::Silent`]
    /// at the second in a row with nothing heard. Cancel-safe.
    pub async fn due(&mut self) -> Result<(), BackendError> {
        self.pings.tick().await;
        self.unheard += 1;
        if self.unheard > 2 {
            return Err(BackendError::Silent);
        }
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use std::{
        cell::Cell,
        collections::BTreeSet,
        iter,
        sync::atomic::{AtomicUsize, Ordering},
    };

    use futures_util::FutureExt;
    use lexe_bot_core::ids::AccountNumber;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;
    use crate::test_utils::backend as fake;

    /// An unanswered HEAD returns a retryable error within the probe budget.
    #[tokio::test]
    async fn an_unanswered_append_if_probe_can_be_retried() {
        crate::install_crypto();
        let fake = fake::FakeBackend::start().await;
        let backend =
            Backend::new(&fake.url, ed25519::KeyPair::from_seed(&[1; 32]));
        let held = fake.hold_append_if_probe();
        let answer = backend.supports_append_if();
        tokio::pin!(answer);
        tokio::select! {
            seen = held => seen.unwrap(),
            _ = &mut answer => panic!("Probe ended before HEAD reached the router"),
        }
        // Let loopback I/O reach the router before time can advance.
        tokio::time::pause();
        let bound = Backend::APPEND_IF_PROBE_TIMEOUT + Duration::from_secs(1);
        let error = tokio::time::timeout(bound, answer)
            .await
            .unwrap()
            .unwrap_err();
        assert!(error.may_pass());
    }

    #[tokio::test]
    async fn a_conditional_append_checks_after_the_first_token_wait() {
        crate::install_crypto();
        let fake = fake::FakeBackend::start().await;
        let key = ed25519::KeyPair::from_seed(&[1; 32]);
        let backend = Backend::new(&fake.url, key);
        let request = AppendIfRequest {
            epoch: 0,
            after: 0,
            records: vec![SealedRecord(vec![1])],
        };
        let eligible = Cell::new(true);
        fake.hold_append_refresh();
        let withdraw = async {
            tokio::time::timeout(Duration::from_secs(10), fake.wait_held())
                .await
                .unwrap();
            eligible.set(false);
            fake.release();
        };
        let send = backend.append_if(&request, || eligible.get());
        let (reply, ()) = tokio::join!(send, withdraw);
        assert!(matches!(reply, Err(BackendError::NotSent)));
        assert!(fake.guarded_calls().is_empty());
    }

    /// A redirect is an error naming its status, and the request, the auth
    /// secret's in login, goes nowhere else.
    #[tokio::test]
    async fn redirects_arent_followed() {
        /// Answers one request on `listener` with `head`.
        async fn answer(listener: TcpListener, head: String) {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = stream.read(&mut [0; 4096]).await;
            let response = format!(
                "{head}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
        crate::install_crypto();
        let elsewhere = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = elsewhere.local_addr().unwrap();
        let redirecting = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", redirecting.local_addr().unwrap());
        let head = format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: \
             http://{target}/v1/login/start?secret=1"
        );
        tokio::spawn(answer(redirecting, head));
        let elsewhere = tokio::spawn(answer(
            elsewhere,
            "HTTP/1.1 500 Internal Server Error".to_owned(),
        ));

        let account = AccountNumber::new(1_234_567_894).unwrap();
        let start = LoginStartRequest::Account(account);
        let refused = Backend::login_start(&url, &start).await.err();
        let Some(BackendError::Redirected(status)) = refused else {
            panic!("Not refused: {refused:?}");
        };
        assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
        assert!(!elsewhere.is_finished());
        elsewhere.abort();
    }

    /// A refused key waits twice as long after each refusal that follows
    /// another, up to the longest wait, each wait cut short at random by up
    /// to half.
    #[test]
    fn refusals_wait_ever_longer() {
        let now = Instant::now();
        let mut last = None::<Refusal>;
        let waits = (0..6)
            .map(|_| {
                let refused =
                    Refusal::at(now, last.as_ref(), true, String::new());
                let (waited, wait) = (refused.until - now, refused.wait);
                assert!(wait / 2 <= waited && waited <= wait, "{waited:?}");
                last.insert(refused).wait.as_millis()
            })
            .collect::<Vec<_>>();
        assert_eq!(waits, [10, 20, 40, 40, 40, 40]);
    }

    /// Each wait lasts a random time from half its step to all of it, the
    /// steps doubling up to the longest, and after the longest without a
    /// wait the steps start short again. The clock is tokio's, paused.
    #[tokio::test(start_paused = true)]
    async fn backoff_waits_at_random_within_its_step() {
        let first = Duration::from_secs(1);
        let max = Duration::from_secs(8);
        let mut backoff = Backoff::between(first, max);
        let steps = [1, 2, 4].into_iter().chain(iter::repeat_n(8, 200));
        let mut waits = BTreeSet::new();
        for step in steps.map(Duration::from_secs) {
            let start = tokio::time::Instant::now();
            backoff.wait().await;
            let waited = start.elapsed();
            assert!(step / 2 <= waited && waited <= step, "{waited:?}");
            waits.insert(waited);
        }
        assert!(waits.len() > 1, "{waits:?}");

        backoff.last = Instant::now().checked_sub(max * 2).unwrap();
        let start = tokio::time::Instant::now();
        backoff.wait().await;
        assert!(start.elapsed() <= first);
    }

    /// A socket that sends nothing, not even a pong, is silent at the
    /// second ping in a row that finds nothing heard. The clock is tokio's,
    /// paused.
    #[tokio::test(start_paused = true)]
    async fn a_socket_silent_for_two_pings_is_dropped() {
        let period = Duration::from_secs(1);
        let mut pings = Pings::every(period);
        pings.due().await.unwrap();
        pings.heard();
        let heard = tokio::time::Instant::now();

        // The first ping since finds the socket heard, the next two not.
        pings.due().await.unwrap();
        pings.due().await.unwrap();
        let silent = pings.due().await;
        assert!(matches!(silent, Err(BackendError::Silent)), "{silent:?}");
        assert_eq!(heard.elapsed(), 3 * period);
    }

    /// A pause of this process past two periods, with the socket's pong
    /// waiting through it, keeps the socket however often a `select!` takes
    /// a due ping before the pong: one ping is due late, and the next only
    /// a period later. The clock is tokio's, paused.
    #[tokio::test(start_paused = true)]
    async fn a_pause_counts_as_one_missed_ping() {
        let period = Duration::from_secs(1);
        let mut pings = Pings::every(period);
        pings.due().await.unwrap();

        tokio::time::advance(3 * period).await;
        while let Some(due) = pings.due().now_or_never() {
            due.unwrap();
        }
        pings.heard();
        let start = tokio::time::Instant::now();
        pings.due().await.unwrap();
        assert_eq!(start.elapsed(), period);
    }

    /// Once the backend says the account was deleted or reset, every call
    /// and socket fails at once with what it said, asking it nothing more.
    #[tokio::test]
    async fn a_gone_account_is_asked_nothing_more() {
        let deleted = ErrorResponse::new(BotErrorKind::AccountDeleted, "No");
        let at = 1_795_000_000;
        let cases = [
            (deleted, Gone::Deleted),
            (fake::account_reset(at), Gone::Reset { at: Some(at) }),
        ];
        for (refusal, gone) in cases {
            let (backend, asked) = answering("410 Gone", refusal).await;
            let error = backend.account().await.unwrap_err();
            assert_eq!(error.gone(), Some(gone));
            assert_eq!(asked.load(Ordering::SeqCst), 1);
            assert_eq!(backend.gone().now_or_never(), Some(gone));

            let error = backend.account().await.unwrap_err();
            assert_eq!(error.gone(), Some(gone));
            let error = backend.live(0).await.err().unwrap();
            assert_eq!(error.gone(), Some(gone));
            assert!(!error.is_transient());
            assert_eq!(asked.load(Ordering::SeqCst), 1);
        }
    }

    /// Once the backend refuses the key, every call and socket fails at
    /// once, offering it nothing, until the refusal's wait is over.
    #[tokio::test]
    async fn a_refused_key_is_offered_again_only_later() {
        let refusal = ErrorResponse::new(BotErrorKind::NotFound, "No");
        let (backend, asked) = answering("404 Not Found", refusal).await;
        let refused = |error: BackendError| {
            assert!(error.is_unknown_key(), "{error}");
        };
        refused(backend.account().await.unwrap_err());
        refused(backend.account().await.unwrap_err());
        refused(backend.live(0).await.err().unwrap());
        assert_eq!(asked.load(Ordering::SeqCst), 1);

        backend.refusal_over().await;
        refused(backend.account().await.unwrap_err());
        assert_eq!(asked.load(Ordering::SeqCst), 2);

        // A 404 that doesn't say `NotFound` refuses the key, but not as one
        // the backend doesn't know.
        let refusal = ErrorResponse::new(BotErrorKind::General, "No");
        let (backend, _) = answering("404 Not Found", refusal).await;
        let error = backend.account().await.unwrap_err();
        assert!(matches!(error, BackendError::KeyRefused { .. }), "{error}");
        assert!(!error.is_unknown_key(), "{error}");
    }

    /// A backend that answers each request `status` with `refusal`, and how
    /// many requests it was asked.
    async fn answering(
        status: &'static str,
        refusal: ErrorResponse,
    ) -> (Backend, Arc<AtomicUsize>) {
        crate::install_crypto();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = asked.clone();
        tokio::spawn(async move {
            let body = serde_json::to_string(&refusal).unwrap();
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                counted.fetch_add(1, Ordering::SeqCst);
                let _ = stream.read(&mut [0; 4096]).await;
                let len = body.len();
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n\
                     Content-Length: {len}\r\nConnection: close\r\n\r\n{body}"
                );
                stream.write_all(response.as_bytes()).await.unwrap();
            }
        });
        let key_pair = ed25519::KeyPair::from_seed(&[1; 32]);
        (Backend::new(&url, key_pair), asked)
    }

    /// A deleted or reset account reads as what became of it, a reset with
    /// its day in UTC, as the client's notices write it.
    #[test]
    fn gone_reads_as_what_became_of_the_account() {
        let reset = |at| Gone::Reset { at };
        let cases = [
            (Gone::Deleted, "was deleted"),
            (reset(Some(1_795_000_000)), "was reset on November 18, 2026"),
            (reset(Some(951_782_400)), "was reset on February 29, 2000"),
            (reset(Some(1_798_675_199)), "was reset on December 30, 2026"),
            (reset(Some(u64::MAX)), "was reset"),
            (reset(None), "was reset"),
        ];
        for (gone, said) in cases {
            assert_eq!(gone.to_string(), said, "{gone:?}");
        }
    }

    /// A socket the backend closed with lexe.bot's `{ code, msg }` in a 1008
    /// says why, and notes a deleted or reset account; any other close says
    /// nothing.
    #[test]
    fn closes_say_why() {
        let backend = Backend::new(
            "https://app.lexe.bot",
            ed25519::KeyPair::from_seed(&[1; 32]),
        );
        let frame = |code, reason: String| CloseFrame {
            code,
            reason: reason.into(),
        };
        let reason = |refusal| serde_json::to_string(&refusal).unwrap();
        let refusal = |kind| reason(ErrorResponse::new(kind, "Refused"));
        let not_connected = refusal(BotErrorKind::NotConnected);

        backend.closed(None).unwrap();
        let normal = frame(CloseCode::Normal, String::new());
        backend.closed(Some(&normal)).unwrap();
        let unexplained = frame(CloseCode::Policy, "Refused".to_owned());
        backend.closed(Some(&unexplained)).unwrap();
        let elsewhere = frame(CloseCode::Normal, not_connected.clone());
        backend.closed(Some(&elsewhere)).unwrap();

        let refused = frame(CloseCode::Policy, not_connected);
        let error = backend.closed(Some(&refused)).unwrap_err();
        assert_eq!(error.kind(), Some(BotErrorKind::NotConnected));
        assert!(error.is_transient());
        assert!(backend.gone().now_or_never().is_none());

        let at = 1_795_000_000;
        let reset = frame(CloseCode::Policy, reason(fake::account_reset(at)));
        let error = backend.closed(Some(&reset)).unwrap_err();
        let reset = Some(Gone::Reset { at: Some(at) });
        assert_eq!(error.gone(), reset);
        assert_eq!(backend.gone().now_or_never(), reset);

        let deleted = refusal(BotErrorKind::AccountDeleted);
        let deleted = frame(CloseCode::Policy, deleted);
        let error = backend.closed(Some(&deleted)).unwrap_err();
        assert_eq!(error.gone(), Some(Gone::Deleted));
        assert_eq!(backend.gone().now_or_never(), Some(Gone::Deleted));
    }

    /// A failure to reach the backend is said with its URL and why, at
    /// once, then again once a minute while it stays the same; another, or
    /// one after the backend was reached, at once.
    #[test]
    fn unreachable_backends_are_said_sparingly() {
        let backend = Backend::new(
            "https://app.lexe.bot/",
            ed25519::KeyPair::from_seed(&[1; 32]),
        );
        let mut said = Unreachable::new("the relay", &backend);
        let start = Instant::now();
        let after = |secs| start + Duration::from_secs(secs);
        assert_eq!(
            said.line("refused", start).unwrap(),
            "Reaching the backend at https://app.lexe.bot for the relay \
             failed: refused",
        );
        assert_eq!(said.line("refused", after(59)), None);
        assert!(said.line("timed out", after(59)).is_some());
        assert_eq!(said.line("timed out", after(100)), None);
        assert!(said.line("timed out", after(119)).is_some());
        said.reached();
        assert!(said.line("timed out", after(120)).is_some());
    }
}
