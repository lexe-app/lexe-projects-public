//! The live view of a session's tab: pictures of its page, for the devices
//! that ask for them, and a person's input to it.
//!
//! A browser call holds the driver's lock for its whole length, its waits
//! for a page included, so the view takes the lock only to start the
//! browser. The calls publish the browser's connection and the tab each session
//! uses ([`Live::publish`]), and the view drives a tab in sessions of its
//! own on that connection, beside the calls.
//!
//! - A device asks for each picture ([`Driver::frame`]), and for the next only
//!   once it has the last, so nothing queues up for a slow one. A tab's
//!   [`Stream`] runs while devices ask: the browser's screencast, which sends a
//!   picture as the page paints, paced to [`Live::GAP`]. An ask for a session
//!   with no tab yet waits while a call of the session's is under way
//!   ([`Calling`]), which may give it one.
//! - A person takes control of a tab by their device's word, and gives it back
//!   ([`Driver::control`]); it lapses [`Live::LAPSE`] after its take or their
//!   last input. Their input goes to the tab in order ([`Hand`]), and what they
//!   held is released as control ends.
//! - While a person holds control of a session's tab, the session's calls wait
//!   ([`Live::until_free`]), and after their input the tab's references are
//!   stale.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, hash_map::Entry},
    future,
    io::Cursor,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader};
use lexe_bot_core::{
    browser::WAITING,
    session::{
        BrowserControlOutcome, BrowserControlState, BrowserFrameOutcome,
        BrowserInput, BrowserViewState, KeyAct, PointerAct, PointerButton,
    },
};
use lexe_tokio::task::LxTask;
use tokio::{
    sync::{Notify, OwnedMutexGuard, mpsc, oneshot, watch},
    time::{self, Instant},
};
use url::Url;

use super::{Driver, Session, State, Tab};
use crate::{
    browser::{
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
    },
    hub::ClientId,
};

#[cfg(test)]
mod test;

/// What the live view shares with the driver's calls, under a lock held for
/// moments.
#[derive(Default)]
pub(super) struct Live {
    state: Mutex<LiveState>,
    /// Wakes those that wait for a publish, or for control of a tab to end.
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
    asks: HashMap<(ClientId, Option<Session>), Ask>,
    /// When each device was last answered a picture.
    shown: HashMap<ClientId, Instant>,
    controls: HashMap<Option<Session>, Control>,
    allowances: HashMap<ClientId, Allowance>,
    /// How many calls of each session wait for control of its tab to end.
    waiting: HashMap<Option<Session>, usize>,
    /// How many calls of each session are under way, running or waiting their
    /// turn.
    calling: HashMap<Option<Session>, usize>,
    /// The sessions whose tab a person's input reached since a call last
    /// used it.
    touched: HashSet<Option<Session>>,
    /// The last number given to a picture, as its `seq`, or to a view, an
    /// ask or a control, which tells it from those before.
    last: u64,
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
    key: (ClientId, Option<Session>),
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

/// A person's control of a tab.
struct Control {
    id: u64,
    /// The device that holds it, and where its input goes; `None` once it
    /// ended, while what was held is released.
    holder: Option<(ClientId, mpsc::Sender<Order>)>,
    /// When it was last taken or used, from which it lapses.
    used: Instant,
}

/// A device's input to a tab.
struct Order {
    from: ClientId,
    events: Vec<BrowserInput>,
}

/// A device's allowance of input events, which refills at
/// [`Live::INPUT_RATE`] a second, up to as many.
struct Allowance {
    left: f64,
    at: Instant,
}

/// A call that waits for control of its session's tab to end, counted in
/// while it lasts.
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
    /// The device whose input was last sent.
    from: Option<ClientId>,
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
    /// A picture of the page in the tab of `root`'s session, newer than
    /// `after`, at most `max_width` wide, for `client`, as
    /// [`ToHome::BrowserFrame`] asks; `root` is `None` for a session that
    /// doesn't exist. A session's first ask starts its stream, and starts the
    /// browser as a call does if it isn't open.
    ///
    /// [`ToHome::BrowserFrame`]: lexe_bot_core::session::ToHome::BrowserFrame
    pub async fn frame(
        self: &Arc<Self>,
        computer: Arc<dyn Machine>,
        client: ClientId,
        root: Option<Session>,
        after: Option<u64>,
        max_width: u32,
    ) -> BrowserFrameOutcome {
        let closed = |why: &str| BrowserFrameOutcome::Closed {
            why: why.to_owned(),
        };
        let Some(root) = root else {
            return closed(Live::NO_PAGE);
        };
        let session = Some(root);
        let width = BrowserFrameOutcome::clamp_width(max_width);
        let deadline = Instant::now() + Live::WAIT;
        let Some(mut asking) = self.live.ask(client, session, width) else {
            return closed(Live::TOO_MANY);
        };
        // An `after` past the last number given is of a home before this
        // one, and would hold back every picture.
        let after = after.filter(|after| *after <= self.live.last());
        let picture =
            self.picture(&computer, client, session, after, width, deadline);
        let pictured = tokio::select! {
            pictured = picture => pictured,
            _ = &mut asking.replaced => Err(Unseen::Late),
        };
        drop(asking);

        let picture = match pictured {
            Ok(picture) => Some(picture),
            Err(Unseen::Late | Unseen::NotOpen | Unseen::NoTabYet) => None,
            Err(Unseen::Closed(why)) => return closed(why),
        };
        let view = self.view_state(client, session).await;
        match picture {
            Some(picture) => BrowserFrameOutcome::Frame {
                seq: picture.seq,
                data: picture.jpeg.clone(),
                width: picture.viewport.0,
                height: picture.viewport.1,
                view,
            },
            None => BrowserFrameOutcome::Same { view },
        }
    }

