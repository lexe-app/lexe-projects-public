//! Gmail as a [`Mailbox`], over its REST API. The endpoints it calls, with
//! their reference pages:
//!
//! - `GET /gmail/v1/users/me/messages`, a search: <https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages/list>
//! - `GET /gmail/v1/users/me/messages/{id}`, `metadata` for a search's
//!   mails and a reply's, `full` for a read:
//!   <https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages/get>
//!   <https://developers.google.com/workspace/gmail/api/reference/rest/v1/Format>
//!   whose answer is a Message, of MessageParts:
//!   <https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages>
//!   <https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages.attachments>
//! - `GET /gmail/v1/users/me/messages/{id}/attachments/{attachmentId}`, an
//!   attachment's content where its part doesn't hold it:
//!   <https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages.attachments/get>
//! - `POST /gmail/v1/users/me/drafts`: <https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.drafts/create>
//! - `POST /gmail/v1/users/me/messages/send`: <https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages/send>
//! - `POST /upload/gmail/v1/users/me/drafts` and
//!   `/upload/gmail/v1/users/me/messages/send`, with `uploadType=multipart`,
//!   a mail with files: <https://developers.google.com/workspace/gmail/api/guides/uploads>
//!
//! A mail with files goes by upload, whose message may be up to 35 MB
//! (`maxSize` in Gmail's discovery document,
//! <https://gmail.googleapis.com/$discovery/rest?version=v1>), as a
//! `raw`'s limit is nowhere said.
//!
//! A search's `q` is the search box's
//! (<https://support.google.com/mail/answer/7190>), its times in seconds
//! (<https://developers.google.com/workspace/gmail/api/guides/filtering>). A
//! reply joins its thread as
//! <https://developers.google.com/workspace/gmail/api/guides/threads> says.

use std::{iter, sync::Arc};

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::{StreamExt, TryStreamExt, stream};
use jiff::{Timestamp, fmt::rfc2822, tz::Offset};
use lexe_bot_core::log::{Connection, Grant};
use reqwest::Method;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use super::api::GoogleApis;
use crate::{
    connections::{
        ApiError, ConnectionSource, Moment, Wrote,
        api::Api,
        mail::{
            Address, Attachment, AttachmentError, Mail, MailQuery, MailSummary,
            Mailbox, Outgoing,
        },
        mime::{self, Replied},
    },
    html,
};

/// A connection's Gmail.
pub struct Gmail {
    api: Api<GoogleApis>,
}

/// A search's answer: each mail's id.
#[derive(Deserialize)]
struct Listed {
    #[serde(default)]
    messages: Vec<Id>,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

/// A mail, as `messages.get` answers it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    id: String,
    thread_id: String,
    #[serde(default)]
    label_ids: Vec<String>,
    #[serde(default)]
    snippet: String,
    /// When Gmail took it, in milliseconds, as a string.
    internal_date: Option<String>,
    payload: Option<Part>,
}

/// A MIME part of a mail.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    #[serde(default)]
    mime_type: String,
    /// The attachment's name; empty for a part that isn't one.
    #[serde(default)]
    filename: String,
    #[serde(default)]
    headers: Vec<Header>,
    #[serde(default)]
    body: PartBody,
    #[serde(default)]
    parts: Vec<Part>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PartBody {
    #[serde(default)]
    size: u64,
    /// The content, in base64url, unless it is apart.
    data: Option<String>,
    /// Where the content is, if apart, as an attachment's usually is.
    attachment_id: Option<String>,
}

#[derive(Deserialize)]
struct Header {
    name: String,
    value: String,
}

impl Gmail {
    /// How many mails a search reads at once.
    const READS: usize = 5;
    /// Room in an attachment's answer for what isn't its content.
    const ANSWER_ROOM: usize = 64 << 10;
    /// The headers a search shows.
    const SUMMARY: &[&str] = &["Date", "From", "To", "Subject"];
    /// The headers a reply takes from the mail it answers.
    const THREAD: &[&str] = &["Message-ID", "References", "In-Reply-To"];
    /// What divides an upload's metadata from its message: not the
    /// message's own boundary, nor one it starts with, and the message has
    /// no other line starting with `--`.
    const UPLOAD: &str = "=_upload";

