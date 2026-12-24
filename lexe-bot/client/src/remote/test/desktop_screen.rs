//! A cloud home's desktop's screen, drawn here from a desktop view's
//! stream, against the fake host of the view's tests: the screen shows a
//! frame once the server paints, at most once every `FRAME_EVERY` and only
//! as it changes. Input reaches the desktop only in control, which lapses
//! after `CONTROL_LAPSE` without input. A stream the decoder can't read
//! closes the view, and each new stream is read from its own greeting.

use super::{desktop_view::Opened, *};
use crate::{
    desktop_screen::{
        CONTROL_LAPSE, DesktopScreen, DesktopScreenEvent, FRAME_EVERY,
    },
    desktop_view::{DesktopClosed, DesktopStep, RECONNECT_WAITS, REPORT_EVERY},
    live_view::{LiveButton, LiveInput, LiveKeyAct, LivePointerAct},
};

/// The client's handshake on a stream: its version, the security type,
/// ClientInit, SetPixelFormat, SetEncodings and the ask for the whole
/// screen.
const HANDSHAKE: usize = 12 + 1 + 1 + 20 + 28 + 10;

/// A screen over an [`Opened`] view, and its events, which a task takes as
/// they come, as a UI would.
struct Shown {
    opened: Opened,
    screen: DesktopScreen,
    events: mpsc::UnboundedReceiver<DesktopScreenEvent>,
}

impl Shown {
    /// A new view's screen, its first stream open.
    async fn open() -> Self {
        let opened = Opened::new().await;
        let platform = opened.platform.clone();
        let screen = DesktopScreen::new(opened.view.clone(), platform);
        let (tx, events) = mpsc::unbounded();
        let ui = screen.clone();
        tokio::spawn(async move {
            loop {
                let event = ui.next().await;
                let closed = matches!(event, DesktopScreenEvent::Closed { .. });
                if tx.unbounded_send(event).is_err() || closed {
                    return;
                }
            }
        });
        let mut shown = Self {
            opened,
            screen,
            events,
        };
        shown.until_open().await;
        shown
    }

    /// A new view's screen, its first stream greeted as a `width` by
    /// `height` screen.
    async fn new(width: u16, height: u16) -> Self {
        let shown = Self::open().await;
        shown.greet(0, width, height).await;
        shown
    }

    /// Waits for the steps to the next stream's open.
    async fn until_open(&mut self) {
        loop {
            match self.next().await {
                DesktopScreenEvent::Step {
                    step: DesktopStep::Open,
                } => return,
                DesktopScreenEvent::Step { .. } => (),
                event => panic!("Not a step: {event:?}"),
            }
        }
    }

    /// Has the host greet the client on stream `n`, after its version, as a
    /// `width` by `height` screen, and waits for the client's handshake.
    async fn greet(&self, n: usize, width: u16, height: u16) {
        self.host(n, &server_init(width, height));
        let handshake = async || self.sent(n).len() >= HANDSHAKE;
        poll_until("the handshake", handshake).await;
        let sent = self.sent(n);
        assert_eq!(sent.len(), HANDSHAKE);
        assert!(sent.ends_with(&request(false, width, height)));
    }

    async fn next(&mut self) -> DesktopScreenEvent {
        let next = tokio::time::timeout(WAIT, self.events.next());
        next.await.expect("An event").expect("Taken")
    }

    /// Whether the screen shows nothing for a few frames' time.
    async fn quiet(&mut self) -> bool {
        let next = tokio::time::timeout(FRAME_EVERY * 3, self.events.next());
        next.await.is_err()
    }

    /// Has the host send `data` on stream `n`.
    fn host(&self, n: usize, data: &[u8]) {
        self.opened
            .screen(|s| s.streams[n].as_mut().unwrap().send(data));
    }

    /// What the client sent on stream `n`.
    fn sent(&self, n: usize) -> Vec<u8> {
        self.opened.screen(|s| s.sent[n].clone())
    }

    /// Waits for the client to have sent `len` bytes on stream `n`: those
    /// past `from`.
    async fn sent_past(&self, n: usize, from: usize, len: usize) -> Vec<u8> {
        let sent = async || self.sent(n).len() >= from + len;
        poll_until("what the client sent", sent).await;
        self.sent(n)[from..].to_vec()
    }
}

