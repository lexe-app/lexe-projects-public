//! [`CloudClient`]: lexe.cloud's API, `/api/v1`, as a desktop's user calls it,
//! over TLS 1.3 that Web PKI vouches for. What lexe.cloud relays from a host is
//! verified by the caller ([`desktop`](crate::desktop)), never trusted on its
//! word.

use std::{net::IpAddr, str::FromStr, sync::Arc, time::Duration};

use anyhow::{Context, anyhow};
use dcap_qvl::QuoteCollateralV3;
use lexe_cloud_core::{
    api::{
        AttestRequest, AuthRequest, AuthResponse, Desktop, InviteRequest,
        NewInvite, SignedPayload, SignedRequest, SiteName,
    },
    attest::{AttestationDoc, Nonce},
    hostd_api::{ContainerStatus, ErrorCode, ErrorResponse},
    ids::InstanceId,
    keys::UserPk,
    provision::{
        ProvisionKeyRequest, ProvisionKeyResponse, SealedProvisionRequest,
    },
    session::{SessionId, SessionRequest, SessionResponse, TrustPolicy},
};
use lexe_crypto::ed25519;
use reqwest::Url;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config,
    tungstenite::{self, protocol::WebSocketConfig},
};

use crate::{cache::Token, now_secs};

/// How long one request may take. Starting a container waits for its desktop.
const TIMEOUT: Duration = Duration::from_secs(120);
/// How long connecting, or opening a stream, may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The largest message a stream takes: hostd seals at most 64 KiB in each.
const MAX_MESSAGE: usize = 1024 * 1024;
/// The largest answer the API may give, an error's included. The largest
/// honest one, a relayed attestation, is about 45 KiB: the document and
/// Intel's collateral are about 20 KiB each, and its release's proof and each
/// revoked release's are under 2 KiB.
const MAX_BODY: usize = 4 * 1024 * 1024;

/// lexe.cloud's API.
pub struct CloudClient {
    http: reqwest::Client,
    /// The streams' TLS.
    ws_tls: Arc<rustls::ClientConfig>,
    /// The API's base, `<url>/api/v1`.
    api: String,
    /// The streams' base: [`Self::api`] as a `ws` or `wss` URL.
    ws: String,
    loopback: bool,
    /// The name of the site at the URL, which a request signed for it
    /// names.
    site: SiteName,
}

/// A desktop's stream, as lexe.cloud's relay opens it.
pub type WebSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Why a call failed.
#[derive(Debug, thiserror::Error)]
pub enum CloudError {
    /// lexe.cloud's error, or a host's that its relay passed on unchanged.
    #[error("{status}: {msg}")]
    Api {
        status: u16,
        code: ErrorCode,
        msg: String,
    },
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

/// What `POST /api/v1/relay/{instance_id}/attest` answers. The backend's
/// `relay::RelayedAttestation` is the source of truth, which no public crate
/// defines; its tests read the backend's JSON as this.
#[derive(Deserialize)]
pub struct RelayedAttestation {
    pub doc: AttestationDoc,
    /// The DER certificate hostd presented to the relay.
    #[serde(with = "lexe_serde::base64_or_bytes")]
    pub tls_cert: Vec<u8>,
    /// Intel's collateral for the TD quote; `None` for a fake host.
    pub collateral: Option<QuoteCollateralV3>,
    /// What lexe.cloud trusts, whose proof and revocations a client checks
    /// against the release log it pins.
    pub policy: TrustPolicy,
}

impl CloudError {
    // The codes of lexe.cloud's own errors that a client acts on: the
    // backend's `CloudErrorKind`'s, as its tests check.
    pub const REJECTION: ErrorCode = 7;
    pub const NOT_FOUND: ErrorCode = 100;
    pub const UNAUTHORIZED: ErrorCode = 101;
    pub const NOT_AWAKE: ErrorCode = 107;
    pub const HOST_UNREACHABLE: ErrorCode = 110;

