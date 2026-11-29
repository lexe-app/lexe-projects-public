//! The fake's Gmail: an in-memory mailbox for each account, which a search,
//! a read, an attachment's fetch, a draft and a send reach as `lexebot`
//! calls them, after the reference pages that `connections::google::gmail`
//! lists. A draft or a send takes its message as `raw`, or uploaded.

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, RawQuery},
};
use base64::engine::general_purpose::URL_SAFE;
use jiff::fmt::rfc2822;

use super::*;
use crate::test_utils::{mail::FakeMail, mime::Parsed};

/// The scopes that let a call read mail, and those that let it write.
const READ: &[&str] = &["gmail.readonly", "gmail.modify"];
const COMPOSE: &[&str] = &["gmail.compose", "gmail.modify"];
const SEND: &[&str] = &["gmail.send", "gmail.compose", "gmail.modify"];

/// An account's mail.
#[derive(Default)]
pub struct FakeMailbox {
    mails: Vec<FakeMail>,
    sent: Vec<Written>,
    drafts: Vec<Written>,
}

/// A mail written by a draft or a send: the thread it joins, and the
/// message, as `lexebot` wrote it.
#[derive(Clone, Debug)]
pub struct Written {
    pub thread: Option<String>,
    pub message: String,
}

impl FakeGoogle {
    /// Puts `mail` in `account`'s mailbox.
    pub fn add_mail(&self, account: &GoogleAccount, mail: FakeMail) {
        let mut inner = self.state.inner.lock().unwrap();
        let mailbox = inner.mailboxes.entry(account.subject.clone());
        mailbox.or_default().mails.push(mail);
    }

    /// What `account` sent.
    pub fn sent(&self, account: &GoogleAccount) -> Vec<Written> {
        let inner = self.state.inner.lock().unwrap();
        let mailbox = inner.mailboxes.get(&account.subject);
        mailbox
            .map(|mailbox| mailbox.sent.clone())
            .unwrap_or_default()
    }

    /// What `account` drafted.
    pub fn drafts(&self, account: &GoogleAccount) -> Vec<Written> {
        let inner = self.state.inner.lock().unwrap();
        let mailbox = inner.mailboxes.get(&account.subject);
        mailbox
            .map(|mailbox| mailbox.drafts.clone())
            .unwrap_or_default()
    }
}

impl FakeMail {
    /// Whether it matches every term of `q`, a search's, as Gmail's search
    /// box takes it; `None` for a term the fake doesn't know.
    fn matches(&self, q: &str) -> Option<bool> {
        let has = |field: &str, value: &str| {
            field.to_lowercase().contains(&value.to_lowercase())
        };
        let label = |label: &str| self.has_label(label);
        let mut matched = true;
        for term in terms(q) {
            let quoted = |value: &str| {
                let value = value.strip_prefix('"')?.strip_suffix('"')?;
                Some(value.to_owned())
            };
            let (operator, value) = match term.starts_with('"') {
                true => ("", term.as_str()),
                false => term.split_once(':').unwrap_or(("", term.as_str())),
            };
            let is = match operator {
                "" => {
                    let word = quoted(&term)?;
                    let text = [&self.from, &self.to, &self.subject];
                    let bodies = [&self.text, &self.html].into_iter().flatten();
                    text.into_iter().chain(bodies).any(|f| has(f, &word))
                }
                "from" => has(&self.from, &quoted(value)?),
                "to" =>
                    has(&self.to, &quoted(value)?)
                        || has(&self.cc, &quoted(value)?),
                "subject" => has(&self.subject, &quoted(value)?),
                "after" => self.at.as_second() >= value.parse::<i64>().ok()?,
                "before" => self.at.as_second() < value.parse::<i64>().ok()?,
                "is" if value == "unread" => label("UNREAD"),
                "is" if value == "read" => !label("UNREAD"),
                "in" => match value {
                    "inbox" | "sent" | "spam" | "trash" => label(value),
                    "drafts" => label("DRAFT"),
                    _ => return None,
                },
                "label" => label(&quoted(value)?),
                _ => return None,
            };
            matched &= is;
        }
        // Spam and the trash are left out unless asked for.
        let asked = |place: &str| q.contains(&format!("in:{place}"));
        let kept = (!label("SPAM") || asked("spam"))
            && (!label("TRASH") || asked("trash"));
        Some(matched && kept)
    }

