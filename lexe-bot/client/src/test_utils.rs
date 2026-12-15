//! Helpers shared by the unit tests.

use std::{
    fmt::{self, Write as _},
    sync::{Arc, Mutex},
};

use tracing::{
    Dispatch, Event, Metadata, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id, Record as SpanRecord},
    subscriber::{DefaultGuard, NoSubscriber},
};

/// Every field of every event and span that this thread logs, at every
/// level, as text, an event's line led by its level, while its [`Capture`]
/// lives.
#[derive(Clone, Default)]
pub(crate) struct Logged(Arc<Mutex<String>>);

/// Has this thread's logs captured while it lives.
pub(crate) struct Capture {
    _logging: DefaultGuard,
    _another: Dispatch,
}

/// Writes each field as `name=value`.
struct Line<'a>(&'a mut String);

impl Logged {
    /// Captures what this thread logs, from now on.
    pub(crate) fn capture() -> (Self, Capture) {
        let logged = Self::default();
        let logging = tracing::subscriber::set_default(logged.clone());
        // With one dispatcher registered, tracing caches each callsite's
        // interest from the thread that first reaches it, which may be
        // another test's, with none. With two, each event asks its own
        // thread's.
        let another = Dispatch::new(NoSubscriber::default());
        let capture = Capture {
            _logging: logging,
            _another: another,
        };
        (logged, capture)
    }

    /// What was logged, an event or span a line.
    pub(crate) fn text(&self) -> String {
        self.0.lock().unwrap().clone()
    }

    fn take(&self, level: &str, record: impl FnOnce(&mut dyn Visit)) {
        let mut logged = self.0.lock().unwrap();
        logged.push_str(level);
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
        self.take("", |line| span.record(line));
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, values: &SpanRecord<'_>) {
        self.take("", |line| values.record(line));
    }

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let level = event.metadata().level().as_str();
        self.take(level, |line| event.record(line));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}
