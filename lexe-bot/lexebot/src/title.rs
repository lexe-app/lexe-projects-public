//! A new chat starts with its first line as the title. After the first
//! turn, the home may ask a model for a better title. A chat that a routine
//! gave a name ([`OwnChat::name`](lexe_bot_core::log::OwnChat::name)) starts
//! with that instead, and keeps it, unless it is the same as the first line.

use std::{sync::Arc, time::Duration};

use lexe_bot_agent::provider::{self, Message, Response, Stop};
use lexe_bot_core::{
    ids::{ChatId, HomeId, ModelId, NodeId},
    log::{
        BlobRef, Body, Node, Payload, Request,
        model::{Chat, Model, PendingRequest},
    },
    text,
};
use serde_json::Map;

use crate::{home::Home, plan::Rules};

/// What the model is told to write.
pub const INSTRUCTION: &str = "Write a title for this conversation. Answer \
                               with the title alone: at most six words, in \
                               the language the person wrote in, with no \
                               quotation marks and no full stop at the end.";

/// The most characters of a title.
const MAX_CHARS: usize = 60;
/// The most characters the model reads of the person's first message.
const MAX_WROTE: usize = 2_000;
/// The most characters the model reads of the answer.
const MAX_ANSWER: usize = 1_000;
/// The most tokens the model may write. A request can't ask every model
/// not to reason, and a model's reasoning counts, so this leaves it room.
const MAX_TOKENS: u32 = 2_048;
/// How long the home waits for the model's title, and for the log to take
/// it.
pub(super) const BOUND: Duration = Duration::from_secs(20);

/// What an incognito chat's title is made from: the person's one message,
/// and what the model answered it.
pub(crate) struct Opening {
    wrote: String,
    answers: Vec<String>,
}

impl Opening {
    /// The opening of the chat whose path is `nodes`, unless the person has
    /// written again.
    pub(crate) fn of(nodes: &[Node]) -> Option<Self> {
        let mut wrote = nodes.iter().filter_map(|node| match &node.payload {
            Payload::User { text, .. } => Some(text),
            _ => None,
        });
        let (Some(text), None) = (wrote.next(), wrote.next()) else {
            return None;
        };
        let mut opening = Self {
            wrote: text.clone(),
            answers: Vec::new(),
        };
        nodes.iter().for_each(|node| opening.push(node));
        Some(opening)
    }

    /// Adds what `node`, the path's next, answers.
    pub(crate) fn push(&mut self, node: &Node) {
        self.answers.extend(answer(node).map(str::to_owned));
    }

    /// Asks `writer` for the title.
    pub(crate) fn request(self, writer: ModelId) -> provider::Request {
        request(writer, &self.wrote, &[], &self.answers.join("\n\n"))
    }
}

/// A new chat's title as the home creates it: its first message's first
/// line without the marks of its quotes, lists and emphasis
/// ([`text::title_line`]), or for a message of files alone its first file's
/// name, shortened.
pub fn first(text: &str, attachments: &[BlobRef]) -> String {
    let line = text::title_line(text);
    let file = attachments.first().and_then(|blob| blob.name.as_deref());
    let line = match line.is_empty() {
        true => file.unwrap_or_default().trim(),
        false => &line,
    };
    match line.is_empty() {
        true => "New chat".to_owned(),
        false => cut(line, MAX_CHARS),
    }
}