    /// As `messages.get` answers it, in `format`, with only `headers` if
    /// its metadata.
    fn json(&self, format: &str, headers: &[String]) -> Value {
        let date = rfc2822::DateTimePrinter::new()
            .timestamp_to_string(&self.at)
            .unwrap();
        let all = [
            ("Date", date.as_str()),
            ("From", self.from.as_str()),
            ("To", self.to.as_str()),
            ("Cc", self.cc.as_str()),
            ("Subject", self.subject.as_str()),
            ("Message-ID", self.message_id.as_str()),
            ("References", self.references.as_str()),
        ];
        let headers = all
            .into_iter()
            .filter(|(_, value)| !value.is_empty())
            .filter(|(name, _)| {
                format == "full"
                    || headers.iter().any(|h| h.eq_ignore_ascii_case(name))
            })
            .map(|(name, value)| json!({ "name": name, "value": value }))
            .collect::<Vec<_>>();
        let snippet = self.text.clone().unwrap_or_default();
        let mut message = json!({
            "id": self.id,
            "threadId": self.thread,
            "labelIds": self.labels,
            "snippet": snippet.chars().take(100).collect::<String>(),
            "historyId": "1",
            "internalDate": self.at.as_millisecond().to_string(),
            "sizeEstimate": 1000,
        });
        message["payload"] = match format {
            "full" => {
                let mut payload = self.body();
                payload["headers"] = Value::Array(headers);
                payload
            }
            _ => json!({ "mimeType": "multipart/mixed", "headers": headers }),
        };
        message
    }

    /// Its MIME parts, as `full` has them: its text and HTML as
    /// alternatives, then its attachments, whose content is apart.
    fn body(&self) -> Value {
        let part = |mime_type: &str, content: &str| {
            json!({
                "partId": "",
                "mimeType": mime_type,
                "filename": "",
                "headers": [{
                    "name": "Content-Type",
                    "value": format!("{mime_type}; charset=\"UTF-8\""),
                }],
                "body": {
                    "size": content.len(),
                    "data": URL_SAFE.encode(content),
                },
            })
        };
        let alternatives =
            [("text/plain", &self.text), ("text/html", &self.html)];
        let alternatives = alternatives
            .into_iter()
            .filter_map(|(mime_type, content)| {
                Some(part(mime_type, content.as_ref()?))
            })
            .collect::<Vec<_>>();
        let attachments = self.attachments.iter().enumerate();
        let attachments = attachments.map(|(at, attachment)| {
            let (data, size) = (&attachment.data, attachment.data.len());
            let body = match attachment.inline {
                true => json!({ "size": size, "data": URL_SAFE.encode(data) }),
                // Gmail draws a new id at each read, and so does the fake,
                // but the fake's starts with the attachment's index.
                false => json!({
                    "attachmentId": format!("{at}-{}", new_id()),
                    "size": size,
                }),
            };
            let mime_type = &attachment.media_type;
            json!({
                "partId": "",
                "mimeType": mime_type,
                "filename": attachment.name,
                "headers": [{ "name": "Content-Type", "value": mime_type }],
                "body": body,
            })
        });
        let alternative = json!({
            "partId": "",
            "mimeType": "multipart/alternative",
            "filename": "",
            "body": { "size": 0 },
            "parts": alternatives,
        });
        let parts = [alternative].into_iter().chain(attachments);
        json!({
            "partId": "",
            "mimeType": "multipart/mixed",
            "filename": "",
            "body": { "size": 0 },
            "parts": parts.collect::<Vec<_>>(),
        })
    }
}

impl Written {
    /// Its message, read.
    pub fn parsed(&self) -> Parsed {
        Parsed::new(&self.message)
    }

    /// Its header `name`, unfolded, if it has one.
    pub fn header(&self, name: &str) -> Option<String> {
        self.parsed().header(name).map(str::to_owned)
    }

    /// Its text.
    pub fn text(&self) -> String {
        self.parsed().text()
    }
}

pub(super) fn routes() -> Router<Arc<Fake>> {
    let users = "/google/gmail/v1/users/{user}";
    let uploads = "/google/upload/gmail/v1/users/{user}";
    // Gmail's uploads take 35 MB.
    let upload_limit = DefaultBodyLimit::max(35 << 20);
    Router::new()
        .route(&format!("{users}/messages"), get(list))
        .route(&format!("{users}/messages/{{id}}"), get(message))
        .route(
            &format!("{users}/messages/{{id}}/attachments/{{attachment}}"),
            get(attachment),
        )
        .route(&format!("{users}/messages/send"), post(send))
        .route(&format!("{users}/drafts"), post(draft))
        .route(
            &format!("{uploads}/messages/send"),
            post(upload_send).layer(upload_limit),
        )
        .route(
            &format!("{uploads}/drafts"),
            post(upload_draft).layer(upload_limit),
        )
}

