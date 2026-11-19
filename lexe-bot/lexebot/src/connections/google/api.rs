//! A connection's calls to one of Google's APIs, with its access token, and
//! their errors in words, after Google's pages on them for Gmail
//! (<https://developers.google.com/workspace/gmail/api/guides/handle-errors>)
//! and Calendar
//! (<https://developers.google.com/workspace/calendar/api/guides/errors>).

use std::{sync::Arc, time::Duration};

use lexe_bot_core::log::{Connection, Grant};
use reqwest::{Method, StatusCode, Url};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    backend::{Backend, BackendError},
    connections::{ApiError, ConnectionSource, Wrote},
};

/// One connection's calls to its Gmail or its Calendar.
pub(super) struct Api {
    source: Arc<dyn ConnectionSource>,
    connection: Connection,
    grant: Grant,
    /// Where the API is, before its paths.
    base: Url,
    http: reqwest::Client,
}

/// How a call ended that Google may have acted on.
enum Reply {
    /// A 2xx, and its body.
    Body(Vec<u8>),
    /// A 2xx whose body is too long to read.
    Unread,
    /// No whole answer came, as `why` says for a read.
    Unanswered(&'static str),
}

/// Google's error: `{ error: { code, message, status, errors, details } }`.
#[derive(Deserialize)]
struct ErrorBody {
    error: GoogleError,
}

#[derive(Deserialize)]
struct GoogleError {
    #[serde(default)]
    message: String,
    /// The older form's reasons, such as `insufficientPermissions`.
    #[serde(default)]
    errors: Vec<Reason>,
    /// The newer form's, such as `ACCESS_TOKEN_SCOPE_INSUFFICIENT`.
    #[serde(default)]
    details: Vec<Reason>,
}

#[derive(Deserialize)]
struct Reason {
    #[serde(default)]
    reason: String,
}

impl Api {
    /// The most an answer may take, unless a call says: a mail read in
    /// full, without its attachments, which Gmail sends apart.
    const MAX_BODY: usize = 8 << 20;
    /// The most a call may take, which a stop of a call that can't be
    /// cancelled waits for.
    const TIMEOUT: Duration = Duration::from_secs(30);
    /// The most characters of Google's own message an error carries.
    const MAX_MESSAGE: usize = 200;

    /// `connection`'s calls to its API for `grant`.
    pub(super) fn new(
        source: Arc<dyn ConnectionSource>,
        connection: Connection,
        grant: Grant,
        http: reqwest::Client,
    ) -> Result<Self, ApiError> {
        let base = source
            .api_base(connection.provider, grant)
            .and_then(|base| Url::parse(&base).ok())
            .ok_or_else(|| {
                ApiError::Refused("This home can't reach Google".to_owned())
            })?;
        Ok(Self {
            source,
            connection,
            grant,
            base,
            http,
        })
    }

    /// The account's address.
    pub(super) fn address(&self) -> &str {
        &self.connection.address
    }

    /// GETs `path` with `query`.
    pub(super) async fn get<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
    ) -> Result<T, ApiError> {
        self.get_up_to(path, query, Self::MAX_BODY).await
    }

    /// GETs `path` with `query`, whose answer may take `max_body` bytes.
    pub(super) async fn get_up_to<T: DeserializeOwned>(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
        max_body: usize,
    ) -> Result<T, ApiError> {
        match self.call(Method::GET, path, query, None, max_body).await? {
            Reply::Body(body) => serde_json::from_slice(&body).map_err(|_| {
                ApiError::Refused(
                    "Google's answer wasn't understood".to_owned(),
                )
            }),
            Reply::Unread => Err(ApiError::Refused(
                "Google's answer is too long to read".to_owned(),
            )),
            Reply::Unanswered(why) => Err(ApiError::Later(why.to_owned())),
        }
    }

