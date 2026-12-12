//! A person's control of a chat's tab in the browser's live view: their
//! device takes it, which moves it from any other device of theirs, and
//! gives it back, and it lapses [`Controls::LAPSE`] after its take or their
//! last input. While a device holds it, its input goes to the tab, and the
//! chat's calls wait.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use lexe_bot_core::session::{
    BrowserControlOutcome, BrowserControlState, BrowserFrameOutcome,
    BrowserInput, BrowserViewState, KeyAct, PointerAct, PointerButton,
};
use lexe_cloud_browser::{
    driver::{
        Driver, Session,
        live::{self, FrameOutcome, Hold, Input, ViewState, ViewerId},
    },
    machine::Machine,
};
use lexe_tokio::task::LxTask;
use tokio::time::{self, Instant};

use crate::hub::ClientId;

#[cfg(test)]
mod test;

/// Each chat's control of its tab, by its session, by which the live
/// view's answers say who holds it.
#[derive(Clone, Default)]
pub(super) struct Controls(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    controls: HashMap<Session, Control>,
    /// The last number given to a control, which tells it from those
    /// before.
    last: u64,
}

/// A device's control of a tab.
struct Control {
    id: u64,
    /// The person's hand on the tab, as the device's.
    hold: Hold,
    /// When it was last taken or used, from which it lapses.
    used: Instant,
    /// Ends it once it lapses.
    lapsing: LxTask<()>,
}

// The driver's bounds are those the protocol promises devices.
const _: () = {
    assert!(FrameOutcome::MAX_FRAME_LEN == BrowserFrameOutcome::MAX_FRAME_LEN);
    assert!(FrameOutcome::MIN_WIDTH == BrowserFrameOutcome::MIN_WIDTH);
    assert!(FrameOutcome::MAX_WIDTH == BrowserFrameOutcome::MAX_WIDTH);
    assert!(FrameOutcome::WAIT_SECS == BrowserFrameOutcome::WAIT_SECS);
    assert!(Input::MAX_EVENTS == BrowserInput::MAX_EVENTS);
    assert!(Input::MAX_TEXT_CHARS == BrowserInput::MAX_TEXT_CHARS);
};

impl Controls {
    /// How long control lasts after its take or its last input.
    pub(super) const LAPSE: Duration = Duration::from_secs(2 * 60);

    /// Answers `client`'s ask for a picture of the tab of `root`'s session,
    /// newer than `after`, at most `max_width` wide, as
    /// [`ToHome::BrowserFrame`] asks; `root` is `None` for a chat that
    /// doesn't exist.
    ///
    /// [`ToHome::BrowserFrame`]: lexe_bot_core::session::ToHome::BrowserFrame
    pub(super) async fn frame(
        &self,
        driver: &Arc<Driver>,
        computer: Arc<dyn Machine>,
        client: ClientId,
        root: Option<Session>,
        after: Option<u64>,
        max_width: u32,
    ) -> BrowserFrameOutcome {
        let Some(session) = root else {
            let why = Driver::NO_PAGE.to_owned();
            return BrowserFrameOutcome::Closed { why };
        };
        let viewer = ViewerId(client);
        let frame = driver.frame(computer, viewer, session, after, max_width);
        let shown = |view: ViewState| {
            let control = self.state(client, session);
            let (host, title) = (view.host.as_deref(), &view.title);
            BrowserViewState::new(host, title, control, view.waiting)
        };
        match frame.await {
            FrameOutcome::Frame {
                seq,
                data,
                width,
                height,
                view,
            } => BrowserFrameOutcome::Frame {
                seq,
                data,
                width,
                height,
                view: shown(view),
            },
            FrameOutcome::Same { view } =>
                BrowserFrameOutcome::Same { view: shown(view) },
            FrameOutcome::Closed { why } => BrowserFrameOutcome::Closed {
                why: why.to_owned(),
            },
        }
    }

    /// Gives `client` control of the tab of `root`'s session, from any
    /// device that held it, or takes it back, as [`ToHome::BrowserControl`]
    /// asks; `root` is `None` for a chat that doesn't exist.
    ///
    /// [`ToHome::BrowserControl`]:
    ///     lexe_bot_core::session::ToHome::BrowserControl
    pub(super) fn control(
        &self,
        driver: &Driver,
        client: ClientId,
        root: Option<Session>,
        take: bool,
    ) -> BrowserControlOutcome {
        let refused = |why: &str| BrowserControlOutcome::Refused {
            why: why.to_owned(),
        };
        let Some(session) = root else {
            return refused(Driver::NO_PAGE);
        };
        if !take {
            self.give_back(client, session);
            return BrowserControlOutcome::Done;
        }
        match self.take(driver, client, session) {
            Ok(()) => BrowserControlOutcome::Done,
            Err(why) => refused(why),
        }
    }

    /// Sends `events` to `session`'s tab, if `client` holds its control, as
    /// many as it is allowed.
    pub(super) fn input(
        &self,
        client: ClientId,
        session: Session,
        events: Vec<BrowserInput>,
    ) {
        let mut state = self.lock();
        let Some(control) = state.live(session) else {
            return;
        };
        if control.hold.viewer() != ViewerId(client) {
            return;
        }
        let events = events.into_iter().take(Input::MAX_EVENTS).map(input);
        if control.hold.send(events.collect()) {
            control.used = Instant::now();
        }
    }

