//! The view of a cloud home's whole desktop, which
//! [`Client::desktop_view`](crate::client::Client::desktop_view) opens: the
//! RFB stream of its screen, for a UI to draw with a VNC client, and what
//! that client sends back. A UI without one has
//! [`DesktopScreen`](crate::desktop_screen::DesktopScreen) draw it.
//!
//! Opening a view wakes the desktop, as a request of the person's does, and
//! waits until its home's computer is ready. Each stream then goes as
//! lexe.cloud's own viewer's does: the relay passes on the host's attestation
//! for a fresh nonce, which the client verifies as provisioning does; the view
//! agrees a session bound to the screen with that host
//! (`lexe_cloud_core::session`), and opens the screen under it. Every binary
//! message is sealed with the session's key, so the relay in between sees, and
//! can change, nothing but ciphertext: a message from the host that fails to
//! open, or any text from it, closes the view as tampered.
//!
//! A home that shows that no wake can help, as one out of credit or with no
//! computer, is asked no wake: the view closes at once, or as soon as the home
//! turns so while it waits.
//!
//! A stream that drops is opened again, each time under a new session, after
//! each of [`RECONNECT_WAITS`] in turn, until it opens or the desktop is found
//! asleep. A first open is tried again, after waking the home anew, if the
//! host refuses the session, as it does until the desktop is up, or if it
//! finds the desktop asleep, as a home that just slept may still read online;
//! but only for `ADMITS_WITHIN` once the computer is ready. Any other
//! failure of a first open closes the view. A host that fails its check, or
//! a tampered stream, closes the view for good. A message over `MAX_MESSAGE`
//! closes the socket as the relay's own close would, so the view takes it as a
//! drop rather than tampering; a relay can drop a stream anyway, and the
//! reconnects are bounded.
//!
//! The relay can't see input in the sealed stream, so only the view's reports
//! of the person's input, at most one every [`REPORT_EVERY`], keep the desktop
//! awake while it is watched. A hidden view holds what arrives, which the
//! host stops sending once its VNC client answers nothing, and hands it on in
//! order once shown.
//!
//! While the person has control of the desktop, its home's agent's browser
//! waits ([`ToHome::DesktopControl`]). A take the home doesn't hear again
//! lapses there, so the view tells it of the take at once, and again with
//! each report of input. It tells it of the give back, or of its close, as
//! far as a message can still go; else the lapse, or the end of the
//! session, ends the take.
//!
//! The view ends with the unlock it opened under. Once the account locks,
//! signs out or lets the lease go to another client, it hands nothing more
//! on and lets the stream, and its keys, go.
//!
//! No key or byte of the stream is kept beyond its use, logged, or shown in a
//! `Debug` output.

use std::{
    collections::VecDeque,
    fmt, mem,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Duration,
};

use futures_channel::{
    mpsc::{Receiver, UnboundedSender},
    oneshot,
};
use futures_util::{
    StreamExt,
    future::{self, AbortHandle, Abortable, Either},
};
use lexe_bot_core::{ids::HomeId, session::ToHome};
use lexe_cloud_core::{
    admission::DesktopWake,
    attest::Nonce,
    log::Floor,
    session::{Direction, Opener, Sealer, SessionKey},
};
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

use crate::{
    account::AccountState,
    client::{Effect, Inner},
    platform::{Socket, SocketMessage},
    view::{ComputerView, ErrorView, HomeState},
};

/// The least time between two reports of the person's input: lexe.cloud's
/// relay's keepalive, which marks the desktop active as each report comes.
pub const REPORT_EVERY: Duration = match cfg!(test) {
    true => Duration::from_millis(300),
    false => Duration::from_secs(30),
};

/// The waits before each attempt to open a dropped stream again: about half
/// a minute in all, as lexe.cloud's own viewer waits.
pub const RECONNECT_WAITS: [Duration; 5] = match cfg!(test) {
    true => [Duration::from_millis(20); 5],
    false => [
        Duration::from_secs(1),
        Duration::from_secs(2),
        Duration::from_secs(4),
        Duration::from_secs(8),
        Duration::from_secs(15),
    ],
};

/// How long a stream must stay open for a drop of it to start the waits
/// over.
pub(crate) const STAYED_OPEN: Duration = match cfg!(test) {
    true => Duration::from_millis(500),
    false => Duration::from_secs(30),
};

