//! JSON over HTTP, for lexe.bot's backend and lexe.cloud's, which both answer
//! a failure with lexe-api's `ErrorResponse`, and lexe.bot's blobs as bytes.

use std::{fmt, sync::Arc, time::Duration};

use lexe_bot_core::{
    api::{BotErrorKind, ErrorData, ErrorResponse},
    version::{self, Software},
};
use serde::{Serialize, de::DeserializeOwned};

use crate::{
    platform::{HTTP_TIMEOUT, HttpRequest, Method, Platform, SocketMessage},
    remote::{Gone, Outdated},
    view::{ErrorKind, ErrorView},
};

/// A server's API, under `base`.
#[derive(Clone)]
pub(crate) struct Http {
    platform: Arc<dyn Platform>,
    /// Without a trailing slash, e.g. `https://app.lexe.bot/v1`.
    base: String,
    server: Server,
    /// lexe.bot's alone: what this client says it is, in each request's
    /// `Lexe-Bot-Client` header, and who is told when lexe.bot says it is
    /// too old. lexe.cloud hears neither, as a browser would have to ask
    /// its leave to send the header.
    bot: Option<(String, Outdated)>,
    /// Told when lexe.bot refuses an unlocked account's request because the
    /// account was deleted or reset.
    gone: Option<Gone>,
}

/// A server the client calls. Both number their own error codes from 100,
/// so a code means nothing without the server that sent it.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Server {
    /// lexe.bot's backend, whose codes are [`BotErrorKind`]s.
    Bot,
    /// lexe.cloud's control plane, whose codes are its own, or, through its
    /// relay, a host's `HostdErrorKind`s, from 200.
    Cloud,
}

impl fmt::Display for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Bot => "lexe.bot",
            Self::Cloud => "lexe.cloud",
        })
    }
}

/// Why a request failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ApiError {
    /// No answer, or a proxy's in place of the server's.
    #[error("Can't reach {server}")]
    Network { server: Server },
    /// The server refused, with lexe-api's code, which is `server`'s.
    #[error("{message}")]
    Refused {
        server: Server,
        /// The HTTP status, or `None` for a socket closed with the refusal.
        status: Option<u16>,
        code: u16,
        message: String,
        /// What the refusal names, for the kinds that name something.
        data: Option<ErrorData>,
    },
    /// An answer that doesn't parse.
    #[error("{server} gave a malformed answer: {message}")]
    Malformed { server: Server, message: String },
}

impl Http {
    /// The longest answer taken from an API, unless a route says otherwise.
    pub const MAX_RESPONSE: usize = 1024 * 1024;

    /// lexe.bot's API, under `base`, which hears that this client is
    /// `software`: `outdated` is told if lexe.bot says it is too old.
    pub fn bot(
        platform: Arc<dyn Platform>,
        base: String,
        software: &Software,
        outdated: Outdated,
    ) -> Self {
        Self {
            platform,
            base,
            server: Server::Bot,
            bot: Some((software.to_string(), outdated)),
            gone: None,
        }
    }

    /// lexe.cloud's API, under `base`.
    pub fn cloud(platform: Arc<dyn Platform>, base: String) -> Self {
        Self {
            platform,
            base,
            server: Server::Cloud,
            bot: None,
            gone: None,
        }
    }

    /// This API, as an unlocked account's: `gone`, if any, is told when
    /// the account was deleted or reset.
    pub fn telling(&self, gone: Option<Gone>) -> Self {
        Self {
            gone,
            ..self.clone()
        }
    }

    /// Whom this API tells that the unlocked account is gone, if anyone.
    pub fn gone(&self) -> Option<&Gone> {
        self.gone.as_ref()
    }

    /// lexe.bot's refusal, if `message` closes one of its sockets with one:
    /// a 1008, with its `{ code, msg, data }` as the reason. Tells whom the
    /// refusal concerns, as a refused request does.
    pub fn close_refusal(&self, message: &SocketMessage) -> Option<ApiError> {
        self.bot.as_ref()?;
        let SocketMessage::Close { code: 1008, reason } = message else {
            return None;
        };
        let error = serde_json::from_str::<ErrorResponse>(reason).ok()?;
        Some(self.refused(None, error))
    }

