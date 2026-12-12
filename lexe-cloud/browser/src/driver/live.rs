//! The live view of a session's tab: pictures of its page, for the devices
//! that ask for them, and a person's input to it.
//!
//! A browser call holds the driver's lock for its whole length, its waits
//! for a page included, so the view takes the lock only to start the
//! browser. The calls publish the browser's connection and the tab each session
//! uses (`Live::publish`), and the view drives a tab in sessions of its
//! own on that connection, beside the calls.
//!
//! - A viewer, such as a person's device, asks for each picture
//!   ([`Driver::frame`]), and for the next only once it has the last, so
//!   nothing queues up for a slow one. A tab's `Stream` runs while devices ask:
//!   the browser's screencast, which sends a picture as the page paints, paced
//!   to `Live::GAP`. An ask for a session with no tab yet waits while a call of
//!   the session's is under way (`Calling`), which may give it one.
//! - A person's hand goes on a tab while its caller keeps a [`Hold`]
//!   ([`Driver::hold`]), which passes it between the person's viewers. Their
//!   input goes to the tab in order (`Hand`), and what they held is released as
//!   the hand passes or lets go.
//! - While a hand is on a session's tab, the session's calls wait
//!   (`Live::until_free`), and after its input the tab's references are stale.
//! - A person may also have the computer's screen in hand
//!   ([`Driver::hold_screen`]); their input reaches the browser without the
//!   driver. While they do, every session's calls wait, and the first to begin
//!   after makes every tab's references stale (`Live::begin`).

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, hash_map::Entry},
    fmt,
    io::Cursor,
    mem,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader};
use lexe_tokio::task::LxTask;
use tokio::{
    sync::{Notify, OwnedMutexGuard, mpsc, oneshot, watch},
    time::{self, Instant},
};
use url::Url;

use super::{Driver, Session, State, Tab};
use crate::{
    cdp::{
        Cdp, CdpError, Command, RawEvent, SessionId, dom,
        input::{
            DispatchKeyEvent, DispatchMouseEvent, InsertText, KeyEventKind,
            MouseEventKind,
        },
        page,
        target::{self, TargetId},
    },
    machine::Machine,
};

#[cfg(test)]
mod test;

/// A viewer of tabs, such as a person's device, by a number its caller
/// gives it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ViewerId(pub u64);

/// What a viewer's ask for a picture of a session's tab is answered. Its
/// `Debug` shows a picture as the count of its bytes.
#[derive(Eq, PartialEq)]
pub enum FrameOutcome {
    /// A picture of the tab newer than the ask's `after`: a JPEG of at most
    /// [`Self::MAX_FRAME_LEN`] bytes and the ask's width. `width` and
    /// `height` are the page's viewport in CSS pixels, which an input's
    /// points are in, whatever the picture's own size.
    Frame {
        seq: u64,
        data: Vec<u8>,
        width: u32,
        height: u32,
        view: ViewState,
    },
    /// No newer picture came within [`Self::WAIT_SECS`], or a newer ask of
    /// the viewer's replaced this one.
    Same { view: ViewState },
    /// No picture can come, as `why` tells a person.
    Closed { why: &'static str },
}

/// The tab, as an answer to an ask shows it besides its picture.
#[derive(Debug, Eq, PartialEq)]
pub struct ViewState {
    /// The page's host, never its whole address, as the browser has it.
    pub host: Option<String>,
    /// The page's title, as the browser has it; empty for none.
    pub title: String,
    /// Whether a call of the session's waits for a hand on its tab, or on
    /// the screen, to let go.
    pub waiting: bool,
}

/// A person's hand on a session's tab, which takes their input as one
/// viewer's at a time. The session's calls wait as long as it lives, so its
/// caller bounds how long it keeps it. Dropped, it lets go: the input
/// already sent goes on, then what was held is released.
pub struct Hold {
    live: Arc<Live>,
    session: Option<Session>,
    id: u64,
    viewer: ViewerId,
    orders: mpsc::Sender<Order>,
}

/// A person's input to a tab. A point is in the page's viewport, in CSS
/// pixels, as a frame's `width` and `height` are.
#[derive(Clone)]
pub enum Input {
    /// The mouse moved to a point, or a button went down or up there.
    /// `clicks` counts a down's clicks in a row: 2 for a double click.
    Pointer {
        act: PointerAct,
        x: i32,
        y: i32,
        button: PointerButton,
        clicks: u8,
    },
    /// The wheel turned at a point, by `dx` and `dy` CSS pixels.
    Wheel { x: i32, y: i32, dx: i32, dy: i32 },
    /// A key went down or up. `key` and `code` as a browser's keyboard
    /// event names them, as `"a"` and `"KeyA"`, or `"Enter"` and `"Enter"`.
    Key {
        act: KeyAct,
        key: String,
        code: String,
        ctrl: bool,
        shift: bool,
        alt: bool,
        meta: bool,
    },
    /// Text to put where the caret is, as a paste, a phone's keyboard or
    /// an input method puts it, of at most [`Self::MAX_TEXT_CHARS`].
    Text { text: String },
    /// An input its caller doesn't know, which is ignored.
    Unknown,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum PointerAct {
    Move,
    Down,
    Up,
    /// An act its caller doesn't know, which is ignored.
    Unknown,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum PointerButton {
    Left,
    Middle,
    Right,
    /// A button its caller doesn't know, which is ignored.
    Unknown,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum KeyAct {
    Down,
    Up,
    /// An act its caller doesn't know, which is ignored.
    Unknown,
}

/// What the live view shares with the driver's calls, under a lock held for
/// moments.
#[derive(Default)]
pub(super) struct Live {
    state: Mutex<LiveState>,
    /// Wakes those that wait for a publish, or for control of a tab or the
    /// screen to end.
    changed: Notify,
}

#[derive(Default)]
struct LiveState {
    /// The browser's connection, as the calls last published it.
    cdp: Weak<Cdp>,
    /// The tab each session uses, as the calls last published it, with those
    /// of `opened` over it.
    tabs: HashMap<Option<Session>, TargetId>,
    /// The tabs a person's click opened, each with the tab it was opened
    /// from, which become their sessions' own at the next call.
    opened: HashMap<Option<Session>, (TargetId, TargetId)>,
    /// When a device last asked for a picture, took control or sent input,
    /// which keeps the browser from its idle close.
    used: Option<Instant>,
    views: HashMap<Option<Session>, View>,
    asks: HashMap<(ViewerId, Option<Session>), Ask>,
    /// When each viewer was last answered a picture.
    shown: HashMap<ViewerId, Instant>,
    /// The hands on each session's tab, in the order put on, until each let
    /// go of what it held. Only the last may be held.
    hands: HashMap<Option<Session>, Vec<Grip>>,
    allowances: HashMap<ViewerId, Allowance>,
    /// How many calls of each session wait for the hands on its tab, or on
    /// the screen, to let go.
    waiting: HashMap<Option<Session>, usize>,
    /// How many calls of each session are under way, running or waiting their
    /// turn.
    calling: HashMap<Option<Session>, usize>,
    /// The sessions whose tab a person's input reached since a call last
    /// used it.
    touched: HashSet<Option<Session>>,
    /// Until when a person has the screen in hand. It stays past then,
    /// until a call that begins has made every tab's references stale.
    screen: Option<Instant>,
    /// The last number given to a picture, as its `seq`, or to a view, an
    /// ask or a hand, which tells it from those before.
    last: u64,
}

/// A hand on a session's tab, until it let go of what it held.
struct Grip {
    id: u64,
    /// Whether its [`Hold`] lives.
    held: bool,
}

/// A tab's stream of pictures, while devices ask for them.
struct View {
    id: u64,
    target: TargetId,
    pictures: watch::Sender<Option<Arc<Picture>>>,
    /// The width of the pictures asked for: the least of the asks'.
    width: u32,
    /// When an ask last began or ended.
    wanted: Instant,
}

/// A device's ask for a picture, in flight.
struct Ask {
    id: u64,
    width: u32,
    /// Dropped as a newer ask of the device's replaces it, which ends it.
    _replaced: oneshot::Sender<()>,
}

/// An ask in flight, which [`Live::ask`] counts in until it is dropped.
struct Asking<'a> {
    live: &'a Live,
    key: (ViewerId, Option<Session>),
    id: u64,
    /// Ends once a newer ask of the device's replaces it.
    replaced: oneshot::Receiver<()>,
}

/// A picture of a tab's page.
struct Picture {
    seq: u64,
    jpeg: Vec<u8>,
    /// Its own width, in pixels.
    width: u32,
    /// The page's viewport, in CSS pixels.
    viewport: (u32, u32),
}

/// A viewer's input to a tab.
struct Order {
    from: ViewerId,
    events: Vec<Input>,
}

/// A viewer's allowance of input events, which refills at
/// [`Live::INPUT_RATE`] a second, up to as many.
struct Allowance {
    left: f64,
    at: Instant,
}

/// A call that waits for the hands on a tab, or on the screen, to let go,
/// counted in while it lasts.
struct Waiting<'a> {
    live: &'a Live,
    session: Option<Session>,
}

/// A call of a session's, counted in from its start to its end.
pub(super) struct Calling {
    live: Arc<Live>,
    session: Option<Session>,
}

/// Why an ask is answered without a picture.
enum Unseen {
    /// None came in time: `same`.
    Late,
    /// No call published a browser that is open.
    NotOpen,
    /// The session has no tab, which a call of its under way may give it.
    NoTabYet,
    /// None can come, as the words say: `closed`.
    Closed(&'static str),
}

/// A tab's screencast, in a CDP session of its own.
struct Stream {
    live: Arc<Live>,
    cdp: Arc<Cdp>,
    session: Option<Session>,
    id: u64,
    cdp_session: SessionId,
    /// The width of the pictures asked for.
    width: u32,
    /// How many steps the pictures' size is lowered, as [`Stream::size`]
    /// takes them.
    lowered: usize,
}

/// A person's hand on a tab: the CDP session their input goes to, and
/// what they hold.
struct Hand {
    target: TargetId,
    session: SessionId,
    /// Answers the tab's dialogs as a call's would, which would otherwise
    /// wait where nobody sees them.
    answering: LxTask<()>,
    /// The viewport, in CSS pixels, within which a point is kept, and when
    /// it was measured.
    viewport: (f64, f64),
    measured: Instant,
    point: (f64, f64),
    /// The buttons held, as [`DispatchMouseEvent::buttons`] has them.
    buttons: u32,
    /// The keys held, in the order pressed.
    keys: Vec<Key>,
    /// Whether the person's last press focused a picker, which then has the
    /// focus until another press or a Tab ([`Hand::focus_picker`]).
    picker: bool,
    /// The viewer whose input was last sent.
    from: Option<ViewerId>,
}

/// A key as the browser takes it.
#[derive(Clone)]
struct Key {
    key: Cow<'static, str>,
    /// Where it is on the keyboard; empty if the table doesn't know.
    code: Cow<'static, str>,
    /// Its Windows key code, which a page reads as `keyCode`.
    number: u32,
    /// What it types, if anything.
    text: Option<Cow<'static, str>>,
}

impl Driver {
    /// What a person is told of a session without a page in the browser.
    pub const NO_PAGE: &str = "This chat has no page in the browser yet.";

