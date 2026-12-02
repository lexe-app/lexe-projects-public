//! A chat as a Markdown file, made on the device from what it holds: the
//! finished messages of the branch it shows, oldest first, each as written,
//! with its files by name and the tools called between them. Left out:
//! reasoning, approvals, offers, effects, turn ends, other branches, a reply
//! still streaming and a send not yet in the log.

use lexe_bot_core::{
    ids::ModelId,
    log::{BlobRef, Node, Payload},
};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag};

use crate::{
    account::AccountState,
    blocks,
    connections::helpers::OFFER_CONNECTION,
    view::{ChatExportView, ErrorView, utc_date},
};

impl AccountState {
    /// Chat `chat` as a Markdown file, if the log has it.
    pub fn export(&self, chat: &str) -> Result<ChatExportView, ErrorView> {
        let chat = self.held_chat(chat)?;
        let path = self.model.path(&chat.id);
        // When each message was written, in unix milliseconds.
        let mut written = Vec::new();
        let mut body = Markdown::default();
        for (i, node) in path.iter().enumerate() {
            match &node.payload {
                Payload::User {
                    text, attachments, ..
                } => {
                    written.push(node.at);
                    body.line("## You");
                    body.message(text);
                    if !attachments.is_empty() {
                        body.line(&helpers::attached(attachments));
                    }
                }
                Payload::Assistant { text, model, .. } if !text.is_empty() => {
                    written.push(node.at);
                    body.line(&self.answer_heading(model));
                    body.message(text);
                }
                Payload::ToolCall { call, name, .. }
                    if name != OFFER_CONNECTION =>
                {
                    let rest = &path[i + 1..];
                    body.line(&helpers::tool_line(node, call, name, rest));
                }
                Payload::Summary { text } => {
                    body.line("## Summary of earlier messages");
                    body.message(text);
                }
                _ => (),
            }
        }

        let title = helpers::one_line(&chat.title, &[]);
        let title = if title.is_empty() { "Chat" } else { &title };
        let mut file = Markdown::default();
        file.line(&format!("# {title}"));
        file.line(&helpers::exported(&written));
        file.append(body);
        Ok(ChatExportView {
            name: helpers::file_name(&chat.title),
            text: file.0,
        })
    }

    /// An answer's heading: lexe.bot, and the model that wrote it by its
    /// name, or its id if the provider's list lacks it.
    fn answer_heading(&self, model: &ModelId) -> String {
        let listed = self.models.iter().find(|listed| listed.id == model.0);
        let name = helpers::one_line(
            listed.map_or(&model.0, |listed| &listed.name),
            &[],
        );
        match name.is_empty() {
            true => "## lexe.bot".to_owned(),
            false => format!("## lexe.bot · {name}"),
        }
    }
}

/// Markdown written a block at a time, with a blank line between blocks.
#[derive(Default)]
struct Markdown(String);