    /// Tells whom lexe.bot's refusal `error` concerns: this API's `gone`, if
    /// the account was deleted or reset, and the client, if it is too old,
    /// for the server or the account's log.
    fn tell(&self, error: &ErrorResponse) {
        let Some((_, outdated)) = &self.bot else {
            return;
        };
        let notice = match error.kind() {
            Some(BotErrorKind::AccountDeleted) => ErrorView::account_deleted(),
            Some(BotErrorKind::AccountReset) => {
                let reset_at = error.data.as_ref().and_then(|d| d.reset_at);
                ErrorView::account_reset(reset_at)
            }
            Some(BotErrorKind::UpdateRequired) =>
                return outdated.tell(&error.msg),
            Some(BotErrorKind::WrongEpoch) =>
                return outdated.tell(Outdated::RESET),
            _ => return,
        };
        if let Some(gone) = &self.gone {
            gone.tell(notice);
        }
    }

    pub async fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        token: Option<&str>,
    ) -> Result<T, ApiError> {
        self.get_at_most(path, token, Self::MAX_RESPONSE).await
    }

    /// [`Self::get`], of an answer of at most `max` bytes.
    pub async fn get_at_most<T: DeserializeOwned>(
        &self,
        path: &str,
        token: Option<&str>,
        max: usize,
    ) -> Result<T, ApiError> {
        self.send(Method::Get, path, None, token, max).await
    }

    pub async fn post<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        token: Option<&str>,
    ) -> Result<T, ApiError> {
        let body = serde_json::to_vec(body).expect("Requests serialize");
        let max = Self::MAX_RESPONSE;
        self.send(Method::Post, path, Some(body), token, max).await
    }

    pub async fn put<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        token: Option<&str>,
    ) -> Result<T, ApiError> {
        let body = serde_json::to_vec(body).expect("Requests serialize");
        let max = Self::MAX_RESPONSE;
        self.send(Method::Put, path, Some(body), token, max).await
    }

    pub async fn delete<T: DeserializeOwned>(
        &self,
        path: &str,
        token: Option<&str>,
    ) -> Result<T, ApiError> {
        let max = Self::MAX_RESPONSE;
        self.send(Method::Delete, path, None, token, max).await
    }

    pub async fn delete_with<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        token: Option<&str>,
    ) -> Result<T, ApiError> {
        let body = serde_json::to_vec(body).expect("Requests serialize");
        let max = Self::MAX_RESPONSE;
        self.send(Method::Delete, path, Some(body), token, max)
            .await
    }

    /// Puts `bytes` at `path`, unless that takes longer than `timeout`.
    pub async fn put_bytes<T: DeserializeOwned>(
        &self,
        path: &str,
        bytes: Vec<u8>,
        token: &str,
        timeout: Duration,
    ) -> Result<T, ApiError> {
        let request = Request {
            method: Method::Put,
            path,
            body: Some((bytes, OCTET_STREAM)),
            accept: JSON,
            token: Some(token),
            max_response_len: Self::MAX_RESPONSE,
            timeout,
        };
        let body = self.fetch(request).await?;
        self.parse(&body)
    }

    /// The bytes at `path`, at most `max` of them, unless they take longer
    /// than `timeout`.
    pub async fn get_bytes(
        &self,
        path: &str,
        token: &str,
        max: usize,
        timeout: Duration,
    ) -> Result<Vec<u8>, ApiError> {
        let request = Request {
            method: Method::Get,
            path,
            body: None,
            accept: OCTET_STREAM,
            token: Some(token),
            max_response_len: max,
            timeout,
        };
        self.fetch(request).await
    }

    async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        token: Option<&str>,
        max_response_len: usize,
    ) -> Result<T, ApiError> {
        let request = Request {
            method,
            path,
            body: body.map(|body| (body, JSON)),
            accept: JSON,
            token,
            max_response_len,
            timeout: HTTP_TIMEOUT,
        };
        let body = self.fetch(request).await?;
        self.parse(&body)
    }

    /// `body`, a success's, as JSON.
    fn parse<T: DeserializeOwned>(&self, body: &[u8]) -> Result<T, ApiError> {
        serde_json::from_slice(body).map_err(|e| ApiError::Malformed {
            server: self.server,
            message: e.to_string(),
        })
    }

    /// Makes `request`: the response's body, if its status is a success.
    async fn fetch(&self, request: Request<'_>) -> Result<Vec<u8>, ApiError> {
        let mut headers = vec![("accept".to_owned(), request.accept.into())];
        if let Some((_, content_type)) = &request.body {
            headers.push(("content-type".into(), (*content_type).into()));
        }
        if let Some(token) = request.token {
            headers.push(("authorization".into(), format!("Bearer {token}")));
        }
        if let Some((software, _)) = &self.bot {
            headers.push((version::HEADER.into(), software.clone()));
        }
        let request = HttpRequest {
            method: request.method,
            url: format!("{}{}", self.base, request.path),
            headers,
            body: request.body.map(|(body, _)| body),
            max_response_len: request.max_response_len,
            timeout: request.timeout,
        };
        let fetched = self.platform.fetch(request).await;
        let response = fetched.map_err(|e| self.unreachable(e))?;
        if (200..300).contains(&response.status) {
            return Ok(response.body);
        }
        let status = response.status;
        let error = match serde_json::from_slice(&response.body) {
            Ok(error) => error,
            // A proxy in front of the server answers for it when it is down
            // or slow.
            Err(_) if (502..=504).contains(&status) =>
                return Err(self.unreachable(format!("a proxy said {status}"))),
            Err(_) => ErrorResponse {
                code: BotErrorKind::Server.code(),
                msg: String::from_utf8_lossy(&response.body).into_owned(),
                data: None,
            },
        };
        Err(self.refused(Some(status), error))
    }

    /// The server's refusal `error`, of a request with HTTP `status` or of a
    /// socket. Tells whom it concerns.
    fn refused(&self, status: Option<u16>, error: ErrorResponse) -> ApiError {
        self.tell(&error);
        ApiError::Refused {
            server: self.server,
            status,
            code: error.code,
            message: error.msg,
            data: error.data,
        }
    }

    /// This API's server can't be reached, for `why`, which only the log
    /// hears: the user can do nothing with it.
    pub fn unreachable(&self, why: impl fmt::Display) -> ApiError {
        let server = self.server;
        tracing::warn!("Can't reach {server}: {why}");
        ApiError::Network { server }
    }
}

