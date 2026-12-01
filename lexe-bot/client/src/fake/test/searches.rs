//! The search of the chats, as a UI sees it.

use std::{
    fmt::{self, Write as _},
    sync::Mutex,
};

use tracing::{
    Dispatch, Event, Metadata, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id, Record as SpanRecord},
    subscriber::NoSubscriber,
};

use super::*;
use crate::view::{ExcerptSpan, SearchHit};

fn search(query: &str) -> Intent {
    Intent::Search {
        query: query.to_owned(),
    }
}

/// Whether the search for `query` is done.
fn searched(query: &str) -> impl Fn(&Mirror) -> bool + '_ {
    move |mirror| matches!(&mirror.search, SearchView::Hits { query: q, .. } if q == query)
}

fn hits(mirror: &Mirror) -> &[SearchHit] {
    match &mirror.search {
        SearchView::Off => &[],
        SearchView::Searching { hits, .. } | SearchView::Hits { hits, .. } =>
            hits,
    }
}

/// An excerpt's text, its marks in brackets.
fn marked(excerpt: &[ExcerptSpan]) -> String {
    let span = |span: &ExcerptSpan| match span.mark {
        true => format!("[{}]", span.text),
        false => span.text.clone(),
    };
    excerpt.iter().map(span).collect()
}

/// The signed-in fake, its three chats listed.
async fn signed_in() -> (Client, Ui) {
    let client = client(Scenario::SignedIn);
    let mut ui = Ui::new(&client);
    ui.until("chats", |mirror| mirror.chats.len() == 3).await;
    (client, ui)
}

#[tokio::test(start_paused = true)]
async fn finds_a_chat_by_title_or_text() {
    let (client, mut ui) = signed_in().await;
    assert_eq!(ui.mirror.search, SearchView::Off);

    client.dispatch(search("LISBON"));
    ui.until("hits", searched("LISBON")).await;
    let lisbon = hits(&ui.mirror)[0].clone();
    assert_eq!(hits(&ui.mirror).len(), 1);
    assert_eq!(lisbon.title, "Three days in Lisbon");
    assert_eq!(lisbon.excerpt, None);

    // Without its accents, in the agent's answer.
    client.dispatch(search("pasteis belem"));
    ui.until("hits", searched("pasteis belem")).await;
    let [hit] = hits(&ui.mirror) else {
        panic!("One hit: {:?}", ui.mirror.search);
    };
    assert_eq!(hit.chat, lisbon.chat);
    assert_eq!(
        marked(hit.excerpt.as_deref().expect("A text hit")),
        "…de fados*. ### Day 2: [Belém] 1. [Pastéis] de [Belém], early, \
         while they're warm. 2. The Jerónimos Monastery. 3. Walk along…"
    );

    client.dispatch(search("pasteis tokyo"));
    ui.until("no hits", searched("pasteis tokyo")).await;
    assert_eq!(hits(&ui.mirror), []);

    client.dispatch(search(""));
    ui.until("off", |mirror| mirror.search == SearchView::Off)
        .await;
}

#[tokio::test(start_paused = true)]
async fn leaves_out_a_chat_deleted_since() {
    let (client, mut ui) = signed_in().await;
    client.dispatch(search("weekly"));
    ui.until("hits", searched("weekly")).await;
    let [hit] = hits(&ui.mirror) else {
        panic!("One hit: {:?}", ui.mirror.search);
    };
    client.dispatch(Intent::Delete {
        chat: hit.chat.clone(),
    });
    ui.until("no hits", |mirror| hits(mirror).is_empty()).await;
    client.dispatch(search("weekly report"));
    ui.until("no hits", searched("weekly report")).await;
    assert_eq!(hits(&ui.mirror), []);
}

/// Every field of every event and span, at every level, as text.
#[derive(Clone, Default)]
struct Logged(Arc<Mutex<String>>);

/// Writes each field as `name=value`.
struct Line<'a>(&'a mut String);

impl Logged {
    fn take(&self, record: impl FnOnce(&mut dyn Visit)) {
        let mut logged = self.0.lock().unwrap();
        record(&mut Line(&mut logged));
        logged.push('\n');
    }
}

impl Visit for Line<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let _ = write!(self.0, " {}={value:?}", field.name());
    }
}

impl Subscriber for Logged {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, span: &Attributes<'_>) -> Id {
        self.take(|line| span.record(line));
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, values: &SpanRecord<'_>) {
        self.take(|line| values.record(line));
    }

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        self.take(|line| event.record(line));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

#[tokio::test(start_paused = true)]
async fn logs_nothing_of_a_search() {
    let logged = Logged::default();
    let _logging = tracing::subscriber::set_default(logged.clone());
    // With one dispatcher registered, tracing caches each callsite's
    // interest from the thread that first reaches it, which may be another
    // test's, with none. With two, each event asks its own thread's.
    let _another = Dispatch::new(NoSubscriber::default());
    tracing::trace!(probe = "logged", "The capture sees each level");

    let (client, mut ui) = signed_in().await;
    client.dispatch(search("grilled SARDINES"));
    ui.until("hits", searched("grilled SARDINES")).await;
    let [hit] = hits(&ui.mirror) else {
        panic!("One hit: {:?}", ui.mirror.search);
    };
    let excerpt = marked(hit.excerpt.as_deref().expect("A text hit"));
    assert!(
        excerpt.contains("[grilled] [sardines] in Alfama"),
        "{excerpt}"
    );
    client.dispatch(search(""));
    ui.until("off", |mirror| mirror.search == SearchView::Off)
        .await;

    let logged = logged.0.lock().unwrap().to_lowercase();
    assert!(logged.contains("probe=\"logged\""), "{logged}");
    for word in ["grilled", "sardines", "alfama"] {
        assert!(!logged.contains(word), "Logged {word}: {logged}");
    }
}
