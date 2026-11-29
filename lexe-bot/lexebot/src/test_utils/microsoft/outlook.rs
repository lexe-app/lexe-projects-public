//! The fake's Outlook mail, on Graph: each account's folders and the mails
//! in them, which a search, a read, an attachment's fetch, a draft and a
//! send reach as `lexebot` calls them, after the reference pages that
//! `connections::microsoft::outlook` lists. A search takes the `$search`
//! KQL or the `$filter` clauses that `lexebot` writes, refusing the two
//! together, or an `$orderby` that the `$filter` doesn't begin with, as
//! Graph does. A list pages by `$top` and `$skip`, linking to its next
//! page; `$select` picks the properties, refusing one Graph doesn't have. A
//! draft takes a file under 3 MB in one request, and a larger one through
//! an upload session, whose URL takes it in order, in pieces under 4 MB,
//! with no token.

use axum::{
    Extension,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, RawQuery},
    http::HeaderMap,
    routing::put,
};
use base64::engine::general_purpose::STANDARD;
use jiff::{SignedDuration, civil::Date, tz::TimeZone};

use super::*;
use crate::test_utils::mail::{FakeAttachment, FakeMail};

/// The well-known folders, which every mailbox has, and their names.
const KNOWN: &[(&str, &str)] = &[
    ("inbox", "Inbox"),
    ("sentitems", "Sent Items"),
    ("drafts", "Drafts"),
    ("junkemail", "Junk Email"),
    ("deleteditems", "Deleted Items"),
    ("archive", "Archive"),
];
/// The folders that Gmail's system labels are, by label.
const LABELS: &[(&str, &str)] = &[
    ("INBOX", "inbox"),
    ("SENT", "sentitems"),
    ("DRAFT", "drafts"),
    ("SPAM", "junkemail"),
    ("TRASH", "deleteditems"),
];
/// The folder above the top ones.
const ROOT: &str = "msgfolderroot";
/// A file attached in one request has fewer bytes than this.
const POSTED_UNDER: usize = 3_000_000;
/// A piece of an upload has fewer bytes than this.
const PIECE_UNDER: usize = 4_000_000;
/// The most bytes a request's body holds, such as a file attached in one
/// request, in base64.
const MAX_REQUEST: usize = 4 << 20;
/// The largest file an upload session takes.
const MAX_UPLOAD: usize = 150_000_000;
/// What may be written of a message.
const WRITABLE: &[&str] = &[
    "subject",
    "body",
    "toRecipients",
    "ccRecipients",
    "bccRecipients",
    "replyTo",
    "importance",
];

/// An account's Outlook mail.
pub(super) struct FakeOutlook {
    folders: Vec<Folder>,
    messages: Vec<OutlookMessage>,
    /// Each mail sent, as it was sent.
    sent: Vec<OutlookMessage>,
}

struct Folder {
    id: String,
    name: String,
    /// Its well-known name, if it has one.
    known: Option<&'static str>,
    /// Its parent's id: empty for the root.
    parent: String,
}

/// A mail in an Outlook mailbox.
#[derive(Clone, Debug)]
pub struct OutlookMessage {
    pub id: String,
    pub conversation: String,
    /// Its folder's id.
    pub folder: String,
    pub at: Timestamp,
    /// Each as a header names one: `Name <address>`, or an address.
    pub from: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub internet_id: String,
    pub body: OutlookBody,
    pub read: bool,
    pub draft: bool,
    /// The mail it replies to, if `createReply` drafted it.
    pub reply_to: Option<String>,
    /// Each attachment, with its id.
    pub attachments: Vec<(String, OutlookAttachment)>,
}

/// An upload session: the file it attaches to an account's draft, and
/// what of it has come.
pub(super) struct Upload {
    key: String,
    message: String,
    name: String,
    media_type: String,
    size: usize,
    /// What its URL's `authtoken` must be.
    token: String,
    data: Vec<u8>,
}

/// A message's body, as it was written.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OutlookBody {
    Text(String),
    Html(String),
}

/// An attachment of a mail.
#[derive(Clone, Debug)]
pub enum OutlookAttachment {
    /// A file, which `inline` says the body shows, as an image it embeds.
    File { file: FakeAttachment, inline: bool },
    /// An attached Outlook item: its name, and its content as `$value`
    /// gives it, MIME for a mail, a vCard for a contact, iCalendar for an
    /// event.
    Item { name: String, content: Vec<u8> },
    /// A link to a file kept online, which has no content here.
    Link { name: String, media_type: String },
}

impl FakeMicrosoft {
    /// Puts `mail` in `account`'s mailbox, in the folder its labels name:
    /// a folder of its own, if one is named, before a system label's.
    pub fn add_mail(&self, account: &MicrosoftAccount, mail: FakeMail) {
        self.outlook(account, |outlook| outlook.add(mail));
    }

