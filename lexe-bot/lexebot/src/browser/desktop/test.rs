use std::{sync::Arc, time::Duration};

use lexe_bot_agent::test_utils::MemoryComputer;
use lexe_bot_core::{ids::NodeId, session::BrowserControlOutcome};
use lexe_byte_array::ByteArray;
use lexe_cloud_browser::driver::Session;
use lexe_tokio::task::LxTask;
use serde_json::{Value, json};

use super::*;
use crate::browser::{
    Browser, BrowserRead,
    test::{URL, page, run_in, tools},
};

/// A browser whose chat's tab shows [`URL`], with its computer.
struct Rig {
    browser: Browser,
    computer: Arc<MemoryComputer>,
}

impl Rig {
    async fn new() -> Self {
        let (open, _, fake, computer) = tools();
        fake.serve(URL, page(&["They smile."]));
        let input = json!({ "url": URL });
        let (opened, _) = run_in(chat(), &open, &*computer, input).await;
        opened.unwrap();
        Self {
            browser: open.0,
            computer,
        }
    }

    fn desktop(&self) -> &DesktopControl {
        &self.browser.desktop
    }

    /// Has device `client` take control of the chat's tab, or give it back.
    fn control_tab(&self, client: ClientId, take: bool) {
        let Browser {
            driver, controls, ..
        } = &self.browser;
        let session = Session::new(chat().unwrap().as_slice()).ok();
        let control = controls.control(driver, client, session, take);
        assert_eq!(control, BrowserControlOutcome::Done);
    }

    /// Reads the chat's page in a task, which answers the call's answer and
    /// what it said.
    fn reading(&self) -> LxTask<(Result<Value, String>, String)> {
        let read = BrowserRead(self.browser.clone());
        let computer = self.computer.clone();
        LxTask::spawn_unlogged("read", async move {
            run_in(chat(), &read, &*computer, json!({})).await
        })
    }

    /// [`Self::reading`], once device 1 holds the chat's tab and device 2
    /// the desktop, after the call has begun its wait.
    async fn reading_held_by_both(
        &self,
    ) -> LxTask<(Result<Value, String>, String)> {
        self.control_tab(1, true);
        self.desktop().take(2, true);
        let read = self.reading();
        time::sleep(Duration::from_secs(1)).await;
        read
    }
}

/// A call waits while a device holds the desktop, saying so as a call on a
/// held tab does, and goes on once it gives it back.
#[tokio::test(start_paused = true)]
async fn a_call_waits_until_the_desktop_is_given_back() {
    let rig = Rig::new().await;
    rig.desktop().take(1, true);
    let read = rig.reading();
    time::sleep(Duration::from_secs(60)).await;
    assert!(!read.is_finished());

    rig.desktop().take(1, false);
    assert_eq!(said(read).await, format!("{WAITING}\n"));
}

/// A hold lapses [`Controls::LAPSE`] after its last take, so a take again
/// pushes the lapse out.
#[tokio::test(start_paused = true)]
async fn a_take_again_pushes_the_lapse_out() {
    let rig = Rig::new().await;
    rig.desktop().take(1, true);
    let read = rig.reading();
    time::sleep(Controls::LAPSE - Duration::from_secs(5)).await;
    rig.desktop().take(1, true);
    time::sleep(Duration::from_secs(10)).await;
    assert!(!read.is_finished());

    time::sleep(Controls::LAPSE).await;
    assert_eq!(said(read).await, format!("{WAITING}\n"));
}

/// Each device's hold is its own: a call waits until the last one ends.
#[tokio::test(start_paused = true)]
async fn a_call_waits_for_each_device() {
    let rig = Rig::new().await;
    rig.desktop().take(1, true);
    time::sleep(Duration::from_secs(60)).await;
    rig.desktop().take(2, true);
    rig.desktop().take(3, true);
    let read = rig.reading();

    // Device 1's hold lapses, and device 3 gives its back.
    rig.desktop().take(3, false);
    time::sleep(Controls::LAPSE - Duration::from_secs(30)).await;
    assert!(!read.is_finished());

    // Device 2's hold lapses.
    time::sleep(Duration::from_secs(60)).await;
    assert_eq!(said(read).await, format!("{WAITING}\n"));
}

/// A call waits while a device holds the desktop and another the chat's
/// tab, until both give them back, in either order. Each wait says so, so
/// the tab's says it again after the desktop's.
#[tokio::test(start_paused = true)]
async fn a_call_waits_for_the_tab_and_the_desktop() {
    let rig = Rig::new().await;
    let read = rig.reading_held_by_both().await;
    rig.desktop().take(2, false);
    time::sleep(Duration::from_secs(1)).await;
    assert!(!read.is_finished());
    rig.control_tab(1, false);
    assert_eq!(said(read).await, format!("{WAITING}\n{WAITING}\n"));

    let read = rig.reading_held_by_both().await;
    rig.control_tab(1, false);
    time::sleep(Duration::from_secs(1)).await;
    assert!(!read.is_finished());
    rig.desktop().take(2, false);
    assert_eq!(said(read).await, format!("{WAITING}\n"));
}

/// What `read` said, once it answered.
async fn said(read: LxTask<(Result<Value, String>, String)>) -> String {
    let (answer, said) = read.await.unwrap();
    answer.unwrap();
    said
}

/// Session 1's chat, by its root.
fn chat() -> Option<NodeId> {
    Some(NodeId::from_array([1; 16]))
}
