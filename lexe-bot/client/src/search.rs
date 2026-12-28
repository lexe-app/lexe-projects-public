//! The search of the chats, on this device, over what it holds: the chats
//! the list shows, by title, and by the text of the user's messages and the
//! agent's answers on the branch each shows. Nothing of it leaves the device
//! or is logged. It keeps no index: each search folds the text it reads
//! afresh, into one buffer.
//!
//! Matching folds case and accents on both sides: each letter's lowercase,
//! decomposed, without its combining diacritics (U+0300 to U+036F), so
//! `cafe`, `Café` and `CAFÉ` match one another. Each word of the query
//! matches anywhere, in any order, so `book` finds `booked`. A chat matches
//! by title when every word is in its title, and else by text when every
//! word is in its title or one message, and one at least in the message.
//!
//! A query is searched by its first [`SearchView::MAX_QUERY_CHARS`]
//! characters, and of those its first [`SearchView::MAX_WORDS`] words: the
//! rest is ignored, so that a document pasted into the box costs no more
//! than a sentence.

use std::sync::Weak;

use lexe_bot_core::{
    ids::{ChatId, NodeId},
    log::{Node, Payload, model::Model},
};
use unicode_normalization::char::decompose_canonical;

use crate::{
    client::Inner,
    view::{ChatSummary, ExcerptSpan, SearchHit, SearchView},
};

/// How long a slice of the text search runs, in milliseconds, before the
/// platform's other work: on the web, the page's input and rendering.
const SLICE_MS: u64 = 10;
/// The most characters of a message an excerpt shows before its first match.
const BEFORE: usize = 24;
/// The most characters of a message an excerpt shows.
const LEN: usize = 120;

/// A search, under way or done.
pub(crate) struct Search {
    /// Names it, so that the task of one replaced stops.
    pub n: u64,
    /// As it was asked, up to the most characters.
    query: String,
    /// The query's words, folded, each once, the longest first.
    words: Vec<String>,
    hits: Vec<Hit>,
    progress: Progress,
}

struct Hit {
    chat: ChatId,
    /// Where the chat's text matched, unless its title did: the message's
    /// node, and the excerpt.
    text: Option<(NodeId, Vec<ExcerptSpan>)>,
}

enum Progress {
    /// Searching by text, at message `message` of the branch of the last of
    /// `chats`, the listed chats whose title didn't match, oldest first.
    /// `folded` is the buffer each text is folded into.
    Text {
        chats: Vec<ChatId>,
        message: usize,
        folded: String,
    },
    /// `more` if it stopped at the most hits with more to find.
    Done { more: bool },
}

impl Search {
    /// Search `n` for `query`, bounded, with the title hits of `chats`, the
    /// list as it shows, found; none for a query with no words.
    pub fn new(
        n: u64,
        mut query: String,
        chats: &[ChatSummary],
    ) -> Option<Self> {
        if let Some((end, _)) =
            query.char_indices().nth(SearchView::MAX_QUERY_CHARS)
        {
            query.truncate(end);
        }
        let mut words = query
            .split_whitespace()
            .take(SearchView::MAX_WORDS)
            .map(fold)
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>();
        if words.is_empty() {
            return None;
        }
        // The longest word is the likeliest to be missing.
        words.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        words.dedup();

        let mut hits = Vec::new();
        let mut rest = Vec::new();
        let mut folded = String::new();
        for summary in chats {
            let Ok(chat) = summary.id.parse::<ChatId>() else {
                continue;
            };
            folded.clear();
            fold_into(&summary.title, &mut folded);
            if !words.iter().all(|word| folded.contains(word.as_str())) {
                rest.push(chat);
                continue;
            }
            if hits.len() == SearchView::MAX_HITS {
                let progress = Progress::Done { more: true };
                return Some(Self::with(n, query, words, hits, progress));
            }
            hits.push(Hit { chat, text: None });
        }
        rest.reverse();
        let progress = Progress::Text {
            chats: rest,
            message: 0,
            folded,
        };
        Some(Self::with(n, query, words, hits, progress))
    }

    fn with(
        n: u64,
        query: String,
        words: Vec<String>,
        hits: Vec<Hit>,
        progress: Progress,
    ) -> Self {
        Self {
            n,
            query,
            words,
            hits,
            progress,
        }
    }