    /// Adds folder `name` to `account`'s mailbox, in `parent`, a well-known
    /// folder's name, returning its id.
    pub fn add_folder(
        &self,
        account: &MicrosoftAccount,
        name: &str,
        parent: &str,
    ) -> String {
        self.outlook(account, |outlook| {
            let parent = outlook.folder(parent).expect("Known").id.clone();
            outlook.add_folder(name, None, parent)
        })
    }

    /// Attaches `attachment` to `account`'s mail `id`.
    pub fn attach(
        &self,
        account: &MicrosoftAccount,
        id: &str,
        attachment: OutlookAttachment,
    ) {
        self.outlook(account, |outlook| {
            let message = outlook.message_mut(id).expect("Added");
            message.attachments.push((new_id("AAMkAD"), attachment));
        });
    }

    /// What `account` sent.
    pub fn sent(&self, account: &MicrosoftAccount) -> Vec<OutlookMessage> {
        self.outlook(account, |outlook| outlook.sent.clone())
    }

    /// The mails in `account`'s Drafts.
    pub fn drafts(&self, account: &MicrosoftAccount) -> Vec<OutlookMessage> {
        self.outlook(account, |outlook| {
            let drafts = outlook.folder("drafts").unwrap().id.clone();
            let drafts = outlook.messages.iter().filter(|m| m.folder == drafts);
            drafts.cloned().collect()
        })
    }

    /// `account`'s mail `id`, in whichever folder.
    pub fn message(
        &self,
        account: &MicrosoftAccount,
        id: &str,
    ) -> Option<OutlookMessage> {
        self.outlook(account, |outlook| outlook.message(id).cloned())
    }

    /// The id of `account`'s folder `id`, which may be a well-known name.
    pub fn folder_id(&self, account: &MicrosoftAccount, id: &str) -> String {
        self.outlook(account, |outlook| {
            outlook.folder(id).expect("Known").id.clone()
        })
    }

    fn outlook<T>(
        &self,
        account: &MicrosoftAccount,
        f: impl FnOnce(&mut FakeOutlook) -> T,
    ) -> T {
        let mut inner = self.state.inner.lock().unwrap();
        f(inner.outlook(&account.key()))
    }
}

impl Inner {
    /// The mail of the account `key`.
    fn outlook(&mut self, key: &str) -> &mut FakeOutlook {
        let mailboxes = self.mailboxes.entry(key.to_owned());
        mailboxes.or_insert_with(FakeOutlook::new)
    }
}

impl FakeOutlook {
    /// A mailbox with the well-known folders, and no mail.
    fn new() -> Self {
        let mut outlook = Self {
            folders: Vec::new(),
            messages: Vec::new(),
            sent: Vec::new(),
        };
        let root = outlook.add_folder(
            "Top of Information Store",
            Some(ROOT),
            String::new(),
        );
        for (known, name) in KNOWN {
            outlook.add_folder(name, Some(known), root.clone());
        }
        outlook
    }

    fn add_folder(
        &mut self,
        name: &str,
        known: Option<&'static str>,
        parent: String,
    ) -> String {
        let id = new_id("AQMkAD");
        self.folders.push(Folder {
            id: id.clone(),
            name: name.to_owned(),
            known,
            parent,
        });
        id
    }

    /// Folder `id`, which may be a well-known name.
    fn folder(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|folder| {
            folder.id == id
                || folder.known.is_some_and(|k| k.eq_ignore_ascii_case(id))
        })
    }

    fn message(&self, id: &str) -> Option<&OutlookMessage> {
        self.messages.iter().find(|message| message.id == id)
    }

    fn message_mut(&mut self, id: &str) -> Option<&mut OutlookMessage> {
        self.messages.iter_mut().find(|message| message.id == id)
    }

    fn add(&mut self, mail: FakeMail) {
        let system = |label: &String| {
            label.eq_ignore_ascii_case("UNREAD")
                || LABELS.iter().any(|(l, _)| label.eq_ignore_ascii_case(l))
        };
        let own = mail.labels.iter().find(|label| !system(label));
        let folder = match own {
            Some(name) => {
                let named = self.folders.iter().find(|f| f.name == *name);
                match named {
                    Some(folder) => folder.id.clone(),
                    None => {
                        let root = self.folder(ROOT).unwrap().id.clone();
                        self.add_folder(name, None, root)
                    }
                }
            }
            None => {
                let label = LABELS.iter().find(|(l, _)| mail.has_label(l));
                let known = label.map_or("inbox", |(_, known)| known);
                self.folder(known).unwrap().id.clone()
            }
        };
        let body = match (&mail.html, &mail.text) {
            (Some(html), _) => OutlookBody::Html(html.clone()),
            (None, text) => OutlookBody::Text(text.clone().unwrap_or_default()),
        };
        let attachments = mail.attachments.iter().map(|file| {
            let file = file.clone();
            (
                new_id("AAMkAD"),
                OutlookAttachment::File {
                    file,
                    inline: false,
                },
            )
        });
        self.messages.push(OutlookMessage {
            id: mail.id.clone(),
            conversation: mail.thread.clone(),
            folder,
            at: mail.at,
            from: Some(mail.from.clone()).filter(|from| !from.is_empty()),
            to: helpers::split(&mail.to),
            cc: helpers::split(&mail.cc),
            bcc: Vec::new(),
            subject: mail.subject.clone(),
            internet_id: mail.message_id.clone(),
            body,
            read: !mail.has_label("UNREAD"),
            draft: mail.has_label("DRAFT"),
            reply_to: None,
            attachments: attachments.collect(),
        });
    }
}

