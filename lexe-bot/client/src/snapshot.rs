//! Build a preview and a fixed copy from selected chat messages.

use std::borrow::Cow;

use lexe_bot_core::{
    ids::{AccountNumber, ChatId, HomeId, NodeId},
    log::{Node, Payload},
    share::{Document, Metadata, ShareId},
};
use lexe_crypto::rng::SysRng;

use crate::{
    account::AccountState,
    export::{ASSISTANT_SPEAKER, Markdown, USER_SPEAKER, message_count},
    intent::Secret,
    view::{SnapshotMessageView, SnapshotReviewView, SnapshotStatus},
};

const TITLE: &str = "Chat snapshot";
const FILE_NAME: &str = "chat-snapshot.md";

pub(crate) struct SnapshotReview {
    pub id: NodeId,
    pub chat: ChatId,
    pub home: HomeId,
    messages: Vec<SnapshotMessage>,
    preview: ChatSnapshotView,
    status: SnapshotStatus,
}

struct SnapshotMessage {
    at: u64,
    text: String,
    view: SnapshotMessageView,
}

/// The exact Markdown source the person reviews before sharing.
#[derive(Clone)]
pub(crate) struct ChatSnapshotView {
    text: String,
}

impl ChatSnapshotView {
    fn new<'a>(
        messages: impl Iterator<Item = (u64, &'a str, &'a str)>,
    ) -> Self {
        let mut written = Vec::new();
        let mut body = Markdown::default();
        for (at, speaker, text) in messages {
            written.push(at);
            body.line(&format!("## {speaker}"));
            body.quote(text);
        }
        let mut file = Markdown::default();
        file.line(&format!("# {TITLE}"));
        let count = message_count(&written);
        file.line(&format!("{count}."));
        file.append(body);
        Self {
            text: file.into_text(),
        }
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) fn into_document(self) -> Document {
        Document {
            metadata: Metadata {
                file_name: FILE_NAME.to_owned(),
                title: TITLE.to_owned(),
                media_type: "text/markdown".to_owned(),
            },
            data: self.text.into_bytes(),
        }
    }
}

impl SnapshotReview {
    fn render(messages: &[SnapshotMessage]) -> ChatSnapshotView {
        let selected = messages.iter().filter(|message| message.view.included);
        ChatSnapshotView::new(selected.map(|message| {
            (
                message.at,
                message.view.speaker.as_str(),
                message.text.as_str(),
            )
        }))
    }

    pub fn view(&self) -> SnapshotReviewView {
        SnapshotReviewView {
            id: self.id.to_string(),
            messages: self
                .messages
                .iter()
                .map(|message| message.view.clone())
                .collect(),
            text: self.preview.text().to_owned(),
            status: self.status.clone(),
        }
    }

    pub fn select(&mut self, message: &str, included: bool) {
        if !self.editable() {
            return;
        }
        let count = self.messages.iter().filter(|m| m.view.included).count();
        if !included && count <= 1 {
            return;
        }
        if let Some(message) =
            self.messages.iter_mut().find(|m| m.view.id == message)
            && message.view.included != included
        {
            message.view.included = included;
            self.preview = Self::render(&self.messages);
        }
    }

    pub fn start(&mut self) -> Option<Document> {
        if !self.editable() {
            return None;
        }
        self.status = SnapshotStatus::Sharing;
        Some(self.preview.clone().into_document())
    }

    pub fn finish(&mut self, result: Result<ShareId, String>) {
        if self.status == SnapshotStatus::Sharing {
            self.status = match result {
                Ok(id) => SnapshotStatus::Shared {
                    id: Secret::new(id.as_str()),
                },
                Err(why) => SnapshotStatus::Failed { why },
            };
        }
    }

    fn editable(&self) -> bool {
        matches!(
            self.status,
            SnapshotStatus::Reviewing | SnapshotStatus::Failed { .. }
        )
    }
}

impl AccountState {
    /// Freezes the eligible messages through `through` on the displayed branch.
    pub(crate) fn snapshot(
        &self,
        chat: ChatId,
        home: HomeId,
        through: NodeId,
        account: AccountNumber,
        email: Option<&str>,
    ) -> Option<SnapshotReview> {
        let path = self.model.path(&chat);
        let last = path.iter().position(|node| node.id == through)?;
        self.snapshot_message(path[last])?;

        let grouped = account.to_string();
        let digits = account.get().to_string();
        let email = email.filter(|email| !email.is_empty());
        let email = email.map(str::to_ascii_lowercase);
        let messages = path[..=last]
            .iter()
            .filter_map(|node| {
                let (speaker, text) = self.snapshot_message(node)?;
                let text =
                    redact_account(text, [&grouped, &digits], email.as_deref());
                Some(SnapshotMessage {
                    at: node.at,
                    view: SnapshotMessageView {
                        id: node.id.to_string(),
                        speaker: speaker.to_owned(),
                        excerpt: excerpt(&text),
                        included: true,
                    },
                    text: text.into_owned(),
                })
            })
            .collect::<Vec<_>>();
        let preview = SnapshotReview::render(&messages);
        Some(SnapshotReview {
            id: NodeId::from_rng(&mut SysRng::new()),
            chat,
            home,
            messages,
            preview,
            status: SnapshotStatus::Reviewing,
        })
    }

    fn snapshot_message<'a>(
        &self,
        node: &'a Node,
    ) -> Option<(&'static str, &'a str)> {
        match &node.payload {
            Payload::User { text, .. }
                if !text.trim().is_empty() && !self.continues(node) =>
                Some((USER_SPEAKER, text)),
            Payload::Assistant { text, .. } if !text.trim().is_empty() =>
                Some((ASSISTANT_SPEAKER, text)),
            _ => None,
        }
    }
}

fn excerpt(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(200) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn redact_account<'a>(
    text: &'a str,
    numbers: [&str; 2],
    email: Option<&str>,
) -> Cow<'a, str> {
    const OMITTED: &str = "(account detail omitted)";
    let mut redacted = Cow::Borrowed(text);
    if let Some(email) = email {
        // ASCII case folding preserves byte offsets in the original text.
        let folded = text.to_ascii_lowercase();
        let mut matches = folded.match_indices(email).peekable();
        if matches.peek().is_some() {
            let mut out = String::new();
            let mut end = 0;
            for (start, found) in matches {
                out.push_str(&text[end..start]);
                out.push_str(OMITTED);
                end = start + found.len();
            }
            out.push_str(&text[end..]);
            redacted = Cow::Owned(out);
        }
    }
    for number in numbers {
        if redacted.contains(number) {
            redacted = Cow::Owned(redacted.replace(number, OMITTED));
        }
    }
    redacted
}

#[cfg(test)]
mod tests;