    /// Drops its hits in `chat`, as deleted, and the text it folded last,
    /// which may be that chat's.
    pub fn forget(&mut self, chat: ChatId) {
        self.hits.retain(|hit| hit.chat != chat);
        if let Progress::Text { folded, .. } = &mut self.progress {
            folded.clear();
        }
    }

    /// Searches the text of `model`'s chats on, asking `out_of_time` after
    /// each message: whether the search goes on.
    pub fn slice(
        &mut self,
        model: &Model,
        mut out_of_time: impl FnMut() -> bool,
    ) -> bool {
        let Self {
            words,
            hits,
            progress,
            ..
        } = self;
        let Progress::Text {
            chats,
            message,
            folded,
        } = progress
        else {
            return false;
        };
        while let Some(&chat) = chats.last() {
            // The words the title holds needn't be in the message. A chat
            // deleted since the search began has no title and no branch.
            let title = model.chat(&chat).map_or("", |chat| &chat.title);
            folded.clear();
            fold_into(title, folded);
            let wanted = words
                .iter()
                .filter(|word| !folded.contains(word.as_str()))
                .collect::<Vec<_>>();
            let path = model.path(&chat);
            let mut matched = None;
            while !wanted.is_empty()
                && let Some(node) = path.get(*message)
            {
                *message += 1;
                if let Some(text) = searched(model, node) {
                    folded.clear();
                    fold_into(text, folded);
                    if wanted.iter().all(|word| folded.contains(word.as_str()))
                    {
                        matched = Some((node.id, excerpt(text, words)));
                        break;
                    }
                }
                if out_of_time() {
                    return true;
                }
            }
            chats.pop();
            *message = 0;
            // A title that holds every word now, as renamed since, is a
            // title hit.
            if matched.is_none() && !wanted.is_empty() {
                continue;
            }
            if hits.len() == SearchView::MAX_HITS {
                *progress = Progress::Done { more: true };
                return false;
            }
            hits.push(Hit {
                chat,
                text: matched,
            });
        }
        *progress = Progress::Done { more: false };
        false
    }

    /// Whether the text search goes on.
    pub fn searching(&self) -> bool {
        matches!(self.progress, Progress::Text { .. })
    }

    /// The query, as asked, up to the most characters.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The view, with `chats`, the list as it shows now: a hit whose chat it
    /// no longer shows is left out, and each has its title as it is now.
    pub fn view(&self, chats: &[ChatSummary]) -> SearchView {
        let hits = self.hits.iter().filter_map(|hit| {
            let id = hit.chat.to_string();
            let summary = chats.iter().find(|summary| summary.id == id)?;
            let (message, excerpt) = hit
                .text
                .as_ref()
                .map(|(node, excerpt)| (node.to_string(), excerpt.clone()))
                .unzip();
            Some(SearchHit {
                chat: id,
                title: summary.title.clone(),
                message,
                excerpt,
            })
        });
        let (query, hits) = (self.query.clone(), hits.collect());
        match self.progress {
            Progress::Text { .. } => SearchView::Searching { query, hits },
            Progress::Done { more } => SearchView::Hits { query, hits, more },
        }
    }
}

/// Runs search `n`'s text search on `client`'s account a slice at a time,
/// letting the platform's other work run between, until it ends or another
/// search replaces it.
pub(crate) async fn run(client: Weak<Inner>, n: u64) {
    loop {
        let Some(inner) = client.upgrade() else {
            return;
        };
        let platform = inner.platform.clone();
        let end = platform.now_ms() + SLICE_MS;
        let on = inner.update_account(|account| {
            account.state.search_on(n, || platform.now_ms() >= end)
        });
        drop(inner);
        if on != Some(true) {
            return;
        }
        platform.yield_now().await;
    }
}

/// The text of `node`, of `model`'s, that a search reads: a user's
/// message's, unless a Continue sent it for them, or an agent's answer's.
fn searched<'a>(model: &Model, node: &'a Node) -> Option<&'a str> {
    match &node.payload {
        Payload::User {
            from: Some(from), ..
        } if model.continues(from) => None,
        Payload::User { text, .. } | Payload::Assistant { text, .. } =>
            Some(text),
        _ => None,
    }
}

/// `text` folded: see the [module docs](self).
fn fold(text: &str) -> String {
    let mut folded = String::new();
    fold_into(text, &mut folded);
    folded
}

