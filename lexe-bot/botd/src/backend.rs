//! A client of lexe.bot's backend, signed in with the agent key: the log,
//! the routes a home calls, and the relay's home end.

use std::time::{Duration, Instant};

use futures_util::SinkExt;
use lexe_bot_core::{
    api::{
        AlarmRequest, AppendRequest, AppendResponse, AuthRequest, AuthResponse,
        ErrorCode, ErrorResponse, HomeStartRequest, HomeStartResponse,
        LiveStart, ReadQuery, ReadResponse, SealedRecord, SignedPayload,
        SignedRequest, TokenMessage, UsageReport,
    },
    ids::HomeId,
};
use lexe_crypto::ed25519;
use reqwest::{Method, StatusCode};
use serde::{Serialize, de::DeserializeOwned};
use tokio::{net::TcpStream, sync::Mutex};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, tungstenite};

use crate::time;

/// A WebSocket to the backend.
pub type WebSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// The backend, as one home sees it.
pub struct Backend {
    http: reqwest::Client,
    /// Without a trailing slash.
    url: String,
    key_pair: ed25519::KeyPair,
    token: Mutex<Option<Token>>,
}

struct Token {
    token: String,
    /// Unix seconds.
    expires_at: u64,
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
    #[error("The backend answered {status}: {msg}")]
    Api {
        status: StatusCode,
        code: Option<ErrorCode>,
        msg: String,
    },
}

impl BackendError {
    /// Whether the same call may yet succeed, as when the network, the
    /// server or this home's credentials failed rather than the request.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Http(_) | Self::WebSocket(_) | Self::Silent => true,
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

impl Backend {
    /// How long a token is asked to live.
    const TOKEN_LIFETIME_SECS: u32 = AuthRequest::MAX_LIFETIME_SECS;
    /// How long before it expires a token is replaced.
    const TOKEN_MARGIN_SECS: u64 = 60;
    const TIMEOUT: Duration = Duration::from_secs(30);

    pub fn new(url: &str, key_pair: ed25519::KeyPair) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Self::TIMEOUT)
            .build()
            .expect("A client with a timeout builds");
        Self {
            http,
            url: url.trim_end_matches('/').to_owned(),
            key_pair,
            token: Mutex::new(None),
        }
    }

    pub async fn append(
        &self,
        records: Vec<SealedRecord>,
    ) -> Result<AppendResponse, BackendError> {
        let body = AppendRequest { records };
        self.call(Method::POST, "/v1/log/append", &body).await
    }

    pub async fn read(
        &self,
        after: u64,
        limit: u32,
    ) -> Result<ReadResponse, BackendError> {
        let query = ReadQuery { after, limit };
        self.call(Method::GET, "/v1/log/read", &query).await
    }

    /// The live log: every record after `after`, then each one appended.
    pub async fn live(&self, after: u64) -> Result<WebSocket, BackendError> {
        let token = self.token().await?;
        let start = LiveStart { token, after };
        self.websocket("/v1/log/live", &start).await
    }

    pub async fn home_start(
        &self,
        home: HomeId,
    ) -> Result<HomeStartResponse, BackendError> {
        let body = HomeStartRequest { home };
        self.call(Method::POST, "/v1/home/start", &body).await
    }

    /// Leaves an alarm at `at`, unix seconds, or clears it.
    pub async fn set_alarm(
        &self,
        home: HomeId,
        at: Option<u64>,
    ) -> Result<(), BackendError> {
        let body = AlarmRequest { home, at };
        let _: serde_json::Value =
            self.call(Method::PUT, "/v1/home/alarm", &body).await?;
        Ok(())
    }

    pub async fn report_usage(
        &self,
        report: &UsageReport,
    ) -> Result<(), BackendError> {
        let _: serde_json::Value =
            self.call(Method::POST, "/v1/home/usage", report).await?;
        Ok(())
    }

    /// The relay's home end.
    pub async fn relay(&self, home: HomeId) -> Result<WebSocket, BackendError> {
        let token = self.token().await?;
        let path = format!("/v1/relay/home?home={home}");
        self.websocket(&path, &TokenMessage { token }).await
    }

    /// Calls a route with a bearer token, as JSON both ways, with `body` as
    /// the query of a `GET`. A token refused as expired is replaced once.
    async fn call<B: Serialize, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
    ) -> Result<R, BackendError> {
        let mut result = self.call_once(method.clone(), path, body).await;
        if let Err(BackendError::Api {
            status: StatusCode::UNAUTHORIZED,
            ..
        }) = result
        {
            *self.token.lock().await = None;
            result = self.call_once(method, path, body).await;
        }
        result
    }

    async fn call_once<B: Serialize, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
    ) -> Result<R, BackendError> {
        let token = self.token().await?;
        let base = &self.url;
        let url = format!("{base}{path}");
        let request = self.http.request(method.clone(), url).bearer_auth(token);
        let request = match method {
            Method::GET => request.query(body),
            _ => request.json(body),
        };
        Self::parse(request.send().await?).await
    }

    /// A bearer token with at least a minute left.
    async fn token(&self) -> Result<String, BackendError> {
        let mut token = self.token.lock().await;
        let now = time::now_secs();
        if let Some(token) = token.as_ref()
            && token.expires_at > now + Self::TOKEN_MARGIN_SECS
        {
            return Ok(token.token.clone());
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
        let auth = Self::parse::<AuthResponse>(response).await?;
        let fresh = Token {
            token: auth.token,
            expires_at: auth.expires_at,
        };
        Ok(token.insert(fresh).token.clone())
    }

    async fn parse<R: DeserializeOwned>(
        response: reqwest::Response,
    ) -> Result<R, BackendError> {
        let status = response.status();
        if status.is_success() {
            return Ok(response.json().await?);
        }
        let body = response.bytes().await.unwrap_or_default();
        let (code, msg) = match serde_json::from_slice::<ErrorResponse>(&body) {
            Ok(error) => (Some(error.code), error.msg),
            Err(_) => (None, String::from_utf8_lossy(&body).into_owned()),
        };
        Err(BackendError::Api { status, code, msg })
    }

    /// Opens the WebSocket at `path`, sending `first` as its first message.
    async fn websocket(
        &self,
        path: &str,
        first: &impl Serialize,
    ) -> Result<WebSocket, BackendError> {
        let url = match self.url.strip_prefix("http") {
            Some(rest) => format!("ws{rest}{path}"),
            None => {
                let base = &self.url;
                format!("{base}{path}")
            }
        };
        let (mut socket, _) = tokio_tungstenite::connect_async(url).await?;
        let first = serde_json::to_string(first).expect("Serializes");
        socket.send(tungstenite::Message::text(first)).await?;
        Ok(socket)
    }
}

/// Waits between tries of something that keeps failing, twice as long each
/// time up to [`Self::MAX`]. After [`Self::MAX`] without a wait, it starts
/// short again.
pub struct Backoff {
    next: Duration,
    /// When the last wait ended.
    last: Instant,
}

impl Backoff {
    const FIRST: Duration = Duration::from_millis(250);
    const MAX: Duration = Duration::from_secs(30);

    pub fn new() -> Self {
        Self {
            next: Self::FIRST,
            last: Instant::now(),
        }
    }

    pub async fn wait(&mut self) {
        if self.last.elapsed() > Self::MAX {
            self.next = Self::FIRST;
        }
        tokio::time::sleep(self.next).await;
        self.next = (self.next * 2).min(Self::MAX);
        self.last = Instant::now();
    }
}