/// How often a view looks at its home while the desktop wakes, or tries its
/// first open again, and at the account while the screen is open.
pub(crate) const LOOK_EVERY: Duration = match cfg!(test) {
    true => Duration::from_millis(20),
    false => Duration::from_secs(1),
};

/// How long a view waits for its wake to show before it takes the home's
/// state as the wake's outcome.
const WAKE_SHOWS: Duration = match cfg!(test) {
    true => Duration::from_millis(500),
    false => Duration::from_secs(10),
};

/// How long after its computer is ready a host may still refuse a session.
/// It admits one only once the desktop is up, which it waits for at most
/// 60 s, and the desktop takes a few seconds of its own besides.
pub(crate) const ADMITS_WITHIN: Duration = match cfg!(test) {
    true => Duration::from_millis(500),
    false => Duration::from_secs(90),
};

/// The longest a view takes to open its screen first, waiting for the
/// desktop to come up and trying again included.
pub(crate) const WAKE_BOUND: Duration = match cfg!(test) {
    true => Duration::from_secs(5),
    false => Duration::from_secs(10 * 60),
};

/// The most the host may send in a message, sealed: hostd sends far less.
pub(crate) const MAX_MESSAGE: usize = 1024 * 1024;

/// The most the view sends in a message, before sealing: what hostd reads
/// of the desktop at a time.
const MAX_SEND: usize = 64 * 1024;

/// The most the view holds for its UI, as while hidden, before it lets the
/// stream go as dropped.
const MAX_HELD: usize = 32 * 1024 * 1024;

/// What tells the relay that the person gave input: a text message outside
/// the seal, which lexe.cloud's relay takes (its `relay::INPUT_REPORT`).
/// Nothing else on the stream is text.
const INPUT_REPORT: &str = "input";

// --- Views --- //

/// What a desktop view shows next, tagged by its `kind`.
#[derive(Clone, Eq, PartialEq)]
#[cfg_attr(feature = "ts", derive(TS))]
#[cfg_attr(feature = "ts", ts(tag = "kind", rename_all = "snake_case"))]
pub enum DesktopViewEvent {
    /// The view moved on to `step`. Each `open` is a new stream, whose RFB
    /// starts again from the server's greeting.
    Step { step: DesktopStep },
    /// More of the open stream's RFB, in order. On the web, a `Uint8Array`.
    Data {
        #[cfg_attr(feature = "ts", ts(type = "Uint8Array<ArrayBuffer>"))]
        data: Vec<u8>,
    },
    /// The view closed for `cause`, as `why` says for the person: it shows
    /// nothing more.
    Closed { cause: DesktopClosed, why: String },
}

/// Where a desktop view is on its way to the screen.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum DesktopStep {
    /// Waking the desktop, or waiting for its home to come up.
    Waking,
    /// Checking the desktop's host.
    Checking,
    /// Agreeing a session with the host, and opening the screen.
    Connecting,
    /// The screen is open.
    Open,
    /// Opening the screen again, after its stream dropped.
    Reconnecting,
}

/// Why a desktop view closed.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum DesktopClosed {
    /// The person closed it.
    Person,
    /// The desktop went to sleep: a wake opens it again.
    Slept,
    /// The stream dropped, and didn't open again.
    Dropped,
    /// A message from the host failed to open.
    Tampered,
    /// The host failed its check.
    Untrusted,
    /// The home is no cloud home, which alone has a desktop.
    NotCloud,
    /// The home shows that no wake can help until the person acts, as one
    /// out of credit or with no computer. A UI may follow `why` with the
    /// reason in the home's own words, as its row says it.
    CannotWake,
    /// The cloud home runs, or would wake, without the computer that the
    /// desktop runs on, as it does on the free tier's credits.
    WithoutComputer,
    /// The cloud home runs without its computer, which its next wake
    /// starts, as after the plan starts.
    ComputerAtNextWake,
    /// Anything else, which `why` says.
    Failed,
}

/// An open view of a cloud home's desktop. A UI calls
/// [`next`](Self::next) for what to show, hands
/// [`send`](Self::send) what its VNC client sends, and closes the view with
/// [`close`](Self::close), or once the last clone is dropped.
#[derive(Clone)]
pub struct DesktopView(Arc<Handle>);

/// Closes the view once the UI has let go of it, which the task that drives
/// the view doesn't hold.
struct Handle(Arc<View>);

