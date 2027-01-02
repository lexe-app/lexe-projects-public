//! A cloud home's mark on its computer ([`lexe_bot_core::mark`]), in two
//! slots under the agent's home, `~/.lexe-bot/log-mark-0` and `-1`,
//! written in turn: a write cut short leaves the other slot whole, and a
//! start takes the valid slot of the higher sequence number.

use std::{fmt, future::Future, path::Path, sync::Arc, time::Duration};

use lexe_bot_agent::computer::{Computer, ComputerError};
use lexe_bot_core::mark::{Mark, MarkKey};
use tokio::sync::Mutex;

/// A cloud home's mark, on its computer.
pub struct Marks {
    key: MarkKey,
    computer: Arc<dyn Computer>,
    written: Mutex<Written>,
}

/// The slot to write next, and the sequence number of the mark written
/// last.
#[derive(Default)]
struct Written {
    next: usize,
    seq: u64,
}

/// Why a slot holds no mark.
enum NoMark {
    Absent,
    Short(usize),
    Unsigned,
}

impl Marks {
    /// The folder in the agent's home that holds the slots.
    pub const DIR: &str = ".lexe-bot";
    /// The slots, which relative paths put in [`Self::DIR`].
    pub const SLOTS: [&str; 2] =
        [".lexe-bot/log-mark-0", ".lexe-bot/log-mark-1"];
    /// How long a tool waits for its mark to be written before it runs.
    pub const AT_TOOL: Duration = Duration::from_secs(30);
    /// How long a stopping home waits for its mark to be written, within
    /// the 5 seconds hostd waits before it kills.
    pub const AT_STOP: Duration = Duration::from_millis(500);

    pub fn new(key: MarkKey, computer: Arc<dyn Computer>) -> Self {
        Self {
            key,
            computer,
            written: Mutex::new(Written::default()),
        }
    }

    /// The mark, once the computer answers, which it waits for: the valid
    /// slot of the higher sequence number, or `None` if neither is valid.
    /// A read that fails but for an absent file is tried again.
    pub async fn read(&self) -> Option<Mark> {
        let read = until_read("the mark", || self.read_slots()).await;
        for (slot, read) in Self::SLOTS.iter().zip(&read) {
            match read {
                Ok(_) | Err(NoMark::Absent) => (),
                Err(why) => tracing::warn!("The mark at {slot} {why}"),
            }
        }
        let valid = read.iter().enumerate().filter_map(|(slot, read)| {
            read.as_ref().ok().map(|mark| (slot, *mark))
        });
        let Some((slot, mark)) = valid.max_by_key(|(_, mark)| mark.seq) else {
            tracing::warn!("The computer holds no mark: reading the log anew");
            return None;
        };
        *self.written.lock().await = Written {
            next: 1 - slot,
            seq: mark.seq,
        };
        Some(mark)
    }

    /// Writes `mark` over the older slot, unless it is no further than the
    /// mark written last, waiting at most `wait` for the computer. Returns
    /// whether the computer holds a mark that far. A failed write warns, and
    /// the home goes on, as a machine home does when its replica fails.
    pub async fn write(&self, mark: Mark, wait: Duration) -> bool {
        let mut written = self.written.lock().await;
        let seq = mark.seq;
        if seq <= written.seq {
            return true;
        }
        let path = Path::new(Self::SLOTS[written.next]);
        let signed = self.key.sign(&mark);
        let wrote = tokio::time::timeout(wait, async {
            self.computer.ready().await?;
            self.computer.write(path, &signed).await
        })
        .await;
        match wrote {
            Ok(Ok(())) => {
                *written = Written {
                    next: 1 - written.next,
                    seq,
                };
                return true;
            }
            Ok(Err(error)) =>
                tracing::warn!("Failed to write the mark at {seq}: {error}"),
            Err(_) => tracing::warn!(
                "The computer didn't take the mark at {seq} within {wait:?}"
            ),
        }
        false
    }

    /// Writes both slots empty, once the computer answers, so that the next
    /// start reads the log anew.
    pub async fn clear(&self) -> Result<(), ComputerError> {
        let mut written = self.written.lock().await;
        self.computer.ready().await?;
        for slot in Self::SLOTS {
            self.computer.write(Path::new(slot), &[]).await?;
        }
        *written = Written::default();
        Ok(())
    }

    /// Each slot's mark, or why it holds none.
    async fn read_slots(
        &self,
    ) -> Result<[Result<Mark, NoMark>; 2], ComputerError> {
        self.computer.ready().await?;
        let mut read = [const { Err(NoMark::Absent) }; 2];
        for (slot, read) in Self::SLOTS.iter().zip(&mut read) {
            let signed = self.computer.read(Path::new(slot), None).await;
            *read = match signed.map(|read| read.data) {
                Ok(signed) if signed.len() < Mark::LEN =>
                    Err(NoMark::Short(signed.len())),
                Ok(signed) => self.key.verify(&signed).ok_or(NoMark::Unsigned),
                Err(ComputerError::NotFound(_)) => Err(NoMark::Absent),
                Err(error) => return Err(error),
            };
        }
        Ok(read)
    }
}

/// What `read` reads of `what` from the computer, tried again for as long as
/// it fails.
pub async fn until_read<T, F>(what: &str, read: impl Fn() -> F) -> T
where
    F: Future<Output = Result<T, ComputerError>>,
{
    /// As often as the home asks the tool server whether it is up.
    const RETRY: Duration = if cfg!(test) {
        Duration::from_millis(50)
    } else {
        Duration::from_secs(2)
    };

    let mut failed = false;
    loop {
        match read().await {
            Ok(read) => return read,
            Err(error) if !failed => {
                tracing::warn!("Failed to read {what}, retrying: {error}");
                failed = true;
            }
            Err(error) =>
                tracing::debug!("Failed to read {what} again: {error}"),
        }
        tokio::time::sleep(RETRY).await;
    }
}

impl fmt::Display for NoMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Absent => write!(f, "is absent"),
            Self::Short(len) => write!(f, "is {len} bytes, too short"),
            Self::Unsigned => write!(f, "isn't signed by this home"),
        }
    }
}
