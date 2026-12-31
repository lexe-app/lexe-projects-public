//! Compaction: a summary of the path, written by the model, that stands for
//! everything before it. The prompts are Pi's (see `THIRD-PARTY.md`), but
//! for the sentences on times and on the assistant's thinking.

use std::collections::BTreeMap;

use lexe_bot_core::log::Payload;

use crate::{
    agent::{
        history::{self, Item},
        images::Shown,
    },
    harness::HarnessError,
    provider::{Message, Response, Stop},
};

/// The system prompt of a request for a summary.
pub(super) const SYSTEM: &str = "You are a context summarization assistant. \
Your task is to read a conversation between a user and an AI assistant, then \
produce a structured summary following the exact format specified.\n\nDo NOT \
continue the conversation. Do NOT respond to any questions in the \
conversation. ONLY output the structured summary.";

/// Asks for a first summary.
const SUMMARY: &str = "The messages above are a conversation to summarize. \
Create a structured context checkpoint summary that another LLM will use to \
continue the work.\n\nUse this EXACT format:\n\n## Goal\n[What is the user \
trying to accomplish? Can be multiple items if the session covers different \
tasks.]\n\n## Constraints & Preferences\n- [Any constraints, preferences, or \
requirements mentioned by user]\n- [Or \"(none)\" if none were \
mentioned]\n\n## Progress\n### Done\n- [x] [Completed tasks/changes]\n\n### In \
Progress\n- [ ] [Current work]\n\n### Blocked\n- [Issues preventing progress, \
if any]\n\n## Key Decisions\n- **[Decision]**: [Brief rationale]\n\n## Next \
Steps\n1. [Ordered list of what should happen next]\n\n## Critical Context\n- \
[Any data, examples, or references needed to continue]\n- [Or \"(none)\" if \
not applicable]\n\nKeep each section concise. Preserve exact file paths, \
function names, and error messages. Each user message ends with when it was \
sent: write times as dates with their time zones, not as \"today\" or \
\"tomorrow\". If the assistant's thinking is given, its response was cut off \
before it could act: keep what that thinking decided, and where it stopped, \
under Next Steps and Critical Context.";

/// Asks for a summary that takes in the summary before it.
const UPDATE: &str = "The messages above are NEW conversation messages to \
incorporate into the existing summary provided in <previous-summary> \
tags.\n\nUpdate the existing structured summary with new information. \
RULES:\n- PRESERVE all existing information from the previous summary\n- ADD \
new progress, decisions, and context from the new messages\n- UPDATE the \
Progress section: move items from \"In Progress\" to \"Done\" when \
completed\n- UPDATE \"Next Steps\" based on what was accomplished\n- PRESERVE \
exact file paths, function names, and error messages\n- If something is no \
longer relevant, you may remove it\n\nUse this EXACT format:\n\n## \
Goal\n[Preserve existing goals, add new ones if the task expanded]\n\n## \
Constraints & Preferences\n- [Preserve existing, add new ones \
discovered]\n\n## Progress\n### Done\n- [x] [Include previously done items AND \
newly completed items]\n\n### In Progress\n- [ ] [Current work - update based \
on progress]\n\n### Blocked\n- [Current blockers - remove if resolved]\n\n## \
Key Decisions\n- **[Decision]**: [Brief rationale] (preserve all previous, add \
new)\n\n## Next Steps\n1. [Update based on current state]\n\n## Critical \
Context\n- [Preserve important context, add new if needed]\n\nKeep each \
section concise. Preserve exact file paths, function names, and error \
messages. Each user message ends with when it was sent: write times as dates \
with their time zones, not as \"today\" or \"tomorrow\". If the assistant's \
thinking is given, its response was cut off before it could act: keep what \
that thinking decided, and where it stopped, under Next Steps and Critical \
Context.";

/// The most of a result the summarizer reads.
const MAX_RESULT_CHARS: usize = 2000;