struct View {
    client: Arc<Inner>,
    /// The home, and the unlock the view opened under, as `Account::epoch`
    /// names it: `None` for a view closed as it opened.
    opened: Option<(HomeId, u64)>,
    /// Only an established stream pins the wake. Initial refusals and
    /// sleeps may still lead to the first usable placement.
    wake: OnceLock<DesktopWake>,
    shared: Mutex<Shared>,
}

/// What a view's calls share.
struct Shared {
    step: DesktopStep,
    /// How many streams opened: names the open one.
    opens: u64,
    /// The step last told, and the stream it named.
    told: Option<(DesktopStep, u64)>,
    /// The open stream's sending half.
    open: Option<Open>,
    /// What the open stream sent, opened, not handed on yet.
    received: Held,
    hidden: bool,
    /// The person has control of the desktop.
    controlling: bool,
    /// Why the view closed, once it has.
    closed: Option<Closing>,
    /// Ends the task that drives the view.
    driver: Option<AbortHandle>,
    /// Wakes the `next` that waits.
    kick: Option<oneshot::Sender<()>>,
}

/// An open stream's sending half.
struct Open {
    /// The stream, as [`Shared::opens`] names it.
    n: u64,
    tx: UnboundedSender<SocketMessage>,
    sealer: Sealer,
    /// When the relay last heard of the person, by the platform's clock: as
    /// the stream opened, or as the last report went.
    reported_at_ms: u64,
    /// The person gave input since, which goes in the next report.
    unreported: bool,
}

/// What the open stream sent, opened, not handed on yet.
#[derive(Default)]
struct Held {
    payloads: VecDeque<Vec<u8>>,
    /// Their bytes.
    len: usize,
}

/// Why a view closes, and its words for the person.
type Closing = (DesktopClosed, String);

/// How an attempt to open the screen ended.
enum Attempt {
    #[cfg(feature = "fake")]
    Skipped,
    /// It opened, and dropped after it stayed open for `lasted`.
    Dropped { lasted: Duration },
    /// The desktop sleeps.
    Asleep,
    /// The host refused the session, as `why` says.
    Refused { why: String },
    /// It failed in a way a later attempt may not, as `why` says.
    Failed { why: String },
    /// The view closes.
    Closed(Closing),
}

// --- The client's half --- //

/// A cloud home's desktop's host, attested for a fresh nonce: what a session
/// with it needs.
pub(crate) struct DesktopHost {
    /// The unlock that asked, and its proposed reservation. Never restored
    /// from the checks kept for display.
    pub epoch: u64,
    pub wake: DesktopWake,
    pub floor: Option<Floor>,
    /// The nonce it was attested for, which the session request names.
    pub nonce: Nonce,
    /// Its attested certificate's key, an uncompressed P-256 point, which
    /// must sign the session.
    pub cert_key: Vec<u8>,
}

/// The desktop's screen, open under a session agreed with its host.
pub(crate) struct DesktopStream {
    pub socket: Socket,
    pub key: SessionKey,
    /// Only the demo player can ask to skip to a new recording.
    #[cfg(feature = "fake")]
    pub skip: Option<oneshot::Receiver<()>>,
}

/// Why the desktop's host or screen can't be had now.
pub(crate) enum DesktopFailure {
    /// The desktop sleeps, or the home has no computer.
    Asleep,
    /// The host failed its check, as `why` says: it is not trusted.
    Untrusted { why: String },
    /// The host refused the session, as `why` says: it does until the
    /// container runs, which gives the container its owner.
    Refused { why: String },
    /// Anything else, as `why` says.
    Failed { why: String },
}

/// Where the backend answers a view's ask.
pub(crate) type DesktopAnswer<T> = oneshot::Sender<Result<T, DesktopFailure>>;

impl DesktopView {
    /// Opens a view of `home`'s desktop, if it is a cloud home, and wakes
    /// the desktop if it sleeps: else, or if the home shows that no wake can
    /// help, a view closed as why not.
    pub(crate) fn open(client: Arc<Inner>, home: &str) -> Self {
        let known = client.read(|state| {
            let account = state.session.account().ok_or_else(locked)?;
            let home = account
                .state
                .known_home(home)
                .map_err(|e| (DesktopClosed::Failed, e.message))?;
            if !account.state.is_cloud(&home) {
                return Err((DesktopClosed::NotCloud, words::NOT_CLOUD.into()));
            }
            if let Some(closing) = stuck(&account.state, &home) {
                return Err(closing);
            }
            Ok((home, account.epoch))
        });
        let (opened, closed) = match known {
            Ok(opened) => (Some(opened), None),
            Err(closing) => (None, Some(closing)),
        };
        let shared = Shared {
            step: DesktopStep::Waking,
            opens: 0,
            told: None,
            open: None,
            received: Held::default(),
            hidden: false,
            controlling: false,
            closed,
            driver: None,
            kick: None,
        };
        let view = Arc::new(View {
            client,
            opened,
            wake: OnceLock::new(),
            shared: Mutex::new(shared),
        });
        if let Some((home, _)) = opened {
            let (driver, registration) = AbortHandle::new_pair();
            view.lock().driver = Some(driver);
            let run = Abortable::new(view.clone().run(home), registration);
            view.client.platform.spawn(Box::pin(async move {
                let _ = run.await;
            }));
        }
        Self(Arc::new(Handle(view)))
    }

