//! How long a home's start took. A cloud home's host keeps its log in
//! memory, where nobody reads it, so the home reports its start's timings
//! to the backend once ([`StartTimings`]), for a slow wake to be explained:
//! when they are due, or as far as they go when the home stops first.

use std::time::{Duration, Instant};

use lexe_bot_core::{
    api::StartTimings,
    ids::{ChatId, HomeId},
};
use tokio::sync::watch;

/// Times a start's steps, each once, as they come.
pub struct StartClock {
    began: Instant,
    timed: watch::Sender<Timed>,
}

/// A step of a start, as [`StartTimings`] times it.
#[derive(Copy, Clone, Debug)]
pub enum Step {
    Started,
    CaughtUp,
    ComputerAnswered,
    Checked {
        mark_found: bool,
    },
    /// A turn of the chat asked its model, timed only for the start's first
    /// such turn.
    Asked(ChatId),
    /// A turn of the chat had its first token, timed only for the chat
    /// whose turn asked first.
    FirstToken(ChatId),
}

/// The steps timed so far.
struct Timed {
    timings: StartTimings,
    /// The chat whose turn asked first.
    first_chat: Option<ChatId>,
}

impl StartClock {
    /// When the report is due if the check has ended and no turn has asked
    /// its model by then.
    pub const QUIET: Duration = if cfg!(test) {
        Duration::from_secs(2)
    } else {
        Duration::from_secs(60)
    };
    /// When the report is due whatever came, as for a computer that never
    /// answers or a first turn that never had a token.
    pub const LATEST: Duration = if cfg!(test) {
        Duration::from_secs(4)
    } else {
        Duration::from_secs(10 * 60)
    };

    /// The clock of home `home`'s start, which began at `began`.
    pub fn new(home: HomeId, began: Instant) -> Self {
        let timed = Timed {
            timings: StartTimings::new(home),
            first_chat: None,
        };
        Self {
            began,
            timed: watch::channel(timed).0,
        }
    }

    /// Times `step` now, unless it was timed already. A step an hour or more
    /// into the start isn't timed, as the backend refuses one so late.
    pub fn reached(&self, step: Step) {
        let ms = u32::try_from(self.began.elapsed().as_millis())
            .ok()
            .filter(|ms| *ms < StartTimings::MAX_MS);
        if let Some(ms) = ms {
            self.timed.send_if_modified(|timed| timed.time(step, ms));
        }
    }

    /// The timings, once the report is due: when the check has ended and
    /// the start's first turn has its first token, [`Self::QUIET`] into the
    /// start if the check has ended and no turn has asked its model by
    /// then, and [`Self::LATEST`] into it whatever came.
    pub async fn due(&self) -> StartTimings {
        let mut timed = self.timed.subscribe();
        let by = |wait| tokio::time::Instant::from_std(self.began + wait);
        let done = timed.wait_for(Timed::done);
        let quiet = tokio::time::timeout_at(by(Self::QUIET), done);
        if quiet.await.is_err() {
            let settled = timed.wait_for(Timed::settled);
            let _ = tokio::time::timeout_at(by(Self::LATEST), settled).await;
        }
        self.timings()
    }

    /// The timings so far.
    pub fn timings(&self) -> StartTimings {
        self.timed.borrow().timings.clone()
    }
}

impl Timed {
    /// Whether the check has ended and the first turn has its first token.
    fn done(&self) -> bool {
        let timings = &self.timings;
        timings.checked_ms.is_some() && timings.first_token_ms.is_some()
    }

    /// Whether the check has ended and, if a turn asked its model, its first
    /// token came.
    fn settled(&self) -> bool {
        let timings = &self.timings;
        let came = timings.first_token_ms.is_some();
        timings.checked_ms.is_some() && (came || self.first_chat.is_none())
    }

    /// Times `step` at `ms` into the start, and returns whether it did.
    fn time(&mut self, step: Step, ms: u32) -> bool {
        let timings = &mut self.timings;
        let slot = match step {
            Step::Started => &mut timings.started_ms,
            Step::CaughtUp => &mut timings.caught_up_ms,
            Step::ComputerAnswered => &mut timings.computer_ms,
            Step::Checked { mark_found } => {
                timings.mark_found.get_or_insert(mark_found);
                &mut timings.checked_ms
            }
            Step::Asked(chat) => {
                if *self.first_chat.get_or_insert(chat) != chat {
                    return false;
                }
                &mut timings.asked_ms
            }
            Step::FirstToken(chat) => {
                if self.first_chat != Some(chat) {
                    return false;
                }
                &mut timings.first_token_ms
            }
        };
        if slot.is_some() {
            return false;
        }
        *slot = Some(ms);
        true
    }
}
