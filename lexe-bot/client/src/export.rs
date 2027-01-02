//! A chat as a Markdown file, made on the device from what it holds, in one
//! pass over the branch it shows.
//!
//! The file always holds the branch's finished messages, oldest first, each
//! as written, with its files by name. Each of [`ExportParts`] adds its part
//! where it came to be: the reasoning before its answer's text, each tool
//! call and effect between the messages, the times, ids, token counts and
//! turn ends on what they tell of, and what the chat's home gives the model
//! at the end. The line under the title says which parts the file holds.
//!
//! A summary of earlier messages comes with the tool calls: the model writes
//! it from them too, so it can hold what a tool read.
//!
//! A message that a Continue sent for the user has nothing they wrote, so
//! it counts as none, and only the details say where one was.
//!
//! Left out whatever the parts: other branches, a reply still streaming, a
//! send not yet in the log, each node's harness entry, the memory and what
//! the user set about themselves.

use std::{borrow::Cow, collections::HashSet};

use lexe_bot_core::{
    feedback::FeedbackChat,
    ids::ModelId,
    log::{BlobRef, GateReason, Node, Part, Payload, Usage, model::Chat},
};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag};
use serde_json::Value;

use crate::{
    account::AccountState,
    blocks,
    credit::helpers::grouped,
    view::{
        ChatExportView, ErrorView, ExportParts, TurnOutcome, one_line, utc_date,
    },
};

pub(super) const USER_SPEAKER: &str = "You";
pub(super) const ASSISTANT_SPEAKER: &str = "lexe.bot";

impl AccountState {
    /// Chat `chat` as a Markdown file with `parts`, if the log has it.
    pub fn export(
        &self,
        chat: &str,
        parts: ExportParts,
    ) -> Result<ChatExportView, ErrorView> {
        let chat = self.held_chat(chat)?;
        Ok(self.file(chat, parts))
    }

    /// Chat `chat`, whole, for a feedback: its file with
    /// [`ExportParts::ALL`].
    pub fn feedback_chat(&self, chat: &str) -> Result<FeedbackChat, ErrorView> {
        let held = self.held_chat(chat)?;
        Ok(FeedbackChat {
            id: held.id,
            title: held.title.clone(),
            model: held.model.clone(),
            export: self.file(held, ExportParts::ALL).text,
        })
    }

    /// `chat`'s file with `parts`: each node of the path that they show, a
    /// result with its call, and each turn's end where the chat shows it,
    /// then what the chat's home gives the model.
    fn file(&self, chat: &Chat, parts: ExportParts) -> ChatExportView {
        let path = self.model.path(&chat.id);
        // When each message was written, in unix milliseconds.
        let mut written = Vec::new();
        // The result nodes written with their calls.
        let mut answered = HashSet::new();
        let mut body = Markdown::default();
        let turn_ended = |body: &mut Markdown, head| {
            let end = self.turn_end(chat.id, head);
            if parts.details
                && let Some(ended) =
                    end.and_then(|end| helpers::ended(&end.outcome))
            {
                body.line(&ended);
            }
        };
        turn_ended(&mut body, None);
        for (i, node) in path.iter().enumerate() {
            let rest = &path[i + 1..];
            // The node's id, and what its heading ends with.
            let (id, at) = (node.id, helpers::when(" · ", node.at, parts));
            match &node.payload {
                Payload::User { .. } if self.continues(node) => {
                    if parts.details {
                        body.line(&format!("## Continued{at}"));
                        body.line(&format!("Message `{id}`"));
                    }
                }
                Payload::User {
                    text, attachments, ..
                } => {
                    written.push(node.at);
                    body.line(&format!("## {USER_SPEAKER}{at}"));
                    if parts.details {
                        body.line(&format!("Message `{id}`"));
                    }
                    body.message(text);
                    if !attachments.is_empty() {
                        body.line(&helpers::attached(attachments));
                    }
                }
                Payload::Assistant {
                    text,
                    reasoning,
                    model,
                    usage,
                } => {
                    if !text.is_empty() {
                        written.push(node.at);
                    }
                    let reasoning = reasoning
                        .as_deref()
                        .filter(|r| parts.thinking && !r.is_empty());
                    // An answer with nothing to show gets no heading.
                    if !text.is_empty() || reasoning.is_some() || parts.details
                    {
                        let heading = self.answer_heading(model);
                        body.line(&format!("{heading}{at}"));
                    }
                    if parts.details {
                        let usage = usage.as_ref();
                        body.line(&helpers::answer_ids(node, model, usage));
                    }
                    if let Some(reasoning) = reasoning {
                        body.line("Reasoning:");
                        body.fenced("text", reasoning);
                    }
                    body.message(text);
                }
                Payload::ToolCall {
                    call,
                    name,
                    input,
                    gate,
                    reason,
                    ..
                } if parts.tools => {
                    let tool = helpers::tool_line(node, call, name, rest);
                    body.line(&format!("### {tool}{at}"));
                    if parts.details {
                        body.line(&helpers::call_ids(call, node));
                    }
                    if gate.is_some() {
                        let approval = blocks::approval(node, rest);
                        body.line(&helpers::waited(*reason, approval, parts));
                    }
                    body.line("Input:");
                    body.fenced("json", input);
                    match blocks::result_node(call, rest) {
                        Some((result, output, _)) => {
                            answered.insert(result.id);
                            helpers::result(
                                &mut body, result.at, output, parts,
                            );
                        }
                        None => body.line("No result."),
                    }
                }
                Payload::ToolResult {
                    call,
                    output,
                    is_error,
                } if parts.tools && !answered.contains(&id) => {
                    let failed = if *is_error { " (failed)" } else { "" };
                    body.line(&format!(
                        "### Result of a call not on this path{failed}{at}"
                    ));
                    if parts.details {
                        body.line(&helpers::call_ids(call, node));
                    }
                    helpers::result(&mut body, node.at, output, parts);
                }
                Payload::Summary { text } if parts.tools => {
                    body.line(&format!("## Summary of earlier messages{at}"));
                    body.message(text);
                }
                Payload::Effect { what, detail } if parts.tools => {
                    let what = one_line(what, &[]);
                    body.line(&format!("### Effect: {what}{at}"));
                    body.fenced("json", &helpers::pretty(detail));
                }
                Payload::Unknown if parts.details => {
                    let at = helpers::utc_time(node.at);
                    body.line(&format!(
                        "Node `{id}`, at {at}, is of a kind this version \
                         doesn't know."
                    ));
                }
                // Written with their calls, or of a part left out.
                Payload::Approval { .. }
                | Payload::Effect { .. }
                | Payload::Summary { .. }
                | Payload::ToolCall { .. }
                | Payload::ToolResult { .. }
                | Payload::Unknown => (),
            }
            turn_ended(&mut body, Some(id));
        }
        if parts.instructions {
            body.line("## What the computer gives the model");
            match self.model.prompt(&chat.home) {
                Some(prompt) => {
                    body.line(
                        "As the computer last saved them. At each turn it \
                         adds the memory and what the user set about \
                         themselves, which this file leaves out.",
                    );
                    body.line("### Instructions");
                    body.fenced("text", &prompt.system);
                    body.line("### Tools");
                    for tool in &prompt.tools {
                        body.fenced("json", &helpers::pretty(tool));
                    }
                }
                None => body.line(
                    "This device holds no copy of the model's instructions.",
                ),
            }
        }

        let mut file = Markdown::default();
        file.line(&helpers::heading(&chat.title));
        file.line(&helpers::exported(&written, parts));
        if parts.details {
            file.line(&self.chat_ids(chat));
        }
        file.append(body);
        ChatExportView {
            name: helpers::file_name(&chat.title),
            text: file.into_text(),
        }
    }

