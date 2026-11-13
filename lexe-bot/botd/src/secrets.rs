//! What `botd` holds in confidence, and the one function that takes it out
//! of all that leaves `botd`: every node a turn stores, every piece of one
//! it streams, and every request to the model.
//!
//! The agent's tools act as `botd`'s user, so on a machine they can read
//! what `botd` keeps there. Taking its secrets out of what the tools return
//! stops an ungated tool, an accident or a naive injection from carrying
//! them into the log or to the provider. It doesn't stop a command, run
//! with approval, that encodes what it reads; only keeping the agent's
//! processes out of the state directory would.

use std::{borrow::Cow, ops::Range, sync::RwLock};

use lexe_bot_agent::provider::{Message, Request};
use lexe_bot_core::log::{Part, Payload};
use serde_json::Value;

/// The secrets, in lowercase.
pub struct Secrets(RwLock<Vec<String>>);

/// Text that streams in pieces, scrubbed as it goes.
#[derive(Default)]
pub struct Streamed {
    /// What came, scrubbed, that a secret may yet complete.
    held: String,
}

impl Secrets {
    /// What each secret becomes.
    pub const MARKER: &str = "[secret]";
    /// The shortest value taken as a secret, so that no short common text
    /// is ever taken for one.
    const MIN_LEN: usize = 16;

    pub fn new(values: impl IntoIterator<Item = String>) -> Self {
        let secrets = Self(RwLock::new(Vec::new()));
        for value in values {
            secrets.add(&value);
        }
        secrets
    }

    /// Adds `value`, as when a device pairs.
    pub fn add(&self, value: &str) {
        if value.len() >= Self::MIN_LEN {
            let mut values = self.0.write().unwrap();
            values.push(value.to_ascii_lowercase());
        }
    }

    /// `text` with each secret in it, in any case, replaced by
    /// [`Self::MARKER`].
    pub fn scrub<'a>(&self, text: &'a str) -> Cow<'a, str> {
        // ASCII lowercasing keeps every byte's place.
        let lower = text.to_ascii_lowercase();
        let values = self.0.read().unwrap();
        let mut found = values
            .iter()
            .flat_map(|value| {
                let found = lower.match_indices(value.as_str());
                found.map(|(at, value)| at..at + value.len())
            })
            .collect::<Vec<Range<usize>>>();
        if found.is_empty() {
            return Cow::Borrowed(text);
        }
        found.sort_by_key(|range| range.start);
        let mut scrubbed = String::with_capacity(text.len());
        let mut done = 0;
        for range in found {
            if range.start >= done {
                scrubbed.push_str(&text[done..range.start]);
                scrubbed.push_str(Self::MARKER);
            }
            done = done.max(range.end);
        }
        scrubbed.push_str(&text[done..]);
        Cow::Owned(scrubbed)
    }

    /// Scrubs every text of `payload`.
    pub fn scrub_payload(&self, payload: &mut Payload) {
        match payload {
            Payload::User { text, .. } | Payload::Summary { text } =>
                self.scrub_in(text),
            Payload::Assistant {
                text, reasoning, ..
            } => {
                self.scrub_in(text);
                if let Some(reasoning) = reasoning {
                    self.scrub_in(reasoning);
                }
            }
            Payload::ToolCall { input, .. } => self.scrub_in(input),
            Payload::ToolResult { output, .. } =>
                for part in output {
                    if let Part::Text { text } = part {
                        self.scrub_in(text);
                    }
                },
            Payload::Effect { what, detail } => {
                self.scrub_in(what);
                self.scrub_value(detail);
            }
            Payload::Approval { .. } | Payload::Unknown => (),
        }
    }

    /// Scrubs every text of `request`'s messages.
    pub fn scrub_request(&self, request: &mut Request) {
        for message in &mut request.messages {
            match message {
                Message::System { text }
                | Message::User { text }
                | Message::Tool { text, .. } => self.scrub_in(text),
                Message::Assistant { text, calls } => {
                    self.scrub_in(text);
                    for call in calls {
                        self.scrub_in(&mut call.arguments);
                    }
                }
            }
        }
    }

    /// Scrubs `text` in place.
    pub fn scrub_in(&self, text: &mut String) {
        if let Cow::Owned(scrubbed) = self.scrub(text) {
            *text = scrubbed;
        }
    }

    fn scrub_value(&self, value: &mut Value) {
        match value {
            Value::String(text) => self.scrub_in(text),
            Value::Array(values) =>
                values.iter_mut().for_each(|value| self.scrub_value(value)),
            Value::Object(values) => values
                .values_mut()
                .for_each(|value| self.scrub_value(value)),
            _ => (),
        }
    }

    /// The longest secret's length.
    fn longest(&self) -> usize {
        let values = self.0.read().unwrap();
        values.iter().map(String::len).max().unwrap_or(0)
    }
}