/// The message that asks for a summary of `items`: the conversation since
/// the last summary, written out as text so that the model reads it and
/// doesn't continue it, and that summary, which the new one takes in. It
/// shows the images `shown` shows, after the text.
pub(super) fn request(
    items: &[Item],
    shown: &Shown,
    withhold: Option<fn(&str) -> Option<&'static str>>,
) -> (Message, bool) {
    let since = history::since_summary(items);
    let (conversation, changed) = conversation(since, shown, withhold);
    let mut prompt =
        format!("<conversation>\n{conversation}\n</conversation>\n\n");
    match history::summary(items, shown) {
        Some(previous) => {
            prompt.push_str(&format!(
                "<previous-summary>\n{previous}\n\
                 </previous-summary>\n\n{UPDATE}"
            ));
        }
        None => prompt.push_str(SUMMARY),
    }
    let images = history::attachments(items)
        .flat_map(|(node, _)| shown.images(node))
        .collect();
    (
        Message::User {
            text: prompt,
            images,
        },
        changed,
    )
}

/// The summary that `response`, to [`request`], wrote, unless it was cut off
/// or called a tool.
pub(super) fn summary(response: Response) -> Result<String, HarnessError> {
    match response.stop {
        Stop::Length => Err(HarnessError::Summary("It was cut off")),
        _ if !response.calls.is_empty() =>
            Err(HarnessError::Summary("It called a tool")),
        _ => Ok(response.text),
    }
}

