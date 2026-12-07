//! What `lexebot` holds in confidence, and the one function that takes it out
//! of all that leaves `lexebot`: every node a turn stores, every piece of one
//! it streams, and every request to the model.
//!
//! The agent's tools act as `lexebot`'s user, so on a machine they can read
//! what `lexebot` keeps there. Taking its secrets out of what the tools return
//! stops an ungated tool, an accident or a naive injection from carrying
//! them into the log or to the provider. It doesn't stop a command, run
//! with approval, that encodes what it reads; only keeping the agent's
//! processes out of the state directory would.

use std::{borrow::Cow, ops::Range, sync::RwLock};

use lexe_bot_agent::provider::{Message, Request};
use lexe_bot_core::{
    log::{Part, Payload},
    secret,
};
use serde_json::Value;

/// The secrets, in lowercase.
pub struct Secrets(RwLock<Vec<String>>);

/// Text that streams in pieces, scrubbed as it goes.
#[derive(Default)]
pub struct Streamed {
    /// What came and isn't sent, as a secret may yet complete it.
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

    /// Whether a panic poisoned its lock.
    pub(crate) fn is_poisoned(&self) -> bool {
        self.0.is_poisoned()
    }

    /// Adds `value`, as when a device pairs.
    pub fn add(&self, value: &str) {
        if value.len() >= Self::MIN_LEN {
            self.push(value);
        }
    }

    /// Adds `value`, a secret that the user keeps on the home (SPEC section
    /// 14), which is scrubbed though shorter than [`Self::MIN_LEN`], as the
    /// user chose it: from [`secret::MIN_VALUE_CHARS`] characters.
    pub fn add_user(&self, value: &str) {
        if value.chars().count() >= secret::MIN_VALUE_CHARS {
            self.push(value);
        }
    }

    /// Adds `value`, unless it has it, as when the vault is read again.
    fn push(&self, value: &str) {
        let value = value.to_ascii_lowercase();
        let mut values = self.0.write().unwrap();
        if !values.contains(&value) {
            values.push(value);
        }
    }

    /// `text` with each secret in it, in any case, replaced by
    /// [`Self::MARKER`].
    pub fn scrub<'a>(&self, text: &'a str) -> Cow<'a, str> {
        // ASCII lowercasing keeps every byte's place.
        let lower = text.to_ascii_lowercase();
        let found = Self::found(&self.0.read().unwrap(), &lower);
        if found.is_empty() {
            return Cow::Borrowed(text);
        }
        let mut scrubbed = String::with_capacity(text.len());
        let mut done = 0;
        for range in found {
            scrubbed.push_str(&text[done..range.start]);
            scrubbed.push_str(Self::MARKER);
            done = range.end;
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
                | Message::User { text, .. }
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

    /// How much of `text`, a stream so far, scrubs the same whatever comes
    /// next: all but its longest tail that, in any case, begins a secret
    /// without being all of it. A secret found that this tail starts
    /// inside is held too, as what comes next may join it to another.
    fn settled(&self, text: &str) -> usize {
        let lower = text.to_ascii_lowercase();
        let values = self.0.read().unwrap();
        let begun = values
            .iter()
            .filter_map(|value| {
                let first = lower.len().saturating_sub(value.len() - 1);
                (first..lower.len()).find(|&at| {
                    value.as_bytes().starts_with(&lower.as_bytes()[at..])
                })
            })
            .min()
            .unwrap_or(lower.len());
        Self::found(&values, &lower)
            .into_iter()
            .find(|found| found.contains(&begun))
            .map_or(begun, |found| found.start)
    }

    /// Where `values` are in `lower`, a lowercased text, in order, those
    /// that overlap as one.
    fn found(values: &[String], lower: &str) -> Vec<Range<usize>> {
        let mut each = values
            .iter()
            .flat_map(|value| {
                let found = lower.match_indices(value.as_str());
                found.map(|(at, value)| at..at + value.len())
            })
            .collect::<Vec<_>>();
        each.sort_by_key(|range| range.start);
        let mut found = Vec::<Range<usize>>::new();
        for range in each {
            match found.last_mut() {
                Some(last) if range.start < last.end =>
                    last.end = last.end.max(range.end),
                _ => found.push(range),
            }
        }
        found
    }
}

impl Streamed {
    /// Takes `text`, the next piece, and returns what may go out of all that
    /// came: everything scrubbed, but for the tail that a secret may yet
    /// complete, which the next piece or [`Self::finish`] sends.
    pub fn push(&mut self, secrets: &Secrets, text: &str) -> String {
        self.held.push_str(text);
        let settled = secrets.settled(&self.held);
        let sent = secrets.scrub(&self.held[..settled]).into_owned();
        self.held.drain(..settled);
        sent
    }