/// The screen's black, before the server paints it, is no frame. A frame
/// shows what the updates painted, at most once every `FRAME_EVERY`, and
/// the client asks for the next update as it shows one, so that the update
/// comes while the frame shows. An update that paints nothing shows no
/// frame.
#[tokio::test(start_paused = true)]
async fn shows_a_frame_as_the_screen_changes_at_most_once_a_frame_time() {
    let mut shown = Shown::new(4, 2).await;
    let platform = shown.opened.platform.clone();
    assert!(shown.quiet().await);

    let painted_at = platform.now_ms();
    shown.host(0, &filled([0, 0, 4, 2], [9, 8, 7]));
    let first = [9, 8, 7, 255].repeat(8);
    assert_eq!(shown.next().await, frame(4, 2, &first));
    let asked = shown.sent_past(0, HANDSHAKE, 10).await;
    assert_eq!(asked, request(true, 4, 2));

    // Painted at once, shown a frame time after the first.
    shown.host(0, &filled([0, 0, 2, 2], [1, 2, 3]));
    let mut second = Vec::new();
    for _ in 0..2 {
        second.extend([1, 2, 3, 255].repeat(2));
        second.extend([9, 8, 7, 255].repeat(2));
    }
    assert_eq!(shown.next().await, frame(4, 2, &second));
    let gap = platform.now_ms() - painted_at;
    assert!(gap >= FRAME_EVERY.as_millis() as u64, "{gap}");

    // Nothing painted: no frame, and the next ask at once, as a frame is
    // due.
    shown.sent_past(0, HANDSHAKE + 10, 10).await;
    shown.host(0, &[0, 0, 0, 0]);
    shown.sent_past(0, HANDSHAKE + 20, 10).await;
    assert!(shown.quiet().await);
}

/// Input keeps the desktop awake, but reaches it only while the person has
/// control, as RFB's events: the pointer with its buttons down, the wheel
/// as presses of buttons 4 to 7 a notch, a key as its keysym, released as
/// it went down, and text a keysym a character. Giving control back lets
/// go of what is held down.
#[tokio::test(start_paused = true)]
async fn sends_input_only_in_control() {
    let shown = Shown::new(4, 2).await;
    let reports = || shown.opened.screen(|s| s.reports.len());
    let left = LiveButton::Left;

    shown
        .screen
        .input(vec![pointer(LivePointerAct::Down, 1, 1, left)]);
    poll_until("a report", async || reports() == 1).await;
    assert_eq!(shown.sent(0).len(), HANDSHAKE);

    shown.screen.set_control(true);
    shown.screen.input(vec![
        pointer(LivePointerAct::Move, 1, 1, left),
        pointer(LivePointerAct::Down, 1, 1, left),
        LiveInput::Wheel {
            x: 2,
            y: 1,
            dx: 0,
            dy: -120,
        },
        key(LiveKeyAct::Down, "Shift", "ShiftLeft"),
        key(LiveKeyAct::Down, "A", "KeyA"),
        key(LiveKeyAct::Up, "a", "KeyA"),
        LiveInput::Text {
            text: "\u{e9}\u{20ac}".to_owned(),
        },
    ]);
    let mut events = vec![5, 0, 0, 1, 0, 1];
    events.extend([5, 1, 0, 1, 0, 1]);
    // The wheel moves the pointer, then turns 2 notches up: button 4.
    events.extend([5, 1, 0, 2, 0, 1]);
    for _ in 0..2 {
        events.extend([5, 1 | 8, 0, 2, 0, 1]);
        events.extend([5, 1, 0, 2, 0, 1]);
    }
    events.extend(key_event(true, 0xffe1));
    events.extend(key_event(true, 0x41));
    events.extend(key_event(false, 0x41));
    for keysym in [0xe9, 0x0100_20ac] {
        events.extend(key_event(true, keysym));
        events.extend(key_event(false, keysym));
    }
    let sent = shown.sent_past(0, HANDSHAKE, events.len()).await;
    assert_eq!(sent, events);

    // Given back, the Shift and the button go up, and input goes nowhere.
    shown.screen.set_control(false);
    let mut released = key_event(false, 0xffe1).to_vec();
    released.extend([5, 0, 0, 2, 0, 1]);
    let from = HANDSHAKE + events.len();
    let sent = shown.sent_past(0, from, released.len()).await;
    assert_eq!(sent, released);
    shown
        .screen
        .input(vec![pointer(LivePointerAct::Move, 3, 1, left)]);
    tokio::time::sleep(REPORT_EVERY).await;
    assert_eq!(shown.sent(0).len(), from + released.len());
}

/// Control lapses once `CONTROL_LAPSE` passes without input, which each
/// input starts again: the screen says so, lets go of what is held down,
/// and the home hears of the give back. Input after goes nowhere.
#[tokio::test(start_paused = true)]
async fn control_lapses_after_2_minutes_without_input() {
    let mut shown = Shown::new(4, 2).await;
    let platform = shown.opened.platform.clone();
    shown.screen.set_control(true);
    let shift = key(LiveKeyAct::Down, "Shift", "ShiftLeft");
    shown.screen.input(vec![shift]);
    let held = shown.sent_past(0, HANDSHAKE, 8).await;
    assert_eq!(held, key_event(true, 0xffe1));

    let almost = CONTROL_LAPSE - Duration::from_secs(1);
    tokio::time::sleep(almost).await;
    let last = platform.now_ms();
    let left = LiveButton::Left;
    shown
        .screen
        .input(vec![pointer(LivePointerAct::Move, 1, 1, left)]);
    tokio::time::sleep(almost).await;
    assert!(shown.quiet().await);

    assert_eq!(shown.next().await, DesktopScreenEvent::ControlLapsed);
    let lasted = platform.now_ms() - last;
    assert!(lasted >= CONTROL_LAPSE.as_millis() as u64, "{lasted}");
    let given_back = async || shown.opened.controls().last() == Some(&false);
    poll_until("the give back", given_back).await;
    let released = shown.sent_past(0, HANDSHAKE + 8 + 6, 8).await;
    assert_eq!(released, key_event(false, 0xffe1));

    shown
        .screen
        .input(vec![pointer(LivePointerAct::Move, 2, 1, left)]);
    assert!(shown.quiet().await);
    assert_eq!(shown.sent(0).len(), HANDSHAKE + 8 + 6 + 8);
}