/// Appends `text` to `out`, folded. Runs of ASCII, most of a chat's text,
/// are copied and lowercased whole.
fn fold_into(text: &str, out: &mut String) {
    let mut rest = text;
    while !rest.is_empty() {
        let ascii = rest.bytes().position(|b| !b.is_ascii());
        let (run, tail) = rest.split_at(ascii.unwrap_or(rest.len()));
        let start = out.len();
        out.push_str(run);
        out[start..].make_ascii_lowercase();
        let mut chars = tail.chars();
        if let Some(c) = chars.next() {
            fold_char(c, |c| out.push(c));
        }
        rest = chars.as_str();
    }
}

/// `c` folded, to `push`: its lowercase, decomposed, without combining
/// diacritics.
fn fold_char(c: char, mut push: impl FnMut(char)) {
    for lower in c.to_lowercase() {
        decompose_canonical(lower, |c| {
            if !('\u{300}'..='\u{36f}').contains(&c) {
                push(c);
            }
        });
    }
}

/// The excerpt of `text`, from a little before its first match of any of
/// `words`, every match of each marked.
fn excerpt(text: &str, words: &[String]) -> Vec<ExcerptSpan> {
    // The text folded, and where each of its characters starts in that.
    let chars = text.chars().collect::<Vec<_>>();
    let mut folded = String::new();
    let mut starts = Vec::with_capacity(chars.len() + 1);
    for &c in &chars {
        starts.push(folded.len());
        fold_char(c, |c| folded.push(c));
    }
    starts.push(folded.len());

    // Each match marks the characters it folded from, and a diacritic
    // after them, which folds to nothing.
    let mut marked = vec![false; chars.len()];
    let mut first = chars.len();
    for word in words {
        for (at, _) in folded.match_indices(word.as_str()) {
            let from = starts.partition_point(|&start| start <= at) - 1;
            let end = at + word.len();
            let mut to = starts.partition_point(|&start| start < end);
            while to < chars.len() && starts[to] == starts[to + 1] {
                to += 1;
            }
            marked[from..to].fill(true);
            first = first.min(from);
        }
    }

    // A line or two, each run of white space a space.
    let from = first
        .saturating_sub(BEFORE)
        .min(chars.len().saturating_sub(LEN));
    let to = (from + LEN).min(chars.len());
    let mut spans = Vec::<ExcerptSpan>::new();
    let mut push = |text: char, mark: bool| match spans.last_mut() {
        Some(span) if span.mark == mark => span.text.push(text),
        _ => spans.push(ExcerptSpan {
            text: text.to_string(),
            mark,
        }),
    };
    if from > 0 {
        push('…', false);
    }
    let (mut space, mut started) = (false, false);
    for i in from..to {
        if chars[i].is_whitespace() {
            space = started;
            continue;
        }
        if space {
            push(' ', false);
            space = false;
        }
        push(chars[i], marked[i]);
        started = true;
    }
    if to < chars.len() {
        push('…', false);
    }
    spans
}

#[cfg(test)]
mod test {
    use std::{
        collections::HashMap,
        time::{Duration, Instant},
    };

    use lexe_bot_core::{
        ids::{HomeId, ModelId, NodeId, WriterId},
        log::{
            Body, Home, HomeKind, Record, RecordRef, Request, SignedRecord,
            model::Model as LogModel,
        },
    };
    use lexe_byte_array::ByteArray;
    use lexe_crypto::ed25519;
    use serde_json::Map;

    use super::*;
    use crate::{
        account::AccountState,
        client::Effect,
        keys::{Device, Keys},
        view::BlockContent,
    };

    fn device() -> WriterId {
        WriterId::from_array([0xd0; 16])
    }

    /// The device that wrote the home, and deletes chats.
    fn other_device() -> WriterId {
        WriterId::from_array([0xd1; 16])
    }

    fn home() -> HomeId {
        HomeId::from_array([0xa1; 16])
    }

    fn account_key() -> ed25519::KeyPair {
        Keys::from_seed_bytes([0xac; 32]).account
    }

