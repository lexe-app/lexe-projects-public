//! A connection's calls to its provider's API, with its access token, and
//! their errors in words for the model, which carry nothing of the request.
//! What a provider's error body says beyond its status and message is its
//! [`Service`]'s to read.

use std::{marker::PhantomData, sync::Arc, time::Duration};

use lexe_bot_core::log::{Connection, Grant};
use reqwest::{Method, RequestBuilder, StatusCode, Url, header};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use crate::{
    backend::{Backend, BackendError},
    connections::{ApiError, ConnectionSource, Wrote},
};

/// A provider's API, as [`Api`] reads its answers.
pub(super) trait Service: Send + Sync + 'static {
    /// The provider, as the user knows it.
    const NAME: &'static str;
    /// Headers that every call sends.
    const HEADERS: &'static [(&'static str, &'static str)] = &[];

    /// What a refusal with `status` and `body` says that only the
    /// provider's error body tells, such as a scope the token lacks, of a
    /// call by `call`. `None` leaves its words to its status and message.
    fn refusal(
        status: StatusCode,
        body: &[u8],
        call: &Refused<'_>,
    ) -> Option<ApiError>;
}

/// One connection's calls to its API for one grant.
pub(super) struct Api<S> {
    source: Arc<dyn ConnectionSource>,
    connection: Connection,
    grant: Grant,
    /// Where the API is, before its paths.
    base: Url,
    http: reqwest::Client,
    service: PhantomData<S>,
}

/// The call a refusal answered, whose account and grant its words name.
pub(super) struct Refused<'a> {
    pub address: &'a str,
    pub grant: Grant,
}

/// How a call ended that the provider may have acted on.
enum Reply {
    /// A 2xx, its body, and the `Location` it named, if any.
    Body(Vec<u8>, Option<String>),
    /// A 2xx whose body is too long to read.
    Unread,
    /// No whole answer came, as `why` says for a read.
    Unanswered(String),
}

/// What every provider's error body has: `{ error: { message } }`.
#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorMessage,
}

#[derive(Deserialize)]
struct ErrorMessage {
    #[serde(default)]
    message: String,
}

impl<S: Service> Api<S> {
    /// The most an answer may take, unless a call says: a mail read in
    /// full, without its attachments, which the providers send apart.
    const MAX_BODY: usize = 8 << 20;
    /// The most a call may take, which a stop of a call that can't be
    /// cancelled waits for, beyond what its body takes to send.
    const TIMEOUT: Duration = Duration::from_secs(30);
    /// The slowest a call's body is sent, in bytes a second, that its
    /// timeout waits for: a mail's largest files take some minutes on a
    /// slow line.
    const MIN_UPLOAD_RATE: usize = 256 << 10;
    /// The most characters of the provider's own message an error carries.
    const MAX_MESSAGE: usize = 200;

    /// `connection`'s calls to its API for `grant`.
    pub(super) fn new(
        source: Arc<dyn ConnectionSource>,
        connection: Connection,
        grant: Grant,
        http: reqwest::Client,
    ) -> Result<Self, ApiError> {
        Self::at(source, connection, grant, http, |base| base.to_owned())
    }

