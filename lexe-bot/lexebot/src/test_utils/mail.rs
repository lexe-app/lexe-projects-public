//! Mail that a test puts in a fake's mailbox, which each fake answers in
//! its own API's shapes.

use jiff::Timestamp;

/// [`FakeMail::invoice`]'s attachments: a PDF, with bytes that aren't text,
/// and a CSV.
pub const INVOICE_PDF: &[u8] = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n\
    1 0 obj << /Length 4 >> stream\n\x00\x01\xfe\xff\nendstream endobj\n\
    trailer << >>\n%%EOF\n";
pub const INVOICE_CSV: &[u8] =
    b"item,amount\r\nHosting,40.00\r\nSupport,2.00\r\n";

/// A mail in a mailbox.
#[derive(Clone, Debug)]
pub struct FakeMail {
    pub id: String,
    pub thread: String,
    /// When the mailbox took it.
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
    /// Its labels, as Gmail's: such as `INBOX`, `UNREAD`, `SPAM`, `TRASH`,
    /// or a folder's name, which a fake of Outlook files it under.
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

    /// Whether it has `label`, in any case.
    pub fn has_label(&self, label: &str) -> bool {
        self.labels.iter().any(|l| l.eq_ignore_ascii_case(label))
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
