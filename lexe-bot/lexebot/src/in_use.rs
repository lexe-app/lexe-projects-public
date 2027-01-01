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

/// Whether the home is in use: it works, or a person acted within
/// [`Self::PERSON_WINDOW`]. It works while a turn runs, a connect flow is
/// open, a press that pays waits for its answer, or a device's request
/// waits for a lane. A turn waiting at another gate for its approval
/// doesn't run, and nobody may be there to give it; a press that pays is
/// approved within 15 minutes of its asking or not at all.
#[derive(Default)]
pub struct InUse {
    /// How many turns run, connect flows are open, and presses that pay
    /// wait, now.
    busy: AtomicUsize,
    /// When a person last acted: a session's focus, typing or stop, or a
    /// request a device wrote.
    person_at: Mutex<Option<Instant>>,
    /// The requests devices wrote, as far as they are work.
    requests: Mutex<Requests>,
    /// When it last reported being in use, since a check last found it out
    /// of use.
    reported_at: Mutex<Option<Instant>>,
    /// Signalled as it comes into use, for [`Self::begins`].
    began: Notify,
}

/// A running turn, an open flow or a waiting press that pays, until
/// dropped.
pub struct Busy<'a>(&'a InUse);

/// The requests devices wrote. The newest is work until a lane takes it
/// ([`InUse::turn`]) or it is answered, for at most
/// [`InUse::PERSON_WINDOW`], so that one no lane takes, as at a halt, can't
/// keep the home awake. Only the newest is kept, so an older one still
/// waiting for its lane stops being work once a newer one is taken or
/// answered. The person's window still covers it, and should the home
/// sleep, the person's next act or its alarm wakes it again.
#[derive(Default)]
struct Requests {
    /// The newest's seq, and when it arrived.
    newest: Option<(u64, Instant)>,
    /// The seq through which lanes took them, or the newest is answered.
    taken: u64,
}

impl InUse {
    /// How long after a person's latest act the home stays in use.
    pub const PERSON_WINDOW: Duration = Duration::from_secs(2 * 60);
    /// How often it reports while it stays in use.
    pub const REPORT_EVERY: Duration = Duration::from_secs(60);

    /// Whether a panic poisoned one of its locks.
    pub(crate) fn is_poisoned(&self) -> bool {
        self.person_at.is_poisoned()
            || self.requests.is_poisoned()
            || self.reported_at.is_poisoned()
    }

    /// Notes that a person acted at `at`.
    pub fn person_acted(&self, at: Instant) {
        self.acted(at, None);
    }

    /// Notes that request `seq`, the newest a device wrote, arrived at `at`:
    /// a person's act, and work until a lane takes it ([`Self::turn`]) or
    /// it is answered ([`Self::answered`]).
    pub fn requested(&self, seq: u64, at: Instant) {
        self.acted(at, Some(seq));
    }

    /// Notes that request `seq`, the newest a device wrote, is answered.
    pub fn answered(&self, seq: u64) {
        self.take(seq);
    }