    /// The error's code, if lexe.cloud or the host answered with one.
    pub fn code(&self) -> Option<ErrorCode> {
        match self {
            Self::Api { code, .. } => Some(*code),
            Self::Other(_) => None,
        }
    }

    /// The HTTP status of lexe.cloud's error, or the host's, if either
    /// answered with one.
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Api { status, .. } => Some(*status),
            Self::Other(_) => None,
        }
    }
}

impl CloudClient {
    /// lexe.cloud at `url`, e.g. `https://app.lexe.cloud`. It must be
    /// `https`, unless it is a loopback address, as a dev stack's is.
    pub fn new(url: &str) -> anyhow::Result<Self> {
        let mut parsed = Url::parse(url)
            .with_context(|| format!("lexe.cloud's URL is malformed: {url}"))?;
        let loopback = is_loopback(&parsed);
        let https = parsed.scheme() == "https";
        anyhow::ensure!(
            https || (parsed.scheme() == "http" && loopback),
            "lexe.cloud's URL must be https, unless it is a loopback \
             address: {url}"
        );
        let api_of = |url: &Url| {
            format!("{}/api/v1", url.as_str().trim_end_matches('/'))
        };
        let api = api_of(&parsed);
        let site = site_name(&parsed)?;
        let ws_scheme = if https { "wss" } else { "ws" };
        parsed
            .set_scheme(ws_scheme)
            .expect("An http(s) URL may be a ws(s) one");
        let ws = api_of(&parsed);

        let tls = lexe_tls_core::external_client_config();
        // No redirects, which could lead a loopback URL elsewhere.
        let http = reqwest::Client::builder()
            .use_preconfigured_tls(tls.clone())
            .https_only(!loopback)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(TIMEOUT)
            .build()
            .context("Failed to build the HTTP client")?;

        // A WebSocket opens over HTTP/1.1 alone.
        let mut ws_tls = tls;
        ws_tls.alpn_protocols.clear();
        Ok(Self {
            http,
            ws_tls: Arc::new(ws_tls),
            api,
            ws,
            loopback,
            site,
        })
    }

    /// The API's base, `<url>/api/v1`.
    pub fn api_url(&self) -> &str {
        &self.api
    }

    /// Whether lexe.cloud is at a loopback address, as a dev stack is.
    pub fn is_loopback(&self) -> bool {
        self.loopback
    }

    /// The name of the site at lexe.cloud's URL, for
    /// [`SignedRequest::sign_for`].
    pub fn site(&self) -> &SiteName {
        &self.site
    }

    /// Signs in to the site with `user_key`: `POST /auth`, signed for the
    /// site, for a bearer token for the key's account. 404 if the site has
    /// no account for it.
    pub async fn sign_in(
        &self,
        user_key: &ed25519::KeyPair,
    ) -> Result<Token, CloudError> {
        let payload = SignedPayload::Auth(AuthRequest {
            user_pk: UserPk::from(*user_key.public_key()),
            issued_at: now_secs(),
            lifetime_secs: AuthRequest::MAX_LIFETIME_SECS,
        });
        let request = SignedRequest::sign_for(user_key, &payload, &self.site);
        let response = self.post::<AuthResponse>("/auth", None, &request);
        let AuthResponse { token, expires_at } = response.await?;
        Ok(Token { token, expires_at })
    }

    /// Why [`Self::sign_in`] failed, in words that name the site: a 404 is
    /// an account the site doesn't have.
    pub fn sign_in_failed(&self, e: CloudError) -> anyhow::Error {
        let site = self.site.as_str();
        match e.status() {
            Some(404) => anyhow!("{site} has no account for this root secret"),
            _ => anyhow::Error::from(e)
                .context(format!("Failed to sign in to {site}")),
        }
    }

    /// `GET /desktop`: the user's desktop.
    pub async fn desktop(&self, token: &str) -> Result<Desktop, CloudError> {
        send(self.http.get(self.url("/desktop")).bearer_auth(token)).await
    }

