use std::{
    collections::BTreeSet,
    env, fs, io,
    ops::Range,
    path::{Path, PathBuf},
    process::{self, Stdio},
    time::Duration,
};

use async_trait::async_trait;
use axum::{Router, http::header, response::Html, routing::get};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::{
    io::AsyncWriteExt,
    net::{TcpListener, TcpStream},
};

use super::*;
use crate::{
    cdp::Command,
    driver::{
        Config, Shown,
        act::{Act, Guarded, Typed},
        test::{Anywhere, config},
    },
    fake::{Arrival, FakeBrowser, MemoryMachine, Reaction, Site, node},
    machine::{
        Connection, Exec, ExecOutput, ExitStatus, FileRead, MachineError,
    },
    page::View,
};

const URL: &str = "https://example.com/";
const HELP: &str = "https://example.com/help";
/// The row of the page's button, of element 2, as the fake lays it out.
const BUTTON_Y: i32 = 45;

/// A driver of a fake browser in which session 1 shows [`URL`].
struct Rig {
    browser: FakeBrowser,
    computer: Arc<MemoryMachine>,
    driver: Arc<Driver>,
    holder: Holder,
}

/// A caller's hold on session 1's tab, which passes between devices, as
/// lexe.bot's control does.
#[derive(Default)]
struct Holder(Mutex<Option<Hold>>);

impl Rig {
    async fn new() -> Self {
        let (browser, computer) = FakeBrowser::on_machine();
        browser.serve(URL, page("Example"));
        browser.serve(HELP, page("Help"));
        let driver = Arc::new(Driver::new(config()));
        let rig = Self {
            browser,
            computer,
            driver,
            holder: Holder::default(),
        };
        let url = Url::parse(URL).unwrap();
        let computer = &*rig.computer;
        let say = &mut |_: &str| ();
        let opened = rig.driver.open(computer, session(1), &url, say).await;
        opened.unwrap();
        rig
    }

    /// What device `client` is answered for session 1's picture.
    async fn frame(
        &self,
        client: u64,
        after: Option<u64>,
        width: u32,
    ) -> FrameOutcome {
        let computer = self.computer.clone() as Arc<dyn Machine>;
        let (viewer, session) = (ViewerId(client), session(1).unwrap());
        self.driver
            .frame(computer, viewer, session, after, width)
            .await
    }

    /// Session 1's picture for `client`, which must come.
    async fn picture(&self, client: u64, after: Option<u64>) -> Framed {
        match self.frame(client, after, 640).await {
            FrameOutcome::Frame {
                seq, data, view, ..
            } => Framed { seq, data, view },
            _ => panic!("No picture"),
        }
    }

    /// Session 1's view, without waiting for a picture.
    async fn view(&self) -> ViewState {
        self.driver.view_state(session(1)).await
    }

    /// Why `client`'s take of session 1's tab was refused, if it was.
    fn control(&self, client: u64, take: bool) -> Option<&'static str> {
        self.holder.control(&self.driver, client, take)
    }

    /// Sends `events` from `client` to session 1's tab, and lets them land.
    async fn input(&self, client: u64, events: Vec<Input>) {
        self.holder.input(client, events);
        settle().await;
    }

    /// A read of session `n`'s page, under way, which tells `said` what it
    /// says; it answers the page's title.
    fn reading(
        &self,
        n: u8,
        said: Arc<Mutex<String>>,
    ) -> LxTask<Result<String, ()>> {
        let (driver, computer) = (self.driver.clone(), self.computer.clone());
        LxTask::spawn_unlogged("read", async move {
            let mut say = |text: &str| said.lock().unwrap().push_str(text);
            let read = driver.read(&*computer, session(n), &mut say).await;
            read.map(|(loaded, _)| loaded.title).map_err(drop)
        })
    }

    /// A settle of session 1's page, under way, which waits for it to load
    /// for `until` at most; it answers the page's lines.
    fn settling(&self, until: Duration) -> LxTask<Vec<String>> {
        let (driver, computer) = (self.driver.clone(), self.computer.clone());
        LxTask::spawn_unlogged("settle", async move {
            let say = &mut |_: &str| ();
            let settled = driver.settle(&*computer, session(1), until, say);
            settled.await.unwrap().0.text.view(View::Full)
        })
    }

    /// Reads session `n`'s page, and answers its button's reference.
    async fn button(&self, n: u8) -> String {
        let say = &mut |_: &str| ();
        let read = self.driver.read(&*self.computer, session(n), say).await;
        reference(&read.unwrap().0.text.view(View::Full), "Buy")
    }

    /// Clicks `reference` in session `n`'s tab; answers why not, if it
    /// didn't.
    async fn click(&self, n: u8, reference: &str) -> Result<(), String> {
        let click = Act::Click {
            reference: reference.to_owned(),
        };
        let say = &mut |_: &str| ();
        let clicked = self
            .driver
            .act(&*self.computer, session(n), click, say)
            .await;
        clicked.map(drop).map_err(|e| e.to_string())
    }

    /// Session 1's tab, by its target.
    fn tab(&self) -> String {
        self.driver.live.tab(session(1)).unwrap().0
    }

    /// Each input command the browser was sent of `method`, in a session
    /// other than the driver's, with its params.
    fn sent(&self, method: &str) -> Vec<Value> {
        let sent = self.browser.sent(method).into_iter();
        let ours = sent.filter(|command| {
            command["sessionId"]
                .as_str()
                .is_some_and(|s| s.contains('~'))
        });
        ours.map(|command| command["params"].clone()).collect()
    }
}

struct Framed {
    seq: u64,
    data: Vec<u8>,
    view: ViewState,
}

#[tokio::test(start_paused = true)]
async fn a_view_shows_the_tab_and_its_changes() {
    let rig = Rig::new().await;
    let tab = rig.tab();

    let FrameOutcome::Frame {
        seq,
        data,
        width,
        height,
        view,
    } = rig.frame(1, None, 320).await
    else {
        panic!("No picture");
    };
    assert_eq!((width, height), FakeBrowser::VIEWPORT);
    assert_eq!(jpeg_size(&data), (320, 200));
    let state = |waiting| ViewState {
        host: Some("example.com".to_owned()),
        title: "Example".to_owned(),
        waiting,
    };
    assert_eq!(view, state(false));
    // In a session of its own, as wide as asked, with the tab in front.
    let started = rig.browser.sent("Page.startScreencast");
    assert_eq!(started[0]["sessionId"], format!("s-{tab}~2"));
    assert_eq!(started[0]["params"]["maxWidth"], 320);
    let fronted = rig.browser.sent("Target.activateTarget");
    assert_eq!(fronted.last().unwrap()["params"]["targetId"], json!(tab));

    // Nothing new comes: `same`, once the wait is over.
    let asked = Instant::now();
    let same = rig.frame(1, Some(seq), 320).await;
    assert_eq!(same, FrameOutcome::Same { view: state(false) });
    assert!(asked.elapsed() >= Live::WAIT);

    // A paint brings the next, no sooner than a device may have it.
    let asked = Instant::now();
    let painting = async {
        rig.browser.paint(tab.as_str());
    };
    let (next, ()) = tokio::join!(rig.picture(1, Some(seq)), painting);
    assert!(next.seq > seq);
    assert!(asked.elapsed() < Duration::from_secs(1));
    rig.browser.paint(tab.as_str());
    let asked = Instant::now();
    let third = rig.picture(1, Some(next.seq)).await;
    assert!(third.seq > next.seq);
    assert!(asked.elapsed() >= Live::GAP);

    // Another device has the newest picture at once.
    let other = rig.picture(2, None).await;
    assert_eq!(other.seq, third.seq);
    assert_eq!(other.data, third.data);
}