impl Streamed {
    /// Takes `text`, the next piece, and returns what may go out of all that
    /// came: everything scrubbed, but for the tail that a secret may yet
    /// complete, which the next piece or [`Self::finish`] sends.
    pub fn push(&mut self, secrets: &Secrets, text: &str) -> String {
        self.held.push_str(text);
        let scrubbed = secrets.scrub(&self.held).into_owned();
        let keep = secrets.longest().saturating_sub(1);
        let mut cut = scrubbed.len().saturating_sub(keep);
        while !scrubbed.is_char_boundary(cut) {
            cut -= 1;
        }
        self.held = scrubbed[cut..].to_owned();
        scrubbed[..cut].to_owned()
    }

    /// What is held back, scrubbed, as the text ends.
    pub fn finish(self, secrets: &Secrets) -> String {
        secrets.scrub(&self.held).into_owned()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn secrets() -> Secrets {
        let a = "ab".repeat(32);
        let provider = "sk-Provider-Key-1234".to_owned();
        Secrets::new([a, provider, "short".to_owned()])
    }

    /// Each secret goes, in any case and wherever it is, and nothing else.
    #[test]
    fn secrets_are_scrubbed() {
        let secrets = secrets();
        let a = "ab".repeat(32);
        let text = format!("A={a}\nkey: SK-PROVIDER-KEY-1234, short");
        let expected = "A=[secret]\nkey: [secret], short";
        assert_eq!(secrets.scrub(&text), expected);
        let plain = "nothing here";
        assert!(matches!(secrets.scrub(plain), Cow::Borrowed(_)));

        // In a stored node's output and arguments.
        let mut result = Payload::ToolResult {
            call: "c1".to_owned(),
            output: vec![Part::Text {
                text: format!("{a}\n"),
            }],
            is_error: false,
        };
        secrets.scrub_payload(&mut result);
        let Payload::ToolResult { output, .. } = result else {
            unreachable!()
        };
        let text = "[secret]\n".to_owned();
        assert_eq!(output, [Part::Text { text }]);
        let mut call = Payload::ToolCall {
            call: "c1".to_owned(),
            name: "write".to_owned(),
            input: format!("{{\"data\": \"{a}\"}}"),
            gate: None,
        };
        secrets.scrub_payload(&mut call);
        assert!(matches!(
            call,
            Payload::ToolCall { input, .. } if input == "{\"data\": \"[secret]\"}"
        ));
    }

    /// A streamed secret goes too, even split across pieces, and the rest of
    /// the text all goes out, some of it held back until the end.
    #[test]
    fn streamed_secrets_are_scrubbed() {
        let secrets = secrets();
        let a = "ab".repeat(32);
        let text = format!("The secret is {a}, done.");
        for split in [3, 20, 30, 50, 70] {
            let mut streamed = Streamed::default();
            let (first, second) = text.split_at(split);
            let mut sent = streamed.push(&secrets, first);
            assert!(!sent.contains("abab"), "{sent}");
            sent.push_str(&streamed.push(&secrets, second));
            sent.push_str(&streamed.finish(&secrets));
            assert_eq!(sent, "The secret is [secret], done.");
        }
    }
}
