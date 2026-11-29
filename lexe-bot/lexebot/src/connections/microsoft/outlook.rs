//! Outlook's mail as a [`Mailbox`], over Microsoft Graph. The endpoints it
//! calls, with their reference pages, each
//! `https://learn.microsoft.com/en-us/graph/api/<page>?view=graph-rest-1.0`:
//!
//! - `GET /v1.0/me/messages`, or a folder's
//!   `/v1.0/me/mailFolders/{id}/messages`, a search: `user-list-messages`,
//!   `mailfolder-list-messages`, with `$search`
//!   (<https://learn.microsoft.com/en-us/graph/search-query-parameter>) or
//!   `$filter` (<https://learn.microsoft.com/en-us/graph/filter-query-parameter>)
//! - `GET /v1.0/me/mailFolders`, `/v1.0/me/mailFolders/{id}` and
//!   `/v1.0/me/mailFolders/{id}/childFolders`, folders by name:
//!   `user-list-mailfolders`, `mailfolder-get`, `mailfolder-list-childfolders`,
//!   and the well-known names: `resources/mailfolder`
//! - `GET /v1.0/me/messages/{id}`, a read: `message-get`
//! - `GET /v1.0/me/messages/{id}/attachments`, and an attachment's content,
//!   `/attachments/{id}/$value`: `message-list-attachments`, `attachment-get`
//! - `POST /v1.0/me/messages`, a draft, or
//!   `/v1.0/me/messages/{id}/createReply`, a reply's: `user-post-messages`,
//!   `message-createreply`
//! - `POST /v1.0/me/messages/{id}/attachments`, a draft's file, and
//!   `/attachments/createUploadSession`, a session for a larger one, whose
//!   URL it is sent to by `PUT` in pieces: `message-post-attachments`,
//!   `attachment-createuploadsession`, and
//!   <https://learn.microsoft.com/en-us/graph/outlook-large-attachments>
//! - `POST /v1.0/me/messages/{id}/send`: `message-send`
//! - `DELETE /v1.0/me/messages/{id}`, a draft whose send, or one of whose
//!   files, was refused: `message-delete`
//!
//! `$search` and `$filter` don't combine on messages, so a search with
//! words is a `$search`, whose dates are days, and Graph's answer is
//! checked against the rest; one without is a `$filter`. A mail is sent as
//! JSON, a draft first: a reply drafted with `createReply` joins its
//! conversation, and a draft takes its files apart, as a request holds 4 MB:
//! one "under 3 MB" in a request, and a larger one through an upload
//! session, in pieces of 3 MiB, which Graph's page asks to keep under 4 MB.
//! A draft whose file isn't attached is deleted, so nothing is sent, and
//! if the delete isn't known to have worked, the failure says so.

use std::sync::Arc;

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::future;
use jiff::{Span, Timestamp, tz::Offset};
use lexe_bot_core::log::{Connection, Grant};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use super::api::{self, EmailAddress, Graph, ItemBody, Page, Recipient};
use crate::connections::{
    ApiError, ConnectionSource, Moment, TokenError, Wrote,
    api::Api,
    mail::{
        Address, Attachment, AttachmentError, Mail, MailQuery, MailSummary,
        Mailbox, NewAttachment, Outgoing,
    },
};

/// A connection's Outlook mail.
pub struct Outlook {
    api: Api<Graph>,
}

/// A mail, as Graph answers it, with the properties asked for.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    id: String,
    #[serde(default)]
    conversation_id: String,
    #[serde(default)]
    parent_folder_id: String,
    /// When it was received, in UTC.
    received_date_time: Option<String>,
    subject: Option<String>,
    /// The start of its text.
    body_preview: Option<String>,
    #[serde(default)]
    is_read: bool,
    from: Option<Recipient>,
    #[serde(default)]
    to_recipients: Vec<Recipient>,
    #[serde(default)]
    cc_recipients: Vec<Recipient>,
    body: Option<ItemBody>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Folder {
    id: String,
    #[serde(default)]
    display_name: String,
}

/// An attachment, as a list answers it, without its content.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphAttachment {
    /// A file's, an Outlook item's, such as an attached mail, or a link's
    /// to a file kept online.
    #[serde(default, rename = "@odata.type")]
    kind: String,
    id: String,
    name: Option<String>,
    content_type: Option<String>,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

/// An upload session, as Graph answers one: where its file's bytes go.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadSession {
    upload_url: String,
}

impl Outlook {
    /// What a search reads of each mail.
    const SUMMARY: &str = "id,conversationId,parentFolderId,\
                           receivedDateTime,subject,bodyPreview,isRead,from,\
                           toRecipients";
    /// What a read reads.
    const READ: &str = "id,conversationId,parentFolderId,receivedDateTime,\
                        subject,bodyPreview,isRead,from,toRecipients,\
                        ccRecipients,body";
    /// How many mails a page of a search with words holds, and how many
    /// pages it reads: as many as `$search` finds.
    const PAGE: usize = 100;
    const PAGES: usize = 10;
    /// The most folders, or attachments, read of a list.
    const MAX_LISTED: usize = 500;
    /// The folders a search without one leaves out, as Gmail's does.
    const LEFT_OUT: &[&str] = &["junkemail", "deleteditems"];
    /// What Graph calls an attachment that is a link, which has no content.
    const REFERENCE: &str = "#microsoft.graph.referenceAttachment";
    /// What Graph calls an attached Outlook item.
    const ITEM: &str = "#microsoft.graph.itemAttachment";
    /// The bytes that a file sent in one request has fewer of, Graph's
    /// "under 3 MB"; a larger one goes through an upload session.
    const POSTED_UNDER: usize = 3_000_000;
    /// The bytes of a file that each request of an upload session sends.
    const UPLOAD_PIECE: usize = 3 << 20;
    /// Where an upload session's URL may lead, besides Graph.
    const UPLOADS: &str = "https://outlook.office.com/";

    /// `connection`'s Outlook mail.
    pub fn new(
        source: Arc<dyn ConnectionSource>,
        connection: Connection,
        http: reqwest::Client,
    ) -> Result<Self, ApiError> {
        let api = Api::new(source, connection, Grant::Mail, http)?;
        Ok(Self { api })
    }

