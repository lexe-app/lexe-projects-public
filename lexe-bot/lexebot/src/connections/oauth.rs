//! What the providers' OAuth shares, and connectors' sign-in reuses: a call
//! to a token endpoint, and the claims of the ID token it answers.

use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lexe_bot_agent::json;
use reqwest::StatusCode;
use serde::{Deserialize, de::DeserializeOwned};

use super::OAuthError;
use crate::backend::{Backend, BackendError};

/// The most an OAuth endpoint's answer may take.
pub(crate) const MAX_BODY: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

/// A token endpoint's answer, to a code or a refresh token. Its tokens are
/// secret.
#[derive(Deserialize)]
pub(super) struct Tokens {
    pub access_token: String,
    pub expires_in: u64,
    pub refresh_token: Option<String>,
    /// The scopes given, space-delimited.
    pub scope: Option<String>,
    pub id_token: Option<String>,
}

/// An OAuth error's body.
#[derive(Deserialize)]
struct ErrorBody {
    error: String,
}

/// The codes RFC 6749 gives a token endpoint's error, in section 5.2.
const TOKEN_ERRORS: [&str; 6] = [
    "invalid_request",
    "invalid_client",
    "invalid_grant",
    "unauthorized_client",
    "unsupported_grant_type",
    "invalid_scope",
];

/// The codes RFC 6749 gives a sign-in that comes back refused, in section
/// 4.1.2.1.
const SIGN_IN_ERRORS: [&str; 7] = [
    "invalid_request",
    "unauthorized_client",
    "access_denied",
    "unsupported_response_type",
    "invalid_scope",
    "server_error",
    "temporarily_unavailable",
];

/// A client for OAuth's endpoints, which follows no redirect.
pub(super) fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("A client with a timeout builds")
}

/// Posts `form` to `url`, `name`'s, and takes its JSON, or the error that
/// `refusal` reads in its answer.
pub(crate) async fn post<R: DeserializeOwned, E: From<OAuthError>>(
    http: &reqwest::Client,
    name: &str,
    url: &str,
    form: &[(&str, &str)],
    refusal: impl FnOnce(StatusCode, &[u8]) -> E,
) -> Result<R, E> {
    answer(name, http.post(url).form(form), refusal).await
}

/// Sends `request`, to `name`, and takes its JSON answer, or the error that
/// `refusal` reads in its answer.
pub(crate) async fn answer<R: DeserializeOwned, E: From<OAuthError>>(
    name: &str,
    request: reqwest::RequestBuilder,
    refusal: impl FnOnce(StatusCode, &[u8]) -> E,
) -> Result<R, E> {
    let response = request.send().await.map_err(|e| unreached(name, e))?;
    let status = response.status();
    let body = Backend::body(response, MAX_BODY).await.map_err(|e| {
        let why = match e {
            BackendError::TooLong { .. } => "is too long",
            _ => "was cut off",
        };
        OAuthError::Failed(format!("{name}'s answer {why}"))
    })?;
    if status.is_success() {
        return serde_json::from_slice(&body).map_err(|e| {
            let why = json::error(&e);
            OAuthError::Failed(format!("{name}'s answer is malformed: {why}"))
                .into()
        });
    }
    Err(refusal(status, &body))
}

/// The code of `body`, a token endpoint's error, if it is RFC 6749's or one
/// of `also`. The answer may hold anything, so an error names no other.
pub(crate) fn token_error(
    body: &[u8],
    also: &[&'static str],
) -> Option<&'static str> {
    let ErrorBody { error } = serde_json::from_slice(body).ok()?;
    TOKEN_ERRORS
        .iter()
        .chain(also)
        .find(|code| **code == error)
        .copied()
}

/// `error`, the code a sign-in came back refused with, if it is RFC 6749's
/// or one of `also`, as [`token_error`] reads a token endpoint's.
pub(super) fn sign_in_error(
    error: &str,
    also: &[&'static str],
) -> Option<&'static str> {
    SIGN_IN_ERRORS
        .iter()
        .chain(also)
        .find(|code| **code == error)
        .copied()
}

/// Why a request to `name` got no answer. A `reqwest::Error`'s words carry
/// the request's URL, so these are words of its own.
pub(crate) fn unreached(name: &str, e: reqwest::Error) -> OAuthError {
    let why = match e.is_timeout() {
        true => format!("{name} didn't answer in time"),
        false => format!("Couldn't reach {name}"),
    };
    OAuthError::Failed(why)
}

/// The claims of `id_token`, `name`'s. It came straight from the token
/// endpoint over TLS, so its signature needn't be checked; what it claims
/// is the caller's to check.
pub(super) fn claims<C: DeserializeOwned>(
    name: &str,
    id_token: &str,
) -> Result<C, OAuthError> {
    let malformed =
        || OAuthError::Failed(format!("{name}'s ID token is malformed"));
    let payload = id_token.split('.').nth(1).ok_or_else(malformed)?;
    let payload = URL_SAFE_NO_PAD.decode(payload).map_err(|_| malformed())?;
    serde_json::from_slice(&payload).map_err(|_| malformed())
}

#[cfg(test)]
mod test {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    /// A token endpoint's answer that doesn't parse fails without quoting
    /// it, as it may hold a token.
    #[tokio::test]
    async fn a_malformed_answer_isnt_quoted() {
        #[derive(Deserialize)]
        struct Answer {
            expires_in: u64,
        }

        crate::install_crypto();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/token", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = stream.read(&mut [0; 4096]).await;
            let body = r#"{"expires_in":"marker-5b1c"}"#;
            let len = body.len();
            let answer = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                 content-length: {len}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        });

        let refusal = |_, _: &[u8]| OAuthError::Failed(String::new());
        let http = http();
        let posted = post::<Answer, _>(&http, "Google", &url, &[], refusal);
        let posted = posted.await.map(|answer| answer.expires_in);
        let error = format!("{:?}", posted.unwrap_err());
        assert!(error.contains("Google's answer is malformed"), "{error}");
        assert!(!error.contains("marker-5b1c"), "{error}");
    }
}