    /// Forgets `client`, which has gone: its asks for pictures, and its
    /// control.
    pub(super) fn client_gone(&self, driver: &Driver, client: ClientId) {
        let viewer = ViewerId(client);
        let mut state = self.lock();
        state
            .controls
            .retain(|_, control| control.hold.viewer() != viewer);
        driver.viewer_gone(viewer);
    }

    /// Whether a panic poisoned them.
    pub(super) fn is_poisoned(&self) -> bool {
        self.0.is_poisoned()
    }

    /// Gives `client` control of `session`'s tab, from any device that held
    /// it.
    fn take(
        &self,
        driver: &Driver,
        client: ClientId,
        session: Session,
    ) -> Result<(), &'static str> {
        let viewer = ViewerId(client);
        let now = Instant::now();
        let mut state = self.lock();
        if let Some(control) = state.live(session) {
            control.hold.pass(viewer)?;
            control.used = now;
            return Ok(());
        }
        let hold = driver.hold(session, viewer)?;
        let id = state.next();
        let lapse = Self::lapse(Arc::downgrade(&self.0), session, id);
        let control = Control {
            id,
            hold,
            used: now,
            lapsing: LxTask::spawn_unlogged("control lapse", lapse),
        };
        state.controls.insert(session, control);
        Ok(())
    }

    /// Ends `client`'s control of `session`'s tab, if it holds it.
    fn give_back(&self, client: ClientId, session: Session) {
        let mut state = self.lock();
        let holder = state.live(session).map(|control| control.hold.viewer());
        if holder == Some(ViewerId(client)) {
            state.controls.remove(&session);
        }
    }

    /// Who holds control of `session`'s tab, as `client` sees it.
    fn state(&self, client: ClientId, session: Session) -> BrowserControlState {
        let mut state = self.lock();
        match state.live(session) {
            Some(control) if control.hold.viewer() == ViewerId(client) =>
                BrowserControlState::Mine,
            Some(_) => BrowserControlState::Other,
            None => BrowserControlState::None,
        }
    }

    /// Ends control `id` of `session`'s tab once it lapses, as it finds
    /// when it was last used each time its wait ends.
    async fn lapse(controls: Weak<Mutex<State>>, session: Session, id: u64) {
        let mut at = Instant::now() + Self::LAPSE;
        loop {
            time::sleep_until(at).await;
            let Some(controls) = controls.upgrade() else {
                return;
            };
            let lapse = controls.lock().unwrap().lapse(session, id);
            drop(controls);
            let Some(lapse) = lapse else {
                return;
            };
            at = lapse;
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }
}

impl State {
    /// `session`'s control, unless it ended: its hand stopped on its own, as
    /// when the tab or the browser closed.
    fn live(&mut self, session: Session) -> Option<&mut Control> {
        let control = self.controls.get(&session);
        if control.is_some_and(|control| control.hold.is_ended()) {
            self.controls.remove(&session);
        }
        self.controls.get_mut(&session)
    }

    /// A number not given before.
    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// When control `id` of `session`'s tab lapses, by when it was last
    /// used; `None` once it ended, which it does here if it has lapsed.
    fn lapse(&mut self, session: Session, id: u64) -> Option<Instant> {
        let control = self.controls.get(&session);
        let control = control.filter(|control| control.id == id)?;
        let at = control.used + Controls::LAPSE;
        if at > Instant::now() {
            return Some(at);
        }
        // Dropped, it lets go, and its lapse task ends with it.
        self.controls.remove(&session);
        None
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.lapsing.abort();
    }
}

/// `event`, a device's, as the driver takes it.
fn input(event: BrowserInput) -> Input {
    match event {
        BrowserInput::Pointer {
            act,
            x,
            y,
            button,
            clicks,
        } => {
            let act = match act {
                PointerAct::Move => live::PointerAct::Move,
                PointerAct::Down => live::PointerAct::Down,
                PointerAct::Up => live::PointerAct::Up,
                PointerAct::Unknown => live::PointerAct::Unknown,
            };
            let button = match button {
                PointerButton::Left => live::PointerButton::Left,
                PointerButton::Middle => live::PointerButton::Middle,
                PointerButton::Right => live::PointerButton::Right,
                PointerButton::Unknown => live::PointerButton::Unknown,
            };
            Input::Pointer {
                act,
                x,
                y,
                button,
                clicks,
            }
        }
        BrowserInput::Wheel { x, y, dx, dy } => Input::Wheel { x, y, dx, dy },
        BrowserInput::Key {
            act,
            key,
            code,
            ctrl,
            shift,
            alt,
            meta,
        } => {
            let act = match act {
                KeyAct::Down => live::KeyAct::Down,
                KeyAct::Up => live::KeyAct::Up,
                KeyAct::Unknown => live::KeyAct::Unknown,
            };
            Input::Key {
                act,
                key,
                code,
                ctrl,
                shift,
                alt,
                meta,
            }
        }
        BrowserInput::Text { text } => Input::Text { text },
        BrowserInput::Unknown => Input::Unknown,
    }
}
