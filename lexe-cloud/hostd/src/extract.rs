//! axum's JSON body, path and query extractors, whose rejections render as
//! an [`ErrorResponse`] like every other error rather than as axum's plain
//! text, after lexe-api's `LxJson` and `extract::{LxPath, LxQuery}`.

// This is the only place where we are allowed to use e.g. `Json` and `Query`.
#![allow(clippy::disallowed_types)]

use axum::{
    extract::{
        FromRequest, FromRequestParts, Request,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use lexe_cloud_core::hostd_api::ErrorResponse;
use serde::{Serialize, de::DeserializeOwned};

/// [`axum::Json`], as an extractor or as a response.
pub struct LxJson<T>(pub T);

/// [`axum::extract::Path`].
pub struct LxPath<T>(pub T);

/// [`axum::extract::Query`].
pub struct LxQuery<T>(pub T);

/// A request the extractors rejected: 400 with the rejection's text.
pub struct LxRejection(String);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for LxJson<T> {
    type Rejection = LxRejection;

    async fn from_request(
        req: Request,
        state: &S,
    ) -> Result<Self, Self::Rejection> {
        axum::Json::from_request(req, state)
            .await
            .map(|axum::Json(t)| Self(t))
            .map_err(LxRejection::from)
    }
}

impl<T: Serialize> IntoResponse for LxJson<T> {
    fn into_response(self) -> Response {
        axum::Json(self.0).into_response()
    }
}

impl<T: DeserializeOwned + Send, S: Send + Sync> FromRequestParts<S>
    for LxPath<T>
{
    type Rejection = LxRejection;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> Result<Self, Self::Rejection> {
        axum::extract::Path::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Path(t)| Self(t))
            .map_err(LxRejection::from)
    }
}

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for LxQuery<T> {
    type Rejection = LxRejection;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> Result<Self, Self::Rejection> {
        axum::extract::Query::from_request_parts(parts, state)
            .await
            .map(|axum::extract::Query(t)| Self(t))
            .map_err(LxRejection::from)
    }
}

impl From<JsonRejection> for LxRejection {
    fn from(rejection: JsonRejection) -> Self {
        Self(rejection.body_text())
    }
}

impl From<PathRejection> for LxRejection {
    fn from(rejection: PathRejection) -> Self {
        Self(rejection.body_text())
    }
}

impl From<QueryRejection> for LxRejection {
    fn from(rejection: QueryRejection) -> Self {
        Self(rejection.body_text())
    }
}

impl IntoResponse for LxRejection {
    fn into_response(self) -> Response {
        let body = ErrorResponse { error: self.0 };
        (StatusCode::BAD_REQUEST, LxJson(body)).into_response()
    }
}