/// The mailbox of the account that `headers` bear a token for, with one of
/// `scopes`, which `call` needs.
fn mailbox<T>(
    fake: &Fake,
    headers: &HeaderMap,
    call: String,
    scopes: &[&str],
    f: impl FnOnce(&mut FakeMailbox) -> T,
) -> Result<T, Response> {
    let subject = bearer(fake, headers, call, scopes)?;
    let mut inner = fake.inner.lock().unwrap();
    Ok(f(inner.mailboxes.entry(subject).or_default()))
}

/// `users.messages.list`: the mails `q` finds, newest first.
async fn list(
    State(fake): State<Arc<Fake>>,
    Path(_user): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let pairs = pairs(query.as_deref());
    let param = |name: &str| {
        pairs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    };
    let q = param("q").unwrap_or_default().to_owned();
    let max = param("maxResults").and_then(|max| max.parse().ok());
    let call = "GET messages".to_owned();
    let found = mailbox(&fake, &headers, call, READ, |mailbox| {
        let mut found = Vec::new();
        for mail in &mailbox.mails {
            match mail.matches(&q) {
                Some(true) => found.push(mail.clone()),
                Some(false) => (),
                None => return None,
            }
        }
        found.sort_by_key(|mail| std::cmp::Reverse(mail.at));
        Some(found)
    });
    let found = match found {
        Ok(Some(found)) => found,
        Ok(None) => {
            let why = "Invalid search query";
            return api_error(StatusCode::BAD_REQUEST, "invalidArgument", why);
        }
        Err(response) => return response,
    };
    let found = found.into_iter().take(max.unwrap_or(100).min(500));
    let messages = found
        .map(|mail| json!({ "id": mail.id, "threadId": mail.thread }))
        .collect::<Vec<_>>();
    let estimate = messages.len();
    Json(json!({ "messages": messages, "resultSizeEstimate": estimate }))
        .into_response()
}