    /// Gives `client` control of the tab of `root`'s session, from any device
    /// that held it, or takes it back, as [`ToHome::BrowserControl`] asks;
    /// `root` is `None` for a session that doesn't exist.
    ///
    /// [`ToHome::BrowserControl`]:
    ///     lexe_bot_core::session::ToHome::BrowserControl
    pub fn control(
        &self,
        client: ClientId,
        root: Option<Session>,
        take: bool,
    ) -> BrowserControlOutcome {
        let refused = |why: &str| BrowserControlOutcome::Refused {
            why: why.to_owned(),
        };
        let Some(root) = root else {
            return refused(Live::NO_PAGE);
        };
        if !take {
            self.live.give_back(client, Some(root));
            return BrowserControlOutcome::Done;
        }
        match self.live.take(client, Some(root)) {
            Ok(()) => BrowserControlOutcome::Done,
            Err(why) => refused(why),
        }
    }

    /// Sends `events` to the tab of `root`'s session, if `client` holds its
    /// control, as many as it is allowed.
    pub fn input(
        &self,
        client: ClientId,
        root: Session,
        events: Vec<BrowserInput>,
    ) {
        self.live.input(client, Some(root), events);
    }

    /// Forgets `client`, which has gone: its asks, and its control.
    pub fn client_gone(&self, client: ClientId) {
        self.live.client_gone(client);
    }

