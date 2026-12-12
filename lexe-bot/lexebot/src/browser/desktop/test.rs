use std::time::Duration;

use lexe_bot_core::{
    browser::WAITING,
    session::{BrowserControlOutcome, BrowserFrameOutcome},
};
use lexe_cloud_browser::{
    driver::{Session, act::Act},
    fake::{FakeBrowser, MemoryMachine, Site, node},
    machine::Machine,
    page::View,
};
use lexe_tokio::task::LxTask;
use serde_json::Value;
use tokio::time;
use url::Url;

use super::*;
use crate::browser::helpers;

const URL: &str = "https://example.com/";

/// The desktop's control, and the tab's, of a driver of a fake browser in
/// which session 1 shows [`URL`].
struct Rig {
    computer: Arc<MemoryMachine>,
    driver: Arc<Driver>,
    controls: Controls,
    desktop: DesktopControl,
}

impl Rig {
    async fn new() -> Self {
        let (browser, computer) = FakeBrowser::on_machine();
        browser.serve(URL, page());
        let config =
            helpers::config("test-browser".to_owned(), ":7".to_owned());
        let driver = Arc::new(Driver::new(config));
        let url = Url::parse(URL).unwrap();
        let say = &mut |_: &str| ();
        let opened = driver.open(&*computer, session(), &url, say).await;
        opened.unwrap();
        Self {
            computer,
            driver,
            controls: Controls::default(),
            desktop: DesktopControl::default(),
        }
    }

    /// Has device `client` take control of the desktop, or give it back.
    fn take(&self, client: ClientId, take: bool) {
        self.desktop.take(&self.driver, client, take);
    }

    /// Has device `client` take control of session 1's tab, or give it back.
    fn control_tab(&self, client: ClientId, take: bool) {
        let control =
            self.controls.control(&self.driver, client, session(), take);
        assert_eq!(control, BrowserControlOutcome::Done);
    }

    /// Reads session 1's page in a task, which answers what the call said.
    fn reading(&self) -> LxTask<String> {
        let (driver, computer) = (self.driver.clone(), self.computer.clone());
        LxTask::spawn_unlogged("read", async move {
            let mut said = String::new();
            let mut say = |text: &str| said.push_str(text);
            let read = driver.read(&*computer, session(), &mut say).await;
            read.unwrap();
            said
        })
    }

    /// [`Self::reading`], once device 1 holds session 1's tab and device 2
    /// the desktop, after the call has begun to wait.
    async fn reading_held_by_both(&self) -> LxTask<String> {
        self.control_tab(1, true);
        self.take(2, true);
        let read = self.reading();
        settle().await;
        read
    }

    /// Whether session 1's view, as the Browser dialog has it, says that a
    /// call waits.
    async fn waiting(&self) -> bool {
        let computer = self.computer.clone() as Arc<dyn Machine>;
        let frame = self.controls.frame(
            &self.driver,
            computer,
            1,
            session(),
            None,
            640,
        );
        match frame.await {
            BrowserFrameOutcome::Frame { view, .. } => view.waiting,
            outcome => panic!("No picture: {outcome:?}"),
        }
    }

    /// Reads session 1's page, and answers its button's reference.
    async fn button(&self) -> String {
        let say = &mut |_: &str| ();
        let read = self.driver.read(&*self.computer, session(), say).await;
        let lines = read.unwrap().0.text.view(View::Full);
        let line = lines.iter().find(|line| line.contains("Buy")).unwrap();
        let (_, rest) = line.split_once('[').unwrap();
        let (reference, _) = rest.split_once(']').unwrap();
        reference.to_owned()
    }

    /// Clicks `reference` in session 1's tab; answers why not, if it
    /// didn't.
    async fn click(&self, reference: &str) -> Result<(), String> {
        let click = Act::Click {
            reference: reference.to_owned(),
        };
        let say = &mut |_: &str| ();
        let clicked = self
            .driver
            .act(&*self.computer, session(), click, say)
            .await;
        clicked.map(drop).map_err(|e| e.to_string())
    }
}

