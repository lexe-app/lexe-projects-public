//! A mail as an RFC 5322 message, for a provider that takes one whole: its
//! headers in ASCII, with RFC 2047's encoded words for text that isn't, and
//! its text UTF-8, in base64. A mail with files is RFC 2046's
//! `multipart/mixed`: its text, then each file, in base64, named as RFC 2183
//! has it, by RFC 2231's parameters where the name isn't short ASCII.

use std::iter;

use base64::{Engine, engine::general_purpose::STANDARD};
use jiff::{Timestamp, fmt::rfc2822};

use super::mail::{Address, Outgoing};

/// The mail a reply answers, as the reply's headers name it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Replied {
    /// Its `Message-ID`.
    pub message_id: Option<String>,
    /// The ids its thread had before it, oldest first.
    pub references: Vec<String>,
}

/// The longest an encoded word may be.
const MAX_WORD: usize = 75;
/// The most bytes an encoded word holds: base64 takes 4 characters for 3,
/// and `=?utf-8?b?` and `?=` take 12 of the word's.
const MAX_WORD_BYTES: usize = (MAX_WORD - 12) / 4 * 3;
/// How long a line of the base64 text is, as RFC 2045 has it.
const BASE64_LINE: usize = 76;
/// The longest a parameter's value, or a piece of an encoded one, is on its
/// line, which then stays within RFC 5322's 78 characters.
const MAX_PARAMETER: usize = 50;
/// What divides a multipart mail's parts. Each part's body is base64, which
/// has no `_`, and each line of its headers starts with a letter or, folded,
/// a space, so no line of a part starts with `--=_`.
const BOUNDARY: &str = "=_mixed";

/// `mail`, from `from`, written at `date`, answering `replied` if a reply.
pub fn message(
    from: Option<&Address>,
    mail: &Outgoing,
    replied: Option<&Replied>,
    date: Timestamp,
) -> String {
    let mut headers = Vec::new();
    let printer = rfc2822::DateTimePrinter::new();
    if let Ok(date) = printer.timestamp_to_string(&date) {
        headers.push(format!("Date: {date}"));
    }
    if let Some(from) = from {
        headers.push(helpers::addresses("From", std::slice::from_ref(from)));
    }
    headers.push(helpers::addresses("To", mail.to()));
    if !mail.cc().is_empty() {
        headers.push(helpers::addresses("Cc", mail.cc()));
    }
    if !mail.bcc().is_empty() {
        headers.push(helpers::addresses("Bcc", mail.bcc()));
    }
    let subject = helpers::unstructured(mail.subject());
    headers.push(format!("Subject: {subject}"));
    if let Some(replied) = replied {
        if let Some(id) = &replied.message_id {
            headers.push(format!("In-Reply-To: {id}"));
        }
        let references = replied.references.iter().chain(&replied.message_id);
        let references = references.map(String::as_str).collect::<Vec<_>>();
        if !references.is_empty() {
            headers.push(format!("References: {}", references.join("\r\n ")));
        }
    }
    headers.push("MIME-Version: 1.0".to_owned());
    let head = headers.join("\r\n");

    // The text with CRLF line ends: the whole body, or the first part.
    let text = mail.text().replace("\r\n", "\n").replace('\n', "\r\n");
    let text =
        helpers::part("text/plain; charset=utf-8", None, text.as_bytes());
    if mail.attachments().is_empty() {
        return format!("{head}\r\n{text}\r\n");
    }
    let files = mail.attachments().iter().map(|file| {
        let (name, media_type) = (file.name(), file.media_type());
        let name_param = helpers::parameter("name", name);
        let filename_param = helpers::parameter("filename", name);
        let content_type = format!("{media_type}{name_param}");
        let disposition = format!("attachment{filename_param}");
        helpers::part(&content_type, Some(&disposition), file.data())
    });
    let body = iter::once(text)
        .chain(files)
        .map(|part| format!("--{BOUNDARY}\r\n{part}\r\n"))
        .collect::<String>();
    format!(
        "{head}\r\nContent-Type: multipart/mixed; boundary=\"{BOUNDARY}\"\
         \r\n\r\n{body}--{BOUNDARY}--\r\n"
    )
}

/// The ids in `value`, a header's, each `<...>`: what a reply's
/// `In-Reply-To` and `References` may take from the mail it answers.
pub fn message_ids(value: &str) -> Vec<String> {
    value
        .split_whitespace()
        .filter(|id| {
            id.len() > 2
                && id.starts_with('<')
                && id.ends_with('>')
                && id[1..id.len() - 1]
                    .chars()
                    .all(|c| c.is_ascii_graphic() && c != '<' && c != '>')
        })
        .map(str::to_owned)
        .collect()
}