/// Asks for a title in the background if `opener` created `chat`.
/// A home that stops or halts first leaves the original title in place.
pub fn retitle(home: &Arc<Home>, chat: ChatId, opener: &PendingRequest) {
    let Request::NewChat {
        text, attachments, ..
    } = &opener.request
    else {
        return;
    };
    let first = first(text, attachments);
    let request =
        home.log
            .read(|model| match due(model, home.id(), chat, &first) {
                Due::Now(found) | Due::Later(found) => {
                    let rules = Rules::of(home);
                    let writer = writer(&rules, model, found)?;
                    let request =
                        chat_request(model, writer, found, text, attachments);
                    Some((request, model.user_node(&opener.re)))
                }
                Due::Never => None,
            });
    let Some((request, message)) = request else {
        return;
    };
    let home = home.clone();
    tokio::spawn(async move {
        let titling = write_model_title(&home, chat, message, &first, request);
        tokio::select! {
            () = home.stopped() => (),
            () = home.log.halts() => (),
            titled = tokio::time::timeout(BOUND, titling) => if titled.is_err() {
                tracing::debug!("No title for chat {chat}: timed out");
            },
        }
    });
}

/// Whether the home may title a chat now, as the log is.
enum Due<'a> {
    /// The chat keeps its first title, and no change of it waits.
    Now(&'a Chat),
    /// A change of its model or effort waits, whose answer may be on its way
    /// with the first title.
    Later(&'a Chat),
    /// The chat is gone, its title has changed, a rename is pending, or
    /// the current revision confirms a model selection.
    Never,
}

/// Whether the home may title `chat`, whose first title was `first`, now.
/// A rename to `first` itself can't be told from none.
fn due<'a>(
    model: &'a Model,
    home: HomeId,
    chat: ChatId,
    first: &str,
) -> Due<'a> {
    let Some(found) = model.chat(&chat).filter(|found| found.title == first)
    else {
        return Due::Never;
    };

    // A title replaces the revision that confirms the choice, even
    // when the person selected the same model.
    if let Some(context) = model.selection_context(&chat)
        && model.selection_result(&chat, &context.selection).is_some()
    {
        return Due::Never;
    }

    let mut due = Due::Now(found);
    let changes = model
        .pending(&home)
        .filter(|pending| pending.chat == Some(chat));
    for pending in changes {
        match pending.request {
            Request::Rename { .. } => return Due::Never,
            Request::SetEffort { .. }
            | Request::SetModel { .. }
            | Request::SelectModel { .. } => due = Due::Later(found),
            _ => (),
        }
    }
    due
}

/// A title must respect the chat's level too.
pub(super) fn writer(
    rules: &Rules<'_>,
    model: &Model,
    chat: &Chat,
) -> Option<ModelId> {
    let writer = rules.tap.title_model()?;
    let level = rules.authorize(chat, writer).ok()?;
    rules.tap.check_lock(model, level).ok()?;
    Some(writer.clone())
}

/// The request for the title of `chat`, which opened with `text` and
/// `attachments`.
fn chat_request(
    model: &Model,
    writer: ModelId,
    chat: &Chat,
    text: &str,
    attachments: &[BlobRef],
) -> provider::Request {
    let answer = model
        .path(&chat.id)
        .into_iter()
        .filter_map(answer)
        .collect::<Vec<_>>()
        .join("\n\n");
    let names = attachments
        .iter()
        .filter_map(|blob| blob.name.as_deref())
        .collect::<Vec<_>>();
    request(writer, text, &names, &answer)
}

/// What `node` says in answer to the person, if anything.
fn answer(node: &Node) -> Option<&str> {
    match &node.payload {
        Payload::Assistant { text, .. } =>
            Some(text.trim()).filter(|text| !text.is_empty()),
        _ => None,
    }
}

/// The first message, the names of its attachments and the visible answer.
fn request(
    writer: ModelId,
    text: &str,
    names: &[&str],
    answer: &str,
) -> provider::Request {
    let mut parts = Vec::new();
    let text = text.trim();
    if !text.is_empty() {
        let wrote = cut(text, MAX_WROTE);
        parts.push(format!("The person wrote:\n{wrote}"));
    }
    if !names.is_empty() {
        let names = names.join("\n");
        parts.push(format!("The person attached:\n{names}"));
    }
    let began = cut(answer, MAX_ANSWER);
    parts.push(format!("The answer began:\n{began}"));
    provider::Request {
        model: writer,
        messages: vec![
            Message::System {
                text: INSTRUCTION.to_owned(),
            },
            Message::User {
                text: parts.join("\n\n"),
                images: Vec::new(),
            },
        ],
        tools: Vec::new(),
        max_tokens: Some(MAX_TOKENS),
        cache_key: None,
        cache_secret: None,
        params: Map::new(),
    }
}