    /// The newest picture of `session`'s tab after `after`, at most `width`
    /// wide, once `client` may have another, by `deadline`.
    async fn picture(
        self: &Arc<Self>,
        computer: &Arc<dyn Machine>,
        client: ClientId,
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
                    match self.live.may_show(client) {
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

    /// What `client` is shown of `session`'s tab besides its picture.
    async fn view_state(
        &self,
        client: ClientId,
        session: Option<Session>,
    ) -> BrowserViewState {
        let (tab, control, waiting) = self.live.seen(client, session);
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
        let host = url.as_ref().and_then(Url::host_str);
        BrowserViewState::new(host, &title, control, waiting)
    }
}

impl Live {
    /// The longest an ask waits for a newer picture.
    const WAIT: Duration = Duration::from_secs(BrowserFrameOutcome::WAIT_SECS);
    /// The least time between two pictures to a device, and between two the
    /// browser sends a stream: 5 a second.
    const GAP: Duration = Duration::from_millis(200);
    /// How long a stream runs on after the last ask.
    const LINGER: Duration = Duration::from_secs(3);
    /// How long control lasts after its take or its last input.
    const LAPSE: Duration = Duration::from_secs(2 * 60);
    /// The most sessions a device asks for pictures of at once.
    const MAX_ASKS: usize = 8;
    /// The most streams an ask follows, as each ends.
    const MAX_FOLLOWED: usize = 3;
    /// The most input events a device sends a second.
    const INPUT_RATE: u32 = 300;
    /// The most inputs of a device's that wait to be sent to a tab.
    const QUEUE: usize = 64;
    /// How long a page's address and title are waited for.
    const INFO_WAIT: Duration = Duration::from_secs(2);
    /// What a person is told.
    const NO_PAGE: &str = "This chat has no page in the browser yet.";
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

    /// When a device last used the view, which keeps the browser open.
    pub(super) fn used(&self) -> Option<Instant> {
        self.lock().used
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

    /// Waits while a person holds control of `session`'s tab, telling `say`
    /// so.
    pub(super) async fn until_free(
        &self,
        session: Option<Session>,
        say: &mut (dyn FnMut(&str) + Send),
    ) {
        let held = |state: &LiveState| {
            state.controls.contains_key(&session).then_some(session)
        };
        self.wait_while(held, say).await;
    }

    /// Waits while a person holds control of `target`'s tab, as any session's,
    /// telling `say` so.
    pub(super) async fn until_tab_free(
        &self,
        target: &TargetId,
        say: &mut (dyn FnMut(&str) + Send),
    ) {
        self.wait_while(|state| state.holder(target), say).await;
    }

    /// Takes `target`'s tab from every session but `session`, whose call is to
    /// switch to it or close it, unless a person holds its control as
    /// another session's: then `false`.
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

    /// Whether a person holds control of `target`'s tab.
    pub(super) fn is_held(&self, target: &TargetId) -> bool {
        self.lock().holder(target).is_some()
    }

    /// Whether no person holds control of `session`'s tab.
    pub(super) fn is_free(&self, session: Option<Session>) -> bool {
        !self.lock().controls.contains_key(&session)
    }

    pub(super) fn is_poisoned(&self) -> bool {
        self.state.is_poisoned()
    }

    fn lock(&self) -> MutexGuard<'_, LiveState> {
        self.state.lock().unwrap()
    }

    /// Waits while `held` names the session as whose tab a person holds
    /// control of the tab a call is for, telling `say` so once, and
    /// counting the call in as waiting for that session's person.
    async fn wait_while(
        &self,
        held: impl Fn(&LiveState) -> Option<Option<Session>>,
        say: &mut (dyn FnMut(&str) + Send),
    ) {
        let mut waiting = None;
        loop {
            let mut ended = pin!(self.changed.notified());
            ended.as_mut().enable();
            let holder = held(&self.lock());
            let Some(holder) = holder else {
                return;
            };
            if waiting.is_none() {
                say(&format!("{WAITING}\n"));
                waiting = Some(Waiting::new(self, holder));
            }
            ended.await;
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

    /// `client`'s ask for a picture of `session`'s tab at most `width` wide,
    /// which replaces its last for the session; `None` if it asks for too many
    /// sessions.
    fn ask(
        &self,
        client: ClientId,
        session: Option<Session>,
        width: u32,
    ) -> Option<Asking<'_>> {
        let mut state = self.lock();
        let key = (client, session);
        let asking = state.asks.keys().filter(|(asker, _)| *asker == client);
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
                false => Unseen::Closed(Self::NO_PAGE),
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

    /// Counts a picture to `client` in, unless the last was under
    /// [`Self::GAP`] ago: then when the next may go.
    fn may_show(&self, client: ClientId) -> Result<(), Instant> {
        let mut state = self.lock();
        let now = Instant::now();
        if let Some(shown) = state.shown.get(&client)
            && *shown + Self::GAP > now
        {
            return Err(*shown + Self::GAP);
        }
        state.shown.insert(client, now);
        Ok(())
    }

    /// What `client` is shown of `session`'s tab but its page: the tab, of
    /// which the page's address and title are read, who holds its control,
    /// and whether a call waits.
    fn seen(
        &self,
        client: ClientId,
        session: Option<Session>,
    ) -> (Option<(Arc<Cdp>, TargetId)>, BrowserControlState, bool) {
        let state = self.lock();
        let tab = state.cdp().zip(state.tabs.get(&session).cloned());
        let control = state.controls.get(&session);
        let control = match control.and_then(|control| control.holder.as_ref())
        {
            Some((holder, _)) if *holder == client => BrowserControlState::Mine,
            Some(_) => BrowserControlState::Other,
            None => BrowserControlState::None,
        };
        (tab, control, state.waiting.contains_key(&session))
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

    /// Gives `client` control of `session`'s tab, from any device that held
    /// it.
    fn take(
        self: &Arc<Self>,
        client: ClientId,
        session: Option<Session>,
    ) -> Result<(), &'static str> {
        let mut guard = self.lock();
        let state = &mut *guard;
        let cdp = state.cdp().filter(|_| state.tabs.contains_key(&session));
        let cdp = cdp.ok_or(Self::NO_PAGE)?;
        let now = Instant::now();
        state.used = Some(now);
        if let Some(control) = state.controls.get_mut(&session)
            && let Some((holder, orders)) = &mut control.holder
        {
            if *holder != client {
                *holder = client;
                // Its first input releases what the device before held.
                let moved = Order {
                    from: client,
                    events: Vec::new(),
                };
                let _ = orders.try_send(moved);
            }
            control.used = now;
            return Ok(());
        }
        let id = state.next();
        let (orders, taken) = mpsc::channel(Self::QUEUE);
        let control = Control {
            id,
            holder: Some((client, orders)),
            used: now,
        };
        state.controls.insert(session, control);
        let hand = Hand::run(self.clone(), cdp, session, id, taken);
        LxTask::spawn_unlogged("hand", hand).detach();
        Ok(())
    }

    /// Ends `client`'s control of `session`'s tab, if it holds it.
    fn give_back(&self, client: ClientId, session: Option<Session>) {
        let mut state = self.lock();
        if let Some(control) = state.controls.get_mut(&session) {
            control.end_for(client);
        }
    }

    /// When control `id` of `session`'s tab lapses, until it ends.
    fn lapses_at(&self, session: Option<Session>, id: u64) -> Option<Instant> {
        let state = self.lock();
        let control = state.controls.get(&session);
        let control = control.filter(|control| control.id == id)?;
        control.holder.as_ref()?;
        Some(control.used + Self::LAPSE)
    }

    /// Ends control `id` of `session`'s tab, if it has lapsed.
    fn lapse(&self, session: Option<Session>, id: u64) {
        let mut state = self.lock();
        if let Some(control) = state.controls.get_mut(&session)
            && control.id == id
            && control.used + Self::LAPSE <= Instant::now()
        {
            control.holder = None;
        }
    }

    /// Forgets control `id` of `session`'s tab, which ended once what was held
    /// was released, and wakes the calls that waited.
    fn ended(&self, session: Option<Session>, id: u64) {
        let mut state = self.lock();
        if state
            .controls
            .get(&session)
            .is_some_and(|control| control.id == id)
        {
            state.controls.remove(&session);
        }
        drop(state);
        self.changed.notify_waiters();
    }

    /// Queues `events` for `session`'s tab, as many as `client` is allowed, if
    /// it holds its control.
    fn input(
        &self,
        client: ClientId,
        session: Option<Session>,
        mut events: Vec<BrowserInput>,
    ) {
        let mut guard = self.lock();
        let state = &mut *guard;
        let Some(control) = state.controls.get_mut(&session) else {
            return;
        };
        let Some((holder, orders)) = &control.holder else {
            return;
        };
        if *holder != client {
            return;
        }
        let now = Instant::now();
        let allowance = state.allowances.entry(client);
        let allowance = allowance.or_insert_with(|| Allowance::full(now));
        let wanted = events.len().min(BrowserInput::MAX_EVENTS);
        events.truncate(allowance.take(wanted, now));
        let order = Order {
            from: client,
            events,
        };
        if order.events.is_empty() || orders.try_send(order).is_err() {
            return;
        }
        control.used = now;
        state.used = Some(now);
        state.touched.insert(session);
    }

    /// Forgets `client`, which has gone: its asks, and its control.
    fn client_gone(&self, client: ClientId) {
        let mut state = self.lock();
        state.asks.retain(|(asker, _), _| *asker != client);
        state.shown.remove(&client);
        state.allowances.remove(&client);
        for control in state.controls.values_mut() {
            control.end_for(client);
        }
    }
}

impl LiveState {
    /// The browser's connection, while it is open.
    fn cdp(&self) -> Option<Arc<Cdp>> {
        self.cdp.upgrade().filter(|cdp| !cdp.is_closed())
    }

    /// A number not given before.
    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// The session as whose tab a person holds control of `target`'s.
    fn holder(&self, target: &TargetId) -> Option<Option<Session>> {
        let mut held = self.controls.keys().copied();
        held.find(|session| self.tabs.get(session) == Some(target))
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

impl Control {
    /// Ends it if `client` holds it; its input already sent goes on first.
    fn end_for(&mut self, client: ClientId) {
        let holds = self.holder.as_ref();
        if holds.is_some_and(|(holder, _)| *holder == client) {
            self.holder = None;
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
        if jpeg.len() > BrowserFrameOutcome::MAX_FRAME_LEN {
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

    /// Sends `orders`, the input to `session`'s tab, as control `id`, until it
    /// ends, following the tab as a person's click opens another or it
    /// closes; then releases what is held.
    async fn run(
        live: Arc<Live>,
        cdp: Arc<Cdp>,
        session: Option<Session>,
        id: u64,
        mut orders: mpsc::Receiver<Order>,
    ) {
        let mut events = cdp.events();
        let mut slot = None;
        loop {
            let tab = live.tab(session);
            let Some(hand) = Self::follow(&mut slot, &cdp, tab).await else {
                break;
            };
            let lapse = live.lapses_at(session, id);
            let lapsed = async {
                match lapse {
                    Some(lapse) => time::sleep_until(lapse).await,
                    None => future::pending().await,
                }
            };
            tokio::select! {
                order = orders.recv() => match order {
                    Some(order) => hand.send(&cdp, order).await,
                    None => break,
                },
                () = lapsed => live.lapse(session, id),
                event = events.next() => match event {
                    Some(event) => hand.notice(&live, session, &event),
                    None => break,
                },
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

    /// Sends `order`'s events in turn, after releasing what another device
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

    async fn dispatch(&mut self, cdp: &Cdp, event: BrowserInput) {
        match event {
            BrowserInput::Pointer {
                act,
                x,
                y,
                button,
                clicks,
            } => self.pointer(cdp, act, (x, y), button, clicks).await,
            BrowserInput::Wheel { x, y, dx, dy } => {
                self.point = self.within(x, y);
                let delta = |delta: i32| {
                    f64::from(delta.clamp(-Self::MAX_DELTA, Self::MAX_DELTA))
                };
                let delta = Some((delta(dx), delta(dy)));
                self.mouse(cdp, MouseEventKind::Wheel, "none", 0, delta)
                    .await;
            }
            BrowserInput::Key {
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
            BrowserInput::Text { text } => {
                let chars = text.chars().count();
                if (1..=BrowserInput::MAX_TEXT_CHARS).contains(&chars) {
                    self.call(cdp, &InsertText { text }).await;
                }
            }
            BrowserInput::Unknown => (),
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
