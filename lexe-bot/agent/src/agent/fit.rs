//! Fitting each node the harness stores to the log's limit on a record,
//! [`seal::MAX_RECORD_LEN`], by measuring the record that will hold it.
//!
//! A node over the limit is cut, never silently: a reply loses its
//! reasoning first, then its calls' arguments, largest first, then its text;
//! any other node, its text. A cut text ends with a note that says so, and a
//! cut call is marked, and not run.

use lexe_bot_core::{
    ids::{ChatId, NodeId, WriterId},
    log::{Body, Node, Part, Payload, Record, RecordRef},
    seal,
};
use lexe_byte_array::ByteArray;
use lexe_crypto::aes;

use crate::{
    agent::history::{Arguments, Entry},
    harness::HarnessError,
};

/// How much of a cut call's arguments is kept, to show what the call was.
const PREVIEW_CHARS: usize = 500;

/// `payload` and `entry`, cut where they must be for a node of them, with id
/// `item`, to fit in a record.
pub(super) fn fit(
    item: NodeId,
    payload: Payload,
    entry: Option<Entry>,
) -> Result<(Payload, Option<Entry>), HarnessError> {
    let fits = |payload: &Payload, entry: Option<&Entry>| {
        sealed_len(item, payload, entry) <= seal::MAX_RECORD_LEN
    };
    if fits(&payload, entry.as_ref()) {
        return Ok((payload, entry));
    }

    let fitted = match payload {
        Payload::Assistant {
            text,
            reasoning,
            model,
            usage,
        } => {
            let mut entry = entry.unwrap_or_default();
            let reply = |text: String, reasoning: Option<String>| {
                let model = model.clone();
                Payload::Assistant {
                    text,
                    reasoning,
                    model,
                    usage,
                }
            };

            // The reasoning first, all of it if need be.
            let mut reasoning = reasoning;
            if let Some(full) = reasoning.take() {
                let kept = shrink(&full, |cut| {
                    let cut = Some(cut.to_owned());
                    fits(&reply(text.clone(), cut), Some(&entry))
                });
                reasoning = Some(kept.unwrap_or_else(|| note(&full, 0)));
            }
            // Then the calls' arguments, the largest first.
            while !fits(&reply(text.clone(), reasoning.clone()), Some(&entry)) {
                let largest = entry
                    .calls
                    .iter_mut()
                    .filter(|call| call.cut.is_none())
                    .max_by_key(|call| call.arguments.text().len());
                let Some(call) = largest else {
                    break;
                };
                let arguments = call.arguments.text();
                let preview = arguments.chars().take(PREVIEW_CHARS);
                let len = arguments.len();
                let preview = format!(
                    "{}… [cut to fit the log: {len} bytes]",
                    preview.collect::<String>()
                );
                call.arguments = Arguments::Text(preview);
                call.cut = Some(len);
            }
            // Then the text.
            let text = shrink(&text, |cut| {
                let reply = reply(cut.to_owned(), reasoning.clone());
                fits(&reply, Some(&entry))
            });
            text.map(|text| (reply(text, reasoning), Some(entry)))
        }
        Payload::ToolResult {
            call,
            output,
            is_error,
        } => {
            let result = |text: &str| Payload::ToolResult {
                call: call.clone(),
                output: vec![Part::Text {
                    text: text.to_owned(),
                }],
                is_error,
            };
            let text = super::history::output_text(&output);
            shrink(&text, |cut| fits(&result(cut), entry.as_ref()))
                .map(|text| (result(&text), entry))
        }
        Payload::User {
            text,
            attachments,
            author,
            from,
        } => {
            let message = |text: &str| Payload::User {
                text: text.to_owned(),
                attachments: attachments.clone(),
                author,
                from,
            };
            shrink(&text, |cut| fits(&message(cut), entry.as_ref()))
                .map(|text| (message(&text), entry))
        }
        Payload::Summary { text } => {
            let summary = |text: &str| Payload::Summary {
                text: text.to_owned(),
            };
            shrink(&text, |cut| fits(&summary(cut), entry.as_ref()))
                .map(|text| (summary(&text), entry))
        }
        _ => None,
    };
    fitted.ok_or_else(|| {
        HarnessError::Invalid("A node can't be cut to fit the log".to_owned())
    })
}

/// The output of a tool, made safe to store: a note of its size if it is
/// binary, and otherwise its text, with each control character but a newline
/// or a tab replaced.
pub(super) fn safe(text: String) -> String {
    if text.contains('\0') {
        let len = text.len();
        return format!("[Binary output: {len} bytes]");
    }
    if !text.chars().any(is_unsafe) {
        return text;
    }
    text.chars()
        .map(|c| if is_unsafe(c) { '\u{FFFD}' } else { c })
        .collect()
}

fn is_unsafe(c: char) -> bool {
    c.is_control() && c != '\n' && c != '\t'
}

