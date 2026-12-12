//! Rust's logs, for Dart to pull and print, since a phone swallows stdout. A
//! `tracing` layer formats each event as the Lexe app's lines read and
//! queues it; Dart takes the queue with [`crate::ffi::next_logs`].

use std::{
    collections::VecDeque,
    fmt::{self, Write},
    str::FromStr,
    sync::{Arc, LazyLock, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use tokio::sync::Notify;
use tracing::{Event, Level, Subscriber, field};
use tracing_subscriber::{
    filter::Targets,
    layer::{Context, Layer, SubscriberExt},
};

/// The lines that wait for Dart.
static LOGS: LazyLock<Arc<Logs>> = LazyLock::new(Arc::default);

/// See [`crate::ffi::init_logs`].
pub(crate) fn init(rust_log: &str) {
    let targets = Targets::from_str(rust_log)
        .unwrap_or_else(|_| Targets::new().with_default(Level::INFO));
    let layer = QueueLayer(LOGS.clone()).with_filter(targets);
    // `try_init` would also route the `log` crate's records here, which
    // arrive with the target `log` and their own in `log.*` fields, so this
    // sets only the subscriber.
    let subscriber = tracing_subscriber::registry().with(layer);
    let _ = tracing::subscriber::set_global_default(subscriber);
}

/// See [`crate::ffi::next_logs`].
pub(crate) async fn next() -> Vec<String> {
    LOGS.next().await
}

/// Lines waiting to be taken, and how many went while none took them.
#[derive(Default)]
struct Logs {
    queue: Mutex<Queue>,
    ready: Notify,
}

#[derive(Default)]
struct Queue {
    lines: VecDeque<String>,
    dropped: u64,
}

impl Logs {
    /// The lines kept while Dart is behind; past this, the oldest go.
    const CAPACITY: usize = 1000;

    fn push(&self, line: String) {
        {
            let mut queue = self.queue.lock().expect("Not poisoned");
            if queue.lines.len() == Self::CAPACITY {
                queue.lines.pop_front();
                queue.dropped += 1;
            }
            queue.lines.push_back(line);
        }
        // A hot restart can leave a waiter that is never polled again, which
        // would swallow a single wakeup, so every waiter is woken.
        self.ready.notify_waiters();
    }

    async fn next(&self) -> Vec<String> {
        loop {
            // Waiting starts before the check, so a line pushed in between
            // isn't missed.
            let notified = self.ready.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(lines) = self.take() {
                return lines;
            }
            notified.await;
        }
    }

    /// Every waiting line, after a note of those dropped; none if none wait.
    fn take(&self) -> Option<Vec<String>> {
        let mut queue = self.queue.lock().expect("Not poisoned");
        if queue.lines.is_empty() {
            return None;
        }
        let dropped = std::mem::take(&mut queue.dropped);
        let note = (dropped > 0)
            .then(|| format!("({dropped} earlier log lines were dropped)"));
        Some(note.into_iter().chain(queue.lines.drain(..)).collect())
    }
}

/// Formats each event into its [`Logs`].
struct QueueLayer(Arc<Logs>);

impl<S: Subscriber> Layer<S> for QueueLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let mut line = String::new();
        format_event(&mut line, event)
            .expect("Writing to a String doesn't fail");
        self.0.push(line);
    }
}

/// `1682371943.448209 R  INFO lexe_bot_app_rs::ffi: Opened key=value`.
fn format_event(buf: &mut String, event: &Event<'_>) -> fmt::Result {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let meta = event.metadata();
    let level = meta.level().as_str();
    // INFO and WARN are padded, so the messages line up.
    let pad = if level.len() == 4 { " " } else { "" };
    let target = meta.target();
    write!(buf, "{secs:.06} R {pad}{level} {target}:")?;
    event.record(&mut FieldVisitor(buf));
    Ok(())
}

/// Writes an event's message, then its other fields as `name=value`.
struct FieldVisitor<'a>(&'a mut String);

impl field::Visit for FieldVisitor<'_> {
    fn record_str(&mut self, field: &field::Field, value: &str) {
        // The message unquoted, other strings quoted.
        if field.name() == "message" {
            self.record_debug(field, &format_args!("{value}"));
        } else {
            self.record_debug(field, &value);
        }
    }

    fn record_debug(&mut self, field: &field::Field, value: &dyn fmt::Debug) {
        let _ = match field.name() {
            "message" => write!(self.0, " {value:?}"),
            name => write!(self.0, " {name}={value:?}"),
        };
    }
}

#[cfg(test)]
mod test {
    use std::time::Duration;

    use tokio::time::timeout;
    use tracing::{info, warn};

    use super::*;

    /// The lines that `log` writes through a layer filtered by `rust_log`.
    fn lines(rust_log: &str, log: impl FnOnce()) -> Vec<String> {
        let logs = Arc::new(Logs::default());
        let targets = Targets::from_str(rust_log).unwrap();
        let layer = QueueLayer(logs.clone()).with_filter(targets);
        let subscriber = tracing_subscriber::registry().with(layer);
        tracing::subscriber::with_default(subscriber, log);
        logs.take().unwrap_or_default()
    }

    #[test]
    fn formats_an_event_as_the_lexe_app_does() {
        let lines = lines("info", || {
            info!(target: "app", answer = 42, name = "Cloud", "Opened");
            warn!(target: "app", "Gone");
        });
        let [opened, gone] = lines.as_slice() else {
            panic!("Two lines: {lines:?}");
        };
        let (secs, opened) = opened.split_once(' ').unwrap();
        assert!(secs.parse::<f64>().is_ok(), "{secs}");
        assert_eq!(secs.split_once('.').unwrap().1.len(), 6);
        assert_eq!(opened, r#"R  INFO app: Opened answer=42 name="Cloud""#);
        assert!(gone.ends_with(" R  WARN app: Gone"), "{gone}");
    }

    #[test]
    fn logs_only_the_levels_named() {
        let lines = lines("warn,chatty=info", || {
            info!(target: "app", "Quiet");
            warn!(target: "app", "Loud");
            info!(target: "chatty", "Allowed");
        });
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].ends_with("app: Loud"));
        assert!(lines[1].ends_with("chatty: Allowed"));
    }

    #[test]
    fn keeps_the_newest_lines_and_says_how_many_went() {
        let logs = Logs::default();
        for n in 0..Logs::CAPACITY + 2 {
            logs.push(n.to_string());
        }
        let lines = logs.take().unwrap();
        assert_eq!(lines.len(), Logs::CAPACITY + 1);
        assert_eq!(lines[0], "(2 earlier log lines were dropped)");
        assert_eq!(lines[1], "2");
        assert_eq!(lines.last().unwrap(), &(Logs::CAPACITY + 1).to_string());
        assert_eq!(logs.take(), None);
    }

    #[tokio::test]
    async fn next_waits_for_a_line_then_takes_all_ready() {
        let logs = Arc::new(Logs::default());
        let waiting = tokio::spawn({
            let logs = logs.clone();
            async move { logs.next().await }
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!waiting.is_finished());

        logs.push("one".to_owned());
        let second = Duration::from_secs(1);
        let lines = timeout(second, waiting).await.unwrap().unwrap();
        assert_eq!(lines, ["one"]);

        logs.push("two".to_owned());
        logs.push("three".to_owned());
        let lines = timeout(second, logs.next()).await.unwrap();
        assert_eq!(lines, ["two", "three"]);
    }
}
