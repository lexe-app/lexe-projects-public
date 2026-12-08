//! What Graph answers in its error bodies, after its page on errors
//! (<https://learn.microsoft.com/en-us/graph/errors>), how it pages a list
//! (<https://learn.microsoft.com/en-us/graph/paging>), and the types that
//! its mail and calendars share.

use reqwest::StatusCode;
use serde::{Deserialize, de::DeserializeOwned};

use crate::{
    connections::{
        ApiError,
        api::{Api, Refused, Service},
    },
    html,
};

/// Microsoft Graph.
pub(super) struct Graph;

/// A page of a list: its items, and the next page's URL if there is one.
#[derive(Deserialize)]
pub(super) struct Page<T> {
    pub value: Vec<T>,
    #[serde(rename = "@odata.nextLink")]
    pub next_link: Option<String>,
}

/// A mail's sender or recipient, an event's organizer or attendee.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Recipient {
    pub email_address: EmailAddress,
}

#[derive(Deserialize)]
pub(super) struct EmailAddress {
    pub name: Option<String>,
    pub address: Option<String>,
}

/// A mail's or an event's body: HTML, unless written as text.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ItemBody {
    content_type: String,
    #[serde(default)]
    content: String,
}

/// Graph's error: `{ error: { code, message, innerError } }`.
#[derive(Deserialize)]
struct ErrorBody {
    error: GraphError,
}

#[derive(Deserialize)]
struct GraphError {
    #[serde(default)]
    code: String,
}

impl Service for Graph {
    const NAME: &'static str = "Microsoft";
    /// Ids that stay a mail's or an event's as it moves, and a draft's once
    /// sent (<https://learn.microsoft.com/en-us/graph/outlook-immutable-id>),
    /// and times in UTC, as the tools take them apart into their own.
    const HEADERS: &'static [(&'static str, &'static str)] = &[
        ("Prefer", "IdType=\"ImmutableId\""),
        ("Prefer", "outlook.timezone=\"UTC\""),
    ];

    /// Graph's codes for mail and calendars are Exchange's
    /// (<https://learn.microsoft.com/en-us/exchange/client-developer/web-service-reference/responsecode>),
    /// and those for a drive OneDrive's
    /// (<https://learn.microsoft.com/en-us/onedrive/developer/rest-api/concepts/errors>).
    /// No Graph page lists `MailboxNotEnabledForRESTAPI`: Microsoft's Q&A
    /// has it for a mailbox that Graph can't reach, such as a work
    /// account's without Exchange Online.
    fn refusal(
        status: StatusCode,
        body: &[u8],
        call: &Refused<'_>,
    ) -> Option<ApiError> {
        let code = serde_json::from_slice::<ErrorBody>(body).ok()?.error.code;
        let (address, kind) = (call.address, call.kind());
        match code.as_str() {
            "ErrorAccessDenied" | "AccessDenied" | "accessDenied"
                if status == StatusCode::FORBIDDEN =>
                Some(call.ungranted(Self::NAME)),
            "nameAlreadyExists" => Some(ApiError::Refused(
                "A file of that name is already there, in lexe.bot's folder \
                 in OneDrive, so nothing was uploaded: give another `name`"
                    .to_owned(),
            )),
            "MailboxNotEnabledForRESTAPI" => Some(ApiError::Refused(format!(
                "{address} has no Outlook {kind} that lexe.bot can reach: \
                 Microsoft says its mailbox is inactive, deleted, or kept on \
                 its organisation's own servers"
            ))),
            "ErrorQuotaExceeded" =>
                Some(ApiError::Refused(format!("{address}'s mailbox is full"))),
            _ => None,
        }
    }
}

impl ItemBody {
    /// Its text. Graph's own text mangles emoji, so its HTML is made text
    /// here.
    pub fn text(&self) -> String {
        match self.content_type.eq_ignore_ascii_case("html") {
            true => html::text(&self.content),
            false => self.content.clone(),
        }
    }
}

/// The items of the pages that `first` begins, those `keep` takes, until
/// `limit` are kept or `pages` pages are read.
pub(super) async fn collect<T: DeserializeOwned>(
    api: &Api<Graph>,
    first: Page<T>,
    limit: usize,
    pages: usize,
    keep: impl Fn(&T) -> bool,
) -> Result<Vec<T>, ApiError> {
    let mut page = first;
    let mut kept = Vec::new();
    for read in 1.. {
        kept.extend(page.value.into_iter().filter(|item| keep(item)));
        let next = page.next_link.filter(|_| kept.len() < limit);
        let Some(next) = next.filter(|_| read < pages) else {
            break;
        };
        page = api.get_link(&next).await?;
    }
    kept.truncate(limit);
    Ok(kept)
}
