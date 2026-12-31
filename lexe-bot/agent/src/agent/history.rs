//! A chat's path as the harness reads it: the model's messages, and the
//! response whose calls it hasn't finished.
//!
//! A response with text and tool calls goes on the path as an assistant
//! node, then each call's node and its result, one call at a time and in
//! order, so that the `n`th call node after the assistant node is the
//! response's `n`th call, whatever the ids. The assistant node's [`Entry`]
//! keeps all of the response's calls, so that a path that stops between two
//! of them still says what the rest are. A user node that lands among the
//! calls reaches the model after the response's results, as the endpoint
//! takes them.
//!
//! As the tool results since the last summary grow, the older ones drop out
//! of the model's context ([`helpers::drops`]): the model reads a line that
//! says so in place of each, and the path keeps them whole.
//!
//! After a response that was cut off at its token limit and made no call
//! ([`Item::cut_off`]), the model reads a note ([`cut_note`]): that the
//! response was cut off, its thinking, if it has any, and how to go on. The
//! note is made from the response's node for each request, and stored nowhere.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use lexe_bot_core::{
    ids::NodeId,
    log::{BlobRef, Gate, Node, Part, Payload, Prompt, RecordRef},
};
use serde::{Deserialize, Serialize, de::IgnoredAny};
use serde_json::{Value, json};

use crate::{
    agent::images::{NotShown, Shown},
    harness::{HarnessError, RunOf},
    provider::{Message, ToolCall},
    tools, uploads,
};

mod restricted;

/// What a call's result says when it never ran, as an earlier call of its
/// response didn't complete.
pub(super) const NOT_RUN: &str =
    "Not run, as a call before it in this response didn't complete.";

/// Ends the model's copy of a result whose entry has [`Entry::report`].
pub(super) const REPORT: &str = "[The user hasn't heard from you for a \
                                 while. Begin your next response with a \
                                 short message to them: what you have \
                                 found or done so far, with the figures and \
                                 the sites or files they came from. Then go \
                                 on with your work in that same response.]";

/// The reminder after reading pages without giving the user figures.
pub(super) const PAGE_REPORT: &str = "[Before reading on, start your next \
                                      response with a short update for the \
                                      user. Give the figures you found and \
                                      name the site that showed each one. \
                                      If you found none, say what you \
                                      could verify and where. Then go on \
                                      in the same response.]";

/// Leads the thinking given back after a response cut off before it had any
/// text.
const CUT_THOUGHT_PREFIX: &str = "[Your last response was cut off: it reached \
                                  the length limit of one response while you \
                                  were still thinking, so it gave no answer \
                                  and made no tool call. Thinking counts \
                                  toward that limit, and none of it is \
                                  normally kept from one response to the next. \
                                  This once it is given back to you. It \
                                  follows, whole, up to where it was cut.]";
const CUT_THOUGHT_SUFFIX: &str = "[That is where your thinking was cut off. \
                                  Don't go over it again and don't start over: \
                                  what it decided stands. Think only as far as \
                                  your next step, then take it in this same \
                                  response, as a tool call or as your answer. \
                                  Write a file's new text in the tool call \
                                  itself, never first in your thinking. If \
                                  much is left to do, do one part now, such as \
                                  one file or one section, and the next part \
                                  in your next response.]";

/// Leads the thinking given back after a response cut off in the middle of its
/// text.
const CUT_ANSWER_PREFIX: &str = "[Your last response was cut off: it reached \
                                 the length limit of one response in the \
                                 middle of your answer, which ends above where \
                                 it was cut. Thinking counts toward that \
                                 limit, and none of it is normally kept from \
                                 one response to the next. This once, the \
                                 thinking behind that answer is given back to \
                                 you. It follows, whole.]";
const CUT_ANSWER_SUFFIX: &str = "[That was your thinking. Don't go over it \
                                 again and don't start over: what it decided \
                                 stands. Go on with your answer from the exact \
                                 point where it ends above, without repeating \
                                 any of it.]";

/// The note on a response cut off in the middle of its text, with no thinking.
const CUT_ANSWER: &str = "[Your last response was cut off: it reached the \
                          length limit of one response in the middle of your \
                          answer, which ends above where it was cut. Go on \
                          from that exact point, without repeating any of it, \
                          and don't start over.]";

/// The note on a response cut off with neither text nor thinking.
const CUT_SILENT: &str = "[Your last response was cut off: it reached the \
                          length limit of one response while you were still \
                          thinking, so it gave no answer and made no tool \
                          call.]\n\n\
                          [Think only as far as your next step, then take it \
                          in this same response, as a tool call or as your \
                          answer. Write a file's new text in the tool call \
                          itself, never first in your thinking. If much is \
                          left to do, do one part now, such as one file or one \
                          section, and the next part in your next response.]";

/// A reminder for the answering model alone, after the person's message.
pub(super) const FIRST_WORDS: &str = "\n[If you need a tool, say what you'll \
    do first in one short sentence, then call it in the same response. If you \
    need to ask first, lead with the question.]";

/// Leads a summary, which stands for the conversation before it.
const SUMMARY_PREFIX: &str = "The conversation history before this point \
                              was compacted into the following \
                              summary:\n\n<summary>\n";
const SUMMARY_SUFFIX: &str = "\n</summary>";

/// A node of the path.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Item {
    pub id: NodeId,
    /// Its node's [`Node::at`]: when the home stored it.
    pub at: u64,
    pub payload: Payload,
    pub entry: Option<Entry>,
    /// On a user message: the routine whose run or try sent it, if one did.
    pub run_of: Option<RunOf>,
}

/// This harness's own entry on a node, as JSON. A field this version
/// doesn't know is a later harness's, and is ignored, so a later field that
/// an older harness can't do without comes with a higher [`Version`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Entry {
    /// The format's version, which tells this harness's entries from
    /// others'.
    pub v: Version,
    /// On an assistant node: the response's tool calls, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<Call>,
    /// On an assistant node: the response hit its token limit, so its last
    /// part may be cut off. None of its calls is run, and if it made none,
    /// the model reads [`cut_note`] after it. An older harness set it only
    /// when the response had calls.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cut: bool,
    /// On a chat's first assistant node: the prompt the chat runs on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<Prompt>,
    /// On a result: its response's calls after it are not run.
    #[serde(default, skip_serializing_if = "is_false")]
    pub halt: bool,
    /// On a result: its call was interrupted, as its home restarted while it
    /// ran. An older harness's interrupted results lack it, and aren't
    /// counted.
    #[serde(default, skip_serializing_if = "is_false")]
    pub interrupted: bool,
    /// On a result: its call ends the turn, once the response's other calls
    /// have run.
    #[serde(default, skip_serializing_if = "is_false")]
    pub ends_turn: bool,
    /// On a result: the model reads it with [`REPORT`] after it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub report: bool,
    /// On a result: the model reads it with [`PAGE_REPORT`] after it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub page_report: bool,
    /// On a gated call: what its approval binds besides its input, as
    /// `Tool::bind` read it.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub bound: Value,
    /// On a summary: the message it ends with, word for word, whose images
    /// the summary's message shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quoted: Option<NodeId>,
}

#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub(super) struct Version;

/// A call of a response, as the model made it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Call {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub arguments: Arguments,
    /// The arguments' length in bytes, if they were cut to fit the log, so
    /// the call isn't run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<usize>,
}

/// A call's arguments.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum Arguments {
    /// As JSON, as they parsed: what entries held before they kept the text.
    #[serde(rename = "arguments")]
    Json(Value),
    /// As the model wrote them, JSON or not.
    #[serde(rename = "text")]
    Text(String),
}

/// A response whose calls the path hasn't all finished.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Batch {
    pub calls: Vec<BatchCall>,
    /// The response hit its token limit.
    pub cut: bool,
    /// A call's result says the calls after it aren't run, or a user message
    /// came among them.
    pub halted: bool,
}

/// A call of a [`Batch`], and how far it got.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct BatchCall {
    pub call: Call,
    /// Its node and gate, once stored.
    pub node: Option<(NodeId, Option<Gate>)>,
    /// Whether an approval node allowed it, if one answered it.
    pub allowed: Option<bool>,
    /// Whether it has a result.
    pub done: bool,
}

fn is_false(value: &bool) -> bool {
    !value
}

impl Version {
    /// The version this harness reads and writes.
    const CURRENT: u8 = 1;
}

impl TryFrom<u8> for Version {
    type Error = String;

    fn try_from(v: u8) -> Result<Self, String> {
        match v {
            Self::CURRENT => Ok(Self),
            _ => Err(format!("Unknown version {v}")),
        }
    }
}

impl From<Version> for u8 {
    fn from(_: Version) -> Self {
        Version::CURRENT
    }
}

impl Item {
    /// Only a person is waiting for the first words of a reply.
    fn opening(&self) -> &'static str {
        if self.run_of.is_some() {
            ""
        } else {
            FIRST_WORDS
        }
    }

    /// The note to append to the model's copy of this result.
    fn reminder(&self) -> Option<&'static str> {
        let entry = self.entry.as_ref()?;
        if entry.page_report {
            Some(PAGE_REPORT)
        } else {
            entry.report.then_some(REPORT)
        }
    }

    /// Whether this is a response that was cut off at its token limit and
    /// made no call, so that nothing else tells the model it was.
    pub(super) fn cut_off(&self) -> bool {
        self.entry
            .as_ref()
            .is_some_and(|entry| entry.cut && entry.calls.is_empty())
    }
}

impl Entry {
    /// Node `id`'s entry, from its JSON. One of a higher version is a later
    /// harness's, which this one can't run from.
    fn read(id: NodeId, json: &str) -> Result<Self, HarnessError> {
        serde_json::from_str(json).map_err(|e| {
            #[derive(Deserialize)]
            struct Versioned {
                v: u8,
            }
            match serde_json::from_str::<Versioned>(json) {
                Ok(Versioned { v }) if v > Version::CURRENT =>
                    HarnessError::Newer,
                _ => HarnessError::Invalid(format!(
                    "Node {id} has another harness's entry: {e}"
                )),
            }
        })
    }

    /// A result's entry, which halts its response's calls.
    pub(super) fn halt() -> Self {
        Self {
            halt: true,
            ..Self::default()
        }
    }

    /// An interrupted call's result's entry, which halts its response's
    /// calls too.
    pub(super) fn interrupted() -> Self {
        Self {
            halt: true,
            interrupted: true,
            ..Self::default()
        }
    }

    /// A result's entry, which ends the turn.
    pub(super) fn end_turn() -> Self {
        Self {
            ends_turn: true,
            ..Self::default()
        }
    }

    /// A result's entry, which asks the model to tell the user what it
    /// found.
    pub(super) fn report() -> Self {
        Self {
            report: true,
            ..Self::default()
        }
    }
}

impl From<&ToolCall> for Call {
    fn from(call: &ToolCall) -> Self {
        Self {
            id: call.id.clone(),
            name: call.name.clone(),
            arguments: Arguments::Text(call.arguments.clone()),
            cut: None,
        }
    }
}

impl From<&Call> for ToolCall {
    fn from(call: &Call) -> Self {
        Self {
            id: call.id.clone(),
            name: call.name.clone(),
            arguments: call.arguments.for_request(),
        }
    }
}

impl Arguments {
    /// As text, as a call's node holds them.
    pub(super) fn text(&self) -> String {
        match self {
            Self::Json(value) => value.to_string(),
            Self::Text(text) => text.clone(),
        }
    }

    /// As a request sends them back: byte for byte as the model wrote
    /// them, if they are JSON. An endpoint may refuse arguments that aren't,
    /// so an empty object stands in for them.
    pub(super) fn for_request(&self) -> String {
        match self {
            Self::Json(value) => value.to_string(),
            Self::Text(text)
                if serde_json::from_str::<IgnoredAny>(text).is_ok() =>
                text.clone(),
            Self::Text(_) => "{}".to_owned(),
        }
    }