    /// A picture of the page in `session`'s tab, newer than `after`, at most
    /// `max_width` wide, for `viewer`. A session's first ask starts its
    /// stream, and starts the browser as a call does if it isn't open. A
    /// viewer's ask replaces its last for the session, which is answered
    /// `Same`.
    pub async fn frame(
        self: &Arc<Self>,
        computer: Arc<dyn Machine>,
        viewer: ViewerId,
        session: Session,
        after: Option<u64>,
        max_width: u32,
    ) -> FrameOutcome {
        let session = Some(session);
        let width =
            max_width.clamp(FrameOutcome::MIN_WIDTH, FrameOutcome::MAX_WIDTH);
        let deadline = Instant::now() + Live::WAIT;
        let Some(mut asking) = self.live.ask(viewer, session, width) else {
            return FrameOutcome::Closed {
                why: Live::TOO_MANY,
            };
        };
        // An `after` past the last number given is of a driver before this
        // one, and would hold back every picture.
        let after = after.filter(|after| *after <= self.live.last());
        let picture =
            self.picture(&computer, viewer, session, after, width, deadline);
        let pictured = tokio::select! {
            pictured = picture => pictured,
            _ = &mut asking.replaced => Err(Unseen::Late),
        };
        drop(asking);

        let picture = match pictured {
            Ok(picture) => Some(picture),
            Err(Unseen::Late | Unseen::NotOpen | Unseen::NoTabYet) => None,
            Err(Unseen::Closed(why)) => return FrameOutcome::Closed { why },
        };
        let view = self.view_state(session).await;
        match picture {
            Some(picture) => FrameOutcome::Frame {
                seq: picture.seq,
                data: picture.jpeg.clone(),
                width: picture.viewport.0,
                height: picture.viewport.1,
                view,
            },
            None => FrameOutcome::Same { view },
        }
    }

    /// Puts a person's hand on `session`'s tab, as `viewer`'s, for as long
    /// as the [`Hold`] lives. Refused, with what a person is told, while
    /// another hold of the session's lives, or if the session has no tab in
    /// an open browser. A hand put on as the one before lets go waits for
    /// it to have let go, so two never send to a tab at once.
    pub fn hold(
        &self,
        session: Session,
        viewer: ViewerId,
    ) -> Result<Hold, &'static str> {
        self.live.hold(Some(session), viewer)
    }

    /// Says that a person has the computer's screen in hand until `until`,
    /// or, for `None`, that they let it go. Their input reaches the browser
    /// without the driver, which sees none of it. Each call replaces what
    /// the last said, so a later time extends the hold and an earlier one
    /// shortens it.
    ///
    /// While the screen is held, no call begins: each waits, as for a hand
    /// on its session's tab, and goes on once `until` has passed or the
    /// person let go. A call under way as the screen is taken runs to its
    /// end, as an act cut in two could leave a button held down. After the
    /// hold, every tab's references are stale until its page is read again,
    /// as the person's input may have changed any page.
    ///
    /// It never waits. Its caller bounds `until`, as a [`Hold`]'s caller
    /// bounds how long it keeps it.
    pub fn hold_screen(&self, until: Option<Instant>) {
        self.live.hold_screen(until);
    }

    /// Forgets `viewer`, which has gone: its asks, and its allowance of
    /// input.
    pub fn viewer_gone(&self, viewer: ViewerId) {
        self.live.viewer_gone(viewer);
    }

    /// The newest picture of `session`'s tab after `after`, at most `width`
    /// wide, once `viewer` may have another, by `deadline`.
    async fn picture(
        self: &Arc<Self>,
        computer: &Arc<dyn Machine>,
        viewer: ViewerId,
        session: Option<Session>,
        after: Option<u64>,
        width: u32,
        deadline: Instant,
    ) -> Result<Arc<Picture>, Unseen> {
        // An ask follows a stream that ended, as for a new tab, to the next,
        // a few times at most.
        for _ in 0..Live::MAX_FOLLOWED {
            let viewed = self.viewed(computer, session, width, deadline);
            let mut pictures = viewed.await?;
            loop {
                let newest = pictures.borrow_and_update().clone();
                let fits = newest.filter(|picture| {
                    picture.width <= width
                        && after.is_none_or(|after| picture.seq > after)
                });
                if let Some(picture) = fits {
                    match self.live.may_show(viewer) {
                        Ok(()) => return Ok(picture),
                        Err(next) if next < deadline => {
                            time::sleep_until(next).await;
                            continue;
                        }
                        Err(_) => return Err(Unseen::Late),
                    }
                }
                tokio::select! {
                    changed = pictures.changed() => if changed.is_err() {
                        break;
                    },
                    () = time::sleep_until(deadline) =>
                        return Err(Unseen::Late),
                }
            }
        }
        Err(Unseen::Late)
    }