mod helpers {
    use super::*;

    /// A part of type `media_type` and disposition `disposition`, if any,
    /// whose body is `data` in base64 lines.
    pub(super) fn part(
        media_type: &str,
        disposition: Option<&str>,
        data: &[u8],
    ) -> String {
        let encoded = STANDARD.encode(data);
        let lines = encoded.as_bytes().chunks(BASE64_LINE);
        let lines = lines.map(|line| String::from_utf8_lossy(line));
        let body = lines.collect::<Vec<_>>().join("\r\n");
        let disposition = disposition.map(|disposition| {
            format!("Content-Disposition: {disposition}\r\n")
        });
        let disposition = disposition.unwrap_or_default();
        format!(
            "Content-Type: {media_type}\r\n{disposition}\
             Content-Transfer-Encoding: base64\r\n\r\n{body}"
        )
    }

    /// `;` and parameter `attribute` of `value`, on lines of its own: quoted
    /// if `value` is short printable ASCII, else as RFC 2231 has it, in
    /// UTF-8, percent-encoded, and continued over numbered lines if long.
    pub(super) fn parameter(attribute: &str, value: &str) -> String {
        let printable = |b: u8| b.is_ascii_graphic() || b == b' ';
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        if escaped.len() <= MAX_PARAMETER && value.bytes().all(printable) {
            return format!(";\r\n {attribute}=\"{escaped}\"");
        }

        // RFC 2231's `attribute-char`: a token's, but for `*`, `'` and `%`.
        let plain = |b: u8| {
            b.is_ascii_graphic() && !b"*'%()<>@,;:\\\"/[]?=".contains(&b)
        };
        let mut pieces = vec![String::new()];
        for b in value.bytes() {
            let encoded = match plain(b) {
                true => char::from(b).to_string(),
                false => format!("%{b:02X}"),
            };
            let piece = pieces.last_mut().expect("Has one");
            match piece.len() + encoded.len() > MAX_PARAMETER {
                true => pieces.push(encoded),
                false => piece.push_str(&encoded),
            }
        }
        if let [piece] = pieces.as_slice() {
            return format!(";\r\n {attribute}*=utf-8''{piece}");
        }
        let pieces = pieces.iter().enumerate().map(|(i, piece)| match i {
            0 => format!(";\r\n {attribute}*0*=utf-8''{piece}"),
            i => format!(";\r\n {attribute}*{i}*={piece}"),
        });
        pieces.collect()
    }

    /// Header `name` of `list`, an address on each line.
    pub(super) fn addresses(name: &str, list: &[Address]) -> String {
        let list = list.iter().map(|address| {
            let addr = address.address();
            match address.name() {
                None => addr.to_owned(),
                Some(name) => format!("{} <{addr}>", phrase(name)),
            }
        });
        format!("{name}: {}", list.collect::<Vec<_>>().join(",\r\n "))
    }

    /// `name` as a display name: quoted, or encoded if it isn't ASCII.
    fn phrase(name: &str) -> String {
        if !name.is_ascii() {
            return encoded_words(name);
        }
        let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }

    /// `text` as an unstructured header's value: as it is if it is short ASCII,
    /// else encoded.
    pub(super) fn unstructured(text: &str) -> String {
        match text.is_ascii() && text.len() <= MAX_WORD {
            true => text.to_owned(),
            false => encoded_words(text),
        }
    }