impl Folder {
    /// As Graph answers it.
    fn json(&self, outlook: &FakeOutlook) -> Value {
        let children = outlook.folders.iter().filter(|f| f.parent == self.id);
        let messages = outlook.messages.iter().filter(|m| m.folder == self.id);
        let unread = messages.clone().filter(|m| !m.read).count();
        json!({
            "id": self.id,
            "displayName": self.name,
            "parentFolderId": self.parent,
            "childFolderCount": children.count(),
            "unreadItemCount": unread,
            "totalItemCount": messages.count(),
            "sizeInBytes": 0,
            "isHidden": false,
        })
    }
}

impl OutlookMessage {
    /// Its body's text: the text it was written in, or its HTML's without
    /// the tags.
    pub fn text(&self) -> String {
        match &self.body {
            OutlookBody::Text(text) => text.clone(),
            OutlookBody::Html(html) => helpers::untagged(html),
        }
    }

    /// As Graph answers it, its body as HTML, as Graph gives one unless
    /// asked for text.
    fn json(&self) -> Value {
        let at = helpers::utc(self.at);
        let text = self.text();
        let preview = text.split_whitespace().collect::<Vec<_>>();
        let preview = preview.join(" ").chars().take(255).collect::<String>();
        let html = match &self.body {
            OutlookBody::Html(html) => html.clone(),
            OutlookBody::Text(text) => helpers::html(text),
        };
        let list = |list: &[String]| {
            list.iter()
                .map(|who| helpers::recipient(who))
                .collect::<Vec<_>>()
        };
        let from = self.from.as_deref().map(helpers::recipient);
        let shown = |(_, a): &&(String, OutlookAttachment)| {
            !matches!(a, OutlookAttachment::File { inline: true, .. })
        };
        let attached = self.attachments.iter().any(|a| shown(&a));
        json!({
            "@odata.etag": "W/\"CQAAABYAAAAiIsqMbYjsT5e/T7KzowPTAAAbwbbH\"",
            "id": self.id,
            "createdDateTime": at,
            "lastModifiedDateTime": at,
            "changeKey": "CQAAABYAAAAiIsqMbYjsT5e/T7KzowPTAAAbwbbH",
            "categories": [],
            "receivedDateTime": at,
            "sentDateTime": at,
            "hasAttachments": attached,
            "internetMessageId": self.internet_id,
            "subject": self.subject,
            "bodyPreview": preview,
            "importance": "normal",
            "parentFolderId": self.folder,
            "conversationId": self.conversation,
            "conversationIndex": "AQHZ7Nj8iGJ1wKoKQ0Sx6lAo5BJcEQ==",
            "isDeliveryReceiptRequested": false,
            "isReadReceiptRequested": false,
            "isRead": self.read,
            "isDraft": self.draft,
            "webLink": format!(
                "https://outlook.live.com/owa/?ItemID={}&exvsurl=1",
                self.id
            ),
            "inferenceClassification": "focused",
            "body": { "contentType": "html", "content": html },
            "sender": from,
            "from": from,
            "toRecipients": list(&self.to),
            "ccRecipients": list(&self.cc),
            "bccRecipients": list(&self.bcc),
            "replyTo": [],
            "flag": { "flagStatus": "notFlagged" },
        })
    }

    /// Whether it matches every term of `kql`, a `$search`'s within its
    /// quotes, each a word in its sender, subject or body, a property's
    /// word, or a day it was received on or after, or on or before; `None`
    /// for a term the fake doesn't know.
    fn found(&self, kql: &str) -> Option<bool> {
        let has = |field: &str, word: &str| field.to_lowercase().contains(word);
        let from = self.from.clone().unwrap_or_default();
        let day = self.at.to_zoned(TimeZone::UTC).date();
        let mut found = true;
        for term in kql.split_whitespace() {
            let term = term.to_lowercase();
            let date = |date: &str| date.parse::<Date>().ok();
            let is = if let Some(after) = term.strip_prefix("received>=") {
                day >= date(after)?
            } else if let Some(before) = term.strip_prefix("received<=") {
                day <= date(before)?
            } else {
                let recipients =
                    || self.to.iter().chain(&self.cc).chain(&self.bcc);
                match term.split_once(':') {
                    None => [&from, &self.subject, &self.text()]
                        .into_iter()
                        .any(|field| has(field, &term)),
                    Some(("from", word)) => has(&from, word),
                    Some(("recipients", word)) =>
                        recipients().any(|who| has(who, word)),
                    Some(("subject", word)) => has(&self.subject, word),
                    Some(_) => return None,
                }
            };
            found &= is;
        }
        Some(found)
    }