    /// What the view shows next: a step on its way, more of the stream, or
    /// that it closed. Waits until there is one. A UI calls it again as each
    /// comes, one call at a time.
    pub async fn next(&self) -> DesktopViewEvent {
        self.next_on().await.0
    }

    /// What the view shows next, as [`next`](Self::next) gives it, and the
    /// stream it belongs to, as [`send_on`](Self::send_on) names it.
    pub(crate) async fn next_on(&self) -> (DesktopViewEvent, u64) {
        let view = &self.0.0;
        loop {
            if !view.unlocked() {
                view.close_with(locked());
            }
            let kick = {
                let mut shared = view.lock();
                let n = shared.opens;
                if let Some((cause, why)) = &shared.closed {
                    let (cause, why) = (*cause, why.clone());
                    return (DesktopViewEvent::Closed { cause, why }, n);
                }
                let step = (shared.step, n);
                if shared.told != Some(step) {
                    shared.told = Some(step);
                    let step = shared.step;
                    return (DesktopViewEvent::Step { step }, n);
                }
                if !shared.hidden
                    && let Some(data) = shared.received.take()
                {
                    return (DesktopViewEvent::Data { data }, n);
                }
                shared.kick()
            };
            let _ = kick.await;
        }
    }

    /// Sends the host `data`, what the UI's VNC client sends, if the screen
    /// is open; drops it otherwise, as it belongs to a stream that ended.
    pub fn send(&self, data: &[u8]) {
        self.0.0.send(None, data);
    }

    /// Sends the host `data`, as [`send`](Self::send) does, if stream `n`
    /// is the one open.
    pub(crate) fn send_on(&self, n: u64, data: &[u8]) {
        self.0.0.send(Some(n), data);
    }

    /// The person gave input, such as a move of the pointer or a key, in
    /// control or not: the relay hears of it, at most once every
    /// [`REPORT_EVERY`], so the desktop stays awake. In control, the home
    /// hears of the take again with each report.
    pub fn input(&self) {
        let view = &self.0.0;
        let now = view.now();
        let (n, due_in) = {
            let mut shared = view.lock();
            let Some(open) = &mut shared.open else {
                return;
            };
            // A task waits to report already.
            if mem::replace(&mut open.unreported, true) {
                return;
            }
            let due_at = open.reported_at_ms + REPORT_EVERY.as_millis() as u64;
            (open.n, Duration::from_millis(due_at.saturating_sub(now)))
        };
        if due_in.is_zero() {
            return view.report(n);
        }
        let view = view.clone();
        let platform = view.client.platform.clone();
        platform.spawn(Box::pin(async move {
            view.client.platform.sleep(due_in).await;
            view.report(n);
        }));
    }

    /// The person took control of the desktop, or gave it back, as `take`
    /// says: the home's agent's browser waits while they have it.
    pub fn set_control(&self, take: bool) {
        let view = &self.0.0;
        if !view.unlocked() {
            return view.close_with(locked());
        }
        {
            let mut shared = view.lock();
            if shared.closed.is_some() || shared.controlling == take {
                return;
            }
            shared.controlling = take;
        }
        view.tell_home(take);
    }

    /// The UI is hidden, as a tab in the background, or shown again. A
    /// hidden view holds what arrives until it is shown.
    pub fn set_hidden(&self, hidden: bool) {
        let view = &self.0.0;
        view.lock().hidden = hidden;
        view.kick();
    }

    /// Closes the view, and its stream. A `next` that waits says closed.
    pub fn close(&self) {
        self.0
            .0
            .close_with((DesktopClosed::Person, words::CLOSED.into()));
    }

