//! Dropbox's API errors: a 409 for an endpoint's own, a 403 for access,
//! each naming the error by its tags in `error_summary`, such as
//! `path/not_found/..`
//! (<https://www.dropbox.com/developers/documentation/http/documentation#error-handling>).
//! A token that lacks a scope is a 401, so it reads as any 401 does: the
//! account must be connected again.

use reqwest::StatusCode;
use serde::Deserialize;

use crate::connections::{
    ApiError,
    api::{Refused, Service},
};

/// Dropbox's API, on both its hosts.
pub(super) struct DropboxApi;

/// The part of an error's body that `lexebot` reads.
#[derive(Deserialize)]
struct ErrorBody {
    error_summary: String,
}

impl DropboxApi {
    /// The most of an unknown error's tags that a refusal quotes.
    const MAX_TAGS: usize = 100;
}

impl Service for DropboxApi {
    const NAME: &'static str = "Dropbox";

    fn refusal(
        status: StatusCode,
        body: &[u8],
        _: &Refused<'_>,
    ) -> Option<ApiError> {
        if !matches!(status, StatusCode::CONFLICT | StatusCode::FORBIDDEN) {
            return None;
        }
        let summary = serde_json::from_slice::<ErrorBody>(body).ok()?;
        let tags = summary.error_summary;
        let has = |tag: &str| tags.split('/').any(|t| t == tag);
        let refused = |why: &str| Some(ApiError::Refused(why.to_owned()));
        if has("not_found") {
            return refused("Dropbox has nothing by that id");
        }
        if has("conflict") {
            return refused(
                "A file of that name is already there, so Dropbox added \
                 nothing: choose another name",
            );
        }
        if has("insufficient_space") {
            return refused("The Dropbox is full, so Dropbox added nothing");
        }
        if has("not_folder") {
            return refused("That id is a file's, not a folder's");
        }
        if has("disallowed_name") || has("malformed_path") {
            return refused("Dropbox doesn't allow that name");
        }
        if has("unsupported_file") || has("restricted_content") {
            return refused("Dropbox doesn't let this file be downloaded");
        }
        if has("reset") {
            return refused("The listing changed: ask for its first page");
        }
        if has("too_many_write_operations") {
            return Some(ApiError::Later(
                "Dropbox is busy with this account's other writes; try \
                 again later"
                    .to_owned(),
            ));
        }
        // The tags are Dropbox's names for its errors, never the user's
        // data, but are kept to their alphabet all the same.
        let tags = tags
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '/'))
            .take(Self::MAX_TAGS)
            .collect::<String>();
        let tags = tags.trim_end_matches('/');
        Some(ApiError::Refused(format!("Dropbox refused: {tags}")))
    }
}