    /// `session`'s stream of pictures, started if need be, with the browser,
    /// as a call does, if no call published it open, by `deadline`.
    async fn viewed(
        self: &Arc<Self>,
        computer: &Arc<dyn Machine>,
        session: Option<Session>,
        width: u32,
        deadline: Instant,
    ) -> Result<watch::Receiver<Option<Arc<Picture>>>, Unseen> {
        loop {
            let mut published = pin!(self.live.changed.notified());
            published.as_mut().enable();
            match self.live.view(session, width) {
                Err(Unseen::NotOpen) => (),
                // The call publishes the session's tab, or ends without one.
                Err(Unseen::NoTabYet) => tokio::select! {
                    () = published => continue,
                    () = time::sleep_until(deadline) =>
                        return Err(Unseen::Late),
                },
                viewed => return viewed,
            }

            match time::timeout_at(deadline, computer.ready()).await {
                Ok(Ok(())) => (),
                Ok(Err(_)) => return Err(Unseen::Closed(Live::UNAVAILABLE)),
                Err(_) => return Err(Unseen::Late),
            }
            // A call that holds the browser publishes it.
            let Ok(state) = self.state.clone().try_lock_owned() else {
                tokio::select! {
                    () = published => continue,
                    () = time::sleep_until(deadline) =>
                        return Err(Unseen::Late),
                }
            };
            // The start goes on past the deadline, for the next ask.
            let reach = self.clone().reach(state, computer.clone(), session);
            // Not an `LxTask`, which would raise the start's panic here: the
            // view answers that there is no browser, as it always has.
            #[allow(clippy::disallowed_methods)]
            let reaching = tokio::spawn(reach);
            match time::timeout_at(deadline, reaching).await {
                Ok(Ok(Ok(()))) => (),
                Ok(Ok(Err(why))) => return Err(Unseen::Closed(why)),
                Ok(Err(_)) => return Err(Unseen::Closed(Live::NO_BROWSER)),
                Err(_) => return Err(Unseen::Late),
            }
        }
    }

    /// Starts the browser, if it isn't open, and takes `session`'s tab, as a
    /// call does, with the driver's lock, `state`; the end publishes them.
    async fn reach(
        self: Arc<Self>,
        state: OwnedMutexGuard<State>,
        computer: Arc<dyn Machine>,
        session: Option<Session>,
    ) -> Result<(), &'static str> {
        let using = self.using_locked(state, &*computer, &mut |_| ()).await;
        let mut using = using.map_err(|_| Live::NO_BROWSER)?;
        let tab = using.open().session_tab(session).await;
        tab.map(drop).map_err(|_| Live::NO_BROWSER)
    }

    /// What is shown of `session`'s tab besides its picture.
    async fn view_state(&self, session: Option<Session>) -> ViewState {
        let (tab, waiting) = self.live.seen(session);
        let info = match tab {
            Some((cdp, target_id)) => {
                let get = target::GetTargetInfo { target_id };
                let info = time::timeout(Live::INFO_WAIT, cdp.call(None, &get));
                let info = info.await;
                info.ok().and_then(Result::ok).map(|info| info.target_info)
            }
            None => None,
        };
        let (url, title) =
            info.map(|info| (info.url, info.title)).unwrap_or_default();
        let url = Url::parse(&url).ok();
        let host = url.as_ref().and_then(Url::host_str).map(str::to_owned);
        ViewState {
            host,
            title,
            waiting,
        }
    }
}

impl FrameOutcome {
    /// The most bytes of a picture.
    pub const MAX_FRAME_LEN: usize = 256 * 1024;
    /// The narrowest and widest an ask's `max_width` is taken as.
    pub const MIN_WIDTH: u32 = 320;
    pub const MAX_WIDTH: u32 = 1600;
    /// How long an ask waits for a newer picture before it is answered
    /// `Same`.
    pub const WAIT_SECS: u64 = 10;
}

impl fmt::Debug for FrameOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame {
                seq,
                data,
                width,
                height,
                view,
            } => f
                .debug_struct("Frame")
                .field("seq", seq)
                .field("bytes", &data.len())
                .field("width", width)
                .field("height", height)
                .field("view", view)
                .finish_non_exhaustive(),
            Self::Same { view } =>
                f.debug_struct("Same").field("view", view).finish(),
            Self::Closed { why } =>
                f.debug_struct("Closed").field("why", why).finish(),
        }
    }
}

impl Hold {
    /// The viewer whose input it takes.
    pub fn viewer(&self) -> ViewerId {
        self.viewer
    }

    /// Whether its hand stopped on its own, as when the tab or the browser
    /// closed: it takes no more input.
    pub fn is_ended(&self) -> bool {
        let state = self.live.lock();
        let mut grips = state.hands.get(&self.session).into_iter().flatten();
        !grips.any(|grip| grip.id == self.id)
    }

    /// Passes it to `viewer`, as a person's take moves it between their
    /// devices: what the viewer before held is released at once. Refused,
    /// with what a person is told, if the session has no tab in an open
    /// browser.
    pub fn pass(&mut self, viewer: ViewerId) -> Result<(), &'static str> {
        let mut state = self.live.lock();
        state.cdp_with_tab(self.session).ok_or(Driver::NO_PAGE)?;
        state.used = Some(Instant::now());
        if self.viewer != viewer {
            self.viewer = viewer;
            let moved = Order {
                from: viewer,
                events: Vec::new(),
            };
            let _ = self.orders.try_send(moved);
        }
        Ok(())
    }

    /// Queues `events` for the tab, as many as its viewer is allowed, and
    /// [`Input::MAX_EVENTS`] at most; answers whether any were.
    pub fn send(&self, mut events: Vec<Input>) -> bool {
        let mut guard = self.live.lock();
        let state = &mut *guard;
        let now = Instant::now();
        let allowance = state.allowances.entry(self.viewer);
        let allowance = allowance.or_insert_with(|| Allowance::full(now));
        let wanted = events.len().min(Input::MAX_EVENTS);
        events.truncate(allowance.take(wanted, now));
        let order = Order {
            from: self.viewer,
            events,
        };
        if order.events.is_empty() || self.orders.try_send(order).is_err() {
            return false;
        }
        state.used = Some(now);
        state.touched.insert(self.session);
        true
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.live.let_go(self.session, self.id);
    }
}

impl Input {
    /// The most events a hold sends at once; it drops the rest.
    pub const MAX_EVENTS: usize = 64;
    /// The most characters of a `Text`; a longer one is dropped.
    pub const MAX_TEXT_CHARS: usize = 4096;
}

impl Live {
    /// The longest an ask waits for a newer picture.
    const WAIT: Duration = Duration::from_secs(FrameOutcome::WAIT_SECS);
    /// The least time between two pictures to a viewer, and between two the
    /// browser sends a stream: 5 a second.
    const GAP: Duration = Duration::from_millis(200);
    /// How long a stream runs on after the last ask.
    const LINGER: Duration = Duration::from_secs(3);
    /// The most sessions a viewer asks for pictures of at once.
    const MAX_ASKS: usize = 8;
    /// The most streams an ask follows, as each ends.
    const MAX_FOLLOWED: usize = 3;
    /// The most input events a viewer sends a second.
    const INPUT_RATE: u32 = 300;
    /// The most inputs of a hand's that wait to be sent to a tab.
    const QUEUE: usize = 64;
    /// How long a page's address and title are waited for.
    const INFO_WAIT: Duration = Duration::from_secs(2);
    /// What a person is told.
    const HELD: &str = "This chat's page is already held.";
    const UNAVAILABLE: &str = "The computer is unavailable.";
    const NO_BROWSER: &str = "The browser couldn't start on the computer.";
    const TOO_MANY: &str = "Too many views of the browser at once.";

    /// Publishes `cdp`, the browser's connection, and `in_use`, the tab each
    /// session uses, as a call has them.
    pub(super) fn publish(
        &self,
        cdp: &Arc<Cdp>,
        in_use: &HashMap<Option<Session>, TargetId>,
    ) {
        let mut guard = self.lock();
        let state = &mut *guard;
        let cdp = Arc::downgrade(cdp);
        // The tabs a person's click opened are of the connection before.
        if !state.cdp.ptr_eq(&cdp) {
            state.opened.clear();
            state.cdp = cdp;
        }
        let opened = state.opened.iter();
        let opened = opened.map(|(session, (tab, _))| (*session, tab.clone()));
        state.tabs = in_use.clone();
        state.tabs.extend(opened);
        drop(guard);
        self.changed.notify_waiters();
    }

    /// When a device last used the view, or until when a person holds the
    /// screen, if later, which keeps the browser open.
    pub(super) fn used(&self) -> Option<Instant> {
        let state = self.lock();
        state.used.max(state.screen)
    }

    /// The tabs a person's click opened in `cdp`'s browser since the last
    /// call, each with its session, whose tab it becomes.
    pub(super) fn take_opened(
        &self,
        cdp: &Arc<Cdp>,
    ) -> Vec<(Option<Session>, TargetId)> {
        let mut state = self.lock();
        let ours = state.cdp.ptr_eq(&Arc::downgrade(cdp));
        let opened = state.opened.drain();
        let opened = opened.map(|(session, (tab, _))| (session, tab));
        opened.filter(|_| ours).collect()
    }