/// A device's take holds a call back, which says so once and shows as
/// waiting, until the device gives it back, which lets the call go at once.
#[tokio::test(start_paused = true)]
async fn a_take_holds_calls_back_until_its_device_gives_it_back() {
    let rig = Rig::new().await;
    rig.take(1, true);
    let read = rig.reading();
    time::sleep(Duration::from_secs(60)).await;
    assert!(!read.is_finished());
    assert!(rig.waiting().await);

    let given = Instant::now();
    rig.take(1, false);
    assert_eq!(read.await.unwrap(), format!("{WAITING}\n"));
    assert!(given.elapsed() < Duration::from_secs(1));
    assert!(!rig.waiting().await);
}

/// Each device's take holds the desktop of its own: a later one holds past
/// an earlier one's lapse, and a call waits until the last device lets go.
#[tokio::test(start_paused = true)]
async fn the_desktop_is_held_until_the_last_device_lets_go() {
    let rig = Rig::new().await;
    rig.take(1, true);
    time::sleep(Duration::from_secs(60)).await;
    rig.take(2, true);
    rig.take(3, true);
    let read = rig.reading();

    // Device 2 gives its back, and device 1's lapses.
    rig.take(2, false);
    time::sleep(Controls::LAPSE - Duration::from_secs(30)).await;
    assert!(!read.is_finished());

    let given = Instant::now();
    rig.take(3, false);
    assert_eq!(read.await.unwrap(), format!("{WAITING}\n"));
    assert!(given.elapsed() < Duration::from_secs(1));
}

/// A hold lapses [`Controls::LAPSE`] after its device's last take, with no
/// further word of ours to the driver, so a take again pushes it out.
#[tokio::test(start_paused = true)]
async fn a_hold_lapses_after_the_last_take() {
    let rig = Rig::new().await;
    rig.take(1, true);
    let read = rig.reading();
    time::sleep(Duration::from_secs(60)).await;
    let taken = Instant::now();
    rig.take(1, true);
    time::sleep(Controls::LAPSE - Duration::from_secs(30)).await;
    assert!(!read.is_finished());

    assert_eq!(read.await.unwrap(), format!("{WAITING}\n"));
    let lapse = Controls::LAPSE..Controls::LAPSE + Duration::from_secs(1);
    assert!(lapse.contains(&taken.elapsed()), "{:?}", taken.elapsed());
}

/// After a hold of the desktop, a reference read before it is stale, as the
/// person's input may have changed the page.
#[tokio::test(start_paused = true)]
async fn a_reference_is_stale_after_a_hold() {
    let rig = Rig::new().await;
    let button = rig.button().await;
    rig.take(1, true);
    time::sleep(Duration::from_secs(10)).await;
    rig.take(1, false);

    let why = rig.click(&button).await.unwrap_err();
    assert!(why.contains("changed"), "{why}");
    let button = rig.button().await;
    rig.click(&button).await.unwrap();
}

/// A call held back by a device's control of the chat's tab and another's
/// of the desktop waits until both let go, in either order, and says so
/// once.
#[tokio::test(start_paused = true)]
async fn a_call_held_by_the_tab_and_the_desktop_says_so_once() {
    let rig = Rig::new().await;
    let read = rig.reading_held_by_both().await;
    rig.take(2, false);
    settle().await;
    assert!(!read.is_finished());
    rig.control_tab(1, false);
    assert_eq!(read.await.unwrap(), format!("{WAITING}\n"));

    let read = rig.reading_held_by_both().await;
    rig.control_tab(1, false);
    settle().await;
    assert!(!read.is_finished());
    rig.take(2, false);
    assert_eq!(read.await.unwrap(), format!("{WAITING}\n"));
}

/// Session 1, by its root.
fn session() -> Option<Session> {
    Some(Session::new(&[1; 16]).unwrap())
}

/// A page titled "Example" with a button, "Buy".
fn page() -> Site {
    let nodes = vec![
        node(1, "RootWebArea", "Example", &[2]),
        node(2, "button", "Buy", &[]),
    ];
    Site {
        title: "Example".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// Lets what was sent land.
async fn settle() {
    time::sleep(Duration::from_secs(1)).await;
}