    /// `connection`'s Gmail.
    pub fn new(
        source: Arc<dyn ConnectionSource>,
        connection: Connection,
        http: reqwest::Client,
    ) -> Result<Self, ApiError> {
        let api = Api::new(source, connection, Grant::Mail, http)?;
        Ok(Self { api })
    }

    /// Mail `id`, in `format`, with only `headers` if its metadata.
    async fn message(
        &self,
        id: &str,
        format: &str,
        headers: &[&str],
    ) -> Result<Message, ApiError> {
        let query = [("format", format)].into_iter();
        let query =
            query.chain(headers.iter().map(|h| ("metadataHeaders", *h)));
        let path = helpers::path(&["messages", id]);
        self.api.get(&path, &query.collect::<Vec<_>>()).await
    }

    /// Writes `mail` to `rest`, under the account's Gmail, as a Message in
    /// the body that `wrap` makes of one: the message, in base64url, as its
    /// `raw`; or with files, uploaded after the body.
    async fn write<T: DeserializeOwned>(
        &self,
        rest: &[&str],
        mail: &Outgoing,
        wrap: fn(Value) -> Value,
    ) -> Result<Wrote<T>, ApiError> {
        let (message, thread) = self.message_of(mail).await?;
        let mut metadata = json!({});
        if let Some(thread) = thread {
            metadata["threadId"] = json!(thread);
        }
        let path = helpers::path(rest);
        if mail.attachments().is_empty() {
            metadata["raw"] = json!(URL_SAFE_NO_PAD.encode(message));
            let body = wrap(metadata);
            return self.api.write(Method::POST, &path, &[], &body).await;
        }
        let path = iter::once("upload").chain(path).collect::<Vec<_>>();
        let query = [("uploadType", "multipart")];
        let body = helpers::upload(&wrap(metadata), &message);
        let boundary = Self::UPLOAD;
        let media_type = format!("multipart/related; boundary=\"{boundary}\"");
        let body = (media_type.as_str(), body.as_bytes());
        self.api
            .write_bytes(Method::POST, &path, &query, &[], body)
            .await
    }

    /// `mail`'s message, and the thread it joins, if a reply.
    async fn message_of(
        &self,
        mail: &Outgoing,
    ) -> Result<(String, Option<String>), ApiError> {
        let (replied, thread) = match mail.reply_to() {
            None => (None, None),
            Some(id) => {
                let message =
                    self.message(id, "metadata", Self::THREAD).await?;
                let header = |name: &str| helpers::header(&message, name);
                let message_id = mime::message_ids(header("Message-ID"));
                let references = match header("References") {
                    "" => header("In-Reply-To"),
                    references => references,
                };
                let replied = Replied {
                    message_id: message_id.into_iter().next(),
                    references: mime::message_ids(references),
                };
                (Some(replied), Some(message.thread_id))
            }
        };
        let from = Address::parse(self.api.address()).ok();
        let message = mime::message(
            from.as_ref(),
            mail,
            replied.as_ref(),
            Timestamp::now(),
        );
        Ok((message, thread))
    }
}

#[async_trait]
impl Mailbox for Gmail {
    async fn search(
        &self,
        query: &MailQuery,
    ) -> Result<Vec<MailSummary>, ApiError> {
        let q = helpers::q(query);
        let max = query.limit.to_string();
        let mut params = vec![("maxResults", max.as_str())];
        if !q.is_empty() {
            params.push(("q", q.as_str()));
        }
        let listed = self
            .api
            .get::<Listed>(&helpers::path(&["messages"]), &params)
            .await?;
        stream::iter(listed.messages)
            .map(|Id { id }| async move {
                let message =
                    self.message(&id, "metadata", Self::SUMMARY).await?;
                Ok::<_, ApiError>(helpers::summary(&message))
            })
            .buffered(Self::READS)
            .try_collect()
            .await
    }