    /// Whether a person's input reached `session`'s tab since a call last
    /// asked.
    pub(super) fn take_touched(&self, session: Option<Session>) -> bool {
        self.lock().touched.remove(&session)
    }

    /// Waits while a hand is on `session`'s tab or the screen, telling `say`
    /// so with `words` unless the call `said` them.
    pub(super) async fn until_free(
        &self,
        session: Option<Session>,
        words: &str,
        said: &mut bool,
        say: &mut (dyn FnMut(&str) + Send),
    ) {
        let held = |state: &LiveState| {
            if state.hands.contains_key(&session) {
                return Some((session, None));
            }
            let lapses = state.screen_held()?;
            Some((session, Some(lapses)))
        };
        self.wait_while(held, words, said, say).await;
    }

    /// Waits while a hand is on `target`'s tab, as any session's, telling
    /// `say` so with `words` unless the call `said` them.
    pub(super) async fn until_tab_free(
        &self,
        target: &TargetId,
        words: &str,
        said: &mut bool,
        say: &mut (dyn FnMut(&str) + Send),
    ) {
        let held = |state: &LiveState| Some((state.holder(target)?, None));
        self.wait_while(held, words, said, say).await;
    }

    /// Takes `target`'s tab from every session but `session`, whose call is to
    /// switch to it or close it, unless a hand is on it as another
    /// session's: then `false`.
    pub(super) fn take_tab(
        &self,
        session: Option<Session>,
        target: &TargetId,
    ) -> bool {
        let mut guard = self.lock();
        let state = &mut *guard;
        if state.holder(target).is_some_and(|holder| holder != session) {
            return false;
        }
        state
            .tabs
            .retain(|other, tab| *other == session || tab != target);
        state
            .opened
            .retain(|other, (tab, _)| *other == session || tab != target);
        true
    }

    /// Whether a hand is on `target`'s tab.
    pub(super) fn is_held(&self, target: &TargetId) -> bool {
        self.lock().holder(target).is_some()
    }

    /// Whether a call of `session`'s may begin, as no hand is on its tab or
    /// the screen. One that may takes the mark a hold of the screen left,
    /// and answers whether there was one: then every tab's references are
    /// stale. One lock covers the look and the take, so that no new hold
    /// comes between to replace the mark.
    pub(super) fn begin(&self, session: Option<Session>) -> Option<bool> {
        let mut state = self.lock();
        if state.hands.contains_key(&session) || state.screen_held().is_some() {
            return None;
        }
        Some(state.screen.take().is_some())
    }

    pub(super) fn is_poisoned(&self) -> bool {
        self.state.is_poisoned()
    }

    fn lock(&self) -> MutexGuard<'_, LiveState> {
        self.state.lock().unwrap()
    }

    /// Waits while `held` answers for a hand on what the call is for, its
    /// tab or the screen: the session to count the call in as waiting for,
    /// and when the hand lapses by itself, if it does. Tells `say` so with
    /// `words` unless the call `said` them.
    async fn wait_while(
        &self,
        held: impl Fn(&LiveState) -> Option<(Option<Session>, Option<Instant>)>,
        words: &str,
        said: &mut bool,
        say: &mut (dyn FnMut(&str) + Send),
    ) {
        let mut waiting = None;
        loop {
            let mut ended = pin!(self.changed.notified());
            ended.as_mut().enable();
            let held = held(&self.lock());
            let Some((holder, lapses)) = held else {
                return;
            };
            if !mem::replace(said, true) {
                say(&format!("{words}\n"));
            }
            if waiting.is_none() {
                waiting = Some(Waiting::new(self, holder));
            }
            // A hold of the screen lapses at its time, with no notify.
            match lapses {
                Some(lapses) => tokio::select! {
                    () = ended => (),
                    () = time::sleep_until(lapses) => (),
                },
                None => ended.await,
            }
        }
    }

    /// The last number given.
    fn last(&self) -> u64 {
        self.lock().last
    }

    /// `session`'s tab, while the browser is open.
    fn tab(&self, session: Option<Session>) -> Option<TargetId> {
        let state = self.lock();
        state.cdp()?;
        state.tabs.get(&session).cloned()
    }

    /// `viewer`'s ask for a picture of `session`'s tab at most `width` wide,
    /// which replaces its last for the session; `None` if it asks for too many
    /// sessions.
    fn ask(
        &self,
        viewer: ViewerId,
        session: Option<Session>,
        width: u32,
    ) -> Option<Asking<'_>> {
        let mut state = self.lock();
        let key = (viewer, session);
        let asking = state.asks.keys().filter(|(asker, _)| *asker == viewer);
        let full = asking.count() >= Self::MAX_ASKS;
        if full && !state.asks.contains_key(&key) {
            return None;
        }
        let now = Instant::now();
        state.used = Some(now);
        if let Some(view) = state.views.get_mut(&session) {
            view.wanted = now;
        }
        let id = state.next();
        let (replacing, replaced) = oneshot::channel();
        let ask = Ask {
            id,
            width,
            _replaced: replacing,
        };
        state.asks.insert(key, ask);
        Some(Asking {
            live: self,
            key,
            id,
            replaced,
        })
    }

    /// `session`'s stream of pictures, started if need be, to make pictures
    /// at most `width` wide.
    fn view(
        self: &Arc<Self>,
        session: Option<Session>,
        width: u32,
    ) -> Result<watch::Receiver<Option<Arc<Picture>>>, Unseen> {
        let mut state = self.lock();
        let target = state.tabs.get(&session).cloned();
        // A view of another tab, as before a click opened this one, ends.
        let view = state.views.get(&session);
        if let Some(view) =
            view.filter(|view| Some(&view.target) == target.as_ref())
        {
            return Ok(view.pictures.subscribe());
        }
        let cdp = state.cdp().ok_or(Unseen::NotOpen)?;
        let Some(target) = target else {
            return Err(match state.calling.contains_key(&session) {
                true => Unseen::NoTabYet,
                false => Unseen::Closed(Driver::NO_PAGE),
            });
        };
        let id = state.next();
        let (pictures, receiver) = watch::channel(None);
        let view = View {
            id,
            target: target.clone(),
            pictures,
            width,
            wanted: Instant::now(),
        };
        state.views.insert(session, view);
        let stream = Stream::run(self.clone(), cdp, session, id, target);
        LxTask::spawn_unlogged("screencast", stream).detach();
        Ok(receiver)
    }

    /// The width stream `id` of `session`'s tab is to make its pictures, or
    /// `None` once it is to stop: its tab changed, or no device has asked
    /// for [`Self::LINGER`].
    fn keep(&self, session: Option<Session>, id: u64) -> Option<u32> {
        let mut guard = self.lock();
        let state = &mut *guard;
        let view =
            state.views.get_mut(&session).filter(|view| view.id == id)?;
        if state.tabs.get(&session) != Some(&view.target) {
            return None;
        }
        let asks = state
            .asks
            .iter()
            .filter(|((_, asked), _)| *asked == session);
        match asks.map(|(_, ask)| ask.width).min() {
            Some(width) => view.width = width,
            None if view.wanted.elapsed() >= Self::LINGER => return None,
            None => (),
        }
        Some(view.width)
    }

    /// Shows `picture` to those that watch stream `id` of `session`'s tab.
    fn show(&self, session: Option<Session>, id: u64, mut picture: Picture) {
        let mut state = self.lock();
        picture.seq = state.next();
        let view = state.views.get(&session).filter(|view| view.id == id);
        if let Some(view) = view {
            view.pictures.send_replace(Some(Arc::new(picture)));
        }
    }

    /// Forgets stream `id` of `session`'s tab, which ended.
    fn unwatch(&self, session: Option<Session>, id: u64) {
        let mut state = self.lock();
        if state.views.get(&session).is_some_and(|view| view.id == id) {
            state.views.remove(&session);
        }
    }

    /// Counts a picture to `viewer` in, unless the last was under
    /// [`Self::GAP`] ago: then when the next may go.
    fn may_show(&self, viewer: ViewerId) -> Result<(), Instant> {
        let mut state = self.lock();
        let now = Instant::now();
        if let Some(shown) = state.shown.get(&viewer)
            && *shown + Self::GAP > now
        {
            return Err(*shown + Self::GAP);
        }
        state.shown.insert(viewer, now);
        Ok(())
    }

    /// What is shown of `session`'s tab but its page: the tab, of which the
    /// page's address and title are read, and whether a call waits.
    fn seen(
        &self,
        session: Option<Session>,
    ) -> (Option<(Arc<Cdp>, TargetId)>, bool) {
        let state = self.lock();
        let tab = state.cdp().zip(state.tabs.get(&session).cloned());
        (tab, state.waiting.contains_key(&session))
    }

    /// Has `tab`, which a person's click in `opener`, `session`'s tab, opened,
    /// be the session's tab.
    fn opened(
        &self,
        session: Option<Session>,
        tab: TargetId,
        opener: TargetId,
    ) {
        let mut state = self.lock();
        if state.tabs.get(&session) != Some(&opener) {
            return;
        }
        state.tabs.insert(session, tab.clone());
        state.opened.insert(session, (tab, opener));
        drop(state);
        self.changed.notify_waiters();
    }

    /// Forgets `target`, `session`'s tab, which closed: the tab it was opened
    /// from, if a person's click opened it, is the session's again, unless
    /// another session has taken it since.
    fn closed(&self, session: Option<Session>, target: &TargetId) {
        let mut state = self.lock();
        if state.tabs.get(&session) != Some(target) {
            return;
        }
        let opener = match state.opened.remove(&session) {
            Some((tab, opener)) if tab == *target => Some(opener),
            _ => None,
        };
        let opener = opener
            .filter(|opener| !state.tabs.values().any(|tab| tab == opener));
        match opener {
            Some(opener) => state.tabs.insert(session, opener),
            None => state.tabs.remove(&session),
        };
        drop(state);
        self.changed.notify_waiters();
    }

    /// A hand on `session`'s tab, as `viewer`'s, unless the session has no
    /// tab in an open browser, or another hold of its lives.
    fn hold(
        self: &Arc<Self>,
        session: Option<Session>,
        viewer: ViewerId,
    ) -> Result<Hold, &'static str> {
        let mut state = self.lock();
        let cdp = state.cdp_with_tab(session).ok_or(Driver::NO_PAGE)?;
        let mut grips = state.hands.get(&session).into_iter().flatten();
        if grips.any(|grip| grip.held) {
            return Err(Self::HELD);
        }
        state.used = Some(Instant::now());
        let id = state.next();
        let grip = Grip { id, held: true };
        state.hands.entry(session).or_default().push(grip);
        let (orders, taken) = mpsc::channel(Self::QUEUE);
        let hand = Hand::run(self.clone(), cdp, session, id, taken);
        LxTask::spawn_unlogged("hand", hand).detach();
        Ok(Hold {
            live: self.clone(),
            session,
            id,
            viewer,
            orders,
        })
    }

    /// Lets hand `id` on `session`'s tab go, as its hold ended.
    fn let_go(&self, session: Option<Session>, id: u64) {
        let mut state = self.lock();
        let mut grips = state.hands.get_mut(&session).into_iter().flatten();
        if let Some(grip) = grips.find(|grip| grip.id == id) {
            grip.held = false;
        }
        drop(state);
        self.changed.notify_waiters();
    }

    /// Has the screen held until `until`, or, for `None`, let go: a hold
    /// that stands then ends now. The time of a hold that ended stays, as
    /// the mark that every tab's references are to go stale.
    fn hold_screen(&self, until: Option<Instant>) {
        let mut state = self.lock();
        let now = Instant::now();
        state.screen = match until {
            Some(until) => Some(until),
            None => state.screen.map(|held| held.min(now)),
        };
        drop(state);
        self.changed.notify_waiters();
    }

    /// Waits for hand `id`'s turn on `session`'s tab, once those put on
    /// before it let go; `false` if its hold ended first.
    async fn turn(&self, session: Option<Session>, id: u64) -> bool {
        loop {
            let mut changed = pin!(self.changed.notified());
            changed.as_mut().enable();
            let turn = self.lock().turn(session, id);
            match turn {
                Some(true) => return true,
                Some(false) => changed.await,
                None => return false,
            }
        }
    }

    /// Forgets hand `id` on `session`'s tab, which let go of what it held,
    /// and wakes the calls and the hand that waited.
    fn ended(&self, session: Option<Session>, id: u64) {
        let mut state = self.lock();
        if let Entry::Occupied(mut grips) = state.hands.entry(session) {
            grips.get_mut().retain(|grip| grip.id != id);
            if grips.get().is_empty() {
                grips.remove();
            }
        }
        drop(state);
        self.changed.notify_waiters();
    }

    /// Forgets `viewer`, which has gone: its asks, and its allowance.
    fn viewer_gone(&self, viewer: ViewerId) {
        let mut state = self.lock();
        state.asks.retain(|(asker, _), _| *asker != viewer);
        state.shown.remove(&viewer);
        state.allowances.remove(&viewer);
    }
}

