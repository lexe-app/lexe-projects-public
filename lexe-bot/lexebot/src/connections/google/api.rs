//! What Google's APIs answer in their error bodies, after Google's pages
//! on them for Gmail
//! (<https://developers.google.com/workspace/gmail/api/guides/handle-errors>),
//! Calendar
//! (<https://developers.google.com/workspace/calendar/api/guides/errors>)
//! and Drive
//! (<https://developers.google.com/workspace/drive/api/guides/handle-errors>).

use reqwest::StatusCode;
use serde::Deserialize;

use crate::connections::{
    ApiError,
    api::{Api, Refused, Service},
};

/// Gmail's, Calendar's and Drive's APIs.
pub(super) struct GoogleApis;

/// Google's error: `{ error: { code, message, status, errors, details } }`.
#[derive(Deserialize)]
struct ErrorBody {
    error: GoogleError,
}

#[derive(Deserialize)]
struct GoogleError {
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

impl Service for GoogleApis {
    const NAME: &'static str = "Google";

    fn refusal(
        status: StatusCode,
        body: &[u8],
        call: &Refused<'_>,
    ) -> Option<ApiError> {
        if status != StatusCode::FORBIDDEN {
            return None;
        }
        let error = serde_json::from_slice::<ErrorBody>(body).ok()?.error;
        let reasons = error.errors.iter().chain(&error.details);
        let reasons = reasons.map(|r| r.reason.as_str()).collect::<Vec<_>>();
        let any = |of: &[&str]| of.iter().any(|r| reasons.contains(r));
        let scope =
            ["insufficientPermissions", "ACCESS_TOKEN_SCOPE_INSUFFICIENT"];
        let limits = [
            "rateLimitExceeded",
            "userRateLimitExceeded",
            "quotaExceeded",
            "dailyLimitExceeded",
        ];
        if any(&scope) {
            return Some(call.ungranted(Self::NAME));
        }
        if any(&limits) {
            return Some(Api::<Self>::limited(None));
        }
        if any(&["domainPolicy"]) {
            let (address, kind) = (call.address, call.kind());
            return Some(ApiError::Refused(format!(
                "{address}'s organisation doesn't let lexe.bot use its {kind}"
            )));
        }
        let why = if any(&["exportSizeLimitExceeded"]) {
            "Google exports at most 10 MB of a document, and this one is \
             larger"
        } else if any(&["cannotDownloadFile", "fileNotDownloadable"]) {
            "Google doesn't let this account download the file"
        } else if any(&["storageQuotaExceeded"]) {
            "The Drive is full, so Google added nothing"
        } else {
            return None;
        };
        Some(ApiError::Refused(why.to_owned()))
    }
}
