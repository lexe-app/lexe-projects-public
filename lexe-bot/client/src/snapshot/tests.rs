use lexe_bot_core::{
    enclave::PrivacyLevel,
    ids::{BlobHash, ModelId},
    log::{BlobRef, Body, Memory, Part, Prompt, SecretUse, UserSecret},
    session::DeltaField,
    share::{ShareKey, ShareRecord},
};
use lexe_byte_array::ByteArray;
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
use secrecy::{ExposeSecret, Secret};
use serde_json::{Map, json};

use super::*;
use crate::blocks::test::{Log, chat, home, id};

const AT: u64 = 1_796_029_200_000;
const NUMBER: u64 = 1_234_567_894;
const EMAIL: &str = "owner@example.test";
const OLD_SHARE_ID: &str = "a228a7768efa4aa18966ea119e7c4f76";

fn review(log: &Log, through: u8) -> Option<SnapshotReview> {
    let account = AccountNumber::new(NUMBER).unwrap();
    log.state
        .snapshot(chat(), home(), id(through), account, Some(EMAIL))
}

fn snapshot(log: &Log, through: u8) -> Option<ChatSnapshotView> {
    review(log, through).map(|review| review.preview)
}

fn reply(log: &mut Log, node: u8, text: &str) {
    log.node_at(
        id(node),
        AT,
        Payload::Assistant {
            text: text.to_owned(),
            reasoning: Some("hidden-reasoning".to_owned()),
            model: ModelId::from("private-model-id"),
            usage: None,
        },
        None,
    );
}

fn chat_log() -> Log {
    let mut log = Log::new();
    log.write(
        home().into(),
        Body::Chat {
            chat: chat(),
            home: home(),
            title: "private-chat-title".to_owned(),
            model: None,
            effort: None,
            level: Some(PrivacyLevel::Tee),
            re: None,
        },
    );
    log
}