    fn home_key() -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&[0xa1; 32])
    }

    fn chat(n: u16) -> ChatId {
        let mut id = [0xc0; 16];
        id[..2].copy_from_slice(&n.to_be_bytes());
        ChatId::from_array(id)
    }

    /// An account whose home writes chats, read by this device's state.
    struct Log {
        state: AccountState,
        seq: u64,
        counts: HashMap<WriterId, u64>,
        nodes: u128,
    }

    impl Log {
        fn new() -> Self {
            let model = LogModel::new(*account_key().public_key(), 0);
            let mut log = Self {
                state: AccountState::new(Device::with_writer(device()), model),
                seq: 0,
                counts: HashMap::new(),
                nodes: 0,
            };
            let home = Body::Home(Home {
                home: home(),
                home_kind: HomeKind::Cloud.into(),
                name: "Cloud".to_owned(),
                pk: *home_key().public_key(),
                retired: false,
                rest: Map::new(),
            });
            log.write(other_device(), home);
            log
        }

        fn write(&mut self, writer: WriterId, body: Body) {
            let n = self.counts.entry(writer).or_default();
            self.seq += 1;
            let record = Record {
                v: Record::VERSION,
                epoch: 0,
                writer,
                n: *n,
                // Each record newer than the last.
                at: 1_000 * self.seq,
                body,
                device: None,
            };
            *n += 1;
            let key = match writer == home().into() {
                true => home_key(),
                false => account_key(),
            };
            let signed = Some(SignedRecord::sign(&key, record));
            self.state.apply(self.seq, signed, None, false).unwrap();
        }

        /// Chat `n`, titled `title`, with `messages`, the user's and the
        /// agent's in turn. Its message nodes, in order.
        fn chat(
            &mut self,
            n: u16,
            title: &str,
            messages: &[&str],
        ) -> Vec<NodeId> {
            let body = Body::Chat {
                chat: chat(n),
                home: home(),
                title: title.to_owned(),
                model: None,
                effort: None,
                level: None,
                re: None,
            };
            self.write(home().into(), body);
            let payloads = messages.iter().enumerate().map(|(i, text)| {
                let text = (*text).to_owned();
                match i % 2 {
                    0 => Payload::User {
                        text,
                        attachments: Vec::new(),
                        author: home().into(),
                        from: None,
                        tz: None,
                    },
                    _ => Payload::Assistant {
                        text,
                        reasoning: None,
                        model: ModelId::from("glm-5.3"),
                        usage: None,
                    },
                }
            });
            payloads
                .collect::<Vec<_>>()
                .into_iter()
                .map(|payload| self.node(n, payload))
                .collect()
        }

        /// A node of chat `n`, at its head.
        fn node(&mut self, n: u16, payload: Payload) -> NodeId {
            let parent = self.state.model.chat(&chat(n)).and_then(|c| c.head);
            self.nodes += 1;
            let id = NodeId::from_array(self.nodes.to_be_bytes());
            let node = Node {
                id,
                chat: chat(n),
                parent,
                at: 0,
                re: None,
                payload,
                harness: None,
            };
            self.write(home().into(), Body::Node(node));
            id
        }

        /// A message `text` that another device sent to chat `n`, by a
        /// Continue if `continues`.
        fn sent(&mut self, n: u16, text: &str, continues: bool) {
            let writer = other_device();
            let from = RecordRef {
                writer,
                n: self.counts[&writer],
            };
            let request = Request::Send {
                text: text.to_owned(),
                attachments: Vec::new(),
                tz: None,
                after_stop: None,
                continues,
            };
            let body = Body::Request {
                home: home(),
                chat: Some(chat(n)),
                request,
                run: None,
                trial: None,
            };
            self.write(writer, body);
            let message = Payload::User {
                text: text.to_owned(),
                attachments: Vec::new(),
                author: writer,
                from: Some(from),
                tz: None,
            };
            self.node(n, message);
        }

        /// Moves chat `n`'s head back to `head`, as an edit does.
        fn rewind(&mut self, n: u16, head: Option<NodeId>) {
            let body = Body::Head {
                chat: chat(n),
                head,
                re: None,
            };
            self.write(home().into(), body);
        }

        fn delete(&mut self, n: u16) {
            self.write(other_device(), Body::Delete { chat: chat(n) });
        }

        /// The search for `query`, run to its end in one slice.
        fn search(&mut self, query: &str) -> SearchView {
            if let Some(Effect::Search { n }) =
                self.state.search(query.to_owned())
            {
                assert!(!self.state.search_on(n, || false), "Done");
            }
            self.view()
        }

        fn view(&self) -> SearchView {
            self.state.search_view(&self.state.chat_summaries())
        }
    }

    /// The hits' chats, with each excerpt's text, its marks in brackets.
    fn hits(view: &SearchView) -> Vec<(String, Option<String>)> {
        let (SearchView::Searching { hits, .. }
        | SearchView::Hits { hits, .. }) = view
        else {
            return Vec::new();
        };
        hits.iter()
            .map(|hit| (hit.title.clone(), hit.excerpt.as_deref().map(marked)))
            .collect()
    }

    /// An excerpt's text, its marks in brackets.
    fn marked(excerpt: &[ExcerptSpan]) -> String {
        let span = |span: &ExcerptSpan| match span.mark {
            true => format!("[{}]", span.text),
            false => span.text.clone(),
        };
        excerpt.iter().map(span).collect()
    }

    fn title_hit(title: &str) -> (String, Option<String>) {
        (title.to_owned(), None)
    }

    fn text_hit(title: &str, excerpt: &str) -> (String, Option<String>) {
        (title.to_owned(), Some(excerpt.to_owned()))
    }

    /// A trip, a recipe and a report, the report the newest.
    fn three_chats() -> Log {
        let mut log = Log::new();
        log.chat(
            1,
            "Flight to Lisbon",
            &[
                "Find me a flight to Lisbon in March",
                "I booked the 9:40 from Berlin, seat 12A.",
            ],
        );
        log.chat(2, "Dinner", &["A recipe with sardines?", "Grill them."]);
        log.chat(
            3,
            "Weekly report",
            &[
                "Draft the report",
                "Done: it says the flight budget is spent.",
            ],
        );
        log
    }

    #[test]
    fn finds_by_title_then_by_text() {
        let mut log = three_chats();
        let view = log.search("flight");
        assert_eq!(
            hits(&view),
            [
                title_hit("Flight to Lisbon"),
                text_hit(
                    "Weekly report",
                    "Done: it says the [flight] budget is spent."
                ),
            ]
        );
        let SearchView::Hits { query, more, .. } = view else {
            panic!("Done: {view:?}");
        };
        assert_eq!((query.as_str(), more), ("flight", false));
        assert_eq!(
            hits(&log.search("sardines")),
            [text_hit("Dinner", "A recipe with [sardines]?")]
        );
        assert_eq!(hits(&log.search("tokyo")), []);
    }

    #[test]
    fn finds_every_word_in_one_message_or_the_title() {
        let mut log = three_chats();
        // Any order, in one message.
        assert_eq!(
            hits(&log.search("march find")),
            [text_hit(
                "Flight to Lisbon",
                "[Find] me a flight to Lisbon in [March]"
            )]
        );
        // In two messages, but neither holds both.
        assert_eq!(hits(&log.search("march booked")), []);
        // The title holds one, a message the other.
        assert_eq!(
            hits(&log.search("lisbon booked")),
            [text_hit(
                "Flight to Lisbon",
                "I [booked] the 9:40 from Berlin, seat 12A."
            )]
        );
        // Words match inside others.
        assert_eq!(
            hits(&log.search("book")),
            [text_hit(
                "Flight to Lisbon",
                "I [book]ed the 9:40 from Berlin, seat 12A."
            )]
        );
        // Spaces around and between words count for nothing.
        assert_eq!(
            hits(&log.search("  sardines   recipe ")),
            [text_hit("Dinner", "A [recipe] with [sardines]?")]
        );
    }

    #[test]
    fn a_text_hit_names_the_block_that_shows_its_message() {
        let mut log = three_chats();
        let message = |view: &SearchView| match view {
            SearchView::Hits { hits, .. } => hits[0].message.clone(),
            _ => panic!("Done: {view:?}"),
        };
        // An answer with reasoning shows as two blocks: the hit's is the
        // one with its text.
        let answer = Payload::Assistant {
            text: "The window seat, as you like.".to_owned(),
            reasoning: Some("They like the window".to_owned()),
            model: ModelId::from("glm-5.3"),
            usage: None,
        };
        let node = log.node(1, answer).to_string();
        let key = message(&log.search("window")).unwrap();
        assert_eq!(key, node);
        let blocks = log.state.blocks(chat(1), 0);
        let block = |key: &str| blocks.iter().find(|block| block.key == key);
        assert!(block(&format!("{node}-reasoning")).is_some());
        assert!(matches!(
            block(&key).unwrap().content,
            BlockContent::Assistant { .. }
        ));
        // The user's.
        let key = message(&log.search("march")).unwrap();
        assert!(matches!(
            block(&key).unwrap().content,
            BlockContent::User { ref text, .. } if text.contains("March")
        ));
        // None for a title.
        assert_eq!(message(&log.search("lisbon")), None);
    }

    #[test]
    fn folds_case_and_accents() {
        let mut log = Log::new();
        log.chat(1, "Café NOIR", &["Ein Straße in Malmö", "Ça va, Øystein?"]);
        assert_eq!(hits(&log.search("cafe noir")), [title_hit("Café NOIR")]);
        assert_eq!(hits(&log.search("CAFÉ")), [title_hit("Café NOIR")]);
        assert_eq!(hits(&log.search("malmo STRASSE")), []);
        assert_eq!(
            hits(&log.search("malmo straße")),
            [text_hit("Café NOIR", "Ein [Straße] in [Malmö]")]
        );
        assert_eq!(
            hits(&log.search("ca va")),
            [text_hit("Café NOIR", "[Ça] [va], Øystein?")]
        );
        // A letter that doesn't decompose keeps its stroke.
        assert_eq!(hits(&log.search("oystein")), []);
        // An accent written apart from its letter folds as one written
        // with it, and is marked with it.
        log.chat(2, "Notes", &["Re\u{301}sume\u{301} sent"]);
        assert_eq!(
            hits(&log.search("résumé")),
            [text_hit("Notes", "[Re\u{301}sume\u{301}] sent")]
        );
    }

    #[test]
    fn reads_only_the_listed_chats_and_their_shown_messages() {
        let mut log = three_chats();
        log.delete(1);
        assert_eq!(hits(&log.search("lisbon")), []);
        assert_eq!(
            hits(&log.search("flight")),
            [text_hit(
                "Weekly report",
                "Done: it says the [flight] budget is spent."
            )]
        );

        // Neither reasoning nor a tool call, its result, nor a summary.
        let reasoning = Payload::Assistant {
            text: "Here.".to_owned(),
            reasoning: Some("Think of tapas".to_owned()),
            model: ModelId::from("glm-5.3"),
            usage: None,
        };
        log.node(2, reasoning);
        log.node(
            2,
            Payload::Summary {
                text: "Talked of tapas".to_owned(),
            },
        );
        assert_eq!(hits(&log.search("tapas")), []);

        // Only the branch the chat shows: an edit leaves the old message
        // on a branch of its own.
        log.chat(4, "Plans", &["Rome in May", "Lovely."]);
        log.rewind(4, None);
        let edit = Payload::User {
            text: "Paris in May".to_owned(),
            attachments: Vec::new(),
            author: home().into(),
            from: None,
            tz: None,
        };
        log.node(4, edit);
        assert_eq!(hits(&log.search("rome")), []);
        assert_eq!(
            hits(&log.search("paris")),
            [text_hit("Plans", "[Paris] in May")]
        );
    }

    /// A Continue's text, which the user didn't write, is no hit. The same
    /// text typed is one.
    #[test]
    fn reads_no_continuation() {
        let mut log = Log::new();
        log.chat(1, "Pressed", &["Go", "Half a"]);
        log.sent(1, "Continue", true);
        log.chat(2, "Typed", &["Go", "Half a"]);
        log.sent(2, "Continue", false);
        assert_eq!(
            hits(&log.search("continue")),
            [text_hit("Typed", "[Continue]")]
        );
    }

    #[test]
    fn stops_at_the_most_hits() {
        let mut log = Log::new();
        let max = SearchView::MAX_HITS as u16;
        for n in 1..=max {
            log.chat(n, &format!("Trip {n}"), &[]);
        }
        let SearchView::Hits { hits, more, .. } = log.search("trip") else {
            panic!("Done");
        };
        assert_eq!((hits.len(), more), (SearchView::MAX_HITS, false));
        // Newest first.
        assert_eq!(hits[0].title, format!("Trip {max}"));

        // A hit by text past them, newer than any: the title hits stay.
        log.chat(max + 1, "Later", &["A trip"]);
        log.chat(max + 2, "Old", &[]);
        let SearchView::Hits { hits, more, .. } = log.search("trip") else {
            panic!("Done");
        };
        assert_eq!((hits.len(), more), (SearchView::MAX_HITS, true));
        assert!(hits.iter().all(|hit| hit.excerpt.is_none()));
    }

    #[test]
    fn slices_find_what_one_does() {
        let mut log = three_chats();
        let whole = log.search("the");
        let Some(Effect::Search { n }) = log.state.search("the".to_owned())
        else {
            panic!("A text search");
        };
        let mut slices = 0;
        while log.state.search_on(n, || true) {
            slices += 1;
            assert!(matches!(log.view(), SearchView::Searching { .. }));
        }
        assert_eq!(log.view(), whole);
        // Out of time after each message but one that matched.
        assert_eq!(slices, 2);
    }

    /// A chat deleted drops the search's hits in it, which hold its words,
    /// though the list from before the delete would still show them.
    #[test]
    fn a_deleted_chat_leaves_no_hits() {
        let mut log = three_chats();
        let chats = log.state.chat_summaries();
        log.search("flight");
        log.delete(3);
        let view = log.state.search_view(&chats);
        assert_eq!(hits(&view), [title_hit("Flight to Lisbon")]);
    }

    #[test]
    fn a_search_replaced_or_ended_leaves_no_hits() {
        let mut log = three_chats();
        let Some(Effect::Search { n }) = log.state.search("flight".to_owned())
        else {
            panic!("A text search");
        };
        assert!(log.state.search_on(n, || true));
        assert_eq!(hits(&log.view()), [title_hit("Flight to Lisbon")]);

        // Another search's task goes on; the first's finds it replaced.
        let Some(Effect::Search { n: next }) =
            log.state.search("grill".to_owned())
        else {
            panic!("A text search");
        };
        assert!(!log.state.search_on(n, || false));
        assert!(matches!(
            log.view(),
            SearchView::Searching { hits, .. } if hits.is_empty()
        ));
        assert!(!log.state.search_on(next, || false));
        assert_eq!(hits(&log.view()), [text_hit("Dinner", "[Grill] them.")]);

        // A query with no words ends it, and its task.
        assert!(log.state.search(" ".to_owned()).is_none());
        assert_eq!(log.view(), SearchView::Off);
        assert!(!log.state.search_on(next, || false));
        assert_eq!(log.view(), SearchView::Off);
    }

    #[test]
    fn searches_a_long_query_by_its_bounded_part() {
        let mut log = three_chats();
        // Past the most words, `tokyo` is ignored.
        let words = "lisbon ".repeat(SearchView::MAX_WORDS) + "tokyo";
        assert_eq!(hits(&log.search(&words)), [title_hit("Flight to Lisbon")]);

        // Past the most characters, here spaces of three bytes, so is it.
        let space = "\u{3000}".repeat(SearchView::MAX_QUERY_CHARS - 6);
        let chars = format!("lisbon{space}tokyo");
        let view = log.search(&chars);
        assert_eq!(hits(&view), [title_hit("Flight to Lisbon")]);
        let SearchView::Hits { query, .. } = view else {
            panic!("Done: {view:?}");
        };
        assert_eq!(query, format!("lisbon{space}"));
    }

    #[test]
    fn a_pasted_document_takes_less_than_a_slice() {
        let mut log = three_chats();
        let query = (0..50_000).map(|i| format!("w{i}")).collect::<Vec<_>>();
        let query = query.join(" ");
        // The fastest of three, as a busy machine may pause any one.
        let took = (0..3)
            .map(|_| {
                let start = Instant::now();
                log.search(&query);
                start.elapsed()
            })
            .min()
            .unwrap();
        assert!(took < Duration::from_millis(SLICE_MS), "{took:?}");
    }

    #[test]
    fn cuts_an_excerpt_by_characters() {
        let text = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. \
                    Sed do eiusmod tempor\n\n  incididunt ut labore et dolore \
                    magna aliqua. Ut enim ad minim veniam, quis nostrud \
                    exercitation ullamco laboris nisi ut aliquip ex ea commodo \
                    consequat. Duis aute irure dolor in reprehenderit.";
        let words = ["magna".to_owned(), "dolor".to_owned()];
        assert_eq!(
            marked(&excerpt(text, &words)),
            "Lorem ipsum [dolor] sit amet, consectetur adipiscing elit. Sed do \
             eiusmod tempor incididunt ut labore et [dolor]e [magna] a…"
        );
        // Near the end, the end's characters.
        let words = ["commodo".to_owned()];
        assert_eq!(
            marked(&excerpt(text, &words)),
            "…is nostrud exercitation ullamco laboris nisi ut aliquip ex ea \
             [commodo] consequat. Duis aute irure dolor in reprehenderit."
        );
    }

    /// What a search costs on the page's thread, in release:
    /// `just wasm-test --release --lib -- --include-ignored --nocapture
    /// searches_500_chats`.
    #[cfg(target_arch = "wasm32")]
    mod bench {
        use wasm_bindgen_test::{console_log, wasm_bindgen_test};

        use super::*;

        const CHATS: u16 = 500;
        const MESSAGES: usize = 40;

        /// Lorem ipsum, with a word in twenty accented.
        const WORDS: [&str; 20] = [
            "lorem",
            "ipsum",
            "dolor",
            "sit",
            "amet",
            "consectetur",
            "adipiscing",
            "elit",
            "sed",
            "eiusmod",
            "tempor",
            "incididunt",
            "labore",
            "magna",
            "aliqua",
            "veniam",
            "nostrud",
            "exercitation",
            "ullamco",
            "café",
        ];

        /// Message `i` of chat `n`: 200 characters from the user, 2,000
        /// from the agent.
        fn text(n: u16, i: usize) -> String {
            let len = if i.is_multiple_of(2) { 200 } else { 2_000 };
            let mut seed = u64::from(n) << 32 | i as u64;
            let mut text = String::with_capacity(len + 16);
            while text.len() < len {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                text.push_str(WORDS[(seed >> 33) as usize % WORDS.len()]);
                text.push(' ');
            }
            text
        }

        #[wasm_bindgen_test]
        #[ignore]
        fn searches_500_chats() {
            let mut log = Log::new();
            let mut bytes = 0;
            for n in 0..CHATS {
                let texts = (0..MESSAGES).map(|i| text(n, i));
                let texts = texts.collect::<Vec<_>>();
                bytes += texts.iter().map(String::len).sum::<usize>();
                let messages = texts.iter().map(String::as_str);
                let messages = messages.collect::<Vec<_>>();
                log.chat(n, &format!("Chat {n}"), &messages);
            }
            console_log!("{CHATS} chats of {MESSAGES} messages: {bytes} bytes");

            // Folding alone, which a search does to every message it reads.
            let model = &log.state.model;
            let chats = log.state.chat_summaries();
            let start = js_sys::Date::now();
            let mut folded = String::new();
            for summary in &chats {
                let id = summary.id.parse::<ChatId>().unwrap();
                for node in model.path(&id) {
                    folded.clear();
                    let text = searched(model, node).unwrap_or("");
                    fold_into(text, &mut folded);
                }
            }
            let ms = js_sys::Date::now() - start;
            console_log!("Folding every message: {ms} ms");

            // Each keystroke of a word no message holds, so each reads every
            // message, in slices of `SLICE_MS` as the client runs them; then
            // one in many messages, which stops at the most hits.
            for query in ["z", "ze", "zeb", "zebr", "zebra", "magna"] {
                let start = js_sys::Date::now();
                let mut search =
                    Search::new(1, query.to_owned(), &chats).unwrap();
                let (mut slices, mut longest) = (0, 0.0_f64);
                loop {
                    let begun = js_sys::Date::now();
                    let end = begun + SLICE_MS as f64;
                    let more =
                        search.slice(model, || js_sys::Date::now() >= end);
                    slices += 1;
                    longest = longest.max(js_sys::Date::now() - begun);
                    if !more {
                        break;
                    }
                }
                let ms = js_sys::Date::now() - start;
                let hits = match search.view(&chats) {
                    SearchView::Hits { hits, .. } => hits.len(),
                    view => panic!("Not done: {view:?}"),
                };
                console_log!(
                    "{query:?}: {hits} hits in {ms} ms, {slices} slices, \
                     the longest {longest} ms"
                );
            }
        }
    }
}