/// `text` if `fits` takes it whole; else its longest start that `fits`
/// takes, with a note of the cut; `None` if not even the note fits.
fn shrink(text: &str, fits: impl Fn(&str) -> bool) -> Option<String> {
    if fits(text) {
        return Some(text.to_owned());
    }
    // The most bytes kept so that the result fits, searched for.
    let (mut lo, mut hi) = (0, text.len());
    if !fits(&note(text, 0)) {
        return None;
    }
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        match fits(&note(text, mid)) {
            true => lo = mid,
            false => hi = mid - 1,
        }
    }
    Some(note(text, lo))
}

/// `text`'s start, at most `keep` bytes of it, and a note of the cut.
fn note(text: &str, keep: usize) -> String {
    let end = text.floor_char_boundary(keep);
    let total = text.len();
    let kept = &text[..end];
    format!("{kept}\n\n[Cut to fit the log: {end} of {total} bytes kept.]")
}

/// The length of the sealed record that holds a node with `payload` and
/// `entry`, every field its writer sets at its longest.
pub(super) fn sealed_len(
    item: NodeId,
    payload: &Payload,
    entry: Option<&Entry>,
) -> usize {
    let writer = WriterId::from_array([0xff; 16]);
    let entry =
        entry.map(|entry| serde_json::to_string(entry).expect("Serializes"));
    let node = Node {
        id: item,
        chat: ChatId::from_array([0xff; 16]),
        parent: Some(item),
        at: u64::MAX,
        re: Some(RecordRef {
            writer,
            n: u64::MAX,
        }),
        payload: payload.clone(),
        harness: entry,
    };
    let record = Record {
        v: Record::VERSION,
        writer,
        n: u64::MAX,
        at: u64::MAX,
        body: Body::Node(node),
    };
    let json_len = serde_json::to_vec(&record).expect("Serializes").len();
    aes::encrypted_len(padme(4 + 64 + json_len))
}

/// Padmé, as `lexe-bot-core` pads a record's frame: its 4-byte length, its
/// writer's 64-byte signature and its JSON.
fn padme(len: usize) -> usize {
    if len < 2 {
        return len;
    }
    let e = len.ilog2();
    let s = e.ilog2() + 1;
    let mask = (1usize << (e - s)) - 1;
    (len + mask) & !mask
}

#[cfg(test)]
mod test {
    use lexe_bot_core::keys::AgentSecret;
    use lexe_crypto::{ed25519, rng::FastRng};
    use secrecy::Secret;

    use super::*;

    /// What [`sealed_len`] measures is what a home seals, at every size.
    #[test]
    fn the_measure_is_the_sealed_length() {
        let key = AgentSecret::new(Secret::new([7; 32])).derive_log_key();
        let item = NodeId::from_array([3; 16]);
        let writer = WriterId::from_array([0xff; 16]);
        for len in [0, 1, 100, 4000, 65_000, 200_000] {
            let payload = Payload::Summary {
                text: "s".repeat(len),
            };
            let entry = Entry::halt();
            let node = Node {
                id: item,
                chat: ChatId::from_array([0xff; 16]),
                parent: Some(item),
                at: u64::MAX,
                re: Some(RecordRef {
                    writer,
                    n: u64::MAX,
                }),
                payload: payload.clone(),
                harness: Some(serde_json::to_string(&entry).unwrap()),
            };
            let record = Record {
                v: Record::VERSION,
                writer,
                n: u64::MAX,
                at: u64::MAX,
                body: Body::Node(node),
            };
            let signer = ed25519::KeyPair::from_seed(&[1; 32]);
            let sealed = key.seal_record(&mut FastRng::new(), &signer, &record);
            let measured = sealed_len(item, &payload, Some(&entry));
            match sealed {
                Ok(sealed) => assert_eq!(sealed.len(), measured, "{len}"),
                Err(e) => assert!(measured > seal::MAX_RECORD_LEN, "{e}"),
            }
        }
    }

    #[test]
    fn output_is_made_safe_to_store() {
        assert_eq!(safe("a\tb\nc".to_owned()), "a\tb\nc");
        assert_eq!(safe("red: \u{1b}[31m!".to_owned()), "red: \u{FFFD}[31m!");
        assert_eq!(safe("\0\0\0".to_owned()), "[Binary output: 3 bytes]");
    }

    /// A text is cut at a character, to the longest start that fits.
    #[test]
    fn a_text_shrinks_to_fit() {
        let text = "é".repeat(100);
        let kept = shrink(&text, |cut| cut.len() <= 120).unwrap();
        assert!(kept.len() <= 120);
        assert!(kept.starts_with("ééé"));
        assert!(kept.ends_with("bytes kept.]"));
        assert_eq!(shrink(&text, |_| false), None);
        assert_eq!(shrink("short", |_| true).unwrap(), "short");
    }
}