impl LiveState {
    /// The browser's connection, while it is open.
    fn cdp(&self) -> Option<Arc<Cdp>> {
        self.cdp.upgrade().filter(|cdp| !cdp.is_closed())
    }

    /// The browser's connection, while it is open and `session` has a tab.
    fn cdp_with_tab(&self, session: Option<Session>) -> Option<Arc<Cdp>> {
        self.cdp().filter(|_| self.tabs.contains_key(&session))
    }

    /// A number not given before.
    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// Until when the screen is held, while it is.
    fn screen_held(&self) -> Option<Instant> {
        self.screen.filter(|until| *until > Instant::now())
    }

    /// The session as whose tab a hand is on `target`'s.
    fn holder(&self, target: &TargetId) -> Option<Option<Session>> {
        let mut held = self.hands.keys().copied();
        held.find(|session| self.tabs.get(session) == Some(target))
    }

    /// Whether hand `id` on `session`'s tab has its turn, as the first on;
    /// `None` once its hold ended.
    fn turn(&self, session: Option<Session>, id: u64) -> Option<bool> {
        let grips = self.hands.get(&session)?;
        let at = grips.iter().position(|grip| grip.id == id)?;
        grips[at].held.then_some(at == 0)
    }

    /// Counts one of `session`'s out of `counts`, which keeps no zero.
    fn count_out(
        counts: &mut HashMap<Option<Session>, usize>,
        session: Option<Session>,
    ) {
        if let Entry::Occupied(mut count) = counts.entry(session) {
            *count.get_mut() -= 1;
            if *count.get() == 0 {
                count.remove();
            }
        }
    }
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        let mut state = self.live.lock();
        let ask = state.asks.get(&self.key);
        if ask.is_some_and(|ask| ask.id == self.id) {
            state.asks.remove(&self.key);
        }
        // A stream lingers from the last ask's end.
        if let Some(view) = state.views.get_mut(&self.key.1) {
            view.wanted = Instant::now();
        }
    }
}

impl Allowance {
    fn full(now: Instant) -> Self {
        Self {
            left: f64::from(Live::INPUT_RATE),
            at: now,
        }
    }

    /// Takes as many of `wanted` events as it allows, and answers how many.
    fn take(&mut self, wanted: usize, now: Instant) -> usize {
        let rate = f64::from(Live::INPUT_RATE);
        let refill = now.duration_since(self.at).as_secs_f64() * rate;
        self.left = (self.left + refill).min(rate);
        self.at = now;
        let taken = (self.left as usize).min(wanted);
        self.left -= taken as f64;
        taken
    }
}

impl<'a> Waiting<'a> {
    fn new(live: &'a Live, session: Option<Session>) -> Self {
        *live.lock().waiting.entry(session).or_default() += 1;
        Self { live, session }
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        LiveState::count_out(&mut self.live.lock().waiting, self.session);
    }
}

impl Calling {
    pub(super) fn new(live: &Arc<Live>, session: Option<Session>) -> Self {
        *live.lock().calling.entry(session).or_default() += 1;
        Self {
            live: live.clone(),
            session,
        }
    }
}

impl Drop for Calling {
    /// Wakes the asks that waited for the session's tab.
    fn drop(&mut self) {
        LiveState::count_out(&mut self.live.lock().calling, self.session);
        self.live.changed.notify_waiters();
    }
}

impl Stream {
    /// The pictures' qualities, best first, each tried in turn while
    /// pictures are too large, before their width is lowered.
    const QUALITIES: [u8; 4] = [70, 50, 30, 15];
    /// The least width a picture is lowered to.
    const MIN_WIDTH: u32 = 160;
    /// How often it checks that devices still ask.
    const TICK: Duration = Duration::from_secs(1);

