//! A reader of the messages that `connections::mime` writes, which fails a
//! test where one breaks what the writer promises: lines in ASCII, each
//! ending in CRLF, and each part of a multipart message between its
//! boundaries, the last closed.

use std::collections::BTreeMap;

use base64::{Engine, engine::general_purpose::STANDARD};

/// A message, or one of its parts.
#[derive(Clone, Debug)]
pub struct Parsed {
    /// Its headers, unfolded, in order.
    pub headers: Vec<(String, String)>,
    /// Its body, from base64 if so encoded; empty for a multipart.
    pub body: Vec<u8>,
    /// A multipart's parts.
    pub parts: Vec<Parsed>,
}

impl Parsed {
    /// `message`, parsed.
    pub fn new(message: &str) -> Self {
        assert!(message.is_ascii(), "Not ASCII: {message}");
        let unended = message.replace("\r\n", "");
        assert!(!unended.contains(['\r', '\n']), "A bare CR or LF");
        let (head, body) = message.split_once("\r\n\r\n").expect("A head");
        let mut headers = Vec::<(String, String)>::new();
        for line in head.split("\r\n") {
            match line.strip_prefix(' ') {
                Some(more) => {
                    let (_, value) = headers.last_mut().expect("A header");
                    value.push(' ');
                    value.push_str(more);
                }
                None => {
                    let (name, value) = line.split_once(": ").expect(line);
                    headers.push((name.to_owned(), value.to_owned()));
                }
            }
        }
        let mut parsed = Self {
            headers,
            body: Vec::new(),
            parts: Vec::new(),
        };

        if parsed.media_type().starts_with("multipart/") {
            let boundary = parsed.param("Content-Type", "boundary").unwrap();
            let delimiter = format!("\r\n--{boundary}");
            let body = format!("\r\n{body}");
            let close = format!("{delimiter}--\r\n");
            let parts = body.strip_suffix(&close).expect("A close at the end");
            let mut parts = parts.split(&delimiter);
            assert_eq!(parts.next(), Some(""), "A preamble");
            parsed.parts = parts
                .map(|part| part.strip_prefix("\r\n").expect("A line end"))
                .map(Self::new)
                .collect();
        } else if parsed.header("Content-Transfer-Encoding") == Some("base64") {
            for line in body.split("\r\n") {
                assert!(line.len() <= 76, "A long base64 line: {line}");
            }
            parsed.body = STANDARD.decode(body.replace("\r\n", "")).unwrap();
        } else {
            parsed.body = body.as_bytes().to_vec();
        }
        parsed
    }

    /// The value of header `name`, unfolded.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Its media type, lowercase, without parameters: `text/plain` if not
    /// given.
    pub fn media_type(&self) -> String {
        let value = self.header("Content-Type").unwrap_or("text/plain");
        let media_type = value.split(';').next().unwrap_or_default();
        media_type.trim().to_ascii_lowercase()
    }

    /// Parameter `name` of header `header`, quoted or not, or as RFC 2231
    /// encodes and continues one.
    pub fn param(&self, header: &str, name: &str) -> Option<String> {
        let value = self.header(header)?;
        let mut whole = None;
        let mut pieces = BTreeMap::<usize, (bool, String)>::new();
        for param in helpers::params(value).into_iter().skip(1) {
            let (attribute, value) = param.split_once('=').expect(&param);
            let attribute = attribute.trim().to_ascii_lowercase();
            let value = helpers::unquote(value.trim());
            let Some(rest) = attribute.strip_prefix(name) else {
                continue;
            };
            match rest {
                "" => whole = Some(value.into_bytes()),
                "*" => whole = Some(helpers::decode(&value, true)),
                rest => {
                    let Some(rest) = rest.strip_prefix('*') else {
                        continue;
                    };
                    let (index, encoded) = match rest.strip_suffix('*') {
                        Some(index) => (index, true),
                        None => (rest, false),
                    };
                    pieces.insert(index.parse().unwrap(), (encoded, value));
                }
            }
        }
        if pieces.is_empty() {
            return whole.map(|bytes| String::from_utf8(bytes).unwrap());
        }
        let indices = pieces.keys().copied().collect::<Vec<_>>();
        assert_eq!(indices, (0..pieces.len()).collect::<Vec<_>>());
        let bytes = pieces
            .into_iter()
            .flat_map(|(index, (encoded, value))| match encoded {
                true => helpers::decode(&value, index == 0),
                false => value.into_bytes(),
            })
            .collect();
        Some(String::from_utf8(bytes).unwrap())
    }

    /// The name its disposition gives its file.
    pub fn filename(&self) -> Option<String> {
        self.param("Content-Disposition", "filename")
    }

    /// Its text: the body of its `text/plain` part, or its own.
    pub fn text(&self) -> String {
        let text = match self.parts.as_slice() {
            [] => self,
            parts => parts
                .iter()
                .find(|part| part.media_type() == "text/plain")
                .expect("A text part"),
        };
        String::from_utf8(text.body.clone()).unwrap()
    }

    /// The parts it attaches, in order.
    pub fn attachments(&self) -> Vec<&Self> {
        let attached = |part: &&Self| {
            part.header("Content-Disposition")
                .is_some_and(|value| value.starts_with("attachment"))
        };
        self.parts.iter().filter(attached).collect()
    }
}

mod helpers {
    /// `value`'s pieces between the `;`s that aren't quoted.
    pub(super) fn params(value: &str) -> Vec<String> {
        let (mut params, mut param) = (Vec::new(), String::new());
        let (mut quoted, mut escaped) = (false, false);
        for c in value.chars() {
            match c {
                _ if escaped => escaped = false,
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                ';' if !quoted => {
                    params.push(std::mem::take(&mut param));
                    continue;
                }
                _ => (),
            }
            param.push(c);
        }
        params.push(param);
        params
    }

    /// `value` without its quotes and escapes, if quoted.
    pub(super) fn unquote(value: &str) -> String {
        let Some(quoted) = value.strip_prefix('"') else {
            return value.to_owned();
        };
        let quoted = quoted.strip_suffix('"').expect("A closing quote");
        let (mut unquoted, mut escaped) = (String::new(), false);
        for c in quoted.chars() {
            match c {
                '\\' if !escaped => escaped = true,
                c => {
                    unquoted.push(c);
                    escaped = false;
                }
            }
        }
        unquoted
    }

    /// An RFC 2231 encoded value's bytes: after its `utf-8''` if `first`.
    pub(super) fn decode(value: &str, first: bool) -> Vec<u8> {
        let value = match first {
            true => {
                let (charset, rest) = value.split_once('\'').unwrap();
                assert!(charset.eq_ignore_ascii_case("utf-8"), "{charset}");
                rest.split_once('\'').unwrap().1
            }
            false => value,
        };
        let (mut bytes, mut rest) = (Vec::new(), value.as_bytes());
        while let Some((&b, more)) = rest.split_first() {
            if b == b'%' {
                let hex = std::str::from_utf8(&more[..2]).unwrap();
                bytes.push(u8::from_str_radix(hex, 16).unwrap());
                rest = &more[2..];
            } else {
                bytes.push(b);
                rest = more;
            }
        }
        bytes
    }
}
