//! JSON over HTTP, for lexe.bot's backend and lexe.cloud's, which both answer
//! a failure with lexe-api's `ErrorResponse`.

use std::sync::Arc;

use lexe_bot_core::api::{BotErrorKind, ErrorData, ErrorResponse};
use serde::{Serialize, de::DeserializeOwned};

use crate::{
    platform::{HttpRequest, Method, Platform},
    remote::Gone,
    view::{ErrorKind, ErrorView},
};

/// A server's API, under `base`.
#[derive(Clone)]
pub(crate) struct Http {
    platform: Arc<dyn Platform>,
    /// Without a trailing slash, e.g. `https://lexe.bot/v1`.
    base: String,
    /// Names the server in errors.
    name: &'static str,
    /// Told when lexe.bot refuses an unlocked account's request because the
    /// account was deleted.
    gone: Option<Gone>,
}

/// Why a request failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ApiError {
    /// No answer.
    #[error("Can't reach {server}: {message}")]
    Network {
        server: &'static str,
        message: String,
    },
    /// The server refused, with lexe-api's code.
    #[error("{message}")]
    Refused {
        status: u16,
        code: u16,
        message: String,
        /// What the refusal names, for the kinds that name something.
        data: Option<ErrorData>,
    },
    /// An answer that doesn't parse.
    #[error("{server} gave a malformed answer: {message}")]
    Malformed {
        server: &'static str,
        message: String,
    },
}

impl Http {
    /// The longest answer taken from an API, unless a route says otherwise.
    pub const MAX_RESPONSE: usize = 1024 * 1024;

    pub fn new(
        platform: Arc<dyn Platform>,
        base: String,
        name: &'static str,
    ) -> Self {
        Self {
            platform,
            base,
            name,
            gone: None,
        }
    }

    /// This API, as an unlocked account's: `gone`, if any, is told when
    /// the account was deleted.
    pub fn telling(&self, gone: Option<Gone>) -> Self {
        Self {
            gone,
            ..self.clone()
        }
    }

    /// Tells this API's `gone` that the account was deleted.
    pub fn account_deleted(&self) {
        if let Some(gone) = &self.gone {
            gone.tell();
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

    async fn send<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        token: Option<&str>,
        max_response_len: usize,
    ) -> Result<T, ApiError> {
        let mut headers =
            vec![("accept".to_owned(), "application/json".into())];
        if body.is_some() {
            headers.push(("content-type".into(), "application/json".into()));
        }
        if let Some(token) = token {
            headers.push(("authorization".into(), format!("Bearer {token}")));
        }
        let request = HttpRequest {
            method,
            url: format!("{}{path}", self.base),
            headers,
            body,
            max_response_len,
        };
        let response = self.platform.fetch(request).await.map_err(|e| {
            ApiError::Network {
                server: self.name,
                message: e.to_string(),
            }
        })?;
        let malformed = |e: serde_json::Error| ApiError::Malformed {
            server: self.name,
            message: e.to_string(),
        };
        if (200..300).contains(&response.status) {
            return serde_json::from_slice(&response.body).map_err(malformed);
        }
        let error = serde_json::from_slice::<ErrorResponse>(&response.body);
        let error = error.unwrap_or_else(|_| ErrorResponse {
            code: BotErrorKind::Server.code(),
            msg: String::from_utf8_lossy(&response.body).into_owned(),
            data: None,
        });
        if error.code == BotErrorKind::AccountDeleted.code() {
            self.account_deleted();
        }
        Err(ApiError::Refused {
            status: response.status,
            code: error.code,
            message: error.msg,
            data: error.data,
        })
    }
}

impl ApiError {
    /// lexe.bot's error kind, if it refused with one.
    pub fn bot_kind(&self) -> Option<BotErrorKind> {
        match self {
            Self::Refused { code, .. } => BotErrorKind::from_code(*code),
            Self::Network { .. } | Self::Malformed { .. } => None,
        }
    }

    /// Whether the request may have gone through with no answer that says
    /// so: none came, or the server failed, or what came doesn't parse.
    pub fn unanswered(&self) -> bool {
        match self {
            Self::Network { .. } | Self::Malformed { .. } => true,
            Self::Refused { status, .. } => *status >= 500,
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

    /// What to tell the user.
    pub fn view(&self) -> ErrorView {
        // These read the same wherever the client learns of them.
        match self.bot_kind() {
            Some(BotErrorKind::AccountDeleted) =>
                return ErrorView::account_deleted(),
            Some(BotErrorKind::BadCode) => return ErrorView::bad_code(),
            Some(BotErrorKind::EmailTaken) => return ErrorView::email_taken(),
            _ => (),
        }
        let kind = match (self, self.bot_kind()) {
            (Self::Network { .. }, _) => ErrorKind::Network,
            (_, Some(BotErrorKind::BadLogin)) => ErrorKind::BadLogin,
            (_, Some(BotErrorKind::RateLimited)) => ErrorKind::RateLimited,
            (_, Some(BotErrorKind::InviteRequired)) => ErrorKind::Invite,
            (_, Some(BotErrorKind::NoCredit)) => ErrorKind::NoCredit,
            _ => ErrorKind::Other,
        };
        ErrorView::new(kind, self.to_string())
    }
}