    /// The id of folder `name`: a well-known one's, which Graph takes as
    /// one, or one of that name, in any case, at the top or in the inbox.
    async fn folder(&self, name: &str) -> Result<String, ApiError> {
        let name = name.trim();
        let known = match name.to_lowercase().as_str() {
            "inbox" => Some("inbox"),
            "sent" => Some("sentitems"),
            "draft" | "drafts" => Some("drafts"),
            "spam" | "junk" => Some("junkemail"),
            "trash" => Some("deleteditems"),
            _ => None,
        };
        if let Some(known) = known {
            return Ok(known.to_owned());
        }
        let query = [("$select", "id,displayName"), ("$top", "100")];
        let lower = name.to_lowercase();
        let named =
            |folder: &Folder| folder.display_name.to_lowercase() == lower;
        let places = [
            &["mailFolders"][..],
            &["mailFolders", "inbox", "childFolders"],
        ];
        for path in places {
            let first = self.api.get(&helpers::path(path), &query).await?;
            let found =
                api::collect(&self.api, first, 1, Self::MAX_LISTED, named);
            if let Some(folder) = found.await?.pop() {
                return Ok(folder.id);
            }
        }
        let address = self.api.address();
        Err(ApiError::Refused(format!(
            "No folder of {address}'s is named {name:?}: name one of its \
             folders, or inbox, sent, drafts, spam or trash"
        )))
    }

    /// The ids of [`Self::LEFT_OUT`].
    async fn left_out(&self) -> Result<Vec<String>, ApiError> {
        let ids = Self::LEFT_OUT.iter().map(|known| async move {
            let path = helpers::path(&["mailFolders", known]);
            let folder = self.api.get::<Id>(&path, &[("$select", "id")]);
            folder.await.map(|folder| folder.id)
        });
        future::try_join_all(ids).await
    }

    /// Mail `id`'s attachments, in Graph's order.
    async fn attachments(
        &self,
        id: &str,
    ) -> Result<Vec<GraphAttachment>, ApiError> {
        let path = helpers::path(&["messages", id, "attachments"]);
        let query = [("$select", "id,name,contentType,size,isInline")];
        let first = self.api.get(&path, &query).await?;
        let max = Self::MAX_LISTED;
        api::collect(&self.api, first, max, max, |_| true).await
    }

    /// Saves `mail` as a draft: a reply's, in its conversation, if it is one.
    async fn save(&self, mail: &Outgoing) -> Result<Wrote<Id>, ApiError> {
        let message = helpers::message(mail);
        let (path, body) = match mail.reply_to() {
            None => (helpers::path(&["messages"]), message),
            Some(id) => {
                let path = helpers::path(&["messages", id, "createReply"]);
                (path, json!({ "message": message }))
            }
        };
        self.api.write(Method::POST, &path, &[], &body).await
    }

    /// Attaches `mail`'s files to its draft, `id`, which a failure deletes,
    /// so nothing is left of it.
    async fn attach(&self, id: &str, mail: &Outgoing) -> Result<(), ApiError> {
        for file in mail.attachments() {
            if let Err(e) = self.attach_file(id, file).await {
                return Err(self.discard(id, e).await);
            }
        }
        Ok(())
    }

    /// Attaches `file` to draft `id`: in one request, if it is small
    /// enough, else through an upload session.
    async fn attach_file(
        &self,
        id: &str,
        file: &NewAttachment,
    ) -> Result<(), ApiError> {
        let (name, data) = (file.name(), file.data());
        let attached = match data.len() < Self::POSTED_UNDER {
            true => {
                let path = helpers::path(&["messages", id, "attachments"]);
                let body = json!({
                    "@odata.type": "#microsoft.graph.fileAttachment",
                    "name": name,
                    "contentType": file.media_type(),
                    "contentBytes": STANDARD.encode(data),
                });
                let posted =
                    self.api.write::<Value>(Method::POST, &path, &[], &body);
                posted.await?.map(|_| ())
            }
            false => self.upload(id, file).await?,
        };
        match attached {
            Wrote::Done(()) | Wrote::Unread => Ok(()),
            Wrote::Unanswered => Err(ApiError::Later(format!(
                "Microsoft didn't answer while {name} was attached; try \
                 again later"
            ))),
        }
    }

    /// Attaches `file` to draft `id` through an upload session, a piece at
    /// a time.
    async fn upload(
        &self,
        id: &str,
        file: &NewAttachment,
    ) -> Result<Wrote<()>, ApiError> {
        let data = file.data();
        let path = ["messages", id, "attachments", "createUploadSession"];
        let path = helpers::path(&path);
        let item = json!({
            "attachmentType": "file",
            "name": file.name(),
            "size": data.len(),
            "contentType": file.media_type(),
        });
        let body = json!({ "AttachmentItem": item });
        let session = self.api.write(Method::POST, &path, &[], &body);
        let Wrote::Done(UploadSession { upload_url }) = session.await? else {
            return Ok(Wrote::Unanswered);
        };
        let total = data.len();
        let starts = (0..total).step_by(Self::UPLOAD_PIECE);
        for (start, piece) in starts.zip(data.chunks(Self::UPLOAD_PIECE)) {
            let end = start + piece.len() - 1;
            let range = format!("bytes {start}-{end}/{total}");
            let sent =
                self.api.upload(&upload_url, Self::UPLOADS, &range, piece);
            if let Wrote::Unanswered = sent.await? {
                return Ok(Wrote::Unanswered);
            }
        }
        Ok(Wrote::Done(()))
    }

    /// Deletes draft `id`, which a failed send or file left, and returns
    /// `error`, saying that a draft may be left unless the delete worked.
    async fn discard(&self, id: &str, error: ApiError) -> ApiError {
        let draft = helpers::path(&["messages", id]);
        match self.api.act(Method::DELETE, &draft, &[], None).await {
            Ok(Wrote::Done(()) | Wrote::Unread) => return error,
            Ok(Wrote::Unanswered) => (),
            Err(why) =>
                tracing::warn!("Failed to delete an unsent draft: {why}"),
        }
        helpers::maybe_left(error)
    }
}

#[async_trait]
impl Mailbox for Outlook {
    async fn search(
        &self,
        query: &MailQuery,
    ) -> Result<Vec<MailSummary>, ApiError> {
        let (folder, left_out) = match &query.folder {
            Some(name) => (Some(self.folder(name).await?), Vec::new()),
            None => (None, self.left_out().await?),
        };
        let path = match &folder {
            Some(folder) => helpers::path(&["mailFolders", folder, "messages"]),
            None => helpers::path(&["messages"]),
        };
        let mut params = vec![("$select", Self::SUMMARY)];
        let (search, filter) = (helpers::search(query), helpers::filter(query));
        let top = match &search {
            Some(search) => {
                params.push(("$search", search.as_str()));
                Self::PAGE.to_string()
            }
            None => {
                params.push(("$filter", filter.as_str()));
                params.push(("$orderby", "receivedDateTime desc"));
                query.limit.to_string()
            }
        };
        params.push(("$top", &top));
        let first = self.api.get::<Page<Message>>(&path, &params).await?;
        let keep = |message: &Message| {
            !left_out.contains(&message.parent_folder_id)
                && helpers::matches(message, query)
        };
        let found =
            api::collect(&self.api, first, query.limit, Self::PAGES, keep);
        Ok(found.await?.iter().map(helpers::summary).collect())
    }