    /// Whether it matches every clause of `filter`, a `$filter`'s, on when
    /// it was received or whether it was read; `None` for a clause the fake
    /// doesn't know.
    fn filtered(&self, filter: &str) -> Option<bool> {
        let mut kept = true;
        for clause in filter.split(" and ") {
            let words = clause.split_whitespace().collect::<Vec<_>>();
            let [property, operator, value] = words[..] else {
                return None;
            };
            let is = match property {
                "receivedDateTime" => {
                    let value = value.parse::<Timestamp>().ok()?;
                    let at = self.at;
                    match operator {
                        "ge" => at >= value,
                        "gt" => at > value,
                        "le" => at <= value,
                        "lt" => at < value,
                        "eq" => at == value,
                        _ => return None,
                    }
                }
                "isRead" => {
                    let value = value.parse::<bool>().ok()?;
                    match operator {
                        "eq" => self.read == value,
                        "ne" => self.read != value,
                        _ => return None,
                    }
                }
                _ => return None,
            };
            kept &= is;
        }
        Some(kept)
    }
}

impl OutlookAttachment {
    /// As Graph lists it, with the id `id`.
    fn json(&self, id: &str, at: Timestamp) -> Value {
        let at = helpers::utc(at);
        match self {
            Self::File { file, inline } => json!({
                "@odata.type": "#microsoft.graph.fileAttachment",
                "@odata.mediaContentType": file.media_type,
                "id": id,
                "lastModifiedDateTime": at,
                "name": file.name,
                "contentType": file.media_type,
                "size": file.data.len(),
                "isInline": inline,
                "contentId": inline.then(|| format!("{}@01DA0000", file.name)),
                "contentLocation": null,
                "contentBytes": STANDARD.encode(&file.data),
            }),
            Self::Item { name, content } => json!({
                "@odata.type": "#microsoft.graph.itemAttachment",
                "id": id,
                "lastModifiedDateTime": at,
                "name": name,
                "contentType": null,
                "size": content.len(),
                "isInline": false,
            }),
            Self::Link { name, media_type } => json!({
                "@odata.type": "#microsoft.graph.referenceAttachment",
                "id": id,
                "lastModifiedDateTime": at,
                "name": name,
                "contentType": media_type,
                "size": 1060,
                "isInline": false,
            }),
        }
    }
}

pub(super) fn routes() -> Router<Arc<Fake>> {
    let me = "/microsoft/v1.0/me";
    let messages = format!("{me}/messages/{{id}}");
    let folders = format!("{me}/mailFolders/{{id}}");
    Router::new()
        .route(&format!("{me}/messages"), get(list).post(draft))
        .route(&messages, get(message).delete(delete))
        .route(
            &format!("{messages}/attachments"),
            get(attachments)
                .post(attach)
                .layer(DefaultBodyLimit::max(MAX_REQUEST)),
        )
        .route(
            &format!("{messages}/attachments/createUploadSession"),
            post(create_upload_session),
        )
        .route(
            &format!("{messages}/attachments/{{attachment}}/$value"),
            get(content),
        )
        .route(&format!("{messages}/createReply"), post(create_reply))
        .route(&format!("{messages}/send"), post(send))
        .route(&format!("{me}/mailFolders"), get(top_folders))
        .route(&folders, get(folder))
        .route(&format!("{folders}/childFolders"), get(child_folders))
        .route(&format!("{folders}/messages"), get(list_in))
}

/// An upload session's URL, which takes no token, so not under Graph's.
pub(super) fn uploads() -> Router<Arc<Fake>> {
    let limit = DefaultBodyLimit::max(MAX_REQUEST);
    Router::new()
        .route("/microsoft/uploads/{session}", put(upload).layer(limit))
}

/// `user-list-messages`: the mails of every folder that a search finds.
async fn list(
    State(fake): State<Arc<Fake>>,
    caller: Extension<Caller>,
) -> Answer {
    messages(&fake, &caller, None)
}

/// `mailfolder-list-messages`: the mails of folder `id` that a search finds.
async fn list_in(
    State(fake): State<Arc<Fake>>,
    caller: Extension<Caller>,
    Path(id): Path<String>,
) -> Answer {
    messages(&fake, &caller, Some(&id))
}

