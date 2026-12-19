//! A cloud home's desktop's screen, drawn here for a UI without a VNC
//! client of its own, as the app's: a [`DesktopView`]'s stream through the
//! client's RFB decoder, given as whole frames, with the person's input sent
//! back as RFB's events.
//!
//! A frame comes only when the screen changed, and at most once every
//! `FRAME_EVERY`: the decoder asks the server for an update only as a frame
//! falls due, so a still screen costs nothing.
//!
//! Any input keeps the desktop awake, but only while the person has control
//! does it reach the desktop. Control lapses after `CONTROL_LAPSE` without
//! input, as in the web's view; it ends, as it lapses or is given back, with
//! a release of every key and button the person held down.

use std::{
    fmt, mem,
    ops::ControlFlow,
    pin::pin,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use futures_channel::oneshot;
use futures_util::future::{self, Either};

use crate::{
    desktop_view::{DesktopClosed, DesktopStep, DesktopView, DesktopViewEvent},
    live_view::{LiveButton, LiveInput, LiveKeyAct, LivePointerAct},
    platform::Platform,
    rfb::{Decoder, Frame, keysym},
};

/// The least time between two frames.
pub(crate) const FRAME_EVERY: Duration = Duration::from_millis(100);

/// How long control lasts without input. The home ends control 2 minutes
/// after the last take it hears, and the view repeats the take with its
/// reports of input, which never come ahead of the input. So the home holds
/// at least this long past the last input.
pub(crate) const CONTROL_LAPSE: Duration = Duration::from_secs(2 * 60);

/// The wheel's travel a notch, in pixels, as noVNC turns it.
const WHEEL_STEP: i32 = 50;

/// The most notches that one turn of the wheel sends.
const MAX_NOTCHES: u32 = 10;

/// What the screen says once it can't draw its stream, as the web's view
/// says once noVNC can't.
const UNSHOWN: &str = "The desktop's screen couldn't be shown.";

/// What a desktop's screen shows next.
#[derive(Clone, Eq, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum DesktopScreenEvent {
    /// The view moved on to `step`. Each `open` is a new stream, whose
    /// frames follow.
    Step { step: DesktopStep },
    /// The whole screen, `width` by `height` pixels of RGBA8, row by row.
    Frame {
        width: u16,
        height: u16,
        pixels: Vec<u8>,
    },
    /// The person's control lapsed after `CONTROL_LAPSE` without input.
    ControlLapsed,
    /// The view closed for `cause`, as `why` says for the person: it shows
    /// nothing more.
    Closed { cause: DesktopClosed, why: String },
}

/// An open screen of a cloud home's desktop. A UI calls
/// [`next`](Self::next) for what to show, one call at a time, hands
/// [`input`](Self::input) the person's input, and closes the screen with
/// [`close`](Self::close), or once the last clone is dropped.
#[derive(Clone)]
pub struct DesktopScreen(Arc<Screen>);

struct Screen {
    view: DesktopView,
    platform: Arc<dyn Platform>,
    state: Mutex<State>,
}

/// What a screen's calls share.
struct State {
    /// The open stream, if any.
    stream: Option<Stream>,
    /// When the last frame was given, by the platform's clock.
    framed_at_ms: u64,
    /// When the person last gave input in control, or took it: `None`
    /// without control.
    controlled_at_ms: Option<u64>,
    /// Wakes the `next` that waits, as control is taken.
    kick: Option<oneshot::Sender<()>>,
}

/// An open stream of the screen, and what the person holds down on it.
struct Stream {
    /// The stream, as the view names it.
    n: u64,
    decoder: Decoder,
    /// The pointer's buttons down, as RFB's mask, and where it last was.
    buttons: u8,
    pointer: (u16, u16),
    /// The wheel's travel short of a notch, across and down.
    wheel: (i32, i32),
    /// The keys down, by `code`, and the keysym each went down as.
    keys: Vec<(String, u32)>,
}

impl DesktopScreen {
    /// The screen of `view`'s desktop, timed by `platform`'s clock.
    pub(crate) fn new(view: DesktopView, platform: Arc<dyn Platform>) -> Self {
        let state = State {
            stream: None,
            framed_at_ms: 0,
            controlled_at_ms: None,
            kick: None,
        };
        let state = Mutex::new(state);
        Self(Arc::new(Screen {
            view,
            platform,
            state,
        }))
    }

    /// What the screen shows next: a step on its way, a frame, a lapse of
    /// control, or that it closed. Waits until there is one.
    pub async fn next(&self) -> DesktopScreenEvent {
        let screen = &self.0;
        loop {
            // Made before `due` reads control, so a take after it wakes us.
            let (kick, kicked) = oneshot::channel();
            screen.lock().kick = Some(kick);
            let wait = match screen.due() {
                ControlFlow::Break(event) => return event,
                ControlFlow::Continue(wait) => wait,
            };

            let sleep = pin!(async {
                match wait {
                    Some(wait) => screen.platform.sleep(wait).await,
                    None => future::pending().await,
                }
            });
            let woken = future::select(kicked, sleep);
            let next = pin!(screen.view.next_on());
            if let Either::Left((event, _)) = future::select(next, woken).await
                && let Some(event) = screen.take(event)
            {
                return event;
            }
        }
    }