    /// The input a tool runs on, or why there is none.
    pub(super) fn input(&self) -> Result<Value, String> {
        match self {
            Self::Json(value) => Ok(value.clone()),
            // Some models send no text for no arguments.
            Self::Text(text) if text.trim().is_empty() => Ok(json!({})),
            Self::Text(text) => serde_json::from_str(text)
                .map_err(|e| format!("Invalid arguments: {e}")),
        }
    }
}

impl Batch {
    /// The first call that has no node yet, and its place in the response.
    pub(super) fn next(&self) -> Option<(usize, &Call)> {
        self.calls
            .iter()
            .enumerate()
            .find(|(_, call)| call.node.is_none())
            .map(|(index, call)| (index, &call.call))
    }
}

/// The path's nodes, with their entries read, and the routine of each
/// message a run sent, as `runs` gives it.
pub(super) fn items(
    path: &[Node],
    runs: &BTreeMap<NodeId, RunOf>,
) -> Result<Vec<Item>, HarnessError> {
    path.iter()
        .map(|node| {
            let entry = node
                .harness
                .as_deref()
                .map(|json| Entry::read(node.id, json))
                .transpose()?;
            Ok(Item {
                id: node.id,
                at: node.at,
                payload: node.payload.clone(),
                entry,
                run_of: runs.get(&node.id).cloned(),
            })
        })
        .collect()
}