/// The mails of folder `id`, or of every one, that `caller`'s `$search` or
/// `$filter` finds, newest first, a page of them.
fn messages(fake: &Fake, caller: &Caller, id: Option<&str>) -> Answer {
    let call = &caller.call;
    let (search, filter) = (call.param("$search"), call.param("$filter"));
    if search.is_some() && filter.is_some() {
        let why = "The query parameter '$filter' is not supported with \
                   '$search'.";
        let status = StatusCode::BAD_REQUEST;
        return Err(graph_error(status, "SearchWithFilter", why));
    }
    let mut newest_first = true;
    if let Some(order) = call.param("$orderby") {
        let (property, direction) =
            order.split_once(' ').unwrap_or((order, ""));
        if property != "receivedDateTime" {
            return Err(bad_request("Unknown $orderby"));
        }
        newest_first = direction == "desc";
        // Graph sorts by what the filter begins with, or not at all.
        if filter.is_some_and(|filter| !filter.starts_with(property)) {
            let why = "The restriction or sort order is too complex for this \
                       operation.";
            let status = StatusCode::BAD_REQUEST;
            return Err(graph_error(status, "InefficientFilter", why));
        }
    }
    let kql = match search {
        Some(search) => Some(
            search
                .strip_prefix('"')
                .and_then(|search| search.strip_suffix('"'))
                .ok_or_else(|| bad_request("Unquoted $search"))?,
        ),
        None => None,
    };

    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let folder = match id {
        Some(id) => Some(outlook.folder(id).ok_or_else(not_found)?),
        None => None,
    };
    let mut found = Vec::new();
    for message in &outlook.messages {
        if folder.is_some_and(|folder| folder.id != message.folder) {
            continue;
        }
        let kept = match (kql, filter) {
            (Some(kql), _) => message.found(kql),
            (None, Some(filter)) => message.filtered(filter),
            (None, None) => Some(true),
        };
        match kept {
            Some(true) => found.push(message),
            Some(false) => (),
            None => return Err(bad_request("Invalid search or filter")),
        }
    }
    found.sort_by_key(|message| message.at);
    if newest_first {
        found.reverse();
    }
    let found = found
        .iter()
        .map(|message| select(call, message.json(), "message"));
    let found = found.collect::<Result<Vec<_>, _>>()?;
    drop(inner);
    page(fake, call, found)
}

/// `message-get`.
async fn message(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let message = outlook.message(&id).ok_or_else(not_found)?;
    let message = select(&caller.call, message.json(), "message")?;
    Ok(Json(message).into_response())
}

/// `message-list-attachments`: each without its content if `$select`
/// leaves it out.
async fn attachments(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let message = outlook.message(&id).ok_or_else(not_found)?;
    let listed = message.attachments.iter().map(|(at, attachment)| {
        let json = attachment.json(at, message.at);
        select(&caller.call, json, "attachment")
    });
    let listed = listed.collect::<Result<Vec<_>, _>>()?;
    drop(inner);
    page(&fake, &caller.call, listed)
}

/// `attachment-get` with `/$value`: a file's content, or an item's as MIME,
/// a vCard or iCalendar; a link has none, which Graph answers with a 405.
async fn content(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path((id, attachment)): Path<(String, String)>,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let message = outlook.message(&id).ok_or_else(not_found)?;
    let found = message.attachments.iter().find(|(at, _)| *at == attachment);
    let (_, found) = found.ok_or_else(not_found)?;
    let (media_type, data) = match found {
        OutlookAttachment::File { file, .. } =>
            (file.media_type.as_str(), file.data.clone()),
        OutlookAttachment::Item { content, .. } =>
            ("text/plain", content.clone()),
        OutlookAttachment::Link { .. } => {
            let why = "The OData request is not supported.";
            let status = StatusCode::METHOD_NOT_ALLOWED;
            return Err(graph_error(status, "ErrorInvalidRequest", why));
        }
    };
    let media_type = [(header::CONTENT_TYPE, media_type.to_owned())];
    Ok((media_type, data).into_response())
}

/// `user-post-messages`: a draft of the message the body holds, in Drafts.
async fn draft(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Json(body): Json<Value>,
) -> Answer {
    let written = helpers::written(&body)?;
    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let drafts = outlook.folder("drafts").unwrap().id.clone();
    let id = new_id("AAkALgAAAAAAHYQDEapmEc2byACqAC-EWg0A");
    let message = OutlookMessage {
        id: id.clone(),
        conversation: new_id("AAQkAD"),
        folder: drafts,
        at: Timestamp::now(),
        from: None,
        to: written.to.unwrap_or_default(),
        cc: written.cc.unwrap_or_default(),
        bcc: written.bcc.unwrap_or_default(),
        subject: written.subject.unwrap_or_default(),
        internet_id: format!("<{}@outlook.com>", new_id("")),
        body: written.body.unwrap_or(OutlookBody::Text(String::new())),
        read: true,
        draft: true,
        reply_to: None,
        attachments: Vec::new(),
    };
    let json = message.json();
    outlook.messages.push(message);
    Ok((StatusCode::CREATED, Json(json)).into_response())
}