    /// Closes the view as failed, as `why` says: the UI can't show its
    /// stream.
    pub(crate) fn fail(&self, why: &str) {
        self.0.0.close_with((DesktopClosed::Failed, why.to_owned()));
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.0
            .close_with((DesktopClosed::Person, words::CLOSED.into()));
    }
}

impl View {
    fn now(&self) -> u64 {
        self.client.platform.now_ms()
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        // A panic while locked leaves no half-made change worth refusing.
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the unlock the view opened under is still the account's: a
    /// lock, a sign-out, or the lease going to another client ends it.
    fn unlocked(&self) -> bool {
        self.client.read(|state| {
            let account = state.session.account();
            account.is_some_and(|account| self.opened_in(account.epoch))
        })
    }

    /// Whether the view opened under the unlock `epoch` names.
    fn opened_in(&self, epoch: u64) -> bool {
        self.opened.is_some_and(|(_, opened)| opened == epoch)
    }

    /// Sends the host `data` on stream `n`, or on whichever is open if
    /// `None`; drops it if none such is.
    fn send(&self, n: Option<u64>, data: &[u8]) {
        if !self.unlocked() {
            return self.close_with(locked());
        }
        let mut shared = self.lock();
        let open = shared.open.as_mut();
        let Some(open) = open.filter(|open| n.is_none_or(|n| n == open.n))
        else {
            return;
        };
        for piece in data.chunks(MAX_SEND) {
            let sealed = open.sealer.seal(piece);
            let _ = open.tx.unbounded_send(SocketMessage::Binary(sealed));
        }
    }

    /// Drives the view of `home`'s desktop until it closes.
    async fn run(self: Arc<Self>, home: HomeId) {
        let closing = self.drive(home).await;
        self.close_with(closing);
    }

    /// Wakes `home`'s desktop, then opens its screen, and opens it again
    /// after each drop while that may help: why the view closes.
    async fn drive(&self, home: HomeId) -> Closing {
        let mut ended = match self.open_first(home).await {
            Ok(ended) => ended,
            Err(closing) => return closing,
        };
        let mut waits = RECONNECT_WAITS.iter();
        loop {
            let wait = match ended {
                Attempt::Closed(closing) => return closing,
                Attempt::Asleep =>
                    return (DesktopClosed::Slept, words::SLEPT.into()),
                // A new recording doesn't spend a retry.
                #[cfg(feature = "fake")]
                Attempt::Skipped => Duration::from_secs(1),
                _ => {
                    if matches!(ended, Attempt::Dropped { lasted } if lasted >= STAYED_OPEN)
                    {
                        waits = RECONNECT_WAITS.iter();
                    }
                    let Some(&wait) = waits.next() else {
                        return (DesktopClosed::Dropped, words::DROPPED.into());
                    };
                    wait
                }
            };
            self.set_step(DesktopStep::Reconnecting);
            self.client.platform.sleep(wait).await;
            ended = self.attempt(true).await;
        }
    }

    /// Wakes `home`'s desktop and opens its screen, until the stream first
    /// drops; or why the view closes.
    async fn open_first(&self, home: HomeId) -> Result<Attempt, Closing> {
        let bound_at = self.now() + WAKE_BOUND.as_millis() as u64;
        // When the wait last saw the computer turn ready, or first saw it so.
        let mut ready_at = 0;
        let mut retrying = false;
        loop {
            let waited = self.wait_awake(home, bound_at).await?;
            if waited || !retrying {
                ready_at = self.now();
            }

            // A host refuses a session until the desktop is up, a moment
            // after its computer is ready, and a home whose desktop just
            // slept may still read online. So an open the host refuses, or
            // that finds the desktop asleep, is tried again, after the wake
            // and the wait, until the host should have admitted it.
            let closing = match self.attempt(retrying && !waited).await {
                ended @ Attempt::Dropped { .. } => return Ok(ended),
                #[cfg(feature = "fake")]
                Attempt::Skipped => return Ok(Attempt::Skipped),
                Attempt::Closed(closing) => return Err(closing),
                Attempt::Failed { why } =>
                    return Err((DesktopClosed::Failed, why)),
                Attempt::Refused { why } => (DesktopClosed::Failed, why),
                Attempt::Asleep => (DesktopClosed::Slept, words::SLEPT.into()),
            };
            let next_at = self.now() + LOOK_EVERY.as_millis() as u64;
            let admits_by = ready_at + ADMITS_WITHIN.as_millis() as u64;
            if next_at >= admits_by.min(bound_at) {
                return Err(closing);
            }
            retrying = true;
            self.client.platform.sleep(LOOK_EVERY).await;
        }
    }

    /// Wakes `home`'s desktop as a request of the person's does, and waits
    /// until its computer is ready, at most until `bound_at`: whether it
    /// waited at all, showing the wake; or why the view closes.
    async fn wait_awake(
        &self,
        home: HomeId,
        bound_at: u64,
    ) -> Result<bool, Closing> {
        let shows_at = self.now() + WAKE_SHOWS.as_millis() as u64;
        let mut woke = false;
        let mut waited = false;
        loop {
            let read = self.client.read(|state| {
                let account = state.session.account()?;
                let unlocked = self.opened_in(account.epoch);
                let state = &account.state;
                unlocked.then(|| {
                    let shown = state.home_states.get(&home).cloned();
                    (shown, stuck(state, &home))
                })
            });
            let Some((state, stuck)) = read else {
                return Err(locked());
            };
            if let Some(closing) = stuck {
                return Err(closing);
            }
            // The first look found that a wake can help, so it asks for one.
            if !waited {
                self.client.run(vec![Effect::Ready { home, make: false }]);
            }
            let now = self.now();
            // Until its wake shows, the home's state may be the last wake's.
            let shown = woke || now >= shows_at;
            match state {
                Some(HomeState::Online { computer }) => match computer {
                    ComputerView::Ready => return Ok(waited),
                    ComputerView::Failed =>
                        return Err((
                            DesktopClosed::Failed,
                            words::COMPUTER_FAILED.into(),
                        )),
                    ComputerView::Starting | ComputerView::Absent => (),
                },
                Some(HomeState::Waking { .. }) => woke = true,
                Some(HomeState::Failed { error }) if shown =>
                    return Err((DesktopClosed::Failed, error.message)),
                Some(HomeState::Asleep) if shown =>
                    return Err(match woke {
                        true => (DesktopClosed::Slept, words::SLEPT.into()),
                        false => (DesktopClosed::Failed, words::UNWOKEN.into()),
                    }),
                _ => (),
            }
            if now >= bound_at {
                return Err((DesktopClosed::Failed, words::UNWOKEN.into()));
            }
            if !waited {
                waited = true;
                self.set_step(DesktopStep::Waking);
            }
            self.client.platform.sleep(LOOK_EVERY).await;
        }
    }

    /// Checks the desktop's host, agrees a session with it, and opens the
    /// screen under it until the stream ends. While `quiet`, as it opens the
    /// screen again or tries a first open again, the view shows the step it
    /// is at until the screen opens.
    async fn attempt(&self, quiet: bool) -> Attempt {
        let step = |step| {
            if !quiet {
                self.set_step(step);
            }
        };
        step(DesktopStep::Checking);
        let Some((_, epoch)) = self.opened else {
            return Attempt::Closed(locked());
        };
        let check = |answer| Effect::DesktopHost {
            epoch,
            expected: self.wake.get().copied(),
            answer,
        };
        let host = match self.ask(check).await {
            Ok(host) => host,
            Err(ended) => return ended,
        };
        step(DesktopStep::Connecting);
        let wake = host.wake;
        let effect = |answer| Effect::DesktopStream { host, answer };
        let stream = match self.ask(effect).await {
            Ok(stream) => stream,
            Err(ended) => return ended,
        };

        self.wake.get_or_init(|| wake);
        let key = stream.key;
        let opened_at = self.now();
        let sealer = Sealer::new(&key, Direction::ClientToHost);
        let opener = Opener::new(&key, Direction::HostToClient);
        drop(key);
        let Socket { tx, rx } = stream.socket;
        self.opened(tx, sealer);
        let read = async {
            match self.read(rx, opener).await {
                Some(closing) => Attempt::Closed(closing),
                None => {
                    let lasted = self.now().saturating_sub(opened_at);
                    Attempt::Dropped {
                        lasted: Duration::from_millis(lasted),
                    }
                }
            }
        };
        #[cfg(feature = "fake")]
        let read = async {
            let Some(skip) = stream.skip else {
                return read.await;
            };
            match future::select(skip, std::pin::pin!(read)).await {
                Either::Left((Ok(()), _)) => Attempt::Skipped,
                Either::Left((Err(_), _)) => Attempt::Dropped {
                    lasted: Duration::ZERO,
                },
                Either::Right((ended, _)) => ended,
            }
        };
        let ended = read.await;
        let mut shared = self.lock();
        shared.open = None;
        shared.received = Held::default();
        ended
    }

    /// Asks the backend what `effect` asks, while the view's unlock lasts:
    /// or how the attempt ends.
    async fn ask<T>(
        &self,
        effect: impl FnOnce(DesktopAnswer<T>) -> Effect,
    ) -> Result<T, Attempt> {
        if !self.unlocked() {
            return Err(Attempt::Closed(locked()));
        }
        let (answer, answered) = oneshot::channel();
        self.client.run(vec![effect(answer)]);
        match answered.await {
            Ok(answer) if self.unlocked() => answer.map_err(Attempt::from),
            // The account locked, or the client stopped.
            _ => Err(Attempt::Closed(locked())),
        }
    }

    /// Hands on what the stream sends, opened, until it ends: why the view
    /// closes, or `None` if the stream dropped.
    async fn read(
        &self,
        mut rx: Receiver<SocketMessage>,
        mut opener: Opener,
    ) -> Option<Closing> {
        let platform = &self.client.platform;
        let mut look = platform.sleep(LOOK_EVERY);
        loop {
            let arrived = match future::select(rx.next(), look).await {
                Either::Left((message, pending)) => {
                    look = pending;
                    Some(message)
                }
                Either::Right(((), _)) => {
                    look = platform.sleep(LOOK_EVERY);
                    None
                }
            };
            // Each turn, a message's or the look's, checks the unlock, so
            // that neither a busy screen nor a still one outlasts it.
            if !self.unlocked() {
                return Some(locked());
            }
            let Some(message) = arrived else {
                continue;
            };
            let sealed = match message {
                Some(SocketMessage::Binary(sealed)) => sealed,
                // The host sends nothing but sealed messages.
                Some(SocketMessage::Text(_)) =>
                    return Some((
                        DesktopClosed::Tampered,
                        words::TAMPERED.into(),
                    )),
                Some(SocketMessage::Close { .. }) | None => return None,
            };
            let Ok(payload) = opener.open(sealed) else {
                return Some((DesktopClosed::Tampered, words::TAMPERED.into()));
            };
            if !self.receive(payload) {
                return None;
            }
        }
    }

    /// The screen opened, with `tx` to send on, sealed by `sealer`.
    fn opened(&self, tx: UnboundedSender<SocketMessage>, sealer: Sealer) {
        let now = self.now();
        {
            let mut shared = self.lock();
            shared.opens += 1;
            shared.step = DesktopStep::Open;
            shared.open = Some(Open {
                n: shared.opens,
                tx,
                sealer,
                // The relay marks the desktop active as it opens the stream.
                reported_at_ms: now,
                unreported: false,
            });
        }
        self.kick();
    }

    /// Holds `payload` for the UI: whether it fits.
    fn receive(&self, payload: Vec<u8>) -> bool {
        if !self.lock().received.push(payload) {
            return false;
        }
        self.kick();
        true
    }

    /// Tells the relay of the person's input on stream `n`, if it is still
    /// open and the input unreported, and the home of their take again, if
    /// they have control.
    fn report(&self, n: u64) {
        let now = self.now();
        let take_again = {
            let mut shared = self.lock();
            let Some(open) = &mut shared.open else {
                return;
            };
            if open.n != n || !open.unreported {
                return;
            }
            open.report(now);
            shared.controlling
        };
        if take_again {
            self.tell_home(true);
        }
    }

    /// Tells the home that the person took control, or gave it back, as
    /// `take` says. The message is lost while no session to it is up.
    fn tell_home(&self, take: bool) {
        if let Some((home, _)) = self.opened {
            let message = ToHome::DesktopControl { take };
            self.client.run(vec![Effect::Session { home, message }]);
        }
    }

    fn set_step(&self, step: DesktopStep) {
        self.lock().step = step;
        self.kick();
    }

    fn kick(&self) {
        let kick = self.lock().kick.take();
        if let Some(kick) = kick {
            let _ = kick.send(());
        }
    }

    /// Closes the view for `closing`, unless it closed already: ends its
    /// task, its stream, and the person's control.
    fn close_with(&self, closing: Closing) {
        let (driver, controlling) = {
            let mut shared = self.lock();
            if shared.closed.is_some() {
                return;
            }
            shared.closed = Some(closing);
            shared.open = None;
            shared.received = Held::default();
            (shared.driver.take(), mem::take(&mut shared.controlling))
        };
        if let Some(driver) = driver {
            driver.abort();
        }
        if controlling {
            self.tell_home(false);
        }
        self.kick();
    }
}

impl Held {
    /// Holds `payload`: whether it fits under [`MAX_HELD`].
    fn push(&mut self, payload: Vec<u8>) -> bool {
        if self.len + payload.len() > MAX_HELD {
            return false;
        }
        self.len += payload.len();
        self.payloads.push_back(payload);
        true
    }

