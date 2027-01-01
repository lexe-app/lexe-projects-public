//! Build a preview and a fixed copy from selected chat messages.

use std::{borrow::Cow, collections::BTreeSet};

use lexe_bot_core::{
    ids::{AccountNumber, ChatId, NodeId},
    log::{Node, Payload},
    share::{Document, Metadata},
};

use crate::{
    account::AccountState,
    export::{ASSISTANT_SPEAKER, Markdown, USER_SPEAKER, message_count},
};

const TITLE: &str = "Chat snapshot";
const FILE_NAME: &str = "chat-snapshot.md";

pub(crate) struct SnapshotSelection {
    /// The last eligible message in the selection, on the displayed branch.
    pub through: NodeId,
    /// Messages the person unticked, which can include `through`.
    pub omitted: BTreeSet<NodeId>,
}

/// The exact Markdown source the person reviews before sharing.
pub(crate) struct ChatSnapshotView {
    text: String,
}

impl ChatSnapshotView {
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

impl AccountState {
    /// Builds a snapshot if the endpoint is still on the displayed branch
    /// and the selection contains at least one message.
    pub(crate) fn snapshot(
        &self,
        chat: &ChatId,
        selection: &SnapshotSelection,
        account: AccountNumber,
        email: Option<&str>,
    ) -> Option<ChatSnapshotView> {
        let path = self.model.path(chat);
        let last = path.iter().position(|node| node.id == selection.through)?;
        self.snapshot_message(path[last])?;

        let grouped = account.to_string();
        let digits = account.get().to_string();
        let email = email.filter(|email| !email.is_empty());
        let email = email.map(str::to_ascii_lowercase);
        let mut written = Vec::new();
        let mut body = Markdown::default();
        for node in &path[..=last] {
            if selection.omitted.contains(&node.id) {
                continue;
            }
            let Some((speaker, text)) = self.snapshot_message(node) else {
                continue;
            };
            written.push(node.at);
            body.line(&format!("## {speaker}"));
            let text =
                redact_account(text, [&grouped, &digits], email.as_deref());
            body.quote(&text);
        }
        if written.is_empty() {
            return None;
        }

        let mut file = Markdown::default();
        file.line(&format!("# {TITLE}"));
        let count = message_count(&written);
        file.line(&format!("{count}."));
        file.append(body);
        Some(ChatSnapshotView {
            text: file.into_text(),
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