    /// Notes a turn that runs until the guard drops, whose lane took the
    /// requests through `seq`, the last its plan read.
    pub fn turn(&self, seq: u64) -> Busy<'_> {
        let busy = self.busy();
        self.take(seq);
        busy
    }

    /// Notes a private turn without a log position or chat ID.
    pub fn private_turn(&self) -> Busy<'_> {
        self.busy()
    }

    /// Notes a connect flow open until the guard drops.
    pub fn flow(&self) -> Busy<'_> {
        self.busy()
    }

    /// Notes a press that pays waiting for its answer until the guard
    /// drops.
    pub fn card(&self) -> Busy<'_> {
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

    /// Notes a person's act at `at`, and the device's request `seq` if it
    /// is one, which is work by the time the reports are woken.
    fn acted(&self, at: Instant, request: Option<u64>) {
        let idle = !self.at(at);
        if let Some(seq) = request {
            self.requests.lock().unwrap().newest = Some((seq, at));
        }
        let mut person_at = self.person_at.lock().unwrap();
        *person_at = Some(person_at.map_or(at, |before| before.max(at)));
        if idle {
            self.began.notify_one();
        }
    }

    /// Takes the requests through `seq` off the home's work.
    fn take(&self, seq: u64) {
        let mut requests = self.requests.lock().unwrap();
        requests.taken = requests.taken.max(seq);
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

    /// Whether the home works at `now`, which keeps it in use beside a
    /// person's recent act.
    pub fn working(&self, now: Instant) -> bool {
        // A turn is busy before it takes the requests, so the count is read
        // after them.
        let waits = self.requests.lock().unwrap().wait(now);
        waits || self.busy.load(Ordering::Relaxed) > 0
    }

    /// Whether the home is in use at `now`.
    pub fn at(&self, now: Instant) -> bool {
        let person_at = *self.person_at.lock().unwrap();
        self.working(now)
            || person_at.is_some_and(|at| {
                now.saturating_duration_since(at) < Self::PERSON_WINDOW
            })
    }
}

impl Requests {
    /// Whether the newest waits for a lane at `now`.
    fn wait(&self, now: Instant) -> bool {
        self.newest.is_some_and(|(seq, at)| {
            seq > self.taken
                && now.saturating_duration_since(at) < InUse::PERSON_WINDOW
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
    fn in_use_while_a_turn_runs_a_flow_is_open_or_a_card_waits() {
        let in_use = InUse::default();
        let t = Instant::now();
        assert!(!in_use.at(t));

        let turn = in_use.turn(0);
        let flow = in_use.flow();
        let card = in_use.card();
        assert!(in_use.at(t + Duration::from_secs(86_400)));
        assert!(in_use.working(t));
        drop((turn, flow));
        assert!(in_use.working(t));
        drop(card);
        assert!(!in_use.at(t));
        assert!(!in_use.working(t));
    }

    #[test]
    fn a_request_works_until_a_lane_takes_it_or_it_is_answered() {
        let in_use = InUse::default();
        let t = Instant::now();
        let secs = |n| t + Duration::from_secs(n);
        let woken = || in_use.begins().now_or_never().is_some();

        // On an idle home, it wakes the reports, as work; for its person's
        // while at most.
        in_use.requested(5, t);
        assert!(woken());
        assert!(in_use.working(secs(119)));
        assert!(!in_use.working(secs(120)));

        // A turn whose plan read it takes it, and it stays taken once the
        // turn waits at its gate.
        drop(in_use.turn(5));
        assert!(!in_use.working(t));

        // So does a turn whose plan read it before its note, and an answer.
        // An older request's answer leaves it.
        drop(in_use.turn(7));
        in_use.requested(7, secs(1));
        assert!(!in_use.working(secs(1)));
        in_use.requested(9, secs(2));
        in_use.answered(8);
        assert!(in_use.working(secs(2)));
        in_use.answered(9);
        assert!(!in_use.working(secs(2)));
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
        assert!(!in_use.working(t));

        // A running turn counts past it.
        let _turn = in_use.turn(0);
        assert!(in_use.at(ms(60_000 + 120_001)));
    }

    #[test]
    fn reports_when_in_use_begins_then_each_minute() {
        let in_use = InUse::default();
        let t = Instant::now();
        let secs = |n| t + Duration::from_secs(n);
        assert!(!in_use.report_due(t));

        let turn = in_use.turn(0);
        assert!(in_use.report_due(secs(1)));
        in_use.reported(secs(1));
        assert!(!in_use.report_due(secs(60)));
        assert!(in_use.report_due(secs(61)));
        in_use.reported(secs(61));

        // In use again, it reports at once.
        drop(turn);
        assert!(!in_use.report_due(secs(62)));
        let _turn = in_use.turn(0);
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
        let turn = in_use.turn(0);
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