    /// Streams `target`, `session`'s tab, as view `id`, until it is to stop,
    /// in a CDP session of its own.
    async fn run(
        live: Arc<Live>,
        cdp: Arc<Cdp>,
        session: Option<Session>,
        id: u64,
        target: TargetId,
    ) {
        let attach = target::AttachToTarget {
            target_id: target.clone(),
            flatten: true,
        };
        let gone = match cdp.call(None, &attach).await {
            Ok(attached) => {
                let mut stream = Self {
                    live: live.clone(),
                    cdp,
                    session,
                    id,
                    cdp_session: attached.session_id,
                    width: 0,
                    lowered: 0,
                };
                let gone = stream.stream(&target).await;
                stream.stop().await;
                gone
            }
            Err(_) => true,
        };
        if gone {
            live.closed(session, &target);
        }
        live.unwatch(session, id);
    }

    /// Streams until no device asks, or the tab changes or goes, and
    /// answers whether it went.
    async fn stream(&mut self, target: &TargetId) -> bool {
        let mut frames = self.cdp.frames(&self.cdp_session);
        let mut events = self.cdp.events();
        let Some(width) = self.live.keep(self.session, self.id) else {
            return false;
        };
        self.width = width;
        // As a call's use does: a tab behind another doesn't paint.
        let front = target::ActivateTarget {
            target_id: target.clone(),
        };
        let _ = self.cdp.call(None, &front).await;
        self.start().await;

        let mut tick = time::interval(Self::TICK);
        let mut acked = None::<Instant>;
        loop {
            tokio::select! {
                frame = frames.recv() => {
                    let Some(frame) = frame else {
                        return false;
                    };
                    let on = Some(&self.cdp_session);
                    let Some(frame) = frame.parse::<page::ScreencastFrame>(on)
                    else {
                        continue;
                    };
                    // The browser sends the next picture once this one is
                    // acknowledged.
                    if let Some(acked) = acked {
                        time::sleep_until(acked + Live::GAP).await;
                    }
                    let ack = page::ScreencastFrameAck {
                        session_id: frame.session_id,
                    };
                    let _ = self.cdp.call(on, &ack).await;
                    acked = Some(Instant::now());
                    self.take(&frame).await;
                }
                event = events.next() => {
                    let Some(event) = event else {
                        return false;
                    };
                    let gone = event.parse::<target::TargetDestroyed>(None);
                    if gone.is_some_and(|gone| gone.target_id == *target) {
                        return true;
                    }
                }
                _ = tick.tick() => match self.live.keep(self.session, self.id) {
                    None => return false,
                    Some(width) if width != self.width => {
                        self.width = width;
                        self.start().await;
                    }
                    Some(_) => (),
                },
            }
        }
    }

    /// Shows `frame`'s picture to those that watch, if it fits; one too
    /// large lowers the pictures' size.
    async fn take(&mut self, frame: &page::ScreencastFrame) {
        let Ok(jpeg) = STANDARD.decode(&frame.data) else {
            return;
        };
        if jpeg.len() > FrameOutcome::MAX_FRAME_LEN {
            if self.lower() {
                self.start().await;
            }
            return;
        }
        if let Some(picture) = Picture::new(jpeg, &frame.metadata, self.width) {
            self.live.show(self.session, self.id, picture);
        }
    }

    /// The pictures' quality, and their width, as lowered.
    fn size(&self) -> (u8, u32) {
        let last = Self::QUALITIES.len() - 1;
        let quality = Self::QUALITIES[self.lowered.min(last)];
        let narrower = self.lowered.saturating_sub(last);
        let width = (0..narrower).fold(self.width, |width, _| width * 3 / 4);
        (quality, width.max(Self::MIN_WIDTH))
    }

    /// Lowers the pictures' quality, or else their width; `false` if they
    /// are at the least.
    fn lower(&mut self) -> bool {
        let last = Self::QUALITIES.len() - 1;
        let least = self.lowered >= last && self.size().1 == Self::MIN_WIDTH;
        if !least {
            self.lowered += 1;
        }
        !least
    }

    /// Starts the screencast anew, at the pictures' size.
    async fn start(&self) {
        let (quality, max_width) = self.size();
        let on = Some(&self.cdp_session);
        let _ = self.cdp.call(on, &page::StopScreencast {}).await;
        let start = page::StartScreencast {
            format: "jpeg",
            quality,
            max_width,
            max_height: max_width * 2,
        };
        let _ = self.cdp.call(on, &start).await;
    }

    async fn stop(&self) {
        let on = Some(&self.cdp_session);
        let _ = self.cdp.call(on, &page::StopScreencast {}).await;
        let detach = target::DetachFromTarget {
            session_id: self.cdp_session.clone(),
        };
        let _ = self.cdp.call(None, &detach).await;
    }
}

impl Picture {
    /// `jpeg` as a picture, with its screencast's `metadata`, unless it is
    /// unreadable or wider than `max_width`.
    fn new(
        jpeg: Vec<u8>,
        metadata: &page::ScreencastFrameMetadata,
        max_width: u32,
    ) -> Option<Self> {
        let reader =
            ImageReader::with_format(Cursor::new(&jpeg), ImageFormat::Jpeg);
        let (width, _) = reader.into_dimensions().ok()?;
        if width > max_width {
            return None;
        }
        // As a whole number, which `as` bounds.
        let css = |dip: f64| dip.round() as u32;
        let viewport =
            (css(metadata.device_width), css(metadata.device_height));
        Some(Self {
            seq: 0,
            jpeg,
            width,
            viewport,
        })
    }
}

impl Hand {
    /// The longest an input event waits for its answer.
    const INPUT: Duration = Duration::from_secs(5);
    /// How long a measure of the viewport is kept.
    const MEASURED: Duration = Duration::from_secs(1);
    /// The most keys held at once.
    const MAX_KEYS: usize = 16;
    /// The most a wheel turns at once, in CSS pixels.
    const MAX_DELTA: i32 = 10_000;
    /// The types of `input` that open a picker as they are pressed.
    const PICKERS: &[&str] =
        &["color", "date", "datetime-local", "month", "time", "week"];

    /// Sends `orders`, the input to `session`'s tab, as hand `id`, from its
    /// turn until its hold ends, following the tab as a person's click opens
    /// another or it closes; then releases what is held.
    async fn run(
        live: Arc<Live>,
        cdp: Arc<Cdp>,
        session: Option<Session>,
        id: u64,
        mut orders: mpsc::Receiver<Order>,
    ) {
        let mut slot = None;
        if live.turn(session, id).await {
            let mut events = cdp.events();
            loop {
                let tab = live.tab(session);
                let Some(hand) = Self::follow(&mut slot, &cdp, tab).await
                else {
                    break;
                };
                tokio::select! {
                    order = orders.recv() => match order {
                        Some(order) => hand.send(&cdp, order).await,
                        None => break,
                    },
                    event = events.next() => match event {
                        Some(event) => hand.notice(&live, session, &event),
                        None => break,
                    },
                }
            }
        }
        if let Some(hand) = slot {
            hand.let_go(&cdp).await;
        }
        live.ended(session, id);
    }

