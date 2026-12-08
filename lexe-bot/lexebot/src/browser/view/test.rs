use std::{sync::Arc, time::Duration};

use lexe_bot_core::{
    browser::WAITING,
    session::{
        BrowserControlOutcome, BrowserControlState, BrowserFrameOutcome,
        BrowserInput, KeyAct, PointerAct, PointerButton,
    },
};
use lexe_cloud_browser::fake::{FakeBrowser, MemoryMachine, Site, node};
use lexe_tokio::task::LxTask;
use serde_json::{Value, json};
use tokio::time;
use url::Url;

use super::*;
use crate::browser::helpers;

const URL: &str = "https://example.com/";
/// The row of the page's button, of element 2, as the fake lays it out.
const BUTTON_Y: i32 = 45;

/// The controls of a driver of a fake browser in which session 1 shows
/// [`URL`].
struct Rig {
    browser: FakeBrowser,
    computer: Arc<MemoryMachine>,
    driver: Arc<Driver>,
    controls: Controls,
}

impl Rig {
    async fn new() -> Self {
        let (browser, computer) = FakeBrowser::on_machine();
        browser.serve(URL, page("Example"));
        let config =
            helpers::config("test-browser".to_owned(), ":7".to_owned());
        let driver = Arc::new(Driver::new(config));
        let url = Url::parse(URL).unwrap();
        let say = &mut |_: &str| ();
        let opened = driver.open(&*computer, session(1), &url, say).await;
        opened.unwrap();
        Self {
            browser,
            computer,
            driver,
            controls: Controls::default(),
        }
    }

    fn control(&self, client: ClientId, take: bool) -> BrowserControlOutcome {
        self.controls
            .control(&self.driver, client, session(1), take)
    }

    /// Who holds control of session 1's tab, as device `client` sees it.
    fn state(&self, client: ClientId) -> BrowserControlState {
        self.controls.state(client, session(1).unwrap())
    }

    /// Sends `events` from `client` to session 1's tab, and lets them land.
    async fn input(&self, client: ClientId, events: Vec<BrowserInput>) {
        self.controls.input(client, session(1).unwrap(), events);
        settle().await;
    }