    /// The oldest payloads, joined up to [`MAX_MESSAGE`] bytes, for one
    /// event: small enough that noVNC, which queues at most 40 MiB, takes
    /// each whole.
    fn take(&mut self) -> Option<Vec<u8>> {
        let mut data = self.payloads.pop_front()?;
        while let Some(next) = self.payloads.front()
            && data.len() + next.len() <= MAX_MESSAGE
        {
            data.extend_from_slice(next);
            self.payloads.pop_front();
        }
        self.len -= data.len();
        Some(data)
    }
}

impl Shared {
    /// A new kick, which wakes the `next` that waits on it.
    fn kick(&mut self) -> oneshot::Receiver<()> {
        let (kick, kicked) = oneshot::channel();
        self.kick = Some(kick);
        kicked
    }
}

impl Open {
    /// Tells the relay the person gave input, as of `now`.
    fn report(&mut self, now: u64) {
        let report = SocketMessage::Text(INPUT_REPORT.to_owned());
        let _ = self.tx.unbounded_send(report);
        self.reported_at_ms = now;
        self.unreported = false;
    }
}

impl From<DesktopFailure> for Attempt {
    fn from(failure: DesktopFailure) -> Self {
        match failure {
            DesktopFailure::Asleep => Self::Asleep,
            DesktopFailure::Untrusted { why } =>
                Self::Closed((DesktopClosed::Untrusted, why)),
            DesktopFailure::Refused { why } => Self::Refused { why },
            DesktopFailure::Failed { why } => Self::Failed { why },
        }
    }
}

/// The stream's bytes stay out of a `Debug` output.
impl fmt::Debug for DesktopViewEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Step { step } =>
                f.debug_struct("Step").field("step", step).finish(),
            Self::Data { data } => f
                .debug_struct("Data")
                .field("len", &data.len())
                .finish_non_exhaustive(),
            Self::Closed { cause, why } => f
                .debug_struct("Closed")
                .field("cause", cause)
                .field("why", why)
                .finish(),
        }
    }
}