    /// `POST /desktop/wake`.
    pub async fn wake(&self, token: &str) -> Result<Desktop, CloudError> {
        send(self.http.post(self.url("/desktop/wake")).bearer_auth(token)).await
    }

    /// `POST /admin/invites`, as an admin: a new invite, with its code.
    pub async fn create_invite(
        &self,
        token: &str,
        request: &InviteRequest,
    ) -> Result<NewInvite, CloudError> {
        self.post("/admin/invites", Some(token), request).await
    }

    /// The desktop's host's attestation for `nonce`, which the caller
    /// verifies.
    pub async fn attest(
        &self,
        token: &str,
        instance_id: &InstanceId,
        nonce: Nonce,
    ) -> Result<RelayedAttestation, CloudError> {
        let path = format!("/relay/{instance_id}/attest");
        self.post(&path, Some(token), &AttestRequest { nonce })
            .await
    }

    /// Agrees a session with the desktop's host.
    pub async fn session(
        &self,
        token: &str,
        instance_id: &InstanceId,
        request: &SessionRequest,
    ) -> Result<SessionResponse, CloudError> {
        let path = format!("/relay/{instance_id}/session");
        self.post(&path, Some(token), request).await
    }

    /// A key from the desktop's host to seal its start to.
    pub async fn provision_key(
        &self,
        token: &str,
        request: &ProvisionKeyRequest,
    ) -> Result<ProvisionKeyResponse, CloudError> {
        let path = format!("/relay/{}/provision/key", request.instance_id);
        self.post(&path, Some(token), request).await
    }

    /// Starts the desktop with what `sealed` seals to its host.
    pub async fn provision(
        &self,
        token: &str,
        instance_id: &InstanceId,
        sealed: &SealedProvisionRequest,
    ) -> Result<ContainerStatus, CloudError> {
        let path = format!("/relay/{instance_id}/provision");
        self.post(&path, Some(token), sealed).await
    }

    /// The desktop on its host, as the relay says.
    pub async fn container(
        &self,
        token: &str,
        instance_id: &InstanceId,
    ) -> Result<ContainerStatus, CloudError> {
        let url = self.url(&format!("/relay/{instance_id}/tenant"));
        send(self.http.get(url).bearer_auth(token)).await
    }

    /// Opens the desktop's stream at `path`, e.g. `browser`, which `session`
    /// opens once. If the client `reports_input`, only the input it reports
    /// keeps the desktop awake, not the stream's traffic.
    pub async fn open_stream(
        &self,
        instance_id: &InstanceId,
        path: &str,
        session: &SessionId,
        reports_input: bool,
    ) -> Result<WebSocket, CloudError> {
        let ws = &self.ws;
        let mut url =
            format!("{ws}/relay/{instance_id}/{path}?session={session}");
        if reports_input {
            url.push_str("&reports_input=true");
        }
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE))
            .max_frame_size(Some(MAX_MESSAGE));
        let connector = Connector::Rustls(self.ws_tls.clone());
        let connect = connect_async_tls_with_config(
            url,
            Some(config),
            true,
            Some(connector),
        );
        let (socket, _) = tokio::time::timeout(CONNECT_TIMEOUT, connect)
            .await
            .map_err(|_| anyhow!("Timed out opening the {path} stream"))?
            .map_err(|e| refused_stream(e, path))?;
        Ok(socket)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.api)
    }

    async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        token: Option<&str>,
        body: &impl Serialize,
    ) -> Result<T, CloudError> {
        let mut request = self.http.post(self.url(path)).json(body);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        send(request).await
    }
}

/// The name of the site at `url`: its host, and `:port` when the URL has
/// one other than its scheme's.
fn site_name(url: &Url) -> anyhow::Result<SiteName> {
    let host = url.host_str().unwrap_or_default();
    let name = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    SiteName::from_str(&name)
        .with_context(|| format!("lexe.cloud's URL names no site: {url}"))
}