    /// `connection`'s calls for `grant` to the API at `base` of where its
    /// API for `grant` is, such as another host of the provider's.
    pub(super) fn at(
        source: Arc<dyn ConnectionSource>,
        connection: Connection,
        grant: Grant,
        http: reqwest::Client,
        base: impl FnOnce(&str) -> String,
    ) -> Result<Self, ApiError> {
        let base = source
            .api_base(connection.provider, grant)
            .and_then(|api| Url::parse(&base(&api)).ok())
            .ok_or_else(|| {
                let name = S::NAME;
                ApiError::Refused(format!("This home can't reach {name}"))
            })?;
        Ok(Self {
            source,
            connection,
            grant,
            base,
            http,
            service: PhantomData,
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
        let url = self.url(path, query)?;
        let reply = self.call(Method::GET, url, &[], None, max_body).await?;
        Self::read(reply)
    }

    /// POSTs `body` to `path` for a read, as an API of remote procedure
    /// calls reads.
    pub(super) async fn post<T: DeserializeOwned>(
        &self,
        path: &[&str],
        body: &Value,
    ) -> Result<T, ApiError> {
        let url = self.url(path, &[])?;
        let body = helpers::json(body);
        let body = Some(("application/json", body.as_slice()));
        let max = Self::MAX_BODY;
        let reply = self.call(Method::POST, url, &[], body, max).await?;
        Self::read(reply)
    }

    /// GETs `link`, a URL the API answered, such as a list's next page,
    /// which must be under its base, so that the token goes nowhere else.
    pub(super) async fn get_link<T: DeserializeOwned>(
        &self,
        link: &str,
    ) -> Result<T, ApiError> {
        let url = self.link(link, self.base.as_str())?;
        let max = Self::MAX_BODY;
        let reply = self.call(Method::GET, url, &[], None, max).await?;
        Self::read(reply)
    }

    /// GETs `link` as [`Self::get_link`] does, if it is under `path`'s own
    /// URL, so that a link the model gives back names no other call.
    pub(super) async fn get_link_under<T: DeserializeOwned>(
        &self,
        link: &str,
        path: &[&str],
    ) -> Result<T, ApiError> {
        let own = self.url(path, &[])?;
        let url = helpers::under(link, &own).ok_or_else(|| {
            let name = S::NAME;
            ApiError::Refused(format!(
                "{name} gave no such page: `page` is the `next` of the call \
                 before"
            ))
        })?;
        let max = Self::MAX_BODY;
        let reply = self.call(Method::GET, url, &[], None, max).await?;
        Self::read(reply)
    }

    /// GETs `path` with `query` for its content as it came, of at most
    /// `max_body` bytes.
    pub(super) async fn get_bytes(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
        max_body: usize,
    ) -> Result<Vec<u8>, ApiError> {
        let url = self.url(path, query)?;
        let reply = self.call(Method::GET, url, &[], None, max_body).await?;
        Self::content(reply)
    }

    /// Calls `path` with `query` and `headers` by `method` for its content
    /// as it came: `None` for content of more than `max_body` bytes, which
    /// is left unread.
    pub(super) async fn content_up_to(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, &str)],
        headers: &[(&str, &str)],
        max_body: usize,
    ) -> Result<Option<Vec<u8>>, ApiError> {
        let url = self.url(path, query)?;
        match self.call(method, url, headers, None, max_body).await? {
            Reply::Unread => Ok(None),
            reply => Self::content(reply).map(Some),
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
        let body = helpers::json(body);
        let body = ("application/json", body.as_slice());
        self.write_bytes(method, path, query, &[], body).await
    }

    /// Sends `body`, its media type and its bytes, to `path` with `query`
    /// and `headers`, by `method`: a write, such as an upload.
    pub(super) async fn write_bytes<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, &str)],
        headers: &[(&str, &str)],
        body: (&str, &[u8]),
    ) -> Result<Wrote<T>, ApiError> {
        let url = self.url(path, query)?;
        let max = Self::MAX_BODY;
        let reply = self.call(method, url, headers, Some(body), max).await?;
        Ok(Self::wrote(reply))
    }

    /// Opens a resumable upload: POSTs `metadata` to `path` with `query`
    /// and `headers`, for the session's URL, which the answer's `Location`
    /// names. That URL carries the session's own authority, so it must be
    /// under `path`'s own URL, as [`helpers::under`] says, and is never
    /// logged nor shown.
    pub(super) async fn session(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
        headers: &[(&str, &str)],
        metadata: &Value,
    ) -> Result<Url, ApiError> {
        let url = self.url(path, query)?;
        let own = self.url(path, &[])?;
        let body = helpers::json(metadata);
        let body = Some(("application/json; charset=UTF-8", body.as_slice()));
        let max = Self::MAX_BODY;
        let reply = self.call(Method::POST, url, headers, body, max).await?;
        let location = match reply {
            Reply::Body(_, location) => location,
            Reply::Unread => None,
            Reply::Unanswered(why) => return Err(ApiError::Later(why)),
        };
        let session = location.and_then(|link| helpers::under(&link, &own));
        session.ok_or_else(|| {
            let name = S::NAME;
            ApiError::Refused(format!(
                "{name} answered no upload address of its own, so nothing \
                 was sent"
            ))
        })
    }

    /// PUTs `data`, the whole file, to `session`, the URL that
    /// [`Self::session`] opened, for what the upload made. The URL carries
    /// its own authority, so no token goes with it.
    pub(super) async fn finish<T: DeserializeOwned>(
        &self,
        session: Url,
        data: &[u8],
    ) -> Result<Wrote<T>, ApiError> {
        let body = Some(("application/octet-stream", data));
        let request = self.request(Method::PUT, session, &[], body);
        match self.answer(request, Self::MAX_BODY).await? {
            Some(reply) => Ok(Self::wrote(reply)),
            None => {
                let name = S::NAME;
                Err(ApiError::Refused(format!(
                    "{name} refused the upload: its session ended"
                )))
            }
        }
    }

    /// A write's `reply`: what it made, if the reply says it whole.
    fn wrote<T: DeserializeOwned>(reply: Reply) -> Wrote<T> {
        match reply {
            Reply::Body(body, _) =>
                serde_json::from_slice(&body).map_or(Wrote::Unread, Wrote::Done),
            Reply::Unread => Wrote::Unread,
            Reply::Unanswered(_) => Wrote::Unanswered,
        }
    }

    /// PUTs `data` to `link`, an upload's URL that the API answered, as
    /// bytes `range` of a file, which `Content-Range` names. The link
    /// carries its own authority, so no token goes with it, and must be
    /// under the API's base or `uploads`.
    pub(super) async fn upload(
        &self,
        link: &str,
        uploads: &str,
        range: &str,
        data: &[u8],
    ) -> Result<Wrote<()>, ApiError> {
        let url = match self.link(link, uploads) {
            Ok(url) => url,
            Err(_) => self.link(link, self.base.as_str())?,
        };
        let body = Some(("application/octet-stream", data));
        let request = self
            .request(Method::PUT, url, &[], body)
            .header(header::CONTENT_RANGE, range);
        match self.answer(request, Self::MAX_BODY).await? {
            Some(Reply::Body(..) | Reply::Unread) => Ok(Wrote::Done(())),
            Some(Reply::Unanswered(_)) => Ok(Wrote::Unanswered),
            None => {
                let name = S::NAME;
                Err(ApiError::Refused(format!(
                    "{name} refused the upload: its session ended"
                )))
            }
        }
    }

    /// Calls `path` with `query` by `method`, with `body` if any, for an
    /// answer that is its status alone: a write.
    pub(super) async fn act(
        &self,
        method: Method,
        path: &[&str],
        query: &[(&str, &str)],
        body: Option<&Value>,
    ) -> Result<Wrote<()>, ApiError> {
        let url = self.url(path, query)?;
        let body = body.map(helpers::json);
        let body = body.as_deref().map(|body| ("application/json", body));
        let max = Self::MAX_BODY;
        let reply = self.call(method, url, &[], body, max).await?;
        Ok(match reply {
            Reply::Body(..) | Reply::Unread => Wrote::Done(()),
            Reply::Unanswered(_) => Wrote::Unanswered,
        })
    }

    /// `link`, a URL the API answered, if it is under `base`.
    fn link(&self, link: &str, base: &str) -> Result<Url, ApiError> {
        Url::parse(link)
            .ok()
            .filter(|url| url.as_str().starts_with(base))
            .ok_or_else(|| {
                let name = S::NAME;
                ApiError::Refused(format!("{name} linked to another host"))
            })
    }

    /// The URL of `path`, each of whose segments is encoded, with `query`.
    fn url(
        &self,
        path: &[&str],
        query: &[(&str, &str)],
    ) -> Result<Url, ApiError> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|()| {
                let name = S::NAME;
                ApiError::Refused(format!("{name}'s URL is malformed"))
            })?
            .pop_if_empty()
            .extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        Ok(url)
    }

    /// What a read's `reply` holds.
    fn read<T: DeserializeOwned>(reply: Reply) -> Result<T, ApiError> {
        let name = S::NAME;
        serde_json::from_slice(&Self::content(reply)?).map_err(|_| {
            ApiError::Refused(format!("{name}'s answer wasn't understood"))
        })
    }

    /// A read's `reply`, as it came.
    fn content(reply: Reply) -> Result<Vec<u8>, ApiError> {
        let name = S::NAME;
        match reply {
            Reply::Body(body, _) => Ok(body),
            Reply::Unread => Err(ApiError::Refused(format!(
                "{name}'s answer is too long to read"
            ))),
            Reply::Unanswered(why) => Err(ApiError::Later(why)),
        }
    }

    /// Calls `url` by `method`, with `headers`, and `body`, its media type
    /// and its bytes, if any, for an answer of at most `max_body` bytes. A
    /// 401 forgets the token and tries once more with a fresh one. An error
    /// is a call that never left, or that the provider refused, so nothing
    /// happened.
    async fn call(
        &self,
        method: Method,
        url: Url,
        headers: &[(&str, &str)],
        body: Option<(&str, &[u8])>,
        max_body: usize,
    ) -> Result<Reply, ApiError> {
        let id = &self.connection.id;
        for _ in 0..2 {
            let token = self.source.access_token(id).await?;
            let request = self
                .request(method.clone(), url.clone(), headers, body)
                .bearer_auth(token.expose());
            match self.answer(request, max_body).await? {
                Some(reply) => return Ok(reply),
                None => self.source.invalidate(id),
            }
        }
        let (name, address) = (S::NAME, self.address());
        Err(ApiError::Refused(format!(
            "{name} refused the connection to {address}: the user must \
             connect it again, in Settings"
        )))
    }

    /// A call of `url` by `method`, with `body`, its media type and its
    /// bytes, if any, and `headers` besides those every call sends.
    fn request(
        &self,
        method: Method,
        url: Url,
        headers: &[(&str, &str)],
        body: Option<(&str, &[u8])>,
    ) -> RequestBuilder {
        let sent = body.map_or(0, |(_, data)| data.len());
        let timeout =
            Self::TIMEOUT.as_secs() + (sent / Self::MIN_UPLOAD_RATE) as u64;
        let mut request = self
            .http
            .request(method.clone(), url)
            .timeout(Duration::from_secs(timeout));
        for (header, value) in S::HEADERS.iter().chain(headers) {
            request = request.header(*header, *value);
        }
        match body {
            Some((media_type, data)) => request
                .header(header::CONTENT_TYPE, media_type)
                .body(data.to_vec()),
            // A write without a body says so, as Graph asks.
            None if method != Method::GET =>
                request.header(header::CONTENT_LENGTH, "0"),
            None => request,
        }
    }

    /// The answer to `request`, of at most `max_body` bytes; `None` for a
    /// 401.
    async fn answer(
        &self,
        request: RequestBuilder,
        max_body: usize,
    ) -> Result<Option<Reply>, ApiError> {
        let name = S::NAME;
        // No error carries the URL, which holds what the call is about.
        let cut_off =
            || format!("{name}'s answer was cut off; try again later");
        let response = match request.send().await {
            Ok(response) => response,
            Err(e) if e.is_connect() || e.is_builder() =>
                return Err(ApiError::Later(format!(
                    "Couldn't reach {name}; try again later"
                ))),
            Err(e) if e.is_timeout() =>
                return Ok(Some(Reply::Unanswered(format!(
                    "{name} didn't answer in time; try again later"
                )))),
            Err(_) => return Ok(Some(Reply::Unanswered(cut_off()))),
        };
        let status = response.status();
        if status.is_server_error() {
            let why = format!("{name} is failing for now; try again later");
            return Ok(Some(Reply::Unanswered(why)));
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            return Err(Self::limited(helpers::retry_after(&response)));
        }
        let location = response.headers().get(header::LOCATION);
        let location = location.and_then(|value| value.to_str().ok());
        let location = location.map(str::to_owned);
        let body = match Backend::body(response, max_body).await {
            Ok(body) => body,
            Err(BackendError::TooLong { .. }) if status.is_success() =>
                return Ok(Some(Reply::Unread)),
            // A refusal's words come from its status alone.
            Err(BackendError::TooLong { .. }) => Vec::new(),
            Err(_) => return Ok(Some(Reply::Unanswered(cut_off()))),
        };
        match status {
            StatusCode::UNAUTHORIZED => Ok(None),
            status if status.is_success() =>
                Ok(Some(Reply::Body(body, location))),
            status => Err(self.refusal(status, &body)),
        }
    }

    /// The error that `status` and `body`, the provider's error, say.
    fn refusal(&self, status: StatusCode, body: &[u8]) -> ApiError {
        let call = Refused {
            address: self.address(),
            grant: self.grant,
        };
        if let Some(error) = S::refusal(status, body, &call) {
            return error;
        }
        let name = S::NAME;
        if matches!(status, StatusCode::NOT_FOUND | StatusCode::GONE) {
            return ApiError::Refused(format!("{name} has nothing by that id"));
        }
        let error = serde_json::from_slice::<ErrorBody>(body).ok();
        let message = error.as_ref().map_or("", |body| &body.error.message);
        let message = message
            .chars()
            .filter(|c| !c.is_control())
            .take(Self::MAX_MESSAGE)
            .collect::<String>();
        match message.is_empty() {
            true =>
                ApiError::Refused(format!("{name} refused, answering {status}")),
            false => ApiError::Refused(format!("{name} refused: {message}")),
        }
    }

    /// A provider's limit on how often lexe.bot calls it, which lifts in
    /// `retry_after` seconds if it said.
    pub(super) fn limited(retry_after: Option<u64>) -> ApiError {
        let name = S::NAME;
        let when = match retry_after {
            Some(secs) => format!("in {secs} seconds"),
            None => "later".to_owned(),
        };
        ApiError::Later(format!(
            "{name} limits how often lexe.bot calls it; try again {when}"
        ))
    }
}