    /// Sends `body` to `path` with `query`, by `method`: a write.
    pub(super) async fn write<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, &str)],
        body: &Value,
    ) -> Result<Wrote<T>, ApiError> {
        let max = Self::MAX_BODY;
        let reply = self.call(method, path, query, Some(body), max).await?;
        Ok(match reply {
            Reply::Body(body) =>
                serde_json::from_slice(&body).map_or(Wrote::Unread, Wrote::Done),
            Reply::Unread => Wrote::Unread,
            Reply::Unanswered(_) => Wrote::Unanswered,
        })
    }

    /// DELETEs `path` with `query`: a write.
    pub(super) async fn delete(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
    ) -> Result<Wrote<()>, ApiError> {
        let max = Self::MAX_BODY;
        let reply = self.call(Method::DELETE, path, query, None, max).await?;
        Ok(match reply {
            Reply::Body(_) | Reply::Unread => Wrote::Done(()),
            Reply::Unanswered(_) => Wrote::Unanswered,
        })
    }

    /// Calls `path`, each of whose segments is encoded, for an answer of at
    /// most `max_body` bytes. A 401 forgets the token and tries once more
    /// with a fresh one. An error is a call that never left, or that Google
    /// refused, so nothing happened.
    async fn call(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, &str)],
        body: Option<&Value>,
        max_body: usize,
    ) -> Result<Reply, ApiError> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|()| {
                ApiError::Refused("Google's URL is malformed".into())
            })?
            .pop_if_empty()
            .extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }

        let id = &self.connection.id;
        for _ in 0..2 {
            let token = self.source.access_token(id).await?;
            let mut request = self
                .http
                .request(method.clone(), url.clone())
                .bearer_auth(token.expose())
                .timeout(Self::TIMEOUT);
            if let Some(body) = body {
                request = request.json(body);
            }
            // No error carries the URL, which holds what the call is about.
            let cut_off = "Google's answer was cut off; try again later";
            let response = match request.send().await {
                Ok(response) => response,
                Err(e) if e.is_connect() || e.is_builder() =>
                    return Err(ApiError::Later(
                        "Couldn't reach Google; try again later".to_owned(),
                    )),
                Err(e) if e.is_timeout() =>
                    return Ok(Reply::Unanswered(
                        "Google didn't answer in time; try again later",
                    )),
                Err(_) => return Ok(Reply::Unanswered(cut_off)),
            };
            let status = response.status();
            if status.is_server_error() {
                let why = "Google is failing for now; try again later";
                return Ok(Reply::Unanswered(why));
            }
            let body = match Backend::body(response, max_body).await {
                Ok(body) => body,
                Err(BackendError::TooLong { .. }) if status.is_success() =>
                    return Ok(Reply::Unread),
                // A refusal's words come from its status alone.
                Err(BackendError::TooLong { .. }) => Vec::new(),
                Err(_) => return Ok(Reply::Unanswered(cut_off)),
            };
            match status {
                StatusCode::UNAUTHORIZED => self.source.invalidate(id),
                status if status.is_success() => return Ok(Reply::Body(body)),
                status => return Err(self.refusal(status, &body)),
            }
        }
        let address = self.address();
        Err(ApiError::Refused(format!(
            "Google refused the connection to {address}: the user must \
             connect it again, in Settings"
        )))
    }

    /// The error that `status` and `body`, Google's error, say.
    fn refusal(&self, status: StatusCode, body: &[u8]) -> ApiError {
        let error = serde_json::from_slice::<ErrorBody>(body).ok();
        let error = error.map(|body| body.error);
        let reasons = error
            .iter()
            .flat_map(|error| error.errors.iter().chain(&error.details))
            .map(|reason| reason.reason.as_str())
            .collect::<Vec<_>>();
        let any =
            |of: &[&str]| of.iter().any(|reason| reasons.contains(reason));
        let address = self.address();
        let grant = match self.grant {
            Grant::Mail => "mail",
            _ => "calendar",
        };
        let later =
            |why: &str| ApiError::Later(format!("{why}; try again later"));
        match status {
            StatusCode::FORBIDDEN
                if any(&[
                    "insufficientPermissions",
                    "ACCESS_TOKEN_SCOPE_INSUFFICIENT",
                ]) =>
                ApiError::Refused(format!(
                    "Google says the connection to {address} doesn't grant \
                     its {grant}: the user must connect {address}'s {grant} \
                     again, in Settings"
                )),
            StatusCode::FORBIDDEN
                if any(&[
                    "rateLimitExceeded",
                    "userRateLimitExceeded",
                    "quotaExceeded",
                    "dailyLimitExceeded",
                ]) =>
                later("Google limits how often lexe.bot calls it"),
            StatusCode::FORBIDDEN if any(&["domainPolicy"]) =>
                ApiError::Refused(format!(
                    "{address}'s organisation doesn't let lexe.bot use its \
                     {grant}"
                )),
            StatusCode::NOT_FOUND | StatusCode::GONE =>
                ApiError::Refused("Google has nothing by that id".to_owned()),
            StatusCode::TOO_MANY_REQUESTS =>
                later("Google limits how often lexe.bot calls it"),
            status => {
                let message = error.as_ref().map_or("", |e| &e.message);
                let message = message
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(Self::MAX_MESSAGE)
                    .collect::<String>();
                match message.is_empty() {
                    true => ApiError::Refused(format!(
                        "Google refused, answering {status}"
                    )),
                    false =>
                        ApiError::Refused(format!("Google refused: {message}")),
                }
            }
        }
    }
}
