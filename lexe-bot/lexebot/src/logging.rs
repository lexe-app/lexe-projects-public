//! The daemon's own log: to standard error, as its service manager keeps
//! it, and the latest lines in memory, which `lexebot logs` reads over the
//! local socket.

use std::{
    collections::VecDeque,
    io::{self, Write},
    sync::{Arc, Mutex, OnceLock},
};

use tokio::sync::broadcast;
use tracing_subscriber::{EnvFilter, fmt::MakeWriter};

/// The lines kept, and their subscribers.
#[derive(Clone)]
struct Lines(Arc<LinesInner>);

struct LinesInner {
    recent: Mutex<VecDeque<String>>,
    tx: broadcast::Sender<String>,
}

static LINES: OnceLock<Lines> = OnceLock::new();

/// How many lines are kept for a reader who comes later.
const RECENT: usize = 1000;

/// Logs at `RUST_LOG`'s levels, or `default`'s.
pub fn init(default: &str) {
    let lines = LINES
        .get_or_init(|| {
            Lines(Arc::new(LinesInner {
                recent: Mutex::new(VecDeque::new()),
                tx: broadcast::channel(RECENT).0,
            }))
        })
        .clone();
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(default));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(lines)
        .init();
}

/// The latest lines, and the lines to come, if this process logs.
pub fn subscribe() -> Option<(Vec<String>, broadcast::Receiver<String>)> {
    let lines = LINES.get()?;
    let recent = lines.0.recent.lock().unwrap();
    let rx = lines.0.tx.subscribe();
    Some((recent.iter().cloned().collect(), rx))
}

impl<'a> MakeWriter<'a> for Lines {
    type Writer = LineWriter;

    fn make_writer(&'a self) -> Self::Writer {
        LineWriter {
            lines: self.clone(),
            buf: Vec::new(),
        }
    }
}

/// Collects one event's output, and passes it on when dropped.
struct LineWriter {
    lines: Lines,
    buf: Vec<u8>,
}

impl Write for LineWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for LineWriter {
    fn drop(&mut self) {
        let _ = io::stderr().write_all(&self.buf);
        let text = String::from_utf8_lossy(&self.buf);
        let mut recent = self.lines.0.recent.lock().unwrap();
        for line in text.lines() {
            if recent.len() == RECENT {
                recent.pop_front();
            }
            recent.push_back(line.to_owned());
            let _ = self.lines.0.tx.send(line.to_owned());
        }
    }
}