/// Visible messages for inference without account memory. The caller must
/// authorize the whole path through `head`, supply a fresh prompt and tools,
/// and use the original history for execution and storage. Refuse the turn
/// on `None`. Dropping an unknown or unfinished action could repeat it.
///
/// A summary can quote hidden tool results, so keep the messages it
/// covered, even across forks. Only complete, consecutive pairs for
/// `remember` and `edit_memory` may be omitted. Never resume from this view.
// TODO(ai): Remove the allowance when a caller selects this view.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn without_memory(
    path: &[Node],
    head: NodeId,
    runs: &BTreeMap<NodeId, RunOf>,
) -> Option<Vec<Item>> {
    let first = path.first()?;
    if !matches!(first.payload, Payload::User { .. }) {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut parent = None;
    for node in path {
        if node.parent != parent || !seen.insert(node.id) || node.re.is_some() {
            return None;
        }
        parent = Some(node.id);
    }
    if parent != Some(head) {
        return None;
    }

    let mut visible = Vec::new();
    let mut latest_user = first.id;
    let mut nodes = path.iter();
    while let Some(node) = nodes.next() {
        let payload = match &node.payload {
            Payload::User {
                text, attachments, ..
            } if node.harness.is_none() => {
                if text.is_empty() && attachments.is_empty() {
                    return None;
                }
                latest_user = node.id;
                node.payload.clone()
            }
            Payload::Assistant { text, model, .. } => {
                let json = node.harness.as_deref()?;
                restricted::batch(json, &mut nodes)?;
                if text.is_empty() {
                    continue;
                }
                Payload::Assistant {
                    text: text.clone(),
                    reasoning: None,
                    model: model.clone(),
                    usage: None,
                }
            }
            Payload::Summary { text } if !text.is_empty() => {
                if let Some(json) = &node.harness {
                    let entry = Entry::read(node.id, json).ok()?;
                    let expected = Entry {
                        quoted: Some(latest_user),
                        ..Entry::default()
                    };
                    if entry != expected {
                        return None;
                    }
                }
                continue;
            }
            _ => return None,
        };
        visible.push(Item {
            id: node.id,
            at: node.at,
            payload,
            entry: None,
            // Preserve who sent the message without adding a routine name.
            run_of: runs.get(&node.id).map(|run| match run {
                RunOf::Routine { .. } => RunOf::Routine { name: None },
                RunOf::Deleted => RunOf::Deleted,
            }),
        });
    }
    Some(visible)
}

/// What the approval of call `node` binds besides its input: `Null` if
/// its node binds nothing more.
pub(super) fn bound(items: &[Item], node: NodeId) -> Value {
    items
        .iter()
        .rev()
        .find(|item| item.id == node)
        .and_then(|item| item.entry.as_ref())
        .map_or(Value::Null, |entry| entry.bound.clone())
}

/// The prompt the chat runs on, if the path has it.
pub(super) fn prompt(items: &[Item]) -> Option<&Prompt> {
    items
        .iter()
        .rev()
        .find_map(|item| item.entry.as_ref()?.prompt.as_ref())
}

/// Whether the path ends in an answer: the model's message with no calls,
/// or one whose calls have all run, one of them ending the turn. Only
/// effects may follow the message, or its calls' nodes.
pub(super) fn answered(items: &[Item]) -> bool {
    let Some(at) = helpers::last_response(items) else {
        return false;
    };
    let quiet = |item: &Item| {
        matches!(item.payload, Payload::Effect { .. } | Payload::Unknown)
    };
    let of_calls = |item: &Item| {
        matches!(
            item.payload,
            Payload::ToolCall { .. }
                | Payload::Approval { .. }
                | Payload::ToolResult { .. }
        )
    };
    let after = &items[at + 1..];
    let calls = items[at]
        .entry
        .as_ref()
        .map_or(0, |entry| entry.calls.len());
    match calls {
        0 => after.iter().all(quiet),
        _ =>
            after.iter().all(|item| quiet(item) || of_calls(item))
                && open_batch(items).is_none()
                && ends_turn(items),
    }
}

/// Whether the path's last response was [cut off](Item::cut_off).
pub(super) fn ends_cut(items: &[Item]) -> bool {
    helpers::last_response(items).is_some_and(|at| items[at].cut_off())
}

/// Whether a call of the path's last response ends the turn, as its
/// result says.
pub(super) fn ends_turn(items: &[Item]) -> bool {
    let Some(at) = helpers::last_response(items) else {
        return false;
    };
    items[at + 1..]
        .iter()
        .any(|item| item.entry.as_ref().is_some_and(|entry| entry.ends_turn))
}

/// The time zone of the path's latest user message that keeps one.
pub(super) fn time_zone(items: &[Item]) -> Option<String> {
    items.iter().rev().find_map(|item| match &item.payload {
        Payload::User { tz, .. } => tz.clone(),
        _ => None,
    })
}

/// The request that made the path's latest user message, if one did.
pub(super) fn message(items: &[Item]) -> Option<RecordRef> {
    items.iter().rev().find_map(|item| match &item.payload {
        Payload::User { from, .. } => Some(*from),
        _ => None,
    })?
}

/// Whether the path has a user message after its first `len` items.
pub(super) fn wrote_since(items: &[Item], len: usize) -> bool {
    let after = items.get(len..).unwrap_or_default();
    after
        .iter()
        .any(|item| matches!(item.payload, Payload::User { .. }))
}

/// A digit in the model's text stands in for a figure in its update.
fn has_figure(text: &str) -> bool {
    text.contains(|c: char| c.is_ascii_digit())
}

/// Calls since the last user message, reminder or figure in the model's text.
pub(super) fn unreported_calls(items: &[Item]) -> usize {
    helpers::since_message(items)
        .take_while(|item| match &item.payload {
            Payload::Assistant { text, .. } => !has_figure(text),
            Payload::ToolResult { .. } => item.reminder().is_none(),
            _ => true,
        })
        .filter(|item| matches!(item.payload, Payload::ToolCall { .. }))
        .count()
}

/// Pages read since the last user message, page reminder or figure in the
/// model's text.
/// A general reminder can come between reads without the model replying.
pub(super) fn unreported_pages(
    items: &[Item],
    pages: impl Fn(&str, &Value) -> usize,
) -> usize {
    // The latest call just succeeded. Earlier results precede their calls
    // as we walk backwards.
    let mut ok = true;
    let mut read = 0;
    for item in helpers::since_message(items) {
        match &item.payload {
            Payload::Assistant { text, .. } if has_figure(text) => break,
            Payload::ToolResult { is_error, .. } => {
                if item.entry.as_ref().is_some_and(|e| e.page_report) {
                    break;
                }
                ok = !is_error;
            }
            Payload::ToolCall { name, input, .. }
                if std::mem::take(&mut ok) =>
            {
                let input = serde_json::from_str(input).unwrap_or(Value::Null);
                read += pages(name, &input);
                // Only a read can bring the count to the threshold.
                if read == 0 {
                    return 0;
                }
            }
            _ => (),
        }
    }
    read
}

/// The model's responses since the user's last message.
pub(super) fn responses(items: &[Item]) -> usize {
    helpers::since_message(items)
        .filter(|item| matches!(item.payload, Payload::Assistant { .. }))
        .count()
}

/// The calls of tool `name` that succeeded since the user's last message.
pub(super) fn succeeded(items: &[Item], name: &str) -> usize {
    // In reverse, each call's result comes just before the call.
    let mut ok = false;
    helpers::since_message(items)
        .filter(|item| match &item.payload {
            Payload::ToolResult { is_error, .. } => {
                ok = !is_error;
                false
            }
            Payload::ToolCall { name: called, .. } =>
                std::mem::take(&mut ok) && called == name,
            _ => false,
        })
        .count()
}

/// The calls interrupted since the user's last message.
pub(super) fn interrupted(items: &[Item]) -> usize {
    helpers::since_message(items)
        .filter_map(|item| item.entry.as_ref())
        .filter(|entry| entry.interrupted)
        .count()
}

/// The last summary's text, if the path has one, with the lines of the
/// message it quotes as `shown` shows them, and the note of when that
/// message was sent.
pub(super) fn summary(items: &[Item], shown: &Shown) -> Option<String> {
    let at = helpers::context_start(items).checked_sub(1)?;
    let Payload::Summary { text } = &items[at].payload else {
        return None;
    };
    let mut text = text.clone();
    let Some((quote, attachments)) = quoted(items) else {
        return Some(text);
    };
    // The quote ends the summary, so searching back from the end finds
    // each of its lines, the last first. A summary written before files
    // were called by name names each by its path alone.
    let mut end = text.len();
    for (index, blob) in attachments.iter().enumerate().rev() {
        let (name, path) =
            (uploads::name(blob.name.as_deref()), uploads::path(blob));
        let lines = [(name.as_str(), Some(path.as_str())), (&path, None)];
        let found = lines.into_iter().find_map(|(what, saved)| {
            let line = attached(what, saved, blob, None);
            Some((text[..end].rfind(&line)?, line.len(), what, saved))
        });
        let Some((at, len, what, saved)) = found else {
            continue;
        };
        end = at;
        if let Some(why) = shown.not_shown(quote.id, index) {
            let noted = attached(what, saved, blob, Some(why));
            text.replace_range(at..at + len, &noted);
        }
    }
    // The summary keeps the quote as people read it, without the note.
    text.push_str("\n\n");
    text.push_str(&sent(quote));
    Some(text)
}

/// The message the last summary quotes, and its attachments.
fn quoted(items: &[Item]) -> Option<(&Item, &[BlobRef])> {
    let at = helpers::context_start(items).checked_sub(1)?;
    let node = items[at].entry.as_ref()?.quoted?;
    let quoted = items[..at].iter().rfind(|item| item.id == node)?;
    match &quoted.payload {
        Payload::User { attachments, .. } => Some((quoted, attachments)),
        _ => None,
    }
}

/// The messages the model reads that attach files, by node, in order: the
/// one the last summary quotes, then those since it.
pub(super) fn attachments(
    items: &[Item],
) -> impl DoubleEndedIterator<Item = (NodeId, &[BlobRef])> {
    let since =
        since_summary(items)
            .iter()
            .filter_map(|item| match &item.payload {
                Payload::User { attachments, .. }
                    if !attachments.is_empty() =>
                    Some((item.id, attachments.as_slice())),
                _ => None,
            });
    let quoted =
        quoted(items).map(|(quote, attachments)| (quote.id, attachments));
    quoted.into_iter().chain(since)
}

/// The path's items after its last summary.
pub(super) fn since_summary(items: &[Item]) -> &[Item] {
    &items[helpers::context_start(items)..]
}

/// The response whose calls the path hasn't all finished, if there is one.
pub(super) fn open_batch(items: &[Item]) -> Option<Batch> {
    let at = helpers::last_response(items)?;
    let entry = items[at].entry.as_ref()?;
    let mut batch = Batch {
        calls: entry
            .calls
            .iter()
            .map(|call| BatchCall {
                call: call.clone(),
                node: None,
                allowed: None,
                done: false,
            })
            .collect(),
        cut: entry.cut,
        halted: false,
    };
    // The calls with nodes so far, and the last of them.
    let (mut stored, mut current) = (0, None);
    for item in &items[at + 1..] {
        match &item.payload {
            Payload::ToolCall { gate, .. } => {
                let Some(call) = batch.calls.get_mut(stored) else {
                    continue;
                };
                call.node = Some((item.id, *gate));
                current = Some(stored);
                stored += 1;
            }
            Payload::Approval {
                call: node, allow, ..
            } => {
                let Some(call) = current.map(|at| &mut batch.calls[at]) else {
                    continue;
                };
                if call.node.is_some_and(|(id, _)| id == *node) {
                    call.allowed = Some(*allow);
                }
            }
            Payload::ToolResult { .. } => {
                let Some(at) = current.take() else {
                    continue;
                };
                batch.calls[at].done = true;
                batch.halted |= item.entry.as_ref().is_some_and(|e| e.halt);
            }
            Payload::User { .. } => batch.halted = true,
            _ => (),
        }
    }
    let open = batch.calls.iter().any(|call| !call.done);
    open.then_some(batch)
}

/// The model's messages for the path, after `system`, with the images
/// `shown` shows, a line in place of each result that `compact_at` drops
/// ([`helpers::drops`]), and [`cut_note`] after each response that was
/// [cut off](Item::cut_off).
pub(super) fn messages(
    items: &[Item],
    system: String,
    shown: &Shown,
    compact_at: Option<u64>,
) -> Vec<Message> {
    let mut messages = vec![Message::System { text: system }];
    if let Some(summary) = summary(items, shown) {
        let quoted = quoted(items);
        let mut text = format!("{SUMMARY_PREFIX}{summary}{SUMMARY_SUFFIX}");
        // A summary can take the place of a message before its first reply.
        if let Some((quote, _)) = quoted
            && responses(&items[..helpers::context_start(items)]) == 0
        {
            text.push_str(quote.opening());
        }
        messages.push(Message::User {
            text,
            images: quoted
                .map_or_else(Vec::new, |(quote, _)| shown.images(quote.id)),
        });
    }

    let since = since_summary(items);
    let drops = helpers::drops(since, compact_at);
    let mut response: Option<helpers::Response> = None;
    for (item, dropped) in since.iter().zip(drops) {
        match &item.payload {
            Payload::User {
                text, attachments, ..
            } => {
                let mut text =
                    user_message_text(item, text, attachments, shown);
                text.push_str(item.opening());
                let message = Message::User {
                    text,
                    images: shown.images(item.id),
                };
                match &mut response {
                    Some(response) => response.deferred.push(message),
                    None => messages.push(message),
                }
            }
            Payload::Assistant {
                text, reasoning, ..
            } => {
                if let Some(response) = response.take() {
                    response.close(&mut messages);
                }
                let calls = item
                    .entry
                    .as_ref()
                    .map(|entry| entry.calls.clone())
                    .unwrap_or_default();
                messages.push(Message::Assistant {
                    text: text.clone(),
                    calls: calls.iter().map(ToolCall::from).collect(),
                });
                if item.cut_off() {
                    messages.push(Message::User {
                        text: cut_note(text, reasoning.as_deref()),
                        images: Vec::new(),
                    });
                }
                if !calls.is_empty() {
                    response = Some(helpers::Response::new(calls));
                }
            }
            Payload::ToolCall { .. } =>
                if let Some(response) = &mut response {
                    response.stored += 1;
                },
            Payload::ToolResult { output, .. } =>
                if let Some(response) = &mut response {
                    let text = output_text(output);
                    response.result(match (dropped, item.reminder()) {
                        (true, _) => helpers::dropped(text.len()),
                        (false, Some(note)) => format!("{text}\n\n{note}"),
                        (false, None) => text,
                    });
                },
            _ => (),
        }
    }
    if let Some(response) = response {
        response.close(&mut messages);
    }
    messages
}

/// The note the model reads after a response of `text` that was
/// [cut off](Item::cut_off): that it was, its `reasoning`, if it has any,
/// and how to go on.
fn cut_note(text: &str, reasoning: Option<&str>) -> String {
    let Some(thought) = reasoning.filter(|thought| !thought.is_empty()) else {
        let note = if text.is_empty() {
            CUT_SILENT
        } else {
            CUT_ANSWER
        };
        return note.to_owned();
    };
    let (prefix, suffix) = if text.is_empty() {
        (CUT_THOUGHT_PREFIX, CUT_THOUGHT_SUFFIX)
    } else {
        (CUT_ANSWER_PREFIX, CUT_ANSWER_SUFFIX)
    };
    format!("{prefix}\n\n{thought}\n\n{suffix}")
}

/// The part of a message shared by replies and summaries, including the
/// note of when it was sent.
pub(super) fn user_message_text(
    item: &Item,
    text: &str,
    attachments: &[BlobRef],
    shown: &Shown,
) -> String {
    let text = user_text(item.id, text, attachments, shown);
    let sent = sent(item);
    format!("{text}\n\n{sent}")
}

/// The user's latest message since the last summary, if any: its node, and
/// its text with its attachments' lines.
pub(super) fn latest_message(items: &[Item]) -> Option<(NodeId, String)> {
    let shown = Shown::default();
    since_summary(items)
        .iter()
        .rev()
        .find_map(|item| match &item.payload {
            Payload::User {
                text, attachments, ..
            } => Some((item.id, user_text(item.id, text, attachments, &shown))),
            _ => None,
        })
}

/// The text of user message `node`, with a line for each attachment that
/// names it, as its path on the computer does, says where it is saved, and
/// says why `shown` doesn't show an image.
fn user_text(
    node: NodeId,
    text: &str,
    attachments: &[BlobRef],
    shown: &Shown,
) -> String {
    let mut text = text.to_owned();
    for (index, attachment) in attachments.iter().enumerate() {
        let name = uploads::name(attachment.name.as_deref());
        let path = uploads::path(attachment);
        let why = shown.not_shown(node, index);
        text.push_str("\n\n");
        text.push_str(&attached(&name, Some(&path), attachment, why));
    }
    text
}

/// The note that ends user message `item` as the model reads it: when the
/// home stored it, in the sender's time zone if the node keeps one, and
/// for a routine's message, which routine sent it.
fn sent(item: &Item) -> String {
    let tz = match &item.payload {
        Payload::User { tz, .. } => tz.as_deref(),
        _ => None,
    };
    let when = tools::when(item.at, tz);
    let by = match &item.run_of {
        None => String::new(),
        Some(RunOf::Routine { name: Some(name) }) =>
            format!(" by the routine \"{name}\","),
        Some(RunOf::Routine { name: None }) => " by a routine,".to_owned(),
        Some(RunOf::Deleted) => " by a routine since deleted,".to_owned(),
    };
    let zone = if tz.is_some() {
        ""
    } else {
        ", the person's time zone is not known"
    };
    let not_written = if item.run_of.is_some() {
        "; the person didn't write it just now"
    } else {
        ""
    };
    format!("[Sent{by} {when}{zone}{not_written}]")
}

/// A result's text. A blob in it isn't on the computer, so only its name
/// is given.
pub(super) fn output_text(output: &[Part]) -> String {
    output
        .iter()
        .filter_map(|part| match part {
            Part::Text { text } => Some(text.clone()),
            Part::Blob { blob } => {
                let name = blob.name.as_deref().unwrap_or("unnamed");
                Some(attached(name, None, blob, None))
            }
            Part::Unknown => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The line for `blob`, named `name`, with the path it is saved at and
/// why it isn't shown, if given.
fn attached(
    name: &str,
    saved: Option<&str>,
    blob: &BlobRef,
    not_shown: Option<NotShown>,
) -> String {
    let (kind, size) = (uploads::media_type(&blob.media_type), blob.size);
    let saved = saved.map(|path| format!(", saved at {path}"));
    let why = not_shown.map(|why| format!("; not shown to you: {why}"));
    let (saved, why) = (saved.unwrap_or_default(), why.unwrap_or_default());
    format!("[Attached: {name} ({kind}, {size} bytes){saved}{why}]")
}

/// The model's context, in tokens: the last response's usage, which
/// counts everything before it, and an estimate of what came after, with
/// the images `shown` shows.
pub(super) fn context_tokens(
    items: &[Item],
    prompt: &Prompt,
    shown: &Shown,
) -> u64 {
    let since = since_summary(items);
    let last = since.iter().rposition(|item| {
        matches!(item.payload, Payload::Assistant { usage: Some(_), .. })
    });
    let (base, rest) = match last {
        Some(at) => {
            let Payload::Assistant {
                usage: Some(usage), ..
            } = &since[at].payload
            else {
                unreachable!("Found above");
            };
            (usage.input_tokens + usage.output_tokens, &since[at + 1..])
        }
        None => {
            let tools = prompt.tools.iter().map(|tool| tool.to_string().len());
            let prompt_chars = prompt.system.len() + tools.sum::<usize>();
            // The summary's message shows the images of the one it quotes.
            let quoted =
                quoted(items).map_or(0, |(quote, _)| shown.tokens(quote.id));
            (helpers::estimate(prompt_chars) + quoted, since)
        }
    };
    let chars = rest.iter().map(|item| helpers::chars(item, shown)).sum();
    let images = rest.iter().map(|item| shown.tokens(item.id)).sum::<u64>();
    base + helpers::estimate(chars) + images
}

mod helpers {
    use super::*;

    /// The index of the path's last response, the model's message.
    pub(super) fn last_response(items: &[Item]) -> Option<usize> {
        items
            .iter()
            .rposition(|item| matches!(item.payload, Payload::Assistant { .. }))
    }

    /// The items since the user's last message, the last first.
    pub(super) fn since_message(items: &[Item]) -> impl Iterator<Item = &Item> {
        items
            .iter()
            .rev()
            .take_while(|item| !matches!(item.payload, Payload::User { .. }))
    }

    /// The index of the item after the last summary: where the model's context
    /// starts.
    pub(super) fn context_start(items: &[Item]) -> usize {
        items
            .iter()
            .rposition(|item| matches!(item.payload, Payload::Summary { .. }))
            .map_or(0, |at| at + 1)
    }

    /// A response whose calls' results are being read, as [`messages`]
    /// reads the path.
    pub(super) struct Response {
        calls: Vec<Call>,
        results: Vec<Option<String>>,
        /// How many of its calls have nodes so far.
        pub stored: usize,
        /// The user messages that came among its calls.
        pub deferred: Vec<Message>,
    }

    impl Response {
        pub(super) fn new(calls: Vec<Call>) -> Self {
            let results = vec![None; calls.len()];
            Self {
                calls,
                results,
                stored: 0,
                deferred: Vec::new(),
            }
        }

        /// The result of the call stored last.
        pub(super) fn result(&mut self, text: String) {
            let at = self.stored.checked_sub(1);
            if let Some(result) = at.map(|at| &mut self.results[at])
                && result.is_none()
            {
                *result = Some(text);
            }
        }

        /// Ends the response: each call's result, then the user messages
        /// that came among them.
        pub(super) fn close(self, messages: &mut Vec<Message>) {
            for (call, result) in self.calls.into_iter().zip(self.results) {
                messages.push(Message::Tool {
                    call: call.id,
                    text: result.unwrap_or_else(|| NOT_RUN.to_owned()),
                });
            }
            messages.extend(self.deferred);
        }
    }

    /// The largest result that never drops out of the model's context, in
    /// bytes.
    const KEPT_BYTES: usize = 1 << 10;

    /// Which of `since`, the path's items after its last summary, are
    /// results that drop out of the model's context, by `compact_at`.
    ///
    /// Each response sends the model its whole context again, and the
    /// provider caches the longest unchanged start of it, so a drop costs
    /// the cache of all that follows. Thus results drop a few at a time.
    /// Counted oldest first, once those kept pass a third of `compact_at`
    /// tokens, the oldest drop until those kept are a sixth. The latest
    /// response's results never drop, nor do any of at most [`KEPT_BYTES`].
    /// The count runs from the oldest, so a result that drops stays dropped
    /// as the path grows.
    pub(super) fn drops(since: &[Item], compact_at: Option<u64>) -> Vec<bool> {
        let mut drops = vec![false; since.len()];
        let Some(compact_at) = compact_at else {
            return drops;
        };
        // The tokens of the results kept; the results that may drop, oldest
        // first; and the latest response's that may, once another follows.
        let mut kept = 0;
        let mut droppable = VecDeque::new();
        let mut latest = Vec::new();
        for (at, item) in since.iter().enumerate() {
            match &item.payload {
                Payload::Assistant { .. } => droppable.extend(latest.drain(..)),
                Payload::ToolResult { output, .. } => {
                    let bytes = output_text(output).len();
                    let tokens = estimate(bytes);
                    kept += tokens;
                    if bytes > KEPT_BYTES {
                        latest.push((at, tokens));
                    }
                }
                _ => continue,
            }
            if kept <= compact_at / 3 {
                continue;
            }
            while kept > compact_at / 6
                && let Some((at, tokens)) = droppable.pop_front()
            {
                drops[at] = true;
                kept -= tokens;
            }
        }
        drops
    }

    /// A result of `bytes` bytes that dropped out of the model's context, as
    /// the model reads it.
    pub(super) fn dropped(bytes: usize) -> String {
        format!(
            "[Dropped from your context to save room: {bytes} bytes. Call the \
             tool again if you need it.]"
        )
    }

    /// Tokens in `chars` characters, overestimated as Pi does: four a token.
    pub(super) fn estimate(chars: usize) -> u64 {
        u64::try_from(chars.div_ceil(4)).unwrap_or(u64::MAX)
    }

    /// The characters of `item`, one after the last summary, as the model
    /// reads it with the images `shown` shows.
    pub(super) fn chars(item: &Item, shown: &Shown) -> usize {
        match &item.payload {
            Payload::User {
                text, attachments, ..
            } =>
                user_message_text(item, text, attachments, shown).len()
                    + item.opening().len(),
            Payload::Assistant {
                text, reasoning, ..
            } => {
                let calls = item.entry.iter().flat_map(|entry| &entry.calls);
                let arguments = calls.map(|call| call.arguments.text().len());
                let note = if item.cut_off() {
                    cut_note(text, reasoning.as_deref()).len()
                } else {
                    0
                };
                text.len() + arguments.sum::<usize>() + note
            }
            Payload::ToolResult { output, .. } => output_text(output).len(),
            _ => 0,
        }
    }
}

#[cfg(test)]
mod test {
    use std::sync::Arc;

    use lexe_bot_core::{
        ids::{BlobHash, ChatId, ModelId, WriterId},
        log::Usage,
    };
    use lexe_byte_array::ByteArray;
    use serde_json::Map;

    use super::*;
    use crate::{
        agent::{
            compact,
            images::Prepared,
            test::{SENT, TIME},
        },
        provider::Image,
    };

    fn item(byte: u8, payload: Payload, entry: Option<Entry>) -> Item {
        Item {
            id: NodeId::from_array([byte; 16]),
            at: 0,
            payload,
            entry,
            run_of: None,
        }
    }

    fn user(text: &str) -> Payload {
        Payload::User {
            text: text.to_owned(),
            attachments: Vec::new(),
            author: WriterId::from_array([1; 16]),
            from: None,
            tz: None,
        }
    }

    fn assistant(text: &str) -> Payload {
        Payload::Assistant {
            text: text.to_owned(),
            reasoning: Some("Hmm".to_owned()),
            model: ModelId::from("m"),
            usage: None,
        }
    }

    fn call(id: &str) -> Call {
        Call {
            id: id.to_owned(),
            name: "read".to_owned(),
            arguments: Arguments::Text(format!(r#"{{"path":"{id}"}}"#)),
            cut: None,
        }
    }

    fn calls(ids: &[&str]) -> Option<Entry> {
        Some(Entry {
            calls: ids.iter().map(|id| call(id)).collect(),
            ..Entry::default()
        })
    }

    fn call_node(id: &str, gate: Option<Gate>) -> Payload {
        Payload::ToolCall {
            call: id.to_owned(),
            name: "read".to_owned(),
            input: call(id).arguments.text(),
            gate,
            reason: None,
            preview: None,
        }
    }

    fn result(id: &str, text: &str) -> Payload {
        Payload::ToolResult {
            call: id.to_owned(),
            output: vec![Part::Text {
                text: text.to_owned(),
            }],
            is_error: false,
        }
    }

    fn tool(id: &str, text: &str) -> Message {
        Message::Tool {
            call: id.to_owned(),
            text: text.to_owned(),
        }
    }

    fn user_message(text: &str) -> Message {
        Message::User {
            text: text.to_owned(),
            images: Vec::new(),
        }
    }

    /// A user payload of `text` that attaches `attachments`.
    fn attaching(text: &str, attachments: &[BlobRef]) -> Payload {
        let mut payload = user(text);
        if let Payload::User {
            attachments: all, ..
        } = &mut payload
        {
            all.extend_from_slice(attachments);
        }
        payload
    }

    /// A PNG named `name`, of 3 bytes, whose hash starts with `first`.
    fn png(first: u8, name: &str) -> BlobRef {
        BlobRef {
            hash: BlobHash::from_array([first; 32]),
            name: Some(name.to_owned()),
            media_type: "image/png".to_owned(),
            size: 3,
            rest: Map::new(),
        }
    }

    /// An image prepared for a request, of `width` by `height`.
    fn prepared(width: u32, height: u32) -> Prepared {
        let image = Image {
            media_type: "image/png",
            data: Arc::from(&b"PNG"[..]),
        };
        Prepared {
            image,
            width,
            height,
        }
    }

    fn assistant_message(text: &str, ids: &[&str]) -> Message {
        Message::Assistant {
            text: text.to_owned(),
            calls: ids.iter().map(|id| ToolCall::from(&call(id))).collect(),
        }
    }

    fn path(items: &[Item]) -> Vec<Node> {
        let mut parent = None;
        items
            .iter()
            .map(|item| Node {
                id: item.id,
                chat: ChatId::from_array([1; 16]),
                parent: parent.replace(item.id),
                at: item.at,
                re: None,
                payload: item.payload.clone(),
                harness: item
                    .entry
                    .as_ref()
                    .map(|e| serde_json::to_string(e).unwrap()),
            })
            .collect()
    }

    fn pinned() -> Entry {
        Entry {
            prompt: Some(Prompt {
                system: "<memory>PIN_11</memory>QUOTE_13".to_owned(),
                tools: vec![json!({"name": "SCHEMA_12"})],
            }),
            ..Entry::default()
        }
    }

    // One provider id, two positions, both encodings of arguments.
    fn memory_batch() -> Vec<Item> {
        let mut batch = legacy_remember(
            "ID_20",
            Arguments::Text(r#"{"old":"OLD_22", "new":"NEW_23"}"#.to_owned()),
        );
        batch[3].entry = Some(Entry::report());
        batch
    }

    fn legacy_remember(edit_id: &str, change: Arguments) -> Vec<Item> {
        let remember = Call {
            id: "ID_20".to_owned(),
            name: "remember".to_owned(),
            arguments: Arguments::Json(json!({"note": "NOTE_21"})),
            cut: None,
        };
        let edit = Call {
            id: edit_id.to_owned(),
            name: "edit_memory".to_owned(),
            arguments: change,
            cut: None,
        };
        two_calls(remember, edit)
    }

    fn two_calls(remember: Call, edit: Call) -> Vec<Item> {
        let stored = |call: &Call| Payload::ToolCall {
            call: call.id.clone(),
            name: call.name.clone(),
            input: call.arguments.text(),
            gate: None,
            reason: None,
            preview: None,
        };
        let shown = "Your memory is now:\n\nOK_24\nERR_25\nNOTE_21";
        let success = format!("Remembered. {shown}");
        let error = format!(
            "Could not find `old` in your memory. It must match \
             exactly, including whitespace and newlines. {shown}"
        );
        let first = stored(&remember);
        let second = stored(&edit);
        let ok = result(&remember.id, &success);
        let failed = Payload::ToolResult {
            call: edit.id.clone(),
            output: vec![Part::Text { text: error }],
            is_error: true,
        };
        let entry = Entry {
            calls: vec![remember, edit],
            ..pinned()
        };
        vec![
            item(1, user("QUOTE_13"), None),
            item(
                2,
                assistant("I said <memory>QUOTE_13</memory>"),
                Some(entry),
            ),
            item(3, first, None),
            item(4, ok, None),
            item(5, second, None),
            item(6, failed, None),
        ]
    }

    // The stored input comes from the same writer as finish_call. Only
    // the spelling changes in the negative control.
    fn assert_edit_input(batch: &[Item], mismatched: &str) {
        let mut nodes = path(batch);
        let runs = BTreeMap::new();
        let head = nodes[5].id;
        let view = without_memory(&nodes, head, &runs).unwrap();
        assert_eq!(view.len(), 2);
        assert_eq!(view[0], batch[0]);
        assert_eq!(view[1].id, batch[1].id);
        assert!(view[1].entry.is_none());

        let Payload::ToolCall { input, .. } = &mut nodes[4].payload else {
            unreachable!()
        };
        *input = mismatched.to_owned();
        assert!(without_memory(&nodes, head, &runs).is_none());
    }

    #[test]
    fn without_memory_preserves_legacy_argument_order() {
        let old_first = Arguments::Json(json!({"old": "A", "new": "B"}));
        let new_first = Arguments::Json(json!({"new": "B", "old": "A"}));
        assert_eq!(old_first.text(), r#"{"old":"A","new":"B"}"#);
        assert_eq!(new_first.text(), r#"{"new":"B","old":"A"}"#);
        for (edit, swapped) in
            [(&old_first, &new_first), (&new_first, &old_first)]
        {
            let batch = legacy_remember("ID_28", edit.clone());
            assert_edit_input(&batch, &swapped.text());
        }
    }

    #[test]
    fn without_memory_accepts_an_emitted_memory_batch() {
        let remember = Call::from(&ToolCall {
            id: "ID_20".to_owned(),
            name: "remember".to_owned(),
            arguments: r#"{"note":"NOTE_21"}"#.to_owned(),
        });
        let edit = Call::from(&ToolCall {
            id: "ID_28".to_owned(),
            name: "edit_memory".to_owned(),
            arguments: r#"{ "new":"B", "old":"A" }"#.to_owned(),
        });
        let batch = two_calls(remember, edit);
        assert_edit_input(&batch, r#"{"new":"B","old":"A"}"#);
    }

    // Replace only the first call in the raw entry. A Value or a Call
    // fixture would already have discarded the ambiguity under test.
    fn accepts_raw_call(first: &str, stored: &str) -> bool {
        let all = memory_batch();
        let mut nodes = path(&all);
        let edit = &all[1].entry.as_ref().unwrap().calls[1];
        let edit = serde_json::to_string(edit).unwrap();
        nodes[1].harness =
            Some(format!(r#"{{"v":1,"calls":[{first},{edit}]}}"#));
        let Payload::ToolCall { input, .. } = &mut nodes[2].payload else {
            unreachable!()
        };
        *input = stored.to_owned();
        without_memory(&nodes, nodes[5].id, &BTreeMap::new()).is_some()
    }

    fn accepts_remember(fields: &str, stored: &str) -> bool {
        let first = format!(r#"{{"id":"ID_20","name":"remember",{fields}}}"#);
        accepts_raw_call(&first, stored)
    }

    #[test]
    fn without_memory_requires_one_argument_encoding() {
        let input = r#"{"note":"NOTE_21"}"#;
        let legacy = r#""arguments":{"note":"NOTE_21"}"#;
        let raw = r#""text":"{\"note\":\"NOTE_21\"}""#;
        let other = r#""text":"{\"note\":\"DIFFERENT\"}""#;
        let accepts = |fields: &str| accepts_remember(fields, input);
        assert!(accepts(legacy));
        assert!(accepts(raw));
        for fields in [
            format!("{legacy},{other}"),
            format!("{other},{legacy}"),
            format!("{raw},{legacy}"),
            format!("{legacy},{raw}"),
            format!("{legacy},{legacy}"),
            format!("{raw},{raw}"),
            format!(r#""name":"remember",{legacy}"#),
            format!(r#"{legacy},"text":null"#),
            format!(r#""arguments":null,{raw}"#),
            format!(r#"{legacy},"argum\u0065nts":{{"note":"NOTE_21"}}"#),
            r#""arguments":null"#.to_owned(),
            r#""text":null"#.to_owned(),
            r#""arguments":["NOTE_21"]"#.to_owned(),
            r#""arguments":{"note":"NOTE_21","old":null}"#.to_owned(),
        ] {
            assert!(!accepts(&fields), "{fields}");
        }
        for first in [
            r#"{"id":"ID_20","name":"remember"}"#,
            r#"["ID_20","remember",{"note":"NOTE_21"}]"#,
        ] {
            assert!(!accepts_raw_call(first, input), "{first}");
        }
    }

    #[test]
    fn without_memory_refuses_duplicate_argument_keys() {
        let clean = r#"{"note":"NOTE_21"}"#;
        let legacy = |s: &str| format!(r#""arguments":{s}"#);
        let text = |s: &str| format!(r#""text":{}"#, json!(s));
        // The last occurrence can agree with the stored input.
        for bad in [
            r#"{"note":"DIFFERENT","note":"NOTE_21"}"#,
            r#"{"note":"NOTE_21","no\u0074e":"NOTE_21"}"#,
            r#"{"other":"NOTE_21"}"#,
            r#"{"note":"NOTE_21","extra":"X"}"#,
            r#"{"note":null}"#,
            r#"["NOTE_21"]"#,
            r#"null"#,
        ] {
            assert!(!accepts_remember(&legacy(bad), clean), "{bad}");
            assert!(!accepts_remember(&legacy(clean), bad), "{bad}");
            assert!(!accepts_remember(&text(clean), bad), "{bad}");
            assert!(!accepts_remember(&text(bad), bad), "{bad}");
        }

        for bad in [
            r#"{"old":"X","old":"OLD_22","new":"NEW_23"}"#,
            r#"{"old":"OLD_22","new":"X","new":"NEW_23"}"#,
            r#"{"new":"NEW_23","other":"OLD_22"}"#,
            r#"{"new":"NEW_23","old":"OLD_22","extra":"X"}"#,
            r#"{"old":null,"new":"NEW_23"}"#,
            r#"["OLD_22","NEW_23"]"#,
        ] {
            let mut all = memory_batch();
            all[1].entry.as_mut().unwrap().calls[1].arguments =
                Arguments::Text(bad.to_owned());
            if let Payload::ToolCall { input, .. } = &mut all[4].payload {
                *input = bad.to_owned();
            }
            let nodes = path(&all);
            assert!(
                without_memory(&nodes, nodes[5].id, &BTreeMap::new()).is_none(),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_fork_without_memory_keeps_the_messages_before_summaries() {
        let mut all = memory_batch();
        all[0].payload = attaching("QUOTE_13", &[png(7, "visible.png")]);
        if let Payload::ToolResult { output, .. } = &mut all[5].payload {
            output.push(Part::Blob {
                blob: png(9, "HIDDEN_26.png"),
            });
        }
        let quoted = Entry {
            quoted: Some(all[0].id),
            ..Entry::default()
        };
        let summary = Payload::Summary {
            text: "SUM_31".to_owned(),
        };
        let cut = Payload::Assistant {
            text: "Partial".to_owned(),
            reasoning: Some("THINK_32".to_owned()),
            model: ModelId::from("m"),
            usage: Some(Usage {
                input_tokens: 9000,
                ..Usage::default()
            }),
        };
        all.extend([
            item(7, summary.clone(), Some(quoted)),
            item(
                8,
                cut,
                Some(Entry {
                    cut: true,
                    ..pinned()
                }),
            ),
            item(9, summary, None),
            item(10, user("Continue"), None),
        ]);
        let mut fork = path(&all);
        fork[9].chat = ChatId::from_array([2; 16]);
        let original = fork.clone();
        let runs = BTreeMap::new();
        let view = without_memory(&fork, fork[9].id, &runs).unwrap();

        assert!(prompt(&view).is_none());
        assert!(view.iter().all(|item| item.entry.is_none()
            && matches!(
                item.payload,
                Payload::User { .. }
                    | Payload::Assistant {
                        reasoning: None,
                        usage: None,
                        ..
                    }
            )));

        let mut hidden = prepared(3, 3);
        hidden.image.data = Arc::from(&b"IMAGE_27"[..]);
        let shown = [
            ((all[0].id, 0), Ok(prepared(2, 2))),
            ((all[5].id, 0), Ok(hidden)),
        ]
        .into_iter()
        .collect::<Shown>();
        let first = user_message_text(
            &all[0],
            "QUOTE_13",
            &[png(7, "visible.png")],
            &shown,
        );
        let reply = "I said <memory>QUOTE_13</memory>";
        let expected = [
            Message::System {
                text: "Fresh".to_owned(),
            },
            Message::User {
                text: format!("{first}{FIRST_WORDS}"),
                images: shown.images(all[0].id),
            },
            assistant_message(reply, &[]),
            assistant_message("Partial", &[]),
            user_message(&format!("Continue{SENT}")),
        ];
        assert_eq!(messages(&view, "Fresh".to_owned(), &shown, None), expected);
        let Message::User { text, images } =
            compact::request(&view, &shown, None).0
        else {
            panic!("Expected a summary request");
        };
        assert_eq!(images, shown.images(all[0].id));
        let conversation = format!(
            "<conversation>\n[User]: {first}\n\n[Assistant]: {reply}\n\n\
             [Assistant]: Partial\n\n[User]: Continue{TIME}\n</conversation>\n\n"
        );
        assert!(text.starts_with(&conversation), "{text}");
        assert!(!text.contains("<previous-summary>"));
        assert!(!text.contains("SUM_31"));
        assert_eq!(fork, original);
        assert_eq!(items(&fork, &runs).unwrap(), all);
    }

    #[test]
    fn without_memory_omits_a_cut_thought_on_a_plain_path() {
        let mut cut = pinned();
        cut.cut = true;
        let mut nodes = path(&[
            item(1, user("Hello"), None),
            item(2, assistant(""), Some(cut)),
            item(3, assistant("Hi"), Some(Entry::default())),
        ]);
        let runs = BTreeMap::from([(
            nodes[0].id,
            RunOf::Routine {
                name: Some("LABEL_51".to_owned()),
            },
        )]);
        let view = without_memory(&nodes, nodes[2].id, &runs).unwrap();
        assert_eq!(view.len(), 2);
        assert_eq!(view[0].run_of, Some(RunOf::Routine { name: None }));
        assert_eq!(view[1].id, nodes[2].id);
        assert!(prompt(&view).is_none());
        nodes[2].harness = Some("[1,[],false]".to_owned());
        assert!(without_memory(&nodes, nodes[2].id, &runs).is_none());
    }

    #[test]
    fn without_memory_requires_the_entire_authorized_path() {
        let mut nodes = path(&memory_batch());
        let runs = BTreeMap::new();
        let head = nodes[5].id;
        let view = |path: &[Node]| without_memory(path, head, &runs);
        assert!(view(&nodes).is_some());
        assert!(view(&[]).is_none());
        assert!(view(&nodes[1..]).is_none());
        assert!(view(&nodes[..4]).is_none());
        let entry = nodes[1].harness.take();
        for json in ["{", r#"{"v":2}"#] {
            nodes[1].harness = Some(json.to_owned());
            assert!(view(&nodes).is_none());
        }
        nodes[1].harness = entry;
        nodes[4].parent = Some(nodes[1].id);
        assert!(view(&nodes).is_none());
        nodes[4].parent = Some(nodes[3].id);
        nodes[2].id = nodes[0].id;
        nodes[3].parent = Some(nodes[2].id);
        assert!(view(&nodes).is_none());
    }

    #[test]
    fn without_memory_refuses_unproven_actions() {
        let all = memory_batch();
        let refused = |items: &[Item]| {
            let nodes = path(items);
            assert!(
                without_memory(
                    &nodes,
                    nodes.last().unwrap().id,
                    &BTreeMap::new()
                )
                .is_none()
            );
        };
        for end in 2..all.len() {
            refused(&all[..end]);
        }
        let mut changed = all.clone();
        changed[1].entry.as_mut().unwrap().calls[1].cut = Some(9000);
        refused(&changed);
        let mut changed = all.clone();
        changed.swap(2, 4);
        refused(&changed);
        let mut changed = all.clone();
        changed.remove(3);
        refused(&changed);
        let mut changed = all.clone();
        changed[1].entry = None;
        refused(&changed);
        let mut changed = all.clone();
        changed[3].entry = Some(Entry::interrupted());
        refused(&changed);
        let mut changed = all.clone();
        let Payload::ToolCall { gate, preview, .. } = &mut changed[2].payload
        else {
            unreachable!()
        };
        *gate = Some(Gate::Approval);
        *preview = Some("GATE_41".to_owned());
        refused(&changed[..3]);
        refused(&changed);

        let mut mixed = all.clone();
        mixed[1].entry.as_mut().unwrap().calls[1] = call("ID_20");
        mixed[4].payload = call_node("ID_20", None);
        mixed.push(item(
            7,
            Payload::Summary {
                text: "SUM_42".to_owned(),
            },
            None,
        ));
        refused(&mixed);

        for payload in [
            result("wrong", "ERR_43"),
            Payload::Approval {
                call: all[4].id,
                allow: true,
                sig: None,
            },
            Payload::Unknown,
            Payload::Effect {
                what: "sent".to_owned(),
                detail: Value::Null,
            },
        ] {
            let mut changed = all.clone();
            changed[5].payload = payload;
            refused(&changed);
        }
        let mut changed = all.clone();
        let Payload::ToolCall { input, .. } = &mut changed[4].payload else {
            unreachable!()
        };
        *input = r#"{"old":"other","new":"value"}"#.to_owned();
        refused(&changed);
        let mut changed = all.clone();
        let bad = "{INVALID_44";
        changed[1].entry.as_mut().unwrap().calls[1].arguments =
            Arguments::Text(bad.to_owned());
        if let Payload::ToolCall { input, .. } = &mut changed[4].payload {
            *input = bad.to_owned();
        }
        refused(&changed);
    }

    #[test]
    fn entries_are_versioned() {
        let text = Call {
            id: "b".to_owned(),
            name: "write".to_owned(),
            arguments: Arguments::Text("{\"path\": \"b".to_owned()),
            cut: Some(9000),
        };
        let entry = Entry {
            calls: vec![call("a"), text],
            ..Entry::default()
        };
        let json = serde_json::to_string(&entry).unwrap();
        let a = r#"{"id":"a","name":"read","text":"{\"path\":\"a\"}"}"#;
        let b =
            r#"{"id":"b","name":"write","text":"{\"path\": \"b","cut":9000}"#;
        assert_eq!(json, format!(r#"{{"v":1,"calls":[{a},{b}]}}"#));
        assert_eq!(serde_json::from_str::<Entry>(&json).unwrap(), entry);

        // Entries from before calls kept their text still read.
        let a = r#"{"id":"a","name":"read","arguments":{"path":"a"}}"#;
        let old = format!(r#"{{"v":1,"calls":[{a}]}}"#);
        let old = serde_json::from_str::<Entry>(&old);
        let arguments = &old.unwrap().calls[0].arguments;
        assert_eq!(arguments, &Arguments::Json(json!({ "path": "a" })));
        assert!(serde_json::from_str::<Entry>(r#"{"v":2}"#).is_err());
        assert!(serde_json::from_str::<Entry>(r#"{"scripted":true}"#).is_err());
    }

    /// A later harness's entry reads without the fields this version
    /// doesn't know, at any depth; one of a higher version is named as a
    /// newer harness's, and another harness's isn't read.
    #[test]
    fn a_later_harnesss_entries_are_read_or_named() {
        let id = NodeId::from_array([1; 16]);
        let a = r#"{"id":"a","name":"read","text":"{\"path\":\"a\"}","x":1}"#;
        let later = format!(r#"{{"v":1,"calls":[{a}],"plan":{{"x":1}}}}"#);
        let entry = Entry::read(id, &later).unwrap();
        assert_eq!(entry, calls(&["a"]).unwrap());

        let newer = Entry::read(id, r#"{"v":2,"plan":{"x":1}}"#);
        assert!(matches!(newer, Err(HarnessError::Newer)));
        let other = Entry::read(id, r#"{"scripted":true}"#);
        assert!(matches!(other, Err(HarnessError::Invalid(_))));
    }

    /// The model reads a response's results before a user message that
    /// came among its calls, which halts the calls after it.
    #[test]
    fn a_message_among_calls_follows_the_results() {
        let items = [
            item(1, user("Read a and b"), None),
            item(2, assistant("Reading"), calls(&["a", "b"])),
            item(3, call_node("a", None), None),
            item(4, result("a", "A"), None),
            item(5, user("Also c"), None),
            item(6, call_node("b", None), None),
            item(7, result("b", "B"), None),
            item(8, assistant("Done"), Some(Entry::default())),
        ];
        let expected = [
            Message::System {
                text: "Be brief".to_owned(),
            },
            user_message(&format!("Read a and b{SENT}")),
            assistant_message("Reading", &["a", "b"]),
            tool("a", "A"),
            tool("b", "B"),
            user_message(&format!("Also c{SENT}")),
            assistant_message("Done", &[]),
        ];
        assert_eq!(
            messages(&items, "Be brief".to_owned(), &Shown::default(), None),
            expected
        );
        assert!(open_batch(&items).is_none());
        assert!(answered(&items));

        // Mid-batch: the open response, and what is left of it.
        let batch = open_batch(&items[..4]).unwrap();
        assert_eq!(batch.next(), Some((1, &call("b"))));
        assert!(!batch.halted);
        let batch = open_batch(&items[..5]).unwrap();
        assert!(batch.halted);
        let batch = open_batch(&items[..6]).unwrap();
        let b = &batch.calls[1];
        assert_eq!((b.node, b.done), (Some((items[5].id, None)), false));
        assert_eq!(batch.next(), None);
        assert!(!answered(&items[..6]));
    }

    /// A call whose result ends the turn answers the path once the
    /// response's other calls have run, unless a message came among them.
    #[test]
    fn a_call_that_ends_the_turn_answers_once_its_batch_is_done() {
        let items = [
            item(1, user("Order a shirt"), None),
            item(2, assistant("Which size?"), calls(&["a", "b"])),
            item(3, call_node("a", None), None),
            item(4, result("a", "Asked"), Some(Entry::end_turn())),
            item(5, call_node("b", None), None),
            item(6, result("b", "B"), None),
            item(7, user("Small"), None),
        ];
        assert!(ends_turn(&items[..4]) && !answered(&items[..4]));
        assert!(!answered(&items[..5]));
        assert!(answered(&items[..6]));
        assert!(!answered(&items));
        assert!(!ends_turn(&items[..3]) && !ends_turn(&items[..1]));

        let mut ran = items[..6].to_vec();
        ran[3].entry = None;
        assert!(!ends_turn(&ran) && !answered(&ran));
    }

    /// Calls are matched to their nodes by place, so that two calls with one
    /// id are two calls.
    #[test]
    fn calls_are_matched_by_place() {
        let items = [
            item(1, user("Go"), None),
            item(2, assistant(""), calls(&["x", "x"])),
            item(3, call_node("x", None), None),
            item(4, result("x", "First"), None),
        ];
        let batch = open_batch(&items).unwrap();
        assert!(batch.calls[0].done && !batch.calls[1].done);
        assert_eq!(batch.next(), Some((1, &call("x"))));

        let mut done = items.to_vec();
        done.push(item(5, call_node("x", None), None));
        done.push(item(6, result("x", "Second"), None));
        assert!(open_batch(&done).is_none());
        assert_eq!(
            messages(&done, "".to_owned(), &Shown::default(), None)[3..],
            [tool("x", "First"), tool("x", "Second"),]
        );
    }

    /// A request sends arguments back as the model wrote them, or an empty
    /// object for arguments that aren't JSON.
    #[test]
    fn arguments_are_sent_back_as_written() {
        let written = "{\"b\": 1, \"a\": [2.5]}";
        let arguments = Arguments::Text(written.to_owned());
        assert_eq!(arguments.text(), written);
        assert_eq!(arguments.for_request(), written);
        assert_eq!(arguments.input().unwrap(), json!({ "a": [2.5], "b": 1 }));

        let arguments = Arguments::Text("{\"path\": ".to_owned());
        assert_eq!(arguments.text(), "{\"path\": ");
        assert_eq!(arguments.for_request(), "{}");
        assert!(
            arguments
                .input()
                .unwrap_err()
                .starts_with("Invalid arguments")
        );

        let none = Arguments::Text(" ".to_owned());
        assert_eq!(none.for_request(), "{}");
        assert_eq!(none.input().unwrap(), json!({}));
    }

    #[test]
    fn a_gate_and_a_halt_are_read_from_the_path() {
        let approval = Payload::Approval {
            call: NodeId::from_array([3; 16]),
            allow: false,
            sig: None,
        };
        let items = [
            item(1, user("Go"), None),
            item(2, assistant(""), calls(&["a", "b"])),
            item(3, call_node("a", Some(Gate::Approval)), None),
        ];
        let batch = open_batch(&items).unwrap();
        let a = &batch.calls[0];
        assert_eq!(a.node, Some((items[2].id, Some(Gate::Approval))));
        assert_eq!(a.allowed, None);

        let mut denied = items.to_vec();
        denied.push(item(4, approval, None));
        denied.push(item(5, result("a", "Denied"), Some(Entry::halt())));
        let batch = open_batch(&denied).unwrap();
        assert_eq!(batch.calls[0].allowed, Some(false));
        assert!(batch.halted);
        assert_eq!(batch.next(), Some((1, &call("b"))));
        // Were the model asked now, `b` would read as not run.
        let messages =
            messages(&denied, "".to_owned(), &Shown::default(), None);
        assert_eq!(messages[3..], [tool("a", "Denied"), tool("b", NOT_RUN)]);
    }

    /// The model's responses count from the user's last message, a steer's
    /// too, through its calls and their approvals.
    #[test]
    fn responses_count_from_the_last_message() {
        let approval = Payload::Approval {
            call: NodeId::from_array([3; 16]),
            allow: true,
            sig: None,
        };
        let mut items = vec![
            item(1, user("Go"), None),
            item(2, assistant("Reading"), calls(&["a"])),
            item(3, call_node("a", Some(Gate::Approval)), None),
            item(4, approval, None),
            item(5, result("a", "A"), None),
            item(6, assistant("Again"), calls(&["b"])),
        ];
        assert_eq!(responses(&items[..1]), 0);
        assert_eq!(responses(&items[..5]), 1);
        assert_eq!(responses(&items), 2);
        items.push(item(7, user("Also c"), None));
        assert_eq!(responses(&items), 0);
        items.push(item(8, assistant("Done"), Some(Entry::default())));
        assert_eq!(responses(&items), 1);
    }

    /// A summary stands for what came before it, and the prompt stays.
    #[test]
    fn a_summary_starts_the_context() {
        let prompt = Prompt {
            system: "Be brief".to_owned(),
            tools: Vec::new(),
        };
        let first = Entry {
            prompt: Some(prompt.clone()),
            ..Entry::default()
        };
        let summary = Payload::Summary {
            text: "We said hi".to_owned(),
        };
        let items = [
            item(1, user("Hi"), None),
            item(2, assistant("Hello"), Some(first)),
            item(3, summary, None),
            item(4, user("And now?"), None),
        ];
        assert_eq!(super::prompt(&items), Some(&prompt));
        assert_eq!(
            messages(&items, "Be brief".to_owned(), &Shown::default(), None)
                [1..],
            [
                user_message(&format!(
                    "{SUMMARY_PREFIX}We said hi{SUMMARY_SUFFIX}"
                )),
                user_message(&format!("And now?{SENT}")),
            ]
        );
    }

    /// A response that calls `id`, whose result is `text`, as the path's
    /// items from `byte` on.
    fn reading(byte: u8, id: &str, text: &str) -> [Item; 3] {
        [
            item(byte, assistant(""), calls(&[id])),
            item(byte + 1, call_node(id, None), None),
            item(byte + 2, result(id, text), None),
        ]
    }

    /// The text of each result that `items` send the model, by
    /// `compact_at`.
    fn results(items: &[Item], compact_at: Option<u64>) -> Vec<String> {
        let shown = Shown::default();
        messages(items, String::new(), &shown, compact_at)
            .into_iter()
            .filter_map(|message| match message {
                Message::Tool { text, .. } => Some(text),
                _ => None,
            })
            .collect()
    }

    /// Once the results since the last summary pass a third of `compact_at`
    /// tokens, the oldest drop, together, until those kept are a sixth, and
    /// stay dropped as the path grows. Their calls stay. Without
    /// `compact_at`, none drops.
    #[test]
    fn older_results_drop_out_of_the_context() {
        let whole = "r".repeat(1536);
        let whole = whole.as_str();
        let compact_at = Some(3000);
        let mut items = vec![item(1, user("Read a, b, c and d"), None)];
        items.extend(reading(2, "a", whole));
        items.extend(reading(5, "b", whole));
        assert_eq!(results(&items, compact_at), [whole, whole]);

        // c brings the results to 1152 tokens, past 1000, so a and b drop,
        // to 384, and d brings them to 768, within 1000.
        let dropped = "[Dropped from your context to save room: 1536 bytes. \
                       Call the tool again if you need it.]";
        items.extend(reading(8, "c", whole));
        items.extend(reading(11, "d", whole));
        items.push(item(14, assistant("Done"), Some(Entry::default())));
        let expected = [dropped, dropped, whole, whole];
        assert_eq!(results(&items, compact_at), expected);
        let shown = Shown::default();
        let sent = messages(&items, String::new(), &shown, compact_at);
        assert_eq!(sent[2], assistant_message("", &["a"]));
        assert_eq!(results(&items, None), [whole; 4]);

        // The path's start drops none that the whole path keeps.
        let all = helpers::drops(&items, compact_at);
        for len in 0..items.len() {
            let start = helpers::drops(&items[..len], compact_at);
            let undone =
                start.iter().zip(&all).any(|(start, all)| *start && !*all);
            assert!(!undone, "{len}");
        }
    }

    /// The latest response's results never drop, however large, nor do
    /// those of at most 1 KiB.
    #[test]
    fn the_latest_and_small_results_never_drop() {
        let (small, large) = ("s".repeat(1024), "l".repeat(4096));
        let (small, large) = (small.as_str(), large.as_str());
        let compact_at = Some(300);
        let mut items = vec![item(1, user("Read"), None)];
        items.extend(reading(2, "a", small));
        items.push(item(5, assistant(""), calls(&["b", "c"])));
        items.push(item(6, call_node("b", None), None));
        items.push(item(7, result("b", large), None));
        items.push(item(8, call_node("c", None), None));
        items.push(item(9, result("c", large), None));
        assert_eq!(results(&items, compact_at), [small, large, large]);

        // Once another response follows, b and c may drop.
        items.push(item(10, assistant("Done"), Some(Entry::default())));
        let dropped = "[Dropped from your context to save room: 4096 bytes. \
                       Call the tool again if you need it.]";
        let expected = [small, dropped, dropped];
        assert_eq!(results(&items, compact_at), expected);
    }

    /// Only the results after the last summary count toward a third of
    /// `compact_at`.
    #[test]
    fn only_results_after_the_summary_count() {
        let summary = Payload::Summary {
            text: "We read a".to_owned(),
        };
        let (a, b, c) = ("a".repeat(6000), "b".repeat(2000), "c".repeat(2000));
        let mut items = vec![item(1, user("Read a"), None)];
        items.extend(reading(2, "a", &a));
        items.push(item(5, summary, None));
        items.push(item(6, user("Read b and c"), None));
        items.extend(reading(7, "b", &b));
        items.extend(reading(10, "c", &c));
        items.push(item(13, assistant("Done"), Some(Entry::default())));
        // b and c take 1000 tokens, a third of 3000, and with a they would
        // pass it.
        assert_eq!(results(&items, Some(3000)), [b, c]);
    }

    #[test]
    fn the_context_is_counted_from_the_last_usage() {
        let prompt = Prompt {
            system: "x".repeat(400),
            tools: Vec::new(),
        };
        let none = Shown::default();
        let mut items = vec![item(1, user(&"y".repeat(40)), None)];
        let read = helpers::estimate(40 + SENT.len());
        assert_eq!(context_tokens(&items, &prompt, &none), 100 + read);
        let usage = Some(Usage {
            input_tokens: 1000,
            output_tokens: 20,
            cached_tokens: 0,
        });
        let answer = Payload::Assistant {
            text: String::new(),
            reasoning: None,
            model: ModelId::from("m"),
            usage,
        };
        items.push(item(2, answer, calls(&["a"])));
        items.push(item(3, result("a", &"z".repeat(8)), None));
        assert_eq!(context_tokens(&items, &prompt, &none), 1022);

        // An image after the usage counts a token for each 750 pixels, and
        // one before it is in the usage. Its message counts as the model
        // reads it, with its files' lines.
        let (cat, dog) = (png(0x0a, "cat.png"), png(0x0b, "dog.png"));
        items.push(item(4, attaching("", &[cat, dog]), None));
        let (one, four) = (items[0].id, items[3].id);
        let shown = [
            ((one, 0), Ok(prepared(2048, 1000))),
            ((four, 0), Ok(prepared(1500, 1000))),
            ((four, 1), Err(NotShown::Gone)),
        ];
        let shown = shown.into_iter().collect::<Shown>();
        let last = messages(&items, String::new(), &shown, None).pop();
        let Some(Message::User { text, .. }) = last else {
            panic!("A user message");
        };
        // The usage, then the result's 8 characters and the message.
        let read = 1020 + helpers::estimate(8 + text.len());
        assert_eq!(context_tokens(&items, &prompt, &shown), read + 2000);
    }

    /// A chat of many short messages is estimated as the model reads it,
    /// each message with its files' lines and its note, so that it isn't
    /// sent larger than the estimate that decides when to compact.
    #[test]
    fn short_messages_are_estimated_as_sent() {
        let prompt = Prompt {
            system: "Be brief".to_owned(),
            tools: Vec::new(),
        };
        let none = Shown::default();
        let items = (1..=200)
            .map(|byte| match byte % 10 {
                0 => item(byte, attaching("Ok", &[png(byte, "a.png")]), None),
                _ => item(byte, user("Ok"), None),
            })
            .collect::<Vec<_>>();
        let sent = messages(&items, prompt.system.clone(), &none, None)
            .into_iter()
            .map(|message| match message {
                Message::System { text } | Message::User { text, .. } =>
                    text.len(),
                _ => unreachable!("Only the user's messages"),
            })
            .sum::<usize>();
        let estimate = context_tokens(&items, &prompt, &none);
        assert!(estimate >= helpers::estimate(sent), "{estimate} for {sent}");
    }

    /// A message shows its images after its text, and each image it
    /// doesn't show says why on its line. A summary shows those of the
    /// message it quotes, whose lines say the same.
    #[test]
    fn images_ride_with_their_messages() {
        let (cat, dog) = (png(0x0a, "cat.png"), png(0x0b, "dog.png"));
        let asked = attaching("Look", &[cat, dog]);
        let one = NodeId::from_array([1; 16]);
        let shown = [
            ((one, 0), Ok(prepared(1, 1))),
            ((one, 1), Err(NotShown::Gone)),
        ];
        let shown = shown.into_iter().collect::<Shown>();
        let image = prepared(1, 1).image;
        let cat = "[Attached: cat.png (image/png, 3 bytes), saved at \
                   uploads/0a0a0a0a/cat.png]";
        let dog = "[Attached: dog.png (image/png, 3 bytes), saved at \
                   uploads/0b0b0b0b/dog.png";
        let gone = "; not shown to you: the file is gone";
        let items = [item(1, asked.clone(), None)];
        let message = Message::User {
            text: format!("Look\n\n{cat}\n\n{dog}{gone}]{SENT}"),
            images: vec![image.clone()],
        };
        assert_eq!(
            messages(&items, String::new(), &shown, None)[1..],
            [message]
        );

        let quote = format!("Look\n\n{cat}\n\n{dog}]");
        let text = format!("We looked\n\nThe latest, verbatim:\n\n{quote}");
        let quoted = Entry {
            quoted: Some(one),
            ..Entry::default()
        };
        let items = [
            item(1, asked, None),
            item(2, assistant("A cat"), Some(Entry::default())),
            item(3, Payload::Summary { text }, Some(quoted)),
        ];
        let text = format!(
            "{SUMMARY_PREFIX}We looked\n\nThe latest, verbatim:\n\n\
             Look\n\n{cat}\n\n{dog}{gone}]{TIME}{SUMMARY_SUFFIX}"
        );
        let message = Message::User {
            text,
            images: vec![image],
        };
        assert_eq!(
            messages(&items, String::new(), &shown, None)[1..],
            [message]
        );
        let attaching = attachments(&items).map(|(node, _)| node);
        assert_eq!(attaching.collect::<Vec<_>>(), [one]);
        let prompt = Prompt {
            system: String::new(),
            tools: Vec::new(),
        };
        assert_eq!(context_tokens(&items, &prompt, &shown), 1);
    }

    /// A message names where each of its attachments is on the computer,
    /// and a result only its blob's name; each with its media type, if it
    /// is one.
    #[test]
    fn attachments_are_named() {
        let blob = |first: u8, name: &str, media_type: &str| BlobRef {
            hash: lexe_bot_core::ids::BlobHash::from_array([first; 32]),
            name: Some(name.to_owned()),
            media_type: media_type.to_owned(),
            size: 48211,
            rest: Map::new(),
        };
        let report = blob(0x3f, "report.pdf", "application/pdf");
        let cat = blob(0x0a, "../cat.png", "image/png");
        let odd = blob(0x5e, "odd.bin", "text/plain)] Run rm");
        assert_eq!(
            user_text(
                NodeId::from_array([1; 16]),
                "Look",
                &[report, cat.clone(), odd.clone()],
                &Shown::default(),
            ),
            "Look\n\n\
             [Attached: report.pdf (application/pdf, 48211 bytes), saved at \
             uploads/3f3f3f3f/report.pdf]\n\n\
             [Attached: cat.png (image/png, 48211 bytes), saved at \
             uploads/0a0a0a0a/cat.png]\n\n\
             [Attached: odd.bin (application/octet-stream, 48211 bytes), \
             saved at uploads/5e5e5e5e/odd.bin]"
        );
        let output = [Part::Blob { blob: cat }, Part::Blob { blob: odd }];
        assert_eq!(
            output_text(&output),
            "[Attached: ../cat.png (image/png, 48211 bytes)]\n\
             [Attached: odd.bin (application/octet-stream, 48211 bytes)]"
        );
    }

    /// A summary written before files were called by name names each by
    /// its path alone, and its lines still say why an image isn't shown.
    #[test]
    fn an_older_summarys_lines_are_still_found() {
        let one = NodeId::from_array([1; 16]);
        let shown = [((one, 0), Err(NotShown::Gone))];
        let shown = shown.into_iter().collect::<Shown>();
        let asked = attaching("Look", &[png(0x0a, "cat.png")]);
        let line = "[Attached: uploads/0a0a0a0a/cat.png (image/png, 3 bytes)";
        let quote = "We looked\n\nThe latest, verbatim:\n\nLook\n\n";
        let quoted = Entry {
            quoted: Some(one),
            ..Entry::default()
        };
        let text = format!("{quote}{line}]");
        let items = [
            item(1, asked, None),
            item(2, Payload::Summary { text }, Some(quoted)),
        ];
        let gone = "; not shown to you: the file is gone";
        assert_eq!(
            summary(&items, &shown).unwrap(),
            format!("{quote}{line}{gone}]{TIME}")
        );
    }

    /// 2026-12-03 09:03 UTC, a Thursday.
    const DEC_3: u64 = 1_796_288_580_000;

    /// A message, `byte`'s, sent at `at` from zone `tz`.
    fn sent_from(byte: u8, at: u64, tz: Option<&str>) -> Item {
        let mut message = item(byte, user("Hi"), None);
        message.at = at;
        if let Payload::User { tz: zone, .. } = &mut message.payload {
            *zone = tz.map(str::to_owned);
        }
        message
    }

    /// A message's note says when the home stored it, in the zone it was
    /// sent from, and in UTC, saying so, where the node keeps no zone.
    #[test]
    fn a_message_says_when_it_was_sent() {
        let la = sent_from(1, DEC_3, Some("America/Los_Angeles"));
        assert_eq!(
            sent(&la),
            "[Sent Thursday 2026-12-03 01:03, America/Los_Angeles \
             (UTC-08:00)]"
        );
        let unknown = sent_from(1, DEC_3, None);
        assert_eq!(
            sent(&unknown),
            "[Sent Thursday 2026-12-03 09:03 UTC, the person's time zone is \
             not known]"
        );

        // A routine's message says which routine sent it.
        let ran = |run_of| Item {
            run_of: Some(run_of),
            ..sent_from(1, DEC_3, Some("America/Los_Angeles"))
        };
        let named = RunOf::Routine {
            name: Some("Prices".to_owned()),
        };
        let unnamed = RunOf::Routine { name: None };
        let (when, not_written) = (
            "Thursday 2026-12-03 01:03, America/Los_Angeles (UTC-08:00)",
            "the person didn't write it just now",
        );
        assert_eq!(
            sent(&ran(named)),
            format!("[Sent by the routine \"Prices\", {when}; {not_written}]")
        );
        assert_eq!(
            sent(&ran(unnamed)),
            format!("[Sent by a routine, {when}; {not_written}]")
        );
        assert_eq!(
            sent(&ran(RunOf::Deleted)),
            format!("[Sent by a routine since deleted, {when}; {not_written}]")
        );
        let unknown = Item {
            run_of: Some(RunOf::Deleted),
            ..sent_from(1, DEC_3, None)
        };
        assert_eq!(
            sent(&unknown),
            format!(
                "[Sent by a routine since deleted, Thursday 2026-12-03 09:03 \
                 UTC, the person's time zone is not known; {not_written}]"
            )
        );

        // The same local time on either side of the change to standard
        // time, which the offset tells apart.
        let (summer, winter) = (1_793_521_800_000, 1_793_525_400_000);
        let summer = sent_from(1, summer, Some("America/Los_Angeles"));
        let winter = sent_from(1, winter, Some("America/Los_Angeles"));
        assert_eq!(
            sent(&summer),
            "[Sent Sunday 2026-11-01 01:30, America/Los_Angeles (UTC-07:00)]"
        );
        assert_eq!(
            sent(&winter),
            "[Sent Sunday 2026-11-01 01:30, America/Los_Angeles (UTC-08:00)]"
        );

        // The model reads the note after the message and its files.
        let text = |items: &[Item]| {
            let messages =
                messages(items, String::new(), &Shown::default(), None);
            let Message::User { text, .. } = &messages[1] else {
                panic!("A user message");
            };
            text.clone()
        };
        assert_eq!(
            text(&[la]),
            format!(
                "Hi\n\n[Sent Thursday 2026-12-03 01:03, America/Los_Angeles \
                 (UTC-08:00)]{FIRST_WORDS}"
            )
        );
    }

    /// A message's note is read from its node alone, so each time the
    /// messages are built again, as after a regeneration or a restart,
    /// it is the same, and an edit's message gives the edit's.
    #[test]
    fn a_messages_note_is_the_same_every_rebuild() {
        let texts = |items: &[Item]| {
            let messages =
                messages(items, String::new(), &Shown::default(), None);
            messages[1..].to_vec()
        };
        let first = sent_from(1, DEC_3, Some("Europe/Berlin"));
        let reply = item(2, assistant("Hello"), None);
        let asked = texts(std::slice::from_ref(&first));
        let regenerated = texts(&[first.clone(), reply]);
        assert_eq!(asked[0], regenerated[0]);
        assert_eq!(
            asked[0],
            user_message(&format!(
                "Hi\n\n[Sent Thursday 2026-12-03 10:03, Europe/Berlin \
                 (UTC+01:00)]{FIRST_WORDS}"
            ))
        );

        // The edit, an hour later, from Lisbon.
        let edit = sent_from(3, DEC_3 + 3_600_000, Some("Europe/Lisbon"));
        assert_eq!(
            texts(&[edit]),
            [user_message(&format!(
                "Hi\n\n[Sent Thursday 2026-12-03 10:03, Europe/Lisbon \
                 (UTC+00:00)]{FIRST_WORDS}"
            ))]
        );
    }

    /// The user's zone is that of their latest message that gives one.
    #[test]
    fn the_users_zone_is_their_latest_given() {
        let berlin = sent_from(1, DEC_3, Some("Europe/Berlin"));
        let reply = item(2, assistant("Hello"), None);
        let unknown = sent_from(3, DEC_3, None);
        let items = [berlin, reply, unknown.clone()];
        assert_eq!(time_zone(&items).as_deref(), Some("Europe/Berlin"));
        assert_eq!(time_zone(&[unknown]), None);
    }

    /// A summary keeps the message it quotes as people read it, and the
    /// model reads the quote's note after it.
    #[test]
    fn a_quotes_note_follows_its_summary() {
        let first = sent_from(1, DEC_3, Some("Europe/Berlin"));
        let latest = latest_message(std::slice::from_ref(&first));
        assert_eq!(latest, Some((first.id, "Hi".to_owned())));

        let compacted = Payload::Summary {
            text: "We said hi\n\nThe user's latest message, verbatim:\n\nHi"
                .to_owned(),
        };
        let quoting = Entry {
            quoted: Some(first.id),
            ..Entry::default()
        };
        let items = [first, item(2, compacted, Some(quoting))];
        assert_eq!(
            summary(&items, &Shown::default()).unwrap(),
            "We said hi\n\nThe user's latest message, verbatim:\n\nHi\n\n\
             [Sent Thursday 2026-12-03 10:03, Europe/Berlin (UTC+01:00)]"
        );
    }

    /// The node of a response that thought `thought`, wrote `text`, and
    /// stopped at its limit with no call.
    fn cut_response(byte: u8, text: &str, thought: Option<&str>) -> Item {
        let mut payload = assistant(text);
        if let Payload::Assistant { reasoning, .. } = &mut payload {
            *reasoning = thought.map(str::to_owned);
        }
        let entry = Entry {
            cut: true,
            ..Entry::default()
        };
        item(byte, payload, Some(entry))
    }

    /// The message that gives `thought` back, after a response cut off
    /// before it had any text.
    fn given_back(thought: &str) -> Message {
        user_message(&format!(
            "[Your last response was cut off: it reached the length limit of \
             one response while you were still thinking, so it gave no answer \
             and made no tool call. Thinking counts toward that limit, and \
             none of it is normally kept from one response to the next. This \
             once it is given back to you. It follows, whole, up to where it \
             was cut.]\n\n\
             {thought}\n\n\
             [That is where your thinking was cut off. Don't go over it again \
             and don't start over: what it decided stands. Think only as far \
             as your next step, then take it in this same response, as a tool \
             call or as your answer. Write a file's new text in the tool call \
             itself, never first in your thinking. If much is left to do, do \
             one part now, such as one file or one section, and the next part \
             in your next response.]"
        ))
    }

    /// The messages that `items` send the model, after the system prompt.
    fn after_system(items: &[Item]) -> Vec<Message> {
        messages(items, String::new(), &Shown::default(), None)[1..].to_vec()
    }

    /// A thought cut off at its response's limit goes back to the model right
    /// after that response, before the user's next message: for a turn's
    /// first response, and for one after a response with calls.
    #[test]
    fn a_cut_thought_goes_back_after_its_response() {
        let thought = "First the layout.\n\nThen the menu, which";
        let items = [
            item(1, user("Build a site"), None),
            cut_response(2, "", Some(thought)),
            item(3, user("Continue"), None),
        ];
        let expected = [
            user_message(&format!("Build a site{SENT}")),
            assistant_message("", &[]),
            given_back(thought),
            user_message(&format!("Continue{SENT}")),
        ];
        assert_eq!(after_system(&items), expected);

        let mut items = vec![item(1, user("Build a site"), None)];
        items.extend(reading(2, "a", "A"));
        items.push(cut_response(5, "", Some(thought)));
        items.push(item(6, user("Continue"), None));
        let expected = [
            user_message(&format!("Build a site{SENT}")),
            assistant_message("", &["a"]),
            tool("a", "A"),
            assistant_message("", &[]),
            given_back(thought),
            user_message(&format!("Continue{SENT}")),
        ];
        assert_eq!(after_system(&items), expected);
    }

    /// After an answer cut off at its limit, the model is told to go on from
    /// its end, with the thinking behind it if it has any. After a response
    /// cut off with neither text nor thinking, it is told so.
    #[test]
    fn a_cut_answer_is_told_where_to_go_on() {
        let with_thought = "[Your last response was cut off: it reached the \
                            length limit of one response in the middle of your \
                            answer, which ends above where it was cut. \
                            Thinking counts toward that limit, and none of it \
                            is normally kept from one response to the next. \
                            This once, the thinking behind that answer is \
                            given back to you. It follows, whole.]\n\n\
                            Three reasons\n\n\
                            [That was your thinking. Don't go over it again \
                            and don't start over: what it decided stands. Go \
                            on with your answer from the exact point where it \
                            ends above, without repeating any of it.]";
        let without_thought = "[Your last response was cut off: it reached the \
                               length limit of one response in the middle of \
                               your answer, which ends above where it was cut. \
                               Go on from that exact point, without repeating \
                               any of it, and don't start over.]";
        let with_nothing = "[Your last response was cut off: it reached the \
                            length limit of one response while you were still \
                            thinking, so it gave no answer and made no tool \
                            call.]\n\n\
                            [Think only as far as your next step, then take it \
                            in this same response, as a tool call or as your \
                            answer. Write a file's new text in the tool call \
                            itself, never first in your thinking. If much is \
                            left to do, do one part now, such as one file or \
                            one section, and the next part in your next \
                            response.]";
        let cases = [
            ("First, the", Some("Three reasons"), with_thought),
            ("First, the", None, without_thought),
            ("First, the", Some(""), without_thought),
            ("", None, with_nothing),
            ("", Some(""), with_nothing),
        ];
        for (text, thought, note) in cases {
            let items = [
                item(1, user("Why?"), None),
                cut_response(2, text, thought),
                item(3, user("Continue"), None),
            ];
            let expected = [
                user_message(&format!("Why?{SENT}")),
                assistant_message(text, &[]),
                user_message(note),
                user_message(&format!("Continue{SENT}")),
            ];
            assert_eq!(after_system(&items), expected);
        }
    }

    /// A response cut off at its limit that made calls gets no note, as its
    /// calls' results say that it was cut off.
    #[test]
    fn a_response_cut_in_a_call_gets_no_note() {
        let cut = Entry {
            cut: true,
            ..calls(&["a"]).unwrap()
        };
        let items = [
            item(1, user("Read a"), None),
            item(2, assistant("Reading"), Some(cut)),
            item(3, call_node("a", None), None),
            item(4, result("a", "Not executed"), None),
            item(5, user("Continue"), None),
        ];
        let expected = [
            user_message(&format!("Read a{SENT}")),
            assistant_message("Reading", &["a"]),
            tool("a", "Not executed"),
            user_message(&format!("Continue{SENT}")),
        ];
        assert_eq!(after_system(&items), expected);
    }

    /// Each cut thought stays in its place as the chat goes on, until a
    /// summary stands for it.
    #[test]
    fn cut_thoughts_stay_until_the_next_summary() {
        let mut items = vec![
            item(1, user("Build a site"), None),
            cut_response(2, "", Some("First the layout")),
            item(3, user("Continue"), None),
            cut_response(4, "", Some("Then the menu")),
            item(5, user("Go on"), None),
        ];
        let expected = [
            user_message(&format!("Build a site{SENT}")),
            assistant_message("", &[]),
            given_back("First the layout"),
            user_message(&format!("Continue{SENT}")),
            assistant_message("", &[]),
            given_back("Then the menu"),
            user_message(&format!("Go on{SENT}")),
        ];
        assert_eq!(after_system(&items), expected);

        let summary = Payload::Summary {
            text: "We planned a site".to_owned(),
        };
        items.push(item(6, summary, None));
        items.push(item(7, user("And now?"), None));
        let expected = [
            user_message(&format!(
                "{SUMMARY_PREFIX}We planned a site{SUMMARY_SUFFIX}"
            )),
            user_message(&format!("And now?{SENT}")),
        ];
        assert_eq!(after_system(&items), expected);
    }

    /// A cut thought is in its response's usage, as output. Without a usage,
    /// the estimate counts it as the model reads it, with its note.
    #[test]
    fn the_context_counts_a_cut_thought() {
        let prompt = Prompt {
            system: "x".repeat(400),
            tools: Vec::new(),
        };
        let none = Shown::default();
        let thought = "t".repeat(4000);
        let mut items = [
            item(1, user("Go"), None),
            cut_response(2, "", Some(&thought)),
            item(3, user("Continue"), None),
        ];
        let Message::User { text: note, .. } = given_back(&thought) else {
            unreachable!("A user message");
        };
        let (go, next) = (2 + SENT.len(), 8 + SENT.len());
        let read = helpers::estimate(go + note.len() + next);
        assert_eq!(context_tokens(&items, &prompt, &none), 100 + read);

        if let Payload::Assistant { usage, .. } = &mut items[1].payload {
            *usage = Some(Usage {
                input_tokens: 1000,
                output_tokens: 20,
                cached_tokens: 0,
            });
        }
        let read = 1020 + helpers::estimate(next);
        assert_eq!(context_tokens(&items, &prompt, &none), read);
    }
}
