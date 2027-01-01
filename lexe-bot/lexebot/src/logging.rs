//! The daemon's own log: to standard error, as its service manager keeps
//! it, and the latest lines in memory, which `lexebot logs` reads over the
//! local socket.

use std::{
    backtrace::{Backtrace, BacktraceStatus},
    collections::VecDeque,
    io::{self, Write},
    panic,
    sync::{Arc, Mutex, OnceLock},
};

use lexe_bot_agent::incognito;
use tokio::sync::broadcast;
use tracing::Level;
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

/// Logs at `RUST_LOG`'s levels, or `default`'s, and each panic as a line.
pub fn init(default: &str) {
    init_with(default, Panics::Whole);
}

/// The same for a cloud computer's tool server. It can't tell an incognito
/// chat's call from any other, and the message of a panic in one could hold
/// some of a command or its output, so no panic's message is logged.
pub fn init_tool_server(default: &str) {
    init_with(default, Panics::Place);
}

/// What the log says of a panic.
#[derive(Copy, Clone)]
enum Panics {
    /// Where it happened, and its message.
    Whole,
    /// Only where it happened.
    Place,
}

fn init_with(default: &str, panics: Panics) {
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
    log_panics(panics);
}

/// Has each panic, in any thread or task, logged once at error, with where
/// it happened, its message and a backtrace if `RUST_BACKTRACE` asks for
/// one, in place of the default hook's lines. A panic that no line would
/// show, as under `RUST_LOG=off`, is left to the default hook, which says
/// its message, unless `panics` forbids that.
fn log_panics(panics: Panics) {
    let default = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        if incognito::running() {
            return;
        }
        let message = match panics {
            Panics::Whole if !tracing::enabled!(Level::ERROR) =>
                return default(info),
            Panics::Whole => info.payload_as_str().unwrap_or("no message"),
            Panics::Place => "its message isn't logged",
        };
        let location = info
            .location()
            .map_or_else(|| "an unknown place".to_owned(), ToString::to_string);
        let backtrace = Backtrace::capture();
        let backtrace = match backtrace.status() {
            BacktraceStatus::Captured => format!("\n{backtrace}"),
            _ => String::new(),
        };
        tracing::error!("Panicked at {location}: {message}{backtrace}");
    }));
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

#[cfg(test)]
mod test {
    use std::{env, process::Command, thread};

    use super::*;

    /// What the log of [`a_panic_in_a_process_of_its_own`], which panics
    /// only if this is set, says of a panic.
    const PANICS: &str = "LEXEBOT_TEST_PANICS";

    /// A panic in any thread is logged once, at error, saying where it
    /// happened and its message, and the default hook says nothing.
    #[test]
    fn a_panic_is_logged_once() {
        let stderr = panicked("whole");
        let said = stderr
            .lines()
            .filter(|line| line.contains("Planted"))
            .collect::<Vec<_>>();
        assert_eq!(said.len(), 1, "{stderr}");
        let line = said[0];
        assert!(line.contains(" ERROR "), "{line}");
        assert!(line.contains("Panicked at "), "{line}");
        assert!(line.contains("logging.rs:"), "{line}");
        assert!(line.ends_with(": Planted"), "{line}");
    }

    /// A tool server's says where, and nothing of its message.
    #[test]
    fn a_tool_servers_panic_says_only_where() {
        let stderr = panicked("place");
        assert!(!stderr.contains("Planted"), "{stderr}");
        let said = stderr.lines().filter(|line| line.contains("Panicked at "));
        let said = said.collect::<Vec<_>>();
        assert_eq!(said.len(), 1, "{stderr}");
        assert!(said[0].contains("logging.rs:"), "{stderr}");
    }

    /// What a process of its own, whose log says `what` of a panic, writes
    /// to standard error as it panics.
    fn panicked(what: &str) -> String {
        let (_, path) = module_path!().split_once("::").unwrap();
        let test = format!("{path}::a_panic_in_a_process_of_its_own");
        let output = Command::new(env::current_exe().unwrap())
            .args([test.as_str(), "--exact", "--ignored", "--nocapture"])
            .env(PANICS, what)
            .env("RUST_LOG", "info")
            .env("RUST_BACKTRACE", "0")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stdout}{stderr}");
        stderr.into_owned()
    }

    /// Logs as `lexebot` does, panics in a thread, and checks that the panic
    /// is among the lines that `lexebot logs` reads, for [`panicked`].
    #[test]
    #[ignore = "the tests of panics run it in a process of its own"]
    fn a_panic_in_a_process_of_its_own() {
        let Ok(what) = env::var(PANICS) else {
            return;
        };
        match what.as_str() {
            "place" => init_tool_server("info"),
            _ => init("info"),
        }
        let panicked = thread::spawn(|| panic!("Planted")).join();
        assert!(panicked.is_err());
        let (recent, _) = subscribe().unwrap();
        let said = recent.iter().filter(|line| line.contains("Panicked at "));
        assert_eq!(said.count(), 1, "{recent:#?}");
    }
}