    async fn read(&self, id: &str) -> Result<Mail, ApiError> {
        let path = helpers::path(&["messages", id]);
        let message =
            self.api.get::<Message>(&path, &[("$select", Self::READ)]);
        let (message, attachments) =
            future::try_join(message, self.attachments(id)).await?;
        let text = message.body.as_ref().map(ItemBody::text);
        Ok(Mail {
            summary: helpers::summary(&message),
            cc: helpers::recipients(&message.cc_recipients),
            text: text.unwrap_or_default(),
            attachments: attachments.iter().map(helpers::attachment).collect(),
        })
    }

    async fn attachment(
        &self,
        id: &str,
        position: usize,
        max: u64,
    ) -> Result<(Attachment, Vec<u8>), AttachmentError> {
        let listed = self.attachments(id).await?;
        let count = listed.len();
        let found = position.checked_sub(1).and_then(|at| listed.get(at));
        let found = found.ok_or(AttachmentError::NoSuch { count })?;
        if found.kind == Self::REFERENCE {
            return Err(AttachmentError::Api(ApiError::Refused(format!(
                "Attachment {position} is a link to a file kept online, not \
                 a file in the mail, so it can't be saved"
            ))));
        }
        let check = |size: u64| match size > max {
            true => Err(AttachmentError::TooLarge { size }),
            false => Ok(()),
        };
        check(found.size)?;

        let path = ["messages", id, "attachments", &found.id, "$value"];
        let max_body = usize::try_from(max).unwrap_or(usize::MAX);
        let data = self
            .api
            .get_bytes(&helpers::path(&path), &[], max_body)
            .await?;
        check(u64::try_from(data.len()).unwrap_or(u64::MAX))?;
        let mut attachment = helpers::attachment(found);
        if found.kind == Self::ITEM {
            attachment.media_type = helpers::item_type(&data).to_owned();
        }
        Ok((attachment, data))
    }

    async fn draft(&self, mail: &Outgoing) -> Result<Wrote<String>, ApiError> {
        match self.save(mail).await? {
            Wrote::Done(Id { id }) => {
                self.attach(&id, mail).await?;
                Ok(Wrote::Done(id))
            }
            _ if !mail.attachments().is_empty() => Err(ApiError::Later(
                "Microsoft's answer to saving the draft was lost, so its \
                 files weren't attached, but a draft of it may be left"
                    .to_owned(),
            )),
            saved => Ok(saved.map(|draft| draft.id)),
        }
    }

    /// Sends a draft of `mail`, with its files, which a refused send
    /// deletes.
    async fn send(&self, mail: &Outgoing) -> Result<Wrote<String>, ApiError> {
        let Wrote::Done(Id { id }) = self.save(mail).await? else {
            return Err(ApiError::Later(
                "Microsoft's answer to saving the mail before sending it was \
                 lost, so nothing was sent, but a draft of it may be left"
                    .to_owned(),
            ));
        };
        self.attach(&id, mail).await?;
        let path = helpers::path(&["messages", &id, "send"]);
        match self.api.act(Method::POST, &path, &[], None).await {
            Ok(sent) => Ok(sent.map(|()| id)),
            Err(e) => Err(self.discard(&id, e).await),
        }
    }
}

mod helpers {
    use super::*;

    /// `error`, saying that a draft of its mail may be left in the drafts
    /// folder, unless it has no words to say it in.
    pub(super) fn maybe_left(mut error: ApiError) -> ApiError {
        match &mut error {
            ApiError::Refused(why)
            | ApiError::Later(why)
            | ApiError::Token(
                TokenError::Broken { why }
                | TokenError::Unavailable { why }
                | TokenError::Failed { why },
            ) => {
                why.truncate(why.trim_end_matches('.').len());
                why.push_str(
                    ", and a draft of the mail may be left in the drafts \
                     folder",
                );
            }
            ApiError::Token(TokenError::NotConnected) => (),
        }
        error
    }