/// Why a view closes once the account locked or signed out.
fn locked() -> Closing {
    (DesktopClosed::Failed, ErrorView::locked().message)
}

/// Why a view of cloud home `home` closes before asking the host, if the
/// view closes then: no wake can help the home, or the home runs without
/// its computer.
fn stuck(state: &AccountState, home: &HomeId) -> Option<Closing> {
    let (cause, why) = if state.cannot_wake(home) {
        (DesktopClosed::CannotWake, words::CANNOT_WAKE)
    } else if state.awaits_computer(home) {
        (
            DesktopClosed::ComputerAtNextWake,
            words::COMPUTER_AT_NEXT_WAKE,
        )
    } else if state.runs_without_computer(home) {
        (DesktopClosed::WithoutComputer, words::WITHOUT_COMPUTER)
    } else {
        return None;
    };
    Some((cause, why.into()))
}

mod words {
    /// What a view says once the UI closed it.
    pub(super) const CLOSED: &str = "Closed.";
    pub(super) const SLEPT: &str = "The desktop went to sleep.";
    pub(super) const DROPPED: &str = "The connection to the desktop closed.";
    pub(super) const TAMPERED: &str =
        "A message from Cloud's server failed a check, so the desktop closed.";
    pub(super) const NOT_CLOUD: &str = "Only Cloud has a desktop.";
    pub(super) const UNWOKEN: &str = "The desktop didn't wake. Try again.";
    pub(super) const CANNOT_WAKE: &str = "The desktop can't wake now.";
    pub(super) const WITHOUT_COMPUTER: &str = "On free credits, Cloud \
                                               runs without its computer, \
                                               so it has no desktop. A \
                                               computer comes with the \
                                               plan.";
    pub(super) const COMPUTER_AT_NEXT_WAKE: &str = "Cloud is still \
         running without its computer, so it has no desktop yet. Cloud goes \
         to sleep within a few minutes of finishing its replies, and the \
         desktop comes when Cloud next wakes.";
    /// As the home's row says of a failed computer.
    pub(super) const COMPUTER_FAILED: &str =
        "Cloud's computer failed to start.";
}
