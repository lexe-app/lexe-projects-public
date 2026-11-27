//! What the providers' OAuth shares: a call to a token endpoint, and the
//! claims of the ID token it answers.

use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::StatusCode;
use serde::{Deserialize, de::DeserializeOwned};

use super::OAuthError;
use crate::backend::{Backend, BackendError};

/// The most a token endpoint's answer may take.
pub(super) const MAX_BODY: usize = 64 * 1024;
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
pub(super) struct ErrorBody {
    pub error: String,
}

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
pub(super) async fn post<R: DeserializeOwned>(
    http: &reqwest::Client,
    name: &str,
    url: &str,
    form: &[(&str, &str)],
    refusal: fn(StatusCode, &[u8]) -> OAuthError,
) -> Result<R, OAuthError> {
    let response = http
        .post(url)
        .form(form)
        .send()
        .await
        .map_err(|e| unreached(name, e))?;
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
            OAuthError::Failed(format!("{name}'s answer is malformed: {e}"))
        });
    }
    Err(refusal(status, &body))
}

/// Why a request to `name` got no answer. A `reqwest::Error`'s words carry
/// the request's URL, so these are words of its own.
pub(super) fn unreached(name: &str, e: reqwest::Error) -> OAuthError {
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