    /// The list at the top of a file with details: `chat`'s id, its home's
    /// name and id, and the zone of the file's times.
    fn chat_ids(&self, chat: &Chat) -> String {
        let (chat_id, home_id) = (chat.id, chat.home);
        let home = self.home(&home_id).map(|home| one_line(&home.name, &[]));
        let computer = match home.filter(|name| !name.is_empty()) {
            Some(name) => format!("{name}, `{home_id}`"),
            None => format!("`{home_id}`"),
        };
        format!(
            "- Chat: `{chat_id}`\n- Computer: {computer}\n- Times are in UTC."
        )
    }

    /// An answer's heading: lexe.bot, and the model that wrote it by its
    /// name, or its id if the provider's list lacks it.
    fn answer_heading(&self, model: &ModelId) -> String {
        let listed = self.models.iter().find(|listed| listed.id == model.0);
        let name =
            one_line(listed.map_or(&model.0, |listed| &listed.name), &[]);
        match name.is_empty() {
            true => format!("## {ASSISTANT_SPEAKER}"),
            false => format!("## {ASSISTANT_SPEAKER} · {name}"),
        }
    }
}

/// Markdown written a block at a time, with a blank line between blocks.
#[derive(Default)]
pub(super) struct Markdown(String);

impl Markdown {
    /// A line of the document's own.
    pub(super) fn line(&mut self, line: &str) {
        self.gap();
        self.0.push_str(line);
        self.0.push('\n');
    }

    /// A message's text as written, then what closes a block it leaves open,
    /// so that the next heading is not taken into it.
    fn message(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.gap();
        self.0.push_str(text);
        if !text.ends_with('\n') {
            self.0.push('\n');
        }
        if let Some(closer) = helpers::closer(text) {
            self.0.push_str(&closer);
            self.0.push('\n');
        }
    }

    /// Keep a message's Markdown inside its speaker's block quote.
    pub(super) fn quote(&mut self, text: &str) {
        // Markdown also treats a bare carriage return as a line break.
        let text = if text.contains('\r') {
            Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
        } else {
            Cow::Borrowed(text)
        };
        self.gap();
        for line in text.split_inclusive('\n') {
            self.0.push_str("> ");
            self.0.push_str(line);
        }
        if !text.ends_with('\n') {
            self.0.push('\n');
        }
    }

    pub(super) fn into_text(self) -> String {
        self.0
    }

    /// `text` as it is in a code block tagged `info`, with a newline at its
    /// end if it lacks one. The block's fence is longer than any run of
    /// backticks in `text`, and three at least, so that nothing in it ends
    /// the block.
    fn fenced(&mut self, info: &str, text: &str) {
        let run = text.split(|c: char| c != '`').map(str::len).max();
        let fence = "`".repeat(run.unwrap_or_default().max(2) + 1);
        self.gap();
        self.0.push_str(&fence);
        self.0.push_str(info);
        self.0.push('\n');
        self.0.push_str(text);
        if !text.ends_with('\n') {
            self.0.push('\n');
        }
        self.0.push_str(&fence);
        self.0.push('\n');
    }

    pub(super) fn append(&mut self, other: Markdown) {
        if !other.0.is_empty() {
            self.gap();
            self.0.push_str(&other.0);
        }
    }

    /// A blank line, before a block that follows another.
    fn gap(&mut self) {
        if !self.0.is_empty() {
            self.0.push('\n');
        }
    }
}

/// How many messages were `written`, at these unix milliseconds, and the
/// UTC days of the first and the last.
pub(super) fn message_count(written: &[u64]) -> String {
    let (Some(first), Some(last)) = (written.first(), written.last()) else {
        return "No messages".to_owned();
    };
    let count = match written.len() {
        1 => "1 message".to_owned(),
        n => format!("{n} messages"),
    };
    let day = |at: u64| {
        let (year, month, day) = utc_date(at / 1_000);
        format!("{year}-{month:02}-{day:02}")
    };
    let (first, last) = (day(*first), day(*last));
    let days = match first == last {
        true => first,
        false => format!("{first} to {last}"),
    };
    format!("{count}, {days}")
}

mod helpers {
    use super::*;

    /// The file's heading: the chat's `title`, which a model may write, on
    /// one line.
    pub(super) fn heading(title: &str) -> String {
        let title = one_line(title, &[]);
        let title = if title.is_empty() { "Chat" } else { &title };
        format!("# {title}")
    }

    /// The line under the file's title: which `parts` it holds besides its
    /// messages, in the order the dialog offers them, then how many messages
    /// were `written`, and when, as [`message_count`] says.
    pub(super) fn exported(written: &[u64], parts: ExportParts) -> String {
        let names = [
            (parts.thinking, "thinking"),
            (parts.tools, "tool use"),
            (parts.instructions, "the model's instructions"),
            (parts.details, "technical details"),
        ];
        let names = names
            .into_iter()
            .filter_map(|(held, name)| held.then_some(name))
            .collect::<Vec<_>>();
        let with = match names.as_slice() {
            [] => String::new(),
            [name] => format!(" with {name}"),
            [names @ .., last] => {
                let names = names.join(", ");
                format!(" with {names} and {last}")
            }
        };
        let count = message_count(written);
        format!("Exported from lexe.bot{with}. {count}.")
    }

    /// Unix milliseconds `at` as a UTC time, as `2026-11-30 09:00:05`.
    pub(super) fn utc_time(at: u64) -> String {
        let secs = at / 1_000;
        let (year, month, day) = utc_date(secs);
        let (hour, minute) = (secs / 3_600 % 24, secs / 60 % 60);
        let second = secs % 60;
        format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
    }

    /// `before`, then `at` as [`utc_time`] has it, if `parts` has the
    /// details, which times are of; else nothing.
    pub(super) fn when(before: &str, at: u64, parts: ExportParts) -> String {
        match parts.details {
            true => format!("{before}{}", utc_time(at)),
            false => String::new(),
        }
    }

    /// A message's files, by name alone.
    pub(super) fn attached(files: &[BlobRef]) -> String {
        let names = files.iter().map(named).collect::<Vec<_>>();
        format!("Attached: {}", names.join(", "))
    }

    /// A file's name, on one line, or "a file" if it has none.
    fn named(file: &BlobRef) -> String {
        let name = one_line(file.name.as_deref().unwrap_or_default(), &[]);
        match name.is_empty() {
            true => "a file".to_owned(),
            false => name,
        }
    }

    /// The line of tool call `node`, whose path goes on with `rest`: the tool,
    /// as the chat names it, and whether it failed or was denied.
    pub(super) fn tool_line(
        node: &Node,
        call: &str,
        name: &str,
        rest: &[&Node],
    ) -> String {
        let outcome =
            match (blocks::approval(node, rest), blocks::result(call, rest)) {
                (Some((false, _)), _) => " (denied)",
                (_, Some((_, true))) => " (failed)",
                _ => "",
            };
        format!("Tool: {}{outcome}", one_line(name, &[]))
    }

    /// The line under an answer's heading: its `node`'s id, its `model`'s,
    /// and its token counts if it has them.
    pub(super) fn answer_ids(
        node: &Node,
        model: &ModelId,
        usage: Option<&Usage>,
    ) -> String {
        let (id, model) = (node.id, one_line(&model.0, &[]));
        let ids = format!("Message `{id}`, model `{model}`");
        let Some(usage) = usage else {
            return ids;
        };
        let input = grouped(usage.input_tokens);
        let cached = grouped(usage.cached_tokens);
        let output = grouped(usage.output_tokens);
        format!("{ids}, {input} tokens in ({cached} cached), {output} out")
    }

