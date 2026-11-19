//! The fake's Gmail: an in-memory mailbox for each account, which a search,
//! a read, an attachment's fetch, a draft and a send reach as `lexebot`
//! calls them, after the reference pages that `connections::google::gmail`
//! lists.

use axum::extract::{Path, RawQuery};
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use jiff::{Timestamp, fmt::rfc2822};

use super::*;

/// The scopes that let a call read mail, and those that let it write.
const READ: &[&str] = &["gmail.readonly", "gmail.modify"];
const COMPOSE: &[&str] = &["gmail.compose", "gmail.modify"];
const SEND: &[&str] = &["gmail.send", "gmail.compose", "gmail.modify"];

/// [`FakeMail::invoice`]'s attachments: a PDF, with bytes that aren't text,
/// and a CSV.
pub const INVOICE_PDF: &[u8] = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n\
    1 0 obj << /Length 4 >> stream\n\x00\x01\xfe\xff\nendstream endobj\n\
    trailer << >>\n%%EOF\n";
pub const INVOICE_CSV: &[u8] =
    b"item,amount\r\nHosting,40.00\r\nSupport,2.00\r\n";

/// An account's mail.
#[derive(Default)]
pub struct FakeMailbox {
    mails: Vec<FakeMail>,
    sent: Vec<Written>,
    drafts: Vec<Written>,
}

/// A mail in a mailbox.
#[derive(Clone, Debug)]
pub struct FakeMail {
    pub id: String,
    pub thread: String,
    /// When Gmail took it.
    pub at: Timestamp,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub subject: String,
    pub message_id: String,
    pub references: String,
    pub text: Option<String>,
    pub html: Option<String>,
    pub attachments: Vec<FakeAttachment>,
    /// Its labels, such as `INBOX` and `UNREAD`.
    pub labels: Vec<String>,
}

/// An attachment of a mail.
#[derive(Clone, Debug)]
pub struct FakeAttachment {
    pub name: String,
    pub media_type: String,
    pub data: Vec<u8>,
    /// Whether a read gives its content in its part, as Gmail may a small
    /// one's, rather than apart, for `attachments.get`.
    pub inline: bool,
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
    /// A mail in the inbox, unread, with `text`.
    pub fn new(id: &str, from: &str, subject: &str, text: &str) -> Self {
        Self {
            id: id.to_owned(),
            thread: id.to_owned(),
            at: Timestamp::from_second(1_800_000_000).unwrap(),
            from: from.to_owned(),
            to: "ada@example.com".to_owned(),
            cc: String::new(),
            subject: subject.to_owned(),
            message_id: format!("<{id}@mail.example.com>"),
            references: String::new(),
            text: Some(text.to_owned()),
            html: None,
            attachments: Vec::new(),
            labels: vec!["INBOX".to_owned(), "UNREAD".to_owned()],
        }
    }

    /// A bill with two attachments: [`INVOICE_PDF`], whose content is
    /// apart, and [`INVOICE_CSV`], whose content is in its part.
    pub fn invoice(id: &str) -> Self {
        let from = "Billing <billing@shop.example>";
        let mut mail = Self::new(id, from, "Invoice 42", "Attached.");
        let pdf = FakeAttachment::new(
            "invoice-42.pdf",
            "application/pdf",
            INVOICE_PDF,
        );
        let mut csv =
            FakeAttachment::new("invoice-42.csv", "text/csv", INVOICE_CSV);
        csv.inline = true;
        mail.attachments = vec![pdf, csv];
        mail
    }

    /// Whether it matches every term of `q`, a search's, as Gmail's search
    /// box takes it; `None` for a term the fake doesn't know.
    fn matches(&self, q: &str) -> Option<bool> {
        let has = |field: &str, value: &str| {
            field.to_lowercase().contains(&value.to_lowercase())
        };
        let label = |label: &str| {
            self.labels.iter().any(|l| l.eq_ignore_ascii_case(label))
        };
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

impl FakeAttachment {
    /// One whose content a read gives apart.
    pub fn new(name: &str, media_type: &str, data: &[u8]) -> Self {
        Self {
            name: name.to_owned(),
            media_type: media_type.to_owned(),
            data: data.to_vec(),
            inline: false,
        }
    }
}

impl Written {
    /// Its header `name`, unfolded, if it has one.
    pub fn header(&self, name: &str) -> Option<String> {
        let (head, _) = self.message.split_once("\r\n\r\n")?;
        let head = head.replace("\r\n ", " ");
        head.split("\r\n").find_map(|line| {
            let (header, value) = line.split_once(": ")?;
            header.eq_ignore_ascii_case(name).then(|| value.to_owned())
        })
    }

    /// Its text, from base64.
    pub fn text(&self) -> String {
        let (_, body) = self.message.split_once("\r\n\r\n").unwrap();
        let body = STANDARD.decode(body.replace("\r\n", "")).unwrap();
        String::from_utf8(body).unwrap()
    }
}

pub(super) fn routes() -> Router<Arc<Fake>> {
    let users = "/google/gmail/v1/users/{user}";
    Router::new()
        .route(&format!("{users}/messages"), get(list))
        .route(&format!("{users}/messages/{{id}}"), get(message))
        .route(
            &format!("{users}/messages/{{id}}/attachments/{{attachment}}"),
            get(attachment),
        )
        .route(&format!("{users}/messages/send"), post(send))
        .route(&format!("{users}/drafts"), post(draft))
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
    let call = "POST messages/send".to_owned();
    let written = mailbox(&fake, &headers, call, SEND, |mailbox| {
        let written = unpack(&body)?;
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
    let call = "POST drafts".to_owned();
    let written = mailbox(&fake, &headers, call, COMPOSE, |mailbox| {
        let written = unpack(&body["message"])?;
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