    /// The hand in `slot`, on `target`: one on another tab lets go, and one
    /// is put on `target`.
    async fn follow<'a>(
        slot: &'a mut Option<Hand>,
        cdp: &Arc<Cdp>,
        target: Option<TargetId>,
    ) -> Option<&'a mut Hand> {
        if slot.as_ref().map(|hand| &hand.target) != target.as_ref() {
            if let Some(hand) = slot.take() {
                hand.let_go(cdp).await;
            }
            *slot = match target {
                Some(target) => Self::attach(cdp, target).await.ok(),
                None => None,
            };
        }
        slot.as_mut()
    }

    /// A hand on `target`'s tab, in a CDP session of its own.
    async fn attach(
        cdp: &Arc<Cdp>,
        target: TargetId,
    ) -> Result<Self, CdpError> {
        let attach = target::AttachToTarget {
            target_id: target.clone(),
            flatten: true,
        };
        let session = cdp.call(None, &attach).await?.session_id;
        let track = Tab::track(
            cdp.events(),
            Arc::downgrade(cdp),
            session.clone(),
            Arc::default(),
            Arc::default(),
        );
        let answering = LxTask::spawn_unlogged("hand dialogs", track);
        let mut hand = Self {
            target,
            session,
            answering,
            viewport: (0.0, 0.0),
            measured: Instant::now(),
            point: (0.0, 0.0),
            buttons: 0,
            keys: Vec::new(),
            picker: false,
            from: None,
        };
        match hand.prepare(cdp).await {
            Ok(()) => Ok(hand),
            Err(error) => {
                hand.let_go(cdp).await;
                Err(error)
            }
        }
    }

    /// Has the tab send its page's events, of which its dialogs are
    /// answered, and cancel its file choosers, which would open a window
    /// nobody sees; then measures it.
    async fn prepare(&mut self, cdp: &Cdp) -> Result<(), CdpError> {
        let on = Some(&self.session);
        cdp.call(on, &page::Enable {}).await?;
        let catch = page::SetInterceptFileChooserDialog { enabled: true };
        cdp.call(on, &catch).await?;
        self.measure(cdp).await;
        Ok(())
    }

    /// Follows what a person's click did: a tab it opened is the session's, and
    /// the tab, once it closed, isn't.
    fn notice(&self, live: &Live, session: Option<Session>, event: &RawEvent) {
        if let Some(created) = event.parse::<target::TargetCreated>(None) {
            let info = created.target_info;
            let ours = info.opener_id.as_ref() == Some(&self.target);
            if info.kind == "page" && ours {
                live.opened(session, info.target_id, self.target.clone());
            }
        } else if let Some(gone) = event.parse::<target::TargetDestroyed>(None)
            && gone.target_id == self.target
        {
            live.closed(session, &self.target);
        }
    }

    /// Sends `order`'s events in turn, after releasing what another viewer
    /// held.
    async fn send(&mut self, cdp: &Cdp, order: Order) {
        if self.from.is_some_and(|from| from != order.from) {
            self.release(cdp).await;
        }
        self.from = Some(order.from);
        if self.measured.elapsed() >= Self::MEASURED {
            self.measure(cdp).await;
        }
        for event in order.events {
            self.dispatch(cdp, event).await;
        }
    }

    async fn dispatch(&mut self, cdp: &Cdp, event: Input) {
        match event {
            Input::Pointer {
                act,
                x,
                y,
                button,
                clicks,
            } => self.pointer(cdp, act, (x, y), button, clicks).await,
            Input::Wheel { x, y, dx, dy } => {
                self.point = self.within(x, y);
                let delta = |delta: i32| {
                    f64::from(delta.clamp(-Self::MAX_DELTA, Self::MAX_DELTA))
                };
                let delta = Some((delta(dx), delta(dy)));
                self.mouse(cdp, MouseEventKind::Wheel, "none", 0, delta)
                    .await;
            }
            Input::Key {
                act,
                key,
                code,
                ctrl,
                shift,
                alt,
                meta,
            } => {
                let modifiers = u32::from(alt)
                    | u32::from(ctrl) << 1
                    | u32::from(meta) << 2
                    | u32::from(shift) << 3;
                let typing = !(ctrl || meta);
                let Some(key) = Key::new(&key, &code, typing) else {
                    return;
                };
                if act == KeyAct::Down {
                    if self.picker && key.opens_picker(alt) {
                        return;
                    }
                    self.picker &= key.key != "Tab";
                }
                self.key(cdp, act, key, modifiers).await;
            }
            Input::Text { text } => {
                let chars = text.chars().count();
                if (1..=Input::MAX_TEXT_CHARS).contains(&chars) {
                    self.call(cdp, &InsertText { text }).await;
                }
            }
            Input::Unknown => (),
        }
    }

    /// Moves the pointer to `point`, or presses or releases `button` there.
    async fn pointer(
        &mut self,
        cdp: &Cdp,
        act: PointerAct,
        (x, y): (i32, i32),
        button: PointerButton,
        clicks: u8,
    ) {
        let (kind, button) = match (act, Self::button(button)) {
            (PointerAct::Move, _) => (MouseEventKind::Moved, None),
            (PointerAct::Down, Some(button)) => {
                if self.focus_picker(cdp, self.within(x, y)).await {
                    return;
                }
                self.buttons |= button.1;
                (MouseEventKind::Pressed, Some(button))
            }
            (PointerAct::Up, Some(button)) if self.buttons & button.1 != 0 => {
                self.buttons &= !button.1;
                (MouseEventKind::Released, Some(button))
            }
            _ => return,
        };
        self.point = self.within(x, y);
        let (name, clicks) = match button {
            Some((name, _)) => (name, u32::from(clicks.clamp(1, 3))),
            None => ("none", 0),
        };
        self.mouse(cdp, kind, name, clicks, None).await;
    }

    /// Presses or releases `key`, with the `modifiers` the device held.
    async fn key(&mut self, cdp: &Cdp, act: KeyAct, key: Key, modifiers: u32) {
        let held = self.keys.iter().position(|held| held.is(&key));
        let (kind, key) = match (act, held) {
            (KeyAct::Down, None) if self.keys.len() >= Self::MAX_KEYS => return,
            (KeyAct::Down, held) => {
                if held.is_none() {
                    self.keys.push(key.clone());
                }
                let kind = match key.text {
                    Some(_) => KeyEventKind::KeyDown,
                    None => KeyEventKind::RawKeyDown,
                };
                (kind, key)
            }
            (KeyAct::Up, Some(held)) =>
                (KeyEventKind::KeyUp, self.keys.remove(held)),
            _ => return,
        };
        self.key_event(cdp, kind, key, modifiers).await;
    }

    /// Focuses what is at `point` instead of pressing it, if a press would
    /// open a picker: a window of the browser's own, which no picture shows
    /// and which would wait there unseen. Answers whether it did. The keys
    /// then choose, as they do for `browser_choose`.
    async fn focus_picker(&mut self, cdp: &Cdp, point: (f64, f64)) -> bool {
        self.picker = false;
        let Some(metrics) = self.ask(cdp, &page::GetLayoutMetrics {}).await
        else {
            return false;
        };
        let at =
            dom::GetNodeForLocation::at(point, &metrics.css_visual_viewport);
        let Some(at) = self.ask(cdp, &at).await else {
            return false;
        };
        let node = at.backend_node_id;
        let describe = dom::DescribeNode {
            backend_node_id: node,
        };
        let described = self.ask(cdp, &describe).await;
        if !described.is_some_and(|it| Self::is_picker(&it.node)) {
            return false;
        }
        let focus = dom::Focus {
            backend_node_id: node,
        };
        self.call(cdp, &focus).await;
        self.picker = true;
        true
    }

    /// Whether `node` opens a picker as it is pressed: a `select` that shows
    /// one option, or an `input` of a date, a time or a color.
    fn is_picker(node: &dom::Node) -> bool {
        let attribute = |name: &str| {
            let mut pairs = node.attributes.chunks_exact(2);
            let found = pairs.find(|pair| pair[0] == name);
            found.map(|pair| pair[1].trim())
        };
        match node.node_name.as_str() {
            "SELECT" => {
                let size = attribute("size").and_then(|size| size.parse().ok());
                attribute("multiple").is_none()
                    && size.is_none_or(|size: u32| size <= 1)
            }
            "INPUT" => attribute("type").is_some_and(|kind| {
                Self::PICKERS
                    .iter()
                    .any(|picker| kind.eq_ignore_ascii_case(picker))
            }),
            _ => false,
        }
    }

    /// Releases the buttons and keys held.
    async fn release(&mut self, cdp: &Cdp) {
        let buttons = [PointerButton::Left, PointerButton::Middle];
        for (name, bit) in buttons.into_iter().filter_map(Self::button) {
            if self.buttons & bit != 0 {
                self.buttons &= !bit;
                self.mouse(cdp, MouseEventKind::Released, name, 1, None)
                    .await;
            }
        }
        while let Some(key) = self.keys.pop() {
            let modifiers = self.modifiers();
            self.key_event(cdp, KeyEventKind::KeyUp, key, modifiers)
                .await;
        }
    }

    /// Releases what is held, and ends the hand's session.
    async fn let_go(mut self, cdp: &Cdp) {
        self.release(cdp).await;
        let detach = target::DetachFromTarget {
            session_id: self.session.clone(),
        };
        let _ = time::timeout(Self::INPUT, cdp.call(None, &detach)).await;
    }

    /// Measures the viewport.
    async fn measure(&mut self, cdp: &Cdp) {
        let on = Some(&self.session);
        if let Ok(metrics) = cdp.call(on, &page::GetLayoutMetrics {}).await {
            let viewport = metrics.css_layout_viewport;
            // `max` makes a NaN 0.
            let width = viewport.client_width.max(0.0);
            self.viewport = (width, viewport.client_height.max(0.0));
        }
        self.measured = Instant::now();
    }

    /// The name and bit of `button`, if a person may press it. The right
    /// is left out: its click opens the browser's own menu, outside the
    /// page, where nobody would see it.
    fn button(button: PointerButton) -> Option<(&'static str, u32)> {
        match button {
            PointerButton::Left => Some(("left", 1)),
            PointerButton::Middle => Some(("middle", 4)),
            PointerButton::Right | PointerButton::Unknown => None,
        }
    }

    /// `x`, `y`, within the viewport.
    fn within(&self, x: i32, y: i32) -> (f64, f64) {
        let (width, height) = self.viewport;
        (
            f64::from(x).clamp(0.0, width),
            f64::from(y).clamp(0.0, height),
        )
    }

    /// The modifier keys held, as [`DispatchKeyEvent::modifiers`] has
    /// them.
    fn modifiers(&self) -> u32 {
        let bit = |key: &Key| match &*key.key {
            "Alt" => 1,
            "Control" => 2,
            "Meta" => 4,
            "Shift" => 8,
            _ => 0,
        };
        self.keys.iter().map(bit).fold(0, |bits, bit| bits | bit)
    }

    async fn mouse(
        &self,
        cdp: &Cdp,
        kind: MouseEventKind,
        button: &'static str,
        click_count: u32,
        delta: Option<(f64, f64)>,
    ) {
        let event = DispatchMouseEvent {
            kind,
            x: self.point.0,
            y: self.point.1,
            button,
            buttons: self.buttons,
            click_count,
            modifiers: self.modifiers(),
            delta_x: delta.map(|(x, _)| x),
            delta_y: delta.map(|(_, y)| y),
        };
        self.call(cdp, &event).await;
    }

    async fn key_event(
        &self,
        cdp: &Cdp,
        kind: KeyEventKind,
        key: Key,
        modifiers: u32,
    ) {
        let text = match kind {
            KeyEventKind::KeyUp => None,
            _ => key.text,
        };
        let event = DispatchKeyEvent {
            kind,
            key: key.key,
            code: key.code,
            windows_virtual_key_code: key.number,
            text,
            modifiers,
            commands: &[],
        };
        self.call(cdp, &event).await;
    }

    /// Sends `command` to the tab, and waits [`Self::INPUT`] at most for its
    /// answer.
    async fn call<C: Command>(&self, cdp: &Cdp, command: &C) {
        let _ = self.ask(cdp, command).await;
    }

    /// As [`Self::call`], with the answer, if one came.
    async fn ask<C: Command>(
        &self,
        cdp: &Cdp,
        command: &C,
    ) -> Option<C::Returns> {
        let call = cdp.call(Some(&self.session), command);
        time::timeout(Self::INPUT, call).await.ok()?.ok()
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        self.answering.abort();
    }
}