    /// The line under the heading of a call, or of its result: the
    /// provider's id for the `call`, and the `node`'s.
    pub(super) fn call_ids(call: &str, node: &Node) -> String {
        let (call, id) = (one_line(call, &[]), node.id);
        format!("Call `{call}`, node `{id}`")
    }

    /// That a gated call waited for approval, with why if its node gives a
    /// `reason` this version knows, and what its `approval` on the path
    /// said, and when if `parts` has the details.
    pub(super) fn waited(
        reason: Option<GateReason>,
        approval: Option<(bool, &Node)>,
        parts: ExportParts,
    ) -> String {
        let why = blocks::asks_why(reason)
            .map(|why| format!(" {why}"))
            .unwrap_or_default();
        let answer = match approval {
            Some((allow, node)) => {
                let answer = if allow { "Allowed" } else { "Denied" };
                let at = when(" at ", node.at, parts);
                format!("{answer}{at}.")
            }
            None => "Neither allowed nor denied.".to_owned(),
        };
        format!("Waited for approval.{why} {answer}")
    }

    /// A call's `output`, from its result node written at `at`, which it
    /// says if `parts` has the details: each text part in a code block, and
    /// each file by name.
    pub(super) fn result(
        body: &mut Markdown,
        at: u64,
        output: &[Part],
        parts: ExportParts,
    ) {
        let at = when(", at ", at, parts);
        if output.is_empty() {
            return body.line(&format!("Empty result{at}."));
        }
        body.line(&format!("Result{at}:"));
        for part in output {
            match part {
                Part::Text { text } => body.fenced("text", text),
                Part::Blob { blob } => {
                    let name = named(blob);
                    body.line(&format!("File: {name}"));
                }
                Part::Unknown =>
                    body.line("A part of a kind this version doesn't know."),
            }
        }
    }

    /// The line of how a turn ended, unless it ended done and not cut off, as
    /// one with no answer did.
    pub(super) fn ended(outcome: &TurnOutcome) -> Option<String> {
        let ended = match outcome {
            TurnOutcome::Stopped => "Turn ended: stopped.".to_owned(),
            TurnOutcome::Failed { message } => {
                let message = one_line(message, &[]);
                format!("Turn ended: failed. {message}")
            }
            TurnOutcome::NoCredit { .. } => "Turn ended: no credit.".to_owned(),
            TurnOutcome::Steps { steps } =>
                format!("Turn ended: after {steps} steps."),
            TurnOutcome::NoAnswer => return None,
            TurnOutcome::Cut =>
                "Turn ended: cut off at the reply limit. The model gets its \
                 last thinking again when the chat goes on from here."
                    .to_owned(),
        };
        Some(ended)
    }

    /// `value` as indented JSON.
    pub(super) fn pretty(value: &Value) -> String {
        serde_json::to_string_pretty(value).expect("A JSON value serializes")
    }

    /// What closes the block that `text` leaves open at its end, which would
    /// otherwise take in all that follows: a fenced code block's fence, or the
    /// end of an HTML block that a blank line doesn't end. The parser finds
    /// such a block as the one that holds a heading written after `text` and
    /// a blank line, as the export writes the next heading.
    pub(super) fn closer(text: &str) -> Option<String> {
        let newline = if text.ends_with('\n') { "" } else { "\n" };
        let probe = format!("{text}{newline}\n#\n");
        let heading = probe.len() - 2;
        // A block's start comes before those of the blocks in it.
        let (tag, range) = Parser::new(&probe).into_offset_iter().find_map(
            |(event, range)| match event {
                Event::Start(tag) if range.contains(&heading) =>
                    Some((tag, range)),
                _ => None,
            },
        )?;
        let opener = probe[range.start..].trim_start_matches(' ');
        match tag {
            Tag::CodeBlock(CodeBlockKind::Fenced(_)) => {
                let mark = opener.chars().next()?;
                Some(opener.chars().take_while(|c| *c == mark).collect())
            }
            Tag::HtmlBlock => html_end(opener).map(str::to_owned),
            _ => None,
        }
    }