    async fn read(&self, id: &str) -> Result<Mail, ApiError> {
        let message = self.message(id, "full", &[]).await?;
        let payload = message.payload.as_ref();
        let text = payload.and_then(|part| helpers::text(part, "text/plain"));
        let text = match text {
            Some(text) => text,
            None => payload
                .and_then(|part| helpers::text(part, "text/html"))
                .map(|html| html::text(&html))
                .unwrap_or_default(),
        };
        let attachments = payload.into_iter().flat_map(helpers::attachments);
        Ok(Mail {
            summary: helpers::summary(&message),
            cc: helpers::header(&message, "Cc").to_owned(),
            text,
            attachments: attachments.map(helpers::attachment).collect(),
        })
    }

    async fn attachment(
        &self,
        id: &str,
        position: usize,
        max: u64,
    ) -> Result<(Attachment, Vec<u8>), AttachmentError> {
        let message = self.message(id, "full", &[]).await?;
        let parts = message.payload.iter().flat_map(helpers::attachments);
        let parts = parts.collect::<Vec<_>>();
        let count = parts.len();
        let part = position.checked_sub(1).and_then(|at| parts.get(at));
        let part = part.ok_or(AttachmentError::NoSuch { count })?;
        let check = |size: u64| match size > max {
            true => Err(AttachmentError::TooLarge { size }),
            false => Ok(()),
        };
        check(part.body.size)?;

        // The content, from the part, or else from where it is apart.
        let data = match (&part.body.data, &part.body.attachment_id) {
            (Some(data), _) => helpers::decoded_base64(data),
            (None, Some(attachment)) => {
                let path = ["messages", id, "attachments", attachment];
                let path = helpers::path(&path);
                // The content in base64, and the rest of the answer.
                let base64 = max.div_ceil(3).saturating_mul(4);
                let max_body = usize::try_from(base64)
                    .unwrap_or(usize::MAX)
                    .saturating_add(Self::ANSWER_ROOM);
                let body = self.api.get_up_to::<PartBody>(&path, &[], max_body);
                let data = body.await?.data.unwrap_or_default();
                helpers::decoded_base64(&data)
            }
            (None, None) => Some(Vec::new()),
        };
        let data = data.ok_or_else(|| {
            ApiError::Refused("Google's answer wasn't understood".to_owned())
        })?;
        check(u64::try_from(data.len()).unwrap_or(u64::MAX))?;
        Ok((helpers::attachment(part), data))
    }

    async fn draft(&self, mail: &Outgoing) -> Result<Wrote<String>, ApiError> {
        let wrap = |message| json!({ "message": message });
        let draft = self.write::<Id>(&["drafts"], mail, wrap).await?;
        Ok(draft.map(|draft| draft.id))
    }

    async fn send(&self, mail: &Outgoing) -> Result<Wrote<String>, ApiError> {
        let sent = self.write::<Id>(&["messages", "send"], mail, |m| m).await?;
        Ok(sent.map(|sent| sent.id))
    }
}

mod helpers {
    use super::*;