/// `items` as labelled text, with the lines of the images `shown` doesn't
/// show. Reasoning is left out, as in Pi, but for that of a response that was
/// [cut off](Item::cut_off).
fn conversation(
    items: &[Item],
    shown: &Shown,
    withhold: Option<fn(&str) -> Option<&'static str>>,
) -> (String, bool) {
    let mut parts = Vec::new();
    let mut withheld = BTreeMap::new();
    let mut changed = false;
    for item in items {
        match &item.payload {
            Payload::User {
                text, attachments, ..
            } => {
                let text =
                    history::user_message_text(item, text, attachments, shown);
                parts.push(format!("[User]: {text}"));
            }
            Payload::Assistant {
                text, reasoning, ..
            } => {
                if item.cut_off()
                    && let Some(thought) = reasoning
                    && !thought.is_empty()
                {
                    parts.push(format!(
                        "[Assistant's thinking, cut off at the length limit]: \
                         {thought}"
                    ));
                }
                if !text.is_empty() {
                    parts.push(format!("[Assistant]: {text}"));
                }
                let calls = item.entry.iter().flat_map(|entry| &entry.calls);
                let calls = calls
                    .map(|call| {
                        let name = &call.name;
                        if let Some(text) = withhold.and_then(|f| f(name)) {
                            withheld.insert(call.id.as_str(), text);
                            changed = true;
                            return format!("{name}({{}})");
                        }
                        let arguments = call.arguments.text();
                        format!("{name}({arguments})")
                    })
                    .collect::<Vec<_>>();
                if !calls.is_empty() {
                    let calls = calls.join("; ");
                    parts.push(format!("[Assistant tool calls]: {calls}"));
                }
            }
            Payload::ToolCall { call, name, .. } => {
                if let Some(text) = withhold.and_then(|f| f(name)) {
                    withheld.insert(call.as_str(), text);
                }
            }
            Payload::ToolResult { call, output, .. } => {
                if let Some(text) = withheld.remove(call.as_str()) {
                    parts.push(format!("[Tool result]: {text}"));
                    changed = true;
                    continue;
                }
                let text = history::output_text(output);
                let shown = match text.char_indices().nth(MAX_RESULT_CHARS) {
                    Some((end, _)) => {
                        let more = text[end..].chars().count();
                        format!(
                            "{}\n\n[... {more} more characters truncated]",
                            &text[..end]
                        )
                    }
                    None => text,
                };
                if !shown.is_empty() {
                    parts.push(format!("[Tool result]: {shown}"));
                }
            }
            _ => (),
        }
    }
    (parts.join("\n\n"), changed)
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        ids::{ModelId, NodeId, WriterId},
        log::Part,
    };
    use lexe_byte_array::ByteArray;

    use super::*;
    use crate::agent::history::{Arguments, Call, Entry};

    fn item(payload: Payload, entry: Option<Entry>) -> Item {
        Item {
            id: NodeId::from_array([1; 16]),
            at: 0,
            payload,
            entry,
            run_of: None,
        }
    }

    #[test]
    fn the_conversation_is_written_out() {
        let calls = Entry {
            calls: vec![Call {
                id: "c".to_owned(),
                name: "read".to_owned(),
                arguments: Arguments::Text(r#"{"path":"a"}"#.to_owned()),
                cut: None,
            }],
            ..Entry::default()
        };
        let items = [
            item(
                Payload::Summary {
                    text: "Earlier".to_owned(),
                },
                None,
            ),
            item(
                Payload::User {
                    text: "Read a".to_owned(),
                    attachments: Vec::new(),
                    author: WriterId::from_array([2; 16]),
                    from: None,
                    tz: None,
                },
                None,
            ),
            item(
                Payload::Assistant {
                    text: "Sure".to_owned(),
                    reasoning: Some("Secret".to_owned()),
                    model: ModelId::from("m"),
                    usage: None,
                },
                Some(calls),
            ),
            item(
                Payload::ToolResult {
                    call: "c".to_owned(),
                    output: vec![Part::Text {
                        text: "é".repeat(MAX_RESULT_CHARS + 3),
                    }],
                    is_error: false,
                },
                None,
            ),
        ];
        let shown = Shown::default();
        let Message::User {
            text: request,
            images,
        } = request(&items, &shown, None).0
        else {
            panic!("Not a user message");
        };
        assert!(images.is_empty());
        let expected = format!(
            "<conversation>\n[User]: Read a\n\n[Sent Thursday 1970-01-01 \
             00:00 UTC, the person's time zone is not known]\n\n\
             [Assistant]: Sure\n\n\
             [Assistant tool calls]: read({{\"path\":\"a\"}})\n\n\
             [Tool result]: {}\n\n[... 3 more characters truncated]\n\
             </conversation>\n\n<previous-summary>\nEarlier\n\
             </previous-summary>\n\n",
            "é".repeat(MAX_RESULT_CHARS)
        );
        assert!(request.starts_with(&expected), "{request}");
        assert!(request.ends_with(UPDATE));
        assert!(!request.contains("Secret"));

        let (redacted, changed) = super::request(
            &items,
            &shown,
            Some(|name| (name == "read").then_some("[Withheld.]")),
        );
        let Message::User { text, .. } = redacted else {
            panic!("Not a user message");
        };
        assert!(changed);
        assert!(text.contains("[Assistant tool calls]: read({})"));
        assert!(text.contains("[Tool result]: [Withheld.]"));
        assert!(text.contains("<previous-summary>\nEarlier"));
        assert!(!text.contains("\"path\"") && !text.contains('é'));
    }

    /// The thinking of a response cut off at its limit with no call is
    /// written out before its text, and no other response's is. Both prompts
    /// end by saying what to keep of it.
    #[test]
    fn a_summary_is_given_a_cut_thought() {
        let said = |text: &str, thought: &str, cut, calls| {
            let payload = Payload::Assistant {
                text: text.to_owned(),
                reasoning: Some(thought.to_owned()),
                model: ModelId::from("m"),
                usage: None,
            };
            let entry = Entry {
                calls,
                cut,
                ..Entry::default()
            };
            item(payload, Some(entry))
        };
        let call = Call {
            id: "c".to_owned(),
            name: "read".to_owned(),
            arguments: Arguments::Text("{}".to_owned()),
            cut: None,
        };
        let items = [
            said("", "First the layout", true, Vec::new()),
            said("Half", "Then the menu", true, Vec::new()),
            said("Reading", "Secret", true, vec![call]),
            said("Sure", "Secret", false, Vec::new()),
        ];
        let Message::User { text: request, .. } =
            request(&items, &Shown::default(), None).0
        else {
            panic!("Not a user message");
        };
        let expected = "<conversation>\n\
             [Assistant's thinking, cut off at the length limit]: First the \
             layout\n\n\
             [Assistant's thinking, cut off at the length limit]: Then the \
             menu\n\n\
             [Assistant]: Half\n\n\
             [Assistant]: Reading\n\n\
             [Assistant tool calls]: read({})\n\n\
             [Assistant]: Sure\n\
             </conversation>\n\n";
        assert!(request.starts_with(expected), "{request}");

        let kept = "not as \"today\" or \"tomorrow\". If the assistant's \
                    thinking is given, its response was cut off before it \
                    could act: keep what that thinking decided, and where it \
                    stopped, under Next Steps and Critical Context.";
        for prompt in [SUMMARY, UPDATE] {
            assert!(prompt.ends_with(kept), "{prompt}");
        }
    }
}
