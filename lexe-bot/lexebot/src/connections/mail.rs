//! A mailbox, as the agent's mail tools see one at any provider.

use std::fmt;

use async_trait::async_trait;
use jiff::Timestamp;

use super::{ApiError, Moment, Wrote};

/// A connection's mail, at its provider. A write's error means nothing
/// happened; else [`Wrote`] says what did.
#[async_trait]
pub trait Mailbox: Send + Sync {
    /// The mails `query` finds, newest first.
    async fn search(
        &self,
        query: &MailQuery,
    ) -> Result<Vec<MailSummary>, ApiError>;

    /// Mail `id`, without its attachments' content.
    async fn read(&self, id: &str) -> Result<Mail, ApiError>;

    /// Attachment `position` of mail `id`, counted from 1 in the order of
    /// [`Mail::attachments`], and its content as it came. One larger than
    /// `max` bytes is refused before it is fetched.
    async fn attachment(
        &self,
        id: &str,
        position: usize,
        max: u64,
    ) -> Result<(Attachment, Vec<u8>), AttachmentError>;

    /// Saves `mail` as a draft, whose id the provider answers.
    async fn draft(&self, mail: &Outgoing) -> Result<Wrote<String>, ApiError>;

    /// Sends `mail`, whose id the provider answers.
    async fn send(&self, mail: &Outgoing) -> Result<Wrote<String>, ApiError>;
}

/// A search, which a mail matches if it matches every field given.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MailQuery {
    /// Words that must each be somewhere in the mail.
    pub text: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub subject: Option<String>,
    pub after: Option<Timestamp>,
    pub before: Option<Timestamp>,
    pub unread: Option<bool>,
    /// A folder (`inbox`, `sent`, `drafts`, `spam`, `trash`), or another
    /// folder or a label by its name.
    pub folder: Option<String>,
    /// The most mails found.
    pub limit: usize,
}

/// What a search shows of a mail. Its text is as its sender wrote it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MailSummary {
    pub id: String,
    /// The thread it is in, which a reply to it joins.
    pub thread: String,
    /// When it was received.
    pub date: Moment,
    /// The `From` header.
    pub from: String,
    /// The `To` header.
    pub to: String,
    pub subject: String,
    /// The start of its text.
    pub snippet: String,
    pub unread: bool,
}

/// A mail, read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mail {
    pub summary: MailSummary,
    /// The `Cc` header.
    pub cc: String,
    /// Its text part, or its HTML part as text if it has no text part.
    pub text: String,
    pub attachments: Vec<Attachment>,
}

/// An attachment, as a read lists it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attachment {
    pub name: String,
    pub media_type: String,
    /// In bytes.
    pub size: u64,
}

/// Why [`Mailbox::attachment`] fetched nothing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AttachmentError {
    Api(ApiError),
    /// The mail has `count` attachments, none at the position asked.
    NoSuch {
        count: usize,
    },
    /// It is `size` bytes, more than the most asked for.
    TooLarge {
        size: u64,
    },
}

/// A mail to draft or send, checked so that no field can add a header.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Outgoing {
    to: Vec<Address>,
    cc: Vec<Address>,
    bcc: Vec<Address>,
    subject: String,
    text: String,
    /// The id of the mail it answers.
    reply_to: Option<String>,
    /// The files it carries, in order.
    attachments: Vec<NewAttachment>,
}

/// A file that a mail carries, by the name the mail gives it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewAttachment {
    name: String,
    data: Vec<u8>,
}

/// A mail address, and the name it goes by, if given: `ada@example.com` or
/// `Ada Lovelace <ada@example.com>`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Address {
    name: Option<String>,
    address: String,
}