/// A stream the decoder can't read, as one whose server offers no security
/// type, closes the view as failed, and nothing opens again.
#[tokio::test(start_paused = true)]
async fn a_stream_it_cannot_read_closes_the_view() {
    let mut shown = Shown::open().await;
    shown.host(0, &[0]);
    let closed = DesktopScreenEvent::Closed {
        cause: DesktopClosed::Failed,
        why: "The desktop's screen couldn't be shown.".to_owned(),
    };
    assert_eq!(shown.next().await, closed);
    tokio::time::sleep(RECONNECT_WAITS[0] * 5).await;
    assert_eq!(shown.opened.screen(|s| s.agreed.len()), 1);
}

/// A stream that opens after a drop is read from its own greeting, here of
/// another size. Input before its handshake goes nowhere, as does what was
/// queued for the stream that dropped.
#[tokio::test(start_paused = true)]
async fn reads_each_new_stream_from_its_greeting() {
    let mut shown = Shown::new(4, 2).await;
    shown.host(0, &filled([0, 0, 4, 2], [9, 8, 7]));
    assert_eq!(shown.next().await, frame(4, 2, &[9, 8, 7, 255].repeat(8)));
    shown.screen.set_control(true);

    shown.opened.screen(|s| s.streams[0] = None);
    shown.until_open().await;
    let version = async || shown.sent(1) == b"RFB 003.008\n";
    poll_until("the version", version).await;
    let left = LiveButton::Left;
    shown
        .screen
        .input(vec![pointer(LivePointerAct::Move, 1, 1, left)]);
    shown.opened.view.send_on(0, &key_event(true, 0x61));
    shown.greet(1, 2, 2).await;

    shown.host(1, &filled([0, 0, 2, 2], [1, 2, 3]));
    assert_eq!(shown.next().await, frame(2, 2, &[1, 2, 3, 255].repeat(4)));
}

/// The server's side of the handshake after its version, for a `width` by
/// `height` screen: the security type None, its result, and ServerInit.
fn server_init(width: u16, height: u16) -> Vec<u8> {
    let mut stream = vec![1, 1, 0, 0, 0, 0];
    stream.extend(width.to_be_bytes());
    stream.extend(height.to_be_bytes());
    stream.extend([32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]);
    stream.extend(4_u32.to_be_bytes());
    stream.extend(b"desk");
    stream
}

/// The client's FramebufferUpdateRequest for a `width` by `height` screen.
fn request(incremental: bool, width: u16, height: u16) -> Vec<u8> {
    let mut request = vec![3, u8::from(incremental), 0, 0, 0, 0];
    request.extend(width.to_be_bytes());
    request.extend(height.to_be_bytes());
    request
}

/// An update that fills the rect at `x`, `y`, `width` by `height`, with
/// `rgb`, as Tight's fill.
fn filled(rect: [u16; 4], rgb: [u8; 3]) -> Vec<u8> {
    let mut update = vec![0, 0, 0, 1];
    for side in rect {
        update.extend(side.to_be_bytes());
    }
    update.extend(7_i32.to_be_bytes());
    update.push(0x80);
    update.extend(rgb);
    update
}

/// A KeyEvent of `keysym`.
fn key_event(down: bool, keysym: u32) -> [u8; 8] {
    let [k0, k1, k2, k3] = keysym.to_be_bytes();
    [4, u8::from(down), 0, 0, k0, k1, k2, k3]
}

fn frame(width: u16, height: u16, pixels: &[u8]) -> DesktopScreenEvent {
    DesktopScreenEvent::Frame {
        width,
        height,
        pixels: pixels.to_vec(),
    }
}

fn pointer(
    act: LivePointerAct,
    x: i32,
    y: i32,
    button: LiveButton,
) -> LiveInput {
    LiveInput::Pointer {
        act,
        x,
        y,
        button,
        clicks: 1,
    }
}

fn key(act: LiveKeyAct, key: &str, code: &str) -> LiveInput {
    LiveInput::Key {
        act,
        key: key.to_owned(),
        code: code.to_owned(),
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    }
}
