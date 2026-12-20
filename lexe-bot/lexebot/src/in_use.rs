//! Whether a home is in use, which a cloud home reports to the backend as
//! soon as it is and each minute after, so that lexe.cloud doesn't put its
//! desktop to sleep idle under a working agent or a person.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::Notify;

/// Whether the home is in use: a turn runs, a connect flow is open, or a
/// person acted within [`Self::PERSON_WINDOW`]. A turn waiting at a gate for
/// its approval doesn't run, and nobody may be there to give it.
#[derive(Default)]
pub struct InUse {
    /// How many turns run, and connect flows are open, now.
    busy: AtomicUsize,
    /// When a person last acted: a session's focus, typing or stop, or a
    /// request a device wrote.
    person_at: Mutex<Option<Instant>>,
    /// When it last reported being in use, since a check last found it out
    /// of use.
    reported_at: Mutex<Option<Instant>>,
    /// Signalled as it comes into use, for [`Self::begins`].
    began: Notify,
}

/// A running turn or an open flow, until dropped.
pub struct Busy<'a>(&'a InUse);

impl InUse {
    /// How long after a person's latest act the home stays in use.
    pub const PERSON_WINDOW: Duration = Duration::from_secs(2 * 60);
    /// How often it reports while it stays in use.
    pub const REPORT_EVERY: Duration = Duration::from_secs(60);

    /// Whether a panic poisoned one of its locks.
    pub(crate) fn is_poisoned(&self) -> bool {
        self.person_at.is_poisoned() || self.reported_at.is_poisoned()
    }

    /// Notes that a person acted at `at`.
    pub fn person_acted(&self, at: Instant) {
        let idle = !self.at(at);
        let mut person_at = self.person_at.lock().unwrap();
        *person_at = Some(person_at.map_or(at, |before| before.max(at)));
        if idle {
            self.began.notify_one();
        }
    }

    /// Notes a turn that runs until the guard drops.
    pub fn turn(&self) -> Busy<'_> {
        self.busy()
    }

    /// Notes a connect flow open until the guard drops.
    pub fn flow(&self) -> Busy<'_> {
        self.busy()
    }

    fn busy(&self) -> Busy<'_> {
        let idle = !self.at(Instant::now());
        self.busy.fetch_add(1, Ordering::Relaxed);
        if idle {
            self.began.notify_one();
        }
        Busy(self)
    }

    /// Resolves once the home comes into use, or at once if it did while
    /// nothing waited here.
    pub async fn begins(&self) {
        self.began.notified().await;
    }

    /// Whether a report is due at `now`: the home is in use, and hasn't
    /// reported it since a check last found it out of use, or for
    /// [`Self::REPORT_EVERY`].
    pub fn report_due(&self, now: Instant) -> bool {
        let mut reported_at = self.reported_at.lock().unwrap();
        if !self.at(now) {
            *reported_at = None;
            return false;
        }
        !reported_at.is_some_and(|at| {
            now.saturating_duration_since(at) < Self::REPORT_EVERY
        })
    }

    /// Notes a report the backend took at `now`.
    pub fn reported(&self, now: Instant) {
        *self.reported_at.lock().unwrap() = Some(now);
    }

    /// Whether a turn runs or a connect flow is open now, which keeps the
    /// home in use beside a person's recent act.
    pub fn working(&self) -> bool {
        self.busy.load(Ordering::Relaxed) > 0
    }

    /// Whether the home is in use at `now`.
    pub fn at(&self, now: Instant) -> bool {
        let person_at = *self.person_at.lock().unwrap();
        self.working()
            || person_at.is_some_and(|at| {
                now.saturating_duration_since(at) < Self::PERSON_WINDOW
            })
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.busy.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod test {
    use futures_util::FutureExt;

    use super::*;

    #[test]
    fn in_use_while_a_turn_runs_or_a_flow_is_open() {
        let in_use = InUse::default();
        let t = Instant::now();
        assert!(!in_use.at(t));

        let turn = in_use.turn();
        let flow = in_use.flow();
        assert!(in_use.at(t + Duration::from_secs(86_400)));
        assert!(in_use.working());
        drop(turn);
        assert!(in_use.at(t));
        drop(flow);
        assert!(!in_use.at(t));
        assert!(!in_use.working());
    }

    #[test]
    fn in_use_for_two_minutes_after_a_person_acts() {
        let in_use = InUse::default();
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);

        // A late note doesn't move the latest act back.
        in_use.person_acted(ms(60_000));
        in_use.person_acted(t);
        assert!(in_use.at(ms(60_000 + 119_999)));
        assert!(!in_use.at(ms(60_000 + 120_001)));
        assert!(!in_use.working());

        // A running turn counts past it.
        let _turn = in_use.turn();
        assert!(in_use.at(ms(60_000 + 120_001)));
    }

    #[test]
    fn reports_when_in_use_begins_then_each_minute() {
        let in_use = InUse::default();
        let t = Instant::now();
        let secs = |n| t + Duration::from_secs(n);
        assert!(!in_use.report_due(t));

        let turn = in_use.turn();
        assert!(in_use.report_due(secs(1)));
        in_use.reported(secs(1));
        assert!(!in_use.report_due(secs(60)));
        assert!(in_use.report_due(secs(61)));
        in_use.reported(secs(61));

        // In use again, it reports at once.
        drop(turn);
        assert!(!in_use.report_due(secs(62)));
        let _turn = in_use.turn();
        assert!(in_use.report_due(secs(63)));
    }

    #[test]
    fn coming_into_use_wakes_the_reports_once() {
        let in_use = InUse::default();
        let t = Instant::now();
        let secs = |n| t + Duration::from_secs(n);
        let woken = || in_use.begins().now_or_never().is_some();
        assert!(!woken());

        // A turn on an idle home wakes them, with a report due; a flow or a
        // person's act beside it doesn't.
        let turn = in_use.turn();
        assert!(woken());
        assert!(in_use.report_due(t));
        let flow = in_use.flow();
        in_use.person_acted(t);
        assert!(!woken());

        // A person's act once the last one's while is over.
        drop((turn, flow));
        in_use.person_acted(secs(119));
        assert!(!woken());
        in_use.person_acted(secs(119 + 120));
        assert!(woken());
    }
}