    /// What is held back, scrubbed, as the text ends.
    pub fn finish(self, secrets: &Secrets) -> String {
        secrets.scrub(&self.held).into_owned()
    }
}

#[cfg(test)]
mod test {
    use proptest::{prelude::*, sample::Index};

    use super::*;

    fn secrets() -> Secrets {
        let a = "ab".repeat(32);
        let provider = "sk-Provider-Key-1234".to_owned();
        Secrets::new([a, provider, "short".to_owned()])
    }

    /// A secret of the user's is scrubbed from 8 characters, where the
    /// home's own are from 16.
    #[test]
    fn a_users_secret_is_scrubbed_from_8_characters() {
        let secrets = secrets();
        secrets.add("pass1234");
        secrets.add_user("1234567");
        assert_eq!(secrets.scrub("pass1234, 1234567"), "pass1234, 1234567");
        secrets.add_user("pass1234");
        assert_eq!(secrets.scrub("PASS1234, 1234567"), "[secret], 1234567");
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
            reason: None,
        };
        secrets.scrub_payload(&mut call);
        assert!(matches!(
            call,
            Payload::ToolCall { input, .. } if input == "{\"data\": \"[secret]\"}"
        ));
    }

    /// Text that begins no secret streams as it comes.
    #[test]
    fn plain_text_streams_at_once() {
        let secrets = secrets();
        let mut streamed = Streamed::default();
        for piece in ["Hello", ", world", "! All done."] {
            assert_eq!(streamed.push(&secrets, piece), piece);
        }
        assert_eq!(streamed.finish(&secrets), "");
    }

    /// A tail that begins a secret is held until the text says whether it
    /// is one, and sent at the end if the text ends first.
    #[test]
    fn a_secrets_start_is_held_until_the_end() {
        let secrets = secrets();
        let mut streamed = Streamed::default();
        assert_eq!(streamed.push(&secrets, "key: SK-prov"), "key: ");
        assert_eq!(streamed.push(&secrets, "ider-Key"), "");
        assert_eq!(streamed.finish(&secrets), "SK-provider-Key");
    }

    /// Secrets that overlap: one begins another, and each repeats itself.
    fn overlapping() -> Vec<String> {
        let abc = "abc".repeat(6);
        let longer = format!("{abc}xyz");
        vec![abc, longer, "xyz".repeat(6)]
    }

    proptest! {
        /// However a text comes in pieces, what goes out is the whole text
        /// scrubbed, with none of a secret in it.
        #[test]
        fn a_stream_goes_out_as_the_whole_text_scrubbed(
            parts in prop::collection::vec(
                (
                    "[abcxyzé ]{0,20}",
                    // A secret, whole or begun, and whether in upper case.
                    prop::option::of(
                        (0..3usize, any::<Index>(), any::<bool>()),
                    ),
                ),
                0..8,
            ),
            cuts in prop::collection::vec(any::<Index>(), 0..12),
        ) {
            let values = overlapping();
            let secrets = Secrets::new(values.clone());
            let mut text = String::new();
            for (plain, secret) in parts {
                text.push_str(&plain);
                let Some((which, len, upper)) = secret else {
                    continue;
                };
                let value = &values[which];
                // Whole as often as not.
                let len = match len.index(2 * value.len()) {
                    len if len < value.len() => len + 1,
                    _ => value.len(),
                };
                match upper {
                    true => text.push_str(&value[..len].to_ascii_uppercase()),
                    false => text.push_str(&value[..len]),
                }
            }
            let mut cuts = cuts
                .into_iter()
                .map(|cut| cut.index(text.len() + 1))
                .filter(|&cut| text.is_char_boundary(cut))
                .chain([text.len()])
                .collect::<Vec<_>>();
            cuts.sort();

            let mut streamed = Streamed::default();
            let mut sent = String::new();
            let mut from = 0;
            for cut in cuts {
                sent.push_str(&streamed.push(&secrets, &text[from..cut]));
                from = cut;
            }
            sent.push_str(&streamed.finish(&secrets));
            prop_assert_eq!(&sent, &secrets.scrub(&text));
            let lower = sent.to_ascii_lowercase();
            for value in &values {
                prop_assert!(!lower.contains(value.as_str()), "{}", sent);
            }
        }
    }
}