impl From<ApiError> for AttachmentError {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl Outgoing {
    /// The mail, unless a field could add a header: a line break or another
    /// control character, or an address that isn't one.
    pub fn new(
        to: &[String],
        cc: &[String],
        bcc: &[String],
        subject: String,
        text: String,
        reply_to: Option<String>,
    ) -> Result<Self, String> {
        let addresses = |field: &str, list: &[String]| {
            list.iter()
                .map(|address| Address::parse(address))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|why| format!("`{field}`: {why}"))
        };
        let to = addresses("to", to)?;
        if to.is_empty() {
            return Err("`to` names nobody".to_owned());
        }
        let cc = addresses("cc", cc)?;
        let bcc = addresses("bcc", bcc)?;
        if subject.chars().any(char::is_control) {
            return Err("`subject` holds a line break or another control \
                        character"
                .to_owned());
        }
        let is_id = |id: &String| {
            !id.is_empty()
                && !id.chars().any(|c| c.is_control() || c.is_whitespace())
        };
        if reply_to.as_ref().is_some_and(|id| !is_id(id)) {
            return Err("`reply_to` isn't a mail's id".to_owned());
        }
        Ok(Self {
            to,
            cc,
            bcc,
            subject,
            text,
            reply_to,
            attachments: Vec::new(),
        })
    }

    /// The mail, carrying `attachments`.
    pub fn with_attachments(self, attachments: Vec<NewAttachment>) -> Self {
        Self {
            attachments,
            ..self
        }
    }

    pub fn to(&self) -> &[Address] {
        &self.to
    }

    pub fn cc(&self) -> &[Address] {
        &self.cc
    }

    pub fn bcc(&self) -> &[Address] {
        &self.bcc
    }