/// `users.messages.get`.
async fn message(
    State(fake): State<Arc<Fake>>,
    Path((_user, id)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let pairs = pairs(query.as_deref());
    let format = pairs
        .iter()
        .find(|(k, _)| k == "format")
        .map_or("full", |(_, v)| v.as_str());
    let wanted = pairs
        .iter()
        .filter(|(k, _)| k == "metadataHeaders")
        .map(|(_, v)| v.clone())
        .collect::<Vec<_>>();
    let call = format!("GET messages/{id}");
    let found = mailbox(&fake, &headers, call, READ, |mailbox| {
        let mail = mailbox.mails.iter().find(|mail| mail.id == id)?;
        Some(mail.json(format, &wanted))
    });
    match found {
        Ok(Some(message)) => Json(message).into_response(),
        Ok(None) => not_found(),
        Err(response) => response,
    }
}

/// `users.messages.attachments.get`: the content of an attachment apart,
/// by the id a read gave it.
async fn attachment(
    State(fake): State<Arc<Fake>>,
    Path((_user, id, attachment)): Path<(String, String, String)>,
    headers: HeaderMap,
) -> Response {
    let at = attachment
        .split_once('-')
        .and_then(|(at, _)| at.parse::<usize>().ok());
    let call = format!("GET messages/{id}/attachments/{attachment}");
    let found = mailbox(&fake, &headers, call, READ, |mailbox| {
        let mail = mailbox.mails.iter().find(|mail| mail.id == id)?;
        let attachment = mail.attachments.get(at?)?;
        let data = &attachment.data;
        Some(json!({ "size": data.len(), "data": URL_SAFE.encode(data) }))
    });
    match found {
        Ok(Some(body)) => Json(body).into_response(),
        Ok(None) => not_found(),
        Err(response) => response,
    }
}

/// `users.messages.send`: `{ raw, threadId? }`.
async fn send(
    State(fake): State<Arc<Fake>>,
    Path(_user): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    sent(&fake, &headers, "POST messages/send", unpack(&body))
}

/// `users.messages.send` by upload: `{ threadId? }`, then the message.
async fn upload_send(
    State(fake): State<Arc<Fake>>,
    Path(_user): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let query = query.as_deref();
    let written = uploaded(query, &headers, &body, |m| m);
    sent(&fake, &headers, "POST upload/messages/send", written)
}

/// Gmail's answer to `call`, a send of `written`, if it was read.
fn sent(
    fake: &Fake,
    headers: &HeaderMap,
    call: &str,
    written: Option<Written>,
) -> Response {
    let written = mailbox(fake, headers, call.to_owned(), SEND, |mailbox| {
        let written = written?;
        mailbox.sent.push(written.clone());
        Some(written)
    });
    match written {
        Ok(Some(written)) => {
            let id = new_id();
            let thread = written.thread.unwrap_or_else(|| id.clone());
            let sent =
                json!({ "id": id, "threadId": thread, "labelIds": ["SENT"] });
            Json(sent).into_response()
        }
        Ok(None) => invalid_raw(),
        Err(response) => response,
    }
}

/// `users.drafts.create`: `{ message: { raw, threadId? } }`.
async fn draft(
    State(fake): State<Arc<Fake>>,
    Path(_user): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    drafted(&fake, &headers, "POST drafts", unpack(&body["message"]))
}

/// `users.drafts.create` by upload: `{ message: { threadId? } }`, then the
/// message.
async fn upload_draft(
    State(fake): State<Arc<Fake>>,
    Path(_user): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let query = query.as_deref();
    let written = uploaded(query, &headers, &body, |m| &m["message"]);
    drafted(&fake, &headers, "POST upload/drafts", written)
}

/// Gmail's answer to `call`, a draft of `written`, if it was read.
fn drafted(
    fake: &Fake,
    headers: &HeaderMap,
    call: &str,
    written: Option<Written>,
) -> Response {
    let written = mailbox(fake, headers, call.to_owned(), COMPOSE, |mailbox| {
        let written = written?;
        mailbox.drafts.push(written.clone());
        Some(written)
    });
    match written {
        Ok(Some(written)) => {
            let id = new_id();
            let thread = written.thread.unwrap_or_else(|| id.clone());
            let message =
                json!({ "id": id, "threadId": thread, "labelIds": ["DRAFT"] });
            Json(json!({ "id": format!("r-{id}"), "message": message }))
                .into_response()
        }
        Ok(None) => invalid_raw(),
        Err(response) => response,
    }
}

/// Gmail's answer to an id it doesn't have.
fn not_found() -> Response {
    let why = "Requested entity was not found.";
    api_error(StatusCode::NOT_FOUND, "notFound", why)
}

/// Gmail's answer to a message it can't read.
fn invalid_raw() -> Response {
    api_error(StatusCode::BAD_REQUEST, "invalidArgument", "Invalid raw")
}

/// The mail an upload holds, `body` with `query` and `headers`, if it is a
/// `multipart/related` of a JSON metadata, whose Message `message` picks
/// out, then the message; and its Message has no `raw`.
fn uploaded(
    query: Option<&str>,
    headers: &HeaderMap,
    body: &[u8],
    message: impl Fn(&Value) -> &Value,
) -> Option<Written> {
    let multipart = ("uploadType".to_owned(), "multipart".to_owned());
    if !pairs(query).contains(&multipart) {
        return None;
    }
    let media_type = headers.get(header::CONTENT_TYPE)?.to_str().ok()?;
    let head = format!("Content-Type: {media_type}\r\n\r\n");
    let body = std::str::from_utf8(body).ok()?;
    let upload = Parsed::new(&format!("{head}{body}"));
    let [metadata, mail] = upload.parts.as_slice() else {
        return None;
    };
    if upload.media_type() != "multipart/related"
        || metadata.media_type() != "application/json"
        || mail.media_type() != "message/rfc822"
    {
        return None;
    }
    let metadata = serde_json::from_slice::<Value>(&metadata.body).ok()?;
    let message = message(&metadata);
    if !message.is_object() || message.get("raw").is_some() {
        return None;
    }
    Some(Written {
        thread: message["threadId"].as_str().map(str::to_owned),
        message: String::from_utf8(mail.body.clone()).ok()?,
    })
}

/// The mail `message`, a Message to write, holds.
fn unpack(message: &Value) -> Option<Written> {
    let raw = message["raw"].as_str()?;
    let raw = URL_SAFE_NO_PAD.decode(raw.trim_end_matches('=')).ok()?;
    Some(Written {
        thread: message["threadId"].as_str().map(str::to_owned),
        message: String::from_utf8(raw).ok()?,
    })
}

/// The terms of `q`, a search's, each a word or an operator and its value,
/// with what is quoted kept whole.
fn terms(q: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut term = String::new();
    let mut quoted = false;
    for c in q.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                term.push(c);
            }
            c if c.is_whitespace() && !quoted =>
                if !term.is_empty() {
                    terms.push(std::mem::take(&mut term));
                },
            c => term.push(c),
        }
    }
    if !term.is_empty() {
        terms.push(term);
    }
    terms
}