    /// Reads session 1's page in a task, which answers its title; what
    /// the call says goes in `said`.
    fn reading(&self, said: Arc<Mutex<String>>) -> LxTask<Result<String, ()>> {
        let (driver, computer) = (self.driver.clone(), self.computer.clone());
        LxTask::spawn_unlogged("read", async move {
            let mut say = |text: &str| said.lock().unwrap().push_str(text);
            let read = driver.read(&*computer, session(1), &mut say).await;
            read.map(|(loaded, _)| loaded.title).map_err(drop)
        })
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

#[tokio::test(start_paused = true)]
async fn control_moves_between_devices_and_ends() {
    let rig = Rig::new().await;
    let refused = BrowserControlOutcome::Refused {
        why: Driver::NO_PAGE.to_owned(),
    };
    let control = rig.controls.control(&rig.driver, 1, session(2), true);
    assert_eq!(control, refused);

    assert_eq!(rig.control(1, true), BrowserControlOutcome::Done);
    assert_eq!(rig.state(1), BrowserControlState::Mine);
    assert_eq!(rig.state(2), BrowserControlState::Other);

    // A take moves it, and releases what the other device held.
    rig.input(1, vec![key(KeyAct::Down, "Shift", "ShiftLeft")])
        .await;
    assert_eq!(rig.control(2, true), BrowserControlOutcome::Done);
    settle().await;
    assert_eq!(rig.state(1), BrowserControlState::Other);
    let keys = rig.sent("Input.dispatchKeyEvent");
    let kinds = keys.iter().map(|key| json!([key["type"], key["key"]]));
    let kinds = kinds.collect::<Vec<_>>();
    assert_eq!(
        kinds,
        [json!(["rawKeyDown", "Shift"]), json!(["keyUp", "Shift"])]
    );

    // It ends on a give back, a disconnect, or once it lapses, which
    // releases what was held.
    assert_eq!(rig.control(2, false), BrowserControlOutcome::Done);
    assert_eq!(rig.state(2), BrowserControlState::None);
    rig.control(2, true);
    rig.controls.client_gone(&rig.driver, 2);
    assert_eq!(rig.state(2), BrowserControlState::None);

    rig.control(1, true);
    let down = pointer(PointerAct::Down, PointerButton::Left, 50, BUTTON_Y);
    rig.input(1, vec![down]).await;
    time::sleep(Controls::LAPSE - Duration::from_secs(5)).await;
    assert_eq!(rig.state(1), BrowserControlState::Mine);
    time::sleep(Duration::from_secs(10)).await;
    assert_eq!(rig.state(1), BrowserControlState::None);
    let mouse = rig.sent("Input.dispatchMouseEvent");
    assert_eq!(mouse.last().unwrap()["type"], "mouseReleased");
    let detached = rig.browser.sent("Target.detachFromTarget");
    assert!(!detached.is_empty());
}

/// A device that gives control back lets another take it at once, never
/// refused: the new hand waits for the last to let go, so two never send to
/// the tab at once.
#[tokio::test(start_paused = true)]
async fn a_give_back_lets_another_device_take_at_once() {
    let rig = Rig::new().await;
    assert_eq!(rig.control(1, true), BrowserControlOutcome::Done);
    rig.input(1, vec![key(KeyAct::Down, "Shift", "ShiftLeft")])
        .await;

    let before = rig.browser.methods().len();
    assert_eq!(rig.control(1, false), BrowserControlOutcome::Done);
    assert_eq!(rig.control(2, true), BrowserControlOutcome::Done);
    assert_eq!(rig.state(2), BrowserControlState::Mine);
    rig.input(2, vec![key(KeyAct::Down, "a", "KeyA")]).await;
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

/// A control nobody uses lapses, and the chat's call that waited on it, as
/// lexe.bot's line said, goes on.
#[tokio::test(start_paused = true)]
async fn an_unused_control_lapses_and_the_call_goes_on() {
    let rig = Rig::new().await;
    assert_eq!(rig.control(1, true), BrowserControlOutcome::Done);
    let said = Arc::<Mutex<String>>::default();
    let read = rig.reading(said.clone());

    time::sleep(Controls::LAPSE - Duration::from_secs(5)).await;
    assert!(!read.is_finished());
    assert_eq!(*said.lock().unwrap(), format!("{WAITING}\n"));
    assert_eq!(rig.state(1), BrowserControlState::Mine);
    time::sleep(Duration::from_secs(10)).await;
    assert_eq!(rig.state(1), BrowserControlState::None);
    assert_eq!(read.await.unwrap(), Ok("Example".to_owned()));
}

/// A control ends as its hand stops on its own, as when the browser
/// closes: no device holds it, its input and a give back find none, as
/// with no control, and a take is refused.
#[tokio::test(start_paused = true)]
async fn a_control_ends_with_the_browser() {
    let rig = Rig::new().await;
    // Device 2 takes session 2's tab.
    let url = Url::parse(URL).unwrap();
    let say = &mut |_: &str| ();
    let opened = rig.driver.open(&*rig.computer, session(2), &url, say);
    opened.await.unwrap();
    assert_eq!(rig.control(1, true), BrowserControlOutcome::Done);
    let take = rig.controls.control(&rig.driver, 2, session(2), true);
    assert_eq!(take, BrowserControlOutcome::Done);
    settle().await;

    rig.browser.die();
    settle().await;
    rig.input(1, vec![key(KeyAct::Down, "a", "KeyA")]).await;
    let give_back = rig.controls.control(&rig.driver, 2, session(2), false);
    assert_eq!(give_back, BrowserControlOutcome::Done);
    assert!(rig.controls.lock().controls.is_empty());
    assert_eq!(rig.state(1), BrowserControlState::None);
    let refused = BrowserControlOutcome::Refused {
        why: Driver::NO_PAGE.to_owned(),
    };
    assert_eq!(rig.control(1, true), refused);
}

/// A chat that doesn't exist has no view, and no control to take or give
/// back.
#[tokio::test(start_paused = true)]
async fn a_missing_chat_has_no_view() {
    let rig = Rig::new().await;
    let computer = rig.computer.clone() as Arc<dyn Machine>;
    let frame = rig
        .controls
        .frame(&rig.driver, computer, 1, None, None, 640);
    let why = Driver::NO_PAGE.to_owned();
    let closed = BrowserFrameOutcome::Closed { why: why.clone() };
    assert_eq!(frame.await, closed);
    for take in [true, false] {
        let control = rig.controls.control(&rig.driver, 1, None, take);
        let refused = BrowserControlOutcome::Refused { why: why.clone() };
        assert_eq!(control, refused);
    }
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

fn pointer(
    act: PointerAct,
    button: PointerButton,
    x: i32,
    y: i32,
) -> BrowserInput {
    BrowserInput::Pointer {
        act,
        x,
        y,
        button,
        clicks: 1,
    }
}

fn key(act: KeyAct, key: &str, code: &str) -> BrowserInput {
    BrowserInput::Key {
        act,
        key: key.to_owned(),
        code: code.to_owned(),
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    }
}

/// Lets what was sent land.
async fn settle() {
    time::sleep(Duration::from_secs(1)).await;
}