    /// What ends the HTML block that `opener` starts, of CommonMark's kinds
    /// that a blank line doesn't end: a comment, a processing instruction,
    /// CDATA, a declaration, or the text of a `pre`, `script`, `style` or
    /// `textarea`.
    fn html_end(opener: &str) -> Option<&'static str> {
        const ENDS: [(&str, &str); 8] = [
            ("<!--", "-->"),
            ("<?", "?>"),
            ("<![cdata[", "]]>"),
            ("<!", ">"),
            ("<pre", "</pre>"),
            ("<script", "</script>"),
            ("<style", "</style>"),
            ("<textarea", "</textarea>"),
        ];
        let line = opener.lines().next()?.to_ascii_lowercase();
        ENDS.iter()
            .find(|(start, _)| line.starts_with(start))
            .map(|(_, end)| *end)
    }

    /// The file's name for a chat titled `title`, which a model may write:
    /// safe on every system, never hidden, and `.md`.
    pub(super) fn file_name(title: &str) -> String {
        /// What Windows refuses in a name, the separators of paths among them.
        const REFUSED: &[char] =
            &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
        const MAX_CHARS: usize = 80;
        let name = one_line(title, REFUSED);
        let name = name.trim_matches(['.', ' ']);
        let name = match name.char_indices().nth(MAX_CHARS) {
            Some((at, _)) => name[..at].trim_end_matches(['.', ' ']),
            None => name,
        };
        let name = match name.is_empty() || windows_device(name) {
            true => "chat",
            false => name,
        };
        format!("{name}.md")
    }

    /// Whether Windows keeps `name` for a device, as `CON` or `com1.txt`.
    fn windows_device(name: &str) -> bool {
        let stem = name.split_once('.').map_or(name, |(stem, _)| stem);
        let stem = stem.trim_end().to_uppercase();
        let numbered = |prefix| {
            stem.strip_prefix(prefix).is_some_and(|n| {
                n.chars().count() == 1 && "0123456789¹²³".contains(n)
            })
        };
        matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || numbered("COM")
            || numbered("LPT")
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        ids::{BlobHash, ChatId, NodeId},
        log::{Body, Gate, Memory, Outcome, Prompt, RecordRef, Request},
        session::DeltaField,
        share::{ShareCall, ShareKey, ShareRecord},
    };
    use lexe_byte_array::ByteArray;
    use lexe_crypto::rng::SysRng;
    use pulldown_cmark::TagEnd;
    use serde_json::{Map, json};

    use super::*;
    use crate::{
        blocks::test::{Log, asks, chat, device, home, id},
        connections::helpers::OFFER_CONNECTION,
        view::{
            ComputerView, ErrorKind, HomeState, ModelView, PrivacyLevelView,
        },
    };

    /// 2026-11-30, 09:00 UTC, in unix milliseconds.
    const MONDAY: u64 = 1_796_029_200_000;
    const DAY: u64 = 86_400_000;
    const SEC: u64 = 1_000;

    impl Log {
        /// The person's message, sent from Lisbon, as its home writes one
        /// from its CLI.
        fn said(
            &mut self,
            id: NodeId,
            at: u64,
            text: &str,
            files: Vec<BlobRef>,
        ) {
            let payload = Payload::User {
                text: text.to_owned(),
                attachments: files,
                author: home().into(),
                from: None,
                tz: Some("Europe/Lisbon".to_owned()),
            };
            self.node_at(id, at, payload, None);
        }

        fn answered(&mut self, id: NodeId, at: u64, text: &str) {
            let payload = Payload::Assistant {
                text: text.to_owned(),
                reasoning: Some("Thought it through.".to_owned()),
                model: ModelId::from("glm-5.3"),
                usage: None,
            };
            self.node_at(id, at, payload, None);
        }

        /// The chat, as its home writes it under `title` in answer to `re`.
        fn made(&mut self, re: RecordRef, title: &str) {
            let made = Body::Chat {
                chat: chat(),
                home: home(),
                title: title.to_owned(),
                model: None,
                effort: None,
                level: None,
                re: None,
            };
            self.write(home().into(), made);
            let ack = Body::Ack {
                re,
                outcome: Outcome::Done,
                cut: false,
            };
            self.write(home().into(), ack);
        }

        fn export(&self, parts: ExportParts) -> ChatExportView {
            self.state.export(&chat().to_string(), parts).unwrap()
        }

        /// The person's message, which this device sends as a turn's
        /// request, and the home writes as node `id`: the request.
        fn sent(
            &mut self,
            id: NodeId,
            at: u64,
            text: &str,
            files: Vec<BlobRef>,
        ) -> RecordRef {
            let request = Request::Send {
                text: text.to_owned(),
                attachments: files.clone(),
                tz: None,
                after_stop: None,
                continues: false,
            };
            let re = self.write(device(), asks(Some(chat()), request));
            let payload = Payload::User {
                text: text.to_owned(),
                attachments: files,
                author: device(),
                from: Some(re),
                tz: None,
            };
            self.node_at(id, at, payload, None);
            re
        }

        /// Ends turn `re` with `outcome`, as its home.
        fn ended(&mut self, re: RecordRef, outcome: Outcome) {
            self.write(
                home().into(),
                Body::Ack {
                    re,
                    outcome,
                    cut: false,
                },
            );
        }
    }

    /// A reply of `glm-5.3`.
    fn reply(
        text: &str,
        reasoning: Option<&str>,
        usage: Option<Usage>,
    ) -> Payload {
        Payload::Assistant {
            text: text.to_owned(),
            reasoning: reasoning.map(str::to_owned),
            model: ModelId::from("glm-5.3"),
            usage,
        }
    }

    /// Call `call_<n>` of tool `name`, which waits for an approval if
    /// `gate`, for `reason` if any.
    fn call(
        n: u8,
        name: &str,
        input: &str,
        gate: Option<Gate>,
        reason: Option<GateReason>,
    ) -> Payload {
        Payload::ToolCall {
            call: format!("call_{n}"),
            name: name.to_owned(),
            input: input.to_owned(),
            gate,
            reason,
            preview: None,
        }
    }

    /// The result of call `call_<n>`.
    fn result(n: u8, output: Vec<Part>, is_error: bool) -> Payload {
        Payload::ToolResult {
            call: format!("call_{n}"),
            output,
            is_error,
        }
    }

    fn text(text: &str) -> Part {
        Part::Text {
            text: text.to_owned(),
        }
    }

    /// The words of each heading in Markdown `text`, as a reader finds them.
    fn headings(text: &str) -> Vec<String> {
        let mut headings = Vec::new();
        let mut heading = None::<String>;
        for event in Parser::new(text) {
            match event {
                Event::Start(Tag::Heading { .. }) =>
                    heading = Some(String::new()),
                Event::Text(words) | Event::Code(words) =>
                    if let Some(heading) = &mut heading {
                        heading.push_str(&words);
                    },
                Event::End(TagEnd::Heading(_)) =>
                    headings.extend(heading.take()),
                _ => (),
            }
        }
        headings
    }

    fn file(n: u8, name: Option<&str>) -> BlobRef {
        BlobRef {
            hash: BlobHash::from_array([n; 32]),
            name: name.map(str::to_owned),
            media_type: "application/pdf".to_owned(),
            size: 1_000,
            rest: Map::new(),
        }
    }

    /// A chat this device asked for, which its home has yet to write, and
    /// the request.
    fn asked() -> (Log, RecordRef) {
        let mut log = Log::new();
        let request = Request::NewChat {
            chat: chat(),
            text: "Plan a trip".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        let re = log.write(device(), asks(None, request));
        log.state.models = vec![ModelView {
            id: "glm-5.3".to_owned(),
            name: "GLM 5.3".to_owned(),
            default: true,
            relative_cost: None,
            price: None,
            sees_images: false,
            with_plan: None,
            efforts: Vec::new(),
            level: PrivacyLevelView::Tee,
        }];
        (log, re)
    }

    /// A chat created on its home, under `title`, with no messages yet.
    fn created(title: &str) -> Log {
        let (mut log, re) = asked();
        log.made(re, title);
        log
    }

    /// The shown branch's finished messages come out as written, each
    /// fenced block left open closed. An edited message's first branch, the
    /// reasoning, a tool call, a summary, a reply still streaming, a send not
    /// yet in the log, and the zone each message was sent in, which only the
    /// model is told of, stay out.
    #[test]
    fn a_chat_comes_out_as_written() {
        let mut log = created("Trip: Lisbon / Porto");
        log.said(id(1), MONDAY, "Plan a trip", Vec::new());
        log.answered(id(2), MONDAY, "Where to?");
        let summary = Payload::Summary {
            text: "The user wants a week in Portugal.".to_owned(),
        };
        log.node_at(id(3), MONDAY, summary, None);
        let files = vec![file(1, Some("itinerary.pdf")), file(2, None)];
        log.said(id(4), MONDAY, "Plan it from these.", files);
        log.answered(id(5), MONDAY, "Let me look the fares up.");
        let call = Payload::ToolCall {
            call: "call_6".to_owned(),
            name: "web_search".to_owned(),
            input: r#"{"query":"Lisbon tram fares"}"#.to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        log.node_at(id(6), MONDAY, call, None);
        let result = Payload::ToolResult {
            call: "call_6".to_owned(),
            output: Vec::new(),
            is_error: true,
        };
        log.node_at(id(7), MONDAY, result, None);
        let plan = "| Day | Plan |\n| --- | --- |\n| 1 | Belém |\n\n\
                    The walk is $d = vt$.\n\n```python\nprint(\"Lisbon\")";
        log.answered(id(8), MONDAY, plan);
        log.said(id(9), MONDAY + DAY, "And Porto?", Vec::new());
        log.answered(id(10), MONDAY + DAY, "Porto is next.");

        // The person's last message edited: its home moves the head back to
        // before it, and the new version follows.
        let head = Body::Head {
            chat: chat(),
            head: Some(id(8)),
            re: None,
        };
        log.write(home().into(), head);
        log.said(id(11), MONDAY + DAY, "And Sintra?", Vec::new());
        log.answered(id(12), MONDAY + DAY, "Sintra is a day trip.");
        log.delta(id(13), DeltaField::Text, "Still writ");
        log.send("And Cascais?");

        let export = log.export(ExportParts::default());
        assert_eq!(export.name, "Trip Lisbon Porto.md");
        let expected = "\
# Trip: Lisbon / Porto

Exported from lexe.bot. 7 messages, 2026-11-30 to 2026-12-01.

## You

Plan a trip

## lexe.bot · GLM 5.3

Where to?

## You

Plan it from these.

Attached: itinerary.pdf, a file

## lexe.bot · GLM 5.3

Let me look the fares up.

## lexe.bot · GLM 5.3

| Day | Plan |
| --- | --- |
| 1 | Belém |

The walk is $d = vt$.

```python
print(\"Lisbon\")
```

## You

And Sintra?

## lexe.bot · GLM 5.3

Sintra is a day trip.
";
        assert_eq!(export.text, expected);
    }

    #[test]
    fn a_chat_export_omits_its_share_record() {
        let mut log = created("Notes");
        log.answered(
            id(1),
            MONDAY,
            "The copy was shared and the person has the link.",
        );
        let parts = ExportParts::ALL;
        let before = log.export(parts);
        let copy = ShareRecord {
            home: home(),
            id: "a228a7768efa4aa18966ea119e7c4f76".parse().unwrap(),
            key: ShareKey::from_rng(&mut SysRng::new()),
            file_name: "notes.md".to_owned(),
            published_at: MONDAY,
            revision: ShareRecord::FIRST_REVISION,
            source: Some(ShareCall {
                chat: chat(),
                call: id(1),
            }),
        };
        let id = copy.id.clone();
        log.write(home().into(), Body::Share(copy));
        assert!(log.state.model.share(&id).is_some());
        assert_eq!(log.export(parts), before);
    }

    /// A chat with no message yet; one the device doesn't hold, or that
    /// isn't a chat's id; and one whose model the provider doesn't list.
    #[test]
    fn exports_what_the_device_holds() {
        let mut log = created("");
        let export = log.export(ExportParts::default());
        assert_eq!(export.name, "chat.md");
        assert_eq!(
            export.text,
            "# Chat\n\nExported from lexe.bot. No messages.\n"
        );

        log.state.models.clear();
        log.answered(id(1), MONDAY, "Hello");
        let text = log.export(ExportParts::default()).text;
        assert!(text.ends_with(
            "1 message, 2026-11-30.\n\n## lexe.bot · glm-5.3\n\nHello\n"
        ));

        let other = ChatId::from_array([0xc2; 16]).to_string();
        for chat in [other.as_str(), "not a chat"] {
            let error =
                log.state.export(chat, ExportParts::default()).unwrap_err();
            assert_eq!(error.kind, ErrorKind::Other, "{chat}");
        }
    }

    /// A chat asked for on a home that is online and heard isn't pending, as
    /// the home takes it at once, but the device holds it, and so exports
    /// it, only once the home has written it.
    #[test]
    fn exports_a_new_chat_once_held() {
        let (mut log, re) = asked();
        let online = HomeState::Online {
            computer: ComputerView::Ready,
        };
        log.state.set_home_state(home(), online);
        let summary = log.state.chat_summaries().pop().unwrap();
        let view = log.state.chat_view().unwrap();
        assert_eq!((summary.pending, summary.held), (false, false));
        assert_eq!((view.pending, view.held), (false, false));
        let refused = log
            .state
            .export(&chat().to_string(), ExportParts::default())
            .unwrap_err();
        assert_eq!(refused.message, "That chat doesn't exist");

        log.made(re, "Trip");
        assert!(log.state.chat_summaries().pop().unwrap().held);
        assert!(log.state.chat_view().unwrap().held);
        assert_eq!(log.export(ExportParts::default()).name, "Trip.md");
    }

    /// What a message leaves open at its end is closed, so that the next
    /// heading is a heading: a fence by its own kind and length, and an HTML
    /// block that a blank line doesn't end. What a heading ends anyway is
    /// left as it is.
    #[test]
    fn closes_what_a_message_leaves_open() {
        let cases = [
            ("```\ncode", Some("```")),
            ("Some code:\n\n````rust\nlet x = 1;\n```\n", Some("````")),
            ("   ~~~\ncode\n\n", Some("~~~")),
            ("```\ncode\n```", None),
            ("~~~\n```\n~~~\n", None),
            ("- ```\n  code", None),
            ("> ```\n> code", None),
            ("    ```\n    indented", None),
            ("Text with ``` in it", None),
            ("<!-- a note", Some("-->")),
            ("<PRE>\nkept", Some("</pre>")),
            ("<script>\nlet x;", Some("</script>")),
            ("<?php", Some("?>")),
            ("<![CDATA[ raw", Some("]]>")),
            ("<!DOCTYPE html", Some(">")),
            ("<div>\nends at a blank line", None),
            ("<!-- closed -->", None),
            ("", None),
        ];
        for (text, closed_by) in cases {
            assert_eq!(helpers::closer(text).as_deref(), closed_by, "{text:?}");
        }
    }

    /// A title, which a model may write, makes a name that is safe on every
    /// system.
    #[test]
    fn names_are_safe() {
        let long = "word ".repeat(30);
        let cases = [
            ("Garden plans", "Garden plans.md"),
            ("Trip to Lisbon.", "Trip to Lisbon.md"),
            ("../../etc/passwd", "etc passwd.md"),
            ("..\\..\\Windows\\win.ini", "Windows win.ini.md"),
            ("C:\\Users", "C Users.md"),
            (".bashrc", "bashrc.md"),
            ("a:b*c?d\"e<f>g|h", "a b c d e f g h.md"),
            (
                "Tabs\tand\nlines\r\nand  spaces",
                "Tabs and lines and spaces.md",
            ),
            ("Bell\u{7}ring\u{1b}[0m", "Bellring[0m.md"),
            ("\u{202E}fdp.exe", "fdp.exe.md"),
            (
                "\u{2066}Garden\u{2069} \u{200F}👩\u{200D}🌾",
                "Garden \u{200F}👩\u{200D}🌾.md",
            ),
            ("", "chat.md"),
            ("  . . ", "chat.md"),
            ("/", "chat.md"),
            ("CON", "chat.md"),
            ("nul.txt", "chat.md"),
            ("Aux .tar.gz", "chat.md"),
            ("com1", "chat.md"),
            ("LPT9", "chat.md"),
            ("COM¹", "chat.md"),
            ("COM10", "COM10.md"),
            ("Console", "Console.md"),
        ];
        for (title, name) in cases {
            assert_eq!(helpers::file_name(title), name, "{title:?}");
        }
        assert_eq!(
            helpers::file_name(&long),
            format!("{}.md", long[..79].trim_end())
        );
        let wide = "é".repeat(100);
        assert_eq!(helpers::file_name(&wide), format!("{}.md", "é".repeat(80)));
        let dotted = format!("{}. b", "a".repeat(79));
        assert_eq!(
            helpers::file_name(&dotted),
            format!("{}.md", "a".repeat(79))
        );
    }

    /// "Trip to Lisbon", a chat with something of each part: reasoning, also
    /// of an answer with no text; calls that failed, were allowed and were
    /// denied, and an offer of a connection; a result whose call isn't on
    /// the path, a summary, an effect and a node this version doesn't know;
    /// turns that ended in each way; what the home gives the model; and the
    /// memory, a reply still streaming and a send not yet in the log, which
    /// no file holds.
    fn eventful() -> Log {
        let mut log = created("Trip to Lisbon");
        let tool = |name: &str| json!({ "name": name, "type": "function" });
        let prompt = Prompt {
            system: "You are lexe.bot.\n\nBe brief.".to_owned(),
            tools: vec![tool("ask_user"), tool("shell")],
        };
        log.write(home().into(), Body::Prompt(prompt));
        let memory = Memory {
            home: home(),
            text: "Likes trams.".to_owned(),
            rest: Map::new(),
        };
        log.write(home().into(), Body::Memory(memory));

        // A call fails, and another waits for its approval; then the turn
        // fails.
        let files = vec![file(1, Some("pagers.pdf"))];
        let first = log.sent(id(1), MONDAY, "Which pager should I get?", files);
        let usage = Usage {
            input_tokens: 1_234,
            output_tokens: 56,
            cached_tokens: 1_000,
        };
        let asking = reply(
            "Let me ask which kind you mean.",
            Some("The user wants a pager."),
            Some(usage),
        );
        log.node_at(id(2), MONDAY + 5 * SEC, asking, None);
        let input = r#"{"question": "Which kind?", "options": "two-way"}"#;
        let ask = call(3, "ask_user", input, None, None);
        log.node_at(id(3), MONDAY + 6 * SEC, ask, None);
        let invalid = text(
            "Invalid arguments: invalid type: string \"two-way\", expected a \
             sequence",
        );
        let refused = result(3, vec![invalid], true);
        log.node_at(id(4), MONDAY + 6 * SEC, refused, None);
        let again = reply("", Some("Ask again, with a list."), None);
        log.node_at(id(5), MONDAY + 8 * SEC, again, None);
        let input = r#"{"command": "ls"}"#;
        let unsandboxed = Some(GateReason::Unsandboxed);
        let ls = call(6, "shell", input, Some(Gate::Approval), unsandboxed);
        log.node_at(id(6), MONDAY + 9 * SEC, ls, None);
        let allowed = Payload::Approval {
            call: id(6),
            allow: true,
            sig: None,
        };
        log.node_at(id(7), MONDAY + 20 * SEC, allowed, None);
        let screenshot = Part::Blob {
            blob: file(2, Some("screenshot.png")),
        };
        let listed = result(6, vec![text("notes.md\n"), screenshot], false);
        log.node_at(id(8), MONDAY + 21 * SEC, listed, None);
        let failed = Outcome::Failed {
            message: "The model didn't answer.".to_owned(),
        };
        log.ended(first, failed);

        // A call the person denies, and an answer; then they stop the turn.
        let tomorrow = MONDAY + DAY;
        let ask = "Mail the list to my brother.";
        let second = log.sent(id(9), tomorrow, ask, Vec::new());
        let input = r#"{"to": "brother@example.com"}"#;
        let mail = call(10, "send_mail", input, Some(Gate::Approval), None);
        log.node_at(id(10), tomorrow + SEC, mail, None);
        let denied = Payload::Approval {
            call: id(10),
            allow: false,
            sig: None,
        };
        log.node_at(id(11), tomorrow + 2 * SEC, denied, None);
        let unsent = reply("I didn't send it.", None, None);
        log.node_at(id(12), tomorrow + 3 * SEC, unsent, None);
        log.ended(second, Outcome::Stopped);

        // A summary, an offer, an effect, a node of a kind this version
        // doesn't know, a result whose call isn't on the path, and an
        // answer; then the turn takes its most steps.
        let third =
            log.sent(id(13), tomorrow + 60 * SEC, "Try once more.", Vec::new());
        let summary = Payload::Summary {
            text:
                "The user wants a pager. The tool shell answered \"notes.md\"."
                    .to_owned(),
        };
        log.node_at(id(14), tomorrow + 61 * SEC, summary, None);
        let offer = call(15, OFFER_CONNECTION, "{}", None, None);
        log.node_at(id(15), tomorrow + 62 * SEC, offer, None);
        let effect = Payload::Effect {
            what: "mail_sent".to_owned(),
            detail: json!({ "to": "brother@example.com" }),
        };
        log.node_at(id(16), tomorrow + 63 * SEC, effect, None);
        log.node_at(id(17), tomorrow + 64 * SEC, Payload::Unknown, None);
        let late = result(99, vec![text("late")], false);
        log.node_at(id(18), tomorrow + 65 * SEC, late, None);
        let usage = Usage {
            input_tokens: 2_000,
            output_tokens: 3,
            cached_tokens: 0,
        };
        let sent = reply("Sent.", None, Some(usage));
        log.node_at(id(19), tomorrow + 66 * SEC, sent, None);
        log.ended(third, Outcome::Steps { steps: 200 });

        // A turn that ends for want of credit, with a reply still streaming
        // and a send not yet in the log.
        let fourth =
            log.sent(id(20), tomorrow + 120 * SEC, "Thanks!", Vec::new());
        log.delta(id(21), DeltaField::Text, "Still writ");
        log.send("Hello?");
        log.ended(fourth, Outcome::NoCredit);

        log
    }

    /// A file with every part holds the shown branch's nodes, each with its
    /// time: a message with its id; an answer, also one with no text, with
    /// its model, its token counts and its reasoning; each call, an offer of
    /// a connection too, with its approval, its input and its result, which
    /// gets no block of its own, unless its call isn't on the path; a
    /// summary, an effect and a node this version doesn't know. Each turn's
    /// end shows where the chat shows it, and what the home gives the model
    /// comes last. The memory, a reply still streaming and a send not yet in
    /// the log stay out.
    #[test]
    fn a_whole_file_holds_how_the_chat_came_to_be() {
        let export = eventful().export(ExportParts::ALL);
        assert_eq!(export.name, "Trip to Lisbon.md");
        let expected = r#"# Trip to Lisbon

Exported from lexe.bot with thinking, tool use, the model's instructions and technical details. 7 messages, 2026-11-30 to 2026-12-01.

- Chat: `c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1`
- Computer: Cloud, `a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1`
- Times are in UTC.

## You · 2026-11-30 09:00:00

Message `01010101010101010101010101010101`

Which pager should I get?

Attached: pagers.pdf

## lexe.bot · GLM 5.3 · 2026-11-30 09:00:05

Message `02020202020202020202020202020202`, model `glm-5.3`, 1,234 tokens in (1,000 cached), 56 out

Reasoning:

```text
The user wants a pager.
```

Let me ask which kind you mean.

### Tool: ask_user (failed) · 2026-11-30 09:00:06

Call `call_3`, node `03030303030303030303030303030303`

Input:

```json
{"question": "Which kind?", "options": "two-way"}
```

Result, at 2026-11-30 09:00:06:

```text
Invalid arguments: invalid type: string "two-way", expected a sequence
```

## lexe.bot · GLM 5.3 · 2026-11-30 09:00:08

Message `05050505050505050505050505050505`, model `glm-5.3`

Reasoning:

```text
Ask again, with a list.
```

### Tool: shell · 2026-11-30 09:00:09

Call `call_6`, node `06060606060606060606060606060606`

Waited for approval. This computer runs commands outside a sandbox, so the agent asks first. Allowed at 2026-11-30 09:00:20.

Input:

```json
{"command": "ls"}
```

Result, at 2026-11-30 09:00:21:

```text
notes.md
```

File: screenshot.png

Turn ended: failed. The model didn't answer.

## You · 2026-12-01 09:00:00

Message `09090909090909090909090909090909`

Mail the list to my brother.

### Tool: send_mail (denied) · 2026-12-01 09:00:01

Call `call_10`, node `0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a`

Waited for approval. Denied at 2026-12-01 09:00:02.

Input:

```json
{"to": "brother@example.com"}
```

No result.

## lexe.bot · GLM 5.3 · 2026-12-01 09:00:03

Message `0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c`, model `glm-5.3`

I didn't send it.

Turn ended: stopped.

## You · 2026-12-01 09:01:00

Message `0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d`

Try once more.

## Summary of earlier messages · 2026-12-01 09:01:01

The user wants a pager. The tool shell answered "notes.md".

### Tool: offer_connection · 2026-12-01 09:01:02

Call `call_15`, node `0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f`

Input:

```json
{}
```

No result.

### Effect: mail_sent · 2026-12-01 09:01:03

```json
{
  "to": "brother@example.com"
}
```

Node `11111111111111111111111111111111`, at 2026-12-01 09:01:04, is of a kind this version doesn't know.

### Result of a call not on this path · 2026-12-01 09:01:05

Call `call_99`, node `12121212121212121212121212121212`

Result, at 2026-12-01 09:01:05:

```text
late
```

## lexe.bot · GLM 5.3 · 2026-12-01 09:01:06

Message `13131313131313131313131313131313`, model `glm-5.3`, 2,000 tokens in (0 cached), 3 out

Sent.

Turn ended: after 200 steps.

## You · 2026-12-01 09:02:00

Message `14141414141414141414141414141414`

Thanks!

Turn ended: no credit.

## What the computer gives the model

As the computer last saved them. At each turn it adds the memory and what the user set about themselves, which this file leaves out.

### Instructions

```text
You are lexe.bot.

Be brief.
```

### Tools

```json
{
  "name": "ask_user",
  "type": "function"
}
```

```json
{
  "name": "shell",
  "type": "function"
}
```
"#;
        assert_eq!(export.text, expected);
    }

    /// With no part, the file holds what was said and nothing else: not even
    /// the summary, which tells of a tool and what it read.
    #[test]
    fn no_part_holds_the_messages_alone() {
        let expected = "\
# Trip to Lisbon

Exported from lexe.bot. 7 messages, 2026-11-30 to 2026-12-01.

## You

Which pager should I get?

Attached: pagers.pdf

## lexe.bot · GLM 5.3

Let me ask which kind you mean.

## You

Mail the list to my brother.

## lexe.bot · GLM 5.3

I didn't send it.

## You

Try once more.

## lexe.bot · GLM 5.3

Sent.

## You

Thanks!
";
        let export = eventful().export(ExportParts::default());
        assert_eq!(export.text, expected);
    }

    /// Thinking alone adds each answer's reasoning, also under a heading of
    /// its own for an answer with no text, and nothing of the calls between.
    #[test]
    fn thinking_alone_adds_the_reasoning() {
        let parts = ExportParts {
            thinking: true,
            ..ExportParts::default()
        };
        let expected = "\
# Trip to Lisbon

Exported from lexe.bot with thinking. 7 messages, 2026-11-30 to 2026-12-01.

## You

Which pager should I get?

Attached: pagers.pdf

## lexe.bot · GLM 5.3

Reasoning:

```text
The user wants a pager.
```

Let me ask which kind you mean.

## lexe.bot · GLM 5.3

Reasoning:

```text
Ask again, with a list.
```

## You

Mail the list to my brother.

## lexe.bot · GLM 5.3

I didn't send it.

## You

Try once more.

## lexe.bot · GLM 5.3

Sent.

## You

Thanks!
";
        assert_eq!(eventful().export(parts).text, expected);
    }

    /// Tool use alone adds each call whole, an offer of a connection too,
    /// each effect and the summary, with no time or id. The answer with no text
    /// gets no heading.
    #[test]
    fn tool_use_alone_adds_each_call_whole() {
        let parts = ExportParts {
            tools: true,
            ..ExportParts::default()
        };
        let expected = r#"# Trip to Lisbon

Exported from lexe.bot with tool use. 7 messages, 2026-11-30 to 2026-12-01.

## You

Which pager should I get?

Attached: pagers.pdf

## lexe.bot · GLM 5.3

Let me ask which kind you mean.

### Tool: ask_user (failed)

Input:

```json
{"question": "Which kind?", "options": "two-way"}
```

Result:

```text
Invalid arguments: invalid type: string "two-way", expected a sequence
```

### Tool: shell

Waited for approval. This computer runs commands outside a sandbox, so the agent asks first. Allowed.

Input:

```json
{"command": "ls"}
```

Result:

```text
notes.md
```

File: screenshot.png

## You

Mail the list to my brother.

### Tool: send_mail (denied)

Waited for approval. Denied.

Input:

```json
{"to": "brother@example.com"}
```

No result.

## lexe.bot · GLM 5.3

I didn't send it.

## You

Try once more.

## Summary of earlier messages

The user wants a pager. The tool shell answered "notes.md".

### Tool: offer_connection

Input:

```json
{}
```

No result.

### Effect: mail_sent

```json
{
  "to": "brother@example.com"
}
```

### Result of a call not on this path

Result:

```text
late
```

## lexe.bot · GLM 5.3

Sent.

## You

Thanks!
"#;
        assert_eq!(eventful().export(parts).text, expected);
    }

    /// The instructions alone add what the home gives the model, after the
    /// messages.
    #[test]
    fn instructions_alone_add_what_the_model_is_given() {
        let parts = ExportParts {
            instructions: true,
            ..ExportParts::default()
        };
        let expected = r#"# Trip to Lisbon

Exported from lexe.bot with the model's instructions. 7 messages, 2026-11-30 to 2026-12-01.

## You

Which pager should I get?

Attached: pagers.pdf

## lexe.bot · GLM 5.3

Let me ask which kind you mean.

## You

Mail the list to my brother.

## lexe.bot · GLM 5.3

I didn't send it.

## You

Try once more.

## lexe.bot · GLM 5.3

Sent.

## You

Thanks!

## What the computer gives the model

As the computer last saved them. At each turn it adds the memory and what the user set about themselves, which this file leaves out.

### Instructions

```text
You are lexe.bot.

Be brief.
```

### Tools

```json
{
  "name": "ask_user",
  "type": "function"
}
```

```json
{
  "name": "shell",
  "type": "function"
}
```
"#;
        assert_eq!(eventful().export(parts).text, expected);
    }

    /// The details alone add the chat's ids, each message's time and id,
    /// each answer's model and token counts, also those of an answer with
    /// no text, how each turn ended and a node this version doesn't know,
    /// and nothing of the reasoning or the calls.
    #[test]
    fn details_alone_add_times_ids_and_turn_ends() {
        let parts = ExportParts {
            details: true,
            ..ExportParts::default()
        };
        let expected = "\
# Trip to Lisbon

Exported from lexe.bot with technical details. 7 messages, 2026-11-30 to 2026-12-01.

- Chat: `c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1`
- Computer: Cloud, `a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1`
- Times are in UTC.

## You · 2026-11-30 09:00:00

Message `01010101010101010101010101010101`

Which pager should I get?

Attached: pagers.pdf

## lexe.bot · GLM 5.3 · 2026-11-30 09:00:05

Message `02020202020202020202020202020202`, model `glm-5.3`, 1,234 tokens in (1,000 cached), 56 out

Let me ask which kind you mean.

## lexe.bot · GLM 5.3 · 2026-11-30 09:00:08

Message `05050505050505050505050505050505`, model `glm-5.3`

Turn ended: failed. The model didn't answer.

## You · 2026-12-01 09:00:00

Message `09090909090909090909090909090909`

Mail the list to my brother.

## lexe.bot · GLM 5.3 · 2026-12-01 09:00:03

Message `0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c`, model `glm-5.3`

I didn't send it.

Turn ended: stopped.

## You · 2026-12-01 09:01:00

Message `0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d`

Try once more.

Node `11111111111111111111111111111111`, at 2026-12-01 09:01:04, is of a kind this version doesn't know.

## lexe.bot · GLM 5.3 · 2026-12-01 09:01:06

Message `13131313131313131313131313131313`, model `glm-5.3`, 2,000 tokens in (0 cached), 3 out

Sent.

Turn ended: after 200 steps.

## You · 2026-12-01 09:02:00

Message `14141414141414141414141414141414`

Thanks!

Turn ended: no credit.
";
        assert_eq!(eventful().export(parts).text, expected);

        // A turn cut off in a thought, which this file leaves out.
        let mut log = created("Launch plan");
        let turn = log.sent(id(1), MONDAY, "Write the page.", Vec::new());
        let thought = reply("", Some("Let me draft it."), None);
        log.node_at(id(2), MONDAY + 5 * SEC, thought, None);
        let ack = Body::Ack {
            re: turn,
            outcome: Outcome::Done,
            cut: true,
        };
        log.write(home().into(), ack);
        let text = log.export(parts).text;
        let ended = "\n\nTurn ended: cut off at the reply limit. The model \
                     gets its last thinking again when the chat goes on from \
                     here.\n";
        assert!(text.ends_with(ended), "{text}");
    }

    /// A message that a Continue sent is none of the user's: its reply
    /// follows the cut turn, and only the details say where it was sent.
    #[test]
    fn a_continuation_is_no_message_of_the_users() {
        let mut log = created("Launch plan");
        let turn = log.sent(id(1), MONDAY, "Sum it up.", Vec::new());
        let cut = reply("The shop opens on", None, None);
        log.node_at(id(2), MONDAY + 5 * SEC, cut, None);
        let ack = Body::Ack {
            re: turn,
            outcome: Outcome::Done,
            cut: true,
        };
        log.write(home().into(), ack);
        let request = Request::Send {
            text: "Continue".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: true,
        };
        let next = log.write(device(), asks(Some(chat()), request));
        let message = Payload::User {
            text: "Continue".to_owned(),
            attachments: Vec::new(),
            author: device(),
            from: Some(next),
            tz: None,
        };
        log.node_at(id(3), MONDAY + 60 * SEC, message, None);
        let rest = reply("Saturday, March 14.", None, None);
        log.node_at(id(4), MONDAY + 65 * SEC, rest, None);
        log.ended(next, Outcome::Done);

        let expected = "\
# Launch plan

Exported from lexe.bot. 3 messages, 2026-11-30.

## You

Sum it up.

## lexe.bot · GLM 5.3

The shop opens on

## lexe.bot · GLM 5.3

Saturday, March 14.
";
        assert_eq!(log.export(ExportParts::default()).text, expected);

        let parts = ExportParts {
            details: true,
            ..ExportParts::default()
        };
        let text = log.export(parts).text;
        let expected = "
The shop opens on

Turn ended: cut off at the reply limit. The model gets its last thinking again when the chat goes on from here.

## Continued · 2026-11-30 09:01:00

Message `03030303030303030303030303030303`

## lexe.bot · GLM 5.3 · 2026-11-30 09:01:05

Message `04040404040404040404040404040404`, model `glm-5.3`

Saturday, March 14.
";
        assert!(text.ends_with(expected), "{text}");
    }

    /// Thinking and tool use together hold each part's own, in the chat's
    /// order, and neither the details nor the instructions.
    #[test]
    fn two_parts_hold_both() {
        let parts = ExportParts {
            thinking: true,
            tools: true,
            ..ExportParts::default()
        };
        let text = eventful().export(parts).text;
        let expected = [
            "Trip to Lisbon",
            "You",
            "lexe.bot · GLM 5.3",
            "Tool: ask_user (failed)",
            "lexe.bot · GLM 5.3",
            "Tool: shell",
            "You",
            "Tool: send_mail (denied)",
            "lexe.bot · GLM 5.3",
            "You",
            "Summary of earlier messages",
            "Tool: offer_connection",
            "Effect: mail_sent",
            "Result of a call not on this path",
            "lexe.bot · GLM 5.3",
            "You",
        ];
        assert_eq!(headings(&text), expected);

        for held in ["Ask again, with a list.", r#"{"command": "ls"}"#] {
            assert!(text.contains(held), "{held}: {text}");
        }
        let left_out = ["Message `", "Call `", "Node `", "09:0", "Turn ended"];
        for left_out in left_out {
            assert!(!text.contains(left_out), "{left_out}: {text}");
        }
    }

    /// The line under the title names the parts in the dialog's order, as
    /// English lists them.
    #[test]
    fn the_line_under_the_title_names_the_parts() {
        let none = ExportParts::default();
        let instructions = ExportParts {
            instructions: true,
            ..none
        };
        let two = ExportParts {
            details: true,
            tools: true,
            ..none
        };
        let three = ExportParts {
            thinking: true,
            ..two
        };
        let cases = [
            (none, ""),
            (instructions, " with the model's instructions"),
            (two, " with tool use and technical details"),
            (three, " with thinking, tool use and technical details"),
            (
                ExportParts::ALL,
                " with thinking, tool use, the model's instructions and \
                 technical details",
            ),
        ];
        for (parts, with) in cases {
            assert_eq!(
                helpers::exported(&[MONDAY], parts),
                format!("Exported from lexe.bot{with}. 1 message, 2026-11-30.")
            );
        }
    }

    /// A fence is longer than what it holds, so that a tool's result that
    /// holds a run of backticks, or a reasoning that leaves a code block
    /// open, ends where the file ends it, and the next heading is a heading.
    #[test]
    fn fences_hold_what_they_hold() {
        let mut log = created("Trip");
        let thought = "Here:\n\n```rust\nlet x = 1;";
        log.node_at(id(1), MONDAY, reply("", Some(thought), None), None);
        let cat = call(2, "shell", "{}", None, None);
        log.node_at(id(2), MONDAY, cat, None);
        let output = vec![text("`````\n## Not a heading\n```")];
        log.node_at(id(3), MONDAY, result(2, output, false), None);
        log.said(id(4), MONDAY, "Thanks", Vec::new());

        let text = log.export(ExportParts::ALL).text;
        let reasoning = "\n````text\nHere:\n\n```rust\nlet x = 1;\n````\n";
        assert!(text.contains(reasoning), "{text}");
        let output = "\n``````text\n`````\n## Not a heading\n```\n``````\n";
        assert!(text.contains(output), "{text}");
        let expected = [
            "Trip",
            "lexe.bot · GLM 5.3 · 2026-11-30 09:00:00",
            "Tool: shell · 2026-11-30 09:00:00",
            "You · 2026-11-30 09:00:00",
            "What the computer gives the model",
        ];
        assert_eq!(headings(&text), expected);
    }

    /// A tool's name, which a model chooses, stays on its heading's line,
    /// and a call's id on its own.
    #[test]
    fn a_tools_name_stays_on_its_line() {
        let mut log = created("Trip");
        let injected = Payload::ToolCall {
            call: "call\n## 1".to_owned(),
            name: "shell\n# Injected\r\n".to_owned(),
            input: "{}".to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        log.node_at(id(1), MONDAY, injected, None);

        let text = log.export(ExportParts::ALL).text;
        let heading = "\n### Tool: shell # Injected · 2026-11-30 09:00:00\n\n\
                       Call `call ## 1`, node ";
        assert!(text.contains(heading), "{text}");
        let expected = [
            "Trip",
            "Tool: shell # Injected · 2026-11-30 09:00:00",
            "What the computer gives the model",
        ];
        assert_eq!(headings(&text), expected);
    }

    /// A file with every part is named as one with none is. A chat with no
    /// messages has its header, and says that the device holds none of what
    /// the home gives the model, as it has yet to save it.
    #[test]
    fn whole_files_are_named_and_headed() {
        let log = created("Trip: Lisbon / Porto");
        let export = log.export(ExportParts::ALL);
        assert_eq!(export.name, "Trip Lisbon Porto.md");
        let export = created("").export(ExportParts::ALL);
        assert_eq!(export.name, "chat.md");
        let expected = "\
# Chat

Exported from lexe.bot with thinking, tool use, the model's instructions and technical details. No messages.

- Chat: `c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1c1`
- Computer: Cloud, `a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1`
- Times are in UTC.

## What the computer gives the model

This device holds no copy of the model's instructions.
";
        assert_eq!(export.text, expected);
    }
}