/// Whether `url`'s host is a loopback address, or `localhost`.
fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let ip = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost" || ip.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Sends `request` and parses the response, or the error lexe.cloud
/// answered with.
async fn send<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> Result<T, CloudError> {
    let response =
        request.send().await.context("Failed to reach lexe.cloud")?;
    let status = response.status();
    let body = read_body(response).await?;
    if status.is_success() {
        let body = serde_json::from_slice::<T>(&body);
        return Ok(body.context("Malformed response from lexe.cloud")?);
    }
    match serde_json::from_slice::<ErrorResponse>(&body) {
        Ok(ErrorResponse { code, msg }) => Err(CloudError::Api {
            status: status.as_u16(),
            code,
            msg,
        }),
        Err(_) => Err(anyhow!("{status}: no error message").into()),
    }
}

/// `response`'s body, at most [`MAX_BODY`] bytes. One that declares more is
/// refused before any of it is read.
async fn read_body(mut response: reqwest::Response) -> anyhow::Result<Vec<u8>> {
    let too_large = || anyhow!("lexe.cloud's answer is too large");
    if response
        .content_length()
        .is_some_and(|len| len > MAX_BODY as u64)
    {
        return Err(too_large());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .context("Failed to read lexe.cloud's answer")?
    {
        if body.len() + chunk.len() > MAX_BODY {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Why opening the `path` stream failed: the error lexe.cloud answered the
/// upgrade with, if it did.
fn refused_stream(e: tungstenite::Error, path: &str) -> CloudError {
    if let tungstenite::Error::Http(response) = &e {
        let answer = response.body().as_deref().and_then(|body| {
            serde_json::from_slice::<ErrorResponse>(body).ok()
        });
        if let Some(ErrorResponse { code, msg }) = answer {
            let status = response.status().as_u16();
            return CloudError::Api { status, code, msg };
        }
    }
    anyhow::Error::new(e)
        .context(format!("Failed to open the {path} stream"))
        .into()
}

#[cfg(test)]
mod test {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    /// What `send` makes of `response`, which a server at a loopback address
    /// writes as is once it has read the request, then holds the connection
    /// open.
    async fn send_raw<T: DeserializeOwned>(
        response: Vec<u8>,
    ) -> Result<T, CloudError> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let serve = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
            }
            // The client stops reading what is too large.
            let _ = stream.write_all(&response).await;
            std::future::pending::<()>().await;
        };
        let cloud = CloudClient::new(&url).unwrap();
        let send = send::<T>(cloud.http.get(url));
        let answer = async {
            tokio::select! {
                () = serve => unreachable!(),
                answer = send => answer,
            }
        };
        // Reading what a length declares would wait for the client's timeout.
        tokio::time::timeout(Duration::from_secs(10), answer)
            .await
            .expect("Answered in time")
    }

    /// An HTTP/1.1 response with `body`, chunked, so that no length tells
    /// the client its size before it reads it.
    fn chunked(status: &str, body: &[u8]) -> Vec<u8> {
        let len = body.len();
        let mut response = format!(
            "HTTP/1.1 {status}\r\ntransfer-encoding: chunked\r\n\r\n\
             {len:x}\r\n"
        )
        .into_bytes();
        response.extend_from_slice(body);
        response.extend_from_slice(b"\r\n0\r\n\r\n");
        response
    }

    /// `prefix`, `len - prefix.len() - suffix.len()` bytes of `a`, then
    /// `suffix`: JSON `len` bytes long.
    fn padded(prefix: &str, len: usize, suffix: &str) -> Vec<u8> {
        let pad = "a".repeat(len - prefix.len() - suffix.len());
        format!("{prefix}{pad}{suffix}").into_bytes()
    }

    fn assert_too_large(error: CloudError) {
        let error = format!("{:#}", anyhow::Error::from(error));
        assert_eq!(error, "lexe.cloud's answer is too large");
    }

    /// Answers and errors alike are read up to [`MAX_BODY`] bytes, and
    /// refused one byte over it without quoting them.
    #[tokio::test]
    async fn bodies_are_bounded() {
        // An answer.
        let body = padded("\"", MAX_BODY, "\"");
        let answer = send_raw::<String>(chunked("200 OK", &body)).await;
        assert_eq!(answer.unwrap().len(), MAX_BODY - 2);
        let body = padded("\"", MAX_BODY + 1, "\"");
        let answer = send_raw::<String>(chunked("200 OK", &body)).await;
        assert_too_large(answer.unwrap_err());

        // An error.
        let status = "502 Bad Gateway";
        let (prefix, suffix) = (r#"{"code":7,"msg":""#, r#""}"#);
        let body = padded(prefix, MAX_BODY, suffix);
        match send_raw::<String>(chunked(status, &body)).await {
            Err(CloudError::Api { status, code, msg }) => {
                assert_eq!((status, code), (502, 7));
                assert_eq!(msg.len(), MAX_BODY - prefix.len() - suffix.len());
            }
            answer => panic!("{answer:?}"),
        }
        let body = padded(prefix, MAX_BODY + 1, suffix);
        let answer = send_raw::<String>(chunked(status, &body)).await;
        assert_too_large(answer.unwrap_err());
    }

    /// A body that declares more than [`MAX_BODY`] bytes is refused before
    /// any of it arrives.
    #[tokio::test]
    async fn declared_lengths_are_bounded() {
        let len = MAX_BODY + 1;
        for status in ["200 OK", "502 Bad Gateway"] {
            let head =
                format!("HTTP/1.1 {status}\r\ncontent-length: {len}\r\n\r\n");
            let answer = send_raw::<String>(head.into_bytes()).await;
            assert_too_large(answer.unwrap_err());
        }
    }

    /// lexe.cloud is reached over https, or over http at a loopback address
    /// alone, refused before any request.
    #[test]
    fn plain_http_only_to_loopback() {
        for url in [
            "https://lexe.cloud",
            "https://example.com/",
            "http://127.0.0.1:8080",
            "http://127.3.2.1",
            "http://[::1]:8080/",
            "http://localhost:5173",
            "HTTPS://LEXE.CLOUD",
        ] {
            CloudClient::new(url).unwrap();
        }
        for url in [
            "http://lexe.cloud",
            "http://10.0.0.1:8080",
            "http://[::2]",
            "http://localhost.example.com",
            "ftp://127.0.0.1",
            "lexe.cloud",
        ] {
            let err = CloudClient::new(url).err().unwrap().to_string();
            assert!(err.starts_with("lexe.cloud's URL"), "{url}: {err}");
        }

        let cloud = CloudClient::new("http://127.0.0.1:8080/").unwrap();
        assert!(cloud.is_loopback());
        assert_eq!(cloud.api_url(), "http://127.0.0.1:8080/api/v1");
        assert_eq!(cloud.ws, "ws://127.0.0.1:8080/api/v1");
        let cloud = CloudClient::new("HTTPS://Lexe.Cloud").unwrap();
        assert!(!cloud.is_loopback());
        assert_eq!(cloud.api_url(), "https://lexe.cloud/api/v1");
        assert_eq!(cloud.ws, "wss://lexe.cloud/api/v1");
    }

    /// A request is signed for the host the client dials, and its port
    /// unless it is the scheme's.
    #[test]
    fn requests_are_signed_for_the_host_and_port_dialed() {
        for (url, site) in [
            ("https://app.lexe.cloud", "app.lexe.cloud"),
            ("https://app.lexe.cloud:443/", "app.lexe.cloud"),
            ("HTTPS://Staging.Lexe.Cloud/", "staging.lexe.cloud"),
            ("https://lexe.cloud:8443/path", "lexe.cloud:8443"),
            ("http://127.0.0.1:3100", "127.0.0.1:3100"),
            ("http://localhost:5173/", "localhost:5173"),
            ("http://[::1]:8080/", "[::1]:8080"),
            ("http://localhost", "localhost"),
        ] {
            let cloud = CloudClient::new(url).unwrap();
            assert_eq!(cloud.site().as_str(), site, "{url}");
        }
    }
}