/// For tests that hold the reply across log changes. The test bounds
/// each wait instead of racing the background task's deadline.
#[cfg(test)]
pub(super) async fn held_title(home: Arc<Home>, chat: ChatId, first: NodeId) {
    let (title, request) = home.log.read(|model| {
        let found = model.chat(&chat).unwrap();
        let writer = writer(&Rules::of(&home), model, found).unwrap();
        let request = chat_request(model, writer, found, &found.title, &[]);
        (found.title.clone(), request)
    });
    write_model_title(&home, chat, Some(first), &title, request).await;
}

/// Sends `request` and checks [`due`] again as the title enters the queue.
/// Log usage against the first message in the title's batch, or hand it
/// to the writer alone if the title must wait or is dropped.
async fn write_model_title(
    home: &Home,
    chat: ChatId,
    message: Option<NodeId>,
    first: &str,
    request: provider::Request,
) {
    let response = match home.tap.ask(request).await {
        Ok(response) => response,
        Err(error) =>
            return tracing::debug!("No title for chat {chat}: {error:?}"),
    };
    // The record of what the call used, which the first pass after the
    // response takes: to ride the title's batch, or else to hand alone.
    let mut used = message
        .zip(response.usage)
        .map(|(message, usage)| (message, response.model.clone(), usage));
    let mut record = |model: &Model| {
        let (message, called, usage) = used.take()?;
        home.usage_record(model, chat, message, called, usage)
    };

    let Some(title) = written(&response).filter(|title| title != first) else {
        if let Some(record) = home.log.read(record) {
            home.hand_usage(record);
        }
        return tracing::debug!("No title for chat {chat}: none given");
    };

    let mut applied = home.log.subscribe();
    loop {
        let mut wait = false;
        let written = home.log.append_if(|model| {
            let record = record(model);
            let found = match due(model, home.id(), chat, first) {
                Due::Now(found) => found,
                not_now => {
                    wait = matches!(not_now, Due::Later(_));
                    if let Some(record) = record {
                        home.hand_usage(record);
                    }
                    return Vec::new();
                }
            };
            let title = Body::Chat {
                chat,
                home: found.home,
                title: title.clone(),
                model: found.model.clone(),
                effort: found.effort.clone(),
                level: home.log.level(found),
                re: None,
            };
            [title].into_iter().chain(record).collect()
        });
        if let Err(error) = written.await {
            return tracing::debug!("No title for chat {chat}: {error}");
        }
        if !wait || applied.changed().await.is_err() {
            return;
        }
    }
}

/// The title `response` gives, unless it was cut off at the token bound,
/// where it may end mid-word.
pub(crate) fn written(response: &Response) -> Option<String> {
    match response.stop {
        Stop::Length => None,
        _ => cleaned(&response.text),
    }
}

/// The title the model's `answer` gives: its first line that isn't blank,
/// without control characters, those that could make it read as other than
/// it is ([`text::misleads`]), quotes, markdown, a leading "Title:" or a
/// full stop at its end, shortened. `None` if nothing is left.
fn cleaned(answer: &str) -> Option<String> {
    const DROPPED: &[char] = &['"', '“', '”', '„', '«', '»', '`', '*'];
    let dropped =
        |c: char| c.is_control() || text::misleads(c) || DROPPED.contains(&c);
    let line = answer.lines().find(|line| !line.trim().is_empty())?;
    let line = line.replace(dropped, "");
    let line = line.trim_start_matches('#').trim();
    let line = match line.get(..6) {
        Some(label) if label.eq_ignore_ascii_case("title:") => line[6..].trim(),
        _ => line,
    };
    let line = line.trim_matches(['\'', '‘', '’']);
    let line = line.strip_suffix(['.', '。']).unwrap_or(line).trim();
    (!line.is_empty()).then(|| cut(line, MAX_CHARS))
}