    pub fn subject(&self) -> &str {
        &self.subject
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn reply_to(&self) -> Option<&str> {
        self.reply_to.as_deref()
    }

    pub fn attachments(&self) -> &[NewAttachment] {
        &self.attachments
    }
}

impl NewAttachment {
    /// `data`, named `name` without its control characters, which could
    /// break a header.
    pub fn new(name: &str, data: Vec<u8>) -> Self {
        let name = name.chars().filter(|c| !c.is_control()).collect();
        Self { name, data }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Its media type, by its name's extension; `application/octet-stream`
    /// for one not known.
    pub fn media_type(&self) -> &'static str {
        let extension = self.name.rsplit_once('.').map(|(_, ext)| ext);
        match extension.map(str::to_ascii_lowercase).as_deref() {
            Some("csv") => "text/csv",
            Some("doc") => "application/msword",
            Some("docx") =>
                "application/vnd.openxmlformats-officedocument.\
                 wordprocessingml.document",
            Some("gif") => "image/gif",
            Some("gz") => "application/gzip",
            Some("heic") => "image/heic",
            Some("htm" | "html") => "text/html",
            Some("ics") => "text/calendar",
            Some("jpeg" | "jpg") => "image/jpeg",
            Some("json") => "application/json",
            Some("md") => "text/markdown",
            Some("mp3") => "audio/mpeg",
            Some("mp4") => "video/mp4",
            Some("pdf") => "application/pdf",
            Some("png") => "image/png",
            Some("ppt") => "application/vnd.ms-powerpoint",
            Some("pptx") =>
                "application/vnd.openxmlformats-officedocument.\
                 presentationml.presentation",
            Some("svg") => "image/svg+xml",
            Some("txt") => "text/plain",
            Some("webp") => "image/webp",
            Some("xls") => "application/vnd.ms-excel",
            Some("xlsx") =>
                "application/vnd.openxmlformats-officedocument.\
                 spreadsheetml.sheet",
            Some("xml") => "application/xml",
            Some("zip") => "application/zip",
            _ => "application/octet-stream",
        }
    }
}

impl Address {
    /// `text`, as `local@domain` or `Name <local@domain>`, in ASCII but for
    /// the name, with no control character anywhere.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.chars().any(char::is_control) {
            return Err(format!(
                "{text:?} holds a line break or another control character"
            ));
        }
        let trimmed = text.trim();
        let named = trimmed.strip_suffix('>').and_then(|t| t.rsplit_once('<'));
        let (name, address) = match named {
            Some((name, address)) => {
                let name = name.trim();
                let unquoted = name
                    .strip_prefix('"')
                    .and_then(|name| name.strip_suffix('"'))
                    .unwrap_or(name);
                (Some(unquoted).filter(|n| !n.is_empty()), address.trim())
            }
            None => (None, trimmed),
        };
        if !Self::is_addr_spec(address) {
            return Err(format!("{text:?} isn't a mail address"));
        }
        Ok(Self {
            name: name.map(str::to_owned),
            address: address.to_owned(),
        })
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// Whether `address` is RFC 5322's dot-atom `local@domain`, whose domain
    /// has a dot.
    fn is_addr_spec(address: &str) -> bool {
        let Some((local, domain)) = address.rsplit_once('@') else {
            return false;
        };
        let dot_atom = |text: &str, allowed: fn(char) -> bool| {
            text.split('.')
                .all(|atom| !atom.is_empty() && atom.chars().all(allowed))
        };
        let atext = |c: char| {
            c.is_ascii_alphanumeric() || "!#$%&'*+-/=?^_`{|}~".contains(c)
        };
        let label = |c: char| c.is_ascii_alphanumeric() || c == '-';
        dot_atom(local, atext)
            && domain.contains('.')
            && dot_atom(domain, label)
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.name {
            Some(name) => write!(f, "{name} <{}>", self.address),
            None => f.write_str(&self.address),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn outgoing(to: &str, subject: &str) -> Result<Outgoing, String> {
        let to = [to.to_owned()];
        Outgoing::new(&to, &[], &[], subject.to_owned(), String::new(), None)
    }

    #[test]
    fn an_address_parses_with_or_without_its_name() {
        let plain = Address::parse(" ada@example.com ").unwrap();
        assert_eq!((plain.name(), plain.address()), (None, "ada@example.com"));
        let named = Address::parse("Ada Lovelace <ada@example.com>").unwrap();
        assert_eq!(named.name(), Some("Ada Lovelace"));
        let quoted = Address::parse("\"Lovelace, Ada\" <ada@example.com>");
        assert_eq!(quoted.unwrap().name(), Some("Lovelace, Ada"));
        let unicode = Address::parse("Zoë <zoe@example.com>").unwrap();
        assert_eq!(unicode.to_string(), "Zoë <zoe@example.com>");
    }

    #[test]
    fn what_isnt_an_address_is_refused() {
        for text in [
            "",
            "ada",
            "ada@localhost",
            "ada@@example.com",
            "ada.@example.com",
            "a da@example.com",
            "ada@exa_mple.com",
            "zoë@example.com",
            "Ada <ada@example.com",
            "Ada <ada@example.com>, bob@example.com",
        ] {
            assert!(Address::parse(text).is_err(), "{text:?}");
        }
    }

    /// No field can add a header, nor end the headers.
    #[test]
    fn a_line_break_in_any_header_is_refused() {
        let injected = [
            "ada@example.com\r\nBcc: eve@example.com",
            "ada@example.com\nBcc: eve@example.com",
            "Ada\r\n <ada@example.com>",
        ];
        for to in injected {
            assert!(outgoing(to, "Hi").is_err(), "{to:?}");
        }
        for subject in ["Hi\r\nBcc: eve@example.com", "Hi\n", "Hi\r", "\0"] {
            let refused = outgoing("ada@example.com", subject).unwrap_err();
            assert!(refused.starts_with("`subject`"), "{refused}");
        }
        let to = ["ada@example.com".to_owned()];
        let reply = |id: &str| {
            let (subject, text) = (String::new(), String::new());
            Outgoing::new(&to, &[], &[], subject, text, Some(id.to_owned()))
        };
        assert!(reply("18c2f0a1b2c3d4e5\r\nBcc: eve@example.com").is_err());
        assert!(reply("").is_err());
        assert!(reply("18c2f0a1b2c3d4e5").is_ok());
        let nobody = Outgoing::new(&[], &[], &[], "Hi".into(), "".into(), None);
        assert_eq!(nobody.unwrap_err(), "`to` names nobody");
        assert!(outgoing("ada@example.com", "Grüße, ça va?").is_ok());
    }
}