    /// The person's `events`, in order: they keep the desktop awake, and
    /// reach it while the person has control.
    pub fn input(&self, events: Vec<LiveInput>) {
        let screen = &self.0;
        screen.view.input();
        let now = screen.platform.now_ms();
        let mut state = screen.lock();
        if !state.controls(now) {
            return;
        }
        state.controlled_at_ms = Some(now);
        let Some(stream) = &mut state.stream else {
            return;
        };
        for event in events {
            stream.input(event);
        }
        screen.flush(stream);
    }

    /// The person took control of the desktop, or gave it back, as `take`
    /// says.
    pub fn set_control(&self, take: bool) {
        let screen = &self.0;
        let mut state = screen.lock();
        if take {
            state.controlled_at_ms = Some(screen.platform.now_ms());
            if let Some(kick) = state.kick.take() {
                let _ = kick.send(());
            }
        } else {
            screen.end_control(&mut state);
        }
        drop(state);
        screen.view.set_control(take);
    }

    /// The UI is hidden, or shown again: see
    /// [`DesktopView::set_hidden`].
    pub fn set_hidden(&self, hidden: bool) {
        self.0.view.set_hidden(hidden);
    }

    /// Closes the screen, and its view. A `next` that waits says closed.
    pub fn close(&self) {
        self.0.view.close();
    }
}

impl Screen {
    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic while locked leaves no half-made change worth refusing.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What is due now: an event, else how long until one may be, or `None`
    /// for nothing until the view's next event.
    fn due(&self) -> ControlFlow<DesktopScreenEvent, Option<Duration>> {
        let now = self.platform.now_ms();
        let mut state = self.lock();
        let control_left = state.control_left(now);
        if control_left.is_some_and(|left| left.is_zero()) {
            self.end_control(&mut state);
            drop(state);
            self.view.set_control(false);
            return ControlFlow::Break(DesktopScreenEvent::ControlLapsed);
        }

        let State {
            stream,
            framed_at_ms,
            ..
        } = &mut *state;
        let Some(stream) = stream else {
            return ControlFlow::Continue(control_left);
        };
        let frame_at = *framed_at_ms + FRAME_EVERY.as_millis() as u64;
        let frame_in = Duration::from_millis(frame_at.saturating_sub(now));
        if !frame_in.is_zero() {
            let wait = control_left.map_or(frame_in, |left| left.min(frame_in));
            return ControlFlow::Continue(Some(wait));
        }
        stream.decoder.want_frame();
        self.flush(stream);
        let Some(Frame {
            width,
            height,
            pixels,
        }) = stream.decoder.take_frame()
        else {
            return ControlFlow::Continue(control_left);
        };
        *framed_at_ms = now;
        ControlFlow::Break(DesktopScreenEvent::Frame {
            width,
            height,
            pixels,
        })
    }

    /// Takes the view's `event` on stream `n`: what the screen shows of it,
    /// if anything.
    fn take(
        &self,
        (event, n): (DesktopViewEvent, u64),
    ) -> Option<DesktopScreenEvent> {
        let mut state = self.lock();
        match event {
            DesktopViewEvent::Step { step } => {
                let open = step == DesktopStep::Open;
                state.stream = open.then(|| Stream::new(n));
                Some(DesktopScreenEvent::Step { step })
            }
            DesktopViewEvent::Data { data } => {
                let stream = state.stream.as_mut().filter(|s| s.n == n)?;
                match stream.decoder.feed(&data) {
                    Ok(()) => self.flush(stream),
                    Err(error) => {
                        tracing::warn!("{UNSHOWN} {error}");
                        state.stream = None;
                        drop(state);
                        self.view.fail(UNSHOWN);
                    }
                }
                None
            }
            DesktopViewEvent::Closed { cause, why } => {
                state.stream = None;
                state.controlled_at_ms = None;
                Some(DesktopScreenEvent::Closed { cause, why })
            }
        }
    }

    /// Ends the person's control, letting go of all they hold down.
    fn end_control(&self, state: &mut State) {
        state.controlled_at_ms = None;
        if let Some(stream) = &mut state.stream {
            stream.let_go();
            self.flush(stream);
        }
    }

    /// Sends what `stream`'s decoder queued, on that stream alone: a stream
    /// that opened since never sees it.
    fn flush(&self, stream: &mut Stream) {
        let output = stream.decoder.take_output();
        if !output.is_empty() {
            self.view.send_on(stream.n, &output);
        }
    }
}

