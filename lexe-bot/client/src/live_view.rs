//! The live view of a chat's tab in its cloud home's browser, which
//! [`Client::live_view`](crate::client::Client::live_view) opens: the
//! pictures a UI draws of it, and the person's input while they hold its
//! control.
//!
//! The view asks its home for each frame, naming the last it had, and asks
//! for the next only once it has the answer, as the session has no flow
//! control. It asks only while the home's session is open, so an ask whose
//! session ended goes again once the session opens. An ask unanswered for
//! [`ANSWER_WAIT`], as by a home too old to know it, closes the view.
//!
//! A frame reaches a UI only once it passed the check pictures pass: a JPEG
//! of at most [`BrowserFrameOutcome::MAX_FRAME_LEN`] bytes, of at most a
//! picture's pixels on a side. One that fails is passed over, and
//! [`MAX_FAILED`] in a row close the view.
//!
//! A home is not trusted, so the view holds control only by a take of its
//! own: a home that says this device holds it otherwise isn't believed.
//! The person's input goes in order, only while the view holds control: at
//! most [`BrowserInput::MAX_EVENTS`] events a message, and a message every
//! [`INPUT_EVERY`]. Moves in a row within a message go as their last, and
//! turns of the wheel as one; no other event is merged or dropped.
//!
//! An open view must not keep its computer awake for ever, so it pauses
//! once its chat has run nothing, and the person has done nothing in it,
//! for [`PAUSE_AFTER`]: it asks nothing more until [`LiveView::go_on`]. A
//! hidden view asks nothing either, but keeps control, so that a person
//! who looks up a password elsewhere comes back to it. The home ends
//! control by itself once their input stops for a while, and the view,
//! shown again, says who holds it as the home's next answer does.
//!
//! No frame or event outlives its use: none is kept, stored, logged or
//! shown in a `Debug` output.
//!
//! An incognito chat has no browser but its run's, which closes with the
//! run. So the run holds a `Watcher` of each view, which closes the view as
//! the run ends, however it ends, and the view then holds nothing of the
//! tab.

use std::{
    collections::{BTreeMap, VecDeque},
    fmt, iter,
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::Duration,
};

use futures_channel::oneshot;
use futures_util::future::{self, Either};
use lexe_bot_core::{
    ids::{ChatId, HomeId},
    session::{
        BrowserControlOutcome, BrowserControlState, BrowserFrameOutcome,
        BrowserInput, BrowserViewState, KeyAct, PointerAct, PointerButton,
        ToHome,
    },
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::{
    client::{Effect, Inner},
    picture::Kind,
    view::{ErrorKind, ErrorView, HomeState},
};

/// How long a home has to answer an ask or a change of control: more than
/// the [`BrowserFrameOutcome::WAIT_SECS`] an ask may wait for a newer
/// frame.
pub const ANSWER_WAIT: Duration = match cfg!(test) {
    true => Duration::from_millis(500),
    false => Duration::from_secs(25),
};

/// How long a view asks while its chat runs nothing and the person does
/// nothing in it, before it pauses.
pub const PAUSE_AFTER: Duration = match cfg!(test) {
    true => Duration::from_secs(1),
    false => Duration::from_secs(3 * 60),
};

/// The least time between two messages of the person's input.
pub const INPUT_EVERY: Duration = Duration::from_millis(50);

/// The most frames in a row that may fail the check before the view
/// closes.
pub const MAX_FAILED: u8 = 3;

/// How often a view whose home's session isn't open looks again.
const OPEN_EVERY: Duration = match cfg!(test) {
    true => Duration::from_millis(20),
    false => Duration::from_secs(1),
};

/// The most CSS pixels on a side of a page's viewport, which a UI maps the
/// person's points into.
const MAX_VIEWPORT: u32 = 16_384;

// --- Views --- //

/// What a live view shows next, tagged by its `kind`.
#[derive(Clone, Eq, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "ts", ts(tag = "kind", rename_all = "snake_case"))]
pub enum LiveViewEvent {
    /// A newer picture of the tab, checked: a JPEG of the page's viewport,
    /// which is `width` by `height` CSS pixels, the space a [`LiveInput`]'s
    /// points are in, whatever the picture's own size. On the web, a
    /// `Uint8Array`.
    Frame {
        #[cfg_attr(feature = "ts", ts(type = "Uint8Array<ArrayBuffer>"))]
        data: Vec<u8>,
        width: u32,
        height: u32,
        view: LiveViewState,
    },
    /// The tab changed, with no newer picture.
    State { view: LiveViewState },
    /// No view can be had, as `why` says, for the person: the view asks no
    /// more.
    Closed { why: String },
    /// The view asks no more until [`LiveView::go_on`].
    Paused,
}

/// The tab, as its view shows it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct LiveViewState {
    /// The page's host, never its whole address, as plain text; none for a
    /// page without one.
    pub host: Option<String>,
    /// The page's title, as plain text; empty for none.
    pub title: String,
    pub control: LiveControl,
    /// A browser call of the agent's waits for the person to give back
    /// control.
    pub waiting: bool,
}