/// A request, as [`Http::fetch`] makes it.
struct Request<'a> {
    method: Method,
    /// Under the API's base.
    path: &'a str,
    /// The body, with its content type.
    body: Option<(Vec<u8>, &'static str)>,
    /// The content type taken in a success; a failure's is always JSON.
    accept: &'static str,
    token: Option<&'a str>,
    max_response_len: usize,
    timeout: Duration,
}

const JSON: &str = "application/json";
const OCTET_STREAM: &str = "application/octet-stream";

impl ApiError {
    /// lexe.bot's error kind, if lexe.bot refused with one. lexe.cloud's
    /// refusals have none, as the same code means another kind there.
    pub fn bot_kind(&self) -> Option<BotErrorKind> {
        match self {
            Self::Refused {
                server: Server::Bot,
                code,
                ..
            } => BotErrorKind::from_code(*code),
            Self::Refused { .. }
            | Self::Network { .. }
            | Self::Malformed { .. } => None,
        }
    }

    /// A refusal's code.
    pub fn code(&self) -> Option<u16> {
        match self {
            Self::Refused { code, .. } => Some(*code),
            Self::Network { .. } | Self::Malformed { .. } => None,
        }
    }

    /// Whether the request may have gone through with no answer that says
    /// so: none came, or the server failed, or what came doesn't parse.
    pub fn unanswered(&self) -> bool {
        match self {
            Self::Network { .. } | Self::Malformed { .. } => true,
            Self::Refused { status, .. } =>
                status.is_some_and(|status| status >= 500),
        }
    }