impl State {
    /// How long the person's control lasts without input, if they have it:
    /// zero once it lapsed.
    fn control_left(&self, now: u64) -> Option<Duration> {
        let lapses_at =
            self.controlled_at_ms? + CONTROL_LAPSE.as_millis() as u64;
        Some(Duration::from_millis(lapses_at.saturating_sub(now)))
    }

    /// Whether the person has control.
    fn controls(&self, now: u64) -> bool {
        self.control_left(now).is_some_and(|left| !left.is_zero())
    }
}

impl Stream {
    fn new(n: u64) -> Self {
        Self {
            n,
            decoder: Decoder::new(),
            buttons: 0,
            pointer: (0, 0),
            wheel: (0, 0),
            keys: Vec::new(),
        }
    }

    /// Queues the person's `event` for the desktop.
    fn input(&mut self, event: LiveInput) {
        match event {
            LiveInput::Pointer {
                act, x, y, button, ..
            } => {
                let button = match button {
                    LiveButton::Left => 1,
                    LiveButton::Middle => 2,
                    LiveButton::Right => 4,
                };
                match act {
                    LivePointerAct::Move => (),
                    LivePointerAct::Down => self.buttons |= button,
                    LivePointerAct::Up => self.buttons &= !button,
                }
                self.point(x, y);
            }
            LiveInput::Wheel { x, y, dx, dy } => {
                self.point(x, y);
                self.turn(dx, dy);
            }
            LiveInput::Key {
                act: LiveKeyAct::Down,
                key,
                code,
                ..
            } => {
                // A key held down repeats as it went down.
                let held = self.keys.iter().find(|(c, _)| *c == code);
                let keysym = match held.map(|&(_, keysym)| keysym) {
                    Some(keysym) => keysym,
                    None => {
                        let Some(keysym) = keysym::of_key(&key, &code) else {
                            return;
                        };
                        self.keys.push((code, keysym));
                        keysym
                    }
                };
                self.decoder.key(keysym, true);
            }
            LiveInput::Key {
                act: LiveKeyAct::Up,
                code,
                ..
            } => {
                let at = self.keys.iter().position(|(c, _)| *c == code);
                if let Some(at) = at {
                    let (_, keysym) = self.keys.remove(at);
                    self.decoder.key(keysym, false);
                }
            }
            LiveInput::Text { text } =>
                for keysym in text.chars().filter_map(keysym::of_char) {
                    self.decoder.key(keysym, true);
                    self.decoder.key(keysym, false);
                },
        }
    }

    /// Moves the pointer to `x`, `y`, a point of the screen, with the
    /// buttons down.
    fn point(&mut self, x: i32, y: i32) {
        let side = |at: i32| u16::try_from(at.max(0)).unwrap_or(u16::MAX);
        self.pointer = (side(x), side(y));
        let (x, y) = self.pointer;
        self.decoder.pointer(x, y, self.buttons);
    }

    /// Turns the wheel by `dx` and `dy` pixels: a press and release of
    /// buttons 4 to 7 a notch, for up, down, left and right.
    fn turn(&mut self, dx: i32, dy: i32) {
        let notches = |travel: &mut i32, delta: i32| {
            *travel = travel.saturating_add(delta);
            let notches = *travel / WHEEL_STEP;
            *travel %= WHEEL_STEP;
            notches
        };
        let across = notches(&mut self.wheel.0, dx);
        let down = notches(&mut self.wheel.1, dy);

        let (x, y) = self.pointer;
        for (notches, back, forth) in [(across, 32, 64), (down, 8, 16)] {
            let button = if notches < 0 { back } else { forth };
            for _ in 0..notches.unsigned_abs().min(MAX_NOTCHES) {
                self.decoder.pointer(x, y, self.buttons | button);
                self.decoder.pointer(x, y, self.buttons);
            }
        }
    }

    /// Lets go of every key and button held down, the last key down first.
    fn let_go(&mut self) {
        for (_, keysym) in self.keys.drain(..).rev() {
            self.decoder.key(keysym, false);
        }
        if mem::take(&mut self.buttons) != 0 {
            let (x, y) = self.pointer;
            self.decoder.pointer(x, y, 0);
        }
        self.wheel = (0, 0);
    }
}

/// A frame's pixels stay out of a `Debug` output.
impl fmt::Debug for DesktopScreenEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Step { step } =>
                f.debug_struct("Step").field("step", step).finish(),
            Self::Frame { width, height, .. } => f
                .debug_struct("Frame")
                .field("width", width)
                .field("height", height)
                .finish_non_exhaustive(),
            Self::ControlLapsed => f.write_str("ControlLapsed"),
            Self::Closed { cause, why } => f
                .debug_struct("Closed")
                .field("cause", cause)
                .field("why", why)
                .finish(),
        }
    }
}