/// Who holds a tab's control, as this device knows it.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum LiveControl {
    /// This device, whose input goes to the page.
    Mine,
    /// Another device of the account.
    Other,
    /// Nobody: a view only watches.
    None,
}

/// The person's input to a tab, tagged by its `kind`. A point is in the
/// page's viewport, in the CSS pixels of a frame's `width` and `height`.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveInput {
    /// The pointer moved to a point, or a button went down or up there.
    /// `clicks` counts a press's clicks in a row: 2 for a double click.
    Pointer {
        act: LivePointerAct,
        x: i32,
        y: i32,
        button: LiveButton,
        clicks: u8,
    },
    /// The wheel turned at a point, by `dx` and `dy` CSS pixels.
    Wheel { x: i32, y: i32, dx: i32, dy: i32 },
    /// A key went down or up. `key` and `code` as a browser's keyboard
    /// event names them, as `"a"` and `"KeyA"`.
    Key {
        act: LiveKeyAct,
        key: String,
        code: String,
        ctrl: bool,
        shift: bool,
        alt: bool,
        meta: bool,
    },
    /// Text to put where the caret is: a paste, or what a phone's keyboard
    /// or an input method made. A long one goes in pieces.
    Text { text: String },
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum LivePointerAct {
    Move,
    Down,
    Up,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum LiveButton {
    Left,
    Middle,
    Right,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum LiveKeyAct {
    Down,
    Up,
}

// --- The view --- //

/// An open live view, whose clones are the same view. It closes on
/// [`close`](Self::close), or once the last clone is dropped; either gives
/// back control if the view held it.
#[derive(Clone)]
pub struct LiveView(Arc<View>);

struct View {
    client: Arc<Inner>,
    home: HomeId,
    chat: ChatId,
    shared: Arc<Mutex<Shared>>,
}

/// An incognito chat's run's hold of a view of its browser: the view closes
/// as this drops.
///
/// It may drop under the client's lock. A view's calls never wait for the
/// client's lock while they hold the view's, so the drop may take the view's.
/// The home closes the browser by itself, so the drop sends it nothing.
pub(crate) struct Watcher(Weak<Mutex<Shared>>);

/// What a view's calls share.
struct Shared {
    /// The widest picture to ask for, in pixels.
    max_width: u32,
    /// The `seq` of the last frame, shown or passed over, which the next
    /// ask names.
    seq: Option<u64>,
    /// The request of the ask in flight, whose answer alone is taken.
    asking: Option<u64>,
    /// The tab as the home last showed it, with control as the view shows
    /// it.
    view: Option<LiveViewState>,
    /// Who holds control, as the view shows it.
    control: LiveControl,
    /// The view's take of control while it is in force.
    take: Option<Take>,
    /// The state last handed to the UI.
    told: Option<LiveViewState>,
    /// The frames in a row that failed the check.
    failed: u8,
    hidden: bool,
    paused: Paused,
    /// Why the view closed, once it has.
    closed: Option<String>,
    /// When the person last did something in the view, or the view last
    /// saw its chat run, by the platform's clock.
    active_at_ms: u64,
    /// The person's input not sent yet, in order.
    pending: VecDeque<BrowserInput>,
    /// When the last message of input went, by the platform's clock.
    sent_at_ms: Option<u64>,
    /// A task will send what is pending once it is due.
    flushing: bool,
    /// Wakes the `next` that waits.
    kick: Option<oneshot::Sender<()>>,
}

#[derive(Copy, Clone, Eq, PartialEq)]
enum Paused {
    No,
    /// Paused, and whether `next` has said so.
    Yes {
        told: bool,
    },
}

/// A take of control of the view's own, in force from its ask until it is
/// refused, given back or let go of.
#[derive(Copy, Clone)]
struct Take {
    request: u64,
    /// The home answered done, so an answer to an ask sent since has seen
    /// the take.
    done: bool,
}

/// What `next` does at a step of its loop.
enum Step {
    Tell(LiveViewEvent),
    /// Waits for a kick: the view is paused or hidden.
    Wait(oneshot::Receiver<()>),
    /// Waits for the home's session to open, or a kick.
    Offline(oneshot::Receiver<()>),
    /// Asks for a frame after `after`, at most `max_width` wide, until a
    /// kick or the pause `pause_in` from now.
    Ask {
        after: Option<u64>,
        max_width: u32,
        kick: oneshot::Receiver<()>,
        pause_in: Duration,
    },
}

impl LiveView {
    /// Whether tool `name` is the agent's browser's, whose tab a cloud
    /// home's live view shows.
    pub(crate) fn shows_tool(name: &str) -> bool {
        name.starts_with("browser_")
    }

    /// Opens a view of `chat`'s tab in its cloud home's browser, and wakes
    /// the home if it sleeps.
    pub(crate) fn open(
        client: &Arc<Inner>,
        chat: &str,
        max_width: u32,
    ) -> Result<Self, ErrorView> {
        // An incognito chat's run can't end between its check and its hold
        // of the view.
        let opened = client.update_unseen(|account| {
            let state = &mut account.state;
            let (chat, home) = state.browser_chat(chat)?;
            let view = View::new(client.clone(), home, chat, max_width);
            if let Some(chat) = state.incognito.chat_mut(&chat) {
                chat.watch(Watcher(Arc::downgrade(&view.shared)));
            }
            Ok::<_, ErrorView>(Self(Arc::new(view)))
        });
        let view = opened.ok_or_else(ErrorView::locked)??;
        view.0.wake();
        Ok(view)
    }

    /// What the view shows next: a newer frame, a change of the tab, or
    /// that it closed or paused. Waits until there is one. A UI calls it
    /// again as each comes, one call at a time.
    pub async fn next(&self) -> LiveViewEvent {
        let view = &*self.0;
        loop {
            let (after, max_width, kick, pause_in) = match view.step() {
                Step::Tell(event) => return event,
                Step::Wait(kick) => {
                    let _ = kick.await;
                    continue;
                }
                Step::Offline(kick) => {
                    let poll = view.client.platform.sleep(OPEN_EVERY);
                    future::select(kick, poll).await;
                    continue;
                }
                Step::Ask {
                    after,
                    max_width,
                    kick,
                    pause_in,
                } => (after, max_width, kick, pause_in),
            };

            let (answer, answered) = oneshot::channel();
            // Without an account, the next step says so.
            let Some(request) = view.request(Some(LiveAnswer::Frame(answer)))
            else {
                continue;
            };
            // Hidden or closed since the step, the view asks nothing.
            if !view.lock().ask(request) {
                view.forget(request);
                continue;
            }
            let chat = view.chat;
            view.send(ToHome::BrowserFrame {
                request,
                chat,
                after,
                max_width,
            });
            // A kick, or the pause's time, has the next step look again.
            let platform = &view.client.platform;
            let pause = platform.sleep(pause_in);
            let look_again = future::select(kick, pause);
            let deadline = platform.sleep(ANSWER_WAIT);
            let late = future::select(look_again, deadline);
            match future::select(answered, late).await {
                Either::Left((Ok(outcome), _)) =>
                    if let Some(event) = view.answered(request, outcome) {
                        return event;
                    },
                // Its session ended, or the view forgot it, as on hiding:
                // the next step looks again.
                Either::Left((Err(_), _)) => (),
                Either::Right((Either::Left(_), _)) => view.forget(request),
                Either::Right((Either::Right(_), _)) => {
                    view.forget(request);
                    return view.close_with(words::UNANSWERED);
                }
            }
        }
    }

    /// Takes the tab's control from whoever holds it, so the person's input
    /// goes to the page; or why the home refused.
    pub async fn take_control(&self) -> Result<(), ErrorView> {
        self.0.control(true).await
    }

    /// Gives back the tab's control.
    pub async fn give_back(&self) -> Result<(), ErrorView> {
        self.0.control(false).await
    }

    /// Hands the page the person's `events`, in order, if the view holds
    /// control; drops them otherwise.
    pub fn input(&self, events: Vec<LiveInput>) {
        let view = &self.0;
        let now = view.now();
        {
            let mut shared = view.lock();
            shared.active_at_ms = now;
            if !shared.takes_input() {
                return;
            }
            let events = events.into_iter().flat_map(LiveInput::into_wire);
            shared.pending.extend(events);
        }
        view.flush(now);
    }

    /// The UI is hidden, as a tab in the background or an app not in
    /// front, or shown again. A hidden view asks nothing, but keeps
    /// control; shown again, it wakes its home if it sleeps.
    pub fn set_hidden(&self, hidden: bool) {
        let view = &*self.0;
        let now = view.now();
        {
            let mut shared = view.lock();
            if shared.hidden == hidden {
                return;
            }
            shared.hidden = hidden;
            shared.active_at_ms = now;
        }
        match hidden {
            true => view.unask(),
            false => view.wake(),
        }
        view.kick();
    }

    /// Asks again, after a pause, and wakes the home if it sleeps.
    pub fn go_on(&self) {
        let view = &*self.0;
        let now = view.now();
        {
            let mut shared = view.lock();
            if shared.paused == Paused::No {
                return;
            }
            shared.paused = Paused::No;
            shared.active_at_ms = now;
        }
        view.wake();
        view.kick();
    }

    /// Asks for pictures at most `max_width` pixels wide from the next ask
    /// on, as [`BrowserFrameOutcome::clamp_width`] takes it.
    pub fn resize(&self, max_width: u32) {
        self.0.lock().max_width = BrowserFrameOutcome::clamp_width(max_width);
    }

    /// Closes the view: it asks no more, and gives back control if it held
    /// it. A `next` that waits says closed.
    pub fn close(&self) {
        self.0.close();
    }
}

impl View {
    fn new(
        client: Arc<Inner>,
        home: HomeId,
        chat: ChatId,
        max_width: u32,
    ) -> Self {
        let shared = Shared {
            max_width: BrowserFrameOutcome::clamp_width(max_width),
            seq: None,
            asking: None,
            view: None,
            control: LiveControl::None,
            take: None,
            told: None,
            failed: 0,
            hidden: false,
            paused: Paused::No,
            closed: None,
            active_at_ms: client.platform.now_ms(),
            pending: VecDeque::new(),
            sent_at_ms: None,
            flushing: false,
            kick: None,
        };
        Self {
            client,
            home,
            chat,
            shared: Arc::new(Mutex::new(shared)),
        }
    }

    fn now(&self) -> u64 {
        self.client.platform.now_ms()
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        helpers::lock(&self.shared)
    }

    /// What `next` does now: tells what changed, waits, or asks.
    fn step(&self) -> Step {
        let now = self.now();
        let found = self.client.read(|state| {
            let account = state.session.account()?;
            let online = matches!(
                account.state.home_states.get(&self.home),
                Some(HomeState::Online { .. })
            );
            Some((online, account.state.run_going(&self.chat)))
        });
        let mut shared = self.lock();
        if let Some(why) = &shared.closed {
            let why = why.clone();
            return Step::Tell(LiveViewEvent::Closed { why });
        }
        let Some((online, going)) = found else {
            drop(shared);
            return Step::Tell(self.close_with(&ErrorView::locked().message));
        };
        if going {
            shared.active_at_ms = now;
        }
        let pause_at = shared.active_at_ms + PAUSE_AFTER.as_millis() as u64;
        if shared.paused == Paused::No && pause_at <= now {
            shared.paused = Paused::Yes { told: false };
            if shared.let_go() {
                drop(shared);
                self.send_give_back();
                shared = self.lock();
            }
        }
        // A change, such as the control a pause let go of, is told first.
        if let Some(view) = &shared.view
            && shared.told.as_ref() != Some(view)
        {
            let view = view.clone();
            shared.told = Some(view.clone());
            return Step::Tell(LiveViewEvent::State { view });
        }
        match shared.paused {
            Paused::Yes { told: false } => {
                shared.paused = Paused::Yes { told: true };
                return Step::Tell(LiveViewEvent::Paused);
            }
            Paused::Yes { told: true } => return Step::Wait(shared.kick()),
            Paused::No => (),
        }
        if shared.hidden {
            return Step::Wait(shared.kick());
        }
        if !online {
            return Step::Offline(shared.kick());
        }
        Step::Ask {
            after: shared.seq,
            max_width: shared.max_width,
            kick: shared.kick(),
            pause_in: Duration::from_millis(pause_at.saturating_sub(now)),
        }
    }

    /// Takes the home's answer to ask `request`: the event it makes, if
    /// any.
    fn answered(
        &self,
        request: u64,
        outcome: BrowserFrameOutcome,
    ) -> Option<LiveViewEvent> {
        let mut shared = self.lock();
        // That of an ask forgotten since, as on hiding, is dropped.
        if shared.asking.take() != Some(request) {
            return None;
        }
        match outcome {
            BrowserFrameOutcome::Frame {
                seq,
                data,
                width,
                height,
                view,
            } => {
                shared.seq = Some(seq);
                if !helpers::shows(&data, width, height) {
                    shared.failed += 1;
                    if shared.failed < MAX_FAILED {
                        return None;
                    }
                    drop(shared);
                    return Some(self.close_with(words::UNSHOWN));
                }
                shared.failed = 0;
                let view = shared.took(view);
                shared.told = Some(view.clone());
                Some(LiveViewEvent::Frame {
                    data,
                    width,
                    height,
                    view,
                })
            }
            // The next step tells it if it changed.
            BrowserFrameOutcome::Same { view } => {
                shared.took(view);
                None
            }
            BrowserFrameOutcome::Closed { why } => {
                drop(shared);
                Some(self.close_with(&why))
            }
            BrowserFrameOutcome::Unknown => {
                drop(shared);
                Some(self.close_with(words::UNKNOWN))
            }
        }
    }

    /// Takes or gives back control, as `take` says.
    async fn control(&self, take: bool) -> Result<(), ErrorView> {
        let now = self.now();
        {
            let mut shared = self.lock();
            if let Some(why) = &shared.closed {
                return Err(helpers::other(why));
            }
            shared.active_at_ms = now;
        }
        let online = self.client.read(|state| {
            let account = state.session.account()?;
            let shown = account.state.home_states.get(&self.home);
            Some(matches!(shown, Some(HomeState::Online { .. })))
        });
        match online {
            None => return Err(ErrorView::locked()),
            Some(false) => return Err(helpers::other(words::NOT_ONLINE)),
            Some(true) => (),
        }
        let (answer, answered) = oneshot::channel();
        let request = self
            .request(Some(LiveAnswer::Control(answer)))
            .ok_or_else(ErrorView::locked)?;
        // A take is in force from its ask, as its frames may come before its
        // answer; a give back ends one at once, so that no more input goes.
        match take {
            true =>
                self.lock().take = Some(Take {
                    request,
                    done: false,
                }),
            false => {
                self.lock().let_go();
                self.kick();
            }
        }
        let chat = self.chat;
        self.send(ToHome::BrowserControl {
            request,
            chat,
            take,
        });

        let deadline = self.client.platform.sleep(ANSWER_WAIT);
        let outcome = match future::select(answered, deadline).await {
            Either::Left((Ok(outcome), _)) => Ok(outcome),
            Either::Left((Err(_), _)) =>
                Err(ErrorView::new(ErrorKind::Network, words::BROKE)),
            Either::Right(_) => {
                self.forget(request);
                Err(helpers::other(words::LATE))
            }
        };
        if take {
            self.settle(request, outcome.as_ref().ok());
        }
        match outcome? {
            BrowserControlOutcome::Done => Ok(()),
            BrowserControlOutcome::Refused { why } => Err(helpers::other(&why)),
            BrowserControlOutcome::Unknown =>
                Err(helpers::other(words::UNKNOWN)),
        }
    }

    /// Settles take `request`, if it is still in force, as the home's
    /// `outcome` says, `None` if it never came: held if done, else let go of.
    fn settle(&self, request: u64, outcome: Option<&BrowserControlOutcome>) {
        let done = matches!(outcome, Some(BrowserControlOutcome::Done));
        {
            let mut shared = self.lock();
            let Some(take) = shared.take.filter(|take| take.request == request)
            else {
                return;
            };
            if done {
                shared.take = Some(Take { done: true, ..take });
                shared.set_control(LiveControl::Mine);
            } else {
                shared.let_go();
            }
        }

        match outcome {
            // The answer to the ask in flight may not have seen the take.
            Some(BrowserControlOutcome::Done) => self.unask(),
            // A refused take holds nothing, but one whose answer was lost or
            // unknown may yet hold control at the home.
            Some(BrowserControlOutcome::Refused { .. }) => (),
            _ => self.send_give_back(),
        }
        self.kick();
    }

    /// Sends the next message of the input pending if [`INPUT_EVERY`] has
    /// passed since the last, and has a task send the rest once it is due.
    fn flush(self: &Arc<Self>, now: u64) {
        let (events, later) = {
            let mut shared = self.lock();
            if !shared.takes_input() {
                shared.pending.clear();
                return;
            }
            if shared.flushing || shared.pending.is_empty() {
                return;
            }
            let every = INPUT_EVERY.as_millis() as u64;
            let due = shared.sent_at_ms.map_or(now, |at| at + every);
            let events = (due <= now).then(|| {
                shared.sent_at_ms = Some(now);
                helpers::batch(&mut shared.pending)
            });
            let later = match (&events, shared.pending.is_empty()) {
                (_, true) => None,
                (Some(_), false) => Some(INPUT_EVERY),
                (None, false) => Some(Duration::from_millis(due - now)),
            };
            shared.flushing = later.is_some();
            (events, later)
        };
        if let Some(events) = events {
            let chat = self.chat;
            self.send(ToHome::BrowserInput { chat, events });
        }
        let Some(wait) = later else {
            return;
        };
        let view = Arc::downgrade(self);
        let platform = self.client.platform.clone();
        self.client.platform.spawn(Box::pin(async move {
            // Made in the task, whose runtime has the timer that a native
            // sleep needs: `input` may be called from any thread.
            platform.sleep(wait).await;
            let Some(view) = view.upgrade() else {
                return;
            };
            view.lock().flushing = false;
            let now = view.now();
            view.flush(now);
        }));
    }

    /// A new request's number, whose answer goes to `answer` if anywhere:
    /// none without an account.
    fn request(&self, answer: Option<LiveAnswer>) -> Option<u64> {
        self.client.update_unseen(|account| {
            account.state.live_calls.add(self.home, answer)
        })
    }

    /// Stops waiting for `request`'s answer.
    fn forget(&self, request: u64) {
        self.client.update_unseen(|account| {
            account.state.live_calls.forget(request);
        });
    }

    /// Forgets the ask in flight, whose answer is then dropped.
    fn unask(&self) {
        let asking = self.lock().asking.take();
        if let Some(request) = asking {
            self.forget(request);
        }
    }

    /// Wakes the `next` that waits, to look again.
    fn kick(&self) {
        let kick = self.lock().kick.take();
        if let Some(kick) = kick {
            let _ = kick.send(());
        }
    }

    fn send(&self, message: ToHome) {
        let home = self.home;
        self.client.run(vec![Effect::Session { home, message }]);
    }

    /// Gives back control, with no answer awaited.
    fn send_give_back(&self) {
        if let Some(request) = self.request(None) {
            let chat = self.chat;
            let take = false;
            self.send(ToHome::BrowserControl {
                request,
                chat,
                take,
            });
        }
    }

    /// Wakes the home if it sleeps, as for a request of the person's.
    fn wake(&self) {
        let home = self.home;
        self.client.run(vec![Effect::Ready { home, make: false }]);
    }

    /// Closes the view, as `why` says, unless it closed already: the event
    /// that tells it.
    fn close_with(&self, why: &str) -> LiveViewEvent {
        let give_back = {
            let mut shared = self.lock();
            if let Some(closed) = &shared.closed {
                let why = closed.clone();
                return LiveViewEvent::Closed { why };
            }
            shared.close(why)
        };
        self.unask();
        if give_back {
            self.send_give_back();
        }
        LiveViewEvent::Closed {
            why: why.to_owned(),
        }
    }

    fn close(&self) {
        self.close_with(words::CLOSED);
        self.kick();
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.close();
    }
}

impl Watcher {
    /// Whether its view's UI still holds the view.
    pub fn is_held(&self) -> bool {
        self.0.strong_count() > 0
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let Some(shared) = self.0.upgrade() else {
            return;
        };
        let mut shared = helpers::lock(&shared);
        if shared.closed.is_some() {
            return;
        }
        shared.close(words::RUN_ENDED);
        // An answer on its way is dropped.
        shared.asking = None;
        if let Some(kick) = shared.kick.take() {
            let _ = kick.send(());
        }
    }
}

impl Shared {
    /// Closes the view, as `why` says, and forgets the tab: whether a take
    /// was in force, so that the home is to be told.
    fn close(&mut self, why: &str) -> bool {
        self.closed = Some(why.to_owned());
        let held = self.let_go();
        self.view = None;
        self.told = None;
        held
    }

    /// A new kick, which wakes the `next` that waits on it.
    fn kick(&mut self) -> oneshot::Receiver<()> {
        let (kick, kicked) = oneshot::channel();
        self.kick = Some(kick);
        kicked
    }

    /// Notes ask `request` as the one in flight, unless the view is hidden
    /// or closed: whether it goes.
    fn ask(&mut self, request: u64) -> bool {
        let goes = !self.hidden && self.closed.is_none();
        if goes {
            self.asking = Some(request);
        }
        goes
    }

    /// Whether the person's input goes to the page now.
    fn takes_input(&self) -> bool {
        self.control == LiveControl::Mine
            && !self.hidden
            && self.paused == Paused::No
            && self.closed.is_none()
    }

    /// Notes who holds control, which the state shows even before the home
    /// shows the tab.
    fn set_control(&mut self, control: LiveControl) {
        self.control = control;
        let view = self.view.get_or_insert_with(|| LiveViewState {
            host: None,
            title: String::new(),
            control,
            waiting: false,
        });
        view.control = control;
    }

    /// Ends the view's take of control and drops the input pending: whether
    /// a take was in force, so that the home is to be told.
    fn let_go(&mut self) -> bool {
        self.pending.clear();
        if self.control == LiveControl::Mine {
            self.set_control(LiveControl::None);
        }
        self.take.take().is_some()
    }

    /// Takes `view`, the home's: the state as the view now shows it. The
    /// home is believed that control is this device's only while a take of
    /// the view's is in force, and that it isn't only once the take was
    /// done, as an answer to an ask sent before may not have seen it.
    fn took(&mut self, view: BrowserViewState) -> LiveViewState {
        let mut view = LiveViewState::from(view);
        match (self.take, view.control) {
            (None, LiveControl::Mine) => view.control = LiveControl::None,
            (Some(take), LiveControl::Other | LiveControl::None) =>
                if take.done {
                    self.take = None;
                    self.pending.clear();
                } else {
                    view.control = self.control;
                },
            _ => (),
        }
        self.control = view.control;
        self.view = Some(view.clone());
        view
    }
}

impl From<BrowserViewState> for LiveViewState {
    fn from(view: BrowserViewState) -> Self {
        // A home's words are cleaned again: it is not trusted.
        let view = BrowserViewState::new(
            view.host.as_deref(),
            &view.title,
            view.control,
            view.waiting,
        );
        let control = match view.control {
            BrowserControlState::Mine => LiveControl::Mine,
            BrowserControlState::Other => LiveControl::Other,
            BrowserControlState::None | BrowserControlState::Unknown =>
                LiveControl::None,
        };
        Self {
            host: view.host,
            title: view.title,
            control,
            waiting: view.waiting,
        }
    }
}

impl LiveInput {
    /// This input as the session carries it: a text in pieces of at most
    /// [`BrowserInput::MAX_TEXT_CHARS`].
    fn into_wire(self) -> Vec<BrowserInput> {
        let one = match self {
            Self::Pointer {
                act,
                x,
                y,
                button,
                clicks,
            } => BrowserInput::Pointer {
                act: match act {
                    LivePointerAct::Move => PointerAct::Move,
                    LivePointerAct::Down => PointerAct::Down,
                    LivePointerAct::Up => PointerAct::Up,
                },
                x,
                y,
                button: match button {
                    LiveButton::Left => PointerButton::Left,
                    LiveButton::Middle => PointerButton::Middle,
                    LiveButton::Right => PointerButton::Right,
                },
                clicks,
            },
            Self::Wheel { x, y, dx, dy } =>
                BrowserInput::Wheel { x, y, dx, dy },
            Self::Key {
                act,
                key,
                code,
                ctrl,
                shift,
                alt,
                meta,
            } => BrowserInput::Key {
                act: match act {
                    LiveKeyAct::Down => KeyAct::Down,
                    LiveKeyAct::Up => KeyAct::Up,
                },
                key,
                code,
                ctrl,
                shift,
                alt,
                meta,
            },
            Self::Text { text } => {
                let max = BrowserInput::MAX_TEXT_CHARS;
                return helpers::pieces(&text, max)
                    .map(|text| BrowserInput::Text {
                        text: text.to_owned(),
                    })
                    .collect();
            }
        };
        vec![one]
    }
}

/// A frame's picture, and what the person types, stay out of a `Debug`
/// output.
impl fmt::Debug for LiveViewEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame {
                width,
                height,
                view,
                ..
            } => f
                .debug_struct("Frame")
                .field("width", width)
                .field("height", height)
                .field("view", view)
                .finish_non_exhaustive(),
            Self::State { view } =>
                f.debug_struct("State").field("view", view).finish(),
            Self::Closed { why } =>
                f.debug_struct("Closed").field("why", why).finish(),
            Self::Paused => f.write_str("Paused"),
        }
    }
}

