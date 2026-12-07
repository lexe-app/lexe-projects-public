//! The live view of a chat's tab: pictures of its page, for the devices
//! that ask for them.
//!
//! A browser call holds the driver's lock for its whole length, its waits
//! for a page included, so the view takes the lock only to start the
//! browser. The calls publish the browser's connection and the tab each chat
//! uses ([`Live::publish`]), and the view drives a tab in sessions of its
//! own on that connection, beside the calls.
//!
//! A device asks for each picture ([`Driver::frame`]), and for the next only
//! once it has the last, so nothing queues up for a slow one. A tab's
//! [`Stream`] runs while devices ask: the browser's screencast, which sends a
//! picture as the page paints, paced to [`Live::GAP`].

use std::{
    collections::HashMap,
    io::Cursor,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader};
use lexe_bot_agent::computer::Computer;
use lexe_bot_core::{
    ids::NodeId,
    session::{BrowserControlState, BrowserFrameOutcome, BrowserViewState},
};
use reqwest::Url;
use tokio::{
    sync::{Notify, OwnedMutexGuard, oneshot, watch},
    time::{self, Instant},
};

use super::{Chat, Driver, State};
use crate::{
    browser::cdp::{
        Cdp, SessionId, page,
        target::{self, TargetId},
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
    /// Wakes those that wait for a publish.
    changed: Notify,
}

#[derive(Default)]
struct LiveState {
    /// The browser's connection, as the calls last published it.
    cdp: Weak<Cdp>,
    /// The tab each chat uses, as the calls last published it.
    tabs: HashMap<Chat, TargetId>,
    /// When a device last asked for a picture, which keeps the browser from
    /// its idle close.
    used: Option<Instant>,
    views: HashMap<Chat, View>,
    asks: HashMap<(ClientId, Chat), Ask>,
    /// When each device was last answered a picture.
    shown: HashMap<ClientId, Instant>,
    /// The last number given to a picture, as its `seq`, or to a view or an
    /// ask, which tells it from those before.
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
    key: (ClientId, Chat),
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

/// Why an ask is answered without a picture.
enum Unseen {
    /// None came in time: `same`.
    Late,
    /// No call published a browser that is open.
    NotOpen,
    /// None can come, as the words say: `closed`.
    Closed(&'static str),
}

/// A tab's screencast, in a session of its own.
struct Stream {
    live: Arc<Live>,
    cdp: Arc<Cdp>,
    chat: Chat,
    id: u64,
    session: SessionId,
    /// The width of the pictures asked for.
    width: u32,
    /// How many steps the pictures' size is lowered, as [`Stream::size`]
    /// takes them.
    lowered: usize,
}

impl Driver {
    /// A picture of the page in the tab of `root`'s chat, newer than
    /// `after`, at most `max_width` wide, for `client`, as
    /// [`ToHome::BrowserFrame`] asks; `root` is `None` for a chat that
    /// doesn't exist. A chat's first ask starts its stream, and starts the
    /// browser as a call does if it isn't open.
    ///
    /// [`ToHome::BrowserFrame`]: lexe_bot_core::session::ToHome::BrowserFrame
    pub async fn frame(
        self: &Arc<Self>,
        computer: Arc<dyn Computer>,
        client: ClientId,
        root: Option<NodeId>,
        after: Option<u64>,
        max_width: u32,
    ) -> BrowserFrameOutcome {
        let closed = |why: &str| BrowserFrameOutcome::Closed {
            why: why.to_owned(),
        };
        let Some(root) = root else {
            return closed(Live::NO_PAGE);
        };
        let chat = Some(root);
        let width = BrowserFrameOutcome::clamp_width(max_width);
        let deadline = Instant::now() + Live::WAIT;
        let Some(mut asking) = self.live.ask(client, chat, width) else {
            return closed(Live::TOO_MANY);
        };
        // An `after` past the last number given is of a home before this
        // one, and would hold back every picture.
        let after = after.filter(|after| *after <= self.live.last());
        let picture =
            self.picture(&computer, client, chat, after, width, deadline);
        let pictured = tokio::select! {
            pictured = picture => pictured,
            _ = &mut asking.replaced => Err(Unseen::Late),
        };
        drop(asking);

        let picture = match pictured {
            Ok(picture) => Some(picture),
            Err(Unseen::Late | Unseen::NotOpen) => None,
            Err(Unseen::Closed(why)) => return closed(why),
        };
        let view = self.view_state(chat).await;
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

    /// Forgets `client`, which has gone: its asks.
    pub fn client_gone(&self, client: ClientId) {
        self.live.client_gone(client);
    }

    /// The newest picture of `chat`'s tab after `after`, at most `width`
    /// wide, once `client` may have another, by `deadline`.
    async fn picture(
        self: &Arc<Self>,
        computer: &Arc<dyn Computer>,
        client: ClientId,
        chat: Chat,
        after: Option<u64>,
        width: u32,
        deadline: Instant,
    ) -> Result<Arc<Picture>, Unseen> {
        // An ask follows a stream that ended, as for a new tab, to the next,
        // a few times at most.
        for _ in 0..Live::MAX_FOLLOWED {
            let viewed = self.viewed(computer, chat, width, deadline);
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

    /// `chat`'s stream of pictures, started if need be, with the browser,
    /// as a call does, if no call published it open, by `deadline`.
    async fn viewed(
        self: &Arc<Self>,
        computer: &Arc<dyn Computer>,
        chat: Chat,
        width: u32,
        deadline: Instant,
    ) -> Result<watch::Receiver<Option<Arc<Picture>>>, Unseen> {
        loop {
            let mut published = pin!(self.live.changed.notified());
            published.as_mut().enable();
            match self.live.view(chat, width) {
                Err(Unseen::NotOpen) => (),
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
            let reach = self.clone().reach(state, computer.clone(), chat);
            match time::timeout_at(deadline, tokio::spawn(reach)).await {
                Ok(Ok(Ok(()))) => (),
                Ok(Ok(Err(why))) => return Err(Unseen::Closed(why)),
                Ok(Err(_)) => return Err(Unseen::Closed(Live::NO_BROWSER)),
                Err(_) => return Err(Unseen::Late),
            }
        }
    }

    /// Starts the browser, if it isn't open, and takes `chat`'s tab, as a
    /// call does, with the driver's lock, `state`; the end publishes them.
    async fn reach(
        self: Arc<Self>,
        state: OwnedMutexGuard<State>,
        computer: Arc<dyn Computer>,
        chat: Chat,
    ) -> Result<(), &'static str> {
        let using = self.using_locked(state, &*computer, &mut |_| ()).await;
        let mut using = using.map_err(|_| Live::NO_BROWSER)?;
        let tab = using.open().chat_tab(chat).await;
        tab.map(drop).map_err(|_| Live::NO_BROWSER)
    }

    /// What a device is shown of `chat`'s tab besides its picture.
    async fn view_state(&self, chat: Chat) -> BrowserViewState {
        let info = match self.live.seen(chat) {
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
        let control = BrowserControlState::None;
        BrowserViewState::new(host, &title, control, false)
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
    /// The most chats a device asks for pictures of at once.
    const MAX_ASKS: usize = 8;
    /// The most streams an ask follows, as each ends.
    const MAX_FOLLOWED: usize = 3;
    /// How long a page's address and title are waited for.
    const INFO_WAIT: Duration = Duration::from_secs(2);
    /// What a person is told.
    const NO_PAGE: &str = "This chat has no page in the browser yet.";
    const UNAVAILABLE: &str = "The computer is unavailable.";
    const NO_BROWSER: &str = "The browser couldn't start on the computer.";
    const TOO_MANY: &str = "Too many views of the browser at once.";

    /// Publishes `cdp`, the browser's connection, and `in_use`, the tab each
    /// chat uses, as a call has them.
    pub(super) fn publish(
        &self,
        cdp: &Arc<Cdp>,
        in_use: &HashMap<Chat, TargetId>,
    ) {
        let mut state = self.lock();
        state.cdp = Arc::downgrade(cdp);
        state.tabs = in_use.clone();
        drop(state);
        self.changed.notify_waiters();
    }

    /// When a device last used the view, which keeps the browser open.
    pub(super) fn used(&self) -> Option<Instant> {
        self.lock().used
    }

    pub(super) fn is_poisoned(&self) -> bool {
        self.state.is_poisoned()
    }

    fn lock(&self) -> MutexGuard<'_, LiveState> {
        self.state.lock().unwrap()
    }

    /// The last number given.
    fn last(&self) -> u64 {
        self.lock().last
    }

    /// `client`'s ask for a picture of `chat`'s tab at most `width` wide,
    /// which replaces its last for the chat; `None` if it asks for too many
    /// chats.
    fn ask(
        &self,
        client: ClientId,
        chat: Chat,
        width: u32,
    ) -> Option<Asking<'_>> {
        let mut state = self.lock();
        let key = (client, chat);
        let asking = state.asks.keys().filter(|(asker, _)| *asker == client);
        let full = asking.count() >= Self::MAX_ASKS;
        if full && !state.asks.contains_key(&key) {
            return None;
        }
        let now = Instant::now();
        state.used = Some(now);
        if let Some(view) = state.views.get_mut(&chat) {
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

    /// `chat`'s stream of pictures, started if need be, to make pictures
    /// at most `width` wide.
    fn view(
        self: &Arc<Self>,
        chat: Chat,
        width: u32,
    ) -> Result<watch::Receiver<Option<Arc<Picture>>>, Unseen> {
        let mut state = self.lock();
        let target = state.tabs.get(&chat).cloned();
        // A view of another tab, as before a click opened this one, ends.
        let view = state.views.get(&chat);
        if let Some(view) =
            view.filter(|view| Some(&view.target) == target.as_ref())
        {
            return Ok(view.pictures.subscribe());
        }
        let cdp = state.cdp().ok_or(Unseen::NotOpen)?;
        let target = target.ok_or(Unseen::Closed(Self::NO_PAGE))?;
        let id = state.next();
        let (pictures, receiver) = watch::channel(None);
        let view = View {
            id,
            target: target.clone(),
            pictures,
            width,
            wanted: Instant::now(),
        };
        state.views.insert(chat, view);
        tokio::spawn(Stream::run(self.clone(), cdp, chat, id, target));
        Ok(receiver)
    }

    /// The width stream `id` of `chat`'s tab is to make its pictures, or
    /// `None` once it is to stop: its tab changed, or no device has asked
    /// for [`Self::LINGER`].
    fn keep(&self, chat: Chat, id: u64) -> Option<u32> {
        let mut guard = self.lock();
        let state = &mut *guard;
        let view = state.views.get_mut(&chat).filter(|view| view.id == id)?;
        if state.tabs.get(&chat) != Some(&view.target) {
            return None;
        }
        let asks = state.asks.iter().filter(|((_, asked), _)| *asked == chat);
        match asks.map(|(_, ask)| ask.width).min() {
            Some(width) => view.width = width,
            None if view.wanted.elapsed() >= Self::LINGER => return None,
            None => (),
        }
        Some(view.width)
    }

    /// Shows `picture` to those that watch stream `id` of `chat`'s tab.
    fn show(&self, chat: Chat, id: u64, mut picture: Picture) {
        let mut state = self.lock();
        picture.seq = state.next();
        let view = state.views.get(&chat).filter(|view| view.id == id);
        if let Some(view) = view {
            view.pictures.send_replace(Some(Arc::new(picture)));
        }
    }

    /// Forgets stream `id` of `chat`'s tab, which ended.
    fn unwatch(&self, chat: Chat, id: u64) {
        let mut state = self.lock();
        if state.views.get(&chat).is_some_and(|view| view.id == id) {
            state.views.remove(&chat);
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

    /// `chat`'s tab, of which the page's address and title are read.
    fn seen(&self, chat: Chat) -> Option<(Arc<Cdp>, TargetId)> {
        let state = self.lock();
        state.cdp().zip(state.tabs.get(&chat).cloned())
    }

    /// Forgets `target`, `chat`'s tab, which closed.
    fn closed(&self, chat: Chat, target: &TargetId) {
        let mut state = self.lock();
        if state.tabs.get(&chat) == Some(target) {
            state.tabs.remove(&chat);
        }
    }

    /// Forgets `client`, which has gone: its asks.
    fn client_gone(&self, client: ClientId) {
        let mut state = self.lock();
        state.asks.retain(|(asker, _), _| *asker != client);
        state.shown.remove(&client);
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

impl Stream {
    /// The pictures' qualities, best first, each tried in turn while
    /// pictures are too large, before their width is lowered.
    const QUALITIES: [u8; 4] = [70, 50, 30, 15];
    /// The least width a picture is lowered to.
    const MIN_WIDTH: u32 = 160;
    /// How often it checks that devices still ask.
    const TICK: Duration = Duration::from_secs(1);

    /// Streams `target`, `chat`'s tab, as view `id`, until it is to stop,
    /// in a session of its own.
    async fn run(
        live: Arc<Live>,
        cdp: Arc<Cdp>,
        chat: Chat,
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
                    chat,
                    id,
                    session: attached.session_id,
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
            live.closed(chat, &target);
        }
        live.unwatch(chat, id);
    }

    /// Streams until no device asks, or the tab changes or goes, and
    /// answers whether it went.
    async fn stream(&mut self, target: &TargetId) -> bool {
        let mut frames = self.cdp.frames(&self.session);
        let mut events = self.cdp.events();
        let Some(width) = self.live.keep(self.chat, self.id) else {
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
                    let on = Some(&self.session);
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
                _ = tick.tick() => match self.live.keep(self.chat, self.id) {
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
            self.live.show(self.chat, self.id, picture);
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
        let on = Some(&self.session);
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
        let on = Some(&self.session);
        let _ = self.cdp.call(on, &page::StopScreencast {}).await;
        let detach = target::DetachFromTarget {
            session_id: self.session.clone(),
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
