//! A mail as an RFC 5322 message, for a provider that takes one whole: its
//! headers in ASCII, with RFC 2047's encoded words for text that isn't, and
//! its text UTF-8, in base64.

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
    headers.extend([
        "MIME-Version: 1.0".to_owned(),
        "Content-Type: text/plain; charset=utf-8".to_owned(),
        "Content-Transfer-Encoding: base64".to_owned(),
    ]);

    // The text with CRLF line ends, in base64 lines.
    let text = mail.text().replace("\r\n", "\n").replace('\n', "\r\n");
    let encoded = STANDARD.encode(text);
    let lines = encoded.as_bytes().chunks(BASE64_LINE);
    let lines = lines.map(|line| String::from_utf8_lossy(line).into_owned());
    let body = lines.collect::<Vec<_>>().join("\r\n");
    format!("{}\r\n\r\n{body}\r\n", headers.join("\r\n"))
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
}