impl fmt::Debug for LiveInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Pointer { .. } => "Pointer",
            Self::Wheel { .. } => "Wheel",
            Self::Key { .. } => "Key",
            Self::Text { .. } => "Text",
        };
        f.debug_struct(kind).finish_non_exhaustive()
    }
}

// --- State --- //

/// The asks and changes of control of this device's live views that wait
/// for their homes' answers.
#[derive(Default)]
pub(crate) struct LiveCalls {
    /// The number of the last request sent.
    requests: u64,
    /// The calls waiting, by request, each with its home.
    calls: BTreeMap<u64, (HomeId, LiveAnswer)>,
}

/// Where a call's answer goes.
pub(crate) enum LiveAnswer {
    Frame(oneshot::Sender<BrowserFrameOutcome>),
    Control(oneshot::Sender<BrowserControlOutcome>),
}

impl LiveCalls {
    /// A new request's number, for a call to `home` whose answer goes to
    /// `answer`, if anywhere.
    fn add(&mut self, home: HomeId, answer: Option<LiveAnswer>) -> u64 {
        self.requests += 1;
        if let Some(answer) = answer {
            self.calls.insert(self.requests, (home, answer));
        }
        self.requests
    }

    fn forget(&mut self, request: u64) {
        self.calls.remove(&request);
    }