impl Key {
    /// The keys named by a word that a person may press, each with its key
    /// code and what it types.
    const NAMED: &[(&str, u32, Option<&str>)] = &[
        ("Enter", 13, Some("\r")),
        ("Tab", 9, None),
        ("Backspace", 8, None),
        ("Delete", 46, None),
        ("Escape", 27, None),
        ("Insert", 45, None),
        ("Home", 36, None),
        ("End", 35, None),
        ("PageUp", 33, None),
        ("PageDown", 34, None),
        ("ArrowLeft", 37, None),
        ("ArrowUp", 38, None),
        ("ArrowRight", 39, None),
        ("ArrowDown", 40, None),
        ("Shift", 16, None),
        ("Control", 17, None),
        ("Alt", 18, None),
        ("Meta", 91, None),
        ("CapsLock", 20, None),
        ("F1", 112, None),
        ("F2", 113, None),
        ("F3", 114, None),
        ("F4", 115, None),
        ("F5", 116, None),
        ("F6", 117, None),
        ("F7", 118, None),
        ("F8", 119, None),
        ("F9", 120, None),
        ("F10", 121, None),
        ("F11", 122, None),
        ("F12", 123, None),
    ];
    /// The codes kept, but for those of letters, digits and [`Self::NAMED`]
    /// keys, each with its key's key code.
    const CODES: &[(&str, u32)] = &[
        ("Space", 32),
        ("Minus", 189),
        ("Equal", 187),
        ("BracketLeft", 219),
        ("BracketRight", 221),
        ("Backslash", 220),
        ("Semicolon", 186),
        ("Quote", 222),
        ("Backquote", 192),
        ("Comma", 188),
        ("Period", 190),
        ("Slash", 191),
        ("IntlBackslash", 226),
        ("NumpadMultiply", 106),
        ("NumpadAdd", 107),
        ("NumpadSubtract", 109),
        ("NumpadDecimal", 110),
        ("NumpadDivide", 111),
        ("NumpadEnter", 13),
        ("ShiftLeft", 16),
        ("ShiftRight", 16),
        ("ControlLeft", 17),
        ("ControlRight", 17),
        ("AltLeft", 18),
        ("AltRight", 18),
        ("MetaLeft", 91),
        ("MetaRight", 92),
    ];

    /// The key a device names by `key` and `code`, as a browser's keyboard
    /// event does, if the table takes it: a named key, or one that is a
    /// character, which types it if `typing`. A code the table doesn't know
    /// is left out.
    fn new(key: &str, code: &str, typing: bool) -> Option<Self> {
        let code_number = Self::code_number(code);
        let code = match code_number {
            Some(_) => Cow::Owned(code.to_owned()),
            None => Cow::Borrowed(""),
        };
        let named = Self::NAMED.iter().find(|(name, ..)| *name == key);
        if let Some((name, number, text)) = named {
            return Some(Self {
                key: Cow::Borrowed(name),
                code,
                number: *number,
                text: text.map(Cow::Borrowed),
            });
        }

        let mut chars = key.chars();
        let (Some(char), None) = (chars.next(), chars.next()) else {
            return None;
        };
        if char.is_control() {
            return None;
        }
        let number = code_number.or_else(|| Self::char_number(char));
        Some(Self {
            key: Cow::Owned(key.to_owned()),
            code,
            number: number.unwrap_or(0),
            text: typing.then(|| Cow::Owned(key.to_owned())),
        })
    }

    /// Whether it opens a focused picker as it goes down, with Alt held if
    /// `alt`.
    fn opens_picker(&self, alt: bool) -> bool {
        match &*self.key {
            " " | "Enter" | "F4" => true,
            "ArrowDown" | "ArrowUp" => alt,
            _ => false,
        }
    }

    /// Whether it is the same key as `other`: at the same place, if known.
    fn is(&self, other: &Self) -> bool {
        match self.code.is_empty() {
            true => self.key == other.key,
            false => self.code == other.code,
        }
    }

    /// The key code of the key at `code`, if the table knows it.
    fn code_number(code: &str) -> Option<u32> {
        let after = |prefix: &str| {
            let mut rest = code.strip_prefix(prefix)?.chars();
            let (Some(char), None) = (rest.next(), rest.next()) else {
                return None;
            };
            Some(char)
        };
        if let Some(letter) = after("Key").filter(char::is_ascii_uppercase) {
            return Some(u32::from(letter));
        }
        if let Some(digit) = after("Digit").filter(char::is_ascii_digit) {
            return Some(u32::from(digit));
        }
        if let Some(digit) = after("Numpad").filter(char::is_ascii_digit) {
            // `Numpad0` is 96.
            return Some(u32::from(digit) - u32::from('0') + 96);
        }
        let named = Self::NAMED.iter().map(|(name, number, _)| (name, number));
        let codes = Self::CODES.iter().map(|(name, number)| (name, number));
        let mut known = named.chain(codes);
        known
            .find(|(name, _)| **name == code)
            .map(|(_, number)| *number)
    }

    /// The key code of a key that types `char`, as on a US keyboard.
    fn char_number(char: char) -> Option<u32> {
        match char {
            'a'..='z' | 'A'..='Z' | '0'..='9' | ' ' =>
                Some(u32::from(char.to_ascii_uppercase())),
            _ => None,
        }
    }
}