    /// The payment a refusal names: with `PaymentPending`, the one under
    /// way.
    pub fn payment_id(&self) -> Option<i64> {
        match self {
            Self::Refused { data, .. } => data.as_ref()?.payment_id,
            Self::Network { .. } | Self::Malformed { .. } => None,
        }
    }

    /// When the account was reset, with `AccountReset`.
    pub fn reset_at(&self) -> Option<u64> {
        match self {
            Self::Refused { data, .. } => data.as_ref()?.reset_at,
            Self::Network { .. } | Self::Malformed { .. } => None,
        }
    }

    /// What to tell the user.
    pub fn view(&self) -> ErrorView {
        // These read the same wherever the client learns of them.
        match self.bot_kind() {
            Some(BotErrorKind::AccountDeleted) =>
                return ErrorView::account_deleted(),
            Some(BotErrorKind::AccountReset) =>
                return ErrorView::account_reset(self.reset_at()),
            Some(BotErrorKind::BadCode) => return ErrorView::bad_code(),
            Some(BotErrorKind::EmailTaken) => return ErrorView::email_taken(),
            _ => (),
        }
        let kind = match (self, self.bot_kind()) {
            (Self::Network { server }, _) =>
                return ErrorView::unreachable(server),
            (_, Some(BotErrorKind::BadLogin)) => ErrorKind::BadLogin,
            (_, Some(BotErrorKind::RateLimited)) => ErrorKind::RateLimited,
            (_, Some(BotErrorKind::InviteRequired)) => ErrorKind::Invite,
            (_, Some(BotErrorKind::NoCredit)) => ErrorKind::NoCredit,
            (_, Some(BotErrorKind::LinkGone)) => ErrorKind::LinkGone,
            (_, Some(BotErrorKind::NothingToResume)) =>
                ErrorKind::NothingToResume,
            (_, Some(BotErrorKind::SignupOpen)) => ErrorKind::SignupOpen,
            _ => ErrorKind::Other,
        };
        ErrorView::new(kind, self.to_string())
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn refused(server: Server, status: u16, code: u16) -> ApiError {
        ApiError::Refused {
            server,
            status: Some(status),
            code,
            message: "Its words".to_owned(),
            data: None,
        }
    }

    /// lexe.cloud numbers its errors from 100 as lexe.bot does, with other
    /// meanings, so its codes read as none of lexe.bot's kinds: its
    /// `AccountFrozen` (105) is no bad login, nor its `NotOpened` (118) a
    /// deleted account. lexe.bot's own 105 is still a bad login.
    #[test]
    fn reads_a_code_by_the_server_that_sent_it() {
        let words = ErrorView::new(ErrorKind::Other, "Its words");
        for code in [105, 118] {
            let cloud = refused(Server::Cloud, 403, code);
            assert_eq!(cloud.bot_kind(), None);
            assert_eq!(cloud.view(), words);
        }

        let bad_login = refused(Server::Bot, 401, 105);
        assert_eq!(bad_login.bot_kind(), Some(BotErrorKind::BadLogin));
        assert_eq!(bad_login.view().kind, ErrorKind::BadLogin);
    }

    /// A later release of either server may answer with a code this
    /// version doesn't know: it shows the server's words, as no kind.
    #[test]
    fn shows_an_unknown_code_from_either_server_as_its_words() {
        let words = ErrorView::new(ErrorKind::Other, "Its words");
        for server in [Server::Bot, Server::Cloud] {
            let unknown = refused(server, 409, 199);
            assert_eq!(unknown.bot_kind(), None);
            assert_eq!(unknown.view(), words);
        }
    }
}