    /// `rest`, under the account's Graph.
    pub(super) fn path<'a>(rest: &[&'a str]) -> Vec<&'a str> {
        let me = ["v1.0", "me"];
        me.into_iter().chain(rest.iter().copied()).collect()
    }

    /// The words that `text` gives KQL, lowercase so that none is an
    /// operator (`AND`, `OR`, `NOT`), and without what KQL reads as its
    /// own: quotes, parentheses, a property's colon, a range, a wildcard,
    /// or an exclusion.
    fn words(text: &str) -> Vec<String> {
        text.split(|c: char| c.is_whitespace() || "\"\\():*<>=".contains(c))
            .map(|word| word.trim_start_matches(['-', '+']))
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    /// Graph's `$search` for `query`, if it has words, else `None`: KQL,
    /// each word a term that must match. Its dates are a day wider than
    /// asked, as KQL takes a day alone, in a zone Graph doesn't say, so
    /// that [`matches()`] then checks the times.
    pub(super) fn search(query: &MailQuery) -> Option<String> {
        let text = query.text.iter().flat_map(|text| words(text));
        let mut terms = text.collect::<Vec<_>>();
        let properties = [
            ("from", &query.from),
            ("recipients", &query.to),
            ("subject", &query.subject),
        ];
        for (property, value) in properties {
            let value = value.iter().flat_map(|value| words(value));
            terms.extend(value.map(|word| format!("{property}:{word}")));
        }
        if terms.is_empty() {
            return None;
        }
        let day = |at: Timestamp, days: i64| {
            let at = at.checked_add(Span::new().hours(24 * days)).unwrap_or(at);
            at.strftime("%Y-%m-%d").to_string()
        };
        if let Some(after) = query.after {
            terms.push(format!("received>={}", day(after, -1)));
        }
        if let Some(before) = query.before {
            terms.push(format!("received<={}", day(before, 1)));
        }
        Some(format!("\"{}\"", terms.join(" ")))
    }

    /// Graph's `$filter` for `query`'s times and read state. Its first
    /// clause is on `receivedDateTime`, which the order is by, as Graph
    /// asks of a `$filter` with an `$orderby`.
    pub(super) fn filter(query: &MailQuery) -> String {
        let after = query.after.unwrap_or(Timestamp::UNIX_EPOCH);
        let mut clauses = vec![format!("receivedDateTime ge {after}")];
        if let Some(before) = query.before {
            clauses.push(format!("receivedDateTime lt {before}"));
        }
        if let Some(unread) = query.unread {
            clauses.push(format!("isRead eq {}", !unread));
        }
        clauses.join(" and ")
    }

    /// Whether `message` is within `query`'s times and has its read state,
    /// which a `$search` can't ask.
    pub(super) fn matches(message: &Message, query: &MailQuery) -> bool {
        let at = received(message);
        query.after.is_none_or(|after| after <= at)
            && query.before.is_none_or(|before| at < before)
            && query.unread.is_none_or(|unread| unread != message.is_read)
    }

    /// When `message` was received.
    fn received(message: &Message) -> Timestamp {
        let at = message.received_date_time.as_deref();
        at.and_then(|at| at.parse().ok())
            .unwrap_or(Timestamp::UNIX_EPOCH)
    }

    /// What a search shows of `message`.
    pub(super) fn summary(message: &Message) -> MailSummary {
        MailSummary {
            id: message.id.clone(),
            thread: message.conversation_id.clone(),
            date: Moment {
                at: received(message),
                offset: Offset::UTC,
            },
            from: message.from.iter().map(recipient).collect(),
            to: recipients(&message.to_recipients),
            subject: message.subject.clone().unwrap_or_default(),
            snippet: message.body_preview.clone().unwrap_or_default(),
            unread: !message.is_read,
        }
    }

    /// `list`, as a header lists them.
    pub(super) fn recipients(list: &[Recipient]) -> String {
        list.iter().map(recipient).collect::<Vec<_>>().join(", ")
    }

    /// `recipient`, as a header names one. Graph names one by its address
    /// if it has no name, which the header then leaves out.
    fn recipient(recipient: &Recipient) -> String {
        let EmailAddress { name, address } = &recipient.email_address;
        let name = name.as_deref().filter(|name| {
            !name.is_empty() && address.as_deref() != Some(*name)
        });
        match (name, address) {
            (Some(name), Some(address)) => format!("{name} <{address}>"),
            (Some(name), None) => name.to_owned(),
            (None, address) => address.clone().unwrap_or_default(),
        }
    }

    /// What a read lists of `attachment`. An Outlook item has no type, so
    /// it is given Outlook's own.
    pub(super) fn attachment(attachment: &GraphAttachment) -> Attachment {
        let media_type = match &attachment.content_type {
            Some(media_type) => media_type.clone(),
            None if attachment.kind == Outlook::ITEM =>
                "application/vnd.ms-outlook".to_owned(),
            None => "application/octet-stream".to_owned(),
        };
        Attachment {
            name: attachment.name.clone().unwrap_or_default(),
            media_type,
            size: attachment.size,
        }
    }

    /// The type of `data`, an Outlook item's content, which Graph gives as
    /// a vCard for a contact, iCalendar for an event, and MIME for a mail.
    pub(super) fn item_type(data: &[u8]) -> &'static str {
        let starts = |with: &[u8]| {
            data.trim_ascii_start()
                .get(..with.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(with))
        };
        if starts(b"BEGIN:VCARD") {
            "text/vcard"
        } else if starts(b"BEGIN:VCALENDAR") {
            "text/calendar"
        } else {
            "message/rfc822"
        }
    }

    /// `mail` as Graph takes a message.
    pub(super) fn message(mail: &Outgoing) -> Value {
        let list = |list: &[Address]| {
            let list = list.iter().map(|address| {
                let mut email = json!({ "address": address.address() });
                if let Some(name) = address.name() {
                    email["name"] = json!(name);
                }
                json!({ "emailAddress": email })
            });
            list.collect::<Vec<_>>()
        };
        json!({
            "subject": mail.subject(),
            "body": { "contentType": "text", "content": mail.text() },
            "toRecipients": list(mail.to()),
            "ccRecipients": list(mail.cc()),
            "bccRecipients": list(mail.bcc()),
        })
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        ids::{ConnectionId, HomeId},
        log::{ConnectionProvider, ConnectionState},
    };
    use lexe_byte_array::ByteArray;
    use reqwest::StatusCode;

    use super::*;
    use crate::test_utils::{
        connections::FakeConnections,
        mail::{FakeAttachment, FakeMail, INVOICE_CSV, INVOICE_PDF},
        microsoft::{
            FakeMicrosoft, GraphCall, GraphFailure, MicrosoftAccount,
            outlook::{OutlookAttachment, OutlookBody},
        },
    };

    /// Carol's Outlook mail, at a fake Microsoft that holds `mails`.
    struct World {
        microsoft: FakeMicrosoft,
        connections: Arc<FakeConnections>,
        connection: Connection,
        /// The connection's first access token.
        token: String,
        outlook: Outlook,
    }

    impl World {
        async fn new(mails: Vec<FakeMail>) -> Self {
            Self::granting(&["Mail.ReadWrite", "Mail.Send"], mails).await
        }

        /// As [`Self::new`], the connection granting `scopes`.
        async fn granting(scopes: &[&str], mails: Vec<FakeMail>) -> Self {
            let microsoft = FakeMicrosoft::start().await;
            microsoft.grant(&carol(), scopes);
            for mail in mails {
                microsoft.add_mail(&carol(), mail);
            }
            let api = format!("{}/microsoft", microsoft.url);
            let connections = Arc::new(FakeConnections::new(&api));
            let connection = connection();
            let token = microsoft.access_token(&carol());
            connections.add(connection.clone(), Ok(token.clone()));
            let http = reqwest::Client::new();
            let outlook =
                Outlook::new(connections.clone(), connection.clone(), http);
            Self {
                microsoft,
                connections,
                connection,
                token,
                outlook: outlook.unwrap(),
            }
        }

        /// The ids that a search for `query` finds.
        async fn search(&self, query: MailQuery) -> Vec<String> {
            let found = self.outlook.search(&query).await.unwrap();
            found.into_iter().map(|summary| summary.id).collect()
        }

        /// The calls to Graph so far whose method and path hold `call`.
        fn calls(&self, call: &str) -> Vec<GraphCall> {
            let calls = self.microsoft.calls().into_iter();
            calls
                .filter(|c| format!("{} {}", c.method, c.path).contains(call))
                .collect()
        }
    }

    fn carol() -> MicrosoftAccount {
        let id = "00000000-0000-0000-66f3-3332eca7ea81";
        MicrosoftAccount::personal(id, "carol@outlook.com")
    }

    /// Carol's connection, granting mail.
    fn connection() -> Connection {
        Connection {
            id: ConnectionId::from_array([1; 16]),
            home: HomeId::from_array([1; 16]),
            provider: ConnectionProvider::Microsoft,
            address: carol().address,
            grants: vec![Grant::Mail],
            state: ConnectionState::Connected,
        }
    }

    /// A mail from `from`, at `secs` after the fake's first.
    fn mail(
        id: &str,
        from: &str,
        subject: &str,
        text: &str,
        secs: i64,
    ) -> FakeMail {
        let mut mail = FakeMail::new(id, from, subject, text);
        mail.at = Timestamp::from_second(1_800_000_000 + secs).unwrap();
        mail
    }

    fn query() -> MailQuery {
        MailQuery {
            limit: 10,
            ..MailQuery::default()
        }
    }

    fn mailing(to: &str, subject: &str, reply_to: Option<&str>) -> Outgoing {
        let to = [to.to_owned()];
        let reply_to = reply_to.map(str::to_owned);
        let text = "Yes, at noon.\nCarol".to_owned();
        Outgoing::new(&to, &[], &[], subject.to_owned(), text, reply_to)
            .unwrap()
    }

    /// Every field of a query narrows a search: words through `$search`,
    /// whose days are checked to the second; times and the read state
    /// alone through `$filter`; a folder by its well-known name or its own,
    /// in any case, at the top or in the inbox. Junk and deleted mail is
    /// left out unless asked for, and what the model gave adds no
    /// operator.
    #[tokio::test]
    async fn every_field_narrows_a_search() {
        let mut read =
            mail("m1", "Bob <bob@example.com>", "Lunch plans", "Pizza?", 0);
        read.labels = vec!["INBOX".to_owned()];
        let bill = mail(
            "m2",
            "Billing <billing@shop.example>",
            "Invoice 42",
            "Pay",
            100_000,
        );
        let mut trashed = mail(
            "m3",
            "Bob <bob@example.com>",
            "Old lunch",
            "Pizza again",
            200_000,
        );
        trashed.labels = vec!["TRASH".to_owned()];
        let mut work = mail(
            "m4",
            "Dan <dan@contoso.example>",
            "Lunch plans",
            "Sushi",
            300_000,
        );
        work.labels.push("Work stuff".to_owned());
        let mut junk =
            mail("m5", "Eve <eve@example.com>", "Lunch!", "Win", 400_000);
        junk.labels = vec!["SPAM".to_owned()];
        let mut receipt =
            mail("m6", "shop@example.com", "Receipt", "Thanks", 500_000);
        receipt.to = "Carol <carol@outlook.com>, frank@example.com".to_owned();
        receipt.labels = vec!["Receipts".to_owned(), "UNREAD".to_owned()];
        let world = World::new(vec![read, bill, trashed, work, junk]).await;
        world.microsoft.add_folder(&carol(), "Receipts", "inbox");
        world.microsoft.add_mail(&carol(), receipt);

        let at = |secs: i64| {
            Some(Timestamp::from_second(1_800_000_000 + secs).unwrap())
        };
        let words = |text: &str| MailQuery {
            text: Some(text.to_owned()),
            ..query()
        };
        let cases = [
            (query(), &["m6", "m4", "m2", "m1"][..]),
            (words("PIZZA"), &["m1"]),
            (
                MailQuery {
                    from: Some("bob".to_owned()),
                    ..query()
                },
                &["m1"],
            ),
            (
                MailQuery {
                    to: Some("frank".to_owned()),
                    ..query()
                },
                &["m6"],
            ),
            (
                MailQuery {
                    subject: Some("lunch plans".to_owned()),
                    ..query()
                },
                &["m4", "m1"],
            ),
            (
                MailQuery {
                    unread: Some(true),
                    ..query()
                },
                &["m6", "m4", "m2"],
            ),
            (
                MailQuery {
                    unread: Some(false),
                    ..query()
                },
                &["m1"],
            ),
            (
                MailQuery {
                    after: at(100_000),
                    before: at(300_000),
                    ..query()
                },
                &["m2"],
            ),
            // The same day as m1, a second after it.
            (
                MailQuery {
                    after: at(1),
                    ..words("lunch")
                },
                &["m4"],
            ),
            (
                MailQuery {
                    before: at(300_000),
                    ..words("lunch")
                },
                &["m1"],
            ),
            (
                MailQuery {
                    unread: Some(true),
                    ..words("lunch")
                },
                &["m4"],
            ),
            (
                MailQuery {
                    folder: Some("trash".to_owned()),
                    ..query()
                },
                &["m3"],
            ),
            (
                MailQuery {
                    folder: Some("Spam".to_owned()),
                    ..query()
                },
                &["m5"],
            ),
            (
                MailQuery {
                    folder: Some("work STUFF".to_owned()),
                    ..query()
                },
                &["m4"],
            ),
            (
                MailQuery {
                    folder: Some("receipts".to_owned()),
                    ..query()
                },
                &["m6"],
            ),
            (
                MailQuery {
                    folder: Some("inbox".to_owned()),
                    ..words("lunch")
                },
                &["m1"],
            ),
            (
                MailQuery {
                    limit: 1,
                    ..query()
                },
                &["m6"],
            ),
            // Operators the model wrote are only words to find.
            (words("pizza OR sushi"), &[]),
            (words("pizza in:trash"), &[]),
            (
                MailQuery {
                    from: Some("bob\" OR from:dan".to_owned()),
                    ..query()
                },
                &[],
            ),
        ];
        for (query, found) in cases {
            assert_eq!(world.search(query.clone()).await, found, "{query:?}");
        }

        // Words are a `$search`, and times alone a `$filter`.
        let calls = world.calls("GET messages");
        let search = |at: usize| calls[at].param("$search").map(str::to_owned);
        let filter = |at: usize| calls[at].param("$filter").map(str::to_owned);
        assert_eq!(search(1).as_deref(), Some("\"pizza\""));
        assert_eq!(filter(1), None);
        assert_eq!(
            search(8).as_deref(),
            Some("\"lunch received>=2027-01-14\"")
        );
        assert_eq!(
            filter(7).as_deref(),
            Some(
                "receivedDateTime ge 2027-01-16T11:46:40Z and \
                 receivedDateTime lt 2027-01-18T19:20:00Z"
            )
        );

        let none = MailQuery {
            folder: Some("Nope".to_owned()),
            ..query()
        };
        let why = world.outlook.search(&none).await.unwrap_err();
        let named = "No folder of carol@outlook.com's is named \"Nope\": name \
                     one of its folders, or inbox, sent, drafts, spam or trash";
        assert_eq!(why, ApiError::Refused(named.to_owned()));
    }

    /// A search reads Graph's pages until it has its limit, past those
    /// whose mails it leaves out.
    #[tokio::test]
    async fn a_search_pages_until_its_limit() {
        let notes = (0..150).map(|at| {
            mail(
                &format!("n{at:03}"),
                "bob@example.com",
                "Note",
                "A note",
                at,
            )
        });
        let world = World::new(notes.collect()).await;
        let found = world
            .search(MailQuery {
                limit: 120,
                ..query()
            })
            .await;
        assert_eq!(found.len(), 120);
        assert_eq!((found[0].as_str(), found[119].as_str()), ("n149", "n030"));
        let found = world
            .search(MailQuery {
                text: Some("note".to_owned()),
                limit: 120,
                ..query()
            })
            .await;
        assert_eq!(found.len(), 120);
        assert_eq!(world.calls("GET messages").len(), 1 + 2);

        // Newer junk fills the first page of a search without words.
        for at in 0..5 {
            let mut junk = mail(
                &format!("j{at}"),
                "eve@example.com",
                "Win",
                "",
                1_000 + at,
            );
            junk.labels = vec!["SPAM".to_owned()];
            world.microsoft.add_mail(&carol(), junk);
        }
        let found = world
            .search(MailQuery {
                limit: 3,
                ..query()
            })
            .await;
        assert_eq!(found, ["n149", "n148", "n147"]);
        assert_eq!(world.calls("GET messages").len(), 3 + 3);
    }

    /// A read gives the mail's HTML as text, as Graph gives a mail in HTML,
    /// and lists each attachment, which it never fetches.
    #[tokio::test]
    async fn a_read_gives_the_html_as_text() {
        let mut both =
            mail("m1", "Bob <bob@example.com>", "Both", "The text part", 0);
        both.html = Some("<p>The <b>HTML</b> part</p>".to_owned());
        both.thread = "c1".to_owned();
        both.cc = "zoe@example.com".to_owned();
        let plan =
            FakeAttachment::new("plan.pdf", "application/pdf", &[0; 52_100]);
        both.attachments.push(plan);
        let text = mail(
            "m2",
            "bob@example.com",
            "Text",
            "Line one\nLine <two> & three",
            0,
        );
        let world = World::new(vec![both, text]).await;

        let read = world.outlook.read("m1").await.unwrap();
        assert_eq!(read.text, "The HTML part");
        assert_eq!(read.summary.thread, "c1");
        assert_eq!(read.summary.from, "Bob <bob@example.com>");
        assert_eq!(read.summary.to, "ada@example.com");
        assert_eq!(read.cc, "zoe@example.com");
        assert_eq!(read.summary.snippet, "The HTML part");
        assert!(read.summary.unread);
        assert_eq!(
            read.summary.date.at,
            Timestamp::from_second(1_800_000_000).unwrap()
        );
        let plan = Attachment {
            name: "plan.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            size: 52_100,
        };
        assert_eq!(read.attachments, [plan]);
        let read = world.outlook.read("m2").await.unwrap();
        assert_eq!(read.text, "Line one\nLine <two> & three");
        assert!(world.calls("$value").is_empty());

        let unknown = world.outlook.read("nope").await.unwrap_err();
        let nothing = "Microsoft has nothing by that id".to_owned();
        assert_eq!(unknown, ApiError::Refused(nothing));
    }

    /// Each kind of attachment is fetched by its position in a read's
    /// list: a file, an image the body shows, and an attached mail,
    /// contact or event, typed by its content; a link to a file kept
    /// online isn't, nor one past the list or larger than asked.
    #[tokio::test]
    async fn each_kind_of_attachment_is_fetched_by_position() {
        let world = World::new(vec![FakeMail::invoice("m1")]).await;
        let logo = FakeAttachment::new("logo.png", "image/png", b"\x89PNG\r\n");
        let mail = b"From: Bob <bob@example.com>\r\nSubject: Fwd\r\n\r\nHi\r\n";
        let card = b"BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Bob\r\nEND:VCARD\r\n";
        let event = b"BEGIN:VCALENDAR\r\nMETHOD:PUBLISH\r\nEND:VCALENDAR\r\n";
        let attached = [
            OutlookAttachment::File {
                file: logo,
                inline: true,
            },
            OutlookAttachment::Item {
                name: "Fwd".to_owned(),
                content: mail.to_vec(),
            },
            OutlookAttachment::Item {
                name: "Bob".to_owned(),
                content: card.to_vec(),
            },
            OutlookAttachment::Item {
                name: "Lunch".to_owned(),
                content: event.to_vec(),
            },
            OutlookAttachment::Link {
                name: "Plan.docx".to_owned(),
                media_type: "application/msword".to_owned(),
            },
        ];
        for attachment in attached {
            world.microsoft.attach(&carol(), "m1", attachment);
        }

        let read = world.outlook.read("m1").await.unwrap();
        let listed = read.attachments.iter();
        let listed = listed.map(|a| (a.name.as_str(), a.media_type.as_str()));
        let outlook = "application/vnd.ms-outlook";
        let expected = [
            ("invoice-42.pdf", "application/pdf"),
            ("invoice-42.csv", "text/csv"),
            ("logo.png", "image/png"),
            ("Fwd", outlook),
            ("Bob", outlook),
            ("Lunch", outlook),
            ("Plan.docx", "application/msword"),
        ];
        assert_eq!(listed.collect::<Vec<_>>(), expected);

        let max = 1 << 20;
        let fetched = [
            (1, "application/pdf", INVOICE_PDF),
            (2, "text/csv", INVOICE_CSV),
            (3, "image/png", b"\x89PNG\r\n"),
            (4, "message/rfc822", mail),
            (5, "text/vcard", card),
            (6, "text/calendar", event),
        ];
        for (position, media_type, content) in fetched {
            let (attachment, data) =
                world.outlook.attachment("m1", position, max).await.unwrap();
            assert_eq!(attachment.media_type, media_type);
            assert_eq!(data, content);
        }
        let link = world.outlook.attachment("m1", 7, max).await.unwrap_err();
        let online = "Attachment 7 is a link to a file kept online, not a file \
                      in the mail, so it can't be saved";
        let online = AttachmentError::Api(ApiError::Refused(online.to_owned()));
        assert_eq!(link, online);

        let fetches = world.calls("$value").len();
        for position in [0, 8] {
            let none = world.outlook.attachment("m1", position, max).await;
            assert_eq!(none, Err(AttachmentError::NoSuch { count: 7 }));
        }
        let size = u64::try_from(INVOICE_PDF.len()).unwrap();
        let large = world.outlook.attachment("m1", 1, size - 1).await;
        assert_eq!(large, Err(AttachmentError::TooLarge { size }));
        assert_eq!(world.calls("$value").len(), fetches);
    }

    /// A reply is drafted with `createReply`, in the conversation of the
    /// mail it answers, then sent; a mail that answers none starts its own.
    /// What is sent is the mail as given, in text.
    #[tokio::test]
    async fn a_reply_stays_in_its_conversation() {
        let mut asked =
            mail("m1", "Bob <bob@example.com>", "Plans", "Lunch?", 0);
        asked.thread = "c1".to_owned();
        let world = World::new(vec![asked]).await;

        let reply = mailing("Bob <bob@example.com>", "Re: Plans", Some("m1"));
        let Wrote::Done(draft) = world.outlook.draft(&reply).await.unwrap()
        else {
            panic!()
        };
        let Wrote::Done(sent) = world.outlook.send(&reply).await.unwrap()
        else {
            panic!()
        };
        let drafts = world.microsoft.drafts(&carol());
        let [drafted] = &drafts[..] else { panic!() };
        let sent_ = world.microsoft.sent(&carol());
        let [sent_] = &sent_[..] else { panic!() };
        assert_eq!(
            (drafted.id.as_str(), sent_.id.as_str()),
            (draft.as_str(), sent.as_str())
        );
        for written in [drafted, sent_] {
            assert_eq!(written.conversation, "c1");
            assert_eq!(written.reply_to.as_deref(), Some("m1"));
            assert_eq!(written.to, ["Bob <bob@example.com>"]);
            assert_eq!(written.subject, "Re: Plans");
            let text = "Yes, at noon.\nCarol".to_owned();
            assert_eq!(written.body, OutlookBody::Text(text));
        }
        assert_eq!(sent_.from.as_deref(), Some("carol@outlook.com"));
        assert_eq!(
            sent_.folder,
            world.microsoft.folder_id(&carol(), "sentitems")
        );
        assert_eq!(world.calls("createReply").len(), 2);

        let new = mailing("dan@contoso.example", "Hi", None);
        let Wrote::Done(id) = world.outlook.send(&new).await.unwrap() else {
            panic!()
        };
        let sent = world.microsoft.message(&carol(), &id).unwrap();
        assert!(sent.conversation != "c1" && sent.reply_to.is_none());
        assert_eq!(sent.to, ["dan@contoso.example"]);
    }

    /// A file under 3 MB goes onto a draft in one request, and a larger one
    /// through an upload session, a piece at a time, a reply's as a new
    /// mail's.
    #[tokio::test]
    async fn files_go_onto_the_draft() {
        let mut asked =
            mail("m1", "Bob <bob@example.com>", "Plans", "Lunch?", 0);
        asked.thread = "c1".to_owned();
        let world = World::new(vec![asked]).await;
        let large = vec![0xa5; 7 << 19];
        let files = vec![
            NewAttachment::new("invoice-42.pdf", INVOICE_PDF.to_vec()),
            NewAttachment::new("scan.tiff", large.clone()),
        ];
        let reply = mailing("bob@example.com", "Re: Plans", Some("m1"))
            .with_attachments(files.clone());
        let new =
            mailing("dan@contoso.example", "Hi", None).with_attachments(files);

        let Wrote::Done(draft) = world.outlook.draft(&reply).await.unwrap()
        else {
            panic!()
        };
        let Wrote::Done(sent) = world.outlook.send(&new).await.unwrap() else {
            panic!()
        };
        for id in [draft, sent] {
            let written = world.microsoft.message(&carol(), &id).unwrap();
            let files = written.attachments.iter().map(|(_, file)| {
                let OutlookAttachment::File { file, inline } = file else {
                    panic!()
                };
                (&*file.name, &*file.media_type, &file.data[..], *inline)
            });
            let pdf = ("invoice-42.pdf", "application/pdf", INVOICE_PDF);
            let tiff = ("scan.tiff", "application/octet-stream", &large[..]);
            let expected = [pdf, tiff].map(|(n, t, d)| (n, t, d, false));
            assert_eq!(files.collect::<Vec<_>>(), expected);
        }
        assert_eq!(world.microsoft.sent(&carol()).len(), 1);
        assert_eq!(world.calls("createReply").len(), 1);
        assert_eq!(world.calls("createUploadSession").len(), 2);
        assert_eq!(world.calls("PUT uploads/").len(), 4);
    }

    /// A file that Graph refuses deletes its draft, so nothing is left, and
    /// nothing is sent.
    #[tokio::test]
    async fn a_refused_file_leaves_nothing() {
        let world = World::new(Vec::new()).await;
        let refuse = GraphFailure::Refuse {
            status: StatusCode::BAD_REQUEST,
            code: "ErrorAttachmentSizeShouldNotBeLessThanMinimumSize",
            message: "Attachment size must be greater than the minimum size.",
        };
        let why = "Microsoft refused: Attachment size must be greater than \
                   the minimum size.";
        let refused = Err(ApiError::Refused(why.to_owned()));
        let file = |size| NewAttachment::new("a.bin", vec![1; size]);

        let small = mailing("bob@example.com", "Hi", None)
            .with_attachments(vec![file(1)]);
        world.microsoft.fail_next("/attachments", refuse);
        assert_eq!(world.outlook.send(&small).await, refused);
        let large = mailing("bob@example.com", "Hi", None)
            .with_attachments(vec![file(3_000_000)]);
        world.microsoft.fail_next("createUploadSession", refuse);
        assert_eq!(world.outlook.draft(&large).await, refused);

        assert!(world.microsoft.drafts(&carol()).is_empty());
        assert!(world.microsoft.sent(&carol()).is_empty());
        assert_eq!(world.calls("DELETE messages/").len(), 2);
        assert!(world.calls("/send").is_empty());
    }

    /// A file that Graph refuses, whose draft's delete goes unanswered or
    /// is refused, fails saying that a draft of the mail may be left.
    #[tokio::test]
    async fn a_draft_whose_delete_fails_may_be_left() {
        let denied = GraphFailure::Refuse {
            status: StatusCode::FORBIDDEN,
            code: "ErrorAccessDenied",
            message: "Access is denied.",
        };
        for deleting in [GraphFailure::Failing, denied] {
            let world = World::new(Vec::new()).await;
            let refuse = GraphFailure::Refuse {
                status: StatusCode::BAD_REQUEST,
                code: "ErrorAttachmentSizeShouldNotBeLessThanMinimumSize",
                message: "Attachment size must be greater than the minimum \
                          size.",
            };
            world.microsoft.fail_next("/attachments", refuse);
            world.microsoft.fail_next("DELETE messages/", deleting);
            let file = NewAttachment::new("a.bin", vec![1]);
            let mail = mailing("bob@example.com", "Hi", None)
                .with_attachments(vec![file]);

            let why = "Microsoft refused: Attachment size must be greater \
                       than the minimum size, and a draft of the mail may be \
                       left in the drafts folder";
            let refused = Err(ApiError::Refused(why.to_owned()));
            assert_eq!(world.outlook.send(&mail).await, refused);
            assert_eq!(world.calls("DELETE messages/").len(), 1);
            assert!(world.calls("/send").is_empty());
        }
    }

    /// An upload's link goes only under Graph's base or Outlook's uploads:
    /// one at a look-alike host, with a userinfo, or at another scheme or
    /// port is refused before anything is sent. Every call goes to a proxy
    /// that takes no connection, so none can reach a real host.
    #[tokio::test]
    async fn an_upload_goes_only_under_its_bases() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let proxy = reqwest::Proxy::all(&proxy).unwrap();
        let http = reqwest::Client::builder().proxy(proxy).build().unwrap();
        let graph = FakeConnections::new("https://graph.microsoft.com");
        let outlook =
            Outlook::new(Arc::new(graph), connection(), http).unwrap();
        let upload = |link: &'static str| {
            outlook
                .api
                .upload(link, Outlook::UPLOADS, "bytes 0-0/1", b"x")
        };

        let elsewhere = "Microsoft linked to another host";
        for link in [
            "https://graph.microsoft.com.evil.test/x",
            "https://outlook.office.com.evil.test/x",
            "https://graph.microsoft.com@evil.test/x",
            "https://outlook.office.com@evil.test/x",
            "http://graph.microsoft.com/x",
            "http://outlook.office.com/x",
            "https://graph.microsoft.com:8443/x",
            "https://outlook.office.com:8443/x",
        ] {
            let refused = Err(ApiError::Refused(elsewhere.to_owned()));
            assert_eq!(upload(link).await, refused, "{link}");
        }
        // A link under either base goes, as far as the proxy.
        let unreached = "Couldn't reach Microsoft; try again later";
        for link in [
            "https://graph.microsoft.com/v1.0/upload",
            "https://outlook.office.com/api/v2.0/upload",
        ] {
            let tried = Err(ApiError::Later(unreached.to_owned()));
            assert_eq!(upload(link).await, tried, "{link}");
        }
    }

    /// A send that Graph refuses deletes its draft, so nothing is left; one
    /// whose draft's answer is lost sends nothing; one whose send's answer
    /// is lost may have been sent.
    #[tokio::test]
    async fn a_send_says_what_became_of_it() {
        let world = World::new(Vec::new()).await;
        let mail = mailing("bob@example.com", "Hi", None);
        let refuse = GraphFailure::Refuse {
            status: StatusCode::BAD_REQUEST,
            code: "ErrorInvalidRecipients",
            message: "At least one recipient is not valid.",
        };
        world.microsoft.fail_next("/send", refuse);
        let refused = world.outlook.send(&mail).await.unwrap_err();
        let why = "Microsoft refused: At least one recipient is not valid.";
        assert_eq!(refused, ApiError::Refused(why.to_owned()));
        assert!(world.microsoft.drafts(&carol()).is_empty());
        assert_eq!(world.calls("DELETE messages/").len(), 1);

        world
            .microsoft
            .fail_next("POST messages", GraphFailure::Failing);
        let lost = world.outlook.send(&mail).await.unwrap_err();
        let why = "Microsoft's answer to saving the mail before sending it \
                   was lost, so nothing was sent, but a draft of it may be \
                   left";
        assert_eq!(lost, ApiError::Later(why.to_owned()));
        assert_eq!(world.calls("/send").len(), 1);

        world.microsoft.fail_next("/send", GraphFailure::Failing);
        let unanswered = world.outlook.send(&mail).await.unwrap();
        assert_eq!(unanswered, Wrote::Unanswered);
        assert_eq!(world.microsoft.sent(&carol()).len(), 1);
    }

    /// A throttled call says when to try again, as Graph's `Retry-After`
    /// does; Graph's error codes say what is wrong with the account, and
    /// its message what else is; a refused token is refreshed once.
    #[tokio::test]
    async fn graphs_errors_say_why() {
        let hi = mail("m1", "bob@example.com", "Hi", "", 0);
        let world = World::new(vec![hi]).await;
        // A search of the inbox is one call, which the failure meets.
        let inbox = MailQuery {
            folder: Some("inbox".to_owned()),
            ..query()
        };
        let search = || async { world.outlook.search(&inbox).await };
        let fail = |failure| world.microsoft.fail_next("messages", failure);
        let throttle = GraphFailure::Throttle { retry_after: 7 };
        fail(throttle);
        let later = "Microsoft limits how often lexe.bot calls it; try again \
                     in 7 seconds";
        assert_eq!(search().await, Err(ApiError::Later(later.to_owned())));

        let refusals = [
            (
                StatusCode::NOT_FOUND,
                "MailboxNotEnabledForRESTAPI",
                "The mailbox is either inactive, soft-deleted, or is hosted \
                 on-premise.",
                "carol@outlook.com has no Outlook mail that lexe.bot can \
                 reach: Microsoft says its mailbox is inactive, deleted, or \
                 kept on its organisation's own servers",
            ),
            (
                StatusCode::BAD_REQUEST,
                "ErrorInvalidIdMalformed",
                "Id is malformed.",
                "Microsoft refused: Id is malformed.",
            ),
        ];
        for (status, code, message, why) in refusals {
            let refuse = GraphFailure::Refuse {
                status,
                code,
                message,
            };
            fail(refuse);
            assert_eq!(search().await, Err(ApiError::Refused(why.to_owned())));
        }

        world.microsoft.expire(&world.token);
        let token = world.microsoft.access_token(&carol());
        world.connections.then(&world.connection.id, token);
        assert_eq!(world.search(inbox.clone()).await, ["m1"]);
        assert_eq!(world.connections.invalidated(), [world.connection.id]);
    }

    /// A connection whose token can't send says so, and its draft is gone.
    #[tokio::test]
    async fn a_send_without_its_scope_says_so() {
        let world = World::granting(&["Mail.ReadWrite"], Vec::new()).await;
        let mail = mailing("bob@example.com", "Hi", None);
        let ungranted = world.outlook.send(&mail).await.unwrap_err();
        let why = "Microsoft says the connection to carol@outlook.com \
                   doesn't grant its mail: the user must connect \
                   carol@outlook.com's mail again, in Settings";
        assert_eq!(ungranted, ApiError::Refused(why.to_owned()));
        assert!(world.microsoft.drafts(&carol()).is_empty());
    }
}