/// `text` cut at `max` characters, with an ellipsis if it was longer.
fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => [&text[..at], "…"].concat(),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn first_titles() {
        assert_eq!(first("Hi there\nmore", &[]), "Hi there");
        assert_eq!(first("  \n", &[]), "New chat");
        let long = "a".repeat(70);
        assert_eq!(first(&long, &[]), format!("{}…", "a".repeat(60)));
    }

    /// A first title drops the marks of emphasis, then is cut.
    #[test]
    fn first_titles_drop_emphasis() {
        let plan = "Can you plan **three days** in Lisbon?\nWe like food.";
        assert_eq!(first(plan, &[]), "Can you plan three days in Lisbon?");
        let long = format!("**{}**", "a".repeat(60));
        assert_eq!(first(&long, &[]), "a".repeat(60));
    }

    /// A first title drops a quote's markers, and a line of nothing else
    /// counts as an empty one.
    #[test]
    fn first_titles_drop_quote_markers() {
        let plan = "> **Plan** three days\n\nDoes this work?";
        assert_eq!(first(plan, &[]), "Plan three days");
        assert_eq!(first("> > deep", &[]), "deep");
        assert_eq!(first(">:(", &[]), ">:(");
        assert_eq!(first("> \n> a", &[]), "New chat");
    }

    /// A first title drops an item's bullet or number, and a line of nothing
    /// else counts as an empty one.
    #[test]
    fn first_titles_drop_list_markers() {
        assert_eq!(first("- **Plan** three days", &[]), "Plan three days");
        assert_eq!(first("1. Plan three days", &[]), "Plan three days");
        assert_eq!(first("1.5 litres", &[]), "1.5 litres");
        assert_eq!(first("- \n- a", &[]), "New chat");
    }

    /// The model's answer is cleaned to a title, or to none.
    #[test]
    fn answers_are_cleaned() {
        let long = "word ".repeat(40);
        let cut = format!("{}…", &long[..60]);
        let cases = [
            ("Garden plans", Some("Garden plans")),
            ("\"Garden plans\"", Some("Garden plans")),
            ("“Garden plans”", Some("Garden plans")),
            ("'Garden plans'", Some("Garden plans")),
            ("Title: Garden plans", Some("Garden plans")),
            ("**Title:** Garden plans.", Some("Garden plans")),
            ("# Garden plans", Some("Garden plans")),
            ("`Garden` *plans*", Some("Garden plans")),
            ("\n  \nGarden plans\nA second line", Some("Garden plans")),
            ("Garden\u{7}plans\u{1b}", Some("Gardenplans")),
            (
                "\u{202E}Garden\u{202C} \u{2066}👩\u{200D}🌾\u{2069}\u{200F}",
                Some("Garden 👩\u{200D}🌾"),
            ),
            (
                "Gar\u{200B}den\u{061C} pl\u{2060}ans\u{FEFF}\u{200E}",
                Some("Garden plans"),
            ),
            ("Max's garden", Some("Max's garden")),
            ("Plans for 2027.", Some("Plans for 2027")),
            ("庭の計画。", Some("庭の計画")),
            (long.as_str(), Some(cut.as_str())),
            ("", None),
            (" \n\t\n ", None),
            ("Title:", None),
            ("\"\"", None),
            ("\u{202E}\u{2066}\u{2069}\u{202C}", None),
        ];
        for (answer, title) in cases {
            let title = title.map(str::to_owned);
            assert_eq!(cleaned(answer), title, "{answer:?}");
        }
    }
}