/// `message-post-attachments`: attaches the file the body holds, under
/// 3 MB, to draft `id`.
async fn attach(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Answer {
    let known = ["@odata.type", "name", "contentType", "contentBytes"];
    helpers::known(&body, &known)?;
    if body["@odata.type"] != "#microsoft.graph.fileAttachment" {
        return Err(bad_request("Only a file attachment is taken here."));
    }
    let (Some(name), Some(content)) =
        (body["name"].as_str(), body["contentBytes"].as_str())
    else {
        return Err(bad_request("A file attachment has a name and content."));
    };
    let data = STANDARD
        .decode(content)
        .map_err(|_| bad_request("Invalid contentBytes."))?;
    if data.len() >= POSTED_UNDER {
        let why = "An attachment of 3 MB or more takes an upload session.";
        return Err(bad_request(why));
    }
    let media_type = body["contentType"].as_str().unwrap_or_default();
    let file = FakeAttachment::new(name, media_type, &data);
    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let attachment_id = helpers::attach(outlook, &id, file)?;
    let message = outlook.message(&id).ok_or_else(not_found)?;
    let (_, attached) = message.attachments.last().unwrap();
    let json = attached.json(&attachment_id, message.at);
    Ok((StatusCode::CREATED, Json(json)).into_response())
}

/// `attachment-createuploadsession`: a session for a file of 3 MB or
/// more, which its URL takes, for draft `id`.
async fn create_upload_session(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> Answer {
    helpers::known(&body, &["AttachmentItem"])?;
    let item = &body["AttachmentItem"];
    helpers::known(item, &["attachmentType", "name", "size", "contentType"])?;
    let size = item["size"].as_u64().and_then(|s| usize::try_from(s).ok());
    let (Some("file"), Some(name), Some(size)) =
        (item["attachmentType"].as_str(), item["name"].as_str(), size)
    else {
        let why = "An AttachmentItem has its type, file, a name and a size.";
        return Err(bad_request(why));
    };
    if !(POSTED_UNDER..=MAX_UPLOAD).contains(&size) {
        let why = "An upload session takes a file of 3 MB to 150 MB.";
        return Err(bad_request(why));
    }
    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let message = outlook.message(&id).ok_or_else(not_found)?;
    if !message.draft {
        return Err(bad_request("Only a draft takes attachments."));
    }
    let (session, token) = (new_id("AAMkAD"), new_id(""));
    let base = &fake.base;
    let url = format!("{base}/uploads/{session}?authtoken={token}");
    let upload = Upload {
        key: caller.key.clone(),
        message: id,
        name: name.to_owned(),
        media_type: item["contentType"].as_str().unwrap_or_default().into(),
        size,
        token,
        data: Vec::new(),
    };
    inner.uploads.insert(session, upload);
    let expires = Timestamp::now() + SignedDuration::from_mins(15);
    let session = json!({
        "@odata.context":
            format!("{base}/v1.0/$metadata#microsoft.graph.uploadSession"),
        "uploadUrl": url,
        "expirationDateTime": helpers::utc(expires),
        "nextExpectedRanges": ["0-"],
    });
    Ok((StatusCode::CREATED, Json(session)).into_response())
}

/// A `PUT` to an upload session's URL: the file's next bytes, which
/// `Content-Range` names, under 4 MB, without a token. The last attaches
/// the file to its draft.
async fn upload(
    State(fake): State<Arc<Fake>>,
    Path(session): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Bytes,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    inner.calls.push(GraphCall {
        method: Method::PUT,
        path: format!("uploads/{session}"),
        query: Vec::new(),
    });
    let value = |name| headers.get(name).and_then(|v| v.to_str().ok());
    if value(header::AUTHORIZATION).is_some() {
        return Err(bad_request("An upload session's URL takes no token."));
    }
    if value(header::CONTENT_TYPE) != Some("application/octet-stream") {
        return Err(bad_request("An upload is application/octet-stream."));
    }
    let upload = inner.uploads.get_mut(&session).ok_or_else(not_found)?;
    let token = &upload.token;
    if query.as_deref() != Some(format!("authtoken={token}").as_str()) {
        let status = StatusCode::UNAUTHORIZED;
        let why = "The upload's authtoken is wrong.";
        return Err(graph_error(status, "InvalidAuthenticationToken", why));
    }
    if body.is_empty() || body.len() >= PIECE_UNDER {
        return Err(bad_request("A piece of an upload is 1 byte to 4 MB."));
    }
    let range = value(header::CONTENT_RANGE).and_then(helpers::range);
    let (start, end) = (upload.data.len(), upload.data.len() + body.len());
    if end > upload.size || range != Some((start, end - 1, upload.size)) {
        let why = "The Content-Range isn't the next bytes of the file.";
        return Err(bad_request(why));
    }
    upload.data.extend_from_slice(&body);
    if end < upload.size {
        let answer = json!({ "nextExpectedRanges": [format!("{end}-")] });
        return Ok(Json(answer).into_response());
    }

    let upload = inner.uploads.remove(&session).unwrap();
    let file =
        FakeAttachment::new(&upload.name, &upload.media_type, &upload.data);
    let outlook = inner.outlook(&upload.key);
    let attachment = helpers::attach(outlook, &upload.message, file)?;
    let (base, message) = (&fake.base, &upload.message);
    let location =
        format!("{base}/v1.0/me/messages/{message}/attachments/{attachment}");
    Ok((StatusCode::CREATED, [(header::LOCATION, location)]).into_response())
}

/// `message-createreply`: a draft in reply to mail `id`, in its
/// conversation, to its sender unless the body's message says, with what
/// else that message writes; a comment and a body together are refused.
async fn create_reply(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
    body: Option<Json<Value>>,
) -> Answer {
    let body = body.map(|Json(body)| body).unwrap_or_else(|| json!({}));
    let empty = json!({});
    let written = helpers::written(body.get("message").unwrap_or(&empty))?;
    let comment = body["comment"].as_str();
    if comment.is_some() && written.body.is_some() {
        let why = "Specify either the comment or the body of the message.";
        return Err(bad_request(why));
    }
    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let original = outlook.message(&id).ok_or_else(not_found)?;
    let quoted = match &original.body {
        OutlookBody::Html(html) => html.clone(),
        OutlookBody::Text(text) => helpers::html(text),
    };
    let comment = comment.unwrap_or_default();
    let message = OutlookMessage {
        id: new_id("AAkALgAAAAAAHYQDEapmEc2byACqAC-EWg0A"),
        conversation: original.conversation.clone(),
        folder: outlook.folder("drafts").unwrap().id.clone(),
        at: Timestamp::now(),
        from: None,
        to: written
            .to
            .unwrap_or_else(|| original.from.iter().cloned().collect()),
        cc: written.cc.unwrap_or_default(),
        bcc: written.bcc.unwrap_or_default(),
        subject: written
            .subject
            .unwrap_or_else(|| format!("RE: {}", original.subject)),
        internet_id: format!("<{}@outlook.com>", new_id("")),
        body: written.body.unwrap_or_else(|| {
            OutlookBody::Html(format!("{comment}<hr>{quoted}"))
        }),
        read: true,
        draft: true,
        reply_to: Some(original.id.clone()),
        attachments: Vec::new(),
    };
    let json = message.json();
    outlook.messages.push(message);
    Ok((StatusCode::CREATED, Json(json)).into_response())
}

/// `message-send`: sends draft `id`, from the account, moving it to Sent
/// Items; one without recipients is refused.
async fn send(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let address = inner.accounts[&caller.key].address.clone();
    let outlook = inner.outlook(&caller.key);
    let sent = outlook.folder("sentitems").unwrap().id.clone();
    let message = outlook.message_mut(&id).ok_or_else(not_found)?;
    if !message.draft {
        return Err(bad_request("Only a draft can be sent."));
    }
    if message.to.is_empty() && message.cc.is_empty() && message.bcc.is_empty()
    {
        let why = "At least one recipient is not valid., A message can't be \
                   sent because it contains no recipients.";
        let status = StatusCode::BAD_REQUEST;
        return Err(graph_error(status, "ErrorInvalidRecipients", why));
    }
    message.draft = false;
    message.folder = sent;
    message.from = Some(address);
    message.at = Timestamp::now();
    let message = message.clone();
    outlook.sent.push(message);
    Ok(StatusCode::ACCEPTED.into_response())
}

/// `message-delete`: moves mail `id` to Deleted Items, or ends it if it is
/// there.
async fn delete(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let deleted = outlook.folder("deleteditems").unwrap().id.clone();
    let message = outlook.message_mut(&id).ok_or_else(not_found)?;
    match message.folder == deleted {
        true => outlook.messages.retain(|message| message.id != id),
        false => message.folder = deleted,
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `user-list-mailfolders`: the folders at the top.
async fn top_folders(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
) -> Answer {
    folders(&fake, &caller, ROOT)
}

/// `mailfolder-list-childfolders`: the folders in folder `id`.
async fn child_folders(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer {
    folders(&fake, &caller, &id)
}

/// The folders in folder `id`, a page of them.
fn folders(fake: &Fake, caller: &Caller, id: &str) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let parent = outlook.folder(id).ok_or_else(not_found)?;
    let folders = outlook.folders.iter().filter(|f| f.parent == parent.id);
    let folders = folders
        .map(|folder| select(&caller.call, folder.json(outlook), "mailFolder"));
    let folders = folders.collect::<Result<Vec<_>, _>>()?;
    drop(inner);
    page(fake, &caller.call, folders)
}

/// `mailfolder-get`: folder `id`, which may be a well-known name.
async fn folder(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let outlook = inner.outlook(&caller.key);
    let folder = outlook.folder(&id).ok_or_else(not_found)?;
    let folder = select(&caller.call, folder.json(outlook), "mailFolder")?;
    Ok(Json(folder).into_response())
}

/// What a message that `lexebot` wrote says, each part of it if it says it.
struct Written {
    subject: Option<String>,
    body: Option<OutlookBody>,
    to: Option<Vec<String>>,
    cc: Option<Vec<String>>,
    bcc: Option<Vec<String>>,
}

mod helpers {
    use super::*;

    /// `at`, as Graph writes a time.
    pub(super) fn utc(at: Timestamp) -> String {
        at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
    }

    /// `text` as HTML, as Graph gives a mail written in text.
    pub(super) fn html(text: &str) -> String {
        let escaped = text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('\n', "<br>\r\n");
        format!(
            "<html><head>\r\n<meta http-equiv=\"Content-Type\" \
             content=\"text/html; charset=utf-8\"></head><body><div \
             class=\"PlainText\">{escaped}</div></body></html>"
        )
    }

    /// `html` without its tags.
    pub(super) fn untagged(html: &str) -> String {
        let mut text = String::new();
        let mut tag = false;
        for c in html.chars() {
            match c {
                '<' => tag = true,
                '>' => tag = false,
                c if !tag => text.push(c),
                _ => (),
            }
        }
        text
    }

    /// Attaches `file` to `outlook`'s draft `id`, returning the
    /// attachment's id.
    pub(super) fn attach(
        outlook: &mut FakeOutlook,
        id: &str,
        file: FakeAttachment,
    ) -> Result<String, Response> {
        let message = outlook.message_mut(id).ok_or_else(not_found)?;
        if !message.draft {
            return Err(bad_request("Only a draft takes attachments."));
        }
        let attachment = new_id("AAMkAD");
        let file = OutlookAttachment::File {
            file,
            inline: false,
        };
        message.attachments.push((attachment.clone(), file));
        Ok(attachment)
    }

    /// Refuses `object` unless it is one whose properties are all `known`.
    pub(super) fn known(
        object: &Value,
        known: &[&str],
    ) -> Result<(), Response> {
        let object =
            object.as_object().ok_or_else(|| bad_request("Invalid."))?;
        match object.keys().find(|key| !known.contains(&key.as_str())) {
            Some(key) =>
                Err(bad_request(&format!("Unknown property '{key}'."))),
            None => Ok(()),
        }
    }

    /// The bytes that `range`, a `Content-Range`, names, `bytes a-b/n`:
    /// `(a, b, n)`.
    pub(super) fn range(range: &str) -> Option<(usize, usize, usize)> {
        let (span, total) = range.strip_prefix("bytes ")?.split_once('/')?;
        let (start, end) = span.split_once('-')?;
        Some((start.parse().ok()?, end.parse().ok()?, total.parse().ok()?))
    }

    /// The names in `list`, a header's, each as it is written.
    pub(super) fn split(list: &str) -> Vec<String> {
        let mut names = Vec::new();
        let (mut name, mut quoted, mut angled) = (String::new(), false, false);
        for c in list.chars() {
            match c {
                '"' => quoted = !quoted,
                '<' => angled = true,
                '>' => angled = false,
                ',' if !quoted && !angled => {
                    names.push(std::mem::take(&mut name));
                    continue;
                }
                _ => (),
            }
            name.push(c);
        }
        names.push(name);
        let names = names.into_iter().map(|name| name.trim().to_owned());
        names.filter(|name| !name.is_empty()).collect()
    }

    /// `who`, `Name <address>` or an address, as Graph writes a recipient:
    /// with the address as the name, if it has none.
    pub(super) fn recipient(who: &str) -> Value {
        let (name, address) = match who.rsplit_once('<') {
            Some((name, address)) => {
                let name = name.trim().trim_matches('"');
                (name, address.trim_end_matches('>'))
            }
            None => (who, who),
        };
        let name = if name.is_empty() { address } else { name };
        json!({ "emailAddress": { "name": name, "address": address } })
    }

    /// The recipients that `list`, a message's, writes, each as a header
    /// names one.
    fn recipients(list: &Value) -> Option<Vec<String>> {
        let list = list.as_array()?.iter().map(|recipient| {
            let email = &recipient["emailAddress"];
            let address = email["address"].as_str()?;
            Some(match email["name"].as_str() {
                Some(name) => format!("{name} <{address}>"),
                None => address.to_owned(),
            })
        });
        list.collect()
    }

    /// What `message` writes, or Graph's refusal of what it can't.
    pub(super) fn written(message: &Value) -> Result<Written, Response> {
        let object = message
            .as_object()
            .ok_or_else(|| bad_request("Invalid request."))?;
        if let Some(key) = object.keys().find(|k| !WRITABLE.contains(&&***k)) {
            let why = format!(
                "The property '{key}' does not exist on type \
                 'Microsoft.OutlookServices.Message'."
            );
            return Err(bad_request(&why));
        }
        let list = |name: &str| match object.get(name) {
            None => Ok(None),
            Some(list) => recipients(list)
                .map(Some)
                .ok_or_else(|| bad_request("Invalid recipients.")),
        };
        let body = match object.get("body") {
            None => None,
            Some(body) => {
                let content = body["content"].as_str().unwrap_or_default();
                let kind = body["contentType"].as_str().unwrap_or_default();
                Some(match kind.to_lowercase().as_str() {
                    "text" => OutlookBody::Text(content.to_owned()),
                    "html" => OutlookBody::Html(content.to_owned()),
                    _ => return Err(bad_request("Invalid contentType.")),
                })
            }
        };
        Ok(Written {
            subject: object["subject"].as_str().map(str::to_owned),
            body,
            to: list("toRecipients")?,
            cc: list("ccRecipients")?,
            bcc: list("bccRecipients")?,
        })
    }
}