#[tokio::test(start_paused = true)]
async fn a_view_stops_soon_after_the_last_ask() {
    let rig = Rig::new().await;
    let tab = rig.tab();
    rig.picture(1, None).await;

    time::sleep(Live::LINGER + Stream::TICK * 2).await;
    let detached = rig.browser.sent("Target.detachFromTarget");
    let session = format!("s-{tab}~2");
    assert_eq!(detached[0]["params"]["sessionId"], session);
    assert!(rig.driver.live.lock().views.is_empty());

    // The next ask starts it again.
    rig.picture(1, None).await;
    let started = rig.browser.sent("Page.startScreencast");
    assert_eq!(started.last().unwrap()["sessionId"], format!("s-{tab}~3"));

    // A stream that stopped leaves nothing behind, however often it starts.
    for _ in 0..3 {
        time::sleep(Live::LINGER + Stream::TICK * 2).await;
        rig.picture(1, None).await;
    }
    time::sleep(Live::LINGER + Stream::TICK * 2).await;
    let cdp = rig.driver.live.lock().cdp().unwrap();
    assert_eq!(cdp.frames_listened(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_frame_too_large_lowers_its_quality_then_its_width() {
    let rig = Rig::new().await;
    rig.browser.make_heavy();

    let framed = rig.picture(1, None).await;
    assert!(framed.data.len() <= FrameOutcome::MAX_FRAME_LEN);
    assert_eq!(jpeg_size(&framed.data).0, 480);
    let started = rig.browser.sent("Page.startScreencast");
    let sizes = started.iter().map(|command| {
        let params = &command["params"];
        (params["quality"].clone(), params["maxWidth"].clone())
    });
    let sizes = sizes.collect::<Vec<_>>();
    let expected = [(70, 640), (50, 640), (30, 640), (15, 640), (15, 480)];
    let expected =
        expected.map(|(quality, width)| (json!(quality), json!(width)));
    assert_eq!(sizes, expected);
}

#[tokio::test(start_paused = true)]
async fn a_first_ask_starts_the_browser_and_restores_the_tab() {
    let rig = Rig::new().await;
    rig.browser.die();

    let framed = rig.picture(1, None).await;
    assert_eq!(rig.browser.starts(), 2);
    assert_eq!(framed.view.host.as_deref(), Some("example.com"));
    assert_eq!(framed.view.title, "Example");

    // A session without a page has no view.
    let computer = rig.computer.clone() as Arc<dyn Machine>;
    let closed = FrameOutcome::Closed {
        why: Driver::NO_PAGE,
    };
    let (viewer, session) = (ViewerId(1), session(2).unwrap());
    let frame = rig.driver.frame(computer, viewer, session, None, 640).await;
    assert_eq!(frame, closed);
}

#[tokio::test(start_paused = true)]
async fn asks_keep_the_browser_open() {
    let rig = Rig::new().await;
    let mut after = None;
    let asking = Instant::now();
    while asking.elapsed() < config().idle + Duration::from_secs(60) {
        if let FrameOutcome::Frame { seq, .. } = rig.frame(1, after, 640).await
        {
            after = Some(seq);
        }
    }
    assert_eq!(rig.browser.closes(), 0);

    time::sleep(config().idle + Duration::from_secs(60)).await;
    assert_eq!(rig.browser.closes(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_second_ask_replaces_the_first() {
    let rig = Rig::new().await;
    let first = rig.picture(1, None).await;

    let asked = Instant::now();
    let replaced = async {
        let replaced = rig.frame(1, Some(first.seq), 640).await;
        (replaced, asked.elapsed())
    };
    let replacing = async {
        time::sleep(Duration::from_secs(1)).await;
        rig.frame(1, Some(first.seq), 640).await
    };
    let ((replaced, took), _) = tokio::join!(replaced, replacing);
    assert!(matches!(replaced, FrameOutcome::Same { .. }));
    assert!(took < Live::WAIT);
}

/// A session's tab takes one hold at a time.
#[tokio::test(start_paused = true)]
async fn a_second_hold_is_refused() {
    let rig = Rig::new().await;
    let session = session(1).unwrap();
    let first = rig.driver.hold(session, ViewerId(1)).unwrap();
    let second = rig.driver.hold(session, ViewerId(2));
    assert_eq!(second.err(), Some(Live::HELD));

    // Once the first is dropped, the next is not.
    drop(first);
    assert!(rig.driver.hold(session, ViewerId(2)).is_ok());
}

/// A hand put on as the one before lets go waits until it has: two hands
/// never send to a tab at once.
#[tokio::test(start_paused = true)]
async fn a_hold_waits_for_the_last_to_let_go() {
    let rig = Rig::new().await;
    let session = session(1).unwrap();
    let first = rig.driver.hold(session, ViewerId(1)).unwrap();
    first.send(vec![key(KeyAct::Down, "Shift", "ShiftLeft")]);
    settle().await;

    let before = rig.browser.methods().len();
    drop(first);
    let second = rig.driver.hold(session, ViewerId(2)).unwrap();
    second.send(vec![key(KeyAct::Down, "a", "KeyA")]);
    settle().await;
    let hands = [
        "Target.attachToTarget",
        "Target.detachFromTarget",
        "Input.dispatchKeyEvent",
    ];
    let methods = rig.browser.methods().split_off(before);
    let methods = methods
        .iter()
        .filter(|method| hands.contains(&method.as_str()));
    assert_eq!(
        methods.collect::<Vec<_>>(),
        [
            "Input.dispatchKeyEvent",
            "Target.detachFromTarget",
            "Target.attachToTarget",
            "Input.dispatchKeyEvent",
        ]
    );
    let keys = rig.sent("Input.dispatchKeyEvent");
    let kinds = keys.iter().map(|key| json!([key["type"], key["key"]]));
    let kinds = kinds.collect::<Vec<_>>();
    assert_eq!(
        kinds,
        [
            json!(["rawKeyDown", "Shift"]),
            json!(["keyUp", "Shift"]),
            json!(["keyDown", "a"]),
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn the_agent_waits_while_a_person_holds_control() {
    let rig = Rig::new().await;
    rig.control(1, true);

    let reading = |said: Arc<Mutex<String>>| {
        let (driver, computer) = (rig.driver.clone(), rig.computer.clone());
        LxTask::spawn_unlogged("read", async move {
            let mut say = |text: &str| said.lock().unwrap().push_str(text);
            let read = driver.read(&*computer, session(1), &mut say).await;
            read.map(|(loaded, _)| loaded.title).map_err(drop)
        })
    };
    let said = Arc::<Mutex<String>>::default();
    let read = reading(said.clone());
    settle().await;
    assert!(!read.is_finished());
    let waiting = config().waiting;
    assert_eq!(*said.lock().unwrap(), format!("{waiting}\n"));
    assert!(rig.view().await.waiting);

    rig.control(1, false);
    assert_eq!(read.await.unwrap(), Ok("Example".to_owned()));
    assert!(!rig.view().await.waiting);

    // A Stop ends the wait.
    rig.control(1, true);
    let read = reading(Arc::default());
    settle().await;
    assert!(rig.view().await.waiting);
    read.abort();
    let _ = read.await;
    assert!(!rig.view().await.waiting);
}

/// A tab is one session's at most, so one person holds its control: another
/// session's switch to it waits for them, then takes it from its session.
#[tokio::test(start_paused = true)]
async fn a_switch_to_a_held_tab_waits_then_takes_it() {
    let rig = Rig::new().await;
    let tabs = rig
        .driver
        .tabs(&*rig.computer, session(1), &mut |_| ())
        .await;
    let tabs = tabs.unwrap();
    let number = tabs.iter().find(|tab| tab.url == URL).unwrap().number;
    rig.control(1, true);

    let (driver, computer) = (rig.driver.clone(), rig.computer.clone());
    let switching = LxTask::spawn_unlogged("switch", async move {
        let switched = driver
            .switch(&*computer, session(2), number, &mut |_| ())
            .await;
        switched.map(|(loaded, _)| loaded.title).map_err(drop)
    });
    settle().await;
    assert!(!switching.is_finished());
    assert!(rig.view().await.waiting);

    rig.control(1, false);
    assert_eq!(switching.await.unwrap(), Ok("Example".to_owned()));
    let read = rig
        .driver
        .read(&*rig.computer, session(1), &mut |_| ())
        .await;
    let why = read.err().unwrap().to_string();
    assert!(why.contains(Driver::NO_TAB), "{why}");

    // Its session now has no tab, so only the switching session's person takes
    // it.
    assert_eq!(rig.control(1, true), Some(Driver::NO_PAGE));
    let taken = rig.driver.hold(session(2).unwrap(), ViewerId(2));
    assert!(taken.is_ok());
    assert_eq!(rig.driver.live.lock().hands.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn input_goes_to_the_tab_in_order() {
    let rig = Rig::new().await;
    // Only the device that holds control sends input.
    rig.input(1, vec![key(KeyAct::Down, "a", "KeyA")]).await;
    rig.control(1, true);
    rig.input(2, vec![key(KeyAct::Down, "a", "KeyA")]).await;
    assert!(rig.sent("Input.dispatchKeyEvent").is_empty());

    let left = PointerButton::Left;
    rig.input(
        1,
        vec![
            pointer(PointerAct::Move, left, 50, BUTTON_Y),
            pointer(PointerAct::Down, left, 50, BUTTON_Y),
            pointer(PointerAct::Up, left, 50, BUTTON_Y),
            // The right button would open the browser's own menu.
            pointer(PointerAct::Down, PointerButton::Right, 50, BUTTON_Y),
            // An up of a button not down, and a point past the viewport.
            pointer(PointerAct::Up, PointerButton::Middle, 50, BUTTON_Y),
            pointer(PointerAct::Move, left, 9000, -5),
            Input::Wheel {
                x: 10,
                y: 10,
                dx: 0,
                dy: 50_000,
            },
        ],
    )
    .await;
    let mouse = rig.sent("Input.dispatchMouseEvent");
    let fields = ["type", "x", "y", "button", "buttons", "clickCount"];
    let shown = mouse.iter().map(|event| {
        Value::Array(fields.map(|field| event[field].clone()).to_vec())
    });
    let shown = shown.collect::<Vec<_>>();
    assert_eq!(
        shown,
        [
            json!(["mouseMoved", 50.0, 45.0, "none", 0, 0]),
            json!(["mousePressed", 50.0, 45.0, "left", 1, 1]),
            json!(["mouseReleased", 50.0, 45.0, "left", 0, 1]),
            json!(["mouseMoved", 640.0, 0.0, "none", 0, 0]),
            json!(["mouseWheel", 10.0, 10.0, "none", 0, 0]),
        ]
    );
    let wheel = mouse.last().unwrap();
    assert_eq!(
        json!([wheel["deltaX"], wheel["deltaY"]]),
        json!([0.0, 10_000.0])
    );

    rig.input(
        1,
        vec![
            key(KeyAct::Down, "a", "KeyA"),
            key(KeyAct::Up, "a", "KeyA"),
            key(KeyAct::Down, "Enter", "Enter"),
            key(KeyAct::Up, "Enter", "Enter"),
            Input::Key {
                act: KeyAct::Down,
                key: "c".to_owned(),
                code: "KeyC".to_owned(),
                ctrl: true,
                shift: false,
                alt: false,
                meta: false,
            },
            // Neither a named key nor a character.
            key(KeyAct::Down, "Dead", "Quote"),
            Input::Text {
                text: "héllo".to_owned(),
            },
        ],
    )
    .await;
    let keys = rig.sent("Input.dispatchKeyEvent");
    let fields = [
        "type",
        "key",
        "code",
        "windowsVirtualKeyCode",
        "text",
        "modifiers",
    ];
    let shown = keys.iter().map(|event| {
        Value::Array(fields.map(|field| event[field].clone()).to_vec())
    });
    let shown = shown.collect::<Vec<_>>();
    assert_eq!(
        shown,
        [
            json!(["keyDown", "a", "KeyA", 65, "a", 0]),
            json!(["keyUp", "a", "KeyA", 65, null, 0]),
            json!(["keyDown", "Enter", "Enter", 13, "\r", 0]),
            json!(["keyUp", "Enter", "Enter", 13, null, 0]),
            json!(["rawKeyDown", "c", "KeyC", 67, null, 2]),
        ]
    );
    let text = rig.sent("Input.insertText");
    assert_eq!(text, [json!({ "text": "héllo" })]);

    // A message's events past the most are dropped.
    let moves = (0..100).map(|x| pointer(PointerAct::Move, left, x, 0));
    rig.input(1, moves.collect()).await;
    let mouse = rig.sent("Input.dispatchMouseEvent");
    assert_eq!(mouse.len(), 5 + Input::MAX_EVENTS);
}

#[tokio::test(start_paused = true)]
async fn input_is_bounded() {
    let rig = Rig::new().await;
    rig.control(1, true);
    let left = PointerButton::Left;
    let mut events = vec![
        Input::Text {
            text: "a".repeat(Input::MAX_TEXT_CHARS + 1),
        },
        Input::Text {
            text: String::new(),
        },
        Input::Pointer {
            act: PointerAct::Down,
            x: 50,
            y: BUTTON_Y,
            button: left,
            clicks: 200,
        },
        Input::Unknown,
    ];
    // More keys held at once than the most.
    let letters = ('a'..='z').map(|letter| {
        let code = format!("Key{}", letter.to_ascii_uppercase());
        key(KeyAct::Down, &letter.to_string(), &code)
    });
    events.extend(letters);
    rig.input(1, events).await;
    assert!(rig.sent("Input.insertText").is_empty());
    let mouse = rig.sent("Input.dispatchMouseEvent");
    assert_eq!(mouse[0]["clickCount"], 3);
    let keys = rig.sent("Input.dispatchKeyEvent");
    assert_eq!(keys.len(), Hand::MAX_KEYS);

    // A device's input goes no faster than its rate.
    let moves = || {
        let moves = (0..64).map(|x| pointer(PointerAct::Move, left, x, 0));
        moves.collect::<Vec<_>>()
    };
    for _ in 0..10 {
        rig.holder.input(1, moves());
    }
    settle().await;
    let moved = rig.sent("Input.dispatchMouseEvent").len() - 1;
    assert_eq!(moved, Live::INPUT_RATE as usize);
}

#[tokio::test(start_paused = true)]
async fn an_ask_while_a_call_holds_the_browser_is_answered() {
    let rig = Rig::new().await;
    // As a call that waits on a slow page holds it.
    let held = rig.driver.state.clone().lock_owned().await;
    let asked = Instant::now();
    let framed = rig.picture(1, None).await;
    assert!(asked.elapsed() < Duration::from_secs(1));
    assert_eq!(framed.view.title, "Example");
    drop(held);
}

#[tokio::test(start_paused = true)]
async fn an_ask_during_a_sessions_first_open_waits_for_its_tab() {
    let rig = Rig::new().await;
    let computer = rig.computer.clone() as Arc<dyn Machine>;
    let (viewer, second) = (ViewerId(1), session(2).unwrap());
    let frame = || {
        rig.driver
            .frame(computer.clone(), viewer, second, None, 640)
    };
    // Session 2's first open waits its turn while another call holds the
    // browser, then opens the session's tab.
    let held = rig.driver.state.clone().lock_owned().await;
    let url = Url::parse(HELP).unwrap();
    let opening = async {
        let say = &mut |_: &str| ();
        rig.driver.open(&*rig.computer, session(2), &url, say).await
    };
    let releasing = async {
        time::sleep(Duration::from_secs(1)).await;
        drop(held);
    };
    let (opened, framed, ()) = tokio::join!(opening, frame(), releasing);
    opened.unwrap();
    assert!(matches!(framed, FrameOutcome::Frame { .. }));

    let FrameOutcome::Frame { view, .. } = frame().await else {
        panic!("No picture");
    };
    assert_eq!(view.title, "Help");
}

#[tokio::test(start_paused = true)]
async fn an_ask_during_a_first_call_that_fails_waits_then_closes() {
    let rig = Rig::new().await;
    let computer = rig.computer.clone() as Arc<dyn Machine>;
    let (viewer, second) = (ViewerId(1), session(2).unwrap());
    let frame = || {
        rig.driver
            .frame(computer.clone(), viewer, second, None, 640)
    };
    // Session 2's first call, a read of the tab it doesn't have, waits its turn
    // past the ask's bound.
    let held = rig.driver.state.clone().lock_owned().await;
    let reading = async {
        let say = &mut |_: &str| ();
        rig.driver.read(&*rig.computer, session(2), say).await
    };
    let asking = async {
        let asked = Instant::now();
        let same = frame().await;
        assert!(asked.elapsed() >= Live::WAIT);
        drop(held);
        same
    };
    let (read, same) = tokio::join!(reading, asking);
    assert!(read.is_err());
    let view = ViewState {
        host: None,
        title: String::new(),
        waiting: false,
    };
    assert_eq!(same, FrameOutcome::Same { view });

    // With no call of the session's under way, an ask is closed at once.
    let asked = Instant::now();
    let closed = FrameOutcome::Closed {
        why: Driver::NO_PAGE,
    };
    assert_eq!(frame().await, closed);
    assert!(asked.elapsed() < Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn references_go_stale_after_input() {
    let rig = Rig::new().await;
    let read = rig
        .driver
        .read(&*rig.computer, session(1), &mut |_| ())
        .await;
    let button = reference(&read.unwrap().0.text.view(View::Full), "Buy");
    let click = || Act::Click {
        reference: button.clone(),
    };
    rig.control(1, true);
    let moved = pointer(PointerAct::Move, PointerButton::Left, 1, 1);
    rig.input(1, vec![moved]).await;
    rig.control(1, false);

    let computer = &*rig.computer;
    let act = rig
        .driver
        .act(computer, session(1), click(), &mut |_| ())
        .await;
    let Err(error) = act else {
        panic!("Acted on a stale reference");
    };
    assert!(error.to_string().contains("changed"), "{error}");

    // A read makes them good again.
    rig.driver
        .read(&*rig.computer, session(1), &mut |_| ())
        .await
        .unwrap();
    let act = rig
        .driver
        .act(computer, session(1), click(), &mut |_| ())
        .await;
    act.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_call_waits_while_the_screen_is_held_until_its_time() {
    let rig = Rig::new().await;
    let lapses = Instant::now() + Duration::from_secs(30);
    rig.driver.hold_screen(Some(lapses));

    let said = Arc::<Mutex<String>>::default();
    let read = rig.reading(1, said.clone());
    settle().await;
    assert!(!read.is_finished());
    assert!(rig.view().await.waiting);

    // It goes on at the hold's time, with no further word of its caller's.
    assert_eq!(read.await.unwrap(), Ok("Example".to_owned()));
    assert!(Instant::now() >= lapses);
    assert!(lapses.elapsed() < Duration::from_secs(1));
    let waiting = config().waiting;
    assert_eq!(*said.lock().unwrap(), format!("{waiting}\n"));
    assert!(!rig.view().await.waiting);
}

#[tokio::test(start_paused = true)]
async fn a_release_of_the_screen_lets_a_waiting_call_go_at_once() {
    let rig = Rig::new().await;
    let lapses = Instant::now() + Duration::from_secs(60);
    rig.driver.hold_screen(Some(lapses));
    let read = rig.reading(1, Arc::default());
    settle().await;
    assert!(!read.is_finished());

    let released = Instant::now();
    rig.driver.hold_screen(None);
    assert_eq!(read.await.unwrap(), Ok("Example".to_owned()));
    assert!(released.elapsed() < Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn a_later_time_extends_the_screens_hold_and_an_earlier_shortens_it() {
    let rig = Rig::new().await;
    let start = Instant::now();
    let at = |secs: u64| start + Duration::from_secs(secs);
    rig.driver.hold_screen(Some(at(10)));
    let read = rig.reading(1, Arc::default());
    settle().await;

    rig.driver.hold_screen(Some(at(30)));
    time::sleep_until(at(20)).await;
    assert!(!read.is_finished());

    rig.driver.hold_screen(Some(at(25)));
    assert_eq!(read.await.unwrap(), Ok("Example".to_owned()));
    let went = start.elapsed();
    let lapsed = Duration::from_secs(25)..Duration::from_secs(26);
    assert!(lapsed.contains(&went), "{went:?}");
}

/// A call that waits its turn for the driver's lock as the screen is taken
/// waits for the hold once it has the lock.
#[tokio::test(start_paused = true)]
async fn a_call_queued_as_the_screen_is_taken_waits_for_the_hold() {
    let rig = Rig::new().await;
    rig.browser.set_arrival(Arrival::Loading);
    let settling = rig.settling(Duration::from_secs(5));
    settle().await;
    // The read waits its turn for the lock, which the settle holds.
    let said = Arc::<Mutex<String>>::default();
    let read = rig.reading(1, said.clone());
    settle().await;
    assert!(said.lock().unwrap().is_empty());

    let lapses = Instant::now() + Duration::from_secs(30);
    rig.driver.hold_screen(Some(lapses));
    settling.await.unwrap();
    rig.browser.finish_loading();
    settle().await;
    assert!(!read.is_finished());
    assert!(rig.view().await.waiting);
    let waiting = config().waiting;
    assert_eq!(*said.lock().unwrap(), format!("{waiting}\n"));

    assert_eq!(read.await.unwrap(), Ok("Example".to_owned()));
    assert!(Instant::now() >= lapses);
}

#[tokio::test(start_paused = true)]
async fn a_call_under_way_as_the_screen_is_taken_ends() {
    let rig = Rig::new().await;
    rig.browser.set_arrival(Arrival::Loading);
    let settling = rig.settling(Duration::from_secs(5));
    settle().await;

    let lapses = Instant::now() + Duration::from_secs(30);
    rig.driver.hold_screen(Some(lapses));
    settling.await.unwrap();
    assert!(Instant::now() < lapses);
}

/// After a hold of the screen, no call having waited for it, every tab's
/// references are stale, as the person's input may have changed any page.
#[tokio::test(start_paused = true)]
async fn references_go_stale_after_a_hold_of_the_screen() {
    let rig = Rig::new().await;
    let url = Url::parse(HELP).unwrap();
    let say = &mut |_: &str| ();
    let opened = rig.driver.open(&*rig.computer, session(2), &url, say).await;
    opened.unwrap();
    let (one, two) = (rig.button(1).await, rig.button(2).await);

    rig.driver
        .hold_screen(Some(Instant::now() + Duration::from_secs(10)));
    time::sleep(Duration::from_secs(20)).await;
    let why = rig.click(1, &one).await.unwrap_err();
    assert!(why.contains("changed"), "{why}");
    // The other session's tab too, though the call before took the mark.
    let why = rig.click(2, &two).await.unwrap_err();
    assert!(why.contains("changed"), "{why}");

    // A read makes them good again, and a release with no hold leaves no
    // mark.
    let (one, two) = (rig.button(1).await, rig.button(2).await);
    rig.driver.hold_screen(None);
    rig.click(1, &one).await.unwrap();
    rig.click(2, &two).await.unwrap();
}

/// A read under way as the screen is taken ends during the hold, and the
/// person's input may come after it: its references are stale after the
/// hold.
#[tokio::test(start_paused = true)]
async fn a_read_that_ends_while_the_screen_is_held_goes_stale() {
    let rig = Rig::new().await;
    rig.browser.set_arrival(Arrival::Loading);
    let settling = rig.settling(Duration::from_secs(10));
    settle().await;

    let lapses = Instant::now() + Duration::from_secs(30);
    rig.driver.hold_screen(Some(lapses));
    rig.browser.finish_loading();
    let lines = settling.await.unwrap();
    assert!(Instant::now() < lapses);

    let button = reference(&lines, "Buy");
    time::sleep_until(lapses).await;
    let why = rig.click(1, &button).await.unwrap_err();
    assert!(why.contains("changed"), "{why}");
}

/// A call says it waits once, though it waits for the screen, then for the
/// driver's lock, then for a hand put on its tab meanwhile.
#[tokio::test(start_paused = true)]
async fn a_call_that_waits_for_the_screen_then_a_hand_says_so_once() {
    let rig = Rig::new().await;
    // As a call that waits on a slow page holds it.
    let held = rig.driver.state.clone().lock_owned().await;
    let lapses = Instant::now() + Duration::from_secs(10);
    rig.driver.hold_screen(Some(lapses));
    let said = Arc::<Mutex<String>>::default();
    let read = rig.reading(1, said.clone());

    time::sleep_until(lapses + Duration::from_secs(1)).await;
    rig.control(1, true);
    drop(held);
    settle().await;
    assert!(!read.is_finished());
    assert!(rig.view().await.waiting);

    rig.control(1, false);
    assert_eq!(read.await.unwrap(), Ok("Example".to_owned()));
    let waiting = config().waiting;
    assert_eq!(*said.lock().unwrap(), format!("{waiting}\n"));
}

#[tokio::test(start_paused = true)]
async fn has_tab_the_view_and_a_hand_dont_wait_for_the_screen() {
    let rig = Rig::new().await;
    let lapses = Instant::now() + Duration::from_secs(60);
    rig.driver.hold_screen(Some(lapses));
    let computer = &*rig.computer;
    let has_tab = async || {
        let say = &mut |_: &str| ();
        rig.driver.has_tab(computer, session(1), say).await.unwrap()
    };
    assert!(has_tab().await);
    rig.picture(1, None).await;
    assert_eq!(rig.control(1, true), None);
    rig.input(1, vec![key(KeyAct::Down, "a", "KeyA")]).await;
    assert_eq!(rig.sent("Input.dispatchKeyEvent").len(), 1);
    assert!(Instant::now() < lapses);

    // Nor do `has_tab` and the view take the mark the hold leaves.
    rig.control(1, false);
    time::sleep_until(lapses).await;
    assert!(has_tab().await);
    rig.picture(1, None).await;
    assert!(rig.driver.live.lock().screen.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_held_screen_keeps_the_browser_open() {
    let rig = Rig::new().await;
    let idle = config().idle;
    // Past the idle close the opening call armed.
    let lapses = Instant::now() + idle + Duration::from_secs(60);
    rig.driver.hold_screen(Some(lapses));
    time::sleep_until(lapses + idle - Duration::from_secs(1)).await;
    assert_eq!(rig.browser.closes(), 0);

    time::sleep(Duration::from_secs(2)).await;
    assert_eq!(rig.browser.closes(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_persons_click_does_as_the_agents_does() {
    let rig = Rig::new().await;
    let tab = rig.tab();
    let click = || {
        let left = PointerButton::Left;
        vec![
            pointer(PointerAct::Down, left, 50, BUTTON_Y),
            pointer(PointerAct::Up, left, 50, BUTTON_Y),
        ]
    };
    rig.control(1, true);
    settle().await;
    // The file chooser is caught in the hand's session, so no window opens.
    let caught = rig.browser.sent("Page.setInterceptFileChooserDialog");
    let caught = caught.last().unwrap();
    assert!(caught["sessionId"].as_str().unwrap().contains('~'));
    assert_eq!(caught["params"]["enabled"], true);

    // A dialog is answered, and a download canceled, as between calls.
    let dialog = Reaction::Dialog("alert".to_owned(), "Hello".to_owned());
    let download = Reaction::Download("report.pdf".to_owned());
    rig.browser.on_click(2, vec![dialog, download]);
    rig.input(1, click()).await;
    assert_eq!(rig.sent("Page.handleJavaScriptDialog").len(), 1);
    assert_eq!(rig.browser.download_behavior(), "deny");
    assert_eq!(rig.browser.canceled().len(), 1);

    // A new tab is the session's: the view and the hand follow it.
    rig.browser
        .on_click(2, vec![Reaction::NewTab(HELP.to_owned())]);
    rig.input(1, click()).await;
    let opened = rig.tab();
    assert_ne!(opened, tab);
    let framed = rig.picture(1, None).await;
    assert_eq!(framed.view.title, "Help");
    let on_opened = |command: &Value| {
        let session = command["sessionId"].as_str().unwrap();
        session.split('~').next() == Some(&format!("s-{opened}"))
    };
    let started = rig.browser.sent("Page.startScreencast");
    assert!(on_opened(started.last().unwrap()));
    rig.input(1, vec![key(KeyAct::Down, "a", "KeyA")]).await;
    let keys = rig.browser.sent("Input.dispatchKeyEvent");
    assert!(on_opened(keys.last().unwrap()));

    // Once it closes, the session is back on the tab that opened it.
    rig.browser.close_tab(opened.as_str());
    settle().await;
    assert_eq!(rig.tab(), tab);

    // The agent's next call takes the tab a click opened as the session's.
    rig.input(1, click()).await;
    assert_ne!(rig.tab(), tab);
    rig.control(1, false);
    let read = rig
        .driver
        .read(&*rig.computer, session(1), &mut |_| ())
        .await;
    assert_eq!(read.unwrap().0.title, "Help");
}

/// A press on a list focuses it rather than opening it: its list would be
/// a window of the browser's own, which no picture shows. While it has the
/// focus, the keys that would open it are dropped, and the others choose.
#[tokio::test(start_paused = true)]
async fn a_persons_press_on_a_list_focuses_it() {
    let rig = Rig::new().await;
    let list = "https://example.com/list";
    let nodes = vec![
        node(1, "RootWebArea", "List", &[2, 3]),
        node(2, "combobox", "Pick", &[]),
        node(3, "button", "Buy", &[]),
    ];
    let site = Site {
        title: "List".to_owned(),
        nodes: Value::Array(nodes),
    };
    rig.browser.serve(list, site);
    let url = Url::parse(list).unwrap();
    let say = &mut |_: &str| ();
    let opened = rig.driver.open(&*rig.computer, session(1), &url, say).await;
    opened.unwrap();
    rig.control(1, true);
    let press = |y| {
        let left = PointerButton::Left;
        vec![
            pointer(PointerAct::Down, left, 50, y),
            pointer(PointerAct::Up, left, 50, y),
        ]
    };
    let tap = |name: &str, code: &str| {
        vec![key(KeyAct::Down, name, code), key(KeyAct::Up, name, code)]
    };
    let pressed = || rig.sent("Input.dispatchMouseEvent").len();
    let keyed = || rig.sent("Input.dispatchKeyEvent").len();

    // The list, element 2, is focused, not pressed.
    rig.input(1, press(BUTTON_Y)).await;
    assert_eq!(pressed(), 0);
    let focused = rig.sent("DOM.focus");
    assert_eq!(focused.last().unwrap()["backendNodeId"], 2);

    // Space, Enter, F4 and Alt with an arrow would open it; an arrow alone
    // chooses.
    let mut alt_down = key(KeyAct::Down, "ArrowDown", "ArrowDown");
    if let Input::Key { alt, .. } = &mut alt_down {
        *alt = true;
    }
    let openers = [tap(" ", "Space"), tap("Enter", "Enter"), tap("F4", "F4")];
    rig.input(1, [openers.concat(), vec![alt_down]].concat())
        .await;
    assert_eq!(keyed(), 0);
    rig.input(1, tap("ArrowDown", "ArrowDown")).await;
    assert_eq!(keyed(), 2);

    // A press elsewhere is pressed, and then Space goes on.
    rig.input(1, press(BUTTON_Y + 20)).await;
    assert_eq!(pressed(), 2);
    rig.input(1, tap(" ", "Space")).await;
    assert_eq!(keyed(), 4);
}

#[tokio::test]
async fn a_persons_press_on_a_list_far_down_focuses_it() {
    let rig = Rig::new().await;
    let list = "https://example.com/list";
    let nodes = vec![
        node(1, "RootWebArea", "List", &[2, 40]),
        node(2, "button", "Buy", &[]),
        node(40, "combobox", "Pick", &[]),
    ];
    let site = Site {
        title: "List".to_owned(),
        nodes: Value::Array(nodes),
    };
    rig.browser.serve(list, site);
    let url = Url::parse(list).unwrap();
    let say = &mut |_: &str| ();
    let opened = rig.driver.open(&*rig.computer, session(1), &url, say).await;
    opened.unwrap();
    rig.control(1, true);

    // The list's row, 800 down, shows 200 down the viewport.
    rig.browser.scroll(&rig.tab(), 605);
    let left = PointerButton::Left;
    let press = vec![
        pointer(PointerAct::Down, left, 50, 200),
        pointer(PointerAct::Up, left, 50, 200),
    ];
    rig.input(1, press).await;
    assert_eq!(rig.sent("Input.dispatchMouseEvent").len(), 0);
    let focused = rig.sent("DOM.focus");
    assert_eq!(focused.last().unwrap()["backendNodeId"], 40);
}

#[test]
fn keys_map_as_a_keyboard_does() {
    let mapped = |key: &str, code: &str, typing: bool| {
        Key::new(key, code, typing)
            .map(|key| (key.key, key.code, key.number, key.text))
    };
    let typed = |key: &'static str,
                 code: &'static str,
                 number: u32,
                 text: Option<&'static str>| {
        Some((
            Cow::Borrowed(key),
            Cow::Borrowed(code),
            number,
            text.map(Cow::Borrowed),
        ))
    };
    assert_eq!(mapped("a", "KeyA", true), typed("a", "KeyA", 65, Some("a")));
    assert_eq!(mapped("A", "KeyA", true), typed("A", "KeyA", 65, Some("A")));
    assert_eq!(mapped("a", "KeyA", false), typed("a", "KeyA", 65, None));
    assert_eq!(
        mapped("1", "Numpad1", true),
        typed("1", "Numpad1", 97, Some("1"))
    );
    assert_eq!(
        mapped(";", "Semicolon", true),
        typed(";", "Semicolon", 186, Some(";"))
    );
    assert_eq!(mapped("é", "", true), typed("é", "", 0, Some("é")));
    // A code the table doesn't know is left out.
    assert_eq!(mapped("q", "Nonsense", true), typed("q", "", 81, Some("q")));
    assert_eq!(
        mapped("Enter", "NumpadEnter", true),
        typed("Enter", "NumpadEnter", 13, Some("\r"))
    );
    assert_eq!(
        mapped("ArrowUp", "ArrowUp", true),
        typed("ArrowUp", "ArrowUp", 38, None)
    );
    assert_eq!(mapped("Dead", "Quote", true), None);
    assert_eq!(mapped("\u{7f}", "Delete", true), None);
    assert_eq!(mapped("", "", true), None);
}

/// The live view of a real browser, on pages served here: what devices are
/// shown, and what a person's input does. Runs only where
/// `LEXE_CLOUD_BROWSER` names a browser ([`Real::COMMAND_VAR`]), and prints
/// what it measured.
#[tokio::test]
#[ignore]
async fn a_real_browser_is_seen_and_handled() {
    if env::var(Real::COMMAND_VAR).is_err() {
        let var = Real::COMMAND_VAR;
        println!("Skipped: {var} names no browser");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let real = Real::new(home.path()).await;
    let second = Duration::from_secs(1);

    // A page that changes shows as it does, 5 pictures a second at most.
    real.open(1, "/clock").await;
    let seen = real.watch(1, 1, 640, 3 * second).await;
    Real::summary("clock", &seen);
    assert!(seen.len() >= 5, "{}", seen.len());
    assert!(seen.len() <= 17, "{}", seen.len());
    assert!(seen.iter().all(|seen| seen.size.0 <= 640));

    // A still page brings a picture as it loads, then none.
    real.open(1, "/still").await;
    let seen = real.watch(1, 1, 640, 12 * second).await;
    Real::summary("still", &seen);
    assert!(seen.last().unwrap().len == 0, "No `same`");

    // The stream stops soon after the last ask.
    time::sleep(Live::LINGER + 2 * Stream::TICK).await;
    assert!(real.driver.live.lock().views.is_empty());

    // An ask while a call waits for a slow page is answered.
    let asking = async {
        time::sleep(second / 2).await;
        let asked = Instant::now();
        let seen = real.watch(1, 1, 640, Duration::ZERO).await;
        (seen, asked.elapsed())
    };
    let ((seen, took), ()) = tokio::join!(asking, real.open(1, "/slow"));
    println!("ask during a call: answered in {took:?}");
    assert!(seen[0].len > 0, "{seen:?}");
    assert!(took < 2 * second, "{took:?}");

    // A page of noise stays within the bound, at the widest asked.
    real.open(1, "/noise").await;
    let seen = real.watch(1, 1, 1600, 5 * second).await;
    Real::summary("noise", &seen);
    let framed = seen.iter().filter(|seen| seen.len > 0);
    let max_len = FrameOutcome::MAX_FRAME_LEN;
    assert!(framed.clone().all(|seen| seen.len <= max_len));
    assert!(framed.clone().count() >= 3, "{seen:?}");

    // A person's click and typing land in a form.
    real.open(1, "/form").await;
    assert_eq!(real.control(1, true), None);
    let typed = vec![
        Input::Text {
            text: "Quokk".to_owned(),
        },
        key(KeyAct::Down, "a", "KeyA"),
        key(KeyAct::Up, "a", "KeyA"),
    ];
    real.input(Real::click(Real::ROWS[0])).await;
    real.input(typed).await;
    real.input(Real::click(Real::ROWS[1])).await;
    real.control(1, false);
    let lines = real.read(1).await;
    assert!(
        lines.iter().any(|line| line.contains("Sent Quokka")),
        "{lines:?}"
    );

    // A secret typed into that plain field reads as a password's.
    let field = lines.iter().find(|line| line.contains("textbox \"Name\""));
    let (_, reference) = field.unwrap().rsplit_once('[').unwrap();
    let secret = Guarded::new("k7q-Quokka-secret".to_owned(), Anywhere);
    let act = Act::Type {
        reference: reference.trim_end_matches(']').to_owned(),
        text: Typed::Guarded(secret),
        enter: false,
    };
    let say = &mut |_: &str| ();
    let computer = &*real.computer;
    let typed = real.driver.act(computer, session(1), act, say).await;
    let Shown::Changed { changed, .. } = typed.unwrap().shown else {
        panic!("Another page");
    };
    let line = changed.iter().find(|(_, line)| line.contains("\"Name\""));
    assert!(line.unwrap().1.contains(" password "), "{changed:?}");
    let shown = |line: &str| line.contains("k7q");
    assert!(!changed.iter().any(|(_, line)| shown(line)), "{changed:?}");
    let lines = real.read(1).await;
    assert!(!lines.iter().any(|line| shown(line)), "{lines:?}");

    // A person's click on a file chooser, a dialog and a download opens no
    // window, and the page goes on.
    real.open(1, "/links").await;
    let windows = Real::windows();
    real.control(1, true);
    real.input(Real::click(Real::ROWS[3])).await;
    real.input(Real::click(Real::ROWS[1])).await;
    real.input(Real::click(Real::ROWS[2])).await;
    settle().await;
    let now = Real::windows();
    let opened = now.difference(&windows).collect::<Vec<_>>();
    let before = windows.len();
    println!("windows: {before} before, then opened {opened:?}");
    real.control(1, false);
    let lines = real.read(1).await;
    assert!(
        lines.iter().any(|line| line.contains("Alerted")),
        "{lines:?}"
    );
    let downloads = home.path().join("Downloads");
    let downloaded = fs::read_dir(&downloads).into_iter().flatten();
    assert_eq!(downloaded.count(), 0);

    // A press on a list focuses it, and opens no window, nor does Space;
    // an arrow then chooses.
    let windows = Real::windows();
    real.control(1, true);
    real.input(Real::click(Real::ROWS[5])).await;
    let tap = |name: &str, code: &str| {
        vec![key(KeyAct::Down, name, code), key(KeyAct::Up, name, code)]
    };
    real.input(tap(" ", "Space")).await;
    real.input(tap("ArrowDown", "ArrowDown")).await;
    settle().await;
    let opened = Real::windows().difference(&windows).count();
    println!("select: opened {opened} windows");
    assert_eq!(opened, 0);
    real.control(1, false);
    let lines = real.read(1).await;
    assert!(
        lines.iter().any(|line| line.contains("Picked Two")),
        "{lines:?}"
    );

    // A tab a person's click opens is the session's, and the view follows it.
    let tab = real.driver.live.tab(session(1));
    real.control(1, true);
    real.input(Real::click(Real::ROWS[0])).await;
    settle().await;
    assert_ne!(real.driver.live.tab(session(1)), tab);
    let seen = real.watch(1, 1, 640, Duration::ZERO).await;
    assert_eq!(seen[0].title, "Still");
    real.control(1, false);
    assert_eq!(real.read(1).await[0], "Still");

    // A press on a list far down a page, which shows it scrolled,
    // focuses it too.
    real.open(1, "/far-list").await;
    let windows = Real::windows();
    real.control(1, true);
    real.input(Real::click(Real::ROWS[5])).await;
    real.input(tap(" ", "Space")).await;
    real.input(tap("ArrowDown", "ArrowDown")).await;
    settle().await;
    let opened = Real::windows().difference(&windows).count();
    println!("far select: opened {opened} windows");
    assert_eq!(opened, 0);
    real.control(1, false);
    let lines = real.read(1).await;
    assert!(
        lines.iter().any(|line| line.contains("Picked Two")),
        "{lines:?}"
    );

    // Two sessions watched at once: each stream brings its tab to the front.
    real.open(1, "/clock").await;
    real.open(2, "/clock").await;
    let (one, two) = tokio::join!(
        real.watch(1, 1, 640, 4 * second),
        real.watch(2, 2, 640, 4 * second),
    );
    Real::summary("two tabs, chat 1", &one);
    Real::summary("two tabs, chat 2", &two);

    // The same, with session 3's tab in a window of its own.
    let cdp = real.driver.live.lock().cdp().unwrap();
    let url = format!("{}/clock?window", real.site);
    let window = CreateWindow {
        url,
        new_window: true,
    };
    cdp.call(None, &window).await.unwrap();
    let say = &mut |_: &str| ();
    let computer = &*real.computer;
    let tabs = real.driver.tabs(computer, session(3), say).await.unwrap();
    let tab = tabs.iter().find(|tab| tab.url.contains("window")).unwrap();
    let number = tab.number;
    real.driver
        .switch(computer, session(3), number, say)
        .await
        .unwrap();
    let (one, three) = tokio::join!(
        real.watch(1, 1, 640, 4 * second),
        real.watch(3, 3, 640, 4 * second),
    );
    Real::summary("two windows, chat 1", &one);
    Real::summary("two windows, chat 3", &three);
}

/// Session `n`, by its root.
fn session(n: u8) -> Option<Session> {
    Some(Session::new(&[n; 16]).unwrap())
}

/// A page titled `title` with a button, "Buy", and a link, "Help".
fn page(title: &str) -> Site {
    let nodes = vec![
        node(1, "RootWebArea", title, &[2, 3]),
        node(2, "button", "Buy", &[]),
        node(3, "link", "Help", &[]),
    ];
    Site {
        title: title.to_owned(),
        nodes: Value::Array(nodes),
    }
}

fn pointer(act: PointerAct, button: PointerButton, x: i32, y: i32) -> Input {
    Input::Pointer {
        act,
        x,
        y,
        button,
        clicks: 1,
    }
}

fn key(act: KeyAct, key: &str, code: &str) -> Input {
    Input::Key {
        act,
        key: key.to_owned(),
        code: code.to_owned(),
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    }
}

/// The reference of the line of `lines` that holds `thing`.
fn reference(lines: &[String], thing: &str) -> String {
    let line = lines.iter().find(|line| line.contains(thing)).unwrap();
    let (_, rest) = line.split_once("[").unwrap();
    let (reference, _) = rest.split_once(']').unwrap();
    reference.to_owned()
}

fn jpeg_size(jpeg: &[u8]) -> (u32, u32) {
    let reader = ImageReader::with_format(Cursor::new(jpeg), ImageFormat::Jpeg);
    reader.into_dimensions().unwrap()
}

/// Lets what was sent land.
async fn settle() {
    time::sleep(Duration::from_secs(1)).await;
}

/// A driver of a real browser, on a computer here, with [`Real::site`].
struct Real {
    driver: Arc<Driver>,
    computer: Arc<dyn Machine>,
    holder: Holder,
    site: String,
}

/// This computer, as the browser's, with `home` as its home directory.
struct LocalMachine {
    home: PathBuf,
}

/// A picture a device was shown, or `same` (`len` 0).
#[derive(Debug)]
struct Seen {
    len: usize,
    size: (u32, u32),
    viewport: (u32, u32),
    title: String,
    at: Duration,
}

/// `Target.createTarget`, of a tab in a window of its own.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateWindow {
    url: String,
    new_window: bool,
}

impl Command for CreateWindow {
    const METHOD: &'static str = "Target.createTarget";
    type Returns = target::Created;
}

impl Real {
    /// The middle of each row of [`Real::serve`]'s pages, in CSS pixels.
    const ROWS: [i32; 6] = [30, 90, 150, 210, 270, 330];
    /// The browser's command, and its display if not `:1`.
    const COMMAND_VAR: &str = "LEXE_CLOUD_BROWSER";
    const DISPLAY_VAR: &str = "LEXE_CLOUD_BROWSER_DISPLAY";

    /// A real browser's driver, on a computer whose home is `home`.
    async fn new(home: &Path) -> Self {
        let site = Self::serve().await;
        let computer = LocalMachine {
            home: home.to_owned(),
        };
        Self {
            driver: Arc::new(Driver::new(Config {
                command: env::var(Self::COMMAND_VAR).unwrap(),
                display: Self::display(),
                ..config()
            })),
            computer: Arc::new(computer),
            holder: Holder::default(),
            site,
        }
    }

    /// Serves the test's pages, and answers their site.
    async fn serve() -> String {
        // Each control fills a row, 300 by 40 pixels, of [`Self::ROWS`].
        let rows = "<style>body { margin: 0; font: 20px sans-serif } \
                    .row { position: absolute; left: 10px; width: 300px; \
                    height: 40px }</style>";
        let row = |n: usize| {
            let top = n * 60 + 10;
            format!("class=row style=\"top: {top}px\"")
        };
        let clock = "<title>Clock</title><p id=t></p><script>\
                     setInterval(() => t.textContent = Date.now(), 50)\
                     </script>";
        let still = "<title>Still</title><p>Still.</p>";
        let noise = "<title>Noise</title><style>body { margin: 0 }</style>\
                     <canvas id=c></canvas><script>\
                     c.width = innerWidth; c.height = innerHeight; \
                     const x = c.getContext('2d'); function draw() { \
                     const d = x.createImageData(c.width, c.height); \
                     const u = new Uint32Array(d.data.buffer); \
                     for (let i = 0; i < u.length; i++) \
                     u[i] = (Math.random() * 0x1000000) | 0xff000000; \
                     x.putImageData(d, 0, 0); requestAnimationFrame(draw) } \
                     draw()</script>";
        let [first, second, third, fourth, fifth, sixth] =
            [0, 1, 2, 3, 4, 5].map(row);
        let form = format!(
            "<title>Form</title>{rows}<input id=who aria-label=Name {first}>\
             <button {second} onclick=\"out.textContent = 'Sent ' + \
             who.value\">Send</button><p id=out {third}>Waiting</p>"
        );
        let links = format!(
            "<title>Links</title>{rows}<a href=/still target=_blank {first}>\
             New tab</a><button {second} onclick=\"alert('Hi'); \
             said.textContent = 'Alerted'\">Alert</button><a href=/file \
             {third}>Notes</a><input type=file aria-label=File {fourth}>\
             <p id=said {fifth}>Quiet</p><select aria-label=Pick {sixth} \
             onchange=\"said.textContent = 'Picked ' + this.value\">\
             <option>One<option>Two</select>"
        );
        // A list 2000 pixels down, on row 6 once the page has scrolled.
        let far = 2000 + 5 * 60 + 10;
        let far_list = format!(
            "<title>Far list</title>{rows}<div style=\"height: 4000px\">\
             </div><p id=said>Quiet</p><select aria-label=Pick class=row \
             style=\"top: {far}px\" onchange=\"said.textContent = \
             'Picked ' + this.value\"><option>One<option>Two</select>\
             <script>scrollTo(0, 2000)</script>"
        );
        let attachment = [(header::CONTENT_DISPOSITION, "attachment")];
        let router = Router::new()
            .route("/clock", get(Html(clock)))
            .route("/far-list", get(Html(far_list)))
            .route("/still", get(Html(still)))
            .route("/noise", get(Html(noise)))
            .route("/form", get(Html(form)))
            .route("/links", get(Html(links)))
            .route("/file", get((attachment, "Notes.")))
            .route(
                "/slow",
                get(|| async {
                    time::sleep(Duration::from_secs(3)).await;
                    Html("<title>Slow</title><p>Slow.</p>")
                }),
            );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let serving = async move { axum::serve(listener, router).await };
        LxTask::spawn_unlogged("site server", serving).detach();
        format!("http://{addr}")
    }

    /// Opens `path` of the site in session `n`'s tab.
    async fn open(&self, n: u8, path: &str) {
        let url = Url::parse(&format!("{}{path}", self.site)).unwrap();
        let computer = &*self.computer;
        let say = &mut |_: &str| ();
        self.driver
            .open(computer, session(n), &url, say)
            .await
            .unwrap();
    }

    /// Session `n`'s page as lines: its title, then its text.
    async fn read(&self, n: u8) -> Vec<String> {
        let computer = &*self.computer;
        let say = &mut |_: &str| ();
        let read = self.driver.read(computer, session(n), say).await;
        let (loaded, _) = read.unwrap();
        let lines = loaded.text.view(View::Full);
        [loaded.title].into_iter().chain(lines).collect()
    }

    /// Why `client`'s take of session 1's tab was refused, if it was.
    fn control(&self, client: u64, take: bool) -> Option<&'static str> {
        self.holder.control(&self.driver, client, take)
    }

    /// Sends `events` from device 1 to session 1's tab, and lets them land.
    async fn input(&self, events: Vec<Input>) {
        self.holder.input(1, events);
        settle().await;
    }

    /// Asks for session `n`'s pictures as device `client` for `length`, and
    /// at least once, each once it has the last.
    async fn watch(
        &self,
        client: u64,
        n: u8,
        width: u32,
        length: Duration,
    ) -> Vec<Seen> {
        let start = Instant::now();
        let mut after = None;
        let mut seen = Vec::new();
        let (viewer, session) = (ViewerId(client), session(n).unwrap());
        loop {
            let computer = self.computer.clone();
            let frame =
                self.driver.frame(computer, viewer, session, after, width);
            let one = match frame.await {
                FrameOutcome::Frame {
                    seq,
                    data,
                    width,
                    height,
                    view,
                } => {
                    after = Some(seq);
                    Seen {
                        len: data.len(),
                        size: jpeg_size(&data),
                        viewport: (width, height),
                        title: view.title,
                        at: start.elapsed(),
                    }
                }
                FrameOutcome::Same { view } => Seen {
                    len: 0,
                    size: (0, 0),
                    viewport: (0, 0),
                    title: view.title,
                    at: start.elapsed(),
                },
                outcome => panic!("{outcome:?}"),
            };
            seen.push(one);
            if start.elapsed() >= length {
                return seen;
            }
        }
    }

    /// Prints what a device was shown.
    fn summary(what: &str, seen: &[Seen]) {
        let framed = seen.iter().filter(|seen| seen.len > 0);
        let count = framed.clone().count();
        let lens = framed.clone().map(|seen| seen.len);
        let (least, most) = (lens.clone().min(), lens.max());
        let sizes = framed.clone().map(|seen| seen.size);
        let sizes = sizes.collect::<BTreeSet<_>>();
        let viewports = framed.map(|seen| seen.viewport);
        let viewports = viewports.collect::<BTreeSet<_>>();
        let titles = seen.iter().map(|seen| seen.title.as_str());
        let titles = titles.collect::<BTreeSet<_>>();
        let secs = seen.last().map(|seen| seen.at).unwrap_or_default();
        let same = seen.len() - count;
        println!(
            "{what}: {count} pictures and {same} same in {secs:?}, of \
             {least:?}..{most:?} bytes, sized {sizes:?}, viewports \
             {viewports:?}, titled {titles:?}"
        );
    }

    /// Clicks with the left button at the middle of a row.
    fn click(y: i32) -> Vec<Input> {
        let left = PointerButton::Left;
        vec![
            pointer(PointerAct::Down, left, 100, y),
            pointer(PointerAct::Up, left, 100, y),
        ]
    }

    /// The display the environment names, or `:1`.
    fn display() -> String {
        let display = env::var(Self::DISPLAY_VAR).ok();
        let display = display.filter(|display| !display.is_empty());
        display.unwrap_or_else(|| ":1".to_owned())
    }

    /// The display's windows, by `xwininfo`, each as its line, or none
    /// where it can't run.
    fn windows() -> BTreeSet<String> {
        let display = Self::display();
        let args = ["-root", "-tree", "-display", &display];
        let listed = process::Command::new("xwininfo").args(args).output();
        let listed = listed.map(|listed| listed.stdout).unwrap_or_default();
        let listed = String::from_utf8_lossy(&listed);
        let windows = listed.lines().map(str::trim);
        let windows = windows.filter(|line| line.starts_with("0x"));
        windows.map(str::to_owned).collect()
    }
}

#[async_trait]
impl Machine for LocalMachine {
    async fn ready(&self) -> Result<(), MachineError> {
        Ok(())
    }

    async fn exec(&self, exec: Exec) -> Result<ExecOutput, MachineError> {
        let Some((program, args)) = exec.argv.split_first() else {
            return Err(MachineError::Other("An empty command".to_owned()));
        };
        let mut child = tokio::process::Command::new(program)
            .args(args)
            .current_dir(&self.home)
            .envs(exec.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| MachineError::Other(format!("{program}: {e}")))?;
        let mut stdin = child.stdin.take().unwrap();
        let writing = async move {
            // A command that exits without reading it all is no error.
            let _ = stdin.write_all(&exec.stdin).await;
        };
        // Past its timeout, the child is dropped, which kills it.
        let output = child.wait_with_output();
        let output = async {
            match exec.timeout {
                Some(timeout) => time::timeout(timeout, output).await.ok(),
                None => Some(output.await),
            }
        };
        let ((), output) = tokio::join!(writing, output);
        let Some(output) = output else {
            return Ok(ExecOutput {
                stdout: Vec::new(),
                stderr: Vec::new(),
                status: Some(ExitStatus::Killed),
            });
        };
        let output = output.map_err(|e| MachineError::Other(e.to_string()))?;
        let status = match output.status.code() {
            Some(code) => ExitStatus::Code(code),
            None => ExitStatus::Killed,
        };
        Ok(ExecOutput {
            stdout: output.stdout,
            stderr: output.stderr,
            status: Some(status),
        })
    }

    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<FileRead, MachineError> {
        let path = self.home.join(path);
        let data = fs::read(&path).map_err(|e| Self::error(&path, e))?;
        let size = data.len() as u64;
        let data = match range {
            Some(range) => {
                let end = range.end.min(size) as usize;
                let start = (range.start as usize).min(end);
                data[start..end].to_vec()
            }
            None => data,
        };
        Ok(FileRead { data, size })
    }

    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), MachineError> {
        let path = self.home.join(path);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| Self::error(parent, e))?;
        }
        fs::write(&path, data).map_err(|e| Self::error(&path, e))
    }

    async fn rename(&self, from: &Path, to: &Path) -> Result<(), MachineError> {
        let (from, to) = (self.home.join(from), self.home.join(to));
        fs::rename(&from, to).map_err(|e| Self::error(&from, e))
    }

    async fn connect(&self, port: u16) -> Result<Connection, MachineError> {
        let stream = TcpStream::connect(("127.0.0.1", port)).await;
        let stream = stream.map_err(|e| MachineError::Other(e.to_string()))?;
        Ok(Box::new(stream))
    }
}

impl Holder {
    /// Puts a hand on session 1's tab as device `client`'s, passing it from
    /// any that held it, or lets go of it if it is `client`'s, as a caller
    /// would; answers why a take was refused, if it was.
    fn control(
        &self,
        driver: &Driver,
        client: u64,
        take: bool,
    ) -> Option<&'static str> {
        let viewer = ViewerId(client);
        let mut hold = self.0.lock().unwrap();
        let gone =
            |held: &Hold| held.is_ended() || !take && held.viewer() == viewer;
        if hold.as_ref().is_some_and(gone) {
            *hold = None;
        }
        if !take {
            return None;
        }
        let taken = match &mut *hold {
            Some(held) => held.pass(viewer),
            None => driver
                .hold(session(1).unwrap(), viewer)
                .map(|held| *hold = Some(held)),
        };
        taken.err()
    }

    /// Sends `events` to session 1's tab, if device `client` holds it.
    fn input(&self, client: u64, events: Vec<Input>) {
        let hold = self.0.lock().unwrap();
        if let Some(held) = &*hold
            && held.viewer() == ViewerId(client)
        {
            held.send(events);
        }
    }
}

impl LocalMachine {
    /// `error`, of the file at `path`, as the machine's.
    fn error(path: &Path, error: io::Error) -> MachineError {
        let path = path.to_owned();
        match error.kind() {
            io::ErrorKind::NotFound => MachineError::NotFound(path),
            io::ErrorKind::PermissionDenied =>
                MachineError::PermissionDenied(path),
            io::ErrorKind::AlreadyExists => MachineError::Exists(path),
            _ => MachineError::Other(error.to_string()),
        }
    }
}