fn fixture() -> Log {
    let mut log = chat_log();
    log.write(
        home().into(),
        Body::Prompt(Prompt {
            system: "system-text\n\n## Skills\nprivate-skill\n\n\
                     ## Connectors\nprivate-connector\n\n\
                     ## Accounts\nprivate-account-section"
                .to_owned(),
            tools: Vec::new(),
        }),
    );
    log.write(
        home().into(),
        Body::Memory(Memory {
            home: home(),
            text: "private-memory".to_owned(),
            rest: Map::new(),
        }),
    );
    log.write(
        home().into(),
        Body::Secret(UserSecret {
            home: home(),
            name: "vault-entry-name".to_owned(),
            uses: vec![SecretUse::Program],
            sites: Vec::new(),
        }),
    );
    let copy = ShareRecord {
        home: home(),
        id: OLD_SHARE_ID.parse().unwrap(),
        key: ShareKey::new(Secret::new([42; 32])),
        file_name: "private-shared-file.md".to_owned(),
        published_at: AT,
        revision: ShareRecord::FIRST_REVISION,
        source: None,
    };
    log.write(home().into(), Body::Share(copy));

    let file = |name: &str| BlobRef {
        hash: BlobHash::from_array([90; 32]),
        name: Some(name.to_owned()),
        media_type: "text/plain".to_owned(),
        size: 10,
        rest: Map::new(),
    };
    log.write(
        home().into(),
        Body::Node(Node {
            id: id(1),
            chat: chat(),
            parent: None,
            at: AT,
            re: None,
            payload: Payload::User {
                text: "How do I make tea?".to_owned(),
                attachments: vec![file("user-attachment.txt")],
                author: home().into(),
                from: None,
                tz: None,
            },
            harness: Some(r#"{"steering":"hidden-steering"}"#.to_owned()),
        }),
    );
    log.node_at(
        id(2),
        AT,
        Payload::ToolCall {
            call: "call_2".to_owned(),
            name: "private-tool-call".to_owned(),
            input: r#"{"query":"private-tool-input"}"#.to_owned(),
            gate: None,
            reason: None,
            preview: None,
        },
        None,
    );
    log.node_at(
        id(3),
        AT,
        Payload::ToolResult {
            call: "call_2".to_owned(),
            output: vec![
                Part::Text {
                    text: "raw-tool-result leaked-vault-value".to_owned(),
                },
                Part::Blob {
                    blob: file("tool-output.txt"),
                },
            ],
            is_error: false,
        },
        None,
    );
    log.node_at(
        id(4),
        AT,
        Payload::Effect {
            what: "private-tool-log".to_owned(),
            detail: json!({"log": "raw-tool-log"}),
        },
        None,
    );
    log.node_at(
        id(5),
        AT,
        Payload::Summary {
            text: "private-summary".to_owned(),
        },
        None,
    );
    reply(&mut log, 6, "Steep it for **three minutes**.");
    reply(
        &mut log,
        7,
        "A later reply with owner@EXAMPLE.test and 1234567894 (1234 567 894).",
    );
    log.delta(id(8), DeltaField::Text, "Still streaming");
    log.send("Unsent draft");
    log
}

fn assert_default_omits(excluded: &[&str]) {
    let view = snapshot(&fixture(), 6).unwrap();
    let text = view.text();
    assert!(text.contains("How do I make tea?"));
    assert!(text.contains("Steep it for **three minutes**."));
    for word in excluded {
        assert!(!text.contains(word), "unexpected {word:?} in {text}");
    }
}

#[test]
fn default_omits_later_replies() {
    assert_default_omits(&["A later reply", "Still streaming", "Unsent draft"]);
}

#[test]
fn default_omits_attachments_and_files() {
    assert_default_omits(&["user-attachment.txt", "tool-output.txt"]);
}

#[test]
fn default_omits_system_text() {
    assert_default_omits(&["system-text"]);
}

#[test]
fn default_omits_memories() {
    assert_default_omits(&["private-memory"]);
}

#[test]
fn default_omits_skills() {
    assert_default_omits(&["private-skill"]);
}

#[test]
fn default_omits_connector_and_account_sections() {
    assert_default_omits(&["private-connector", "private-account-section"]);
}

#[test]
fn default_omits_hidden_steering() {
    assert_default_omits(&["hidden-steering"]);
}

#[test]
fn default_omits_tool_calls() {
    assert_default_omits(&["private-tool-call", "private-tool-input"]);
}

#[test]
fn default_omits_tool_results() {
    assert_default_omits(&["raw-tool-result"]);
}

#[test]
fn default_omits_tool_logs() {
    assert_default_omits(&[
        "private-tool-log",
        "raw-tool-log",
        "private-summary",
    ]);
}

#[test]
fn selecting_every_message_keeps_private_data_out() {
    let log = fixture();
    let copy_id = OLD_SHARE_ID.parse().unwrap();
    let copy = log.state.model.share(&copy_id).unwrap();
    let link = copy.link().to_url();
    let view = snapshot(&log, 7).unwrap();
    assert!(
        view.text()
            .contains("A later reply with (account detail omitted)")
    );
    let expected_absent = [
        "hidden-reasoning",
        "leaked-vault-value",
        "owner@EXAMPLE.test",
        "1234567894",
        "1234 567 894",
        "private-chat-title",
        "private-model-id",
        "private-shared-file.md",
        "vault-entry-name",
        link.expose_secret().as_str(),
        OLD_SHARE_ID,
    ];
    for value in expected_absent {
        assert!(!view.text().contains(value));
    }
}

#[test]
fn preview_is_the_exact_document_text() {
    let view = snapshot(&fixture(), 6).unwrap();
    let preview = view.text().as_bytes().to_vec();
    let document = view.into_document();
    assert_eq!(document.data, preview);
    assert_eq!(document.metadata.file_name, "chat-snapshot.md");
    assert_eq!(document.metadata.title, "Chat snapshot");
    assert_eq!(document.metadata.media_type, "text/markdown");
}

#[test]
fn same_input_gives_the_same_document() {
    let log = fixture();
    let first = snapshot(&log, 6).unwrap().into_document();
    let second = snapshot(&log, 6).unwrap().into_document();
    assert!(first == second);
}

#[test]
fn appending_replies_leaves_the_document_fixed() {
    let mut log = fixture();
    let mut review = review(&log, 7).unwrap();
    let before = review.view();
    reply(&mut log, 9, "New reply");
    assert_eq!(review.view(), before);
    review.select(&id(6).to_string(), false);
    let shown = review.view();
    assert!(!shown.text.contains("New reply"));
    let document = review.start().unwrap();
    assert_eq!(document.data, shown.text.as_bytes());
    assert!(review.start().is_none());
}

#[test]
fn unticking_messages_keeps_their_text_out() {
    let log = fixture();
    let mut review = review(&log, 6).unwrap();
    review.select(&id(6).to_string(), false);
    assert_eq!(
        review.preview.text(),
        "# Chat snapshot\n\n1 message, 2026-11-30.\n\n## You\n\n\
         > How do I make tea?\n",
    );
    review.select(&id(1).to_string(), false);
    assert!(review.view().messages[0].included);
}

#[test]
fn an_endpoint_off_the_displayed_branch_is_refused() {
    let mut log = fixture();
    log.write(
        home().into(),
        Body::Head {
            chat: chat(),
            head: Some(id(1)),
            re: None,
        },
    );
    assert!(snapshot(&log, 6).is_none());
}

#[test]
fn message_markdown_cannot_escape_its_speaker() {
    let mut log = chat_log();
    let message = "# Message heading\r\n\r## You\n\n```text\nunclosed";
    reply(&mut log, 1, message);
    reply(&mut log, 2, "The next message");
    let view = snapshot(&log, 2).unwrap();

    let mut quote_depth = 0;
    let mut headings = Vec::new();
    for event in Parser::new(view.text()) {
        match event {
            Event::Start(Tag::BlockQuote(_)) => quote_depth += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote_depth -= 1,
            Event::Start(Tag::Heading { level, .. }) => {
                headings.push((quote_depth, level));
            }
            _ => (),
        }
    }
    use HeadingLevel::{H1, H2};
    assert_eq!(headings, [(0, H1), (0, H2), (1, H1), (1, H2), (0, H2)]);
    assert!(view.text().ends_with("## lexe.bot\n\n> The next message\n"));
}