    /// `text` as encoded words, each on its own line, split between characters.
    fn encoded_words(text: &str) -> String {
        let mut words = Vec::new();
        let mut start = 0;
        for (at, c) in text.char_indices() {
            if at + c.len_utf8() - start > MAX_WORD_BYTES {
                words.push(&text[start..at]);
                start = at;
            }
        }
        words.push(&text[start..]);
        let words = words
            .into_iter()
            .map(|word| format!("=?utf-8?b?{}?=", STANDARD.encode(word)));
        words.collect::<Vec<_>>().join("\r\n ")
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{connections::mail::NewAttachment, test_utils::mime::Parsed};

    fn mail(to: &[&str], subject: &str, text: &str) -> Outgoing {
        let to = to.iter().map(|to| to.to_string()).collect::<Vec<_>>();
        let (subject, text) = (subject.to_owned(), text.to_owned());
        Outgoing::new(&to, &[], &[], subject, text, None).unwrap()
    }

    /// The message's headers, unfolded, and its text, decoded.
    fn read(message: &str) -> (Vec<String>, String) {
        let (head, body) = message.split_once("\r\n\r\n").unwrap();
        let headers = head.replace("\r\n ", " ");
        let headers = headers.split("\r\n").map(str::to_owned).collect();
        let body = STANDARD.decode(body.replace("\r\n", "")).unwrap();
        (headers, String::from_utf8(body).unwrap())
    }

    fn decoded(value: &str) -> String {
        value
            .split(' ')
            .map(|word| {
                let b64 = word.strip_prefix("=?utf-8?b?").unwrap();
                let b64 = b64.strip_suffix("?=").unwrap();
                String::from_utf8(STANDARD.decode(b64).unwrap()).unwrap()
            })
            .collect()
    }

    #[test]
    fn a_mail_is_written_in_ascii_lines() {
        let ada = Address::parse("Ada <ada@example.com>").unwrap();
        let to = ["Zoë Ünal <zoe@example.com>", "bob@example.com"];
        let subject =
            "Grüße aus Zürich, und noch viel mehr Text, damit es lang wird";
        let text = "Hallo Zoë,\nbis bald.\n";
        let at = Timestamp::from_second(1_800_000_000).unwrap();
        let message = message(Some(&ada), &mail(&to, subject, text), None, at);

        assert!(message.is_ascii());
        let words = message.split_whitespace().filter(|w| w.starts_with("=?"));
        assert!(words.clone().count() > 2);
        for word in words {
            assert!(word.len() <= MAX_WORD, "{word}");
        }
        let (headers, body) = read(&message);
        assert!(headers[0].starts_with("Date: "));
        assert_eq!(headers[1], "From: \"Ada\" <ada@example.com>");
        let to = headers[2].strip_prefix("To: ").unwrap();
        let (zoe, bob) = to.split_once(", ").unwrap();
        let (name, address) = zoe.split_once(" <").unwrap();
        assert_eq!(
            (decoded(name).as_str(), address),
            ("Zoë Ünal", "zoe@example.com>")
        );
        assert_eq!(bob, "bob@example.com");
        let subject_value = headers[3].strip_prefix("Subject: ").unwrap();
        assert_eq!(decoded(subject_value), subject);
        assert_eq!(body, "Hallo Zoë,\r\nbis bald.\r\n");
    }

    #[test]
    fn a_reply_names_the_mail_it_answers() {
        let replied = Replied {
            message_id: Some("<c@example.com>".to_owned()),
            references: message_ids("<a@example.com> junk <b@example.com>"),
        };
        let mail = mail(&["ada@example.com"], "Re: Plans", "Yes");
        let at = Timestamp::UNIX_EPOCH;
        let (headers, _) = read(&message(None, &mail, Some(&replied), at));
        assert!(headers.contains(&"In-Reply-To: <c@example.com>".to_owned()));
        let references =
            "References: <a@example.com> <b@example.com> <c@example.com>";
        assert!(headers.contains(&references.to_owned()));
        assert!(headers.contains(&"Subject: Re: Plans".to_owned()));
    }

    /// What a reply takes from the mail it answers can't add a header.
    #[test]
    fn only_ids_are_taken_from_the_mail_answered() {
        let ids = message_ids("<a@x> <b@x>\r\nBcc: eve@x <c\r\n@x> <> <d@x");
        assert_eq!(ids, ["<a@x>", "<b@x>"]);
    }

    /// `mail`, carrying `files`, as written and as read back; each of its
    /// lines fits in 78 characters.
    fn with_files(text: &str, files: &[(&str, &[u8])]) -> (String, Parsed) {
        let files = files
            .iter()
            .map(|(name, data)| NewAttachment::new(name, data.to_vec()));
        let mail = mail(&["ada@example.com"], "Files", text)
            .with_attachments(files.collect());
        let message = message(None, &mail, None, Timestamp::UNIX_EPOCH);
        for line in message.split("\r\n") {
            assert!(line.len() <= 78, "{line}");
        }
        let parsed = Parsed::new(&message);
        (message, parsed)
    }

    /// A mail with files is its text, then each file, named, typed by its
    /// name and in base64, whatever its bytes.
    #[test]
    fn a_mail_carries_its_files_as_parts() {
        let pdf = b"%PDF-1.4\n\x00\x01\xfe\xff\n%%EOF\n".repeat(20);
        let files = [
            ("statement.pdf", pdf.as_slice()),
            ("totals.CSV", b"a,b\r\n1,2\r\n".as_slice()),
            ("notes", b"plain".as_slice()),
        ];
        let (_, parsed) = with_files("See attached.\n", &files);

        assert_eq!(parsed.media_type(), "multipart/mixed");
        assert_eq!(parsed.parts[0].media_type(), "text/plain");
        assert_eq!(parsed.text(), "See attached.\r\n");
        let attached = parsed.attachments().into_iter().map(|part| {
            let name = part.filename().unwrap();
            assert_eq!(part.param("Content-Type", "name"), Some(name.clone()));
            (name, part.media_type(), part.body.clone())
        });
        let types = ["application/pdf", "text/csv", "application/octet-stream"];
        let files =
            files.iter().zip(types).map(|((name, data), media_type)| {
                (name.to_string(), media_type.to_owned(), data.to_vec())
            });
        assert_eq!(attached.collect::<Vec<_>>(), files.collect::<Vec<_>>());
    }

    /// A name that isn't short ASCII is RFC 2231's UTF-8, percent-encoded,
    /// continued over numbered lines when long.
    #[test]
    fn a_name_beyond_short_ascii_is_encoded() {
        let long = "Übersicht der Rechnungen für Zoë, Oktober bis \
                    Dezember 2026 (endgültig).pdf";
        let short = "Zoë.txt";
        let ascii = "a report whose name is long enough to need continuing.txt";
        let files = [long, short, ascii].map(|name| (name, b"1".as_slice()));
        let (message, parsed) = with_files("", &files);

        let names = parsed
            .attachments()
            .into_iter()
            .map(|part| part.filename())
            .collect::<Vec<_>>();
        let expected = [long, short, ascii].map(|name| Some(name.to_owned()));
        assert_eq!(names, expected);
        assert!(message.contains("\r\n filename*=utf-8''Zo%C3%AB.txt\r\n"));
        assert!(message.contains("\r\n filename*0*=utf-8''%C3%9Cbersicht"));
        assert!(message.contains("\r\n filename*1*="));
        assert!(message.contains("\r\n filename*0*=utf-8''a%20report"));
    }

    /// A name's quotes are escaped, and its line breaks dropped, so it can't
    /// end its header, nor add one.
    #[test]
    fn a_name_cant_add_a_header() {
        let name = "say \"hi\" \\o/\r\nBcc: eve@example.com\n.txt";
        let (message, parsed) = with_files("", &[(name, b"hi".as_slice())]);

        let [part] = parsed.attachments().try_into().unwrap();
        let kept = "say \"hi\" \\o/Bcc: eve@example.com.txt";
        assert_eq!(part.filename().as_deref(), Some(kept));
        assert_eq!(part.media_type(), "text/plain");
        let quoted = r#" filename="say \"hi\" \\o/Bcc: eve@example.com.txt""#;
        assert!(message.contains(&format!("\r\n{quoted}\r\n")), "{message}");
        let lines = message.split("\r\n");
        assert!(!lines.into_iter().any(|line| line.starts_with("Bcc")));
    }

    /// No text or file, nor a file's name, can hold a line that divides the
    /// parts.
    #[test]
    fn nothing_in_a_part_divides_the_parts() {
        let divider = format!("--{BOUNDARY}\r\n--{BOUNDARY}--\r\n");
        let name = format!("--{BOUNDARY}--");
        let files = [(name.as_str(), divider.as_bytes())];
        let (message, parsed) = with_files(&divider, &files);

        let delimiter = format!("--{BOUNDARY}");
        let lines = message.split("\r\n");
        let delimiters = lines.filter(|line| line.starts_with(&delimiter));
        let close = format!("--{BOUNDARY}--");
        let expected = [&delimiter, &delimiter, &close].map(String::as_str);
        assert_eq!(delimiters.collect::<Vec<_>>(), expected);
        assert_eq!(parsed.text(), divider);
        let [part] = parsed.attachments().try_into().unwrap();
        assert_eq!(part.filename(), Some(name));
        assert_eq!(part.body, divider.as_bytes());
    }

    /// An empty file is a part with an empty body.
    #[test]
    fn an_empty_file_is_attached() {
        let empty = [("empty.txt", b"".as_slice())];
        let (_, parsed) = with_files("Nothing in it.", &empty);

        let [part] = parsed.attachments().try_into().unwrap();
        assert_eq!(part.filename().as_deref(), Some("empty.txt"));
        assert!(part.body.is_empty());
        assert_eq!(parsed.text(), "Nothing in it.");
    }
}