impl Markdown {
    /// A line of the export's own.
    fn line(&mut self, line: &str) {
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

    fn append(&mut self, other: Markdown) {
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

mod helpers {
    use super::*;

    /// The line under the title: how many messages were `written`, at these
    /// unix milliseconds, and the UTC days of the first and the last.
    pub(super) fn exported(written: &[u64]) -> String {
        let (Some(first), Some(last)) = (written.first(), written.last())
        else {
            return "Exported from lexe.bot. No messages.".to_owned();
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
        format!("Exported from lexe.bot. {count}, {days}.")
    }

    /// A message's files, by name alone.
    pub(super) fn attached(files: &[BlobRef]) -> String {
        let names = files
            .iter()
            .map(|file| {
                let name =
                    one_line(file.name.as_deref().unwrap_or_default(), &[]);
                match name.is_empty() {
                    true => "a file".to_owned(),
                    false => name,
                }
            })
            .collect::<Vec<_>>();
        format!("Attached: {}", names.join(", "))
    }

    /// The line of tool call `node`, whose path goes on with `rest`: the tool,
    /// as the chat names it, and whether it failed or was denied. Its input and
    /// output stay out: they can hold a mail's body or a file's contents.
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

    /// The file's name for a chat titled `title`, which a model may write: safe
    /// on every system, never hidden, and `.md`.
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

    /// `text` on one line: each run of white space, and of the chars in
    /// `spaces`, one space, with no space at either end. Control characters
    /// drop out, and so do the bidi controls that can make it read backwards,
    /// which `lexebot`'s `title::cleaned` lists too.
    pub(super) fn one_line(text: &str, spaces: &[char]) -> String {
        let reorders = |c: &char| {
            ('\u{202A}'..='\u{202E}').contains(c)
                || ('\u{2066}'..='\u{2069}').contains(c)
        };
        let spaced = text
            .chars()
            .filter_map(|c| match c {
                c if c.is_whitespace() || spaces.contains(&c) => Some(' '),
                c if c.is_control() || reorders(&c) => None,
                c => Some(c),
            })
            .collect::<String>();
        spaced.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        ids::{BlobHash, ChatId, NodeId},
        log::{Body, Outcome, RecordRef, Request},
        session::DeltaField,
    };
    use lexe_byte_array::ByteArray;
    use serde_json::Map;

    use super::*;
    use crate::{
        blocks::test::{Log, asks, chat, device, home, id},
        view::{ComputerView, ErrorKind, HomeState, ModelView},
    };

    /// 2026-11-30, 09:00 UTC, in unix milliseconds.
    const MONDAY: u64 = 1_796_029_200_000;
    const DAY: u64 = 86_400_000;

    impl Log {
        /// The person's message, as its home writes one from its CLI.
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
                re: None,
            };
            self.write(home().into(), made);
            let ack = Body::Ack {
                re,
                outcome: Outcome::Done,
            };
            self.write(home().into(), ack);
        }

        fn export(&self) -> ChatExportView {
            self.state.export(&chat().to_string()).unwrap()
        }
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
        };
        let re = log.write(device(), asks(None, request));
        log.state.models = vec![ModelView {
            id: "glm-5.3".to_owned(),
            name: "GLM 5.3".to_owned(),
            default: true,
            relative_cost: None,
            sees_images: false,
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
    /// fenced block left open closed; a failed call is a line between its
    /// answers. An edited message's first branch, the reasoning, a reply
    /// still streaming and a send not yet in the log stay out.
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

        let export = log.export();
        assert_eq!(export.name, "Trip Lisbon Porto.md");
        let expected = "\
# Trip: Lisbon / Porto

Exported from lexe.bot. 7 messages, 2026-11-30 to 2026-12-01.

## You

Plan a trip

## lexe.bot · GLM 5.3

Where to?

## Summary of earlier messages

The user wants a week in Portugal.

## You

Plan it from these.

Attached: itinerary.pdf, a file

## lexe.bot · GLM 5.3

Let me look the fares up.

Tool: web_search (failed)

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

    /// A chat with no message yet; one the device doesn't hold, or that
    /// isn't a chat's id; and one whose model the provider doesn't list.
    #[test]
    fn exports_what_the_device_holds() {
        let mut log = created("");
        let export = log.export();
        assert_eq!(export.name, "chat.md");
        assert_eq!(
            export.text,
            "# Chat\n\nExported from lexe.bot. No messages.\n"
        );

        log.state.models.clear();
        log.answered(id(1), MONDAY, "Hello");
        let text = log.export().text;
        assert!(text.ends_with(
            "1 message, 2026-11-30.\n\n## lexe.bot · glm-5.3\n\nHello\n"
        ));

        let other = ChatId::from_array([0xc2; 16]).to_string();
        for chat in [other.as_str(), "not a chat"] {
            let error = log.state.export(chat).unwrap_err();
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
        let refused = log.state.export(&chat().to_string()).unwrap_err();
        assert_eq!(refused.message, "No such chat");

        log.made(re, "Trip");
        assert!(log.state.chat_summaries().pop().unwrap().held);
        assert!(log.state.chat_view().unwrap().held);
        assert_eq!(log.export().name, "Trip.md");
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
}