    /// `home` answered `browser_frame` `request` with `outcome`.
    pub fn frame(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: BrowserFrameOutcome,
    ) {
        if let Some(LiveAnswer::Frame(answer)) = self.take(home, request) {
            let _ = answer.send(outcome);
        }
    }

    /// `home` answered `browser_control` `request` with `outcome`.
    pub fn control(
        &mut self,
        home: HomeId,
        request: u64,
        outcome: BrowserControlOutcome,
    ) {
        if let Some(LiveAnswer::Control(answer)) = self.take(home, request) {
            let _ = answer.send(outcome);
        }
    }

    /// `home`'s session ended, so the calls waiting for it are answered
    /// never: each view learns so as its answer is dropped.
    pub fn session_ended(&mut self, home: HomeId) {
        self.calls.retain(|_, (on, _)| *on != home);
    }

    /// The call of `home`'s that `request` names, which its answer ends.
    fn take(&mut self, home: HomeId, request: u64) -> Option<LiveAnswer> {
        let (on, _) = self.calls.get(&request)?;
        (*on == home).then(|| self.calls.remove(&request).expect("Just got").1)
    }
}

mod words {
    /// Why a view closed whose home never answered.
    pub(super) const UNANSWERED: &str = "This computer didn't answer. The \
                                         lexebot on this computer may be too \
                                         old to show the computer's browser.";
    /// Why a view closed whose frames failed the check.
    pub(super) const UNSHOWN: &str =
        "This computer's browser sent pictures this device can't show.";
    /// Why a call failed, or a view closed, whose answer this version
    /// doesn't know.
    pub(super) const UNKNOWN: &str = "This version of lexe.bot can't read \
                                      this computer's answer. Update \
                                      lexe.bot to see the answer.";
    pub(super) const NOT_ONLINE: &str =
        "This computer isn't online, so its browser can't be reached now.";
    pub(super) const BROKE: &str =
        "The connection to this computer broke. Try again.";
    pub(super) const LATE: &str =
        "This computer didn't answer in time. Try again.";
    /// Why a view of an incognito chat's browser closed.
    pub(super) const RUN_ENDED: &str =
        "The agent's private browser closed as its run ended.";
    /// What a view says once the UI closed it.
    pub(super) const CLOSED: &str = "Closed.";
}

