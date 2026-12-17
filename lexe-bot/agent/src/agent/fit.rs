//! Fitting each node the harness stores to the most JSON a record may hold,
//! [`seal::MAX_RECORD_JSON_LEN`], by measuring the record that will hold it.
//!
//! A node over the limit is cut, never silently: a reply loses its
//! reasoning first, then its calls' arguments, largest first, then its text;
//! a call's node, its preview, as its input shows what it does all the same;
//! any other node, its text. A cut text ends with a note that says so, and a
//! cut call is marked, and not run.

use lexe_bot_core::{
    ids::{ChatId, NodeId, WriterId},
    log::{Body, Node, Part, Payload, Record, RecordRef},
    seal,
};
use lexe_byte_array::ByteArray;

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
        json_len(item, payload, entry) <= seal::MAX_RECORD_JSON_LEN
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
            tz,
        } => {
            let message = |text: &str| Payload::User {
                text: text.to_owned(),
                attachments: attachments.clone(),
                author,
                from,
                tz: tz.clone(),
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
        Payload::ToolCall {
            call,
            name,
            input,
            gate,
            reason,
            preview: Some(_),
        } => {
            let call = Payload::ToolCall {
                call,
                name,
                input,
                gate,
                reason,
                preview: None,
            };
            fits(&call, entry.as_ref()).then_some((call, entry))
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

/// The length of the JSON of the record that holds a node with `payload`
/// and `entry`, every field its writer sets at its longest.
pub(super) fn json_len(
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
        epoch: u32::MAX,
        writer,
        n: u64::MAX,
        at: u64::MAX,
        body: Body::Node(node),
        device: None,
    };
    serde_json::to_vec(&record).expect("Serializes").len()
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{keys::AgentSecret, log::Gate};
    use lexe_crypto::{ed25519, rng::FastRng};
    use secrecy::Secret;

    use super::*;

    /// What [`json_len`] measures is the JSON of the record a home seals,
    /// which seals exactly when the measure is within the limit.
    #[test]
    fn the_measure_is_the_records_json() {
        let key = AgentSecret::new(Secret::new([7; 32])).derive_log_key();
        let item = NodeId::from_array([3; 16]);
        let writer = WriterId::from_array([0xff; 16]);
        let summary = |len| Payload::Summary {
            text: "s".repeat(len),
        };
        let entry = Entry::halt();
        let empty = json_len(item, &summary(0), Some(&entry));
        let longest = seal::MAX_RECORD_JSON_LEN - empty;
        for len in [0, 1, 100, 65_000, longest, longest + 1, 2_000_000] {
            let payload = summary(len);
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
                epoch: u32::MAX,
                writer,
                n: u64::MAX,
                at: u64::MAX,
                body: Body::Node(node),
                device: None,
            };
            let measured = json_len(item, &payload, Some(&entry));
            let json = serde_json::to_vec(&record).unwrap();
            assert_eq!(measured, json.len(), "{len}");
            let signer = ed25519::KeyPair::from_seed(&[1; 32]);
            let sealed = key.seal_record(&mut FastRng::new(), &signer, &record);
            let fits = measured <= seal::MAX_RECORD_JSON_LEN;
            assert_eq!(sealed.is_ok(), fits, "{len}");
            assert_eq!(fits, len <= longest, "{len}");
        }
    }

    /// A call's node that fits only without its preview is kept without
    /// it, and one that fits with it, with it.
    #[test]
    fn a_call_drops_its_preview_to_fit() {
        let item = NodeId::from_array([3; 16]);
        let call = |input: &str, preview: Option<&str>| Payload::ToolCall {
            call: "c1".to_owned(),
            name: "delete_event".to_owned(),
            input: input.to_owned(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: preview.map(str::to_owned),
        };
        let empty = json_len(item, &call("", None), None);
        let longest = "a".repeat(seal::MAX_RECORD_JSON_LEN - empty);
        let (fitted, _) =
            fit(item, call(&longest, Some("Deletes it")), None).unwrap();
        assert_eq!(fitted, call(&longest, None));

        let (fitted, _) =
            fit(item, call("{}", Some("Deletes it")), None).unwrap();
        assert_eq!(fitted, call("{}", Some("Deletes it")));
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