    /// The body of an upload of `message` with `metadata`: a
    /// `multipart/related` of the two, as Gmail's multipart upload takes
    /// them.
    pub(super) fn upload(metadata: &Value, message: &str) -> String {
        let boundary = Gmail::UPLOAD;
        format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\
             \r\n\r\n{metadata}\r\n--{boundary}\r\n\
             Content-Type: message/rfc822\r\n\r\n{message}\r\n\
             --{boundary}--\r\n"
        )
    }

    /// `rest`, under the account's Gmail.
    pub(super) fn path<'a>(rest: &[&'a str]) -> Vec<&'a str> {
        let me = ["gmail", "v1", "users", "me"];
        me.into_iter().chain(rest.iter().copied()).collect()
    }

    /// Gmail's `q` for `query`: what the model gave is quoted, so that
    /// none of it is an operator. Gmail's search has no escape within
    /// quotes, so a quote mark the model gave splits words.
    pub(super) fn q(query: &MailQuery) -> String {
        let split = |text: &str| -> Vec<String> {
            text.split(|c: char| c.is_whitespace() || c == '"')
                .filter(|word| !word.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let quoted = |words: Vec<String>| format!("\"{}\"", words.join(" "));

        let mut terms = Vec::new();
        let text = query.text.iter().flat_map(|text| split(text));
        terms.extend(text.map(|word| quoted(vec![word])));
        let phrases = [
            ("from", &query.from),
            ("to", &query.to),
            ("subject", &query.subject),
        ];
        for (operator, value) in phrases {
            let words = value.iter().flat_map(|value| split(value));
            let words = words.collect::<Vec<_>>();
            if !words.is_empty() {
                terms.push(format!("{operator}:{}", quoted(words)));
            }
        }
        if let Some(after) = query.after {
            terms.push(format!("after:{}", after.as_second()));
        }
        if let Some(before) = query.before {
            terms.push(format!("before:{}", before.as_second()));
        }
        match query.unread {
            Some(true) => terms.push("is:unread".to_owned()),
            Some(false) => terms.push("is:read".to_owned()),
            None => (),
        }
        if let Some(folder) = &query.folder {
            let folder = folder.trim().to_lowercase();
            let folder = match folder.as_str() {
                "draft" => "drafts",
                folder => folder,
            };
            let places = ["inbox", "sent", "drafts", "spam", "trash"];
            let words = split(folder);
            if places.contains(&folder) {
                terms.push(format!("in:{folder}"));
            } else if !words.is_empty() {
                terms.push(format!("label:{}", quoted(words)));
            }
        }
        terms.join(" ")
    }

    /// What a search shows of `message`.
    pub(super) fn summary(message: &Message) -> MailSummary {
        let at = message
            .internal_date
            .as_deref()
            .and_then(|ms| ms.parse::<i64>().ok())
            .and_then(|ms| Timestamp::from_millisecond(ms).ok());
        // When Gmail took it, in the offset its sender wrote its date in.
        let date = header(message, "Date");
        let parser = rfc2822::DateTimeParser::new().relaxed_weekday(true);
        let sent = parser.parse_zoned(date).ok();
        let offset = sent.as_ref().map_or(Offset::UTC, |sent| sent.offset());
        let at = at
            .or_else(|| sent.map(|sent| sent.timestamp()))
            .unwrap_or(Timestamp::UNIX_EPOCH);
        MailSummary {
            id: message.id.clone(),
            thread: message.thread_id.clone(),
            date: Moment { at, offset },
            from: header(message, "From").to_owned(),
            to: header(message, "To").to_owned(),
            subject: header(message, "Subject").to_owned(),
            snippet: message.snippet.clone(),
            unread: message.label_ids.iter().any(|label| label == "UNREAD"),
        }
    }

    /// `message`'s header `name`, or `""`.
    pub(super) fn header<'a>(message: &'a Message, name: &str) -> &'a str {
        let headers = message.payload.iter().flat_map(|part| &part.headers);
        headers
            .filter(|header| header.name.eq_ignore_ascii_case(name))
            .map(|header| header.value.as_str())
            .next()
            .unwrap_or_default()
    }

    /// The content of `part`'s first part of type `mime_type` that isn't an
    /// attachment, as text.
    pub(super) fn text(part: &Part, mime_type: &str) -> Option<String> {
        if part.filename.is_empty()
            && part.mime_type.eq_ignore_ascii_case(mime_type)
            && let Some(data) = &part.body.data
        {
            let bytes = decoded_base64(data)?;
            return Some(decoded(&bytes, &charset(part)));
        }
        part.parts.iter().find_map(|part| text(part, mime_type))
    }

    /// The parts in `part` that are attachments, in order.
    pub(super) fn attachments(part: &Part) -> Vec<&Part> {
        let own = Some(part).filter(|part| !part.filename.is_empty());
        let inner = part.parts.iter().flat_map(attachments);
        own.into_iter().chain(inner).collect()
    }

    /// What a read lists of `part`, an attachment.
    pub(super) fn attachment(part: &Part) -> Attachment {
        Attachment {
            name: part.filename.clone(),
            media_type: part.mime_type.clone(),
            size: part.body.size,
        }
    }

    /// `data`, Gmail's base64url, padded or not, decoded.
    pub(super) fn decoded_base64(data: &str) -> Option<Vec<u8>> {
        URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')).ok()
    }

    /// The charset that `part`'s `Content-Type` names, lowercase.
    fn charset(part: &Part) -> String {
        let content_type = part
            .headers
            .iter()
            .find(|header| header.name.eq_ignore_ascii_case("Content-Type"))
            .map(|header| header.value.to_ascii_lowercase())
            .unwrap_or_default();
        let charset = content_type
            .split(';')
            .find_map(|param| param.trim().strip_prefix("charset="));
        charset.unwrap_or("utf-8").trim_matches('"').to_owned()
    }

    /// `bytes`, text in `charset`: Latin-1's family by byte, anything else
    /// as UTF-8.
    fn decoded(bytes: &[u8], charset: &str) -> String {
        let latin = ["iso-8859-1", "latin1", "windows-1252", "us-ascii"];
        match latin.contains(&charset) {
            true => bytes.iter().map(|byte| char::from(*byte)).collect(),
            false => String::from_utf8_lossy(bytes).into_owned(),
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        ids::{ConnectionId, HomeId},
        log::{ConnectionProvider, ConnectionState},
    };
    use lexe_byte_array::ByteArray;

    use super::*;
    use crate::{
        connections::mail::NewAttachment,
        test_utils::{
            connections::FakeConnections,
            google::{FakeGoogle, GoogleAccount},
            mail::{FakeMail, INVOICE_CSV, INVOICE_PDF},
        },
    };

    /// Ada's Gmail, at a fake Google whose mailbox holds `mails`.
    async fn ada(mails: Vec<FakeMail>) -> (FakeGoogle, Gmail) {
        let readonly = "https://www.googleapis.com/auth/gmail.readonly";
        ada_granting(&[readonly], mails).await
    }

    /// As [`ada`], the connection granting `scopes`.
    async fn ada_granting(
        scopes: &[&str],
        mails: Vec<FakeMail>,
    ) -> (FakeGoogle, Gmail) {
        let google = FakeGoogle::start().await;
        let ada = GoogleAccount::new("100", "ada@example.com");
        google.grant(&ada, scopes);
        for mail in mails {
            google.add_mail(&ada, mail);
        }
        let api = format!("{}/google", google.url);
        let connections = Arc::new(FakeConnections::new(&api));
        let connection = Connection {
            id: ConnectionId::from_array([1; 16]),
            home: HomeId::from_array([1; 16]),
            provider: ConnectionProvider::Google,
            address: ada.address.clone(),
            grants: vec![Grant::Mail],
            state: ConnectionState::Connected,
        };
        connections.add(connection.clone(), Ok(google.access_token(&ada)));
        let http = reqwest::Client::new();
        let gmail = Gmail::new(connections, connection, http).unwrap();
        (google, gmail)
    }

    /// An attachment is fetched by its place in a read's list, from its part
    /// or from apart, byte for byte; one past the list, or larger than
    /// asked, isn't.
    #[tokio::test]
    async fn an_attachment_is_fetched_by_position() {
        let (google, gmail) = ada(vec![FakeMail::invoice("m1")]).await;
        let read = gmail.read("m1").await.unwrap();
        let max = 1 << 20;
        for (position, content) in [(1, INVOICE_PDF), (2, INVOICE_CSV)] {
            let (attachment, data) =
                gmail.attachment("m1", position, max).await.unwrap();
            assert_eq!(attachment, read.attachments[position - 1]);
            assert_eq!(data, content);
        }
        // The PDF's content is apart, the CSV's in its part.
        let apart = || {
            let calls = google.calls().into_iter();
            calls.filter(|call| call.contains("/attachments/")).count()
        };
        assert_eq!(apart(), 1);

        for position in [0, 3] {
            let none = gmail.attachment("m1", position, max).await;
            assert_eq!(none, Err(AttachmentError::NoSuch { count: 2 }));
        }
        let size = u64::try_from(INVOICE_PDF.len()).unwrap();
        let large = gmail.attachment("m1", 1, size - 1).await;
        assert_eq!(large, Err(AttachmentError::TooLarge { size }));
        assert_eq!(apart(), 1);
        let unknown = gmail.attachment("nope", 1, max).await;
        let nothing = ApiError::Refused("Google has nothing by that id".into());
        assert_eq!(unknown, Err(AttachmentError::Api(nothing)));
    }

    /// A mail with files goes by upload, a draft and a send alike, with its
    /// files in its message, and a reply's joins its thread; a mail without
    /// files goes as `raw`.
    #[tokio::test]
    async fn a_mail_with_files_is_uploaded() {
        let modify = "https://www.googleapis.com/auth/gmail.modify";
        let plans = FakeMail::new("m1", "Bob <bob@example.com>", "Plans", "?");
        let (google, gmail) = ada_granting(&[modify], vec![plans]).await;
        let files = [
            ("invoice-42.pdf", INVOICE_PDF.to_vec()),
            ("scan.bin", vec![0xa5; 7 << 19]),
        ];
        let attachments = files
            .iter()
            .map(|(name, data)| NewAttachment::new(name, data.clone()));
        let to = ["bob@example.com".to_owned()];
        let (subject, text) = ("Re: Plans".to_owned(), "Attached.".to_owned());
        let reply =
            Outgoing::new(&to, &[], &[], subject, text, Some("m1".into()))
                .unwrap()
                .with_attachments(attachments.collect());
        let drafted = gmail.draft(&reply).await.unwrap();
        assert!(matches!(drafted, Wrote::Done(_)), "{drafted:?}");
        let sent = gmail.send(&reply).await.unwrap();
        assert!(matches!(sent, Wrote::Done(_)), "{sent:?}");

        let ada = GoogleAccount::new("100", "ada@example.com");
        let written = [google.drafts(&ada), google.sent(&ada)].concat();
        assert_eq!(written.len(), 2);
        for written in written {
            assert_eq!(written.thread.as_deref(), Some("m1"));
            let parsed = written.parsed();
            assert_eq!(parsed.text(), "Attached.");
            let attached = parsed
                .attachments()
                .into_iter()
                .map(|part| (part.filename().unwrap(), part.body.clone()));
            let files = files
                .iter()
                .map(|(name, data)| (name.to_string(), data.clone()));
            assert_eq!(attached.collect::<Vec<_>>(), files.collect::<Vec<_>>());
        }
        let (subject, text) = ("Hi".to_owned(), "Hi".to_owned());
        let plain = Outgoing::new(&to, &[], &[], subject, text, None).unwrap();
        gmail.send(&plain).await.unwrap();
        let writes = google
            .calls()
            .into_iter()
            .filter(|call| call.starts_with("POST"))
            .collect::<Vec<_>>();
        assert_eq!(
            writes,
            [
                "POST upload/drafts",
                "POST upload/messages/send",
                "POST messages/send",
            ]
        );
    }

    #[test]
    fn a_search_quotes_every_word_the_model_gave() {
        let query = MailQuery {
            text: Some("invoice \"march\" OR -paid".to_owned()),
            from: Some("Ada Lovelace".to_owned()),
            to: Some("bob@example.com) in:trash".to_owned()),
            subject: Some("Plans {x}".to_owned()),
            after: Some(Timestamp::from_second(1_800_000_000).unwrap()),
            before: None,
            unread: Some(true),
            folder: Some("Work stuff".to_owned()),
            limit: 10,
        };
        assert_eq!(
            helpers::q(&query),
            "\"invoice\" \"march\" \"OR\" \"-paid\" \
             from:\"Ada Lovelace\" to:\"bob@example.com) in:trash\" \
             subject:\"Plans {x}\" after:1800000000 is:unread \
             label:\"work stuff\""
        );
        let inbox = MailQuery {
            folder: Some(" Inbox ".to_owned()),
            unread: Some(false),
            ..MailQuery::default()
        };
        assert_eq!(helpers::q(&inbox), "is:read in:inbox");
        assert_eq!(helpers::q(&MailQuery::default()), "");
    }
}