impl Refused<'_> {
    /// What the grant gives, in words.
    pub(super) fn kind(&self) -> &'static str {
        match self.grant {
            Grant::Mail => "mail",
            Grant::Files => "files",
            _ => "calendar",
        }
    }

    /// A refusal for a token that lacks the grant's scopes, at `name`.
    pub(super) fn ungranted(&self, name: &str) -> ApiError {
        let (address, kind) = (self.address, self.kind());
        ApiError::Refused(format!(
            "{name} says the connection to {address} doesn't grant its \
             {kind}: the user must connect {address}'s {kind} again, in \
             Settings"
        ))
    }
}

mod helpers {
    use super::*;

    /// `link` parsed, if it is `own` or under it: the same scheme, host
    /// and port, no user, and `own`'s path, with a query or more of the
    /// path after it.
    pub(super) fn under(link: &str, own: &Url) -> Option<Url> {
        let url = Url::parse(link).ok()?;
        let rest = url.as_str().strip_prefix(own.as_str())?;
        let under = rest.is_empty() || rest.starts_with(['?', '/']);
        under.then_some(url)
    }

    /// `body` as a call sends it.
    pub(super) fn json(body: &Value) -> Vec<u8> {
        serde_json::to_vec(body).expect("Serializes")
    }

    /// The seconds that `response`'s `Retry-After` says to wait, if it says
    /// them in seconds.
    pub(super) fn retry_after(response: &reqwest::Response) -> Option<u64> {
        let value = response.headers().get(header::RETRY_AFTER)?;
        value.to_str().ok()?.trim().parse().ok()
    }
}