mod helpers {
    use super::*;

    pub(super) fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
        // A panic while locked leaves no half-made change worth refusing.
        shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn other(why: &str) -> ErrorView {
        ErrorView::new(ErrorKind::Other, why)
    }

    /// Whether a frame of `data`, of a viewport `width` by `height` CSS
    /// pixels, may be drawn.
    pub(super) fn shows(data: &[u8], width: u32, height: u32) -> bool {
        let viewport = 1..=MAX_VIEWPORT;
        data.len() <= BrowserFrameOutcome::MAX_FRAME_LEN
            && Kind::Jpeg.check(data).is_ok()
            && viewport.contains(&width)
            && viewport.contains(&height)
    }

    /// `text` in pieces of at most `max` characters.
    pub(super) fn pieces(text: &str, max: usize) -> impl Iterator<Item = &str> {
        let mut rest = text;
        iter::from_fn(move || {
            if rest.is_empty() {
                return None;
            }
            let end = rest
                .char_indices()
                .nth(max)
                .map_or(rest.len(), |(at, _)| at);
            let (piece, tail) = rest.split_at(end);
            rest = tail;
            Some(piece)
        })
    }

    /// The next message of `pending`: at most [`BrowserInput::MAX_EVENTS`]
    /// events, taken in order, each run of moves as its last move, and each
    /// run of the wheel's turns as one turn by their sum, at the last's
    /// point.
    pub(super) fn batch(
        pending: &mut VecDeque<BrowserInput>,
    ) -> Vec<BrowserInput> {
        let mut batch = Vec::<BrowserInput>::new();
        while let Some(next) = pending.pop_front() {
            if let Some(last) = batch.last_mut() {
                match (last, &next) {
                    (
                        last @ BrowserInput::Pointer {
                            act: PointerAct::Move,
                            ..
                        },
                        BrowserInput::Pointer {
                            act: PointerAct::Move,
                            ..
                        },
                    ) => {
                        *last = next;
                        continue;
                    }
                    (
                        BrowserInput::Wheel { x, y, dx, dy },
                        BrowserInput::Wheel {
                            x: to_x,
                            y: to_y,
                            dx: more_x,
                            dy: more_y,
                        },
                    ) => {
                        (*x, *y) = (*to_x, *to_y);
                        *dx = dx.saturating_add(*more_x);
                        *dy = dy.saturating_add(*more_y);
                        continue;
                    }
                    _ => (),
                }
            }
            if batch.len() == BrowserInput::MAX_EVENTS {
                pending.push_front(next);
                break;
            }
            batch.push(next);
        }
        batch
    }
}
